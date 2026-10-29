//! `registry.qnt`'s traces against the real device list: a removal's note written to the bucket
//! by `Registry::remove`, the Durable Object's copy (`keep`: the control plane's notes, stored),
//! a reset, a fresh instance's load, and requests let in or refused by `Gateway::handle`.

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use pile_quint_replay::{Pile, Step, pick_bool, pick_str, trace};
use pile_server::{Gateway, LocalControl, Registry, Silent};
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
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Design {
    /// Before the review: acknowledged even when the copy failed; a fresh instance loads its
    /// copy whenever it isn't empty. That code is gone, so its load is written out here, over
    /// the real `Registry::from_notes`.
    Old,
    /// As built: `LocalControl::load_reconciled`; a request whose copy isn't stored fails.
    Built,
}

const DEVICES: [&str; 3] = ["A", "B", "C"];

/// The real system beside the model: the pile, the DO's stored copy of the notes, which
/// removals were acknowledged.
struct Real {
    pile: Pile,
    copy: BTreeMap<String, Vec<u8>>,
    answered: Option<(String, u16)>,
    acked: BTreeSet<String>,
    last_auth: Option<(String, bool)>,
}

impl Real {
    fn new() -> Real {
        let pile = Pile::new();
        let copy = block_on(pile.server().control.notes()).into_iter().collect();
        Real { pile, copy, answered: None, acked: BTreeSet::new(), last_auth: None }
    }

    fn removal_name(&self, device: &str) -> String {
        format!("s/r/{}.json", self.pile.id(device))
    }

    /// The model's notes about removals, as the real names in `s/r/`.
    fn removals(&self, notes: &BTreeSet<Note>) -> BTreeSet<String> {
        notes.iter().filter(|n| n.kind == "rm").map(|n| self.removal_name(&n.device)).collect()
    }

    fn step(&mut self, design: Design, step: &Step<State>) {
        self.last_auth = None;
        let p = &step.picks;
        match step.action.as_str() {
            "init" => {}
            "removeWrite" => {
                let (by, target) = (pick_str(p, "by"), pick_str(p, "target"));
                let path = format!("/v1/devices/{}/remove", self.pile.id(target));
                let answer = self.pile.send(by, "POST", &path, b"", &[]);
                self.answered = Some((target.to_owned(), answer.status));
            }
            "answer" => {
                let (target, status) = self.answered.take().expect("a removal in flight");
                assert_eq!(status, 200, "the control plane took the removal");
                let copied = pick_bool(p, "copied");
                if copied {
                    // `keep` (doorbell.rs:149-180): the control plane's notes, stored.
                    self.copy = block_on(self.pile.server().control.notes()).into_iter().collect();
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
                let pile = &mut self.pile;
                pile.epoch += 1;
                let known: Vec<(String, Vec<u8>)> = self.copy.clone().into_iter().collect();
                let control = match design {
                    Design::Built => {
                        let (control, _) =
                            block_on(LocalControl::load_reconciled(pile.bucket.clone(), Silent, pile.now, pile.epoch, known))
                                .unwrap();
                        control
                    }
                    Design::Old if !known.is_empty() => {
                        let (registry, _) = Registry::from_notes(known, pile.now, pile.epoch);
                        LocalControl::new(pile.bucket.clone(), Silent, registry)
                    }
                    Design::Old => {
                        let (registry, _) = block_on(Registry::load(&pile.bucket, pile.now, pile.epoch)).unwrap();
                        LocalControl::new(pile.bucket.clone(), Silent, registry)
                    }
                };
                if design == Design::Built {
                    self.copy = block_on(control.notes()).into_iter().collect();
                }
                pile.server = Some(Gateway { bucket: pile.bucket.clone(), control, build: "replay" });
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
        assert_eq!(self.pile.server.is_some(), state.live, "step {i}: running");
        assert_eq!(self.acked, state.acked, "step {i}: acknowledged removals");
        if let Some(server) = &self.pile.server {
            for d in DEVICES {
                let model = state.mem.contains(&Note { kind: "join".into(), device: d.into() })
                    && !state.mem.contains(&Note { kind: "rm".into(), device: d.into() });
                let real = block_on(server.control.is_active(self.pile.id(d)));
                assert_eq!(real, model, "step {i}: whether {d} is active");
            }
        }
        if let Some((device, granted)) = &self.last_auth {
            assert_eq!((device, *granted), (&state.last_auth.device, state.last_auth.granted), "step {i}: the request's answer");
        }
    }
}

fn replay(path: &str, design: Design, check: bool) -> Real {
    let steps = trace::<State>(path);
    let mut real = Real::new();
    for (i, step) in steps.iter().enumerate() {
        real.step(design, step);
        if check {
            real.check(i, &step.state);
        }
    }
    real
}

/// The old design's counterexample, against the real registry with the old load: the real code
/// does what the model says, step by step, ending with the removed device let in.
#[test]
fn the_old_designs_counterexample_lets_a_removed_device_back_in() {
    let real = replay("../traces/registry-old.itf.json", Design::Old, true);
    let (device, granted) = real.last_auth.clone().unwrap();
    assert!(real.acked.contains(&device) && granted, "{device} was removed, acknowledged, and let in again");
}

/// The same steps against the design as built: the failed copy is a 503, not an acknowledgment,
/// and the fresh instance takes the bucket's removal, so the device is refused.
#[test]
fn the_same_steps_against_the_built_design_refuse_it() {
    let real = replay("../traces/registry-old.itf.json", Design::Built, false);
    let (device, granted) = real.last_auth.clone().unwrap();
    assert!(!granted, "{device} is refused");
    assert!(real.pile.names("s/r/").contains(&real.removal_name(&device)));
}

/// Random traces of the fixed model (`quint run --main registryFixed --n-traces …`): the real
/// code agrees with the model at every step of every one.
#[test]
fn the_built_design_follows_its_model() {
    let dir = format!("{}/../traces", env!("CARGO_MANIFEST_DIR"));
    let mut traces: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("registry-fixed-"))
        .collect();
    traces.sort();
    assert!(!traces.is_empty());
    for name in &traces {
        replay(&format!("../traces/{name}"), Design::Built, true);
    }
    eprintln!("{} traces of the fixed model replayed", traces.len());
}
