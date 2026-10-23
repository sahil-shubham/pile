//! The right-click menu, through a real (headless) window: a right-click where it lands opens
//! pile's menu with what fits there; the keys and the pointer move through it and choose; a
//! click or scroll elsewhere, Esc, and the window going to the back close it without doing
//! anything more.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext, point, px,
};
use pile::context_menu::Item;
use pile::pad::Pad;
use pile_core::PileDir;

/// The open menu in words (`Item::labels`), and the stop picked.
type Shown = (Vec<String>, Option<(usize, usize)>);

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
        pile::windows::init(pile, cx);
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
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(50);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(50);
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn selection(&mut self) -> std::ops::Range<usize> {
        self.cx
            .update(|cx| self.pad.read(cx).editor().read(cx).selected_range())
    }

    /// Selects bytes `from..to` of a one-line page, with the keys.
    fn select(&mut self, from: usize, to: usize) {
        let keys = std::iter::once("cmd-left".to_owned())
            .chain(std::iter::repeat_n("right".to_owned(), from))
            .chain(std::iter::repeat_n("shift-right".to_owned(), to - from))
            .collect::<Vec<_>>()
            .join(" ");
        self.keys(&keys);
    }

    /// Where the character at byte `offset` of the page is drawn, in the window.
    fn at(&mut self, offset: usize) -> Point<Pixels> {
        let pad = self.pad.clone();
        let bounds = self
            .cx
            .update(|cx| pad.read(cx).bounds_at(offset, cx))
            .expect("laid out");
        point(bounds.left() + px(2.), bounds.top() + bounds.size.height / 2.)
    }

    fn press(&mut self, button: MouseButton, at: Point<Pixels>) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_event(MouseDownEvent {
            button,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        });
        visual.simulate_event(MouseUpEvent {
            button,
            position: at,
            modifiers: Modifiers::none(),
            click_count: 1,
        });
        self.wait(16);
    }

    /// Right-clicks the character at byte `offset`.
    fn right_click(&mut self, offset: usize) {
        let at = self.at(offset);
        self.press(MouseButton::Right, at);
    }

    fn menu(&mut self) -> Option<Shown> {
        self.cx.update(|cx| {
            self.pad
                .read(cx)
                .context_menu()
                .map(|m| (Item::labels(&m.items), m.selected))
        })
    }

    fn labels(&mut self) -> Vec<String> {
        self.menu().expect("the menu is open").0
    }
}

#[gpui_kit::test]
fn a_right_click_opens_what_fits_where_it_landed(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    let text = "a ==good== idea https://example.com";
    app.type_text(text);
    assert!(app.menu().is_none());

    // In the highlight: the caret goes there; changing or removing it, nothing to cut.
    app.right_click(text.find("good").unwrap() + 1);
    let labels = app.labels();
    assert!(labels.contains(&"(Cut)".into()), "{labels:?}");
    assert!(labels.contains(&"Highlight ▸ Green".into()));
    assert!(labels.contains(&"Highlight ▸ Remove".into()));
    assert!(!labels.contains(&"Ask About Selection".into()));
    assert!(labels.contains(&"Page History…".into()));
    assert_eq!(app.selection(), 5..5);
    app.keys("escape");
    assert!(app.menu().is_none());

    // Inside a selection: it stays, to cut, highlight or ask about.
    let idea = text.find("idea").unwrap();
    app.select(idea, idea + 4);
    app.right_click(idea + 1);
    assert_eq!(app.selection(), idea..idea + 4, "the selection stays");
    let labels = app.labels();
    assert!(labels.contains(&"Cut".into()), "{labels:?}");
    assert!(labels.contains(&"Highlight ▸ Pink".into()));
    assert!(!labels.contains(&"Highlight ▸ Remove".into()), "nothing to remove");
    assert!(labels.contains(&"Ask About Selection".into()));
    app.keys("escape");

    // On the address: its commands first.
    app.right_click(text.find("example").unwrap());
    assert_eq!(
        app.labels()[..3],
        ["Open Link", "Open Link in New Window", "Copy Address"]
    );
}

#[gpui_kit::test]
fn the_keys_move_through_the_menu_and_choose(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.type_text("a good idea");
    app.select(2, 6);
    app.right_click(3);
    assert_eq!(app.menu().unwrap().1, None, "nothing picked yet");

    // ↓ to the first row there is (Cut), on to the colours, → along them to blue.
    app.keys("down");
    assert_eq!(app.menu().unwrap().1, Some((0, 0)));
    app.keys("down down down right right");
    let (labels, picked) = app.menu().unwrap();
    assert_eq!(picked, Some((4, 2)), "{labels:?}");
    // Letters don't reach the page while the menu is open.
    app.keys("x");
    assert_eq!(app.body(), "a good idea");
    app.keys("enter");
    assert!(app.menu().is_none());
    assert_eq!(
        app.body(),
        "a <mark style=\"background: #ADCCFFA6;\">good</mark> idea"
    );
    app.keys("cmd-z");
    assert_eq!(app.body(), "a good idea");
}

#[gpui_kit::test]
fn the_pointer_picks_and_a_click_chooses(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.type_text("a good idea");
    app.select(2, 6);
    app.right_click(3);
    // Copy is the second row.
    let mut visual = VisualTestContext::from_window(app.window, app.cx);
    let copy = visual.debug_bounds("context-row-1").expect("drawn");
    let at = point(copy.left() + px(8.), copy.top() + copy.size.height / 2.);
    visual.simulate_mouse_move(at, None, Modifiers::none());
    app.wait(16);
    assert_eq!(app.menu().unwrap().1, Some((1, 0)), "the pointer picks Copy");
    app.press(MouseButton::Left, at);
    assert!(app.menu().is_none());
    let copied = app.cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some("good"));
    assert_eq!(app.selection(), 2..6, "the page is as it was");
}

#[gpui_kit::test]
fn a_click_or_scroll_elsewhere_only_closes_it(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.type_text("a good idea\nsecond line");
    app.right_click(3);
    let caret = app.selection();
    // A click on the page closes the menu, and doesn't move the caret.
    let elsewhere = app.at(15);
    app.press(MouseButton::Left, elsewhere);
    assert!(app.menu().is_none());
    assert_eq!(app.selection(), caret);

    app.right_click(3);
    let mut visual = VisualTestContext::from_window(app.window, app.cx);
    visual.simulate_event(ScrollWheelEvent {
        position: elsewhere,
        delta: ScrollDelta::Pixels(point(px(0.), px(-40.))),
        modifiers: Modifiers::none(),
        touch_phase: Default::default(),
    });
    app.wait(16);
    assert!(app.menu().is_none(), "scrolling closes it");

    // A ⌘ shortcut closes it and runs.
    app.right_click(3);
    app.keys("cmd-a");
    assert!(app.menu().is_none());
    assert_eq!(app.selection(), 0..app.body().len());
}
