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
- **Built and rehearsed** (§9, §10): installing the Worker onto the bucket as it is, `pile sync server move`
  (`--rollback`, `--finish`), checked on a copy of the journal (§10 A) and on a real `pile-poc-*` bucket (§10 B).
  **Rehearsal B found two server bugs**: the Durable Object panicked on join (fixed, rerun clean), and a device
  rejoining with a writer id the server knows can't publish (being fixed). Its three unknowns are confirmed (§10 B).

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

All of it is `pile sync server move` (or Settings → Move to pile's server), which prints six steps as it goes
(`crates/pile-sync/src/moving.rs`, `prepare`), then the checks between steps (§9 has the commands).

1. **The bucket holds this pile, and the Mac's key opens it** (`holds_pile`, `opens_pile` through the bucket
   connection; reads only).
2. **pile's server in front of `pile-j0urnal1`.** Left blank at the code prompt, the move signs in to Cloudflare
   (one consent: `account-settings.read workers-scripts.admin`, nothing of R2; Workers Editor can't create a Worker,
   so the client must have Workers Admin ticked, sync-server.md "OAuth client") and `Session::install_server_onto`
   uploads a Worker `pile-<8>` bound to the bucket **as it is**: no bucket made, no lock rule read or changed (the
   three Indefinite rules on `c/`, `o/`, `j/` stay), nothing in the bucket written by the install. A Worker the move
   put up is taken back (alone) if any later step fails. With a setup code instead (a server already there), nothing
   is installed.
3. **The Mac joins the server** with a new device key and the pile's key it holds (no words typed). Written:
   `s/i/<id>.json` (the setup invite) and `s/i/<id>.claim.json`.
4. **Through the server, the same pile**: it's there, the key opens it, writing works (`check_store`), and a probe
   written through the server shows up in the bucket read straight with the old key, so it is *this* bucket.
5. **The switch**: the Mac's Keychain item becomes the server connection, with the bucket connection kept beside
   (`Connection::moving`, never put in a link). The old token keeps working.
6. **A first sync through the server**, which says what it sent: it must say *sent nothing* (the sync state is named
   by the key, not the bucket). The first time the Mac publishes something new, the server binds its manifest prefix
   to it (`s/b/<device>.json`); nothing before changes.

Then, before anything else, the two comparisons of §9 (pages and histories; the bucket list). Then **the iPhone
joins**: `pile sync server invite iPhone` on the Mac, scan on the iPhone, compare the six digits, the key handed over
sealed (`s/i/<id>.json`, `.claim.json`, `.confirm.json`); it pulls the whole pile and, once it publishes,
`s/b/<iphone>.json`. **Converge and compare** (Mac, iPhone, Mac; then `pile check` on the Mac against before).

**Finishing, last** (`pile sync server move --finish`, after a day of use): refused while any device the bucket knows
hasn't published through the server (its prefix bound in `s/b/`, read straight from the bucket). It lists the
tokens pile made for the bucket (the Mac's own `pile · <Mac> · <date> · <id>`, those of devices it added, any left by
an unfinished add), asks, then with one consent (`account-api-tokens.write`) deletes them, the Mac's own last; checks
Cloudflare lists none; and checks the bucket refuses the old key, waiting up to a minute (`REFUSED_WITHIN`). Keys pile
didn't make are never touched; a key entered by hand deletes nothing. After it, no bucket key exists on any device.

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

One more thing the test found: **a device on the server didn't see writing that went straight to the bucket until
something passed through the server** (the server answered listings from what went through it). Fixed since
(§7, item 6): the server looks at the bucket's `m/` itself, at most once a minute, when a listing would otherwise
say "nothing new", so devices on the bucket and on the server at once converge with nothing else changing, a
server device within a minute plus its next look for news. The test now ends that way.

## 5. Going back, at each step

| After | If | Do | Restores | Takes |
|---|---|---|---|---|
| §2 (any) | anything | nothing to undo: only copies and lists were made | — | — |
| move stopped at steps 1–4 | it says STOPPED | nothing: the Mac is still on its bucket, and a Worker the move put up was taken back (`sync_move.rs`, stopped at 2, 3, 4) | — | — |
| move done (step 5 or 6) | a comparison differs, step 6 sent anything, sync fails | quit pile; `pile sync server move --rollback`: the bucket connection back in place (the server's kept beside), then a sync through it, which sends nothing (rehearsed, §10) | the Mac syncing straight to the bucket with its token, as before | seconds |
| rolled back | you want to try again | `pile sync server move` again: no code, no consent (step 2 and 3 "not needed") | moved again | seconds |
| rolled back for good | the Worker should go | delete the Worker `pile-<8>` in the dashboard: nothing of the pile is in it | the bucket as it was, plus the server's notes in `s/` | minutes |
| iPhone joined | the iPhone diverges or misbehaves | `pile sync server remove iPhone` on the Mac and delete the app's data on the iPhone; the Mac is untouched. Going back to the bucket from here means the iPhone too, which never had a token: stay on the server (fix forward), or give it one (Add a device) and move both back together | the Mac and the bucket as they were | minutes |
| any | a page or history on the Mac is wrong | quit pile; `mv ~/Projects/journal ~/Projects/journal.wrong`; `ditto ~/Backups/journal-2026-10-30 ~/Projects/journal` (the **same path**: §7, item 7); `pile check` compared with the before fingerprint: no differences | the folder exactly as it was before the move, histories included | seconds |
| any | the bucket is wrong | compare `pile check --bucket` lists: nothing pile keeps can have gone or changed (the lock, the gateway); the dated copy holds every history this Mac wrote | — | — |
| `--finish` done | you want the bucket connection back | a new token for the Mac (Settings → sign in with Cloudflare, or a key made in the dashboard: Another S3 bucket…), with the same words; `--rollback` no longer applies | the bucket connection | minutes |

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
6. **The server and writing straight to the bucket** (DirectWrites): **built.** A listing of `m/` that would answer
   304 has the control plane list `m/` and compare names and ETags with what it knows, once `BUCKET_CHECK` (60 s)
   has passed since its last look (`crates/pile-server/src/control.rs`, `looks`, `LocalControl::look`); any
   difference moves the generation (that listing answers in full) and rings the other devices (`by: "bucket"`). A
   new Durable Object instance lists `m/` as it loads. No client change. Cost: at most one R2 listing a pile a
   minute, only while devices look (in the Durable Object: none of the Worker's CPU). Checked by `specs/server.qnt`
   (S4 with a device writing straight to the bucket; the design before must fail), its replays, Verus (C1, C2,
   G7), and the tests (`rules.rs`; `tests/server.rs`,
   `a_device_on_the_bucket_and_one_on_the_server_converge_with_nothing_else_changing`). Mixing devices on each is
   no longer a hazard; the plan's all-at-once order still costs nothing.
7. **A pile at another path** (pile-core / pile-sync; not ServerApp's): (a) sync publishes a page only when its
   history's last `save` names a path inside the pile (`crates/pile-sync/src/lib.rs`, `examine`, `relative`), and
   `save` records hold absolute paths, so a pile moved or restored to another folder publishes nothing of a page until
   it's saved there again; (b) with the original still in place, every page of the copy reads as a Finder duplicate
   (`crates/pile-core/src/doc.rs`, `is_copy`) and starts a new path-keyed history. Both are why the rehearsal on a copy
   reached 51 pages, and why the plan restores the copy to the same path. Worth fixing before anyone moves a pile
   between Macs with different home folders.
8. **`pile sync connect` refuses `file://`** though links take it (minor; rehearsals used a link).

## 8. Order of the day

1. Quit pile on the Mac (and keep it quit until the end of step 3). §2, steps 1–5 (ten minutes).
2. `pile sync server move`, blank code, one consent. **Stop unless step 6 says "sent nothing"**, then the two
   comparisons of §9: **stop unless both say no differences** (pages and histories; every object unchanged, only `s/`
   new). Going back: `--rollback` (§5).
3. With a pile build that carries the Durable Object fix (§10 B): `pile sync server invite iPhone`, the six digits,
   converge (Mac, iPhone, Mac), `pile check` on the Mac against before.
4. A day of ordinary use on both.
5. `pile check` once more against the before fingerprint (differences now are only the day's writing: segments grown
   or new, none changed or missing); then `pile sync server move --finish` (one consent); `pile sync server status`
   shows no "moving" line; `pile sync server kit`, the new kit line on paper.
6. Keep `~/Backups/journal-2026-10-30` and the four JSON files until you've decided you'll never want them.

## 9. Built (2026-10-31): the commands Sahil runs, and the checks between them

§7 items 1, 2, 4, 5 and 8 are built (`crates/pile-sync/src/moving.rs`; `pile sync server move`; Settings → Move to
pile's server); item 6 is DirectWrites'; item 7 stays a known limit (the plan restores to the same path, §5).

- **Onto the bucket as it is** (`Session::install_server_onto`, consent `account-settings.read workers-scripts.admin`,
  nothing of R2): a Worker `pile-<8>` (never the bucket's name) bound to the bucket; no bucket made, no lock read or
  changed, nothing in the bucket written by the install. A failure removes the Worker alone. Updating reads the
  bucket the Worker is bound to from its settings (it no longer assumes the Worker's own name).
- **The move** (`moving::prepare`, then the switch and a first sync): 1 the bucket holds this pile and the key opens
  it; 2 the server put up (or a setup code / an invite from a device already on it); 3 this device registered with a
  new device key and the key it has (an invite's handed-over key must be the same); 4 through the server, the pile is
  there, opens, takes writing (`check_store`), and a probe written through it shows up in the bucket read straight
  (so it is *this* bucket); 5 the switch: the bucket connection kept beside (`Connection::moving`, never in a link);
  6 a first sync, which says what it sent. Any failure before 5 leaves the device on its bucket and takes back a
  Worker the move put up.
- **Going back / moving again**: `--rollback` puts the bucket connection back and keeps the server's beside;
  `move` again needs no code.
- **Finishing** (`--finish`): refused while any device the bucket knows hasn't published through the server (its
  manifest prefix bound in `s/b/`, read straight from the bucket); lists the keys (the device's own, those of devices
  it added, any left by an unfinished add), asks, then with one consent (`account-api-tokens.write`) deletes them,
  its own last, checks Cloudflare lists none, and that the bucket refuses the old key. Keys pile didn't make are
  never touched; a key entered by hand deletes nothing.
- **Recovery kit**: a server pile's kit names the server and its bucket and account; `pile sync server recover`
  gets a fresh setup code from the Worker (`Session::fresh_setup`) and joins with the words. `pile sync connect`
  takes `file:///…`.

The sequence (pile quit on the Mac throughout; `pile` is the CLI):

```text
# §2 safety nets, as above: git commit; ditto to ~/Backups/journal-2026-10-30; then
pile check ~/Projects/journal --out ~/Backups/before.json        # 0 changed / earlier / unreadable / not pushed
pile check --bucket --out ~/Backups/bucket.before.json
pile sync kit                                                    # words on paper, if not yet
pile sync server move            # blank at the code prompt: install onto pile-j0urnal1 (one consent); prints steps 1–6
                                 # STOP unless step 6 says "sent nothing"
pile check ~/Projects/journal --out ~/Backups/after-move.json
pile check --compare ~/Backups/before.json ~/Backups/after-move.json          # must say: no differences in pages or histories
pile check --bucket --out ~/Backups/bucket.after-move.json                     # through the old key, still kept
pile check --compare ~/Backups/bucket.before.json ~/Backups/bucket.after-move.json   # every object unchanged; only s/ new
pile sync server status          # "moving: the bucket pile-j0urnal1 is kept beside…"
# anything wrong: pile sync server move --rollback   (then pile sync now; the same key, sends nothing)
pile sync server invite iPhone   # §3.4, compare the six digits; then converge (§3.5) and compare again
# a day of use; pile check against before.json once more
pile sync server move --finish   # lists pile · Mac · … and any added device's key; y; one consent; checks they're gone
pile sync server status          # no "moving" line: no bucket key on this device
pile sync server kit             # new kit line: the server, its bucket and account
```

**Tests** (all on stand-ins, no Cloudflare): `crates/pile-sync/tests/moving.rs` (3: the whole move, back and again,
bucket unchanged but `s/`; a stop at steps 1, 3, 4 (other pile; a copy of the bucket) leaving everything as it was;
finishing waits for a bucket device until it publishes through the server); `cloudflare::tests` (3: onto binds as
is and makes/locks nothing, update and fresh setup keep the bucket; a failed onto removes the Worker only; finishing
deletes only pile's keys, the device's own last); `crates/pile/tests/sync_move.rs` (2: Settings' Move… end to end with
`pile check` before/after showing no differences, Go back, Move again, Finish deleting only pile's keys; a move
stopped at steps 2, 3, 4 leaves the Mac on its bucket and takes the Worker back).

**Tests run 2026-10-31:** `cargo test -p pile` all pass (sync_server, sync_move, recovery_kit and the rest); clippy
for `pile-ios` (`aarch64-apple-ios-sim`) and `pile-server-worker` (`wasm32-unknown-unknown`) clean after one
needless borrow in `pile-sync/src/lib.rs`.

## 10. Rehearsals (2026-10-31)

Each stand-in device had its own `HOME` (its own writer id; `Library/Keychains` linked to the login keychain) and
its own Keychain account `pile-rehearsal-*`, forgotten at the end. Every `pile` ran under `sandbox-exec` with
`(deny file-read* file-write* (subpath "~/Projects/journal"))`: the journal could only be read by the
one `pile check` of step 0, outside the sandbox. Its bucket and Keychain items were never named.

### A. A copy of the journal, on a folder bucket and the native server

**Placing the copy.** A copy at another path publishes nothing (§7, item 7): its histories' last `save` names
`~/Projects/journal/…`. The first attempt confirmed it (a first push of the bare copy sent nothing). So the
copy was made *the journal at its new path* the way pile's own mover does it: one `move` record per page, from the
journal's path to the copy's, in the Mac writer's history (`DocLog::moved`, a throwaway example, 666 pages). The
sandbox also made the original unreadable, so no page read as a Finder duplicate. Pages unchanged; each history one
record longer. The Mac stand-in wrote as the journal's writer `01M57S0CPB7S9GMDHX4VZ7REX7`.

| Step | Result |
|---|---|
| 0. `cp -Rp` (4.2 s); original vs copy | 745 files, 787 histories, 1,004 segments: **No differences in pages or histories** |
| Placing | 666 moves recorded; compare: 666 histories grown, pages unchanged |
| "Today": `pile sync connect` (`file://` folder, new key), `pile sync now` | sent 1,539 chunks in 34.7 s; bucket 2,141 objects; again: sent 0 |
| Before | `pile check`: 666 the same, 0 earlier / changed / unreadable, 0 not in last push; `--bucket`: 2,141 objects |
| `pile-server --folder <bucket>`, `pile sync server move` with its setup code | 1/6 done; 2/6 not needed; 3/6 done; 4/6 "the same pile, and what it writes lands in the bucket"; 5/6 kept beside; **6/6 "sent nothing"**; 0.5 s |
| Compare before / after | **No differences in pages or histories** (connection lines only); bucket: **every object unchanged**, 2 new under `s/i/` |
| iPhone stand-in: `invite` / `join` | both showed `716 089`; joined in 0.4 s; first pull 27.2 s, made 661 pages; Mac, iPhone, Mac: sent 0 each |
| Compare Mac / iPhone | all 661 pages byte-identical and every Mac history of them present on the iPhone; the differences are what sync doesn't carry: 78 images and `.gitignore` (no asset sync), **5 empty (0-byte) day pages** not made on the iPhone, 102 Mac histories of pages no longer in the folder and 19 from before log v2 (moved under the writer when each page next opens), 105 snapshot objects of those |
| Compare Mac before / Mac converged | **No differences in pages or histories** |
| `--rollback`, `pile sync now`, `move` again | back: sent 0; move again: 2/6 and 3/6 not needed, 6/6 sent nothing; compare: no differences; bucket: every object unchanged (+1 `m/`, +1 `s/b/`, +8 `s/i/`) |
| `--finish` | "the key was entered by hand: … deletes nothing"; finished, 0 deleted; `status` has no "moving" line; Mac and iPhone sync, sent 0 |

The finish step's Cloudflare side (deleting minted keys, own last, checking them refused) can't be pointed at a stand-in
from the CLI; it's covered by `cloudflare::tests` and `sync_move.rs` against the fake API, and by B on the real one.

### B. A scratch pile on a real `pile-poc-*` bucket and Worker

The 2,000-page pile `check::tests::two_thousand_pages` makes (`PILE_CHECK_PILE=…`), on the bucket `deploy -- bucket`
made (`pile-poc-ioqkpugg`), connected by hand (`pile sync connect`, the account id, keys derived from the POC token).

| Step | Result |
|---|---|
| First push straight to R2 | sent 4,000 chunks in 456 s; bucket 6,002 objects; again: sent 0 |
| `deploy -- onto pile-poc-ioqkpugg` | Worker up in 9–14 s (wasm 1.39 MB, 390 KB gzipped), nothing written in the bucket |
| `pile sync server move` with its setup code | 1/6–5/6 done (2/6 not needed), **6/6 "sent nothing"**; 17.7 s |
| Compare before / after; bucket lists | **No differences in pages or histories**; **every object unchanged**, 2 new under `s/i/` |
| iPhone stand-in invite / join, first try | **failed 3/3**: the Durable Object panicked (`range end index 2 out of range for slice of length 0`) right after `POST /v1/join`, then "blockConcurrencyWhile() waited for too long … reset"; the Mac's invite ended "the device list didn't answer". Cause (DirectWrites): two DO requests storing nonces at once (`keep_nonces`, committed code); the join was the first request to overlap another (the Mac polling the invite). Fixed: `Inner::keep` runs one at a time; regression test `pile-server-worker/tests/workerd.rs` (Miniflare, 64 concurrent requests) |
| After the fix: Worker taken back, `onto` again, Mac reconnected with its words, moved again | 6/6 sent nothing (22.6 s); compare: no differences; bucket: every object unchanged, 2 new `s/i/`. The new Worker read the old one's device list from `s/` (3 devices listed) |
| invite / join | both showed `275 150`; joined in 8 s; **first pull 686 s** for 2,000 pages; Mac, iPhone, Mac: sent 0 |
| Compare Mac / iPhone; Mac before / converged | **No differences in pages or histories**, both |
| `--rollback`, `pile sync now` | back, sent 0 |

**Through pile's own OAuth client** (Sahil's consents; the POC token can't make or delete tokens, `/user/tokens*`
answers 9109, and isn't given more since it's on the main account). A throwaway example minted a token
`pile-poc-rehearsal-<time>` for the bucket alone (`account-api-tokens.write workers-r2.write`) and made it the
scratch Mac's key, as the app's own devices have; then `pile sync server move` with a blank code ran the app's own
`install_server_onto`, naming the Worker `pile-poc-<8>` since the bucket is a POC one (`new_worker_name`).

| Step | Result |
|---|---|
| Mint, sync with the minted key | `pile-poc-rehearsal-1793444465`; sent 0 |
| Install, run 1 (`account-settings.read workers-scripts.edit`) | **STOPPED at 2/6**: subdomain read and script list fine, then HTTP 403 "No access to the specified resource. (0)" on the upload (`PUT …/workers/scripts/{name}`) and on taking it back (`DELETE`); nothing was created (`deploy -- status`: no `pile-poc-ogx45s4m`); the Mac stayed on its bucket. Cause, from Cloudflare's roles page: Workers Editor "Cannot create or delete Workers". Fixed (1a15274): setup and a move onto a bucket ask `workers-scripts.admin` (`SERVER_SCOPES`, `ONTO_SCOPES`), update keeps Editor; every refusal names its method and path; a stand-in that refuses what a consent doesn't cover guards it (`cloudflare::tests`). Sahil ticked Workers Admin on the OAuth client |
| Install, run 2 (`account-settings.read workers-scripts.admin`) | `pile-poc-9yk394q6` up; **6/6 "sent nothing"**; compare before / after: **no differences in pages or histories**; bucket: every object unchanged, 2 new under `s/i/` |
| iPhone stand-in invite / join | both showed `650 036`; joined in 10.7 s; **first pull 487 s** for 2,000 pages; Mac, iPhone, Mac: sent 0 |
| Compare Mac / iPhone; Mac before / converged | **No differences in pages or histories**, both |
| `--finish` | listed only `pile-poc-rehearsal-1793444465` (this device's); one consent (`account-api-tokens.write`); "Finished: 1 deleted"; Cloudflare lists none; its own check that the bucket refuses the key passed; then sent 0 through the server |
| Probe with the deleted key (`pile check --bucket`, one listing about every 8 s) | taken at +13.9, +23.2 and +31.3 s after `--finish` started (the consent in the browser included); **refused at +39.1 s**, and from then on. `--finish` itself ended at +40.5 s, after deleting, checking Cloudflare's list and its own refusal check, so the refusal came at most about 39 s after the deletion, and within one probe (7.8 s) of the last time the key was taken. Run notes put the deletion about 16 s before the refusal; the probe alone can't place it closer |

**The three unknowns: all confirmed.**

- *Reading a Worker's settings finds its bucket*: `GET …/workers/scripts/pile-poc-5oxzhp3h/settings` lists `BUCKET` →
  `pile-poc-ioqkpugg` (the call `bound_bucket` makes for update and fresh setup).
- *Binding a bucket needs no R2 permission*: run 2's consent had nothing of R2 and bound the bucket; what it did need
  was Workers **Admin**, not Editor (run 1).
- *A deleted token is refused within a minute*: refused by 39 s after `--finish` started, consent and deletion
  included (about 16 s after the deletion by the run's notes); `--finish` waits up to 60 s for it (`REFUSED_WITHIN`)
  and its own check passed.

**Rejoining with a writer id the server already knows fails.** The first join after run 2 reused the earlier phone
stand-in's writer (same install, a new device on the server): its sync failed with "writing
m/37fe…/000000000002: another device publishes under this prefix (forbidden)", and since the push fails first it
pulled nothing. The bucket's `s/b/` note binding that prefix to the old device outlives the device and the Worker.
It bites an install that rejoins after being removed or after forgetting its connection; not the first move (the
iPhone has never synced). DirectWrites is fixing it. A fresh writer (new `HOME`) joined as above.

Everything was undone after: `deploy -- undo` of each Worker and of the bucket, the `pile-rehearsal-*` Keychain items
deleted, `~/pile-rehearsal` removed; `deploy -- status` shows no `pile-poc-*` Worker or bucket. The throwaway example
and the token call it used (`Session::rekey`) are removed; `new_worker_name`'s `pile-poc-<8>` stays.

### What's still risky for the real move

1. **The Worker's invite/join**: broke in B (the Durable Object panic), fixed, passed after on two Workers; the
   install uploads the bundle pile carries, so build pile after the fix, and rehearse again after any change to
   `doorbell.rs`.
2. **Rejoining** with a known writer id fails until DirectWrites' fix lands (above). On the day, if the iPhone's
   join has to be redone, remove the half-joined device first and expect this until the fix.
3. **A first pull through the Worker is slow**: 2,000 pages in 487–686 s, against 72–88 s from the native server and
   27 s for the journal copy's 661 pages from it. Where it went (`pile-sync/tests/worker_pull.rs`, from this Mac): a
   read through the Worker takes 0.4–0.8 s (Worker alone 0.15 s, its Durable Object 0.03 s, R2 the rest), and reads
   don't slow each other up to 64 at once (8: 10.6 a second; 32: 61; 64: 98); the pull had 8 in flight, each
   document's reads one after another, and ureq kept 3 connections, so most reads paid two handshakes more. Since
   2026-10-31 a pull keeps 32 reads in flight and a connection each, takes the pages written most recently first in
   waves (32, then up to 512), lands each wave before the next, and tells today's window as soon as its page lands:
   300 pages through a fresh Worker in 42 s (907 requests), today's page in its window after 9.5 s. Locally the rest is
   disk: about 15 `F_FULLFSYNC` a page landed (661 pages: 23 s from the native server, 28 s at +480 ms a read). Writing
   in today's page meanwhile is fine and merges (`pile-sync/tests/first_pull.rs`).
4. **Empty pages don't reach the other device**: the 5 empty day pages in the journal stayed on the Mac. Nothing is
   lost (they're empty and the Mac keeps them), but the iPhone won't list them.
5. **What sync doesn't carry**: 78 images and `.gitignore` (no asset sync), histories of pages no longer in the
   folder, and 19 histories from before log v2 until each page next opens on the Mac. All stay on the Mac and in the
   dated copy.
6. **Keychain prompts**: a newly built `pile` asks before reading an item an older build saved. On the day, use one
   build from §2 to the end, or expect the prompt (Always Allow).
7. **Item 7** (a pile at another path) is untouched by the move but bites any restore to another folder: restore to
   the same path.
