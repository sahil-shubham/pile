//! Drawn by the real window with Metal, off screen, in light and dark: Vim's search highlights
//! (every match yellow, the current one orange, the text legible over both), cleared by Esc in
//! Normal mode; and the caret line's age ("You, just now"), which shows only while the caret does:
//! gone with the window behind another, back with it in front.
//!
//! `FEEDBACK_RENDERS=1` also writes what was drawn to `target/feedback-renders/search-and-age/`.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Result,
    SharedString, WindowBounds, px, size,
};
use pile::pad::Pad;
use pile::style::Appearance;
use pile_core::PileDir;
use pile_editor::Painted;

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
    tag: &'static str,
    _dir: tempfile::TempDir,
}

impl Win {
    fn open(appearance: Appearance, tag: &'static str) -> Win {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("Pile");
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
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
                    size: size(px(720.), px(360.)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| Pad::today(pile.clone(), window, cx))
                })
            })
            .unwrap();
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        cx.update_window(window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let mut win = Win { cx, window, pad, tag, _dir: dir };
        win.front();
        let focus = win.pad.clone();
        win.cx
            .update_window(window, |_, window, cx| {
                focus.update(cx, |pad, cx| pad.focus_page(window, cx));
            })
            .unwrap();
        win.draw(600);
        win
    }

    fn draw(&mut self, ms: u64) {
        for _ in 0..ms.div_ceil(60) {
            self.cx.advance_clock(Duration::from_millis(60));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    fn input(&mut self, text: &str) {
        for ch in text.chars() {
            self.cx
                .update_window(self.window, |_, window, cx| window.input(&ch.to_string(), cx))
                .unwrap();
            self.cx.run_until_parked();
        }
        self.draw(60);
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.cx
                .update_window(self.window, |_, window, cx| window.press(key, cx))
                .unwrap();
            self.cx.run_until_parked();
        }
        self.draw(60);
    }

    fn vim(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_action(Box::new(pile::ToggleVim), cx)
            })
            .unwrap();
        self.draw(60);
        self.keys("escape");
    }

    fn painted(&mut self) -> Painted {
        self.cx.update(|cx| self.pad.read(cx).search_painted(cx))
    }

    fn line_age(&mut self) -> Option<String> {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.read(cx).line_age(window, cx).map(|(_, label)| label.to_string())
            })
            .unwrap()
    }

    fn front(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Another window in front of this one, as when Sahil switches to another app.
    fn behind(&mut self) {
        let (other, _) = self
            .cx
            .update(|cx| {
                let mut options = pile::window_options(true, cx);
                options.show = false;
                gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| gpui_kit::EmptyView))
            })
            .unwrap();
        self.cx
            .update_window(other, |_, window, _| window.activate_window())
            .unwrap();
        self.cx.run_until_parked();
        self.draw(60);
    }

    fn render(&mut self, name: &str) {
        if std::env::var_os("FEEDBACK_RENDERS").is_none() {
            return;
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/feedback-renders/search-and-age");
        std::fs::create_dir_all(&out).unwrap();
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        shot.save(out.join(format!("{}-{name}.png", self.tag))).unwrap();
    }
}

const GARDEN: &str = "The tomatoes came up red this week, and the basil beside the tomatoes is tall.";

#[test]
fn vim_search_highlights_read_and_esc_clears_them() {
    for (appearance, tag) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut win = Win::open(appearance, tag);
        win.input(GARDEN);
        win.vim();
        win.keys("0 / t o m a t enter");
        assert_eq!(win.painted(), Painted::All, "{tag}");
        win.render("1-searched");
        win.keys("escape");
        assert_eq!(win.painted(), Painted::None, "{tag}: Esc clears them");
        win.render("2-escaped");
        win.keys("n");
        assert_eq!(win.painted(), Painted::All, "{tag}: `n` brings them back");
        win.render("3-n");
    }
}

#[test]
fn the_line_age_goes_with_the_caret() {
    for (appearance, tag) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut win = Win::open(appearance, tag);
        win.input("Watered the garden before work.");
        win.draw(1_200);
        assert_eq!(win.line_age().as_deref(), Some("You, just now"), "{tag}");
        win.render("4-age-in-front");
        win.behind();
        assert_eq!(win.line_age(), None, "{tag}: the window behind, no caret, no age");
        win.render("5-age-behind");
        win.front();
        win.draw(60);
        assert_eq!(win.line_age().as_deref(), Some("You, just now"), "{tag}: back in front");
        win.render("6-age-back");
    }
}
