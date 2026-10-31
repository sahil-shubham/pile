//! The title bar as its own view, drawn again only when something it shows changes
//! (`docs/research/render-cost.md` E2): a keystroke's frame replays its last paint instead of
//! building, laying out and painting it again, a third of the frame.
//!
//! What it shows is all `Pad`'s, and its buttons' listeners go to `Pad`, so it's drawn by
//! `Pad::render_titlebar` from inside this view. Each frame `Pad::render` compares what the bar
//! was last drawn from (`Shows`: the page and its title, the week strip's listing, brightness,
//! dots and today, back and forward, the buttons' fades, the sidebar, the shared dot, a failed
//! save or backup and Vim's line, "Today →", touch mode, the appearance) with what it is now;
//! when it differs the bar is drawn afresh that frame, else it's replayed. Its fades ask for
//! their next frames from inside the view, which notifies it. A wider or narrower window, the
//! text size and private mode redraw it anyway: GPUI draws a cached view again when its bounds
//! change, and those two refresh every window.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Entity, Render, SharedString, WeakEntity, Window, div, px};

use super::nav::Nav;
use super::week::StripState;
use super::{Pad, SaveState, Shown};
use crate::style::{Appearance, Style};
use crate::touch;

/// The title bar's view.
pub(crate) struct TitleBar {
    pad: WeakEntity<Pad>,
    /// How many times it's been drawn (not replayed), for tests.
    renders: usize,
}

impl TitleBar {
    pub(super) fn new(pad: WeakEntity<Pad>) -> TitleBar {
        TitleBar { pad, renders: 0 }
    }

    pub(super) fn renders(&self) -> usize {
        self.renders
    }
}

impl Render for TitleBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        let style = Style::get(cx).clone();
        self.pad
            .update(cx, |pad, cx| pad.render_titlebar(&style, window, cx))
            .unwrap_or_else(|_| div().into_any_element())
    }
}

/// What the title bar was last drawn from.
#[derive(Default)]
pub(super) struct Shows {
    touch: bool,
    appearance: Option<Appearance>,
    shown: Option<Shown>,
    /// A thread note's page, in its title.
    about: Option<String>,
    strip: StripState,
    back: bool,
    forward: bool,
    nav: Nav,
    sidebar: bool,
    shared: bool,
    today_cue: bool,
    failed: Option<SharedString>,
    backup: Option<String>,
    vim: Option<(String, bool)>,
}

/// Puts `now` in `then` if it differs; whether it did.
fn changed<T: PartialEq>(then: &mut T, now: T) -> bool {
    let differs = *then != now;
    if differs {
        *then = now;
    }
    differs
}

impl Shows {
    /// Whether the title bar shows something else now than when it was last drawn, taking in
    /// what it shows now. Cheap: run every frame. Nothing is copied unless it changed.
    pub(super) fn stale(&mut self, pad: &Pad, cx: &gpui_kit::App) -> bool {
        let mut stale = false;
        stale |= changed(&mut self.touch, touch::enabled(cx));
        stale |= changed(&mut self.appearance, Some(Style::get(cx).appearance));
        if self.shown != pad.shown {
            self.shown.clone_from(&pad.shown);
            stale = true;
        }
        let about = pad.thread_about_name();
        if self.about.as_ref() != about {
            self.about = about.cloned();
            stale = true;
        }
        stale |= changed(&mut self.strip, pad.strip_state(cx));
        stale |= changed(&mut self.back, pad.back.is_empty());
        stale |= changed(&mut self.forward, pad.forward.is_empty());
        stale |= changed(&mut self.nav, pad.nav_state());
        stale |= changed(&mut self.sidebar, pad.sidebar_open);
        stale |= changed(&mut self.shared, pad.shared);
        stale |= changed(&mut self.today_cue, pad.today_cue);
        let failed = match &pad.save_state {
            SaveState::Failed(reason) => Some(reason),
            _ => None,
        };
        if self.failed.as_ref() != failed {
            self.failed = failed.cloned();
            stale = true;
        }
        let backup = crate::backup::status(cx).and_then(|s| s.error.as_ref());
        if self.backup.as_ref() != backup {
            self.backup = backup.cloned();
            stale = true;
        }
        // Only with Vim keys on: its line is worked out (and copied) only then.
        if pad.vim.is_some() || self.vim.is_some() {
            stale |= changed(&mut self.vim, pad.vim_line(cx));
        }
        stale
    }
}

impl Pad {
    /// The title bar, drawn afresh this frame if what it shows changed, else replayed.
    pub(super) fn titlebar_element(&mut self, style: &Style, cx: &gpui_kit::App) -> AnyElement {
        let mut shows = std::mem::take(&mut self.title_shows);
        let stale = shows.stale(self, cx);
        self.title_shows = shows;
        let view: Entity<TitleBar> = self.titlebar.clone();
        if stale {
            view.into_any_element()
        } else {
            view.cached(
                gpui_kit::StyleRefinement::default()
                    .flex_none()
                    .w_full()
                    .h(style.space.titlebar),
            )
            .into_any_element()
        }
    }

    /// How many times the title bar has been drawn rather than replayed, for tests.
    #[doc(hidden)]
    pub fn titlebar_renders(&self, cx: &gpui_kit::App) -> usize {
        self.titlebar.read(cx).renders()
    }

    /// pile's own title bar (`windows::titlebar`): the sidebar button, back and forward after
    /// the window buttons (`nav`), the title, or on a day page or one of its stems that day's
    /// week when it fits (`week`), and at the right a failed save if there is one, "Today →"
    /// into a new day (`day`) and Share on any page it would share. The title keeps clear of the buttons on both
    /// sides, so it stays centred.
    pub(super) fn render_titlebar(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let beside = super::nav::room_beside(style, touch::enabled(cx));
        let room = window.viewport_size().width - beside * 2.;
        let title = match self.render_week(style, room, window, cx) {
            Some(week) => crate::windows::Title::Fitted(week.into_any_element()),
            None => self.shown_title(cx).into(),
        };
        let nav = self.render_nav(style, window, cx);
        let indicator = self.indicator(style, cx).map(IntoElement::into_any_element);
        let cue = self.render_today_cue(style, cx);
        let share = self.render_share(style, window, cx);
        // A row only for two or more: an empty one, or one around a single item, would be laid
        // out for nothing.
        let trailing = match (indicator, cue, share) {
            (None, None, None) => None,
            (Some(one), None, None) => Some(one),
            (None, Some(one), None) => Some(one.into_any_element()),
            (None, None, Some(one)) => Some(one.into_any_element()),
            (indicator, cue, share) => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .children(indicator)
                    .children(cue)
                    .children(share)
                    .into_any_element(),
            ),
        };
        crate::windows::titlebar(style, title, trailing)
            .px(beside)
            .child(nav)
            .into_any_element()
    }
}
