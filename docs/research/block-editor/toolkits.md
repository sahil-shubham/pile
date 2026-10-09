# Non-GPUI Rust markdown editors — toolkit survey (as of 2026-10-09)

Stars / last push / license from `gh api repos/OWNER/REPO` on 2026-10-09. Classes:
**LP** = true hide-markers live preview (Typora/Obsidian style, caret reveals source);
**CB** = click-to-edit block/line (rendered except active block/line shows raw);
**RT** = rich-text model (markdown only import/export);
**SP** = split/toggle preview; **R** = renderer only; **JS** = editor runs in a webview/JS.

## Headline
Real Typora-style/Obsidian-style hide-markers editors outside GPUI exist, but all are tiny (0–20★) and mostly from 2026:
- **vihu/livemark** (iced): CM6-style, markdown text is the document, markers hidden until the caret touches them. Closest analogue.
- **marctjones/sred** (Slint + egui adapters, cosmic-text raster): Obsidian live preview, markers hidden off the caret line.
- **gnacho/scribe** (GTK4 GtkTextView + tags): decorations over the source buffer. Markers are *shrunk*, not removed; there is a reveal-on-cursor-line option.
- **FastTrackStudios/editor** (Dioxus contenteditable + Rust state; CM6-inspired decorations/hidden markers).
- **sundy-li/DocGenie** (Makepad): hides inline markers in the focused body; `#` shows only on focus.
- TUI: Marqi, edamame, notopod, Kasane markdown-rich (line/block reveal).
None has meaningful adoption. Ferrite (egui, 1831★) is the only popular one, and it is CB + split, not LP.

## Table

| Project | Toolkit | ★ / push / license | Class | Architecture / notes | Cite |
|---|---|---|---|---|---|
| vihu/livemark | iced (master rev pin) | 0 / 2026-10-05 / MIT | **LP** (+source, +side-by-side modes) | Custom iced widget `livemark::widget::Editor`. `Doc { text: String }` is the source of truth. `styled.hidden(selection)` computes the hidden ranges that the caret reveals. Uses pulldown-cmark 0.13 and iced's cosmic-text paragraphs. Tables render as grids until entered. Status 0.3.1, not on crates.io; ported from CM6/SilverBullet | https://github.com/vihu/livemark ; widget/mod.rs L49-63, L552-566: https://github.com/vihu/livemark/blob/main/src/widget/mod.rs#L49-L566 ; doc.rs L101-102: https://github.com/vihu/livemark/blob/main/src/doc.rs#L101-L102 ; Cargo.toml: https://github.com/vihu/livemark/blob/main/Cargo.toml |
| jonidimo/marklea | iced | 0 / 2026-08-25 / MIT | CB/always-rendered single pane | `Document` = `Vec<Block>` with `BlockKind` (src/doc.rs L7-28). Small (3 files). Written by a local LLM per README | https://github.com/jonidimo/marklea/blob/main/src/doc.rs#L7-L28 |
| yuta-yoshida313/opsi-lite | iced 0.14 (tiny-skia) | 0 / 2026-06-10 / MIT | CB (click a line to edit, Obsidian-like) + raw mode | Line-level incremental highlighter; preview.rs + app.rs | https://github.com/yuta-yoshida313/opsi-lite |
| mariinkys/cedilla | libcosmic (iced) | 58 / 2026-10-03 / GPL-3.0 | SP | Editor plus a Frostmark-rendered preview (Frostmark is an iced markdown/HTML renderer) | https://github.com/mariinkys/cedilla |
| wt-314159/iced-down | iced | 0 / 2026-05-24 / none | SP (learning project) | — | https://github.com/wt-314159/iced-down |
| Magnetar-OS/pencil + cosmic-ext-nib | libcosmic | 1 / 2026-10-03 / GPL-3.0; nib 0 / 2026-10-06 / MPL-2.0 | **RT** | Nib = ProseMirror-design document model (schema compiled to a DFA, invertible steps). Markdown/MDC/MDX/HTML are I/O formats, with markdown shortcuts as you type | https://github.com/Magnetar-OS/pencil ; https://github.com/Magnetar-OS/cosmic-ext-nib |
| pop-os/cosmic-edit | libcosmic + cosmic-text `Editor` | 349 / 2026-10-08 / GPL-3.0 | syntax highlight only (no md rendering) [INFERENCE from README; no md features listed] | cosmic-text (2164★, Apache-2.0) supplies the Buffer/Editor | https://github.com/pop-os/cosmic-edit ; https://github.com/pop-os/cosmic-text |
| Mome/cosmic-markdown, ChristopherHardiman/cosmic-notebook | libcosmic | 0 / 2026-06-09 / none; 0 / 2025-11-30 / MPL-2.0 | SP / viewer | — | https://github.com/Mome/cosmic-markdown ; https://github.com/ChristopherHardiman/cosmic-notebook |
| OlaProeis/Ferrite (skip deep dive) | egui 0.34 | 1831 / 2026-10-08 / MIT | CB ("rendered edit session, one-click block switching") + SP + raw | — | https://github.com/OlaProeis/Ferrite |
| lampsitter/egui_commonmark | egui | 180 / 2026-10-08 / Apache-2.0 | R | CommonMark viewer widget | https://github.com/lampsitter/egui_commonmark |
| membrane-io/egui_markdown | egui | 4 / 2026-10-08 / Apache-2.0 | R | Parser plus a renderer that produces one interactive widget | https://github.com/membrane-io/egui_markdown |
| aydiler/md-viewer | egui (vendored egui_commonmark) | 102 / 2026-09-15 / MIT | R | — | https://github.com/aydiler/md-viewer |
| Shalom-Karr/md-viewer, hirodawn/lumen, odysseia06/nanomd, sdrdx4100/markdown-editor | egui | 1 / 0 / 1 / 0★ | SP / toggle (nanomd says "WYSIWYG outside scope") | — | https://github.com/Shalom-Karr/md-viewer ; https://github.com/hirodawn/lumen ; https://github.com/odysseia06/nanomd |
| HellterEnjoy/Lilo | egui | 23 / 2026-09-18 / NOASSERTION | notes widget, plain editor [INFERENCE] | — | https://github.com/HellterEnjoy/Lilo |
| clearclown/lala | egui + ropey | 7 / 2026-01-20 / Apache-2.0 | SP/highlight | Rope-backed | https://github.com/clearclown/lala |
| marctjones/sred | Slint (also egui adapter) | 0 / 2026-06-11 / GPL-3.0 | **LP** (markers hidden off the caret line) | UI-free `sred-core`: block + inline-run AST with MarkSet bitset (model.rs), editing engine, cosmic-text raster. `text()` round-trips byte-for-byte. Also has Typst backend and multicursor | https://github.com/marctjones/sred ; https://github.com/marctjones/sred/blob/main/sred-core/src/model.rs |
| lpmwfx/rich-text-editor | Slint + Skia skparagraph | 0 / 2026-03-24 / NOASSERTION | RT (md storage) | Block/Inline AST in `src/document/` | https://github.com/lpmwfx/rich-text-editor |
| code592/HUI | Slint + Blitz/Skia | 0 / 2026-09-08 / MIT | editor + reader (likely SP) [INFERENCE] | — | https://github.com/code592/HUI |
| 1abdullahr1/rust-slint-markdown-editor | Slint | 0 / 2026-09-04 / none | unknown, no README content | — | https://github.com/1abdullahr1/rust-slint-markdown-editor |
| lockedmutex/rhyolite | Freya (migrating from Tauri+Svelte) | 200 / 2026-04-14 / GPL-3.0 | plain editor, WIP | Freya rewrite is WIP; the old Tauri version lives on the 0.1.10-freeze branch | https://github.com/lockedmutex/rhyolite |
| marc2332/freya (toolkit) | Freya | 3210 / 2026-10-08 / MIT | code-editor component (Rope + syntax); no md LP | `CodeEditorData::new(rope, language)` in README | https://github.com/marc2332/freya |
| sundy-li/DocGenie | Makepad | 0 / 2026-10-07 / Apache-2.0 | **LP-ish**: hides inline markers in the focused body; `#` visible only on focus; table cells edited in place; refuses ambiguous cross-format edits | live_editor.rs (64 KB), edit_projection.rs, styled_input.rs (168 KB) | https://github.com/sundy-li/DocGenie ; https://github.com/sundy-li/DocGenie/blob/main/apps/desktop/src/edit_projection.rs |
| Project-Robius-China/streaming-markdown-kit | Makepad 2.0 | 1 / 2026-04-26 / Apache-2.0 | R (streaming) | — | https://github.com/Project-Robius-China/streaming-markdown-kit |
| Third-Thing/lazy-markdown | Floem | 0 / 2026-06-27 / BlueOak-1.0.0 | highlight + static preview window (rejects live preview on purpose) | tree-sitter | https://github.com/Third-Thing/lazy-markdown |
| FastTrackStudios/editor | Dioxus (contenteditable; webview or Blitz [INFERENCE]) | 0 / 2026-09-29 / Apache-2.0 | **LP** (CM6-style: styling and hidden markers as decorations) | Rust-owned state in `editor-state` crate: change/decoration/history plus a 270 KB markdown.rs. Content is block-sized | https://github.com/FastTrackStudios/editor ; https://github.com/FastTrackStudios/editor/blob/main/crates/editor-state/src/decoration.rs |
| danielkov/dioxus-editor | Dioxus contenteditable | 1 / 2026-08-02 / Apache-2.0 | RT (md shortcuts, md I/O) | Transaction-based block model | https://github.com/danielkov/dioxus-editor |
| freedomtowin/unified-markdown-editor-dioxus | Dioxus (webview + JS DOM) | 13 / 2025-08-12 / MIT | simulated WYSIWYG, rows/cells | Rust state ↔ JS DOM manipulation | https://github.com/freedomtowin/unified-markdown-editor-dioxus |
| MageGojo/mdedit | Dioxus 0.7 (webview) | 0 / 2026-05-13 / none | JS/webview | — | https://github.com/MageGojo/mdedit |
| gnacho/scribe | GTK4 + GtkSourceView5 + libadwaita | 16 / 2026-09-19 / AGPL-3.0 | **LP-ish**: one GtkTextView; pulldown-cmark spans become GtkTextTags. The replaced mark is *shrunk*, not hidden; option to show / hide / reveal on cursor line | src/markdown_render.rs (79 KB) | https://github.com/gnacho/scribe ; https://github.com/gnacho/scribe/blob/master/src/markdown_render.rs |
| mmMike/marko-editor | GTK4 | 68 / 2021-09-25 / GPL-3.0 | RT ("WYSIWYG", md + CriticMarkup storage), dormant | — | https://github.com/mmMike/marko-editor |
| alexispurslane/scribedown | GTK (GNOME) | 10 / 2022-02-13 / none | inline styling; "hide formatting except adjacent to cursor" is an **unchecked TODO**; dormant | — | https://github.com/alexispurslane/scribedown |
| GTK4 split/highlight apps: MadMartian/Scribobulate, carterprince/hematite, sachesi/blink, neaaar/gtk-markdown, H4RL33/igneous, stroblme/accent (15★, webkit preview) | GTK4 | 0–15★ | SP/highlight | — | https://github.com/H4RL33/igneous ; https://github.com/stroblme/accent |
| ilia-iliev/blogawrite | Qt Quick via Rust (QML) | 0 / 2026-09-08 / MIT | **CB** (block with cursor is raw; others rendered) | blocks.rs/parse.rs in Rust; ActiveBlock.qml / Block.qml = per-block QML items | https://github.com/ilia-iliev/blogawrite ; https://github.com/ilia-iliev/blogawrite/blob/main/qml/ActiveBlock.qml |
| otonm/markite | cxx-qt + Kirigami | 0 / 2026-10-08 / MIT | SP (live preview pane) | `core/` plain Rust with block splitting | https://github.com/otonm/markite |
| i-Naji/Marqi | TUI | 6 / 2026-10-06 / MIT | **CB/LP** ("only the content under cursor becomes editable") | block_index.rs, line_index.rs, buffer.rs | https://github.com/i-Naji/Marqi |
| mijowi/edamame | TUI | 4 / 2026-10-09 / Apache-2.0 | CB per **line** (cursor line raw) | — | https://github.com/mijowi/edamame |
| Yuvraj-cyborg/notopod | TUI | 5 / 2026-09-25 / MIT | CB per **block** | — | https://github.com/Yuvraj-cyborg/notopod |
| Yus314/markdown-rich | Kasane editor plugin | 0 / 2026-05-18 / Apache-2.0 | **LP** per row (markers hide; cursor row shows raw) | — | https://github.com/Yus314/markdown-rich |
| kloki/hoodrich | ratatui renderer | 0 / 2026-10-07 / MIT | R (concealed/raw modes) | — | https://github.com/kloki/hoodrich |
| other TUI: PPRAMANIK62/mdt (9★), andrenaP/midetor (8★), leandronsp/devtui, termide (172★) | TUI | — | SP / vim-like | — | https://github.com/andrenaP/midetor |
| cedar12/vdmark | Tauri + Vditor (JS) | 8 / 2023-04-28 / MIT | JS (Vditor wysiwyg/IR/SV) | Editor is JS | https://github.com/cedar12/vdmark |
| kuku-mom/kuku | Tauri + SolidJS | 227 / 2026-09-06 / MIT | JS | — | https://github.com/kuku-mom/kuku |
| opensourcecheemsburgers/ubiquity | Tauri (Yew/wasm [INFERENCE]) | 299 / 2023-08-01 / none | SP | — | https://github.com/opensourcecheemsburgers/ubiquity |
| Silverfell/BoltPage | Tauri | 4 / 2026-09-21 / MIT | SP/viewer (JS frontend) | — | https://github.com/Silverfell/BoltPage |
| huytd/mdterm | Tauri + Leptos (wasm) | 1 / 2026-10-04 / none | WYSIWYG/split in webview | Rust compiled to wasm, running in the DOM | https://github.com/huytd/mdterm |
| kyomi-ai/kode, juanma-dev/taino-edit | Leptos (+Dioxus adapter for taino) | 4★; 15★ | RT, contenteditable/DOM bridge | Tree doc model (`kode-doc`), ProseMirror-like (taino) | https://github.com/kyomi-ai/kode ; https://github.com/juanma-dev/taino-edit |
| matrix-org/matrix-rich-text-editor | Rust core + wasm/FFI platform UIs | 98 / 2024-09-27 / Apache-2.0 | RT (md/HTML out) | — | https://github.com/matrix-org/matrix-rich-text-editor |
| tcr/edit-text | web (Rust+wasm) | 244 / 2019-02-25 / MIT | RT collaborative; dead | — | https://github.com/tcr/edit-text |

## Per-toolkit notes
- **egui**: renderers (egui_commonmark, egui_markdown) and Ferrite's click-to-edit-block. No hide-markers LP found, apart from sred's egui adapter (`sred-egui/src/lib.rs`, https://github.com/marctjones/sred/tree/main/sred-egui).
- **iced / libcosmic**: livemark is the best non-GPUI reference: a single custom widget over a `String` source, with hidden ranges computed from the selection. cosmic-edit offers no markdown rendering. Pencil/Nib is a ProseMirror-style RT engine, not source-offset.
- **floem/lapce**: none found beyond lazy-markdown (static preview). Queries: "markdown floem", "markdown editor floem". [INFERENCE] Lapce itself has no md live preview.
- **makepad**: DocGenie (rendered editing, markers hidden). Robrix is a Matrix client; no markdown editor found in its README.
- **xilem/masonry**: **none found**. Queries: "markdown xilem", "markdown masonry" (GitHub repo search).
- **slint**: sred (LP), lpmwfx/rich-text-editor (RT), HUI.
- **freya**: rhyolite (WIP plain editor). Freya ships a Rope code editor. No LP found (queries "markdown freya", "markdown editor freya").
- **dioxus/blitz**: FastTrackStudios/editor (LP, CM6 design, contenteditable), dioxus-editor (RT). No Blitz-native contenteditable markdown editor found (query "blitz markdown").
- **Tauri**: every editor found runs in JS/webview (Vditor, SolidJS, Leptos/wasm). None has a Rust-native editor core.
- **GTK4-rs**: scribe (shrink/reveal decorations, closest), marko-editor (RT, dead), scribedown (LP planned, dead), plus many SP apps.
- **Qt**: blogawrite (CB per block, QML), markite (SP).
- **TUI**: Marqi, edamame, notopod, markdown-rich (Kasane) all do cursor-line/block reveal.
- **crates.io**: keyword `wysiwyg` has 20 crates (zorite-editor, kode-*, taino-edit-*, rutle, typebar (TUI md WYSIWYG), edita, leptos-tiptap, mathtex). The `markdown-editor` keyword endpoint returned 404 / no keyword. https://crates.io/keywords/wysiwyg

Queries tried: GitHub repo search ("markdown editor language:rust egui/iced/freya/slint/gtk4/makepad/xilem/dioxus/floem/tauri/tui/qt", "wysiwyg markdown language:rust", "typora rust", "live preview markdown editor language:rust", "rich text editor language:rust", "markdown conceal language:rust", "cosmic markdown editor", "blitz markdown", "markdown masonry"); crates.io keywords wysiwyg / markdown-editor. Reddit, HN and TWiR were **not** searched.
