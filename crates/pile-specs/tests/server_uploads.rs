//! `specs/server.qnt` `uploads` (S5) against the real gateway and control plane, as the model
//! drives them: device "A" signs a slow chunk (1,920,000 bytes, so its window is 240 s, the
//! model's 4 ticks of 60 s), a manifest and the manifest's removal, each sent when the model
//! sends it and delivered when the model says it arrives: its own copy, or the adversary's copy
//! of any request A ever signed, sent again at any time. The Durable Object is evicted (its
//! nonces stored before every answer, as `doorbell.rs` stores them) and woken by the next
//! request (`LocalControl::resume_replay`); "B" removes A. After every step the bucket, and
//! every answer, are the model's.

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use pile_protocol::replay::Entry;
use pile_server::Request;
use pile_specs::itf::{Step, load, numbered, pick_int, pick_str, trace};
use pile_specs::server::{Answer, Pile};
use serde::Deserialize;

/// A's manifest prefix, bound at its first manifest.
const H: &str = "0123456789abcdef0123456789abcdef";
/// A tick of the model.
const TICK: i64 = 60;
/// The chunk's length: its window is SKEW + 1,920,000 ÷ 16,000 = 240 s, the model's 4 ticks.
const CHUNK: usize = 1_920_000;
const PROGRAM: [&str; 3] = ["chunk", "put", "del"];

#[derive(Deserialize, Debug, Clone)]
struct Rec {
    signed: bool,
}

#[derive(Deserialize, Debug, Clone)]
struct Ans {
    kind: String,
    own: bool,
    again: bool,
    status: String,
}

#[derive(Deserialize, Debug)]
struct State {
    reqs: BTreeMap<String, Vec<Rec>>,
    stage: i64,
    att: i64,
    chunk: bool,
    manifest: bool,
    live: bool,
    removed: bool,
    last: Ans,
}

fn manifest() -> String {
    format!("m/{H}/000000000001")
}

struct Real {
    pile: Pile,
    /// What the Durable Object's storage holds: every nonce kept, and the lowest floor.
    stored: Vec<Entry>,
    floor: i64,
    /// Every request A signed, as the adversary has them.
    signed: BTreeMap<(String, i64), Request<Vec<u8>>>,
    /// The latest answer: its kind and what it was, in the model's words.
    last: Option<(String, String)>,
}

/// An answer in the model's words.
fn status(a: &Answer) -> String {
    match a.status {
        201 => "written".into(),
        412 => "taken".into(),
        204 => "deleted".into(),
        _ => a.code().unwrap_or_else(|| format!("status {}", a.status)),
    }
}

impl Real {
    fn new() -> Real {
        let mut real = Real { pile: Pile::new(), stored: Vec::new(), floor: i64::MAX, signed: BTreeMap::new(), last: None };
        // As the Durable Object starts: nothing stored yet, the floor of its start.
        let start = real.pile.now - pile_protocol::replay::GRACE;
        block_on(real.pile.control().resume_replay(start, &[]));
        real.keep();
        real
    }

    /// The object stores what it kept before it answers (`doorbell.rs` `keep_nonces`).
    fn keep(&mut self) {
        if self.pile.server.is_some() {
            let (floor, fresh) = block_on(self.pile.control().unstored());
            self.stored.extend(fresh);
            self.floor = self.floor.min(floor);
        }
    }

    /// A request finding no object running wakes one, which takes the stored nonces back.
    fn wake(&mut self) {
        if self.pile.server.is_none() {
            self.pile.start(Vec::new(), Vec::new());
            block_on(self.pile.control().resume_replay(self.floor, &self.stored));
        }
    }

    fn sign(&mut self, kind: &str, n: i64) {
        let request = match kind {
            "chunk" => self.pile.sign("A", "PUT", &format!("/v1/o/c/{H}"), &vec![0x5a; CHUNK], &[("If-None-Match", "*")]),
            "put" => self.pile.sign("A", "PUT", &format!("/v1/o/{}", manifest()), b"manifest", &[("If-None-Match", "*")]),
            _ => self.pile.sign("A", "DELETE", &format!("/v1/o/{}", manifest()), b"", &[]),
        };
        self.signed.insert((kind.to_owned(), n), request);
    }

    fn step(&mut self, step: &Step<State>, before: Option<&State>) {
        let p = &step.picks;
        self.last = None;
        match step.action.as_str() {
            "init" => {}
            "send" => {
                let before = before.expect("a step before");
                self.sign(PROGRAM[before.stage as usize], before.att);
            }
            "arrive" => {
                let (kind, n) = (pick_str(p, "k").to_owned(), pick_int(p, "n"));
                self.wake();
                let r = &self.signed[&(kind.clone(), n)];
                let request = Request { method: r.method.clone(), target: r.target.clone(), headers: r.headers.clone(), body: r.body.clone() };
                let answer = self.pile.deliver(request);
                self.keep();
                self.last = Some((kind, status(&answer)));
            }
            "tick" => self.pile.now += TICK,
            "evict" => {
                self.keep();
                self.pile.server = None;
            }
            "remove" => {
                self.wake();
                let a = self.pile.id("A");
                assert_eq!(self.pile.send("B", "POST", &format!("/v1/devices/{a}/remove"), b"", &[]).status, 200);
                self.keep();
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
    }

    /// Whether the real system is in the model's state; the first difference, if not.
    fn differs(&self, state: &State) -> Option<String> {
        let names: BTreeSet<String> = self.pile.names("").into_iter().collect();
        let chunk = names.contains(&format!("c/{H}"));
        if chunk != state.chunk {
            return Some(format!("the chunk: real {chunk}, model {}", state.chunk));
        }
        let manifest = names.contains(&manifest());
        if manifest != state.manifest {
            return Some(format!("the manifest: real {manifest}, model {}", state.manifest));
        }
        if let Some((kind, real)) = &self.last
            && (kind, real) != (&state.last.kind, &state.last.status)
        {
            return Some(format!(
                "{kind} (own {}, sent before {}): real {real}, model {}",
                state.last.own, state.last.again, state.last.status
            ));
        }
        // The model's request records are what the real requests are.
        for (kind, recs) in &state.reqs {
            for (n, rec) in recs.iter().enumerate() {
                if rec.signed != self.signed.contains_key(&(kind.clone(), n as i64)) {
                    return Some(format!("{kind} {n} signed: model {}", rec.signed));
                }
            }
        }
        let _ = (state.live, state.removed);
        None
    }
}

/// Replays `steps`; the first step where the real code isn't in the model's state, if any.
fn replay(real: &mut Real, steps: &[Step<State>]) -> Option<(usize, String, String)> {
    for (i, step) in steps.iter().enumerate() {
        real.step(step, i.checked_sub(1).map(|j| &steps[j].state));
        if let Some(diff) = real.differs(&step.state) {
            return Some((i, step.action.clone(), diff));
        }
    }
    None
}

/// Random traces of the design as built (`uploadsBuilt`): the real code agrees with the model
/// at every step of every one, slow chunks landing and replays changing nothing.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "uploads-built");
    let mut answers = BTreeMap::<String, usize>::new();
    for path in &random {
        let steps = load::<State>(path);
        if let Some((i, action, diff)) = replay(&mut Real::new(), &steps) {
            panic!("{}: step {i} ({action}): {diff}", path.display());
        }
        for s in &steps {
            if s.action == "arrive" {
                *answers.entry(format!("{} {}{}", s.state.last.kind, if s.state.last.again { "again " } else { "" }, s.state.last.status)).or_default() += 1;
            }
        }
    }
    eprintln!("{} traces of uploadsBuilt replayed; answers: {answers:?}", random.len());
}

/// The wake floor (`uploadsWakeFloor`): the model refuses the device's own request, signed
/// before the object woke and inside its window, as stale. The real code parts from it there:
/// it takes the request.
#[test]
fn the_wake_floors_refusal_is_not_the_real_codes() {
    let steps = load::<State>(&trace("server", "uploads-wake-floor"));
    let mut real = Real::new();
    let (i, action, diff) = replay(&mut real, &steps).expect("the real code parts from the floor's model");
    assert_eq!(action, "arrive", "step {i}: {diff}");
    // Where the model refuses a request for the floor, the real code doesn't: it takes it (or,
    // for the adversary's copy of one taken already, knows it as a replay).
    assert_eq!(steps[i].state.last.status, "stale", "step {i}: {diff}");
    let (_, real_status) = real.last.clone().unwrap();
    assert_ne!(real_status, "stale", "step {i}: {diff}");
    // The trace ends at the floor's violation: the device's own fresh request refused.
    let last = &steps.last().unwrap().state.last;
    assert!(last.own && !last.again && last.status == "stale");
}

/// A larger grace instead of stored nonces (`uploadsLargeGrace`): the model takes a request sent
/// again after a wake and brings a removed manifest back. The real code parts from it there:
/// the woken object knows the nonce, and refuses it.
#[test]
fn a_replay_across_a_wake_is_refused_by_the_real_code() {
    let steps = load::<State>(&trace("server", "uploads-large-grace"));
    let mut real = Real::new();
    let (i, action, diff) = replay(&mut real, &steps).expect("the real code parts from the larger grace's model");
    assert_eq!(action, "arrive", "step {i}: {diff}");
    assert!(steps[i].state.last.again, "step {i}: {diff}");
    assert_eq!(real.last.clone().map(|(_, s)| s).as_deref(), Some("replayed"), "step {i}: {diff}");
    eprintln!("parts at step {i}: {diff}");
}
