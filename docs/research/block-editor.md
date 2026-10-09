# A Typora-model block editor in GPUI: what exists, what it takes

Research for pile, 2026-10-09. Follows `typora.md` (how Typora works) and corrects parts of `editor-crates.md` and
`awesome-gpui.md` (2026-10-08), which missed the projects in §1. Full reports, with file:line citations:
Paths under `/tmp/blockeditor/` in those reports are shallow clones made for the study (velotype `ed65977`, writ
`0f32b7f`, Cditor `3f4292e`, Gmark `6e687b9`, vellum `4754151`, marktext `2642c83`); they are not kept.

| Report | What |
|---|---|
| [`block-editor/ecosystem.md`](block-editor/ecosystem.md) | Every Rust Typora-style / WYSIWYG markdown editor found, all toolkits; why so few exist (with sources) |
| [`block-editor/toolkits.md`](block-editor/toolkits.md), [`engines.md`](block-editor/engines.md) | Non-GPUI survey (~50 projects); Rust text-engine capabilities and a quote bank on the blockers |
| [`block-editor/gpui.md`](block-editor/gpui.md) | What gpui-pre 0.3.8 gives a custom editor (with an experiment), how zorite / Vellum / velotype are built, a component plan for pile |
| [`block-editor/muya.md`](block-editor/muya.md) | Muya, MarkText's open-source (MIT) Typora-clone engine, as a blueprint: model, reveal rule, input, undo, what the browser did for it |

---

## 1. Is there already one in Rust?

**More than we had found, but nothing mature enough to adopt.**

| Project | What it is | Why not adopt it |
|---|---|---|
| [**velotype**](https://github.com/manyougz/velotype) (591★, Apache-2.0, May 2026, 62k lines) | A real Typora-style **block editor on GPUI**: each block is an entity with its own IME handler, delimiters re-appear when the caret enters a span, selection across blocks, tables, math, mermaid, source mode | Built on `gpui 0.2` (pile is on gpui-pre 0.3.8). Stores inline text as an attribute tree and **re-writes markdown canonically on save** (a test asserts `1)` becomes `1.`, `src/editor/document.rs:2375`), which breaks "the file stays yours". One maintainer, 5 months old |
| [writ](https://github.com/wilfreddenton/writ) (MIT, 31k lines) | Source-is-truth: a rope, a display↔source `SegmentMap` with hidden marker segments, reveal per region the caret touches | **Left GPUI in July 2026** for winit + Vello + Parley; its `GUI-EVAL.md` explains why (gpui wasn't publishable, hand-rolled line breaking). Line-based, not block-based |
| zorite-editor (MIT, 16k), Vellum (no licence, 43k), Cditor, Gmark (GPL), aster, ~10 others started in 2026 | Covered in `editor-crates.md` and the reports | Line-based, unlicensed, GPL, or prototypes |
| Ferrite (egui, 1.8k★) | Click a block to edit it raw; **avoids inline rich editing on purpose** | Not the Typora model |
| iced, Slint, Makepad, Dioxus, GTK projects | Real hide-markers editors exist, all 0–16★ | Prototypes |

**Tried velotype 0.7.2** (built from source, 2026-10-09) on a probe file cut from `deal-ingest/SKILL.md`: a heading,
a paragraph with bold/italic/code/link, the JSON fence and the 16-row field table
([screenshot](block-editor/velotype-probe.png)). It renders the way Typora does: markers hidden, the code block
highlighted (in the proportional font), the table a bordered grid with wrapping cells. On the full file it shows the
frontmatter as an hr plus a setext heading (`auto_apply: true` came out as an H2). Then one edit (` X` typed at the end
of the paragraph) and ⌘S changed **14 lines**, 11 of them lines nobody touched:

| Before | After |
|---|---|
| `\|---\|---\|` | `\| --- \| --- \|` |
| `decision/company_type; … opportunity_type` (plain text in a cell; intraword `_` is not emphasis in CommonMark) | `decision/company*type; … opportunity*type`: rendered as italics and saved with `*`, **changing the text** |
| `person_id`, `deal_formation` (plain text in cells) | `person\\_id`, `deal\\_formation`, double-escaped |
| final newline | dropped |

That is what an attribute-tree model costs on hand-written files, and why pile keeps source as the truth (§5).

Outside Rust, the Typora model ships on a platform text engine: Typora and MarkText/Muya on the browser's
`contenteditable`, Obsidian and Zettlr on CodeMirror 6, FSNotes/Bear on TextKit.

## 2. Why so few

The browser gave Typora and Muya the hard part. Muya's study puts its portable value at **10–15k lines of rules**
(block transforms, key handling, the serialiser); input, IME, selection, layout and hit-testing were all the
browser's, and Muya still spends much of its issue traffic on caret and IME bugs in that borrowed engine
([muya.md §10](block-editor/muya.md)). In Rust, that engine is the part nobody has finished
([ecosystem.md §5](block-editor/ecosystem.md)):

- **IME is a concurrent protocol.** Toolkits expose a hook; the editor owns the rest. Makepad's new rich editor ships
  with "No IME composition"; Gmark patches GPUI for it.
- **Rich layout inside an editor** (several sizes, inline objects, collapsed ranges): Parley's layout can do it, but
  its editor is single-style and its rich editor is an open PR; GPUI's `TextRun` has no font size.
- **Hit-testing through hidden text** needs a display↔source map every project rebuilds.
- **Accessibility**: AccessKit doesn't support rich text yet.
- **Selection across blocks**: no engine has a model for it.
- **Effort and intent**: Linebender calls text editing "massive yak-shaving"; toolkit maintainers keep their editors
  plain on purpose ("avoiding people trying to hack a WYSIWYG editor on top", parley#730); Zed says single-view live
  preview is not on its roadmap.
- **GPUI couldn't be depended on** from crates.io in a stable way until gpui-pre in 2026, which is why every GPUI
  attempt dates from this year.

## 3. What GPUI gives, and what it doesn't

From gpui-pre 0.3.8's source plus a build experiment against pile's vendored kit
([gpui.md §1](block-editor/gpui.md)):

| Need | GPUI | Notes |
|---|---|---|
| Text input + IME | ✅ `EntityInputHandler`, a full mirror of macOS `NSTextInputClient`; `text_input_editable_range` can scope the IME to the active block | UTF-16 ↔ byte mapping is ours (gpui-base spends ~500 lines on it) |
| Paragraph shaping, wrapping, hit-testing | ✅ `shape_text` → `WrappedLine` with `index_for_position` / `position_for_index` | Experiment: mixed fonts in one call, wrapped into 5 rows, CJK + emoji: **0 mismatches** round-tripping every boundary |
| Different sizes per block | ✅ one `shape_text` call per block | **One size per call** (`TextRun` has no size). Fine for Typora's model: a heading is its own block |
| Caret at a wrap point | ❌ no affinity: the first byte of a wrapped row reports the end of the previous row | The editor tracks affinity |
| Variable-height virtual list | ✅ `list()` / `ListState` with splice, remeasure and scroll anchoring | |
| Focus, actions, keymaps, mouse, quads, clipboard, `open_url` | ✅ | |
| Accessibility | ◐ AccessKit hooks exist | Nothing emits text accessibility for a custom editor; ours to write |
| Text model, undo, inline boxes | ❌ | gpui-base has a public `Rope`, `UndoHistory<T>`, `SearchMatcher` and a virtual list we can use |

## 4. What we would build

One `MarkdownEditor` entity over a rope, a list of blocks, one input handler; pile's edit log, writer and saving stay
as they are. Component plan from [gpui.md §3](block-editor/gpui.md):

| # | Component | Lines (est.) | Risk |
|---|---|---|---|
| 1 | Document model: rope + blocks from pulldown-cmark, re-parsed around the edit, stable ids | 900–1,300 | Edge cases (lazy continuation, a fence opened mid-document) |
| 2 | Per-block layout cache (shaped lines, heights, display↔source map) | 500–800 | Stale maps → one-frame caret jumps |
| 3 | Inline renderer with hidden markers; reveal = outermost span touching the caret | 1,200–1,800 | **High**: caret at hidden boundaries, IME inside a span about to hide |
| 4 | Block element: text, selection, caret, quote bars, rules, checkboxes, code card | 900–1,400 | Heights changing as reveal changes |
| 5 | Caret, selection and motion across blocks (graphemes, words, lines, ↑↓ by x, clicks, drag) | 1,300–1,900 | **High** |
| 6 | Input handler + IME | 500–800 | **High**: composition across Enter, candidate window placement |
| 7 | Keys and input rules (Enter, Backspace demotion, Tab, ⌘B/I/K, auto pair, `# `/`- `/`> `) | 500–800 | Low |
| 8 | Undo (Typora's 3 s grouping) | 300–500 | Low |
| 9 | Clipboard | 250–400 | Low |
| 10 | **Tables as a grid of cell editors**, wrapping cells, Tab/Enter/⌘Enter; source verbatim unless restructured | 1,500–2,500 | **High**: the largest single feature |
| 11 | Code blocks: mono, card, highlighting off the UI thread, language label | 700–1,300 | Medium |
| 12 | Virtualisation | 300–600 | Medium |
| 13 | Find | 300–500 | Low |
| 14 | Images and links | 300–500 | Medium |
| 15 | Accessibility | 200–400 | Medium |
| | **Total** | **≈ 9,000–14,500 + tests** | |

For scale: zorite spent 16k lines, Vellum ~26k non-test, velotype ~48k on its editor core, Muya ~18k of core rules
plus the browser. Estimate: **3–5 months** to a Typora-grade subset, consistent with `editor-crates.md` Option D;
components 3, 5, 6 and 10 carry the schedule risk.

What makes it smaller for pile than for the others:
- **We copy proven structure instead of discovering it.** Velotype's per-block IME, delimiter projection,
  cross-block selection and table code are Apache-2.0; zorite's tables and IME are MIT; Muya's behaviour tables and
  its 286 unit-test and 122 end-to-end specs are a ready acceptance list; Typora's numbers are in `typora.md`.
- **pile already has** the markdown role pass (`markdown::marks()`), Enter rules (`on_enter`), byte-faithful saving,
  the edit log and flow-test harness.

## 5. Decisions to make before building

| Decision | Options | Lean |
|---|---|---|
| What is the truth | **Source text** (writ, CM6, Typora's per-block raw text) vs an attribute tree serialised on save (velotype, ProseMirror) | **Source.** pile's edit log and "the file stays yours" both need it; it's also what makes Typora's fidelity possible |
| Who owns input | One editor entity, one IME handler, selection over the whole document (zorite, Cditor) vs one entity per block, each with its own handler (velotype) | **One editor entity**: cross-block selection, undo and the edit log stay in one place. Velotype shows per-block works too |
| Layout | GPUI `shape_text` per block vs Parley shaping painted through GPUI's glyph atlas (Cditor's bridge) | **`shape_text`**: Typora's model never mixes sizes within a block; Parley is the escape hatch for inline math/sup later |
| Virtualisation | GPUI `list()` per block vs one custom element | Spike decides: `list()` gives scroll anchoring free but routes selection painting through per-item bounds |

## 6. Recommendation

**Build it ourselves**, source-is-truth, one editor entity over a block list, with velotype, writ, Muya and Typora as
references. Porting velotype is not shorter: moving it to gpui-pre 0.3.8 and replacing its attribute-tree model with
source-as-truth touches its core assumption everywhere.

Start with a **spike of 1–2 weeks** that proves the four risky parts before committing: paragraphs and headings with
hidden markers revealed at the caret, IME (Chinese and Japanese input), caret and selection across blocks, and one
table with wrapping cells. If the spike holds, the rest is the component list above, with tables and code blocks
first as agreed.
