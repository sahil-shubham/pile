# FizzBee as pile's one formal-methods framework

Research for Sahil, 2026-10-29. FizzBee v0.5.4 was installed and run on this Mac. Repo facts carry a `file:line` at
commit `afea74c` (HEAD; the working tree also holds another agent's uncommitted fix to `doc.rs`, `log.rs` and
`writer.rs`, see §4.3). The specs are in `pilots/fizzbee/`. Every number below comes from a run here unless it
links to a source. `[INFERENCE]` marks what I reasoned out but didn't check.

## 1. Verdict in one paragraph

FizzBee is the easiest model checker of the lot to read and write. Its specs look like Python. Crashes at every step
("yield points"), a role crash that wipes memory and keeps storage, and lost RPC messages are built in, and those
three map straight onto pile's server: the Worker running out of time, the Durable Object (DO) resetting, and a lost
notification. Benchmark 1 took 47 + 55 lines of spec. Each check ran in under a second, and it found both known bugs
in the old design. It also found a gap in the *fixed* design's liveness: a DO reset during an upload, or an upload
slower than `PENDING_GRACE`, can still leave a device answered 304 forever (`control.rs:158-163`, `:175-192`). The
Lean and Quint pilots found the same gap independently. Benchmark 2 took 107 lines. It caught every injected bug, and
it showed that the save order as built (`doc.rs:604-628`) renames the page in before the log is flushed, which breaks
G2 under power loss.

It cannot be the one framework:

- It has no proofs at all. Its author says a proof system "isn't a priority".
- Its link to the Rust code is action-level model-based testing only (a gRPC runner that isn't open source), with no
  way to replay a crash in the middle of an action.
- It can't schedule real threads (area B).
- It explores 0.6 to 2 thousand states a second, so it can only re-check the merge engine (area E) at sizes far below
  what `tests/exhaustive.rs` already covers natively.
- It is effectively one person's project (344 of 361 commits).
- An open soundness bug (#441) silently dropped states in my own save spec until a reachability check exposed it.

**Rating as the single framework: Weak.** It is a good design-level checker for D, and an adequate one for A and C.

## 2. Facts: setup and footprint (measured)

| | |
|---|---|
| Install | Release tarball `fizzbee-v0.5.4-macos_arm.tar.gz`, 32.6 MB, unpacked into `~/.cache/pile-formal/fizzbee/fizzbee-v0.5.4-macos_arm` (71 MB). It holds a Go checker binary, a Bazel-packaged Python parser with its own Python 3.12, and a zipped MBT scaffolder. A sparse clone of the examples and docs (`…/fizzbee/src`) adds 3.9 MB. **Total 75 MB.** Nothing was installed system-wide, and nothing went into `~/.claude` |
| Runs | `fizz [--preinit-hook 'CONST = value'] spec.fizz`. `--preinit-hook` overrides constants, which is how one spec carries the old design, the fixed one and the injected bugs |
| Per-check wall time | 0.4–3.6 s for every pilot. That is mostly the Python parser starting; the model checking itself took 4–600 ms |
| Throughput | ~2,000 nodes/s on small models, falling with size: 12,444 nodes in 7.7 s; 57,681 nodes in 99 s at **1.5 GB peak memory** (`channel.fizz` scaled up, `/usr/bin/time -l`) |
| Gaps hit | `fizz mbt-scaffold` calls `python`, which macOS doesn't have (a `python3` shim fixed it). The docs on `main` describe temporal formulas (`leadsto`, `until`) that v0.5.4 rejects (`mismatched input 'assertion'`), so I used the prefixed forms (`always eventually`) |
| CI | Linux tarballs are 290 MB (arm) and 352 MB (x86) compressed ([releases](https://github.com/fizzbee-io/fizzbee/releases)); a Docker workflow also exists. MBT needs a second download, `fizzbee-mbt` (7.6 MB, [releases](https://github.com/fizzbee-io/fizzbee-mbt-releases/releases)), plus a Rust test crate on tokio + tonic `[INFERENCE: a cached CI job runs all six pilots in well under a minute]` |

## 3. Facts: maturity (sources read 2026-10-29)

- **Releases**: v0.5.4 (2026-10-01), v0.5.3 (2026-08-24), v0.5.0–0.5.2 (May 2026), v0.4.0 (March 2026). The first
  tagged builds date from early 2025; the repo was created 2024-03-26 (GitHub API).
- **Activity**: pushed 2026-10-29; 51 pull requests merged in the last three months; 52 open issues.
  [GitHub](https://github.com/fizzbee-io/fizzbee): 366 stars, 24 forks.
- **People**: `jp-fizzbee` (Jayaprabhakar Kadarkarai) has 344 commits; the next contributor has 4. The bus factor is
  one. The company's front page is now [fizzbee.ai](https://fizzbee.ai/), "the AI Requirements Engineer", with the
  checker underneath `[INFERENCE: the product's focus is moving towards AI-assisted specification]`.
- **Production users**: I found none named. Searches turned up the author's posts, the HN launches
  ([2024](https://news.ycombinator.com/item?id=39904256), [MBT 2025](https://news.ycombinator.com/item?id=45503780))
  and an [interview](https://materializedview.io/p/fizzbee-tla-and-formal-software-verification) in which the author
  used TLA+ at Clumio before FizzBee. In that interview: "a proof system isn't a priority for FizzBee".
- **Licence**: Apache-2.0 (the checker, and the `fizzbee-mbt` crate). The MBT runner and server ship only as binaries
  from `fizzbee-mbt-releases` (Apache-2.0 on the release repo). The Homebrew formula's source link,
  `github.com/fizzbee-io/fizzbee-mbt`, returns 404, and the main repo's tree has no runner source (checked through
  the API).
- **Soundness issues open now** (GitHub issues):
  - [#441](https://github.com/fizzbee-io/fizzbee/issues/441): in an atomic step, a `oneof` branch that writes nothing
    after an earlier write is never explored, so an `always` assertion passes when it shouldn't. **Hit in this
    pilot**, see §5.
  - #427: symmetry reduction can miss liveness violations.
  - #387: a transition assertion checked on an intermediate `oneof` state.
  - #215: simulation runs more actions than configured.
  - Fixed: #212, a liveness check passing wrongly when crash injection was on (fixed by PR #220).
- **Rust integration**: the [`fizzbee-mbt`](https://crates.io/crates/fizzbee-mbt) crate, 0.1.1 (2025-11-17), 229
  downloads, built on tokio and tonic. The scaffolder generates `traits.rs`, `adapters.rs` and `test.rs`, one async
  method per *action*. Its Rust library has no notion of crashes, faults or restarts (no matches in
  `mbt/lib/rust/src`). The checker emits JSON node/link files, an `error-graph.json` and an HTML trace; there is no
  ITF output.

## 4. The bake-off

### 4.1 Benchmark 1, safety: the registry in two stores (`registry.fizz`)

How it's modelled:

- R2's removal note is a global variable.
- The DO is a role. `storage_removed` (its storage) is durable; `loaded`, `mem_removed` and `removing` are ephemeral.
  FizzBee's own role crash, `crash-role DO#0`, is the DO reset: ephemeral fields go back to their `Init` values and
  the request in progress dies.
- A failed copy is `oneof [True, False]`.
- `DESIGN` selects how a fresh instance loads. Old: it takes its copy (`mem_removed = storage_removed`). Fixed:
  `load_reconciled` (`control.rs:106-120`), with R2 as the truth and the request failing when the copy does.

| Run | Result | States | Counterexample |
|---|---|---|---|
| old, `BucketIsTheRegistry` | FAILED | 18 nodes | 6 steps: Remove → R2 written → `crash-role DO#0` → Authorize loads the copy, which lacks the removal (the reset-between-writes bug) |
| old, `STRONG = False` (the task's property) | FAILED `AckedRemovalHolds` | 65 nodes | 9 steps: copy fails (`Any:copied=False`) → acked anyway → `crash-role DO#0` → Authorize → B readmitted |
| fixed | PASSED, plus `exists AckedThenFreshInstance` reached | 93 nodes, 78 unique | — |
| fixed, larger bounds (14 actions) | PASSED | 123 / 103: the space is saturated | — |

### 4.2 Benchmark 1, liveness: the lost notification (`manifests.fizz`)

How it's modelled:

- The Worker is a role whose calls to the DO can be lost. FizzBee injects that on every role-to-role call: "request
  never sent / processed but response lost". The Worker's death is `crash-role Worker#0`.
- `Poll` (device B listing `m/`) and `GraceEnds` (`finish_stale`, `control.rs:175`) are `fair`.
- The property is `always eventually seen_m == r2_m`. v0.5.4 has no `leadsto`; with one write the two say the same.

| Design | Result | Counterexample |
|---|---|---|
| old | FAILED liveness, 22 nodes | Write lands in R2 → `crash-role Worker#0` before `changed` → Poll gets 304 forever (a lasso) |
| fixed, as built | **FAILED**, 46 nodes | `begin` stored → `crash-role DO#0` → the fresh instance finishes the stored pending at once (`restore_pending`, `control.rs:158-163`) → B lists: a new epoch and nothing new → the R2 put lands → the Worker dies before `manifests_changed` → 304 forever |
| fixed, with `GRACE_OUTLIVES_REQUESTS = False` | FAILED the same way through `GraceEnds` | A put slower than `PENDING_GRACE` (30 s, `control.rs:26`): the next request finishes it as stale before it lands |
| proposed | PASSED, 38 nodes | — |

The proposed design does two things. A fresh instance keeps the stored changes pending; they carry `since`
(`control.rs:152`) and are finished by the grace like any other. And the bucket write is bounded by a deadline shorter
than the grace. The second is modelled as "`GraceEnds` only once no write is in flight", which is the assumption the
fix in `sync-server.md` ("the write either landed or didn't") leaves unstated.

`[INFERENCE]`:

- The reset path needs a DO restart while a Worker request is between `/manifest-begin` and its put landing, and then
  that request's end being lost. That is rare but possible on Cloudflare, where the Worker and the DO are separate.
  The native server's `LocalControl` lives in the same process as its requests, so a restart kills them too.
- It is not yet confirmed by a test against the code. A `rules.rs` test would do it: begin, then
  `restore_pending` on a new control, then list, then a bucket put, with no end.

### 4.3 Benchmark 2, saving under power loss (`save.fizz`)

How it's modelled:

- One role, `Mac`. Durable fields: `log_disk`, `tmp_disk` and `dir_disk`. Ephemeral fields: `log_cache`,
  `tmp_cache`, `dir_cache` (the OS cache) and `booted` (pile's memory).
- **Power loss** is `crash-role Mac#0`. It empties the OS cache and kills the save thread. **A pile crash alone** is
  FizzBee's thread crash at any yield point, which keeps the OS cache. Both are built in.
- **"Partly kept"** isn't built in, and I wrote it by hand at each write:
  - A log record may reach the disk early, but only as a prefix. A record after a lost one is cut by the scan
    anyway: `log.rs:429`, G3.
  - The temp file's data may reach the disk not at all, in part (`PARTIAL`, a mix) or whole.
  - The rename (`RENAME_SWAP`, `save.rs:238`) may reach the disk before the folder flush.
- `F_FULLFSYNC` (`save.rs:26-37`) and the folder `sync_all` (`save.rs:169`) make their part durable.
- The properties are checked in every state, against the disk as it stands, which is what recovery would see if the
  power went right then:
  - `AckedTextKept` (G1)
  - `NeverMixed`
  - `WriteAhead` (G2)
  - `FileCurrentWhenSaved` (`Event::Saved`: "the file now holds", `writer.rs:134`)

| `ORDER` | Result | Nodes | Counterexample (steps) |
|---|---|---|---|
| `log_first` (log flushed, then temp, sync, swap, folder flush, ack) | PASSED, all three reachability checks reached | 30 (17 unique) | — |
| `as_built` (`doc.rs:604` record unflushed → `:613` replace → `:628` `log.sync`) | FAILED `WriteAhead` | 37 | 11: the record stays in cache → temp synced → swap → folder flushed → power lost: the page holds NEW and the log doesn't. The other three properties pass (checked with `WriteAhead` disabled: 495 nodes) |
| `skip_tmp_sync` | FAILED `NeverMixed` | 22 | 11: the rename reaches the disk, the temp data doesn't → power lost → the page is `EMPTY` |
| `ack_before_log_flush` | FAILED `AckedTextKept` | 9 | 7 |
| `ack_before_dir_sync` | FAILED `FileCurrentWhenSaved` only | 28 | 13. With the log flushed first, the text survives; only the "file is current" promise breaks |

The `as_built` finding matches the one the Verus pilot confirmed with a test and fixed (`verus.md` §"A finding about
pile's real order"; uncommitted). No text is lost. On the next open the page's text is taken in as an edit from
outside.

Two artefacts the run exposed, both worth knowing about FizzBee:

1. **Issue #441 under-explored the spec.** The first version said `self.dir_cache = "tmp"`, then
   `early = oneof [False, True]`, then wrote only if early. The "rename only in cache" branch was never explored
   (`exists RenameOnlyInCache` failed), so every run quietly assumed renames reach the disk at once. Rewriting each
   `oneof` so that every branch assigns fixed it. The spec now carries one `exists` check per fault branch.
2. **A second concurrent `Save`** wrote into the temp file's inode, which by then was the page. That is a spec slip
   the first run hid; `Mac.Save: max_actions: 1` fixed it.

### 4.4 Area A extra: another app between any two steps (`outside.fizz`, G7)

The other app saves atomically or in place, once, at any point in pile's save.

- **APFS** (swap, then check what was swapped out, `save.rs:244-249`): PASSED, 41 nodes. With the swap-back removed
  (a mutation), it FAILED.
- **FAT** (check, then rename, `save.rs:117-119`): FAILED in 9 steps. The other app renames in between the check and
  pile's rename, and its text is unlinked. This is the window the code's comment already admits.

### 4.5 The bake-off's measures

| | B1 safety | B1 liveness | B2 power loss |
|---|---|---|---|
| Spec lines (total / without comments and config) | 89 / 47 | 100 / 55 | 172 / 107 |
| Time to write (me, first FizzBee use) | ~25 min | ~35 min, including the restructure after "fixed" failed | ~45 min, including the #441 detective work |
| Time to check | 0.4–0.6 s wall; 5–30 ms checking | 1.4–2.5 s wall; 9–23 ms | ~3 s wall; 7–23 ms |
| State counts | 18–123 nodes | 22–52 | 9–37 (2,467 at 10 actions) |
| Counterexample | A list of steps, each with the full state as JSON. The step names are the action (`DO#0.Remove`), `thread-0` for "the next statement" (with no line number), `Any:copied=False` for a choice, and `crash-role DO#0` / `crash` for faults. There is also an HTML step viewer and a Graphviz graph. I could read each trace in a minute; the unlabelled `thread-0` steps take some state-diffing | same; a liveness failure ends in the stuttering step that repeats | same |
| Tie to the Rust | none built. MBT could drive `Gateway` against an in-memory bucket, one request per action (`fizzbee-mbt`), but not a reset in the middle of a request | none built; the same limit | none possible for crashes in the middle of a save: MBT calls whole actions, and pile has no filesystem seam to inject into yet (`PLAN-guarantees.md` §6) |

Probes for B and E, with the same measures:

- **`channel.fizz`, B as a protocol**: the pad → writer FIFO, `Failed`/`resend` (`pad.rs:1309-1337`) and `Updates`
  (`writer.rs:317-347`). The model passes: 243 nodes in 0.1 s.
  - `no_resend` fails liveness: a failed batch never resent.
  - `rejected_counted` fails `SavedMeansHeld`: a rejected batch counted as saved.
  - `stale_held` passes: the resend covers it.
  - The first run gave a **false liveness failure**: a run cut off at `max_actions` ends in a stutter, and the checker
    took it for a fair run that stops.
- **`rga.fizz`, E as an algorithm**: a plain insert-only RGA. Two replicas × 2 edits: 2,732 nodes / 951 states in
  1.6 s, PASSED. `no_tiebreak` fails in 6 steps. The first run showed that a plain `func` called from an `atomic`
  action yields, so two deliveries interleaved and applied one op twice; `atomic func` fixed it. Three replicas:
  see §6.1.

## 5. Compared with Quint and TLA+ on crash semantics and liveness

| | FizzBee | Quint / TLA+ |
|---|---|---|
| Crash at any step | Built in: a serial action yields after each statement, and a crash can happen at any yield. The spec reads in code order with no program counter | By hand: a `pc` variable and one action per step, or a crash action that resets variables. More lines, every state visible |
| Process crash vs power loss | `@state(ephemeral=…)` with a role crash covers "memory lost, disk kept" and kills the role's threads (checked with two throwaway probes, not kept) | By hand, the same idea |
| "Unflushed writes partly kept" | Not built in. Hand-written `oneof` at each write, as in Quint | Same |
| Lost messages | Automatic on every role-to-role call (request lost; processed but answer lost) | By hand: a message set and a drop action |
| Semantics you must know | Where yields fall (after statements; at fizz function calls, even inside `atomic` unless the callee is `atomic func`); `require` mid-action blocks the thread; ephemeral fields reset to `Init` values, not to the disk's; `max_actions` truncation is read as stuttering | Explicit: a state is the variables, a step is an action. Fewer surprises |
| Soundness track record | Open #441 (hit here), #427, #387; #212 fixed in 2025 | TLC: decades of industrial use; Apalache: symbolic and bounded |
| Safety | `always`, `exists`, transition assertions | Invariants, action properties |
| Liveness | `fair` / `fair<strong>` per action, `fair oneof`, `eventually always`, `always eventually`. Formulas (`leadsto`, `until`, `possibly`) are on `main` only. A probabilistic (Markov chain) mode is unique to it | Full TLA with WF/SF in TLC. Quint passes liveness to Apalache/TLC `[INFERENCE: Quint's own simulator checks only safety]` |
| Unbounded proof | None, and none planned | TLAPS (TLA+); Quint specs can be moved to TLA+ |
| Speed | 0.6–2 k states/s, 1.5 GB at 58 k states | TLC: millions of states a minute on a laptop `[INFERENCE from common experience, not measured here]` |
| Tie to Rust | Action-level MBT over gRPC, closed runner, no crash replay | Quint: ITF traces, read by the `itf` crate in a Rust test |

## 6. Area by area

| Area | Rating | Why |
|---|---|---|
| **A. Saving and the edit log** | **Adequate** | The crash vocabulary fits: a thread crash is pile killed, a role crash is power lost. `save.fizz` and `outside.fizz` caught every injected bug and the real `as_built` order in seconds. Against: "partly kept" is hand-written; G3 (torn records, checksums) is abstracted, not checked; #441 silently hid a branch until reachability checks were added; and there is no way to tie it to `save.rs`/`log.rs`. MBT can't crash in the middle of an action, and nothing proves the code |
| **B. UI ↔ writer** | **Weak** | The protocol model works: `channel.fizz` found both injected E5-style bugs. But the risk in B is real threads over `mpsc` channels and a `Condvar` (`writer.rs:51-77`). FizzBee never runs or schedules them. MBT's "concurrent testing" runs adapters in parallel without controlling the interleaving `[INFERENCE from the MBT docs' feature table]`. Shuttle or Loom does this; FizzBee can't |
| **C. Sync protocol** | **Adequate** | Roles, message loss, crashes and fairness fit push/pull/manifests, rollback (`lib.rs:1384-1387`) and copied devices. But at 0.6–2 k states/s, only two or three devices with one or two manifests are practical. `tests/simulation.rs` already runs the *real* code over twelve seeds with cuts, lost answers, restarts and clones. There is no unbounded result for G5/G8 with any number of devices |
| **D. Sync server** | **Strong** (design level) | Worker, DO, R2 and lost calls map one to one onto roles, a role crash and RPC loss. Both benchmark bugs were found in under a second. The fixed design's remaining liveness gap was found too, and the timing assumption it rests on was made explicit. Requests are actions, so action-level MBT against `pile-server`'s traits (`Bucket`, `Bell`, `Control`) would be a real tie `[INFERENCE: not built; it needs tokio in a dev-dependency and the closed MBT runner]` |
| **E. Merge engine** | **Weak** | Convergence is easy to state (`rga.fizz`), but only for a bounded number of histories, at ~1–2 k states/s. `tests/exhaustive.rs` already enumerates 3 writers × 2 edits natively on the real `pile-merge`, with two oracles. Rewriting eg-walker (`walk.rs`, 637 lines) in Starlark would be a second implementation with no link to the first. No proof of "every history" is possible |

### 6.1 E probe at three replicas

| `rga.fizz` bound | Result |
|---|---|
| 2 replicas × 2 inserts | PASSED: 2,732 nodes / 951 unique, 1.6 s |
| 3 replicas × 1 insert | PASSED: 4,077 nodes / 1,037 unique, 4.1 s, 267 MB peak |
| 3 replicas × 2 inserts | **Did not finish in ~58 minutes**; stopped by the hour-long job limit |

`tests/exhaustive.rs` covers 3 writers × 2 edits, inserts *and* deletes, on the real engine, and its header says
"the default bound runs with the suite" (`exhaustive.rs:1-5`). FizzBee can't reach that bound even for a simpler
algorithm.

## 7. Learning curve and readability

- **Sahil could read these specs.** `save.fizz`'s `Save` action reads like `doc.rs` with `oneof` where the disk
  chooses, and `registry.fizz` reads like the request handler. Of all the candidates this is FizzBee's real strength.
- **The cost is in the implicit semantics.** The pitfalls I hit:
  - where yields fall (a `func` called from `atomic`);
  - `require` in the middle of an action blocks the thread;
  - the order of the `atomic fair action` keywords;
  - `max_actions` producing false liveness failures;
  - a frontmatter typo that is only caught at run time;
  - #441.

  Each cost 5–15 minutes, and two of them would have let a wrong spec pass. Every pilot needed `exists` reachability
  checks to be trustworthy.

## 8. Unbounded proof, liveness, fairness

- **Unbounded proof**: none. Every check is bounded by `max_actions` and finite data.
- **Liveness and fairness**: weak and strong fairness per action and per `oneof`, and lasso counterexamples. They
  worked here. In v0.5.4 the formulas are limited to `always`, `eventually always` and `always eventually`, and the
  docs say liveness checking "is very early, and will be slow".
- **Probabilistic liveness and performance modelling** (the Markov chain mode) are unique to FizzBee, and could model
  the doorbell's request budget `[INFERENCE: not tried]`.

## 9. If forced to pair it

FizzBee for designs A, C and D, plus:

- **Shuttle** for B, the real threads.
- **Kani or Verus** for the log core and offsets: code-level, all inputs up to a size, or proved.
- **Lean with Aeneas** (or the existing exhaustive tests) for E.

That is three or four tools, which breaks the one-framework rule. FizzBee reaches neither code nor proofs. Even its
own testing tie is closed-source and doesn't cover the faults it models. If a model checker is to be the spine, Quint
(with ITF into Rust tests) or TLA+ (with TLAPS later) can take the same role with a sounder checker and a path to
proofs. FizzBee's only edge over them is readability.

## 10. Facts vs inference

**Facts (observed here or read at a cited source)**:

- Install size, run times, state counts and peak memory.
- Both Benchmark 1 bugs found in the old design. "Fixed" fails liveness through `restore_pending`; "proposed"
  passes.
- Every Benchmark 2 variant behaves as in the table.
- The `as_built` order at HEAD: `doc.rs:604` → `:613` → `:628`.
- The #441 effect on the first `save.fizz`.
- v0.5.4 rejects `leadsto`.
- `mbt-scaffold` needs `python`.
- The MBT Rust crate has no crash support.
- The runner's source repo returns 404.
- Commit counts, release dates, licence and open issues.
- The author's quote on proofs.

**Inference**:

- The restore_pending gap needs a confirming test, and how often it happens depends on whether Cloudflare keeps a
  Worker request alive across a DO reset.
- APFS may persist a rename before an unflushed log record. This is the model's assumption, as the task's semantics
  state it.
- TLC's speed.
- The company's focus.
- CI time.
- Whether MBT against `pile-server` would work.
- Quint's liveness path.

## 11. Files

`pilots/fizzbee/`, text only:

| File | What |
|---|---|
| `registry.fizz` | Benchmark 1, safety |
| `manifests.fizz` | Benchmark 1, liveness |
| `save.fizz` | Benchmark 2 |
| `outside.fizz` | G7 |
| `channel.fizz` | B probe |
| `rga.fizz` | E probe |

Each file's header gives its run lines. Runs here copied each spec to `/tmp/fbrun` with `--output-dir /tmp/...`,
because `fizz` writes a `.json` next to the spec and an `out/` folder. Nothing under `crates/` was changed by this
work.
