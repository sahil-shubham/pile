//! The page reaches up to the title bar (Sahil, 2026-10-25): the editor's view starts right under
//! it, so scrolled text runs up to the title bar instead of being cut off a band below it, while
//! at the top the first line sits where it always has, the space between the title bar and the
//! first line below it. Through a real (headless) window.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, Entity, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext,
    point, px,
};
use pile::pad::Pad;
use pile::style::Style;
use pile_core::PileDir;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    _dir: tempfile::TempDir,
}

fn launch(cx: &mut TestAppContext) -> App<'_> {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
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
        _dir: dir,
    }
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn input(&mut self, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.cx.simulate_keystrokes(self.window, "enter");
            }
            if !line.is_empty() {
                self.cx.simulate_input(self.window, line);
            }
        }
        self.wait(16);
    }

    fn scroll(&mut self, dy: f32) {
        let at = self
            .cx
            .update(|cx| self.pad.read(cx).view_bounds(cx).center());
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(-dy))),
            ..Default::default()
        });
        self.wait(16);
    }
}

#[gpui_kit::test]
fn the_page_reaches_up_to_the_title_bar_and_its_first_line_stays_put(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let text = (0..60)
        .map(|i| format!("Line {i} of the page."))
        .collect::<Vec<_>>()
        .join("\n");
    app.input(&text);
    app.cx
        .update(|cx| app.pad.update(cx, |pad, cx| pad.set_selection(0..0, cx)));
    app.wait(16);
    let mut visual = VisualTestContext::from_window(app.window, app.cx);
    let title = visual
        .debug_bounds("titlebar")
        .expect("the title bar is drawn");
    let (view, first, top, scrolled) = app.cx.update(|cx| {
        let pad = app.pad.read(cx);
        (
            pad.view_bounds(cx),
            pad.bounds_at(0, cx).expect("the first line is on screen"),
            Style::get(cx).space.top,
            pad.scroll_top(cx),
        )
    });
    assert_eq!(scrolled, px(0.), "at the top");
    assert_eq!(
        view.top(),
        title.bottom(),
        "the page's view starts at the title bar"
    );
    assert_eq!(
        first.top(),
        title.bottom() + top,
        "the first line is where it was, the page's space below the title bar"
    );

    // Scrolled by that space, the first line is at the very top of the view, right under the
    // title bar, and still drawn.
    app.scroll(f32::from(top));
    let (view, first) = app.cx.update(|cx| {
        let pad = app.pad.read(cx);
        (pad.view_bounds(cx), pad.bounds_at(0, cx))
    });
    assert_eq!(view.top(), title.bottom());
    let first = first.expect("the first line is still in the view, under the title bar");
    assert!(
        (f32::from(first.top() - view.top())).abs() < 0.5,
        "scrolled text runs up to the title bar: {first:?} in {view:?}"
    );
}
