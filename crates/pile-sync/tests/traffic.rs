//! What a sync sends and reads (`docs/research/sync-release.md` §3.7–3.8): a push sends what
//! changed since the device's last full manifest, not its whole list; a pull with nothing new
//! reads nothing; a device joining reads the newest manifest and the full one it builds on; a
//! full one goes again when the changes grow past a quarter of it or its base is gone from the
//! bucket; taking in another device's writing waits for writing of this device's own, or a few
//! minutes, before it's published.

mod common;

use std::sync::Mutex;

use common::{Device, MAC, PHONE, now};
use jiff::{ToSpan, Zoned};
use pile_sync::{FolderStore, Keys, Report, Store, Sync};

/// Objects by name, with their sizes.
type Named = Vec<(String, usize)>;

/// A folder bucket that keeps what went through it.
struct Watched {
    inner: FolderStore,
    /// (`put`/`get`, name, bytes).
    seen: Mutex<Vec<(&'static str, String, usize)>>,
}

impl Watched {
    fn new(root: &std::path::Path) -> Watched {
        Watched {
            inner: FolderStore::new(root),
            seen: Mutex::new(Vec::new()),
        }
    }

    /// Manifests written and read since the last call: (puts, gets), each as (name, bytes).
    fn manifests(&self) -> (Named, Named) {
        let seen = std::mem::take(&mut *self.seen.lock().unwrap());
        let of = |kind: &str| {
            seen.iter()
                .filter(|(k, name, _)| *k == kind && name.starts_with("m/"))
                .map(|(_, name, n)| (name.clone(), *n))
                .collect()
        };
        (of("put"), of("get"))
    }
}

impl Store for Watched {
    fn put_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<bool> {
        self.seen
            .lock()
            .unwrap()
            .push(("put", name.to_owned(), bytes.len()));
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        let got = self.inner.get(name)?;
        let n = got.as_ref().map_or(0, Vec::len);
        self.seen.lock().unwrap().push(("get", name.to_owned(), n));
        Ok(got)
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

fn open(store: &dyn Store, keys: &Keys, name: &str) -> serde_json::Value {
    let sealed = store.get(name).unwrap().unwrap();
    serde_json::from_slice(&keys.open(name, &sealed).unwrap()).unwrap()
}

fn sync_at(device: &Device, store: &dyn Store, keys: &Keys, at: &Zoned) -> Report {
    let report = Sync::new(&device.pile, store, keys, device.name)
        .run(at)
        .unwrap();
    assert!(report.problems.is_empty(), "{}: {:?}", device.name, report.problems);
    report
}

/// A Mac with forty pages, all synced.
fn forty_pages(store: &dyn Store, keys: &Keys) -> Device {
    let mac = Device::new(MAC, "Mac");
    for i in 0..40 {
        mac.write(&format!("page-{i}.md"), |_| format!("page {i}\n"));
    }
    sync_at(&mac, store, keys, &now());
    mac
}

#[test]
fn a_push_sends_what_changed_and_a_device_joining_reads_two_manifests() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[41; 32]);
    let mac = forty_pages(&store, &keys);
    let phone = Device::new(PHONE, "iPhone");
    sync_at(&phone, &store, &keys, &now());
    let (puts, _) = store.manifests();
    let full = puts.iter().map(|(_, n)| *n).max().unwrap();

    mac.write("page-7.md", |b| format!("{b}more\n"));
    sync_at(&mac, &store, &keys, &now());
    let (puts, _) = store.manifests();
    assert_eq!(puts.len(), 1);
    let (name, size) = &puts[0];
    let delta = open(&store.inner, &keys, name);
    assert!(delta["base"].is_u64(), "a delta: {delta}");
    assert_eq!(delta["docs"].as_object().unwrap().len(), 1, "the page that changed");
    assert!(size * 10 < full, "{size} bytes against a full {full}");

    // The phone has the base whole: of the Mac's, it reads the delta and nothing else.
    sync_at(&phone, &store, &keys, &now());
    let (_, gets) = store.manifests();
    let mac_prefix = format!("m/{}/", keys.name(&format!("w/{MAC}")));
    let of_mac: Vec<_> = gets
        .into_iter()
        .filter(|(n, _)| n.starts_with(&mac_prefix))
        .collect();
    assert_eq!(of_mac, [(name.clone(), *size)]);
    assert_eq!(phone.read("page-7.md").as_deref(), Some("page 7\nmore\n"));

    // A device joining reads the delta and its base, and has everything.
    let ipad = Device::new("01JA0000000000000000000003", "iPad");
    sync_at(&ipad, &store, &keys, &now());
    let (_, gets) = store.manifests();
    assert_eq!(gets.iter().filter(|(n, _)| n.starts_with(&mac_prefix)).count(), 2);
    for i in 0..40 {
        let page = format!("page-{i}.md");
        assert_eq!(ipad.read(&page), mac.read(&page), "{page}");
    }
}

#[test]
fn nothing_new_reads_nothing() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[42; 32]);
    let mac = forty_pages(&store, &keys);
    let phone = Device::new(PHONE, "iPhone");
    // Each device reads its own newest full manifest back once, to know it's what it wrote.
    sync_at(&phone, &store, &keys, &now());
    sync_at(&mac, &store, &keys, &now());
    sync_at(&phone, &store, &keys, &now());
    store.manifests();
    for _ in 0..3 {
        sync_at(&phone, &store, &keys, &now());
        sync_at(&mac, &store, &keys, &now());
    }
    let (puts, gets) = store.manifests();
    assert!(puts.is_empty(), "{puts:?}");
    assert!(gets.is_empty(), "{gets:?}");
}

#[test]
fn a_full_manifest_goes_again_once_the_changes_reach_a_quarter_of_it() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[43; 32]);
    let mac = forty_pages(&store, &keys);
    store.manifests();
    let mut kinds = Vec::new();
    for i in 0..40 {
        mac.write(&format!("page-{i}.md"), |b| format!("{b}more\n"));
        sync_at(&mac, &store, &keys, &now());
        let (puts, _) = store.manifests();
        kinds.push(open(&store.inner, &keys, &puts[0].0)["base"].is_u64());
    }
    let full = kinds.iter().position(|delta| !delta).expect("a full one went");
    assert!(full >= 5, "deltas first: {kinds:?}");
    assert!(kinds[full + 1], "then deltas on it: {kinds:?}");
}

#[test]
fn a_base_gone_from_the_bucket_goes_again_on_the_next_push() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[44; 32]);
    let mac = forty_pages(&store, &keys);
    let (puts, _) = store.manifests();
    let base = puts[0].0.clone();
    mac.write("page-1.md", |b| format!("{b}more\n"));
    sync_at(&mac, &store, &keys, &now());
    // A leaked token removes the full manifest the newest builds on.
    store.delete(&base).unwrap();
    let ipad = Device::new("01JA0000000000000000000003", "iPad");
    let report = Sync::new(&ipad.pile, &store, &keys, ipad.name)
        .run(&now())
        .unwrap();
    assert!(
        report.problems.iter().any(|p| p.contains("its base")),
        "{:?}",
        report.problems
    );
    assert_eq!(ipad.read("page-1.md"), None);
    // The Mac sees it gone and publishes a full one, though nothing changed.
    store.manifests();
    sync_at(&mac, &store, &keys, &now());
    let (puts, _) = store.manifests();
    assert_eq!(puts.len(), 1);
    assert!(open(&store.inner, &keys, &puts[0].0)["base"].is_null());
    sync_at(&ipad, &store, &keys, &now());
    assert_eq!(ipad.read("page-1.md").as_deref(), Some("page 1\nmore\n"));
}

/// Writes `bytes` over the object `name` in the folder bucket, as a leaked token could (manifests
/// aren't locked).
fn write_over(bucket: &std::path::Path, name: &str, bytes: &[u8]) {
    std::fs::write(bucket.join(name), bytes).unwrap();
}

#[test]
fn a_base_written_over_goes_again_on_the_next_push() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[46; 32]);
    let mac = forty_pages(&store, &keys);
    let (puts, _) = store.manifests();
    let base = puts[0].0.clone();
    mac.write("page-1.md", |b| format!("{b}more\n"));
    sync_at(&mac, &store, &keys, &now());
    sync_at(&mac, &store, &keys, &now());
    store.manifests();
    // Something else under the base's name: still listed, but not what the Mac wrote.
    write_over(bucket.path(), &base, b"not the manifest that was here");
    sync_at(&mac, &store, &keys, &now());
    let (puts, _) = store.manifests();
    assert_eq!(puts.len(), 1, "a manifest went, though nothing changed");
    assert!(open(&store.inner, &keys, &puts[0].0)["base"].is_null(), "a full one");
    let ipad = Device::new("01JA0000000000000000000003", "iPad");
    sync_at(&ipad, &store, &keys, &now());
    assert_eq!(ipad.read("page-1.md").as_deref(), Some("page 1\nmore\n"));
}

#[test]
fn a_device_reads_a_base_written_over_again_rather_than_taking_it_as_known() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[47; 32]);
    let mac = forty_pages(&store, &keys);
    let (puts, _) = store.manifests();
    let base = puts[0].0.clone();
    let phone = Device::new(PHONE, "iPhone");
    sync_at(&phone, &store, &keys, &now());
    mac.write("page-1.md", |b| format!("{b}more\n"));
    sync_at(&mac, &store, &keys, &now());
    sync_at(&phone, &store, &keys, &now());
    // The Mac publishes a delta on its base; then the base is written over before the phone
    // looks. The phone had it whole, but what's there now isn't what it took.
    mac.write("page-2.md", |b| format!("{b}more\n"));
    sync_at(&mac, &store, &keys, &now());
    write_over(bucket.path(), &base, b"not the manifest that was here");
    let report = Sync::new(&phone.pile, &store, &keys, phone.name)
        .run(&now())
        .unwrap();
    assert!(
        report.problems.iter().any(|p| p.contains("its base")),
        "{:?}",
        report.problems
    );
    assert_eq!(phone.read("page-2.md").as_deref(), Some("page 2\n"));
    // The Mac sees it and publishes a full one; the phone takes it.
    sync_at(&mac, &store, &keys, &now());
    sync_at(&phone, &store, &keys, &now());
    assert_eq!(phone.read("page-2.md").as_deref(), Some("page 2\nmore\n"));
}

#[test]
fn taking_in_waits_for_writing_of_its_own_or_a_few_minutes() {
    let bucket = tempfile::tempdir().unwrap();
    let store = Watched::new(bucket.path());
    let keys = Keys::new(&[45; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "one\n".into());
    let t = now();
    sync_at(&mac, &store, &keys, &t);
    sync_at(&phone, &store, &keys, &t);
    sync_at(&phone, &store, &keys, &t);
    // Settled: the phone has published what it made of the Mac's page.
    sync_at(&phone, &store, &keys, &t.checked_add(6.minutes()).unwrap());
    let t = t.checked_add(10.minutes()).unwrap();
    let phone_prefix = format!("m/{}/", keys.name(&format!("w/{PHONE}")));
    let phone_puts = |store: &Watched| {
        store
            .manifests()
            .0
            .into_iter()
            .filter(|(n, _)| n.starts_with(&phone_prefix))
            .count()
    };
    phone_puts(&store);

    // The Mac writes; the phone takes it in, and what that adds to its history waits.
    for (i, line) in ["two\n", "three\n", "four\n"].iter().enumerate() {
        mac.write("note.md", |b| format!("{b}{line}"));
        let at = t.checked_add((i as i64 * 30).seconds()).unwrap();
        sync_at(&mac, &store, &keys, &at);
        sync_at(&phone, &store, &keys, &at);
        let report = sync_at(&phone, &store, &keys, &at);
        assert_eq!(report.held, 1, "{i}");
        assert_eq!(report.sent, 0, "{i}");
    }
    assert_eq!(phone_puts(&store), 0, "the phone didn't answer each landing");
    assert_eq!(phone.read("note.md").as_deref(), Some("one\ntwo\nthree\nfour\n"));

    // Writing of its own takes it along.
    phone.write("note.md", |b| format!("{b}from the phone\n"));
    let at = t.checked_add(2.minutes()).unwrap();
    let report = sync_at(&phone, &store, &keys, &at);
    assert_eq!((report.held, report.sent > 0), (0, true));
    assert_eq!(phone_puts(&store), 1);

    // Taking in alone goes after a few minutes.
    mac.write("note.md", |b| format!("{b}five\n"));
    sync_at(&mac, &store, &keys, &at);
    sync_at(&phone, &store, &keys, &at);
    assert_eq!(sync_at(&phone, &store, &keys, &at).held, 1);
    let later = at.checked_add(4.minutes()).unwrap();
    assert_eq!(sync_at(&phone, &store, &keys, &later).held, 1);
    let later = at.checked_add(5.minutes()).unwrap();
    let report = sync_at(&phone, &store, &keys, &later);
    assert_eq!((report.held, report.sent > 0), (0, true));
    assert_eq!(phone_puts(&store), 1);
    sync_at(&mac, &store, &keys, &later);
    assert_eq!(mac.read("note.md"), phone.read("note.md"));
}
