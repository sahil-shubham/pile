# Building a Typora-model block editor in GPUI: primitives, prior art, a design for pile

Snapshot taken 2026-10-09. `[INFERENCE]` marks guesses. I edited nothing under the pile repo.

Path aliases used throughout:
- `gpui/` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.8/src`
- `gpui-macos/` = `…/gpui-pre-macos-0.3.8/src`
- `base/` = `pile-reimagined/vendor/gpui-base/src`
- `pile/` = `pile-reimagined/crates/pile/src`
- `zorite/` = `…/zorite-editor-0.11.1/src`
- `vellum/` = `/tmp/blockeditor/vellum/crates/editor/src` (commit 4754151, 2026-06-07)
- `velotype/` = `/tmp/blockeditor/velotype/src` (commit ed65977, 2026-08-15)

Repo stats, from `gh api` on 2026-10-09:

| Repo | Stars | Created | Last push | License |
|---|---|---|---|---|
| packetThrower/zorite | 63 | 2026-06-05 | 2026-10-06 | GPL-3.0 app; editor crate MIT |
| wzzc-dev/vellum | 16 | 2026-03-31 | 2026-06-07 | **none**, so its code can't be copied |
| manyougz/velotype | 591 | 2026-05-09 | 2026-09-15 | Apache-2.0 per `LICENSE-APACHE`; GitHub shows NOASSERTION |

## 0. Short answer

- **What GPUI gives you.** GPUI provides every primitive a block editor needs:
  - a platform text-input handler that mirrors NSTextInputClient, IME included;
  - paragraph shaping with soft wrap and hit-testing;
  - a variable-height virtual list with scroll anchoring;
  - actions and keymaps, focus, mouse events, quads, clipboard and `open_url`;
  - AccessKit hooks for custom text.
- **What GPUI does not give you.** It has no rich-text layout:
  - One shaped line has exactly **one font size**. A `TextRun` carries font, colour and decorations but no size (gpui/text_system.rs:1228-1241).
  - Line height is a number the caller passes in at paint and hit-test time (gpui/text_system/line_layout.rs:313-318, 375).
  - There are no inline boxes, no caret affinity, no undo and no text model.
- **That fits Typora's model.** Size changes per block (heading, body, code), not per run, so each block is shaped by its own `shape_text` call at its own size. All three GPUI markdown editors do this (zorite element.rs:3183, Vellum surface.rs:5113-5118, velotype block/element.rs:937-968).
- **The actual work is our own code above GPUI.** That means block model, conceal map, caret, selection and motion across blocks, IME glue, undo, tables. Prior art spent 16K–43K lines on it. A pile-sized Typora subset is about 9–14K lines.
- **Why there's no mature crate yet:**
  - GPUI has only been consumable from crates.io since `gpui` 0.2.0 on 2025-10-09 (crates.io API). It has had no release since 0.2.2 on 2025-10-22, and the `gpui-pre` snapshots began on 2026-09-03.
  - Every GPUI markdown editor found is under 7 months old (table above).
  - Each one is a single-author app that grew its editor inside the app, on a different GPUI snapshot.
  - None of them has the full Typora model: see §2 for what each one gets right and wrong.

## 1. What GPUI (gpui-pre 0.3.8) gives a custom editor element

| Need | API (file:line) | What it does / what it means for us | Gap |
|---|---|---|---|
| Text input + IME | `EntityInputHandler` trait: `text_for_range`, `selected_text_range`, `marked_text_range`, `unmark_text`, `replace_text_in_range`, `replace_and_mark_text_in_range`, `bounds_for_range`, `character_index_for_point`, `set_selected_text_range`, `text_length_utf16`, `text_input_configuration`, `text_input_editable_range` (gpui/input.rs:13-124) | Implemented on the editor view. All offsets are **UTF-16 over whatever "document" you choose to expose**. | You write the UTF-16↔byte mapping. gpui-base spends ~500 lines on this (base/input/base/state.rs:3966-4460; helpers :3340-3345) |
| Wiring | `ElementInputHandler::new(bounds, view)` (gpui/input.rs:128-143), registered in paint with `window.handle_input(&focus, handler, cx)` (gpui/window.rs:5253-5267) | Only takes effect if that `FocusHandle` is focused, so there is **one handler per frame**. | Either one editor entity owns input for every block (pile, zorite) or each block entity gets a focus handle (velotype). Cross-block selection then needs an editor-level owner either way |
| macOS IME path | `handle_key_event` (gpui-macos/window.rs:2637-2767) | While composing, or for non-printing keys, keys go to `inputContext handleEvent` **before** keybindings. Otherwise bindings run first and unhandled keys reach the IME (:2708-2766). `insertText`, `setMarkedText`, `unmarkText`, `firstRectForCharacterRange`, `characterIndexForPoint`, `doCommandBySelector` are wired at :237-294 and :3363-3547. `prefers_ime_for_printable_keys` exists so CJK input wins over multi-key bindings (gpui/platform.rs:2345-2355). | Candidate window placement after scrolling needs `window.invalidate_character_coordinates()` (gpui/window.rs:6515) |
| Scoping the IME | `text_input_editable_range` (gpui/platform.rs:2327-2343) | Clamps the text the IME may read and edit. We can expose just the active block. | none |
| Paragraph shaping | `WindowTextSystem::shape_text(text, font_size, runs, wrap_width, line_clamp) -> SmallVec<[WrappedLine;1]>` (gpui/text_system.rs:750-876); `shape_line` single line (:638-677); `shape_line_by_hash` (:689-745) | Each `\n`-separated line becomes one `WrappedLine`. Wrapping uses the **shaped glyph positions**, so it is correct with mixed fonts (`compute_wrap_boundaries` on the shaped layout, gpui/text_system/line_layout.rs:639-641). | **One `font_size` per call.** Runs are coalesced into `FontRun{len,font_id}` (text_system.rs:797-808). On macOS, ascent and descent are the max over runs at that size (gpui-macos/text_system.rs:532-627) |
| Hit-test + caret geometry | `WrappedLineLayout::{index_for_position, closest_index_for_position, position_for_index, wrap_boundaries, ascent, descent, size(line_height)}` (gpui/text_system/line_layout.rs:297-455); `LineLayout::{index_for_x, closest_index_for_x, x_for_index}` (:61-120) | Byte offsets. Row = `y / line_height` (:375), so every row of a `WrappedLine` has the same height. | **No affinity.** A byte at a wrap boundary always maps to the end of the previous row (:440-451; confirmed in §1.1) |
| Fragments on one row | `ShapedLine::width()` is meant for "advancing a pen" across fragments (gpui/text_system/line.rs:84-90); `ShapedLineCursor::take_until` and `x_offset` (:265-377); `split_at` (:193) | You can place several `ShapedLine`s at different sizes on one row yourself. | You then own baseline alignment, wrapping and hit-testing |
| Inline objects in wrapping | `LineWrapper::wrap_line(&[LineFragment::{Text, Element{width,len_utf8}}])` (gpui/text_system/line_wrapper.rs:52-57, 665-690) | Wraps text with fixed-width atoms. | Uses one font's char widths (:29-35), so it is approximate for mixed fonts. `shape_text` has no element fragments |
| Layout cache | `LineLayoutCache` keeps the current and previous frame only (gpui/text_system/line_layout.rs:458-485, 623-636) | A layout the editor holds in an `Arc` stays valid. The cache itself forgets after two frames. | Editors need their own cache keyed by block id, hash, width and reveal state (zorite and Vellum both learned this) |
| Ready-made text elements | `StyledText::new(..).with_runs(..)/with_highlights(..)` (gpui/elements/text.rs:391-541); `TextLayout::{index_for_position, position_for_index, line_layout_for_index, line_height}` (:614-990); `InteractiveText` with `on_click(ranges)`, `on_hover`, `tooltip` (:1014-1093) | Fine for read-only blocks (Vellum renders blocks with these, surface.rs:1918-1944). | Uses one text style per element; no caret or selection |
| Virtualized list | `list(state, render_item)` + `ListState::new(count, alignment, overdraw)` (gpui/elements/list.rs:24, 314). `splice`/`splice_focusable` (:503-549), `remeasure_items(range)` (anchors scroll at the same pixel offset in the top item, :405-414), `remeasure()` (proportional, :396-403), `scroll_to(ListOffset{item_ix, offset_in_item})` (:660), `scroll_to_reveal_item` (:677), `bounds_for_item` (:711), `with_uniform_item_height` hint (:347), `FollowMode::Tail` (:113) | Variable heights backed by a SumTree, measured lazily. Items outside the viewport and overdraw are not rendered. Height changes must be reported (:1-4 module doc). A focused item stays rendered when scrolled off (:507-510). | Items are re-rendered `AnyElement`s each frame, so no entity is kept per item. Cross-item selection and hit-testing go through `bounds_for_item`. Unmeasured items have no height until hinted |
| Uniform list | `uniform_list` (gpui/elements/uniform_list.rs:22), `scroll_to_item*` (:150-201) | Every row the same height. | Useless for prose blocks |
| Custom layout | `window.request_measured_layout(style, measure)` (gpui/window.rs:5100) | Height comes from content (velotype measures each block with it, block/element.rs:951-983). | none |
| Focus, keys, actions | `FocusHandle::focus` (gpui/window.rs:610), `.track_focus` (gpui/elements/div.rs:788), `.key_context` (:830), `.on_action` / `.capture_action` (:435-458, 1092), `actions!` (gpui/action.rs:25), `KeyBinding` (gpui/keymap/binding.rs:10), `cx.bind_keys` (gpui/app.rs:2486), `window.set_key_context` / `on_action` inside elements (gpui/window.rs:5185, 6751) | Standard. | none |
| Bypassing GPUI layout entirely | `window.paint_glyph(origin, font_id, glyph_id, font_size, color)` (gpui/window.rs:4687-4694) + `TextSystem::resolve_font` (gpui/text_system.rs:370) | You can lay text out with another engine and paint the glyphs through GPUI's atlas. Cditor shapes with parley 0.11 and paints Parley glyph ids this way (/tmp/blockeditor/Cditor/crates/cditor-editor-gpui/src/text/layout_adapter/paint.rs:214, 324; found by peer RustWysiwyg). That gives true mixed sizes and inline boxes. | You then own every font, raster and fallback edge case (Cditor needs an exact-raster fallback for TTC, variable, synthesized and colour fonts, per the peer). Not needed for Typora's block model |
| Mouse | `.on_mouse_down` / `.on_mouse_move` / `.on_drag` (gpui/elements/div.rs:126-615, 869-1006); element-level `window.on_mouse_event` (gpui/window.rs:5294), `insert_hitbox` (:5157), `set_cursor_style` (:3993), `request_autoscroll` / `take_autoscroll` (:4129-4136) | Drag-select is on-move with the button pressed, plus your own autoscroll timer. | Multi-click counting is in the event (`click_count`) [INFERENCE: not re-read] |
| Paint | `window.paint_quad(fill(bounds, color))` (gpui/window.rs:4550, 7694), `outline` (:7706), `paint_path` (:4621), `paint_underline` (:4638), `paint_image` (:4919), `with_content_mask` (:4029); `WrappedLine::paint(origin, line_height, align, bounds)` (gpui/text_system/line.rs:460-488) | Selection rects, caret, quote bars, code cards and table rules are all quads. | none |
| Clipboard / links | `read_from_clipboard` / `write_to_clipboard` (gpui/app.rs:1602-1630), `ClipboardEntry` (gpui/platform.rs:2957), find pasteboard (gpui/app.rs:1654-1664), `cx.open_url` (:1689) | Multiple entries (string, image, paths). | No HTML flavour helper [INFERENCE: check `ClipboardEntry` variants before relying on it] |
| Accessibility | AccessKit 0.24 (gpui Cargo.toml:265). macOS `accesskit_macos::SubclassingAdapter` per window (gpui-macos/window.rs:710, 2365-2378). `Element::a11y_role` / `a11y_synthetic_children` (gpui/element.rs:114-133); the guide shows a custom editor exposing `Role::TextRun` children with `set_character_lengths` and `set_text_selection` (gpui/_accessibility.rs:223-268) | A real path to VoiceOver for custom text. | Nothing implements it for editors. gpui-base Input only sets `Role::TextInput` (base/input/base/mod.rs:236), so the text value, runs and selection are ours to emit |
| Undo, text buffer | none in GPUI | | gpui-base has a public `UndoHistory<T>` (base/lib.rs:212; base/undo_history.rs:5-128) and re-exports `Rope` / `RopeExt` (base/input/mod.rs:120-121). Its editor's `UndoManager` is `pub(crate)` (base/input/base/undo_manager.rs:66) |

### 1.1 Experiment: mixed fonts and sizes in one line (`/tmp/blockeditor/mixfont`, built against pile's vendor/gpui-kit, 74 s cold build)

Setup:
- Headless text system: `WindowTextSystem::new(Arc::new(TextSystem::new(current_platform(true).text_system())))`.
- Output came from `./target/debug/mixfont`.
- **You can't put two sizes in one `shape_text` call.** `TextRun` has no size field, so I tested two fonts in one call, then two sizes as two calls.

Results:

| Case | ascent / descent | Notes |
|---|---|---|
| Helvetica 16px alone | 12.32 / 3.68 px | |
| Helvetica-Bold + Menlo, one call, 16px | 14.85 / 3.77 px | Takes Menlo's larger ascent (max over runs) |
| Helvetica-Bold 28px | 21.56 / 6.44 px | |

- `size(line_height)` is just `line_height × rows` (24 px at lh = 24), whatever the content.
- **Round-trip checks.** For every char boundary, `position_for_index` followed by `closest_index_for_position` gave **0 mismatches** in all of these:
  - mixed fonts (34 boundaries);
  - mixed fonts wrapped at 200 px (5 rows, wraps at bytes [23, 43, 60, 78], 93 boundaries);
  - a CJK + emoji fallback line (21 boundaries).
- **No affinity at wrap boundaries.** Byte 23 is the first glyph of row 1 (`p`), yet `position_for_index(23)` returned (194.7, 0), the end of row 0. Byte 24 returned (9.6, 24). A click at the start of row 1 returned 23. So a caret placed at the start of a wrapped row draws at the end of the previous row unless the editor tracks affinity itself.
- **Two sizes on one row** (28px "Heading " + 16px "body…" via two `shape_line` calls):
  - the caller must compute row height 21.56 + 6.44 = 28 px and shift the small fragment's baseline by 9.24 px;
  - x positions in the second fragment are pen offset + `x_for_index`.
  - It works, but it is hand-built inline layout. Typora's model doesn't need it, because size is uniform per block.

## 2. How zorite-editor, Vellum (and velotype) structure their editors

Full scout reports are at `agent://GpuiPrimitives.ZoriteStudy` and `agent://GpuiPrimitives.VellumStudy`. Velotype got a light pass only.

### 2.1 Comparison

| | zorite-editor 0.11.1 (MIT) | Vellum @4754151 (no license) | velotype @ed65977 (Apache-2.0) |
|---|---|---|---|
| Buffer | One `String`, byte `selected_range`. Each edit rebuilds the whole String (zorite/lib.rs:749, 5121-5122, 5155-5156). `line_starts()` rescans the whole doc on every call (:4439-4448) | `ropey::Rope`, byte offsets; one choke point, `replace_range` (vellum/core/document.rs:113, 271-290). But `document.text()` = `rope.to_string()` is called constantly (:178) | Block entities each holding their source (`Block`, velotype/components/block/runtime/mod.rs:101-135) |
| Block model | **Line-based.** Each source line is one row. Multi-line constructs are line ranges found by whole-doc scans. Fences, separators and math rows collapse to height 0, with a widget on the first line (zorite/element.rs ~2800-3167; ScanData lib.rs:6857-6870) | `Vec<BlockProjection>` with 18 kinds (core/document.rs:20-55). tree-sitter-md block tree with incremental `InputEdit`, but the block Vec is rebuilt every edit, with ids re-matched by signature (:275-302, 615-640). Inline syntax is a hand scanner (core/display_map.rs:1730-2100) | One entity per block with its own `FocusHandle`, selection and layout cache (runtime/mod.rs:95-135); pulldown-cmark (Cargo.toml:71) |
| Layout | `shape_text` per line. Heading = whole-line `font_size × line_scale` 1.8…1.05 (element.rs:3183; markdown_syntax.rs:1654-1665). Row height `fs × 1.45` × wrap rows (element.rs ~3830-3935) | Each block is a `div` + `StyledText` with a per-kind font size: headings 34/28/24/20/18 (ui/layout.rs:23-105; ui/surface.rs:5113-5118). Shaped again for hit-testing and caret (surface.rs:6073-6115). The `ShapeCache` is dead code (:67-100) | Custom `BlockTextElement`: `request_measured_layout` → `shape_text` at the block's font size (block/element.rs:864-985) |
| Caret / selection | Byte offset + reversed flag. Up/down keep a `goal_x` and step to `global_y ± 1px` so different row heights don't matter (lib.rs:838, 4493-4640). Hit-test is a linear row scan (:4845-4876) | Source `SelectionState{anchor, head, preferred_column, affinity}`. Up/down use the **hidden input's** column, not goal-x (vellum/ui/input_bridge.rs:1412-1426) | Per-block `selected_range` + `vertical_motion_x`. Cross-block selection lives in an editor-level module (velotype/editor/selection.rs:1-17) |
| Conceal | Shapes a *display* string with markers removed, plus a per-display-byte → source-byte map (`hidden_runs`, markdown_syntax.rs:306-400). Inverse lookup is leftmost (lib.rs:6537-6552). Only the span cluster containing the caret is revealed (`construct_at`, ~284-300). Warns of one-frame-stale maps (element.rs:1110-1113) | `DisplayMap` with per-byte `BoundaryMapping{upstream, downstream}` and affinity (display_map.rs:356-740). Reveal when the selection overlaps the span (:1633-1683). Many hidden-boundary special cases and tests (:525-547, 2832-3200) | `InlineRenderCache` per block (runtime/mod.rs:103) [INFERENCE: same display-map idea; not read] |
| IME | Own `EntityInputHandler` (lib.rs:5072-5217). UTF-16 via a cached anchor (:4901-4948). Marked text isn't undo-recorded (:5139-5168) | **None of its own.** A hidden, opacity-0, whole-document gpui-component `InputState` holds the *visible text* (ui/view.rs:62, 1469-1488; input_bridge.rs:551-590) | `impl EntityInputHandler for Block` (block/input.rs:16) with `handle_input` per block (element.rs:1193) |
| Undo | Full-String snapshots, 256 cap, coalesces single-grapheme runs (lib.rs:254-258, 2949-3000) | Op log `{before_range, before_text, after_range, after_text, selection}`, no grouping (controller.rs:3023-3140) | Source-text snapshots (`HistoryEntry`, velotype/editor/mod.rs:224-226) |
| Virtualization | Its own: shapes only a quantized viewport band and caches heights for skipped lines (element.rs:431-443, 3623-3665). Still an O(doc) walk every frame | Its own, broken: renders only ±400 px with ≥20 blocks, but `block_heights` is cleared every render and never written, so estimates are always used (surface.rs:792-856; view.rs:1283) | None found (no `list`, `uniform_list` or `v_virtual_list` in src) |
| Tables | Edited in place on the source row, with `cell_ranges`. Hand-painted grid, wrapping cells, resizable columns persisted in a hidden `<!-- table: cols=… -->` line, horizontal scroll. ~1.5K lines (tables.rs:195-1335) | Monospace text with hidden pipes and virtual padding, plus grid lines drawn on a canvas. Cell edits are remapped by `TableModel` (display_map.rs:1380-1485; input_bridge.rs:2133-2260) | Own shaping (components/markdown/table.rs:442; 1134 lines) |
| Code | Mono rows, host highlighter callback, card chrome (lib.rs:1372; element.rs ~633-690, ~2974-3560) | tree-sitter for 9 grammars (core/code_highlight.rs:36-83) | Code block + language input element (block/element.rs:638-791) |
| LOC | lib 7184 + element 4363 + markdown_syntax 3284 + tables 1547 = **16,378**. ≈19.7K with zorite-markdown syntax.rs and gpui-bidi. Per subsystem: state/commands ~5.0K, IME ~320, undo ~120, layout/paint 4.4K, scanner 3.3K (~1.5K of it tests), tables ~2.3K, code ~250, math/images ~1.2K, bidi ~2.3K | **~42,950** in the editor crate, ~60-65 % non-test. Per subsystem: controller 8110, surface 7959, view 4116, input_bridge 3306, display_map 3198, text_ops 2584, math 2264, syntax+md highlight 2254, document 1472, commands 906, table 716, file_ops 616, slash 499, code_highlight 282 | 64,490 for the whole app, including tests (wc -l over `src`) |

### 2.2 Vellum's "focused block uses gpui-component Input" hybrid

**At this commit the claim is wrong.** Traces of a per-block design remain, but nothing uses them: `EditableSurfaceKind::{AutoGrowText, CodeEditor}` is used only by tests (vellum/ui/layout.rs:8-21, 132-147), and the actions `ExitBlockEdit`/`FocusPrevBlock`/`FocusNextBlock` remain (ui/commands.rs:103-105, 398-428).

What the code actually does:

1. **One hidden input.** A single gpui-component `InputState` with `auto_grow(1,4096)` is rendered absolutely, `opacity(0.)`, *under* the painted surface (ui/view.rs:1466-1488). It holds the DisplayMap's `visible_text`: the document with markers stripped and blocks joined by synthetic `\n` (core/display_map.rs:200-250).
2. **Keys go to the input.** Keys, IME, UTF-16 and arrow motion all hit the hidden input.
3. **Input to source.** `sync_from_input` diffs the input's text against the snapshot's `visible_text` and maps that range back to source (input_bridge.rs:~640-815, 2116-2146). The controller then diffs a second time against the source and applies the edit (controller.rs:1161-1170; text_ops.rs:922).
4. **Source to input.** After every effect, `sync_input_from_snapshot` calls `set_value` and `set_cursor_position` on the input (input_bridge.rs:565-590). A `syncing_input` flag guards re-entry.
5. **Mouse goes to the surface.** Clicks hit-test the painted surface and refocus the input (surface.rs:~480-640).

Tradeoffs, as evidenced:
- **Three copies of the text.** The rope, the `visible_text` String and the input's own rope, with whole-text clones per snapshot (controller.rs:755, ~795).
- **About 3.3K lines of bridge code.** Most of it handles cursor-in-hidden-gap and virtual-newline fixups (input_bridge.rs:1411-1720) and table remapping (:2133-2260).
- **Wrong vertical motion.** Up and down come from the *invisible* input's body-font layout, so moves across headings and wrapped lines are approximated by column.
- **Wrong IME placement** [INFERENCE]. The candidate window is positioned from the hidden layout, and reveal/conceal freezes during composition (input_bridge.rs:798).
- **Duplicated undo.** Undo is bound twice, in the editor context and in gpui-component's "Input" context, so the input's own history never fires (ui/commands.rs:19, 127, 325).
- **Different selection painting.** The surface paints its own caret and selection (surface.rs:1490-1536, 1817-1900).
- **What you get in return:** IME and UTF-16 handling for free. Lesson: **don't put a second text model behind a hidden widget**; implement `EntityInputHandler` on the editor itself.

### 2.3 Lessons that carry over

- **Conceal map.** Use a per-block display→source byte map with a leftmost inverse, and route every hit-test through it (zorite lib.rs:4872-4875, 6537-6552).
- **Affinity.** Keep caret affinity (Vellum display_map.rs:356-476), because GPUI's layout has none (§1.1).
- **Reveal rule.** Reveal by *construct*, the adjacent cluster of spans at the caret (zorite markdown_syntax.rs:~284-300). Reveal all markers on lines a selection touches, so copied bytes equal highlighted bytes (zorite element.rs:3308-3311). Keep list and quote prefixes hidden unless the caret is inside the prefix (:3460-3485).
- **Fresh geometry.** Recompute the edited block's geometry synchronously, before input handlers and bounds queries read it. Both zorite and Vellum carry one-frame-stale geometry bugs (zorite element.rs:1110-1113).
- **Caches.** Persist heights and shaped layouts keyed by (block id, source hash, width, reveal key) from day one. Vellum's dead `ShapeCache` and cleared heights show what happens if you postpone it.
- **Block ids.** Re-derive stable block ids by signature after a reparse (Vellum document.rs:615-640). This is cheap and it keys every cache.

## 3. Design sketch for pile (≤120 lines)

**Shape.** One `MarkdownEditor` entity:
- owns the rope, the block list and a single `EntityInputHandler`;
- renders a GPUI `list()` with one item per block, each item a custom `BlockElement` that paints from the cached layout;
- holds the selection as source byte offsets with affinity;
- leaves the edit log and writer unchanged: `Doc::update(body: &str)` still receives the text on pile's batch tick (pile-core/src/doc.rs:131; pad.rs:749).

| # | Component | Lines (est.) | Reuse | Key risk |
|---|---|---|---|---|
| 1 | **Document model**: `Rope` + `Vec<Block{id, kind, range, hash}>` from pulldown-cmark top-level events; on edit, reparse from the previous block start to the next stable boundary (blank line outside fences and lists); signature-matched ids | 900–1,300 | `Rope`/`RopeExt` from base (base/input/mod.rs:120-121); pulldown-cmark already a dep (pile/Cargo.toml) | Boundary cases: lazy continuation, lists containing fences, setext headings, a fence opened mid-document re-blocking everything below |
| 2 | **Block layout cache**: `(id, hash, width, reveal_key) → {Vec<WrappedLine>, row heights, display↔source map}`; font size, line height and font per block kind | 500–800 | GPUI `shape_text` (gpui/text_system.rs:750) | GPUI's own cache forgets after two frames (line_layout.rs:458-485); a stale map after an edit gives one-frame caret jumps |
| 3 | **Inline renderer with conceal**: roles → display string + `TextRun`s + map; reveal = outermost construct at the caret; links, inline code, images and math as atoms | 1,200–1,800 | `markdown::marks()`, which already yields per-byte roles including `Marker`, from pulldown-cmark (pile/markdown.rs:166) | Caret at hidden boundaries (Vellum's affinity bugs); IME composition inside a span that's about to conceal |
| 4 | **Block element + paint**: text, selection quads, caret, quote bars, rules, checkboxes, code card; hit-testing via the map | 900–1,400 | `paint_quad` / `fill`, `WrappedLine::paint` | Rendering blocks of mixed heights while the caret block's reveal changes its height |
| 5 | **Caret, selection, motion**: graphemes over source skipping hidden bytes; word/line/block; up/down by goal-x across blocks via y (zorite's ±1px step); click, drag, double and triple click, drag autoscroll, shift-extend across blocks | 1,300–1,900 | gpui-base `movement.rs` is `pub(crate)`, so it's a reference only | Wrap-boundary affinity; selections that span blocks no longer rendered by `list()` |
| 6 | **Input handler + IME**: `EntityInputHandler` on the editor; UTF-16 over the **active block only** via `text_input_editable_range`; marked text drawn underlined in place; freeze the block's reveal state while composing; `invalidate_character_coordinates` on scroll | 500–800 | Copy patterns from base state.rs:3966-4460 (Apache-2.0) and zorite lib.rs:5072-5217 (MIT) | CJK/Kana composition across a block split (Enter inside a composition) |
| 7 | **Keymap / actions / input rules**: Enter continues lists, Backspace demotes, Tab indents, ⌘B/I/K, auto-pair, `#␣` / `>␣` / `-␣` rules | 500–800 | `on_enter` / `ListItem` (pile/markdown.rs:363-437); `actions!`, `KeyBinding` | Low |
| 8 | **Undo**: ops `{range, old, new, sel_before, sel_after}`; Typora's 3 s grouping from the first keystroke; structural commands as one step; IME commit as one step | 300–500 | `UndoHistory<T>` (base/undo_history.rs:5-128, pub) | Grouping across IME and structure ops |
| 9 | **Clipboard**: copy markdown source plus plain text; paste normalisation (CRLF, into a table cell); image paste propagated to the host | 250–400 | `read_from_clipboard` / `write_to_clipboard` (gpui/app.rs:1602-1630) | HTML→markdown paste comes later |
| 10 | **Tables as a grid of cell editors**: each cell is an inline-renderer instance over its byte range in the row line; widths measured by shaping cells; wrapping cells; Tab, Enter, ⌘Enter navigation; row/col ops rewrite only the table block; source left verbatim unless pile restructured it (typora.md §4.2 #3) | 1,500–2,500 | zorite tables.rs as reference (MIT) | The biggest single feature: pipe escapes, multi-cell selection, wide tables, caret up/down between cells |
| 11 | **Code blocks**: block-level mono font, fences visible only with the caret inside, card, language label; highlighting on a background task, cached by block hash | 400–700, plus a 300–600 highlighter adapter | Host closure in zorite's style; tree-sitter-highlight or syntect. base has no tree-sitter (docs/research/gpui-base.md §3) | Highlight latency on large blocks |
| 12 | **Virtualization**: `ListState` with `splice` on block insert/remove, `remeasure_items` on edit, height hints from cached heights, caret reveal via `bounds_for_item` / `scroll_to` | 300–600 | gpui `list()` (gpui/elements/list.rs:314-711) or base `v_virtual_list` (base/lib.rs:214-215) | Offscreen blocks have no layout, so `bounds_for_range`, select-all paint and up/down past the viewport need estimates |
| 13 | **Find**: query bar; matches over the rope; reveal and highlight a match in its block | 300–500 | `SearchMatcher::{update(&Rope), update_query, matched_ranges}` (base/input/editor/search.rs:314-373, pub) | Matches inside concealed markers |
| 14 | **Images and links**: block images through an async image store; `open_url` on ⌘-click | 300–500 | `cx.open_url` (gpui/app.rs:1689), `paint_image` | Async heights shifting scroll (zorite needed a scroll compensator) |
| 15 | **Accessibility**: `Role::TextInput` with `TextRun` children for visible blocks, plus the selection | 200–400 | `a11y_synthetic_children` (gpui/element.rs:133; gpui/_accessibility.rs:223-268) | Mapping concealed text to AX character lengths |
| | **Total** | **≈ 9,000–14,500**, plus tests | | Compare zorite at 16.4K and Vellum at ~26K non-test |

**Reusable from gpui-base, through its public API:**
- `Rope` / `RopeExt`
- `UndoHistory<T>`
- `SearchMatcher`
- `v_virtual_list`

**Copy as a reference only** (it's `pub(crate)` or tied to uniform rows):
- the IME handler (state.rs:3966-4460);
- `UndoManager` (undo_manager.rs:66);
- `movement.rs`;
- `DisplayMap` / `WrapMap`.

**Reusable from pile:**
- `marks()` and `on_enter` (pile/markdown.rs:166, 437);
- the edit log, writer and saving, unchanged.

**Must be new:** components 1–6, 10, 12 and 15.

**Order.** Build 1→2→3→4→6→5→8 first: a paragraphs and headings editor with IME and undo. Then add 12, 7, 11, 10, 13 and 14. The flow tests for lists and tables come before the features, per Typora's bug history (typora.md §4.4).

**Effort** [INFERENCE]: roughly 3–5 months, consistent with docs/research/editor-crates.md Option D. Components 3, 5, 6 and 10 carry most of the schedule risk.

## 4. Open questions / risks

- gpui-pre snapshot churn: kit pins `=0.3.8`, and every kit minor moves the snapshot (docs/research/gpui-base.md §4). A ~10K-line editor touching the text-system API will need adapting each bump.
- `list()` vs one big custom element (zorite's choice). `list()` gives virtualization and scroll anchoring for free, but makes cross-block selection painting and hit-testing go through per-item bounds. Decide with a spike.
- Clipboard HTML flavour and multi-click `click_count`: not re-read in this pass.
- Velotype (per-block entities each with their own `EntityInputHandler`) got only a light read. Its cross-block selection (velotype/editor/selection.rs) and no-virtualization approach should be compared with the single-handler design before committing.
