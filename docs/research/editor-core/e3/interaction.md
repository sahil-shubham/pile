# E3 interaction: selection and caret painting, hit-testing, mouse, the macOS keymap, host API

Research for PLAN-editor E3 items 3, 5 and 6 (D14, D15, D18). Evidence first, with file:line for every claim.
Unverified reasoning is marked [INFERENCE]. Path roots:

- `CM` = `~/ref/codemirror/view/src`
- `ZED` = `~/ref/zed/crates/editor/src` (GPL-3: ideas only, `zed.md` §0)
- `GP` = `~/.cargo/registry/src/index.crates.io-*/gpui-pre-0.3.9/src` (the version gpui-base 0.7.3 pins, `vendor/gpui-base/Cargo.toml:86`)
- `GPM` = the same for `gpui-pre-macos-0.3.9/src`
- `GB` = `vendor/gpui-base/src`
- `PM` = `crates/pile-markdown/src`

**Line numbers moved between gpui-pre 0.3.8 and 0.3.9.** The plan's D15 cites `window.rs:3481-3497` and
`:2637-2776` from 0.3.8. In 0.3.9 `handle_key_event` is at `GPM/window.rs:2648`, the stash of
`keystroke_for_do_command` at `:2728`, its take at `:2737`, and `do_command_by_selector` at `:3513-3516`. The
behaviour is unchanged.

---

## 1. Selection painting

### 1.1 How CM6 does it (`CM/layer.ts`)

`RectangleMarker::forRange` (`layer.ts:73-82`):

- An empty range is one rect from `coordsAtPos(head, assoc || 1)` with no width (`:74-78`).
- Anything else goes through `rectanglesForRange` (`:102-191`).

`rectanglesForRange`:

1. **Clip** the range to the viewport (`:103-104`).
2. **Sides.**
   - `leftSide` is the content box's left plus the line's left padding (plus `min(0, text-indent)`).
   - `rightSide` is the content box's right minus the right padding (`:109-111`).
   - These are where "open" sides extend to.
3. **Visual rows.** `startBlock = blockAt(from, 1)` and `endBlock = blockAt(to, -1)` (`:113`).
   - With wrapping, each is narrowed to the visual row holding the endpoint by `wrappedLine` (`:116-119`).
   - `wrappedLine` hit-tests at the editor's left and right edges at the caret's mid-y (`:91-100`).
4. **Same row:** one `drawForLine(from, to)` (`:120-121`).
5. **Otherwise three parts:**
   - **top** = `drawForLine(from, null)`, i.e. from `from` to the open right side;
   - **bottom** = `drawForLine(null, to)`, i.e. from the open left side to `to`;
   - **between** = one rect `leftSide..rightSide` × `top.bottom..bottom.top`. It is drawn only if there is a
     row between them, or a multi-row widget line (`:126-128`).
   - Otherwise, if the gap between top and bottom is text, they **meet at the midpoint** so no hairline shows
     (`:129-130`).
6. **`drawForLine`** splits by visible range × document line × **bidi span** (`:166-181`).
   - Each span's `from` uses side `2` (or `-2` when `from == line.to`) and its `to` uses `-2` (or `2` when
     `to == line.from`). This "kludge" forces the coordinates onto the correct side of block widgets and wrap
     points (`:149-154`).
   - An open side is replaced by `leftSide`/`rightSide` (`:158-163`).
   - If no span matched, it emits one piece over the whole thing (`:182`).
7. **Block widgets** contribute a zero-height edge at their top or bottom (`drawForWidget`, `:187-190`). So a
   selection over a widget paints only the `between` rect around it.

What this means for each case:

| Case | CM6 result |
|---|---|
| **Wrapped line, selection spans rows** | First row: `x(from)` → right edge. Middle rows: full width (`between`). Last row: left edge → `x(to)`. Non-final rows always reach the right edge, whatever their text width (`:159-160`). |
| **Empty line inside the selection** | Covered by `between` at full width, so it shows as a full-width band. |
| **Selection ends at an empty line's start** | The bottom piece is `leftSide..coords(to).right`, effectively zero width (`:166`, `:182`). |
| **Line break (the selected `\n`)** | Never measured as a glyph. The open right side stands in for it, so "line-break width" = the rest of the row to the content edge. |
| **Block boundaries** | `between` is one rect for the whole span, including the gaps between lines and blocks (`:128`). |

### 1.2 How Zed does it (GPL, ideas only)

- **Rows.** `paint_highlighted_range` (`ZED/element.rs:6526-6600`) builds one `HighlightedRangeLine
  {start_x, end_x}` per display row:
  - the first row starts at `x_for_index(start)`;
  - the last row ends at `x_for_index(end)`;
  - **every other row ends at `line_width + line_end_overshoot`** (`:6584-6590`), where `line_end_overshoot =
    0.15 × line_height` (`:5916`).
- So Zed **hugs the text**, and a selected line break is a stub 0.15 lines wide. An empty line gets just that
  stub.
- **Shape.** `HighlightedRange::paint` (`:11143-11157`) draws one path with corners of radius `0.15 ×
  line_height` when `rounded_selection` is on (`:5929-5933`, `:11159-11270`).
  - It splits off the first row when that row starts to the right of the second row's end (`:11145-11153`), so
    two rows that don't overlap aren't joined into a bow-tie.
- **Rows are uniform.** `start_y + i × line_height` (`:11200`) assumes equal row heights. pile's blocks don't
  have them (headings), so this part doesn't transfer.

### 1.3 Typora's look

- Typora uses the browser's native selection.
  - `base.css` has `.in-text-selection,::selection{background:#B5D6FC;…;background:var(--select-text-bg-color);
    color:var(--select-text-font-color)}` (`/Applications/Typora.app/Contents/Resources/TypeMark/style/base.css`).
  - Themes set `--select-text-bg-color`; night uses `#4a89dc` and white text. `research/typora/style.md` §5
    lists the variables a theme can set.
- **The text colour can change under the selection** (`--select-text-font-color`). CM6 and Zed paint the
  selection behind the text and leave the text colour alone.
- Electron is Chromium. Chromium's LayoutNG paints selection over line boxes plus a newline-glyph-width stub,
  and does not fill the gaps between blocks [INFERENCE: Chromium behaviour from memory; not measured on Typora].
  So Typora's look is closer to Zed's hugging than to CM6's full-width rows.
- AppKit's `NSTextView` extends a selected line ending to the text container's right edge [INFERENCE: from
  memory; worth one Swift probe like `probes/appkit/line.swift`]. That is CM6's look.

### 1.4 Recipe for pile-editor

Selection painting is a pure function:

```
fn selection_rects(sel: &SelRange, blocks: &[VisibleBlock], style: &EditorStyle) -> SmallVec<[Bounds<Pixels>; 8]>
```

It is computed in prepaint and painted with `window.paint_quad` **before** the text (`GP/window.rs:4684`).
There is no read/write split (`cm6-view.md` §5.2).

- **Per block, not per document** (PLAN E3.3).
  - For each visible block intersecting `from..to`, the "content rect" is the block's text column after its
    indent: list and quote indents shift the left side.
  - Inside one block, run CM6's top / between / bottom with that block's own `leftSide`/`rightSide` and its
    `WrappedLine` rows.
  - Between blocks, paint nothing in the inter-block margin. That is Typora/Chromium's look and avoids a band
    across a quote's bar or a code card's border [INFERENCE: design choice].
  - Fully covered blocks get their rows filled to the block's right side.
- **Endpoint sides.** `from` is measured with `Assoc::After` (the row after a wrap point) and `to` with
  `Assoc::Before` (the row before). That is CM6's `±2` (`layer.ts:153-154`).
- **Line-break width.** Pick one in `EditorStyle` (decision below).
  - (a) CM6/AppKit: non-final rows extend to the block's right side.
  - (b) Zed/Chromium: hug the text plus a break stub, `0.15 × line_height` in Zed, the width of a space in
    Chromium.
  - **Recommend (b)** with a stub the width of a space in the block's font. This is Typora's look, and per-block
    hugging doesn't leave a ragged right that looks like a bug, because each paragraph's last line is short
    anyway [INFERENCE].
  - An empty line inside the selection is then a stub only, so it needs a minimum visible width: one space.
- **Hidden ranges** inside the selection have no glyphs, so `x(from)..x(to)` is continuous across them.
  - Revealed markers paint normally.
  - The selection reveals only the spans at its two ends (`PM/reveal.rs:3-6`, `:63-73`), never the ones it
    covers.
- **Inline widgets** (the checkbox `InlineDeco::Replace(Some(Checkbox))`, `PM/decoration.rs:42-53`, `:156`)
  are inside the row's x-range and get the selection under them.
- **Block widgets** (`BlockWidget::{Table, CodeCard, Rule, Frontmatter}`, `PM/decoration.rs:247-263`):
  - In E3, a covered block widget gets one rect over its bounds.
  - Selection inside a table's cells is E6: cells are source ranges (D17).
- **Rows within a block** share one line height (D11, I4), so there are no gaps between them. The midpoint join
  (`layer.ts:129-130`) is only needed if a block's rows ever differ [INFERENCE].
- **Text colour under the selection:** an optional `EditorStyle::selection_text`, so Typora themes with
  `--select-text-font-color` map across. It costs re-styling the selected runs' colour (the shaping cache key
  does not include colour in GPUI, `GP/text_system/line_layout.rs:458-466` [INFERENCE: check the key with
  GpuiElementApi]).
- **Diff, don't re-allocate.** Keep last frame's rects. The same selection and the same layout generation means
  the same rects. This matches the CM6 marker diff (`layer.ts:219-291`).

### 1.5 Pitfalls

- **Wrap points.** `WrappedLineLayout::position_for_index` returns the **earlier** row for an index equal to a
  wrap boundary: `index > line_end_ix` continues and `==` returns (`GP/text_system/line_layout.rs:440-451`). So
  it always behaves as `Assoc::Before`. `Assoc::After` at a wrap needs the next row's start, computed by hand
  from `wrap_boundaries`.
- **Glyph positions.** `x_for_index` returns the x of the first glyph with `glyph.index >= index` (`:108-117`).
  - Inside a ligature or a multi-glyph cluster, that lands on a cluster edge, which is fine.
  - Past the last glyph it returns `width`. A trailing space shaped as zero-width at a wrap can sit "slightly
    past the line's width" (`:418-419`).
- **Bidi.** In RTL runs, a single `x(from)..x(to)` rect is wrong. D19 bidi is E8, but the per-span loop
  (`layer.ts:168-181`) is where it plugs in, so build `drawForLine` with a span loop from the start [INFERENCE].
- **First row right of the second row's end** (Zed `:11145`). With plain rects this only matters for rounded
  corners. With rects there is no bow-tie.

### 1.6 Tests (headless, pure `selection_rects` over a fake `Layout`)

Each is a ported CM6 or Zed behaviour, or a pile rule.

- `selection_on_one_row_is_one_rect` (CM `layer.ts:120-121`)
- `selection_over_wrapped_rows_is_top_between_bottom` (`:123-131`): three rects, with the middle one at full
  block width.
- `selection_from_a_wrap_point_starts_on_the_next_row` / `selection_to_a_wrap_point_ends_on_the_previous_row`
  (`:153-154`)
- `empty_line_inside_selection_shows_a_stub_of_one_space`
- `selection_ending_at_line_start_paints_no_bottom_piece`
- `selection_across_blocks_leaves_the_margin_unpainted`
- `selection_in_a_list_item_starts_at_the_item_indent` (per-block left side)
- `hidden_markers_inside_selection_add_no_width` (`**b**` hidden: the rect width equals the shaped width of `b`
  only)
- `selection_reveals_only_its_end_spans` (snapshot; `reveal.rs:3-6`)
- `selection_over_checkbox_covers_the_widget`
- `selection_over_code_card_covers_its_bounds`
- `selection_rects_are_reused_when_nothing_changed` (rect cache keyed by selection and layout generation)
- Snapshot images: CM6's `webtest-draw.ts` has no selection-rect test, so pile writes its own image snapshots
  for the four cases above. The E3 gate says "snapshot images reviewed".

---

## 2. Caret painting

### 2.1 Evidence

**CM6**

- The caret is a rect from `coordsAtPos(head, assoc || 1)`: the glyph's text box, not the line box
  (`layer.ts:74-78`).
- Its blink restarts on every selection transaction by swapping between two CSS animation names
  (`draw-selection.ts:85-87`). The default cycle is 1200 ms (`draw-selection.ts:8-10, 23`).

**Zed**

- `CursorLayout {origin, block_width, line_height, …}` is built only for visible rows, and painted as a quad
  snapped to pixels (`zed.md` §5.1; `ZED/element.rs:11074-11075`).
- The blink interval is 500 ms, with a 500 ms pause after typing (`ZED/blink_manager.rs:50-53, 72-74`).

**gpui-base** (what pile runs today)

- The caret is `1.5 px` wide on macOS and `2 px` elsewhere (`GB/input/base/blink_cursor.rs:7-11`).
- It blinks every 500 ms (`:4`).
- Each input calls `pause()`, which shows the caret and restarts a 300 ms delay before blinking resumes
  (`:5`, `:118-150`; `GB/input/base/state.rs:3804`, called from about ten edit paths, e.g. `:1953, 2235, 2448`).

**pile's patch** (`vendor/README.md` row 2)

- `set_cursor_blink(false)` gives a steady caret that never repaints on its own (`GB/input/base/state.rs:1346`;
  `blink_cursor.rs:71-81`, `:101-116`).
- It is tested by `a_steady_cursor_stays_visible_and_never_repaints_on_its_own` (`blink_cursor.rs:280`).
- **pile defaults to a steady caret, 2 px wide** (`crates/pile/src/style.rs:207-210`, applied at `:219-223`).

**macOS defaults**

- `defaults read -g NSTextInsertionPointBlinkPeriodOn/Off` is unset on this machine, so there is no override.
- Since macOS 14 the system caret is `NSTextInsertionIndicator`.
- A Swift probe (2026-10-24, macOS 27.0.1; it creates an indicator with `displayMode = .automatic` and dumps its
  layer animations) found:

  ```
  CAAnimationGroup dur 1.0, repeat ∞
    keyframe 0.00–0.65 s: sublayers.indicator.opacity keyTimes [0,.0577,.1154,.1731,.2308,1] values [0,.25,.5,.75,1,1] discrete
    keyframe 0.65–1.00 s: sublayers.indicator.opacity keyTimes [0,.1071,.2143,.3214,.4286,1] values [1,.75,.5,.25,0,0] discrete
  ```

  So the **system caret cycles once a second**:
  - it fades in over 150 ms in four discrete 37.5 ms steps;
  - it is fully on until 650 ms;
  - it fades out over 150 ms (650–800 ms);
  - it is off for 200 ms.

  That is roughly 650 ms on and 350 ms off, counting half of each fade. Not checked: the probe ran in an inactive
  window, and whether `NSTextView` restarts the cycle on every keystroke [INFERENCE: it does, as every macOS
  caret looks solid while typing].

### 2.2 Recipe

**`CaretStyle`** in `EditorStyle`:

```
struct CaretStyle { color: Hsla, width: Pixels /* 2 px pile */, shape: CaretShape, blink: Option<Blink> }
enum CaretShape { Bar, Block, Hidden }
struct Blink { on: Duration, off: Duration }
```

- `Blink` defaults to 650/350, matching the probe. `None` means steady, which is pile's default.
- `Block` replaces pile's own `paint_block_caret` for Vim Normal mode (`crates/pile/src/pad.rs:2304-2319,
  2672`). Today pile hides the editor's caret by painting it in the page colour, because "gpui-base reads a
  transparent caret as unset" (`pad.rs:2311-2313`). `Hidden` and `Block` remove that hack (PLAN E5: "the block
  caret is a caret style").

**Geometry**

- x comes from the conceal-mapped `x_for_index` at `(head, assoc.unwrap_or(After))`, the CM6 default
  (`layer.ts:75`).
- The height is the associated glyph run's ascent plus descent, so headings get tall carets (`cm6-view.md`
  §5.2.4). It is centred in the line box, so line height 1.65 (`style.rs:192`) doesn't give a caret 1.65 em tall
  [INFERENCE: matches AppKit and CM6, which use the text box].
- Snap x to device pixels (Zed `:11074-11075`).
- The block, and whether the bar widens in headings, are measured and decided in `e7/caret.md`: a solid cell
  over the next grapheme with that letter redrawn in the page's colour, one `0` of the line's font wide where
  nothing follows; the bar keeps one width unless `CaretStyle::width_scales` is set.

**Blink lifecycle.** Port the `BlinkCursor` state machine, as structure not code (its tests are pile's patch):

- an epoch counter;
- `pause()` on every transaction and every selection change, with a 300 ms resume delay;
- `stop()` on blur;
- steady means no timer at all.

The timer must call `cx.notify()` only on the editor entity. Repainting only the caret is impossible: GPUI
repaints the view. The cost is one frame per blink edge, which is why pile is steady.

**No blink while the pointer is down or marked text exists** [INFERENCE: AppKit hides the caret during drag
selection, and a non-empty selection shows no caret anyway].

### 2.3 Tests

These port the names from `GB/input/base/blink_cursor.rs:160-291`, using `TestAppContext::advance_clock`:

- `repeated_pauses_keep_cursor_visible_until_idle`
- `pausing_a_cursor_that_is_not_blinking_does_not_start_it`
- `blurring_a_paused_cursor_leaves_the_next_focus_blinking`
- `stopping_a_paused_cursor_ends_the_blink_loop`
- `stopping_a_blinking_cursor_ends_the_blink_loop`
- `a_steady_cursor_stays_visible_and_never_repaints_on_its_own`

Plus:

- `caret_at_a_wrap_point_follows_assoc`: `Before` gives the end of row n, `After` the start of row n+1.
- `caret_in_a_heading_is_as_tall_as_the_heading_glyphs`
- `caret_next_to_a_hidden_marker_sits_at_the_boundary_x`
- `blink_timing_matches_on_off`: advance 650 ms and the caret is hidden; 350 ms more and it is visible.

---

## 3. Hit-testing (`pos_at_coords`)

### 3.1 CM6 semantics (`CM/cursor.ts`)

`posAtCoords(view, {x, y}, precise, scanY?) -> PosAssoc | null` (`:186-222`):

1. **Outside the document.** Above the top gives `(0, assoc 1)`; below the bottom gives `(doc.length, assoc
   -1)` (`:193-194`).
2. **The block at y** is found with `elementAtHeight` (`:195`).
   - In vertical-motion mode (`scanY`), it skips widgets and line padding by stepping half a text height past
     the block (`:196-205`).
3. **Outside the rendered viewport** it returns `null` when `precise`. Otherwise it returns a heightmap estimate
   (`posAtCoordsImprecise`, `:38-47`, `:206-214`), which assumes `defaultCharacterWidth` and `lineLength`.
4. **A non-text block** (block widget) gives `block.from` with assoc 1 above its middle, and `block.to` with assoc
   -1 below it (`:215-216`).
5. **Inline:** `InlineCoordsScan.scanTile` (`:224-381`) scans grapheme or child rects.
   - The result is the closest rect, with `after = x > rect midpoint` (in LTR) (`:342-347`).
   - `scanText` returns `positions[i+1]` with assoc -1 when `after`, else `positions[i]` with assoc 1 (`:358`).
   - **Clicks past a line's end** therefore land on the last cluster's "after" side: the line end, assoc -1.
6. **Atomic ranges.** After the mouse picks a selection, `skipAtomsForSelection` (`:156-175`) moves a caret
   inside an atomic range out of it with bias 0, and range ends outward (from -1, to +1). Mouse selection runs
   it on every `select` (`CM/input.ts:386`).

### 3.2 What GPUI gives (`GP/text_system/line_layout.rs`)

- **`LineLayout::closest_index_for_x(x) -> usize`** (`:78-105`): the nearest glyph boundary by midpoint. Past the
  end it returns `len`.
- **`LineLayout::index_for_x(x) -> Option<usize>`** (`:61-74`): the glyph whose left edge is ≤ x, and `None`
  when `x >= width`. That is "the character under x", **not** the nearest boundary. Don't use it for carets.
- **`WrappedLineLayout::closest_index_for_position(point, line_height) -> Result<usize, usize>`**
  (`:361-367`, body `:369-425`):
  - `Ok` means inside a row.
  - `Err(row_start)` means left of the row; `Err(row_end)` means right of it, past the line end.
- **Bugs in `_index_for_position`:**
  - The row is `(y / line_height) as usize` (`:375`). It assumes one line height per layout, which holds for one
    block in pile (I4).
  - For **y below the last row**, `wrap_boundaries.get(ix - 1)` is `None` and it returns **`Err(0)`, the row's
    start** (`:379-382`). A click under a paragraph's last line would put the caret at the paragraph's start.
    **Clamp y into `[0, rows × line_height)` before calling.**
  - Negative y truncates to row 0, which is fine.

### 3.3 Recipe: `fn pos_at_coords(&self, p: Point<Pixels>, mode: Hit) -> PosAssoc`

Here `Hit::{Precise, Estimate, ScanY(dir)}` mirrors CM6. `ScanY` is for item 4's y-scan, which this note doesn't
cover. Resolve in order:

1. **Above the first block** gives `(doc_start, After)`, where `doc_start` is `content_start(line 0)`
   (`PM/commands/mod.rs:228-230`): after pile's protected frontmatter (D26).
   **Below the last block** gives `(doc.len(), Before)`.
2. **Block at y** comes from the height tree.
   - **In the margin between two blocks:** above the gap's midpoint goes to the upper block's last row, below it
     to the lower block's first row. Then continue at step 4 with y clamped into that row. Never return a block
     boundary directly: the caret must land on a visible stop [INFERENCE: CM6 has no inter-block margins; this
     is the analogue of its `scanY` padding skip, `cursor.ts:199-204`].
3. **Block widget:**
   - `Rule` gives the block's start above its middle and its end below (`cursor.ts:216`). D16's "first press
     selects it" is a keyboard rule, not a click rule.
   - `Frontmatter` (folded, protected, D26) always gives the position after it.
   - `CodeCard` and `Table` delegate to the widget's own hit-test (E6). In E3, a code card is laid out as text
     rows, so step 4 applies.
4. **Text block.** Translate `p` into block-local coordinates and **clamp x and y into the text column**.
   - Clicks in the left padding or the list/quote gutter clamp to the row start. Clicks in the right padding
     clamp to the row end.
   - Call `closest_index_for_position` and map `Ok(i)`/`Err(i)` through the block's `ConcealMap` from display to
     source offset.
   - Assoc:
     - `Err(row_end)` (past the end) gives `Assoc::Before`. That keeps a caret clicked past a wrapped row's end
       on **that** row (CM6 assoc -1, `cursor.ts:358`).
     - `Err(row_start)` gives `Assoc::After`.
     - `Ok(i)`: `Before` if x is right of the cluster midpoint, else `After`.
5. **Snap to a visible caret stop.**
   - **Grapheme boundary:** a glyph index can be mid-cluster for combining marks, so snap with `prev_grapheme`
     / `next_grapheme` (`PM/commands/words.rs:10-15`).
   - **Never inside a line's container prefix:** clamp to `content_start` (`PM/commands/mod.rs:37-41`). This is
     the commands' invariant (`mod.rs:4-6`). A click on a bullet or a quote bar lands at the item's text start.
   - **Hidden ranges** (`InlineDeco::Replace(None)`) are not shaped. One display index stands for a hidden
     source run `[h.start, h.end]`.
     - Map with **Bias**: `Assoc::Before` (the click was on the right half of the glyph before) gives `h.start`;
       `Assoc::After` gives `h.end`.
     - This is CM6's replace-tile behaviour (`cm6-view.md` §4.2.3) and Zed's `clip_point(…, Bias::Left)` at
       folds (`ZED/selection.rs:1347`).
   - **Hidden whole lines** (a table delimiter row, a setext underline, `PM/commands/mod.rs:43-52`) are never a
     target. Their y belongs to the neighbouring row.
6. **Outside the laid-out window** (only during drag autoscroll, or a `ScanY` past the viewport):
   - `Estimate` uses the height tree's per-block estimate: `block.from + column estimate`, as in
     `posAtCoordsImprecise` (`cursor.ts:38-47`).
   - `Precise` returns `None`.

Widgets inside text:

- **Checkbox** (`InlineWidget::Checkbox`): its range is the `[ ]`/`[x]` bytes (`PM/decoration.rs:156`). A click
  **inside the widget's rect** is not a text hit:
  - it toggles the box and doesn't move the caret, start a selection or freeze;
  - atomic-editor does exactly this, preventing `mousedown` and replacing the 3 bytes on `click`
    (`~/ref/codemirror/atomic-editor/src/inline-preview.ts:290-303`).
  - **pile-markdown has no toggle command** (grep `toggle_task|checked` in `PM` finds only the parser). Add
    `commands::structure::toggle_task(state, pos)`: one `Edit::replace` of the box's middle byte, `Isolate::Full`
    (D6). Typora binds it to ⌃X too (`style.md` §8 "Toggle Task Status").
- **A click beside a widget** (padding) resolves at the widget's edges by x midpoint, like a glyph.

### 3.4 Tests (pure, over a fake layout with known glyph x's)

Ported from CM `~/ref/codemirror/view/test/webtest-coords.ts`:

- `can find coordinates for simple text` (`:30`)
- `can find coordinates in line-wrapped text` (`:60`)
- **`returns the proper position for coordinates past the end of a wrapped line`** (`:68`): pile's version
  asserts `Assoc::Before`, and a caret on that row.
- `takes coordinates before side=1 block widgets` / `after side=-1` (`:190`, `:204`): for Rule and Frontmatter.
- `can handle positions between non-uniform lines` (`:248`): for heading then paragraph.
- `returns positions for wrap points` (`:308`)

pile-specific:

- `click_below_last_wrapped_row_lands_at_paragraph_end` (regression for `line_layout.rs:379-382`)
- `click_left_of_text_lands_at_row_start`, `click_right_of_text_lands_at_row_end_before`
- `click_on_bullet_lands_at_item_text_start`
- `click_in_hidden_heading_marker_lands_at_content_start`
- `click_on_right_half_before_hidden_star_star_lands_before_markers` / `…left_half_after_lands_after_markers`
  (the bias at a hidden run)
- `click_in_block_margin_goes_to_nearest_row`
- `click_above_document_lands_after_frontmatter`
- `click_on_checkbox_toggles_without_moving_caret` (headless GPUI: simulate a `MouseDownEvent`/`MouseUpEvent` in
  the widget's bounds; the doc changes `[ ]`→`[x]`, the selection doesn't change, and there is one undo step)
- `click_never_lands_mid_grapheme` (`e\u{301}`)
- A round-trip property: for every visible caret stop `p`, `pos_at_coords(coords_at_pos(p, a)) == (p, a)`. This
  is CM6's approach in `webtest-coords.ts`, over random documents (the `PM/fuzz.rs` generators).

---

## 4. Mouse

### 4.1 Evidence

**GPUI events**

- `MouseDownEvent { button, position, modifiers, click_count, first_mouse }` (`GP/interactive.rs:148-163`).
  `click_count` is `NSEvent.clickCount` (`GPM/events.rs:160, 186`), so the user's double-click speed setting is
  honoured with no timer of pile's own.
- `MouseMoveEvent.pressed_button` (`GP/interactive.rs:494-499`); `MouseUpEvent.click_count` (`:185-196`).
- `Window::capture_pointer(hitbox_id)` routes all moves and the up to the capturing hitbox, including outside the
  element, and is released automatically on mouse up (`GP/window.rs:3365-3384`).
- Also: `insert_hitbox` (`:5295`), `set_cursor_style(style, &hitbox)` (`:4127`), `on_mouse_event` (`:5432`),
  `on_modifiers_changed` (`:5476`) and `request_animation_frame` (`:2730`).

**CM6 click type and range** (`CM/input.ts`)

- `getClickType` uses `event.detail` (`:569-576`).
- `rangeForClick` (`:553-564`):
  - 1 gives a caret with bias;
  - 2 gives `groupAt` (word, `cursor.ts:15-36`);
  - 3 gives the line, **with its break when one follows** (`:561`).

**CM6 drag** (`basicMouseSelection.get`, `:588-604`)

- The new range is `rangeForClick(cur)`. If the pointer moved and there is no shift, it is **unioned with
  `rangeForClick(start)`**, with the head on the current side (`:591-595`). That union is what makes drag work by
  granularity: word-drag grows by words and line-drag by lines.
- Shift gives `startSel.main.extend(range.from, range.to)` (`:596-597`).
- On mouse down outside the selection, the selection is applied immediately (`:319-323`).
- Inside the selection, a click waits for 10 px of movement before deciding on drag-and-drop (`:316, 327`).
- **The drag ends when a move arrives with `buttons == 0`** (`:326`), and when a typing transaction lands
  (`:395-397`).
- Mouse selections dispatch with `userEvent: "select.pointer"` (`:388-391`) and **no scrollIntoView**.

**CM6 drag autoscroll** (`:330-344, 361-383`)

- It triggers within `dragScrollMargin = 6 px` of the scroll parent's edge (`:254`).
- `speed(d) = max(0, d) × 0.7 + 8` px per tick, where `d` is the distance outside the edge (`:285-287`).
- A tick is `setInterval(…, 50)` (`:364`), so speed is **160 px/s at the edge, plus 14 px/s per pixel beyond**.
- Each tick re-runs `select(lastEvent)` (`:382`), so the selection follows the content as it scrolls.

**Zed** (ideas only)

- The vertical margin is `min(line_height, height / 3)` (`ZED/element/mouse.rs:1068-1076`).
- The delta is `min(d^1.2 / 100, 3)` **rows per mouse-move event** (`:1236-1238`). Horizontal is `d^1.2 / 300`
  (`:1240-1242`).
- It is applied in `update_selection` (`ZED/selection.rs:1418`), with no timer [INFERENCE: no spawn in that
  path].
- Word drag: when the pointer is inside a word or the original range, the head snaps to that word's edge away
  from the original; otherwise it is the raw offset (`selection.rs:1345-1369`).
- Line drag: the head snaps to the line start or the next line's start (`:1371-1393`).
- Selections update with `SelectionEffects::no_scroll()` (`:1410`).
- A gutter click is treated as a triple-click (`mouse.rs:615-616`).

**gpui-base** (pile today)

- On mouse down: `click_count >= 3` selects the line, `== 2` selects the word, shift does `select_to`
  (`GB/input/base/state.rs:2618-2670`).
- Dragging is by **characters only**, even after a double-click (`:3839`).
- `AutoScroll::compute_delta` (`GB/auto_scroll.rs:37-58`):
  - a 16 px inner zone plus an 80 px outer ramp, 12 → 64 px per 16 ms tick (`:94-96`), so 750–4000 px/s;
  - the inner zone exists "so scrolling works even in full-screen where the mouse can't travel far outside the
    element" (`:39-41`).
  - Each tick re-selects at the last pointer position (`state.rs:3846-3858`).

**atomic-editor's pointer freeze** (`~/ref/codemirror/atomic-editor/src/inline-preview.ts`)

- The rationale: revealing on click shifts the text under the cursor and "sometimes turn[s] a click into a
  micro-drag"; Obsidian delays the reveal until release (`:33-38`).
- A **capture-phase** `pointerdown` freezes before CM6's own selection handler runs (`:168-172`).
- It only freezes for the left button, an editable view and a press inside the content (`:120-133`). The
  scrollbar doesn't freeze, or the syntax would "pop in" on release (`:124-129`).
- `pointerup` unfreezes after `FREEZE_TAIL_MS = 100` (`:60, 152-164`). A new press cancels the pending unfreeze
  (`:144-147`).

**pile today:** ⌘-click follows a link and ⌘⇧-click opens it in a new window. The press goes to the editor
first (which places the caret), then pile defers `follow_link` (`crates/pile/src/pad.rs:3005-3013`).

### 4.2 Recipe

**State** on the editor entity:

```
struct MouseSelection { start: PosAssoc, start_range: SelRange, granularity: Granularity /* Char|Word|Line */,
                        extend: bool, start_sel: SelRange, last: Point<Pixels>, scroll: Option<Task<()>> }
```

**Mouse down** (left button, on the editor's text hitbox, which covers the whole page column including padding):

1. **Ignore** if `window.default_prevented()`, as gpui-base does (`state.rs:2576`).
   - On `first_mouse` (the click that activates the window), place the caret but don't start a drag
     [INFERENCE: AppKit text views take first mouse as activation; decide with Sahil].
2. **Widget hit** (checkbox) toggles the box (§3.3) and returns.
3. **⌘ over a link** (a `SpanKind::Link`, `Autolink` or wiki link at the hit position): call
   `LinkOpener::open(url, new_window = shift)` and return **without** moving the caret or freezing.
   - This is better than today's place-then-follow: placing the caret reveals `[text](url)` and shifts the line
     before the link opens.
   - While ⌘ is held over a link, `set_cursor_style(PointingHand)`, updated from `on_modifiers_changed`
     [INFERENCE: Obsidian and Typora behave this way; Typora's ⌘-click is in its prefs, `style.md` §6].
4. **Freeze.** Set `RevealInput { freeze: Some(Freeze::Pointer) }` (`PM/reveal.rs:18-29`) **before** computing
   the new selection, so `Reveal::compute` maps the old reveal (`reveal.rs:58-61`).
   - Skip the freeze when read-only (no reveal) or the press is outside the text (scrollbar).
   - Cancel any pending unfreeze timer.
5. **Granularity** = `match click_count { 1 => Char, 2 => Word, _ => Line }`.
   - Ranges:
     - `Char` gives `SelRange::cursor(pos).with_assoc(assoc)`;
     - `Word` gives `commands::word_at(state, pos, assoc)` (`PM/commands/mod.rs:263-274`, through
       `words::segment_at`, `words.rs:97-101`, with `state.config().words`);
     - `Line` gives `commands::line_at(state, pos)` (`mod.rs:277-280`: the hard line from its content start,
       with its break, as AppKit's triple-click selects the paragraph).
   - Store `start_range`.
6. **Shift-click:** `start_sel.main().extend(range.from(), range.to())` (`PM/selection.rs:100-107`), which is
   CM6 `input.ts:596-597`. Shift plus double-click extends by words.
7. **Dispatch** `TransactionSpec::select(Selection::single(range))` with `UserEvent::Select(Select::Pointer)`
   (`PM/transaction.rs:50-56`), **not `.scrolled()`**: mouse selections never autoscroll the caret (CM6 and Zed,
   above).
8. `window.capture_pointer(hitbox.id)`.

**Mouse move** with the button down:

- If `pressed_button` is `None`, end the drag (CM6 `:326`).
- `cur = pos_at_coords(p, Estimate)`, so the drag still selects when the pointer is past laid-out rows.
- Union `rangeForClick(cur)` with `start_range` and put the head on `cur`'s side (CM6 `:591-595`):
  - for Word, word edges;
  - for Line, line edges;
  - with `extend`, `start_sel.extend(...)`.
- Skip the dispatch when `eq_with(old, true)` (CM6 `:387`; `selection.rs:110-115`).

**Autoscroll while dragging.** Timer-driven, because GPUI sends no move events while the pointer is still:

- The trigger zone is 16 px inside the editor's visible bounds (gpui-base's reason holds in full-screen).
- Speed is CM6's curve scaled to the frame: `v = (8 + 0.7·d) px / 50 ms`, where `d` is the distance past the
  zone's inner edge. On a 16 ms tick that is `(8 + 0.7·d) × 0.32` px.
- Each tick moves the scroll anchor (D12) and re-selects at `last`.
- Stop on mouse up, on any typing transaction, and on blur.
- Recommend CM6's slope over gpui-base's (750 px/s minimum is fast for prose), and keep the full-screen inner
  zone. A test pins the numbers [INFERENCE: tune on device].

**Mouse up**

- Release the capture (automatic) and drop `MouseSelection`.
- Schedule the unfreeze in **100 ms** (atomic-editor's tail). Then `Reveal::compute` runs with `freeze: None`,
  and the touched span reveals once, after the hand is off the button.

**Out of scope here:** drag-and-drop of the selection (CM6 `:316, 327`; Zed `SelectionDragState`). No PLAN item
asks for it, so a press inside the selection starts a new selection, as gpui-base does today.

### 4.3 Pitfalls

- **Unfreezing while still down.** A second press within the 100 ms tail must cancel the timer
  (`inline-preview.ts:144-147`), or a quick double-click reveals between its two clicks and the second click
  lands on shifted text.
- **Freeze and edits.** Typing during a drag (possible with IME) ends the drag (CM6 `:395-397`). The frozen
  reveal maps through the change (`reveal.rs:129-143`), so it stays correct.
- **Word segments vs. motion.** Double-click must use `selection_segments` (北京|大学), not `motion_segments`
  (`words.rs:19-31`; D14). `word_at` already does (`words.rs:98`).
- **A double-click on an empty line** gives a caret (`mod.rs:267-269`), and on a line's prefix, the content
  start. Don't let the union with `start_range` produce a reversed empty range.
- **Line granularity and hidden lines.** `line_at` of a table delimiter row selects hidden text. Clamp the hit
  first (§3.3 step 5) so the triple-click lands on a visible line.
- **No `.scrolled()` on pointer transactions,** or the view jumps under a click near the bottom edge.
- **The page's `on_mouse_down`** (`pad.rs:2997-3004`) focuses the editor today. With the new element owning the
  whole column, the page handler must not also place the caret.

### 4.4 Tests (headless GPUI: `cx.simulate_mouse_down/move/up` or `window.dispatch_event`)

- `click_places_caret_with_assoc`
- `double_click_selects_word_using_selection_segments`: `北京大学` selects `北京` with the CJK breaker, and the
  whole word with UAX #29 (`words.rs` tests use the same strings).
- `triple_click_selects_hard_line_with_break` (CM `input.ts:561`)
- `shift_click_extends_from_anchor` / `shift_click_inside_selection_moves_head` (`selection.rs:101-107`)
- `drag_after_double_click_extends_by_words` / `drag_after_triple_click_extends_by_lines` (CM `:591-595`; Zed
  `selection.rs:1345-1393`)
- `drag_backwards_keeps_the_original_word_selected`
- `drag_past_bottom_autoscrolls_and_extends`: advance the clock 500 ms with the pointer held 40 px below the
  bounds. Scroll grows by `(8 + 0.7·24) × 0.32` px per tick and the head is past the old viewport.
- `drag_autoscroll_stops_on_mouse_up`
- `pointer_down_freezes_reveal_until_100ms_after_up`: press next to `**b**` and the layout width doesn't change
  until 100 ms after release (`ManualClock` or `advance_clock`).
- `second_press_within_tail_keeps_reveal_frozen`
- `mouse_selection_does_not_autoscroll_caret`
- `cmd_click_on_link_opens_without_moving_caret` (a fake `LinkOpener` records the URL; the selection doesn't
  change and nothing reveals)
- `cmd_shift_click_opens_in_new_window`
- `click_on_checkbox_toggles` (§3.4)
- `move_without_pressed_button_ends_drag`

---

## 5. The macOS keymap (D15, item 5)

### 5.1 Source

- `/System/Library/Frameworks/AppKit.framework/Resources/StandardKeyBinding.dict` (4,551 bytes, macOS 27.0.1)
  decoded with `plutil -convert json` has **233 entries, 105 of them not `noop:`**. This matches `infra.md`
  §3.1.
- Key encoding:
  - `^` ctrl, `~` alt, `$` shift, `@` cmd;
  - an uppercase letter after `^` means ⌃⇧;
  - `\uf700–\uf703` ↑ ↓ ← →; `\uf728` ⌦; `\uf729` Home; `\uf72b` End; `\uf72c` PgUp; `\uf72d` PgDn;
  - `\x7f` ⌫; `\x08` ⌃H/BS; `\x19` backtab; `\x03` keypad Enter; `\uf708` F5; `\uf739` Clear.
- GPUI key names (`GPM/events.rs:362-412`): `backspace`, `delete` (fn-⌫), `enter` (Return **and** keypad Enter
  both become `enter`, `:367`), `tab` (shift-tab is `shift-tab`, `:374`), `escape`, `up/down/left/right`,
  `pageup`, `pagedown`, `home`, `end`, `f5`.
- **Delivery.** Plain non-printing keys go through the IME first and come back re-dispatched as the original
  keystroke; ⌃ and ⌘ chords go straight to the keymap (`infra.md` §3.3). Every row below must therefore be a GPUI
  `KeyBinding` in the editor context, or nothing happens (an unbound ⌃K does nothing, `infra.md` §3.3.4).

### 5.2 The table

Legend for the "pile-markdown" column:

- a function in `PM/commands/*.rs`;
- **layout**: needs `&dyn Layout` (visual line, vertical, scroll), implemented in pile-editor (D14);
- **missing**: no function yet;
- **not bound**: deliberately left to the system or the host.

Context `"MarkdownEditor"`. Actions are named after the selector (D15).

| Keystroke (GPUI) | Dict key | Selector → action | pile-markdown |
|---|---|---|---|
| `left` | `\uf702` | `moveLeft:` → `MoveLeft` | `move_char_backward` (mod.rs:136) in LTR; visual in RTL is layout (D14, E8) |
| `right` | `\uf703` | `moveRight:` → `MoveRight` | `move_char_forward` (mod.rs:132); RTL is layout |
| `shift-left` | `$\uf702` | `moveLeftAndModifySelection:` | `select_char_backward` (mod.rs:144) |
| `shift-right` | `$\uf703` | `moveRightAndModifySelection:` | `select_char_forward` (mod.rs:140) |
| `up` / `ctrl-p` | `\uf700` / `^p` | `moveUp:` → `MoveUp` | layout (y-scan) |
| `down` / `ctrl-n` | `\uf701` / `^n` | `moveDown:` → `MoveDown` | layout |
| `shift-up` / `ctrl-shift-p` | `$\uf700` / `^P` | `moveUpAndModifySelection:` | layout |
| `shift-down` / `ctrl-shift-n` | `$\uf701` / `^N` | `moveDownAndModifySelection:` | layout |
| `ctrl-b` | `^b` | `moveBackward:` → `MoveBackward` | `move_char_backward` |
| `ctrl-f` | `^f` | `moveForward:` → `MoveForward` | `move_char_forward` |
| `ctrl-shift-b` | `^B` | `moveBackwardAndModifySelection:` | `select_char_backward` |
| `ctrl-shift-f` | `^F` | `moveForwardAndModifySelection:` | `select_char_forward` |
| `alt-left` | `~\uf702` | `moveWordLeft:` | `move_word_backward` (mod.rs:190) |
| `alt-right` | `~\uf703` | `moveWordRight:` | `move_word_forward` (mod.rs:186) |
| `alt-shift-left` | `~$\uf702` | `moveWordLeftAndModifySelection:` | `select_word_backward` (mod.rs:198) |
| `alt-shift-right` | `~$\uf703` | `moveWordRightAndModifySelection:` | `select_word_forward` (mod.rs:194) |
| `ctrl-alt-b` | `~^b` | `moveWordBackward:` | `move_word_backward` |
| `ctrl-alt-f` | `~^f` | `moveWordForward:` | `move_word_forward` |
| `ctrl-alt-shift-b` | `~^B` | `moveWordBackwardAndModifySelection:` | `select_word_backward` |
| `ctrl-alt-shift-f` | `~^F` | `moveWordForwardAndModifySelection:` | `select_word_forward` |
| `alt-up` | `~\uf700` | `[moveBackward:, moveToBeginningOfParagraph:]` | **missing** as one function: compose `move_char_backward` then `move_to_paragraph_start` (mod.rs:212). Conflicts with Typora's ⌥↑ (move row/paragraph), see §5.3 |
| `alt-down` | `~\uf701` | `[moveForward:, moveToEndOfParagraph:]` | **missing**: compose `move_char_forward`, `move_to_paragraph_end` (mod.rs:216) |
| `alt-shift-up` | `~$\uf700` | `moveParagraphBackwardAndModifySelection:` | **missing** (pure: extend the head to the previous paragraph start) |
| `alt-shift-down` | `~$\uf701` | `moveParagraphForwardAndModifySelection:` | **missing** |
| `cmd-left` / `ctrl-left` | `@\uf702` / `^\uf702` | `moveToLeftEndOfLine:` | layout (visual line, `infra.md` §3.2) |
| `cmd-right` / `ctrl-right` | `@\uf703` / `^\uf703` | `moveToRightEndOfLine:` | layout |
| `cmd-shift-left` / `ctrl-shift-left` | `@$\uf702` / `^$\uf702` | `moveToLeftEndOfLineAndModifySelection:` | layout |
| `cmd-shift-right` / `ctrl-shift-right` | `@$\uf703` / `^$\uf703` | `moveToRightEndOfLineAndModifySelection:` | layout |
| `ctrl-a` | `^a` | `moveToBeginningOfParagraph:` | `move_to_paragraph_start` (mod.rs:212) |
| `ctrl-e` | `^e` | `moveToEndOfParagraph:` | `move_to_paragraph_end` (mod.rs:216) |
| `ctrl-shift-a` | `^A` | `moveToBeginningOfParagraphAndModifySelection:` | `select_to_paragraph_start` (mod.rs:220) |
| `ctrl-shift-e` | `^E` | `moveToEndOfParagraphAndModifySelection:` | `select_to_paragraph_end` (mod.rs:224) |
| `cmd-up` | `@\uf700` | `moveToBeginningOfDocument:` | `move_to_document_start` (mod.rs:232) |
| `cmd-down` | `@\uf701` | `moveToEndOfDocument:` | `move_to_document_end` (mod.rs:236) |
| `cmd-shift-up` / `shift-home` | `@$\uf700` / `$\uf729` | `moveToBeginningOfDocumentAndModifySelection:` | `select_to_document_start` (mod.rs:240) |
| `cmd-shift-down` / `shift-end` | `@$\uf701` / `$\uf72b` | `moveToEndOfDocumentAndModifySelection:` | `select_to_document_end` (mod.rs:244) |
| `home` | `\uf729` | `scrollToBeginningOfDocument:` | layout (scroll only; the caret stays, `infra.md` §3.1) |
| `end` | `\uf72b` | `scrollToEndOfDocument:` | layout |
| `pageup` / `ctrl-up` | `\uf72c` / `^\uf700` | `scrollPageUp:` | layout (scroll only) |
| `pagedown` / `ctrl-down` | `\uf72d` / `^\uf701` | `scrollPageDown:` | layout |
| `alt-pageup` | `~\uf72c` | `pageUp:` | layout (moves the caret a page) |
| `alt-pagedown` / `ctrl-v` | `~\uf72d` / `^v` | `pageDown:` | layout |
| `shift-pageup` | `$\uf72c` | `pageUpAndModifySelection:` | layout |
| `shift-pagedown` / `ctrl-shift-v` | `$\uf72d` / `^V` | `pageDownAndModifySelection:` | layout |
| `ctrl-l` | `^l` | `centerSelectionInVisibleArea:` | layout (an autoscroll request, `Center`) |
| `backspace` / `ctrl-h` | `\x7f`, `\x08` / `^h` | `deleteBackward:` | chain: `inline::backspace_pair` (inline.rs:91), then `structure::backspace` (structure.rs:561, which tries `table::backspace_in_cell` first, :567, and falls back to `delete_char_backward`, mod.rs:390) |
| `ctrl-backspace` | `^\x7f` | `deleteBackwardByDecomposingPreviousCharacter:` | `delete_backward_by_decomposing` (mod.rs:442) |
| `delete` / `ctrl-d` | `\uf728` / `^d` | `deleteForward:` | `delete_char_forward` (mod.rs:394) |
| `alt-backspace` / `ctrl-alt-backspace` / `ctrl-alt-h` | `~\x7f` / `~^\x7f` / `~\x08` | `deleteWordBackward:` | `delete_word_backward` (mod.rs:403) |
| `alt-delete` | `~\uf728` | `deleteWordForward:` | `delete_word_forward` (mod.rs:418) |
| `cmd-backspace` | `@\x7f` | `deleteToBeginningOfLine:` | layout (visual line); `delete_to_paragraph_start` (mod.rs:432) is "the pure part" for an unwrapped line |
| `ctrl-k` | `^k` | `deleteToEndOfParagraph:` | `KillRing::kill` (mod.rs:577; the ring lives on the editor) |
| `ctrl-y` | `^y` | `yank:` | `KillRing::yank` (mod.rs:609) |
| `ctrl-t` | `^t` | `transpose:` | `transpose` (mod.rs:507) |
| `ctrl-o` | `^o` | `[insertNewlineIgnoringFieldEditor:, moveBackward:]` | `split_line` (mod.rs:494) |
| `enter` | `\r`, `\n`, `\x03` | `insertNewline:` | `structure::enter` (structure.rs:168; tries `table::enter_in_table` first, :172) |
| `ctrl-enter` | `^\r`, `^\n`, `^\x03` | `insertLineBreak:` | `structure::soft_break` (structure.rs:308) |
| `alt-enter` | `~\r`, `~\n`, `~\x03` | `insertNewlineIgnoringFieldEditor:` | **missing** as a named function: a plain line break with no list continuation = `state.replace_selection(line_break_at(doc, pos))` (state.rs:258, mod.rs:482) |
| `tab` | `\t` | `insertTab:` | `structure::indent` (structure.rs:752; `table::next_cell` first, :756) |
| `shift-tab` | `\x19` | `insertBacktab:` | `structure::outdent` (structure.rs:794; `table::previous_cell` first, :798) |
| `alt-tab` | `~\t` | `insertTabIgnoringFieldEditor:` | **missing** as named: `replace_selection("\t")` (literal tab). ⌥⇥ is usually the app switcher [INFERENCE: only ⌘⇥ is] |
| `ctrl-tab` / `ctrl-shift-tab` | `^\t` / `^\x19` | `selectNextKeyView:` / `selectPreviousKeyView:` | not bound (host focus; Typora uses ⌃⇥ for tabs, `style.md` §8) |
| `escape` / `cmd-.` | `\x1b` / `@.` | `cancelOperation:` | not bound in the editor (Vim and pile's `StopAnswer` own them, §5.3); the host gets the key |
| `f5` / `alt-escape` | `\uf708` / `~\x1b` | `complete:` | not bound (no completion; pile's `[[` list is the host's) |
| `ctrl-'` | `^'` | `insertSingleQuoteIgnoringSubstitution:` | **missing** as named: `replace_selection("'")`, bypassing `type_text`'s auto-pair (inline.rs:46) |
| `ctrl-"` (`ctrl-shift-'`) | `^"` | `insertDoubleQuoteIgnoringSubstitution:` | **missing**: `replace_selection("\"")` |
| `cmd-ctrl-left/right/down` | `@^\uf702/03/01` | `makeBaseWritingDirection{RightToLeft,LeftToRight,Natural}:` | **missing** (E8 bidi) |
| `cmd-ctrl-alt-left/right/down` | `@~^…` | `makeTextWritingDirection…:` | **missing** (E8) |
| `ctrl-/` | `^/` | `insertRightToLeftSlash:` | **missing** (E8) |
| (Clear key) | `\uf739` | `delete:` | not bound: GPUI maps no name for `NSClearLineFunctionKey` (`GPM/events.rs:372-412`) |
| `cmd-space`, `cmd-alt-space`, `cmd-ctrl-space` | `@ `, `@~ `, `@^ ` | `cycleToNextInputScript:`, `cycleToNextInputKeyboardLayout:`, `togglePlatformInputSystem:` | not bound (system) |

That covers all 105 non-`noop:` entries. Each dict key appears in exactly one row, some rows listing several.

**Not in the dict but standard Mac editing** (`NSResponder` menu key equivalents): ⌘A `select_all` (mod.rs:248),
⌘Z `history::undo` (history.rs:404), ⇧⌘Z `redo` (:411), ⌘X/⌘C/⌘V cut/copy/paste through `inline::paste`
(inline.rs:534) and `replace_selection`, ⇧⌘V `paste(…, plain: true)`.

Keymap tests must not treat these as dict rows. They go in a separate `MENU_KEYS` table.

### 5.3 Typora's markdown keys (`research/typora/style.md` §8) and pile-markdown

| Key | Typora command | pile-markdown | Conflict in pile today |
|---|---|---|---|
| `cmd-b` | Strong | `inline::toggle(Format::Strong)` (inline.rs:200, :126-131) | — |
| `cmd-i` | Emphasis | `toggle(Format::Emphasis)` | — |
| `ctrl-\`` | Inline code | `toggle(Format::Code)` | — |
| `ctrl-shift-\`` | Strike | `toggle(Format::Strike)` | — |
| `cmd-u` | Underline | not bound (D24: no underline in CommonMark/GFM) | — |
| `cmd-k` | Hyperlink | `inline::link(state, clipboard)` (inline.rs:513) | — |
| `cmd-1`…`cmd-6` | Heading 1–6 | `inline::set_heading(n)` (inline.rs:375) | — |
| `cmd-0` | Paragraph | `set_heading(0)` | **`cmd-0` = `TextActualSize`** (pile keymap) |
| `cmd-=` / `cmd--` | Heading level bigger/smaller | `inline::change_heading_level(bigger)` (inline.rs:462) | **`cmd-=`, `cmd-+`, `cmd--` = text size** (pile; PLAN E5 parity: "⌘= ⌘- ⌘0") |
| `cmd-]` / `cmd-[` | Indent / outdent list | `structure::indent` / `outdent` | **pile `GoForward` / `GoBack`** |
| `cmd-enter` | Add row below | `table::insert_row_below` (table.rs:213) | **pile `SendQuestion` (editor context) / `OpenInNewWindow`** |
| `cmd-shift-backspace` | Delete row | `table::delete_row` (table.rs:250) | — |
| `ctrl-cmd-up/down` | Move row | `table::move_row(up)` (table.rs:281) | — |
| `ctrl-cmd-left/right` | Move column | `table::move_column(right)` (table.rs:394) | — |
| `alt-up` / `alt-down` | Move row/paragraph | `table::move_row` in a table (D17: "⌥↑/⌥↓ move a row", `hands.md` §4); **AppKit paragraph motion elsewhere** (§5.2) | dict conflict: resolve by context, table first |
| `alt-cmd-t` | Insert table | **missing** | — |
| `alt-cmd-c` / `alt-cmd-q` / `alt-cmd-o` / `alt-cmd-u` / `alt-cmd-x` | Code fence / quote / ordered / unordered / task list | **missing** | — |
| `ctrl-x` | Toggle task status | **missing** (`toggle_task`, §3.3) | — |
| `alt-cmd--` | Horizontal rule | **missing** | — |
| `alt-cmd-b` | Math block | not bound (math out of scope, PLAN Scope) | — |
| `cmd-\` | Clear format | **missing** | — |
| `cmd-d` | Select word | `word_at(main.head, assoc)` wrapped in a select spec | — |
| `cmd-l` | Select line/sentence | `select_line` (mod.rs:283) | **pile `AskAbout`** |
| `cmd-e` | Select styled scope | **missing** | — |
| `alt-cmd-p` | Select block | **missing** | — |
| `cmd-j` | Jump to selection | layout (scroll) | — |
| `shift-enter` | Soft break (`style.md` §8 "In-editor keys") | `structure::soft_break` | — |
| `cmd-shift-v` | Paste plain | `inline::paste(text, plain = true)` | — |
| `cmd-/` | Source mode | host (D18: View → Source Mode) | — |
| `ctrl-cmd-1/2/3` | Sidebar panes | host | pile uses the same keys (`ShowFiles`, `ShowOutline`, `ShowThreads`) |
| pile's own | Highlight colour | `inline::highlight(colour)` (inline.rs:319) | key TBD (host) |

pile's keymap was read from `crates/pile/src/*.rs` `KeyBinding::new` calls. The conflicts above are decisions
for E5, not E3. pile-editor ships Typora's defaults as rebindable actions (D15), and pile's host bindings in a
more specific context win.

### 5.4 Table-test design

1. **Fixture.** Check in `crates/pile-editor/tests/fixtures/StandardKeyBinding.json`, the
   `plutil -convert json` output for macOS 27.0.1. That keeps the test deterministic and runnable on Linux CI.
2. **Decoder.** A function `fn dict_key_to_gpui(&str) -> Option<String>` handles:
   - prefix chars `^ ~ $ @` (and `#` keypad);
   - an uppercase letter after `^` as ⌃⇧;
   - function-key code points mapped to GPUI names (`GPM/events.rs:362-412`);
   - `\x7f` → `backspace`, `\x08` → `ctrl-h` or `alt-…-h` (the dict uses the ⌃H character `\x08` for ⌥⌃H);
   - `\r`/`\n`/`\x03` → `enter`;
   - `\x19` → `shift-tab`.

   It has unit tests per row of §5.1's encoding.
3. **`test_every_dict_binding_is_bound`.** For every non-`noop:` entry:
   - decode the keystroke;
   - look it up with `KeyBinding` matching in context `MarkdownEditor` (GPUI's
     `Keymap::bindings_for_input`; see GpuiElementApi's note for the exact API);
   - assert the bound action's name equals the selector converted to PascalCase without the colon. An array
     selector becomes the concatenation, `MoveBackwardMoveToBeginningOfParagraph`, or an alias listed in a
     `COMPOSED` table.
   - Entries in `NOT_BOUND` (cycleToNextInputScript, togglePlatformInputSystem, cycleToNextInputKeyboardLayout,
     selectNextKeyView, selectPreviousKeyView, complete, cancelOperation, delete) must be **unbound** in the
     editor context, each with a reason string.
4. **`test_no_printable_key_is_bound`.** No editor binding has a single printable key without ⌃/⌘ (D15: "Printable
   keys are never bound", so the IME path keeps working).
5. **`test_every_editor_binding_is_known`.** Every binding in the editor keymap is in the dict, in `MENU_KEYS`,
   or in `TYPORA_KEYS` (§5.3). No stray binding.
6. **`test_action_dispatches_to_command`.** For each action → pile-markdown function pair (not layout), dispatch
   it on a fixed state and assert the transaction equals calling the function directly. That catches wiring
   mistakes such as ⌃A going to the visual line, which is gpui-base's bug (`infra.md` §3.4).
7. **macOS-only `#[cfg(target_os = "macos")] test_fixture_matches_system_dict`.** Run `plutil` on the live file
   and compare with the fixture, so an OS update that changes bindings fails loudly.
8. **AppKit parity flows** (D20) reuse `docs/research/editor-core/probes/appkit/line.swift` and `kill.swift`
   cases:
   - ⌘← → 51, ⌃A → 0, ⌘→ → 73, ⌃E → 93 on the 93-char wrapped paragraph at a 160 pt width;
   - ⌘⌫ removes 2; ⌃K removes 40 and leaves the clipboard alone;
   - ⌃T `a|bc` → `bac`; ⌃O `a|bc` → `a\nbc`, caret at 1 (`infra.md` §3.2).

   These run as headless GPUI flows with a fixed-width fake font.

---

## 6. `EditorStyle` and the host API (D18, item 6)

### 6.1 What pile uses from gpui-base's editor today

Every method found by cross-referencing `GB/input/base/state.rs` public functions against `crates/pile/src`:

| Use | Where | New editor |
|---|---|---|
| Build options: `.language`, `.soft_wrap(true)`, `.wrapping_indent(Markdown)`, `.line_number(false)`, `.folding(false)` | `pad.rs:350-357` | Gone: built into D11 layout (hanging list indent is the block's indent) |
| `.scroll_beyond_last_line(Some(rows))` (12, or `CARD_ROOM` in cards) | `pad.rs:358` | `Config::overscroll: Rows` |
| `.cursor_surrounding_lines(card room)`, "the line you write on stays put" | `pad.rs:359-362` | `Config::scroll_margin` used by autoscroll (Zed's `vertical_scroll_margin`, `zed.md` §5.1) |
| `set_highlighter_factory`, `set_highlighter(language)` | `pad.rs:363-369, 970` | Deleted (pile-markdown parses); a code `Highlighter` provider (D17) |
| `set_editor_style`, `set_cursor_blink`, `set_cursor_width` | `style.rs:219-223`, `pad.rs:2315-2317` | `set_style(EditorStyle)` with `CaretStyle` |
| Caret painted in the paper colour to hide it in Vim Normal mode, with pile's own `paint_block_caret` | `pad.rs:2304-2319, 2672` | `CaretShape::Block` |
| `InputEvent::Change` → save, edit log, `[[` menu | `pad.rs:378-389` | `Changed { changes, origin, version }`; `origin` replaces the `elsewhere_events` counter (`pad.rs:383-384`) |
| `InputEvent::Blur` → flush and save | `pad.rs:390` | **`Blurred` event: not in D18's list, needed** |
| `cx.observe_in(&editor)` comparing `(selected_range, scroll_offset)` | `pad.rs:396-405` | `SelectionChanged` plus **`Scrolled`** (or keep `observe` plus `scroll_anchor()`) |
| `value()` / `text()` (whole `String` copies at `pad.rs:2172`, `highlights.rs:25`, and more) | 27 + 12 sites | `text() -> &Text` (rope; `slice_to_string` when needed) |
| `selected_range()`, `cursor()`, `set_selected_range(range)` | 12 / 17 / 16 sites (`pad.rs`, `pad/*.rs`, `vim.rs`) | `selection() -> &Selection`; `set_selection(Selection, scroll: bool)` |
| `replace(text)`, `insert(text)` (link menu, picker) | `link_menu.rs:286-287`, `picker.rs:103-105` | `dispatch(TransactionSpec)` via `replace_selection` (state.rs:258) |
| `set_value(body)` on file switch | `pad.rs:971` | `set_document(Text, Selection)`: a new `EditorState`, history reset |
| `set_readonly` | `pad.rs:972` | `Config::read_only` (state.rs:65-66) |
| `insert_from_elsewhere`, `delete_from_elsewhere` (agent stream, sync merge) | `pad.rs:1872, 2014-2016` | `apply_external(ChangeSet, Origin::agent() / external())` (transaction.rs:105-120) |
| `begin_undo_group` / `end_undo_group` (Vim Insert session) | `pad.rs:2234` + 3 sites | `history_barrier()` / a group API (D6 "explicit barriers") |
| `scroll_to_offset(head)` (Vim Visual keeps the moving end in view) | `pad.rs:2271` | `scroll_into_view(pos, Autoscroll)` |
| `scroll_offset()` | `pad.rs:398`, `gestures.rs:277` (pull-to-refresh at top) | `scroll_anchor()` plus `at_top()` |
| `visible_row_range()` (Vim page size) | `pad.rs:2171` | `visible_rows() -> usize` |
| `display_row_count()` (card height in rows) | `thread.rs:906` | `content_height()` / row count |
| `visible_byte_range()` | `thread.rs:1042` | `visible_range() -> Range<usize>` |
| `input_bounds()`, `range_to_bounds(&range)` (line ages, thread dots, `[[` list, block caret, image preview) | `pad.rs:647, 2338, 2555-2558, 2687, 2737, 2788`; `thread.rs:1041-1155`; `link_menu.rs:401` | `bounds()`; `bounds_for_range(range) -> Option<Bounds>`, `None` above the laid-out lines (keep the patched semantics, `vendor/README.md` row 9) |
| `create_decorations_collection(marks)` (thread anchors) | `thread.rs:325, 973` | Host decorations: `set_host_marks(RangeSet<HostMark>)`, mapped through changes |
| `on_context_menu(cb)` | `pad.rs:475` | `SecondaryClick { position, pos }` event (PLAN E5 parity table) |
| Actions dispatched into the editor: `Enter`, `IndentInline`, `OutdentInline`, `Undo`, `Redo`, `MoveUp`, `MoveDown`, `Paste` | `pad.rs:22-23, 2071-2098, 2276-2280` | `dispatch(Command)` and the pile-editor actions (§5.2) |
| `focus(window)`, `focus_handle` / `is_focused` | 21 / 14 sites | `impl Focusable` |
| `cx.intercept_keystrokes` for Vim, reading `value` and `selection` | `pad.rs:486, 2139-2181` | Unchanged host side; needs `text()`, `selection()`, `visible_rows()` |
| `input::DisplayTransform` global (private mode) | `vendor/README.md` row 11; `crates/pile/src/private.rs` | D25 private mode in the editor |

### 6.2 `EditorStyle` fields

From D18, plus what pile's `Style::editor()` and `markdown()` feed today (`style.rs:227-330`):

```
pub struct EditorStyle {
    // text
    pub font_family: SharedString, pub code_font_family: SharedString,
    pub body_size: Pixels, pub line_height: f32,                 // pile 1.65 (style.rs:192)
    pub heading_sizes: [Pixels; 6], pub heading_weight: FontWeight,
    pub text: Hsla, pub muted: Hsla, pub background: Hsla,       // ink, muted, paper (style.rs:229-231)
    pub marker: Hsla,                                            // faint (Role::Marker, style.rs:249)
    pub link: Hsla, pub url: Hsla, pub image: Hsla,              // accent, faint, image (style.rs:280-286)
    pub quote_text: Hsla, pub quote_bar: Hsla,
    pub code_text: Hsla, pub code_background: Hsla, pub code_classes: [Hsla; 9], // D17 CodeClass
    pub highlights: [Hsla; 9],                                   // one per pile_markdown::Colour (colour.rs:7-17)
    pub done_task: Hsla,                                         // Role::Done (style.rs:296)
    pub rule: Hsla, pub table_rule: Hsla,
    // selection and caret
    pub selection: Hsla, pub selection_text: Option<Hsla>,       // §1.4
    pub line_break_width: LineBreakWidth,                        // §1.4: Hug(space) | FullRow
    pub caret: CaretStyle,                                       // §2.2
    // geometry
    pub block_spacing: Pixels, pub list_indent: Pixels, pub max_width: Option<Pixels>,
    // modes (D25)
    pub focus_dim: f32,
}
```

pile-editor depends on GPUI only (D18), so the types are `gpui::{Hsla, Pixels, FontWeight, SharedString}`.

### 6.3 Host API surface

```
MarkdownEditor::new(text: Text, config: Arc<Config>, style: EditorStyle, providers: Providers, cx) -> Self
// reads
fn state(&self) -> &EditorState; fn text(&self) -> &Text; fn selection(&self) -> &Selection; fn version(&self) -> u64
fn bounds(&self) -> Bounds<Pixels>; fn bounds_for_range(&self, r: Range<usize>) -> Option<Bounds<Pixels>>
fn visible_range(&self) -> Range<usize>; fn visible_rows(&self) -> usize; fn scroll_anchor(&self) -> ScrollAnchor
// writes
fn dispatch(&mut self, spec: TransactionSpec, cx) -> bool            // commands: dispatch(cmd(state))
fn apply_external(&mut self, changes: ChangeSet, origin: Origin, cx) // never moves the caret or joins user undo (E5.1)
fn set_document(&mut self, text: Text, selection: Selection, cx); fn set_selection(&mut self, s: Selection, scroll: bool, cx)
fn scroll_into_view(&mut self, pos: usize, how: Autoscroll, cx); fn set_style(&mut self, s: EditorStyle, cx)
fn set_config(&mut self, c: Arc<Config>, cx)                         // read_only, overscroll, scroll_margin
fn history_barrier(&mut self)                                        // Vim Insert grouping (pad.rs:2234)
fn set_host_marks(&mut self, marks: RangeSet<HostMark>, cx)          // thread anchors (thread.rs:325)
// events (EventEmitter)
enum EditorEvent { Changed { changes: ChangeSet, origin: Origin, version: u64 }, SelectionChanged,
                   Scrolled, Focused, Blurred, SecondaryClick { position: Point<Pixels>, pos: usize },
                   LinkOpened { url: String } }
// providers
struct Providers { highlighter: Option<Arc<dyn Highlighter>>, images: Option<Arc<dyn ImageSource>>,
                   links: Arc<dyn LinkOpener>, words: Arc<dyn WordBreaker> /* default Uax29, words.rs:33-41 */ }
```

**`Config` vs `pile_markdown::Config`.** The state already carries `words`, `read_only` and
`multiple_selections` (`PM/state.rs:60-75`). The editor's view-level config (`overscroll`, `scroll_margin`, the
size limit above which decorations go, E5 parity "files over 10 MB unstyled") should be a separate `ViewConfig`
rather than more fields on the state's `Config` [INFERENCE: keeps pile-markdown GPUI-free].

### 6.4 Tests

- `changed_event_carries_changes_origin_and_version`: type a character and get one `Changed` with
  `Origin::user(Input::Type)`.
- `apply_external_never_moves_caret_or_joins_undo` (ports `crates/pile/tests/elsewhere.rs` cases): undo after an
  external insert undoes only the user's edit.
- `blur_emits_blurred` (pile saves on it, `pad.rs:390`)
- `secondary_click_emits_position_and_pos` without changing the selection when inside it (gpui-base
  `state.rs:2636-2642`).
- `bounds_for_range_is_none_above_the_view` (ports the gpui-base test named in `vendor/README.md` row 9)
- `set_document_resets_history_and_reveal`
- `read_only_ignores_editing_commands_but_allows_selection` (`state.rs:65-66`)
- `set_style_relayouts_once`: text size change, one layout pass.
- `host_marks_map_through_edits` (thread anchors)

---

## 7. Open decisions surfaced (for Main / Sahil)

1. **Line-break width:** hug text plus a space-width stub (Typora/Chromium, recommended) or full row (CM6/AppKit).
   §1.4.
2. **Blink default for pile-editor:** steady (pile today) with `Blink { on: 650 ms, off: 350 ms }` opt-in from the
   probe. §2.
3. **First-mouse click on an inactive window:** activate only, or also place the caret. §4.2.
4. **Key conflicts with pile's host keymap:** ⌘0/⌘=/⌘- (text size vs headings), ⌘[/⌘] (history vs indent), ⌘L
   (AskAbout vs select line), ⌘↩ (SendQuestion vs add row), ⌥↑/⌥↓ (AppKit paragraph vs Typora move). §5.3.
5. **D18 additions:** `Blurred`, `Scrolled`, `SecondaryClick` events and `set_host_marks`. pile uses each today
   (§6.1).
