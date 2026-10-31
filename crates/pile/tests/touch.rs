//! The phone's gestures, in touch mode, through a real (headless) window the width of a phone: a
//! swipe from the left edge pulls the sidebar out over the page, and a tap beside it, a swipe back
//! or a file chosen in it puts it away; pulling the page down from its top opens the picker, and
//! nothing else does. Pans arrive as GPUI's recognizer makes them on a phone: scroll steps with
//! touch phases, all at the point the finger came down, then the fling's momentum.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Modifiers, Pixels, ScrollDelta,
    ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use pile::pad::Pad;
use pile::quick_open::Mode;
use pile::sidebar::View;
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;

/// An iPhone 17's window, below the status bar.
const WIDTH: f32 = 402.;
const HEIGHT: f32 = 780.;

struct Phone<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

/// Launches pile on `pile` as the iOS app does (touch mode on, or off for the Mac), on today.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir, touch: bool) -> Phone<'a> {
    cx.update(|cx| {
        pile::init(cx);
        if touch {
            pile::touch::enable(cx);
        }
    });
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    cx.simulate_window_resize(main.window, size(px(WIDTH), px(HEIGHT)));
    cx.run_until_parked();
    let mut phone = Phone {
        cx,
        window: main.window,
        pad: main.pad,
    };
    phone.settle();
    phone
}

impl Phone<'_> {
    /// One scroll step of a pan at `at` (where the finger came down), then `ms` pass.
    fn step(&mut self, phase: TouchPhase, at: (f32, f32), by: (f32, f32), ms: u64) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_event(ScrollWheelEvent {
            position: point(px(at.0), px(at.1)),
            delta: ScrollDelta::Pixels(point(px(by.0), px(by.1))),
            modifiers: Modifiers::default(),
            touch_phase: phase,
        });
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
    }

    /// A finger put down at `at`, moved by each of `moves` with `ms` between, and lifted.
    fn pan(&mut self, at: (f32, f32), moves: &[(f32, f32)], ms: u64) {
        self.drag(at, moves, ms);
        self.step(TouchPhase::Ended, at, (0., 0.), 0);
    }

    /// The finger down and moving, not yet lifted.
    fn drag(&mut self, at: (f32, f32), moves: &[(f32, f32)], ms: u64) {
        for (i, by) in moves.iter().enumerate() {
            let phase = if i == 0 {
                TouchPhase::Started
            } else {
                TouchPhase::Moved
            };
            self.step(phase, at, *by, ms);
        }
    }

    /// What a fling does after the finger lifts: momentum steps, then its end.
    fn coast(&mut self, at: (f32, f32), moves: &[(f32, f32)]) {
        for by in moves {
            self.step(TouchPhase::Moved, at, *by, 16);
        }
        self.step(TouchPhase::Ended, at, (0., 0.), 0);
    }

    /// Lets slides finish and draws the window as it is now.
    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(400));
        self.cx
            .update_window(self.window, |_, window, _| window.refresh())
            .unwrap();
        self.cx.run_until_parked();
    }

    fn tap(&mut self, at: (f32, f32)) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_click(point(px(at.0), px(at.1)), Modifiers::none());
        self.settle();
    }

    /// Where the element with this test selector was last drawn.
    fn bounds(&mut self, selector: &'static str) -> Bounds<Pixels> {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} isn't drawn"))
    }

    fn tap_on(&mut self, selector: &'static str) {
        let b = self.bounds(selector);
        self.tap((f32::from(b.center().x), f32::from(b.center().y)));
    }

    fn panel_open(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).sidebar().is_some())
    }

    fn view(&mut self) -> View {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.sidebar().expect("panel open").read(cx).view()
        })
    }

    fn picker(&mut self) -> Option<Mode> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.quick_open_panel().map(|panel| panel.read(cx).mode())
        })
    }

    fn path(&mut self) -> Option<PathBuf> {
        self.cx.update(|cx| self.pad.read(cx).path())
    }

    /// The page's editor box on screen.
    fn page(&mut self) -> Bounds<Pixels> {
        self.cx.update(|cx| self.pad.read(cx).view_bounds(cx))
    }

    /// How far the page is scrolled down.
    fn scrolled(&mut self) -> f32 {
        f32::from(self.cx.update(|cx| self.pad.read(cx).scroll_top(cx)))
    }

    fn page_focused(&mut self) -> bool {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.read(cx).editor_focused(window, cx)
            })
            .unwrap()
    }
}

/// A pile with today's page (`today` in it), a note and an older day page.
fn pile(today: &str) -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(
        dir.path().canonicalize().unwrap(),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    std::fs::write(pile.day_page(day_of(&now())), today).unwrap();
    let note = pile.root().join("notes/idea.md");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    std::fs::write(&note, "An idea.\n").unwrap();
    (dir, pile)
}

fn idea(pile: &PileDir) -> PathBuf {
    pile.root().join("notes/idea.md")
}

#[gpui_kit::test]
fn a_swipe_from_the_left_edge_pulls_the_panel_out_over_the_page(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);
    let page = phone.page();

    // The panel follows the finger.
    phone.drag((6., 400.), &[(30., 0.), (40., 0.)], 16);
    assert!(phone.panel_open(), "out as soon as the finger moves");
    // A row runs to the panel's edge, less its 1-point border.
    let row = phone.bounds("sidebar notes");
    let width = f32::from(pile::touch::panel_width(px(WIDTH)));
    assert_eq!(
        f32::from(row.right()),
        70. - 1.,
        "its edge is under the finger"
    );

    phone.step(TouchPhase::Moved, (6., 400.), (60., 0.), 100);
    phone.step(TouchPhase::Ended, (6., 400.), (0., 0.), 0);
    phone.settle();
    assert!(
        phone.panel_open(),
        "let go past a third of the way, it stays out"
    );
    let row = phone.bounds("sidebar notes");
    assert_eq!(f32::from(row.left()), 0., "all the way out");
    assert!(
        (f32::from(row.right()) - (width - 1.)).abs() < 1.,
        "most of the window wide: {row:?}"
    );
    assert_eq!(phone.page(), page, "over the page, which keeps its width");

    // The tabs take taps.
    phone.tap_on("tab Outline");
    assert_eq!(phone.view(), View::Outline);
    phone.tap_on("tab Files");
    assert_eq!(phone.view(), View::Files);

    // A folder opens in place; a file opens on the page, and the panel goes.
    phone.tap_on("sidebar notes");
    assert!(phone.panel_open());
    phone.tap_on("sidebar idea.md");
    assert_eq!(phone.path(), Some(idea(&pile)));
    assert!(!phone.panel_open(), "choosing a file puts the panel away");
    assert!(phone.page_focused(), "and the page has the keys");
}

#[gpui_kit::test]
fn a_short_swipe_falls_back_unless_it_was_flicked(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);

    // 60 points, slowly: not a third of the way, so it slides back.
    phone.pan((6., 400.), &[(20., 0.), (20., 0.), (20., 0.)], 100);
    phone.settle();
    assert!(!phone.panel_open());

    // The same 60 points, quickly: flicked out.
    phone.pan((6., 400.), &[(20., 0.), (20., 0.), (20., 0.)], 16);
    phone.settle();
    assert!(phone.panel_open());

    // A flick back puts it away, however short.
    phone.pan((200., 400.), &[(-20., 0.), (-20., 0.)], 16);
    phone.settle();
    assert!(!phone.panel_open());
}

#[gpui_kit::test]
fn only_a_swipe_from_the_edge_pulls_the_panel(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);

    phone.pan((200., 400.), &[(60., 0.), (60., 0.), (60., 0.)], 16);
    phone.settle();
    assert!(!phone.panel_open(), "a swipe across the middle of the page");

    phone.pan((6., 400.), &[(0., -60.), (0., -60.)], 16);
    phone.settle();
    assert!(!phone.panel_open(), "a scroll that starts at the edge");
}

#[gpui_kit::test]
fn the_panel_goes_with_a_tap_beside_it_or_a_swipe_back(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);
    let open = |phone: &mut Phone| {
        phone.pan((6., 400.), &[(60., 0.), (60., 0.), (60., 0.)], 100);
        phone.settle();
        assert!(phone.panel_open());
    };

    open(&mut phone);
    phone.tap((WIDTH - 10., 400.));
    assert!(!phone.panel_open(), "a tap on the page beside it");
    assert!(phone.page_focused());
    phone.cx.simulate_input(phone.window, "Typed.");
    assert_eq!(
        phone.cx.update(|cx| phone.pad.read(cx).body(cx)),
        "Morning.\nTyped.",
        "the tap closed the panel without moving the caret"
    );

    open(&mut phone);
    phone.pan((200., 400.), &[(-30., 0.)], 100);
    phone.settle();
    assert!(phone.panel_open(), "a short, slow swipe back leaves it out");
    phone.pan((200., 400.), &[(-60., 0.), (-60., 0.), (-60., 0.)], 100);
    phone.settle();
    assert!(!phone.panel_open(), "swiped back past a third of its width");
}

#[gpui_kit::test]
fn pulling_the_page_down_from_its_top_opens_the_picker(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);

    phone.pan((200., 300.), &[(0., 20.), (0., 20.)], 16);
    phone.settle();
    assert_eq!(phone.picker(), None, "a short pull does nothing");

    phone.drag((200., 300.), &[(0., 30.), (0., 30.), (0., 30.)], 16);
    assert_eq!(phone.picker(), None, "nothing until the finger lifts");
    phone.step(TouchPhase::Ended, (200., 300.), (0., 0.), 0);
    phone.settle();
    assert_eq!(phone.picker(), Some(Mode::Files));

    // One column: moving into the list opens no preview beside it.
    phone.cx.simulate_keystrokes(phone.window, "down");
    phone.settle();
    let panel = phone
        .cx
        .update(|cx| phone.pad.read(cx).quick_open_panel().unwrap().clone());
    assert_eq!(phone.cx.update(|cx| panel.read(cx).previewed()), None);

    // A tap outside closes it.
    phone.tap((200., HEIGHT - 20.));
    assert_eq!(phone.picker(), None);

    // A tap on a file opens it and closes the picker.
    phone.pan((200., 300.), &[(0., 40.), (0., 40.)], 16);
    phone.settle();
    let first = phone.cx.update(|cx| {
        let pad = phone.pad.read(cx);
        pad.quick_open_panel().unwrap().read(cx).matches()[0]
            .0
            .clone()
    });
    phone.tap_on("picker row 0");
    assert_eq!(phone.picker(), None);
    assert_eq!(phone.path(), Some(first));
}

#[gpui_kit::test]
fn a_page_scrolled_down_scrolls_and_its_momentum_opens_nothing(cx: &mut TestAppContext) {
    let long: String = (1..=120).map(|i| format!("Line {i}.\n")).collect();
    let (_dir, pile) = pile(&long);
    let mut phone = launch(cx, &pile, true);
    let bottom = phone.scrolled();
    assert!(bottom > 1000., "today opens at its end, scrolled down");

    // Pulled down while scrolled down: the page scrolls back up under the finger.
    phone.pan((200., 300.), &[(0., 50.), (0., 50.)], 16);
    phone.settle();
    assert_eq!(phone.scrolled(), bottom - 100.);
    assert_eq!(phone.picker(), None);

    // Flung to the top: the momentum carries the page there and on, and opens nothing.
    phone.pan((200., 300.), &[(0., 80.), (0., 80.)], 16);
    phone.coast((200., 300.), &[(0., 2000.), (0., 2000.), (0., 300.)]);
    phone.settle();
    assert_eq!(phone.scrolled(), 0.);
    assert_eq!(phone.picker(), None, "the fling reached the top on its own");

    // From the top, a pull does.
    phone.pan((200., 300.), &[(0., 40.), (0., 40.)], 16);
    phone.settle();
    assert_eq!(phone.picker(), Some(Mode::Files));
}

#[gpui_kit::test]
fn without_touch_mode_a_trackpad_only_scrolls(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, false);

    phone.pan((6., 400.), &[(60., 0.), (60., 0.), (60., 0.)], 16);
    phone.pan((200., 300.), &[(0., 60.), (0., 60.)], 16);
    phone.settle();
    assert!(!phone.panel_open());
    assert_eq!(phone.picker(), None);
}

impl Phone<'_> {
    fn type_in(&mut self, pad: &Entity<Pad>, text: &str) {
        let pad = pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.focus_page(window, cx))
            })
            .unwrap();
        self.cx.simulate_input(self.window, text);
        self.settle();
    }

    /// A long press on byte `offset` of `pad`'s body, held and let go: it selects the word there
    /// and brings up the edit menu.
    fn long_press(&mut self, pad: &Entity<Pad>, offset: usize) {
        let at = self
            .cx
            .update(|cx| pad.read(cx).bounds_at(offset, cx))
            .expect("laid out")
            .center();
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        // The finger is over the page: what the press lands on is what's under it.
        visual.simulate_mouse_move(at, None, Modifiers::none());
        for phase in [TouchPhase::Started, TouchPhase::Ended] {
            visual.simulate_event(gpui_kit::LongPressEvent {
                phase,
                start_position: at,
                position: at,
            });
        }
        self.settle();
    }
}

/// The iPhone reaches the find bar from the edit menu: Find opens it seeded from the word the long
/// press selected (`e7/modes-find.md` §3.8).
#[gpui_kit::test]
fn find_in_the_touch_menu_opens_the_find_bar_on_the_selected_word(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let mut phone = launch(cx, &pile, true);
    let pad = phone.pad.clone();
    phone.type_in(&pad, "Slept badly, slept late");
    phone.long_press(&pad, 2);
    phone.tap_on("touch-find");
    phone.bounds("find-bar");
    let (open, text, label) = phone.cx.update(|cx| {
        let pad = pad.read(cx);
        (pad.find_open(), pad.find_text(cx), pad.find_label(cx))
    });
    assert!(open);
    assert_eq!(text.as_deref(), Some("Slept"));
    assert_eq!(label, "1 of 2", "case-insensitive: both");
}

/// The edit menu's Paste with a screenshot on the clipboard pastes the image, as ⌘V does on a Mac.
#[gpui_kit::test]
fn pasting_a_screenshot_from_the_touch_menu_keeps_it_in_the_pile(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let mut phone = launch(cx, &pile, true);
    let pad = phone.pad.clone();
    phone.type_in(&pad, "Slept badly");
    phone.long_press(&pad, 2);
    phone.bounds("touch-menu");
    let png = {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    };
    phone
        .cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_image(
            &gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, png),
        ));
    phone.tap_on("touch-paste");
    let stored = std::fs::read_dir(pile.root().join("assets")).unwrap().count();
    assert_eq!(stored, 1, "the image is kept in the pile");
    let body = phone.cx.update(|cx| pad.read(cx).body(cx));
    assert!(body.contains("](../assets/"), "and linked: {body:?}");
}

/// A thread's card is a page too: a long press in it brings up the edit menu.
#[gpui_kit::test]
fn the_touch_menu_shows_in_a_threads_card(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let mut phone = launch(cx, &pile, true);
    let pad = phone.pad.clone();
    phone.type_in(&pad, "Market");
    phone.cx.dispatch_action(phone.window, pile::AskAbout);
    phone.settle();
    let card = phone
        .cx
        .update(|cx| pad.read(cx).thread_card().cloned())
        .expect("a card");
    phone.type_in(&card, "what to buy");
    let len = phone.cx.update(|cx| card.read(cx).body(cx).len());
    phone.long_press(&card, len - 2);
    phone.bounds("touch-menu");
}

#[gpui_kit::test]
fn the_top_bars_left_button_opens_the_panel(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);
    let button = phone.bounds("toggle-sidebar");
    assert_eq!(button.size, size(pile::touch::ROW, pile::touch::ROW), "a finger's square");
    assert!(f32::from(button.left()) < 10., "at the left: {button:?}");
    let mut visual = VisualTestContext::from_window(phone.window, phone.cx);
    assert!(visual.debug_bounds("go-back").is_none(), "no back or forward on the phone");
    assert!(visual.debug_bounds("share-button").is_none(), "no Share on a day page");
    phone.tap_on("toggle-sidebar");
    assert!(phone.panel_open());
}

#[gpui_kit::test]
fn the_top_bars_right_button_on_a_note_opens_the_share_sheet(cx: &mut TestAppContext) {
    let (_dir, pile) = pile("Morning.\n");
    let mut phone = launch(cx, &pile, true);
    let note = idea(&pile);
    phone.cx.update(|cx| pile::windows::open(&note, None, cx));
    phone.settle();
    let button = phone.bounds("share-button");
    assert_eq!(button.size, size(pile::touch::ROW, pile::touch::ROW));
    assert!(f32::from(button.right()) > WIDTH - 10., "at the right: {button:?}");
    phone.tap_on("share-button");
    assert!(phone.cx.update(|cx| phone.pad.read(cx).share_sheet().is_some()));
}
