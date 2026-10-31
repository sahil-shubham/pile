//! Share (the title bar's Share button, ⌘⇧S, File → Share…): a small popover under the button on the Mac, the
//! same as a compact sheet from the bottom on the iPhone. One size in every state, so nothing jumps: a title
//! ("Share this note" / "Share this day"), the line saying who can read it, a middle that's the options or the
//! link, a status line that's always there (empty when there's nothing to say; errors in red with Try again),
//! and a row of buttons at the bottom.
//!
//! Not shared: the notes this one links to, to tick (unticked: sharing a note shares only it), whether search
//! engines may list it, and a full-width Share ("Sharing…" with a spinner while it works). Shared: the link in a
//! read-only field with Copy in it (a check and "Copied" for 1.5 s), "Shared · 5 min ago" or "Changed since
//! shared", then Update and Unshare; Unshare asks in the same row, then works in its button, then the popover is
//! the not-shared one again. ↩ does what's in focus (the main button at first), ⇥ / ⇧⇥ move along, ⌘C copies
//! the link, Esc or a click outside closes it. The work is `share`'s, off the UI thread; nothing is drawn while
//! it's closed, and the spinner asks for frames only while something works.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, App, ClickEvent, ClipboardItem, Context, EventEmitter, FocusHandle,
    Focusable, FontWeight, Hsla, MouseButton, Render, SharedString, Window, div, px,
};
use pile_core::PileDir;
use pile_editor::Highlighter;

use crate::icon::{Icon, icon};
use crate::settings_page::fine;
use crate::share::{self, Entry, Linked, Place, Request};
use crate::style::Style;
use crate::touch;

/// The sheet's key context.
pub const CONTEXT: &str = "ShareSheet";

gpui_kit::actions!(
    pile,
    [
        /// Esc in Share's popover: closes it.
        CloseShareSheet,
        /// ↩ in Share's popover: what's in focus.
        Press,
        /// ⇥ in Share's popover.
        FocusNext,
        /// ⇧⇥ in Share's popover.
        FocusPrevious,
        /// ⌘C in Share's popover: copies the link, once shared.
        CopyLink,
    ]
);

/// The sheet is done with.
pub enum ShareSheetEvent {
    Close,
}

/// What's being done, shown in its button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Sharing,
    Updating,
    Unsharing,
}

impl Work {
    fn label(self) -> &'static str {
        match self {
            Work::Sharing => "Sharing…",
            Work::Updating => "Updating…",
            Work::Unsharing => "Unsharing…",
        }
    }
}

/// The status line.
enum Status {
    /// What the state says by itself: nothing, "Shared · 5 min ago", or "Changed since shared".
    Idle,
    Busy(Work),
    /// Done: said for a moment (`NOTE_FOR`), then the state's own line again.
    Note(String),
    /// Failed: said until the next try, with Try again for `retry`.
    Problem { text: String, retry: Work },
}

/// What can be in focus (⇥) and pressed (↩).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Linked(usize),
    Index,
    Share,
    Copy,
    Update,
    Unshare,
    CancelUnshare,
    ConfirmUnshare,
    Retry,
}

/// How long "Copied" shows.
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// How long a done note stays in the status line.
const NOTE_FOR: Duration = Duration::from_secs(3);
/// What Unshare asks, in the status line, above Cancel and Unshare.
pub const UNSHARE_ASK: &str = "Unshare? The link stops working.";

pub struct ShareSheet {
    pile: PileDir,
    place: Place,
    note: PathBuf,
    /// The note's text as it was on screen when the sheet opened.
    text: String,
    /// The notes it links to, once listed.
    linked: Option<Vec<Linked>>,
    ticked: Vec<PathBuf>,
    index: bool,
    /// Its share, once it has one.
    entry: Option<Entry>,
    status: Status,
    /// Unshare was clicked once: the button row asks before deleting.
    confirming: bool,
    /// The note was saved after its last share: the page shows an older version.
    changed: bool,
    /// The link was just copied: Copy shows a check. Counts copies, so only the last one's timer clears it.
    copied: Option<u64>,
    copies: u64,
    /// Counts notes, so only the last one's timer clears it.
    notes: u64,
    /// What ⇥ has put in focus; `None` is the state's main button.
    focused: Option<Control>,
    highlighter: Arc<dyn Highlighter>,
    focus: FocusHandle,
}

impl EventEmitter<ShareSheetEvent> for ShareSheet {}

impl Focusable for ShareSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ShareSheet {
    /// The sheet for `note`, whose text on screen is `text`.
    pub fn new(
        note: PathBuf,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ShareSheet {
        let (pile, place) = share::current_place(cx);
        let registry = share::Registry::load(&pile);
        let entry = registry
            .of(&share::relative(&pile, &note), &place.name)
            .cloned();
        let index = entry.as_ref().is_some_and(|e| e.index);
        let changed = entry
            .as_ref()
            .is_some_and(|e| saved_since(&note, e.updated));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // The folder's notes are walked off the UI thread to find what the links lead to.
        let (p, n, t, name) = (pile.clone(), note.clone(), text.clone(), place.name.clone());
        let listing = cx.background_spawn(async move {
            let folder = share::Folder::list(&p);
            share::linked(&p, &folder, &n, &t, &share::Registry::load(&p), &name)
        });
        cx.spawn(async move |this, cx| {
            let linked = listing.await;
            this.update(cx, |this, cx| {
                this.linked = Some(linked);
                cx.notify();
            })
            .ok();
        })
        .detach();
        ShareSheet {
            pile,
            place,
            note,
            text,
            linked: None,
            ticked: Vec::new(),
            index,
            entry,
            status: Status::Idle,
            confirming: false,
            changed,
            copied: None,
            copies: 0,
            notes: 0,
            focused: None,
            highlighter: crate::code_highlight::Syntect::shared(cx),
            focus,
        }
    }

    /// Whether the note has a share at this place.
    pub fn is_shared(&self) -> bool {
        self.entry.is_some()
    }

    /// Whether it's a day page (not a stem): "Share this day", "…this whole day."
    fn is_day(&self) -> bool {
        matches!(share::journal_day(&self.pile, &self.note), Some((_, None)))
    }

    /// The popover's title.
    pub fn title(&self) -> &'static str {
        if self.is_day() {
            "Share this day"
        } else {
            "Share this note"
        }
    }

    /// What the popover says a share is: on a day page, that it's the whole day.
    pub fn line(&self) -> &'static str {
        if self.is_day() {
            share::DAY_PUBLIC_LINE
        } else {
            share::PUBLIC_LINE
        }
    }

    /// The share's address, once shared.
    pub fn url(&self) -> Option<&str> {
        self.entry.as_ref().map(|e| e.url.as_str())
    }

    /// The notes offered, once listed: (title, ticked, already shared).
    pub fn offered(&self) -> Option<Vec<(String, bool, bool)>> {
        let linked = self.linked.as_ref()?;
        Some(
            linked
                .iter()
                .map(|l| {
                    (
                        l.title.clone(),
                        self.ticked.contains(&l.path),
                        l.shared.is_some(),
                    )
                })
                .collect(),
        )
    }

    /// Whether the page shows an older version: the note saved after its last share, or the options changed
    /// since ("Changed since shared"; Update takes them).
    pub fn changed(&self) -> bool {
        self.changed
            || self.entry.as_ref().is_some_and(|e| e.index != self.index || !self.ticked.is_empty())
    }

    /// Whether search engines may list it.
    pub fn listed(&self) -> bool {
        self.index
    }

    /// What's being done, if anything.
    pub fn working(&self) -> Option<Work> {
        match self.status {
            Status::Busy(work) => Some(work),
            _ => None,
        }
    }

    /// Whether Unshare is asking.
    pub fn confirming(&self) -> bool {
        self.confirming
    }

    /// Whether Copy shows its check.
    pub fn copied(&self) -> bool {
        self.copied.is_some()
    }

    /// What's in focus: what ↩ does.
    pub fn focused(&self) -> Control {
        self.focused
            .filter(|c| self.controls().contains(c))
            .unwrap_or_else(|| self.main_control())
    }

    /// What the status line says now, if anything: while Unshare asks, the question.
    pub fn status(&self) -> Option<String> {
        if self.confirming {
            return Some(UNSHARE_ASK.to_owned());
        }
        match &self.status {
            Status::Busy(_) => None,
            Status::Note(text) | Status::Problem { text, .. } => Some(text.clone()),
            Status::Idle => {
                let entry = self.entry.as_ref()?;
                Some(if self.changed() {
                    "Changed since shared".to_owned()
                } else {
                    shared_ago(entry.updated, jiff::Timestamp::now().as_second())
                })
            }
        }
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(ShareSheetEvent::Close);
    }

    /// Ticks or unticks the `index`th note offered.
    pub fn toggle_linked(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(path) = self
            .linked
            .as_ref()
            .and_then(|l| l.get(index))
            .filter(|l| l.shared.is_none())
            .map(|l| l.path.clone())
        else {
            return;
        };
        if let Some(at) = self.ticked.iter().position(|p| *p == path) {
            self.ticked.remove(at);
        } else {
            self.ticked.push(path);
        }
        cx.notify();
    }

    pub fn toggle_index(&mut self, cx: &mut Context<Self>) {
        self.index = !self.index;
        cx.notify();
    }

    /// Share (or Update): renders and publishes the note and the notes ticked with it.
    pub fn share(&mut self, cx: &mut Context<Self>) {
        if self.working().is_some() {
            return;
        }
        let first = self.entry.is_none();
        self.status = Status::Busy(if first { Work::Sharing } else { Work::Updating });
        self.confirming = false;
        cx.notify();
        let request = Request {
            note: self.note.clone(),
            text: self.text.clone(),
            also: self.ticked.clone(),
            index: self.index,
        };
        let (pile, place, highlighter) = (
            self.pile.clone(),
            self.place.clone(),
            self.highlighter.clone(),
        );
        let now = jiff::Timestamp::now().as_second();
        let task = cx.background_spawn(async move {
            share::share(&pile, &place, &request, Some(highlighter.as_ref()), now)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(entry) => {
                        let also = this.ticked.len();
                        if first {
                            cx.write_to_clipboard(ClipboardItem::new_string(entry.url.clone()));
                            this.flip_copied(cx);
                        }
                        if let Some(linked) = this.linked.as_mut() {
                            let registry = share::Registry::load(&this.pile);
                            for l in linked.iter_mut() {
                                l.shared = registry
                                    .of(&share::relative(&this.pile, &l.path), &this.place.name)
                                    .cloned();
                            }
                        }
                        this.ticked.clear();
                        this.changed = false;
                        this.entry = Some(entry);
                        this.focused = None;
                        this.say(done_line(first, also), cx);
                    }
                    Err(e) => {
                        this.status = Status::Problem {
                            text: format!(
                                "Couldn't {}: {e}",
                                if first { "share" } else { "update" }
                            ),
                            retry: if first { Work::Sharing } else { Work::Updating },
                        }
                    }
                }
                share::refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Copies the link; Copy shows a check and "Copied" for a moment.
    pub fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.url() {
            cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
            self.flip_copied(cx);
            cx.notify();
        }
    }

    fn flip_copied(&mut self, cx: &mut Context<Self>) {
        self.copies += 1;
        let copy = self.copies;
        self.copied = Some(copy);
        let timer = cx.background_executor().timer(COPIED_FOR);
        cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |this, cx| {
                if this.copied == Some(copy) {
                    this.copied = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Says `text` in the status line for a moment.
    fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.notes += 1;
        let note = self.notes;
        self.status = Status::Note(text);
        let timer = cx.background_executor().timer(NOTE_FOR);
        cx.spawn(async move |this, cx| {
            timer.await;
            this.update(cx, |this, cx| {
                if this.notes == note && matches!(this.status, Status::Note(_)) {
                    this.status = Status::Idle;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Unshare: asks once (in the button row), then deletes the page for good.
    pub fn unshare(&mut self, cx: &mut Context<Self>) {
        if self.working().is_some() {
            return;
        }
        let Some(entry) = self.entry.clone() else {
            return;
        };
        if !self.confirming {
            self.confirming = true;
            // The question takes the status line.
            self.status = Status::Idle;
            self.focused = None;
            cx.notify();
            return;
        }
        self.confirming = false;
        self.status = Status::Busy(Work::Unsharing);
        cx.notify();
        let (pile, place) = (self.pile.clone(), self.place.clone());
        let task = cx.background_spawn(async move { share::unshare(&pile, &place, entry.id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.entry = None;
                        this.changed = false;
                        this.copied = None;
                        this.focused = None;
                        this.say("Unshared".to_owned(), cx);
                    }
                    Err(e) => {
                        this.status = Status::Problem {
                            text: format!("Couldn't unshare: {e}"),
                            retry: Work::Unsharing,
                        }
                    }
                }
                share::refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn cancel_unshare(&mut self, cx: &mut Context<Self>) {
        self.confirming = false;
        self.focused = None;
        cx.notify();
    }

    /// Try again: what failed, once more.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        let Status::Problem { retry, .. } = self.status else {
            return;
        };
        self.status = Status::Idle;
        match retry {
            Work::Sharing | Work::Updating => self.share(cx),
            Work::Unsharing => {
                self.confirming = true;
                self.unshare(cx);
            }
        }
    }

    /// What ⇥ goes through, in order, in this state.
    fn controls(&self) -> Vec<Control> {
        let mut controls = Vec::new();
        if self.entry.is_some() {
            controls.push(Control::Copy);
        }
        if let Some(linked) = &self.linked {
            controls.extend(
                linked
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| l.shared.is_none())
                    .map(|(i, _)| Control::Linked(i)),
            );
        }
        controls.push(Control::Index);
        if matches!(self.status, Status::Problem { .. }) {
            controls.push(Control::Retry);
        }
        match (&self.entry, self.confirming) {
            (None, _) => controls.push(Control::Share),
            (Some(_), false) => controls.extend([Control::Update, Control::Unshare]),
            (Some(_), true) => controls.extend([Control::CancelUnshare, Control::ConfirmUnshare]),
        }
        controls
    }

    /// What ↩ does before ⇥ moves anything: Share, Copy once shared, Unshare while it asks.
    fn main_control(&self) -> Control {
        match (&self.entry, self.confirming) {
            (None, _) => Control::Share,
            (Some(_), false) => Control::Copy,
            (Some(_), true) => Control::ConfirmUnshare,
        }
    }

    fn move_focus(&mut self, by: isize, cx: &mut Context<Self>) {
        let controls = self.controls();
        let at = controls
            .iter()
            .position(|c| *c == self.focused())
            .unwrap_or(0) as isize;
        let len = controls.len() as isize;
        self.focused = Some(controls[(at + by).rem_euclid(len) as usize]);
        cx.notify();
    }

    /// Does what `control` does: a click, or ↩ while it's in focus.
    pub fn press(&mut self, control: Control, cx: &mut Context<Self>) {
        match control {
            // A done note gives way, so "Changed since shared" shows at once.
            Control::Linked(_) | Control::Index if matches!(self.status, Status::Note(_)) => {
                self.status = Status::Idle;
                self.press(control, cx)
            }
            Control::Linked(i) => self.toggle_linked(i, cx),
            Control::Index => self.toggle_index(cx),
            Control::Share | Control::Update => self.share(cx),
            Control::Copy => self.copy_link(cx),
            Control::Unshare | Control::ConfirmUnshare => self.unshare(cx),
            Control::CancelUnshare => self.cancel_unshare(cx),
            Control::Retry => self.retry(cx),
        }
    }

    /// The notes it links to, to tick: none if there are none. Four show; more scroll.
    fn linked_rows(&self, style: &Style, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let linked = self.linked.as_ref().filter(|l| !l.is_empty())?;
        let focused = self.focused();
        let rows = linked.iter().enumerate().map(|(i, l)| {
            let shared = l.shared.is_some();
            let ticked = shared || self.ticked.contains(&l.path);
            let row = option_row(("share-linked", i), focused == Control::Linked(i), style)
                // Their own height in the scrolling list, not squeezed to fit it.
                .flex_none()
                .child(checkbox(ticked, shared, style))
                .child(div().min_w_0().truncate().child(l.title.clone()))
                .when(shared, |row| row.child(div().flex_none().child("· shared")));
            if shared {
                row
            } else {
                row.cursor_pointer().on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.press(Control::Linked(i), cx)
                }))
            }
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(ROW_GAP))
                .child(div().px(px(4.)).child(if self.entry.is_some() {
                    "Also shared:"
                } else {
                    "Also share:"
                }))
                .child(
                    div()
                        .id("share-linked-list")
                        .debug_selector(|| "share-linked-list".to_owned())
                        .flex()
                        .flex_col()
                        .gap(px(ROW_GAP))
                        .max_h(px((ROW + ROW_GAP) * ROWS_SHOWN))
                        .overflow_y_scroll()
                        .children(rows),
                ),
        )
    }

    /// The link, middle-truncated, with Copy inside the field; before a share, the same field saying the link
    /// will be there, so the popover is the same size before and after.
    fn link_field(
        &self,
        url: Option<&str>,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let p = style.palette;
        let copied = self.copied();
        let focused = self.focused() == Control::Copy;
        let (glyph, colour) = if copied {
            (Icon::Check, p.accent)
        } else {
            (Icon::Copy, p.muted)
        };
        let copy = div()
            .id("share-copy")
            .debug_selector(|| "share-copy".to_owned())
            .flex_none()
            .h(px(24.))
            .px(px(5.))
            .flex()
            .items_center()
            .gap(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(if focused { p.accent.opacity(0.7) } else { gpui_kit::transparent_black() })
            .cursor_pointer()
            .hover(|d| d.bg(p.faint.opacity(0.22)))
            .aria_label(if copied { "Copied" } else { "Copy link" })
            .child(icon(glyph, px(14.), colour))
            .when(copied, |d| d.text_color(p.accent).child("Copied"))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.press(Control::Copy, cx)));
        let field = div()
            .h(px(FIELD))
            .pl(px(8.))
            .pr(px(3.))
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded(px(6.))
            .border_1()
            .border_color(p.faint)
            .bg(p.faint.opacity(0.12))
            .text_size(fine(style));
        let Some(url) = url else {
            return field
                .id("share-link-to-come")
                .debug_selector(|| "share-link-to-come".to_owned())
                .text_color(p.muted)
                .child("The link appears here once shared");
        };
        field
            .id("share-link")
            .debug_selector(|| "share-link".to_owned())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_color(p.ink)
                    // "Copied" takes room from the link while it shows.
                    .child(SharedString::from(middle_truncated(
                        url,
                        if copied { LINK_CHARS - 9 } else { LINK_CHARS },
                    ))),
            )
            .child(copy)
    }
}

/// What Share or Update says once done.
fn done_line(first: bool, also: usize) -> String {
    let what = if first { "Shared" } else { "Updated" };
    let with = match also {
        0 => String::new(),
        1 => " with 1 linked note".to_owned(),
        n => format!(" with {n} linked notes"),
    };
    if first {
        format!("{what}{with} · link copied")
    } else {
        format!("{what}{with}")
    }
}

/// "Shared · just now", "Shared · 5 min ago", "Shared · 3 h ago", "Shared · 12 Oct": when it was shared last.
fn shared_ago(updated: i64, now: i64) -> String {
    let secs = (now - updated).max(0);
    let when = match secs {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86_400 => format!("{} h ago", secs / 3600),
        _ => jiff::Timestamp::from_second(updated)
            .map(|t| {
                t.to_zoned(jiff::tz::TimeZone::system())
                    .strftime("%-d %b")
                    .to_string()
            })
            .unwrap_or_default(),
    };
    format!("Shared · {when}")
}

/// How many characters of the link show: the rest give way in the middle.
const LINK_CHARS: usize = 34;

/// `text` in at most `max` characters, its middle given way to "…" so both ends show.
fn middle_truncated(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let tail = (max - 1) / 2;
    let head = max - 1 - tail;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}

/// Whether `note` was saved after `updated` (Unix seconds): one look at the file as Share opens.
fn saved_since(note: &std::path::Path, updated: i64) -> bool {
    std::fs::metadata(note)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .is_some_and(|at| at.as_secs() as i64 > updated)
}

/// A small box, ticked or not; `fixed` when it can't be changed.
fn checkbox(on: bool, fixed: bool, style: &Style) -> gpui_kit::Div {
    let p = style.palette;
    let colour = if fixed { p.faint } else { p.accent };
    div()
        .flex_none()
        .size(px(13.))
        .rounded(px(3.))
        .border_1()
        .border_color(if on { colour } else { p.muted.opacity(0.6) })
        .bg(if on { colour } else { p.paper })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(9.))
        .line_height(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.paper)
        .when(on, |d| d.child("✓"))
}

/// A row of options: a box and its words, ringed while in focus.
fn option_row(
    id: impl Into<gpui_kit::ElementId>,
    focused: bool,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .h(px(22.))
        .px(px(4.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded(px(4.))
        .border_1()
        .border_color(if focused { p.accent.opacity(0.7) } else { gpui_kit::transparent_black() })
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Filled in the accent: the one a state leads with.
    Primary,
    /// Outlined in ink.
    Secondary,
    /// Words in the danger colour, no box until the pointer's over it.
    Quiet,
    /// Filled in the danger colour: Unshare, once asked.
    Danger,
}

/// pile's button for the popover: 32 pt tall at any label, a spinner and `working`'s words in place while it
/// works (the same size, and dead), ringed while in focus.
#[allow(clippy::too_many_arguments)]
fn button(
    id: &'static str,
    kind: Kind,
    label: &'static str,
    working: Option<&'static str>,
    focused: bool,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    let (bg, fg, border): (Hsla, Hsla, Hsla) = match kind {
        Kind::Primary => (p.accent, p.paper, p.accent),
        Kind::Secondary => (p.paper, p.ink, p.faint),
        Kind::Quiet => (gpui_kit::transparent_black(), p.danger, gpui_kit::transparent_black()),
        Kind::Danger => (p.danger, p.paper, p.danger),
    };
    let ring = if kind == Kind::Primary || kind == Kind::Danger {
        p.ink.opacity(0.55)
    } else {
        p.accent.opacity(0.7)
    };
    let busy = working.is_some();
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(if focused { ring } else { border })
        .bg(bg)
        .text_color(fg)
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .when(busy, |d| d.opacity(0.75))
        .when(!busy, |d| {
            d.cursor_pointer()
                .hover(move |d| match kind {
                    Kind::Primary | Kind::Danger => d.opacity(0.88),
                    _ => d.bg(p.faint.opacity(0.18)),
                })
                .active(|d| d.opacity(0.75))
        })
        .when_some(working, |d, words| d.child(spinner(id, fg)).child(words))
        .when(!busy, |d| d.child(label))
}

/// A turning circle, in `colour`: asks for frames only while it's drawn.
fn spinner(id: &'static str, colour: Hsla) -> impl IntoElement {
    icon(Icon::Loader, px(14.), colour).with_animation(
        gpui_kit::ElementId::Name(format!("{id}-spinner").into()),
        Animation::new(Duration::from_millis(800)).repeat(),
        |icon, turn| icon.turned(turn),
    )
}

/// The popover's width on the Mac. Its height is what the note needs (`Render`), the same in every state.
const WIDTH: gpui_kit::Pixels = px(320.);
/// An option row, the gap between rows, and how many linked notes show before the list scrolls: four and half
/// of the next, so it's plain there are more.
const ROW: f32 = 22.;
const ROW_GAP: f32 = 2.;
const ROWS_SHOWN: f32 = 4.5;
/// The link field's height.
const FIELD: f32 = 30.;

impl Render for ShareSheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);
        let working = self.working();
        let focused = self.focused();
        let busy = |work: Work| (working == Some(work)).then(|| work.label());

        let head = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title()),
            )
            .child(
                div()
                    .text_size(fine(&style))
                    .text_color(p.muted)
                    .child(self.line()),
            );

        // The middle, the same in every state so the popover never changes size while it's open: the link field
        // (saying where the link will be, before a share), then the options. After a share they say what's
        // published, and a change waits for Update ("Changed since shared").
        let listed = option_row("share-index", focused == Control::Index, &style)
            .debug_selector(|| "share-index".to_owned())
            .cursor_pointer()
            .child(checkbox(self.index, false, &style))
            .child("Let search engines list it")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.press(Control::Index, cx)));
        let url = self.entry.as_ref().map(|e| e.url.clone());
        let middle = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(fine(&style))
            .text_color(p.muted)
            .child(self.link_field(url.as_deref(), &style, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(ROW_GAP))
                    .children(self.linked_rows(&style, cx))
                    .child(listed),
            );

        // Always there, so nothing moves when it fills.
        let problem = matches!(self.status, Status::Problem { .. });
        let status = div()
            .id("share-status")
            .debug_selector(|| "share-status".to_owned())
            .h(px(16.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(fine(&style))
            .text_color(if problem {
                p.danger
            } else if self.confirming {
                p.ink
            } else {
                p.muted
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.status().unwrap_or_default())),
            )
            .when(problem, |d| {
                d.child(
                    div()
                        .id("share-retry")
                        .debug_selector(|| "share-retry".to_owned())
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if focused == Control::Retry {
                            p.accent.opacity(0.7)
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .text_color(p.ink)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .child("Try again")
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.press(Control::Retry, cx)
                        })),
                )
            });

        let on = |control: Control| {
            cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| this.press(control, cx))
        };
        let actions = div().h(px(32.)).flex().items_center().gap(px(8.));
        let actions = match (&self.entry, self.confirming) {
            (None, _) => actions.child(
                button(
                    "share-share",
                    Kind::Primary,
                    "Share",
                    busy(Work::Sharing),
                    focused == Control::Share,
                    &style,
                )
                .flex_1()
                .when(working.is_none(), |b| b.on_click(on(Control::Share))),
            ),
            (Some(_), false) => actions
                .child(
                    button(
                        "share-update",
                        Kind::Secondary,
                        "Update",
                        busy(Work::Updating),
                        focused == Control::Update,
                        &style,
                    )
                    .flex_1()
                    .when(working.is_none(), |b| b.on_click(on(Control::Update))),
                )
                .child(
                    button(
                        "share-unshare",
                        Kind::Quiet,
                        "Unshare…",
                        busy(Work::Unsharing),
                        focused == Control::Unshare,
                        &style,
                    )
                    .flex_1()
                    .when(working.is_none(), |b| b.on_click(on(Control::Unshare))),
                ),
            (Some(_), true) => actions
                .child(
                    button(
                        "share-unshare-no",
                        Kind::Secondary,
                        "Cancel",
                        None,
                        focused == Control::CancelUnshare,
                        &style,
                    )
                    .flex_1()
                    .on_click(on(Control::CancelUnshare)),
                )
                .child(
                    button(
                        "share-unshare-yes",
                        Kind::Danger,
                        "Unshare",
                        None,
                        focused == Control::ConfirmUnshare,
                        &style,
                    )
                    .flex_1()
                    .on_click(on(Control::ConfirmUnshare)),
                ),
        };

        let card = div()
            .id("share-sheet-card")
            .debug_selector(|| "share-sheet-card".to_owned())
            .absolute()
            .flex()
            .flex_col()
            .gap(px(8.))
            .bg(p.paper)
            .border_1()
            .border_color(p.faint.opacity(0.6))
            .shadow_lg()
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.ui_size)
            .line_height(gpui_kit::relative(1.4))
            .when(phone, |card| {
                // A compact sheet from the bottom, clear of the home indicator.
                card.left_0()
                    .right_0()
                    .bottom_0()
                    .rounded_t(px(12.))
                    .px(px(18.))
                    .pt(px(18.))
                    .pb(touch::HOME + px(12.))
            })
            .when(!phone, |card| {
                // Under the title bar's Share button, its right edge on the button's.
                card.top(style.space.titlebar - px(4.))
                    .right(style.space.chrome)
                    .w(WIDTH)
                    .rounded(px(8.))
                    .p(px(14.))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(head)
            .child(middle)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(status)
                    .child(actions),
            );

        div()
            .id("share-sheet")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseShareSheet, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &Press, _, cx| {
                let control = this.focused();
                this.press(control, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusNext, _, cx| this.move_focus(1, cx)))
            .on_action(cx.listener(|this, _: &FocusPrevious, _, cx| this.move_focus(-1, cx)))
            .on_action(cx.listener(|this, _: &CopyLink, _, cx| this.copy_link(cx)))
            .size_full()
            // A click anywhere outside closes it; on the phone the page dims behind the sheet.
            .when(phone, |d| d.bg(p.ink.opacity(0.18)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close(cx)),
            )
            // Drawn once the notes it links to are listed (off the UI thread, a moment), so it opens at the size
            // it keeps: the same structure in every state, so nothing changes size while it's open.
            .when(self.linked.is_some(), |d| d.child(card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_share_and_update_say() {
        assert_eq!(done_line(true, 0), "Shared · link copied");
        assert_eq!(done_line(true, 1), "Shared with 1 linked note · link copied");
        assert_eq!(done_line(false, 2), "Updated with 2 linked notes");
        assert_eq!(done_line(false, 0), "Updated");
    }

    #[test]
    fn when_it_was_shared() {
        assert_eq!(shared_ago(100, 130), "Shared · just now");
        assert_eq!(shared_ago(0, 5 * 60 + 10), "Shared · 5 min ago");
        assert_eq!(shared_ago(0, 3 * 3600), "Shared · 3 h ago");
    }

    #[test]
    fn a_long_link_gives_way_in_the_middle() {
        assert_eq!(middle_truncated("short", 10), "short");
        let url = "https://pile.example.workers.dev/p/abcdefghijklmnopqrstuvwxyz/";
        let cut = middle_truncated(url, 20);
        assert_eq!(cut.chars().count(), 20);
        assert!(cut.starts_with("https://pi") && cut.ends_with("uvwxyz/"), "{cut}");
    }
}
