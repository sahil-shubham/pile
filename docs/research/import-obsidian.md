# Importing from Obsidian (and Logseq, Bear, Apple Notes, Notion, Day One): research for discussion

Research snapshot, 2026-10-27. Nothing is decided and no product code changed. Every claim about pile carries a
`file:line` in this repo; every claim about another tool carries a link to its docs or source, or names the installed
Obsidian 1.14.5 bundle (`~/Library/Application Support/obsidian/obsidian-1.14.5.asar`, `app.js` read without
launching it). `[INFERENCE]` marks what I reasoned but didn't check. Sahil's vault ("Second Brain", iCloud) was read
only for its settings files, file names and counts made with regexes; no note was opened by hand and nothing in it
or in `~/Projects/journal` was changed.

**Status, 2026-10-31: v1 is built** (`crates/pile-import`; File → Import from Obsidian… in `crates/pile/src/import_flow.rs`;
`pile import obsidian <vault> [<pile>] [--dry-run] [--leave-out FOLDER] [--lookalikes-as-notes]`). As recommended
in §9, with these choices: notes that look like days in a nearby format (§4.3) become days by default, with a switch
to keep them notes; Journals-plugin frontmatter (§4.1 item 2), weekly/monthly counts and other locales are not read;
pile has no day template, so the daily template comes in as a note and the summary says so. The reading fixes of
§9 item 6 are not part of it.

> Importing from tools like Obsidian matters more than exporting out of pile. (Sahil, 2026-10-27)

## 0. The short version

- **Recommended: copy into a pile, never change the vault.** pile reads the vault, shows a plain-language summary of
  what will happen, then copies. Daily notes become pile days (`days/YYYY-MM-DD.md`); every other file keeps its
  folder and its bytes. The vault stays as it was, so nothing is lost if the import is wrong, and Obsidian keeps
  working on it.
- **Opening the vault in place is not safe as a default today.** pile adds `days/`, `agent/` and `.pile/` to the
  folder (`crates/pile-core/src/pile.rs:93-98`), keeps its own day pages beside Obsidian's, and has no file watcher
  (`crates/pile/src/pad.rs:428`): if Obsidian changes a page that's open in pile, pile's next save writes over that
  change (`crates/pile-core/src/doc.rs:493-510`). It also starts a second daily-notes system next to Obsidian's.
- **Find daily notes from the vault's settings, the way Obsidian itself does.** Obsidian decides a file is a daily note
  by taking its path inside the daily-notes folder, dropping `.md`, and parsing it *strictly* with the configured
  date format (`app.js`, `getCurrentFileDateTimestamp`). pile should do the same with the same settings
  (`.obsidian/daily-notes.json`, or Periodic Notes when it's on), and ask about what's left, never guess silently.
- **Sahil's vault shows why.** Its setting is `MMM DD, YYYY` in `Daily Notes/` with the template in the same folder.
  Run through Obsidian's own moment.js, 612 of 615 files match; `Nov 6, 2023` and `Nov 8, 2023` don't (written
  `MMM D, YYYY`), and `Template` is the template. 612 + 2 = the 614 days already copied by hand
  (`docs/PLAN-roadmap.md:82`).
- **pile already reads most of an Obsidian vault as it is**: wiki links, image embeds with sizes, highlights,
  foreign frontmatter shown and never rewritten (`docs/PLAN-editor.md:812-820`, `crates/pile/src/images.rs:8-14`,
  `crates/pile/src/links.rs:9-12`). What it doesn't do (callouts, comments, tags, block references, embeds of notes,
  PDFs, Canvas, Dataview, Bases, Excalidraw) shows as its Markdown source, which loses nothing in the file but can
  surprise. The one serious surprise: text inside `%% … %%` is hidden in Obsidian's reading view and **visible** in
  pile.
- **Sync makes an import permanent.** The first sync gives every Markdown file in the pile a history and uploads it
  (`crates/pile-sync/src/lib.rs:435-467`), and the bucket keeps everything for good (`c/`, `o/`, `j/` locked,
  `crates/pile-sync/src/cloudflare.rs:918-922`). The import screen should say so, and let you leave folders out
  (Sahil's `Literature/`, 755 Readwise clippings, `docs/research/notes-corpus.md:16`).
- **v1**: Obsidian only, Mac only, copy with a report; days from settings; links to renamed days fixed; small
  reading fixes. **Deferred**: in-place mode, re-import that merges, Canvas/Excalidraw/Bases rendering, the other
  apps (Day One is the best next one for a journal).

## 1. What pile is on disk (from the repo)

| What | How pile does it | Where |
|---|---|---|
| The pile folder | `$PILE_DIR`, else `~/Pile` | `crates/pile-core/src/pile.rs:25-41` |
| Made on launch | `days/`, `agent/skills/`, `.pile/` | `pile.rs:93-98`; `crates/pile/src/main.rs:59-64` |
| Day pages | Only `days/YYYY-MM-DD.md`; the file's stem parsed as a date | `pile.rs:57-63`, `70-86`, `101-107` |
| A day page's frontmatter | `id` (made from the date, the same on every device) and `created: <date>`, written on the first keystroke | `crates/pile-core/src/page.rs:31-43`, `141-151` |
| New notes | `[[name` makes `notes/<name>.md`; `[[.name` makes a stem beside the day, `days/2026-10-14.name.md`; both with `id` + `created` frontmatter | `crates/pile/src/links.rs:3-7`, `26-27`; `docs/PLAN-stems.md:12-13`; `crates/pile-core/src/doc.rs:211-224` |
| Links pile writes | Standard Markdown, relative, `<…>` around paths with spaces: `[work](2026-10-14.work.md)` | `links.rs:141-159` |
| Links pile reads | Markdown links, `[[Name]]`, `[[Name#Part\|text]]` (opens Name, at the top), and Obsidian day links `[[Oct 01, 2024]]` (one hard-coded format, `%b %d, %Y`). Never rewritten | `links.rs:9-12`, `383-404`, `518-583` |
| How a link finds its note | Markdown: next to the note, else any note with that file name. Wiki: from the pile's root, else by name (ASCII case-insensitive; `notes/` first, then the shortest path) | `links.rs:525-576` |
| Images pile writes | Dropped or pasted images copied to `assets/<16 hex of BLAKE3>.<ext>`, linked as `![](…)` | `crates/pile/src/images.rs:3-6`, `211-241` |
| Images pile reads | `![](…)`, `![[x.png]]`, `![[x.png\|500]]`, `<img …>`; looked for next to the note, from the root, then by file name anywhere; never rewritten | `images.rs:8-14`, `65-98`, `185-209` |
| Frontmatter | pile's own (`id` a ULID + `created`, nothing else) is folded away; anything else is shown as a muted block and kept byte for byte | `page.rs:121-139`; `doc.rs:3-5`, `694-698`; `docs/PLAN-editor.md:893-894` |
| A file with its own `id:` | That id names its history if it's letters, digits, `-`, `_`; else its path does | `doc.rs:720-741`, `743-766` |
| Files pile doesn't know | Hidden entries (`.obsidian/`, `.trash/`), `node_modules`, `target` and `.gitignore`d files are left out of the sidebar, quick open, search and sync | `crates/pile-core/src/files.rs:1-2`, `8-22`, `97-106` |
| Non-Markdown text (`.canvas`, `.base`, JSON) | Opens as plain text, unstyled, editable; over 10 MB read-only | `crates/pile/src/pad.rs:77`, `1089-1099`, `2744` |
| Binary files (PDF, audio, video) | A card: name, size, "not text pile can edit", **Open in default app** | `pad.rs:2874-2901`; preview `crates/pile/src/quick_open.rs:1556-1593` |
| Text that isn't UTF-8 | Refused: "file is not UTF-8" | `doc.rs:260-262` |
| What sync carries | Markdown files only; not images, not other files, not deletes | `crates/pile-sync/src/lib.rs:446-449`, `2125-2130`; `docs/PLAN-sync.md:529-533` |
| What backup carries | Every regular file, hidden ones included (so `.obsidian/` too), except `.git`, `.DS_Store` | `crates/pile-core/src/backup.rs:14-18` |
| Obsidian's Vim file | `.obsidian.vimrc` in the pile folder is read for Insert-mode escapes | `crates/pile-vim/src/config.rs:22-23`, `138-139` |
| The rule | "pile never rewrites a file you didn't ask it to" | `docs/PLAN-stems.md:24` |

The earlier import was by hand: 614 day files renamed into `days/`, bytes unchanged (no frontmatter added; 27 of the
journal's 640 days have pile frontmatter, the ones made in pile), referenced images copied into `assets/` under their
own names (`Pasted image 2024….png`), wiki links left alone and found by name (counts from `~/Projects/journal`;
`docs/PLAN-roadmap.md:82`, `206`). That is the shape recommended below, made repeatable and honest about what it
skipped.

## 2. How Obsidian vaults vary

### 2.1 Where the settings are

A vault is a folder; its settings are JSON files in `.obsidian/`
([How Obsidian stores data](https://help.obsidian.md/data-storage)), and the folder's name can be changed per vault
("Override config folder", e.g. `.obsidian-work`; [Configuration folder](https://help.obsidian.md/configuration-folder)).
In the 1.14.5 bundle, a core plugin's settings are `<config>/<id>.json` and a community plugin's are
`<config>/plugins/<id>/data.json` (`app.js`: `getConfigFile`, `readPluginData`). The list of vaults on this Mac is in
`~/Library/Application Support/obsidian/obsidian.json` (`{"vaults": {<id>: {"path", "ts", "open"}}}`, read here), so
pile can offer "Second Brain" by name instead of making someone find
`~/Library/Mobile Documents/iCloud~md~obsidian/Documents/`.

| File | Keys that matter for import | Defaults (1.14.5 `app.js`) |
|---|---|---|
| `app.json` | `attachmentFolderPath`, `useMarkdownLinks`, `newLinkFormat`, `newFileLocation` / `newFileFolderPath`, `userIgnoreFilters` (Excluded files), `trashOption`, `strictLineBreaks` | `"/"`, `false`, `"shortest"`, `"root"` / `"/"`, `null`, `"system"` |
| `daily-notes.json` | `folder`, `format` (moment.js), `template` | format `YYYY-MM-DD`; empty folder means the new-note location |
| `core-plugins.json` | whether `daily-notes`, `templates`, `canvas`, `bases`, `zk-prefixer` are on | — |
| `templates.json` | `folder` | — |
| `types.json` | each property's type (`text`, `multitext`, `number`, `date`, `datetime`, `checkbox`, `tags`, `aliases`) | — |
| `community-plugins.json` | which plugins are on (`periodic-notes`, `journals`, `dataview`, `obsidian-excalidraw-plugin`, `templater-obsidian`, …) | — |
| `plugins/periodic-notes/data.json` | 0.0.17: `daily`/`weekly`/`monthly` each `{enabled, folder, format, template}`; 1.0 beta: `calendarSets` | see §4 |

`attachmentFolderPath` has four shapes (`app.js`, the setting's own reader): `"/"` vault root; `"."` or `"./"` the
note's own folder; `"./name"` a subfolder `name` next to the note; anything else a fixed folder
([Attachments](https://help.obsidian.md/attachments)). `newLinkFormat` is `shortest` (bare name when unique),
`relative` (`../x`), or `absolute` (path from the vault root, no leading `/`) (`app.js`, `fileToLinktext`).

Two real vaults side by side:

| | Sahil's "Second Brain" | [kepano/kepano-obsidian](https://github.com/kepano/kepano-obsidian) |
|---|---|---|
| Daily notes | `{"format": "MMM DD, YYYY", "folder": "Daily Notes", "template": "Daily Notes/Template"}` | `{"folder": "Daily", "template": "Templates/Daily Note Template"}` (no format: `YYYY-MM-DD`) |
| Attachments | `"Assets"` (a fixed folder) | `"Attachments"` |
| Links | wiki links (`useMarkdownLinks` unset), `shortest` | same |
| Other | `.base` files, a `.heic` and a `.mov` at the root, an empty `Journal/`, `.trash/` empty, `.smart-connections/` | `types.json` with 30+ typed properties; the daily template embeds `![[Daily.base]]` |

### 2.2 How often each feature appears (Sahil's vault, 1,559 notes, regex counts)

| Feature | Notes using it | Occurrences |
|---|---|---|
| Wiki links `[[…]]` | 841 | 2,717 (only 311 lead to a note that exists; the rest name notes never made, Obsidian's link-as-tag habit) |
| Links to daily notes by name (`[[Oct 01, 2024]]`) | — | 93 |
| `#tags` in text | 750 | 2,259 |
| Footnotes `[^…]` | 15 | 1,004 |
| Image embeds `![[x.png]]` | 60 | 94 (12 with a folder in the path, 11 with a size `\|300`) |
| Heading links `[[Note#Heading]]` / block links `#^id` | 8 / 3 | 12 / 4 |
| Frontmatter (all with `tags:`) | 11 | 11 |
| `%% comments %%` | 5 | 12 |
| Embeds of notes `![[Note]]` | 1 | 1 |
| Callouts, Dataview, inline fields `key::`, aliases, Templater | 0 | 0 |
| Same file name in two folders | 4 names | — |

Files: 1,559 `.md`, 96 `.png`, 2 `.jpeg`, 2 `.base`, 1 `.heic`, 1 `.mov`; 93 MB, 56 MB of it `Assets/`. A small,
link-heavy, daily-note vault; other people's lean harder on callouts, Dataview and Canvas, so the table in §5 covers
those too.

## 3. Open the vault in place, or copy it into a pile?

### 3.1 What happens today if you point pile at a vault

Setting `PILE_DIR` (or the `~/Pile` symlink) to the vault:

1. pile makes `days/`, `agent/skills/` and `.pile/` in it (`pile.rs:93-98`). Obsidian shows `days/` and `agent/`
   in its file list; `.pile/` (edit logs) is hidden from both.
2. Today's page is `days/2026-10-27.md` with `id` and `created` frontmatter (`page.rs:35-43`), which Obsidian shows
   as two properties. Obsidian's own daily note for today is `Daily Notes/Oct 27, 2026.md`. Two daily notes, two
   apps, neither knows the other's. pile's day stepping (`pile.rs:70-80`) sees none of the old days.
3. Every note opened in pile gets a history in `.pile/log/`; its file isn't touched until you type in it
   (`doc.rs:3-5`, `260-281`).
4. If Obsidian changes a note while it's open in pile and you then type in pile, pile saves its own text over
   Obsidian's change: `save` writes without looking at the disk (`doc.rs:493-510`) and nothing watches the file
   (`pad.rs:428`). A change made while the note is closed is folded in on the next open (`crates/pile-core/src/log.rs:737-742`).
   Obsidian's "Automatically update internal links" rewrites links in many files on a rename
   ([Internal links](https://help.obsidian.md/links)); each is such a change.
5. A picture dropped in pile goes to `assets/<hash>.png` as `![](../assets/…)`, not to Obsidian's attachment folder
   (`images.rs:3-6`); a note made with `[[` goes to `notes/` (`links.rs:26-27`). Obsidian reads both.
6. With sync on, the first sync opens **every** Markdown file in the vault to give it a history and uploads it
   (`crates/pile-sync/src/lib.rs:435-467`), for good (`cloudflare.rs:918-922`). Images don't go (`PLAN-sync.md:529-530`).
7. A vault in iCloud Drive puts `.pile/` (edit logs) in iCloud too. [INFERENCE] pile on the iPhone can't reach
   Obsidian's iCloud container except through the Files picker, so the phone wouldn't see this pile.

### 3.2 Recommendation: copy, and leave the vault alone

| | Open in place | Copy into a pile |
|---|---|---|
| Your vault | Gets pile's folders and frontmatter; two editors on the same files | Unchanged; still opens in Obsidian |
| Daily notes | Two systems side by side | One: the vault's days become pile's days |
| If something goes wrong | It went wrong in your vault | Delete the copy and try again |
| Keeps going in Obsidian afterwards | Yes, with the overwrite risk above | Only by importing again (§7.3) |
| Matches what was done by hand | No | Yes (`PLAN-roadmap.md:82`, `206`; `sync-release.md:459`) |

Copy is the v1. In-place is worth building only for someone who keeps using Obsidian beside pile, and it needs a
file watcher and a save that checks the disk first; the roadmap already plans the watcher for sync
(`docs/research/sync-release.md:430-433`).

## 4. Daily notes: from the settings, not by guessing

### 4.1 Which setting wins

The same order Obsidian's plugins use ([obsidian-daily-notes-interface `settings.ts`](https://github.com/liamcain/obsidian-daily-notes-interface/blob/main/src/settings.ts)):

1. **Periodic Notes**, if its `daily.enabled` is true: its `folder`, `format`, `template`. The version the plugin
   store installs is 0.0.17 ([manifest](https://github.com/liamcain/obsidian-periodic-notes/blob/main/manifest.json));
   the 1.0 beta on `main` keeps `calendarSets[].day` instead, and can also find a day from a `day:` frontmatter key
   ([`types.ts`](https://github.com/liamcain/obsidian-periodic-notes/blob/main/src/types.ts),
   [`cache.ts`](https://github.com/liamcain/obsidian-periodic-notes/blob/main/src/cache.ts)). Read both shapes.
2. **Journals** plugin: a note is a journal note because of its frontmatter, `journal: <name>` and `journal-date:`
   (renamable), not its path ([docs](https://github.com/srg-kostyrko/obsidian-journal/blob/main/docs/user/journals.md#frontmatter));
   a daily journal's notes are days by that date. [INFERENCE] its `data.json` shape isn't documented; read the
   frontmatter, not the settings.
3. **Core Daily notes**: `daily-notes.json`. Missing file or empty format means `YYYY-MM-DD`; empty folder means the
   new-note location (`app.js`, `getDailyNotePathBeforeAppLoads`). Read it even if the plugin is now off: it says how
   the old files were named.
4. **Nothing configured**: offer the files whose names are strict `YYYY-MM-DD` (what the plugin makes with no
   settings), grouped by folder, and ask. Otherwise there are no days to import; pile's days start today. Never make
   days from file creation dates.

### 4.2 How a file is matched

Exactly as Obsidian does (`app.js`, `getCurrentFileDateTimestamp`): the path relative to the daily folder, without
`.md`, parsed strictly (`moment(name, format, true)`). The path matters because a format can hold folders: the
plugin's own presets are `YYYY-MM-DD`, `YYYY.MM.DD`, `YYYY/MM/DD`, `YYYY/MM/YYYY-MM-DD` (`app.js`, the settings tab),
and its docs show `YYYY/MMMM/YYYY-MMM-DD` making `2023/January/2023-Jan-01`
([Daily notes](https://help.obsidian.md/plugins/daily-notes)). The `template` file is excluded by path even when it
sits in the daily folder, as Sahil's does.

pile needs a small reader for moment's format tokens (`YYYY`, `YY`, `M`, `MM`, `MMM`, `MMMM`, `D`, `DD`, `Do`, `ddd`,
`dddd`, `[literal]`, `/`); a format with anything else (weeks, hours) isn't a day format and is reported, not
guessed. Checked against Obsidian's own moment 2.30.1 on the real names: `MMM DD, YYYY` takes 612 of 615,
`YYYY/MM/YYYY-MM-DD` reads `2024/10/2024-10-01`, and Logseq's `MMM Do, YYYY` reads `Oct 1st, 2024`.

**Language.** `MMM` and `MMMM` are month names in Obsidian's interface language: `app.js` sets `moment.locale` from
it at startup, and that language is an app setting, not a vault one. A German vault's `Okt. 01, 2024` doesn't parse
as English. [INFERENCE] pile should try English, and when most names fail, try the other locales' month names and
show a sample to confirm.

### 4.3 The many-formats case

Formats change over the years (Sahil's two `MMM D, YYYY` files; Logseq's own docs graph has journals in both `.org`
and `.md`, [logseq/docs](https://github.com/logseq/docs/tree/master/journals)). The rule: **the configured format is
taken without asking; everything else is shown and asked about, in groups**.

1. Match with the configured format (§4.2).
2. For what's left in the daily folder, try a short list: the configured format with padding loosened (`D` for `DD`,
   `M` for `MM`), Obsidian's four presets, Periodic Notes' and Logseq's defaults (`yyyy_MM_dd`,
   [config.edn](https://github.com/logseq/logseq/blob/0.10.9/src/resources/templates/config.edn)). Show each group
   with examples: "2 notes look like days written differently: Nov 6, 2023 · Nov 8, 2023. Make them days too?"
3. A name two formats read as different dates (`01-02-2024`) is ambiguous: use the format that every other file in the
   group fits (one day above 12 settles it); if none settles it, leave the group as notes and say why.
4. Weekly, monthly, quarterly and yearly notes (`gggg-[W]ww`, `YYYY-MM`, `YYYY-[Q]Q`, `YYYY` by default,
   [constants.ts](https://github.com/liamcain/obsidian-periodic-notes/blob/main/src/constants.ts)) stay notes in their
   folder. pile has no week pages; they're reported by count.
5. **Two files for one date** (a format change, or a copied note): the one in the configured format becomes
   `days/2024-10-01.md`; the other becomes a stem beside it, `days/2024-10-01.<its name>.md`, the place pile already
   gives a note that belongs to a day (`PLAN-stems.md:12`). Nothing is merged into one file.
6. **A pile that already has that day** (today's page written in pile, or an earlier import): never overwrite; the
   vault's note becomes `days/<date>.obsidian.md` and is listed in the report.

### 4.4 Links to days that moved

Renaming `Daily Notes/Oct 01, 2024.md` to `days/2024-10-01.md` breaks 93 links in Sahil's vault unless pile finds
them. Two ways:

- **Rewrite the link target, keep what it shows** (recommended): `[[Oct 01, 2024]]` → `[[2024-10-01|Oct 01, 2024]]`,
  `[[Daily Notes/Oct 01, 2024#Tasks]]` → `[[2024-10-01#Tasks|Daily Notes/Oct 01, 2024#Tasks]]`, Markdown links
  re-pathed relative to the note. The text you read is unchanged in pile and in Obsidian; the link works anywhere,
  the iPhone included, with no settings. It's the only rewrite the import makes, it's one you asked for, and the
  report counts it.
- **Teach the resolver the vault's format** and leave links alone, as `links.rs:580-583` does for one format. That
  needs the format stored somewhere every device reads; `.pile/settings.json` is per device and doesn't sync
  (`crates/pile/src/settings.rs:1`, `109-119`; sync carries Markdown only, `lib.rs:446-449`), and a list of guessed
  formats misreads `01-02-2024`.

## 5. Case by case: what happens to my vault in pile

"Today" is what pile does now when it opens the file; "On import" is the recommendation. Lossy means something the
vault had that pile won't keep or show. In every case the vault itself is untouched.

| Case | Today in pile | On import | Lossy? | What you see |
|---|---|---|---|---|
| Daily notes (core plugin, any folder and format) | Ordinary notes; only `[[MMM DD, YYYY]]` links find `days/` (`links.rs:558-563`, `580-583`) | Matched by §4, renamed to `days/YYYY-MM-DD.md`, bytes kept; no frontmatter added | No | Your days in pile's day list and day stepping; old days look as they did |
| Nested day formats (`YYYY/MM/YYYY-MM-DD`) | Notes in year/month folders | Same as above; the emptied year/month folders aren't made | No | Same |
| Periodic Notes / Journals daily | Ordinary notes | Days, from their settings or frontmatter (§4.1) | No | Same |
| Weekly / monthly / quarterly / yearly notes | Notes | Copied as notes in their folder, counted | pile has no week view | Notes in quick open |
| No daily notes at all | — | Everything copied as notes; days start today | No | "No daily notes found" |
| Daily-note template (`{{date}}`, `{{title}}`) | A note showing `{{…}}` | Copied as a note, excluded from days, named in the report | pile has no templates | The template as text |
| Templates folder, Templater `<% %>` | Notes showing the code | Copied, counted | Not run | The template text |
| Attachments, vault root (`"/"`) | Found by name (`images.rs:208`) | Copied in place | No | Pictures show |
| Attachments, fixed folder (`"Assets"`) | Found from the root (`images.rs:200-201`) | Copied in place. [INFERENCE] On a case-insensitive disk `Assets/` and pile's `assets/` are one folder; names don't collide (pile's are hashes) | No | Pictures show |
| Attachments, same folder (`"./"`) or subfolder (`"./attachments"`) | Next to the note (`images.rs:203`) | Copied in place; for notes moved to `days/` the picture is found by name | Only if two pictures share a name: the report lists them | Pictures show |
| Wiki links `[[Note]]`, `[[Folder/Note]]`, `[[Note.md]]` | Followed: root, then by name (`links.rs:557-576`) | Kept | No; ASCII-only case folding (`links.rs:528`) misses `[[über]]` for `Über.md` | Links work |
| `useMarkdownLinks: true` | Followed next to the note, else by file name (`links.rs:536-556`) | Kept. Vault-absolute ones (`absolute` format, `Work/Plan.md` from `Daily/`) need the name fallback; add the root as a candidate, as images have | No | Links work |
| Links whose name fits two notes | `notes/` first, then shortest path (`links.rs:530-532`) | Kept; listed in the report (4 names in Sahil's vault) | Maybe the other note | A note, maybe not the one Obsidian picked |
| Heading links `[[Note#Heading]]`, block links `[[Note#^id]]` | Open the note at its top (`links.rs:400-401`) | Kept | Doesn't jump to the heading or block | The note |
| Display text `[[Note\|text]]`, aliases in frontmatter | Followed by the note's name; `[[` suggestions don't list aliases | Kept | Typing by alias | Links work; aliases visible in the frontmatter block |
| Image embeds `![[x.png\|300]]`, `\|300x200` | Shown at that size (`crates/pile-editor/src/image.rs:11-13`) | Kept | No | Pictures at their size |
| Embeds of notes `![[Note]]`, `![[Note#Heading]]` | Source text, not inlined, not followable (`links.rs:397-398`) | Kept, counted | Not inlined | `![[Note]]` as text |
| PDF, audio, video embeds (`![[a.pdf#page=3]]`, `![[memo.m4a]]`) | Source text; the file opens as a card with **Open in default app** (`pad.rs:2874-2901`) | Copied, counted; sync doesn't carry them yet | Not inline | Text, then the card |
| Callouts `> [!note]- Title` | A block quote whose first line reads `[!note]- Title` | Kept | Icon, colour, folding | A quote with a marker |
| Comments `%% … %%` | **Shown** | Kept; the report lists the notes that have them | Hiding | Text Obsidian hid; [INFERENCE] an HTML export (`PLAN-editor.md:910-913`) would include it |
| Tags `#tag`, `#a/b`, `tags:` | Plain text / frontmatter shown | Kept | Tag pane, nested tag search | `#tag` findable with search (⌘⇧F) |
| Properties, `types.json` | Frontmatter shown as a muted block, never rewritten (`PLAN-editor.md:893-894`; `doc.rs:3-5`) | Kept; `types.json` not copied | Property types and widgets | YAML at the top of the note |
| A note with its own `id:` (Unique note creator, templates, Dendron) | That id names its history (`doc.rs:720-726`); a second note with the same id is treated as a copy (`doc.rs:752-766`) | Kept | No | Nothing |
| [INFERENCE] `created:` typed `date` in `types.json` (kepano's) | — | Only notes pile makes carry `created: <date and time>` (`page.rs:21-29`), which Obsidian may then flag as not a date | No | Only if the pile is opened in Obsidian |
| Block ids `^abc` | Text at the line's end | Kept | No | `^abc` visible |
| Footnotes `[^1]`, `^[inline]` | Source text until footnotes land (`PLAN-editor.md:282`) | Kept | Rendering | `[^1]` as text |
| Math `$…$`, `$$…$$` | Drawn (`PLAN-editor.md:1273-1274`) | Kept | Edge cases (Typora's `$` rule) | Formulas |
| Highlights `==x==`, Highlightr `<mark>` | Drawn (`crates/pile-markdown/src/colour.rs:1-3`) | Kept | No | Highlights |
| Dataview ` ```dataview `, `dataviewjs`, inline `key:: value` ([docs](https://blacksmithgu.github.io/obsidian-dataview/annotation/add-metadata/)) | A code block; `key::` plain text | Kept, counted | Query results | The query, not its table |
| Bases `.base`, `![[x.base]]` ([Bases](https://help.obsidian.md/bases)) | `.base` opens as YAML text; the embed is text | Copied, counted | The view | Text |
| Canvas `.canvas` ([JSON Canvas](https://jsoncanvas.org/)) | Opens as JSON text, **editable** | Copied, counted | The board | JSON. [INFERENCE] read-only would be safer |
| Excalidraw `*.excalidraw.md` (Markdown with `## Text Elements` and a `## Drawing` block, [plugin constants](https://github.com/zsviczian/obsidian-excalidraw-plugin/blob/master/src/constants/constants.ts)) | A Markdown note: the words, then a long encoded drawing | Copied, counted | The drawing | Text; an auto-exported `.svg`/`.png` beside it would show if linked |
| Nested folders | Shown in the sidebar | Kept as they are, at the pile's root | No | Your folders |
| Folders named `days/`, `notes/`, `assets/`, `agent/`, `threads/` | Mixed with pile's | Copied in; files never overwritten; clashes reported | No | Your files beside pile's |
| `.obsidian/` | Hidden (`files.rs:20-22`) | Not copied (the vault keeps it); `.obsidian.vimrc` copied, since pile reads it (`crates/pile-vim/src/config.rs:138-139`) | Settings, plugins, themes | Nothing |
| `.trash/` ([Manage notes](https://help.obsidian.md/manage-notes)) | Hidden | Not copied, counted | No | Nothing |
| Excluded files (`userIgnoreFilters`) | Shown | Copied; [INFERENCE] offer to leave them out | No | — |
| `.gitignore`, `.git/` (obsidian-git) | gitignored notes hidden from pile and sync (`files.rs:97-106`) | Neither copied; every note visible | No | — |
| Symlinked folders ([Obsidian: "at your own risk"](https://help.obsidian.md/symlinks)) | Not followed (`files.rs:52-53`) | Skipped, listed | Their contents | Listed in the report |
| iCloud files not downloaded ("dataless") | [INFERENCE] reading one waits for the download | Found first; download or list (none in Sahil's vault today) | Only if skipped | A progress line |
| Non-UTF-8 text files | "file is not UTF-8" (`doc.rs:260-262`) | Copied, listed | Editing | The error when opened |

## 6. Other apps, briefly

**Logseq.** A file graph is a folder with `pages/`, `journals/`, `assets/` and `logseq/config.edn`
([Obsidian: Import from Logseq](https://help.obsidian.md/import/logseq)). Journals are named `yyyy_MM_dd.md` by
default, set by `:journal/file-name-format`, which "is not retroactive" so old graphs mix names; titles read
`MMM do, yyyy` (`Oct 1st, 2024`), which is how `[[…]]` links to days look; a page `a/b` is the file `a___b.md`
([config.edn](https://github.com/logseq/logseq/blob/0.10.9/src/resources/templates/config.edn)). The hard part is
that every page is an outline: every paragraph is a `- ` bullet, metadata are `key:: value` lines inside blocks, and
blocks are referenced by `((uuid))` with the uuid stored as `id:: …` in the target block
([Block Reference](https://github.com/logseq/docs/blob/master/pages/Block%20Reference.md),
[Properties](https://github.com/logseq/docs/blob/master/pages/Properties.md)). Keeping that as-is is lossless but reads
as one long list with stray `id::` lines; flattening it is what Obsidian's importer offers, and it can't be undone.
Queries, flashcards and whiteboards have no equivalent; Logseq's newer database graphs aren't files at all.

**Bear.** Bear 2 exports `.md`, TextBundle (Markdown with an `assets/` folder) and its own `.bearnote`, per note or
all at once; tags are `#tag`, `#nested/tag` and multi-word `#two words#`, the closing `#` being Bear's own syntax; a
tag export makes folders from nested tags ([export](https://bear.app/faq/export-your-notes/),
[tags](https://bear.app/faq/how-to-use-tags-in-bear/), [tag export](https://bear.app/faq/export-your-tags/)). The
hard parts: tags are Bear's only structure, so the folder a note lands in is a choice the user has to make; `#two
words#` reads as a heading-less `#two` elsewhere; dates live in the database, not the file, unless the backup format
is read (Obsidian's importer reads `.bear2bk`, [Import from Bear](https://help.obsidian.md/import/bear)).

**Apple Notes.** Since macOS 26 and iOS 26, File → Export as → Markdown, with images and attachments; on iOS one
note at a time ([Apple](https://support.apple.com/guide/notes/import-export-and-print-notes-not201900c07/mac),
[Bear's migration note](https://bear.app/faq/migrate-from-apple-notes/)). Before that there was no Markdown export;
Obsidian's importer reads the Notes database directly and skips locked notes
([Import from Apple Notes](https://help.obsidian.md/import/apple-notes)). The hard parts: no dates in the exported
files [INFERENCE: not checked on a real export], folders exported one at a time, scans and drawings as images or PDFs,
and nothing marks which notes were journal entries.

**Notion.** Export "Markdown & CSV": one `.md` per page, one `.csv` per database plus a `.md` per row, subpages in
nested folders, callouts as HTML ([Notion](https://www.notion.com/help/export-your-content)). File and folder names
carry a 32-character id (`Page 1a2b…`), and links point at those names
([importer's `notion-utils.ts`](https://github.com/obsidianmd/obsidian-importer/blob/master/src/formats/notion/notion-utils.ts)).
Obsidian's importer says to use the **HTML** export instead, because the Markdown export "omits important data"
([Import from Notion](https://help.obsidian.md/import/notion)). The hard parts: databases (properties, views,
relations) have no Markdown form, ids must be stripped from names and links together, and paths overflow on deep
trees.

**Day One.** The complete export is JSON: a zip with one `.json` per journal and optional `photos/`, `videos/`,
`audios/`, `pdfs/` folders; the Markdown export is one text file with no photos
([Day One](https://dayoneapp.com/guides/tips-and-tutorials/exporting-entries/)). Each entry has `creationDate` in UTC,
a `timeZone`, `tags`, and `text` whose images are `![](dayone-moment://<identifier>)`, matched to files named by
`md5` ([sample export](https://gist.github.com/extratone/2631adf503220a59b39ba1af5400f4be)). It's the closest
to pile (a journal of days), and the work is mechanical: an entry's day is its local date in its own time zone,
several entries on one day go into one day page in time order, `dayone-moment://` links become `assets/` paths, and
Day One's escaped Markdown (`\.`) is unescaped. Obsidian's importer doesn't do Day One.

## 7. What it looks like to the user

### 7.1 The flow (Mac)

**File → Import from Obsidian…** lists the vaults from `obsidian.json` and **Choose Folder…**. pile reads the vault
(nothing written) and shows:

> **Second Brain** · 1,559 notes, 102 other files (93 MB)
>
> - **612 days.** Your daily notes in "Daily Notes", named like "Oct 27, 2026", become pile days.
> - **2 more look like days**, written differently: Nov 6, 2023 · Nov 8, 2023. *Make them days too?*
> - "Daily Notes/Template" is your daily-note template. It comes in as a note.
> - **945 other notes**, the template among them, keep their folders: Literature (755), Work (74), …
>   *[a checkbox per top-level folder]*
> - **93 links** to your daily notes will point at the new day names. What they show doesn't change.
> - **Shown as plain text in pile:** 12 comments (`%% %%`) in 5 notes, which Obsidian hides; 2 Bases.
> - **Not brought:** Obsidian's settings and plugins, 0 notes in its trash.
> - **Pictures and other files** come along, but stay on this Mac: sync doesn't carry them yet.
> - **If sync is on**, these notes go to your bucket, encrypted, and can't be removed from it later.
>
> Your vault isn't changed. **Import**

### 7.2 The report

The import ends by writing a note, `notes/Imported from Obsidian 2026-10-27.md`: the source path, what was copied
where, the links rewritten, and every file listed under "needs a look" (ambiguous names, two notes for one day,
skipped symlinks, files that couldn't be read). It's a Markdown file like any other: searchable, synced, deletable.
[INFERENCE] It is also what a paid, hand-held setup would walk through with someone.

### 7.3 Importing again

v1 never overwrites a file in the pile. Running it again copies what's new and lists what differs ("31 notes changed
in Obsidian since they were imported; the pile's copies were kept"). Merging those changes in is deferred; pile's
history already merges two texts of one document line by line when they start from different bases
(`PLAN-sync.md:91-96`, `118-119`), which is the piece that would make it possible.

## 8. Fixtures to test against

| Fixture | Why |
|---|---|
| Sahil's "Second Brain" (private, iCloud) and `~/Projects/journal` (the hand import) | The real case: `MMM DD, YYYY` plus 2 odd names, the template in the daily folder, `Assets/`, 93 day links, 4 duplicate names; the hand import is the expected output for the days |
| [kepano/kepano-obsidian](https://github.com/kepano/kepano-obsidian) | No `format` (the default), `Attachments/`, `types.json`, Bases embedded in the daily template |
| [obsidianmd/obsidian-help](https://github.com/obsidianmd/obsidian-help) (179 English notes, more languages) | Callouts, `%%`, `![[x.png#icon\|300]]`, `#^block` embeds, heading links, aliases, footnotes; non-English folder and note names |
| Obsidian's Sandbox vault (31 notes, `sandbox/` in the app's `obsidian.asar`) | One note per syntax, from Obsidian itself |
| [zoni/obsidian-export `tests/testdata`](https://github.com/zoni/obsidian-export/tree/main/tests/testdata) (Rust) | Embeds, partial embeds, recursion, notes in subfolders, wiki-link trimming, with expected outputs |
| [obsidianmd/jsoncanvas `sample.canvas`](https://github.com/obsidianmd/jsoncanvas) | A real `.canvas` |
| [liamcain/obsidian-daily-notes-interface `src/__tests__`](https://github.com/liamcain/obsidian-daily-notes-interface/tree/main/src/__tests__) | Daily, weekly, monthly, quarterly, yearly format cases |
| [logseq/docs](https://github.com/logseq/docs) (16 `.org` + 75 `.md` journals, 243 pages) | Mixed journal formats, `yyyy_MM_dd`, `id::`, `((uuid))`, `a___b` names |
| [obsidianmd/obsidian-importer `tests/`](https://github.com/obsidianmd/obsidian-importer/tree/master/tests) | Bear (`.bear2bk`), Apple Notes, Logseq, Notion, Apple Journal fixtures with expected output |
| [Day One sample JSON](https://gist.github.com/extratone/2631adf503220a59b39ba1af5400f4be) | `dayone-moment://`, `md5`-named photos, time zones |

Hand-made cases on top: a vault with `.obsidian-work` as its config folder; a German-language vault (`Okt.`); a
format with folders (`YYYY/MM/YYYY-MM-DD`); two daily notes for one date; `attachmentFolderPath: "./attachments"`
with two `image.png`s; a pile that already has today's page; an evicted iCloud file; a symlinked folder.

## 9. Recommended v1, and what's deferred

**v1: Import from Obsidian on the Mac**

1. Find vaults (`obsidian.json`, or a chosen folder with `.obsidian*/`), read their settings (§2.1).
2. Days from settings in the order of §4.1, matched the way Obsidian matches (§4.2), the leftovers grouped and asked
   about (§4.3); two notes for one day as a stem; never overwrite an existing day.
3. Copy everything else verbatim, folders kept, at the pile's root, with a checkbox per top-level folder; never
   overwrite; skip `.obsidian/` (but bring `.obsidian.vimrc`), `.trash/`, `.git/`, symlinks; download or list evicted
   iCloud files. [INFERENCE] APFS clones (`clonefile`) make the copy cost no disk until a file changes, which matters on
   a full disk.
4. Rewrite links to renamed days, keeping their visible text (§4.4). No other rewriting: no frontmatter added, no
   wiki links converted, no callouts or comments changed.
5. The summary screen (§7.1) and the report note (§7.2), including the sync warning.
6. Small reading fixes that make imported notes behave: Markdown links tried from the pile's root as well
   (`links.rs:536-556`, as `images.rs:198-204` does); `![[note]]` and `![[file.pdf]]` followable with `gd`/⌘-click;
   Unicode case folding in name lookup (`links.rs:528`); `.canvas` and `.base` opened read-only.

**Deferred**

- Opening a vault in place (needs a file watcher and a save that checks the disk, §3.1).
- Importing again with merging (§7.3).
- Rendering callouts, hiding `%%` comments, tags as tags, heading and block links that jump, note embeds inlined,
  footnotes (already planned, `PLAN-editor.md:282`).
- Canvas, Excalidraw, Bases, Dataview: shown as text; a later step could turn a canvas's text cards into a note.
- Locale detection beyond English month names (§4.2), unless the first outside user needs it.
- Attachments syncing (`PLAN-sync.md:529-530`): imported pictures stay on the Mac until then.
- iPhone import.
- Other apps, in this order for a journal: Day One (days already), Logseq (journals, outline left as-is), Apple Notes
  and Bear (Markdown exports, so mostly the Obsidian path minus days), Notion (HTML export, databases; the most work).
- Removing the hard-coded `%b %d, %Y` day links (`links.rs:580-583`) once Sahil's journal has been re-imported or its
  93 links rewritten.

## 10. Questions for Sahil

1. Copy as the only v1 mode, in-place later: agreed?
2. Rewrite links to renamed days (keeping their text), or leave every byte and teach the resolver?
3. Vault folders at the pile's root beside `days/` and `notes/`, or under one folder named after the vault?
   (Root keeps vault-absolute links working without any change; a folder keeps the pile tidy.)
4. Should the rest of your vault come in now (`sync-release.md:625-626`), and without `Literature/`?
5. Is the import part of the hand-held setup you'd charge for, and if so, is the report note the thing you'd walk
   through with someone?
