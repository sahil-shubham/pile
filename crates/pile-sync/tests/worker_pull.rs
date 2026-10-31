//! Where a first pull's time goes on a real Worker (`docs/research/migration.md` §10): a build of
//! pile's Worker deployed for the run to a `pile-poc-*` Worker and bucket of its own, taken back
//! at the end whatever happens. `cargo test -p pile-sync --test worker_pull -- --ignored
//! --nocapture`, with the credentials as for `tests/worker.rs`.
//!
//! What it measures, from this machine: each kind of request's round trip alone (the Worker
//! only, the Durable Object's control call, its check before a read); reads of small objects
//! with 1 to 64 in flight; and a pile of `PAGES` pages pushed by one device and pulled by one
//! joining, timed and counted. The numbers go to stderr and `target/pile-poc/pull-run.json`.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::{Device, MAC, PHONE};
use pile_core::{Doc, Src};
use pile_protocol::device::DeviceKey;
use pile_protocol::{hex, random};
use pile_server_worker::deploy::guard::{Credentials, Guarded};
use pile_server_worker::deploy::{self, Account, WorkersDev, bundle};
use pile_sync::server::ServerStore;
use pile_sync::{Keys, Store, Sync};
use serde_json::{Value, json};

/// Pages in the pile pulled (besides today's): each three edits, last in January.
const PAGES: usize = 300;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Median, 90th percentile and most, in ms.
fn spread(mut samples: Vec<f64>) -> Value {
    samples.sort_by(f64::total_cmp);
    let at = |q: f64| samples[((samples.len() - 1) as f64 * q).round() as usize];
    json!({ "n": samples.len(), "p50": at(0.5), "p90": at(0.9), "max": at(1.0) })
}

/// `what` `n` times one after another: each round trip, in ms.
fn alone(n: usize, what: impl Fn()) -> Value {
    let mut samples = Vec::new();
    for _ in 0..n {
        let started = Instant::now();
        what();
        samples.push(ms(started.elapsed()));
    }
    spread(samples)
}

/// Every name read with `lanes` in flight: requests a second, and each read's round trip.
fn in_flight(store: &ServerStore, names: &[String], lanes: usize) -> Value {
    let next = AtomicUsize::new(0);
    let samples = Mutex::new(Vec::new());
    let started = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..lanes {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    let one = Instant::now();
                    store.get(name).unwrap().expect("written above");
                    samples.lock().unwrap().push(ms(one.elapsed()));
                }
            });
        }
    });
    let took = started.elapsed().as_secs_f64();
    json!({
        "lanes": lanes,
        "reads": names.len(),
        "seconds": took,
        "per_second": names.len() as f64 / took,
        "round_trip": spread(samples.into_inner().unwrap()),
    })
}

/// A pile of `PAGES` pages on `mac` last written in January, each written three times as typing
/// would, and today's page.
fn pile(mac: &Device) {
    let january: jiff::Zoned = "2026-01-05T09:00:00[Asia/Kolkata]".parse().unwrap();
    let text = "The river was low and gold, and we walked home after. ".repeat(40);
    for n in 0..PAGES {
        let body = format!("page {n}\n{}", &text[..(n * 37) % 1900 + 200]);
        let (mut doc, _) = Doc::open(mac.path(&format!("notes/{n:04}.md")), &mac.pile, &january).unwrap();
        for cut in [body.len() / 3, body.len() / 2, body.len()] {
            doc.update(&body[..cut], Src::Key, &january, &january).unwrap();
        }
        doc.close(&january).unwrap();
    }
    let (mut today, _) = Doc::open_day(&mac.pile, common::now().date(), &common::now()).unwrap();
    today.update("Written on the Mac this morning.\n", Src::Key, &common::now(), &common::now()).unwrap();
    today.close(&common::now()).unwrap();
}

fn measure(store: &ServerStore, url: &str, run: &mut Value) {
    for _ in 0..3 {
        store.hello().unwrap();
    }
    eprintln!("pull: warm at {url}");
    run["hello"] = alone(15, || {
        store.hello().unwrap();
    });
    run["devices"] = alone(15, || {
        store.devices().unwrap();
    });
    store.list("m/").unwrap();
    run["list m/ (304)"] = alone(15, || {
        store.list("m/").unwrap();
    });
    let body = vec![7u8; 4 << 10];
    let names: Vec<String> = (0..256).map(|_| format!("c/{}", hex(&random::<16>().unwrap()))).collect();
    let written = Instant::now();
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = names.get(i) else { break };
                    assert!(store.put_new(name, &body).unwrap());
                }
            });
        }
    });
    run["put 256 × 4 KiB, 16 in flight (s)"] = json!(written.elapsed().as_secs_f64());
    run["get 4 KiB"] = alone(20, || {
        store.get(&names[0]).unwrap().unwrap();
    });
    run["get missing"] = alone(15, || {
        assert!(store.get(&format!("c/{}", hex(&random::<16>().unwrap()))).unwrap().is_none());
    });
    let mut sweep = Vec::new();
    for lanes in [1, 8, 16, 32, 64] {
        let take = if lanes == 1 { &names[..40] } else { &names[..] };
        let row = in_flight(store, take, lanes);
        eprintln!("pull: {lanes} in flight: {row}");
        sweep.push(row);
    }
    run["in flight"] = json!(sweep);
    eprintln!("pull: {}", serde_json::to_string_pretty(run).unwrap());
}

fn pull(mac_store: &ServerStore, master: &[u8; 32], run: &mut Value) {
    let keys = Keys::new(master);
    let (mac, phone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let made = Instant::now();
    pile(&mac);
    eprintln!("pull: made {PAGES} pages in {:.1} s", made.elapsed().as_secs_f64());
    let before = mac_store.requests();
    let pushed = Instant::now();
    let report = mac.sync(mac_store, &keys);
    run["push"] = json!({
        "pages": PAGES,
        "sent": report.sent,
        "seconds": pushed.elapsed().as_secs_f64(),
        "requests": mac_store.requests() - before,
    });
    eprintln!("pull: push {}", run["push"]);
    let phone_store = common::invited(mac_store, "iPhone", DeviceKey::generate().unwrap(), master);
    let before = phone_store.requests();
    // As the app: today's page open, empty, through the pull.
    let (mut today, _) = Doc::open_day(&phone.pile, common::now().date(), &common::now()).unwrap();
    let pulled = Instant::now();
    let told = Mutex::new(None);
    let tell = |_: &std::path::Path| *told.lock().unwrap() = Some(pulled.elapsed().as_secs_f64());
    let report = Sync::new(&phone.pile, &phone_store, &keys, "iPhone").on_open(&tell).run(&common::now()).unwrap();
    run["pull"] = json!({
        "pages": PAGES + 1,
        "made": report.made.len(),
        "seconds": pulled.elapsed().as_secs_f64(),
        "today's page told after (s)": *told.lock().unwrap(),
        "requests": phone_store.requests() - before,
        "problems": report.problems,
    });
    eprintln!("pull: pull {}", run["pull"]);
    assert_eq!(report.made.len(), PAGES);
    today.take_in(&common::now()).unwrap();
    assert_eq!(today.body(), "Written on the Mac this morning.\n");
}

#[test]
#[ignore = "needs a Cloudflare account: CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN, or ~/.config/pile-poc/cloudflare.env"]
fn where_a_first_pull_goes_on_a_real_worker() {
    let credentials = match Credentials::load() {
        Ok(credentials) => credentials,
        Err(missing) => {
            eprintln!("{missing}");
            return;
        }
    };
    let dir = bundle::target().join("pile-poc");
    // A record of its own, so the deploy tool's `last.json` still names what it named.
    let account = Account::with(Guarded::new(credentials), WorkersDev::Cloudflare, dir.join("pull-last.json"));
    let deployed = match deploy::deploy(&account, false, || bundle::build(true, &[])) {
        Ok(deployed) => deployed,
        Err(stopped) => panic!("the deploy stopped: {stopped}"),
    };
    eprintln!("pull: {} up in {:.1} s", deployed.name, deployed.took.as_secs_f64());
    let mut run = json!({ "worker": deployed.name });
    let ran = catch_unwind(AssertUnwindSafe(|| {
        let master = [0x42; 32];
        let mac_store = ServerStore::setup(&deployed.setup, DeviceKey::generate().unwrap()).unwrap();
        measure(&mac_store, &deployed.url, &mut run);
        pull(&mac_store, &master, &mut run);
    }));
    std::fs::write(dir.join("pull-run.json"), serde_json::to_string_pretty(&run).unwrap()).unwrap();
    match deploy::undo(&account, &deployed.name) {
        Ok(undone) => eprintln!("pull: {undone}"),
        Err(e) => eprintln!("pull: undo refused: {e}"),
    }
    let left = (account.scripts().map(|s| s.contains(&deployed.name)), account.poc_buckets().map(|b| b.contains(&deployed.name)));
    eprintln!("pull: afterwards the script is there: {:?}, the bucket: {:?}", left.0, left.1);
    let _ = std::fs::remove_file(dir.join("pull-last.json"));
    if let Err(panic) = ran {
        resume_unwind(panic);
    }
}
