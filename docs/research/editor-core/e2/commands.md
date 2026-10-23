# D14 pure editing commands: spec for pile-markdown

Every `path:line` below was read in this session. Anything not observed is marked **[INFERENCE]**.

Paths:
- `CM` = `~/ref/codemirror`
- `commands.ts` = `CM/commands/src/commands.ts`
- `cursor.ts` = `CM/view/src/cursor.ts`
- `Z` = `~/ref/zed/crates/editor/src`
- `infra` = `docs/research/editor-core/infra.md`
- `cm6-state` = `docs/research/editor-core/cm6-state.md`

## 0. Summary

- CM6 has **no kill ring**, and its pure-command tests are thin:
  - `test-commands.ts` covers only indent, newline-keep-indent, newline-and-indent, deleteTrailingWhitespace, deleteGroupForward/Backward and moveLine.
  - `deleteCharBackward`, `transposeChars`, `splitLine`, `selectLine`, `deleteToLineEnd`, `cursorChar*Logical` and `wordAt` have **no upstream tests**.
  - The Zed tests below are the only upstream tests for kill ring and transpose.
- pile departs from CM6 in six places:
  1. Backspace follows AppKit's script-dependent rule. CM6 always removes extending chars one at a time.
  2. ⌥←/⌥→ use "skip separators, then word end/start". CM6 uses category runs.
  3. ⌥⌫ deletes trailing punctuation and space together with the word.
  4. Double-click selects one UAX#29 segment. CM6 selects a category run.
  5. Kill ring is a separate buffer. Zed's `kill_ring_cut` also writes the system clipboard.
  6. Positions are bytes and line breaks are `\n`, `\r` or `\r\n` (CRLF is 2 bytes). The CM6 `±1` over a line break must become "the whole break".
- pile-markdown has no grapheme or script helper yet. Grep for `grapheme|find_cluster|word_at|CharCategory|unicode-segmentation` over `crates/pile-markdown` found nothing.
- Existing pile API:
  - `SelRange::{cursor, range, with_assoc, from, to, head, anchor, is_empty}` (`selection.rs:27-71`).
  - `Text::{line_at, line_of, line, char_at, slice, slice_to_string}` (`text.rs:79-171`).
  - `UserEvent::{Input, Delete(Backward|Forward|Selection), Select(Keyboard|Pointer)}` (`transaction.rs:18-56`).
  - `state.read_only` (`state.rs:65`).

## 1. CM6 source map

Legend: **P** = pure (takes `{state, dispatch}`). **L** = layout (takes `EditorView`). **P\*** = typed as a view `Command` but needs no layout. Pile ports it pure and adds a `Layout` hook only if noted.

### 1.1 Motion

| CM6 | Lines | What it does | P/L |
|---|---|---|---|
| `moveSel` | `commands.ts:25-31` | Maps all ranges. Returns false if the selection is unchanged, **comparing assoc too** (`eq(…, true)`). Dispatches a select event. | P |
| `rangeEnd` | `:33-35` | A non-empty range collapses to `to` (forward) or `from` (backward). | P |
| `cursorChar{Forward,Backward}Logical` | `:56-75` | At line edge: ±1 across the break, clamped to the doc. Else `findClusterBreak(line.text, …)`. Result `cursor(pos, forward ? -1 : 1)`, i.e. assoc points back at the char just crossed. | **P** |
| `cursorCharLeft/Right`, `cursorChar{Forward,Backward}` | `:47-54` | `view.moveByChar` (`cursor.ts:79-100`): visual bidi step. Crosses the line break as a `"\n"` char. | L |
| `cursorGroup*` | `:77-90`; `cursor.ts:102-110` | Skip leading Space, then continue while the category is unchanged. | L (the `by` hook is pure logic) |
| `cursorGroupForwardWin` | `:92-109` | Ends at the start of the next group. | not needed |
| `cursorSubword*` | `:114-169` | camelCase/underscore stops, plus `Intl.Segmenter` for CJK. | L (pure logic) |
| `cursorLineUp/Down`, `cursorPage*` | `:203-255`; `cursor.ts:112-` | y-scan. | L |
| `cursorLineBoundary*` | `:257-281` | Wrap boundary, then logical. **Backward lands at the end of indentation first** (Home toggle, `:260-264`). | L |
| `cursorLineStart/End` | `:284-286` | `lineBlockAt(head).from/to`. For a pure paragraph version use `Text::line_at`. | P\* |
| `cursorDocStart/End`, `selectDocStart/End`, `selectAll` | `:417-444` | Plain selections. | P |
| `extendSel` | `:311-319` | Keeps the anchor and takes the head, goal and assoc from the moved range. | P |
| `select*` | `:321-414` | Same as `cursor*` but through `extendSel`, with **no collapse of a non-empty range**. | as above |

### 1.2 Selection of words and lines

| CM6 | Lines | Rule |
|---|---|---|
| `state.wordAt(pos)` | `state/src/state.ts:382-397` | Cluster-wise expand while `cat == Word`. Returns null if `start == end`. Used for word-only selection. |
| `groupAt(state, pos, bias)` | `cursor.ts:15-36` | Double-click. Empty line → cursor. `linePos==0` → bias forward; `linePos==line.length` → bias backward. Take the cluster on the bias side, then expand while the category matches. |
| `rangeForClick` type 3 | `view/src/input.ts:553-565` | Triple-click selects the line, plus the line break if `to < doc.length && to == line.to`. |
| Drag-extend by granularity | `input.ts:589-595` | Union of `rangeForClick(start)` and `rangeForClick(cur)`. The head is on the side of the current pointer. |
| `selectLine` | `commands.ts:447-451` | `selectedLineBlocks` (`:700-715`) → `range(from, min(to+1, len))`. Blocks merge for ranges on the same or adjacent lines (`upto = endLine.number + 1`). A non-empty range ending exactly at a line start excludes that line (`:704`). Includes the trailing break. |

### 1.3 Deletion

| CM6 | Lines | Rule |
|---|---|---|
| `deleteBy(target, by)` | `:519-548` | Returns false if `state.readOnly` or no change. Per range: |
| | | • Non-empty: expand both ends out of atomic ranges. Event `delete.selection`. |
| | | • Empty: `by(range)` gives the target. `target<from` → `delete.backward`, `target>from` → `delete.forward`. The target is atomic-skipped in that direction. |
| | | • Result cursor assoc is `from < range.head ? -1 : 1` (`:539`). `from==to` leaves the range untouched. |
| `skipAtomic` | `:550-556` | Only moves `pos` if `from < pos < to` strictly inside an atomic range. Takes `to` if forward, else `from`. Only `EditorView` targets have atomic ranges. Pile needs an `Atomic` provider. |
| `deleteByChar` | `:558-576` | Three branches (below). |
| `deleteGroupBackward/Forward` | `:588-612` | Walk clusters. Keep the first char's category. A single space at `pos==head` is not counted (`nextChar != " " \|\| pos != range.head`). Stop at the line edge. If nothing moved (`pos == head`) and not on the first/last line, cross the break. |
| `deleteToLineEnd` | `:623-626` | `head < lineEnd ? lineEnd : min(len, head+1)`. |
| `deleteToLineStart` | `:631-634` | `head > lineStart ? lineStart : max(0, head-1)`. |
| `deleteLineBoundary*` | `:638-648` | Same, with the wrap boundary (L). This is what ⌘⌫ binds on mac (`:1059-1060`, changelog 6.3.0 `CHANGELOG.md:127`). |
| `deleteTrailingWhitespace` | `:652-671` | Deletes `\s+$` on every line. |
| `splitLine` | `:674-683` | Replaces the range with a break. The cursor stays at `range.from` (⌃O). |
| `transposeChars` | `:685-697` | Cursors only; no-op at doc start or doc end. See §3.8. |
| `deleteLine` | `:776-793` | Block `[from-1, to]`, or `[0, to+1]` on the first line. Its selection step uses `moveVertically` (L). |
| `insertNewline` | `:796-799` | `replaceSelection(lineBreak)`, event `input`. |
| `insertNewlineKeepIndent` | `:803-815` | Inserts a break plus the leading `\s*` of `lineAt(range.from)`. Cursor after the indent. |
| `newlineAndIndent` | `:836-859` | Indent service, bracket explode, `from = line.from` if the prefix is blank, skips whitespace after the cursor. Markdown replaces this with list continuation (D16, `cm6-state` §6.8). Port only the "blank prefix cleared" and "trailing whitespace after cursor swallowed" shape (`:848-850`). |

`deleteByChar` branches (`commands.ts:558-576`):

1. **Indent-unit** (`byIndentUnit && !forward`, `pos>line.from`, `pos<line.from+200`, prefix is only space/tab):
   - Last char is a tab → `pos-1`.
   - Else `col = countColumn(before, tabSize)`, `drop = col % unit || unit`. Walk back over at most `drop` spaces.
2. **Normal:** `findClusterBreak(text, pos, forward, includeExtending=forward)`.
   - Backward therefore passes `includeExtending=false` and removes combining marks one at a time (changelog `CHANGELOG.md:241`).
   - If no move (`targetPos==pos`) and this is not the first/last line, `±1` across the break.
3. **Backward VS rule** (`:570-571`): if the removed slice contains U+FE00–FE0F, break once more so the selector is not orphaned (changelog `CHANGELOG.md:119`).

### 1.4 Character categories

`state/src/charcategory.ts`:
- `Space` = `!/\S/` (`:25-27`).
- `Word` = `[\p{Alphabetic}\p{Number}_]` (`:11`), or any char in the language's `wordChars`.
- Else `Other`.
- The categorizer takes the string slice of one cluster.
- Tests are 3 trivial asserts (`state/test/test-charcategory.ts:9-26`).

## 2. AppKit ground truth (`infra` §2.2, §3.1–3.2)

| Fact | Source |
|---|---|
| →/← move per extended grapheme cluster in all scripts. Devanagari uses GB9c. | `infra:188` |
| ⌫ (`deleteBackward:`) removes a whole cluster for Latin, Cyrillic, emoji (👍🏽, keycap, family, flag) and decomposed Hangul. | `infra:179` |
| ⌫ removes **one code point** for Arabic, Hebrew niqqud, Devanagari (`कि`→`[U+093F][U+0915]`), Bengali (`ক্ষ` = 3 presses), Tamil, Khmer, Lao, Myanmar and Thai (`กี่` → `[0E48][0E35][0E01]`). | `infra:180-186` |
| ⌃⌫ (`deleteBackwardByDecomposingPreviousCharacter:`) always removes one code point. `é` → `[◌́][e]`; Hangul → 3 jamo. | `infra:187` |
| ⌥→ skips separators, stops at the **end** of the next word. ⌥← skips separators backward, stops at the **start**. Boundaries are CFStringTokenizer word boundaries. | `infra:172-174` |
| ⌥⌫ deletes from the caret to the ⌥← target, using the **finer** double-click segmentation. Trailing punctuation and space go with the word (`[e.g. ]`, `[world! ]`, `[Hello, ]`). | `infra:175` |
| Double-click = one UAX#29 segment. Punctuation is not grouped (`[*][*][bold]`); `It's`, `e.g`, `foo_bar`, `3.14` are single words; `well-known` splits. | table at `infra:157-164`, `:176` |
| Latin, markdown, Hebrew, Devanagari and emoji: `split_word_bound_indices` equals AppKit double-click exactly. | `infra:192` |
| Issue #83: UAX#29 alone is not editor word motion; a skip-separators layer is needed. | `infra:207` |
| ⌃K = `deleteToEndOfParagraph:` into a kill buffer. The pasteboard is untouched. ⌃Y yanks it. Verified removing 40 chars to the paragraph end (hard line, not visual). | `infra:247-248`, `:270-271` |
| ⌃T in `a\|bc` → `bac`. | `infra:272` |
| ⌃O in `a\|bc` → `a\nbc`, caret stays at 1. | `infra:273` |
| ⌃A/⌃E = paragraph start/end. ⌘←/⌘→ = visual line. ⌘⌫ = visual line (layout). | `infra:245-246`, `:264-269` |
| `unicode_words` treats a segment as a word iff any char is alphanumeric (`has_alphanumeric`). | `~/ref/unicode-segmentation/src/word.rs:1013-1018` |

## 3. Rule table for pile-markdown

Notation:
- `pos` is a byte offset. `line` = `Text::line_at(pos)`. `LB` = the whole line break at the line end (1 or 2 bytes).
- `G` = `unicode_segmentation::graphemes(true)` run over the **contiguous text of the line**. Never use the chunked `GraphemeCursor` (`infra:211`, plan D14).
- Words are `split_word_bound_indices` on the line text, with the same rule.
- All commands return `Option<TransactionSpec>`. `None` when `read_only` or when nothing changed.

### 3.1 Caret motion (pure, logical)

| Command | Rule | Source |
|---|---|---|
| `move_char(fwd)` | Non-empty range → `cursor(to)` / `cursor(from)`, no step. Empty → the next/previous `G` boundary in the line. At line edge, cross the whole `LB`. No-op at doc ends. Result assoc: forward → `Before` (-1), backward → `After` (+1). | CM6 `:33-39`, `:56-67`; clusters `infra:188` |
| `select_char(fwd)` | Anchor stays. The head moves by the same step even if the range is non-empty. No collapse. | CM6 `:311-343` |
| `move_word(fwd)` | Non-empty → collapse as above. Else the word rule in §3.2. | CM6 `:77-79` shape; AppKit `infra:172-174` |
| `select_word(fwd)` | Same target, `extendSel`. | CM6 `:345-358` |
| `move_to_paragraph_edge(start/end)` (⌃A/⌃E, ⌥↑/⌥↓) | `cursor(line.from)` / `cursor(line.to)`, the hard line before the break. Assoc +1 at start, -1 at end. | CM6 `:284-286`; AppKit `infra:268`, `:304` |
| Doc start/end, select all | Plain. | CM6 `:417-444` |
| Atomic skip | After computing the target, if it lies strictly inside a hidden-marker atomic range, push to its edge in the direction of travel. | CM6 `:550-556`; `cm6-state` §6.8 |

The atomic provider is implemented by D10.
- Typora reveals a marker when the caret touches either outer edge, and arrows then step through marker chars one by one (`hands.md:11`).
- So a range is "hidden/atomic" only while not revealed, and the target is evaluated against the post-move reveal state **[INFERENCE: `cm6-state` §6.8]**.

### 3.2 Word motion (AppKit rule, replaces CM6 group)

`word_like(seg)` = `seg.chars().any(char::is_alphanumeric)`, the same as `unicode_words` (`word.rs:1013`).

| Command | Rule | Source |
|---|---|---|
| ⌥→ `next_word_end(pos)` | From `pos`, find the first word-like segment whose end is `> pos`. Return its end. Segments before it, whether whitespace, punctuation or emoji, are skipped as separators. | AppKit `infra:173`; samples: `[Hello][, world][! It's][ e.g][. foo_bar][ 3.14][ well][-known]`; md `[**bold][** \`code][\` [link][](http][://x.com][/a][)]`; emoji `[a][ é][ 👨‍👩‍👧 🇯🇵🇺🇸 b]` |
| ⌥← `prev_word_start(pos)` | Mirror of ⌥→. The first word-like segment whose start is `< pos`. Return its start. | `infra:174` |
| Line edge | If no word-like segment remains on this line in the direction, continue onto the adjacent line (cross the whole `LB`) and repeat, to the doc edge. **[INFERENCE: not probed.]** CM6 `moveByChar` crosses lines in the same way (`cursor.ts:85-91`). | |
| Granularity | Motion uses CFStringTokenizer-grained boundaries. Selection and deletion use the finer segmentation: zh `[2,4,5,9]` for motion against `[2,4,5,7,9]` for double-click. pile's default `WordBreaker::motion_boundaries` and `selection_word_at` are identical for scripts where UAX#29 matched. For CJK and Thai they diverge, and the platform segmenter supplies both. | `infra:166-169`; plan D14 |

### 3.3 Backspace and forward delete

| Command | Rule | Source |
|---|---|---|
| `delete_char_backward` (⌫, ⌃H) | Non-empty → delete the selection. Empty:<br>(a) `pos==line.from`, `line>0` → delete the whole preceding `LB` (CRLF = 2 bytes).<br>(b) else `c` = last grapheme cluster before `pos`. If `script(first scalar of c)` ∈ **DECOMPOSE**, delete **only its last scalar**. Else delete all of `c`.<br>Cursor assoc After. | CM6 `:558-576`; AppKit `infra:179-187` |
| DECOMPOSE set | Arabic, Hebrew, Devanagari, Bengali, Tamil, Thai, Lao, Khmer, Myanmar are verified (`infra:180-186`). Other Brahmic scripts (Gurmukhi, Gujarati, Oriya, Telugu, Kannada, Malayalam, Sinhala, Tibetan) **[INFERENCE]**. Needs `unicode-script` or `icu_properties`; the script of a base letter is not Inherited. | `infra:213` |
| `delete_char_forward` (fn-⌫, ⌃D) | Empty → delete the whole next cluster, or the `LB` at line end. Same atomic handling. **No probe data for AppKit `deleteForward:` on Indic.** `infra:213` says "specify the same way", but nothing was measured. Recommend probing. Until then use the whole cluster, as CM6 does (`includeExtending=true`, `:559`). | CM6 `:586`; **[INFERENCE]** |
| `delete_backward_by_decomposing` (⌃⌫) | Always one scalar. NFD-decompose the cluster before the caret, then drop its last scalar (`é` → `e`; `한` → two jamo, then one). Needs a normalisation crate. | `infra:187`; **[INFERENCE: normalisation crate]** |
| Indent-unit deletion (CM6 branch 1) | **Not in the default paragraph path.** Neither AppKit nor Typora has it (Typora: "Mid-text Backspace is native", `source.md:295`). If pile wants it, restrict to fence/source lines, taking `unit` from config: tab → 1 byte; else `drop = col % unit \|\| unit`, spaces only, cap 200. D16 decides. | CM6 `:560-566`; **[INFERENCE]** |
| VS16 rule | Not needed when whole clusters are deleted, because the selector is part of the cluster. Port it only if the DECOMPOSE branch can be reached with a trailing VS. It cannot be, in any listed script. | CM6 `:570-571` |
| Block-start Backspace | **Not D14.** The Typora chain (cell → delete hr → task → lift → heading→paragraph → merge) runs before this command (`source.md:294-304`). D14's version applies only when the chain declines, i.e. mid-text or inside a source line. | `source.md:295`; plan D16 |
| `⌘⌫` | Layout (visual line start). The pure paragraph version `delete_to_paragraph_start` is `head > line.from ? line.from : prev LB`. Typora expands markup, extends to line start, then deletes (`source.md:306`). | CM6 `:631-634` |

CM6 deltas: backward deletion of `e+◌̣+◌̂` removes one mark per press in CM6 (changelog 0.19.8, `CHANGELOG.md:241`, `cm6-state` §6.5). AppKit removes the whole cluster for non-DECOMPOSE scripts. This is the one place where CM6's backspace rule must be inverted.

### 3.4 Word deletion

| Command | Rule | Source |
|---|---|---|
| `delete_word_backward` (⌥⌫) | Empty range. Target = **word-start**. Move left over non-word segments, then over one word segment, using **selection granularity**. Delete `[target, pos)`. Examples: `Hello, world! It's e.g. foo_bar` → backspaced chunks `[foo_bar][e.g. ][It's ][world! ][Hello, ]`. A non-empty range deletes the selection. | AppKit `infra:157-164` (the del column), `:175` |
| | Emoji are **units** for deletion: `[🇺🇸][🇯🇵][👨‍👩‍👧 ][é ][a ]`. So for deletion, the word-like test is "not whitespace-only and not ASCII/Unicode punctuation", where emoji and flags count as words, unlike motion. **[INFERENCE: the exact predicate is not probed.]** | `infra:162` row emoji |
| | Doc start or line start with nothing before: if `pos==line.from`, delete the preceding `LB` only. Mirrors `deleteByGroup` (`:592-595`). | CM6 `:588-605` |
| `delete_word_forward` (⌥⌦) | Mirror: skip separators, then one word, delete `[pos, end)`. **No AppKit probe.** CM6 test `one\| two three` → `one\| three` is the same shape (`test-commands.ts:160-161`). | **[INFERENCE]** |
| Line-edge | If only whitespace remains to the line edge, delete through it, then stop. If nothing was deleted and a neighbouring line exists, delete the `LB`. | CM6 tests `:172-176`, `:205-209` |

CM6 delta: CM6's `deleteGroupBackward` on `world! |` deletes only `! ` (the punctuation group); AppKit deletes `world! `. CM6 splits `It's` at `'` because `'` is Other (`cm6-state` §6.8); AppKit keeps it whole.

### 3.5 Select word, line, paragraph

| Command | Rule | Source |
|---|---|---|
| `select_word_at(pos, assoc)` (double-click) | Empty line → cursor. `pos==line.from` → bias forward. `pos==line.to` → bias backward. Otherwise bias = assoc. Select the **one UAX#29 segment** containing the char on the bias side. That is a word, a single punctuation char, or a whitespace run (`[ ]`, `[,]`, `[*]`, `[*]`). | CM6 `cursor.ts:15-36` (bias logic only); AppKit `infra:158-164` |
| `word_at(pos)` | The word-like segment touching `pos` on either side, else None. Port of `wordAt`. | CM6 `state.ts:382-397` |
| `select_line_at(pos)` (triple-click, ⌘L-equivalent) | `[line.from, line.to + len(LB)]`. The break is included only if `line.to < doc.len`. | CM6 `input.ts:553-565`. AppKit includes the terminator **[INFERENCE]** |
| `select_line` (command) | Merge selected line blocks (same or adjacent lines). A non-empty range ending at a line start excludes that line. `range(from, min(to+LB, len))`. | CM6 `:447-451`, `:700-715` |
| Drag-extend by word/line | `from = min(startRange.from, curRange.from)`, `to = max(…)`. Head on the side of the current pointer. | CM6 `input.ts:589-595` |
| `select_paragraph` (⌥⇧↑/↓) | Head to the paragraph start/end. | `infra:243` (selector name only) |

### 3.6 Kill ring (⌃K / ⌃Y)

The state is editor-local: `Option<KillRing { text: String, can_append: bool, anchor: (doc-id, pos) }>`. **It is not the clipboard and never writes to it.** Verified: ⌃K leaves the pasteboard unchanged (`infra:271`).

| Command | Rule | Source |
|---|---|---|
| `kill_to_paragraph_end` (⌃K) | Per range: non-empty → delete the selection and store its text. Empty → `head < line.to ? delete [head, line.to) : delete the whole LB at line.to` (no-op at doc end). Store the removed text. | CM6 `:623-626` (shape); AppKit `infra:247`, `:270`; Zed `clipboard.rs:426-449` |
| Append | If one range, empty, `ring.can_append`, and the caret equals the previous kill position (same buffer, same row and column): `ring.text += removed`. Otherwise replace the ring text. | Zed `clipboard.rs:468-500` |
| `yank` (⌃Y) | Insert `ring.text` at every range, replacing non-empty selections. Cursor after the text. Set `can_append=false`. Empty ring → no-op. | Zed `clipboard.rs:514-529`; test `editor_tests.rs:10780-10790` |
| Reset | Zed: yank clears append; any move that changes the position breaks the same-position check. | Zed test `:10751-10780` |
| Undo | The kill is an ordinary delete transaction (`UserEvent::Delete`). Yank is an insert. | |

Unverified on AppKit: whether successive ⌃K accumulate, and what ⌃K does with a non-empty selection. Zed follows Emacs, and so does the spec above **[INFERENCE]**. Probe on `NSTextView` before locking.

### 3.7 ⌃O (open line)

| Rule | Source |
|---|---|
| Replace each range with one line break (use the document's break convention). Cursor at `range.from`. Plain break: no list continuation, no indent. | CM6 `splitLine` `:674-683`; AppKit `infra:273` |

### 3.8 ⌃T (transpose)

| Case (`\|` = caret) | Result | Source |
|---|---|---|
| `a\|bc` | `bac`, caret 2 (after both) | AppKit `infra:272`; Zed test `editor_tests.rs:9455-9461` |
| `ba\|c`, caret 2 | `bca`, caret 3 | Zed `:9463-9468` |
| `bca\|`, caret 3 (end of line) | Swaps the **two chars before** the caret: `bac`, caret 3 | Zed `:9470-9475`; Zed impl `editor.rs:7907-7911` |
| `abc\|\nde` | `acb\nde`, caret 3 | Zed `:9480-9487` |
| `acb\n\|de` (line start) | Swaps `\n` with the next char: `acbd\ne`, caret 5 | Zed `:9489-9496`; CM6 `:690` (`pos==line.from ? pos-1`) |
| `acbd\n\|e` | `acbde\n`, caret 6 | Zed `:9498-9504` |
| Caret at doc start | No-op | CM6 `:688`; Zed `:7913-7915` |
| Doc end | CM6 no-op; Zed swaps the last two | pile: see below |
| Non-empty range | Skipped, left unchanged | CM6 `:688`; Zed `:7905-7906` |
| Multiple carets | Each swaps independently. A later caret is skipped if its swap overlaps the previous one. | Zed `editor.rs:7931`; test `:9512-` |

Pile rule: swap the grapheme cluster before the caret with the one after it (CM6 `findClusterBreak`, `:690-691`). Do **not** do Zed's per-`char` swap. At line end, swap the previous two clusters (Zed). Treat CRLF as one unit. Returns None when `read_only`, at doc start, with fewer than two clusters available, or on any non-empty range.

Whether a swap may cross a line break in AppKit is **[INFERENCE: unprobed]**. Both CM6 and Zed allow it.

## 4. Where pile must differ from CM6

| # | CM6 | pile | Source |
|---|---|---|---|
| 1 | `deleteCharBackward` uses `includeExtending=false`: one combining mark per press. | Whole cluster, except one scalar for DECOMPOSE-script bases. | CM6 `:572`; `infra:179-186` |
| 2 | Forward deletion removes a whole cluster. | Same by default. Needs a probe for Indic. | CM6 `:586` |
| 3 | Group motion = category run (`**` is one group; skip one leading Space group). | AppKit: skip separators, stop at the word end (⌥→) or start (⌥←). | CM6 `cursor.ts:102-110`; `infra:172-174` |
| 4 | `deleteGroupBackward` removes only the group before. | Removes trailing punctuation and space with the word. | CM6 `:588-605`; `infra:175` |
| 5 | `It's`, `foo.bar` split at Other chars. | UAX#29 keeps `It's`, `e.g`, `foo_bar`, `3.14`, `x.com` whole. `well-known` splits. | `cm6-state` §6.8; `infra:176` |
| 6 | Double-click `groupAt` = category run (Word / Space / Other). | One UAX#29 segment. | CM6 `cursor.ts:15-36`; `infra:158-164` |
| 7 | Word motion and delete use the same boundaries. | Two granularities for CJK/Thai. | `infra:166-169` |
| 8 | Indent-unit deletion on Backspace. | Not in paragraph text. | CM6 `:560-566`; `source.md:295` |
| 9 | No kill ring; ⌃K = `deleteToLineEnd`. | Separate kill buffer, ⌃Y. | `infra:271`; Zed kill ring |
| 10 | `transposeChars` is a no-op at doc end. | Swaps the last two clusters. | CM6 `:688`; Zed `editor.rs:7907-7911` |
| 11 | `±1` over line breaks. | Whole break (1 byte `\n`/`\r`, 2 bytes `\r\n`). `Text::line` is built on the rope so CRLF is never split (`text.rs:151-152`). | CM6 `:59-61` |
| 12 | Left/right are bidi-visual (`cursorCharLeft`). | The pure layer exposes only Forward/Backward. Left/Right are L. | CM6 `:47-49` |
| 13 | `cursorLineBoundaryBackward` goes to the end of indentation first. | ⌘← and ⌃A are plain edge moves (AppKit). Skip the Home toggle. | CM6 `:260-264`; `infra:245`, `:268` |
| 14 | `rangeEnd` collapse on non-empty selections. | Keep (also standard AppKit). | CM6 `:33-35` |
| 15 | `moveSel` returns false for an unchanged selection, including assoc. | Keep (`SelRange::eq_with(.., true)`, `selection.rs:110`). | CM6 `:25-31` |
| 16 | Zed `kill_ring_cut` writes the clipboard (`cut_common`). | Must not. | Zed `clipboard.rs:468`; `infra:271` |
| 17 | Zed append key = (buffer, row, column). | Same idea, expressed as (doc id, byte pos). | Zed `clipboard.rs:474-478` |

## 5. Typora deltas (`docs/research/typora/`)

| Behaviour | Source |
|---|---|
| Mid-text Backspace is native (browser contenteditable), followed by a re-render. A source-offset Backspace-at-0 chain runs only at a block start. | `source.md:295` |
| Backspace deletes an auto-paired opener together with its closer when the next char is the partner. Not applied inside `.md-before/.md-after` metas. | `source.md:258`; `hands.md:156` (D16, not D14) |
| ⌘⌫ expands the block's markup, extends the selection to line start, then deletes. | `source.md:306` |
| Arrow keys step through each revealed marker char one by one. Reveal on caret adjacency, both outer edges. | `hands.md:11`, `:355` |
| Undo coalesces per block, per edit kind, within 3 s. | `hands.md:13` |
| Typora's own ⌥-word, ⌃K, ⌃T and select-word behaviour is browser-native; grepping `hands.md` and `source.md` for these found no decoded Typora-specific rule. | grep, no hits |

## 6. Upstream tests

### 6.1 `commands/test/test-commands.ts` (all 259 lines enumerated)

State-only tests use `cmd(mkState(...), command)` (`:11-14`) and the `stateStr` marker syntax (`|` caret, `<` `>` range). Port the marker parser first.

| Lines | Test | Applies to pile? |
|---|---|---|
| 17-31 | `indentMore`: adds indentation; all lines in a range; no double indent of a line; ignores lines where a range ends at the line start | D16 structure editing (not D14). Pure. |
| 33-50 | `indentLess`: removes indentation; one unit; range; tabs; can split tabs (`"\tone\|"` → `"  one\|"`) | D16. Pure. |
| 52-68 | `indentSelection`: needs `javascriptLanguage` | No (language-specific). |
| 70-83 | `insertNewlineKeepIndent`: keeps indentation; keeps zero indentation; deletes the selection | **Port** (3 tests): plain `insertNewline` family. |
| 85-115 | `insertNewlineAndIndent`: `{\|`, multiple selections, text after the cursor, "clears empty lines before the cursor" (`"    \|"` → `"\n\|"`), deletes selected text, bracket explode ×4 | Mostly JS-indent. **Port only** "multiple selections" (`:93`, shape), "isn't confused by text after the cursor" (`:96`), "clears empty lines before the cursor" (`:99`), "deletes selected text" (`:102`) as shape tests for D16's Enter. The bracket-explode ones (`:105-115`) are no. |
| 117-135 | Indentation from previous line (2/4/tab/tab+alignment) | D16 plain-paragraph path (`:121-128`); tab ones need `indentUnit`. |
| 137-150 | `deleteTrailingWhitespace` (3) | **Port** if pile adds the command. Pure. |
| 152-183 | `deleteGroupForward` (9): word; word with leading space; punctuation group; space group; newline; stops at newline; stops after newline; to doc end; no-op at doc end | **Port, adjusted**. See §6.1.1. |
| 185-213 | `deleteGroupBackward` (8): word; word with trailing space; punctuation; space; newline; stops at newline; stops after newline; to doc start | **Port, adjusted**. |
| 215-234 | `moveLineUp` (5): move; multi-cursor on one line; blocks move as one; multi-range blocks; trailing line excluded | Pure; **port if pile ships line move**. Not in D14's list. |
| 236-258 | `moveLineDown` (6): as above plus clips at doc end (`:256`) | Same. |

#### 6.1.1 Adjustment of the deleteGroup tests

Rows are `input → expected`, `|` = caret.

| Test (CM6) | CM6 expected | pile expected | Why |
|---|---|---|---|
| `:157` fwd `one \|two three` | `one \| three` | same | |
| `:160` fwd `one\| two three` | `one\| three` | same | |
| `:163` fwd `one\|...two` | `one\|two` | **`one\|` + deletes `...two`?** pile's ⌥⌦ skips separators (`...`) then removes the word `two` → `one\|` | rule 3/4 |
| `:166` fwd `one\|  \ttwo` | `one\|two` | `one\|` (separators + word) | |
| `:169-176` newline cases | as CM6 | keep (line-edge rule) | |
| `:178` fwd `one\|two` | `one\|` | same | |
| `:181` end of doc | no-op | same | |
| `:190` bwd `one two\| three` | `one \| three` | same | |
| `:193` bwd `one two \|three` | `one \|three` | same | |
| `:196` bwd `one...\|two` | `one\|two` (deletes `...`) | `\|two` (separators `...` and the word `one`) | rule 4 |
| `:199` bwd `one \t \|two` | `one\|two` | `\|two` | |
| `:202-209` newline cases | as CM6 | keep | |
| `:211` bwd `one\|two` | `\|two` | same | |

New pile cases to add: the AppKit table from `infra:157-164`, including `[foo_bar][e.g. ][It's ][world! ][Hello, ]`.

### 6.2 `commands/test/webtest-commands.ts` (needs a DOM and layout)

| Lines | Tests | Pile |
|---|---|---|
| 28-98 | `cursorSubwordForward` (10) + CJK (`:79-88`) | Optional. Not in D14. Subword is a CM6 programmer feature. Skip. |
| 100-178 | `cursorSubwordBackward` (9) + CJK | Skip. |
| 187-290 | `cursorLineDown` (13) | Layout. Port as pile-editor tests against `Layout`. |
| 292-330 | `cursorLineUp` (7) | Layout. |
| 332-370 | `selectLineDown` (6) | Layout. `:343` "moves to the end of doc when moving beyond the last line", `:347` "clears goal column when hitting the end of doc". |
| 372-400 | `selectLineUp` (5) | Layout. |

### 6.3 Other upstream tests worth porting

| File:line | What |
|---|---|
| `state/test/test-charcategory.ts:9-26` | 3 category asserts (Word, Space, Other). Trivial; use as smoke tests for the pile categoriser, if any. |
| `Z/editor_tests.rs:9446-9540` `test_transpose` | The §3.8 table. Includes the multi-cursor case at `:9512-` (positions 1, 2, 4 in `abc\nde`). |
| `Z/editor_tests.rs:10609-10682` `test_cut_line_ends` | Kill to end of line: caret at doc end is a no-op (`:10613-10619`); `«brown»` plus a caret at line end → both are cut (`:10640-10655`); `stop_at_newlines` variant (`:10657-10672`). |
| `Z/editor_tests.rs:10685-10699` | Two kills on `ˇone\ntwo` accumulate, yank gives `one\nˇtwo` (kill appends text *and* newline). |
| `Z/editor_tests.rs:10702-10722` | `ˇa\nb\nc` ×3 kills → `"\nc"`; yank → `a\nb\nc`. |
| `Z/editor_tests.rs:10726-10748` | 5 kills → `""`; yank → `a\nb\nc`. |
| `Z/editor_tests.rs:10752-10776` | Yank breaks accumulation. |
| `Z/editor_tests.rs:10779-10792` | Yank at two carets: `aˇ bˇ` → `aone\nˇ bone\nˇ`. |
| `Z/editor_tests.rs:10609-10683` (clipboard assertion) | Zed asserts the clipboard *contains* the cut. Pile must assert the **opposite** for ⌃K. |

**No upstream tests exist** for `deleteCharBackward` (indent-unit, VS, extending marks), `transposeChars` (CM6), `splitLine`, `selectLine`, `deleteToLineEnd`, `cursorChar*Logical` or `wordAt`. Write these from the rule tables above. Ground them in the AppKit probe data, which is the authority:
- Backspace per script: cluster scripts (`e+◌̣+◌̂`, `и+◌̆`, `👍🏽`, `1️⃣`, family emoji, flags, `한`); code-point scripts (`ب+◌َ`, Hebrew niqqud, `कि`, `ক্ষ` ×3, Tamil, Khmer, Lao, Myanmar, `กี่` ×3).
- ⌃⌫ cases (`é`, `한`).
- ⌥→, double-click and ⌥⌫ for the six samples in `infra:157-164`.

## 7. Implementation notes

1. Keep the pure functions free of the layout. Three queries need `Layout` and stay in pile-editor: visual line boundary (⌘←/→, ⌘⌫), vertical motion, and bidi-visual left/right. Name the trait `Layout` (plan D14).
2. `WordBreaker` trait (plan D14): `motion_boundaries(line_text) -> Vec<usize>` and `selection_segment_at(line_text, idx) -> Range`. The default is UAX#29 plus the skip-separators layer in §3.2. The platform segmenter replaces it for CJK/Thai.
3. `Text` positions are byte offsets, and `Text::line(n)` excludes the break. Compute `LB` length from the bytes at `line.to` (0 at the last line, 1 for `\n`/`\r`, 2 for `\r\n`). Never `±1`.
4. Event tags:
   - Backward-delete commands → `UserEvent::Delete(Delete::Backward)`. Forward-delete → `Delete::Forward`. Non-empty selection → `Delete::Selection`.
   - Motion → `UserEvent::Select(Select::Keyboard)`.
   - Newline, ⌃O and yank → `UserEvent::Input(..)`.
   - CM6 sets the event from the direction of the computed target (`:524-531`).
5. Items still unverified, needing an `NSTextView` probe: `deleteForward:` on Indic/Arabic; ⌥⌦; ⌃K accumulation and its behaviour with a selection; ⌃T at paragraph end and across a break; the ⌥⌫ rule for emoji; ⌥→ across a line break; and triple-click including the terminator.