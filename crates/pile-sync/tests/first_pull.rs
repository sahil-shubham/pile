//! A device's first pull, which on a pile of hundreds of pages takes minutes on a phone: the
//! pile is there to write in all along. Today's page, opened and written in while the pull runs,
//! ends up holding both devices' writing, on both.

mod common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use common::{Device, MAC, PHONE, now};
use pile_core::{Doc, Src};
use pile_sync::{FolderStore, Keys, Store, Sync};

/// A bucket whose reads wait, from the first, until the test lets them go: a pull held part way.
struct Held<'a> {
    inner: &'a dyn Store,
    /// (a read has begun, the reads are let go)
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

impl<'a> Held<'a> {
    fn new(inner: &'a dyn Store) -> Self {
        Held { inner, state: Mutex::new((false, false)), changed: Condvar::new() }
    }

    /// Waits until the pull has asked for something.
    fn underway(&self) {
        let mut state = self.state.lock().unwrap();
        while !state.0 {
            state = self.changed.wait(state).unwrap();
        }
    }

    fn let_go(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}

impl Store for Held<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
        self.inner.put_new(name, bytes)
    }

    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.changed.notify_all();
        while !state.1 {
            state = self.changed.wait(state).unwrap();
        }
        drop(state);
        self.inner.get(name)
    }

    fn list(&self, prefix: &str) -> std::io::Result<Vec<String>> {
        self.inner.list(prefix)
    }

    fn list_tagged(&self, prefix: &str) -> std::io::Result<Vec<(String, Option<String>)>> {
        self.inner.list_tagged(prefix)
    }

    fn delete(&self, name: &str) -> std::io::Result<()> {
        self.inner.delete(name)
    }
}

/// The Mac's pile: today's page with its writing, and `pages` more.
fn macs_pile(mac: &Device, pages: usize) {
    for n in 0..pages {
        mac.write(&format!("notes/{n:03}.md"), |_| format!("Note {n}.\n"));
    }
    let (mut today, _) = Doc::open_day(&mac.pile, now().date(), &now()).unwrap();
    today.update("Written on the Mac this morning.\n", Src::Key, &now(), &now()).unwrap();
    today.close(&now()).unwrap();
}

/// Both devices have today's page as one page holding both lines, and every other page.
fn converged(mac: &Device, phone: &Device, pages: usize) {
    let rel = format!("days/{}.md", now().date());
    let page = mac.read(&rel).unwrap();
    assert_eq!(phone.read(&rel).as_deref(), Some(page.as_str()));
    assert!(page.contains("Written on the Mac this morning.\n"), "{page:?}");
    assert!(page.contains("Written on the phone during the pull.\n"), "{page:?}");
    assert_eq!(page.matches("id: ").count(), 1, "one frontmatter: {page:?}");
    for n in 0..pages {
        let rel = format!("notes/{n:03}.md");
        assert_eq!(phone.read(&rel), mac.read(&rel), "{rel}");
    }
}

#[test]
fn writing_today_while_the_first_pull_runs_keeps_both() {
    const PAGES: usize = 30;
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[7; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    macs_pile(&mac, PAGES);
    mac.sync(&store, &keys);

    // The phone joins, and its first pull is held part way; meanwhile today's page is opened
    // and written in, and stays open (its window).
    let held = Held::new(&store);
    let path = phone.pile.day_page(now().date());
    let mut today = std::thread::scope(|s| {
        let pulling = s.spawn(|| Sync::new(&phone.pile, &held, &keys, "iPhone").run(&now()));
        held.underway();
        let (mut today, _) = Doc::open_day(&phone.pile, now().date(), &now()).unwrap();
        today.update("Written on the phone during the pull.\n", Src::Key, &now(), &now()).unwrap();
        held.let_go();
        let report = pulling.join().unwrap().unwrap();
        assert!(report.problems.is_empty(), "{:?}", report.problems);
        // Every other page is made; today's, open, is left to its window.
        assert_eq!(report.made.len(), PAGES, "{report:?}");
        assert_eq!(report.open, std::slice::from_ref(&path));
        today
    });
    // The window takes the Mac's writing in, around the phone's.
    assert!(!today.take_in(&now()).unwrap().is_empty());
    assert!(today.body().contains("Written on the Mac this morning.\n"), "{:?}", today.body());
    assert!(today.body().contains("Written on the phone during the pull.\n"), "{:?}", today.body());
    today.close(&now()).unwrap();

    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    converged(&mac, &phone, PAGES);
}

/// As the app does: today's page is open from the start, empty (a day page has no file before
/// its first keystroke), through the pull; written in only after it.
#[test]
fn todays_page_open_and_empty_through_the_first_pull_takes_the_macs_writing() {
    const PAGES: usize = 30;
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[8; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    macs_pile(&mac, PAGES);
    mac.sync(&store, &keys);

    let path = phone.pile.day_page(now().date());
    let (mut today, _) = Doc::open_day(&phone.pile, now().date(), &now()).unwrap();
    let report = Sync::new(&phone.pile, &store, &keys, "iPhone").run(&now()).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.made.len(), PAGES, "{report:?}");
    // Open here: its window takes what came.
    assert_eq!(report.open, std::slice::from_ref(&path));
    today.take_in(&now()).unwrap();
    assert_eq!(today.body(), "Written on the Mac this morning.\n");
    let body = format!("{}Written on the phone during the pull.\n", today.body());
    today.update(&body, Src::Key, &now(), &now()).unwrap();
    today.close(&now()).unwrap();

    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    converged(&mac, &phone, PAGES);
}

/// On a pile of months of pages, the first pull brings today's page before the old ones, and
/// tells today's window (open, empty, as the app shows it) as soon as it's there: early in the
/// pull, not at its end. The reads go many at once.
#[test]
fn a_first_pull_brings_today_first_and_tells_its_window_at_once() {
    const OLD: usize = 200;
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[9; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let january: jiff::Zoned = "2026-01-05T09:00:00[Asia/Kolkata]".parse().unwrap();
    for n in 0..OLD {
        let (mut doc, _) = Doc::open(mac.path(&format!("notes/{n:03}.md")), &mac.pile, &january).unwrap();
        doc.update(&format!("Note {n}.\n"), Src::Key, &january, &january).unwrap();
        doc.close(&january).unwrap();
    }
    macs_pile(&mac, 0);
    mac.sync(&store, &keys);

    let path = phone.pile.day_page(now().date());
    let (mut today, _) = Doc::open_day(&phone.pile, now().date(), &now()).unwrap();
    let far = Far::new(&store, Duration::from_millis(2));
    let told = Mutex::new(Vec::new());
    let tell = |open: &std::path::Path| told.lock().unwrap().push((open.to_owned(), far.reads.load(Ordering::SeqCst)));
    let report = Sync::new(&phone.pile, &far, &keys, "iPhone").on_open(&tell).run(&now()).unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.made.len(), OLD);
    assert_eq!(report.open, std::slice::from_ref(&path));
    let reads = far.reads.load(Ordering::SeqCst);
    let told = told.into_inner().unwrap();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, path);
    assert!(told[0].1 * 4 < reads, "told after {} of {reads} reads", told[0].1);
    assert!(far.most.load(Ordering::SeqCst) > 8, "at most {} reads at once", far.most.load(Ordering::SeqCst));
    today.take_in(&now()).unwrap();
    assert_eq!(today.body(), "Written on the Mac this morning.\n");
}

/// A bucket farther away: each read takes `latency` longer. Counts the reads, the bytes they
/// brought, and the most in flight at once.
struct Far<'a> {
    inner: &'a dyn Store,
    latency: Duration,
    reads: AtomicUsize,
    bytes: AtomicUsize,
    flying: AtomicUsize,
    most: AtomicUsize,
}

impl<'a> Far<'a> {
    fn new(inner: &'a dyn Store, latency: Duration) -> Self {
        let zero = || AtomicUsize::new(0);
        Far { inner, latency, reads: zero(), bytes: zero(), flying: zero(), most: zero() }
    }
}

impl Store for Far<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
        self.inner.put_new(name, bytes)
    }

    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        let flying = self.flying.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(flying, Ordering::SeqCst);
        std::thread::sleep(self.latency);
        let got = self.inner.get(name);
        self.flying.fetch_sub(1, Ordering::SeqCst);
        self.reads.fetch_add(1, Ordering::Relaxed);
        if let Ok(Some(bytes)) = &got {
            self.bytes.fetch_add(bytes.len(), Ordering::Relaxed);
        }
        got
    }

    fn list(&self, prefix: &str) -> std::io::Result<Vec<String>> {
        self.inner.list(prefix)
    }

    fn list_tagged(&self, prefix: &str) -> std::io::Result<Vec<(String, Option<String>)>> {
        self.inner.list_tagged(prefix)
    }

    fn delete(&self, name: &str) -> std::io::Result<()> {
        self.inner.delete(name)
    }
}

/// `cargo test -p pile-sync --test first_pull -- --ignored --nocapture`: the pile
/// `pile check`'s measurement makes (`PILE_PULL_PAGES`, 2,000 by default: three edits a page,
/// 0.5–6.5 KB), pushed by the Mac through pile's native server over a folder and pulled by a
/// phone joining, each read `PILE_PULL_LATENCY_MS` longer (0 by default; a read through the
/// Worker took 480 ms from this Mac, `worker_pull.rs`). Prints the time, requests and bytes.
#[test]
#[ignore = "a measurement"]
fn a_first_pull_from_the_native_server() {
    let var = |name: &str, default: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default);
    let pages = var("PILE_PULL_PAGES", 2000) as usize;
    let latency = Duration::from_millis(var("PILE_PULL_LATENCY_MS", 0));
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let (_server, mut stores) = common::server_with(dir.path(), &master, 1);
    let mac_store = stores.remove(0);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let template = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/PLAN-sync.md")).unwrap();
    let made = Instant::now();
    for n in 0..pages {
        let end = (n * 37) % 6000 + 500;
        let end = (0..=end).rev().find(|&i| template.is_char_boundary(i)).unwrap();
        let text = format!("page {n}\n{}", &template[..end]);
        for cut in [text.len() / 3, text.len() / 2, text.len()] {
            let cut = (0..=cut).rev().find(|&i| text.is_char_boundary(i)).unwrap();
            mac.write(&format!("days/{n:04}.md"), |_| text[..cut].to_owned());
        }
    }
    eprintln!("made {pages} pages in {:.1} s", made.elapsed().as_secs_f64());
    let pushed = Instant::now();
    let before = mac_store.requests();
    let report = mac.sync(&mac_store, &keys);
    eprintln!(
        "push: {} chunks in {:.1} s, {} requests",
        report.sent,
        pushed.elapsed().as_secs_f64(),
        mac_store.requests() - before
    );
    let phone_store = common::invited(&mac_store, "iPhone", pile_protocol::device::DeviceKey::generate().unwrap(), &master);
    let far = Far::new(&phone_store, latency);
    let before = phone_store.requests();
    let pulled = Instant::now();
    let report = Sync::new(&phone.pile, &far, &keys, "iPhone").run(&now()).unwrap();
    eprintln!(
        "pull at +{} ms a read: {} pages made in {:.1} s; {} requests ({} reads, {} KB, at most {} at once)",
        latency.as_millis(),
        report.made.len(),
        pulled.elapsed().as_secs_f64(),
        phone_store.requests() - before,
        far.reads.load(Ordering::Relaxed),
        far.bytes.load(Ordering::Relaxed) >> 10,
        far.most.load(Ordering::Relaxed),
    );
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    assert_eq!(report.made.len(), pages);
}
