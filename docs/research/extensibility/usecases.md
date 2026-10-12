# Use-case census: what people build when a notes tool lets them extend it

Slice: **UseCaseCensus** · written 2026-10-12 · for pile's extensibility hypothesis (L0 files/frontmatter, L1 agent+skills/MCP/ACP,
L2 triggers, L3 user commands, L4 skill-filled fenced blocks, L5 WASM later).

## 0. Method, sources, caveats

- **100 concrete use cases**, each with a link to the post, file or listing it came from (table §2). Mix:
  45 Obsidian forum *Share & showcase* threads/posts, 6 plugin-catalogue entries, 9 Dataview example vault, 11 Templater *Templates Showcase*,
  12 Logseq forum/marketplace/config, 3 Tana, 2 Raycast, 10 agent/Claude-Code vault repos, 2 Reddit, plus the
  plugin-popularity census in §1 and §3.2.
- Forum data was pulled from the Discourse JSON API (`/c/share-showcase/9/l/top.json?period=all`, `/t/<id>.json`, and every
  post of the two Dataview showcase threads: 736 + 260 posts, sorted by likes). Logseq: `discuss.logseq.com` categories
  *Look what I built* (11) and *Queries* (20), top of all time. Templater: GitHub GraphQL over the *Templates Showcase*
  discussion category (163 discussions). Counts are "likes"/"upvotes" as of fetch.
- Download numbers: `obsidianmd/obsidian-releases/community-plugin-stats.json` at commit `1ca42086a1`
  (2026-10-12T00:30Z; 8,739 plugins, 158,191,563 downloads total) — https://github.com/obsidianmd/obsidian-releases ;
  Logseq marketplace `stats.json` (sum of release-asset downloads; fetched 2026-08-06 by their bot) —
  https://github.com/logseq/marketplace ; Raycast install counts from https://www.raycast.com/store/category/productivity .
- Repos cloned read-only under `~/ref/`: `obsidian_dataview_example_vault@dfc8022`, `skills@dbd4588` (anthropics),
  `obsidian-skills@3ccff53`, `claude-obsidian@32ac5a0`, `obsidian-claude-pkm@ef1e4da`, `obsidian-daily-ops@54180ce`,
  `agent-second-brain@7828ed6`, `claudesidian@6c56f35`, `obsidian-kanban@5134c05`.
- **Reddit is under-sampled.** reddit.com, old.reddit JSON, four redlib mirrors and a headless browser were all blocked
  ("You've been blocked by network security"). Only two Reddit rows, taken from search-result snippets; their upvotes were
  not observable. The Obsidian forum's *Share & showcase* (first 2 pages of top-of-all-time) stands in for it.
- **Bias:** showcases over-represent power users and 2021–2023 (the Dataview boom). Agent-driven workflows are 2025–2026
  and have far fewer users per repo, but stars are high (below). The `anthropics/skills` repo (180,569★) has no
  note-workflow skills beyond generic `doc-coauthoring`/`internal-comms`; note workflows live in community repos.
- Raw fetches (forum JSON, plugin stats, Templater discussions, Logseq config/stats) were kept in `/tmp/ext-research/usecases-data/` during the study and are not preserved; every row cites its public source.
- Classification of each row (inputs/output/trigger/UI) is mine, made from the cited text; ambiguous calls are noted.

### Legend for the table

| Column | Codes |
|---|---|
| **In** (inputs) | N own notes (incl. frontmatter/inline fields) · T time/date · X external service/API with account (Readwise, Slack, Zotero, calendar) · W public web · U user typing/prompt at run time |
| **Out** (output) | V computed view/dashboard rendered from data · W UI widget beyond text (grid, chart, board, map, panel) · F new file(s) · E edits to existing note(s) incl. insert-at-cursor/append · Nt notification · C chat answer |
| **Trigger** | M manual (command, hotkey, button, slash command) · C on file create (template) · S schedule · Sv on save · L live (re-evaluated at render / continuously) |
| **UI** (needs custom UI beyond markdown?) | — no: list/table/text suffices · ~ degradable: nicer with a widget (progress bar, image grid, CSS columns, sidebar) but a markdown rendering works · Y yes: calendar grid, chart, drag board, map, graph, drawing, form inputs |
| **Asm** (how the content is assembled) | Q stored query, results computed at render (bytes unchanged) · M materialised: results written into a file · V virtual: shown by the app, nothing in the file · T static template text typed/inserted once |
| **Source label** | OF = Obsidian forum topic#post (likes) · DV = Dataview example vault · TD = Templater showcase discussion (upvotes) · LS = Logseq forum topic · dl = Obsidian community-plugin downloads |
| **Kind** | daily = daily-note content · dash = dashboard/home · review = weekly/periodic review · habit = habit/metric tracker · list = reading/media list · · = other |

## 1. Popularity anchors (what the numbers say before any reading)

Top Obsidian community plugins by downloads (stats commit `1ca42086a1`), with my category:

| Rank | Plugin | Downloads | What | Category |
|---|---|---|---|---|
| 1 | Excalidraw | 8,457,894 | drawings in the vault | custom UI (drawing) |
| 2 | Templater | 5,874,522 | dynamic templates, JS at insert time | generate text |
| 3 | Dataview | 5,123,115 | query language over notes, live | query view |
| 4 | Tasks | 4,391,967 | tasks across vault + `tasks` query blocks | query view |
| 7 | Calendar | 3,181,707 | month grid to navigate daily notes | custom UI (calendar) |
| 9 | Kanban | 2,741,611 | markdown-backed boards | custom UI (board) |
| 10 | Copilot | 2,504,172 | "Run AI agents such as Claude Code, Codex… inside your vault" | agent |
| 11 | Claudian | 2,383,085 | Claude Code/Codex embedded as collaborators | agent |
| 14 | QuickAdd | 2,224,137 | capture/macros into notes | generate text |
| 15 | TaskNotes | 2,069,215 | note-per-task with calendar, pomodoro | custom UI |
| 21 | Homepage | 1,379,240 | open a note/base/workspace on startup | dashboard entry |
| 22 | Smart Connections | 1,234,871 | related notes via embeddings | agent/view |
| 31 | Day Planner | 901,297 | daily tasks as time blocks on a timeline | custom UI |
| 36 | Local REST API with MCP | 783,674 | other tools/agents read+write the vault | inbound API |
| 37 | Periodic Notes | 777,144 | daily/weekly/monthly notes | generate text |
| 89 | Agent Client | 296,647 | "Chat with Claude Code, Codex, Gemini CLI… via the Agent Client Protocol" | agent (ACP) |

Source: https://raw.githubusercontent.com/obsidianmd/obsidian-releases/1ca42086a1/community-plugin-stats.json and
`community-plugins.json` (descriptions). Logseq marketplace equivalents: `logseq-journals-calendar` 269,582,
`logseq-todo-plugin` 204,672, `logseq-plugin-gpt3-openai` 84,893, `logseq-agenda` 82,818 (1,001★), `logseq-heatmap`
80,406, `logseq-kanban-plugin` 59,129. Raycast: Obsidian extension 176,352 installs, Apple Notes 156,002
(https://www.raycast.com/store/category/productivity). Agent vault repos: `kepano/obsidian-skills` 49,415★ (MIT),
`AgriciDaniel/claude-obsidian` 15,468★ (MIT), `heyitsnoah/claudesidian` 2,598★ (MIT), `ballred/obsidian-claude-pkm`
1,876★ (MIT), `smixs/agent-second-brain` 398★ (MIT). Showcase engagement: Dataview snippet showcase 1,602 likes /
243,823 views / 735 posts (https://forum.obsidian.md/t/13673); DataviewJS showcase 743 / 169,673 / 334
(https://forum.obsidian.md/t/17847); Logseq "Queries for task management" 152 likes / 43,673 views
(https://discuss.logseq.com/t/14937).

## 2. The census (Q1 + Q2): 100 use cases

| # | Use case | Source | What it does | In | Out | Trigger | UI | Asm | Kind |
|---|---|---|---|---|---|---|---|---|---|
| 1 | Upcoming assessments by due date | [OF 13673#2 (31 likes)](https://forum.obsidian.md/t/13673/2) | Table of uni assessments with dueDate ≥ today | N,T | V | L | — | Q | dash |
| 2 | Recently edited / created files on start page | [OF 13673#5 (20)](https://forum.obsidian.md/t/13673/5) | Two tables of files touched in last 3 days on an Index page | N | V | L | — | Q | dash |
| 3 | Per-project bibliography | [OF 13673#4 (23)](https://forum.obsidian.md/t/13673/4) | Literature notes tagged #literature/thesis listed as a bibliography | N | V | L | — | Q | · |
| 4 | Book list / digital bookshelf | [OF 13673#286 (40), #503 (13)](https://forum.obsidian.md/t/13673/286) | Table of books with cover image, priority, progress bar | N | V | L | ~ | Q | list |
| 5 | D&D campaign cross-reference | [OF 13673#30 (24)](https://forum.obsidian.md/t/13673/30) | NPCs/factions/locations cross-referenced by tag conventions | N | V | L | — | Q | · |
| 6 | Article pipeline by market | [OF 13673#47 (30)](https://forum.obsidian.md/t/13673/47) | Articles with status pitched/drafted/published per market | N | V | L | — | Q | dash |
| 7 | Notes touched on this daily's date | [OF 13673#139 (22)](https://forum.obsidian.md/t/13673/139) | Daily-template query listing notes modified on that day | N,T | V | C+L | — | Q | daily |
| 8 | Ad-hoc symptom tracker | [OF 13673#604 (19)](https://forum.obsidian.md/t/13673/604) | `symptoms::` inline field in dailies rolled up into a table | N | V | L | — | Q | daily |
| 9 | Year→quarter→month→week roll-ups | [OF 13673#81 (20)](https://forum.obsidian.md/t/13673/81) | Nested periodic notes linked and summarised several levels deep | N | V | L | — | Q | review |
| 10 | Nearby people and places | [OF 17847#2 (14)](https://forum.obsidian.md/t/17847/2) | From a person/place note, list others within N km (frontmatter coords) | N | V | L | ~ | Q | · |
| 11 | Upcoming birthdays | [OF 17847#6 (24)](https://forum.obsidian.md/t/17847/6) | Next birthday + age for people notes in a date window | N,T | V | L | — | Q | daily |
| 12 | Real previous/next daily links | [OF 17847#21 (41)](https://forum.obsidian.md/t/17847/21) | Nav links to nearest existing daily notes (gaps allowed) | N,T | V | L | — | Q | daily |
| 13 | Weekly habit roll-up | [OF 17847#93 (17)](https://forum.obsidian.md/t/17847/93) | Weekly table of habits listed under a 'Habits' header in each daily | N | V | L | ~ | Q | review |
| 14 | Habit streaks and totals | [OF 17847#110 (8)](https://forum.obsidian.md/t/17847/110) | Streak + total count per habit from daily frontmatter | N | V | L | ~ | Q | habit |
| 15 | GitHub-style heatmap of activity | [OF 17847#142 (11); heatmap-calendar 178,551 dl](https://forum.obsidian.md/t/17847/142) | Year heatmap of a tracked value across dailies | N | W | L | Y | Q | habit |
| 16 | Weekly note collating daily lists | [OF 17847#15 (10)](https://forum.obsidian.md/t/17847/15) | Weekly note pulls list items from that week's dailies via regex | N,T | V | L | — | Q | review |
| 17 | Birthdays shown in new daily notes | [OF 17847#158 (6)](https://forum.obsidian.md/t/17847/158) | Daily note shows birthdays of people whose date matches | N,T | V | C+L | — | Q | daily |
| 18 | Dangling-link / missing-page list | [OF 17847#96 (11), #146 (9)](https://forum.obsidian.md/t/17847/96) | All [[links]] without a target page, click to create | N | V | L | — | Q | · |
| 19 | Vault-wide YAML key audit | [OF 17847#184 (13)](https://forum.obsidian.md/t/17847/184) | Every frontmatter key and where it is used | N | V | L | — | Q | · |
| 20 | Goodreads → book frontmatter | [OF 17847#226 (11)](https://forum.obsidian.md/t/17847/226) | Fetch book metadata from Goodreads id into the note | W | E | M | — | M | list |
| 21 | Freeze a query into a static table | [OF 17847#225 (12)](https://forum.obsidian.md/t/17847/225) | Templater runs dataviewjs once and writes a plain markdown table (publishable) | N | E | M | — | M | · |
| 22 | Daily note: breadcrumbs, tasks carried by hand, comm/work logs | [OF 3057 (123 likes, 52.7k views)](https://forum.obsidian.md/t/3057/1) | Template + espanso; undone tasks copied forward manually with a '!' per deferral | T,U | F | C+M | — | T | daily |
| 23 | Daily + weekly review with metrics | [OF 17021 (101 likes)](https://forum.obsidian.md/t/17021/1) | Inline fields (sleep, energy, habits) in dailies; weekly/monthly averages; buttons add tasks/workouts | N,T,U | V+F | C+L+M | ~ | T+Q | review |
| 24 | Monthly concat of daily subheadings | [OF 15619 (106 likes)](https://forum.obsidian.md/t/15619/1) | CLI script gathers each '## Reading Log'/'## Health' section into a monthly file for review | N | F | M | — | M | review |
| 25 | Calendar + tasks for daily notes | [OF 3218 (120 likes)](https://forum.obsidian.md/t/3218/1) | Calendar grid to navigate dailies, tags for task workflow | N,T | W | L | Y | V | daily |
| 26 | SVG year timeline in daily note | [OF 31418 (188 likes)](https://forum.obsidian.md/t/31418/1) | Template inserts SVG bar of the year with today's dot (later a plugin) | T | W | C | Y | T | daily |
| 27 | Zotero annotations → literature notes → dataview | [OF 15536 (281 likes, 110k views)](https://forum.obsidian.md/t/15536/1) | Export PDF highlights to notes, then query them | X,N | F+V | M+L | — | M+Q | list |
| 28 | Reading progress bar | [OF 33144 (58 likes)](https://forum.obsidian.md/t/33144/1) | HTML <progress> driven by page counts in frontmatter | N | W | L | ~ | Q | list |
| 29 | Hypothes.is annotations import | [OF 17225 (54 likes)](https://forum.obsidian.md/t/17225/1) | Templater script pulls web annotations into a note | W | F | M | — | M | list |
| 30 | iOS Shortcuts: append to daily note | [OF 15149 (430 likes, 87k views)](https://forum.obsidian.md/t/15149/1) | Share-sheet / Shortcuts append text or links to today's note | U,X | E | M | — | M | daily |
| 31 | 'Action Zone' task dashboard | [OF 35118 (49 likes)](https://forum.obsidian.md/t/35118/1) | Tasks queries: today, overdue, this week, unscheduled; edit dates in a modal | N,T | V | L | ~ | Q | dash |
| 32 | Sales work dashboard with chart | [OF 34794 (72 likes, 62.9k views)](https://forum.obsidian.md/t/34794/1) | Must-do-today, meetings, inbox, upcoming, recent customers + line chart of pomodoros/tasks | N,T | V+W | L | Y | Q | dash |
| 33 | Recipe manager + shopping list | [OF 40799 (77 likes, 75.5k views)](https://forum.obsidian.md/t/40799/1) | Unchecked #ingredients across recipes aggregate in a sidebar; ticking there ticks the recipe | N | W | L | ~ | Q | list |
| 34 | GTD master task list | [OF 65502 (140 likes)](https://forum.obsidian.md/t/65502/1) | One dataview script: sequenced next actions, waiting-on, someday, projects with no next action | N | V | L | — | Q | dash |
| 35 | Task system: dailies query Tasks | [OF 36198 (70 likes)](https://forum.obsidian.md/t/36198/1) | Daily note shows due/scheduled/available/completed-today tasks from project notes | N,T | V | L | — | Q | daily |
| 36 | Dashboard++ navigation page | [OF 33197 (107 likes, 101k views)](https://forum.obsidian.md/t/33197/1) | Hand-curated link columns styled by CSS as the vault home | U | V | M | ~ | T | dash |
| 37 | Media review pipeline | [OF 17136 (75 likes)](https://forum.obsidian.md/t/17136/1) | Readwise feeds notes; tables by stage In Progress/Ready/Summarised | X,N | F+V | S+L | — | M+Q | list |
| 38 | Kanban boards | [OF 17082 (369 likes); obsidian-kanban 2,741,611 dl](https://forum.obsidian.md/t/17082/1) | Drag cards between lanes; file stays markdown (lanes=headings, cards=list items) | N | W | L | Y | V | dash |
| 39 | Full Calendar | [OF 32584 (99 likes); 468,744 dl](https://forum.obsidian.md/t/32584/1) | Google-Calendar-like grid; each event is a note with frontmatter | N,X | W | L | Y | V | dash |
| 40 | Excalidraw sketches | [OF 17367 (298k views); 8,457,894 dl](https://forum.obsidian.md/t/17367/1) | Drawings stored as .excalidraw.md and embedded in notes | U | F+W | M | Y | — | · |
| 41 | Auto Map of Content | [OF 25209 (69 likes)](https://forum.obsidian.md/t/25209/1) | On open, shows shortest-link tree from a chosen centre note | N | V | L | ~ | V | · |
| 42 | Workbench running list | [OF 8340 (63 likes)](https://forum.obsidian.md/t/8340/1) | Alt-click to append a link/embed of any block to a workbench note | U,N | E | M | — | M | · |
| 43 | Interactive graph (Juggl) | [OF 9625 (132 likes); 138,454 dl](https://forum.obsidian.md/t/9625/1) | Stylable, expandable graph view of links | N | W | L | Y | V | · |
| 44 | Interactive maps (Leaflet) | [OF 14752 (104 likes); 315,654 dl](https://forum.obsidian.md/t/14752/1) | Maps with markers from note locations | N | W | L | Y | Q | · |
| 45 | Spaced-repetition review | [OF 16498 (117 likes); 613,463 dl](https://forum.obsidian.md/t/16498/1) | Flashcard/note review UI; schedule written back into notes | N | W+E | M | Y | V+M | · |
| 46 | Day Planner timeline | [obsidian-day-planner 901,297 dl](https://github.com/ivan-lednev/obsidian-day-planner) | Tasks from dailies + calendars as draggable time blocks | N,X,T | W | L | Y | V | daily |
| 47 | Roll over unfinished todos | [obsidian-rollover-daily-todos 150,950 dl](https://github.com/lumoe/obsidian-rollover-daily-todos/blob/master/README.md) | On daily-note create, moves unchecked items from last daily into today | N,T | E | C | — | M | daily |
| 48 | Readwise highlight sync | [readwise-official 250,000 dl](https://github.com/readwiseio/obsidian-readwise) | Book/article highlights synced into notes | X | F+E | S | — | M | list |
| 49 | Inline inputs and buttons (Meta Bind) | [obsidian-meta-bind-plugin 570,876 dl](https://github.com/mProjectsCode/obsidian-meta-bind-plugin) | Sliders, toggles, date pickers in a note that write frontmatter | U | E | M | Y | M | habit |
| 50 | Charts of daily-note numbers (Tracker) | [obsidian-tracker 367,158 dl](https://github.com/pyrochlore/obsidian-tracker) | Line/bar/calendar charts of values tracked in dailies | N | W | L | Y | Q | habit |
| 51 | Materialise queries into markdown | [dataview-serializer 20,149 + dataview-publisher 13,726 dl](https://github.com/udus122/dataview-publisher/blob/main/README.md) | Query kept in a comment; results written below it and refreshed on save | N | E | Sv | — | M | · |
| 52 | Hours worked per project | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Calculate%20Sum%20of%20working%20hours%20for%20a%20project.md) | Sum time entries across notes per project | N | V | L | — | Q | dash |
| 53 | Last contact with every person | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/List%20the%20last%20contact%20with%20every%20person.md) | Personal CRM: latest daily mentioning each person | N | V | L | — | Q | · |
| 54 | Calendar of spending days | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Mark%20all%20days%20in%20a%20calendar%20where%20you%20spent%20a%20certain%20amount%20of%20money.md) | CALENDAR query dots days where spend > X | N | W | L | Y | Q | habit |
| 55 | Photos of the week grid | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Show%20all%20photos%20of%20the%20week%20in%20a%20grid.md) | Image grid of attachments linked from the week's dailies | N | V | L | ~ | Q | review |
| 56 | On this day (dailies of same date) | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/List%20bullet%20points%20from%20dailies%20of%20a%20specific%20date%20without%20year.md) | Bullets written on this date in earlier years | N,T | V | L | — | Q | daily |
| 57 | Chart a grouped query | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Plot%20a%20Category-Series%20DQL%20query.md) | Dataview result fed to Charts plugin line/bar chart | N | W | L | Y | Q | dash |
| 58 | Holiday planning calendar | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Make%20a%20holiday%20planning%20with%20a%20bullet%20point%20list%20and%20the%20calendar%20view.md) | Bullet list of dates rendered on a calendar | N | W | L | Y | Q | · |
| 59 | Unreferenced attachments | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/List%20all%20not%20referenced%20attachments.md) | Maintenance list of orphaned files | N | V | L | — | Q | · |
| 60 | Goals overview with progress | [DV vault](https://github.com/s-blu/obsidian_dataview_example_vault/blob/dfc8022/20%20Dataview%20Queries/Show%20a%20Goals%20Overview%20with%20progress%20bars%20for%20included%20projects%20and%20overall%20progress.md) | Per-goal progress from linked project task completion | N | V | L | ~ | Q | dash |
| 61 | Insert callout picker | [TD #922 (68 up)](https://github.com/SilentVoid13/Templater/discussions/922) | Prompt for callout type, insert at cursor | U | E | M | — | M | · |
| 62 | Table of contents from headers | [TD #888 (55 up)](https://github.com/SilentVoid13/Templater/discussions/888) | Insert TOC links for current note's headings | N | E | M | — | M | · |
| 63 | YouTube link → title/channel/date | [TD #432 (48 up)](https://github.com/SilentVoid13/Templater/discussions/432) | Fetch video metadata, insert formatted link | W | E | M | — | M | · |
| 64 | Quick capture to a log | [TD #164 (33 up)](https://github.com/SilentVoid13/Templater/discussions/164) | Hotkey prompt appends idea/time-log line to a target note | U | E | M | — | M | daily |
| 65 | Weekday-specific daily template | [TD #240 (23 up)](https://github.com/SilentVoid13/Templater/discussions/240) | Different Day Planner schedule inserted per weekday | T | F | C | — | T | daily |
| 66 | Appointments via icalBuddy | [TD #1093](https://github.com/SilentVoid13/Templater/discussions/1093) | Daily template shells out to icalBuddy to list today's events | X,T | F | C | — | M | daily |
| 67 | Weather forecast in daily | [TD #1142](https://github.com/SilentVoid13/Templater/discussions/1142) | Daily template calls a weather API | W,T | F | C | — | M | daily |
| 68 | ChatGPT prompt template | [TD #1046 (16 up)](https://github.com/SilentVoid13/Templater/discussions/1046) | Send selection/prompt to OpenAI, insert reply | U,W | E | M | — | M | · |
| 69 | CVE details into note | [TD #1031](https://github.com/SilentVoid13/Templater/discussions/1031) | Fetch vulnerability data for an id, insert | W | E | M | — | M | · |
| 70 | Index pages kept as markdown | [TD #1001](https://github.com/SilentVoid13/Templater/discussions/1001) | Generate index lists as real markdown (publishable, future-proof) instead of dataview | N | E | M | — | M | · |
| 71 | Kanban project generator | [TD #1662](https://github.com/SilentVoid13/Templater/discussions/1662) | Turn a note into a kanban-ready project file | U | F | M | Y | M | dash |
| 72 | Default NOW/NEXT on today's journal | [Logseq config.edn 0.10.9 L209](https://github.com/logseq/logseq/blob/0.10.9/src/resources/templates/config.edn#L209) | Built-in queries rendered under today's journal, not stored in it | N,T | V | L | — | V | daily |
| 73 | Task-management queries | [LS 14937 (152 likes, 43.7k views)](https://discuss.logseq.com/t/14937) | Past-scheduled, planned, waiting, etc. advanced queries | N,T | V | L | — | Q | dash |
| 74 | Journal template Agenda/Schedule/Web/Inbox | [LS 2278 (32 likes, 39.4k views)](https://discuss.logseq.com/t/2278) | Template + block refs to current tasks typed into each journal | T,U | F | C | — | T | daily |
| 75 | Eisenhower matrix | [LS 526 (25.6k views)](https://discuss.logseq.com/t/526) | Template tree + CSS renders a 2×2 priority grid | N | W | L | Y | T | dash |
| 76 | Kanban via CSS columns | [LS 228 (13.8k views)](https://discuss.logseq.com/t/228) | CSS turns child blocks into card columns (view only) | N | W | L | Y | T | dash |
| 77 | CRM: last contact / overdue contacts | [LS 14379](https://discuss.logseq.com/t/14379) | Queries over journal mentions vs per-person contact interval | N,T | V | L | — | Q | · |
| 78 | Tasks due on *that* journal's date | [LS 22441 (8.6k views)](https://discuss.logseq.com/t/22441) | Wants journal query relative to page date, not :today | N,T | V | L | — | Q | daily |
| 79 | Jira keys → status links | [LS 12414 (18 likes)](https://discuss.logseq.com/t/12414) | Rewrites issue keys into links with summary/status | X | E | M | — | M | · |
| 80 | Bucket-list tracker with chart | [LS 4488](https://discuss.logseq.com/t/4488) | Activities as blocks; chart plugin shows % complete | N | W | L | Y | Q | habit |
| 81 | Weekly page with auto overview | [LS 27656](https://discuss.logseq.com/t/27656) | Template sets week bounds; embedded queries list #diary/#podcast blocks of that week | N,T | V | C+L | — | Q | review |
| 82 | JS mini-apps in a page | [LS 6064](https://discuss.logseq.com/t/6064) | Macros render HTML forms/buttons (no persistent state) | U | W | M | Y | V | · |
| 83 | Agenda / calendar of tasks | [logseq-agenda 82,818 dl, 1,001★; journals-calendar 269,582 dl](https://github.com/logseq/marketplace) | Calendar/Gantt views of scheduled tasks | N,T | W | L | Y | V | dash |
| 84 | Daily page task list via search node | [Tana daily-notes FAQ](https://outliner.tana.inc/daily-notes) | Search (#task, NOT DONE) moved into the day node's 'Related content' | N | V | L | — | V | daily |
| 85 | Habit tracker / weekly reflections templates | [tana.inc/templates](https://tana.inc/templates) | Installable supertag+field+search bundles [details INFERENCE] | N,U | V | L | — | Q | habit |
| 86 | Voice → memo / meeting → comms commands | [tana.inc/templates](https://tana.inc/templates) | AI commands turn a captured node into a new structured node [INFERENCE from titles] | U | F | M | — | M | · |
| 87 | Append to daily note from launcher | [Raycast Obsidian ext, 176,352 installs](https://www.raycast.com/marcjulian/obsidian) | Global command appends text/quick capture to today's note | U | E | M | — | M | daily |
| 88 | Search / random / bookmarked note, menu bar | [Raycast Obsidian ext](https://www.raycast.com/marcjulian/obsidian) | Launcher list of notes; menu-bar item | N | W | M | Y | V | · |
| 89 | Agent authors view definitions (.base) | [kepano/obsidian-skills 49,415★](https://github.com/kepano/obsidian-skills/blob/3ccff53/skills/obsidian-bases/SKILL.md) | Skill teaches agent to write .base YAML (filters, formulas, table/cards/map views) | U,N | F | M | Y | Q | dash |
| 90 | Morning brief into the daily note | [obsidian-daily-ops /morning-brief](https://github.com/jpwinans/obsidian-daily-ops/blob/54180ce/.claude/skills/morning-brief/SKILL.md) | Reads Slack + vault; fills 'Morning Briefing' section next to live dataview blocks | N,X,T | E | M | — | M+Q | daily |
| 91 | End-of-day rollup in place | [obsidian-daily-ops /rollup-daily](https://github.com/jpwinans/obsidian-daily-ops/blob/54180ce/.claude/skills/rollup-daily/SKILL.md) | Reconciles every section of the daily note with what happened | N,X | E | M | — | M | daily |
| 92 | Weekly rollup / meeting prep | [obsidian-daily-ops rollup-weekly, prep-meeting](https://github.com/jpwinans/obsidian-daily-ops/blob/54180ce/.claude/skills) | Weekly note from dailies; prep notes for meetings from Slack/Gmail/Calendar | N,X,T | F | M | — | M | review |
| 93 | /daily and /weekly review skills | [ballred/obsidian-claude-pkm 1,876★](https://github.com/ballred/obsidian-claude-pkm/blob/ef1e4da/vault-template/.claude/skills/weekly/SKILL.md) | Create daily from template; weekly review note, archive dailies, update project status | N,T,U | F+E | M | — | M | review |
| 94 | Inbox processing / weekly synthesis | [heyitsnoah/claudesidian 2,598★](https://github.com/heyitsnoah/claudesidian/blob/6c56f35/README.md) | Skills auto-load on 'wrap up my day'; file captures, find weekly patterns | N | E+F | M | — | M | review |
| 95 | LLM wiki: ingest / query / lint | [AgriciDaniel/claude-obsidian 15,468★; Karpathy llm-wiki gist](https://github.com/AgriciDaniel/claude-obsidian/blob/32ac5a0/README.md) | Sources → linked wiki pages with provenance; lint dead links/orphans/stale index | W,X,N | F+E | M | — | M | · |
| 96 | Always-on voice second brain | [smixs/agent-second-brain 398★](https://github.com/smixs/agent-second-brain/blob/7828ed6/README.md) | Telegram voice → vault cards; 21:00 nightly classify + daily report; agent sets own cron | U,T | F+E+Nt | S+M | — | M | daily |
| 97 | Agent chat inside the vault | [copilot 2,504,172 dl; realclaudian 2,383,085; agent-client 296,647](https://github.com/logancyang/obsidian-copilot) | Claude Code/Codex in a side panel reading and editing notes | N,U | C+E | M | Y | M | · |
| 98 | Related-notes sidebar | [smart-connections 1,234,871 dl](https://github.com/brianpetro/obsidian-smart-connections) | Embeddings list notes related to the current one | N | W | L | ~ | V | · |
| 99 | Social-encounter tracker in dailies | [r/ObsidianMD 10q5dwf (snippet)](https://www.reddit.com/r/ObsidianMD/comments/10q5dwf/uses_of_the_daily_note) | Bullet-journal dailies + dataview roll-up of people met | N | V | L | — | Q | daily |
| 100 | Dashboard of line graphs & heatmaps | [r/ObsidianMD 1p15k4n (snippet)](https://www.reddit.com/r/ObsidianMD/comments/1p15k4n/my_obsidian_dashboard) | Icon dashboard linking to graph/heatmap pages | N | W | L | Y | Q | dash |

Notes on specific rows: #10 shows distances in a table, a map would be nicer (~). #33 is a live checklist whose ticks write
back into the recipe files; I count it as "~" because a list of checkboxes is markdown, but the write-back is the point.
#36 is CSS-styled link columns. #88 is Raycast's launcher list, custom UI only because it lives outside the editor.
#89: the agent writes a `.base` YAML file; Obsidian renders it as table/cards/list/map, so the *view* needs UI but the
agent's output is a text file. #90 is the clearest mixed case (agent-written section + live dataview blocks in one note,
template at `_Meta/Templates/Daily Note.md` in the same repo). #94: Tana/Template internals beyond titles are [INFERENCE].

## 3. Aggregates (Q3)

### 3.1 Counts over the 100 use cases (multi-label: a row with `V+F` counts in both)

| Inputs | n | | Output | n | | Trigger | n | | Assembly | n |
|---|---|---|---|---|---|---|---|---|---|---|
| N own notes | **76** | | V computed view | **41** | | L live / at render | **59** | | Q stored query, computed at render | **49** |
| T time/date | 30 | | W UI widget | 25 | | M manual command | **35** | | M materialised into a file | 34 |
| U user input | 20 | | E edit existing note | 25 | | C on file create | 11 | | V virtual (app-only) | 13 |
| X external service | 12 | | F new file | 20 | | S schedule | 3 | | T static template | 8 |
| W public web | 7 | | Nt notification | 1 | | Sv on save | 1 | | | |
| | | | C chat answer | 1 | | | | | | |

Needs custom UI: **— 61 · ~ 13 · Y 26.**

By source (assembly / trigger / UI):

| Source group | n | Assembly | Trigger | UI (— / ~ / Y) |
|---|---|---|---|---|
| Obsidian forum, Dataview showcases | 21 | Q 19, M 2 | L 19, C 2, M 2 | 16 / 4 / 1 |
| Obsidian forum, workflows & plugin threads | 24 | Q 10, M 7, V 6, T 4 | L 15, M 10, C 3, S 1 | 9 / 6 / 9 |
| Obsidian plugin catalogue | 6 | M 4, Q 1, V 1 | mixed | 3 / 0 / 3 |
| Dataview example vault | 9 | Q 9 | L 9 | 4 / 2 / 3 |
| Templater showcase | 11 | M 10, T 1 | M 8, C 3 | 10 / 0 / 1 |
| Logseq | 12 | Q 5, V 3, T 3, M 1 | L 9, C 2, M 2 | 7 / 0 / 5 |
| Tana / Raycast / Reddit | 7 | mixed | mostly L | 5 / 0 / 2 |
| **Agent / Claude Code vaults** | 10 | **M 8**, Q 2, V 1 | **M 9**, S 1, L 1 | 7 / 1 / 2 |

Three things stand out:

1. **The dominant extension is a deterministic query over your own notes, rendered live.** 49/100 rows are stored
   queries (Dataview/DataviewJS, Tasks, Logseq advanced queries, Tana search nodes, `.base` files); 59 are re-evaluated
   at render. Inputs are overwhelmingly the user's own notes (76) plus today's date (30); only 19 touch an external
   service or the web. Dataview's own pitch is exactly this: "Track your sleep by recording it in daily notes, and
   automatically create weekly tables… Automatically collect pages associated with today's date and show them in your
   daily note… Create dynamic views which show upcoming birthdays"
   (https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994/docs/docs/index.md, lines 5–11).
2. **Materialisation is the second pattern, and it is the agent pattern.** 34 rows write results into files. Templater
   (10/11) and the agent rows (8/10) materialise, and they are manual (slash command, hotkey) rather than live.
   Classic Obsidian users who materialise query output give three reasons: publishing, graph links, and future-proofing.
   Dataview Serializer: "the output of your queries is saved in the notes, and the links actually appear on the Graph… the
   generated content appears on Obsidian Publish websites" (https://github.com/dsebastien/obsidian-dataview-serializer,
   README L3–4, MIT). Templater #1001: "I prefer having my Index pages in markdown rather than dataview so that I can
   publish them but also to future proof my md files" (https://github.com/SilentVoid13/Templater/discussions/1001).
   The demand is small compared with live queries: Dataview Serializer 20,149 + Dataview Publisher 13,726 downloads vs
   Dataview 5,123,115 + Tasks 4,391,967 + Datacore 346,449.
3. **Explicit triggers other than "live" and "manual" are rare in classic tools.** On-create (templates) 11; schedule 3,
   and all 3 are external syncs or agents (Readwise sync, `agent-second-brain` nightly run "At 21:00 your time it classifies
   the day's entries… and sends you a daily report", https://github.com/smixs/agent-second-brain/blob/7828ed6/README.md
   L95); on-save 1 (Dataview Publisher "Update on save"). Notifications: 1 row in the census, though Obsidian Reminder has
   342,727 downloads.

### 3.2 What markdown-only output (L4) cannot serve well

26/100 rows need UI beyond markdown; 13 more are degradable. By kind:

| Kind of UI | Rows | n | Representative evidence |
|---|---|---|---|
| Calendar grid / timeline | 25, 39, 46, 54, 58, 83 | 6 | Calendar 3,181,707 dl; Day Planner 901,297; Full Calendar 468,744; Logseq journals-calendar 269,582; Dataview has a built-in `CALENDAR` query type (DV vault: 7/75 examples use it) |
| Charts, heatmaps, graphics | 15, 26, 32, 50, 57, 80, 100 | 7 | Tracker 367,158; Charts 330,003; heatmap-calendar 178,551; Logseq heatmap 80,406; sales dashboard line chart (https://forum.obsidian.md/t/34794) |
| Boards / matrices (drag or 2-D layout) | 38, 71, 75, 76 | 4 | Kanban 2,741,611; Logseq kanban 59,129; Eisenhower CSS (https://discuss.logseq.com/t/526) |
| Graph, map, drawing | 40, 43, 44 | 3 | Excalidraw 8,457,894 (#1 overall); Leaflet 315,654; Juggl 138,454; ExcaliBrain 351,552; Mind Map 895,913 |
| Form inputs / mini-apps | 49, 82 | 2 | Meta Bind 570,876; Buttons 478,953 |
| Session UIs (review, chat panel, launcher) | 45, 88, 97 | 3 | Spaced Repetition 613,463; Copilot 2,504,172; Claudian 2,383,085 |
| Rendered view-definition file | 89 | 1 | `.base` table/cards/list/map |

How common, weighted by installs: I categorised the **top 100 Obsidian plugins** (105.7M of 158.2M total downloads):

| Category | Plugins | Downloads | Share |
|---|---|---|---|
| Custom interactive/visual UI (Excalidraw, Calendar, Kanban, TaskNotes, Canvas, Day Planner, mind maps, slides, PDF, charts, maps, spaced repetition, Meta Bind…) | 28 | 29.3M | 27.7% |
| Editor ergonomics (tables, outliner, toolbar, LaTeX, linter…) | 19 | 15.8M | 15.0% |
| Navigation / chrome / theming | 17 | 15.7M | 14.8% |
| Generate/insert text, import, capture (Templater, QuickAdd, Importer, Zotero, Readwise, Periodic Notes…) | 12 | 14.1M | 13.3% |
| Query views rendered as lists/tables (Dataview, Tasks, Datacore, Checklist, Breadcrumbs, Recent Files…) | 8 | 12.5M | 11.8% |
| Sync, export, infra, inbound API (Git, Remotely Save, LiveSync, Local REST API, Advanced URI, Pandoc…) | 10 | 11.0M | 10.4% |
| AI / agents (Copilot, Claudian, Smart Connections, Text Generator, Agent Client) | 5 | 7.0M | 6.6% |
| Notifications (Reminder) | 1 | 0.3M | 0.3% |

So by use case about a quarter need custom UI, and by installs it is also about a quarter of the top 100. The single
most-installed plugin is a drawing canvas. Most of the rest are *views over markdown the user still owns*: Kanban
boards are markdown files (lanes = headings, cards = list items, a `%% kanban:settings` comment;
`~/ref/obsidian-kanban@5134c05 src/parsers/common.ts:9,33`, GPL-3.0). Full Calendar stores "each event… as a separate
note with special frontmatter" (https://forum.obsidian.md/t/32584). Day Planner reads time blocks out of daily notes.
The custom UI is an **alternative editor or renderer over plain markdown**, not a new storage format.
Excalidraw (`.excalidraw.md`, JSON inside markdown) and PDF annotation are the exceptions.

The dataview example vault shows the same at small scale: of 75 query recipes, 12–15 (16–20%) need a non-table
renderer (calendar 7 files mention `CALENDAR`, charts 2–3, year heatmap, tag cloud, tab buttons, progress bars), and
the rest are LIST/TABLE/TASK (https://github.com/s-blu/obsidian_dataview_example_vault/tree/dfc8022/20%20Dataview%20Queries;
no licence file, so treat it as all rights reserved).

## 4. Daily notes, reviews, trackers, lists, dashboards (Q4)

70 of the 100 rows are in this family: daily 26, dashboard 19, review 10, list 8, habit 7.

| Kind | n | Assembly | Needs UI (— / ~ / Y) |
|---|---|---|---|
| Daily note contents | 26 | Q 9, M 8 (+1 M+Q), T 4, V 4 | 23 / 0 / 3 |
| Dashboards / home | 19 | Q 12, T 3, V 3, M 1 | 6 / 3 / **10** |
| Weekly / periodic review | 10 | Q 5, M 4, T+Q 1 | 7 / 3 / 0 |
| Reading / media lists | 8 | Q 3, M 3, M+Q 2 | 5 / 3 / 0 |
| Habit / metric trackers | 7 | Q 6, M 1 | 1 / 1 / **5** |

**Daily notes are text-shaped (23/26 need no custom UI). Dashboards and habit trackers are where custom UI comes in
(15/26).**

### 4.1 How a daily note gets assembled: six mechanisms seen

1. **Template at creation**: static scaffolding plus values computed once. Examples: section headings and a breadcrumb
   (https://forum.obsidian.md/t/3057), weekday-specific schedule (Templater #240), Logseq `:default-templates
   {:journals ""}` (https://github.com/logseq/logseq/blob/0.10.9/src/resources/templates/config.edn#L22), and
   creation-time fetches of weather (#1142), moon phase (#1144) or the calendar via `icalBuddy` (#1093). Trigger C,
   output M/T.
2. **Live query blocks stored in the note**: the query text is saved in the daily file and the results are computed at
   render. Examples: tasks due/scheduled/done today (https://forum.obsidian.md/t/36198), notes modified that day
   (13673#139), birthdays (17847#158), "on this day" (DV vault), habit roll-ups from inline fields (17021). The
   template usually *instantiates* the query with the page's date. Logseq users run into this when the query uses
   `:today` instead: "when I navigate to tomorrow's journal, I still only ever see tasks due today… Is it possible to
   query tasks due on the date of the journal page the query is on?" (https://discuss.logseq.com/t/22441).
3. **Virtual sections the app adds, not stored in the file**: Logseq's default config: ";; Queries will be displayed at
   the bottom of today's journal page" (`deps/common/resources/templates/config.edn` L142 at `9181593`), shipping 🔨 NOW
   / 📅 NEXT queries in 0.10.9 (config.edn L209–229). Tana: build a search (#task, NOT DONE) and "Move to Related
   content" of the day node (https://outliner.tana.inc/daily-notes). Obsidian's Calendar and Day Planner are side views
   of the same idea. Linked references/backlinks also belong here (3057's "Communication Log" relies on them).
4. **Carry-over of unfinished tasks**, done three ways:
   - by hand: "Any task that I don't complete this day, gets manually copied to the next day… Every time I carry a task
     forward, I add an !" (https://forum.obsidian.md/t/3057);
   - materialised on create: Rollover Daily Todos, 150,950 dl: "triggered automatically when a new daily note is created";
     "Automatic rollover can cause conflicts with other plugins, particularly the Templater plugin"; "Both commands are
     potentially destructive, and the default text element undo command (CMD+Z on macOS) didn't work. Currently only 1
     undo is available" (https://github.com/lumoe/obsidian-rollover-daily-todos, README, MIT);
   - virtual: Logseq NOW (above) and Tasks/Dataview "overdue" queries (https://forum.obsidian.md/t/35118).
5. **Capture appended from outside**: iOS Shortcuts "Append to daily" (https://forum.obsidian.md/t/15149, 430 likes),
   Raycast "Append to Daily Note / Quick Capture" (176,352 installs), QuickAdd 2.2M, Templater quick capture (#164),
   Telegram voice (agent-second-brain). Trigger M, output E on the daily file.
6. **Agent-written sections**: `/morning-brief` "Scans vault state and overnight Slack… Check the daily note… If missing,
   create from template. If present, preserve content" and fills a `## Morning Briefing` callout. The same template then
   holds live `dataview` blocks for Overdue / Due Today / Stale Relationships
   (https://github.com/jpwinans/obsidian-daily-ops/blob/54180ce/_Meta/Templates/Daily%20Note.md). `/rollup-daily`
   "reconciles the daily note in place — every section reflects end-of-day reality"
   (`.claude/skills/rollup-daily/SKILL.md` L4–6). Here materialised agent text and live queries sit in one file.

### 4.2 Weekly reviews, habit trackers, reading lists, project dashboards

- **Weekly review** = a roll-up of the dailies. Either a query (weekly note pulls lists or metrics from the week's
  dailies: 17847#15, #93; Logseq weekly page with embedded queries, https://discuss.logseq.com/t/27656) or a materialised
  synthesis (monthly concat script, https://forum.obsidian.md/t/15619; `/weekly` in obsidian-claude-pkm; claudesidian
  `weekly-synthesis`; daily-ops `rollup-weekly`). The agent repos all chose materialisation. The query route has a reuse
  problem: "Currently there is no way in Logseq to avoid copying of query body"
  (https://discuss.logseq.com/t/27656).
- **Habit trackers**: data is typed as inline fields or frontmatter in each daily (`Meditation::`, `habits:` map;
  https://forum.obsidian.md/t/17021, 17847#110). The *view* is a chart, heatmap or calendar (Tracker, heatmap-calendar,
  Dataview `CALENDAR`), or an emoji table as the markdown fallback (DV vault "Display metadata of a week as emojis").
  5/7 need custom UI. Input is sometimes a form (Meta Bind).
- **Reading/media lists**: one note per item with frontmatter, a table query on top, filled by importers (Readwise
  250,000 dl; Zotero Integration 580,626; Book Search 234,974; Goodreads/Hypothes.is scripts). The pipeline is
  import (materialise) and then query (live).
- **Project/task dashboards**: queries over tasks/frontmatter (GTD, Action Zone, sales). Half need a calendar, board or
  chart. A dashboard is usually a *page opened at startup* (Homepage 1,379,240 dl; "Dashboard++",
  https://forum.obsidian.md/t/33197).

## 5. Narrative

People extend notes tools mostly to *see their own notes differently*, not to fetch new data. The typical extension
is a few lines of query text kept in a note: a filter over notes by tag/folder/frontmatter/date, shown as a list, table
or task list, re-run whenever the note is opened. The extension surface is data conventions (inline fields,
frontmatter, tags, dates in filenames) plus a small query language, and the "plugin" is often a pasted snippet. The
same vocabulary of views keeps coming back: Dataview has LIST/TABLE/TASK/CALENDAR; Bases has table/cards/list/map
(`obsidian-skills/skills/obsidian-bases/SKILL.md` L13); Logseq queries have table/list plus a `:view` function; Tana
search nodes have display options.

The second big group generates text: templates at note creation, commands that insert or append (callouts, TOCs,
links with fetched titles, captures), and importers. These materialise and are triggered by a person. Agent workflows
in 2025–26 belong to this group: 8 of 10 are slash commands that reads notes and external services and writes
markdown (new files or edits in place). Scheduling appears only with agents. The agent repos also lean on the query
layer: the daily-ops template keeps Dataview blocks next to agent output, and kepano's skills teach the agent to write
`.base` view files.

The third group is custom UI. It is about a quarter of use cases and of installs, and it covers the most-installed
plugin. Most of it is a different *editor or renderer over markdown*: boards, calendars, timelines, charts of numbers
kept in dailies. A small set of renderers (calendar, chart/heatmap, board) would cover most of it. Drawing, maps, PDF
annotation and flashcard review are separate apps living inside the notes tool.

Daily notes themselves are mostly text plus queries. Carry-over, "due today", birthdays and "on this day" are queries
over other notes, and tools disagree on whether to show them inside the file (Dataview blocks), copy them in
(Rollover, agents) or show them beside it (Logseq NOW, Tana Related content).

## 6. Licences relevant to borrowing formats or designs

| Thing | Licence | Note |
|---|---|---|
| Dataview (DQL syntax, inline `key::` fields) | MIT (blacksmithgu/obsidian-dataview, 9,389★) | the most-pasted query syntax: 735-post showcase |
| Tasks plugin (query blocks, emoji dates) | MIT (obsidian-tasks-group/obsidian-tasks, 4,049★) | |
| Kanban markdown board format | GPL-3.0 (4,526★) | reading/writing the *format* is fine; don't copy code |
| Templater | AGPL-3.0 (5,336★) | |
| Logseq (config, query engine) | AGPL-3.0 (45,213★) | |
| Meta Bind | GPL-3.0 | |
| Tracker, Day Planner, Full Calendar, Rollover, Dataview Serializer/Publisher | MIT | |
| kepano/obsidian-skills, claude-obsidian, claudesidian, obsidian-claude-pkm, obsidian-daily-ops, agent-second-brain | MIT | SKILL.md bundles readable by pile's skills loader as-is [INFERENCE: they follow agentskills layout; obsidian-specific tools like `obsidian-cli` would not work] |
| s-blu dataview example vault | no licence file | cite, don't copy |
| `.base` file format | Obsidian app is proprietary; format documented in Obsidian Help and in the MIT skill above | [INFERENCE] safe to read; check before adopting as pile's own format |

## 7. Implications for pile

Overall: **L0, L1 and L3 have strong support. L2 is the right idea, but its common events are different from the ones
listed. L4 as written ("a fenced block filled by a skill with markdown") does not match the dominant use case and
should be split. L5's deferral leaves out a real quarter of demand, most of which a few built-in renderers could
cover.** Details:

**L0: files + frontmatter conventions. Supported, and it is the base everything else stands on.** 76/100 use cases take
the user's own notes as input, and nearly every query row reads frontmatter, inline `key::` fields, tags, task
checkboxes with dates, or a date in the filename. The trackers (habits, symptoms, sleep, spending) are *conventions in
daily notes* plus a view. Missing piece: pile has to decide which field conventions it reads. Dataview inline fields
and Tasks emoji dates are what pasted snippets assume. [INFERENCE] Reading DQL/Tasks syntax (both MIT) would let the
thousands of posted snippets work in pile unchanged.

**L1: agent with skills/MCP/ACP. Supported, fastest-growing.** In-vault agents are top-15 Obsidian plugins (Copilot
2.50M, Claudian 2.38M) and ACP already ships there (Agent Client 296,647). The skill repos have large audiences
(obsidian-skills 49,415★, claude-obsidian 15,468★). What agents are used for in the census: briefings, end-of-day
rollups, weekly synthesis, inbox filing, ingest + lint of a wiki. All produce markdown, and all but one are manually
triggered. Two things the model does not yet cover:
- **Agents write into the daily note.** `/morning-brief` and `/rollup-daily` edit the day file in place. That conflicts
  with roadmap step 2 ("Its output lives on its own surface, never in your pages"). Pile has to give agent output a
  stored home that the day view can show (see the day-view section below).
- **Inbound access.** People want *other* agents and tools to read and write the vault: Local REST API *with MCP* 783,674
  dl, Advanced URI 671,568, Raycast Obsidian 176,352 installs, iOS Shortcuts thread 430 likes, kepano's `obsidian-cli`
  skill. Pile's MCP is client-side only. Files are the API, but external writes go around the rule that "extensions only
  produce text through the editor, undoable, logged" [INFERENCE: pile needs a CLI/MCP-server/URL entry point that routes
  writes through the editor/log, or it has to accept unlogged external edits].

**L2: triggers. Partly supported; the important events are different from the list.**
- *On create* is the real automation trigger (11 rows: templates, rollover, creation-time fetches), and the day page
  being created is the dominant case.
- *Schedule* appears **only** with agents (nightly processing, morning brief), but there it is central.
- *On save* is almost unused (1 row).
- The biggest "trigger" in the census, *live / at render* (59 rows), is not an L2 event at all. It is L4's job.
- Evidence that automatic edits need guardrails: Rollover "can cause conflicts with… Templater" and "the default…
  undo… didn't work". This directly supports pile's rule that extension output goes through the editor and is undoable
  and logged.

**L3: user commands. Supported.** 35 rows are manual. Templater's showcase is almost all insert-at-cursor or
append-to-target (callout picker 68 upvotes, TOC 55, YouTube title 48, quick capture 33). The most common command
destination is *today's page*: append/capture from the app, the launcher, or the phone. Pile cut quick capture from v0,
yet this is one of the most-evidenced uses (QuickAdd 2.2M, Raycast, Shortcuts). [INFERENCE] When commands come back,
"append to today" should be the first target.

**L4: custom fenced blocks filled by a skill. Contradicted as stated; supported once split in two.**
- The dominant extension (49/100 rows; Dataview 5.1M + Tasks 4.4M installs) is a **fenced block holding a
  deterministic query**, re-evaluated whenever it is shown. It is cheap and instant, with no LLM and no trigger.
  Filling these blocks with a skill would be slow, cost money, be non-deterministic and need a refresh trigger. The
  census shows that agent-filled content is always manual and materialised.
- Proposed **L4a, query blocks**: the file stores only the query text, and pile renders the results without writing
  them. This is the Dataview model, and it fits "bytes never change unless edited" exactly. It needs a small engine
  over frontmatter, tasks, dates, links and tags, and a short list of renderers: list, table, task list, calendar,
  chart/heatmap. The same five keep appearing (Dataview LIST/TABLE/TASK/CALENDAR, Bases table/cards/list/map, Tracker
  charts). Calendar plus chart/heatmap account for 13 of the 26 custom-UI rows, so built-in renderers would take most
  "custom UI" out of L5. Inline checkbox write-back from a rendered task list (Tasks, Checklist, recipe row #33) is
  expected, and it is a real edit, so it must go through the editor and log.
- Proposed **L4b, agent blocks**: an instruction in a fence (or a view file) whose output is materialised by an
  explicit trigger (command, schedule, day-created) into a *separate file*, which the page renders beside or under the
  block. Demand for materialising even plain queries is small but real (Serializer + Publisher ~34k dl; Templater #1001;
  17847#225). The reasons are publishing, graph links, and being readable by other tools. [INFERENCE] For agent-first
  pile, "readable by the agent and by `cat`" matters more than publishing. So pile needs (a) an agent tool that
  evaluates query blocks and (b) an explicit "freeze to markdown" command that writes through the editor.
- **Reuse**: queries should be defined once as files and referenced. The Logseq complaint "no way… to avoid copying of
  query body" (https://discuss.logseq.com/t/27656) and Bases' `.base` files point the same way. This fits the rule that
  "extension declarations are files in formats other tools use".

**L5: code plugins (WASM), deferred. The gap is real and measurable.** What L0–L4a cannot cover even with built-in
renderers: drawing (Excalidraw 8.46M, the #1 plugin), mind maps (896k + 615k), PDF annotation (PDF++ 834k, Annotator
602k), slides (840k), spaced-repetition sessions (613k), maps (316k), drag boards (Kanban 2.74M, unless built in), and
form inputs (Meta Bind 571k). In the top 100 these are roughly 20–25M downloads, about 20% [INFERENCE: estimated from
the 29.3M custom-UI bucket minus calendar/chart plugins]. Most are full apps rather than "extensions to notes".
Deferring them is consistent with pile's core-first plan. Boards are the exception: Kanban (2.74M) is a markdown file
with a different editor, so it is a candidate for a built-in L4a renderer with write-back rather than L5.

### The day note as a view: what this slice says

- **It is already a hybrid everywhere.** Across 26 daily rows the content comes from a template at creation (T/M),
  live queries stored in the file (Q 9), virtual sections the app adds (V 4: Logseq NOW/NEXT "displayed at the bottom
  of today's journal page", Tana "Related content", Calendar, Day Planner), carried-over tasks (copied by hand, by
  Rollover, or shown by a query), appended captures, and agent-written sections. Only 3/26 need custom UI.
- **Prior art for pile's invariant exists.** Logseq and Tana keep assembled content out of the stored day page and
  render it alongside. Obsidian users put the *query text* in the day file and leave results unwritten. Both keep "the
  bytes are what I typed (or what my template typed)". The tools that *write* into the day file (Rollover, agent
  morning-brief/rollup) are where the problems show up: template conflicts, broken undo, an agent "preserving" content
  it then edits in place.
- **The day view must be parameterised by the page's date, not "today".** Logseq users hit this (t/22441). Dataview and
  Templater solve it with `this.file` / `{{date}}` baked in at creation. In pile, "due on this day", "on this day in
  past years", "notes touched this day" and "birthdays" should all bind to the day page's date.
- **A reading board, a weekly review and a habit tracker are the same machinery.** Query definitions (L4a) and agent
  outputs (L4b) are rendered around or instead of an editable file. A day page is the case with a date parameter and
  one editable file. A board has no date and maybe no editable file. A weekly review is a date range. [INFERENCE]
  Concretely for pile: `days/YYYY-MM-DD.md` stays pure typed text. A day-view definition (a file under `agent/` or
  `.pile/`, in a query syntax others use) lists sections such as open tasks from earlier days, due today and on this
  day. Agent output goes to its own dated file, for example `agent/days/YYYY-MM-DD.md`, written by an L2 trigger
  (day created / morning / evening) and shown beside the page. "Move this task to today" is an explicit command that
  edits through the editor and log, instead of Rollover-style copying.
- **Open questions this slice cannot settle:** (1) whether users want assembled sections *above* their typing (morning
  brief) or *below* (Logseq), since both occur; (2) whether agents and other tools reading `days/*.md` must see the
  assembled view, which would argue for a materialised companion file per day; (3) how much of the 3/26 custom UI on
  daily pages (calendar navigation, timeline) pile wants. Calendar navigation is the #7 Obsidian plugin (3.18M), which
  suggests a built-in day grid is cheap and well-evidenced.
