# CM6 view layer + CM6 live-preview plugins: evidence for pile-editor

> Evidence for `docs/PLAN-editor.md` (2026-10-10). Clones are under `~/ref/` at the commits listed below.
> `/tmp/editor-plan/…` paths were scratch: the benchmark and AppKit probe sources are kept in `probes/` here.

Read in source, 2026-10-10. Clones under `~/ref/codemirror/` (shallow):

| repo | commit | licence | notes |
|---|---|---|---|
| codemirror/view | `fbff59b` | MIT (view/LICENSE:1) | the view layer. All `view/...` cites refer to this commit |
| codemirror/state | `9c80127` | MIT | `RangeSet`, `SelectionRange` |
| codemirror/lang-markdown | `8f73fd5` | MIT | **has no live preview**: only a language, folding, `insertNewlineContinueMarkup`, `deleteMarkupBackward` (lang-markdown/src/index.ts:9-23; commands.ts:98-238). It contains no `Decoration` or `ViewPlugin` (grep is empty) |
| magarcia/silkdown | `2b7a2b4` | MIT | **Primary pick.** Obsidian-style, per-line reveal, `atomicRanges`, good docs/gotchas/e2e |
| kenforthewin/atomic-editor | `b6ed65f` | MIT | **Second pick.** Per-line reveal, a "no layout shift" invariant measured as CLS, WYSIWYG table widget, a changelog full of real bugs |
| blueberrycongee/codemirror-live-markdown | `f1438ab` | MIT | Per-*marker* touch reveal, CSS animated collapse (no `replace`), drag freeze |
| segphault/codemirror-rich-markdoc | `a20b5c7` | MIT | Tiny; per-*node* containment reveal (closest to Typora's outermost-span rule) |

All of these are MIT, so we may copy code with attribution. Zed is GPL and is not used here.

Notation: **[F]** = read in source; **[O]** = my opinion or design implication; **[INFERENCE]** = an unverified guess.

---

## 1. Decorations

### 1.1 How CM6 does it [F]

**Four kinds, one class hierarchy, and the ordering is encoded in integers.** `Decoration extends RangeValue` and carries `startSide`, `endSide`, `widget`, `spec` (view/src/decoration.ts:203-214). The kinds:

- `mark` → `MarkDecoration`. Its sides are `InlineIncStart/NonIncStart` and `InlineIncEnd/NonIncEnd` (decoration.ts:284-288). An empty range is rejected: `if (from >= to) throw new RangeError("Mark decorations may not be empty")` (:298-300).
- `widget` → a `PointDecoration` with a zero-length range. Any other length throws (`"Widget decorations can only have zero-length ranges"`, :356-357). `side` is clamped to ±10000 and offset into a band (:238-242).
- `replace` → a `PointDecoration` with `isReplace = true`. Inclusivity defaults to **false for inline and true for block** (`getInclusive(spec, block)`, :364-373). Doc comment: inclusivity "influences whether new content becomes part of the range and whether the cursor can be drawn on its sides" (:77-81).
- `line` → `LineDecoration`. It must be zero-length at a line start (:317-319) and maps with `MapMode.TrackBefore` (:323).

**Side bands** (decoration.ts:171-185) give a total order for everything at one position:
```
NonIncEnd=-6e8 < GapStart < BlockBefore=-4e8(+side) < BlockIncStart < Line=-2e8
 < InlineBefore=-1e8(+side) < InlineIncStart=-1 < InlineIncEnd=1 < InlineAfter=1e8(+side)
 < BlockIncEnd < BlockAfter=3e8(+side) < GapEnd < NonIncStart=5e8
```
So "a block widget before a line" always sorts before the line's attributes, which sort before inline widgets. Ordering is a **number**, not a tie-break rule spread through code. Block widgets are typed by their sides: `WidgetRange` if `startSide != endSide`, else `WidgetBefore`/`WidgetAfter` (:337-340).

**Mapping mode depends on kind**: `PointDecoration.mapMode = !block ? TrackDel : startSide <= 0 ? TrackBefore : TrackAfter` (:333). An inline widget dies when its position is deleted; a block widget sticks to its side.

**Height relevance is a property of the decoration**: `heightRelevant = block || widget && (estimatedHeight >= 5 || lineBreaks > 0)` (:342-344). Widgets declare `estimatedHeight` (-1 = unknown) and `lineBreaks` (:131-141).

**Widget identity and reuse**: `WidgetType.eq` (default `false`), `updateDOM`, `compare` = same constructor + `eq` (:117-129). This "avoids redrawing widgets even if the decorations that define them are recreated" (:101-105).

**Static vs dynamic decorations**. The `decorations` facet accepts a `DecorationSet` *or* a `(view) => DecorationSet` (extension.ts:289). Doc (editorview.ts:1054-1062): "Only decoration sets provided directly are allowed to influence the editor's vertical layout structure. The ones provided as functions are called *after* the new viewport has been computed, and thus **must not** introduce block widgets or replacing decorations that cover line breaks." This is enforced at build time (buildtile.ts:515-519):
```ts
if (this.disallowBlockEffectsFor[index]) {
  if (deco.block) throw new RangeError("Block decorations may not be specified via plugins")
  if (to > this.view.state.doc.lineAt(from).to)
    throw new RangeError("Decorations that replace line breaks may not be specified via plugins")
```
The heightmap only ever sees the static ones: `staticDeco(state) = facet(decorations).filter(d => typeof d != "function")` (viewstate.ts:685-690).

### 1.2 RangeSet / RangeSetBuilder [F]

- An immutable, chunked set: `RangeSet{chunkPos[], chunk[], nextLayer, maxPoint}` (state/src/rangeset.ts:206-216). Chunks hold ≤ `ChunkSize = 250` ranges (:97). Ranges that overlap ones already added spill into **`nextLayer`**, which is another `RangeSet` (:485-488). Overlap is therefore layered, not nested.
- **Sortedness is checked at insertion, not assumed**: `addInner` throws `"Ranges must be added sorted by \`from\` position and \`startSide\`"` (:492-494). `Decoration.set(ranges, sort=true)` sorts for you (decoration.ts:269-271; rangeset.ts:420).
- **`map(changes)` skips untouched chunks**: `touchesRange(start, end) === false` → reuse the chunk and only shift `chunkPos` (rangeset.ts:287-293). Per-range mapping uses the value's sides and `mapMode` (:133-153). A range is dropped if it inverts (`newFrom > newTo`) or becomes an empty non-point (`:148-150`).
- `RangeSet.spans(sets, from, to, iterator, minPointSize)` is the merge-iterator that the DOM builder, the heightmap builder and `visibleRanges` all use (viewstate.ts:562-565; heightmap.ts:714). `RangeSet.compare(a, b, changes, comparator)` diffs two decoration sets *through* a change set. It drives redraw (docview.ts:626-637) and height invalidation (heightmap.ts:719-733).

### 1.3 Atomic ranges, cursor motion, hit-testing [F]

- **Motion is purely textual unless you opt in.** `moveByChar` walks `moveVisually` over the *document line* using bidi spans and grapheme clusters (cursor.ts:79-100; bidi.ts:425-448). It knows nothing about replaced ranges. The public `EditorView.moveByChar/moveByGroup/moveVertically` wrap it in `skipAtoms(...)` (editorview.ts:677-720).
- `atomicRanges` is a facet of `(view) => RangeSet<any>` (extension.ts:295). Doc: it "causes methods like moveByChar and moveVertically … to skip across such regions when a selection endpoint would enter them. This does *not* prevent direct programmatic selection updates from moving into such regions" (editorview.ts:1086-1094).
- `skipAtomicRanges(atoms, pos, bias)` loops to a fixpoint. For any atom with `from < pos < to` it jumps to the side given by `bias`, or to the nearer side if bias is 0 (cursor.ts:140-154). `skipAtoms` derives bias from the direction of motion (`oldPos.head > pos.from ? -1 : 1`, :177-180). Mouse selections are fixed up with `skipAtomsForSelection` only for `userEvent == "select.pointer"` (domchange.ts:177-178). Deletion uses the same function to widen a delete that lands inside an atom (domchange.ts:229-231).
- **Pitfall (Marijn, forum):** atoms are *open* at both ends, so the caret can sit both before and after a hidden range, and arrowing across `#|1` takes two presses. "If you don't want that, you'd have to give it a range that also covers the position … Or use a custom transaction filter" (https://discuss.codemirror.net/t/decorations-replace-and-cursor-motion/9330, post 2).
- **Block replace vs vertical motion:** "Selection *can* be inside the range covered by a block replacement, but the default vertical cursor motion commands won't put it there… `posAtCoords` won't work on them" (https://discuss.codemirror.net/t/cursor-movement-with-replacing-decorations/9491, post 2). silkdown makes this a rule: "The cursor cannot enter a `block: true` replaced range via arrow keys. Period." (silkdown/docs/gotchas.md:26).
- **Hit-testing over hidden content**: `posAtCoords` first finds the block by height (`elementAtHeight`). A non-text block (widget) returns `block.from` or `block.to` depending on which half was clicked (cursor.ts:215-216). Inside a line, `InlineCoordsScan.scanTile` scans child tiles. Widgets with `PointWidget` flags have no rects (:373). A replaced child resolves to `positions[i]` or `positions[i+1]`, its two edges (:376-379). So **a click can never land inside a replaced range**, which Marijn confirms ("It shouldn't be possible to put the cursor inside a replaced range with the mouse", thread 9330).
- **`assoc` decides which glyph a boundary caret belongs to.** Marijn: "The selection drawing logic takes both the position and the text size from the associated character" (https://discuss.codemirror.net/t/cursor-height-and-decorations/4968). This matters for mixed font sizes, e.g. a heading-sized caret at a boundary.

### 1.4 Invariants CM6 enforces [F]
| invariant | how |
|---|---|
| Sets are sorted by (from, startSide) | throws in `RangeSetBuilder.addInner` |
| Marks are non-empty; widgets and line decorations are zero-length | `range()` overrides throw |
| A replace is not inverted; a zero-length replace needs sensible sides | `PointDecoration.range` throws (decoration.ts:353-355) |
| Dynamic (selection-dependent) decorations cannot change vertical structure | throws in the tile builder; the heightmap reads static decorations only |
| Ordering at one position is total | integer side bands |
| Widgets are reused across rebuilds | `eq`/`compare` |

### 1.5 Implications for pile [O]
1. Use **one sorted interval structure with integer sides** in `pile-markdown` (a `Decorations` type built only through a builder that asserts order, and that is mappable through `ChangeSet` with per-kind `MapMode`). It should be a sorted `Vec` plus chunking, not a tree. Overlap goes to a second layer, as CM6 does.
2. **Split decorations by type into "structural" and "cosmetic"** so the bad state is inexpressible. CM6's rule is a runtime throw that atomic-editor hit in production (§6.3). In Rust: `BlockDecorations` (block widgets, multi-line replaces; computed from the *parse*, never from selection) vs `InlineDecorations` (marks, single-line hides; may depend on selection). The heightmap and the virtualiser consume only the first type.
3. Reveal is a function `hidden = f(parse, selection)` that returns the **inline** set. It must be recomputed on doc change *always* (atomic-editor bug §6.3) and on selection change.
4. Atomic behaviour: Typora's rule (reveal the span the caret touches) makes hidden markers *adjacent to the caret visible*. So the caret never needs to *enter* a hidden range by arrow keys. Unlike CM6, motion in pile should be defined over **visible caret stops** computed by the layout, not raw graphemes plus a post-hoc skip. See §4.

---

## 2. Height map, viewport, measure cycle, scroll anchoring

### 2.1 Height map [F]
- A balanced binary tree of `HeightMap` nodes: `HeightMapBranch{left, break, right}` (heightmap.ts:473-486), rebalanced when one side is more than 2× the other (:554-556). Leaves:
  - `HeightMapText`: one line, with `collapsed` (replaced chars), `widgetHeight` and `breaks` (:301-304).
  - `HeightMapBlock`: a block widget.
  - `HeightMapGap`: **runs of plain lines that have never been measured**.
- Gaps hold only plain text: "We know there can't be widgets or collapsed ranges in those lines, because they would already have been added to the heightmap (gaps only contain plain text)" (:436-439). A line becomes an explicit node as soon as a height-relevant decoration touches it (`NodeBuilder.point`, :627-643).
- **Estimates come from a `HeightOracle`**: `lineHeight`, `charWidth`, `textHeight`, `lineLength`, plus `heightSamples` (:12-75).
  - `heightForLine(len)` = lines-needed × lineHeight when wrapping (:29-33).
  - `heightForGap` estimates wrapped lines from character counts (:22-27).
  - `mustRefreshForHeights` marks the oracle stale when a *new* distinct line height (rounded to 0.1px) is seen (:41-53). Then the whole map is rebuilt with `refresh=true` (viewstate.ts:336-356).
- A text line's estimate is `max(widgetHeight, heightForLine(length - collapsed)) + breaks*lineHeight` (heightmap.ts:333-334). So hidden characters reduce the *estimated* wrap count.
- **Measured heights overwrite estimates**: `updateHeight(oracle, offset, force, MeasuredHeights{from, heights[]})`. A gap that receives measurements splits into `HeightMapText` nodes for the measured lines plus the remaining gaps (:440-462). `heightChangeFlag` records whether anything actually changed by > `Epsilon = 1e-3` (:144, 165-170).
- **Edits**: `applyChanges` extends each change to whole lines, rebuilds nodes for the new text with `NodeBuilder.build` and splices them in (:183-202). `HeightMapText.replace` keeps the old measured height if the new node is a single line within 10 chars of the old length (:315-322). That avoids a height flash on every keystroke.
- **Which decoration changes invalidate heights**: `heightRelevantDecoChanges` compares only *points* that are non-empty or height-relevant (:719-733). In `ViewState.update` these ranges merge with content changes (viewstate.ts:228-234).
- `BlockInfo{from, length, top, height, _content}` is the public query record. `type` is `Text | WidgetBefore | WidgetAfter | WidgetRange`, or an array for a line split by block widgets (:88-138). Queries: `lineAt(value, ByPos|ByHeight|ByPosNoHeight)`, `blockAt(height)`, `forEachLine`.

### 2.2 Viewport and visibleRanges [F]
- `VP.Margin = 1000` px of over-render, split between top and bottom by scroll bias (viewstate.ts:52-56, 391-399):
  `marginTop = 0.5 - clamp(bias / Margin / 2, ±0.5)`. If scrolling down, more margin goes below.
- `viewportIsAppropriate`: covers the visible area plus ≥10 px (up to `Margin/4` with bias), and does not extend more than 2×Margin past it (:427-436). The viewport is only recomputed when this fails. This gives hysteresis, so there is no churn on small scrolls.
- **Extra single-line viewports** for the selection anchor and head when they are outside the main viewport, "so that the DOM selection doesn't fall in a gap" (:159-162, 194-205).
- `visibleRanges` = the viewport minus large collapsed ranges: `RangeSet.spans(deco, vp.from, vp.to, {span: push}, 20)`. Only replaced ranges ≥ 20 chars split it (:558-581). Plugins build decorations over `visibleRanges` (silkdown plugin.ts:93).
- Line gaps: for "ridiculously long" lines, a `LineGapWidget` replaces off-screen parts of a line (:63-104, 453-550). That probably isn't needed for prose [O].
- `BigScaler`: above `MaxDOMHeight = 7e6` px, off-viewport heights are scaled (:59, 692+). This is a DOM limitation; GPUI has no such cap [INFERENCE: f32 pixels lose precision at ~1.6e7].

### 2.3 Measure cycle [F]
- `requestMeasure({read, write?, key?})` coalesces into one `requestAnimationFrame` (editorview.ts:577-580; extension.ts:270-280). "read … Should *not* mutate the document"; "write … Should *not* do anything that triggers DOM layout".
- `measure()` loops at most ~6 times (editorview.ts:432-450, warns `"Viewport failed to stabilize"`). Each pass:
  1. `viewState.measure()` reads geometry and line heights → flags (viewstate.ts:267-389).
  2. If the viewport didn't change, run all `read`s, then update plugins and DOM, then all `write`s (editorview.ts:452-477).
  3. Then either perform a pending `scrollTarget` (`docView.scrollIntoView`) and loop again, or apply **scroll anchoring** and loop again (:479-500).
- Update flags: `Viewport`, `ViewportMoved`, `Height`, `Geometry`, `Focus`. Layers re-measure on `geometryChanged` (layer.ts:242-245).

### 2.4 Scroll anchoring [F]
- Before measuring: anchor = `scrollAnchorAt(scrollOffset)` = the line block at `scrollTop + 8`, or the first viewport line if that is far off (viewstate.ts:602-605). Its `from` and `top` are recorded. If scrolled to bottom, the anchor is the document end (editorview.ts:433-442).
- On a doc change, the anchor position is mapped through the changes: `scrollAnchorPos = changes.mapPos(scrollAnchor.from, -1)` (viewstate.ts:237-243).
- After measuring, `diff = newTop(anchorPos) - anchorHeight`. If `|diff| > 1`, scroll by `diff`. This is gated on: the editor owns the scroller, **or it has focus, or a wheel/touch event happened in the last 100 ms** (editorview.ts:487-498). Any user scroll invalidates the anchor (`Math.abs(scrollOffset - this.viewState.scrollOffset) > 1` → `scrollAnchorHeight = -1`, :428).
- `scrollSnapshot()` → an effect that restores `lineBlockAt(pos).top - yMargin` exactly (editorview.ts:927-931; docview.ts:515-519). This is how state swaps keep scroll.

### 2.5 scrollIntoView [F]
- A transaction with `scrollIntoView: true` becomes `ScrollTarget(main cursor, "nearest","nearest", cursorScrollMargin)`, mapped through later transactions (editorview.ts:304-315; extension.ts:67-74). If the head is outside the viewport, `getViewport` re-centres the viewport on the target first (viewstate.ts:400-415).
- `docView.scrollIntoView`: take `coordsAt(head)` (union with the anchor for non-empty ranges), add `scrollMargins`, then `scrollRectIntoView` up the scroll-parent chain (docview.ts:527-544).

### 2.6 Implications for pile [O]
1. **Keep CM6's split between an estimated tree and measured leaves, at block granularity.** pile's unit is a markdown block, not a line. Store `Block{byte_len, height, measured: bool}` in a sum-tree or Fenwick-indexed vector keyed by block index. The estimate comes from an oracle (`line_height × est_rows(len − hidden_len, width)`). Measured heights come from `shape_text` in prepaint.
2. Prior research says GPUI `ListState::remeasure_items` "anchors scroll at the same pixel offset in the top item" (docs/research/block-editor/gpui.md:56, citing gpui/elements/list.rs:405-414). That is CM6's anchor rule (anchor = top visible block + offset). If we use `list()`, we get that for free. A custom element must reimplement editorview.ts:426-500, including the **"only when focused or the user recently scrolled" gate** and **"invalidate the anchor when the user scrolls"**.
3. GPUI has no async read/write split: layout happens in `prepaint` in the same frame. CM6's ≤6-iteration loop collapses into "lay out the visible blocks → if any estimated height became measured and the anchor moved, adjust the offset → lay out again (bounded)". Keep the bound and the warning.
4. Keep the **extra viewport for the selection endpoints**. In GPUI the endpoint blocks must stay laid out so that `bounds_for_range` (IME) and the caret have real geometry.
5. Make `HeightMapText.replace`'s "keep old height if the line is about the same length" rule a block-level rule: on edit, keep the old measured height until the next layout instead of dropping to the estimate.

---

## 3. Composition / IME

### 3.1 CM6 contenteditable path [F]
- `InputState.composing`: -1 = none, otherwise the number of changes made during the composition. Comment: "used to avoid treating the start state of the composition, before any changes have been made, as part of the composition" (input.ts:45-49). `view.composing` = `composing > 0`, `view.compositionStarted` = `>= 0` (editorview.ts:112-118).
- `compositionstart` sets 0 (input.ts:816-824). `compositionend` resets, records `compositionEndedAt`, and either flushes pending DOM mutations or, after 50 ms with no change, forces `view.update([])` to clear the composition view (:826-847).
- Key events during composition are ignored. On Safari, a keydown that arrives after `compositionend` within 100 ms is also ignored (the Enter-confirms-candidate ordering bug) (input.ts:170-183). Safari also "will occasionally forget to fire compositionend at the end of a dead-key composition" (:901-904).
- Changes are tagged `input.type.compose` (`.start` for the first). History uses this for grouping (domchange.ts:285-295).
- **Keeping the composed text stable**:
  - `DocView.update` finds the DOM text node holding the composition and computes its range in old and new coordinates (docview.ts:71-86, 606-616).
  - It refuses multi-line compositions ("Don't try to preserve multi-line compositions", :610-611) and ones whose text doesn't match the doc (:612).
  - The tile builder then emits that exact text node, plus its parent mark and line elements, unchanged: "Compositions need to be handled specially, forcing the focused text node and its parent nodes to remain stable at that point in the document… Must not reuse DOM across composition" (buildtile.ts:412-423, 68-98; context gathered by `getCompositionContext`, :574+). Decorations may change around it, but **that node is not re-rendered**.
  - The composed range is re-added to the changed ranges on the next update so it gets redrawn after composition (docview.ts:81-86).

### 3.2 CM6 EditContext path (closest analogue to GPUI's `EntityInputHandler`) [F]
`EditContextManager` (domobserver.ts:527-746). The app owns the text and the platform asks for ranges:
- **A window of the doc**, not the whole doc: `from/to = head ± CxVp.Margin` (:530-534, 703-707). That matches GPUI's `text_input_editable_range` idea (docs/research/block-editor/gpui.md:49).
- `textupdate` → diff → dispatch. If the editor didn't accept the change (`pendingContextChange` still set), **revert the context to the editor's state** (:554-597, 715-721).
- `applyEdits` pushes editor-side changes into the context minimally ("touching that sometimes breaks series of multiple edits made for a single user action on some Android keyboards", :535-540, 650-683).
- **Composition drift**: "EditContext does not respond well to having its content updated during a composition (see #1472)". While composing, if a non-typing transaction touches the window, the manager stops updating the context and keeps an offset mapping (`drifted`, `contextBase`, `editorBase`), then resets on `compositionend` (:542-544, 631-639, 685-693, 738-746).
- `characterboundsupdate` → `coordsForChar(i)` per character (:598-607). `textformatupdate` → IME underline styles become decorations (:608-624). The control and selection bounds are pushed in a measure `read` (:642-647).
- Missed `compositionend` workaround: an empty-insert deletion during composition next to a non-word char ends it (:592-596, https://discuss.codemirror.net/t/a/9514).

### 3.3 Live-preview plugins and IME [F]
- silkdown: `update(u) { if (u.view.composing) return; ... }`. "Don't churn decorations mid-composition; the IME relies on a stable DOM" (silkdown/packages/core/src/plugin.ts:68-71). gotchas.md:36-49 says this **cannot be tested by Playwright** (synthetic events don't flip `composing`) and gives a manual smoke test: `****` with the caret at 2, type 你好.
- atomic-editor changelog: table cells rebuilt their DOM on every input event and "cancelled an in-progress composition — dropping CJK input, accents, and dictation" (atomic-editor/CHANGELOG.md:122-125).
- silkdown ux-guide: "Allow the IME's pre-edit text to render in its native style … without the editor inserting decorations on top of it" (docs/ux-guide.md:438-440).

### 3.4 Implications for pile [O]
1. **Freeze the reveal set while marked text exists.** In `pile-editor`, `marked_range: Option<Range>` gates the decoration recompute: no inline-decoration recompute while `marked_range.is_some()`. Decorations are mapped through the composition edits instead (`map`, not rebuild). Rebuild on `unmark_text`. This is silkdown's guard, made structural.
2. Unlike silkdown's guard, **doc-change mapping still happens** (atomic-editor bug §6.3). The freeze stops *recomputation from selection*, never position mapping.
3. Expose to the IME only the active block (EditContext window ≈ `text_input_editable_range`). Revert unaccepted IME edits rather than diverging.
4. Refuse to keep a "stable composition" across a block split, as CM6 refuses multi-line compositions. Enter during composition commits first.
5. Tag composition transactions (`input.compose{start}`) so history groups each commit as one step.
6. Testing: GPUI lets tests call `replace_and_mark_text_in_range` directly, so the IME guard *can* be unit-tested in pile, unlike silkdown's Playwright limitation [INFERENCE: velotype has such tests, runtime/tests.rs L2041-2164 per docs/research/block-editor/ecosystem.md:181].

---

## 4. Vertical motion, goal column, posAtCoords/coordsAtPos, wrap, bidi

### 4.1 CM6 [F]
- **The goal column is in pixels and lives in the selection**: `SelectionRange.goalColumn`, packed into flags (state/src/selection.ts:62-65, 196-201). `moveVertically` sets `goal = startCoords.left - contentRect.left` if unset. The resulting cursor carries `goal` forward (cursor.ts:115-136). Any non-vertical motion produces a range without one, which resets it.
- **Vertical motion is a y-scan through `posAtCoords`**, not a line-index computation (cursor.ts:128-137):
  ```ts
  for (let scan = 0;; scan += halfText) {
    let y = startY + (dist + scan) * dir
    let pos = posAtCoords(view, {x: resolvedGoal, y}, false, dir)!
    ...
    if (!posCoords || (forward ? mid > startY : mid < startY))
      return EditorSelection.cursor(pos.pos, pos.assoc, undefined, goal)
  }
  ```
  Steps are `textHeight/2`, and the loop stops when the found position's midline has passed the start. That handles wrapped rows, variable line heights and widgets uniformly.
- `posAtCoords(..., scanY)` skips non-text blocks and line padding when used for vertical motion: "try to skip widgets and line padding" (cursor.ts:189-205). Outside the viewport it returns an **imprecise estimate** from the heightmap (`posAtCoordsImprecise`) unless `precise` (:206-214).
- **Inline hit-test** = a binary-search-ish scan over grapheme or child-tile rects, robust to bidi. When the midpoint was already seen it falls back to random probing (cursor.ts:264-348). The result carries `assoc` (`after` → `assoc=-1`) (:358).
- `coordsAtPos(pos, side)` resolves a tile at `(pos, side)`. Widgets can override `coordsAt`. Then bidi is adjusted (editorview.ts:772-780; docview.ts:346-353; decoration.ts:148-153).
- Wrapped-line boundary: `moveToLineBoundary` with `includeWrap` uses `posAtCoords` at the editor's left/right edge at the caret's y (cursor.ts:65-77). `assoc` decides which visual row a wrap-point caret is on, and the view enforces it after layout (`mustEnforceCursorAssoc`, viewstate.ts:261-264, 376-381; docview.ts:259-273).
- **Bidi**: `moveVisually` moves strictly visually per bidi span. The comment admits some logical positions become unreachable in multi-isolate cases, accepted as the lesser evil (bidi.ts:412-424). Lines longer than `MaxBidiLine` get trivial order (editorview.ts:831-832).

### 4.2 Implications for pile [O]
1. Store `goal_x: Option<Px>` in the selection (pile-markdown's `SelectionRange`). Set it on first vertical move and clear it on any other motion or edit, as CM6 does.
2. Implement vertical motion as **a y-scan over laid-out geometry** (`position_for_index`/`index_for_position` on each block's `WrappedLine`) with half-line steps that skip block padding and widgets. This is what makes headings of different sizes, tables and images work without special cases. For blocks outside the laid-out viewport, use the heightmap estimate, as CM6's imprecise mode does.
3. Hit-testing must snap to **visible caret stops**: a click inside a hidden span resolves to its edges (CM6 replace-tile behaviour). Because of Typora's rule, the moment the caret lands next to a span, that span reveals, which shifts the layout. That is the "click shifts text under the mouse" bug in §6.3. The fix is atomic-editor's pointer-down freeze.
4. GPUI has no affinity at wrap points (docs/research/block-editor.md:79). Copy CM6's `assoc: -1|1` on the cursor and use it in `coordsAtPos` and in caret painting (which row, and which glyph's size).

---

## 5. Selection drawing

### 5.1 CM6 [F]
- `drawSelection()` = `cursorLayer` (above text) + `selectionLayer` (below text) + hides the native selection with CSS (draw-selection.ts:49-57, 70-139). The cost is noted: "it requires an extra DOM layout cycle for many updates" (:45-48).
- **Layers are measured in a read phase and drawn in a write phase**. `LayerMarker{eq, draw, update?}`, and markers are diffed against the previous set to avoid DOM churn (layer.ts:18-26, 219-291). A redraw happens on doc, selection or viewport change, on `geometryChanged`, and by default on every docView redraw (layer.ts:239-250; draw-selection.ts:85-91, 119-121).
- **Caret** = `RectangleMarker.forRange(empty)` → one rect from `coordsAtPos(head, assoc || 1)` with null width (layer.ts:73-78). Blink restarts on each selection transaction by toggling between two animation names (draw-selection.ts:85-87).
- **Range rectangles** (`rectanglesForRange`, layer.ts:102-191):
  - Clip to the viewport.
  - Find `startBlock`/`endBlock`. If they are text and wrapping is on, narrow to the *visual row* via `wrappedLine` (posAtCoords at the left and right editor edges, :91-100).
  - Same visual row → one row of pieces. Otherwise three parts: a **top** piece (from `from` to the right edge), a **between** full-width rect (`leftSide..rightSide`, from `top.bottom` to `bottom.top`), and a **bottom** piece (from the left edge to `to`) (:120-132).
  - Within a row, split by `visibleRanges` × doc line × **bidi span**, and union the top/bottom (:166-184). Open sides extend to the content padding edge (:159-163).
  - Widgets contribute a zero-height edge at their top or bottom (`drawForWidget`, :187-190). Coordinates use the `±2` side kludge to land on the correct side of block widgets (:149-154).
  - If the top and bottom rows are adjacent text, they meet at the midpoint so there is no gap (:129-130).

### 5.2 Implications for pile [O]
1. Selection painting is **a pure function of (selection, layout of visible blocks)** that returns rects, diffed against the last frame. In GPUI it is simpler: compute the rects in prepaint and `paint_quad` them before the text. No read/write split.
2. Copy the **top / between / bottom** decomposition, but per *block*. pile blocks may differ in width and indent (lists, quotes, tables), so "between" is one full-content-width rect per spanned block (or per block gap), not one rect for the whole span [O]. Typora fills selected blocks fully; check against `docs/research/typora.md` when designing.
3. Hidden ranges inside a selection add no width (they have no glyphs), and revealed ones paint normally. Selecting across a hidden span **does not reveal it unless the caret (head) touches it** [O, Typora rule], which differs from silkdown's whole-line-span reveal.
4. Caret: rect from `coords_at(head, assoc)` with the height of the associated glyph's run (heading-sized carets in headings). Restart blink on each selection change.

---

## 6. Live-preview plugins

### 6.1 Reveal rules compared [F]

| project | hide mechanism | reveal unit | predicate |
|---|---|---|---|
| silkdown | `Decoration.replace({})` + same ranges as `atomicRanges` | **line range of the parent node** (Emphasis, heading, Link, fence) | `selectionTouchesLineRange`: any selection range shares a line with `[node.from, node.to)` (util/selection.ts:15-33). Revealed markers get a muted mark (`sd-mark`) (decorate/shared.ts:16, 29-41) |
| atomic-editor | `Decoration.replace` (via `pushReplace`), not atomic | **line**; a fence expands to all its lines; a Link's URL/marks use **node touch** | `activeLines` from all selection ranges **only if `view.hasFocus` and not read-only** (inline-preview.ts:386-393). Fence expansion :439-452. Link inclusive overlap `range.from <= node.to && range.to >= node.from` (:453-463, 487-496) |
| codemirror-live-markdown | `Decoration.mark` with a CSS class that animates `max-width`→0 (inline) or `font-size: .01em` (block). Nothing is removed from flow logically | **the marker node itself** (inline); line (block marks) | `shouldShowSource(state, mark.from, mark.to)`: inclusive overlap with any range, **false while drag-selecting** (core/shouldShowSource.ts:31-53; plugins/livePreview.ts:109-137; theme/default.ts:42-86) |
| rich-markdoc | `Decoration.mark` with a `cm-markdoc-hidden` class | **outermost containing node, subtree included** | `if ((ATXHeading* or InlineCode/Emphasis/StrongEmphasis/FencedCode/Link) && cursor.from >= node.from && cursor.to <= node.to) return false` (skips the whole subtree, so nested marks reveal too) (src/richEdit.ts:55-57). Main selection only |

Typora (per our research) reveals the **outermost inline span touching the caret, nested markers included**. rich-markdoc's "contains, skip subtree" matches it best, though it uses containment rather than touching. live-markdown's inclusive touch gives the right *adjacency* behaviour. pile wants **touch (inclusive) + outermost + subtree** [O].

### 6.2 Rendering choices [F]
- **Headings**: line decorations with per-level classes. silkdown `Decoration.line({class: "sd-h{n}"})` and hides `HeaderMark` + one space (decorate/heading.ts:8-36). atomic-editor applies line classes **unconditionally**, so "a heading line … is ~1.35em whether the `# ` prefix is currently hidden or revealed" (docs/architecture.md:52-58).
- **Lists**: silkdown adds only a line class and turns `TaskMarker` into an atomic checkbox widget, always (decorate/list.ts:17-37). The bullet marker is not hidden. atomic-editor replaces bullet `ListMark` with a `•` widget (always on) and gives every line owned by a `ListItem` the same hanging indent while hiding structural leading spaces (architecture.md:185-196). rich-markdoc styles the bullet unless the cursor is at it (richEdit.ts:59-61).
- **Code fences**:
  - silkdown puts line classes first/middle/last on every line and, when not revealed, hides the *contents* of the opening and closing fence lines with inline replace (the newline is kept, so an empty line stays) (decorate/fence.ts:22-52).
  - atomic-editor: clicking any line of a fence activates the whole fence (inline-preview.ts:439-452).
  - live-markdown and silkdown skip inline marks inside `FencedCode` (livePreview.ts:18-34).
- **Tables**:
  - silkdown: not decorated ("Tables (parsed but not decorated as widgets)", architecture.md:60).
  - live-markdown: a **block replace widget** from a `StateField` when untouched; when touched, raw source with a line class (plugins/table.ts:22-58). The rule "block decorations must be provided via StateField" is in the comment at :8.
  - rich-markdoc: block replace render unless the cursor is inside (renderBlock.ts:41-83).
  - atomic-editor: an **always-on** interactive `<table>` widget whose cells are contenteditable. Its `eq()` is "structure-only (row × column count), so CM6 keeps the existing DOM across per-keystroke dispatches and the caret survives edits". Each cell edit re-serialises the whole table into the source. Wide tables scroll inside the widget (architecture.md:221-252).
- **Images**: atomic-editor puts a block widget with `side: 1` at `line.to` (below the source line) and hides the source only on inactive lines (architecture.md:198-208; inline-preview.ts:686-690).

### 6.3 Problems they document [F]
1. **Layout shift on reveal** is "the single most repeated complaint across the category" (silkdown/docs/ux-guide.md:24-27). Obsidian users report "the lines shift and the cursor jumps" (https://forum.obsidian.md/t/…/109155). atomic-editor removed a block-level preview mode because each cursor move refolded blocks, which measured "~0.1 CLS per 10 cursor moves"; inline mode measured ~0.003 (architecture.md:44-62). Their rule: **line height depends only on block type, never on reveal state**.
2. **Click reveals text under the mouse.** "Clicking a heading used to reveal its `# ` prefix immediately — which shifted the heading text rightward under the user's cursor mid-click, sometimes promoting the click into a micro-drag selection." The fix is a capture-phase pointerdown that freezes reveal until 100 ms after pointerup, filtered to content (not the scrollbar) (atomic-editor/docs/architecture.md:123-142). live-markdown has the same freeze for drag selection (core/mouseSelecting.ts; pluginUpdateHelper.ts:35-65).
3. **Frozen decorations went stale and broke the heightmap**: the freeze also skipped rebuilds on doc changes, so a `## ` replace spanned a newly typed line break → `RangeError: Decorations that replace line breaks may not be specified via plugins`, `No tile at position`, broken scroll-into-view, content jumping. Fix: rebuild on doc change even while frozen (atomic-editor/CHANGELOG.md:147-157).
4. **Rebuilding on viewport change halts iOS momentum scrolling** (anchor conflict), so atomic-editor decorates the *whole* tree and forces a full parse with `ensureSyntaxTree` (inline-preview.ts:395-413). silkdown decorates only `visibleRanges` (gotchas.md:55-59). This is a trade-off.
5. **Widget margins break the heightmap**: a table with vertical `margin` made "the heightmap ran ~17 px short of reality for every line below the table", which misrouted clicks. Fix: padding (atomic-editor/CHANGELOG.md:278-285). The CM6 doc warns that "block-level decorations should not have vertical margins" (view/src/decoration.ts:63-67).
6. **Cursor "haunted" in hidden text** without `atomicRanges` (silkdown/docs/architecture.md:41-47). Atoms still give two caret stops per hidden range (thread 9330).
7. **Mid-typing emphasis flicker**: `**foo **` isn't emphasis by CommonMark flanking rules, so bold toggles on each space. atomic-editor supplements the marks on the focused line while the caret sits between matched delimiters (architecture.md:277-289).
8. **Decoration ordering exceptions** from revisiting nodes. Fix: one pre-order walk, `return false` after handling a node that owns its inline children (silkdown/docs/gotchas.md:18-22).
9. **Widget `eq` bugs**: rich-markdoc's `eq(widget) { return widget.source === widget.source }` is always true, so a changed block never re-renders (renderBlock.ts:24-26). Widget equality deserves tests.
10. **Selection painting and reveal of tables**: "The rendered table flickers to source view on every keystroke inside one of its cells" and "block collapses to its source view when the cursor enters any cell" are listed as category-killing (silkdown/docs/ux-guide.md:650-663, 183-187).

### 6.4 Implications for pile [O]
1. **Invariant: block height is independent of reveal state.** The block type sets font size and line height. Revealing `# ` or `**` may change *width* and so the wrap count, which is the residual shift. Options: accept it (Typora does), or follow silkdown's ux-guide and render revealed markers muted and narrow. This is a design decision for the plan, with atomic-editor's CLS numbers as evidence.
2. **Reveal is frozen during pointer interaction and IME, never during doc mapping.** Encode this as `RevealPolicy { frozen_by: PointerDown | Composing }` and apply it only to the *selection input* of `hidden = f(parse, selection)`. Positions are always mapped.
3. Reveal predicate = Typora's: the outermost inline span whose closed range `[from, to]` contains the caret head (touch is inclusive), with all nested markers revealed. Block markers (`#`, `>`, list, fence) reveal when the caret is in the block. A fence reveals as a whole (atomic-editor). Selection ranges don't reveal spans they merely cover (unlike silkdown). Pin this down with tests like silkdown's e2e `reveal.spec.ts`.
4. **Tables**: never flip the whole table to source. Use a grid (atomic-editor, Typora) whose cells map to source ranges, with re-serialisation through the tables model in pile-markdown. Its widget identity must be structural (rows × cols) so the caret and IME survive keystrokes.
5. Images and other block widgets are **structural decorations from the parse** (not selection-dependent), they have no margins (height must include all spacing), and they declare an estimated height until loaded.
6. A partial parse must never leave content undecorated. Either parse the whole document (pulldown-cmark/markdown-rs are whole-doc parsers anyway [INFERENCE]) or invalidate decorations when the parse extends.

---

## 7. What pile-editor should copy from CM6's view layer and what GPUI changes

**Copy (concepts; MIT, so code is allowed with attribution):**
1. **Positions are source byte offsets. The view is `f(state, decorations)`.** Decorations are a sorted, chunked, layered interval set with integer side bands for total ordering, a builder that asserts order, and `map(ChangeSet)` that skips untouched chunks (decoration.ts:171-185; rangeset.ts:133-153, 283-305, 485-496).
2. **The structural/cosmetic split, made a type instead of a runtime throw.** Block widgets and line-break-spanning replaces come only from the parse (`BlockDecorations`). Selection-dependent reveal can produce only `InlineDecorations` (marks, single-line hides). The heightmap reads only the former (editorview.ts:1054-1062; buildtile.ts:515-519; viewstate.ts:685-690).
3. **Widget identity via `eq`** so rebuilt decorations keep their layout and state (decoration.ts:101-129). Structural `eq` for tables (atomic-editor).
4. **Height map**: per-block `{len, height, measured}`. Estimates from an oracle that refreshes when new line heights appear. Measured heights from layout overwrite estimates. On edit, keep the old height for a "same-size" block until re-measured (heightmap.ts:12-75, 315-334, 433-468).
5. **Viewport with margin + hysteresis + scroll bias**, plus mini-viewports that keep the selection endpoints' blocks laid out (viewstate.ts:52-56, 194-205, 391-436).
6. **Scroll anchoring**: anchor = (block at top + 8px, its top). Map it through edits. After layout, correct by the diff. Only when focused or after recent user scroll; any user scroll drops the anchor (editorview.ts:426-500; viewstate.ts:237-243, 602-605).
7. **ScrollTarget as a deferred effect** mapped through later transactions, resolved after layout, with margins; plus `scroll_snapshot` for mode switches (editorview.ts:304-315, 927-931; docview.ts:514-544).
8. **Goal column in pixels stored on the selection; vertical motion as a y-scan through hit-testing** that skips widgets and padding and falls back to estimates off-screen (cursor.ts:112-137, 186-222).
9. **`assoc` on cursors** for wrap points, bidi boundaries and caret glyph size (selection.ts:49; layer.ts:75).
10. **Selection rects**: per range, top row / between / bottom row, split by bidi span and visible range. Diff against the previous frame (layer.ts:102-191).
11. **IME window + revert-on-reject + drift mapping** from `EditContextManager`. The composed text is never re-rendered under the IME, and reveal is frozen while composing. Compose transactions are tagged for history (domobserver.ts:527-746; buildtile.ts:412-423; domchange.ts:285-295).
12. From the plugins:
    - Reveal frozen during pointer-down (atomic-editor).
    - Doc-change mapping never frozen (atomic-editor 0.4.2).
    - Line height depends only on block type.
    - Block widgets have no external margins.
    - Single pre-order walk over the parse.

**What GPUI changes:**
1. **No DOM, no read/write phases.** `prepaint` shapes the visible blocks (`shape_text` → `WrappedLine`), so measurement is synchronous with layout. CM6's ≤6-pass `measure()` loop becomes a bounded re-layout when estimates turn into measurements and the anchor moved. Keep the bound.
2. **Hit-testing and coords come from our own layouts** (`index_for_position`/`position_for_index` per block). CM6 needed tiles, DOM ranges and bidi probing. We still need a way to map visible positions to source positions per block (writ's SegmentMap and zorite's hidden_runs are the precedents, per docs/research/block-editor/gpui.md:105).
3. **Hidden text is *removed from the shaped string*** (display string + display→source map), not a zero-width DOM node. Caret stops are therefore exactly the display boundaries plus revealed markers. This fixes CM6's "two stops around an atom" by construction: one display boundary maps to one source position, chosen by bias.
4. **IME** is `EntityInputHandler` with UTF-16 over a window we choose (`text_input_editable_range`), much like EditContext. There are no mutation observers, DOM diffing, Android or Safari workarounds, or composition text nodes to protect. Instead we draw the marked text ourselves and must keep its block's layout unchanged (no reveal flips) until `unmark_text`. The guard is unit-testable by calling the handler directly.
5. **One font size per `shape_text` call** (docs/research/block-editor.md:78). Per-block font size is natural. Inline size changes (CM6's mixed-size marks) are not available, which happens to enforce "height by block type".
6. **Virtualisation**: GPUI `list()`/`ListState` already provides variable heights, `remeasure_items` with top-item pixel anchoring, `scroll_to(ListOffset)` and `bounds_for_item` (docs/research/block-editor/gpui.md:56). That covers most of §2 if each block is a list item. The cost is that cross-block selection, carets and the extra endpoint viewports must work through per-item bounds. A single custom element would mean porting heightmap.ts plus the anchor loop ourselves. The spike in block-editor.md:127 decides.
7. **Selection and caret painting** are `paint_quad`s in the editor element. No native selection to hide and no layer DOM diffing, but the blink timer and diffing to avoid repaint are ours.
8. **No 7e6 px DOM cap**, so no `BigScaler`. Use f64 or block-relative offsets for very long documents [INFERENCE: f32 precision is ~1 px at 1.6e7].
9. **No line gaps for huge lines**: shaping a 1 MB paragraph is still a cost. Defer it to the spike [O].
