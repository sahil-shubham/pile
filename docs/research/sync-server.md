# pile's own server ("the Worker"): a plan

Research and plan, 2026-10-29, for Sahil; the proof of concept built since is in the next section. Every price and limit links to the page it came from, read
today; repo facts carry a `file:line`; `[INFERENCE]` marks what I reasoned or estimated but didn't verify. It builds on
`docs/PLAN-sync.md` (*Devices*, *Recovery kit*, *Sync 5, hardened*), `docs/research/sync-release.md` §2.3 row 6 and §3.4
(where this idea first appeared), `docs/research/sync-offering.md` (the hosted service and shares) and
`docs/research/recovery-kit.md`.

## The proof of concept, built (2026-10-29, later)

Everything below §0 is still the plan; this section says what now exists, what changed from the plan while building
it, what it costs, and what's left for a real Cloudflare account. Sahil's decisions used: Rust (one core, two
builds), bytes through the server, updates by consent each time, recovery by words plus a Cloudflare sign-in (the
48-hour words-only path isn't built), any device may remove another (recorded, every device told), the server never
holds the key, the bucket format unchanged, S3 and folder paths untouched.

### What's built

| Crate | What | Tests |
|---|---|---|
| `crates/pile-protocol` | No I/O, builds for wasm32. Device keys (Ed25519, id = SHA-256 of the key, 16 bytes); request signing; the replay window; invites (`pile:j1.<base64url>`) and the six-digit comparison code both devices show; HPKE (RFC 9180, X25519/HKDF-SHA256/ChaCha20-Poly1305, base and PSK); the sealed key hand-over; the bucket's name rules; the API's JSON; a terminal QR code (`qr` feature, `qrcodegen`) | 23: RFC 8032 and RFC 9180 A.2.1/A.2.2 vectors, a signing vector cross-checked with Node's `crypto.sign` and `shasum`, a pinned invite code |
| `crates/pile-server` | The rules, against three traits: `Bucket` (get, put-if-absent with the signed SHA-256, list, delete), `Bell`, `Control`. `Registry` (devices, invites, removals, prefix bindings, nonces, manifest generation) kept as write-once notes in `s/`; `LocalControl` (with the manifest changes begun and not finished, and its throttled look at the bucket's `m/` for writing that went straight there); `Gateway` (routes, signatures, name rules, bucket ops); an in-memory bucket | 17 (`tests/rules.rs`: every name rule allowed and refused; invites expired, used, raced, guessed to death; only the inviter confirms; removal at once, told, hung up, can't rejoin as itself; replay and stale; 304 listings; manifests written or removed straight in the bucket listed once a look is due, and the server's own changes never moving the generation twice; paging; a manifest change whose end was lost; one still on its way past the grace or a fresh instance, and one never landing, finished only once the bucket shows it; the cursor never naming `s/`; a fresh control plane taking the bucket's notes over its copy) |
| `crates/pile-server-native` | `pile-server --folder <dir> \| --s3 [--listen] [--url] [--setup] [--setup-file]`: axum over a folder (streamed, hashed, `link` into place) or S3 (spooled and checked, then `If-None-Match: *`; a bucket that overwrites is refused at start), the doorbell as in-process WebSockets, counters for every request and bucket operation, faults a test can cause inside it (an answer dropped after the write, a doorbell held after its check); makes a setup code (an hour) when it has no device, shown only on a terminal | 4 (the write-once check; the setup code kept out of a non-terminal's output, in a 0600 file), and through pile-sync's tests |
| `crates/pile-sync/src/server.rs` | `ServerStore` (the `Store` trait over the server, so `Sync` runs unchanged; signs with server time; keeps the `m/` listing between syncs; follows no redirect), `Doorbell` (WebSocket thread asleep until its next 30 s ping, stopped by shutting its socket; reconnects, from a second again only after a connection that stayed up 30 s; `next`: 5 min with it, 30 s from the moment it drops without), `ServerConnection` (Keychain, `quest.pile.sync.server`, beside the bucket connection) | 3 unit, `tests/server.rs` (15), `simulation.rs` (the seeded three-device run, now also through the server), `budget.rs` |
| `crates/pile/src/sync_server.rs` | `pile sync server setup \| invite <device> [--has-key] \| join \| devices \| remove <device> \| kit \| now \| watch \| status \| forget`; the invite prints its QR code, and both sides show the comparison code before the key goes | smoke-run by hand against `pile-server` (setup, now, status, devices, forget) |
| `crates/pile-server-worker` | The Worker build: `Gateway` over an R2 binding (`put` with `onlyIf: If-None-Match: *` and the signed `sha256`; bodies streamed as JS streams, never copied into wasm), a Durable Object (SQLite class) holding `LocalControl` and the hibernating doorbell (`accept_websocket_with_tags`, never `accept()`), its registry copied note by note into DO storage and reconciled with the bucket's `s/` on each new instance. Panics reset the wasm instance (worker-build's reset-state shim, no nightly). 1,285,624 bytes of wasm after bindgen, **368,426 gzipped** (the `phase0` build 1,304,559 / 374,093). The bundle is built without wrangler, Node or esbuild (cargo → `wasm-bindgen-cli-support` → worker-build's shim, uploaded as separate modules); the deploy tool talks to the REST API through one guarded client. A `phase0` feature adds bypass and race routes for the checks below. Run once locally in miniflare/workerd (outside the repo, deleted after): setup, invite, travel, race, a checksum refusal, a 32 MiB write in 1.1 s, the doorbell 8 ms after 12 s idle, removal, the DO waking from its copy and from the bucket alone | 10 (stand-in Cloudflare: every guard refuses with zero requests sent; deploy, undo after each failed step, cleanup, no deploy over a Worker or phase 0 in front of devices, the lock read; the real bundle's modules) |

Proven locally, without Cloudflare (`cargo test -p pile-sync --test server --test simulation --test budget`): two and
three devices sync through `pile-server` over a temp folder (`common::travels_between`, three devices writing one page,
and the twelve-seed simulation with cuts, lost answers, restarts, a cloned device and an older build, each device with
its own key); the bucket holds nothing readable, and still opens straight as a folder (`FolderStore`) with the
words' key; invites expired, used, raced (two phones at once: one wins) and guessed (five wrong proofs kill it) are
refused, and one whose comparison code the person doesn't confirm hands nothing over; a removed device is refused on
its very next request and its doorbell is told and closed, even when the removal lands while the doorbell is opening;
a request sent twice is refused; the doorbell wakes the other device in well under a second, and not the one that
wrote; a write the server made and then dropped before answering (the request cut inside the server, after the
bucket took it) converges, and a manifest dropped so is listed at once and rung after the grace; a server that goes
away and comes back on the same address loses nothing and the doorbell finds it.

### What changed from the plan while building it

- **The body is signed** (§4.2 said it needn't be): `Pile-Content-SHA256` is in the signature, and the Worker hands
  it to R2's `put(…, {sha256})`, which refuses bytes that don't match, so a 32 MiB write still costs the Worker no
  hashing. The native server hashes as it streams. Headers: `Pile-Key`, `Pile-Time`, `Pile-Nonce`,
  `Pile-Content-SHA256`, `Pile-Signature` over `pile-request-1\nMETHOD\ntarget\ntime\nnonce\nsha256`.
- **Replays are refused, not only harmless**: ±120 s (not 5 minutes), signed with the server's clock (every answer
  carries `Pile-Time`; a stale request is sent again once at it, so device clocks needn't be right), and each
  device's nonces remembered for the window. Two exceptions came later (below, "Slow uploads and the wake floor"): a
  write of a name written once and never removed keeps no nonce and is taken as old as its upload could take, and the
  Durable Object stores the nonces it keeps, so a woken object refuses what the instances before it took and needs no
  floor of its start.
- **The QR code has no one-time key**: HPKE's PSK mode, the PSK derived from the invite's secret, does what the
  inviting device's one-time X25519 key would (the joining device knows the key came from the device that showed the
  code, not from the server), and frees 32 bytes. A code is 8 + base64url(33 + address) characters: Sahil's style of
  address makes 104; the longest address that still fits a version 8-M QR code (152) is 75 bytes.
- **Two proofs per join, and a code for the person**: the server keeps only a verifier derived from the secret and
  checks a join proof with it (five wrong ones end the invite); the inviting device checks a second proof the server
  can't make, then both devices show six digits (`invite::compare_code`, SHA-256 of `pile compare 1` and the join's
  transcript: the invite, the joining key, its one-time key) and the person says they match before anything is handed
  over. That catches the one thing the proofs can't: someone else who saw the QR code and joined first. Every invite
  but the setup code waits for the inviting device's confirmation, a "has the key" one too.
- **A device's manifest prefix is bound at its first manifest**, not at joining (a joining device has no key yet, and
  the prefix is a keyed hash), and no other active device's can be taken.
- **On Cloudflare the device list lives in the Durable Object**, one per pile, that the Worker asks once per request
  (the signature is checked in the Worker first, so junk costs it nothing): that's what makes removal and replay
  refusal exact across Worker isolates. The DO keeps a copy of the `s/` notes in its own storage, and on each new
  instance takes the bucket's `s/` as the truth (one R2 listing, reading only the notes its copy lacks).

### Fixed after review

Two reviews of the proof of concept found these, and the formal-methods pilots one more (`docs/research/formal/`);
each fix has a test that fails without it.

- **A manifest change whose end was lost** (the Worker out of time, the Durable Object not answering, a native
  client hanging up between the bucket's write and the generation's bump, which axum takes as dropping the request)
  used to leave every other device's listing answering 304 for that write. Now a change under `m/` is begun with the
  control plane before the bucket is touched (`Control::manifest_begin`, stored by the DO before it answers; if it
  can't be, the request fails first) and finished after, whatever the bucket said (`manifests_changed`; a 412 or an
  error finishes it too, without ringing). While any change is pending, no listing of `m/` answers 304; one pending
  longer than `PENDING_GRACE` (30 s) is finished by the next request the control plane sees once the bucket shows it
  done (below), as if its end had come (the generation moves on, the others are rung). Tests: `rules.rs` (a begin
  with no end: no 304, then after the grace a bump and a ring; a refused write still ends its change),
  `tests/server.rs` (the native server dropping an `m/` write's request after the bucket took it: the other device
  lists it at once, and is rung after the grace).
- **A change finished before its write landed** (found by the Lean, Quint, Stateright and FizzBee pilots
  independently; Quint's trace replayed through `itf` and Stateright's `manifest_replay` both showed it on the real
  `Gateway`). The fix above finished a stale change on time alone, assuming its write had landed or never would by
  then. Two routes broke that: an upload slower than the grace (the body streams into the bucket after
  `manifest_begin`), and a fresh DO instance, which finished the stored pending changes at once while the Worker's
  write was still on its way. Another device listing in between kept the new generation without the manifest; the
  write then landed, its end was lost, and that device was told 304 until some other manifest changed. Now a stale
  change is finished only once the bucket shows it done (a write's name there, a removal's gone: one listing of that
  name, `control.rs` `finish_stale`), and asked about again a grace later if it isn't; a fresh instance keeps the
  stored changes pending, with when they began. The generation therefore never moves past a change before a listing
  would show it, whatever the timing; the pilots' other fix (a bucket-write deadline shorter than the grace) was not
  taken, because it still assumes timing: a deadline stops the gateway waiting, not a write the bucket already took,
  and nothing bounds how long a Worker's request lives. The cost is in one case only: a change whose request died
  before the bucket took it stays pending, so listings of `m/` answer in full rather than 304, until it's sent again
  (a device publishes the next number after its last in the bucket, `pile-sync` `push_dirty`, so its next sync sends
  the same name). A removal finished so doesn't ring, as an answered one doesn't. Tests: `rules.rs`
  (`a_manifest_change_still_on_its_way_is_not_finished_before_the_bucket_shows_it`: both routes, the second device
  listing between, failed before; `a_stale_change_waits_for_the_bucket_to_show_it_done`: a removal, and a write that
  never lands). Stateright's `manifest_replay` on the fixed code: the device past the grace now lists the manifest at
  t+41 (it was 304 for good).
- **The bucket is the registry**: a DO instance's copy could miss a note R2 has (a put lost between the two, a reset),
  and a removed device would come back. `LocalControl::load_reconciled` builds the registry from R2's `s/` listing,
  reading only what the copy lacks and dropping what R2 doesn't have (R2 is written first, so that was never
  written). Every DO request now waits until its copy (notes and pending changes) is stored, and fails (503) if it
  can't be. Checked in workerd (miniflare 4, outside the repo): a device removed, its removal's copy deleted from the
  object's storage, the object restarted: still refused, its doorbell doesn't open, and the copy is restored from R2.
- **A removal while a doorbell opens**: natively the doorbell now listens before its check, so a removal landing
  between the two still hangs it up (`tests/server.rs`, with the server holding the doorbell after its check while
  the removal goes through); on the Worker the object checks the device is still active as it takes the socket, with
  nothing awaited in between.
- **Joins spend nothing for nobody**: the join's nonce is taken only once its invite resolves, so made-up invites
  from made-up keys leave nothing in the replay window.
- **`pile-server --s3` checks the bucket writes once** at start (a `probe/` name written twice must be refused the
  second time, then removed) and refuses to start on one that overwrites.
- **Setup codes**: an hour, not 24; made only when the server has no device or with `--setup`; printed (with the QR
  code) only when the output is a terminal, otherwise written to a file only its user can read (`--setup-file`, or
  `<folder>/.pile-setup-code`, which the server never lists or serves), and `--s3` without a terminal needs
  `--setup-file`; never logged. On the Worker the setup verifier is a `secret_text` binding (not shown in the
  dashboard), also an hour.
- **Listings say nothing of `s/`**: the server's notes were filtered out of a page, but a page's `next` could be one
  of their names. The gateway now skips the range itself (a page ending inside `s/` ends at its last other name, and
  one that's all `s/` lists on past it), and a cursor inside `s/` starts past it.
- **Plain `http://`** is taken only to this machine (`localhost`, `127.x`, `[::1]`) or a Tailscale MagicDNS name
  (`*.ts.net`), no longer to any `100.64.0.0/10` address (carrier-grade NAT uses that range too). `ServerStore` follows
  no redirect: a signed request goes only where it was signed for. The server connection is kept as the bucket
  connection is: the login keychain on a Mac, this-device-only on the iPhone.
- **`pile sync server kit`** shows the 24 words of the server connection's key and the server's address, after the
  same question `pile sync kit` asks; `setup` with a new key says to run it and keep the words.
- **`pile sync server watch`** keeps one `ServerStore` and one set of keys across syncs, so the kept `m/` listing makes
  an idle sync touch no bucket; when the doorbell drops, the 30 s fallback starts from the drop
  (`Doorbell::next`), not after the 5 minutes the open doorbell allowed.
- **The doorbell's thread sleeps**: it reads until its next ping is due instead of waking five times a second, and is
  stopped by shutting its socket down (and its reconnect wait by a condition variable). Its backoff starts again from
  a second only after a connection that stayed up 30 s, so a server that takes the socket and drops it isn't asked
  every second.
- **The lost-201 test** now loses the answer inside the native server (a fault that drops the request after the
  bucket write, before the response), not in a client wrapper.
- **The budget counts the doorbell's second DO request** (the socket handed to the object after the check) and both of
  a manifest change's (begun with the check since `/manifest-begin` was folded into `/auth`, finished).
- **Deploy and the Phase 0 suite**: no deploy uploads over a script that's there; the `phase0` build is refused onto a
  bucket that holds devices (`s/` not empty), and `deploy` no longer offers `--phase0` (only the suite deploys it).
  The test client takes only `http://` to exactly `127.0.0.1` or `localhost` with a port (the URL's host, not a
  string prefix); undo asks the bucket itself whether it's there (a lock read can 404 on a bucket with no lock). The
  doorbell check asks the object's instance id (made in its constructor, `GET /phase0/instance`) before the idle (now
  30 s) and after the ring, and records whether the object was evicted (hibernated) in between or stayed in memory.
- **Slow uploads and the wake floor** (`server-cpu.md` §5, fixed 2026-10-30). The server checks a request only once
  its body has arrived, so on a slow uplink a large write was always stale (past 120 s), and any request signed more
  than 2 s before it woke the Durable Object was refused (the woken object knew no nonces, so it took nothing signed
  before its start). Now:
  - a write of a name written once and never removed (`c/`, `o/`, `j/`: `gateway::write_once_window`, proved to be
    exactly those) is taken if signed no more than `SKEW + length ÷ 16 KB/s` before (`replay::write_once_fresh`; a
    32 MiB chunk: 37 minutes), keeps no nonce and meets no floor; sent again, its name is taken (412). The device must
    still be active, so a removal is in force at once. Everything else (manifests, probes, shares, deletes, control
    calls, reads) stays strict;
  - the floor: of the two fixes `server-cpu.md` §5 weighed, the stored nonces were taken. A GRACE as long as the
    network's delays would let a nonce seen just before an eviction be taken again after it: the Quint model's
    `uploadsLargeGrace` brings a removed manifest back that way, and its trace replayed through the real code is
    refused. The object now stores every nonce it keeps (`replay/<time ÷ 10>`, 40 bytes each, with the floor
    `replay/floor`) before it answers, and a new instance takes them back (`Replay::resume`, proved: it refuses exactly
    what the instances before it took, W1 over all of them). Expired spans are let go once past `SKEW`, the floor
    stored past them first. About one storage write per strict request; the write-once writes, the bulk of a sync,
    cost none;
  - `/manifest-begin` is folded into `/auth`: the grant and the pending change are one call to the object, stored
    before it answers, so a manifest write asks the object twice, not three times (about 0.9 ms less, §7 item 3), and a
    refused request begins nothing. The Quint model's `begin` is now that call (S4's checks unchanged).
  Tests: `rules.rs` (a 32 MiB chunk signed 270 s before it arrives lands, and again is 412; the window's edge; a
  replayed manifest write and removal refused; a request signed 30 s before a wake taken, and what the instance before
  took refused, across two wakes; a removed device's slow upload refused), `replay.rs` unit tests, Quint S5 and its
  replays (`server_uploads.rs`).
- **Shares**, built (§7.1): `p/<26 base32>/<file>`, the page `index.html`, its images `<32 hex>.(jpg|png|gif|webp)`,
  the device's `manifest.json`, the `indexable` flag and the server's tombstone `gone` (`names::ShareFile`, nothing else
  under `p/`). A device writes them signed (the page, its manifest and the flag in place; images once; 8 MiB each);
  anyone reads the page and its images unsigned at `/p/<id>/`, never the Durable Object (`gateway::public_op`, proved
  to be only those two kinds of file); `DELETE /v1/shares/<id>` writes the tombstone first, which nothing removes,
  then removes the files, so a share taken down is never served again, even by a write that lands after it (Quint S6,
  replayed). Headers: `X-Robots-Tag: noindex` unless the flag is there, `Cache-Control: no-cache` with an ETag (an
  update or a takedown shows at once; a 304 costs a read), a CSP with no script, `nosniff`, `no-referrer`. Tests:
  `rules.rs`, `pile-sync` `tests/server.rs` (over HTTP through `ServerStore::share_put`, `unshare`, `public_url`).
- **Writing that went straight to the bucket** (found by the migration rehearsal, `migration.md` §4, fixed
  2026-10-31). A device still on a bucket connection (a move half done, or going back) writes and removes manifests
  the generation never hears of, so the server's devices were told 304 until something else passed through it. Now
  a listing of `m/` whose ETag is the generation, with nothing pending, has the control plane list `m/` itself once
  `BUCKET_CHECK` (60 s) has passed since its last look, and compare names and ETags with what it knows: its last
  look's listing, with every change made through it since (a write by the ETag its put was told, a removal; each
  moved the generation as it was learned). A difference moves the generation (that listing answers in full) and
  rings the other devices (`by: "bucket"`); a new instance lists `m/` as it loads, before any device holds its
  epoch's generation. One more change to `finish_stale` came with it: a stale write the bucket doesn't show, with a
  later manifest under its prefix there, is finished (its device writes one after another, so it landed and was
  removed since, straight in the bucket by that device on a bucket connection; left pending it would cost every
  listing its 304 for good, and should it land after all, a look finds it). The options judged:
  - **List `m/` on every listing and compare**: right at once, but every look for news costs an R2 listing again
    (each device's, every 5 minutes or 30 s): what the 304 was for.
  - **A cursor over `m/`** (`startAfter` the last name seen): names aren't written in order across devices
    (`m/<writer>/<n>`), and a cursor sees no removal. Not sound.
  - **The Durable Object's alarm**, listing `m/` every so often: as cheap per look, but it wakes the object while
    nobody is listening (a request and its duration each time) and needs a native twin; a listing when devices
    look costs nothing when nobody does, and is the same code natively.
  - **R2 event notifications** to a Queue: since 2026-02-04 on the free plan
    ([changelog](https://developers.cloudflare.com/changelog/post/2026-02-04-queues-free-plan/): 10,000 operations
    a day, 24 h retention; [R2 event notifications](https://developers.cloudflare.com/r2/buckets/event-notifications/)
    take a `m/` prefix filter). But it's a queue, a consumer and a rule on the bucket to install and remove (on
    `pile-j0urnal1`, a change to the bucket the move promises not to make), more consent, nothing natively, and a
    message lost or past retention is a change never seen, so a look would still be needed behind it.
  Taken: the look, throttled. Cost: at most one R2 listing (Class A) a pile a minute, only while devices look, and
  one more at each new instance (in the Durable Object, which has its own CPU budget: the Worker's request does what
  it did, its `/auth` one optional field longer). Checked: Quint S4 with a device writing straight to the bucket
  (the design before must fail, as must a seeded one that takes a whole listing as known), replayed on the real code
  (`server_manifests.rs`); Verus C1 (`look_due`, any clock, no overflow), C2 (`looks`), G7 (`not_modified`);
  `rules.rs` (a write and a removal straight in the bucket listed once a look is due and rung by the bucket, none
  before; the server's own changes and a fresh instance's load never move the generation twice); `tests/server.rs`
  (a device on the bucket and one on the server converge with nothing else changing; the migration test ends so).
- **Two Durable Object requests storing at once** (found on Cloudflare by the migration rehearsal, 2026-10-31,
  `pile-poc-5oxzhp3h`: every join failed). `doorbell.rs` `keep` read its bookkeeping (the nonces not yet stored)
  before the storage's awaits and wrote it after, so a second request storing meanwhile took the first's nonces off
  the list and the first's `drain` ran past its end: a panic, the wasm instance broken, then `blockConcurrencyWhile`
  timeouts. The native server never runs that code. Now `keep` runs one at a time. Test:
  `crates/pile-server-worker/tests/workerd.rs` runs the release bundle in Miniflare (real DO storage and R2) with 64
  signed requests at once, half writing notes; it panicked as on Cloudflare before the fix (`--ignored`: needs Node
  and Miniflare).
- **The same writer joining again** (found on Cloudflare by the migration rehearsal, 2026-10-31). A device that
  joins for a writer the server already binds to another active device (its connection forgotten and joined again,
  the app reinstalled with its writer restored) had every manifest refused, and since the push failed first it
  pulled nothing. Now: a removed device's binding never stands in the way (Verus P2, `bind_decision`); an active
  one's is refused with its own code, `prefix-held` (409), naming the holder, and `/v1/devices` says each device's
  prefix, so the new device finds it (`ServerStore::holder_of`) and, if the user says so, removes it and publishes
  (`pile sync server join`/`setup`/`recover` ask); never two active devices under one prefix (N7). `Sync::run`
  pulls even when its push is refused. Checked: Quint S7 (the design before and two seeded ones must fail), its
  replay, `rules.rs` and `tests/server.rs` (joined again after a forget, after a reinstall, after a removal).

Not built: per-IP rate limits (§4.8). A join costs the server a little only once its invite resolves, and a guessed
invite dies after five wrong proofs, but nothing yet slows one address sending many requests.

### The request budget

Measured by `crates/pile-sync/tests/budget.rs` (`cargo test -p pile-sync --test budget -- --nocapture`): each kind of
sync is run between two devices and counted, request by request: *before* as requests to the bucket (a folder store
counting puts, gets, lists, removals, billed as S3/R2 would: puts and lists Class A, gets Class B, removals free);
*after* as requests to `pile-server` and the bucket operations it made (each request is a Worker request; a Durable
Object request for its check, which for a manifest written or removed also begins the change, plus one for each
manifest written or removed, finished, plus one for each doorbell opened, its socket handed to the object after the
check).
Days are those costs times the assumptions in `Day`: a **normal day** has pile open 8 h on the Mac and 1 h on the
phone (8 sessions), 30 + 10 bursts of writing; a **heavy day** 14 h and 4 h (25 sessions), 300 + 60 bursts. Before
looks for news every 30 s while open; after every 5 minutes (the doorbell does the rest) and once per session.

| | Before: bucket requests | Before: R2 Class A / B | After: Worker requests | After: DO requests | After: R2 Class A / B |
|---|---|---|---|---|---|
| One look for news, nothing new | 2 | 2 / 0 | 2 | 2 | **1 / 0** |
| Sending one burst of writing | 4 | 4 / 0 | 4 | 5 | 2 / 0 |
| Taking it in on the other device | 4 | 2 / 2 | 4 | 4 | 1 / 2 |
| **A normal writing day** | 2,336 | 2,256 / 80 | **563** | 612 | **237 / 80** |
| **A heavy day** | 5,810 | 5,090 / 720 | **3,390** | 3,776 | **1,322 / 720** |
| First sync of a 20 MB pile (once) | 867 | 867 / 0 | 867 | 868 | 867 / 0 |
| A phone joining it (once) | 874 | 7 / 866 | 880 | 881 | 9 / 866 |

(Measured again 2026-10-31, with the server's look at the bucket: a look for news every 5 minutes finds that look
due, so it costs the one R2 listing of `m/` the look makes; the DO column also shows the change's begin folded into
the request's own check.)

Against the free limits (Workers [100,000 requests a day](https://developers.cloudflare.com/workers/platform/limits/);
Durable Objects [100,000 requests and 13,000 GB-s a day, idle hibernating sockets unbilled, protocol pings free](https://developers.cloudflare.com/durable-objects/platform/pricing/);
R2 [10 GB, 1 M Class A and 10 M Class B a month, listings are Class A](https://developers.cloudflare.com/r2/pricing/),
all read 2026-10-29): a normal day is 0.6 % of the Worker day, 0.6 % of the DO day, and 7,110 Class A a month (0.7 %,
against 6.8 % today); a heavy day 3.4 % / 3.8 % and 39,660 Class A a month (4.0 %, against 15 % today). The saving is the polling:
a listing is Class A, today each device lists twice every 30 s, and through the server a look for news that finds
none is answered 304 from the manifests' generation, touching R2 at most once a pile a minute: the control plane's
own listing of `m/`, for manifests written straight to the bucket by a device still on a bucket connection
(`control::BUCKET_CHECK`, `docs/research/migration.md` §7, item 6). A first sync and a join are one request per
object either way (867 objects for 20 MB: chunks and snapshots); the free day takes about 115 such piles. CPU per
request is measured in `server-cpu.md`: 2.3–7.1 ms warm for every shipped request kind, whatever the body's size.
Not yet measured: the doorbell's real reconnect rate on a phone.

### Phase 0: the Cloudflare checks

Built and ready (`crates/pile-server-worker`, deploy tool `cargo run -p pile-server-worker --bin deploy --
deploy|undo|cleanup|status`, suite `crates/pile-sync/tests/worker.rs`), not run: no account here. It runs on Sahil's
main account with guards: everything it makes is `pile-poc-<random>` and one guarded client refuses, before sending,
to touch any other name (`pile-j0urnal1` included); the account's workers.dev subdomain is only read; buckets are
listed only by `name_contains=pile-poc-`; the lock test uses a 1-day `Age` rule, never `Indefinite`; every run ends
in undo, and `cleanup` removes only `pile-poc-*` leftovers; credentials come from `CLOUDFLARE_ACCOUNT_ID` and
`CLOUDFLARE_API_TOKEN` (or `~/.config/pile-poc/cloudflare.env`) and are never printed or written. Volume is kept
small (one 32 MiB write in all; the totals are printed). Run:
`cargo test -p pile-sync --test worker -- --ignored --nocapture`. Each check writes its finding below.

- Deploy: <!-- phase0:deploy -->Run 2026-10-30: `pile-poc-93bkop3a` up and answering in 32.4 s (bundle built, bucket and Worker made, workers.dev on); wasm 1324486 bytes, 376304 gzipped.<!-- /phase0:deploy -->
- Two devices travel through the Worker: <!-- phase0:travel -->Run 2026-10-30: the Mac joined by the setup code and invited the iPhone in 4.8 s; the pile travelled both ways and merged in 47.7 s (`common::travels_between`); the bucket, read through the API, holds nothing readable.<!-- /phase0:travel -->
- R2 binding put with If-None-Match refuses a second write atomically: <!-- phase0:race -->Run 2026-10-30: 5 rounds of two concurrent binding puts with `If-None-Match: *` (different bytes, one name): exactly one written each time (taken/written, written/taken, written/taken, taken/written, taken/written). Two devices racing a write through the gate: one 201, one 412. A write whose bytes aren't the signed SHA-256: HTTP 400 `{"code":"bad-request","error":"the bytes aren't the ones signed","time":1793344147}`.<!-- /phase0:race -->
- The bucket lock applies through the binding: <!-- phase0:lock -->Run 2026-10-30: with an Age rule of 86400 s on `c/`, a chunk just written through the gate, then asked of the binding itself: overwrite HTTP 409 {"refused":"put: The object is locked by the bucket policy. (10069)"}, delete HTTP 409 {"refused":"delete: The object is locked by the bucket policy. (10069)"} (1 try, 4 s after the rule was set); a write outside `c/` through the same route: HTTP 201.<!-- /phase0:lock -->
- CPU per 32 MiB proxied write: <!-- phase0:cpu -->Run 2026-10-30: a 32 MiB write through the Worker took 5.1 s and succeeded (no error 1102, the free plan's 10 ms CPU limit); the analytics for the 5 invocation(s) in the ±5 s around it: highest CPU p99 40.34 ms.<!-- /phase0:cpu --> That figure is the highest of every invocation in the window. Measured alone, the write costs 1.2–2.7 ms at any size, and a new isolate's first request 12–32 ms (`server-cpu.md` §3–4).
- The DO doorbell delivers to a hibernated socket: <!-- phase0:bell -->Run 2026-10-30: the iPhone's socket idled 30 s, then the Mac wrote a manifest: the iPhone heard `manifests` 2192 ms after the write was sent (from b44c3cdf3db96de3ce4391cde51930ef); another instance of the object rang (1a18ba6cb68-cff6001f before the idle, 1a18ba74bf6-44636bde after): it was evicted while it hibernated, and the socket stayed.<!-- /phase0:bell -->
- A removed device is refused: <!-- phase0:remove -->Run 2026-10-30: the Mac removed the iPhone; its next request: `listing: this device was removed from pile's server (this device was removed at 1793344361 by b44c3cdf3db96de3ce4391cde51930ef) (removed)` (PermissionDenied); its doorbell was told and closed.<!-- /phase0:remove -->
- Undo (Worker, DO namespace and bucket gone): <!-- phase0:undo -->Run 2026-10-30: removed the Worker pile-poc-93bkop3a, the lock rules of pile-poc-93bkop3a, 31 objects of pile-poc-93bkop3a, the bucket pile-poc-93bkop3a; nothing is left. Afterwards the Worker is gone, the bucket gone, its Durable Object namespace gone.<!-- /phase0:undo -->
- Requests the suite made: <!-- phase0:totals -->Run 2026-10-30: 81 Cloudflare API calls (deploy, the suite's bucket reads and lock, undo); 82 requests to the Worker (devices' 70, the phase 0 routes' 11, the deploy's hello 1); one 32 MiB write.<!-- /phase0:totals -->

What Sahil provides for the run: an API token on the account with **Account → Workers Scripts: Edit** and **Account →
Workers R2 Storage: Edit** (and, only for the CPU figure, **Account Analytics: Read**); the account id; both in
`~/.config/pile-poc/cloudflare.env` (`CLOUDFLARE_ACCOUNT_ID=…`, `CLOUDFLARE_API_TOKEN=…`) or the environment; an
existing workers.dev subdomain on the account (the tool only reads it, and stops if there is none); R2 enabled. No
wrangler, no Node.

### In the app (2026-10-30)

- **Packaging.** `scripts/bundle.sh` builds the Worker once (release, default features) with the deploy tool's
  `bundle <file>` command (`Bundle::pack`: each module as `name\ttype\tlength\n` then its bytes) and puts
  `pile-server.bundle` and `pile-server.bundle.sha256` in `pile.app/Contents/Resources`. pile reads it
  (`pile_sync::server_bundle`, checked against the `.sha256`) and uploads it as it is; it never runs cargo. The
  cargo path stays in the dev deploy tool only. Size, 2026-10-30: 1,437,798 bytes (395,425 gzipped): wasm
  1,367,522 (385,974 gzipped), JS 70,072. The iPhone app doesn't carry it: the phone can't sign in with
  Cloudflare (no loopback redirect), so it never installs or updates the server.
- **Setup** (`pile_sync::cloudflare::worker`, Settings → Sign in with Cloudflare, a new pile, a build carrying the
  bundle): one consent, `account-settings.read workers-r2.write workers-scripts.admin`; the account's workers.dev
  subdomain read (none: stops, nothing made); bucket and Worker `pile-<8>`; the upload binds `BUCKET`, `DOORBELL`
  (migration `v1`), `PILE_BUILD`, `PILE_BUNDLE` (the bundle's SHA-256, said back in `hello.bundle`) and
  `PILE_SETUP` (secret_text, the setup code's verifier, an hour); workers.dev on; waits until `hello` names this
  bundle; `c/` `o/` `j/` locked; this Mac joins with the setup code and a new key; the sign-in is revoked. Any
  failure takes the Worker and bucket back. A build without the bundle signs in for a bucket as before.
- **Update.** Settings' "pile's server" row shows the running bundle's hash; when pile.app's differs, Update…
  asks one consent (`account-settings.read workers-scripts.edit`) and uploads over the Worker without the
  setup secret or the migration.
- **Devices.** Listed from the server (names sealed by the adding device). Add a device… shows a QR code and its
  text (`pile:j1.…`, ten minutes, once); the joining device shows six digits, this one asks whether they match
  and hands over the key only on a yes. Remove refuses the device from its next request. The phone adds and
  removes as the Mac does. While in front, a server pile syncs when its doorbell rings (5 min otherwise, 30 s
  with the doorbell down).
- **One connection.** A server pile is the device's one Keychain connection (`Connection.server`); the CLI
  uses it too and refuses `setup`/`join` on a device that syncs already. `ServerConnection` is gone.
- **iPhone.** gpui-mobile never calls its open-URL callback, and its `gpui_ios_handle_open_url` is only wired
  to an unused `deeplink` feature, so pile's own scene delegate (`main.m`, which GPUI's embedded mode leaves to
  the app) takes `scene:openURLContexts:` and launch URLs to `pile_ios_open_url`; Info.plist registers the
  `pile` scheme. No vendor patch. The Camera opening a `pile:j1.` code opens Settings and joins (not yet tried
  on a device).
- **OAuth client.** Corrected 2026-10-31, after Sahil's consent run met HTTP 403 on the Worker upload: Cloudflare's
  Workers roles (developers.cloudflare.com/workers/authorization/workers) say Editor (`workers-scripts.edit`,
  "Workers Editor") "can read, update, deploy … existing Workers … Cannot create or delete Workers", and "Creating
  a new Worker requires product-level Admin". So making the Worker (setup, a move onto a bucket) and taking it back
  (`DELETE …/workers/scripts/{name}`, which accepts only Workers Scripts Write or Admin) ask Workers Admin,
  `workers-scripts.admin`; Update and a fresh setup code (over a Worker that's there) keep Editor. Both ids are in
  the catalog (`GET /client/v4/oauth/scopes`), as is `workers-scripts.write` ("Workers Scripts Write"). Probed
  2026-10-31 (client `304b1bf1…`, a `state` of 8+ characters: shorter is refused before anything is checked):
  `account-settings.read workers-scripts.edit` reaches the login page; `workers-scripts.admin` and
  `workers-scripts.write` come back `invalid_scope` ("The OAuth 2.0 Client is not allowed to request scope"). The
  client needs **Workers Admin** ticked in its registration, beside Account Settings Read, Workers R2 Storage Write,
  Account API Tokens Write and Workers Editor. Every call and the permissions Cloudflare's API reference accepts for
  it are in `crates/pile-sync/src/cloudflare/tests.rs` (`accepted`), whose stand-in refuses a call the consent's
  scopes don't cover.
- **Tests.** `crates/pile/tests/sync_server.rs` (stand-in Cloudflare running `pile-server-native` as the
  Worker): set up on Mac A, add B by its code with the six digits compared, both sync, remove B and B is
  refused; update after one consent; a build without the bundle; a bad code. Snapshots: the `server…` states
  of `crates/pile/examples/snapshot.rs`.

## Does it only work on Cloudflare?

**No.** The server is one small program with four jobs: knowing which devices are yours, standing in front of the
bucket, ringing a doorbell when something changes, and serving the few things that must be public (shared pages, an
inbox to drop clips into). Only two of those touch anything Cloudflare-specific: *how it reaches the bucket* (on
Cloudflare, an R2 "binding", so no bucket key exists anywhere) and *how it rings the doorbell* (a Durable Object). The
rest is ordinary code. Written once in Rust, it builds two ways: as a **Cloudflare Worker** that pile installs into
your account with one sign-in (free at your size), and as **one ordinary program** that runs on any computer: a VPS
for a few euros a month, a Raspberry Pi, a NAS, in Docker, keeping the bucket in a folder on its own disk or in any S3
bucket. And pile keeps working with **no server at all**, exactly as today (Another S3 bucket…, a folder): the server
never holds your notes in any new form, never holds the encryption key, and the bucket's format doesn't change, so you
can always walk up to the bucket without it.

## The picture

```mermaid
flowchart LR
  subgraph devices["Your devices: each holds the encryption key and its own device key"]
    mac["Mac"]
    phone["iPhone"]
    newdev["A new device<br/>(scans a QR code)"]
  end
  subgraph senders["Things that drop into your inbox: no key, can't read anything"]
    clip["Browser clipper,<br/>share sheet"]
    mail["Email<br/>(needs a domain)"]
    hook["Webhooks,<br/>Shortcuts"]
  end
  subgraph server["pile's server: a Worker in your account, or one program on your own machine"]
    reg["Device list<br/>(public keys only)"]
    gate["Bucket gate<br/>(write-once, own prefixes)"]
    bell["Doorbell<br/>(something changed)"]
    pages["Shares<br/>(public pages)"]
    inbox["Inbox<br/>(sealed on arrival)"]
  end
  bucket[("Your bucket<br/>sealed history: c/ o/ j/ m/<br/>server's list: s/<br/>inbox: i/ · shares: p/")]
  web(["Anyone with<br/>a share link"])
  mac -- "signed requests" --> gate
  phone -- "signed requests" --> gate
  newdev -. "one-time invite" .-> reg
  bell -. "push while open" .-> mac
  bell -. "push while open" .-> phone
  clip --> inbox
  mail --> inbox
  hook --> inbox
  gate --> bucket
  inbox --> bucket
  pages --> bucket
  web --> pages
  mac -. "no-server path:<br/>an S3 key, or a folder" .-> bucket
```

*What it shows:* devices never hold a bucket key any more; they sign each request with a key of their own, and the
server alone reaches the bucket. The dotted line at the bottom is today's path, which stays. Senders (clipper, email,
webhooks) can only add sealed items to the inbox.

What each part holds:

| | Holds | Never holds |
|---|---|---|
| A device | The encryption key (Keychain, as today), its own device key (new, Keychain, this device only), its copy of the pile | Any bucket key, on a server setup |
| The server | Bucket access (an R2 binding, or a folder, or an S3 key on your own machine); the device list (public keys); the inbox's *public* key | The encryption key; anything that opens your notes |
| The bucket | Everything it holds today, unchanged; plus `s/` (the device list), `i/` (sealed inbox items), `p/` (shared pages, public by design) | Anything readable except what you chose to share |
| Your Cloudflare account | The bucket and, on Cloudflare, the Worker | A token pile made, after setup (none is minted any more) |

## 0. What changes for you, in six lines

1. **Adding a device**: the Mac (or the iPhone) shows a QR code; the new device scans it. No Cloudflare sign-in.
2. **Removing a device**: Settings → Devices → Remove. The server stops answering it at once. No Cloudflare sign-in.
3. **Cloudflare sign-in** happens when the server is installed and when it's updated, never for devices. No account
   API token is ever minted again: the Worker reaches the bucket through a binding.
4. **The other device notices in about a second** while pile is open, instead of within 30 s.
5. **Shares and an inbox** become possible from your own bucket, without making it public.
6. **Your bucket `pile-j0urnal1` moves over in one sitting**, with nothing re-uploaded; the old per-device keys are
   deleted at the end (§6).

---

## 1. What the server does, and what it doesn't

**Does:**
- Keeps the list of devices (each one's public key, when it was added, whether it was removed).
- Checks every request is signed by a device on that list, then reads, lists, writes or deletes in the bucket on its
  behalf, enforcing pile's rules: nothing is ever overwritten; a device deletes only its own old manifests.
- Runs one-time invites (the QR code) and the hand-over of the encryption key, sealed so that it can't read it.
- Rings the doorbell: after a device publishes, the others that are open hear "something changed" and pull.
- Serves shared pages at unguessable addresses; takes sealed items into an inbox.

**Doesn't:**
- Read notes, merge, index or search. It never has the key; everything in `c/ o/ j/ m/` stays sealed by the devices
  (`crates/pile-sync/src/crypto.rs:1-7`).
- Become necessary. The bucket format is the one devices write today, so "Another S3 bucket…" and a folder keep working,
  and any device can talk to the bucket directly with a key if the server is gone (§5.5).
- Hold accounts, emails or passwords. A device *is* its key. (The hosted service later adds accounts on top, §8.)

---

## 2. Where it can run, judged

Personal scale here means Sahil's: two devices, roughly 5,000–12,000 requests a day through the server `[INFERENCE:
sync-release.md §3.5 counts 3,600–5,500 Class A a day plus the reads]`, under 1 GB stored.

| Runtime | Cost at personal scale | Free tier | Cold start | Reaching the bucket | Push ("doorbell") | Email in | Set up without a terminal | Who can run it | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| **Cloudflare Workers**, Rust via `workers-rs` (wasm) or JS/TS | **$0** | 100,000 requests/day, 10 ms CPU per request ([limits](https://developers.cloudflare.com/workers/platform/limits/)); Paid $5/month for 10 M ([pricing](https://developers.cloudflare.com/workers/platform/pricing/)) | Isolates, pre-warmed during the TLS handshake ([Cloudflare](https://blog.cloudflare.com/eliminating-cold-starts-with-cloudflare-workers/)); a wasm module must start within 1 s | **R2 binding**: no key exists; conditional writes supported ([R2 Workers API](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/)) | **Durable Object** with hibernating WebSockets; free plan 100,000 DO requests/day ([DO pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)) | Email Routing → Worker, only for a domain on Cloudflare ([routing](https://developers.cloudflare.com/email-service/get-started/route-emails/)) | **Yes**: OAuth + REST upload, as pile already does for buckets | Anyone with a Cloudflare account and R2 turned on (a card on file, `sync-offering.md` §2.1) | **The default.** Free, no key, one sign-in |
| `workerd` (the Workers runtime, self-hosted) | A machine to run it on | — | None (always on) | **No R2**: its Wrangler config takes only `name, main, compatibility_date, …, durable_objects, migrations` ([README](https://github.com/cloudflare/workerd)); S3 over `fetch` with a key | Durable Objects on one machine `[INFERENCE]` | No | No | Developers | **No.** "Not a hardened sandbox" (same README), none of the Cloudflare parts that made the Worker worth it, and the native build does the same job with less |
| **Deno Deploy** (TS) | $0 | 1 M requests and 20 GiB egress a month; idle apps stop after ~20–30 s ([pricing](https://deno.com/deploy/pricing)) | Each wake after an idle stop `[INFERENCE: hundreds of ms]` | S3 API with a key kept as a secret (back to a long-lived key); Deno KV isn't for 32 MiB objects | WebSockets; fan-out across instances needs extra parts `[INFERENCE]` | No | No: a Deno account token pasted in `[INFERENCE]` | Developers | **No.** Adds a second account and a bucket key for nothing Workers lacks; Deno is joining Cloudflare ([Deno](https://deno.com/blog/cloudflare)) |
| **Bun / Node on a VPS** (TS) | About €5.50/month for Hetzner's smallest (CX23), excluding an IPv4 address, after its June 2026 increase ([price table](https://docs.hetzner.com/general/infrastructure-and-availability/price-adjustment)) | — | None (always on) | A folder on its disk, or S3 with a key | In-process WebSockets | Needs an SMTP server or a mail provider's webhook | No | Comfortable with a terminal | Works; only worth it if the server were TS (§3 says Rust) |
| **AWS Lambda + S3** | Under $1/month `[INFERENCE: S3 $0.023/GB-month, $0.005 per 1,000 writes and lists, $0.0004 per 1,000 reads ([S3 pricing](https://aws.amazon.com/s3/pricing/))]` | Lambda: 1 M requests + 400,000 GB-s a month ([Lambda pricing](https://aws.amazon.com/lambda/pricing)) | Rust 17–55 ms, Node 100–390 ms, Bun 150–930 ms ([lambda-perf](https://maxday.github.io/lambda-perf/), 2026-10-28 run) | S3 through the function's IAM role (no key, like a binding); S3 honours `If-None-Match` since 2024-08-20 | API Gateway WebSockets: $1/M messages, $0.25/M connection-minutes after a 12-month free tier ([pricing](https://aws.amazon.com/api-gateway/pricing/)), plus a table of connections | SES receiving, with a domain | Partly: a CloudFormation "quick-create" link `[INFERENCE]` | People who already live in AWS | **Later, if asked.** The native build runs on Lambda's `provided.al2023` with a small adapter `[INFERENCE]`; the push part is the extra work |
| **Fly.io** | $2.19/month for the smallest machine kept running ([pricing](https://fly.io/docs/about/pricing/)) | None for new organisations (a 2-hour/7-day trial) | Stopped machines start on request `[INFERENCE: under a second]`; a doorbell needs it kept running | A volume ($0.15/GB-month) or an S3 store with a key | In-process, while running | Webhook | No (`flyctl` or an API token) | Developers | Works through Docker; nothing special to build for it |
| **Native Rust (axum) on a VPS, a Pi, a NAS** | VPS as above; a Pi or NAS you own: $0 | — | None | **A folder on its own disk** (write-once by `link`/`O_EXCL`, as `FolderStore` does, `store.rs:54-57`), or any S3 with a key | In-process WebSockets | Webhook from a mail provider | No: one command, or a NAS's Docker screen | Comfortable with a terminal, or a NAS owner | **The second build.** At home it needs a way in from outside: Tailscale, or Cloudflare Tunnel for public shares `[INFERENCE: both free at this size]` |
| **Docker** | Whatever runs it | — | None | As native | As native | As native | Synology/Unraid screens, no terminal `[INFERENCE]` | NAS owners, VPS users | **The packaging of the native build**, not a separate target |

Why Workers is the default and not just the first: it is the only option where pile can set everything up by itself
from one sign-in, the bucket is reached with **no key at all** (a binding exists only inside the Worker), the doorbell
is built in, and it costs nothing at your size. Past 100,000 requests in a day the free plan answers with error 1027
until midnight UTC (limits page); sync then pauses and resumes, nothing is lost. A pile that hit that would be ~10–20
times busier than yours `[INFERENCE]`.

---

## 3. One codebase, two builds

### 3.1 What's provider-specific and what's pile's

| Part | Provider-specific? | On Cloudflare | Everywhere else |
|---|---|---|---|
| The rules: who may do what to which name, invites, removal, version check | **pile's** | Same code | Same code |
| Request signing, invite codes, inbox sealing, name rules | **pile's** (shared with the app) | Same code | Same code |
| Reaching the bucket | Yes | R2 binding | A folder, or S3 with a key |
| The doorbell | Yes | A Durable Object (one per pile) | Memory of the one process |
| Email in | Yes | Email Routing's `email()` handler | A mail provider's webhook into the inbox |
| Rate limits | Yes | The rate-limit binding (10 s or 60 s windows, per location) ([docs](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/)) | In-process counters |
| Setup and updates | Yes | OAuth + the Workers upload API (§5.1) | A command, a Docker image |

So the server's logic sits behind two small interfaces, `Bucket` (get, put-if-absent, list, delete) and `Bell` (ring,
subscribe), and each build supplies its own.

```mermaid
flowchart TB
  proto["pile-protocol<br/>request signing, invite codes, inbox sealing, name rules<br/>no I/O · builds for the app, the server and wasm"]
  core["pile-server<br/>the rules: device list, gate, invites, shares, inbox<br/>written against Bucket + Bell"]
  cfw["pile-server-worker<br/>workers-rs: R2 binding, Durable Object bell,<br/>email handler · compiled to wasm"]
  nat["pile-server-native<br/>axum + tokio: folder or S3 bucket, in-process bell<br/>Mac, Linux, Pi, Docker"]
  sync["pile-sync, in the app<br/>gains ServerStore: a Store that talks to the server"]
  ext["Browser clipper<br/>pile-protocol built to wasm"]
  proto --> core
  core --> cfw
  core --> nat
  proto --> sync
  proto --> ext
```

*What it shows:* one crate of rules (`pile-server`) and one of shared formats (`pile-protocol`), each used by two thin
builds. The app and a future browser clipper use the same `pile-protocol`, so the signing and sealing can't drift
between client and server.

A correction to the starting idea ("share pile-sync's crate: format, crypto, manifests"): the server must **not** share
the crypto or manifests, because it must never open anything. What it shares is smaller: the request format, the invite
code, the inbox's public-key sealing, and the rule for which names a device may write. `pile-sync` itself can't be
compiled into the server anyway: it depends on `pile-core`, `ureq` with native TLS and the macOS Keychain
(`crates/pile-sync/Cargo.toml:9-27`). The existing `Store` trait (`store.rs:12-27`) is synchronous and its folder store
uses `pile_core::save::write_new` (`store.rs:56`); the server needs an async version, so `Bucket` is new and small
`[INFERENCE: ~40 lines]`.

### 3.2 Rust (workers-rs + axum) or TypeScript, judged

**workers-rs today:** the `worker` crate is at 0.8.7 (2026-09-25; 0.8.0 was 2026-04-10, crates.io), Cloudflare's own,
3,763 GitHub stars. It has what this server needs: R2 with conditional `put(...).only_if(...)` and streamed bodies, Durable
Objects with SQLite storage and the hibernating WebSocket API (`accept_web_socket`, `websocket_message`), the `email`
handler, the rate-limit binding, and an `http` feature that runs an **axum** router directly ([README](https://github.com/cloudflare/workers-rs),
`examples/axum`; read in the source 2026-10-29). Its own README warns: "Expect a few rough edges, some unimplemented
APIs, and maybe a bug or two". By default a Rust panic "terminates the isolate"; `worker-build --panic-unwind` (nightly,
rebuilt `std`) makes it fail one request instead.

**Measured (2026-10-29):** a probe Worker with workers-rs 0.8.7, axum 0.8, Ed25519 verification, JSON and an R2
write-once put compiled first try to **860 KB of wasm, 232 KB gzipped** (release, `opt-level = "s"`, LTO; before
`wasm-bindgen` and `wasm-opt`, which shrink it further). The Worker size limit is **64 MiB uncompressed on both plans**
now, with no compressed limit (limits page), so size isn't a constraint. (The probe was built in `/tmp` with this repo's
`target/` and removed afterwards.)

| | **Rust: one core, workers-rs + native axum** | TypeScript: Hono on Workers, Bun/Node elsewhere |
|---|---|---|
| Runs everywhere? | Yes: wasm on Workers, native binary everywhere else (static, tiny, no runtime to install) | Yes: Hono runs on Workers, Deno, Bun, Lambda and Node, "the same code runs on all platforms" ([Hono](https://github.com/honojs/hono)) |
| Shared with the app | **The signing, invite and sealing code is the same crate the app uses**; a mismatch is a compile error | A second implementation of signing and sealing that must match Rust byte for byte; kept honest by shared test vectors |
| Tests | `cargo test` in the existing harness, the server in-process on a random port (as `test_http.rs` does for fakes) | Needs Node and Miniflare in the dev loop, which the project has avoided so far ("needs Node", `PLAN-roadmap.md` on Wrangler) |
| Cloudflare features | All needed ones present; some APIs land later than in JS; async in wasm isn't `Send`, so handlers need `#[worker::send]` | First-class: every Cloudflare example is JS |
| Size and start | 0.2–0.9 MB (measured above) | Smaller `[INFERENCE: tens of KB]` |
| Panics | Must build with `--panic-unwind`, or a bug takes the isolate down | Exceptions are per request |
| Who maintains it | You, in the language of the rest of pile | You, in a second language and toolchain |

**Recommendation: Rust.** The deciding facts: the protocol code is shared with the app and the clipper instead of
written twice, the whole server is tested by `cargo test` next to the sync tests it serves, and the native build is a
single file a NAS can run. The costs are real but bounded: build the Worker with `--panic-unwind`, keep the Worker
build thin (bindings only), and run a smoke test against real Cloudflare before each release.

---

## 4. The protocol

### 4.1 Device identity

- **Each device makes an Ed25519 keypair** (RFC 8032; 32-byte keys, 64-byte signatures) when it first connects to a
  server, kept in the Keychain beside the connection, `…ThisDeviceOnly`, never in backups (as the encryption key is,
  `PLAN-sync.md:643-645`). Its id on the server is a hash of the public key.
- **Not the Secure Enclave.** It would make the key unexportable, but it only does P-256 ([Apple](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave)),
  and the encryption key sits beside the device key in the same Keychain anyway: someone who can take one can take the
  other, and the encryption key is worth more. Ed25519 in software, same protection as today.
- **The owner key.** A second Ed25519 key derived from the encryption key (`blake3::derive_key("pile server owner v1",
  key)`) whose public half the server keeps. Whoever has the 24 recovery words has it. It's used for one thing:
  registering a device when no device is left (§6.2).

### 4.2 Signing every request, rather than short-lived tokens

Every request carries `Pile-Device: <device id>`, `Pile-Time: <unix seconds>` and `Pile-Signature: <Ed25519 over
"pile1\n" + method + "\n" + path and query + "\n" + time + "\n" + body length>`.

| | Sign every request (**chosen**) | Sign once, get a 15-minute token |
|---|---|---|
| Removal takes effect | On the next request (within the server's ~60 s cache of the device list) | When the token runs out |
| Server state | None beyond the device list | A token secret, expiry |
| Cost per request | One Ed25519 check: 0.17 ms in wasm (`server-cpu.md` §3.1) | One HMAC check |
| A captured request | Replays only within ±5 minutes, and only what it already did (below) | Whole token usable for 15 minutes |

The body itself isn't hashed into the signature: hashing 32 MiB would cost the free plan's CPU budget many times over
`[INFERENCE]`, and it buys nothing, because every object is already sealed by the devices, who check what they read
(`PLAN-sync.md:604-609`). TLS protects requests in transit; the signature says which device asked.

**Replays are harmless by design.** Writes are write-once (a replay gets "already there"); deleting a device's own old
manifest twice is the same as once; removing a device twice is the same as once. The two requests that create
something (an invite, an inbox sender) carry a random id, so a replay finds it made. Requests older than 5 minutes are
refused.

### 4.3 What the server answers

| Request | Who | What it does |
|---|---|---|
| `GET /v1/hello` | Anyone | Protocol versions it speaks, features, build (§4.10) |
| `PUT /v1/o/<name>` with `If-None-Match: *` | A device | Writes only if nothing is there: **201**, or **412** if taken. Without the header, refused |
| `GET /v1/o/<name>` | A device | The object, or 404 |
| `GET /v1/list?prefix=…&after=…` | A device | Names, ETags and sizes as the bucket lists them, sorted, 1,000 a page (as `Store::list_tagged` and `Store::list_sized`); an older server leaves `size` out, read as 0 |
| `DELETE /v1/o/<name>` | A device | Only its own manifests and the connection probe (table below) |
| `POST /v1/invites` | A device | Makes a one-time invite (§4.4) |
| `POST /v1/join`, `GET /v1/join/<id>` | Whoever holds the invite | Joins, then fetches the sealed key |
| `GET /v1/devices`, `POST /v1/devices/<id>/remove` | A device | The list; removing one |
| `GET /v1/events` (WebSocket) | A device | The doorbell (§4.7) |
| `PUT`/`DELETE /v1/o/p/<id>/<file>`, `DELETE /v1/shares/<id>` | A device | Publish, take down (§7.1) |
| `GET /p/<id>/…` | Anyone | A shared page (built: §7.1 and "Shares" above) |
| `POST /v1/senders`, `POST /in/<sender token>` | A device; then a sender | Make an inbox sender; drop a sealed item (§7.2) |
| `POST /v1/recover` | Whoever has the recovery words | Register a device with the owner key, after a wait (§6.2) |

The app gets a `ServerStore` implementing today's `Store` trait over the first five rows, so sync itself
(`crates/pile-sync/src/lib.rs`) doesn't change: `put_new` → `PUT` with `If-None-Match: *` (201 is `true`, 412 is
`false`, exactly the contract at `store.rs:13-15`), `get`, `list`/`list_tagged`, `delete`. The connection check
(`check_store`, `connection.rs:724-729`) runs unchanged through it.

**Name rules the server enforces** (new: today any key holder can do anything the token allows):

| Prefix | Holds (`PLAN-sync.md:198-207`) | A device may | Note |
|---|---|---|---|
| `c/`, `o/` | History chunks, snapshots | Create once, read, list | Also locked in the bucket, as today |
| `j/` | Notes of joins and removals | Create once, read, list | Locked; kept for devices from before |
| `m/<its own prefix>/` | Its manifests | Create once, read, list, **delete** | The prefix (`m/<keyed hash of writer>/`, `lib.rs:414-416`) is bound to the device when it joins; another active device can't claim it |
| `m/<another's prefix>/` | Others' manifests | Read, list | **No writing as another device's manifests** (a long-standing wish, `PLAN-sync.md:646-648`) |
| `probe/` | The connection check | Create, read, delete | As today |
| `s/` | The server's device list, invites | Nothing directly | Server only |
| `i/` | Inbox items | Read, list, claim once, delete | §7.2 |
| `p/` | Shared pages | Write (the page's own files in place), read, delete; take a share down | Public, by design; anyone reads the page and its images |

What this still can't stop: a device holding the key can write a *chunk* that another device would later want (chunk
names are keyed hashes, `lib.rs:955-957`, opaque to the server). Today's read-back check catches that
(`PLAN-sync.md:610-615`). Fully per-device authorship would need devices to sign manifests and check each other's
keys; this design leaves room for it and doesn't do it.

### 4.4 Adding a device with a QR code

```mermaid
sequenceDiagram
  participant M as Mac (has the key)
  participant S as pile's server
  participant P as New iPhone
  M->>S: Make an invite (signed): id, hash of a secret, expires in 10 minutes
  M-->>P: QR code: server address, invite id, the secret, Mac's one-time public key
  P->>S: Join: invite id, proof made with the secret, iPhone's device key, iPhone's one-time public key
  S->>S: Unused and unexpired? Mark it used (a write-once note), iPhone pending
  S-->>M: Doorbell: someone is joining
  M->>M: Check the proof with the secret
  M->>S: Confirm (signed): the encryption key, sealed to the iPhone's one-time key
  S-->>P: The sealed key
  P->>P: Open it, check it opens the pile
  P->>S: First signed request: the iPhone is a device now
```

*What it shows:* the QR code never carries the encryption key. The key travels through the server sealed to a key only
the new phone has, and only after the Mac has checked the phone saw the QR code. The server sees a sealed blob.

- **What the QR code holds**: a version byte, the server's address (`https://pile-j0urnal1.<your subdomain>.workers.dev`,
  ~45 bytes), the invite id (16 bytes), the secret (16 bytes), and the Mac's one-time X25519 public key (32 bytes):
  about 110 bytes, ~150 characters as `pile:j1.<base64url>`. That fits a **version 8 QR code at medium error
  correction** (49×49 modules, 152 bytes) `[INFERENCE from the QR capacity tables]`, smaller than today's link, which
  holds the bucket's endpoint, key id, secret and the encryption key as hex JSON (`connection.rs:307-320`) and runs to
  several hundred characters `[INFERENCE]`.
- **One-time and short**: 10 minutes; used once (the server marks it with a write-once note, so two phones racing get
  one winner); five wrong proofs and it's dead. The same text works as a pasted link for a Mac without a camera.
- **Why the extra round trip** instead of putting the key in the QR code: a QR code on a screen gets photographed,
  screen-shared and copied through Universal Clipboard. With this flow, a photo of the code is useless once used or
  after 10 minutes, and useless to anyone the Mac doesn't confirm. It's the pattern of Magic Wormhole and of linking a
  phone to a desktop messenger.
- **A device that already has the key** (your iPhone, when moving to the server, §6) scans an invite marked "has the
  key": it joins with its device key and skips the hand-over.
- **Any device can invite**, the iPhone included. That removes today's dead end where only the Mac could add devices
  (`recovery-kit.md` §1).
- The device's *name* ("Sahil's iPhone") is sealed with the encryption key before it reaches the server, which keeps
  only public keys, dates and an opaque blob.

### 4.5 Removing a device

`POST /v1/devices/<id>/remove`, signed by any other device. The server writes a write-once removal note in `s/` and
refuses that device from then on (within its ~60 s cache). What Settings must still say, as it does today
(`PLAN-sync.md:493-496`): the removed device keeps its copy and the encryption key; for a stolen one, protecting what
you write next takes a new key (rotation, separate work). Any device may remove any other: a stolen phone could
remove your Mac, which you'd undo by adding it back with a QR code or your words. Requiring the Mac to approve removals
is the alternative (decision 4).

### 4.6 Bytes through the server, or around it

| | **Through the server (chosen)** | Presigned URLs | R2 temporary credentials |
|---|---|---|---|
| How | Every read and write goes through the Worker to the binding, streamed | Server signs a one-object URL (1 s to 7 days, [presigned URLs](https://developers.cloudflare.com/r2/api/s3/presigned-urls/)); device talks to R2 | Server signs an S3 credential scoped to the bucket, prefixes and exact S3 actions, locally as a JWT ([temporary credentials](https://developers.cloudflare.com/r2/api/s3/temporary-credentials/)) |
| Needs a bucket key in the server | **No** (the binding "cannot generate presigned URLs", same page) | Yes | Yes (the parent token's secret) |
| Rules enforced | All of §4.3 | Per object | Per prefix and action; not "write once" (the client's header, as today) |
| Removal | Immediate | When URLs expire | When credentials expire; revoking the parent "stops all" |
| Limits | Request bodies ≤ 100 MB on a Free or Pro account ([limits](https://developers.cloudflare.com/workers/platform/limits/)); chunks are ≤ 32 MiB (`PLAN-sync.md:626`) | R2's own | R2's own |
| Requests | One Worker request per S3 call | Two | Fewer to the Worker |

Through the server is simplest and the only one that needs no key at all. Bodies are streamed into the binding
(`workers-rs` passes a `ReadableStream`, `r2/mod.rs` `Data::ReadableStream`), so memory (128 MB) and CPU stay small:
measured at 1.2–2.7 ms for 1 KiB to 32 MiB (`server-cpu.md`). The server refuses bodies over 64 MiB. Images and other
files, when they sync, go in parts. `server-cpu.md` §5 and §8 explain why the parts are 4 MiB: a slow upload outlives
the replay window, which has nothing to do with CPU.
Temporary credentials are the right tool for the hosted service at scale (§8), where keeping bytes off the Worker
matters.

### 4.7 The doorbell

- After a device writes a manifest (`PUT m/…`), the server itself rings: every other open device gets `{"changed":
  "m/<prefix>/"}` (no content, no names of pages) and pulls at once. The device that published doesn't need to do
  anything extra (`sync-release.md` §3.4's design had the device send the poke).
- On Cloudflare: one Durable Object per pile holds the sockets with the hibernation API, so an idle socket costs no
  duration; incoming messages bill at 20:1 (DO pricing). Native: in memory.
- Devices keep the socket only while pile is in front (sockets die in the back on iPhone anyway, `sync-release.md`
  §3.4). With a socket up, the 30 s poll (`PLAN-sync.md:423`) slows to every 5 minutes as a safety net; without one it
  stays 30 s.
- Waking a phone in the back needs Apple push with pile's APNs key, which can't live in every user's Worker. That's a
  relay Sahil would run, as Bitwarden's self-hosted servers relay through `push.bitwarden.com`
  ([Bitwarden](https://bitwarden.com/help/configure-push-relay/)), with Apple's "two or three per hour" limit. Later, if
  ever.

### 4.8 Rate limits

| What | Limit `[INFERENCE: starting values]` | Why |
|---|---|---|
| Joining (no device yet) | 5 a minute per address; 5 wrong proofs kill an invite | Guessing an invite |
| Inbox drops | 60 an hour per sender | Spam into your bucket |
| Recovery registration | 3 a day | Guessing words is hopeless (256 bits); this is about noise |
| A signed device | 600 a minute | A runaway loop eating the free 100,000 a day |
| Share pages | None beyond Cloudflare's own | Public reads; cached for a minute |

On Cloudflare these use the rate-limit binding, which counts per location and approximately (its docs); natively,
counters in memory.

### 4.9 If the server is compromised

| It **can** | It **can't** |
|---|---|
| Refuse service; stop syncing (devices keep writing locally, as offline) | Read a note, a manifest, a page title, or anything in `c/ o/ j/ m/` |
| Delete what isn't locked: manifests (`m/`), inbox items, shares, its device list | Delete or overwrite history in `c/ o/ j/`: the bucket lock blocks it `[INFERENCE: the lock is the bucket's, so it binds the Worker's binding too; verify in phase 0]` |
| Serve old manifests (a rollback): devices notice and say so (`PLAN-sync.md:627-629`) | Learn the encryption key from a QR join (sealed to the new phone's one-time key) |
| Add a fake device to its list | Give that fake device the key (only a device that has it hands it over, after checking the QR proof) |
| See sizes, times, IP addresses, how many devices, the inbox's metadata | Read inbox items (sealed to the inbox key on arrival or before, §7.2) |
| Read emails *as they arrive* (they come in plain), and shared pages (public anyway) | Make devices accept forged history: devices check everything they read, as they do against the bucket today |

That is the bucket's threat model today (`PLAN-sync.md:604-609`), with the server inside it.

### 4.10 Versions

- `GET /v1/hello` → `{"protocols": [1], "build": "0.3.1", "features": ["push", "shares", "inbox"], "bucket": "r2"}`.
  Paths carry the major version (`/v1/`); within it, only additions.
- The app speaks a range of protocol versions. A server too old for a feature: the feature is off and Settings says
  "Update pile's server" (§5.4). A server newer than the app: the app uses what it knows; a server never drops `v1`
  while a released app needs it.
- The app never deploys an older build over a newer one (the build is recorded on the Worker as a plain-text binding).

---

## 5. Setting it up

### 5.1 Cloudflare, one click

Sign in with Cloudflare (the existing flow: PKCE, loopback, `PLAN-sync.md:438-454`), with these
scopes instead of today's (`cloudflare.rs:46-50`):

| Scope | For | Today |
|---|---|---|
| `account-settings.read` | Pick the account | Same |
| `workers-r2.write` | Make the bucket, set its lock | Same |
| `workers-scripts.admin` | Create the Worker (its Durable Object, its `workers.dev` address) and take it back; Editor (`workers-scripts.edit`) only updates one that's there | **New** |
| `account-api-tokens.write` | — | **Gone**: no token is minted for anyone |

The scope ids are in Cloudflare's own CLI's catalog ([`scopes.ts`](https://github.com/cloudflare/workers-sdk/blob/main/packages/workers-auth/src/cf/scopes.ts));
pile's OAuth client must list `workers-scripts.admin` and `workers-scripts.edit` in its registration (`sync-release.md` §2.5).

Then, in order, each undone if a later one fails (as `Session::undo` does today):
1. Make the bucket `pile-<8 letters>` and its lock (as today).
2. Upload the Worker `pile-<same 8 letters>`: `PUT /accounts/{id}/workers/scripts/{name}` with the wasm module and its
   small JS shim, and bindings: `r2_bucket` → the bucket, `durable_object_namespace` → the doorbell (migration
   `new_sqlite_classes`, the only kind the free plan has), `ratelimit`, and `plain_text` for the owner's and inbox's
   *public* keys and the build ([upload API](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/methods/update/)).
   The bundle ships inside the app, built at release (`worker-build`).
3. Turn on its address: `POST …/scripts/{name}/subdomain {"enabled": true}` ([API](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/subresources/subdomain/methods/create/));
   if the account has no `workers.dev` subdomain yet, make one `[INFERENCE: same permission]`.
4. Register this Mac with the owner key; check `GET /v1/hello` and a write-once probe through the server.
5. Revoke the OAuth token. pile keeps nothing that can touch the account.
6. Recovery kit, as today (it gains the server's address, §6.3).

### 5.2 Your own machine

- **Docker**: `docker run -d -p 8080:8080 -v pile:/data ghcr.io/<owner>/pile-server:1` (a folder bucket in the volume),
  or with `PILE_S3_*` variables for an S3 bucket. On first start it prints a **setup code** (an invite, as in §4.4,
  for a device that has no key yet: the first device makes the key and sends nothing). The same code is shown at
  `http://localhost:8080/setup` to a browser on that machine only.
- **A plain binary** for a Pi or a VPS, with a systemd unit; TLS from Caddy, Tailscale, or Cloudflare Tunnel. pile
  refuses plain `http://` except to `localhost` and Tailscale's `100.x` addresses `[INFERENCE: a choice, mirroring
  the https-only rule at PLAN-sync.md:638-639]`.
- No email unless a provider's webhook is pointed at an inbox sender URL.

### 5.3 No server

Unchanged: **Another S3 bucket…** (any S3 that honours `If-None-Match`, checked by the connection test,
`PLAN-sync.md:461-465`) and a folder. What changes is **Sign in with Cloudflare**: it would always install the server,
and the per-device token minting (`DEVICE_SCOPES`, `cloudflare.rs:52-55`, `Connection::invites`, *Clean up*) goes once
your bucket has moved (decision 5). A clean cutover; two ways of adding devices on Cloudflare would be twice the code.

### 5.4 Updates

The app carries the server build. When the app needs a newer server, Settings says so and **Update** asks Cloudflare
for consent again (`workers-scripts.edit`), uploads, checks `/v1/hello`, revokes. Updates should be rare: the server
is small, and old servers keep working with new apps for everything they already did.

The alternative that avoids the consent: since 2026-09-15 Cloudflare has **per-Worker roles**; a token with *Editor* on
just pile's Worker can deploy it and nothing else ([changelog](https://developers.cloudflare.com/changelog/post/2026-09-15-granular-worker-permissions/)).
I'd still not keep one, for two reasons:
- Deploying "a Worker that has bindings to … R2 … needs Editor access to the Worker. You do not need separate
  permissions on the bound resources" ([Workers roles](https://developers.cloudflare.com/workers/authorization/workers/)).
  So a leaked Editor token could re-bind pile's Worker to **any other bucket in your account** and read it
  `[INFERENCE from that sentence; not tried]`. On an account that hosts other things, that's the lasting reach you
  wanted gone.
- Minting it needs `account-api-tokens.write` again, and the first weeks show per-Worker tokens failing in Wrangler
  ([community thread](https://community.cloudflare.com/t/individual-workers-editor-api-token-returns-http-401-on-worker-deployments-and-vers/968127)).

On your own machine: a new Docker tag (`:1` follows protocol 1), or a new binary.

### 5.5 When the server is down

- Writing never waits: devices write locally and sync later, as offline (`PLAN-sync.md:16-17`).
- Settings → Sync: "pile's server isn't answering since 14:02." Joining, removing, shares and the inbox wait.
- Your data isn't behind it. The bucket is the same format, so a device can always connect straight to the bucket
  with a key made in Cloudflare's dashboard (Another S3 bucket…), and recovery works without the server (§6.2).
- A Worker deleted by accident is put back by **Update** (it finds its device list in `s/`).

---

## 6. Moving `pile-j0urnal1`, and the recovery kit

### 6.1 The move

```mermaid
flowchart TD
  a["Mac and iPhone on the new pile build<br/>(still syncing with their own tokens)"] --> b["Mac: Settings → Sync → Install pile's server<br/>one Cloudflare consent"]
  b --> c["Worker uploaded and bound to pile-j0urnal1<br/>Mac registers with the owner key"]
  c --> d["Mac switches to the server<br/>nothing re-sent: sync state is keyed by the encryption key"]
  d --> e["Mac shows a QR code marked 'has the key'<br/>iPhone scans, joins, switches"]
  e --> f["Mac deletes both old tokens<br/>(same consent, or a second one)"]
  f --> g["Done: no token in your account,<br/>no bucket key on any device"]
```

*What it shows:* one sitting at the Mac with the phone in hand; nothing in the bucket moves.

- **Nothing is re-uploaded.** The sync state file is named by a hash of the encryption key, not the endpoint
  (`lib.rs:380-381`), so switching from R2's S3 endpoint to the server keeps every device's place.
- **The consent** for the move asks `account-settings.read` and `workers-scripts.admin` (a new Worker; Editor can't
  create one); the finish asks `account-api-tokens.write` alone, to delete the two old tokens (`pile · <device> · <date> · <id>`, found by name as
  *Remove* does today, `PLAN-sync.md:493`). If the iPhone hasn't moved before the consent's token expires, the Mac
  asks again to finish; or you delete them in the dashboard and pile checks they no longer work.
- **The lock** on `c/`, `o/`, `j/` stays as it is. `s/`, `i/` and `p/` are new and unlocked (invites expire, inbox
  items are taken, shares are unshared).
- Devices from before (old links, `j/` notes) still show in Devices from the bucket's notes, as today.

### 6.2 Recovery

Today: words → sign in with Cloudflare → pick the bucket → a new token (`PLAN-sync.md:567-576`). With the server:

1. Type the words (checked offline, as today).
2. **If the server answers** (its address is on the kit, and can be found from the bucket name): register this device
   with the owner key derived from the words. No Cloudflare sign-in, and it works on the iPhone too, which today has to
   go through a dashboard token (`recovery-kit.md` §4.4).
3. **If it doesn't** (deleted, account changes): sign in with Cloudflare (`account-settings.read`,
   `workers-scripts.edit` for a fresh setup code on a Worker that's there; `workers-scripts.admin` to put a new one
   up), pick the bucket, the words must open the pile (`opens_pile`, as today), and pile
   **re-deploys the server**, which finds its list in `s/`. So yes: recovery re-deploys the server, only when it's gone
   or older than the app.

**This changes what the words are worth, and needs a decision (decision 6).** Today the words alone don't reach the
bucket: "someone would also need the Cloudflare account" (`recovery-kit.md` §2). If the server registers a device on
the words alone, the words become the whole credential. My proposal: a registration by the words **waits 48 hours**,
every device on the list is told ("A device is being added with your recovery words. Not you? Cancel."), and any
device can approve it at once. With every device lost, the wait is the price; signing in with Cloudflare skips it
(pile uses that consent to tell the Worker, as an update does, §5.4). The wait applies only when the list already has
devices: the first device after installing the server registers at once. The alternative is keeping today's rule:
words plus a Cloudflare sign-in, always.

### 6.3 The kit

One line added: **Server: `https://pile-j0urnal1.<subdomain>.workers.dev`**. Not a secret. Kits printed before still
work (step 3 above needs only the account and bucket they already show). The words don't change: same key.

---

## 7. Shares and the inbox, on the same server

### 7.1 Shares

R2 makes a whole bucket public or none of it ([public buckets](https://developers.cloudflare.com/r2/buckets/public-buckets/)),
which is why `sync-offering.md` §4 needed a second bucket and a domain. The server removes that problem: it reads
`p/` and serves it; the bucket stays private.

- **Publishing** (built, 2026-10-30): the device renders the page (static HTML, no JavaScript, images beside it,
  `PLAN-roadmap.md` on sharing) and `PUT`s it as `/v1/o/p/<id>/index.html` with its images beside it. The id is 128
  random bits (26 base32 characters), never derived from the note, so it can't be guessed or linked back. Address:
  `https://<server>/p/<id>/`.
- **Served with**: `X-Robots-Tag: noindex` (unless the share's `indexable` flag is there), `Referrer-Policy:
  no-referrer`, a Content-Security-Policy allowing no scripts, `Cache-Control: no-cache` with an ETag. Only devices
  list `p/`.
- **Unsharing** (`DELETE /v1/shares/<id>`) writes the share's tombstone, then removes its files: 404 at once and for
  good, whatever lands later. A re-share gets a new id.
- Shared pages are plaintext by design: the server and Cloudflare can read what you published.

### 7.2 The inbox

Clips, links, emails and webhooks arrive while every device is closed, so something online must take them; and it
mustn't be able to read them afterwards.

- **The inbox key**: an X25519 key derived from the encryption key (`derive_key("pile inbox v1", key)`). The server
  gets only its public half (at setup). Every device, including ones added later and a recovered one, can open the
  inbox without re-sealing anything; the words cover it.
- **Sealing**: HPKE (RFC 9180, X25519 + ChaCha20-Poly1305, base mode) ([RFC](https://www.rfc-editor.org/rfc/rfc9180.html)),
  a standard with test vectors, in `pile-protocol`. (libsodium's sealed boxes do the same job,
  [libsodium](https://libsodium.gitbook.io/doc/public-key_cryptography/sealed_boxes); HPKE is the standard one.)
  Judged against sealing to each device's key: that makes N copies and leaves new devices unable to read old items.
- **Where items wait**: `i/<time-ordered id>`. A device takes one by writing a write-once claim (`i/<id>.taken`), so two
  devices never import the same clip twice; then writes it into the pile as a page and deletes the item.
- **Senders**: a device makes a sender (`POST /v1/senders`: "Browser clipper", "Shortcut", "Readwise webhook") and gets
  a URL with a 128-bit token, revocable in Settings. Each item records which sender sent it.

| Who fetches the article | What the server sees | Verdict |
|---|---|---|
| **The browser clipper** (an extension; or the share sheet on iPhone) | Nothing: it seals in the browser with `pile-protocol` built to wasm, before sending | **For articles.** It has the page as you saw it, logged-in and paywalled pages included |
| The server fetches the URL | The URL and the whole page; runs fetches for anyone holding a sender token | **No.** Server-side fetching is a classic SSRF risk, and many sites block cloud addresses `[INFERENCE]` |
| **The device, later** (the inbox holds only a link) | Nothing if sealed by the sender; the URL if it came by email | **For bare links** (email, Shortcuts): the Mac fetches when it takes the item in, as your action, not the agent's (the agent's network stays off, `heptabase/reading-ai.md` L5) |

A clip becomes `reading/<slug>.md` with the frontmatter your Obsidian clippings already use (`title, source, author,
published, created, description, tags`, `reading-ai.md` L5), linked from today's page.

- **Email** works only with a domain onboarded to Cloudflare's Email Routing in the same account (MX records); then
  `inbox@yourdomain` routes to the Worker's `email()` handler, which seals the raw message at once. Inbound messages up
  to 25 MiB ([limits](https://developers.cloudflare.com/email-service/platform/limits/)); on the free plan a large one
  may exceed the 10 ms CPU limit, which that page warns about. Email arrives in plain text, so Cloudflare and the
  Worker see it in passing; that's said on the screen that turns it on. Without a domain: no email (or a `pile.quest`
  address relayed by Sahil, who'd then see mail in passing; decision 8).

---

## 8. The hosted pile Sync, later

Same `pile-server` core; a hosted build adds what the personal one doesn't have:

- **Accounts and payment** (email sign-in, receipts, "paid until"), a separate module (`sync-offering.md` §2.2).
- **Tenants**: every request names its tenant in the path (`/t/<tenant>/v1/…`) and is checked against *that tenant's*
  device list, so a device of A can't sign for B. Storage goes through a per-tenant `Bucket`: bindings are fixed per
  Worker, so a bucket per user (the recommendation in `sync-offering.md` §2.2, for per-user locks and deletion) means
  the S3 API from the Worker with a parent key in its secrets; one Durable Object per tenant for the doorbell
  (`idFromName(tenant)`), which isolates them by construction.
- **Bytes around the Worker**: at hosted scale, devices get R2 temporary credentials scoped to their bucket and
  actions (§4.6), so the Worker signs credentials instead of carrying every byte. The protocol's `hello` says which
  mode a server uses; the app supports both.
- **Tests**: every rule of §4.3 run as tenant B against tenant A's names, refused.

---

## 9. The plan

| Phase | What | Done when | Effort `[INFERENCE]` |
|---|---|---|---|
| **0. Check Cloudflare** | Against a throwaway account: upload a Rust Worker with OAuth `workers-scripts.edit`; R2 binding `put` with `If-None-Match: *` refuses a second write atomically (two at once); the bucket lock binds the binding; CPU per proxied 32 MiB write on the free plan; `workers.dev` subdomain creation; whether OAuth can grant the per-Worker roles | Each answered in this file | 1–2 days |
| **1. Device list, QR, storage gate** | `pile-protocol`; `pile-server` core; `pile-server-native` over a folder; `ServerStore` in `pile-sync`; invites, join, remove; Settings → Devices through the server; the QR code | Two devices sync through a native server in tests; a removed one is refused; the bucket holds nothing readable | 2 weeks |
| **2. Cloudflare build and your move** | `pile-server-worker`; setup and update in `cloudflare.rs`; moving a bucket (§6.1); recovery with the server (§6.2); the kit line; per-device minting removed | `pile-j0urnal1` runs through your Worker, no tokens left in the account | 1–1.5 weeks |
| **3. Doorbell** | Durable Object hub, native hub, the app's socket while in front, slower polling | Mac → iPhone in about a second in a test; idle sockets cost nothing | 1 week |
| **4. Docker** | Image, setup code, `docs` page | `docker run`, scan, sync | 2–3 days |
| **5. Shares** | `/v1/shares`, `/s/`; the renderer is its own piece of work (`PLAN-roadmap.md`) | A note shared, viewed, unshared | 1 week + renderer |
| **6. Inbox** | Inbox key, HPKE, senders, claims, taking items in as `reading/` pages; Shortcut first, clipper extension next; email if a domain | A clip from the phone lands as a page on the Mac | 2 weeks |
| **7. Hosted** | Tenants, accounts, temporary credentials | `sync-offering.md` §2.5's plan | Its own project |

Phases 1–3 are the useful core: they end per-device tokens and the 30 s wait. 4–6 are independent of each other.

**Tests** (in the existing harness; nothing needs Node):
- `pile-protocol`: signing vectors (the same file a TS clipper would check against), invite encode/decode and its size
  (≤ 152 bytes), RFC 9180's HPKE vectors.
- `pile-server` core over an in-memory bucket: every row of the name-rules table allowed and refused; invites expired,
  used, raced, guessed; removal; replay outside the window; versions.
- `pile-sync/tests`: a **stand-in server** (`pile-server-native` over a temp folder, on a random 127.0.0.1 port, as
  `test_http.rs` does for its fakes) and `common::travels` through `ServerStore`
  (`tests/common/mod.rs:79-139`), with `seen` reading the folder to show nothing readable; `simulation.rs` and
  `faults.rs` with the server as the store (down mid-push, a lost 201, a device removed mid-sync); `joining.rs` by QR;
  `recovery.rs` by words, the wait, and cancel.
- `cloudflare/tests.rs`: the stand-in Cloudflare learns the Workers upload and subdomain calls; setup, update, undo
  (Worker and bucket removed), a scope left out.
- `crates/pile/tests/sync_connect.rs`: Install, the QR code shown, Devices through the server, Remove.
- Real Cloudflare, `--ignored` with a variable (as `PILE_S3` does for MinIO, `tests/s3.rs`): deploy, travel, remove,
  undo. The Worker build is kept thin enough that this smoke test is its main test.

The main agent should run, once code exists: `cargo test -p pile-sync -p pile-server -p pile-protocol`,
`cargo test -p pile --test sync_connect`, and the wasm build of `pile-server-worker`.

---

## 10. Decisions for Sahil

1. **Rust for the server** (one core, a Worker build and a native build), or TypeScript? I'd say Rust (§3.2).
2. **Bytes through the server** (no key anywhere, removal immediate), with temporary credentials only for the hosted
   service later? I'd say yes (§4.6).
3. **Updates by consent each time**, not a kept per-Worker token? I'd say consent: a per-Worker Editor token can
   re-bind the Worker to your other buckets (§5.4).
4. **Who may remove a device**: any of your devices (simple; a stolen one can remove others, which you undo), or only
   with the Mac's approval?
5. **Sign in with Cloudflare always installs the server**, and the per-device token code goes after your move? (The S3
   and folder paths stay.) I'd say yes.
6. **The recovery words alone register a device after a 48-hour wait** with every device told, or words plus a
   Cloudflare sign-in as today (§6.2)?
7. **The address**: `pile-<id>.<subdomain>.workers.dev` by default, your own domain optional? (It's the share
   address too.)
8. **Email into the inbox**: only for people with a domain on Cloudflare, or also through a `pile.quest` relay that
   sees mail in passing?
9. **Licence of the server**, already open in `sync-offering.md` §1.3 q3: Apache-2.0 like the app, or AGPL.

## Sources

Read 2026-10-29 unless noted.

- Cloudflare Workers: [limits](https://developers.cloudflare.com/workers/platform/limits/), [pricing](https://developers.cloudflare.com/workers/platform/pricing/),
  [cold starts](https://blog.cloudflare.com/eliminating-cold-starts-with-cloudflare-workers/),
  [rate-limit binding](https://developers.cloudflare.com/workers/runtime-apis/bindings/rate-limit/),
  [Workers roles](https://developers.cloudflare.com/workers/authorization/workers/),
  [per-Worker roles changelog](https://developers.cloudflare.com/changelog/post/2026-09-15-granular-worker-permissions/),
  [per-Worker token failures](https://community.cloudflare.com/t/individual-workers-editor-api-token-returns-http-401-on-worker-deployments-and-vers/968127)
- Cloudflare API: [upload a Worker](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/methods/update/),
  [workers.dev for a script](https://developers.cloudflare.com/api/resources/workers/subresources/scripts/subresources/subdomain/methods/create/),
  OAuth scope catalog: [`workers-sdk/…/cf/scopes.ts`](https://github.com/cloudflare/workers-sdk/blob/main/packages/workers-auth/src/cf/scopes.ts)
- Durable Objects: [pricing](https://developers.cloudflare.com/durable-objects/platform/pricing/)
- R2: [Workers API](https://developers.cloudflare.com/r2/api/workers/workers-api-reference/),
  [temporary credentials](https://developers.cloudflare.com/r2/api/s3/temporary-credentials/),
  [presigned URLs](https://developers.cloudflare.com/r2/api/s3/presigned-urls/),
  [bucket locks](https://developers.cloudflare.com/r2/buckets/bucket-locks/),
  [public buckets](https://developers.cloudflare.com/r2/buckets/public-buckets/)
- Email: [routing setup](https://developers.cloudflare.com/email-service/get-started/route-emails/),
  [limits](https://developers.cloudflare.com/email-service/platform/limits/)
- workers-rs: [repository and README](https://github.com/cloudflare/workers-rs) (source read at `main`), crates.io
  `worker` 0.8.7; `workerd`: [README](https://github.com/cloudflare/workerd)
- Deno Deploy: [pricing](https://deno.com/deploy/pricing), [Deno joining Cloudflare](https://deno.com/blog/cloudflare)
- AWS: [Lambda pricing](https://aws.amazon.com/lambda/pricing), [S3 pricing](https://aws.amazon.com/s3/pricing/),
  [API Gateway pricing](https://aws.amazon.com/api-gateway/pricing/),
  [S3 conditional writes](https://aws.amazon.com/about-aws/whats-new/2024/08/amazon-s3-conditional-writes/);
  cold starts: [lambda-perf](https://maxday.github.io/lambda-perf/) (data file of 2026-10-28)
- Fly.io: [pricing](https://fly.io/docs/about/pricing/); Hetzner: [price adjustment, 15 June 2026](https://docs.hetzner.com/general/infrastructure-and-availability/price-adjustment)
- Hono: [README](https://github.com/honojs/hono)
- Apple: [Secure Enclave keys](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave);
  Bitwarden: [push relay](https://bitwarden.com/help/configure-push-relay/)
- HPKE: [RFC 9180](https://www.rfc-editor.org/rfc/rfc9180.html); libsodium [sealed boxes](https://libsodium.gitbook.io/doc/public-key_cryptography/sealed_boxes)
- In this repo: `docs/PLAN-sync.md`, `docs/research/sync-release.md` §2.3, §3.4–3.5, `docs/research/sync-offering.md`
  §2.2, §4, `docs/research/recovery-kit.md`, `crates/pile-sync/src/{store,crypto,connection,cloudflare,lib}.rs`,
  `crates/pile-sync/tests/common/mod.rs`
