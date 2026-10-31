//! The first-run notes on a page (`crate::welcome`): the welcome or the empty-day hint under the
//! first line of today's empty page, gone at the first change; and the line's age explained the
//! first time it shows.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, MouseButton, Pixels, Window, div, px};

use super::{Pad, row_height};
use crate::style::Style;
use crate::welcome::{self, Intro};

impl Pad {
    /// What the page shows while it's empty, set as it loads: only today's page, in the main
    /// window, written in nothing yet.
    pub(super) fn set_intro(&mut self, empty: bool, cx: &App) {
        self.intro = (empty && !self.embedded && self.is_main() && self.follows_today)
            .then(|| welcome::intro(cx))
            .flatten();
    }

    /// The first-run note this page shows, if any.
    pub fn intro(&self) -> Option<Intro> {
        self.intro
    }

    /// The page changed: its intro goes. Written here (not another device's text), the welcome is
    /// over for good (`welcome::wrote`).
    pub(super) fn intro_changed(&mut self, written: bool, cx: &mut Context<Self>) {
        if self.intro.take().is_some() {
            cx.notify();
        }
        if written && self.welcome_due {
            self.welcome_due = false;
            welcome::wrote(cx);
        }
    }

    /// The intro under the empty first line, in the column `width` wide: a click on it puts the
    /// caret in the page, as a click on the page would. Not while a card hangs from the line.
    pub(super) fn render_intro(&self, width: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let intro = self.intro.filter(|_| self.thread_card.is_none())?;
        let style = Style::get(cx);
        let top = style.space.top + row_height(self.editor.read(cx).style()) + px(10.);
        let shown = welcome::render(intro, &self.pile, width, cx);
        Some(
            div()
                .absolute()
                .top(top)
                .left_0()
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.focus_page(window, cx)),
                )
                .child(shown)
                .into_any_element(),
        )
    }

    /// The line's age is about to be drawn and this window hasn't seen it explained: whether its
    /// label says what it is this time. Once the longer label has been drawn in one pause
    /// (`age_said`), the next pause shows the short one and it's explained for good, in this pile
    /// (`welcome::explain_line_age`).
    pub(super) fn explain_age(&mut self, cx: &mut Context<Self>) -> bool {
        if self.age_said.get() && self.age_said_at != self.stirs {
            welcome::explain_line_age(cx);
        }
        self.age_explained = welcome::line_age_explained(cx);
        if !self.age_explained && !self.age_said.get() {
            self.age_said_at = self.stirs;
        }
        !self.age_explained
    }

    /// The line's age as drawn: what it is said, while it hasn't been explained.
    pub fn line_age_label(&self, window: &Window, cx: &App) -> Option<String> {
        let (_, label) = self.line_age(window, cx)?;
        Some(if self.age_explained || welcome::line_age_explained(cx) {
            label.to_string()
        } else {
            explained_age(&label).to_string()
        })
    }
}

/// The line's age with what it is: "You, just now — when this line last changed, and who changed
/// it".
pub(super) fn explained_age(label: &str) -> gpui_kit::SharedString {
    format!("{label} — {}", welcome::LINE_AGE).into()
}
