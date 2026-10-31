//! The share sheet (File → Share…): over the page, it says plainly that a shared page is public, offers the notes
//! this one links to (each unticked: sharing a note shares only it), whether search engines may list it, and
//! Share; once shared, the link with Copy link, Update (the page changes only then) and Unshare (deleted for good).
//! The work is `share`'s, off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ClipboardItem, Context, EventEmitter, FocusHandle, Focusable,
    FontWeight, MouseButton, Render, SharedString, Window, div, px,
};
use pile_core::PileDir;
use pile_editor::Highlighter;

use crate::settings_page::{
    buttons, danger_button, fact, fine, group, primary, row_item, secondary, text_button, toggle,
};
use crate::share::{self, Entry, Linked, Place, Request};
use crate::style::Style;
use crate::touch;

/// The sheet's key context.
pub const CONTEXT: &str = "ShareSheet";

gpui_kit::actions!(
    pile,
    [
        /// Esc in the share sheet: closes it.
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
    title: String,
    /// The note's text as it was on screen when the sheet opened.
    text: String,
    /// The notes it links to, once listed.
    linked: Option<Vec<Linked>>,
    ticked: Vec<PathBuf>,
    index: bool,
    /// Its share, once it has one.
    entry: Option<Entry>,
    status: Status,
    /// Unshare was clicked once: the sheet asks before deleting.
    confirming: bool,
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
            title: share::title_of(&note),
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

    /// What the sheet last said.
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
                        this.status = Status::Done("Unshared. The link no longer opens anything; sharing again makes a new one.".into());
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

    fn linked_rows(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let Some(linked) = &self.linked else {
            return fact(style, "Finding the notes it links to…", p.muted).into_any_element();
        };
        if linked.is_empty() {
            return fact(style, "It links to no other notes.", p.muted).into_any_element();
        }
        let rows =
            linked
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let ticked = self.ticked.contains(&l.path);
                    let label = div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(checkbox(
                            ticked || l.shared.is_some(),
                            l.shared.is_some(),
                            style,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(l.title.clone())
                                .children(l.shared.as_ref().map(|_| {
                                    fact(style, "Shared already: the link to it works", p.muted)
                                })),
                        );
                    let row = row_item(style, label, None, None);
                    if l.shared.is_some() {
                        div().child(row).into_any_element()
                    } else {
                        div()
                            .id(("share-linked", i))
                            .cursor_pointer()
                            .hover(|d| d.bg(p.faint.opacity(0.12)))
                            .child(row)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.toggle_linked(i, cx)
                            }))
                            .into_any_element()
                    }
                })
                .collect();
        group(style, rows).into_any_element()
    }
}

/// What Share or Update says once done.
fn done_line(first: bool, also: usize) -> String {
    let others = match also {
        0 => String::new(),
        1 => " With it, the note you ticked.".into(),
        n => format!(" With it, the {n} notes you ticked."),
    };
    if first {
        format!("Shared, and the link is copied.{others}")
    } else {
        format!("Updated: the page shows this version now.{others}")
    }
}

/// When it was shared, as people say it.
fn shared_when(updated: i64) -> String {
    let Ok(at) = jiff::Timestamp::from_second(updated) else {
        return String::new();
    };
    let tz = jiff::tz::TimeZone::system();
    let at = at.to_zoned(tz.clone());
    let today = jiff::Timestamp::now().to_zoned(tz).date();
    if at.date() == today {
        format!("Shared today at {}", at.strftime("%H:%M"))
    } else {
        format!("Shared on {}", at.strftime("%-d %b %Y"))
    }
}

/// A box, ticked or not; `fixed` when it can't be changed.
fn checkbox(on: bool, fixed: bool, style: &Style) -> gpui_kit::Div {
    let p = style.palette;
    let colour = if fixed { p.faint } else { p.accent };
    div()
        .flex_none()
        .size(px(18.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { colour } else { p.faint })
        .bg(if on { colour } else { p.paper })
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(p.paper)
        .when(on, |d| d.child("✓"))
}

impl Render for ShareSheet {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);
        let busy = matches!(self.status, Status::Busy(_));

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .text_size(style.type_.ui_size * 1.125)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("Share “{}”", self.title)),
            )
            .child(
                text_button("share-done", "Done", p.accent, &style)
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            );

        let link = self.entry.as_ref().map(|entry| {
            let control = secondary("share-copy", "Copy link", &style)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.copy_link(cx)));
            let under: (SharedString, gpui_kit::Hsla) =
                (shared_when(entry.updated).into(), p.muted);
            group(
                &style,
                vec![
                    row_item(
                        &style,
                        div().text_color(p.accent).child(entry.url.clone()),
                        Some(under),
                        Some(control.into_any_element()),
                    )
                    .into_any_element(),
                ],
            )
        });

        let index_row = {
            let label = div()
                .flex()
                .flex_col()
                .child("Let search engines list it")
                .child(div().text_size(fine(&style)).text_color(p.muted).child(
                    "Off: the page asks them not to. Anyone with the link can still read it.",
                ));
            let switch = div()
                .id("share-index")
                .cursor_pointer()
                .child(toggle(self.index, &style))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_index(cx)));
            group(
                &style,
                vec![
                    row_item(&style, label, None, Some(switch.into_any_element()))
                        .into_any_element(),
                ],
            )
        };

        let actions = if self.confirming {
            buttons()
                .child(fact(
                    &style,
                    "Delete this page? Its link stops working, for good.",
                    p.danger,
                ))
                .child(
                    danger_button("share-unshare-yes", "Unshare", &style)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.unshare(cx))),
                )
                .child(
                    text_button("share-unshare-no", "Cancel", p.accent, &style).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_unshare(cx)),
                    ),
                )
        } else if self.entry.is_some() {
            buttons()
                .child(
                    primary("share-update", "Update", &style)
                        .when(busy, |b| b.opacity(0.5))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.share(cx))),
                )
                .child(
                    danger_button("share-unshare", "Unshare", &style)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.unshare(cx))),
                )
        } else {
            buttons().child(
                primary("share-share", "Share", &style)
                    .when(busy, |b| b.opacity(0.5))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.share(cx))),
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
            .flex()
            .flex_col()
            .gap(px(14.))
            .w_full()
            .max_w(px(if phone { 10_000. } else { 560. }))
            .max_h_full()
            .overflow_y_scroll()
            .p(px(if phone { 18. } else { 22. }))
            .rounded(px(if phone { 0. } else { 10. }))
            .border_1()
            .border_color(p.faint.opacity(0.6))
            .bg(p.paper)
            .shadow_lg()
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.ui_size)
            .line_height(gpui_kit::relative(1.45))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(div().text_color(p.muted).child(share::PUBLIC_LINE))
            .children(link)
            .child(crate::settings_page::overline(&style, "Notes it links to"))
            .child(fact(&style, "Only this note is shared unless you tick others. Links to notes you don't share show as plain text.", p.muted))
            .child(self.linked_rows(&style, cx))
            .child(index_row)
            .child(fact(
                &style,
                "Pictures it shows go with it, without their file names or where they were taken. Frontmatter, history and threads stay here.",
                p.muted,
            ))
            .child(fact(&style, format!("Published to {}.", self.place.label), p.muted))
            .child(actions)
            .children(status);

        div()
            .id("share-sheet")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseShareSheet, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, _, cx| this.close(cx)))
            .size_full()
            .flex()
            .justify_center()
            .when(!phone, |d| d.items_start().pt(px(64.)).px(px(24.)))
            .bg(p.ink.opacity(0.18))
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
        assert_eq!(done_line(true, 0), "Shared, and the link is copied.");
        assert_eq!(
            done_line(false, 2),
            "Updated: the page shows this version now. With it, the 2 notes you ticked."
        );
    }
}
