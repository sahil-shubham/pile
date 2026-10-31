//! Back and forward without the keys or the title bar's buttons: a mouse's back and forward
//! buttons, the system's three-finger swipe (and the mice that send it), and two fingers across
//! the trackpad when "Swipe between pages" in System Settings says so, decided as Safari decides.
//!
//! GPUI gives the buttons and the three-finger swipe as presses of `MouseButton::Navigate`, which
//! do what ‹ and › do. Two fingers come as scroll steps with touch phases: `Started` as they land,
//! `Moved`, `Ended` (or `Cancelled`) as they lift, then the fling's momentum as more `Moved` steps
//! with no gesture under way. A gesture's first step that moves decides it, once: across more than
//! down, toward a page there is to go to, the setting on, and nothing under the fingers that would
//! scroll that way (a table that overflows and isn't at that edge, an image page zoomed past the
//! window's sides), it's a swipe; anything else scrolls to the end of the gesture, so a table
//! scrolled to its edge never turns into a swipe; the next gesture from there does. Momentum comes
//! after its gesture has ended, so it never starts one.
//!
//! A swipe moves the page with the fingers while a ‹ or › comes in from that side, darkening once
//! far enough; let go past [`THRESHOLD`] it goes back or forward, let go short of it (or brought
//! back) it does nothing, and its momentum goes nowhere. AppKit's own tracking
//! (`-[NSEvent trackSwipeEventWithOptions:…]`) would have to start inside GPUI's native scroll
//! handler, before the app has seen the event, and still leaves the drawing to the app: all it adds
//! is its threshold, so pile tracks the swipe itself.
//!
//! Mac only: touch mode (the iPhone) has its own pans (`gestures`).

use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Element, ElementId, Global, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, NavigationDirection,
    Pixels, Point, ScrollDelta, ScrollWheelEvent, TouchPhase, WeakEntity, Window, div, px,
};

use super::Pad;
use crate::style::Style;

/// How far two fingers go across before letting go goes back or forward.
pub const THRESHOLD: Pixels = px(100.);
/// A swipe's momentum: scroll steps no further apart than this after it ended.
const MOMENTUM_GAP: Duration = Duration::from_millis(150);
/// The ‹ or › circle's size, and how far in from the window's side it comes.
const HINT: Pixels = px(40.);
const HINT_IN: Pixels = px(16.);

/// Two fingers' swipe "between pages", as tests set it instead of the system's setting.
struct TwoFingerSwipes(bool);
impl Global for TwoFingerSwipes {}

/// Makes two-finger swipes on (or off) whatever System Settings says. For tests.
pub fn set_two_finger_swipes(on: bool, cx: &mut App) {
    cx.set_global(TwoFingerSwipes(on));
}

/// Whether two fingers swipe between pages: "Swipe between pages" set to "Scroll left or right
/// with two fingers" (or "with two or three"), as AppKit reports it, read at each swipe so a
/// change applies at once. Set to three fingers, the system sends its own swipe, a `Navigate`
/// press.
fn two_finger_swipes(cx: &App) -> bool {
    match cx.try_global::<TwoFingerSwipes>() {
        Some(set) => set.0,
        None => system_swipes(),
    }
}

#[cfg(target_os = "macos")]
fn system_swipes() -> bool {
    // SAFETY: a class method of NSEvent taking nothing and returning a BOOL.
    unsafe {
        objc2::msg_send![
            objc2::class!(NSEvent),
            isSwipeTrackingFromScrollEventsEnabled
        ]
    }
}

#[cfg(not(target_os = "macos"))]
fn system_swipes() -> bool {
    false
}

/// The two-finger gesture under way, as far as back and forward go.
#[derive(Default)]
pub(super) struct Swipe {
    state: State,
}

#[derive(Clone, Copy, Debug, Default)]
enum State {
    /// No gesture, or one that scrolls.
    #[default]
    Idle,
    /// Fingers down, not moved yet.
    Waiting,
    /// A swipe toward `way`, the fingers `moved` that way so far (less if they came back).
    Tracking { way: Way, moved: Pixels },
    /// A swipe let go: the momentum steps that follow, until `last` is `MOMENTUM_GAP` old.
    Done { last: Instant },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Back,
    Forward,
}

impl Way {
    /// Fingers moving right (the content right, as GPUI's deltas go) go back to what was before,
    /// coming in from the left.
    fn of(dx: Pixels) -> Way {
        if dx > px(0.) { Way::Back } else { Way::Forward }
    }

    /// `dx` along this way.
    fn along(self, dx: Pixels) -> Pixels {
        match self {
            Way::Back => dx,
            Way::Forward => -dx,
        }
    }
}

/// The window's root, watched for back and forward (Mac only: `Pad::render` wraps its root in
/// it). The root's own layout and paint, then the watcher's listeners after everything it
/// painted: no element of its own, so watching costs no layout and no paint, only registering
/// the listeners each frame. They see the mouse's back and forward presses, and every scroll step
/// before anything under it does.
pub(super) struct Watch {
    pub(super) pad: WeakEntity<Pad>,
    pub(super) root: AnyElement,
}

impl IntoElement for Watch {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Watch {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.root.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.root.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.root.paint(window, cx);
        let presses = self.pad.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            let MouseButton::Navigate(direction) = event.button else {
                return;
            };
            if !phase.capture() {
                return;
            }
            cx.stop_propagation();
            presses
                .update(cx, |pad, cx| match direction {
                    NavigationDirection::Back => pad.go_back(window, cx),
                    NavigationDirection::Forward => pad.go_forward(window, cx),
                })
                .ok();
        });
        let scrolls = self.pad.clone();
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if phase.capture()
                && scrolls
                    .update(cx, |pad, cx| pad.swipe_step(event, window, cx))
                    .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
    }
}

impl Pad {
    /// One scroll step. True when a swipe takes it, so nothing under it scrolls.
    fn swipe_step(
        &mut self,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let now = cx.background_executor().now();
        let was_tracking = matches!(self.swipe.state, State::Tracking { .. });
        let (taken, go) = self.swipe_state_step(event, now, cx);
        // The page and the hint follow a swipe, and go back when it ends.
        if was_tracking || matches!(self.swipe.state, State::Tracking { .. }) {
            cx.notify();
        }
        match go {
            Some(Way::Back) => self.go_back(window, cx),
            Some(Way::Forward) => self.go_forward(window, cx),
            None => {}
        }
        taken
    }

    /// The swipe's state after `event`: whether the swipe takes the event, and where to go if it
    /// was let go past the threshold.
    fn swipe_state_step(
        &mut self,
        event: &ScrollWheelEvent,
        now: Instant,
        cx: &App,
    ) -> (bool, Option<Way>) {
        // A mouse wheel's notches: never a swipe, and never a swipe's momentum.
        let ScrollDelta::Pixels(delta) = event.delta else {
            self.swipe.state = State::Idle;
            return (false, None);
        };
        if event.touch_phase == TouchPhase::Started {
            self.swipe.state = State::Waiting;
        }
        let taken = match self.swipe.state {
            State::Idle => false,
            State::Waiting if delta == Point::default() => false,
            State::Waiting => {
                self.swipe.state = self.decide_swipe(event.position, delta, cx);
                matches!(self.swipe.state, State::Tracking { .. })
            }
            State::Tracking { way, moved } => {
                self.swipe.state = State::Tracking {
                    way,
                    moved: moved + way.along(delta.x),
                };
                true
            }
            State::Done { last } => {
                let momentum = event.touch_phase == TouchPhase::Moved
                    && now.saturating_duration_since(last) < MOMENTUM_GAP;
                self.swipe.state = if momentum {
                    State::Done { last: now }
                } else {
                    State::Idle
                };
                momentum
            }
        };
        let mut go = None;
        if matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            match self.swipe.state {
                State::Tracking { way, moved } => {
                    self.swipe.state = State::Done { last: now };
                    if event.touch_phase == TouchPhase::Ended && moved >= THRESHOLD {
                        go = Some(way);
                    }
                }
                State::Waiting => self.swipe.state = State::Idle,
                State::Idle | State::Done { .. } => {}
            }
        }
        (taken, go)
    }

    /// What a gesture is, from its first step that moves: `delta`, at window point `at`.
    fn decide_swipe(&self, at: Point<Pixels>, delta: Point<Pixels>, cx: &App) -> State {
        if delta.x.abs() <= delta.y.abs() {
            return State::Idle;
        }
        let way = Way::of(delta.x);
        let somewhere = match way {
            Way::Back => !self.back.is_empty(),
            Way::Forward => !self.forward.is_empty(),
        };
        // Over something in front of the page (the image viewer, the picker, a menu), never.
        let over = self.image_viewer.is_some()
            || self.quick_open.is_some()
            || self.settings.is_some()
            || self.context_menu.is_some();
        if !somewhere || over || self.scrolls_sideways(at, delta.x, cx) || !two_finger_swipes(cx) {
            return State::Idle;
        }
        State::Tracking {
            way,
            moved: way.along(delta.x),
        }
    }

    /// Whether something under window point `at` would scroll sideways by `dx`: a table in the
    /// page, a thread's card or a link's preview, or an image page zoomed wider than the window.
    fn scrolls_sideways(&self, at: Point<Pixels>, dx: Pixels, cx: &App) -> bool {
        let page = self.card.is_none() && self.editor.read(cx).scrolls_sideways(at, dx);
        let image = || {
            self.file_image()
                .and_then(|viewer| viewer.read(cx).zoom())
                .is_some_and(|zoom| zoom.pans_sideways(f32::from(dx)))
        };
        let card = || {
            self.thread_card()
                .is_some_and(|card| card.read(cx).editor.read(cx).scrolls_sideways(at, dx))
        };
        let peek = || {
            self.peek_editor()
                .is_some_and(|editor| editor.read(cx).scrolls_sideways(at, dx))
        };
        page || image() || card() || peek()
    }

    /// How far a swipe has moved the page: a third of the way the fingers went, up to the
    /// threshold's worth; right going back, left going forward.
    pub(super) fn swipe_shift(&self) -> Option<Pixels> {
        let State::Tracking { way, moved } = self.swipe.state else {
            return None;
        };
        let shift = moved.clamp(px(0.), THRESHOLD) / 3.;
        Some(way.along(shift))
    }

    /// The ‹ or › coming in from the side a swipe goes to, dark once letting go would go there.
    pub(super) fn render_swipe_hint(
        &self,
        style: &Style,
        window: &Window,
    ) -> Option<impl IntoElement> {
        let State::Tracking { way, moved } = self.swipe.state else {
            return None;
        };
        let p = style.palette;
        let ready = moved >= THRESHOLD;
        let progress = (moved / THRESHOLD).clamp(0., 1.);
        let inset = -HINT + (HINT + HINT_IN) * progress;
        let (glyph, id) = match way {
            Way::Back => ("‹", "swipe-back"),
            Way::Forward => ("›", "swipe-forward"),
        };
        let hint = div()
            .debug_selector(move || id.to_owned())
            .absolute()
            .top((window.viewport_size().height - HINT) / 2.)
            .size(HINT)
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(style.type_.ui_size * 1.4)
            .bg(if ready { p.ink } else { p.faint.opacity(0.35) })
            .text_color(if ready { p.paper } else { p.muted })
            .opacity(0.4 + 0.6 * progress)
            .child(glyph);
        Some(match way {
            Way::Back => hint.left(inset),
            Way::Forward => hint.right(inset),
        })
    }
}
