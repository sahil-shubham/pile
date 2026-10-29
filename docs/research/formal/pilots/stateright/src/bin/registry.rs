//! Benchmark 1, abstract: the server's registry kept in two stores (R2 and the Durable
//! Object's storage), and the manifest change whose end can be lost.
//!
//! Part 1 (safety): once a removal is acknowledged, the removed device is never let in again.
//!   Old: R2 written, then the DO's copy (a failed copy only logged); a fresh instance loads its
//!   own copy whenever it isn't empty. Fixed: a fresh instance rebuilds from R2
//!   (`LocalControl::load_reconciled`, crates/pile-server/src/control.rs:106) and a request
//!   fails if its copy can't be stored (crates/pile-server-worker/src/doorbell.rs:240).
//! Part 2 (liveness): every manifest written is eventually listed by every device.
//!   Old: no pending change; the generation moves only when the request's end comes. Fixed:
//!   `manifest_begin` before the bucket, `manifests_changed` after whatever the bucket said
//!   (gateway.rs:205-211), stale pending finished after PENDING_GRACE (control.rs:175), a fresh
//!   instance finishes stored pending at once (control.rs:158).
//!
//! Run: cargo run --release --bin registry

use pile_stateright_pilot::{check, only};
use stateright::{Model, Property};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Design {
    Old,
    Fixed,
}

// ---------------------------------------------------------------- part 1: removal

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Req {
    Idle,
    /// R2 took the removal note (and the live instance's memory has it).
    WroteR2,
    /// The copy step is over (stored, or in the old design failed and logged).
    Copied,
    Done,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Reg {
    r2_removed: bool,
    copy_removed: bool,
    /// The live DO instance, if any: whether its memory says B is removed.
    instance: Option<bool>,
    req: Req,
    acked: bool,
    resets_left: u8,
    copy_fails_left: u8,
    b_in_after_ack: bool,
    b_in_after_r2: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegAct {
    /// A's `POST /v1/devices/B/remove` reaches the instance; `Registry::remove` writes the note.
    RemoveWritesR2,
    CopyStored,
    CopyFails,
    Answer,
    /// The DO instance goes away (eviction, deploy, crash); a request in flight dies.
    Reset,
    /// A fresh instance loads the registry.
    Start,
    /// B sends a request; let in if the instance thinks B is active.
    BRequest,
}

#[derive(Clone)]
struct Removal {
    design: Design,
}

impl Model for Removal {
    type State = Reg;
    type Action = RegAct;

    fn init_states(&self) -> Vec<Reg> {
        vec![Reg {
            r2_removed: false,
            copy_removed: false,
            instance: Some(false),
            req: Req::Idle,
            acked: false,
            resets_left: 1,
            copy_fails_left: 1,
            b_in_after_ack: false,
            b_in_after_r2: false,
        }]
    }

    fn actions(&self, s: &Reg, out: &mut Vec<RegAct>) {
        if s.instance.is_some() && s.req == Req::Idle && !s.acked {
            out.push(RegAct::RemoveWritesR2);
        }
        if s.req == Req::WroteR2 {
            out.push(RegAct::CopyStored);
            if s.copy_fails_left > 0 {
                out.push(RegAct::CopyFails);
            }
        }
        if s.req == Req::Copied {
            out.push(RegAct::Answer);
        }
        if s.instance.is_some() && s.resets_left > 0 {
            out.push(RegAct::Reset);
        }
        if s.instance.is_none() {
            out.push(RegAct::Start);
        }
        if s.instance == Some(false) {
            out.push(RegAct::BRequest);
        }
    }

    fn next_state(&self, s: &Reg, a: RegAct) -> Option<Reg> {
        let mut n = s.clone();
        match a {
            RegAct::RemoveWritesR2 => {
                n.r2_removed = true;
                n.instance = Some(true);
                n.req = Req::WroteR2;
            }
            RegAct::CopyStored => {
                n.copy_removed = true;
                n.req = Req::Copied;
            }
            RegAct::CopyFails => {
                n.copy_fails_left -= 1;
                n.req = match self.design {
                    Design::Old => Req::Copied, // logged, answered anyway
                    Design::Fixed => Req::Idle, // 503: A sends it again
                };
            }
            RegAct::Answer => {
                n.acked = true;
                n.req = Req::Done;
            }
            RegAct::Reset => {
                n.resets_left -= 1;
                n.instance = None;
                if n.req != Req::Done {
                    n.req = Req::Idle;
                }
            }
            RegAct::Start => match self.design {
                // The copy always holds the devices' notes, so it is never empty.
                Design::Old => n.instance = Some(n.copy_removed),
                Design::Fixed => {
                    n.instance = Some(n.r2_removed);
                    n.copy_removed = n.r2_removed; // `keep` brings the copy up to R2
                }
            },
            RegAct::BRequest => {
                n.b_in_after_ack |= n.acked;
                n.b_in_after_r2 |= n.r2_removed;
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("an acknowledged removal stays removed", |_, s: &Reg| !s.b_in_after_ack),
            Property::always("a removal R2 holds is never undone", |_, s: &Reg| !s.b_in_after_r2),
            Property::sometimes("a removal can be acknowledged", |_, s: &Reg| s.acked),
        ])
    }
}

// ---------------------------------------------------------------- part 2: manifests

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum W {
    Idle,
    /// `manifest_begin` answered: pending in the DO's memory and storage.
    Begun,
    /// The bucket took the manifest (or said 412 on a retry).
    Put,
    /// The request died after the bucket took it: no `manifests_changed`.
    Lost,
    Done,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct Dev {
    /// The generation of its kept listing (sent as If-None-Match).
    etag: (u8, u8),
    seen: bool,
    early_polls: u8,
    final_poll: bool,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Man {
    r2_has: bool,
    epoch: u8,
    count: u8,
    pending: bool,
    pending_stored: bool,
    stale: bool,
    w: W,
    instance: bool,
    resets_left: u8,
    drops_left: u8,
    quiet: bool,
    devs: [Dev; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManAct {
    Begin,
    Put,
    Changed,
    DropAfterPut,
    Retry,
    GraceExpires,
    Reset,
    Start,
    Poll(usize),
    /// Faults stop: from here on the world is fair (fairness, made finite).
    Quiet,
    FinalPoll(usize),
}

#[derive(Clone)]
struct Manifests {
    design: Design,
    /// The writer sends again after a lost answer (it keeps syncing).
    writer_retries: bool,
    /// Bounded liveness (early polls counted, a final poll after the faults stop). Without it,
    /// polls are unbounded and a 304 is a self-loop.
    bounded: bool,
    /// A pending change can outlive PENDING_GRACE (an upload slower than 30 s).
    grace: bool,
}

impl Manifests {
    fn finish(n: &mut Man) {
        n.pending = false;
        n.pending_stored = false;
        n.stale = false;
        n.count += 1;
    }

    fn poll(&self, n: &mut Man, d: usize) {
        // auth: a stale pending change is finished first (control.rs:199).
        if n.pending && n.stale {
            Self::finish(n);
        }
        let generation = (n.epoch, n.count);
        let not_modified = n.devs[d].etag == generation && !n.pending;
        if !not_modified {
            n.devs[d].seen |= n.r2_has;
            n.devs[d].etag = generation;
        }
    }
}

impl Model for Manifests {
    type State = Man;
    type Action = ManAct;

    fn init_states(&self) -> Vec<Man> {
        let dev = Dev { etag: (0, 0), seen: false, early_polls: 1, final_poll: false };
        vec![Man {
            r2_has: false,
            epoch: 0,
            count: 0,
            pending: false,
            pending_stored: false,
            stale: false,
            w: W::Idle,
            instance: true,
            resets_left: 1,
            drops_left: 1,
            quiet: false,
            devs: [dev; 2],
        }]
    }

    fn actions(&self, s: &Man, out: &mut Vec<ManAct>) {
        match (self.design, s.w) {
            (Design::Fixed, W::Idle) if s.instance => out.push(ManAct::Begin),
            (Design::Old, W::Idle) => out.push(ManAct::Put),
            (Design::Fixed, W::Begun) => out.push(ManAct::Put),
            (_, W::Put) => {
                if s.instance {
                    out.push(ManAct::Changed);
                }
                if s.drops_left > 0 && !s.quiet {
                    out.push(ManAct::DropAfterPut);
                }
            }
            (_, W::Lost) if self.writer_retries => out.push(ManAct::Retry),
            _ => {}
        }
        if self.grace && s.pending && !s.stale {
            out.push(ManAct::GraceExpires);
        }
        if s.instance && s.resets_left > 0 && !s.quiet {
            out.push(ManAct::Reset);
        }
        if !s.instance {
            out.push(ManAct::Start);
        }
        for d in 0..2 {
            if s.instance && (!self.bounded || s.devs[d].early_polls > 0) {
                out.push(ManAct::Poll(d));
            }
        }
        if self.bounded {
            let writer_settled = matches!(s.w, W::Done) || (s.w == W::Lost && !self.writer_retries);
            if writer_settled && !s.quiet {
                out.push(ManAct::Quiet);
            }
            if s.quiet && s.instance {
                for d in 0..2 {
                    if !s.devs[d].final_poll {
                        out.push(ManAct::FinalPoll(d));
                    }
                }
            }
        }
    }

    fn next_state(&self, s: &Man, a: ManAct) -> Option<Man> {
        let mut n = s.clone();
        match a {
            ManAct::Begin => {
                n.pending = true;
                n.pending_stored = true;
                n.stale = false;
                n.w = W::Begun;
            }
            ManAct::Put => {
                n.r2_has = true;
                n.w = W::Put;
            }
            ManAct::Changed => {
                match self.design {
                    Design::Fixed => Self::finish(&mut n),
                    Design::Old => n.count += 1,
                }
                n.w = W::Done;
            }
            ManAct::DropAfterPut => {
                n.drops_left -= 1;
                n.w = W::Lost;
            }
            ManAct::Retry => {
                // The same name again: 412. Fixed: begun and finished all the same, no ring.
                // Old: a 412 moved nothing.
                match self.design {
                    Design::Fixed if n.instance => {
                        n.count += 1;
                        n.w = W::Done;
                    }
                    Design::Fixed => return None,
                    Design::Old => n.w = W::Done,
                }
            }
            ManAct::GraceExpires => n.stale = true,
            ManAct::Reset => {
                n.resets_left -= 1;
                n.instance = false;
                n.pending = false;
                n.stale = false;
            }
            ManAct::Start => {
                n.instance = true;
                n.epoch += 1;
                n.count = 0;
                if n.pending_stored {
                    Self::finish(&mut n); // restore_pending: finished at once
                }
            }
            ManAct::Poll(d) => {
                if self.bounded {
                    n.devs[d].early_polls -= 1;
                }
                self.poll(&mut n, d);
            }
            ManAct::Quiet => n.quiet = true,
            ManAct::FinalPoll(d) => {
                n.devs[d].final_poll = true;
                self.poll(&mut n, d);
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::eventually("every device lists the manifest", |_, s: &Man| s.r2_has && s.devs.iter().all(|d| d.seen)),
            Property::sometimes("a device lists it", |_, s: &Man| s.devs.iter().any(|d| d.seen)),
        ])
    }
}

fn main() {
    for design in [Design::Old, Design::Fixed] {
        check(&format!("removal, {design:?}"), Removal { design });
    }
    for (design, writer_retries, bounded, grace) in [
        (Design::Old, true, true, true),
        (Design::Fixed, true, true, true),
        (Design::Old, true, false, true),
        (Design::Fixed, false, true, true),
        (Design::Fixed, false, true, false),
    ] {
        check(
            &format!("manifests, {design:?}, writer retries: {writer_retries}, bounded liveness: {bounded}, grace can run out: {grace}"),
            Manifests { design, writer_retries, bounded, grace },
        );
    }
}
