# pile: a place to write, where organizing disappears

Status: **rev 4 (2026-10-08): scope cut to the core.** Revisions 1–3 grew wide, so they're parked in
`docs/archive/` as material for later steps, not commitments. Quick capture and the browser extension are
**removed**, not parked. Rev 4.1 adds **Ask (read-only agent)** as v0's third flow. Rev 4.2 (2026-10-09) records
what's built and the decisions made while building it.

## Status (2026-10-09)

| | What | Where |
|---|---|---|
| **Built** | Write, for day pages: today's page (`days/YYYY-MM-DD.md`, `id`/`created`/`updated` frontmatter, day starts at local midnight); the write-ahead edit log and `pile history`; atomic, lossless saves on a per-page writer thread; pile's own title bar with a quiet "Saved HH:MM"; the style system and a steady caret; styled-source markdown; list/quote/task continuation and Tab nesting | `crates/pile-core`, `crates/pile`; `PLAN-v0-core-flows.md` §4–5, `PLAN-v0-edit-log.md` |
| **Built** | Perf from day one: launch marks, `.pile/perf.jsonl` + `pile perf`, `PILE_BENCH` launches, `scripts/bench.sh`, GPUI's histograms behind `--features profiler`; baseline in `SPIKES.md` | `crates/pile/src/perf.rs`, `scripts/`, `bench/` |
| **Built** | Vendored, patched gpui-kit and gpui-base (precompiled shaders, steady caret) | `vendor/README.md` |
| **In progress** | The rest of Write: launch-time work (`SPIKES.md`, "What can be done"), the 20-run launch baseline, IME/emoji check; not yet: frontmatter quiet line, ⌘/ raw view, focus/typewriter modes, find, text size, bundled fonts, `syntect`, external-change watching while open | `PLAN-v0-core-flows.md` §4, §9 |
| **Built (first slice)** | Ask: ⌘L/⌥⌘L/⌘J/⌘↩/⌘./Esc/⌘⇧C, the thread panel with streamed markdown, read-only tools plus `note_feedback`, OpenRouter (ZDR-pinned) or any OpenAI-compatible endpoint, key in the keychain, threads in `.pile/threads/`. Not yet: OAuth login, model picker, thread list, MCP; full list in `PLAN-v0-ask.md` §8 | `crates/pile-agent`, `crates/pile/src/ask.rs` |
| **Built** | Open any file: Finder / Dock / `pile path[:line]` / ⌘O, a window per folder, ⌘P, the sidebar (files, outline), back/forward, day stepping, cards for files that aren't text; `pile.app` bundle (`scripts/bundle.sh`) | `crates/pile/src/windows.rs`, `routes.rs`, `quick_open.rs`, `sidebar.rs`; `PLAN-v0-core-flows.md` §3, §6–7 |
| **Planned** | pile-editor: a Typora-model markdown editor as two publishable crates, `pile-markdown` (no GPUI) and `pile-editor`; tranches E0–E7, tables and code in E5, pile switches over in E6 | `PLAN-editor.md` |
| **Not started** | Skills, MCP, sandbox | `PLAN-v0-agent-platform.md` |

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
   pile, its `SOUL.md` and its skills, and **cannot change anything** except appending feedback you give it about
   pile to `~/Pile/agent/feedback.md` (`PLAN-v0-ask.md` §2).

Specs:
- **`PLAN-v0-core-flows.md`**: Write and Open any file, with every key, state and acceptance criterion, marked
  built or planned.
- **`PLAN-v0-edit-log.md`**: the edit log's format, as built.
- **`SPIKES.md`**: spike answers and the measured perf baseline.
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
| Stack | Rust + GPUI via `gpui-kit = { version = "=0.7.1", default-features = false }` (gpui-base), patched in `vendor/` | Native, small, fast; we own the look (`research/gpui-base.md`) |
| Editor | **pile-editor**, a Typora-model markdown editor of our own (`PLAN-editor.md`, *Planned*). Until it replaces it (tranche E6), the gpui-base `Editor` | Nothing in Rust does live preview without rewriting the file; built as two publishable crates, `pile-markdown` (no GPUI) and `pile-editor` (`research/block-editor.md`, `PLAN-editor.md`) |
| Rendering | **Typora model** (decided 2026-10-09): markers hidden except in the span the caret touches, headings sized, tables as grids, code as cards. *Today*: styled source, every character visible | You dropped "every character visible" after studying Typora (`research/typora.md`) |
| Markdown parsing | `pulldown-cmark =0.13.4` as a window parser over a block tree; frontmatter scanned at byte 0 only | Fastest measured (2.5 ms at 1 MB), spec-complete, byte ranges (`PLAN-editor.md` D7) |
| Code highlighting | A host `Highlighter` in pile-editor; pile's choice (syntect or tree-sitter) is decided with size and latency numbers (`PLAN-editor.md` open question 4). *Today*: fences are styled as one block | The editor crate shouldn't impose a grammar set on other apps |
| Day pages | **Today's pile**: one continuous, endless page per day (`~/Pile/days/YYYY-MM-DD.md`), day starts at local midnight, no ⌘N; Dendron-style `id`/`created`/`updated` frontmatter | Time metadata without timestamps in your text (core-flows §2) |
| Edit log | Write-ahead, append-only JSON lines with checksums, op-based with snapshots: rebuild any document at any moment, recover a crash to within 100 ms | History can't be backfilled (`PLAN-v0-edit-log.md`) |
| Window model | **Typora**: a window shows one document and has a hidden sidebar (files + outline); files outside `~/Pile` open in a window rooted at their folder. *Built* | You pointed at Typora (`research/notes-corpus.md` §B 3.8) |
| Saving | Autosave everything; atomic; lossless. **A writer thread per open page** owns the file and the log and runs update/save/sync/close in order; the UI decides *when* (100 ms batches, save 300 ms after typing pauses, log sync every 2 s, on blur) and reads results on its tick. Only quit and day change wait for it | There is no save, and typing never waits on the disk (`PLAN-v0-core-flows.md` §5) |
| Vendored GPUI | `gpui-kit` and `gpui-base` 0.7.1 copied into `vendor/` with small patches: precompiled Metal shaders; a caret that can stop blinking and change width (`vendor/README.md`) | Runtime shader compilation cost first-launch time and memory; the stock caret blinked, repainting while idle (`SPIKES.md`) |
| Build toolchain | Full Xcode with the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`) | Needed to precompile the shaders |
| Caret | Steady (no blink), thin 2 px; a wide 9 px caret is reserved for a possible vim-lite mode marker | Nothing moves while you're not typing; no idle repaints |
| Formatting shortcuts | **None.** You type the syntax; Enter/Tab writing aids stay (⌘B/⌘I/⌘↩ were built and removed) | The styling shows the result; fewer keys to learn |
| Testing | `pile-core` unit tests for the log, saving and pages; `crates/pile/tests/flows.rs` runs whole user flows through the real window and key bindings and checks screen, file and log agree. Tests are checked to fail when the behaviour they cover is broken | What has to work is the flow (type, pause, quit, crash, come back), not one keystroke in isolation |
| Perf | Launch marks and minute samples in `.pile/perf.jsonl` (`pile perf`); `PILE_BENCH` focused launches with a keystroke probe, steady keystrokes and an idle sample (30 s watchdog); GPUI's histograms with `--features profiler`. `bench/budgets.json` are tripwires (rough ceilings), not targets; the measured baseline is `SPIKES.md` | Measure from day one, on the real input path (`research/benchmarking.md`) |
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
| Math and diagrams in the editor | `PLAN-editor.md` (Scope: Out), `research/editor-crates.md` §1.6 | After pile-editor 0.1 |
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
4. **Math and diagrams** in pile-editor (RaTeX, mermaid). Hidden markers, tables, code and images are no longer a
   later step: they are `PLAN-editor.md`, now.

Each step gets its own plan when it starts, grounded in the code at that time.

## Open questions

Collected in `PLAN-v0-core-flows.md` §11, `PLAN-v0-edit-log.md`, `PLAN-v0-ask.md` and `PLAN-v0-agent-platform.md`.
