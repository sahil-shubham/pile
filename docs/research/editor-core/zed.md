# Zed editor internals: evidence for pile-markdown / pile-editor

> Evidence for `docs/PLAN-editor.md` (2026-10-10). Clones are under `~/ref/` at the commits listed below.
> `/tmp/editor-plan/…` paths were scratch: the benchmark and AppKit probe sources are kept in `probes/` here.

Clone: `~/ref/zed` at **f16f9652ec57bf806e65b2a0d51bb92a63644914** (2026-10-09). Sparse paths: `crates/{rope,sum_tree,text,editor,multi_buffer,gpui,gpui_macos,language}` and `assets/keymaps`.
All `crates/...:N` citations below refer to that commit. GPUI-on-macOS citations use the **published crate pile actually builds against**: `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-macos-0.3.8/src/window.rs` (shortened to `gpui-pre-macos/window.rs:N`) and `gpui-pre-0.3.8/src/...` (shortened to `gpui-pre/...`).

## 0. Licences (read from each `Cargo.toml` `license =` line and the LICENSE file in the crate dir)

| crate | licence | what that means for pile (MIT OR Apache-2.0) |
|---|---|---|
| `sum_tree` | Apache-2.0 (`crates/sum_tree/LICENSE-APACHE`) | Can be used. It is already published as **`gpui-pre-sum-tree` 0.3.8** (Apache-2.0, "snapshot of zed@279fe07"). `diff -rq` of its `src/` against `crates/sum_tree/src` at f16f965 shows **no differences**. gpui-kit depends on it too (docs/research/editor-crates.md:34). |
| `gpui`, `gpui_macos` | Apache-2.0 | Already our runtime (gpui-pre). |
| `rope` | **GPL-3.0-or-later** | Ideas only. |
| `text` | **GPL-3.0-or-later** | Ideas only. |
| `editor`, `multi_buffer`, `language` | **GPL-3.0-or-later** | Ideas only. |

So the one thing we can actually depend on is the B+tree (`gpui-pre-sum-tree`). Everything else in this note is design evidence, not code to copy.

---

## 1. rope + sum_tree

### 1.1 How Zed does it
**SumTree.** `pub struct SumTree<T: Item>(Arc<Node<T>>)` (`crates/sum_tree/src/sum_tree.rs:213`). It is a B+ tree; "the maximum number of items per node is `TREE_BASE * 2`" (:206-211). `TREE_BASE` is 6, or 2 under `cfg(test)` so tests hit splits and merges (:15-18). Nodes (:1269-1280):
```rust
pub enum Node<T: Item> {
    Internal { height: u8, summary: T::Summary,
               child_summaries: ArrayVec<T::Summary, {2*TREE_BASE}, u8>, child_trees: ... },
    Leaf { summary: T::Summary, items: ArrayVec<T, {2*TREE_BASE}, u8>,
           item_summaries: ArrayVec<T::Summary, {2*TREE_BASE}, u8> },
}
```
- **Cloning is O(1).** Clone is an `Arc` bump. Every mutation path goes through `Arc::make_mut(&mut self.0)` (:647, :691, :801), so only the spine from root to the edited leaf is copied. Untouched subtrees stay shared between old and new snapshots. That is why `BufferSnapshot: Clone` (`crates/text/src/text.rs:112`) is cheap and why snapshots go freely to background threads (wrap map, §3.5).
- **Traits** (sum_tree.rs:34-130):
  - `Item { type Summary; fn summary(&self, cx) }`.
  - `Summary { type Context<'a>: Copy; zero; add_summary }`, a monoid.
  - `Dimension<'a, S> { zero; add_summary(&mut self, &'a S, cx) }`. A dimension is any value you can accumulate from summaries.
  - `SeekTarget<'a, S, D> { fn cmp(&self, &D, cx) -> Ordering }`. It has a blanket impl for any `D: Dimension + Ord` (:126-130).
  - `Dimensions<D1, D2, D3=()>` (:139) is a tuple dimension. It seeks by the first component and reports the others too (:162-164).
- **Cursor.** `seek(&target, Bias)` / `seek_forward` / `slice(&end, bias) -> SumTree<T>` / `suffix()` (`crates/sum_tree/src/cursor.rs:408, 423, 432, 447`). `SumTree::find::<D, _>(cx, &target, bias) -> (start: D, end: D, item)` (sum_tree.rs:426) is the one-shot form. Every edit is written as "slice prefix, push new items, append suffix". `Rope::replace` shows the pattern (`crates/rope/src/rope.rs:124-132`):
  ```rust
  let mut cursor = self.cursor(0);
  new_rope.append(cursor.slice(range.start)); cursor.seek_forward(range.end);
  new_rope.push(text); new_rope.append(cursor.suffix()); *self = new_rope;
  ```
- **Bias** (sum_tree.rs:169-195) is documented with examples. Given `AˇBCD`, `Left` attaches to `A` and `Right` to `B`. For a selection `A«BCˇ»D` the start anchor is `Right` and the end anchor is `Left`. For `{ˇ<fold>`, `Left` resolves to before the fold and `Right` to its first char. **The same type serves both anchor stickiness and clipping a point out of a hidden region.**

**Rope.** `pub struct Rope { chunks: SumTree<Chunk> }` (rope.rs:25-28). Chunks (`crates/rope/src/chunk.rs:13-33`):
```rust
pub(crate) const MAX_BASE: usize = Bitmap::BITS as usize;  // u128 => 128 bytes (u16 => 16 in tests)
pub(crate) const MIN_BASE: usize = MAX_BASE / 2;
pub struct Chunk { chars: Bitmap,        // bit i set => byte i starts a UTF-8 char
                   chars_utf16: Bitmap,  // popcount = UTF-16 length (2 bits for astral chars)
                   newlines: Bitmap, tabs: Bitmap,
                   pub text: ArrayString<MAX_BASE, u8> }
```
- Each chunk holds at most 128 bytes **inline** (heapless `ArrayString`). There is no per-chunk heap allocation.
- The four bitmaps turn offset↔point↔UTF-16 conversion *inside* a chunk into popcount/mask arithmetic (`saturating_shl_mask`, chunk.rs:35-43).
- Push and append keep chunks at least `MIN_BASE` full by merging undersized neighbours (rope.rs:104-121, 147-168), splitting only on char boundaries (:157).

**TextSummary** (rope.rs:1279-1302) is the monoid stored at every node:
`len` (bytes), `chars`, `len_utf16: OffsetUtf16`, `lines: Point` ("the point after the last byte"), `first_line_chars`, `last_line_chars`, `last_line_len_utf16`, `longest_row`, `longest_row_chars`.
- `PointUtf16` is derived as `{row: lines.row, column: last_line_len_utf16}` (:1305-1310).
- One `impl Dimension<ChunkSummary>` exists per coordinate type: `usize` (:1490), `OffsetUtf16` (:1514), `Point` (:1538), `PointUtf16` (:1562), plus the full `TextSummary` (:1466).

**Coordinate types** are distinct newtypes:
- `Point { row: u32, column: u32 }` (`crates/rope/src/point.rs:9-12`). The column is a **byte** offset within the row.
- `PointUtf16 { row, column }` (`point_utf16.rs:7-10`).
- `OffsetUtf16(pub usize)` (`offset_utf16.rs:4`).
- `Unclipped<T>(pub T)` (`unclipped.rs:5`) marks a position that may not sit on a char boundary yet. For example, `clip_point_utf16` takes `Unclipped<PointUtf16>` (rope.rs:563).

**Conversions** are one tree descent with a tuple dimension plus intra-chunk arithmetic. Example, `offset_utf16_to_offset` (rope.rs:383-395):
```rust
let (start, _, item) = self.chunks.find::<Dimensions<OffsetUtf16, usize>, _>((), &offset, Bias::Left);
start.1 + item.map_or(0, |chunk| chunk.as_slice().offset_utf16_to_offset(offset - start.0))
```
All of these are O(log n). Clipping: `clip_offset(offset, bias)` floors or ceils to a char boundary (:536-541). `clip_point` and `clip_point_utf16` use the same seek-then-chunk pattern (:553-570).

### 1.2 Invariants and how they are enforced
- Every chunk except the last is ≥ `MIN_BASE` (with 3 bytes of slack for multibyte boundaries). `check_invariants()` checks this under `#[cfg(test)]` after `append` and `push` (rope.rs:298-310, 121, 171).
- No chunk splits a UTF-8 char: `push` advances `split_ix` until `is_char_boundary` (:157).
- Tests shrink `Bitmap` to `u16` (16-byte chunks, chunk.rs:8-11) and `TREE_BASE` to 2. That makes random tests exercise many chunk and node boundaries. **Cheap trick worth copying as an idea.**
- Each coordinate space has its own type, so mixing bytes, UTF-16 and points is a compile error. The `Unclipped` wrapper makes "maybe not on a boundary" visible in the signature.

### 1.3 Implications for pile-markdown
- Build our own buffer on `gpui-pre-sum-tree` (Apache) **or** on ropey 1.x (prior research, editor-crates.md:187).
  - A sum_tree-backed rope with a summary of `{bytes, chars, utf16, newlines/lines}` is ~500-800 lines [INFERENCE]. We can write it ourselves with the same chunk idea but not Zed's code (rope is GPL).
  - Its advantage over ropey: the **same tree library** also powers our display/conceal transforms (§3). One seek and dimension vocabulary then covers both layers.
- Mandatory newtypes in pile-markdown: `ByteOffset`, `Utf16Offset`, `Point{row, byte_col}`, plus a marker type for unclipped values. IME speaks UTF-16 (§4), GPUI's `ShapedLine` speaks byte indices [INFERENCE: from gpui `x_for_index(usize)` usage at `crates/editor/src/element.rs:1210`], and the markdown parser speaks bytes.
- `Bias` must be a first-class parameter of every clip and anchor API. Typora's hidden markers need exactly the `{ˇ<fold>` semantics.

### 1.4 Pitfalls Zed hit / visible in source
- **Latent bug:** `TextSummary::add_newline` does `self.len_utf16 += OffsetUtf16(self.len_utf16.0 + 1)` (rope.rs:1328), which doubles the value instead of adding 1. Grep found no callers in the crates checked out, so it is dead today. **Lesson:** property-test every summary combinator against a naive recount.
- `MAX_INSERTION_LEN` is 16 in tests (text.rs:55), another "small constants in tests" trick.

---

## 2. text crate (Buffer, Anchor, transactions, undo, Patch)

### 2.1 How Zed does it
**Buffer / snapshot** (`crates/text/src/text.rs:59-124`):
- `Buffer { snapshot, history: History, deferred_ops, lamport_clock, subscriptions: Topic<usize>, … }`.
- `BufferSnapshot { visible_text: Rope, deleted_text: Rope, fragments: SumTree<Fragment>, insertions: SumTree<InsertionFragment>, insertion_slices, undo_map: UndoMap, version: clock::Global, … }`.
- A `Fragment` (:569-577) is `{ id: Locator, timestamp: Lamport, insertion_offset, len, visible, deletions: SmallVec<[Lamport;2]>, max_undos: Global }`. The buffer is a **sequence CRDT**: deleted text stays as invisible fragments, and undo toggles visibility through `undo_map` counts.

**Anchor** (`crates/text/src/anchor.rs:11-28`) is `{ timestamp (replica_id, seq), offset: u32 /* into the insertion */, bias: Bias, buffer_id }`.
- It names "byte N of the text inserted by operation T". Resolving it means looking up the insertion fragment, then summing the visible length before it (`offset_for_anchor`, text.rs:2544-2578).
- If the anchored fragment is deleted, the anchor collapses to the fragment start (`if fragment.visible { += overshoot }`, :2573-2575).
- `anchor_before` = `Bias::Left` and `anchor_after` = `Bias::Right` (:2656-2663). Offset 0 with Left becomes `Anchor::min`, and len with Right becomes `Anchor::max` (:2669-2675).
- Wrong-buffer and unobserved-version anchors **panic** (`panic_bad_anchor`, :2581-2598).

**Transactions and undo grouping** (`History`, text.rs:153-160, 217-433):
- `start_transaction_at(now)` increments `transaction_depth`. At depth 1 it pushes a `HistoryEntry { transaction: {id, edit_ids, start: Global}, first_edit_at, last_edit_at, suppress_grouping: false }` (:238-261).
- `end_transaction_at(now)` decrements the depth. At depth 0 it **pops the entry if it holds no edits**, otherwise it clears the redo stack and stamps `last_edit_at` (:263-286).
- `Buffer::end_transaction_at` then calls `history.group()` (text.rs:1326-1334). `group()` walks back while `!prev.suppress_grouping && entry.first_edit_at - prev.last_edit_at < group_interval` and merges those entries into the oldest one, keeping **the oldest transaction id** (:288-337).
- `group_interval` is 300 ms in production and `Duration::ZERO` in tests: "Don't group transactions in tests unless we opt in, because it's a footgun" (:225-230). It is settable through `set_group_interval` (:1637).
- `finalize_last_transaction()` sets `suppress_grouping = true` on the top entry (:339-345). The next edit then never merges into it. The editor calls this after commands that must be their own undo step (e.g. `crates/editor/src/editor.rs:10980`).
- `group_until_transaction(id)` merges everything after `id` into `id`, stopping at a `suppress_grouping` entry (:306-318). IME relies on this (§4).
- Also: `merge_transactions(tx, dest)` (:1394), `forget_transaction` (:1386), and `push_empty_transaction` (:357-388, "caller is responsible for removing it … if no edits are merged").
- Undo itself: `undo()` pops an entry and calls `undo_or_redo(transaction)` (:1352-1361), which emits a CRDT `UndoOperation`.

**Selections in undo** live in the editor, not the buffer.
- `SelectionHistory.selections_by_transaction: HashMap<TransactionId, TransactionSelections{undo, redo, …}>` (`crates/editor/src/editor.rs:1445-1487`).
- `Editor::start_transaction_at` stores the *before* selections under the tx id (:8767-8790).
- `end_transaction_at` stores the *after* selections under the id returned by the buffer. That is the **grouped** (oldest) id, so a merged group keeps the first "before" and the last "after" (:8792-8813).
- `undo` restores `transaction.undo` and **calls `unmark_text`** (:7981-7999).

**Patch / Edit** (`crates/text/src/patch.rs`, text.rs:527-530):
- `Edit<D> { old: Range<D>, new: Range<D> }` is the change event in any coordinate dimension.
- `Patch<T>(Vec<Edit<T>>)`. `Patch::new` debug-asserts edits are sorted and **strictly** separated in both old and new space (`edit.old.start > last.old.end`), so adjacent edits must be pre-merged (patch.rs:18-31).
- Operations: `compose(next)` (:88), `invert()` (:40), `old_to_new(pos)` by binary search (:214-234).
- `Buffer::subscribe() -> Subscription<usize>` (text.rs:1548) is an `Arc<Mutex<Patch>>` that accumulates composed edits until it is drained (`subscription.rs:11-27`).
- `edits_since::<D>(&Global)` (text.rs:2727) is the pull-model equivalent, generic over the dimension.

### 2.2 Which parts are CRDT-only (pile does not need them)
These exist only for replication: `Lamport`/`Global` clocks, `ReplicaId`, `deferred_ops` (`OperationQueue`), `Fragment.deletions`/`max_undos`, `Locator`, `deleted_text`, `UndoMap`, `insertion_slices`, `Operation`, and `wait_for_version`.
- Anchors-as-(insertion, offset) exist because positions must be stable across concurrent edits from other replicas.
- Undo-as-visibility-toggle exists so that undoing *my* edit never clobbers *your* later edit.

In a single-writer buffer, the same behaviour is available more simply:
- Anchors become `(offset, bias)` remapped through each `Patch` (CM6's `mapPos(pos, assoc)`).
- Undo becomes an inverse-change stack.
- Version vectors become a monotonically increasing `u64` revision.

### 2.3 Invariants worth adopting
- **No empty transactions.** An end with no edits pops the entry (text.rs:267-276).
- **Nesting depth.** `assert_ne!(transaction_depth, 0)` on end and push_undo, and `assert_eq!(…, 0)` on undo/redo and push_transaction (:264, 348, 391, 399). Undo cannot run mid-transaction.
- **Redo is cleared on any new committed transaction** (:278).
- **Grouping barriers are data, not timing.** `suppress_grouping` is how "this command is atomic" is expressed (:131, 342).
- **Grouped id = oldest id.** Side tables keyed by tx id (selections) stay valid after merging.
- **Patch shape asserted on construction** (patch.rs:19-29).
- **Bad anchors fail loudly** (text.rs:2581). Selections assert anchors are resolvable (`selections_collection.rs:618-625`).

### 2.4 Implications for pile-markdown
- `History` with `{start_at(now), end_at(now), group_interval: Duration, finalize(), group_until(id)}` and test-mode interval 0 is the right shape. Take the *design*, and implement it with inverse `ChangeSet`s rather than CRDT ops.
- Store selection-before and selection-after per transaction in the same history entry; Zed's side map is a consequence of the buffer/editor crate split. Undo must also clear composition state.
- Emit changes as `Patch<ByteOffset>`. pile's edit log, the decoration/reveal layer and the layout cache all consume the same edits. "Edit = region to invalidate" (`crates/editor/src/display_map.rs:47-54`) is how every derived layer stays incremental.
- **Pitfall:** grouping by wall clock alone merges unrelated edits typed within 300 ms. Zed adds `finalize_last_transaction` as an explicit barrier. pile's commands (toggle bold, paste, table ops) should finalize too.

---

## 3. Editor display layers: DisplayMap, BlockMap, Fold/Inlay, movement, selections

### 3.1 Layer stack (how)
The module doc (`crates/editor/src/display_map.rs:1-57`) stacks layers from the bottom: `InlayMap → FoldMap → TabMap → WrapMap → BlockMap → DisplayMap`. Every layer has:
- a `Transform` sum-tree item whose summary is `{input: TextSummary, output: TextSummary}`;
- a `Snapshot`;
- `<A>_point_to_<B>_point` conversions;
- `sync(snapshot, Vec<Edit<Below>>) -> (Snapshot, Vec<Edit<Self>>)`.

"An `Edit<T>` doesn't tell you what changed – rather it can be thought of as a region to invalidate" (:51-54). The coordinate newtypes (`InlayPoint`, `FoldPoint`, `WrapRow`, `BlockRow`, `DisplayPoint`) make the layer you are in explicit.

### 3.2 InlayMap: replaced ranges with zero input
`enum Transform { Isomorphic(MBTextSummary), Inlay(Inlay) }` (`display_map/inlay_map.rs:56-59`). An inlay's input summary is empty and its output is the inlay text (display_map.rs:33-35).
- `clip_point(point, bias)` (inlay_map.rs:1046) never lands *inside* an inlay. At an inlay boundary, the inlay's own `position.bias()` decides which side the cursor attaches to (:1052-1056, 1371-1375).
- `check_invariants` (debug and test-support builds) asserts `transforms.summary().input == buffer.text_summary()` (:1338) and "two adjacent isomorphic transforms" never occur (:1340-1347).

### 3.3 FoldMap: hidden ranges with a placeholder
`struct Transform { summary, placeholder: Option<TransformPlaceholder> }` (`display_map/fold_map.rs:1254-1257`). A fold's input is the hidden text and its output is the placeholder (default `"⋯"`, :573-579), with a custom render element (:594-608).

**Cursor skipping is purely `clip_point`** (fold_map.rs:1079-1100):
```rust
if transform.placeholder.is_some() {
    if point.0 == transform_start || matches!(bias, Bias::Left) { FoldPoint(transform_start) }
    else { FoldPoint(end.0.0) }
} else { /* delegate to inlay layer's clip */ }
```
Motion code then needs no fold awareness. `movement::left` is `column -= 1` (or move to the end of the previous row) followed by `map.clip_point(point, Bias::Left)`. `saturating_right` is `+1` followed by `clip_point(…, Bias::Right)` (`crates/editor/src/movement.rs:39-47, 78-81`). Moving left into a fold snaps to its start, and moving right snaps past its end.

### 3.4 BlockMap: custom-height blocks
- `BlockPlacement<T> { Above(T), Below(T), Near(T), Replace(RangeInclusive<T>) }` (`display_map/block_map.rs:163-172`).
- `CustomBlock { id, placement: BlockPlacement<Anchor>, height: Option<u32>, style: BlockStyle{Fixed, Flex, Sticky…}, render: Arc<Mutex<RenderBlock>>, priority }` (:272-280). **Heights are whole display rows (`u32`)**, and `None` means "takes no space" (:284-286). `Replace` blocks must have height > 0 (debug_assert, :1824-1826, 1906-1908).
- Transform summary is `{input_rows: WrapRow, output_rows: BlockRow, longest_row…, has_replacement_blocks}` (:547-552).
  - An isomorphic run has input = output = rows (:1650-1652).
  - A block has `input_rows = 0` and `output_rows = height`. A `Replace` block has `input_rows = end-start+1` (:1143-1172).
  - The rebuilt tree is checked by `debug_assert_eq!(new_transforms.summary().input_rows, wrap_snapshot.max_point().row() + 1)` (:1192-1195).
- Row conversion uses `find::<Dimensions<WrapRow, BlockRow>>`:
  - `to_block_point` maps a wrap point inside a block to `(block_start_row, 0)` (:2573-2592).
  - `to_wrap_point(bp, bias)` maps a block row back to the anchor line: end of the previous row for `Below`, start of the row for `Above`, and for `Replace` the start or end depending on bias (:2595-2625).
- Overlapping `Replace` ranges are merged and other blocks inside a replace are dropped (:1622-1631).

**Where heights come from (element.rs).** The element renders each visible block and calls `layout_as_root` with MinContent height, then *quantizes up to a multiple of `line_height`* (`crates/editor/src/element.rs:3499-3511`). If the line count differs from `block.height()`, it records `resized_blocks.insert(id, lines)` (:3546-3548). In prepaint, when `resized_blocks` is non-empty it calls `editor.resize_blocks(...)` and **re-runs `self.prepaint(...)` recursively**, guarded by `request_layout.has_remaining_prepaint_depth()`. At the depth limit it `debug_panic!("dropping block resize…")` (:9257-9279).

### 3.5 WrapMap: async soft wrap
Soft wrap is recomputed on a background task. The UI waits up to 5 ms (`block_with_timeout(Duration::from_millis(5), task)`, `display_map/wrap_map.rs:336`). Meanwhile it uses an **interpolated** snapshot and later composes `interpolated_edits.invert()` with the real edits (:346-351). An assertion protects the state machine: "an interpolated snapshot must always have a background task rewrapping it" (:231-237).

### 3.6 Movement, SelectionGoal, word boundaries
- `SelectionGoal { None, HorizontalPosition(f64), HorizontalRange{start,end}, WrappedHorizontalPosition((u32,f32)) }` (`crates/text/src/selection.rs:6-15`). `Selection<T> { id, start, end, reversed, goal }` (:18-24).
- `up_by_rows` and `down_by_rows` read the goal x from the goal, or compute `x_for_display_point(start)` when the goal is `None`. They pick the target row and then `display_column_for_x(row, goal_x)`. They clip Left and retry Right if Left jumped a row, and **return `HorizontalPosition(goal_x)`** so the x survives short lines (movement.rs:119-155). The goal is in **pixels**, not columns. With proportional fonts and mixed sizes, that is what pile needs too.
- `CharClassifier::kind_with(c)`: alphanumeric or `_` → Word; else language-scope word chars → Word; else whitespace → Whitespace; else Punctuation, or Word when `ignore_punctuation` (`crates/language/src/buffer.rs:6248-6275`). `CharKind { Whitespace, Punctuation, Word }` (:611-618).
- `previous_word_start` is the boundary where `kind(left) != kind(right) && !is_whitespace(right)`, or where `left == '\n'`. When `skip_punctuation` is set, one leading punctuation char is skipped (movement.rs:256-280). Subword variants split camelCase, `_` and `-` (:400-433, 481-524). Generic drivers: `find_preceding_boundary_display_point` and `find_boundary` take a `FnMut(char, char) -> bool` (:763-960).
- **Not grapheme-aware.** `movement::left` steps one column and clips to a *char* boundary (movement.rs:39-47). Backspace uses `movement::left` (editor.rs:5249-5252). Grapheme logic exists only for rendering (`display_map.rs:1446`, `grapheme_at` :2128-2150). [INFERENCE] Arrowing through a ZWJ emoji or a combining sequence takes several presses in Zed. pile should step by extended grapheme cluster (unicode-segmentation), as gpui-base's input already does (docs/research/gpui-base.md:75).

### 3.7 SelectionsCollection invariants
`SelectionsCollection { next_selection_id, disjoint: Arc<[Selection<Anchor>]>, pending: Option<PendingSelection>, select_mode, … }` (`crates/editor/src/selections_collection.rs:28-38`). The doc reads: "The non-pending, non-overlapping selections. The pending selection could possibly overlap these" (:31-33). Mouse drag lives in `pending` and is merged on resolve (:152-156, 271-275).

All mutation goes through `change_with(snapshot, |MutableSelectionsCollection| …)`, which asserts afterwards (:595-650):
- at least one selection exists, disjoint or pending (`assert!`, always on);
- in debug builds: every selection has `start <= end`, both anchors `can_resolve`, and `disjoint` is sorted with `first.end <= second.start`.

`select()` normalises before storing (:859-902). It swaps reversed ranges and sets `reversed = true`, sorts by start, and merges with `should_merge`. `should_merge` (:1379-1409) merges overlapping selections, same-start selections, and a caret touching a boundary. Selections that merely touch stay separate (issue #24748, "Zed merges adjacent non-overlapping selections").

Anchoring rule (`selection_to_anchor_selection`, :1166-1182):
- `start = anchor_after` (Right);
- `end = anchor_at(end, if empty {Right} else {Left})`.

A non-empty selection therefore does not grow when you type at its edges, and a caret stays on its typed side.

### 3.8 Implications for pile
- **Typora's hidden markers are FoldMap with an empty placeholder**, keyed by the reveal rule. Implement a `ConcealMap` as a sum tree of `{Isomorphic(summary) | Hidden(summary)}` transforms. Its summary is `{input: TextSummary, output: TextSummary}`, and it has `clip(point, bias)` with the fold semantics above. Then caret motion, hit-testing and IME offsets all live in one place, and movement code stays layer-agnostic.
- Mirror the inlay check `no two adjacent Isomorphic transforms` and the `input == buffer summary` assertion.
- One difference from folds: Typora *re-reveals* markers when the caret enters a span. The hidden set is therefore a function of `(text, selection)`. Every selection change triggers a `sync` with a small edit (the old and new revealed spans). Zed's machinery (a sync with an "invalidate region" edit) supports that directly.
- **Do not copy row-quantized block heights.** Zed rounds everything to `line_height` multiples (element.rs:3505-3511) because a code editor has one line height. pile has headings, paragraphs and tables of varying pixel heights, so the block summary must carry **pixels (f32)**. The "measure, then resize, then re-prepaint" loop with a depth limit is still the right pattern for measuring blocks lazily.
- pile has no TabMap, and its wrap is per-paragraph by GPUI's `WrappedLine`. We do not need Zed's 5 ms async wrap until documents are huge. Keep "snapshot + interpolate" in mind as a later option.
- Keep pixel-x `SelectionGoal`. Typora moves vertically across blocks of different font sizes, so the goal has to be an x in pixels.
- Copy the selection invariants as debug assertions in `pile-markdown::Selection`: sorted, disjoint, non-empty set, start ≤ end. Keep the anchor-bias rule. (Multi-cursor may be out of scope, but the single-selection invariants still apply.)

---

## 4. IME in Zed's editor

### 4.1 How (crates/editor/src/input.rs:2798-3143)
- **Marked text is real buffer text.** `replace_and_mark_text_in_range` (:2948-3086) runs inside `self.transact`:
  1. compute the ranges to replace, using the existing marked ranges if any (shifted by the relative `range_utf16`), else the selection ranges;
  2. select them;
  3. record `marked_ranges` as anchors with `start.bias_left`/`end.bias_right` (:3011-3020);
  4. `handle_input(text)`, which inserts into the buffer with autoclose and auto-surround temporarily disabled ("typing a `"` on a Brazilian keyboard", :3040-3047);
  5. store the marked ranges as a **text highlight** under `HighlightKey::InputComposition` with a 1 px underline (:3025-3037);
  6. map `new_selected_range` relative to each marked start (:3049-3070).
- **Undo merging.** After the transact (:3073-3085):
  ```rust
  self.ime_transaction = self.ime_transaction.or(transaction);
  if let Some(tx) = self.ime_transaction { buffer.group_until_transaction(tx) }
  if no InputComposition highlight { self.ime_transaction.take(); }
  ```
  Every intermediate composition step therefore collapses into the first IME transaction. `replace_text_in_range` (commit, :2858-2946) also groups into `ime_transaction` and then `unmark_text`. The result: the whole composition plus commit is **one undo step**. `unmark_text` just clears the highlight and `ime_transaction` (:2853-2856).
- `marked_text_range` returns the first `InputComposition` highlight converted to UTF-16 (:2844-2851).
- `selected_text_range` returns the newest selection as `MultiBufferOffsetUtf16`. It returns `None` when input is disabled, "to prevent the IME menu from appearing when holding down an alphabetic key" (:2821-2842).
- `text_for_range` clips the UTF-16 range Left/Right and reports `adjusted_range` when clipping changed it (:2799-2819).
- **Multi-cursor quirks** are documented inline. macOS reports the replacement range relative to the *first* marked region. An empty replacement range means "insert at cursor", because AppKit's single-cursor view diverges after multi-cursor edits (:2873-2894). A backspace is issued only if some range is non-empty (Accessibility Keyboard case, :2923-2933).
- `bounds_for_range` (:3088-3120) uses **only `range.start`**: `x = x_for_display_point(start) + gutter - scroll_left`, `y = line_height * (row - scroll_y)`, size `(em_width, line_height)`. That is a caret-sized rectangle, never the composition extent.
- `character_index_for_point` (:3122-3138) uses `last_position_map.point_for_position(point).previous_valid`, then `display_point_to_anchor(…, Bias::Left)`, then `to_offset_utf16`. It returns `None` outside `text_hitbox`.
- After every selection change the editor calls `window.invalidate_character_coordinates()` (`crates/editor/src/selection.rs:1543`). In gpui-pre that defers to the next frame and calls `update_ime_position(selected_bounds)` (`gpui-pre/window.rs:6515-6523`).
- Not implemented by Editor: `set_selected_text_range` (the default is a no-op, `gpui-pre/input.rs:84-91`) and `text_length_utf16` (default `None`, :93-100).

### 4.2 GPUI's macOS side
- `handle_key_event` (`gpui-pre-macos/window.rs:2637-2776`) sends the key to `inputContext.handleEvent` **first** when either:
  - composition is active (`marked_text_range().is_some()`);
  - or an IME input source is active, the key is printable without ctrl/fn/cmd, and the handler `prefers_ime_for_printable_keys` (which defaults to `accepts_text_input`, `gpui-pre/input.rs:262-265`);
  - or the key has no `key_char` and no ctrl/fn/cmd (arrows, escape).

  Otherwise keybindings get first shot, and only unhandled keys go to the input context (:2737-2766).
- Press-and-hold: when `apple_press_and_hold_enabled()` is false, held keys bypass the IME (:2742-2755).

### 4.3 Known issues (GitHub, fetched 2026-10-10)
- #64389 (open, 2026-09-17), "gpui: examples/input.rs misplaces the IME composition selection; copy can then panic". `new_selected_range` is relative to the *new text*, but the example offsets the end by the replaced range's end. "Apps copy this example as the starting point for a text field (we did), so the bug spreads." **pile must not copy the GPUI example's mapping.** https://github.com/zed-industries/zed/issues/64389
- #59636 (open), "TSF GetTextExt returns caret-like rectangle for full active composition range". This matches `bounds_for_range` using only `start` with `em_width`. https://github.com/zed-industries/zed/issues/59636
- #62058 (open), "Backticks are inserted at the previous backtick position after moving the cursor" (dead-key layouts; click elsewhere, type a second backtick). [INFERENCE] A pending dead-key composition survives a mouse click. Zed never tells AppKit to discard marked text: grep finds no `discardMarkedText` in gpui-pre-macos 0.3.8, only `invalidateCharacterCoordinates` (window.rs:2136). Backtick is markdown's code marker, so **this exact bug would hit pile users**. https://github.com/zed-industries/zed/issues/62058
- #46084 (closed), "Last character of IME marked text persists until extra backspace" (terminal, pinyin). https://github.com/zed-industries/zed/issues/46084
- #64687 (open), crash in `NSTextInputContext` with Google Japanese Input during `setMarkedText`/`selectedRange`. https://github.com/zed-industries/zed/issues/64687
- #13838 (open), "Surround with quotes does not work when using a keyboard layout that uses dead keys". #52591 (open), "Two-character mappings disrupt accent character entry". Both are the same class: pile's auto-pair `**`/`` ` `` must stay off during composition, as Zed does at input.rs:3040-3047.

### 4.4 Implications for pile-editor
- Model composition as a **real edit to the source text inside one transaction**, grouped with `group_until(ime_tx)` and closed by unmark. The text-in-buffer model is what makes reveal and decoration work during composition. Show the composition as a decoration (underline), not as separate state.
- Suspend markdown input rules (auto-pair, list continuation, smart quotes) while `marked_range.is_some()`.
- `bounds_for_range` must return the **real union rect of the range** from our per-block layout, wrap-aware and conceal-aware. Zed's caret-sized rect is a documented bug (#59636).
- `character_index_for_point` must go through the conceal map with Bias::Left, as Zed does through `display_point_to_anchor`.
- Every UTF-16 ↔ byte mapping must go through the rope summary (O(log n)), never through `str` scans (gpui-base's input is O(n) per call, gpui-base.md:75).
- On mouse-down, any selection change not caused by IME, focus loss, and undo: clear marked state. Also discard AppKit's marked text. That needs a platform hook (`discardMarkedText`), which gpui-pre does not expose. **Risk to record:** we may need an upstream gpui-pre change or an objc call from pile-editor's macOS module.
- Call `window.invalidate_character_coordinates()` after every selection or layout change, as Zed does.

---

## 5. EditorElement painting

### 5.1 How
- **Visible rows only.** In prepaint (`crates/editor/src/element.rs:8695-8710`):
  - `start_row = floor(scroll_y + clipped_top_in_lines)` and `end_row = ceil(scroll_y + clipped_top + visible_height_in_lines)`;
  - `row_infos(start_row).take(n)`;
  - `layout_lines(start_row..end_row, …)` (:3177-3254) calls `snapshot.highlighted_chunks(rows)` and `LineWithInvisibles::from_chunks` (:7388).

  Rows are uniform in height, so the visible range is pure arithmetic. That is not possible with variable-height blocks.
- `LineWithInvisibles { fragments: SmallVec<[LineFragment;1]>, invisibles, …, font_size }`, where `enum LineFragment { Text(ShapedLine), Element { id, element: Option<AnyElement>, size, len } }` (:7354-7372).
  - A display line is a sequence of shaped text runs interleaved with **inline elements** (fold placeholders, inlay chips).
  - `x_for_index` and `index_for_x` walk the fragments (:8209, :8238).

  This is exactly the shape of a Typora inline line with an image, math or a checkbox.
- **Layout caching.** There is no editor-side cache of shaped lines across frames. Each frame reshapes visible rows through `window.text_system().shape_line(...)`, which hits GPUI's `LineLayoutCache`:
  - two `FrameCache`s (`current_frame`, `previous_frame`); a hit in the previous frame moves the entry to the current one (`crates/gpui/src/text_system/line_layout.rs:458-461, 668-697`);
  - `finish_frame` swaps them and clears, so anything not used this frame is evicted next frame (:586-592);
  - `reuse_layouts(range)` carries over a whole range for cached views (:523-565).

  The same code is in `gpui-pre/text_system/line_layout.rs:459, 523, 586`. Unchanged lines are therefore a hash lookup per frame, not a reshape. Expensive derived state lives in the snapshot layers (wrap, fold, blocks), which update incrementally from `Patch`es.
- **Selections.** `layout_selections` (:902) turns anchored selections into display ranges. `paint_highlighted_range` splits a range by row within the visible range (:6526-6545). `HighlightedRange::paint` handles the "first line starts right of second line's end" case by painting the first line separately (:11144-11150). `CursorLayout { origin, block_width, line_height, … }` is built only for cursors in the visible row range and not on block rows (:1136-1210, 10969). Paint is a pixel-snapped quad (:11074-11075).
- **Autoscroll is deferred to prepaint.**
  - `request_autoscroll(Autoscroll, cx)` only stores `scroll_manager.autoscroll_request` and calls `cx.notify()` (`scroll/autoscroll.rs:493-496`).
  - Prepaint takes the request and calls `editor.autoscroll_vertically(bounds, line_height, max_scroll_top, request)` with **current layout metrics**. If that scrolled, it re-snapshots (element.rs:8656-8683). Horizontal autoscroll runs later, after line widths are known (:9316-9320).
  - Strategies: `Fit, Newest, Center, Focused, Top, Bottom, TopRelative, BottomRelative` (autoscroll.rs:100-110), with a `vertical_scroll_margin` (:269, 319-320).
- **Scroll position is an anchor.** `ScrollAnchor { offset: Point<f64>, anchor: Anchor }`, resolved as `anchor.to_display_point(snapshot).row() + offset` (`crates/editor/src/scroll.rs:35-57`). Edits above the viewport therefore don't move the visible text.
- **Block resize re-prepaint** (§3.4) is the only "layout twice" path, and it is depth-limited.

### 5.2 Implications for pile-editor
- Keep "requests are data, resolved in prepaint". Autoscroll needs post-layout metrics, and so will reveal-induced reflow (revealing `**` changes line width).
- Scroll position = `(Anchor of top block, pixel offset within it)`. Never use a raw pixel y; Typora reveal/hide changes heights above the viewport constantly.
- Visible-range computation needs a sum tree over **block pixel heights** (estimated, then measured). Zed's arithmetic shortcut doesn't apply. gpui's `list` (`ListState::remeasure_items`, docs/research/block-editor/gpui.md:56) gives the same anchor-plus-offset behaviour per item. The choice between `list` and our own height tree is a design decision that needs a separate trade-off write-up.
- Rely on GPUI's frame cache for shaping. Re-shape a block only when its text, its revealed span or its width changed. Hash keys should include the reveal state.
- Use the `LineFragment::{Text, Element}` model for inline atoms (images, math, checkboxes, footnote chips). Hit-testing and `x_for_index` walk fragments.

---

## 6. macOS text behaviours in GPUI

### 6.1 How
- `doCommandBySelector:` **ignores the selector**: "We ignore which selector it asks us to do because the user may have bound the shortcut to something else" (`gpui-pre-macos/window.rs:3481-3500`). It re-dispatches the stashed `keystroke_for_do_command` as a GPUI `KeyDown` through the normal keymap and records `do_command_handled`. The keystroke is stashed only around `inputContext.handleEvent` (:2715-2731).
- Consequences:
  - Cocoa selectors such as `moveWordLeft:`, `deleteToBeginningOfLine:`, `insertNewline:` and `transpose:` are **never mapped**. Grep for `moveWordLeft|deleteToBeginningOfLine|DefaultKeyBinding|insertNewline:` across all checked-out crates returns nothing.
  - **`~/Library/KeyBindings/DefaultKeyBinding.dict` customisations do not reach GPUI apps.** The keystroke is re-dispatched, not the user's chosen selector.
- **Emacs keys.** Keys with `ctrl` skip the input context entirely (handle_key_event comment, :2684, and conditions :2699, 2711). They go to the keymap first (:2737). Zed binds them **explicitly** in `assets/keymaps/default-macos.json:55-110`, Editor context:
  - `ctrl-a` → `MoveToBeginningOfLine {stop_at_soft_wraps:false, stop_at_indent:true}` (:104); `ctrl-e` → `MoveToEndOfLine` (:107);
  - `ctrl-k` → `KillRingCut` (:68); `ctrl-y` → `KillRingYank` (:69); `ctrl-t` → `Transpose` (:67);
  - `ctrl-h` → `Backspace` (:61); `ctrl-d` → `Delete` (:63); `ctrl-w` → `DeleteToPreviousWordStart` (:75);
  - `ctrl-b`/`ctrl-f`/`ctrl-p`/`ctrl-n` → Move Left/Right/Up/Down (:94-98); `ctrl-l` → `ScrollCursorCenter` (:100).
- Mac-standard keys are also hand-bound:
  - `alt-left/right` → word moves (:101-102), `alt-backspace` → `DeleteToPreviousWordStart` (:74);
  - `cmd-left` → `MoveToBeginningOfLine {stop_at_soft_wraps:true}` (:103), `cmd-backspace` → `DeleteToBeginningOfLine` (:72), `cmd-up/down` → document start/end (:109-110).
- Note the soft-wrap distinction. `cmd-left`/`cmd-right` stop at soft wraps (visual line), but `ctrl-a`/`ctrl-e` go to the logical line (:103-107). That mirrors AppKit (`moveToBeginningOfLine:` is visual, `moveToBeginningOfParagraph:` is logical) [INFERENCE: AppKit semantics from memory, not checked].

### 6.2 Implications for pile-editor
- Ship a default keymap that binds every standard Cocoa text-system key: arrows with alt/cmd/shift, emacs ctrl-A/E/K/Y/T/H/D/F/B/N/P/O, `ctrl-shift-*` selections, and kill-ring semantics for ⌃K/⌃Y.
- Model the kill ring in pile-markdown commands. ⌃K at end of line kills the newline, and consecutive kills append [INFERENCE: AppKit behaviour, verify against TextEdit].
- Document that DefaultKeyBinding.dict is not honoured. If honouring it matters for a writing app, it needs either a gpui-pre change (pass the selector through `doCommandBySelector`) or a pile-side map from selector names to actions. Record it as a risk/decision.
- Mark actions so `handle_key_event`'s "IME first for printable keys" path keeps working. Never bind bare printable keys in the editor context.

---

## 7. What pile can take as ideas from Zed (GPL: ideas only) and what it should not copy

**Use directly (Apache-2.0):**
1. `gpui-pre-sum-tree` 0.3.8, which is identical to Zed's `sum_tree` at f16f965. Use it for the rope (if we build our own), the conceal/reveal map and the block-height tree.

**Take as ideas:**
2. Chunked rope with per-chunk bitmaps (char starts, UTF-16 units, newlines). Summaries carry bytes, chars, UTF-16 and lines, so any coordinate converts in O(log n).
3. Distinct newtypes per coordinate space and per layer (`ByteOffset`, `Utf16Offset`, `Point`, `ConcealPoint`, `BlockRow`/`BlockY`), plus an `Unclipped<T>` marker.
4. `Bias` on every clip and anchor API. One concept covers anchor stickiness and snapping out of hidden ranges.
5. The layered-transform pattern: `Transform{Isomorphic|Hidden|Replaced}` with `{input, output}` summaries, `sync(edits) -> edits` per layer, and "an edit is a region to invalidate".
6. Cursor motion that knows nothing about hiding: step, then `clip(bias)`. The conceal layer is the only place that knows markers are hidden.
7. `check_invariants()` per layer, plus tiny `TREE_BASE` and chunk sizes under `cfg(test)` so randomized tests hit boundaries.
8. Undo grouping: `start_at(now)` / `end_at(now)`, `group_interval` (300 ms, 0 in tests), drop empty transactions, grouped id = oldest id, `finalize()` barrier, `group_until(id)`.
9. Selection-before and selection-after stored per transaction and restored on undo/redo. Undo also clears IME state.
10. IME composition as real edits in one grouped transaction, the marked range kept as anchors and drawn as a decoration, input rules disabled while composing.
11. Selection invariants: non-empty, sorted, disjoint, start ≤ end, all anchors resolvable. Anchor biases are start=Right and end=Left for non-empty selections, Right for carets.
12. Pixel-x `SelectionGoal` preserved across vertical moves.
13. Requests as data (autoscroll), resolved in prepaint with fresh metrics.
14. Scroll position as `(anchor, offset)`.
15. Measure, resize, re-prepaint for blocks, with a depth limit.
16. `LineFragment::{Text, Element}` for inline atoms.
17. GPUI's two-frame `LineLayoutCache`: let it do the shaping reuse.
18. An explicit macOS keymap covering emacs and Cocoa keys, with visual-line vs logical-line distinctions.

**Do not copy:**
- Any code from `rope`, `text`, `editor`, `multi_buffer` or `language` (GPL-3.0-or-later).
- The CRDT machinery: Lamport/Global clocks, fragments + `deleted_text`, `UndoMap` visibility-toggle undo, insertion-timestamp anchors, `deferred_ops`, version-vector `edits_since`. Single writer → offset+bias anchors remapped by `Patch`, an inverse-change undo stack, and a `u64` revision.
- Row-quantized block heights (`ceil(h/line_height)`), uniform-row visible-range arithmetic, and `bounds_for_range` as a caret-sized rect (#59636). pile is variable-height prose.
- Char-step (non-grapheme) left/right/backspace. Step by grapheme cluster.
- The GPUI `examples/input.rs` IME selection mapping (#64389).
- Leaving AppKit marked text alive across clicks (#62058). Backtick is a markdown marker.
- MultiBuffer/excerpts, TabMap, the async WrapMap and its interpolation. They are complexity for problems pile doesn't have yet.
- Relying on `doCommandBySelector`. GPUI drops the selector, so pile must bind keys itself and can't inherit DefaultKeyBinding.dict.

**Checks for the main agent:**
- Confirm the `gpui-pre-sum-tree` version pin matches gpui-kit's (`=0.3.8`).
- Decide whether to raise upstream issues or PRs for `discardMarkedText` and selector passthrough in gpui-pre-macos.
