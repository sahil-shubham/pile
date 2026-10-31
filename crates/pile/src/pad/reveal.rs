//! The sidebar coming out beside the page on the Mac, and going back: rather than appear or
//! vanish at once, it slides in from the window's left edge as the page makes room for it (the
//! writing column moving over with the page), and slides back out as the page takes the room
//! again. ⌘⇧L, the title bar's button, `Space e` / `Space o` and anything that opens or closes
//! the sidebar go through it.
//!
//! - Out over 200 ms, easing out: it answers the key at once and settles into place.
//! - Back over 160 ms, easing in: it gathers speed as it leaves, as anything leaving the screen
//!   does, and is gone sooner than it came. Quadratic rather than cubic, so it's already moving
//!   on the first frame and doesn't feel slow to answer.
//! - Turned back midway (the key or the button again), it goes from where it is, over its share
//!   of the time.
//! - With Reduce Motion on, it's there or gone at once.
//!
//! Frames are asked for only while it moves. Meanwhile the writing column keeps the width it
//! has beside the sidebar, so its text is wrapped again at most once, as before: as the sidebar
//! starts out, or once it's gone. While it slides the sidebar is drawn at each new place; at rest
//! it's replayed from its cache as before (`docs/research/render-cost.md` §7), in the same
//! element, so typing's frame doesn't change.
//!
//! The iPhone's sidebar is a panel over the page that slides on its own (`gestures`).

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Pixels, Window, div};

use super::Pad;
use crate::style::Style;
use crate::touch;

/// How long the sidebar takes to come all the way out.
const OUT: Duration = Duration::from_millis(200);
/// How long it takes to go all the way back.
const BACK: Duration = Duration::from_millis(160);

/// The sidebar on its way from `from` to `to` (0 gone, 1 out), since `at`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Reveal {
    from: f32,
    to: f32,
    at: Instant,
}

impl Reveal {
    /// How far out it is at `now`, and whether it's still moving. It covers its share of the
    /// whole way in that share of the time, so one turned back halfway takes half as long.
    fn level(&self, now: Instant) -> (f32, bool) {
        let span = (self.to - self.from).abs();
        let out = self.to > self.from;
        let whole = if out { OUT } else { BACK };
        let t = now.saturating_duration_since(self.at).as_secs_f32() / (whole.as_secs_f32() * span);
        if span == 0. || t >= 1. {
            return (self.to, false);
        }
        let eased = if out { ease_out(t) } else { t * t };
        (self.from + (self.to - self.from) * eased, true)
    }
}

/// Fast at first, settling.
fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}

impl Pad {
    /// The Mac's sidebar starts out (`open`) or back, from wherever it is now; at once with
    /// Reduce Motion on.
    pub(super) fn slide_sidebar(&mut self, open: bool, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            self.sidebar_slide = None;
            return;
        }
        let now = cx.background_executor().now();
        let to = if open { 1. } else { 0. };
        let from = self.sidebar_slide.map_or(1. - to, |slide| slide.level(now).0);
        self.sidebar_slide = Some(Reveal { from, to, at: now });
    }

    /// Puts the sidebar where it's going at once: a window opening with its sidebar out has it
    /// out from its first frame.
    pub fn settle_sidebar(&mut self) {
        self.sidebar_slide = None;
    }

    /// How far out the sidebar is this frame, 0 gone to 1 out, asking for the next frame while
    /// it moves.
    pub(super) fn sidebar_reveal(&mut self, window: &mut Window, cx: &App) -> f32 {
        let Some(slide) = self.sidebar_slide else {
            return if self.sidebar_open { 1. } else { 0. };
        };
        let (level, moving) = slide.level(cx.background_executor().now());
        if moving {
            window.request_animation_frame();
        } else {
            self.sidebar_slide = None;
        }
        level
    }

    /// Whether the sidebar would fit beside the page in a window `width` wide (`layout`).
    pub(super) fn sidebar_fits(width: Pixels, cx: &App) -> bool {
        let space = Style::get(cx).space;
        !touch::enabled(cx) && width >= space.sidebar + space.min_page
    }

    /// Whether the sidebar has its room beside the page: it's out, or on its way out or back,
    /// and fits. The writing column keeps to the rest (`column`) and the sidebar's slot is drawn.
    pub(super) fn column_beside_sidebar(&self, width: Pixels, cx: &App) -> bool {
        (self.sidebar_open || self.sidebar_slide.is_some()) && Self::sidebar_fits(width, cx)
    }

    /// The sidebar's place at the left of the page's row, `reveal` of the way out: at rest, the
    /// sidebar itself, replayed from its cache unless it changed; while it slides, a slot that
    /// wide with the sidebar's right edge on the page's. In the window from the moment it
    /// starts out (an empty slot), so the keys reach it at once.
    pub(super) fn render_sidebar_slot(
        &self,
        reveal: f32,
        width: Pixels,
        style: &Style,
        cx: &App,
    ) -> Option<AnyElement> {
        if !self.column_beside_sidebar(width, cx) {
            return None;
        }
        let sidebar = self.sidebar.clone()?;
        let full = style.space.sidebar;
        let cached = sidebar.cached(gpui_kit::StyleRefinement::default().w(full).h_full());
        if reveal >= 1. {
            return Some(cached.into_any_element());
        }
        let slot = (full * reveal).round();
        Some(
            div()
                .id("sidebar-slot")
                .debug_selector(|| "sidebar-slot".to_owned())
                .flex_none()
                .relative()
                .w(slot)
                .h_full()
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(slot - full)
                        .w(full)
                        .child(cached),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slide_turned_back_goes_on_from_where_it_was() {
        let at = Instant::now();
        let ms = |n: u64| at + Duration::from_millis(n);
        let out = Reveal {
            from: 0.,
            to: 1.,
            at,
        };
        assert_eq!(out.level(at), (0., true));
        let (half, moving) = out.level(ms(100));
        assert!(moving && 0.5 < half && half < 1., "eases out: past half at half time, {half}");
        assert_eq!(out.level(ms(200)), (1., false));
        // Turned back at 100 ms: back from there, over its share of the time.
        let back = Reveal {
            from: half,
            to: 0.,
            at: ms(100),
        };
        let (start, _) = back.level(ms(100));
        assert_eq!(start, half);
        let (early, _) = back.level(ms(110));
        assert!(early < half && half - early < 0.1, "eases in: slow to leave, {early}");
        let whole = Duration::from_secs_f32(BACK.as_secs_f32() * half);
        assert_eq!(back.level(ms(100) + whole), (0., false));
    }
}
