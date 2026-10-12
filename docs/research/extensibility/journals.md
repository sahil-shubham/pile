# Journals, views and queries: how note tools assemble the daily page

Slice: **JournalsAndQueries**. Researched 2026-10-12 for pile's extension model (L0–L5) and the question "is the daily
note a view?". Every claim has a source; `[INFERENCE]` marks my reading where no source says it outright.

**Citations.** `repo@sha path:lines` = a local clone under `~/ref/`: `logseq-0.10.9` (tag 0.10.9 @c67b8b5, 2024-04-23,
last file-graph line), `logseq` (master @114f641, DB version), `logseq-docs` @27ccef5, `org-mode` (savannah) @c3cc4fc,
`org-roam` @903bd4e, `roamjs-smartblocks` @96a70a2, plus the existing `obsidian-rollover-daily-todos` @df2d2ed. Stars:
GitHub API, 2026-10-12. Roam, Tana, Capacities, Reflect, Heptabase, Mem, Amplenote were gathered by two read-only
scouts (`agent://JournalsAndQueries.RoamSmartBlocks`, `agent://JournalsAndQueries.TanaAndOthers`); their URLs are
reproduced here and their SmartBlocks file:line claims re-checked in the clone.

**Classes** (question 6): **T** typed by the user · **M** materialised by template/command at creation (copied once) ·
**C** computed at render (never stored) · **A** appended over the day by automation or capture.

---

## 0. Findings in one screen

1. **No mainstream tool makes the day page fully virtual** except **org-agenda** (Amplenote placeholder jots are a weak
   second). What they all add is **computed sections around a stored page**: Logseq (today-queries, scheduled/deadline,
   linked refs), Roam (linked refs), Tana (Related content, Agenda), Capacities (Today tasks), Heptabase (due tasks),
   Reflect (calendar beside).
2. **Those sections are defined once per day type**, not written into each page: Logseq `:default-queries {:journals …}`
   in config, Tana search nodes on the `#day` supertag, org `org-agenda-custom-commands` in init.el.
3. **Four ways to store a view:** (a) query text in the page, results at render (Logseq/Roam `{{query}}`, `:q`);
   (b) the query is its own object (Tana search node, Capacities Query, Logseq DB `#Query`); (c) view in config, page
   virtual (org-agenda, Logseq default-queries); (d) results materialised between markers (org dynamic blocks, org-ql
   dblock, SmartBlocks `<%TODOTODAY%>` refs, Amplequery).
4. **Carry-over is solved two opposite ways:** query, don't copy (Roam Daily Log, Logseq NOW/NEXT), or copy and maybe
   delete the source (org-journal, which deletes by default; Obsidian rollover; Logseq daily-todo plugins). Copying has
   documented data-loss races with other creation-time automations.
5. **Logseq's file graph is the cautionary tale for I1:** it re-serialises the whole page; folding writes
   `collapsed:: true`, referencing writes `id::` into the *target* file, sorting a query table writes `query-sort-by::`
   ("Sort state is saved to the file."). Logseq split Markdown off into maintenance mode (`logseq/og`, 2026-04-24).
6. **"Append to today's page" is the integration primitive of 2025–26:** Roam MCP `append_to_daily_note`, Heptabase,
   Reflect, Tana `get_or_create_calendar_node`, Capacities WhatsApp/email inputs, Logseq capture.
7. **Creation-time triggers need guards found the hard way:** "page must be empty" (SmartBlocks, Logseq), `last-run` +
   one device (SmartBlocks), 60 s loop breaker (Tana), "disable automatic rollover if you use Templater" (Obsidian).
   Mem 2.0 **removed** scheduled recurring notes.
8. **Code in templates/plugins keeps getting pulled back:** SmartBlocks dropped JS (2022-07-04); Roam extensions are
   unsandboxed; Logseq has a 2026 sandbox-escape CVE and 257/486 plugins request same-origin `effect`; Reflect Open
   (MIT, `daily/YYYY-MM-DD.md`) chose "open files, CLI discovery, and `~/.agents` … rather than a broad plugin API".

---

## 1. Logseq

### 1.1 What the daily page is (file graph, 0.10.x / "Logseq OG")

- **A real Markdown file per day**: `journals/<file-name-format>.md`, default `"yyyy_MM_dd"`, title `"MMM do, yyyy"`;
  changing the format "is not retroactive and affects only new journals" (`logseq-0.10.9@c67b8b5
  src/resources/templates/config.edn:25-37`; `:journals-directory "journals"` :143).
- **The Journals view is an infinite list of journal components, newest first**; reaching the top calls
  `create-today-journal!` (`src/main/frontend/components/journal.cljs:75-87`), which creates today's page only if the DB
  page is empty and the file missing or blank, passes `:create-first-block? (not template)`, publishes
  `:journal/insert-template` and fires the plugin hook `:today-journal-created` (`handler/page.cljs:823-852`).
- **Anatomy of one journal on screen** (`journal.cljs:26-73`): title → `blocks-cp`, the file's blocks (**T/M**) →
  `page/today-queries` (**C**, today only) → `scheduled/scheduled-and-deadlines` (**C**, today only) →
  `reference/references`, linked refs (**C**). Only the blocks are in the file; the rest are UI sections below the page
  body. This is the clearest "file + computed sections" shape in the survey.

### 1.2 Default queries on today's journal (`:default-queries`)

- **Shipped config** (`config.edn:206-241`): "The following queries will be displayed at the bottom of today's journal
  page." Two Datalog queries: "🔨 NOW" (NOW/DOING on journals in `:inputs [:14d :today]`) and "📅 NEXT"
  (NOW/LATER/TODO in `[:today :7d-after]`), with `:result-transform`, `:group-by-page?`, `:collapsed?`.
- **Rendering.** `today-queries` runs each through `query/custom-query` inside `ui/catch-error "Failed default
  query:"`, skipped in the sidebar (`components/page.cljs:211-226`). NOW/NEXT "carry-over" is **C**: a query over all
  journals, shown on today only.
- **Relative inputs resolve against *now*, not the page date.** Keywords `:today :yesterday :tomorrow :current-page
  :query-page :right-now-ms` plus `±Nd/w/m/y` forms; `:today` → `(date->int (t/today))`
  (`deps/graph-parser/src/logseq/graph_parser/util/db.cljs:77-116`).
- **Code in config.** `:result-transform` and `:view` are Clojure forms evaluated by SCI (Small Clojure Interpreter)
  (`src/main/frontend/db/query_react.cljs:32-57`); shipped examples `:query/views {:pprint …}` and
  `:query/result-transforms {:sort-by-priority …}` (`config.edn:195-204`). config.edn is already a small
  sandboxed-code extension point.
- **Scheduled/deadline section**: built in, today only (`scheduled_deadlines.cljs:13-41`), horizon
  `:scheduled/future-days` (default 7, `config.edn:83-86`). **C**.
- **The DB version keeps the idea.** Defaults are now DOING (14 days back) and TODO (7 days ahead) via a
  `(task ?b #{"Doing"})` rule (`logseq@114f641 src/main/frontend/state.cljs:434-467`). `:title`, `:group-by-page?`,
  `:collapsed?` are deprecated for advanced queries ([db-version-changes.md](https://github.com/logseq/docs/blob/master/db-version-changes.md)).

### 1.3 Simple and advanced queries: stored as text, results at render, view state in the file

- **Syntax.** Simple: `{{query (and (task now later) (between -7d today))}}`; `between` "will only support blocks on
  the journal pages"; `sort-by` is a filter (`~/ref/logseq-docs/pages/Queries.md:60-136`). Advanced: an EDN map in
  the block with `:query`, `:inputs`, `:result-transform`, `:view`.
- **Results are never written; they are reactive.** `react-query` keys the query by `[:custom query-string inputs]`
  and runs `react/q`, re-running on DB transactions (`query_react.cljs:92-111`). Only the query text is in the file. **(a)**
- **View state does leak into the file.** Clicking a table header calls `set-block-property! … :query-sort-by` /
  `:query-sort-desc` (`components/query_table.cljs:84-86`); the column picker writes `:query-properties`
  (`handler/editor.cljs:907-921`); the list/table toggle writes `query-table:: true/false` (`components/query.cljs:209-217`).
  Docs: "Results are sorted by clicking on a column header… **Sort state is saved to the file.**"
  (`~/ref/logseq-docs/pages/Query table.md`).
- **Performance pain.** [#4285](https://github.com/logseq/logseq/issues/4285) (2022-02-19, priority-A): "This happens
  when I have a query on my journal that returns a large number of tasks (200+ tasks)… the app now takes probably
  15-20 seconds when I click the home button." Fix commit: "perf: disable new-db cache for custom queries". A
  render-time query on the day page is the slowest thing on the slowest page, because Journals renders many days.

### 1.4 Templates

- **Definition.** Any block with `template:: name` plus its children; `template-including-parent:: false` drops the
  root; insert with `/Template` (`~/ref/logseq-docs/pages/templates.md:4-25,55-66`).
- **Dynamic variables.** `<% today %>`, `yesterday`, `tomorrow`, `time`, `current page`, natural-language dates via
  chrono. Resolved by regex at insertion (`src/main/frontend/template.cljs:10-44`, comment `;; TODO: programmable`).
  No code, no queries: pure substitution, so output is **M**.
- **Journal default template.**
  - Config `:default-templates {:journals ""}` (`config.edn:20-23`). The `:journal/insert-template` handler inserts it
    only `(when (db/page-empty? …))` (`handler/events.cljs:723-731`).
  - `page-blocks-cp` also fires it on mount for any journal page dated **≥ today** (`components/page.cljs:167-175`),
    so future day pages get the template when opened.
  - [INFERENCE] `<% today %>` resolves to the real today (`template.cljs:12`), not the page's date, so a template
    opened on a future page records the wrong day.
- **Templates often carry queries.** The docs' own meeting template ends with
  `{{query (property project change-me-later)}}` (`templates.md:16-17`): query *text* is **M**, results stay **C**.
- **DB version** ([db-version.md §Templates](https://github.com/logseq/docs/blob/master/db-version.md)): a template
  is a block tagged `#Template`. New `Apply template to tags`: "configure the property to apply to `#Journal`. Now
  whenever a journal page is created, the template gets applied at the top of the page. If a tag is configured with
  multiple templates, the templates are applied in succession." `:default-templates` is gone. Template-on-type-creation
  is effectively an L2 trigger expressed as data.

### 1.5 File churn: why Logseq's file graph violates "bytes never change unless edited"

- **The DB is the truth and the file is a projection.** `save-tree!`/`tree->file-content` re-serialise the whole page
  tree (`src/main/frontend/modules/file/core.cljs:99-110,168-171`).
- **Folding writes to disk.** `content-with-collapsed-state` inserts `collapsed:: true` and removes it when `false`;
  the code comment reads "Collapsed is an internal state log as property in file" (`file/core.cljs:20-32`).
  `set-blocks-collapsed!` saves it as an undoable outliner transaction (`handler/editor.cljs:3492-3509`).
- **Referencing a block edits the referenced file.** `block-ref-not-saved?` makes the serializer insert
  `id:: <uuid>` into a block once anything references it (`file/core.cljs:36-37,87-88`). `set-blocks-id!` docstring:
  "Persist block uuid to file if the uuid is valid, and it's not persisted in file" (`handler/editor.cljs:954-956`).
  The docs graph itself is full of `collapsed:: true` and `id::` lines (`~/ref/logseq-docs/pages/templates.md:22,26,36,57-59`).
- **Sync fallout.** Duplicated blocks after sync ([#10456](https://github.com/logseq/logseq/issues/10456),
  [forum](https://discuss.logseq.com/t/duplicate-blocks-being-created-during-sync/21446)); iCloud duplicate-file FAQ
  ([thread](https://discuss.logseq.com/t/im-using-logseq-with-icloud-but-experiencing-data-loss-or-file-conflict-errors-whats-going-on/13393)).

### 1.6 Plugin API (`@logseq/libs`)

- **Isolation in 0.10.9.** Each plugin loads into an iframe created by a vendored Postmate
  (`libs/src/LSPlugin.caller.ts:229-277`, class `lsp-iframe-sandbox`), or a "shadow" frame for theme-like plugins
  (:345-350). The iframe is a plain `document.createElement('iframe')` with no `sandbox` attribute
  (`libs/src/postmate/index.ts:315-318`). Electron main window: `:sandbox false :contextIsolation true
  :nodeIntegration false` (`src/electron/electron/window.cljs:40-46`).
- **The `effect` flag.** Manifest field: "`effect` – Whether the sandbox is running under the same origin with host…
  it's not recommended to turn on… the market review process will be more strict"
  ([marketplace README](https://github.com/logseq/marketplace#how-to-submit-your-plugin)). In
  `catalog/generated/plugins-data.json` (486 entries), **257 have `effect: "Yes"`**; `packages/` has 639 entries.
- **Escape.** [CVE-2026-47901 / GHSA-jm26-ghmc-7c2w](https://github.com/advisories/ghsa-jm26-ghmc-7c2w) (2026-06-09,
  moderate 4.6): "plugins running in sandboxed iframes can inject arbitrary HTML attributes… into their container
  element in the host DOM. Due to a disabled Content Security Policy… execute arbitrary JavaScript in the privileged
  host context, potentially gaining unauthorized access to filesystem APIs." Tested on v0.10.15; "not addressed by a
  patch". On the DB web app "only plugins configured with no 'effect' are usable" ([db-version-changes.md](https://github.com/logseq/docs/blob/master/db-version-changes.md)).
- **What plugins can do** (`libs/src/LSPlugin.ts`): register `registerSlashCommand` (:577), `registerBlockContextMenuItem`
  (:587), `registerCommandPalette` (:374), `registerUIItem` (:487), `registerPageMenuItem` (:492); hook
  `onTodayJournalCreated` (:503), `onChanged` with all tx data (:837), `onBlockChanged` (:848), `onRouteChanged` (:542);
  write/query via `insertBlock`/`appendBlockInPage` (:681, :761), `q` (:825), `datascriptQuery` (:830); provide
  `provideUI`/`provideStyle`/`provideModel` (:1003-1041), `useSettingsSchema` (:1048), a search service (:321-342).
- **Custom blocks (≈ pile L4).** `onMacroRendererSlotted` (:537) gives a plugin a DOM slot wherever
  `{{renderer :type, args}}` appears: the file holds only the macro text, the plugin paints UI at render (**C**).
  `Experiments.registerFencedCodeRenderer(lang, {render, edit})` renders fenced blocks of a language
  (`libs/src/modules/LSPlugin.Experiments.ts:46-61`). May 2026: "**Custom block renderer** — plugins can now render
  their own block UI inside the editor" ([What's New, 2026-05-16](https://discuss.logseq.com/t/whats-new-with-logseq-db-may-16th-2026/35020)).
- **Journal plugins in the marketplace** (stars from GitHub, all MIT). Their number shows what users bolt on:

| Plugin | What it does to the day page | Class | ★ |
|---|---|---|---|
| haydenull/logseq-plugin-agenda | agenda/calendar views over tasks | C | 997 |
| stdword/logseq13-full-house-plugin | "Templates you will really love" (programmable templates) | M | 209 |
| sawhney17/logseq-smartblocks | "A port of the roam SmartBlocks extension" | M/A | 182 |
| sawhney17/logseq-calendars-plugin | "Sync your logseq daily note with your google, icloud or outlook calendar" | A | 137 |
| c6p/logseq-habit-tracker | "Track habits on daily journal pages" | C | 120 |
| ehudhala/logseq-plugin-daily-todo | "Moves unfinished TODO tasks to new daily journals" | M (move) | 10 |
| YU000jp/…-default-template (6★), absorb-it/…-transfer-journal-todos (4★), alecdibble/…-journal-auto-copier | "Automatically apply a page template"; "Transfer open TODOs from last day into today"; "Copies the last edited journal into today's journal. Deletes completed TODOs" | M | ≤6 |
| imrickysu/logseq-plugin-on-this-day | "Review previous journals on this day" | C | – |

### 1.7 The DB version and the split

- **Announcement** ([logseq.io, 2026-04-24](https://logseq.io/page/b2ad9ce1-9cb7-4436-8083-54cb4516d324/df4dc09d-0a12-4c87-904e-22a9bf4c350a)):
  "Logseq OG → File-based graphs (Markdown)… will receive security and Electron… upgrades, but no new features";
  reason: "Every feature, bug fix, and UX improvement must be built twice." `logseq/og` 328★, `logseq/logseq`
  45,213★, both AGPL-3.0.
- **Storage.** The DB graph lives in `~/logseq/graphs/NAME/db.sqlite`; `config.edn`, `custom.js`, `custom.css` are
  only editable in Settings ([db-version-changes.md](https://github.com/logseq/docs/blob/master/db-version-changes.md)).
  "Markdown Mirror" writes "a plain markdown projection of your blocks to a folder on disk"; "The two-way version…
  is in active development… not yet shipped" ([2026-05-16 update](https://discuss.logseq.com/t/whats-new-with-logseq-db-may-16th-2026/35020)).
- **Journals become a tag.** "A journal page has the tag `#Journal`… add a property [to the tag]. This property now
  shows up on all journals!" Date-typed properties such as `Deadline` "create journals for their property values"
  ([db-version.md §Journals](https://github.com/logseq/docs/blob/master/db-version.md)).
- **Queries become objects.** Queries "have the tag `#Query`… go to the `#Query` page to see a table to manage
  queries. Query results are displayed in a view." Simple queries "are created via the `/Query` command and not the
  `{{query}}` macro"; query-builder text "is not meant to be easily read as internal ids are used"
  ([db-version-changes.md §Queries](https://github.com/logseq/docs/blob/master/db-version-changes.md)).
- **Views persist.** Table/list/gallery with filter, group, sort: "NOTE: All actions that alter what you see are
  saved except for `Search`!" ([db-version.md §Views](https://github.com/logseq/docs/blob/master/db-version.md)).
  Harmless in a DB; in a Markdown file it was the churn of §1.5.
- **Agent surfaces and plugins.** MCP server (desktop or CLI): "All changes to a current graph are undo/redo-able e.g.
  `Cmd-Z`", with a "pretend" dry-run (db-version.md §MCP Server); CLI `qmd query` "to… feed agents" (2026-05-16
  update); mobile quick capture goes to today's journal. "65+ plugins that support DB graphs" (db-version.md
  §Plugins), though the catalog JSON marks only 16 `supportsDB: true`.

### 1.8 Logseq pain points relevant to pile

| Pain | Evidence |
|---|---|
| Big query on the journal makes the whole app slow | [#4285](https://github.com/logseq/logseq/issues/4285) |
| Large graphs slow | ["Very slow performance with large (local) graph"](https://discuss.logseq.com/t/very-slow-performance-with-large-local-graph/1484) (2021); [#10378](https://github.com/logseq/logseq/issues/10378) open since 2023-10; [#12255](https://github.com/logseq/logseq/issues/12255) "0.10.15 is very slow" |
| UI state written to files (`collapsed::`, `id::`, `query-sort-by::`) | §1.5 source refs; Query table.md |
| Changing the date format needs a re-index; old files not renamed | `config.edn:31-37`; [forum](https://discuss.logseq.com/t/the-re-index-graph-documentation-needs-a-bondulance/29311) |
| Two storage architectures in one app slowed everything | the split announcement |
| DB migration breaks queries | `:block/content`→`:block/title`, `:block/journal?` removed, `:block/marker`→`:logseq.property/status`, `(page-property)`→`(property)` ([db-version-changes.md](https://github.com/logseq/docs/blob/master/db-version-changes.md)) |

---

## 2. Roam Research

Sources: [roamdocs.fyi](https://roamdocs.fyi/), a Markdown mirror of Roam's help and developer graphs (export dated
2026-10-08), plus the SmartBlocks clone. Details in `agent://JournalsAndQueries.RoamSmartBlocks`.

### 2.1 What the daily page is, and linked references

- **The landing page.** "When you sign into Roam, you will start on a page with today's date"
  ([daily-notes](https://roamdocs.fyi/help/daily-notes.md)); a graph homepage can replace it. It is **an ordinary page
  node** in a hosted DataScript graph: title "January 15th, 2026", uid `MM-DD-YYYY`, `:log/id` "a presence flag (is
  this a daily note?)" ([data-model](https://roamdocs.fyi/developer-documentation/data-model.md),
  [roam-alpha-api.d.ts](https://roamdocs.fyi/types/roam-alpha-api.d.ts)). $15/month, $165/year ([faq](https://roamdocs.fyi/help/faq.md)).
- **Lazily persisted.** "although they are automatically created each day, they only save when you use them" (faq);
  a setting does "automatic cleanup of empty daily notes" ([settings](https://roamdocs.fyi/help/settings.md)).
  [INFERENCE] Today's page is virtual until the first keystroke or link: the closest any of these tools comes to
  "virtual day page, materialised on write".
- **Linked references are the core view (C).** The section "collects all the references to that page from across your
  graph, grouped by the page they appear on" ([linked-references](https://roamdocs.fyi/help/linked-references.md)); on
  a day page that is everything mentioning the date. Nothing is stored. Unlinked references cost enough to need perf
  work: "Speed up the opening of Unlinked References" ([llms-full.txt](https://roamdocs.fyi/help/llms-full.txt)).

### 2.2 Queries, `:q`, embeds, tables

- **`{{[[query]]: …}}`** is "a saved search that lives right in your notes" ([query](https://roamdocs.fyi/help/query.md)).
  Clauses `and/or/not/search/between/daily-notes/by/created-by/edited-by`; `between` matches DNPs, blocks on them,
  and blocks mentioning dates in range. "Queries don't re-run on their own. Click the refresh button"; Reactive mode
  is "off by default to keep large graphs fast". The Query Builder "reads and writes the real query syntax in your
  block" ([roam-query-builder](https://roamdocs.fyi/help/roam-query-builder.md)). Storage type **(a)**.
- **`:q` Datalog blocks** add DNP rules such as `in-or-refs-dnp-between dnp/last-week-start dnp/last-week-end`
  ([roam-specific-q-additions](https://roamdocs.fyi/help/roam-specific-q-additions.md)).
- **`{{embed}}`**: "the block now lives here and its original location is now holding a reference"
  ([block-references](https://roamdocs.fyi/help/block-references.md)). A live pointer, not a copy.
- **`{{table}}`/`{{kanban}}`** are render modes over real child blocks: "Every cell is a real Roam block"; sorting
  reorders the actual blocks, "not a per-person view" ([table](https://roamdocs.fyi/help/table.md),
  [kanban](https://roamdocs.fyi/help/kanban.md)). View state *is* document state here.

### 2.3 Extension model

- **roam/js** (`{{[[roam/js]]}}` with code children): the user must click "Yes, I know what I'm doing"; approval is
  per user, "not in the graph"; "scripts run with full access to your graph" ([roam-js](https://roamdocs.fyi/developer-documentation/roam-js.md)).
- **roam/render**: `{{roam/render: ((block-ref))}}` renders a Reagent/JS component and can use reactive datascript
  queries ([roam-render](https://roamdocs.fyi/developer-documentation/roam-render.md)). Roam's L4 (**C**).
- **Roam Depot.** "The Roam team reviews every extension before it's listed or updated" ([roam-depot](https://roamdocs.fyi/help/roam-depot.md)).
  Extensions "run alongside Roam's code… with full access to the dom and the Roam Alpha API": no sandbox
  ([roam-depot-extensions](https://roamdocs.fyi/developer-documentation/roam-depot-extensions.md)). About 230
  manifests [INFERENCE from the scout's tree count]. API: `settings.panel`, `ui.commandPalette.addCommand`,
  `ui.slashCommand.addCommand`, experimental `ai.addTool` ([extension API](https://roamdocs.fyi/developer-documentation/roam-depot-extension-api.md)).
- **Backend and agent surfaces.** HTTP API with read, edit and append-only tokens and a 20 s read limit
  ([backend API](https://roamdocs.fyi/developer-documentation/roam-backend-api.md)); `Roam-Research/roam-tools` ships
  `append_to_daily_note` ([CHANGELOG](https://github.com/Roam-Research/roam-tools/blob/master/CHANGELOG.md)).

### 2.4 SmartBlocks (RoamJS): triggers + templates + commands

- **Repo and lineage.** [RoamJS/smartblocks](https://github.com/RoamJS/smartblocks): 34★, MIT
  (`~/ref/roamjs-smartblocks/LICENSE`). Began as a module of TfTHacker's Roam42, which passed to RoamJS on 2021-04-20
  ([workbench migration guide](https://github.com/RoamJS/workbench/blob/main/docs/migration-guide.md)).
- **What a SmartBlock is.** "A parent block on any page that has the tag #SmartBlock followed by the title defines a
  SmartBlock workflow. All child blocks are part of the workflow" (`docs/040-make-your-own-workflows.md:14-17`). The
  extension declaration is itself a note. ← L0 precedent.
- **Triggers.**
  - Keystroke `jj` (`docs/010-trigger-your-workflow.md`); buttons `{{caption:SmartBlock:workflow:var=value}}`
    (`docs/060-alternative-methods.md:35+`); command palette via the `CMD` modifier; programmatic `triggerSmartblock`
    (`docs/070-developer-docs.md:50-57`).
  - **Daily auto-run**: "Now every day you load Roam, a chosen smart block workflow will trigger automatically onto
    your Daily Notes page!" Guard: "Note that the Daily Note page for the current day **must be empty** for the
    workflow to trigger" (`docs/060-alternative-methods.md:21-23`, verified).
  - Mechanics: `runDaily` creates today's page if missing, runs `sbBomb(…fromDaily:true)`, stores `last-run` and
    schedules `window.setTimeout` for the next day (`src/utils/scheduleNextDailyRun.ts:32,80,106-113`). Config has a
    `device` key (`src/utils/getDailyConfig.ts:5-15`). The timer lives in the open tab; there is no server.
- **Output is materialised (M/A).** `sbBomb` writes results with `createBlock`/`updateBlock` (`src/utils/core.ts:2776-2835`).
- **Commands.** 86 `##` headings in `docs/050-command-reference.md`, about 84 commands, e.g.
  `TODOTODAY/TODOOVERDUE/TODOOVERDUEDNP/TODOFUTURE/TODOUNDATED` (:216-286), `BLOCKMENTIONS` (:304), `RANDOMBLOCK`
  (:115), `INPUT`, `FORM`, `IF*`, `NOBLOCKOUTPUT`. The TODO commands insert `((uid))` *references*: the day page gets
  a snapshot of *which* tasks, but each is a live pointer to the original block.
- **Code removed.** "On July 4th, 2022, all SmartBlock commands that execute arbitrary Javascript were deprecated as
  they could pose harm for users from attackers who are looking to circumvent Roam's extension review process"
  (`docs/070-developer-docs.md:74`). `JA`, `J`, `JAVASCRIPT` are now stubs (`src/utils/core.ts:~1014-1060`).

### 2.5 Community daily templates and pain

- **The canonical "carry-over" is a query copied into the day.** Mark Robertson's Daily Log embeds
  `{{[[query]]: {and: [[TODO]] [[Scheduled]] … {between: [[Today's Date]] [[+2 Weeks]]}}}}`
  ([roam-templates](https://roamdocs.fyi/help/roam-templates.md)): the template materialises the query text, results
  stay live. The alternative is SmartBlocks `<%TODOOVERDUEDNP%>`.
- **Performance.** Reactive queries off by default; `datalog-block-query` is "less performant than {{queries}} (which
  we've tuned)" ([datalog-block-query](https://roamdocs.fyi/developer-documentation/datalog-block-query.md)); one
  review: "Roam slows down measurably on large graphs (5,000+ pages)" ([sunrisedigest](https://thesunrisedigest.com/focus/roam-research-review-2026/),
  a single secondary source).

---

## 3. Tana (Tana Outliner)

Docs at `outliner.tana.inc/learn/features/*`; details in `agent://JournalsAndQueries.TanaAndOthers`.

### 3.1 The day node

- **Stored nodes in a calendar hierarchy.** "Every day is represented by one node. There are also week/month/year
  nodes" ([daily-notes](https://outliner.tana.inc/learn/features/daily-notes)); "Calendar nodes are what drive your
  daily page" ([dates-and-calendar-nodes](https://outliner.tana.inc/learn/features/dates-and-calendar-nodes)). The
  reference section is computed (**C**): "all nodes with the date of the day node appear in the reference section".
  `#day` is an optional supertag "only needed if you want to build out a template for your day" (daily-notes).
- **What lands on it (A):** nodes created in a search node, Capture/Clipper, and "All AI chats get saved to the day
  node under a node called AI chat" (daily-notes).
- **Google Calendar sync** (paid, one-way) syncs events "as nodes on your daily notes page", but stores them in
  `Library > Google Calendar Events` and shows them "as a search node in *Agenda*, a related content section"
  ([calendar-integration](https://outliner.tana.inc/learn/features/calendar-integration)): **A** into a library, **C** onto the day.

### 3.2 Supertags (types) and when templates apply

- "Supertags turn a node into a typed object with a template of fields"; "Every time you apply the supertag to a node,
  this template gets applied" ([supertags](https://outliner.tana.inc/learn/features/supertags)). Not live:
  "Initialization is only triggered when a node gets the supertag applied" ([fields](https://outliner.tana.inc/learn/features/fields)),
  so templates are **M**, as in Logseq and Obsidian. Inheritance ("extend"): "Think of it as a projection" (supertags).
- **Events.** Supertags: On capture, On added, On removed, On checked, On unchecked (supertags). Nodes: "On child
  added/removed" ([nodes-and-references](https://outliner.tana.inc/learn/features/nodes-and-references)). API caveat:
  "If a supertag is added or removed via API, it will not trigger". Loop breaker: if an AI-created node fires a similar
  event within 60 s, "The event system will then be disabled and Tana Outliner will have to be reloaded"
  ([command-nodes](https://outliner.tana.inc/learn/features/command-nodes)).

### 3.3 Search nodes, views, Related content: views on the day page

- **A search node is a live query.** "Search nodes are live queries… results update whenever you expand the search
  node. Results appear as references"; "Live searches only run when expanded"; max 2,500 nodes
  ([search-nodes](https://outliner.tana.inc/learn/features/search-nodes)). The query is stored as **child nodes** of
  the search node; Tana Paste writes `%%search%%` with the expression indented beneath
  ([tana-paste](https://outliner.tana.inc/learn/features/tana-paste)) [INFERENCE from syntax]. Storage type **(b)**.
- **Views are a property bag on the node, not a node.** "Switching views does not change the underlying data";
  `Set view definition` "Takes the same information that is stored as a custom view on a node"
  ([views](https://outliner.tana.inc/learn/features/views), command-nodes).
- **Searches on the day template resolve against the page's date.** "Put a live search in a day supertag template
  that has a field referencing the PARENT… This will create searches that find nodes with dates that refer to that
  day like events, tasks, birthdays" (search-nodes). `PARENT`/`GRANDPARENT` give "all #tasks that are due today
  (PARENT), or this week (GRANDPARENT)", with arithmetic such as `PARENT+3` (dates-and-calendar-nodes). Contrast
  `FOR RELATIVE DATE today`, which moves daily; Logseq and Roam only offer that "now" kind.
- **Related content is a computed panel.** "panels that appear beside or below a node… contain search nodes that
  dynamically query your data, or references"; "Related content only accepts **search nodes** and **references.**
  Plain nodes will not be rendered" ([related-content](https://outliner.tana.inc/learn/features/related-content)).
  Example: "Meetings of the day: This search is on the #day tag… `PARENT` is used". Instances follow the tag's search
  until a user changes the view locally, then stop updating until `Refresh search node on all instances`:
  copy-on-write for view definitions.

### 3.4 Commands, AI, API

- **Command nodes.** "A command node is a custom automation you build by chaining actions together… run… from the
  command line, attach them to supertags, or trigger them automatically" (command-nodes). Actions include insert
  clone, insert relative date, move, add/remove tags, set fields, set done, set view definition, ask confirmation,
  run on all children.
- **AI command nodes**: Ask AI, Make API request, Autotag, Transcribe, Text processing agent; prompt variables
  `${sys:context}` and "Date from day node" ([ai-command-nodes](https://outliner.tana.inc/learn/features/ai-command-nodes)).
- **APIs.** Input API is "write-only": 1 call/s, 100 nodes per call, 5,000 chars, no sync over 750k nodes
  ([input-api](https://outliner.tana.inc/learn/features/input-api)). Tana Paste "can only create new content, not
  update existing nodes". Local MCP "on by default and stays on localhost" at `:8262/mcp`, with `import_tana_paste`,
  `edit_node`, `get_or_create_calendar_node` ([local-api-mcp](https://outliner.tana.inc/learn/features/local-api-mcp)).
- **Numbers.** Free / Plus $8 / Pro $14 per month, Input API on Pro ([pricing](https://outliner.tana.inc/pricing));
  $25M raise and a 160k waitlist, 2025-02-03 ([TechCrunch](https://techcrunch.com/2025/02/03/tana-snaps-up-25m-with-its-ai-powered-knowledge-graph-for-work-racking-up-a-160k-waitlist)). Proprietary.

---

## 4. Others, briefly

### 4.1 Capacities

- **Daily notes are objects.** "A daily note is a note that is uniquely linked to one day"; "Capacities creates the
  daily note when you open it if one does not exist yet" ([dates-and-daily-notes](https://docs.capacities.io/reference/dates-and-daily-notes)).
  The calendar Day view has computed tabs "Date references" and "Created today".
- **Queries are first-class objects (b).** "Think of queries as saved filters or smart views… It updates in real
  time". **Variable queries** "adapt to the object they are embedded in… use **This object**"; embedding one in the
  daily template gives each day its own computed section ([queries](https://docs.capacities.io/reference/queries)).
- **Computed Today tasks**: the Today section on the daily note shows scheduled, overdue, in-progress and due-today
  tasks ([task-management](https://docs.capacities.io/reference/task-management)).
- **Templates are M**: "Templates link existing referenced objects; they do not create new task objects"
  ([templates](https://docs.capacities.io/reference/templates)).
- **Appends (A)**: "input integrations… WhatsApp, Raycast, or email—simply add incoming content to today's daily
  note". REST API reads/writes "daily notes" ([developers.capacities.io](https://developers.capacities.io/api/overview)).
  Pro $9.99/month.

### 4.2 Reflect, and Reflect Open (the closest analogue to pile)

- **Reflect Open** ([blog, 2026-07-14](https://reflect.app/blog/reflect-open); [repo](https://github.com/team-reflect/reflect-open),
  MIT, 1,575★): "Daily notes are Markdown files under daily/" (e.g. `daily/2026-06-12.md`); "Reflect maintains a local
  search index, but that index can always be rebuilt from the files."
- **Computed from files (C)**: "Markdown checkboxes are collected into a task view"; "Show Apple Calendar events beside
  your daily note".
- **Extensibility by design** ([product vision](https://raw.githubusercontent.com/team-reflect/reflect-open/master/docs/reflect-v2-product-vision.md)):
  "supports this first through open files, CLI discovery, and `~/.agents` prompt/command context rather than a broad
  plugin API"; "Frontmatter should stay minimal… rather than turning notes into hidden database records"; "Daily notes
  should default to `daily/YYYY-MM-DD.md`. The date should be derivable from the path". README: "a plugin API [is]
  out of scope for now".
- **Original Reflect (V1)**: E2EE with a `/journal` default template ([grounding brief](https://github.com/team-reflect/reflect-open/blob/master/docs/reflect-v2-grounding-brief.md));
  its 2026 MCP lets agents "append to your daily note, or insert at the top, bottom, or a specific spot in any note"
  ([blog](https://reflect.app/blog/edit-notes-with-coding-agents)).

### 4.3 Heptabase

- **Journal**: one card per day: "Use your daily journals to quickly capture ideas and to-dos"
  ([UI logic](https://wiki.heptabase.com/user-interface-logic)). **Computed panel**: "Task: This tool appears only in
  Journal. You can see all to-dos that are due on that day" (shipped March 2025, [newsletter](https://wiki.heptabase.com/newsletters/page/15)).
- Journals can be laid out on a whiteboard as a Calendar ([wiki](https://wiki.heptabase.com/three-ways-to-make-sense-of-your-fleeting-thoughts-in-journal));
  [INFERENCE] the layout is stored in the whiteboard, not the cards.
- **MCP** (2025-12): "Append this summary to today's journal" ([MCP help](https://support.heptabase.com/en/articles/12679581-how-to-use-heptabase-mcp)),
  plus a CLI. No journal templates or queries found.

### 4.4 Mem

- **No daily-note primitive in Mem 2.0.** The 2.0 transition (2025-02-17) removed scheduled notes: "Any existing
  automations that cause new notes to be created on a recurring basis will be disabled after April 15… there is rich
  support for templates" ([transition guide](https://get.mem.ai/blog/mem-2-dot-0-transition-guide)). A shipped time
  trigger was removed in favour of manual templates.
- **Heads Up (C)** "automatically surfaces related notes in a right-hand sidebar"; "Can I customize what appears in
  Heads Up? Not yet." ([heads-up](https://help.mem.ai/features/heads-up.md)). **Mem It API (A)**: `POST /v2/mem-it`
  with `instructions`; "Processing occurs in the background" ([mem-it](https://docs.mem.ai/guides/use-cases/mem-it)).

### 4.5 Amplenote

- **Jots**: "Amplenote automatically creates daily Jots for you every day"; for `#daily-jots` it "shows (virtual)
  placeholder notes for up to the last 7 days that don't correspond to a created jot" ([jots](https://www.amplenote.com/help/jots)).
  The day page is virtual until written [INFERENCE from "placeholder"]. Task Score and Calendar are **C** from task
  attributes ([task score](https://www.amplenote.com/help/tasks_and_todos_task_score)).
- **Plugins are notes (L0 precedent).** "Plugins are just a normal note, with a code block in a specific format"
  ([guide](https://www.amplenote.com/help/guide_to_developing_amplenote_plugins)); "The first code block in the note
  will be used as the plugin's code" ([plugin_creation](https://www.amplenote.com/help/developing_amplenote_plugins/plugin_creation)).
  "Plugin code is executed in a sandboxed iFrame, preventing direct access to the outer page/application"
  ([appendix II](https://www.amplenote.com/help/developing_amplenote_plugins/appendix_ii)).
- **Actions** ([actions](https://www.amplenote.com/help/developing_amplenote_plugins/actions)): `appOption`,
  `noteOption`, `replaceText`, `linkOption`, `taskOption`, `eventOption`; `insertText` invoked by typing `{name}`;
  `renderEmbed`/`onEmbedCall` (HTML embeds in an isolated iframe); `onNoteCreated`. **`dailyJotOption`**: "Adds an
  option to the suggestions shown below today's daily jot note… with a button to run the plugin action". It is a
  *suggested button* on the day page, not an automatic trigger.
- **Numbers**: Mission Control Dashboard "More than 10,000 installs"; Dynamic Templater 897 ([plugins](https://www.amplenote.com/plugins)).

---

## 5. Emacs org-mode: the canonical "daily as a view"

### 5.1 org-agenda is a virtual, regenerated buffer over many files

- **What it is.** Manual §11: "Org can select items based on various criteria and display them in a separate buffer…
  The extracted information is displayed in a special *agenda buffer*. This buffer is read-only, but provides commands
  to visit the corresponding locations in the original Org files, and even to edit these files remotely"
  ([Agenda Views](https://orgmode.org/manual/Agenda-Views.html)). Six view types: agenda (calendar-like), TODO list,
  match (tags/properties), text search, stuck projects, custom combinations.
- **Code.** `org-agenda-buffer-name` is `"*Org Agenda*"` (`org-mode@c3cc4fc lisp/org-agenda.el:102`); `org-agenda-list`:
  "Produce a daily/weekly view from all files in variable `org-agenda-files`" (:4387-4390); span `org-agenda-span`
  (default `'week`, :1169); diary merge `org-agenda-include-diary` (:1318); `org-agenda-redo` rebuilds (:7891);
  `org-agenda-sticky` keeps buffers (:2270).
- **Saved views are config, not documents (c).** `org-agenda-custom-commands` defaults to
  `'(("n" "Agenda and all TODOs" ((agenda "") (alltodo ""))))` (`org-agenda.el:457-459`). A "block agenda" stacks
  several queries into one buffer: the reading board. The definition lives in elisp; the page does not exist.
- **Edits flow back to the source (remote editing).** `org-agenda-todo`: "Cycle TODO state of line at point, also in
  Org file… changes the line at point, all other lines in the agenda referring to the same tree node, and the
  headline of the tree node in the Org file" (`org-agenda.el:9765-9768`); likewise `org-agenda-schedule` (:10224).
  The view is read-only text, but its actions are edits to other files.
- **Optional materialisation.** `org-agenda-write`: "Write the current buffer (an agenda view) as a file… If the
  extension is .org, collect all subtrees corresponding to the agenda entries and add them in an .org file"
  (`org-agenda.el:3604-3611`). `org-store-agenda-views` and `emacs -eval (org-batch-store-agenda-views) -kill` export
  every view with file names attached, e.g. from cron ([Exporting Agenda Views](https://orgmode.org/manual/Exporting-Agenda-Views.html)).
  Org offers both "view" and "snapshot to file"; the snapshot is an explicit command.
- **Habits are computed into the view.** org-habit draws "consistency graphs" from the logbook into the agenda only
  (`lisp/org-habit.el:43-57,453-457`; `org-habit-show-all-today` :71-75). **C**

### 5.2 Why it is canonical, and its limits

- **Why canonical.** The only widely used tool where "today" is *entirely* a computed artefact over N files. Tasks live
  where they were written (project files, meeting notes) and the day view gathers them by timestamp. Nothing is
  copied, so nothing goes stale or duplicates.
- **Limit 1: speed scales with files.** Manual A.9: "Some agenda commands slow down when the Org files grow in size or
  number… Reduce the number of Org agenda files… Reduce the number of DONE and archived headlines… Disable tag
  inheritance" ([Speeding Up Your Agendas](https://orgmode.org/manual/Speeding-Up-Your-Agendas.html)). The agenda
  re-scans files on every build. [org-ql](https://github.com/alphapapa/org-ql) (1,593★, GPL-3.0): `org-ql-block`
  "runs in about 1/5th the time" of the equivalent `tags-todo`, with a per-buffer cache "keyed on query expressions"
  (README.org §org-ql-block, §caching).
- **Limit 2: grouping.** [org-super-agenda](https://github.com/alphapapa/org-super-agenda) (1,540★, GPL-3.0) exists
  because with custom commands "you lose the daily/weekly aspect of the agenda"; it filters the items in
  `org-agenda-finalize-entries` into sections (README).
- **Limits 3–5** [INFERENCE]: the agenda is read-only, so users pair it with a separate capture target (§5.4) and the
  day you *read* differs from the day you *write*; views are elisp in init.el, so not linkable, shareable or versioned
  with the notes; only files in `org-agenda-files` count, so a task in an unlisted file is invisible.

### 5.3 Dynamic blocks: query results materialised between markers (the L4 precedent)

- **What they are.** Manual A.7: "They are inserted with begin and end markers like any other code block, but the
  contents are updated automatically by a user function" ([Dynamic Blocks](https://orgmode.org/manual/Dynamic-Blocks.html)):
  `#+BEGIN: myblock :parameter1 value1 …` / `#+END:`.
- **Contract.** "Before updating a dynamic block, Org removes content between the ‘BEGIN’ and ‘END’ markers… The
  previous content of the dynamic block becomes erased from the buffer and appended to the plist under `:content`."
  The writer is `org-dblock-write:NAME`. Code: `org-prepare-dblock` deletes the region and passes `:content`
  (`lisp/org.el:9292-9315`); `org-update-dblock` calls the writer (:9384-9401); `org-dynamic-block-define` registers
  types (:9350-9356).
- **When it runs.** Manually (`C-c C-x C-u`), or "use the function `org-update-all-dblocks` in hook, such as
  `before-save-hook`" (manual). [INFERENCE] With that hook, *saving* rewrites bytes the user never typed: exactly what
  pile's invariant forbids.
- **Built-in writers.** `clocktable` (`lisp/org-clock.el:2666`), `columnview` (`lisp/org-colview.el:1877`); org-ql's
  `#+BEGIN: org-ql :query "todo: priority:A,B" :columns (…) :sort (…) :take 7` (org-ql README §Dynamic block).
- **Storage type (d).** Parameters (the query) and results both live in the file as plain text. Other tools see a
  table. Results are stale until the next refresh, and edits inside the block are lost on refresh unless the writer
  reads `:content`.

### 5.4 org-capture: templates and the datetree

- **`org-capture-templates`** (`lisp/org-capture.el:144`): targets include `(file+olp+datetree <file-spec> …)`, which
  "Will create an entry in a datetree under the specified outline path for today's date" (:230-236); old
  `file+datetree`/`file+weektree` are migrated (:126-141). The day is a heading in one big file, not its own file.
- **Escapes** (:383-410): `%<…>` format-time-string, `%t/%U` timestamps, `%i` region, `%a` link, `%^{prompt}`,
  `%(EXP)` which evaluates elisp ("%(org-id-new)"), `%[pathname]` file include. Capture templates are **M** with full
  code execution.

### 5.5 org-roam dailies and the org-roam buffer

- **One file per day under `daily/`.** `org-roam-dailies-directory "daily/"` (`~/ref/org-roam@903bd4e
  extensions/org-roam-dailies.el:46-50`); default template `(file+head "%<%Y-%m-%d>.org" "#+title: %<%Y-%m-%d>\n")`
  (:57-61). The `head` is written only when the file is created (**M**): the same shape as pile's
  `days/YYYY-MM-DD.md`. `org-roam-dailies-find-file-hook` runs on navigating to a daily (:52-55, :253): a page-opened trigger.
- **Backlinks are computed into a side buffer, never into the file.** `org-roam-mode-sections` defaults to backlinks
  and reflinks (`org-roam-mode.el:36-39`), toggled by `org-roam-buffer-toggle` (:303); data from an SQLite cache
  `org-roam.db` (`org-roam-db.el:33`) updated on save (`org-roam-db-update-on-save`, :70-73).
  [org-roam](https://github.com/org-roam/org-roam): 6,044★, GPL-3.0.

### 5.6 org-journal carry-over: copy-and-delete

- [bastibe/org-journal](https://github.com/bastibe/org-journal) (1,400★, BSD-3-Clause): "`org-journal-carryover-items`…
  Any agenda tags view match string… By default this is `TODO="TODO"`"; "The old carryover items in the previous
  day's journal are processed by `org-journal-handle-old-carryover`… **Default is to remove all of them**"
  (README.org:303-311). A materialised move (**M**) with source deletion; the README's alternative tags old items
  `:carried:`.

---

## 6. Cross-cutting: what goes on a daily page, and how it gets there

| Element | Logseq | Roam | Tana | Org | Capacities | Others | Dominant class |
|---|---|---|---|---|---|---|---|
| Free writing | T | T | T | T (capture) | T | all | **T** |
| Date title / path | file name (M) | uid MM-DD-YYYY | calendar node | `daily/%Y-%m-%d.org` (M) | object | Reflect Open `daily/YYYY-MM-DD.md` | M (from path) |
| Template sections / prompts | `:default-templates`, DB `Apply template to tags` (M, if empty) | `;;` template, SmartBlock Daily (M, if empty) | `#day` template (M on tagging) | capture `file+head` (M) | default template (M) | Mem/Reflect templates (M, manual) | **M** once, guarded by "page empty" |
| Carry-over open tasks | default NOW/NEXT queries (C); daily-todo plugins (M move) | query in template (C); `<%TODOOVERDUE%>` refs (M refs) | PARENT search (C) | agenda (C); org-journal move (M + delete) | Today section (C) | Obsidian rollover (M, optional delete) | split: **C** native, **M** via plugins |
| Scheduled / deadline today | scheduled-and-deadlines (C, today only) | `between` query (C) | Agenda/PARENT search (C) | agenda (C) | Today tasks (C) | Heptabase due tasks (C); Reflect task view (C) | **C** |
| Calendar events | calendars plugin (A) | — | GCal sync → library (A), Agenda (C) | diary/ical (C) | — | Reflect Open "beside your daily note" (C) | **A** into store, **C** onto day |
| Backlinks / mentions of this day | linked refs (C) | linked refs (C) | reference section (C) | org-roam buffer (C) | Date references tab (C) | Mem Heads Up (C) | **C** |
| Created that day | — | — | — | — | "Created today" tab (C) | — | C |
| On this day / resurfacing | on-this-day plugin (C) | `<%RANDOMBLOCK%>` (M) | — | — | random query (C) | — | C or M |
| Habit tracker | habit-tracker plugin | — | — | org-habit graph (C, agenda only) | — | — | **C** |
| AI summary / chat | MCP writes (A) | `ai.addTool` ext (A) | "AI chat" node on day (A) | — | AI (A) | Reflect/Heptabase MCP append (A) | **A** |
| Captures (mobile, email, voice, share) | quick capture → today (A) | Append API (A) | Capture/Clipper (A) | capture datetree (A) | WhatsApp/email (A) | Heptabase voice → journal (A); Mem It (A) | **A** |
| Embedded saved views | `{{query}}` text (M), results C | `{{query}}`/`:q` (M text), C | search node (M from template), C | dblock (M text + M results) | variable query embed (M), C | Amplequery table (M) | text **M**, results **C** (org: M) |

**What the table shows:** **T and A go into the file.** **M is a one-shot copy at creation**, guarded by "page is
empty" (Logseq `events.cljs:726` and the blank-file check in `page.cljs:840-845`; SmartBlocks
`060-alternative-methods.md:21`). **C is almost always outside the typed body**: Logseq below it, Tana beside or below,
org-roam in a side buffer, Reflect beside, Heptabase in a side panel. The two mixed cases are embedded queries (text in
the body, results not) and org dynamic blocks (both in the body).

**Failure modes seen:** view state written into documents (Logseq sort, collapse, `id::`, §1.5); creation-time
automations racing each other: Obsidian rollover warns "your todos may be removed from your previous note, and then not
be saved into your new daily note… disable the automatic rollover" (`~/ref/obsidian-rollover-daily-todos@df2d2ed
README.md:15,91`); render-time queries slow on the busiest page (Logseq #4285, Roam reactive off by default, Tana
searches "only run when expanded"); event loops (Tana's 60 s breaker); code in templates removed (SmartBlocks 2022);
plugin sandboxes leaking (Logseq CVE-2026-47901); time triggers that only run while the app is open (SmartBlocks
`setTimeout`) or were removed (Mem 2.0).

---

## 7. Implications for pile

Context from pile's plans:
- The day page is `~/Pile/days/YYYY-MM-DD.md` with `id/created/updated` frontmatter (`docs/PLAN-roadmap.md:83`).
- I1: "Bytes outside an edit's range never change" (`docs/PLAN-editor.md:46`); I2: agent writes are transactions (:47).
- Organisation output "lives on its own surface, never in your pages" (`PLAN-roadmap.md:121-123`).
- Sahil's history: 436 daily notes "with most of your tasks in them" (`PLAN-roadmap.md:39-40`). Carry-over is not
  optional for him.

### 7.1 Layer by layer

**L0, files + frontmatter conventions: strongly supported.**
- File-per-day under a dated path is convergent: org-roam `daily/%Y-%m-%d.org`; Reflect Open `daily/YYYY-MM-DD.md`
  ("date should be derivable from the path"); Logseq `journals/yyyy_MM_dd.md`.
- Two tools make extension declarations into notes: Roam SmartBlocks ("a parent block… tagged #SmartBlock") and
  Amplenote ("Plugins are just a normal note").
- Reflect's "Frontmatter should stay minimal… rather than turning notes into hidden database records" matches pile.
- **Contradicted only by Logseq's direction**: it moved to SQLite and demoted Markdown to a one-way mirror, because one
  app could not afford two storage models, not because files failed users (split announcement).

**L1, agent with skills/MCP/ACP: supported, and the market converged on one verb.**
- Roam (`append_to_daily_note`), Heptabase ("Append this summary to today's journal") and Reflect ("append to your
  daily note") all ship it; Tana (`get_or_create_calendar_node` + `import_tana_paste`) and Logseq (MCP
  "undo/redo-able", with a "pretend" dry-run) ship equivalents.
- Pile should make **append-to-day** (and insert-at-heading) a first-class, undoable, logged transaction: it is what
  outside agents will call most. Logseq's "pretend" mode is a cheap way to preview agent writes.

**L2, triggers: supported, but the evidence adds requirements the hypothesis lacks.**
- "Page created" is the most common trigger in every tool: Logseq default template, SmartBlocks Daily, Logseq DB
  `Apply template to tags` → `#Journal`, Tana supertag On added, Obsidian rollover, org-roam find-file hook.
- Required guards, each with a precedent: (1) **idempotent, once per day** (SmartBlocks `last-run`); (2) **only into
  an empty page** (SmartBlocks, Logseq); (3) **one device** (SmartBlocks `device`; with sync on pile's roadmap, two Macs
  creating today would both fire [INFERENCE]); (4) **deterministic ordering between triggers** (Obsidian rollover vs
  Templater); (5) **a loop breaker** when agent output fires events (Tana's 60 s rule).
- Time triggers are weakly supported: SmartBlocks only runs while the tab is open, Mem removed recurring note creation
  in 2.0, and org does it outside the app (cron + `org-batch-store-agenda-views`). [INFERENCE] Pile's "time" trigger
  should mean "next time pile is running after T", with catch-up.
- **Triggers on the day page should resolve dates against the page, not the clock.** Tana's `PARENT` gets this right;
  Logseq's `<% today %>` and `:today` get it wrong for non-today pages (§1.4).

**L3, user commands: supported everywhere.** Roam `ui.commandPalette`/`slashCommand`, Logseq
`registerSlashCommand`/`registerCommandPalette`, Tana command nodes, Amplenote `appOption`/`insertText` `{name}`,
org-capture keys. One idea worth taking: **Amplenote `dailyJotOption`**, a suggested action *shown on today's page* that
the user clicks: a trigger that asks rather than acts.

**L4, custom fenced blocks filled by a skill: supported, but there are two flavours and pile must choose per block.**
- **Render-only (C)**: Logseq `{{renderer}}` + `onMacroRendererSlotted` and `registerFencedCodeRenderer`; Roam
  `roam/render`; Amplenote `renderEmbed`; Logseq and Roam query blocks. The file holds only the fence (the query or
  spec); output is a block widget. Fits I1 and I4 (block widgets come from the parse).
- **Materialised (M, org dynamic blocks)**: `#+BEGIN: name params` … `#+END:`, where the writer erases and rewrites the
  region on command or `before-save-hook`. Results survive export and other editors. Costs: staleness, lost in-block
  edits, churn if auto-run.
- [INFERENCE] Recommendation: default to **render-only** for anything query-like. Allow **materialise** only as an
  explicit command or a "freeze the day" action: one undoable, logged transaction replacing the fence body, org-style;
  never on save or open. A skill that writes prose (a summary) emits plain text through the editor (L1), not an L4 block.

**L5, WASM code plugins deferred: supported by the evidence.**
- Every JS plugin system here is either unsandboxed or has leaked: Roam (no sandbox, review only), Logseq (257/486
  same-origin; CVE-2026-47901), SmartBlocks (JS removed 2022). Amplenote's sandboxed iframe is the exception that held up.
- The closest product to pile (Reflect Open) explicitly chose files + CLI + `~/.agents` over a plugin API.

### 7.2 What the hypothesis is missing

1. **Where view state lives** (sort order, collapsed sections, chosen columns, "show done"). Logseq put it in the file
   and churned; Logseq DB and Tana keep it per view object or per user. Pile: `.pile/` (private state), keyed by page
   id + block id, never in the Markdown. [INFERENCE]
2. **A "day type" that owns the computed sections.** Logseq `:default-queries {:journals}`, Tana `#day` Related
   content and org custom commands attach views to *the kind of page*, not each file. Pile has no slot for this yet;
   the natural L0 form is a file such as `agent/views/day.md` holding fenced query blocks applied to every
   `days/*.md`. [INFERENCE]
3. **Page-relative dates.** Queries on a day page need a `{{page.date}}`-style input (Tana `PARENT±n`), not only "now".
4. **Remote editing from views.** org-agenda's checkbox toggles the source file, as do Tana references and Roam
   embeds and `((uid))` refs. If pile shows carried-over tasks from other days, ticking one must be an edit to *that*
   file, through the editor, logged; never a copy in today's file. Pile's design doesn't cover this cross-file
   transaction yet. [INFERENCE]
5. **Materialisation provenance.** When text *is* copied in (template, carry-over, agent append), tools don't record
   where it came from. Pile's edit log can attribute the transaction to its trigger or skill; make that visible in the UI.
6. **A cost budget for render-time sections.** The day page is the most-opened page; Logseq #4285 is what happens
   without a budget. I10 ("no frame waits on work proportional to the document") needs a sibling rule for view
   sections: background, cached, and lazy when collapsed (Tana's "only run when expanded").

### 7.3 The daily note as a view, from this slice

**What exists.** Three shapes, in order of how many tools use them:

| Shape | Who | Bytes on disk | What's computed |
|---|---|---|---|
| **File + computed sections** | Logseq (`journal-cp`), Tana (Related content), Capacities (Today tasks), Heptabase (Task panel), Reflect (calendar beside), org-roam (side buffer) | only what you typed or a template/agent wrote | sections defined per day type |
| **File with embedded query text** | Roam Daily Log template, Logseq `{{query}}` in templates, Capacities variable queries, org dblocks | the query text (and, for org, the results) | results (except org) |
| **Fully virtual** | org-agenda; Roam and Amplenote until first write | nothing | everything |

**Reading.** [INFERENCE] Sahil's insight holds, but not as "the day page is a view instead of a file". The consensus
is: **the day page is a file, and "Today" is a view that contains that file**. The file is the writable region; around
it sit sections drawn from a view definition attached to the day type. A reading board is the same view definition
*without* a writable file (org-agenda), or with an ordinary page as its writable region. This keeps I1 intact: pile's
day file never contains anything the user, a template at creation, or an explicit logged agent append did not put there.

**What it implies concretely for pile.** [INFERENCE, a proposal for the main agent to weigh]
- **View definitions are files (L0).** `agent/views/day.md` applies to `days/*.md`; `agent/views/reading.md` is a
  standalone board. Each section is a fenced block with a query or skill spec in a documented format: Logseq's
  `:default-queries` and Tana's `#day` template, made portable.
- **Sections render as block widgets after the file's last block**, as Logseq's `journal-cp` does, and never change
  line heights inside the document (I4).
- **Carry-over is a query section by default** ("open tasks from days before this page's date"), not a copy, as in
  Roam's Daily Log, Logseq's NOW/NEXT and org-agenda. Ticking a task edits the day it lives in (§7.2-4). For people who
  want the org-journal or Obsidian behaviour, offer "move open tasks here" as an L3 command producing one logged
  transaction; never an automatic page-created trigger (the rollover/Templater race).
- **"Freeze the day"** is the org `org-agenda-write`/dblock idea: an explicit command materialises the current sections
  into the day file as plain Markdown, in one undoable transaction, so the file tells the whole story outside pile, at
  the user's choice.

---

## 8. Licences worth noting if pile borrows

| Source | Licence | Borrowable idea |
|---|---|---|
| Logseq / Logseq OG | AGPL-3.0 | config shape `:default-queries {:journals}`; query input vocabulary. Design only; no code |
| logseq/marketplace, logseq/docs | MIT | manifest fields (`effect`, `supportsDB`) as a model for capability flags |
| org-mode, org-roam, org-ql, org-super-agenda | GPL-3.0 | dynamic block contract (`BEGIN name params`/`END`, writer receives old `:content`); dailies path + `file+head` once-at-creation; query-block params `:query :columns :sort :take`; agenda grouping. Design only |
| org-journal | BSD-3-Clause | carry-over matcher + pluggable "handle old items" policy |
| RoamJS SmartBlocks | MIT | Daily trigger guards (`last-run`, empty page, device) |
| Reflect Open | MIT | `daily/YYYY-MM-DD.md` layout, rebuildable index, `~/.agents` over plugins |
| Tana, Roam, Capacities, Heptabase, Mem, Amplenote | proprietary | concepts only (Tana `PARENT`, Related content, Capacities variable queries, Amplenote `dailyJotOption`) |
