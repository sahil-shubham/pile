//! The note preview and the `[[` list never share the screen: typing a link shows the list, not
//! the preview; the link chosen, the preview shows. Drawn by the real window with Metal, off
//! screen.
//!
//! `PEEK_RENDERS=1` also writes what was drawn to `target/peek-renders/`.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Result,
    SharedString, WindowBounds, px, size,
};
use pile::pad::{Pad, PeekShown};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

struct Win {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    _dir: tempfile::TempDir,
}

impl Win {
    fn open() -> Win {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("Pile");
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let today = day_of(&now()).to_string();
        std::fs::create_dir_all(root.join("days")).unwrap();
        std::fs::write(
            root.join(format!("days/{today}.work.md")),
            "Standup at ten.\n",
        )
        .unwrap();

        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(pile::init);
        cx.update(|cx| pile::windows::init(pile.clone(), cx));
        let (window, pad) = cx
            .update(|cx| {
                let mut options = pile::window_options(true, cx);
                options.window_bounds = Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(900.), px(600.)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| Pad::today(pile.clone(), window, cx))
                })
            })
            .unwrap();
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let focus = pad.clone();
        cx.update_window(window, |_, window, cx| {
            focus.update(cx, |pad, cx| pad.focus_page(window, cx));
        })
        .unwrap();
        let mut win = Win {
            cx,
            window,
            pad,
            _dir: dir,
        };
        win.draw();
        win
    }

    fn draw(&mut self) {
        // Lets the folder's listing and the preview's read, on other threads, come in.
        for _ in 0..10 {
            self.cx.advance_clock(Duration::from_millis(60));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(20));
        }
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Types `text` as the keyboard's input does.
    fn input(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
            let (line, enter) = match line.strip_suffix('\n') {
                Some(line) => (line, true),
                None => (line, false),
            };
            for ch in line.chars() {
                self.cx
                    .update_window(self.window, |_, window, cx| {
                        window.input(&ch.to_string(), cx)
                    })
                    .unwrap();
                self.cx.run_until_parked();
            }
            if enter {
                self.key("enter");
            }
        }
        self.draw();
    }

    fn key(&mut self, key: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.press(key, cx))
            .unwrap();
        self.draw();
    }

    fn caret_to(&mut self, at: usize) {
        let pad = self.pad.clone();
        self.cx
            .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(at..at, cx)));
        self.draw();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn menu_open(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).link_menu().is_some())
    }

    fn peek(&mut self) -> Option<PeekShown> {
        self.cx.update(|cx| self.pad.read(cx).note_peek(cx))
    }

    fn render(&mut self, name: &str) {
        let Ok(stage) = std::env::var("PEEK_RENDERS") else {
            return;
        };
        let out = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/peek-renders/link-menu")
            .join(stage);
        std::fs::create_dir_all(&out).unwrap();
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        shot.save(out.join(name)).unwrap();
    }
}

#[test]
fn the_preview_waits_for_the_link_to_be_finished() {
    let mut win = Win::open();
    let today = day_of(&now()).to_string();

    // Typing the link: the list, no preview over it.
    win.input("Work: [[.wo");
    assert!(win.menu_open(), "the list is open: {:?}", win.body());
    win.render("1-typing.png");
    assert_eq!(win.peek(), None, "no preview while the list is open");

    // Chosen: the list closes, the finished link's note shows under the caret.
    win.key("enter");
    assert!(!win.menu_open());
    assert_eq!(win.body(), format!("Work: [work]({today}.work.md)"));
    win.render("2-chosen.png");
    assert_eq!(
        win.peek().map(|p| p.text),
        Some("Standup at ten.\n".to_owned()),
        "the finished link previews"
    );

    // Esc closes the list: still typing, so no preview.
    win.input("\n[[.wo");
    assert!(win.menu_open());
    win.key("escape");
    assert!(!win.menu_open());
    win.render("3-escaped.png");
    assert_eq!(win.peek(), None, "still typing the link");

    // The caret off the link and back onto it: now it previews (a note not made yet).
    let body = win.body();
    let line = body.rfind('\n').unwrap() + 1;
    win.caret_to(line);
    win.caret_to(line + 3);
    win.render("4-back-on-it.png");
    assert_eq!(
        win.peek().and_then(|p| p.missing),
        Some("No note named .wo yet".to_owned())
    );
}
