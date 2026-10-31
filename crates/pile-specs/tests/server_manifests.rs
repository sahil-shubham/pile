//! `specs/server.qnt` `manifests` (S4, G5 on the server) against the real control plane and
//! gateway, as the model's `stepReplay` drives them: the writer's change begun (the writing
//! request's own `Control::auth`, its `begin`), the bucket's part (straight from the Worker, so
//! written to the bucket here), its end (`manifests_changed`) arrived or lost, time passing
//! (past the grace: `finish_stale`, on any request; and past `BUCKET_CHECK`, so the next listing
//! that would answer 304 looks at the bucket), the Durable Object reset and started again with
//! its stored pending changes (`restore_pending`), a device on a bucket connection writing and
//! removing manifests straight in the bucket, and readers listing `m/` with their ETag as
//! `ServerStore` does.

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use pile_protocol::sha256;
use pile_server::control::{BUCKET_CHECK, Change, PENDING_GRACE, Pending};
use pile_server::{Bucket, Control, Put};
use pile_specs::itf::{Step, load, numbered, pick_bool, trace};
use pile_specs::server::Pile;
use serde::Deserialize;

/// The writer's prefix (`m/<32 hex>/`): A's, bound at its first manifest.
const H: &str = "0123456789abcdef0123456789abcdef";
/// The outside writer's (a device on a bucket connection), and its first manifest's number in
/// the model (`OUTSIDE_NAMES`).
const H_OUTSIDE: &str = "fedcba9876543210fedcba9876543210";
const OUTSIDE_FIRST: i64 = 10;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ModelChange {
    n: i64,
    rm: bool,
}

#[derive(Deserialize, Debug)]
struct Listed {
    device: String,
    #[serde(rename = "notModified")]
    not_modified: bool,
}

#[derive(Deserialize, Debug)]
struct State {
    bucket: BTreeSet<i64>,
    live: bool,
    pending: BTreeSet<ModelChange>,
    stored: BTreeSet<ModelChange>,
    wch: ModelChange,
    seen: BTreeMap<String, BTreeSet<i64>>,
    listed: Listed,
}

struct Real {
    pile: Pile,
    /// Each reader's ETag, as `ServerStore` keeps it between syncs.
    etag: BTreeMap<String, String>,
    seen: BTreeMap<String, BTreeSet<i64>>,
    /// The Durable Object's stored pending changes (`keep`: `LocalControl::pending`, stored).
    stored: Vec<Pending>,
    last_list: Option<(String, u16)>,
    /// The ETag the writer's last manifest write was told, for its end.
    written: Option<String>,
    outside_writes: i64,
}

fn name(n: i64) -> String {
    let prefix = if n >= OUTSIDE_FIRST { H_OUTSIDE } else { H };
    format!("m/{prefix}/{n:012}")
}

fn number(name: &str) -> i64 {
    name.rsplit('/').next().unwrap().parse().unwrap()
}

fn changes(pending: &[Pending]) -> BTreeSet<ModelChange> {
    pending.iter().map(|p| ModelChange { n: number(&p.name), rm: p.change == Change::Removal }).collect()
}

impl Real {
    fn new() -> Real {
        Real {
            pile: Pile::new(),
            etag: BTreeMap::new(),
            seen: BTreeMap::new(),
            stored: Vec::new(),
            last_list: None,
            written: None,
            outside_writes: 0,
        }
    }

    /// A reader's listing of `m/`, as `ServerStore` asks it: the status.
    fn list(&mut self, d: &str) -> u16 {
        let etag = self.etag.get(d).cloned();
        let extra: Vec<(&str, &str)> = etag.iter().map(|e| ("If-None-Match", e.as_str())).collect();
        let answer = self.pile.send(d, "GET", "/v1/list?prefix=m/", b"", &extra);
        if answer.status == 200 {
            let page: pile_protocol::api::ListPage = serde_json::from_slice(&answer.body).unwrap();
            let names = page.names.iter().map(|l| number(&l.name)).collect();
            self.seen.insert(d.to_owned(), names);
            self.etag.insert(d.to_owned(), answer.header("ETag").unwrap().to_owned());
        }
        answer.status
    }

    fn keep(&mut self) {
        self.stored = self.pile.control().pending();
    }

    /// Does `step` to the real code; `wch` is the writer's change before it.
    fn step(&mut self, step: &Step<State>, wch: ModelChange) {
        let p = &step.picks;
        let a = self.pile.id("A");
        let now = self.pile.now;
        self.last_list = None;
        match step.action.as_str() {
            "init" | "pick" | "abandon" => {}
            "begin" => {
                let change = if wch.rm { Change::Removal } else { Change::Write };
                self.pile.begin("A", &name(wch.n), change);
                if pick_bool(p, "kept") {
                    self.keep();
                }
            }
            "bucketPart" => {
                // As the Worker's put or delete: what its write was told is what its end says.
                self.written = None;
                if wch.rm {
                    block_on(self.pile.bucket.delete(&name(wch.n))).unwrap();
                } else {
                    let put = block_on(self.pile.bucket.put_new(&name(wch.n), b"manifest".to_vec(), 8, sha256(b"manifest")));
                    let Ok(Put::Written { etag }) = put else { panic!("a new manifest's name is free: {put:?}") };
                    self.written = Some(etag);
                }
            }
            "finish" => {
                if pick_bool(p, "arrives") {
                    let written = if wch.rm { None } else { self.written.clone() };
                    block_on(self.pile.control().manifests_changed(a, &name(wch.n), written.as_deref(), now));
                    if pick_bool(p, "kept") {
                        self.keep();
                    }
                }
                // else: the end never came (a client hanging up, the Worker out of time).
            }
            "finishStale" => {
                // Past the grace and past BUCKET_CHECK; any request finishes what the bucket
                // shows done, and the next listing that would answer 304 looks at the bucket.
                self.pile.now += PENDING_GRACE.max(BUCKET_CHECK) + 1;
                assert_eq!(self.pile.send("A", "GET", "/v1/devices", b"", &[]).status, 200);
                if pick_bool(p, "kept") {
                    self.keep();
                }
            }
            "outsideWrite" => {
                // A device on a bucket connection: straight to the bucket, the server not told.
                let n = OUTSIDE_FIRST + self.outside_writes;
                self.outside_writes += 1;
                assert!(self.pile.land(&name(n), b"written straight to the bucket".to_vec()), "a new manifest's name is free");
            }
            "outsideRemove" => {
                let n = pile_specs::itf::pick_int(p, "n");
                block_on(self.pile.bucket.delete(&name(n))).unwrap();
            }
            "reset" => self.pile.server = None,
            "load" => self.pile.start(Vec::new(), self.stored.clone()),
            "listNow" => {
                let d = pick_str(p);
                let status = self.list(&d);
                self.last_list = Some((d, status));
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
        // The clock moves only as time passes in the model (`finishStale`): a run of ordinary
        // steps never reaches a grace or a look by itself.
    }

    /// Whether the real system is in the model's state; the first difference, if not.
    fn differs(&self, state: &State) -> Option<String> {
        let bucket: BTreeSet<i64> = self.pile.names("m/").iter().map(|n| number(n)).collect();
        if bucket != state.bucket {
            return Some(format!("the bucket's m/: real {bucket:?}, model {:?}", state.bucket));
        }
        if self.pile.server.is_some() != state.live {
            return Some("running".into());
        }
        if let Some(server) = &self.pile.server {
            let pending = changes(&server.control.pending());
            if pending != state.pending {
                return Some(format!("pending: real {pending:?}, model {:?}", state.pending));
            }
        }
        if changes(&self.stored) != state.stored {
            return Some(format!("stored: real {:?}, model {:?}", changes(&self.stored), state.stored));
        }
        for (d, model) in &state.seen {
            let real = self.seen.get(d).cloned().unwrap_or_default();
            if &real != model {
                return Some(format!("what {d} has listed: real {real:?}, model {model:?}"));
            }
        }
        if let Some((d, status)) = &self.last_list {
            let model = (&state.listed.device, state.listed.not_modified);
            if (d, *status == 304) != model {
                return Some(format!("{d}'s listing: real {status}, model {model:?}"));
            }
        }
        None
    }
}

fn pick_str(p: &BTreeMap<String, serde_json::Value>) -> String {
    pile_specs::itf::pick_str(p, "d").to_owned()
}

/// Replays `steps`; the first step where the real code isn't in the model's state, if any.
fn replay(real: &mut Real, steps: &[Step<State>]) -> Option<(usize, String, String)> {
    for (i, step) in steps.iter().enumerate() {
        real.step(step, if i == 0 { step.state.wch } else { steps[i - 1].state.wch });
        if let Some(diff) = real.differs(&step.state) {
            return Some((i, step.action.clone(), diff));
        }
    }
    None
}

/// Random traces of the design as built (`manifestsBuilt`, `stepReplay`): the real code
/// agrees with the model at every step of every one.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "manifests-built");
    for path in &random {
        let steps = load::<State>(path);
        if let Some((i, action, diff)) = replay(&mut Real::new(), &steps) {
            panic!("{}: step {i} ({action}): {diff}", path.display());
        }
    }
    eprintln!("{} traces of manifestsBuilt replayed", random.len());
}

/// Replays a counterexample to NotStuck (an older or seeded design's) on the real code: where
/// the real code first parts from the model, if it does. Then the trace is finished on the
/// real code, time passes (past the grace and `BUCKET_CHECK`), and each reader the model left
/// stuck lists: it must list the bucket as it is.
fn strands_nobody(trace_name: &str) -> Option<(usize, String, String)> {
    let steps = load::<State>(&trace("server", trace_name));
    let mut real = Real::new();
    let parted = replay(&mut real, &steps);
    let from = parted.as_ref().map_or(steps.len(), |(i, _, _)| i + 1);
    for j in from..steps.len() {
        real.step(&steps[j], steps[j - 1].state.wch);
    }
    if real.pile.server.is_none() {
        let stored = real.stored.clone();
        real.pile.start(Vec::new(), stored);
    }
    let last = &steps.last().unwrap().state;
    let bucket: BTreeSet<i64> = real.pile.names("m/").iter().map(|n| number(n)).collect();
    let stuck: Vec<String> = last.seen.iter().filter(|(_, s)| **s != last.bucket).map(|(d, _)| d.clone()).collect();
    assert!(!stuck.is_empty(), "{trace_name}: the model leaves a reader stuck");
    for d in &stuck {
        real.pile.now += PENDING_GRACE.max(BUCKET_CHECK) + 1;
        let status = real.list(d);
        assert_eq!(real.seen.get(d), Some(&bucket), "{trace_name}: {d} lists the bucket as it is (status {status})");
    }
    parted
}

/// The design before 2b9773f (`manifestsBeforeFix`): its counterexample to NotStuck strands a
/// reader on 304 with the bucket changed. The real code can't follow it: it parts from the
/// model where the model finished a change the bucket didn't show done (on time alone, or at
/// a new instance's start), keeping it pending instead; and the stranded reader's next
/// listing shows the bucket as it is.
#[test]
fn the_design_before_the_fix_strands_a_reader_and_the_real_code_does_not() {
    let (i, action, diff) = strands_nobody("manifests-before-fix").expect("the real code parts from the old design's model");
    assert!(action == "finishStale" || action == "load", "step {i} ({action}): {diff}");
    assert!(diff.starts_with("pending"), "step {i} ({action}): {diff}");
    eprintln!("parts at step {i} ({action}): {diff}");
}

/// The design before the look (`manifestsNoLook`, what the migration rehearsal found): its
/// counterexample strands a reader on 304 after a device on a bucket connection wrote straight
/// to the bucket. The real code follows the model until a look is due and the model answers
/// 304 where it lists; the stranded reader's next listing then shows the bucket as it is.
#[test]
fn writing_straight_to_the_bucket_strands_no_reader_of_the_real_code() {
    if let Some((i, action, diff)) = strands_nobody("manifests-no-look") {
        assert_eq!(action, "listNow", "step {i}: {diff}");
        eprintln!("parts at step {i} ({action}): {diff}");
    }
}

/// The seeded design (`manifestsListingTeaches`): a whole listing taken as known, the
/// generation unmoved, strands the reader that listed before an outside write at the same
/// generation. The real code learns only from its own looks and changes, each moving the
/// generation: it parts from the model where the model answers that reader 304.
#[test]
fn a_listing_never_teaches_the_real_code_what_the_bucket_holds() {
    if let Some((i, action, diff)) = strands_nobody("manifests-listing-teaches") {
        assert_eq!(action, "listNow", "step {i}: {diff}");
        eprintln!("parts at step {i} ({action}): {diff}");
    }
}
