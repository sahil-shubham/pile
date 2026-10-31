//! An image opened as a page (from the sidebar's tree, ⌘P or a link) shows as the image, fitted to
//! the window at its own DPI, with its name and size under it; a file that isn't text and isn't an
//! image keeps the card, and an image pile can't read says so. Drawn by the real window with
//! Metal, off screen, and read back as pixels.
//!
//! `IMAGE_OPEN_RENDERS=1` also writes what was drawn to `target/image-open-renders/`.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, AssetSource, Bounds, Entity, HeadlessAppContext, Keystroke,
    Result, SharedString, WindowBounds, px, size,
};
use pile::pad::Pad;
use pile::sidebar::View;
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

const WIDTH: f32 = 900.;
const HEIGHT: f32 = 600.;
/// The screenshot's colour: 288 × 180 pixels at 144 dpi, 144 × 90 points.
const RED: [u8; 3] = [230, 20, 30];

struct Win {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    root: PathBuf,
    _dir: tempfile::TempDir,
}

impl Win {
    fn open(appearance: Appearance) -> Win {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("Pile");
        let pile = PileDir::new(&root, "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        std::fs::write(
            root.join("typing-and-cmd-f.png"),
            png_at_dpi(&image::RgbaImage::from_pixel(288, 180, rgba(RED)), 144),
        )
        .unwrap();
        // A photo far bigger than the window: shown whole, scaled down.
        let photo = image::RgbaImage::from_fn(3000, 2000, |x, y| {
            image::Rgba([(x / 12 % 256) as u8, (y / 8 % 256) as u8, 160, 255])
        });
        photo.save(root.join("photo.png")).unwrap();
        let mut pdf = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        pdf.extend([0xff, 0xfe, 0x00, 0x81].repeat(64));
        std::fs::write(root.join("manual.pdf"), pdf).unwrap();
        std::fs::write(
            root.join("broken.png"),
            [0x89, b'P', b'N', b'G', 0xff, 0xfe, 0x00],
        )
        .unwrap();

        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(pile::init);
        cx.update(|cx| pile::windows::init(pile.clone(), cx));
        let folder = root.clone();
        let (window, pad) = cx
            .update(|cx| {
                let mut options = pile::window_options(true, cx);
                options.window_bounds = Some(WindowBounds::Windowed(Bounds {
                    origin: Default::default(),
                    size: size(px(WIDTH), px(HEIGHT)),
                }));
                options.show = false;
                gpui_kit::open_window(options, cx, |window, cx| {
                    cx.new(|cx| Pad::new(pile.clone(), folder, None, window, cx))
                })
            })
            .unwrap();
        cx.update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        let mut win = Win {
            cx,
            window,
            pad,
            root,
            _dir: dir,
        };
        win.draw();
        win
    }

    fn draw(&mut self) {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Frames until `done`, the image source answering on its own threads meanwhile.
    fn draw_until(&mut self, what: &str, mut done: impl FnMut(&mut Win) -> bool) {
        let start = Instant::now();
        loop {
            self.draw();
            if done(self) {
                // One more, with everything that answered.
                self.draw();
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "waited too long for {what}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Opens `name` from the sidebar's tree: its row selected, then ↩.
    fn open_from_tree(&mut self, name: &str) {
        let path = self.root.join(name);
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.open_sidebar(View::Files, true, window, cx))
            })
            .unwrap();
        self.draw();
        let sidebar = self
            .cx
            .update(|cx| self.pad.read(cx).sidebar().cloned())
            .expect("the sidebar is open");
        self.cx
            .update(|cx| sidebar.update(cx, |s, cx| s.set_current(Some(path.clone()), "".into(), cx)));
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.focus(&gpui_kit::Focusable::focus_handle(sidebar.read(cx), cx), cx);
                window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            })
            .unwrap();
        self.draw();
        assert_eq!(
            self.cx.update(|cx| self.pad.read(cx).path()),
            Some(path),
            "{name} opened from the tree"
        );
    }

    fn says(&mut self) -> Option<&'static str> {
        self.cx.update(|cx| self.pad.read(cx).card_says(cx))
    }

    /// Settles until the image is drawn, or known unreadable.
    fn settle_image(&mut self) {
        self.draw_until("the image", |w| {
            w.cx.update(|cx| {
                let pad = w.pad.read(cx);
                let Some(viewer) = pad.file_image() else {
                    return true;
                };
                let v = viewer.read(cx);
                v.unreadable().is_some() || v.decoded_at().is_some()
            })
        });
    }

    fn screenshot(&mut self) -> image::RgbaImage {
        self.cx.capture_screenshot(self.window).unwrap()
    }

    fn render(&mut self, name: &str) {
        if std::env::var_os("IMAGE_OPEN_RENDERS").is_none() {
            return;
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/image-open-renders");
        std::fs::create_dir_all(&out).unwrap();
        self.screenshot().save(out.join(name)).unwrap();
    }

    fn scale(&mut self) -> f32 {
        self.cx
            .update_window(self.window, |_, window, _| window.scale_factor())
            .unwrap()
    }
}

fn rgba([r, g, b]: [u8; 3]) -> image::Rgba<u8> {
    image::Rgba([r, g, b, 255])
}

/// `image` as a PNG saying it's `dpi` dots an inch (a `pHYs` chunk after `IHDR`), as a Retina
/// screenshot does.
fn png_at_dpi(image: &image::RgbaImage, dpi: u32) -> Vec<u8> {
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let per_metre = (dpi as f32 / 0.0254).round() as u32;
    let mut chunk = b"pHYs".to_vec();
    chunk.extend(per_metre.to_be_bytes());
    chunk.extend(per_metre.to_be_bytes());
    chunk.push(1);
    let mut bytes = 9u32.to_be_bytes().to_vec();
    bytes.extend(&chunk);
    bytes.extend(crc32(&chunk).to_be_bytes());
    // The signature (8) and IHDR (4 + 4 + 13 + 4).
    let after_ihdr = 8 + 25;
    png.splice(after_ihdr..after_ihdr, bytes);
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The box of pixels close to `colour`, in points: (left, top, width, height).
fn box_of(shot: &image::RgbaImage, colour: [u8; 3], scale: f32) -> Option<(f32, f32, f32, f32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in shot.enumerate_pixels() {
        let d: u32 = (0..3).map(|i| u32::from(p.0[i].abs_diff(colour[i]))).sum();
        if d <= 24 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    (x1 > x0).then(|| {
        (
            x0 as f32 / scale,
            y0 as f32 / scale,
            (x1 - x0) as f32 / scale,
            (y1 - y0) as f32 / scale,
        )
    })
}

#[test]
fn an_image_opened_from_the_tree_shows_at_its_own_dpi_and_other_files_keep_the_card() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let tag = format!("{appearance:?}").to_lowercase();
        let mut win = Win::open(appearance);

        // A Retina screenshot: the image, at 144 × 90 points (one of its pixels to one of a 2×
        // screen's), centred in the page; no card saying it isn't text.
        win.open_from_tree("typing-and-cmd-f.png");
        win.settle_image();
        assert_eq!(win.says(), None, "{tag}: no 'not text' card");
        let zoom = win
            .cx
            .update(|cx| win.pad.read(cx).file_image().unwrap().read(cx).zoom())
            .expect("laid out");
        assert_eq!(zoom.scale, 1.0, "{tag}: fitted, never past 100 %");
        assert!(zoom.is_fit());
        let scale = win.scale();
        let shot = win.screenshot();
        let (left, top, w, h) = box_of(&shot, RED, scale).expect("the image is drawn");
        assert!(
            (w - 144.).abs() <= 1. && (h - 90.).abs() <= 1.,
            "{tag}: drawn at its own DPI, 144 × 90 points, not {w} × {h}"
        );
        assert!(top > 0. && top + h < HEIGHT && left > 0., "{tag}: inside the page");
        win.render(&format!("screenshot-{tag}.png"));

        // ⌘+ zooms it (the viewer's keys, not pile's text size).
        let size = win.cx.update(|cx| Style::get(cx).type_.body_size);
        win.cx
            .update_window(win.window, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse("cmd-=").unwrap(), cx)
            })
            .unwrap();
        win.settle_image();
        let zoomed = win
            .cx
            .update(|cx| win.pad.read(cx).file_image().unwrap().read(cx).zoom())
            .unwrap();
        assert!(zoomed.scale > 1.0, "{tag}: ⌘+ zooms the image");
        assert_eq!(win.cx.update(|cx| Style::get(cx).type_.body_size), size);
        win.render(&format!("screenshot-zoomed-{tag}.png"));

        // A photo bigger than the window is scaled down to fit it.
        win.open_from_tree("photo.png");
        win.settle_image();
        assert_eq!(win.says(), None);
        let zoom = win
            .cx
            .update(|cx| win.pad.read(cx).file_image().unwrap().read(cx).zoom())
            .unwrap();
        assert!(zoom.scale < 1.0 && zoom.is_fit(), "{tag}: {zoom:?}");
        win.render(&format!("photo-{tag}.png"));

        // A PDF keeps the card.
        win.open_from_tree("manual.pdf");
        win.draw();
        assert!(win.cx.update(|cx| win.pad.read(cx).file_image().is_none()));
        assert_eq!(win.says(), Some("not text pile can edit"), "{tag}");
        win.render(&format!("pdf-{tag}.png"));

        // An image that can't be read says so.
        win.open_from_tree("broken.png");
        win.settle_image();
        assert_eq!(win.says(), Some("couldn't read this image"), "{tag}");
        let shot = win.screenshot();
        assert!(box_of(&shot, RED, scale).is_none());
        win.render(&format!("broken-{tag}.png"));
    }
}
