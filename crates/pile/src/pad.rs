//! The main window: today's pile in one editor, saved through the edit log.
//!
//! There is no save command. Every editor change is batched for up to 100 ms and written to the
//! log (write-ahead); the file follows 300 ms after typing pauses, and on blur, day change, window
//! close and quit. The log is fully synced at least every 2 s while typing. A quiet indicator says
//! when the page was last saved; problems are shown until they're resolved.

use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::base::input::{
    Editor, EditorState, Enter, IndentInline, InputEvent, InputHighlighter, OutdentInline, Paste,
    Redo, Undo,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, IntoElement, MouseButton, Render, SharedString, Subscription, Window,
    div, relative,
};
use jiff::Zoned;
use jiff::civil::Date;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{Doc, Opened, PileDir, Src};

use crate::markdown::{ListItem, MarkdownHighlighter, OnEnter, on_enter, toggle_task, toggle_wrap};
use crate::style::{self, Style};
use crate::{Bold, IndentItem, Italic, NewLine, OutdentItem, Today, ToggleTask};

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
    /// Typing is in the log but not yet in the file.
    Pending,
    /// The file matches what's on screen, as of this time.
    Saved(Zoned),
    /// The last attempt failed; retried on the next change.
    Failed(SharedString),
}

pub struct Pad {
    pile: PileDir,
    date: Date,
    /// `None` when the page couldn't be opened; the editor is then read-only.
    doc: Option<Doc>,
    editor: Entity<EditorState>,
    notice: Option<SharedString>,
    save_state: SaveState,
    batch: Option<Batch>,
    next_src: Src,
    last_change: Instant,
    last_sync: Instant,
    unsynced: bool,
    ticking: bool,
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
            editor.set_editor_style(Style::get(cx).editor());
            editor
        });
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
                let editor_style = Style::get(cx).editor();
                this.editor.update(cx, |editor, cx| {
                    editor.set_editor_style(editor_style);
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
        let mut this = Self {
            pile,
            date: day_of(&now()),
            doc: None,
            editor,
            notice: None,
            save_state: SaveState::Empty,
            batch: None,
            next_src: Src::Key,
            last_change: at,
            last_sync: at,
            unsynced: false,
            ticking: false,
            _subscriptions: subscriptions,
        };
        this.load_day(day_of(&now()), window, cx);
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
            Some(doc) if doc.path().exists() => SaveState::Saved(at),
            _ => SaveState::Empty,
        };
        self.doc = doc;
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
        let clock = cx.background_executor().now();
        let unsaved = self.doc.as_ref().is_some_and(Doc::is_unsaved);
        if unsaved && clock.duration_since(self.last_change) >= SAVE_AFTER {
            self.save(cx);
        } else if self.unsynced && clock.duration_since(self.last_sync) >= SYNC_EVERY {
            self.sync(cx);
        }
        let keep =
            self.batch.is_some() || self.doc.as_ref().is_some_and(Doc::is_unsaved) || self.unsynced;
        self.ticking = keep;
        keep
    }

    /// Records pending editor changes into the log.
    fn flush(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let body = self.editor.read(cx).value();
        let at = now();
        match doc.update(&body, batch.src, &batch.t0, &at) {
            Ok(()) => {
                self.unsynced = true;
                // Creating a page writes the file immediately.
                if !doc.is_unsaved() {
                    self.save_state = SaveState::Saved(at);
                    cx.notify();
                }
            }
            Err(error) => self.fail("Your writing couldn't be recorded", error, cx),
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        let at = now();
        match doc.save(&at) {
            Ok(_) => {
                self.unsynced = false;
                self.last_sync = cx.background_executor().now();
                self.save_state = SaveState::Saved(at);
                cx.notify();
            }
            Err(error) => self.fail("Not saved", error, cx),
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let result = self.doc.as_ref().map_or(Ok(()), Doc::sync);
        match result {
            Ok(()) => {
                self.unsynced = false;
                self.last_sync = cx.background_executor().now();
            }
            Err(error) => self.fail("Your writing couldn't be recorded", error, cx),
        }
    }

    fn flush_and_save(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        if self.doc.as_ref().is_some_and(Doc::is_unsaved) {
            self.save(cx);
        }
    }

    fn close_doc(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        if let Some(doc) = self.doc.as_mut()
            && let Err(error) = doc.close(&now())
        {
            self.fail("Not saved", error, cx);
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

    fn toggle_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, line, caret) = self.caret_line(cx);
        let (range, with) = toggle_task(&text[line.clone()]);
        let range = line.start + range.start..line.start + range.end;
        let at = if caret >= range.end {
            caret + with.len() - range.len()
        } else {
            caret
        };
        self.edit(range, &with, at..at, window, cx);
    }

    fn wrap(&mut self, marker: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (text, selected) = {
            let editor = self.editor.read(cx);
            (editor.value().to_string(), editor.selected_range())
        };
        let (range, with, select) = toggle_wrap(&text, selected, marker);
        self.edit(range, &with, select, window, cx);
    }

    fn fail(&mut self, what: &str, error: std::io::Error, cx: &mut Context<Self>) {
        self.save_state = SaveState::Failed(format!("{what}: {error}").into());
        cx.notify();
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
            .on_action(cx.listener(|this, _: &ToggleTask, window, cx| this.toggle_task(window, cx)))
            .on_action(cx.listener(|this, _: &Bold, window, cx| this.wrap("**", window, cx)))
            .on_action(cx.listener(|this, _: &Italic, window, cx| this.wrap("_", window, cx)))
            .child(self.titlebar(&style))
            .children(notice)
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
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
    }
}
