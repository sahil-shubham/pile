# Threads: ACP plumbing, comment anchors, workspaces, persistence

Research snapshot, 2026-10-12, for pile's threads design: a thread view with a diff of what the thread changed,
Delta-style queued comments, and agent edits landing through pile's editor.
Every claim has a URL or a `file:line` at a pinned commit. `[INFERENCE]` marks my own reasoning or guesses.
Nothing under `~/Pile`, `~/.claude`, `~/.codex`, `~/.fx`, `~/.pi` or Delta.app was opened; agent storage
formats come from public docs and source code.

**Sources (cloned under `~/ref/`):**

| Repo | Commit | Licence | Use for pile |
|---|---|---|---|
| `agentclientprotocol/agent-client-protocol` → `acp-spec` | `eaaf5df` (schema crate 1.11.0, 2026-10-09) | Apache-2.0 | Types and docs may be borrowed |
| `agentclientprotocol/rust-sdk` → `acp-rust-sdk` | `199532c` (crate `agent-client-protocol` 3.3.0) | Apache-2.0 | May be borrowed |
| `@agentclientprotocol/claude-agent-acp` → `claude-code-acp` | `fe8b69e` (v0.89.1) | Apache-2.0 | Reference |
| `zed-industries/codex-acp` | `296069e` (2026-07-22) | Apache-2.0 | Reference |
| `google-gemini/gemini-cli` | `9b6e026` | Apache-2.0 | Reference |
| `svkozak/pi-acp` | `04d0a15` | MIT | Reference |
| `vercel-labs/fx` | `2c7a4f8` | Apache-2.0 | Reference (Zig) |
| `hypothesis/client` → `hypothesis-client` | `b4d085a` | BSD-2-Clause | The anchoring algorithm may be ported, keeping the notice |
| CodeMirror `state` (`~/ref/codemirror/state`) | local copy | MIT | Already being ported as pile's `ChangeSet` (PLAN-editor D3) |
| Zed `crates/action_log`, `crates/acp_thread` → `zed-agent` | `fa1b94c` | **GPL-3.0** (`LICENSE-GPL` in each crate) | **Ideas only, no code** |
| Zed `crates/text` → `zed` | `f16f965` | GPL-3.0 | Ideas only |
| `openai/codex` (sparse) → `codex-rollout` | `ddb33e3` | Apache-2.0 | Reference |

---

## 1. ACP: what the protocol gives a threads view, and what agents actually do

### 1.1 Versions

- **Stable v1:** schema crate `agent-client-protocol-schema` 1.11.0, released 2026-10-09
  (`acp-spec/agent-client-protocol-schema/Cargo.toml:4`, `acp-spec/CHANGELOG.md`). The Rust SDK crate is at
  **3.3.0** (`acp-rust-sdk/src/agent-client-protocol/Cargo.toml:3`). The SDK's major version is not the protocol
  version, which is why `PLAN-v0-agent-platform.md` §1 wraps it.
- **v2 is still draft.** "The v2 protocol surface as a whole is still labeled draft, so gate v2 support behind
  explicit version negotiation and feature flags" (`acp-spec/docs/protocol/v2/migration.mdx:20`). Peers negotiate
  per connection, and both sides are told to keep v1 (`migration.mdx:8, 24-30`).

### 1.2 Tool calls: kinds, locations, diff content

- **Kinds (v1):** `read, edit, delete, move, search, execute, think, fetch, switch_mode, other`. The spec says they
  are "to help Clients choose appropriate icons" (`docs/protocol/v1/tool-calls.mdx:50-68`). Kinds are hints, not
  guarantees: an `execute` call can write files.
- **Locations:** `{path (absolute), line?}`, "enabling Clients to implement 'follow-along' features"
  (`tool-calls.mdx:318-337`). This is the only signal that is reliably present for every agent's edits (§1.4).
- **v1 diff content:** `{type:"diff", path, oldText (null for new files), newText}` (`tool-calls.mdx:272-295`).
  The spec does not say whether `oldText`/`newText` are the whole file or a snippet, and agents differ:

| Agent (ACP adapter) | What it sends as `diff` | Evidence |
|---|---|---|
| Claude (`claude-agent-acp`) | **Edit:** the tool's `old_string`/`new_string` snippet. **Write:** `oldText:null` plus the full new content. After the tool runs, a PostToolUse hook sends the final patch: a git patch to clients that negotiated it, the standard diff otherwise | `src/tool-calls/reporters/file-edit.ts:96-131` ("the input holds a snippet, not the file"), `:25-60`, `:133-150` |
| Codex (`codex-acp`) | One `diff` **per hunk**: context lines plus deleted lines as `oldText`, context plus inserted lines as `newText`. Deletes appear as `oldText:"[file deleted]"` | `src/thread.rs:3810-3848`, `:3436-3438` |
| Gemini CLI | Whole-file `originalContent` → `newContent`, with an `_meta.kind` of add/delete/modify | `packages/cli/src/acp/acpUtils.ts:55-72`, `acpSession.ts:290-296` |
| pi (`pi-acp`) | Snapshots the file before `edit` runs, then sends a structured `oldText`/`newText` diff "when possible" | `pi-acp/README.md:20` |
| fx (`fx acp`) | **No ACP `diff` blocks**: the diff is pushed as preview text | `fx/src/acp/prompt.zig:3155-3158` (`pushDiffBlock` → `pushText(.operational = payload.preview)`) |

  **Consequence:** v1 `diff` content is good enough to **display**, but it is neither an apply-able patch nor a
  reliable record of the file's before and after. pile cannot rebuild the agent's change from it. pile has to
  diff file states itself. The ACP diffs can be shown inline in the transcript as the agent's own description of
  each edit.
- **v2 diff:** `changes[]` with `operation: add|delete|modify|move|copy`, `path`/`oldPath`, `fileType` and
  `mimeType`, plus an optional `patch {format:"git_patch", text}` with absolute paths
  (`migration.mdx:482-505`). v2 "has no form for a snippet". An agent that knows only the snippet must either
  read the file before the tool runs or "send no diff until the change is done" (`migration.mdx:524-533`). The
  Claude adapter already follows this for v2 clients (`file-edit.ts:106-110`, `:144`).

### 1.3 Permission requests and modes

- **v1 `session/request_permission`:** `{sessionId, toolCall, options[{optionId, name, kind}]}`, where `kind` is
  one of `allow_once | allow_always | reject_once | reject_always` (`tool-calls.mdx:140-160, 225-231`). The
  outcome is `selected{optionId}` or `cancelled`.
- **v2** adds a required `title` and optional `description`, plus an optional `subject` of type `tool_call` or
  `command`. Agents should stop "stuffing permission prompt text into the tool call's title"
  (`migration.mdx:535-569`).
- **What this means for review:** in Claude's `default`/"manual" mode the adapter asks before each Edit/Write.
  Modes are `auto, default (manual), acceptEdits, dontAsk, plan, bypassPermissions`
  (`claude-code-acp/src/permissions/modes.ts:11-24`; the `acceptEdits` checks are in
  `permissions/options/filesystem.ts:16, 67`). So a permission request with the `old_string`/`new_string` diff is
  a **pre-write gate**: pile can show the proposed edit and answer allow or reject. Rejecting makes the agent's
  tool fail. It does not turn the edit into a held proposal [INFERENCE: from the option kinds; the adapter has no
  "defer" outcome].
- **Modes:** v1 has `session/set_mode` and `current_mode_update` (`docs/protocol/v1/session-modes.mdx:83-117`).
  **v2 removes them** in favour of `session/set_config_option` with `category:"mode"` (`migration.mdx:663-683`).
  fx maps `ask`→ask and `code`→auto (`docs/research/fx-paperoll-acp.md:33`).

### 1.4 Client `fs/*`: who actually routes writes through the client

The v1 spec says the fs methods "enable Agents to access unsaved editor state and allow Clients to track file
modifications made during agent execution" (`docs/protocol/v1/file-system.mdx:6`). Agents must check the
capability first (`:10, :29`), and on write the client "MUST create the file if it doesn't exist" (`:101`).
What agents do in practice:

| Agent | Calls `fs/read_text_file` / `fs/write_text_file`? | Evidence |
|---|---|---|
| Claude (`claude-agent-acp`) | **No.** The methods exist but nothing calls them. The v2 initialize advertises `fs: false` | `src/acp-agent.ts:8339-8347` has the only definitions; the sole callers are pass-through wrappers at `:2286-2291`. `src/v2/initialize.ts:27`; `src/v2/agent.ts:278-282` returns `never`. The maintainer, on issue #339: "Built-in tools write to disk directly" since v0.18.0 (PR #316), because of "stale buffers or different tool behavior or broken sessions" (https://github.com/agentclientprotocol/claude-agent-acp/issues/339) |
| Codex (`codex-acp`) | **No** (no `read_text_file`/`write_text_file` anywhere in `src/`). Codex applies its own `apply_patch` under its own sandbox | grep of `codex-acp/src` at `296069e`; `src/thread.rs:3405-3440` parses `apply_patch` input for display only |
| **Gemini CLI** | **Yes**, for paths inside the session root. It falls back to local disk for paths outside the root and for `~/.gemini`. Writes are whole-file content. Shell commands still write directly | `packages/cli/src/acp/acpFileSystemService.ts:26-34, 51-87`; wired when `clientCapabilities.fs` is set (`acpSessionManager.ts:127-131`); the edit tool writes through it (`packages/core/src/tools/edit.ts:997-998`) |
| pi (`pi-acp`) | **No**: "No ACP filesystem delegation (`fs/*`) and no ACP terminal delegation. pi reads/writes and executes locally" | `pi-acp/README.md:201` |
| fx (`fx acp`) | **No.** It parses `clientCapabilities.fs.readTextFile/writeTextFile` and stores the flags, but never reads them | `fx/src/acp/server.zig:2451-2458` (parse), `:2788-2789` (only assignment); no other `client_fs_*` reference in `src/` |

**v2 removes all of it.** The RFD (`docs/rfds/v2/client-filesystem-terminal-capabilities.mdx`, revised
2026-07-14) removes `clientCapabilities.fs`, top-level `clientCapabilities.terminal`, `fs/read_text_file`,
`fs/write_text_file` and all `terminal/*` methods (`:11, :41-54`). The stated reason: "it has not been widely
adopted ... many Agents are moving toward their own sandboxing and execution configuration" (`:13, :35`). The
replacement is "a special MCP server" (`:66`), with "configuration for Agent sandboxing and filesystem access" to
come later (`:68`). The migration guide confirms this (`migration.mdx:14, 53-54, 685-694`). **Verified: the notes'
claim is correct.**

### 1.5 Plans, sessions, replay, terminals

- **Plans (v1):** every `plan` update carries the complete entry list, and the client "MUST replace the current
  plan completely" (`docs/protocol/v1/agent-plan.mdx:79`). v2 adds `plan_update` with a `planId`, so a session
  can hold several plans, and a `cancelled` status (`migration.mdx:589-627`).
- **`session/load` (v1):** gated by `loadSession` (`session-setup.mdx:85-104`). The agent "MUST replay the entire
  conversation ... in the form of `session/update` notifications" (`:134`), compactions included (`:136-139`),
  and responds only when replay is done (`:189`). `session/resume` reattaches without replay (`:203-228`).
  **v2 removes `session/load`**: use `session/resume` with `replayFrom:{type:"start"}`
  (`migration.mdx:42-43, 631-649`). `session/list` and `session/close` become required (`:44-45, 659`).
- **Fork:** an RFD proposes `session/fork` "without polluting the user history" (`docs/rfds/session-fork.mdx:12-14`).
  The Rust polyfill forwards it behind `unstable_session_fork`
  (`acp-rust-sdk/src/agent-client-protocol-polyfill/README.md`).
- **Terminals (v1):** the client creates them (`terminal/create`, `output`, `wait_for_exit`, `kill`, `release`)
  and they can be embedded in tool calls as `{type:"terminal", terminalId}` (`docs/protocol/v1/terminals.mdx:115-140`).
  **v2 replaces this** with an agent-owned, display-only stream: `terminal_update` and `terminal_output_chunk`
  (`migration.mdx:69-70, 433`).
- **Background and queued work (v2):** `session/prompt` now acknowledges insertion of the user message and
  returns its `messageId`. Progress and completion arrive as `state_update` with `running | idle |
  requires_action` and a `stopReason` (`migration.mdx:257-293`). v1 "made replay, multi-client sessions,
  background work, and queued messages awkward to express" (`migration.mdx:279`). For triggered or background
  runs, pile's own `ThreadBackend` events should already have this shape: a run is idle, running or waiting on
  the user, independent of the request that started it [INFERENCE].
- **Roots:** `cwd` plus optional `additionalDirectories`. The root set "SHOULD serve as a boundary for tool
  operations" (`docs/protocol/v1/session-setup.mdx:350-378`). That is advisory only, so isolation has to come from
  the OS sandbox.
- **Client-provided tools:** MCP servers go in `session/new`. The **MCP-over-ACP** draft lets the client declare
  a server with `"type":"acp"` and serve its tool calls over the same connection, "without a second process or
  network endpoint" (`docs/rfds/mcp-over-acp.mdx`, elevator pitch). The Rust SDK ships a polyfill that bridges it
  to agents that only speak MCP over HTTP (`agent-client-protocol-polyfill/README.md`).

### 1.6 Attaching selections, and comments

- **Prompt content** can carry embedded `resource {uri, text|blob, mimeType}` blocks. The spec calls this "the
  preferred way to include context ... such as when using @-mentions" (`content.mdx:104-125`); it needs the
  `embeddedContext` prompt capability. `resource_link {uri, name, mimeType?, title?, description?, size?}` points
  at something the agent can fetch itself (`content.mdx:166-202`).
- **There is no standard for a range inside a resource.** Zed encodes a selection as
  `file:///abs/path?column=N#L<start>:<end>` with 1-based lines, or `zed:///agent/untitled-buffer#L..` for unsaved
  buffers (`zed-agent/crates/acp_thread/src/mention.rs:498-521`, GPL, convention only).
- **ACP has no review or comment concept.** A search of `docs/protocol` and `docs/rfds` for comment, review or
  selection finds only the unstable NES `nes/suggest {position, selection}` and `document/didOpen|didChange|didFocus`
  (`docs/rfds/next-edit-suggestions.mdx:142-246`; `docs/protocol/v1/draft/schema.mdx:600-640`). Those are about
  edit predictions, not threads. Comments therefore have to be **serialized into the prompt**: text, plus one
  embedded resource per anchored excerpt. Replies can be linked back through pile-assigned ids that the agent is
  asked to cite [INFERENCE; Delta documents replies "linked back to your comment" but not the mechanism,
  https://delta.dev/docs/agents/comments].

### 1.7 v2 at a glance (what pile's types must survive)

From `migration.mdx:10-16, 34-76`:
- **Prompt lifecycle:** the prompt response acknowledges the message; the turn ends with a `state_update`.
- **Updates are upserts** keyed by id: omitted = unchanged, `null` = cleared. `tool_call` is folded into
  `tool_call_update`, and `tool_call_content_chunk` is new.
- **Removed:** `fs/*`, `terminal/*`, `session/set_mode`, `session/load`, `current_mode_update`.
- **Structured diffs** (§1.2) and **permission title/subject** (§1.3).
- **Enums are open:** unknown values must be tolerated, and `_`-prefixed values are custom.

pile should model its thread events on v2's shapes now: ids on every message and tool call, upsert semantics,
explicit run state. A v1 agent is then an adapter that synthesizes ids [INFERENCE].

### 1.8 How pile could route an external agent's writes through its editor

| Route | Coverage | Cost | Fidelity | Verdict |
|---|---|---|---|---|
| **R1. Implement `fs/write_text_file` (+ `read_text_file`)** and apply each write as a transaction: diff old buffer → new content, `src: agent`. Zed does exactly this: it diffs into the buffer, ends the transaction with `BufferEditSource::Agent` and calls `action_log.buffer_edited` (`zed-agent/crates/acp_thread/src/acp_thread.rs:7088-7180`) | **Gemini only** among the five (§1.4); zero agents under v2 | Small: two handlers | Good where used: per-tool-call write, unsaved buffers visible to the agent | Implement it (cheap), but **never rely on it** |
| **R2. pile MCP server with `read_note`/`edit_note`/`write_note`**, passed in `session/new` (stdio or HTTP, or MCP-over-ACP once stable), while denying the agent's built-in write tools | Agents that let you deny their own tools. [INFERENCE] Claude permission rules can deny `Edit`/`Write`; Codex's `apply_patch` and every agent's shell can still write | Medium: an MCP server, per-agent configuration, prompt nudging | Best: edits arrive as intents with an expected old text, so pile can do precondition checks and exact ChangeSets | The **sanctioned v2 path** (`migration.mdx:692`). Good for pile's own tools and skills; incomplete as an enforcement mechanism |
| **R3. Let the agent write to disk, watch with FSEvents, and fold changes in as diffs** (`src: agent:<thread>`). This is what Zed's checkpoint/restore effectively relies on for agents like Claude: git checkpoints per user message (`acp_thread.rs:6354-6383, 6777-6810`), while the keep/reject action log only sees edits that came through `write_text_file` (`acp_thread.rs:7140-7173` are the only `buffer_edited` calls) [INFERENCE from those call sites] | Every agent, including shell writes | Medium: watcher, debouncing, diffing, mapping events to tool calls through `locations` and timestamps | Attribution is **ambiguous** if the user or another tool edits the same folder. Diffs are snapshot diffs, not intents. Races with live typing in the same note | Only acceptable **inside an isolated workspace**, where every change is the agent's by construction |
| **R4. Per-thread workspace** (APFS clone) as the agent's `cwd` and the **only writable root** in its Seatbelt profile. pile reads the workspace (R3 within it) and brings changes in through the editor | Every agent, every tool, including shell | Highest: clone, path mapping, bring-back merge UI. It is also the sandbox story (`PLAN-v0-agent-platform.md` §6-7) | Exact per-file before/after; per-turn snapshots possible | **The floor for external agents.** R1 and R2 refine it |

**Recommendation:** external agents always run in R4, with R3 watching inside the workspace. Advertise R1 (served
from the workspace overlay, so Gemini's writes become exact transactions) and offer R2 tools. Do not build any
review guarantee on R1 or on ACP `diff` blocks.

---

## 2. Comment and anchor durability

### 2.1 (a) CodeMirror 6 position mapping: exact for edits pile makes

- `ChangeDesc.mapPos(pos, assoc, mode)`: `assoc < 0` sticks to the character before, `>= 0` to the character
  after. `MapMode` is `Simple | TrackDel | TrackBefore | TrackAfter`; the tracking modes return `null` when the
  context is deleted (`codemirror/state/src/change.ts:6-16, 105-142`). `touchesRange` reports `true | "cover"`
  (`:147-155`).
- `RangeSet.map` keeps untouched chunks as they are and remaps touched ones (`rangeset.ts:283-305`). A range is
  **dropped** when it collapses with `startSide > 0 && endSide <= 0`, or inverts (`rangeset.ts:133-158`). The
  default `mapMode` for range values is `TrackDel` (`rangeset.ts`, `RangeValue.prototype.mapMode`).
- **What this gives pile:** a comment on an open document is a range in a `RangeSet<CommentId>`, mapped through
  every transaction, at O(changes) cost. It is exact for typing, undo, agent transactions and folded-in external
  reloads, because all of them are `ChangeSet`s (Invariant I2, `PLAN-editor.md:47`).
- **What it doesn't give:** CM6 silently drops ranges whose text was deleted. A comment must not disappear, so
  pile maps the endpoints itself and, when the whole range is deleted (`TrackDel` → `None`), marks the comment
  **orphaned** while keeping its quote [INFERENCE: a design choice, not a CM6 feature].
- **Edge behaviour:** comments should not grow when text is typed at their edges. Peritext: "if we insert text at
  the start or end of a link, or the start or end of a comment, then the major rich-text editors place the new text
  outside", whereas bold grows (https://www.inkandswitch.com/peritext/, Example 9). Comments may also overlap
  (Example 7). In CM6 terms: start `assoc = +1`, end `assoc = -1`. ProseMirror decorations behave the same by
  default ("By default, the decoration won't include the new content", `inclusiveStart`/`inclusiveEnd`,
  https://prosemirror.net/docs/ref/#view.Decoration^inline).

### 2.2 (b) CRDT relative positions (Yjs, Automerge) and Zed/DeltaDB anchors: identity-based

- **Yjs `RelativePosition`** is "fixated to an element in the shared document and is not affected by remote
  changes". It returns `null` "if the relative position cannot be referenced, or the type is deleted", and has an
  `assoc` like CM6 (https://github.com/yjs/docs/blob/main/api/relative-positions.md; https://docs.yjs.dev/api/relative-positions).
- **Automerge `Cursor`:** "Every element in an Automerge Sequence can be internally identified with an operation
  ID"; persisted with `to_bytes`, resolved with `get_cursor_position`
  (https://automerge.org/automerge/automerge/struct.Cursor.html). Peritext marks reference the opIds of their
  boundary characters (`start:{type:"before", opId:"9@B"}`, https://www.inkandswitch.com/peritext/).
- **Zed `text::Anchor`** = (Lamport timestamp of the insertion, byte offset within that insertion, `Bias`)
  (`zed/crates/text/src/anchor.rs:11-28`, GPL).
- **DeltaDB** applies the same idea across history: "each delta has a stable identity, so a reference anchors to a
  change rather than a line number and survives as the code moves" (https://delta.dev/llms.txt). "DeltaDB
  represents it as fragments with stable identities. Those identities let us create anchors"
  (https://zed.dev/blog/agentic-xanadu). "From any line in a past conversation, you can jump to that code as it
  stands now or as it stood the moment the agent wrote it" (https://zed.dev/blog/introducing-deltadb).
- **The limit they all share:** identity only exists for text that changed **through the CRDT**. A file rewritten
  by another program is, to the CRDT, a delete-all plus insert, or whatever a diff reconstructs. The re-inserted
  characters are new elements, so anchors into them become unresolvable [INFERENCE from the definitions above;
  Delta says nothing about external writes and anchors]. pile is not a CRDT (no-goal in `PLAN-v0-edit-log.md:16`),
  and `~/Pile` is edited by other tools, so identity anchors alone cannot meet requirement (ii).

### 2.3 (c) Google Docs and ProseMirror marks

- In rich-text editors, comments are marks or decorations stored with the document model and mapped through its
  transactions, the same as §2.1 [INFERENCE: ProseMirror's mapping API at https://prosemirror.net/docs/ref/#transform.Mapping].
- **Google Drive API:** an anchored comment "is associated with a specific location ... within a specific version
  of a document". "Anchors are immutable, and their position relative to the content of a document cannot be
  guaranteed between revisions". Docs/Sheets/Slides treat API-created anchored comments as unanchored, and their
  own anchors are "editor-specific internal anchor data" that the Drive API "treats as opaque"
  (https://developers.google.com/workspace/drive/api/guides/manage-comments). **Lesson:** anchors owned by the
  editor model work; anchors from outside the model are best-effort. Google pairs each anchor with a quoted
  excerpt (`quotedFileContent`, same page) [INFERENCE: purpose is display and fallback].

### 2.4 (d) GitHub "outdated" review comments

- A review comment stores both an **original** anchor and a **current** one: `original_commit_id`,
  `original_line`, `original_position`, `diff_hunk` (context text), and `commit_id`, `line`, `position`. The side
  is `side`/`start_side` ∈ {`LEFT`, `RIGHT`}, and `subject_type` ∈ {`line`, `file`}
  (https://docs.github.com/en/rest/pulls/comments). "Use LEFT for deletions that appear in red. Use RIGHT for
  additions ... or unchanged lines". "Not using the latest commit SHA may render your comment outdated if a
  subsequent commit modifies the line" (same page).
- **The pattern to copy:** never lose the original anchor. Show the comment on its original snapshot with its
  hunk text, and mark it **outdated** when the line can't be carried forward
  (https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/reviewing-changes-in-pull-requests/commenting-on-a-pull-request
  lists "unresolved, resolved, and outdated" conversations).

### 2.5 (e) Delta comments: behaviour to copy

From https://delta.dev/docs/agents/comments:
- **Creating:** "Click in the output or select a passage, then start typing. Delta creates a draft comment at the
  cursor or around the selection". Comments work "in the file tabs and diff views of the Changes tab". In file
  tabs comment mode is on by default and toggled with ⌘⌥C. A comment can be started explicitly with ⌘⌥M.
- **Sending:** "Comments you write are pending until you next submit: they are delivered together with your
  message ... You can also submit comments on their own".
- **Replies and display:** the agent's reply "is linked back to your comment". Delivered comments "collapse into
  indicators in the gutter".
- **Anchoring** is DeltaDB identity (§2.2), so it is not reproducible outside DeltaDB.

### 2.6 (f) W3C Web Annotation selectors and Hypothesis re-anchoring

- **TextQuoteSelector** = `exact` + `prefix` + `suffix`, "to distinguish between multiple copies of the same
  sequence of characters". **TextPositionSelector** = `start`/`end` "in terms of unicode code points", after
  normalization (https://www.w3.org/TR/annotation-model/#text-quote-selector, #text-position-selector).
  **TimeState** records "the time at which the resource is appropriate for the Annotation" (#timestate). pile's
  equivalent is an edit-log state number.
- **Hypothesis's order:** `RangeSelector` → `TextPositionSelector` → `TextQuoteSelector`. Each of the first two
  is accepted **only if the text found equals `quote.exact`** ("quote mismatch" otherwise), and the position
  start is passed as a `hint` for the quote search (`hypothesis-client/src/annotator/anchoring/html.ts:36-113`,
  esp. `:49-51, 68-74, 89-103`).
- **Hypothesis's fuzzy match** (`match-quote.ts`):
  - It tries an exact `indexOf` search first, then `approx-string-match` (`:21-44`).
  - It allows at most `maxErrors = min(256, quote.length/2)` errors (`:99`).
  - Each candidate scores `50·quote + 20·prefix + 20·suffix + 2·position` similarity, normalized; the best wins
    (`:111-161`).
  - Context is **32 characters** each side (`types.ts:199-215`).
  - Annotations that fail all selectors become **orphans** in a separate tab (`src/annotator/guest.ts:997`;
    `src/sidebar/helpers/annotation-metadata.ts:106-109`).
- **Caveat:** apart from the edit-distance cap, `matchQuote` has no minimum score. Its doc comment promises
  "`null` if no match exceeding the minimum quality threshold", but the code returns the best candidate
  (`match-quote.ts:79` vs `:152-162`). pile should add an explicit threshold.

### 2.7 Recommended anchor format for pile comments

One record per comment. It combines an **exact mapped anchor** (survives edits in pile), a **quote with context
and a position hint** (re-anchors after edits outside pile), and an **original state** (GitHub-style outdated view):

```jsonc
{ "k": "comment", "id": "c_01K…", "thread": "01J…", "author": "user",
  "target": {
    "kind": "file",                 // "file" | "diff" | "transcript"
    "doc": "01J9ZK…",               // edit-log doc id (file/diff) or thread id (transcript)
    "path": "days/2026-10-12.md",   // display + fallback lookup
    "side": "new",                  // diff only: "new" (RIGHT) | "old" (LEFT)
    "msg": null,                    // transcript only: message/record id
    "at": { "s": 412, "h": "3b9a0c7e51d2f6a4" },   // edit-log state the offsets refer to
    "range": [1032, 1078],          // UTF-8 byte offsets at `at` (I3); half-open
    "quote": { "exact": "…", "prefix": "≤32 chars", "suffix": "≤32 chars" }
  },
  "body": "Make this a checklist", "t": "2026-10-12T10:03:11.402+05:30" }
```

**Resolution, cheapest first:**
1. **The document is open.** The comment lives in the editor's `RangeSet`, mapped through every `ChangeSet`
   (start `assoc +1`, end `assoc -1`, `TrackDel` on the whole range). Exact, no search. Write back
   `at`/`range` lazily, on save or close, so the stored form stays close to the present.
2. **The document is closed, or the comment was loaded later.** Replay the edit log's `ops` from `at.s` to the
   current state, mapping `range` through each record's changes. Every in-pile edit is recorded as ops
   (`PLAN-v0-edit-log.md:74-76`), so this is **exact even across sessions**. Few systems can do this without a CRDT.
3. **Edits from outside pile** are already in the log as `src: "ext"` diffs (`PLAN-v0-edit-log.md:84, 132`).
   Mapping through them is approximate, because a diff can't tell a move from a delete plus insert. So after any
   `ext` record in the replay span, **verify**: if the text at the mapped range equals `quote.exact`, done.
   Otherwise run the Hypothesis search over the current text, with `hint` = the mapped start, exact search first,
   then approximate with the 50/20/20/2 weights. Accept above a threshold, e.g. normalized score ≥ 0.75 and no
   more than len/4 errors [INFERENCE: tune on real notes].
4. **Still no match:** mark the comment **outdated** and keep it. Render it against its original state, which
   the edit log can rebuild exactly at `at.s` (`PLAN-v0-edit-log.md:9-10`), with the quote shown, GitHub style.

**Per surface:**
- **File:** as above.
- **Diff, new side (RIGHT: added or context lines):** anchored to the *file* document. It is the same object as a
  file comment and appears in both views.
- **Diff, old side (LEFT: removed text):** anchored to the *baseline* state (`doc`, `at` = the baseline `s`).
  Baselines are immutable, so these never move. They are labelled "on removed text" and survive even if the hunk
  is later accepted [design choice following GitHub's `side`].
- **Proposed text (agent overlay, §3 C/B) not yet applied:** anchor into the overlay revision of the document,
  with `doc` plus `overlay: thread`. When the hunk is applied the text lands verbatim, so re-anchor by quote with
  `hint` = the apply position [INFERENCE].
- **Transcript:** `msg` = the record id of an immutable transcript entry, and `range` = byte offsets into that
  message's markdown source. Transcript entries never change; only "revert to here" truncates. So the quote is
  only needed to show truncated (orphaned) comments.
- **Units:** pile keeps UTF-8 byte offsets internally (I3). For W3C export, convert to code points
  (TextPositionSelector requires them).

---

## 3. Per-thread workspaces vs direct writes, for notes

### 3.1 What our docs already say

- **The per-thread workspace design (from studying Delta on this Mac):**
  - One workspace per thread, under app data, not inside `~/Pile`.
  - A baseline (hash + mtime) for each attached file, materialized with APFS `clonefile` (copy-on-write).
  - A path map for one-off files outside `~/Pile`.
  - Bring-back is a **three-way merge**: workspace vs baseline gives the agent's changes; original vs baseline
    gives the user's. Hunks are reviewed one at a time, mirroring Delta's `local` remote with `updateInstead`,
    which refuses on a dirty tree.
  - Modes: isolated (default), existing folder (no isolation), and read-only (Ask).
  - Archive drops the files but keeps the baseline and diff. LRU eviction; a cap on concurrent agents (4 per
    thread, 8 overall in Delta).
  - A per-thread Seatbelt profile whose only write root is the workspace.
  - External ACP agents launched with `cwd` = the workspace.
- **`PLAN-v0-agent-platform.md` §6:**
  - **v0:** the read-only agent needs no workspace.
  - **Step 1** (designed, not built):
    - Workspace at `~/Pile/.pile/workspaces/<thread-id>/`, an APFS clone on the same volume by construction.
    - Baseline = each file's hash plus its edit-log sequence number.
    - The workspace doubles as the sandbox's only write root.
    - Bring-back is a hunk review with a three-way merge; accepted hunks are applied through the editor, logged
      with `src: "agent"`.
    - Archive keeps the baseline and the agent's diff.
  - §7 adds that each external agent gets one ACP session with `cwd` = the workspace.
- **Note:** the two docs disagree on location (app data vs `~/Pile/.pile/workspaces`). The plan's choice
  guarantees the same volume, which `clonefile` needs. `man 2 clonefile` says cloning *directories* "is strongly
  discouraged. Use copyfile(3) instead". So clone **per file** (`clonefile` per file, or `copyfile(…,
  COPYFILE_CLONE)`), not with one recursive call.

### 3.2 Evidence from shipping systems

- **Zed (direct writes plus an action log, GPL ideas only):**
  - `TrackedBuffer {diff_base, unreviewed_edits, status: Created|Modified|Deleted}`; each change is attributed
    `ChangeAuthor::User | Agent` (`action_log.rs:1257-1281`).
  - **User edits are folded into the baseline when they don't touch an unreviewed agent hunk**
    (`track_edits` → `apply_non_conflicting_edits`, `:329-375, :1141-1190`). The review diff therefore shows only
    the agent's work, even while the user types elsewhere in the file.
  - Operations are `keep_edits_in_range`, `reject_edits_in_ranges`, `reject_all_edits`, and **`undo_last_reject`**
    (`:641, :712, :924, :979`). A reject is itself undoable.
  - A created file is deleted on reject only "if we're certain it contains only AI content" (`:757-759`).
  - It tracks `file_read_time` (`:88`) to detect stale reads.
  - Docs: "accept or reject each individual change hunk, or the whole set"; "Restore Checkpoint ... return your
    code base to the state it was in prior to that message"
    (`zed-agent/docs/src/ai/agent-panel.md:72-76, 127-132`). For external agents, "checkpoints ... depend on the
    agent integration" (`:29`).
- **Cursor (direct writes plus checkpoints):** "Agent's edits are applied as it works. Review them in the diff
  view and reject anything you don't want" (https://cursor.com/help/ai-features/agent). "Checkpoints are stored
  locally and separate from Git"; restoring "reverts files only; it does not remove messages"
  (https://cursor.com/docs/agent/overview#checkpoints).
- **Claude Code (direct writes plus per-prompt file snapshots):**
  - A checkpoint is taken per prompt that starts a turn, with snapshots under `~/.claude/file-history/<session>/`.
  - `/rewind` offers *restore code and conversation*, *conversation only*, or *code only*.
  - It does **not** track Bash changes, most subagent edits, or external edits, and skips symlinks and hard links.
  - Snapshots are swept after `cleanupPeriodDays` (30 by default).
  - Sources: https://code.claude.com/docs/en/checkpointing; https://code.claude.com/docs/en/claude-directory.
- **Delta (isolation first):** each thread gets its own Delta worktree; isolated checkouts are "automatic, cheap,
  and safer when several agents are working at once", and adopting the local checkout "gives up isolation"
  (https://delta.dev/blog/escaping-the-tyranny-of-worktrees). Review uses diff bases *branch / uncommitted /
  **Last Turn*** ("Edits since the agent's last turn started"). Push-to-local works "when your checkout is clean";
  Git rejects a push that would overwrite uncommitted edits (https://delta.dev/docs/agents/review-and-sync,
  lines 56-72, 160). "Revert Conversation to Cursor" restores worktrees "that still match that point"
  (https://delta.dev/docs/agents/threads).
- **Codex:** `thread/revert` writes a new immutable rollout file and keeps the thread id
  (`codex-rollout/codex-rs/rollout/src/recorder.rs:99-103`). The old git "ghost snapshot" items are now stripped
  on load as legacy (`recorder.rs:1127-1128, 1255-1315`) [INFERENCE: Codex dropped its in-rollout file-undo
  snapshots].

### 3.3 Three options, concretely

**(A) Direct writes into `~/Pile`, through the editor, tracked by an action log.**
- **Flow:**
  1. The agent calls `edit_note(path, old, new)`.
  2. pile checks that `old` still matches. If not, it returns "file changed since you read it, re-read" (Zed's
     `file_read_time` idea).
  3. pile applies one transaction: `src:"agent"`, `thread`, `turn`, `tool_call`.
  4. The thread's diff = the per-file baseline (taken at first touch) vs now, with the user's non-overlapping
     edits folded into the baseline (Zed's rule).
  5. Review happens after the fact: Keep or Undo per hunk, per file, per turn, or for the whole thread.
- **What the user sees:** text changes in the page live (attributed, perhaps with a tint), plus the thread's
  change list with a "Last turn | Whole thread" diff base.
- **Concurrent user edits:** the single writer serializes them. An agent edit computed from a stale read is
  rejected by the precondition. The user typing *inside* the hunk the agent is changing is a real collision:
  the edit lands mid-sentence. Mitigation: pile refuses agent edits to the block holding the caret, or queues
  them until typing pauses [INFERENCE].
- **Undo:**
  - Agent transactions are `HistoryPolicy::Skip, remote:true` (`PLAN-editor.md:229-231`), so ⌘Z undoes the
    user's own edits, correctly shifted.
  - "Undo this turn" = invert the turn's ChangeSets, mapped through everything since (the CM6 history mapping
    already planned).
  - Undoing a reject is just another edit.
- **Cost:** lowest. No copies and no merge UI, only an action log keyed by thread.
- **External ACP agents:** they would have to write through R1 or R2 only, which means a sandbox that denies
  writes to `~/Pile`. Agents whose built-in writes can't be turned off (Codex `apply_patch`, any shell) would then
  fail their writes. A works for **pile's own agent and skills**, not as the external-agent path.
- **Failure modes:**
  - Half-finished turns are visible to sync tools (iCloud, Obsidian Sync, git autocommit).
  - A runaway agent edits 40 notes before you look.
  - Every edit is reversible, but the user carries the burden of noticing.

**(B) A per-thread copy-on-write workspace (APFS clone), then review and bring in.**
- **Flow:**
  1. Create `~/Pile/.pile/workspaces/<thread>/` by cloning the files in scope, or all of `~/Pile`, per file.
  2. Record the baseline `{doc, s, h}`.
  3. Run the agent with `cwd` = the workspace, which is also its only writable root.
  4. FSEvents inside the workspace plus a per-turn snapshot of the changed files give "Last turn" and "Whole
     thread" diffs.
  5. Bring-back: three-way merge per hunk (baseline / workspace / current file). Accepted hunks go through the
     editor as one transaction per file, `src:"agent"`, `thread`, `turn`.
- **What the user sees:** the page is untouched while the agent works. The thread view shows the diff of
  workspace vs baseline, with **Apply hunk / Apply file / Apply all** and **Discard**.
- **Concurrent user edits:** no interference while the agent runs; conflicts surface at merge time. Notes are
  prose, so overlapping hunks mean "both rewrote the same paragraph". Offer "take mine / take theirs / edit".
  Delta just refuses on a dirty tree.
- **Undo:** applying is an edit-log transaction, undoable like A. The workspace is kept until the thread is
  archived, so "re-apply" stays possible.
- **Cost:**
  - Clone time is O(files) metadata, near-zero data on APFS. Merge UI. Path mapping, since the agent reports
    workspace paths in `locations` and diffs.
  - **Stale workspace:** on long threads the user keeps editing originals, so later agent reads see old text.
    Offer "refresh workspace" (re-clone the unchanged files, three-way merge the touched ones) [INFERENCE].
- **External ACP agents:** works for **all of them** without their cooperation, shell writes included. This is
  the only option of the three that does.
- **Failure modes:**
  - iCloud "dataless" files must be materialized before cloning, or the clone fails (an open question from the
    Delta study).
  - Cross-volume one-off files can't be cloned and have to be copied.
  - Symlinks.
  - Agents nested inside pile's sandbox may break (Codex and Claude bring their own sandboxes,
    `PLAN-v0-agent-platform.md` §7).
  - Forgotten workspaces pile up; Delta needs LRU eviction for the same reason.

**(C) Proposals only: diffs held in the thread until accepted.**
- **Flow:**
  1. The agent's write tool records a *proposed* change against the thread's **overlay**: per-document text =
     baseline + the thread's proposals.
  2. The agent's own `read_note` reads through the overlay, so it sees its own work. Without that, agents loop
     or re-apply edits [INFERENCE: standard virtual-FS reasoning].
  3. The thread view shows the overlay diff. Accept lands through the editor exactly as in B.
- **What the user sees:** the same as B. The difference is that the overlay lives in pile's memory and the
  thread log, not on disk.
- **Concurrent user edits:** as B.
- **Undo:** as B. Rejected proposals are simply dropped from the overlay. "Revert turn N" before applying =
  drop that turn's proposals; per-turn overlay snapshots are cheap because they are diffs.
- **Cost:** low for pile's own agent: no FS, no clone, no watcher. In effect it is B's workspace held in memory.
- **External ACP agents:** **impossible on its own.** They write to disk with their own tools (§1.4). C needs B
  underneath (the workspace is the overlay on disk), or Claude's default mode, where each Edit asks first. That
  turns every edit into a modal allow/reject, not a queued proposal, and rejecting fails the tool.
- **Failure modes:**
  - Proposals go stale against a fast-changing note: hunks stop applying cleanly, so re-anchor them by quote
    (§2.7).
  - Skills that run scripts expecting real files can't see the overlay. Those need B.

### 3.4 Weighing them for pile

| | A direct | B workspace | C proposals |
|---|---|---|---|
| Matches "agent edits land through pile's editor" | Yes, immediately | Yes, at apply | Yes, at apply |
| Matches "threads have their own view with the diff" | Yes (action-log diff) | Yes | Yes |
| External ACP agents | No (only if they use R1/R2) | **Yes** | Only via B |
| Safety for notes synced elsewhere | Weakest | Strong | Strong |
| Friction | None until review | One apply step | One apply step |
| Build cost | Low | High | Low (own agent) |

**[INFERENCE] Recommendation:** treat these as **one model with two storage backends**, not three products.
- **A thread overlay** = per-document baseline `{doc, s, h}` plus the thread's changes. The thread view always
  diffs overlay vs baseline (bases: *Last turn* / *Whole thread*), and **Apply** (hunk / file / all) always goes
  through the editor as `src:"agent"` with thread and turn.
- **pile's own agent:** the overlay is in memory plus the thread log (C).
- **External ACP agents:** the overlay is an APFS-cloned workspace that is the sandbox's only write root (B).
- **"Apply as it goes"** is a per-thread toggle that auto-applies each tool call's changes (A). Off by default.
  Users can turn it on for trusted skills ("tidy today's page").
- This gives one diff view, one apply path, one comment-anchoring story, and external agents for free when B
  lands. It improves on Delta, which has no per-hunk accept (`docs/research/delta.md:82`).

---

## 4. Thread persistence

### 4.1 What others store

- **Claude Code:**
  - The transcript is `~/.claude/projects/<project>/<session>.jsonl`, "every message, tool call, and tool result",
    in plaintext.
  - Subagent transcripts live under `<session>/subagents/`, large tool outputs under `<session>/tool-results/`,
    and pre-edit snapshots under `file-history/<session>/`.
  - Older transcripts are set aside as `.orphaned-…`/`.superseded-…` "instead of overwriting or deleting".
  - Everything is swept after `cleanupPeriodDays` (default 30)
    (https://code.claude.com/docs/en/claude-directory#cleaned-up-automatically).
  - Entries form a tree via `parentUuid`, and sidechains are flagged `isSidechain`, per the ACP adapter's
    transcript scanner (`claude-code-acp/src/session-index/transcript-scan.ts:303, 473-476, 598-603`).
- **Codex:**
  - `~/.codex/sessions/YYYY/MM/DD/rollout-<timestamp>-<conversation_id>.jsonl`, plus
    `archived_sessions/` (`codex-rollout/codex-rs/rollout/src/lib.rs:86-87`; `recorder.rs:82-83, 1744`).
  - Each line is `{timestamp, ordinal?, type, payload}` (`recorder.rs:2079-2086`), where `RolloutItem` ∈
    `SessionMeta | ResponseItem | Compacted | TurnContext | TokenUsageRecord | WorldState | EventMsg | …`
    (`codex-rs/history/src/lib.rs:215-229`).
  - A revert produces a new immutable file `…_<rollout_id>.jsonl` (`recorder.rs:99-103`). Forks record
    `forked_from_id` and an ordinal (`recorder.rs:104-105`).
- **pi:**
  - `~/.pi/agent/sessions/--<cwd>--/<timestamp>_<uuid>.jsonl`. A header line `{type:"session", version:3, id,
    cwd, parentSession?}` is followed by entries `{type, id (8-hex), parentId, timestamp}` forming a **tree**:
    branching happens in place, and the "leaf" is the current position.
  - Entry types: `message, model_change, thinking_level_change, compaction {summary, firstKeptEntryId},
    branch_summary, custom, custom_message, label {targetId, label}, session_info {name}`
  - Source: `/opt/homebrew/lib/node_modules/@mariozechner/pi-coding-agent/docs/session-format.md:3-27, 171-305`,
    v0.73.1.
  - pi-acp keeps `~/.pi/pi-acp/session-map.json` so `session/load` can reattach (`pi-acp/README.md:22-23`).
- **fx:**
  - `~/.fx/sessions/v2`, "one append-only log per session" (`fx/src/core/session_manager/api.zig:1-2, 77`).
  - Each line is `{"v":1,"seq":N,"ts":ms,"kind":…, …,"crc":"…"}` with a **CRC32C** per line and a torn-tail cut on
    open (`schema.zig:1-7`, `log.zig:1-8`).
  - Kinds: `session_created, turn_started, item, compacted, turn_committed, turn_interrupted, set, child_spawned,
    child_finished, snapshot, closed` (`schema.zig:17-29`).
  - Large bodies go to content-addressed blobs (`api.zig:57-58`); it supports fork, resume and import
    (`api.zig:8-11`).
  - This is strikingly close to pile's edit-log line format (`PLAN-v0-edit-log.md:51-58`).
- **ACP:** clients can rebuild a transcript from `session/load` replay (v1) or `session/resume` with `replayFrom`
  (v2), §1.5. But the agent owns that history, and it can disappear, as with Claude's 30-day sweep.
- **pile today:** `~/Pile/.pile/threads/<ulid>.jsonl`, append-only, with records `user` (with `quote {page,
  text}`), `request`, `assistant`, `tool`, `usage`, `error`/`stopped`, each carrying `at`
  (`crates/pile-agent/src/store.rs:1-12`). Ask re-finds quotes "by its text" (`PLAN-v0-ask.md:36`).

### 4.2 What pile should store per thread

[INFERENCE: design. It extends the existing `store.rs` format rather than replacing it.]

- **Location:** keep `~/Pile/.pile/threads/<ulid>.jsonl`. Add the `<crc32c> <json>` line framing the edit log
  already uses, so torn or damaged lines are detected the same way. fx does the same for sessions.
- **Rule: pile's file is the source of truth for display**, including for external agents. Store the ACP
  `sessionId` and the agent's id so pile can `session/load`/`resume` for *continuing*, but never depend on
  `~/.claude` or `~/.codex` history to *show* a thread.
- **New and extended records:**

| `kind` | Fields | Why |
|---|---|---|
| `meta` | `title`, `backend` (`pile`/`acp:<agent-id>@<version>`), `acp_session`, `mode` (overlay/workspace/direct), `workspace` path, `scope` (docs), `parent` thread (fork/subthread) | Finding it, resuming it |
| `user` | + `msg` (pile message id), `comments: [ids]` delivered with it | Comment-to-reply linkage |
| `assistant` / `thought` | + `msg`, `turn` | Anchoring into the transcript |
| `tool` | The ACP tool-call **upsert as received**: `id, kind, status, title, locations, content` (diff blocks kept for display only; large bodies in `.pile/objects/` by BLAKE3, like edit-log snapshots) | Replay without the agent |
| `turn` | `n`, `start`/`end` with `stopReason`, `edits: [{doc, s_from, s_to}]` (edit-log ranges the turn caused, for A/apply) and `overlay: {doc: obj}` snapshot refs (for B/C) | "Last turn" diff, revert-by-turn |
| `baseline` | `{doc, path, s, h}` at first touch per document | The diff base. The edit log can rebuild that exact state |
| `comment` | The anchor record from §2.7 | Durable anchors |
| `comment_state` | `{id, state: draft→sent(msg)→replied(msg)→resolved \| outdated}` | The queue. Append-only, so state changes are records |
| `apply` | `{doc, hunks, s}`: which hunks were accepted and the edit-log state they produced | Attribution: the edit log points back via `thread` + `turn` |
| `revert` | `{to_msg}` (conversation), `{turn, docs}` (files) | Delta-style "revert to cursor" |

- **Edit-log side:** extend `src:"agent"` (`PLAN-v0-edit-log.md:85`) with `by` (agent or skill id), `thread`,
  `turn`, `tool`. "Who wrote what" is then a replay of the log, carrying an author `RangeSet` through each
  record's ops. Nothing else needs storing [INFERENCE].
- **Index:** append to `.pile/threads.jsonl` one line per thread change (`id, title, docs touched, updated,
  state`), latest line wins, like the planned `docs.jsonl`. "Threads about this page" (`PLAN-v0-ask.md:45-46`)
  becomes a lookup by doc id, not a scan.

---

## Implications for pile

**The threads view**
1. Build the thread as a **document of events modelled on ACP v2 shapes**: message ids, tool-call upserts, and an
   explicit run state (`running | idle | requires_action`). pile's own agent and any ACP v1 agent (through an
   adapter that synthesizes ids) feed the same view. Background and triggered runs are threads whose state is
   shown in the list, with no special case (§1.5, §1.7).
2. The view has three regions over one timeline:
   - the transcript;
   - **Changes**: the files touched, each with a hunk diff, diff base *Last turn | Whole thread*, and a per-file
     **Seen** state as in Delta;
   - the **comment queue** above the composer.
   Show ACP `diff` blocks inline in tool calls as the agent's *claim*. Compute the Changes diff from pile's own
   baseline vs overlay or file, never from ACP diffs (§1.2).

**The diff and applying it**
3. **One model:** per-document `baseline {doc, s, h}` plus a thread **overlay**. Overlay storage is in-memory (own
   agent) or an APFS-cloned workspace that is also the Seatbelt write root (external agents, cloned per file, not
   with recursive `clonefile`). **Apply** per hunk, per file, per turn or all goes through the editor as one
   transaction per file, with `src:"agent", by, thread, turn`. ⌘Z after apply undoes the apply. Copy Zed's
   **undo-last-reject**: Discard must also be undoable (§3.2-3.4).
4. "Apply as it goes" (direct mode, A) is a per-thread opt-in using the same code. Agent writes are refused, or
   queued, in the block holding the caret. Every agent write carries an expected-old-text precondition and fails
   with "re-read" if the note changed.
5. User edits made while a thread has unapplied changes: use Zed's rule. Fold non-overlapping user edits into the
   baseline so the diff shows only the agent's work (idea only, GPL). Overlapping hunks become merge choices at
   apply time.

**The comment queue**
6. Selecting any text in a transcript, diff or file and typing creates a **draft comment**. In the file view this
   happens only while comment mode is on (⌘⌥C), as in Delta. Drafts are `comment` records in the thread log,
   editable until sent.
7. **Send** builds one user turn:
   - the composer text;
   - a numbered list of comments, each with a stable id, quote and location;
   - one ACP `resource` per excerpt (uri `file:///abs#L<a>:<b>`, Zed's convention, embedded text so the agent
     doesn't need file access), or `resource_link` when the agent can read the file.
   Ask the agent to cite `[c3]` when it addresses a comment, and link replies by those ids. ACP has no comment
   type, so this is prompt-level (§1.6).

**Anchoring**
8. Store anchors as **mapped range + quote (exact, 32-char prefix and suffix) + edit-log state** (§2.7):
   - mapped through `ChangeSet`s live (start assoc +1, end assoc −1; comments never grow at their edges);
   - mapped through edit-log ops when closed (exact for in-pile edits);
   - verified by quote after `ext` records, with Hypothesis-style fuzzy search as the fallback (BSD-2, portable),
     **with an explicit score threshold**;
   - otherwise **outdated**, rendered against the exact original state rebuilt from the log.
   Removed-text comments in diffs anchor to the immutable baseline (GitHub `side: LEFT`).
9. Don't adopt CRDT or identity anchors (Yjs, Automerge, Zed `Anchor`, DeltaDB). They are excellent inside one
   editing model but say nothing about edits made outside it, and `~/Pile` is edited by other tools (§2.2).

**Attribution**
10. Attribution lives in the **edit log**, not in the file:
    - `src:"agent"` with `by` (agent or skill), `thread`, `turn`, `tool`;
    - `src:"ext"` for anything observed outside pile;
    - blame = replaying the log with an author `RangeSet`.
    Text an external agent wrote in its workspace is attributed at apply time to that agent and thread. Shell
    writes are included, because the workspace makes them all the agent's.

**ACP integration**
11. External agents: always in a workspace (R4). Implement `fs/read_text_file`/`fs/write_text_file` against the
    overlay; today only Gemini uses them, so they are an accelerator, not a guarantee. Offer pile's note tools as
    an MCP server, the v2-sanctioned path, through stdio/HTTP now and MCP-over-ACP when stable. Label honestly
    which agents can be gated. Claude's default mode gives a per-edit permission prompt that pile can show as a
    one-hunk review card; reject means the tool fails, not "keep as proposal" (§1.3-1.4, §1.8).
12. Use `session/load` (v1) or `session/resume` with `replayFrom` (v2) only to *continue* an agent's session. The
    thread file in `.pile/threads/` is the record. Agent-side stores expire, as Claude's 30-day sweep does
    (§4.1).

**Persistence**
13. Extend `.pile/threads/<ulid>.jsonl`:
    - add CRC framing, like the edit log and like fx;
    - add the records `meta, baseline, turn, comment, comment_state, apply, revert`; large tool payloads go to
      `.pile/objects/`;
    - add a `threads.jsonl` index keyed by the doc ids touched, for "threads about this page" and the palette.
    Store forks and subthreads with a parent pointer, as pi's `parentSession` and Codex's `forked_from_id` do.

**What to avoid**
- Treating ACP `diff` content as apply-able. It is a snippet for Claude, hunks for Codex, missing for fx (§1.2).
- Designing anything that depends on `fs/*` or `terminal/*`. They are removed in v2, and 4 of the 5 agents checked
  ignore them (§1.4).
- Watching `~/Pile` directly to attribute agent writes. You can't tell the agent from the user, iCloud or git
  (§1.8 R3).
- Recursive `clonefile` on directories (`man 2 clonefile`), and git alternates-style sharing (open questions from
  the Delta study).
- Anchors that drop silently, as CM6's `RangeSet.map` does on collapse, or that rely on a single mechanism.
  Always keep the quote and the original state.
- Turning Claude's per-edit permission prompt into the main review UX. It is modal and per tool call, not the
  queued, per-thread review Sahil chose.
- Copying any code from Zed's `action_log`/`acp_thread`/`text` crates (GPL-3.0). CM6 (MIT), Hypothesis (BSD-2),
  the ACP crates (Apache-2.0) and fx and gemini-cli (Apache-2.0) are fine to borrow from with attribution.
