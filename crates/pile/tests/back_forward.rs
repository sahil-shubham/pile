//! Back and forward in the title bar: two buttons after the window buttons that do what ⌘[ and
//! ⌘] do, unusable at either end of the history, lit up under the pointer over a moment, and
//! never under the week strip. Through the real window and a pile in a temporary folder, on
//! Thursday 29 October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Hsla, Modifiers, Pixels, Point,
    TestAppContext, VisualTestContext, px, size,
};
use jiff::civil::date;
use pile::pad::{Pad, Shown};
use pile::style::Style;
use pile_core::PileDir;
use pile_core::time::set_now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

/// Today's page, yesterday's and a note.
fn launch<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> App<'a> {
    set_now(Some("2026-10-29T10:00[Asia/Kolkata]".parse().unwrap()));
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    std::fs::write(pile.days().join("2026-10-28.md"), "Yesterday.\n").unwrap();
    std::fs::create_dir_all(pile.root().join("notes")).unwrap();
    std::fs::write(pile.root().join("notes/Reading.md"), "Books.\n").unwrap();
    cx.update(pile::init);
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

    fn visual(&mut self) -> VisualTestContext {
        VisualTestContext::from_window(self.window, self.cx)
    }

    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        self.visual()
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
    }

    fn open(&mut self, rel: &str) {
        let path = self.pile.root().join(rel);
        self.cx.update(|cx| pile::windows::open(&path, None, cx));
        self.settle();
    }

    fn click(&mut self, selector: &'static str) {
        let at = self.bounds(selector).center();
        self.visual().simulate_click(at, Modifiers::none());
        self.settle();
    }

    /// The tint painted behind a button, if any.
    fn tint(&mut self, selector: &'static str) -> Option<Hsla> {
        let at = self.bounds(selector);
        self.cx
            .update_window(self.window, |_, window, _| {
                let scale = window.scale_factor();
                window.painted_quads().into_iter().find_map(|q| {
                    let b = q.bounds;
                    let same = (b.origin.x.as_f32() / scale - f32::from(at.left())).abs() < 0.5
                        && (b.origin.y.as_f32() / scale - f32::from(at.top())).abs() < 0.5
                        && (b.size.width.as_f32() / scale - f32::from(at.size.width)).abs() < 0.5;
                    same.then(|| q.background.as_solid()).flatten()
                })
            })
            .unwrap()
    }

    fn pointer(&mut self, at: Point<Pixels>) {
        self.visual()
            .simulate_mouse_move(at, None, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// Lets `ms` pass a frame (16 ms) at a time, drawing each frame asked for.
    fn frames(&mut self, ms: u64) {
        let mut left = ms;
        while left > 0 {
            let step = left.min(16);
            self.cx
                .executor()
                .advance_clock(Duration::from_millis(step));
            self.next_frame();
            left -= step;
        }
    }

    /// Whether nothing asks for frame after frame: once what's pending is drawn (a redraw also
    /// leaves the input method's place to update on the next frame), no more is asked for.
    fn still(&mut self) -> bool {
        self.next_frame();
        self.next_frame() == 0
    }

    fn next_frame(&mut self) -> usize {
        let asked = self
            .cx
            .update_window(self.window, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
        asked
    }

    fn sidebar_open(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).sidebar().is_some())
    }
}

#[gpui_kit::test]
fn the_sidebar_button_shows_and_hides_the_sidebar_as_the_key_does(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    assert!(!app.sidebar_open());
    app.click("toggle-sidebar");
    assert!(app.sidebar_open(), "a click shows it");
    app.click("toggle-sidebar");
    assert!(!app.sidebar_open(), "again hides it");
    // ⌘⇧L and the button are one toggle.
    app.cx.simulate_keystrokes(app.window, "cmd-shift-l");
    app.settle();
    assert!(app.sidebar_open());
    app.click("toggle-sidebar");
    assert!(!app.sidebar_open());
    set_now(None);
}

#[gpui_kit::test]
fn the_sidebar_button_lights_up_and_settles_like_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let full = app
        .cx
        .update(|cx| Style::get(cx).palette.faint.opacity(0.22));
    let page = app
        .cx
        .update(|cx| app.pad.read(cx).view_bounds(cx).center());
    app.pointer(page);
    assert!(app.still(), "at rest, nothing asks for frames");
    let over = app.bounds("toggle-sidebar").center();
    app.pointer(over);
    app.frames(75);
    let half = app.tint("toggle-sidebar").expect("on its way");
    assert!(0. < half.a && half.a < full.a, "{half:?}");
    assert!(!app.still(), "while it fades, each frame asks for the next");
    app.frames(100);
    assert_eq!(app.tint("toggle-sidebar"), Some(full));
    assert!(app.still(), "done: no more frames");
    app.pointer(page);
    app.frames(250);
    assert_eq!(app.tint("toggle-sidebar"), None, "dim again");
    assert!(app.still());
    set_now(None);
}

#[gpui_kit::test]
fn the_buttons_go_back_and_forward_as_the_keys_do(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let today = Shown::Day(date(2026, 10, 29));
    let note = Shown::File(app.pile.root().join("notes/Reading.md"));
    app.open("notes/Reading.md");
    app.cx.simulate_keystrokes(app.window, "alt-cmd-[");
    app.settle();
    let yesterday = Shown::Day(date(2026, 10, 28));
    assert_eq!(app.shown(), Some(yesterday.clone()));

    app.click("go-back");
    assert_eq!(app.shown(), Some(note.clone()), "on a note");
    app.click("go-back");
    assert_eq!(app.shown(), Some(today.clone()), "on a day page");
    app.click("go-forward");
    assert_eq!(app.shown(), Some(note));
    app.click("go-forward");
    assert_eq!(app.shown(), Some(yesterday));
    // The keys walk the same history.
    app.cx.simulate_keystrokes(app.window, "cmd-[ cmd-[");
    app.settle();
    assert_eq!(app.shown(), Some(today));
    set_now(None);
}

#[gpui_kit::test]
fn a_button_with_nowhere_to_go_stays_dark(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let today = Shown::Day(date(2026, 10, 29));
    // Just opened: nothing behind or ahead; the pointer doesn't light either. (A press there
    // is the title bar's: it moves the window.)
    for button in ["go-back", "go-forward"] {
        let over = app.bounds(button).center();
        app.pointer(over);
        app.frames(300);
        assert_eq!(app.tint(button), None, "{button} doesn't light up");
    }

    // A note opened: back works, forward still has nowhere to go.
    app.open("notes/Reading.md");
    let over = app.bounds("go-forward").center();
    app.pointer(over);
    app.frames(300);
    assert_eq!(app.tint("go-forward"), None);
    let over = app.bounds("go-back").center();
    app.pointer(over);
    app.frames(300);
    assert!(app.tint("go-back").is_some(), "back lights up");
    app.click("go-back");
    assert_eq!(app.shown(), Some(today));
    // Now back is the end, and forward has somewhere to go.
    let over = app.bounds("go-back").center();
    app.pointer(over);
    app.frames(300);
    assert_eq!(app.tint("go-back"), None, "back has nowhere to go");
    let over = app.bounds("go-forward").center();
    app.pointer(over);
    app.frames(300);
    assert!(app.tint("go-forward").is_some());
    set_now(None);
}

#[gpui_kit::test]
fn a_button_lights_up_under_the_pointer_over_a_moment(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.open("notes/Reading.md");
    let full = app
        .cx
        .update(|cx| Style::get(cx).palette.faint.opacity(0.22));
    let page = app
        .cx
        .update(|cx| app.pad.read(cx).view_bounds(cx).center());
    let over = app.bounds("go-back").center();
    app.pointer(page);
    assert_eq!(app.tint("go-back"), None);
    assert!(app.still(), "at rest, nothing asks for frames");

    app.pointer(over);
    assert_eq!(
        app.tint("go-back"),
        None,
        "nothing yet as the pointer arrives"
    );
    app.frames(75);
    let half = app.tint("go-back").expect("on its way");
    assert!(0. < half.a && half.a < full.a, "{half:?}");
    assert!(!app.still(), "while it fades, each frame asks for the next");
    app.frames(100);
    assert_eq!(app.tint("go-back"), Some(full));
    assert!(app.still(), "done: no more frames");

    app.pointer(page);
    app.frames(250);
    assert_eq!(app.tint("go-back"), None, "dim again");
    assert!(app.still());
    set_now(None);
}

/// The sidebar button sits 10 pt after AppKit's window buttons (three 14 pt circles, 9 pt apart,
/// measured from AppKit's own), back 6 pt after it, and the week strip keeps as clear of forward
/// at any width it's shown at.
#[gpui_kit::test]
fn the_week_strip_keeps_clear_of_the_buttons(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let buttons_end = app
        .cx
        .update(|cx| f32::from(Style::get(cx).space.window_buttons.x) + 14. * 3. + 9. * 2.);
    let sidebar = app.bounds("toggle-sidebar");
    assert!(
        (f32::from(sidebar.left()) - buttons_end - 10.).abs() < 0.5,
        "{sidebar:?}, the window buttons ending at {buttons_end}"
    );
    let back = app.bounds("go-back");
    assert!(
        (f32::from(back.left() - sidebar.right()) - 6.).abs() < 0.5,
        "{back:?} 6 pt after {sidebar:?}"
    );
    // Narrower and narrower: while the week shows, 10 pt clear of forward.
    for width in (560..=900).rev().step_by(10) {
        app.visual()
            .simulate_resize(size(px(width as f32), px(600.)));
        app.settle();
        let forward = app.bounds("go-forward");
        if let Some(week) = app.visual().debug_bounds("week") {
            assert!(
                week.left() >= forward.right() + px(9.5),
                "{week:?} 10 pt right of {forward:?} in a window {width} wide"
            );
        } else {
            assert!(width < 900, "the week shows in a window {width} wide");
        }
    }
    // Too narrow for the week beside the buttons: the date instead.
    app.visual().simulate_resize(size(px(560.), px(600.)));
    app.settle();
    assert!(app.visual().debug_bounds("week").is_none(), "no strip");
    assert!(app.visual().debug_bounds("go-back").is_some());
    set_now(None);
}
