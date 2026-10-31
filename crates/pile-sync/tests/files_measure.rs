//! A pile like Sahil's journal (77 pictures, 16.5 MB, each on a day page) syncing to a new
//! device: through pile's own server natively (this machine's loopback), and through a
//! `pile-poc-*` Worker deployed for the run and taken back after. Timed, requests and bytes
//! counted. `cargo test -p pile-sync --test files_measure -- --ignored --nocapture`; the Worker
//! run needs the credentials as for `tests/worker.rs`. Numbers go to stderr and
//! `target/pile-poc/files-run.json`.

mod common;

use std::fs;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use common::{Device, MAC, PHONE};
use pile_protocol::device::DeviceKey;
use pile_server_worker::deploy::guard::{Credentials, Guarded};
use pile_server_worker::deploy::{self, Account, WorkersDev, bundle};
use pile_sync::files::{self, Keep};
use pile_sync::server::ServerStore;
use pile_sync::{Keys, Store, Sync};
use serde_json::{Value, json};

const PICTURES: usize = 77;
const TOTAL: u64 = 16_500_000;

/// Every request a device makes, and the bytes each way (sealed, as the bucket holds them).
struct Counted<'a> {
    inner: &'a dyn Store,
    requests: AtomicU64,
    up: AtomicU64,
    down: AtomicU64,
}

impl<'a> Counted<'a> {
    fn new(inner: &'a dyn Store) -> Self {
        Counted { inner, requests: AtomicU64::new(0), up: AtomicU64::new(0), down: AtomicU64::new(0) }
    }

    fn take(&self) -> Value {
        json!({
            "requests": self.requests.swap(0, Ordering::SeqCst),
            "bytes up": self.up.swap(0, Ordering::SeqCst),
            "bytes down": self.down.swap(0, Ordering::SeqCst),
        })
    }
}

impl Store for Counted<'_> {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.up.fetch_add(bytes.len() as u64, Ordering::SeqCst);
        self.inner.put_new(name, bytes)
    }
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let got = self.inner.get(name)?;
        self.down.fetch_add(got.as_ref().map_or(0, |b| b.len() as u64), Ordering::SeqCst);
        Ok(got)
    }
    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.inner.list(prefix)
    }
    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.inner.list_tagged(prefix)
    }
    fn list_sized(&self, prefix: &str) -> io::Result<Vec<(String, u64)>> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.inner.list_sized(prefix)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.inner.delete(name)
    }
}

/// 77 pictures of sizes from 25 KB to about 1 MB adding up to 16.5 MB, each on a day page.
fn pile(mac: &Device) -> u64 {
    let weights: Vec<f64> = (0..PICTURES).map(|i| 1.0 + (i * 37 % PICTURES) as f64 / 2.0).collect();
    let sum: f64 = weights.iter().sum();
    let mut total = 0;
    for (i, w) in weights.iter().enumerate() {
        let n = (TOTAL as f64 * w / sum) as usize;
        let mut x = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let picture: Vec<u8> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let day = format!("2026-{:02}-{:02}", 1 + i / 28, 1 + i % 28);
        let rel = format!("assets/{day} photo.jpg");
        fs::create_dir_all(mac.path("assets")).unwrap();
        fs::write(mac.path(&rel), &picture).unwrap();
        mac.write(&format!("days/{day}.md"), |_| format!("A walk.\n\n![]({})\n", format!("../{rel}").replace(' ', "%20")));
        total += n as u64;
    }
    total
}

/// The pile pushed by the Mac and pulled by a new Mac (every file) and a new iPhone (none until
/// shown, then one picture fetched as its page shows it).
fn measure(mac_store: &dyn Store, new_store: &dyn Store, phone_store: &dyn Store, master: &[u8; 32]) -> Value {
    let keys = Keys::new(master);
    let (mac, new_mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "New Mac"), Device::new("01JA0000000000000000000002", "iPhone"));
    let bytes = pile(&mac);
    let (mac_store, new_store, phone_store) = (Counted::new(mac_store), Counted::new(new_store), Counted::new(phone_store));

    let started = Instant::now();
    let pushed = mac.sync(&mac_store, &keys);
    let mut push = mac_store.take();
    push["seconds"] = json!(started.elapsed().as_secs_f64());
    push["parts sent"] = json!(pushed.parts_sent);

    let started = Instant::now();
    let pulled = new_mac.sync(&new_store, &keys);
    let mut pull = new_store.take();
    pull["seconds"] = json!(started.elapsed().as_secs_f64());
    pull["parts got"] = json!(pulled.parts_got);
    pull["files"] = json!(pulled.files.len());
    assert_eq!(pulled.files.len(), PICTURES);

    let started = Instant::now();
    let report = Sync::new(&phone.pile, &phone_store, &keys, "iPhone")
        .keep(Keep::OnView { cap: files::PHONE_CAP })
        .run(&common::now())
        .unwrap();
    assert!(report.problems.is_empty(), "{:?}", report.problems);
    let mut phone_pull = phone_store.take();
    phone_pull["seconds"] = json!(started.elapsed().as_secs_f64());
    let shown = Instant::now();
    files::fetch(&phone.pile, &phone_store, &keys, "assets/2026-01-01 photo.jpg", files::PHONE_CAP).unwrap();
    let mut fetch = phone_store.take();
    fetch["seconds"] = json!(shown.elapsed().as_secs_f64());

    // Nothing new: what an idle sync costs with the pictures there.
    let started = Instant::now();
    new_mac.sync(&new_store, &keys);
    let mut idle = new_store.take();
    idle["seconds"] = json!(started.elapsed().as_secs_f64());
    let used = pile_sync::usage(mac_store.inner).map(|u| u.bytes).ok();

    json!({
        "pictures": PICTURES,
        "picture bytes": bytes,
        "push (Mac)": push,
        "first pull (a new Mac, every file)": pull,
        "first pull (a new iPhone, files on view)": phone_pull,
        "one picture shown on the iPhone": fetch,
        "idle sync": idle,
        "bucket bytes (usage)": used,
    })
}

fn write_run(name: &str, run: &Value) {
    let dir = bundle::target().join("pile-poc");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("files-run.json");
    let mut all: Value = fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}));
    all[name] = run.clone();
    fs::write(path, serde_json::to_string_pretty(&all).unwrap()).unwrap();
    eprintln!("{name}: {}", serde_json::to_string_pretty(run).unwrap());
}

/// pile's server natively, over this machine's loopback.
fn native() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let (_server, stores) = common::server_with(dir.path(), &master, 3);
    measure(&stores[0], &stores[1], &stores[2], &master)
}

#[test]
#[ignore = "a measurement: run with --ignored --nocapture"]
fn a_journal_s_pictures_to_a_new_device_through_pile_s_server_natively() {
    let run = native();
    write_run("native, loopback", &run);
}

#[test]
#[ignore = "needs a Cloudflare account: CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN, or ~/.config/pile-poc/cloudflare.env"]
fn a_journal_s_pictures_to_a_new_device_through_a_real_worker() {
    let credentials = match Credentials::load() {
        Ok(credentials) => credentials,
        Err(missing) => {
            eprintln!("{missing}");
            return;
        }
    };
    let dir = bundle::target().join("pile-poc");
    let account = Account::with(Guarded::new(credentials), WorkersDev::Cloudflare, dir.join("files-last.json"));
    let deployed = match deploy::deploy(&account, false, || bundle::build(true, &[])) {
        Ok(deployed) => deployed,
        Err(stopped) => panic!("the deploy stopped: {stopped}"),
    };
    eprintln!("files: {} up in {:.1} s", deployed.name, deployed.took.as_secs_f64());
    let ran = catch_unwind(AssertUnwindSafe(|| {
        let master = [0x42; 32];
        let mac_store = ServerStore::setup(&deployed.setup, DeviceKey::generate().unwrap()).unwrap();
        let new_store = common::invited(&mac_store, "New Mac", DeviceKey::generate().unwrap(), &master);
        let phone_store = common::invited(&mac_store, "iPhone", DeviceKey::generate().unwrap(), &master);
        let mut run = measure(&mac_store, &new_store, &phone_store, &master);
        run["worker"] = json!(deployed.name);
        write_run("worker", &run);
    }));
    match deploy::undo(&account, &deployed.name) {
        Ok(undone) => eprintln!("files: {undone}"),
        Err(e) => eprintln!("files: undo refused: {e}"),
    }
    let left = (account.scripts().map(|s| s.contains(&deployed.name)), account.poc_buckets().map(|b| b.contains(&deployed.name)));
    eprintln!("files: afterwards the script is there: {:?}, the bucket: {:?}", left.0, left.1);
    let _ = fs::remove_file(dir.join("files-last.json"));
    if let Err(panic) = ran {
        resume_unwind(panic);
    }
}
