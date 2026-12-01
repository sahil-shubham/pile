# E6 diagrams: which Mermaid renderer (D28)

Measured 2026-10-24 on the Mac (Apple M4, 10 cores, 24 GB) and the iOS 27 simulator. Probes live in
`/tmp/e6-mermaid` (own `CARGO_TARGET_DIR`; nothing in the workspace was built or changed). Anything not observed
is marked [INFERENCE].

## 0. Answer

**Render with Mermaid itself: `mermaid.min.js` in an offscreen `WKWebView`, `htmlLabels: false`, and draw the SVG
it returns through GPUI's SVG path (resvg).** If a real iPhone shows the WebView's start-up or memory to be
unacceptable, fall back to **merman** built with only `diagram-flowchart` + `diagram-sequence`
(+6.8 MB) and `SvgPipeline::resvg_safe()`. No other candidate is good enough to ship.

Why:

1. **Only mermaid.js is Mermaid.** It draws every valid diagram in the corpus (62 of 62), rejects the one invalid
   one as GitHub would, and handles every diagram type. Its output through resvg kept Mermaid's layout and labels
   in every diagram I looked at (§3). Of the Rust ports, only merman keeps Mermaid's layout. The others lay
   diagrams out their own way, reject valid syntax, or clip labels, and they
   accept the invalid diagram silently. That breaks I11: a diagram should look in pile as it does on GitHub,
   in Obsidian and in Typora, all of which run mermaid.js.
2. **It adds no code.** It is one 5.5 MB resource (1.57 MB gzipped), loaded by the OS's own WebKit. merman adds
   +6.8 MB of code for the two types the notes use (pile is 12.5 MB today, `code-images.md` §0.1), +8.4 MB with
   state, class and ER, and +18.6 MB for all types.
3. **Its costs fit D28.** It runs off the main thread (in WebKit's WebContent process): 26 ms p50 and 58 ms p99
   per diagram on the notes. The first diagram of a session waits about 0.3–0.75 s for WebKit plus 0.12–0.19 s for
   the first render. The editor shows the source until the first render arrives, which D28 already does for a
   diagram that has never rendered. While alive it costs ~215 MB RSS in WebKit's processes, so tear it down when
   idle.
4. **It is sandboxed and offline.** WebContent is WebKit's own sandboxed process. Add a CSP of
   `default-src 'none'`, file-only navigation and `securityLevel: 'strict'`.
5. **Upgrading is replacing one file.** Mermaid ships new diagram types often. A port has to re-implement each
   one, and the ports already disagree with Mermaid on what's in the notes today.

## 1. The corpus

Every ```` ```mermaid ```` fence (backtick or tilde) in `~/Projects/journal` (what `~/Pile` points to, walked with
links followed, 652 `.md`), a private agent-skills repo (819), `~/.claude/skills` (19), pile's `docs/` (80)
and `bhatti/docs` (133), as `code-images.md` §1 defines the corpus.

| Where | Diagrams | Types |
|---|---|---|
| Journal (`~/Pile`) | **0** | none |
| pile `docs/` | 9 | 7 flowchart, 2 sequenceDiagram |
| agent-skills | 1 | flowchart |
| bhatti docs | 1 | flowchart |
| `~/.claude/skills` | 0 | none |

That is **10 distinct diagrams (one bhatti duplicate dropped): flowchart and sequence only.** For breadth I added
every other mermaid fence in Sahil's repos under `~/Projects` (48 more: flowchart 36, sequence 8, stateDiagram-v2 2,
erDiagram 1, classDiagram 1). I also added 6 short samples of common types the notes don't use (pie, gantt,
mindmap, timeline, gitGraph, classDiagram). Total: 64.

- `#31` (exponent's gateway plan) is **invalid Mermaid**: a `;` inside a `Note` text ends the statement.
  mermaid.js and merman reject it; the other ports accept it.
- `#40` (deepseek-harness `module-graph.md`, 1,444 lines, 58 KB) is a generated graph. It is measured on its own
  as the stress case (§4) and left out of the timing pools.
- `diagrams/corpus/` holds only pile's own diagrams (`01`–`09`). The rest, `#00` and `#40` among them, come from
  private repos and aren't in this one.

## 2. Measurements

All Rust probes share one harness (`/tmp/e6-mermaid/rs/common/harness.rs`), built with pile's release profile
(`lto = "fat"`, `codegen-units = 1`, `panic = "unwind"`, `strip = "symbols"`). Each was built as its own package so
Cargo features don't unify across probes. Size is the stripped binary minus the identical harness with no renderer
(2.49 MB: resvg 0.46 with GPUI's features, PNG, file I/O).

Timing: 1 warm-up + 10 renders per diagram, three interleaved passes, pooled. The timed call is source → SVG
string only (resvg is timed separately below). For mermaid.js it is `mermaid.render` measured in the page
(WebKit coarsens `performance.now()` to 1 ms). The host's round trip, IPC included, was 26.8 ms p50 and 62.0 ms
p99 on the notes. Other agents were running on the machine (load average 5–8). Absolute numbers are therefore
pessimistic, but the order between candidates held in every pass.

| Candidate | Licence | + size macOS / iOS | + crates | Notes (10): p50 / p99 ms | Corpus (63): p50 / p99 ms | Valid diagrams rejected (of 62) | Accepts invalid `#31` |
|---|---|---|---|---|---|---|---|
| **mermaid.js 12.2.0** in WKWebView, `htmlLabels:false` | MIT | 0 code; 5.49 MB resource (1.57 MB gz) | 0 | **26 / 58** | 25 / 367 | **0** | no |
| merman 0.9.2, flowchart + sequence | MIT/Apache-2.0 | **+6.81 / +6.74 MB** | +100 | 5.1 / 10.9 | n/a (types off) | n/a | no |
| merman 0.9.2, + state, class, er | same | +8.43 / +8.35 MB | +100 | 6.6 / 13.8 | 6.8 / 205 | n/a | no |
| merman 0.9.2, all types (default features) | same, + EPL-2.0 (`merman-elk-layered`) | +18.61 MB / not built | +149 | 6.1 / 18.0 | 5.4 / 48 | 1 (`#34`: layout-work ceiling) | no |
| mermaid-rs-renderer 0.3.1 | MIT | +3.31 / +3.23 MB | +21 | 28.5 / 152 | 40.2 / 1,891 | 2 | yes |
| mermaid-svg 0.7.0 | MIT | **+1.17 / +1.15 MB** | +7 | 0.07 / 0.17 | 0.07 / 2.2 | 0 | yes |
| mmdflux 2.6.1 (4 types) | MIT | +3.26 / +3.26 MB | +25 | 0.18 / 0.92 (9/10 drawn) | 0.24 / 44 | 8 | yes |
| selkie-rs 0.3.0 | MIT | +5.46 / +5.92 MB | +37 | 0.37 / 1.08 (9/10 drawn) | 0.35 / 29 | 3 | yes |
| warp `mermaid_to_svg` (git `8d3f789`, not on crates.io) | MIT | +1.46 / +1.44 MB | +28 | 0.96 / 2.90 | 0.88 / 66 | 3 | yes |
| beautiful-mermaid 1.1.3 in a bare JSContext | MIT | 0 code; 1.57 MB resource (0.47 MB gz) | 0 | 23.8 / 90.5 | 30.8 / 1,551 | 5 (no pie, gantt, mindmap, timeline, gitGraph) | yes |

First render in a fresh process (first diagram, `#00`), and start-up before it (not in the table above):

| Candidate | First call in a fresh process | Cold start |
|---|---|---|
| mermaid.js | 123–192 ms (Mac), 125–487 ms (simulator) | Process start → mermaid ready: 297–421 ms over 12 Mac launches; 0.39–1.18 s in the batch runs while builds loaded the machine; 2.7 s once, the first launch after the bundle was new |
| merman notes / all | 19.8 / 43.7 ms | none |
| mermaid-rs-renderer | 164 ms | none |
| mermaid-svg, warp, mmdflux, selkie | 5–16 ms | none |
| beautiful-mermaid | 129 ms | 31–70 ms to evaluate the bundle in JSC |

The rejected valid diagrams:

- mermaid-rs-renderer: a sequence `Note` naming a participant declared later (`#21`); `<<interface>>` in a class
  (`#56`).
- mmdflux: an edge label containing `--native-host` (`#06`, in the notes); `#21`; ER; the 5 sample types.
- selkie: `#06`; ER cardinality `o|--o|` (`#12`); a quoted edge label with `<br/>` (`#17`).
- warp: an edge label with `--` (`#39`); a `==` thick edge with a label (`#47`); gantt `after a1, 5d` (`#59`).

**resvg cost of the output** (usvg parse + raster at 2×, GPUI's font setup), notes set, p50 / max ms:

| SVG from | usvg parse | raster 2× | SVG size p50 |
|---|---|---|---|
| mermaid.js `htmlLabels:false` | 4.1 / 9.5 | 3.7 / 17.0 | 26 KB |
| merman (ResvgSafe) | 9.4 / 14.1 | **25.0 / 171.6** | 52 KB |
| mermaid-svg | 4.7 / 9.4 | 4.8 / 9.9 | 5 KB |
| warp | 5.2 / 8.8 | 3.9 / 10.8 | 6 KB |

merman's raster cost comes from its default `look: "neo"` (merman pins `mermaid@12.1.0`, whose default config
says `neo`). That look puts an `feDropShadow` filter on every node, and it gives the black strokes in the samples.
mermaid.js 12.2.0 drew `classic` by default.

**mermaid.js `htmlLabels: true` (Mermaid's default) can't go through resvg.** 50 of the 63 SVGs put labels in
`<foreignObject>` HTML with unclosed `<br>`, so usvg rejects them as XML ("expected 'br' tag, not 'p'"). With
`htmlLabels: false`, 0 of 63 contain a `foreignObject`, on the Mac and on the simulator.

## 3. Fidelity

Each sheet below shows one diagram from every renderer: mermaid.js in WebKit (the reference, what GitHub shows),
mermaid.js `htmlLabels:false` through resvg (the proposed pipeline), then each port through resvg at 2× with GPUI's
font setup.

- [`diagrams/01-flowchart-roadmap.png`](diagrams/01-flowchart-roadmap.png): `PLAN-roadmap.md:214`
- [`diagrams/03-sequence-plan-editor.png`](diagrams/03-sequence-plan-editor.png): `PLAN-editor.md:138`
- [`diagrams/06-flowchart-subgraph.png`](diagrams/06-flowchart-subgraph.png): subgraph, cylinder, edge labels
- [`diagrams/08-sequence-threads.png`](diagrams/08-sequence-threads.png)
- [`diagrams/19-state.png`](diagrams/19-state.png), [`diagrams/56-class.png`](diagrams/56-class.png),
  [`diagrams/59-gantt.png`](diagrams/59-gantt.png): types outside the notes

Judged by eye on all 10 notes diagrams plus `#12`, `#19`, `#34`, `#56`, `#58`–`#62`:

- **mermaid.js → resvg:** the same layout as the reference in every case; colours and shapes match.
  - Text wraps a little narrower than the HTML-label reference, because SVG-text labels wrap differently.
  - In 2 of the 10 notes diagrams a long token breaks mid-word (`PLAN-threads.m` / `d`, `person_record_i` / `d`)
    where the HTML reference broke at the hyphen.
  - Measuring and drawing agree because both use system fonts. Pile must pass a concrete
    `themeVariables.fontFamily` that WebKit and fontdb both have. A CSS keyword like `system-ui` isn't a family
    fontdb knows, and GPUI's resolver turns it into a generic sans-serif, so wraps and widths would drift
    [INFERENCE].
- **merman:** the same layout as the reference in every case (it ports dagre and pins Mermaid's config).
  - It looks different: the `neo` look, black strokes and drop shadows; sequence actors in pink, cyan and orange.
  - **Labels are clipped by about one glyph** wherever resvg's font is wider than merman's built-in metrics. Each
    label sits in a nested `<svg width=…>` that clips: `Agen`, `+string nam`, `Diagrams` with its D cut
    (`#56`, `#60`, `#12`, `#19`).
  - The ResvgSafe pipeline removes D28's placeholder-rect problem: no rect painted over a label in any sample.
    D28's earlier probe used the default (Parity) pipeline [INFERENCE].
  - A `look: classic` front matter changed the left/right order of branches in `#00`, so it isn't a cosmetic switch.
- **mermaid-rs-renderer:** its own layout; long detours and crossings (`#00`, `#07`).
  - Quoted edge labels keep their quotes (`"set"`, `"null"`).
  - Sequence messages are wrapped into narrow columns.
  - Slowest native option.
- **mermaid-svg:** fine on small charts. Subgraphs are squashed into one long row (`#06`).
  - Edge labels sit under nodes (`#02`).
  - Sequence diagrams are cut off at the right edge (`#03`).
  - Text in angle brackets disappears (`<comment>` in `#08`).
- **mmdflux:** readable flowcharts. Sequence text is tiny. It fails `#06`.
- **selkie-rs:** sequence diagrams cut off at the right (`#03`, `#08`); edge labels under nodes (`#02`); fails
  `#06`.
- **warp `mermaid_to_svg`:** the closest independent port on sequence diagrams (`#08` nearly matches).
  - Flowcharts are reasonable, but edges sometimes leave stubs (`#04`), and `#03` is cut off at the right.
- **beautiful-mermaid:** it can't be used as-is. Colours are CSS custom properties and `color-mix()`, which resvg
  doesn't support, so every node comes out solid black.
  - Its `<style>` `@import`s Google Fonts.
  - Its layout is ELK, not Mermaid's.
  - It needs shims to run in a bare JSContext: an `atob` polyfill and a stub `setTimeout`.
  - The bundle must not define `self`, or ELK assumes it is running in a Web Worker.

Label check: I counted the words in each SVG's text against the reference's. Over the corpus, mean coverage was
0.97–0.99 for every renderer that drew the diagram (bm 0.97, mmdflux 0.98). That rules out wholesale label loss.
The defects above are about layout and clipping, not missing words.

## 4. A runaway diagram

The 1,444-line, 58 KB `#40`, run once, killed at 300 s:

| Renderer | Result |
|---|---|
| mermaid.js | Refuses in 131 ms: "Maximum text size in diagram exceeded" (`maxTextSize` 50,000 by default) |
| merman | Refuses in 58 ms: `max_layout_work_units` ceiling |
| mermaid-svg | 0.12 s |
| selkie | 4.5 s |
| warp | 12 s |
| mermaid-rs-renderer | **167–234 s** |
| mmdflux | **> 300 s** (killed) |
| beautiful-mermaid | **> 300 s** (killed) |

A generated graph in someone's notes must not pin a core for minutes while they type above it. The candidates
differ in how a render can be stopped:

- **mermaid.js:** has a size guard, and the WebView (a separate process) can be torn down.
- **merman:** has `OperationControl::cancel()` and `with_deadline(..)` (`merman-core-0.9.2/src/operation.rs:212`,
  `:233`) plus work ceilings.
- **The other Rust ports:** a plain function call, so the thread can't be stopped. JavaScriptCore's own execution
  time limit is SPI [INFERENCE].

## 5. mermaid.js in WebKit: what it takes

**Threading.**
- `WKWebView` is created and called on the main thread; `callAsyncJavaScript` returns on the main thread.
- The layout and SVG work happens in the WebContent process, so the main thread only waits on IPC.
- While a 63-diagram batch rendered, a 1 ms main-thread timer's largest gap was 16–46 ms on the Mac (4 runs) and
  12–20 ms in the simulator (3 runs). That is one or two frames per batch, not per diagram.
- For the editor that means one in-flight render per page, latest source wins (D28's "redrawn as you type").
- Nothing needs to block. [INFERENCE] GPUI drives the AppKit/UIKit main run loop, so WebKit's callbacks arrive
  there like any other event. The probes ran the plain `NSApplication`/`UIApplication` loop, not GPUI's.

**No window needed.** A `WKWebView` that isn't in any window renders: the Mac `NOWINDOW` runs, and the simulator
with the view outside the hierarchy (25–40 ms p50, 125–487 ms first render).

**iOS.**
- It works in the simulator: 63 of 64 drawn (`#31` rejected), no `foreignObject`, p50 25–40 ms, p99 325–544 ms
  (simulator CPU = the Mac's).
- A real iPhone 13 was not measured; expect it slower [INFERENCE].
- iOS 27 kills a UIKit app that doesn't adopt scenes (`_UIApplicationEvaluateRuntimeIssueForNoSceneLifecycleAdoption`
  trap in the first probe). pile-ios via gpui-mobile already has a scene [INFERENCE: not checked here].

**Memory.** New WebKit processes per probe (RSS, 12 launches, very stable):
- WebContent 165–167 MB, GPU 25–27 MB, Networking 23–24 MB.
- RSS counts shared framework pages, so the real extra footprint is lower [INFERENCE].
- Plan to create the view on the first diagram that needs drawing and tear it down after an idle period.

**Security.**
- The page is a local file with CSP `default-src 'none'; script-src 'self' 'unsafe-inline' 'unsafe-eval'` (Mermaid
  needs `eval`).
- A navigation delegate allows only `file:` URLs, and Mermaid runs with `securityLevel: 'strict'`.
- WebKit still starts its Networking process, even with nothing to fetch. A non-persistent `WKWebsiteDataStore`
  avoids writing a cache [INFERENCE].
- The returned SVG is untrusted input to resvg. Drop `<image>`/`href` to anything but `data:` before parsing,
  because usvg's default image resolver reads files [INFERENCE from usvg's defaults; merman's ResvgSafe does the
  same filtering].

**Size and maintenance.**
- mermaid 12.2.0, MIT. `dist/mermaid.min.js` is 5,494,801 bytes (1,566,733 gzipped -9); WebKit is the OS's.
- Upgrading means replacing one file, then re-running this corpus.

## 6. Every candidate, judged

| Candidate | Verdict |
|---|---|
| mermaid.js in WKWebView | **Recommended** (§0, §5). |
| merman | **Fallback.** It is the only native port with Mermaid's layout, cancellation and resource limits, and Zed uses it. Costs: +6.8 MB and 100 crates for the notes' two types; labels clipped by a glyph unless its font metrics match the drawing font (or pile post-processes `overflow`); `neo` look by default; 25 ms p50 raster at 2× because of filters. Includes MPL-2.0 `cssparser`/`selectors` (file-level copyleft, fine unmodified) and EPL-2.0 ELK only with `layout-elk`. Very active: 0.9.2 on 2026-10-21, 629★. |
| mermaid-rs-renderer | No. Its own layouts, quote bug, 29–152 ms per notes diagram, 167–234 s on `#40`. Popular (1,787★, 0.3.1 in July). |
| mermaid-svg | No. Tiny and fast (+1.2 MB), but layouts break on subgraphs, sequence clipping, dropped text. One maintainer, 4★. |
| mmdflux | No. Four types, fails `#06` in the notes, hangs on `#40`. |
| selkie-rs | No. Fails `#06`, clips sequences; crate last published February 2026. |
| warp `mermaid_to_svg` | No, although it is the best small port: git-only, 28★, rejects 3 valid diagrams, clips a sequence, 12 s on `#40`. Worth re-checking if it reaches crates.io. |
| beautiful-mermaid in JavaScriptCore | No. CSS variables render black in resvg, it isn't Mermaid's layout, it hangs on `#40`, and in-app JavaScriptCore on iOS has no JIT [INFERENCE]. |
| `mermaid-rs` (crate) | No. It drives Mermaid through `headless_chrome` (a Chrome install); impossible on iOS. Judged from its dependencies. |
| `affine_preview` | No. AGPL-3.0 wrapper over merman 0.7. Judged from its dependencies. |
| `mermaid-text`, `merman-ascii`, mmdflux text | Text renderers, not SVG; out of scope for a drawn block. |
| `aquamarine`, `simple-mermaid`, `mdbook-mermaid` | Embed mermaid.js into generated HTML; they don't render. |

## 7. Consequences for D28

- Rewrite D28's last bullet with the decision and these numbers. D28's old merman figure was 0.05–4.4 ms, probably
  with the Parity pipeline [INFERENCE]. Here, with ResvgSafe and other agents loading the machine, it was 1.2–7.9 ms.
- Export (D27) gets the same SVG; HTML export can inline it as is.
- Source mode and the caret-in-block view need nothing from the renderer.
- A diagram that hasn't been drawn yet shows its source, exactly as D28 already says for one that never parsed.
  That also covers WebKit's start-up.
- Cache the SVG by a hash of the source and the theme, so reopening a page doesn't start WebKit at all [proposal].
- Run a real-iPhone check before E6 ships: cold start to first diagram, and pile's jetsam behaviour while
  WebContent is alive.
