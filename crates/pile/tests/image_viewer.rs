//! Images in pile's window (PLAN-editor E6, decided with Sahil 2026-10-25): View → Image Previews
//! switches between rows in the page and the preview under the caret's line, in every window,
//! remembered, ticked in the menu, the caret's line staying where it is; a click on an image opens
//! the viewer over the window, and Esc closes it and gives the page its focus back.

use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, OwnedMenuItem,
    Pixels, Point, TestAppContext, VisualTestContext, point, px,
};
use pile::pad::Pad;
use pile::settings::{ImagePreviews, Settings};
use pile_core::PileDir;
use pile_editor::ImagePlacement;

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
    // A 400 × 300 image at 72 dpi: a row of 300 points under its line.
    image::RgbaImage::new(400, 300)
        .save(dir.path().join("shot.png"))
        .unwrap();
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

    /// Frames until the image source has answered what layout and paint asked.
    fn settle(&mut self) {
        let window = self.window;
        for _ in 0..10 {
            self.cx
                .update(|cx| window.update(cx, |_, window, _| window.refresh()))
                .unwrap();
            self.wait(16);
        }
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

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.settle();
    }

    /// Whether View → Image Previews → `item` is ticked.
    fn ticked(&mut self, item: &str) -> bool {
        self.cx.update(|cx| {
            cx.get_menus()
                .unwrap()
                .iter()
                .flat_map(|menu| menu.items.iter())
                .filter_map(|i| match i {
                    OwnedMenuItem::Submenu(menu) if menu.name.as_ref() == "Image Previews" => {
                        Some(menu.items.iter())
                    }
                    _ => None,
                })
                .flatten()
                .any(|i| {
                    matches!(i, OwnedMenuItem::Action { name, checked, .. }
                        if name == item && *checked)
                })
        })
    }

    fn placement(&mut self) -> ImagePlacement {
        self.cx
            .update(|cx| self.pad.read(cx).view_config(cx).images)
    }

    fn settings(&self) -> Settings {
        Settings::load(&self.pile)
    }

    fn select(&mut self, range: std::ops::Range<usize>) {
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.set_selection(range, cx)));
        self.settle();
    }

    fn top_of(&mut self, offset: usize) -> Pixels {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.bounds_at(offset, cx).expect("laid out").top() - pad.view_bounds(cx).top()
        })
    }

    fn click(&mut self, p: Point<Pixels>) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: p,
            modifiers: Modifiers::none(),
            click_count: 1,
            first_mouse: false,
        });
        visual.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: p,
            modifiers: Modifiers::none(),
            click_count: 1,
        });
        self.settle();
    }

    fn viewer_open(&mut self) -> bool {
        self.cx
            .update(|cx| self.pad.read(cx).image_viewer().is_some())
    }

    fn page_focused(&mut self) -> bool {
        let (pad, window) = (self.pad.clone(), self.window);
        self.cx
            .update(|cx| {
                window.update(cx, |_, window, cx| pad.read(cx).editor_focused(window, cx))
            })
            .unwrap()
    }
}

#[gpui_kit::test]
fn image_previews_switch_in_every_window_remembered_and_keep_the_caret_line(
    cx: &mut TestAppContext,
) {
    let mut app = launch(cx);
    // A page long enough to scroll, so the caret's line can be kept where it is when the rows
    // above it come and go (at the page's top, lines above close up: there's nothing to scroll).
    let lines: Vec<String> = (0..40).map(|i| format!("Line {i} of the page.")).collect();
    app.input(&format!(
        "{}\n![](shot.png)\n{}\nThe caret's line\nAfter",
        lines[..20].join("\n"),
        lines[20..].join("\n")
    ));
    app.settle();
    assert_eq!(app.placement(), ImagePlacement::InPage);
    assert!(app.ticked("In Page") && !app.ticked("Under the Caret's Line"));
    let body = app.cx.update(|cx| app.pad.read(cx).body(cx));
    let caret = body.find("caret's").unwrap();
    app.select(caret..caret);
    let before = app.top_of(caret);

    app.cx
        .dispatch_action(app.window, pile::ImagesUnderCaretLine);
    app.settle();
    assert_eq!(app.placement(), ImagePlacement::UnderCaretLine);
    assert!(app.ticked("Under the Caret's Line") && !app.ticked("In Page"));
    assert_eq!(
        app.settings().editor.image_previews,
        ImagePreviews::UnderCaretLine
    );
    assert_eq!(
        app.cx.update(|cx| app.pad.read(cx).selection(cx)),
        caret..caret
    );
    assert_eq!(app.top_of(caret), before, "the caret's line stays where it is");

    app.cx.dispatch_action(app.window, pile::ImagesInPage);
    app.settle();
    assert_eq!(app.placement(), ImagePlacement::InPage);
    assert_eq!(app.settings().editor.image_previews, ImagePreviews::InPage);
    assert_eq!(app.top_of(caret), before);
}

#[gpui_kit::test]
fn a_click_on_an_image_opens_the_viewer_and_esc_gives_the_page_back(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.input("Before the shot\n![](shot.png)\nAfter");
    app.settle();
    let body = app.cx.update(|cx| app.pad.read(cx).body(cx));
    // The image's row is under its line: a little below the line's bottom.
    let line = app
        .cx
        .update(|cx| app.pad.read(cx).bounds_at(body.find("![").unwrap(), cx))
        .expect("laid out");
    app.click(point(line.left() + px(30.), line.bottom() + px(40.)));
    assert!(app.viewer_open(), "the viewer opened");
    assert!(!app.page_focused(), "the viewer has the keys");

    // Its keys win over pile's own ⌘= (text size) while it's open.
    let size = app.cx.update(|cx| pile::style::Style::get(cx).type_.body_size);
    app.keys("cmd-=");
    assert_eq!(
        app.cx.update(|cx| pile::style::Style::get(cx).type_.body_size),
        size
    );
    // Private Mode turned on while it's open: a made-up name at once (D25), and back.
    let caption = |app: &mut App| {
        app.cx.update(|cx| {
            let viewer = app.pad.read(cx).image_viewer().cloned().expect("open");
            viewer.read(cx).caption()
        })
    };
    assert!(caption(&mut app).starts_with("shot.png"));
    app.cx.dispatch_action(app.window, pile::TogglePrivate);
    app.settle();
    assert!(!caption(&mut app).contains("shot"), "{}", caption(&mut app));
    app.cx.dispatch_action(app.window, pile::TogglePrivate);
    app.settle();
    assert!(caption(&mut app).starts_with("shot.png"));
    app.keys("escape");
    assert!(!app.viewer_open());
    assert!(app.page_focused(), "Esc gives the page its focus back");
}
