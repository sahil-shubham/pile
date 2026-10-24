# pile v0: the edit log, a write-ahead history you can rewind to any moment

Status: **Built for day pages (2026-10-09)**, in `crates/pile-core/src/log.rs`, with `pile history`. Child of
`PLAN-v0-core-flows.md` (§2.3, §5). The format was specified first because history can't be backfilled. Items
marked *(Planned)* aren't in the code yet.

## What it's for

1. **Any point.** Rebuild any document exactly as it was at any instant since pile first saw it, to within
   ~100 ms of typing.
2. **Never lose writing.** The log is written **before** the file (write-ahead). If pile is killed between
   keystrokes and the next file save, the next launch replays what's missing.
3. **Readable.** Plain text a person can inspect with `jq`, self-checking, append-only.
4. **Invisible.** No effect on typing latency, small on disk, and nothing ever written next to your files.

Not goals in v0: merging edits from several machines, recording cursor movement, or an undo tree (undo and redo are
just more edits in the log). **Merging is now planned** (2026-10-18, `PLAN-sync.md`): log v2 adds a writer and
parents to every edit and one folder per writer; this document stays accurate for v0's single-writer log.

## The model

Each document is a numbered chain of states S₀ → S₁ → … → Sₙ. An `edit` record turns state *s−1* into state *s*
and carries a hash of the result, so every step is verified on replay. The file on disk is just the latest saved
state (a `save` record says which). A `snap` record stores a full copy of some state, so replay can start close
to any target instead of from the beginning.

This is event sourcing with checkpoints, the same shape as a database WAL. It differs from SQLite's WAL in being
kept forever rather than folded back in, and in being text.

## Layout

```
~/Pile/.pile/
  log/<doc-id>/<writer>/2026-10-08.log   one segment per document per writer per local day (log v2, 2026-10-18;
                                         before, directly in log/<doc-id>/, moved under the device's writer on
                                         first open: PLAN-sync.md "Log v2")
  objects/9f/2c41…                       snapshots, content-addressed by BLAKE3 (deduplicated)
  docs.json                              where pile last saw each file it keys by path (see Doc identity)
  log/<doc-id>/<writer>/2026-10-07.log.zst  (planned) closed segments, zstd-compressed at day rollover
```

- **Every segment starts with a `snap`.** Any segment replays on its own, and deleting old segments never
  breaks newer ones.
- **The day only moves forward.** A new segment starts when the local date passes the open segment's. When it
  goes back (flying west across midnight, a clock set back), the open segment goes on, so the newest segment by
  name always holds the latest state.
- **Doc identity**:
  - pile's own pages use the `id` in their frontmatter.
  - Any other file gets an id derived from its path (`doc_id` in `crates/pile-core/src/doc.rs`).
  - **Moves** *(Built)*: when a file without history is opened, pile checks whether it's a file it knew under
    another path. `docs.json` maps each path-keyed doc id to the path pile last saw it at and the state hash of
    what it held there (`{"path-1f0c…":{"path":"/Users/…/plan.md","h":"3b9a0c7e51d2f6a4"}}`). It's rewritten
    atomically after each open and save of such a file. If exactly one document was last saved holding the same
    bytes, and nothing is at its recorded path any more (or the same file is, renamed only in case), its history
    folder is renamed to the new path's id and a `move` record is appended. The log is checked too (latest
    `save` hash and latest path), so a stale index can't adopt the wrong history. Code: `crates/pile-core/src/index.rs`.
  - A move is not followed, and the file starts a new history, when: the file is empty; it changed as well as
    moved while pile was closed; two documents match; the old path still has a file (a copy); or the index is
    missing or damaged. The old history stays on disk under its old id. A missing or damaged index is never an
    error; the next write replaces it.
  - A file renamed while it's open in pile isn't followed yet (that's watching while open, core-flows §5).
  - **Copies of pile pages** *(Built)*: a copy (Finder's Duplicate) carries the page's own `id`, and two files
    writing one history would take each other's text. A page with its own id is a copy when this device last saw
    that id at another path that is still there, is a different file (device and inode differ, so a symlink, hard
    link or case-only rename is the same file) and still carries the id. The copy is then known by its path and
    starts its own history; the original keeps the id. If the other path is gone, the file is the page moved and
    keeps its history. Code: `resolve_id` in `crates/pile-core/src/doc.rs`.
- Files outside `~/Pile` keep their history in `~/Pile/.pile/` too. pile never writes anything next to a file
  that isn't its own.

## Line format

```
<crc32c, 8 hex> <space> <one JSON object>\n
```

The checksum covers the JSON bytes. A missing trailing newline or a checksum mismatch marks a torn or damaged
line. To read a segment: `cut -c10- 2026-10-08.log | jq` (closed ones: `zstd -dc … | cut -c10- | jq`).

## Records

Every record has `k` (kind), `s` (sequence number, per document) and `t`: wall-clock time, RFC 3339 with
milliseconds and UTC offset. **`s` is the truth for ordering**; `t` is for humans and "at 14:00" queries, since
clocks can jump.

| `k` | Meaning | Fields |
|---|---|---|
| `snap` | State `s` in full | `obj` (BLAKE3 of content, stored in `objects/`), `len`, `why`: `first` · `segment` · `every` · `ext` · `damaged` · `base` (log v2: where the writer's mergeable history starts), `v` (on a `base`: the other writers' version it starts from), `sv` (on a segment's opening snap, since 2026-10-25: the last `save` before it as `[s, h]`, or `null` if none; older readers ignore it) |
| `edit` | State `s−1` → `s` | `t0` (first change of the batch), `src`, `ops`, `h` (BLAKE3 of the resulting state, 64-bit prefix) |
| `merge` | Log v2: other writers' edits taken in; state `s` (unchanged) → the text at version `v` | `v` (sorted `[writer, s]` heads), `ops`, `h` (`PLAN-sync.md`) |
| `save` | The file on disk now equals state `s` | `h`, `path`, `ino`, `mtime`, `by`: `pile` or `ext` |
| `open` / `close` | A window started/stopped showing the document at state `s` | `h` |
| `move` | The file was found at a new path, holding state `s`. Its history moved with it | `from`, `to` |

**`ops`** is a list of `[from, to, "text"]`: replace UTF-8 byte range `from..to` with `text`. Ops apply in order,
each against the result of the one before. Typing is `[n, n, "a"]`, deletion is `[n, m, ""]`, and replacement is
both at once. Since log v2 (2026-10-18) each `edit` holds one op, an insert or a delete that carries what it removed
(`[n, m, "", "removed"]`); a replacement is two records.

**`src`** says where the change came from:
- `key`: typing.
- `paste`.
- `undo` / `redo`.
- `aid`: a writing aid (list continuation, Tab nesting).
- `meta`: pile writing a new page's frontmatter (`id`, `created`). Saving never rewrites frontmatter.
- `ext`: a change made outside pile, folded in as a diff.
- Later, `agent`: an accepted agent change.

A morning, as written:

```
5c1e09a2 {"k":"snap","s":0,"t":"2026-10-08T09:14:03.120+05:30","obj":"b3:af1349b9…","len":0,"why":"first"}
0b7d4e11 {"k":"edit","s":1,"t":"2026-10-08T09:14:03.410+05:30","t0":"2026-10-08T09:14:03.315+05:30","src":"meta","ops":[[0,0,"---\nid: 01J9ZK…\ncreated: …\n---\n\n"]],"h":"3b9a0c7e51d2f6a4"}
e2a9f330 {"k":"edit","s":2,"t":"2026-10-08T09:14:03.512+05:30","t0":"2026-10-08T09:14:03.420+05:30","src":"key","ops":[[75,75,"Morni"]],"h":"77c0e1d2a9b34f10"}
91d0c6b8 {"k":"edit","s":3,"t":"2026-10-08T09:14:03.611+05:30","t0":"2026-10-08T09:14:03.530+05:30","src":"key","ops":[[80,80,"ng. "]],"h":"c41f8a02be7d9e35"}
4f7a2c90 {"k":"save","s":3,"t":"2026-10-08T09:14:03.920+05:30","h":"c41f8a02be7d9e35","path":"days/2026-10-08.md","ino":48211903,"mtime":"2026-10-08T09:14:03.917+05:30","by":"pile"}
```

## Batching and durability

- **One writer thread per open page** (`crates/pile-core/src/writer.rs`) owns the log and the file. The UI sends
  it commands (update, save, sync, close) and it carries them out in order; typing never waits on disk.
- **Batch**: the UI collects editor changes for up to 100 ms and sends the page's text as one update; the writer
  diffs it against the last state and appends one `edit` record. A new batch starts when `src` changes, so a batch
  never mixes sources. 100 ms is below what anyone would notice when rewinding, and it cuts records compared with
  logging every keystroke.
- **Durability**:
  - **Each batch**: `write()` the record. Data handed to the OS survives the app crashing or being `kill -9`ed.
    *Loss on app crash: ≤ 100 ms of typing.*
  - **`F_FULLFSYNC`** of the log: after every save, every 2 s while typing (the UI sends a sync command), on open
    and on close. On macOS a plain `fsync` doesn't force the drive cache; this does. *Loss on power cut: ≤ 2 s.*
- **Write-ahead ordering for every file save** (all on the writer thread):
  1. The edit records reach the log.
  2. The file is written atomically (temp, `F_FULLFSYNC`, rename, fsync dir).
  3. The `save` record is appended and the log synced.

  A crash between any two steps is covered by the recovery rules below.
- File saves happen 300 ms after typing pauses, and on blur, day change, close and quit (core-flows §5), so other
  tools see current text. The log is what makes the loss window 100 ms instead of 300.

## Recovery: opening a document

1. Read the file and hash it: **F**.
2. Read the newest segment for the document's id and check every line. A torn **last** line (no newline or bad
   checksum) is cut off. That's an interrupted append and expected. Damage **mid-file**, or a record that doesn't
   verify, stops reading there. The segment is renamed `*.damaged`, never deleted, and a segment of the same name
   starts again with the verified lines before the damage, byte for byte (written whole and synced, never over a
   file), then `snap why:"damaged"`. History stays continuous, so merging goes on, and what sync already sent of
   the segment stays the same.
3. Replay to the last valid state **L**, and note the last `save` state **S**. A segment that records no `save`
   (the day's first record was opening the page, or typing after midnight) has S in its opening snap's `sv`.
   One written before `sv` existed takes S from the latest `save` at or before L in the segments before it,
   newest first, stopping at an opening snap with `sv`. Without those segments S is unknown, and L ahead of F
   reads as the last row below: nothing is lost, the typing is kept aside.

| Situation | Meaning | pile does |
|---|---|---|
| F = L | Clean | Opens normally, records `open` |
| F = S, L ahead of S | pile stopped before saving the latest typing | Opens **L**, saves it, says once: "Recovered 14 words written at 14:32" |
| F ≠ S, L = S | Changed outside pile while closed (git pull, another editor) | Records `ext` (diff S→F) + `save by:"ext"`, opens F |
| F ≠ S, L ahead of S | Changed outside **and** unsaved typing | Opens F. Your unsaved typing is kept as the state at `s` = L. Banner: "Text from 14:32 wasn't saved before this file changed elsewhere · Compare" |
| No history for this file | First time pile sees it | `snap why:"first"` |
| No history for this path, and it's a file pile last saw at a path that's now empty | Moved while pile was closed | Renames that history to this path's id, records `move`, then as above (usually Clean) |

While a document is open, an external change will go through the same `ext` path *(Planned:* watching while open,
core-flows §5). With sync (`PLAN-sync.md`), the last row above and changes while open become a merge: the outside
change is recorded as an outside writer's edits and merged with the unsaved typing, nothing chosen between.

## Any point: reading the log

- **State at time T or sequence N**:
  1. Pick the segment covering it.
  2. Start from the last `snap` at or before the target.
  3. Replay `edit`s up to the target. Edits are applied in place and hashes checked where a run of edits ends
     (before any other record, at the target, at the end of the segment); if such a check fails, the segment is
     replayed again checking every edit, to stop exactly before the bad one.
- Checkpoints keep replay short. There's a `snap` at each segment start, after every `ext`, and every 2,000 edit
  records or 256 KB of ops. Reopening a page with 5,000 logged edits takes 4 ms (`SPIKES.md`).
- **"What changed between 09:00 and 12:00"** is a diff of two states. **"What did I write today"** is the edits
  across all of today's segments, merged by `t`.
- **v0 reader, CLI only** *(Built)*: `pile history <path> [--timeline | --seq N | --at TIME]`. It prints a timeline
  (the default) or the text as it was. `--diff A..B` is *planned*. The test suite uses the same reads, and it
  proves the format before any UI does. A rewind scrubber in the window is a later step.

## Size

- Heavy writing produces about 3 records a second at ~100 bytes each plus the text: roughly 1 MB of log for a
  3-hour session.
- *(Planned)* Closed segments are zstd-compressed at day rollover. JSON lines compress about 10×, so that's around
  100 KB per heavy day.
- Snapshots are deduplicated by hash.
- v0 keeps everything. A size readout comes in `pile history --stats` *(planned)*. Pruning waits until there's
  data saying it's needed.

## Privacy

- The log keeps text you deleted. That's the point of "any point", and it has to be stated in plain words.
- *(Planned)* `pile history purge <path> [--before <time>]` is the only operation that rewrites the log. It drops
  segments and unreferenced snapshots.
- The log never leaves the machine, and nothing reads it in v0. When the agent arrives (roadmap step 2), it reads
  the log only through an explicit tool you can see.

## Alternatives considered

| Option | Why not (for v0) |
|---|---|
| Snapshots only (a copy per save, like git) | "Any point" only at save points; full copies are bigger than ops |
| SQLite table | Queryable, but binary and not grep-able, and one more component in the "files are the database" design. The record format can be loaded into SQLite later if queries need it |
| Binary records (LevelDB-style length + CRC) | ~40 % smaller uncompressed, but unreadable without a tool; compressing closed segments recovers most of the difference |
| A CRDT log (diamond-types, Automerge) | Solved multi-writer merging we didn't have, and its format would have become ours. Revisited 2026-10-18: offline writing on several devices needs merging, and Eg-walker merges over a log like this one without a CRDT format at rest (`PLAN-sync.md`) |
| One record per keystroke | 3–10× the size for precision nobody can perceive |

## Tests (permanent; these are the format's guarantees)

In `crates/pile-core/src/log.rs` unless noted:

| Guarantee | Test |
|---|---|
| **Hash chain**: replaying `snap` + `edit`s reproduces every recorded `h` | `hash_chain_replays_every_recorded_state`, `diff_then_apply_reproduces_the_target` (2,000 random edits) |
| **Bad hash stops replay** exactly before the bad edit | `an_edit_that_does_not_reproduce_its_hash_stops_replay_just_before_it` |
| **Torn tail**: truncating at every byte offset of the last line recovers to the previous record | `torn_tail_at_every_offset_recovers_the_previous_record` |
| **Mid-file damage** is set aside, never deleted, and the fresh segment replays | `mid_file_damage_is_set_aside_and_never_deleted` |
| **Crash matrix**: between log and file write; between rename and `save` record | `crash_between_log_and_file_write_recovers_the_typing`, `crash_between_rename_and_save_record_is_clean`, `day_page_that_was_never_written_is_clean_or_unsaved`. *Planned:* mid-rename |
| **External changes** while closed, and with unsaved typing | `external_change_while_closed_is_folded_in`, `external_change_with_unsaved_typing_keeps_both`. *Planned:* while open |
| **Any point equals saved files** | `every_save_record_matches_the_bytes_written`, `state_at_time_picks_the_last_edit_before_it` |
| **Segment independence** and daily roll; **across midnight** each segment carries S (older logs take it from the days before), and a day that goes back keeps its segment | `segments_roll_daily_and_replay_independently`, `typing_after_midnight_that_never_reached_the_file_is_recovered`, `each_segment_says_what_the_file_was_last_saved_as`, `a_segment_from_before_snaps_said_what_was_saved_takes_it_from_the_ones_before`, `a_day_that_goes_back_keeps_writing_the_segment_it_is_in`; `doc.rs`: `typing_after_midnight_logged_but_not_saved_is_recovered_on_reopen` |
| **Snaps bound replay** | `periodic_snaps_bound_replay` |
| **Writer order and failures** | `writer.rs`: `commands_run_in_order_and_saves_report_how_many_updates_they_hold`, `closing_saves_what_was_only_in_the_log`, `a_failed_save_is_reported_and_the_next_one_retries` |
| **Moves**: history follows a file moved while pile was closed; copies, ambiguous matches and a missing or damaged index start fresh, losing nothing | `doc.rs`: `history_follows_a_file_moved_while_pile_was_closed`, `a_case_only_rename_keeps_history`, `a_copy_or_an_ambiguous_move_starts_fresh`, `without_a_usable_index_a_moved_file_opens_fresh`; `index.rs`: `a_damaged_index_reads_as_empty_and_is_replaced_on_write` |
| **Frontmatter is never rewritten** by a save | `doc.rs`: `saving_never_rewrites_frontmatter`, `first_keystroke_creates_the_page_with_frontmatter` |
| **Whole flows** agree on screen, file and log | `crates/pile/tests/flows.rs` (a morning of writing, quit and return, crash mid-sentence, edits made elsewhere, paste, clearing the page, lists, Tab) |
| **Latency**: logging adds no measurable time to keystroke → frame | Measured, not a test: edit-log record p99 61 µs on the writer thread (`SPIKES.md`) |

## Open questions

1. **Tick length**: 100 ms (proposed) or one record per keystroke? It's the size vs fidelity knob, and fixed once
   data exists.
2. **Wall time**: record local time with offset (proposed), or UTC plus the zone name, which survives DST
   ambiguity better for "at 01:30" queries?
3. **Files outside `~/Pile`**: history for every file pile opens (proposed), or only pile's own pages?
