# pile v0: Ask, the third flow (read-only agent)

Status: **The panel is replaced by threads (2026-10-14, `PLAN-threads.md`).** The engine, tools, privacy rules,
feedback file and setup described here still hold; the panel, its keys (⌘J, ⌥⌘L, ⌘⇧C) and its follow-up history
don't. First slice built 2026-10-09 (`PLAN-v0-core-flows.md` §10, M3). Child of `PLAN-roadmap.md` rev 4. This is the
smallest agent that makes pile agent-first. It reuses decisions from the parked plans
(`archive/PLAN-agent-and-threads.md` §4, `archive/PLAN-providers-and-privacy.md`) and cuts them to what this flow
needs.

## The flow

Select text, press **⌘L**, type a question, **⌘↩**. The answer streams into a thread beside the page. Ask
follow-ups. Copy what you want. The agent can **read** your pile, its `SOUL.md` and its skills, and use the MCP
tools you've added. It **cannot change your files**: no file writes, no shell, no reminders. The one exception is
appending to its own feedback file (§2).

Not changing your files is what keeps this small:
- No review UI, because it never produces changes.
- The single-writer rule holds without any machinery.
- The only permission prompt is for MCP tools that may act on their own service (`PLAN-v0-agent-platform.md` §4).

Skills, MCP, the sandbox and how this fits with bringing other agents later are in **`PLAN-v0-agent-platform.md`**.
Delta-style changes (the agent edits its own copy, you review and bring them in) is the first step after v0.

## 1. Interaction

| Moment | Behaviour |
|---|---|
| ⌘L with a selection | The thread panel opens on the right. A new thread starts with the selection as a quote at the top of your message. The composer is focused. Under 50 ms |
| ⌘L with no selection | The same, with the whole current page attached instead of a quote |
| ⌥⌘L | Add the selection to the **current** thread as another quote, without starting a new one |
| Typing in the composer | Plain text, auto-growing. Enter is a newline; **⌘↩ sends** (Delta's convention, and the editor's Enter stays Enter) |
| While answering | Markdown streams in (gpui-base `TextView`). Typing in your page stays at full speed (acceptance 2 still holds) |
| **⌘.** | Stops the answer and keeps what arrived |
| **Esc** | Focus returns to the page; the panel stays |
| **⌘J** | Shows or hides the panel; when shown, moves focus between page and panel |
| Click a quote in the thread | Scrolls the page to that passage (re-found by its text) and selects it |
| Copying | Select and ⌘C, or ⌘⇧C to copy the last answer as markdown. Putting it into your page is your paste, your edit |

**Panel layout**:
- ~400 px on the right. The page column shifts left to make room; in a narrow window the panel overlays instead.
- Header: the thread title (the first 60 characters of your first question; no extra model call) and the model
  chip.
- Turns separated by quiet rules, no chat bubbles. Calm like the page.

**Finding old threads**: open the panel with ⌘J and no new selection to see the panel's home, a list of threads
about the current page, newest first. Typing filters across all threads; Enter opens one.

## 2. What the agent sees and can do

**Every request carries**:
1. A short pile system prompt.
2. `~/Pile/agent/SOUL.md` (the agent's character, as you wrote it).
3. The skill index: the `name` and `description` from each `~/Pile/agent/skills/*/SKILL.md`.
4. The page's date or path, and the quote or page.
5. The thread so far.

**Built-in tools (all read-only)**, plus the MCP tools of servers you've enabled (`PLAN-v0-agent-platform.md` §4):

| Tool | Does | Scope |
|---|---|---|
| `read_file(path, start_line?, end_line?)` | Text from the open buffer if the file is open, else from disk; ≤ 2,000 lines per call | `~/Pile/**` plus the file the thread was started from |
| `list(path)` | Names, sizes, kinds | Same |
| `search(query, path?)` | Text search (`grep-searcher` + `ignore`); ≤ 200 hits | `~/Pile/**` |
| `read_skill(name)` | A skill's `SKILL.md` body and its file list. Its references (markdown, JSON, scripts) are then read with `read_file` | The skill folders in `PLAN-v0-agent-platform.md` §3 |

- Scripts in skills are **read, never run**.
- A deny list beats scope: `.env*`, `*.pem`, `*.key`, `id_*`, and `.pile/` except the thread being read.
- The built-in tool host is a **read-only trait**: there is no write method to call. That's enforced by the type
  system, and a test pins it. MCP servers that run on your Mac run inside a sandbox that can't write your files
  (`PLAN-v0-agent-platform.md` §5).

**Edit-log link**: each quote records the page's edit-log sequence number at the moment you asked. Later, "show the
page as it was when I asked" is a replay away (`PLAN-v0-edit-log.md`).

**Feedback you give while using pile.** You tell the agent what's rough as you go ("the caret is too thin", "saving
felt slow after lunch") and it keeps it, so nothing depends on you remembering to write it down.
- One write tool exists, and only one: `note_feedback(text, about?)`. It **appends** a dated entry to
  `~/Pile/agent/feedback.md`, a plain file in your pile that you can read, edit or delete like any page:

  ```markdown
  ## 2026-10-09 14:32 · caret
  The caret is too thin on the dark theme. (said while writing in days/2026-10-09.md)
  ```
- The agent calls it when you're clearly telling it about pile itself, and says so in the thread ("Noted in
  feedback.md"). It never edits or removes entries; your edits win.
- It's the one exception to "the agent can't change your files", and it's narrow: one file, append-only, in the
  agent's own folder. The read-only test covers everything else.
- Later, the agent can read `feedback.md` back to summarise what to fix, and a coding agent working on pile can
  read it as its to-do list.

## 3. Engine

Pile's own small loop, one implementation of the ACP-shaped `ThreadBackend` (`PLAN-v0-agent-platform.md` §1;
comparison in `research/agent-engine.md`):
- A serializable state machine that does no I/O: `CallModel` → stream → `CallTool` (read-only) → … → `Done`.
- Tool-call fragments are accumulated by index. This covers OpenRouter, Ollama's whole calls and LM Studio's
  fragments.
- `max_steps` 15.
- *(Built)* HTTP + SSE: blocking `ureq` with macOS's own TLS and trust store (no async runtime) on the conversation's own thread, the same
  arrangement as the page's writer. Events reach the panel over a channel the panel polls once a frame while an
  answer is on its way, and not at all otherwise. ⌘. stops the panel at once; the thread drops the connection at
  the next streamed line.
- About 1,500 lines with the client. No zeroclaw, rig or Codex dependency.

## 4. Models: OpenRouter or any OpenAI-compatible endpoint

**Onboarding.** It happens the first time you press ⌘L, inside the panel, never at launch.
- **Connect OpenRouter**: paste a key *(built)*, or browser login (OAuth PKCE, callback on a localhost port)
  *(planned)*. The model field starts at `anthropic/claude-sonnet-4.5`.
- *(Decided 2026-10-09: the setup offers OpenRouter only for now.)* Local and custom endpoints still work by
  setting `agent.base_url` in `.pile/settings.json`; offering them in the setup (and detecting Ollama / LM Studio)
  comes back later.

The key goes into the macOS keychain; endpoint and model go into `settings.json`. One keychain item per macOS user,
under the endpoint's URL, read by every pile they open (the key is their account's, and a moved pile keeps it); a
scratch pile named by `PILE_DIR` somewhere other than `~/Pile` keeps its own, named for its folder, so trying pile on
someone's Mac never replaces their key (`crates/pile/src/agent.rs`, `key_item`).

**Privacy, stated per endpoint on the model chip**:

| Endpoint | Promise |
|---|---|
| OpenRouter (`ZDR`) | Every request carries `provider: {zdr: true, data_collection: "deny", require_parameters: true}` and never uses OpenRouter's server tools |
| Local (loopback) | Goes to a program on this Mac at that port, named as such (`localhost:11434 on this Mac; pile can't tell where it sends your words`). No promise that it stays here: a proxy on loopback (LiteLLM, a sign-in gateway) forwards to the cloud (`research/agent-subscriptions.md` §7). Until pile can tell a known local server, it says only that |
| Custom remote | Goes to that host under its terms. `http://` is refused unless the host is loopback |

**Model picker** (click the chip):
- OpenRouter: models with a zero-retention endpoint that supports tools (from `GET /api/v1/endpoints/zdr`, cached
  daily).
- Custom: the endpoint's `/models`, with a one-time probe that tool calls actually work.
- One model at a time. No second "utility" model in v0.

**Errors**, inline in the thread with one action each:
- No zero-retention provider for this model right now: offer the picker. pile never falls back to a non-ZDR route.
- Key rejected: reconnect.
- Out of credits: link to OpenRouter credits.
- Endpoint unreachable: retry.
- Mid-answer failure: keep the partial answer, offer retry.

## 5. Threads on disk

- `~/Pile/.pile/threads/<ulid>.jsonl`, append-only. One file per thread holds:
  - user messages with their quotes (page id, quote text, edit-log sequence number);
  - assistant text;
  - tool calls and results;
  - the exact request body sent (key elided);
  - token usage.
- App-private, like the edit log. "Copy thread as markdown" exports one.
- A crash mid-answer leaves the partial answer marked interrupted.

## 6. Acceptance (added to core-flows §9)

1. ⌘L → composer focused with the quote: < 50 ms.
2. While an answer streams, typing in the page still meets the keystroke bar (core-flows §9, acceptance 2), and
   idle CPU returns to ~0 % when the stream ends.
3. ⌘. stops the stream within 100 ms.
4. **Privacy test** (permanent): full turns with tool calls are recorded against a fake server for each endpoint
   kind. OpenRouter requests carry exactly the provider block; custom/local requests never do; no request
   carries identifiers.
5. **Read-only test** (permanent): no built-in tool except `note_feedback`, under any arguments, changes a byte on
   disk, and `note_feedback` only appends to `agent/feedback.md`. Running the agent across a scripted set of
   prompts, with a sandboxed MCP server enabled, leaves `~/Pile` identical apart from `.pile/threads/`, that
   server's own `.pile/mcp/<server>/`, and appended entries in `agent/feedback.md`.
6. Works fully offline against Ollama.
7. The week test includes asking: the Ask flow is on the same friction list as writing.

## 7. Not in v0

Delta-style changes, threads beyond the current page's list and the filter, sub-threads and forks, comments
anchored in the page, margin markers for asked passages, skills you invoke with `/`, running skill scripts,
external ACP agents, built-in web access, reminders, a second model, compaction (threads stay short; the context
meter warns near the limit).

## 8. What's built (2026-10-09)

| Part | State | Where |
|---|---|---|
| Keys: ⌘L, ⌥⌘L, ⌘J, ⌘↩, ⌘., Esc, ⌘⇧C; Enter is a newline in the composer | Built | `crates/pile/src/lib.rs`, `ask.rs` |
| Panel: thread title, model chip with the endpoint's promise, quotes, tool lines, streamed markdown, Stopped / errors inline | Built | `crates/pile/src/ask.rs` |
| No selection: the whole page goes with the first question; the agent reads it itself after that | Built | `pile_agent::session` |
| Loop: sans-IO `Run`, fragments by index, 15 steps | Built | `pile_agent::run` |
| Tools: `read_file` (open buffer first), `list`, `search`, `read_skill`, `note_feedback`; scope + deny list | Built. `search` is a plain walk (no `grep-searcher`/`ignore` yet) | `pile_agent::tools` |
| System prompt: pile, `agent/SOUL.md`, the skill index | Built | `pile_agent::session::system_prompt` |
| Privacy invariant (one request builder; ZDR block on OpenRouter only; `http://` only to loopback) | Built, unit-tested | `pile_agent::endpoint` |
| Setup on first ⌘L: OpenRouter key → keychain, model → `.pile/settings.json` | Built (paste a key) | `ask.rs`, `settings.rs` |
| A narrow window: the panel takes the whole window instead of squeezing the page | Built | `pad.rs` (`Layout`) |
| Errors: no ZDR provider, key rejected, out of credits, rate limit, unreachable | Built (message only; no action buttons yet) | `pile_agent::session` |
| Threads: `.pile/threads/<ulid>.jsonl` (user, request body, assistant, tool, usage, error, stopped) | Built | `pile_agent::store` |
| Tests | `crates/pile/tests/ask.rs` (4 flows through the real window against a fake model server), `crates/pile-agent/tests/session.rs` (4), unit tests incl. the read-only test | |
| Not yet | OpenRouter OAuth login; Ollama / LM Studio detection; model picker (ZDR list, `/models` probe); thread list, filter, reopening old threads; click a quote to find it in the page; edit-log sequence on quotes; marking a crash mid-answer as interrupted (the partial answer is only written when its stream ends); context meter; narrow-window overlay; MCP (`PLAN-v0-agent-platform.md`) | |
| Not measured | Acceptance 1 (⌘L < 50 ms), 2 (typing while streaming), 6 (offline against Ollama) | |

## Open questions

1. **Send key**: ⌘↩ (proposed, Delta) or Enter with ⇧↩ for newline (most chat apps)?
2. **No-selection ⌘L**: attach the whole page (proposed) or just the paragraph under the caret?
