//! The sync format (`pile_core::format`, `docs/research/sync-release.md` §5.8), rule by rule:
//! every manifest says the format it's in and the newest its device reads, and every segment
//! starts by saying its own; a device writes a newer format only once every device it has seen
//! reads it; a device meeting a format it can't read stops taking that device's writing and says
//! so; one finding a newer format in its own history keeps it, unsent, instead of taking it for
//! damage. An older or newer build is played by `Sync::with_formats`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Device, MAC, PHONE, files, now};
use pile_core::format;
use pile_sync::{FolderStore, Formats, Keys, Report, Store, Sync};

const NEWER: Formats = Formats {
    reads: Formats::BUILD.reads + 1,
    writes: Formats::BUILD.writes + 1,
};

/// A folder bucket counting reads of the manifests under one prefix.
struct Counting {
    inner: FolderStore,
    watched: String,
    manifest_gets: AtomicUsize,
}

impl Store for Counting {
    fn put_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        if name.starts_with(&self.watched) {
            self.manifest_gets.fetch_add(1, Ordering::SeqCst);
        }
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

fn sync(device: &Device, formats: Formats, store: &dyn Store, keys: &Keys) -> Report {
    Sync::new(&device.pile, store, keys, device.name)
        .with_formats(formats)
        .run(&now())
        .unwrap()
}

/// `writer`'s newest manifest, opened.
fn newest(store: &dyn Store, keys: &Keys, writer: &str) -> serde_json::Value {
    let prefix = format!("m/{}/", keys.name(&format!("w/{writer}")));
    let name = store.list(&prefix).unwrap().pop().expect("a manifest");
    let sealed = store.get(&name).unwrap().unwrap();
    serde_json::from_slice(&keys.open(&name, &sealed).unwrap()).unwrap()
}

/// `writer`'s segments of its pages, as `device` has them.
fn segments(device: &Device, writer: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = files(&device.pile.private().join("log"))
        .into_iter()
        .filter(|p| {
            p.extension().is_some_and(|e| e == "log")
                && p.parent()
                    .and_then(|d| d.file_name())
                    .is_some_and(|d| d == writer)
        })
        .collect();
    found.sort();
    found
}

/// The segment of `device`'s history of the page at `rel` under `writer`: the one recording a
/// save of that path.
fn segment_of(device: &Device, writer: &str, rel: &str) -> PathBuf {
    let saved = format!(
        "\"path\":{}",
        serde_json::to_string(device.path(rel).to_str().unwrap()).unwrap()
    );
    segments(device, writer)
        .into_iter()
        .find(|p| fs::read_to_string(p).unwrap().contains(&saved))
        .unwrap()
}

fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0x82F6_3B78
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Rewrites a segment's first line to say format `f`, as a pile writing it would have.
fn say_format(path: &Path, f: u32) {
    let bytes = fs::read(path).unwrap();
    let end = bytes.iter().position(|&b| b == b'\n').unwrap();
    let mut first: serde_json::Value = serde_json::from_slice(&bytes[9..end]).unwrap();
    first["f"] = f.into();
    let json = serde_json::to_vec(&first).unwrap();
    let mut out = format!("{:08x} ", crc32c(&json)).into_bytes();
    out.extend(json);
    out.extend(&bytes[end..]);
    fs::write(path, out).unwrap();
}

#[test]
fn every_manifest_says_its_format_and_every_segment_starts_with_its_own() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[31; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    sync(&mac, Formats::BUILD, &store, &keys);
    let manifest = newest(&store, &keys, MAC);
    assert_eq!(manifest["f"], format::WRITES);
    assert_eq!(manifest["reads"], format::READS);
    // What travels starts by saying its format, on the phone as on the Mac.
    sync(&phone, Formats::BUILD, &store, &keys);
    for device in [&mac, &phone] {
        let theirs = segments(device, MAC);
        assert!(!theirs.is_empty());
        for path in theirs {
            let first = fs::read(&path).unwrap();
            let line = &first[..first.iter().position(|&b| b == b'\n').unwrap()];
            let json: serde_json::Value = serde_json::from_slice(&line[9..]).unwrap();
            assert_eq!(json["f"], format::WRITES, "{}", path.display());
        }
    }
    assert_eq!(format::writing(&mac.pile.private()), format::FIRST);
}

#[test]
fn a_device_writes_a_newer_format_only_once_every_device_it_has_seen_reads_it() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[32; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    let ipad = Device::new("01JA0000000000000000000003", "iPad");
    mac.write("note.md", |_| "one\n".into());

    // Alone, a newer build writes its newest.
    sync(&mac, NEWER, &store, &keys);
    assert_eq!(newest(&store, &keys, MAC)["f"], NEWER.writes);
    // A newer phone reads it: still the newest.
    sync(&phone, NEWER, &store, &keys);
    mac.write("note.md", |b| format!("{b}two\n"));
    sync(&mac, NEWER, &store, &keys);
    assert_eq!(newest(&store, &keys, MAC)["f"], NEWER.writes);
    // An iPad on this build appears: from the Mac's next manifest on, what the iPad reads.
    sync(&ipad, Formats::BUILD, &store, &keys);
    sync(&mac, NEWER, &store, &keys);
    sync(&mac, NEWER, &store, &keys);
    let manifest = newest(&store, &keys, MAC);
    assert_eq!(manifest["f"], Formats::BUILD.writes);
    assert_eq!(manifest["reads"], NEWER.reads, "it still says what it reads");
    // This pile's history follows: never past what this build of pile-core writes.
    assert_eq!(format::writing(&mac.pile.private()), format::WRITES);
    sync(&ipad, Formats::BUILD, &store, &keys);
    assert_eq!(ipad.read("note.md").as_deref(), Some("one\ntwo\n"));
    // The iPad updated: the newest again.
    sync(&ipad, NEWER, &store, &keys);
    sync(&mac, NEWER, &store, &keys);
    sync(&mac, NEWER, &store, &keys);
    assert_eq!(newest(&store, &keys, MAC)["f"], NEWER.writes);
}

#[test]
fn a_device_meeting_a_format_it_cant_read_stops_taking_that_writing_and_says_so() {
    let bucket = tempfile::tempdir().unwrap();
    let keys = Keys::new(&[33; 32]);
    let store = Counting {
        inner: FolderStore::new(bucket.path()),
        watched: format!("m/{}/", keys.name(&format!("w/{MAC}"))),
        manifest_gets: AtomicUsize::new(0),
    };
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    // A newer Mac that hasn't seen the phone: its manifest is in the newer format.
    sync(&mac, NEWER, &store, &keys);
    let says = |report: &Report| {
        report
            .problems
            .iter()
            .any(|p| p.contains("Mac writes a newer format") && p.contains("update pile"))
    };
    let report = sync(&phone, Formats::BUILD, &store, &keys);
    assert!(says(&report), "{:?}", report.problems);
    assert_eq!(phone.read("note.md"), None, "nothing of it taken");
    assert!(segments(&phone, MAC).is_empty());
    // Said again while it lasts, without reading the Mac's same manifest again.
    let before = store.manifest_gets.load(Ordering::SeqCst);
    let report = sync(&phone, Formats::BUILD, &store, &keys);
    assert!(says(&report), "{:?}", report.problems);
    assert_eq!(store.manifest_gets.load(Ordering::SeqCst), before);

    // Having seen the phone, the Mac comes down to what it reads; the phone takes everything.
    sync(&mac, NEWER, &store, &keys);
    sync(&mac, NEWER, &store, &keys);
    let report = sync(&phone, Formats::BUILD, &store, &keys);
    assert!(!says(&report), "{:?}", report.problems);
    assert_eq!(phone.read("note.md").as_deref(), Some("one\n"));
}

/// A device come down to an older device's format sends what that device can read, a delta's
/// base included: its last full manifest is in the newer format, so the next goes full. (Found by
/// specs/sync.qnt's FormatRule: the phone was told to update and took nothing of the Mac's while
/// the Mac's deltas built on that base.) Pages enough that a change goes as a delta.
#[test]
fn a_device_come_down_to_an_older_format_sends_no_delta_on_a_base_in_the_newer_one() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[34; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    for i in 0..12 {
        mac.write(&format!("page-{i:02}.md"), |_| format!("Page {i}.\n"));
    }
    mac.write("note.md", |_| "one\n".into());
    // Alone, the newer Mac's full manifest is in the newer format; the phone can't read it.
    sync(&mac, NEWER, &store, &keys);
    assert_eq!(newest(&store, &keys, MAC)["f"], NEWER.writes);
    sync(&phone, Formats::BUILD, &store, &keys);
    // The Mac sees the phone and comes down to its format, writing more on the way.
    sync(&mac, NEWER, &store, &keys);
    mac.write("note.md", |b| format!("{b}two\n"));
    sync(&mac, NEWER, &store, &keys);
    mac.write("note.md", |b| format!("{b}three\n"));
    sync(&mac, NEWER, &store, &keys);
    let manifest = newest(&store, &keys, MAC);
    assert_eq!(manifest["f"], Formats::BUILD.writes);
    assert!(
        manifest["base"].is_u64(),
        "a change this small goes as a delta: {manifest}"
    );
    // The phone reads all of it, the base the delta builds on included.
    let report = sync(&phone, Formats::BUILD, &store, &keys);
    assert!(
        !report.problems.iter().any(|p| p.contains("newer format")),
        "{:?}",
        report.problems
    );
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\nthree\n"));
}

/// The Mac's history played as a newer pile's, pile-core included: what it writes there
/// (`pile_core::format::playing`) and what it says of it (`Sync::with_formats`).
fn as_newer<R>(f: impl FnOnce() -> R) -> R {
    format::playing(NEWER.reads, NEWER.writes, f)
}

#[test]
fn history_in_a_newer_format_is_never_said_to_be_older_and_a_device_that_cant_read_it_updates() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[35; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // Alone, the newer Mac agrees its newer format and writes a page in it.
    as_newer(|| sync(&mac, NEWER, &store, &keys));
    as_newer(|| mac.write("later.md", |_| "in the newer format\n".into()));
    let segment = segment_of(&mac, MAC, "later.md");
    assert_eq!(format::of_file(&segment).unwrap(), NEWER.writes);
    as_newer(|| sync(&mac, NEWER, &store, &keys));

    // A phone on this build appears. The Mac has seen it, but its history is in the newer
    // format, and its page's segment goes on in it: it doesn't say less.
    let says = |report: &Report| {
        report
            .problems
            .iter()
            .any(|p| p.contains("Mac writes a newer format") && p.contains("update pile"))
    };
    assert!(says(&sync(&phone, Formats::BUILD, &store, &keys)));
    as_newer(|| sync(&mac, NEWER, &store, &keys));
    as_newer(|| mac.write("later.md", |b| format!("{b}written on after the phone came\n")));
    as_newer(|| sync(&mac, NEWER, &store, &keys));
    as_newer(|| sync(&mac, NEWER, &store, &keys));
    assert_eq!(newest(&store, &keys, MAC)["f"], NEWER.writes);
    assert_eq!(
        as_newer(|| format::writing(&mac.pile.private())),
        NEWER.writes,
        "its log stays in the newer format"
    );
    assert_eq!(format::of_file(&segment).unwrap(), NEWER.writes);
    let report = sync(&phone, Formats::BUILD, &store, &keys);
    assert!(says(&report), "{:?}", report.problems);
    assert_eq!(phone.read("later.md"), None);
    assert!(segments(&phone, MAC).is_empty(), "nothing it can't read");

    // Updated, the phone has all of it, the later writing included.
    format::playing(NEWER.reads, NEWER.writes, || {
        sync(&phone, NEWER, &store, &keys);
        assert_eq!(
            phone.read("later.md").as_deref(),
            Some("in the newer format\nwritten on after the phone came\n")
        );
    });
}

#[test]
fn a_newer_format_in_a_devices_own_history_stays_there_unsent_and_the_rest_goes() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[34; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // A newer pile wrote this on the Mac; then this build came back.
    mac.write("newer.md", |_| "from a newer pile\n".into());
    let newer = segment_of(&mac, MAC, "newer.md");
    say_format(&newer, NEWER.writes);
    let kept = fs::read(&newer).unwrap();
    mac.write("note.md", |_| "one\n".into());
    let report = sync(&mac, Formats::BUILD, &store, &keys);
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("newer version of pile") && p.contains("update pile")),
        "{:?}",
        report.problems
    );
    assert_eq!(fs::read(&newer).unwrap(), kept, "kept as it was");
    sync(&phone, Formats::BUILD, &store, &keys);
    assert_eq!(phone.read("note.md").as_deref(), Some("one\n"));
    assert_eq!(phone.read("newer.md"), None);
    // The newer pile back on the Mac sends it, byte for byte.
    sync(&mac, NEWER, &store, &keys);
    sync(&phone, NEWER, &store, &keys);
    assert!(
        segments(&phone, MAC)
            .iter()
            .any(|p| fs::read(p).unwrap() == kept)
    );
}
