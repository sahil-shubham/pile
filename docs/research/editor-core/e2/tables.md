# D17 table model operations: implementable spec

Everything below is read-only research. Items I did not observe are marked [INFERENCE].

## 0. Findings that change or sharpen D17

1. **"Escape `|` except inside code spans" breaks stock GFM and pile's own parser.**
   - pulldown splits a cell at *any* unescaped `|`. Its `b'|'` arm breaks the cell without consulting code state (`src/pulldown/firstpass.rs`, `b'|'` arm after `b'&'`, in `TableParseMode::Active`). The backtick arm only records `MaybeCode` delimiters.
   - The GFM spec says "Include a pipe in a cell's content by escaping it, including inside other inline spans" (`~/ref/pulldown-cmark/pulldown-cmark/third_party/GitHub/gfm_table.txt`, example 3: `` b `\|` az `` renders `<code>|</code>`).
   - pulldown's own test confirms it (`pulldown-cmark/tests/suite/table.rs:357-372`, `table_test_17`).
   - Lezer's `parseRow` agrees (`~/ref/lezer/markdown/src/extension.ts:35-75`, escape-only; `test/test-extension.ts:43-47`).
   - Typora's rule (`source.md` §6, "L1644-1663": escape except in code spans or `$math$`) and mte-kernel's `_splitCells` (`lib/parser.js`, tests `test/parser.js:10-28`) protect code spans. Those are non-GFM behaviour.
   - If pile writes a raw `|` in a code span, E1 sees an extra cell, the grid and the parse disagree, and the I11 compatibility gate (PLAN `D17`/§Tests, "stock GFM parser sees the same text") fails.
   - **Recommendation:** always write `\|` (rule §6). For `` `\|` `` inside a table, pulldown and GitHub render the code as `|`, so the backslash is syntax there. The decoration layer should hide it, or at least not treat it as content. **Decide before implementing.**
2. **Separator rule (pulldown, which is pile's oracle).** A `|` is a cell separator iff the byte before it is not `\` (`firstpass.rs`, `b'|'` arm: `ix != 0 && bytes[ix-1] == b'\\'` means not a separator).
   - So `\\|` is *not* a separator in pulldown but *is* one in Lezer (`esc = !esc && next == 92`).
   - Never emit a pipe after an even, non-zero backslash run unescaped (§6).
3. **A row with zero cells ends the table.** `parse_table_row_inner` (`firstpass.rs:571-650`) returns `None` when `cells == 0`.
   - The row `|` alone ends the table.
   - `||` is one empty cell, `|||` is two.
   - So a compact empty row for N columns is `|` followed by N `|`s, never fewer.
   - Writ hit the tree-sitter analogue (`~/ref/writ/src/table.rs:325-390`, tests `trailing_empty_row_is_healed`, `mid_table_empty_row_does_not_truncate`).
4. **Header and delimiter counts are coupled.** `count_header_cols` (`firstpass.rs:2340-2355`) must equal the delimiter column count (`firstpass.rs:953-985`; `scanner scan_table_head`, `scanners.rs:705-768`). Every column op edits header and delimiter in the same `ChangeSet`.
   - Each delimiter cell needs at least one `-`. Back-to-back pipes mean "not a table head" (`scanners.rs:746-750`).
   - The header needs at least one *unescaped* pipe, so a 1-column table needs an outer pipe. Deleting a column down to 1 in a table without outer pipes must add a leading pipe (§5, row `DeleteColumn`).
5. **Excess cells are invisible but live in the source.** pulldown drops them from the tree (`firstpass.rs:643-646`) and synthesises missing ones as zero-width cells (`firstpass.rs:629-640`).
   - So E1's `TableCell` nodes never show excess cells, and short rows have zero-width cells at row end.
   - The model must re-split each row itself and preserve excess cells.
   - GFM: "If there are greater, the excess is ignored" (`gfm_table.txt` ragged example). pandoc also does `take numcols` (`Readers/Markdown.hs:1448-1450`).
6. **pandoc's width rule.**
   - A delimiter cell's width is `dashes + leading colon + trailing colon` (`Readers/Markdown.hs:1501`).
   - Relative widths apply only when some source line exceeds `--columns` (`Markdown.hs:1454-1457`).
   - Otherwise widths are default. D17's "proportional to dashes" is therefore pandoc-faithful only for wide tables.
   - pile's reader should count `-` only. Colons change the pandoc ratio by at most 2 per cell (accepted).
7. **Tab semantics differ across editors.**
   - Typora: Tab in the last cell adds a row; the target cell's whole text is selected (`source.md` §6 key table; `hands.md:190`).
   - Muya: Tab only moves, caret at offset 0, and a no-op at the first cell for Shift-Tab (`tableCell/index.ts:236-252`; `__tests__/tabHandler.spec.ts`).
   - mte-kernel: `nextCell` adds a row/column when running off the end and selects the cell if non-empty, else just places the caret (`lib/table-editor.js` `_selectFocus`).
   - D17 follows Typora.
8. **Header-row delete.** mte-kernel empties the header cells and never removes the row (`lib/formatter.js` `deleteRow`). Muya/velotype can remove the whole table (`gfm/table/index.ts` `removeRow` and `removeColumn`; `velotype/src/components/markdown/table.rs:183-209` keeps ≥1 body row / ≥1 column). Pile should adopt mte's "clear" semantics (§5).

## 1. Sources and what each gives

| Source | What exists | Use |
|---|---|---|
| Typora observed: `docs/research/typora/hands.md` §4 (L164-196), §9 (L299-306) | Tab/Enter/⌘Enter/⇧⌘⌫ behaviour; on-disk padding (min 4, cap 60, wcswidth); untouched table not re-padded; new row copies compact style (`\|5\|\|`) | Behaviour tables |
| Typora decoded: `source.md` §6 (L323-358) | Key table; `userText` verbatim until a structural change; `npTable` = no outer pipes; per-cell `marginLeft/Right`; pipe escaping | Key map, style flags |
| `releases.md` §2.5 (L180-191), L74, L106 | Data-loss bugs (paste into table, "editing table may not save", Return undo); GFM-aligned tables in 0.11; "Tab adds row" in 0.10; multi-column align in 1.4 | Regression list |
| `style.md` L425, 464-465, 496-499 | ⌘↩ Add Row Below, ⇧⌘⌫ Delete Row, ⌘L selects a table row, ⌘E selects a cell, ⌃⌘↑↓←→ Move Table Row/Column | Keys |
| `docs/PLAN-editor.md` D17 L536-566; E2 item 4 L942; test row L635; E6 L1010-1023 | The decisions being implemented | Contract |
| `block-editor/muya.md` §4.4, §7.1 | Enter, Backspace, Tab in a cell; Muya serialiser always re-pads (`stateToMarkdown.ts:506-550`): an anti-pattern | Behaviour + anti-pattern |
| `~/ref/marktext/packages/muya/src/block/gfm/table/index.ts` | `insertRow/insertColumn/removeRow/removeColumn/alignColumn(toggle)` | Op semantics |
| `~/ref/marktext/.../content/tableCell/index.ts` | Enter/⌘Enter/Shift-Enter(`<br/>`)/Tab/Backspace/arrow handlers | Key semantics |
| `~/ref/pulldown-cmark` | See §2 | Parse rules |
| `~/ref/lezer/markdown/src/extension.ts:35-135`, `test/test-extension.ts:33-100` | `parseRow`, table tests incl. blockquote, empty header, nested list | Parser cross-check |
| `~/ref/writ/src/table.rs` (tree-sitter, Rust) | Row/cell range model; ragged and empty-row tests (L300-460) | Model shape, edge tests |
| `~/ref/codemirror/atomic-editor/src/table-widget.ts:124-126`, `__tests__/table-widget.test.ts:20-90` | `escapeCell` (`(?<!\\)\|` → `\|`, no double-escape, newline flatten). It re-serialises the whole table on every edit: anti-pattern | Escape tests |
| `~/ref/velotype/src/components/markdown/table.rs:141-209, 588-592, 741` | `set_column_alignment`, `swap_columns`, `swap_visual_rows`, escape `\`→`\\` and `\|`; canonical serialiser (anti-pattern) | Guards (≥1 col) |
| **mte-kernel** (web: `github.com/susisu/mte-kernel`, MIT, not local) | See §10.1 | Op list, tests |
| `~/ref/codemirror/codemirror-live-markdown/.../tableParser.test.ts`, `tableEditor.test.ts` | Parser tests (escaped pipes, no outer pipes, mismatched columns, header only); re-serialising, so not a model | Parser tests |

No Obsidian Advanced Tables checkout exists locally. `docs/research/extensibility/obsidian.md:427` only lists it as the #6 plugin. Its engine is the same mte-kernel (`tgrosinger/md-advanced-tables` is a fork, per web search).

## 2. GFM/pulldown parsing rules the model must reproduce

| Rule | Citation |
|---|---|
| Header row + delimiter row + 0..n body rows. Header and delimiter cell counts must match or it is a paragraph. | `gfm_table.txt` ("The header row must match…"); `firstpass.rs:953-985` |
| Leading and trailing pipes are optional, and may be mixed per row. | `gfm_table.txt` example 2 |
| Delimiter cell: optional space, optional `:`, ≥1 `-`, optional `:`, optional space (spaces only, no tabs). Max 3 spaces indent. Alignment from colon placement. | `scanners.rs:705-768` |
| Table ends at the first blank line or the start of another block (`>`, heading, fence, list…). A plain text line is a row. | `gfm_table.txt` examples 4-5; `firstpass.rs:653-690` (`scan_paragraph_interrupt_no_table`) |
| A header may directly follow a paragraph line, but only if it is the paragraph's first line (`ix == start_ix` Scan mode). | `firstpass.rs:720-725`; PLAN test note `syntax/mod.rs:634` |
| Row of fewer cells gets empty cells; extra cells are ignored. | `gfm_table.txt` ragged example; `firstpass.rs:629-646` |
| Row: after an optional leading pipe, each cell runs to the next separator pipe. Trailing whitespace after the last pipe is not a cell. | `firstpass.rs:589-611` |
| A cell's node range is the whole segment between pipes (padding included), pre-trimming. [INFERENCE: `ingest.rs:377` passes pulldown's event range through; golden-test it.] | `firstpass.rs:598-611` |
| `\|` never separates. `\\|` also doesn't (pulldown). | `firstpass.rs` backslash and `b'\|'` arms; `table.rs:357-372` |
| Inside a table, `\|` in inline code, links and wikilink targets loses its backslash. | `linklabel.rs:68-83`; pile `ingest.rs:517-519`, `tests.rs:359` |
| A table with no body rows is valid. A header with all-empty cells is valid. | `gfm_table.txt` example 205; Lezer changelog 0.15.5 and `test-extension.ts:85` |
| E1 exposes: `NodeKind::{Table, TableHead, TableRow, TableCell}`; the delimiter row only as a `MarkerKind::TableDelimiter` span covering `delimiter_line_start..line_end` (so it includes any container prefix). | `syntax/mod.rs:94-98`; `ingest.rs:369-377` |
| Top-level `BlockKind::Table` blocks *include trailing blank lines* (blocks tile the document). Use node/line scanning for the table's extent. | `syntax/mod.rs:3-5` |

## 3. Table model (pure, offset-based, built on demand for one table)

```rust
/// All offsets absolute in the current doc. Nothing is copied; ops read `Text`.
pub struct Table {
    pub rows: Vec<Row>,            // rows[0] header, rows[1] delimiter, rows[2..] body
    pub ncols: usize,              // == rows[0].cells.len() == rows[1].cells.len()
    pub aligns: Vec<Align>,        // from delimiter: None | Left | Right | Center
    pub runs: Vec<usize>,          // count of '-' per delimiter cell (colons excluded)
    pub padded: bool,              // table style, §4
}
pub struct Row {
    pub line: Range<usize>,        // line start .. end of content (before terminator)
    pub eol: Range<usize>,         // terminator ("\n", "\r\n", or empty at EOF)
    pub start: usize,              // first byte of row text after container prefix + indent
    pub prefix: Range<usize>,      // line.start..start: "> ", "  ", etc. copied verbatim to new rows
    pub lead: Option<usize>,       // offset of a leading separator pipe
    pub trail: bool,               // last separator pipe is only followed by whitespace
    pub pipes: Vec<usize>,         // offsets of every separator pipe, ascending
    pub cells: Vec<Cell>,          // ALL cells including excess ones
}
pub struct Cell {
    pub seg: Range<usize>,         // between its pipes, padding included
    pub content: Range<usize>,     // seg minus leading/trailing ' ' and '\t'
                                   // empty: zero-width at seg.start + min(1, seg.len())
}
pub struct TableEdit {
    pub changes: ChangeSet,            // built with ChangeSet::of(edits, doc.len()) (change.rs:251)
    pub selection: Option<Range<usize>>, // in the NEW document
    pub exit: Option<Exit>,            // Enter on last row
}
```

Splitting a row's text (`start..line.end`):
1. `pipes` = every `|` whose preceding byte is not `\` (ASCII, UTF-8-safe).
2. Segments are the pieces between pipes, plus the piece before the first and after the last.
3. If the first segment is all ASCII whitespace and `pipes` is non-empty, `lead = pipes[0]` and the first segment is dropped.
4. If the last segment is all whitespace and `pipes` is non-empty, `trail = true` and it is dropped.
5. The rest are `cells`. A row with `cells.is_empty()` is not a row (§0.3).

This is the same split as pulldown (`firstpass.rs:589-611`) and the mte `_readRow` margins (`lib/parser.js`, tests `test/parser.js:33-128`).

**Extent:** header = TableHead node's first line. The delimiter is the next line. Body rows are following lines that start no other block. Prefer E1's `TableRow` nodes and re-split each line.

**Constructor:** `Table::at(text: &Text, syntax: &Syntax, pos: usize) -> Option<Table>`. It works for top-level and nested tables (quote/list), taking `prefix` from the header line. Nested tables are nodes with `depth > 0` (`syntax/tests.rs:491-495`).

## 4. Style detection (copy, don't normalise)

- **Per row:** `lead`, `trail`, and `padded_row` (every non-empty cell has ≥1 ASCII space on both sides; an all-empty row counts as padded iff its cells are non-empty whitespace).
- **Table `padded`:** majority of non-empty header and body rows are padded. [INFERENCE] Used only where no neighbour row is available (colon restore, new column in a table with no body).
- **New row:** copy its neighbour's `prefix`, `lead`, `trail`, terminator, and each column's padded width (§5). Neighbour = the row above; for insert-before-first-body, or insert after a header/delimiter, use the first body row; if none, use the header. Evidence: Typora `|5||` (`hands.md:306`), padded rows in the `hands.md:177-184` bytes.
- **Empty cell text:** compact (neighbour cell has no padding) = `""`. Padded = spaces of the *display width* of the neighbour's cell in the same column (fallback: the delimiter cell's length). ASCII means bytes == columns. [INFERENCE] Non-ASCII uses East-Asian width (`unicode-width`, matching Typora's `wcswidth`, `source.md` §6).
- **Never re-pad:** no op rewrites a cell it wasn't asked to touch, and none changes any row's padding except by inserting or removing whole segments or replacing delimiter dash runs (`hands.md:300`, PLAN I1).

## 5. Operation rules (minimal edit per op)

Notation: `⟦…⟧` = resulting selection, `▮` = caret. "Seg" = a cell segment. Edits are in original coordinates; apply with `ChangeSet::of`.

### 5.1 Row and column primitives

| Primitive | Rule |
|---|---|
| **Insert empty cell at column k in a row** | If `row.cells.len() <= k`: **no edit**. Missing cells are already implicitly empty (§0.5). Else insert `seg + "|"` right after the pipe that precedes cell k (that pipe is `lead` for k=0 when present). If k=0 and there is no `lead`, insert `seg + "|"` at `row.start`. To append after the last cell (k == len): if `trail`, insert `seg + "|"` after the trailing pipe; else insert `"|" + seg` at line end. |
| **Delete cell k from a row** | If `row.cells.len() <= k`: no edit. Else delete the left pipe of cell k plus its seg. For k=0 without `lead`, delete the seg plus its right pipe. A trailing pipe is never removed. |
| **Swap or rotate cells in a row** | Compute the new segment vector (virtually pad with empty segs up to max(src, dst)); replace from the first changed segment to the last changed segment, with pipes between. Row cell count never shrinks. The trailing run of virtual empties is dropped, but at least the pipes needed to hold the last real cell are kept. |
| **Materialise cells up to k** | Used by Tab/Enter into a short row. If `!trail`, append `|` (the row gains a trailing pipe). Then append `seg + "|"` per missing cell, up to index k. |
| **Whole-line delete (row r)** | Delete `[line.start, next_line.start)`. If r has no terminator (last line at EOF), delete `[prev.line.end, r.line.end)` instead, preserving "no trailing newline". |
| **Whole-line insert after row r** | Insert `T + prefix_r + rowtext` at `line.end(r)`. `T` = r's terminator, or the previous line's if r has none (else `"\n"`). |
| **Whole-line insert before row r** | Insert `prefix + rowtext + T_r` at `line.start(r)`. |
| **Swap rows r, s (adjacent or distant)** | Replace row *contents* (`start..line.end`) pairwise; leave prefixes and terminators in place. Preserves CRLF mix, container prefixes, and no-final-newline. |

### 5.2 Op table

| Op | Edit | Example (before → after) | Source |
|---|---|---|---|
| **InsertRow(Below r)** (⌘Enter) | Whole-line insert after r with a neighbour-copied empty row, N = ncols. If r is header/delimiter, insert after the delimiter (new first body row). `⟦▮⟧` = first cell's content start (padded: `seg.start+1`). | Compact: `\|a\|b\|`/`\|-\|:-:\|`/`\|1\|22\|` → append `\|\|\|`, caret after the first `\|`. Padded: `\| Name     \| Kind \|` + row → `\|` + 10 spaces + `\|` + 6 spaces + `\|` (matches `hands.md:182`). | `hands.md:306`, `source.md` §6; mte `insertRow` (rowIndex < 2 → 2) |
| **InsertRow(Above r)** | Same, before r. r in {header, delimiter} is clamped to the first body row. | | mte `formatter.js insertRow` |
| **DeleteRow(r)** (⇧⌘⌫) | Whole-line delete for body r. For the header: replace each cell's content with `""`, keeping padding/pipes. For the delimiter: no-op. Caret → same column in the next body row, else the previous row (header if none), selecting that cell. A table with 0 body rows is valid. | `\|a\|b\|`/`\|-\|-\|`/`\|1\|2\|` delete body → header+delimiter only | Muya `removeRow` (next, then prev; `removeRowColumn.spec.ts:128-200`); mte `deleteRow` |
| **MoveRow(r, ±1)** (⌥↑/⌥↓) | Swap contents of r and r±1 (§5.1). Dest clamped to [2, last]; header, delimiter and out-of-range moves → `None`. `⟦▮⟧` = same cell, same offset in the new line. | rows A,B,C → B,A,C; last line without `\n` stays without it | mte `moveRow` (dest ≥ 2); `releases.md:147` |
| **InsertColumn(k)** (Add Column After = cur+1) | Per row: insert-empty-cell(k) with: header = empty cell text; delimiter = new delimiter cell; body = empty cell text. Rows too short get no edit. Caret = new cell in the current row (Typora `hands.md:193`). | See below | `hands.md:193`, Muya `insertColumn`, mte `insertColumn` |
| **DeleteColumn(k)** | Per row: delete-cell(k). If `ncols == 1` → `None` (clear column instead; whole-table delete is a separate command). If `ncols_after == 1` and no row has `lead` or `trail`, also insert a leading `\|` in every row. Caret → same row, column k (or k-1 if last), content selected. | See below | Muya `removeColumn` (`removeRowColumn.spec.ts:216-290`); velotype keeps ≥1 column (`table.rs:206`); mte keeps the column |
| **MoveColumn(k, ±1)** (⌃⌘←/→) | Per row, swap segs k and k±1, delimiter and header included; each seg carries its own padding, so pipes stay aligned. Dest clamped to [0, ncols-1] else `None`. Caret follows the moved cell. | `\|a\|bb\|` → `\|bb\|a\|`; `\|-\|:-:\|` → `\|:-:\|-\|` | mte `moveColumn`; velotype `swap_columns` |
| **Align(cols, a)** | Delimiter row only; replace only the colon characters and the whitespace slot they occupy, keeping the `-` run and everything else. The UI toggle (`a == current` means `None`) is resolved by the caller (Muya `alignColumn` toggles; mte sets). Multi-column (Typora 1.4) = a list of columns, one `ChangeSet`. | See below | Muya `alignColumn.spec.ts`; mte `alterAlignment`/`_delimiterText`; `releases.md` 1.4 |
| **SetWidths(fracs)** | Delimiter row only; replace each changed dash run (§7). Empty `ChangeSet` if nothing changes. | See §7 | PLAN D17 L549-554 |
| **ResetWidths** | Same, all runs set to a common value (§7). | | PLAN D17 L552-553 |

**InsertColumn examples.**
- Padded: `| a   | b   |` / `| --- | --- |` / `| 1   | 2   |`, insert at k=1 →
  ```
  | a   |     | b   |
  | --- | --- | --- |
  | 1   |     | 2   |
  ```
  The new header and body cells are 5 spaces, the delimiter cell is `" --- "`; the other cells are untouched.
- Compact: `|a|b|` / `|-|-|` / `|1|2|` at k=1 → `|a||b|` / `|-|-|-|` / `|1||2|`.
- **New delimiter run:**
  - If all existing runs are equal, copy that length. Otherwise `-` among `---` would silently turn content sizing into proportional widths.
  - If the runs differ (explicit widths), use `max(3, round(mean(runs)))`. [INFERENCE]
  - The cell's whitespace and colon-free style is copied from the neighbouring delimiter cell.

**DeleteColumn examples.**
- `| a   | b   |` → delete k=0 → `| b   |`.
- No outer pipes: `a | b` / `--|--` / `1 | 2`, delete k=0 → `| b` / `|--` / `| 2`. Each is a single replace: `a |` → `|` and `--|` → `|`. Without the added pipe the header has no pipe and stops being a table (`firstpass.rs:953-985`).

**Align examples.** Slot rule (mte `_delimiterText`: NONE ` bar `, LEFT `:bar `, RIGHT ` bar:`, CENTER `:bar:`):
- A colon replaces the padding space on its side (last lead space or first trail space), so the cell's byte length is unchanged and pipes stay aligned. If there is no space on that side (compact), the colon is inserted.
- Removing a colon puts back a space if `table.padded`, else deletes it.
- `| --- |` → center → `|:---:|`; left → `|:--- |`; right → `| ---:|`; none from `|:---:|` → `| --- |`.
- Compact: `|-|-|` → center col 1 → `|-|:-:|`.
- Dash count excluding colons never changes.

**DeleteRow, header case.** `| a | b |` → `|   |   |` is wrong (it re-pads). Rule: each cell's `content` range becomes empty, so only the content bytes are deleted. [INFERENCE]

## 6. Keys, navigation and in-cell edits

All results are `TableEdit { changes, selection, exit }` with `Isolate::Full` history (PLAN D6/D16; Typora `endSnap(true)`, `hands.md:347`).

| Input | Rule | Source |
|---|---|---|
| **Tab** from cell (r,c) | Next cell in row-major order, skipping the delimiter row. Header's last cell → first body cell. Select the target's `content` range; if empty, place the caret at the content start. If the target cell doesn't exist (short row), materialise to it (§5.1; a row-local edit). | `source.md` §6 key table; mte `nextCell`/`_selectFocus` |
| **Tab** from the last cell of the last row (including a header-only table) | InsertRow(Below last), select the first cell of the new row. | `source.md` §6; `releases.md` 0.10; mte `nextCell` (`row > height-1` inserts) |
| **Shift-Tab** | Previous cell, wrapping to the previous row's last cell; first body cell → header's last cell; first cell of the header → no-op (empty `ChangeSet`, selection unchanged). | Muya `tabHandler.spec.ts` (no-op case); mte `previousCell` |
| **Enter** | Caret to the same column one row down (header → first body row), at the content start [INFERENCE: Muya places offset 0, `enterHandler.spec.ts`]. Short target row → materialise. On the last row: `exit = Exit::After` (no table edit when a blank line follows; the trailing-paragraph handling at EOF is D17's "unholdable paragraph" mechanism, so decide whether it is virtual or written). | `source.md` §6 `moveToBelowCell`; `hands.md:191`; Muya `_normalEnter` |
| **⌘Enter** | InsertRow(Below current), caret in its first cell. | `hands.md:192`; Muya `_commandEnter` |
| **⇧Enter** | Insert literal `<br />` at the selection (cell-confined). | `source.md:280`; Muya `_shiftEnter` (`enterHandler.spec.ts`: `a<br/>b`, caret +5) |
| **⇧⌘⌫** | DeleteRow(current). | `hands.md:192`; `style.md:498` |
| **Backspace at content start of a cell** | Caret to the previous cell's content end. Never deletes a pipe or crosses a line. [INFERENCE: whole-table deletion when the table is empty is a Muya/Typora behaviour (`source.md` L296); keep out of the model.] | `source.md:296`; Muya `backspaceSafety.spec.ts:98-130` |
| **Delete at the last cell's end** | No-op (must not pull the following block into the table). | Muya `deleteHandler.spec.ts:69-100` (#5386) |
| **Typed or pasted text in a cell** | Escape each literal `\|` (§6.1). Newlines → a space (atomic-editor `flattens newlines`) or `<br />`. A selection across cells or rows never turns into one edit that deletes pipes: it clears each covered cell's `content` instead. [INFERENCE] | `releases.md` §2.5 (data-loss bugs), `source.md:344` |

### 6.1 Escaping inserted text (applies in code spans too, see §0.1)

- Insert a typed or pasted `|` bare iff the backslash run immediately before the insertion point is *odd* (it completes an existing `\|`). Otherwise insert `\|`.
- Odd runs are unambiguous in pulldown and Lezer; an even non-zero run followed by a bare pipe is where they disagree (§0.2), so it gets escaped.
- Never double-escape an already-escaped pipe (atomic-editor `table-widget.test.ts:62-65`).
- Typing `\` at the end of a cell that is directly followed by a separator pipe would escape that separator, since in a compact `|a|b|` the next byte is `|`. Insert `\` plus a following space so the cell keeps its separator. [INFERENCE]

## 7. Column widths (delimiter row)

- **Read:** `runs[i]` = count of `-` in delimiter cell i. If all runs are equal → content sizing. Else widths ∝ `runs`.
- **SetWidths(fracs)** (fracs sum to 1):
  - `T = max(Σ old runs, ceil(3 / min(fracs)))`, capped at `max(120, 3·ncols)`.
  - Apportion `T` by largest remainder.
  - Then `run_i = max(3, run_i)`, taking any deficit from the largest run.
  - Replace only the `-+` run of each delimiter cell whose value changed. Keep colons and padding. [INFERENCE: algorithm; the rule "≥ 3 dashes, keep colons, only the delimiter row changes" is D17 L549-554.]
  - Example: `| --- | --- | --- |` with fracs `[.25,.25,.5]` gives runs `[3,3,6]` → `| --- | --- | ------ |`; header and body bytes are untouched.
- **ResetWidths:** all runs = `max(3, round(mean(old runs)))`. [INFERENCE]
- **Invariants:** at least one `-` per cell (`scanners.rs:746-750`), so ≥3 satisfies it. The cell count is unchanged. A no-op returns `ChangeSet::empty`. An edit never touches a non-delimiter byte, so a padded table may stop lining up (accepted in D17).

## 8. Known unverified or open points

- Whether `TableRow`/`TableCell` node ranges include leading indent or the padded segment exactly. Golden-test against §3's own split (§9 P12).
- Whether `Text` offers a display-width helper. If not, take `unicode-width` as a dependency for padded new rows.
- Typora's Enter caret placement (select vs. start).
- Typora's behaviour when a header row is deleted.
- Typora's behaviour when the last column is deleted.
- Pandoc's behaviour when widths are set on a table with all lines under `--columns` (default widths apply); this does not affect the file format.
- Whether pile adopts the multi-line paste spreading Typora does (`source.md:344`, L46094-46168). That is out of the model.

## 9. Property tests to write

Generate docs from the hazard alphabet `| \ ` : - a`, space, tab, `\r\n`, quote prefix `> `, list indent, a final row without a terminator, ragged rows, and no-outer-pipe tables.

| # | Property |
|---|---|
| P1 | **Minimality.** For every op, every changed range lies in the touched lines (row ops), the touched cell(s) incl. their adjacent pipe (column ops), or the delimiter line only (Align, SetWidths, ResetWidths). All other lines are byte-identical. |
| P2 | **Parse round-trip.** After any op, the new doc still parses as one Table. `ncols' = ncols + Δ` (+1, −1, or 0). Header and delimiter cell counts match. `aligns` of untouched columns are equal. Visible cell contents (trimmed) of untouched columns/rows are equal. Excess cells are preserved byte-for-byte. |
| P3 | **Inverses.** `insert_row` then `delete_row` is identity; `insert_col` then `delete_col` is identity; `move_row(±1)` then `move_row(∓1)` is identity; `move_col` likewise; `align(c, X)` then `align(c, orig)` is identity on bytes; `set_widths(current runs)` and `Align(a == current)` give empty changes. |
| P4 | Invalid ops (move first body row up, delete only column, move header) return `None` / an empty `ChangeSet` and an unchanged selection. |
| P5 | **Style copy.** In a table where all pipes are display-aligned, after InsertRow/InsertColumn/DeleteRow/DeleteColumn/MoveColumn they still are. A compact table stays compact (no spaces appear in new rows or cells). |
| P6 | **No re-pad.** Typing or deleting inside any cell never edits another cell, pipe or row (Typora `hands.md:300`). |
| P7 | **Escape.** Inserting arbitrary text over the hazard alphabet into any cell keeps the row's cell count and every other cell's text. The inserted text, after pulldown's unescape, reads back equal to what was typed. |
| P8 | **Layout fidelity.** Terminators (`\n`, `\r\n`, none at EOF), container prefixes and indentation are preserved byte-for-byte on untouched lines, and new lines copy the neighbour's. |
| P9 | **Ragged rows.** Short rows get no edit from column ops (except Tab/Enter materialisation, row-local). Excess cells are never deleted or rewritten, and never become visible. |
| P10 | **Navigation.** Repeated Tab from the first header cell visits every visible cell in row-major order (skipping the delimiter), then adds exactly one row. Shift-Tab is the inverse. Selections lie on char boundaries within the cell's `content`. |
| P11 | **Widths.** After SetWidths each run ≥ 3; colons, padding and non-delimiter bytes are unchanged; `|run_i/Σ - frac_i| ≤ 1/T` plus clamp error; equal fracs give equal runs. |
| P12 | **E1 cross-check.** For the first `ncols` cells of every row, the model segment equals E1's `TableCell` range (modulo trimming), and model row count equals E1's `TableRow` count. |
| P13 | **I9.** `Syntax::update` after each op equals a full parse (the existing oracle). Include ops that touch the header or delimiter, which can turn the table back into a paragraph. |
| P14 | **Byte fidelity over the corpus.** Random documents from the 905-file corpus × random op scripts: bytes outside each `ChangeSet` are identical (PLAN L634). |
| P15 | **Stock-parser equivalence.** After each op a stock pulldown/GFM parse yields the same blocks as before, apart from the edit (PLAN I11, L636). |

## 10. Upstream cases worth porting

### 10.1 mte-kernel (web, `github.com/susisu/mte-kernel`, `raw.githubusercontent.com/susisu/mte-kernel/master/…`)

**Op list** (`lib/table-editor.js`): `format`, `escape`, `alignColumn`, `selectCell`, `moveFocus`, `nextCell`, `previousCell`, `nextRow`, `insertRow`, `deleteRow`, `moveRow`, `insertColumn`, `deleteColumn`, `moveColumn`, `formatAll`.

**Pure helpers** (`lib/formatter.js`): `completeTable`, `formatTable` (normal, weak), `alterAlignment`, `insertRow`, `deleteRow`, `moveRow`, `insertColumn`, `deleteColumn`, `moveColumn`, `_delimiterText`.

mte's approach is the opposite of pile's: it re-formats (completes and pads) the whole table, then applies a shortest line-edit script (`edit-script.js`, `_updateLines(…)` with distance ≤ 3). Port its tests as *behaviour* only and rewrite the expected outputs to un-normalised bytes.

Tests (line numbers from the master branch):

| Test file | What to port |
|---|---|
| `test/parser.js:10-28` (`_splitCells`) | Escape/backslash cases: `\|` escaped, `\\`, trailing `\`. **Drop the code-span cases**, which contradict §0.1. |
| `test/parser.js:33-128` (`_readRow`) | Left/right margin, no outer pipes, empty row, `\| ``\\`` \\\| B ``\|`` C \|` single cell. |
| `test/formatter.js:911-985` (`alterAlignment`), `986-1060` (`insertRow`), `1062-1116` (`deleteRow`), `1117-1275` (`moveRow`), `1277-1352` (`insertColumn`), `1353-1428` (`deleteColumn`), `1429+` (`moveColumn`) | Op-level semantics incl. clamping and header/delimiter guards. |
| `test/table-editor.js:1421` (`alignColumn`), `2299` (`nextCell`; `2523` smart cursor), `2747` (`previousCell`), `3004` (`nextRow`), `3546` (`insertRow`), `3705` (`deleteRow`), `3934` (`moveRow`), `4167` (`insertColumn`), `4342` (`deleteColumn`), `4546` (`moveColumn`) | Cursor/selection after each op. |

### 10.2 Muya (local, `~/ref/marktext/packages/muya/src/block/…`)

| File:line | Check |
|---|---|
| `gfm/table/__tests__/insertRowColumn.spec.ts:68-120` | New row inherits per-column alignment, caret in first cell. |
| `insertRowColumn.spec.ts:123-170` | Insert column with alignment; `:---:` between existing columns. |
| `removeRowColumn.spec.ts:128-200` | Next-row-then-previous caret survivor; removing the only row. |
| `removeRowColumn.spec.ts:216-290` | Column survivor (next then previous); out-of-range no-op. |
| `alignColumn.spec.ts` (whole file) | Toggle to none; direct switch between alignments; out-of-range no-op; serialises `:---:`, `---:`, `:---`. |
| `content/tableCell/__tests__/tabHandler.spec.ts` (3 cases) | Next, previous, no-op at first cell. |
| `enterHandler.spec.ts` | Shift+Enter `<br/>` (caret +5); Enter → next row same column; Enter on last row exits; ⌘Enter adds a row. |
| `arrowHandler.spec.ts:80-170` | Up/Down column preservation. |
| `backspaceSafety.spec.ts:81-130` | Backspace jumps to the previous cell without destroying the table; empty table. |
| `deleteHandler.spec.ts:69-100` | Delete at the last cell's end must not merge the following block (issue #5386). |

### 10.3 Parser oracles

- `pulldown-cmark/tests/suite/gfm_table.rs` tests 1-8 (the GFM spec examples).
- `suite/table.rs:357-372` (`table_test_17`): pipes and backslashes in code spans and bare.
- `suite/table.rs` `table_test_18` (single, double, triple backslash).
- `suite/regression.rs` table cases.
- pile `syntax/tests.rs:403` and `:491-495` (marker span, 4 cells), `:1046` (header interrupting a paragraph).
- Lezer `test/test-extension.ts:33-100`: examples 198-205, "in blockquote", "empty header", "nested list", "end paragraph".
- Writ `~/ref/writ/src/table.rs`: `row_from_raw_line_handles_missing_outer_pipes` (L300), `row_from_raw_line_keeps_empty_interior_cell` (L313), `trailing_empty_row_is_healed` (L325), `mid_table_empty_row_does_not_truncate` (L348), `healing_stops_at_blank_line` (L363), `multi_row_and_ragged` (L436), `spike_a_lone_header_is_not_a_table` (L450).
- Atomic-editor `table-widget.test.ts:20-90`: preserves empty cells; escaped pipe not split; no double-escape; newline flatten.

### 10.4 Typora scenarios as flow tests (`hands.md`)

| Reference | Scenario |
|---|---|
| L177-190 | The bytes block: Tab/Shift-Tab select content; Tab wraps; Enter in last row exits; ⌘Enter inserts a row; padded rows. |
| L300 | Type `Q` into cell `22` of `\|1\|22\|`: `\|1\|22Q\|`, no re-align. |
| L306 | ⌘Enter in `\|a\|b\|` then type `5` gives `\|5\|\|`. |
| `releases.md:183-185` | Regressions: Tab adds a row, alignment change saved, Return undo, paste into table (data loss). |

## 11. Minimal implementation order

1. The Row/Cell splitter (§3) and `Table::at`.
2. Property P12 against E1.
3. Primitives (§5.1).
4. Row ops, then column ops, then Align, then widths.
5. Navigation and escaping (§6).
6. Properties P1-P15.

I did not read `docs/research/infra.md` or the `~/ref/zed` sparse clone for this brief.