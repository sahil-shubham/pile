# pile v0: the edit log, a write-ahead history you can rewind to any moment

Status: **Plan (2026-10-08), for discussion.** Child of `PLAN-v0-core-flows.md` (§2.3, §5). The format is
specified first; it's the part that has to be right from the first keystroke, because history can't be
backfilled.

## What it's for

1. **Any point.** Rebuild any document exactly as it was at any instant since pile first saw it, to within
   ~100 ms of typing.
2. **Never lose writing.** The log is written **before** the file (write-ahead). If pile is killed between
   keystrokes and the next file save, the next launch replays what's missing.
3. **Readable.** Plain text a person can inspect with `jq`, self-checking, append-only.
4. **Invisible.** No effect on typing latency, small on disk, and nothing ever written next to your files.

Not goals: merging edits from several machines (no CRDT), recording cursor movement, or an undo tree (undo and
redo are just more edits in the log).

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
  docs.jsonl                         registry: doc id ↔ path, (dev, inode); append-only, latest line wins
  log/<doc-id>/2026-10-08.log        one segment per document per local day (today's, being appended)
  log/<doc-id>/2026-10-07.log.zst    closed segments, zstd-compressed at day rollover
  objects/9f/9f2c41…                 snapshots, content-addressed by BLAKE3 (deduplicated)
```

- **Every segment starts with a `snap`.** Any segment replays on its own, and deleting old segments never
  breaks newer ones.
- **Doc identity**:
  - pile's own pages use the `id` in their frontmatter.
  - Any other file gets an id on first open, recorded in `docs.jsonl` with its canonical path and inode, so
    renames inside the watched tree are followed (`move` record).
  - If pile loses track (the file was moved elsewhere while pile was closed), it starts a new id. The old history
    stays under the old id and stays findable by path.
- Files outside `~/Pile` keep their history in `~/Pile/.pile/` too. pile never writes anything next to a file
  that isn't its own.

## Line format

```
<crc32c, 8 hex> <space> <one JSON object>\n
```

The checksum covers the JSON bytes. A missing trailing newline or a checksum mismatch marks a torn or damaged
line. To read a segment: `cut -c10- 2026-10-08.log | jq` (closed ones: `zstd -dc … | cut -c10- | jq`).

## Records

Every record has `k` (kind) and `s` (sequence number, per document). Every record except `move` also has `t`:
wall-clock time, RFC 3339 with milliseconds and UTC offset. **`s` is the truth for ordering**; `t` is for
humans and "at 14:00" queries, since clocks can jump.

| `k` | Meaning | Fields |
|---|---|---|
| `snap` | State `s` in full | `obj` (BLAKE3 of content, stored in `objects/`), `len`, `why`: `first` · `segment` · `every` · `ext` |
| `edit` | State `s−1` → `s` | `t0` (first keystroke of the batch), `src`, `ops`, `h` (BLAKE3 of the resulting state, 64-bit prefix) |
| `save` | The file on disk now equals state `s` | `h`, `path`, `ino`, `mtime`, `by`: `pile` or `ext` |
| `open` / `close` | A window started/stopped showing the document at state `s` | `h` |
| `move` | Path changed at state `s` | `from`, `to` |

**`ops`** is a list of `[from, to, "text"]`: replace UTF-8 byte range `from..to` with `text`. Ops apply in order,
each against the result of the one before. Typing is `[n, n, "a"]`, deletion is `[n, m, ""]`, and replacement is
both at once.

**`src`** says where the change came from:
- `key`: typing.
- `paste`.
- `undo` / `redo`.
- `aid`: list continuation, wrapping with ⌘B, etc.
- `meta`: pile updating `updated` in frontmatter.
- `ext`: a change made outside pile, folded in as a diff.
- Later, `agent`: an accepted agent change.

A morning, as written:

```
5c1e09a2 {"k":"snap","s":0,"t":"2026-10-08T09:14:03.120+05:30","obj":"b3:af1349b9…","len":0,"why":"first"}
0b7d4e11 {"k":"edit","s":1,"t":"2026-10-08T09:14:03.410+05:30","t0":"2026-10-08T09:14:03.315+05:30","src":"meta","ops":[[0,0,"---\nid: 01J9ZK…\ncreated: …\nupdated: …\n---\n\n"]],"h":"3b9a0c7e51d2f6a4"}
e2a9f330 {"k":"edit","s":2,"t":"2026-10-08T09:14:03.512+05:30","t0":"2026-10-08T09:14:03.420+05:30","src":"key","ops":[[96,96,"Morni"]],"h":"77c0e1d2a9b34f10"}
91d0c6b8 {"k":"edit","s":3,"t":"2026-10-08T09:14:03.611+05:30","t0":"2026-10-08T09:14:03.530+05:30","src":"key","ops":[[101,101,"ng. "]],"h":"c41f8a02be7d9e35"}
4f7a2c90 {"k":"save","s":3,"t":"2026-10-08T09:14:03.920+05:30","h":"c41f8a02be7d9e35","path":"days/2026-10-08.md","ino":48211903,"mtime":"2026-10-08T09:14:03.917+05:30","by":"pile"}
```

## Batching and durability

- The editor hands every transaction to a per-document writer on a background thread; typing never waits on disk.
- **Batch**: transactions within one 100 ms tick become one `edit` record. A new record starts when `src` changes.
  100 ms is below what anyone would notice when rewinding, and it cuts records ~5× compared with logging every
  keystroke.
- **Durability**:
  - **Each tick**: `write()` the batch. Data handed to the OS survives the app crashing or being `kill -9`ed.
    *Loss on app crash: ≤ 100 ms of typing.*
  - **Every 2 s while typing, and on save, blur, window close and quit**: `F_FULLFSYNC`. On macOS a plain `fsync`
    doesn't force the drive cache; this does. *Loss on power cut: ≤ 2 s.*
- **Write-ahead ordering for every file save**:
  1. The edit records reach the log.
  2. The file is written atomically (temp, `F_FULLFSYNC`, rename, fsync dir).
  3. The `save` record is appended.

  A crash between any two steps is covered by the recovery rules below.
- File saves stay on the 300 ms debounce (core-flows §5), so other tools see current text. The log is what makes
  the loss window 100 ms instead of 300.

## Recovery: opening a document

1. Read the file and hash it: **F**.
2. Read the newest segment for the document's id and check every line. A torn **last** line (no newline or bad
   checksum) is cut off. That's an interrupted append and expected. Damage **mid-file** stops reading there. The
   segment is renamed `*.damaged`, never deleted, and pile starts a fresh segment with a `snap` of the file.
3. Replay to the last valid state **L**, and note the last `save` state **S**.

| Situation | Meaning | pile does |
|---|---|---|
| F = L | Clean | Opens normally, records `open` |
| F = S, L ahead of S | pile stopped before saving the latest typing | Opens **L**, saves it, says once: "Recovered 14 words written at 14:32" |
| F ≠ S, L = S | Changed outside pile while closed (git pull, another editor) | Records `ext` (diff S→F) + `save by:"ext"`, opens F |
| F ≠ S, L ahead of S | Changed outside **and** unsaved typing | Opens F. Your unsaved typing is kept as the state at `s` = L. Banner: "Text from 14:32 wasn't saved before this file changed elsewhere · Compare" |
| No history for this file | First time pile sees it | `snap why:"first"` |

While a document is open, an external change goes through the same `ext` path (core-flows §5's banner decides
whether your buffer or theirs wins, and both sides are in the log either way).

## Any point: reading the log

- **State at time T or sequence N**:
  1. Pick the segment covering it.
  2. Start from the last `snap` at or before the target.
  3. Replay `edit`s up to the target, verifying each `h`.
- Checkpoints keep replay short. There's a `snap` at each segment start, after every `ext`, and every 2,000 edit
  records or 256 KB of ops. That bounds replay to a few milliseconds per document.
- **"What changed between 09:00 and 12:00"** is a diff of two states. **"What did I write today"** is the edits
  across all of today's segments, merged by `t`.
- **v0 reader, CLI only**: `pile history <path> [--at 2026-10-08T14:00 | --seq N] [--timeline] [--diff A..B]`.
  It prints the text as it was, a timeline (time, source, +bytes / −bytes), or a diff. The test suite uses it,
  and it proves the format before any UI does. A rewind scrubber in the window is a later step.

## Size

- Heavy writing produces about 3 records a second at ~100 bytes each plus the text: roughly 1 MB of log for a
  3-hour session.
- Closed segments are zstd-compressed at day rollover. JSON lines compress about 10×, so that's around 100 KB
  per heavy day.
- Snapshots are deduplicated by hash.
- v0 keeps everything. A size readout comes in `pile history --stats`. Pruning waits until there's data saying
  it's needed.

## Privacy

- The log keeps text you deleted. That's the point of "any point", and it has to be stated in plain words.
- `pile history purge <path> [--before <time>]` is the only operation that rewrites the log. It drops segments and
  unreferenced snapshots.
- The log never leaves the machine, and nothing reads it in v0. When the agent arrives (roadmap step 2), it reads
  the log only through an explicit tool you can see.

## Alternatives considered

| Option | Why not (for v0) |
|---|---|
| Snapshots only (a copy per save, like git) | "Any point" only at save points; full copies are bigger than ops |
| SQLite table | Queryable, but binary and not grep-able, and one more component in the "files are the database" design. The record format can be loaded into SQLite later if queries need it |
| Binary records (LevelDB-style length + CRC) | ~40 % smaller uncompressed, but unreadable without a tool; compressing closed segments recovers most of the difference |
| A CRDT log (diamond-types, Automerge) | Solves multi-writer merging we don't have; its format would become our format |
| One record per keystroke | 3–10× the size for precision nobody can perceive |

## Tests (permanent; these are the format's guarantees)

1. **Hash chain**: random edit sequences (property test). Replaying `snap` + `edit`s reproduces every recorded `h`.
2. **Torn tail**: truncating a segment at every byte offset of its last line recovers to the previous record.
   Mid-file damage is isolated and never deleted.
3. **Crash matrix**: kill between log write and file write, between rename and the `save` record, and mid-rename.
   Recovery yields the right buffer and file every time.
4. **External changes**: while closed, while open and clean, while open with unsaved typing. Matches the recovery
   table.
5. **Any point equals saved files**: for every `save` record, the state at its `s` equals the bytes that were
   written.
6. **Segment independence**: delete all but the newest segment; it still replays.
7. **Latency**: logging adds no measurable time to keystroke → frame (core-flows acceptance 2).

## Open questions

1. **Tick length**: 100 ms (proposed) or one record per keystroke? It's the size vs fidelity knob, and fixed once
   data exists.
2. **Wall time**: record local time with offset (proposed), or UTC plus the zone name, which survives DST
   ambiguity better for "at 01:30" queries?
3. **Files outside `~/Pile`**: history for every file pile opens (proposed), or only pile's own pages?
