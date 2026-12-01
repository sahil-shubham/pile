# pile's guarantees: what never gets lost, and how we know

Status: **Discussed with Sahil 2026-10-24; parked until most of the editor work (`PLAN-editor.md`) is done.** Nothing
here is built yet. When work starts, it starts with the seams (§6) and `GUARANTEES.md` (§1).

**2026-10-29, approved by Sahil:** one modelling framework, **Quint**, after a bake-off of six candidates
on pile's own problems (`research/formal/README.md`). It replaces the mixed set of tools in §2–§5: Quint specs for
saving, sync and the server, their traces replayed through the real Rust; Shuttle (a Rust test library, not a second
spec language) for the UI ↔ writer threads; the merge engine keeps its exhaustive checks and oracles, with Lean noted
as the only route to a proof for every history, not adopted. Kani, Aeneas and TLAPS are not planned.

**2026-10-30, approved by Sahil:** **Verus** for proofs over the code itself, wherever a small function carries a
guarantee (`research/formal/code-level.md`): pile's own functions are the verified ones (no copies), the proofs erase
at compile time, `scripts/check-verus.sh` runs them with planted bugs that must fail; what's trusted has a property
test each. Hot-path migrations are kept only if the A/B benches are level.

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

G2's order is enforced and tested on every path that writes a page (`crates/pile-core/src/doc.rs`): `save_unless_changed` flushes the log (`doc.rs:633`) before `save::replace` (`:639`), and `create_page` (`:319`) and `create_from_elsewhere` (`:1016`) before `save::write_new`; `save`, `take`, the first keystroke, recovery on open and `close` all write through `save_unless_changed`. The `save` record after the file is in place is left to the next flush: if a power cut loses it, the file holds the log's latest state, which `look` and `DocLog::open` treat as pile's own, and open records the lost `save` again (`log.rs:871`). Tested by `a_power_cut_right_after_the_file_is_replaced_leaves_a_file_the_history_reproduces` (`doc.rs`) and `crash_between_rename_and_save_record_is_clean` (`log.rs`), which run on the simulated disk (§1a) and cut the power where the save stops, keeping only what was flushed. Found by the Verus pilot (`docs/research/formal/verus.md`); before the fix the log was flushed only after the folder flush. With the old order put back, the simulation fails G2 in every script (§1a) and the model's traces no longer replay (`specs/save.qnt`).

A page's rename is flushed like its bytes: `save.rs` puts the folder through `full_sync` (`F_FULLFSYNC`, `fsync` where refused) after every rename into it. A plain `fsync` of an APFS folder returns in 3 µs, too fast to have written anything; `fcntl(2)` says `F_FULLFSYNC` drains the drive and persists what was flushed before it, and xnu passes it to the file system for any vnode, folders included. LevelDB flushes its folder with `F_FULLFSYNC` when it syncs a new manifest, because "fsync() doesn't guarantee durability past power failures" (`env_posix.cc` `SyncDirIfManifest`, `SyncFd`). SQLite's plain folder `fsync` (`os_unix.c`, `full_fsync(dirfd, 0, 0)`) is for a new journal, not a rename into place. Cost: one more ~3.7 ms flush per save, after a pause in typing, not per keystroke. What it changes: the `save` record is written only once the folder flush returns (`replaced.synced?`, `doc.rs:660`), so a durable `save` record now means a durable rename. Before, a power cut could keep the record and lose the rename: the folder then points at the older file, whose hash isn't the recorded save's, and open would take the older text as a change from outside (`log.rs:871`, `Recovery::External`), recorded as an edit undoing the newer text (still in the history, G6). A lost rename now only ever comes with a lost `save` record: open finds the file at the previous save, reads it as unsaved typing (`Recovery::Unsaved`) and writes the newer text again; and a file holding any earlier state of the history is pile's own too, saved forward (§1a). Tested by `a_power_cut_that_loses_the_rename_brings_back_the_newer_text_from_the_history` (`doc.rs`), which cuts the power on the simulated disk just before the folder flush, so the swap is lost.

The log's and the backup's folder flushes are full too, and the names that had none now get one, since a file flushed into a folder whose entry is lost is lost with it (not yet covered: `restore`'s output and `.pile/` when the pile id is first made, `backup.rs`):

| Where | What a lost entry would lose | How often | Flush |
|---|---|---|---|
| A new log segment (`log.rs` `roll_at`: a document's first record, the first of each day) | Every record flushed into it: G1 and G3 broken, the loss reaching back past the flush window. Before, nothing flushed a new segment's folder at all | Once per document per day it's written, plus once after each open (a resumed segment may be one a crashed run never entered) | The segment's folder with the first `DocLog::sync` after (`log.rs:1288`), so it rides the group commit; the record is durable only when both return |
| New folders (`save::create_dirs`: `log/<doc>/<writer>`, an object's fan-out folder, a page's folder, the backup store) | Everything in them | Once per folder ever | The folder each is made in, as it's made. A process killed between making one and flushing its parent leaves an entry the next run finds and doesn't flush again; a power cut after that could lose it |
| Moving pre-v2 segments into the writer folder (`move_unmoved`) | The move, which open does again; both folders are flushed so a segment is never found in neither | Once per document, ever | Both folders |
| `rename_history` (a document's whole history to a new id) | The rename: the history found under the old id, while the page opens under the new one | When a file's id changes | `log/` |
| Backups (`backup.rs` `sync_dir`) | Objects a manifest names, or the manifest: a snapshot that can't be restored | Hourly; one flush per fan-out folder that got a new object (up to 257 on the first backup, about a second) and one for `snapshots/` | Each folder |

Tested by `a_new_days_segment_keeps_what_was_flushed_into_it_through_a_power_cut` (`log.rs`): on the simulated disk a segment whose folder wasn't flushed since it was made is lost whole, flushed bytes and all, and the test fails with the folder flush taken out.

### 1a. The filesystem seam and the simulated disk

Every file operation saving, the log, a document and backups make goes through `pile_core::disk` (`crates/pile-core/src/disk.rs`): the `Fs` trait names them (read, stat, open with create/exclusive/append/truncate, write, `fsync`, `F_FULLFSYNC`, rename, `RENAME_SWAP`, `RENAME_EXCL`, link, unlink, mkdir, read_dir, canonicalize, folder flush), `Real` is the code that ran before, moved unchanged. In pile's build the functions call `Real` directly (static dispatch, inlined); in tests, and with the `sim` feature (pile-specs, Shuttle tests), a path under a simulated disk's root goes to the simulation from any thread, so the writer thread's saves land in it too.

The simulated disk (`disk/sim.rs`) keeps what macOS keeps through a power cut, the rules `specs/save.qnt` states: each change is in the OS's cache, the drive's cache (`fsync`) or on the disk (`F_FULLFSYNC` of its file or folder, which also drains the drive's cache); a name (made, renamed, swapped, removed) is on the disk once its folder is fully flushed, a rename between two folders once both are; a rename or swap is atomic; a power cut keeps any subset of what isn't on the disk, a write whole, lost, or torn to a prefix. Another app can act between any two of pile's steps. Deterministic: the same calls give the same steps and the same disks.

`crates/pile-core/src/simulated.rs` runs the real `Doc`, `Writer` (its thread and events), `DocLog` and `save` over it: the power cut before every step of short scripts (typing, saving, syncing, closing; a day page made by its first keystroke; a new day's segment; the writer thread), and at seeded random steps of 60 longer random scripts; every disk the cut may leave (every one when there are at most 96, else 96 drawn from a seed, plus none and all kept) is recovered and checked: **G1** `acked_text_survives`, **G2** `file_never_ahead_of_log` (the file's text is one the log on that disk reproduces, and recovery records none of pile's typing as a change from outside), **G3** `flushed_records_survive` (the records on the disk at the cut start the history after recovery), **G5's ground** `history_stays_mergeable` (`edits::history` finds no gap), and **G7** `outside_writes_never_silently_lost`: another app's write (in place, or a new file renamed over) before every step of a save is in the file or the history; on a volume that can't swap it's lost only before the rename after the check (`save::swap_in`), the documented window. It found, and now checks:

| Found | What it broke | Fix |
|---|---|---|
| A new day's segment was started without flushing the old one's last records: a power cut could keep the new segment's snap and lose those edits | G5's ground: a gap in this writer's edits, so `edits::history` cuts its history there and other devices' edits stop merging (`this device's text isn't what its history merges to`). The text itself survived in the snap | `DocLog::roll_at` flushes the old segment first (`DocLog::sync`): one more `F_FULLFSYNC` per document per day |
| A segment made just before a power cut, its first record lost, was read as a history whose text is empty | G2: opening then recorded the whole page, typing included, as a change from outside. Where the empty segment had damage after it, opening panicked (`ends[applied - 1]`), every time | `replay` treats a segment with no records as one whose opening snap doesn't verify: it's set aside and the history continues from the segment before, or starts from the file |
| A folder `create_dirs` made whose parent's flush failed was never flushed into its parent again: a later `create_dirs` found it there and returned (found by the Shuttle tests on this disk) | G1, G3: every record flushed into the folder afterwards, the whole history after a clean close, was lost with the folder's name in a power cut; a backup's object folders and objects likewise | `create_dirs` remembers such names (`save::UNENTERED`) and flushes the folder they're in the next time any `create_dirs` reaches them; a backup does the same for its object folders and objects at its next run |
| A save that failed after its swap (the check of what was swapped out failed, then the swap back) left pile's text in the file while `Doc` still knew the file as the save before (found by the Shuttle tests) | The next save took pile's own text for another app's and merged it back: what was deleted since came back | `Doc` remembers the text a failed save was writing, and `look` takes a file holding exactly it as pile's own |
| A save that swapped another app's write out of the file, then couldn't swap it back (the disk refused), kept that write beside the file (`.pile-kept`) and failed; the next save took the file, holding pile's own text, as its own and wrote on (found by the Shuttle tests, seed `0x5EED_0003`) | G7: the other app's text was in neither the file nor the history | `save::replace` fails with a `save::Displaced` saying where that write is kept; `Doc` takes it in as a change from outside (merged with the typing, recorded `ext`) before it writes anything (`Doc::look`) |
| When keeping that write as `.pile-kept` was refused too, it stayed in the save's `.pile-tmp`, and opening the page cleared every such temp (`save::clear_temps`); a save's retry did too | G7: after a crash before the page took it in, the other app's text was deleted on the next open | Opening sorts the temps out instead (`doc::sort_temps`): one holding pile's own text (empty, a state the history holds by hash, or the start of its latest) goes; anything else is renamed to `.pile-kept`, flushed, and the window says where (`Opened::Kept`). A retried save removes only the temps it failed to remove itself; one taken in while open is removed once the history holds it |
| Opening a file that holds an earlier state of pile's own history (a save cut short after its swap, more typing, then a power cut that kept the file) | G2: it was recorded as a change from outside that undid the newer text (kept aside as a conflict) | `DocLog::open` takes any state its records reached or saved (by hash) as pile's own and saves forward from it (`Recovery::Unsaved`). A file another app put back to such a state while pile was closed is saved forward too; its text stays in the history |
| `PileDir::ensure` made `days/`, `agent/` and `.pile/` without flushing their parent; `pile-sync`'s `append` and `make_dirs` flushed folders with a plain `fsync`, outside the seam | G1, G3: a power cut could lose a new pile's folders, or a new segment of another device's history, with what was flushed into them | Both make folders with `save::create_dirs` and flush with `disk::sync_dir` (`F_FULLFSYNC`), through the seam; `make_dirs` is gone |

Each fails before its fix and passes after (`a_new_days_segment_survives_a_power_cut_at_every_step`, `typing_then_saving_a_file_survives_a_power_cut_at_every_step`, `a_segment_whose_opening_snap_was_lost_is_set_aside_and_the_file_starts_the_history`, `a_flush_that_fails_once_is_retried_before_anything_relies_on_it`, which fails each full flush of a day page's first keystroke, save, sync and close once in turn, `a_save_that_fails_after_its_swap_leaves_text_pile_knows_as_its_own`, `another_apps_write_a_failed_save_couldnt_put_back_is_taken_in`, `another_apps_write_left_in_a_temp_file_by_a_crash_is_kept_on_opening`, `a_file_holding_an_earlier_state_of_its_history_is_recovered_forward`; `pile::tests::the_folders_ensure_makes_survive_a_power_cut_right_after`; and in pile-sync, `a_segment_appended_in_new_folders_survives_a_power_cut_right_after`). `save::swap_in` also flushes the folder after a swap it undid for another app's write, so a power cut can't keep the swap and lose the undo (found by the Shuttle tests; not reproduced here, so their test is its regression). `specs/save.qnt` models the save sequence and the new day's segment with the same rules; its traces replay through the real code on the simulated disk, comparing the steps, their order and every item's persistence level at the cut (`crates/pile-specs/tests/save.rs`).

Not modelled: a volume that ignores `F_FULLFSYNC`, symlinks, permissions, and another app holding a file open across several of pile's steps.

### 1b. The editor ↔ writer channel

The page's half of the channel is `pile_core::writer::Outbox` (`crates/pile-core/src/writer/outbox.rs`): which of the editor's changes are the document's (by length, not version number), what a batch sends (its changes, or the whole text after a failure), what the writer's events mean, and the whole text sent before every close. `Pad` keeps only *when* (batching, timers). The writer's thread primitives come from `crates/pile-core/src/sync.rs`: plain re-exports of parking_lot and std in pile's build, Shuttle's under `--cfg shuttle`. `Event::Failed` carries how many updates the writer had received, so the page knows whether a whole text it sent comes after the failure.

Claims, each checked two ways: `specs/writer.qnt` (the protocol: 3 edits, 2 refused writes before or after the change reaches the page, misplaced batches, a close anywhere; TLC visits all 125,455 states; `scripts/check-specs.sh writer`) and `crates/pile-core/tests/writer_shuttle.rs` (the real `Writer` and `Outbox` with their threads under Shuttle's random and PCT schedulers, fixed seeds, 2,000 runs each, on the simulated disk with a window of refused writes; a deadlock fails a run; `scripts/check-shuttle.sh`, about 15 s):

| Claim | Guarantee | Says |
|---|---|---|
| SavedMeansHeld | G1, G2 | When the page shows "Saved" (a save holding every update sent), the file holds the editor's text as of the last send |
| InOrder (Shuttle) | G1 | With no refused writes, every text sent is in the history in the order sent, and the history holds no text the editor never had |
| CatchesUp | G1 | Once typing stops and the page goes on flushing and listening, the history ends at the editor's text |
| ClosedKeepsAll | G1, G2 | After a close the file and the history hold the editor's text; every disk a power cut right after may leave opens to it |

Each bug was put back and caught, then removed:

| Bug | Quint | Shuttle |
|---|---|---|
| E5: a failed batch never resent | CatchesUp | CatchesUp |
| E5: a version gap drops every later edit | CatchesUp | SavedMeansHeld |
| E5: a rejected batch counted as saved (`Updates`) | SavedMeansHeld | **not caught** in 4,000 runs: the page hears the `Failed` before the `Saved` and resends first; only a refused whole text then counted shows it, which Quint reaches and Shuttle's fault windows didn't |
| New: a whole text that itself failed was never sent again until the next keystroke | CatchesUp | CatchesUp |
| New: a failure still on its way back when the page closed was never settled | ClosedKeepsAll | ClosedKeepsAll |
| New: events taken with a batch unsent (`Pad::wait_for_disk`): the batch then went as changes to a text the writer already had | SavedMeansHeld | CatchesUp (in the test's copy of `take_disk_events`; the GPUI code itself isn't run) |

Found by the Shuttle test in the save code below the channel: a failed parent flush of a new log folder was never retried (a power cut after a clean close lost the whole history), a save failing mid-swap later merged pile's own older text back in, an undone swap was never flushed, and (G7, `taking_in_another_apps_write_meanwhile_loses_nothing_and_never_deadlocks`, seed `0x5EED_0003`) a swap the disk refused to undo left another app's write only in a `.pile-kept` file beside the page, which pile then wrote over without recording it. All four are fixed, the first, second and fourth with tests in `simulated.rs` (§1a), the third in `save::swap_in`; opening a file that holds an earlier state of pile's own history now saves forward from it rather than recording it as a change from outside (`a_file_holding_an_earlier_state_of_its_history_is_recovered_forward`).

With that fixed, the same test went further and found, in the channel and its take-in (fixed; the test is the regression, at its fixed seeds, every run passing):

| Found | What it broke | Fix |
|---|---|---|
| A take-in worked out while a failed batch's `Failed` was still on its way: the writer's text lacked that batch, the page's `sent` count didn't show it | The ops didn't fit the editor's text (`log::apply` refused them; `Pad::apply_elsewhere` would have applied them at the wrong places) | `Arrival::held`: how many updates the writer held; `Pad::land_take_in` lands only when that's every update sent, else calls it off and asks again once the whole text has gone |
| `Doc::take` recording a change from outside that the editor had already applied failed (a refused write) and left the page and what the file was known to hold as before | The next save took the same change in again from a base without it: the other app's line written twice | `take` moves the page and the file it knows on first and catches the record up later (`pending`), as `apply` does |

The test itself was corrected where it misjudged: a `Saved` for a save with nothing to write reports a file another app may have written since (accepted when it's exactly that app's pending write), and another app's write counts as taken in only through a take-in asked for after it, and, when that take-in brings nothing, asked while the disk wasn't refusing (`Doc::incoming` takes a file it can't read as nothing new).

The flow test `typing_and_a_change_made_outside_meanwhile_both_reach_the_file` failed on a busy machine, the "changed outside pile" notice missing: the notice was shown, then expired (`Lasts::Briefly`, 4 s) while the test's `land` advanced the page's clock 100 ms for every 2 ms it waited on the writer's thread, so a writer slowed by the disk (the take-in's save does several `F_FULLFSYNC`s) aged it past its life. `land` (`flows.rs`, `devices.rs`) now moves the clock no faster than real time; under twelve concurrent runs it failed 6 of 12 before and 0 of 12 after.

Not covered: `Pad`'s GPUI glue itself (the test copies `changed`, `flush`, `take_disk_events`, `ask_take_in`, `land_take_in` and `close_doc`). A failure during the close itself is heard since 2026-12-01: `Writer::close` and `Writer::recorded` say whether the history holds everything sent, and when it doesn't, the page keeps the text in `.pile/unsaved/` (`Pad::keep_aside`); the close button, ⌘W and ⌘Q hold the window open once with a notice saying where (`crates/pile/tests/flows.rs`). A quit pile can't hold back (the Dock, logging out) keeps the copy and only logs where; on a full disk that copy fails too. A panic on the writer's thread is caught and every later write answers `Failed` (`writer.rs`). Keystroke frame times before and after: to be measured on a quiet machine (`/tmp/pile-bench-base`, `/tmp/pile-bench-after`).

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

1. **Seams** (after the editor work that touches `pile-core`): a filesystem trait in pile-core (**done**, §1a: `disk`,
   with a simulated disk); an injectable clock (`pile_core::time::now()` is global); a step mode for the writer
   thread; a simulated `Store` and simulated devices.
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
