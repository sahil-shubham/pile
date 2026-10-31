# pile sync: write on every device, offline, and agree when they meet

Status: **Decided 2026-10-18; Sync 0–3 and 5 built the same day** (`crates/pile-merge`: the reference, the harness and
the engine; log v2 and taking in other writers' edits in `pile-core` and the page; `crates/pile-sync`: carrying them
through an encrypted bucket; results under *Order*). Sync 5 went before Sync 4, to test with real devices on R2 sooner;
Sync 4 (edits from outside pile) was built 2026-10-27, but its file watcher; Sync 7 (pictures and every other file)
2026-10-31. Left: review marks (open question 1), Sync 6 (the iPhone on R2, once connected). Child
of `PLAN-roadmap.md` (buckets 1 and 8). It changes
the edit log (`PLAN-v0-edit-log.md`: per-writer logs, parents on every edit, deletes carrying their text) and replaces
the planned "external changes while open"
banner (`PLAN-v0-core-flows.md` §5). The decisions came out of the conversation of 2026-10-16 → 10-18; the evidence is
at the end.

## What it's for

1. **Write anywhere, offline.** Every device always writes to its own copy. Nothing waits for the network, a lock or
   another device.
2. **Agree when they meet.** Devices that have seen the same edits show the same text, byte for byte, whatever order
   the edits arrived in.
3. **Never lose a word.** Every writer's edits are kept. A merge never drops text, and any merge can be computed again
   from the edits (so a bug in the merge is fixable after the fact).
4. **Plain files stay plain.** The `.md` file holds the merged text; history and merging live in `.pile/`.

Not goals now: typing live together, thread-specific behaviour (see *Not now*), and people without pile editing
(designed for, built later).

## Why this shape (first principles)

**Does checking the file before every write make merging unnecessary?** Only on one disk. A check stops pile
overwriting what another app wrote to the same file, and that bug gets fixed (*Edits from outside pile*). Offline,
there's no shared file to check: the phone writes its copy, the Mac writes its copy, each check passes, and the two
versions only meet on reconnect. The only way to prevent that up front is making writes wait for the other device (a
lock, or being online), which is exactly what offline writing rules out. So divergence is normal, merging is the
core, and the check's job becomes capturing outside edits into the history.

| Lesson | From | For pile |
|---|---|---|
| Other programs write your files; locks bind only programs that ask | POSIX advisory locks; vim's "changed since reading it" | Detect and capture; never assume one writer |
| Metadata (inode, size, mtime) is a cheap first check; only a hash proves content | git's racy-git rule | Stat first, hash when it differs or timing is close |
| Check-then-rename has a window | atomic-save practice | `renamex_np(RENAME_SWAP)` hands back what was there; hash it |
| One writer per log, many logs; logs that only grow never conflict in storage | WALs, Kafka partitions | Each writer appends only to its own files; syncing is copying files nobody else writes |
| Identity must not travel with copied data | cloned `/etc/machine-id` | The writer id lives outside the pile |
| Clocks disagree; order by causality | Lamport clocks, version vectors | Every edit names the version it was typed on; wall time is display and tie-break data, never the order |
| State as a function of the set of edits converges without coordination | CRDTs, strong eventual consistency | The text is computed from the edits; merging whole versions three ways can depend on arrival order with three or more writers |
| Integrity end to end, not in the transport | the end-to-end argument | Hash on write, verify on read, whatever carries the bytes |
| Mechanism apart from policy | Unix | The engine merges; what pile shows and asks is policy above it |
| Never last-writer-wins for what a person typed | every sync product that lost a paragraph | Both sides kept; review marks, not lost text |

## Decisions (2026-10-18)

| Decision | Choice | Why |
|---|---|---|
| Model | Offline-first: write locally always, merge when edits arrive. No locks, no online check | Offline writing is the requirement; divergence follows from it |
| Engine | **Our own Eg-walker** over pile's log, in a new crate `pile-merge`. No bake-off of Loro, Automerge or Yrs | Eg-walker merges positional edits on a version graph and keeps no CRDT state at rest, so pile's log stays the record of truth. Building it is part of the point |
| Oracle | **diamond-types 1.0.0** (same algorithm family, by Eg-walker's author) plus a slow reference we write | *Dependability* below |
| Unit | UTF-8 bytes, as the log's ops already are | No conversion; inserts never split a character (*The engine*) |
| Tie-break for inserts at exactly the same spot | **Earlier edit first** (the edit's recorded `t`), then writer id | Two passages appended to the same day page read in the order they were written. `t` is stored in the edit, so every device sees the same value even if clocks differ |
| Writers | An opaque id per writer; **for now one per device** | A thread or a guest can get its own writer later with no format change |
| Same words changed on both sides | Both kept, the spot marked for review (one action keeps one side). Never a "conflicted copy" file | Nothing lost, nothing blocks writing |
| An edit vs a delete of the note | The edit wins; the note comes back, the delete stays in history | Losing writing is worse than a note returning |
| The same day page created on two devices | Joined into one page under the earlier id, both histories kept | It's "today" on both; details are an open question (frontmatter) |
| Edits by other apps | Captured as an outside writer's edits and merged like any other | One mechanism for every source |
| Threads | **Unchanged for now.** Answers stream locally as today; the log records them (`src: agent`) and they sync as the device's edits | Thread design isn't settled; it mustn't slow the engine, cross-device sync or R2 |
| WebAssembly | `pile-merge` builds for wasm32 (size measured, with a tripwire) | A web editor for people without pile runs the same engine later |
| Releases | Built, tested and benchmarked locally; no CI runners | `PLAN-roadmap.md` |

## The model

- **Writer**: a random id per install (a ULID), kept outside the pile in `Library/Application Support/pile/writer`
  (`pile_core::device`; under the app's container on iOS, excluded from backups so a restored phone gets a new one).
  `PileDir` carries it, so everything that writes knows who writes. The pile will keep a name per writer for display
  ("MacBook", "iPhone") in `.pile/writers.json`. On first sync a device checks its id isn't already writing elsewhere
  (a cloned disk).
- **Edit**: id `(writer, seq)`, its parents (the edits it was typed after; empty at a document's start), one op (an
  insert, or a delete carrying what it removed) against the text at that version, `t0`, `src`.
- **Version**: the set of latest edits (heads). The document at a version is a deterministic function of the edits in
  it.
- **Merge**: given the local text at version A and edits from B, the engine returns ops that turn A's text into
  (A ∪ B)'s text. Every device that has A ∪ B gets the same bytes.

### Log v2 (built 2026-10-18, Sync 2; changes to `PLAN-v0-edit-log.md`)

- **Layout**: `.pile/log/<doc-id>/<writer>/<date>.log`. Each file has exactly one writer anywhere, and the folder
  names it, so records don't repeat it.
- **One op per `edit` record, and deletes carry their text**: an insert `[from, from, "text"]` or a delete
  `[from, to, "", "removed"]`; a replacement is a delete record, then an insert record. Every byte that was ever in a
  document is then known from some record, so incoming edits are checked against exactly what their writer saw
  (character boundaries, and "deletes what it says it deletes"), and a forged or corrupted delete is refused instead
  of merged. `s` still counts the writer's edit records, one by one.
- **`base` snap**: where a writer's mergeable history starts: a new document's first state, or, for history from
  before v2, the state this device had when it first opened the document under v2. The writer's edit `s` is merge
  edit `s - s0 - 1` (`s0` the base's `s`). A base with no version is what the writer found. Every such text of a
  document is imported together: the lines all of them share (a line diff, folded over the texts in hash order) are
  one insert by `import-<hash of the shared text>`, and each text is that insert followed by inserts of its own
  lines, by `import-<hash of the text>`. Two devices that start from the same text start from the same edit (one
  text imports exactly as it always did), and two that started different keep each line once instead of the two
  texts standing side by side. `[import-<hash of a text>, 0]` names that text's whole import.
- **`v` on a `base` snap** (`[writer, s]` pairs, sorted; an import is `[import-…, 0]`): the version the writer's
  history starts from, when it starts from other writers' edits rather than from text it found.
- **`merge` record** (Sync 3): `{s, t, v, ops, h}`. The writer took in other writers' edits: `ops` (inserts, and
  deletes carrying their text) turned its text into the text with hash `h`, which is the version `v`; `s` stays its
  last edit's. Its next edit comes after `v`. Replaying a writer's own log applies the ops and checks `h`, so a
  device's history still rebuilds its own text on its own. (The `p` on edits that Sync 2 defined for this was
  dropped before anything wrote it: one record per take-in says the same, and an edit never needs more than "after
  my previous edit, or after the version I took in".)
- **`pile_core::edits::history`** turns every writer's history of a document into the merge's edits, each after
  its parents, and each writer's current version (`latest`). It checks every writer's own records against every
  hash and snap they hold. A writer whose records break the rules (a gap, an op that isn't one insert or one delete,
  a version nobody has) is cut where they do, and an edit after edits no writer has is left out with the rest of
  its writer's; each is noted in `problems`, and the rest still merges. The page shows "Some writing from another
  device couldn't be read" when such a merge lands. If this device's own text no longer fits, nothing merges.
- **Copies**: a copied pile page carries its original's `id`; it gets its own history by path
  (`PLAN-v0-edit-log.md`, Doc identity), so a copy never writes into its original's history.
- **Moving older history**: history from before v2 sat in `log/<doc-id>/` itself. Opening a document under v2 writes
  a `base` snap of where it ends, then moves its segments into this device's writer folder, file by file, never
  replacing anything. Interrupted, it's done again (a second `base` is just a snap); until then readers see both
  places. The old records stay exactly as they were, readable by `pile history`, ages and `--seq`; they're just not
  merged.
- Two devices that each had the same document before sync started (two copies of a vault) start from different
  bases unless their texts match; their imports share the lines both texts have, so the merge keeps each once.
- Ops are produced by diffing the page against the last state on the writer thread. Merging is correct either way;
  next to repeated text a diff can place an insert one character from where it was typed, and the merge follows the
  diff. Feeding the editor's own changes (already the roadmap's choice for pile-editor) makes placement exact; noted,
  not blocking.

## The engine: `pile-merge`

- **Pure Rust, no dependencies, no I/O, no GPUI.** Builds for macOS, iOS and wasm32. `pile-core` uses it.
- **Eg-walker** (Gentle & Kleppmann, EuroSys 2025, arXiv 2409.14252): replay edits in a causal order, keeping a
  temporary list of inserted runs only for the stretch since the writers diverged; `retreat` and `advance` move the
  list between versions, `apply` places each edit. Concurrent inserts are ordered by the YjsMod/FugueMax rule (origin
  left, origin right, then the tie-break), which keeps text typed concurrently at one spot in whole runs, never
  interleaved letter by letter.
- **Runs, not characters**: typing "hello" is one entry. Positions are bytes. An edit's position is a character
  boundary in the version it was typed on, and runs are never interleaved, so a concurrent insert can't land inside a
  character.
- **Critical versions**: where every earlier edit is an ancestor (all history with no concurrency), the temporary
  state is dropped and edits apply directly. Linear history costs nothing; a merge walks only what happened since the
  writers diverged.
- **Output**: the remote edits as ops against the local text. In the editor they arrive as changes from elsewhere,
  the mechanism agent answers already use (`insert_from_elsewhere`, generalised from inserting to replacing): your
  caret, selection and undo stay put.
- **Input checks**: unknown parents, unsorted or redundant parents, a writer's edits out of order or not following
  its previous one, empty edits, positions out of range or inside a character, and deletes whose text isn't what was
  there are all refused before anything changes, the whole batch with them. Edits can come from the internet later.

## What you see

| Case | Result |
|---|---|
| You wrote on the same day page on two devices (the common case) | Both kept, the earlier-written passage first. No question asked |
| Different paragraphs changed | Both applied |
| The same words changed on both | Both edits kept; the spot marked with each writer's author bar and a review mark; one action keeps one side |
| One device edited a note the other deleted | The edit wins; the note comes back |
| The same day page created on both | One page, both histories |
| Another app, the Files app or git changed the file | Diffed against what pile last wrote, recorded as an outside writer's edits, merged |
| The same edit arrives twice | Nothing changes |

## Edits from outside pile (same disk)

*Built 2026-10-27* (Sync 4, but the file watcher). Autosave used to overwrite a change another app made to an open
file (only reopening noticed it). Now a save never writes over what pile didn't write or read there, and the change is
merged with the typing, as other devices' writing is:

- **Detect**: at every save, by what the file holds (its text's hash against what pile last wrote or read there;
  never by size and time, which can stay the same through a rewrite on disks with coarse times), and when the window
  becomes active (the take-in that brings other devices' writing looks at the file first).
  `Doc::save_unless_changed`, `Doc::incoming` (`crates/pile-core/src/doc.rs`). For a 1 MB page, reading and hashing
  it takes 1.1–1.5 ms of a save that takes about 40 ms, mostly its syncs (release build, 2026-10-27).
- **Save by swap**: write the temp file, `renamex_np(RENAME_SWAP)` it with the original, and check what came out. If
  it's what pile last wrote or read, delete it; if not, another app wrote it right up to the swap, so it's swapped back
  and taken in like any other change (`save::replace`). Every Mac startup disk and every iPhone is APFS, which swaps
  (`renamex_np` is in iOS since 10.0). Volumes that can't (FAT, exFAT, some network shares) are checked just before
  the rename, so there a write landing in that moment is still lost; a missing file is only ever created where
  nothing is (an exclusive rename, a hard link, or `O_EXCL`). Once the file is in place pile counts it as written even
  if recording the save fails, so a retry never takes pile's own text for a change from outside. Temp files a save
  couldn't remove are cleared on the page's next save and when it's opened.
- **Capture**: three-way, from the text pile last wrote or read (from the history, by the hash of that save) to the
  file and to pile's unsaved text, line by line and then within the lines (`edits::merge_texts`, the same engine). It
  is recorded as this device's edits with `src: "ext"` (what the change adds to pile's text), so ages say "Outside
  pile", and the merged text is saved. With nothing unsaved the page simply becomes the file and nothing is written.
  In a window the change lands as changes from elsewhere (caret and undo untouched); a merge with your typing says so
  briefly. If what the file held before is unknown, the page becomes the file and the typing is kept in the history,
  as on opening (`Outside::Kept`, the conflict notice).
- **Moved or deleted while open**: the file isn't made again where it was (that would bring back what was deleted, or
  leave a copy beside what was moved). Saves say "Not saved", coming forward says the file was moved or deleted, and
  the typing stays in the history. Opening the page where it went (a moved plain file, by `index`; a pile page, by
  its id) recovers that typing into it.
- **No file watcher yet.** The save check and the take-in on coming forward cover every way of losing writing: a page
  nobody types in is never written. What a watcher would add is a page that updates while pile sits visible but not in
  front (side by side with another editor), and following a rename while open.
- This replaces the planned *Keep mine · Take theirs · Compare* banner (`PLAN-v0-core-flows.md` §5) for open pages.
  On opening, a file changed outside while there was unsaved typing still keeps that typing in the history (the edit
  log's recovery table, "changed outside and unsaved typing"); making that a merge too is left.

## Moving edits between devices

- **R2 layout**, every object write-once (`If-None-Match: *`, which R2 honours atomically):
  - `o/<keyed hash>`: content (snapshots, large inserts);
  - `l/<writer>/<doc>/<seq range>`: closed log chunks;
  - `m/<writer>/<seq>`: manifests (what a writer has published: a full one, or a delta on its latest full one, each
    saying its sync format; *Sync 5, traffic and formats*);
  - `j/<keyed hash>`: which device took a token pile minted, and that a token was removed (*Devices*, below).

  A device writes only under its own writer id and lists the others' prefixes to pull. Nothing is ever overwritten,
  so nothing needs locks or compare-and-swap, and the same layout works over any carrier (an iCloud Drive or
  Syncthing folder, a USB disk), which is also how it's tested before R2.
- **Encrypted on the device**: XChaCha20-Poly1305, object names a keyed BLAKE3 hash, the key in the Keychain, and on
  paper as 24 recovery words (the recovery kit, below).
- **Backups and sync share it**: same bucket, format and encryption. Sync makes devices agree; snapshots restore a
  whole pile as it was at a time (`PLAN-v0-core-flows.md` "Snapshots").
- Connecting Cloudflare (pile's own OAuth client, the buckets, scoped tokens) is in `PLAN-roadmap.md`.
- Deleting old data is a separate, deliberate step that records what it removed; never part of the everyday path.

## Files: images and everything else in the pile

*Decided 2026-10-31 (Sync 7).* Everything in the pile that isn't a page travels too: `assets/`, PDFs, any other file.
"In the pile" is what pile's file list shows (`pile_core::files::walk_all`: hidden entries, `.pile/` included, build
folders and what `.gitignore` leaves out stay where they are); a page is a Markdown file and goes as its history, as
before. Thread notes (`threads/*.md`) are pages and already travel; where a thread sits on its page and its card's
state (`.pile/threads/`) stay on the device (*Not now*).

**What a file is in the bucket.**
- **Parts.** A file's bytes cut into 4 MiB parts (the last shorter). Each part is sealed on the device (XChaCha20-Poly1305,
  the part's logical name `f/<BLAKE3 of the part>` bound in) and written once at `o/<keyed hash of that name>`. The
  name is a keyed hash, so the same picture in two piles has two unrelated names (the server can't tell that two piles
  hold the same bytes, nor which of a pile's objects are pictures and which are page snapshots); inside one pile the
  same part is stored once. 4 MiB is what a slow phone uplink sends well inside a minute (`research/server-cpu.md`
  §7 item 4), and what a broken upload costs to send again.
- **A record per path**, in the device's manifest (`files`: path → its latest record there; sealed with the rest).
  A record says the version: `s` (this device's count of file versions), `t` (when it was saved here), `v` (what it
  came after: for each device, the number of its record at this path this device's copy held), and either the
  content (`h` BLAKE3 of the whole file, `n` its size, `m` its modification time, `p` its parts in order, each
  `[BLAKE3, length]`) or `gone`, with the content it removed. The device that wrote it is the manifest's.
- **A delete** is a record (`gone`) carrying what it removed, so the bytes stay named. **A rename** is a delete at
  the old path and a record at the new one with the same parts: nothing goes up again.
- Nothing about a file is outside sealed bytes: the bucket sees parts of 4 MiB or less and manifests.

**How devices learn of files**: in the manifests they already read. A record is part of its device's manifest, a
delta carries the records that changed since its base, and a sync that finds nothing new costs what it cost before
(one listing; a 304 through pile's server). No new prefix, no second listing. Older builds read past `files` and
carry pages as before; they don't get files.

**What a path holds** (the same answer on every device that has the same records): its records from every device;
one *supersedes* another when it came after it (its `v` reaches that record's `s`, or it's a later one of the same
device's). The records nobody's supersedes are the path's *heads*. Heads with the same content count once.
- One content: that's the file. Only deletes: there's no file.
- A delete and an edit made without seeing it: **the edit wins**, as with pages; the file stays.
- **Two devices changed the same file without seeing each other's** (two contents): both are kept. The one saved
  later (`t`, then the device id) keeps the path; each other goes beside it as `name (from iPhone).ext`, the device's
  name from its manifest. The device that finds the conflict records it: the aside copy as a file of its own, and the
  path as the later content after both. Two devices that find it at once record the same things, which count once.
  No bytes are dropped by any of it: every version is a file somewhere, or named by a record whose parts are locked in
  the bucket.
- A device writes another's version over its copy only if the copy is still what it last read or wrote there (its
  size, time and inode; a hash when they differ). A change made here since goes up first and meets the other as a
  conflict. The `v` of a new version is what this device's copy held, never merely what it had heard of, so a
  version it never had can't be superseded by a change made here.

**Large files.** Read 4 MiB at a time, never whole; up to eight parts in flight (across files); every part's bucket
name noted on this device once it's there (`.pile/sync/<writer>.<key>.parts`), so an interrupted upload resumes at
the parts still missing and a part already there is never sent again. A file's record goes into a manifest only
after all its parts are in the bucket. A file that changes while it's being read is left for the next sync.
Downloads fetch parts in parallel, check each against its BLAKE3 and the whole file against `h`, write beside the
file and rename into place; one cut off resumes from the parts already written. Through pile's Worker a part costs
what a history chunk costs, about 3 ms of CPU: its body streams from the request into R2 and back, never into wasm
(`research/server-cpu.md` §3.2, §8).

**What each device keeps.** The Mac (and any device but the iPhone) keeps every file: a pull brings them. **The iPhone
fetches a file when a page shows it** (fetch on view) and keeps what it fetched up to **500 MB**, the least recently
shown going first; what it saved itself is never let go. Until a file is here a page shows a placeholder ("Getting
this image from your other devices…"), then the image. **Offline**, images fetched before show; the others say the
image is on your other devices and shows once this iPhone is online. A file let go is still the iPhone's to know of:
letting go is never taken for a delete. (Judged against "everything on every device": Sahil's journal is 16.5 MB, but
a pile of photos would fill a phone that only ever shows a few; and against "nothing until asked" on the Mac: the Mac
is where the agent, Finder and other apps reach files, and where backups are made.)

**The bucket lock.** Parts are written once under `o/`, which pile's lock already covers for good (`pile-objects`,
set at sign-in) and which pile's server takes only as write-once (Verus G4, N5: never removed nor written over). So
every existing bucket guards its files from the first one, and nothing asks for consent again. Records live in
manifests, unlocked as before; the bytes they name are locked.

**Space.** R2's free tier is 10 GB-month per account. Settings → Sync shows what the bucket holds ("Using 412 MB of
the 10 GB Cloudflare gives free", pictures and files counted in), from a listing with sizes (`Store::usage`). A
deleted or replaced file's parts stay in the bucket (they're locked), so they count; the line says so once the
bucket passes 8 GB.

**Restore.** A device recovering with its words is a device joining a bucket: its pull takes every device's records,
and the files come back with the pages (all of them on the Mac, as they're shown on the iPhone). A deleted file's
content is in its delete record, its parts in the bucket.

**Order inside a sync**: the push looks for files that changed (a stat each, a hash only when a stat differs), sends
their parts, then the manifest with their records; the pull reads the others' records, works out every path's heads,
records any conflict it found for the next push, and writes, moves aside or removes files here.

## Dependability: how we know it's right

**Properties** (each a test):
- *Convergence*: the same set of edits gives the same bytes, in any arrival order.
- *Faithful replay*: a history with no concurrency reproduces every recorded state (`h`).
- *No interleaving*: text typed concurrently at one spot stays in whole runs.
- *Causality*: an edit never lands before text it was typed after.
- *Idempotent*: receiving an edit twice changes nothing.
- *Incremental equals from scratch*.
- *Deterministic*: no clocks, randomness or hash-map order inside the engine.
- *UTF-8*: the text is always valid; a character is never split.
- *Total*: never panics; malformed input is rejected before it touches state.

**Oracles**:
- **diamond-types 1.0.0** (crates.io, ISC). Built and run here on 2026-10-17: two writers appending to `"day: "`
  concurrently gave `"day: applespears"`, each run whole. Its merge orders exact conflicts by agent name, then
  sequence (`src/list/merge/merge.rs`, `integrate`); its API takes explicit parents (`add_insert_at(agent, parents,
  pos, text)`). To compare under our tie-break, each of our edits becomes its own diamond-types agent named by its
  sort key (`t`, then writer), so its name order is exactly our rule. It counts characters, not bytes; the harness
  converts positions. It predates the paper: that the two agree in every case is checked, not assumed.
- **Our slow reference**: about 150 lines that keep every byte ever inserted and integrate each insert in causal
  order. No runs, no critical versions, no retreat/advance. It catches bugs in our optimisations; diamond-types
  catches misreadings of the algorithm. If the two oracles disagree, we investigate before trusting either.
- Loro is not an oracle: it orders concurrent inserts slightly differently (Fugue), so its results can legitimately
  differ.

**Layers**:

| Layer | What it finds |
|---|---|
| Exhaustive small cases: every history up to 3 writers × 2 edits, documents ≤ 3 characters, two letters | Most algorithm bugs, checked completely rather than sampled |
| Property tests with shrinking: 2–5 writers, random branching histories, weighted to the hard spots (same position, overlapping deletes, deleting text another writer inserted into, start and end, multibyte, long runs) | Breadth; a failure shrinks to a minimal case that becomes a permanent test |
| Differential against both oracles, every generated history | Wrong placement, positions or UTF-8 handling |
| Every delivery order, every replay order | Order dependence |
| Fuzzing (cargo-fuzz), run overnight locally: the merge and the log decoder | Rare cases; malformed input |
| Your real logs (`~/Pile/.pile/log`), read-only: every history replayed to its recorded hashes, then real day pages split at random points into writers that keep writing | Real edit shapes, sizes and Unicode (agreed 2026-10-18; nothing leaves the Mac) |
| `josephg/editing-traces` (sequential and concurrent traces, updated 2025-09) | Realistic concurrency at scale; benchmarks |
| Mutation testing (cargo-mutants) | A deliberately broken engine that still passes means a missing test |
| Invariant checks after every step in test builds | Corruption caught where it happens |

**Budgets** (tripwires, as `bench/`): merging a day of divergence on a 25 KB page in under one frame on the iPhone 13;
opening a document unchanged from today (4 ms for 5,000 edits, `SPIKES.md`); the wasm32 build's size recorded with a
tripwire.

**Safety nets in the app**:
- Raw edits from every writer are kept; the text is computed from them, so a fixed engine recomputes the right text.
- `merge` records carry the hash of the merged text: two devices with the same heads and different hashes raise an
  alarm, keep your text, and lose nothing while the bug is fixed.
- An edit that fails checks is quarantined and flagged, never half-applied.

## Not now

- **Threads.** A writer per thread, answers as concurrent branches, deleting text a thread is still writing into
  (its later text would reappear where the deleted text was), a thread changing text you edited after it read the
  page (apply or propose), how the tie-break orders an answer against your typing. Threads stay as built until they
  come back up; nothing in this format blocks any of these.
- **People without pile editing a shared note.** A guest is another writer: a web editor runs `pile-merge` compiled
  to WebAssembly, reads the note's chunks from R2 and writes its own under its own prefix. Needs separate read and
  edit links (revocable), validation of untrusted edits, author bars per person, optionally end-to-end encryption
  with the key in the URL fragment, and a small relay (a Cloudflare Worker or Durable Object) only for typing live
  together. Read-only sharing stays static HTML (`PLAN-roadmap.md`).
- Compaction, pruning and `pile history purge` across writers.

## Order

| Step | What | Done when |
|---|---|---|
| **Sync 0** *(built 2026-10-18)* | The properties as tests; the slow reference; the diamond-types harness with the tie-break mapping; exhaustive small cases; property tests; fuzz targets | The reference passes every property and agrees with diamond-types on every generated history |
| **Sync 1** *(built 2026-10-18)* | `pile-merge`: Eg-walker with runs and critical versions; benchmarks; the wasm32 build | Every layer above passes against the engine; budgets met |
| **Sync 2** *(built 2026-10-18)* | Log v2 (per-writer layout, one op per record with deletes carrying their text, `base` snaps and their `v`), moving older history, real-log replay | Every real history replays to its hashes through the engine; migration leaves old logs readable |
| **Sync 3** *(built 2026-10-18, but review marks)* | Other writers' edits into an open page (changes from elsewhere, generalised to deletes), `merge` records, review marks | Flow tests: two simulated writers on one page, caret and undo untouched |
| **Sync 4** *(built 2026-10-27, but the file watcher)* | Edits from outside pile: detection, swap save, capture | The overwrite bug is gone; flow tests with another writer changing the file mid-typing |
| **Sync 5** *(built 2026-10-18; the Cloudflare connection 2026-10-25, waiting on the OAuth client)* | Transport: a folder carrier first, then R2 with encryption and the Cloudflare connection | Two piles on one Mac converge through a folder, then through R2 |
| **Sync 6** | The iPhone | Write offline on both, reconnect, same text |
| **Sync 7** *(built 2026-10-31)* | Files: pictures and everything else that isn't a page (*Files*, above) | A phone shows the Mac's pictures; conflicts keep both; deletes and renames converge; a new device gets every file |

**Sync 0, as built** (2026-10-18):
- `crates/pile-merge/src/reference.rs`: the slow reference (per byte, YjsMod), with every input check the engine
  will need; `src/lib.rs`: `Writer`, `EditId`, `Edit`, `Op`, `Rejected`, shared with the engine.
- `tests/common`: writers editing their own copies and syncing in pieces, with clocks that disagree; the checks
  (convergence across arrival orders and three more replay orders, each edit's text equal to what its writer saw
  plus its op, no run split by an edit that didn't see it, every writer's copy and the merged text equal to
  diamond-types'). `tests/properties.rs`, `tests/exhaustive.rs`, `tests/cases.rs` (the journal cases);
  `fuzz/` (`merge`, `input`).
- Results: the reference and diamond-types agree everywhere so far:
  - 1,844,101 histories, every one up to six steps (three writers, two edits each, `--ignored`, 82 s in release);
  - 100,000 property cases (48 s);
  - fuzzing smoke runs: `merge` 209,086 runs in 3 min, `input` 428,866 in 1.5 min, no failure.
- The tests catch real mistakes: three hand-made bugs in the reference (the tie-break reversed, the scanning rule
  dropped, the right origin taken as the next *visible* byte instead of the next existing one) each failed the
  suite, the last one found and shrunk by the property tests (its seed is kept in
  `tests/properties.proptest-regressions`).
- Runs with the suite: the unit tests, the cases, 256 property cases and every history up to four steps (~2 s).
  `cargo-fuzz` needs a nightly at least as new as the workspace's `rust-version` (1.98).

**Sync 1, as built** (2026-10-18):
- `Doc` (`src/doc.rs`): `edit` (a local edit at the current version), `merge` (edits from elsewhere, all or nothing,
  returning the ops that turn the old text into the new one, for the editor), `heads`, `edits`, `text_at`.
- `src/oplog.rs`: the edits in arrival order with parents as indices, per-writer sequence checks, version diffs and
  ancestry, inserted bytes numbered, and the critical versions a merge can start from (kept with the text's length
  there, so no old text is needed).
- `src/walk.rs`: Eg-walker. Edits that each follow everything before them (typing, catching up) are applied
  directly; otherwise a list of spans from the last critical version, moved between versions in one pass per edit,
  with typing runs kept as one span. Placeholder bytes become known from the old text and from the deletes that
  removed them, so new edits are checked against exactly what their writer saw.
- The harness runs the engine next to the reference at every step of every history: local edits through `Doc::edit`
  (the same edit as the reference makes), synced edits as one batch (the returned ops must turn the old text into
  the new), the text at every edit's version from nothing, three replay orders one by one and as one batch, and the
  same acceptance or refusal, for the same reason, on arbitrary input. Four hand-made bugs in the engine (the
  tie-break, the scanning rule, the right origin, applying an edit directly when a later one needs to step back
  over it) each failed the suite.
- After the speed-ups, again: every history up to six steps (1,844,101, engine and reference at every step), 100,000
  property cases, and fuzzing (`merge` 58,670 runs in 5 min, `input` 334,349 in 3 min): no failure.
- Benchmarks (`benches/merge.rs`, M-series Mac, release; tripwires in `bench/budgets.json`, run by `scripts/bench.sh`):

  | Measure | Result | Tripwire |
  |---|---|---|
  | A local edit (keystroke batch) on a 25 KB page, p99 | 5–17 µs | 50 µs |
  | A day apart (3,000 edits on the Mac, 300 on the phone), merged on the Mac | 1.8–3.0 ms | 8 ms |
  | The same, merged on the phone | 3.2–4.2 ms | 8 ms |
  | Catching up on 3,000 edits with no concurrency | 1.5–2.4 ms | — |
  | A week apart (30,000 and 1,000) | 94–105 ms | — |
  | The engine as a web page loads it (`crates/pile-merge/wasm`, opt-level s) | 91 KB, 40 KB gzipped | 200 KB |

  The iPhone 13 isn't measured yet (it comes with Sync 3, in the app); at about half the Mac's speed a day apart
  stays inside a frame [inferred]. Spans are a vector, so a long divergence is quadratic in what happened since; a
  tree (as diamond-types has) is the next step if a week's merge matters.

**Sync 2, as built** (2026-10-18):
- `pile_core::device` (the writer id), `PileDir::writer`, `DocLog::open` as a writer, the readers (`history`,
  `state_at`, `last_seen`) reading a writer's folder and anything from before v2, `pile_core::edits::merge_edits`. The
  iPhone keeps its writer id out of backups (`crates/pile-ios`).
- Tests: a page typed on one device merges to what it saved; history from before v2 moves under the writer, reads as
  before (`--seq` included) and merges from its base, with one base however often it's reopened; two writers' logs
  with `p` and `v` merge in any order; a gap in a writer's history cuts that writer there; the writer id is kept per
  device and a damaged one replaced.
- **Your pile, on a copy** (`crates/pile-core/tests/real_pile.rs`, `PILE_REAL_PILE=~/Pile`, `--ignored`): all 70
  histories, 17,248 edits, replayed through the engine to every hash they record; 26 forked and continued by a
  second writer converged in every arrival order (14 small enough to check against the reference, which agreed); every
  page opened under v2 had its history moved, the old records read exactly as before, and the merge from its base
  gave the page's text (51 documents; 20 histories belong to deleted threads or files outside the pile). The pile
  itself was only read.
- The edit log's budgets hold: a record 76 µs at p99 (1 ms), opening 5,000 edits 6.1 ms (100 ms).
- On the next launch of this build, opening each page moves its history under this Mac's writer; the phone's pile
  does the same under the phone's.

**Sync 3, as built** (2026-10-18):
- `Doc::take_in` (`pile-core`): when another writer has a folder in the document's history, it reads every writer's
  history (`edits::history`), merges what this device has (its `latest`) and checks the result is this device's own
  text, then merges what's new and records a `merge` record (ops, the new version, `h`) and saves. It's two halves:
  `Doc::incoming` works the merge out and writes nothing, `Doc::take` records and saves it, and refuses if the text
  changed since it was worked out. Opening a page takes in first. A device whose own text doesn't fit (another
  device writing under the same id: a cloned disk) gets nothing merged, keeps its text, and the page says so
  (`Opened::Unmerged`).
- The writer thread takes in on request without the UI waiting (`Writer::take_in`, 2026-10-19): it works the merge
  out after everything sent before, hands back how the body would change, and then carries out nothing more until
  the page applies those changes (`TakeIn::apply`) or lets them go (dropping the `TakeIn`); settling or closing the
  writer lets them go, so it never waits on a page that's gone or waiting itself.
- The page (`Pad::take_in_elsewhere`): typing not yet sent goes first, then the page asks and looks for the answer
  on its 100 ms clock. It applies the changes only if nothing was typed since it asked (no update sent, the editor
  still reads what it sent); otherwise it lets them go, the typing reaches the writer, and it asks again once typing
  pauses. The changes land through the editor's changes-from-elsewhere path, now with deletes
  (`delete_from_elsewhere`, `UndoManager::map_delete`: carets and selections stay on their text; an undo step whose
  text was removed by someone else goes, with the older ones, rather than undo putting text back in the wrong
  place). Nothing is logged as this device's; thread places and the answer's place follow, and where the threads
  sit is written at once (`.pile/threads`), not at the next save. It runs when the window becomes active; Sync 5
  calls it when new edits arrive.
- Line ages: text another writer wrote has no age on this device yet (its age is in the other writer's records);
  `pile history` shows a `merged` line naming the writers.
- Tests: two devices, each a pile with its own writer, their folders carried across (`pile-core/tests/sync.rs`):
  each takes in the other's on opening and with the page open, the ops apply to the open body, reopening replays the
  merge from the log alone, both end with the same text; a cloned writer's history is refused with the text kept; a
  merge worked out before typing isn't taken onto it; typing sent while a take-in waits is recorded after the merge
  as typing alone; a take-in let go leaves the page and the typing; settling or closing with one waiting doesn't
  hang. Through the app (`pile/tests/devices.rs`): the phone's lines and a changed heading land on the open page, the
  caret stays after your typing, ⌘Z takes back only your typing, nothing of the phone's is logged as this device's,
  and the phone, taking in the Mac's, agrees; typing while the phone's writing is on its way (sent, or not yet) is
  kept and the phone's lands after it, with the writer waiting on the page meanwhile; a thread's place is on disk as
  soon as the merge lands. In gpui-base: carets and undo around a delete from elsewhere, and an undo step inside one
  dropped.
- The merge bench now runs the same writing on the iPhone (`scripts/ios.sh bench`, `PILE_BENCH_MERGE`, gated by
  `merge_day_ms` = 16 in `bench/budgets-ios.json`); the phone wasn't reachable to run it on 2026-10-18 (a debug
  build on the simulator: a day apart 19–23 ms, so the release build on the phone is what decides).
- Review marks aren't built: how one looks and how one side is kept is still open (question 1). Until then, the same
  words changed on both devices keep both changes side by side (the merge's rule), unmarked.

**Sync 5, as built** (2026-10-18, before Sync 4):
- `crates/pile-sync`: `Store` (write-once `put_new`, `get`, `list`, `delete` of a device's own old manifests) with a
  folder store and an S3 store (`rusty-s3` signs, the `ureq` pile already has sends; `If-None-Match: *` so nothing is
  ever overwritten; R2's `https://<account>.r2.cloudflarestorage.com`, region `auto`). `Keys`: one 32-byte key per
  connection; names are keyed BLAKE3 hashes, contents XChaCha20-Poly1305 with the logical name bound in.
- Push: the bytes each of this device's segments gained (whole records only) as chunks, with the snapshots they name,
  then a manifest of everything this device has published (document → path in the pile, chunks, snapshots, a digest
  per segment), sealed; a device keeps its last ten (2026-10-19; three before). Only pages inside the pile go. The
  first sync opens every page once, so each has a log v2 base and can be published, and tries again on the next
  sync until every page was reached and opened. If the device's sync state is lost, the bucket's own latest
  manifest says what was sent, once this device's history is shown to hold it (*Sync 5, hardened*).
- Pull: the newest manifest of every other device that opens and makes sense; chunks this device lacks are appended,
  whole, to its copy of that device's segments, each after the snapshots its records name, every object checked (a
  snapshot against its name, a chunk against its length). Pages whose new bytes hold edits (not just another device's opening or saving, so two devices don't keep
  answering each other) are landed: updated on disk through `Doc::open` (which takes in), made from the others'
  history if this device hasn't got them (`doc::create_from_elsewhere`: their merged text, and this device's
  history starting from their version), or left to the window that has them open. Names from another device that
  would reach outside the pile are refused.
- **Day pages get their id and frontmatter from the date** (`page::day_id`, `Page::day`: `created: <date>`), and
  their history starts from that frontmatter, so two devices starting the same day start from the same text and
  their writing merges into one page. Two pages for one path (day pages from before, started on both): the one
  started before ids came from the date wins over one with the date's id, then the earlier id; the other goes
  beside it as `<day>.<device>.md` (a stem of the day) on every device, its history moved with it (`doc::move_page`).
- The app syncs every 30 s while in front (never in the back), when it comes to the front and when it goes to the
  back, off the UI thread; open pages take what came through their windows. `pile sync connect | invite | link |
  join | now | status | forget` (`join` asks for the link with the typing hidden; never on the command line, where
  shell history keeps it); the connection (bucket, token, key) is in the Keychain, never in the pile. The iPhone
  joins with `scripts/ios.sh device --sync`, which hands it a link from this Mac (`pile sync invite iPhone`)
  through the app's own folder; the app deletes the file as soon as it's read, then joins as Settings does.
- Tests (`crates/pile-sync/tests`): a pile travels from the Mac to an empty phone, writing on both merges and both
  go quiet afterwards, and the bucket holds nothing readable; today started on both is one page; pages started on
  both before day ids end up side by side; the day you were already writing in keeps its place; a page open on one
  device is left to its window. The same scenario passes through MinIO (`tests/s3.rs`, `PILE_S3`, `--ignored`),
  write-once included; the CLI joined, synced, printed its link and forgot its connection against it.
- Settings connects a device (2026-10-18, `crates/pile/src/settings_page.rs`): paste another device's link (Copy
  link on that one; the phone and the Mac share a clipboard), or an R2 bucket's details, checked with a test
  write before anything is kept; `pile sync …` and `scripts/ios.sh device --sync` remain for a terminal. A
  connection can also be a folder (`file://…`), which the tests use.
- **The connect screen** (2026-10-25): three ways in, in this order. (1) **Sign in with Cloudflare**
  (`pile_sync::cloudflare`): OAuth Authorization Code with PKCE (S256), the system browser, a loopback redirect to
  exactly `http://127.0.0.1:47321/pile/oauth/callback` (RFC 8252 §7.3; one fixed URL, as Cloudflare matches
  redirects exactly; `PILE_CLOUDFLARE_PORT` changes the port, never to a random one; a busy port fails naming it;
  one `GET` on that path is taken, anything else gets 404, then the listener closes; why loopback, and the
  alternatives: `docs/research/sync-release.md` §2.5), the state checked; then the account (chosen if there are
  several), a new bucket `pile-<8 letters>` or one that's there; an account API token for that bucket
  only (*Workers R2 Storage Bucket Item Write*, named `pile · <device> · <date> · <id>`; S3 key = its id, secret = SHA-256
  of its value); the whole bucket listed with it (a bucket that was there must be empty: manifests mean another
  pile, which joins with its link; anything else is refused too, as pile's locks are for good); then, last, a lock
  on `c/`, `o/` and `j/` (indefinite; the bucket's other rules kept; a rule under pile's id counts only if it's on, that
  prefix and indefinite, else it's replaced). Checked, kept, and the OAuth token revoked. Any step that fails after
  the bucket or token was made takes them back (`Session::undo`: the lock rules as they were, the token, a bucket
  pile made), Settings included when the connection can't be kept (a Keychain that refuses). Closing Settings stops
  a wait for the browser (the listener closes; a code that arrives during the cancel is revoked once traded) and
  revokes a sign-in nobody will finish. Scopes `account-settings.read workers-r2.write account-api-tokens.write`; one
  left out sends you to (3).
  The client id is a build/run-time value, `PILE_CLOUDFLARE_CLIENT_ID` (unset: the button says so); setting it up:
  `docs/research/sync-release.md` §2.5. (2) **Join your other device** with its link, as before. (3) **Any
  S3-compatible bucket**: endpoint (presets: Cloudflare R2, whose account ID fills the endpoint; AWS S3; Backblaze
  B2; Wasabi; MinIO or other), region (blank: the endpoint's; `auto` on R2; SigV4 signs with it), bucket, key id,
  secret, each problem naming its field; AWS endpoints put the bucket in the host unless its name has dots, the
  rest in the path (`Connection { region, virtual_host }`, both serde-defaulted, so older links read as R2's).
  **Test connection** runs the check without keeping anything and says which capability failed: listing, writing,
  write-once (a second `If-None-Match: *` write to the same name must be refused), reading back, removing
  (`connection::Capability`, `CheckFailed`). Connect runs the same check, so a bucket that ignores `If-None-Match`
  (Backblaze B2, per Backblaze's own sample; Wasabi doesn't document it) isn't kept. MinIO
  (RELEASE.2025-10-15) passes it (`tests/s3.rs` against a local MinIO). On the iPhone the screen has the same shape;
  signing in with Cloudflare there says to do it on the Mac and join with the link (the loopback can't answer
  while the browser has the screen; `ASWebAuthenticationSession` would need an iOS bridge and a redirect scheme
  Cloudflare accepts, unverified). `pile sync connect` asks for the endpoint (or an R2 account id) and region too.
  Tests: `cloudflare/tests.rs` against a stand-in Cloudflare (the whole flow, a lock kept, a used bucket refused,
  state mismatch, consent denied, a refused code, no network, cancel, timeout, a scope left out, R2 off, several
  accounts, RFC 7636's PKCE vector), `connection.rs` against a stand-in S3 (each capability failing, the region,
  addressing), `crates/pile/tests/sync_connect.rs` through the window (the order, signing in to a connected
  bucket, a scope left out, presets, validation).
- **Devices** (2026-10-26, `docs/research/sync-release.md` §2.2 option 1, §7 q2–3): the Mac mints each device a
  token of its own; the phone never talks to Cloudflare. A connection pile minted carries `Connection::minted`
  (the account, the token's name); one entered by hand has none, and links and connections from before read as
  that. Settings → **Devices** lists every device on the bucket (`pile_sync::devices::list`: this one; the
  others this device took writing from, by the names their manifests give; the notes below; the devices this one
  added that haven't joined), each with its key: its own (the token's name, `pile · <device> · <date> · <id>`, the
  id four random letters and digits so no two of pile's tokens share a name; at most 120 characters, Cloudflare's
  limit, so a device's name longer than the room left is refused before Cloudflare is asked, saying how many fit;
  signing in shortens the computer's name instead), added and not joined yet, or shared (joined with a link that
  carried another device's key, so it can't be cut off alone). **Add a device…** (the device's name, then
  Cloudflare's consent page, scopes `account-api-tokens.write` and `workers-r2.write`, the second to give a bucket
  locked before `j/` was its rule) mints a token for the bucket alone (*Workers R2 Storage Bucket Item Write*: its
  objects, nothing on the account), waits for it to work, and copies a link holding that token and the encryption
  key, never the Mac's own token nor the devices it added; the Mac remembers the token (`Connection::invites`, in
  its Keychain item). An add carries the connection it started on: every change it makes to the kept connection
  is to that one, only while this device still syncs through it, else the token it made is removed. Changes go to
  the connection as the Keychain holds it then, not the app's copy, under a lock file every pile process takes
  (`Connection::update`, `sync-<account>.lock` beside pile's state), so what `pile sync invite` kept while the app
  ran stays.
  **Remove** (consent again) deletes that token (`DELETE /accounts/{id}/tokens/{token}`; one already gone counts
  as removed), notes the removal in the bucket and forgets the invite; the screen says what it does and doesn't
  do: the device keeps its copy and the key, what it wrote stays, and a lost or stolen one calls for a new bucket
  and key. Nothing in the bucket or the pile is removed, so G5/G6 hold as they did; G8 is unchanged. A link pile
  minted works once: joining writes a sealed, write-once note `j/<keyed hash of "j/<token id>">` naming the
  device (`Connection::claim`, in `sync::connect`, so Settings, `take_link_file` and `pile sync join` all do it);
  another device with the same link is refused, naming the first; the same device joining again goes through.
  `j/` is locked for good with the history, and nothing takes a note back: a device that took a link and then
  couldn't keep the connection has used it (it says so: try again there, or remove it on the Mac and add it
  again for a new link). This device's own connection (signing in, or entered by hand) is kept first and noted
  after (`sync::Joining::Own`), so one that can't be kept leaves a bucket pile made empty for its undo. A
  removal is a second note, `j/<keyed hash of "j/<token id>/removed">`, never a rewrite; both are sealed under
  their own name and checked to be the note that name is for. No failure leaves a token nobody holds: consent
  refused, an expired code, Cloudflare unreachable, a cancel or Settings closing before the link shows make none
  or remove it while the consent holds; a token whose answer was lost is found by its name (its id is that
  attempt's alone) and removed; if pile can't tell (tokens can't be listed), it names the key to delete in
  the dashboard (`Failure::LeftBehind`). pile quitting between making a key and remembering it is the one
  failure nothing running can undo, so an add is noted in the Keychain before its key is made
  (`Connection::unfinished`: the key's name, id and all) and the note gives way to the key once it's remembered,
  or goes once what was made is removed. A note still there shows in Devices as an add that didn't finish, with
  **Clean up**: consent, then the token bearing that exact name is deleted unless a device holds it (this one's,
  one it added, any on the bucket's list), and the note goes. Another Mac adding a device of the same name the
  same day has another id, so its key is never touched. Judged against scanning every `pile · …` key after a
  consent and deleting the ones with no record here: that would delete keys another Mac on the same bucket added
  and hasn't seen joined, or keys of another pile in the same account, since this Mac's records aren't all of
  them. A bucket entered by hand keeps **Copy link**, and the screen says its
  one key is shared and how to cut a device off (a new key in the provider's dashboard). On the iPhone the list
  shows; adding and removing say to use the Mac. `pile sync invite <device>` does the same from a terminal
  (`scripts/ios.sh device --sync` uses it); `pile sync link` refuses a key pile minted.
  **Consent each time, judged against keeping a refresh token** (§7 q3): with `offline_access` the Mac could add
  and remove devices without a browser, but it would hold, in its Keychain, a credential that makes and deletes
  account tokens (account-wide, not bucket-scoped) for as long as the refresh token lives; a leaked Mac Keychain
  would then mint keys to every bucket. Refresh tokens also rotate on use and Cloudflare's older Hydra revoked the
  whole chain on a reuse (§2.1), so a crash between using one and storing the next locks pile out until consent
  anyway. Adding a device is rare and already needs the person at both devices; one browser hop costs little.
  Built: consent each time. Kept as an option, not built: request `offline_access`, keep the refresh token in the
  Keychain beside the connection (`kSecAttrAccessibleWhenUnlockedThisDeviceOnly`), trade it at add/remove time,
  store the rotated one before using the new access token, and on any refusal fall back to the consent page.
  Tests: `cloudflare/tests.rs` (a token each, the link carrying it and not the Mac's, that bucket's objects only;
  remove deletes that token alone, gone already is fine, a refused delete changes nothing; refused, expired,
  unreachable, scope left out, a lost answer found and removed, a lost answer that can't be checked naming the
  key; a bucket entered by hand asks Cloudflare nothing), `connection.rs` (a link round trip with and without
  `minted`, invites never in it, links from before; a link taken once, again by the same device, refused to
  another, notes sealed and bound to their names), `tests/joining.rs` (the list on a folder carrier: own, added,
  shared, removed devices gone, their writing kept), `crates/pile/tests/sync_connect.rs` through the window (add,
  the copied link, join, refuse a second, remove; refused and cancelled consent make no key; Settings closing
  once Cloudflare said yes removes the key it made, leaving no note in the bucket; a key left as pile quit is
  cleaned up, the joined device's key, the Mac's and another Mac's same-named new key spared; a link taken by a
  device that couldn't keep it stays used; a key made for a connection left meanwhile is removed, nothing of it
  kept on the new one; what `pile sync invite` kept meanwhile stays; a name too long is refused before
  Cloudflare; a bucket entered by hand), `tests/sync.rs` (a minted link left in the folder joins and is taken),
  `cloudflare/tests.rs` again (Clean up removes only the key bearing its own id; names fit 120 characters; `j/`
  locked at sign-in and added to an older lock), `connection.rs` (two processes changing the kept connection at
  once both keep their change).
  Needs the real Cloudflare: whether the client may ask for `account-api-tokens.write` with `workers-r2.write`
  alone, whether the tokens scope
  lets pile delete and list account tokens (`DELETE`/`GET /accounts/{id}/tokens…`; Cloudflare's reference names
  *Account API Tokens Write* for both, the OAuth scope catalog only `:create`), what `DELETE` says of a token
  that's gone (taken as 404), and how soon a deleted token stops working on R2's S3 endpoint.
- **Recovery kit** (2026-10-27, `docs/research/recovery-kit.md`, Sahil's decisions: A, G2, the HTML page, iCloud
  Keychain not now): the connection's existing 32-byte key written as 24 BIP39 English words (`pile_sync::phrase`:
  256 bits plus the first 8 bits of their SHA-256, 11 bits to a word, no seed step; the MIT word list embedded with
  its notice), so nothing in the bucket changes and Sahil's Mac and iPhone get a kit for the key they already
  use. Typed words are read in NFKD (as BIP39 says), with any case, numbering, commas or line breaks, and four
  letters of each; a wrong count, an unknown word (named by its place, with the nearest) and words that don't fit
  together (the checksum) are each said offline, and the field is emptied whenever it goes from the screen. On
  the Mac the kit is the last step of connecting with a new key (signing in, or Another
  S3 bucket… on an empty bucket): the words, Save Recovery Kit… (one self-contained printable HTML page through
  the Save panel, written readable by this user alone (0600), opened in the browser to print;
  `crates/pile/src/recovery_kit.rs`) or I wrote them down, then
  three of the words, picked at random, typed back. Remind me later leaves a red "Recovery kit · Not saved" row
  in Settings until that's done; once checked, `Connection::kit` (the day, the device) is kept with the
  connection and carried in its links, so a device that joins later doesn't ask. The iPhone shows the words only
  (asked first), with no copy and no file. `pile sync kit` prints them after a [y/N]. **Recover with your
  recovery words…** (Settings → Sync, under the sign-in): the words checked here, then Cloudflare's sign-in with
  the bucket list (no New bucket, `pile-` buckets first), then `Session::recover`: a new token for this device,
  its name noted in the Keychain before it's made (`connection::Recovery`, `cloudflare::prepare_recovery`), a pile
  required in the bucket (`m/` or `j/`) and the words' key required to open one of its manifests or notes, every
  one in the listing tried until one opens, so objects put there to look like the pile's can't hide it
  (`opens_pile`); anything else removes the token again (`WrongWords`, `NoPile`; the bucket is never deleted;
  a token that can't be removed is named, `LeftBehind`, and its note kept) and leaves the sign-in to pick another
  bucket. A note left (pile quit after the token was made, or it couldn't be removed) joins the unfinished adds
  of the next connection kept to that account, where Devices offers Clean up. Then the
  usual connect: the claim, a sync that brings every lost device's writing back, and Devices listing the lost
  devices with Remove. On the iPhone, or for a bucket entered by hand, the words lead to Another S3 bucket…,
  which now looks at everything in the bucket first: one holding a pile takes only its words, which must open it,
  and one holding anything else is refused (pile's locked objects left over count), so a new key takes only an
  empty bucket (`Connection::take_bucket`) and a second key can't end up writing into a pile's bucket;
  `pile sync connect` asks for the words too. Signing in normally to a pile's bucket is still refused, and now
  points to Recover.
  The recovery screen and the kit say what comes back: notes and their history, and (since sync carries files,
  2026-10-31) pictures and other files too. Tests: `phrase.rs` (BIP39's 256-bit vectors, random
  keys round-trip, prefixes, capitals, numbering, a wrong count, a misspelling, a swap), `tests/recovery.rs`
  (every device lost, the words bring every page back byte for byte, a second recovered device sees both
  writers, the lost Mac listed with its own key and removable; another key's words open nothing and change
  nothing; a pile found by its manifests or, with those removed, its notes; a bucket entered by hand takes only
  its pile's words; the kit carried in links), `cloudflare/tests.rs` (recover takes one token, the words' key and
  pile's locks and never makes or removes a bucket; wrong words or no pile remove the token; signing in without
  words still refuses), `recovery_kit.rs` (the page holds the 24 words in order and the place, no token, secret
  or hex key, nothing loaded), `crates/pile/tests/sync_connect.rs` through the window (the kit after signing in,
  a wrong word named, the right ones saving it and turning the row; Remind me later leaving it red; a
  connection from before the kit saving the page through the Save panel; recovering on a new Mac, the page back
  on disk and the lost Mac listed to remove; another pile's words recovering nothing and leaving no key).
  Later, opt-in: the key also in iCloud Keychain, once the Mac app has a provisioning profile
  (`recovery-kit.md` §3.3).
- Not yet: deleting a page on one device (the others keep it); thread places (`.pile/threads`); two devices that both
  had the same plain file before syncing, with different text, get both texts in it; a busy first sync opening a page
  you open at that moment says it's busy. (Pictures and other files: Sync 7, below.)

**Sync 5, hardened** (2026-10-19, after `docs/reviews/review2-sync.md`):
- **Threat model.** The bucket, and whatever carries it (R2, a synced folder, the network), isn't trusted: it sees
  only sealed bytes under keyed names, and everything it returns is checked before it's used; it can withhold,
  damage, replay or roll back, and the most that does is stop new writing arriving, which sync reports. Your own
  devices are trusted: every device holding the key can read everything and could write as any other writer (forge
  another's manifest or chunks). The checks below catch a device that does so by mistake (a copied disk or app data,
  a restored pile), not one that means to.
- **Write-once, verified.** A name that's taken when a device writes it (`put_new` says no) is read back: a chunk
  must be this device's own earlier try, which its history starts with (a write that went through though its answer
  was lost: the retry takes that chunk as it is and sends the rest after it); a snapshot must be the same bytes; a
  manifest the same plaintext. Anything else stops sync with an error naming the causes (another device syncing as
  this one, or this pile restored from an earlier copy); nothing that names the other bytes is published. A taken
  manifest number is never skipped past.
- **Own history checked.** Each segment's entry carries a digest of its chunks (`h = BLAKE3(h_prev ‖ chunk)`, from
  32 zero bytes). Every push lists the device's own manifests (one LIST): if the bucket's newest is ahead of what the
  device remembers, or it remembers nothing, the newest good one is the cursor only after the local segments are
  shown to hold it (digest, or for segments published before digests, the chunks themselves) and every page it
  names is here; otherwise nothing is sent. A segment whose file was replaced since it was last read (another inode)
  is checked the same way. When the cursor is the device's own record, only the new bytes are read (a stat per
  segment, a seek). If the bucket is behind the device (another bucket, or one rolled back), everything goes again,
  landing on the chunks still there. Segments gone from here (history moved to another id when a page without
  frontmatter was renamed elsewhere, or set aside as damaged) leave the manifest; others keep what they took.
- **Manifests checked before use**: the writer is a writer id under its own keyed prefix, the number is the name's,
  ids, segment names and snapshot ids are well formed, each segment's chunks tile it from 0 (nonzero, at most 32 MiB,
  checked sums), counts bounded. Per other device the newest that passes is taken; damaged newer ones are reported.
  Each device remembers the newest number it took from each other one: an older one later is a rollback, reported
  and not taken; a device whose manifests are all gone is reported.
- **Receive ledger**: per (writer, document, segment), the bytes taken in, always whole chunks. Sync is the only
  writer of other devices' segments here, so a longer file is cut back to it; a shorter one, or one from before the
  ledger, is checked against the bucket's chunks and cut after the last that matches, and the rest fetched again.
  Folders made for a segment are synced into their parents, as is a new segment file.
- **Snapshots per chunk**: only those the incoming chunk's records name and this device lacks are fetched.
- **The sync state is per connection** (`.pile/sync/<writer>.<keyed hash>.json`), so moving to another bucket starts
  over there. A device that doesn't move takes its own history with it: pages built on its writing can't be made on
  a device that joins only the new bucket.
- **Connections**: endpoints are `https://` or a folder (`file:///<absolute path>`), refused otherwise when a link is
  read, a connection made or a bucket opened (`S3Store::new` itself takes any, for MinIO in the tests); an R2 account
  id is letters, digits and `-`. The connection's check lists, writes a random probe sealed with its key under an
  opaque name, writes the same name again (which must be refused), reads and opens it, and always removes it; each
  failure names its capability, and a failed check and a failed removal are told apart
  (`check_store`). On the iPhone the Keychain item is `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`: readable
  once the phone has been unlocked after starting, never carried by a backup to another phone; it's updated in
  place, never removed and added again. Master-key material isn't zeroed on drop (defence in depth, not taken).
- **Decisions**: per-device signing keys (so one device can't write as another) and one-time, expiring invites
  with scoped, non-delete tokens instead of a link that holds the bucket token and the key both need Cloudflare's
  API (OAuth, minting tokens) and a place for a device's public key to be vouched for; deferred to the Cloudflare
  connection (`PLAN-roadmap.md`). Since 2026-10-26 (*Devices*, above) a device added on a bucket pile made gets a
  token of its own in a link that works once, and removing it deletes that token; the token still reads and
  writes (R2's bucket-item permission has no write-without-delete; the lock on `c/`, `o/` and `j/` is what keeps
  history and used links),
  the link doesn't expire (the token is the device's from then on), and signing keys are still to come. A link is
  a password (shown as one, never on a command line, the iPhone's copy deleted as soon as it's read). On a bucket
  entered by hand, rolling its token in the provider's dashboard and connecting again cuts off an old link's
  bucket access (the key stays: the pile's data is sealed with it).
  A device whose sync stopped because its history and the bucket's disagree needs a new writer id to sync again.
- Tests (`crates/pile-sync/tests/faults.rs`, a store that fails on cue): a write that went through but was reported
  failed (snapshot, chunk, manifest) converges on the retry with more written in between; a second device syncing as
  the first is stopped at the chunk before any manifest names it, and next time against the first's manifest, on
  the same page or others, and the first's writing reaches the phone whole; a damaged newest manifest gives way to
  the one before; a rolled-back bucket is reported and nothing taken in is lost, and the device that published
  re-sends; a page unreadable on the first sync goes on a later one; another device's segment cut short, added to,
  or both, with or without the ledger, is put right and what comes next lands after it; a restored pile (history
  replaced, sync state lost or kept) is refused and the bucket keeps the original; a page renamed outside pile isn't
  held against a device that forgets what it sent; moving to another bucket sends everything there with no noise
  about devices left behind; ten forged manifests (wrong prefix, overlapping, gapped, huge, too many chunks, empty
  chunks, a path in a segment name, a bad snapshot id, no writer, wrong number) are each skipped and said; the probe
  leaves nothing readable even when reading it back or removing it fails. In `crypto`: every cut or made-up envelope
  is refused without a panic, 20 000 seals have 20 000 nonces, one kind of object never opens as another. In
  `connection`: non-HTTPS endpoints refused in links, connections and stores.

**Sync 5, traffic and formats** (2026-10-26; the options and the numbers: `docs/research/sync-release.md` §3.7, §3.8,
§5.8):
- **Delta manifests.** A push sends a delta on the device's latest full manifest (`base`): the documents whose
  entries changed since, whole, and those gone; a full one again once the delta would be a quarter of it, or when
  its base has gone from the bucket or something else was written in its place (a digest of the sealed base it
  wrote, checked once by reading it back, then by what the list says of it: an ETag, or a file's inode, size and
  time). A device keeps its newest ten manifests and the full ones they build on. One hour of typing synced every
  30 s went from 44.8 MB up and 45.2 MB down to 0.9 and 1.4 (*measured*).
- **Pulls read what's new only**: another device's newest isn't read again while its number is the one taken and
  everything it named came whole; a delta on a base taken whole is read alone; a device joining reads two. An older
  number is a rollback, told from the list; a delta on an older base than one taken is refused; a manifest or base
  the list says was written over is read again, not taken as known. This device's copies of another's history are
  checked by size each pull (cut short or added to here: everything is read again).
- **Bookkeeping waits**: growth with no writing in it (taking in, opening, saving, snaps of text already sent, a base
  started from others' version) is held for the next push with writing, or five minutes (`Report::held`).
- **Pushes look at what grew** (`pile_core::dirty`): each log record notes its document in this process; a log that
  wrote leaves `.pile/dirty/<doc>` when it flushes or closes, for another process's sync; a history moved to
  another id marks both; a process's first push looks at everything; a take that fails part way hands back all it
  took.
- **Eight at a time** when there are many: documents' chunks up (snapshots two pages share go once) and down. A phone
  joining over a bucket 50 ms away: 111 s → 30 s.
- **Sync format 1** (`pile_core::format`): manifests say their format (`f`) and the newest their device reads
  (`reads`); segments say theirs on their first line (the opening snap's `f`; none is 1), and manifest entries name
  those past the first. A device writes no newer format than every device it has seen reads (`.pile/format` for the
  log), and never says or writes less than the newest in its published history (no way down: a device that can't
  read it updates); one meeting a format it can't read takes nothing of that device's and says "update pile"; a page
  with a newer segment anywhere in its own history opens read-only, nothing cut, and stays unsent. A delta goes only
  on a base in no newer format than the delta says (the base keeps its `f` in the sync state): a device that came
  down to an older device's format sends a full manifest first, since a delta on its newer base left the older
  device told to update and taking nothing (2026-10-30, found by `specs/sync.qnt`'s FormatRule and replayed on the
  real code; `tests/formats.rs` `a_device_come_down_to_an_older_format_sends_no_delta_on_a_base_in_the_newer_one`).
  `Sync::with_formats` and `pile_core::format::playing` play older and newer builds in tests.
- **The newest manifest, as written** (2026-10-30): the sync state keeps its digest and what the list said of it,
  like the base's. A push with nothing else to send compares the tag its listing already returns, and reads the
  manifest back only when the tag differs; written over, it goes again (as the next delta or full one). Before,
  a written-over delta left what it carried unsent until the device wrote again (found by `specs/sync.qnt`'s
  EveryEditArrives; `tests/faults.rs`
  `a_newest_delta_written_over_goes_again_and_an_idle_push_reads_nothing_of_its_own`). Stores without tags leave it
  unchecked; the folder, S3/R2 and pile's server all give one.
- **iPhone**: the sync going to the back runs in a `beginBackgroundTask` (`pile::sync::keep_running_with`, from
  `crates/pile-ios/ios/main.m`), let go once no sync is running or waiting; a short one bridges
  `sceneDidEnterBackground` to it. Cut off by iOS, the push is an interrupted one and finishes next time.
- Tests: `crates/pile-sync/tests/simulation.rs` (three devices, one an older build; twelve seeded runs of writing,
  syncs, cut-off pushes and pulls, restarts, deleted manifests and a cloned device; then convergence, every line
  typed kept, every history on every device byte for byte, rollbacks reported, the clone stopped),
  `tests/traffic.rs`, `tests/formats.rs`; `pile_core::{format, dirty, log}` units; `crates/pile/tests/sync.rs` (kept
  running until the last sync), `crates/pile/tests/open.rs` (a newer page read-only).

**Sync 7, as built** (2026-10-31; the design: *Files*, above):
- `crates/pile-sync/src/files.rs`: records (`Record`, `Content`) in each manifest's `files` (deltas carry the ones that
  changed: `State::files_since_base`), checked as they're read (`validate`: a path inside the pile, never a page nor
  hidden; numbers that make sense; every part 4 MiB but the last, adding up to the file); what a path holds
  (`decide`) and the copy beside (`aside`). This device's view of every path, the other devices' records and the
  conflicts it recorded are in `.pile/sync/<writer>.<key>.files.json` (`Index`), changed only under its lock file and
  written only when it changes; parts known to be in the bucket in `<writer>.<key>.parts`.
- Push (`push_files`, before the manifest): the pile walked as the file list walks it, a stat per file, a hash only
  when it differs; parts not in the bucket (nor named by any record) sent eight at a time, each read again and checked
  against its hash as it goes (a file changed meanwhile waits); the records go in the manifest, and what the copies
  hold is noted only once the manifest is out (`files_pushed`), so a push that fails finds the same changes next time.
  A file here that no record names (its record never got out, or the sync state was lost) goes again; one whose
  content is what its path holds already is taken as it is.
- Pull (`settle_files`, every pull, after the pages): the records read with the manifests (a device whose records
  this device hasn't taken since that manifest is read in full once: `files_taken`), conflicts recorded for the next
  push, then the files: brought in batches of 32 files or 64 MB (parts `READS`-wide, written in place into
  `.pile/sync/partial/<hash>`, kept when cut off), or copied from a file here with the same bytes (a rename, the
  copy beside), put in place by a swap that's checked (`place`), removals last. `Sync::keep(Keep::OnView { cap })`:
  only what this device saved itself comes down; the rest is noted as elsewhere. `files::{elsewhere, elsewhere_all,
  fetch, shown}` for the iPhone's pages.
- No new kind of name: parts are `o/` objects, so the server's rules, its proofs (G4, N5) and pile's lock cover them
  unchanged. Listings carry each object's size (`api::Listed::size`; an older server's answer reads as 0) and
  `pile_sync::usage` sums them for Settings.
- The apps (`crates/pile/src/images.rs`, `sync.rs`, `settings_page.rs`; `pile-editor`'s `ImageInfo::{Fetching,
  Offline}`): a reference to a file that's elsewhere shows "Getting this image from your devices…", is fetched once
  off the UI thread, and shows; it can't be fetched: "On another device. Shows once online.", tried again after the
  next sync. The iPhone keeps `Keep::OnView { cap: 500 MB }`, the Mac everything; an open page asks for its images
  again after a sync that changed files. Settings → Sync: "Using 16.6 MB of the 10 GB Cloudflare gives free".
  The recovery screen and kit say pictures and other files come back.
- Tests (`crates/pile-sync/tests/files.rs`): a Mac's picture and a two-part PDF reach the phone byte for byte, with
  their time, the bucket holding no name or bytes of them, both quiet after; the same picture at two places goes up
  and comes down once; three devices: a rename sends no part and is a copy on the others, a change and a delete
  land on all three; two devices changing one file apart keep both (`a (from Mac).png` beside the later), a third
  joining gets exactly that, and deleting the copy beside deletes it everywhere; an edit wins over a delete made
  without seeing it; a change here since the last look is never written over (it meets the other as a conflict);
  the phone fetches on view, offline says so, lets go of the least recently shown past its cap, never of what it
  saved, and letting go deletes nothing anywhere; an upload cut after three of six parts sends only the other three,
  a download cut after two fetches only four more; the bucket's space grows by a picture's size and not again for
  the same bytes; a 20 MiB file through pile's own server over a 4 MB/s link (a throttling proxy). `tests/recovery.rs`:
  every device lost, the words bring back the pictures and the PDF with the pages. Unit tests of `decide`, `aside`
  and `validate`. `crates/pile/tests/synced_images.rs` through the window (fetching, offline, a Mac's open page
  showing a picture a sync brought). Found by them: a pull's note of a path it already held removed the file (fixed
  before it shipped).
- **Checked by a model** (`specs/sync_files.qnt`, its own file: inside `sync.qnt` the checker's input passed what Node
  can hold; `specs/README.md`, "Files"): two and three devices, an iPhone among them, saving, deleting, renaming,
  pushes cut between parts and manifest or losing their answer, pulls, fetches and letting go. `NoBytesLost`,
  `EvictionNeverDeletes` (safety), `EveryVersionArrives`, `DeletesConverge` (temporal, TLC under fairness) pass;
  last-writer-wins, `v` from what a device had heard of, delete wins, a device's own version wins, letting go taken
  as a delete and a record published before its parts each fail as they must. Replayed through the real code
  (`crates/pile-specs/tests/sync_files.rs`): every device's files and index, the newest manifests and the bucket's
  parts agree with the model after every step. It found one bug: a delete made after a push whose answer was lost
  carried the content from before that push, so the version the push published was named by nothing
  (`a_delete_after_a_lost_answer_carries_what_was_published`; fixed: the delete carries this device's newest record's
  content).
- **Measured** (`tests/files_measure.rs`, 77 pictures of 10 KB to 900 KB, 16.5 MB, each on a day page; debug build;
  2026-10-31):

  | Through | Mac pushes | A new Mac pulls (every file) | A new iPhone pulls (on view) | One picture shown | Idle sync |
  |---|---|---|---|---|---|
  | pile's server, natively (loopback) | 2.1 s, 158 requests, 16.6 MB up | 4.3 s, 159 requests, 16.6 MB down | 2.5 s, 83 requests, 112 KB | 28 ms, 1 request | 56 ms, 4 requests |
  | a `pile-poc-h07xajd0` Worker from India (taken back after: nothing left) | 56 s, 158 requests, 16.6 MB up | 29 s, 159 requests, 16.6 MB down | 11.4 s, 83 requests, 112 KB | 0.54 s, 1 request | 2.5 s, 4 requests |

  Requests: one write per part (77 pictures, one part each) and the pages' chunks; the bucket holds 16.6 MB
  (`usage`), 0.7% over the pictures (sealing, manifests, history). Through the Worker the push is the uplink's
  (about 2.4 Mbit/s here); each part's CPU on the Worker is a chunk's (`research/server-cpu.md` §3.2: 1.3–2.7 ms
  streamed into R2, plus one object call), not measured again from the analytics here.

## Open questions

1. How a review mark looks and how one side is kept (author bars exist; the action is open).
2. Joining a day page created on two devices: each device wrote its own frontmatter `id`, and pile never rewrites
   frontmatter. Which file's frontmatter survives, and how that's recorded.
3. ~~The recovery phrase~~: decided 2026-10-27 (24 words of the existing key, a printable kit, iCloud Keychain later
   and opt-in; `docs/research/recovery-kit.md`).
4. Whether a writer per thread comes with threads' next step (it costs nothing in the format).

## Evidence (2026-10-17/18)

| Engine | Approach | crates.io | Notes |
|---|---|---|---|
| Loro | Fugue + Eg-walker ideas | 1.16.2, 2026-09-21 | Active, heavily fuzzed; a general toolkit with its own encoding; ships wasm/JS |
| Automerge | its own CRDT, full history stored | 0.12.0, 2026-09-16 | Its document is the source of truth |
| Yrs | YATA, CRDT state stored | 0.28.0, 2026-09-17 | Widest use; same shape as Automerge |
| diamond-types | Eg-walker's predecessor | 1.0.0, 2022-08-25 (repo active, 2026-09) | Plain text; ISC; the oracle |
| `josephg/eg-walker-reference` | Eg-walker in plain TypeScript | repo, 2025-05 | Read for understanding; no license stated, so nothing is copied |

- Paper: Joseph Gentle and Martin Kleppmann, *Collaborative Text Editing with Eg-walker: Better, Faster, Smaller*,
  EuroSys 2025, [arXiv 2409.14252](https://arxiv.org/abs/2409.14252).
- Traces: [josephg/editing-traces](https://github.com/josephg/editing-traces) (`sequential_traces`,
  `concurrent_traces`).
