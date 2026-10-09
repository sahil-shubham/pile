//! The main window: today's pile in one editor, saved through the edit log.
//!
//! There is no save command. Every editor change is batched for up to 100 ms and handed to the
//! page's writer thread, which appends it to the log (write-ahead); the file follows 300 ms after
//! typing pauses, and on blur, day change, window close and quit. The log is fully synced at least
//! every 2 s while typing. The UI thread never waits on the disk, except to finish writing when
//! quitting or when the day changes. A quiet indicator says when the page was last saved; problems
//! are shown until they're resolved.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::base::input::{
    Editor, EditorState, Enter, IndentInline, InputEvent, InputHighlighter, OutdentInline, Paste,
    Redo, Undo,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardItem, Context, Entity, IntoElement, MouseButton, Render, SharedString,
    Subscription, Window, canvas, div, relative,
};
use jiff::Zoned;
use jiff::civil::Date;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::writer::{Event, Writer};
use pile_core::{Doc, Opened, PileDir, Src};
use std::sync::mpsc;

use crate::ask::{About, Ask};
use crate::markdown::{ListItem, MarkdownHighlighter, OnEnter, on_enter};
use crate::style::{self, Style};
use crate::{
    AddToThread, AskAbout, BackToPage, CopyAnswer, IndentItem, NewLine, OutdentItem, SendQuestion,
    StopAnswer, Today, TogglePanel,
};

const TICK: Duration = Duration::from_millis(100);
const SAVE_AFTER: Duration = Duration::from_millis(300);
const SYNC_EVERY: Duration = Duration::from_secs(2);

struct Batch {
    t0: Zoned,
    src: Src,
}

/// Where the page stands relative to the disk.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveState {
    /// Nothing written yet (a day page before its first keystroke).
    Empty,
    /// Typing is on its way to the file.
    Pending,
    /// The file matches what's on screen, as of this time.
    Saved(Zoned),
    /// The last attempt failed; retried on the next change.
    Failed(SharedString),
}

/// The UI side of saving: *when* to record, save and sync (on the UI's clock). The writer thread
/// does the I/O, so typing never waits on the disk.
pub struct Pad {
    pile: PileDir,
    date: Date,
    /// `None` when the page couldn't be opened; the editor is then read-only.
    writer: Option<Writer>,
    editor: Entity<EditorState>,
    notice: Option<SharedString>,
    save_state: SaveState,
    batch: Option<Batch>,
    next_src: Src,
    /// Updates sent to the writer, and how many of them the last save request covered.
    sent: u64,
    save_requested: u64,
    last_change: Instant,
    last_sync: Instant,
    unsynced: bool,
    ticking: bool,
    /// Results from the writer, taken in on the tick.
    disk_events: Option<mpsc::Receiver<Event>>,
    /// A save was requested and its result hasn't come back yet.
    awaiting: bool,
    paint_probe: Rc<RefCell<PaintProbe>>,
    /// The Ask panel beside the page, and whether it's shown.
    ask: Entity<Ask>,
    panel_open: bool,
    _subscriptions: Vec<Subscription>,
}

impl Pad {
    pub fn new(pile: PileDir, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .language(MarkdownHighlighter::LANGUAGE)
                .soft_wrap(true)
                .line_number(false)
                .scroll_beyond_last_line(Some(12));
            editor.set_highlighter_factory(
                Rc::new(|language| {
                    (language == MarkdownHighlighter::LANGUAGE)
                        .then(|| Box::new(MarkdownHighlighter::new()) as Box<dyn InputHighlighter>)
                }),
                cx,
            );
            Style::get(cx).clone().apply_to(&mut editor, cx);
            editor
        });
        pile_core::perf::mark("editor");
        let subscriptions = vec![
            cx.subscribe_in(
                &editor,
                window,
                |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.changed(cx),
                    InputEvent::Blur => this.flush_and_save(cx),
                    _ => {}
                },
            ),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    if day_of(&now()) != this.date {
                        this.go_today(window, cx);
                    }
                } else {
                    this.flush_and_save(cx);
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                style::follow_window(window, cx);
            }),
            // Whatever changes the style (appearance today, settings later), the editor follows.
            cx.observe_global::<Style>(|this, cx| {
                let style = Style::get(cx).clone();
                this.editor.update(cx, |editor, cx| {
                    style.apply_to(editor, cx);
                    cx.notify();
                });
                cx.notify();
            }),
            cx.on_app_quit(|this, cx| {
                this.close_doc(cx);
                async {}
            }),
        ];
        let pad = cx.entity();
        window.on_window_should_close(cx, move |_, cx| {
            pad.update(cx, |pad, cx| pad.flush_and_save(cx));
            true
        });

        let at = cx.background_executor().now();
        let ask = cx.new(|cx| Ask::new(pile.clone(), window, cx));
        let mut this = Self {
            pile,
            date: day_of(&now()),
            writer: None,
            editor,
            notice: None,
            save_state: SaveState::Empty,
            batch: None,
            next_src: Src::Key,
            sent: 0,
            save_requested: 0,
            last_change: at,
            last_sync: at,
            unsynced: false,
            ticking: false,
            disk_events: None,
            awaiting: false,
            paint_probe: Rc::default(),
            ask,
            panel_open: false,
            _subscriptions: subscriptions,
        };
        this.load_day(day_of(&now()), window, cx);
        pile_core::perf::mark("page");
        this
    }

    /// The text in the editor.
    pub fn body(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    /// Whether the caret is in the page (keyboard focus within the window).
    pub fn editor_focused(&self, window: &Window, cx: &App) -> bool {
        gpui_kit::Focusable::focus_handle(&self.editor, cx).is_focused(window)
    }

    pub fn save_state(&self) -> &SaveState {
        &self.save_state
    }

    /// The one-line notice shown under the title bar, if any.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// The caret's byte offset in the body.
    pub fn caret(&self, cx: &App) -> usize {
        self.editor.read(cx).cursor()
    }

    /// Blocks until everything sent to the disk so far is done and takes in its results. Tests and
    /// benches use this to observe the end of a flow; the app itself never waits.
    pub fn wait_for_disk(&mut self, cx: &mut Context<Self>) {
        if let Some(writer) = &self.writer {
            writer.settle();
        }
        self.take_disk_events(cx);
    }

    fn load_day(&mut self, date: Date, window: &mut Window, cx: &mut Context<Self>) {
        let at = now();
        let (doc, notice) = match Doc::open_day(&self.pile, date, &at) {
            Ok((doc, opened)) => {
                let notice = match opened {
                    Opened::Normal => None,
                    Opened::Recovered => {
                        Some("Recovered writing that hadn't been saved yet.".into())
                    }
                    Opened::Conflict { unsaved_seq } => Some(
                        format!(
                            "This page changed outside pile while you had unsaved writing. \
                             Your version is kept: pile history {} --seq {unsaved_seq}",
                            doc.path().display()
                        )
                        .into(),
                    ),
                };
                (Some(doc), notice)
            }
            Err(error) => (
                None,
                Some(format!("Couldn't open today's page: {error}").into()),
            ),
        };
        let body = doc
            .as_ref()
            .map(|d| d.body().to_owned())
            .unwrap_or_default();
        let readonly = doc.is_none();
        self.save_state = match &doc {
            Some(doc) if doc.has_file() => SaveState::Saved(at),
            _ => SaveState::Empty,
        };
        self.sent = 0;
        self.save_requested = 0;
        self.unsynced = false;
        (self.writer, self.disk_events) = match doc {
            Some(doc) => {
                let (events, inbox) = mpsc::channel();
                let writer = Writer::spawn(doc, move |event| {
                    let _ = events.send(event);
                });
                (Some(writer), Some(inbox))
            }
            None => (None, None),
        };
        self.date = date;
        self.notice = notice;
        self.editor.update(cx, |editor, cx| {
            editor.set_value(body.clone(), window, cx);
            editor.set_readonly(readonly, cx);
            editor.set_selected_range(body.len()..body.len(), cx);
            editor.focus(window, cx);
        });
        window.set_window_title(&day_title(date));
        cx.notify();
    }

    /// Takes in what the writer reported. Results are polled on the UI's own tick rather than
    /// pushed, so the writer thread never wakes the UI (and tests stay deterministic).
    fn take_disk_events(&mut self, cx: &mut Context<Self>) {
        let Some(inbox) = &self.disk_events else {
            return;
        };
        let events: Vec<Event> = inbox.try_iter().collect();
        for event in events {
            match event {
                Event::Saved { updates, at } => {
                    // Only "saved" if nothing newer has been sent or typed since.
                    if updates == self.sent && self.batch.is_none() {
                        self.save_state = SaveState::Saved(at);
                    }
                    if updates >= self.save_requested {
                        self.awaiting = false;
                    }
                }
                Event::Failed(reason) => {
                    self.save_state = SaveState::Failed(format!("Not saved: {reason}").into());
                    self.awaiting = false;
                }
            }
            cx.notify();
        }
    }

    fn go_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let today = day_of(&now());
        if today == self.date {
            let end = self.editor.read(cx).value().len();
            self.editor.update(cx, |editor, cx| {
                editor.set_selected_range(end..end, cx);
                editor.focus(window, cx);
            });
            return;
        }
        self.close_doc(cx);
        self.load_day(today, window, cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.batch.is_none() {
            self.batch = Some(Batch {
                t0: now(),
                src: self.next_src,
            });
        }
        self.next_src = Src::Key;
        self.last_change = cx.background_executor().now();
        if !matches!(self.save_state, SaveState::Pending | SaveState::Failed(_)) {
            self.save_state = SaveState::Pending;
            cx.notify();
        }
        if !self.ticking {
            self.ticking = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    match this.update(cx, |pad, cx| pad.tick(cx)) {
                        Ok(true) => {}
                        _ => break,
                    }
                }
            })
            .detach();
        }
    }

    /// Runs every 100 ms while there is unrecorded, unsaved or unsynced work. Returns whether to
    /// keep running.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        self.flush(cx);
        self.take_disk_events(cx);
        let clock = cx.background_executor().now();
        if self.sent > self.save_requested && clock.duration_since(self.last_change) >= SAVE_AFTER {
            self.request_save(cx);
        } else if self.unsynced && clock.duration_since(self.last_sync) >= SYNC_EVERY {
            if let Some(writer) = &self.writer {
                writer.sync();
            }
            self.unsynced = false;
            self.last_sync = clock;
        }
        let keep = self.batch.is_some()
            || self.sent > self.save_requested
            || self.unsynced
            || self.awaiting;
        self.ticking = keep;
        keep
    }

    /// Sends pending editor changes to the writer, which appends them to the log.
    fn flush(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        let Some(writer) = &self.writer else {
            return;
        };
        writer.update(
            self.editor.read(cx).value().to_string(),
            batch.src,
            batch.t0,
        );
        self.sent += 1;
        self.unsynced = true;
    }

    fn request_save(&mut self, cx: &mut Context<Self>) {
        let Some(writer) = &self.writer else {
            return;
        };
        writer.save();
        self.save_requested = self.sent;
        self.awaiting = true;
        // A save syncs the log too.
        self.unsynced = false;
        self.last_sync = cx.background_executor().now();
    }

    fn flush_and_save(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        if self.sent > self.save_requested {
            self.request_save(cx);
        }
    }

    /// Sends what's left and waits for the writer to save, record the close and stop. Used when
    /// quitting and when the day changes; nothing else waits on the disk.
    fn close_doc(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        if let Some(writer) = self.writer.take() {
            writer.close();
        }
    }

    /// Records the source of the next change. Pending typing is recorded first so a batch never
    /// mixes sources.
    fn tag(&mut self, src: Src, cx: &mut Context<Self>) {
        self.flush(cx);
        self.next_src = src;
    }

    // ---- writing aids: each is one ordinary, undoable edit, logged as `aid` ---------------

    /// The editor's text, the byte range of the caret's line, and the caret.
    fn caret_line(&self, cx: &App) -> (String, Range<usize>, usize) {
        let editor = self.editor.read(cx);
        let text = editor.value().to_string();
        let caret = editor.cursor();
        let start = text[..caret].rfind('\n').map_or(0, |n| n + 1);
        let end = text[caret..].find('\n').map_or(text.len(), |n| caret + n);
        (text, start..end, caret)
    }

    /// Replaces `range` with `with`, then selects `select` (all byte offsets after the edit).
    fn edit(
        &mut self,
        range: Range<usize>,
        with: &str,
        select: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tag(Src::Aid, cx);
        self.editor.update(cx, |editor, cx| {
            editor.set_selected_range(range, cx);
            editor.replace(with.to_owned(), window, cx);
            editor.set_selected_range(select, cx);
        });
    }

    fn new_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, line, caret) = self.caret_line(cx);
        let selection_empty = self.editor.read(cx).selected_range().is_empty();
        let rule = if selection_empty {
            on_enter(&text[line.clone()], caret - line.start)
        } else {
            OnEnter::Newline
        };
        match rule {
            OnEnter::Newline => window.dispatch_action(
                Box::new(Enter {
                    secondary: false,
                    shift: false,
                }),
                cx,
            ),
            OnEnter::Continue(prefix) => {
                let at = caret + 1 + prefix.len();
                self.edit(caret..caret, &format!("\n{prefix}"), at..at, window, cx);
            }
            OnEnter::End(range) => {
                let range = line.start + range.start..line.start + range.end;
                let at = range.start + 1;
                self.edit(range, "\n", at..at, window, cx);
            }
        }
    }

    fn indent_item(&mut self, outdent: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (text, line, caret) = self.caret_line(cx);
        let Some(item) = ListItem::parse(&text[line.clone()]) else {
            let fallback: Box<dyn gpui_kit::Action> = if outdent {
                Box::new(OutdentInline)
            } else {
                Box::new(IndentInline)
            };
            window.dispatch_action(fallback, cx);
            return;
        };
        if outdent {
            let remove = item.indent.min(2);
            if remove > 0 {
                let at = caret.saturating_sub(remove).max(line.start);
                self.edit(line.start..line.start + remove, "", at..at, window, cx);
            }
        } else {
            self.edit(
                line.start..line.start,
                "  ",
                caret + 2..caret + 2,
                window,
                cx,
            );
        }
    }

    fn indicator(&self, style: &Style) -> Option<impl IntoElement> {
        let p = &style.palette;
        let (text, color): (SharedString, _) = match &self.save_state {
            SaveState::Empty => return None,
            SaveState::Pending => ("Saved".into(), p.faint),
            SaveState::Saved(at) => (format!("Saved {}", at.strftime("%H:%M")).into(), p.muted),
            SaveState::Failed(reason) => (reason.clone(), p.danger),
        };
        Some(div().id("save-state").text_color(color).child(text))
    }

    /// pile's own title bar: the day, the save state, and room for the window buttons. Dragging it
    /// moves the window; double-clicking zooms, as the system title bar would.
    fn titlebar(&self, style: &Style) -> impl IntoElement {
        div()
            .id("titlebar")
            .relative()
            .flex_none()
            .h(style.space.titlebar)
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(style.type_.small_size)
            .text_color(style.palette.muted)
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(div().id("title").child(day_title(self.date)))
            .child(
                div()
                    .absolute()
                    .right(style.space.chrome)
                    .children(self.indicator(style)),
            )
    }

    pub fn ask(&self) -> &Entity<Ask> {
        &self.ask
    }

    pub fn panel_open(&self) -> bool {
        self.panel_open
    }

    /// What a question asked now would be about: this page, the selection, the text on screen.
    fn about(&self, cx: &App) -> About {
        let path = self.pile.day_page(self.date);
        let page = path
            .strip_prefix(self.pile.root())
            .unwrap_or(&path)
            .display()
            .to_string();
        let editor = self.editor.read(cx);
        let quote = editor.selected_text().to_string();
        About {
            page,
            quote: Some(quote).filter(|q| !q.trim().is_empty()),
            page_text: editor.value().to_string(),
        }
    }

    /// ⌘L starts a thread; ⌥⌘L adds the selection to the current one.
    fn ask_about(&mut self, add: bool, window: &mut Window, cx: &mut Context<Self>) {
        let about = self.about(cx);
        self.panel_open = true;
        self.ask.update(cx, |ask, cx| {
            if add {
                ask.add_quote(about, window, cx)
            } else {
                ask.start(about, window, cx)
            }
        });
        cx.notify();
    }

    /// ⌘J: hidden → shown with focus in it; focus in the panel → hidden; focus in the page → panel.
    fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panel_open && self.ask.read(cx).contains_focus(window, cx) {
            self.panel_open = false;
            self.back_to_page(window, cx);
        } else {
            self.panel_open = true;
            self.ask.update(cx, |ask, cx| ask.focus_in(window, cx));
        }
        cx.notify();
    }

    fn back_to_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.focus(window, cx));
        cx.notify();
    }

    /// Arms the paint probe: the next frame this view paints records when it was painted. Used
    /// to measure keystroke → frame on a real window.
    pub fn arm_paint_probe(&mut self, cx: &mut Context<Self>) {
        self.paint_probe.borrow_mut().arm();
        cx.notify();
    }

    /// When the armed frame was painted, if it has been.
    /// When the armed frame was painted: a monotonic instant (for durations within this process)
    /// and the wall clock (to line up with launch marks, which start before `main`).
    pub fn take_paint_probe(&self) -> Option<(Instant, SystemTime)> {
        self.paint_probe.borrow_mut().take()
    }
}

/// Records the moment a frame was painted, once, when armed.
#[derive(Default)]
struct PaintProbe {
    armed: bool,
    painted_at: Option<(Instant, SystemTime)>,
}

impl PaintProbe {
    fn arm(&mut self) {
        self.armed = true;
        self.painted_at = None;
    }

    fn is_armed(&self) -> bool {
        self.armed
    }

    fn painted(&mut self) {
        if self.armed {
            self.armed = false;
            self.painted_at = Some((Instant::now(), SystemTime::now()));
        }
    }

    fn take(&mut self) -> Option<(Instant, SystemTime)> {
        self.painted_at.take()
    }
}

fn day_title(date: Date) -> String {
    date.strftime("%A, %-d %B").to_string()
}

impl Render for Pad {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let notice = self.notice.clone().map(|text| {
            div()
                .w_full()
                .px(style.space.chrome)
                .py_2()
                .text_size(style.type_.small_size)
                .text_color(p.muted)
                .child(text)
        });
        div()
            .id("pad")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.body_size)
            .line_height(relative(style.type_.line_height))
            .capture_action(cx.listener(|this, _: &Undo, _, cx| this.tag(Src::Undo, cx)))
            .capture_action(cx.listener(|this, _: &Redo, _, cx| this.tag(Src::Redo, cx)))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| this.tag(Src::Paste, cx)))
            .on_action(cx.listener(|this, _: &Today, window, cx| this.go_today(window, cx)))
            .on_action(cx.listener(|this, _: &NewLine, window, cx| this.new_line(window, cx)))
            .on_action(
                cx.listener(|this, _: &IndentItem, window, cx| this.indent_item(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OutdentItem, window, cx| this.indent_item(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &AskAbout, window, cx| this.ask_about(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &AddToThread, window, cx| this.ask_about(true, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &TogglePanel, window, cx| this.toggle_panel(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &BackToPage, window, cx| this.back_to_page(window, cx)),
            )
            .on_action(cx.listener(|this, _: &SendQuestion, window, cx| {
                this.ask.update(cx, |ask, cx| ask.send(window, cx))
            }))
            .on_action(cx.listener(|this, _: &StopAnswer, _, cx| {
                this.ask.update(cx, |ask, cx| ask.stop(cx))
            }))
            .on_action(cx.listener(|this, _: &CopyAnswer, _, cx| {
                if let Some(answer) = this.ask.read(cx).last_answer() {
                    cx.write_to_clipboard(ClipboardItem::new_string(answer.to_owned()));
                }
            }))
            .child(self.titlebar(&style))
            .children(notice)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("page")
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .justify_center()
                            .px(style.space.side)
                            .pt(style.space.top)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    this.editor.update(cx, |e, cx| e.focus(window, cx))
                                }),
                            )
                            .child(
                                div()
                                    .w(style.space.column)
                                    .max_w_full()
                                    .h_full()
                                    .child(Editor::new(&self.editor)),
                            ),
                    )
                    .when(self.panel_open, |row| row.child(self.ask.clone())),
            )
            .children(self.paint_probe.borrow().is_armed().then(|| {
                // Painted after the page, so its paint time is when the frame with the change
                // was drawn and handed to the GPU.
                let probe = self.paint_probe.clone();
                canvas(|_, _, _| (), move |_, _, _, _| probe.borrow_mut().painted())
                    .absolute()
                    .size_0()
            }))
    }
}
