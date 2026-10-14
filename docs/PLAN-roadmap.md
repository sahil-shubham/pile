# pile: write, read and work with an agent, on files you own

Status: **rev 5 (2026-10-12).** Rewritten around the vision that came out of building v0 and the research since
(2026-10-08 → 10-12). Rev 4's scope cut ("the core before breadth") still holds; what changed is what the core *is*.
Rev 1–3 are parked in `archive/`. The `PLAN-v0-*` documents describe what was built in v0 and stay accurate for it;
where this roadmap supersedes them, it says so.

---

## The product

**pile is where you write, read, and work with an agent, on files you own.** Markdown is what you write and read;
the agent works with anything (scripts, JSON, CSV, HTML, images, APIs) to get things done.

1. **One surface for writing and reading.** Day pages, notes, skill files, archived articles and reviews all open in
   the same editor: Typora-grade (markers hidden except where the caret is, headings sized, tables as grids, code as
   cards), byte-faithful (bytes you didn't touch never change), and never crashing.
2. **The agent is how pile gets extended.** You say what you want ("carry my open tasks over", "review my month",
   "archive these links and keep a reading board"), and the agent turns it into skills, triggers and views you own as
   files. A skill is whatever does the job: instructions, plus scripts that call APIs or process hundreds of files at
   once, in any language. pile doesn't build those behaviours; it builds the pieces they're made of.
3. **Threads are how you and the agent work together.** A thread has its own view: the conversation, and the diff of
   everything it changed. You select any part of the diff, the transcript or a file and start typing to leave a
   comment; comments queue up in the thread; you send them in one go (Delta's model). Whatever the agent changes in
   your files reaches them through pile: the diff shows it, you apply it, and it's undoable, logged and labelled with
   what wrote it. Runs started by a trigger appear as threads too, so nothing happens out of sight.

### What pile builds, and what people build with it

| pile builds (the pieces) | People build with their agent (examples, not features) |
|---|---|
| The editor, and reading in it | Carrying open tasks into today |
| Threads: own view, diffs, queued comments, edits through the editor | Weekly and monthly reviews over the day pages |
| Facts with sources: queries over notes (tasks, highlights, headings, frontmatter) that the agent and views share | Archiving articles with their discussions; a reading board |
| Views: a file plus computed sections (the day page is one) | A morning brief; a habit tracker; a project dashboard |
| Triggers (day created, schedule, command), with guards and per-device trust | Whatever they think of next |
| Skills (instructions and scripts), MCP, external agents over ACP, a sandbox that lets them run | |

The test for anything new: is it a piece, or one person's behaviour? Pieces go in pile; behaviours go in someone's
`~/Pile/agent/`.

### Principles

1. **Your files are the truth.** Your files in `~/Pile` (and any folder you open), markdown or not. Bytes change only
   through recorded edits; every edit, yours or the agent's or a trigger's, is undoable, in the edit log, and
   attributed.
2. **The agent gets all the freedom it can use, inside a boundary.** It can run commands and scripts, install tools
   and write any file, in its own sandboxed workspace. The boundary is where its work meets yours: what it changed in
   your files shows up as a diff in its thread and lands through pile, and it can't reach your secrets (keys, SSH,
   other apps' data). **The network is off unless you grant it to a thread** (hosts you name, through pile's proxy):
   it reads your notes, so the network is how they would leave.
3. **Nothing out of sight.** Every command it runs and every file it changes is in its thread; background runs are
   threads you can read; behaviours are files you can read.
4. **Behaviours are files, in formats other tools use** (`SKILL.md` with its `scripts/`, `mcpServers` JSON, ACP).
   Permission to run them automatically is per device and bound to their content.
5. **Calm and fast.** Measured from day one (`SPIKES.md`); the parser never crashes the editor (`PLAN-editor.md` D23).
6. **Local and private.** No account, no telemetry; model requests go only to zero-retention endpoints or to a model
   on your machine.

### Why the core first (unchanged from rev 4)

Every earlier attempt spent its attention on breadth before the core felt right: pile.quest (an agent co-editing the
same note, readers, a Python/Node runtime), liminal (sidebar, settings and embeddings while typography stayed
"deferred"), and this plan's rev 1–3 (everything designed before a page was written). What you actually did for years
was write daily notes (436 in your Obsidian vault) and open loose files (`research/notes-corpus.md`). The core is still
that, now with reading and the agent in it.

---

## Status (2026-10-13)

| | What | Where |
|---|---|---|
| **Built** | Write, for day pages: today's page (`days/YYYY-MM-DD.md`), the write-ahead edit log and `pile history`, atomic saves on a per-page writer thread (silent; only a failure shows), each line's age from the log when the page is still, title bar, style system, styled-source markdown with list/quote/task continuation, wrapped items hanging under their text and indent guides that end with the list; one monospaced font from the installed ones (Iosevka, else Menlo) in a column that widens with the window; Vim keys (pile → Vim Keys) with a solid block caret, leader keys and one undo per change | `crates/pile-core`, `crates/pile`; `PLAN-v0-core-flows.md` §4–5, `PLAN-v0-edit-log.md` |
| **Built** | Images: dropped or pasted images copied into `assets/` by content and linked; `![](…)` and Obsidian `![[…]]` found next to the note, from the root, or by name; shown under the caret's line | `PLAN-v0-core-flows.md` §4.4 |
| **Built** | Snapshots to a folder you pick (pile → Backup Folder…): content-addressed, write-once, hourly / new day / quit; `pile snapshots`, `pile backup`, `pile restore` | `PLAN-v0-core-flows.md` "Snapshots" |
| **Built** | Open and find: Finder / Dock / `pile`, `pile .`, `pile path[:line]` / ⌘O, a window per folder, sidebar (files, outline), back/forward, day stepping; the picker: files (⌘P, `Space Space`) and text search (⌘⇧F, `Space /`) with a preview beside the list; history follows a moved file and survives moving the whole pile; saving never rewrites frontmatter; `pile.app` reinstalled after every commit | `PLAN-v0-core-flows.md` §3, §6–7 |
| **Built** | Threads (T1–T3): ⌘L opens a card under the line with a thread note in `threads/`; the note is the conversation, ⌘↩ sends it, the answer streams into it as the agent's (your caret and undo untouched); threads sit on their text (tint, or a dot for a spot), follow your edits, open as the caret comes to them, and are listed in the sidebar's Threads tab; bars show who wrote each line. Read-only agent, OpenRouter pinned to zero retention, raw traffic in `.pile/threads/`, its character from `agent/SOUL.md`; it writes only its answers and `agent/feedback.md`. The Ask panel is gone | `crates/pile-agent`, `PLAN-threads.md` |
| **Built** | Perf from day one (launch marks, `pile perf`, `scripts/bench.sh --pile/--open`); 2026-10-13 on the journal: 262 ms to typing, ~50 MB at rest, memory traced by kind | `SPIKES.md` |
| **Built** | Links: `[[` lists notes as you type (`[[.work` stems of this page, `[[Name` any note) and offers **New note …**, which makes the page and writes a Markdown link; `gd` / ⌘-click follow Markdown, wiki and Obsidian day links | `PLAN-stems.md` S1–S2 |
| **In use** | Your journal: 614 Obsidian days copied into `~/Projects/journal` (`~/Pile` links to it), written in daily | — |
| **Parked** | **pile-editor**, the Typora-model editor (E0–E7): styled source in one font is good enough for daily use; comes back if hidden markers or sized headings are missed | `PLAN-editor.md` |
| **Researched** | **Threads**: own view, diff of a thread's changes, queued comments, where agent writes land, anchoring, attribution; decisions pending | `research/threads.md` → `PLAN-threads.md` |
| **Researched** | Views and extensibility: the day page as a file inside a view; query blocks and agent sections; triggers and their guards | `research/extensibility.md` |
| **Not started** | Agent platform: hosting external agents over ACP, skills, MCP, sandbox (network off by default) | `PLAN-v0-agent-platform.md` (to be revised after threads) |

## Backlog (2026-10-13)

What's left, in the order it should go. Daily use comes first: whatever annoys you goes in `agent/feedback.md`, and
that list reorders this one.

**Next**
1. **Stems** (`PLAN-stems.md`): typing and following links built (S2, most of S1). Left: ⌘⇧-click, missing links
   dimmer, the picker for a link that leads nowhere, the note's connections (S4). Stemming a selection is on hold.
2. **Threads** (`PLAN-threads.md`): T1–T3 built; in daily use, and what's rough reorders the rest. Then proposals
   as diffs you choose from.
   Focus mode: day stems cover writing apart (open the `.work` note); Typora-style dimming is a later option.
3. **S3-compatible target for snapshots**: the same write-once format to R2 / B2 / MinIO / AWS, encrypted on the Mac
   before upload (keys in the Keychain, keyed-hash object names); the cloud holds copies, links stay local.
4. **Pile chooses the journal folder**: pile → Journal Folder…, kept in `~/Library/Application Support/pile/`, read
   by the app and the `pile` command; then drop the `~/Pile` link. `PILE_DIR` stays for tests.
5. **Install from the commit, not the working tree**: the post-commit hook builds whatever is in the folder, half-done
   work included; it should build the commit it was run for.

**Soon**
6. **Days navigation**: a Days view grouped by relative time that widens with age (Today, Yesterday, this week by
   weekday, Last week, Earlier this month, months, years), each day with its first line and its stems.
7. **Vim**: `.` after Visual changes; registers and marks; `G`/`o` on a file's final line break (pile shows an empty
   last line, so `o` there leaves a blank line Vim wouldn't).
8. **Picker**: day pages as dates in the list ("16 Jun 2025:14"); searching the whole pile from a window opened on one
   file (today it searches that file's folder).
9. **A View menu / commands in the picker**: on hold while you try the leader keys.
10. **Snapshots**: logs are stored whole, so a log that grew is copied again each snapshot (fine at today's size;
    chunking later); old snapshots are never thinned.

**Then**
11. **Agent beyond threads**: proposals, queued comments, skills and memory learned as proposals, sharing
   (`PLAN-threads.md` "Later").
12. **Agent platform**: ACP agents, skills, MCP, Seatbelt sandbox, network off unless granted per thread.
13. **More than one Mac**: edit logs are per device; history of edits made elsewhere arrives as one outside change.

**Known and accepted for now**
- Text from before pile first opened a file has no age. Ages are per line, not per word.
- Under the block caret the letter is redrawn in the body font (all one family now, so it matches).
- Notes added in Obsidian after the import don't reach the journal; the import was one-time.

---

## Order (rev 5, parked 2026-10-13)

The longer arc below still holds for the editor and the agent, but the backlog above comes first: pile is used daily
now, and that use decides what's next. The editor tranches wait until styled source stops being enough.

```mermaid
flowchart LR
  E0["E0–E2: pile-markdown<br/>state, parser, commands<br/>(no GPUI)"]
  T["threads research<br/>→ PLAN-threads.md"]
  E3["E3–E5: pile-editor<br/>element, IME, tables, code"]
  TH["threads: view, diff,<br/>queued comments,<br/>agent edits through the editor"]
  E6["E6: pile switches to pile-editor"]
  P["agent platform:<br/>external agents, skills,<br/>MCP, sandbox"]
  V["views and triggers"]
  E0 --> E3 --> E6
  T --> TH
  E3 --> TH
  TH --> P --> V
  E6 --> V
```

1. **Now, in parallel:** pile-editor E0–E2 (no GPUI: text, changes, parser, decorations, commands) and the threads
   research and plan. Neither waits on the other.
2. **Then:** pile-editor E3–E5 (the element, IME, tables and code), and threads built on it: the thread view and its
   diff render with pile-editor, and agent edits are pile-markdown transactions.
3. **pile switches to pile-editor (E6)** after a week of your real use.
4. **Agent platform:** external agents over ACP (which agent pile hosts by default is open), skills, MCP, the sandbox.
   Revised after threads, since threads decide how any agent's writes reach your files.
5. **Views and triggers:** view definitions, query blocks and agent sections, `day.created` / schedule / command
   triggers with their guards. This is what makes "carry my tasks over" or "review my month" something a person sets
   up in a sentence.
6. **Publish** `pile-markdown` and `pile-editor` 0.1 (E7).

Each step gets its own plan, grounded in the code at that time.

---

## Decisions

| Decision | Choice | Why / where |
|---|---|---|
| Stack | Rust + GPUI via `gpui-kit =0.7.1` (gpui-base), patched in `vendor/` | Native, small, fast; we own the look (`research/gpui-base.md`, `vendor/README.md`) |
| Editor | **pile-editor**, our own Typora-model editor, as `pile-markdown` (no GPUI) + `pile-editor`, MIT OR Apache-2.0, published from this repo. Until E6, the gpui-base `Editor` | Nothing in Rust does live preview without rewriting the file (`research/block-editor.md`, `PLAN-editor.md`) |
| Rendering | Typora model: markers hidden except in the span the caret touches; headings sized; tables as grids; code as cards; frontmatter shown as a muted block | `research/typora.md`, `PLAN-editor.md` D10 |
| The document | The file's bytes; changes only through recorded changes; untouched bytes never change | `PLAN-editor.md` I1 |
| Parsing | pulldown-cmark, vendored at a reviewed upstream commit, as a window parser; never crashes the editor (fuzzed, panic-free ingest, contained) | `PLAN-editor.md` D7, D23 |
| Threads | **Own view, with the diff of what the thread changed; select anything and type to queue a comment; send queued comments together** (decided 2026-10-12, Delta's model) | `research/delta.md` §3; details in `research/threads.md` |
| Agent writes | Any file, any format, in the thread's sandboxed workspace; what changed in your files reaches them through pile (diff in the thread, applied through the editor for text, as whole-file changes otherwise): undoable, logged, attributed. Default (proposal or live) is decided in the threads plan | `research/threads.md` §2 |
| Agent | **Full freedom inside the sandbox:** shell, scripts in any language, package managers, MCP, subagents; the web and APIs only on hosts you grant the thread (network off by default, see Sandbox). pile hosts an existing agent over ACP for this (fx and pi both qualify; the default is open); pile's own read-only loop (built, Ask) stays for quick questions | Decided 2026-10-12 ("the agent should have the freedom it can get"); `research/agent-extensibility.md` §4 |
| Privacy | OpenRouter pinned to zero-retention endpoints (`provider.zdr` per request, or a guardrail on the key for agents that can't send it), or a local model; key in the keychain | `PLAN-v0-ask.md` §4; [OpenRouter ZDR](https://openrouter.ai/docs/guides/features/zdr) |
| Extensibility | Files and conventions; skills (instructions plus `scripts/`, which run in the sandbox; commands are user-invocable skills); MCP; ACP agents; views (query blocks render-only, agent sections written by explicit, logged edits); triggers with guards and per-device trust. Code plugins in pile itself deferred | `research/extensibility.md` §3, §5 |
| Day page | **A file inside a view:** `days/YYYY-MM-DD.md` holds what you and explicit actions wrote; "Today" renders it with computed sections from one view definition | `research/extensibility.md` §1 |
| Edit log | Write-ahead, append-only, checksummed, op-based with snapshots; fed by the editor's changes, not a diff | `PLAN-v0-edit-log.md`, `PLAN-editor.md` |
| Saving | Autosave, atomic, lossless, on a writer thread per open file; typing never waits on the disk | `PLAN-v0-core-flows.md` §5 |
| Window model | Typora's: a window shows one document; files outside `~/Pile` open in a window for their folder | `PLAN-v0-core-flows.md` §3 |
| Sandbox | Generous inside, firm at the edges: each thread's agent runs under a Seatbelt profile whose only writable folders are its workspace and scratch space; **network off by default** (decided 2026-10-12): an agent that reads your notes and can reach the network can send them anywhere, and a model provider's zero retention doesn't cover that. A thread gets network only when you grant it, per thread, as an allowlist of hosts through pile's proxy; secrets (keychain, `~/.ssh`, cloud credentials, other apps' data) unreadable; fail closed; skill and trigger declarations live where no sandboxed process can write | `research/sandboxing.md`, `research/extensibility/architectures.md` §6 |
| Word motion | Each platform's own segmenter (macOS `CFStringTokenizer`, ICU on Windows, ICU4X on Linux), UAX #29 by default | `PLAN-editor.md` D14 |
| Code highlighting | A host `Highlighter` over nine classes; pile's choice measured on your fences in E5 (syntect, tree-sitter, a CPU port of gpu-lexer) | `PLAN-editor.md` D17 |
| Caret | Steady, thin 2 px; in Vim's Normal mode a solid block pile paints over the character, styled as the page styles it | `PLAN-v0-core-flows.md` §4.3 |
| Testing | Whole user flows through the real window, checked to fail when the behaviour breaks; fuzzing and property tests in the editor crates | `PLAN-editor.md` D20 |
| Perf | Measured on the real input path; budgets are tripwires; baseline in `SPIKES.md` | `research/benchmarking.md` |
| Platform | macOS arm64 first; nothing in pile-markdown is macOS-specific | |

---

## Not now

| Parked | Where the thinking lives | Comes back |
|---|---|---|
| Math and diagrams in the editor | `PLAN-editor.md` (Scope: Out) | After pile-editor 0.1 |
| Code plugins (WebAssembly) | `research/extensibility.md` §3 | Only if files, skills and views can't do something real |
| Rich paste, spell check, multi-cursor UI | `PLAN-editor.md` (Scope: Out) | Each with its own plan (Vim keys are built: `PLAN-v0-core-flows.md` §4.3) |
| Capture from other apps (append to today from the phone, the launcher, other agents) | `research/extensibility.md` §2, §4 (the inbound door) | With the agent platform, through the editor |
| Command bar, global summon, tray | `archive/PLAN-shell-and-editor.md` §4.5 | When the agent needs it |
| Linux, Windows, release pipeline | `archive/PLAN-roadmap-rev3.md` | After the core |

---

## Open questions

- **Threads** (`research/threads.md` §8): where pile's own agent writes by default (proposal or live); external
  agents in a per-thread workspace; ⌘Z for your edits only; comment mode in pages; the blame tint.
- **Agent host:** which external agent is the default (fx, pi, or another ACP agent), and whether pile's own loop
  stays for Ask.
- **Views and extensibility** (`research/extensibility.md` §6): where a skill's daily output goes; query syntax; the
  inbound door.
- **Editor** (`PLAN-editor.md`, Open questions): day-page frontmatter, accessibility scope, custom key bindings,
  block markers on the caret line.
- **Older, still open:** the keystroke tripwire (16 ms vs "within the next frame", `SPIKES.md`); Ask's answer viewer
  size; reporting pulldown-cmark's `:::` range bug upstream.
