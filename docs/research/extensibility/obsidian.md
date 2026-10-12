# Obsidian as an extension platform: what it teaches pile

Researched 2026-10-12 for pile's extensibility model (L0–L5) and the question of whether a daily note is a kind of view.
Everything below is cited to source at a pinned commit or to a dated page. `[INFERENCE]` marks my own conclusions.

**Repos read** (shallow clones under `~/ref/`; commit; licence): obsidianmd/obsidian-api `9abd9605ce` (MIT, "Copyright 2022
Dynalist Inc.") · obsidianmd/obsidian-releases `92d6e307f6` (data) · obsidianmd/obsidian-help `08ef563f07` ·
obsidianmd/obsidian-developer-docs `c56c7e7` · blacksmithgu/obsidian-dataview `5ad0994ff3` (MIT) · SilentVoid13/Templater
`28c1ff7c7f` (**AGPL-3.0**: borrow designs, not code) · liamcain/obsidian-periodic-notes `a8aa7e4e36` (MIT) ·
lumoe/obsidian-rollover-daily-todos `df2d2ed2c7` (MIT) · obsidian-tasks-group/obsidian-tasks `7582643398` (MIT) ·
RAIT-09/obsidian-agent-client `3d069c9163` (Apache-2.0) · YishenTu/claudian `db3ebf391c` (MIT) · logancyang/obsidian-copilot
`8da57fbe37` (AGPL-3.0) · kepano/obsidian-skills `3ccff53` (MIT).

Obsidian itself is closed source: "Obsidian is not open source software and this repo _DOES NOT_ contain the source code of Obsidian"
([obsidian-releases README.md:5](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/README.md#L5)). So what the app does internally (Bases
evaluation, the metadata cache) is only known from docs and the public `.d.ts`.

---

## Q1. Plugin API surface, security model, review, incidents, churn

### 1.1 What a plugin can register

Everything hangs off `abstract class Plugin extends Component`
([obsidian.d.ts:7120](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7120)). The registration points, in the order they were added:

| Method | `.d.ts` line | Since | What it gives the plugin |
|---|---|---|---|
| `addRibbonIcon` | [7163](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7163) | 0.9.7 | A button in the left bar |
| `addStatusBarItem` | [7172](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7172) | 0.9.7 | A raw `HTMLElement` (desktop only) |
| `addCommand` | [7189](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7189) | 0.9.7 | A command palette entry; the id is auto-prefixed with the plugin id |
| `addSettingTab` | [7205](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7205) | 0.9.7 | A settings page |
| `registerView` | [7219](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7219) | 0.9.7 | A whole pane type (sidebar, tab) |
| `registerExtensions` | [7242](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7242) | 0.9.7 | Map a file extension to a view type (how Excalidraw and Canvas-style file types work) |
| `registerMarkdownPostProcessor` | [7257](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7257) | 0.9.7 | Rewrite rendered HTML in Reading view |
| `registerMarkdownCodeBlockProcessor(lang, (source, el, ctx) => …)` | [7275](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7275) | 0.9.7 | Replace a fenced block of language `lang` with any DOM. "takes care of removing the `<pre><code>` and create a `<div>` that will be passed to the handler" |
| `registerHoverLinkSource` | [7234](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7234) | 1.1.0 | Page-preview hovers |
| `registerObsidianProtocolHandler` | [7308](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7308) | 0.11.0 | `obsidian://<action>` URLs |
| `registerEditorSuggest` | [7315](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7315) | 0.12.7 | Autocomplete popups while typing |
| `registerEditorExtension(extension: Extension)` | [7299](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7299) | 0.12.8 | **Any CodeMirror 6 extension**: ViewPlugins, StateFields, decorations, keymaps. Arbitrary editor behaviour |
| `registerBasesView` | [7283](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7283) | 1.10.0 | A new layout for Bases (map, calendar, …) |
| `registerCliHandler` | [7329](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7329) | 1.12.2 | A subcommand of the `obsidian` CLI |
| `loadData`/`saveData` | [7338](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7338)–7347 | 0.9.7 | `data.json` in the plugin folder |
| `onExternalSettingsChange` | [7367](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L7367) | 1.5.7 | Called when sync rewrites `data.json` |

The code block processor's context gives `ctx.sourcePath`, `ctx.addChild(MarkdownRenderChild)` for lifecycle, and
`ctx.getSectionInfo(el)` ([5879–5912](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L5879-L5912)), which returns line numbers. Plugins that
want to write back into their own fence (see Agent Client, §5.2) use it to find the lines.

**Events** a plugin can subscribe to (all through `this.registerEvent(...)` so they detach on unload):

- Vault: `create`, `modify`, `delete`, `rename(file, oldPath)` ([10433–10451](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L10433-L10451)).
- MetadataCache: `changed(file, data, cache)`, `deleted`, `resolve`, `resolved` ([6515–6533](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L6515-L6533)).
- Workspace: `file-open`, `active-leaf-change`, `layout-change`, `editor-change`, `editor-paste`, `editor-drop`, `file-menu`,
  `files-menu`, `editor-menu`, `url-menu`, `quit`, `window-open/close`, `css-change`, `quick-preview`
  ([11021–11124](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L11021-L11124)).

There is **no time/cron trigger** in the API. Plugins that want one call `registerInterval(window.setInterval(...))`
([3083](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L3083)). "Triggers" in Obsidian are therefore always something a plugin builds on top
of vault/workspace events.

**File-write APIs, and Obsidian's guidance on them.** There are four ways to write a file. The guidelines rank them:

- **Active file:** use the `Editor`. "When you use Vault.modify() to edit the note, all that information [cursor, selection,
  folds] is lost."
- **Background file:** use `Vault.process(file, fn)`. It is atomic, so there are no "conflicts with other plugins modifying the
  same file" (`.d.ts` [10382](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L10382), since 1.1.0).
- **Frontmatter:** use `FileManager.processFrontMatter` ([4450](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/obsidian.d.ts#L4450)).
- **Prefer the Vault API over `vault.adapter`.** The Vault API "performs file operations serially to avoid any race conditions".

The guidance is in [Plugin guidelines.md:194–222](https://github.com/obsidianmd/obsidian-developer-docs/blob/c56c7e7/en/Plugins/Releasing/Plugin%20guidelines.md#L194-L222).
These are recommendations, not enforcement: Dataview writes with `vault.adapter.write` (§2.3), and Rollover and Tasks use `vault.modify` (§3).
**No plugin write goes through the user's undo history unless it goes through the `Editor`.** `[INFERENCE from the API
shape: undo lives in the CM6 editor state, and Vault writes bypass it. Rollover's hand-rolled undo (§3.4) confirms plugins
feel this gap.]`

### 1.2 What a plugin can access

- **Everything on desktop.** "Import NodeJS or Electron API using `require('fs')` or `require('electron')`"
  ([obsidian-api README.md:33](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/README.md#L33)). The manifest's
  `isDesktopOnly` flag is only "whether your plugin uses NodeJS or Electron APIs" (line 25). Node and Electron "are only
  available in the desktop version" ([Submission requirements for plugins.md:42–46](https://github.com/obsidianmd/obsidian-developer-docs/blob/c56c7e7/en/Community%20directory/Submission%20requirements%20for%20plugins.md#L42-L46)).
- Obsidian's own help page says it plainly: "Due to technical limitations, Obsidian cannot reliably restrict plugins to
  specific permissions or access levels … Community plugins can access files on your computer … connect to internet … install
  additional programs" ([Plugin security.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Plugin%20security.md)).
- The only gate is **Restricted mode**, which is on by default. While it is on, community plugins don't run at all. It is a
  single switch for all plugins, not a per-plugin permission (same file).
- Plugins also get the full `app` object, `window`, and each other through globals. Dataview publishes `window["DataviewAPI"]`
  ([dataview main.ts:63](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/main.ts#L63)). Templater user scripts get `window.require`
  ([UserScriptFunctions.ts:103](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/core/functions/user_functions/UserScriptFunctions.ts#L103)).

### 1.3 The review process: from manual to automated (May 2026)

**Before May 2026.** Plugins were submitted by PR to `obsidian-releases/community-plugins.json`. Obsidian downloads
`manifest.json`, `main.js` and `styles.css` from the author's GitHub release
([obsidian-releases README.md:19–25](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/README.md#L19-L25)). Only the
**initial** submission was reviewed by hand: "initial submissions were manually reviewed … subsequent versions were not
reviewed" ([blog, 2026-05-12](https://obsidian.md/blog/future-of-plugins/)). Plugins do not update automatically
("For security purposes, community plugins don't update automatically",
[Community plugins.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Community%20plugins.md)).

**12 May 2026: "The future of Obsidian plugins"** ([obsidian.md/blog/future-of-plugins](https://obsidian.md/blog/future-of-plugins/), kepano):

- A new directory, `community.obsidian.md`, with a developer dashboard. All plugins migrated to it.
- **Automated review of every version**: policy checks, best practices, known vulnerabilities and malware scanning. A failing
  new version is "removed from search within 24 hours".
- The cause was AI-generated plugins: "As coding agents accelerate the creation of plugins, the review queue was only getting
  longer". The new system processed "over 2,300 queued submissions in the last few days".
- Manual review continues only "for popular, featured, and flagged plugins".
- Coming next: **disclosures** ("Plugins will declare what they access: network, file system, clipboard"), verified authors,
  allow-lists for teams, and private plugins.
- New closed-source plugins are no longer accepted.
- Scale: "more than 4,000 plugins and themes … passed 120 million total downloads".
- Scorecards show "which Obsidian APIs the entry uses, such as Vault Read or Vault Write", plus disclosures such as clipboard
  access and external domains ([Community directory.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Community%20directory.md)).
  The scanner runs the repo's `build` script and checks that the build output matches the committed source
  ([dev docs FAQ](https://github.com/obsidianmd/obsidian-developer-docs/blob/c56c7e7/en/Community%20directory/Frequently%20asked%20questions.md)).
- Every plugin that missed a manual review is labelled in the directory itself. **6,159 of 8,746** entries in
  `community-plugins.json` end their description with "This plugin has not been manually reviewed by Obsidian staff."
  (counted from [community-plugins.json @92d6e30](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugins.json)).

**Developer policies.** Obfuscation, dynamic ads, client-side telemetry and self-updating are banned. Network use, access
outside the vault, payments and server telemetry must be **disclosed in the README**
([Developer policies.md](https://github.com/obsidianmd/obsidian-developer-docs/blob/c56c7e7/en/Community%20directory/Developer%20policies.md)).
None of these is enforced technically.

### 1.4 Incidents and criticism

- **REF6598 / PHANTOMPULSE (Elastic Security Labs, 14 Apr 2026)** ([elastic.co](https://www.elastic.co/security-labs/threat-command/phantom-in-the-vault);
  [The Hacker News, 16 Apr 2026](https://thehackernews.com/2026/04/obsidian-plugin-abuse-delivers.html)).
  - The lure: LinkedIn and Telegram social engineering; the victim is given credentials to an attacker's synced vault and
    told to "enable community plugins sync".
  - No malicious plugin code was involved. The payload was **configuration**: the legitimate Shell Commands plugin's
    `data.json` ran PowerShell or AppleScript on vault open, and kepano's Hider plugin hid the UI.
  - Elastic's words: "the payload lives entirely within JSON configuration files that are unlikely to trigger traditional AV
    signatures, and execution is handed off by a signed, trusted Electron application".
- **Responses.**
  - Obsidian 1.13 (2026-07-30) "Added a warning dialog when choosing to sync plugins via Obsidian Sync" and reworded the
    untrusted-vault dialog "to emphasize the risk of using untrusted plugins" ([v1.13.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/Release%20notes/v1.13.md)).
  - Templater 2.21.0 (2026-06-02) moved "Trigger Templater on new file creation", "Enable startup templates" and "Enable
    user system function commands" out of the synced `data.json` into per-device `localStorage`, "to reduce social
    engineering attack surface" ([CHANGELOG.md:88](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/CHANGELOG.md#L88);
    [LocalSettings.ts:9–33](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/settings/LocalSettings.ts#L9-L33)).
    Turning any of them on now opens a "dangerous setting" confirmation ([Settings.ts:147–183](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/settings/Settings.ts#L147-L183)).
- **Hacker News on the May 2026 launch** ([item 48109970](https://news.ycombinator.com/item?id=48109970), 452 points, 177
  comments). varun_ch: "properly sandbox them with an explicit API and permission system". troad: "just straight up 'click here
  for RCE'". uncSoft (healthcare): "we can't have unvetted community plugin updates running in our network with full system
  access". guiambros: Templater scores 92 despite "dynamic code execution, network calls, wasm blobs". kepano: "A permissions
  system is planned … permissions alone can't solve certain malicious behaviors … requires changes to the plugin API", and
  "We're only seven people but we have thousands of plugin developers and millions of users."
- **Lock-in critique of query plugins** ("A case against Dataview",
  [forum 82210](https://forum.obsidian.md/t/a-case-against-dataview-a-story/82210), 11,934 views, 2024-05-22): "If you try to open
  a file written with Dataview on a different markdown application, it won't render as a table. Only the code will be there."
  Replies converge on separating "notes" (portable) from "views" (Obsidian-only), sometimes by folder.

### 1.5 API churn and breakage

The API CHANGELOG lists breaking changes per app version ([CHANGELOG.md](https://github.com/obsidianmd/obsidian-api/blob/9abd9605ce/CHANGELOG.md)):

- 1.1.0: `setIcon` lost its size parameter, and `editorCallback` stopped passing `MarkdownView` (line 238–239).
- 1.4.0: "`FrontMatterCache` is now no longer a `CacheItem`" (line 83).
- 1.7.2: removed `prepareQuery`/`fuzzySearch` and turned on **deferred views** by default (line 17).
- 1.12: "breaking API change to `BaseOption#shouldHide`" ([v1.12.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/Release%20notes/v1.12.md)).
- 1.13: a new declarative settings API with a migration guide.
- `obsidian.d.ts` carries 15 `@deprecated` markers today.

Abandonment is the bigger churn. Kanban (2.74M downloads) and Style Settings (2.76M) now list their author as "Obsidian
Community Archive". Calendar (3.18M) has had no directory release since 2021-04-21, and Periodic Notes (777k) none since
2022-04-14 ([stats `updated` field](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugin-stats.json)).
175 plugins have been removed: "Repository archived" 48, "Archived repository" 47, "Developer banned from GitHub" 9,
"Features available in app" 7, and others ([community-plugins-removed.json](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugins-removed.json)).

---

## Q2. Dataview, and why people moved to Bases

### 2.1 Query languages

There are four ([dql-js-inline.md](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/docs/docs/queries/dql-js-inline.md)):

1. **DQL**, in a fenced `dataview` block. The query types are `LIST`, `TABLE`, `TASK` and `CALENDAR`. "`LIST`, `TABLE` and
   `CALENDAR` operate at page level whereas `TASK` queries operate at the `file.tasks` level"
   ([query-types.md](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/docs/docs/queries/query-types.md)).
2. **Inline DQL**: `` `= this.file.name` ``, `` `= [[page]].field` ``.
3. **DataviewJS**, in a fenced `dataviewjs` block. It is arbitrary JavaScript with a `dv` API.
4. **Inline JS**: `` `$= dv.current().file.mtime` ``.

Both JS forms are **off by default** (`enableDataviewJs: false, enableInlineDataviewJs: false`,
[settings.ts:104–105](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/settings.ts#L104-L105)).

### 2.2 What it indexes

- Frontmatter.
- **Inline fields in the body**: `Key:: value` on its own line, `[key:: value]` (visible) and `(key:: value)` (key hidden)
  ([add-metadata.md:55–81](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/docs/docs/annotation/add-metadata.md#L55-L81)).
  The parser skips lines without `::` and lines over 32,768 chars
  ([markdown-file.ts:165–166](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/data-import/markdown-file.ts#L165-L166)).
- List items and tasks with their own fields (`parseLists`, line 189), links, tags and aliases.
- Indexing runs in web workers and is persisted to IndexedDB "for faster startup"
  ([data-index/index.ts:26,52,71](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/data-index/index.ts#L26)).

### 2.3 How results render, verified in source

All rendering is done by processors at view time ([main.ts:66–106](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/main.ts#L66-L106)):

- `registerMarkdownCodeBlockProcessor("dataview", …)` and the same for `dataviewjs`, wrapped at lines 205–211 to set priority.
- A markdown post-processor for inline queries (line 78).
- A CM6 editor extension so inline queries also render in Live Preview (lines 104–106, 214–218).
- Refresh is a debounced `dataview:refresh-views` workspace event when the index changes (lines 50–57, 183–188).

**Nothing is written to the file that holds the query.** The one write path is the interactive TASK view. Ticking a checkbox
calls `rewriteTask`, which reads the **source** file of that task, splices the line and calls
**`vault.adapter.write(task.path, newText)`** ([task-view.tsx:374–404](https://github.com/blacksmithgu/obsidian-dataview/blob/5ad0994ff3/src/ui/views/task-view.tsx#L374-L404)).
That is the adapter, which the guidelines advise against. It bypasses Obsidian's write serialisation, and it has no undo.
So a view is not read-only: it writes back into the files it reads from.

### 2.4 Performance and maintenance status

- The last directory release was 2025-04-08, and the repo was last pushed 2025-11-17. There are 667 open issues and PRs
  (`gh api repos/blacksmithgu/obsidian-dataview`, 2026-10-12), and 46 open issues match slow/performance/freeze (GitHub search, same day).
- Examples: [#1063 "Notes loading extremely slow"](https://github.com/blacksmithgu/obsidian-dataview/issues/1063);
  [#2647 freezes on folder rename in a large vault](https://github.com/blacksmithgu/obsidian-dataview/issues/2647);
  [#1064 persist cache for startup](https://github.com/blacksmithgu/obsidian-dataview/issues/1064). The forum's
  ["Performance on large vaults" (Jun 2026)](https://forum.obsidian.md/t/performance-on-large-vaults/114864) names Dataview
  first among suspects.
- The successor is **Datacore** by the same author: React components, interactive, faster
  ([obsidian.rocks, 2025-06-10](https://obsidian.rocks/dataview-vs-datacore-vs-obsidian-bases)). It has 346,449 downloads,
  against Dataview's 5,123,115.

### 2.5 Bases: Obsidian's core answer (2025)

- **Shipped** in 1.9.0 (insider 2025-05-21; public 1.9.10, 2025-08-18). The release note reads: "we're introducing the `.base` file
  format" ([v1.9.0.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/Release%20notes/v1.9.0.md)). The plugin API for
  new view types came in 1.10.0 (2025-10-01), with an official open-source Maps plugin as the example
  ([v1.10.0.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/Release%20notes/v1.10.0.md)).
- **How a view is stored: as text, never as results.** "The views are described by the Bases syntax, which can be saved as a
  `.base` file or embedded in code blocks within your Markdown files"
  ([Introduction to Bases.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Bases/Introduction%20to%20Bases.md)).
  The format is YAML with these top-level keys:
  - `filters`: recursive `and`/`or`/`not` of expression strings;
  - `formulas`;
  - `properties` (display names);
  - `summaries`;
  - `views[]`, each with `type`, `name`, `limit`, `groupBy`, `filters`, `order` and per-view `summaries`.

  "By default a base includes every file in the vault. There is no `from` or `source` like in SQL or Dataview." View types
  "can add additional data to store any information needed to maintain state"
  ([Bases syntax.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Bases/Bases%20syntax.md)).
- **Three ways to place a base:**
  - open the `.base` file in a tab;
  - embed it with `![[File.base#View]]`;
  - write it inline as a ` ```base ` fenced block ([Create a base.md:24–44](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Bases/Create%20a%20base.md#L24-L44)).
- **`this` makes a view a parameterised template.** In a tab, `this` is the base file. Embedded, "`this` points to properties
  of the _embedding_ file". In a sidebar, it is the active file, so "`file.hasLink(this.file)` [can] replicate the backlinks
  pane" (Bases syntax.md:265–273). One `.base` embedded in every daily note can therefore show different rows on each day.
- **Bases reads only properties and file metadata, never body content.** Licat (co-founder) on the forum: "the cache only
  stores the task location … The actual task details are in the file contents, which aren't read by bases"
  ([forum 103074 post 10](https://forum.obsidian.md/t/bases-support-for-tasks/103074), 114 likes on the request, 10,501 views).
  Users responded by moving each task into its own note with YAML. TaskNotes (one note per task, Bases integration, repo
  created 2025-05-18) already has **2,069,215 downloads**.
- **Views write back.** In the Kanban layout, "Drag a card to another column to update the grouped property in that note"
  ([Kanban view.md:27](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Bases/Layouts/Kanban%20view.md#L27)), and
  table cells edit properties ([Introduction to Bases.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Bases/Introduction%20to%20Bases.md):
  "view, edit, sort, and filter files and their properties").
- **Results can be materialised from outside.** CLI `base:query file=… view=… format=json|csv|tsv|md|paths`
  ([Obsidian CLI.md:223–232](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Obsidian%20CLI.md#L223-L232)).
  An agent can turn a view into markdown text on demand.
- **Why people switched**, per community write-ups:
  - speed ("They are fast to create, fast to update, and return results *incredibly* fast" vs Dataview "gets sluggish if
    you're using it with large vaults", [obsidian.rocks](https://obsidian.rocks/dataview-vs-datacore-vs-obsidian-bases));
  - no code (a visual editor);
  - it's core, so it won't be abandoned;
  - it is interactive.

  The cost: no inline fields, no tasks, no body content ([forum 103074](https://forum.obsidian.md/t/bases-support-for-tasks/103074)).
  kepano described Bases as promoted from plugin demand: "when 80 percent of the user base is relying on one plugin … there are
  a number of plugins that do something like that … it's a signal to us that this is actually really important and should be
  in the core app" ([The Verge Decoder, 2025-08-18](https://www.theverge.com/decoder-podcast-with-nilay-patel/760522/obsidian-ceo-steph-ango-kepano-productivity-software-notes-app)).
- Unverified: whether UI edits to an *embedded* ` ```base ` block's sorting or columns rewrite the fence text. The release notes
  don't say. `[INFERENCE: for a `.base` file the app rewrites the YAML; for the fence it probably does the same.]`

---

## Q3. Templater, core Templates, Daily notes, Periodic Notes, and daily-note patterns

### 3.1 How a daily note gets created

- **Core Daily notes** has three settings: a date format (moment.js; slashes make folders, e.g. `YYYY/MMMM/YYYY-MMM-DD`), a
  new-file location, and a template file. "By default, Obsidian creates a new empty note named after today's date in the
  YYYY-MM-DD format." A date property in any note becomes a link to that day's note
  ([Daily notes.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Plugins/Daily%20notes.md)).
- **Core Templates** substitutes `{{title}}`, `{{date[:fmt]}}` and `{{time[:fmt]}}` **once, at insertion**
  ([Templates.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Plugins/Templates.md)).
- **Periodic Notes** handles daily, weekly, monthly, quarterly and yearly notes. `createPeriodicNote` formats the date into a
  filename, reads the template, regex-replaces tokens and calls `vault.create(destPath, renderedContents)`
  ([main.ts:212–229](https://github.com/liamcain/obsidian-periodic-notes/blob/a8aa7e4e36/src/main.ts#L212-L229)). The tokens are
  `{{date}}`, `{{yesterday}}`, `{{tomorrow}}`, `{{date+14d:fmt}}`, `{{monday:fmt}}`, `{{month}}`, `{{quarter}}`
  ([utils.ts:40–120](https://github.com/liamcain/obsidian-periodic-notes/blob/a8aa7e4e36/src/utils.ts#L40-L120)). The result is a
  static file.
- **Calendar** (3,181,707 downloads; one 2021 version alone has 3,037,317) is purely a navigator over these files: "Explore your
  daily notes". By the single-version install proxy it is the **most-installed plugin in the directory** (§4.3).
- **The CLI** (1.12, 2026-02-27) added `daily`, `daily:path` ("Returns the expected path even if the file hasn't been created
  yet"), `daily:read`, `daily:append` and `daily:prepend` ([Obsidian CLI.md:301–343](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Obsidian%20CLI.md#L301-L343)).
  Its first example is `obsidian daily:append content="- [ ] Buy groceries"`.

### 3.2 Templater

- **Syntax.**
  - `<% expr %>` interpolates.
  - `<%* js %>` executes JavaScript.
  - `<%+ expr %>` is a **dynamic command** "resolved when entering preview mode", i.e. computed at render instead of
    materialised. It is effectively abandoned: "Dynamic commands have known issues, and will likely not be maintained going
    forward … In most cases the Dataview plugin is the suggested alternative". It also renders only once per open because
    preview is cached ([dynamic-command.md:3–23](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/docs/src/commands/dynamic-command.md#L3-L23)).
  - **The most popular template engine tried render-time evaluation and gave it up. Templater materialises; Dataview computes.**
- **The `tp.*` API** (internal modules: app, config, date, file, frontmatter, hooks, obsidian, system, web):
  - `tp.date`: `now`, `tomorrow`, `yesterday`, `weekday`.
  - `tp.file`: `create_new`, `cursor`, `exists`, `find_tfile`, `folder`, `include`, `move`, `path`, `rename`, `selection`,
    `content`, `tags`, `title`.
  - `tp.system`: `clipboard`, `prompt`, `suggester`.
  - `tp.web`: `daily_quote`, `request`, `random_picture`.
  - `tp.hooks.on_all_templates_executed`.

  Source: [internal_functions/*](https://github.com/SilentVoid13/Templater/tree/28c1ff7c7f/src/core/functions/internal_functions).
  `tp.system.prompt` and `tp.web.daily_quote` are how users get journaling prompts.
- **User scripts:** CommonJS `.js` files from a vault folder, exposed as `tp.user.<filename>(…)`
  ([script-user-functions.md](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/docs/src/user-functions/script-user-functions.md)).
  They are evaluated by wrapping the source in `function anonymous(require, module, exports)`, with `require` bound to
  `window.require`, so they get full Node ([UserScriptFunctions.ts:26,103](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/core/functions/user_functions/UserScriptFunctions.ts#L26)).
  **System commands** use `child_process` ([UserSystemFunctions.ts:27–30](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/core/functions/user_functions/UserSystemFunctions.ts#L27-L30)).
- **Trigger on new file creation** (the Templater code is AGPL; this describes the design):
  - It hooks `vault.on("create")` ([EventHandler.ts:47–49](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/handlers/EventHandler.ts#L47-L49)).
  - In `on_file_creation`, it returns early for template-folder and ignored-folder files. Then:
    "`// TODO: find a better way to do this` / Currently, I have to wait for the note extractor plugin to add the file content
    before replacing / `await delay(300)`".
  - On an empty file: in `folder` mode it picks the deepest matching folder template; in `regex` mode the first matching
    filename regex; then `write_template_to_file`.
  - On a non-empty markdown file (≤100 KB) it runs commands in place (`overwrite_file_commands`)
    ([Templater.ts:578–686](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/core/Templater.ts#L578-L686)).
  - Writes go through `vault.process` (line 369) or `vault.modify` (lines 222, 451).
  - **Startup templates** run JS on app start (line 688). Since 2.21.0 the three switches that run code on their own are
    device-local, not synced (§1.4).
- **The settings model is itself a trigger declaration:** `folder_templates: [{folder, template}]`, `file_templates: [{regex,
  template}]`, `ignore_folders_on_creation`, `startup_templates`, `enabled_templates_hotkeys`
  ([Settings.ts:49–88](https://github.com/SilentVoid13/Templater/blob/28c1ff7c7f/src/settings/Settings.ts#L49-L88)). It is stored
  as JSON in plugin data, not as a file in a format other tools read.

### 3.3 Materialised vs computed: the full picture

| Thing on a daily note | Mechanism | Materialised into bytes? | When |
|---|---|---|---|
| Title, date, links to yesterday and tomorrow | Core Templates / Periodic Notes tokens / Templater `tp.date` | **Yes** | Once, at creation |
| Journaling prompt, quote, weather | Templater `tp.system.prompt`, `tp.web.daily_quote`, `tp.web.request` | **Yes** | Once, at creation |
| Carried-over unfinished todos | Rollover Daily Todos (§3.4) | **Yes**, *moved* (optionally deleted from yesterday) | On `vault.on('create')` or command |
| "Due today", "Overdue" | ` ```tasks ` query block | Query text yes (date baked in by the template, or a filename placeholder); **results no** | Every render |
| Notes created or modified today, project lists | ` ```dataview ` / ` ```base ` / `![[x.base]]` | Query text yes; **results no** | Every render |
| Last-modified date | Templater `<%+ %>` | No (computed) | Preview render; **deprecated** |
| Agent chat or button | ` ```agent ` block (§5.2) | Config yes; conversation **never** in the note | Interactive |

### 3.4 Carrying over unfinished tasks: Rollover Daily Todos (150,950 downloads)

- **Trigger:** `this.app.vault.on("create", async (file) => { if (!this.settings.rolloverOnFileCreate) return; this.rollover(file); })`
  ([index.js:355–361](https://github.com/lumoe/obsidian-rollover-daily-todos/blob/df2d2ed2c7/src/index.js#L355-L361)).
- **Action:** it finds the previous daily note through the core plugin's folder and format, collects the unchecked
  checkboxes, inserts them under a configured heading (or at the end of the file) with `vault.modify` (line 285), and with
  `deleteOnComplete` also **removes them from yesterday's file** (line 304).
- **Undo:** the plugin implements its own: an "Undo last rollover" command that is only available within **2 minutes**
  (lines 371–390).
- **Race with Templater, documented by the author:** "Automatic rollover can cause conflicts with other plugins, particularly
  the Templater plugin … your todos may be removed from your previous note, and then not be saved into your new daily note"
  ([README.md:15, 91](https://github.com/lumoe/obsidian-rollover-daily-todos/blob/df2d2ed2c7/README.md#L15)). That is
  **data loss from two create-triggers racing on the same file**. Templater's own fix is a blind 300 ms sleep (§3.2).
- 18 plugins match rollover / carry-over / unfinished-task wording, including "Nested Daily Todos", "Task Mover", "Rollover
  Weekly Todo" and "Journals Aware Rollover Todos" (regex over [community-plugins.json](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugins.json)).
  The pattern is in heavy demand and has been reimplemented many times.

### 3.5 Tasks due today: Tasks plugin (4,391,967 downloads)

- `registerMarkdownCodeBlockProcessor('tasks', …)` ([QueryRenderer.ts:45](https://github.com/obsidian-tasks-group/obsidian-tasks/blob/7582643398/src/Renderer/QueryRenderer.ts#L45)).
  Results are rendered. Toggling a task writes the source file with `vault.modify`
  ([File.ts:176](https://github.com/obsidian-tasks-group/obsidian-tasks/blob/7582643398/src/Obsidian/File.ts#L176)).
- **The canonical "Daily Agenda" template** ([Daily Agenda.md](https://github.com/obsidian-tasks-group/obsidian-tasks/blob/7582643398/docs/Advanced/Daily%20Agenda.md))
  has five query blocks: Overdue, Due today, Due in the next two weeks, No due date, and Done today. Each is written as, e.g.,
  `due on {{date:YYYY-MM-DD}}`. **The template materialises the query text with the date frozen in, and the results are
  computed at render.**
- **Failure mode:** core Daily notes doesn't support `{{date+14d}}`, so the raw token stays in the file. Tasks now refuses such
  queries: "Instruction contains unexpanded template text".
- **The newer form avoids baking the date in.** Placeholders such as `happens {{query.file.filenameWithoutExtension}}` let the
  date come from the hosting file's name, and reusable **presets** make the daily-note fence just `preset today_tasks`
  ([Presets.md:131–169](https://github.com/obsidian-tasks-group/obsidian-tasks/blob/7582643398/docs/Queries/Presets.md#L131-L169)).
  This is the same move as Bases' `this`: a view parameterised by the page it sits in.

### 3.6 Other daily-note patterns, with downloads

Downloads ([stats](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugin-stats.json)): Day Planner
901,297 ("Turn tasks from daily notes … into time blocks"); Journals 143,970; Big Calendar 67,062; Review 65,156 ("Add a link
to the current note to a daily note on a future date", a push write into a future file); **Daily Notes Editor 43,668** ("Edit
daily notes in one page … similar to Roam Research's default daily note view", a **virtual** page, small adoption); Influx
31,584 ("aggregates … backlinked clippings in the footer of notes", a computed linked-references footer).

---

## Q4. Usage census: what people extend Obsidian for

Source: [`community-plugin-stats.json` @92d6e30 (2026-10-12)](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugin-stats.json),
joined to [`community-plugins.json`](https://github.com/obsidianmd/obsidian-releases/blob/92d6e307f6/community-plugins.json) for names.

**Caveat:** `downloads` is the sum of per-version counts. I verified that `downloads == Σ versions` for 10 plugins, so a
plugin that ships often accumulates "downloads" from updates. Copilot has 129 versions, Smart Connections 375, Excalidraw 387.
§4.3 gives an install-base proxy.

### 4.1 Totals

- 8,739 plugins with stats; 158,191,563 total downloads.
- The top 40 hold **51.3%** of all downloads. The median plugin has **867**.
- 198 plugins exceed 100k downloads; 28 exceed 1M.

### 4.2 Top 40 by downloads, with categories

| # | Plugin (`id`) | Downloads | Category | Last directory release |
|---|---|---|---|---|
| 1 | Excalidraw (`obsidian-excalidraw-plugin`) | 8,457,894 | Canvas/drawing (new file type) | 2026-09-30 |
| 2 | Templater (`templater-obsidian`) | 5,874,522 | Templates/automation | 2026-10-12 |
| 3 | Dataview (`dataview`) | 5,123,115 | Views/queries | 2025-04-08 |
| 4 | Tasks (`obsidian-tasks-plugin`) | 4,391,967 | Tasks (query views) | 2026-10-10 |
| 5 | Git (`obsidian-git`) | 3,278,610 | Sync/backup | 2026-10-02 |
| 6 | Advanced Tables (`table-editor-obsidian`) | 3,271,260 | Editor UX | 2026-05-13 |
| 7 | Calendar (`calendar`) | 3,181,707 | Daily notes/calendar | 2021-04-21 |
| 8 | Style Settings (`obsidian-style-settings`) | 2,761,163 | Appearance | 2024-08-24 |
| 9 | Kanban (`obsidian-kanban`) | 2,741,611 | Views (md-backed board) | 2024-05-31 |
| 10 | Copilot (`copilot`) | 2,504,172 | AI/agent | 2026-10-09 |
| 11 | Claudian (`realclaudian`) | 2,383,085 | AI/agent | 2026-10-11 |
| 12 | Remotely Save (`remotely-save`) | 2,298,887 | Sync/backup | 2024-10-20 |
| 13 | Iconize (`obsidian-icon-folder`) | 2,262,134 | Appearance | 2025-01-03 |
| 14 | QuickAdd (`quickadd`) | 2,224,137 | Templates/automation | 2026-10-10 |
| 15 | TaskNotes (`tasknotes`) | 2,069,215 | Tasks (query views) | 2026-10-03 |
| 16 | Editing Toolbar (`editing-toolbar`) | 2,020,013 | Editor UX | 2026-10-09 |
| 17 | Omnisearch (`omnisearch`) | 1,989,141 | Search | 2026-09-05 |
| 18 | Minimal Theme Settings (`obsidian-minimal-settings`) | 1,843,697 | Appearance | 2026-08-01 |
| 19 | Importer (`obsidian-importer`) | 1,788,957 | Import (official) | 2026-10-07 |
| 20 | Outliner (`obsidian-outliner`) | 1,447,875 | Editor UX | 2026-06-28 |
| 21 | Homepage (`homepage`) | 1,379,240 | Navigation | 2026-09-02 |
| 22 | Smart Connections (`smart-connections`) | 1,234,871 | AI/agent | 2026-08-06 |
| 23 | Recent Files (`recent-files-obsidian`) | 1,210,278 | Navigation | 2026-07-22 |
| 24 | Linter (`obsidian-linter`) | 1,190,058 | Editor UX (rewrites files) | 2026-09-12 |
| 25 | Tag Wrangler (`tag-wrangler`) | 1,124,056 | Navigation | 2026-08-13 |
| 26 | BRAT (`obsidian42-brat`) | 1,100,736 | Dev/meta | 2026-07-01 |
| 27 | Notebook Navigator (`notebook-navigator`) | 1,055,364 | Navigation | 2026-09-24 |
| 28 | Self-hosted LiveSync (`obsidian-livesync`) | 1,000,636 | Sync/backup | 2026-10-05 |
| 29 | Admonition (`obsidian-admonition`) | 993,390 | Custom fenced blocks | 2026-10-07 |
| 30 | Advanced Canvas (`advanced-canvas`) | 906,267 | Canvas/drawing (new file type) | 2026-09-28 |
| 31 | Day Planner (`obsidian-day-planner`) | 901,297 | Daily notes/calendar | 2026-07-31 |
| 32 | Mind Map (`obsidian-mind-map`) | 895,913 | Views (render md) | 2020-12-13 |
| 33 | make.md (`make-md`) | 878,158 | Views/queries | 2026-07-09 |
| 34 | Advanced Slides (`obsidian-advanced-slides`) | 839,429 | Views (render md) | 2023-02-16 |
| 35 | PDF++ (`pdf-plus`) | 833,644 | File types (PDF) | 2025-08-30 |
| 36 | Local REST API with MCP (`obsidian-local-rest-api`) | 783,674 | External automation API/MCP | 2026-10-06 |
| 37 | Periodic Notes (`periodic-notes`) | 777,144 | Daily notes/calendar | 2022-04-14 |
| 38 | Commander (`cmdr`) | 765,349 | Commands/UI | 2026-09-30 |
| 39 | Highlightr (`highlightr-plugin`) | 735,447 | Editor UX | 2022-09-01 |
| 40 | Advanced URI (`obsidian-advanced-uri`) | 671,568 | External automation API/MCP | 2026-09-24 |

**Category roll-up for the top 40** (my categories; download share of the top-40 total of 81,189,681):

| Category | Plugins | Downloads | Share |
|---|---|---|---|
| Canvas/drawing (new file types) | 2 | 9,364,161 | 12% |
| Templates/automation | 2 | 8,098,659 | 10% |
| Editor UX (CM6 extensions, toolbars) | 4 | 7,474,595 | 9% |
| Appearance | 3 | 6,866,994 | 8% |
| Sync/backup | 3 | 6,578,133 | 8% |
| Tasks (query views) | 2 | 6,461,182 | 8% |
| AI/agent | 3 | 6,122,128 | 8% |
| Views/queries (Dataview, make.md) | 2 | 6,001,273 | 7% |
| Daily notes/calendar | 3 | 4,860,148 | 6% |
| Navigation | 4 | 4,768,938 | 6% |
| Views over a single md file (Kanban, Mind Map, Slides) | 3 | 4,476,953 | 6% |
| Search, import, external API (2), custom blocks, PDF, commands, dev, linter | 10 | 10,116,517 | 12% |

Grouped by pile layer `[INFERENCE, my mapping]`: queries/views/tasks/daily (pile L4 and the daily-note question) about 21%;
new file types and views over files (no pile layer) about 18%; templates/automation/commands (L2, L3) about 11%; AI/agent (L1)
8% and fast-growing (§4.4).

### 4.3 Install-base proxy: downloads of the single most-downloaded version

The ranking: Calendar 3,037,317 · Dataview 2,302,257 · Style Settings 1,696,884 · Kanban 1,460,397 · Remotely Save 1,452,478 ·
Iconize 1,051,541 · Advanced Tables 923,484 · Mind Map 891,403 · **Periodic Notes 713,434** · Highlightr 699,310 · Pandoc 504,682 ·
Minimal Settings 484,771 · TaskNotes 478,360 · … · Tasks 393,456 · Templater 355,457.

**Two of the top nine are daily-note infrastructure that has not shipped since 2021/2022**, and Dataview's last version alone
reached 2.3M. Daily notes plus queries are the stable core of Obsidian usage.

### 4.4 AI is the growth category

- Copilot (#10) now describes itself as "Run AI agents such as Claude Code, Codex, and OpenCode inside your vault".
- Claudian (#11, 2,383,085) "Embeds Claude Code/Codex and other local Agents". Its repo was created 2025-12-05, so it reached
  the top 11 in about 10 months.
- Agent Client (ACP) has 296,647.
- 875 plugins match an AI/LLM keyword regex (10.8M downloads), 59 match MCP, and 6 match ACP / Agent Client Protocol.
- AI-keyword plugins are **5.3% of the first 2,000 entries in `community-plugins.json` and 11.7% of the last 2,000**.
  `[INFERENCE: the file is append-ordered by submission.]`
- kepano: "AI is by far the most popular category of new, up-and-coming plugins right now"
  ([Verge, 2025-08-18](https://www.theverge.com/decoder-podcast-with-nilay-patel/760522/obsidian-ceo-steph-ango-kepano-productivity-software-notes-app)).

Repo stars and licences (`gh api`, 2026-10-12): Claudian 15,636 (MIT) · Dataview 9,389 (MIT) · Copilot 7,822 (AGPL-3.0) ·
Smart Connections 5,496 (no SPDX licence) · Templater 5,336 (AGPL-3.0) · Tasks 4,049 (MIT) · Local REST API 3,019 (MIT) ·
Agent Client 2,448 (Apache-2.0) · Datacore 2,239 (MIT) · TaskNotes 2,204 (MIT).

---

## Q5. Obsidian's AI/agent story, and its stance on plugins writing files

### 5.1 Official

- **No AI inside the app; deliberately.** kepano: "So far, there are no AI options built into Obsidian except in Web Clipper,
  which is intentional because it lives outside of Obsidian itself … We're not comfortable with the idea that our users' data
  could be stored in OpenAI servers without their consent … the plugin ecosystem is there for you"
  ([Verge Decoder, 2025-08-18](https://www.theverge.com/decoder-podcast-with-nilay-patel/760522/obsidian-ceo-steph-ango-kepano-productivity-software-notes-app)).
  Web Clipper's **Interpreter** runs prompts such as `{{"a summary of the page"}}` at capture time and materialises the output
  into the clipped note ([Interpreter.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Obsidian%20Web%20Clipper/Interpreter.md)).
- **Instead, Obsidian ships the surfaces an outside agent needs:**
  - The **CLI** (1.12, 2026-02): "Anything you can do in Obsidian you can do from the command line". It has `eval`, `daily:append`,
    `base:query` and `create … template=`, and plugins can add subcommands. "These commands allow agentic coding tools to
    automatically test and debug" ([Obsidian CLI.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Obsidian%20CLI.md)).
  - **Obsidian Headless** (open beta, npm): it lets you "Give agentic tools access to a vault without access to your full
    computer" and "Run scheduled automations e.g. aggregate daily notes into weekly summaries"
    ([Obsidian Headless.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Obsidian%20Headless.md)).
  - **kepano/obsidian-skills**: MIT, created 2026-01-02, **49,415 stars**. Its skills are `obsidian-markdown`, `obsidian-bases`,
    `json-canvas`, `obsidian-cli`, `defuddle` and `knap`, following "the Agent Skills specification so they can be used by any
    skills-compatible agent, including Claude Code, Codex, and Open Code"
    ([README.md](https://github.com/kepano/obsidian-skills/blob/3ccff53/README.md)).
  - **The official strategy is formats plus skills plus CLI, not an agent.** The agent is someone else's (Claude Code, Codex),
    and the vault is its working directory.

### 5.2 Community agents: how they touch files

- **Claudian**: "Your vault becomes the agent's working directory — file read/write, search, bash … all work out of the box",
  plus inline edit with a word-level diff preview, slash commands, **Skills**, and MCP through each CLI's own config
  ([README](https://github.com/YishenTu/claudian/blob/db3ebf391c/README.md)). The agent writes the disk directly, and Obsidian
  sees external modifications.
- **Copilot v4** uses opencode, Claude Code and Codex (via an ACP adapter). "Skills shared across agents" include built-in
  skills for Markdown, Bases, Canvas and the CLI. Permission modes are Safe, Plan and Auto, with "Permission required" cards.
  Its own warning: "Your vault or project is the agent's working directory, **not a security sandbox**"
  ([agent-mode-and-tools.md:117–137](https://github.com/logancyang/obsidian-copilot/blob/8da57fbe37/docs/agent-mode-and-tools.md#L117-L137)).
- **Agent Client (ACP)** advertises `fs: { readTextFile: false, writeTextFile: false }`
  ([acp-client.ts:432–434](https://github.com/RAIT-09/obsidian-agent-client/blob/3d069c9163/src/acp/acp-client.ts#L432-L434)). It
  declines to proxy file I/O, so the agent writes the disk itself, and Obsidian's editor and undo are bypassed. **It also
  registers an `agent` / `agent-client` fenced block**
  ([plugin.ts:428–434](https://github.com/RAIT-09/obsidian-agent-client/blob/3d069c9163/src/plugin.ts#L428-L434)) whose YAML body
  declares either an embedded chat (`agent`, `model`, `persist`, `noteContext: hosting`) or a **button** (`text`, `prompt`,
  `autoSend`, `viewType`) ([embeddable-blocks.md](https://github.com/RAIT-09/obsidian-agent-client/blob/3d069c9163/docs/usage/embeddable-blocks.md)).
  Two details are directly relevant to pile:
  - The block writes into its own fence exactly once, to inject a stable `id:`, using `vault.process` located by
    `getSectionInfo` ([plugin.ts:1017–1045](https://github.com/RAIT-09/obsidian-agent-client/blob/3d069c9163/src/plugin.ts#L1017-L1045)).
  - "The mapping between a block and its saved session lives in **this device's plugin data**, not in the note … A session id
    is **never** stored in your Markdown."

  This is pile's L4, filled by an agent, interactively instead of by materialising.
- **External-control plugins:** Local REST API with MCP (783,674), Advanced URI (671,568), MCP Connector (45,121), Vault as MCP
  (10,356).

### 5.3 Obsidian's stance on plugins writing files

- **There is no policy against it.** The policies ban obfuscation, ads, telemetry and self-updating, and require disclosure of
  network use and access outside the vault. Writing inside the vault isn't even a disclosure ([Developer policies.md](https://github.com/obsidianmd/obsidian-developer-docs/blob/c56c7e7/en/Community%20directory/Developer%20policies.md)).
- **The guidance is only about how to write** (§1.1): the Editor for the active file so cursor and undo survive, `process` for
  atomicity, `processFrontMatter` for YAML, and the Vault API rather than the adapter.
- **Visibility is arriving through scorecards.** They list "Vault Read or Vault Write" among the APIs a plugin uses, and planned
  disclosures will declare filesystem access ([Community directory.md](https://github.com/obsidianmd/obsidian-help/blob/08ef563f07/en/Extending%20Obsidian/Community%20directory.md);
  [blog](https://obsidian.md/blog/future-of-plugins/)).
- **kepano's file-first stance** (Verge): "I'm constantly editing my Obsidian files not in Obsidian … You can run Python scripts
  on your data … they're just files at the end of the day."

---

## Implications for pile

### Layer by layer

**L0 (files and frontmatter conventions): strongly supported, with one sharp lesson.**

- Obsidian's own biggest feature of the last 18 months (Bases) stores the view as YAML in a file (`.base`) or a fence, never
  as results.
- Kanban stores a board as markdown with `kanban-plugin: board` frontmatter
  ([common.ts:9,25](https://github.com/community-archive/obsidian-kanban/blob/5134c05ad9/src/parsers/common.ts#L9)).
- kepano's skills teach agents the formats rather than an API.
- The lesson: **Bases queries frontmatter only**. Licat: the body "isn't read by bases". Users then restructured their data,
  one task per note, so it would be queryable (TaskNotes reached 2.07M downloads in about 17 months).
- For pile `[INFERENCE]`: decide early **which bytes are queryable**. If body tasks (`- [ ] … due:`) are not indexed, users will
  bend their files to fit the index. Dataview did index inline `key:: value` and tasks, which made it beloved, slow and
  non-portable. A small, explicit set (frontmatter, task lines, links, headings) is the defensible middle.

**L1 (agent with SKILL.md, MCP, ACP): supported, and the market is already there.**

- Two of the top 11 Obsidian plugins (4.9M downloads together) exist only to embed Claude Code, Codex or OpenCode in the vault.
- ACP clients exist (Agent Client, 296k). Copilot shares one skills folder across agents.
- Obsidian's official move (CLI, Headless, obsidian-skills) treats the agent as external and the vault as its working
  directory.
- What pile adds that Obsidian lacks: agent writes that land as **editor transactions** (pile I2), with undo and a log.
  - In Obsidian every agent write is an external file change: Agent Client declines ACP `fs/*`, Claudian writes directly.
  - Copilot admits "not a security sandbox".
  - Implementing ACP's `fs/write_text_file` client-side is exactly the hook pile can use to route agent writes through its
    editor `[INFERENCE]`.

**L2 (triggers): demand confirmed; Obsidian's implementation is the cautionary tale.** The evidence of pain:

1. **Races between independent `on create` handlers.** Templater waits a blind 300 ms with a `TODO`. Rollover documents todos
   lost from both files when it races Templater.
2. **Undo is missing.** Rollover writes its own 2-minute undo because `vault.modify` isn't undoable.
3. **Triggers are the attack vector.** REF6598 used Shell Commands' on-startup trigger, delivered as synced JSON. Templater
   then moved every auto-run switch to device-local storage, and Obsidian added sync warnings.
4. **No time trigger exists in the API.** People use intervals inside plugins, and Headless suggests cron outside the app.

Implications for pile `[INFERENCE]`:

- Triggers should run **serially through one transaction queue per file**, with ordering defined in the declaration, and
  produce one undo group each.
- **Enabling a trigger must be per-device trust state in `.pile/`, not something that syncs with `~/Pile`.** The declaration
  can live in the files; the permission to auto-run cannot.
- Keep "page created" idempotent. Templater's "empty file vs. non-empty file" branching is how it guesses this today.

**L3 (user commands): supported.**

- `addCommand` is the most-used registration.
- Commander (765k) lets users rebind and put commands in UI.
- QuickAdd (2.2M) is "commands that create or append text".
- The CLI exposes every command id (`obsidian command id=…`). pile commands should be invocable from the agent and the CLI as
  well, which Obsidian added in 2026.

**L4 (custom fenced blocks filled by a skill with markdown): the shape is right; materialisation is the open question.** Fenced
blocks with a language tag are the most successful extension surface in Obsidian: `dataview`, `dataviewjs`, `tasks`, `base`,
`agent`, `admonition`, `mermaid`. But every popular one **computes at render and never writes results into the file**:

- That is what made Dataview loved and also what drew the portability critique ("Only the code will be there").
- Templater's one attempt at render-time evaluation (`<%+ %>`) is deprecated in favour of Dataview, so the two camps split
  cleanly.
- The Tasks "Daily Agenda" shows the hybrid in the wild: **the template materialises the query text, the plugin computes the
  results.**

pile's rule that "extensions only produce text" fits pile's I1 invariant and portability. The evidence says users also want
*live* results, so the fence needs two parts: the declaration (query or prompt) as stable bytes, and a **materialised output
region that is refreshed only by an explicit transaction** (command, trigger, or agent). The refresh is logged and undoable,
and between refreshes the UI can mark the output as stale. `[INFERENCE, design suggestion]`

A pure render-time widget (Bases-style, nothing written) can still exist as an editor block widget under pile's I4 without
violating I1. If pile allows both, it should say which a block is.

**Write-back from views is missing from the model.** Dataview's TASK view, Tasks, Bases' Kanban and table views all *edit the
source files they display*. Dataview does it through `adapter.write`, with no undo. If pile's views are interactive, a tick in
a view must become a transaction on the *source* file, with undo grouped against the view action. That is a new requirement on
L4 (or on whatever renders views).

**L5 (WASM plugins, deferred): the Obsidian evidence argues for deferring and for sandboxing when it comes.**

- Obsidian runs full-trust JavaScript and "cannot reliably restrict plugins".
- Six years in, a permission system is "planned … requires changes to the plugin API", while 6,159 listed plugins are unreviewed.
- Retrofitting is the expensive path. Starting with no code plugins and a capability-scoped sandbox later is the reverse of
  Obsidian's history.
- kepano's point stands, though: permissions don't catch everything, so plan for disclosures and a scorecard-style manifest as
  well.

### What the L0–L5 model is missing (by download share)

- **New file types and dedicated views** (Excalidraw, Canvas, Kanban, Mind Map, Slides, PDF++, make.md): about 18% of top-40
  downloads, via `registerView`/`registerExtensions`. pile's "extensions only produce text" excludes non-markdown file types.
  The md-backed ones (Kanban, Slides, Mind Map: "a different renderer for the same markdown file") would fit as **alternate
  views of a file** `[INFERENCE]`.
- **Editor behaviour extensions** (Advanced Tables, Outliner, Editing Toolbar, Latex Suite, Highlightr; CM6
  `registerEditorExtension`): about 9%. pile may deliberately keep these first-party. That is a valid choice, but it means
  shipping table editing, outliner moves and so on in core.
- **Appearance** (Style Settings, Iconize, Minimal Settings): 8%. A CSS-like theme file is L0-compatible.
- **External control** (Local REST API with MCP, Advanced URI): pile's MCP server and CLI cover this.

### The daily note as a view, seen from Obsidian

Obsidian's answer, observed rather than designed: **the daily note is a real file, materialised once from a template, which
contains views.**

1. **Creation** is template materialisation: date, links to yesterday and tomorrow, prompts (Core Daily notes, Periodic
   Notes, Templater). The bytes are then the user's.
2. **Dynamic parts** are fenced queries whose text is materialised and whose results are computed at render: ` ```tasks `
   due today and overdue, ` ```dataview ` notes created today, an embedded `![[Daily.base]]`. The mature form is
   **parameterised by the host page**. Bases' `this` resolves to the embedding note; Tasks'
   `{{query.file.filenameWithoutExtension}}` and presets make the fence identical every day, with the date coming from the
   filename.
3. **Carry-over is materialised by moving text** (Rollover: append to today, optionally delete from yesterday). It is the
   most-reimplemented pattern (18 plugins) and the most fragile one: create-trigger races, data loss, a 2-minute homemade undo.
   The query alternative, an "open tasks from earlier days" block, carries nothing over and loses nothing. Users still install
   Rollover (150,950), presumably because a moved task becomes *editable in today's page* `[INFERENCE]`.
4. **Fully virtual pages are niche in Obsidian.** Daily Notes Editor (Roam-style infinite journal) has 43,668 downloads;
   Calendar, a navigator over real files, has about 3.0M installs on a single version. Users kept the one-file-per-day model
   and put the assembly *inside* the file.

For pile `[INFERENCE]`:

- A "view" (a reading board, or today's page) and a day page can be the same kind of thing: **a markdown file whose body mixes
  typed text with fenced declarations** (query, agent prompt, carry-over rule). The file is the document (I1).
- Each fence chooses between **render-only results**, Bases-style (no bytes change, not portable) and **materialised output
  refreshed by a logged transaction** (portable, undoable, possibly stale).
- Carry-over should be modelled as a declared **move transaction across two files with one undo group**. That is what Rollover
  wanted and couldn't get from `vault.modify`. Alternatively, as a query.
- Parameterising by host page (`this`, filename date) is what lets one declaration serve every day. pile's `days/YYYY-MM-DD.md`
  naming already provides that parameter.
