//! Back and forward from the mouse and the trackpad: a mouse's back and forward buttons (and the
//! system's three-finger swipe, which GPUI gives as the same presses), and two fingers across the
//! trackpad as Safari takes them: a gesture that starts across, over nothing that scrolls that
//! way, follows the fingers and goes back or forward once let go past `swipe::THRESHOLD`; one over
//! a table that scrolls that way scrolls it, to the end of the gesture. Through the real window
//! and a pile in a temporary folder, on Thursday 29 October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, NavigationDirection,
    Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext,
    point, px,
};
use jiff::civil::date;
use pile::pad::{Pad, Shown, swipe};
use pile_core::PileDir;
use pile_core::time::set_now;

/// Wide enough to scroll sideways in any window: forty columns.
fn wide_table() -> String {
    let row = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(40));
    format!("Above.\n\n{}{}{}\nBelow.\n", row("head"), row("---"), row("word"))
}

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

/// Today's page and two notes, two-finger swipes on.
fn launch<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> App<'a> {
    set_now(Some("2026-10-29T10:00[Asia/Kolkata]".parse().unwrap()));
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    std::fs::create_dir_all(pile.root().join("notes")).unwrap();
    std::fs::write(
        pile.root().join("notes/Reading.md"),
        "Books I mean to read this winter, and the ones I put down.\n",
    )
    .unwrap();
    std::fs::write(pile.root().join("notes/Wide.md"), wide_table()).unwrap();
    cx.update(pile::init);
    cx.update(|cx| swipe::set_two_finger_swipes(true, cx));
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn note(&self, name: &str) -> Shown {
        Shown::File(self.pile.root().join("notes").join(name))
    }

    fn today(&self) -> Shown {
        Shown::Day(date(2026, 10, 29))
    }

    fn visual(&mut self) -> VisualTestContext {
        VisualTestContext::from_window(self.window, self.cx)
    }

    fn open(&mut self, name: &str) {
        let path = self.pile.root().join("notes").join(name);
        self.cx.update(|cx| pile::windows::open(&path, None, cx));
        self.settle();
    }

    /// A point on the page's text: the start of its first line.
    fn on_text(&mut self) -> Point<Pixels> {
        let line = self
            .cx
            .update(|cx| self.pad.read(cx).bounds_at(0, cx))
            .expect("the first line is drawn");
        point(line.left() + px(20.), line.center().y)
    }

    /// The caret's box at the sixth body cell's start (`word`), where it's drawn now: in the
    /// table's viewport while it's scrolled a few columns either way.
    fn cell(&mut self) -> Bounds<Pixels> {
        let at = wide_table().find("| word").unwrap() + 2 + 7 * 5;
        self.cx
            .update(|cx| self.pad.read(cx).bounds_at(at, cx))
            .expect("the cell is drawn")
    }

    fn press(&mut self, direction: NavigationDirection) {
        let at = self.on_text();
        self.visual().simulate_event(MouseDownEvent {
            button: MouseButton::Navigate(direction),
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        });
        self.settle();
    }

    /// One step of a trackpad gesture at `at`, `phase` and moving `(dx, dy)` (positive: the
    /// content right or down, as the fingers go with natural scrolling).
    fn step(&mut self, at: Point<Pixels>, phase: TouchPhase, dx: f32, dy: f32) {
        self.visual().simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
            modifiers: Modifiers::none(),
            touch_phase: phase,
        });
        self.cx.executor().advance_clock(Duration::from_millis(16));
        self.cx.run_until_parked();
    }

    /// Two fingers landing at `at`, moving by each of `moves` and lifting.
    fn gesture(&mut self, at: Point<Pixels>, moves: &[(f32, f32)]) {
        self.step(at, TouchPhase::Started, 0., 0.);
        for &(dx, dy) in moves {
            self.step(at, TouchPhase::Moved, dx, dy);
        }
        self.step(at, TouchPhase::Ended, 0., 0.);
        // Past any momentum's reach.
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.settle();
    }

    fn hint(&mut self, id: &'static str) -> Option<Bounds<Pixels>> {
        self.visual().debug_bounds(id)
    }
}

fn assert_near(a: Pixels, b: Pixels, what: &str) {
    assert!((a - b).abs() < px(0.5), "{what}: {a:?} vs {b:?}");
}

#[gpui_kit::test]
fn the_mouse_buttons_go_back_and_forward(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let (today, reading) = (app.today(), app.note("Reading.md"));
    app.open("Reading.md");
    app.press(NavigationDirection::Back);
    assert_eq!(app.shown(), Some(today.clone()));
    app.press(NavigationDirection::Back);
    assert_eq!(app.shown(), Some(today), "nowhere further back: nothing");
    app.press(NavigationDirection::Forward);
    assert_eq!(app.shown(), Some(reading.clone()));
    app.press(NavigationDirection::Forward);
    assert_eq!(app.shown(), Some(reading), "nowhere further forward: nothing");
    set_now(None);
}

#[gpui_kit::test]
fn two_fingers_across_the_text_go_back_once_past_the_threshold(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let reading = app.note("Reading.md");
    app.open("Reading.md");
    let at = app.on_text();
    let before = app.cx.update(|cx| app.pad.read(cx).view_bounds(cx));

    // Short of the threshold: the page follows the fingers and ‹ comes in, then nothing.
    app.step(at, TouchPhase::Started, 0., 0.);
    app.step(at, TouchPhase::Moved, 30., 1.);
    app.step(at, TouchPhase::Moved, 40., 0.);
    let hint = app.hint("swipe-back").expect("‹ comes in from the left");
    assert!(hint.left() < px(30.), "{hint:?}");
    let moved = app.cx.update(|cx| app.pad.read(cx).view_bounds(cx));
    assert!(moved.left() > before.left(), "the page moves right with the fingers");
    app.step(at, TouchPhase::Ended, 0., 0.);
    app.settle();
    assert_eq!(app.shown(), Some(reading.clone()), "let go short of it: nothing");
    assert!(app.hint("swipe-back").is_none());
    let after = app.cx.update(|cx| app.pad.read(cx).view_bounds(cx));
    assert_eq!(after, before, "the page is back in place");

    // Past it, then brought back short of it: nothing.
    app.gesture(at, &[(60., 0.), (70., 0.), (-80., 0.)]);
    assert_eq!(app.shown(), Some(reading.clone()));

    // Past it: back.
    app.gesture(at, &[(40., 0.), (40., 0.), (40., 0.)]);
    assert_eq!(app.shown(), Some(app.today()));

    // And forward the other way.
    let at = app.on_text();
    app.gesture(at, &[(-60., 0.), (-60., 0.)]);
    assert_eq!(app.shown(), Some(reading));
    set_now(None);
}

#[gpui_kit::test]
fn a_table_that_scrolls_takes_the_gesture_to_its_end(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let wide = app.note("Wide.md");
    app.open("Wide.md");
    let start = app.cell();
    let at = point(start.left() + px(10.), start.center().y);

    // Toward forward, where there's nothing to go to: the table scrolls.
    app.gesture(at, &[(-60., 0.), (-60., 0.)]);
    let scrolled = app.cell();
    assert_near(scrolled.left(), start.left() - px(120.), "the table scrolled");

    // Back, over a table that can scroll back: it scrolls, past its edge, and nothing else.
    app.step(at, TouchPhase::Started, 0., 0.);
    app.step(at, TouchPhase::Moved, 60., 0.);
    assert_near(app.cell().left(), start.left() - px(60.), "the table scrolls back");
    for _ in 0..4 {
        app.step(at, TouchPhase::Moved, 60., 0.);
    }
    assert!(app.hint("swipe-back").is_none());
    app.step(at, TouchPhase::Ended, 0., 0.);
    app.settle();
    assert_near(app.cell().left(), start.left(), "at the table's edge");
    assert_eq!(
        app.shown(),
        Some(wide.clone()),
        "reaching the edge mid-gesture doesn't go back"
    );

    // A new gesture from the edge goes back.
    app.gesture(at, &[(60., 0.), (60., 0.)]);
    assert_eq!(app.shown(), Some(app.today()));
    set_now(None);
}

#[gpui_kit::test]
fn vertical_gestures_momentum_and_the_setting_off_never_go_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let reading = app.note("Reading.md");
    app.open("Reading.md");
    let at = app.on_text();

    // Starting down, then across: a scroll to its end.
    app.gesture(at, &[(2., 20.), (80., 0.), (80., 0.)]);
    assert_eq!(app.shown(), Some(reading.clone()), "a vertical gesture");

    // Momentum: steps across with no gesture under way.
    for _ in 0..6 {
        app.step(at, TouchPhase::Moved, 60., 0.);
    }
    app.settle();
    assert_eq!(app.shown(), Some(reading.clone()), "momentum");
    assert!(app.hint("swipe-back").is_none());

    // A swipe's own momentum after it let go short: still nothing.
    app.step(at, TouchPhase::Started, 0., 0.);
    app.step(at, TouchPhase::Moved, 50., 0.);
    app.step(at, TouchPhase::Ended, 0., 0.);
    for _ in 0..6 {
        app.step(at, TouchPhase::Moved, 40., 0.);
    }
    app.settle();
    assert_eq!(app.shown(), Some(reading.clone()), "a swipe's momentum");

    // "Swipe between pages" off: two fingers only scroll, and the buttons still go back.
    app.cx
        .update(|cx| swipe::set_two_finger_swipes(false, cx));
    app.gesture(at, &[(80., 0.), (80., 0.)]);
    assert_eq!(app.shown(), Some(reading), "the setting off");
    assert!(app.hint("swipe-back").is_none());
    app.press(NavigationDirection::Back);
    assert_eq!(app.shown(), Some(app.today()));
    set_now(None);
}
