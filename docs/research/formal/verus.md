# Verus as pile's one formal-methods framework

Candidate: [Verus](https://github.com/verus-lang/verus): proofs written in Rust syntax, beside or inside the Rust they
are about, checked by the Z3 SMT solver. Includes a state-machine layer (`state_machine!`, VerusSync tokens) for
concurrent and distributed protocols. Judged 2026-10-29 with both benchmarks run on this Mac.

Pilots: `docs/research/formal/pilots/verus/` (`bench1_registry.rs`, `bench1_liveness.rs`, `bench2_save.rs`). Each runs
with `verus <file>`; the headers give the `--cfg` flags that switch in the old design or an injected bug.

## Verdict in one paragraph

Verus is the strongest candidate for **proving the Rust we ship**: the save sequence was verified as executable Rust
against an explicit power-loss model, compiled, and run against the real filesystem; each check took under half a
second. It is a poor **single** framework for pile. It never explores behaviours: it checks proofs that a person
writes. A broken design shows up as "this invariant isn't inductive", which can mean a real bug or only that the
invariant needs strengthening. Every counterexample in the pilots was built by hand. Liveness has no support in vstd.
Bounded "try every interleaving" checking, which areas B, C and E rely on today, is not something Verus does. Rated
area by area: **A Strong, B Adequate, C Weak, D Adequate, E Weak.** If forced to pair it with one tool, that tool is a
model checker (Quint/TLC or Stateright). That breaks the "one framework" rule.

## Facts: setup and footprint (measured)

| Item | Value |
|---|---|
| Version | `0.2026.10.26.d17fbd0` (binary release, 2026-10-26). A rolling release came out 2026-10-29 |
| Install | `~/.cache/pile-formal/verus/`: the release zip unpacked (452 MB download, 1.4 GB unpacked) |
| Trimmed | `deps/` (1.1 GB of build leftovers) deleted; verification and `--compile` work without it. Verus dir now 326 MB |
| Toolchain | Verus requires exactly Rust `1.99.1`. Installed with `--profile minimal` in an isolated `RUSTUP_HOME=~/.cache/pile-formal/verus/rustup` (445 MB); `~/.rustup` untouched |
| Total on disk | **770 MB** (under the 2 GB cap) |
| Run | `RUSTUP_HOME=~/.cache/pile-formal/verus/rustup ~/.cache/pile-formal/verus/verus-arm64-macos/verus file.rs` |
| Check time | 0.27–0.41 s wall per pilot file, including startup |
| Licence | MIT ([LICENSE](https://github.com/verus-lang/verus/blob/main/LICENSE)) |

## Facts: maturity (sources, 2026)

- Activity: 3,496 GitHub stars, last push 2026-10-29, at least 100 commits in the 30 days before (the API page cap),
  385 open issues ([GitHub API](https://api.github.com/repos/verus-lang/verus)). Weekly binary releases, plus rolling
  releases, at [releases](https://github.com/verus-lang/verus/releases). Crates are published as dated
  `0.0.0-2026-10-25-…` versions ([crates.io](https://crates.io/crates/verus_builtin_macros/0.0.0-2026-10-25-0158)). The
  language still changes: the pilot hit a 2026 change to the `&mut` postcondition syntax (`final(self)`,
  [migration note](https://github.com/verus-lang/verus/blob/main/source/docs/migration-mut-ref.md)).
- Production: Amazon uses it "to prove the correctness of key primitives used by the Nitro Isolation Engine, as well
  as a number of critical pieces of infrastructure" ([Amazon Science, 2026-08-31](https://www.amazon.science/blog/developing-provably-correct-rust-code-with-verus)).
  Asterinas verifies its OS framework with it ([vostd](https://github.com/asterinas/vostd),
  [blog](https://asterinas.github.io/2025/02/13/towards-practical-formal-verification-for-a-general-purpose-os-in-rust.html)).
  Also used by: Atmosphere, a verified microkernel ([project](https://mars-research.github.io/projects/atmo));
  Anvil, verified Kubernetes controllers with liveness, OSDI '24 ([repo](https://github.com/anvil-verifier/anvil),
  pushed 2026-10-28); Microsoft verified-storage and PoWER, OSDI '25
  ([repo](https://github.com/microsoft/verified-storage), pushed 2026-10-28).
- Paper: Verus SOSP '24 ([artifact](https://verus-lang.github.io/paper-sosp24-artifact/guide.html)). Tutorial and
  reference: the [guide](https://verus-lang.github.io/verus/guide).

## Benchmark 1: the server's two stores (Verus as a state-machine prover)

Modelled as plain spec functions (`init`, one transition per step, `next`) with an inductive-invariant lemma. This is
what the `state_machine!` macro produces underneath; the macro adds sugar, not power. Real code: `remove`
(`crates/pile-server/src/registry.rs:592`), `is_active` (`registry.rs:398`), the fix `load_reconciled`
(`crates/pile-server/src/control.rs:106`), `manifest_begin` / `manifests_changed` / `finish_stale` /
`restore_pending` (`control.rs:203`, `:208`, `:175`, `:158`).

### Safety: a removed device never comes back (`bench1_registry.rs`)

| | Result |
|---|---|
| Fixed design | **Proved for any number of devices and steps.** Invariant: `acked ⊆ mem ⊆ r2 ∧ inflight ⊆ r2`. 5 verified, 0.29 s |
| Old design | The same lemma fails: `postcondition not satisfied … ensures inv(t)` at `old_step` |
| Bug confirmed? | Only by a hand-written witness, `old_bug_witness`: `Start(7)`, `Finish(7, copy failed)`, `Reset`. Verus checks that it is a legal trace ending with device 7 acknowledged as removed **and** authorized. Verus did not produce this trace |
| Size | 134 lines (90 without comments and blank lines) |
| Time to write | About 15 minutes, with one failed attempt (below) |

What the failure messages say: the error names the lemma and the `ensures` that failed, not the step and not a state.
My first fixed-design invariant (`acked ⊆ mem ⊆ r2`) was also rejected, because a removal in flight is in R2 before it
is in memory. That failure looked exactly like the real bug in the old design. Telling "my invariant is too weak" from
"the design is broken" takes either a witness or splitting the lemma per step; Verus can't tell them apart.

### Liveness: every manifest written is eventually seen (`bench1_liveness.rs`)

vstd has no temporal logic, no fairness and no "eventually". What was checked:

- **Fixed:** an inductive invariant: when the device is behind, a listing can't answer 304 (there is a pending change,
  or the generation has moved). Plus a lemma: a `Poll` from any reachable state brings the device up to date. Weak
  fairness on `Poll` turns that into "eventually seen", but **that last step is prose, not checked**.
- **Old:** the stuck set (`no bump owed ∧ device at the current generation ∧ device behind`) is closed under every step
  except a new write. A hand witness (`Write`, `FinishLost`) reaches it. So the device stays behind forever unless
  someone else writes. That is the bug, stated as a safety fact about a trap.
- 111 lines (71 without comments). 6 verified, 0.32 s. About 15 minutes.
- A real temporal proof (`□◇`, weak fairness, `leads_to`) needs Anvil's TLA embedding
  ([`src/temporal_logic`](https://github.com/anvil-verifier/anvil)). It is not part of vstd. Anvil's paper reports
  liveness proofs costing thousands of lines per controller. [INFERENCE] That is days of work for this property, not
  minutes.

### State counts

None. Verus doesn't enumerate states: one SMT query per proof obligation. The fixed-design results hold for **every**
number of devices and removals, a stronger claim than any bounded checker makes. The old design's bug is found only as
"the proof fails", plus a witness someone had to think of.

## Benchmark 2: saving under power loss (`bench2_save.rs`, verified executable Rust)

Shape (the PoWER / verified-storage pattern on files):

- `Real` wraps a `std::fs::File` and paths. Each file operation (`log_append`, `log_flush`, `tmp_write`, `tmp_flush`,
  `rename_over`, `dir_flush`) is a trusted `external_body` function: a real `std::fs` body plus an `ensures` saying what
  it does to the abstract `Fs` view (written vs flushed log records, temp file content, flushed or not, and where the
  name points now vs after a power loss).
- `outcome(fs, …)` is the trusted crash model. The log keeps any whole-record prefix between flushed and written (a
  torn tail is cut by the checksum, `log.rs:905`). An unflushed file keeps any prefix of what was written. A rename is
  atomic but, until the folder is flushed, the name may point at either file.
- `good`: the page is the old text or the new one, never a mix. If it's the new text, the log has it (G2). Once
  acknowledged, it is the new text (G1).
- `save` is verified, ordinary Rust. After **every** file operation it asserts `crash_safe(disk.view(), …)`: every
  state a power loss at that point can leave is `good`. A power cut "at any point" is a proof obligation at every
  point.

| | Result |
|---|---|
| Correct order (append, flush log, write temp, flush temp, rename, flush folder, acknowledge) | **Verified for every old and new text and every crash outcome.** 4 verified, 0.39 s |
| Real Rust | `verus bench2_save.rs --compile` built a 520 KB binary. Run, it printed `acked: true, page: "new text\n"` and left `log` and `page.md` on disk. The verified function is the one that ran |
| Injected bug `--cfg bug_ack_early` (acknowledge before the folder flush) | Caught: `assertion failed` at the acknowledgement point (`crash_safe(…, true)`) |
| Injected bug `--cfg bug_rename_first` (rename before the log flush) | Caught: `assertion failed` at the step right after the rename (the `good(…)` obligation). A second error follows from the missing log flush |
| Counterexample | `rename_first_witness`, by hand: log flushed without the record, name pointing at the new file. The page holds text the log can't reproduce |
| Size | 254 lines: about 25 lines of executable save logic, about 60 of trusted file-system specs and bodies, about 45 of spec (model and property), about 35 of proof hints. The rest is comments and `main` |
| Proof effort | One helper lemma (`prefix_keeps`) and three `assert forall … by` blocks. The SMT solver did the rest |
| Time to write | About 35 minutes, four failed runs, all Verus syntax rather than proof: the 2026 `final(self)` syntax, a ghost `seq!` inside a call, Verus not knowing a byte literal's contents, a dropped precondition that turned out to be needed |

### A finding about pile's real order: confirmed and fixed

`Doc::save_unless_changed` (`crates/pile-core/src/doc.rs:602`) ran in this order:

1. `catch_up` writes edit records with `DocLog::record` → `self.write` (`log.rs:1091`, `:1121`). They are not flushed.
2. `save::replace` flushes the temp file (`save.rs:153`), swaps it in (`save.rs:164`) and flushes the folder
   (`save.rs:169`).
3. Only then `log.sync()` (`doc.rs:628` → `log.rs:1271`).

That is the shape of `bug_rename_first`. If the power fails after step 2 and before step 3, the page on disk can hold
text whose records were lost, which breaks G2 as `PLAN-guarantees.md` states it. The comment at `doc.rs:603` said
"what the page holds is in the log before it's in the file". That was true for the log as written, not for the log as
flushed. No text was lost: the page itself is durable, and on the next open `DocLog::open` took its text in as a
change from outside (`Src::Ext`), not as pile's own edits.

**Confirmed** by `a_power_cut_right_after_the_file_is_replaced_leaves_a_file_the_history_reproduces`
(`crates/pile-core/src/doc.rs`): the save stops right after the folder flush, every log segment is cut back to its
last flushed length (`log::power_cut`, a test-only record of what `DocLog::sync` flushed), and the page is reopened.
Before the fix it failed with the typed `"b\n"` recorded as from outside.

**Fixed** (not committed): the log is flushed before the file is written on every path that writes a page:
`doc.rs:610` (`save_unless_changed`, which `save`, `take`, the first keystroke, recovery on open and `close` go
through), `doc.rs:302` (`create_page`) and `doc.rs:934` (`create_from_elsewhere`). The `save` record after the file is
in place is no longer flushed on its own: lost, the file holds the log's latest state, which `look` and open treat as
pile's own, and `DocLog::open` records the `save` again (`log.rs:858`). A save still costs the same flushes (log, temp
file, folder); a 100 KB `Doc::save`, median of 30, three runs each: 19.8–20.6 ms before, 20.2–22.0 ms after, within
run-to-run noise on a busy machine.

## Tie to the real Rust

| Mechanism | Status |
|---|---|
| Code-level verification | **Yes, unique among the candidates.** Specs and proofs live in the `.rs` file; ghost code is erased; the output is ordinary Rust. In pile it would mean `verus!{}` blocks in `pile-core` (or `cargo-verus`, shipped in the release), with the trusted file-system boundary as in the pilot |
| Trusted base | Z3, Verus, the 1.99.1 compiler, and every `external_body` `ensures`: here, the macOS crash semantics. If `F_FULLFSYNC` or `renamex_np` behave differently from the spec, the proof says nothing |
| What it needs from pile's code | A Rust subset. vstd has specs for `Vec`, slices, `BTreeMap`/hash maps, its own `thread::spawn`, `RwLock`, atomics with ghost state, invariants. **Not** `std::sync::mpsc`, `std::sync::Mutex`, `std::fs`, `jiff::Zoned`, `parking_lot`, trait objects in general (checked in `vstd.vir` of this release: no `mpsc`, no `Mutex`, no `std::fs`). Each use needs a trusted wrapper spec or a rewrite to vstd types |
| Trace replay (ITF etc.) | None. Verus proves; it emits no traces. Model-based tests would be hand-written |
| Version pinning | The toolchain is pinned (1.99.1 today) and moves with Verus releases, while pile follows stable. Verified modules must build under both or be split out |

## Area-by-area suitability

| Area | Rating | Why |
|---|---|---|
| **A. Saving and the edit log** (`save.rs:63`, `:120`, `:238`; `log.rs:1091`, `:1271`, `:905`; `doc.rs:602`; `writer.rs:253`) | **Strong** | Benchmark 2: the real operation order, verified for every text and every crash point, compiled and run. This is the PoWER result moved to files. Costs: a trusted crash model of APFS that someone must get right; `std::fs`, `jiff`, `libc` behind `external_body`; the outside-app writer (G7, the `RENAME_SWAP` check at `save.rs:238`) is another nondeterministic actor to add to `outcome`. Proving `scan`/torn-tail cutting over byte buffers is classic Verus territory (loops over `&[u8]`, checksums as uninterpreted functions). [INFERENCE] The log core at full size (`log.rs` is 2,367 lines) is weeks, as the existing plan says |
| **B. UI ↔ writer** (`pad.rs:1175` spawn, `pad.rs:1756` `apply`, `writer.rs:265` loop, `writer.rs:317` `Updates`/`stale`) | **Adequate** | Verus proves concurrent code for **all** interleavings through ghost tokens and lock or atomic invariants, which is stronger than Shuttle's sampled schedules. But pile uses `std::sync::mpsc` and `parking_lot`, which vstd doesn't specify. The channel would need a trusted spec (FIFO, sends after drop fail), or a VerusSync model of the protocol separate from the code. The E5 bugs (a version gap, a failed batch never resent) are sequencing bugs in `Updates::changed` (`writer.rs:327`) and live in sequential code that Verus handles well once the channel is a spec. Nothing runs the real threads. [INFERENCE] Days to a week |
| **C. Sync protocol** (`pile-sync/src/lib.rs:472` push, `:1321` pull, `:1954` rollback, `store.rs:12` `Store`; `tests/simulation.rs`) | **Weak** | Many devices, a carrier that drops, reorders, duplicates and rolls back, and crashes mid-push are what model checking and simulation are for. In Verus each property needs a human-found inductive invariant over unbounded message sets, IronFleet style. G5 is liveness, which needs Anvil's temporal library. There's no "explore and show me a trace". The seeded simulation keeps doing the bug-finding. Verus could prove G8 (a rollback is never applied) as a local, per-manifest safety invariant: that part is cheap |
| **D. Sync server** (`pile-server/src/control.rs:106`, `:175`, `:203`; `registry.rs:592`; `pile-server-worker/src/fetch.rs:146`) | **Adequate** | Benchmark 1: both safety and the liveness invariant took minutes and hold for any number of devices. But the counterexamples were hand-made, the fairness step is prose, and the real code is `async` over R2/DO (`workerd`), which Verus can't verify at code level. Async support is limited and nothing for the Workers runtime exists [INFERENCE from vstd contents]. The proof stays at model level, tied to the code by nothing but review |
| **E. Merge engine** (`pile-merge/src/walk.rs`, 637 lines; `reference.rs`, 480; `tests/exhaustive.rs:25` exhaustive small cases) | **Weak** | Unbounded convergence of a sequence CRDT is in principle provable in Verus (it's first-order, with induction over histories), but there's no precedent. The published proofs are Isabelle (Gomes, Kleppmann et al. 2017) and, for Eg-walker, none in any tool I know. The SMT solver is weakest on exactly that: ordering lemmas over sequences, commutation of arbitrary interleavings, quantifier-heavy invariants. [INFERENCE] Months, with high risk of instability (proofs that time out after a solver or vstd update). Verus has no bounded mode, so it can't replace the exhaustive 3-writer × 2-edit check that works today |

### Small probes for B and E

Not run beyond inspecting `vstd.vir`: vstd has `vstd::thread` (`spawn`, `JoinHandle::join`), `vstd::rwlock`, and
`atomic_ghost`, but no `mpsc`, no `Mutex`, nothing for `std::fs`. Area B can't be verified as written without wrapper
specs. For E, nothing was attempted: a convergence proof isn't a cheap probe.

## Learning curve and readability

- Sahil reads Rust. The executable parts and the spec functions (`outcome`, `good`, `inv`) read as Rust with
  `forall`/`exists`; the pilots' specs are short and plain. [INFERENCE] He could review the *claims* with little
  training.
- The proofs (triggers, `assert forall … by`, `choose`, why Z3 needs `prefix_keeps`) are a specialist skill. Writing
  and fixing proofs after a code change is the real cost, and it lands on whoever owns the module.
- Error messages are Rust-style and point at the failing line, not at a scenario. Readable as "this line can be
  violated", never as "here's how".

## CI cost

- Verifying the pilots takes about 0.3–0.4 s each. [INFERENCE] A few thousand lines of verified log core: seconds to a
  minute, going by the SOSP '24 artifact's claims.
- A CI runner needs the release zip (about 450 MB download, or about 330 MB unpacked after trimming) plus the pinned
  toolchain (445 MB minimal); cache both. No license server, no JVM.
- Risk: proof instability across Verus releases (weekly) and the pinned compiler. Pin Verus in CI, bump on purpose.

## Unbounded proof, liveness, fairness

| Ability | Verus |
|---|---|
| Unbounded safety (any devices, any steps, any input) | **Yes**: the core of the tool; done in both benchmarks |
| Liveness / fairness | **Not in vstd.** By hand (an invariant plus a progress lemma, fairness argued in prose, as in the pilot), or through Anvil's TLA embedding at a much higher cost |
| Bounded exploration / counterexample traces | **No.** Failures are "this obligation can fail"; traces are written by hand |

## If forced to pair it

One model checker: **Quint with TLC** (or Stateright, to stay in Rust). It explores and returns traces for C and D,
checks liveness under fairness, and finds bugs before anyone writes an invariant. Verus would stay where it is uniquely
strong: the save/log core (A), with the proof attached to the shipping code. Area E stays with the existing
exhaustive tests and oracles. This pair breaks the "one framework" rule. Verus can't be the only framework because
bug-finding (exploring behaviours without a human-supplied invariant) and liveness are things it doesn't do, and those
are what C and the server's liveness need most.

## Facts vs inference

- **Measured or observed:** install size and trimming; versions; all verification results, error texts and times;
  the compiled run of `bench2_save`; vstd contents (`vstd.vir`); pile's call order in `doc.rs:602-633` and `log.rs`;
  that recovery took the page in as an outside change after the G2 window (the power-cut test, before the fix).
- **Sourced:** maturity, licence, production users (links above).
- **[INFERENCE]:** effort for the full log core, area B, liveness through Anvil and convergence; CI times at scale;
  how readable the specs are to Sahil.

The pilot itself is not committed. To remove the toolchain: `rm -rf ~/.cache/pile-formal/verus` (770 MB).
