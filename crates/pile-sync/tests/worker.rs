//! Phase 0 (`docs/research/sync-server.md` §9): pile's own server as a real Cloudflare Worker,
//! deployed for the run to a `pile-poc-*` Worker and bucket of its own and taken back at the
//! end whatever happens. `cargo test -p pile-sync --test worker -- --ignored --nocapture`,
//! with `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_API_TOKEN` in the environment or in
//! `~/.config/pile-poc/cloudflare.env` (what the token needs: `guard::PERMISSIONS`). Every
//! Cloudflare call goes through the deploy tool's guarded client, which refuses anything not
//! named `pile-poc-*` (`pile_server_worker::deploy::guard`).
//!
//! Each check writes what it found into the doc's "Phase 0 findings" (between its
//! `<!-- phase0:<check> -->` markers): the deploy, two devices travelling through it, R2's
//! write-once at the binding, the bucket lock at the binding, the CPU of a 32 MiB write (the
//! only one in the run), the doorbell on a hibernated socket, a removed device, the undo, and
//! what it all cost in Cloudflare API calls and Worker requests.

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use pile_protocol::api::Event;
use pile_protocol::device::DeviceKey;
use pile_protocol::{hex, random, request, sha256};
use pile_server_worker::deploy::guard::{Action, Credentials, Failure, Guarded};
use pile_server_worker::deploy::{self, Account, Deployed, bundle};
use pile_sync::server::{Doorbell, ServerStore};
use pile_sync::{Keys, Store};
use serde_json::Value;

/// Puts `finding` between the doc's markers for `check`, replacing what's there.
fn record(check: &str, finding: &str) {
    eprintln!("phase0 {check}: {finding}");
    let doc = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/research/sync-server.md");
    let Ok(text) = std::fs::read_to_string(&doc) else {
        eprintln!("phase0: {} isn't there to write in", doc.display());
        return;
    };
    let (open, close) = (format!("<!-- phase0:{check} -->"), format!("<!-- /phase0:{check} -->"));
    let (Some(start), Some(end)) = (text.find(&open), text.find(&close)) else {
        eprintln!("phase0: the doc has no {open} … {close}");
        return;
    };
    let when = jiff::Timestamp::now().strftime("%Y-%m-%d");
    let finding = format!("Run {when}: {}", finding.replace('\n', " "));
    let text = format!("{}{finding}{}", &text[..start + open.len()], &text[end..]);
    std::fs::write(&doc, text).unwrap();
}

/// The run: the account, the Worker, and what the suite sent it itself.
struct Run {
    account: Account,
    deployed: Deployed,
    /// Requests the suite sent the Worker directly (the phase 0 routes).
    sent: AtomicU64,
}

impl Run {
    fn bucket(&self) -> &str {
        &self.deployed.name
    }

    /// A phase 0 route, signed by `key`: its status and JSON.
    fn phase0(&self, key: &DeviceKey, method: &str, path: &str, body: &[u8]) -> (u16, Value) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let headers = request::sign(key, method, path, now, &random::<16>().unwrap(), &sha256(body));
        let http = test_agent();
        let url = format!("{}{path}", self.deployed.url);
        let mut request = match method {
            "PUT" => http.put(&url).header("Content-Type", "application/octet-stream"),
            "POST" => http.post(&url).header("Content-Type", "application/octet-stream"),
            "GET" => http.get(&url).force_send_body(),
            _ => http.delete(&url).force_send_body(),
        };
        for (name, value) in &headers {
            request = request.header(*name, value);
        }
        self.sent.fetch_add(1, Ordering::Relaxed);
        let mut response = request.send(body).unwrap();
        let status = response.status().as_u16();
        let json = response.body_mut().read_to_string().ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        (status, json)
    }

    /// Which instance of the pile's Durable Object answers now (it's made as the object is
    /// constructed, so an object evicted while it hibernated answers with another).
    fn instance(&self, key: &DeviceKey) -> String {
        let (status, said) = self.phase0(key, "GET", "/phase0/instance", b"");
        assert_eq!(status, 200, "{said}");
        said["instance"].as_str().unwrap().to_owned()
    }

    /// Every object's bytes, as the bucket holds them, read through Cloudflare's API (the
    /// bucket is the Worker's: no device has a key for it).
    fn seen(&self) -> Vec<Vec<u8>> {
        self.keys_under(None)
            .into_iter()
            .map(|key| self.account.guarded.call(&Action::GetObject { bucket: self.bucket(), key: &key }).unwrap().bytes)
            .collect()
    }

    fn keys_under(&self, prefix: Option<&str>) -> Vec<String> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let answer = self
                .account
                .guarded
                .call(&Action::ListObjects { bucket: self.bucket(), prefix, cursor: cursor.as_deref() })
                .unwrap();
            out.extend(answer.result().as_array().into_iter().flatten().filter_map(|o| o["key"].as_str().map(str::to_owned)));
            let more = answer.info()["is_truncated"].as_bool().unwrap_or(false);
            match answer.info()["cursor"].as_str().filter(|c| more && !c.is_empty()) {
                Some(next) => cursor = Some(next.to_owned()),
                None => return out,
            }
        }
    }
}

fn a_name(prefix: &str) -> String {
    format!("{prefix}/{}", hex(&random::<16>().unwrap()))
}

#[test]
#[ignore = "needs a Cloudflare account: CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN, or ~/.config/pile-poc/cloudflare.env"]
fn phase0_pile_s_server_as_a_real_worker() {
    let credentials = match Credentials::load() {
        Ok(credentials) => credentials,
        Err(missing) => {
            eprintln!("{missing}");
            return;
        }
    };
    let account = Account::new(Guarded::new(credentials));
    let deployed = match deploy::deploy(&account, true, || bundle::build(true, &["phase0"])) {
        Ok(deployed) => deployed,
        Err(stopped) => panic!("the deploy stopped: {stopped}"),
    };
    record(
        "deploy",
        &format!(
            "`{}` up and answering in {:.1} s (bundle built, bucket and Worker made, workers.dev on); wasm {} bytes, {} gzipped.",
            deployed.name,
            deployed.took.as_secs_f64(),
            deployed.wasm_size,
            deployed.wasm_gzip_size
        ),
    );
    let run = Run { account, deployed, sent: AtomicU64::new(0) };
    let mut stores: Vec<ServerStore> = Vec::new();
    let checked = catch_unwind(AssertUnwindSafe(|| checks(&run, &mut stores)));

    // Whatever happened: everything taken back, and checked gone.
    let name = run.deployed.name.clone();
    let finding = match deploy::undo(&run.account, &name) {
        Ok(undone) => {
            let scripts = run.account.scripts().map(|s| s.contains(&name));
            let buckets = run.account.poc_buckets().map(|b| b.contains(&name));
            let namespaces = run.account.namespaces().map(|n| n.iter().any(|(_, script)| *script == name));
            format!(
                "{undone} Afterwards the Worker is {}, the bucket {}, its Durable Object namespace {}.",
                gone(scripts),
                gone(buckets),
                gone(namespaces)
            )
        }
        Err(e) => format!("undo refused: {e}"),
    };
    record("undo", &finding);
    let requests: u64 = stores.iter().map(ServerStore::requests).sum::<u64>() + run.sent.load(Ordering::Relaxed) + run.account.worker_requests();
    record(
        "totals",
        &format!(
            "{} Cloudflare API calls (deploy, the suite's bucket reads and lock, undo); {requests} requests to the Worker \
             (devices' {}, the phase 0 routes' {}, the deploy's hello {}); one 32 MiB write.",
            run.account.guarded.calls(),
            stores.iter().map(ServerStore::requests).sum::<u64>(),
            run.sent.load(Ordering::Relaxed),
            run.account.worker_requests()
        ),
    );
    if let Err(panic) = checked {
        resume_unwind(panic);
    }
}

fn gone(there: Result<bool, Failure>) -> String {
    match there {
        Ok(false) => "gone".into(),
        Ok(true) => "STILL THERE".into(),
        Err(e) => format!("unknown ({e})"),
    }
}

fn checks(run: &Run, stores: &mut Vec<ServerStore>) {
    let master = random::<32>().unwrap();
    let keys = Keys::new(&master);
    let (mac_key, phone_key) = (DeviceKey::generate().unwrap(), DeviceKey::generate().unwrap());

    // Two devices: the first by the setup code the deploy printed, the second invited by it.
    let started = Instant::now();
    let mac = ServerStore::setup(&run.deployed.setup, mac_key.clone()).unwrap();
    stores.push(mac.clone());
    let phone = common::invited(&mac, "iPhone", phone_key.clone(), &master);
    stores.push(phone.clone());
    let joined = started.elapsed();
    let started = Instant::now();
    common::travels_between(&mac, &phone, &keys, || run.seen());
    record(
        "travel",
        &format!(
            "the Mac joined by the setup code and invited the iPhone in {:.1} s; the pile travelled both ways and merged in {:.1} s \
             (`common::travels_between`); the bucket, read through the API, holds nothing readable.",
            joined.as_secs_f64(),
            started.elapsed().as_secs_f64()
        ),
    );

    // R2's own write-once, at the binding: two puts at once, five times; then two devices
    // racing through the gate; then bytes that aren't the signed ones.
    let mut rounds = Vec::new();
    for _ in 0..5 {
        let (status, said) = run.phase0(&mac_key, "POST", &format!("/phase0/race/{}", a_name("probe")), b"");
        assert_eq!(status, 200, "{said}");
        let outcomes = [said["a"].as_str().unwrap_or_default().to_owned(), said["b"].as_str().unwrap_or_default().to_owned()];
        assert_eq!(outcomes.iter().filter(|o| *o == "written").count(), 1, "{said}");
        assert_eq!(outcomes.iter().filter(|o| *o == "taken").count(), 1, "{said}");
        rounds.push(outcomes.join("/"));
    }
    let name = a_name("probe");
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| mac.put_new(&name, b"from the mac").unwrap());
        let b = s.spawn(|| phone.put_new(&name, b"from the phone").unwrap());
        (a.join().unwrap(), b.join().unwrap())
    });
    assert!(a ^ b, "exactly one of two racing writes lands: {a} {b}");
    let path = format!("/v1/o/{}", a_name("probe"));
    let wrong = {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let headers = request::sign(&mac_key, "PUT", &path, now, &random::<16>().unwrap(), &sha256(b"the signed bytes"));
        let http = test_agent();
        let mut put = http.put(&format!("{}{path}", run.deployed.url)).header("If-None-Match", "*");
        for (name, value) in &headers {
            put = put.header(*name, value);
        }
        run.sent.fetch_add(1, Ordering::Relaxed);
        let mut response = put.send(&b"other bytes, same length"[..]).unwrap();
        (response.status().as_u16(), response.body_mut().read_to_string().unwrap_or_default())
    };
    record(
        "race",
        &format!(
            "5 rounds of two concurrent binding puts with `If-None-Match: *` (different bytes, one name): exactly one written each \
             time ({}). Two devices racing a write through the gate: one 201, one 412. A write whose bytes aren't the signed \
             SHA-256: HTTP {} `{}`.",
            rounds.join(", "),
            wrong.0,
            wrong.1.trim()
        ),
    );
    assert_eq!(wrong.0, 400, "R2's checksum refusal is told as the bytes not being the signed ones: {}", wrong.1);

    // The bucket lock, through the binding: a day's Age rule on c/, then the binding itself
    // asked, past the gate, to overwrite and to delete a chunk just written. A new rule may
    // take a moment to apply, so each try is on a chunk of its own: one that went isn't asked
    // again.
    run.account.guarded.call(&Action::SetLock { bucket: run.bucket(), rules: &deploy::day_lock() }).unwrap();
    let started = Instant::now();
    let mut tries = 0;
    let (overwritten, deleted) = loop {
        tries += 1;
        let chunk = a_name("c");
        assert!(mac.put_new(&chunk, b"a chunk, sealed as any").unwrap());
        let overwritten = run.phase0(&mac_key, "PUT", &format!("/phase0/bypass/{chunk}"), b"overwritten");
        let deleted = run.phase0(&mac_key, "DELETE", &format!("/phase0/bypass/{chunk}"), b"");
        if deleted.0 == 409 && overwritten.0 == 409 || started.elapsed() > Duration::from_secs(60) {
            break (overwritten, deleted);
        }
        std::thread::sleep(Duration::from_secs(5));
    };
    let outside = run.phase0(&mac_key, "PUT", &format!("/phase0/bypass/{}", a_name("probe")), b"unlocked");
    record(
        "lock",
        &format!(
            "with an Age rule of 86400 s on `c/`, a chunk just written through the gate, then asked of the binding itself: \
             overwrite HTTP {} {}, delete HTTP {} {} ({tries} tr{}, {:.0} s after the rule was set); a write outside `c/` through \
             the same route: HTTP {}.",
            overwritten.0,
            overwritten.1,
            deleted.0,
            deleted.1,
            if tries == 1 { "y" } else { "ies" },
            started.elapsed().as_secs_f64(),
            outside.0
        ),
    );
    assert_eq!((deleted.0, overwritten.0, outside.0), (409, 409, 201), "the lock holds at the binding, and only on c/");

    // One 32 MiB write through the Worker (to o/, outside the lock): its CPU, from the
    // analytics if the token may read them.
    let big: Vec<u8> = (0..32u32 << 20).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let name = a_name("o");
    let since = jiff::Timestamp::now() - jiff::SignedDuration::from_secs(5);
    let started = Instant::now();
    assert!(mac.put_new(&name, &big).unwrap(), "the 32 MiB write");
    let took = started.elapsed();
    let until = jiff::Timestamp::now() + jiff::SignedDuration::from_secs(5);
    let back = mac.get(&name).unwrap().unwrap();
    assert!(back == big, "read back whole");
    drop(back);
    let cpu = invocations_cpu(run, &since.to_string(), &until.to_string());
    record(
        "cpu",
        &format!(
            "a 32 MiB write through the Worker took {:.1} s and succeeded (no error 1102, the free plan's 10 ms CPU limit); {cpu}",
            took.as_secs_f64()
        ),
    );

    // The doorbell on a hibernated socket: the phone's socket idles, then the Mac publishes.
    let bell = Doorbell::open(&phone);
    let opened = Instant::now();
    while !bell.is_open() && opened.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(bell.is_open(), "the doorbell opened");
    while bell.wait(Duration::from_millis(10)).is_some() {}
    // Which instance holds the socket now, and which one rings after the idle: another means
    // the object was evicted meanwhile, its socket kept by the runtime (hibernation).
    let before = run.instance(&mac_key);
    const IDLE: Duration = Duration::from_secs(30);
    std::thread::sleep(IDLE);
    let binding = run.account.guarded.call(&Action::GetObject { bucket: run.bucket(), key: &format!("s/b/{}.json", mac.device()) }).unwrap();
    let prefix: Value = serde_json::from_slice(&binding.bytes).unwrap();
    let manifest = format!("{}99999999999", prefix["prefix"].as_str().unwrap());
    let rang = Instant::now();
    assert!(mac.put_new(&manifest, b"a manifest's place").unwrap());
    let heard = loop {
        match bell.wait(Duration::from_secs(10)) {
            Some(Event::Manifests { by, .. }) => break Some((rang.elapsed(), by)),
            Some(_) => continue,
            None => break None,
        }
    };
    let after = run.instance(&mac_key);
    let evicted = if before == after {
        format!("the same instance of the object ({before}) answered before and after, so it was kept in memory: this run doesn't show a hibernated one waking")
    } else {
        format!("another instance of the object rang ({before} before the idle, {after} after): it was evicted while it hibernated, and the socket stayed")
    };
    record(
        "bell",
        &match &heard {
            Some((took, by)) => format!(
                "the iPhone's socket idled {} s, then the Mac wrote a manifest: the iPhone heard `manifests` {:.0} ms after the \
                 write was sent (from {by}); {evicted}.",
                IDLE.as_secs(),
                took.as_secs_f64() * 1000.0
            ),
            None => format!(
                "the iPhone's socket idled {} s, then the Mac wrote a manifest: nothing was heard within 10 s; {evicted}.",
                IDLE.as_secs()
            ),
        },
    );
    assert!(heard.is_some_and(|(_, by)| by == mac.device().to_string()));

    // Removed: the phone's next request is refused, and its doorbell is hung up on.
    mac.remove(phone.device()).unwrap();
    let refused = phone.list("m/").unwrap_err();
    let hung_up = loop {
        match bell.wait(Duration::from_secs(10)) {
            Some(Event::Removed { device, .. }) => break device == phone.device().to_string(),
            Some(_) => continue,
            None => break false,
        }
    };
    std::thread::sleep(Duration::from_secs(1));
    record(
        "remove",
        &format!(
            "the Mac removed the iPhone; its next request: `{refused}` ({:?}); its doorbell {} told and {}.",
            refused.kind(),
            if hung_up { "was" } else { "WASN'T" },
            if bell.is_open() { "is STILL OPEN" } else { "closed" }
        ),
    );
    assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied, "{refused}");
    assert!(hung_up && !bell.is_open());
}

/// The Worker's invocations around the 32 MiB write, from GraphQL Analytics: a few minutes
/// late at best, so asked for up to three; or why not.
fn invocations_cpu(run: &Run, since: &str, until: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let asked = run.account.guarded.call(&Action::Invocations { script: &run.deployed.name, since, until });
        let answer = match asked {
            Ok(answer) => answer,
            Err(e) => return format!("the analytics didn't answer ({e})."),
        };
        if let Some(errors) = answer.json["errors"].as_array().filter(|e| !e.is_empty()) {
            let said: Vec<&str> = errors.iter().filter_map(|e| e["message"].as_str()).collect();
            return format!("the token may not read the analytics (`workersInvocationsAdaptive`: {}).", said.join("; "));
        }
        let rows = answer.json["data"]["viewer"]["accounts"][0]["workersInvocationsAdaptive"].as_array().cloned().unwrap_or_default();
        if !rows.is_empty() {
            let p99 = rows.iter().filter_map(|r| r["quantiles"]["cpuTimeP99"].as_f64()).fold(0.0, f64::max);
            let requests: u64 = rows.iter().filter_map(|r| r["sum"]["requests"].as_u64()).sum();
            return format!(
                "the analytics for the {requests} invocation(s) in the ±5 s around it: highest CPU p99 {:.2} ms.",
                p99 / 1000.0
            );
        }
        if Instant::now() >= deadline {
            return "the analytics had nothing for it within 3 minutes.".into();
        }
        std::thread::sleep(Duration::from_secs(20));
    }
}

/// The suite's own requests, over the system's TLS as pile's (`store::configured`): ureq's
/// default is rustls, which pile-sync doesn't build.
fn test_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    ureq::Agent::config_builder().http_status_as_error(false).tls_config(tls).build().into()
}
