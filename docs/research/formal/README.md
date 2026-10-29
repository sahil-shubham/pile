# Formal methods for pile: one framework, chosen

Approved by Sahil, 2026-10-29. Six candidates were tried on the same two problems from pile's own code, then
judged against the five parts of pile that can lose or corrupt data. Reports and pilots are beside this file:
[quint.md](quint.md), [p.md](p.md), [stateright.md](stateright.md), [fizzbee.md](fizzbee.md), [verus.md](verus.md),
[lean.md](lean.md); pilots in `pilots/<tool>/`.

## The decision

**Quint is pile's one modelling framework.** Every protocol and crash sequence that can lose data is written once as
a Quint spec, checked by its model checkers (TLC for "eventually" properties with fairness, Apalache for invariants that
hold for runs of any length), and tied to the real Rust by replaying the checker's traces through the real code in
`cargo test`.

Two things stay outside it on purpose, and neither is a second modelling framework:
- **Real threads (UI ↔ writer)** are checked with **Shuttle**, a Rust test library that runs pile's actual threads in
  every order. It is a test, like the property tests pile already has; there's no second spec to keep in step. Every
  candidate, asked what it would pair with, named Shuttle for this.
- **The merge engine** keeps what it has: exhaustive checking of every history up to 3 writers × 2 edits against two
  independent oracles, plus the divergence alarm. A proof for *every* history would need Lean (months, and the
  reference implementation doesn't translate as written); it's not adopted, and recorded as the only route if that
  proof is ever wanted.

## Why Quint

| | Quint | P | Stateright | FizzBee | Verus | Lean |
|----------|-------------|------------|-----------|--------|---------|-------|
| **A** Saving and the edit log | Adequate | Adequate | Adequate | Adequate | **Strong** (proves the real save code) | Adequate |
| **B** UI ↔ writer threads | Weak | Weak | Weak | Weak | Adequate on paper | Weak |
| **C** Sync protocol | **Strong** | **Strong** | Adequate | Adequate | Weak | Adequate |
| **D** Sync server | **Strong** | **Strong** | **Strong** (real code as the model) | Strong (design) | Adequate | Strong (design) |
| **E** Merge engine | Weak | Weak/No | Adequate (bounded) | Weak | Weak | Proof route only |
| Finds bugs and shows the steps | Yes | Yes | Yes | Yes | No (proofs only) | Hand-built |
| "Eventually" with fairness | Yes (TLC) | Random testing only | No (hand-made) | Partly | No | By proof |
| Runs of any length | Apalache invariants; TLAPS later | PVerifier (6–10 min) | No | No | Yes | Yes |
| Tie to pile's Rust | **Traces replayed through the real `pile-server`** (`itf` crate), done | None | The model is Rust | Thin, closed runner | Is the Rust | None |
| Health (2026) | Active; its own company since Apr 2026; Apache-2.0 | Mostly one AWS engineer; solver unreleased since 2020 | One maintainer, no release in 15 months | One author; no proofs planned | Active, used by Amazon | Active; 2.8 GB |
| Install | ~390 MB | ~1.1 GB | none (a crate) | ~75 MB | ~770 MB | ~2.8 GB |

Reasons, in order of weight:
1. **It's strongest where pile's bugs keep appearing.** Sync and the server are concurrent, distributed and crash-prone;
   this week's three serious server bugs and the save-order bug are all ordering bugs between two stores or two steps.
   Quint found the new server liveness gap and checked the fix; it also found the save-order bug.
2. **It's the only spec framework already tied to pile's code.** The pilot replayed Quint's counterexample through the
   real `Registry`/`Gateway` (old load logic lets the removed device in; the real `load_reconciled` refuses it) and 12
   random traces matched the real code step by step. A spec that can drift from the code silently is worth little.
3. **"Eventually" is checked properly.** "Every device eventually sees every change" is the server's core promise; TLC
   checks it under fairness. P's exhaustive checker and Stateright can't; FizzBee's support is partial.
4. **Readable.** Quint reads like typed code, not maths; counterexamples come as step lists with the state at each step.
5. **Maintained, small, permissive.** Company-backed, frequent releases, Apache-2.0, 390 MB.

What it costs, said plainly:
- **Area A stays design-level until pile-core has a filesystem seam.** pile-core calls `std::fs` directly, so save
  traces can't be replayed yet. The seam is the first engineering step (it's in `PLAN-guarantees.md` already).
- **Apalache is maintained but unfunded.** If it stalls, TLC still checks bounded runs; unbounded proofs would move to
  TLAPS via Quint's TLA+ export, which today needs hand cleanup.
- **Models must be kept finite on purpose.** One early liveness model wrote 920 MB of temporary files before it was
  stopped.

Why not the others as the one framework:
- **P** matches Quint on C and D and has two things Quint lacks (unbounded proofs through PVerifier; PObserve checked
  all 72,650 records of Sahil's real edit log in 4 s). But its exhaustive checker passed the buggy liveness design, it has no tie to Rust, its solver hasn't shipped since 2020, and it's 1.1 GB of .NET and Java.
- **Stateright** let pile's real server code be the model, which is excellent for D. But it can't check "eventually"
  (a naive model made the buggy design pass), has one maintainer and no release in 15 months, and its models are about twice as long.
- **FizzBee** was the easiest to write, but it can't prove anything, an open issue silently dropped states in a pilot,
  and it's slow (3 replicas × 2 inserts didn't finish in an hour).
- **Verus** proves the actual save code, which nothing else does. But it never searches for bugs or prints a trace (it
  only says an invariant isn't kept), has no "eventually", and can't model the server's two stores without writing the
  whole system as a state machine by hand. Worth revisiting later for the log core alone; not as the framework.
- **Lean** is the only route to proving the merge engine converges for every history, and proved both benchmarks for
  any number of devices. But it has no model checker, no tie to the Rust, and 2.8 GB.

## What the bake-off found in pile

| Finding | Found by | State |
|---|---|---|
| A save wrote the page before the log was flushed: after a power cut your own typing came back recorded as another app's change (G2) | Verus, Lean, Quint, P, FizzBee | **Fixed** `f8410dd`, power-cut test |
| The server's pending-change fix could still leave a device told "nothing new" until the next change (slow upload past 30 s, or a restart mid-write, plus a lost notice) | Lean, Quint, Stateright, FizzBee; replayed on real code by Quint and Stateright | **Fixed** `2b9773f`; `specs/server.qnt` S4 holds under fairness, both old routes must fail, traces replayed on the real gateway |
| A removal whose bucket write lands after a fresh Durable Object instance listed the bucket isn't in force in that instance until it's sent again (its remover was told it failed, so acknowledged removals stay out) | `specs/server.qnt` (`BucketIsTruth`), replayed on the real registry | Known; [INFERENCE] whether R2 can land a write after its instance is gone |
| The folder flush after a rename is a plain `fsync`, not `F_FULLFSYNC` (`save.rs:169`) | Stateright, P | Being measured |
| Another app writing in place after pile's swap loses its bytes; on non-Apple disks the check-then-rename window remains | Stateright, FizzBee, P | Known and documented in `save.rs`; no change |
| PObserve checked every chain in Sahil's real edit log (750 chains, 72,650 records): no rule broken | P | — |

## How it lands in the repo

Landed for the server (2026-10-30): `specs/server.qnt`, `crates/pile-specs`, `scripts/check-specs.sh`; how to run
them and what each check shows: [`specs/README.md`](../../../specs/README.md). The plan, as approved:

1. `specs/` at the root: one Quint spec per area (`server.qnt`, `sync.qnt`, `save.qnt`, `writer.qnt`), each property a
   named claim matching `PLAN-guarantees.md` (G1–G8).
2. A replay crate (from the pilot, 537 lines): checker traces drive the real `pile-server` and, once the seam exists,
   pile-core and pile-sync, in `cargo test`.
3. `scripts/check-specs.sh` runs TLC and Apalache; part of the release checks, with the toolchain pinned and installed
   under `~/.cache/pile-formal/quint` (Node, Apalache, a JRE).
4. Shuttle tests beside the writer channel (area B).
5. Order: the server spec first (it's done in the pilot and the server is about to carry real data), then sync, then
   the filesystem seam and the save spec, then Shuttle.

## Code level (proposed 2026-10-30, awaiting Sahil)

Below the specs, the functions that decide whether data is kept or let in: **Verus**, proving pile's own functions
for every input, over Kani, which checks the code as written but didn't finish on pile's targets at useful sizes.
Pilot, results and the crate-by-crate order in [code-level.md](code-level.md); pilots in `pilots/code-level/`.
