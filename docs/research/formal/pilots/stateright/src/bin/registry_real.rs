//! Benchmark 1, part 1, with pile's real code as the model: every request in a step is a real,
//! signed request through `pile_server::Gateway` into `LocalControl`/`Registry`, over
//! `pile_server::memory::Memory`. Only the Durable Object's glue (load and copy,
//! crates/pile-server-worker/src/doorbell.rs:83-182, wasm-only) is restated here, ~15 lines, in
//! its old and fixed forms.
//!
//! Stateright needs states it can clone, hash and compare; `LocalControl` is none of those
//! (locks, a replay window in a HashSet). So a state holds what the stores hold (R2's `s/` notes,
//! the DO's copy, the live instance's notes) and each step rebuilds the real objects from them
//! (`Registry::from_notes`, the same call a server start makes), runs one real request, and
//! reads the stores back. What that loses: the replay window and generation across steps (not
//! what this property is about).
//!
//! Run: cargo run --release --bin registry_real

use std::sync::Arc;

use futures::executor::block_on;
use pile_server::memory::Memory;
use pile_server::{Gateway, LocalControl, Registry, Silent};
use pile_stateright_pilot::real::{EPOCH, NOW, Notes, answer, bucket_of, joined, mac, notes_of, phone, signed};
use pile_stateright_pilot::{check, only};
use stateright::{Model, Property};

type Server = Gateway<Arc<Memory>, LocalControl<Arc<Memory>, Silent>>;

/// The real server, for one step: the bucket as R2 holds it, the registry as the instance does.
fn server(r2: &Notes, instance: &Notes) -> Server {
    let bucket = bucket_of(r2);
    let (registry, problems) = Registry::from_notes(instance.clone(), NOW, EPOCH);
    assert!(problems.is_empty(), "{problems:?}");
    Gateway { bucket: bucket.clone(), control: LocalControl::new(bucket, Silent, registry), build: "model" }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Design {
    Old,
    Fixed,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Req {
    Idle,
    WroteR2,
    Copied,
    Done,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct S {
    r2: Notes,
    copy: Notes,
    instance: Option<Notes>,
    req: Req,
    acked: bool,
    resets_left: u8,
    copy_fails_left: u8,
    b_in_after_ack: bool,
    b_in_after_r2: bool,
}

/// Note names, not bytes: what a person reading a counterexample needs.
impl std::fmt::Debug for S {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // s/i/a0a0….json → invite:a0, s/i/a0a0….claim.json → claim:a0, s/r/….json → removal
        let short = |notes: &Notes| {
            let name = |n: &String| {
                let rest = &n[4..];
                let kind = rest.split('.').nth(1).filter(|k| *k != "json").unwrap_or(if n.starts_with("s/r/") { "removal" } else { "invite" });
                if kind == "removal" { kind.to_owned() } else { format!("{kind}:{}", &rest[..2]) }
            };
            notes.keys().map(name).collect::<Vec<_>>().join(" ")
        };
        write!(
            f,
            "r2[{}] copy[{}] instance[{}] {:?} acked={} b_in_after_ack={} b_in_after_r2={}",
            short(&self.r2),
            short(&self.copy),
            self.instance.as_ref().map_or("down".into(), short),
            self.req,
            self.acked,
            self.b_in_after_ack,
            self.b_in_after_r2
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    RemoveWritesR2,
    CopyStored,
    CopyFails,
    Answer,
    Reset,
    Start,
    BRequest,
}

#[derive(Clone)]
struct RealRemoval {
    design: Design,
    start: Notes,
    removal: String,
}

impl Model for RealRemoval {
    type State = S;
    type Action = Act;

    fn init_states(&self) -> Vec<S> {
        vec![S {
            r2: self.start.clone(),
            copy: self.start.clone(),
            instance: Some(self.start.clone()),
            req: Req::Idle,
            acked: false,
            resets_left: 1,
            copy_fails_left: 1,
            b_in_after_ack: false,
            b_in_after_r2: false,
        }]
    }

    fn actions(&self, s: &S, out: &mut Vec<Act>) {
        if s.instance.is_some() && s.req == Req::Idle && !s.acked {
            out.push(Act::RemoveWritesR2);
        }
        if s.req == Req::WroteR2 {
            out.push(Act::CopyStored);
            if s.copy_fails_left > 0 {
                out.push(Act::CopyFails);
            }
        }
        if s.req == Req::Copied {
            out.push(Act::Answer);
        }
        if s.instance.is_some() && s.resets_left > 0 {
            out.push(Act::Reset);
        }
        if s.instance.is_none() {
            out.push(Act::Start);
        }
        if s.instance.is_some() {
            out.push(Act::BRequest);
        }
    }

    fn next_state(&self, s: &S, a: Act) -> Option<S> {
        let mut n = s.clone();
        match a {
            Act::RemoveWritesR2 => {
                let server = server(&s.r2, s.instance.as_ref().unwrap());
                let target = format!("/v1/devices/{}/remove", phone().id());
                let a = answer(&server, signed(&mac(), "POST", &target, b"", &[], NOW, 1), NOW);
                assert_eq!(a.status, 200, "{}", a.body);
                n.r2 = notes_of(&server.bucket);
                n.instance = Some(block_on(server.control.notes()).into_iter().collect());
                n.req = Req::WroteR2;
            }
            // `keep`: the copy brought to what the instance holds (doorbell.rs:149).
            Act::CopyStored => {
                n.copy = n.instance.clone().unwrap();
                n.req = Req::Copied;
            }
            Act::CopyFails => {
                n.copy_fails_left -= 1;
                n.req = match self.design {
                    Design::Old => Req::Copied,
                    Design::Fixed => Req::Idle,
                };
            }
            Act::Answer => {
                n.acked = true;
                n.req = Req::Done;
            }
            Act::Reset => {
                n.resets_left -= 1;
                n.instance = None;
                if n.req != Req::Done {
                    n.req = Req::Idle;
                }
            }
            Act::Start => match self.design {
                // Old: its own copy whenever it isn't empty.
                Design::Old if !s.copy.is_empty() => n.instance = Some(s.copy.clone()),
                _ => {
                    let known = s.copy.clone().into_iter().collect();
                    let (control, problems) = block_on(LocalControl::load_reconciled(bucket_of(&s.r2), Silent, NOW, EPOCH, known)).unwrap();
                    assert!(problems.is_empty(), "{problems:?}");
                    let notes: Notes = block_on(control.notes()).into_iter().collect();
                    n.copy = notes.clone();
                    n.instance = Some(notes);
                }
            },
            Act::BRequest => {
                let server = server(&s.r2, s.instance.as_ref().unwrap());
                let status = answer(&server, signed(&phone(), "GET", "/v1/list?prefix=c/", b"", &[], NOW, 2), NOW).status;
                if status == 200 {
                    n.b_in_after_ack |= s.acked;
                    n.b_in_after_r2 |= s.r2.contains_key(&self.removal);
                } else {
                    assert_eq!(status, 403);
                }
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("an acknowledged removal stays removed", |_, s: &S| !s.b_in_after_ack),
            Property::always("a removal R2 holds is never undone", |_, s: &S| !s.b_in_after_r2),
            Property::sometimes("a removal can be acknowledged", |_, s: &S| s.acked),
        ])
    }
}

fn main() {
    let start = joined();
    println!("R2's notes after the real joins: {:?}", start.keys().collect::<Vec<_>>());
    let removal = format!("s/r/{}.json", phone().id());
    for design in [Design::Old, Design::Fixed] {
        check(&format!("real removal, {design:?}"), RealRemoval { design, start: start.clone(), removal: removal.clone() });
    }
}
