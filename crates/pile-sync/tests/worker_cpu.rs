//! CPU per request on a real Worker (`docs/research/server-cpu.md`): a build of pile's Worker
//! deployed for the run to a `pile-poc-*` Worker and bucket of its own, taken back at the end
//! whatever happens. `cargo test -p pile-sync --test worker_cpu -- --ignored --nocapture`, with
//! the credentials as for `tests/worker.rs` (and *Account Analytics: Read*, which this needs).
//! Two runs:
//!
//! - `cpu_per_request_on_a_real_worker`: the `cpu` build's experiments, every way of handling a
//!   body side by side (the doc's tables);
//! - `the_shipped_requests_stay_under_half_the_cpu_budget`: the shipped build, every kind of
//!   request it answers, warm, at the body sizes it takes; each kind's median CPU must stay
//!   under 5 ms, half the free plan's 10 (§7, item 2), so a route that reads a body can't ship
//!   unnoticed.
//!
//! Each request is sent alone, at least two seconds after the one before, so the analytics'
//! row for its second (`workersInvocationsAdaptive`, one row a second) is its own; the CPU
//! routes also pad their answer to a size of the request's own (`tag`), which the row's
//! response size confirms. What it found goes to `target/pile-poc/cpu-run.json` (or
//! `budget-run.json`: every request, its row) and a table on stderr; the doc is written from
//! those by hand.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::time::{Duration, Instant};

use jiff::{SignedDuration, Timestamp};
use pile_protocol::device::DeviceKey;
use pile_protocol::{hex, random, request, sha256};
use pile_server_worker::deploy::guard::{Action, Credentials, Guarded};
use pile_server_worker::deploy::{self, Account, Deployed, bundle};
use pile_sync::Store;
use pile_sync::server::ServerStore;
use serde_json::{Value, json};

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;
const SIZES: [usize; 4] = [KIB, MIB, 8 * MIB, 32 * MIB];
const REPEATS: usize = 3;

/// Which bodies a way is sent with: (index into `SIZES`, times). The upload is what takes the
/// time, so 32 MiB goes once, and only where the cost could stay flat with size.
type Plan = &'static [(usize, usize)];
/// The passthroughs: every size.
const FULL: Plan = &[(0, 3), (1, 3), (2, 2), (3, 1)];
/// Those whose cost grows with the body: enough sizes to see how.
const SCALING: Plan = &[(0, 3), (1, 3), (2, 2)];
/// Those that copy into wasm, at hundreds of milliseconds an 8 MiB: once at 8 MiB.
const HEAVY: Plan = &[(0, 3), (1, 3), (2, 1)];
/// A check of an earlier run's figures.
const CHECK: Plan = &[(0, 2), (1, 2), (2, 1)];

/// The quiet between two requests, so each has its second.
const GAP: Duration = Duration::from_millis(2200);

/// One request sent, and what the analytics said of it.
#[derive(Clone, Debug)]
struct Sample {
    label: String,
    size: usize,
    /// The padded answer's size, for the CPU routes; 0 for the shipped routes.
    tag: usize,
    start: Timestamp,
    end: Timestamp,
    status: u16,
    said: String,
    row: Option<Value>,
}

struct Bench {
    url: String,
    key: DeviceKey,
    /// A key the pile doesn't know, signing while `stranger` is set.
    stranger_key: DeviceKey,
    stranger: Cell<bool>,
    http: ureq::Agent,
    samples: RefCell<Vec<Sample>>,
    last: RefCell<Instant>,
    next_tag: RefCell<usize>,
}

fn size_name(size: usize) -> String {
    match size {
        0 => "-".into(),
        s if s >= MIB => format!("{} MiB", s / MIB),
        s => format!("{} KiB", s / KIB),
    }
}

fn bytes_of(size: usize) -> Vec<u8> {
    (0..size as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

fn a_key() -> String {
    hex(&random::<16>().unwrap())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64
}

impl Bench {
    fn quiet(&self) {
        let since = self.last.borrow().elapsed();
        if since < GAP {
            std::thread::sleep(GAP - since);
        }
    }

    fn done(&self, label: &str, size: usize, tag: usize, start: Timestamp, status: u16, said: String) {
        *self.last.borrow_mut() = Instant::now();
        let end = Timestamp::now();
        eprintln!("cpu: {label} {} → {status} ({:.2} s)", size_name(size), end.duration_since(start).as_secs_f64());
        self.samples.borrow_mut().push(Sample { label: label.into(), size, tag, start, end, status, said, row: None });
    }

    /// A CPU route, signed: its status and JSON (or how many bytes came back, for `get`).
    fn cpu(&self, variant: &str, query: &str, body: &[u8]) -> (u16, Value) {
        self.quiet();
        let tag = {
            let mut next = self.next_tag.borrow_mut();
            *next += 1;
            512 + *next
        };
        let target = format!("/phase0/cpu/{variant}?tag={tag}{query}");
        let key = if self.stranger.get() { &self.stranger_key } else { &self.key };
        let headers = request::sign(key, "POST", &target, unix_now(), &random::<16>().unwrap(), &sha256(body));
        let mut post = self.http.post(&format!("{}{target}", self.url)).header("Content-Type", "application/octet-stream");
        for (name, value) in &headers {
            post = post.header(*name, value);
        }
        let start = Timestamp::now();
        let (status, said) = match post.send(body) {
            Ok(mut response) => {
                let status = response.status().as_u16();
                let bytes = response.body_mut().with_config().limit(64 << 20).read_to_vec().unwrap_or_default();
                let said = if variant == "get" && status == 200 {
                    format!("{} bytes", bytes.len())
                } else {
                    String::from_utf8_lossy(&bytes[..bytes.len().min(400)]).trim().to_owned()
                };
                (status, said)
            }
            Err(e) => (0, format!("not sent: {e}")),
        };
        self.done(variant, body.len(), if variant == "get" { 0 } else { tag }, start, status, said.clone());
        (status, serde_json::from_str(&said).unwrap_or(Value::Null))
    }

    /// One of the shipped routes, as a device sends it.
    fn shipped(&self, label: &str, size: usize, f: impl FnOnce() -> std::io::Result<String>) {
        self.quiet();
        let start = Timestamp::now();
        let (status, said) = match f() {
            Ok(said) => (200, said),
            Err(e) => (0, e.to_string()),
        };
        self.done(label, size, 0, start, status, said);
    }
}

fn experiments(bench: &Bench, run: &Deployed) {
    let bodies: Vec<Vec<u8>> = SIZES.iter().map(|&s| bytes_of(s)).collect();

    // Refused: signed by a key the pile doesn't know (the Durable Object says no).
    bench.stranger.set(true);
    for _ in 0..5 {
        bench.cpu("refused", "", b"");
    }
    bench.stranger.set(false);

    // The device, by the setup code; then the unsigned hello (no signature, no Durable Object).
    let mac = ServerStore::setup(&run.setup, bench.key.clone()).unwrap();
    for _ in 0..5 {
        bench.shipped("shipped hello", 0, || mac.hello().map(|h| h.build));
    }

    // The fixed costs.
    for _ in 0..5 {
        bench.cpu("nothing", "", b"");
    }
    for _ in 0..5 {
        bench.cpu("auth", "", b"");
    }
    for _ in 0..REPEATS {
        bench.cpu("verify", "&n=100", b"");
        bench.cpu("json", "&n=100", b"");
    }

    // Which plan the account is on, from what it refuses: Free stops a request at 50 subrequests.
    bench.cpu("subrequests", "&n=55", b"");

    // The ways of handling a body: those that leave it in the runtime first, then the shipped
    // routes, then those that copy it into wasm, in case their overruns get the Worker's
    // requests cut short. Each way's sizes are its plan's (the upload is what takes the time).
    let mut written: Vec<(usize, String)> = Vec::new();
    ways(bench, &["put", "put-sha"], &bodies, CHECK, &mut written);
    ways(bench, &["put-js", "put-fixed"], &bodies, FULL, &mut written);
    ways(bench, &["read-js", "digest-js", "buffer-js", "put-buffer"], &bodies, SCALING, &mut written);
    for (size, key) in &written {
        bench.cpu("get", &format!("&key={key}"), b"");
        bench.samples.borrow_mut().last_mut().unwrap().size = *size;
    }

    // An R2 multipart upload of two 8 MiB parts, a request each.
    'upload: for _ in 0..1 {
        let key = a_key();
        let (status, said) = bench.cpu("mp-create", &format!("&key={key}"), b"");
        let Some(id) = said["got"].as_str().filter(|_| status == 200).map(str::to_owned) else { continue };
        let mut etags = Vec::new();
        for part in 1..=2 {
            let (status, said) = bench.cpu("mp-part", &format!("&key={key}&id={id}&part={part}"), &bodies[2]);
            match said["got"].as_str().filter(|_| status == 200) {
                Some(etag) => etags.push(etag.to_owned()),
                None => {
                    bench.cpu("mp-abort", &format!("&key={key}&id={id}"), b"");
                    continue 'upload;
                }
            }
        }
        bench.cpu("mp-complete", &format!("&key={key}&id={id}&etags={}", etags.join(",")), b"");
    }

    // The shipped routes, as a device sends them (each one request, one Durable Object call
    // or three).
    let mut chunks = Vec::new();
    for &(size, times) in FULL {
        for _ in 0..times {
            let name = format!("c/{}", a_key());
            bench.shipped("shipped put", SIZES[size], || mac.put_new(&name, &bodies[size]).map(|w| w.to_string()));
            chunks.push((SIZES[size], name));
        }
    }
    for (size, name) in &chunks {
        bench.shipped("shipped get", *size, || mac.get(name).map(|b| format!("{} bytes", b.map_or(0, |b| b.len()))));
    }
    for seq in 1..=REPEATS {
        let name = format!("m/{}/{seq}", mac.device());
        bench.shipped("shipped manifest put", KIB, || mac.put_new(&name, &bodies[0]).map(|w| w.to_string()));
    }
    for _ in 0..REPEATS {
        bench.shipped("shipped list c/", 0, || mac.list("c/").map(|n| format!("{} names", n.len())));
        bench.shipped("shipped devices", 0, || mac.devices().map(|d| format!("{d:?}").chars().take(80).collect()));
    }

    ways(bench, &["copy", "sha-wasm", "put-wasm"], &bodies, HEAVY, &mut Vec::new());

    // A known amount of CPU, more each time; then the same overrun again and again, to see
    // whether and when the free plan's limit is enforced.
    for n in [8, 16, 32, 64, 128, 256, 512, 1024, 2048] {
        bench.cpu("burn", &format!("&n={n}"), b"");
    }
    for _ in 0..15 {
        bench.cpu("burn", "&n=256", b"");
    }
}

/// Each of `variants` with the bodies of `plan` (index into `SIZES`, times); a request that
/// didn't get through is recorded as such and sent once more. The names `put-js` wrote go to
/// `written`, to be read back.
fn ways(bench: &Bench, variants: &[&str], bodies: &[Vec<u8>], plan: Plan, written: &mut Vec<(usize, String)>) {
    for variant in variants {
        for &(size, times) in plan {
            for _ in 0..times {
                for _try in 0..2 {
                    let key = a_key();
                    let (status, _) = bench.cpu(variant, &format!("&key={key}"), &bodies[size]);
                    if status == 200 && *variant == "put-js" {
                        written.push((SIZES[size], key));
                    }
                    if status != 0 {
                        break;
                    }
                }
            }
        }
    }
}

/// The analytics' rows for the run, once they reach the last request sent (minutes late: more
/// than ten, once); whatever they hold after half an hour otherwise.
fn rows(account: &Account, script: &str, since: Timestamp, until: Timestamp, last: Timestamp) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(1800);
    let (since, until) = (since.to_string(), until.to_string());
    loop {
        let rows = match account.guarded.call(&Action::Invocations { script, since: &since, until: &until }) {
            Ok(answer) => {
                if let Some(errors) = answer.json["errors"].as_array().filter(|e| !e.is_empty()) {
                    panic!("the analytics refused: {errors:?}");
                }
                answer.json["data"]["viewer"]["accounts"][0]["workersInvocationsAdaptive"].as_array().cloned().unwrap_or_default()
            }
            Err(e) => {
                eprintln!("cpu: the analytics didn't answer ({e})");
                Vec::new()
            }
        };
        let counted: u64 = rows.iter().filter_map(|r| r["sum"]["requests"].as_u64()).sum();
        let reached = rows.iter().filter_map(|r| r["dimensions"]["datetime"].as_str()?.parse::<Timestamp>().ok()).max();
        eprintln!("cpu: the analytics hold {counted} invocation(s), up to {reached:?}");
        if reached.is_some_and(|r| r.as_second() >= last.as_second() - 1) || Instant::now() >= deadline {
            return rows;
        }
        std::thread::sleep(Duration::from_secs(30));
    }
}

/// Each sample's row: the one second-row within its time (a second's slack each side) whose
/// response size is the sample's tag; or, for an answer that isn't padded (the shipped routes,
/// a refusal), the one row within its time.
fn attribute(samples: &mut [Sample], rows: &[Value]) {
    let at = |r: &Value| r["dimensions"]["datetime"].as_str().and_then(|t| t.parse::<Timestamp>().ok()).map(|t| t.as_second());
    for sample in samples.iter_mut() {
        let (from, to) = (sample.start.as_second() - 1, sample.end.as_second() + 1);
        let within: Vec<&Value> = rows.iter().filter(|r| at(r).is_some_and(|t| (from..=to).contains(&t))).collect();
        let tagged: Vec<&Value> =
            within.iter().copied().filter(|r| r["max"]["responseBodySize"].as_u64() == Some(sample.tag as u64)).collect();
        sample.row = match (tagged.as_slice(), within.as_slice()) {
            ([one], _) | ([], [one]) => Some((*one).clone()),
            _ => None,
        };
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn report(samples: &[Sample], path: &std::path::Path) {
    let all: Vec<Value> = samples
        .iter()
        .map(|s| {
            json!({ "label": s.label, "size": s.size, "tag": s.tag, "start": s.start.to_string(), "end": s.end.to_string(),
                    "status": s.status, "said": s.said, "row": s.row })
        })
        .collect();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_string_pretty(&all).unwrap()).unwrap();
    let mut groups: BTreeMap<(String, usize), Vec<&Sample>> = BTreeMap::new();
    for s in samples {
        groups.entry((s.label.clone(), s.size)).or_default().push(s);
    }
    eprintln!("\n| Request | Body | n | CPU ms (median) | CPU ms (each) | wall ms (median) | outcome |");
    eprintln!("|---|---|---|---|---|---|---|");
    for ((label, size), group) in &groups {
        let cpu: Vec<f64> = group.iter().filter_map(|s| s.row.as_ref()?["max"]["cpuTime"].as_f64()).map(|us| us / 1000.0).collect();
        let mut wall: Vec<f64> =
            group.iter().filter_map(|s| s.row.as_ref()?["max"]["wallTime"].as_f64()).map(|us| us / 1000.0).collect();
        let outcomes: Vec<String> = group
            .iter()
            .map(|s| s.row.as_ref().and_then(|r| r["dimensions"]["status"].as_str()).unwrap_or("unmatched").to_owned())
            .collect();
        let each = cpu.iter().map(|c| format!("{c:.2}")).collect::<Vec<_>>().join(", ");
        eprintln!(
            "| {label} | {} | {} | {} | {each} | {} | {} |",
            size_name(*size),
            group.len(),
            if cpu.is_empty() { "-".into() } else { format!("{:.2}", median(&mut cpu.clone())) },
            if wall.is_empty() { "-".into() } else { format!("{:.0}", median(&mut wall)) },
            outcomes.join(", ")
        );
    }
}

/// Deploys the build with `features` for the run, runs `go` against it, reads the analytics
/// while the Worker is still there, and takes everything back whatever happened: the samples,
/// each with its row (also written to `target/pile-poc/<file>`). `None` without credentials.
fn on_a_real_worker(label: &str, features: &[&str], file: &str, go: impl FnOnce(&Bench, &Deployed)) -> Option<Vec<Sample>> {
    let credentials = match Credentials::load() {
        Ok(credentials) => credentials,
        Err(missing) => {
            eprintln!("{missing}");
            return None;
        }
    };
    let account = Account::new(Guarded::new(credentials));
    let phase0 = !features.is_empty();
    let deployed = match deploy::deploy(&account, phase0, || bundle::build(true, features)) {
        Ok(deployed) => deployed,
        Err(stopped) => panic!("the deploy stopped: {stopped}"),
    };
    eprintln!("{label}: {} up in {:.1} s, wasm {} bytes", deployed.name, deployed.took.as_secs_f64(), deployed.wasm_size);
    let since = Timestamp::now() - SignedDuration::from_secs(120);
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let bench = Bench {
        url: deployed.url.clone(),
        key: DeviceKey::generate().unwrap(),
        stranger_key: DeviceKey::generate().unwrap(),
        stranger: Cell::new(false),
        http: ureq::Agent::config_builder().http_status_as_error(false).tls_config(tls).build().into(),
        samples: RefCell::new(Vec::new()),
        last: RefCell::new(Instant::now()),
        next_tag: RefCell::new(0),
    };
    let ran = catch_unwind(AssertUnwindSafe(|| go(&bench, &deployed)));

    // Whatever happened: the analytics read while the Worker is there, then everything taken
    // back.
    let mut samples = bench.samples.take();
    let path = bundle::target().join("pile-poc").join(file);
    report(&samples, &path);
    let until = Timestamp::now() + SignedDuration::from_secs(30);
    let read = catch_unwind(AssertUnwindSafe(|| {
        let last = samples.iter().rev().find(|s| s.status != 0).map_or(until, |s| s.start);
        let rows = rows(&account, &deployed.name, since, until, last);
        attribute(&mut samples, &rows);
        report(&samples, &path);
        std::fs::write(path.with_extension("rows.json"), serde_json::to_string_pretty(&rows).unwrap()).unwrap();
    }));
    match deploy::undo(&account, &deployed.name) {
        Ok(undone) => eprintln!("{label}: {undone}"),
        Err(e) => eprintln!("{label}: undo refused: {e}"),
    }
    let left = (account.scripts().map(|s| s.contains(&deployed.name)), account.poc_buckets().map(|b| b.contains(&deployed.name)));
    eprintln!("{label}: afterwards the script is there: {:?}, the bucket: {:?}", left.0, left.1);
    for outcome in [ran, read] {
        if let Err(panic) = outcome {
            resume_unwind(panic);
        }
    }
    Some(samples)
}

#[test]
#[ignore = "needs a Cloudflare account: CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN, or ~/.config/pile-poc/cloudflare.env"]
fn cpu_per_request_on_a_real_worker() {
    on_a_real_worker("cpu", &["cpu"], "cpu-run.json", experiments);
}

/// A share's id: 26 characters of base32.
fn a_share() -> String {
    random::<26>().unwrap().iter().map(|b| b"abcdefghijklmnopqrstuvwxyz234567"[(b % 32) as usize] as char).collect()
}

/// Every kind of request the shipped Worker answers, as a device (or a shared page's reader)
/// sends it, once the isolate is warm.
fn shipped_kinds(bench: &Bench, run: &Deployed) {
    let mac = ServerStore::setup(&run.setup, bench.key.clone()).unwrap();
    // A new isolate's first request costs 12–32 ms (§3.1): not what's measured.
    for _ in 0..3 {
        let _ = mac.hello();
    }
    let sizes = [KIB, MIB, 8 * MIB];
    let bodies: Vec<Vec<u8>> = sizes.iter().map(|&s| bytes_of(s)).collect();
    for _ in 0..REPEATS {
        bench.shipped("hello", 0, || mac.hello().map(|h| h.build));
    }
    let mut chunks = Vec::new();
    for (size, body) in sizes.iter().zip(&bodies) {
        for _ in 0..REPEATS {
            let name = format!("c/{}", a_key());
            bench.shipped("put", *size, || mac.put_new(&name, body).map(|w| w.to_string()));
            chunks.push((*size, name));
        }
    }
    for (size, name) in &chunks {
        bench.shipped("get", *size, || mac.get(name).map(|b| format!("{} bytes", b.map_or(0, |b| b.len()))));
    }
    let prefix = format!("m/{}", a_key());
    for seq in 1..=REPEATS {
        let name = format!("{prefix}/{seq}");
        bench.shipped("manifest put", KIB, || mac.put_new(&name, &bodies[0]).map(|w| w.to_string()));
    }
    for seq in 1..REPEATS {
        let name = format!("{prefix}/{seq}");
        bench.shipped("manifest delete", 0, || mac.delete(&name).map(|()| "removed".into()));
    }
    for _ in 0..REPEATS {
        bench.shipped("list m/", 0, || mac.list("m/").map(|n| format!("{} names", n.len())));
        bench.shipped("list c/", 0, || mac.list("c/").map(|n| format!("{} names", n.len())));
        bench.shipped("devices", 0, || mac.devices().map(|d| format!("{} devices", d.devices.len())));
    }
    // A shared page: written, read by anyone, taken down.
    let share = a_share();
    let image = format!("p/{share}/{}.png", a_key());
    bench.shipped("share put", MIB, || mac.share_put(&image, &bodies[1]).map(|w| w.to_string()));
    for _ in 0..REPEATS {
        bench.shipped("share put", KIB, || mac.share_put(&format!("p/{share}/index.html"), &bodies[0]).map(|w| w.to_string()));
    }
    let page = mac.public_url(&share);
    let image_url = format!("{}/{image}", bench.url);
    for url in [&page, &image_url] {
        for _ in 0..REPEATS {
            bench.shipped("public get", if *url == page { KIB } else { MIB }, || {
                let mut r = bench.http.get(url.as_str()).call().map_err(std::io::Error::other)?;
                let status = r.status().as_u16();
                let read = r.body_mut().with_config().limit(16 << 20).read_to_vec().map_err(std::io::Error::other)?;
                if status != 200 {
                    return Err(std::io::Error::other(format!("{status}")));
                }
                Ok(format!("{} bytes", read.len()))
            });
        }
    }
    bench.shipped("unshare", 0, || mac.unshare(&share).map(|()| "taken down".into()));
}

#[test]
#[ignore = "needs a Cloudflare account: CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN, or ~/.config/pile-poc/cloudflare.env"]
fn the_shipped_requests_stay_under_half_the_cpu_budget() {
    let Some(samples) = on_a_real_worker("budget", &[], "budget-run.json", shipped_kinds) else {
        return;
    };
    // §7, item 2: each kind's median, warm, at each body size, under half the free plan's 10 ms.
    const BUDGET_MS: f64 = 5.0;
    let mut groups: BTreeMap<(String, usize), Vec<f64>> = BTreeMap::new();
    for s in &samples {
        assert_ne!(s.status, 0, "{} {} wasn't answered: {}", s.label, size_name(s.size), s.said);
        let cpu = s.row.as_ref().and_then(|r| r["max"]["cpuTime"].as_f64()).map(|us| us / 1000.0);
        groups.entry((s.label.clone(), s.size)).or_default().extend(cpu);
    }
    let mut over = Vec::new();
    for ((label, size), cpu) in &mut groups {
        assert!(!cpu.is_empty(), "no analytics row for {label} {}: the run can't say", size_name(*size));
        let median = median(cpu);
        eprintln!("budget: {label} {}: median {median:.2} ms", size_name(*size));
        if median >= BUDGET_MS {
            over.push(format!("{label} {} ({median:.2} ms)", size_name(*size)));
        }
    }
    assert!(over.is_empty(), "over half the CPU budget: {}", over.join(", "));
}
