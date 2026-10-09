# Muya (MarkText's editor engine) as a blueprint for a Typora-model block editor in GPUI

Researched 2026-10-09. All `file:line` references are to the shallow clone
`/tmp/blockeditor/marktext` at commit `2642c83` (2026-10-09), path prefix `packages/muya/` unless stated;
browse online at `https://github.com/marktext/marktext/blob/2642c83/packages/muya/<path>`.
Probes I ran are saved in `/tmp/blockeditor/muya-{roundtrip,reveal,scale}.spec.ts` (they need to be copied into
`packages/muya/src/__tests__/` before running; I removed them from the clone afterwards).

## 0. Summary

- **Which repo:** the engine now lives in the MarkText monorepo as `packages/muya` (`@muyajs/core` 0.2.0, TypeScript).
  The standalone `marktext/muya` is **archived**; its README says "This repository has been migrated into
  marktext/marktext" (`/tmp/blockeditor/muya/README.md:3-6`). The older JS engine that shipped up to MarkText 0.17 is gone
  ("the legacy JS engine that shipped before it has since been removed", `AGENTS.md:5`).
- **Model:** a tree of JSON block states. Each leaf holds **one raw-markdown string** (`text`), and container syntax
  lives in `meta`. There are **no IDs**: blocks are addressed by JSON path, and every edit is an `ot-json1` op with
  `ot-text-unicode` text sub-ops.
- **Rendering:** each block is re-rendered on its own. Muya tokenizes the leaf's text, builds snabbdom vnodes, then
  **serialises them to an HTML string and assigns `innerHTML`**. There is no VDOM diffing. Hidden markers stay in the
  DOM as zero-size text, so DOM text equals source text and caret offsets map 1:1.
- **Reveal rule (measured):** every inline token whose range contains the caret (edges inclusive) shows its markers
  in grey. Nested tokens that do not contain the caret stay hidden. Typora instead reveals the outermost span *with all
  its nested markers*.
- **Input:** the browser edits the DOM (contenteditable). On `input`, Muya reads `textContent` back, diffs it against
  the old text, emits an op, re-renders if needed and restores the caret by offset. Enter, Backspace at offset 0, Tab
  and arrows at block edges are intercepted on `keydown`.
- **Serialisation is normalising:** in my probe, 9 of 20 hand-written snippets came back changed (tables re-padded,
  `#   x` → `# x`, closing `##` dropped, lazy quotes get `>`, blank-line runs collapsed). The maintainers call this
  by design (issue #2189).
- **Size:** about 23.6k lines of engine TS, excluding the 13k-line emoji table and the locales. Another ~6.2k lines are
  floating UI. Tests are 40k unit-test lines plus 12.6k e2e lines.
- **Perf:** there is no virtualisation. Muya's own e2e notes `setContent` of 10k paragraphs at ~20 s
  (`e2e/tests/stability/perf.spec.ts:10-16`). My happy-dom probe shows superlinear init time: 0.2 s for 500 blocks,
  6.2 s for 4000.

## 1. Repository status

| Repo | Stars (2026-10-09) | Last push | License | State |
|---|---|---|---|---|
| [marktext/marktext](https://github.com/marktext/marktext) | 62,295 | 2026-10-09 | MIT | active; v0.21.1 released 2026-10-08 (`gh release list`) |
| [marktext/muya](https://github.com/marktext/muya) | 714 | 2026-05-29 | MIT | archived (README:3-6), 568 commits |

- `packages/muya` has 340 commits in the monorepo (GitHub commits API, `path=packages/muya`). The author field in
  `package.json` is "jocs".
- The original creator returned to maintenance in May 2026 ([#4191](https://github.com/marktext/marktext/issues/4191)).
  The first phase lists "Improving IME/input method compatibility".
- The v0.20.0 notes include "feat(muya): migrate TS rewrite to packages/muya alongside legacy muyajs"
  ([release v0.20.0](https://github.com/marktext/marktext/releases/tag/v0.20.0), PR #4314).
- Dependencies (`package.json`):
  - **Model:** `ot-json1`, `ot-text-unicode`, `fast-diff`.
  - **Rendering:** `snabbdom` + `snabbdom-to-html`.
  - **Import and export:** `marked` 18 for import, `turndown` for HTML→MD.
  - **Rich blocks:** `prismjs`, `katex`, `mermaid`, `vega*`.
  - **UI and events:** `@floating-ui/dom`, `rxjs`.
- **There is no CodeMirror in the WYSIWYG engine.** CodeMirror appears only in comments about the desktop source mode
  (`src/muya.ts:307,1132`).

## 2. Document model

### 2.1 State types

The state types are in `src/state/types.ts:1-221`.

- **Leaf states** (`TLeafState`, `:195-206`) all carry `text: string`:
  - `paragraph`, `atx-heading{meta.level}`, `setext-heading{meta.level, underline}`, `thematic-break`;
  - `code-block{meta.type: indented|fenced, lang (full info string), fenceLength, fenceChar}` (`:28-43`);
  - `html-block`, `math-block{mathStyle}`, `frontmatter`, `diagram`;
  - `table.cell{meta.align}` (`:108-112`).
- **Container states** (`TContainerState`, `:208-217`) carry `children`:
  - `block-quote{meta.style?: 'fenced'}`;
  - `bullet-list{marker, loose}`;
  - `order-list{start, loose, delimiter, sourceMarkers?}`, where `sourceMarkers` holds the "Original item markers for
    no-edit source round-trips" (`:79-88`);
  - `task-list`, `list-item{orderMarker?}`, `task-list-item{checked}`;
  - `table → table.row → table.cell`, `footnote{identifier}`.
- **Raw inline markdown per leaf.** The leaf's `text` holds the whole inline source, soft `\n` breaks included (a
  paragraph is multi-line).
- **Exception: ATX headings store their marker inside `text`.** The import builds
  `` `${'#'.repeat(depth)} ${text}` `` (`src/state/markdownToState.ts:305-316`), so the `#` is tokenised and rendered
  as an inline marker. Lists and quotes keep their markers in `meta` only.
- **Reference definitions are not a block type.** `[ref]: url` lines stay as paragraph text and are regex-scanned
  document-wide on each render (`AGENTS.md:60`; `src/inlineRenderer/index.ts:80-104`).

### 2.2 Live tree vs JSON state

There are two parallel structures:

- **The JSON state** (`JSONState._state`, `src/state/index.ts`) is the source of truth for serialisation and undo.
- **The live block tree** of `TreeNode → Parent | Content` objects (`src/block/base/`) owns the DOM and the event
  handlers.
  - Every block object holds its `domNode` and a reference back from the DOM (`treeNode.ts:93-108`).
  - Children sit in a doubly linked list (`parent.ts:12-16`).
  - Each leaf is a pair: a `Parent` (e.g. `Paragraph`, a `<p>`) wrapping one `Content` (a `span.mu-content`)
    (`block/commonMark/paragraph/index.ts:10-43`).

### 2.3 Addressing and edit flow

- **No IDs; JSON paths instead.**
  - A leaf's path is `[...parent.path, 'text']` (`content.ts:379-385`).
  - A parent's path is `[...pPath, offset]` (`paragraph/index.ts:24-29`).
  - `offset()` is `[...this.iterator()].indexOf(node)` (`block/base/linkedList/linkedList.ts:65-67`), which is O(siblings)
    and runs on every text edit.
  - The legacy JS engine was different: each block got `key = getUniqueId()` plus `preSibling`/`nextSibling` keys, and
    the cursor was `{key, offset}` (`/tmp/blockeditor/legacy_contentState.js:298-325`, fetched from tag v0.17.1).
- **Edit flow:**
  1. The `Content.text` setter diffs old and new text with `fast-diff` and calls
     `jsonState.editOperation(path, diffToTextOp(diffs))` (`content.ts:392-407`).
  2. Ops queue up and flush once per `requestAnimationFrame`, composed into one op (`state/index.ts:182-206, 261-300`).
  3. Each flush calls `getState()`, which `deepClone`s the whole document, twice (`state/index.ts:238-240, 283-300`).

## 3. Rendering and the reveal rule

### 3.1 State → DOM

- **Initial build.** `ScrollPage.create` instantiates every block for the whole document up front, with no
  virtualisation (`block/scrollPage/index.ts:51-63`). Each `Content.createDomNode()` immediately calls `update()`
  (`content.ts:623-626`).
- **Per-block render for inline leaves.** `ParagraphContent.update → inlineRenderer.patch(block, cursor)`
  (`paragraphContent/index.ts:256-262`). `patch` does three things:
  1. re-collects reference definitions over the whole state;
  2. tokenizes the block text with a custom lexer (`inlineRenderer/lexer.ts`, 1,127 lines; tokens carry
     `range{start,end}`, `raw`, `children`, `marker`; `inlineRenderer/types.ts:78-83`);
  3. renders and assigns `domNode.innerHTML = html` (`inlineRenderer/index.ts:62-75`).
- **The snabbdom "virtual DOM" is used only as an HTML builder.** `Renderer.output` reduces tokens to vnodes, then
  `toHTML(vNode)` (`inlineRenderer/renderer/index.ts:168-183`). `AGENTS.md:65` says "renders to a virtual DOM via
  snabbdom", but no `patch()` diffing happens. The legacy engine did diff: `toVNode(rootDom)` then
  `patch(oldVdom, newVdom)`, plus `partialRender`/`singleRender` (`/tmp/blockeditor/legacy_render.js:181-245`).
- **Code blocks** escape the text, run Prism `highlightElement` on the whole block, and swap the HTML only if it
  changed (`block/content/codeBlockContent/index.ts:179-220`).

### 3.2 When a re-render happens

There is no timer: renders are synchronous, triggered from these points.

- **On `input`** (`format.ts:683-777`), Muya re-renders if either check passes:
  - token types or counts changed (`_checkNotSameToken`, `format.ts:346-381`, which compares only per-type counts);
  - `checkNeedRender(cursor)` finds any non-text token whose range widened by 1 on each side contains the anchor or
    focus (`format.ts:384-419`).
- **On `keyup` and `click`** (`format.ts:560-680`), Muya checks both the new and the previous selection, so markers
  left behind get hidden.
- **On blur** (`format.ts:421-427`), the block re-renders so its markers hide.

Typora differs: it batches in a 200 ms brush, swaps only if the markup changed, and pauses during IME
(`docs/research/typora.md:80-87`).

### 3.3 Hiding markers

- Each marker is a span with class `mu-hide` or `mu-gray`, chosen by `Renderer.getClassName`
  (`renderer/index.ts:117-143`):
  ```ts
  conflict([start, end], [anchor.offset, anchor.offset]) || conflict([start, end], [focus.offset, focus.offset])
    ? MU_GRAY : MU_HIDE
  ```
  `conflict` is inclusive interval overlap (`utils/index.ts:90-92`). A token touched by the caret at either edge is
  therefore revealed.
- **Hidden ≠ removed.** `.mu-hide.mu-remove { display:inline; font-size:0; white-space:nowrap }` and plain
  `.mu-hide { display:inline-block; width:0; height:0; overflow:hidden }` (`assets/styles/inlineSyntax.css:6-30`).
  Revealed markers use `.mu-gray { color: var(--editor-color-30) }` (`:1-4`). The text stays in the DOM, which is what
  makes offset mapping trivial (§5).
- **Nesting.** `delEmStrongFac` dispatches child tokens without passing `outerClass`, so each nested token decides its
  own visibility (`renderer/delEmStrongFactory.ts:31-45`).

### 3.4 Measured behaviour

I measured with `/tmp/blockeditor/muya-reveal.spec.ts`: boot Muya in happy-dom, call `update({anchor,focus})`, and
read which marker spans carry `.mu-gray` and which `.mu-hide`.

| Text, caret | Grey (shown) | Hidden |
|---|---|---|
| `x **a *b* c** y`, caret in `c` (11) | `**` `**` | inner `*` `*` |
| same, caret in `b` (7) | `**` `*` `*` `**` | — |
| `x **ab** y`, caret right after closing `**` (8) | `**` `**` | — |
| same, one char later (9) | — | `**` `**` |
| `# Title`, caret at 0 or 1 | `#` + space | — |
| `# Title`, caret at 2 or 5 | — | `#` |
| `see [t](http://u) z`, caret in `t` | `[` `](` `)` | — |

**Muya's rule:** reveal the chain of tokens that contain the caret, at any depth, with edges inclusive and the anchor
and focus checked independently.

**Typora's rule** (`docs/research/typora.md:67-70`): reveal the *outermost* span touching the caret, including all
markers nested inside it.

So the two agree on "edges count" and "nothing when not touching". They differ when the caret is inside the outer
span but outside a nested one: Typora shows the nested `*`, Muya hides it. Typora never shows `#`
(`typora.md:73`), while Muya shows it only when the caret is on the marker itself.

## 4. Input handling

### 4.1 Event dispatch

- **One contenteditable root.** `getContainer` sets `contenteditable="true"` on the root (`muya.ts:1727-1749`), and
  each `Content` span is also `contenteditable: true` (`content.ts:418-428`).
- **Six events, one handler.** `Editor._dispatchEvents` merges click, input, keydown, keyup, compositionstart and
  compositionend via RxJS. It resolves the DOM selection to an anchor block and calls that block's handler
  (`editor/index.ts:297-356`).
- **Cross-block selections** are not dispatched (`:316-319`). Document-level listeners in the Clipboard module handle
  them instead (`clipboard/index.ts:93-146`):
  - a printable key or Backspace over a cross-block selection does `cutHandler()`, then inserts the char;
  - Enter does cut and then `enterHandler`.

### 4.2 Typing: the browser edits first, Muya reads back

`Format.inputHandler` (`format.ts:683-777`) runs these steps:

1. `getTextContent(domNode, [math/ruby render blacklist])`. Images contribute their `data-raw` source
   (`selection/dom.ts:144-192`).
2. `autoPair` rewrites the already-inserted text (below).
3. `history.markInputBoundary`.
4. `this.text = text` emits the op.
5. Re-render if needed, `setCursor(start, end)`.
6. `checkInlineUpdate()` re-evaluates the block type.

`CodeBlockContent.inputHandler` is the same minus inline rules, and always re-renders (`codeBlockContent/index.ts:255-275`).

### 4.3 IME

- **Composition suppresses input processing.** `compositionstart` sets `isComposed`, so `inputHandler` returns early.
  `compositionend` clears the flag and calls `inputHandler` manually (`content.ts:683-695`). Enter, Backspace, Tab and
  arrows are ignored while composing (`content.ts:903-952`).
- **Chromium workaround (#3468).** At the end of a block whose text ends with `\n`, Muya seeds a zero-width-space text
  node for the IME to compose into, then strips it on commit (`content.ts:98-112, 697-801`).
- **Safari workaround.** For an empty table cell, Muya inserts a zero-width char during composition
  (`block/content/tableCell/index.ts:254-272`).

### 4.4 Block keys

**Enter:**

| Where | What happens | Ref |
|---|---|---|
| plain format block | split text at the caret into a new paragraph after the parent | `format.ts:1698-1720` |
| paragraph matching ```` ``` ````/`~~~` + info, `$$`, `\|a\|b\|`, `<div>`, `>>>` | convert in place on Enter; a fence becomes a code block or diagram, a table gets a header plus an empty row with the caret in the first body cell | `paragraphContent/index.ts:93-121, 304-428, 613-642` |
| empty list item | leave the list. If the item is in the middle, split the list into list + paragraph + list | `paragraphContent/index.ts:490-558` |
| non-empty list item | new sibling item, moving the trailing paragraphs | `:559-611` |
| empty quote line | leave the quote (split it) | `:430-488` |
| Shift-Enter | soft break; in a table cell it inserts a literal `<br/>` | `format.ts:1667-1696`; `tableCell/index.ts:65-77` |
| code block | newline with auto-indent; Shift-Enter leaves the block | `codeBlockContent/index.ts:277-324` |
| table cell | Enter: next row, or leave the table. ⌘Enter: insert a row | `tableCell/index.ts:79-133` |

**Backspace at offset 0** (`paragraphContent/index.ts:264-295`):

- In a paragraph: merge into the previous content block (`:668-679`).
- In a quote, list or footnote: leave the container (`:681-762`).
- In a table cell: move to the previous cell. In an empty table, replace the table with a paragraph
  (`tableCell/index.ts:204-234`).
- **Other offsets fall through to native deletion**, with token-aware cases for images (`format.ts:1436-1557`).

**Tab** (`paragraphContent/index.ts:1097-1135`):

- Shift-Tab outdents a list item.
- Tab at the end of an inline format jumps past the closing marker.
- Otherwise Tab indents the list item, or inserts `tabSize` spaces (default 4, `config/index.ts:327`).
- In a table cell, Tab moves to the next or previous content block (`tableCell/index.ts:236-252`).

**Arrows:**

- **Within a block, the browser moves the caret.** Muya defers whenever the caret is not on the first or last visual
  line, using a `getBoundingClientRect` and line-height calculation (`content.ts:565-580`;
  `selection/cursorCoords.ts:33-48`).
- **At a block edge, Muya moves to the previous or next content block.** It keeps the x position through
  `caretPositionFromPoint`/`caretRangeFromPoint` on the target's first or last line (`content.ts:479-621`;
  `selection/dom.ts:79-137`). An ATX heading's `# ` is treated as the lower bound (`utils/index.ts:431-442`).
- ArrowDown off the last block creates an empty paragraph (`content.ts:514-523`).

### 4.5 Input rules

These are checked after every input, on the whole leaf text, by `INLINE_UPDATE_FRAGMENTS` (`format.ts:51-63`) and
dispatched by `_convertIfNeeded` (`format.ts:784-844`):

- bullet `[*+-] {1,4}`, task `^[[x ]] `, ordered `\d{1,9}[.)] `;
- ATX `#{1,6}(?=\s|$)`, setext underline, quote `> `, 4-space indented code, thematic break.

Text that no longer matches demotes back to a paragraph. Table cells never convert (`format.ts:779-782`). Fences,
tables, `$$` and HTML convert on Enter (above).

### 4.6 Auto-pair

- All three options default to on: `autoPairBracket`, `autoPairMarkdownSyntax`, `autoPairQuote`
  (`config/index.ts:322-324`). Typora defaults markdown symbols to off.
- **Pairing rules** (`content.ts:132-168`):
  - `'` pairs only after a non-alphanumeric char and when the next char is not "touching";
  - `"`, `( [ {` pair when the next char is not touching;
  - `* $ \` ~ _` pair only in format blocks, outside inline math or code, and after a non-alphanumeric char.
- Typing a closer steps over it, and Backspace deletes both chars of a pair (`content.ts:114-130, 209-241`).
- With a selection, a pair key wraps the selection (`content.ts:954-990`).

## 5. Selection and cursor model

- **Caret = path + offset.** An endpoint is `IAnchorFocusInfo { offset, block, path }`
  (`selection/types.ts:43-52`). A selection is anchor + focus + `isCollapsed` + `isSelectionInSameBlock` + `direction`
  (`:56-62`).
- **There are three selection kinds** (`selection/index.ts:14-60`): `TEXT`, `TABLE` (a rectangular cell selection,
  `TableRectSelection.ts`) and `IMAGE`.
- **DOM → model.** `resolveEndpoint(node, offset)` (`selection/dom.ts:30-63`):
  1. walk up to the `span.mu-content`;
  2. compute `getOffsetOfParagraph` = the summed `textContent` length of all previous siblings at every level
     (`:194-214`), plus the in-node offset.
  - This needs no marker-aware mapping, because hidden markers are still DOM text (§3.3).
  - The exceptions: rendered math and ruby are blacklisted, and images contribute `data-raw`.
- **Model → DOM.** `getNodeAndOffset` descends child nodes, summing text lengths. It has special cases for trailing
  `\n` and inline images (`selection/dom.ts:216-300`). Then `Selection.addRange`/`extend` apply the result
  (`TextSelection.ts:372-403`).
- **Every keystroke round-trips through the browser selection.** `getCursor()` re-reads `document.getSelection()`
  each time and returns null unless both ends are in this block (`content.ts:631-660`).
- **Selection across blocks** is the browser's native range across the contenteditable root. The model sees two
  endpoints in different blocks. Copy, cut and format then work over the outermost-block range (`clipboard/copyData.ts:18`,
  `clipboard/cut.ts`, `muya.ts:448`).
- **No source-offset mapping.** Mapping the WYSIWYG caret to and from source-mode `{line, ch}` works like this:
  1. inject sentinel strings;
  2. serialise (or re-parse plus rebuild the whole tree twice);
  3. find the sentinels.

  The code comment: "The block tree has no source-line mapping" (`muya.ts:1131-1206`).

## 6. History and serialisation

### 6.1 History

- **Undo entries are inverse ops.** `History` listens for `json-change` and records
  `json1.type.invertWithDoc(op, prevDoc)` together with the selection (`history/index.ts:297-326`).
- **Grouping:** ops within `delay` 1000 ms are composed into the same entry, and the stack holds at most 100 entries
  (`:75-79`). An insert↔delete switch or a typed whitespace starts a new group (`:95-105`).
- **Undo and redo** pop the entry, push its inverse onto the other stack, and apply it through
  `Editor.updateContents` (`:156-185`). That method runs a hand-written ot-json1 pick/drop walk over the *live block
  tree*, calling `replaceWith`, `insertBefore` and `otText.apply` (`editor/index.ts:49-236, 400-426`).
- **The walk is fragile.** It "only handles a few op shapes … and desyncs the DOM from the json state for
  whole-document ops" (`history/index.ts:19-28`). On error it rebuilds the whole tree (`editor/index.ts:418-425`).
- **Collaboration readiness.** Remote ops transform the stacks (`history/index.ts:382-413`), so the design is ready
  for collaboration, but no transport is wired in (`AGENTS.md`, State section).
- **Native undo is ignored.** `historyUndo`/`historyRedo` input types are dropped (`format.ts:692-697`).

### 6.2 Import and export

- **Import:** `marked` block lexer → state (`state/markdownToState.ts:57-99`).
- **Export:** `StateToMarkdown` regenerates markdown from the state (`state/stateToMarkdown.ts`).
- **Source is not preserved.** No source positions or original text are kept, except the fence char and length, the
  full info string, ordered `sourceMarkers`, the bullet marker, setext underline style and `loose`.
- **Tables are always re-padded to column width** (`stateToMarkdown.ts:506-550`).

**Round-trip probe** (`/tmp/blockeditor/muya-roundtrip.test.ts`, `MarkdownToState` → `StateToMarkdown`, default
options):

| Input | Output | Same? |
|---|---|---|
| `## Title ##` | `## Title` | no |
| `#   Spaced` | `# Spaced` | no |
| `- a` / `    - nested` | nested indent → 2 spaces | no |
| `\|a\|b\|` / `\|-\|-\|` / `\|1\|2\|` | `\| a   \| b   \|` / `\| --- \| --- \|` … | no |
| `\| a   \| b \|` / `\| --- \| - \|` | re-padded to `\| --- \| --- \|` | no |
| `> a` / `lazy` | `> a` / `> lazy` | no |
| `a\n\n\n\nb` | `a\n\nb` | no |
| `a` (no final newline) | `a\n` | no |
| setext `=====`, `* a`, `3) x`, `_em_ __strong__`, soft and hard (2-space) breaks, `~~~~py`, `***`, CRLF, `[x]: url "t"`, `\*`, `&copy;` | identical | yes |

Upstream acknowledges this as design: the document is "always formatted … because we don't store the document as
string with spaces etc but as block structure with minimal information"
([#2189](https://github.com/marktext/marktext/issues/2189), open since 2020). See also
[#2148](https://github.com/marktext/marktext/issues/2148), where the user asks "don't modify file when I don't modify
it".

Parser conformance: CommonMark 0.31 is 87.7% (572/652) and GFM 86.3% (580/672) (`test/spec/conformance.md`).

## 7. Tables and code blocks

### 7.1 Tables

- **Model:** `table → table.row → table.cell{meta.align, text}` (`state/types.ts:99-117`). The live tree adds a
  `table.inner` level (`block/gfm/table/index.ts:20-31`). The DOM is a `<figure class="mu-table">` holding an HTML
  table, so the browser does the grid layout.
- **Each cell is a `table.cell.content`** Format leaf: full inline rendering and the reveal rule, but no block input
  rules (`format.ts:779-782`).
- **Navigation:**
  - Tab and Shift-Tab go to the next or previous content block.
  - Enter goes down a row; past the last row it moves to the next block, or creates a paragraph.
  - ⌘Enter inserts a row.
  - Up and Down move to the same column in the adjacent row, or out of the table (`tableCell/index.ts:79-252`).
- Rectangular cell selection is in `selection/TableRectSelection.ts` (334 lines).
- Toolbars (drag bar, row/column menu, chessboard picker) are floating DOM UI, about 1.1k lines in `src/ui/table*/`.

### 7.2 Code blocks

- **Model:** a `code-block` leaf with `meta.lang` and the raw `text`.
- **A contenteditable `<code>` with Prism highlighting, not CodeMirror.** Prism re-highlights the whole block on every
  input (`codeBlockContent/index.ts:179-220, 255-275`).
- **The language line is its own leaf,** `language-input` (`block/content/langInputContent`). Its text edits go to
  `meta.lang` (`content.ts:395-399`; `editor/index.ts:190-195`).
- **Editing helpers** (`codeBlockContent/index.ts:277-399`): Enter auto-indents, Tab does Emmet-like tag expansion for
  markup languages and otherwise indents, Shift-Enter leaves the block.
- **Previews:** math, diagram and HTML blocks reuse the code content with a preview attachment
  (`_updatePreviewIfHave`, `:163-177`).
- Known IME bugs in code blocks: [#3567](https://github.com/marktext/marktext/issues/3567) (Chinese input wrong, caret
  "flies around", closed 2026-06-20) and [#2306](https://github.com/marktext/marktext/issues/2306) (random caret jumps
  in code blocks).

## 8. Size and browser dependence

Non-test `.ts` lines (`wc -l`, excluding `__tests__`):

| Subsystem | Lines | Browser-bound? |
|---|---|---|
| `block/` (block types plus all key and input logic) | 9,536 | heavy: DOM nodes, `innerHTML`, contenteditable |
| ↳ `block/base` (TreeNode/Parent/Content/Format) | 3,860 | — |
| ↳ `block/content` (paragraph, code, cell, heading, lang) | 2,290 | — |
| ↳ `block/commonMark` + `gfm` + `extra` + `scrollPage` | 2,885 | — |
| `inlineRenderer/` (lexer 1,127, rules, emphasis, renderers) | 4,796 | the lexer is pure; renderers emit vnodes/HTML |
| `state/` (JSON state, MD↔state, MD↔HTML, TOC) | 2,465 | pure apart from `requestAnimationFrame` |
| `selection/` | 2,235 | fully (Selection/Range API, hit-testing) |
| `clipboard/` | 2,461 | ClipboardEvent, HTML clipboard, turndown |
| `editor/` (dispatch, op walker, drag-drop, link hover) | 1,049 | DOM events |
| `history/` | 415 | pure |
| `search/` + `event/` | 452 | mostly pure |
| `utils/` (marked extensions 1,878, prism, diagram, turndown) | 4,708 | mixed |
| `muya.ts` (public API) | 1,758 | mixed |
| `ui/` (floating toolbars and menus) | 6,186 | fully (`@floating-ui/dom`) |
| `config/` (12,982 of it is `emojis.ts`) | 14,233 | data |
| CSS | 4,102 | layout and marker hiding |
| unit tests (`src/**/__tests__`, 286 spec files) | 40,362 | — |
| e2e (Playwright, 122 spec files) | 12,613 | — |

**Engine total without emojis, locales or UI:** about 30k lines. The core you would actually port (block logic,
lexer, state, history, selection logic) is about 18k lines.

Direct browser API use, counted outside tests:

| API | Calls | Files |
|---|---|---|
| `getSelection()` | 44 | 17 |
| `getBoundingClientRect` | 33 | 16 |
| `innerHTML` | 48 | 18 |
| `contenteditable` | 27 | 18 |
| `requestAnimationFrame` | 21 | 11 |
| `caretPositionFromPoint`/`caretRangeFromPoint` | 2 | 1 |

**What a port must replace:**

1. **contenteditable mutation** as the text-insertion path, including the read-back-and-diff loop.
2. **IME composition** (events, the marked-text display, candidate window placement) plus the zero-width-space hacks.
3. **The Selection/Range API** for caret and selection storage, painting, drag-select, and double- or triple-click.
4. **Line layout and hit-testing:**
   - wrapping, the visual-line test for arrow handling (`cursorCoords.ts:33-48`);
   - `caretPositionFromPoint` for column-preserving vertical moves;
   - RTL handling (`content.ts:_arrowDirection`).
5. **CSS-driven marker hiding.** `font-size:0` spans keep the text present but invisible.
6. **HTML table layout** for the grid, **Prism/KaTeX/Mermaid/Vega** output into DOM or SVG, image loading.
7. **ClipboardEvent** with HTML↔markdown, drag-and-drop, the spell checker (`content.ts` `replaceCurrentWordInlineUnsafe`),
   floating-ui positioning, scrolling.

## 9. Known weaknesses

**Large documents.**

- **Init is quadratic-ish.** My happy-dom probe (`/tmp/blockeditor/muya-scale.spec.ts`; N paragraphs of
  `paragraph **i** text`):

  | Blocks | Init (normal) | Init (ref collection stubbed) | One edit + render of the last block |
  |---|---|---|---|
  | 500 | 197 ms | 170 ms | ~1 ms |
  | 1000 | 503 ms | 249 ms | ~1 ms |
  | 2000 | 1,364 ms | 1,062 ms | ~1 ms |
  | 4000 | 6,235 ms | 2,102 ms | ~1 ms |

  - A plausible cause: every block's first render calls `collectReferenceDefinitions()`, which runs
    `jsonState.getState()` = a deep clone of the whole document (`inlineRenderer/index.ts:62-63, 80-81`;
    `state/index.ts:238-240`). Stubbing it cut the 4000-block init by about two thirds. [INFERENCE on attribution of
    the remainder.]
  - Upstream's own number: 10k paragraphs took ~20 s on the Vite dev server (`e2e/tests/stability/perf.spec.ts:10-16`),
    against a 60 s budget and a 5 s target (`e2e/BACKLOG.md:110,142`).
- **Per-keystroke costs grow with document size.** Each rAF flush deep-clones the state twice (`state/index.ts:283-300`).
  Path computation materialises the sibling list (`linkedList.ts:65-67`). [INFERENCE: negligible per keystroke at
  4000 blocks in happy-dom, where I measured ~1 ms, but these are O(n) per edit.]
- **No virtualisation.** All blocks are in the DOM (`scrollPage/index.ts:51-63`).
- **Issues:**
  - [#5115](https://github.com/marktext/marktext/issues/5115): opening large documents is very slow in v0.20.0-rc.1
    (closed 2026-09-18).
  - [#3640](https://github.com/marktext/marktext/issues/3640) (open): lag in formatting on large files; a commenter
    reports lag past 10–20k words.
  - [#511](https://github.com/marktext/marktext/issues/511): string-based document copies (closed 2026-06-26).

**Caret and IME.**

- [#3070](https://github.com/marktext/marktext/issues/3070): "光标乱飞" (the caret flies around).
- [#3473](https://github.com/marktext/marktext/issues/3473) (open): the cursor jumps to EOF.
- [#5258](https://github.com/marktext/marktext/issues/5258) (open, 2026-09-07): caret lost on the first undo after
  loading.
- [#4693](https://github.com/marktext/marktext/issues/4693): markers not auto-hiding after holding an arrow key. The fix
  is the "check previous selection too" in `format.ts:640-650`.
- [#1250](https://github.com/marktext/marktext/issues/1250): Japanese IME Tab inserted 4 spaces.
- [#3468](https://github.com/marktext/marktext/issues/3468): Chinese IME after a soft break; this is the origin of the
  ZWSP anchor hack.
- [#3567](https://github.com/marktext/marktext/issues/3567): CJK input in code blocks.
- The e2e backlog lists WebKit IME as unreliable, and Firefox/WebKit are excluded from CI pending rewrites
  (`AGENTS.md:29`; `e2e/BACKLOG.md:20,70`).

**Other design weaknesses.**

- **The incremental op→DOM walker handles only a few op shapes.** Bulk changes are applied as full rebuilds
  (`history/index.ts:19-28`; `editor/index.ts:418-425, 486-495`).
- **The re-render check compares only token-type counts** (`format.ts:346-381`), so a token that moves without a count
  change relies on the caret check.
- **There is no stable block identity across rebuilds,** so the selection must be re-resolved by path
  (`editor/index.ts:428-475`).
- **Files are normalised on save** (§6).

## 10. What a GPUI port would keep, and what it must build that the browser gave Muya for free

### 10.1 Keep (port the logic or the specification, not the code)

1. **The state schema** (§2): leaf `text` holds raw inline markdown, containers hold `meta`; table → row → cell with
   per-cell raw text; code-block `meta{lang (full info), fenceChar, fenceLength}`.
   - **Add source preservation** per block: an original-span or "untouched" flag. Muya's biggest gap against Typora is
     the normalising export (§6).
   - **Add stable IDs.** Muya's paths make selection restore, undo and incremental re-render fragile (§9).
2. **"Markers stay in the text; the view only hides them"** (§3.3). In GPUI this becomes "render hidden ranges at
   zero width, but keep the offsets in the source string". Caret math stays in source offsets with no mapping table.
   The mapping still needed is only from source offset to the shaped-line x-position, skipping hidden runs.
3. **The token model:** ranges over the leaf text plus a reveal check against anchor and focus
   (`renderer/index.ts:117-143`). Swap in Typora's rule: outermost span touching the caret, including nested markers.
   Re-tokenise only the edited leaf.
4. **The behaviour tables** (§4.4–4.6):
   - Enter, Backspace, Tab and arrows per block type;
   - `INLINE_UPDATE_FRAGMENTS` input rules, plus convert-on-Enter for fences, tables, `$$` and HTML;
   - the auto-pair predicates;
   - the table cell navigation rules.

   Together with the 286 unit-test files and 122 e2e specs (many named after an issue, e.g.
   `e2e/tests/editing/arrow-column-3412.spec.ts`), they are a ready acceptance list.
5. **Undo as inverse ops** with time, word-boundary and kind grouping and the selection stored with each entry
   (`history/index.ts:95-105, 297-326`). Plain Rust edit records will do; the OT library is not needed unless pile
   wants sync.

### 10.2 Build: things the browser handed Muya for free

1. **A text-input pipeline.** Implement `EntityInputHandler`: `replace_text_in_range`,
   `replace_and_mark_text_in_range`, `marked_text_range`, `bounds_for_range`, `character_index_for_point`. The model
   is edited directly, which inverts Muya's DOM-first, read-back-and-diff loop. That loop's diffing and the ZWSP IME
   hacks disappear, but marked-text rendering, UTF-16↔UTF-8 offsets and candidate-window bounds across wrapped lines
   become ours. gpui's `examples/input.rs` is single-line only (`docs/research/gpui-base.md:75-76`).
2. **Per-block text layout:**
   - wrapping (`WrappedLine`/`shape_text`) with mixed runs: font size per heading, mono for code, zero-width hidden
     markers;
   - per-block heights and a block list with virtualisation, which Muya never had (§9);
   - bidi.
3. **Caret and selection:**
   - painting the caret and selection highlight across blocks;
   - hit-testing (point → block + offset) and the visual-line test for Up/Down with a preferred x;
   - word, line and paragraph granularity for double- and triple-click and ⌥/⌘-arrows;
   - drag-selection with autoscroll;
   - selection spanning blocks as a model-level `(BlockId, offset)` pair, which in Muya was simply the browser range.
4. **Native deletion semantics:** Backspace by grapheme cluster, ⌥⌫ by word, ⌘⌫ to line start, forward delete.
   Muya delegated every non-structural deletion to contenteditable (`format.ts:1436-1440`).
5. **Rendering primitives:**
   - the table grid (column sizing, wrapping cells), which HTML tables did for free;
   - syntax highlighting (tree-sitter or syntect instead of Prism) and a code-block card;
   - math and diagram rendering (no KaTeX or Mermaid in Rust without a JS engine; likely RaTeX-style or SVG
     pre-rendering);
   - image loading and scaling.
6. **Platform glue:**
   - clipboard with rich text (HTML → markdown on paste; Muya used turndown);
   - drag-and-drop of files and images;
   - spell check: macOS `NSSpellChecker` underlines and the suggestion menu, which Chromium gave Muya;
   - accessibility, popover and toolbar anchoring (floating-ui), smooth scrolling.

**Conclusion.** Muya's portable value is about 10–15k lines of *rules*: block transforms, key handlers, the lexer and
the serialiser. Every hard *engine* part (input, IME, selection, layout, hit-testing) was the browser's.
[INFERENCE] This matches the absence of a Typora-model Rust editor: the browser engine is the part nobody has had to
write before, and Muya itself still spends much of its recent issue traffic on caret and IME edge cases of that
borrowed engine (§9).
