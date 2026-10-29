# Stateright as pile's one formal-methods framework

Research for Sahil, 2026-10-29. Candidate: [Stateright](https://github.com/stateright/stateright), a model checker
whose models are plain Rust (a `Model` trait, or actors). The question: can it carry all of pile's formal work
(`docs/PLAN-guarantees.md` §2, areas A–E), and how much of pile's real code can *be* the model rather than a copy?
Pilot: `docs/research/formal/pilots/stateright/` (a standalone Cargo package, not in pile's workspace; nothing in
`crates/` changed). Facts carry a source or a command I ran; `[INFERENCE]` marks what I reasoned but didn't verify.

## Verdict in one paragraph

Stateright is the best fit of any candidate **for the server (D)**: `pile-server` is I/O-free and trait-based, so the
pilot's model *is* pile's code. Every step is a real signed request through `Gateway` → `LocalControl` → `Registry`
over `pile_server::memory::Memory`. Only the Durable Object's 15 lines of wasm-only glue are restated. It found both
known bugs in the old design and passed the fixed one. It also found a **new liveness gap in the fixed design**,
which I then reproduced against the real `Gateway`:

- A manifest write whose body takes longer than `PENDING_GRACE` (30 s), or that spans a DO restart, gets its pending
  change finished early.
- If its answer is then lost, other devices get 304 until the writer sends it again.

It is **adequate for saving (A), the sync protocol (C) and bounded merge checking (E)**, where it works like any
explicit-state checker over a hand-written model, written in Rust. It is **weak for B** and **cannot do E's proof**:

- It can't schedule real threads, so Shuttle stays necessary for the UI ↔ writer channel.
- It has no unbounded proofs.
- Its liveness is thin: `eventually` is checked only at states with no successors, cycles are never treated as
  violations, and there is no fairness (`checker/bfs.rs`, the FIXMEs quoted below). I showed this costs a real
  false "pass" on the old manifest design unless the model is written carefully. It is also
  maintained by essentially one person, with no commit since 2025-07-27.

## What it is (facts)

- A library crate: `stateright = "0.31"`, MIT. Last release 0.31.0, 2025-07-27 (crates.io API). 1,915 GitHub stars,
  11 open issues. Last commit 2025-07-27; the newest PR activity is 2025-12-23 (closed) and 2025-10-17 (open, clippy
  fixes). Contributors: jonnadal 368 commits; the next has 10 (`gh api repos/stateright/stateright/contributors`).
- Its own book: "Stateright is a relatively new framework and will be making breaking API changes leading up to a
  1.0 release" ([getting started](https://www.stateright.rs/getting-started.html)).
- What it offers:
  - Checkers: BFS, DFS, random simulation, and an on-demand/Explorer web UI (`serve`).
  - Symmetry reduction.
  - `always`, `sometimes` and `eventually` properties.
  - An actor layer (`ActorModel`): ordered, unordered or duplicating networks, lossy links, and `max_crashes`. Since
    0.31 also actor storage and recovery (`Out::save`, `on_start(storage)`, CHANGES.md 0.31.0), and `on_random`.
  - Linearizability and sequential-consistency testers (`src/semantics/`).
  - Actors can also be run for real over UDP with JSON messages (`src/actor/spawn.rs:10,90`). pile doesn't need this:
    its protocol is HTTP to a bucket.
- Who uses it:
  - crates.io lists 19 public reverse dependencies. The largest is `concorde` (3,375 downloads), then `raft-lite`
    (1,845).
  - The crate itself shows 791,720 downloads in the last 90 days, which those 19 don't explain.
  - I found no public production user in a web search.
  - `[INFERENCE]` The downloads are CI/mirror traffic or private users; unverified.
- **Liveness, from the source** (`checker/bfs.rs`, 0.31.0):
  - "eventually" property discoveries are only identified at terminal states.
  - Arriving at an already-known state "may be a loop … but for now we just _don't_ treat them as terminal, and tell
    users they need to explicitly ensure model path-acyclicality when they're using eventually properties".
  - A second FIXME: ebits aren't in the fingerprint, "another possible false-negative".
  - There is no fairness construct.
- **Counterexamples aren't always shortest.** BFS keeps the path of the last violating state it pops before stopping
  (`discoveries.insert` overwrites). Observed: the old removal design's "R2 removal undone" first came out at 6 steps
  when a 4-step one exists. The pilot's harness (`src/lib.rs`) re-checks each discovered property alone, which stops
  at its first (shortest) discovery.

## Setup and footprint (measured)

| What | Measured |
|---|---|
| Install | Nothing beyond the Rust toolchain already here (cargo 1.98.1). One crate; its source is 0.98 MB |
| Build dir | `~/.cache/pile-formal/stateright/target`, **170 MB** (release; includes pile-server, pile-protocol's crypto, pile-merge) |
| Cold build of the whole pilot | 32 s wall (`time cargo build --release`, M4) |
| Incremental rebuild of one model | a few seconds |
| Toolchain limit (2 GB) | well under; nothing removed |

## Benchmark 1: the server's two stores

Three files:

- `src/bin/registry.rs`: abstract, both parts.
- `src/bin/registry_real.rs`: part 1 with pile's real code as the model.
- `src/bin/manifest_replay.rs`: part 2's counterexamples replayed against the real `Gateway`.

### Part 1, safety: an acknowledged removal is never undone

- **Old design.** R2's removal note is written by `Registry::remove` (registry.rs:592-603). Then the copy is made
  into DO storage, and a failed copy is only logged. A fresh instance loads its own copy whenever the copy isn't
  empty.
- **Fixed design.** A fresh instance runs `LocalControl::load_reconciled` from R2 (control.rs:106-120, called at
  doorbell.rs:97-98). A request whose copy can't be stored fails with 503 (doorbell.rs:240-242).
- **Faults** (one of each): a DO reset at any point, and a failed copy.
- **Properties:**
  - *an acknowledged removal stays removed* (the benchmark's);
  - *a removal R2 holds is never undone* (stronger: R2 is the truth);
  - plus a `sometimes` check that a removal can be acknowledged at all.

| Run | States (unique) | Check time | Result |
|---|---|---|---|
| abstract, old | 41 (33) | <1 ms | both safety properties fail |
| abstract, fixed | 37 (27) | <1 ms | pass |
| **real code**, old | 56 (33) | 5 ms | both fail |
| **real code**, fixed | 55 (27) | 5 ms | pass |

The real-code counterexample for the benchmark property, as printed. Note names are shortened by the model's
`Debug`: `claim:a1` is the phone's join, `removal` is `s/r/<phone>.json`.

```
0. r2[claim:a0 invite:a0 claim:a1 invite:a1] copy[…same…] instance[…same…] Idle acked=false
   -> RemoveWritesR2      (a real signed POST /v1/devices/<phone>/remove through Gateway::handle)
1. r2[… removal] copy[claim:a0 invite:a0 claim:a1 invite:a1] instance[… removal] WroteR2
   -> CopyFails           (old: logged, answered anyway)
2. … Copied  -> Answer
3. … Done acked=true  -> Reset
4. … instance[down]  -> Start   (old: its own copy, which lacks the removal)
5. r2[… removal] copy[…no removal] instance[…no removal] Done acked=true
   -> BRequest            (a real signed GET /v1/list by the phone: 200)
6. … b_in_after_ack=true b_in_after_r2=true
```

The shortest counterexample for "a removal R2 holds is never undone" is 4 steps: the write, a reset before the copy,
a start from the copy, and the phone is let in. That is the "reset between the two writes" case.

**How the real code is the model.** Stateright needs states it can clone, hash and compare. `LocalControl` holds
locks, and its `Registry` holds a replay window in a `HashSet`, so they can't be the state. A state instead holds
what the stores hold:

- R2's `s/` notes;
- the DO's copy;
- the live instance's notes.

Each step then:

1. rebuilds the real objects from that snapshot (`Registry::from_notes`, which is the server's own start path, over
   a fresh `Memory`);
2. sends one real Ed25519-signed request to `Gateway::handle` (`futures::executor::block_on`);
3. reads the stores back.

The two devices are joined at set-up by the real setup-invite flow (`src/real.rs`). Only the DO glue is restated:

- old: "load the copy if it isn't empty";
- fixed: `load_reconciled` (real), then `keep` (copy := instance).

That glue is wasm-only (`worker` crate) and so can't run natively. What rebuilding loses is the in-memory state not
in the snapshot: the replay window and the manifest generation. That is harmless for this property, and a real
limit for others (below).

### Part 2, liveness: every manifest written is eventually listed by every device

`registry.rs` `Manifests` covers:

- a writer W with the steps `manifest_begin` → R2 put → `manifests_changed` (gateway.rs:202-214);
- two listening devices whose `If-None-Match` gets 304 when the generation matches and nothing is pending
  (gateway.rs:262-270);
- the grace finishing a stale pending change inside `auth` (control.rs:175-192, 199);
- a fresh instance finishing stored pending changes at once (control.rs:158-163);
- faults (one each): the request dropped after the bucket took the write, and a DO reset.

Because `eventually` is checked only at dead ends, fairness has to be made finite by hand:

- each device gets a bounded number of early polls;
- a `Quiet` step stops all faults once the writer has settled;
- every device must then poll once more (`FinalPoll`).

On this model, a poll after quiet that returns 304 is exactly the lasso "304 forever": the state doesn't change.

| Run | States (unique) | Result |
|---|---|---|
| old, writer retries after a lost answer | 592 (321) | **fails**: Put → DropAfterPut → Retry (412 moves nothing) → … → 304 for both devices |
| fixed, writer retries | 3,152 (1,629) | pass |
| **old, unbounded polls (the naive model)** | 183 (72) | **passes: a false negative.** Every 304 is a self-loop, so no state is terminal and `eventually` is never judged |
| fixed, writer gone after the lost answer | 2,202 (1,181) | **fails: new finding**, below |
| fixed, writer gone, grace can't expire | 1,161 (615) | **fails** through the DO-reset variant of the same window |

All runs took under 2 ms.

**New finding: the fixed design can still miss a manifest.** The shortest counterexample is 9 steps:

1. `manifest_begin` (pending).
2. 30 s pass while the body is still arriving.
3. Another device's listing runs `finish_stale` (control.rs:175-192). The generation moves on, nothing is pending,
   and the device lists `m/` *before* the write lands and keeps the new ETag.
4. The write lands in R2.
5. The answer is lost (request dropped), so `manifests_changed` never runs.
6. That device now gets 304 for a manifest R2 holds.

The second variant: the DO restarts between begin and put, `restore_pending` finishes the change at once, a device
lists, the write lands, and the answer is lost.

It heals when the writer sends the write again: 412 → `manifests_changed(ring = false)` moves the generation
(gateway.rs:211). It also heals when any other manifest changes. So G5 holds if the writer keeps syncing. The
benchmark's property ("every manifest written is eventually seen") doesn't hold if the writer goes away.

`manifest_replay.rs` replays both traces against pile's **real** `Gateway` + `LocalControl`. The request is a real
future, polled by hand. A bucket wrapper holds the `m/` write until the script lets it land, then never answers,
and the future is dropped. "Old" is the real gateway behind a `Control` wrapper that keeps the old contract: no
`manifest_begin`, and only a write that was answered moves the generation.

```
-- old contract, answer lost after the write      t+41 304, t+600 304, retry 412, t+602 304   (missed forever)
-- fixed, answer lost after the write             t+41 200 lists the manifest                   (fixed)
-- fixed, upload longer than PENDING_GRACE, answer lost
   t+31  phone lists (upload going on): 200, without it
   t+41  phone lists: 304        t+600: 304
   t+601 the Mac sends it again: 412      t+602: 200, lists the manifest
```

`[INFERENCE]` Manifests are small, so it takes a stalled connection rather than a slow link. One fix would be to
finish a stale change only once the bucket shows the name (one `get`), or after the longest a request can live,
rather than after 30 s. Not built: no changes to `crates/`.

## Benchmark 2: saving under power loss (`src/bin/save.rs`)

**The save steps, in pile's order** (doc.rs:603-637, save.rs:120-171):

1. Append the log record (`catch_up`, doc.rs:606).
2. Flush the log (doc.rs:610, `F_FULLFSYNC`, save.rs:26-36).
3. Write the temp file and flush it.
4. Swap it in (`renamex_np(RENAME_SWAP)`, save.rs:238).
5. Flush the folder (save.rs:169, checked at doc.rs:628).
6. Acknowledge.

**Power loss**, which can happen before any step:

- the log's unflushed record is lost, torn (`scan` cuts it: log.rs:429-474) or kept;
- the temp file's unflushed bytes are lost, partly kept or kept;
- an unflushed rename does or doesn't survive.

**Recovery:** the log's text wins over the file (doc.rs:311-389, `Recovery::Unsaved`).

**Properties:**

- G1: an acknowledged save survives;
- the page is old or new text, never a mix;
- G2: the page never holds text the log can't give back;
- the `.md` file of an acknowledged save is current (the weaker promise).

| Variant | States (unique) | Fails |
|---|---|---|
| pile's order | 21 (18) | nothing |
| bug: acknowledged before the log's flush | 23 (19) | **G1** (LogAppend → Ack → power loss, log lost), and file-current |
| bug: renamed before the log's flush | 37 (24) | **G2** (rename kept, log lost) |
| bug: renamed before the temp file's flush | 29 (24) | **never a mix** (rename kept, temp bytes lost), and file-current |
| acknowledged before the folder's flush | 22 (19) | file-current only. G1 holds, because the log already has the text |
| pile's order, the folder flush not reaching the disk | 23 (20) | file-current only |

Each ran in about 1 ms. Counterexamples are one line per step, for example
`Do(LogAppend) → Do(Ack) → PowerLoss { log: Lost, temp: Kept, rename_kept: false }`. Two of these results are
findings in their own right:

- **The suggested "ack before the folder flush" bug isn't a data-loss bug in pile's design.** The log, flushed
  first, carries the text, and the model says so. It only breaks the separate promise that the `.md` file is
  current.
- `[INFERENCE]` **The folder flush is a plain `fsync` on macOS.** `File::open(dir).sync_all()` is at save.rs:88 and
  :169. The plan itself measured that `fsync` "does not reach the disk on macOS" (PLAN-guarantees.md §1). So after
  an acknowledged save, the rename may survive a power loss only after the *next* `F_FULLFSYNC` (the next log
  flush). The last variant shows that loses nothing, but the file-current promise needs `F_FULLFSYNC` on the folder.
  Whether APFS honours that on a directory fd is not verified here.

**Another app between any two steps** (`OutsideEdit`, same file). Files are tracked by identity. The other app
either renames a new file over the page, or opens the page's file and later writes into it.

| Variant | States (unique) | Result |
|---|---|---|
| Apple swap + check (save.rs:238-270) | 32 (26) | G7 holds for renames. **Fails** for an app that opened the file before the swap and writes in place after pile's check: its bytes go to the swapped-out file pile then removes |
| check then rename (other filesystems, save.rs:283-291) | 28 (26) | **Fails**: First → TheyReplace → Second, the race the code's own comment names (save.rs:289) |

**Tie to real code for A: none in this pilot.** pile-core calls `std::fs` directly; there is no filesystem trait
(the plan's §6 seam). With that seam, a simulated filesystem could be Stateright's state. But `Doc` keeps in-memory
state (`pending`, `unsaved`, the open log), and the writer is a thread, so "rebuild from the snapshot each step"
would only work at whole-operation granularity. `[INFERENCE]` That still gives crash-at-every-syscall exploration
if the simulated filesystem records each call and the crash states are enumerated ALICE-style. Stateright would
then just be the enumerator.

## Areas B and E, with probes

**B: UI ↔ writer** (`src/bin/pad_writer.rs`, 190 lines of code). The pad's batches go out as `apply`, and as
`replace` after a failure (pad.rs:1302-1338, 1735-1772). The writer side is `Updates`
(writer.rs:316-357), with one injected `apply` failure.

| Run | States (unique) | Result |
|---|---|---|
| pile | 5,050 (2,393) | pass |
| bug: pad doesn't resend after `Failed` | 2,911 (1,302) | fails in 6 steps |
| bug: writer counts a batch made on a failed one as held | 5,294 (2,509) | **not caught** |

The last bug isn't caught because, in this abstraction, the pad's `Failed` handler always runs before the stale
`Saved` can match `sent`. Either the writer's guard (writer.rs:339) is defence in depth, or the model is too coarse.
This is a probe result, not a recommendation.

**Facts on what Stateright can't do for B:**

- It can't run or schedule pile's threads. The writer is a real `std::thread` with `std::sync::mpsc` and
  `parking_lot::{Mutex, Condvar}` (writer.rs:16-20).
- pad.rs is a GPUI entity, not `Send`.
- So the model above is a hand restatement, and an E5-style bug in the *real* interleaving is out of its reach.

**What it would replace, and can't:**

- [Shuttle](https://github.com/awslabs/shuttle): 0.9.9 released 2026-10-29, Apache-2.0, 1,108 stars, weekly
  releases in October 2026 (crates.io). It runs the real code with randomized or DFS schedules, given its
  `shuttle::sync` and `shuttle::thread` types.
- [Loom](https://github.com/tokio-rs/loom): 0.7.2 from 2024-04-23, last commit 2026-02-20, MIT. It explores
  interleavings exhaustively, with bounds.
- Both need the writer's sync primitives behind a `cfg` alias. `parking_lot` has no Shuttle/Loom equivalent
  `[INFERENCE: checked by name only]`.
- Stateright has nothing comparable. **Rating: Weak.**

**E: merge** (`src/bin/merge_probe.rs`, 124 lines of code). The **real** `pile_merge::Doc` and
`reference::Reference` run inside the checker. The setup:

- three writers, one-character edits, texts of at most three characters, directed syncs of everything missing;
- each replica keeps its edits in arrival order as hashable tuples, and each step rebuilds its `Doc`;
- properties: replicas with the same edits hold the same text, and the engine's text equals the reference's.

| Bound | States (unique) | Time |
|---|---|---|
| 1 edit each, unbounded | 5,614 (2,050) | 0.05 s |
| 2 each, 6 steps | 30,808 (18,446) | 0.9 s |
| 2 each, 7 steps | 163,153 (94,153) | 6.4 s |
| 2 each, 8 steps | 807,592 (465,781) | 41 s |
| 2 each, unbounded | did not finish in 30 min | — |

All runs passed.

- The state count grows about 5× per step.
- `tests/exhaustive.rs` covers 6 steps "minutes" (its own `#[ignore]` note). It explores each history without merging
  duplicates, inserts `a`/`b` rather than one letter per writer, and also checks diamond-types.
- So the worlds are close but not equal, and the timings aren't comparable one for one.

What Stateright adds over that test: duplicate states merged, BFS's shortest counterexample, and the Explorer. What
it can't add: "converges for **every** history". **Rating: Adequate for bounded checking, No for the proof.**

## How much of pile's real code can be the model

| Crate | Can it be the model? | What it takes |
|---|---|---|
| `pile-server` (Gateway, LocalControl, Registry, Memory) | **Yes, done**: `registry_real.rs`, `manifest_replay.rs` | Rebuild from a hashable snapshot each step. Every await is one step at most: a future isn't `Clone`, so mid-request interleavings can't be enumerated as states, only replayed by hand as `manifest_replay.rs` does |
| `pile-server-worker` DO glue (doorbell.rs:83-182) | No: wasm-only (`worker` crate) | Restated, ~15 lines. `[INFERENCE]` Moving `load`/`keep` into pile-server behind a small `Storage` trait would make it real too |
| `pile-protocol` | Yes (pure; signing used in every step) | — |
| `pile-sync` (`Sync` over `Store`, store.rs:12-27) | Partly. `Store` is a sync trait, but devices keep their state as files through `std::fs`, and push/pull run in parallel threads (`PARALLEL` 8) | A simulated filesystem, and snapshots of whole pile folders as state. `[INFERENCE]` Too heavy; the seeded `tests/simulation.rs` (12 seeds × 70 steps) is the better tool for the real code, with Stateright for an abstract protocol model |
| `pile-core` (save, log, writer, doc) | No: `std::fs` direct, a writer thread | The §6 filesystem seam, and only at whole-operation granularity |
| `pile` (pad.rs) | No: GPUI, not `Send` | — |
| `pile-merge` | **Yes, done**: `merge_probe.rs` | `Edit` re-encoded as tuples (it isn't `Hash`) |

## Area by area

| Area | Rating | Why |
|---|---|---|
| A. Saving, edit log | **Adequate** | Benchmark 2 was quick and caught every injected bug, plus the real G7 race on non-Apple filesystems. But the filesystem model is hand-written, as in any spec language, and pile-core has no seam for the real code. Torn-record/offset reasoning over bytes "for all inputs" is Kani's job, not this |
| B. UI ↔ writer | **Weak** | Only a hand restatement of the protocol; no real threads. Shuttle does this, Stateright can't |
| C. Sync protocol | **Adequate** | An abstract model in plain Rust, with network, crash and storage semantics in the actor layer. Liveness (G5) only by the terminal-state encoding; no "any number of devices". The real `Sync` is too stateful to rebuild each step |
| D. Sync server | **Strong** | Real code as the model; both known bugs found, the fix passed, and a new gap found and reproduced on real code. Weakness: liveness needs the hand-made fairness encoding, or a false pass follows |
| E. Merge | **Adequate (bounded) / No (proof)** | Real engine and reference run inside the checker; bounded only |

## Learning curve, readability, who maintains it

- **Learning curve.** The models are Rust: `init_states`, `actions`, `next_state`, `properties`. There is no new
  syntax for Sahil. `[INFERENCE]` For a Rust programmer, a day to the first model.
- **Readability.** Models are imperative (a `match` on actions) rather than declarative. The removal part of
  `registry.rs` is ~120 lines of code. `[INFERENCE]` A Quint spec of the same is roughly half that.
- **Writing the specs.** The subtle part is liveness: knowing to bound polls and add the `Quiet`/`FinalPoll` steps.
  Without that, a model "passes" a design with a known bug (the naive run above).
- **Counterexamples.** One line per step: the action, then the whole state's `Debug`. They are readable with a short
  custom `Debug` (as in `registry_real.rs`), and noisy without one (`registry.rs`). The Explorer UI (`serve`) wasn't
  exercised.
- **Maintenance risk.** `[INFERENCE]` It is mostly one maintainer, the API is self-declared unstable before 1.0, and
  the 15 months since the last commit make this the main long-term risk. The crate is small (0.98 MB of source) and
  MIT, so vendoring or forking it is realistic.

## Effort (measured in this session)

All checks below ran in under 10 ms, except the merge probe.

| Pilot file | Lines of code (no comments/blank) | Time to write `[agent wall time, approx.]` | Check | Code tie |
|---|---|---|---|---|
| `registry.rs` (B1 both parts, abstract) | 352 | ~25 min | <2 ms per run | none (abstract) |
| `registry_real.rs` + `real.rs` | 190 + 76 | ~30 min | 5 ms | **is** the real code |
| `manifest_replay.rs` | 129 | ~20 min | instant | real code, trace replayed by hand |
| `save.rs` (B2 + other app) | 276 | ~30 min | ~1 ms | none (no filesystem seam) |
| `pad_writer.rs` | 190 | ~15 min | 2 ms | none |
| `merge_probe.rs` | 124 | ~15 min | 0.05–41 s | **is** the real code |
| `lib.rs` harness | 62 | ~10 min | — | — |

`[INFERENCE]` Allow 2–4× for someone new to Stateright.

## CI cost

- It is a dev-dependency and `#[test]`s (`checker.assert_properties()`). No JVM, Node or second toolchain.
- Measured: a cold release build of the pilot takes 32 s, and every benchmark model checks in milliseconds.
- `[INFERENCE]` Under a minute of CI on top of an existing Rust build. Growing merge bounds is the only thing that
  costs: about 6.5× per step.

## Unbounded proof, liveness, fairness

- **Unbounded proof:** none. It only enumerates states (BFS, DFS) or samples them (simulation).
- **Liveness:** `eventually` is checked at terminal states only; cycles are not violations (bfs.rs FIXMEs). There is
  no fairness and no LTL. Liveness has to be encoded by hand as bounded liveness on an acyclic model.
- **Any number of devices or edits:** no.

## If forced to pair it

- **Shuttle (for B).** This is the pairing that matters, because Stateright simply can't do B. It is Rust, a library,
  Apache-2.0, AWS-maintained and releasing weekly. It breaks "one framework" but not "one language or toolchain":
  the same `cargo test`, the same CI.
- **Lean (via Aeneas), or Verus, for unbounded proofs.** G4 "converges for every history" and "any number of devices"
  are out of reach of every model checker. That second pairing is a deliberate later step (PLAN §6.7), not something
  Stateright can be stretched to.
- `[INFERENCE]` If Sahil wants one framework that also does liveness properly, Quint/TLA+ (TLC with fairness) beats
  Stateright on C and D's liveness, and loses on the code tie for D.

## Facts vs inference

- **Facts** (ran it or read it): every state count, timing and counterexample above; the real-code reproduction of
  the grace-window gap; the liveness FIXMEs and the discovery overwrite in `bfs.rs`; release dates, stars and licences
  (crates.io API, `gh api`, 2026-10-29); the folder flush being `sync_all` (save.rs:88, 169).
- **`[INFERENCE]`:**
  - the effort multipliers and the CI estimate;
  - Quint being shorter;
  - the cause of the download count;
  - how rare the stalled-manifest case is, and the fix sketch;
  - whether `F_FULLFSYNC` on a directory makes the rename durable;
  - `parking_lot` support in Shuttle/Loom;
  - the pile-sync and pile-core real-code feasibility.

## Reproduce

```
cd docs/research/formal/pilots/stateright
export CARGO_TARGET_DIR=~/.cache/pile-formal/stateright/target
cargo run --release --bin registry         # B1 abstract, both parts, all variants
cargo run --release --bin registry_real    # B1 part 1, pile-server's real code as the model
cargo run --release --bin manifest_replay  # B1 part 2 traces against the real Gateway
cargo run --release --bin save             # B2 + another app
cargo run --release --bin pad_writer       # area B probe
cargo run --release --bin merge_probe -- 2 7   # area E probe: edits per writer, depth
```

Remove with `rm -rf ~/.cache/pile-formal/stateright` (170 MB).

## Sources (read 2026-10-29)

- crates.io API: [stateright](https://crates.io/crates/stateright), [shuttle](https://crates.io/crates/shuttle),
  [loom](https://crates.io/crates/loom) (versions, dates, licences, downloads, reverse dependencies).
- GitHub ([stateright](https://github.com/stateright/stateright), [awslabs/shuttle](https://github.com/awslabs/shuttle),
  [tokio-rs/loom](https://github.com/tokio-rs/loom)) via `gh api`: stars, last commits, contributors, PRs.
- [Stateright book, getting started](https://www.stateright.rs/getting-started.html) (the pre-1.0 API warning).
- stateright 0.31.0 source: `src/checker/bfs.rs` (eventually and discovery handling), `src/actor.rs`,
  `src/actor/model.rs` (crashes, lossy networks, storage), `src/actor/spawn.rs`, `src/semantics/`, `CHANGES.md`.
