// Benchmark 1, part 1 (safety): the server's registry kept in two stores.
// R2 (the bucket) holds the notes; the Durable Object (DO) keeps a copy in its storage and
// an in-memory registry. Devices are ints. "Removed" sets stand for the removal notes.
//
// Real code: crates/pile-server/src/control.rs:106 (load_reconciled, the fix),
// crates/pile-server/src/registry.rs:592 (remove), registry.rs:398 (is_active).
//
// Run: verus bench1_registry.rs            (fixed design verifies)
//      verus bench1_registry.rs --cfg old  (old design: the invariant fails at `reset`,
//                                            and `old_bug_witness` shows the bad trace)
use vstd::prelude::*;

verus! {

pub struct S {
    pub r2: Set<int>,        // removal notes in R2
    pub stored: Set<int>,    // removal notes in the DO's storage (its copy)
    pub mem: Set<int>,       // removals the running DO instance knows
    pub inflight: Set<int>,  // removals written to R2 whose request hasn't finished
    pub acked: Set<int>,     // removals acknowledged to the client
}

pub open spec fn authorized(s: S, d: int) -> bool { !s.mem.contains(d) }

pub open spec fn init(s: S) -> bool {
    s.r2 === Set::empty() && s.stored === Set::empty() && s.mem === Set::empty()
        && s.inflight === Set::empty() && s.acked === Set::empty()
}

// Step 1 of a removal, both designs: the note goes to R2 first.
pub open spec fn remove_start(s: S, t: S, d: int) -> bool {
    t == S { r2: s.r2.insert(d), inflight: s.inflight.insert(d), ..s }
}

// Step 2, OLD: copy to the DO's storage; a failed copy (copy_ok false) is only logged,
// the instance updates memory and acknowledges anyway.
pub open spec fn finish_old(s: S, t: S, d: int, copy_ok: bool) -> bool {
    s.inflight.contains(d)
    && t == S {
        stored: if copy_ok { s.stored.insert(d) } else { s.stored },
        mem: s.mem.insert(d),
        inflight: s.inflight.remove(d),
        acked: s.acked.insert(d),
        ..s
    }
}

// Step 2, FIXED: a failed copy fails the request (503): nothing acknowledged.
pub open spec fn finish_fixed(s: S, t: S, d: int, copy_ok: bool) -> bool {
    s.inflight.contains(d)
    && t == if copy_ok {
        S { stored: s.stored.insert(d), mem: s.mem.insert(d), inflight: s.inflight.remove(d),
            acked: s.acked.insert(d), ..s }
    } else {
        S { inflight: s.inflight.remove(d), ..s }
    }
}

// The DO instance resets (evicted, redeployed) at any moment; an inflight request dies.
// OLD: a fresh instance loads its own copy (assumed non-empty: other notes exist), never R2.
pub open spec fn reset_old(s: S, t: S) -> bool {
    t == S { mem: s.stored, inflight: Set::empty(), ..s }
}
// FIXED: a fresh instance rebuilds from R2's listing (load_reconciled) and re-stores its copy.
pub open spec fn reset_fixed(s: S, t: S) -> bool {
    t == S { mem: s.r2, stored: s.r2, inflight: Set::empty(), ..s }
}

pub enum Step { Start(int), Finish(int, bool), Reset }

pub open spec fn next_old(s: S, t: S, st: Step) -> bool {
    match st {
        Step::Start(d) => remove_start(s, t, d),
        Step::Finish(d, ok) => finish_old(s, t, d, ok),
        Step::Reset => reset_old(s, t),
    }
}
pub open spec fn next_fixed(s: S, t: S, st: Step) -> bool {
    match st {
        Step::Start(d) => remove_start(s, t, d),
        Step::Finish(d, ok) => finish_fixed(s, t, d, ok),
        Step::Reset => reset_fixed(s, t),
    }
}

// The safety property: an acknowledged removal is never authorized again.
pub open spec fn safe(s: S) -> bool {
    forall|d: int| #[trigger] s.acked.contains(d) ==> !authorized(s, d)
}

// Inductive strengthening: acked ⊆ mem ⊆ r2, and an inflight removal is already in R2.
// (The first attempt omitted the last conjunct; Verus rejected `fixed_step` until it was added.)
pub open spec fn inv(s: S) -> bool {
    s.acked.subset_of(s.mem) && s.mem.subset_of(s.r2) && s.inflight.subset_of(s.r2)
}

proof fn fixed_init(s: S) requires init(s) ensures inv(s) {}

proof fn fixed_step(s: S, t: S, st: Step)
    requires inv(s), next_fixed(s, t, st)
    ensures inv(t)
{}

proof fn inv_implies_safe(s: S) requires inv(s) ensures safe(s) {}

// The same invariant over the OLD design: Verus rejects it (reset_old: mem := stored,
// and a failed copy left `stored` without an acked removal). Its error points at the
// failing `ensures` and the `reset_old` case; it gives no trace.
#[cfg(old)]
proof fn old_step(s: S, t: S, st: Step)
    requires inv(s), next_old(s, t, st)
    ensures inv(t)
{}

// The counterexample, written by hand and checked: Start(7), Finish(7, copy failed),
// Reset. Device 7's removal is acknowledged and it is authorized again.
proof fn old_bug_witness() {
    let s0 = S { r2: Set::empty(), stored: Set::empty(), mem: Set::empty(),
                 inflight: Set::empty(), acked: Set::empty() };
    let s1 = S { r2: s0.r2.insert(7), inflight: s0.inflight.insert(7), ..s0 };
    assert(next_old(s0, s1, Step::Start(7)));
    let s2 = S { mem: s1.mem.insert(7), inflight: s1.inflight.remove(7),
                 acked: s1.acked.insert(7), ..s1 };
    assert(next_old(s1, s2, Step::Finish(7, false)));
    let s3 = S { mem: s2.stored, inflight: Set::empty(), ..s2 };
    assert(next_old(s2, s3, Step::Reset));
    assert(s3.acked.contains(7));
    assert(authorized(s3, 7));
    assert(!safe(s3));
}

fn main() {}

} // verus!
