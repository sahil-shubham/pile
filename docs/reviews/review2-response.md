# Response to review 2 (2026-10-19)

Every finding in `review2-sync.md` and `review2-app.md` was checked against the code before it was changed. Below:
the verdict, what changed, and the test that pins it. Each new test was shown to fail without its fix (by
reverting the fix, or running the test against the old code), except where marked "regression pin".

## review2-sync.md

| Finding | Verdict | Change | Test (`crates/pile-sync/tests/faults.rs` unless named) |
|---|---|---|---|
| P1 A restored or copied state forks one writer | Confirmed | The writer id is bound to the machine (Mac hardware UUID, iPhone `identifierForVendor`): a copied id becomes a new writer (`pile_core::device`). Every occupied name is read back and opened: a chunk must be this device's own earlier try, a snapshot byte-equal, a manifest equal plaintext; anything else stops publishing with an error naming both causes. Manifest numbers are never skipped. Each segment carries a chained digest; a cursor taken from the bucket is used only after local bytes match it | `a_second_device_syncing_as_the_first…` (two), `a_pile_restored_from_an_earlier_copy…` (state lost and kept), `a_write_that_went_through_but_was_reported_failed…`; `device::a_writer_copied_to_another_machine…` |
| P1 One damaged latest manifest hides earlier state; rollback undetectable | Confirmed | Manifests validated before use (writer and keyed prefix, number, names, contiguous checked ranges, bounds). Newest valid manifest per writer wins, damaged newer ones reported. Highest number taken per writer remembered: a lower one is reported as a rollback and not applied. 10 own manifests kept; the one just written never pruned | `a_damaged_newest_manifest…`, `a_bucket_rolled_back…`, `manifests_nobody_honest_wrote…` (10 forgeries) |
| P1 `prepared` set after per-page failures | Confirmed | `files::walk_all` (no cap, reports unreadable entries); `prepared` only when the walk and every page were clean | `a_page_that_cant_be_read_on_the_first_sync…` |
| P1 Occupied names trusted without content | Confirmed | Read-back verification (first row) | As first row |
| P2 Truncated local copy misread as received | Confirmed | Receive ledger per (writer, doc, segment); longer local files cut back, shorter or pre-ledger ones verified against the bucket's chunks and refetched; only whole chunks appended; new folders fsynced. Snapshots fetched per chunk (only those its records name) | `another_devices_history_cut_short_or_added_to…` (four kinds of damage; plain truncation already worked, the garbage cases failed) |
| P2 Probe leaves plaintext | Confirmed | `check_store`: a random probe sealed under an opaque name, delete always attempted, check and cleanup failures told apart | `the_probe_leaves_nothing_readable…` |
| P2 Non-TLS endpoints get credentials | Confirmed | Connections accept only `https://` or `file:///<absolute>`; the R2 account id must be letters, digits, `-` (a crafted one could point at another host). `S3Store::new` stays open for local MinIO tests | `a_token_is_only_ever_sent_over_https` |
| P2 Join links are permanent bearer bundles | Confirmed; partly fixed | The link is never on a command line (CLI asks with hidden input). One-time invites with scoped, non-delete tokens need Cloudflare's API: deferred, recorded in `PLAN-sync.md`. Interim: treat a link as a password; rolling the R2 token after a device joins cuts an old link off | — |
| Design: rollback outside the integrity model | Confirmed | Highest seen number per writer (P1 row 2). A fresh device can still be shown an old history: no trusted clock without a server; recorded | As above |
| Design: no enforced writer capability | Confirmed; deferred | Threat model recorded: the bucket is untrusted, your own devices are trusted. Per-device signing keys deferred (needs device enrolment, with invites) | — |
| Design: manifest validation too late | Confirmed | Validation before any disk write (row 2) | `manifests_nobody_honest_wrote…` |
| Design: GC contradicts recovery | Partly | 10 manifests kept, never the newest; chunks and objects are never collected (unchanged, as the plan says) | — |
| Craft: zeroize, hex, whole-segment reads, eager snapshots | Confirmed | Hex without per-byte allocation; push stats and seeks to the new bytes, a flag instead of map clones; snapshots per chunk. Zeroizing skipped (defence in depth) | crypto: truncated and made-up envelopes rejected without panic, 20,000 distinct nonces, one kind of object never opens as another |
| Tests: failure injection, cloned writer, adversarial manifests, durability, crypto | Done | `faults.rs`: a fault-injecting store (ambiguous PUT, missing GET, damage, rollback, failed delete) | 12 tests; 11 failed on the old code, the 12th guards a false alarm the new checks could raise |

Also found while fixing: sync state is per connection key (`.pile/sync/<writer>.<key>.json`), so moving to
another bucket sends everything there (`moving_to_another_bucket_sends_everything_there`); a segment that
disappears locally (a page without frontmatter renamed in the Finder) drops out of the manifest instead of
raising a fork alarm.

## review2-app.md

| Finding | Verdict | Change | Test |
|---|---|---|---|
| P1 Remote merge fsync blocks the UI | Confirmed | `Doc::incoming` (merge, nothing written) and `Doc::take` (record and save; refused if the text changed since). The writer hands the changes back and holds later commands until the page applies or drops them; the page polls off the UI thread, applies only if nothing was sent and the editor still reads what it sent, else drops and retries. Dropping, settling or closing calls a waiting take-in off: no deadlock. Thread places are written as soon as a merge lands | `pile-core/tests/sync.rs` (4: stale text refused, typing during a take-in logged after it as typing, a dropped take-in changes nothing, no hang on close); `pile/tests/devices.rs` (typing between request and answer, sent and unsent: nothing lost, nothing misattributed; thread places on disk after a merge) |
| P1 Keychain failures shown as success | Confirmed | A `Credentials` seam; `agent::set`/`remove_key` are tasks: the keychain first, then settings and the endpoint; on failure the old key stays and Settings shows the error | `settings.rs`: refused write keeps the old key and shows the error; refused removal keeps it across a relaunch; removal survives a relaunch |
| P1 Deleting a whole IME composition leaves its undo bracket open | Confirmed | `delete_from_elsewhere` commits the composition's bracket when no marked text is left; a partial removal keeps composing | gpui-base `test_delete_from_elsewhere_of_a_whole_composition_ends_it`, `…_of_part_of_a_composition_keeps_composing` |
| P2 Model verdict doesn't repaint while typing | Wrong as stated | GPUI redraws the window from its root on every frame and uncached views re-render (gpui-pre 0.3.9 `window.rs:3702`, `view.rs:476-487`); the field's notify redraws the page. The subscription was added anyway, so a cached page wouldn't regress | `settings.rs` counts the page's notifications per edit |
| P2 30 s scheduler runs in the background | Confirmed | One app-level controller: in front = any pile window active (iOS windows report resign/become active); sync on each transition, a single timer only while in front, coalescing kept, disconnect mid-run respected; per-window triggers and the redundant mutex removed | `pile/tests/sync.rs` on GPUI's clock: no syncs in the back, one per transition, coalescing, disconnect mid-run |
| P2 Partial failures shown as success | Confirmed | `Status.last` holds the time and the problems; Settings says "Synced at …" only when clean, otherwise the count and the first problem | `settings.rs`: one problem, a failure, two problems, then clean |
| P2 iOS replacement deletes the working key first | Confirmed | Add, or update on duplicate; other accounts for the URL removed only after; `AfterFirstUnlockThisDeviceOnly` set on every write (also moves older items onto it) | Not unit-testable without a real Keychain; the simulator suite runs it |
| P3 ZDR preview reads up to 64 MiB | Confirmed | 4 MiB cap, non-200 refused, body reading factored for tests; the list is advisory (enforcement is `Endpoint::request`) | `zdr::only_a_bounded_successful_answer_is_read` |
| Design: lifecycle, revision-safe merges, transactional credentials | Confirmed | Rows above | Rows above |
| Design: thread metadata persistence after a merge | Confirmed | Written when a merge lands | `devices.rs` |
| Craft: redundant mutex; typed status | Confirmed | Removed; typed | — |
| Craft: allocations while drawing | Partly | `fields()` isn't called while drawing (only on Tab); the model text copy was, and is gone | — |
| Craft: keychain accessibility class | Confirmed | `AfterFirstUnlockThisDeviceOnly` for the agent key (gpui-mobile) and the sync connection (pile-sync) on iOS | Locked-device behaviour needs the phone |
| Craft: link file kept while parsed | Confirmed | Unlinked right after reading, then parsed and kept; zeroizing skipped | `sync.rs`: a file that isn't a link is still removed |
| Tests: deletion matrix | Done | Seven gpui-base tests (around inserts, open bracket, redo, several cursors, reversed selection, character boundaries, auto-closed pairs). They found nothing beyond the IME bug: regression pins | gpui-base `test_delete_from_elsewhere_*` |

## Left open, with reasons

- **A device stopped by a fork error** (copied or restored) needs a new writer id to sync again; nothing offers
  that yet. A Settings action ("start this device afresh") is the obvious shape.
- **A merge record that fails after the page applied its changes:** the next save logs the other device's text as
  this one's. No text lost, authorship wrong; waiting for the record first would bring back the blocking round
  trip.
- **The final sync when the iPhone goes to the back** may be cut off unless the app asks iOS for background time;
  not yet verified on the phone.
- **Moving to another bucket** loses the history of devices that don't move with it (each device publishes only
  its own history).
