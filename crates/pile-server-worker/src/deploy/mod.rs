//! Putting the Worker on Cloudflare for the proof of concept, and taking it away again
//! (`docs/research/sync-server.md` §5.1, §9 phase 0): `deploy`, `bucket`, `onto`, `undo`,
//! `cleanup`, `status`. Every call goes through `guard::Guarded`, which refuses anything not
//! named `pile-poc-*`; read its module doc first.
//!
//! A deploy makes, each step taken back if a later one fails:
//!
//! 1. nothing, if the account has no workers.dev subdomain: that's said, never made;
//! 2. a fresh name, `pile-poc-<8 lowercase letters and digits>`, free among the account's
//!    `pile-poc-*` buckets and its scripts; written to `target/pile-poc/last.json` (names only,
//!    never a secret) before anything is made, so `undo` finds it whatever happens next;
//! 3. the bucket, by that name;
//! 4. the bundle (`bundle::build`), and a setup invite for the first device, good for an hour;
//! 5. the script, by that name, unless one is there by then (none is ever uploaded over), and,
//!    for the Phase 0 suite's build, unless the bucket holds devices: bound to its bucket
//!    (`BUCKET`), its own Durable Object class (`DOORBELL`, `Doorbell`, SQLite-backed), the
//!    setup invite's verifier (`PILE_SETUP`, a secret the dashboard doesn't show) and its
//!    build (`PILE_BUILD`);
//! 6. its workers.dev route, on (the script's own flag);
//! 7. then it waits for `GET <url>/v1/hello` to answer.
//!
//! For rehearsing a move onto pile's server (`docs/research/migration.md`): `bucket` makes step
//! 3 alone (a bare `pile-poc-*` bucket, for a scratch pile to sync straight to first), and
//! `deploy_onto` puts a Worker of a fresh name in front of a `pile-poc-*` bucket that's there
//! and holds a pile, as the app does onto a person's bucket: no bucket made, nothing in it
//! written, no lock set; taken back, the Worker goes and the bucket stays.
//!
//! `undo` removes a name's script (its Durable Object namespace goes with it), checks the
//! namespace is gone, turns the bucket's lock rules off, removes its objects and the bucket,
//! and says what it couldn't (a Worker put onto another's bucket has no bucket of its name:
//! none is removed). `cleanup` does that for every `pile-poc-*` script and bucket the account
//! has, and nothing else.

pub mod bundle;
pub mod guard;

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use pile_protocol::invite::{self, Invite};
use pile_server::registry::Setup;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use bundle::Bundle;
use guard::{Action, Binding, Condition, Failure, Guarded, LockRule, PREFIX, Secret, Upload, is_poc};

/// The runtime's behaviour the Worker is written for: a fixed, recent date.
pub const COMPATIBILITY_DATE: &str = "2026-09-01";

/// How long a setup invite lasts: an hour, to scan it in.
pub const SETUP_LIFETIME: i64 = 3600;

/// Where a Worker answers.
#[derive(Clone, Debug)]
pub enum WorkersDev {
    /// `https://<name>.<subdomain>.workers.dev`.
    Cloudflare,
    /// Every Worker at this address (a test's stand-in).
    StandIn(String),
}

/// The account, and how to reach what's deployed on it.
#[derive(Debug)]
pub struct Account {
    pub guarded: Guarded,
    pub workers_dev: WorkersDev,
    /// What the last deploy made (`Record`).
    pub record: PathBuf,
    /// How long a new Worker may take to answer, and how often it's asked.
    pub ready_within: Duration,
    pub poll_every: Duration,
    worker_requests: AtomicU64,
}

impl Account {
    /// Cloudflare, with the record in the workspace's `target/pile-poc/last.json`.
    pub fn new(guarded: Guarded) -> Account {
        Account::with(guarded, WorkersDev::Cloudflare, bundle::target().join("pile-poc").join("last.json"))
    }

    pub fn with(guarded: Guarded, workers_dev: WorkersDev, record: PathBuf) -> Account {
        Account {
            guarded,
            workers_dev,
            record,
            ready_within: Duration::from_secs(60),
            poll_every: Duration::from_secs(2),
            worker_requests: AtomicU64::new(0),
        }
    }

    /// The Worker `name`'s address.
    pub fn url(&self, name: &str, subdomain: &str) -> String {
        match &self.workers_dev {
            WorkersDev::Cloudflare => format!("https://{name}.{subdomain}.workers.dev"),
            WorkersDev::StandIn(url) => url.clone(),
        }
    }

    /// Requests this tool sent to a Worker (not Cloudflare's API).
    pub fn worker_requests(&self) -> u64 {
        self.worker_requests.load(Ordering::Relaxed)
    }

    /// The account's workers.dev subdomain, if it has one.
    pub fn subdomain(&self) -> Result<Option<String>, Failure> {
        match self.guarded.call(&Action::ReadSubdomain) {
            Ok(answer) => Ok(answer.result()["subdomain"].as_str().filter(|s| !s.is_empty()).map(str::to_owned)),
            Err(Failure::Api { status: 404, .. }) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The account's `pile-poc-*` buckets.
    pub fn poc_buckets(&self) -> Result<Vec<String>, Failure> {
        let mut out = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let answer = self.guarded.call(&Action::ListBuckets { cursor: cursor.as_deref() })?;
            out.extend(
                answer.result()["buckets"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["name"].as_str())
                    // Cloudflare's filter is "contains"; only names that start so are ours.
                    .filter(|name| is_poc(name))
                    .map(str::to_owned),
            );
            match answer.info()["cursor"].as_str().filter(|c| !c.is_empty()) {
                Some(next) if cursor.as_deref() != Some(next) => cursor = Some(next.to_owned()),
                _ => return Ok(out),
            }
        }
    }

    /// The account's scripts, by name: all of them (to keep clear of their names), not just
    /// the POC's.
    pub fn scripts(&self) -> Result<Vec<String>, Failure> {
        let answer = self.guarded.call(&Action::ListScripts)?;
        Ok(answer.result().as_array().into_iter().flatten().filter_map(|s| s["id"].as_str().map(str::to_owned)).collect())
    }

    /// The account's Durable Object namespaces: (name, the script implementing it).
    pub fn namespaces(&self) -> Result<Vec<(String, String)>, Failure> {
        let mut out = Vec::new();
        for page in 1.. {
            let answer = self.guarded.call(&Action::ListNamespaces { page })?;
            let listed = answer.result().as_array().cloned().unwrap_or_default();
            out.extend(listed.iter().map(|n| {
                let field = |k: &str| n[k].as_str().unwrap_or_default().to_owned();
                (field("name"), field("script"))
            }));
            let pages = answer.info()["total_pages"].as_u64().unwrap_or(1);
            if listed.is_empty() || u64::from(page) >= pages {
                break;
            }
        }
        Ok(out)
    }
}

/// What the last deploy made: names only.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The script's, and the bucket's unless `onto` names another.
    pub name: String,
    pub url: String,
    pub phase0: bool,
    /// Unix seconds.
    pub made: i64,
    /// The bucket that was there which the Worker was put in front of (`deploy_onto`), never
    /// made or removed by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onto: Option<String>,
}

impl Record {
    pub fn read(account: &Account) -> Option<Record> {
        serde_json::from_slice(&std::fs::read(&account.record).ok()?).ok()
    }

    fn write(&self, account: &Account) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("{} can't be written ({e})", account.record.display());
        if let Some(dir) = account.record.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        std::fs::write(&account.record, serde_json::to_vec_pretty(self).expect("a record serializes")).map_err(fail)
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A Worker that's up.
#[derive(Debug)]
pub struct Deployed {
    pub name: String,
    pub url: String,
    /// The first device's code (`invite::SETUP`), for an hour.
    pub setup: Invite,
    pub wasm_size: usize,
    pub wasm_gzip_size: usize,
    pub took: Duration,
}

/// Why a deploy stopped, and what taking it back did.
#[derive(Debug)]
pub enum Stopped {
    /// The account has no workers.dev subdomain; nothing was made.
    NoSubdomain,
    /// Nothing was made: why.
    Before(String),
    /// Something was made, and `undone` says what taking it back did.
    Undone { failure: String, undone: Undone },
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stopped::NoSubdomain => write!(
                f,
                "This account has no workers.dev subdomain, and this tool never makes or changes one. Pick one \
                 in the dashboard (Workers & Pages → your subdomain), then deploy again. Nothing was made."
            ),
            Stopped::Before(failure) => write!(f, "{failure}. Nothing was made."),
            Stopped::Undone { failure, undone } => write!(f, "{failure}. Taking back what was made: {undone}"),
        }
    }
}

/// A fresh `pile-poc-*` name: free among the account's POC buckets and all its scripts.
fn fresh_name(account: &Account) -> Result<String, Failure> {
    let taken: BTreeSet<String> = account.poc_buckets()?.into_iter().chain(account.scripts()?).collect();
    const ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    loop {
        let mut bytes = [0u8; 8];
        getrandom::getrandom(&mut bytes).map_err(|e| Failure::Network(format!("no randomness: {e}")))?;
        let name: String = std::iter::once(PREFIX.to_owned())
            .chain(bytes.iter().map(|b| (ALPHABET[usize::from(*b) % ALPHABET.len()] as char).to_string()))
            .collect();
        if !taken.contains(&name) {
            return Ok(name);
        }
    }
}

/// Puts a new Worker up (see the module doc), building its bundle with `build` once its
/// bucket is made. `phase0` is the Phase 0 suite's alone (the `deploy` command never sets it):
/// that build answers routes past the gate, so it's refused onto a bucket that holds devices;
/// and no deploy uploads over a script that's there.
pub fn deploy(account: &Account, phase0: bool, build: impl FnOnce() -> Result<Bundle, String>) -> Result<Deployed, Stopped> {
    let started = Instant::now();
    let before = |e: Failure| Stopped::Before(e.to_string());
    let subdomain = account.subdomain().map_err(before)?.ok_or(Stopped::NoSubdomain)?;
    let name = fresh_name(account).map_err(before)?;
    let url = account.url(&name, &subdomain);
    Record { name: name.clone(), url: url.clone(), phase0, made: unix_now(), onto: None }.write(account).map_err(Stopped::Before)?;
    let mut made = Made::default();
    match make(account, &name, &url, None, phase0, build, &mut made) {
        Ok((setup, bundle)) => Ok(Deployed {
            name,
            url,
            setup,
            wasm_size: bundle.wasm_size,
            wasm_gzip_size: bundle.wasm_gzip_size,
            took: started.elapsed(),
        }),
        Err(failure) if !made.bucket => {
            let _ = std::fs::remove_file(&account.record);
            Err(Stopped::Before(failure))
        }
        Err(failure) => Err(Stopped::Undone { failure, undone: take_back(account, &name, made.script, true) }),
    }
}

/// A bare `pile-poc-*` bucket, nothing in front of it, for a scratch pile to sync straight to
/// first, as a pile does before it moves onto pile's server (`deploy_onto`). Recorded as the
/// last deploy, so `undo` with no name takes it back.
pub fn bucket(account: &Account) -> Result<String, Stopped> {
    let name = fresh_name(account).map_err(|e| Stopped::Before(e.to_string()))?;
    Record { name: name.clone(), url: String::new(), phase0: false, made: unix_now(), onto: None }.write(account).map_err(Stopped::Before)?;
    if let Err(e) = account.guarded.call(&Action::CreateBucket(&name)) {
        return Err(Stopped::Undone { failure: format!("making the bucket: {e}"), undone: take_back(account, &name, false, true) });
    }
    Ok(name)
}

/// Puts a new Worker, of a fresh `pile-poc-*` name, in front of the `pile-poc-*` bucket `onto`,
/// which is there and holds a pile: what the app does onto a person's bucket
/// (`pile_sync::cloudflare::Session::install_server_onto`). No bucket is made, nothing in it is
/// written by this, and no lock is set. On a failure, and on `undo <the Worker's name>`, the
/// Worker goes and the bucket stays.
pub fn deploy_onto(account: &Account, onto: &str, build: impl FnOnce() -> Result<Bundle, String>) -> Result<Deployed, Stopped> {
    let started = Instant::now();
    let before = |e: Failure| Stopped::Before(e.to_string());
    if !is_poc(onto) {
        return Err(Stopped::Before(format!("{onto:?} isn't one of this tool's buckets ({PREFIX}*)")));
    }
    account.guarded.call(&Action::ReadBucket(onto)).map_err(|e| Stopped::Before(format!("the bucket {onto}: {e}")))?;
    let held = account.guarded.call(&Action::ListObjects { bucket: onto, prefix: Some("m/"), cursor: None }).map_err(before)?;
    if held.result().as_array().is_none_or(|listed| listed.is_empty()) {
        return Err(Stopped::Before(format!("the bucket {onto} holds no pile (no manifests under m/)")));
    }
    let subdomain = account.subdomain().map_err(before)?.ok_or(Stopped::NoSubdomain)?;
    let name = loop {
        let name = fresh_name(account).map_err(before)?;
        if name != onto {
            break name;
        }
    };
    let url = account.url(&name, &subdomain);
    Record { name: name.clone(), url: url.clone(), phase0: false, made: unix_now(), onto: Some(onto.to_owned()) }
        .write(account)
        .map_err(Stopped::Before)?;
    let mut made = Made::default();
    match make(account, &name, &url, Some(onto), false, build, &mut made) {
        Ok((setup, bundle)) => Ok(Deployed {
            name,
            url,
            setup,
            wasm_size: bundle.wasm_size,
            wasm_gzip_size: bundle.wasm_gzip_size,
            took: started.elapsed(),
        }),
        Err(failure) if !made.script => {
            let _ = std::fs::remove_file(&account.record);
            Err(Stopped::Before(failure))
        }
        Err(failure) => Err(Stopped::Undone { failure, undone: take_back(account, &name, true, false) }),
    }
}

/// What a deploy has made so far (or may have: a call whose answer was lost counts).
#[derive(Default)]
struct Made {
    bucket: bool,
    script: bool,
}

fn make(
    account: &Account,
    name: &str,
    url: &str,
    onto: Option<&str>,
    phase0: bool,
    build: impl FnOnce() -> Result<Bundle, String>,
    made: &mut Made,
) -> Result<(Invite, Bundle), String> {
    let call = |action: &Action| account.guarded.call(action).map_err(|e| e.to_string());
    if onto.is_none() {
        // Counted as made before the answer: one that went through though its answer didn't
        // is taken back too.
        made.bucket = true;
        if let Err(e) = account.guarded.call(&Action::CreateBucket(name)) {
            made.bucket = false;
            return Err(format!("making the bucket: {e}"));
        }
    }
    let bucket = onto.unwrap_or(name);
    let bundle = build()?;
    // Never uploaded over a script that's there: the name was free when it was picked, but one
    // may have been made by then (another run, the dashboard), and it isn't this deploy's.
    let scripts = account.scripts().map_err(|e| format!("checking the name is still free: {e}"))?;
    if scripts.iter().any(|s| s == name) {
        return Err(format!("a Worker named {name} is there already; nothing is uploaded over it"));
    }
    // The phase 0 routes write to the bucket past the gate: never onto one that holds a pile's
    // devices (the server's notes, `s/`).
    if phase0 {
        let notes = account
            .guarded
            .call(&Action::ListObjects { bucket: name, prefix: Some("s/"), cursor: None })
            .map_err(|e| format!("checking the bucket holds no devices: {e}"))?;
        if notes.result().as_array().is_some_and(|listed| !listed.is_empty()) {
            return Err(format!("the bucket {name} holds a pile's devices: the phase 0 build isn't put in front of it"));
        }
    }
    let setup = Invite::generate(url, invite::SETUP).map_err(|e| e.to_string())?;
    let binding = Setup { id: setup.id, verifier: setup.verifier(), expires: unix_now() + SETUP_LIFETIME };
    let upload = Upload {
        main_module: "shim.js".into(),
        compatibility_date: COMPATIBILITY_DATE.into(),
        bindings: vec![
            Binding::R2 { name: "BUCKET".into(), bucket: bucket.into() },
            Binding::DurableObject { name: "DOORBELL".into(), class: "Doorbell".into() },
            // A secret, so the dashboard doesn't show it: only the verifier, but it's what a
            // setup code is checked against for its hour.
            Binding::SecretText { name: "PILE_SETUP".into(), text: Secret::new(binding.to_text()) },
            Binding::PlainText { name: "PILE_BUILD".into(), text: env!("CARGO_PKG_VERSION").into() },
        ],
        migration: Some(("v1".into(), vec!["Doorbell".into()])),
        modules: bundle.modules.clone(),
    };
    made.script = true;
    call(&Action::UploadScript { script: name, upload: &upload }).map_err(|e| format!("uploading the Worker: {e}"))?;
    call(&Action::EnableWorkersDev(name)).map_err(|e| format!("turning on its workers.dev address: {e}"))?;
    wait_ready(account, url)?;
    Ok((setup, bundle))
}

/// Asks `<url>/v1/hello` until it answers as pile's server does.
fn wait_ready(account: &Account, url: &str) -> Result<(), String> {
    let http = guard::agent();
    let deadline = Instant::now() + account.ready_within;
    let mut last;
    loop {
        account.worker_requests.fetch_add(1, Ordering::Relaxed);
        match http.get(&format!("{url}/v1/hello")).call() {
            Ok(mut response) if response.status() == 200 => {
                let hello = response.body_mut().read_to_vec().map_err(|e| e.to_string()).and_then(|bytes| {
                    serde_json::from_slice::<pile_protocol::api::Hello>(&bytes).map_err(|e| e.to_string())
                });
                match hello {
                    Ok(hello) if hello.bucket == "r2" => return Ok(()),
                    Ok(hello) => last = format!("it says its bucket is {:?}, not R2", hello.bucket),
                    Err(e) => last = format!("its hello doesn't read: {e}"),
                }
            }
            Ok(response) => last = format!("HTTP {}", response.status()),
            Err(e) => last = e.to_string(),
        }
        if Instant::now() >= deadline {
            return Err(format!("{url} didn't answer within {} s ({last})", account.ready_within.as_secs()));
        }
        std::thread::sleep(account.poll_every);
    }
}

/// What taking a name back did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Undone {
    pub name: String,
    pub removed: Vec<String>,
    /// What's still there, and why.
    pub left: Vec<String>,
}

impl fmt::Display for Undone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.removed.is_empty() {
            write!(f, "nothing of {} was there to remove", self.name)?;
        } else {
            write!(f, "removed {}", self.removed.join(", "))?;
        }
        if self.left.is_empty() {
            write!(f, "; nothing is left.")
        } else {
            write!(f, "; LEFT BEHIND (remove in the dashboard): {}.", self.left.join("; "))
        }
    }
}

/// Takes back the Worker and bucket `name` (see the module doc). Refused, with nothing sent,
/// for a name that isn't `pile-poc-*`.
pub fn undo(account: &Account, name: &str) -> Result<Undone, Failure> {
    if !is_poc(name) {
        return Err(Failure::Refused(format!("{name:?} isn't one of this tool's names ({PREFIX}*)")));
    }
    Ok(take_back(account, name, true, true))
}

fn take_back(account: &Account, name: &str, script: bool, bucket: bool) -> Undone {
    let mut undone = Undone { name: name.to_owned(), ..Undone::default() };
    if script {
        match account.guarded.call(&Action::DeleteScript(name)) {
            Ok(_) => undone.removed.push(format!("the Worker {name}")),
            Err(Failure::Api { status: 404, .. }) => {}
            Err(e) => undone.left.push(format!("the Worker {name} ({e})")),
        }
        match account.namespaces() {
            Ok(namespaces) => undone.left.extend(
                namespaces
                    .into_iter()
                    .filter(|(_, by)| by == name)
                    .map(|(namespace, _)| format!("the Durable Object namespace {namespace}")),
            ),
            Err(e) => undone.left.push(format!("maybe {name}'s Durable Object namespace (couldn't list them: {e})")),
        }
    }
    if bucket {
        empty_and_remove(account, name, &mut undone);
    }
    if undone.left.is_empty() && Record::read(account).is_some_and(|r| r.name == name) {
        let _ = std::fs::remove_file(&account.record);
    }
    undone
}

/// A lock rule as the API says it: its prefix and age, if it has one.
fn rules_of(lock: &Value) -> Vec<(String, Option<i64>)> {
    lock["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["enabled"].as_bool() != Some(false))
        .map(|r| (r["prefix"].as_str().unwrap_or_default().to_owned(), r["condition"]["maxAgeSeconds"].as_i64()))
        .collect()
}

/// Until when an object written at `uploaded` is held by `rules`, as people read it.
fn held_until(rules: &[(String, Option<i64>)], key: &str, uploaded: &str) -> Option<String> {
    let longest = rules.iter().filter(|(prefix, _)| key.starts_with(prefix.as_str())).map(|(_, age)| *age).max_by_key(|a| a.unwrap_or(i64::MAX))?;
    let Some(age) = longest else {
        return Some("locked with no end".into());
    };
    let until = uploaded.parse::<jiff::Timestamp>().ok()?.checked_add(jiff::SignedDuration::from_secs(age)).ok()?;
    Some(format!("locked until {until} (written {uploaded}, kept {age} s)"))
}

fn empty_and_remove(account: &Account, bucket: &str, undone: &mut Undone) {
    // The bucket itself says whether it's there: a lock read can 404 for a bucket with no
    // lock set, and that's no reason to leave it. Any other answer goes on: what can't be
    // removed after says so.
    if let Err(Failure::Api { status: 404, .. }) = account.guarded.call(&Action::ReadBucket(bucket)) {
        return;
    }
    // Rules that can't be read are turned off all the same.
    let rules = match account.guarded.call(&Action::ReadLock(bucket)) {
        Ok(answer) => Some(rules_of(answer.result())),
        Err(Failure::Api { status: 404, .. }) => Some(Vec::new()),
        Err(_) => None,
    };
    if rules.as_ref().is_none_or(|r| !r.is_empty()) {
        match account.guarded.call(&Action::SetLock { bucket, rules: &[] }) {
            Ok(_) => undone.removed.push(format!("the lock rules of {bucket}")),
            Err(e) => undone.left.push(format!("the lock rules of {bucket} ({e})")),
        }
    }
    let mut cursor: Option<String> = None;
    let mut objects = 0;
    loop {
        let listed = match account.guarded.call(&Action::ListObjects { bucket, prefix: None, cursor: cursor.as_deref() }) {
            Ok(answer) => answer,
            Err(e) => {
                undone.left.push(format!("the objects of {bucket} (couldn't list them: {e})"));
                break;
            }
        };
        for object in listed.result().as_array().into_iter().flatten() {
            let key = object["key"].as_str().unwrap_or_default();
            match account.guarded.call(&Action::DeleteObject { bucket, key }) {
                Ok(_) => objects += 1,
                Err(e) => {
                    let held = held_until(rules.as_deref().unwrap_or_default(), key, object["last_modified"].as_str().unwrap_or_default());
                    undone.left.push(format!("{bucket}/{key} ({e}{})", held.map(|h| format!("; {h}")).unwrap_or_default()));
                }
            }
        }
        let truncated = listed.info()["is_truncated"].as_bool().unwrap_or(false);
        match listed.info()["cursor"].as_str().filter(|c| !c.is_empty() && truncated) {
            Some(next) if cursor.as_deref() != Some(next) => cursor = Some(next.to_owned()),
            _ => break,
        }
    }
    if objects > 0 {
        undone.removed.push(format!("{objects} objects of {bucket}"));
    }
    match account.guarded.call(&Action::DeleteBucket(bucket)) {
        Ok(_) => undone.removed.push(format!("the bucket {bucket}")),
        Err(Failure::Api { status: 404, .. }) => {}
        Err(e) => undone.left.push(format!("the bucket {bucket} ({e})")),
    }
}

/// Takes back every `pile-poc-*` script and bucket the account has, and nothing else.
pub fn cleanup(account: &Account) -> Result<Vec<Undone>, Failure> {
    let scripts: BTreeSet<String> = account.scripts()?.into_iter().filter(|s| is_poc(s)).collect();
    let buckets: BTreeSet<String> = account.poc_buckets()?.into_iter().collect();
    Ok(scripts
        .union(&buckets)
        .map(|name| take_back(account, name, scripts.contains(name), buckets.contains(name)))
        .collect())
}

/// What the account has of the POC's.
#[derive(Debug)]
pub struct Status {
    pub subdomain: Option<String>,
    pub scripts: Vec<String>,
    pub buckets: Vec<String>,
    pub last: Option<Record>,
}

pub fn status(account: &Account) -> Result<Status, Failure> {
    Ok(Status {
        subdomain: account.subdomain()?,
        scripts: account.scripts()?.into_iter().filter(|s| is_poc(s)).collect(),
        buckets: account.poc_buckets()?,
        last: Record::read(account),
    })
}

/// The lock the Phase 0 suite puts on a POC bucket: chunks (`c/`) for a day.
pub fn day_lock() -> Vec<LockRule> {
    vec![LockRule { id: "pile-poc-chunks".into(), prefix: "c/".into(), condition: Condition::Age(guard::MAX_LOCK_AGE) }]
}
