# Moving the journal onto pile's own server without losing anything

Status: **plan and rehearsal, 2026-10-30.** Asked by Sahil: *"Let's ensure none of my data gets messed up during this
migration."* The journal (`~/Projects/journal`) syncs today straight to the R2 bucket `pile-j0urnal1` with a
per-device Cloudflare token; it moves to pile's own server (`docs/research/sync-server.md` §6.1), and the iPhone, which
hasn't synced yet, joins by QR. This note is the step-by-step plan with every safety net, what each step writes, how to
undo each, what can't be undone, and a rehearsal of the whole move on a copy with the code that exists today. Nothing
here touched the journal (read only), its bucket or its Keychain items.

The tool built for it: **`pile check`** (`crates/pile/src/check.rs`), a fingerprint of a pile that writes nothing in
it, a listing of the bucket, and a comparison of two of either in plain words (§1).

## The short version

- **The bucket stays where it is and nothing in it is rewritten.** The Worker is bound to `pile-j0urnal1` in place;
  every object there now stays byte for byte (the server writes only with `If-None-Match: *` and removes nothing but
  a device's own older manifests). What's added: the server's notes under `s/`, and what devices publish from then on.
- **Nothing is sent again.** The Mac keeps its encryption key, and its sync state is named by that key, not by the
  bucket (`crates/pile-sync/src/lib.rs`, `state_tag`), so its first sync through the server sends nothing. Rehearsed:
  `sent 0 chunks`, and `pile check` before and after: *No differences in pages or histories* (§4).
- **Four safety nets before anything changes:** a git commit; a full copy of the folder **including `.pile/`** (git
  doesn't hold the histories: `.pile/` is in the journal's `.gitignore`); a saved `pile check`; a saved listing of the
  bucket.
- **The old token keeps working until the end.** It's deleted last, after the iPhone has converged and `pile check`
  shows no differences. Until then, going back is using it again.
- **Not built yet** (§7): installing the Worker onto an existing bucket, the one-step move of a device from its bucket
  connection to the server, the iPhone's QR join in the app, and deleting the old tokens. The plan is written for those
  pieces; the rehearsal did the same steps with the `pile sync server` CLI and the native server.

## 0. What's being moved (read on 2026-10-30)

`pile check ~/Projects/journal --no-keychain` (read only; 0.5 s):

| What | Count |
|---|---|
| Files outside `.pile/` (and `.git/`) | 744: **666 pages identical to what their history replays to**, 77 images in `assets/` and `.gitignore` with no history; none changed outside pile, none behind their history |
| Histories | 786 documents: 767 under the Mac's writer `01M57S0CPB7S9GMDHX4VZ7REX7`, 19 from before log v2 (moved under the writer when each page next opens) |
| Segments, snapshot objects | 1,000 segments (12.9 MB), 701 objects (3.8 MB), none damaged |
| Sync state | `01M57S0CPB7S9GMDHX4VZ7REX7.a536a14e01fd5ace.json`: last pushed manifest 152, naming 681 documents; **every page with history is in it** (the other 15 are histories of pages no longer in the folder); nothing ever pulled (no other device has published) |
| Git | 23 changes not committed (pages and new images) |

What that means for the iPhone: it will get all 666 text pages and their histories. The 77 images don't sync yet (pile
has no asset sync); they stay on the Mac, in git and in the dated copy.

## 1. `pile check`

```text
pile check [<pile folder>] [--out FILE] [--writer ID] [--no-keychain]
pile check --bucket [--out FILE]
pile check --compare A.json B.json
```

- **The fingerprint** (JSON, to stdout or `--out`, which it refuses inside the pile): every file outside `.pile/` and
  `.git/` (Finder's `.DS_Store` aside) with its size and SHA-256 (the same as `shasum -a 256`); for each document, each
  writer's history: segments, verified records, and the sequence number, length and SHA-256 of what it replays to;
  every file under `.pile/log/` with size, SHA-256, records and format; the snapshot objects, each checked against its
  BLAKE3 name; pile's other files under `.pile/` (bookkeeping); the sync states (what was last pushed and pulled,
  through which key) and which pages with history the last push doesn't name; this device's connection from the
  Keychain (kind, bucket or server, token id and name, device id, key tag; never a secret).
- **G2 for every page**: *the same* as its history's latest state; *an earlier state* of it (a save cut short: pile
  saves forward when it opens); *changed outside pile* (pile records it as an outside edit when it opens); *without
  history*; *unreadable*. Checked against this device's writer (or `--writer`).
- **It writes nothing in the pile.** It never opens a page as a `Doc` or a history as a `DocLog` (which may record,
  repair or move things); histories are replayed by `log::replay_latest`, written for it, which finds the state as
  opening would and writes nothing. Proved by `checking_writes_nothing_in_the_pile`: a hash of every entry's kind,
  size, contents, mode, inode, mtime and ctime under the pile, before and after the CLI runs, is the same.
- **`--bucket`** lists every object in the bucket this device's connection reaches (one listing; nothing read or
  written) with what the bucket says of each: R2's ETag, an MD5 of the bytes for everything pile writes.
- **`--compare`** says how two fingerprints, or two bucket lists, differ, in words; exit 0 when pages and histories
  (or every object pile keeps) are the same, 1 when not. Bookkeeping, sync states and connections are reported apart
  ("these change as pile runs"). A fingerprint taken on another device leaves out that device's own history, which
  every device keeps of every page. In a bucket list, older manifests (`m/`) and probes going is expected (devices
  prune their own); any other object going or changing is a difference.

**Speed** (release build, Apple silicon, other builds running on the machine): the journal in 0.37–0.58 s; a pile of
2,000 pages with histories (`check::tests::two_thousand_pages` makes it) in 0.28–0.72 s, median about 0.31 s. Files are
read on up to eight threads. The first single-threaded version took 2.1–4.5 s for the journal, mostly waiting on the
file system.

## 2. Before: the safety nets

Do these in order, at the Mac, with pile quit on the Mac (it syncs every 30 s while in front and writes its
bookkeeping as it runs: the rehearsal's first check of the live journal showed seven segments grow while it ran).

1. **Commit the journal.** `cd ~/Projects/journal && git add -A && git commit -m "Before the move to pile's server"`.
   Holds every page and image, not the histories.
2. **Copy the whole folder, `.pile/` included, outside it:**
   `ditto ~/Projects/journal ~/Backups/journal-2026-10-30` (63 MB, seconds). Check the copy:
   `pile check ~/Backups/journal-2026-10-30 --no-keychain --out ~/Backups/copy.json` and compare it with step 3's: no
   differences in pages or histories (the rehearsal's copy: none). Keep the copy where it is: never open it in pile
   and never sync from it (§7, item 7: a copy at another path publishes only pages saved there, and its pages read as
   duplicates of the originals). If pile backs up to a folder (pile → Backup Folder…), `pile backup` takes one more
   snapshot there too, `.pile/` included, which `pile restore` checks file by file against its hashes.
3. **Fingerprint:** `pile check ~/Projects/journal --out ~/Backups/journal-2026-10-30.before.json`. Its summary must
   say 0 changed outside pile, 0 earlier, 0 unreadable, 0 pages with history not in the last push, and its
   `problems` must be empty; otherwise open pile, let it settle and sync, quit, and take it again.
4. **List the bucket:** `pile check --bucket --out ~/Backups/pile-j0urnal1.before.json`, through the Mac's current
   token. Every object's name and ETag.
5. **Write down the recovery words** if they aren't on paper yet (`pile sync kit`). They're the key; the move keeps it.

Nothing in the pile or the bucket has changed so far.

## 3. The change

1. **Install pile's server onto `pile-j0urnal1`** (Settings → Sync → Install pile's server; one Cloudflare consent:
   `account-settings.read`, `workers-scripts.write`). It uploads the Worker and binds the **existing** bucket; it makes
   no bucket and changes no lock rule (the three Indefinite rules on `c/`, `o/`, `j/` stay as they are). Written: the
   setup invite `s/i/<id>.json`. Rehearsed: once the native server started over the bucket, the only new object was
   that note (§4).
2. **Move the Mac onto it** (the missing `pile sync server move`, §7). With the key the Mac already holds (no words
   typed), it checks the server serves the pile that's there (`holds_pile` and `opens_pile` through it) and that it
   takes writing as a bucket does (`check_store`, which writes and removes a `probe/`), registers as the first device,
   and replaces the Mac's Keychain connection with the server one, keeping the bucket one beside it for going back.
   Written: `s/i/<id>.claim.json` (the Mac's claim on the setup invite). Then `pile sync server now`: **sends nothing**.
   The first time the Mac publishes something new, the server binds its existing manifest prefix to it
   (`s/b/<device>.json`) and the manifest goes beside its earlier ones under the same `m/<prefix>/`; nothing before it
   changes (`a_pile_in_a_bucket_moves_onto_a_server_over_that_bucket_in_place`).
3. **Check, before anything else:** `pile check ~/Projects/journal --out ~/Backups/after-move.json`, then
   `pile check --compare ~/Backups/journal-2026-10-30.before.json ~/Backups/after-move.json`: **No differences in
   pages or histories** (expected: the connection line changes). And `pile check --bucket --out
   ~/Backups/pile-j0urnal1.after-move.json` (through the old token, still working) compared with the before list:
   *Every object A lists that pile keeps is in B, unchanged*, with only `s/` notes new.
4. **The iPhone joins**: the Mac shows a QR code (Settings → Devices → Add, or `pile sync server invite iPhone`); the
   iPhone scans it; both show the same six digits, which you compare; the Mac hands the key over sealed to the
   iPhone's own key. Written: `s/i/<id>.json`, `.claim.json`, `.confirm.json`. The iPhone then pulls the whole pile
   (the rehearsal's 2,000-page pile: 72–88 s from a server on the same machine) and, once it publishes, `s/b/<iphone>.json`
   and its own manifests and chunks.
5. **Converge and compare:** sync the Mac, then the iPhone, then the Mac. On the Mac, `pile check` compared with the
   before fingerprint: no differences in pages or histories (the sync state now says what it pulled from the
   iPhone). The iPhone shows every page; its pages and the Mac's histories it holds are the Mac's byte for byte
   (rehearsed on the 2,000-page pile, §4, and in the test). A `pile check` on the iPhone needs a build there; until
   then, the Mac's check shows the iPhone's manifest it pulled (its sync state), and the iPhone's page count is the Mac's.
6. **Delete the old tokens, last** (the missing step, §7): the Mac's own (`pile · <Mac> · <date> · <id>`, its
   connection's `minted`) and any token it made for a device that never joined (its `invites`), with one more
   consent (`account-api-tokens.write`); pile then checks each is refused. Only then does no bucket key exist anywhere.

## 4. The rehearsal (2026-10-30)

Run by a script outside the repo, with the code as it is today: `pile check`, `pile sync join` (a folder bucket, by
link: `pile sync connect` takes `https://` only), `pile sync server setup | now | invite | join | devices | status`,
and `pile-server --folder` (the native server; its folder is laid out as the bucket is, so a bucket connection and
the server read the same objects). Each stand-in device had its own `HOME` (so its own writer id) and its own Keychain
account (`pile-rehearsal-*`, all forgotten at the end). No Cloudflare, never `pile-j0urnal1`.

**On a copy of the journal** (`cp -Rp`, read only on the original; 744 pages, 786 histories):

| Step | Result |
|---|---|
| 0. Original (read only) vs the copy | No differences in pages or histories (an earlier run, while pile was open on the journal, showed seven segments grown in the original: quit pile first) |
| 1. "Today": the copy syncs to a folder bucket with a token-like link | first push 15–22 s; the bucket: 104 objects |
| 2. Before | fingerprint saved; bucket list saved |
| 3. Server over the same folder, setup with the kit words | the server wrote `s/i/<setup>.json`; setup `s/i/<setup>.claim.json`; `pile sync server now`: **sent 0 chunks** |
| 4. After | `--compare` before/after: **No differences in pages or histories**; the old connection still syncs (sent 0); bucket lists: **every object unchanged**, 2 new under `s/i/`; listing through the server: the 104 objects, not `s/` |
| 5. iPhone stand-in invited | codes matched (`723 861` on both), key handed over; the Mac's check after: no differences; bucket at the end: 104 → 111, nothing removed or rewritten, new: 5 `s/i/`, 1 `s/b/`, 1 `m/` |

What the copy couldn't show: the iPhone stand-in got 51 of the 666 pages. A copy at another path isn't the journal to
pile: its histories' `save` records name `~/Projects/journal/…`, so the copy publishes only pages saved
inside it; and since the original is still there with the same page ids, pile took the copy's pages for Finder
duplicates and started 51 new path-keyed histories when the first push prepared them (§7, item 7). `pile check` says
so: *666 pages with history not in its last push* for the stand-in's key, 0 for the real one. Neither happens to the
journal itself, which doesn't move.

**So the end-to-end run was repeated on a pile that is where its histories say** (the 2,000-page pile, 2,000
histories, made by the real `DocLog`; run twice): bucket of 6,003 objects; server setup and first sync sent nothing;
before/after no differences; every object unchanged (+2 `s/i/`); the iPhone stand-in pulled **all 2,000 pages**
(72–88 s); `pile check --compare` of the Mac's fingerprint with the iPhone's: **No differences in pages or
histories**: every page byte-identical, every one of the Mac's 4,000 segments byte-identical on the iPhone, every
snapshot object present; the iPhone's own 2,000 histories are reported apart, as is that it hasn't pushed them yet
(bookkeeping waits up to five minutes for writing to go with); bucket at the end: 6,003 → 6,010, nothing removed or
rewritten.

**And as a test** in the suite (`crates/pile-sync/tests/server.rs`,
`a_pile_in_a_bucket_moves_onto_a_server_over_that_bucket_in_place`): a Mac syncs three times straight to a folder
bucket; the native server starts over it; the Mac registers with the same key; its first sync sends nothing; it
writes and publishes under its existing manifests; an iPhone invited by it gets all 13 pages and the Mac's history
byte for byte; every object that was in the bucket is unchanged and the new ones are only `s/`, `m/`, `c/`, `o/`;
the old bucket connection still syncs, and a device reading the bucket straight gets its writing.

One more thing the test found: **a device on the server doesn't see writing that went straight to the bucket until
something passes through the server** (the server answers listings from what went through it). Harmless in the plan,
where no device writes straight to the bucket once the Mac has moved, but it shapes going back (§5): never some devices
on each.

## 5. Going back, at each step

| After | If | Do | Restores | Takes |
|---|---|---|---|---|
| §2 (any) | anything | nothing to undo: only copies and lists were made | — | — |
| §3.1 Worker installed | it misbehaves, or you change your mind | delete the Worker (dashboard, or Settings once built); the Mac never stopped syncing with its token | everything: the bucket is as it was plus the setup note in `s/` | minutes |
| §3.2 Mac moved | the check differs, the first sync sends anything, sync fails | put the bucket connection back (the move keeps it beside; until that's built, `pile sync connect` with the token or Settings → Sync with the same words); quit pile first | the Mac syncing as before; same key, so nothing is sent again | a minute |
| §3.4 iPhone joined | the iPhone diverges or misbehaves | `pile sync server remove iPhone` on the Mac and delete the app's data on the iPhone; the Mac is untouched. Going back to the bucket from here means the iPhone too, and the iPhone never had a token: either stay on the server (fix forward), or give it one (Add a device) and move both back together | the Mac and the bucket as they were | minutes |
| any | a page or history on the Mac is wrong | quit pile; `mv ~/Projects/journal ~/Projects/journal.wrong`; `ditto ~/Backups/journal-2026-10-30 ~/Projects/journal` (the **same path**: §7, item 7); `pile check` compared with the before fingerprint: no differences | the folder exactly as it was before the move, histories included | seconds |
| any | the bucket is wrong | compare `pile check --bucket` lists: nothing pile keeps can have gone or changed (the lock, the gateway); the dated copy holds every history this Mac wrote | — | — |
| §3.6 tokens deleted | you want the bucket connection back | a new token for the Mac (Settings → sign in with Cloudflare, or a key made in the dashboard: Another S3 bucket…), with the same words | the bucket connection | minutes |

## 6. What can't be undone

- **Objects under `c/`, `o/`, `j/`.** The bucket lock (three Indefinite rules, `crates/pile-sync/src/cloudflare.rs:1269-1271`)
  refuses overwrite and delete, through the binding too (`sync-server.md`, phase 0: HTTP 409 on both). That's true
  today and the move adds nothing there of its own: it sends no history again. New writing goes there as it does now:
  write-once, for good.
- **The server's notes under `s/`.** Written once (`crates/pile-server/src/registry.rs:1-13`); the server has no route
  that removes one (`gateway.rs`, `delete_op`: only a device's own manifests and probes). They hold public keys,
  times and sealed names, nothing readable of the pile. Deleting the Worker leaves them; installing it again finds
  its device list there. (`s/` isn't under the lock, so the dashboard could remove them; nothing in the plan does.)
- **A removed device stays removed.** It can join again only as a new device, with a new invite.
- **Deleted tokens.** Gone for good; a new token works the same (§5, last row).
- **What a device already has.** A device that held the key (any time) can read what was written while it did.

## 7. What's missing, and for whom

For the real move, each of these must exist; the plan above is written for them.

1. **Installing the Worker onto an existing bucket** (ServerApp, with UploadWindow for the Worker glue). Today
   `crates/pile-server-worker/src/deploy/mod.rs` always creates a new `pile-poc-*` bucket (`CreateBucket`, `:290`), its
   guard refuses any other name (`deploy/guard.rs`: it names `pile-j0urnal1` as out of reach, as it should for agents),
   and `cloudflare.rs` has no install. Needed: bind a bucket that exists, after checking it holds a pile
   (`holds_pile`), with no bucket created, no lock rule changed (the three Indefinite rules kept), the setup code as the
   `PILE_SETUP` secret, a `workers.dev` address, and an undo that removes only the Worker.
2. **`pile sync server move`** and Settings → Sync → Move to pile's server (ServerApp). Today `setup` refuses on a
   device that already syncs and asks for the words. Needed, from §3.2: the key taken from the device's bucket
   connection (no words typed); refuse unless the server holds this pile and the key opens it and `check_store` passes;
   the bucket connection kept beside the server one, so going back is one step (`move --back`) and the token keeps
   working until §3.6; say that the first sync sent nothing; never sync through both at once (the app syncs only
   through what the Keychain item says: ServerApp's `Connection::store()` already picks one).
3. **The iPhone's QR join** in `crates/pile-ios` (ServerApp: being built): scan, compare the six digits, take the
   sealed key, keep the connection on the phone only; then a first full pull.
4. **Deleting the old tokens** (ServerApp): no CLI does it; Settings' Remove and Clean up do, one by one, with a
   consent that has `account-api-tokens.write` (`cloudflare.rs`, `DELETE /accounts/{id}/tokens/{id}`). Needed: one
   "finish the move" step that deletes the Mac's own token and every token in its `invites`, then checks each is
   refused, offered only once every device is on the server.
5. **The kit line** with the server's address (`sync-server.md` §6.3).
6. **The server and writing straight to the bucket** (UploadWindow): devices on the server miss writing that didn't go
   through it until something does (the new test shows it). Either the move and going back are always all devices at
   once (the plan), or the server notices bucket changes it didn't make.
7. **A pile at another path** (pile-core / pile-sync; not ServerApp's): (a) sync publishes a page only when its
   history's last `save` names a path inside the pile (`crates/pile-sync/src/lib.rs`, `examine`, `relative`), and
   `save` records hold absolute paths, so a pile moved or restored to another folder publishes nothing of a page until
   it's saved there again; (b) with the original still in place, every page of the copy reads as a Finder duplicate
   (`crates/pile-core/src/doc.rs`, `is_copy`) and starts a new path-keyed history. Both are why the rehearsal on a copy
   reached 51 pages, and why the plan restores the copy to the same path. Worth fixing before anyone moves a pile
   between Macs with different home folders.
8. **`pile sync connect` refuses `file://`** though links take it (minor; rehearsals used a link).

## 8. Order of the day

1. Quit pile on the Mac. §2, steps 1–5 (ten minutes).
2. §3.1 install; §3.2 move; §3.3 check: **stop here unless both comparisons say none** (go back, §5).
3. §3.4 the iPhone; §3.5 converge and compare.
4. A day of ordinary use on both.
5. `pile check` once more against the before fingerprint (differences now are only the day's writing: segments grown
   or new, none changed or missing); then §3.6, the tokens.
6. Keep `~/Backups/journal-2026-10-30` and the four JSON files until you've decided you'll never want them.
