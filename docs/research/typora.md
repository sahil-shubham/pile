# Typora: what made it everyone's go-to, and how it works

Research for pile, 2026-10-09, on Typora 1.14.10 (Sahil's licensed install). No code was written in this phase.

Four studies, kept in full next to this file:

| Study | How | Notes |
|---|---|---|
| The editor's source | Typora is a WKWebView app; its editor is `TypeMark/appsrc/window/frame.js` (1.7 MB). Prettified with `npx prettier@3 --parser babel` to 92k lines; `L1234` citations are lines in that file | [`typora/source.md`](typora/source.md) |
| Styles, preferences, shortcuts | `TypeMark/style/*.css`, the themes, the Preferences bundle, `MainMenu.nib`, the bundled docs, the live menu bar | [`typora/style.md`](typora/style.md) |
| Hands-on | Typora driven with Peekaboo in scratch files: 10 experiments, screenshots, and `cat -A` of what it wrote to disk after each | [`typora/hands.md`](typora/hands.md), key shots in [`typora/shots/`](typora/shots) |
| Release notes | All 29 "What's New" pages (0.9.54 → 1.14) and 12 how-to pages on support.typora.io | [`typora/releases.md`](typora/releases.md) |

What people said, for the "why": the HN threads from 2016 ([12646511](https://news.ycombinator.com/item?id=12646511)) and 2019
([21458977](https://news.ycombinator.com/item?id=21458977)), and Typora's own
[Focus and Typewriter](https://support.typora.io/Focus-and-Typewriter-Mode) page.

---

## 1. Why it won

Typora's pitch was one sentence: *no preview pane, no mode switch, no visible markup; the document is the editor.* Users
describe the same thing in their own words: "auto detects your blocks and toggles between editing and rendering",
"I like how it hides the markup, but still feels like you are editing markdown (Backspace removes the hidden
formatting characters)", "WYSIWYG for complex/annoying markdown (try adding a column to a 20-row table unassisted)",
"easy toggle to raw markdown (⌘/)", "a incredible way to explain markdown to beginners". The study shows what that
rests on:

1. **The page always reads as rendered text.** Markup appears only for the one inline span the caret touches, in pale
   grey, never as coloured syntax. Block markup (`#`, `-`, `>`, `1.`) never appears at all
   ([hands §1](typora/hands.md), [`shots/e1-caret-in-it-code-link.png`](typora/shots/e1-caret-in-it-code-link.png)).
2. **But it is still markdown under your fingers.** The revealed markers are real characters: arrows step through
   them, Backspace deletes them, and `**`/`#`/`- ` typed by hand convert. Nothing is a dialog or a toolbar unless you
   want one.
3. **Structure is edited with keys that do the obvious thing.** Space turns `- ` into a list, Enter on an empty item
   leaves the list, Tab nests, Backspace at a block's start removes exactly one level of structure, ↓↓ leaves a code
   block, Enter in a table's last row leaves the table. You can't get stuck inside a block.
4. **The file stays yours.** Opening a hand-written file and editing one line changes only that line on disk:
   `*   ` bullets, `__bold__`, setext headings, unaligned tables, `1)` lists, tabs, trailing spaces and extra blank
   lines all survive. New items copy their siblings' style ([hands §9](typora/hands.md)).
5. **The hard markdown is made easy.** Tables are a real grid with Tab navigation and a pretty-printed source;
   code blocks are a real code editor (CodeMirror) with highlighting; math and diagrams render inline.
6. **The quiet modes cost nothing.** Focus (F8) and typewriter (F9) are a class and some padding; source mode (⌘/)
   keeps the caret and scroll exactly. Toggling never loses your place.
7. **It looks like a document, and you choose how.** Themes are plain CSS with ~30 variables, and people write
   their own (xydark is one). Typography carried most of the "calm".
8. **Low-ceremony safety.** macOS autosave and Versions, silent reload of external changes when you have no unsaved
   edits, a prompt when you do, and even that reload is undoable.

What it was criticised for: Electron/size and input lag on some machines (2016), bugs (2019), no tags/notes
management (it is an editor, not a notes app), and that hiding markup is "against the point of markdown" (answered by
⌘/ source mode).

---

## 2. How each part works

### 2.1 Live preview: the reveal rule

- The document is a tree of blocks (`paragraph, heading, blockquote, fences, table, list, list_item, table_row,
  table_cell, math_block, html_block, meta_block, hr, toc, …`). **Each leaf block keeps its inline content as one raw
  markdown string.** Block syntax (bullet, `#` level, fence opener, indentation, blank lines before and after) is
  stored as attributes, including the *original* pattern, so it can be written back the way it was
  ([source §1.1](typora/source.md)).
- Every source character is in the view; markers are spans hidden by CSS (`.md-meta{display:none}`), shown when
  their span gets `md-expand` ([source §1.2](typora/source.md), [style §3](typora/style.md)).
- **Rule** (`brush.expand`, L6225-6496): on every caret move, find the *outermost* inline span that contains or
  touches the caret (either edge counts) and reveal its markers, nested ones included. Only that one span is
  expanded; with a selection, the spans at both ends. **A caret inside a block but not touching a span reveals
  nothing**: this is the difference from Obsidian-style "show the whole line".
- Revealed markers are pale grey (`--md-char-color: #c7c5c5`); link URLs muted teal (`#5b808d`). The rest of the line
  shifts sideways when markers appear; nothing moves vertically ([hands §1](typora/hands.md)).
- Headings never show `#`. A focused h3–h6 shows a 9 px "h3" badge in the left margin instead; h1/h2 rely on size.
  A preference ("Display source for simple blocks on focus", off) shows `#` for the focused heading.
- Images show the image, plus `![alt](src)` text only while the caret is in it. Math swaps the rendered formula for
  its TeX source while focused, with a floating preview. Diagrams and math blocks show their render until clicked,
  then a code editor plus live preview.
- Empty blocks keep a line's height (`:empty:after{content:"\200B"}`), so the caret never collapses.

### 2.2 Re-rendering while you type

- Typing edits the DOM natively; the block is queued. Every **200 ms** the "brush" re-parses each queued block from
  its raw text and swaps the HTML **only if the markup changed**, then restores the caret by source offset. Plain
  typing causes no re-render ([source §1.5](typora/source.md)).
- Paused during IME composition and while the mouse is down.
- **Busy mode** for big documents (> 35k characters on Mac, or > 10k nodes): the interval goes to 500 ms and only the
  focused block is editable.

### 2.3 Turning typed markdown into blocks

| Typed at a line start | Converts | Source |
|---|---|---|
| `- ` `* ` `+ ` `1. ` `1) ` `> ` `- [ ] ` `> [!note]` | **immediately on Space** | `quickParse`, L54913 |
| `# `…`###### ` | **when the caret leaves the line** (or Enter); until then the line is drawn heading-like with a visible `# ` | L54628-54691, [`shots/e2-hash-before-enter.png`](typora/shots/e2-hash-before-enter.png) |
| ```` ``` ```` + language | on Enter (a language autocomplete pops up while typing) | L54694 |
| `$$`, `\| a \| b \|`, `---`, `[TOC]`, `---` as first line (front matter) | on Enter | `breakOn`, L2146-2693 |

Enter and Backspace:

| Key | Where | Does |
|---|---|---|
| Enter | non-empty list item | new sibling (numbers continue, `- [ ] ` repeats unchecked, the item's own bullet style is copied) |
| Enter | empty item / quote line | leaves one level |
| Enter | inside `**bold**` | splits and re-balances: closes the left half, re-opens the right |
| Shift-Enter | paragraph / table cell | soft line break / `<br />` |
| Backspace at start | heading, fence, front matter | becomes a paragraph |
| Backspace at start | task → item → outdent → paragraph → merge | one step per press ([`shots/e2-backspace-sequence.png`](typora/shots/e2-backspace-sequence.png)) |
| Backspace at start | after an hr | first press selects the hr, second deletes it |
| Tab / Shift-Tab | list item | nest / un-nest (2-space indent written) |

### 2.4 Auto pair

- On by default for brackets and quotes; **markdown symbols (`* _ ` ~`) are opt-in** ("Auto pair common Markdown
  syntax", off) ([source §4](typora/source.md), [hands §3](typora/hands.md)).
- `( [ {` pair only when the next character is whitespace, a closer, a quote or end of line. Quotes pair only after
  a non-word character and when a balance scan says you're not closing one.
- Typing the closer steps over it; Backspace right after an opener deletes both.
- With a selection, `( [ { " '` (and the markdown symbols when enabled) **wrap** it; ⌘B wraps in `**`.
- Each pairing is its own undo step, so ⌘Z after an unwanted pair removes just the closer.

### 2.5 Tables

- Model: table → rows → cells, each cell a leaf with raw inline text. On screen: a full-width grid, columns sized to
  content, **long cells wrap and the row grows**, wide tables scroll sideways inside the page
  ([`shots/e4-long-cell.png`](typora/shots/e4-long-cell.png)).
- Keys: Tab / Shift-Tab next/previous cell and **select the cell's text** (Tab in the last cell adds a row); Enter
  goes to the cell below, and out of the table from the last row; ⌘Enter adds a row; ⇧⌘⌫ deletes one; ⌥↑/↓ moves
  a row; ⌃⌘arrows move rows and columns; right-click adds columns; a toolbar sets alignment.
- On disk: **a table you didn't restructure is written back verbatim** (`userText`), unaligned pipes and all. One
  Typora created or restructured is padded so pipes align: column width = widest cell, at least 4, **capped at 60**
  (wider cells just overflow). `|` in cells is escaped except inside code and math ([source §6](typora/source.md)).

### 2.6 Code blocks

- Each fence is a CodeMirror 5 instance: highlighting, auto-indent, bracket closing, active-line band; optional line
  numbers and wrapping. Created lazily (first 8, the rest as they scroll into view); until then a static `<pre>`.
- The language is a small box at the bottom right, shown only while the fence has focus, with autocomplete.
- **Leaving is arrow keys**: ↑ on the first line goes to the block above keeping the column; ↓ on the last line goes
  to the language box, ↓ again leaves ([`shots/e5-arrow-down-exit.png`](typora/shots/e5-arrow-down-exit.png)). If
  there's no block before or after a fence/table/hr, Typora inserts a temporary empty paragraph so the caret always
  has somewhere to go; it isn't saved while empty.
- ⌘Enter at the end of the last line inserts a paragraph after the fence.

### 2.7 Focus mode (F8)

- **Unit: the leaf block holding the caret**: a paragraph, a heading, a table *row*, a list item's first paragraph
  plus its bullet; inside a code block, **only the active line** ([source §2](typora/source.md)).
- Everything else turns `--blur-text-color` (#c8c8c8 light, #686868 Night); images go to opacity .2–.3. **Instant
  colour swap, no fade.** Re-applied on every selection change.
- With typewriter mode on too, wheel-scrolling lifts the dimming until the caret moves, so you can read the page
  without leaving the mode.
- Users filed it as a bug ("the text suddenly turned grey"), so since 0.9.59 turning it on shows a one-time banner
  ([releases §2.12](typora/releases.md)).

### 2.8 Typewriter mode (F9)

- Pads the page top and bottom by about half the viewport so even the first and last lines can sit mid-screen; the
  padding animates in over 0.4 s ([source §3](typora/source.md)).
- Re-centres the caret line **instantly, about 200 ms after you stop typing**, so a burst drifts down a line or two
  and settles back. Arrow keys and Enter re-centre too. Clicks re-centre (120 ms animation) unless "Always keep caret
  in middle" is turned off.
- After every automatic scroll, wheel input is blocked until scrolling goes quiet (~60–100 ms), so a trackpad flick
  doesn't fight it. Wheel scrolling never re-centres by itself; the next keystroke does.
- Normal mode, for comparison: keep **140 px** between the caret and the window's top/bottom edge.

### 2.9 Source mode (⌘/)

A CodeMirror view of the whole file, same body font and width, faint line numbers every 5th line, a "Source Mode ×"
pill. **Caret position and scroll are kept exactly in both directions** ([`shots/e7-source-mode.png`](typora/shots/e7-source-mode.png)).
Release notes show this took them until 0.9.90 (caret) and 1.13 (scroll).

### 2.10 Undo

- Snapshots of blocks plus the caret as a block-relative offset; re-renders are invisible to undo.
- **Typing in one block merges into one step for up to 3 s from the step's first keystroke**; switching between
  inserting and deleting, Enter, formatting commands, pairs and smart punctuation each start a new step. Moving the
  caret does not ([hands §10](typora/hands.md)). Net feel: undo steps are about a phrase.
- The stack survives switching documents; reloading from disk is an undoable step.

### 2.11 Paste, copy, links

- Copy writes rendered HTML, plain text and Typora's own format; with "Copy Markdown source as plain text" (Sahil:
  on) the plain text is the markdown. ⇧⌘C always copies markdown.
- Paste prefers Typora's own format, then HTML **converted to markdown**, then text (multi-line text is parsed as
  markdown blocks and spliced in), then images. ⇧⌘V pastes plain text.
- ⌘K wraps the selection as a link and uses a URL on the clipboard as the target.
- Pasted or dropped images follow a rule: leave, copy to `./`, `./assets`, `./${filename}.assets`, a folder, or
  upload; a front-matter key can override it per file.

### 2.12 External changes and saving

- macOS: native document autosave (Versions). The editor pushes the full markdown to the native side 500 ms after
  changes.
- File changed on disk: **no unsaved edits → reload silently**; unsaved edits → "Reload content from disk?" sheet,
  and the reload can be undone. No merging ([hands §8](typora/hands.md)).

### 2.13 Page, type and chrome

| | Typora |
|---|---|
| Column | No base width; each theme sets `#write` max-width: github 860, night/pixyll/gothic 914, newsprint 640 px, **stepping up to 1024 at ≥1400 px window width and 1200 at ≥1800**. 30 px side padding (20 at ≤500 px) |
| Body | 16 px; line height 1.6 (github) to 1.625rem (night) to 1.75rem (gothic) |
| Headings | github: h1 2.25em with a bottom rule, h2 1.75em with a rule, h3 1.5em, h4 1.25em, h5/h6 1em |
| Blocks | paragraphs, lists, tables, quotes `0.8em` apart (github) |
| Code | monospace 0.9em; fences tinted background, 1 px border, 3 px radius |
| Tables | 1 px borders, cell padding 6×13 px, header bold, even rows shaded (github) |
| Sidebar | **pushes the page aside** (the column re-centres in what's left); 270 px, 240 px in windows ≤1000 px, user-resizable to ≥160 px; slides 0.3 s; tabs Outline / Files (⌃⌘1/2/3) |
| Title bar | seamless: the page runs under a transparent title bar (20/28 px) |
| Motion | sparse and short: 0.3–0.4 s sidebar/typewriter, 120 ms recentre, 500 ms outline jump; typing never animates |

### 2.14 The rest of the feel

- Click below the text or in the margin: the caret goes to the nearest block's start or end.
- ↑/↓ keep a "goal column" across blocks of different sizes.
- ⌘-click opens a link; a plain click shows a one-time hint saying so.
- Outline: click scrolls without moving the caret; the current heading follows scrolling.
- Find: incremental, IME-safe, reveals hidden markup around hits, caps at 5000 hits, centres the current hit.
- Quick Open (⇧⌘O): fuzzy, prefix and word-boundary matches score higher, recent files break ties.
- Word count and reading time (382 words/min) in a footer that shows on hover.
- Shortcuts are menu items; any can be rebound in macOS System Settings → Keyboard → App Shortcuts. Full default list:
  [style §8](typora/style.md).

---

## 3. What took them years (release notes)

Counted across the 29 release pages ([releases §3](typora/releases.md)); the areas where rendered output and source
meet cost the most:

| Area | Releases with fixes | What kept breaking |
|---|---|---|
| Caret around inline atoms | 10 | wrong caret after emoji, inline math, styled links, images, entities |
| Selection | 9 | triple-click, select line, ⇧+arrow, select-all with images at the edges |
| IME / composition | 9 | per-IME bugs over four years; one reason they moved to WKWebView |
| Lists | 12 | indent, paste, toggling type, nested tasks; still regressing in 1.13 and 1.14 |
| Paste from outside | 7 | Google Docs, Apple Notes, ChatGPT math, spreadsheets |
| Tables | 6 | two data-loss bugs (paste into a table, edits not saved) |
| Source ↔ hybrid switch | 3 | caret (0.9.90) and scroll (1.13) not kept |
| Focus/typewriter | 3 | users thought the app was broken → first-time banners |

Things they added because users asked: Alt+↑/↓ to move a paragraph or row (1.11), copy/cut the whole line with no
selection (1.1), separate light and dark themes (0.9.98), file-tree keyboard navigation (1.14), a floating toolbar
(1.14), regex find with counts (1.3), GitHub alerts (1.8).

---

## 4. What this means for pile

### 4.1 The editor model has to change

pile today edits markdown as **styled source** in gpui-base's code editor: one font, one line height, every
character drawn. Sahil has dropped "every character stays visible" as a principle. Typora's experience needs four
things that editor can't do:

| Typora needs | gpui-base `Editor` today |
|---|---|
| Hide markers except in the span at the caret | no concealment; every character occupies its width |
| Headings at 1.25–2.25× size, code in a mono font, quotes with a bar | one font, one line height for every row |
| A table as a wrapping grid, a code block as a card with its own editor | rows are text lines; block heights are uniform (the 2026-10-09 `BaseBlocks` survey put a block layer at ~600–1,200 patch lines, high risk) |
| Caret mapping between rendered text and source, per block | a single text buffer |

Typora's architecture translates directly into GPUI terms and is the boring choice: **a document of blocks, each
laid out on its own** (its own font sizes, height and element: text, grid, code editor, image), **each leaf block
holding its raw markdown**, a renderer that hides marker ranges except in the span at the caret, and caret positions
kept as source offsets. pile's edit log, writer thread and byte-faithful saving fit under that unchanged: Typora's
own fidelity comes from the same idea (keep each block's original text and patterns; only re-emit what the user
restructured).

zorite-editor (spike, 2026-10-09) is a block-based GPUI editor of exactly this shape, but its tables don't wrap
cells, its code cards break on wrapped lines, it hides markers even at the caret, its undo doesn't report changes,
and the host can't read or set the selection. It is a reference, not a base.

The editor core is the next decision; nothing here is built yet.

### 4.2 What to take, in the order it matters for Sahil

| # | Take | Typora's numbers to start from |
|---|---|---|
| 1 | Block document, per-block layout, rendered by default | 200 ms re-render of the edited block, diff before swap, caret by source offset |
| 2 | Reveal rule: outermost inline span touching the caret, pale markers; never block markers | marker colour ≈ #c7c5c5 on light |
| 3 | Tables as a wrapping grid; Tab/Enter/⌘Enter/⇧⌘⌫/⌥↑↓; source padded 4–60 only when pile restructured it, verbatim otherwise | github: 1 px borders, 6×13 padding, striped rows |
| 4 | Code blocks as an embedded code view: mono font, card, highlighting, language label on focus, arrow keys in and out, an always-present paragraph after | lazy creation; ↓↓ to leave |
| 5 | Input rules and structure keys | §2.3 table; Backspace demotes one level per press |
| 6 | Auto pair | brackets and quotes on, markdown symbols opt-in; wrap selection; Backspace deletes the pair |
| 7 | Source mode (⌘/) keeping caret and scroll exactly | |
| 8 | Focus mode | leaf block / table row / code line; instant colour swap; lifted while wheel-scrolling |
| 9 | Typewriter mode | half-viewport padding; re-centre ~200 ms after typing; block wheel input briefly after auto-scroll |
| 10 | Undo: per block, 3 s window from a step's first keystroke, commands their own step | |
| 11 | Paste: HTML → markdown, ⌘K uses a clipboard URL | |
| 12 | Page geometry: column that steps wider on big windows; sidebar that pushes and re-centres | 860–914 → 1024 (≥1400) → 1200 (≥1800) |

### 4.3 What pile already does differently, and keeps

- **Edit log and durability**: Typora relies on macOS autosave; pile's write-ahead log and history are stronger.
- **Day pages and the main window**: Typora has no notion of a daily page.
- **External changes**: Typora's silent reload when clean matches pile's plan; pile can do better than all-or-nothing
  when there are unsaved edits, because it has the log.
- **Ask**: no equivalent.

### 4.4 Lessons from their bug history

- Design caret mapping around inline atoms (links, images, math, emoji) and **IME composition** in from the start;
  they are where hybrid editors keep breaking.
- Every view switch (source, focus, typewriter) must keep caret and scroll.
- Anything that dims or moves the page needs a visible, one-time explanation, or people think the app is broken.
- Lists and tables are where data loss happened; they need the flow tests first.
