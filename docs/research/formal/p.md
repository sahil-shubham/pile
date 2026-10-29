# P as pile's one formal-methods framework

Status: **research, 2026-10-29.** One of several candidates judged against the same two benchmarks
(`docs/PLAN-guarantees.md` §1–§4: guarantees G1–G8 and the earlier mixed-tool plan). Pilot files are
in `pilots/p/`; nothing under `crates/` was changed. "[INFERENCE]" marks judgement or anything not
observed in a run or a source; everything else was run here or comes from a cited source.

## Verdict

P is strongest on the **server and the sync protocol**. [INFERENCE] There it matches or beats the
mixed plan's Quint + TLC; Quint wasn't run here. It found both
ground-truth server bugs and passed the fixed design. On the fixed registry it went further: an
exhaustive check of a small configuration, then a machine-checked **proof for any number of devices,
requests and resets** (PVerifier, P 3.x). It also connects to the real pile today: **PObserve checked
all 72,650 records of Sahil's real edit log** against a P spec, read-only, in about 4 seconds.

It cannot carry everything:

- **No Rust in the loop.** It doesn't verify Rust code, has no crate, and doesn't schedule real
  threads.
- **No convergence proof for the merge engine.**
- **Liveness is a heuristic.** It's checked only by the random tester, as "a hot state lasted too
  long", and the exhaustive checker ignores it.

As the single framework it rates as follows. **A** (saving, design level): Adequate. **B**
(UI ↔ writer): Weak. **C** (sync): Strong. **D** (server): Strong. **E** (merge): Weak (bounded),
No (proof).

| Area | Rating | One line |
|---|---|---|
| A. Saving and the edit log | **Adequate** | Crash and power-loss orderings checked exhaustively in seconds; found a real write-ahead gap in today's code. Says nothing about `log.rs`'s Rust (encoding, torn-tail cut, offsets). PObserve checks the log's ordering rules on real logs, but no durability rule can be seen in them. |
| B. UI ↔ writer threads | **Weak** | The channel protocol can be modelled; the real `std::thread` + `mpsc` code can't be run or scheduled by P. |
| C. Sync protocol | **Strong** | Its home ground (S3's strong consistency was modelled in P). Bounded model checking plus PVerifier for safety. No tie to the Rust beyond PObserve, which needs structured sync events pile doesn't emit yet. |
| D. Sync server | **Strong** | Benchmark 1: both old bugs found, the fix passed exhaustively (23,833 states) and proved unbounded (22 invariants). Liveness found only by the random fair tester. |
| E. Merge engine | **Weak / No** | A bounded re-run of what `tests/exhaustive.rs` already does, in a slower language; PVerifier's induction over message-passing state isn't a CRDT convergence prover. |

## What P is in 2026

Facts, with sources:

- **What it is.** A state-machine language. A program is machines that send each other events; the
  checkers explore the interleavings and the data choices (`$`, `choose`). The compiler is C#; P runs
  on .NET 8. ([install docs](https://p-org.github.io/P/getstarted/install/))
- **Back ends, all in the release we installed (P 3.1.0, `dotnet tool install P`):**
  - **PChecker** (`p check`, C#): random, PCT, POS and fair-PCT schedulers. Bug-finding, not
    exhaustive.
  - **PEx** (`--mode pex`, Java 17 + Maven): exhaustive, stateful, with state caching. Reports "correct
    for any depth" when the state space is finished.
    ([PEx docs](https://github.com/p-org/P/blob/master/Docs/docs/advanced/pex.md))
  - **PObserve** (`--mode pobserve`, Java): checks P spec machines against logs, by command line or in
    JUnit. Merged into master in 3.0.3 (Feb 2026).
    ([PObserve](https://p-org.github.io/P/advanced/pobserve/pobserve/),
    [release notes](https://github.com/p-org/P/releases))
  - **PVerifier** (`<Target>PVerifier</Target>`): proofs by inductive invariant. It is based on Mora
    et al. OOPSLA '23, and discharges its goals through UCLID5 and Z3. It shipped in 3.0.0 (Aug 2025).
    ([announcement](https://github.com/p-org/P/blob/master/Docs/docs/advanced/PVerifierLanguageExtensions/announcement.md))
  - **PeasyAI**: an MCP server for writing P with AI assistants, v1.0.0 in March 2026.
- **Releases:**

  | Version | Date | What it brought |
  |---|---|---|
  | p-3.0.0 | 2025-08-13 | PVerifier, parametric tests |
  | p-3.0.3 | 2026-02-04 | PObserve integrated into master |
  | p-3.0.4 | 2026-03-13 | |
  | p-3.1.0 | 2026-06-03 | reports every type error in one pass |

  ([releases](https://github.com/p-org/P/releases))
- **Activity:**
  - Repository: 3,725 stars, 225 forks, 35 open issues, MIT licence; last push 2026-09-03 (`gh api
    repos/p-org/P`).
  - 41 commits on master in 2026, 33 of them by Ankush Desai (AWS). That makes it a **one-maintainer
    project in practice**, though AWS calls it a strategic open-source project.
  - Official Docker image added in August 2026.
- **Who uses it:**
  - AWS: S3 (strong consistency), EBS, DynamoDB, MemoryDB, Aurora, EC2 and IoT. "P has been developed
    at AWS since 2019 and is maintained as a strategic open source project."
    ([CACM 2025](https://cacm.acm.org/practice/systems-correctness-practices-at-amazon-web-services/),
    [case studies](https://p-org.github.io/P/casestudies/),
    [Queue 2025](https://queue.acm.org/doi/10.1145/3712057))
  - PObserve is "used across AWS" on service logs (same sources).
  - Origin: the Windows 8 USB 3.0 driver stack at Microsoft.
  - [INFERENCE] Outside AWS and academia, little visible production use.
- **Rust integration: none.**
  - No crate, no Rust back end, no code-level verification. The other back ends emit C#, Java and an
    old C.
  - The checker writes each bug as a readable log, a `.trace.json` (typed events with payloads and
    vector clocks) and a replayable `.schedule`.
  - A Rust test could read the `.trace.json`, but nobody has written that reader. [INFERENCE] It's a
    few hundred lines once `pile-core` has the filesystem seam (`PLAN-guarantees.md` §6).

## Installed footprint (measured, all under `~/.cache/pile-formal/p`)

| Piece | Needed for | Size |
|---|---|---|
| .NET SDK 8.0.427 (`dotnet-install.sh`) | compiler, PChecker | 603 MB |
| P 3.1.0 (`dotnet tool install P --tool-path`) | everything | 12 MB |
| JDK 17 (Temurin 17.0.21) | PEx, PObserve, UCLID5 | 310 MB |
| Maven 3.9.9 + its repository | PEx, PObserve builds | 11 + 64 MB |
| UCLID5 (built from source with sbt) + Z3 5.3.2 | PVerifier | 81 MB |
| **Total** | | **≈ 1.08 GB** |

- The UCLID5 build needed about 460 MB of sbt, Scala and coursier caches. They were deleted after the
  build.
- UCLID5's last binary release is from 2020. PVerifier's install guide is written for Amazon Linux
  (Z3 and UCLID5 from source). On this Mac it worked with Z3's release dylib and the old Z3 jar
  bundled with UCLID5.
- Nothing was written outside the cache folder: no `~/.dotnet`, `~/.m2`, `~/.sbt` or `~/.nuget`.
- **CI:**
  - PChecker alone: about 615 MB, or the `ghcr.io/p-org/p` image.
  - PEx and PObserve: about 1 GB.
  - Run times are in the tables below. A PVerifier run took 6–10 minutes on this M4 with other jobs
    running; it caches proof steps between runs.

## Benchmark 1: the server's two stores

Files:

- `pilots/p/server/Registry.p`: 281 lines, about 240 without comments and blanks.
- `Manifests.p`: 202 lines, about 175.
- `Tests.p`: 21 lines.

**The model.** Each part of the system is a machine:

- `NoteBucket` is R2. It is write-once and loses nothing.
- `ObjectStorage` is the Durable Object's storage. It survives resets. It numbers instances by
  epoch, so a storage write from an instance that is already gone is dropped.
- `RegistryObject` is the instance.
- `Remover` is the device doing the removing; it retries.
- `Knocker` is the removed device; it keeps asking to be let in.
- `Resetter` resets the object up to *n* times, at any point.

A copy into storage can fail (a bounded number of times).

- **OLD** answers the removal as soon as R2 has the note, copies afterwards (a failure is only
  logged), and a fresh instance loads its storage copy.
- **FIXED** rebuilds from R2's listing on every fresh instance, and makes the answer wait for the
  copy (503 if the copy fails). That matches `doorbell.rs:83-117`, `doorbell.rs:239-242` and
  `control.rs:101-125`.
- The property is a `spec` machine that observes every answer: once a removal is answered ok, no
  `eAuthResp(ok)` for that device ever follows.

**Liveness part.** The machines are `ManifestBucket`, `Control` (generation plus pending changes)
and `PutRequest`, which is one Worker request and can be dropped between the bucket write and the
second call. `Pusher` writes manifests 1..n; `Poller` lists `m/` with its last generation, forever.

- OLD calls `manifests_changed` only when the bucket said Written.
- FIXED follows `gateway.rs:204-214` and `control.rs:6-11`: `manifest_begin` first, finish whatever
  the bucket said, no 304 while anything is pending, and a pending change past the grace finished by
  a later request.
- The property: every stored manifest is eventually in a listing the poller took. It is a `hot` state
  of a spec machine. Drops are bounded, which is the fairness assumption.

| Test | Checker | Result | Effort |
|---|---|---|---|
| OLD, copy fails then reset | PChecker random | bug, first schedule | 0.1 s |
| OLD, copy fails then reset | PEx DFS | bug, counterexample of 20 steps | 191 states, 1.2 s |
| OLD, reset between the writes (no copy failure) | PChecker | bug in schedule 2 | 0.1 s |
| OLD, reset between the writes | PEx DFS | bug, 20 steps | 71 states, 2 s |
| FIXED (2 resets, 2 copy failures, 5 tries) | PChecker | no bug in 10,000 schedules | 53 s |
| FIXED | PEx DFS | **correct for any depth** | 23,833 states, 41,811 schedules, 7 s |
| FIXED, any number of devices, requests and resets, any message order | **PVerifier** | **22 invariants verified**, including "no unhandled event" | 5 hand-written protocol invariants, 15 "who sends to whom" invariants, the property; 6–10 min per run |
| OLD manifests, 1 drop | PChecker fair (`-ms 2000`) | **potential liveness bug** (hot state past the threshold) in 1 of 35 schedules | 21 s |
| OLD manifests | PEx DFS | "correct up to step 10,001": **misses it** (PEx has no liveness checking) | 694 states, 12 s |
| FIXED manifests, 2 drops | PChecker fair (`-ms 2000`) | no liveness bug in 100 fair schedules of 20,000 steps each | 18 min |
| FIXED manifests | PEx DFS | no safety bug (liveness not checked) | 9,556 states, 65 s |

Liveness runs are slow: every fair schedule of the polling-forever model runs to its step bound
(20,000 steps with `-ms 2000`, 100,000 by default), about 10 s per schedule here. The OLD bug showed
up in 1 of 7 schedules at the default bound and 1 of 35 at `-ms 2000`.

**Counterexamples** (condensed in `pilots/p/counterexamples.txt`). The checker writes a 100–400 line
log per bug: every send, dequeue, state change and random choice, plus a replayable `.schedule`.
Reduced to the dequeues it reads like the bug report a reviewer would write: "R2 takes the note;
answered ok; the copy fails; reset; the instance loads its copy; device 2 let in". The liveness
counterexample is a 20,000-step fair schedule. Its first 40 lines show the drop and the "taken" retry
that moves nothing; the remaining ~5,000 polls all answer 304.

**The proof** (`pilots/p/pverifier/RegistryProof.p`, 148 lines) is an abstraction of `Registry.p`:

- The storage copy is left out, because in the fixed design R2 is the registry.
- An unloaded instance refuses and asks R2 for the listing, instead of waiting for it.
- Messages are delivered in any order.
- Any number of `Client` machines send any mix of removals, authorizations and resets forever.

The invariants a human must find:

1. What was acknowledged is in R2.
2. Every inflight "put done" is in R2.
3. No request names a future instance (two invariants).
4. A listing the current unloaded instance may still take holds every acknowledged removal.

The safety property is then: a loaded instance refuses every acknowledged removal. The default
obligations needed six more "who talks to whom" invariants. The first run failed exactly those, with
messages such as "Failed to verify that Registry never receives eAuthResp".

**Vacuity check.** The fresh instance was mutated to load an empty snapshot instead of R2's listing
(a stand-in for the old design's stale copy). PVerifier then verified 21 invariants and **failed
`removed_stays_out`** (3 min 43 s). The proof depends on the rebuild from R2, as it should.

**Readability.** [INFERENCE] Sahil can read these specs. A machine is states with `on event do {…}`
handlers in C-like syntax, and the property is ordinary code with an `assert`. The proof's
invariants are first-order logic (`forall (e: eNotesListed, g: Registry, d: int) :: inflight e && …`)
and take a sitting to follow.

## Benchmark 2: saving under power loss

Files: `pilots/p/saving/Saving.p` (398 lines, about 340 without comments and blanks) and `Tests.p`.

**The model.** `Disk` is one machine holding:

- the durable and unflushed parts of the log;
- inodes with their flushed and current contents;
- the folder as it is now, the folder as last flushed, and the folder after each rename not yet
  flushed.

`Pile` runs the save as `pile-core` does it today, read from the code:

1. The Edit record is appended with `write()` only (`log.rs:776-789`, `:1011`).
2. Temp file plus `F_FULLFSYNC` (`save.rs:146-153`).
3. `RENAME_SWAP`, then compare what was swapped out (`save.rs:238`, `doc.rs:602-630`).
4. Unlink the temp; folder fsync (`save.rs:169`).
5. Save record appended; log `F_FULLFSYNC`; `Event::Saved` (`doc.rs:622-626`, `writer.rs:116`).
6. A 2 s group commit may or may not land first (`pad.rs:1719-1720`).

`PowerCut` cuts the power once at any point. On a cut, `Disk` keeps:

- a prefix of the unflushed log records (a torn record fails its CRC and is cut, `log.rs:429`);
- for each unflushed file, the old content, the new content or a mix;
- the renames in order, some or none, unless the folder was flushed.

It then runs pile's recovery rule (`log.rs:848-877`): F = L clean; F = S save L; otherwise F is
taken as an outside edit. `OtherApp` opens the page and then writes through the file it opened.

**Properties**, checked after recovery:

- **G1:** the page holds the last acknowledged text or a later one, and that text is in the
  history.
- **No mix:** the page is never a mix of two texts.
- **G2:** at the crash, the page on disk holds only text the durable log can reproduce.
- **G7:** with no crash, another app's write is either in the page or recorded.

| Test | PEx DFS (exhaustive) | PChecker random (10,000 schedules) |
|---|---|---|
| WAL design (log flushed before the temp file) | **correct for any depth**: 376 states, 478 schedules, 2 s | no bug, 72–213 s |
| Today's code (`tcSaveCurrent`) | **G2 violated**: 67 states, counterexample of 27 steps, 1.6 s | found in 0.6–0.8 % of schedules, 1.9–6 s |
| Injected: ack before any flush (`tcSaveAckEarly`) | G1 violated, counterexample of 5 steps, 1.3 s | 7–50 % of schedules, under 2 s |
| Assumption: the folder fsync doesn't persist the rename (`tcSaveWeakDir`) | G1 violated, 21 steps, 1.8 s | 0.02 % of schedules (≈5,000 schedules), 36–307 s |
| Another app writing through an open file (`tcSaveOtherApp`) | G7 violated, 42 steps, 1.3 s | 0.3–2.8 % of schedules, 2–40 s |

Ranges are over two runs; the second shared the CPU with other checks.

What these say about pile (the model is hand-translated from the code, so each needs confirming in
Rust before anyone acts on it):

1. **Write-ahead holds for order, not for durability (fact in the model; the code path is cited).**
   - In today's code the page can be renamed into place while the Edit records are still only in the
     page cache. `log.sync()` comes after the rename (`doc.rs:602-630`), and `Segment::append` never
     flushes (`log.rs:776-789`).
   - After a power cut the page can hold text the durable log lacks.
   - Recovery then records pile's own text as an outside edit (`log.rs:866-869`). No text is lost, but
     G2 as written in `PLAN-guarantees.md` is broken, and the history misattributes the edit.
   - The WAL variant (flush the log before the temp file) passes exhaustively.
2. **Another app holding the page open across the swap.**
   - Its write can land in the old inode after pile's comparison (`save.rs` swap, compare, discard).
     The old inode is then unlinked unrecorded, which breaks G7.
   - [INFERENCE] Rare: apps that save atomically don't write through an old descriptor, but an editor
     writing in place through a long-open file would.
3. **Conditional on an assumption.**
   - The folder fsync is plain `sync_all` (`save.rs:169`), not `F_FULLFSYNC`.
   - If it doesn't make the rename durable before the Save record's flush, an acknowledged save can
     come back as the old text. Recovery then takes the old text as an outside edit, so the page shows
     it.
   - [INFERENCE] On APFS the later `F_FULLFSYNC` of the log probably flushes the drive cache with the
     rename in it. That needs measuring on the real disk, not settling in a model.

**Time to write and check** (wall clock, by `date`; written by an agent that already knew P):

- About 25 minutes covered both benchmarks to first green compile, with one rework each:
  - the reset had to go through the storage machine, or FIFO queues hid the race;
  - the writer had to be rewritten as explicit steps for PEx (below).
- Checking takes seconds per test with PEx.
- [INFERENCE] A developer new to P should budget 1–2 days for a first model of this size, and a week
  before writing PVerifier invariants unaided.

**Tie to the real Rust.** For the models: none, beyond the hand translation. The checker's
`.trace.json` could drive a Rust replay test once the filesystem seam exists, but that would be
custom code. The tie that does work is PObserve, next.

## PObserve: checking pile's real behaviour

Files: `pilots/p/pobserve/`:

- spec `src/main/PSpec/EditLog.p`, 69 lines;
- parser `EditLogParser.java`, 82 lines;
- runner `CheckLogs.java`, 61 lines;
- `pom.xml` and `run.sh`.

It uses PObserve's published artifacts (`io.github.p-org:pobserve-commons` and
`pobserve-java-unit-test` 1.0.0 on Maven Central) and the in-process appender with the
total-order sequencer. One event goes in per log record (`log.rs:160-233`), keyed by segment chain
(document/writer).

**The rules**, one spec machine:

- **R1 (G6):** edit and merge numbers go 1, 2, 3… with no gap or repeat; other records name the
  current state.
- **R2 (G2, order):** a save by pile names the hash of the latest logged state.
- **R3 (G7):** a save by another app names a state that came from outside (an edit with src `ext`,
  or a snap).
- **R4:** open and close name the current state.

**Results** on `~/Projects/journal/.pile/log` (read-only):

| Run | Result |
|---|---|
| First run | 678 of 750 chains failed R3 |
| After correcting R3 | **750 chains, 72,650 lines, 0 rule violations, 2.9–4.4 s of checking** |
| A copy of one real segment with one save hash changed | the doctored line caught: "R2: line 331: pile saved text 0000000000000000, the latest logged state is 711f788d3f8fe0a3" |

- **The first-run failures were a spec error, not a pile bug.** A fresh history starts with a base
  snap and a `save` by `ext` and no outside edit (`log.rs:828-833`). R3 was corrected to accept a
  snap. This is the usual cost of trace validation: the first failures teach you the system.
- **Run cost:** about 20 s end to end on a warm Maven repository (the P compile, the Java compile and
  the JVM start); the first build downloaded about 64 MB of artifacts.
- **Gotcha:** the Java back end formats messages like `MessageFormat`, so an apostrophe in a
  `format(...)` string swallows the placeholders after it.
- **Limits:**
  - The edit log records no syscalls, so no durability rule (G1, or G2 as "flushed before") can be
    seen in it. Seeing them would mean logging flush and rename completions.
  - The server and the Worker log nothing structured today, only `console_error!` strings
    (`doorbell.rs:102`, `:190`, `:207`). Checking benchmark 1's property in production would mean one
    JSON line per control-plane decision (device, operation, result, generation, instance), then
    Logpush to PObserve. [INFERENCE] About a day of work, and the same spec machine as `Registry.p`
    would check it.
  - The JUnit sequencer keeps every event of a key for its error replay (`EventSequencer`
    `updateReplayWindow`, a list searched per event). That was fine at 9,000 records per chain;
    [INFERENCE] months of one page's history would want PObserve's CLI and its bounded replay window.

## Area by area

### A. Saving and the edit log: **Adequate**

- **What works.** Benchmark 2 shows P handles crash and power-loss semantics well once they are
  written as a `Disk` machine. Exhaustive in about 2 s, it found the order-versus-durability gap in
  today's save. It also found the descriptor window in the swap, and it covers other apps between any
  two steps (G7). PObserve gives a cheap, real check on every log Sahil already has (R1–R4).
- **What it can't do.** The other half of A is code:
  - encoding and the CRC (`log.rs:393-408`);
  - the scan and torn-tail cut (`log.rs:410-468`, `:950`);
  - `Segment::append`'s cut-back (`log.rs:776-789`);
  - the body ↔ file offsets.

  P can't look at any of it. Kani or Verus can, and the plan's §4 target ("log core: a few hundred
  lines, silent loss if wrong") stays unreached. The model also drifts from the code with no
  mechanical link: it already encodes today's step order, and a change to `doc.rs` won't fail
  anything until someone updates `Saving.p`.

### B. UI ↔ writer concurrency: **Weak**

- **What it could do.** The protocol in `pad.rs:1735-1771` (flush, `send_text` on resend) and
  `pad.rs:1302-1342` (`Saved{updates}`, `Failed` → resend), against `writer.rs`'s `Updates` counting
  (`writer.rs:~305-345`) and its unbounded `mpsc` channel (`writer.rs:168`), fits P's
  machines-and-queues shape. The E5 bugs (a version gap dropping later edits, a failed batch never
  resent) are protocol bugs a P model would catch.
- **What it can't do.** The bugs that matter here live in the Rust: which counter is bumped where,
  what `stale` does on an `Apply`. P can't run or interleave real threads, so the model would restate
  the code by hand and be checked instead of it. Shuttle or Loom over the real `Writer` is the right
  tool. [INFERENCE] A P model of B is about 150 lines and worth it only as design documentation.

### C. Sync protocol: **Strong** (design), no code tie

- **Fit.** Devices writing their own manifests, a bucket that can drop, reorder, roll back or be
  copied, rollback detection (`pile-sync/src/lib.rs:1380-1388`) and copied-device detection
  (`lib.rs:1999-2006`) are machines and failure injectors. P was built for this: S3's
  strong-consistency protocols were modelled in it.
- **What P adds.** PEx exhausts small configurations. Liveness ("every accepted edit reaches every
  device that keeps syncing", G5) is checkable with fair schedules, with the threshold caveat under
  [Cross-cutting](#cross-cutting). PVerifier can prove G8-style safety for any number of devices,
  given invariants.
- **The overlap.** `tests/simulation.rs` already runs the real code seeded and deterministic, with
  cuts, memory loss, deleted manifests, a copied device and an older build (`simulation.rs:1-16`,
  `:249-295`, `:542-553`). P would sit beside it as the design model. Only PObserve ties back to the
  code, and only once sync emits structured events: today it reports problems as strings
  (`lib.rs:1954-1959`).

### D. Sync server: **Strong**

- **Benchmark 1** is the evidence: both bugs, the fix passed exhaustively, and a proof of the fix
  for any scale.
- **The rest of D is the same shape and fits the same way:**
  - invites with claims, races and expiry (`registry.rs:403-567`), and the comparison code
    (`pile-protocol/src/invite.rs:249`);
  - removal while the doorbell opens (`doorbell.rs:224-233`);
  - pending changes and the grace (`control.rs:25-26`, `:158-170`);
  - replay windows (`pile-protocol/src/replay.rs`).
- **The weakness:** liveness (doorbell eventually rings, listings eventually see a write) is found
  only by the random fair tester's threshold, not by PEx or PVerifier.

### E. Merge engine: **Weak** (bounded), **No** (proof)

- **The algorithm.** Eg-walker with YjsMod ordering (`pile-merge/src/walk.rs:1-16`), checked against
  a slow reference (`reference.rs:1-9`) and diamond-types.
- **The existing checks.** Every history of 3 writers × 2 edits is checked (`tests/exhaustive.rs:1-5`,
  `:80-90`), with seven properties at each node (`tests/common/mod.rs:186-246`).
- **What P could add:** port the reference to P functions over `seq[int]` and let the checker choose
  deliveries. That re-checks the same bounded space, slower, against a second hand translation, and
  adds nothing the Rust test lacks.
- **The proof.** "Converges for every history" is a theorem about sequences and causal orders.
  PVerifier's induction is over machine state and inflight messages; it has no list theory or
  induction over histories. [INFERENCE] A CRDT convergence proof isn't feasible in it, and the route
  in the plan (Aeneas + Lean, or Isabelle's CRDT framework) stays the route.

## Cross-cutting

| Criterion | P |
|---|---|
| Unbounded proof | Yes, for message-passing protocol safety (PVerifier; shown above). Not for code, not for data-structure theorems |
| Liveness and fairness | `hot`/`cold` states in spec machines. PChecker runs fair schedules and reports a "potential liveness bug" when a hot state outlasts a threshold (the `.schedule` shows `--fair-scheduling --liveness-temperature-threshold:50000` at default bounds). It is a heuristic over long finite runs, not a lasso. PEx and PVerifier check no liveness (PEx reported "correct up to step 10,001" on the buggy model) |
| Exhaustiveness | PEx: real exhaustive search with state caching (murmur3 hashing by default; an `exact` mode exists). PChecker: random and PCT. A rare bug (`tcSaveWeakDir`) took PChecker about 5,000 schedules and PEx 1.8 s |
| Language subsets | PEx rejects a `receive` inside a loop. Recursion, the suggested fix, compiled, but PEx then reported a spurious "Pile received event eOk that cannot be handled in state Run" on a model PChecker had run 10,000 times cleanly. The writer was rewritten as explicit step states, after which both agreed. PVerifier needs pure functions instead of `new`, and its own invariant syntax |
| Rust tie | None at code level. Traces (`.trace.json`) are machine-readable; a replay harness is custom work. PObserve is the real link, if pile logs what the spec needs |
| Learning curve | Low for models (it reads like C# or Java with states). Medium for PEx's subset and for liveness bounds. High for PVerifier invariants (Kondo-style inductive strengthening) |
| Readable by Sahil | [INFERENCE] Machines and properties yes; proof invariants with effort |
| Licence | MIT (P, PObserve); UCLID5 BSD-3; Z3 MIT |
| CI cost | About 615 MB (.NET) for PChecker or the Docker image; about 1 GB with Java for PEx and PObserve; PVerifier adds UCLID5 and Z3 (81 MB) and minutes per proof |
| Maintenance risk | Active, AWS-backed, but most 2026 commits from one person. UCLID5 has no binary release since 2020 |

## If forced to pair it

**P + Shuttle** (or Loom), on the real `Writer`/`pad.rs` threads.

- **Why Shuttle.** P's largest hole for pile is that nothing it checks is the Rust that runs.
  Shuttle fills B completely. With the existing seeded simulation it puts real code under the
  writer, while P keeps the protocol, server and power-loss models and the PObserve log checks.
- **What stays outside.** The log core's Rust (Kani/Verus territory) and the merge proof (Lean or
  Isabelle territory).
- **Why this breaks "one framework".**
  - There are now two languages and two toolchains (.NET/Java plus a Rust crate).
  - Two kinds of model must be kept in step with the code by hand.
  - Two failure vocabularies to read.
  - Neither tool can see the other's assumptions. The P `Disk` model's write order and the Rust
    writer's actual order can drift apart unnoticed unless a trace-replay harness is built to join
    them.
