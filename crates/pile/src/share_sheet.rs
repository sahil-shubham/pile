//! Share (the title bar's Share button, ⌘⇧S, File → Share…): a small popover under the button on the Mac, the
//! same as a compact sheet from the bottom on the iPhone. Not shared: one line saying it's public to anyone with
//! the link, Share, and quietly under it the notes this one links to (unticked: sharing a note shares only it)
//! and whether search engines may list it. Shared: the link with Copy link, then Update · Unshare… quietly (the
//! page changes only on Update; Unshare asks once, then deletes it for good), and "Changed since shared" when
//! the note was saved after its last share. Esc or a click outside closes it. The work is `share`'s, off the UI
//! thread; nothing is drawn while it's closed.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable, FontWeight,
    MouseButton, Render, SharedString, Window, div, px,
};
use pile_core::PileDir;
use pile_editor::Highlighter;

use crate::settings_page::{fact, fine, primary, text_button};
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
    ]
);

/// The sheet is done with.
pub enum ShareSheetEvent {
    Close,
}

enum Status {
    Idle,
    Busy(&'static str),
    Done(String),
    Problem(String),
}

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
    /// Unshare was clicked once: it asks before deleting.
    confirming: bool,
    /// The note was saved after its last share: the page shows an older version.
    changed: bool,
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
            highlighter: crate::code_highlight::Syntect::shared(cx),
            focus,
        }
    }

    /// Whether the note has a share at this place.
    pub fn is_shared(&self) -> bool {
        self.entry.is_some()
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

    /// Whether the note was saved after its last share ("Changed since shared").
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// Whether search engines may list it.
    pub fn listed(&self) -> bool {
        self.index
    }

    /// What it last said.
    pub fn status(&self) -> Option<String> {
        match &self.status {
            Status::Idle => None,
            Status::Busy(text) => Some((*text).to_owned()),
            Status::Done(text) | Status::Problem(text) => Some(text.clone()),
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
        if matches!(self.status, Status::Busy(_)) {
            return;
        }
        let first = self.entry.is_none();
        self.status = Status::Busy(if first { "Sharing…" } else { "Updating…" });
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
                        }
                        this.status = Status::Done(done_line(first, also));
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
                    }
                    Err(e) => this.status = Status::Problem(format!("Couldn't share: {e}")),
                }
                share::refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn copy_link(&mut self, cx: &mut Context<Self>) {
        if let Some(url) = self.url() {
            cx.write_to_clipboard(ClipboardItem::new_string(url.to_owned()));
            self.status = Status::Done("Link copied.".into());
            cx.notify();
        }
    }

    /// Unshare: asks once, then deletes the page for good.
    pub fn unshare(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.entry.clone() else {
            return;
        };
        if !self.confirming {
            self.confirming = true;
            cx.notify();
            return;
        }
        self.confirming = false;
        self.status = Status::Busy("Unsharing…");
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
                        this.status = Status::Done("Unshared: the link opens nothing now.".into());
                    }
                    Err(e) => this.status = Status::Problem(format!("Couldn't unshare: {e}")),
                }
                share::refresh(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel_unshare(&mut self, cx: &mut Context<Self>) {
        self.confirming = false;
        cx.notify();
    }

    /// The notes it links to, to tick: none while they're listed or if there are none.
    fn linked_rows(&self, style: &Style, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let linked = self.linked.as_ref().filter(|l| !l.is_empty())?;
        let rows = linked.iter().enumerate().map(|(i, l)| {
            let shared = l.shared.is_some();
            let ticked = shared || self.ticked.contains(&l.path);
            let row = div()
                .id(("share-linked", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(checkbox(ticked, shared, style))
                .child(div().min_w_0().truncate().child(l.title.clone()))
                .when(shared, |row| row.child("· shared"));
            if shared {
                row
            } else {
                row.cursor_pointer().on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_linked(i, cx)),
                )
            }
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child("Also share:")
                .children(rows),
        )
    }
}

/// What Share or Update says once done.
fn done_line(first: bool, also: usize) -> String {
    let what = if first {
        "Shared. Link copied."
    } else {
        "Updated."
    };
    match also {
        0 => what.to_owned(),
        1 => format!("{what} With 1 linked note."),
        n => format!("{what} With {n} linked notes."),
    }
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

/// A quiet word that does something: muted, ink under the pointer.
fn quiet_button(
    id: &'static str,
    text: &'static str,
    style: &Style,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let p = style.palette;
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .cursor_pointer()
        .text_color(p.muted)
        .hover(move |d| d.text_color(p.ink))
        .child(text)
}

/// The popover's width on the Mac.
const WIDTH: gpui_kit::Pixels = px(300.);

impl Render for ShareSheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);
        let busy = matches!(self.status, Status::Busy(_));

        let main = match &self.entry {
            None => div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .child(div().flex_1().min_w_0().child(share::PUBLIC_LINE))
                .child(
                    primary("share-share", "Share", &style)
                        .debug_selector(|| "share-share".to_owned())
                        .when(busy, |b| b.opacity(0.5))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.share(cx))),
                ),
            Some(entry) => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .id("share-link")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(p.accent)
                        .child(SharedString::from(entry.url.clone())),
                )
                .child(
                    primary("share-copy", "Copy link", &style)
                        .debug_selector(|| "share-copy".to_owned())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx))),
                ),
        };

        // Quiet: what else goes with a first share, or what to do with one made.
        let quiet = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .text_size(fine(&style))
            .text_color(p.muted);
        let quiet = if self.entry.is_none() {
            let listed = div()
                .id("share-index")
                .debug_selector(|| "share-index".to_owned())
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .child(checkbox(self.index, false, &style))
                .child("Let search engines list it")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_index(cx)));
            quiet.children(self.linked_rows(&style, cx)).child(listed)
        } else if self.confirming {
            quiet.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_color(p.danger)
                            .child("Delete the page for good?"),
                    )
                    .child(
                        text_button("share-unshare-yes", "Unshare", p.danger, &style)
                            .debug_selector(|| "share-unshare-yes".to_owned())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.unshare(cx))),
                    )
                    .child(quiet_button("share-unshare-no", "Cancel", &style).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_unshare(cx)),
                    )),
            )
        } else {
            quiet
                .when(self.changed, |q| q.child("Changed since shared"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            quiet_button("share-update", "Update", &style)
                                .when(busy, |b| b.opacity(0.5))
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.share(cx)),
                                ),
                        )
                        .child("·")
                        .child(
                            quiet_button("share-unshare", "Unshare…", &style).on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.unshare(cx)),
                            ),
                        ),
                )
        };

        let status = match &self.status {
            Status::Idle => None,
            Status::Busy(text) => Some(fact(&style, *text, p.muted)),
            Status::Done(text) => Some(fact(&style, text.clone(), p.ink)),
            Status::Problem(text) => Some(fact(&style, text.clone(), p.danger)),
        };

        let card = div()
            .id("share-sheet-card")
            .debug_selector(|| "share-sheet-card".to_owned())
            .absolute()
            .flex()
            .flex_col()
            .gap(px(12.))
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
            .child(main)
            .child(quiet)
            .children(status);

        div()
            .id("share-sheet")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseShareSheet, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, _, cx| this.close(cx)))
            .size_full()
            // A click anywhere outside closes it; on the phone the page dims behind the sheet.
            .when(phone, |d| d.bg(p.ink.opacity(0.18)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close(cx)),
            )
            .child(card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_share_and_update_say() {
        assert_eq!(done_line(true, 0), "Shared. Link copied.");
        assert_eq!(
            done_line(true, 1),
            "Shared. Link copied. With 1 linked note."
        );
        assert_eq!(done_line(false, 2), "Updated. With 2 linked notes.");
    }
}
