//! The Mac's sidebar slides out beside the page and back rather than appearing at once
//! (`pad/reveal.rs`): the page's column moves over with it, a toggle midway turns it back from
//! where it is, Reduce Motion puts it in place at once, and at rest nothing asks for frames.
//! Through the real window and a pile in a temporary folder, on Thursday 29 October 2026.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, TestAppContext, VisualTestContext,
};
use pile::pad::Pad;
use pile::style::Style;
use pile_core::PileDir;
use pile_core::time::set_now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

fn launch<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> App<'a> {
    set_now(Some("2026-10-29T10:00[Asia/Kolkata]".parse().unwrap()));
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    std::fs::write(pile.days().join("2026-10-28.md"), "Yesterday.\n").unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let mut app = App {
        cx,
        window: main.window,
        pad: main.pad,
    };
    app.frames(500);
    app
}

/// Where things are in one frame of the slide.
#[derive(Debug)]
struct Frame {
    /// The slot's width while it slides; `None` at rest.
    slot: Option<Pixels>,
    /// The left of the sidebar's Files tab: where the sidebar is.
    files: Option<Pixels>,
    /// The left of the page's column.
    column: Pixels,
}

impl App<'_> {
    fn visual(&mut self) -> VisualTestContext {
        VisualTestContext::from_window(self.window, self.cx)
    }

    fn toggle(&mut self) {
        self.cx.simulate_keystrokes(self.window, "cmd-shift-l");
        self.cx.run_until_parked();
    }

    fn next_frame(&mut self) -> usize {
        let asked = self
            .cx
            .update_window(self.window, |_, window, cx| window.simulate_next_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
        asked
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

    /// Whether nothing asks for frame after frame.
    fn still(&mut self) -> bool {
        self.next_frame();
        self.next_frame() == 0
    }

    fn drawn(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.visual().debug_bounds(selector)
    }

    fn frame(&mut self) -> Frame {
        let column = self
            .cx
            .update(|cx| self.pad.read(cx).view_bounds(cx).left());
        Frame {
            slot: self.drawn("sidebar-slot").map(|b| b.size.width),
            files: self.drawn("tab Files").map(|b| b.left()),
            column,
        }
    }

    fn sidebar_width(&mut self) -> Pixels {
        self.cx.update(|cx| Style::get(cx).space.sidebar)
    }

    fn open(&mut self) -> bool {
        self.cx
            .update(|cx| self.pad.read(cx).sidebar().is_some())
    }
}

fn near(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() <= 1.
}

#[gpui_kit::test]
fn the_sidebar_slides_out_beside_the_page_and_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let full = app.sidebar_width();
    let closed = app.frame();
    assert_eq!(closed.slot, None);
    assert_eq!(closed.files, None, "no sidebar");
    assert!(app.still(), "at rest, nothing asks for frames");

    // Out: from nothing, past halfway at half its 200 ms (it eases out), all the way at 200.
    app.toggle();
    assert!(app.open());
    let start = app.frame();
    assert_eq!(start.slot, Some(Pixels::ZERO), "{start:?}");
    app.frames(96);
    let mid = app.frame();
    let slot = mid.slot.expect("sliding");
    assert!(full * 0.5 < slot && slot < full, "{mid:?}");
    // The sidebar's right edge on the page's: it comes in from the left, whole.
    let rest_files = mid.files.unwrap() - (slot - full);
    assert!(
        closed.column < mid.column,
        "the column moves over with it: {closed:?} → {mid:?}"
    );
    assert!(!app.still(), "while it slides, each frame asks for the next");
    app.frames(112);
    let out = app.frame();
    assert_eq!(out.slot, None, "at rest: the sidebar itself, {out:?}");
    assert!(near(out.files.unwrap(), rest_files), "{out:?}, {rest_files:?}");
    assert!(mid.column < out.column || near(mid.column, out.column), "{mid:?} → {out:?}");
    assert!(app.still(), "out: no more frames");

    // Back: 160 ms, easing in (slow to leave), then gone.
    app.toggle();
    assert!(!app.open(), "closed at once, as far as the keys go");
    app.frames(48);
    let leaving = app.frame();
    let slot = leaving.slot.expect("sliding back");
    assert!(full * 0.5 < slot && slot < full, "eases in: {leaving:?}");
    assert!(!app.still());
    app.frames(128);
    let gone = app.frame();
    assert_eq!((gone.slot, gone.files), (None, None), "{gone:?}");
    assert!(near(gone.column, closed.column), "{gone:?} vs {closed:?}");
    assert!(app.still(), "gone: no more frames");
    set_now(None);
}

#[gpui_kit::test]
fn the_sidebar_turned_back_midway_goes_back_from_where_it_is(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let full = app.sidebar_width();
    app.toggle();
    app.frames(48);
    let going = app.frame().slot.expect("on its way out");
    assert!(Pixels::ZERO < going && going < full, "{going:?}");
    // Back before it's out: from there, not from all the way out.
    app.toggle();
    app.next_frame();
    let back = app.frame().slot.expect("on its way back");
    assert!(back <= going && going - back < px(12.), "{going:?} → {back:?}");
    app.frames(16);
    assert!(app.frame().slot.expect("still going") < back);
    // And out again, from wherever that is, all the way.
    let turned = app.frame().slot.unwrap();
    app.toggle();
    app.next_frame();
    assert!(app.frame().slot.unwrap() >= turned);
    app.frames(200);
    assert_eq!(app.frame().slot, None);
    assert!(app.frame().files.is_some(), "out");
    assert!(app.open());
    assert!(app.still());
    set_now(None);
}

#[gpui_kit::test]
fn with_reduce_motion_the_sidebar_is_there_or_gone_at_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.cx.update(|cx| cx.set_reduce_motion(true));
    app.toggle();
    app.next_frame();
    let out = app.frame();
    assert_eq!(out.slot, None, "{out:?}");
    assert!(out.files.is_some(), "out at once");
    assert!(app.still());
    app.toggle();
    app.next_frame();
    let gone = app.frame();
    assert_eq!((gone.slot, gone.files), (None, None), "{gone:?}");
    assert!(app.still());
    set_now(None);
}

fn px(n: f32) -> Pixels {
    gpui_kit::px(n)
}
