// Benchmark 1, part 2 (liveness): "every manifest written is eventually seen by every active
// device". One arbitrary device stands for every device (they don't interact here).
//
// Real code: crates/pile-server/src/control.rs:203 (manifest_begin), :208 (manifests_changed),
// :175 (finish_stale, PENDING_GRACE), :158 (restore_pending on a fresh instance).
//
// Verus has no temporal logic in vstd. The argument is done by hand in two lemmas per design:
//  * FIXED: an inductive invariant says "if the device is behind, its next listing is not a
//    304"; the `poll` step then makes it catch up. With weak fairness on `poll` (the device keeps
//    listing) that is "eventually seen". The fairness step itself is prose, not checked.
//  * OLD: a set of states is closed under every step except a new write: once there, the device
//    is behind forever unless someone else writes. Checked, plus a witness trace into the set.
// A checked temporal proof would need Anvil's TLA embedding (github.com/anvil-verifier/anvil,
// src/temporal_logic), not in vstd.
use vstd::prelude::*;

verus! {

pub struct S {
    pub written: nat,   // manifests written to R2
    pub gen: nat,       // the DO's generation
    pub pending: nat,   // FIXED only: changes begun and not finished (stored by the DO)
    pub unbumped: nat,  // OLD only: writes whose notification hasn't happened yet
    pub dev_gen: nat,   // generation the device last listed at
    pub seen: nat,      // manifests the device has seen
}

pub open spec fn init(s: S) -> bool {
    s.written == 0 && s.gen == 0 && s.pending == 0 && s.unbumped == 0 && s.dev_gen == 0 && s.seen == 0
}

pub enum Step { Begin, Write, Finish, FinishLost, Grace, Reset, Poll }

// A listing: 304 when the device is at the current generation and (FIXED) nothing is pending.
pub open spec fn poll(s: S, t: S, pending_blocks_304: bool) -> bool {
    if s.dev_gen == s.gen && !(pending_blocks_304 && s.pending > 0) {
        t == s // 304
    } else {
        t == S { seen: s.written, dev_gen: s.gen, ..s }
    }
}

pub open spec fn next_fixed(s: S, t: S, st: Step) -> bool {
    match st {
        Step::Begin => t == S { pending: s.pending + 1, ..s },
        Step::Write => s.pending > 0 && t == S { written: s.written + 1, ..s },
        // the end of a change: generation moves on (also for a refused write)
        Step::Finish => s.pending > 0 && t == S { pending: (s.pending - 1) as nat, gen: s.gen + 1, ..s },
        // the end is lost: nothing happens now
        Step::FinishLost => t == s,
        // a change pending longer than PENDING_GRACE is finished by the next request
        Step::Grace => s.pending > 0 && t == S { pending: (s.pending - 1) as nat, gen: s.gen + 1, ..s },
        // a fresh instance finishes stored pending changes at once (new epoch)
        Step::Reset => t == S { pending: 0, gen: s.gen + 1, ..s },
        Step::Poll => poll(s, t, true),
    }
}

pub open spec fn next_old(s: S, t: S, st: Step) -> bool {
    match st {
        Step::Begin => t == s,
        Step::Write => t == S { written: s.written + 1, unbumped: s.unbumped + 1, ..s },
        Step::Finish => s.unbumped > 0 && t == S { unbumped: (s.unbumped - 1) as nat, gen: s.gen + 1, ..s },
        Step::FinishLost => s.unbumped > 0 && t == S { unbumped: (s.unbumped - 1) as nat, ..s },
        Step::Grace => t == s,
        // a fresh instance: nothing remembered about unfinished writes
        Step::Reset => t == S { unbumped: 0, ..s },
        Step::Poll => poll(s, t, false),
    }
}

// FIXED: if the device is behind, its next listing isn't a 304.
pub open spec fn inv_fixed(s: S) -> bool {
    s.dev_gen <= s.gen && s.seen <= s.written
    && (s.seen < s.written ==> (s.pending > 0 || s.dev_gen < s.gen))
}

proof fn fixed_init(s: S) requires init(s) ensures inv_fixed(s) {}

proof fn fixed_step(s: S, t: S, st: Step)
    requires inv_fixed(s), next_fixed(s, t, st)
    ensures inv_fixed(t)
{}

// Progress: from any reachable state, a poll leaves the device with everything written.
proof fn fixed_poll_catches_up(s: S, t: S)
    requires inv_fixed(s), next_fixed(s, t, Step::Poll)
    ensures t.seen == s.written
{}

// OLD: the stuck set. No notification owed, device at the current generation, behind.
pub open spec fn stuck(s: S) -> bool { s.unbumped == 0 && s.dev_gen == s.gen && s.seen < s.written }

proof fn old_stuck_is_closed(s: S, t: S, st: Step)
    requires stuck(s), next_old(s, t, st), !(st is Write)
    ensures stuck(t)
{}

// Witness: write, notification lost; the device is stuck (and every poll is a 304).
proof fn old_bug_witness() {
    let s0 = S { written: 0, gen: 0, pending: 0, unbumped: 0, dev_gen: 0, seen: 0 };
    let s1 = S { written: 1, unbumped: 1, ..s0 };
    assert(next_old(s0, s1, Step::Write));
    let s2 = S { unbumped: 0, ..s1 };
    assert(next_old(s1, s2, Step::FinishLost));
    assert(stuck(s2));
}

fn main() {}

} // verus!
