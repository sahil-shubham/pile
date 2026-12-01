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
7. **Opinionated defaults, no walls** (Sahil, 2026-10-31: after years of trying journaling setups). pile chooses for
   you (the day page as the spine, what's offered first, what's quiet), but what you deliberately ask for works:
   a default steers, a refusal is only for what would lose or leak something you didn't choose. "Day pages aren't
   shared" was a wall, and is gone.

### Why the core first (unchanged from rev 4)

Every earlier attempt spent its attention on breadth before the core felt right: pile.quest (an agent co-editing the
same note, readers, a Python/Node runtime), liminal (sidebar, settings and embeddings while typography stayed
"deferred"), and this plan's rev 1–3 (everything designed before a page was written). What you actually did for years
was write daily notes (436 in your Obsidian vault) and open loose files. The core is still
that, now with reading and the agent in it.

---

## Status (2026-10-18)

| | What | Where |
|---|---|---|
| **Built** | Write, for day pages: today's page (`days/YYYY-MM-DD.md`), the write-ahead edit log and `pile history`, atomic saves on a per-page writer thread (silent; only a failure shows), each line's age from the log when the page is still, title bar, style system, styled-source markdown with list/quote/task continuation, wrapped items hanging under their text and indent guides that end with the list; one monospaced font from the installed ones (Iosevka, else Menlo) in a column that widens with the window; Vim keys (pile → Vim Keys) with a solid block caret, leader keys and one undo per change | `crates/pile-core`, `crates/pile`; `PLAN-v0-core-flows.md` §4–5, `PLAN-v0-edit-log.md` |
| **Built** | Images: dropped or pasted images copied into `assets/` by content and linked; `![](…)` and Obsidian `![[…]]` found next to the note, from the root, or by name; shown under the caret's line | `PLAN-v0-core-flows.md` §4.4 |
| **Built** | Snapshots to a folder you pick (pile → Backup Folder…): content-addressed, write-once, hourly / new day / quit; `pile snapshots`, `pile backup`, `pile restore` | `PLAN-v0-core-flows.md` "Snapshots" |
| **Built** | Open and find: Finder / Dock / `pile`, `pile .`, `pile path[:line]` / ⌘O, a window per folder, a note in a new window (⌘↩ in the picker, Vim `gD`, ⌘⇧-click) with one writer per file (a file already on screen brings its window forward), sidebar (files, outline), back/forward, day stepping; the picker: files (⌘P, `Space Space`) and text search (⌘⇧F, `Space /`) with a preview beside the list that shows images as images; history follows a moved file and survives moving the whole pile; saving never rewrites frontmatter; `pile.app` reinstalled after every commit | `PLAN-v0-core-flows.md` §3, §6–7 |
| **Built** | Threads (T1–T3): ⌘L opens a card under the line with a thread note in `threads/`; the note is the conversation, ⌘↩ sends it, the answer streams into it as the agent's (your caret and undo untouched); threads sit on their text (a highlighter mark in their own amber and a dot), follow your edits, open with ⌘L on them, and are listed in the sidebar's Threads tab; the card grows with its note and keeps two rows to write in; bars show who wrote each line. Read-only agent, OpenRouter pinned to zero retention, raw traffic in `.pile/threads/`, its character from `agent/SOUL.md`; it writes only its answers and `agent/feedback.md`. The Ask panel is gone | `crates/pile-agent`, `PLAN-threads.md` |
| **Built** | Perf from day one (launch marks, `pile perf`, `scripts/bench.sh --pile/--open`); 2026-10-13 on the journal: 262 ms to typing, ~50 MB at rest, memory traced by kind | `SPIKES.md` |
| **Built** | Links: `[[` lists notes as you type (`[[.work` stems of this page, `[[Name` any note) and offers **New note …**, which makes the page and writes a Markdown link; `gd` / ⌘-click follow Markdown, wiki and Obsidian day links, and web addresses (bare ones too) in the browser | `PLAN-stems.md` S1–S2 |
| **Built** | pile on the iPhone (beta, your iPhone 13 and the simulator): today's page on GPUI through `gpui-mobile`, the keyboard, a swipe from the left edge for the panel (files, outline, threads), pull down for the picker; 113 ms from the process starting to typing, keystroke p99 12 ms, 43 MB at rest. No sync yet | `crates/pile-ios`, `scripts/ios.sh`, `SPIKES.md` "iPhone baseline" |
| **Built** | Import from Obsidian (File → Import from Obsidian…, `pile import obsidian <vault> [<pile>] [--dry-run]`): the vault copied into this pile or a new one and never written; daily notes found from its own settings (Daily notes or Periodic Notes, any folder and moment format) become `days/YYYY-MM-DD.md`, everything else keeps its folders; only links to renamed days change, keeping their words; each page's history starts as imported; a summary before and a report note after | `crates/pile-import`, `research/import-obsidian.md` §9 |
| **Built** | Send Feedback (Help → Send Feedback…; Settings → Send Feedback… on the iPhone), keeping "no telemetry": what you write, and only if ticked a screenshot of the window and diagnostics (version and commit, system, device, recent parser faults and crash reports, the end of pile's own log, now kept in `~/Library/Logs/pile/`), shown in full before anything goes; never a page's text, note names only if ticked. It becomes an email to Sahil in your own mail app (the share sheet on the iPhone); pile sends nothing itself | `crates/pile/src/feedback.rs`, `research/sync-release.md` §5.7 |
| **In use** | Your journal: 614 Obsidian days copied into `~/Projects/journal` (`~/Pile` links to it), written in daily | — |
| **Decided, next** | **Sync**: write offline on every device, merged by our own Eg-walker over pile's log (`pile-merge`), per-writer logs, R2 as a write-once carrier; checked against diamond-types and a slow reference. Starts with Sync 0 (the oracles and test harness) | `PLAN-sync.md` |
| **Decided, next** | **pile-editor**, the Typora-model editor (E0–E8, revised 2026-10-23): un-parked because tables and highlight markers hurt reading. pile switches over (E5) before tables (E6), and today's look stays as source mode; compatibility with other Markdown tools is an invariant (I11); no preview pane, export reviewed as the HTML or PDF it is (D27); mermaid blocks shown as the diagram, source above it while the caret is in it (D28, renderer decided later) | `PLAN-editor.md` |
| **Researched** | **Threads**: own view, diff of a thread's changes, queued comments, where agent writes land, anchoring, attribution; decisions pending | `research/threads.md` → `PLAN-threads.md` |
| **Researched** | Views and extensibility: the day page as a file inside a view; query blocks and agent sections; triggers and their guards | `research/extensibility.md` |
| **Not started** | Agent platform: hosting external agents over ACP, skills, MCP, sandbox (network off by default) | `PLAN-v0-agent-platform.md` (to be revised after threads) |

## Backlog (2026-10-16, reordered 2026-10-18): buckets by outcome

Sorted by where it gets pile, not by effort. Daily use still decides: whatever annoys you goes in
`agent/feedback.md`, and that list reorders these. The triage of the feedback up to 2026-10-16, with root causes, is
the source of most items below.

**Now (2026-10-18): sync, then R2, then the iPhone syncing** (`PLAN-sync.md`, Sync 0–6). These are the big
milestones and come first; thread work waits and must not shape them. The overwrite bug in bucket 1 is fixed by
Sync 4, with the same merge.

**Done 2026-10-16 (first priorities):** opening a note in a new window (Vim `gD`, ⌘⇧-click, ⌘↩ in the picker),
with one writer per file; images and binary files in the picker's preview; the thread card sized by its note (no
flicker, no scrolling while it grows, room to write under the caret); thread marks as a highlighter fill; dots for
text scrolled away no longer sit on the top line.

**Done 2026-10-20 (user-first review):** a Finder copy of a page gets its own history instead of overwriting the
original; pages that started different on two devices merge line by line, each shared line once; a damaged log line
keeps the history before it, and one device's broken history no longer stops the rest merging; page history in the
app (⌘⇧H: moments, preview, restore as an undoable edit), which the crash and outside-change notices point to; the
day page moves on after midnight at the first pause; menus with every command and Help → Keyboard Shortcuts; ⌘N,
Rename, Move to Trash; text size (⌘= / ⌘- / ⌘0).

1. **Nothing I write is ever lost.** Autosave overwrites a change another app made to an open file (only reopening
   notices it): fixed by `PLAN-sync.md` Sync 4 (detect, swap the file in, merge). A failed log append leaves the page ahead of the log
   (`Doc::update`): commit the page only after the record. Sync parent directories of new log segments and the
   pile id. Backups: verify objects a manifest names instead of trusting the last manifest, hash every file instead
   of trusting size and mtime, restore into a staging folder. **Encrypted backups to R2** (below).
2. **Pile is mine to set up and understand.** ~~Settings~~ (built 2026-10-18, `settings_page.rs`): one view, its own
   window on the Mac (⌘, or pile → Settings…), a sheet on the iPhone (Settings at the bottom of the panel). Sync
   (join with another device's link, or start with an R2 bucket's details, checked by a test write; then where it
   syncs, the last sync (with what it couldn't do, until a sync goes through clean), Sync now, the devices on the
   bucket with Add a device and Remove on a bucket pile made with Cloudflare (Copy link on one entered by hand),
   Disconnect), agent (any OpenRouter model id, flagged as you type when no zero-retention provider with tools runs
   it; the key kept in the keychain, now on the iPhone too, and reported saved or removed only once the keychain has
   done it; remove it), and on the Mac the editor (Vim keys) and backup (folder, last backup, Back Up Now). Still to
   come in Settings: a
   model on this Mac or a custom endpoint, testing the connection, sharing, your highlight colour (with
   `==highlights==`). Built-in help the agent reads (a `pile` skill compiled
   into the app, checked against the key bindings). The feedback tool: one entry per remark, no doubled "said
   while in".
3. **My notes leave only when I say so.** Check secret-file rules before a thread is sent, not only in tools; deny
   list case-insensitive; endpoint URLs parsed and normalised so the zero-retention block can't be skipped by
   spelling; `note_feedback` refuses links out of the pile; decide how long raw model traffic stays in
   `.pile/threads/` (it is backed up with everything else).
4. **A beautiful reading surface.** Blockquotes with a bar and quieter text; `==highlights==` in a colour you
   choose (never the thread amber); shared notes as static HTML (below).
5. **Talking to the agent is calm.** Whether an answer is still coming when its card is closed (the dot, the Threads
   tab, the title bar), and ⌘↩ while it answers (today it does nothing); all threads, not only this page's; putting
   an answer into the page; Esc mentioned while answering. ~~An answer that hit the step limit ending in "stopped
   after 15 steps"~~ (done 2026-10-20: after 15 rounds of tools the model is told to answer with what it found; only
   if it still asks for tools does the thread say it was still looking).
6. **Keyboard flow never breaks.** The caret back when you return to the app (Vim Normal shows none when the
   editor lost focus); a pasted link keeping its URL (GPUI reads only plain text from the pasteboard);
   ~~a bare `https://…` styled and followed as a link~~ (done 2026-10-17); ~~⌘N / `Space n` for a new note and
   opening a note as it's made~~ (done 2026-10-20); ~~notices that never went away~~ (done 2026-10-20: what was done
   goes after 4 s or when you type, what failed stays until you type, what's true of the page stays with it); ~~Vim's
   Visual mode leaving the view behind when selecting downwards~~ (done 2026-10-20); ~~the image preview taking the
   line's first image~~ (done 2026-10-20: the one the caret is on or nearest).
7. **The day is the spine** (`PLAN-stems.md`). `gp` to the parent, the note's connections and backlinks, a Days
   view, dimmer missing links, stemming a selection.
8. **Pile in my pocket.** iOS on `gpui-pre-mobile` (below). ~~Getting around by finger~~ (done 2026-10-17): a
   swipe from the left edge brings the sidebar out as a panel over the page, pulling the page down from its top
   opens the picker with the keyboard up, and the keyboard's Return continues lists and quotes (`pile::touch`).
   The same pile on the phone and the Mac is `PLAN-sync.md`.
9. **Builds I can trust.** ~~Install from the commit, not the working tree~~ (done 2026-10-17); releases from
   GitHub Actions now the repo is public (decided 2026-12-01, replacing "from this Mac, no CI runners" of
   2026-10-18): `ci.yml` on every push, `release.yml` on a `v*` tag builds the universal Mac app, signs, notarizes,
   publishes to pile.quest and moves `latest.json` last (`docs/RELEASING.md`); the iPhone build to TestFlight
   (an App Store Connect API key) is next; tests that wait for a state instead of
   fixed seconds; opening documents and dropped images off the UI thread; the picker reading only the first line
   of each day page.

**Backups and sharing on Cloudflare R2** (decided 2026-10-16). The domain `pile.quest` is on Cloudflare and there is
a paid Apple developer account.
- Connect Cloudflare with pile's own OAuth client (PKCE, a loopback redirect; `pile.quest` verifies it if it is
  ever made public). Wrangler shows the calls (`r2 bucket create`, `dev-url`, `domain add`, `lock`) but can't mint
  the S3 credentials R2 needs, and needs Node, so pile makes the same REST calls itself: the account, a backup
  bucket and a share bucket, a token scoped to each bucket (S3 key = token id, secret = SHA-256 of its value), kept
  in the Keychain. Enabling R2 once (it asks for a card) is the one step left to you.
- Backups: the existing write-once snapshot format behind a `Store` trait (folder or S3), encrypted on the Mac
  (XChaCha20-Poly1305, names a keyed BLAKE3 hash), `If-None-Match: *` for write-once, objects before the manifest,
  a recovery phrase. `rusty-s3` signs, the `ureq` already in `pile-agent` sends. Sync uses the same bucket, format and
  encryption: each writer's closed log chunks, write-once under its own prefix (`PLAN-sync.md`).
- Sharing: a note rendered on the Mac to one static HTML page (CSS inline, no JavaScript, dark mode, images beside
  it, metadata stripped), in its own public bucket on a `pile.quest` subdomain under an unguessable path; published
  and updated only when you say, unshared by deleting it; links to notes you haven't shared become plain text.
  *Built 2026-10-30 (`research/sharing.md`): served by the pile's own server at `<server>/p/<id>/` (the bucket
  stays private; a custom domain later), a folder in `.pile/shares/` before there is one; File → Share…, linked
  notes offered unticked, `noindex` unless chosen, Settings → Shared.*

**iOS** (decided 2026-10-16): GPUI on `longbridge/gpui-mobile` (`gpui-pre-mobile`, iOS through wgpu/Metal, which
pins `gpui-pre =0.3.9`). gpui-kit is on 0.7.3, the release on that snapshot (moved from 0.7.1 on 2026-10-16, every
vendored patch re-applied). Zed's own
`gpui_ios` (merged 2026-10-14) is the likely later home; only the iOS app crate names the backend. The app splits
into `pile-ui` (the page, sidebar, picker, Vim, styling, threads, settings), `pile-mac` (windows, routes, menus,
CLI) and `pile-ios`; `pile-core`'s macOS-only sync and rename paths widen to iOS. First the pile lives in the app's
own folder; the Mac and the phone share it through `PLAN-sync.md` (each writer its own logs, merged on arrival). The
app's bundle id is `quest.pile` (`pile.quest` reversed, as the Mac app); it becomes permanent with the first
TestFlight upload.

*Spike, 2026-10-17:* the whole `pile` crate builds for iOS unchanged (libc held at 0.2.189: 0.2.190 broke
`backtrace` there). `crates/pile-ios` registers today's page with `gpui-mobile` (pinned to `c24a130`, with its
`camera` and `video_player` features, without which it doesn't build) and `scripts/ios.sh` runs it. On the iPhone 17
simulator the page opens and draws as on the Mac: headings, lists hanging under their text, indent guides, tasks,
code, links. The iOS 27 SDK requires the scene lifecycle and gpui-mobile makes its own window without one, so
GPUI runs embedded in a view controller the app's scene owns (`crates/pile-ios/ios/main.m`). *2026-10-17:* on the
iPhone 13, typing works (a tap brings up the keyboard: patches to gpui-base and gpui-mobile, `vendor/README.md`),
the page runs edge to edge, and it meets the Mac's budgets (`SPIKES.md` "iPhone baseline").

**Also open (from before)**
- Pile chooses the journal folder (pile → Journal Folder…, kept in `~/Library/Application Support/pile/`), then the
  `~/Pile` link goes.
- Vim: `.` after Visual changes; registers and marks; `G`/`o` on a file's final line break.
- Picker: day pages as dates; searching the whole pile from a window opened on one file.
- Snapshots: logs are stored whole and copied again when they grow; old snapshots are never thinned.
- Agent beyond threads (proposals, queued comments, skills, memory) and the agent platform (ACP, MCP, the
  sandbox), as before.

**Known and accepted for now**
- Text from before pile first opened a file has no age. Ages are per line, not per word.
- Under the block caret the letter is redrawn in the body font (all one family now, so it matches).
- Notes added in Obsidian after an import come in by importing again, which brings what's new and never changes what's in the pile; changes to notes already imported aren't merged in.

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
| Stack | Rust + GPUI via `gpui-kit =0.7.3` (gpui-base), patched in `vendor/` | Native, small, fast; we own the look (`research/gpui-base.md`, `vendor/README.md`) |
| Editor | **pile-editor**, our own Typora-model editor, as `pile-markdown` (no GPUI) + `pile-editor`, MIT OR Apache-2.0, published from this repo. Until E5, the gpui-base `Editor` | Nothing in Rust does live preview without rewriting the file (`research/block-editor.md`, `PLAN-editor.md`) |
| Rendering | Typora model: markers hidden except in the span the caret touches, `#`, bullets and `>` never shown (a margin badge for a focused h3–h6); headings sized; tables as grids; code as cards; mermaid as the diagram, its source above it while the caret is in it; pile's own frontmatter folded; source mode shows the raw Markdown as pile does today | `research/typora.md`, `PLAN-editor.md` D10, D18, D26, D28 |
| The document | The file's bytes; changes only through recorded changes; untouched bytes never change | `PLAN-editor.md` I1 |
| Parsing | pulldown-cmark, vendored at a reviewed upstream commit, as a window parser; never crashes the editor (fuzzed, panic-free ingest, contained) | `PLAN-editor.md` D7, D23 |
| Threads | **Own view, with the diff of what the thread changed; select anything and type to queue a comment; send queued comments together** (decided 2026-10-12, Delta's model) | `research/delta.md` §3; details in `research/threads.md` |
| Agent writes | Any file, any format, in the thread's sandboxed workspace; what changed in your files reaches them through pile (diff in the thread, applied through the editor for text, as whole-file changes otherwise): undoable, logged, attributed. Default (proposal or live) is decided in the threads plan | `research/threads.md` §2 |
| Agent | **Full freedom inside the sandbox:** shell, scripts in any language, package managers, MCP, subagents; the web and APIs only on hosts you grant the thread (network off by default, see Sandbox). pile hosts an existing agent over ACP for this (fx and pi both qualify; the default is open); pile's own read-only loop (built, Ask) stays for quick questions | Decided 2026-10-12 ("the agent should have the freedom it can get"); `research/agent-extensibility.md` §4 |
| Privacy | OpenRouter pinned to zero-retention endpoints (`provider.zdr` per request, or a guardrail on the key for agents that can't send it), or a local model; key in the keychain | `PLAN-v0-ask.md` §4; [OpenRouter ZDR](https://openrouter.ai/docs/guides/features/zdr) |
| Extensibility | Files and conventions; skills (instructions plus `scripts/`, which run in the sandbox; commands are user-invocable skills); MCP; ACP agents; views (query blocks render-only, agent sections written by explicit, logged edits); triggers with guards and per-device trust. Code plugins in pile itself deferred | `research/extensibility.md` §3, §5 |
| Day page | **A file inside a view:** `days/YYYY-MM-DD.md` holds what you and explicit actions wrote; "Today" renders it with computed sections from one view definition | `research/extensibility.md` §1 |
| Edit log | Write-ahead, append-only, checksummed, op-based with snapshots; fed by the editor's changes, not a diff. From sync's log v2: one folder per writer and parents on every edit | `PLAN-v0-edit-log.md`, `PLAN-editor.md`, `PLAN-sync.md` |
| Sync | **Offline-first**: every device writes locally; edits merge when they arrive, by our own Eg-walker (`pile-merge`, also built for WebAssembly) over pile's log; earlier edit first at the same spot; R2 as a write-once carrier, encrypted on the device; checked against diamond-types 1.0 and a slow reference (decided 2026-10-18) | `PLAN-sync.md` |
| iOS | GPUI through `gpui-mobile` (vendored and patched), bundle id `quest.pile` | This file, "iOS"; `vendor/README.md` |
| Releases | GitHub Actions: `ci.yml` per push, `release.yml` per `v*` tag, published to pile.quest with an in-app updater (decided 2026-12-01) | Backlog bucket 9; `docs/RELEASING.md` |
| Upstream | Patches stay vendored with their reasons in `vendor/README.md`; sending them upstream isn't a priority (decided 2026-10-18) | `vendor/README.md` |
| Saving | Autosave, atomic, lossless, on a writer thread per open file; typing never waits on the disk | `PLAN-v0-core-flows.md` §5 |
| Window model | Typora's: a window shows one document; files outside `~/Pile` open in a window for their folder | `PLAN-v0-core-flows.md` §3 |
| Sandbox | Generous inside, firm at the edges: each thread's agent runs under a Seatbelt profile whose only writable folders are its workspace and scratch space; **network off by default** (decided 2026-10-12): an agent that reads your notes and can reach the network can send them anywhere, and a model provider's zero retention doesn't cover that. A thread gets network only when you grant it, per thread, as an allowlist of hosts through pile's proxy; secrets (keychain, `~/.ssh`, cloud credentials, other apps' data) unreadable; fail closed; skill and trigger declarations live where no sandboxed process can write | `research/sandboxing.md`, `research/extensibility/architectures.md` §6 |
| Word motion | Each platform's own segmenter (macOS `CFStringTokenizer`, ICU on Windows, ICU4X on Linux), UAX #29 by default | `PLAN-editor.md` D14 |
| Code highlighting | A host `Highlighter` over nine classes; pile's choice measured on your fences in E6 (syntect, tree-sitter, a CPU port of gpu-lexer) | `PLAN-editor.md` D17 |
| Caret | Steady, thin 2 px; in Vim's Normal mode a solid block pile paints over the character, styled as the page styles it | `PLAN-v0-core-flows.md` §4.3 |
| Testing | Whole user flows through the real window, checked to fail when the behaviour breaks; fuzzing and property tests in the editor crates | `PLAN-editor.md` D20 |
| Perf | Measured on the real input path; budgets are tripwires; baseline in `SPIKES.md` | `research/benchmarking.md` |
| Platform | macOS arm64 first, iOS in beta; nothing in pile-markdown or pile-merge is platform-specific | |

---

## Not now

| Parked | Where the thinking lives | Comes back |
|---|---|---|
| Math and diagrams in the editor | `PLAN-editor.md` (Scope: Out) | After pile-editor 0.1 |
| Code plugins (WebAssembly) | `research/extensibility.md` §3 | Only if files, skills and views can't do something real |
| Rich paste, spell check, multi-cursor UI | `PLAN-editor.md` (Scope: Out) | Each with its own plan (Vim keys are built: `PLAN-v0-core-flows.md` §4.3) |
| Capture from other apps (append to today from the phone, the launcher, other agents) | `research/extensibility.md` §2, §4 (the inbound door) | With the agent platform, through the editor |
| Command bar, global summon, tray | `archive/PLAN-shell-and-editor.md` §4.5 | When the agent needs it |
| Linux, Windows | `archive/PLAN-roadmap-rev3.md` | After the core (the release pipeline is no longer parked: bucket 9) |

---

## Open questions

- **Sync** (`PLAN-sync.md`, Open questions): how a review mark looks and resolves; joining a day page created on two
  devices without rewriting frontmatter; the recovery phrase; a writer per thread.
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
