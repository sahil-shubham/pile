# E6 tables: the grid widget in pile-editor (D17)

Read-only research, 2026-10-24. `ED` = `crates/pile-editor/src`, `PM` = `crates/pile-markdown/src`, `Z` =
`~/ref/zed/crates`, `CM` = `~/ref/codemirror`, `VT` = `~/ref/velotype/src`, `GP` = the pinned
`gpui-pre-0.3.9/src` in `~/.cargo/registry`. Anything not observed is marked [INFERENCE].

## 0. Findings that change or sharpen D17 / E6

1. **The grid fits the existing layout units with no new layer.** A table row is already one source line and one
   `UnitPlan` (`ED/layout.rs:377-409`), with `LineKind::Table` (`PM/decoration.rs:425`). The delimiter row is
   already a collapsed, zero-height unit (`parse_hidden`, `PM/decoration.rs:653-673`; `ED/layout.rs:391`,
   `ED/layout.rs:876-879`). So the grid is a **different `UnitLayout` for `Table` units** (one shaped line per
   cell, placed at column x), plus a per-table geometry (column widths, scroll). `BlockPlan`, `Slot`, the
   head/tail splice in `relayout` (`ED/layout.rs:789-826`), `HeightTree` and `Need` stay as they are. Zed's
   `BlockPlacement::Replace` is the wrong model: replaced rows are atomic and the caret clips to the block's
   start (`Z/editor/src/display_map/block_map.rs:163-172`, `:2504-2528`), but D17's cells are editable source.
2. **One conceal map per row can't carry the cells: it needs one per cell.** The obvious trick, hiding every
   pipe, padding and prefix byte in the row's `ConcealMap`, loses empty cells. `ConcealMap::new` merges touching
   hidden runs (`ED/conceal.rs:29-31`, `:63-69`). In `|a||b|` the pipes around the empty middle cell touch, so
   they merge, and the empty cell's only caret stop (`content` is zero-width at `seg.start`,
   `PM/commands/table.rs:88-91`) can't be reached from either bias. Each cell therefore gets its own
   `DisplayUnit` over its `content` range. The row keeps a cell table (from `Table`'s split,
   `PM/commands/table.rs:60-98`) for mapping positions in the gaps between cells.
3. **Today's commands let a caret or a deletion walk into the hidden bytes.** In the grid, pipes and padding don't
   show, so every path that steps or deletes by source bytes has to be cell-aware.
   - `step` moves by grapheme through the whole line (`PM/commands/mod.rs:120-164`). → at a cell's end would stop
     on the padding space and the pipe, both invisible.
   - `delete_char_forward` only guards the *last* cell (`PM/commands/mod.rs:594-599`, `table.rs:649-655`). ⌦ at
     the end of any other cell deletes the padding, then the pipe, which merges two cells.
   - `backspace` with a non-empty selection goes straight to the plain delete (`PM/commands/structure.rs:675-676`).
     A selection across cells loses its pipes.
   - Cut is `replace_selection("")` (`ED/editor.rs:1360-1361`), with the same loss.
   - Typing and pasting are already safe: `type_in_cell` clears only cell content (`table.rs:657-711`), and paste
     tries it first (`PM/commands/inline.rs:588-589`).

   Rule: in page mode, every deletion of a range inside a table goes through the same per-cell clearing as
   `type_in_cell(state, "")`; a caret delete at a cell's edge stays in the cell.
4. **`set_widths`/`reset_widths` take the caret's table** (`here`, `table.rs:193-203`, `:487-488`, `:522-523`).
   A border drag or a right-click Reset happens wherever the caret is, often outside the table. They need a
   table position argument, e.g. `set_widths_at(state, pos, fractions)`. The same goes for `align_column` when it
   is called from a menu.
5. **Dash quantisation makes a drag jump on release.** `set_widths` rounds to `T = max(Σruns, ⌈3/min frac⌉)`,
   capped at `max(120, 3n)` (`table.rs:495`). From `|---|---|---|`, T comes out around 9–12, so each step is
   8–11% of the table. A 700 px table jumps by up to ~40 px when you let go.
   - The fix: the drag preview snaps to exactly what will be written. Expose the apportionment as a pure
     `fn runs_for(old_runs, fractions) -> Vec<usize>`. Raise the floor of T to about `10·n` (still capped at 120)
     so a step is ≤ ~3% [INFERENCE: numbers to tune headful].
   - Side effect worth having: a delimiter row longer than pandoc's `--columns` (72) is exactly what makes pandoc
     honour relative widths (`e2/tables.md` §0.6). So a resized table is also the one pandoc sizes as shown.
6. **The corpus says content sizing is the normal case, and wrapping matters.** I measured all 362 tables in
   `docs/**/*.md` (heuristic header+delimiter scan, this session):
   - 0 have unequal dash runs.
   - 208 have a line over 200 chars.
   - Column counts: 2–5 make up 333; at most 12.
   - 10 are nested in a quote or list.

   `~/pile` has 5 tables, 1 with unequal runs. Content sizing and wrapping are what nearly every table needs on
   day one. Proportional widths only arrive after a resize.
7. **Nested tables have no `BlockWidget`.** `widget()` makes `BlockWidget::Table` only for a top-level
   `BlockKind::Table` (`PM/decoration.rs:376-384`). But nested table lines are still `LineKind::Table`
   (`:425`). Drive the grid from runs of `LineKind::Table` units that belong to one `NodeKind::Table`, inset by
   `style.inset` (`ED/style.rs:176-180`). Otherwise a table in a quote shows as source next to grids.
8. **The grid's geometry shouldn't follow the caret.** Measure column min/max widths on the page text with **no
   reveal**, so caret entry doesn't re-flow the whole table. The cell holding the caret is still shaped under the
   reveal, inside its fixed column: its rows may wrap differently, as a paragraph's do today. That is allowed;
   I4 only fixes line height (`PLAN-editor.md:72`).
9. **Velotype's width rule fails row 71.** Its floor is `min(min_col, W/n)` and its fractions always sum to W
   (`VT/components/markdown/table.rs:280-282`, `:337-346`). A table never scrolls; only a Mermaid image gets
   `overflow_x_scroll` (`VT/components/block/render.rs:610-617`). Thirty columns at 700 px come out ~23 px each.
   D17's rule (minimums, then sideways scroll, as Typora's `figure{overflow-x:auto}`) is the one to build.
10. **`BlockWidget::Table`'s structural `eq` buys nothing in GPUI.** It exists so CM6 keeps its DOM, which is how
    atomic-editor keeps caret and focus (`CM/atomic-editor/src/table-widget.ts:660-674`). pile-editor paints
    from data each frame, and the composition lives in the editor (`ED/editor.rs:115-129`). What has to survive
    a keystroke is the **table geometry cache**, not a widget object.
11. **Missing commands for the E6 flows:**
    - Insert Table (⌥⌘T). `e3/interaction.md:747` lists it as missing; Typora's dialog defaults to 3×4
      (`hands.md:166`).
    - Multi-column align (row 71's second half). `align_column` takes one column (`table.rs:424`).

## 1. What exists today

| Piece | Where | Note |
|---|---|---|
| Table lines are styled source in the code font and colour | `ED/style.rs:143`, `:162`, `:187` | stays as source mode's look (`e5/fold-source.md:487`) |
| Delimiter row collapsed: no stops, zero height | `PM/decoration.rs:650-673`, `PM/commands/mod.rs:87-110`, `ED/layout.rs:876-879` | keep; the grid draws the header rule |
| `BlockWidget::Table { rows, columns }` | `PM/decoration.rs:287-297`, `:376-384` | top level only |
| Table model, all ops, keys | `PM/commands/table.rs` (714 lines); keymap `ED/keymap.rs:132-134`, `:208-213`; Enter/Tab/⌫ chains `PM/commands/structure.rs:172`, `:679`, `:876`, `:906` | complete for E2; §0.3–0.5 gaps |
| Unit layout: one `WrappedLine` per unit, `inset`, rows, hit, rects | `ED/layout.rs:122-307` | the grid needs the same API per cell |
| Block placement and card padding | `ED/layout.rs:887-913` | a grid needs the same kind of frame (`grid: Option<Range<f32>>`) |
| Layout trait (motion) in doc coordinates | `ED/editor.rs:1696-1752`; vertical scan `PM/commands/layout.rs:57-102` | the scan already handles uneven cell heights (§4.5) |
| Copy = source slice | `ED/editor.rs:1397-1401` | row 72 holds by construction |
| Scroll wheel → vertical only | `ED/editor.rs:1132-1137`, `ED/element.rs:355-363` | needs horizontal routing (§4.6) |
| Height estimate counts table lines as body text, pipes included | `ED/heights.rs:90-101`, `:112-163` | needs a cell-aware row estimate (§4.4) |

## 2. Typora's grid (the behaviour to match)

- **Layout.**
  - Full width, content-sized columns; long text wraps inside its cell and the row grows; no fixed widths
    (`hands.md:194`).
  - CSS: `figure{overflow-x:auto}`, `table{width:100%}`, `td{min-width:32px}`, `.md-table{white-space:pre-wrap}`;
    very wide tables scroll sideways inside the figure (`source.md:350-353`).
- **Keys** (`source.md:329-339`; `hands.md:190-193`):
  - Tab/⇧Tab: next/previous cell, selecting its whole text.
  - Return: the cell below; out of the table from the last row.
  - ⌘Return adds a row; ⇧⌘⌫ deletes one; ⌥↑/⌥↓ move a row.
  - ⌘←/⌘→: "line start/end, which means first/last cell of the row" (L18346-18353).
  - Add Column After puts the caret in the new column.
- **Bytes:**
  - Typing in a cell doesn't re-pad (`hands.md:300`).
  - ⌘Return in a compact table gives `|5||` (`:306`).
  - Typora re-pads once it restructures (`source.md:343-347`). pile doesn't (D17).
- **Copy:** `text/plain` is the Markdown source when `copy_markdown_by_default` is on, as Sahil has it
  (`source.md:405-411`). Row 72 was 1.3's bug of copying the header's control elements.
- **Gate rows:**
  - 71: a 30-column table lays out, scrolling sideways, and its keys work in the last column.
  - 72: copying from the grid gives source bytes only.
  - 137: table flows first, plus rows 68–72 (`typora-bugs.md:120-121`, `:241`).
  - Related but owned elsewhere: 75, find highlights in cells (E7, which uses the grid's `range_rects`).

## 3. Reference editors

| Editor | How it draws a table | Take | Avoid |
|---|---|---|---|
| **velotype** | Each cell is an `Entity<Block>` (`VT/components/markdown/table.rs:370-386`). Rows are flex divs with `flex_basis(relative(fraction))` (`VT/components/block/render.rs:2611-2621`). Column fractions come from preferred widths: an equal fast path when every preferred width ≤ W/n, otherwise weights `max(pref, W/n)` with an iterative floor (`table.rs:261-347`). Preferred width = unwrapped `shape_text` of the cell + chrome `2·pad+2` (`:411-454`, `:502-504`). Minimum column `2·pad + 4·text_size + 2` (`:506-508`). | Measuring natural width with an unwrapped `shape_text`; the chrome/minimum constants as a starting point | Measuring every cell every render (`render.rs:2437`), with no cache; a canonical re-serialiser (`table.rs:741`); never scrolling (§0.9); a nested editor per cell |
| **Zed block map** | `BlockProperties { placement, height: Option<u32>, style, render }` (`block_map.rs:282-290`). `Replace(range)` hides buffer rows (`:163-172`). The caret clips to the block's start (`:2504-2528`). The element measures each block at `MinContent`, quantises to line heights, collects `resized_blocks` (`Z/editor/src/element.rs:3499-3549`), calls `resize` (`block_map.rs:1897-1924`) and re-prepaints with a depth limit (`element.rs:9257-9279`). `Flex` blocks widen the editor's own scroll width (`element.rs:3705-3723`). | Measure, then correct within a bounded re-prepaint: pile already does this (`ED/layout.rs:710-712`, `ED/editor.rs:184-186`) | Atomic replaced rows; quantising heights to lines; editor-wide horizontal scroll (pile scrolls the table, as Typora does) |
| **CM6 widgets** | `WidgetType`: `eq`, `updateDOM`, `estimatedHeight`, `ignoreEvent`, `coordsAt` (`CM/view/src/decoration.ts:106-163`). The height map uses `estimatedHeight`, falling back to a line height (`heightmap.ts:627-637`). `coordsAt` is delegated to the widget (`docview.ts:346-352`). | The contract shape: an estimate before layout, and the widget answering coordinates. pile's equivalent: the grid row answers `row_box`/`hit`/`range_rects` | — |
| **atomic-editor** | `Decoration.replace({block:true})` over the whole table's lines (`table-widget.ts:1242-1249`). `contenteditable` per cell. Every `input` re-serialises the whole table (`:24-35`). It has to suppress commits while composing or the IME breaks (`:816-832`). `eq` is structural (`:669-674`). | The structural-identity idea (§0.10); evidence that per-cell editors fight the IME | Whole-table re-serialisation (I1); per-cell input stacks. pile keeps one input handler and positions in the source |

## 4. Design

### 4.1 Units and the grid layout

- A **table run** = consecutive non-blank `LineKind::Table` units of one `NodeKind::Table` in a block. Header =
  first; delimiter = second (collapsed); body = the rest. Trailing blank lines stay ordinary units
  (`e2/tables.md` §2: blocks include trailing blanks).
- `UnitLayout` gains a variant, or `Option<RowCells>` [INFERENCE: prefer a `UnitBody::{Text, Row}` enum so `shaped`
  isn't optional for two reasons]:

  ```rust
  struct RowCells {
      cells: SmallVec<[CellLayout; 8]>,
      height: f32, // max(cell rows × lh) + 2·pad_y; at least one row
      header: bool,
  }
  struct CellLayout {
      content: Range<usize>,       // unit-relative, from table::Row cells (trimmed segment)
      display: DisplayUnit,        // conceal map over `content` only (§0.2)
      shaped: Rc<WrappedLine>,
      rows: SmallVec<[Row; 2]>,
      x: f32, width: f32,          // the column, in table coordinates (before scroll)
      align: TextAlign,            // from table.aligns
  }
  ```

- **`UnitKey` for a row** adds the hash of the table geometry it was laid out under (column x/width as whole
  pixels, plus alignment). A change of widths invalidates the row units but keeps their heights as stale estimates
  (`ED/layout.rs:812-816` already does this for kept slots).
- **`TableGeometry`** (one per table run, cached in `LayoutCache` by `(BlockId, table start line, Σ row content
  hashes, column width, epoch, drag preview)`) holds per-column `(min, max)` natural widths, the resolved column
  x/widths, `content_width` and `align`. It's computed before any row of the table is laid out. It needs every
  row's natural widths, including rows off screen (§4.3 cost).
- `place` (`ED/layout.rs:887-913`) gets the same treatment as the code card: top border before the first table
  unit, bottom border after the last; `BlockLayout.grid: Option<Range<f32>>` for painting.

### 4.2 Positions, caret stops, conceal

- **Caret stops in a row** = the union of `[content.start, content.end]` over the first `columns` cells.
  - Empty cell: the single zero-width stop (`table.rs:88-91`).
  - Excess cells, past the header count, are hidden (GFM drops them, `e2/tables.md` §0.5). A position in one
    clips to the last real cell's end.
- **Gaps** (prefix, lead pipe, padding, separators, trailing pipe/space): `clip(pos, assoc)`. `Before` gives the
  previous cell's `content.end` (or the first cell's start before it); `After` gives the next cell's
  `content.start`. Same semantics as `ConcealMap::clip` (`ED/conceal.rs:144`).
  - `page_selection` (`PM/commands/mod.rs:57-85`) learns the same clip, so undo, source→page and host selections
    never leave an end in a gap.
- **Inside a cell:** `InlineDecorations::for_lines` over the row line, restricted to the cell's `content`. Inline
  spans don't cross pipes, since pulldown parses each cell as its own inline container. A cell's escape
  backslashes (`\|`) are ordinary hidden markers.
- **Short rows:** missing cells are painted empty and have no stop. A click there lands on the last real cell's
  end (`Before`); Tab/Enter materialise them (`go_to`, `table.rs:550-570`) [INFERENCE: Typora never has short
  rows, since it normalises].

### 4.3 Column widths

Every width includes chrome `2·pad_x + border`. `W` = column width − container inset.

1. **Natural widths, per cell, measured once per (cell text, epoch) with no reveal:**
   - `max` = unwrapped `shape_line` width.
   - `min` = the longest word's width, clamped to `[3em, 10em]`.
   - The clamp is safe because GPUI breaks inside a word when no wrap candidate fits (`wrap_at_candidate` false
     → carry the current glyph, `GP/text_system/line_wrapper.rs:120-127`). A URL never forces a column wider
     than 10em.
   - Floor: Typora's `td{min-width:32px}`. Column `min`/`max` = max over its cells, header bold.
2. **Equal runs → content sizing** (CSS auto layout with `width:100%`, Typora's `base.css`) [INFERENCE: the
   CSS-2.1 auto algorithm, simplified]:
   - `Σmax ≤ W`: `w_i = max_i · W/Σmax`, so the table fills the width, as in Typora's screenshots (`hands.md:194`).
   - `Σmin ≤ W < Σmax`: `w_i = min_i + (W−Σmin)·(max_i−min_i)/Σ(max−min)`.
   - `Σmin > W`: `w_i = min_i`; `content_width = Σmin > W` → horizontal scroll (§4.6).
3. **Unequal runs → proportional:**
   - `w_i = max(floor, W·run_i/Σrun)` with `floor = 3em + chrome` (not content-based).
   - If `Σw > W`, scroll; a 30-column table resized narrow scrolls rather than squeezing.
   - Runs = `-` count only (`table.rs:130`, `e2/tables.md` §0.6).
4. Round widths to whole pixels, keeping the last column's remainder. Fewer distinct geometries means fewer
   row relayouts while typing.
5. **Cost.**
   - Content sizing reads every row. The first view of a 100-row × 6 table is 600 unwrapped shapes, cached by
     cell text.
   - A keystroke reshapes the edited cell twice: under the reveal for display, and without it for its natural
     width when they differ.
   - If the widths move, the visible rows relayout. Off-screen rows only go stale.
   - Budget: bench gate in §5 [INFERENCE: GPUI shaping cost per short line not measured here].

### 4.4 Heights

- Row height = `max_i(rows_i) · lh(body) + 2·pad_y` (+1 px rule).
- Header row: bold, optional background.
- Delimiter: 0 px (collapsed), drawn as the header's bottom rule.
- No row height is stored anywhere (D17).
- **Estimate** (`HeightOracle::estimate`, `ED/heights.rs:112-163`): per table line,
  `rows = max_i ⌈chars_i · cw / (W/n − chrome)⌉`, split on unescaped pipes like `split_row`, plus row padding.
  Today's whole-line count (pipes included, full width) underestimates tables with long cells, which make up 208
  of 362 in docs.
- The table's top/bottom border goes into `block_spacing` for top-level tables.

### 4.5 Caret, hit-testing, motion, selection, IME

All in table coordinates `tx = x − table_left + scroll_x`. The cached layout holds no scroll. `DocLayout`
(`ED/editor.rs:1696-1752`) adds or subtracts the view's `scroll_x` for that table, so `goal_x` is visual. That
way ↓ from a paragraph lands in the column under it.

| Query | Grid row behaviour |
|---|---|
| `row_box(pos, assoc)` / `caret_box` | Clip into a cell (§4.2), then that cell's row box at `cell.x + pad_x + align_off(r) + x_on_row`, `y + pad_y`. `align_off(r)`: Center `(w − row_w)/2`, Right `w − row_w`, with `row_w` the visual row's width including trailing space at a wrap. This is GPUI's own paint formula (`GP/text_system/line.rs:970-976`, `:986-1006`), so caret and glyphs agree. |
| `hit(x, y)` | Column from `tx` (partition over column edges; borders go to the nearer cell), then `cell.hit(tx − cell.x − pad, y − pad_y)` with y clamped into the cell's text. Clicks in cell padding clamp to the row's start/end. |
| `hit_index` (IME `characterIndexForPoint:`) | Same column choice; `None` outside the text, as `UnitLayout::hit_index` (`ED/layout.rs:221-229`). |
| vertical ↑/↓ | No change to `PM/commands/layout.rs:57-102`. Each probe clamps into the target column's cell. When a neighbour cell is taller, the probe falls back onto the same short cell; `mid_y ≤ start_y` keeps scanning (`:96-100`) until y leaves the row unit. Inside a wrapped cell, ↓ goes row by row first. |
| ⌘←/⌘→ (`row_boundary`) | Typora: first/last cell of the row (`source.md:339`), i.e. `cells[0].content.start` / `cells[last].content.end`. |
| ←/→, ⌥←/⌥→ (`step`, words) | Cell-aware (§0.3): at `content.end` → next cell's `content.start`, and the last cell → the next row's first cell (the delimiter is skipped already, `mod.rs:154-162`). Backward mirrors it. [INFERENCE: Typora/browser behaviour; check headful.] |
| `range_rects` / selection | Per covered cell, `[from, to] ∩ content`, hugging text as today (`ED/layout.rs:279-297`). A selection running across cells paints a piece in every covered cell; covered empty cells get a space-wide stub. Clipped to the table's viewport (§4.6). Copy stays `state.slice` → source bytes, pipes and the delimiter row included (row 72). |
| IME `bounds_for_range` / marked text | `text_rects` per cell. Composition starts with a cross-cell selection: clear through `type_in_cell(state, "")` first, so marked text lives in one cell. Composition never crosses a line (`ED/editor.rs:115-120`). |
| Deletions | §0.3: ⌦ at any cell end is a no-op (generalise `delete_at_table_end`). ⌫/⌦/⌥⌫/⌘⌫/⌃K/cut with a range touching gaps → per-cell clear (`type_in_cell` semantics), one `Isolate::Full` step as `table_spec` (`table.rs:180-190`). |

### 4.6 Horizontal scroll (row 71)

- State: `View.table_scroll: HashMap<(BlockId, table_line), f32>`. `BlockId` is stable across edits inside the
  block (`e3/layout.md:547`). Clamp to `[0, content_width − W]` after every layout. Drop entries for tables that
  no longer overflow.
- Wheel (`ED/element.rs:355-363`): over a table hitbox whose `content_width > W`, the x delta (or y with ⇧,
  [INFERENCE: macOS sends trackpad x natively]) scrolls the table. y goes to the editor as today. Only stop
  propagation when the table moved.
- **Autoscroll x:** an `AutoscrollRequest` that resolves to a caret inside a scrolled table also brings the
  caret's x into `[scroll_x + m, scroll_x + W − m]` (m ≈ 2em) in prepaint, with fresh geometry. That is the same
  place y is resolved (`PLAN D12`; `ED/viewport.rs`). Tab off the last column of a 30-column row then jumps back
  to x = 0 for the next row's first cell.
- Paint: content mask = the table's viewport rect for cell text, rules, selection and caret. A thin overlay
  scrollbar shows while scrolling or hovering [INFERENCE: macOS overlay style; optional edge fade].

### 4.7 Resizing a column (D17)

- **Hitboxes:** one per interior border, ±4 px × table height, made in prepaint like checkboxes
  (`ED/element.rs:302`). `set_cursor_style(CursorStyle::ResizeColumn, &hitbox)` (`GP/window.rs:4127`,
  `GP/platform.rs:2940`). Register before the text hitbox so the press goes to the border.
- **Drag:** `ColumnDrag { table, border i, x0, widths0 }` in the editor.
  - Preview widths: `w_i = clamp(w0_i + dx)`, `w_{i+1} = w0_i + w0_{i+1} − w_i`, each ≥ floor; other columns
    fixed.
  - Snapped through `runs_for` (§0.5), so the preview is exactly what will be written.
  - The geometry cache key includes the preview, so both columns reflow live.
  - The reveal is frozen while the pointer is down (I5).
- **Release:** `fractions = w / Σw` → `set_widths_at(state, table_pos, fractions)`. That's one edit on the
  delimiter row, `Isolate::Full`, ⌘Z restores it (`table.rs:180-190`, `:528-546`). `None` when unchanged
  (`:541-543`).
  - If the runs come out all equal, the table is back in content sizing. The preview already shows that state,
    so nothing jumps.
  - A drag on a content-sized table starts from its rendered widths and leaves it proportional.
- **Double-click a border:** fit column i to `max_i`. The other columns are rescaled into `W − max_i`
  proportionally, then `set_widths_at` [INFERENCE: D17 says "fits that column to its content"; the treatment of
  the other columns is my choice].
- **Reset Column Widths** (right-click; the host menu via `SecondaryClick`): `reset_widths_at`.

### 4.8 Paint

- Per table: an optional header background, 1 px rules (outer, header bottom, between rows and columns). Then
  each visible row unit's cells: `paint_background` and `paint` with `TextAlign` and `align_width = cell text
  width`, the same as the hit offsets.
- New style fields:
  - `table_border`, `table_header_background`, `table_cell_padding: (x, y)`.
  - Body font for cells; the header in `heading_weight` or bold.
  - Table text colour = `text`, not `code_text`. Source mode keeps the `ED/style.rs:187` look.

### 4.9 Modes

- **Source mode:** no grid. Today's styled source path (`e5/fold-source.md:487-488`).
- **Private mode (D25):** the display transform applies per cell (`ED/layout.rs:976-985`). Natural widths are
  measured on the transformed text so the layout doesn't leak lengths [INFERENCE: the transform preserves length,
  so this is free].

## 5. Tests

Harness: `ED/tests.rs` (`Harness::new`, `press`, `down`/`drag_to`/`up`, `wheel`, `caret_now`). Model tests in
`PM/commands/table/tests.rs`.

| # | Test | Proves |
|---|---|---|
| T1 | `grid_row_is_one_unit_and_delimiter_collapses`: a 3-row table → 3 shown units + 1 zero-height; block height = Σ row heights + borders | §4.1 |
| T2 | `empty_cells_have_a_caret_stop`: `\|a\|\|b\|`, click in the middle cell → caret at the middle seg start; ←/→ visits a, (empty), b | §0.2 |
| T3 | `caret_never_stands_in_a_gap`: for every byte of a padded and a compact row, `page_selection` / `clip` gives a content edge; property over the hazard alphabet (`e2/tables.md` §9) | §4.2 |
| T4 | `arrows_cross_cells_not_pipes`: → from `a‸` in `\| a \| b \|` gives `‸b`; ← mirrors it; from the last cell to the next row's first | §0.3 |
| T5 | `delete_at_any_cell_end_keeps_pipes`; `backspace_over_cross_cell_selection_clears_cells`; `cut_across_cells_keeps_pipes` (clipboard = source slice, doc keeps every `\|`) | §0.3, rows 68–70 |
| T6 | `content_sizing`: widths sum to W; `Σmax ≤ W` proportional to max; one long cell wraps and its row grows; other rows' heights unchanged | §4.3, `hands.md:194` |
| T7 | `widths_ignore_reveal`: caret into a `**b**` cell → column x/widths unchanged (geometry equal) | §0.8 |
| T8 | `proportional_from_dash_runs`: `\|---\|------\|` → widths 1:2 (± 1 px) | D17 |
| T9 | `thirty_columns_scroll_sideways` (row 71): 30 columns of `word` in 700 px → `content_width > W`; Tab from the last column scrolls back to 0; Tab to column 29 scrolls it into view; Enter/⇧Tab/⌘Enter work there | row 71 |
| T10 | `horizontal_wheel_scrolls_the_table_only`: x delta over the table moves `table_scroll`, not the page; y delta scrolls the page | §4.6 |
| T11 | `vertical_motion_keeps_the_column`: ↓ from a paragraph at x over column 2 lands in column 2; ↓ through a 3-row cell next to 1-row cells visits its rows, then the next row's same column; ↑ mirrors it | §4.5 |
| T12 | `align_offsets_match_paint`: right/center cells: `caret_box` at the cell end = text right edge per visual row (compare to `line_paint_bounds` formula) | §4.5 |
| T13 | `copy_from_grid_is_source` (row 72): drag-select header cells → ⌘C equals `doc[from..to]` byte-for-byte | row 72 |
| T14 | `resize_writes_only_the_delimiter_row`: drag border 1 by +80 px → one edit inside the delimiter line; every other byte equal; ⌘Z restores; padded table rows untouched | D17, I1 |
| T15 | `resize_preview_equals_release`: geometry at the last drag move == geometry after release | §0.5 |
| T16 | `resize_with_caret_elsewhere`: caret in a paragraph, drag a table border → the table's runs change | §0.4 |
| T17 | `fit_and_reset`: double-click fits column to max; Reset gives equal runs → content sizing | D17 |
| T18 | `resized_table_is_stock_gfm`: after T14, stock pulldown gives the same cells and alignments (`e2/tables.md` P15) | E6 gate |
| T19 | `ime_in_a_cell`: compose `にほん` in a middle cell → `firstRectForCharacterRange` inside the cell; commit is one step; widths may move, caret stays in the cell; marked text doesn't cross a pipe | D13 |
| T20 | `nested_table_is_a_grid`: a table in `> ` lays out as a grid, inset by the quote | §0.7 |
| T21 | `source_mode_shows_table_source`: ⌘/ → today's styled lines; selection preserved both ways (row 12) | §4.9 |
| T22 | **Flows** (row 137, `hands.md` §4 as scripts): insert 3×4 → Tab/⇧Tab selecting cell text → Return in the last row leaves → ⌘Return adds a row → Add Column After puts the caret in the new column → a long sentence wraps. Bytes asserted at every step against `hands.md:177-186` modulo pile's no-re-pad rule | row 137 |
| T23 | `estimate_close_to_measure`: for the docs corpus tables, `estimate / measured ∈ [0.7, 1.4]` [INFERENCE: bound to tune] | §4.4 |
| B1 | Bench: 100 × 6 table, first layout, and typing in its widest cell: p99 frame within D21's budget | §4.3 |

## 6. Implementation order

1. **Model gaps (pile-markdown, pure):**
   - `*_at(state, pos, …)` variants for `set_widths`/`reset_widths`/`align_column` (§0.4), and `runs_for` with
     the raised T floor (§0.5).
   - Cell-aware `step`/word motion and `page_selection` clip (§4.2).
   - Deletion guard routing ⌫/⌦/cut/⌘⌫ through per-cell clear (§0.3).
   - `insert_table`, and multi-column align (§0.11).
   - Tests T3–T5, T14 (model half), T18.
2. **`TableGeometry`:** natural-width measurement with no reveal and a per-cell cache, the content/proportional
   rules, pixel rounding. T6–T8 as pure tests on width vectors, plus B1.
3. **Grid `UnitLayout`:** per-cell `DisplayUnit` and shaping, row height, `place` frame, the row's
   `row_box`/`hit`/`hit_index`/`row_boundary`/`range_rects`. T1, T2, T11, T12, T20.
4. **Paint:** rules, header, cells with alignment, selection/caret clipped. T13 and a headful look.
5. **Horizontal scroll:** view state, wheel routing, autoscroll x, content mask. T9, T10.
6. **Resize:** border hitboxes, cursor, drag preview, release, double-click fit, Reset in the menu. T14–T17.
7. **Heights:** the cell-aware estimate. T23.
8. **IME and source mode checks, then the flows:** T19, T21, T22. Then run the E6 table gate rows 71, 72 and 137
   from `typora-bugs.md`.
