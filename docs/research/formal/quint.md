# Quint (with TLA+, TLC and Apalache underneath) as pile's one formal-methods framework

Pilot files: `docs/research/formal/pilots/quint/` (four specs, ITF traces, a replay crate). Nothing in `crates/` was
changed by this pilot. Measured 2026-10-29 on Sahil's Mac (M4); every number below was run here unless marked
[INFERENCE].

## Verdict in one paragraph

Quint is the best fit of the candidates for **protocols**: the server (D) and the sync protocol (C), where the risk is
an interleaving nobody thought of and where liveness matters. On benchmark 1 it found both old-design bugs in seconds,
proved the fixed registry for runs of any length (three devices), and **found a third bug the review missed**: the
built server can still answer 304 forever after a manifest change is finished by the grace while its write is still
on its way, and the change's real end is then lost. A counterexample trace from the model, replayed through the `itf`
crate into a Rust test against the real `pile-server`, shows the real code doing exactly that. For **saving (A)** it is
adequate at design level: the crash/power-loss model is small and readable and it flagged the save order's G2 gap at
`afea74c` (also found by the Verus and Lean pilots; fixed in `f8410dd` while this ran), but it never touches the Rust that
issues the syscalls until pile-core has a filesystem seam. It is **weak for real threads (B)** and **weak for merge
convergence (E)**: it can model the protocol, not the code, and it has no proof backend for "every history". One
framework for everything: no; Quint carries C and D strongly, A adequately, and needs a partner for B and E.

| Area | Rating | Why, in one line |
|---|---|---|
| A. Saving, edit log, recovery, outside edits | **Adequate** | Crash orderings check exhaustively in seconds; no tie to `save.rs`/`log.rs` until a filesystem seam exists |
| B. UI ↔ writer threads | **Weak** | The batch/Failed/resend protocol checks (and its known bug is found); real threads, `mpsc`, memory order: not at all |
| C. Sync protocol | **Strong** | Interleavings, rollback, forks, fairness, and ITF traces into tests through the `Store` trait |
| D. Sync server | **Strong** | Demonstrated end to end, including a new liveness bug confirmed in the real code |
| E. Merge engine | **Weak** | A bounded re-model of Eg-walker would be slower than the exhaustive Rust tests already there; no unbounded proof |

## Facts: setup and footprint (measured)

| Piece | Where | Size |
|---|---|---|
| `@informalsystems/quint` 0.33.1 (npm, Node 24 already installed) | `~/.cache/pile-formal/quint/node_modules` | 42 MB |
| Rust evaluator v0.7.1 (fetched by the first `quint run`; the simulator's default backend) | `~/.cache/pile-formal/quint/home` (`QUINT_HOME`) | 2.4 MB |
| Apalache 0.62.4 (fetched by the first `quint verify`; its jar also carries TLC) | same | 193 MB |
| Temurin JRE 21.0.13 (no Java on this Mac before) | `~/.cache/pile-formal/java` | 151 MB |
| **Toolchain total** | | **≈ 390 MB** |
| The replay crate's `cargo` build (pile-server and deps) | `~/.cache/pile-formal/quint/target` | 234 MB; would be pile's own `target/` in real use |

Setup took under five minutes (npm install 8 s; JRE 12 s; Apalache download inside the first `verify`, 53 s). The
tools look for `~/.quint` unless `QUINT_HOME` is set (`dist/src/config.js:30`); `~/.cache/pile-formal/quint/env.sh`
sets it, `JAVA_HOME` and `PATH`.

Costs found the hard way:

- **Startup dominates.** Each `quint verify` starts a JVM and an Apalache server to translate Quint to TLA+: 9–20 s
  wall for a 30-state TLC run, up to ~50 s when the machine was busy. The checks themselves took ≤ 2 s.
- **TLC writes its state to disk.** A first version of the liveness model let a refused write repeat forever, each
  moving the generation: an infinite state space. TLC ran 13 minutes, passed 8 million distinct states and wrote
  **920 MB to `$TMPDIR`** before I stopped it (and deleted the files). It reports no "this is infinite"; it just runs.
  Without that loop the same model has 97,642 states and checks in 36 s. Models must be kept finite on purpose.
- Quint's TLC backend asks for an 8 GB heap by default (`dist/src/tlc.js:60`); `--tlc-config` changes it.
- Apalache writes `_apalache-out/` into the working directory on every run (deleted here).

## Facts: maturity (sources, 2026)

| | Status |
|---|---|
| **Quint** | v0.33.1, 2026-10-28; v0.33.0 2026-09-28, v0.32.0 2026-03-31, roughly monthly ([npm](https://www.npmjs.com/package/@informalsystems/quint)). [quint-co/quint](https://github.com/quint-co/quint): 1,891 stars, pushed today, Apache-2.0. **Spun out of Informal Systems as its own company on 2026-04-16** (CEO Gabriela Moreira, who has led Quint since its start); used to build Malachite, the consensus engine Circle acquired in 2025 ([announcement](https://quint.sh/posts/new_era)). A Rust model-based-testing library, [Quint Connect](https://github.com/quint-co/quint-connect), launched December 2025 (0.1.2, 2026-05-25); the [MBT docs](https://quint.sh/docs/model-based-testing) now point Rust users to it |
| **Apalache** (Quint's `verify`) | v0.62.4, 2026-10-12; releases monthly through 2026 ([releases](https://github.com/apalache-mc/apalache/releases)); 616 stars; Apache-2.0. Moved to its own org in 2024 and is **"not funded by any organization"**, kept by its maintainers (Igor Konnov, Jure Kukovec, Thomas Pani) ([Konnov, 2024](https://konnov.phd/posts/apalache-moved)). This is the bus-factor risk in the stack |
| **TLA+ tools** (TLC, TLAPS, SANY) | [tlaplus/tlaplus](https://github.com/tlaplus/tlaplus) v1.8.0 released 2026-10-28, the first numbered release since v1.7.4 (2024-08); 3,155 stars; MIT; a Linux Foundation project (TLA+ Foundation). Production use at AWS, Azure Cosmos DB, MongoDB, and trace validation in CCF and etcd (sources in `PLAN-guarantees.md` §4) |
| **`itf` crate** | 0.4.0, 2025-05-28; 0.3.0 2025-03; ~166k downloads, 8 stars ([crates.io](https://crates.io/crates/itf), [repo](https://github.com/informalsystems/itf-rs)). Small and stable; it reads ITF into serde types and does nothing else |

Licences: all Apache-2.0 or MIT. Nothing ships in pile: these are developer and CI tools.

## Benchmark 1: the server's two stores

### Safety: an acknowledged removal is never undone (`registry.qnt`)

The model is the code's shape, one action per step that can be interrupted: `removeWrite` (the note to R2 and into
memory, `Registry::remove` → `Registry::write`, `crates/pile-server/src/registry.rs:592-604`, `:293-306`), `answer`
(the Durable Object stores its copy, `keep`, `crates/pile-server-worker/src/doorbell.rs:149-180`, then answers),
`reset` (memory and the request in flight gone), `load` (a fresh instance: old = its copy if non-empty, fixed =
`LocalControl::load_reconciled`, `crates/pile-server/src/control.rs:106-120`), `auth` (a request let in or refused).
`FIXED` switches between the two designs. Three devices; any device may remove another.

| | Old design | Fixed design |
|---|---|---|
| `RemovedStaysOut` (acknowledged ⇒ refused by any running instance) | **Violated.** Simulator: 0.27 s. Apalache: shortest trace, 4 steps, 6.8 s. TLC: 235 distinct states, < 1 s | **Holds.** TLC, every reachable state: **281 distinct states, depth 8, 2 s** |
| `BucketIsTruth` (a removal in R2 ⇒ refused, acknowledged or not) | **Violated** (the "reset between the two writes" path): 3 steps, TLC 122 states | **Holds**, TLC 281 states |
| Runs of any length | | **Proved**: an 11-clause inductive invariant (`IndInv`) checked by Apalache in 60 s. Fixed domain (three devices), unbounded depth |
| Spec | 159 lines, 105 without comments; about 20 minutes to write, including one fix to the spec itself |

The counterexample, as the Quint simulator prints it with `--mbt` (abridged):

```
init → removeWrite(by: "B", target: "A") → answer(copied: false) → reset → load → auth(d: "A")
State 2  acked: Set("A")   copy: {joins only}   r2: {joins, rm A}      ← acknowledged; copy failed, only logged
State 4  live: true        mem:  {joins only}                           ← fresh instance loaded its (non-empty) copy
State 5  lastAuth: { device: "A", granted: true }                      ← NoRemovedLetIn violated
```

Apalache prints the same as full states without action names (`--mbt` adds them only in the simulator). TLC's trace
names each action with its arguments (`registryOld_registry_removeWrite("A","B")`) but prints variables under their
mangled TLA+ names. All three are readable; the simulator's with `--mbt` is the best.

### Liveness: every manifest written is eventually seen (`manifests.qnt`)

The writer's request (`begin`, `write`, `finish`), the stale-finishing on the next request
(`finish_stale`, `control.rs:175-192`), a DO reset and reload (`restore_pending`, `control.rs:158-163`;
`doorbell.rs:104`), and a reader whose listing is a grant (`Control::auth`) then a bucket read, answered 304 when the
ETag matches and nothing is pending (`crates/pile-server/src/gateway.rs:260-270`). The Worker's request survives a DO
reset. Fairness: the reader keeps listing, a fresh DO instance is started, a request in flight ends (answered or cut);
nothing forces new writes, resets, stale-finishing or a finishing call to arrive. Property:
`fairness implies always(eventually(allSeen))`, checked by TLC through `quint verify --backend tlc --temporal`.

| Design | Result (TLC) |
|---|---|
| `old` | **Violated**, 9,085 distinct states (whole graph): the write lands, its bump is lost, a reader gets 304 forever (a lasso) |
| `built` (the code today) | **Violated**, 21,561 distinct states explored when found. See below |
| `proposed` (two changes the model suggested) | **Holds**, 97,642 distinct states, whole graph, depth 17, 36 s wall |
| `FairnessNotVacuous` (expected to fail) | Fails, so the fairness assumption is satisfiable and the pass above isn't vacuous |
| Spec | 230 lines, 151 without comments; about 50 minutes including two remodels (refused writes left out, since they could repeat forever and made the state space infinite; a separate `stepNative` for traces to replay) |

**The new bug.** TLC's shortest stuck trace for the built design (as `NotStuck`, a safety shadow of the property):

```
begin(A, m1)                  pending {m1}, stored in the DO
finishStale                   30 s pass while the upload is still on its way; the next request finishes m1:
                              the generation moves, pending is empty
listing(C)                    200, the bucket doesn't have m1 yet; C's ETag = the new generation
write(m1)                     the bucket takes m1
finish lost                   the client hangs up / the Worker runs out of time / the DO doesn't answer
listing(C) …                  304, forever: the generation won't move again until another manifest change
```

`finish_stale` finishes a change after `PENDING_GRACE` (30 s, `control.rs:26`) "as if its end had come", assuming the
write either landed or didn't by then. A slow upload breaks that assumption: on both builds the gateway streams the
request body into the bucket after `manifest_begin` (`gateway.rs:204-207`). The DO path has the same shape without
the 30 s: a new instance finishes the stored pending changes at once (`restore_pending`), while the Worker's write may
still be in flight; that path is in the model too, TLC reported only the shortest trace. **Severity [INFERENCE]: low.**
It needs two faults (a write still in flight past the grace or a DO restart, then a lost end) plus a listing in
between, and it heals on the next manifest change by any device or the next DO epoch. But it is exactly the bug the
"Fixed after review" entry says is gone. The `proposed` design closes it with two changes: give the bucket write a
deadline shorter than `PENDING_GRACE` (so a change is only finished early once its write is over), and have a new
instance keep restored changes pending (finished by the grace like any other) instead of finishing them at once.

### ITF trace replay into Rust (`pilots/quint/replay/`)

A crate outside pile's workspace (its own `[workspace]`), depending on `pile-server` and `pile-protocol` by path and on
`itf` 0.4. `src/lib.rs` (199 lines) sets up three devices through the real invite flow (as
`crates/pile-server/tests/rules.rs` does) and loads a trace: it strips Quint's instance prefixes from variable names
(`registryOld::registry::acked` → `acked`), pulls out `mbt::actionTaken` and `mbt::nondetPicks`, and decodes the rest
with `itf::trace_from_value` into plain serde structs. Each test is one `match` on the action name, calling the real
code, then comparing the real state with the model's after every step.

| Test | What it shows | Result |
|---|---|---|
| `registry::the_old_designs_counterexample_lets_a_removed_device_back_in` | The 5-step old-design trace above, against the real `Gateway`/`LocalControl`/`Registry`, with the old load written out over the real `Registry::from_notes` (the old code is gone). Bucket notes, the DO copy, `is_active` per device and every answer agree with the model at each step; the real server answers 200 to the removed device | pass |
| `registry::the_same_steps_against_the_built_design_refuse_it` | Same steps, real `load_reconciled`: the device is refused | pass |
| `registry::the_built_design_follows_its_model` | 12 random traces of the fixed model (≤ 15 steps, `quint run --mbt --n-traces 12`): the real code agrees at every step | pass, 0.8–4.5 s (machine load) |
| `manifests::a_change_finished_by_the_grace_then_losing_its_end_leaves_a_reader_on_304` | The built design's stuck trace (6 states, generated with `--step stepNative`, the native server's shape), against the real `LocalControl`/`Gateway`: after it, C's listing answers 304 three times, each past the grace, while the bucket holds a manifest C never listed | pass: **the bug is real** |

Since the fix (a stale pending change is finished only once the bucket shows it, `crates/pile-server/src/control.rs`),
the last test fails at its step check: the real code no longer clears the pending change as the built design's model
did, which is the point of the fix. It stays as the record of the bug; the regression test is
`crates/pile-server/tests/rules.rs` `a_manifest_change_still_on_its_way_is_not_finished_before_the_bucket_shows_it`.

`cargo test` here: 1 m 44 s cold build, 2.3 s warm. 537 lines of Rust in all. Quint Connect would replace most of
`lib.rs` (it runs Quint and drives a `Driver` trait); plain `itf` was used as the assignment asked.

## Benchmark 2: saving under power loss (`save.qnt`)

The model tracks four things, each at a persistence level: not written, in the OS cache, in the drive's cache
(`fsync`), on the disk (`F_FULLFSYNC`): the edit's log record, the save record, the temp file's bytes, and the folder
entry. Steps follow `Doc::save_unless_changed` and `save::replace` (`crates/pile-core/src/save.rs:120-171`, swap at
`:238`). Semantics: F_FULLFSYNC of a file puts it on disk and flushes the drive cache, not other files' dirty pages
[INFERENCE: Apple's documented behaviour, not measured]; Rust's `sync_all` on the folder is `fsync`, which on macOS
reaches the drive's cache only; a crash keeps any subset of what isn't on disk; the log is read up to its first bad
record (`log.rs:429`), so a lost record takes later ones with it; a folder entry that survives while the temp file's
bytes don't is a torn page. Recovery: the new text survives if the log has it or the file has it (`DocLog::open`,
`crates/pile-core/src/log.rs:853-886`, takes a file the log can't explain in as a change from outside).

Properties: `OldOrNew` (never a mix), `AckedKept` (acknowledged ⇒ the new text survives), `WriteAhead` (G2: a page
holding the new text ⇒ the log has it). TLC, every reachable state:

| Variant | OldOrNew | AckedKept | WriteAhead (G2) | States |
|---|---|---|---|---|
| `head`: the order at commit `afea74c` (edit record written, not flushed; temp file flushed, swapped in, folder fsynced; save record; log flushed; Saved) | holds | holds | **violated** | 27–30 |
| `current`: commit `f8410dd` (`doc.rs:610`: log flushed before `save::replace` at `:616`; the save record left to the next flush) | holds | holds | holds | 23 |
| `ackEarly` (injected: Saved right after the swap, on `head`) | holds | **violated** | **violated** | 24–33 |
| `noTempSync` (injected: no F_FULLFSYNC of the temp file, on `current`) | **violated** | holds | holds | 21–25 |
| `noDirSync` (on `current`, the folder never flushed) | holds | holds | holds | 20 |

The `head` counterexample (Apalache, 5 states): `appendEdit` (cache) → `writeTemp` → `syncTemp` (temp on disk) → `swap`
(entry in cache) → power cut keeping the entry and losing the edit record: the page holds text the log can't
reproduce. Nothing is lost (the file has it, and open records it as an outside change), but G2 as stated fails and the
user's own typing is attributed to "outside". This is the gap the Verus and Lean pilots also found; it was fixed in
`f8410dd` while this one ran, and `current` checks the fix.
`noDirSync` adds one thing: once the log is flushed first, the folder flush no longer carries G1 (recovery writes the
file again from the log); it still matters for the file being current for other apps.

Size and effort: 137 lines (83 without comments), about 20 minutes. Simulator, each property: under 0.3 s. TLC: each
run under 2 s of checking, 10–50 s wall. Counterexamples read as a table of levels per step, which is the clearest
output of any check in this pilot.

**Tie to the real Rust: none yet.** pile-core calls `std::fs` directly (only `Sink` in `log.rs` is abstracted), so a
trace can't drive the real save until the filesystem seam of `PLAN-guarantees.md` §6 exists. With it, the same replay
pattern as benchmark 1 applies: a simulated filesystem that records levels, ITF traces choosing where the power fails
and what survives. `f8410dd`'s `log::power_cut` test helper is a hand-written instance of that idea.

## Areas B and E, on paper and with a probe

**B (`channel.qnt`, 103 lines, 10 minutes).** The pad's batches, the writer's `Failed`, and the pad's resend of the
whole text (`crates/pile/src/pad.rs:1328-1338`, `:1735-1772`; `crates/pile-core/src/writer.rs:172-180`, `:255-262`),
as a protocol with one disk fault. `fairness implies eventually(always(page == edits))`: **holds** for the built pad
(145 states); **violated** for `noResend` (the E5 review's bug: after one failed batch every later batch is built on
text the writer lacks, and the writer stays behind once typing stops). That is the design. What Quint can't touch is
the code: the GPUI entity and the writer thread, `std::sync::mpsc`, ordering between the channel and `Barrier`,
anything a data race or a lost wake-up could do. Shuttle or Loom run the real threads; Quint can only say the protocol
they implement is right. Rating: **Weak**.

**E (merge, `crates/pile-merge`).** The engine (`walk.rs`, 637 lines) and its slow reference (`reference.rs`, 480)
are already checked exhaustively for small histories (`tests/exhaustive.rs`), by property tests
(`tests/properties.rs:43`) and against diamond-types as an oracle (`tests/common/mod.rs`). A Quint model would
re-implement the reference in Quint and check it for a few writers and a few edits: the same bounded claim, slower
than the Rust tests, and about a different program. Apalache's inductive invariants need finite domains, and "for
every history" needs induction over lists and causal graphs, which neither Quint nor Apalache does. The unbounded proof
would have to be TLAPS on hand-written TLA+ (no CRDT precedent there that I know of [INFERENCE]) or Isabelle/Lean,
where Gomes, Kleppmann et al. already proved RGA-style convergence. Rating: **Weak**.

**C (sync, `crates/pile-sync`).** Not piloted, judged from benchmark 1's results: push/pull/manifests
(`lib.rs:472`, `:1321`), rollback detection ("one older than one already taken is a rollback", `lib.rs:16-17`, state
at `:229`), forks (`lib.rs:652`, `:781`), formats (`lib.rs:23-25`), copied devices. These are the same kind of thing as
D: a few actors, write-once objects, faults between steps, "eventually every device has every edit" (G5) under
fairness. `Store` is already a trait (`store.rs:12`) and `tests/simulation.rs` (`simulate`, `:392`) already runs the
real code over a faulty carrier, so model traces could drive it as the server traces drove `Gateway`. Bounded in
devices and edits; G8's crypto stays an assumption. Rating: **Strong**.

## Quint or plain TLA+?

| | Quint better | Plain TLA+ better |
|---|---|---|
| Reading and writing | Programmer syntax; Sahil could read every spec here without TLA+ background [INFERENCE: from his Rust/TypeScript, not tested on him] | The maths notation is the lingua franca: papers, Lamport's book, AWS/Azure examples |
| Catching spec mistakes | Type and effect checker: caught six of my mistakes before any run (reserved names `put`, `next`, `run`, `type`; `or` between actions; a parameterised `val`) | SANY catches less; TLC errors at run time |
| Simulation | Rust-backed simulator: 100,000 random runs of the fixed registry in 15 s; finds most bugs in under a second | TLC's simulation mode exists, slower to start |
| Traces into Rust | `--mbt` labels each step's action and nondeterministic picks; ITF from the simulator and Apalache; Quint Connect | ITF only via Apalache; TLC's traces are text (or JSON via its trace explorer), no action/pick metadata |
| Liveness | Through the TLC backend only; `weakFair`/`strongFair` in the property; TLC counterexamples aren't emitted as ITF | Native `SPECIFICATION Init /\ [][Next]_v /\ WF…`; TLC warns about stuttering exactly because Quint's export gives INIT/NEXT only |
| Unbounded proofs | Apalache inductive invariants (finite domains) | **TLAPS**: any number of devices. Quint's export isn't a base for it: names come out mangled (`registryFixed_registry_r2`), assignments as Apalache's `:=`, and the export needs an Apalache server (33 s) |
| Ecosystem | One company, growing; examples mostly consensus and DeFi | 25 years of examples, PlusCal for algorithms, trace validation tooling (CCF, etcd) |

For pile: write Quint; drop to plain TLA+ only for a TLAPS proof of sync safety, if one is ever wanted, and then by
hand rather than from the export.

## Learning curve and readability

The specs read top to bottom as "here is the state, here is each step, here is what must stay true". The awkward parts
for a newcomer: every action must assign every variable (no `UNCHANGED`); `any { … }` for alternatives, `or` only in
temporal formulas; `nondet` only in front of an action. [INFERENCE] A Rust programmer is productive in a few days and
writes a model like these in an afternoon; fairness and inductive invariants take longer (the inductive invariant here
needed a rewrite for Apalache: every variable bound with `.in(…)` first).

## CI cost

- Install: ≈ 390 MB, cacheable (npm, `QUINT_HOME`, JRE). No Docker needed.
- Per check: 10–60 s wall each, almost all JVM and Apalache start-up; the whole pilot (13 TLC runs, the inductive
  invariant, simulation) is a few minutes. The simulator alone (no Java) runs in seconds and catches most regressions.
- Replay tests are ordinary `cargo test`s over committed traces (0.8 s warm): no Quint or Java needed in CI unless the
  traces are regenerated.
- Risk: TLC's on-disk state grows fast when a model grows (920 MB in 13 minutes here). Bound models; set a CI timeout.

## Unbounded proof, liveness, fairness

- Bounded: TLC (explicit, complete for a finite model), Apalache (symbolic, bounded depth), the simulator (random).
- Unbounded in run length: Apalache inductive invariants, demonstrated (`IndInv`, 60 s). Still a fixed number of
  devices.
- Unbounded in devices or edits: not in Quint. TLAPS (plain TLA+) or Ivy; for E, a proof assistant.
- Liveness with weak and strong fairness: yes, through TLC; demonstrated on benchmark 1 and the B probe. The simulator
  can't check it, and Quint keeps no ITF trace of a TLC liveness counterexample, so a lasso is replayed by turning it
  into a safety shadow (`NotStuck`) and generating that trace with the simulator, as done here.

## If forced to pair it

**Shuttle** (or Loom), for B: it runs pile's real threads under systematic schedules, where Quint can only check the
protocol. It breaks the one-framework rule because it is a second artefact with a different meaning (Rust tests over
the real code, not specs), a second thing to learn, and B's guarantee would then rest on it, not on a Quint model.
Second choice, for E: Lean (with Aeneas) for convergence of the reference; that is a third language and months of
work, so E stays on its exhaustive tests and oracles until it is worth that. For A's code (not its design), Kani or
the deterministic simulator would carry what Quint can't reach.

## Facts vs inference

Facts (run or read here): installs and sizes; every check result, state count and time above; the replay tests and
what they assert; the code lines cited; the release dates, star counts and statements from the linked sources.

[INFERENCE]: the macOS persistence rules in `save.qnt` (F_FULLFSYNC, fsync reaching only the drive cache); the
severity of the built server's liveness bug and that the DO-restart path triggers it (in the model, not replayed);
how long a person would take to learn Quint; whether Sahil reads the specs easily; the absence of TLAPS CRDT precedent.

## Reproduce

```
source ~/.cache/pile-formal/quint/env.sh
cd docs/research/formal/pilots/quint
quint run registry.qnt --main registryOld --invariant NoRemovedLetIn --mbt          # finds the old bug
quint verify registry.qnt --main registryFixed --invariants RemovedStaysOut NoRemovedLetIn BucketIsTruth --backend tlc
quint verify registry.qnt --main registryFixed --inductive-invariant IndInv --invariants RemovedStaysOut
quint verify manifests.qnt --main manifestsBuilt --temporal EveryManifestSeen --backend tlc --verbosity 3
quint verify manifests.qnt --main manifestsProposed --temporal EveryManifestSeen --backend tlc
quint verify save.qnt --main saveHead --invariant WriteAhead --backend tlc --verbosity 3
quint verify channel.qnt --main channelNoResend --temporal CatchesUp --backend tlc --verbosity 3
(cd replay && CARGO_TARGET_DIR=~/.cache/pile-formal/quint/target cargo test -- --nocapture)
```
