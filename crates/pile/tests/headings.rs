//! How a heading and a link in it look (look.md §17): the heading in the text's colour, the link
//! in the accent and underlined, light and dark. Drawn by the real window with Metal, off screen,
//! and read back as pixels: what's checked is what a person sees.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Hsla,
    Pixels, Result, SharedString, WindowBounds, px, size,
};
use pile::pad::{Pad, Shown};
use pile::style::{Appearance, Style};
use pile_core::PileDir;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The page: a line, then a heading with a link in it.
const TEXT: &str = "Intro line.\n\n# Feedback on [pile](https://pile.quest)\n\nBody text.\n";
/// "Feedback", in the heading.
const WORD: std::ops::Range<usize> = 15..23;
/// "pile", the link's text.
const LINK: std::ops::Range<usize> = 28..32;

struct Page {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    _dir: tempfile::TempDir,
}

impl Page {
    fn open(appearance: Appearance) -> Page {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let pile = PileDir::new(root.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let path = pile.root().join("Feedback.md");
        std::fs::write(&path, TEXT).unwrap();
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
                    size: size(px(900.), px(400.)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| {
                        let root = path.parent().unwrap().to_path_buf();
                        Pad::new(
                            pile.clone(),
                            root,
                            Some(Shown::File(path.clone())),
                            window,
                            cx,
                        )
                    })
                })
            })
            .unwrap();
        // In front, as the window you type in is.
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        let mut page = Page {
            cx,
            window,
            pad,
            _dir: dir,
        };
        page.draw();
        page
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    fn style(&mut self) -> Style {
        self.cx.update(|cx| Style::get(cx).clone())
    }

    /// The box the page draws bytes `range` of a line in: from the caret's place before the
    /// first to its place before the last's end, the line's text height.
    fn bounds(&mut self, range: std::ops::Range<usize>) -> Bounds<Pixels> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            let start = pad.bounds_at(range.start, cx).expect("laid out");
            let end = pad.bounds_at(range.end, cx).expect("laid out");
            Bounds::from_corners(start.origin, gpui_kit::point(end.left(), start.bottom()))
        })
    }

    /// The colour drawn in `at` that stands out most from the page: its letters' ink.
    fn ink_in(&mut self, at: Bounds<Pixels>) -> [u8; 3] {
        let paper = rgb8(self.style().palette.paper);
        let image = self.cx.capture_screenshot(self.window).unwrap();
        let scale = image.width() as f32 / 900.;
        let (x0, y0) = (
            (f32::from(at.left()) * scale) as u32,
            (f32::from(at.top()) * scale) as u32,
        );
        let (x1, y1) = (
            (f32::from(at.right()) * scale) as u32,
            (f32::from(at.bottom()) * scale) as u32,
        );
        let mut best = (0, paper);
        for y in y0..y1.min(image.height()) {
            for x in x0..x1.min(image.width()) {
                let p = image.get_pixel(x, y).0;
                let c = [p[0], p[1], p[2]];
                let d = distance(c, paper);
                if d > best.0 {
                    best = (d, c);
                }
            }
        }
        best.1
    }

    /// The underlines drawn in the last frame: their left and right edges and colour.
    fn underlines(&mut self) -> Vec<(f32, f32, Hsla)> {
        self.cx
            .update_window(self.window, |_, window, _| {
                let scale = window.scale_factor();
                window
                    .painted_underlines()
                    .into_iter()
                    .map(|u| {
                        let left = u.bounds.origin.x.as_f32() / scale;
                        (left, left + u.bounds.size.width.as_f32() / scale, u.color)
                    })
                    .collect()
            })
            .unwrap()
    }
}

fn rgb8(colour: Hsla) -> [u8; 3] {
    let c = colour.to_rgb();
    [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8)
}

fn distance(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b))).sum()
}

#[test]
fn a_heading_is_in_ink_and_a_link_in_it_is_blue_and_underlined() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let mut page = Page::open(appearance);
        let p = page.style().palette;
        let (ink, accent) = (rgb8(p.ink), rgb8(p.accent));

        let word = page.bounds(WORD);
        let heading = page.ink_in(word);
        assert!(
            distance(heading, ink) <= 12,
            "{appearance:?}: the heading is drawn in ink {ink:?}, not {heading:?}"
        );
        let linked = page.bounds(LINK);
        let link = page.ink_in(linked);
        assert!(
            distance(link, accent) <= 12,
            "{appearance:?}: the link is drawn in the accent {accent:?}, not {link:?}"
        );

        // Exactly the linked word is underlined, in the link's colour.
        let (word, linked) = (page.bounds(WORD), page.bounds(LINK));
        let under = page.underlines();
        assert!(
            under.iter().any(|(l, r, c)| *c == p.accent
                && (l - f32::from(linked.left())).abs() < 1.
                && (r - f32::from(linked.right())).abs() < 1.),
            "{appearance:?}: \"pile\" is underlined: {under:?} under {linked:?}"
        );
        assert!(
            under
                .iter()
                .all(|(l, r, _)| *r <= f32::from(word.left()) + 1.
                    || *l >= f32::from(word.right()) - 1.),
            "{appearance:?}: the rest of the heading isn't: {under:?}"
        );

        // With the caret in the link its syntax shows, quiet and not underlined.
        page.cx
            .update(|cx| page.pad.update(cx, |pad, cx| pad.set_selection(30..30, cx)));
        page.draw();
        let (open, linked) = (page.bounds(27..28), page.bounds(LINK));
        let under = page.underlines();
        assert_eq!(
            under.len(),
            1,
            "{appearance:?}: one underline, the link's text: {under:?}"
        );
        let (l, r, c) = under[0];
        assert_eq!(c, p.accent);
        assert!(
            (l - f32::from(linked.left())).abs() < 1. && (r - f32::from(linked.right())).abs() < 1.
        );
        assert!(
            l >= f32::from(open.right()) - 1.,
            "{appearance:?}: not under the `[`"
        );
    }
}
