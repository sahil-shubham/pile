# How Typora works: notes from the source (Typora 1.14.10)

> Kept from the 2026-10-09 study. `frame.pretty.js` is Typora 1.14.10's `TypeMark/appsrc/window/frame.js` run through
> `npx prettier@3 --parser babel`; regenerate it to follow `L` references.

Primary source: `/tmp/typora-lab/frame.pretty.js`. Every `L1234` reference is a line number in that prettified file.
CSS references are selectors in `TypeMark/style/base-control.css` (abbreviated `bc.css`) or `base.css`.
Preference labels come from `TypeMark/page-dist/static/js/Preferences.*.js` (abbreviated `Prefs.js`).
Shortcuts were decoded from `Contents/Resources/Base.lproj/MainMenu.nib`, which is a NIBArchive. I wrote a small parser for it in scratch code.
Anything I guessed rather than read in the code is marked [INFERENCE].

---

## 0. The big picture

- The editor is a single `contenteditable` `<div id="write">` inside a scrolling `<content>` element (`bc.css: content{overflow-y:auto…}`, `#write{… padding-bottom:70px}`).
- A separate tree of `Node` objects sits behind the DOM. Each block-level node has a `cid` of the form `"n" + counter` (L86801-86803). Its DOM element has a matching `cid=` attribute and an `mdtype=` attribute, and `findElemById` uses `[cid="…"]` (L29215).
- **The DOM holds every source character. CSS hides the markup.** Inline markup becomes `<span class="md-meta">`, which is `display:none` until its span gets the `md-expand` class.
- Reading a block back means taking the DOM's `rawText()`, which is the text including the hidden meta spans. That gives the exact markdown source of the block (`store()`, L26786-26843).
- Rendering is a timed queue called the **brush** (module `2a`, L5991-6630).
  - Typing natively edits the DOM and queues the block's cid.
  - Every **200 ms** the brush re-parses each queued block from its `rawText` and swaps in the new HTML only if it differs. The interval rises to 500 ms in "busy mode".
  - It then restores the caret by text offset.

## 1. Document model and live preview

### 1.1 Node tree
- Block types (L86806-86828): `paragraph, heading, blockquote, fences, hr, def_link, def_footnote, table, raw_edit, meta_block, math_block, html_block, list, toc, iframe`, plus the container parts `list_item, table_row, table_cell, alert_title`.
- Inline types (L86832+): `strong, em, code, underline, escape, autolink, reflink, refimg, link, url, br, tag, comment, atag, imgtag, del, highlight, footnote, …`.
- Nodes are linked by `parent`, `before` and `after`. `NodeMap.allNodes` maps cid to node (L87612-87648). `editor.focusCid` is the leaf block holding the caret.
- **Leaf blocks keep their inline content as one raw markdown string** in the `text` attribute.
  - `store(cid)` copies `rawText(true)` from the DOM into `node.text` for paragraph, heading, raw_edit and table_cell (L26817-26829).
  - Fences, math and HTML blocks sync from their CodeMirror instead (L26801-26809).
- Block markup is **not text** in the DOM. List bullets, `>` and `#` are stored as node attributes:
  - `pattern`: the list marker, fence opener, hr text, heading pattern
  - `depth`, `style` (ul/ol/task), `checked`, `start`, `lang`
  - `ahead` / `tail`: blank lines before and after the block
  - `userIndent`, `prespace`, `markindent`, `isFixed` (ordered-list numbering)
  - For tables: `align`, `alignText`, per-cell `marginLeft`/`marginRight`, and `userText`
- DOM per block, from `toHTML` (L1855-2080):
  - `<p cid mdtype="paragraph" class="md-end-block md-p">`
  - `<hN class="md-end-block md-heading">`
  - `<tr class="md-end-block">`
  - `<pre class="md-fences mock-cm md-end-block">`
  - The `md-end-block` class marks a "leaf/focusable unit". Focus mode is built on it (section 2).

### 1.2 Inline DOM: every byte present, markup hidden
The inline renderer (`decorate`, L50572-50830) produces, for example:

| Markdown | DOM shape (abbreviated) |
|---|---|
| `**b**` | `<span md-inline="strong" class="md-pair-s"><span class="md-meta md-before">**</span><strong>b</strong><span class="md-meta md-after">**</span></span>` (L50632-50643) |
| `` `c` `` | same shape with `<code>`; leading/trailing spaces go into the meta spans (L50668-50688) |
| `[t](u "x")` | `md-inline="link"`: meta `[`, `<a>t</a>`, meta `](`, `<span class="md-content md-url">u</span>`, `md-content md-link-title`, meta `)` (L50776-50809) |
| `\*` | `md-inline="escape"`: a meta span `\` followed by the char (L50824-50829) |
| `<u>x</u>` | meta spans with class `md-raw-inline` around `<u>` (L50715-50720) |
| raw HTML tag | `md-inline="tag" class="md-tag md-raw-inline"`, always visible, monospace (L50756-50761; `bc.css .md-raw-inline{font-family:var(--monospace);opacity:.6}`) |
| `[^1]` | `<sup md-inline="footnote">` with metas `[^` and `]` (L50816-50823) |
| bare URL | `md-inline="url"`, just an `<a>` with no metas (L50701-50702) |

CSS that controls what you see (`bc.css`):
- `.md-meta{display:none;color:var(--md-char-color)}` and `.md-content{display:none;color:var(--meta-content-color)}`
- `.md-expand .md-meta, .md-expand .md-content, .md-empty .md-meta {display:inline}`. An **empty** pair such as `****` always shows its markers.
- `.md-raw-inline` is always visible, in monospace at 0.6 opacity. Inline HTML and `<br>` therefore always look like code.
- Inline math: `.md-expand .md-inline-math-container>.MathJax{display:none}` and `.md-expand … >script{display:inline}`. The rendered formula is swapped for its TeX source, and a preview floats in `#math-inline-preview-content` (L5946-5980).
- Images:
  - `.md-image.md-img-loaded:not(.md-expand)>.md-meta{display:none}`
  - `.md-expand.md-img-loaded>.md-meta{display:inline}`
  - The `![alt](src)` source appears **in addition to** the image, with a picture icon (`.md-image>.md-meta:first-of-type:before{content:"\e060"}`).

### 1.3 The exact reveal rule (`brush.expand`, L6225-6496)
- `expand` runs on every caret change. It is called from `refocus → expandOnDelay(10 ms)` (L6197-6203, L26918, L26948), after every brush pass (L6118), and on arrow-key keyup (L27886-27897).
- **Collapsed caret**:
  - Let `h = k(n)`, the **outermost** `[md-inline]` ancestor of the caret. `k` climbs all the way up (L6631-6634).
  - If the span has hidden characters (`0 < visibleText < text`) and the caret is at its visual start or end edge, then:
    - the span gets `md-expand`
    - the caret moves to the matching *outer* edge, i.e. after the closing `**` or before the opening one (`g()`, L6446-6482; L6350-6363)
    - Typing right after a bold word therefore lands outside the bold.
  - Otherwise the range is widened by one character to the left (`extendRange(r,-1)`), so a span the caret merely **touches** also expands. That span's outermost inline ancestor is expanded (L6364-6400).
- **Selection**: both the start span and the end span expand (L6401-6415). `v()` widens the selection to include whole spans whose markers sit at its edges (L6500-6593).
- Only one span (or the two selection ends) is ever expanded. Every pass begins with `$(".md-expand").removeClass("md-expand")` (L6410, L6416).
- `S()` adds `md-expand` to the span and `md-focus` to its `[cid]` block. It also marks the enclosing `li`/`tr` as `md-focus-container` when the block is the item's first child (L6604-6630).
- Nesting: in `[**a**](u)` with the caret inside `a`, the whole link expands. `.md-expand .md-meta` reveals the nested `**` too.
- **The caret inside a block, but not touching any span, reveals nothing.** Expansion is per inline span, never per block. This is the main difference from Obsidian-style "reveal the whole line".

### 1.4 Block markup while typing (`#`, `>`, lists, fences)
- **Real headings never show `#` by default.**
  - The heading's `#` lives in `depth`/`pattern`.
  - A focused h3-h6 gets a small level badge instead (`bc.css h3.md-focus:before{content:'h3'}` … `h6`, positioned at `left:-1.64rem`, 9px font, 1px border).
  - The `#`s come back only with the preference "Display source for simple blocks (including headings, etc.) on focus" (`auto_expand_block` → `File.option.expandSimpleBlock`, Prefs.js; L26912).
  - With that preference on, `UserOp.simpleExpand` turns the focused heading, link def or footnote def back into a *paragraph* containing its `toMark()` text. The caret is shifted by the `## ` length (L46788-46840).
- **Typing `# ` in a paragraph** (L54628-54691, L50576-50587):
  - The node stays a `paragraph` for now.
  - The brush renders its text with a "block-like" decoration: `<span class="md-block-like"><span class="md-blockmeta"># </span><span class="md-header-span">…</span>`, with `mdlike="h1"` on the `<p>` (L6697-6700).
  - Conversion to a real `heading` node happens in `simpleParse`, which fires when the caret **leaves** the block (`refocus` → L26924-26943, applied after a 50 ms timeout).
  - It also fires when the caret moves past the block-like prefix inside the block (L6283-6323).
  - `simpleParse` only runs if the text matches `/(^[<\u2013\u2014`~>#|\-+*1-9=\[])|\n\s*\S/` (L29186-29213).
- **Lists, quotes and tasks convert immediately on the brush tick** (`quickParse`, L54913-55027):

  | Typed at block start | Becomes |
  |---|---|
  | `> ` (also `〉 》`) | blockquote |
  | `- ` / `* ` / `+ ` | ul (marker saved in `pattern`) |
  | `- [ ] ` / `- [x] ` (also full-width `【】`) | task item |
  | `1. ` / `1) ` | ol (`start` saved if not 1) |
  | `[ ] ` inside a ul item | turns that item into a task |
  | `> [!note]` … `[!caution]` | GitHub alert (`enableAlert` defaults to true, L32575) |

  - In strict mode (`strictMarkdown`) these require the GFM spacing: `Be` needs a space after `#` (L54629, L54681), and the list regexes are at L54914-54920.
- Fences, `$$`, `|a|b|` and `---` are created on **Enter** (section 5).
- Blockquote `>` and list bullets are never text. They are CSS borders and `<li>` markers, regenerated from `pattern` on save.
- Raw HTML blocks and math blocks are `contenteditable=false` `.md-rawblock` elements.
  - Clicking one opens a CodeMirror source editor with the rendered preview (`.md-rawblock-on-edit`, `bc.css`; `htmlBlock.startEditing`, `mathBlock.startEditing`, L29541-29556).
  - A hover tooltip fades in (`animation:showRawBlockTooltip .5s`).

### 1.5 Keystroke → DOM → node sync
1. **beforeinput / keypress** (`selection.prepNode`, L16994-17218):
   - adds an undo snapshot (`undo.addSnap(cid, NONE)`)
   - queues the block in the brush (`brush.addToQueue`)
   - runs `handlePair` (auto pair), `PunctuationOp.handlerCh` (smart quotes and dashes) and `htmlBlock.autoCloseTagWhenInput`
   - Otherwise it does **not** prevent the default, so the browser inserts the character natively.
2. **input** (L28103-28172):
   - The snapshot flag is chosen from `inputType`: insert → `ADD`, deleteContent → `DELETE`, anything else → `REPLACE`.
   - The block is queued again.
   - A debounced scroll follows (section 3).
   - After 200 ms `syncChange` sends the block's HTML to the native side (L28166-28171).
3. **Brush tick** (`scheduleNext` with `interval=200`, L6023-6028):
   - Skipped while IME composition or a mouse press is active (L6063-6065).
   - For each queued cid it runs `quickParse(rawText)` (L6790-6800). If `blockChanged`, the block is replaced (L6729-6760).
   - Otherwise it compares new and old `innerHTML` after stripping cids/ids/classes (L6663-6705). The DOM is replaced **only if the markup actually differs**, so plain typing causes no DOM churn.
   - The caret is restored from text offsets adjusted by `cursorDiff` (L6713-6724, L6763-6768).
4. **Enter** forces a synchronous `brush.brushNode` before splitting (L29437).
5. **Busy mode** applies to big documents: more than 35 k characters (Mac), more than 1.5 MB of HTML, or more than 10 k nodes (L26563-26603).
   - The brush interval becomes 500 ms.
   - `#write` becomes `contenteditable=false`, and only the focused block is made editable (L28600-28631).

### 1.6 Serialization: regenerate the blocks, keep the inline bytes
- `getMarkdown()` returns `nodeMap.toMark()` plus an optional final newline (L29237-29246). In source mode it returns the CodeMirror value.
- `Node.prototype.toMark` (L1089-1643) **rebuilds** the file block by block:
  - **Inline text is written verbatim** from `node.text`. Paragraphs are split on `\n` (L1218-1250).
  - Blank lines between blocks are preserved through `ahead`/`tail` counts (functions `a()`/`s()`, L1117-1139).
  - Original markers are preserved through `pattern`:
    - list bullet `-`/`*`/`+`
    - `1.` vs `1)`
    - fence opener and closer (`patternEnd`)
    - hr text (default `------`, L1468)
    - heading pattern
    - footnote/link-def spacing (L1474-1516)
  - Original indentation is preserved through `userIndent`/`prespace`.
  - New blocks use the preferences: `headingStyle` (0 ATX, 1/3 setext, 2 closed `# x #`, L1190-1216), `ulStyle` (index into `["-","+","*"]`, L1086), `olStyle`/`isFixed` (all `1.` vs incrementing, L1296-1302), `indentSize` (default 2), `prettyIndent`, `indentByTab` (L1664-1686, L32566-32568).
  - Fences: a longer fence is chosen automatically if the code contains a run of backticks as long as the fence (L1409-1428).
  - Tables are covered in section 6.
  - A trailing empty paragraph marked `unholdable` (a temporary caret landing spot) is not written (L1120-1131).
- **Strict mode** (`strict_mode=1` for Sahil) changes parsing: GFM-style spacing is required (L54914-54920, L54681). The preferences note says the syntax preferences "only apply to quotes and lists created from menu bar or hybrid view" (Prefs.js, *Syntax Preference*).
- `preLinebreakOnExport` affects export/print only: "Preserve sequential whitespace and single line break" (L38809, L38839, Prefs.js).
- Net effect: an untouched file normally round-trips. Edits only normalise the block-level syntax they touch [INFERENCE: it is not a byte-preserving editor. A block's markers are re-emitted from `pattern`, so unusual spacing inside markers may be normalised once that block is rebuilt].

## 2. Focus mode (F8)

- Toggle: `toggleFocusMode` writes `File.isFocusMode`, persists it with `putSetting("isFocusMode")` and updates the menu check mark (L29264-29281).
- On: `body.on-focus-mode` is added (L29621-29627). Off: the class is removed (L29628-29634).
- The focused unit is **the leaf block holding the caret** (`md-end-block` + `md-focus`), or its row/item container. It is not a sentence or a line, except inside code.
  - `md-focus` is set by `refocus` (L26855-26911) and by `brush.expand` → `S()` (L6620-6630).
  - CSS (`bc.css`):
    ```
    .on-focus-mode .md-end-block:not(.md-focus):not(.md-focus-container) * {color:var(--blur-text-color)!important}   /* #C8C8C8 */
    .on-focus-mode li[cid]:not(.md-focus-container){color:var(--blur-text-color)!important}   /* bullets */
    .on-focus-mode .md-end-block:not(.md-focus) img, …task input {opacity:.2}
    .on-focus-mode #write img, #write svg {opacity:.3}; .md-focus img {opacity:1}
    .on-focus-mode .md-focus, .md-focus-container {color:var(--text-color)}
    ```
  - Units by block type:

    | Block | Focus unit |
    |---|---|
    | Paragraph / heading | that one block |
    | Table | the **row** (`tr.md-end-block`) |
    | List | the item's first paragraph plus its `li` bullet (`md-focus-container`, L6604-6619) |
    | Code fence / HTML block | the **active line** only (`.md-fences.md-focus .CodeMirror-code>:not(.CodeMirror-activeline) *` is blurred) |
    | Source-code mode | the active line (`#typora-source .CodeMirror-code>:not(.CodeMirror-activeline) *`) |

- **No transition.** Dimming is an instant colour swap; no `transition` rule touches these selectors.
- The dim is re-applied on every `selectionchange` (L27451-27463).
- It is temporarily lifted:
  - after clicking an outline item (`updateFocusMode(!1)`, L20400)
  - in focus + typewriter mode, while wheel-scrolling or drag-scrolling (`exitFocusMode` after 100 ms, L28506-28510, L29044-29107)
  - The next caret move re-dims, so you can scroll and read the whole page without leaving the mode.
- Menu: View → Focus Mode. Key equivalent `\uF70B` (F8) in MainMenu.nib, decoded mask `0x100000` [the docs and common usage say F8].

## 3. Typewriter mode (F9)

- `setTypeWriterMode` (L29282-29315):
  - adds `body.ty-on-typewriter-mode`
  - after 100 ms, injects into `<style id="write-style">`:
    ```
    #write { padding-top: (H - lineH)/2 - lineH px; padding-bottom: 0 }
    #write:after { height: (H - lineH)/2 + lineH px }
    ```
    Here `H = content.clientHeight` and `lineH = defaultTextHeight`, which is parsed from `#write p` line-height (L16746-16755).
  - The **padding trick** means the first and last lines can sit at screen centre. `#write{transition:.4s padding-top ease-out}` (`bc.css`) makes the top padding *animate* in.
  - First/last block margins are zeroed (`.ty-on-typewriter-mode #write>[cid]:first-child{margin-top:0!important}`).
- Centering math (`selection.typeWriterScroll`, L18447-18489):
  ```
  delta = caretRect.top - H/2 + lineH/2
  if |delta| > 2: content.scrollTop += delta        // instant
                  (or jQuery animate 120ms "swing" when a callback is passed)
  ```
- When it runs:
  - **While typing**: the `input` handler debounces it to `20 ms × 10 on Mac = 200 ms` after the last input, or 2 s in busy mode. It is instant, with no animation (L28153-28163).
  - The caret line therefore drifts down while you type a burst and then snaps back to centre when you pause [INFERENCE about the perceived effect].
  - **Arrow keys / Enter**: `scrollAdjust()` defers to `typeWriterScroll` when typewriter mode is on (L18494-18495). Enter also calls `lockNativeScroll` (L29475).
  - **Clicks**: these only re-centre if the preference "Always keep caret in middle of screen when typewriter mode is enabled" is on. That is `no_mid_caret` inverted into `File.option.scrollWithCursor` (Prefs.js; case 50 → `File.option.scrollWithCursor = !n`; default false, L32584).
    - The click path animates 120 ms, then calls `refocus` (L28973-28979).
    - Programmatic `setRange` re-centres 180 ms later (L16895-16899).
  - **Code fences**: CodeMirror `cursorActivity` calls `typeWriterScroll(cm.cursorCoords())`. It is deferred until mouseup if the mouse is down (L4888-4912).
  - Search hits are centred instead of edge-scrolled (L10946-10958).
- **Mouse wheel**:
  - `lockNativeScroll` installs a non-passive wheel blocker after every programmatic scroll. It is removed once `isScrolling()` (any scroll within the last 60 ms) goes quiet, polled every 100 ms (L18430-18446, L29109-29115). This keeps a trackpad flick from fighting the auto-scroll.
  - Wheel scrolling never re-centres by itself. The free scroll position holds until the next keystroke.
- Jump to Top/Bottom (`⌘↑`/`⌘↓`) skips its 100 ms animation in typewriter mode (L18381-18389, L18415-18427).

### Normal (non-typewriter) scroll-to-caret, for comparison (`scrollAdjust`, L18490-18615)
- If the caret is above `scrollTop + titlebar` (30 px in seamless mode), it scrolls to leave **140 px** of margin above.
- If the caret is below `viewport − 140`, it scrolls to leave 140 px below. The margin is 70 when a margin argument is passed.
- When the target block is a diagram or math block, its bottom edge is used.
- Scrolling to a specific element (outline/search) uses a 500 ms "swing" animation (L18591-18600).
- Deletions do **not** trigger scroll-adjust (L28159).
- Drag-selecting past the edge auto-scrolls linearly at 256 px/s (L29395-29405).
- CodeMirror fences use `cursorScrollMargin: 60` (L5251).

## 4. Auto pair (`UserOp.handlePair` / `surroundPair` / `tryRemovePairStart`, module `61`, L44128-44434)

- Pair map: `( [ { " ' ~ ^ = * ` $ _` → `) ] } " ' ~ ^ = * ` $ _` (L44138-44151).
- Preferences (Prefs.js "Auto Pair"):
  - "Auto pair brackets and quotes" = `!no_pairing_match` → `File.option.noPairingMatch` (default false, L32580)
  - "Auto pair common Markdown syntax" = `match_pari_markdown` → `File.option.autoPairExtendSymbol` (default false, L32581). It is greyed out when the first preference is off.
- Typing an **opener** `[ ( {`:
  - It pairs only if the next character is whitespace, a bracket, a quote, `` ` ``, `>`, `$` or end of text (`!/[^\[\]{}()"'\s`>$]/`, L44245-44254).
  - The pair is inserted as `"(" + ")"` with the caret between. It takes two undo snaps, `ADD` then `REPLACE` (L44332-44353).
- Typing a **closer** `] ) } ' "` when the same character is next: the caret steps over it (L44169-44176).
- **Quotes `' "`**:
  - They pair only when the previous character is not a word letter (Latin/Cyrillic/accents) and not one of `. ? , ! : ~ ) ]`, there is no preceding backslash, and a quote-balance scan says we are not closing an open quote (L44177-44243).
  - In an empty block they always pair.
  - With smart quotes on, the pair becomes the user's curly pair, and typing the closing curl steps over it (L44189-44209).
- **Markdown symbols** `* _ `` ` `` (+ `$` if inline math is on) need `autoPairExtendSymbol` (L44255-44320). They are skipped:
  - inside `<code>` (except `` ` ``) or math `<script>` (except `$`)
  - after `\`
  - inside `$…$`
- More markdown-symbol rules:
  - If the next character is the same symbol, the caret steps over it. `**`/`__` has a special case for leaving strong/em (L44287-44297).
  - They pair if the previous character is whitespace and the next is not a word character. They also pair when the count of that symbol before the caret is even.
  - `_` inside `a_b` words is ignored (L44299-44319).
  - Typing ```` `` ```` + `` ` `` counts as opening.
- **Wrap selection** (`surroundPair`, L44356-44405):
  - With a non-collapsed selection inside one leaf block, typing `{ ( [ " '` wraps it. So do `* ` ~ _` with the extend preference, `$` with inline math, `^` with superscript and `=` with highlight.
  - The selection is preserved inside the pair. Smart quotes get curled.
  - It is called from `prepNode` before any delete-selection (L17022-17025).
- **Backspace deletes the pair**: `tryRemovePairStart` (L44407-44433). When the deleted character is an opener (or a curly opener) and the next character is its partner, the deletion range is widened by one. It does not apply when the caret is in an `.md-before`/`.md-after` meta (L44411-44412). It is called in `backspaceHandler` (L44965).
- Code fences use CodeMirror's `autoCloseBrackets`/`autoCloseTags`, driven by the same `noPairingMatch` (L5246-5247).
- Lists created from `* ` with auto pair on: the auto-inserted closing `*` is stripped (L54904-54907).

## 5. Input rules and smart typing

### 5.1 On-the-fly (brush tick, ~200 ms): lists, quotes, tasks, alerts
See the table in section 1.4 (`quickParse`, L54913-55027).

### 5.2 On Enter (`pressReturn`, L29420-29560 → `Node.breakOn`, L2146-2440 → `Node.splitAt`, L2556-2693)
- Before anything else, Enter re-renders the block synchronously (`brush.brushNode`, L29437). It also deletes any selection.
- **The paragraph text before the caret is re-parsed as markdown** (`parseFrom({skips:{enableStartMatch:true}})`, L2635-2644). That turns the following into real blocks:
  - ` ```lang ` / `~~~` → fenced code. Regex `/^( *(`{3,}|~{3,}|·{3,})[ \t\u00A0]*)([^\n`]+)? *$/`, L54694. The caret goes into CodeMirror.
  - `$$` → math block. The editor opens via `mathBlock.startEditing` (L29533-29545).
  - `|a|b|` → table. Header regex `fe = /^ *\|([^\|]+\|.+)\|\s*$/`, L52542; documented in `Docs/Table Editing.md` "write down a table header … And then press Return".
  - `---` / `***` → hr (`we`, L52551).
  - `[TOC]` → TOC (`be`, L52550).
  - HTML open tag → HTML block (`htmlBlock.startEditing`, L29546-29556).
  - `---` as the **first** block → YAML front matter (`f()`, L2349-2373).
- Enter in a list item makes a new sibling item. A task item's new sibling starts unchecked (L2653-2687).
- **Enter on an empty item or quote line exits one level** (`upStream`). Conditions: offset 0, empty text, no modifier (`m()`, L2375-2439).
- Enter in an empty footnote definition turns it into a paragraph (L2377-2403).
- **Shift+Enter** in a paragraph inserts a soft line break `\n` in the same paragraph (L2193-2194, L2222-2320). In a table cell it inserts `<br />` (L29510, L49090).
- **⌘Enter**:
  - in a table: add a row below (L49092-49097)
  - at the end of a code fence's last line: insert a paragraph after it (L5078-5093)
  - in a list item: a plain split without starting a new item [INFERENCE from `!r` checks at L2188]
- `⌃O` on Mac behaves as Enter (open line) (L27823-27828).
- Smart split keeps inline formatting balanced. Splitting inside `**bold**` closes the left half and re-opens the right half with the right markers (`smartSplit`, L2460-2555).

### 5.3 Tab / Shift-Tab (keydown, L27737-27775)
1. `UserOp.moreIndent` / `lessIndent`: in lists this nests or un-nests the item.
2. Otherwise, in a table: next/previous cell (section 6).
3. In link/footnote defs: jump between the name, url and title fields.
4. Otherwise insert a literal `\t` (Shift-Tab does nothing).

### 5.4 Backspace at a block start (`backspaceHandler`, L44476-44760, L44860-44900)
Mid-text Backspace is native, followed by a brush re-render (L44993-45004). At offset 0 a chain runs, and the first handler that returns a result wins (L44732-44740):
1. Table cell: move to the previous cell. In an empty table, delete the table (`b`, L44710-44727).
2. Previous block is `hr` or empty, or the previous empty list item: delete *that* block (`v`, L44688-44709).
3. Task item: drop the checkbox and become a normal item (`W`, L44454-44475).
4. First block in a quote/list item: lift it out one level (`V` → `upStream`, L44476-44493).
5. `tryConvertListItemToUpperParagraph`.
6. Heading, link def, footnote def, front matter or fence: **become a paragraph** (`backToParagraphBeforeDelete`, L87649-87655; `w`, L44728-44731). Backspace at the start of an `## H` simply unheadings it.
7. Otherwise merge into the previous block (L44741-44760).

- If the block before is an `hr`/TOC, the first Backspace **selects** it and a second one deletes it (L44884-44900).
- A code fence that is empty or single-line with the caret at 0:0 reverts to a paragraph (L5025-5033, L5065-5077).
- `⌘⌫` expands the block's markup, extends the selection to line start, then deletes (L27802-27809).

### 5.5 Smart punctuation (`PunctuationOp.handlerCh`, L91198-91300)
These run only when `smartDash`/`smartQuote` are on (default off, L32610-32611) and `convertSmartOnRender` is off.
- `-` after `-` → `–`, or `—` if `twoHyphensToEm` is set. `-` after `--`/`–` → `—` (L91269-91276).
- `.` after `..` → `…` (L91277-91281).
- `'`/`"` become opening or closing curly quotes, depending on whether the preceding character is start, whitespace or a bracket/dash. Typing at the same spot twice flips the choice (L91199-91209, L91258-91288).
- Each substitution is two undo snaps (`ADD` then `REPLACE`, L91236, L91256), so ⌘Z first reverts just the substitution [INFERENCE].
- An escaped `\-` / `\.` / `\'` is never converted.
- Alternative "Convert on Rendering" mode: you type and save ASCII, and the display shows curly quotes and dashes (Prefs.js text).

### 5.6 Other completions
- `:word` → emoji autocomplete (L6165-6179). Disable with `noEmojiAutoComplete`.
- Typing ` ```` ` then text gives fence-language autocomplete on `.md-lang` (L6142-6164).
- `$` / `$$` with inline math on opens an inline-math preview popup (L6180-6193).
- HTML tags auto-close (`htmlBlock.autoCloseTagWhenInput`, L17198-17205).

## 6. Tables

- Model: `table` → `table_row` → `table_cell`. Each cell is a leaf with inline `text`.
  - The table node holds `align[]`, `alignText[]` (the original `:---:` strings) and `style` (`npTable` = no outer pipes).
  - Each cell keeps `marginLeft`/`marginRight` (its original padding) (L53228-53260).
- DOM: `<figure><table class="md-table">`. Header cells are `th`, others `td`; `tr` is the `md-end-block` (L1994-1998).
- Keys (`tableEdit.keydownHandler`, L49080-49102; `pressReturn`, L29509-29520):

  | Key | Action |
  |---|---|
  | Tab / Shift-Tab | Next/previous cell, wrapping across rows. Header → first body cell. **Tab in the last cell adds a row** (L49103-49170). The target cell's whole text is selected (`selectAllElem`). |
  | Enter | Move to the cell **below** in the same column. On the last row, move out of the table (`moveToBelowCell`, L49172-49189). |
  | ⌘Enter | Add a row below (L49092-49097) |
  | Shift-Enter | Insert `<br />` |
  | ⇧⌘⌫ | Delete row (MainMenu.nib "Delete Row") |
  | ⌥↑ / ⌥↓ | Move row ("Move Row Up/Down"). ⌃⌘↑↓←→ move the table row or column. |
  | ⌘←/→ | Line start/end, which means first/last cell of the row (L18346-18353) |

- Columns: added from the context menu or toolbar (`addCol`/`deleteCol`, L49207-49212). The toolbar has a size grid (`table.md-grid-board`) and alignment buttons (`Docs/Table Editing.md`).
- Alignment writes `style="text-align:…"` on cells and updates `alignText` (L3010-3030).
- **Writing markdown** (L1528-1603):
  - **The original text is kept verbatim** (`userText`) until the table is structurally changed. `tryResetTable` clears it on align, row or column edits (L1529-1530, L3079-3085, L49303).
  - On rebuild, column width is `max(wcswidth(cell))`, minimum 4 and **capped at 60** (L1546-1553). Cells are padded to that width. Right and centre alignment pad on the left or both sides (L1574-1584).
  - Cells that still carry their original `marginLeft`/`marginRight` keep their own spacing instead (L1567-1573). Mixed tables therefore stay mostly as the user wrote them.
  - The delimiter row is `| --- |` or `:---`/`---:`/`:--:` at the padded width (`te()`, L1095-1103; `O()`, L1146-1176).
  - `npTable` style drops the outer pipes (L1556, L1588-1597).
  - `|` inside a cell is escaped as `\|`, except inside code spans or `$math$` (L1644-1663).
- Width and overflow (`base.css`):
  - `figure{overflow-x:auto}`, `table{width:100%; border-collapse:collapse}`, `td{min-width:32px}`
  - `bc.css .md-table{white-space:pre-wrap}`
  - Long cells **wrap**, and very wide tables scroll horizontally inside their figure.
- Pasting multi-line or `|`-separated text into a cell spreads it across cells and rows (L46094-46168). Pasting a table into a cell fills cells (L45864-45949).

## 7. Code fences (CodeMirror 5)

- Lazy:
  - Fences first render as a static `<pre class="md-fences mock-cm" contenteditable=false>` (L5626-5640).
  - The first **8** get a real CodeMirror, or 30 without IntersectionObserver. The rest upgrade when scrolled into view, delayed while the user is actively scrolling (L5391-5424, L5443-5454).
- Options (L5239-5258):
  - `lineWrapping: !noLineWrapping`
  - `lineNumbers: showLineNumbersForFence` (preference, default off)
  - `styleActiveLine: true`
  - `autoCloseBrackets/Tags: !noPairingMatch`
  - `indentUnit = tabSize = codeIndentSize` (default 4, L32568)
  - `cursorScrollMargin: 60`, `viewportMargin: ∞`, `scrollbarStyle: "null"`
  - `theme: " inner null-scroll"`, so themes target `.cm-s-inner`
  - `lineWiseCopyCut` preference
- Language label: `.md-fences-adv-panel`/`.ty-input` lang input with autocomplete. Mode comes from `getCodeMirrorMode(lang)` (L5235).
  - A new fence without a language can use `defaultCodeLang` (L32636-32639).
- **Caret crossing the boundary** (`onKeyDown`, L4959-5061):
  - ↑ on line 0 or ↓ on the last line (no modifiers) leaves the fence through `selection.moveUpOrDown`.
  - ← at 0:0 and → at end of document jump out to the previous or next block.
  - PageUp/PageDown at the extremes also leave the fence.
- **Arrowing into a fence** from prose enters CodeMirror at the matching edge (L19400-19416).
- If there is no block before or after a fence, table, hr or math block, Typora inserts a temporary empty **"unholdable" paragraph** so the caret always has somewhere to go (`addUnholdable`, L17839-17878). It is not saved while empty (L1120-1131).
- ⌥↑ / ⌥↓ move lines (`moveRowUpKey`/`moveRowDownKey` → `moveLineUp/Down`, L4964-4971).
- Tab is CodeMirror's own indent at `codeIndentSize`.
- Fence edits feed `fences.syncToNode` on `store` (L26804-26806). The serializer re-emits the original fence `pattern`/`patternEnd` (L1385-1433).
- Focus mode blurs every line except the active line (section 2). `.md-fences-advanced:not(.md-focus) .CodeMirror{display:none}` swaps diagrams and math fences to their preview when unfocused (`bc.css`).

## 8. Undo (`UndoManager`, module `1a`, L87664-88590)

- A command is `{undo:[ops], redo:[ops], source, date}`.
  - Ops: `replace` (whole-node JSON snapshot by id), `insert`/`remove` (node arrays with before/after anchors), `wrap`/`unwrap`, `attr`, `cursor` (`{id,start,end}` text offsets in the block's raw text), `fences-pos`, `reload` (whole document, used for reload-from-disk) (L88382-88470).
- **Granularity** (`addSnap`, L88339-88381):
  - Typing in one block with the same flag (`cid#ADD` / `cid#DELETE`) **coalesces into the previous command**, provided that command started **less than 3 s** earlier (`new Date() - r.date < 3e3`) and the flag is not `REPLACE`.
  - Groups are therefore bursts of up to ~3 s within one block.
  - `REPLACE` (pairs, smart punctuation, autocorrect) always starts a new step.
  - Switching between inserting and deleting also starts a new step.
- `endSnap` closes the group. It is called when:
  - focus moves to another block (`refocus`, L26886)
  - Enter is pressed (L29434)
  - a pair or punctuation op runs
  - any structural change happens
- **Undo across re-renders**: undo never replays DOM mutations.
  - It restores node JSON, regenerates that block's HTML, then restores the caret from the `cursor` op's block-relative offsets.
  - Live-preview re-renders and DOM churn are invisible to undo.
  - Structural ops (split, merge, list nesting) are single commands with the cursor pushed on both sides (e.g. L2183-2219, L44486-44492).
- The stack is JSON-serialisable (`storeToJson`/`restoreFromJson`, L87687-87700), so undo survives tab/document switches. Reloading from disk is undoable ("You could undo this operation later via `Edit` → `Undo`", L38210-38216).

## 9. Paste and copy

### Copy (`copyHandler`, L45440-45460, L46640-46678)
- Writes three flavours:
  - `text/html`: rendered HTML, exported without styles
  - `text/plain`
  - `text/markhtml`: Typora's internal block HTML with `data-copy-from-path`
- `text/plain` is **the markdown source** if `copy_markdown_by_default` is on (Sahil: on). Otherwise it is the rendered plain text (`(File.option.copyMarkdownByDefault ? g : m)`, L45578, L46651-46653).
- ⇧⌘C "Copy as Markdown" always copies source.
- `lineWiseCopyCut`: ⌘C or ⌘X with no selection copies the whole line (Prefs.js).
- HR / math / source-mode special cases: L45588-45596.

### Paste (`pasteHandler`, L45807-45858, `t()` L46413-46470)
Priority order:
1. **`text/markhtml`** (from Typora itself) → exact node reconstruction (`g(d,p,c,n,R)`, L46442-46450).
2. **`text/html`** → `parseHTML` → node tree. HTML is **converted to markdown blocks and inlines**, with `baseUrlInClipboard` used to resolve relative links (L46451-46456).
3. **Plain text** (`y`, L46066-46300):
   - Single line: inserted inline.
   - Multi-line: parsed as markdown blocks and spliced in by splitting the current block (`splitAt`, L45998).
   - The first and last pasted paragraphs merge with the surrounding text (`b()`, L46024-46065).
   - Pasted list items are grouped into lists (L46305-46329).
4. **Files or image data** → `O()` (image insert/copy) (L46457-46468).

- Inside code, `<pre>`, link-definition URL/title fields: text only (L46424-46441).
- ⇧⌘V pastes as plain text (`pasteAsPlainText`, L27294-27304).
- **⌘K / Hyperlink**: wraps the selection as `[sel](…)`. If the clipboard holds a URL (or something path-like under 256 characters) it is used as the href; otherwise you get `]()` with the caret inside. Images use the same logic with an image-URL check (L42310-42335, L42137-42145).
- A URL in the text auto-links on render (`md-inline="url"`) unless `noAutoLink` is set (L32634).
- **Images** (`Docs/Use Images in Typora.md`; Prefs.js `image_save_location`):
  - Options: "No special action", "Copy image to current folder (./)", "Copy image to ./assets", "Copy image to ./${filename}.assets", "Upload image" (iPic/PicGo/custom), "Copy image to custom folder".
  - A front-matter key `typora-copy-images-to:` overrides the global setting.
  - Further options: `use_relative_path_for_img`, `relativePathWithDot`, and whether to apply to local or web images (`applyImageMoveForLocal` default true, `applyImageMoveForWeb` default false, L32599-32600).

## 10. Navigation

### Default macOS shortcuts (from MainMenu.nib)

| Action | Key | Action | Key |
|---|---|---|---|
| Paragraph | ⌘0 | Heading 1-6 | ⌘1…⌘6 |
| Increase / Decrease heading | ⌘= / ⌘- | Strong / Emphasis / Underline | ⌘B / ⌘I / ⌘U |
| Code | ⌃\` | Strike | ⌃⇧\` |
| Highlight | ⇧⌘H | Inline Math | ⌃M |
| Hyperlink | ⌘K | Insert Image | ⌃⌘I |
| Clear Format | ⌘\\ | Comment | ⌃- |
| Code Fences | ⌥⌘C | Math Block | ⌥⌘B |
| Insert Table | ⌥⌘T | Quote | ⌥⌘Q |
| Ordered / Unordered list | ⌥⌘O / ⌥⌘U | Task List / Toggle task | ⌥⌘X / ⌃X |
| Indent / Outdent | ⌘] / ⌘[ | Horizontal Line | ⌥⌘- |
| Footnotes / Link Reference | ⌥⌘R / ⌥⌘L | Source Code Mode | ⌘/ |
| Select Styled Scope | ⌘E | Delete Styled Scope | ⌥⇧⌘E |
| Select Word / Delete Word | ⌘D / ⇧⌘D | Select Line/Sentence | ⌘L |
| Delete Line/Sentence | ⌥⇧⌘L | Select / Delete Block | ⌥⌘P / ⌥⇧⌘P |
| Jump to Top / Bottom | ⌘↑ / ⌘↓ | Jump to Selection | ⌘J |
| Line start / end | ⌃A / ⌃E | Find / Find & Replace | ⌘F / ⌥⌘F |
| Find Next / Prev | ⌘G / ⇧⌘G | Replace Next | ⌥⌘E |
| Search (in folder) | ⇧⌘F | Open Quickly | ⇧⌘O |
| Toggle Sidebar | ⇧⌘L | Outline / Articles / File Tree | ⌃⌘1 / ⌃⌘2 / ⌃⌘3 |
| Focus / Typewriter | F8 / F9 (`\uF70B`/`\uF70C`) | Add Row Below / Delete Row | ⌘↩ / ⇧⌘⌫ |
| Move Row Up/Down | ⌥↑ / ⌥↓ | Move Table Row/Col | ⌃⌘↑↓←→ |
| Copy as Markdown | ⇧⌘C | Paste as Plain Text | ⇧⌘V |
| Zoom In/Out/Actual | ⇧⌘= / ⇧⌘- / ⇧⌘0 | Reopen Closed File | ⇧⌘T |
| Full Screen | ⌃⌘F | Check Document Now | ⌘; |

- Remapping works through macOS App Shortcuts (`Docs/Custom Shortcut Keys.md`). In-JS defaults such as `moveRowUpKey` go through `KeyMaster` (L26987-26996).

### Outline (sidebar and TOC)
- Built from `nodeMap.toc` (L20656-20660).
- Clicking an item scrolls without moving the caret. It calls `scrollAdjust(heading, 10)`, a 500 ms swing animation that puts the heading 10 px below the titlebar, and temporarily lifts the focus dim (L20390-20404).
- The active heading follows scroll: `highlightVisibleHeaderWithDelay`, 100 ms after scroll or wheel, 200 ms in busy mode (L20647-20655).
- Items can be collapsed (`.outline-expander`, L20380-20389; preference `can_collapse_outline_panel`).

### Find / replace (`#md-searchpanel`, L10025-10130)
- Incremental search on each `input`, IME-safe: it waits for `compositionend` plus 100 ms (L10093-10112).
- Enter → next match, Shift-Enter → previous. Tab moves to the replace field. Esc closes and leaves the caret on the hit.
- Hits are capped at **5000** (`MAX_HITS_COUNT`, L10025).
- Hits inside hidden markup are force-revealed (`bc.css .md-search-expand .md-meta{display:inline!important}`).
- Search also covers fences that have not yet been upgraded to CodeMirror (`isFutureCm`, L5282-5300). The current hit is scroll-centred (L10944-10965).
- Options: `caseSensitive`, `wholeWord` (L32618-32619).

### Quick Open (⇧⌘O)
- The native side does the indexing and querying (`quickOpen.query`, `reindexFolderIfNeeded`, `cacheRecentFiles`, L12906-12925).
- Results are grouped into folder and recent lists (L12824-12825).
- Scoring favours prefix and word-boundary matches, with diacritics removed (`U()`, L12894-12905). Recency (`d`) breaks ties (L12881-12886).

### Sidebar
- Has file tree and articles-list modes (`useTreeStyle`, `sortType`, L32593-32595).
- Native file-change notifications refresh it (`library.onFileChanges`, L21847-21848, L23668).
- Folder search input (`#file-library-search-input`, L20234). Filter preferences (`treeFileFilterMode`, `showHiddenFiles`).

## 11. Other things that shape the feel

- **Click in empty space** (`forceClick`, L29116-29172): a click in the margin or below the text probes down (then up) in 20 px steps for the nearest block. The caret goes to its start or end, depending on which side of the column you clicked.
  - A click to the right of a paragraph's last line puts the caret at the paragraph end (L29073-29096).
- **Vertical caret movement** is custom (`moveUpOrDown`, L17778+):
  - It keeps a "global column" across blocks (`clearGlobalColumn`, L16743).
  - It skips into and out of fences, tables, math and hr.
  - It creates "unholdable" landing paragraphs where needed (section 7).
- **⌘-click opens links.** A plain click on a link shows a one-time hint: "You can press ⌘ + Click to open links…" (L29004-29024).
- **Word count**: it updates per block (`wordCount.quickUpdate(cid)` on input and refocus, L28164, L26919). Reading time uses **382 words/min** (`wordsPerMinute`, L32625, L11161-11210). An "always show word count" preference exists.
- **Auto-save on Mac**: this is native NSDocument autosave (`Docs/Auto Save…`).
  - The JS pushes the full markdown to native via `syncFullContent`, debounced **500 ms** (L29322-29330, L29411-29418).
  - Per-block `syncChange` follows 200 ms after typing stops (L28166-28175).
  - Windows/Linux use a timer (`autoSaveTimer`, default 5 min per the docs) plus a 10-min backup (`setInterval(i, 6e5)`, L38652-38657).
- **External file change** (L38195-38281):
  - If the file on disk equals `savedContent`, the change is ignored.
  - If you have no unsaved edits, it **reloads silently**, keeping the scroll position (L38258-38278).
  - Otherwise it asks "File content is changed by external applications. Reload content from disk?", and the reload can be undone.
- **IME safety**: the brush and `expand` pause during composition (`isIME`, L6063, L6231, L26856). Search waits for `compositionend`.
- **Theme hooks**: `#write` is the content column. Blocks carry `md-focus`; inline spans carry `md-expand`.
  - Colour variables: `--md-char-color` (#C7C5C5, markers), `--meta-content-color` (#5b808d, URLs), `--blur-text-color` (#C8C8C8, focus mode), `--heading-char-color`, `--select-text-bg-color` (`bc.css :root`).
- **Busy mode** (large documents) trades responsiveness for safety: a 500 ms brush and per-block editing (section 1.5).
- **Animations are sparse and short**:
  - 0.4 s sidebar/content slide (`#typora-sidebar,content,titlebar{transition-duration:.4s}`)
  - 0.4 s typewriter padding
  - 120 ms typewriter recentre when clicking
  - 500 ms outline jump
  - 100 ms top/bottom jump
  - 0.25 s dropdown fade
  - Typing itself never animates.
- Minor observation: `lazyFireEvent_` is meant to debounce `post-scroll`/`post-wheel`, but it never stores its timer, so the event just fires 100 ms after every scroll event (L29173-29180).

## 12. Takeaways for pile [INFERENCE]
1. Keep **every source byte in the view model** and hide markers with styling. Reveal only the **outermost inline span touching the caret**. Never reveal a whole line or block.
2. The block model owns block syntax as attributes plus the original `pattern`. Leaf blocks own raw inline text. Serialise by regenerating blocks and copying the inline text verbatim.
3. Re-render the **current block only**, on a short timer (~200 ms). Diff before swapping and restore the caret by text offset.
4. Convert typed block syntax lazily:
   - lists and quotes immediately
   - headings when the caret leaves the prefix or the block
   - fences, tables and math on Enter
5. Backspace at a block start always "demotes" one step (heading → paragraph, item → outdent, task → item) before merging.
6. Undo stores node snapshots plus block-relative caret offsets. Coalesce per block, per edit kind, within 3 s.
7. Typewriter mode needs symmetric padding of half the viewport, plus an instant re-centre after a ~200 ms typing pause. Block wheel input briefly after programmatic scrolls.
8. The focus-mode unit is the leaf block, or the line inside code. Dim with a colour swap and no fade.
