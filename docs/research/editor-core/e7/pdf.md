# E7 export: which engine makes the PDF (D27)

Measured 2026-10-24/25 on the Mac (Apple M4, 10 cores, 24 GB, macOS 27.0.1) and the iOS 27 simulator. Probes live
in `/tmp/e7-pdf` (own `CARGO_TARGET_DIR`s, since deleted). Nothing in the workspace was built or changed. Anything
not observed is marked [INFERENCE]. The HTML side, the editable profiles and the control surface are in `export.md`.
This note picks the engine that turns a page into a PDF.

## 0. Answer

**Keep D27's route: WebKit prints the profile's HTML.** Use `WKWebView.printOperation` on macOS and
`UIPrintPageRenderer` with the web view's print formatter on iOS. Create the view when an export starts and tear it
down when it ends. pile then fixes the PDF in a pass of its own: redraw the pages into a `CGPDFContext`, add the
outline from the export tree's headings, draw the profile's header, footer and page numbers (`export.md` §5), and put
back the links that iOS drops. Accept three gaps:
- a table row can split across pages;
- the table head isn't repeated;
- the PDF isn't tagged.

Why:

1. **It is the only engine in the app that reads the profile's HTML and CSS.** `export.md` makes the profile
   (`~/Pile/export/<name>/style.css` plus templates) the one place where the look is set. WebKit honours `@page` size
   and margins, `@media print`, `break-after` on headings, fonts, colours, code cards, `<mark>` and inline SVG math.
   Each Rust HTML engine misses something this needs (§4.3).
2. **It adds no code.** pile is at 19.0 MB. Every other candidate that lays out pages properly costs 0.1–27 MB (§2).
3. **The cost lasts only while an export runs.** With the view created and torn down per export, it took 0.43–1.25 s
   and peaked at 143–382 MB RSS across WebKit's three processes, then nothing. For diagrams this was too heavy
   because the view would stay alive while you write (`e6/diagrams.md`); an export is a one-off.
   - Inside one session, the print step alone was 31–58 ms (long), 288–307 ms (tables) and 335–388 ms (math), after
     about 70–100 ms to create the view and 150–180 ms to load the page.
4. **It runs on iOS.** In the simulator, `UIPrintPageRenderer` paginated all four pages. It drops link annotations,
   which the post-pass adds back [INFERENCE: the post-pass was measured on macOS only].
5. **The PDF is what you reviewed.** It is the same HTML printed, with the same fonts, subset and embedded.

**Second choice: Typst, from a `print.typ` in the same profile (`export.md` option C), at +27.4 MB.** It made the best
PDF of anything measured:
- tagged, and PDF/UA-1 passed Typst's own validator;
- an outline from headings;
- rows kept whole and the head repeated on every page;
- math as searchable KaTeX text;
- 141–196 ms and at most 155 MB, in-process, on Mac and iOS (iOS built but not run).

Its page control is the strongest of all candidates: running headers through `query`, counters, show rules, and
errors that point to a file and line. The costs:
- size: pile would go from 19 MB to about 46 MB;
- a second template language next to CSS;
- a PDF look that can drift from the HTML.

Take it if tagged PDF, unsplit rows or page-perfect templates matter more than those three costs.

**If Sahil doesn't want WebKit at all, even per export:** pile's own paged layout, drawn into CoreGraphics' PDF context
(+0.12 MB), is the strongest native option. It is the fastest and smallest, uses the same CoreText shaping as the
editor, and gives tags, outline, unsplit rows and a repeated head. But the profile's CSS can't drive it, only the
settings pile exposes, and pile would maintain a second, paged layout engine (§4.2).

## 1. Pages and method

Inputs were copied read-only to `/tmp/e7-pdf/in`:

| Page | What | Source |
|---|---|---|
| `long` | the longest real day page: 16.7 KB, 33 headings, 13 code fences, links | `journal/days/2025-03-22.md` |
| `tables` | 27 table rows, code fences, 13 PNG screenshots (3 MB) | `days/2026-08-23.md` + `days/2026-10-19.work.md`, concatenated |
| `math` | 228 formulas, one per paragraph | `crates/pile-editor/tests/fixtures/math.md` |
| `features` | for fidelity only: marks, coloured `<mark>`, tasks, quote, aligned table, inline and display math, an image | `fixtures/sample.md` + 4 lines |

- **The HTML:** every HTML-based engine prints one export, written for this probe as D27 describes it
  (`/tmp/e7-pdf/rs/common/src/html.rs`):
  - pulldown-cmark's writer with pile's extensions;
  - pile's syntect classes and code colours;
  - RaTeX math as inline SVG with glyphs as paths;
  - images as `data:` URLs;
  - a stylesheet from `EditorStyle` with `@page { size: A4; margin: 18mm 16mm }`.

  `export.md` replaces this writer with one built on pile-markdown's own parse; the engines don't care which.
- **Non-HTML engines:** each converts pulldown-cmark events itself, with the same style constants, syntect classes,
  RaTeX layout and image loader.
- **Size:** stripped release binary with pile's profile (`lto = "fat"`, `codegen-units = 1`, `panic = "unwind"`,
  `strip`), minus a baseline built the same way. The baseline does what pile already does: parse, syntect, RaTeX,
  image decode. It is 4.69 MB on macOS and 4.82 MB on iOS. Every probe also runs the baseline's work, so fat LTO
  can't drop shared code and flatter the delta.
- **Time and memory:** `bench.py` ran 1 warm-up plus 3 runs per page, one candidate at a time. The figure is the wall
  time of the whole job, Markdown in to PDF out. HTML engines include the separate HTML step (10–45 ms). Memory is
  the peak RSS of the job's process tree plus any WebKit XPC processes, sampled every 5 ms.
  - Other agents were building in parallel. Load average was 8–12 during the run used here (a first run at load
    30–45 slowed WebKit 4–10×; discarded). Absolute numbers are pessimistic; the order held.
- **PDF checks:** PyMuPDF (`pdfcheck.py`) for page count, fonts (embedded and subset), text, search hits, outline
  entries, URI links, `StructTreeRoot` (tagged) and images. Every PNG below was also looked at.

## 2. Comparison

Time and memory are p50 for long / tables / math. "Search" means probe words found in long, for example "Pipeline
Efficiency", which only matches if the "ffi" ligature extracts as three letters.

| Engine | + size macOS / iOS | Time p50 (ms) | Peak RSS (MB) | Tables: rows whole / head repeats | Tags | Outline | Links | Math in PDF | Search in long | iOS | Control (§5) |
|---|---|---|---|---|---|---|---|---|---|---|---|
| **WKWebView print** (D27) | **0 / 0** | 579 / 1108 / 1115 | 143 / 382 / 215 (3 processes) | **no / no** | no | no (post-pass) | yes (iOS: **no**) | SVG paths, not text | 1/2 (ligature) | yes (sim) | profile CSS; no `@page` margin boxes |
| **Typst 0.15.1** | **+27.40 / +27.21 MB** | 141 / 196 / 157 | 49 / 155 / 63 | yes / yes | **yes, PDF/UA-1 ok** | 30 / 22 | yes | KaTeX text, searchable | 2/2 | builds; not run | `.typ` template: everything |
| pile layout + **CGPDFContext** | +0.12 / +0.12 MB | 147 / 398 / 107 | 40 / 96 / 22 | yes / yes | yes (per page, weaker) | 30 / 22 | yes | KaTeX text, searchable | 1/2 (CG maps "ffi" to U+FB03) | builds; not run | settings file only |
| pile layout + **krilla 0.8** | +1.94 / +1.93 MB | 130 / 356 / 88 | 39 / 96 / 18 | yes / yes | **yes, full tree + artifacts** | 30 / 22 | yes | KaTeX text, searchable | 2/2 | builds; not run | settings file only |
| pile layout + Skia PDF (writer only) | +2.74 / +2.70 MB | not run | not run | (layout as above) | [docs: yes] | [docs: yes] | [docs: yes] | — | — | builds | settings file only |
| **TextKit 1 → CGPDFContext** | +0.10 / +0.08 MB (objc2) | 271 / 676 / 832 | 69 / 115 / 122 | yes (own pass) / no | yes | 30 / 22 | yes | SVG via NSImage (mac) or own paths (iOS), not text | 2/2 (ligatures off) | **ran in sim** | `style.json` knobs |
| Core Text framesetter → CGPDFContext | same | 218 / 467 / 990 | 68 / 114 / 73 | **no tables** | yes | yes | yes | paths | 2/2 | ran in sim | knobs |
| Blitz 0.3β + pdfrum | +10.59 / not built | 146 / 408 / 449 | 51 / 200 / 82 | probe's own breaker | no | no | no | SVG | 1/2 | [INFERENCE] | profile CSS (no paged CSS) |
| sghtmltopdf 0.6.1 | +6.54 / not built | 128 / 258 / 314 | 42 / 132 / 57 | yes / no | no | no ("not supported") | yes | SVG | 2/2 | [INFERENCE] | profile CSS, `@page` via args |
| fulgur 0.40 (Blitz + krilla) | +10.84 / not built | 101 / 173 / 292 | 69 / 117 / 65 | yes / ? | yes | yes | yes | SVG | 1/2 | [INFERENCE] | CSS + GCPM margin boxes; **lost 6 of 13 images**, ignores `@media print` |
| Chrome headless (if installed) | n/a (204 MB app) | 312 / 723 / 601 | 386 / 494 / 419 | yes / yes | **yes** | 30 / 22 | yes | SVG | 2/2 | **no** | profile CSS incl. margin boxes |
| WeasyPrint 70 (if installed) | n/a (Python + Pango) | 1061 / 1872 / 2941 | 119 / 205 / 149 | yes / yes | **yes, PDF/UA** | 30 / 22 | yes | SVG | 2/2 | no | profile CSS incl. margin boxes |
| pandoc 3.12 + XeLaTeX (if installed) | n/a (TeX Live) | 2098 / 6989 / 1820 | 483 / 474 / 330 | yes / LaTeX's | no | 30 / 20 | yes | TeX, searchable | 1/2 | no | LaTeX template; not pile's look |

Each engine's own probes are in §4. Every PDF above embeds and subsets its fonts. Page counts for long / tables /
math: WebKit 14 / 17 / 9, Typst 13 / 17 / 11, pile layout 13 / 18 / 11, TextKit 13 / 17 / 11, Chrome 13 / 21 / 9.

## 3. What they look like

`features.md`, page 1. All but pandoc and the generators are close to pile's look.
- Typst and pile's layout paint the paper colour (`#FBFAF7`). The print CSS leaves WebKit, Chrome and sghtmltopdf
  on white.
- TextKit and sghtmltopdf stretch tables to the full width.
- Blitz drops the task-list markers' alignment.

![features.md page 1 in eight engines](pdf/features.png)

`tables.md`, page 2:
- **WKWebView** cuts row 10 ("Skill mining") at the page foot and continues it on page 3 without the head.
  `break-inside: avoid` and `page-break-inside: avoid` on `tr`/`td` changed nothing, and `thead` isn't repeated.
- Typst and pile's layout keep rows whole and repeat the head.

![tables.md page 2](pdf/tables.png)

`math.md`, page 1. All four draw RaTeX's layout, so the formulas match the editor.
- **Searchable:** only Typst and pile's own layout write the glyphs as text in the KaTeX fonts. HTML engines get
  paths from the SVG.
- **Size:** the PDF is 185–234 KB with text and 2.2–2.4 MB with paths.

![math.md page 1](pdf/math.png)

Control. Same HTML with `@page { @top-left {…} @bottom-center { content: "Page " counter(page) " of "
counter(pages) } }`:
- **WKWebView:** ignored.
- **Chrome:** drew both, and so did WeasyPrint.
- **Typst:** a 40-line user template (Letter, running header with the current section, "n / total").
- **pile's layout:** a 6-line settings file (A5, header, "n / total", H2 starts a page).

![page setup from files](pdf/control.png)

## 4. Every candidate, judged

### 4.1 WebKit (the plan)

- **macOS, `WKWebView.printOperation(with:)` + `runModal(for:)`, saving to a URL:**
  - Paginated A4 with the CSS `@page` margins and fonts subset.
  - Links are kept; there is no outline and no tags.
  - The CSS `@page` margin boxes are ignored. AppKit's own header and footer can only be switched on or off.
- **Gotchas:**
  - Await `img.decode()` before printing, or images print blank (the first probe lost the screenshot).
  - An offscreen view counts as hidden, so timers are throttled. `inactiveSchedulingPolicy = .none` didn't make
    `requestAnimationFrame` fire.
  - `createPDF` gives one tall unpaginated page (fine for "PDF of the screen", not for printing).
- **iOS, `UIPrintPageRenderer` + `viewPrintFormatter()` into `UIGraphicsPDFRenderer`:**
  - In the simulator: 17 / 21 / 9 pages, rows split as on the Mac, **no link annotations**, not tagged.
  - The first page load in a fresh simulator process took 1.45 s; later pages 10–150 ms. Printing took 28–384 ms.
- **Ligatures:** WebKit writes "ffi" as U+FB03, so "Efficiency" isn't found by PyMuPDF. Fix in the print CSS with
  `font-variant-ligatures: no-common-ligatures` [INFERENCE: not tried here; TextKit's equivalent fixed it].
- **Paged.js 0.4.3** (MIT, last release July 2023) is a JS polyfill that adds margin boxes and break rules.
  - **Didn't work:** it never started in the offscreen view, with 0 pages after 30 s and `requestAnimationFrame` never
    firing, not even on a 3-line page.
  - **Verdict:** stale and fragile. Not worth more time.
- **Post-pass** (AppKitProbe, `notes/appkit.md`): redraw each printed page into a `CGPDFContext` (`drawPDFPage`, text
  stays text), copy its link annotations and call `CGPDFContextSetOutline`. It took 49–1510 ms. Adding an outline
  with PDFKit (`outlineRoot` + `write`) wrote no `/Outlines` in three variants on macOS 27.0.1. That pass is also
  where header, footer and page numbers go.
- **Verdict:** recommended, with the post-pass and the three gaps accepted (§0).

### 4.2 Pile lays the pages out itself

- **The probe** (`notes/native.md`): a 1,487-line paged layout over CoreText line breaking with pile's style.
  - Cards are split across pages and margins collapse as in CSS.
  - CSS-style auto column widths.
  - Headings stay with what follows.
  - Rows are never split and the head repeats.
  - RaTeX display lists are drawn as KaTeX text.
- **Painters** (about 250 lines each), all drawing that one layout:
  - **CGPDFContext** (+0.12 MB):
    - CoreGraphics subsets the fonts.
    - Links come from `CGPDFContextSetURLForRect` and the outline from `CGPDFContextSetOutline`.
    - Tags come from `CGPDFContextBeginTag`. They are per page (no artifacts, marked content all `/P`), so a weaker
      tree.
    - Text extraction reads "ffi" as U+FB03.
  - **krilla 0.8.2** (MIT/Apache-2.0, Typst's PDF writer, active, +1.94 MB):
    - one structure tree with artifacts, which is the best tagging here;
    - ActualText-clean text extraction;
    - needs font bytes, which pile rebuilds from `CTFontCopyTable` (works for the `.ttc` system fonts on macOS).
  - **pdf-writer + subsetter** alone: +0.73 MB, but pile would write the tagging and image code itself.
  - **printpdf 0.12.8** as a writer: +1.90 MB. Without `text_layout` it silently embeds whole fonts (a 1.34 MB
    `features.pdf`).
  - **Skia's PDF backend** (skia-safe 0.153.3): +2.74 MB macOS, +2.70 MB iOS, from a prebuilt binary downloaded at
    build time.
    - **Size-only probe:** it was built only to measure size, not run for this table.
    - **Tags and outline:** Skia's PDF backend can write a structure tree and outline (it is what Chrome uses)
      [INFERENCE from Skia's API].
    - **Verdict:** no reason to prefer it over krilla.
- **iOS:** everything builds for `aarch64-apple-ios` and uses only CoreText and CoreGraphics. Not run [INFERENCE].
- **Verdict:**
  - **For:** it is the best PDF per byte, and it matches pile's look most closely (same CoreText shaping as the
    editor).
  - **Against:** it is a second, paged layout of every Markdown feature. pile's `layout.rs` is an editor layout
    (conceal maps, caret geometry, scrolling grids) and doesn't paginate.
  - **Control:** only through settings pile chooses to expose, not the profile's CSS.
  - **Rank:** third, or first if WebKit is ruled out and the 27 MB of Typst is too much.

### 4.3 Rust HTML/CSS engines (would read the profile's CSS)

`notes/engines.md` judged 17 by building them and about 20 more from their source and docs. iOS sizes weren't
measured (builds stopped at wrap-up) except genpdf.

- **Blitz + pdfrum-anyrender** (MIT/Apache-2.0, +10.6 MB):
  - **Look:** the closest to WebKit (pile's fonts, code colours, both marks, vector math, paper).
  - **Gaps:** Blitz doesn't paginate (the probe's 90-line breaker leaves slivers), and there are no links, outline
    or tags.
  - **Risk:** pinned to blitz 0.3.0-beta.2 because pdfrum needs the older anyrender, and pdfrum is a 6-week-old
    crate with one author.
  - **Verdict:** not yet.
- **sghtmltopdf** 0.6.1 (MIT, +6.5 MB, three months old):
  - **Works:** paginates, links, unsplit rows.
  - **Missing:** outline ("PDF outlines are not supported"), tags, paper colour. Tables are stretched.
  - **Verdict:** promising, too young.
- **fulgur** 0.40 (Blitz + krilla, +10.8 MB):
  - **Works:** the only Rust engine with paged media: GCPM margin boxes, tags, outline.
  - **Broken:** it lost 6 of 13 screenshots inside list items and ignores `@media print`, `<mark>` backgrounds and
    `data:` URLs.
  - **Verdict:** re-check in 6 months.
- **plutobook** (C++, MPL-2.0):
  - **Works:** WebKit-quality output with tags.
  - **Against:** no Rust bindings, about 46 MB of C/C++ libraries (33 MB of ICU data), and a C/C++ cross-build for
    iOS.
  - **Verdict:** no.
- **Rejected:**
  - **printpdf `html`:** duplicated text and math as black boxes.
  - **ironpress:** drops inline-block SVG; math came out as 7 empty pages.
  - **fullbleed:** wrong font faces, no italics.
  - **spindrift:** +33.6 MB, repo 404.
  - **liepress, jhtmltopdf, turbo-html2pdf, sole, html_pdf, pdfboss, pdfrs:** major gaps.
  - **hyper-render:** one page only.
  - **wkhtmltopdf bindings:** archived.
  - **Headless-Chrome wrappers:** need Chrome, so no iOS.

### 4.4 Generators with their own Markdown and layout

- **markdown2pdf** 1.6.2 (+4.9 MB):
  - **Good:** outline, links, a TOML style file.
  - **Bad:** no code colours, `<mark style>` printed as text, its own partial TeX engine, untagged.
- **genpdf** 0.2.0 (last release 2021):
  - +3.5 MB on macOS, +3.4 MB on iOS.
  - Embeds whole fonts (4.7–6.7 MB PDFs).
  - No backgrounds, links or outline.
- **Verdict:** both no.

### 4.5 Apple's text system without WebKit

`notes/appkit.md`. pile builds an `NSAttributedString` from its own parse via objc2 (+0.10 MB macOS, +0.08 MB iOS).
TextKit 1 then lays it out, one container per A4 page, and draws it into a `CGPDFContext` with tags, outline and
links.

- **Works on both platforms:** in the iOS 27 simulator too, with `NSTextTable` public in UIKit from iOS 27.
- **Against:**
  - TextKit 1 is the legacy stack. It hung with no error on three consecutive width-less text blocks, and on an image
    92 % of a page tall.
  - Table widths are AppKit's (full width).
  - Math is paths (not searchable). It only draws if RaTeX's `rgba()` fills are rewritten, because CoreSVG ignores
    them.
- **The rest:**
  - `NSPrintOperation`: same text, no tags, no outline.
  - Core Text's framesetter: no tables.
  - `UIPrintPageRenderer`: blank formulas, no tags.
  - `NSAttributedString(html:)`: loads WebKit anyway.
  - Foundation's Markdown parser: no marks, math, tasks or colours.
- **Verdict:** a WebKit-free route at no size cost, but it is also a second layout (Apple's), less faithful than
  pile's own, and with hang hazards. Behind 4.2.

### 4.6 External tools, if installed (never the default; never on iOS)

- **Chrome headless shell** 156: the best HTML printer.
  - Tagged, outline from headings (`--generate-pdf-document-outline`), margin boxes, rows whole, head repeated.
  - 0.3–0.7 s, 390–490 MB.
  - It shrank `tables` to fit the widest content, so it has more pages at a smaller scale.
  - A reasonable "Print with Chrome" option when `Google Chrome.app` is present [proposal].
- **WeasyPrint** 70 (BSD, Python + Pango): full paged media and PDF/UA, 1–3 s.
- **pandoc + XeLaTeX:**
  - LaTeX's look, not pile's.
  - BasicTeX lacked `soul.sty` (strike and marks), so I loaded it from CTAN into `/tmp`.
  - Helvetica Neue has no glyph for "→", so it shows as boxes.
  - 2–7 s, 330–480 MB.

## 5. Control (who can shape the PDF, and how)

Profiles live in `~/Pile/export/<name>/`, outside `.pile/` (on the agent's deny list, `PLAN-v0-ask.md`), as
`export.md` §3.4 lays out. (`notes/typst.md` and `notes/native.md` used a `.pile/export` placeholder; it should be
the profile folder.)

| Engine | Where the user and agent edit | Page size and margins | Running header, page numbers | Per-block rules | Re-render |
|---|---|---|---|---|---|
| WKWebView | profile `style.css` (`@page`, `@media print`) + templates | CSS | **not in CSS**; pile draws them from `profile.toml [pdf]` in the post-pass | CSS selectors; `break-*` on table rows ignored | 0.4–1.2 s |
| Typst | `print.typ` in the profile (+ `#import`s, images) | `set page(…)` | `header`/`footer` with `context`, `query`, `counter(page)` | `show` rules, `set table.cell(breakable:)`, regex rules | 0.1–0.2 s; errors with file:line |
| pile layout (CG/krilla) | a settings file (`page`, `margin`, `paper`, `header`, `footer`, `break_before`) | yes | yes (fixed slots) | only knobs pile codes | 0.1–0.4 s |
| TextKit | `style.json` knobs | yes | yes (drawn by pile) | per block kind, in code | 0.3–0.8 s |
| Chrome / WeasyPrint | profile `style.css` | CSS | CSS margin boxes | CSS | 0.3–3 s |
| Rust HTML engines | profile `style.css` | CSS (fulgur, sghtmltopdf) | fulgur only | CSS, with gaps | 0.1–0.5 s |

The recommendation keeps one control surface (the profile) and fills WebKit's paged gaps from `profile.toml`. The
same profile prints its own margin boxes wherever an engine supports them (Chrome, WeasyPrint, fulgur). The second
choice adds one file, `print.typ`, which only the PDF reads.

## 6. Consequences for D27

- D27's PDF bullet stands. Add to it:
  - the view lives only for the export;
  - the post-pass (outline, header and footer from the profile, iOS links, `drawPDFPage` into `CGPDFContext`);
  - the accepted gaps (split rows, no repeated head, untagged);
  - `font-variant-ligatures: no-common-ligatures` in the print CSS.
- The exporter must size RaTeX's SVG in `px`. `ratex-svg` writes `width="…pt"` with px numbers, so every HTML engine
  drew math 4/3 too large (`notes/engines.md`). It was a bug in this probe's export; pile's exporter must not
  repeat it.
- Await image decoding before printing, or WebKit prints blank images.
- Tagged PDF (accessibility, E8) is the gap the recommendation leaves. When E8 needs it, the choices are Typst (§0)
  or pile's own layout with krilla (§4.2).
- Re-check fulgur and sghtmltopdf in about six months. A Rust engine that reads the profile's CSS, paginates, tags
  and doesn't lose images would remove both WebKit and the post-pass.

## 7. Open questions for Sahil

1. Is a per-export WebKit (0.4–1.3 s, 140–380 MB, then gone) acceptable after rejecting it for diagrams? If not, choose
   between Typst (+27.4 MB, best PDF, `print.typ`) and pile's own layout (+0.1–1.9 MB, settings-file control only).
2. Are split table rows and an untagged PDF acceptable for now?
3. Offer "Print with Chrome" when Chrome is installed (tagged, margin boxes, unsplit rows)?

## 8. Files

- Probes: `/tmp/e7-pdf/`
  - `rs/common` (shared parse, style, syntect, RaTeX, HTML export);
  - `rs-typst`, `rs-native`, `rs-appkit`, `rs-engines*`, `rs-skia`;
  - `swift-wk` (macOS WebKit), `swift-wk-ios` (simulator), `swift-appkit`;
  - `run/<engine>.sh` (one per engine), `bench.py`, `pdfcheck.py`;
  - `results.jsonl` (the run used here) and `results-loaded.jsonl` (discarded, load 30–45).
- PDFs: `/tmp/e7-pdf/out/<engine>/{long,tables,math,features}.pdf`.
- Per-engine notes: `/tmp/e7-pdf/notes/{typst,native,appkit,engines}.md`.
- Images here: `pdf/{features,tables,math,control}.png`.
