# Typora 1.14.10 — hands-on behaviour log

> Kept from the 2026-10-09 study. `/tmp/typora-lab/…` paths are scratch and not kept; the screenshots that matter are
> copied to `shots/` here. `frame.pretty.js` is Typora 1.14.10's `TypeMark/appsrc/window/frame.js` run through
> `npx prettier@3 --parser babel`; regenerate it to follow line references.

I drove the user's installed Typora with Peekaboo on 2026-10-09. Typora was in system dark appearance, so the **Night** theme was active, with `strict_mode=1`. Scratch files are in `/tmp/typora-lab/hands/` and screenshots in `/tmp/typora-lab/shots/`. Every "bytes" block below is `cat -A` output: `$` marks LF and `^I` marks TAB. Code citations point to lines in `/tmp/typora-lab/frame.pretty.js`.

## Headline findings

1. **Markdown markers are real characters that appear around the caret.** Inline delimiters (`**`, `*`, `` ` ``, `[ ](url)`) show up when the caret touches the span, including both outer edges. Arrow keys then step through each marker character one by one. The markers hide again as soon as the caret is one character outside the span. Block markers (`#`, `-`, `>`, `1.`) are **never** shown in WYSIWYG mode, because the default option `expandSimpleBlock: !1` is in effect (frame.pretty.js:32585).
2. **What Typora writes to disk is extremely faithful.** If you open a file full of unusual markdown and edit one line, only that line changes in the diff. Edits *inside* unusual blocks keep their original syntax too: an unaligned `|a|b|` table, `*   ` bullets, `1)` delimiters, setext headings and tabs all survive. Only tables that Typora created itself get padded and aligned.
3. **Undo groups by time per block, with a 3-second window.** Each group covers typing in one block for up to 3 s from the group's first keystroke (`new Date() - r.date < 3e3`, frame.pretty.js:88339-88347). Formatting commands and block changes start a new group.
4. **External file changes reload silently when the buffer is clean.** When the buffer has unsaved edits, Typora asks first (frame.pretty.js:38172-38237). The reload goes onto the undo stack.
5. **Focus mode, typewriter mode and source mode are pure view switches.** They don't touch the file bytes. The caret position survives a source-mode round trip exactly.

## Test notes (useful if anyone reruns these)

- Typing has to arrive as real key events: `peekaboo type --text=... --foreground` after `aerospace focus --window-id`. Text that starts with `-` must use `--text=`, otherwise it is parsed as a CLI flag.
- Typora's input rules run on keydown. Peekaboo's background (AX) typing skips them.
- `cmd+s` only worked as `peekaboo press cmd+s --window-id <id>` (background press). The foreground variant did not save.
- Web-view modals (the insert-table dialog and the reload confirm) ignore synthesized Return. I clicked their buttons through AX instead (`peekaboo click --on`, or System Events `click button "OK" of sheet 1`).
- After an external reload the editor has no caret, and keystrokes are dropped until you click into the text.

---

## 1. Live reveal

**Steps:** In `hands/e1-reveal.md` I typed ``Some **bold** and *it* and `code` and [link](https://x.y)``, then walked the caret with the arrow keys. In `hands/e1b-blocks.md` I typed `# Heading`, `- list item`, `> a quote` and `plain para`, then put the caret at the start or end of each block.

**Screenshots**
- `shots/e1-bold-caret-walk.png`: 17 frames, caret offsets 0→16 from the start of the line.
- `shots/e1-caret-in-bold.png`: caret just after the opening `**`.
- `shots/e1-caret-in-it-code-link.png`: caret inside `*it*`, inside `` `code` `` and inside the link text.
- `shots/e1-caret-after-link.png`: caret at the end of the line, so the link is expanded.
- `shots/e1-block-caret.png`: caret in the paragraph, at the heading start, at the heading end, at the list item start and at the quote start.

**Bytes**
```
Some **bold** and *it* and `code` and [link](https://x.y)        <- no trailing LF
---
# Heading$
$
- list item$
$
> a quote$
$
plain para                                                        <- no trailing LF
```

**What happened**

| Situation | What is shown |
|---|---|
| Caret at offset 4 (`Some|`) | `bold` is rendered and the markers are hidden |
| Caret at offset 5 (`Some |**`, the left edge of the span) | `**bold**` is fully expanded. Everything after it on the line shifts right by the width of the markers |
| Caret inside the span | Markers are drawn in a muted colour. Each `*` counts as a caret stop, so it takes 2 presses to cross `**`. Caret offsets are source offsets: 20 right-arrows from line start land at `*i|t*` |
| Caret right after the closing `**` | Still expanded |
| One character past the span | Collapsed again |
| Italic / code / link | Same rule. Code shows its backticks outside the grey chip. A link shows `[link](https://x.y)`, with the URL in a dimmer link colour |
| Heading, list, quote with the caret at the start or end | **No `#`, `-` or `>` is ever displayed.** The heading looks the same at col 0 and at the end. The bullet and quote bar stay purely visual |

The `md-expand` class drives the inline reveal. Hiding the block marker comes from `expandSimpleBlock` defaulting to false (frame.pretty.js:32585; it is also checked at 42819). The only cost of the reveal is a horizontal reflow of the rest of the line when markers appear or disappear. There is no vertical jump.

## 2. Input rules

**Steps:** In `hands/e2-rules.md`, at the start of each line I typed: `# `, `- `, Tab, Shift-Tab, `1. `, `> `, `[ ] `, `- [ ] `, ```` ```js ```` + Return, `---` + Return, and `| a | b |` + Return. In `hands/e2b-backspace.md` (prepared from the shell) I pressed Backspace at the start of each block.

**Screenshots**
- `e2-hash-space.png`: `# ` still shown as plain text.
- `e2-hash-before-enter.png`: `# X` and `## Y` are still raw while the caret is in the line.
- `e2-hash-leave-up.png`: after pressing ↑ out of the line it becomes a real H2.
- `e2-dash-then-space-converts.png`: `-` stays text, and the bullet appears the moment Space is pressed.
- `e2-dash-space.png`
- `e2-ol-enter.png`: Return after `1. one` gives `2.`.
- `e2-fence-pre.png`: language autocomplete popup (js / json / jsp / jsx) while typing ```` ```js ````.
- `e2-rules-a.png`, `e2-rules-b.png`
- `e2-backspace-sequence.png`: 5 frames.

**Bytes**
```
# H1 rule$
$
- dash item$
  - nested$            <- Tab nests with 2-space indent (indentSize: 2, frame.pretty.js:32567)
- back out$            <- Shift-Tab outdents
$
1. one$
2. two$
$
> quote$
$
[ ] bare task$         <- `[ ] ` alone is NOT a task item
$
- [ ] dash task$
- [ ] next task$       <- Return continues the task list with `- [ ] `
$
## Y$
$
```js$
let a = 1;$
```$
$
$                      <- an empty paragraph is written as an extra blank line
$
---$
$
| a    | b    |$       <- the table Typora created is padded to a minimum width of 4
| ---- | ---- |$
|      |      |$
$
```

**Rules and when they fire**

| Typed at line start | When it converts | Result |
|---|---|---|
| `- `, `* `, `1. `, `> `, `- [ ] ` | **Immediately on Space** | Bullet, number, quote bar or checkbox appears and the caret moves into the item |
| `# `, `## ` | **Not on Space.** The text stays literal (`# X`) while the caret is in the block | Becomes a heading when you press Return or move the caret out of the block |
| ```` ``` ```` + lang | Language autocomplete popup appears while typing. Return converts | CodeMirror fence, caret inside it |
| `---` + Return | Return | `<hr>`, with a new paragraph below |
| `\| a \| b \|` + Return | Return | Table with a header row and one empty body row; caret in the first body cell; table toolbar (alignment icons, delete) appears above |
| Return in a non-empty list item | – | New sibling item (`2.` auto-numbered, `- [ ] ` repeated) |
| Return in an empty list item, quote line or task | – | Leaves the list or quote, giving a plain paragraph |
| Tab / Shift-Tab in a list item | – | Nest / un-nest. Nested bullets render as hollow circles |

**Backspace at the start of a block** (`e2-backspace-sequence.png`). Each press removes exactly one level of structure:

| Before | After 1st Backspace | After 2nd Backspace |
|---|---|---|
| `# Head` | `Head` (paragraph) | – |
| `- item one` (1st of 2) | Paragraph `item one`; `- item two` stays a list | – |
| `> quote line` | Paragraph `quote line` | – |
| `1. first` | Paragraph `first`. **The rest of the list is renumbered:** `2. second` is saved as `1. second` | Merges into the previous paragraph: `quote linefirst` |

## 3. Auto-pairing

**Steps:** In `hands/e3-pair.md` I ran four passes:
- **P1:** type each opener followed by `x`.
- **P2:** type opener, `x`, closer, `y` (tests typing over an auto-inserted closer).
- **P3:** type opener, Backspace, `z`.
- **P4:** select a word, then type a symbol (or press ⌘B).

Screenshots: `e3-phase1.png`, `e3-final.png`.

**Bytes**

| Test | `(` | `[` | `{` | `"` | `'` | `*` | `_` | `` ` `` | `~~` | `$` |
|---|---|---|---|---|---|---|---|---|---|---|
| P1 opener+`x` | `(x)` | `[x]` | `{x}` | `"x"` | `'x'` | `*x` | `_x` | `` `x `` | `~~x` | `$x` |
| P2 opener+`x`+closer+`y` | `(x)y` | `[x]y` | `{x}y` | `"x"y` | `'x'y` | `*x*y` | `_x_y` | `` `x`y `` | `~~x~~y` | `$x$y` |
| P3 opener, ⌫, `z` | `z` | `z` | `z` (`{`) | `z` | | | | | | |
| P4 select word + key | `(beta)` wraps | – | – | `"gamma"` wraps | – | `*` **replaces** the word | – | `` ` `` replaces | `~` replaces | – |
| ⌘B on a selection | `**zeta**` | | | | | | | | | |

- Brackets and quotes auto-close. Typing the closer **overtypes** it instead of doubling it. Backspace right after an opener deletes **both** halves.
- Markdown symbols (`* _ \` ~ $`) are **not** auto-paired here. That pairing is the opt-in `autoPairExtendSymbol` (default `!1`, frame.pretty.js:32581). The code adds `*\`~_` to the pair set only when that option is on, and `$`/`^` only when inline math or superscript is enabled (frame.pretty.js:44367-44371, 44414-44418).
- Rendering details:
  - `_x_y` stays literal (intraword `_` is not emphasis).
  - `*x*y` renders as italic x.
  - `$x$y` stays literal because the user has inline math off.
  - A lone `*x` shows a literal `*`.

## 4. Tables

**Steps:** In `hands/e4-table.md` I opened the Insert Table dialog with ⌘⌥T. It defaults to 3 columns × 4 rows (see `e4-insert-dialog.png`). Then:
- Tab / Shift-Tab between cells.
- Return in the last row.
- ⌘Return.
- Right-click → Table → Add Column After (`e4-context-menu-table.png`).
- A long sentence in one cell.

Screenshots: `e4-empty.png`, `e4-shift-tab.png`, `e4-enter-last-row.png`, `e4-long-cell.png`, `e4-added-column.png`.

**Bytes**
```
Table test$
$
| Name     | Kind |      | Notes                                                        |$
| -------- | ---- | ---- | ------------------------------------------------------------ |$
| pile     | app  | NEW  | A long sentence that keeps going to see how a table cell wraps text when it is much longer than the other cells in its row. |$
|          |      |      |                                                              |$
| last     |      |      |                                                              |$
| inserted |      |      |                                                              |$
$
afterEnter
```

**What happened**
- **Tab** moves to the next cell and wraps to the next row at the end of a row. **Shift-Tab** moves back. Both *select the whole content* of the target cell (`e4-shift-tab.png` shows `pile` highlighted).
- **Return in the last row** leaves the table. The caret goes to a new paragraph below and the table toolbar disappears.
- **⌘Return** inserts an empty row below the current row (also documented in `TypeMark/Docs/Table Editing.md`). ⌘⇧⌫ deletes a row.
- **Add Column After** puts the caret in the new column on the same row.
- **On screen**, the table is full width with content-sized columns. Long text wraps inside its cell and the row grows taller. There are no fixed column widths.
- **On disk**, pipes are padded so the columns line up. Each column's width is the widest cell, with a **minimum of 4 and a cap of 60**. Cells longer than 60 characters overflow without padding, which is why the `Notes` column breaks alignment. The code: `0===D&&(N[_]=4)`, `N[_]=Math.max(wcswidth(cell),N[_])`, `N[_]=Math.min(N[_],60)` (frame.pretty.js:1546-1552). It uses East-Asian-aware `wcswidth` and respects right/center alignment (1575-1584).
- The table is not padded when the user's own spacing exists. Cells carry `marginLeft`/`marginRight`, and an untouched table re-emits its `userText` (frame.pretty.js:1529-1530, 1568-1573). See §9.

## 5. Code fences

**Steps:** In `hands/e5-fence.md` I typed `before`, Return, ```` ```python ````, Return, `def f(x):`, Return, `return x`, Return, Tab, `y = 1`. Then I arrowed in and out of the fence.

Screenshots: `e5-fence-typing.png`, `e5-caret-first-line.png`, `e5-arrow-down-exit.png` (3 frames).

**Bytes** (after the arrow experiments typed into the language box, see below)
```
befo!re$
$
```AFTER$
def f(x):$
  return x$
^Iy = 1$
```$
$
Z
```

**What happened**
- **Highlighting is live** through CodeMirror's Python mode. The fence has a darker background, a monospace font and no visible ```` ``` ```` lines.
- **Language label:** a small box at the bottom right showing `python`, visible only while the fence is focused.
- **Auto-indent:** Return after `def f(x):` indents 2 spaces. Return after `return x` keeps 2 spaces; it does not dedent.
- **Tab inside the fence inserted a literal TAB.** On disk the line became `^Iy = 1`; the 2 spaces before it were replaced. On screen it looks the same as the 2-space indent.
- **↓ on the last code line** moves focus into the **language input** with its text selected (frame 1 of `e5-arrow-down-exit.png`). Typing there replaced `python` with `AFTER`, and highlighting switched off because the language is unknown. **A second ↓** leaves to the paragraph below.
- **↑ on the first code line** leaves to the paragraph above and keeps the caret's horizontal position: the `!` landed at `befo!re`, not at the end of the line.
- **A fence created at the end of the document gets an empty paragraph after it**, so the file ended with ```` ``` ```` + LF + LF before `Z` was typed. That means there is always somewhere to put the caret below the fence.

## 6. Focus mode and typewriter mode

**Steps:** I generated `hands/e6-long.md`: an H1 plus 40 paragraphs of 25-60 words each. I put the caret in paragraph 21 (60 × ↓), turned on View → Focus Mode, typed, turned on View → Typewriter Mode, pressed ↓ 4 times, typed again, then turned both off.

Screenshots: `e6-normal-mid.png`, `e6-focus-on.png`, `e6-sequence.png` (4 frames: focus+typing / typewriter just turned on / after 4 ↓ / typing), `e6-modes-off.png`.

**Focus mode**
- Every block except the caret's block is drawn in `--blur-text-color` (#C8C8C8 on light themes; a muted grey on Night). The current paragraph stays at full `--text-color`. The rules live in `base-control.css`:
  - `.on-focus-mode .md-end-block:not(.md-focus):not(.md-focus-container) *{color:var(--blur-text-color)!important}`
  - Images go to opacity .3.
  - Inside a code fence, only the *active CodeMirror line* stays bright.
- The highlight follows the caret block by block. The change is instant, with no fade.
- Turning it on shows a dismissible banner at the top: "**Focus Mode** has been turned on. You could turn it off from `View` menu", with a "Do not show this again" checkbox.
- Focus mode does not scroll anything. The caret paragraph stayed at the bottom of the viewport.

**Typewriter mode**
- Turning it on shows a similar banner. The view did **not** recentre straight away: paragraph 21 stayed at the bottom (frame 2).
- After the next caret move (↓), the caret line jumped to about the **vertical middle** of the window and stayed there while typing (frames 3-4).
- How it works: the mode injects `#write{padding-top:(H-lineH)/2 - lineH px; padding-bottom:0}` and `#write:after{height:(H-lineH)/2 + lineH px}` into `#write-style` after 100 ms, then calls `selection.typeWriterScroll` (frame.pretty.js:29282-29301). That padding is what lets the first and last lines sit in the middle too.
- Turning it off removes the padding and calls `scrollAdjust()`, which left the caret near the top of the view (`e6-modes-off.png`).
- The two modes combine: dimmed context plus a centred caret line.

## 7. Source code mode (⌘/)

Screenshots: `e7-source-mode.png`, `e7-back-to-wysiwyg.png`.

- The editor becomes a CodeMirror view of the raw markdown:
  - It keeps the **same proportional body font and width** as WYSIWYG mode (under Night).
  - Line numbers show only **every 5th line** (40, 45, 50) in a faint gutter.
  - The active line has a subtle highlight band.
  - A blue **"Source Mode ×"** pill sits at the top right.
  - Soft-wrapped paragraphs keep their wrapping.
- **The caret position is kept exactly in both directions.** I typed `<S>` in source mode, toggled back, and typed `<R>`. The file contains `...andMORE <S><R> over...`, so both landed at the same source offset. Scroll position was kept as well.

## 8. External edits

**Steps:** I opened `hands/e8-ext.md` (`# External`, `Line one.`) and ran three cases:
- (a) With a clean buffer, `printf '\nAppended from shell.\n' >> file`.
- (b) Same, with `Second external line.`.
- (c) Typed ` DIRTY` so the buffer was unsaved, then appended `Third external paragraph.` from the shell.

Screenshots: `e8-clean-reload.png`, `e8-dirty-append.png` (window dimmed), `e8-dirty-dialog.png`, `e8-reload-ok-then-undo.png`, `e8-second-undo-restores-dirty.png`.

| Case | Behaviour |
|---|---|
| Clean buffer (a, b) | **Silent reload within about 1-2 s.** No prompt, no "Edited" mark; the new text just appears. On macOS the clean path calls `bridge.callHandler("document.refreshContentFromDisk")` (frame.pretty.js:38226-38237). The Node build explicitly restores `scrollTop` (38258, 38275), but my test doc was too short to observe scrolling. **The caret is lost**, and keystrokes are ignored until you click. A single LF between two lines shows as a visible line break (`Appended from shell.` / `Second external line.`) |
| Dirty buffer (c) | The window dims and a sheet appears: "File content is changed by external applications. Reload content from disk ? You could undo this operation later via `Edit` → `Undo`." with Cancel / OK. On macOS this is a `confirm()` gated on `isDocumentEdited()` (frame.pretty.js:38226-38237); the Node build has the same text at 38207-38223 |
| OK pressed | The buffer is replaced with the disk version (` DIRTY` is gone, `Third external paragraph.` appears) and the title is clean |
| ⌘Z after OK | The 1st ⌘Z only marks the document as Edited, with no visible change. **The 2nd ⌘Z restores the pre-reload buffer** (` DIRTY` is back and the caret is at the end of it). Saving then *overwrites* the external addition. File after save: `...Second external line. DIRTY$` with no `Third external paragraph.` |

There is no merging. The choice is always all-or-nothing: disk or buffer. The reload is an ordinary undoable command tagged `"reload"` (frame.pretty.js:38378-38382).

## 9. Byte fidelity

**Steps:** I created `hands/e9-fidelity.orig` from the shell (copied to `e9-fidelity.md`). It contains:
- setext H1 and H2
- `*   ` bullets with a lazy continuation, plus a `+` bullet
- `__bold__` and `_em_`
- a trailing-two-space hard break and three blank lines
- soft-wrapped lines
- an unaligned `|a|b|` / `|-|:-:|` table
- a `1)` ordered list and a `***` hr
- an indented code block
- a trailing single space and literal TABs
- an HTML comment
- a reference link with its definition

I opened it in Typora (`e9-rendered.png`), then made a series of edits, saving and diffing after each one.

**What changed on disk**

| Edit | Diff |
|---|---|
| Append ` X` to the last line | **Only that line changed.** The other 42 lines are byte-identical: extra blank lines, trailing spaces, tabs, `__`, `*   `, `+`, `1)`, `***`, setext underlines, unpadded table, HTML comment, ref definition |
| Type `Q` inside table cell `22` | `\|1\|22\|` → `\|1\|22Q\|`, with **no re-alignment** of the table |
| Type `Q` at the end of `*   star bullet one` | Only that line changed; `*   ` was kept |
| Type `Q` at the end of the setext `Setext Two` | Only the text line changed; the `----------` underline was not resized |
| Type `Q` in the hard-break paragraph | Only the edited line changed; the `__bold__` line with its trailing 2 spaces was kept |
| Type inside `Tab^Iinside^Itext.` | `Tab^Iinside^IteQxt.`, tabs kept |
| Return after a `*   ` item, then type `new item` | New line `*   new item`: **copies the sibling's marker and spacing** |
| ⌘Return in the unaligned table, then type `5` | New row `\|5\|\|`: **matches the compact unpadded style** |
| Return in a `1)` list, then type `inserted` | `1) paren orderedQ` / `2) inserted` / `3) second`: **keeps `)` and renumbers** |

**Rendering of the odd syntax**
- `1)` renders as `1.`.
- The hard break shows a faint `↓` glyph.
- Single LFs render as line breaks.
- The extra blank lines are invisible.
- The HTML comment shows as blue monospace text.
- The reference definition shows as a styled `[r]: url "Title"` row.

[INFERENCE] Typora keeps each block's original source text and per-item patterns, and re-serialises only what the user structurally changed. Supporting evidence: the list `pattern` field `e.replace(/\d+/,"{0}")` (frame.pretty.js:54901-54903), the table `userText`/`marginLeft` (1529, 1568), and `X.wcswidth` padding only applied to cells that have no margins.

## 10. Undo granularity

**Steps** (`hands/e10-undo.md`), saving after every ⌘Z:

**Run A:** typed a sentence fast, then Return, then another sentence. The undo steps were:
1. Remove the whole second paragraph's text.
2. Remove the empty paragraph (the Return).
3. Remove the entire first sentence (66 characters typed in about 1.5 s).

**Run B:** `alpha beta ` – 1.5 s pause – `gamma delta ` – 4 s pause – `epsilon ` – ←← – `MOVED` – ⌘→ – ` bold:` – ⌘B – `B` – ⌘B – ` end`

| Press | File after this undo |
|---|---|
| 0 | `alpha beta gamma delta epsiloMOVEDn  bold:B end` (the second ⌘B *unbolded* `B` instead of ending the bold) |
| 1 | `…bold:B` |
| 2 | `…bold:**B**` (the un-bold step is undone) |
| 3 | `…bold:****` |
| 4 | `…bold:` |
| 5 | `alpha beta gamma delta epsiloMn ` (`OVED` and ` bold:` undone together) |
| 6 | `alpha beta gamma delta ` |
| 7 | `alpha beta ` |
| 8 | (empty) |

**Run C:** one continuous run of 89 characters over 9 s (about 100 ms per key). It was undone in **3 chunks** of about 37, 35 and 17 characters, i.e. about 3 s each.

**Rules, inferred from the runs and matching `addSnap`** (frame.pretty.js:88339-88380):
- Typing merges into the previous undo command only if it is the same block (`source === cid#type`) **and** less than **3 s** have passed since that command started.
- A pause doesn't split a group by itself; the 3 s limit counts from the group's start.
- Commands (⌘B, Return, paste, table operations and so on) call `undo.endSnap(true)` and always form their own step.
- Moving the caret does *not* seal a group. `M` merged with `epsilon`, and `OVED` merged with ` bold:`.
- The result is undo steps "about a phrase" in size during normal typing, never character by character and never a whole paragraph of long typing.

---

## What makes it feel good, from these observations

- **No mode boundary for inline syntax.** The markdown is always one arrow-press away. The reveal is triggered by caret adjacency, including both edges, so you can always reach and delete a marker. It never reveals things the caret isn't touching, which keeps the page calm.
- **Block syntax is fully hidden.** Structure is edited with keys instead: Space-triggered rules, Tab/Shift-Tab, Backspace removing one level at a time, Return on an empty item to exit. Headings are the one block that waits until you leave the line.
- **Forgiving exits.** Return in the last table row, ↓↓ out of a fence, and an automatic empty paragraph after a fence created at the end of the document all make it hard to get stuck inside a block.
- **The file stays the user's.** Hand-written markdown survives edits byte for byte, and new items copy the existing style. Only tables Typora builds itself get pretty-printed, with a sane cap of 4-60 columns.
- **Low-ceremony safety.** Clean buffers reload silently, dirty buffers ask, and even the reload can be undone. Undo steps are phrase-sized (a 3 s window).
- **Writing modes cost nothing.** Focus and typewriter are CSS classes plus padding. Source mode keeps caret and scroll, so toggling never loses your place.

## State restored

- Focus Mode and Typewriter Mode were toggled on, then off again. `defaults read abnerworks.Typora` now shows `isFocusMode = 0`, `isTypeWriterMode = 0`.
- Source mode was toggled on and back off. The sidebar was never touched.
- No preferences were changed. The "Do not show this again" banners were left alone.
- All of my scratch windows (e1…e10) are closed. Typora is still running, as it was before.
- The pre-existing `/tmp/typora-lab/lab.md` window is also no longer open. Main has been notified; the file itself is unchanged on disk.
