# pile's guarantees: what never gets lost, and how we know

Status: **Discussed with Sahil 2026-10-24; parked until most of the editor work (`PLAN-editor.md`) is done.** Nothing
here is built yet. When work starts, it starts with the seams (§6) and `GUARANTEES.md` (§1).

**2026-10-29, proposed for Sahil's approval:** one modelling framework, **Quint**, after a bake-off of six candidates
on pile's own problems (`research/formal/README.md`). It replaces the mixed set of tools in §2–§5: Quint specs for
saving, sync and the server, their traces replayed through the real Rust; Shuttle (a Rust test library, not a second
spec language) for the UI ↔ writer threads; the merge engine keeps its exhaustive checks and oracles, with Lean noted
as the only route to a proof for every history, not adopted. Kani, Verus, Aeneas and TLAPS are not planned.

## What Sahil asked for

> The headache of what is saved and what isn't is abstracted away by pile. I don't need to worry what happens to a
> note: as soon as I write in it, I want to be confident it will be there. (2026-10-24)

And: fuzzing and property tests stay the backbone for the parser, the editor commands, the layout and input; formal
methods only where a bug silently loses data. Every option gets judged, none dismissed.

## 1. The guarantees, stated

"Saved" disappears as a concept. The `.md` file being current for other apps is a separate, weaker promise that
follows a pause in typing; the safety of what you wrote rests on the edit log.

Measured on this Mac (APFS, M4, 2026-10-24, a 60-byte append):

| Operation | p50 | p99 |
|---|---|---|
| `write()` of one log record | 0.002 ms | 0.005 ms |
| `fsync` (does not reach the disk on macOS) | 0.012 ms | 0.024 ms |
| `F_FULLFSYNC` (reaches the disk) | 3.0 ms | 4.2 ms |
| folder `fsync` after a rename (2026-10-29, median of 100) | 0.003 ms | — |
| folder `F_FULLFSYNC` after a rename (accepted on APFS) | 3.7 ms | — |

| If… | Promise | What it takes |
|---|---|---|
| pile crashes, is killed, or a pile bug panics | Nothing you saw on screen is lost | Write each editor change to the log as it happens (today: a 100 ms batch first; a write costs 2 µs) |
| The power goes, macOS panics | At most the last few milliseconds of typing | Group commit on the writer thread: after a write, flush the log; records arriving during a flush go in the next one. One flush in flight; loss window ≈ one flush (~4 ms here). Today: up to 2 s |
| The disk dies, the Mac is lost | What reached another device or the bucket survives | Push soon after a pause; show quietly when a page exists on one device only |
| pile writes wrong text (a merge or editor bug) | The edits it came from are never destroyed; the right text can be computed again | Append-only, write-once history (exists); proved or checked that nothing rewrites it |
| The promise can't be kept: disk full, permissions, a volume that ignores `F_FULLFSYNC` (network, FUSE: `save.rs` falls back to `fsync`), sync failing for hours | pile says so; this is the only time saving surfaces | Detect each; warn once on volumes that can't really flush |

The iPhone's flush cost must be measured before the same window is promised there.

Claims for `docs/GUARANTEES.md`, each with the assumptions that bound it:

| # | Claim | Holds as long as |
|---|---|---|
| G1 | Durability: everything typed survives a crash; a power loss loses at most one flush window | The disk honours `F_FULLFSYNC` |
| G2 | Write-ahead: the `.md` file never holds text the log can't reproduce | — |
| G3 | A torn write loses at most that record, never one before it | Checksums intact |
| G4 | Convergence: devices with the same set of edits hold the same bytes | — |
| G5 | No lost edits across devices: every accepted edit reaches every device that keeps syncing, and its text is in the page unless a later edit deletes it | Some copy survives (a device or the bucket) |
| G6 | pile's own bugs are undoable: raw edits are append-only, write-once; the text is computed from them | Nothing rewrites history outside the deliberate clean-up step |
| G7 | Another app's write to a file is never overwritten without first being recorded as edits | The swap-rename and FSEvents path (`PLAN-sync.md`) |
| G8 | Corrupt, rolled-back, forked or replayed bucket data is rejected, never applied | The key isn't compromised; devices holding it are trusted (`PLAN-sync.md` threat model) |

G2's order is enforced and tested on every path that writes a page (`crates/pile-core/src/doc.rs`): `save_unless_changed` flushes the log (`doc.rs:610`) before `save::replace` (`:616`), and `create_page` (`:302`) and `create_from_elsewhere` (`:934`) before `save::write_new`; `save`, `take`, the first keystroke, recovery on open and `close` all write through `save_unless_changed`. The `save` record after the file is in place is left to the next flush: if a power cut loses it, the file holds the log's latest state, which `look` and `DocLog::open` treat as pile's own, and open records the lost `save` again (`log.rs:861`). Tested by `a_power_cut_right_after_the_file_is_replaced_leaves_a_file_the_history_reproduces` (`doc.rs`) and `crash_between_rename_and_save_record_is_clean` (`log.rs`), which cut each log segment back to its last flushed length (`log::power_cut`). Found by the Verus pilot (`docs/research/formal/verus.md`); before the fix the log was flushed only after the folder flush.

A page's rename is flushed like its bytes: `save.rs` puts the folder through `full_sync` (`F_FULLFSYNC`, `fsync` where refused) after every rename into it. A plain `fsync` of an APFS folder returns in 3 µs, too fast to have written anything; `fcntl(2)` says `F_FULLFSYNC` drains the drive and persists what was flushed before it, and xnu passes it to the file system for any vnode, folders included. LevelDB flushes its folder with `F_FULLFSYNC` when it syncs a new manifest, because "fsync() doesn't guarantee durability past power failures" (`env_posix.cc` `SyncDirIfManifest`, `SyncFd`). SQLite's plain folder `fsync` (`os_unix.c`, `full_fsync(dirfd, 0, 0)`) is for a new journal, not a rename into place. Cost: one more ~3.7 ms flush per save, after a pause in typing, not per keystroke. What it changes: the `save` record is written only once the folder flush returns (`replaced.synced?`, `doc.rs:628`), so a durable `save` record now means a durable rename. Before, a power cut could keep the record and lose the rename: the folder then points at the older file, whose hash isn't the recorded save's, and open would take the older text as a change from outside (`log.rs:871`, `Recovery::External`), recorded as an edit undoing the newer text (still in the history, G6). A lost rename now only ever comes with a lost `save` record: open finds the file at the previous save, reads it as unsaved typing (`Recovery::Unsaved`) and writes the newer text again. Tested by `a_power_cut_that_loses_the_rename_brings_back_the_newer_text_from_the_history` (`doc.rs`), which puts the old file back by its inode after `log::power_cut`.

The log's and the backup's folder flushes are full too, and the names that had none now get one, since a file flushed into a folder whose entry is lost is lost with it (not yet covered: `restore`'s output and `.pile/` when the pile id is first made, `backup.rs`):

| Where | What a lost entry would lose | How often | Flush |
|---|---|---|---|
| A new log segment (`log.rs` `roll_at`: a document's first record, the first of each day) | Every record flushed into it: G1 and G3 broken, the loss reaching back past the flush window. Before, nothing flushed a new segment's folder at all | Once per document per day it's written, plus once after each open (a resumed segment may be one a crashed run never entered) | The segment's folder with the first `DocLog::sync` after (`log.rs:1288`), so it rides the group commit; the record is durable only when both return |
| New folders (`save::create_dirs`: `log/<doc>/<writer>`, an object's fan-out folder, a page's folder, the backup store) | Everything in them | Once per folder ever | The folder each is made in, as it's made. A process killed between making one and flushing its parent leaves an entry the next run finds and doesn't flush again; a power cut after that could lose it |
| Moving pre-v2 segments into the writer folder (`move_unmoved`) | The move, which open does again; both folders are flushed so a segment is never found in neither | Once per document, ever | Both folders |
| `rename_history` (a document's whole history to a new id) | The rename: the history found under the old id, while the page opens under the new one | When a file's id changes | `log/` |
| Backups (`backup.rs` `sync_dir`) | Objects a manifest names, or the manifest: a snapshot that can't be restored | Hourly; one flush per fan-out folder that got a new object (up to 257 on the first backup, about a second) and one for `snapshots/` | Each folder |

Tested by `a_new_days_segment_keeps_what_was_flushed_into_it_through_a_power_cut` (`log.rs`): `log::power_cut` now drops a segment whose folder wasn't flushed since it was made or found, flushed bytes and all, and the test fails with the folder flush taken out (as does the lost-rename test above).

"Never lost" means: unless every copy is gone, or an assumption above fails. The doc says that out loud.

## 2. Where each technique goes

```mermaid
flowchart LR
  E[Editor / commands] -->|Changed ops| W[Writer thread]
  W --> L[Edit log segments]
  W --> F[.md file, atomic swap]
  L --> P[pile-sync push]
  P --> B[(Bucket: write-once chunks + manifests)]
  B --> Q[pile-sync pull]
  Q --> T[take_in / merge]
  T --> L
  T --> F
  X[Other apps] --> F
```

| Part | Claims | Technique | Why |
|---|---|---|---|
| Writer + log + save (`pile-core` `writer.rs`, `log.rs`, `save.rs`, recovery in `doc.rs`) | G1, G2, G3, G7 | A Quint model of the write sequence with a crash at every step and power-loss semantics (unflushed writes lost or partly kept; rename atomic; a folder needs its own flush), checked exhaustively; deterministic simulation of the real code on a simulated filesystem; Kani on the small functions; a Verus trial on the log core (§4) | Small state space; where the E5 reviews found three data bugs (a rejected batch counted as saved, torn records, catch-up under the wrong source) |
| UI ↔ writer channel (`pile/src/pad.rs` → `Writer`) | G1, G2 | Shuttle (or Loom) over the real threads | The E5 review found a version gap dropping every later edit, and a failed batch never resent |
| Sync protocol (`pile-sync` push/pull/manifests, `Doc::take_in`) | G4 (protocol), G5, G8 | Deterministic simulation first (devices, a carrier that drops, reorders, delays, duplicates, partitions and rolls back; crashes mid-push and mid-pull); a Quint model; later TLAPS or Ivy for "any number of devices" | Interleavings are where fuzzing is weak; `Store` is already a trait (`pile-sync/src/store.rs:12`) |
| Merge engine (`pile-merge`) | G4 (algorithm), G6 | Keep: exhaustive cases up to 3 writers × 2 edits, property tests, diamond-types and the slow reference as oracles; add mutation testing (cargo-mutants, planned in `PLAN-sync.md`). Later: a proof of convergence (§4) | Already bounded model checking; a divergence is detected (hash alarm) and repairable without loss |
| Other apps (FSEvents, check-then-swap) | G7 | Part of the writer model: another writer may act between any two of pile's steps | A classic race; cheap to model |
| Parser, commands, layout, IME | none of G1–G8 | Fuzzing and property tests against oracles (incremental = full parse, no byte outside the edit changes, …) | Huge input spaces, messy specs (CommonMark, Typora, AppKit); a formal spec would be as large and as wrong as the code |

## 3. Keeping models and code honest

1. **Each model invariant is a named claim** (G3 → "every record flushed before a crash is readable after recovery").
2. **Model-based tests:** traces from the model drive the real code. Quint emits them in its trace format (ITF); the
   Rust `itf` crate reads them, so a test replays a trace against `Doc`/`Writer` on the simulated filesystem and
   compares states step by step.
3. **Trace validation on real use:** the edit log is a trace of what pile did, with hashes on `save` and `merge`
   records. Real logs (Sahil's, read-only, as Sync 2 already replays them) are checked against the spec's rules.

At run time the existing safety net stays: `merge` records carry the merged text's hash, so two devices with the same
heads and different text raise an alarm and keep the text.

## 4. Tools, judged

Criteria: the strength of the claim (for all inputs and crash points, or up to a size); what breaks when code
changes (churn); how much of pile's real risk it covers; the tie to the Rust we ship; who can maintain it.

What a full proof could target:

| Target | Size | If wrong | Found today by |
|---|---|---|---|
| Log core: append, scan, cut a torn tail, catch-up, log-before-file order | A few hundred lines | Silent loss: the one unrepairable failure | Reviews, after the fact |
| Offsets: body ↔ file, UTF-8 boundaries, record encode/decode | Small pure functions | Text in the wrong place, corrupt records | Property tests |
| Merge convergence (Eg-walker) | ~1,000 lines + a 150-line reference | Devices disagree; detected and repairable, nothing lost | Exhaustive small cases, two oracles |
| Sync protocol safety | Protocol | An accepted edit never arrives | Planned simulation and model |
| Parser, commands, layout | Huge | Wrong display or edit | Fuzzing |

| Tool | What it is | Fit in pile | Precedent | Cost, churn | Verdict |
|---|---|---|---|---|---|
| **Quint** | TLA's semantics in a typed, programmer-friendly syntax; simulator; Apalache backend; ITF traces | Specs of the log/writer/save sequence and the sync protocol | Informal Systems; protocol work | Days to weeks per model; changes with the protocol | **Chosen for the specs**: readable, links to Rust tests through ITF; liveness through export to TLA+ and TLC |
| **TLA+** (TLC, Apalache) | The standard specification language and checkers | Same as Quint | AWS, Azure Cosmos DB, MongoDB; trace validation in Microsoft CCF and etcd | Same; maths notation | **Used through Quint** where TLC's fairness checking is needed (convergence, eventual delivery) |
| **Stateright** | Model checker whose models are Rust actors, runnable for real | Sync, if written as actors | Smaller community | Restructuring pile-sync into actors; file-crash semantics hand-written | **Not chosen**: our riskiest part (file crashes) is its weakest; worth it only to avoid any non-Rust spec |
| **P** | State machines with systematic testing; PObserve checks production logs | Sync protocol | Microsoft; AWS S3's strong consistency | Its own toolchain | **Credible alternative** for the sync protocol; Quint wins on the Rust test link |
| **Alloy 6** | Relational, bounded | Structural invariants: log shape, manifests, heads | Many design studies | Low; bounded scopes | **Optional** for manifest/structure invariants; weak for behaviours over time |
| **Deterministic simulation** (FoundationDB style, hand-rolled; madsim/turmoil are tokio-bound and pile-core uses threads) | The real code on a simulated world, one seed per run | Writer/log and sync | FoundationDB, TigerBeetle | About a week, after the seams | **First, highest value per hour** |
| **ALICE / CrashMonkey** | Research tools enumerating crash states a filesystem allows over an app's syscalls | The idea for our simulated filesystem | OSDI '14, OSDI '18 | Linux tooling | **The method is adopted** inside the simulator (macOS persistence model), not the tools |
| **Shuttle / Loom** | Systematic scheduling of real Rust threads | UI ↔ writer channel, Failed/resend | AWS (Shuttle), Tokio (Loom) | Days | **Do it** |
| **Kani** | Bounded model checking of Rust (CBMC) | Offsets, encode/decode, tail cutting, for all inputs up to a size | AWS Firecracker, Rust std | Days; harnesses beside the code | **Do it**, alongside the seams |
| **Verus** | Proofs in Rust, SMT-checked, on a Rust subset | Prove the log core against an explicit crash model | Microsoft [verified-storage](https://github.com/microsoft/verified-storage) (a crash-consistent append-only log); [PoWER, OSDI '25](https://www.usenix.org/system/files/osdi25-leblanc.pdf) (crash consistency and corruption detection). Both on persistent memory, not a filesystem | Weeks for a few hundred lines; proofs several times the code; module changes rarely | **A time-boxed trial** on the log core after the simulator (its filesystem model is the proof's crash model). Stop if a change costs weeks |
| **Creusot** | Rust proofs via Why3 | Same targets as Verus | Inria; CreuSAT | Comparable; an extra toolchain | **Judged in the same trial**; Verus first for the storage precedent |
| **Prusti** | Rust proofs via Viper (ETH) | Same | Academic | [INFERENCE] development may have slowed: check its release state before relying on it | **Below Verus and Creusot** unless its status checks out |
| **Aeneas + Lean** | Translates safe Rust to pure Lean functions for proofs | Prove convergence of the merge's slow reference; differential tests tie the engine to it | Microsoft, [SymCrypt](https://www.microsoft.com/en-us/research/blog/verifying-rust-cryptography-in-symcrypt-from-standards-to-code) | Research-level, months; the reference rarely changes | **Best route to "converges for every history"**; after the log work, since divergence is detected and repairable |
| **Isabelle** | Proof assistant; a public CRDT framework | Eg-walker convergence as an algorithm | [Gomes, Kleppmann et al., OOPSLA '17](https://martin.kleppmann.com/2017/10/25/verifying-crdt-isabelle.html) proved strong eventual consistency for RGA and others | Months of expert work; says nothing about our Rust | **Strong credibility, weak code tie**; pairs with Aeneas |
| **Lean** (directly) | Proof assistant | Same role as Isabelle | mathlib; growing systems use | Same, without the CRDT framework | **Preferred over Isabelle if Aeneas is used** (one prover) |
| **Coq / Rocq** | Proof assistant | Same | Verdi, much distributed-systems work | Same; no Rust path as direct as Aeneas | **Valid; Lean wins for pile** on the Aeneas link |
| **TLAPS** | Unbounded proofs of TLA+ invariants | "No accepted edit is lost" for any number of devices | Paxos, Raft specs | Weeks per invariant on a stable spec | **After model checking**, once the protocol stops changing |
| **Ivy** | Protocol proofs in a decidable logic | Same as TLAPS | Raft, Paxos | Learning cost; the model must fit its logic | **Alternative to TLAPS**; a Quint/TLA+ model points to TLAPS |
| **Dafny** (IronFleet) | Verified language compiled to others | Would mean rewriting the core | IronFleet | A rewrite and a second language in the product | **Not a fit**: the proof wouldn't be about the Rust we ship |

## 5. What gets proved, what gets checked

| Claim | Strength aimed for |
|---|---|
| G1–G3 (log core, offsets) | Proved (Verus trial, Kani) on top of simulation |
| G1, G2 (UI ↔ writer) | Systematic scheduling (Shuttle) + simulation |
| G5, G8 (sync safety) | Model-checked (Quint/TLC) and simulated; proved later (TLAPS) |
| G4 (convergence) | Exhaustively checked to a size, two oracles; proof planned (Aeneas + Lean, or Isabelle) |
| G6 (history never destroyed) | Model invariant + simulation + Verus where it lives in the log core |
| G7 (other apps) | Model-checked with the writer model; simulated |
| Parser, editor, layout | Fuzzed and property-tested against oracles |

## 6. Order

1. **Seams** (after the editor work that touches `pile-core`): a filesystem trait in pile-core (today `std::fs` is
   used directly; only `Sink` in `log.rs:717` and the `Segment` wrapper are abstracted); an injectable clock
   (`pile_core::time::now()` is global); a step mode for the writer thread; a simulated `Store` and simulated devices.
2. **`docs/GUARANTEES.md`** with §1's claims and numbers; the guarantee changes (a log write per change, group commit,
   the "can't keep the promise" notices); the iPhone flush measured.
3. **Kani** on offsets, encode/decode, tail cutting; **Shuttle** on the UI ↔ writer channel.
4. **Deterministic simulation** of writer/log and sync: crash anywhere, partitions, reorder, rollback; G1–G5, G8 checked
   after every step against a ground-truth record of every accepted edit; any failure replays from its seed.
5. **Quint models** (writer/log/save; sync), TLC for liveness; model-based tests and trace validation on real logs.
6. **Verus trial** on the log core (Creusot judged alongside); decide from what one change costs.
7. **Later:** TLAPS (or Ivy) for sync safety at any scale; a convergence proof (Aeneas + Lean, or Isabelle).

## Open questions

1. Is "nothing lost on a crash, a few milliseconds on power loss" the bar? (Proposed 2026-10-24; awaiting Sahil.)
2. The iPhone's flush cost, and whether the same window holds there.
3. Fault model scope: disks that lie about flushing, a misbehaving device that holds the key (trusted today).
4. Which claims must be "proved for all cases" before pile says them publicly, and which "checked to a size".
