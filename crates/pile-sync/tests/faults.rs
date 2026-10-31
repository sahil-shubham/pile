//! Sync when things go wrong: a bucket that loses answers, fails reads and removals, is damaged or
//! rolled back, or holds manifests nobody honest wrote; two devices syncing as one; a pile
//! restored from an earlier copy; local copies of other devices' history cut short or added to;
//! a page that can't be read on the first sync.

mod common;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{Device, MAC, PHONE, files, now};
use pile_core::{Doc, Src};
use pile_sync::{FolderStore, Keys, Report, Store, Sync, check_store};

type Hook<'a> = Box<dyn FnOnce() + Send + 'a>;

/// A folder bucket that fails on cue.
struct Faulty<'a> {
    inner: FolderStore,
    /// The next write of a name starting with this goes through, but is reported failed.
    lost_answer: Mutex<Option<&'static str>>,
    /// Reads of names starting with this fail.
    failing_get: Mutex<Option<String>>,
    failing_delete: AtomicBool,
    /// Run once, the first time this prefix is listed, after the listing is made and before
    /// it's returned: what it writes isn't in that listing.
    on_list: Mutex<Option<(String, Hook<'a>)>>,
}

impl<'a> Faulty<'a> {
    fn new(root: &Path) -> Self {
        Faulty {
            inner: FolderStore::new(root),
            lost_answer: Mutex::new(None),
            failing_get: Mutex::new(None),
            failing_delete: AtomicBool::new(false),
            on_list: Mutex::new(None),
        }
    }
}

fn cut() -> io::Error {
    io::Error::other("the connection dropped")
}

impl Store for Faulty<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let wrote = self.inner.put_new(name, bytes)?;
        let mut lost = self.lost_answer.lock().unwrap();
        if lost.is_some_and(|prefix| name.starts_with(prefix)) {
            *lost = None;
            return Err(cut());
        }
        Ok(wrote)
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        if self
            .failing_get
            .lock()
            .unwrap()
            .as_deref()
            .is_some_and(|prefix| name.starts_with(prefix))
        {
            return Err(cut());
        }
        self.inner.get(name)
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        Ok(self
            .list_tagged(prefix)?
            .into_iter()
            .map(|(name, _)| name)
            .collect())
    }

    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        let hook = {
            let mut on_list = self.on_list.lock().unwrap();
            match on_list.take() {
                Some((p, hook)) if p == prefix => Some(hook),
                other => {
                    *on_list = other;
                    None
                }
            }
        };
        let names = self.inner.list_tagged(prefix)?;
        if let Some(hook) = hook {
            hook();
        }
        Ok(names)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        if self.failing_delete.load(Ordering::Relaxed) {
            return Err(cut());
        }
        self.inner.delete(name)
    }
}

fn try_sync(device: &Device, store: &dyn Store, keys: &Keys) -> io::Result<Report> {
    Sync::new(&device.pile, store, keys, device.name).run(&now())
}

fn prefix(keys: &Keys, writer: &str) -> String {
    format!("m/{}/", keys.name(&format!("w/{writer}")))
}

/// `writer`'s manifests in the folder bucket, oldest first.
fn manifests(bucket: &Path, keys: &Keys, writer: &str) -> Vec<PathBuf> {
    let mut out = files(&bucket.join(prefix(keys, writer)));
    out.sort();
    out
}

/// The one segment of `writer`'s history this device has (of its one page).
fn segment(device: &Device, writer: &str) -> PathBuf {
    let log = device.pile.private().join("log");
    let found: Vec<PathBuf> = files(&log)
        .into_iter()
        .filter(|p| {
            p.extension().is_some_and(|e| e == "log")
                && p.parent()
                    .and_then(|d| d.file_name())
                    .is_some_and(|d| d == writer)
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.into_iter().next().unwrap()
}

/// What a device remembers between syncs (one connection: one file), its files' index aside.
fn state_file(device: &Device) -> PathBuf {
    let mut found: Vec<PathBuf> = files(&device.pile.private().join("sync"))
        .into_iter()
        .filter(|f| {
            let name = f.file_name().unwrap().to_string_lossy();
            name.ends_with(".json") && !name.ends_with(".files.json")
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    found.pop().unwrap()
}

fn append(path: &Path, bytes: &[u8]) {
    use std::io::Write;
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}

#[test]
fn a_write_that_went_through_but_was_reported_failed_is_taken_as_written_on_the_retry() {
    // A snapshot, a chunk, a manifest.
    for what in ["o/", "c/", "m/"] {
        let bucket = tempfile::tempdir().unwrap();
        let store = Faulty::new(bucket.path());
        let keys = Keys::new(&[11; 32]);
        let mac = Device::new(MAC, "Mac");
        let phone = Device::new(PHONE, "iPhone");
        mac.write("note.md", |_| "first\n".into());
        *store.lost_answer.lock().unwrap() = Some(what);
        assert!(try_sync(&mac, &store, &keys).is_err(), "{what}");
        // Written on before the retry: what's sent then is longer than what's in the bucket.
        mac.write("note.md", |b| format!("{b}second\n"));
        mac.sync(&store, &keys);
        phone.sync(&store, &keys);
        assert_eq!(
            phone.read("note.md").as_deref(),
            Some("first\nsecond\n"),
            "{what}"
        );
        mac.sync(&store, &keys);
        phone.sync(&store, &keys);
        assert_eq!(mac.sync(&store, &keys).sent, 0, "{what}: quiet");
        assert_eq!(mac.read("note.md"), phone.read("note.md"));
    }
}

#[test]
fn a_second_device_syncing_as_the_first_is_stopped_before_it_publishes() {
    let bucket = tempfile::tempdir().unwrap();
    let keys = Keys::new(&[12; 32]);
    // One writer id on two machines (a copied disk): today's page on each is the same document
    // and segment, so their chunks have the same names.
    let mac = Device::new(MAC, "Mac");
    let copy = Device::new(MAC, "Mac copy");
    let phone = Device::new(PHONE, "iPhone");
    let day = "2026-10-19".parse().unwrap();
    for (device, line) in [(&mac, "from the mac\n"), (&copy, "from the copy\n")] {
        let (mut doc, _) = Doc::open_day(&device.pile, day, &now()).unwrap();
        doc.update(line, Src::Key, &now(), &now()).unwrap();
        doc.close(&now()).unwrap();
    }
    let plain = FolderStore::new(bucket.path());
    let store = Faulty::new(bucket.path());
    // The copy lists the bucket just before the Mac publishes, so it starts as if alone.
    *store.on_list.lock().unwrap() = Some((
        prefix(&keys, MAC),
        Box::new(|| {
            mac.sync(&plain, &keys);
        }),
    ));
    let err = try_sync(&copy, &store, &keys).unwrap_err().to_string();
    assert!(err.contains("syncing as this one"), "{err}");
    assert!(
        err.contains("holds other writing"),
        "stopped at the chunk: {err}"
    );
    assert_eq!(
        manifests(bucket.path(), &keys, MAC).len(),
        1,
        "the Mac's only"
    );
    // Next time it sees the Mac's manifest, and its history isn't what that says was sent.
    let err = try_sync(&copy, &plain, &keys).unwrap_err();
    assert!(err.to_string().contains("syncing as this one"), "{err}");
    assert_eq!(manifests(bucket.path(), &keys, MAC).len(), 1);

    phone.sync(&plain, &keys);
    let page = phone.read("days/2026-10-19.md").unwrap();
    assert_eq!(
        Some(page.as_str()),
        mac.read("days/2026-10-19.md").as_deref()
    );
    assert!(page.ends_with("\n\nfrom the mac\n"), "{page:?}");
}

#[test]
fn a_second_device_syncing_as_the_first_on_other_pages_doesnt_take_the_firsts_manifest() {
    let bucket = tempfile::tempdir().unwrap();
    let keys = Keys::new(&[20; 32]);
    // Different pages: no chunk names shared, only the manifest's number.
    let mac = Device::new(MAC, "Mac");
    let copy = Device::new(MAC, "Mac copy");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("mac.md", |_| "from the mac\n".into());
    copy.write("copy.md", |_| "from the copy\n".into());
    let plain = FolderStore::new(bucket.path());
    let store = Faulty::new(bucket.path());
    *store.on_list.lock().unwrap() = Some((
        prefix(&keys, MAC),
        Box::new(|| {
            mac.sync(&plain, &keys);
        }),
    ));
    let err = try_sync(&copy, &store, &keys).unwrap_err();
    assert!(err.to_string().contains("syncing as this one"), "{err}");
    assert_eq!(
        manifests(bucket.path(), &keys, MAC).len(),
        1,
        "the Mac's only"
    );
    // Next time it sees the Mac's manifest, naming a page it hasn't got.
    let err = try_sync(&copy, &plain, &keys).unwrap_err();
    assert!(err.to_string().contains("syncing as this one"), "{err}");
    assert_eq!(manifests(bucket.path(), &keys, MAC).len(), 1);
    phone.sync(&plain, &keys);
    assert_eq!(phone.read("mac.md").as_deref(), Some("from the mac\n"));
    assert_eq!(phone.read("copy.md"), None);
}

#[test]
fn a_damaged_newest_manifest_gives_way_to_the_one_before() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[13; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    mac.sync(&store, &keys);
    mac.write("note.md", |b| format!("{b}two\n"));
    mac.sync(&store, &keys);
    // Half written (a carrier that shows files as they arrive).
    let newest = manifests(bucket.path(), &keys, MAC).pop().unwrap();
    let bytes = fs::read(&newest).unwrap();
    fs::write(&newest, &bytes[..bytes.len() / 2]).unwrap();

    let report = try_sync(&phone, &store, &keys).unwrap();
    assert_eq!(phone.read("note.md").as_deref(), Some("one\n"));
    assert_eq!(report.problems.len(), 1, "{:?}", report.problems);
    assert!(
        report.problems[0].contains("skipped"),
        "{:?}",
        report.problems
    );
}

/// The newest manifest, a delta, written over (manifests aren't locked): the device sends what it
/// said again on its next push, though nothing new was written, and the phone gets it. Once seen
/// intact, an idle push reads none of this device's manifests. (Found by specs/sync.qnt's
/// EveryEditArrives.) Pages enough that a change goes as a delta.
#[test]
fn a_newest_delta_written_over_goes_again_and_an_idle_push_reads_nothing_of_its_own() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Faulty::new(bucket.path());
    let keys = Keys::new(&[14; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    for i in 0..12 {
        mac.write(&format!("page-{i:02}.md"), |_| format!("Page {i}.\n"));
    }
    mac.write("note.md", |_| "one\n".into());
    mac.sync(&store, &keys);
    mac.write("note.md", |b| format!("{b}two\n"));
    mac.sync(&store, &keys);
    let newest = manifests(bucket.path(), &keys, MAC).pop().unwrap();
    fs::write(&newest, b"written over").unwrap();

    mac.sync(&store, &keys);
    try_sync(&phone, &store, &keys).unwrap();
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\n"));
    // Seen intact now: an idle push doesn't read it again.
    mac.sync(&store, &keys);
    *store.failing_get.lock().unwrap() = Some(prefix(&keys, MAC));
    Sync::new(&mac.pile, &store, &keys, mac.name)
        .push(&now(), &mut Report::default())
        .unwrap();
}

#[test]
fn a_bucket_rolled_back_is_reported_and_nothing_taken_in_is_lost() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[14; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    mac.write("note.md", |b| format!("{b}two\n"));
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\n"));
    let newest = manifests(bucket.path(), &keys, MAC).pop().unwrap();
    fs::remove_file(newest).unwrap();

    let report = try_sync(&phone, &store, &keys).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("older than one taken before")),
        "{:?}",
        report.problems
    );
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\n"));

    // The Mac finds the bucket behind it and sends it all again, onto what's still there.
    mac.write("note.md", |b| format!("{b}three\n"));
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\nthree\n"));
    assert_eq!(mac.read("note.md"), phone.read("note.md"));
}

#[test]
fn a_page_that_cant_be_read_on_the_first_sync_goes_on_a_later_one() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[15; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // Pages from before pile kept history: the first sync opens each to give it one.
    fs::write(mac.path("open.md"), "anyone can read this\n").unwrap();
    fs::write(mac.path("locked.md"), "kept to itself\n").unwrap();
    let locked = mac.path("locked.md");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = try_sync(&mac, &store, &keys).unwrap();
    assert!(
        report.problems.iter().any(|p| p.contains("locked.md")),
        "{:?}",
        report.problems
    );
    phone.sync(&store, &keys);
    assert_eq!(
        phone.read("open.md").as_deref(),
        Some("anyone can read this\n")
    );
    assert_eq!(phone.read("locked.md"), None);

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    assert_eq!(phone.read("locked.md").as_deref(), Some("kept to itself\n"));
}

#[test]
fn another_devices_history_cut_short_or_added_to_here_is_put_right() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[16; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    let theirs = segment(&phone, MAC);
    let state = state_file(&phone);
    let mut text = "one\n".to_owned();
    type Damage<'a> = (&'a str, &'a dyn Fn(&Path));
    let damage: [Damage; 4] = [
        ("garbage after it", &|p| append(p, b"not theirs\n")),
        ("cut short", &|p| {
            let len = fs::metadata(p).unwrap().len();
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_len(len - 7)
                .unwrap();
        }),
        ("cut short, then garbage", &|p| {
            let len = fs::metadata(p).unwrap().len();
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_len(len - 30)
                .unwrap();
            append(p, b"junk\n");
        }),
        // Taken in before sync kept track of what it took: checked against the bucket.
        ("garbage, and no record of what came", &|p| {
            append(p, b"not theirs either\n");
            fs::remove_file(&state).unwrap();
        }),
    ];
    for (n, (what, damage)) in damage.iter().enumerate() {
        damage(&theirs);
        phone.sync(&store, &keys);
        assert_eq!(
            phone.read("note.md").as_deref(),
            Some(text.as_str()),
            "{what}"
        );
        let here = fs::read(&theirs).unwrap();
        assert!(
            fs::read(segment(&mac, MAC)).unwrap().starts_with(&here),
            "{what}: only the Mac's bytes"
        );
        // And what comes next lands after them.
        let line = format!("{n} after {what}\n");
        text.push_str(&line);
        mac.write("note.md", |b| format!("{b}{line}"));
        mac.sync(&store, &keys);
        phone.sync(&store, &keys);
        assert_eq!(
            phone.read("note.md").as_deref(),
            Some(text.as_str()),
            "{what}"
        );
    }
}

#[test]
fn a_pile_restored_from_an_earlier_copy_doesnt_publish_over_what_it_sent() {
    for forget_state in [true, false] {
        let bucket = tempfile::tempdir().unwrap();
        let store = FolderStore::new(bucket.path());
        let keys = Keys::new(&[17; 32]);
        let mac = Device::new(MAC, "Mac");
        let phone = Device::new(PHONE, "iPhone");
        mac.write("note.md", |_| "one\n".into());
        mac.sync(&store, &keys);
        let own = segment(&mac, MAC);
        let before = fs::read(&own).unwrap();
        mac.write("note.md", |b| format!("{b}two\n"));
        mac.sync(&store, &keys);
        let published = manifests(bucket.path(), &keys, MAC);

        // Restored: the history as it was before "two" (a new file in its place), and with it
        // the sync state, or none; then written on, past where it was published to.
        let copy = own.with_extension("restored");
        fs::write(&copy, &before).unwrap();
        fs::rename(&copy, &own).unwrap();
        if forget_state {
            fs::remove_file(state_file(&mac)).unwrap();
        }
        mac.write("note.md", |_| "written after the restore\n".repeat(20));
        let err = try_sync(&mac, &store, &keys).unwrap_err();
        assert!(
            err.to_string().contains("syncing as this one"),
            "{forget_state}: {err}"
        );
        assert_eq!(
            manifests(bucket.path(), &keys, MAC),
            published,
            "{forget_state}"
        );

        phone.sync(&store, &keys);
        assert_eq!(
            phone.read("note.md").as_deref(),
            Some("one\ntwo\n"),
            "{forget_state}"
        );
    }
}

#[test]
fn a_page_moved_outside_pile_isnt_held_against_this_device_when_it_forgets_what_it_sent() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[21; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "a page with no frontmatter\n".into());
    mac.sync(&store, &keys);
    let log = mac.pile.private().join("log");
    let ids = |log: &Path| -> Vec<_> {
        fs::read_dir(log)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect()
    };
    let before = ids(&log);
    // Renamed in the Finder: its id came from its path, so its history moves to the new one.
    fs::rename(mac.path("note.md"), mac.path("renamed.md")).unwrap();
    mac.write("renamed.md", |b| format!("{b}and more\n"));
    assert_ne!(ids(&log), before, "the history moved to another id");
    mac.sync(&store, &keys);
    // The sync state lost: the bucket's latest says what was sent, and holds no page this
    // device hasn't got.
    fs::remove_file(state_file(&mac)).unwrap();
    mac.write("renamed.md", |b| format!("{b}and after\n"));
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    assert_eq!(
        phone.read("renamed.md").as_deref(),
        Some("a page with no frontmatter\nand more\nand after\n")
    );
}

#[test]
fn moving_to_another_bucket_sends_everything_there() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (first, second) = (
        FolderStore::new(first.path()),
        FolderStore::new(second.path()),
    );
    let (old, new) = (Keys::new(&[22; 32]), Keys::new(&[23; 32]));
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // A device that never wrote anything: still one the phone has heard from.
    let old_ipad = Device::new("01JA0000000000000000000003", "old iPad");
    old_ipad.sync(&first, &old);
    mac.write("note.md", |_| "one\n".into());
    mac.sync(&first, &old);
    phone.sync(&first, &old);
    mac.write("note.md", |b| format!("{b}two\n"));
    // The Mac and the phone connect to a new bucket, with a new key; the old iPad stays behind,
    // which is no problem there.
    mac.sync(&second, &new);
    phone.sync(&second, &new);
    let ipad = Device::new("01JA0000000000000000000002", "iPad");
    ipad.sync(&second, &new);
    assert_eq!(ipad.read("note.md").as_deref(), Some("one\ntwo\n"));
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\n"));
    phone.sync(&second, &new);
}

#[test]
fn manifests_nobody_honest_wrote_are_skipped_and_said() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[18; 32]);
    let phone = Device::new(PHONE, "iPhone");
    let doc = "01JB00000000000000000000AA";
    let entry = |segments: serde_json::Value, objects: serde_json::Value| serde_json::json!({ doc: { "path": "forged.md", "segments": segments, "objects": objects } });
    let ranges = |r: serde_json::Value| {
        entry(
            serde_json::json!({ "2026-10-18.log": r }),
            serde_json::json!([]),
        )
    };
    let many: Vec<(u64, u64)> = (0..70_000).map(|i| (i, 1)).collect();
    let forged = [
        // Writer, the name it's under, its number in the name, what it says.
        (
            "01JB0000000000000000000001",
            "01JB0000000000000000000009",
            1,
            ranges(serde_json::json!([[0, 10]])),
        ),
        (
            "01JB0000000000000000000002",
            "01JB0000000000000000000002",
            1,
            ranges(serde_json::json!([[0, 10], [5, 10]])),
        ),
        (
            "01JB0000000000000000000003",
            "01JB0000000000000000000003",
            1,
            ranges(serde_json::json!([[0, 10], [20, 10]])),
        ),
        (
            "01JB0000000000000000000004",
            "01JB0000000000000000000004",
            1,
            ranges(serde_json::json!([[0, u64::MAX]])),
        ),
        (
            "01JB0000000000000000000005",
            "01JB0000000000000000000005",
            1,
            ranges(serde_json::json!(many)),
        ),
        (
            "01JB0000000000000000000006",
            "01JB0000000000000000000006",
            1,
            ranges(serde_json::json!([[0, 0]])),
        ),
        (
            "01JB0000000000000000000007",
            "01JB0000000000000000000007",
            1,
            entry(
                serde_json::json!({ "../../x.log": [[0, 10]] }),
                serde_json::json!([]),
            ),
        ),
        (
            "01JB0000000000000000000008",
            "01JB0000000000000000000008",
            1,
            entry(
                serde_json::json!({}),
                serde_json::json!(["b3:../../../etc"]),
            ),
        ),
        (
            "not a writer",
            "not a writer",
            1,
            ranges(serde_json::json!([[0, 10]])),
        ),
        (
            "01JB000000000000000000000A",
            "01JB000000000000000000000A",
            2,
            ranges(serde_json::json!([[0, 10]])),
        ),
    ];
    for (writer, under, number, docs) in &forged {
        let name = format!("{}{number:012}", prefix(&keys, under));
        let seq = if *number == 2 { 7 } else { 1 };
        let json =
            serde_json::json!({ "writer": writer, "name": "Forger", "seq": seq, "docs": docs });
        let sealed = keys
            .seal(&name, &serde_json::to_vec(&json).unwrap())
            .unwrap();
        assert!(store.put_new(&name, &sealed).unwrap());
    }
    let report = try_sync(&phone, &store, &keys).unwrap();
    let skipped = report
        .problems
        .iter()
        .filter(|p| p.contains("skipped"))
        .count();
    assert_eq!(skipped, forged.len(), "{:#?}", report.problems);
    assert!(report.made.is_empty());
    assert!(!phone.path("forged.md").exists());
    assert!(!phone.pile.private().join("log").join(doc).exists());
}

#[test]
fn the_probe_leaves_nothing_readable_even_when_reading_it_back_fails() {
    let keys = Keys::new(&[19; 32]);
    let bucket = tempfile::tempdir().unwrap();
    let store = Faulty::new(bucket.path());
    *store.failing_get.lock().unwrap() = Some("probe/".to_owned());
    let err = check_store(&store, &keys).unwrap_err();
    assert!(!err.to_string().contains("removed"), "{err}");
    assert_eq!(
        files(bucket.path()),
        Vec::<PathBuf>::new(),
        "removed anyway"
    );

    // The removal failing too: said, and what's left is sealed.
    store.failing_delete.store(true, Ordering::Relaxed);
    let err = check_store(&store, &keys).unwrap_err();
    assert!(err.to_string().contains("couldn't be removed"), "{err}");
    let left = files(bucket.path());
    assert_eq!(left.len(), 1);
    let name = left[0]
        .strip_prefix(bucket.path())
        .unwrap()
        .to_str()
        .unwrap();
    let sealed = fs::read(&left[0]).unwrap();
    assert_eq!(
        keys.open(name, &sealed).unwrap().len(),
        32,
        "random bytes, sealed"
    );

    // Only the removal failing: its own error.
    *store.failing_get.lock().unwrap() = None;
    let err = check_store(&store, &keys).unwrap_err();
    assert!(err.to_string().contains("couldn't remove it"), "{err}");

    let clean = tempfile::tempdir().unwrap();
    check_store(&FolderStore::new(clean.path()), &keys).unwrap();
    assert_eq!(files(clean.path()), Vec::<PathBuf>::new());
}
