# Lean 4 as pile's one formal-methods framework

Candidate: [Lean 4](https://lean-lang.org/) for every spec and proof. [Aeneas](https://github.com/AeneasVerif/aeneas)
translates safe Rust into Lean, `decide` and `bv_decide` (LeanSAT) handle bounded and bit-level goals, and a small
explicit-state checker written in Lean finds counterexamples. Written 2026-10-29. Pilots are in
`docs/research/formal/pilots/lean/` (a Lake project with no dependencies; `aeneas/` holds the Aeneas probe). Measured
facts are marked as such or carry a source; `[INFERENCE]` marks reasoning or estimates.

## Verdict in one paragraph

Lean is the strongest candidate for **proving designs, for any number of devices and any history, including
liveness**. Both benchmarks were modelled and proved. Benchmark 1: the fixed registry's safety, and the manifest
liveness under a stated assumption. Benchmark 2: the save sequence, for every number of saves and every crash point.
Every injected bug and both old server bugs came out as kernel-checked counterexample theorems. The model also found a
case the fix doesn't cover (below). Lean is weak on three fronts:

- **Nothing ties a Lean model to the Rust we ship.** No trace format (ITF or similar), no test replay, nothing for real
  threads (area B). Aeneas reaches only pure, safe, single-threaded Rust: it couldn't translate the merge reference as
  written (two functions failed, most others rest on library axioms), and it needs Mathlib to check its output.
- **It has no model checker.** I wrote one, about 50 lines.
- **The toolchain alone is 2.8 GB on disk**, over the 2 GB budget. It was removed after the pilot.

If pile wants one framework for **proofs**, Lean (or Verus, for code-level work) is it. If it wants one framework that
also **explores** behaviours and links to tests, Lean isn't it without a second tool.

## Facts: setup and footprint (measured)

| Item | Value |
|---|---|
| Toolchain | Lean v4.35.0 (released 2026-10-12; v4.36.0-rc2 on 2026-10-27), installed with elan into `~/.cache/pile-formal/lean` |
| Download | 570 MB (`lean-4.35.0-darwin_aarch64.tar.zst`, GitHub release asset); 2 min here |
| On disk | **2.8 GB** (`lib/lean` 2.6 GB: `.olean.private` 1.3 GB, `.ir` 369 MB, `.olean` 338 MB, `.ilean` 89 MB, static libs 262 MB; bundled LLVM/clang dylibs 140 MB). Nothing safe to trim gets it under 2 GB: `.olean.private`/`.olean`/`.ir` are needed to import and `#eval` [INFERENCE] |
| Status now | **Removed** (over budget). To rebuild the pilot: `curl -sSfL https://raw.githubusercontent.com/leanprover/elan/master/elan-init.sh \| ELAN_HOME=~/.cache/pile-formal/lean/elan sh -s -- -y --no-modify-path --default-toolchain none`, then `lake build && .lake/build/bin/check` in the pilot folder |
| Mathlib | Not installed, and the pilots don't need it. The Aeneas Lean library needs it (`backends/lean/lakefile.lean`: `require mathlib … @ "v4.35.0"`) [INFERENCE: several GB more of build cache] |
| Aeneas probe | charon 38 MB, aeneas 543 MB (466 MB of it a prebuilt Lean cache), Charon's pinned rustc nightly-2026-09-17 470 MB (minimal profile, private `RUSTUP_HOME`, removed afterwards). **594 MB left** in `~/.cache/pile-formal/aeneas` |
| Licences | Lean, Aeneas, Veil: Apache-2.0 (GitHub API) |

## Facts: maturity (sources, 2026)

- **Lean 4**: a stable release every month (v4.35.0 on 2026-10-12, release candidates in between); 9,741 GitHub stars;
  at least 100 commits in the 30 days to 2026-10-29 (the API page cap) ([GitHub](https://github.com/leanprover/lean4)).
  It is run by the Lean FRO. [lean-lang.org](https://lean-lang.org/) lists AWS Cedar, Aeneas, Veil, ArkLib and Mathlib
  as its showcase projects. Every monthly release can break proofs; pinning `lean-toolchain` contains that, but each
  upgrade costs some fixing [INFERENCE from the release cadence; not experienced in this pilot].
- **Aeneas**: nightly binary releases (nightly-2026.10.29); 1,117 stars; 79 commits in the last 30 days. In production
  at Microsoft for SymCrypt's Rust cryptography
  ([MSR blog](https://www.microsoft.com/en-us/research/blog/verifying-rust-cryptography-in-symcrypt-from-standards-to-code);
  [arXiv 2609.15648](https://arxiv.org/abs/2609.15648), Sept 2026); Runtime Verification reports using a Rust-to-Lean
  pipeline ([arXiv 2605.30106](https://arxiv.org/html/2605.30106)).
- **Veil**, a Lean framework for transition systems: SMT-backed invariant checking, explicit-state `#model_check`,
  bounded `sat trace`/`unsat trace`. It does **safety only; liveness is "in the future"**, and 2.0 is a pre-release
  "with quite a few bugs and rough edges" ([veil.dev/docs](https://veil.dev/docs/); CAV 2025,
  [paper](https://dl.acm.org/doi/10.1007/978-3-031-98682-6_2)). It pins Lean v4.32.0 (its `lean-toolchain`), a second
  ~2.8 GB toolchain, so **it was not tried**. The pilot uses plain Lean, which is what Veil compiles down to.

## Benchmark 1: the server's two stores

### Safety: once a removal is acknowledged, that device never gets in again (`Pilot/Registry.lean`)

The model is a step function over `{r2, copy, mem, inflight, acked, letIn}`, with device sets as `D → Bool` for any
device type `D`. The actions are a fresh DO instance loading, `remove d` (R2 note, then memory), the copy succeeding or
failing, a DO reset (in-flight requests die), and a request from `d`. `letIn` is a ghost flag, set when a device whose
removal was acknowledged gets through.

| Design | Result (measured) |
|---|---|
| Old: load the DO's copy; a failed copy only logged | **Counterexample**, checker (two devices, 53 states, shortest at depth 6) and kernel (`old_unsafe`, by `decide` on the trace): `load, remove d, copyFail d, reset, load, request d` |
| Fixed: rebuild from R2 (`control.rs:106-120`); a failed copy fails the request (`doorbell.rs:240-241`) | **Proved for any number of devices and any history** (`fixed_safe`). The inductive invariant: acked ⇒ in R2; in flight ⇒ in R2; a loaded registry contains R2's removals. Checker: 25 states, none bad |

### Liveness: every manifest written is eventually seen (`Pilot/Manifests.lean`)

Generations are abstracted to `cur d` ("the device's next conditional listing may get 304") and `behind d` ("R2
holds a manifest `d` hasn't listed"). A run is `σ : ℕ → S` with its actions. Fairness ("every device keeps
polling") and "eventually" are defined by hand in about 15 lines; Lean has no temporal logic built in.

| Design | Result (measured) |
|---|---|
| Old: no pending record | **Counterexample**: a reachable state where polls answer 304 forever while the device is behind, turned into a fair infinite run that never delivers (`old_fails`). Trace: `poll, begin, write, lose` |
| As built | **Counterexample, two faults** (`built_fails`): `begin, reset, poll, write, lose`, and also `begin, grace, poll, write, lose` (checker, 63 states) |
| As built, assuming no DO restart and no grace expiry between a change's begin and its put landing | **Proved for any number of devices** (`builtQuiet_delivers`): under fair polling, every device behind R2 is later caught up. Nothing else is assumed: no further writes, no restarts. Checker: 50 states, none stuck |

**What the built design misses** (found by the model; matches the code as read, not reproduced in a test):

1. `manifest_begin` is stored (`gateway.rs:205`, `control.rs:203`).
2. The pending change is then finished early, before the put has landed. Two ways:
   - The DO restarts, and the fresh instance finishes the stored pending change at once (`control.rs:158-163`,
     `doorbell.rs:104`).
   - The put is slower than `PENDING_GRACE` (30 s; a 32 MiB body on a slow link), and the next request finishes it as
     stale (`control.rs:174-192`).
3. Another device lists now: no pending change, a new generation, the manifest not there yet.
4. The put lands.
5. Its `manifests_changed` is lost (the Worker out of time, the client hanging up).

From then on that device gets 304 (`gateway.rs:258-269`) until something else moves the generation. The grace rule's
own comment says "the write either landed or didn't" (`control.rs:9-11`), and that is the assumption that fails: when
the grace runs out, the write may still be in flight.

[INFERENCE] It heals:

- when any later manifest change bumps the generation;
- when the DO restarts again (a new epoch);
- at the device's next process start (its kept listing lives in `ServerStore`'s memory, `pile-sync/src/server.rs:412-430`).

A periodic unconditional listing, or a server that won't answer 304 to an ETag older than the longest possible write,
would make the property hold under fairness alone. That variant wasn't modelled.

## Benchmark 2: saving under power loss (`Pilot/Save.lean`)

The model covers every save of versions 1, 2, 3, … with a power loss possible between any two steps:

- Unflushed log records may be lost, kept or torn; a torn tail is cut on open, so any prefix between the flushed and
  written lengths can survive (G3).
- Unflushed file data may come back whole or as a mix.
- A rename is atomic but not durable: after a power loss the name holds either what it held at the last folder flush
  or what it holds now.
- Recovery is pile's own (`log.rs:848-875`):
  - a page equal to the log's text, or to its last `saved` record, gives the log's text;
  - any other page is taken as an outside edit.

Four properties are checked after recovery:

- **acked**: no acknowledged version lost;
- **mixed**: the page is never a mix;
- **ahead** (G2): the page never holds what the log can't reproduce;
- **flushed** (G1): no flushed edit lost.

| Sequence | Result (measured) |
|---|---|
| Correct: append, flush log, write temp, flush temp, rename, flush folder, `saved`, flush log, ack | **Proved for every number of saves and every crash point** (`correct_safe`, via an exact description of the reachable states `canon`). Checker: 36 states (three saves), none bad |
| Ack before the log flush | Counterexample: `append, ack`, power lost, the record lost: "acked: version 1 was acknowledged, recovery gives 0" |
| `saved` record flushed before the folder flush | Counterexample: the rename lost, the log says 1 was saved, the old page is taken as an outside edit over a flushed edit ("flushed: edit 1 was flushed, recovery gives 0") |
| Temp file never flushed | Counterexample: "mixed: the page is neither the old nor the new text" |
| Ack before the folder flush (but `saved` after it) | **No violation**: the log covers it. The folder flush matters only for ordering the `saved` record, not for the ack. A model shows this; a test wouldn't |
| **pile today** (`doc.rs:497` records unflushed → `doc.rs:613` swap and folder flush → `doc.rs:627-628` `saved` + flush → `writer.rs:284` `Saved`) | Counterexample to **G2 only**: `append, writeTmp, flushTmp, rename`, power lost: "ahead (G2): the page holds version 1, the log only 0". The text survives (recovery records it as an outside edit, `log.rs:866`), but it is attributed to another app, and G2 as worded in `PLAN-guarantees.md:42` doesn't hold under power loss. A log flush before `save::replace` fixes it. Verus found the same order independently (`verus.md`) |

## The results in the bake-off's terms

| | B1 safety | B1 liveness | B2 |
|---|---|---|---|
| Lines (non-blank) | 200: model ~100, proof ~85, counterexample ~30 | 221: model ~110, proof ~75, counterexamples ~60 | 216: model, recovery, properties ~150; proof ~55 |
| Shared | `Check.lean` 53 (the BFS checker), `Main.lean` 40 (prints traces) | | |
| Time to write (this agent) | ~25 min, compiled first time | ~30 min, one fix (two tactic lines) | ~35 min, compiled first time |
| Time to check (measured) | 2.0–3.3 s elaboration and kernel | 2.6–2.8 s | 6.3 s |
| Whole project | clean `lake build`: 19.6 s wall, 609 MB peak memory; the checker runs every model in 45 ms | | |
| States (checker, two devices / three saves) | old 53, fixed 25 | old 34, built 63, builtQuiet 50 | 36 per sequence, ≤ 4 crash outcomes each |
| Proof effort | one invariant, 65 lines of case analysis (`simp`, `split`) | one invariant plus a 15-line liveness argument | an exact reachable-state description plus `omega`; mostly automatic |

On time to write: [INFERENCE] for a person new to Lean, multiply by a lot. The models are easy; the tactic proofs
need practice (`simp`/`split`/`rcases`/`omega` and reading goal states). A week to be productive, more to be fluent.

**How readable the counterexamples are.** The checker prints the action list and what broke, for example:

```
pileToday (0 ms)
  violation after 4 steps:
    Save.Op.append
    Save.Op.writeTmp
    Save.Op.flushTmp
    Save.Op.rename
  power lost here, 1 log records left, page Save.Page.text 1: ahead (G2): the page holds version 1, the log only 0
```

The kernel versions are a named list (`oldBug`, `builtBug`) plus a one-line theorem. Both are short and plain. Lean
itself never produces a counterexample: a failed proof shows the stuck goal, which you then have to read.

## Tie to the real Rust

| Mechanism | Status |
|---|---|
| Trace replay into Rust tests | **None built in.** No ITF. The checker's traces could be printed as JSON (`deriving ToJson`, in the toolchain) and replayed by a hand-written Rust harness [INFERENCE: a day or two per model] |
| Code-level verification | **Aeneas only, and only for pure safe Rust.** `save.rs`/`log.rs` (I/O, `libc`, `unsafe` `renamex_np`), `writer.rs`/`pad.rs` (threads, channels), `pile-server` (async traits, `Mutex`), `pile-sync` (I/O, threads) are all out of reach as written [INFERENCE from Aeneas's documented scope plus the probe's errors; only `reference.rs` was tried] |
| Small functions | `bv_decide` proved `is_continuation` (`reference.rs:338-340`) equal to a byte range, and `Bits::set`/`has` on a 64-bit word (`reference.rs:32-41`), in 1.4 s (`Pilot/Bits.lean`). The statements are typed in by hand; nothing ties them to the Rust except Aeneas |
| Model ↔ code drift | Nothing detects it. Each model cites `file:line`, and that is all |

## Aeneas on pile-merge's slow reference (area E): would it translate?

**Not as written.** The probe ran Charon 0.1.301 and Aeneas nightly-2026.10.29 on a scratch copy holding `lib.rs`'s
types and `reference.rs` (details and verbatim errors in `pilots/lean/aeneas/NOTES.txt`):

| Version | Charon, Aeneas | Output |
|---|---|---|
| Unmodified | 1.9 s, 35.7 s | 3,149 lines; **55 axioms, 2 `sorry`** |
| Same algorithm; loops instead of iterators, `Vec` instead of `BTreeMap` | 1.3 s, 64.9 s | 2,367 lines, 13 axioms (all `String`, `sort`, `from_utf8`) |
| Plus bytes instead of `String`, insertion sort | 2.4 s, 81.5 s | 2,401 lines, **0 axioms, 0 `sorry`** |

What failed in the unmodified run:

| Function | What happened |
|---|---|
| `add` (`reference.rs:84-206`) | Became an axiom: "Returns inside of nested loops are not supported yet" |
| `split_runs` (315-335) | Its body is `sorry` (an Aeneas internal error) |
| `Writer::is_valid` | An axiom: "Arrow types are not supported yet"; it passes `char::is_control` as a value |
| Everything that uses `BTreeMap`, iterator adapters or `String` | Translated, but calls library axioms (no models for them) |

The output was read, not type-checked: that needs Mathlib.

[INFERENCE] What a convergence proof would take on top:

1. Prove the rewrite equivalent to the real reference, or adopt it as the reference.
2. Prove no index or `+1` fails, using invariants on `Reference`.
3. Lift about 25 loops to list functions, each with its own lemma.
4. Then the actual theorem: any parent-respecting arrival order gives the same `order`, about the YjsMod/FugueMax
   integration rule.

This is research-scale work: months, on the scale of the published Fugue/RGA proofs (Gomes, Kleppmann et al. did RGA
in Isabelle). Lean is still the best place for it among these candidates, because an unbounded proof is what the
existing exhaustive tests can't give.

## Area-by-area suitability

| Area | Rating | Why |
|---|---|---|
| **A** Saving and the edit log | **Adequate** | Strong for the *sequence*: B2 proved for every crash point and number of saves, with pile's real recovery rule, and it found the G2 order issue. Weak for the *code*: Aeneas can't take `save.rs`, `log.rs` or `doc.rs` (I/O, `unsafe`, `libc`); only pure helpers (offsets, encode/decode, scan) could go through, after rewriting, or as `bv_decide` lemmas typed in by hand. No trace replay. Outside edits (G7) fit the same model as another actor [INFERENCE] |
| **B** UI ↔ writer threads | **Weak** | It can model the channel protocol abstractly (batches, `Failed`, resend), like any spec language. It has nothing for interleavings of the real `pad.rs`/`writer.rs` threads: no scheduler, no Rust concurrency in Aeneas. The E5 bugs here (a version gap, a batch never resent) live in code details a hand model can miss. Not probed beyond this |
| **C** Sync protocol | **Adequate** | Unbounded safety (G5, G8) and liveness proofs are possible, as B1 shows. Exploration is a hand-written BFS, and `tests/simulation.rs` stays the only thing running the real code. No link between them. Veil would add SMT-automated invariant checking once out of pre-release. Proofs over a bigger protocol take weeks [INFERENCE] |
| **D** Sync server | **Strong** (design) | Both old bugs found, both fixes proved (one under a stated assumption), and a new two-fault liveness gap found, all in about 420 non-blank lines with seconds of checking. The code tie is nothing (async Rust) |
| **E** Merge engine | **Strong** (as a proof route), **Weak** (bounded checks) | The only candidate here that can carry "converges for every history" to the code, through Aeneas. But it takes a rewrite, Mathlib, and months. For bounded exhaustive checks, `decide` is far too slow and `native_decide` trusts the compiler; the existing Rust exhaustive tests are better and stay |

Ratings across the candidates: Lean is the best *prover* and the weakest *explorer*. Every bug in this pilot was found
by a checker or a counterexample I wrote by hand. Lean proved the fixes; it didn't find the bugs.

## Probes for B and E

- **B**: no probe. There is nothing to run. [INFERENCE] A Lean model of the `pad.rs` → `Writer` channel (batch
  numbers, `Failed`, `replace` to settle) would be a step function like `Manifests.lean`, about 150–250 lines with its
  proof. It would check the design, not the threads.
- **E**: the Aeneas probe above, and `bv_decide` on `reference.rs`'s bit helpers. A bounded convergence check inside
  Lean wasn't tried. Kernel `decide` over histories of 3 writers × 2 edits would mean evaluating the quadratic reference
  in the kernel for thousands of histories [INFERENCE: impractically slow].

## Learning curve and readability

- **Models**: Sahil reads Rust. The step functions read like Rust `match`es over a struct (`{ s with r2 := … }` is
  struct update), and the claims (`fixed_safe`, `builtQuiet_delivers`, `correct_safe`) read as one-line English with
  quantifiers. [INFERENCE] He could review the models and claims after an hour's orientation.
- **Proofs**: not readable without learning tactics. Their trust doesn't depend on reading them (the kernel checks
  them), but changing a model means re-doing proofs [INFERENCE: not exercised here; the one proof that failed on
  first compile needed two tactic lines changed, in minutes].
- **Liveness and fairness**: written by hand. That is flexible, but every definition (`Fair`, `Delivers`) is a place
  to state the wrong thing. TLA+, Quint and P give you these.

## CI cost

- Measured: a clean build of all pilots takes 19.6 s on an M4 (about 11 s of it proofs).
- [INFERENCE] On a CI runner add the 570 MB toolchain download (cacheable). With Mathlib, for Aeneas, add a multi-GB
  cache restore. Proof time grows with models; a few minutes for a full set of models is plausible.

## Unbounded proof, liveness, fairness

| Ability | Lean |
|---|---|
| Unbounded proof (any number of devices, saves, steps) | **Yes**, shown in all three benchmarks |
| Liveness | **Yes, by hand**: runs as `ℕ → State`, fairness and "eventually" as definitions, proved by an invariant plus a fairness witness. No temporal logic or fairness built in. Veil's liveness isn't released |
| Bounded model checking | Not built in. A hand-written BFS (50 lines, compiled, fast) or Veil's `#model_check`; `decide` only for tiny, concrete cases |
| Counterexamples | The checker's traces, or `decide` on an explicit trace. Lean never generates one |
| Bit-level and SAT | `bv_decide`, with LRAT certificates checked by the kernel |

## If forced to pair it

**Quint (with TLC/Apalache through it), or Stateright to stay in Rust**, for exploration and trace replay:

- They find bugs before anyone writes an invariant.
- They print traces.
- They check fairness-based liveness automatically.
- Quint's ITF links models to Rust tests.

Lean would then do what only it does here: the unbounded proofs (D, C safety, A's sequence) and the long-term
convergence proof (E, through Aeneas).

**Shuttle** is still needed for B whatever the pairing, since no spec tool runs the real threads.

Either pairing breaks "one framework": two languages for the same models, and the Lean and Quint versions of one
protocol must be kept in step by hand.

## Facts vs inference

- **Measured or observed**:
  - the install, its size and its removal; versions and release dates (GitHub API);
  - every theorem compiling with no `sorry`, and the build and check times;
  - the checker's state counts and traces;
  - the `bv_decide` proofs;
  - the Aeneas probe's commands, timings, errors and output size (`aeneas/NOTES.txt`);
  - pile's code order and recovery rule as cited.
- **Inference**:
  - how a person would take to Lean, and their time to write;
  - CI cost beyond this machine;
  - Mathlib's size;
  - effort for a merge proof;
  - whether other pile modules would go through Aeneas (only `reference.rs` was tried);
  - how and when the built server's liveness gap heals, and how likely it is;
  - whether `.olean.private`/`.ir` can be trimmed.

## Files

`pilots/lean/`:

- `lakefile.toml`, `lean-toolchain` (v4.35.0)
- `Pilot/Check.lean`: the checker
- `Pilot/Registry.lean`: B1 safety
- `Pilot/Manifests.lean`: B1 liveness
- `Pilot/Save.lean`: B2
- `Pilot/Bits.lean`: the `bv_decide` probe
- `Main.lean`: `lake exe check`, which prints every checker result
- `aeneas/`: `NOTES.txt` and two excerpts of the generated Lean
