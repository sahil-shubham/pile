//! `specs/server.qnt` `registry` (S1) against the real device list: a removal through
//! `Gateway`/`LocalControl`/`Registry::remove`, the Durable Object's copy (`keep`: the control
//! plane's notes, stored), resets, a removal cut with its bucket write on its way and landing
//! later, a fresh instance's load (`LocalControl::load_reconciled`), and requests let in or
//! refused, compared with the model after every step.

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use pile_server::{Gateway, LocalControl, Registry, Silent};
use pile_specs::itf::{Step, load, numbered, pick_bool, pick_str, trace};
use pile_specs::server::Pile;
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Note {
    kind: String,
    device: String,
}

#[derive(Deserialize, Debug)]
struct Auth {
    device: String,
    granted: bool,
}

#[derive(Deserialize, Debug)]
struct State {
    r2: BTreeSet<Note>,
    copy: BTreeSet<Note>,
    live: bool,
    mem: BTreeSet<Note>,
    acked: BTreeSet<String>,
    #[serde(rename = "lastAuth")]
    last_auth: Auth,
    late: BTreeSet<Note>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Design {
    /// Before the review (`registryOld`): acknowledged even when the copy failed; a fresh
    /// instance loads its copy whenever it isn't empty. That code is gone, so its load is
    /// written out here over the real `Registry::from_notes`.
    Old,
    /// As built (`registryBuilt`).
    Built,
}

const DEVICES: [&str; 3] = ["A", "B", "C"];

/// The real system beside the model: the pile, the Durable Object's stored copy, which
/// removals were acknowledged, the writes on their way from instances gone.
struct Real {
    pile: Pile,
    ids: BTreeMap<&'static str, String>,
    copy: BTreeMap<String, Vec<u8>>,
    answered: Option<(String, u16)>,
    acked: BTreeSet<String>,
    last_auth: Option<(String, bool)>,
    late: BTreeMap<String, Vec<u8>>,
}

impl Real {
    fn new() -> Real {
        let mut pile = Pile::new();
        let ids = DEVICES.into_iter().map(|d| (d, pile.id(d).to_string())).collect();
        let copy = block_on(pile.control().notes()).into_iter().collect();
        Real { pile, ids, copy, answered: None, acked: BTreeSet::new(), last_auth: None, late: BTreeMap::new() }
    }

    fn removal_name(&self, device: &str) -> String {
        format!("s/r/{}.json", self.ids[device])
    }

    /// The model's notes about removals, as the real names in `s/r/`.
    fn removals<'a>(&self, notes: impl IntoIterator<Item = &'a Note>) -> BTreeSet<String> {
        notes.into_iter().filter(|n| n.kind == "rm").map(|n| self.removal_name(&n.device)).collect()
    }

    fn remove(&mut self, by: &str, target: &str) -> u16 {
        let path = format!("/v1/devices/{}/remove", self.ids[target]);
        self.pile.send(by, "POST", &path, b"", &[]).status
    }

    fn step(&mut self, design: Design, step: &Step<State>) {
        self.last_auth = None;
        let p = &step.picks;
        match step.action.as_str() {
            "init" => {}
            "removeWrite" => {
                let (by, target) = (pick_str(p, "by"), pick_str(p, "target"));
                let status = self.remove(by, target);
                self.answered = Some((target.to_owned(), status));
            }
            "removeCut" => {
                let (by, target) = (pick_str(p, "by").to_owned(), pick_str(p, "target").to_owned());
                let held = self.pile.cut(|pile| {
                    let path = format!("/v1/devices/{}/remove", pile.id(&target));
                    assert_ne!(pile.send(&by, "POST", &path, b"", &[]).status, 200, "a cut request isn't answered");
                });
                self.answered = None;
                self.late.extend(held);
            }
            "lateLands" => {
                let name = self.removal_name(pick_str(p, "d"));
                let bytes = self.late.remove(&name).expect("a write on its way");
                self.pile.land(&name, bytes);
            }
            "answer" => {
                let (target, status) = self.answered.take().expect("a removal in flight");
                assert_eq!(status, 200, "the control plane took the removal");
                let copied = pick_bool(p, "copied");
                if copied {
                    // `keep` (doorbell.rs:150): the control plane's notes, stored.
                    self.copy = block_on(self.pile.control().notes()).into_iter().collect();
                }
                if copied || design == Design::Old {
                    self.acked.insert(target);
                }
            }
            "reset" => {
                self.pile.server = None;
                self.answered = None;
            }
            "load" => {
                let known: Vec<(String, Vec<u8>)> = self.copy.clone().into_iter().collect();
                match design {
                    Design::Built => self.pile.start(known, Vec::new()),
                    Design::Old => {
                        let pile = &mut self.pile;
                        pile.epoch += 1;
                        let (registry, _) = if known.is_empty() {
                            block_on(Registry::load(&pile.bucket, pile.now, pile.epoch)).unwrap()
                        } else {
                            Registry::from_notes(known, pile.now, pile.epoch)
                        };
                        let control = LocalControl::new(pile.bucket.clone(), Silent, registry);
                        pile.server = Some(Gateway { bucket: pile.bucket.clone(), control, build: "replay", bundle: None });
                    }
                }
                self.copy = block_on(self.pile.control().notes()).into_iter().collect();
            }
            "auth" => {
                let d = pick_str(p, "d");
                let answer = self.pile.send(d, "GET", "/v1/devices", b"", &[]);
                self.last_auth = Some((d.to_owned(), answer.status == 200));
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
        self.pile.now += 1;
    }

    /// Whether the real system is in the model's state (the parts both have).
    fn check(&self, i: usize, state: &State) {
        let r2: BTreeSet<String> = self.pile.names("s/r/").into_iter().collect();
        assert_eq!(r2, self.removals(&state.r2), "step {i}: the bucket's removals");
        let copy: BTreeSet<String> = self.copy.keys().filter(|n| n.starts_with("s/r/")).cloned().collect();
        assert_eq!(copy, self.removals(&state.copy), "step {i}: the copy's removals");
        let late: BTreeSet<String> = self.late.keys().cloned().collect();
        assert_eq!(late, self.removals(&state.late), "step {i}: the writes on their way");
        assert_eq!(self.pile.server.is_some(), state.live, "step {i}: running");
        assert_eq!(self.acked, state.acked, "step {i}: acknowledged removals");
        if let Some(server) = &self.pile.server {
            for d in DEVICES {
                let model = state.mem.contains(&Note { kind: "join".into(), device: d.into() })
                    && !state.mem.contains(&Note { kind: "rm".into(), device: d.into() });
                let real = block_on(server.control.is_active(pile_protocol::device::DeviceId::parse(&self.ids[d]).unwrap()));
                assert_eq!(real, model, "step {i}: whether {d} is active");
            }
        }
        if let Some((device, granted)) = &self.last_auth {
            assert_eq!((device, *granted), (&state.last_auth.device, state.last_auth.granted), "step {i}: the request's answer");
        }
    }
}

fn replay(steps: &[Step<State>], design: Design, check: bool) -> Real {
    let mut real = Real::new();
    for (i, step) in steps.iter().enumerate() {
        real.step(design, step);
        if check {
            real.check(i, &step.state);
        }
    }
    real
}

/// The old design's counterexample (`registryOld`, NoRemovedLetIn), against the real registry
/// with the old load: the real code does what the model says, step by step, ending with the
/// removed device let in.
#[test]
fn the_old_designs_counterexample_lets_a_removed_device_back_in() {
    let steps = load::<State>(&trace("server", "registry-old"));
    let real = replay(&steps, Design::Old, true);
    let (device, granted) = real.last_auth.clone().unwrap();
    assert!(real.acked.contains(&device) && granted, "{device} was removed, acknowledged, and let in again");
}

/// The same steps against the design as built: the failed copy is a 503, not an
/// acknowledgment, and the fresh instance takes the bucket's removal, so the device is refused.
#[test]
fn the_same_steps_against_the_built_design_refuse_it() {
    let steps = load::<State>(&trace("server", "registry-old"));
    let real = replay(&steps, Design::Built, false);
    let (device, granted) = real.last_auth.clone().unwrap();
    assert!(!granted, "{device} is refused");
    assert!(real.pile.names("s/r/").contains(&real.removal_name(&device)));
}

/// Random traces of the design as built (`registryBuilt`): the real code agrees with the model
/// at every step of every one.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "registry-built");
    for path in &random {
        replay(&load::<State>(path), Design::Built, true);
    }
    eprintln!("{} traces of registryBuilt replayed", random.len());
}

/// The known gap (`registryBuilt`, BucketIsTruth fails): a removal whose bucket write lands
/// after a fresh instance listed the bucket isn't in force in that instance. The real code
/// does the same: the device is let in, though the bucket holds its removal. The remover was
/// told the removal failed; sent again, it's in force.
#[test]
fn a_removal_landing_after_a_fresh_instance_loaded_is_in_force_once_sent_again() {
    let steps = load::<State>(&trace("server", "registry-built-late"));
    let mut real = replay(&steps, Design::Built, true);
    let last = &steps.last().unwrap().state;
    let removed: Vec<&str> = DEVICES
        .into_iter()
        .filter(|d| last.r2.contains(&Note { kind: "rm".into(), device: (*d).into() }))
        .filter(|d| !last.mem.contains(&Note { kind: "rm".into(), device: (*d).into() }))
        .collect();
    assert_eq!(removed.len(), 1, "one removal in the bucket and not in force: {last:?}");
    let target = removed[0];
    assert!(real.pile.names("s/r/").contains(&real.removal_name(target)));
    let other = DEVICES.into_iter().find(|d| *d != target && last.mem.contains(&Note { kind: "join".into(), device: (*d).into() })).unwrap();
    assert_eq!(real.pile.send(target, "GET", "/v1/devices", b"", &[]).status, 200, "{target} is let in");
    // The remover sends it again: the note is there already, so it's read back and in force.
    assert_eq!(real.remove(other, target), 200);
    assert_eq!(real.pile.send(target, "GET", "/v1/devices", b"", &[]).status, 403, "{target} is refused");
}
