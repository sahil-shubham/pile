//! The main window: today's pile in one editor, saved through the edit log.
//!
//! Every editor change is batched for up to 100 ms and then written to the log (write-ahead).
//! The file follows 300 ms after typing pauses, and on blur, ⌘S, day change, window close and quit.
//! The log is fully synced at least every 2 s while typing.

use std::time::{Duration, Instant};

use gpui_kit::base::Theme;
use gpui_kit::base::input::{Editor, EditorState, InputEvent, Paste, Redo, Undo};
use gpui_kit::prelude::*;
use gpui_kit::{
    Context, Entity, IntoElement, MouseButton, Render, SharedString, Subscription, Window, div, px,
};
use jiff::Zoned;
use jiff::civil::Date;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{Doc, Opened, PileDir, Src};

use crate::{Save, Today};

const TICK: Duration = Duration::from_millis(100);
const SAVE_AFTER: Duration = Duration::from_millis(300);
const SYNC_EVERY: Duration = Duration::from_secs(2);
const COLUMN: f32 = 680.;

struct Batch {
    t0: Zoned,
    src: Src,
}

enum Notice {
    Info(SharedString),
    Error(SharedString),
}

pub struct Pad {
    pile: PileDir,
    date: Date,
    /// `None` when the page couldn't be opened; the editor is then read-only.
    doc: Option<Doc>,
    editor: Entity<EditorState>,
    notice: Option<Notice>,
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
            EditorState::new(window, cx)
                .soft_wrap(true)
                .line_number(false)
                .scroll_beyond_last_line(Some(12))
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

        let mut this = Self {
            pile,
            date: day_of(&now()),
            doc: None,
            editor,
            notice: None,
            batch: None,
            next_src: Src::Key,
            last_change: Instant::now(),
            last_sync: Instant::now(),
            unsynced: false,
            ticking: false,
            _subscriptions: subscriptions,
        };
        this.load_day(day_of(&now()), window, cx);
        this
    }

    fn load_day(&mut self, date: Date, window: &mut Window, cx: &mut Context<Self>) {
        let at = now();
        let (doc, notice) = match Doc::open_day(&self.pile, date, &at) {
            Ok((doc, opened)) => {
                let notice = match opened {
                    Opened::Normal => None,
                    Opened::Recovered => Some(Notice::Info(
                        "Recovered writing that hadn't been saved yet.".into(),
                    )),
                    Opened::Conflict { unsaved_seq } => Some(Notice::Info(
                        format!(
                            "This page changed outside pile while you had unsaved writing. \
                             Your version is kept: pile history {} --seq {unsaved_seq}",
                            doc.path().display()
                        )
                        .into(),
                    )),
                };
                (Some(doc), notice)
            }
            Err(error) => (
                None,
                Some(Notice::Error(
                    format!("Couldn't open today's page: {error}").into(),
                )),
            ),
        };
        let body = doc
            .as_ref()
            .map(|d| d.body().to_owned())
            .unwrap_or_default();
        let readonly = doc.is_none();
        self.doc = doc;
        self.date = date;
        self.notice = notice;
        self.editor.update(cx, |editor, cx| {
            editor.set_value(body.clone(), window, cx);
            editor.set_readonly(readonly, cx);
            editor.set_selected_range(body.len()..body.len(), cx);
            editor.focus(window, cx);
        });
        window.set_window_title(&date.strftime("%A, %-d %B").to_string());
        cx.notify();
    }

    /// The text in the editor.
    pub fn body(&self, cx: &gpui_kit::App) -> String {
        self.editor.read(cx).value().to_string()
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
        self.last_change = Instant::now();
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
        let unsaved = self.doc.as_ref().is_some_and(Doc::is_unsaved);
        if unsaved && self.last_change.elapsed() >= SAVE_AFTER {
            self.save(cx);
        } else if self.unsynced && self.last_sync.elapsed() >= SYNC_EVERY {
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
        match doc.update(&body, batch.src, &batch.t0, &now()) {
            Ok(()) => self.unsynced = true,
            Err(error) => self.fail("Couldn't record your writing", error, cx),
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.as_mut() else {
            return;
        };
        match doc.save(&now()) {
            Ok(_) => {
                self.unsynced = false;
                self.last_sync = Instant::now();
                if matches!(self.notice, Some(Notice::Error(_))) {
                    self.notice = None;
                    cx.notify();
                }
            }
            Err(error) => self.fail("Couldn't save", error, cx),
        }
    }

    fn sync(&mut self, cx: &mut Context<Self>) {
        let result = self.doc.as_ref().map_or(Ok(()), Doc::sync);
        match result {
            Ok(()) => {
                self.unsynced = false;
                self.last_sync = Instant::now();
            }
            Err(error) => self.fail("Couldn't sync the edit log", error, cx),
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
            self.fail("Couldn't save", error, cx);
        }
    }

    /// Records the source of the next change. Pending typing is recorded first so a batch never
    /// mixes sources.
    fn tag(&mut self, src: Src, cx: &mut Context<Self>) {
        self.flush(cx);
        self.next_src = src;
    }

    fn fail(&mut self, what: &str, error: std::io::Error, cx: &mut Context<Self>) {
        self.notice = Some(Notice::Error(format!("{what}: {error}").into()));
        cx.notify();
    }
}

impl Render for Pad {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = Theme::global(cx).tokens.colors;
        let notice = self.notice.as_ref().map(|notice| {
            let (text, color) = match notice {
                Notice::Info(text) => (text.clone(), tokens.muted_foreground),
                Notice::Error(text) => (text.clone(), tokens.destructive),
            };
            div()
                .w_full()
                .px_4()
                .py_2()
                .text_sm()
                .text_color(color)
                .child(text)
        });
        div()
            .id("pad")
            .size_full()
            .flex()
            .flex_col()
            .bg(tokens.background)
            .text_color(tokens.foreground)
            .text_size(px(17.))
            .capture_action(cx.listener(|this, _: &Undo, _, cx| this.tag(Src::Undo, cx)))
            .capture_action(cx.listener(|this, _: &Redo, _, cx| this.tag(Src::Redo, cx)))
            .capture_action(cx.listener(|this, _: &Paste, _, cx| this.tag(Src::Paste, cx)))
            .on_action(cx.listener(|this, _: &Today, window, cx| this.go_today(window, cx)))
            .on_action(cx.listener(|this, _: &Save, _, cx| this.flush_and_save(cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.editor.update(cx, |e, cx| e.focus(window, cx))
                }),
            )
            .children(notice)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .justify_center()
                    .pt(px(56.))
                    .child(
                        div()
                            .w(px(COLUMN))
                            .max_w_full()
                            .h_full()
                            .child(Editor::new(&self.editor)),
                    ),
            )
    }
}
