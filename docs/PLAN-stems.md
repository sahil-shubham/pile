# Stems: new notes from the day, and links between notes

Status: **S2 built, S1 mostly built (2026-10-14).** Typing `[[`, the list, making a note and following links work
(`crates/pile/src/links.rs`, `crates/pile/src/pad/link_menu.rs`, flow tests in `crates/pile/tests/links.rs`). Still
to come in S1: a dimmer look for links to missing notes, the picker for a link that leads nowhere. ⌘⇧-click and `gD`
(a new window) are built (2026-10-16).
Stemming a selection (S3) is on hold.
Comes before the thread model (`PLAN-threads.md`), which builds on it.

Decided with Sahil (2026-10-14):
- **The day is the root; notes stem from it.** Keep writing in the day, or stem a note off it.
- A note **for the day** lives next to it: `[[.work]]` in `days/2026-10-14.md` is `days/2026-10-14.work.md`.
- A note **not tied to a day** lives in a flat `notes/`: `[[Bio-Hackathon]]` is `notes/Bio-Hackathon.md`.
- **Stemming a selection moves the lines** into the new note and leaves a link where they were. *(On hold, 2026-10-14:
  `[[` first, built robustly.)*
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
| S-I4 | **A note exists once you choose to make it.** Choosing **New note …** in the `[[` list writes the empty note (pile's frontmatter, nothing else) and then the link, so the link always leads somewhere. pile never writes over a file: if one is there, it's linked as it is. |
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

- Typing `[[` opens the list under it (the editor pairs it to `[[]]`). What's between `[[` and the caret narrows it,
  fuzzy (`nucleo`); with nothing typed, the most recently changed notes:
  1. `[[.` — stems of this note only, from its folder;
  2. `[[name` — any Markdown file in the folder, by name; equal matches go shorter name first, then newest;
  3. **New note "…"** last, when nothing matches the name exactly (once the folder has been listed, so nothing is
     made twice). A name pile can't use shows why instead, and Enter does nothing.
- **Only typing opens it.** Moving the caret inside the name narrows it; moving out of the `[[…]]`, to another line,
  or selecting closes it, and moving back doesn't reopen it until you type. Typing inside a wiki link already in the
  page opens it for that link.
- **Keys while it shows:** ↓ ⌃N ⌃J / ↑ ⌃P ⌃K move, wrapping; Enter or Tab chooses; clicking a row chooses it. Esc
  closes it and leaves `[[text]]` as typed; it stays closed while you go on typing in that `[[`. In Vim it's for
  Insert mode only, and Esc also leaves Insert as always.
- **Choosing** replaces the whole `[[…]]` (the paired or typed `]]` too) with the Markdown link: one edit, one ⌘Z.
- **Not offered** in code blocks, inline code, frontmatter, or after `!` (`![[image]]`).

## Following a link

- **`gd`** (Vim), **⌘-click**, from anywhere on the link. Opens in the same window (a day page as that day); ⌘[ comes
  back. **`gD`** (Vim), **⌘⇧-click**: in a new window on the same folder (built 2026-10-16). A note another window
  already shows gets that window brought forward instead.
- **What's followed:** Markdown links to local files (relative to the note, `<…>` and `%20` decoded); wiki links
  `[[Name]]`, `[[Name|label]]`, `[[Name#heading]]` by name anywhere in the folder, `[[.work]]` to this note's stem;
  Obsidian's day links (`[[Oct 01, 2024]]`) to the matching `days/` page. Web links open in the browser, bare ones
  too (`https://…` pasted as is, read as GitHub reads them; not in code).
- **When the path no longer leads anywhere** (the note was moved or renamed in Finder): found by its file name
  anywhere in the folder (as images are). If that fails, a notice says "No note at …" (built); offering the picker
  prefilled with its name is still to come.
- **Looks:** Markdown link text in the accent colour and underlined, the path faint (built, as for every link). Still to come: a
  link to a note that doesn't exist, dimmer.

## Peeking at a link

*(Built 2026-10-29: `crates/pile/src/pad/peek.rs`, `crates/pile/tests/note_peek.rs`.)* No key and no click: while the
caret is on a link to a note (any mode, Vim's Normal too), the note shows in a card under the caret's line, the way an
image under the caret's line does, and the caret off the link hides it. Of several links on a line, the one the caret
is on decides.

- **What peeks:** everything `gd` follows that leads to a Markdown file (wiki links, `[[x#heading]]`, Obsidian day
  links, `[[.work]]`, Markdown links to `.md`). Web links and links to other files show nothing; images keep their own
  preview. A link that leads nowhere shows one quiet line, "No note named … yet" (`gd` says "No note at …" and makes
  nothing, so the card promises nothing either).
- **The card:** the note's title (first heading, a day's date, else its file name) and path in a header, the note in
  the page's own styles at body size, up to 12 rows, fading and scrolling inside past that; `[[x#heading]]` starts at
  the heading. A footer names the keys that open it (`gd` · `gD` / ⌘⇧-click with Vim, ⌥↩ / ⌘-click · ⌘⇧-click
  without; none on the iPhone). Read-only: a file has one writer, and an editable peek would be a second.
- **Where:** over the page, under the line (above it when there's no room below), as wide as the column; it takes no
  room, so no row's height depends on the caret (PLAN-editor I4). While a thread card is open there's no peek (the
  card is what's under that line). On a line that also shows an image preview, the note's card lies over it.
- **Cheap:** found and read off the UI thread, at most 16 KB (from the heading, for a link to one, looked for in the
  first 1 MB), kept by path and modification time; while it shows, the file's time is looked at again once a second
  off the UI thread, so a note changed in another window or by sync shows as it is now. Private mode (D25) applies.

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

- **The title bar** of a stem names its parent: "Tuesday, 14 October 2026 › work". The parent part opens it; so does
  **`gp`** (Vim) / ⌃⌘↑ (⌘↑ already moves to the top of the page). Built for day stems (2026-11-20, feedback
  2026-11-03: "I anyway wrote it when I was creating it"): the week strip's chip is the day, which a click opens, and
  the stem's name follows the strip ("› trip › packing" for a stem's stem); the window's title, and the title bar
  where the strip doesn't fit, say "Friday, 30 October 2026 › trip › packing". Any other note is titled by its name
  without `.md`.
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
| **S1 Follow** | Find links (Markdown + wiki + Obsidian dates) at the caret; resolve (relative → by name → Obsidian day → not found); `gd`, ⌘-click, ⌘⇧-click; missing links dimmer | Built except the dimmer missing links and the picker fallback. Tests: resolution; following each kind; a missing note's notice; back returns; `gD` / ⌘⇧-click into a new window |
| **S2 Type** | `[[` list; name rules; New note makes the file; Markdown link written; caret moves, Esc, Vim | Built. Tests: each row of the names table; the note made once, never over a file; caret rules; undo |
| **S3 Stem** | `Space n` / ⌥⌘N with and without a selection; move, dedent, append to an existing note | Tests: the page changes only in the moved range; the note gets the lines; the crash order; undo brings lines back |
| **S4 Shape** | Title bar parent, `gp`; `Space l` connections in the picker; picker labels; **peek**: the note of the link under the caret in a card under its line | Peek built 2026-10-29 (`tests/note_peek.rs`: shows, switches between two links on a line, hides off the link, missing note's quiet card, heading links start there, rows don't move, Vim Normal, follows the file on disk). Title bar parent for day stems built 2026-11-20 (`tests/week_strip.rs`). Still to come: `gp`; parent from names for notes' stems; links in found by search; labels |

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
