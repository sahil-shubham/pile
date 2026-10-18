//! Touch mode: pile under a finger, on a phone. The iOS app turns it on (`enable`); the Mac never
//! does, so its trackpad (whose scrolls carry touch phases too) keeps scrolling.
//!
//! In touch mode the sidebar is a panel over the page, pulled out by a swipe from the window's
//! left edge, and pulling the page down from its top opens the picker (`crate::pad`). The
//! sidebar's and the picker's rows are tall enough for a finger, and the picker is one column.

use std::time::Duration;

use gpui_kit::{App, Global, Pixels, px};

struct Touch;
impl Global for Touch {}

/// Turns touch mode on, for every window. Called once at launch, before a window opens.
pub fn enable(cx: &mut App) {
    cx.set_global(Touch);
}

pub fn enabled(cx: &App) -> bool {
    cx.has_global::<Touch>()
}

/// A swipe that starts this close to the window's left edge pulls out the panel.
pub const EDGE: Pixels = px(20.);
/// How far past its top the page is pulled down before letting go opens the picker.
pub const PULL: Pixels = px(70.);
/// A release faster than this, in points a second, leaves the panel the way it was flicked,
/// however far it got.
pub const FLICK: f32 = 400.;
/// How long the panel takes to slide the rest of the way in or out, and the page to settle back
/// after a pull.
pub const SLIDE: Duration = Duration::from_millis(200);
/// How dark the page gets under the open panel.
pub const SCRIM: f32 = 0.3;
/// The height of a row in the sidebar and the picker: Apple's smallest comfortable target.
pub const ROW: Pixels = px(44.);

/// The panel's width in a window `width` wide: most of it, leaving a strip of the page to tap.
pub fn panel_width(width: Pixels) -> Pixels {
    (width * 0.85).min(px(360.))
}

/// Room at the bottom of the screen for the home indicator, when nothing (the keyboard) covers
/// it: every iPhone with Face ID keeps 34 points there.
pub const HOME: Pixels = px(34.);
