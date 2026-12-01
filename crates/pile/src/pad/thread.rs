//! Threads in the page (`docs/PLAN-threads.md`). ⌘L makes a thread note about the selection (or
//! the caret's spot) and opens it in a card under that line: a second, embedded page, so writing
//! in it is writing in a note, with everything the page does. ⌘↩ in a thread note, in the card or
//! opened as a page, sends the note as it is now; the answer streams into it as text from
//! elsewhere (`Pad::insert_elsewhere`), so the caret and undo stay yours.
//!
//! Where each thread sits is kept in the editor's text as it's edited (`map_page_threads`) and
//! saved as body offsets, after pile's frontmatter, so a saved place needs no frontmatter.
//!
//! The agent's events arrive over a channel taken in once a frame while an answer streams, and not
//! at all otherwise (as `ask` did).

use std::cell::Cell;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, EntityId, EventEmitter, MouseButton, SharedString,
    Subscription, Window, anchored, canvas, deferred, div, point, px,
};
use pile_agent::{Config, Event, Question, Session};
use pile_core::time::now;
use pile_core::{Doc, Page, Src};
use pile_editor::HostMark;
use pile_markdown::rangeset::{Entry, RangeSet};
use pile_markdown::{Assoc, Selection};
use pile_vim as vim;

use super::{AgesState, Lasts, Pad, in_view, row_height};
use crate::agent::{self, Setup, SetupEvent};
use crate::sidebar::ThreadItem;
use crate::style::Style;
use crate::thread::{self, Meta};
use crate::{SendQuestion, StopAnswer};

/// How often the agent's events are taken in while an answer streams: once a frame.
const POLL: Duration = Duration::from_millis(16);

/// Empty rows a card keeps under its note's last line: the room you write in. The card is as tall
/// as its note plus this room (up to its cap), so typing grows the card instead of scrolling it;
/// once at the cap, the line you write on stays this far above the card's bottom.
pub(super) const CARD_ROOM: usize = 2;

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

/// A thread about the page shown, and where it sits now.
struct PageThread {
    id: String,
    meta: Meta,
    /// Its text in the editor's text, or an empty range for a spot; `None` once that text is gone
    /// from the page.
    place: Option<Range<usize>>,
}

/// The threads about the page shown.
#[derive(Default)]
pub(super) struct PageThreads {
    list: Vec<PageThread>,
    /// Places moved since they were last saved.
    dirty: bool,
}

/// The card under a line of the page, with a thread note in it.
pub(super) struct ThreadCard {
    pad: Entity<Pad>,
    /// The thread it shows.
    id: String,
    open: bool,
    /// Where its line was the last time the page had it laid out (`render_thread_card`).
    placed: Cell<Placed>,
    _events: Subscription,
}

/// Where a card's line was when last looked for.
#[derive(Clone, Copy)]
enum Placed {
    /// Laid out and in view there (`None`: not looked for yet).
    Here(Option<gpui_kit::Bounds<gpui_kit::Pixels>>),
    /// Off screen, or not laid out twice in a row.
    Lost,
}

/// What an embedded page (a card's) tells the page it's in.
pub enum PadEvent {
    /// Esc: back to the page.
    CloseCard,
    /// ⌘⌫: this thread goes.
    DeleteThread,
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
                let id = pile_core::doc::doc_id(&Page::parse(&text), path, &self.pile);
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

    /// The page a thread note is about.
    pub(super) fn thread_about(&self) -> Option<PathBuf> {
        Some(self.pile.root().join(self.thread_about_name()?))
    }

    /// The page a thread note is about, as its note names it (relative to the pile).
    pub(super) fn thread_about_name(&self) -> Option<&String> {
        self.thread.as_ref()?.meta.about.as_ref()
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

    /// Where each thread about the page sits now in its body, newest first.
    pub fn thread_places(&self, cx: &App) -> Vec<Option<Range<usize>>> {
        let start = self.body_start(cx);
        self.page_threads
            .list
            .iter()
            .map(|t| {
                let place = t.place.clone()?;
                Some(place.start.saturating_sub(start)..place.end.saturating_sub(start))
            })
            .collect()
    }

    /// The threads about the page shown, newest first, as the Threads tab lists them: what each
    /// is about and when it started.
    pub fn thread_items(&self, cx: &App) -> Vec<ThreadItem> {
        let today = now().date();
        let text = self.editor.read(cx).text();
        let first_line = text.line_of(self.body_start(cx));
        self.page_threads
            .list
            .iter()
            .map(|t| {
                let quote = t
                    .meta
                    .quote
                    .as_ref()
                    .map(|q| q.exact.trim())
                    .filter(|q| !q.is_empty());
                let label = match (quote, &t.place) {
                    (Some(q), _) => q.lines().next().unwrap_or(q).chars().take(80).collect(),
                    (None, Some(place)) => {
                        let line = text.line_of(place.start.min(text.len())) - first_line;
                        format!("A spot on line {}", line + 1)
                    }
                    (None, None) => "A spot".to_owned(),
                };
                let when = t
                    .meta
                    .started
                    .as_deref()
                    .and_then(|s| s.parse::<jiff::Timestamp>().ok())
                    .map(|at| at.to_zoned(jiff::tz::TimeZone::system()))
                    .map(|at| {
                        if at.date() == today {
                            at.strftime("%H:%M").to_string()
                        } else {
                            at.strftime("%-d %b").to_string()
                        }
                    })
                    .unwrap_or_default();
                ThreadItem {
                    id: t.id.clone(),
                    label: label.into(),
                    when: when.into(),
                    removed: t.place.is_none(),
                }
            })
            .collect()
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

    /// The shown page, relative to the pile, when threads can be about it.
    fn page_rel(&self) -> Option<String> {
        if self.embedded {
            return None;
        }
        let path = self.path()?;
        let rel = path.strip_prefix(self.pile.root()).unwrap_or(&path);
        Some(rel.display().to_string())
    }

    /// The threads about the page just loaded, found again in its body.
    pub(super) fn load_page_threads(&mut self, cx: &mut Context<Self>) {
        let body = self.body(cx);
        let start = self.body_start(cx);
        let list = self
            .page_rel()
            .map(|page| thread::about(&self.pile.private(), &page))
            .unwrap_or_default();
        let mut dirty = false;
        let list = list
            .into_iter()
            .map(|(id, meta)| {
                let saved = meta.range.map(|[s, e]| s..e);
                let found = match (&saved, &meta.quote) {
                    (Some(range), Some(quote)) if !meta.removed => {
                        thread::refind(&body, range, quote)
                    }
                    _ => None,
                };
                dirty |= found != saved || (found.is_none() && !meta.removed);
                let place = found.map(|p| p.start + start..p.end + start);
                PageThread { id, meta, place }
            })
            .collect();
        self.page_threads.list = list;
        self.page_threads.dirty = dirty;
        self.refresh_marks(cx);
    }

    /// Moves every thread's place through an edit of the page.
    pub(super) fn map_page_threads(
        &mut self,
        from: usize,
        to: usize,
        inserted: usize,
        cx: &mut Context<Self>,
    ) {
        let mut moved = false;
        let mut gone = false;
        for t in &mut self.page_threads.list {
            if let Some(place) = &t.place {
                let next = thread::map_place(place, from, to, inserted);
                gone |= next.is_none();
                moved |= next.as_ref() != Some(place);
                t.place = next;
            }
        }
        if moved {
            self.page_threads.dirty = true;
        }
        if gone {
            self.refresh_marks(cx);
            self.update_sidebar(cx);
        }
    }

    /// Writes where the threads sit now in the body, with their text and a little around it.
    pub(super) fn save_page_threads(&mut self, cx: &mut Context<Self>) {
        if !self.page_threads.dirty {
            return;
        }
        self.page_threads.dirty = false;
        let body = self.body(cx);
        let start = self.body_start(cx);
        let private = self.pile.private();
        for t in &mut self.page_threads.list {
            let place = t
                .place
                .as_ref()
                .filter(|p| p.start >= start)
                .map(|p| p.start - start..p.end - start);
            match place {
                Some(place) if place.end <= body.len() => {
                    t.meta.range = Some([place.start, place.end]);
                    t.meta.quote = Some(thread::quote_at(&body, &place));
                    t.meta.removed = false;
                }
                _ => t.meta.removed = true,
            }
            let _ = thread::save_meta(&private, &t.id, &t.meta);
        }
    }

    /// What pile draws over the text, as the editor's host marks, made again on every change
    /// (the places are pile's, mapped by `map_page_threads`): a highlighter's colour under each
    /// thread's text (`Palette::thread`, amber against the selection's blue, so a mark never
    /// reads as a selection), and in a thread note pile's own text (the quote it opens with, from
    /// the log) muted, so your words and the agent's stand apart from it. Called again when the
    /// style changes, so marks follow light and dark.
    pub(super) fn refresh_marks(&mut self, cx: &mut Context<Self>) {
        let palette = Style::get(cx).palette;
        let mut marks: Vec<Entry<HostMark>> = self
            .page_threads
            .list
            .iter()
            .filter_map(|t| t.place.clone().filter(|p| !p.is_empty()))
            .map(|place| Entry {
                from: place.start,
                to: place.end,
                value: HostMark {
                    background: Some(palette.thread),
                    text: None,
                },
            })
            .collect();
        if self.thread.is_some()
            && let AgesState::Ready(ages) = &self.ages
        {
            marks.extend(ages.written_by(Src::Meta).into_iter().map(|range| Entry {
                from: range.start,
                to: range.end,
                value: HostMark {
                    background: None,
                    text: Some(palette.muted),
                },
            }));
        }
        let len = self.editor.read(cx).text().len();
        marks.retain(|m| m.from < m.to && m.to <= len);
        if marks.is_empty() && self.editor.read(cx).host_marks().is_empty() {
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.set_host_marks(RangeSet::of(marks), cx));
    }

    /// The thread the caret is on: inside (or at either end of) its text, or on its spot's line;
    /// a selection, only when it's exactly a thread's text. The narrowest wins.
    fn thread_at(&self, cx: &Context<Self>) -> Option<String> {
        let editor = self.editor.read(cx);
        let main = editor.selection().main();
        let selection = main.from()..main.to();
        if !selection.is_empty() {
            return self
                .page_threads
                .list
                .iter()
                .find(|t| t.place.as_ref() == Some(&selection))
                .map(|t| t.id.clone());
        }
        let caret = selection.start;
        let text = editor.text();
        let line = text.line_of(caret);
        self.page_threads
            .list
            .iter()
            .filter_map(|t| {
                let place = t.place.as_ref()?;
                let on = if place.is_empty() {
                    text.line_of(place.start.min(text.len())) == line
                } else {
                    place.start <= caret && caret <= place.end
                };
                on.then_some((place.len(), &t.id))
            })
            .min_by_key(|(len, _)| *len)
            .map(|(_, id)| id.clone())
    }

    /// ⌘L: into the thread the caret is on, or a new thread about the selection (or the caret's
    /// spot) in a card under that line.
    pub(super) fn start_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.embedded {
            return;
        }
        crate::welcome::used(crate::welcome::Key::Ask, cx);
        if let Some(id) = self.thread_at(cx) {
            return self.open_card(&id, window, cx);
        }
        let Some(page) = self.page_rel() else {
            return;
        };
        let body = self.body(cx);
        let start = self.body_start(cx);
        let place = {
            let main = self.editor.read(cx).selection().main();
            main.from().max(start)..main.to().max(start)
        };
        let selection = place.start - start..place.end - start;
        let quote = body[selection.clone()].to_owned();
        let at = now();
        let note = thread::new_note_path(self.pile.root(), &at);
        let made = std::fs::create_dir_all(note.parent().expect("in threads/"))
            .and_then(|()| Doc::create_page(&note, &self.pile, &thread::opening(&quote), &at));
        let id = match made {
            Ok(Some(id)) => id,
            Ok(None) => return,
            Err(error) => {
                self.say(
                    format!("Couldn't start a thread: {error}"),
                    Lasts::UntilTyping,
                    cx,
                );
                return;
            }
        };
        let meta = Meta {
            about: Some(page),
            note: note
                .strip_prefix(self.pile.root())
                .ok()
                .map(|rel| rel.display().to_string()),
            started: Some(at.timestamp().to_string()),
            range: Some([selection.start, selection.end]),
            quote: Some(thread::quote_at(&body, &selection)),
            removed: false,
        };
        let _ = thread::save_meta(&self.pile.private(), &id, &meta);
        self.page_threads.list.insert(
            0,
            PageThread {
                id: id.clone(),
                meta,
                place: Some(place),
            },
        );
        self.refresh_marks(cx);
        self.update_sidebar(cx);
        self.open_card(&id, window, cx);
    }

    /// Shows thread `id`'s card with the caret in it.
    pub(super) fn open_card(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread_card.as_ref().is_none_or(|card| card.id != id) {
            let Some(t) = self.page_threads.list.iter().find(|t| t.id == id) else {
                return;
            };
            let Some(note) = t.meta.note.as_ref().map(|n| self.pile.root().join(n)) else {
                return;
            };
            if !note.exists() {
                self.say(
                    format!("The thread's note isn't there: {}", note.display()),
                    Lasts::UntilTyping,
                    cx,
                );
                return;
            }
            // The note shown as a page in another window: that window comes forward.
            if let Some(w) = crate::windows::showing(&note, Some(cx.entity_id()), cx) {
                cx.defer(move |cx| crate::windows::bring_forward(&w, None, cx));
                return;
            }
            // A card let go while its answer comes in is the same card again.
            let held = self
                .background
                .iter()
                .position(|p| p.read(cx).path().as_deref() == Some(note.as_path()));
            let pad = match held {
                Some(ix) => self.background.remove(ix),
                None => {
                    let pile = self.pile.clone();
                    cx.new(|cx| Pad::embedded(pile, note, window, cx))
                }
            };
            let events =
                cx.subscribe_in(&pad, window, |this, pad, event, window, cx| match event {
                    PadEvent::CloseCard => this.close_card(window, cx),
                    PadEvent::DeleteThread => this.delete_thread(window, cx),
                    PadEvent::AnswerEnded => {
                        // A card let go while its answer came in is closed once the answer is in.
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
            self.release_card(cx);
            self.thread_card = Some(ThreadCard {
                pad,
                id: id.to_owned(),
                open: true,
                placed: Cell::new(Placed::Here(None)),
                _events: events,
            });
        }
        if let Some(card) = self.thread_card.as_mut() {
            card.open = true;
            card.placed.set(Placed::Here(None));
            let pad = card.pad.clone();
            pad.update(cx, |pad, cx| pad.focus_editor(window, cx));
        }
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

    /// The page's card goes (another page or thread is shown here).
    pub(super) fn release_card(&mut self, cx: &mut Context<Self>) {
        if let Some(card) = self.thread_card.take() {
            self.let_go(card.pad, cx);
        }
    }

    /// This page's cards, open, closed or let go, with the note at `path`; `except` (a pad being
    /// updated) is passed over.
    fn cards_on<'a>(
        &'a self,
        path: &'a Path,
        except: Option<EntityId>,
        cx: &'a App,
    ) -> impl Iterator<Item = &'a Entity<Pad>> + 'a {
        self.thread_card
            .iter()
            .map(|card| &card.pad)
            .chain(&self.background)
            .filter(move |pad| Some(pad.entity_id()) != except)
            .filter(move |pad| pad.read(cx).path().as_deref() == Some(path))
    }

    /// Whether one of this page's cards has the note at `path` while its answer comes in: it
    /// can't open as a page until the answer is in.
    pub(crate) fn answering_into(&self, path: &Path, except: Option<EntityId>, cx: &App) -> bool {
        self.cards_on(path, except, cx).any(|pad| {
            matches!(
                pad.read(cx).thread_status(),
                Some(ThreadStatus::Answering { .. })
            )
        })
    }

    /// The note at `path` is opening as a page: this page's card on it closes.
    pub(crate) fn close_card_on(
        &mut self,
        path: &Path,
        except: Option<EntityId>,
        cx: &mut Context<Self>,
    ) {
        if self
            .thread_card
            .as_ref()
            .is_some_and(|card| self.cards_on(path, except, cx).any(|p| *p == card.pad))
        {
            self.release_card(cx);
            cx.notify();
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

    /// Esc in the card, or a click in the page: it closes and the caret is in the page. ⌘L on
    /// the thread opens it again, with the note as it was and no setup (⌘↩ asks for that again).
    pub(super) fn close_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(card) = self.thread_card.as_mut() {
            card.open = false;
            card.pad.update(cx, |pad, cx| {
                pad.drop_setup(cx);
                pad.flush_and_save(cx);
            });
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// The caret into this page's editor, at the end for a thread note just opened.
    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fresh = self.embedded && self.batch.is_none() && self.outbox.sent() == 0;
        if fresh {
            let end = self.editor.read(cx).text().len();
            self.select(Selection::cursor(end), true, cx);
        }
        self.focus_page(window, cx);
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
        // What the agent wrote, as places in the note's body.
        let start = self.body_start(cx);
        let agent = match &self.ages {
            AgesState::Ready(ages) => ages
                .written_by(Src::Agent)
                .into_iter()
                .filter(|r| r.start >= start)
                .map(|r| r.start - start..r.end - start)
                .collect(),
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

        // The reply's place: after a blank line, with another blank line after it where the caret
        // goes for what you write next. Who wrote what is shown from the log, not by a heading.
        let separator = match () {
            _ if body.ends_with("\n\n") => "",
            _ if body.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let end = self.editor.read(cx).text().len();
        let answer_at = end + self.insert_external(end, separator, Src::Meta, cx);
        let after = self.insert_external(answer_at, "\n\n", Src::Meta, cx);
        let caret = answer_at + after;
        self.select(Selection::cursor(caret), true, cx);

        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        if thread.session.is_none() {
            let (tx, rx) = mpsc::channel();
            let config = Config {
                endpoint,
                root: root.clone(),
                threads: self.pile.private().join("threads"),
                manual: crate::manual::for_agent(cx),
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
            // Back to the note; ⌘↩ sends it. Esc: back to the note too, the question as it was.
            SetupEvent::Connected | SetupEvent::Closed => {
                this.drop_setup(cx);
                this.focus_page(window, cx);
            }
        });
        setup.update(cx, |setup, cx| setup.focus_in(window, cx));
        if let Some(thread) = self.thread.as_mut() {
            thread.setup = Some((setup, sub));
        }
        cx.notify();
    }

    /// The setup goes, if it's shown; only ⌘↩ shows it again.
    fn drop_setup(&mut self, cx: &mut Context<Self>) {
        if let Some(thread) = self.thread.as_mut()
            && thread.setup.take().is_some()
        {
            cx.notify();
        }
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

    fn on_thread_event(&mut self, event: Event, _window: &mut Window, cx: &mut Context<Self>) {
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
                    let added = self.insert_external(at, &text, Src::Agent, cx);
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

    /// In a card's page, Esc closes the card (unless Vim or the `[[` list has a use for it) and
    /// ⌘⌫ deletes the thread.
    pub(super) fn card_key(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stroke = &event.keystroke;
        if !self.embedded || !self.editor_focused(window, cx) {
            return false;
        }
        let mods = stroke.modifiers;
        if stroke.key == "backspace" && mods.platform && !mods.shift && !mods.alt && !mods.control {
            cx.emit(PadEvent::DeleteThread);
            return true;
        }
        if stroke.key != "escape" || mods.modified() {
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

    /// ⌘⌫ in the card: the thread goes. Its note is moved to the Trash (so it can be put back),
    /// its place and record in `.pile/` are dropped, and the caret is back in the page.
    pub(super) fn delete_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.thread_card.take() else {
            return;
        };
        let note = card.pad.read(cx).path();
        // Everything to the disk and the writer closed before the file moves.
        card.pad.update(cx, |pad, cx| pad.close(cx));
        let trashed = match (note, thread::trash_dir(cx)) {
            (Some(note), Some(bin)) => thread::trash(&note, &bin).map(|_| ()),
            _ => Err(std::io::Error::other("no Trash folder")),
        };
        if let Err(error) = trashed {
            self.say(
                format!("Couldn't move the thread's note to the Trash: {error}"),
                Lasts::UntilTyping,
                cx,
            );
            self.focus_editor(window, cx);
            return;
        }
        let _ = thread::remove_meta(&self.pile.private(), &card.id);
        self.page_threads.list.retain(|t| t.id != card.id);
        self.refresh_marks(cx);
        self.update_sidebar(cx);
        self.say("Thread deleted; its note is in the Trash", Lasts::Briefly, cx);
        self.focus_editor(window, cx);
        cx.notify();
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
            ThreadStatus::Idle if self.embedded => {
                ("⌘↩ to send · Esc to go back · ⌘⌫ to delete".into(), p.faint)
            }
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
        let link_menu = self.render_link_menu(&style, window, cx);
        let footer = self.thread_footer(&style);
        // As tall as the note as laid out for its text now (not as last laid out, which lags a
        // frame and made the card jump), plus the room you write in. The card caps it; past the
        // cap the note scrolls and the footer stays.
        let (content, row) = self.editor.update(cx, |note, _| {
            (px(note.measured_height(window)), row_height(note.style()))
        });
        let height = content.max(row) + row * CARD_ROOM as f32;
        let top = px(8.);
        let page = self.edit_actions(
            div()
                .id("thread-note")
                .w_full()
                .min_h_0()
                .flex_shrink(1.)
                .flex()
                .flex_col()
                .font_family(style.type_.body_family.clone())
                .text_size(style.type_.body_size)
                .line_height(gpui_kit::relative(style.type_.line_height)),
            cx,
        );
        self.thread_actions(page, cx)
            .child(
                div()
                    .relative()
                    .h(top + height)
                    .flex_shrink(1.)
                    .min_h_0()
                    .px(style.space.chrome)
                    .pt(top)
                    .child(self.editor.clone())
                    .children(self.paint_authors(&style, cx))
                    .children(link_menu)
                    .children(self.render_touch_menu(cx)),
            )
            .children(footer)
            .children(self.render_image_viewer(window))
            .into_any_element()
    }

    /// Who wrote each line of a thread note, from the edit log, as a bar left of it: the agent's
    /// in the accent colour, yours grey, pile's own (the quote) faint. Lines in a row by the same
    /// hand share one unbroken bar; a blank line ends it. Nothing is read from the text.
    pub(super) fn paint_authors(&self, style: &Style, cx: &App) -> Option<AnyElement> {
        self.thread.as_ref()?;
        let AgesState::Ready(ages) = &self.ages else {
            return None;
        };
        let agent = ages.written_by(Src::Agent);
        let meta = ages.written_by(Src::Meta);
        let p = style.palette;
        // The body's lines: pile's frontmatter is folded away above them.
        let body_start = self.body_start(cx);
        let body = self.body(cx);
        // Each line with its colour and whether it starts or ends its run.
        let mut lines: Vec<(Range<usize>, gpui_kit::Hsla, bool, bool)> = Vec::new();
        let mut start = body_start;
        let mut after_blank = true;
        for line in body.split_inclusive('\n') {
            let end = start + line.trim_end_matches('\n').len();
            let range = start..end;
            start += line.len();
            if line.trim().is_empty() {
                if let Some(last) = lines.last_mut() {
                    last.3 = true;
                }
                after_blank = true;
                continue;
            }
            let overlaps = |ranges: &[Range<usize>]| {
                ranges
                    .iter()
                    .any(|r| r.start < range.end && range.start < r.end)
            };
            let covered = |ranges: &[Range<usize>]| {
                ranges
                    .iter()
                    .any(|r| r.start <= range.start && range.end <= r.end)
            };
            let color = if overlaps(&agent) {
                p.accent.opacity(0.7)
            } else if covered(&meta) {
                p.faint
            } else {
                p.muted.opacity(0.6)
            };
            let first = after_blank || lines.last().is_none_or(|last| last.1 != color);
            if first && let Some(last) = lines.last_mut() {
                last.3 = true;
            }
            lines.push((range, color, first, false));
            after_blank = false;
        }
        if let Some(last) = lines.last_mut() {
            last.3 = true;
        }
        let editor = self.editor.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window, cx| {
                    let editor = editor.read(cx);
                    let Some(view) = editor.bounds() else {
                        return;
                    };
                    let shown = editor.visible_range();
                    for (range, color, first, last) in &lines {
                        // Only the part laid out this frame has bounds: a run that starts above
                        // the view is drawn from the view's top, one that ends below it to its
                        // bottom.
                        let start = range.start.max(shown.start);
                        let end = range.end.min(shown.end);
                        if start > end {
                            continue;
                        }
                        let (Some(top), Some(bottom)) = (
                            editor.bounds_for_offset(start, Assoc::After),
                            editor.bounds_for_offset(end, Assoc::Before),
                        ) else {
                            continue;
                        };
                        let first = *first && start == range.start;
                        let last = *last && end == range.end;
                        let inset = |end: bool| if end { px(2.) } else { px(0.) };
                        let top = (top.top() + inset(first)).max(view.top());
                        let bottom = (bottom.bottom() - inset(last)).min(view.bottom());
                        if bottom <= top {
                            continue;
                        }
                        let bar = gpui_kit::Bounds {
                            origin: point(view.left() - px(9.), top),
                            size: gpui_kit::size(px(2.), bottom - top),
                        };
                        window.paint_quad(gpui_kit::fill(bar, *color));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    /// A dot left of the line each thread starts on: its text's first line, or its spot's.
    pub(super) fn paint_thread_dots(&self, style: &Style) -> Option<AnyElement> {
        let spots: Vec<usize> = self
            .page_threads
            .list
            .iter()
            .filter_map(|t| t.place.as_ref().map(|p| p.start))
            .collect();
        if spots.is_empty() {
            return None;
        }
        let color = style.palette.accent.opacity(0.8);
        let editor = self.editor.clone();
        Some(
            canvas(
                |_, _, _| (),
                move |_, _, window, cx| {
                    let editor = editor.read(cx);
                    let Some(view) = editor.bounds() else {
                        return;
                    };
                    for at in &spots {
                        let Some(line) = editor.bounds_for_offset(*at, Assoc::After) else {
                            continue;
                        };
                        if !in_view(line, view) {
                            continue;
                        }
                        let d = px(6.);
                        let dot = gpui_kit::Bounds {
                            origin: point(
                                view.left() - px(16.),
                                line.top() + (line.size.height - d) / 2.,
                            ),
                            size: gpui_kit::size(d, d),
                        };
                        window.paint_quad(gpui_kit::fill(dot, color).corner_radii(d / 2.));
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .into_any_element(),
        )
    }

    /// The open card, under the line its thread hangs from (over the text below it; moved up when
    /// there's no room below), as wide as the column and as tall as its note and the room to
    /// write in (`render_embedded`), up to 45 % of the window.
    pub(super) fn render_thread_card(
        &self,
        width: gpui_kit::Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let card = self.thread_card.as_ref().filter(|c| c.open)?;
        let place = self
            .page_threads
            .list
            .iter()
            .find(|t| t.id == card.id)
            .and_then(|t| t.place.clone());
        // A thread whose text is gone hangs from the caret.
        let editor = self.editor.read(cx);
        let anchor = place
            .map_or(editor.selection().main().head(), |p| p.end)
            .min(editor.text().len());
        let view = editor.bounds()?;
        let at = match editor.bounds_for_offset(anchor, Assoc::After) {
            Some(at) if in_view(at, view) => {
                card.placed.set(Placed::Here(Some(at)));
                at
            }
            Some(_) => {
                card.placed.set(Placed::Lost);
                return None;
            }
            // The page's rows are being laid out again (a click, an edit, the window coming
            // forward drops them until this frame's paint): the card stays where it was for this
            // frame, and the next places it from the new rows. Left out, it stayed out until
            // something drew again, and seemed to close and come back on its own. Once only: a
            // line still not laid out on the next frame is off screen.
            None => match card.placed.replace(Placed::Lost) {
                Placed::Here(last) => {
                    window.request_animation_frame();
                    last?
                }
                Placed::Lost => return None,
            },
        };
        let left = view.left();
        let style = Style::get(cx);
        let p = style.palette;
        let most = (window.viewport_size().height * 0.45).max(px(220.));
        // Until the note has been laid out once its rows aren't wrapped yet: the card is drawn
        // unseen for that frame, so it never shows at a height it's about to leave.
        let measured = card.pad.read(cx).editor.read(cx).bounds().is_some();
        if !measured {
            window.request_animation_frame();
        }
        let card = div()
            .id("thread-card")
            .debug_selector(|| "thread-card".to_owned())
            .w(width)
            .max_h(most)
            .flex()
            .flex_col()
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(6.))
            .shadow_md()
            .overflow_hidden()
            .when(!measured, |d| d.opacity(0.))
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
