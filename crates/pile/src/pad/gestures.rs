//! The page under a finger, in touch mode (`crate::touch`). A swipe from the window's left edge
//! pulls the sidebar out as a panel over the page; it follows the finger and, let go, slides the
//! rest of the way out if it's past a third of its width or was flicked out, and back otherwise.
//! A swipe back across it, a tap beside it or anything chosen in it puts it away. Pulling the page
//! down past its top, from a pan that started there, opens the picker once the finger lifts past
//! `touch::PULL`.
//!
//! GPUI makes a pan into scroll steps with touch phases, all at the point the finger came down:
//! `Started` once it has moved past the slop, `Moved`, `Ended` when it lifts, then the fling's
//! momentum as more `Moved` steps and an `Ended`. The page sees each step before anything under it
//! and keeps the steps of the pans it takes, momentum included; the rest scroll as ever.

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Focusable, IntoElement, MouseButton, Pixels, Point, ScrollWheelEvent,
    TouchPhase, Window, black, canvas, div, px,
};

use super::Pad;
use crate::quick_open::Mode;
use crate::sidebar::View;
use crate::style::Style;
use crate::touch;

/// A finger that held still this long before lifting flicks nothing.
const STILL: Duration = Duration::from_millis(80);

/// Touch mode's state in a window.
#[derive(Default)]
pub(super) struct Gestures {
    pan: Pan,
    /// The panel finishing its way in or out after the finger let go.
    slide: Option<Slide>,
    /// The page settling back up after a pull.
    settle: Option<Settle>,
}

/// What the pan under way is to the page.
#[derive(Clone, Copy, Debug, Default)]
enum Pan {
    /// Not one the page takes: the page or the sidebar scrolls.
    #[default]
    Through,
    /// Just started, without a direction yet (a finger that stopped a fling).
    Waiting,
    /// Moving the panel: where it was when the finger came down (0 in, 1 out), how far the
    /// finger has moved across since, its speed in points a second and when it last moved.
    Panel {
        from: f32,
        moved: Pixels,
        speed: f32,
        at: Instant,
    },
    /// Pulling the page down past its top, this far.
    Pull(Pixels),
    /// Let go after the page took it: its momentum goes nowhere.
    Done,
}

#[derive(Clone, Copy)]
struct Slide {
    from: f32,
    to: f32,
    at: Instant,
}

#[derive(Clone, Copy)]
struct Settle {
    from: Pixels,
    at: Instant,
}

impl Pad {
    /// Sees every pan's scroll steps before anything under them does.
    pub(super) fn watch_pans(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let pad = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase.capture()
                        && pad
                            .update(cx, |pad, cx| pad.touch_scroll(event, window, cx))
                            .unwrap_or(false)
                    {
                        cx.stop_propagation();
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// One scroll step of a pan. True when the page takes it, so nothing under it scrolls.
    fn touch_scroll(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let delta = event.delta.pixel_delta(window.line_height());
        let now = cx.background_executor().now();
        if event.touch_phase == TouchPhase::Started {
            self.gestures.pan = Pan::Waiting;
        }
        let taken = self.pan_step(event.position, delta, now, window, cx);
        if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            let cancelled = event.touch_phase == TouchPhase::Cancelled;
            self.lift(cancelled, now, window, cx);
        }
        taken
    }

    fn pan_step(
        &mut self,
        at: Point<Pixels>,
        delta: Point<Pixels>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.gestures.pan {
            Pan::Through => false,
            Pan::Done => true,
            Pan::Waiting if delta == Point::default() => false,
            Pan::Waiting => {
                self.gestures.pan = self.decide(at, delta, now, window, cx);
                cx.notify();
                !matches!(self.gestures.pan, Pan::Through)
            }
            Pan::Panel {
                from,
                moved,
                speed,
                at,
            } => {
                let seconds = now.saturating_duration_since(at).as_secs_f32();
                let (speed, at) = if delta.x != px(0.) && seconds > 0. {
                    let now_speed = f32::from(delta.x) / seconds;
                    let speed = if speed == 0. {
                        now_speed
                    } else {
                        (speed + now_speed) / 2.
                    };
                    (speed, now)
                } else {
                    (speed, at)
                };
                self.gestures.pan = Pan::Panel {
                    from,
                    moved: moved + delta.x,
                    speed,
                    at,
                };
                cx.notify();
                true
            }
            Pan::Pull(pulled) => {
                let pulled = pulled + delta.y;
                // Back up past the top: from here the page scrolls.
                self.gestures.pan = if pulled > px(0.) {
                    Pan::Pull(pulled)
                } else {
                    Pan::Through
                };
                cx.notify();
                pulled > px(0.)
            }
        }
    }

    /// What a pan that has just shown its direction is: `at` is where it started, `delta` its
    /// first movement.
    fn decide(
        &mut self,
        at: Point<Pixels>,
        delta: Point<Pixels>,
        now: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pan {
        let across = delta.x.abs() > delta.y.abs();
        let panel = |from| Pan::Panel {
            from,
            moved: delta.x,
            speed: 0.,
            at: now,
        };
        if self.sidebar_open {
            // Across the open panel, or the page beside it: pushing the panel back.
            if !across {
                return Pan::Through;
            }
            self.gestures.slide = None;
            return panel(1.);
        }
        if self.quick_open.is_some() {
            return Pan::Through;
        }
        if across && delta.x > px(0.) && at.x <= touch::EDGE {
            self.gestures.pan = panel(0.);
            self.gestures.slide = None;
            let view = self
                .sidebar
                .as_ref()
                .map_or(View::Files, |s| s.read(cx).view());
            self.open_sidebar(view, false, window, cx);
            return self.gestures.pan;
        }
        if !across && delta.y > px(0.) && self.thread_card.is_none() && self.at_top(cx) {
            return Pan::Pull(delta.y);
        }
        Pan::Through
    }

    /// The finger lifted (or the system took the touch): the panel settles, a long enough pull
    /// opens the picker.
    fn lift(&mut self, cancelled: bool, now: Instant, window: &mut Window, cx: &mut Context<Self>) {
        match std::mem::take(&mut self.gestures.pan) {
            Pan::Panel {
                from,
                moved,
                speed,
                at,
            } => {
                let width = touch::panel_width(window.viewport_size().width);
                let reveal = (from + moved / width).clamp(0., 1.);
                let flicked =
                    now.saturating_duration_since(at) <= STILL && speed.abs() >= touch::FLICK;
                let out = if cancelled {
                    from >= 1.
                } else if flicked {
                    speed > 0.
                } else if from >= 1. {
                    reveal > 2. / 3.
                } else {
                    reveal > 1. / 3.
                };
                self.gestures.slide = Some(Slide {
                    from: reveal,
                    to: if out { 1. } else { 0. },
                    at: now,
                });
                if out {
                    if let Some(sidebar) = &self.sidebar {
                        sidebar.read(cx).focus_handle(cx).focus(window, cx);
                    }
                } else {
                    self.sidebar_open = false;
                    self.back_to_page(window, cx);
                }
                self.gestures.pan = Pan::Done;
            }
            Pan::Pull(pulled) => {
                self.gestures.settle = Some(Settle {
                    from: rubber(pulled),
                    at: now,
                });
                self.gestures.pan = Pan::Done;
                if !cancelled && pulled >= touch::PULL {
                    self.quick_open(Mode::Files, window, cx);
                }
            }
            Pan::Done => self.gestures.pan = Pan::Done,
            Pan::Through | Pan::Waiting => {}
        }
        cx.notify();
    }

    /// Whether the page is scrolled to its top (or has nothing to scroll).
    fn at_top(&self, cx: &App) -> bool {
        self.card.is_some()
            || self.shown.is_none()
            || self.editor.read(cx).at_top()
    }

    /// Where the panel is now, 0 in to 1 out, while it slides.
    fn sliding(&self, now: Instant) -> Option<f32> {
        let slide = self.gestures.slide?;
        let t = progress(slide.at, now);
        Some(slide.from + (slide.to - slide.from) * ease_out(t))
    }

    /// Touch mode: the sidebar slides out over the page, unless a finger is pulling it.
    pub(super) fn slide_panel_out(&mut self, cx: &mut Context<Self>) {
        if matches!(self.gestures.pan, Pan::Panel { .. }) {
            return;
        }
        let now = cx.background_executor().now();
        self.gestures.slide = Some(Slide {
            from: self.sliding(now).unwrap_or(0.),
            to: 1.,
            at: now,
        });
    }

    /// Puts the sidebar away; in touch mode the panel slides back in, on the Mac the sidebar
    /// slides away beside the page (`reveal`). Focus stays where it is.
    pub(super) fn close_panel(&mut self, cx: &mut Context<Self>) {
        if self.sidebar_open && touch::enabled(cx) {
            let now = cx.background_executor().now();
            self.gestures.slide = Some(Slide {
                from: self.sliding(now).unwrap_or(1.),
                to: 0.,
                at: now,
            });
        } else if self.sidebar_open {
            self.slide_sidebar(false, cx);
        }
        self.sidebar_open = false;
        cx.notify();
    }

    /// Touch mode: the sidebar as a panel over the page, with the page dimmed beside it, while
    /// it's out or on its way.
    pub(super) fn render_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !touch::enabled(cx) {
            return None;
        }
        let sidebar = self.sidebar.clone()?;
        let now = cx.background_executor().now();
        let width = touch::panel_width(window.viewport_size().width);
        let reveal = match (self.gestures.pan, self.gestures.slide) {
            (Pan::Panel { from, moved, .. }, _) => (from + moved / width).clamp(0., 1.),
            (_, Some(slide)) if progress(slide.at, now) >= 1. => {
                self.gestures.slide = None;
                slide.to
            }
            (_, Some(_)) => {
                window.request_animation_frame();
                self.sliding(now).unwrap_or(0.)
            }
            _ if self.sidebar_open => 1.,
            _ => 0.,
        };
        if reveal <= 0. && !self.sidebar_open {
            return None;
        }
        // On its way in, it no longer takes taps.
        let live = self.sidebar_open;
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("panel-scrim")
                        .absolute()
                        .inset_0()
                        .bg(black().opacity(touch::SCRIM * reveal))
                        .when(live, |scrim| {
                            scrim.occlude().on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| this.hide_sidebar(window, cx)),
                            )
                        }),
                )
                .child(
                    div()
                        .id("panel")
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(width * (reveal - 1.))
                        .w(width)
                        .shadow_lg()
                        .when(live, |panel| panel.occlude())
                        .child(sidebar),
                )
                .into_any_element(),
        )
    }

    /// How far a pull has moved the page down: with the finger, less and less the further it
    /// goes, then back up once it lets go.
    pub(super) fn pull_offset(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Pixels {
        if let Pan::Pull(pulled) = self.gestures.pan {
            return rubber(pulled);
        }
        let Some(settle) = self.gestures.settle else {
            return px(0.);
        };
        let t = progress(settle.at, cx.background_executor().now());
        if t >= 1. {
            self.gestures.settle = None;
            return px(0.);
        }
        window.request_animation_frame();
        settle.from * (1. - ease_out(t))
    }

    /// Says what the pull will do, in the room it opens above the page, fading in with it.
    pub(super) fn render_pull_hint(&self, pull: Pixels, style: &Style) -> Option<impl IntoElement> {
        if pull <= px(0.) {
            return None;
        }
        let ready = matches!(self.gestures.pan, Pan::Pull(pulled) if pulled >= touch::PULL);
        Some(
            div()
                .absolute()
                .top(style.space.titlebar)
                .left_0()
                .right_0()
                .h(pull)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .text_size(style.type_.small_size)
                .text_color(style.palette.muted)
                .opacity((pull / rubber(touch::PULL)).min(1.))
                .child(if ready {
                    "Release to open a file"
                } else {
                    "Pull to open a file"
                }),
        )
    }
}

/// How far the page moves for a pull this long: half as far, up to `touch::PULL`.
fn rubber(pulled: Pixels) -> Pixels {
    (pulled.max(px(0.)) * 0.5).min(touch::PULL)
}

/// How far through a slide that started `at` is, 0 to 1.
fn progress(at: Instant, now: Instant) -> f32 {
    (now.saturating_duration_since(at).as_secs_f32() / touch::SLIDE.as_secs_f32()).min(1.)
}

/// Fast, then easing into place.
fn ease_out(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}
