//! View → Focus Mode (F8) and Typewriter Mode (F9) through a real (headless) window and the real
//! key bindings (PLAN-editor D25, `e7/modes-find.md` §4): the first time each is turned on it
//! says what it does (row 123); both are remembered; turning either on or off keeps the selection
//! and the top line (row 138); the outline's jump shows the page around the heading until the next
//! key; in typewriter mode a triple click selects its line without moving the page (row 35), and
//! typing and ↓ keep the caret's line in the middle (row 124).

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, OwnedMenuItem,
    Pixels, Point, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext, point, px,
};
use pile::pad::Pad;
use pile::settings::Settings;
use pile_core::PileDir;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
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
    cx.update(pile::set_menus);
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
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

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(16);
    }

    /// Types `text` key by key; a newline is ⇧Enter, a line break (Enter starts a new paragraph).
    fn input(&mut self, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.cx.simulate_keystrokes(self.window, "shift-enter");
            }
            if !line.is_empty() {
                self.cx.simulate_input(self.window, line);
            }
        }
        self.wait(16);
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn ticked(&mut self, item: &str) -> bool {
        self.cx.update(|cx| {
            cx.get_menus()
                .unwrap()
                .iter()
                .flat_map(|menu| menu.items.iter())
                .any(|i| {
                    matches!(i, OwnedMenuItem::Action { name, checked, .. }
                        if name == item && *checked)
                })
        })
    }

    fn settings(&self) -> Settings {
        Settings::load(&self.pile)
    }

    fn modes(&mut self) -> (bool, bool) {
        self.cx.update(|cx| {
            let config = self.pad.read(cx).view_config(cx);
            (config.focus, config.typewriter)
        })
    }

    fn veiled(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).focus_veiled(cx))
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn selection(&mut self) -> std::ops::Range<usize> {
        self.cx.update(|cx| self.pad.read(cx).selection(cx))
    }

    fn select(&mut self, range: std::ops::Range<usize>) {
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.set_selection(range, cx)));
        self.wait(16);
    }

    /// The top of the line holding `offset`, from the top of the page's view (a notice under the
    /// title bar moves the view, not what's in it).
    fn top_of(&mut self, offset: usize) -> Pixels {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.bounds_at(offset, cx).expect("laid out").top() - pad.view_bounds(cx).top()
        })
    }

    fn scroll_top(&mut self) -> Pixels {
        self.cx.update(|cx| self.pad.read(cx).scroll_top(cx))
    }

    /// The caret's line's middle less the page's.
    fn off_centre(&mut self) -> f32 {
        let (caret, view) = self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            (
                pad.caret_bounds(cx).expect("on screen"),
                pad.view_bounds(cx),
            )
        });
        f32::from(caret.center().y - view.center().y)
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

    /// Presses `count` times at `p`, as a double or triple click does.
    fn clicks(&mut self, p: Point<Pixels>, count: usize) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        for click_count in 1..=count {
            visual.simulate_event(MouseDownEvent {
                button: MouseButton::Left,
                position: p,
                modifiers: Modifiers::none(),
                click_count,
                first_mouse: false,
            });
            visual.simulate_event(MouseUpEvent {
                button: MouseButton::Left,
                position: p,
                modifiers: Modifiers::none(),
                click_count,
            });
        }
        self.wait(16);
    }
}

fn lines(n: usize) -> String {
    (0..n)
        .map(|i| format!("Line {i} of the page."))
        .collect::<Vec<_>>()
        .join("\n")
}

#[gpui_kit::test]
fn each_mode_says_what_it_does_the_first_time_and_is_remembered(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.input("A few words.");
    assert_eq!(app.modes(), (false, false));
    assert!(!app.ticked("Focus Mode") && !app.ticked("Typewriter Mode"));

    app.keys("f8");
    assert_eq!(app.modes(), (true, false));
    assert!(app.ticked("Focus Mode"));
    let said = app.notice().expect("the first time, a notice");
    assert!(
        said.starts_with("Focus Mode:") && said.contains("F8"),
        "{said}"
    );
    let settings = app.settings();
    assert!(settings.editor.focus && settings.editor.focus_explained);
    app.wait(5_000);
    assert_eq!(app.notice(), None, "it goes after a few seconds");
    app.keys("f8");
    assert_eq!(app.modes(), (false, false));
    assert!(!app.settings().editor.focus);
    app.keys("f8");
    assert_eq!(app.notice(), None, "the second time it says nothing");
    assert!(app.settings().editor.focus);

    app.cx
        .dispatch_action(app.window, pile::ToggleTypewriterMode);
    app.wait(16);
    assert_eq!(app.modes(), (true, true));
    assert!(app.ticked("Typewriter Mode"));
    let said = app.notice().expect("typewriter's own first time");
    assert!(
        said.starts_with("Typewriter Mode:") && said.contains("F9"),
        "{said}"
    );
    app.wait(5_000);
    app.keys("f9");
    app.keys("f9");
    assert_eq!(app.notice(), None);
    let settings = app.settings();
    assert!(settings.editor.typewriter && settings.editor.typewriter_explained);
    assert_eq!(app.body(), "A few words.", "nothing written");
}

#[gpui_kit::test]
fn turning_a_mode_on_or_off_keeps_the_selection_and_the_top_line(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let text = lines(80);
    app.input(&text);
    app.keys("cmd-up");
    app.scroll(600.);
    let line = text.find("Line 30 ").unwrap();
    app.select(line..line + 6);
    let top = text.find("Line 26 ").unwrap();
    let (sel, y) = (app.selection(), app.top_of(top));
    for keys in ["f8", "f9", "f8", "f9"] {
        app.keys(keys);
        assert_eq!(app.selection(), sel, "{keys}: the selection stays");
        assert_eq!(app.top_of(top), y, "{keys}: the line stays where it was");
    }
    // Private mode too (row 138 names all three).
    app.cx.dispatch_action(app.window, pile::TogglePrivate);
    app.wait(16);
    assert_eq!((app.selection(), app.top_of(top)), (sel.clone(), y));
    app.cx.dispatch_action(app.window, pile::TogglePrivate);
    app.wait(16);
    assert_eq!((app.selection(), app.top_of(top)), (sel, y));
}

#[gpui_kit::test]
fn the_outline_shows_the_page_around_the_heading_until_the_next_key(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.input(&format!("# One\n{}\n# Two\n{}", lines(30), lines(30)));
    app.keys("f8");
    assert!(app.veiled());
    app.keys("ctrl-cmd-2");
    app.keys("down enter");
    let body = app.body();
    let at = app.selection().start;
    let heading = body.find("# Two").unwrap();
    assert!(
        (heading..=heading + 2).contains(&at),
        "at the heading: {at} vs {heading}"
    );
    assert!(!app.veiled(), "the jump lifts the veil");
    app.input("x");
    assert!(app.veiled(), "the next key brings it back");
}

#[gpui_kit::test]
fn typewriter_keeps_the_line_in_the_middle_and_a_triple_click_where_it_is(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let text = lines(80);
    app.input(&text);
    app.keys("f9");
    app.wait(5_000);

    // ↓ centres at once.
    app.keys("cmd-up down down");
    assert!(app.off_centre().abs() <= 2.0, "↓: {}", app.off_centre());

    // A triple click selects its line and moves nothing (row 35).
    let target = text.find("Line 4 ").unwrap() + 2;
    let at = app
        .cx
        .update(|cx| app.pad.read(cx).bounds_at(target, cx))
        .expect("on screen");
    let top = app.scroll_top();
    app.clicks(point(at.left() + px(1.), at.center().y), 3);
    app.wait(400);
    assert_eq!(app.scroll_top(), top, "no jump between or after the clicks");
    let sel = app.selection();
    let selected = &text[sel.start..sel.end.min(text.len())];
    assert!(
        selected.starts_with("Line 4 of the page."),
        "the line: {selected:?}"
    );

    // Typing centres once it pauses.
    app.keys("right");
    let end = text.find("Line 70 ").unwrap();
    app.select(end..end);
    app.input("More ");
    app.wait(250);
    assert!(
        app.off_centre().abs() <= 2.0,
        "after the pause: {}",
        app.off_centre()
    );
}
