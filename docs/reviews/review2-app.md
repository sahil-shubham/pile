# Strengths

- **Sync network and bucket work is correctly off the UI executor.** `sync.rs:210-217` wraps `Sync::run` in `background_spawn`, serializes runs, and coalesces a request received while one is running. This is a good single-flight boundary rather than allowing timer/activation/button syncs to race.
- **Open-page dispatch is wired end to end.** `pile-sync/src/lib.rs:476-478` reports `ResourceBusy` pages, and `sync.rs:224-229` routes those paths to the owning `Pad::take_in_elsewhere`; the cross-module value is not silently dropped.
- **Remote edits preserve local authorship and UI anchors.** `pad.rs:1686-1720` flushes pending typing first, applies merge ops through editor “elsewhere” APIs, maps answer/thread anchors, updates ages with `None`, and resets `last_body` so remote bytes are not logged as local edits.
- **Secret presentation is thoughtful.** Sync links and secret keys use masked inputs (`settings_page.rs:150-156`), successful connect clears the in-memory fields (`:240-247`), and `Connection` has a redacted `Debug` implementation. The settings test pins that the agent key field clears.
- **The request-side ZDR invariant is centralized and tested.** `endpoint.rs:112-120` always adds `zdr: true`, `data_collection: deny`, and `require_parameters: true` for OpenRouter; this is stronger than relying on the settings preview.

# Bugs/hazards (ranked P0–P3)

## P1 — Remote merge fsync blocks the UI thread

**Evidence:** `pad.rs:1686-1697` calls `writer.take_in()` synchronously. `pile-core/src/writer.rs:85-94` documents and implements this as `wait.recv()`. Its worker runs `Doc::take_in`, which writes the merged page atomically and fsyncs the page/log (`doc.rs:415-425`).
**Scenario/impact:** after a 30-second sync pulls a large history—or on a slow/full/cloud-backed filesystem—the completion callback freezes every GPUI window until merge, rename, and fsync finish. Activation also invokes the same path at `pad.rs:345-355`, making foregrounding visibly hang.
**How a strong engineer writes it:** make take-in an async command/result tagged with the exact flushed editor revision; disable or queue local editor mutations only across the short handoff, then apply returned ops on the UI thread. Do not move just the `recv` to a worker without preserving the “body it last sent” invariant.

## P1 — Keychain failures are reported as successful settings changes

**Evidence:** `agent.rs:88-98` detaches `write_credentials` and immediately installs the supplied key in `AgentEndpoint`; `agent.rs:102-106` similarly detaches deletion and clears memory. `settings_page.rs:276-283` therefore displays `Saved.` based only on the synchronous return.
**Scenario/impact:** if the device is locked, entitlements/access groups are wrong, or Keychain Services returns any error, the key works for this process and the UI says it is kept, but it disappears after relaunch. Failed removal says “Key removed” while the credential can return on relaunch.
**How a strong engineer writes it:** return a task from set/remove, await the credential operation, mutate `AgentEndpoint` and display success only after `Ok`; keep the old endpoint/key on failure and surface the Keychain error.

## P1 — Deleting an entire marked IME composition leaves its undo bracket open

**Evidence:** `state.rs:1444-1464` maps an intersected `ime_marked_range` to `None`, but only suspends history and calls `map_delete`; it never commits/cancels the IME transaction. Normal IME termination explicitly calls `commit_transaction` in `replace_text_in_range` (`:4417-4419`, `:4523-4526`) or `unmark_text` (`:4296-4299`).
**Scenario/impact:** while a user is composing Japanese/Chinese text, a remote merge deletes that complete marked range. The platform now sees no marked text, so it need not send `unmark_text`; subsequent typing continues in the old pending transaction. Undo then groups unrelated later typing with the vanished composition, and selection snapshots can be restored from the wrong gesture.
**How a strong engineer writes it:** detect `had_mark && mapped_mark.is_none()`, explicitly finish/drop the composition transaction after `map_delete`, and add a test that marks text, remotely deletes all of it, types ordinary text, then checks one-step undo and marked-range state.

## P2 — Settings’ model verdict does not repaint while the user types

**Evidence:** `settings_page.rs:139-145` observes only global sync/endpoint/retention state. Unlike `quick_open.rs:258-262`, it never subscribes to the model `InputState`’s `InputEvent::Change`, even though `agent_section` computes the verdict from the current field at `settings_page.rs:577-580`.
**Scenario/impact:** after retention data has loaded, editing the model from a supported id to an unsupported one leaves the previous green verdict on screen until some unrelated global update or Save. A user can be told the unsaved model has a ZDR tools provider when it does not.
**How a strong engineer writes it:** subscribe to model changes in `SettingsPage::new` and `cx.notify()` the page, retaining the subscription with the others; add a UI test that types each model and asserts after every edit without relying on incidental tasks.

## P2 — The 30-second scheduler runs while the app is in the background

**Evidence:** `sync.rs:119-126` is an unconditional forever loop. There is no app/window-active gate, despite the module and plan promising “every 30 seconds while pile is in front.” Window activation adds extra sync requests (`pad.rs:345-355`) but does not suspend the loop.
**Scenario/impact:** on macOS, hiding pile or switching apps still performs R2 network requests every 30 seconds indefinitely. On iOS, any background execution time before suspension also starts requests that may be cut off, wasting battery/radio and contradicting the stated lifecycle policy.
**How a strong engineer writes it:** maintain one app-level foreground state, arm/cancel a single timer on transitions, sync once on foreground and once on background, and schedule the next 30-second tick only while foreground. Avoid one lifecycle trigger per window.

## P2 — Partial sync failures are displayed as a successful sync

**Evidence:** `pile-sync` accumulates page-specific failures in `Report::problems` (`lib.rs:306-325`) and still returns `Ok(report)`. `sync.rs:221-234` merely logs those problems, then records `Ok(current_time)`, so Settings says `Synced at …`.
**Scenario/impact:** a corrupt/unwritable page or missing pulled chunk can be skipped every cycle while the only user-facing status remains successful; stderr/Console is not visible in the app. This can leave devices divergent without any actionable warning.
**How a strong engineer writes it:** preserve partial-success detail in sync `Status` (count/paths and latest error) and render a warning; only show an unqualified “Synced” when `report.problems.is_empty()`.

## P2 — iOS credential replacement has a destructive failure window

**Evidence:** `vendor/gpui-mobile/src/ios/keychain.rs:14-17` deletes the matching item before calling `set_generic_password`, even though that helper already creates or updates atomically (security-framework’s `set_password_internal` uses `SecItemUpdate` on duplicate).
**Scenario/impact:** changing an API key while Keychain rejects the add (device state, entitlement, transient service error) permanently removes the working old key. The caller then also ignores the error as above.
**How a strong engineer writes it:** call `set_generic_password` directly using service+account identity. If account changes for a service, write/verify the new item first and only then remove the old explicitly.

## P3 — ZDR preview accepts a 64 MiB unauthenticated response

**Evidence:** `zdr.rs:69-91` fetches a public endpoint with a 15-second timeout but configures a 64 MiB response limit. The parsed data needed is only model ids and parameter names.
**Scenario/impact:** opening Settings can allocate/read tens of MiB from a remote response on the background pool, creating avoidable memory pressure, especially on iPhone. This does not bypass request-side ZDR enforcement.
**How a strong engineer writes it:** use a tight, justified bound (for example a few MiB), reject overflow clearly, and cache a successful result with a refresh policy.

# Design

- **Good invariant boundary:** `Endpoint::request` enforces privacy at request construction, while `zdr.rs` is only advisory UI. Keep that separation explicit; the live list must never become authorization logic.
- **Lifecycle should be app-level, not inferred from each Pad.** Today every window activation invokes sync, while the timer ignores foreground state. A small `SyncController` state machine (`Disconnected / ForegroundIdle / Running{again} / Background`) would make timing and transitions testable.
- **Open-page merging currently pays for correctness with synchronous exclusion.** The requirement that returned ops target the exact last-sent body is real, but `recv()` on UI is the wrong lock. Express document revision/sequence in the request and returned batch so stale application is structurally impossible.
- **Credential APIs need transactional semantics.** “Saved” should mean persisted, not queued. Carry async `Result` through the settings boundary and retain old in-memory state until durable storage succeeds.
- **Thread metadata mapping is structurally sound but persistence is delayed.** `map_page_threads` marks anchors dirty and normal saves persist them. Since `.pile/threads` is explicitly not transported yet, this is internally consistent, but a crash after a remote merge and before the next page save can leave stale metadata that must be refound on launch.

# Craft

- `sync.rs` uses `Arc<Mutex<()>>` in addition to the UI-owned `running` flag. Given all starts pass through `sync_now`, the mutex appears redundant; either document the second concurrency domain or remove it to keep one source of truth.
- `Status.last: Option<Result<String, String>>` stores display-formatted clock text, losing a typed timestamp and error structure. Store `Zoned`/an error summary and format in the view.
- `settings_page.rs` repeatedly allocates field lists and current values during render (`fields`, model `to_owned`). This is low-frequency UI work, but subscriptions should drive recomputation rather than incidental render dependencies.
- Keychain items use service/account identity correctly, and the generic-password default is non-synchronizing. However, neither the agent nor sync key explicitly documents/sets the iOS accessibility class. For unattended foreground sync, choose and pin a class deliberately (normally `AfterFirstUnlockThisDeviceOnly` or stricter according to product policy), and test locked-device behavior.
- `scripts/ios.sh --sync` responsibly uses a mode-0600 `mktemp` and trap, but it necessarily leaves the full bucket token/encryption key briefly in the app container. `take_link_file` saves before removal, which is the right ordering; consider unlinking immediately after read and zeroizing the buffer if this bootstrap remains.

# Tests

- Strong: `devices.rs` exercises a real headless window, pending local typing, remote heading/line edits, caret preservation, undo/redo, disk save, authorship, convergence, and no-op repeat.
- Strong: `settings.rs` uses an in-memory secret store and folder transport, avoiding real Keychain/network tests, and validates joining plus actual pulled content.
- Missing: a slow writer/fsync test or architecture test ensuring `Pad::take_in_elsewhere` never blocks the UI executor.
- Missing: deletion boundary matrix (before/after/inside/replacing local inserts), redo-overlap cases, multi-cursor selections, reversed selections, UTF-8 boundaries, auto-close pairs, and especially active IME composition deletion. Existing new tests cover only two basic delete/undo paths.
- Missing: scheduler tests for exact foreground/background transitions, single-flight coalescing, disconnect during a run, and no background periodic calls. Avoid wall-clock sleeps; use GPUI’s controllable executor clock.
- Missing: injected Keychain read/write/delete failures and relaunch semantics. The current settings test asserts only in-process state, so it cannot catch false durability.
- Missing: partial `Report::problems` surfaced in Settings and recovery on the next cycle.
- ZDR parser tests correctly cover duplicate endpoints and tools aggregation. Add oversized-body/status error coverage and, if availability matters, an explicit refresh test; do not use the live ignored network test as merge evidence.

# Top 5 changes

1. Replace synchronous `Writer::take_in` from UI callbacks with revision-tagged asynchronous merge/apply.
2. Await Keychain writes/deletes, preserve old state on error, and make iOS replacement non-destructive.
3. Correct IME transaction termination when a remote deletion removes all marked text; add a focused regression matrix.
4. Rebuild scheduling around explicit app foreground state and a cancellable single timer.
5. Surface partial per-page sync failures and subscribe Settings to model-input changes so status is truthful in real time.

