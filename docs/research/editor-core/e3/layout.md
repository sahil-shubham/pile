# E3 recipe: conceal map, block layout, height tree, viewport, scroll, vertical motion

Scope: PLAN-editor.md D11, D12, D14 (layout-dependent motion) and E3 items 1, 2, 4. The decisions are already made.
This note turns them into data structures, algorithms with exact APIs, pitfalls and tests. It does not repeat
`cm6-view.md` §2/§4 or `zed.md` §3/§5; it cites them.

Paths:
- `CM6/` = `~/ref/codemirror/view/src/`; `CM6cmd/` = `~/ref/codemirror/commands/`; `CM6test/` = `~/ref/codemirror/view/test/`.
- `Z/` = `~/ref/zed/crates/editor/src/`.
- `G/` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.9/src/`. 0.3.9 is the version
  `Cargo.lock:2807-2808` resolves for gpui-kit 0.7.3.
- `ST/` = `…/gpui-pre-sum-tree-0.3.9/src/`. pile-markdown uses the same crate, `crates/pile-markdown/Cargo.toml:33`.
- `PM/` = `crates/pile-markdown/src/`.

---

## 0. What pile-markdown hands the element (facts the recipe depends on)

| Fact | Source |
|---|---|
| Blocks: `SumTree<TopBlock>` with `len`, `id: BlockId`, `data: Arc<BlockData>`. Summary is `{len, count, defs}`. The `Offset`/`Index` dimensions are **private**. | `PM/syntax/mod.rs:199-293` |
| Public queries: `block_at(pos) -> (index, start, &TopBlock)`, `block(index) -> (start, &TopBlock)`, `blocks()`, `len_blocks()`. | `PM/syntax/mod.rs:540-566` |
| `Reparse { old_blocks: Range<usize>, new_blocks: Range<usize>, window, full }`. **Only the last update's**, through `last_reparse()`. | `PM/syntax/mod.rs:305-314, 578-580` |
| `adopt` (background full parse) reports `old 0..n → new 0..m, full: true` and keeps ids where blocks match. | `PM/syntax/mod.rs:583-600` |
| Ids survive edits *of the block itself*. `assign_ids` first matches by content hash plus kind, then **positionally by same variant** (an edited paragraph keeps its id). So `BlockId` alone is not a layout cache key. | `PM/syntax/mod.rs:424-454` |
| `BlockData.hash` (hash of the block's text) exists but is `pub(crate)`. pile-editor needs it public (add `TopBlock::text_hash()`). | `PM/syntax/mod.rs:191-192` |
| `InlineDecorations::for_block(doc, start, block, reveal)`: entries are `Mark(style)` or `Replace(Option<InlineWidget>)`, relative to the block start. `new` asserts that no entry contains `\n`/`\r` and no `Mark` is empty. | `PM/decoration.rs:80-190` |
| Hides come from three places, and **they can be adjacent** (a link's `](`, URL and `)` hide as separate entries): unrevealed markers; block markers that never show; the container prefix gaps. | `PM/decoration.rs:122-153, 172-187` |
| `split_lines` cuts hides at `\n`, `\r`, `\r\n`, so a hide never contains a terminator. | `PM/decoration.rs:193-219` |
| The only inline widget is `Checkbox { checked }`, a `Replace(Some(..))` over the task marker. The task marker always lies inside `line_prefix`. | `PM/decoration.rs:40-45, 154-158, 433-444` |
| `BlockDecorations::for_block`: one `Line(LineStyle{kind, quote_depth, list_depth})` per line start (lines end at LF, CR or CRLF, `split_cr`), plus an optional `Widget` over the first node. | `PM/decoration.rs:300-334` |
| `line_prefix(block, block_text, at)`: bytes of container syntax at a line start. The caret never stops inside them. | `PM/decoration.rs:408-457` |
| Pure motion already skips the prefix and whole hidden lines (table delimiter row, setext underline: `hidden_line`). | `PM/commands/mod.rs:37-100` |
| `SelRange { anchor, head, assoc: Option<Assoc>, goal_x: Option<Px> }`. `Px(pub f32)`. `Assoc::{Before, After}`. | `PM/selection.rs:11-46`, `PM/change.rs:15-19` |
| No `Layout` trait exists yet. | grep `trait Layout` in `PM/`: none |

---

## 1. ConcealMap (D11)

### 1.1 What to use: GPUI's shaping constraints

- `TextSystem::shape_text(text: SharedString, font_size: Pixels, runs: &[TextRun], wrap_width: Option<Pixels>, line_clamp: Option<usize>) -> Result<SmallVec<[WrappedLine; 1]>>`
  (`G/text_system.rs:750-757`). It splits **only on `'\n'`** (`:842`). A `\r` stays in the shaped text as a glyph.
  `runs` must cover every byte including each `\n`: the closure subtracts 1 from the next run per line
  (`:833-839`) and logs "`TextRun`s do not cover…" otherwise (`:770-773`).
- `TextRun { len, font, color, background_color, underline, strikethrough }` has no size (`G/text_system.rs:1228-1241`).
- `WrappedLine` derefs to `WrappedLineLayout` (`G/text_system/line.rs:443-451`). Its API:
  - `len() -> usize`;
  - `wrap_boundaries() -> &[WrapBoundary{run_ix, glyph_ix}]`;
  - `size(line_height) -> Size`, height = `line_height × (boundaries + 1)` (`G/text_system/line_layout.rs:313-318`);
  - `index_for_position(Point, line_height) -> Result<usize, usize>` and `closest_index_for_position` (`:348-367`);
  - `position_for_index(index, line_height) -> Option<Point>` (`:428-451`);
  - `paint(origin, line_height, TextAlign, Option<Bounds>, window, cx)` (`G/text_system/line.rs:460-488`).
- Zed's fold/inlay layers also need wrapping around a fixed-width element. GPUI exposes
  `LineWrapper::wrap_line(&[LineFragment], wrap_width, IndentAdjustment) -> impl Iterator<Item = Boundary>`, with
  `LineFragment::element(width, len_utf8)` (`G/text_system/line_wrapper.rs:52-56, 682-689`). It is obtained through
  `TextSystem::line_wrapper(font, font_size)` (`G/text_system.rs:545`).

**Recommendation: shape per source line, not per block.** Call `shape_text(display_line, size_of(line.kind), runs, Some(wrap_width), None)` once per source line:
- Each call is one `LineLayoutCache` lookup keyed by text, size, runs and width (`G/text_system/line_layout.rs:602-664`). An edit to one item of a 200-line list reshapes one line.
- Each line gets its kind's font size. This fixes blocks whose lines differ in kind, for example a heading block that owns the blank lines after it (`PM/syntax/mod.rs:5`), where `LineKind::Blank` (`PM/decoration.rs:223-235`) should have body height.
- No `\n` and no `\r` ever reaches the shaper, so the CR and run-coverage problems above disappear.
- D11's "one size per call" still holds.

### 1.2 How the reference code does it

- Zed FoldMap is a sum tree of `Transform { summary{input, output}, placeholder }`. `to_fold_point(inlay, bias)`
  snaps a point inside a fold to its start with `Left` and its end with `Right` (`Z/display_map/fold_map.rs:863-877`).
  `clip_point(fold_point, bias)` does the same in display space (`:1079-1100`). Display→input inside isomorphic text
  is `start.1 + overshoot` (`:131-137`).
- Zed InlayMap (zero-input display text) resolves the "position exactly at an inlay" ambiguity with the inlay's own
  bias plus the requested bias, and walks `prev`/`next` (`Z/display_map/inlay_map.rs:1046-1110`).
- Invariants checked after every sync: input length equals the buffer length, and no two adjacent isomorphic
  transforms (`Z/display_map/fold_map.rs:413-430`; `inlay_map.rs:1335-1347`).
- Zed `to_offset` asserts that a non-zero overshoot never lands inside a placeholder (`fold_map.rs:147-148`).

pile's hides have **empty** output (no placeholder). So pile needs Zed's FoldMap semantics with a zero-width placeholder, and the display→source direction has the InlayMap ambiguity: one display offset maps to every source position across a hidden run.

### 1.3 Data structure

The map is per source line. Blocks are small and lines smaller, so a sorted `SmallVec` with binary search is enough
(D11 says "not a global tree").

```rust
/// One source line of one block, without its terminator. Offsets are line-relative bytes.
pub struct ConcealMap {
    src_len: u32,
    /// Sorted, disjoint, NON-ADJACENT hidden runs (adjacent/overlapping inputs merged).
    hidden: SmallVec<[Range<u32>; 4]>,
    /// display_start[i] = display offset at hidden[i].start = hidden[i].start - Σ_{j<i} len(hidden[j]).
    display_start: SmallVec<[u32; 4]>,
    /// The prefix (line_prefix) length; it is always hidden[0] when non-zero. Kept to apply the
    /// "never stop in the prefix" rule under both biases.
    prefix: u32,
    /// Inline widgets: zero display length, painted at their display offset.
    widgets: SmallVec<[(u32 /*display*/, Range<u32> /*source*/, InlineWidget); 1]>,
}
pub struct DisplayOffset(pub u32);   // I3: its own newtype; never mixed with source offsets
```

Build `ConcealMap::new(line_src: Range<usize> /*block-relative*/, prefix, inline: &InlineDecorations)`:
1. Take `inline.set().between(line.start, line.end)` (`PM/rangeset.rs:106`). Keep `Replace(_)` entries and clamp each
   to the line. Every entry already lies inside one line (`PM/decoration.rs:86`).
2. Sort by `from`, then merge any run whose `from <= last.end`. This joins adjacent runs: `](` + URL + `)`, and the
   prefix plus a hidden `**` straight after it. It mirrors Zed's no-adjacent-isomorphic invariant and its merged
   folds (`fold_map.rs:413-430`; `test_adjacent_folds` `:1915-1996`).
3. For `Replace(Some(w))`, record `(display_start_of(from), from..to, w)` in `widgets` and also treat `from..to` as
   hidden. The checkbox lies inside the prefix (`PM/decoration.rs:442-444`), so it is never a caret stop.
4. Display text = the source line with the hidden runs cut out. Build the `TextRun`s from the `Mark` entries by
   projecting `from`/`to` through `to_display(_, Bias::Right/Left)`. Revealed markers get `InlineStyle::Marker`
   (muted colour, D10).

### 1.4 Algorithms

Let `i = hidden.partition_point(|h| h.end <= s)`.

- `to_display(s, bias) -> DisplayOffset`. If `hidden[i].start < s < hidden[i].end`, first `s = clip(s, bias)`. Then
  `d = s - Σ_{j<i'} len(hidden[j])`, where `i'` counts runs ending at or before `s`. This is O(log n) with
  `display_start`.
- `to_source(d, bias) -> usize`. Find the last run with `display_start[k] <= d`. If `display_start[k] == d`, every
  source position in `hidden[k].start ..= hidden[k].end` maps to `d`: return `hidden[k].start` for `Left` and
  `hidden[k].end` for `Right`. Otherwise `s = d + hidden_len_before`.
  - **Prefix rule:** if `k == 0 && prefix > 0 && hidden[0].start == 0`, return `hidden[0].end` under both biases.
    The caret never stops inside or before the prefix, as `content_start` does (`PM/commands/mod.rs:37-41`).
- `clip(s, bias)`: Zed FoldMap semantics (`Z/display_map/fold_map.rs:1085-1090`). Inside a run, `Left` gives
  `start` (or the prefix end for the prefix run) and `Right` gives `end`. Then clip to a char boundary. Grapheme
  snapping happens in the motion code (D14), not here.
- Which bias to use:

  | Use | Bias |
  |---|---|
  | Caret from `SelRange` | `Assoc::Before → Left`, `After → Right` (CM6 `assoc<0` = belongs to the char before; `PM/change.rs:15-19`) |
  | Selection paint | range start `Right`, range end `Left` (a selection never paints a hidden marker's "width"; Zed's anchoring rule, `zed.md` §3.7) |
  | Hit-test | `Left` if the x fell in the trailing half of the glyph before `d`, `Right` otherwise; carries `assoc` (CM6 `PosAssoc`, `CM6/cursor.ts:182-184`) |

### 1.5 Edge cases (each needs a test)

| Case | Rule |
|---|---|
| Adjacent hidden runs (`[a](url)` with a hidden URL; prefix + `**`) | Merged at build time. One display offset, two source ends. |
| Overlapping hides (the prefix gap loop vs a marker hide) | Merge. `for_block` excludes spans from the gap (`PM/decoration.rs:177-185`), but don't rely on that. |
| Hidden run at line end (`text**` with `**` unrevealed) | `to_display(line_end) = display_len`. `to_source(display_len, Left)` = before `**`, `Right` = line end. Clicks past the row end use the row's `assoc` rule (§5.3). |
| Hidden run at line start, not the prefix (`**b**` at column 0 of a paragraph) | Normal rule: `Left` = 0, `Right` = after `**`. Both touch the span, so it reveals (D10). |
| Whole line hidden by **parse-only** hides (setext underline, table delimiter; `hidden_line`, `PM/commands/mod.rs:44-52`) | The line is **collapsed**: no shaped row, height 0. Its terminator still belongs to the source map (I4 holds because these hides never depend on reveal). |
| Whole line hidden by a **reveal-dependent** hide (e.g. fence lines, `PM/decoration.rs:130-136`) | Must **not** collapse, or the height would depend on the caret and break I4. Keep an empty row of the line's height. [INFERENCE] D9 says the code card handles fence lines; until E6 lands, keep the row. |
| Empty line / empty block | `ConcealMap{src_len:0}`. Shape `""` (GPUI returns `len 0`). Row height = `line_height(kind)`. Caret x = inset. `BlockDecorations` also emits one `Line` for an empty block (`PM/decoration.rs:312-314`). |
| CRLF | The map excludes terminators. The line record stores `term_len ∈ {0,1,2}`. **Position between `\r` and `\n`** is a UTF-8 char boundary (I3 accepts it). Clip it to the line end (`Left`) or the next line start (`Right`). |
| Lone CR | A line terminator (`split_cr`, `PM/decoration.rs:319-334`). Per-line shaping is the only way GPUI handles it, since `shape_text` splits on `\n` only (`G/text_system.rs:842`). |
| Widget with zero source | Not produced today (`TaskMarker` requires `start < end`, `PM/decoration.rs:155`). If one appears: zero-length source and zero display, painted at `d`, no caret stop. Never put it in `hidden`. |
| Multi-byte text next to a hide | `to_source` returns run edges, which are always span boundaries and so char boundaries. Port Zed's `test_inlay_utf8_boundaries` (`inlay_map.rs:2581`). |

### 1.6 Invariants (debug assertions, as Zed's `check_invariants`)

- `src_len == display_len + Σ hidden`.
- Runs are sorted, non-empty and non-adjacent.
- For every source `s`: `to_source(to_display(s, b), b) == clip(s, b)`. This is the round trip Zed's `test_random_folds` checks (`fold_map.rs:2183-2205`).
- For every display `d`: `to_display(to_source(d, b), b) == d`.

---

## 2. BlockLayout and its cache (D11)

### 2.1 Structure

```rust
pub struct BlockLayout {
    pub key: LayoutKey,
    pub lines: Vec<LineLayout>,      // one per source line, in order
    pub height: Pixels,               // Σ line heights + block spacing (D9: no external margins)
}
pub struct LineLayout {
    pub src: Range<usize>,            // block-relative, terminator excluded
    pub term_len: u8,
    pub kind: LineKind,               // from BlockDecorations
    pub conceal: ConcealMap,
    pub shaped: Option<WrappedLine>,  // None = collapsed (§1.5)
    pub line_height: Pixels,          // EditorStyle per LineKind
    pub top: Pixels,                  // relative to block top
    pub inset: Pixels,                // quote/list indentation from LineStyle depths
}
```

Height = Σ `shaped.size(line_height).height` (`G/text_system/line_layout.rs:313-318`) + the kind's paragraph spacing.
Block widgets (table, code card, rule, frontmatter) supply their own height. E6 owns those; E3 lays out code and
tables as styled text.

### 2.2 Cache key and what invalidates it

A key of `(BlockId, content hash, width, reveal key, style epoch)` (D11) needs care:

| Input | Why it can change while the others don't | Key component |
|---|---|---|
| Block text | An id survives edits (`assign_ids` positional fallback, `PM/syntax/mod.rs:443-454`). | `text_hash` (make `BlockData.hash` public) |
| Spans/kind without a text change | A reference definition added in *another* block turns `[foo]` into a link. A blank-line edit changes `List{tight}`. | `InlineDecorations` + `BlockDecorations` themselves (`PartialEq` is derived, `PM/decoration.rs:77, 291`). Store them in the entry and compare: O(entries), far cheaper than shaping. |
| Reveal | The caret moves into or out of a span in this block. | Covered by comparing `InlineDecorations` (reveal only produces inline decorations, I4) |
| Wrap width | Window resize, sidebar. | `wrap_width` (bit-exact `f32`) |
| Style | Theme, font size, zoom, font load, scale factor. | `style_epoch: u64`, bumped by the host. GPUI clears its own frame caches on font generation (`clear_if_font_generation_changed`, `G/text_system/line_layout.rs:612`), but our entries keep `Arc<WrappedLineLayout>`, so the epoch must bump too. |

Comparing the decorations themselves avoids hashing collisions and the ABA problem of `Arc` pointers.

- Entries live in `HashMap<BlockId, BlockLayout>`. Evict ids not seen in N frames, and ids absent after a reparse.
- The cache keeps `Arc` layouts alive past GPUI's two-frame cache (`G/text_system/line_layout.rs:586-592`, `zed.md` §5.1).
- **Synchronous re-layout** of the edited block before input handlers or bounds queries read it (D11).
  - Implementation: `fn ensure_laid_out(&mut self, index, window)`, called by `EntityInputHandler::bounds_for_range`, the `Layout` impl and the prepaint loop.
  - `window.text_system()` is reachable from the handler's `&mut Window` [INFERENCE: same `Window` the element sees].

---

## 3. Height tree (D12)

### 3.1 CM6 oracle (what to port)

- Oracle fields: `lineHeight, charWidth, textHeight, lineLength, heightSamples` (`CM6/heightmap.ts:12-18`).
- `heightForLine(len)` = `1 + ceil((len − lineLength)/max(1, lineLength − 5))` rows (`:29-33`).
- Text-line estimate: `max(widgetHeight, heightForLine(length − collapsed)) + breaks·lineHeight` (`:333-334`).
- **Edited line keeps its old height** if it is still one node within 10 chars of the old length (`HeightMapText.replace`, `:315-326`). It is then only replaced by the next measurement.
- `heightChangeFlag` is set only on `|Δ| > 1e-3` (`:144, 165-170`).
- **Refresh:** a new distinct line height (0.1 px buckets, `:41-53`) or a change in `lineHeight`, wrapping or `charWidth` (`:55-74`) rebuilds the whole map from estimates (`CM6/viewstate.ts:336-357`). Width changes > `charWidth` trigger a remeasure (`:337`).

### 3.2 pile's tree

```rust
#[derive(Clone)]
struct BlockHeight { id: BlockId, px: f64, state: HeightState }   // Estimated | Measured | Stale
#[derive(Clone, Default)]
struct HeightSummary { count: usize, height: f64, unmeasured: usize }
// Dimensions: Index(usize) by count, Y(f64) by height (wrap in an Ord newtype, e.g. total_cmp; NaN impossible by construction).
```

- **Index-aligned with `Syntax`** (same count, same order). Byte offsets stay in `Syntax`; don't duplicate `len`.
  The private `Offset`/`Index` dimensions of `Syntax` don't matter, because `Syntax::block_at(pos)` already returns the
  index (`PM/syntax/mod.rs:549-558`).
- `f64` for y, as Zed's `ScrollOffset = f64` (`Z/scroll.rs:32-33`). An f32 sum loses sub-pixel precision past ~1e6 px [INFERENCE].
- `unmeasured` lets a `filter` cursor find blocks needing layout (`ST/sum_tree.rs:609`, used the same way in
  `PM/syntax/mod.rs:606`).

Queries (all `ST/cursor.rs:408-447` cursors over `Dimensions<Index, Y>`):

| Query | Implementation |
|---|---|
| `top(index) -> f64` | `seek(&Index(i), Bias::Right)`; `start().1` |
| `block_at_y(y) -> (index, top, height)` | `seek(&Y(y), Bias::Right)`; if `item()` is `None`, `prev()` (as `Syntax::block_at`, `PM/syntax/mod.rs:550-555`). Zero-height blocks (collapsed): seeking `Right` skips them; vertical motion must never land on one (§5). |
| `total() -> f64` | `summary().height` |
| `y_of(pos)` | `syntax.block_at(pos).0` → `top(index)` + intra-block y from the `BlockLayout` if laid out, else a linear estimate |

### 3.3 Updates

On every `Syntax` change, read `syntax.last_reparse()`:
```
let mut c = tree.cursor::<Index>(());
let mut new = c.slice(&Index(old_blocks.start), Bias::Right);
let removed: SmallVec<_> = (old_blocks.len()) items via c.next();   // keep for id reuse
for i in new_blocks { let (_, b) = syntax.block(i);
    let h = removed.iter().find(|r| r.id == b.id())
        .map(|r| BlockHeight{ px: r.px, state: if r.state==Measured {Stale} else {r.state}, id: b.id() })  // CM6 replace rule
        .unwrap_or_else(|| BlockHeight{ px: oracle.estimate(b), state: Estimated, id: b.id() });
    new.push(h, ()); }
new.append(c.suffix(), ());
```
- `Stale` keeps its pixels until the block is next laid out. That is the CM6 `HeightMapText.replace` rule at block
  granularity (`cm6-view.md` §2.6 item 5). Without it, every keystroke flashes the height to the estimate.
- **`full: true`** (incl. `adopt`): rebuild every block, looking old heights up by id (`HashMap<BlockId, BlockHeight>`).
- **Pitfall: `last_reparse` is one update only.** Apply it inside the same code path that installs each new
  `Syntax`, not once per frame. Two transactions between frames would otherwise skip one reparse. Debug-assert
  `tree.summary().count == syntax.len_blocks()` and per-index id equality on the touched range (Zed's
  `check_invariants` pattern, `Z/display_map/fold_map.rs:413-420`).
- **Measured:** after laying out block `i`, `tree.update(i, px)` (cursor slice/push/append, or `SumTree::edit` keyed
  by index if made `KeyedItem`). Return whether `|Δ| > 0.5 px` [INFERENCE: device-pixel threshold; CM6 uses 1e-3 for
  its flag and >1 px for scroll correction, `CM6/editorview.ts:490`].

### 3.4 Oracle

```
estimate(block) = Σ_lines rows(line) · line_height(kind) + spacing(kind)       (+ widget estimate for widget blocks)
rows(line) = max(1, ceil(visible_chars(line) · char_width(kind) / wrap_width))
visible_chars = chars(line) − line_prefix − bytes of always-hidden markers   (parse only, I4)
```
- `char_width(kind)`: the advance of a representative glyph for the kind's font, measured once per style epoch.
- Refresh triggers: `style_epoch`, or a wrap-width change > `char_width(body)` (CM6 `viewstate.ts:337`).
  - On refresh, re-estimate every `Estimated` entry and turn `Measured` into `Stale` (keep its pixels).
  - CM6 throws measurements away on refresh (`viewstate.ts:353-356`). Keeping them is better here because the anchor (§4.2) then lands closer.

---

## 4. Viewport, scroll anchor, autoscroll, the bounded loop (D12)

### 4.1 Viewport with hysteresis and endpoint blocks

The constants are `VP.Margin = 1000`, `MinCoverMargin = 10`, `MaxCoverMargin = 250` (`CM6/viewstate.ts:53-56`).

- **`get_viewport(bias)`** (`CM6/viewstate.ts:391-417`):
  - `margin_top = 0.5 − clamp(bias/1000/2, ±0.5)`.
  - The viewport covers the blocks at y `top − margin_top·1000` .. `bottom + (1−margin_top)·1000`.
  - `bias` = the scroll delta since the last frame, when both edges moved the same way (`:347-348`).
  - With a scroll target outside the viewport, re-centre the viewport on the target first (`:400-415`).
- **`is_appropriate(vp, bias)`** (`:427-436`): it must cover `visible_top − max(10, min(−bias, 250))` and
  `visible_bottom + max(10, min(bias, 250))`, and must not extend past `±2·Margin`. Recompute only when this fails,
  or when a scroll target is outside it (`:361-368`).
- **Edit mapping:** after a change, map the viewport through the change (`:419-423`) with
  `Syntax::block_at(changes.map_pos(from, Before))`, then check appropriateness (`:245-248`).
- **Endpoint blocks** (`:194-205`): for `main.anchor` and `main.head`, if the block isn't in the viewport, add it as
  an extra single-block viewport. These blocks are laid out (not painted unless visible), so the caret,
  `bounds_for_range` and AccessKit have real geometry.
  - **Pitfall:** they must stay laid out even when the main viewport moves away mid-drag.

```rust
struct Viewport { main: Range<usize> /*block indices*/, extra: SmallVec<[usize; 2]> }
```

### 4.2 Scroll anchor and correction

```rust
struct ScrollAnchor { block: BlockId, pos: usize /*block start, mapped through changes*/, offset: f64 }
enum ScrollState { Anchored(ScrollAnchor), Bottom }   // Bottom: CM6 editorview.ts:434-436
```

- **Resolve:** `index = syntax.block_at(pos).0`.
  - If the id at that index ≠ `block`, the block was replaced. Keep `pos` and the offset and clamp the offset to the new block's height [INFERENCE].
  - Then `scroll_top = top(index) + offset`, clamped to `[0, max(0, total − viewport_h)]`.
  - **Do not store `BlockId` alone.** An id → index lookup would need a second index. Mapping `pos` through
    `ChangeSet` with `Assoc::Before` is CM6's `changes.mapPos(from, -1)` (`CM6/viewstate.ts:237-238`). The id is a
    check, not a key.
- **Edit:** map `pos`. The offset is unchanged. This is Zed's `anchor.to_display_point(..).row() + offset`
  (`Z/scroll.rs:48-57`).
- **User scroll by `dy`:** `y = resolve() + dy`, then re-anchor at `block_at_y(y + 8)`, as CM6 `scrollAnchorAt`
  does (`CM6/viewstate.ts:602-605`), with `offset = y − top`. If at the bottom, use `Bottom`. Any user scroll
  "drops" the old anchor (`CM6/editorview.ts:428`).
- **Correction** is implicit in this representation: after measured heights land, the next resolve of the same
  anchor gives the corrected pixel y.
  - CM6's gate ("only when focused or within 100 ms of a wheel", `CM6/editorview.ts:490-492`) has a first disjunct,
    `scroll == this.scrollDOM`, which is true when the editor owns its scroller.
  - pile-editor owns its scroll, so the gate is always satisfied. It only matters if pile-editor is embedded in an
    outer scroller (auto-height mode) [INFERENCE].
  - D12 keeps the gate. Implement it as "re-anchor from pixels instead of keeping the anchor" when it is not satisfied.
- **Above-viewport measurement:** layout of blocks above the anchor changes `top(index)`, but the anchor resolves
  against the same block, so the view doesn't jump. This is CM6's "stabilizes the scroll position" test (§6.1).

### 4.3 Autoscroll requests (data, resolved in prepaint)

Zed:
- `request_autoscroll` only stores the request and calls `cx.notify()` (`Z/scroll/autoscroll.rs:493-496`).
- Prepaint takes it and calls `autoscroll_vertically(bounds, line_height, max_scroll_top, request)`, then
  re-snapshots if it scrolled (`Z/element.rs:8656-8683`).
- Strategies: `Fit, Newest, Center, Focused, Top, Bottom, TopRelative, BottomRelative`
  (`Z/scroll/autoscroll.rs:100-110`).
- `Fit` scrolls only if exactly one edge is out (`needs_scroll_up ^ needs_scroll_down`, `:249-262`).
- Margins are capped at half the free space (`fit_autoscroll_margins`, `:302-320`).

pile:
```rust
pub enum AutoscrollStrategy { Fit, Center, Top }
pub struct AutoscrollRequest { target: AutoscrollTarget /*Head | Range(Range<usize>)*/, strategy: AutoscrollStrategy }
```
- `TransactionSpec::scrolled()` (already used by motion, `PM/commands/mod.rs:114`) sets
  `editor.pending_autoscroll = Some(Fit(head))`.
- In prepaint:
  1. The target block is an endpoint, so it is laid out.
  2. `rect = coords_at(head, assoc)` in document y.
  3. `margin = min(140, (viewport_h − rect.h)/2)` (Typora 140 px, D12; cap from Zed `:319-320`).
  4. Apply `Fit`.
  5. Set the anchor via `block_at_y(new_top + 8)`.
- **Pitfall (Zed fixed it):** keep the request across a re-layout pass. Zed hands `autoscroll_request` back into
  `resize_blocks` before recursing (`Z/element.rs:9257-9266`). Clear it only when the loop converges.
- **Pitfall:** the target block's measured height can differ from its estimate (target far away). Resolve the target
  y *after* laying out the target and the blocks around it, inside the loop.

### 4.4 The bounded layout loop (prepaint)

```
const MAX_PASSES: usize = 4;   // CM6 gives up after 6 passes (editorview.ts:446-450); Zed recurses with a depth limit (element.rs:9257-9279)
for pass in 0.. {
    let scroll_top = anchor.resolve(&syntax, &heights);
    if pending_autoscroll { apply (4.3) → may change anchor }
    if !viewport.is_appropriate(scroll_top, bias) { viewport = get_viewport(...) }
    let mut moved = false;
    for i in viewport.main ∪ viewport.extra {
        let l = cache.ensure(i, window);                    // §2; cache hit = no shaping
        moved |= heights.set_measured(i, l.height);         // |Δ| > ε
    }
    let converged = !moved && pending_autoscroll.is_none() && anchor.resolve(..) == scroll_top;
    if converged { break }
    if pass + 1 == MAX_PASSES { debug_panic!("viewport failed to stabilize"); break }   // CM6 message
}
```

- Each pass is cheap after the first: heights only move for newly laid-out blocks, and the cache answers the rest.
- Don't call `cx.notify()` from inside the loop.

---

## 5. `Layout` trait: vertical motion and visual line boundaries (D14)

### 5.1 Trait (pile-markdown side)

The trait takes `&self`, so on-demand layout lives behind interior mutability in the implementer. The
"laid out synchronously before handlers read it" rule (D11) covers the head's block.

```rust
pub trait Layout {
    /// Caret rectangle in document coordinates; None if the block isn't laid out.
    fn coords_at(&self, pos: usize, assoc: Assoc) -> Option<Rect>;
    /// Hit test. `scan` = Some(dir) for vertical motion: skip widget blocks, padding, collapsed rows.
    /// Outside the laid-out region, falls back to the height tree (imprecise).
    fn pos_at(&self, p: Point, scan: Option<Dir>) -> (usize, Assoc);
    /// Half the text height used as the scan step.
    fn scan_step(&self) -> f32;
    fn content_bounds(&self) -> (f32 /*left*/, f32 /*right*/);
    fn doc_height(&self) -> f32;
}
pub fn move_vertically(state: &EditorState, layout: &dyn Layout, forward: bool, extend: bool, distance: Option<f32>) -> Option<TransactionSpec>;
pub fn move_to_line_boundary(state: &EditorState, layout: &dyn Layout, forward: bool, extend: bool) -> Option<TransactionSpec>;
```
pile-markdown exports `Px` already (`PM/lib.rs:33`). Point and Rect would be new pile-markdown types in `Px`, with
no GPUI dependency.

### 5.2 Vertical y-scan (port of `CM6/cursor.ts:112-138`)

1. If `head` is at the document end (forward) or start (backward), return it unchanged (`:114`).
2. Compute the start position:
   - `start = coords_at(head, assoc.or(if forward {After} else {Before}))` (`:117`, assoc defaulting).
   - `goal = sel.goal_x.unwrap_or(start.left − content_left)` (`:120`).
   - `startY = forward ? start.bottom : start.top` (`:121`).
   - If not laid out, use the height-tree block plus `char_width·column` (`:122-126`).
3. Scan: for `scan = 0, step, 2·step…`:
   - `y = startY + (dist + scan)·dir`, with `dist` = `distance` or `step` (page motion passes the viewport height, `:128`).
   - If `y` is past the document edge, return `pos_at` **without** a goal (`:132-133`; tests "clears goal column when hitting the end of doc").
   - Otherwise `(pos, assoc) = pos_at((content_left + goal, y), Some(dir))`.
   - If `coords_at(pos)` is `None`, or its midline has passed `startY` in the scan direction, return
     `cursor(pos, assoc).with_goal_x(goal)` (`:134-136`).
4. `pos_at` with a scan direction (`CM6/cursor.ts:192-205`):
   - If the block at `y` is a widget block with no caret stops (rule, image) or `y` lies in padding above or below
     the rows, jump to `block.bottom + step` (or `top − step`) and repeat.
   - Collapsed rows have zero height and cannot be hit.
5. `pos_at` inside a laid-out block:
   - Find the line by `top`. `row = (y − line.top) / line_height`.
   - `idx = shaped.closest_index_for_position(point(x − inset, row·line_height), line_height)` (`G/text_system/line_layout.rs:361-367`).
   - Snap `idx` to a grapheme boundary of the display text. GPUI returns *glyph* indices
     (`closest_index_for_x`, `G/text_system/line_layout.rs:78-106`), which split clusters under ligatures and
     combining marks.
   - `assoc`: `After` if `idx` equals the start index of row `row > 0` (it belongs to the row it starts),
     otherwise `Before`.
   - `src = conceal.to_source(idx, assoc→bias)`.
6. Outside the laid-out region (imprecise, `CM6/cursor.ts:38-47, 206-213`): estimate the column as
   `x / char_width(kind)` plus `row · chars_per_row`, then snap with `clip`. D14 accepts this. It is reached only by
   page motions, because one-row motion stays within the 1000 px over-render.
7. Selection extension uses the same scan for the head and keeps the anchor and goal (`CM6cmd` `selectLineDown` tests).

Variable step: CM6 uses one global `textHeight/2` (`:128`). pile mixes sizes, so use **half the smallest line
height in the style**. A larger step can jump over a small-text row between two headings [INFERENCE].

### 5.3 Wrap-point caret (affinity)

- `WrappedLineLayout::position_for_index` maps a wrap-boundary index to the **end of the previous row**.
  - Its loop continues while `index > line_end_ix` and returns on `==` (`G/text_system/line_layout.rs:428-451`).
  - So `coords_at(boundary, After)` must compute row + 1 at x = 0 itself.
- `_index_for_position` returns `Err(wrapped_line_end_index)` past a row's end (`:409-422`). That index is the next
  row's start, so it must come back with `Assoc::Before`.
- These are CM6's `assoc` rules (`cm6-view.md` §4.1, `CM6/cursor.ts:65-77`; `viewstate.ts:167-175`).

### 5.4 Visual line boundaries (port of `CM6/cursor.ts:65-77`)

```
rect = coords_at(head, assoc.unwrap_or(Before))   // CM6 uses head-1 when assoc<0 at a wrap point (:68)
(pos, _) = pos_at((forward ? content_right − 1 : content_left + 1, rect.mid_y), None)
return cursor(pos, forward ? Before : After)     // (:74)
```
- At a row start, `to_source(d, Right)` applies the prefix rule, so ⌘← lands on `content_start` and never inside the
  prefix (consistent with `PM/commands/mod.rs:37-41`).
- Unwrapped fallback: the source line's `content_start` or end (`:76`).
- ⌘← and ⌘→ clear `goal_x`, because they build a fresh `SelRange`.

### 5.5 goal_x

- Store it in `SelRange.goal_x: Option<Px>`, measured from the content left edge (`CM6/cursor.ts:120, 127`).
  Because the reference is not the line inset, x survives moving from a nested list item into a paragraph.
- Set it on the first vertical move. It persists across vertical moves, including through short or empty lines
  (Zed returns `HorizontalPosition(goal_x)` even when clipped, `Z/movement.rs:151-154`).
- Every other command clears it, because commands construct `SelRange::cursor` or `range` without a goal
  (`PM/selection.rs:28, 38`).
- It is cleared at the document edges (§5.2 step 3).

---

## 6. Tests to write (ported where a reference exists)

Headless GPUI: use pile's harness (`TestAppContext` plus a real `TextSystem`). Pixel assertions use tolerances, not
exact values.

### 6.1 CM6

| Port | Source | Checks | pile adaptation |
|---|---|---|---|
| `materializes lines for measured heights` | `CM6test/test-heightmap.ts:134-140` | Measurements replace estimates; total = Σ | Set measured for blocks 1..3, assert `total()` and the states |
| `doesn't set the heightChanged flag for small within-line replacements` | `:142-150` | Keep the old height on a small edit | Edit inside a measured block: state `Stale`, same px, `set_measured` with an equal value returns `moved=false` |
| `can handle inserting a line break` / `in the middle of a line` / `properly shrinks gaps when partially replaced` | `:185-215` | Splice correctness | Reparse that splits one paragraph into two: `count == len_blocks`, ids aligned, the untouched suffix keeps measured px |
| `finds blocks in a gap` / `finds lines in lines` | `:216-302` | `blockAt(height)` / `lineAt(pos)` | `block_at_y` on exact boundaries (Bias::Right → next block), past the end → last, zero-height blocks skipped |
| `only draws visible content` | `CM6test/webtest-draw.ts:95-108` | Viewport ≪ doc | 1,000-block doc, scroll to 3000 px: laid-out set ⊂ visible ± 1000 px |
| `keeps a drawn area around selection ends` | `:142-150` | Endpoint viewports | Selection 0..end with a mid scroll: blocks of the anchor and head are laid out |
| `scrolls the selection into view when asked` / `can scroll ranges into view` | `:110-140` | Autoscroll | `TransactionSpec::scrolled()` to block 250, then the caret rect ⊂ viewport (with the 140 px margin) |
| `stabilizes the scroll position in the middle` | `:245-251` | Anchor correction | Big blocks estimated small above the anchor; after layout, `|top(anchor) − scroll_top| < 2` |
| `stabilizes the scroll position at the end` | `:253-259` | `Bottom` state | Scroll to max, measure, still at `total − h` |
| `doesn't overcompensate scroll position for poorly estimated height` | `:261-285` | No double correction | Autoscroll to a block after an under-estimated widget, then a selection-only change: scroll_top is unchanged |
| `updates height info when a widget changes size` | `:329-346` | Re-measure | Change a widget's height: the height tree updates and blocks below shift |
| `cursorLineDown`/`Up`: `can move to the next line`, `to a shorter line`, `goes to the end on last line`, `keeps a colum pos across a shorter line`, `can move in a wrapped line`, `skips block widgets`, `skips multiple block widgets`, `can escape lines with padding`, `can move in a wrapped line with large line height`, `keeps assoc when moving through wrapped text` | `CM6cmd/test/webtest-commands.ts:108-240` | The y-scan | Same `|`-marked strings in markdown. Add **heading ↔ paragraph** (different sizes), list item ↔ quote, a rule widget between paragraphs |
| `isn't affected by folded lines` | `:130-135` | Hidden ranges | Replace with a hidden `**`/link URL in the middle row: the column lands by x, not by bytes |
| `selectLineDown`: `keeps the horizontal position`, `moves to the end of doc…`, `clears goal column when hitting the end of doc`, `preserves assoc in wrapped text` | `:244-290` | Extension + goal | Same |
| `returns the proper position for coordinates past the end of a wrapped line`; `returns positions for wrap points`; `can handle positions between non-uniform lines` | `CM6test/webtest-coords.ts:68, 308, 248` | `pos_at` and `coords_at` | `pos_at` past the row end → `Assoc::Before`; `coords_at(boundary, After)` → next row x=0; heading/paragraph gap → nearest |

### 6.2 Zed

| Port | Source | Checks | pile adaptation |
|---|---|---|---|
| `test_basic_folds`, `test_adjacent_folds`, `test_overlapping_folds` | `Z/display_map/fold_map.rs:1836, 1915-1996, 1999-2013` | Display text with adjacent and overlapping hides | `ConcealMap` from hand-made hides: `"abcde"+hide+"ijkl"`; adjacent runs merge; overlapping runs union |
| `test_random_folds` | `:2074-2260` | Round trips, clip, line lengths vs expected text | proptest: random line + random hides → display text equals naive cut; §1.6 round trips for all `s`/`d` and both biases |
| `test_inlay_utf8_boundaries`, `test_inlay_utf8_boundary_panic_fix` | `Z/display_map/inlay_map.rs:2519, 2581` | Multi-byte edges | Hides next to `é`, `✋`, `🍐`, CJK; never a non-char-boundary result |
| `test_clip_point` | `Z/display_map.rs:4270-4317` | Clip Left/Right inside a multi-byte char | `clip` inside a hidden run and inside a char, both biases |
| `test_clip_at_line_ends` | `:4320-4336` | End-of-line clipping | CRLF middle → line end (Left) / next line start (Right) |
| `test_move_cursor_different_line_lengths` | `Z/editor_tests.rs:2536` | Goal x across short lines | Paragraph, short line, long line; ↓↓ keeps x |
| `test_beginning_end_of_line`, `test_beginning_end_of_line_ignore_soft_wrap` | `Z/editor_tests.rs:2584, 2855` | Visual vs logical line boundaries | ⌘→ in a wrapped paragraph stops at the row end with `Before`; ⌃E (logical, pile-markdown) at the source line end |
| `test_prev_next_word_bounds_with_soft_wrap` | `:3158` | Motion across wrap points | Word motion that crosses a wrap keeps the right assoc row |
| `test_autoscroll`, `test_autoscroll_high_margin_keeps_cursor_centered` | `:3682, 3783` | Fit, margin cap | 140 px margin, viewport shorter than 2×140 → margin capped at half the free space |
| `test_scroll_page_up_page_down` | `:3499` | Page motion | `move_vertically(distance = viewport_h)` plus scroll by the same, landing on estimate-only blocks |

### 6.3 pile-only

- **Edit above the viewport doesn't move visible text:** type a paragraph at block 0 while scrolled to block 300.
  The caret block's screen y is unchanged (D20 "scroll-anchor stability").
- **Reveal reflow doesn't move other blocks:**
  - Caret into `**bold**` in a wrapping line changes that block's rows only. Blocks above keep their y.
  - The line height of every line is unchanged (I4).
- **Collapsed setext underline:** `Title\n===\n` gives a block height of one heading row, and ↓ from the title skips the underline (consistent with `hidden_line`).
- **Cache:**
  - A caret move inside block A doesn't relayout block B (count shape calls through a wrapper).
  - Adding `[foo]: /url` in another block relayouts the block containing `[foo]`.
- **Reparse accumulation:** two transactions applied before one frame give a height tree that is still aligned (`count`, ids).
- **Bounded loop:** a doc where every estimate is 10× off converges in ≤ `MAX_PASSES` with no debug panic.
- **CR-only and CRLF documents:** layout, motion and hit-test never put a caret between `\r` and `\n`.

---

## 7. Pitfalls summary

1. `shape_text` splits on `\n` only and needs runs that cover the `\n` bytes (`G/text_system.rs:770-773, 833-842`). Shape per source line instead.
2. `position_for_index` places a wrap-boundary index on the previous row (`G/text_system/line_layout.rs:428-451`). Affinity must be applied by pile.
3. GPUI hit-testing returns glyph indices, not grapheme boundaries (`G/text_system/line_layout.rs:78-106`). Snap.
4. `BlockId` is stable across edits of the block itself (`PM/syntax/mod.rs:443-454`). The cache key needs text and decorations.
5. `Syntax::last_reparse` holds only the last update. Apply it per update, not per frame.
6. Height and the collapsed-row decision may read only parse-derived hides (I4). Reveal-dependent hides never collapse a row.
7. Keep the autoscroll request through re-layout passes (`Z/element.rs:9262`).
8. Stale geometry: the edited block must be re-laid out before `bounds_for_range` or `Layout` reads it (D11; `block-editor/gpui.md` §2.3).
