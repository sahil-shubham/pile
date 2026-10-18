# Strengths

- **Good cryptographic primitives and domain separation.** `crypto.rs:24-34,45-63` derives independent naming/sealing keys with BLAKE3, uses a fresh 192-bit XChaCha nonce, and binds the full logical object identity as AEAD associated data. `crypto.rs:98-123` pins wrong-key, wrong-name, and tamper rejection.
- **A sound publication order.** `lib.rs:202-230` uploads referenced snapshots, then the immutable log chunk, then the manifest. Thus an honestly behaving store never advertises data before the dependencies are written, and retrying before the manifest is harmless.
- **End-to-end checks do not trust S3.** `lib.rs:345-389` authenticates sealed bytes, checks snapshot content against its BLAKE3 object id, and checks chunk length. The log scanner additionally checks CRC/framing, sequence and state hashes before merge.
- **Local state is treated as a cache.** `lib.rs:162-171,252-259` can reconstruct the publication cursor from the latest own manifest after local sync-state loss, while `save_state` uses the core atomic/durable writer.
- **Transport credentials avoid accidental `Debug` disclosure.** `connection.rs:24-33` deliberately omits the secret and master key. S3 requests are signed and the default R2 constructor is HTTPS.

# Bugs/hazards (ranked P0–P3)

## P1 — A restored/corrupt state can silently fork one writer stream

**Evidence:** `device.rs:23-35` replaces malformed identity with a new ULID, but valid copied identities are accepted. `PLAN-sync.md:71-72` says first sync checks that the id is not already writing elsewhere; no such check exists in `pile-sync`. `lib.rs:229-234` treats an occupied manifest sequence as a benign state-restore collision and increments.

Two live devices with the same writer can publish different immutable chunks for the same logical offset. The loser ignores `put_new(false)` at `lib.rs:215`, nevertheless adds that chunk to its manifest, and then publishes under a higher sequence. Recipients open the winner’s old chunk under the loser’s manifest; at best history validation refuses the writer forever, and at worst later edits are permanently unpublishable under those occupied logical names.

Strong fix: give each installation a second random incarnation id, publish a write-once writer claim/session record, and refuse sync on a conflicting incarnation. At minimum, when `put_new` returns false, fetch/decrypt and require byte equality before advancing; never interpret a manifest sequence collision as sufficient proof that this process owns the writer.

## P1 — One damaged latest manifest can suppress all earlier recoverable state

**Evidence:** `lib.rs:282-305` selects exactly the lexically latest object per prefix before authenticating/parsing it; `InvalidData` is then silently skipped. `prune_own` keeps only three manifests (`lib.rs:270-275`).

If an interrupted folder carrier exposes a partial latest manifest, or a malicious/flaky bucket corrupts it, every receiver ignores that writer even though earlier retained manifests are valid. More seriously, a bucket operator can replay an older valid manifest, hide newer manifests/chunks, or delete all three; there is no authenticated monotonic receive cursor on the client, so rollback is undetectable and a fresh device can be given an arbitrarily old history.

Strong fix: enumerate each writer’s manifests newest-to-oldest and accept the newest authenticated, self-consistent one; persist per-writer highest authenticated sequence/hash and reject rollback/equivocation. Do not prune the last known-good generation until successors and referenced objects are known durable.

## P1 — First-sync preparation is marked complete after per-file failures

**Evidence:** `lib.rs:138-153` converts open/close errors into `report.problems`; `lib.rs:158-162` unconditionally sets `state.prepared = true`. The walker also silently caps itself at 100,000 files (`files.rs:54-74`).

A transient permission error, non-UTF-8 page, failed log close, or a pile beyond the cap means some Markdown pages never receive a v2 base. Because the flag is durably saved after the run, later syncs never retry preparation; those pages have no own-writer log directory and are omitted forever until somebody opens them manually. This is a direct “reported once, then forgotten” data-availability bug.

Strong fix: make preparation return completeness and set `prepared` only when the entire traversal completed without errors/truncation. Better, remove the global boolean and make preparation idempotent per page, with a durable per-page success marker or retry all pages lacking a base.

## P1 — Existing-object responses are trusted without checking content

**Evidence:** both chunk and snapshot publication discard the boolean from `put_new` (`lib.rs:213-217,246-250`). The manifest then claims the intended `(offset,len)` and object set regardless of which bytes occupy the deterministic name.

This is triggered by an ambiguous network result followed by retry, a flaky carrier, a cloned writer, or malicious prepopulation by anyone holding the key/name key. If the occupied object is truncated or different, the manifest publishes a dependency it did not establish. Pull subsequently stalls or rejects, and this logical offset/object name can never be repaired because the protocol forbids overwrite.

Strong fix: define `put_verified(name, sealed, logical, plaintext_digest)`: on “already exists,” GET, authenticate under `logical`, and compare exact plaintext (or a collision-resistant digest). Only mutate the manifest after equality is proved; conflict must be a hard writer-integrity error.

## P2 — A truncated local remote log can be misclassified as already received

**Evidence:** `pull_doc` uses only file length as its durable receive cursor (`lib.rs:369-375`), and skips chunks where `offset + len <= have`. The append helper (`lib.rs:574-585`) fsyncs the file but not the newly created parent directories. Core log recovery may truncate/set aside damaged tails, but sync has no independent authenticated cursor.

After filesystem damage or core recovery truncates a corrupt tail, a later unrelated append/garbage can leave the file length at or beyond a chunk end. Sync then permanently skips the genuine immutable chunk, even though the bytes at that range are not authenticated as that chunk. Also, a crash after first creation is not guaranteed to persist the directory entry because parent directories are never fsynced.

Strong fix: store an atomic per-writer/segment receive ledger keyed by authenticated chunk identity/digest, verify any overlapping local range before skipping, write new segments via durable create/rename, and fsync each newly created directory.

## P2 — Probe cleanup can leave plaintext bucket fingerprints

**Evidence:** `connection.rs:64-78` writes literal `b"pile"` before key validation/use and only deletes after a successful GET. Any GET/delete failure returns early and leaves the object.

This contradicts the crate’s “everything leaves encrypted” boundary and lets a failed setup leave recognizable plaintext indefinitely. It does not reveal note contents, but it creates avoidable metadata and breaks the stated security invariant.

Strong fix: seal a random probe with the connection key, always attempt deletion in a finally-style path, and distinguish primary check failure from cleanup failure.

## P2 — Arbitrary non-TLS endpoints can receive S3 credentials

**Evidence:** `Connection::from_link` accepts arbitrary serialized endpoint strings (`connection.rs:108-113`), and `store` passes every non-`file://` endpoint directly to `S3Store` with the access key/secret (`connection.rs:51-60`). Unlike the agent endpoint code elsewhere, there is no HTTPS requirement.

A tampered link or user-provided connection containing `http://host` causes signed requests (including reusable access-key id and signatures) to traverse plaintext. The master key remains local, but transport credentials and bucket activity are exposed and active interception becomes possible.

Strong fix: parse the endpoint into a URL at the connection boundary; permit `https`, and permit `http` only for an explicit localhost/test constructor that cannot arrive through a production join link.

## P2 — Join links are bearer bundles with no expiry or least privilege

**Evidence:** `Connection` contains endpoint, bucket, key id, S3 secret, and master encryption key (`connection.rs:11-22`); `link()` hex-encodes the JSON without encryption or authentication (`connection.rs:101-105`). CLI join also accepts it as an argv argument (`sync.rs:307-313`), which commonly persists in shell history/process inspection.

Anyone who sees one copied link gets permanent read/write/delete bucket credentials and the content key, including after the intended device joins. AEAD correctly protects against outsiders lacking the key, but this onboarding design hands both trust domains to one replayable bearer secret.

Strong fix: use a one-time, expiring invite containing only an invitation secret; the joining device exchanges it over an authenticated channel for a pile key plus device-scoped, non-delete transport capability. At minimum, rotate/revoke the invite/token after join and do not support secret-bearing argv.

# Design

- **Rollback is outside the present integrity model.** AEAD proves “written by somebody with the key for this logical name,” not freshness. A bucket operator can hide/replay complete valid generations. A strong design makes the local highest-seen `(writer, seq, manifest hash)` part of the state machine and surfaces rollback instead of treating the bucket as the source of truth after cache loss.
- **The protocol relies on prose ownership rather than an enforced writer capability.** Every joined device has the same naming and sealing keys and bucket credentials, so any device can forge any writer’s manifest/chunks. Derive per-writer signing keys or use device keypairs and authenticated writer claims; manifest `writer` should be cryptographically bound to the prefix and signer.
- **Manifest validation is too late and too permissive.** `manifest.writer` is not checked against the hashed prefix, chunk ranges are not required contiguous/ordered/non-overflowing, and invalid segment names are silently skipped. Parse untrusted manifests into a validated type before any disk write, with bounded counts/sizes and checked arithmetic.
- **Garbage collection contradicts the append-only recovery story.** Everyday push deletes old manifests while chunks/objects are never collected. Keeping only three does not bound storage meaningfully but weakens recovery under partial replication. Prefer immutable checkpoints plus explicit, acknowledged GC as the plan itself promises.

# Craft

- `crypto.rs` is compact and uses the right APIs; however `Keys` should ideally zeroize the master-derived material on drop, and `Connection` clones long-lived plaintext secrets freely. This is defense-in-depth, not the primary bug.
- `to_hex` (`connection.rs:126-128`) performs one `format!` allocation per byte. Use the existing `hex` crate or a pre-sized formatter/table. This is small but unnecessary in link creation.
- `lib.rs:184-218` reads each growing segment in full and clones the entire manifest docs map twice (`before`, then comparison). Sync cost grows with lifetime history rather than newly appended bytes. Persist stable file identity/offset and seek only the suffix; compare a changed flag instead of cloning maps.
- `pull_doc` downloads every manifest-listed missing snapshot, including snapshots not required by newly consumed chunks (`lib.rs:342-365`). Large histories can perform substantial avoidable I/O; derive dependencies per chunk or fetch lazily during validated replay.

# Tests

- Existing end-to-end tests cover the happy path well: two-way convergence, idempotent quiet sync, open-page dispatch, same-path conflicts, opaque bucket bytes, and a real S3 write-once smoke test.
- There is no failure-injection store. Add deterministic failures before/after object PUT visibility, ambiguous PUT success, stale LIST, missing GET after LIST, partial folder object, delete failure, and crash after each push/pull persistence step.
- Add cloned-writer tests at the transport layer. The core has a cloned-history rejection test, but sync must prove it detects the conflict before publishing a manifest that references somebody else’s chunk.
- Add adversarial manifest tests: forged writer/prefix mismatch, unsorted/overlapping/overflowing ranges, huge lengths/counts, bad latest with valid previous, stale replay after a newer sequence, missing dependencies, and authenticated-but-wrong object contents.
- Add durability tests that kill/recreate Sync around: object uploaded; chunk uploaded; manifest uploaded; pruning; local append; local state save. Assert eventual convergence and no permanent skip.
- Crypto tests should pin nonce uniqueness over many seals, malformed/truncated envelope rejection without panic, cross-type domain separation, and explicit rollback expectations (currently absent because freshness is not represented).

# Top 5 changes

1. Enforce unique writer incarnation/ownership and fail hard on cloned-writer or occupied-object content conflict.
2. Add authenticated monotonic receive state; fall back to prior valid manifests and detect rollback/equivocation.
3. Make first-sync preparation retryable and complete; never persist `prepared` after any skipped/failed page or traversal cap.
4. Verify immutable dependencies on `put_new(false)` and before treating local ranges as received; use a durable receive ledger.
5. Replace permanent bearer join bundles with one-time device enrollment and scoped credentials; require HTTPS outside explicit local tests.
