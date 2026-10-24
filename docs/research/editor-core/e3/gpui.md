# E3 research: the GPUI element API for `pile-editor`

Scope: the GPUI APIs E3 builds on (custom `Element`, text shaping, painting, input, timers, tests), checked
against the gpui-pre version pile actually builds, plus what can be reused from gpui-base's editor and Zed.
The decisions in D9–D15/D18 are taken as given; this note only works out how to build them.

**Pinned version.** `Cargo.lock` has exactly one `gpui-pre`, **0.3.9** (`Cargo.lock:2807-2809`), and that is
what gpui-kit 0.7.3 uses (`vendor/README.md`: "0.7.1 → 0.7.3 … gpui-pre 0.3.8 → 0.3.9"). Path abbreviations:

- `G` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.9/src`
- `GM` = `…/gpui-pre-macos-0.3.9/src`, `GP` = `…/gpui-pre-platform-0.3.9/src`
- `GB` = `vendor/gpui-base/src`
- `Z` = `~/ref/zed/crates/editor/src` (commit `f16f965`)

Line numbers that PLAN cites for 0.3.8 have moved in 0.3.9. For example `handle_input` is now `G/window.rs:5391`,
where the plan says 5253. `TextRun` is still at `G/text_system.rs:1228`.

---

## 1. The custom `Element`

### API (`G/element.rs:52-115`)
```rust
pub trait Element: 'static + IntoElement {
    type RequestLayoutState: 'static;
    type PrepaintState: 'static;
    fn id(&self) -> Option<ElementId>;
    fn source_location(&self) -> Option<&'static panic::Location<'static>>;
    fn request_layout(&mut self, id: Option<&GlobalElementId>, inspector_id: Option<&InspectorElementId>,
                      window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState);
    fn prepaint(&mut self, id, inspector_id, bounds: Bounds<Pixels>, rl: &mut Self::RequestLayoutState,
                window: &mut Window, cx: &mut App) -> Self::PrepaintState;
    fn paint(&mut self, id, inspector_id, bounds: Bounds<Pixels>, rl: &mut Self::RequestLayoutState,
             pp: &mut Self::PrepaintState, window: &mut Window, cx: &mut App);
    fn a11y_role(&self) -> Option<accesskit::Role> { None }   // needs a non-None id to be in the tree
}
```
You also need `impl IntoElement for X { type Element = Self; fn into_element(self) -> Self { self } }`, as
`GB/input/base/element.rs:2354` does.

### Which phase may call what (each is enforced by a `debug_assert_*` in `G/window.rs`)

| Phase | Calls allowed | Source |
|---|---|---|
| prepaint | `insert_hitbox` | `:5295` |
| prepaint | `set_focus_handle` | `:5332` |
| prepaint | `with_element_offset` | `:4182` |
| prepaint | `set_tooltip` | `:4148` |
| paint | `paint_quad` | `:4684` |
| paint | `paint_layer` | `:4533` |
| paint | `on_mouse_event` | `:5432` |
| paint | `on_key_event` | `:5455` |
| paint | `on_action` | `:6889` |
| paint | `set_key_context` | `:5323`; in Zed this is a prepaint call |
| paint | `handle_input` | `:5391` |
| paint | `set_cursor_style` | `:4127` |
| either | `with_content_mask` | `:4163` |
| either | `with_element_state` | `:4381` |

### State across frames
- `window.with_element_state::<S, R>(global_id, |Option<S>, &mut Window| -> (R, S))` (`G/window.rs:4381`)
  stores state under the element's `GlobalElementId`. The element needs `id()` to return `Some`.
  `with_optional_element_state` (`:4456`) handles an element whose id may be absent.
  `use_keyed_state` / `use_state` (`:4338`, `:4364`) return an `Entity<S>`.
- **Recommendation:** keep all persistent layout in the `MarkdownEditor` entity, not in element state. Element
  state exists only during prepaint and paint. D11 needs the layout outside those phases too: input handlers,
  `bounds_for_range`, `impl Layout` for vertical motion and AccessKit all read it.
  - Zed does the same. `EditorElement` holds `Entity<Editor>`, and position data travels to its handlers in an
    `Rc<PositionMap>` cloned into each listener (`Z/element/mouse.rs:362-366`).
  - gpui-base does the same. `InputBaseState` owns `last_layout`, and the element writes it back
    (`GB/input/base/state.rs:3407`, `index_for_mouse_position`).
- [INFERENCE] Shape: `struct EditorElement { editor: Entity<MarkdownEditor>, style: EditorStyle }`. Prepaint
  updates `editor.layout` (the `BlockLayout` cache, heights and the viewport). Prepaint returns an
  `Rc<FrameGeometry>`, and paint clones it into the mouse listeners.

### Filling the parent and scrolling itself
- In `request_layout`, use a full-size style and no children:
  `let mut s = Style::default(); s.size.width = relative(1.).into(); s.size.height = relative(1.).into(); s.flex_grow = 1.;`
  then `window.request_layout(s, [], cx)` (`G/window.rs:5209`). This is exactly what gpui-base's multi-line
  input does (`GB/input/base/element.rs:2500-2525`).
- `request_measured_layout(style, measure)` (`:5238`) is the auto-height alternative (content-sized). It is not
  needed for a scrolling editor.
- **Do the scrolling yourself.** Don't wrap the element in `overflow_y_scroll()`.
  - Keep `scroll: (block id, offset px)` in the entity (D12).
  - In prepaint, resolve the anchor to a pixel `scroll_y` and position blocks at `bounds.origin.y + block_top - scroll_y`.
  - Wrap all painting in `window.with_content_mask(Some(ContentMask { bounds }), …)`, as Zed does
    (`Z/element.rs:10062`).
  - Child `AnyElement`s (images, table grids) go through `element.prepaint_at(origin, window, cx)` and
    `element.paint(window, cx)`, as Zed does for inline elements (`Z/element.rs:7796-7808`).

### Pitfalls
- Hitboxes made in prepaint are only valid during that frame. Handlers registered in paint are dropped at the
  next frame (`on_mouse_event` doc, `G/window.rs:5427-5431`). Never store a `Hitbox` in the entity.
- The bounded layout loop in D12 can re-enter `prepaint` recursively. Zed calls `self.prepaint(...)` again with a
  depth counter (`Z/element.rs:9257-9279`). The cheaper equivalent is a `for pass in 0..MAX` loop inside one
  prepaint, which also avoids inserting hitboxes twice.

---

## 2. Text

### Shaping APIs (`G/text_system.rs`)
- `window.text_system() -> &Arc<WindowTextSystem>` (`G/window.rs:2462`). `WindowTextSystem` derefs to
  `TextSystem` (`text_system.rs:602-606`).
- `shape_text(text: SharedString, font_size: Pixels, runs: &[TextRun], wrap_width: Option<Pixels>, line_clamp: Option<usize>) -> Result<SmallVec<[WrappedLine; 1]>>`
  (`:750-882`).
  - It splits on `'\n'` and returns one `WrappedLine` per hard line.
  - The **runs must cover the `\n` bytes**: each newline consumes one byte of a run (`:851-856`).
  - Zero-length runs are filtered out (`:758`).
  - If the runs fall short you get `log::warn!("TextRuns do not cover…")` and a truncated line (`:774-777`).
- `shape_line(text, font_size, runs, force_width: Option<Pixels>) -> ShapedLine` (`:638-686`) shapes a single
  line with no wrapping. It debug-asserts that the text has no `\n`.
- `shape_line_by_hash(text_hash, text_len, font_size, runs, force_width, materialize_text)` (`:689-748`) looks up
  the cache without building a contiguous string. A `ShapedLine` built this way has `text == ""`.
- `layout_line(text, font_size, runs, force_width) -> Arc<LineLayout>` (`:886`) returns the bare layout without
  decorations.
- Font queries:
  - `resolve_font(&Font) -> FontId` (`:370`)
  - `bounding_box(font_id, size)` (`:409`)
  - `advance(font_id, size, ch)` (`:433`)
  - `em_width` (`:464`)
  - `layout_width(font_id, size, ch)` (`:446`)
- **`TextRun`** (`:1228-1241`) has the fields `len` (UTF-8 bytes), `font: Font`, `color: Hsla`,
  `background_color: Option<Hsla>`, `underline: Option<UnderlineStyle>` and
  `strikethrough: Option<StrikethroughStyle>`. **There is no size field** (D11).
- **`Font`** (`:1292-1308`) has `family`, `features`, `fallbacks`, `weight` and `style`. The helpers are
  `font(family)`, `.bold()` and `.italic()` (`:1318-1340`). Per-run fonts (bold, italic, a mono family for code
  spans) are just different `Font`s in successive runs: `font_runs` change on `font_id`
  (`:808-819`).
- `UnderlineStyle { thickness, color: Option<Hsla>, wavy }` (`G/style.rs:828-837`).
  `StrikethroughStyle { thickness, color }` (`:843-849`).

### Geometry: `WrappedLine` / `WrappedLineLayout` / `LineLayout`
`WrappedLine` (`G/text_system/line.rs:443-520`) derefs to `Arc<WrappedLineLayout>` and has `pub text`.
`WrappedLineLayout` (`line_layout.rs:277-460`) provides:

| API | Meaning |
|---|---|
| `len()` | unwrapped byte length |
| `width()` | `min(wrap_width, unwrapped width)` |
| `size(line_height)` | height = `line_height * (wrap_boundaries.len() + 1)` (`:313-318`), so **row count = `wrap_boundaries.len() + 1`** |
| `wrap_boundaries() -> &[WrapBoundary { run_ix, glyph_ix }]` | a boundary's byte index is `runs[run_ix].glyphs[glyph_ix].index` (`:290-294`, `:432-440`) |
| `ascent()`, `descent()`, `font_size()`, `runs()` | metrics |
| `index_for_position(p, lh) -> Result<usize, usize>` (`:348`) | `Ok` = on a glyph, `Err(ix)` = outside the row (left: row start, right: row end) |
| `closest_index_for_position(p, lh) -> Result<usize, usize>` (`:361`) | nearest boundary (for clicks and the vertical goal-x) |
| `position_for_index(ix, lh) -> Option<Point>` (`:428-458`) | `(x within row, row * lh)` |
| `unwrapped_layout: Arc<LineLayout>` | `x_for_index`, `index_for_x`, `closest_index_for_x`, `font_id_for_index` (`:59-136`); `width`, `ascent`, `descent`, `runs: Vec<ShapedRun { font_id, glyphs: Vec<ShapedGlyph { id, position, index, is_emoji }> }>` |

`ShapedLine` (`line.rs:43-262`) is the single-line form, with `len()`, `width()`, `with_len(len)` (Zed uses it to
make a replacement string count as the source length, `Z/element.rs:7517-7520`), `split_at(byte)` and
`cursor().take_until(byte)`.

### Painting text
- `WrappedLine::paint(origin, line_height, align: TextAlign, bounds: Option<Bounds>, window, cx) -> Result<()>`
  (`line.rs:460-488`).
- `WrappedLine::paint_background(...)` (`:491-518`) paints the `background_color` runs, wrapping across rows.
  **Call it before `paint`.** `paint` draws only glyphs, underlines and strikethroughs. The background pass is
  separate (`paint_line` `:521`, `paint_line_background` `:791-935`).
- Each row's baseline is `origin.y + (line_height - ascent - descent)/2 + ascent` (`line.rs:548-549`). So text is
  vertically centred in `line_height`, and the caret and selection rectangles should use the full row
  `[row*lh, (row+1)*lh)`.
- Glyphs outside the current content mask are culled (`line.rs:731-732`). Painting the whole block is safe;
  painting only visible blocks is the real saving.
- `paint_line` wraps its glyphs in `window.paint_layer(line_bounds, …)` (`line.rs:547`).

### `LineLayoutCache` behaviour (`line_layout.rs:462-670`)
- **Two frames.**
  - `current_frame` and `previous_frame` are both maps.
  - A lookup tries the current frame, then *moves* the entry from the previous frame (`:617-631`). Only a miss
    shapes text (`:632-664`).
  - `finish_frame` swaps the two frames and clears the new current one (`:586-600`). It is called once per
    `draw` (`G/window.rs:3507`).
  - So a line not laid out in frame N is gone by frame N+2.
- **The cache key holds no colours.** `CacheKey { text, font_size, runs: SmallVec<FontRun { len, font_id }>,
  wrap_width, force_width }` (`:931-948`). Colour, background and decoration changes reuse the shaped layout,
  because `DecorationRun`s ride alongside it.
  - Revealing a marker *with a muted colour only* does not reshape.
  - Revealing *text* (the `display_text` changes) does reshape, but only that block.
  - [INFERENCE] Keeping colour out of `FontRun` is why D11's `BlockLayout` cache can hold
    `Arc<WrappedLineLayout>` across frames itself. That is required for blocks that were laid out but scrolled off
    for more than one frame.
- `reuse_layouts` and `truncate_layouts` (`:523-584`) serve GPUI view caching (`AnyView::cached`). The editor
  doesn't need them.
- A font-generation bump (`TextSystem::add_fonts`) clears both frames (`:470-473`). D11's style epoch should
  include it.

### Wrapping rules (what `shape_text` actually does)
- `compute_wrap_boundaries` (`line_layout.rs:193-270`) uses glyph x positions, so per-run fonts are measured
  exactly.
  - A break is a candidate at a word start after a space, or at any non-word char (`:232-242`).
  - `is_word_char` (`line_wrapper.rs:501-535`) is a hand list (ASCII, Latin, Cyrillic, Vietnamese, Bengali and
    some punctuation). **CJK, Thai and other scripts count as non-word characters, so they break between any two
    characters.** That is acceptable for CJK and wrong for Thai, a known gap; see `infra.md` §2.2 for
    segmentation.
  - Trailing spaces stay on the earlier row: they are not hung or trimmed.
- **Don't use `LineWrapper`** (`line_wrapper.rs:29-180`, via `TextSystem::line_wrapper(font, size)`
  `text_system.rs:545`).
  - It measures with one font id per char-width cache, so it is wrong for mixed bold and mono runs.
  - gpui-base uses it (`GB/input/editor/display_map/text_wrapper.rs:413-476`) and then calls `shape_line` per row
    (`GB/input/base/element.rs:2085-2109`). That is why gpui-base keeps one font per input.

### Inline atoms (checkbox, inline image) between runs
- Zed's `LineFragment::Element { id, element: Option<AnyElement>, size, len }` (`Z/element.rs:7364-7372`) works
  because Zed lays out one *display row* at a time with `shape_line`, wrapping beforehand in its `WrapMap`.
  - Building rows: text fragments are shaped (`:7517-7520`). Element fragments are sized with
    `element.layout_as_root(size(available, Definite(line_height)))` (`:7485-7499`).
  - Prepaint: each fragment advances x by its width, and an element is vertically centred in the row
    (`:7790-7808`).
  - `x_for_index` returns `fragment_start_x` inside an element (`:8216-8237`). `index_for_x` maps any x inside an
    element to its start (`:8239-8265`).
- **`WrappedLine` has no element fragment.** Two ways to get one under D11's one-paragraph-per-block layout:
  1. **Placeholder glyph [INFERENCE, probe first].**
     - Map the atom's source range in the `ConcealMap` to one placeholder character in `display_text`, shaped in
       its own `TextRun` with the font of the surrounding run. Then paint the element at
       `position_for_index(placeholder_ix)`.
     - Wrapping and hit-testing then come free from `shape_text`.
     - The width is the glyph's advance (for U+2003 EM SPACE, 1 em in most fonts). Size the checkbox to it, or use
       N thin spaces (U+2009) for wider images.
     - Probe: `advance(font_id, size, '\u{2003}')` (`text_system.rs:433`) against the shaped glyph position.
  2. **Split the block into segments:** a `shape_line` per text segment plus manual wrapping. This loses
     GPUI's wrap and puts back the `LineWrapper` problem above. Not recommended.
- The **task checkbox doesn't need an inline atom**. It replaces the `- [ ] ` list marker, which sits in the
  block's hanging-indent gutter (a `BlockDecorations` widget per D9). Paint it in the gutter at the first row's
  midline, like a bullet. Only inline images and inline math need option 1.

### Pitfalls (each needs a test)
1. **The wrap boundary has upstream affinity only.**
   - `position_for_index(b, lh)` for a boundary index `b` returns the *end of the earlier row*: the loop matches
     `index <= line_end_ix` first (`line_layout.rs:442-455`).
   - With `Selection.assoc = After` (D5), you must place the caret at `(0, (row+1)*lh)` yourself.
   - Write a helper `caret_point(ix, assoc)` over `wrap_boundaries`.
2. **A click below the last row returns `Err(0)`.** In `index_for_position`, `wrapped_line_ix > boundaries.len()`
   gets `get(ix-1) == None` and returns `Err(0)` (`line_layout.rs:378-385`). Clamp `y` to
   `[0, rows*lh - ε]` before calling. A negative y saturates to row 0 through the `as usize` cast.
3. `index_for_position` vs `closest_*`: for clicks use `closest_index_for_position` and accept both `Ok(ix)` and
   `Err(ix)` (`Err` = past the row's start or end, `:400-421`). Then clip through the `ConcealMap` and snap to a
   grapheme.
4. **Indices are UTF-8 bytes of `display_text`**, not of the source. Every result goes through
   `ConcealMap::to_source(ix, bias)`.
5. **Glyph indices skip inside clusters.** `x_for_index` returns the x of the first glyph with `index >= ix`
   (`:108-117`). Ligatures and emoji ZWJ sequences give one glyph for several bytes, so x for a mid-cluster byte
   is the *next* glyph's x. Motion must stop only on grapheme boundaries (D14).
6. **Bidi:** these index↔x functions assume left-to-right glyph order (D19; `:108-117`).
7. **`shape_text` on a 1-byte line:** `closest_index_for_x` has a `len == 1` special case (`:97-103`). This is
   fine, but test it for single-char blocks.
8. **Empty blocks:** `shape_text("")` returns one empty `WrappedLine` (the `else` branch at `:874-877`) with
   `ascent`/`descent` from the font. Make sure the row height still comes from `line_height`.

---

## 3. Painting

### APIs
- Quads:
  - `window.paint_quad(PaintQuad)` (`G/window.rs:4684`)
  - builders `fill(bounds, bg)`, `quad(bounds, corner_radii, bg, border_widths, border_color, border_style)` and
    `outline(bounds, color, style)` (`G/window.rs:7813-7860`)
- Other primitives:
  - `paint_path(Path<Pixels>, color)` (`:4755`) for rounded selection outlines; see Zed `HighlightedRange`
    (`Z/element.rs:11129-11200`)
  - `paint_underline(origin, width, &UnderlineStyle)` (`:4772`), `paint_strikethrough` (`:4786`)
  - `paint_svg` (`:4983`), `paint_image` (`:5053`) for checkbox glyphs and images
- **Layering:** primitives draw in call order within the scene, and `paint_layer(bounds, f)` (`:4533`) starts a
  new layer. Order the passes:
  1. block backgrounds (code card, quote bar)
  2. find matches and selection (`fill` per rectangle)
  3. `paint_background` for text runs
  4. text
  5. inline atoms and images
  6. composition underline
  7. caret
- `pixel_snap(px)` / `pixel_snap_bounds` (`:3173-3186`) keep caret and selection edges crisp. Zed snaps the scroll
  position (`Z/element.rs:8686-8690`).

### Selection rectangles
D11/E3 take the decomposition from CM6 `layer.ts:102-191`: top partial row, middle full-width band, bottom
partial row, per block. For each block intersecting the range, compute `(start_row, x0)` and `(end_row, x1)` with
the affinity helper above.
- Same row: one rect `[x0, x1]`.
- Otherwise:
  - `[x0, content_right]` on the start row
  - a band `[content_left, content_right]` for the rows between
  - `[content_left, x1]` on the end row
- Between blocks the band covers the inter-block gap, so the selection reads as continuous.

gpui-base does the same with `Corners` per row (`GB/input/base/element.rs:749-799`, `layout_range_corners`).

### Caret
- The caret is a `fill(Bounds::new(point(x, row_top), size(caret_width, line_height)), color)`. gpui-base paints
  it this way (`GB/input/base/element.rs:3260-3262`).
- Hide it when blink is off or focus is lost.

### Hitboxes and the cursor
- `let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal)` in prepaint (`G/window.rs:5295`). gpui-base
  does this at `GB/input/base/element.rs:3000`.
- In paint: `window.set_cursor_style(CursorStyle::IBeam, &hitbox)` (`:4127`; `IBeam` at `G/platform.rs:2888`).
  Use `PointingHand` over a checkbox hitbox or a ⌘-hovered link. Insert a sub-hitbox per checkbox in prepaint.
- `hitbox.is_hovered(window)` gates mouse-down. `hitbox.should_handle_scroll(window)` gates the wheel
  (`G/window.rs:860-872`). `HitboxBehavior` is documented at `:890-946`.

### Clipping
`with_content_mask(Some(ContentMask { bounds }), f)` intersects with the parent mask (`:4163-4180`).
`window.content_mask()` is `:4311`.

---

## 4. Input

### Mouse
- Register in paint with
  `window.on_mouse_event(move |e: &MouseDownEvent, phase: DispatchPhase, window, cx| …)` (`G/window.rs:5432`).
  Listeners are **window-global**: filter with `phase == DispatchPhase::Bubble && hitbox.is_hovered(window)` for
  downs.
  - Keep move and up listeners unfiltered during a drag, so a drag outside the element still extends the
    selection. gpui-base does this (`GB/input/base/element.rs:498-525`).
- Event fields:
  - `MouseDownEvent { button, position, modifiers, click_count: usize, first_mouse: bool }`
    (`G/interactive.rs:148-163`); `MouseUpEvent` has the same plus `click_count` (`:185-197`).
  - `MouseMoveEvent { position, pressed_button: Option<MouseButton>, modifiers }`, with `dragging()`
    (`:494-518`).
- Clicks: `click_count` 1 places the caret, 2 selects a word (`WordBreaker::word_at`, D14), and 3 or more selects
  the paragraph or line. gpui-base handles this at `GB/input/base/state.rs:2610-2626`; Zed at
  `Z/element/mouse.rs:580-799`.
  - Keep the click granularity for the drag. Zed's pending selection mode extends by words or lines while
    dragging after a double or triple click (`Z/selection.rs:1324-1420`).
- Zed's handler structure (`Z/element/mouse.rs:350-480`):
  - down in Bubble
  - up in Bubble
  - a second up listener that clears `pending_mouse_down` in **Capture** so the clear runs even if a child stops
    propagation (`:415-432`)
  - move in Bubble, which calls `mouse_dragged` when the left button is pressed
- **Pointer freeze for reveal (D10):** set `freeze = Pointer` on down, and clear it 100 ms after up with a
  `cx.spawn` timer (§5).

### Scroll wheel
- `ScrollWheelEvent { position, delta: ScrollDelta, modifiers, touch_phase: TouchPhase }`
  (`G/interactive.rs:522-534`).
  - `ScrollDelta::Pixels(Point<Pixels>)` is a trackpad or precise device. `ScrollDelta::Lines(Point<f32>)` is a
    wheel (`:554-559`).
  - `delta.pixel_delta(line_height)` (`:614-619`) and `coalesce` (`:625`) are helpers.
- On macOS, `hasPreciseScrollingDeltas` picks Pixels vs Lines (`GM/events.rs:272-282`). `touch_phase` comes from
  `NSEventPhase`: Began/MayBegin → Started, Ended → Ended, **anything else (including momentum, whose `phase` is
  None) → Moved** (`GM/events.rs:259-265`).
  - So **momentum scrolling is indistinguishable from finger scrolling, and arrives after `Ended`**. D12's "any
    user scroll drops the anchor, correct only within 100 ms of user scrolling" must count every wheel event as
    user scrolling, momentum included.
- Sign convention: GPUI's positive y delta means content moves down (scroll up). Zed computes
  `y = cur*lh - delta.y` (`Z/element/mouse.rs:553-557`).
  - Use `Lines(y) * line_height`. Zed uses `em_width` for x (`:546-548`). The editor needs no x scroll.
- Call `cx.stop_propagation()` only when the offset actually changed, so the outer page or sidebar can take
  overscroll (`Z/element/mouse.rs:568-571`, `GB/input/base/state.rs:2756-2758`).

### Focus, key context, actions
- `FocusHandle`:
  - `cx.focus_handle()` (`G/app.rs:3047`)
  - `handle.focus(window, cx)` (`G/window.rs:612`) or `window.focus(&h, cx)` (`:2406`)
  - `is_focused(window)` (`:617`)
  - `cx.on_focus`, `on_blur`, `on_focus_out` (`G/app/context.rs:560-655`) to pause the blink and discard
    marked text (D13)
- Elements: `window.set_focus_handle(&h, cx)` in prepaint (`:5332`) and `window.set_key_context(KeyContext)` in
  paint (`:5323`). Zed sets the key context and registers actions in `EditorElement::paint`
  (`Z/element.rs:10040-10050`; `register_actions` `:381+` uses `window.on_action(TypeId, …)`, `G/window.rs:6889`).
- **Simpler and equally valid:** make the `MarkdownEditor` view's `render` return
  `div().key_context("MarkdownEditor").track_focus(&self.focus).on_action(cx.listener(Self::move_left))….child(EditorElement{…})`.
  gpui-base does this (`GB/input/base/state.rs:4810-4910`).
  - Actions dispatch from the focused node up, so the element inside the tracked div gets them.
  - Mouse handlers stay in the element, where the frame geometry is.
- Actions:
  - `actions!(markdown_editor, [MoveWordLeft, MoveToBeginningOfParagraph, …])` (`G/action.rs:25-35`; it derives
    `Clone, PartialEq, Default, Debug, Action`)
  - `KeyBinding::new("alt-left", MoveWordLeft, Some("MarkdownEditor"))` (`G/keymap/binding.rs:33`)
  - `cx.bind_keys([...])` (`G/app.rs:2606`)
  - D15's table test can walk the keymap: `cx.key_bindings()` [INFERENCE: check the exact accessor on `App`]
    against the decoded `StandardKeyBinding.dict`.
- Printable keys stay unbound in this context (D15).

### Text input (E4; recorded here only)
- `window.handle_input(&focus_handle, ElementInputHandler::new(bounds, entity), cx)` in paint (`G/window.rs:5391`).
  It is active only if the handle is focused, and only for the frame it was registered in.
  - Zed: `Z/element.rs:10046-10050`.
  - gpui-base: `GB/input/base/element.rs:3053-3057`.
- `window.invalidate_character_coordinates()` (`:6653`) after any selection or layout change (D13).

---

## 5. Animation, timers, invalidation

- **Invalidation:** `cx.notify()` in a `Context<MarkdownEditor>` (`G/app/context.rs:221`) or `cx.notify(entity_id)`
  from `App` (`G/app.rs:3052`). `window.refresh()` (`G/window.rs:2376`) redraws everything.
- `window.request_animation_frame()` (`:2730`) notifies the *current view* on the next frame. It is made from
  `on_next_frame` (`:2710`).
  - Zed uses it while cursor corners animate (`Z/element.rs:1159-1372`).
  - In tests it does nothing until `window.simulate_next_frame(cx)` (`:2740`, test-support only).
- **Caret blink:** follow gpui-base's `BlinkCursor` (`GB/input/base/blink_cursor.rs`). Note that pile patched it to
  `set_cursor_blink` (`vendor/README.md`).
  - Timing: a 500 ms `INTERVAL` and a 300 ms `PAUSE_DELAY` after input (`:4-5`).
  - Each tick: `cx.spawn(async move |this, cx| { cx.background_executor().timer(INTERVAL).await; this.update(cx, |b, cx| b.blink(epoch, cx)) })`
    (`:88-95`).
  - An epoch counter cancels stale timers.
  - It stops when blinking is off ("a steady cursor never repaints on its own", test `:280`).
  - Tests advance the fake clock: `cx.executor().advance_clock(...)` (`:160-291`).
- **Drag autoscroll:**
  - On macOS GPUI already **replays the last drag `MouseMoveEvent` every 16 ms** while the button is held
    (`GM/window.rs:2890-2911`, `synthetic_drag` `:3714-3741`). It stops on mouse-up or when the button is no
    longer physically pressed.
  - Zed relies on this. `mouse_dragged` computes a scroll delta from the distance past a margin
    `min(line_height, height/3)` (`Z/element/mouse.rs:1065-1100`), with `scale = (d^1.2/100).min(3)` rows per
    event (`:1236-1238`), and applies it per event (`Z/selection.rs:1418-1419` → `apply_scroll_delta`).
  - gpui-base adds its own 16 ms timer task (`GB/auto_scroll.rs`, `AutoScroll::set` and `task_loop`), which also
    works on platforms without synthetic drag (iOS, tests).
  - **Recommendation:**
    - Compute the delta per move event, as Zed does. Use a pixel speed ramp (gpui-base's `compute_delta`:
      12→64 px per tick over a 16+80 px zone, `GB/auto_scroll.rs`), because the editor scrolls in pixels.
    - Re-hit-test the stored last position after scrolling, in prepaint (D12: "autoscroll requests are data").
    - Don't add a second timer on macOS, or scrolling speed doubles.
    - [INFERENCE] Tests must send repeated `MouseMoveEvent`s, because `TestPlatform` has no synthetic drag.

---

## 6. Testing

### Contexts available in 0.3.9
| Context | Text system | Renders pixels | Use |
|---|---|---|---|
| `TestAppContext` (`#[gpui::test]` / `#[gpui_kit::test]`) | `NoopTextSystem`: every char 1 em wide, emoji (glyph 2) 2 em (`G/platform.rs:1605-1631`); `TestPlatform::new` (`G/platform/test/platform.rs:130`) | No | Behaviour flows with exact, font-independent geometry |
| `TestAppContext::build_with_text_system(dispatcher, name, text_system)` (`G/app/test_context.rs:141`) | Real (pass `gpui_platform::current_platform(true).text_system()`) | No | Flows that depend on real wrapping or bold widths |
| `HeadlessAppContext::with_platform(text_system, assets, gpui_platform::current_headless_renderer)` (`G/app/headless_app_context.rs:65`; renderer `GP/gpui_platform.rs:111-125`, Metal `MetalHeadlessRenderer`) | Real | **Yes:** `capture_screenshot(window) -> RgbaImage` (`:168-172`) via `Window::render_to_image` (`G/window.rs:2871`) → `TestWindow::render_to_image` (`G/platform/test/window.rs:563-573`) | Snapshot images, CPU budget bench |
| `VisualTestAppContext` (`G/app/visual_test_context.rs:11-60`) | Real `MacPlatform`, off-screen window | Yes, `capture_screenshot` (`:384`) | Not needed; headless suffices and needs no window server |

- Both screenshot paths need the `test-support` feature (`#[cfg(any(test, feature = "test-support"))]`). The Metal
  renderer also takes `bench-support` (`…/gpui-pre-apple-0.3.9/src/metal_renderer.rs:615, 1681`).
- **No macOS window capture (CGWindowListCreateImage / `screencapture -l`) is needed.** pile already does headless
  Metal snapshots without Screen Recording permission: `crates/pile/examples/snapshot.rs:1-8, 196-198`
  (`cx.capture_screenshot(handle)` → `image.save(out)`).
- Assertions without pixels:
  - `window.painted_quads() -> Vec<Quad>` and `painted_underlines()` (`G/window.rs:2879-2891`, test-support)
    return the last frame's quads, in scaled pixels with content masks.
  - These suit selection and caret rectangle assertions. "Quads not intersecting their mask are culled", so
    the asserted set equals what is visible.

### Driving input
- `VisualTestContext::from_window(window, &cx)` (`G/app/test_context.rs:876`) offers `simulate_keystrokes("cmd-left shift-right")`
  (`:913`), `simulate_input("text")` (`:919`), `dispatch_action` (`:889`) and `simulate_event(MouseDownEvent{…})`.
  `TestAppContext` has `simulate_keystrokes` and `simulate_input` taking a window (`:617`, `:633`).
- `gpui_kit::test::TestWindowExt` (`vendor/gpui-kit/src/test.rs:25-51`) provides `render_frame`, `click_at`,
  `double_click`, `drag(from, to)` (8 interpolated moves with `pressed_button: Some(Left)`, `:244-261`),
  `scroll(id, ScrollDelta)`, `press("cmd-a")` and `input("text")`.
  - pile-editor depends on GPUI only (D18), so either take gpui-kit as a dev-dependency for these helpers, or copy
    the ~60 lines of `dispatch_event` wrappers (`:85-142`).
- Raw: `window.dispatch_event(MouseDownEvent{…}.to_platform_input(), cx)` (`G/window.rs:5593`) and
  `window.dispatch_keystroke(Keystroke::parse("alt-left")?, cx)` (`:5551`).
- Time: `cx.executor().advance_clock(d)` then `cx.run_until_parked()`.
- Reading layout back: expose `MarkdownEditor::bounds_for_offset(offset) -> Option<Bounds>` and
  `offset_for_point`, like pile's `Pad::bounds_at` (used by `crates/pile/tests/context_menu.rs:78-86` to click
  "the character at byte N").

### How pile's app tests drive the window (example: `crates/pile/tests/context_menu.rs`)
- `#[gpui_kit::test] fn …(cx: &mut TestAppContext)`
- `launch`: `cx.update(pile::init)`, open the main window, `run_until_parked` (`:28-42`)
- `type_text` → `cx.simulate_input(window, text)` + `advance_clock(50ms)` (`:50-53`)
- `keys` → `simulate_keystrokes` (`:55-58`)
- mouse via `VisualTestContext::from_window(...).simulate_event(MouseDownEvent{…})` (`:89-106`)
- assertions read entity state (`pad.read(cx).body(cx)`, `selected_range()`)

The frame bench (`crates/pile/benches/frame.rs:63-111`):
- builds `HeadlessAppContext::with_platform(gpui_kit::platform::current_platform(true).text_system(), …, current_headless_renderer)`
- opens the window with `options.show = false`
- per keystroke runs `window.input` / `window.press` then `window.render_frame(cx)`, timed, and checks the result
  (`:124-127`)

E3's "keystroke → frame CPU budget at 25 KB and 1 MB" is this harness with `MarkdownEditor` as the root view.

---

## 7. gpui-base's editor element: what it does, and what to reuse

### What it does (`GB/input/base/element.rs`, 4867 lines; `state.rs` 12034)
- **Layout:**
  - `request_layout` fills the parent (`:2500-2525`).
  - `prepaint` (`:2527-3026`) sets the display map's font, wraps with `LineWrapper` (one font,
    `text_wrapper.rs:413-476`), then `layout_lines` (`:1998-2135`) calls **`shape_line` per wrapped row**, with the
    runs cut per row (`runs_for_range`) and split around background segments.
  - Visible range: `calculate_visible_range` (`:1023`).
  - Caret and scroll are adjusted in prepaint (`layout_cursors` `:528`).
  - Selections become per-row corners (`:749-799`, `:934`).
- **Paint** (`:3028-3380`): `handle_input` (`:3053`), active-line quads, text, ghost lines, caret quads
  (`:3260-3262`), gutter, `set_cursor_style(PointingHand)` over tokens (`:3354`).
- **Mouse:**
  - Downs and wheel are registered on the *view's div* (`state.rs:4891-4908`) and handled in
    `on_mouse_down` (`:2568-2671`; 2 = word, ≥3 = line, alt-shift = column).
  - Window-level move and up listeners live in the element (`element.rs:498-525`).
  - Dragging: `on_drag_move` (`state.rs:3810-3859`) runs `select_to_with_affinity`, then `AutoScroll::set` with
    a 16 ms timer task (`GB/auto_scroll.rs`).
- Scroll is via `ScrollHandle` with negative-is-down offsets (`state.rs:2740-2797`).

### Reuse vs not
- **Reuse the ideas or copy small pieces (MIT/Apache, same upstream as Zed):**
  - `AutoScroll::compute_delta` (dead zone + ramp) and its two tests (`auto_scroll.rs` tests
    `delta_uses_dead_zone_and_symmetric_edge_ramps`, `stop_clears_delta_and_drag_position`)
  - `BlinkCursor` epoch and pause logic, with its 5 tests (`blink_cursor.rs:160-291`)
  - the row-corner selection outline helpers (`frame_outline_points` `:2391`, `snap_frame_outline` `:2449`,
    `clamp_frame_to_content_mask` `:2474`) and their tests (`frame_outline_*` `:4166-4272`), if selections
    get rounded outlines
  - `split_run_for_ime_underline` (`:3509`) and its tests for E4
  - the IME byte-range alignment (`ime_marked_display_range` `:355`, `align_runs_to_char_boundaries`, test `:4601`)
- **Don't reuse:**
  - The `LineWrapper` + per-row `shape_line` architecture. It is single-font, and pile needs per-run fonts and
    sizes per block (D11 uses `shape_text`).
  - The whole-document `Rope`/`display_map` and line-numbered visible range (D12 is a height tree over blocks).
  - `ScrollHandle` pixel scroll (D12 uses an anchor).
  - Registering mouse handlers on the view div. Downs then depend on the div's hitbox. Put them in the element
    with the frame geometry, as Zed does.
  - pile's patches (`vendor/README.md`) exist to work around this editor's one-frame-stale geometry
    (`display_row_count`, `range_to_bounds`, `set_value` forgetting layout). D11's synchronous layout of the
    edited block removes the need.

---

## Tests to write (E3)

Geometry is deterministic under `NoopTextSystem` (1 em per char). Real-font cases use
`build_with_text_system` or `HeadlessAppContext`.

**Text and layout (unit tests against `BlockLayout`, `TestAppContext` + Noop):**
1. `caret_at_wrap_boundary_respects_assoc`: `assoc=Before` → end of row r; `After` → start of row r+1 (pitfall 1).
2. `click_below_last_row_hits_block_end` (pitfall 2: GPUI returns `Err(0)`).
3. `click_past_row_end_lands_at_row_end_not_next_row`.
4. `hit_test_inside_hidden_range_clips_by_bias` (`ConcealMap` Left/Right; ports Zed `fold_map` clip tests, D11).
5. `runs_cover_every_display_byte`: no `"TextRuns do not cover"`; a debug assertion in the run builder.
6. `colour_only_reveal_does_not_reshape`: a style-only change keeps the same `Arc<WrappedLineLayout>` (`Arc::ptr_eq`).
7. `empty_block_has_one_row_of_line_height`.
8. `mixed_font_runs_wrap_by_real_widths` (real text system: a bold run wraps earlier than regular).
9. `emoji_and_ligature_mid_cluster_offsets_never_become_stops` (pitfall 5).
10. `inline_atom_placeholder_width_matches_element` (probe for option 1; real text system).

**Painting (`painted_quads()`):**
11. `selection_across_three_blocks_paints_top_band_bottom` (CM6 `layer.ts` decomposition; count and extents of quads).
12. `caret_quad_is_full_row_height_at_x_for_index`.
13. `nothing_painted_outside_editor_bounds` (content mask: quads culled when scrolled).

**Mouse (`TestWindowExt`/`VisualTestContext`):**
14. `single_click_places_caret_at_clicked_grapheme`
15. `double_click_selects_word` (CJK case uses the `WordBreaker` double-click granularity)
16. `triple_click_selects_paragraph`
17. `drag_after_double_click_extends_by_words` (Zed pending-mode semantics)
18. `drag_below_view_autoscrolls_and_extends_selection`: repeated moves at a fixed point below bounds, since the
    test platform has no synthetic drag
19. `drag_outside_element_still_extends`
20. `mouse_up_outside_ends_selection`
21. `pointer_down_freezes_reveal_until_100ms_after_up` (D10; advance the clock 99 vs 101 ms)

**Scroll:**
22. `wheel_lines_and_pixels_scroll_by_expected_amounts`
23. `scroll_at_top_propagates_to_parent` (no `stop_propagation` when nothing changed)
24. `edit_above_viewport_keeps_anchor_block_in_place` (D12, from D20)
25. `wheel_event_drops_scroll_anchor_correction` (momentum = `Moved`)

**Timers:**
26. Port gpui-base's blink tests: `repeated_pauses_keep_cursor_visible_until_idle`,
    `a_steady_cursor_stays_visible_and_never_repaints_on_its_own`, `stopping_a_blinking_cursor_ends_the_blink_loop`.

**Snapshots (`HeadlessAppContext` + `capture_screenshot`, reviewed PNGs):**
27. A fixture document (headings 1–6, nested lists, a task list, a quote, a code block, a table, inline marks)
    with the caret in plain text and with the caret inside `**bold**`. Save to `target/e3-snapshots/*.png` for
    review, as `crates/pile/examples/snapshot.rs` does.
    - Don't diff pixels in CI: fonts and AA vary.
    - Assert only invariants from `painted_quads` (I4: line heights unchanged between the two caret positions).

**Keymap:**
28. `every_binding_matches_standard_key_binding_dict` (D15 table test).
