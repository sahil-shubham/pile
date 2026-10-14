//! Threads in the page (`docs/PLAN-threads.md`). ⌘L makes a thread note about the selection (or
//! the caret's spot) and opens it in a card under that line: a second, embedded page, so writing
//! in it is writing in a note, with everything the page does. ⌘↩ in a thread note, in the card or
//! opened as a page, sends the note as it is now; the answer streams into it as text from
//! elsewhere (`Pad::insert_elsewhere`), so the caret and undo stay yours.
//!
//! The agent's events arrive over a channel taken in once a frame while an answer streams, and not
//! at all otherwise (as `ask` did).

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use gpui_kit::base::input::Editor;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, EventEmitter, MouseButton, SharedString, Subscription, Window,
    anchored, deferred, div, point, px,
};
use pile_agent::{Config, Event, Question, Session};
use pile_core::time::now;
use pile_core::{Doc, Page, Src};

use super::{AgesState, Pad, Shown, day_title, file_name, in_view, paint_block_caret};
use crate::agent::{self, Setup, SetupEvent};
use crate::style::Style;
use crate::thread::{self, Meta};
use crate::vim;
use crate::{IndentItem, NewLine, OutdentItem, SendQuestion, StopAnswer};

/// How often the agent's events are taken in while an answer streams: once a frame.
const POLL: Duration = Duration::from_millis(16);

/// Where a thread's answer stands.
#[derive(Clone, Debug, PartialEq)]
pub enum ThreadStatus {
    Idle,
    /// Streaming in; the tool it used last, if any ("read_file days/2026-10-14.md").
    Answering {
        tool: Option<String>,
    },
    Stopped,
    Failed(String),
}

/// The thread of the note this page shows, when it's a thread note.
pub(super) struct NoteThread {
    meta: Meta,
    session: Option<Session>,
    events: Option<mpsc::Receiver<Event>>,
    /// Where the answer goes, while one streams in.
    answer_at: Option<usize>,
    status: ThreadStatus,
    polling: bool,
    setup: Option<(Entity<Setup>, Subscription)>,
}

/// The card under a line of the page, with a thread note in it.
pub(super) struct ThreadCard {
    pad: Entity<Pad>,
    /// Where in the page it hangs from: the end of the selection, or the caret.
    anchor: usize,
    open: bool,
    _events: Subscription,
}

/// What an embedded page (a card's) tells the page it's in.
pub enum PadEvent {
    /// Esc: back to the page.
    CloseCard,
    /// An answer finished (or stopped, or failed).
    AnswerEnded,
}

impl EventEmitter<PadEvent> for Pad {}

impl Pad {
    /// When the shown file is a thread note, its thread; called as a document loads.
    pub(super) fn load_thread(&mut self, path: Option<&Path>) {
        self.thread = path
            .filter(|path| thread::is_note(self.pile.root(), path))
            .map(|path| {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                let id = pile_core::doc::doc_id(&Page::parse(&text), path, &self.pile.private());
                NoteThread {
                    meta: thread::load_meta(&self.pile.private(), &id),
                    session: None,
                    events: None,
                    answer_at: None,
                    status: ThreadStatus::Idle,
                    polling: false,
                    setup: None,
                }
            });
    }

    /// Where the shown thread's answer stands; `None` when this isn't a thread note.
    pub fn thread_status(&self) -> Option<&ThreadStatus> {
        self.thread.as_ref().map(|t| &t.status)
    }

    /// The open card's page, if a card is open.
    pub fn thread_card(&self) -> Option<&Entity<Pad>> {
        self.thread_card
            .as_ref()
            .filter(|card| card.open)
            .map(|card| &card.pad)
    }

    /// The model setup, while it's asked for.
    pub fn agent_setup(&self) -> Option<&Entity<Setup>> {
        self.thread
            .as_ref()
            .and_then(|t| t.setup.as_ref())
            .map(|(setup, _)| setup)
    }

    /// Blocks until the agent has answered everything sent and its events are in. For tests.
    pub fn settle_thread(&self) {
        if let Some(session) = self.thread.as_ref().and_then(|t| t.session.as_ref()) {
            session.settle();
        }
    }

    /// ⌘L: a new thread about the selection, or the caret's spot, in a card under that line.
    /// With a card open, back into it; with one closed where the caret is, open again.
    pub(super) fn start_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.embedded {
            return;
        }
        let selection = self.editor.read(cx).selected_range();
        if let Some(card) = self
            .thread_card
            .as_mut()
            .filter(|c| c.open || c.anchor == selection.end)
        {
            card.open = true;
            let pad = card.pad.clone();
            pad.update(cx, |pad, cx| pad.focus_editor(window, cx));
            cx.notify();
            return;
        }
        let (Some(page), Some(shown)) = (self.path(), self.shown.clone()) else {
            return;
        };
        let quote = self.editor.read(cx).selected_text().to_string();
        let at = now();
        let note = thread::new_note_path(self.pile.root(), &at);
        let title = match &shown {
            Shown::Day(date) => day_title(*date),
            Shown::File(path) => file_name(path),
        };
        let opening = thread::opening(&note, Some((&page, &title)), Some(&quote));
        let made = std::fs::create_dir_all(note.parent().expect("in threads/"))
            .and_then(|()| Doc::create_page(&note, &self.pile.private(), &opening, &at));
        let id = match made {
            Ok(Some(id)) => id,
            Ok(None) => return,
            Err(error) => {
                self.notice = Some(format!("Couldn't start a thread: {error}").into());
                cx.notify();
                return;
            }
        };
        let about = page
            .strip_prefix(self.pile.root())
            .unwrap_or(&page)
            .display()
            .to_string();
        let _ = thread::save_meta(&self.pile.private(), &id, &Meta { about: Some(about) });

        let pile = self.pile.clone();
        let pad = cx.new(|cx| Pad::embedded(pile, note, window, cx));
        let events = cx.subscribe_in(&pad, window, |this, pad, event, window, cx| match event {
            PadEvent::CloseCard => this.close_card(window, cx),
            PadEvent::AnswerEnded => {
                // A card closed while its answer came in is let go once the answer is in.
                if this
                    .background
                    .iter()
                    .any(|p| p.entity_id() == pad.entity_id())
                {
                    pad.update(cx, |pad, cx| pad.close(cx));
                    this.background.retain(|p| p.entity_id() != pad.entity_id());
                }
            }
        });
        pad.update(cx, |pad, cx| pad.focus_editor(window, cx));
        if let Some(old) = self.thread_card.take() {
            self.let_go(old.pad, cx);
        }
        self.thread_card = Some(ThreadCard {
            pad,
            anchor: selection.end,
            open: true,
            _events: events,
        });
        cx.notify();
    }

    /// A card no longer shown: closed now, or once its answer is in.
    fn let_go(&mut self, pad: Entity<Pad>, cx: &mut Context<Self>) {
        let answering = pad
            .read(cx)
            .thread
            .as_ref()
            .is_some_and(|t| matches!(t.status, ThreadStatus::Answering { .. }));
        if answering {
            self.background.push(pad);
        } else {
            pad.update(cx, |pad, cx| pad.close(cx));
        }
    }

    /// The page's card goes (another page is shown here).
    pub(super) fn release_card(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.thread_card.take() {
            self.let_go(card.pad, cx);
        }
    }

    /// The window is closing: every card's note to the disk, answers or not.
    pub(super) fn close_cards(&mut self, cx: &mut Context<Self>) {
        let cards = self.thread_card.take().map(|card| card.pad);
        for pad in cards
            .into_iter()
            .chain(std::mem::take(&mut self.background))
        {
            pad.update(cx, |pad, cx| pad.close(cx));
        }
    }

    /// Esc in the card: it closes and the caret is back in the page. ⌘L where it hung opens it
    /// again.
    pub(super) fn close_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.thread_card.as_mut() {
            card.open = false;
            card.pad.update(cx, |pad, cx| pad.flush_and_save(cx));
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// The caret into this page's editor, at the end for a thread note just opened.
    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fresh = self.embedded && self.batch.is_none() && self.sent == 0;
        self.editor.update(cx, |editor, cx| {
            if fresh {
                let end = editor.text().len();
                editor.set_selected_range(end..end, cx);
            }
            editor.focus(window, cx);
        });
        self.sync_caret(cx);
    }

    /// Everything to the disk and the writer closed: the page is going away.
    pub(super) fn close(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.thread.as_ref().and_then(|t| t.session.as_ref()) {
            session.stop();
        }
        self.flush_and_save(cx);
        self.close_doc(cx);
    }

    /// ⌘↩ in a thread note: sends the note as it is now. Without a model yet, the setup first.
    pub(super) fn send_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.as_ref() else {
            return;
        };
        if matches!(thread.status, ThreadStatus::Answering { .. }) || self.writer.is_none() {
            return;
        }
        let about = thread.meta.about.clone();
        let Some(endpoint) = agent::endpoint(cx) else {
            return self.show_setup(window, cx);
        };
        self.flush(cx);
        let body = self.body(cx);
        if body.trim().is_empty() {
            return;
        }
        let agent = match &self.ages {
            AgesState::Ready(ages) => ages.written_by(Src::Agent),
            AgesState::Loading { .. } => Vec::new(),
        };
        let root = self.pile.root().to_path_buf();
        let note = self.path().expect("a thread note has a path");
        let question = Question {
            note: note
                .strip_prefix(&root)
                .unwrap_or(&note)
                .display()
                .to_string(),
            note_text: body.clone(),
            agent,
            page_text: about
                .as_ref()
                .and_then(|page| std::fs::read_to_string(root.join(page)).ok()),
            page: about,
        };

        // The reply's place: a heading, the answer after it, and a blank line at the end where
        // the caret goes for what you write next.
        let separator = match () {
            _ if body.ends_with("\n\n") => "",
            _ if body.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let heading = format!("{separator}{}\n\n", thread::reply_heading(&now()));
        let end = body.len();
        let answer_at = end + self.insert_elsewhere(end, &heading, Src::Meta, window, cx);
        let after = self.insert_elsewhere(answer_at, "\n\n", Src::Meta, window, cx);
        let caret = answer_at + after;
        self.editor
            .update(cx, |editor, cx| editor.set_selected_range(caret..caret, cx));

        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        if thread.session.is_none() {
            let (tx, rx) = mpsc::channel();
            let config = Config {
                endpoint,
                root: root.clone(),
                threads: self.pile.private().join("threads"),
            };
            thread.session = Some(Session::spawn(config, move |event| {
                let _ = tx.send(event);
            }));
            thread.events = Some(rx);
        }
        if let Some(session) = &thread.session {
            session.ask(question);
        }
        thread.answer_at = Some(answer_at);
        thread.status = ThreadStatus::Answering { tool: None };
        self.poll_thread(window, cx);
        cx.notify();
    }

    /// ⌘.: stops the answer at once; what arrived stays.
    pub(super) fn stop_thread(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        if let (Some(session), ThreadStatus::Answering { .. }) = (&thread.session, &thread.status) {
            session.stop();
            thread.status = ThreadStatus::Stopped;
            thread.answer_at = None;
            cx.emit(PadEvent::AnswerEnded);
            cx.notify();
        }
    }

    fn show_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pile = self.pile.clone();
        let setup = cx.new(|cx| Setup::new(pile, window, cx));
        let sub = cx.subscribe_in(&setup, window, |this, _, event, window, cx| match event {
            // Back to the note; ⌘↩ sends it.
            SetupEvent::Connected => {
                if let Some(thread) = this.thread.as_mut() {
                    thread.setup = None;
                }
                this.editor.update(cx, |e, cx| e.focus(window, cx));
                cx.notify();
            }
        });
        setup.update(cx, |setup, cx| setup.focus_in(window, cx));
        if let Some(thread) = self.thread.as_mut() {
            thread.setup = Some((setup, sub));
        }
        cx.notify();
    }

    fn poll_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.as_mut().filter(|t| !t.polling) else {
            return;
        };
        thread.polling = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                match this.update_in(cx, |pad, window, cx| pad.take_thread_events(window, cx)) {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    /// Takes in what the agent sent; returns whether to keep polling.
    fn take_thread_events(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(thread) = self.thread.as_ref() else {
            return false;
        };
        let events: Vec<Event> = thread
            .events
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            self.on_thread_event(event, window, cx);
        }
        let Some(thread) = self.thread.as_mut() else {
            return false;
        };
        let answering = matches!(thread.status, ThreadStatus::Answering { .. });
        thread.polling = answering;
        answering
    }

    fn on_thread_event(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        // After ⌘. the note has let go; late pieces of the stopped answer are dropped.
        let ThreadStatus::Answering { tool } = &mut thread.status else {
            return;
        };
        match event {
            Event::Text(text) => {
                if let Some(at) = thread.answer_at {
                    let added = self.insert_elsewhere(at, &text, Src::Agent, window, cx);
                    if let Some(thread) = self.thread.as_mut() {
                        thread.answer_at = Some(at + added);
                    }
                }
                return;
            }
            Event::Tool { name, detail } => {
                *tool = Some(format!("{name} {detail}").trim().to_owned());
                cx.notify();
                return;
            }
            Event::Done => thread.status = ThreadStatus::Idle,
            Event::Stopped => thread.status = ThreadStatus::Stopped,
            Event::Failed(error) => thread.status = ThreadStatus::Failed(error),
        }
        thread.answer_at = None;
        cx.emit(PadEvent::AnswerEnded);
        cx.notify();
    }

    /// Keeps the answer's place on the same text through an edit of yours (`from..to` replaced by
    /// `inserted` bytes).
    pub(super) fn map_answer_place(&mut self, from: usize, to: usize, inserted: usize) {
        let Some(at) = self.thread.as_mut().and_then(|t| t.answer_at.as_mut()) else {
            return;
        };
        if *at >= to {
            *at = *at + inserted - (to - from);
        } else if *at > from {
            *at = from + inserted;
        }
    }

    /// Esc in a card's page: closes the card, unless Vim (or the `[[` list) has a use for it.
    pub(super) fn card_key(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stroke = &event.keystroke;
        if !self.embedded
            || stroke.key != "escape"
            || stroke.modifiers.modified()
            || !self.editor_focused(window, cx)
        {
            return false;
        }
        if let Some(vim) = &self.vim
            && (vim.mode() != vim::Mode::Normal || vim.status().is_some())
        {
            return false;
        }
        cx.emit(PadEvent::CloseCard);
        true
    }

    /// What a thread note shows under it: the setup, or how the answer stands, or the keys.
    pub(super) fn thread_footer(&self, style: &Style) -> Option<AnyElement> {
        let thread = self.thread.as_ref()?;
        if let Some((setup, _)) = &thread.setup {
            return Some(setup.clone().into_any_element());
        }
        let p = style.palette;
        let (text, color): (SharedString, _) = match &thread.status {
            ThreadStatus::Answering { tool: Some(tool) } => {
                (format!("{tool} · ⌘. to stop").into(), p.muted)
            }
            ThreadStatus::Answering { tool: None } => ("Answering… · ⌘. to stop".into(), p.muted),
            ThreadStatus::Stopped => ("Stopped · ⌘↩ to send".into(), p.muted),
            ThreadStatus::Failed(error) => (error.clone().into(), p.danger),
            ThreadStatus::Idle if self.embedded => ("⌘↩ to send · Esc to go back".into(), p.faint),
            ThreadStatus::Idle => ("⌘↩ to send".into(), p.faint),
        };
        Some(
            div()
                .flex_none()
                .px(style.space.chrome)
                .py_1()
                .text_size(style.type_.small_size)
                .text_color(color)
                .child(text)
                .into_any_element(),
        )
    }

    /// The thread actions, wherever a thread note is shown.
    pub(super) fn thread_actions<E: InteractiveElement>(
        &self,
        element: E,
        cx: &mut Context<Self>,
    ) -> E {
        element
            .on_action(
                cx.listener(|this, _: &SendQuestion, window, cx| this.send_thread(window, cx)),
            )
            .on_action(cx.listener(|this, _: &StopAnswer, _, cx| this.stop_thread(cx)))
    }

    /// A card's page: the note's editor and what goes with it, without the window around it.
    pub(super) fn render_embedded(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let style = Style::get(cx).clone();
        let block = self.block_caret(window, cx);
        let link_menu = self.render_link_menu(&style, window, cx);
        let footer = self.thread_footer(&style);
        let page = self.edit_actions(
            div()
                .id("thread-note")
                .size_full()
                .flex()
                .flex_col()
                .font_family(style.type_.body_family.clone())
                .text_size(style.type_.body_size)
                .line_height(gpui_kit::relative(style.type_.line_height)),
            cx,
        );
        self.thread_actions(page, cx)
            .on_action(cx.listener(|this, _: &NewLine, window, cx| this.new_line(window, cx)))
            .on_action(
                cx.listener(|this, _: &IndentItem, window, cx| this.indent_item(false, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OutdentItem, window, cx| this.indent_item(true, window, cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(style.space.chrome)
                    .pt_2()
                    .child(Editor::new(&self.editor))
                    .when(block, |d| {
                        d.child(paint_block_caret(self.editor.clone(), &style))
                    })
                    .children(link_menu),
            )
            .children(footer)
            .into_any_element()
    }

    /// The open card, under the line it hangs from (over the text below it; above when there's
    /// no room below), as wide as the column.
    pub(super) fn render_thread_card(
        &self,
        width: gpui_kit::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = self.thread_card.as_ref().filter(|c| c.open)?;
        let editor = self.editor.read(cx);
        let anchor = card.anchor.min(editor.text().len());
        let at = editor.range_to_bounds(&(anchor..anchor))?;
        if !in_view(at, editor.input_bounds()) {
            return None;
        }
        let left = editor.input_bounds().left();
        let style = Style::get(cx);
        let p = style.palette;
        let height = (window.viewport_size().height * 0.45).max(px(220.));
        let card = div()
            .id("thread-card")
            .w(width)
            .h(height)
            .flex()
            .flex_col()
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(6.))
            .shadow_md()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card.pad.clone());
        Some(
            deferred(
                anchored()
                    .position(point(left, at.bottom() + px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
