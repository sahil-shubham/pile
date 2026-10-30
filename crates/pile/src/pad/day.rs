//! The main window and the day (`docs/PLAN-v0-core-flows.md` §5): it gets Sahil writing on
//! today's page without taking him away from something he chose.
//!
//! - **Past midnight, on today's page**, writing goes on where it is; the window moves to the new
//!   day's page at the first minute without typing ("A new day"), or at once when pile comes
//!   forward.
//! - **Back after hours away into a new day** (the Mac asleep, pile behind another app, or just
//!   left): a window on a day page, whichever day he'd stepped to, comes to today's page, the one
//!   it was on a step back (⌘[). It happens when the window comes forward, at the first key
//!   (before the key lands, so the morning's first word is on the new page, and Vim's Insert mode
//!   carries over), or at the minute check while he's still away. A window on a note (a stem, any
//!   other file) keeps it: writing goes on there, and "Today →" in the title bar is a click away
//!   from today's page, as ⌘T is.
//!
//! "Away" is `AWAY` or more since the last sign of him at the window (a key, a page shown, the
//! window coming forward or going behind) with the date changed since. Timers count only the time
//! the Mac is awake, so it's the wall clock that tells: a sleeping Mac's minute check, and its
//! first key, come after a gap in the wall clock however few awake seconds have passed.

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{ClickEvent, Context, Div, MouseButton, Stateful, Window, div, px};
use jiff::{SignedDuration, Timestamp};
use pile_core::pile::day_of;
use pile_core::time::{now, timestamp};
use pile_vim::{self as vim, Mode};

use super::{Lasts, Pad, Shown};
use crate::style::Style;

/// How often the main window checks the wall clock for a new day. A check rather than a timer set
/// for midnight: timers count only the time the Mac is awake (`crate::backup`).
const DAY_CHECK_EVERY: Duration = Duration::from_secs(60);
/// How long typing has paused before a new day moves the page on, so a sentence written across
/// midnight stays on one page.
const NEW_DAY_AFTER: Duration = Duration::from_secs(60);
/// Away this long into a new day, and a window on a day page comes back to today's: a night's
/// sleep or an evening out, not a break across midnight.
const AWAY: SignedDuration = SignedDuration::from_hours(3);

/// When Sahil was last at a window. Only the instant: its date is worked out when it matters (a
/// gap of `AWAY` or more), so a key costs a clock read and no time-zone lookup.
#[derive(Clone, Copy)]
pub(super) struct Here(Timestamp);

impl Here {
    pub(super) fn now() -> Here {
        Here(timestamp())
    }

    /// Whether, at `now`, he's been away `AWAY` or more and a new day has begun since (both
    /// dates in the time zone of now).
    fn away_into_new_day(self, now: Timestamp) -> bool {
        if now.duration_since(self.0) < AWAY {
            return false;
        }
        let zone = pile_core::time::now().time_zone().clone();
        day_of(&now.to_zoned(zone.clone())) > day_of(&self.0.to_zoned(zone))
    }
}

impl Pad {
    /// Whether this window follows the day: the main window, not a card's page.
    fn keeps_the_day(&self) -> bool {
        !self.embedded && self.is_main()
    }

    /// Once a minute, the wall clock (`new_day`).
    pub(super) fn watch_the_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(DAY_CHECK_EVERY).await;
                if this
                    .update_in(cx, |pad, window, cx| pad.new_day(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// The minute check. Away into a new day, the window comes back to it (`come_back`) before
    /// he does. Otherwise a page that follows today moves to the new day's page once typing has
    /// paused for `NEW_DAY_AFTER`, with nothing waiting to be recorded and no take-in on its way:
    /// writing that runs past midnight stays on the day it was begun.
    fn new_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        if self.here.away_into_new_day(now.timestamp()) {
            self.come_back(window, cx);
            return;
        }
        let today = Shown::Day(day_of(&now));
        if !self.follows_today || self.shown.as_ref() == Some(&today) {
            return;
        }
        let still = cx
            .background_executor()
            .now()
            .duration_since(self.last_change);
        if self.batch.is_some() || self.taking_in() || still < NEW_DAY_AFTER {
            return;
        }
        self.go_today(window, cx);
        if self.shown.as_ref() == Some(&today) {
            self.say("A new day", Lasts::Briefly, cx);
        }
    }

    /// He's at the window (it came forward). Back after a new day began while he was away, the
    /// window comes back to it first (`come_back`). Whether it moved to today's page.
    pub(super) fn arrive(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.keeps_the_day() {
            return false;
        }
        let now = timestamp();
        let back = self.here.away_into_new_day(now);
        self.here = Here(now);
        back && self.come_back(window, cx)
    }

    /// A key, before it goes anywhere: he's here (`arrive`). If that brought today's page, a key
    /// typed in Vim's Insert mode goes on being typed, at the page's end, rather than taken as a
    /// Normal-mode command on the page just opened.
    pub(super) fn key_arrives(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let insert = self.vim_mode() == Some(Mode::Insert);
        if self.arrive(window, cx) && insert {
            let key = vim::Key {
                name: "A".to_owned(),
                ch: Some('A'),
                ctrl: false,
                at: Some(cx.background_executor().now()),
            };
            self.run_vim(Some(&key), window, cx);
        }
    }

    /// He's leaving the window (it went behind): the moment he was last here.
    pub(super) fn leave(&mut self) {
        if self.keeps_the_day() {
            self.here = Here::now();
        }
    }

    /// Back into a new day: a day page gives way to today's, a step back; a note he chose stays,
    /// with "Today →" in the title bar. Whether it moved to today's page.
    fn come_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let today = Shown::Day(day_of(&now()));
        match &self.shown {
            Some(shown) if *shown == today => false,
            Some(Shown::Day(_)) if !self.taking_in() => {
                self.go_today(window, cx);
                let moved = self.shown.as_ref() == Some(&today);
                if moved {
                    self.say("A new day", Lasts::Briefly, cx);
                }
                moved
            }
            Some(Shown::File(_)) if !self.today_cue => {
                self.today_cue = true;
                cx.notify();
                false
            }
            _ => false,
        }
    }

    /// "Today →" at the title bar's right, quiet as the week strip at rest, while a note he chose
    /// stays on screen into a new day (`come_back`). A click is ⌘T.
    pub(super) fn render_today_cue(
        &self,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.today_cue {
            return None;
        }
        let p = style.palette;
        Some(
            div()
                .id("today-cue")
                .debug_selector(|| "today-cue".to_owned())
                .px(px(6.))
                .rounded(px(5.))
                .text_color(p.muted)
                .hover(move |d| d.text_color(p.accent).bg(p.faint.opacity(0.22)))
                .child("Today →")
                // A button, not the title bar: pressing it doesn't move the window.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.go_today(window, cx)
                })),
        )
    }
}
