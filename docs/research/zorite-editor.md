# zorite-editor — Typora-style engine candidate

Research snapshot, 2026-10-08. Sources: github.com/packetThrower/zorite (Cargo manifests, crates/zorite-editor/{README,API.md,src}, AGENTS.md, TODO.md, CHANGELOG), gpui-kit crates/base/src/input/editor. `[INFERENCE]` marks unverified guesses.

---

Snapshot 2026-10-08. All claims carry a URL or file:line. `[INFERENCE]` marks guesses. I did not compile anything.

Repo: https://github.com/packetThrower/zorite (GPL-3.0 app, 61★, 4 forks, created 2026-06-05, last push 2026-10-06; https://api.github.com/repos/packetThrower/zorite).

## 1. Crate / license map

Workspace members, from root Cargo.toml: `gpui-bidi, zorite-editor, zorite-markdown, gpui-pdf, gpui-whiteboard, os-cursors, os-spellcheck, ratex-gpui` (https://raw.githubusercontent.com/packetThrower/zorite/main/Cargo.toml, `[workspace] members`). The root app crate `zorite` is `license = "GPL-3.0-or-later"`, `publish = false`.

Every `crates/*/Cargo.toml` that I read says `license = "MIT"`. The README says "licensed MIT so any gpui application can use them" and that all eight are on crates.io (README, 'Workspace layout'). I confirmed LICENSE files in zorite-editor (MIT, "Copyright (c) 2026 Will Lehnertz", full text read) and ratex-gpui (directory listing, 1070 bytes = the same MIT text size). I did not open LICENSE in the other six crate dirs. docs.rs and lib.rs both show MIT for zorite-editor.

| Crate | Ver (Cargo.toml) | License | Purpose | Deps (non-dev) | Notes |
|---|---|---|---|---|---|
| zorite-editor | 0.11.1 (crates.io: 0.10.0 Sep 8, 0.11.0 + 0.11.1 Sep 22 2026) | MIT | WYSIWYG markdown editor | gpui-pre ^0.3, unicode-segmentation 1, zorite-markdown ^0.10 (default-features=false, i.e. `syntax` only), gpui-bidi ^0.1. dev: gpui-pre-platform, os-spellcheck | lib.rs says 19K SLoC, 1 MB; 23 downloads/month (https://lib.rs/crates/zorite-editor). docs.rs: 54% of items documented. Deps ~68–105 MB / ~2M SLoC transitive (gpui itself) |
| zorite-markdown | 0.10.0 | MIT | Read-only markdown view for GPUI (`view` feature: gpui, markdown 1, gpui-bidi) | markdown 1, gpui, gpui-bidi (optional) | `syntax` module is dependency-free; the editor consumes only that |
| ratex-gpui | 0.4.1 | MIT | LaTeX→RenderImage/PNG/SVG and MathQuill-style `MathEditor` (feature `editor`, default) | ratex-parser/-layout/-render/-svg 0.1.x, gpui, image 0.25 | RaTeX itself: https://github.com/erweixin/RaTeX, `ratex-parser` 0.1.14 MIT (crates.io). Rendering ≈ KaTeX (~660 commands); the structural editor models a subset (accents landed in 0.11.0; multi-line environments degrade) |
| gpui-pdf | 0.6.1 | MIT | Page-virtualized PDF viewer | hayro 0.7, image 0.25, kurbo/lopdf optional | features `markup`, `search`, `forms` |
| gpui-bidi | 0.1.1 | MIT | RTL/bidi index↔x map, row layout | gpui, unicode-bidi 0.3 | leaf, GUI-free core |
| os-spellcheck | 0.2.1 | MIT | NSSpellChecker / ISpellChecker | objc2 0.6 family (mac), windows 0.62 | no GUI deps; Linux no-op |
| os-cursors | 0.1.1 | MIT | Custom cursors via NSCursor swizzle, WM_SETCURSOR hook, XCURSOR_* | objc2 family, windows | |
| gpui-whiteboard | 0.5.1 | MIT | Infinite canvas | gpui, serde, serde_json, ttf-parser | |

**Mermaid.** There is no zorite mermaid crate. The app uses git dep `zed-industries/mermaid-rs-renderer` at rev 782b89a… (root Cargo.toml). Its Cargo.toml is MIT, v0.2.2, and the upstream repo is 1jehuang/mermaid-rs-renderer. It is a git-only dependency, not on crates.io under this rev. The editor only takes a `Fn(&str)->Option<(Arc<RenderImage>,f32,f32)>` provider (API.md, `set_block_mermaid_provider`). The host rasterizes the SVG and caches it.

**Image block provider.** Nothing is bundled. It is a closure `Fn(&str) -> Option<Arc<RenderImage>>` (API.md), and the app's own `src/images.rs` implements it (see section 2).

**GPL / AGPL contamination.**
- The only GPL code is the root app (`src/`). Nothing under `crates/` is GPL.
- The app bundles AGPL-3.0 `heic_decoder` (git dep, root Cargo.toml; README License section). It is irrelevant if pile takes only `zorite-editor`, `zorite-markdown` (syntax), `gpui-bidi`, `ratex-gpui`.
- The Linux text-system patch `vendor/gpui-pre-wgpu` is vendored upstream gpui code, excluded from the workspace, and only fixes combining marks on Linux (AGENTS.md).
- Consuming MIT crates is fine for any pile license. MIT requires retaining the copyright notice. If pile vendors the code, keep `LICENSE` and the "Copyright (c) 2026 Will Lehnertz" header.

## 2. zorite-editor internals

Sources: `crates/zorite-editor/{README.md, API.md, src/lib.rs (7191 lines per the `:2874` tail offset), src/element.rs (203 KB), src/markdown_syntax.rs (128 KB), src/tables.rs (63 KB)}` on main.

### Public API
- `bind_keys(cx)` binds actions in key context `"Editor"`.
- `EditorState::new(window, cx)` takes no style. `.with_text(..)`, `.with_placeholder(..)`. Entity implements `Render`, `Focusable`, `EventEmitter<EditorEvent>`, `EntityInputHandler`.
- Reads and writes: `text()`, `value()`, `set_text` (clears undo, does not emit Changed), `replace_range` (one undoable edit, no Changed event), `cursor`, `set_cursor`, `focus`, `bounds_for_offset`, `caret_screen_bounds`, `row_layout`, `offset_screen_top`.
- Events (API.md 'enum EditorEvent'): `Changed`, `OpenLink`, `OpenWikiLink`, `SelectionChanged`, `EditMath{range,source,at_end,inline}`, `MathMenu`, `EditProperties`, `PreviewImage`, `HoverLink`, `PickColor`. `Changed` fires only on user edits, not on `set_text`/`replace_range`.
- Config:
  - `set_markdown_style(SyntaxStyle)` and `clear_markdown_style()`. `SyntaxStyle` has 21–25 pub fields (colors, `mono` font, popover colors, alert icons, property icons), and there is no `Default`, so the host builds it from its theme.
  - Providers, covered below.
  - `set_tab_indent`, `set_auto_replace`, `set_clipboard_writer`, `set_diagnostics`, `on_suggest`, `set_search`, `set_code_languages`, `set_scroll_compensator`, `set_grip_inset`.
- Free functions: `find_in_source`, `math_sources`, `inline_math_sources`, `mermaid_sources` (pre-render helpers).

### Buffer model
- `content: String`, with byte-offset `selected_range` (lib.rs:2484-2487 `splice`: `self.content.replace_range(...)`).
- Undo = full snapshots: `struct Snapshot { content: String, caret: usize }` (lib.rs:254-258), `UNDO_LIMIT = 256` (lib.rs:177-178). `record_edit` (lib.rs:2970-2993) coalesces runs of single-grapheme inserts and deletes via `EditKind::{Insert(end), Delete, Other}`. It pushes a snapshot, trims past 256, and clears redo.
- Consequence: undo memory is O(doc size × 256) worst case, and edits are O(doc) clone per new undo group. [INFERENCE] fine for notes under about 100 KB, a concern for megabyte files.

### Live-preview rendering (per README 'Overview' and `markdown_syntax.rs`)
- Headings (variable line height via `line_scale`, markdown_syntax.rs:1655-1658), bold, italic, strikethrough, inline code, links, `[[wiki-links]]`, `#tags`.
- Blockquotes, lists, clickable task checkboxes (`task_prefix` / `toggle_task_checkbox`, markdown_syntax.rs:1587-1608), fenced code cards, thematic rules.
- Footnote refs `[^x]` rendered as link-colored `[x]` (markdown_syntax.rs:903); footnote definitions muted (:1343).
- `==highlight==`, `<u>`, Obsidian `<span style="color">` and `<mark style="background">`.
- GitHub alerts, with foldable `[!NOTE]-`/`+`. Heading fold (view-local state).
- Block-level raw HTML (`<tag>`, `</tag>`, `<!-- -->`) is only muted, shown literally (markdown_syntax.rs:1350-1355). It is not rendered.
- Tables: grid with in-cell editing, per-column alignment, style marker `<!-- table:STYLE -->`, horizontal scroll for wide tables. Escaped `\|` was fixed (TODO.md 'Cditor audit').
- `key:: value` property panel, `^block-id` anchors, `![[Note]]` transclusion.
- Math: `$$…$$` blocks and inline `$…$` through the math provider. Inline reuses the block raster scaled by `text_em / em`, enabled by `set_block_math_em` (API.md). Display alignment via `<!-- math:left|right -->`.
- Images: a standalone `![](src)` line becomes a block image. Mid-text images flow as inline thumbnails (click → `PreviewImage`). A corner grip drag-resizes and writes `{width=N}` back to the source. `PDF` and other files can be chips via `set_block_chip_provider`.
- Mermaid: ```` ```mermaid ```` fences via a provider.
- Code fences: rounded card, Copy button, language picker (`set_code_languages`), token coloring from `set_code_highlighter(Fn(lang, code) -> Vec<(Range<usize>, HighlightStyle)>)`. Without it, uniform `code` color.
- Everything shows raw source on the caret's row (README: "Everything renders raw under the caret"; API.md block-widget preamble). There is a known caret-parked-on-marker issue class: TODO.md 'Ultrareview of PR #52', patched at two entry points.
- The scanner is line-based (`scan_line`, `task_prefix`, etc.), not a CommonMark parser [INFERENCE: setext headings, indented code blocks, and multi-line inline constructs likely are not handled. I did not verify]. TODO.md records inline-nesting and backtick-run bugs fixed on 2026-07-17, which shows how many edge cases the hand-rolled scanner has had.

### Source / raw toggle
There is no per-block mode switch. The whole editor is either raw (no `SyntaxStyle`) or WYSIWYG (`set_markdown_style`). `clear_markdown_style(cx)` flips at runtime "e.g. a user's WYSIWYG-off toggle" (README; API.md). AGENTS.md calls these the "WYSIWYG" and "raw" views, switched by `AppView.wysiwyg`, plus a separate read-only "reader" view (`zorite-markdown::MarkdownView`). Typora's Cmd+/ whole-doc source toggle maps directly onto set/clear style. Typora's behavior of revealing source for just the caret's block already matches the default reveal-on-caret.

### Block provider API (host plug-in points)
All are `impl Fn(&str) -> Option<…> + 'static` closures called during paint. They must be fast and return `None` while loading, in which case the line shows raw source.

| Provider | Returns |
|---|---|
| image | `Arc<RenderImage>` |
| chip | `SharedString` label |
| embed | `(AnyView, Pixels)` |
| mermaid / math | `(Arc<RenderImage>, logical_w, logical_h)` |
| code highlighter | `Vec<(Range<usize>, HighlightStyle)>` |

The host supplies logical size because it knows the raster density (API.md `set_block_math_provider`). Pre-render helpers are `math_sources`, `inline_math_sources`, `mermaid_sources`. Structural math editing uses a seat/commit protocol: `EditMath` → host builds `ratex_gpui::MathEditor` → `set_editing_block` / `set_editing_inline` → commit via `end_editing_*` + `is_*_range` guard + `replace_range`. This is substantial host glue (ratex-gpui README 'Hosting notes').

### Image loading
- The editor does no I/O. The host decides how a `src` maps to a file.
- Zorite's `src/images.rs` copies imports into `images_dir` and references them relatively (`images/<name>`, resolved against the data dir). It keeps an `ImageStore` HashMap<SharedString, Slot::{Loading, Ready, Failed}> with an off-thread decode (`begin`/`finish`), decode capped at display resolution (JPEG DCT-scaled via jpeg-decoder), and `release()` calls `cx.drop_image` to free atlas textures. Dedup is by hash. HEIC/AVIF decode uses an AGPL dependency in the app only.
- For pile: a plain-file notes folder needs the provider to resolve paths relative to the note file. This is trivially in host code. The `ImageStore` pattern is a good template (async, cached, evictable).

### Soft-wrap, IME, selection, find
- Soft wrap: yes, content-driven height. RTL lines break in logical order via gpui-bidi (README 'Soft-wrap').
- IME: `EntityInputHandler`. A prior O(document) UTF-16↔UTF-8 mapping was reduced to line-local (TODO.md, Cditor audit [x]). I did not test CJK composition.
- Selection: single selection only. Click, drag, double-click word, triple-click line, shift-extend, word-wise alt-arrows. No multi-cursor; `(?i)multi.?cursor` finds nothing in lib.rs.
- Find: only `set_search(matches, active)` highlight ranges plus `find_in_source`. The find bar is host-built, and there is no replace UI (API.md).
- Keybindings (`bind_keys`): arrows, home/end, alt-word, shift-extend, cmd-a, cmd-b/i/u/e, cmd-shift-x/h, tab/shift-tab list-aware indent, cmd-c/x/v, cmd-z, cmd-shift-z / ctrl-y, ctrl-cmd-space, escape (README table). Both `cmd-` and `ctrl-` variants are bound.
- Lists: Enter continues a list or task; an empty item exits; table Enter drops to the cell below (README).
- Paste (lib.rs:2796-2842): reads the clipboard; if it has files/images (`ClipboardEntry::ExternalPaths`) it deliberately `cx.propagate()`s so the host can handle image paste. Text pastes normalize CRLF, and paste into a table cell flattens newlines and escapes pipes. `$$` fences are normalized. Image paste is the host's job.
- Also present: spell-check squiggles via host-supplied `Diagnostic`s and a lazy `on_suggest`; right-click format bar, 'Turn into' block conversion, block drag-reorder grip, color swatches, link hover cards.

### Large documents / perf
- The document is auto-grow, with no internal scroll (README). The host must provide the scroll container, and the viewport is read from `window.viewport_size()`.
- Windowed shaping and paint: element.rs:431-440 (quantized 512 px band), :1575-1582 (offscreen lines paint nothing), :3623+ (offscreen plain-text lines with cached heights skip shaping). TODO.md marks `Windowed rendering + estimated heights` and a cross-frame shaped-line cache as done, and notes lines containing `$`/`![` never window (eligibility gates).
- CHANGELOG 0.11.0: "Large notes no longer hitch while typing — parsing runs off the render thread."
- No published editor-specific perf numbers or benchmarks. README perf tables are DB/search/RSS (FTS5 0.1 ms, RSS ~86→138 MB across 0→50k pages). The editor test count is small: the `mod tests` in lib.rs starts at line 6901 (about 290 lines, a dozen tests), plus unit tests in markdown_syntax.rs. [INFERENCE: low hundreds in total; I did not count.] `src/app/ui_tests.rs` has headless host-level tests.
- Whole-doc `String` + snapshot undo is the scaling limit.

### GPUI version compatibility (critical)
- zorite-editor 0.11.1 depends on `gpui-pre ^0.3` and `gpui-bidi ^0.1`, `zorite-markdown ^0.10`, with dev-dep `gpui-pre-platform ^0.3` (docs.rs).
- Zorite's own lock resolves `gpui-pre 0.3.2` (Cargo.lock ~line 2830), and its root Cargo.toml pins `gpui-component =0.6.0`, `gpui-kit-assets =0.6.0`. The root comment says each gpui-pre release is a different zed sha and warns about API changes.
- Pile's gpui-kit 0.7.1 pins `gpui-pre =0.3.8` (docs/research/gpui-base.md §4). Cargo will happily unify `^0.3` onto 0.3.8, so one gpui graph results. It is not verified that zorite-editor 0.11.1 compiles against 0.3.8 [UNVERIFIED]. API drift across six snapshots (0.3.2→0.3.8) is possible; zorite itself says to move gpui-pre, gpui-component, and kit-assets together.
- The README says explicitly to "resolve to the SAME gpui-pre version as this crate".
- It does not depend on gpui-component or gpui-base (editor Cargo.toml; AGENTS.md 'Crates stay host-agnostic').
- Required spike: add `zorite-editor = "0.11"` next to `gpui-kit =0.7.1 default-features=false`, run `cargo tree -d | grep gpui` (must show one `gpui-pre`) and `cargo check`.

## 3. Non-markdown files

- zorite-editor is a plain-text editor when no `SyntaxStyle` is installed (README: "text editor first"). In raw mode it offers only spell squiggles and search highlights. There is no whole-document highlighter hook. `set_code_highlighter` runs only for fenced code blocks inside WYSIWYG markdown. There is no line-number gutter (only `row_layout()` to let the host draw one), no code folding, no indent guides beyond list guides, no auto-indent or bracket pairing (auto-pair is delegated: `last_edit_was_keystroke` + `take_replaced_selection` are host hooks), no multi-cursor.
- It uses proportional-font-friendly prose layout (line height 1.45× font, `LINE_HEIGHT_RATIO`), so it is not a code editor.
- Hack: wrap a code file's text in a synthetic ```` ```lang ```` fence so the highlighter hook runs. Not recommended: [INFERENCE] fragile and wrong for undo/IO.
- For pile's code/JSON/etc. files, use gpui-base `Editor` (rope, line numbers, folding, search, decorations) with an `InputHighlighter` backed by tree-sitter directly. gpui-base ships no tree-sitter, and kit's tree-sitter features re-enable gpui-component (docs/research/gpui-base.md §3). Zorite's way (gpui-component `tree-sitter-*` features, ~0.5–1 MB per grammar, root Cargo.toml comment) would also pull gpui-component. So either accept the component dependency or write a ~300–600-line highlighter adapter on `tree-sitter-highlight` / `syntect` and use it BOTH for base-Editor code files and for zorite-editor's fenced-code closure. One highlighter, two surfaces.
- Result is a two-editor architecture behind a pile-owned `NoteView` enum: zorite-editor for markdown, base Editor for everything else. A shared outer model (file path, dirty flag, save, find, autosave) needs the common surface to be text() / set_text / cursor / on-change, which both expose.

## 4. Typora parity

| Typora feature | zorite-editor | Evidence |
|---|---|---|
| Inline images (block) | **Supported** (host provider) | `set_block_image_provider`; drag-resize writes `{width=N}`; raw under caret |
| Images mid-text | **Partial**: small inline thumbnails, click → `PreviewImage` | README 'Block widgets'; the max size cap is host/editor-defined |
| Inline math `$…$` | **Supported** (host raster) | `set_block_math_em`, `inline_math_sources`, `EditMath{inline:true}` |
| Display math `$$…$$` | **Supported**, with alignment markers | API.md; `exit_math`, `math_align` |
| Math source editing | **Supported, different from Typora**: caret/click → host-seated structural MathQuill editor (ratex-gpui `MathEditor`), not raw LaTeX | README; ratex-gpui README. Raw LaTeX is visible while the caret is on the line |
| Code blocks | **Supported**: card, Copy, language picker, host highlighter. No line numbers or run | README, `set_code_highlighter`, `set_code_languages` |
| Mermaid / diagrams | **Supported** (host provider); Typora's other diagram types are not covered | `set_block_mermaid_provider` |
| Tables | **Supported**: grid, in-cell editing, row/col ops, alignment, 4 styles, h-scroll | API.md 'Table editing'. Typora's table toolbar and drag-resize are missing |
| Task lists | **Supported** (clickable checkbox) | markdown_syntax.rs:1587-1608 |
| Lists / Enter-continue / indent | **Supported** | README |
| Blockquote, alerts, hr, headings, footnotes | **Supported** (footnote refs/defs styled, not a popover) | README; markdown_syntax.rs:903, :1343 |
| Raw HTML rendering | **Missing / partial**: block HTML muted, not rendered; only `<u>`, `<mark>`, `<span style=color>` rendered | markdown_syntax.rs:1350-1355 |
| YAML front matter | **Partial**: `key:: value` properties panel (Logseq syntax), not `---` YAML [INFERENCE: not verified] | README |
| Preview ↔ source toggle | **Supported** (whole editor). `clear_markdown_style` / `set_markdown_style` | README; AGENTS.md 'The three views' |
| Per-block source reveal on caret | **Supported** (the Typora model) | README 'raw under the caret' |
| Focus mode (dim non-active paragraph) | **Missing** (no hits for focus/typewriter/zen in lib.rs, element.rs, TODO.md) | grep |
| Typewriter mode (caret centered) | **Missing** (same). Host could do it with `caret_screen_bounds()` + the host scroll container; the `set_scroll_compensator` hook is for async-height deltas | API.md |
| Outline / heading fold | **Partial**: heading fold chevron, view-local | README |
| Find/Replace | **Partial**: highlight ranges only; the bar and replace are host-owned | `set_search`, `find_in_source` |
| Spell check | **Supported** via OS (os-spellcheck) | README; Cargo |
| Auto-pair brackets/markdown | **Host-owned** (hooks only), though Obsidian-style `[[ ]]` completion is the app's | API.md |
| Paste image to file | **Host-owned** (editor propagates paste with files) | lib.rs:2796-2806 |
| Multi-cursor, column select | **Missing** | grep; single `selected_range` |
| RTL/bidi | **Supported** (unusual strength) | gpui-bidi |
| Export (PDF/HTML) | **App-side only** (oxidize-pdf in src/export.rs) | README, root Cargo.toml |

## 5. Project health

- Age and activity: repo created 2026-06-05; pushed 2026-10-06 (GitHub API). The latest commits read were 2026-10-01 (v0.12.1 docs and a clippy fix).
- Releases:
  - v0.8.0 2026-07-11, v0.9.0 07-16, v0.10.0-beta.1 07-18, beta.2 07-22, v0.10.0 07-23, v0.10.1 07-24.
  - v0.11.0-beta.1 08-25, v0.11.0 08-30.
  - v0.12.0 09-22, v0.12.1-beta.1 09-28, v0.12.1 10-01.
  - About a stable release every 1–4 weeks.
- Crate cadence: zorite-editor 0.10.0 (Sep 8), 0.11.0 and 0.11.1 (Sep 22). The editor on crates.io can lag main (0.12.x app work after 0.11.1; whether the editor changed since is unverified).
- Contributors (GitHub contributors API): packetThrower 809 commits, dependabot 23, shimoxi123 1 (the zh-CN i18n PR). Bus factor is effectively 1. CHANGELOG and commits state "Developed in close collaboration with Claude" (README) and commit trailers show `Co-Authored-By: Claude`.
- The Cditor audit in TODO.md was a full review of another editor (JYChen-8866's Cditor) and fed 8 bug fixes and 6 perf items into zorite-editor. Open issue #16 "replace WYSIWYG editor" (by JYChen-8866, 8 comments, 2026-06-23) is the only editor-related open item besides #54 "multiline latex sytax" (9 comments, 2026-07-20). Total open issues 2 (API) or 5 (GitHub counter, incl. PRs). This reads as small user base (61★), not a clean bill of health.
- CI: `ci.yml` runs fmt, clippy -D warnings, `cargo test --workspace` on five targets (AGENTS.md). Tests: `src/app/ui_tests.rs` headless flows, in-file unit tests; exact count not measured.
- README caveats: ad-hoc codesign, not notarized (Cargo.toml packager.macos); PDF export loses ligatures (README); the editor 'main thread only' and 'layout queries return None before first paint' (editor README).
- Docs quality: strong. `API.md` (1272 lines) documents every public item with edge cases. The docs.rs coverage badge says 54% of items documented, 0/97 with examples.
- Fragility signals: hand-rolled per-line markdown scanner with a history of inline-nesting, escape, backtick, and table-pipe bugs (TODO.md Cditor audit, all fixed 2026-07). Mixed LTR and RTL layout code paths are extensive.

## 6. Options, effort, recommendation

### What gpui-base Editor offers for Typora-style rendering (option c evidence)
The base Editor stack (crates/base/src/input/editor):
- Display pipeline: Buffer(Rope) → WrapMap → FoldMap → DisplayMap (display_map/README.md). Only wrap and fold layers; nothing like inlay, concealment, or block layers (I grepped display_map.rs, base/element.rs, and editor/mod.rs for conceal|inlay: no matches).
- `decorations.rs` (26 KB): `TextDecoration` = `HighlightStyle` over a byte range (paint-only) and `RangeDecoration` Fill/Frame geometric overlays that follow edits ('without changing text layout').
- `inline_tokens.rs` + `token_presentation.rs`: atomic inline objects with custom renderers (`InlineTokenContext`, `AnyElement`), but the docs state these apply to Input/Textarea only, not Editor (docs/research/gpui-base.md table).
- `highlighting.rs`, `search.rs`, `diagnostics.rs`, `indent.rs`, folding: all Editor features.
- Uniform line height; no per-line height scale (headings), no replace-range-with-element, no block widget gaps (images, math, mermaid, tables).
- Prior research already notes Paperoll needed to patch base to get auto-height editors (docs/research/gpui-base.md §5).

So option (c) = drop in the markdown highlighter (easy), but images, display math, tables and variable heading size require new display-map layers, element painting, and hit-testing in a 183 KB `element.rs` and 446 KB `state.rs`. That is a fork of gpui-base or an upstream feature project.

### Option (a): depend on zorite-editor as-is
- Work: a one-day `cargo tree`/`cargo check` compat spike against gpui-pre =0.3.8 (UNVERIFIED, could need a small patch). Then host glue: `SyntaxStyle` from pile's theme (21–25 fields), image provider and store (copy images.rs pattern: relative to note dir, async decode, `drop_image`), math provider (ratex-gpui `render_latex` cached by LaTeX; pre-render with `math_sources`), optional `MathEditor` seat/commit (~1–2 days), mermaid (optional), code highlighter closure, scroll container + caret-into-view, find bar via `set_search`, file I/O and dirty tracking, raw/WYSIWYG toggle, own focus/typewriter-mode in the host scroll view. [INFERENCE] about 1.5–3 weeks for a first-class markdown surface with images and math.
- Pros: ships now; MIT; pure gpui; strong API doc; IME/bidi/tables/undo coalescing already done; independent of gpui-component.
- Cons: bus factor 1, single-host-validated; per-line scanner semantics; String + snapshot undo; single selection; gpui snapshot coupling; focus/typewriter must be built outside; no whole-file highlight.

### Option (b): vendor / fork zorite-editor (MIT)
- Cost: ~19K SLoC (lib.rs 7191 lines, plus element.rs, markdown_syntax.rs, tables.rs) that pile would own. Cleanest is vendoring the editor + markdown(syntax) + bidi crates (3 small leaf crates) and pinning them to the gpui-pre of gpui-kit. Rebasing upstream fixes will be manual.
- Effort: initial vendor + compile fixes ~2–4 days; then ongoing maintenance. Pile-specific changes (focus mode, typewriter mode, rope or diff-based undo, single-selection extension, multi-cursor if wanted) are each [INFERENCE] 1–3 weeks in a 7K-line `lib.rs` with heavy cross-references.
- When to choose: if the compat spike shows API drift, or if the upstream stalls (bus factor 1, AI-assisted), or if pile needs the Typora features above. Start as (a) behind a thin wrapper so (b) is a switch.

### Option (c): build Typora-style live preview on gpui-base Editor
- [INFERENCE] 2–4+ months: new display-map layer for concealed ranges; variable row heights; block-widget gaps and overlays for image/math/mermaid/table; tables in cell form; hit-testing; IME correctness across hidden ranges; plus keeping base's churn (weekly kit releases with breaking changes, docs/research/gpui-base.md §4). Re-implements what zorite-editor already did over ~4 months of one-person work with AI assistance. The only advantage is a unified Editor engine for all file types (rope, multi-cursor, base's LSP/search/undo transactions).

### Recommendation
1. Markdown: adopt zorite-editor via a pile-owned `MarkdownSurface` wrapper (a trait boundary around text/set_text/replace_range/cursor/events and the provider setters), pinned `=0.11.x`. Run the gpui-pre =0.3.8 compile spike first. Keep ratex-gpui for LaTeX rendering and optional structural math editing, and add mermaid later.
2. Non-markdown: gpui-base `Editor` + a tree-sitter `InputHighlighter` written by pile, reused as the `set_code_highlighter` closure for fenced code, so no gpui-component and no duplicated grammar set.
3. Put focus mode and typewriter mode in the host scroll view (`caret_screen_bounds`) and a dim overlay; accept that focus-dim of non-active paragraphs needs editor changes (vendored fork) [INFERENCE: the line-rendering code would need an opacity input for non-caret blocks].
4. Plan a vendor fallback: keep the wrapper narrow so swapping to a vendored copy is a Cargo path change.
5. Use MIT-licensed crates only; keep copyright notices. No GPL entanglement arises from taking `crates/*`.

## Implications for pile
- zorite-editor satisfies the 'seamless, source-first, inline images / LaTeX / code blocks / preview-source toggle' brief better than anything else surveyed, and its model (markers revealed under the caret) is Typora's.
- It plugs into gpui-kit 0.7.1 default-features=false without gpui-component, subject to the gpui-pre compat spike.
- Pile owns: image store (relative-to-note paths, async, evictable), math/mermaid raster caches, highlighter, scroll container, find bar, file I/O, toggle UI, focus/typewriter modes, the quick-capture bar.
- Agent proposals: `replace_range` gives undoable programmatic edits that skip `Changed`. Search/diagnostic highlight ranges can mark proposals (diagnostics are squiggles only, so a proposal diff view should be a separate pane per earlier plans).
- Accessibility-optional capture is orthogonal to the editor: nothing in zorite-editor needs Accessibility. Clipboard/text paste is plain `read_from_clipboard`.
- Notes size: keep notes under about 1 MB; snapshot undo clones the whole buffer.

## Open questions / risks
1. Does `zorite-editor 0.11.1` compile and behave on `gpui-pre =0.3.8`? Zorite itself locks 0.3.2 and warns each snapshot may break gpui API. Needs a spike; not tested here.
2. Upstream health: 1 maintainer, 4-month-old repo, AI-assisted; only Zorite uses the crate (23 downloads/month on lib.rs). If it stalls, pile must vendor.
3. Editor on crates.io may lag main (0.11.1 on Sep 22 vs app 0.12.1 on Oct 1). Check whether main has editor changes post-0.11.1 before pinning crates.io vs a git rev.
4. Per-line scanner semantics vs CommonMark/GFM edge cases (setext headings, indented code, nested blockquote+list, multi-line inline spans): unverified. Test with real pile notes and the CommonMark spec examples.
5. Undo is full-document snapshots (256 cap); large files (multi-MB) and memory profile unmeasured. Mitigate by only using zorite-editor for markdown notes and base Editor otherwise.
6. No focus/typewriter mode; no multi-cursor; no replace UI; find bar must be built.
7. IME/CJK correctness was optimized in 0.11 but not independently tested; verify on macOS with Pinyin/Kana before commit.
8. Math flow requires considerable host glue (seat/commit protocol, pre-rendering, scroll compensator for async raster height changes). Estimate 1–2 days minimum.
9. Zorite's `markdown_style` palette assumes reader/editor parity decisions (e.g. list indentation follows reader look). Pile has no reader view, so line-spacing differences are cosmetic only.
10. Raw HTML (images via `<img>`, `<details>`) is not rendered. Typora users may expect it.
11. If pile later wants one engine for everything, option (c) or the fork route is the only way; decide before shipping a public file-format promise.
12. Not verified: LICENSE files in six crate directories (Cargo.toml declares MIT), docs.rs/crates.io published versions of gpui-pdf, gpui-bidi, os-*, gpui-whiteboard (README says all published), and the exact test counts.