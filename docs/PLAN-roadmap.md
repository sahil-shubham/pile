# pile: a place to write, where organizing disappears

Status: **rev 4 (2026-10-08): scope cut to the core.** Revisions 1–3 grew wide, so they're parked in
`docs/archive/` as material for later steps, not commitments. Quick capture and the browser extension are
**removed**, not parked. Rev 4.1 adds **Ask (read-only agent)** as v0's third flow.

## The product in two sentences

**Long term:** you write whatever you want, wherever it comes to you. Filing, naming, linking and tagging
disappear, because an agent does that work beside your words and never inside them.

**v0:** the place to write, polished until it is the best place you've ever typed in, plus an agent you can ask
about anything in it. Nothing else ships until both feel right.

## Why cut this hard

Every previous attempt spent its attention on breadth before the core felt right:

| Attempt | What ate it |
|---|---|
| pile.quest (Electrobun + Hermes) | Agent co-editing the same note (lost updates, locks, merge); PDF/epub readers; a Python/Node runtime (`research/old-pile-and-openrouter.md` §1.6) |
| liminal (Tauri + Plate) | Sidebar, settings, embeddings and AI config arrived while fonts, focus and typography stayed "deferred" (`research/liminal.md`) |
| This plan, rev 1–3 | Agent, providers, reminders, skills, capture tiers, tray, browser extension, all designed before a single page was written |

What you actually did for years: wrote in **daily notes** (436 in your Obsidian vault, with most of your tasks in
them) and opened loose files (`research/notes-corpus.md`). v0 is exactly that, plus the smallest agent that makes
pile agent-first.

## v0: three flows

1. **Write**: open pile and today's page is under the caret. Type. That's the whole flow, and every detail of it
   gets polished.
2. **Open any file**: a one-off markdown file from Finder or the terminal, your agent's `SOUL.md`, a skill and its
   references (markdown, JSON, scripts). Same window model, same editor, same saving.
3. **Ask**: select text, ⌘L, ask. The answer streams into a thread beside the page. The agent can **read** your
   pile, its `SOUL.md` and its skills, and **cannot change anything**.

Specs:
- **`PLAN-v0-core-flows.md`**: Write and Open any file, with every key, state and acceptance criterion.
- **`PLAN-v0-edit-log.md`**: the edit log's format.
- **`PLAN-v0-ask.md`**: the Ask flow, engine, endpoints, threads.
- **`PLAN-v0-agent-platform.md`**: compatibility (skills, MCP, a slot for external agents), the day-1 sandbox,
  concurrent threads and workspaces.

### The agent in v0: Ask, compatible and sandboxed

| Built in v0 | Not in v0 |
|---|---|
| Ask on a selection or page, follow-ups, concurrent threads (`PLAN-v0-ask.md`) | Any agent change to your files: Delta-style changes come first after v0 |
| Pile's own agent loop behind an ACP-shaped `ThreadBackend`, read-only built-in tools | External ACP agents (Claude Code, Codex…): the slot exists, the host comes later |
| **Skills** by the agentskills.io rules from `~/Pile/agent/skills`, `~/.agents/skills` (+ `~/.claude/skills` opt-in) | Running skill scripts, a shell tool |
| **MCP servers** via `rmcp`: paste or import configs from Claude/Cursor/VS Code/Zed/Codex…; stdio servers sandboxed, HTTP called by pile | MCP sampling, resources, prompts |
| **Seatbelt sandbox for every process pile spawns**, plus a domain-allowlist proxy; fails closed | microVM backend (bhatti/krucible) |
| OpenRouter with ZDR enforced, or any OpenAI-compatible endpoint (Ollama, LM Studio) | A second model, compaction, sub-threads |
| Foundations for later: page `id`s, the edit log, one writer per file, the workspace design | Organization by the agent (step 2) |

## Decisions for v0

| Decision | Choice | Why |
|---|---|---|
| Stack | Rust + GPUI via `gpui-kit = { version = "=0.7.1", default-features = false }` (gpui-base) | Native, small, fast; we own the look (`research/gpui-base.md`) |
| Editor | **One editor for every file**: gpui-base `Editor` | Production-proven (Longbridge Pro), rope-backed, IME, multi-cursor, undo, search; handles prose and code alike (`research/editor-crates.md`) |
| Rendering | **Styled source** (iA Writer model): every character stays visible, markdown is styled, markers dimmed | You chose it; it needs no concealment layer; Typora's images/math come later |
| Markdown styling | `pulldown-cmark` offset iterator (17.8M downloads/month) | Popular, CommonMark-correct, byte ranges per construct |
| Code highlighting | `syntect` (3.9M downloads/month; bat, delta, Zola) | One crate for fences and code files, no per-language grammar crates |
| Day pages | **Today's pile**: one continuous, endless page per day (`~/Pile/days/YYYY-MM-DD.md`), day starts at local midnight, no ⌘N; Dendron-style `id`/`created`/`updated` frontmatter | Time metadata without timestamps in your text (core-flows §2) |
| Edit log | Write-ahead, append-only JSON lines with checksums, op-based with snapshots: rebuild any document at any moment, recover a crash to within 100 ms | History can't be backfilled (`PLAN-v0-edit-log.md`) |
| Window model | **Typora**: a window shows one document and has a hidden sidebar (files + outline); files outside `~/Pile` open in a window rooted at their folder | You pointed at Typora (`research/notes-corpus.md` §B 3.8) |
| Saving | Autosave everything; atomic; lossless | There is no save |
| Navigation | ⌘P quick open over `~/Pile`; day keys; back/forward | The one navigation affordance |
| Agent engine | Pile's own sans-IO loop + SSE client (~1,500 lines) as one implementation of an ACP-shaped `ThreadBackend` | Only an own loop can guarantee ZDR and "can't change your files"; external agents plug into the same trait later (`PLAN-v0-agent-platform.md` §1) |
| Endpoints | OpenRouter (`zdr: true`, `data_collection: "deny"`) or any OpenAI-compatible base URL; key in keychain | Your choice of provider, local option |
| Extensibility | Agent Skills standard + MCP (`rmcp` 3.x) + ACP event vocabulary | Compatibility lives in these standards, not in the loop (`research/agent-extensibility.md`) |
| Sandbox | Seatbelt profile per spawned process via `/usr/bin/sandbox-exec`, generated from one typed policy; egress proxy; fail closed | What Codex, Claude Code and Gemini CLI ship; Delta has none (`research/sandboxing.md`, `research/delta-local.md`) |
| Platform | macOS arm64 | One OS until the core is right |

## Not now

| Parked | Where the thinking lives | Comes back |
|---|---|---|
| Agent changes (per-thread APFS-clone workspaces + hunk review), comments, forks | `PLAN-v0-agent-platform.md` §6, `research/delta-local.md`, `archive/PLAN-agent-and-threads.md` | Step 1 after v0 |
| External ACP agents (Claude Code, Codex, Gemini, goose…) | `PLAN-v0-agent-platform.md` §7, `research/agent-extensibility.md` §4 | With step 1 (they need workspaces) |
| Provider extras: second model, usage views, OAuth branding | `archive/PLAN-providers-and-privacy.md` | When needed |
| Live skills (`/name`, running scripts in the sandbox), reminders, routines | `archive/PLAN-skills-and-reminders.md`, `PLAN-v0-agent-platform.md` §3, §5 | Step 3. In v0 the agent reads skills; nothing runs |
| Command bar, global summon, tray, resident mode | `archive/PLAN-shell-and-editor.md` §4.5, `research/mexit-sputlit.md` | When the agent needs it |
| Typora rendering (images, math, hidden markers) | `research/zorite-editor.md`, `research/editor-crates.md` | Step 4 |
| Wiki links, Obsidian import, tags, full-text search | `research/notes-corpus.md` | Step 2, done by the agent |
| Linux, release pipeline, license audit, open-sourcing | `archive/PLAN-roadmap-rev3.md` | Later |

**Removed:** quick capture from other apps (Services, clipboard row, `pile://`, browser extension, Accessibility
capture).

## After v0, in order

1. **Agent changes and external agents.** Each thread gets its own APFS-clone workspace, which is also its sandbox
   write root. The agent (pile's, or Claude Code/Codex over ACP) changes the clone; you review hunks and bring them
   in through the editor (`PLAN-v0-agent-platform.md` §6–7).
2. **Organization disappears.** The agent links pages, notices recurring topics, summarizes days and resurfaces
   the past (liminal's Phase 4). Its output lives on its own surface, never in your pages. The `created`/`updated`
   metadata and the edit log recorded from v0 are what it works from.
3. **Make it mine.** `SOUL.md` and skills (with sub-skills and references) become live; reminders.
4. **Typora rendering.** Images, math and hidden markers: vendor `zorite-editor` or add a block layer to the editor.

Each step gets its own plan when it starts, grounded in the code at that time.

## Open questions

Collected in `PLAN-v0-core-flows.md` §11, `PLAN-v0-edit-log.md`, `PLAN-v0-ask.md` and `PLAN-v0-agent-platform.md`.
