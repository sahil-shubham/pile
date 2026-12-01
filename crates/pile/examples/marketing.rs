//! Screenshots of the real pile window for the README and pile.quest, rendered headlessly with Metal
//! at 2x, from a scratch pile it writes itself: a believable day, its history, a few notes and
//! earlier days. Every picture is the app as it draws; nothing is painted over.
//!
//! cargo run -p pile --example marketing -- /tmp/pile-shots
//!
//! Writes `today.png` and `today-dark.png` (the day, the caret inside bold text), `markers.png`
//! (that line with the caret in the bold, over the same line with the caret elsewhere),
//! `history.png` (Page History open on an earlier moment) and `sidebar.png` (the sidebar's files),
//! with the scratch pile in `pile/` beside them. The clock in the window is fixed at Tuesday
//! 1 December 2026, 18:40, so the pictures are the same whenever they're made.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, AssetSource, Entity, HeadlessAppContext, Result, SharedString,
    WindowBounds, px, size,
};
use image::RgbaImage;
use jiff::civil::{Date, date};
use jiff::tz::TimeZone;
use jiff::Zoned;
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::doc::Doc;
use pile_core::log::Src;
use pile_core::page::Page;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

const DAY: Date = date(2026, 12, 1);
/// The window, in points; the pictures are twice that.
const WIDTH: f32 = 1440.;
const HEIGHT: f32 = 900.;

/// The day as it was written: at each time, `find` in the page replaced with the text after it,
/// or (no `find`) the text added at its end. Edits minutes apart are one moment in its history.
const STEPS: [((i8, i8, i8), &str, &str); 8] = [
    ((7, 52, 0), "", "Slept badly; the walk to the station fixed most of it. Cold enough for the **first proper scarf** of the year.\n"),
    ((9, 31, 0), "", "
## Work

Finished the sync migration with Arjun. The old bucket drains in about three days at this rate, so we flip the flag on Friday. Notes from the call are in [Sync migration](<../notes/Sync migration.md>).
"),
    ((11, 5, 0), "", "
- [ ] Send Meera the invoice for November
- [ ] Book the dentist before the 12th
- [ ] Read the two pages on R2 lifecycle rules before tomorrow
"),
    ((14, 20, 0), "about three days at this rate", "about $3 \\times 24$ hours at this rate"),
    ((14, 20, 40), "", "
The check I kept running before and after:

```sh
pile check --compare before.json after.json
```

| Bucket | Objects | Size |
|---|---|---|
| old | 18,204 | 2.1 GB |
| new | 18,204 | 2.1 GB |
"),
    ((14, 21, 0), "- [ ] Send Meera", "- [x] Send Meera"),
    ((17, 48, 0), "Read the two pages on R2 lifecycle rules before", "Read the ==two pages on R2 lifecycle rules== before"),
    ((17, 48, 30), "", "
## Evening

Made dal with too much tamarind. Started *The Overstory* again, slower this time.
"),
];

/// Notes, and earlier days, as files.
const NOTES: [(&str, &str); 5] = [
    ("notes/Sync migration.md", "# Sync migration\n\nOld bucket read-only from Friday. Compare fingerprints before and after.\n"),
    ("notes/Reading list.md", "# Reading list\n\n- The Overstory\n- A Pattern Language\n"),
    ("notes/Kitchen.md", "# Kitchen\n\nDal: half the tamarind next time.\n"),
    ("notes/Garden ideas.md", "# Garden ideas\n\nCurry leaf in the big pot; mint stays in its own.\n"),
    ("notes/Talk outline.md", "# Talk outline\n\n1. Why plain files\n2. The edit log\n3. What sync costs\n"),
];
const EARLIER: [(Date, &str); 6] = [
    (date(2026, 11, 24), "Long day of reviews. Fixed the flaky test by reading the log properly.\n"),
    (date(2026, 11, 25), "Rain all day. Wrote the migration plan.\n"),
    (date(2026, 11, 26), "Called Ma. She wants the dal recipe written down, so it's in notes now.\n"),
    (date(2026, 11, 27), "Dry run of the migration on a copy. 40 minutes.\n"),
    (date(2026, 11, 29), "Market: curry leaf plant, two pots, too many oranges.\n"),
    (date(2026, 11, 30), "Planned the week. Arjun is back tomorrow.\n"),
];

fn at(hour: i8, minute: i8) -> Zoned {
    DAY.at(hour, minute, 0, 0).to_zoned(TimeZone::system()).unwrap()
}

/// A fresh scratch pile in `root`: the day, written moment by moment so its history has them,
/// then the notes and earlier days as plain files.
fn write_pile(root: &Path) -> PileDir {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    // Paths as the app compares them (`/tmp` is behind a symlink on macOS).
    let pile = PileDir::new(root.canonicalize().unwrap(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let front = Page::day(DAY).text();
    let (mut doc, _) = Doc::open_day(&pile, DAY, &at(7, 50)).unwrap();
    let mut body = String::new();
    for ((hour, minute, second), find, with) in STEPS {
        if find.is_empty() {
            body.push_str(with);
        } else {
            body = body.replacen(find, with, 1);
        }
        let now = DAY.at(hour, minute, second, 0).to_zoned(TimeZone::system()).unwrap();
        doc.replace(&format!("{front}{body}"), Src::Key, &now, &now).unwrap();
        doc.save(&now).unwrap();
    }
    doc.close(&at(18, 0)).unwrap();
    std::fs::write(
        root.join("days/2026-11-30.work.md"),
        "Draft the cut-over checklist. Ask about the Friday window.\n",
    )
    .unwrap();
    for (date, body) in EARLIER {
        let path = root.join(format!("days/{date}.md"));
        std::fs::write(path, format!("{}{body}", Page::day(date).text())).unwrap();
    }
    std::fs::create_dir_all(root.join("notes")).unwrap();
    for (path, text) in NOTES {
        std::fs::write(root.join(path), text).unwrap();
    }
    pile
}

struct Shots {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    out: PathBuf,
}

impl Shots {
    /// Lets the page settle: layout, code colours and formulas (made off the UI thread), fades.
    fn settle(&mut self) {
        for _ in 0..24 {
            self.cx.advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(15));
            self.cx
                .update_window(self.window, |_, window, cx| window.render_frame(cx))
                .unwrap();
        }
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        for key in keys.split_whitespace() {
            let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.dispatch_keystroke(keystroke, cx)
                })
                .unwrap();
            self.settle();
        }
    }

    fn caret(&mut self, at: usize) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| {
                    pad.set_selection(at..at, cx);
                    pad.focus_page(window, cx);
                })
            })
            .unwrap();
        self.settle();
    }

    fn capture(&mut self) -> RgbaImage {
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.capture_screenshot(self.window).unwrap()
    }

    fn save(&mut self, name: &str) -> RgbaImage {
        let image = self.capture();
        let path = self.out.join(name);
        image.save(&path).unwrap();
        println!("{}: {}x{}", path.display(), image.width(), image.height());
        image
    }

    /// The row holding body byte `offset`, across the page's column with some room around it,
    /// cut from `image`.
    fn row(&mut self, image: &RgbaImage, offset: usize) -> RgbaImage {
        let (line, page) = self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            (pad.bounds_at(offset, cx).unwrap(), pad.view_bounds(cx))
        });
        let scale = image.width() as f32 / WIDTH;
        let pad_x = 24.;
        let pad_y = 14.;
        let x = ((f32::from(page.left()) - pad_x) * scale).max(0.) as u32;
        let y = ((f32::from(line.top()) - pad_y) * scale).max(0.) as u32;
        let w = ((f32::from(page.size.width) + pad_x * 2.) * scale) as u32;
        let h = ((f32::from(line.size.height) + pad_y * 2.) * scale) as u32;
        image::imageops::crop_imm(image, x, y, w.min(image.width() - x), h).to_image()
    }
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "/tmp/pile-shots".into()));
    std::fs::create_dir_all(&out).unwrap();
    let pile = write_pile(&out.join("pile"));
    pile_core::time::set_now(Some(at(18, 40)));

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(pile::init);
    cx.update(|cx| pile::windows::init(pile.clone(), cx));
    let (window, pad) = cx
        .update(|cx| {
            let mut options = pile::window_options(true, cx);
            options.window_bounds = Some(WindowBounds::Windowed(gpui_kit::Bounds {
                origin: Default::default(),
                size: size(px(WIDTH), px(HEIGHT)),
            }));
            options.show = false;
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Pad::today(pile.clone(), window, cx))
            })
        })
        .unwrap();
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    let mut shots = Shots { cx, window, pad, out };
    shots.settle();

    let body = shots.cx.update(|cx| shots.pad.read(cx).body(cx));
    let bold = body.find("first proper scarf").unwrap() + "first pro".len();
    let end = body.trim_end().len();

    // The day, the caret inside the bold: its markers show there and nowhere else.
    shots.caret(bold);
    let today = shots.save("today.png");

    // That line with the caret in it, over the same line with the caret elsewhere.
    let with = shots.row(&today, bold);
    shots.caret(end);
    let plain = shots.capture();
    let without = shots.row(&plain, bold);
    let gap = 8;
    let mut markers = RgbaImage::from_pixel(
        with.width().max(without.width()),
        with.height() + gap + without.height(),
        *with.get_pixel(0, 0),
    );
    image::imageops::replace(&mut markers, &with, 0, 0);
    image::imageops::replace(&mut markers, &without, 0, i64::from(with.height() + gap));
    let path = shots.out.join("markers.png");
    markers.save(&path).unwrap();
    println!("{}: {}x{}", path.display(), markers.width(), markers.height());

    // Page History, on the moment before the last, previewed.
    shots.caret(bold);
    shots.keys("cmd-shift-h down down");
    shots.save("history.png");
    shots.keys("escape escape");

    // The sidebar on its files.
    // Its notes folder open too, then the selection back on today's page.
    shots.keys("ctrl-cmd-1 down down down down down down down right up up up up up up up");
    shots.save("sidebar.png");
    shots.keys("cmd-shift-l");

    // The day again, in the dark.
    shots.caret(bold);
    shots
        .cx
        .update(|cx| pile::style::set(pile::style::Appearance::Dark, cx));
    shots.cx.update(|cx| cx.refresh_windows());
    shots.settle();
    shots.save("today-dark.png");
}
