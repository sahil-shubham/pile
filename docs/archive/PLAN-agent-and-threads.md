# pile agent + threads: M3 talk about files, M4 proposals and review

Status: **Plan, rev 2 (2026-10-08).** Part of `PLAN-roadmap.md`. Interaction model from Delta (`docs/research/delta.md`),
mechanics from fx and ACP (`docs/research/fx-paperoll-acp.md`), the reason for all of it from the old pile's
co-editing post-mortem (`docs/research/old-pile-and-openrouter.md` §1.6). Rev 2: engine decision (§4, from
`docs/research/agent-engine.md`), selection-first entry (§7), transcript on pile-ui instead of gpui-component.

## The model in one paragraph

You edit files. You talk in threads. A thread is a conversation with references to files (and spans of them). The
agent reads through tools you can see and changes nothing directly: it sends **proposals** (edits or new files),
which you review hunk by hunk. Accepted hunks are applied by the editor as normal edits, so they sit in your undo
stack and there is only ever one writer. Delta gets separation from isolated git worktrees; pile gets it from the
proposal boundary, which works for one-off files outside any repo and needs no checkout machinery.

```mermaid
sequenceDiagram
  participant U as You (editor)
  participant T as Thread panel
  participant A as Agent loop
  participant M as Model endpoint
  U->>T: ⌘L "tighten this section" (file + selection attached)
  T->>A: prompt(thread, message, attachments)
  A->>M: stream chat/completions
  M-->>A: tool_call read_file
  A->>U: CallTool read_file — app reads the open buffer, not disk
  A->>M: tool result, continue
  M-->>A: tool_call propose_edit
  A-->>T: Proposal card (2 hunks)
  U->>U: keeps typing elsewhere in the file
  T->>U: y on hunk 1 → editor transaction (undoable)
  T->>A: next prompt carries "hunk 1 accepted, hunk 2 rejected: <comment>"
```

---

## 1. Nouns

| Noun | What | Home |
|---|---|---|
| **Thread** | Ordered log of turns; title; status (idle/running/needs-you/unread); references | `~/Pile/threads/<ulid>.jsonl` |
| **Turn** | One user message + the agent's response (text, tool calls, proposals), with usage | events inside the thread file |
| **Reference** | (canonical path, optional byte range + quoted text, content hash at attach time) | inside the turn |
| **Proposal** | A set of edits to one file, or a new file, from one tool call; per-hunk state | inside the thread file |
| **Comment** | Your note anchored to a span of a file, a proposal hunk, or a thread message; delivered with the next send | inside the thread file |

Derived, rebuildable: thread list (title, updated, status, referenced paths), "threads about this file", Inbox
(unread threads from routines/reminders). Built at startup by reading each thread file's first and last lines
(header + latest `meta` event); kept in memory; refreshed on write. No SQLite until a measured need.

## 2. Thread file format

Append-only JSONL, one event per line, `{"v":1,"t":"<type>","ts":"<rfc3339>",...}`. Writer is the app, one
writer per thread, appends with `O_APPEND` and `fsync` at turn boundaries.

| `t` | Fields |
|---|---|
| `thread` | id, created, model, first line only |
| `meta` | title, status, pinned, archived (latest wins) |
| `user` | turn id, text, references[], comments[] (delivered with this message), skill (if `/name`) |
| `assistant` | turn id, message id, final text (written at message end; partial text flushed every 2 s as `assistant_partial` for crash recovery) |
| `tool_call` | turn id, call id, name, args (redacted), permission decision |
| `tool_result` | call id, status, content or a handle to an out-of-band blob (`threads/<id>/blobs/<call>.txt` for results > 16 KiB, fx's `read_tool_result` idea) |
| `proposal` | proposal id, call id, path, kind (edit/create), base hash, edits[] |
| `hunk` | proposal id, hunk index, state (accepted/rejected/stale), comment |
| `request` | turn id, exact request body sent (key elided) — the privacy audit trail |
| `usage` | turn id, prompt/completion tokens, cost |
| `revert` | to turn id (later events before it are ignored on load; nothing is deleted) |

Human-readable export: ⌘K → "Export thread as markdown".

## 3. Context per request

Built fresh for each model call, in this order:
1. System prompt (pile's, short) + personal `~/Pile/AGENTS.md` + skill index (names + descriptions only; bodies on
   demand, M5).
2. Thread history since the last compaction summary.
3. For the new user message: references rendered as `<file path=… range=…>` blocks **read from the editor
   buffer** (unsaved state wins, as ACP's `fs/read_text_file` intends), plus delivered comments and hunk verdicts
   from the previous turn.

Size control: references over 32 KiB are attached as a handle plus outline (headings) and the agent reads ranges
by tool. Context meter shows used/limit. **Compaction** (manual `/compact` in M3, automatic at a threshold later):
the utility model summarises turns older than the last N into a `compaction` event that keeps user messages
verbatim and lists decisions/facts with turn ids (fx's approach, `fx-paperoll-acp.md` §A); originals stay in the
file and remain readable by the `thread_read` tool.

## 4. Agent engine and loop

### Decision: our own loop, not zeroclaw

Evaluated (`agent-engine.md` §1–3): zeroclaw, rig, Codex `codex-rs`, goose, Zed's agent crates, async-openai,
genai, llm.

| Option | Why not (as pile's engine) |
|---|---|
| **zeroclaw** 0.8.5 | An agent *runtime*: daemon, 30+ channels, gateway, SOP engine, cron, SQLite memory, WASM plugins, its own fs/shell tools and security policy. Even `zeroclaw-api` pulls tokio; the workspace pins `rt-multi-thread`, `rust-version = 1.96`, rusqlite bundled (Cargo.toml:8–11, 112, 170). The embeddable `Agent` builder has ~50 fields and lives in an 11K-line file; permission prompts route through its `Channel` abstraction. ~26 MiB by its own docs. Its provider layer is good (`provider_extra` merged into every body) but isn't usable without its config/api crates |
| **rig** 0.44 (MIT) | Best library of the lot and the fallback: typed OpenRouter `ProviderPreferences` (`zdr`, `data_collection`, `require_parameters`), `with_base_url`, `additional_params`, and `rig-agent`'s sans-IO `AgentRun`. But it warns of breaking changes every release (0.34 → 0.44 in 7 months), and its message model would become ours |
| **Codex** | Responses API only (chat/completions deprecated), ~70 internal crates, shell/patch-centric |
| **goose** | `goose-agent` is 0.1.0-alpha; no extra-body support found in `goose-providers` |
| **Zed** `agent`/`language_model`/`open_router` | GPL-3.0-or-later, unpublished, coupled to Zed's project/settings crates |

pile needs one wire protocol (chat/completions + SSE + tools) against three kinds of host, host-owned tools and
permission prompts, JSONL threads, and the privacy invariant in a function it owns. That's ~500 lines of client and
~1,000 of loop, auditable and golden-tested. Borrowed ideas: rig-agent's serializable sans-IO run, zeroclaw's
`Tool` shape and compact skill loading, fx's steer and compaction.

### Shape

`pile-agent` has no GPUI dependency and the loop does no IO. It is a state machine the app drives:

```rust
pub enum Step {
    CallModel(Request),                        // app streams it, feeds deltas back
    NeedsApproval { call: ToolCall, request: PermissionRequest },
    CallTool(ToolCall),                        // app executes (reads come from open buffers)
    Done(StopReason),                          // EndTurn | Cancelled | MaxSteps | Error(..)
}

impl Run {                                     // Serialize + Deserialize: a crash mid-turn resumes from the log
    pub fn next(&mut self) -> Step;
    pub fn feed_delta(&mut self, d: StreamDelta) -> Vec<AgentEvent>;   // text, tool-call fragments, usage
    pub fn feed_approval(&mut self, call: CallId, reply: PermissionReply);
    pub fn feed_tool_result(&mut self, call: CallId, r: ToolResult);
    pub fn steer(&mut self, msg: UserMessage);                          // applied at the next model boundary
    pub fn cancel(&mut self);
}

pub enum AgentEvent {                          // shaped like ACP session/update, for the UI and the JSONL log
    TextDelta { turn: TurnId, message: MsgId, text: String },
    ToolCall { turn: TurnId, call: CallId, name: String, args: Value },
    ToolCallUpdate { call: CallId, status: ToolStatus, summary: String },
    Proposal(Proposal),
    Usage { turn: TurnId, usage: Usage },
    TurnEnded { turn: TurnId, reason: StopReason },
}

pub trait Tool {                               // zeroclaw's shape, minus its runtime
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn parameters_schema(&self) -> Value;
    fn permission(&self, args: &Value) -> PermissionRequest;   // what to check before running (§6)
}
```

Per turn: build context (§3) → `CallModel` via `chat_request` (`PLAN-providers-and-privacy.md` §2) → accumulate
text and tool-call fragments **by index** (Ollama sends whole calls, LM Studio fragments, some gateways repeat ids)
→ for each call: `NeedsApproval` if the rules say ask (§6), then `CallTool`, sequentially → loop until no tool
calls, `max_steps` (25), cancel or error.
- **Cancel** (⌘.): drop the stream, keep partial text, `Cancelled`.
- **Steer**: a message sent while running is injected at the next model boundary (fx's `steer`); tool work isn't
  thrown away as in Delta's interrupt.

### IO

A small `AgentIo` service owns a 1–2 thread tokio runtime used only for HTTP (reqwest + rustls, SSE parsing), or
`gpui-pre-reqwest-client` if spike S4 shows it's smaller. Parsed deltas cross to GPUI over
`futures::channel::mpsc` (bounded); a foreground task feeds the `Run` and the transcript. The loop itself never
depends on tokio, so it's tested synchronously with scripted deltas.

## 5. Tools (v0)

All paths are canonicalised, then checked against scope: **the vault**, plus **paths referenced in this thread**,
plus **directories the user granted** in this thread. The secrets deny list (`PLAN-providers-and-privacy.md` §7)
applies before scope.

| Tool | Does | Default permission |
|---|---|---|
| `read_file(path, start_line?, end_line?)` | Text from buffer or disk, line-numbered, ≤ 2k lines per call | allow in scope, ask outside |
| `list_dir(path, depth?)` | Names, sizes, kinds; gitignore-aware | allow in scope, ask outside |
| `search(query, path?, regex?)` | `grep-searcher` + `ignore` over scope; ≤ 200 hits | allow in scope |
| `propose_edit(path, edits[{old, new}])` | Proposal; each `old` must match exactly once in the current buffer | allow (it only proposes) |
| `propose_file(path, content)` | Proposal to create a file that doesn't exist | allow in vault, ask outside |
| `thread_search(query)` / `thread_read(id, range?)` | Other threads, by text; read a thread or blob | allow |
| `read_tool_result(handle, range?)` | Re-read a stored large result or compacted turn | allow |
| `skill_read(name)` (M5) | Load a skill body + list its files | allow |
| `reminder_*` (M6) | create/list/update/delete | create/update: confirm card; list: allow |
| `ask_user(question, options?)` | Structured question rendered as a card (base `Questionnaire` state) | allow |

Never proposable, regardless of rules: `~/Pile/.pile/**` (settings, keymap, state), anything in the deny list.

## 6. Permissions

- Rules in `settings.json` only, never in the vault or a repo (fx's anti-injection rule): 

  ```jsonc
  "permissions": {
    "read":    { "*": "ask", "~/Pile/**": "allow", "~/code/**": "allow" },
    "propose": { "*": "ask", "~/Pile/**": "allow" },
    "reminder": "ask"
  }
  ```
  Glob match, last match wins, decisions `allow | ask | deny`.
- `ask` renders inline in the thread with ACP's four options: *Allow once*, *Always allow* (writes a rule for that
  exact path or its folder, user picks), *Reject once*, *Always reject*. Keyboard: `1`–`4`. The turn waits.
- Unattended runs (routines, M6) never wait on `ask`: treated as reject, and the run records what it wanted.
- Every decision is logged in the `tool_call` event.

## 7. Thread UX (M3)

- Panel on the right (⌘J), `pile-ui::messages`: bottom-aligned `list()` with block-granular rows and memoized
  heights, append-only incremental markdown reparse on a background task, chunk commits coalesced (~100 ms), fade-in
  as paint only (Zeron's transcript design, `awesome-gpui.md` §2.3); base `TextView` per block. Top: title (auto
  from the first exchange via the utility model, F2 to rename), model chip with the endpoint badge, context meter.
  Tool calls collapse to one line. Bottom: composer (base `Textarea`, inline tokens for `@file`, `@thread`, `/skill`).
- **Start from a selection** (the primary entry): select text in a note → the selection popover
  (`PLAN-shell-and-editor.md` §4.3) → ⌘L to ask, or a verb (explain, summarize, continue, actionable), or ⌘⇧M to
  comment into the current thread. The span is attached as a reference with its quoted text.
- **Select inside the thread**: selecting text in an agent message and typing starts a reply quoting that span
  (Delta's comment-on-transcript), delivered with the next send.
- **Other starts**: ⌘L with no selection (whole file), ⌘⇧N (empty), Tab in the bar (Ask), `pile ask "…"` later.
  Starting never moves focus out of a dirty editor unless you press ⌘J.
- **Switch**: ⌘T (fuzzy over titles + first message, recent first, archived included), Ctrl-Tab MRU, ⌘[ / ⌘] history.
- **Per-file**: editor status bar shows "2 threads" for the current file; click or ⌘⇧J lists them.
- **Edit and revert**: editing your last message re-runs from there (Delta: edit discards everything after);
  "Revert to here" on any turn appends a `revert` event. Reverting does **not** undo accepted hunks in files;
  the card says so and links to the editor's undo.
- **Fork**: ⌘⇧↩ sends the composer text as the first message of a new thread that inherits this thread's references
  and a compaction summary. Delta only has subthreads via the agent; one keystroke is enough here.
- **Archive** (⌘W in the panel), reopen (⌘⇧T). Nothing is deleted from disk except by explicit "Delete thread".
- **Status**: running threads show a dot; a thread waiting on permission shows `needs you` in ⌘T and the dock
  badge count.

## 8. Proposals and review (M4)

### Shape

```rust
pub struct Proposal {
    pub id: ProposalId, pub path: CanonicalPath, pub kind: ProposalKind, // Edit | Create
    pub base_hash: Hash,           // hash of the text the agent last read (buffer at read time)
    pub hunks: Vec<Hunk>,          // Edit: one per {old, new}; Create: one hunk with full content
}
pub struct Hunk { pub old: String, pub new: String, pub state: HunkState } // Pending | Accepted | Rejected | Stale
```

Edits are `old → new` exact-match replacements, not line diffs, so they survive you typing elsewhere in the file
without any merge algorithm.

### Apply

- On review and again on accept, locate each pending hunk's `old` in the **current buffer**: exactly one match →
  applicable; zero or several → `Stale`.
- Accept = one undoable edit through the surface wrapper (`replace_range` on zorite-editor, a transaction on base
  `Editor`). zorite's `replace_range` doesn't emit `Changed`, so the wrapper marks the buffer dirty and schedules
  autosave itself. Accept-all = one undo group for all applicable hunks.
- `Create` writes through the normal atomic save path; if the file appeared meanwhile, the proposal becomes an
  `Edit` against it or `Stale`.
- Stale hunks are reported back on the next send ("hunk 2 no longer matches; current text around it: …") so the
  agent re-proposes. No three-way merge, no locks, no block ids.

### Review UI

- Proposal card in the thread: path, `+n −m`, hunk count, buttons. Enter opens review.
- Review view (⌘⇧R for all pending): the file in the editor with each hunk shown inline as a diff block
  (`similar` for word-level highlights, base `RangeDecorationCollection` to mark ranges, `gpui-base.md` §1).
  Keys in `Review` context: `j/k` next/prev hunk, `y` accept, `n` reject, `a` accept all, `c` comment on hunk,
  `e` edit the proposed text before accepting, Esc back.
- "Last turn" filter: only proposals from the latest turn (Delta's Last Turn diff base, `delta.md` §3).
- A file with pending proposals shows a margin marker and a status-bar count; you can keep editing it.

### Comments

- In the editor or a proposal or a thread message: select, ⌘⇧M (or just start typing in a proposal hunk), write
  a note. Comments are pending until the next send, then delivered as part of that user message with the quoted
  span, and shown as a gutter marker linked to the turn (Delta's model, `delta.md` §3).
- Anchors are (path, quoted text, byte range at creation). On delivery, the quoted text is re-located the same way
  hunks are; if gone, the comment is sent with its original quote and marked "text since changed".

## 9. Testing

- Agent loop against scripted SSE fixtures, synchronously (the `Run` does no IO): text only; tool call split across
  chunks by index; whole tool calls per chunk (Ollama); repeated ids; two tool calls in one response; mid-stream
  error; cancel mid-tool; steer during tool execution; serialize/deserialize mid-turn. Assert steps, events and the
  thread file contents.
- Thread store: reload after crash mid-turn (partial text recovered, turn marked interrupted); `revert` semantics;
  index rebuild equals incremental index.
- Proposals: hunk located once/zero/twice; user edit between propose and accept; accept-all with one stale hunk
  applies the rest; undo after accept restores exact text; create-when-exists.
- Permissions: last-match-wins precedence, deny list beats allow rules, settings path never proposable, unattended
  `ask` → reject.
- UI (headless harness): ⌘L → message → proposal card → `y` changes buffer and ⌘Z restores it.

## 10. Risks and open questions

1. **Exact-match edits and repetition.** Markdown repeats lines (list items, `---`). The tool contract tells the
   model to include enough context for uniqueness; ambiguity becomes `Stale` with a clear message. Measure the
   stale rate in dogfooding.
2. **Tool-calling quality on ZDR models.** The ZDR pool may not include the user's favourite first-party endpoints
   (`PLAN-providers-and-privacy.md` open question). The tool set is small to keep weaker models reliable.
3. **One writer per thread file, many threads running.** Several threads can run concurrently; each has its own
   file and its own task, so no shared writer. Proposals to the same file from two threads are independent and
   each hunk is checked against the buffer at accept time.
4. **Do we expose this loop over ACP** (`pile acp`) so Zed or other editors can use pile's agent and skills?
   Cheap with the ACP-shaped events; not before M4 is solid.
