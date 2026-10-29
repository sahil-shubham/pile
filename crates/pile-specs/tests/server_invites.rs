//! `specs/server.qnt` `invites` (S2) against the real join (`Registry::join`, `confirm`,
//! `join_status` through `Gateway`): one invite made by "A"; "N" and "M" hold its code, "X"
//! doesn't (its proofs are made from a wrong secret); requests cut with their note on its way
//! to the bucket, landing later; fresh instances loaded from the bucket. The bucket's notes,
//! the instance's (`LocalControl::notes`), the notes on their way and every answer are
//! compared with the model after every step.

use std::collections::{BTreeMap, BTreeSet};

use futures::executor::block_on;
use pile_protocol::api::{self, JoinState};
use pile_protocol::device::DevicePublic;
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::Invite;
use pile_protocol::{handover, hex, unb64};
use pile_specs::itf::{Step, load, numbered, pick_str, trace};
use pile_specs::server::{Answer, PILE_KEY, Pile, SERVER};
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, PartialEq, Eq)]
struct Notes {
    claim: String,
    confirmed: bool,
    misses: BTreeSet<i64>,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Late {
    kind: String,
    device: String,
    n: i64,
}

#[derive(Deserialize, Debug)]
struct State {
    r2: Notes,
    mem: Notes,
    live: bool,
    late: BTreeSet<Late>,
    told: BTreeMap<String, String>,
    wrongs: i64,
    joined: BTreeSet<String>,
}

const JOINERS: [&str; 3] = ["N", "M", "X"];

fn invite() -> Invite {
    Invite { flags: 0, id: [0x11; 16], secret: [0x22; 16], server: SERVER.into() }
}

/// What "X" makes its proofs from: the invite's id (it can see the server's traffic, say), and
/// a secret it guessed.
fn guess() -> Invite {
    Invite { secret: [0x33; 16], ..invite() }
}

fn one_time(device: &str) -> KeyPair {
    KeyPair::from_secret([device.as_bytes()[0]; 32])
}

/// The answer to a join or a look at one, as the model names it.
fn told(answer: &Answer) -> String {
    match answer.status {
        200 => {
            let state: serde_json::Value = serde_json::from_slice(&answer.body).unwrap();
            if state["state"] == "active" { "active" } else { "pending" }.into()
        }
        202 => "pending".into(),
        _ => match answer.code().as_deref() {
            Some("wrong-proof") => "wrong".into(),
            Some(code) => code.into(),
            None => format!("status {}", answer.status),
        },
    }
}

struct Real {
    pile: Pile,
    /// Each joining device's key, as a claim note carries it.
    keys: BTreeMap<String, String>,
    /// Notes on their way from instances gone, by the model's name for them.
    late: BTreeMap<Late, (String, Vec<u8>)>,
    told: BTreeMap<String, String>,
    wrongs: i64,
    joined: BTreeSet<String>,
}

impl Real {
    fn new() -> Real {
        let mut pile = Pile::new();
        assert_eq!(pile.create_invite("A", &invite()), 201);
        let keys = JOINERS.into_iter().map(|d| (d.to_owned(), pile.key(d).public().to_b64())).collect();
        let told = JOINERS.into_iter().map(|d| (d.to_owned(), "nothing".to_owned())).collect();
        Real { pile, keys, late: BTreeMap::new(), told, wrongs: 0, joined: BTreeSet::new() }
    }

    fn join(pile: &mut Pile, d: &str) -> Answer {
        let code = if d == "X" { guess() } else { invite() };
        pile.join(d, &code, &one_time(d).public())
    }

    /// "A" looks at the claim, checks its proof, seals the key to its one-time key, confirms.
    fn confirm(pile: &mut Pile) -> Answer {
        let status = pile.invite_status("A", &invite());
        let claim = status.claim.expect("a claim to confirm");
        let key = DevicePublic::from_b64(&claim.key).unwrap();
        let hpke: [u8; 32] = unb64(&claim.hpke).unwrap().try_into().unwrap();
        let proof: [u8; 32] = unb64(&claim.confirm).unwrap().try_into().unwrap();
        assert!(invite().confirms(&key, &hpke, &proof), "a claim made with the code checks");
        let sealed = handover::seal(&invite(), &key, &hpke, &KeyPair::from_secret([9; 32]), &PILE_KEY).unwrap();
        pile.confirm("A", &invite(), &sealed)
    }

    /// The invite's notes among `notes`, as the model has them.
    fn read(&self, notes: &[(String, Vec<u8>)]) -> Notes {
        let base = format!("s/i/{}", hex(&invite().id));
        let mut read = Notes { claim: String::new(), confirmed: false, misses: BTreeSet::new() };
        for (name, bytes) in notes {
            let Some(what) = name.strip_prefix(&base) else { continue };
            if what == ".claim.json" {
                let claim: serde_json::Value = serde_json::from_slice(bytes).unwrap();
                read.claim = self.keys.iter().find(|(_, k)| claim["key"] == k.as_str()).map(|(d, _)| d.clone()).unwrap();
            } else if what == ".confirm.json" {
                read.confirmed = true;
            } else if let Some(n) = what.strip_prefix(".miss.").and_then(|w| w.strip_suffix(".json")) {
                read.misses.insert(n.parse().unwrap());
            }
        }
        read
    }

    fn memory(&self) -> Notes {
        self.read(&block_on(self.pile.control().notes()))
    }

    /// The model's name for a note on its way.
    fn late_of(&self, name: &str, bytes: &[u8]) -> Late {
        let one = self.read(&[(name.to_owned(), bytes.to_vec())]);
        if !one.claim.is_empty() {
            Late { kind: "claim".into(), device: one.claim, n: 0 }
        } else if one.confirmed {
            Late { kind: "confirm".into(), device: "A".into(), n: 0 }
        } else {
            let n = *one.misses.first().unwrap_or_else(|| panic!("{name} isn't one of the invite's notes"));
            Late { kind: "miss".into(), device: "X".into(), n }
        }
    }

    fn heard(&mut self, d: &str, answer: &Answer) {
        let said = told(answer);
        if said == "active" {
            self.joined.insert(d.to_owned());
        }
        self.told.insert(d.to_owned(), said);
    }

    fn step(&mut self, prev: &State, step: &Step<State>) {
        let p = &step.picks;
        // A cut request: the instance went with the request's note on its way.
        let cut = prev.live && !step.state.live;
        match step.action.as_str() {
            "init" => {}
            "join" | "confirm" if cut => {
                let held = if step.action == "join" {
                    let d = pick_str(p, "d").to_owned();
                    self.pile.cut(|pile| assert!(Real::join(pile, &d).status >= 500, "a cut request isn't answered"))
                } else {
                    self.pile.cut(|pile| assert!(Real::confirm(pile).status >= 500, "a cut request isn't answered"))
                };
                assert_eq!(held.len(), 1, "one note on its way: {held:?}");
                let (name, bytes) = held.into_iter().next().unwrap();
                let note = self.late_of(&name, &bytes);
                assert!(step.state.late.contains(&note), "{note:?} on its way in the model too");
                self.late.insert(note, (name, bytes));
            }
            "join" => {
                let d = pick_str(p, "d");
                let before = self.memory().misses.len();
                let answer = Real::join(&mut self.pile, d);
                // A wrong proof answered: recorded as a miss, and said (the last as "dead").
                if self.memory().misses.len() > before {
                    self.wrongs += 1;
                }
                self.heard(d, &answer);
            }
            "confirm" => assert_eq!(Real::confirm(&mut self.pile).status, 200),
            "status" => {
                let d = pick_str(p, "d");
                let answer = self.pile.join_status(d, &invite());
                if answer.status == 200 {
                    let status: api::JoinStatus = serde_json::from_slice(&answer.body).unwrap();
                    if status.state == JoinState::Active {
                        // The joining device opens the key it was sealed.
                        let key = self.pile.key(d).public();
                        let sealed = unb64(&status.sealed.unwrap()).unwrap();
                        assert_eq!(handover::open(&invite(), &key, &one_time(d), &sealed).ok(), Some(PILE_KEY), "{d} opens the key");
                    }
                }
                self.heard(d, &answer);
            }
            "reset" => self.pile.server = None,
            "load" => self.pile.start(Vec::new(), Vec::new()),
            "lateLands" => {
                let landed: Vec<&Late> = prev.late.difference(&step.state.late).collect();
                assert_eq!(landed.len(), 1);
                let (name, bytes) = self.late.remove(landed[0]).expect("a note on its way");
                self.pile.land(&name, bytes);
            }
            other => panic!("an action the harness doesn't know: {other}"),
        }
        self.pile.now += 1;
    }

    fn check(&self, i: usize, state: &State) {
        assert_eq!(self.read(&self.pile.bucket.memory.contents()), state.r2, "step {i}: the bucket's notes");
        assert_eq!(self.pile.server.is_some(), state.live, "step {i}: running");
        if self.pile.server.is_some() {
            assert_eq!(self.memory(), state.mem, "step {i}: the instance's notes");
        }
        let late: BTreeSet<Late> = self.late.keys().cloned().collect();
        assert_eq!(late, state.late, "step {i}: the notes on their way");
        assert_eq!(self.told, state.told, "step {i}: the answers");
        assert_eq!(self.wrongs, state.wrongs, "step {i}: wrong proofs answered");
        assert_eq!(self.joined, state.joined, "step {i}: devices joined");
    }
}

fn replay(steps: &[Step<State>], check: bool) -> Real {
    let mut real = Real::new();
    for (i, step) in steps.iter().enumerate() {
        real.step(if i == 0 { &step.state } else { &steps[i - 1].state }, step);
        if check {
            real.check(i, &step.state);
        }
        assert!(real.joined.len() <= 1, "step {i}: one device per invite, {:?}", real.joined);
    }
    real
}

/// Random traces of the design as built (`invitesBuilt`): the real code agrees with the model
/// at every step of every one.
#[test]
fn the_built_design_follows_its_model() {
    let random = numbered("server", "invites-built");
    for path in &random {
        eprintln!("replaying {}", path.display());
        replay(&load::<State>(path), true);
    }
    eprintln!("{} traces of invitesBuilt replayed", random.len());
}

/// A claim written over whatever is there (`invitesBlindClaim`) lets two devices join with one
/// invite, a claim landing late from an instance gone replacing the one confirmed. The same
/// steps through the real code: its claim is put-if-absent, so the late claim doesn't land and
/// one device joins.
#[test]
fn the_blind_claims_counterexample_joins_one_device_through_the_real_code() {
    let steps = load::<State>(&trace("server", "invites-blind-claim"));
    assert_eq!(steps.last().unwrap().state.joined.len(), 2, "the model's counterexample joins two");
    let real = replay(&steps, false);
    assert_eq!(real.joined.len(), 1, "{:?}", real.joined);
}

/// The design as built, at a state where the running instance knows of no claim while the
/// bucket holds one (`invitesBuilt`, NoStaleClaim fails): the other holder of the code joins
/// then. The real code's claim is put-if-absent and read back, so it's told the invite is used
/// and the bucket's claim stays; S2 rests on that, not on memory.
#[test]
fn a_holder_joining_while_memory_lags_the_bucket_is_told_the_invite_is_used() {
    let steps = load::<State>(&trace("server", "invites-stale-claim"));
    let mut real = replay(&steps, true);
    let last = &steps.last().unwrap().state;
    assert!(last.live && last.mem.claim.is_empty() && !last.r2.claim.is_empty(), "{last:?}");
    let other = if last.r2.claim == "N" { "M" } else { "N" };
    let answer = Real::join(&mut real.pile, other);
    assert_eq!(answer.code().as_deref(), Some("used"), "{other} is told the invite is used (status {})", answer.status);
    assert_eq!(real.read(&real.pile.bucket.memory.contents()).claim, last.r2.claim, "the bucket's claim stays");
    assert_eq!(real.memory().claim, last.r2.claim, "memory takes the bucket's claim");
}
