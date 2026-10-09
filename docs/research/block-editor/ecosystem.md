# Typora-model editors in Rust: what exists, what the engines can do, and why there are so few

Research for pile, 2026-10-09. Star counts, push dates and licences come from `api.github.com/repos/…` on 2026-10-09. Code citations point at shallow clones in `/tmp/blockeditor/<repo>` at these commits: velotype `ed65977`, writ `0f32b7f`, Cditor `3f4292e`, Gmark `6e687b9`. I give the GitHub URL as well. `[INFERENCE]` marks my own reading.

Two longer working files sit next to this one:
- [`toolkits.md`](toolkits.md): every non-GPUI project found, about 50 rows.
- [`engines.md`](engines.md): a capability table for each engine, plus about 40 direct quotes on the blockers.

This report summarises both and adds the GPUI projects that our docs had missed.

---

## 0. Answer

**We did not look hard enough. There is a serious open-source Typora-style editor on GPUI.**

**[manyougz/velotype](https://github.com/manyougz/velotype)**
- 591★, Apache-2.0, first public commit 2026-05-09, last push 2026-09-15, version 0.7.2.
- It is a block-model WYSIWYG markdown editor on `gpui 0.2`. Inline markers are projected back in when the caret enters a span.
- It has per-block IME, selection across blocks, table editing, math, mermaid and a source mode.
- It is about 62k lines of Rust, 6.5k of them tests.
- It has already started a small lineage:
  - an embeddable fork, [yuWorm/gpui-markdeditor](https://github.com/yuWorm/gpui-markdeditor);
  - [Gmark](https://github.com/kongweiguang/Gmark), whose README says it "referenced part of Velotype's implementation" (README:225);
  - Cditor's first version, which was "a simplified version of velotype's history.rs/events.rs" (`Cditor/doc/archive/migrations/富文本编辑器架构迁移方案.md:1646,2659`).

**[wilfreddenton/writ](https://github.com/wilfreddenton/writ)**
- MIT, 9★, 597 commits since 2025-12-19, last push 2026-09-28.
- It is a Typora-style hide-markers editor, published on crates.io as a "Typora-style markdown editor component for GPUI".
- **In July 2026 it left GPUI for winit + wgpu + Vello + Parley** and wrote down why: `GUI-EVAL.md` and `MIGRATION-PLAN.md`, commit `42ea311`.

**None of them is mature enough to adopt wholesale for pile:**
- Velotype re-serialises canonical markdown. That breaks Typora's "the file stays yours" property.
- Velotype is on `gpui 0.2`, while pile is on gpui-pre 0.3.8.
- Everything else is GPL, tiny, or not on GPUI.

**Outside GPUI**, the only popular project is Ferrite (egui, 1,831★). It deliberately avoids inline rich-text editing and switches a whole block to raw markdown on click. True hide-markers editors exist on iced, Slint, Makepad, Dioxus and GTK, but all have 0–16★.

**Why it is scarce.** The Rust text stack is unfinished at exactly the layer Typora needs:
- IME;
- per-span sizes and inline boxes inside an editor (not just inside a layout);
- hit-testing through hidden or collapsed text;
- rich-text accessibility;
- one selection model across many blocks.

Toolkit maintainers keep their editors plain on purpose, for example "avoiding people trying to hack a WYSIWG editor on top" ([parley#730](https://github.com/linebender/parley/pull/730#pullrequestreview-4861442847)). Every project that gets close ends up owning a 30–200k-line editor kernel. The evidence is in §5.

**Top 3 references for pile:**
1. **Velotype**, for the GPUI block mechanics.
2. **writ**, for the source-is-truth model: hidden-marker segment map and caret as a byte offset.
3. **Cditor's design docs**, for the GPUI kernel and Parley→GPUI glyph bridge. Read the ideas only; the code is GPL.

Details are in §7.

---

## 1. GPUI projects that our docs missed

Our docs already cover zorite, Markion, Vellum, Moeka, gpui-base and Zed (docs/research/editor-crates.md:16). The table below lists the new ones.

| Project | ★ / created / last push / licence | Model | Size | What matters for pile |
|---|---|---|---|---|
| [manyougz/velotype](https://github.com/manyougz/velotype) | 591 / 2026-05-09 / 2026-09-15 / Apache-2.0 (LICENSE-APACHE; GitHub API says "Other") | **Block model.** Each block is a GPUI `Entity<Block>` implementing `EntityInputHandler` (`src/components/block/input.rs:116,180,205`). Inline text is an *attribute tree*: "Markdown markers are parsed at the I/O boundary and regenerated on save" (`src/components/markdown/inline.rs:1-6`). An "inline projection engine for editable Markdown delimiters" re-shows `**`, `` ` ``, links and similar when the caret enters (`src/components/block/runtime/projection.rs:1-44`). There is an editor-level `CrossBlockSelection` (`src/editor/selection.rs:1-25`), plus `raw_fallback` for structures it cannot model (`src/components/block/state.rs:478-494`). | 62,206 lines in src. block 14.8k, markdown 9.5k, editor 23.5k, tests 6.5k | **Best GPUI reference.** Caveats: `gpui = "0.2"` (Cargo.toml). It serialises *canonical* markdown; a test asserts that `1)` lists are rewritten to `1.` (`src/editor/document.rs:2375`). The author says gpui 0.2 "lacks… IME support and native system menu bars… which have to be implemented manually" ([forum #7](https://users.rust-lang.org/t/velotype-a-native-rust-markdown-editor-built-for-wysiwyg-writing/140046)). Open issues include #101 "show source for the selected text in WYSIWYG mode, like Typora" (not done), #82 Rime IME deletes text, and #107 an asterisk next to Chinese text crashes ([issues](https://github.com/manyougz/velotype/issues)). |
| [yuWorm/gpui-markdeditor](https://github.com/yuWorm/gpui-markdeditor) | 1 / 2026-07-15 / 2026-07-15 / Apache (retained) | Velotype's editor core extracted as a reusable GPUI component. "Switching modes serializes through canonical Markdown… restore the selection by source offsets" (README). | 2 commits | Shows the Velotype core *can* be separated from its app. Dormant after one day. gpui 0.2.2. |
| [wilfreddenton/writ](https://github.com/wilfreddenton/writ) | 9 / 2025-12-19 / 2026-09-28 / MIT | **Source is the truth.** A `ropey 1.6` buffer; each line gets a Parley layout. A `SegmentMap` maps display↔buffer and is "the load-bearing invariant" (`src/segment_map.rs:1-12`); its `Hidden(Range)` entries cover `**` and `# ` (`:17-21`). Reveal is per inline region, `cursor_in(range)` (`src/render.rs:27-32`), and per line for block syntax (`render.rs:107-120`). Inline images are Parley inline boxes. Uses a prefix-sum height cache. | 31,455 lines; 597 commits | The closest match to pile's invariant ("caret kept as a source offset, markers hidden except in the touched span"). It is line-based, not block-based. **Left GPUI on 2026-07-01** for two reasons: (1) crates.io gpui was frozen and needed a git pin, so writ could not be published; (2) a hand-rolled `is_word_char` line breaker (GUI-EVAL.md at `42ea311`). [INFERENCE] gpui-pre fixes (1) for pile. The GPUI-era code can still be read at `42ea311^`. |
| [kongweiguang/Gmark](https://github.com/kongweiguang/Gmark) | 76 / 2026-07-20 / 2026-10-05 / **GPL-3.0-or-later** | Live/Source/Split/Preview views over one document. Block "Live" editing. Vendors gpui 0.2.2 "for a narrow Windows IME lifecycle patch" (Cargo.toml:346-348). **Adds AccessKit itself** (`accesskit =0.24.1`, `accesskit_macos`; Cargo.toml:155,227). | 216k lines in src+crates, excluding vendored gpui. Built in about 2.5 months, with at least one `Co-Authored-By: Claude` commit | Shows the cost of going the whole way: IME patching and a11y bolted onto GPUI. GPL, so ideas only. |
| [JYChen-8866/Cditor](https://github.com/JYChen-8866/Cditor) | 33 / 2026-07-06 / 2026-09-11 / GPL-3.0 + Apache (Zed parts); vendored drafft-ink is AGPL | Notion-style rich text: block marks, not markdown source. **Kernel-owned** document, selection, heights and scroll: "UI is only a projection of the current window" (`doc/large-document-rich-text-architecture.md:3-5`). Designed for 100k blocks. **Parley 0.11 shapes the text and GPUI paints it**: `resolve_font(descriptor)`, then `window.paint_glyph(FontId, GlyphId(parley_id))`, with an exact-raster fallback for TTC, variable, synthetic and colour fonts (`crates/cditor-editor-gpui/src/text/layout_adapter/paint.rs:150-341`; design in `doc/parley-text-layout-migration.md`). | 268k lines | **Contradicts our editor-crates.md §1.3**, which said Parley inside GPUI is "not sensible". A working bridge exists, at the cost of a font-identity check per run. Not markdown-source, so it is not the Typora model. |
| [kumarUjjawal/aster](https://github.com/kumarUjjawal/aster) | 89 / 2025-12-25 / 2026-03-03 / none | ropey + pulldown-cmark spans, with hidden ranges mapped into segments (`src/ui/editor.rs:30-140`) | 3.7k lines | A small, readable version of writ's idea on GPUI. Dormant. |
| Others, all 0–2★: [iamnbutler/gpui-editor](https://github.com/iamnbutler/gpui-editor) (14★, Apache/MIT, gap-buffer code editor), [realartists-gitmo/gpui-flowtext](https://github.com/realartists-gitmo/gpui-flowtext) (MIT rich-text engine extracted from the "Flowstate" app, early), crabmd, noven, supermd, loomou/markdown-editor-rs, tachyon, yu, moranote, gpui-md | see the gh search in this session | mostly hybrid or "live preview" | — | Evidence that people keep starting GPUI markdown editors (about 10 created in 2026). None is past the prototype stage. |

## 2. Other Rust toolkits (detail and citations in `toolkits.md`)

| Toolkit | Best project | ★ | What it actually does | Architecture |
|---|---|---|---|---|
| egui | [OlaProeis/Ferrite](https://github.com/OlaProeis/Ferrite) (MIT, push 2026-10-08) | 1,831 | **Click-to-edit block plus split view. No inline marker hiding.** Its doc says it uses click-to-edit "instead of trying to edit styled text directly (which would require complex rich text editing)" ([click-to-edit-formatting.md:7](https://github.com/OlaProeis/Ferrite/blob/master/docs/technical/markdown/click-to-edit-formatting.md)). One `RenderedEditSession` per tab, with one active block whose raw text sits in an egui `TextEdit` ([rendered-edit-session.md](https://github.com/OlaProeis/Ferrite/blob/master/docs/technical/markdown/rendered-edit-session.md)). | Its own rope editor for raw mode; HarfRust for advances only, while egui still rasterises (docs/technical/editor/harfrust-text-shaping.md) |
| egui | egui_commonmark | 180 | viewer only | — |
| iced | [vihu/livemark](https://github.com/vihu/livemark) (MIT, created 2026-10-02) | 0 | **True hide-markers live preview.** Hidden ranges are computed from the selection (`src/widget/mod.rs` L552-566) | One custom widget over `Doc { text: String }`. Ported from CodeMirror 6 / SilverBullet ideas. Uses cosmic-text paragraphs |
| libcosmic | cedilla (58★, split view); pencil + cosmic-ext-nib | 1 | pencil/nib is ProseMirror-style rich text, with markdown only as I/O | — |
| Slint (+ egui adapter) | [marctjones/sred](https://github.com/marctjones/sred) (GPL-3.0) | 0 | Live preview with markers hidden away from the caret line; byte-for-byte round-trip | UI-free `sred-core`: block + inline AST, cosmic-text raster |
| Makepad | [sundy-li/DocGenie](https://github.com/sundy-li/DocGenie) | 0 | Hides inline markers in the focused body | `edit_projection.rs`, `styled_input.rs` |
| Dioxus | [FastTrackStudios/editor](https://github.com/FastTrackStudios/editor) | 0 | CM6-style decorations and hidden markers | Browser `contenteditable` as the surface, with Rust-owned state |
| GTK4-rs | [gnacho/scribe](https://github.com/gnacho/scribe) (AGPL) | 16 | One GtkTextView with tags. Markers are *shrunk*, not removed; option to reveal on the cursor line | `src/markdown_render.rs` |
| Qt (Rust) | ilia-iliev/blogawrite | 0 | Click-to-edit block; one QML item per block | — |
| xilem/masonry, floem/lapce, freya, Blitz | — | — | **None found.** floem's lazy-markdown rejects live preview on purpose. freya's rhyolite rewrite is unfinished. | Queries are listed in toolkits.md |
| Tauri | Lexora (AGPL), glyph, xronocode/mark (a "MarkText successor"), vdmark, kuku (227★) | — | **The editor runs in JS/wasm in every case** | — |
| TUI | Marqi, edamame, notopod, Kasane markdown-rich | ≤6 | Raw text for the cursor's line or block | — |

Discovery channels used:
- GitHub search through `gh`;
- crates.io keyword `wysiwyg` (20 crates);
- users.rust-lang.org (the Velotype thread);
- HN (only unrelated Show HNs, e.g. [Werner](https://news.ycombinator.com/item?id=47899645), a native macOS app that is not Rust).

r/rust and This Week in Rust turned up nothing beyond the projects above. The TWiR search only returned issue drafts.

## 3. Open-source Typora-model references outside Rust (brief)

MarkText/Muya is covered by another agent.

| Project | ★ | Engine | Model |
|---|---|---|---|
| Obsidian Live Preview (closed) | — | CodeMirror 6 [decorations](https://docs.obsidian.md/Plugins/Editor/Decorations) | The source string is the document; decorations hide or replace marks for the active line. [silkdown](https://github.com/magarcia/silkdown) puts the design argument well: ProseMirror editors store an AST, so "the asterisks are consumed and gone… CodeMirror 6 takes the opposite approach: the document **is** the source string, and decorations sit on top of it" (README:23-25). |
| [Zettlr](https://github.com/Zettlr/Zettlr) | 13,745 (GPL-3) | CM6 in Electron | Same decoration model as Obsidian |
| [MarkEdit](https://github.com/MarkEdit-app/MarkEdit) | 5,808 (MIT, Swift) | CM6 inside WKWebView; native chrome | Hiding syntax is an *extension*, not core (README:44) |
| [FSNotes](https://github.com/glushchenko/fsnotes) | 7,522 (MIT, Swift) | Native NSTextView/TextKit | Markdown styled in place over the source text [INFERENCE: I did not verify its hide-syntax behaviour] |
| [ghostwriter](https://github.com/KDE/ghostwriter) | 5,005 (GPL-3, Qt C++) | QTextEdit with highlighting plus an HTML preview pane | Not hide-markers |
| [QOwnNotes](https://github.com/pbek/QOwnNotes) | 5,894 (GPL-2, Qt) | Highlighter; "hide markdown syntax" request [#1662](https://github.com/pbek/QOwnNotes/issues/1662) closed as completed | — |
| Apostrophe (GNOME, Python/GTK) | [GitLab](https://gitlab.gnome.org/World/apostrophe) | GtkSourceView with styling and a preview | — |
| [Folio](https://github.com/toolstack/Folio) | 287 (GPL-3, Vala) | GtkSourceView | — |
| [Vditor](https://github.com/Vanessa219/vditor) | 11,372 (MIT) | "IR" mode = "instant rendering, similar to Typora" | DOM-based. Nearest to Typora's own design |
| [HyperMD](https://github.com/laobubu/HyperMD) | 1,589 (MIT, dead since 2021) | CM5 Typora clone | — |

[INFERENCE] The open-source native Typora-model editors that actually ship (FSNotes, Bear, iA Writer) use the platform text system (TextKit), and the web ones use CM6 or the DOM. Nobody ships it on a from-scratch GPU text stack except the 2026 Rust projects above.

## 4. Rust rich-text engines (full table and citations in `engines.md`)

| Engine | Styles/fonts per line | Variable line height | Inline objects | IME preedit | BiDi | AccessKit | Multi-block |
|---|---|---|---|---|---|---|---|
| parley `Layout` (not editor) | ✅ | ✅ per-span `LineHeight` | ✅ `InlineBox` | — | ✅ | removed from the crate in #716 (2026-09-20) | — |
| parley `PlainEditor` | ❌ "single style applied to the entire text" | ❌ | ❌ | ✅ `set_compose` | ✅ | example only | ❌ one `String` |
| Masonry `TextArea` | ❌ (wraps PlainEditor; "TODO: RichTextInput 👀") | ❌ | ❌ | ✅ | ✅ | ✅ | ❌ |
| cosmic-text `Editor` | ✅ `AttrsList` | ◐ per-span metrics, with bugs | ❌ (#80, open since 2023) | ❌ (#10, open since 2022) | ✅ | ❌ | ◐ |
| iced `text_editor` | ◐ colour + style only | ❌ | ❌ | ✅ | ◐ | ❌ | ❌ |
| floem editor | ✅ | ◐ ("TODO: don't assume there's a constant line height") | phantom text only | ✅ | — | ❌ | ❌ |
| makepad `RichTextEditor` (2026-09-26) | ✅ marks | ✅ | ❌ "No images, tables…" | ❌ "No IME composition" | ✅ | ❌ | ✅ blocks |
| egui `TextEdit` + layouter | ✅ | ✅ | ❌ | ◐ long bug tail | ◐ RTL caret broken (#8576) | ✅ | ❌ |
| xi-editor | discontinued; README points to Lapce | | | | | | |
| **GPUI** (for comparison) | ✅ `TextRun` font, colour, decorations | **❌ no `font_size` in `TextRun`; one size per shaped line** ([zed#64290](https://github.com/zed-industries/zed/discussions/64290)) | ❌ | ✅ `EntityInputHandler` (the reference example has a selection bug: [zed#64389](https://github.com/zed-industries/zed/issues/64389)) | platform | ❌ (Gmark adds AccessKit itself) | ❌ |

Nobody ships a styled, multi-block editor with IME. Parley has the only *layout* layer that covers Typora's needs. Its rich editor exists only as an open PR ([parley#747](https://github.com/linebender/parley/pull/747)) and an issue with "No time estimate yet" ([#525](https://github.com/linebender/parley/issues/525#issuecomment-3799133436)).

[INFERENCE] For pile, GPUI's missing per-run font size matters less in a block model. A heading is its own block with its own size, and the only inline size changes are things like sup/sub and inline math, which can be inline images.

## 5. Why it is scarce: the blockers, with evidence

1. **IME is a concurrent protocol, and GPUI only gives you the hook.**
   - "the input method is a separate process… this protocol is a concurrent editing protocol. Windows solves this with its eight (8!) types of locks" ([lord.io](https://lord.io/text-editing-hates-you-too/)).
   - The xi retrospective names IME concurrency bugs ([raphlinus 2020](https://raphlinus.github.io/xi/2020/06/27/xi-retrospective.html)).
   - Velotype's author had to implement IME by hand on gpui 0.2 (forum #7), and its open IME bugs are #82 and #107.
   - Gmark patches vendored gpui for "a narrow Windows IME lifecycle patch" (Cargo.toml:348).
   - Makepad's new rich editor simply ships with "No IME composition" (rich_text.rs:45-48, see engines.md).
2. **Mixed-run layout inside an editor.**
   - GPUI `TextRun` has no font size (above).
   - A Zed live-preview proposal says: "Header font scaling would be Phase 2 (needs `HighlightStyle` to support `font_size`…)" ([zed#21717](https://github.com/zed-industries/zed/issues/21717#issuecomment-4071921962)).
   - cosmic-text has line-height and inline-box gaps ([#541](https://github.com/pop-os/cosmic-text/issues/541), [#80](https://github.com/pop-os/cosmic-text/issues/80)).
   - Raph Levien: rich layout needs exceed "a reasonable 'attributed string' representation" ([text-layout 2020](https://raphlinus.github.io/text/2020/10/26/text-layout.html)).
3. **Hit-testing through hidden or collapsed text.**
   - Raph: "proper hit testing requires iterating through the text layout to access lower level structures" (same post).
   - egui broke caret math when glyphs stopped matching chars 1:1 ([#8576](https://github.com/emilk/egui/issues/8576)).
   - writ had to replace byte-walking counters that "miscounted multibyte UTF-8" with a segment map (`src/segment_map.rs:8-11`).
4. **Accessibility.**
   - AccessKit: text controls "don't yet support rich text or hypertext" ([README](https://github.com/AccessKit/accesskit/blob/main/README.md)).
   - Parley removed its AccessKit integration ([#716](https://github.com/linebender/parley/pull/716)).
   - Zed: "Due to GPUI being written from the ground up we don't have access to the same a11y features…" ([zed#6576](https://github.com/zed-industries/zed/discussions/6576)).
5. **Selection across blocks has no shared model.**
   - Every engine edits one buffer. iced only got cross-widget selection in 2026-10 ([iced#3497](https://github.com/iced-rs/iced/pull/3497)).
   - Velotype builds its own `CrossBlockSelection` (selection.rs).
   - Cditor concluded that selection, heights and scroll must live in a kernel outside GPUI entities, because "UI cannot hold render entities for 100k blocks; selection/IME/cursor must not be lost to virtualization" (large-document-rich-text-architecture.md, background section).
6. **Effort and funding; maintainers keep editors plain on purpose.**
   - "so much work involved in making a fully functional text input box that it is something of a litmus test" and "it's an uphill battle" ([raphlinus 2022](https://raphlinus.github.io/rust/gui/2022/07/15/next-dozen-guis.html)).
   - "massive yak-shaving: many of us came here because we wanted to build a text editor" ([Linebender 2024](https://linebender.org/blog/xilem-backend-roadmap/)).
   - Funding for Parley's API rework "never materialized" ([egui#5784](https://github.com/emilk/egui/pull/5784#issuecomment-3509273682)).
   - Parley: "avoiding people trying to hack a WYSIWG editor on top" ([#730](https://github.com/linebender/parley/pull/730#pullrequestreview-4861442847)).
   - Zed: single-view live preview is "not… on our nearterm roadmap" ([zed#15066](https://github.com/zed-industries/zed/issues/15066#issuecomment-2941180354)).
7. **GPUI-specific (until 2026): no publishable crate.** writ's evaluation calls gpui "a frozen, effectively unpublishable crate" and says floem and makepad have the same "git pin trap" (GUI-EVAL.md @ `42ea311`). [INFERENCE] The gpui-pre and gpui-kit snapshots remove this for pile. That explains why the GPUI attempts all appear in 2026.
8. **[INFERENCE] The model choice splits the field.** Rich-text engines (makepad, Cditor, pencil/nib, ProseMirror-style) store marks, so there is nothing to reveal. Source-truth editors (writ, livemark, CM6) keep markers but need a display↔source map. Velotype sits in between: it stores attributes, re-projects delimiters on demand, and serialises canonically. That costs lossless round-trip. Typora itself has a block tree in which each leaf block keeps its inline content as raw markdown (docs/research/typora.md:61), and it preserves untouched source on save (typora.md:38-40). That is the hardest combination, and nobody in Rust has shipped it.

## 6. What building it in GPUI costs, measured on Velotype

These numbers are what an existing GPUI implementation actually spent. They are not an estimate.

| Subsystem | Velotype files (lines) |
|---|---|
| Block entity: text element, wrapped-line geometry, hit-testing, caret/selection rects | `components/block/element.rs` (1,642), `render.rs` (3,208), `interactions.rs` (1,842) |
| Inline model + delimiter projection (show markers when the caret enters) | `components/markdown/inline.rs` (4,172), `block/runtime/projection.rs` (1,043), `runtime/mod.rs` (2,271) |
| Per-block IME (`EntityInputHandler`, UTF-16 mapping) | `components/block/input.rs` |
| Document tree, structural edits (Enter/Backspace/Tab), events | `editor/document.rs` (3,980), `events.rs` (4,674), `tree.rs` (864) |
| Cross-block selection, undo | `editor/selection.rs` (1,321), `history.rs` (356) |
| Source↔rendered offset mapping | `editor/source_mapping.rs` (739) |
| Tables, images, HTML, code highlighting | `markdown/table.rs` (1,134), `table_edit.rs` (747), `image.rs` (1,066), `html.rs` (1,348), `code_highlight.rs` (824) |
| Tests | 6,466 (`runtime/tests.rs` alone has IME `replace_and_mark_text_in_range` cases at L2041-2164) |

Velotype's editor core is about 48k lines (block, markdown and editor directories). Gmark took the same path to 216k lines with a11y and recovery. [INFERENCE] This fits our "Option D, 3-5 months" estimate if pile copies Velotype's structure rather than discovering it.

There is one GPUI-specific design fork to settle early:
- **(a) One `Entity` per block**, as in Velotype. This is simple, and IME stays per block.
- **(b) A kernel with a viewport projection**, as in Cditor. It scales to large documents, and selection and IME survive virtualization.

[INFERENCE] Pile's notes are small, so (a) is enough.

## 7. Verdict and the top 3 references

**Is anything mature enough to adopt?** No.
- Velotype is the only candidate of real size. It would need a gpui 0.2 → gpui-pre 0.3.8 port.
- Its canonical serialiser would have to be replaced to keep files byte-stable. Today it rewrites `1)` to `1.` by design (document.rs:2375). Hand-written files are pile's corpus.
- It is a single-maintainer project, about 5 months old.

**Is there anything worth learning from?** Yes, and we had missed all of it.

1. **Velotype**: <https://github.com/manyougz/velotype>
   - Apache-2.0, so code can be lifted with attribution.
   - Read: `components/block/input.rs` (IME per block on GPUI), `block/runtime/projection.rs` (caret-entered delimiter reveal), `editor/selection.rs` (cross-block selection), `editor/events.rs` (structural keys), `markdown/table.rs` and `table_edit.rs`, and the IME tests.
   - Skip its I/O model.
2. **writ**: <https://github.com/wilfreddenton/writ>
   - MIT. The right *invariant* for pile: a ropey source buffer, the `SegmentMap` display↔buffer map with `Hidden`/`Collapsed` segments, reveal per region through `cursor_in`, per-line layout cache and prefix-sum heights.
   - Its GPUI-era implementation is still in history before `42ea311`. Its `GUI-EVAL.md` is a ready-made comparison of 7 toolkits.
3. **Cditor's design docs**: <https://github.com/JYChen-8866/Cditor/tree/main/doc>
   - Read for ideas only, since the code is GPL-3 and AGPL.
   - `large-document-rich-text-architecture.md` covers a kernel that owns selection, IME, heights and scroll.
   - `parley-text-layout-migration.md` and `layout_adapter/paint.rs:150-341` show a working Parley→GPUI glyph-atlas bridge. That reopens per-span sizes and inline boxes inside GPUI, which our editor-crates.md had ruled out.

Honourable mentions:
- **vihu/livemark** (iced, MIT): the smallest clean CM6-style "hidden = f(selection)" widget.
- **silkdown / Obsidian CM6 decorations**: the conceptual model.
- **Ferrite**: a documented example of why an egui project chose click-to-edit over inline rich editing.

## Appendix: scratch material

`/tmp/blockeditor/` contains:
- clones: velotype, writ, aster, Gmark, Cditor, Ferrite (plus vellum, marktext and muya from other agents);
- `toolkits.md`: the full non-GPUI survey with queries;
- `engines.md`: the engine table and quote bank.
