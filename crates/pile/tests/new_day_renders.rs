//! Drawn by the real window with Metal, off screen, in light and dark: the morning after, a stem
//! left open overnight stays, with "Today →" at the title bar's right and today's label in the
//! week strip's accent; and the day page stepped back to the evening before gives way to today's,
//! saying "A new day".
//!
//! `FEEDBACK_RENDERS=1` also writes what was drawn to `target/feedback-renders/new-day/`.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Result,
    SharedString, WindowBounds, px, size,
};
use jiff::civil::date;
use pile::pad::{Pad, Shown};
use pile::style::Appearance;
use pile_core::PileDir;
use pile_core::time::set_now;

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
    pile: PileDir,
    tag: &'static str,
    _dir: tempfile::TempDir,
}

const STEM: &str = "2026-10-27.garden.md";

impl Win {
    /// Tuesday 27 October 2026, late: the day's page, a stem about the garden, Monday's page.
    fn open(appearance: Appearance, tag: &'static str) -> Win {
        set_now(Some("2026-10-27T22:40:00[Europe/Berlin]".parse().unwrap()));
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("Pile");
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let front = "---\nid: 01JA0000000000000000000000\ncreated: 2026-10-26T09:00:00+01:00\n---\n";
        for (name, body) in [
            ("2026-10-26.md", "Raked the leaves under the pear tree.\n"),
            ("2026-10-27.md", "Planted the garlic, two rows.\n"),
            (
                STEM,
                "# Garden\n\nThe tomatoes came up red this week, and the basil beside them is tall.\n",
            ),
        ] {
            std::fs::write(pile.days().join(name), format!("{front}{body}")).unwrap();
        }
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
                    size: size(px(860.), px(360.)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| Pad::today(pile.clone(), window, cx))
                })
            })
            .unwrap();
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        let mut win = Win {
            cx,
            window,
            pad,
            pile,
            tag,
            _dir: dir,
        };
        win.front();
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

    fn show(&mut self, shown: Shown) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx));
            })
            .unwrap();
        self.draw(60);
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn front(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Another window in front, as when Sahil switches to another app, then the Mac asleep until
    /// Wednesday morning (the wall clock moves on, the timers don't), then pile forward again.
    fn overnight(&mut self) {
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
        set_now(Some("2026-10-28T07:50:00[Europe/Berlin]".parse().unwrap()));
        self.front();
        self.draw(600);
    }

    fn render(&mut self, name: &str) {
        if std::env::var_os("FEEDBACK_RENDERS").is_none() {
            return;
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/feedback-renders/new-day");
        std::fs::create_dir_all(&out).unwrap();
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        shot.save(out.join(format!("{}-{name}.png", self.tag))).unwrap();
    }
}

#[test]
fn the_morning_after_a_stem_stays_with_today_a_click_away() {
    for (appearance, tag) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut win = Win::open(appearance, tag);
        let stem = win.pile.days().join(STEM);
        win.show(Shown::File(stem.clone()));
        win.render("1-stem-evening");
        win.overnight();
        assert_eq!(win.shown(), Some(Shown::File(stem)));
        win.render("2-stem-morning");
    }
    set_now(None);
}

#[test]
fn the_morning_after_a_day_stepped_back_to_gives_way_to_today() {
    for (appearance, tag) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        let mut win = Win::open(appearance, tag);
        win.show(Shown::Day(date(2026, 10, 26)));
        win.render("3-monday-evening");
        win.overnight();
        assert_eq!(win.shown(), Some(Shown::Day(date(2026, 10, 28))));
        win.render("4-day-morning");
    }
    set_now(None);
}
