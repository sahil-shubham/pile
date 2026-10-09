# pile v0: the two core flows, specified to the detail

Status: **Plan, rev 2 (2026-10-08), for discussion.** Child of `PLAN-roadmap.md` rev 4. Rev 2 settles the day
boundary (midnight, local), drops ⌘N (today's pile is the one place you write), keeps body-sized headings, and
moves the edit log into its own spec, `PLAN-v0-edit-log.md`. §11 lists what's still open.

The bar: someone who has used Typora, iA Writer and Obsidian should open pile, write for a week, and find nothing
they'd change. Every flow, key and edge case has to meet it.

---

## 1. The pile folder

```
~/Pile/
  days/2026-10-08.md            today's page (one file per day, created on the first keystroke)
  agent/SOUL.md                 the agent's character: a file you edit (live in a later step)
  agent/skills/<name>/SKILL.md  a skill, plus anything it needs: references/*.md, *.json, scripts/*
  .pile/                        app-private: window state, cursor positions, the edit log (PLAN-v0-edit-log.md)
```

- That's the whole layout. pile creates `days/` and `agent/`, and you can add anything else anywhere; ⌘P and the
  sidebar show it all.
- No titles, no folders to choose, no "new note": **today's pile is the one place you write.** It works like an
  endless canvas:
  - The page never ends. There's always half a window of empty space below the last line.
  - Clicking anywhere in that space puts the caret at the end.
  - Whatever you're thinking goes on the pile; sorting it out is the agent's job later (roadmap step 2).

## 2. Pages and time metadata

### 2.1 Continuous page *and* time metadata

These don't conflict. The page is continuous (pile never inserts anything into your writing), and the time
metadata lives in the page's **frontmatter**, which is where Dendron put it in your `vault` repo:

```yaml
---
id: 5bd1c21e-ef52-4c68-bf86-90b159d1d029
title: Money
desc: ''
updated: 1618233460770
created: 1618233460770
---
```

pile's version, for every page pile creates:

```yaml
---
id: 01J9ZK3Q6V8M2T4N7R1B5C0D9E
created: 2026-10-08T09:14:03+05:30
updated: 2026-10-08T14:32:51+05:30
---
```

### 2.2 What's different from Dendron, and why

| Choice | Why |
|---|---|
| `id` is a ULID, written once and never changed | Survives renames and moves; the agent's links (roadmap step 2) point at ids, not paths. Sorts by time |
| ISO 8601 with UTC offset instead of epoch ms | Readable in any editor, honest about time zone. Dendron's epoch ms are still read |
| `updated` changes only when the **body** changes, in the same atomic write | Opening, scrolling or a save without changes never touches the file (Dendron bumped on save, which made noisy diffs) |
| No `title` / `desc` | Naming is the chore we're removing; the first line is the title wherever one is needed |
| **Files pile didn't create are never given frontmatter** | A one-off `README.md`, a skill's JSON or a script stays byte-for-byte yours. Their created/updated come from the filesystem (birth time / mtime) |
| Shown as one quiet line, not as YAML | The frontmatter block is folded and dimmed in the styled view ("Thu 8 Oct · edited 14:32"). ⌘/ shows it raw. Needs spike S1: programmatic fold in base `Editor` |
| Hand edits respected | Change `created` yourself and pile keeps it. Invalid frontmatter is left alone and reported in the quiet line |

### 2.3 Time *within* a day: the edit log

A day page covers hours. "When did I write this paragraph?" can't come from file-level timestamps, and putting
timestamps in the text breaks "pile never inserts anything". So every change is recorded in a write-ahead edit
log in `.pile/`. It can rebuild any document at any moment and recover typing a crash would otherwise lose.

The format, durability, recovery rules and reader are specified in **`PLAN-v0-edit-log.md`**.

## 3. Window model (Typora)

Typora: one document per view, a sidebar you toggle for files and the outline, quick open, and files outside the
current folder opening in their own window (`research/notes-corpus.md` §B 3.8). pile, the same:

- **The main window is your pile.** It shows one document. The sidebar is hidden by default; ⌘⇧L toggles it.
- **Sidebar**: two views, switched with ⌃⌘1 / ⌃⌘2 (Typora's keys):
  - **Files**: the folder tree, with `days/` newest first.
  - **Outline**: the headings of the current document; Enter jumps.
  - The sidebar is fully keyboard-driven: ↑↓ move, Enter opens, Esc returns focus to the page.
- **On launch** the main window shows **today's pile** with the caret at the end, sitting in the upper third of
  the window: you're always adding to the pile. On a new day, that's an empty page.
- **Inside the main window**:
  - ⌘P, the sidebar or a Finder open of a file under `~/Pile` shows that file in place.
  - ⌘[ / ⌘] go back and forward through what you've viewed, like a browser; each document keeps its caret and
    scroll.
  - ⌘T returns to today. ⌥⌘[ / ⌥⌘] step to the previous/next day that has a page.
- **Files outside `~/Pile`** (Finder, `pile path`, drag onto the Dock icon) open in **a new window rooted at the
  file's folder**: its sidebar shows that folder, and ⌘P searches it. A file that's already open gets its window
  focused instead of a duplicate.
- Every window remembers its frame, sidebar state and last document. Closing the main window doesn't quit; ⌘Q
  does.
- **No system title bar.** pile draws its own:
  - 40 px tall and the page's colour, with the window buttons inset at (16, 14).
  - The day ("Friday, 9 October", or the file name) in the centre, in the small muted size.
  - The save state on the right.
  - Dragging it moves the window; double-clicking zooms, per the system setting.

  The window keeps a system title (the same text) for Mission Control and the Window menu. There's no toolbar
  or status bar; chrome appears only when asked for.

## 4. The editor

**In plain words:** the editor is the part that handles typing, the caret, selection, undo, line wrapping and
drawing text. v0 has exactly one, used for day pages, `SOUL.md`, skill files, JSON and scripts alike: gpui-base's
`Editor` (`research/editor-crates.md` §2).

### 4.1 Styled source (the iA Writer model)

Every character you typed stays on screen; markdown is styled so the structure reads at a glance:

| Markdown | Looks like |
|---|---|
| `# Heading` | `#` dimmed; heading text bold + accent colour. Same size as body text (base `Editor` has one line height; that's also iA Writer's look) |
| `**bold**`, `_italic_`, `~~strike~~` | Rendered bold / italic / struck; the markers dimmed |
| `` `code` `` | Tinted background; markers dimmed |
| `[text](url)` | Text in link colour; `(url)` dimmed; ⌘-click opens |
| `- item`, `1. item`, `- [ ] task` | Markers dimmed; done tasks dimmed and struck |
| `> quote` | `>` dimmed; text in a quieter colour |
| Fenced code | Fence lines dimmed; body highlighted by language (`syntect`) |
| Frontmatter | Folded to the quiet line (§2.2) |

- The styling is a `HighlightStyle` layer (colour, weight, style, background, underline, strikethrough,
  `fade_out`, verified in gpui-pre 0.3.8 docs). It's computed from `pulldown-cmark`'s offset iterator after each
  edit, on a background task, applied when ready. A page is KB-sized, and S1 measures the reparse.
- HighlightStyle has no font family or size, so inline code can't switch to a monospace font. The tinted
  background carries it.
- **⌘/** turns the styling off (raw source); again turns it on. **Non-markdown files** get `syntect` highlighting,
  the mono font and line numbers.
- **Fonts**: iA Writer Quattro for markdown, iA Writer Mono for code (SIL OFL, from IBM Plex, bundled). ⌘= / ⌘-
  size. Column max ~68ch, centred; line height ~1.6; generous top margin; soft wrap on for markdown.
- Light and dark follow the system; one carefully tuned theme each. No theme picker in v0.
- **The style system** (`crates/pile/src/style.rs`) is the only place colours, type and spacing are defined:
  - colour roles: `paper`, `ink`, `muted`, `faint`, `accent`, `selection`, `danger`;
  - type: body and mono families, body size, line height, small size;
  - space: column, top margin, side margin, chrome inset.

  Light and dark are two sets of the same tokens. They are projected into gpui-base's theme and the editor's
  colours, and switch when the system appearance changes. Views read `Style::get(cx)` and never hard-code a value.
  Until fonts are bundled, the body is the system font and code is Menlo.

### 4.2 Writing aids (ours, since the editor has no on-Enter rules)

- **Enter** in a list or task item continues it (`-`, `*`, `1.` → `2.`, `- [x]` → `- [ ]`). Enter on an empty item
  removes the marker and leaves a blank line, so what you type next is a new paragraph, not part of the last item.
  Same for `>`. *(Built.)*
- **Tab / ⇧Tab** on a list item nests/un-nests it by two spaces; elsewhere they keep the editor's behaviour.
  *(Built.)*
- **⌘↩** ticks/unticks the task on the current line; on a list item it adds a box, on a plain line it makes
  `- [ ] line`. *(Built.)*
- **⌘B / ⌘I** wrap the selection in `**` / `_`, or unwrap if it's already wrapped (markers inside or just outside
  the selection); the word stays selected so a second press undoes it. With no selection they insert a pair around
  the caret. Each aid is one undo step and is logged as `src: aid`. *(Built; ⇧⌘X strike still to do.)*
- **⌘K** makes the selection a link, using a URL on the clipboard if there is one. Pasting a URL over a selection
  does the same.
- **F8 focus mode**: everything but the current paragraph fades (`fade_out`). **F9 typewriter mode**: the caret
  line stays vertically centred.
- **⌘F** find, **⌥⌘F** replace (the editor has search; the find bar is ours, small, at the top of the column).
- IME, emoji, dictation and undo/redo come from the editor; S1 verifies Japanese input and emoji.

## 5. Saving: there is no save

- Autosave **every** file, 300 ms after typing pauses, and on blur, window close and quit. **There is no save
  command**: saving is pile's job, not the user's.
- **Write-ahead**: every change reaches the edit log within 100 ms, *before* the file is written. A crash between
  file saves loses nothing the log has (`PLAN-v0-edit-log.md`, durability and recovery). The next launch replays
  the rest.
- **Atomic**: write a temp file in the same folder, `F_FULLFSYNC`, rename over the original, `fsync` the folder. A
  crash or power loss leaves the old file or the new one, never half of one.
- **Lossless**: bytes you didn't touch are never rewritten. Line endings, trailing newline, encoding and file
  permissions are kept. Saving a file you opened and didn't change writes nothing.
- **External changes** (git pull, another editor, Dropbox) are watched with `notify` and checked by
  (inode, size, mtime, content hash):
  - Unchanged buffer: reload silently, caret stays on its line.
  - Unsaved typing in pile: a one-line banner, *Keep mine · Take theirs · Compare*.
- **A quiet indicator, loud problems**:
  - Bottom-right, small and muted: "Saved 14:32".
  - While typing it fades to the faint colour.
  - Read-only file, permission denied, disk full or a deleted folder: the indicator turns `danger` and states the
    problem until it's resolved.
  - Nothing pops up and nothing asks.
- Day pages: the file and its frontmatter are created on the first keystroke of the day, so an empty day leaves
  no file.
- **The day starts at midnight** in your Mac's current time zone. The page you're writing in never switches under
  you. Past midnight you keep typing into the page you're on, and ⌘T (or bringing pile forward after midnight)
  takes you to the new day. A page's date is the local date of its first keystroke, so travelling across time
  zones never renames a page.

## 6. ⌘P: quick open

- A small panel over the document: one input, a list below. Fuzzy match (`nucleo-matcher`) on path and first line;
  recent files rank higher.
- It lists every file under the window's root (`~/Pile` for the main window). Day pages read as
  "Thu 8 Oct 2026 · first line…".
- ↑↓ move, Enter opens in this window, ⌘Enter opens in a new window, Esc closes.
- Nothing else lives here: no commands, no threads, no search inside files (⌘⇧F full-text search is not v0).

## 7. Opening any file: the routes

| Route | Result |
|---|---|
| Finder double-click (pile set as default for `.md`, `.markdown`, `.txt`) or "Open With → pile" | §3 rules (inside `~/Pile` → main window; outside → its own window) |
| Drag a file onto the Dock icon or a window | Same |
| `pile path[:line]` in a terminal | Same; caret at `line`. If pile is running, the path is handed over a local socket (`~/Pile/.pile/pile.sock`, 0600) and the command exits immediately |
| ⌘O | System open dialog, starting in the window's root |
| ⌘P / sidebar | Within the window's root |
| Binary or non-UTF-8 file | A quiet card with the file's name, size and "Open in default app". Never garbled text |
| Large file (> 10 MB) | Opens read-only with highlighting off, and says so |

## 8. Keys (all of v0)

| Key | Action |
|---|---|
| ⌘T | Today |
| ⌥⌘[ / ⌥⌘] | Previous / next day with a page |
| ⌘[ / ⌘] | Back / forward |
| ⌘P | Quick open |
| ⌘O | Open dialog |
| ⌘⇧L | Toggle sidebar |
| ⌃⌘1 / ⌃⌘2 | Sidebar: Files / Outline |
| ⌘/ | Styled ↔ raw |
| F8 / F9 | Focus / typewriter |
| ⌘B / ⌘I / ⇧⌘X / ⌘K | Bold / italic / strike / link |
| ⌘↩ | Toggle task |
| Tab / ⇧Tab | Indent / outdent list item |
| ⌘F / ⌥⌘F | Find / replace |
| ⌘= / ⌘- / ⌘0 | Text size / reset |
| ⌘W / ⌘Q | Close window / quit |
| ⌘L / ⌥⌘L | Ask about selection or page (new thread) / add selection to current thread (`PLAN-v0-ask.md`) |
| ⌘J | Show/hide thread panel; move focus page ↔ panel |
| ⌘↩ / ⌘. / Esc | Send / stop / back to page (in the composer) |
| ⌘⇧C | Copy last answer as markdown |

Defaults live in a keymap file inside the app. Rebinding is not in v0. ⌘K is the link key here (Typora's); a
command bar, if it ever comes, gets a different key.

## 9. Acceptance: when v0 is done

All measured on the release build on your Mac, not argued:

1. **Launch to caret** in today's page: ≤ 150 ms warm, ≤ 400 ms cold.
2. **Keystroke to pixels**: < 16 ms p99 while typing in a 25 KB page with styling on.
3. **Idle**: 0 % CPU with a window open and nothing happening; footprint measured and pinned in
   `bench/budgets.json`.

   **Measured from day one, two ways**:
   - `scripts/bench.sh` runs the benches against the budgets and fails when one is exceeded:
     - binary size;
     - edit-log record p99, save p50, reopen with 5k edits;
     - headless first render and keystroke-to-frame on a 25 KB page;
     - with `--launch`, real launch-to-first-frame, idle CPU and footprint.
   - The app records its own launch time and samples footprint and CPU every minute into `.pile/perf.jsonl`;
     `pile perf` summarises it. Local only.
4. **Never lose writing**: `kill -9` at random moments while typing (scripted, 1,000 runs) never leaves a corrupt
   or empty file. On relaunch, the recovered text is missing at most the last 100 ms of typing.
5. **Lossless**:
   - Opening and closing every file in your Obsidian vault and Typora notes without typing writes nothing.
   - A one-character edit changes only that byte range (plus `updated` for pile's own pages).
6. **IME and emoji**: Japanese input, emoji picker and dictation behave as in TextEdit.
7. **Open-with**: Finder, Dock drag and `pile path` all land in the running app within 100 ms.
8. **The week test**: you write in pile daily for a week, and ask it things, and the friction list is empty or
   every item on it is fixed.
9. **Ask**: the acceptance list in `PLAN-v0-ask.md` §6.
10. **Skills, MCP, sandbox**: the acceptance list in `PLAN-v0-agent-platform.md` §9.

## 10. Build order

| Step | Contents | Done when |
|---|---|---|
| **M0 skeleton + spikes** | Workspace (`pile-core` and `pile-agent` without GPUI, `pile-app`), signed dev `.app`, `bench/` + `scripts/bench.sh` + in-app perf log | S1–S4 answered in `docs/SPIKES.md` |
| — S1 editor for prose | Base `Editor`: soft wrap with a proportional font, the styling layer at keystroke speed, programmatic fold of frontmatter, `fade_out` for focus mode, IME, 25 KB page | All pass, or the gap and its fix are named |
| — S2 open routes | Finder/Dock/`pile path` into a running instance; document types in Info.plist | All three routes work |
| — S3 http | SSE streaming + cancel from a small owned runtime (reqwest) vs `gpui-pre-reqwest-client`; binary size delta | Stream to the UI, cancel within one chunk |
| — S4 sandbox + MCP | `sandbox-exec -p … -D …` on this Mac: deny-default, write root, `(remote ip "localhost:PORT")`, tagged denials seen via `log stream`; `rmcp` client binary-size/startup cost | Every rule behaves as `PLAN-v0-agent-platform.md` §5 assumes |
| **M1 Write** | §1, §2, §4, §5 for day pages; main window; today/day keys; the edit log and `pile history` reader (`PLAN-v0-edit-log.md`), built and tested before the editor writes its first byte | Acceptance 1–6 on day pages; edit-log tests 1–7 |
| **M2 Open any file** | §3 windows, §6 ⌘P, §7 routes, sidebar, back/forward | Acceptance 5 and 7 on your real folders |
| **M3 Ask** | `PLAN-v0-ask.md`: read-only loop behind `ThreadBackend`, built-in tools, endpoints + onboarding, thread panel, thread files | Ask acceptance 1–6 |
| **M4 Skills, MCP, sandbox** | `PLAN-v0-agent-platform.md` §3–5: skill loader, `rmcp` host + import, Seatbelt profiles + proxy + denial cards, MCP approval card | Platform acceptance 1–7 |
| **M5 polish** | Use it daily; fix everything on the friction list; tune type, colour and spacing | Acceptance 8 |

## 11. To settle together

1. **Where agent files live**: `~/Pile/agent/` (pile's own, in ⌘P), with `~/.agents/skills/` also read
   (`PLAN-v0-agent-platform.md` §3). Settled unless you object.
2. **Fonts**: iA Writer Quattro + Mono, or another pair you love?
3. The edit log's own questions: tick length, how wall time is recorded, history for files outside `~/Pile`
   (`PLAN-v0-edit-log.md`, open questions).
