# D16 structure editing: source-level rule spec for `pile-markdown` E2

**Notation.** `|` is the caret and `«…»` a selection. ⏎ is Enter, ⇧⏎ is Shift-Enter, ⌫ is Backspace, ⇥ is Tab, ⇧⇥ is Shift-Tab, ␠ is Space. LB is the line break to insert (§0.3).

**Provenance tags**

| Tag | Meaning |
|---|---|
| **[T-obs]** | Observed live in Typora 1.14.10, from `docs/research/typora/hands.md` (`hands §n`). |
| **[T-code]** | Decoded by me from the installed, minified `/Applications/Typora.app/Contents/Resources/TypeMark/appsrc/window/frame.js`. Not observed live. Reproduce with `grep -P 'w\.smartSplit=function.{0,2400}' frame.js`. Function names are the minified ones: `w.smartSplit`, `w.splitAt`, `f.upStream`, `t.moreIndent`, `t.lessIndent`. |
| **[T-src]** | Pre-decoded notes in `docs/research/typora/source.md` (`src §n`). Its `L` numbers refer to a prettified copy that no longer exists. |
| **CM** | `~/ref/codemirror/lang-markdown/src/commands.ts` and `test/test-commands.ts`. |
| **Zed** | `~/ref/zed/crates/editor/src/editor_tests.rs`. |
| **Muya** | `~/ref/marktext/packages/muya/src/...`. |
| **[INF]** | Unverified inference or design recommendation. |

I could not drive Typora from here (read-only). The things that need a live check are collected in §10.

**Two findings change how much work there is**
1. Most Muya tree tests are free at source level. Examples: a nested item keeps its children when outdented, trailing paragraphs follow their item, and bullet and task sublists are distinct in the tree but one list in source. Shift-Tab only changes the indentation of the item's own line, because children keep their column and stay nested. Port those tests as "only the indent bytes changed".
2. Typora's `smartSplit` can be done as a pure insertion (E-s), so it is compatible with invariant I1 (bytes outside an edit never change).

---

## 0. Shared model

**0.1 Container prefix.** Per line, the prefix is a stack of Quote and Item containers from the E1 nodes.
- Quote: `>` plus an optional space. `>>x` has no space, and the absence is preserved (CM 60).
- Item marker line: indent, marker, spacing, and an optional `[ ]`/`[x]`/`[X]` box.
- Continuation line: whitespace up to the item's content column.
- CM's `Context` (`commands.ts:7-45`) stores `spaceBefore`, `spaceAfter` and `type`. If `spaceAfter` is 5 or more spaces the line is code, so it takes 4 off (`:42-44`, `:47-50`).
- `blank(w)` is the continuation prefix: `spaceBefore` plus `>` for a quote, padded to the content width (`:15-24`).
- `marker(add)` is `spaceBefore + number + delim + spaceAfter` (`:26-29`).

**0.2 "Content start".** This is the byte after the leaf block's hidden markers (`## `, `- [ ] `, `> `). It is where the caret sits in the Typora model.
- Block markers are never shown (hands §1).
- A caret earlier than content start is only reachable in source mode. There, Enter inserts a plain LB (CM 129; Zed `test_newline_unordered_list_continuation` Case 8: `ˇ- item` → blank line above, `-ˇ item` → `-\nitem`).

**0.3 Line break.** Use the terminator of the current line. If the line has none, use the first terminator in the document, else `\n`.
- CM uses `state.lineBreak` (CHANGELOG 6.2.2: wrong cursor when the break is more than one character).
- `Text` never normalises (I1), so inserting `\n` into a CRLF document would make mixed endings. [INF]
- Never insert between `\r` and `\n` (`text.rs:294-301`).

**0.4 Indent unit for nesting under item P.**
1. If P already has a nested child list, use that child's indent. Typora preserves `subindent`, capped at the trimmed marker width + 4 (`list.toMark`, `frame.js` near `Math.min(f.replace(/\s+$/,"").length+4, h.get("subindent")+q)`) [T-code].
2. Otherwise use `max(marker width including trailing spacing, indentSize=2)` spaces, or `\t` if `indentByTab`. Examples: `- ` gives 2, `1. ` gives 3, `10. ` gives 4, `*   ` gives 4 [T-code; style.md:301].
3. If sibling or neighbour lines are tab-indented, use `\t`. CM does this via `normalizeIndent` (`commands.ts:104-113`; CM 164).
4. The content column of P must be at most the child's indent (CommonMark), so fixed "2 spaces" is wrong for ordered items. The current `pad.rs:2090-2125` hard-codes 2 and removes `min(indent,2)`. This replaces it.

**0.5 Renumbering (ordered lists).**
- After inserting or removing an item, renumber the following items in the same list only while the sequence stays contiguous. CM's `renumberList` stops at the first discontinuity (`:63-79`; CM 126).
- Typora renumbers on save (hands §2 backspace row 4: `2. second` becomes `1. second`; hands §9: `1) 2) 3)`) [T-obs].
- Keep the delimiter (`.` or `)`) and the spacing.
- Never rewrite numbers that were not contiguous (I1) [INF].

**0.6 Edit shape.**
- Every command is one minimal `ChangeSet` with `Isolate::Full` history (D16 last bullet).
- A non-empty selection is deleted first for Enter (src §5.2: "It also deletes any selection"; CM returns false for non-empty ranges, `:96`).

---

## 1. Convert on Space and Enter (input rules)

The source already is the structure, so these rules are parse plus caret and reveal, not edits. The two exceptions are fences and tables.

| # | Typed (at the block start, outside code and table cells) | Fires | Source result | Cite |
|---|---|---|---|---|
| C1 | `- `, `* `, `+ ` | on ␠ | no edit; item with caret at content start | hands §2; src §1.4 table (`quickParse`) |
| C2 | `1. `, `1) ` (`\d{1,9}[.)] `) | on ␠ | no edit; `start` kept if not 1 | src §1.4; muya.md §4.5 |
| C3 | `> ` | on ␠ | no edit | same |
| C4 | `- [ ] `, `- [x] ` | on ␠ | no edit | same |
| C5 | `[ ] ` inside an existing `- ` item | on ␠ | no edit; item becomes a task | src §1.4 |
| C6 | bare `[ ] ` at the line start | never | stays text | hands §2 bytes (`[ ] bare task`) |
| C7 | `# `…`###### ` | NOT on ␠. Fires on leaving the block or on ⏎ | no edit | hands §2; src §1.4 |
| C8 | `#` without a space | never | text (strict mode) | src §1.4 |
| C9 | ```` ```lang ````, `~~~` + ⏎ | on ⏎ | see E-f1 | hands §2, §5; src §5.2 |
| C10 | `---`, `***` + ⏎ | on ⏎ | already an hr; ⏎ adds a paragraph below (E-f3) | hands §2 |
| C11 | `\| a \| b \|` + ⏎ | on ⏎ | see E-f4 | hands §2; src §5.2 |
| C12 | `$$` + ⏎, `[TOC]`, YAML `---` first | on ⏎ | out of scope | src §5.2 |

**C7 as a reveal rule.**
- The parse treats `# X` as a heading as soon as it is typed.
- To match Typora, keep the line "raw" (marker shown) until the caret leaves the block, passes the marker, or ⏎ is pressed (src §1.4: `simpleParse` fires on leave and on moving past the prefix).
- Implement it as a transient `pending_heading(line)` flag consumed by the D10 reveal. [INF]

**Do not fire** inside code, in table cells (Muya: "Table cells never convert", `format.ts:779-782`), or with 4 or more spaces of indent (indented code).

**`* ` with the opt-in markdown-symbol pairing on.** Typing `*` then ␠ must consume the auto-inserted closer (`*|*` → `* |`).
- Typora: src §4 last bullet (strips the closer).
- Atomic tests `edit-helpers.test.ts:37-83`: `**`+␠ at col 1 → `* `; `  **` → `  * `; `> **` → `> * `; `word **` unchanged; 4-space code and fenced code unchanged; a lone `*` unchanged.
- Because markdown pairing is off by default, this is a flag-guarded rule.

---

## 2. Enter

### 2.1 Paragraph, soft break, inline split

| # | Before | Key | After | Cite |
|---|---|---|---|---|
| E-p1 | `hello| world` | ⏎ | `hello` LB LB `| world` (new paragraph, nothing trimmed; the caret goes before the leading space) | Muya `enterHandler.spec.ts:93-130`; [T-code] `splitAt`: `b=s[0].replace(/\n$/,"")`, `h=s[1].replace(/^\n/,"")` |
| E-p2 | `|hello world` | ⏎ | LB LB `|hello world` (an empty paragraph, then the text) | Muya `:132-160`; smartSplit `0==t → ["",raw]` |
| E-p3 | `hello world|` | ⏎ | `hello world` LB LB `|` | Muya `:162-190`; src §1.6: a trailing empty paragraph is not saved |
| E-p4 | caret next to a soft `\n` | ⏎ | the adjacent `\n` is swallowed: it becomes the paragraph break | [T-code] `splitAt` strips `\n` from both halves |
| E-p5 | `ab|cd` | ⇧⏎ | `ab` LB `|cd` (soft break only) | src §5.2; style.md "In-editor keys" |
| E-p6 | selection | ⏎ | delete the selection, then the rule above | src §5.2 |

**Why LB LB.** Typora writes blocks separated by a blank line (hands §2 bytes). A single LB would make the new line a soft continuation.

**E-s: smartSplit as a pure insertion.** This is a Typora behaviour, so it needs to be tested (the port list has cases).

The code (`w.smartSplit`) extracts the contents on each side of the caret and repairs every paired inline span cut by the split:

| Case | Behaviour [T-code] |
|---|---|
| Left half has text in the span but no closing marker | append the closer |
| Right half has text but no opening marker | prepend the opener |
| A half's span has no text | clear its markers |
| `<u>` ↔ `</u>` | swapped |
| Returns | `[left, right, shift]`, where `shift` is the length of the re-opened markers |

The same function is used by ⇧⏎ (`text = left + "\n" + right`, caret at `left.length+1`) and by `splitAt` for ⏎ in a paragraph or heading.

| Before | Key | After |
|---|---|---|
| `**bo|ld**` | ⏎ | `**bo**` LB LB `**|ld**` |
| `**bo|ld**` | ⇧⏎ | `**bo**` LB `**|ld**` |
| `*a **b|c** d*` | ⏎ | `*a **b***` LB LB `***|c** d*`. Closers are inserted innermost first and openers outermost first; the caret goes after the openers. |
| `**|bold**` (caret just inside the opener) | ⏎ | move the split point to before the opener: LB LB `**|bold**` (the empty-left span is dropped) |
| `**bold|**` (caret just inside the closer) | ⏎ | move the split point after the closer: `**bold**` LB LB `|` |
| `` `co|de` `` | ⏎ | `` `co` `` LB LB `` `|de` `` (`.md-meta-i-c` spans are covered) |
| `[li|nk](url)`, escapes, HTML inline, autolinks | ⏎ | [INF] not covered by the decoded selector. Recommendation: move the split to after the span. |

### 2.2 Headings

| # | Before | Key | After | Cite |
|---|---|---|---|---|
| E-h1 | `## Title|` | ⏎ | `## Title` LB LB `|` (a paragraph) | `splitAt`: `isEmptyBlock(d) ? d.set("type",paragraph)` [T-code] |
| E-h2 | `## |Title` (caret at content start) | ⏎ | LB LB inserted at the line start, before the marker; the heading keeps the caret: `## |Title` | Muya `atxHeadingContent/index.ts:33-58` (`offset <= level+1` inserts an empty paragraph before); Typora: `!isEmptyBlock(p) \|\| p.set("type",paragraph)` makes the empty left half a paragraph |
| E-h3 | `## Ti|tle` | ⏎ | `## Ti` LB LB `## |tle`. Both halves stay headings of the same level (the clone keeps type and depth). Trailing closing `#`s stay with the right half. | [T-code] decoded, [INF] closer |
| E-h4 | setext heading (`Title\n===`) | ⏎ | not decoded [INF]. Recommend: at the end, a paragraph below the underline; in the middle, the same as E-h3 using the same underline on both halves. | — |

CM has no heading rule (a plain newline). That would make the second half a paragraph. Do not port it.

### 2.3 Blockquote

| # | Before | Key | After | Cite |
|---|---|---|---|---|
| E-q1 | `> one|` | ⏎ | `> one` LB `>` LB `> |` (a new paragraph in the same quote) | [T-code]: `breakOn` returns null for containers, so the leaf paragraph splits; Muya `_enterInBlockQuote` → `format.ts:1698-1720`. [INF] for the exact bytes. CM differs (see §9 #5). |
| E-q2 | `> one` LB `>` LB `> |` (empty quote paragraph) | ⏎ | `> one` LB LB `|` (leaves the quote) | hands §2 table: "Return in an empty … quote line leaves"; CM 51 (same result, 3 presses in CM) |
| E-q3 | `> > one` LB `>` LB `> > |` | ⏎ | leaves one level: `> > one` LB `>` LB `> |` | CM 54 (CM leaves `> ` with a trailing space; do not copy that); [T-code] `upStream` on blockquote |
| E-q4 | `>>one|` | ⏎ | `>>one` LB `>>` … (no-space style kept) | CM 60 |
| E-q5 | `> - one|` | ⏎ | `> - one` LB `> - |` | CM 78 |
| E-q6 | ` - one` LB `   > quoted|` | ⏎ | prefix copied (space before the nested quote kept) | CM 87 |
| E-q7 | `>  |` (first and only empty quote line) | ⏎ | Typora: leaves, giving `|`. CM gives `>` LB `> |`. | §9 #5 |

### 2.4 Lists and tasks

| # | Before | Key | After | Cite |
|---|---|---|---|---|
| E-l1 | `- one|` | ⏎ | `- one` LB `- |` | hands §2; CM 63; Zed 45611 C1 |
| E-l2 | ` *  one|`, `+ one|`, `*   star|` | ⏎ | the sibling's indent, marker character and spacing are copied: ` *  one` LB ` *  |`, `*   new item` | CM 66-70; hands §9 [T-obs] |
| E-l3 | `2)  one|` | ⏎ | `2)  one` LB `3)  |` (delimiter and spacing kept) | CM 75; hands §9 `1)` renumber [T-obs] |
| E-l4 | ` 1. one|`, `10. tenth|` | ⏎ | ` 2. ` / `11. ` | CM 72; Zed 45779 C1-C2 |
| E-l5 | `1. one|` LB `2. two` | ⏎ | `1. one` LB `2. |` LB `3. two`. Renumber the contiguous tail only. | CM 120; CM 126 |
| E-l6 | `- [x] done|` | ⏎ | `- [x] done` LB `- [ ] |` (always unchecked at the end of an item) | hands §2 bytes [T-obs]; Zed 45476 C2; CM `marker()` replaces `[xX]` with a space (`:50-53`) |
| E-l7 | `- [X] x|` | ⏎ | next prefix is `- [ ] ` | Zed 45476 C2.1 |
| E-l8 | `- [ ] ta|sk` (mid) | ⏎ | `- [ ] ta` LB `- [ ] |sk`. Decoded rule: both halves keep the checked state mid-item. | Zed C3 (unchecked); [T-code] `splitAt` (`0==t ? y.set("checked",!1) : c && b.set("checked",!1)`) [INF] on checked mid-state |
| E-l9 | `- [x] |text` (content start) | ⏎ | the left half becomes an unchecked empty item; the new right item keeps `[x]` [T-code]. Bytes: LB `- [x] ` inserted at the caret, and the original box set to `[ ]`. | [T-code] |
| E-l10 | `- it|em` | ⏎ | `- it` LB `- |em` | Zed C3; CM 144-146 |
| E-l11 | `1. |x` LB `2. y` | ⏎ | `1. ` LB `2. |x` LB `3. y`. Do not trim the trailing space (I1). CM yields `1.` with no space. | CM 144 vs I1 |
| E-l12 | empty `- |` (only item) | ⏎ | `|` (marker removed) | CM 108; Zed |
| E-l13 | `- one` LB `- two` LB `- |` | ⏎ | `- one` LB `- two` LB LB `|`. Replace the marker with a blank line so the next paragraph is not a lazy continuation. | pile `pad.rs` `OnEnter::End` (`markdown.rs:582`); hands §2 table; CM 102 leaves no blank line (hazard) |
| E-l14 | `- one` LB `- |` (empty second item of a tight list) | ⏎ | exit as E-l13. CM 93 would loosen the list instead (`nonTightLists`). | hands §2; conflict §9 #1 |
| E-l15 | `- one` LB LB `- |` | ⏎ | `- one` LB LB `|` | CM 105 |
| E-l16 | `- [ ] |` (empty task) | ⏎ | exit as E-l13 | Zed 45476 C7; hands §2 |
| E-l17 | `- a` LB `  - |` (empty nested item) | ⏎ | `- a` LB `- |` (outdent one level, keep the marker) | CM `getContext` + `next.marker(doc,1)` (`:99-107`); Zed 45611 C6; Typora [T-code] differs (§9 #8) |
| E-l18 | `- item` LB `  - sub` LB `  - |` (after E-l17) | ⏎ | `- item` LB `  - sub` LB LB `|` (at top level, the marker goes) | Zed C7 |
| E-l19 | `1. a` LB LB `   1. b` LB LB `   2. |` | ⏎ | `1. a` LB LB `   1. b` LB LB `2. |` (number = parent item + 1; Zed would restart at `1.`) | CM 138; Zed `test_newline_should_not_autoindent_ordered_list` expects `1.` (reject) |
| E-l20 | same, with a following `2. d` | ⏎ | the tail renumbers: `2. |` … `3. d` | CM 141 |
| E-l21 | `1. one` LB LB `2. |` LB LB `3. three` | ⏎ | `1. one` LB LB `|` LB LB `2. three` | CM 123 |
| E-l22 | `- a` LB `  b|` (continuation line of an item) | ⏎ | `- a` LB `  b` LB `- |` (new item). CM stays in the item (`- a\n  b\n  |`). | [T-code] `splitAt` makes the leaf paragraph a sibling item (§9 #6) |
| E-l23 | `- one` LB LB `- two|` (loose) | ⏎ | `- one` LB LB `- two` LB LB `- |` | CM 96; Typora copies `tail` (`y.set("tail",y.get("before").get("tail"))`) [T-code] |
| E-l24 | `- a|` LB `  - b` (item with nested children) | ⏎ | `- a` LB `- |` LB `  - b` (the child moves under the new item for free) | `b.appendChildrenTillEnd(d)` [T-code]; the bytes are the same as CM |
| E-l25 | ` - one` LB `<TAB>- two|` | ⏎ | the prefix bytes are copied verbatim, including the tab | CM 164 |
| E-l26 | `- [ ] item 1` LB `  - [ ] item 1.1|`, and 2 deep | ⏎ | the nested prefix is copied | CM 154, 159 |
| E-l27 | `- <div|>`, `- ```foo|` | ⏎ | no list rule (HTML or code); plain newline or code-newline | CM 45, 149 |

### 2.5 Block conversions on ⏎ (the only rules that change source)

| # | Before | After | Cite |
|---|---|---|---|
| E-f1 | `` ```js| `` on a paragraph line that is not inside code | `` ```js `` LB `|` LB `` ``` ``. The closing fence has the same character and length. The container prefix is repeated on each new line (`> ` / indent). At the end of the document, add one more LB after the closing fence. | hands §2, §5 ("a fence at the end of the document gets an empty paragraph after"); Muya `enterConvert.spec.ts:157`, nested `enterConvertNested.spec.ts:90,109`; regex src §5.2 (`^( *(`{3,}\|~{3,})[ \t]*)([^\n`]+)? *$`) |
| E-f2 | ⏎ inside a code block | LB + the current line's leading whitespace. No language smartness. | hands §5 ("Return after `return x` keeps 2 spaces"); Zed `preserve_indent` |
| E-f3 | `---`/`***` hr | `---` LB LB `|` | hands §2 |
| E-f4 | `\| a \| b \|` (regex `^ *\|([^\|]+\|.+)\|\s*$`) | a header, a delimiter row and one empty body row, with the caret in the first body cell. Recommend: keep the typed header bytes and write the delimiter and body with matching widths (D17: never re-pad the user's rows). Typora instead rewrote the header padded to a minimum width of 4. | hands §2 bytes [T-obs]; D17; Muya `tableConversion.spec.ts:92-170` |
| E-f5 | `\| a \\\| b \|` (escaped pipe) | does NOT convert | Muya `tableConversion.spec.ts:164` |
| E-f6 | `$$`, `<div>` in a list item | converts in place and adds no extra item | Muya `listMathEnterConvert.spec.ts:77-105` |

---

## 3. Backspace at a block start

"Block start" means an empty selection at content start of a leaf block. Mid-text ⌫ is the default delete, except for pair deletion (§5). Each press removes exactly one level.

**Typora's chain** (src §5.4, `backspaceHandler`; the first handler that returns wins, step 1 is table and step 7 the fallback):
1. Table cell (D17).
2. The previous block is an `hr`, or empty, or an empty list item → delete that previous block.
3. Task: drop the checkbox.
4. First block in a quote or list item: lift out one level (`upStream`).
5. `tryConvertListItemToUpperParagraph`.
6. Heading, fence or front matter: become a paragraph.
7. Merge into the previous block.

| # | Before | ⌫ | After | Cite |
|---|---|---|---|---|
| B1 | `- [ ] |text` / `1. [x] |x` | ⌫ | `- |text` / `1. |x`. Delete only `[ ] `. | src §5.4 step 3; CM deletes the whole marker (§9 #4) |
| B2 | `- |item one` LB `- item two` (first of 2) | ⌫ | `item one` LB LB `- item two`. The list is split and the item becomes a paragraph. | hands §2 table [T-obs] |
| B3 | `1. |first` LB `2. second` (after a quote) | ⌫ | `first` LB LB `1. second`. The rest renumbers. | hands §2 [T-obs] |
| B4 | `- a` LB `- |b` LB `- c` (middle item) | ⌫ | `- a` LB LB `b` LB LB `- c`: `upStream` splits the list before and after [T-code `f.upStream`: `[i,r]=s(a)`, `n=a.unwrap()`]. Not observed live; Muya merges into the previous item (§9 #10). | |
| B5 | `- a` LB `  - |b` (nested) | ⌫ | recommended: outdent to `- |b` [INF]. `upStream` on a nested item unwraps it into the parent item as a paragraph; unverified (§9 #8, §10). | plan D16 "item → outdent → paragraph" |
| B6 | `> |quote line` | ⌫ | `quote line`. For a multi-paragraph quote, only the first paragraph lifts out above it; the rest stays quoted. | hands §2 [T-obs]; Muya `backspaceUnwrap.spec.ts:137` |
| B7 | `> > |x` | ⌫ | `> |x` (one level) | CM 183 |
| B8 | `## |Head` | ⌫ | `Head`. Delete the opening marker, and also a closing `##` run (the closing text is not content). | hands §2; Muya `atxHeadingContent/index.ts:64-73` (strips `^ {0,3}#{1,6} *`) |
| B9 | `Heading` LB `---` with the caret at content start (setext) | ⌫ | `Heading`. Delete the underline line too, or it re-parses as a heading. | Muya `setextHeadingContent/__tests__/backspaceHandler.spec.ts:58` |
| B10 | `quote line` LB LB `|first` | ⌫ | `quote line|first`. Delete the separator; the caret goes at the join. | hands §2 [T-obs]; Muya `backspaceUnwrap.spec.ts:91-122` (caret at offset 5) |
| B11 | the first paragraph in the document | ⌫ | no-op | Muya `:123` |
| B12 | `---` LB LB `|text` | ⌫ | the first press selects the hr; the second deletes it. If the previous block is an empty paragraph, delete that block. | src §5.4 ("after a rule") |
| B13 | an empty or single-line fence at 0:0 | ⌫ | `x`. Both fence lines are removed. | src §5.4; [INF] bytes |
| B14 | `- ` (empty previous item) LB `- |x` | ⌫ | the previous empty item is deleted (step 2) | src §5.4 step 2 |

CM's `deleteMarkupBackward` is the alternative: it replaces the marker with spaces first (CM 189), clears numbers in one go (CM 204), and removes extra spaces after a marker (CM 192). It is reused only for source-mode and blank-continuation-line cases (§11).

---

## 4. Tab and Shift-Tab

| # | Before | Key | After | Cite |
|---|---|---|---|---|
| T1 | `- a` LB `- b|` | ⇥ | `- a` LB `  - b`. Indent by the unit of the previous sibling (§0.4). The item's whole subtree moves (continuation lines and children shift by the same indent). | hands §2 [T-obs]; Muya `insertTabAndIndent.spec.ts:181` |
| T2 | `1. a` LB `2. b` | ⇥ | `1. a` LB `   2. b` (unit 3). Renumber the tail (a following `3. c` becomes `2.`). | [INF] unit; Typora regenerates numbers |
| T3 | `- [ ] a` LB `  - b` LB `- [ ] c` | ⇥ on c | `- [ ] a` LB `  - b` LB `  - [ ] c`. In source, task and bullet items are one list. Muya's separate lists (`indentListKind.spec.ts:143-205`) are tree artefacts. | |
| T4 | the first item (no previous sibling) | ⇥ | recommend no-op, swallow the key. Typora: `moreIndent` returns false and the key falls through to the generic Tab path [T-code]; Zed and CM indent textually. | §9 #12; open Q in §10 |
| T5 | a multi-line selection across items | ⇥ | all selected items indent | `moreIndent` iterates `a..l` [T-code] |
| T6 | `  - b|` | ⇧⇥ | `- b`. Remove exactly the indent that puts the item at its parent's marker column (not "up to 2"). Following nested siblings stay nested automatically (their indent equals the new content column). Trailing continuation paragraphs follow for free. | Muya `unindentListChain.spec.ts:106-122`: `- a\n  - b\n` → `- a\n- b\n`; `1. a\n   1. b\n` → `1. a\n2. b\n`; `- [ ] a\n  - [ ] b\n` → `- [ ] a\n- [ ] b\n`; `unindentTrailingContent.spec.ts:97` |
| T7 | ordered outdent | ⇧⇥ | the number becomes parent + 1 and the tail renumbers | Muya `:109`; CM 138 |
| T8 | `- - A` LB `  - B` | ⇧⇥ on B | `- - A` LB `- B` | Muya `unindentReplacement.spec.ts:78` (#3223) |
| T9 | a top-level item | ⇧⇥ | no-op | Muya `unindentListChain.spec.ts:80-103` (#5342) |
| T10 | non-list paragraph or heading | ⇧⇥ | strip one leading `\t` or 1–2 spaces (`/^\u200b*(\t\|( {1,2}))/`) | [T-code] `lessIndent`. This corrects src §5.3, which says "Shift-Tab does nothing". |
| T11 | non-list paragraph | ⇥ | insert a literal `\t` | src §5.3; hands §5; Muya inserts `tabSize` spaces (`insertTabAndIndent.spec.ts:103`, #3273: never NBSP) |
| T12 | front matter / fence | ⇥ | front matter: `indentSize` spaces; fence: a literal tab | [T-code] (`" ".repeat(File.option.indentSize)`); hands §5 [T-obs] |
| T13 | `⌘]` / `⌘[` | | same as ⇥ / ⇧⇥ on list items | style.md §8 |
| T14 | `**bold|**` caret just inside the closer | ⇥ | caret jumps past the closer, no text change | Muya `insertTabAndIndent.spec.ts:216-250`; optional, not in the plan |

---

## 5. Auto-pair

Defaults: brackets and quotes on, markdown symbols off (hands §3; style.md:303-304). Each pairing is its own undo step (`ADD` then `REPLACE`, src §4). Pairing is off while marked text exists (D13).

| # | Input | Context | Result | Cite |
|---|---|---|---|---|
| P1 | `(` `[` `{` | the next char is whitespace, one of `)]}>"'` `` ` ``, `$`, or end (`!/[^\[\]{}()"'\s`>$]/`) | `()` with the caret inside | src §4; hands §3 P1 `(x)` `[x]` `{x}` |
| P2 | `(` etc. | the next char is a word character | no pair | src §4 |
| P3 | `"` `'` | the previous char is not a word letter and not one of `. ? , ! : ~ ) ]`; no preceding `\`; the balance scan says not closing; always pair in an empty block | `""` | src §4; hands §3 P1 |
| P4 | a closer `) ] } " '` | the same char is next | step over, no edit. Typora steps over any equal next char, not only inserted ones (CM tracks inserted ones). | hands §3 P2 [T-obs]; src §4 |
| P5 | ⌫ after an opener | the next char is its partner | delete both. Not inside a `md-before/after` marker. | hands §3 P3; src §4 (`tryRemovePairStart`) |
| P6 | `(` `[` `{` `"` `'` | selection within one leaf | wrap, with the selection kept inside: `(beta)`, `"gamma"` | hands §3 P4; src §4 (`surroundPair`) |
| P7 | `*` `` ` `` `~` | with markdown pairing OFF | replace the selection; no wrap, no pair | hands §3 P4 |
| P8 | `* _ `` ` `` (markdown symbols on) | outside code, not after `\`, not inside `$…$` | rules in src §4: step over an equal next char; pair if the previous is whitespace and the next is not a word char, or the count before the caret is even; `_` inside `a_b` is ignored; `` ``` `` counts as an opener | src §4; `~ = ^` never insert a closer, they only wrap a selection (releases.md §2.3) |
| P9 | `*` in `*x*y` / `_` in `_x_y` | | `*x*y` renders italic; `_x_y` stays literal | hands §3 rendering note |
| P10 | `` ` `` third backtick | at the start of a line | atomic's `autoCloseCodeFence` inserts the closing fence at the third backtick. Typora instead converts on ⏎ (E-f1); keep Typora's. | atomic `edit-helpers.ts:94-138`; hands §5 |

---

## 6. Formatting toggles and keys

Keys follow Typora (style.md §8, src §10): ⌘B strong, ⌘I emphasis, ⌘U underline, ⌃` code, ⌃⇧` strike, ⇧⌘H highlight, ⌘K link, ⌘1–⌘6 heading, ⌘0 paragraph, ⌘= / ⌘- heading level ±1, ⌘\ clear format. Each command closes the undo group (`Isolate::Full`; hands §10).

**Inline toggle algorithm for a span kind K** (strong, emphasis, strike, code, underline).
1. If the selection or caret is inside an existing K span (markers included in the range, as Muya's `start >= token.range.start && end <= token.range.end`, `format.ts:1735-1740`), unwrap: delete the two markers and map the selection (silkdown `shortcuts.ts:46-70`; test `shortcuts.test.ts:157`). [Muya `format.ts:1802`]
2. Else if K spans partly overlap the selection (Muya "neighbors"), unwrap those, then wrap the whole selection once. `highlight::apply` does the same (§7).
3. Else if the selection is non-empty, trim edge whitespace (Muya `:1819-1828`, because `**foo **` is invalid) and insert the marker at both ends. These are two inserts, so the selected bytes do not change (I1). The selection stays around the inner text. hands §3: ⌘B on `zeta` gives `**zeta**`.
4. Else (empty):
   - Inside a word: [INF] silkdown expands to the word and wraps it (`shortcuts.ts:73-85`; test `shortcuts.test.ts:106`).
   - Not on a word: insert `****` with the caret in the middle. [T-obs] hands §10 Run B: ⌘B at `bold:` gives `bold:****`, and typing `B` gives `**B**`.
   - A second ⌘B with the caret inside `**B|**` removes the bold, giving `B`. Observed: "the second ⌘B unbolded B instead of ending the bold" (hands §10 Run B, undo list).
5. A cross-block or multi-line selection applies per line after the block prefix (`- `, `> `, `## `) using `highlight::block_prefix` (`highlight.rs:300`). A blank line is left alone.

Markers: `**`, `*`, `~~`, `` ` ``, `<u>`…`</u>`. For code, if the inner text contains a backtick run, use a longer fence and pad with spaces. [INF]

**⌘K.**
- A selection becomes `[sel](…)`.
- If the clipboard holds a URL or a path under 256 characters, it is used as the href.
- Otherwise write `[sel]()` and put the caret inside the parentheses (src §9, L42310-42335).
- With nothing selected: [INF] `[|]()`.
- D16's paste-URL rules are separate.

**⌘1–⌘6 / ⌘0 / ⌘= / ⌘-** (none are observed live, all [INF]):
- On a line, replace or insert the heading marker after the container prefix.
- Same level again returns to a paragraph (the menu items are checkable).
- ⌘= / ⌘- clamp at 6 and 1, and decreasing at 1 gives a paragraph.
- For a setext heading, changing between level 1 and 2 swaps the underline character; level 3 or more converts to ATX.
- For a multi-line paragraph, only the single-line case is defined.

---

## 7. Highlight in a colour and remove

The reference is `crates/pile/src/highlight.rs`: `apply` at `:215`, `wrap_line` at `:280`, `block_prefix` at `:300`, `Colour::wrap` at `:88`. E2 re-implements it over the E1 parse (`SpanKind::Highlight(Colour)`), where `quiet` is replaced by the parse's code, frontmatter and link-URL ranges.

| Rule | Behaviour | Test |
|---|---|---|
| Yellow | `==text==` (Typora, Obsidian, Bear) | `highlight.rs:386-391` |
| Other colours | `<mark style="background: #RRGGBBA6;">text</mark>` (Highlightr) | `:420-428` |
| Read colour | the nearest named colour to the `background` hex; no style means yellow | `:378-383` |
| Single line | neither form crosses a line | `:370-376` |
| `==` validity | the text must not start or end with whitespace and must not be only `=` | `:370-376` |
| Quiet places | code, frontmatter and link URLs are skipped | `:394-400` |
| Selection with highlights | highlights that touch the selection are absorbed: unwrapped and the whole is highlighted once | `:442-449` |
| Empty selection | acts on the highlight the caret is in, or does nothing | `:431-440` |
| Same colour already applied | nothing to do (`None`) | `:439` |
| Per line | each line is wrapped after its block prefix; leading and trailing spaces and the line ending are kept; blank lines are untouched | `:451-458` |
| Remove | `colour = None` unwraps; nothing to remove gives `None` | `:431-440` |
| Result | the new selection covers the replaced region | `:418-428` |

Recommendation: express the result as a minimal `ChangeSet`. Delete the touched open and close markers, then insert the new open and close at the region ends, rather than replacing the whole region as `apply` does. The inner bytes then stay untouched (I1), and history and marker mapping are better. The selection result is identical. [INF]

---

## 8. Typora behaviour usable as tests (T-obs)

| Test | Input | Key | Expected | Source |
|---|---|---|---|---|
| H1 | `- dash item` LB `- nested|` | ⇥ | `  - nested`; ⇧⇥ restores | hands §2 bytes |
| H2 | `1. one|` | ⏎ + `two` | `1. one` LB `2. two` | hands §2 |
| H3 | `- [ ] dash task|` | ⏎ | `- [ ] next task` | hands §2 |
| H4 | `[ ] bare task` | ␠ | not a task | hands §2 |
| H5 | `*   star bullet one|` | ⏎ + `new item` | `*   new item` | hands §9 |
| H6 | `1) paren ordered|` LB `2) second` | ⏎ + `inserted` | `1) …` LB `2) inserted` LB `3) second` | hands §9 |
| H7 | the four backspace rows | ⌫ | B2, B3, B6, B8 | hands §2 table |
| H8 | pair table P1–P4 | | hands §3 | |
| H9 | type `Q` at the end of `*   star bullet one` | | only that line changes | hands §9 |
| H10 | Run B | ⌘B, `B`, ⌘B | `**B**` then `B` | hands §10 |
| H11 | fence | `` ```python `` + ⏎ | CodeMirror fence, caret inside | hands §5 |
| H12 | empty item or quote line | ⏎ | leaves one level | hands §2 |
| H13 | hr | `---` + ⏎ | hr + a paragraph below | hands §2 |

Property tests (D20): bytes outside each `ChangeSet` are identical for every rule above, and every rule is idempotent on its own output where the table says so.

---

## 9. Conflicts and recommendations

| # | Topic | Typora | CM6 / others | Recommendation |
|---|---|---|---|---|
| 1 | ⏎ on an empty 2nd item of a tight list | exits (hands §2) | CM 93 inserts a blank line and loosens the list; `nonTightLists:false` exits | **Typora.** Do not port CM 93. |
| 2 | Exit shape | blocks separated by a blank line | CM 102 leaves `- two\n|` (lazy-continuation hazard) | **pile's current rule:** replace the empty marker with a blank line. |
| 3 | ⌫ on an empty item | one level per press, immediately (src §5.4) | CM 189 replaces the marker with spaces; CM 204 does the same for numbers | **Typora.** Reuse CM only for blank continuation lines. |
| 4 | ⌫ on a task | drop the checkbox, keep the item | CM removes the whole marker | **Typora.** |
| 5 | ⏎ in a non-empty quote line | [T-code] a new paragraph in the same quote; leaves on the next ⏎ | CM 48: `> one\n> |` (same paragraph); leaves only after two empty lines (CM 51) | **Typora** [INF on bytes]; verify live. |
| 6 | ⏎ on an item's continuation line | [T-code] a new item | CM 132/135 stay in the item | **Typora**; verify live. |
| 7 | Trailing whitespace on ⏎ | the split keeps the text halves | CM trims whitespace before the caret (CM 144-146, 90) | **No trim** (I1). |
| 8 | ⏎ / ⌫ on an empty nested item | [T-code] `upStream` unwraps it to a paragraph in the parent item | CM 138 and Zed 45611 C6 outdent one level | **Outdent** (the plan says "outdent"); verify live. |
| 9 | Ordered number after outdent | | Zed 45779 C6 restarts at `1.`; CM 138 continues | **CM** (parent + 1). |
| 10 | ⌫ at the start of a middle item | [T-code] splits the list | Muya merges into the previous item (`backspaceUnwrap.spec.ts:182`); CM turns the marker into continuation spaces | **Typora split** (B4). |
| 11 | Shift-Tab amount | the list's unit | pile today: fixed 2 (`pad.rs:2090`) | **Unit** (§0.4). |
| 12 | ⇥ on the first item | probably nothing | Zed 45930 C1, CM `indentMore`: indent anyway | **No-op** [INF]. |
| 13 | ⇥ in a paragraph | `\t` | Muya: `tabSize` spaces | **Typora.** Open: `\t` at col 0 of a paragraph turns it into code (§10). |
| 14 | ⏎ on a table header | pads to a min width of 4 | D17: never re-pad | **D17.** |
| 15 | New item's checked state at start or mid | [T-code] start: left unchecked, right keeps; mid: both keep | Zed and CM: always unchecked | **Typora** for start and mid; at the end, unchecked (observed). |
| 16 | ⏎ mid-heading | [T-code] two headings | CM: plain newline | **Typora.** |
| 17 | Markdown-symbol pairing default | off | Muya: on (`config/index.ts:322-324`) | **Off.** |
| 18 | Step-over of closers | any equal next char | CM tracks inserted closers only | **Typora** (hands §3 P2). |
| 19 | Heading `# ` timing | delayed (C7) | immediate parse | reveal-level only; see C7. |
| 20 | Caret in a word, ⌘B | unobserved | silkdown wraps the word | silkdown rule [INF]. |

---

## 10. Needs a live Typora check (not decidable from here)

1. ⏎ on an empty nested item: sibling-of-parent or paragraph in the parent item (§9 #8).
2. ⌫ at the start of a middle item and of a nested item (B4, B5).
3. ⇥ on the first item: no-op or a literal tab (§9 #12).
4. ⏎ in a non-empty quote line and on an item's continuation line (§9 #5, #6).
5. ⏎ mid-heading and at the heading start (E-h2, E-h3).
6. ⌘B with the caret inside a word, and ⌘1 pressed twice.
7. smartSplit inside a link, and with a closed `## x ##` heading.
8. `\t` at col 0 of a paragraph (it would parse as indented code in CommonMark).

---

## 11. Port list

### 11.1 CM6 `lang-markdown/test/test-commands.ts`, every test

`insertNewlineContinueMarkup` (describe at `:37`). **as-is** means expected output equal to ours; **≠** means ours differs, expected given; **✗** means skip.

| Line | Input | Expected (CM) | Verdict |
|---|---|---|---|
| 42 | `one\|` | `one\|` | as-is |
| 45 | `- <div\|>` | `- <div\|>` | as-is |
| 48 | `> one\|` | `> one\n> \|` | ≠ `> one\n>\n> \|` (E-q1) |
| 51 | `> one\n>\n> \|` | `> one\n\n\|` | as-is (E-q2) |
| 54 | `> > one\n> >\n> > \|` | `> > one\n> \n> \|` | as-is modulo the trailing space: ours `> > one\n>\n> \|` |
| 57 | `> > one\|` | `> > one\n> > \|` | as-is |
| 60 | `>>one\|` | `>>one\n>>\|` | as-is |
| 63 | ` - one\|` | ` - one\n - \|` | as-is |
| 66 | ` *  one\|` | ` *  one\n *  \|` | as-is |
| 69 | `+ one\|` | `+ one\n+ \|` | as-is |
| 72 | ` 1. one\|` | ` 1. one\n 2. \|` | as-is |
| 75 | `2)  one\|` | `2)  one\n3)  \|` | as-is |
| 78 | `> - one\|` | `> - one\n> - \|` | as-is |
| 81 | `> one\|\n\n- two\|` (multi-caret) | `> one\n> \|\n\n- two\n- \|` | ≠ quote line per E-q1; list part as-is |
| 84 | ` - one\n    1. two\|` | `… 2. \|` | as-is |
| 87 | ` - one\n   > quoted\|` | `…\n   > \|` | as-is (quote part per E-q1) |
| 90 | `>  \|` | `>\n> \|` | ≠ exits to `\|` (E-q7) |
| 93 | ` - one\n - \|` | ` - one\n\n - \|` | ≠ ` - one\n\n\|` (E-l14) |
| 96 | ` - one\n\n - two\|` | `… \n\n - \|` | as-is (E-l23) |
| 99 | ` - one\n - two\|` | `… - \|` | as-is |
| 102 | ` - one\n - two\n - \|` | ` - one\n - two\n\|` | ≠ blank line before the caret (E-l13) |
| 105 | ` - one\n\n - \|` | ` - one\n\n\|` | as-is |
| 108 | ` - \|` | `\|` | as-is |
| 111 | ` 1. one\n 2. \|` | ` 1. one\n\n 2. \|` | ≠ exits (E-l14) |
| 114 | `> 1. one\n> 2. \|` | `> 1. one\n>\n> 2. \|` | ≠ `> 1. one\n>\n> \|` |
| 117 | `> 1. one\n>\n> 2. two\|` | `…\n>\n> 3. \|` | as-is |
| 120 | `1. one\|\n2. two` | `1. one\n2. \|\n3. two` | as-is (E-l5) |
| 123 | `1. one\n\n2. \|\n\n3. three` | `1. one\n\n\|\n\n2. three` | as-is (E-l21) |
| 126 | `1. one\|\n2. two\n3. three\n1. four` | `…2. \|\n3. two\n4. three\n1. four` | as-is |
| 129 | `- a\n\|bc` | unchanged | as-is |
| 132 | `- a\n  b\|` | `- a\n  b\n  \|` | ≠ `- a\n  b\n- \|` (E-l22) |
| 135 | `- hello\nhello\|` | `- hello\nhello\n\|` | ≠ [INF] new item |
| 138 | `1. a\n\n   1. b\n\n   2. \|` | `…\n\n2. \|` | as-is (E-l19) |
| 141 | same + `\n\n2. d` | `… 2. \|\n\n3. d` | as-is |
| 144 | `1. \|x\n2. y`; `1. x\n2. \|y` | `1.\n2. \|x\n3. y`; `1. x\n2.\n3. \|y` | ≠ keep the trailing space (E-l11) |
| 149 | `- ```foo\|`, `> - ```foo\|` | unchanged | as-is |
| 154 | nested task list continues | `  - [ ] \|` | as-is |
| 159 | task nested 2 deep | `    - [ ] \|` | as-is |
| 164 | ` - one\n\t- two\|` (tabs config) | `\t- \|` | as-is (bytes copied) |

`deleteMarkupBackward` (describe at `:169`):

| Line | Input | Expected (CM) | Verdict |
|---|---|---|---|
| 174 | `one\|` | no-op | as-is |
| 177 | `one\n\|` | no-op | as-is |
| 180 | `> \|` | `\|` | as-is |
| 183 | `> > \|` | `> \|` | as-is |
| 186 | `>   \|` | `> \|` | as-is (source mode) |
| 189 | ` - one\n - \|` | ` - one\n   \|` | ≠ exits to ` - one\n\n\|` |
| 192 | `> - one\n> -    \|` | `> - one\n> - \|` | as-is |
| 195 | ` - one\n   \|` | ` - one\n\|` | as-is |
| 198 | `- one\n    - two\n      \|` | `…\n  \|` | as-is (one unit) |
| 201 | ` - \|` | `\|` | as-is |
| 204 | `1. one\n2. \|` | `1. one\n   \|` | ≠ `1. one\n\n\|` |
| 207 | ` > - \|` | ` > \|` | as-is |
| 210 | `> \|\n> \|\n> \|` (multi-caret) | `\|\n\|\n\|` | as-is |
| 213 | `- Foo\n-\n  \|Welcome` | no-op | as-is |
| 216 | `- \na \|b` | no-op | as-is |
| 219 | tab-normalisation config | | ✗ |

### 11.2 Zed (`crates/editor/src/editor_tests.rs`)

| Test | Line | Cases to port |
|---|---|---|
| `test_newline_task_list_continuation` | 45476 | C1-C3 (continue, `[x]`/`[X]` → `[ ]`, mid-text); C4 (the caret after prefix + extra space is NOT treated as a continuation and keeps the trailing space); C5 (nested keeps indent); C6-C7 (empty nested outdents, then empty top-level exits); C8 (the caret before or inside the prefix: plain newline) |
| `test_newline_unordered_list_continuation` | 45611 | C1-C8 as above for `-`/`*`/`+`; C9 (nested outdent when `tab_size` is larger than the list indent; ours uses the item's unit); C10 (skip, tab stops) |
| `test_newline_ordered_list_continuation` | 45779 | C1-C5 as-is. C6 expects `1.` after outdent: ≠ ours continues parent + 1 (§9 #9). C7-C8 as-is. |
| `test_newline_should_not_autoindent_ordered_list` | 45903 | ≠ same reason (expects `1.`) |
| `test_tab_list_indent` | 45930 | C1-C6 only when a previous sibling exists (ours: the unit; `- ` gives 2, `1. ` gives 3); C7 (`ˇ  - sub item` at col 0 indents the line); C1/C5 (first or empty item) ≠ ours is a no-op (T4). C8 (setting) ✗. |

### 11.3 Muya (`packages/muya/src/block/content/...`)

| File:line | Check | Port as |
|---|---|---|
| `paragraphContent/__tests__/enterHandler.spec.ts:93,132,162` | split mid, at 0, at the end; caret placement | E-p1..3 |
| `backspaceUnwrap.spec.ts:91,105,123,137,150,163,182` | merge, the join caret, first paragraph no-op, unwrap quote, unwrap first item, first-of-many keeps the rest, middle item (Muya merges; ours splits) | B10, B11, B6, B2; the last ≠ B4 |
| `unindentListChain.spec.ts:80-122` | Shift-Tab no-ops and the five outdent cases | T6-T9 |
| `unindentTrailingContent.spec.ts:97,119` | trailing paragraphs follow the item | T6, assert that only the indent bytes changed |
| `unindentReplacement.spec.ts:78` | `- - A` | T8 |
| `unindentListKindSplit.spec.ts:128-250` | tree artefacts | ✗, except the source outputs `- a\n- [ ] b\n` and `- a\n- [ ] b\n- c\n` as T6 byte checks |
| `indentListKind.spec.ts:143-228` | tree artefacts; undo restores | ✗ except the undo case |
| `insertTabAndIndent.spec.ts:103-180,181,197,216,234` | Tab in a paragraph, indent/outdent bytes (`- a\n  - b\n`), closing-marker jump | T11 (ours `\t`), T1, T6, T14 (optional) |
| `enterConvert.spec.ts:95,141,157,199` | `$$`/fence conversion; text after `$$` does not convert (#5364) | E-f1, C12 |
| `enterConvertNested.spec.ts:90,109` | fence in a quote or list item stays nested | E-f1 |
| `tableConversion.spec.ts:92-170` | table on ⏎, caret in the first body cell, escaped pipe | E-f4, E-f5 |
| `listMathEnterConvert.spec.ts:77-105` | conversions in a list item add no item (#2276) | E-f6 |
| `enterListItemEmptyFirst.spec.ts:105-130` | #4644: no item without content | tree-only; ✗ |
| `deleteMerge.spec.ts:87-216` | forward Delete merges; #1845 nested list is not stranded; #5423 quote stays quoted | forward-delete tests for D14 (not this tranche) |
| `atxHeadingContent` / `setextHeadingContent/__tests__/backspaceHandler.spec.ts:58,72` | heading ⌫ → paragraph; mid-text left alone | B8, B9 |

### 11.4 Atomic and silkdown (CM6 editors)

| File:line | Check | Port as |
|---|---|---|
| `atomic-editor/src/__tests__/edit-helpers.test.ts:37-83` | `*`+␠ consumes the closer; `  **`, `> **`; not after prose or in code | the P-sym rule in C-section |
| `…/edit-helpers.test.ts:84-120` | auto-close fence on the third backtick | not adopted (E-f1 converts on ⏎) |
| `silkdown/packages/core/test/integration/shortcuts.test.ts:57-157` | ⌘B/⌘I/⌘`: wrap, unwrap, word expansion, `**` on whitespace (caret at offset 8), read-only, own undo step | §6 steps 1-4 |

### 11.5 pile's existing tests to carry forward

| File:line | Check |
|---|---|
| `crates/pile/src/markdown.rs:757` | `enter_continues_lists_numbers_tasks_and_quotes` (`- one`, `  * nested`, `9. nine` → `10. `, `3) three`) |
| `crates/pile/src/highlight.rs:356-458` | all the highlight tests (§7), including `run()` with `«»` and `\|` markers (`:403`) |