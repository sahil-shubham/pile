# Editor building blocks in Rust — what's popular, what fits GPUI

> **Corrected 2026-10-09 by `block-editor.md`.** This survey missed velotype (a 591★ Apache-2.0 Typora-style block
> editor on GPUI) and writ, and its §1.3 ruling-out of Parley inside GPUI is contradicted by Cditor's working
> Parley→GPUI glyph bridge. The recommendation in §4 (adopt zorite) is superseded there.

Research snapshot, 2026-10-08. Sources: lib.rs/crates.io stats, GitHub, docs.rs (gpui-pre 0.3.8, parley), zed crates/{editor,rope,text,sum_tree,markdown} Cargo.toml and display_map sources. `[INFERENCE]`/`[UNVERIFIED]` mark guesses.

---

Snapshot 2026-10-08. Downloads/month, release dates, license and dependent counts come from lib.rs pages that I read. Stars come from shields.io/GitHub pages that I read. `[INFERENCE]` marks guesses. `[UNVERIFIED]` marks figures I could not retrieve; for cosmic-text and tree-sitter-highlight, lib.rs and crates.io returned 403/502.

## 0. Answer to the question

Yes, popular and nuanced crates exist for every layer **below** the editor engine. They are ropey, pulldown-cmark, tree-sitter, syntect, parley and cosmic-text. No popular crate exists at the engine layer for "Typora-style conceal + inline images + math + variable heading size, rendered by GPUI".

- Parley's `PlainEditor` is documented as a "Basic plain text editor with a single style applied to the entire text" (docs.rs/parley/latest/parley/editing/struct.PlainEditor.html). That rules it out for styled headings.
- Zed's editor and its rope/text/markdown crates are GPL-3.0-or-later (crates/{editor,rope,text,markdown}/Cargo.toml).
- helix-core on crates.io is a 0.0.0 MPL-2.0 placeholder (lib.rs/crates/helix-core). It is only usable as a git dependency.
- Every GPUI markdown editor I found is tiny: zorite (61★), Markion (20★), vellum (16★, search snippet only), crabmd.

The real choice is therefore which engine to own or adopt. It is not a choice between mature libraries.

## 1. Layer-by-layer table

### 1.1 Text buffer

| Crate | Stars | Downloads/mo | Latest release | License | Dependents / notable users | Fit for pile |
|---|---|---|---|---|---|---|
| ropey | 1.7k (github.com/cessen/ropey) | 1,284,865 | 1.6.1 (Oct 18 2023) stable; 2.0.0-beta.1 (Aug 2 2025) | MIT/Apache-2.0 | 1,081 crates (319 direct). Co-owned by Helix authors (Hrastnik, Kuthe). gpui-base pins `=2.0.0-beta.1`. | Best default. char-indexed in 1.x. The 2.0 beta is not battle-tested per its own README, so use 1.6.1 if pile owns an engine. Both versions can coexist in one lockfile. |
| crop | 320 | 66,833 | 0.4.3 (Apr 25 2025) | MIT | 18 crates | UTF-8 byte indexing matches tree-sitter and pulldown-cmark offsets. O(1) clone for background snapshots. Recognises only LF/CRLF. Small community. |
| lapce-xi-rope | n/a | 13,900 | 0.4.0 (Dec 19 2025) | Apache-2.0 | 4 crates (Lapce) | Persistent rope with Delta/Subset/Engine. Xi is unmaintained upstream. Use only if you want xi-style deltas. |
| jumprope | n/a | 16,772 | 1.1.2 (May 2023) | ISC OR Apache-2.0 | 7 crates | Fastest on traces but has no line API. Not suited to an editor display layer. |
| gpui-pre-sum-tree | n/a | 74,545 | 0.3.8 (Oct 5 2026) | Apache-2.0 | 84 crates. Snapshot of Zed's `sum_tree`. gpui-base depends on it. | Building block for a custom display-map layer, same as Zed and gpui-base use. The upstream Zed `sum_tree` is Apache-2.0 with `publish=false` (crates/sum_tree/Cargo.toml). |
| Zed `rope` / `text` | 91k (zed repo) | not published | n/a | **GPL-3.0-or-later** (crates/rope/Cargo.toml, crates/text/Cargo.toml) | Zed | Unusable unless pile is GPL. |
| helix-core | 46.5k (helix repo) | placeholder only | 0.0.0 on crates.io (Jun 2021) | MPL-2.0 (file-level copyleft) | Helix | Not on crates.io. Git dependency only. From memory it has Rope, Transaction/ChangeSet, Selection, history and movement `[INFERENCE]`. Modal-editing assumptions and API churn make it a poor fit for a prose pad. |
| diamond-types / cola (CRDT) | 1.8k (diamond-types) | n/a | n/a | n/a | n/a | Overkill with no collaboration requirement. cola not fetched. |

Sources: lib.rs/crates/{ropey,crop,lapce-xi-rope,jumprope,gpui-pre-sum-tree,helix-core}.

### 1.2 Editing model (selections, transactions, undo, motions)

| Crate | Stars | Downloads/mo | Release | License | Coupling | Fit |
|---|---|---|---|---|---|---|
| gpui-base `input` (`UndoManager`, multi-selection, IME) | gpui-kit 16.5k | gpui-base 48.6K | 0.7.1 (Oct 5 2026) | Apache-2.0 | Bound to its own `DisplayMap`/element, `state.rs` about 4.3K lines, `element.rs` about 4.8K lines (docs/research/gpui-base.md) | The only GPUI-native, production-grade (Longbridge Pro) editing model. |
| floem-editor-core | Lapce 39k | 4,903 | 0.2.0 (Nov 14 2024) | MIT | Lapce-derived, 7K SLoC, tied to the floem stack and xi-rope `[INFERENCE]` | Dormant. No. |
| helix-core | 46.5k | n/a | n/a | MPL-2.0 | Git-only | Reference for the design, not a dependency. |
| Zed `text` | 91k | n/a | n/a | GPL-3.0 | Anchors, CRDT-aware | Unusable. |
| parley `PlainEditor` | 751 | parley 784,842 | 0.11.1 (Aug 16 2026) | Apache-2.0 OR MIT | Owns its own `Layout`. Single style for the whole text. Has IME preedit, selection geometry and AccessKit. | Not usable for styled markdown. |
| cosmic-text `Editor` | 2.2k | [UNVERIFIED] | 0.19.0 (docs.rs) | MIT/Apache-2.0 (docs.rs lists LICENSE-MIT) | Owns shaping and layout | Same objection as parley. |

### 1.3 Text layout and shaping

| Option | Verdict |
|---|---|
| GPUI's own system: `TextSystem` (`resolve_font`, `line_wrapper`, advances), `WindowTextSystem` shaping, `Window::paint_glyph(origin, FontId, GlyphId, size, color)`, `paint_emoji` | The only sensible option. |
| parley (HarfRust shaping, fontique fonts) or cosmic-text (own font DB) | Not sensible. I confirmed `Window::paint_glyph` takes GPUI `FontId`/`GlyphId` (docs.rs/gpui-pre/0.3.8/gpui/struct.Window.html). Those IDs come from the platform text system (CoreText on macOS; DirectWrite on Windows per the gpui-pre README). Glyph IDs from another shaper do not map onto GPUI's rasteriser and atlas. The workaround is to bypass GPUI text and paint glyph paths or sprites yourself, which means you own rasterisation, subpixel positioning, emoji and font fallback. |

I did not find a way to inject foreign glyph runs into GPUI. `[INFERENCE]` Mixing the two shapers would also give hit-testing and IME rect mismatches.

### 1.4 Markdown parsing for live styling

| Crate | Stars | Downloads/mo | Release | License | Dependents | Positions / incremental | Fit |
|---|---|---|---|---|---|---|---|
| pulldown-cmark | 2.7k | 17,846,055 | 0.13.4 (May 20 2026) | MIT | 4,415 crates | `into_offset_iter()` yields `(Event, Range)` byte offsets. Not incremental; full reparse. | Best default for the styling pass: tiny, fast, CommonMark-correct. Footnotes, tables, tasklists and strikethrough are opt-in. Zed's `markdown` crate depends on it (Cargo.toml). Markion uses it (README). |
| comrak | 1.7k | 935,504 | 0.56.0 (Oct 6 2026) | BSD-2-Clause | 989 crates | AST with sourcepos (line:col, optionally char columns). Not incremental. | Strongest extension set: math-dollars, math-code, wikilinks, alerts, footnotes, highlight, underline, front matter. CommonMark 652/652, GFM 670/670. Heavier at 45K SLoC. |
| markdown-rs (`markdown`) | 1.6k | 1,701,509 | 1.0.0 (Apr 23 2025) | MIT | 542 crates | mdast with line:col+offset positions. Math and frontmatter built in. Not incremental. | What gpui-base's TextView uses. Good if pile also wants an mdast. |
| tree-sitter-md | 626 | 316,885 | 0.5.3 (Feb 26 2026) | MIT | 262 crates | Incremental (tree-sitter edit/reparse). Two grammars: block, then inline via included ranges. | README: "not recommended … where correctness is important", aimed at highlighting in Neovim and Helix. No `$math$` extension; it has wiki-link, tags and YAML/TOML metadata only. Zed has it as a dev-dependency of editor. |

None of the CommonMark parsers is incremental. For single-note documents of typical size a full reparse per keystroke is plausibly cheap. `[INFERENCE: not measured]` Markion reuses independently parseable regions after local edits, but that is app-level caching (Markion README, Performance). zorite sidesteps the issue with a per-line scanner and moved parsing off the render thread in 0.11.0 (docs/research/zorite-editor.md).

For byte ranges to style, use **pulldown-cmark offset iter** (or comrak if you want its extension set). Use tree-sitter-md only if the incremental parse is actually needed.

### 1.5 Syntax highlighting

| Crate | Stars | Downloads/mo | Release | License | Dependents | Notes |
|---|---|---|---|---|---|---|
| tree-sitter | 27k | 6,205,380 | 0.27.0 (Aug 30 2026) | MIT | 4,010 crates | Incremental parsing. Grammars ship as separate crates. |
| tree-sitter-highlight | n/a | [UNVERIFIED] | 0.27.0 (docs.rs) | MIT (tree-sitter org) | n/a | Query-driven highlight events. The standard pairing with tree-sitter. |
| syntect | 2.4k | 3,898,741 | 5.3.0 (Sep 27 2025) | MIT | 1,936 crates | Sublime grammars. Used by bat, delta, Zola, Typst, comrak, Markion. Author calls it "mostly complete". The default `onig` build is about 2× faster than pure-Rust `fancy-regex`. Not incremental per se, but it exposes cacheable parse state. |
| arborium | 502 | 25,581 | 2.18.2 (Aug 28 2026) | MIT/Apache-2.0; bundled grammars keep their own licenses | 41 crates | About 70 grammars bundled, source 186 MB, 5.5M SLoC. Sponsored by Zed. Co-developed with LLMs. Heavy build. |

Fit: for fenced code in a notes app, syntect is the lowest-risk choice (Markion and others take it). Use tree-sitter-highlight if pile also wants a highlighter for non-markdown files. gpui-base ships no tree-sitter (docs/research/gpui-base.md), and the kit's tree-sitter features re-enable gpui-component.

### 1.6 Math (LaTeX to something GPUI can paint)

| Option | Stars | Downloads/mo | Release | License | Output | Verdict |
|---|---|---|---|---|---|---|
| RaTeX (`ratex-parser`/layout/render/svg) | 1.5k | 33,129 | 0.1.14 (Jul 28 2026) | MIT | Display list to PNG (tiny-skia), SVG or PDF. Pure Rust, KaTeX-aligned, includes mhchem. Lacks `\includegraphics`. | Best fit. |
| ratex-gpui | n/a (zorite repo) | n/a | 0.4.1 (Sep 22 2026) | MIT | `render_latex()` returns `gpui::RenderImage`, pure CPU and cacheable. `default-features=false` gives render-only. | Drop-in for GPUI. 3.5K SLoC. |
| pulldown-latex | 73 | 21,126 | 0.8.0 (Jul 28 2026) | MIT | MathML only | No. You would need a MathML renderer. Its README says not recommended for large-scale production. |
| mitex | 623 | 3,312 | 0.2.4 (Jun 2024) | Apache-2.0 | TeX to Typst source | Only useful with Typst. |
| typst | 56k | n/a | n/a | n/a | Full typesetter, SVG/PNG | Heavy as a math engine: it needs a Typst world, fonts and a compile step. License not checked (I believe Apache-2.0 `[INFERENCE]`). Not recommended for inline math in an editor. |
| katex-rs / MathJax | n/a | n/a | n/a | n/a | Need a JS runtime | Not evaluated. Contradicts the pure-Rust goal. |

RaTeX is also what both zorite and Markion embed (Markion README: embedded RaTeX engine with bundled fonts, cached SVG).

### 1.7 Related building blocks

Pile's mermaid story is whatever zorite uses: a git dependency on `mermaid-rs-renderer` (docs/research/zorite-editor.md). Not a layer in this survey.

## 2. Engines usable in GPUI

| Engine | Stars / downloads | License | GPUI compat | Buffer | Conceal markers | Variable line height | Inline/block widgets | Markdown | Verdict |
|---|---|---|---|---|---|---|---|---|---|
| **gpui-base `Editor`** | gpui-kit 16.5k★, 1k forks; gpui-base 48.6K/mo | Apache-2.0 | native (`gpui-pre =0.3.8`) | ropey 2.0.0-beta.1 rope; multi-selection; UndoManager; IME | **No.** Display pipeline is Buffer→WrapMap→FoldMap→DisplayMap. | **No.** Uniform line height. | Inline tokens exist only for Input/Textarea, not Editor. No block gaps. | Highlighting through `InputHighlighter` only; `TextDecoration` is paint-only | Best code/plain editor. Needs real engine work for Typora features. |
| **zorite-editor** | zorite repo 61★; crate 23/mo | MIT | `gpui-pre ^0.3`; compile on 0.3.8 not yet tested | `String` + snapshot undo (256 cap), single selection | **Yes**, markers dim or hide off-caret, raw under caret | **Yes**, heading `line_scale` | Block images, inline thumbnails, math, mermaid, tables, code cards, task checkboxes via host providers | Hand-written per-line scanner | The only drop-in. See the earlier research for the full risk list. |
| Zed `editor` | 91k★ | **GPL-3.0-or-later** | Zed-internal (project/workspace/ui deps; editor Cargo.toml) | MultiBuffer | Folds with placeholders, Blocks | Per-block | Yes (BlockMap) | Not markdown-oriented | Not usable. Architecture reference only. |
| adabraka-ui editor | 55 dl/mo, 0.3.9 Feb 2026 | MIT | Requires `adabraka-gpui` fork, not `gpui-pre` | rope | No | No | No | No | Incompatible GPUI fork. Reject. |
| iamnbutler/gpui-editor | n/a | MIT OR Apache-2.0 | Built on `gpui-unofficial` | GapBuffer | No | No | No | syntect highlighting only | Code-editor toy on another GPUI fork. Reject. |
| Markion (willmove) | 20★ | MIT | App (GPUI), not a published engine that I found | `String`; README: "still uses a `String` buffer rather than a rope" | Yes, "progressive syntax reveal" | `[INFERENCE]` yes | Math, mermaid, images, tables | pulldown-cmark, RaTeX, syntect | Useful reference with a four-mode design. Not a dependency candidate. |
| crabmd (Blankeos) | n/a | n/a | App | Block document | Syntax hidden | Yes | Images, tables | Not source-first: "you type in the rendered document" | Different model (Notion-like). Not suitable for source-first. |
| vellum (wzzc-dev) | 16★ | n/a | App | n/a | n/a | n/a | n/a | n/a | README fetch 404. Unverified. |

Typora-feature summary for the two viable bases:

| Feature | gpui-base Editor | zorite-editor |
|---|---|---|
| Headings sized | No (needs per-row height) | Yes |
| Markers dimmed off-caret | Via paint-only `TextDecoration` (dim only; width unchanged) | Yes (dim/hide) |
| Markers hidden | No | Yes |
| Inline images | No | Yes (block, plus inline thumbnails) |
| Inline/display LaTeX | No | Yes (host raster) |
| Highlighted code fences | Highlighter must be written | Yes via provider closure |
| Raw source toggle | Trivial (don't install the markdown highlighter) | `clear_markdown_style` |
| Multi-cursor | Yes | No |
| Scales to large text | Yes (rope, wrap cache) | Weak (String + snapshot undo) |

## 3. Canonical architecture and effort

### 3.1 How Zed and the others structure it

- Zed's `DisplayMap` stacks layers bottom to top: `InlayMap`, `FoldMap`, `TabMap`, `WrapMap`, `BlockMap`, then highlights (crates/editor/src/display_map.rs, lines 1-60). Each layer is a SumTree of `Transform`s (isomorphic vs replaced). It converts coordinates between layers, with a `sync` function that maps edits down the stack.
- Conceal in this architecture is a fold or crease with a placeholder renderer (`FoldPlaceholder`, `ChunkRenderer`). Block widgets (diagnostics, images) are `BlockMap` blocks.
- Size I measured by reading each raw file's tail count: display_map.rs about 4,980 lines, block_map.rs about 5,830, fold_map.rs about 2,580, wrap_map.rs about 2,140, inlay_map.rs about 2,710, element.rs about 12,140. That is roughly 30K lines for layout and paint, before `multi_buffer`/`language`.
- Zed's markdown preview is a separate read-only view built on the GPL `markdown` crate (pulldown-cmark + html5ever + mermaid, crates/markdown/Cargo.toml). Editing remains plain source with tree-sitter highlighting. Zed does not do Typora-style live preview inside the editor.
- Helix and Lapce render source-first: highlight and fold, no inline widgets. I did not read their layout code.
- gpui-base ports the reduced form of the same idea: SumTree wrap cache, folds, and decoration overlays (docs/research/gpui-base.md).

### 3.2 Effort to reach "conceal + block widgets + heading sizes"

All estimates are `[INFERENCE]`; I did not build any of these.

| Path | Work | Estimate | Ongoing cost |
|---|---|---|---|
| **A. zorite-editor as is** | Compile spike against `gpui-pre =0.3.8`; `SyntaxStyle` from pile's theme; image store, math provider (ratex-gpui), highlighter closure; host scroll, find bar, toggle (from the earlier research) | 1.5-3 weeks to a first-class surface | Bus-factor-1 dependency; GPUI snapshot coupling |
| **B. Vendor zorite and own it** | A plus vendoring about 19K SLoC and keeping MIT notices | A + 2-4 days of compile fixes | You own all fixes. Pile-specific changes (rope-backed or diff undo, focus mode) each 1-3 weeks `[INFERENCE]` |
| **C. gpui-base Editor + new layers** | (1) Conceal layer: try FoldMap with empty placeholders first (spike 2-3 days). If that fails, a new SumTree layer of about 1-1.5K lines modelled on fold_map. (2) Row heights: replace the uniform line height in wrapping, scroll and hit-testing (touches element.rs and state.rs, about 9K lines combined). (3) Block widgets: a single-purpose block layer of about 1.5-2.5K lines (images, math, code cards), plus IME and cursor across hidden ranges. (4) Rebase on weekly breaking kit releases (0.6.x→0.7.x were breaking). | 2-4+ months for one developer | Highest: fork drift. Paperoll already carries a vendored patch for auto-height editors and has to port it each upgrade (docs/research/gpui-base.md §5) |
| **D. Own small engine** (ropey 1.x or crop + pulldown-cmark/tree-sitter-md + GPUI `shape_text`/`WrappedLine`) | EntityInputHandler (upstream `input.rs` example is a single-line 790-line sample), multi-line wrap, selections, undo, scroll, hit-testing, then conceal, per-block heights and widgets designed in from day one. A block-wise layout (each paragraph, heading and image laid out as its own block) avoids Zed's coordinate-space stack. | 3-5 months to match zorite's Typora subset. Base editor parity alone is 3-6 weeks per docs/research/gpui-base.md. | You own IME, undo and wrap bugs; no upstream |

Only path A costs weeks. C and D cost months and mostly rebuild what zorite already ships.

## 4. Recommendation: one engine for pile v0

**Use zorite-editor for markdown notes in v0, behind a thin pile-owned wrapper, and vendor it as a workspace path crate after the compile spike passes.** Use gpui-base `Editor` only for non-markdown files.

Why this is decisive:

1. It is the only candidate that delivers source-first live preview (heading sizes, hidden markers, block images, math, code cards, raw toggle) in weeks instead of months. Everything popular below it is a building block, not an engine.
2. The popular crates are not the engine, but they are exactly what the engine's providers need. Keep them outside the engine so a later switch costs nothing:
   - Code highlighting: syntect, or tree-sitter-highlight.
   - Math: ratex-gpui `render_latex`, cached by LaTeX source.
   - Outline, search and export: pulldown-cmark offset iter, or comrak.
3. The vendoring step turns zorite's "one maintainer, 4 months old" risk into a contained one. MIT allows the copy; keep the LICENSE and copyright header. Your crate boundary is the `MarkdownSurface` wrapper: text, set_text, replace_range, cursor, change events, and provider setters.
4. The compile spike decides it. Add `zorite-editor = "0.11"` next to `gpui-kit =0.7.1`, `default-features=false`, and run `cargo tree -d | grep gpui` and `cargo check`. It must show one `gpui-pre`.

**Minimal Typora subset worth shipping in v0** (all already supported by zorite-editor per the earlier parity table):

- Headings with sizes.
- Bold, italic, code and links with dimmed markers, revealed on the caret's line.
- Fenced code blocks with a language label and syntect highlighting.
- Block images (relative paths resolved against the note file).
- `$$…$$` display math and `$…$` inline math as RaTeX images, with raw LaTeX shown under the caret.
- Task checkboxes and list/Enter continuation.
- A whole-document raw/rendered toggle (set or clear the markdown style).

**Defer:** the table grid, mermaid, footnotes, raw-HTML rendering, the ratex structural math editor, and focus/typewriter modes. Typewriter mode can come from `caret_screen_bounds()` in the host scroll view. Focus mode needs engine changes.

**Switch triggers** to path C or D (decide before promising a stable file-format or plugin API):

- The compile spike fails and a small patch does not fix it.
- CJK/IME composition bugs that cannot be fixed in a vendored copy.
- Notes above about 1 MB, where snapshot undo hurts.
- No upstream release for about 90 days while you need fixes.
- Pile needs multi-cursor, or a rope-backed code editor and prose editor on one engine.

If you do build your own later (path D), prefer ropey 1.6.1 over the 2.0 beta, pulldown-cmark for styling ranges, the Apache-2.0 `gpui-pre-sum-tree` for any display-transform layer, and GPUI's own text system for shaping and painting. Skip parley and cosmic-text.

## 5. Open risks

1. **GPUI version drift.** zorite-editor 0.11.1 depends on `gpui-pre ^0.3`. Zorite itself locks 0.3.2 while pile's kit pins `=0.3.8`. Compatibility with 0.3.8 is unverified. Zorite's own comment says each gpui-pre snapshot is a different Zed sha.
2. **Single maintainer, heavily AI-assisted, 4 months old.** 23 downloads/month for the editor crate; 61★ on the host app. Vendor it.
3. **Per-line scanner semantics.** Setext headings, indented code and multi-line inline spans are unverified. Test against CommonMark spec examples and real notes.
4. **Snapshot undo and `String` buffer.** O(document) per undo group, 256 cap. Markion has the same String-buffer limitation.
5. **Missing in zorite-editor:** multi-cursor, focus mode, typewriter mode, replace UI, whole-file code highlighting, line numbers.
6. **Not measured by me:** parse cost per keystroke for pulldown-cmark on typical notes, cosmic-text and tree-sitter-highlight download counts, and any binary-size delta.
7. **Math integration glue.** The seat/commit protocol for the structural editor is 1-2 days of host code, and async raster sizes change line heights, so a scroll compensator is needed (earlier research).
8. **Ropey 2.0 beta in the tree.** gpui-base pins `=2.0.0-beta.1`. Adding ropey 1.x for your own code puts two ropey versions in the graph. This is valid but adds compile time.
9. **Dependency licensing watch.** RaTeX and zorite crates are MIT. Do not take Zed's rope/text/editor/markdown (GPL), helix-core (MPL-2.0, file-level copyleft), or the AGPL `heic_decoder` that zorite's app bundles. The AGPL decoder is in the app only.