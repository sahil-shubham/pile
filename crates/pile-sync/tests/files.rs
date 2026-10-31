//! Files travel (`pile_sync::files`, `docs/PLAN-sync.md` "Files"): pictures and other files
//! between two and three devices, changes, renames, deletes, two devices changing one file, the
//! iPhone fetching what a page shows, an upload or download cut off and resumed, a large file
//! through pile's own server over a slow link, and the space the bucket says it uses.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use common::{Device, MAC, PHONE, files, now};
use pile_sync::files::{self, Keep, PART};
use pile_sync::{FolderStore, Keys, Report, Store, Sync};

const IPAD: &str = "01JA0000000000000000000002";

/// `n` bytes nobody would mistake for others: what a picture is to sync.
fn bytes(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn put(dev: &Device, rel: &str, data: &[u8]) {
    let path = dev.path(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}

/// `put`, saved at `secs` past the epoch (which of two versions is later).
fn put_at(dev: &Device, rel: &str, data: &[u8], secs: u64) {
    put(dev, rel, data);
    let file = fs::File::options().write(true).open(dev.path(rel)).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
}

/// Every file in the pile but pages and pile's own, by path.
fn other_files(dev: &Device) -> BTreeMap<String, Vec<u8>> {
    let root = dev.pile.root();
    files(root)
        .into_iter()
        .map(|f| (f.strip_prefix(root).unwrap().to_string_lossy().into_owned(), f))
        .filter(|(rel, _)| !rel.starts_with('.') && !rel.ends_with(".md"))
        .map(|(rel, f)| (rel, fs::read(f).unwrap()))
        .collect()
}

fn sync_keeping(dev: &Device, store: &dyn Store, keys: &Keys, keep: Keep) -> Report {
    let report = Sync::new(&dev.pile, store, keys, dev.name).keep(keep).run(&now()).unwrap();
    assert!(report.problems.is_empty(), "{}: {:?}", dev.name, report.problems);
    report
}

/// Syncs every device in turn until a whole round sends and brings nothing.
fn settle(devices: &[&Device], store: &dyn Store, keys: &Keys) {
    for round in 0..6 {
        let mut quiet = true;
        for dev in devices {
            let report = dev.sync(store, keys);
            quiet &= report.sent == 0 && report.parts_sent == 0 && report.files.is_empty();
        }
        if quiet && round > 0 {
            return;
        }
    }
    panic!("the devices never went quiet");
}

/// Nothing in the bucket names a file or holds its bytes.
fn nothing_readable(bucket: &Path, names: &[&str], contents: &[&[u8]]) {
    for object in files(bucket) {
        let rel = object.strip_prefix(bucket).unwrap().to_string_lossy().into_owned();
        let held = fs::read(&object).unwrap();
        for name in names {
            assert!(!rel.contains(name), "{rel} names {name}");
            assert!(!held.windows(name.len()).any(|w| w == name.as_bytes()), "{rel} holds {name}");
        }
        for content in contents {
            let sample = &content[1000..1032];
            assert!(!held.windows(32).any(|w| w == sample), "{rel} holds a file's bytes");
        }
    }
}

#[test]
fn a_mac_s_pictures_and_files_reach_the_phone_and_the_bucket_holds_nothing_readable() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[7; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    let cat = bytes(1, 300_000);
    let paper = bytes(2, (PART + PART / 2) as usize);
    mac.write("days/2026-10-18.md", |_| "![](../assets/cat.png)\n".into());
    put_at(&mac, "assets/cat.png", &cat, 1_790_000_000);
    put(&mac, "papers/eg-walker.pdf", &paper);

    let sent = mac.sync(&store, &keys);
    assert_eq!(sent.parts_sent, 3, "one part for the picture, two for the PDF");
    let got = phone.sync(&store, &keys);
    assert_eq!(got.parts_got, 3);
    assert_eq!(other_files(&phone), other_files(&mac));
    assert!(phone.read("days/2026-10-18.md").unwrap().contains("cat.png"));
    let when = fs::metadata(phone.path("assets/cat.png")).unwrap().modified().unwrap();
    assert_eq!(when, SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000), "saved when it was saved");

    nothing_readable(bucket.path(), &["assets/cat.png", "eg-walker.pdf", "papers/"], &[&cat, &paper]);
    // Both quiet afterwards: nothing goes up or comes down again.
    for dev in [&mac, &phone, &mac] {
        let report = dev.sync(&store, &keys);
        assert_eq!((report.parts_sent, report.parts_got, report.files.len()), (0, 0, 0), "{}", dev.name);
    }
}

#[test]
fn the_same_picture_at_two_places_comes_down_once_and_lands_at_both() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[16; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let picture = bytes(70, 90_000);
    put(&mac, "assets/a.png", &picture);
    put(&mac, "trip/a.png", &picture);
    assert_eq!(mac.sync(&store, &keys).parts_sent, 1, "stored once");
    let got = phone.sync(&store, &keys);
    assert_eq!(got.parts_got, 1, "brought once");
    assert_eq!(other_files(&phone), other_files(&mac));
}

#[test]
fn three_devices_change_rename_and_delete_files_and_agree() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[8; 32]);
    let (mac, phone, ipad) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"), Device::new(IPAD, "iPad"));
    put(&mac, "assets/a.png", &bytes(3, 50_000));
    put(&mac, "b.pdf", &bytes(4, 70_000));
    put(&mac, "notes/c.txt", b"a list");
    settle(&[&mac, &phone, &ipad], &store, &keys);
    assert_eq!(other_files(&ipad).len(), 3);

    // The phone moves the PDF: nothing goes up again, and the others move their copy.
    fs::create_dir_all(phone.path("papers")).unwrap();
    fs::rename(phone.path("b.pdf"), phone.path("papers/b.pdf")).unwrap();
    let moved = phone.sync(&store, &keys);
    assert_eq!(moved.parts_sent, 0, "the same bytes are in the bucket already");
    // The iPad changes the picture; the Mac deletes the list.
    let changed = bytes(5, 60_000);
    put(&ipad, "assets/a.png", &changed);
    fs::remove_file(mac.path("notes/c.txt")).unwrap();
    let mac_took = mac.sync(&store, &keys);
    assert_eq!(mac_took.parts_got, 0, "the move is a copy of the bytes the Mac has");
    settle(&[&ipad, &mac, &phone], &store, &keys);

    let expected = BTreeMap::from([
        ("assets/a.png".to_owned(), changed.clone()),
        ("papers/b.pdf".to_owned(), bytes(4, 70_000)),
    ]);
    for dev in [&mac, &phone, &ipad] {
        assert_eq!(other_files(dev), expected, "{}", dev.name);
    }
}

#[test]
fn two_devices_changing_one_file_apart_keep_both_the_later_at_its_place() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[9; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    put_at(&mac, "assets/a.png", &bytes(6, 40_000), 1_790_000_000);
    settle(&[&mac, &phone], &store, &keys);

    // Both change it without seeing the other's: the phone's is saved later.
    let (on_mac, on_phone) = (bytes(7, 41_000), bytes(8, 42_000));
    put_at(&mac, "assets/a.png", &on_mac, 1_790_000_100);
    put_at(&phone, "assets/a.png", &on_phone, 1_790_000_200);
    // Each pushes before it pulls the other's, so both find the conflict and record it.
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    settle(&[&mac, &phone], &store, &keys);

    let expected = BTreeMap::from([
        ("assets/a.png".to_owned(), on_phone.clone()),
        ("assets/a (from Mac).png".to_owned(), on_mac.clone()),
    ]);
    assert_eq!(other_files(&mac), expected);
    assert_eq!(other_files(&phone), expected);
    // A third device joining later gets exactly the same, and nothing more.
    let ipad = Device::new(IPAD, "iPad");
    settle(&[&ipad, &mac, &phone], &store, &keys);
    assert_eq!(other_files(&ipad), expected);

    // The copy beside it is a file like any other: deleting it on one deletes it everywhere.
    fs::remove_file(ipad.path("assets/a (from Mac).png")).unwrap();
    settle(&[&ipad, &mac, &phone], &store, &keys);
    for dev in [&mac, &phone, &ipad] {
        assert_eq!(other_files(dev).keys().collect::<Vec<_>>(), ["assets/a.png"], "{}", dev.name);
    }
}

#[test]
fn a_change_wins_over_a_delete_made_without_seeing_it() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[10; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    put(&mac, "scan.jpg", &bytes(9, 30_000));
    settle(&[&mac, &phone], &store, &keys);
    fs::remove_file(mac.path("scan.jpg")).unwrap();
    let edited = bytes(10, 31_000);
    put(&phone, "scan.jpg", &edited);
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    settle(&[&mac, &phone], &store, &keys);
    assert_eq!(other_files(&mac), BTreeMap::from([("scan.jpg".to_owned(), edited.clone())]));
    assert_eq!(other_files(&phone), other_files(&mac));
}

#[test]
fn a_change_here_since_the_last_look_is_never_written_over() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[11; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    put_at(&mac, "a.png", &bytes(11, 20_000), 1_790_000_000);
    settle(&[&mac, &phone], &store, &keys);
    put_at(&mac, "a.png", &bytes(12, 20_000), 1_790_000_300);
    mac.sync(&store, &keys);
    // The phone changed it too, and only pulls before its next push: its change stays.
    let mine = bytes(13, 20_000);
    put_at(&phone, "a.png", &mine, 1_790_000_100);
    let mut report = Report::default();
    Sync::new(&phone.pile, &store, &keys, "iPhone").pull(&now(), &mut report).unwrap();
    assert_eq!(fs::read(phone.path("a.png")).unwrap(), mine, "not written over");
    settle(&[&phone, &mac], &store, &keys);
    let expected = BTreeMap::from([
        ("a.png".to_owned(), bytes(12, 20_000)),
        ("a (from iPhone).png".to_owned(), mine),
    ]);
    assert_eq!(other_files(&phone), expected);
    assert_eq!(other_files(&mac), expected);
}

#[test]
fn the_phone_fetches_what_a_page_shows_and_letting_go_is_never_a_delete() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[12; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let mb = 1 << 20;
    for (i, name) in ["a", "b", "c"].iter().enumerate() {
        put(&mac, &format!("assets/{name}.png"), &bytes(20 + i as u64, mb));
    }
    mac.sync(&store, &keys);
    let keep = Keep::OnView { cap: 2 * mb as u64 + mb as u64 / 2 };
    let got = sync_keeping(&phone, &store, &keys, keep);
    assert_eq!(got.parts_got, 0, "nothing comes until a page shows it");
    assert!(other_files(&phone).is_empty());
    assert_eq!(files::elsewhere(&phone.pile, &keys, "assets/a.png").map(|e| e.size), Some(mb as u64));
    assert_eq!(files::elsewhere_all(&phone.pile, &keys).len(), 3);

    // Offline: it stays elsewhere, and says why.
    let offline = Failing { inner: &store, puts_left: AtomicUsize::new(0), gets_left: AtomicUsize::new(0), parts: AtomicUsize::new(0) };
    assert!(files::fetch(&phone.pile, &offline, &keys, "assets/a.png", 1 << 30).is_err());
    assert!(files::elsewhere(&phone.pile, &keys, "assets/a.png").is_some());

    // Shown one after another: the third past the cap lets go of the first shown.
    let cap = match keep {
        Keep::OnView { cap } => cap,
        Keep::Everything => unreachable!(),
    };
    for name in ["a", "b", "c"] {
        let path = files::fetch(&phone.pile, &store, &keys, &format!("assets/{name}.png"), cap).unwrap();
        assert_eq!(fs::read(path).unwrap(), fs::read(mac.path(&format!("assets/{name}.png"))).unwrap());
        // Shown a moment apart.
        std::thread::sleep(Duration::from_millis(1100));
    }
    assert!(!phone.path("assets/a.png").exists(), "let go");
    assert!(phone.path("assets/b.png").exists() && phone.path("assets/c.png").exists());
    assert!(files::elsewhere(&phone.pile, &keys, "assets/a.png").is_some(), "known still");

    // What the phone saved itself goes up and stays, past the cap.
    put(&phone, "assets/photo.jpg", &bytes(30, 2 * mb));
    sync_keeping(&phone, &store, &keys, keep);
    files::fetch(&phone.pile, &store, &keys, "assets/a.png", cap).unwrap();
    assert!(phone.path("assets/photo.jpg").exists());
    sync_keeping(&phone, &store, &keys, keep);
    // Letting go deleted nothing anywhere.
    mac.sync(&store, &keys);
    assert_eq!(other_files(&mac).len(), 4, "{:?}", other_files(&mac).keys());
    assert_eq!(fs::read(mac.path("assets/photo.jpg")).unwrap(), bytes(30, 2 * mb));
}

/// A store that stops answering after a number of part writes or reads, and counts the part
/// writes asked for.
struct Failing<'a> {
    inner: &'a dyn Store,
    puts_left: AtomicUsize,
    gets_left: AtomicUsize,
    parts: AtomicUsize,
}

fn take_one(left: &AtomicUsize) -> bool {
    left.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok()
}

impl Store for Failing<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        if bytes.len() as u64 > PART / 2 {
            self.parts.fetch_add(1, Ordering::SeqCst);
            if !take_one(&self.puts_left) {
                return Err(io::Error::other("the network went"));
            }
        }
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        if name.starts_with("o/") && !take_one(&self.gets_left) {
            return Err(io::Error::other("the network went"));
        }
        self.inner.get(name)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.inner.list(prefix)
    }
    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        self.inner.list_tagged(prefix)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

#[test]
fn an_upload_or_a_download_cut_off_resumes_where_it_was() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[13; 32]);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let big = bytes(40, (6 * PART) as usize);
    put(&mac, "video.mov", &big);

    // Three parts land, then the network goes: nothing names them yet.
    let cut = Failing { inner: &store, puts_left: AtomicUsize::new(3), gets_left: AtomicUsize::new(usize::MAX), parts: AtomicUsize::new(0) };
    assert!(Sync::new(&mac.pile, &cut, &keys, "Mac").run(&now()).is_err());
    let parts = || {
        files(bucket.path())
            .iter()
            .filter(|f| f.to_string_lossy().contains("/o/") && fs::metadata(f).unwrap().len() > PART / 2)
            .count()
    };
    assert_eq!(parts(), 3);
    // The next sync sends only what's missing (the other three), then the record.
    let resumed = Failing { inner: &store, puts_left: AtomicUsize::new(usize::MAX), gets_left: AtomicUsize::new(usize::MAX), parts: AtomicUsize::new(0) };
    let report = Sync::new(&mac.pile, &resumed, &keys, "Mac").run(&now()).unwrap();
    assert_eq!(report.parts_sent, 3);
    assert_eq!(resumed.parts.load(Ordering::SeqCst), 3, "no part sent twice");

    // The phone's download is cut after two parts; the next one fetches only the rest.
    let cut = Failing { inner: &store, puts_left: AtomicUsize::new(usize::MAX), gets_left: AtomicUsize::new(2), parts: AtomicUsize::new(0) };
    let first = Sync::new(&phone.pile, &cut, &keys, "iPhone").run(&now()).unwrap();
    assert!(!first.problems.is_empty(), "it says what didn't come");
    assert!(!phone.path("video.mov").exists(), "nothing half there");
    let rest = phone.sync(&store, &keys);
    assert_eq!(rest.parts_got, 4, "the two parts already here are kept");
    assert_eq!(fs::read(phone.path("video.mov")).unwrap(), big);
}

#[test]
fn the_bucket_s_space_counts_files_and_the_same_bytes_once() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[14; 32]);
    let mac = Device::new(MAC, "Mac");
    mac.write("days/2026-10-18.md", |_| "a day\n".into());
    mac.sync(&store, &keys);
    let before = pile_sync::usage(&store).unwrap();
    let picture = bytes(50, 3 << 20);
    put(&mac, "assets/p.png", &picture);
    mac.sync(&store, &keys);
    let after = pile_sync::usage(&store).unwrap();
    let grew = after.bytes - before.bytes;
    assert!(grew >= picture.len() as u64 && grew < picture.len() as u64 + 16_384, "{grew}");
    // The same picture again at another place costs a manifest's few bytes, not its parts.
    put(&mac, "copy/p.png", &picture);
    mac.sync(&store, &keys);
    let again = pile_sync::usage(&store).unwrap();
    assert!(again.bytes - after.bytes < 16_384, "{}", again.bytes - after.bytes);
}

/// A TCP link with `rate` bytes a second, shared by every connection over it and both ways:
/// listening now, carrying to the address `start` gives it.
struct SlowLink {
    listener: std::net::TcpListener,
    addr: std::net::SocketAddr,
}

impl SlowLink {
    fn bind() -> SlowLink {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        SlowLink { listener, addr }
    }

    fn start(self, to: std::net::SocketAddr, rate: usize, carried: std::sync::Arc<AtomicUsize>) {
        let budget = std::sync::Arc::new(Mutex::new(Instant::now()));
        std::thread::spawn(move || {
            for client in self.listener.incoming() {
                let Ok(client) = client else { return };
                let Ok(server) = std::net::TcpStream::connect(to) else { return };
                for (mut from, mut into) in [
                    (client.try_clone().unwrap(), server.try_clone().unwrap()),
                    (server, client),
                ] {
                    let (budget, carried) = (budget.clone(), carried.clone());
                    std::thread::spawn(move || {
                        use std::io::{Read, Write};
                        let mut buf = [0; 16 * 1024];
                        loop {
                            let n = match from.read(&mut buf) {
                                Ok(0) | Err(_) => break,
                                Ok(n) => n,
                            };
                            // Every byte waits its turn on the one link.
                            let at = {
                                let mut next = budget.lock().unwrap();
                                *next = (*next).max(Instant::now()) + Duration::from_secs_f64(n as f64 / rate as f64);
                                *next
                            };
                            std::thread::sleep(at.saturating_duration_since(Instant::now()));
                            carried.fetch_add(n, Ordering::SeqCst);
                            if into.write_all(&buf[..n]).is_err() {
                                break;
                            }
                        }
                        let _ = into.shutdown(std::net::Shutdown::Write);
                    });
                }
            }
        });
    }
}

#[test]
fn a_large_file_crosses_a_slow_link_through_pile_s_own_server() {
    use pile_protocol::device::DeviceKey;
    use pile_sync::server::ServerStore;
    let dir = tempfile::tempdir().unwrap();
    let master = [15u8; 32];
    let keys = Keys::new(&master);
    // pile's server, which devices reach only through a 4 MB/s link.
    let link = SlowLink::bind();
    let options = pile_server_native::Options {
        url: Some(format!("http://{}", link.addr)),
        ..pile_server_native::Options::default()
    };
    let server = pile_server_native::Running::folder(dir.path(), options).unwrap();
    let carried = std::sync::Arc::new(AtomicUsize::new(0));
    let rate = 4_000_000;
    link.start(server.started.addr, rate, carried.clone());
    let setup = server.started.setup.clone().unwrap();
    let mac_store = ServerStore::setup(&setup, DeviceKey::generate().unwrap()).unwrap();
    let phone_store = common::invited(&mac_store, "iPhone", DeviceKey::generate().unwrap(), &master);

    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let big = bytes(60, (5 * PART + 4321) as usize);
    put(&mac, "talks/recording.m4a", &big);
    let before = carried.load(Ordering::SeqCst);
    let started = Instant::now();
    let sent = mac.sync(&mac_store, &keys);
    let up = started.elapsed();
    assert_eq!(sent.parts_sent, 6);
    let floor = big.len() as f64 / rate as f64;
    assert!(up.as_secs_f64() >= floor * 0.9, "the link was slow: {up:?} for {} bytes", big.len());
    assert!(carried.load(Ordering::SeqCst) - before >= big.len(), "it went over the link");
    let started = Instant::now();
    let got = phone.sync(&phone_store, &keys);
    let down = started.elapsed();
    assert_eq!(got.parts_got, 6);
    assert_eq!(fs::read(phone.path("talks/recording.m4a")).unwrap(), big);
    eprintln!("{} bytes over a {rate} B/s link to pile's server: up {up:?}, down {down:?}", big.len());
}

/// A store whose manifest writes land but answer as failed: the answer lost on the way back.
struct LostAnswers<'a> {
    inner: &'a dyn Store,
}

impl Store for LostAnswers<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let wrote = self.inner.put_new(name, bytes)?;
        if name.starts_with("m/") {
            return Err(io::Error::other("the answer was lost"));
        }
        Ok(wrote)
    }
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.inner.get(name)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.inner.list(prefix)
    }
    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        self.inner.list_tagged(prefix)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

/// `writer`'s newest manifest in the folder bucket, opened.
fn newest_manifest(bucket: &Path, keys: &Keys, writer: &str) -> serde_json::Value {
    let prefix = format!("m/{}/", keys.name(&format!("w/{writer}")));
    let mut names = files(&bucket.join(&prefix));
    names.sort();
    let newest = names.pop().unwrap();
    let name = format!("{prefix}{}", newest.file_name().unwrap().to_string_lossy());
    serde_json::from_slice(&keys.open(&name, &fs::read(newest).unwrap()).unwrap()).unwrap()
}

/// Found by `specs/sync_files.qnt` (NoBytesLost): a delete made after a push whose answer was lost
/// carried what the device's copy held before that push, so the version the push published was
/// named by nothing once the delete replaced its record.
#[test]
fn a_delete_after_a_lost_answer_carries_what_was_published() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[17; 32]);
    let mac = Device::new(MAC, "Mac");
    put(&mac, "x.png", &bytes(80, 5_000));
    mac.sync(&store, &keys);
    let second = bytes(81, 6_000);
    put(&mac, "x.png", &second);
    assert!(Sync::new(&mac.pile, &LostAnswers { inner: &store }, &keys, "Mac").push(&now(), &mut Report::default()).is_err());
    fs::remove_file(mac.path("x.png")).unwrap();
    mac.sync(&store, &keys);
    let record = &newest_manifest(bucket.path(), &keys, MAC)["files"]["x.png"];
    assert_eq!(record["gone"], true, "{record}");
    assert_eq!(record["h"], blake3::hash(&second).to_hex().as_str(), "the delete names the version it removed");
}
