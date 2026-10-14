# Stems: new notes from the day, and links between notes

Status: **Plan (2026-10-14).** Nothing here is built yet. Comes before the thread model (`PLAN-threads.md`), which
builds on it.

Decided with Sahil (2026-10-14):
- **The day is the root; notes stem from it.** Keep writing in the day, or stem a note off it.
- A note **for the day** lives next to it: `[[.work]]` in `days/2026-10-14.md` is `days/2026-10-14.work.md`.
- A note **not tied to a day** lives in a flat `notes/`: `[[Bio-Hackathon]]` is `notes/Bio-Hackathon.md`.
- **Stemming a selection moves the lines** into the new note and leaves a link where they were.
- **You type `[[.name` or `[[name`; pile writes a standard Markdown link** (`[work](2026-10-14.work.md)`), so links
  open in any Markdown app, on GitHub, anywhere.

Why this shape (from the feedback and the research in this conversation): every tool that asked for a name, a
place or a type while you write (Roam's pages, Notion's tree, Tana's tags, titled evergreen notes) slowed writing
down, and everyone then dumped everything in the day. In Sahil's Obsidian vault, 436 daily notes held only 64 of
2,696 links. So stems must cost one gesture, never a filing decision, and nothing must depend on keeping a graph
by hand. And every tool that kept its structure by rewriting files (Logseq's `id::` in other pages, Obsidian's
rename-everywhere) broke the trust that your files are yours. pile never rewrites a file you didn't ask it to.

---

## Invariants

| # | Invariant |
|---|---|
| S-I1 | **Your bytes stay yours.** pile writes a link only where you typed `[[` or stemmed; a stem changes only the moved lines and the link in the page you stemmed from, and adds to the note it stems into. No other file is ever touched. |
| S-I2 | **Links are standard Markdown** relative links, written by pile. Wiki links already in your notes (`[[Name]]`, imported from Obsidian) are read and followed, never rewritten. |
| S-I3 | **Structure is computed, not stored.** A note's parent, its stems and what links to it are worked out from names and links when needed. Nothing is written into a note to keep them. |
| S-I4 | **A note exists once you write in it.** A link to a note that doesn't exist yet is fine; following it opens an empty page that becomes a file on your first keystroke, as day pages do. |
| S-I5 | **No index.** Finding what links to a note streams through the folder like text search (`pile_core::search`). |

---

## Names and files

| You type, in `days/2026-10-14.md` | File | Link pile writes |
|---|---|---|
| `[[.work` | `days/2026-10-14.work.md` | `[work](2026-10-14.work.md)` |
| `[[.work meeting` | `days/2026-10-14.work meeting.md` | `[work meeting](<2026-10-14.work meeting.md>)` |
| `[[Bio-Hackathon` | `notes/Bio-Hackathon.md` | `[Bio-Hackathon](../notes/Bio-Hackathon.md)` |
| `[[Bio Hackathon` | `notes/Bio Hackathon.md` | `[Bio Hackathon](<../notes/Bio Hackathon.md>)` |

- **A dot-name is a stem of the note you're in**, wherever that note is: `[[.agenda` in `notes/Bio-Hackathon.md` is
  `notes/Bio-Hackathon.agenda.md`. One rule, no special case for days. Stems of stems work the same way
  (`2026-10-14.work.agenda.md`).
- **A plain name is a lasting note** in `notes/` under the window's root (`~/Pile/notes/` for the journal).
- **Names** are kept as typed (case, spaces). Not allowed: `/ \ :` (file system) and `[ ] | # ^` (link syntax);
  pile says so in the completion list instead of creating anything. Matching an existing note ignores case, as the
  Mac's file system does.
- **The link text** is the name without its dot (`work`); paths with spaces go in `<…>`, as CommonMark allows.
- **Day pages stay day pages.** `days/2026-10-14.work.md` isn't one: day stepping (⌥⌘[ ⌥⌘]), today and the coming
  Days view skip stems (today's `day_of_path` already fails to parse `2026-10-14.work` as a date).
- **New notes get pile's frontmatter** (`id`, `created`) like day pages, so their history survives a rename.

---

## Typing a link

- `[[` opens a completion list at the caret (gpui-base's completion menu, already in the editor). What you type
  after `[[` narrows it, fuzzy (`nucleo`):
  1. stems of this note (for `[[.`),
  2. notes in `notes/`,
  3. any other Markdown file in the folder, by name,
  4. **New note "…"** / **New day note ".work"** when nothing matches exactly.
- **Enter or Tab** replaces `[[query` (and a `]]` the editor may have paired) with the Markdown link. Typing the
  closing `]]` yourself does the same. Esc leaves `[[text` as you typed it.
- Choosing a name that doesn't exist writes the link only; the file appears when you first write in it (S-I4).
- One undoable edit, logged as typing.

## Following a link

- **`gd`** (Vim), **⌘-click**, from anywhere on the link. Opens in the same window; ⌘[ comes back. ⌘⇧-click: a new
  window.
- **What's followed:** Markdown links to local files (relative to the note, `<…>` and `%20` decoded); wiki links
  `[[Name]]`, `[[Name|label]]`, `[[Name#heading]]` by name anywhere in the folder; Obsidian's day links
  (`[[Oct 01, 2024]]`) to the matching `days/` page. Web links open in the browser.
- **When the path no longer leads anywhere** (the note was moved or renamed in Finder): found by its file name
  anywhere in the folder (as images are); if that fails, the link shows as unresolved and following it offers the
  picker, prefilled with its name.
- **Looks:** the link text in the link colour; a link to a note that doesn't exist yet, dimmer; the path stays faint
  as today.

## Stemming a selection

- **`Space n`** (Vim) or **⌥⌘N**: a small name field opens at the caret, prefilled with `.`, with the same
  completion list as `[[`. Enter:
  - **With a selection:** the selected lines (whole lines) move into the note, their shared indent removed; a link
    takes their place, on its own line, at the indent the first line had. If the note already exists, the lines are
    added at its end after a blank line.
  - **Without a selection:** only the link, at the caret.
  - You stay where you are; `gd` goes there.
- **Order of writes:** the note first (atomic save, as every page), then the page you stemmed from (one undoable
  edit). A crash between them leaves the lines in both places, never in neither.
- **Undo** (⌘Z / `u`) in the page brings the lines back there; the copy in the note stays, and a notice says so.
  Undoing across two files is later.

## Seeing the shape

- **The title bar** of a stem names its parent: "Tuesday, 14 October › work". The parent part opens it; so does
  **`gp`** (Vim) / ⌃⌘↑ (⌘↑ already moves to the top of the page).
- **`Space l`** (Vim) / **⌃⌘L** opens the picker on this note's connections, in one list, streamed:
  parent · stems · links out · links in. Links in are found by searching the folder for links to this file's name
  (S-I5); nothing is cached.
- **The picker** labels day stems like days: "Tue 14 Oct 2026 · work · first line".
- **Later:** the Days view shows each day's stems under it; the sidebar gets a "Connections" tab if `Space l` isn't
  enough.

---

## Build order

| Tranche | What | Acceptance |
|---|---|---|
| **S1 Follow** | Find links (Markdown + wiki + Obsidian dates) on the caret's line; resolve (relative → by name → unresolved); `gd`, ⌘-click, ⌘⇧-click; open-or-empty-page; link styling | Tests: resolution table above; following each kind; a missing note opens empty and is created on the first keystroke; back returns |
| **S2 Type** | `[[` completion; name rules; Markdown link written; `]]` closes | Tests: each row of the names table produces exactly that link and no other byte changes; Esc leaves the text |
| **S3 Stem** | `Space n` / ⌥⌘N with and without a selection; move, dedent, append to an existing note | Tests: the page changes only in the moved range; the note gets the lines; the crash order; undo brings lines back |
| **S4 Shape** | Title bar parent, `gp`; `Space l` connections in the picker; picker labels | Tests: parent from names; links in found by search; labels |

Each tranche ships on its own, with flow tests through the real (headless) window, as everything since the picker.
No testing in Sahil's running pile without asking.

---

## Later (not in this plan)

- **Renaming a note** from pile, with the links to it updated as a proposal you review (one diff), never silently.
- **Links that carry their date:** open a note as it was on the day it was linked, or show what changed since,
  from the edit log.
- **Linking to a sentence** in another note without writing an id into either file (edit-log anchors, the same
  mechanism as threads).
- **The agent's output as stems** (`2026-10-14.agent-carry-over.md`), arriving through proposals (`PLAN-threads.md`).

## To settle

1. Keys: `Space n` / ⌥⌘N to stem, `Space l` / ⌃⌘L for connections, `gp` / ⌃⌘↑ for the parent: right, or others?
2. Link text for a day stem: `work` (my pick) or `.work`?
3. `notes/` for lasting notes created from a window on some other folder (a code repo): create `notes/` there too,
   or keep lasting notes in the journal always?
