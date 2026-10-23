# Parsing for pile-markdown: incremental strategy, parser choice, measured budgets

> Evidence for `docs/PLAN-editor.md` (2026-10-10). Clones are under `~/ref/` at the commits listed below.
> `/tmp/editor-plan/…` paths were scratch: the benchmark and AppKit probe sources are kept in `probes/` here.

Evidence notes for the pile-editor design plan. **Facts** cite `repo/path:line` at the commit below, or a URL, or a
measurement in `/tmp/editor-plan/bench`. Anything marked **[INFERENCE]** is my reasoning, not something I read or ran.

| Ref | Clone (shallow) | Commit | Licence |
|---|---|---|---|
| @lezer/markdown 1.6.3 | `~/ref/lezer/markdown` | `30fe1b1` (2026-04-15) | MIT (`package.json`) |
| @lezer/common | `~/ref/lezer/common` | `d87b56c` | MIT |
| pulldown-cmark | `~/ref/pulldown-cmark` | `953e44a` (2026-10-09, main) | MIT (`pulldown-cmark/Cargo.toml:8`) |
| comrak 0.56.0 | `~/ref/comrak` | `803fdb7` (2026-10-06) | BSD-2-Clause (`Cargo.toml:12`) |
| markdown-rs 1.0.0 | `~/ref/markdown-rs` | `1506572` (2025-04-23, last commit) | MIT (`Cargo.toml:37`) |

Version caveat: pulldown-cmark `main` still says `version = "0.13.1"` (`pulldown-cmark/Cargo.toml:3`) and has
unreleased no_std work (for example a `std` feature that 0.13.4 doesn't have). The bench crate resolved the
crates.io release **0.13.4** (`bench/Cargo.lock`). Line numbers below are from `main`. Behaviour claims marked
"probe" were run against 0.13.4.

---

## 1. @lezer/markdown: incremental parsing (CodeMirror 6's markdown parser)

### 1.1 How it reuses work

- It is **not an LR parser**. It is a hand-written CommonMark block and inline parser that emits Lezer-format
  trees and "consumes fragments of such trees for its incremental re-parse" (`src/README.md:5-11`).
- The host keeps `TreeFragment`s. After an edit, `TreeFragment.applyChanges(fragments, changes, minGap=128)`
  (`common/src/parse.ts:78-100`) does three things:
  - cuts every fragment at each changed range;
  - drops gaps shorter than `minGap`;
  - records an `offset` (old→new) plus `openStart`/`openEnd` flags. These mean "this edge touches a change, so
    nodes near it may be unsafe" (`parse.ts:53-61`).
  - The test harness uses `minGap = 2` (`test/test-incremental.ts:54`).
- In the parse loop (`BlockContext.advance`, `src/markdown.ts:685-735`), reuse is attempted only **at the
  start of a new block**: after the container markers of the current line have been consumed and before any
  block parser runs:
  ```ts
  if (this.fragments && this.reuseFragment(line.basePos)) return null   // markdown.ts:705
  ```
- `reuseFragment` (`markdown.ts:742-759`) has two gates:
  - `FragmentCursor.moveTo(pos, lineStart)` (`:1843-1864`) must find an old node that starts exactly at this
    position, inside a fragment whose `from` is at or before the current line start (`:1861`).
  - `matches(this.block.hash)` (`:1866-1869`) must pass. Every composite block has a **context hash**:
    `hash = parentHash + (parentHash << 8) + type + (value << 4)` (`markdown.ts:5-8`). `value` is the list
    indent or marker, so the hash identifies the whole container stack. Each reused child carries
    `NodeProp.contextHash` (`:22-27`). A reused node therefore always sits in the same container context.
- `takeNodes` (`:1871-1910`) then copies whole sibling `Block` nodes, but only up to `fragmentEnd`. That is the
  last line boundary before `fragment.to`, minus one more character if `openEnd` is set (`:1846-1850`, `:1872`).
  So **the line that touches a change is never reused**.

### 1.2 Block-level boundary rules it enforces

- **Taken content must end in a block.** Some blocks can span blank lines: `CodeBlock` (indented), `ListItem`,
  `OrderedList`, `BulletList`. These are in `NotLast` (`markdown.ts:1819-1821`), and reuse never stops directly
  after one (`:1888-1902`):
  ```ts
  // Never stop directly after an indented code block, since those can continue after any number of blank lines.
  if (NotLast.indexOf(cur.type.id) < 0) { end = cur.to - off; ... } else { end = prevEnd; blockI = prevI }
  ```
  This is the same hazard as CommonMark's "indented chunks separated by blank lines are one block" and "a list
  continues across blank lines".
- **Fences and HTML blocks swallow lines without any reuse check.** `FencedCode` and `HTMLBlock` loop
  `cx.nextLine()` inside their own parser (`markdown.ts:406-450`, `:496-505`). `reuseFragment` is only consulted
  at the top of `advance` (`:705`). An unclosed fence therefore re-parses everything to EOF and only then resyncs.
  The design is correct by construction, not by a special case. [INFERENCE from reading the control flow]
- **Setext, lazy continuation and table rows** are handled by `LeafBlockParser.nextLine` while a paragraph is
  open (`SetextHeadingParser`, `:601-618`; `endLeafBlock` interrupt checks, `:625-633`, `:724-732`). They never
  hit a block start, so no reuse can happen in the middle of them.
- **Reference definitions are not validated.** "in order to be single-pass and incremental, it doesn't … validate
  link references, so it'll parse `[a][b]` … as a link, even if no `[b]` reference is declared"
  (`src/README.md:13-19`). Lezer simply deletes the only document-global dependency in CommonMark inline
  parsing.

### 1.3 Inline parsing: eager per leaf; laziness lives at the whole-parse level

- Inline content is parsed **when the leaf block finishes**: `finishLeaf` calls
  `parser.parseInline(leaf.content, leaf.start)` (`markdown.ts:918-923`). ATX headings parse it at
  `:488`, setext headings at `:609`. Nothing is deferred per node.
- Laziness comes from the `PartialParse` protocol. `advance()` returns `null` until done, and `parsedPos`
  (`:681-683`) and `stopAt(pos)` (`:737-740`) let the host (CM6) parse up to the viewport and then stop. The
  test "can recover from incremental parses that stop in the middle of a list" (`test/test-incremental.ts:177-192`)
  shows that a tree stopped part-way is a valid fragment source.
- Nested languages (fenced code) are handled by a `parseMixed` wrapper (`src/nest.ts`). Wrappers are applied in
  `createParse` (`markdown.ts:1151-1155`).

### 1.4 GFM extensions (`src/extension.ts`)

- **Tables.** `TableParser` is a leaf parser that decides on the **second line** (`rows == null` means "not seen
  yet"; `extension.ts:76-104`).
  - A paragraph line with a pipe followed by a matching delimiter row **interrupts** the paragraph via `endLeaf`
    (`:128-132`), and the header and delimiter cell counts must match.
  - Rows are emitted as `TableRow`/`TableCell`/`TableDelimiter` nodes.
- **Task lists.** These are a leaf parser that only applies when the parent is a `ListItem`
  (`/^\[[ xX]\][ \t]/` and `cx.parentType().name == "ListItem"`, `:153-164`). The output is a `Task` node with a
  `TaskMarker` child covering three characters (`:140-145`).
- **Strikethrough.** This is an inline delimiter, `~~` only (not `~~~`), using left/right-flanking rules
  (`:10-28`).
- `GFM = [Table, TaskList, Strikethrough, Autolink]` (`:243`). There is no frontmatter and no math in this repo.

### 1.5 Source ranges

- Every node has absolute `from`/`to`. **Markers are first-class nodes**: `HeaderMark`, `EmphasisMark`,
  `LinkMark`, `CodeMark`, `QuoteMark`, `ListMark`, `TaskMarker` and others (see the highlight table at
  `markdown.ts:1925-1948`). This is exactly what a Typora-style "hide markers except in the span at the caret"
  needs.
- Input gaps (`ranges`) are supported: reused nodes that would straddle a gap get a placeholder and are fixed up
  in `injectGaps` (`:647-651`, `:1880-1887`). The changelog shows three bug fixes there (`CHANGELOG.md:127-141`).

### 1.6 Conformance

- The suite has 652 tests: "the tests from revision **0.29** of the CommonMark spec, mechanically translated to
  the format used here … and then **eyeballed** to check whether the produced output corresponds to the intent of
  the test" (`test/test-markdown.ts:14-19`, 652 `test(` calls).
- The tests are tree-shape tests, not the HTML spec runner. Known deviations are written into the expectations:
  - unchecked reference links (`:2720-2722`, `:2858-2859`, `:3138-3139`);
  - invented entity names are accepted (`:1997`, `:2009`).
- **Run here:** `npm test` gives **735 passing** (spec, extensions, incremental and nesting suites), Node v24.20.0.
- Verdict: not a CommonMark-conformant parser in the HTML-output sense. Its tree is intentionally
  CommonMark-shaped minus reference resolution.

### 1.7 Invariants and how they are tested

- **Differential oracle.** `testChange` parses incrementally, then
  `compareTree(state.tree, parser.parse(state.doc))` (`test/test-incremental.ts:73-77`). The incremental result
  must equal the full parse.
- **Reuse floor.** `overlap(a, b)` measures the share of `Block` subtrees shared by identity (`:63-71`). Tests
  assert ">80 %" reuse for a word change (`:86-90`), ">90 %" on a 50× document (`:141-146`), and ">85 %" for
  blocks before a continuable list (`:200-204`). Accidental over-reparsing is a **test failure**, not just a
  slowdown.
- **Random edits.** 20 random multi-change edits over the alphabet `"\n>x-"` plus `"\n\n"`, each checked
  against a full parse (`:119-139`).
- **Targeted hazards.** There are named regressions for:
  - a continued indented code block (`:148-160`);
  - a continued list (`:162-175`);
  - deleting a quote mark (`:99`);
  - linkref-adjacent paragraphs (`:103-105`);
  - removing paragraph-breaking markup (`:117`).
- Bug history: 1.6.3 "re-parse much more than it needed to when reusable content ends in a single list element"
  (`CHANGELOG.md:5`). This is the `prevEnd`/`prevI` handling in `takeNodes`, `markdown.ts:1896-1901`.

### 1.8 Measured on this Mac (Node 24, `bench/lezer-bench.mjs`, GFM on)

| Size | Full parse p50 / p99 | 1-char insert mid-document, incremental p50 / p99 |
|---|---|---|
| 10 KB | 0.80 / 0.91 ms | 98 / 215 µs |
| 100 KB | 6.66 / 7.97 ms | 258 / 371 µs |
| 1 MB | 72.3 / 85.5 ms | 395 µs / 1.95 ms |
| 5 MB | 410 / 452 ms | 3.36 / 7.10 ms |

Lezer's full parse runs at about 14 MB/s in V8, roughly 30× slower than pulldown-cmark in Rust (§4).
Incremental parsing is what makes it viable.

### 1.9 What it implies for pile-markdown

1. **The soundness rule to copy.** Reuse is sound only at a block start where the container context (hash)
   matches. Blocks that can absorb following lines across blank lines must never be the last reused block. The
   line touching the edit is never reused.
2. **Reference links are the one global inline dependency.** Lezer drops them. pile wants CommonMark-exact
   output (agents and other tools read the same files), so it must handle them explicitly. pulldown's broken-link
   callback can do that (§2.4).
3. **Copy the test design wholesale:** differential `compareTree`, reuse-ratio floors, random edits over a hazard
   alphabet, and named regressions.

---

## 2. pulldown-cmark 0.13

### 2.1 Architecture: block pass over the whole document, lazy inline pass

- `Parser::new_with_callbacks` runs `run_first_pass(text, options)` **in the constructor** (`src/parse.rs:309-334`;
  `firstpass.rs:27`). That builds the full block tree and collects every reference definition into `allocs.refdefs`.
- Inline parsing is **lazy per block, during iteration**: when the cursor reaches a block that may contain inlines,
  `handle_inline` runs (`parse.rs:2438-2440`).
- So you can't parse part of a document with one `Parser`. The block pass is always whole-input, and it accounts
  for about **55 %** of total time (measured "first pass only" vs the full drain, §4).
- Tight lists are rewritten after the fact: `surgerize_tight_list` turns `Paragraph` into `TightParagraph`
  (`firstpass.rs:1701-1703`, `:2455-2464`). Tight paragraphs emit no events (`parse.rs:2417-2420`, `:2431-2434`).
  **Looseness is a whole-list property that changes events in earlier items** (probe below).
- Reference definitions use first-wins: `self.allocs.refdefs.0.entry(label).or_insert(link_def)`
  (`firstpass.rs:475`). Each `LinkDef` carries `span: Range<usize>` (0.13.4 `parse.rs:1811-1815`).
- GFM footnotes: `[^x]` becomes a `FootnoteReference` **only if a definition exists anywhere**
  (`parse.rs:849-851`, `has_gfm_footnotes`, `lib.rs:805-807`). `ENABLE_OLD_FOOTNOTES` doesn't check.

### 2.2 Offset iterator accuracy (probe against 0.13.4; output in this session)

`into_offset_iter()` (`parse.rs:345-347`) yields `(Event, Range<usize>)` in byte offsets. End events reuse the
start item's span (`parse.rs:2426-2428`).

What the probe showed:

- **Metadata block.** `0..16` = `"---\ntitle: x\n---"`, which excludes the final newline. The inner `Text` is
  `4..13`.
- **ATX heading.** `17..29` includes the trailing `\n`. Emphasis is `24..28` (`*em*`) and its text is `25..27`.
  **Markers are not events**: they are the gaps between parent and child ranges. pile already derives them this
  way (`crates/pile/src/markdown.rs:166-175`).
- **Lists.**
  - The list range `30..62` **includes the trailing blank line**, and the last item `50..62` does too.
    Paragraphs stop before the blank (`113..117`).
  - `TaskListMarker` covers exactly `[ ]` (`32..35`).
  - `Strikethrough` is `41..49`.
- **Tables.**
  - `Table` is `62..98`. `TableHead` covers the header line only.
  - **The delimiter row `72..82` is covered by no event.** It is a gap.
  - Cells **exclude the pipes and include the padding** (`" a "` = `63..66`), and inline content is inside that.
  - A short row `|x|` gets a **synthetic empty cell `98..98`** (zero width, at the row end).
  - The upstream test `table_cell_span` asserts the padding-inclusive cell span (`parse.rs:2911-2927`).
- **Indented code.** The range `103..112` **excludes the 4-space indent** (open issue #852).
- **Reference definitions** produce **no events** (bytes `118..143` are a gap). With a duplicate `[r]` the first
  definition wins (`[r]` → `/u`). Recover them from `reference_definitions()`, which carries `span`.
- **Setext heading.** `144..155` covers both lines. Its text is `144..150`.

Open and fixed issues in the offset area:

- **#1129 (open):** `into_offset_iter()` panics on `"+\t[\u{0}]:d\n\u{b}"` with no options. **Reproduced on
  0.13.4 here** (`probe2`: "issue 1129 repro: PANICS"). Plain iteration doesn't panic.
- **#852 (open):** indented-code range doesn't include the indent.
- **#1000 (open):** a `MetadataBlock` is detected inside a list item.
- **#441 (open):** there is no range for a link or image title.
- Fixed: #983 (a tab shifted a nested list start into the preceding code block), #1077 (collapsed links omitted
  `[]`), #1050 and #1030 (wikilink ends), #1035, #478 (a negative range).

Through the HTML suite, **upstream verifies offsets only by a handful of unit tests**: `offset_iter`, `table_offset`,
`table_cell_span`, `offset_iter_issue_378`/`404`, `reference_link_offsets`, `footnote_offsets` and the tab-related
cases (`parse.rs:2726-2947`). **The spec suite checks HTML only** (§2.3). Range regressions in minor releases are
therefore plausible. [INFERENCE] pile must pin an exact version and keep its own range goldens.

### 2.3 Conformance and how it is tested

- `build.rs` (feature `gen-tests`) generates `tests/suite/*.rs` from these spec files (`build.rs:21-36`):
  - `third_party/CommonMark/spec.txt` (**0.31.2**, `spec.txt:4`)
  - `smart_punct.txt`
  - the three GFM files
  - every `specs/*.txt` (tables, math, metadata blocks, footnotes, wikilinks and more)
- `tests/suite/spec.rs` has **652** `#[test]`s and 0 `ignore`s.
- Every test runs through `test_markdown_html` (`tests/lib.rs:9-69`). Notably, it runs **with MATH, TABLES,
  HIGHLIGHT, SUPERSCRIPT, TASKLISTS, GFM, FOOTNOTES and HEADING_ATTRIBUTES on** (`:24-62`). The CommonMark
  examples therefore pass with extensions enabled, which is the configuration pile will run.
- The comparison is HTML with light normalisation (`<br>`/`<hr>` forms; `>\n<` collapsed, `:71-78`).
- Fuzzers:
  - `fuzz/fuzz_targets/commonmark_js.rs` is a **differential fuzzer against commonmark.js**, comparing event
    streams (`:1-16`).
  - `dos-fuzzer/` hunts super-linear growth by timing repeated literals extracted from the parser's own branches
    (`dos-fuzzer/README.md:1-12`).

### 2.4 Can it parse a region? Yes, a slice starting at a top-level block boundary

There is no incremental API. But `Parser::new_ext(&doc[s..e], opts)` with every range offset by `+s` gives the
right events, **if** the document state at `s` is "no open block" and the slice can't see what it's missing. The
hazards, and pulldown's specific hooks for each:

- **Reference definitions outside the slice.**
  - Use `Parser::new_with_broken_link_callback` / `ParserCallbacks::handle_broken_link` (`parse.rs:350-368`,
    `:2314-2331`). It is called for every `[x]`, `[x][]` or `[y][x]` without a local definition, and returning
    `Some((url, title))` turns it into a link.
  - Probe: `[ext]`, `[ext][]` and `[x][ext]` become links with `LinkType::{Shortcut,Collapsed,Reference}Unknown`
    and the right ranges `0..5`, `10..15` and `22..30`.
  - Difference from a full parse: only the `*Unknown` link type. The oracle must normalise it.
  - Precedence hazard: if the slice defines a label that is already defined **before** `s`, the slice's local
    definition wins, but the document's first definition should. This must be detected (§5.4).
- **GFM footnotes.** There is no callback for footnotes. Probe: an undefined `[^n]` emits `Text("[")`,
  `Text("^n")`, `Text("]")`; with `ENABLE_OLD_FOOTNOTES` it becomes `FootnoteReference`. So a slice that
  references a definition outside itself is wrong, and needs a fallback (§5.4).
- **YAML metadata is not "start of document only" in pulldown.**
  - `scan_metadata_block` runs at **every unindented block start** (`firstpass.rs:413-427`).
  - It scans **forward to EOF** for a closing `---`/`...` (`scanners.rs:817-855`).
  - Probe: `"a\n\n---\ntext\n\nmore\n---\n"` → `MetadataBlock 3..21`, which **swallows a blank line and a
    paragraph in the middle of the document**. Without the closing line the same text is a `Rule` plus
    paragraphs.
  - This is **unbounded lookahead**: an edit at the end of a document can retroactively turn an early `---`
    into metadata.
  - pile's current `marks()` enables it (`crates/pile/src/markdown.rs:171-173`).
  - **Conclusion:** don't enable `ENABLE_YAML_STYLE_METADATA_BLOCKS` in the editor. Recognise frontmatter only at
    byte 0 with pile's own scanner, and parse the remainder as a region starting at the frontmatter's end.
- **Per-parse limits.** `link_ref_expansion_limit = text.len().max(100_000)` (`parse.rs:329`). A slice gets a
  different budget than the whole document. This only matters for pathological reference expansion; the oracle
  would catch it.
- **Line endings and BOM.** Bare CR is a line ending (#1106, fixed) and a BOM is honoured only at the start (#1156,
  fixed). Slice boundaries must sit just after a `\n`, `\r\n` or `\r` line ending, and a BOM must be stripped
  before region bookkeeping.

### 2.5 Performance claims

- The README claims "Fast; a bare minimum of allocation and copying" and "Versatile; in particular source-maps are
  supported" (`README.md:16-18`). No numbers are published in the README.
- `simd` is x86_64-only (`firstpass.rs:2716-2723`), so it is irrelevant on Apple silicon.
- Measured here: **415-566 MB/s** for the full offset drain (§4).

### 2.6 Implications and pitfalls

- pulldown is the right engine for "parse the window". Its slice cost is about linear: 3.3 KB in 5.9 µs, 16 KB in
  24 µs (§4).
- The block model must be **pile's own**: top-level blocks with ranges, derived from events. pulldown keeps no
  persistent tree.
- **Panics.** #1129 is a real panic on user-typable input. pile's release-profile consensus is `panic=abort`
  (`docs/research/awesome-gpui.md:239`). A parser panic would then kill the app while the user is typing.
  [INFERENCE] Either keep `panic=unwind` and wrap each parse in `catch_unwind` (falling back to plain text for
  that block), or run our own fuzzing of `into_offset_iter` and pin a version without known panics. Do both.

---

## 3. comrak and markdown-rs (briefly)

### comrak 0.56.0 (BSD-2-Clause)

- **Conformance.** Badges claim CommonMark 652/652 and GFM 670/670 (`README.md:4-5`), and the README says
  "Compliant with CommonMark 0.31.2 by default" (`:12`). Spec and pathological suites are under `src/tests/`.
- **Positions.**
  - The AST always carries `Sourcepos { start, end: LineColumn }`, 1-based, **inclusive end**
    (`src/nodes.rs:855-860`, `:909-917`).
  - Columns are UTF-8 bytes by default, or characters with `parse.sourcepos_chars` (`parser/options.rs:986`).
  - Line:col needs a line index to convert to byte offsets. Probe: `é *x*` → emphasis `1:4-1:6`.
- **The invariant worth copying.** `src/tests/sourcepos.rs:520-646` maps **every `NodeValueDiscriminants`
  variant** (strum `VARIANTS`) to a golden position case, with all extensions on. A new node kind without a
  position test fails compilation (the exhaustive `match`) or the test. pile should do the same for its block
  and inline span kinds.
- **History.** There is a long tail of sourcepos bugs, all closed:
  - #745 (inserted table cell)
  - #703 (list between code blocks)
  - #696 (HTML in a quote)
  - #591 (table indentation)
  - #570 (paragraph after an unclosed fence in a container)
  - #562, #572, #501, #503
  Positions are hard even for a mature parser.
- **Extensions.** Built in: `front_matter_delimiter` (`options.rs:239`), `math_dollars` (`:304`), alerts,
  wikilinks, footnotes.
- **Not incremental.** Benchmarks are stdin-to-stdout against cmark-gfm, pulldown-cmark and markdown-it.rs. The
  README itself says "Comrak is not and will not be the fastest" (`README.md:388-390`).
- **Measured:** 118-197 MB/s (§4).

### markdown-rs 1.0.0 (MIT; last commit 2025-04-23)

- **Claims.** "100% to CommonMark … 100% GFM, 100% MDX, frontmatter, math", "2300+ tests, 100% coverage, fuzz
  testing" (`readme.md:18-25`, `:250-255`).
- **Positions.** mdast `Position { start, end: Point{line, column, offset} }`. `end` is exclusive
  (`src/unist.rs:10-45`).
  - The doc comment says `offset` is a "0-indexed integer representing a character", but **the probe shows UTF-8
    bytes**: `é ` → `(0-3)`.
- **Performance.** There are open super-linear issues:
  - #218: GFM tables quadratic in cell count (EditMap::add); "1.0 MB of tables … 34.3 s".
  - #227: "38 of [45 crafted inputs] take quadratic time or worse".
  - #228: "120 to 160 ns per byte, against 2 to 5 for pulldown-cmark".
  - #113: large MDX takes minutes.
- **Measured here:** 10 KB → 0.70 ms, 100 KB → 9.9 ms, 1 MB → 252 ms, **5 MB → 2.50 s (p99 4.33 s)**. That is
  visibly super-linear: 10× the bytes costs 25×. gpui-base's TextView uses it (`docs/research/gpui-base.md:19`).
- **Verdict:** unsuitable for per-keystroke work.

---

## 4. Measurements on this Mac

Environment:

- Apple M4, 24 GB, rustc 1.98.1
- `--release`, `lto="fat"`, `codegen-units=1` (`bench/Cargo.toml`)
- Corpus: 905 `.md` files from `a private agent-skills repo` and `pile-reimagined/docs`, sorted and concatenated. That
  is 11.2 MB, 184k lines, about 10k table lines and 6.4k fence lines. It is cut at the last newline before each
  size.
- 2 warm-up runs and 20 timed runs. Nearest-rank percentiles, so **p99 is the slowest of 20**.
- pulldown "GFM4" means TABLES|TASKLISTS|STRIKETHROUGH|YAML_METADATA.
- comrak options: table, tasklist, strikethrough, front matter `---`.
- markdown-rs options: `ParseOptions::gfm()` plus frontmatter.
- Code: `bench/src/main.rs` (`bench`, `slice`, `probe`, `probe2`, `dump` modes).

| Parser | 10 KB p50 / p99 | 100 KB p50 / p99 | 1 MB p50 / p99 | 5 MB p50 / p99 | Throughput |
|---|---|---|---|---|---|
| pulldown offset_iter (GFM4) | 18.3 / 23.8 µs | 206 / 237 µs | 2.53 / 2.66 ms | 11.36 / 11.77 ms | 415-551 MB/s |
| pulldown offset_iter (+MATH, FOOTNOTES, GFM) | 17.9 / 20.6 µs | 207 / 222 µs | 2.45 / 2.50 ms | 11.58 / 15.95 ms | 428-566 MB/s |
| pulldown first pass only (`Parser::new_ext`) | 9.0 / 10.5 µs | 109 / 117 µs | 1.40 / 1.59 ms | 6.78 / 9.15 ms | 751-1128 MB/s |
| comrak `parse_document` (sourcepos always on) | 86.0 / 112 µs | 746 / 801 µs | 7.16 / 8.58 ms | 26.6 / 34.8 ms | 118-197 MB/s |
| markdown-rs `to_mdast` | 700 / 734 µs | 9.94 / 10.8 ms | 252 / 276 ms | 2503 / 4331 ms | 2-14 MB/s |
| @lezer/markdown full (Node 24) | 0.80 / 0.91 ms | 6.66 / 7.97 ms | 72.3 / 85.5 ms | 410 / 452 ms | ~14 MB/s |
| @lezer/markdown incremental 1-char edit | 98 / 215 µs | 258 / 371 µs | 0.39 / 1.95 ms | 3.36 / 7.10 ms | n/a |

Region (slice) parse with pulldown and a broken-link callback, window from the middle of the 1 MB document,
blank-line aligned:

| Window | p50 / p99 |
|---|---|
| 3,352 B | 5.9 / 10.3 µs |
| 4,280 B | 7.0 / 8.5 µs |
| 16,475 B | 23.7 / 26.6 µs |

The 256 B and 1 KB targets both snapped to the same 3.3 KB block, because that block is long.

What the numbers say:

- pulldown's full parse is **≤ 2.7 ms p99 at 1 MB** and **about 12-16 ms at 5 MB**.
- A region reparse of a typical window (one to a few blocks, ≤16 KB) is **≤ 30 µs**. That is about 100×
  cheaper than a 1 MB full parse and leaves the frame budget to layout.
- These timings exclude consuming the events into pile's block model. [INFERENCE] That is O(events) and of the
  same order as the parse.

---

## 5. Region reparse design for pile-markdown (pulldown-cmark as the window parser)

### 5.1 Hazards: what makes a reparse window unsafe (spec and probe evidence)

| Hazard | Spec / evidence | Direction | Handling |
|---|---|---|---|
| Unclosed fenced code swallows to the end of its container or the document | "If the end of the containing block (or document) is reached and no closing code fence has been found, the code block contains all of the lines after the opening code fence" (CommonMark `spec.txt:1958-1964`); probe: `3..15` swallows `\n\nb\n` | forward, unbounded | extend E (the end of the reparse window) until the fence closes, or to EOF |
| HTML blocks of types 1-5 (`<script`/`<pre`/`<style`/`<textarea`, `<!--`, `<?`, `<!X`, `<![CDATA[`) end only at their end condition, else at the end of the document or container | `spec.txt:2366-2372`, `:2808-2811`; probe: `<!--` block `0..10` swallows the blank line | forward, unbounded | same as fences |
| HTML types 6-7 end at a blank line; type 7 cannot interrupt a paragraph | `spec.txt:3025`; probe: `<div>` block ends before the blank | forward, local | covered by the blank-line rule |
| Paragraph continuation and lazy continuation | `spec.txt:4816-4821` | forward, one line | E must not follow an open paragraph without a blank line |
| Setext underline turns the paragraph above into a heading | probe: `para\n===` → `Heading 0..9`; `spec.txt:1050` | **backward**, one block | the start S (the beginning of the window) backs up over blocks that aren't blank-separated |
| Table header and delimiter (the delimiter turns the previous line into a header; a table can interrupt a paragraph) | probe "table after para": `foo` paragraph, then `Table 4..34`; GFM: "broken at the first empty line, or beginning of another block-level structure" (`gfm_table.txt:95`) | backward one line; forward until blank | same as setext; a table must be blank-terminated |
| Indented code spans blank lines | `spec.txt:1906-1910`; probe: `a\n\n    b` → one block `4..13` | forward across blanks | E's line indent must be < 4 if the last block is indented code; S backs up over a previous indented code block |
| Lists span blank lines, and **tight/loose is decided by any item** | `spec.txt:5240-5243`; probe: `- a\n- b\n\n- c` gives every item `Paragraph` (loose); without the blank there are no paragraph events | backward and forward over the whole list | the window always contains whole top-level lists; S backs up over a preceding list |
| Link reference definitions affect every reference anywhere ("before or after the links that use them"; first wins) | `spec.txt:3170-3177`, `:3323`; `firstpass.rs:475`; Phase 2 resolves after all definitions are seen (`spec.txt:9605-9612`) | global | broken-link callback plus document-level definition table; full reparse when the effective table changes |
| GFM footnote existence (`[^x]` needs a definition) | `parse.rs:849-851`; probe | global | document-level footnote table; widen or fall back (§5.4) |
| pulldown YAML metadata at any block start with lookahead to EOF | `firstpass.rs:413-427`, `scanners.rs:817-855`; probe `3..21` | **unbounded lookahead** | disable it; pile scans frontmatter at byte 0 only |
| `$$` display math | probe: pulldown's MATH is inline-only, so `$$\na\n\nb\n$$` is two paragraphs | none (pulldown) | if pile wants Typora block math (`$$` spanning blank lines), it needs its own block construct, and that is another "swallows forward" kind [INFERENCE] |

### 5.2 The soundness argument (what makes a window safe)

CommonMark block parsing is a line-by-line state machine (`spec.txt:9463-9470`, Phase 1). The state at a line
start is the stack of open containers plus the open leaf. pulldown has no further lookahead once YAML metadata is
off. [INFERENCE from the firstpass.rs structure. The one-line lookaheads (table delimiter, setext) are inside an
open paragraph.]

Define a line start as **fresh** when that state is empty: no container open and no leaf open that the line could
continue. Then:

- **(S) Window start.** If S was a fresh boundary in the old parse and every edit is at or after S, then nothing
  before S changes. Block parsing is left-to-right, and pulldown's only backward effects (setext, table header,
  paragraph interruption, list looseness) all stay inside the block that contains the affected line.
  - S must therefore start a top-level block that is not glued to its predecessor (preceded by a blank line, or at
    0), and whose predecessor can't absorb a changed first line. That rules out a predecessor that is a list or
    indented code. This is Lezer's `NotLast` (`markdown.ts:1819-1821`).
- **(E) Window end.** Suppose E is a top-level block start in the **old** parse. Then the old parse opened a new
  block at E from a fresh state: the previous block either ended before E or was closed by E's line
  interrupting it. In both cases the old parse of `[E, ∞)` is a function of `text[E..]` alone.
  - If the **new** parse of `[S, E)` also leaves a fresh state at E, then the new parse of `[E, ∞)` is identical
    to the old one shifted by Δ, because the text is unchanged after the edit.
  - Global inline dependencies (reference definitions, footnote definitions) are the only exception, and they are
    handled separately.
- **New-parse freshness at E is decidable from the new window alone**, by the kind of the last top-level block
  `B` in the slice parse:
  - `B` ∈ {ATX heading, setext heading, thematic break, **closed** fenced code, **closed** HTML type 1-5}: fresh
    regardless of what follows. These blocks end on their own last line.
  - `B` ∈ {paragraph, table, block quote, HTML type 6-7}: fresh iff the line before E is blank. A blank line ends
    them, and lazy continuation can't cross one.
  - `B` = list: fresh iff the line before E is blank **and** E's line has indent 0 and is not a list-item start.
    E's line could otherwise be a list item (`[-+*]` or `\d{1,9}[.)]` followed by space, tab or EOL) or
    indented continuation content.
  - `B` = indented code: fresh iff E's line has indent < 4.
  - `B` = unclosed fence, unclosed HTML type 1-5, or pile's own `$$` block if added: never fresh, so E is EOF.
- "Closed" is checked syntactically on `B`'s last line: a matching fence of the same character and at least the
  opening length; the HTML end-condition substring.

### 5.3 Algorithm (top-level block granularity)

The model: `Doc { text: Rope, frontmatter: Option<Range>, blocks: SumTree<TopBlock> }`. Each
`TopBlock { len, kind, closed: bool, events/inline spans … }` stores **relative lengths**, so offsets after an edit
shift in O(log n). A `Vec` with absolute offsets is O(#blocks) per keystroke. [INFERENCE: tens of thousands of
blocks at 5 MB, so microseconds, but the cost grows without bound.]

```
on edit(old_range → new_len):
  1. Frontmatter: if the edit touches [0, frontmatter.end + 1), re-scan frontmatter at byte 0
     (own scanner: '---' line, closing '---'|'...' line). base = frontmatter.end or 0.
  2. S: i = index of the old top block containing line_start(old_range.start),
        or the last block starting before it if the edit is in an inter-block gap.
        while i > first and (line before blocks[i].start is not blank
                             or blocks[i-1].kind ∈ {List, IndentedCode}):  i -= 1
        S = blocks[i].start   (≥ base)
  3. E: j = first old block with start ≥ old_range.end AND whose preceding line
        lies wholly after the edit; candidate E = blocks[j].start + Δ (or doc end).
  4. loop:
        events = pulldown(new_text[S..E], opts − YAML_METADATA,
                          callback = |link| doc_refdefs.lookup_excluding(S..E_old, link))
        B = last top-level block of events
        if B is an unclosed fence / HTML 1-5:  E = doc_end; continue (at most once)
        if fresh(B, new_text, E): break
        j += 1; E = blocks[j].start + Δ        (or doc_end)
  5. Globals (§5.4) may force step 4 to be redone with S = base, E = doc_end.
  6. Splice blocks[i..j] ← new blocks (ids reused by content-hash match, the rest fresh);
     emit a ChangeSet { replaced old [S..E_old) → new [S..E) , blocks i..j' } for layout.
```

- Step 4 normally runs once. Re-running it from S is O(window) per retry. Advancing over an unbroken run of
  non-blank-separated paragraphs plus a list is bounded by the document. [INFERENCE] A cheaper variant: parse
  `[S, E')` directly, where E' is the next blank-preceded old boundary, since only those can pass the
  paragraph, table and list tests.
- **Worst case** is `[base, EOF)`, which is a full parse: 2.5 ms p50 at 1 MB, 11.4 ms at 5 MB.
- **Typical case:** one top-level block plus its predecessor. Typing inside a 20 KB list reparses the whole list,
  about 30 µs.

### 5.4 Document-global tables

- **Reference definitions.**
  - Keep `refdefs: BTreeMap<offset, (UniCase label, LinkDef)>`, filled from each window parse's
    `reference_definitions()` (spans offset by `+S`).
  - The *effective* map is the first definition per label.
  - After a window parse, compute the effective-map delta. **If any label's effective definition changed** (added,
    removed, or its URL or title changed), reparse all blocks whose text contains `[`. [INFERENCE: any block may
    reference the label.]
  - Simplest correct implementation: a full reparse. Editing a definition line is rare, and it costs at most one
    full parse.
  - **Precedence check:** if the window defines a label that also has a definition before S, the window's events
    are wrong (local first-wins). Repair by full reparse.
  - Label normalisation for the callback lookup must match pulldown's `UniCase`/whitespace folding
    (`parse.rs:2199-2203`). The oracle catches mismatches.
- **GFM footnotes.** pulldown offers no callback.
  - Option A: use `ENABLE_OLD_FOOTNOTES`, which doesn't check definitions, and resolve existence in pile's own
    layer (render undefined ones as text).
  - Option B: if the window text contains `[^` and footnotes are on, widen to a full parse.
  - Recommendation: A [INFERENCE: it keeps footnotes local, and pile renders them itself anyway]. The oracle must
    then run with the same option.

### 5.5 Invariants to make bad states inexpressible (pile-markdown types)

- `BlockBoundary(usize)` can only be constructed by the block index. It is a byte offset just after a line ending,
  at a top-level block start. `fn parse_window(text, S: BlockBoundary, E: BlockBoundary)` won't accept arbitrary
  offsets.
- **Frontmatter isn't a pulldown option:** `ParseConfig` has no metadata flag. The `Options` value is built in one
  place with `YAML_STYLE_METADATA_BLOCKS` structurally absent.
- `TopBlock` covers `[start, next.start)`, so blocks **tile** the document after `base`, with no gaps. Inter-block
  blank lines belong to the preceding block's tail. pulldown's own block ranges are inconsistent (lists include
  trailing blanks, paragraphs don't), so they are normalised at ingest.
  - `debug_assert!(blocks tile [base, len))` after every splice.
- Event ranges are stored relative to the block start. Every stored range must lie within its block; this is
  asserted at ingest.
- Gaps pulldown leaves (table delimiter row, reference definitions, list markers, emphasis markers) become explicit
  **marker spans** at ingest, so the decoration layer never infers syntax from gaps.

### 5.6 Verification: differential oracle and fuzzing

- **Oracle.**
  - `fn check(doc) { assert_eq!(normalize(incremental.events()), normalize(full_parse(doc))) }`, comparing
    `(Event, Range)` sequences.
  - `normalize` maps `LinkType::*Unknown` to known types and prefixes frontmatter as pile emits it.
  - It runs after **every** edit in tests, and in debug builds behind a feature. This is the pattern of Lezer's
    `compareTree(inc, full)` (`test/test-incremental.ts:73-77`).
- **Locality floor.** Like Lezer's `overlap()` assertions (`:63-71`, `:86-90`, `:141-146`): for single-character
  edits in a paragraph of a large document, assert that the reparsed window is no bigger than the edited block
  plus its predecessor. That catches accidental widening (cf. Lezer 1.6.3's fix).
- **Exhaustive spec sweep.** For each of the 652 CommonMark and GFM examples
  (`pulldown-cmark/third_party/...`), each byte offset, and each token in the hazard alphabet: insert, and delete
  one character, then run the oracle. That is about 20k documents times about 20 tokens. Cheap.
- **Hazard alphabet.** Extend Lezer's `"\n>x-"` (`:119-124`) with:
  - fences and code-like lines: "```", "~~~", "    ", "\t"
  - HTML: `<!--`, `-->`, `<div>`, `<script>`
  - list starts: `- `, `* `, `1. `, `2) `
  - containers and tables: `> `, `|`, `|---|`
  - underlines and rules: `---`, `===`
  - references and footnotes: `[a]: /u`, `[a]`, `[^a]`, `[^a]: x`
  - math: `$$`
  - line endings: `\n\n`, `\r\n`, `\r`
- **cargo-fuzz target.** Input is `(seed: Vec<Token>, edits: Vec<(pos, del, Vec<Token>)>)`; apply the edits one by
  one, run the oracle after each, and save failures as named regressions. Also run a corpus pass: 905 real
  documents times random edit scripts.
- **Parser robustness.** Fuzz `into_offset_iter` alone (in the style of the pulldown `fuzz/` targets) to find
  panics like #1129 before users do. Port the upstream `dos-fuzzer` idea: time `n` versus `2n` repetitions and
  fail on super-linear growth.
- **Range goldens**, comrak-style: one golden case per event kind with all of pile's options on, enforced
  exhaustively by a `match` on our span-kind enum (`comrak/src/tests/sourcepos.rs:520-646`). Run on every
  pulldown bump.

### 5.7 Alternatives considered

- **Full reparse on every keystroke.**
  - Measured: 0.2 ms at 100 KB and 2.5 ms at 1 MB, fine for parse alone. But it re-derives every block, so every
    block's identity and layout cache must be diff-matched each keystroke. It also leaves no headroom at 5 MB
    (11-16 ms).
  - Keep it only as the oracle and as the widen-to-EOF fallback.
- **@lezer/markdown-style node reuse inside containers** (finer than top-level).
  - It would require pile's own block parser with a context hash.
  - Gain: lists larger than about 20 KB. Cost: owning a CommonMark block parser.
  - Rejected for v1 [INFERENCE]. pulldown reparses a 16 KB window in 24 µs, so top-level granularity is cheap.
- **tree-sitter-md**: it is incremental, but its README says it is "not recommended … where correctness is
  important" (`docs/research/editor-crates.md:68`).
- **comrak**: about 3× slower, line:col positions, BSD-2 licence. Better extension coverage, but not needed for
  the window parser.
- **markdown-rs**: super-linear (measured 2.5 s at 5 MB) and stale since 2025-04.

---

## 6. Recommendation

**Parser: pulldown-cmark, pinned `=0.13.4` (MIT), used as a *window parser*, not a document parser.**

- It is the fastest option measured here: 415-566 MB/s full parse on the M4, against 118-197 for comrak and 2-14
  for markdown-rs, which is also super-linear.
- It passes 652/652 CommonMark 0.31.2 examples **with extensions enabled** (`tests/lib.rs:24-62`).
- It gives byte ranges and a broken-link callback for reference definitions outside the window.
- Weaknesses: thin offset tests (§2.2), an open panic (#1129, reproduced), and YAML metadata that swallows content
  with lookahead to EOF. So pin exactly, own the range goldens, and fuzz.

**Options:**

- TABLES | TASKLISTS | STRIKETHROUGH | MATH (+ OLD_FOOTNOTES if footnotes are wanted).
- **Never** YAML_STYLE_METADATA_BLOCKS: frontmatter is pile's own byte-0 scan.

**Incremental strategy: top-level-block windows (§5.3).**

- S backs up to a blank-separated top-level boundary whose predecessor isn't a list or indented code.
- E is the first old top-level boundary after the edit at which the new parse is *fresh*, per the rules in §5.2.
- Unclosed fences and HTML types 1-5 widen to EOF.
- A change to the effective reference-definition table, or a window that redefines an earlier label, forces a full
  parse.
- Blocks are stored with relative lengths in a SumTree (the Apache-2.0 `gpui-pre-sum-tree`), so the suffix shift
  is O(log n).
- Every edit in tests and fuzzing is checked against a full parse (the differential oracle), with reuse-ratio
  floors, as in Lezer.

**Budgets this implies (M4, release):**

| Case | Window | Measured cost | Budget to enforce |
|---|---|---|---|
| Typing in a paragraph, heading or table (one block plus predecessor) | ≤ 16 KB | 6-24 µs (p99 ≤ 27 µs) | ≤ 50 µs |
| Typing inside a long top-level list | the whole list, typically < 100 KB | ≤ about 0.2 ms | ≤ 0.5 ms |
| Unclosed fence typed mid-document, or a reference-definition edit (widen to EOF / full parse) | up to the whole document | 2.5 ms at 1 MB, 11.4 ms at 5 MB (p50) | synchronous ≤ 1 MB; above ~2 MB the widened parse runs on a background task while stale blocks stay visible |
| File open | whole document | 0.2 ms at 100 KB, 2.5 ms at 1 MB, 12-16 ms at 5 MB (p99) | open synchronously ≤ 1 MB; larger files parse in the background |

At 120 Hz the frame is 8.3 ms, so parsing should never take more than about 1 % of it in the common case. The real
per-keystroke cost moves to event ingest and relayout of the changed blocks, which a later design must budget.
[INFERENCE]

---

## 7. Revisited after building E1 (2026-10-23)

E1's first build passed the oracle, the spec sweep and the fuzzers, but missed every speed budget. Before changing
anything we measured where the time goes and went back to the reference implementations. Four research passes (Lezer,
pulldown's own options, GFM bare-URL autolinks, URL paste in other editors) and a profile. Measurements are
best-of-N on the M4 with three fuzzers running, so ratios are reliable and absolute times are upper bounds.

### 7.1 Where the time went

| Measure (pile's docs, ~300 KB) | Result |
|---|---|
| Ingest vs pulldown alone, same window, 9 B to 21 KB | ingest is **4–6×** pulldown at every size: a per-byte cost, not a fixed one |
| Smallest window (`x\n`) | pulldown 0.21 µs, ingest 1.2–1.6 µs |
| `Syntax::update` minus the window parse | **5–8 µs** flat: rope line lookups ~11–15 %, `SumTree` slice/append ~13 %, malloc 26 % inclusive |
| Full-parse profile (samply, inline frames) | inline scans ~30 % (`==` scan and its per-line position tables ~20 %, `![[` scan 7.7 %, substring search ~5 %), pulldown ~30 %, event walk ~12 % |
| Tables | linear (0.8 KB 13 µs, 6 KB 85 µs ingest); the one 1 ms table seen earlier was scheduling noise |
| Window width | 27 of 81 paragraph keystrokes parsed more than block + predecessor; worst 21 KB (289 µs) |

§4's budgets were set from pulldown's time alone; converting its events into pile's blocks was marked
"[INFERENCE] … same order as the parse" (§4, last bullet) and never measured. It is not the same order: it is 4–6×.

### 7.2 Window: Lezer's bounded rule, and an exact end test

`@lezer/markdown` reuses old blocks at block starts only (`markdown.ts:705`, `reuseFragment` `:742-760`), and
`takeNodes` (`:1871-1906`) stops one line before the edit (`fragEnd = fragmentEnd - 1` when the fragment touches a
change, `:1872`) and drops the last taken block only if it is a `NotLast` kind: indented code, list, list item
(`:1819-1821`, trim at `:1888-1903`). It loses at most one block. pile's first build instead stepped back *while* the
predecessor was a list, indented code, definitions or blank, so a doc that alternates "**Label:**" paragraphs with
lists stepped back through the whole chain: the 21 KB windows.

- **Start (Lezer's rule restated for top-level blocks).** Keep every old block whose last non-blank line is at
  least two lines above the edit's first line (`E-2`: a block ending on `E-1` can be continued lazily, turned into a
  setext heading or table header by the edit). Of the kept blocks, drop the last one if it is a list or indented code
  (they continue across blank lines). The window starts at the first block not kept. At most two blocks step back.
  Reference definitions are a pile-only case (Lezer doesn't resolve references, `README.md:13-19`); a definitions
  block can sit in a list item after a blank line, so it is treated like a list here.
- **End (exact, replaces the per-kind `fresh()` rules).** Lezer needs no freshness predicate: the new parse itself
  says where it is at a block boundary, and reuse resumes only there (`advance`, `:685-735`). pile parses a text
  window, so it asks the same question of the window parse: an old block start `k` (mapped to the new text, its line
  wholly after the edit) is a valid end when the window parse, extended through `k`'s first line, *starts a top-level
  block exactly there*. CommonMark's block structure is decided line by line; the two look-behind constructs (setext
  underline, table delimiter row) can only make that line *more* of a block start, so "a block starts at `k` in a
  prefix parse" implies it does in the full parse, and every block before `k` is final [INFERENCE, checked by the
  oracle and the sweep]. Unclosed fences and HTML 1–5 need no special case: the line at `k` is inside them, so no
  block starts there. **One look-ahead the argument missed, found by the `edits` fuzzer:** a reference definition
  starting at `k` (`[` first on the line) is only recognised with the lines after it (a label or title can run on);
  cut after one line it reads as a paragraph that starts a block. Such a candidate is checked with its whole old
  block in the window (a definition ends at a blank line at the latest).
- **What testing added to Lezer's rule** (each a regression test): a block starting on the line just above the edit
  with no blank before it may have interrupted the kept block above (a table header, through its delimiter row),
  so that block is re-read too; a window that would begin with definitions starts one block earlier, since they
  join the block above; a line holding only a form feed is blank to pulldown at a block's start but continues a
  paragraph, so it counts as text when deciding what to keep.
- **Reference definitions are the one construct pulldown reads with look-ahead** (to the end of their paragraph:
  a label can span lines, a duplicate is reported nowhere, and the line after one may be the rest of the
  paragraph it opened or a new block depending on what follows). The `edits` fuzzer found seven cases, one per
  hour or so, each a different face of this. The rule that ended them: a window never starts or resumes at a line
  whose run of non-blank lines above contains a `[` (every definition starts with one; the run is read up to 64
  lines). The start steps back to the block holding the run's first line; a candidate there isn't accepted.
  Duplicates are handled exactly: the window parse is told which labels are defined before it and drops its own
  definitions of those (the full parse reports none), and a full parse runs only when the set of labels changes or
  the window now defines first a label a later block defined first.
- **Search.** One window parse checks every candidate inside it; grow the window by doubling (as now) so an unclosed
  fence costs O(log n) parses, and take the first accepted candidate.

Lezer's tests to port (`test/test-incremental.ts`): a 50× document with ">90 %" reuse (`:141-146`), "regular blocks
before a continuable block" with ">85 %" (`:200-204`, the regression for the 21 KB windows), continued list
(`:162-175`) and indented code (`:148-160`) across three blank lines, a fence at the document end reused after a
list edit (`:238-253`), and the named edits at `:99-117`.

### 7.3 Highlights and embeds: pulldown's own options

The vendored pulldown (`953e44a`) has `ENABLE_HIGHLIGHT` (`==text==`) and `ENABLE_WIKILINKS` (`[[…]]`, `![[…]]`).
Probed with pile's options plus both (all cases in pile's highlight and embed tests, plus Obsidian's edge cases read
from the Obsidian 1.14.4 app bundle: reading view `app.js`, Live Preview `lib/codemirror/markdown.js:693-716`):

- **Highlight** pairs on the emphasis delimiter stack (`parse.rs:1112-1118`), exactly two `=` (`firstpass.rs:1078`),
  with GFM `~~`'s flanking rules, so it nests properly with bold, code and links; `\==` escapes; the range covers both
  `==`. **It crosses soft line breaks, and so does Obsidian, in both views.** pile's rule "never crosses a line" was
  wrong. Only `===a===`-style runs differ from Obsidian, whose two views disagree with each other; comrak uses
  pulldown's rule. Costs nothing on ordinary text, ~13 % on text dense with highlights. `<mark>` stays inline HTML
  either way, so it remains pile's own form, now paired from `InlineHtml` events within one leaf block instead of a
  text scan.
- **Wikilinks**: `Start(Link|Image { link_type: WikiLink { has_pothole } })` over `[[`…`]]` (from the `!` for embeds),
  `dest_url` = the raw target before `|` (keeps `#fragment`, not trimmed); display children after `|`. Differences
  from Obsidian that pile checks after parsing: a target with a line break is not a link; targets are trimmed and lose
  one trailing `\` (`![[a.png\|100]]` in a table, Obsidian `app.js` `fd`); `![[note]]` is a note embed, not an image.
  Plain `[a]`, `[a][b]`, `[a](u)` parse unchanged; CommonMark examples 548, 559 and 590 change (doubled brackets).
- **A pulldown bug**, found by the probe: an embed followed by `](u)` becomes a Markdown image with the wrong target
  (`handle_wikilink` leaves the `![` opener on the link stack; `disable_all_links` skips image openers,
  `parse.rs:686-695`, `1989-1992`). A one-line fix after `parse.rs:1047` passes all 1,272 upstream tests. Goes
  upstream per `VENDOR.md`.
- Pile's own `==` and `![[` scanners cost 6–7.5 ms and 2.8–3.7 ms per MB, more than pulldown's whole parse.
- On Sahil's vault (1,555 notes): 159 `==` spans identical, 88 embeds identical; no wikilink spans lines.

### 7.4 Bare URLs: GitHub's autolink extension, inside pulldown's inline pass

The plan says pile reads GitHub's autolinks (`PLAN-editor.md` D24). Upstream pulldown has no such option (issue #518
"Full GFM Support" is open; #494's suggested post-pass over `Text` events breaks on underscores and links inside code
blocks, per its own thread).

- **Rules: cmark-gfm's `extensions/autolink.c`**, which comrak ports line for line (`comrak/src/parser/autolink.rs`):
  `www.`, `http(s)://`, `ftp://` (case-insensitive), and emails (plus `mailto:`/`xmpp:`); a valid domain (at least one
  dot for `www.`, no `_` in the last two labels, accepted past 10 dots, the fix for GHSA-29g3-96g3-jg6c); the URL runs
  to whitespace or `<`; trailing `?!.,:*_~'"` and `;` are trimmed, a trailing `&entity;` is cut whole, a trailing `)`
  goes while `)` outnumber `(`; nothing links while a `[` is open. The spec prose (`spec.txt:9014-9170`, 11 examples)
  is narrower than this code in places (`"https://x"` links; `http://x` needs no dot).
- **Placement: pulldown's inline pass 1**, as cmark-gfm does (`:` and `w` are special characters; the match reads the
  raw source and consumes the whole URL, so `_x_` inside it is never emphasis). Pass 1 already turns `<…>` into
  autolinks the same way (`parse.rs:460-490`), resolves code spans and HTML in source order, and knows whether a link
  opener is open (`link_stack`). A post-pass (Zed's `markdown/src/parser.rs:579-668` merges `Text` events and runs
  `linkify`) cannot recover a URL that pulldown already split into emphasis. Emails need the local part, which comes
  before the `@`: rewind over the raw bytes as comrak rewinds Text nodes (`inlines.rs:738-757`).
- pile's current scanner is a different dialect: no `www.`, `ftp` or emails, a stricter start boundary
  (`"https://x"` and `>https://x` don't link), `[]` balancing GitHub doesn't do, and it runs after pulldown so
  `http://a.b/_x_/c` keeps an emphasis span inside the link.
- Conformance: GFM examples 622–632 (Lezer numbering), comrak's `src/tests/autolink.rs` (paren balance, 100,000
  trailing `)` in under 1 s, brackets, the trigger matrix), Zed's "code blocks never autolink".

### 7.5 Pasting a URL: what other editors do

Verified in source or docs: Zed (`editor/src/clipboard.rs:215-227`, tests `editor_tests.rs:42957-43318`), CodeMirror's
`pasteURLAsLink` (`lang-markdown/src/index.ts:108-135`), GitHub (`paste-markdown`, 2021-11-10), VS Code
(`markdown.editor.pasteUrlAsFormattedLink`, default `smartWithSelection`), Obsidian 1.11 and 1.12.5 (release notes),
Notion, Bear, Craft.

- **Over a selection**, every one writes `[selection](url)`, in one undoable edit (⌘Z gives back the selected text,
  not the URL). Skipped when the selection is itself a URL (replace it), spans lines (VS Code), crosses markup or sits
  in code, a link, an image or HTML (CodeMirror's `nonPlainText`), or the clipboard is anything but one URL.
- **With nothing selected**, every editor that doesn't fetch pastes the URL bare (Zed, CodeMirror, GitHub, VS Code,
  Obsidian). None writes `<url>`. Bear, Craft, Notion and MarkText fetch the page title, a network call per paste.
  pile writes `[url](url)` instead (Sahil, 2026-10-24), so the link survives any Markdown tool.
- ⇧⌘V pastes plain everywhere (GitHub, Typora, Obsidian, Craft; ⇧⌥⌘V in Bear).
- No verified editor rewrites a *typed* URL in the source; Typora and GitHub only render it.
- Sahil's journal (651 files): 84 bare URLs, 91 inline links, 0 `<url>`.

### 7.6 What changes

1. Window start: Lezer's bounded rule. Window end: the exact block-start test, no `fresh()`.
2. `ENABLE_HIGHLIGHT | ENABLE_WIKILINKS`; delete pile's `==` and `![[` scanners; highlights may cross soft line
   breaks; wikilink post-checks; the embed fix in the vendored copy.
3. GitHub autolinks in the vendored pulldown's inline pass 1 (cmark-gfm's rules), as an option; delete pile's
   `bare_url` scanner.
4. `<mark>` paired from `InlineHtml` events.
5. Re-measure on a quiet machine; then set the budgets from what pile's whole pipeline costs, not pulldown's alone.
6. URL paste is a command in E2 (spec in `PLAN-editor.md` D16), called from the paste handler in E4.

### 7.7 After the changes: measured, and the budgets reset (2026-10-24)

Release build, M4, best of three per sample (other processes kept the load average near 4, and a single run's p99
measured the scheduler). `cargo bench -p pile-markdown --bench parse`, three runs:

| Measure | Before §7.6 | After | pulldown-cmark alone, pile's options |
|---|---|---|---|
| Keystroke in a paragraph, heading or table of 1 MB, p50 / p99 | 9 / 33 µs | 4.7–5.0 / 14.5–16.7 µs | — |
| Keystroke in a 150 KB list (a link and bold on every item), p99 | 2.6–2.9 ms | 0.98–1.16 ms | 0.60 ms |
| Full parse of 1 MB of pile's docs, p99 | 11–13 ms | 4.2–4.9 ms | 2.5–2.7 ms |

What the profile pointed at, in order (`samply`, inline frames):

1. **Window width** (§7.2): Lezer's bounded start rule and the exact end test; the widest keystroke window went
   from 21 KB to 6.8 KB.
2. **Collecting pulldown's events** into a `Vec` before walking them: about a tenth of a full parse in
   reallocation and copying, and half of all bytes allocated (12.4 MB for a 300 KB parse, now 5.7 MB, of which
   pulldown's own tree is 3.4 MB). The walk now consumes the iterator; escapes are found during it.
3. **pile's own `==` and `![[` scanners** (§7.3), about a third of a full parse: replaced by pulldown's options.
4. **Line starts** found with a byte loop (a tenth): `memchr2`.
5. **Block hashes** with std's SipHash (a twenty-fifth): foldhash, already in the graph through GPUI.
6. **The email pass** checked every text run for `@`: it now visits only the runs that hold one.

pulldown-cmark is now 62 % of a full parse; nothing of pile's own is over 6 %. The budgets in `PLAN-editor.md`
D21 were set from pulldown's time alone (§4); they are now set at twice what the whole pipeline costs:
keystroke p99 ≤ 50 µs, a 150 KB list ≤ 2 ms, a full parse ≤ 9 ms per MB. Sahil's largest note is 87 KB and the
99th percentile 22 KB (`notes-corpus.md`), so a list re-read in a real note stays under 0.2 ms.
