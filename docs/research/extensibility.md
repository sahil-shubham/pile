# Extensibility, and the daily note as a view

Research for pile, 2026-10-12. Question from Sahil: how does pile become extensible enough that people do things he
hasn't thought of, and is the daily note the same kind of thing as a "view" like a reading board? No code; no plan
yet. Four studies, read in source and docs, in full under `research/extensibility/`:

| Study | What it read | Report |
|---|---|---|
| Obsidian | plugin API (`obsidian.d.ts` @9abd960), Dataview, Templater, Tasks, Bases, Rollover, community stats (8,739 plugins, 158.2M downloads, 2026-10-12) | [`obsidian.md`](extensibility/obsidian.md) |
| Journals and queries | Logseq (0.10.9 and master source), Roam + SmartBlocks, Tana, Capacities, Reflect Open, Heptabase, Mem, Amplenote, org-mode, org-roam, org-journal | [`journals.md`](extensibility/journals.md) |
| Extension architectures | Raycast, Zed (WIT @93d7456), VS Code, Neovim, Emacs, Claude Code skills/hooks/mods/routines, Codex skills/hooks, Agent Skills spec, MCP + MCP Apps, srt and Codex Seatbelt sandboxes, CVEs | [`architectures.md`](extensibility/architectures.md) |
| Use-case census | 100 cited use cases from showcases, example vaults, Templater/Logseq/Tana communities and agent vault repos, classified by input, output, trigger and UI | [`usecases.md`](extensibility/usecases.md) |

The hypothesis under test was the layer model from 2026-10-10: L0 files and frontmatter, L1 the agent (skills, MCP,
ACP agents), L2 triggers, L3 user commands, L4 fenced blocks filled by a skill, L5 code plugins deferred; extensions
only produce text, through the editor, sandboxed.

---

## 1. The daily note is a view: a file inside a view

Sahil's instinct holds, with one refinement every tool converged on independently: **the day page is a file, and
"Today" is a view that contains it.**

| Shape | Who | On disk | Computed |
|---|---|---|---|
| **File + computed sections around it** (most common) | Logseq (NOW/NEXT, scheduled, linked refs below the page, `journal.cljs:26-73`), Tana (`#day` Related content), Capacities (Today tasks), Heptabase (task panel), Reflect (calendar beside), org-roam (side buffer) | only what was typed, or written once by a template or an explicit append | sections defined **once for the day type** |
| File with embedded query text | Obsidian Dataview/Tasks/Bases blocks, Roam `{{query}}`, Logseq `{{query}}`, org dynamic blocks | the query text (org: also results, between markers) | results at render |
| Fully virtual | org-agenda; Roam and Amplenote only until the first keystroke | nothing | everything |

([journals.md](extensibility/journals.md) §6–7.3, [obsidian.md](extensibility/obsidian.md) "daily note as a view",
[usecases.md](extensibility/usecases.md) §4.1.)

What lands on a day page, and how, across Logseq, Roam, Tana, org, Capacities and others
([journals.md](extensibility/journals.md) §6):
- **Typed or appended** (your writing, captures from phone/email/voice, AI appends): into the file.
- **Template sections**: copied into the file **once at creation**, guarded by "the page is empty".
- **Carried-over tasks, due today, backlinks, created that day, on this day, habit trackers, calendar events**:
  **computed, outside the typed body**, in nearly every native implementation.

So a reading board and the day page are the same machinery: a **view definition** (sections, each a query or an
agent instruction) rendered around an optional writable file. The day page is that view with a date parameter and
one editable file; a reading board has no date and maybe no file; a weekly review is a date range.

Where tools broke this, they broke pile's file invariant (I1, "bytes never change unless edited"):
- **Logseq's file graph** rewrites whole pages on save, writes `collapsed:: true` when you fold, writes `id::` into
  *another* file when you reference a block, and saves query sort state into the file. It moved Markdown to
  maintenance mode on 2026-04-24 and stores everything in SQLite now ([journals.md](extensibility/journals.md) §1.5,
  §1.7).
- **Copying carry-over into the day file** is the most re-implemented and most fragile pattern: 18 Obsidian plugins;
  Rollover Daily Todos (150,950 downloads) documents todos lost from *both* notes when it races Templater, and ships
  its own 2-minute undo because file writes aren't undoable ([obsidian.md](extensibility/obsidian.md) §3.4).
- **Render-time sections on the busiest page** get slow: a 200-task query on Logseq's journal made home take 15–20 s
  (#4285); Tana runs searches "only when expanded" ([journals.md](extensibility/journals.md) §7.2).

---

## 2. What people actually extend notes for

From the 100-case census ([usecases.md](extensibility/usecases.md) §3) and Obsidian's download data
([obsidian.md](extensibility/obsidian.md) §4):

| Finding | Evidence |
|---|---|
| **Queries over your own notes dominate.** 49/100 use cases are stored queries rendered live; 76 take your own notes as input; only 19 touch an outside service or the web | Dataview 5.1M + Tasks 4.4M downloads; Bases is Obsidian's own biggest feature of 2025 |
| **Materialising text is the agent pattern.** 34/100 write results into files; Templater 10/11 and agent workflows 8/10 do, almost always by manual command | `/morning-brief`, `/rollup-daily`, nightly runs in agent vault repos |
| **Triggers that matter:** on create (11), schedule (3, all agents), on save (1) | The day page being created is the dominant case |
| **Custom UI:** 26/100 need more than markdown; 13 of those are calendars and charts | Excalidraw is the #1 plugin (8.46M); Kanban (2.74M) is just a markdown file with a different editor |
| **70/100 are daily notes, dashboards, reviews, lists or trackers.** Daily notes are text-shaped (3/26 need custom UI); dashboards and habit trackers carry most of the custom UI | |
| **Agents are the growth category.** Copilot (#10, 2.50M) and Claudian (#11, 2.38M, created Dec 2025) exist to embed Claude Code/Codex in the vault; Agent Client (ACP) 297k; kepano's `obsidian-skills` 49k★. Obsidian ships no AI itself, but a CLI, a headless client and skills | Reflect Open (MIT, `daily/YYYY-MM-DD.md`) chose "open files, CLI discovery, and `~/.agents`" instead of a plugin API |
| **"Append to today" is the most common command target, and every tool now exposes it** | QuickAdd 2.2M, Raycast "Append to Daily" 176k, iOS Shortcuts thread, Roam/Tana/Reflect/Heptabase/Logseq append APIs and MCP |
| **People want other tools to write into their notes** | Local REST API with MCP 784k, Advanced URI 672k |

---

## 3. The layer model, tested

| Layer | Verdict | Change |
|---|---|---|
| **L0 files + frontmatter** | Strongly supported. Bases stores views as YAML, never results; Kanban is markdown + frontmatter; AGENTS.md and SKILL.md are the most-adopted extension formats of 2025–26 | Decide **which bytes are queryable** early (frontmatter, task lines, links, headings, dates in filenames). Bases indexes only frontmatter, so users reshaped data into one note per task (TaskNotes 2.07M). **Never evaluate anything from note content** (Org's CVEs came from fields turning into code) |
| **L1 agent: skills, MCP, ACP** | Supported; the industry shape. Raycast's manifest bundles skills + one MCP server + tools + evals, almost exactly pile's L1 | **Markdown is a payload**: 341 of 2,857 ClawHub skills were malicious through instructions alone. **Trust binds to content**: the dominant real failure is a malicious *update* (postmark-mcp after 15 clean versions, GlassWorm, Open VSX), so pin by hash and re-ask on change |
| **L2 triggers** | Needed, riskiest, no standard format. Claude Code and Codex share a `hooks.json` shape, but its events are agent lifecycle, not document lifecycle | pile owns the vocabulary (`day.created`, schedule, command; on-save is barely used). Guards every tool learned: run only into an empty page, once per day, on one device, with a loop breaker (Tana's 60 s rule), serially per file, one undo group each, no veto over the user's edit. **Auto-run permission lives in `.pile/`, per device, never synced** (Obsidian's REF6598 attack came through a synced Shell Commands config) |
| **L3 user commands** | Supported, but not a separate layer: Claude Code merged commands into skills (`disable-model-invocation`), Codex has `allow_implicit_invocation` | A command is a skill marked user-invocable plus a key. First target: **append to today** |
| **L4 fenced blocks filled by a skill** | **Contradicted as written; supported once split** | **L4a query blocks**: the block stores only a deterministic query; pile renders results and never writes them; a few built-in renderers (list, table, tasks, calendar, chart) cover 13 of the 26 custom-UI cases. **L4b agent sections**: an instruction whose output is written by an explicit trigger or command, as a logged, undoable edit, never on open or save (Org dynamic blocks are the precedent) |
| **L5 code plugins** | Deferring is right: Zed's WASM extensions still can't draw UI after 2+ years and default to allow-all; Obsidian "cannot reliably restrict plugins" and plans permissions only after six years; VS Code and Raycast never retrofitted them | It leaves out ~20% of Obsidian's top-100 downloads (drawing, PDF annotation, slides, flashcards), most of which are separate apps. If it ever ships, it starts deny-by-default |

---

## 4. What the model was missing

1. **Views as a first-class thing.** The layers name *producers* of text, not *where computed text lives*. A view
   definition file (sections of L4a queries and L4b agent instructions, with a parameter like the page's date) is
   the missing noun; the day page and a reading board are both instances.
2. **View definitions belong to a page type, not each page.** Logseq `:default-queries {:journals}`, Tana's `#day`
   supertag and org custom commands attach sections to the kind of page. Logseq users complain about copying query
   bodies into every page.
3. **Dates relative to the page**, not "now": "due on this day" on last Tuesday's page means last Tuesday (Logseq
   t/22441; Tana `PARENT±n`; Bases `this`).
4. **Edits from views go to the source.** Ticking a carried-over task edits the day it lives in, as org-agenda,
   Tasks and Bases do. Dataview does it with no undo. pile needs a cross-file edit through the editor and log.
5. **View state stays out of the markdown.** Sort order, collapsed sections, chosen columns go in `.pile/`, keyed
   by page and block id (Logseq's churn is the counter-example).
6. **Provenance.** When text *is* copied in (template, carry-over, agent append), the edit log can say which trigger
   or skill wrote it; show that.
7. **A cost budget for view sections** on the most-opened page: background, cached, lazy when collapsed.
8. **Trust and updates** across L0–L4: folder trust for synced or shared piles, content-hash trust, no silent updates
   of anything that can instruct or execute.
9. **"Text, not paths."** The real sandbox escapes (srt, Claude Code, Codex CVEs) were the *unsandboxed host*
   following a symlink, loading config or running git hooks on something a sandboxed process wrote. Extension output
   must only ever become editor content at a location pile chooses; trigger and skill declarations live where no
   sandboxed process can write, including paths that don't exist yet.
10. **An inbound door.** Other agents and tools want to write into pile (MCP server, CLI, URL). If those writes
    bypass the editor, they bypass undo and the log.
11. **Evals.** Raycast puts `evals` in the manifest; Claude ships a skill-creator eval loop. Nothing says how a
    trigger or agent section is tested.

---

## 5. What this suggests for pile

All [INFERENCE]: a direction to decide, not a plan.

**The model, restated:**

```mermaid
flowchart LR
  F["files: days/*.md, notes, reading/*.md<br/>(what you typed, or explicit logged appends)"]
  V["view definitions: agent/views/day.md, reading.md<br/>sections = query blocks + agent sections"]
  S["skills, triggers, MCP, agents<br/>(declared in files, trusted per device)"]
  P["pile renders a view:<br/>the writable file, plus computed sections"]
  F --> P
  V --> P
  S -->|"writes through the editor:<br/>undoable, logged, attributed"| F
```

- **`days/YYYY-MM-DD.md` stays what you and explicit actions wrote.** Today's page is rendered with
  `agent/views/day.md`: sections such as open tasks from earlier days, due on this day, written on this day, a
  morning brief. Sections render as block widgets around the file (pile-editor's block decorations, I4), never as
  bytes in it.
- **Query sections (L4a)** are deterministic and instant: a small query language over the queryable bytes, results
  rendered by a handful of built-in renderers, ticks routed to the source file.
- **Agent sections (L4b)** run on a trigger or command. Their output needs a stored home other tools can read. Two
  options, both evidenced:
  - its own dated file (`agent/days/2026-10-12.md`), shown in the section; the day file stays yours;
  - appended into the day file as a logged, attributed edit, as agent vault workflows do today.
- **Carry-over is a query by default**, not a copy. "Move open tasks here" is a command, one transaction across both
  files, for people who want the Rollover behaviour.
- **"Freeze"** materialises a view's current sections into its file as plain markdown, one undoable edit, so the file
  tells the whole story outside pile when you want it to.
- **A reading board** is `agent/views/reading.md` over `reading/*.md` (frontmatter `url`, `read`), plus an agent
  section or a skill that archives. Nothing in pile is specific to reading.
- **Extension surfaces**, in order: files and conventions; view definitions; skills (with commands as user-invocable
  skills); triggers (`day.created`, schedule, command) with the guards above; MCP and ACP agents; later, perhaps,
  sandboxed code plugins.

How this lands on existing plans: pile-editor already has block decorations that can't change structure (D9) and
the change model that cross-file edits and attribution need (D3, D4); the agent-platform plan has skills, MCP and the
sandbox. New work is the view definition format, the query engine and renderers, triggers with their guards, the
inbound door, and trust state.

---

## 6. Decisions for Sahil

1. **Is "a file inside a view" the model?** Day page = your file plus computed sections from one view definition;
   reading board = same definition, no date.
2. **Where agent output goes on the day page:** its own dated file shown in a section (day file stays yours), or
   appended into the day file as a logged, attributed edit.
3. **Carry-over:** a query section by default, with "move here" as a command?
4. **Query syntax:** pile's own small language, or read an existing one so posted snippets work (Dataview and Tasks
   are MIT; Bases YAML is Obsidian's format)?
5. **Inbound door:** should other agents and tools write into pile through an MCP server and CLI that go through the
   editor and log?
6. **Next step:** write `PLAN-views-and-extensions.md` in the editor plan's style, or fold it into the agent-platform
   plan.
