//! The icons draw: the title bar's sidebar, back, forward and Share, the iPhone's two, Share's
//! shared dot, and the sidebar button in ink while the sidebar shows. Drawn by the real window
//! with Metal, off screen, with no asset source (the icons are compiled in, `pile::icon`), in
//! light and dark.
//!
//! `ICON_RENDERS=1` also writes what was drawn to `target/icon-renders/`.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Result,
    SharedString, WindowBounds, px, size,
};
use image::RgbaImage;
use pile::pad::{Pad, Shown};
use pile::style::{Appearance, Style};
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

/// The Mac's window, and an iPhone 17's below the status bar.
const MAC: (f32, f32) = (900., 420.);
const PHONE: (f32, f32) = (402., 520.);

struct Win {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
    width: f32,
    tag: &'static str,
    _dir: tempfile::TempDir,
}

impl Win {
    fn open(appearance: Appearance, phone: bool) -> Win {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("Pile");
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let today = day_of(&now());
        std::fs::write(
            pile.day_page(today),
            format!("The morning went to [[{today}.work]], the evening to [[{today}.garden]].\n"),
        )
        .unwrap();
        std::fs::write(pile.days().join(format!("{today}.work.md")), "Standup.\n").unwrap();
        std::fs::write(pile.days().join(format!("{today}.garden.md")), "Beans.\n").unwrap();
        std::fs::create_dir_all(root.join("notes")).unwrap();
        std::fs::write(
            root.join("notes/Bio-Hackathon.md"),
            "# Bio-Hackathon\n\nTeams of three, one weekend, a public dataset each.\n",
        )
        .unwrap();
        std::fs::write(
            root.join("notes/Reading.md"),
            "Books, and [[Bio-Hackathon]]'s reading list in [[Seed list]].\n",
        )
        .unwrap();
        std::fs::write(root.join("notes/Seed list.md"), "Tomatoes.\n").unwrap();
        // A note linking to ten others.
        let plants = [
            "Tomato", "Basil", "Beans", "Peas", "Chard", "Kale", "Leeks", "Mint", "Sage", "Thyme",
        ];
        for plant in plants {
            std::fs::write(root.join(format!("notes/{plant}.md")), "x\n").unwrap();
        }
        let links: Vec<String> = plants.iter().map(|p| format!("[[{p}]]")).collect();
        std::fs::write(root.join("notes/Plants.md"), format!("{}.\n", links.join(", "))).unwrap();
        std::fs::write(root.join("notes/garden.png"), b"not really a png").unwrap();
        std::fs::write(root.join("notes/receipt.pdf"), b"%PDF").unwrap();
        // Bio-Hackathon is shared (long ago, so it's changed since); Reading isn't.
        let bio = root.join("notes/Bio-Hackathon.md");
        pile::share::share(
            &pile,
            &pile::share::place(&pile, None),
            &pile::share::Request {
                text: std::fs::read_to_string(&bio).unwrap(),
                note: bio,
                also: vec![],
                index: false,
            },
            None,
            0,
        )
        .unwrap();

        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            pile::init(cx);
            if phone {
                pile::touch::enable(cx);
            }
        });
        cx.update(|cx| pile::windows::init(pile.clone(), cx));
        let (width, height) = if phone { PHONE } else { MAC };
        let (window, pad) = cx
            .update(|cx| {
                let mut options = pile::window_options(true, cx);
                options.window_bounds = Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(width), px(height)),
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
            width,
            tag: match (phone, appearance) {
                (false, Appearance::Light) => "mac-light",
                (false, Appearance::Dark) => "mac-dark",
                (true, Appearance::Light) => "phone-light",
                (true, Appearance::Dark) => "phone-dark",
            },
            _dir: dir,
        };
        win.draw();
        win
    }

    fn draw(&mut self) {
        // Lets reads on other threads (the week, the shared flag, the sidebar's folders) come in.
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

    fn show(&mut self, rel: &str) {
        let shown = Shown::File(self.pile.root().join(rel));
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx))
            })
            .unwrap();
        self.draw();
    }

    /// Share's popover for the note shown, until `close_share`.
    fn share(&mut self) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.share_note(window, cx))
            })
            .unwrap();
        self.draw();
    }

    fn close_share(&mut self) {
        let sheet = self
            .cx
            .update(|cx| self.pad.read(cx).share_sheet().cloned());
        if let Some(sheet) = sheet {
            self.cx
                .update(|cx| sheet.update(cx, |sheet, cx| sheet.close(cx)));
        }
        self.draw();
    }

    /// `f` on Share's popover, nothing drawn yet.
    fn on_sheet(&mut self, f: Act) {
        let sheet = self
            .cx
            .update(|cx| self.pad.read(cx).share_sheet().cloned())
            .expect("Share's popover");
        self.cx.update(|cx| sheet.update(cx, f));
    }

    /// One frame, letting nothing else run: the popover while the publisher still has the work.
    fn frame(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }

    fn toggle_sidebar(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.dispatch_action(Box::new(pile::ToggleSidebar), cx)
            })
            .unwrap();
        self.draw();
    }

    /// What's drawn, saved as `name` under `ICON_RENDERS=1`.
    fn shot(&mut self, name: &str) -> RgbaImage {
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        if std::env::var_os("ICON_RENDERS").is_some() {
            let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/icon-renders");
            std::fs::create_dir_all(&out).unwrap();
            shot.save(out.join(format!("{}-{name}.png", self.tag)))
                .unwrap();
        }
        shot
    }

    fn style(&mut self) -> Style {
        self.cx.update(|cx| Style::get(cx).clone())
    }
}

/// A square of the screen, in points.
#[derive(Clone, Copy, Debug)]
struct Square {
    x: f32,
    y: f32,
    side: f32,
}

/// The pixels in `square` unlike its top left corner (the bar behind the glyph), and the darkest
/// and lightest of them by luminance.
fn marks(shot: &RgbaImage, width: f32, square: Square) -> (usize, f32, f32) {
    let scale = shot.width() as f32 / width;
    let at = |x: f32, y: f32| {
        let p = shot
            .get_pixel((x * scale) as u32, (y * scale).max(0.) as u32)
            .0;
        [p[0] as f32, p[1] as f32, p[2] as f32]
    };
    let back = at(square.x + 0.5, square.y.max(0.) + 0.5);
    let (mut count, mut dark, mut light) = (0, f32::MAX, f32::MIN);
    let steps = (square.side * scale) as u32;
    for j in 0..steps {
        for i in 0..steps {
            let x = square.x + i as f32 / scale;
            let y = square.y + j as f32 / scale;
            if y < 0. {
                continue;
            }
            let p = at(x, y);
            let differs: f32 = p.iter().zip(back).map(|(a, b)| (a - b).abs()).sum();
            if differs > 40. {
                count += 1;
                let luma = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                dark = dark.min(luma);
                light = light.max(luma);
            }
        }
    }
    (count, dark, light)
}

fn drawn(shot: &RgbaImage, width: f32, square: Square, what: &str) -> (f32, f32) {
    let (count, dark, light) = marks(shot, width, square);
    assert!(count >= 20, "{what} draws: {count} pixels in {square:?}");
    (dark, light)
}

fn mac(appearance: Appearance) {
    let mut win = Win::open(appearance, false);
    let style = win.style();
    let width = win.width;
    // Where the buttons are (`pad/nav.rs`): 22 pt squares on the 40 pt bar's middle.
    let top = (f32::from(style.space.titlebar) - 22.) / 2.;
    let first = f32::from(style.space.window_buttons.x) + 60. + 10.;
    let sidebar = Square {
        x: first,
        y: top,
        side: 22.,
    };
    let back = Square {
        x: first + 22. + 6.,
        y: top,
        side: 22.,
    };
    let forward = Square {
        x: first + 22. * 2. + 6.,
        y: top,
        side: 22.,
    };
    let share = Square {
        x: width - f32::from(style.space.chrome) - 22.,
        y: top,
        side: 22.,
    };
    // The dot: 5 pt, 2 pt in from Share's top right corner.
    let dot = Square {
        x: share.x + 22. - 7.,
        y: top + 2.,
        side: 5.,
    };

    let day = win.shot("day");
    drawn(&day, width, sidebar, "sidebar");
    drawn(&day, width, back, "back");
    drawn(&day, width, forward, "forward");
    drawn(&day, width, share, "share on a day page");
    day_popover(&mut win);

    win.show("notes/Reading.md");
    let note = win.shot("note");
    let (rest, _) = drawn(&note, width, sidebar, "sidebar");
    drawn(&note, width, share, "share");

    win.show("notes/Bio-Hackathon.md");
    let shared = win.shot("shared-note");
    drawn(&shared, width, share, "share");
    // The dot, with a point of the bar around it (the square's corner, behind it).
    let around = Square {
        x: dot.x - 1.,
        y: dot.y - 1.,
        side: 7.,
    };
    let (count, _, _) = marks(&shared, width, around);
    assert!(count >= 10, "the shared dot: {count} pixels");
    win.show("notes/Reading.md");
    let (count, _, _) = marks(&win.shot("note"), width, around);
    // Only the edge of the arrow's head, at most.
    assert!(
        count < 5,
        "no dot on a note that isn't shared: {count} pixels"
    );

    win.toggle_sidebar();
    let open = win.shot("sidebar-open");
    let (lit, lit_light) = drawn(&open, width, sidebar, "sidebar");
    // In ink while the sidebar shows: darker than at rest in light, lighter in dark.
    match appearance {
        Appearance::Light => assert!(lit < rest, "ink {lit} under muted {rest}"),
        Appearance::Dark => {
            let (_, _, rest_light) = marks(&note, width, sidebar);
            assert!(
                lit_light > rest_light,
                "ink {lit_light} over muted {rest_light}"
            );
        }
    }
    win.toggle_sidebar();
    share_popovers(&mut win);
}

/// Share's popover on today's page: "this whole day", its stem and note offered.
fn day_popover(win: &mut Win) {
    win.share();
    let line = win.cx.update(|cx| {
        win.pad
            .read(cx)
            .share_sheet()
            .map(|s| s.read(cx).line())
    });
    assert_eq!(line, Some(pile::share::DAY_PUBLIC_LINE));
    win.shot("share-day");
    win.close_share();
}

/// Share's popover in every state: not shared (it links to two notes), sharing, just shared (Copied), shared,
/// updating, asking to unshare, unsharing, unshared, changed since shared, and a failure with Try again. (That
/// it's one size throughout is `tests/share.rs`'s.)
fn share_popovers(win: &mut Win) {
    win.show("notes/Reading.md");
    win.share();
    assert!(win.cx.update(|cx| win.pad.read(cx).share_sheet().is_some()));
    win.shot("share");
    let state = |win: &mut Win, name: &str, f: Act, held: bool| {
        win.on_sheet(f);
        if held {
            win.frame();
            win.shot(name);
            // Then let the publisher finish before the next state.
            win.draw();
        } else {
            win.draw();
            win.shot(name);
        }
    };
    state(win, "share-sharing", |s, cx| s.share(cx), true);
    state(win, "share-copied", |_, _| {}, false);
    win.cx.advance_clock(Duration::from_secs(4));
    state(win, "share-shared", |_, _| {}, false);
    state(win, "share-updating", |s, cx| s.share(cx), true);
    state(win, "share-confirm", |s, cx| s.unshare(cx), false);
    state(win, "share-unsharing", |s, cx| s.unshare(cx), true);
    state(win, "share-unshared", |_, _| {}, false);
    win.close_share();

    win.show("notes/Bio-Hackathon.md");
    win.share();
    win.shot("share-changed");
    win.close_share();

    let place = pile::share::Place {
        publisher: Arc::new(Down),
        name: "folder".into(),
        label: "a folder".into(),
    };
    win.cx.update(|cx| pile::share::use_place(place, cx));
    win.show("notes/Seed list.md");
    win.share();
    win.shot("share-nolinks");
    state(win, "share-error", |s, cx| s.share(cx), false);
    win.close_share();

    win.show("notes/Plants.md");
    win.share();
    win.shot("share-ten");
    win.close_share();
}

type Act = fn(&mut pile::share_sheet::ShareSheet, &mut gpui_kit::Context<pile::share_sheet::ShareSheet>);

/// A publisher that's away.
struct Down;

impl pile_share::publish::Publisher for Down {
    fn page_url(&self, id: &pile_share::ShareId) -> String {
        format!("https://pile.example/p/{id}/")
    }
    fn put(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Err(std::io::Error::other("the server is away"))
    }
    fn get(&self, _: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> std::io::Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn delete(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn unshare(&self, _: &pile_share::ShareId) -> std::io::Result<()> {
        Err(std::io::Error::other("the server is away"))
    }
}

fn phone(appearance: Appearance) {
    let mut win = Win::open(appearance, true);
    let style = win.style();
    let width = win.width;
    // 44 pt squares 4 pt in from either end, on the 40 pt bar's middle; 18 pt glyphs.
    let top = (f32::from(style.space.titlebar) - 44.) / 2.;
    let sidebar = Square {
        x: 4.,
        y: top,
        side: 44.,
    };
    let share = Square {
        x: width - 4. - 44.,
        y: top,
        side: 44.,
    };

    let day = win.shot("day");
    drawn(&day, width, sidebar, "sidebar");
    drawn(&day, width, share, "share on a day page");
    day_popover(&mut win);

    win.show("notes/Bio-Hackathon.md");
    let note = win.shot("shared-note");
    drawn(&note, width, sidebar, "sidebar");
    drawn(&note, width, share, "share");
    share_popovers(&mut win);
}

#[test]
fn the_title_bar_icons_draw_in_light() {
    mac(Appearance::Light);
}

#[test]
fn the_title_bar_icons_draw_in_dark() {
    mac(Appearance::Dark);
}

#[test]
fn the_phone_top_bar_icons_draw_in_light() {
    phone(Appearance::Light);
}

#[test]
fn the_phone_top_bar_icons_draw_in_dark() {
    phone(Appearance::Dark);
}

#[test]
fn the_tree_draws() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let mut win = Win::open(appearance, false);
        let stem = format!("days/{}.work.md", day_of(&now()));
        win.show(&stem);
        win.toggle_sidebar();
        win.shot("tree-stems");
        win.show("notes/Reading.md");
        win.shot("tree-notes");
    }
}
