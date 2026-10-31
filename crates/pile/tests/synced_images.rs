//! Images on the pile's other devices (`pile_sync::files`, `images::Fetcher`): a page that shows
//! one this device hasn't got says it's being fetched and then shows it; one that can't be
//! fetched now says it's on the other devices; an image a sync brings shows on the open page
//! without reopening it. Drawn by real windows with Metal, off screen; the bucket is a folder.
//!
//! `SYNCED_IMAGES_RENDERS=1` also writes what was drawn to `target/synced-images/`.

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AssetSource, Entity, HeadlessAppContext, Result, SharedString};
use pile::pad::{Pad, Shown};
use pile::style::Appearance;
use pile::sync::{self, InMemory, Secrets};
use pile_core::PileDir;
use pile_editor::figure::Shows;
use pile_sync::connection::Connection;
use pile_sync::files::{Keep, PHONE_CAP};
use pile_sync::{Store, Sync};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const PHONE: &str = "01JA0000000000000000000001";
const GETTING: &str = "Getting this image from your devices…";
const AWAY: &str = "On another device. Shows once online.";

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// A fern-green picture, 600 × 300.
fn fern() -> Vec<u8> {
    let picture = image::RgbaImage::from_fn(600, 300, |x, y| {
        let leaf = ((x as i32 - 300).abs() + (y as i32 - 150).abs() * 2) < 260;
        if leaf { image::Rgba([60, 140, 70, 255]) } else { image::Rgba([225, 238, 220, 255]) }
    });
    let mut bytes = Vec::new();
    picture
        .write_to(&mut io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

/// The phone's pile, which has `assets/fern.png`, synced into `connection`'s bucket.
fn phone_publishes(dir: &Path, connection: &Connection) {
    let phone = PileDir::new(dir.join("Phone"), PHONE);
    phone.ensure().unwrap();
    std::fs::create_dir_all(phone.root().join("assets")).unwrap();
    std::fs::write(phone.root().join("assets/fern.png"), fern()).unwrap();
    let store = connection.store().unwrap();
    Sync::new(&phone, store.as_ref(), &connection.keys().unwrap(), "iPhone")
        .run(&pile_core::time::now())
        .unwrap();
}

/// The bucket as the connection reaches it, but every read waits while `held` and fails while
/// `failing`.
struct Unsteady {
    inner: Box<dyn Store>,
    held: Arc<(Mutex<bool>, Condvar)>,
    failing: Arc<AtomicBool>,
}

impl Store for Unsteady {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let (lock, released) = &*self.held;
        drop(released.wait_while(lock.lock().unwrap(), |held| *held).unwrap());
        if self.failing.load(Ordering::SeqCst) {
            return Err(io::Error::other("offline"));
        }
        self.inner.get(name)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.inner.list(prefix)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

struct Win {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
    connection: Connection,
    held: Arc<(Mutex<bool>, Condvar)>,
    failing: Arc<AtomicBool>,
    tag: String,
    dir: tempfile::TempDir,
}

impl Win {
    /// The Mac (or the phone), connected to a folder bucket, its syncs keeping `keep`, showing
    /// today's page; fetches go through a bucket the test can hold or fail.
    fn open(appearance: Appearance, phone: bool, keep: Keep) -> Win {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("bucket")).unwrap();
        let connection = Connection {
            endpoint: format!("file://{}", root.join("bucket").display()),
            key: "05".repeat(32),
            ..Connection::default()
        };
        let pile = PileDir::new(root.join("Pile"), MAC);
        pile.ensure().unwrap();
        let (width, height) = if phone { (390., 700.) } else { (900., 600.) };
        pile::windows::remember(
            &pile,
            pile.root(),
            pile::windows::WindowState { bounds: Some([0., 0., width, height]), ..Default::default() },
        );
        let secrets = InMemory::default();
        secrets.save(&connection).unwrap();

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
        let held = Arc::new((Mutex::new(false), Condvar::new()));
        let failing = Arc::new(AtomicBool::new(false));
        let main = cx.update(|cx| {
            pile::windows::init(pile.clone(), cx);
            let run = move |pile: &PileDir, c: &Connection, name: &str, open: &sync::Opened| {
                let store = c.store()?;
                Sync::new(pile, store.as_ref(), &c.keys()?, name).on_open(open).keep(keep).run(&pile_core::time::now())
            };
            sync::init_with(Some("Mac".into()), Arc::new(secrets), Arc::new(run), cx);
            let (c, h, f) = (connection.clone(), held.clone(), failing.clone());
            sync::fetch_through(
                Box::new(move || {
                    let store: Box<dyn Store> =
                        Box::new(Unsteady { inner: c.store()?, held: h.clone(), failing: f.clone() });
                    Ok((store, c.keys()?))
                }),
                cx,
            );
            pile::windows::open_main(cx)
        });
        cx.update(|cx| pile::style::set(appearance, cx));
        cx.update(|cx| cx.refresh_windows());
        let tag = format!(
            "{}-{}",
            if phone { "phone" } else { "mac" },
            if appearance == Appearance::Dark { "dark" } else { "light" }
        );
        Win { cx, window: main.window, pad: main.pad, pile, connection, held, failing, tag, dir }
    }

    fn draw(&mut self) {
        for _ in 0..5 {
            self.cx.advance_clock(Duration::from_millis(60));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    fn draw_until(&mut self, what: &str, mut done: impl FnMut(&mut Win) -> bool) {
        let start = Instant::now();
        loop {
            self.draw();
            if done(self) {
                self.draw();
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "waited too long for {what}: {:?}", self.shows());
        }
    }

    /// Comes to the front, which syncs, and waits for the sync to end.
    fn sync(&mut self) {
        self.cx.update_window(self.window, |_, window, _| window.activate_window()).unwrap();
        self.cx.update(sync::sync_now);
        self.draw_until("the sync", |w| {
            let status = w.cx.update(|cx| sync::status(cx));
            !status.running && status.last.is_some()
        });
        let status = self.cx.update(|cx| sync::status(cx));
        assert!(matches!(status.last, Some(Ok(_))), "{status:?}");
    }

    /// Writes a note with the fern in it and shows it.
    fn show_note(&mut self) {
        let note = self.pile.root().join("notes/Seeds.md");
        std::fs::create_dir_all(note.parent().unwrap()).unwrap();
        std::fs::write(&note, "Seeds from the walk.\n\n![a fern](../assets/fern.png)\n\nPlant in spring.\n").unwrap();
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| pad.update(cx, |pad, cx| pad.show(Shown::File(note), window, cx)))
            .unwrap();
        self.draw();
    }

    fn shows(&mut self) -> Vec<Shows> {
        self.cx.update(|cx| self.pad.read(cx).images_shown(cx)).into_iter().map(|(_, s)| s).collect()
    }

    fn shows_until(&mut self, what: &str, want: Shows) {
        self.draw_until(what, |w| w.shows() == [want.clone()]);
    }

    fn hold(&self, held: bool) {
        *self.held.0.lock().unwrap() = held;
        self.held.1.notify_all();
    }

    fn render(&mut self, name: &str) {
        if std::env::var_os("SYNCED_IMAGES_RENDERS").is_none() {
            return;
        }
        let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/synced-images");
        std::fs::create_dir_all(&out).unwrap();
        let shot = self.cx.capture_screenshot(self.window).unwrap();
        shot.save(out.join(format!("{name}-{}.png", self.tag))).unwrap();
    }

    fn fern_here(&self) -> PathBuf {
        self.pile.root().join("assets/fern.png")
    }
}

fn placeholder(text: &str) -> Shows {
    Shows::Placeholder(text.into())
}

#[test]
fn an_image_on_the_other_device_says_its_coming_then_shows() {
    for (appearance, phone) in
        [(Appearance::Light, false), (Appearance::Dark, false), (Appearance::Light, true), (Appearance::Dark, true)]
    {
        let mut win = Win::open(appearance, phone, Keep::OnView { cap: PHONE_CAP });
        phone_publishes(win.dir.path(), &win.connection);
        win.sync();
        assert!(!win.fern_here().exists(), "this device keeps what it shows");

        win.hold(true);
        win.show_note();
        win.shows_until("the fetch to start", placeholder(GETTING));
        win.render("getting");

        win.hold(false);
        win.shows_until("the image", Shows::Image);
        assert_eq!(std::fs::read(win.fern_here()).unwrap(), fern());
        win.render("shown");
    }
}

#[test]
fn an_image_that_cant_be_fetched_says_its_on_the_other_devices_until_a_sync_gets_it() {
    for (appearance, phone) in
        [(Appearance::Light, false), (Appearance::Dark, false), (Appearance::Light, true), (Appearance::Dark, true)]
    {
        let mut win = Win::open(appearance, phone, Keep::OnView { cap: PHONE_CAP });
        phone_publishes(win.dir.path(), &win.connection);
        win.sync();
        win.failing.store(true, Ordering::SeqCst);
        win.show_note();
        win.shows_until("the fetch to fail", placeholder(AWAY));
        win.render("offline");

        // Online again: the next sync tries again.
        win.failing.store(false, Ordering::SeqCst);
        win.sync();
        win.shows_until("the image", Shows::Image);
    }
}

#[test]
fn an_image_a_sync_brings_shows_on_the_open_page_without_reopening_it() {
    let mut win = Win::open(Appearance::Light, false, Keep::Everything);
    win.sync();
    win.show_note();
    win.shows_until("the page", placeholder("Image not found: ../assets/fern.png"));

    phone_publishes(win.dir.path(), &win.connection);
    win.sync();
    assert!(win.fern_here().exists(), "the Mac keeps everything");
    win.shows_until("the image the sync brought", Shows::Image);
}
