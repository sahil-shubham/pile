# Infra notes: rope, segmentation, macOS key bindings, AccessKit text, bidi

> Evidence for `docs/PLAN-editor.md` (2026-10-10). Clones are under `~/ref/` at the commits listed below.
> `/tmp/editor-plan/…` paths were scratch: the benchmark and AppKit probe sources are kept in `probes/` here.

Evidence for pile-markdown (no GPUI: buffer, changes, selection, commands, history) and pile-editor (GPUI view: layout, input, IME, a11y).
Machine: Apple M4, macOS 27.0 (26A428), rustc 1.98.1. Date 2026-10-10.

## 0. Sources read (clones under `~/ref/`, shallow)

| Repo | Commit read | Licence (from file) |
|---|---|---|
| cessen/ropey `master` (1.6.1 + 1 unreleased fix) | `1992665` 2026-09-09 | MIT (`Cargo.toml:9`) |
| cessen/ropey `2.x` (2.0.0-beta.1 + 29 unreleased commits), worktree `~/ref/ropey-2.x` | `dd48740` 2026-09-12 | MIT OR Apache-2.0 |
| nomad/crop | `291ebca` 2026-08-23 | MIT (`Cargo.toml:11`) |
| xi-editor/xi-editor (`rust/rope`, `docs/docs/rope_science_*`) | `a2dea30` 2023-08-14 | Apache-2.0 |
| unicode-rs/unicode-segmentation | `e77d186` 2026-10-08 | MIT OR Apache-2.0 |
| unicode-org/icu4x `components/segmenter` (sparse) | `1045db8` 2026-10-09 | Unicode-3.0 |
| servo/unicode-bidi | `9a8c7b0` 2026-09-15 | MIT OR Apache-2.0 |
| AccessKit/accesskit (HEAD is 0.25.1). **API facts below are from the versions pile resolves**: registry `accesskit-0.24.1`, `accesskit_macos-0.26.3`, `accesskit_consumer-0.38.0` (pile `Cargo.lock`) | `466e24e` 2026-10-04 | MIT OR Apache-2.0 (+ `LICENSE.chromium`, parts derived from Chromium) |
| emilk/egui (`crates/egui/src`, sparse) | `8f6d3d6` 2026-10-09 | MIT OR Apache-2.0 |
| linebender/parley | `46fcad3` 2026-10-09 | Apache-2.0 OR MIT |
| linebender/xilem (`masonry*`, sparse) | `271a27a` 2026-09-14 | Apache-2.0 |
| zed-industries/zed (existing clone; keymap only) | `f16f965` 2026-10-09 | GPL-3.0 (ideas only) |
| gpui-pre 0.3.8 / gpui-pre-macos 0.3.8 / gpui-bidi 0.1.1 | `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/…` (abbreviated `REG/` below) | Apache-2.0 / Apache-2.0 / MIT |
| macOS `StandardKeyBinding.dict` | `/System/Library/Frameworks/AppKit.framework/Resources/StandardKeyBinding.dict` (4551 B, 2026-09-03) | Apple system file (read only) |

Throwaway probes (all under `/tmp/editor-plan/`): `rope-bench/` (Rust), `seg-probe/*.swift` (a real `NSTextView`), `seg-probe/rs*` (Rust segmenters).

crates.io (API, 2026-10-10):

| Crate | Latest | Released | Licence | 90-day downloads |
|---|---|---|---|---|
| ropey | 1.6.1 stable / 2.0.0-beta.1 | 2023-10-18 / 2025-08-02 | MIT / MIT OR Apache-2.0 | 3.85 M |
| crop | 0.4.3 | 2025-04-25 | MIT | 163 k |
| xi-rope | 0.3.0 | 2019-06-29 | Apache-2.0 | 5.9 k |
| lapce-xi-rope | 0.4.0 | 2025-12-19 | Apache-2.0 | 40 k |
| unicode-segmentation | 1.13.3 (Unicode 18.0, `src/tables.rs:17`) | 2026-06-01 | MIT OR Apache-2.0 | 145 M |
| icu_segmenter | 2.3.0 | 2026-08-13 | Unicode-3.0 | 10 M |
| unicode-bidi | 0.3.18 | 2024-12-16 | MIT OR Apache-2.0 | 88 M |
| accesskit / accesskit_macos | 0.25.1 / 0.27.1 (gpui pins 0.24 / 0.26) | 2026-09-25 | MIT OR Apache-2.0 | 7.2 M |

---

## 1. Rope for pile-markdown

### 1.1 How each exemplar does it

**ropey 1.6.1 (char-indexed).**
- Edits take char indices: `pub fn insert(&mut self, char_idx: usize, text: &str)` (`ropey/src/rope.rs:343`), `remove(char_range)` (`:542`).
- Conversions go metric→metric: `byte_to_char` `:634`, `byte_to_line` `:653`, `char_to_byte` `:670`, `char_to_line` `:689`, `char_to_utf16_cu` `:706`, `utf16_cu_to_char` `:727`, `line_to_byte` `:745`, `line_to_char` `:763`. Byte→UTF-16 takes two hops through chars.
- Clone: `#[derive(Clone)] pub struct Rope { pub(crate) root: Arc<Node> }` (`src/rope.rs:81-84`). Docs: "Cloning `Rope`s is extremely cheap, running in `O(1)` time … data sharing between `Rope` clones" (`:69-80`).
- Chunks: nodes are sized so that "Node + Arc counters … be 1024 bytes" (`src/tree/mod.rs:34-37`).
- Lines: the default feature is `unicode_lines` (`Cargo.toml:16-18`). It counts VT, FF, NEL, U+2028 and U+2029 as line breaks, but CommonMark does not. To match CommonMark you must turn off default features and enable `cr_lines`.
- Maintenance: the README says "Ropey 1.x will continue to be maintained … but will no longer receive new features" (2.x `README.md`). The `master` branch has an unreleased fix, "Fix bug in std::cmp::Ord implementation" (`1992665`, issue #120 "`impl Ord for RopeSlice` is incorrect").

**ropey 2.0.0-beta.1 (byte-indexed).**
- CHANGELOG: "**Indexing is now byte based** … text insertion, text removal, and slicing are all done with byte indices" (`ropey-2.x/CHANGELOG.md:48`). "All indexing metrics other than byte index are now behind feature flags … only LF-CR lines are enabled by default" (`:51`).
- Edits: `insert(byte_idx, &str)` (`src/rope.rs:273`), `remove(byte_range)` (`:328`).
- Conversions are byte↔metric, O(log N): `byte_to_utf16_idx` / `utf16_to_byte_idx` (`src/shared_impl.rs:383,418`, behind `metric_utf16`), `byte_to_line_idx(i, LineType)` / `line_to_byte_idx` (`:463,520`), `byte_to_char_idx` (`:318`). Boundary helpers: `is_char_boundary` and `floor_char_boundary` (`:116,137`).
- `LineType::{LF, LF_CR, Unicode}` (`src/lib.rs:250-275`). `LF_CR` (LF, CR, CRLF) is exactly CommonMark's definition of a line ending.
- Clone: `#[derive(Clone)] pub struct Rope { root: Node, root_info: TextInfo, byte_range: [usize; 2] }`, where `Node::{Internal(Arc<Children>), Leaf(Arc<Text>)}` (`src/rope.rs:86-107`, `src/tree/node.rs:17-20`). Copy-on-write goes through `Arc::make_mut` (`node.rs:88,137,152`). Doc: "Cloning `Rope`s is extremely cheap, running in `O(1)` time" (`rope.rs:86`).
- `extra::ropes_are_instances(a, b)` (`src/extra.rs:46`) checks for a shared root. That gives a cheap "did this transaction change the text?" test for undo dedup.
- Chunks: `MAX_CHILDREN = 16`, `MAX_TEXT_SIZE = 1024`, `MIN_TEXT_SIZE ≈ 480` (`src/tree/mod.rs:10-13`).
- Features: `default = ["metric_lines_lf_cr", "simd"]`, `metric_utf16`, `metric_chars`, … (`Cargo.toml:28-34`). gpui-base enables `metric_chars`, `metric_lines_lf`, `metric_utf16` (`pile-reimagined/vendor/gpui-base/Cargo.toml:115-121`). Cargo unifies features, so in pile's graph pile-markdown gets these too. The published crate must still declare its own features.
- Status: README: "currently in beta. It is not battle-tested like Ropey 1.x, and there may still be some minor breaking API changes" (`README.md:9`). 29 commits on `2.x` since beta.1 (2025-08-03) are unreleased, including:
  - "Fix some corner-case bugs related to split CRLF pairs … incorrect line reporting when a slice splits a CRLF pair; RopeBuilder wasn't correctly ensuring that CRLF pairs split across submitted chunks got merged" (`0f68735`, 2026-05-28);
  - "Fix panics in `try_slice()`" (`d910971`);
  - missing bounds checks in iterator constructors (`f562b46`, `3418ba4`).
- Open issues: 5 (`gh api repos/cessen/ropey`). Last push 2026-09-12.

**crop 0.4.3 (byte-indexed B-tree of gap buffers).**
- API: `byte_of_line` / `line_of_byte` (`src/rope/rope.rs:126,548`). `utf16_code_unit_of_byte` / `byte_of_utf16_code_unit` sit behind `utf16-metric` (`:781,164`; `Cargo.toml:33`). There is no char metric. Graphemes are behind the `graphemes` feature, which uses unicode-segmentation `GraphemeCursor` over chunks (`src/rope/iterators.rs:593-644`).
- Clone: `#[derive(Clone)] struct Rope { tree: Tree<16, GapBuffer>, has_trailing_newline }` (`rope.rs:21-25`). It uses its own `tiny_arc`. Docs: "`Rope`s use `Arc`s … so cloning them is extremely cheap" (`src/lib.rs:77-80`).
- Chunks: leaf `GapBuffer` `MAX_BYTES = 2048` (`gap_buffer.rs:25`), `ARITY = 16` (`rope.rs:16`).
- Line semantics differ from an editor's: "The final line break is optional and doesn't count as a separate empty line" (`rope.rs:493-524`; issues #20 and #21 are open). Only LF and CRLF are recognised. A lone CR is not a line break, but CommonMark says it is.
- **Data race in published 0.4.3**: commit `291ebca` (2026-08-23, unreleased) "Fix data race in concurrent `Rope` mutation". Before the fix, `is_unique()` did a `Relaxed` load with no `Acquire` fence (`src/tree/tiny_arc.rs` diff). That is exactly the pattern of a snapshot dropped on a background thread while the main thread mutates. 8 open issues, including #38 "Non-panicking UTF-16 support" and #11 `is_instance` (not implemented).

**xi-rope (Apache-2.0; upstream discontinued).**
- README: "The xi-editor project is currently discontinued … Lapce … spiritual successor" (`xi-editor/README.md:3`). The maintained fork is `lapce-xi-rope` 0.4.0.
- `Node<N>(Arc<NodeBody<N>>)` (`rust/rope/src/tree.rs:124`); `MIN_LEAF 511` / `MAX_LEAF 1024` (`rope.rs:34-35`).
- Metrics are generic: `count::<Utf16CodeUnitsMetric>(byte)` / `count_base_units` (`tree.rs:444,461`), `line_of_offset` / `offset_of_line` (`rope.rs:460,477`). LF only.
- It brings `Delta` / `Interval` / `Spans` / `Engine` (CRDT, `rust/rope/src/{delta,interval,spans,engine}.rs`). That is useful as a design reference for change mapping, but more than pile needs.
- Design rationale: rope science part 2: "By storing both metrics in each node in the b-tree, it's possible to convert between the two in O(log n) time … it's fairly rare to care about the number of code points" (`docs/docs/rope_science_02.md:21`). This is an argument for byte + UTF-16 metrics and no char metric.

### 1.2 Benchmark (`/tmp/editor-plan/rope-bench`, `cargo run --release`, 3 runs, ranges shown)

Method:
- Text: deterministic 1,048,581 bytes / 1,020,721 chars / 1,022,600 UTF-16 units / 16,722 LF lines. Words are mostly ASCII, with about 5 % `café 中文字 😀 naïve שלום`.
- Every rope gets the same 10k single-char inserts at random byte offsets (floored to char boundaries) and ends with identical text (asserted).
- **ropey 1 pays `byte_to_char` per op.** That is deliberate, because pile's native offsets are bytes (pulldown-cmark/tree-sitter).
- "clone+insert" keeps every pre-edit clone alive, as undo-by-snapshot would. Retained bytes are measured with a counting global allocator.

| rope | build 1 MB (min of 5) | insert / op | clone | clone+insert / op, 10k snapshots retained | byte→utf16 | utf16→byte | byte→line | line→byte |
|---|---|---|---|---|---|---|---|---|
| ropey 1.6.1 (+byte_to_char) | 0.21 ms | 203–215 ns | 3.6–3.7 ns | 857–923 ns · 41.0 MB (4.1 KB/snapshot) | 134–147 ns | 164–188 ns | 71–115 ns | 87–213 ns |
| ropey 2.0.0-beta.1 | 0.14 ms | 114–244 ns | 3.8–4.6 ns | 664–1409 ns · 38.8 MB (3.9 KB/snapshot) | 73–88 ns | 82–142 ns | 63–69 ns | 85–90 ns |
| crop 0.4.3 | 0.09–0.10 ms | 168–183 ns | 3.6 ns | 489–520 ns · 26.4 MB (2.6 KB/snapshot) | 91–95 ns | 107–111 ns | 89–94 ns | 105–109 ns |
| lapce-xi-rope 0.4.0 | 0.33–0.34 ms | 2080–2228 ns | 3.5–3.6 ns | 2037–2202 ns · 22.4 MB (2.2 KB/snapshot) | 127–132 ns | 310–318 ns | 56–58 ns | 100–101 ns |

Reading:
1. All four clone in O(1), about 4 ns (one atomic increment).
2. One edit after a clone path-copies about 2–4 KB at 1 MB, and the cost grows ~log N. Keeping a full rope per undo step costs about 4 MB per 1000 steps for a 1 MB note. For typical notes (<100 KB) it is smaller [INFERENCE: tree depth −1].
3. xi inserts are ~10× slower.
4. Every query is ≤ 0.3 µs. None of them is a bottleneck at keystroke rate.
5. Run-to-run noise on ropey 2 is ±2× (single-shot timings, no criterion). Treat differences under 2× as ties.

### 1.3 Invariants the exemplars enforce

- **Valid UTF-8 by construction.** Ropey 2 indexing asserts char boundaries. My first bench run panicked with "byte index is not on a char boundary" at a stale offset, so the panic-on-misuse is real. `#[track_caller]` with `assert!(byte_idx <= self.len())` is at `shared_impl.rs:383-386`.
- **CRLF never split inside a leaf boundary.** Ropey 2's `RopeBuilder` and slices have had bugs here (`0f68735`).
- **Tree balance.** Asserted in debug builds: ropey 2 has a compile-time assert on min/max text size (`d1b4af8`, `85d76de`). crop has `assert_invariants()` (`rope.rs:28-55`).
- **Thread-safe sharing.** `Arc`-based, `Send + Sync`. crop had it wrong until `291ebca`.
- **Fuzzing.** Small-chunk builds exist for tests and fuzzing: ropey `small_chunks` feature with 15-byte leaves (`ropey-2.x/src/tree/mod.rs:17-20`), crop `small_chunks` / `arity_4` / `fuzzing` cfgs (`gap_buffer.rs:17-25`, `rope.rs:12-16`). pile-markdown's property tests should run against tiny chunks too.

### 1.4 What it implies for pile-markdown

- **Use byte offsets as the single coordinate system** (`usize` newtype `ByteOffset`). UTF-16 exists only at the IME/AccessKit/macOS boundary. That boundary is gpui's `EntityInputHandler`, whose ranges are UTF-16: `bounds_for_range(range_utf16, …)` (`REG/gpui-pre-0.3.8/src/input.rs:68-70`, `:162-164`). Char indices appear nowhere. This rules out ropey 1 as an API shape (every edit would convert) and matches xi's argument.
- **Line metric = LF_CR** (CommonMark). crop (no lone CR, trailing newline not a line) and ropey 1 defaults (Unicode lines) disagree with CommonMark.
- **Immutable states and undo.** `Rope::clone` is O(1) in all candidates, so an `EditorState { text: Rope, selection, … }` value type is cheap. Undo can store either (a) inverse change sets (CodeMirror model; small) or (b) whole snapshots (simplest; ~4 KB per step at 1 MB, measured). Prefer (a) plus periodic snapshots. That is a decision for the history design, not the rope.
- **Do not expose the rope type in pile-markdown's public API.** Ropey 2 is beta with "minor breaking API changes" possible (`README.md:9`). A `pub struct Text(ropey::Rope)` with the ~15 methods pile needs isolates semver. If ropey 2.0 final or crop 0.4.4 changes things, only one module moves.
- **Version pin.** gpui-base pins `ropey = "=2.0.0-beta.1"` (`vendor/gpui-base/Cargo.toml:115-121`). pile-markdown should use the same exact pin so one copy is in the graph. A crates.io consumer without gpui-kit just gets the beta. Pile cannot pick up the 29 unreleased fixes without a new ropey release, because a git dependency is not publishable.
- **Mitigations for beta.1's known bugs:**
  - build ropes with `Rope::from_str` (not chunked `RopeBuilder`);
  - do line queries on the `Rope`, not on slices that may cut a CRLF;
  - never call `try_slice` with out-of-range input;
  - add property tests with CRLF-heavy text.

### 1.5 Pitfalls observed

- Ropey 1 `Ord` bug (#120), fixed on master only.
- crop data race (`291ebca`), fixed on main only.
- Ropey 2 CRLF and slice panics, fixed on 2.x only.
- crop trailing-newline line counting (#20, #21).
- Ropey's README says ropes are not good for "texts smaller than a couple of kilobytes … Ropey allocates space in kilobyte chunks" (`README.md`). That is acceptable: a minimum of 1 KB per note.

---

## 2. Grapheme and word segmentation

### 2.1 Crates

- **unicode-segmentation 1.13.3** (UAX #29, Unicode 18.0 tables, `src/tables.rs:17`).
  - `grapheme_indices(is_extended)` (`src/lib.rs:115`), `split_word_bound_indices` (`:192`), `unicode_word_indices` (`:161`).
  - `GraphemeCursor` for chunked text (`src/grapheme.rs:190`).
  - Already in pile's graph (1.13.3 via gpui-base, `Cargo.lock`). Binary cost: 409 KB for a stripped probe binary (`seg-probe/rs-uax`).
- **icu_segmenter 2.3.0** (Unicode-3.0 licence: permissive, attribution required).
  - Constructors: `WordSegmenter::new_auto` (LSTM for SE Asian + dictionary for CJ, `components/segmenter/src/word.rs:283-320`), `new_dictionary` (`:430-455`), `new_lstm` (`:388`; its doc admits "We aren't able to find a suitable breakpoint in Chinese/Japanese"), `new_for_non_complex_scripts`.
  - `iter_with_word_type()` / `is_word_like()` (`word.rs:91-134`).
  - Data sizes (`icu_segmenter_data-2.3.0/data/`): dictionaries 5.2–5.5 MB of baked source each, LSTM 0.9 MB.
  - Stripped probe binaries: non-complex only **393 KB**; `new_dictionary` **4.2 MB**; `new_auto` **4.6 MB**.

### 2.2 Ground truth: what a real `NSTextView` does (macOS 27, `seg-probe/probe.swift`, `del.swift`, `nw.swift`, `bs.swift`, `line.swift`)

Segments are shown as `[…]`; ⌥→ shows the text between successive caret stops starting from 0.

| sample | ⌥→ (`moveWordRight:`) | double-click (`selectionRange(forProposedRange:granularity:.selectByWord)` = `NSAttributedString.doubleClick(at:)`) | ⌥⌫ from end (`deleteWordBackward:`) removes |
|---|---|---|---|
| en `Hello, world! It's e.g. foo_bar 3.14 well-known` | `[Hello][, world][! It's][ e.g][. foo_bar][ 3.14][ well][-known]` | `[Hello][,][ ][world][!][ ][It's][ ][e.g][.][ ][foo_bar][ ][3.14][ ][well][-][known]` | `[foo_bar][e.g. ][It's ][world! ][Hello, ]` (en variant without 3.14) |
| md `**bold** \`code\` [link](http://x.com/a)` | `[**bold][** \`code][\` [link][](http][://x.com][/a][)]` | `[*][*][bold][*][*][ ][\`][code][\`][ ][[][link][]][(][http][:][/][/][x.com][/][a][)]` | — |
| ja `日本語のテキストを編集します` | `[日本][語][の][テキスト][を][編集][し][ます]` | `[日本語][の][テキスト][を][編集][し][ます]` | `[ます][し][編集][を][テキスト][の][日本語]` |
| zh `我们今天去北京大学` | `[我们][今天][去][北京大学]` | `[我们][今天][去][北京][大学]` | — |
| th `ภาษาไทยง่ายนิดเดียว` | `[ภาษาไทย][ง่าย][นิดเดียว]` | `[ภาษา][ไทย][ง่าย][นิด][เดียว]` | `[เดียว][นิด][ง่าย][ไทย][ภาษา]` |
| emoji `a é 👨‍👩‍👧 🇯🇵🇺🇸 b` | `[a][ é][ 👨‍👩‍👧 🇯🇵🇺🇸 b]` | `[a][ ][é][ ][👨‍👩‍👧][ ][🇯🇵][🇺🇸][ ][b]` | `[🇺🇸][🇯🇵][👨‍👩‍👧 ][é ][a ]` |

AppKit has **two word granularities**:
- **Movement** (`moveWordForward:`, ⌥→/⌥←) stops exactly at `CFStringTokenizer` `kCFStringTokenizerUnitWordBoundary` token ends. Measured, `nw.swift`: zh `[2,4,5,9]`, th `[7,11,19]`, ja `[2,3,4,8,9,11,12,14]`; identical in all four samples.
- **Selection and deletion** (double-click, ⌥⌫) use the finer `doubleClickAtIndex:` / `nextWordFromIndex:forward:` segmentation. For zh, `nextWord` gives `[2,4,5,7,9]`, so 北京|大学 are split.

The CF header says WordBoundary "can be used in double click detection and whole word search. It is locale sensitive" (`MacOSX.sdk/…/CFStringTokenizer.h:76-80`). Its compound-token/sub-token API (header lines 1-20) explains the split [INFERENCE: double-click = sub-tokens].

Word motion shape, Latin:
- ⌥→ skips separators, then stops at the **end** of the next word.
- ⌥← skips separators backwards, then stops at the **start** of the word.
- ⌥⌫ deletes from the caret to the ⌥← target, so trailing punctuation and space go with the word (`[e.g. ]`).
- Inside-word punctuation follows UAX #29: `It's`, `e.g`, `foo_bar`, `3.14`, `x.com` are single words; `well-known` splits at `-`.

**Backspace (`deleteBackward:`) is not uniformly grapheme-cluster deletion** (`bs.swift`, code points removed per press):
- Whole cluster: `e+◌̣+◌̂` → `[U+0065 U+0323 U+0302]`; `и+◌̆`; `👍🏽`; keycap `1️⃣`; family emoji; flags; decomposed Hangul `한` → one press.
- **One code point per press**:
  - Arabic `ب+◌َ` → `[U+064E][U+0628]`;
  - Hebrew niqqud;
  - Devanagari `कि` → `[U+093F][U+0915]`;
  - Bengali `ক্ষ` → three presses;
  - Tamil, Khmer, Lao, Myanmar;
  - Thai `กี่` → `[U+0E48][U+0E35][U+0E01]`.
- ⌃⌫ (`deleteBackwardByDecomposingPreviousCharacter:`) always removes one code point (`é` → `[◌́][e]`, Hangul → three jamo).
- **Caret movement (→) is per extended grapheme cluster** in all scripts. Devanagari `[न][म][स्ते]` uses the Unicode 15.1 conjunct rule GB9c.

### 2.3 How the Rust segmenters compare (`seg-probe/rs`, same strings)

- **Latin, markdown, Hebrew, Devanagari, emoji:** `split_word_bound_indices` (UAX #29) produces **exactly** AppKit's double-click segmentation for every sample above. icu_segmenter gives the same result in all modes. Graphemes from both crates match AppKit's → stops in every script tested.
- **Chinese:** UAX #29 = one ideograph per word (`[我][们][今]…`). ICU dictionary = `[我们][今天][去][北京][大学]` = **AppKit double-click exactly**.
- **Thai:** UAX #29 = one grapheme per "word" (`[ภ][า][ษ]…`, useless). ICU dictionary = `[ภาษา][ไทย][ง่าย][นิด][เดียว]` = **AppKit double-click exactly**. ICU auto (LSTM) = `[ภาษา][ไทย][ง่าย][นิดเดียว]`.
- **Japanese:** UAX #29 = per-kanji, katakana run kept. ICU = `[日本語][の][テキスト][を][編集][しま][す]`. That is AppKit double-click except the last two (`[し][ます]`).
- Quirk: ICU `is_word_like()` returned false for the first word `नमस्ते` but true for `दुनिया`. Observed and unexplained; do not rely on `WordType` for Indic.

### 2.4 Known bugs (unicode-segmentation)

`GraphemeCursor` (chunked API) has open correctness and panic issues:
- #115 "`next_boundary()` returns incorrect boundary" (regional indicators fed one per chunk);
- #139 "`is_boundary` returns wrong value inside emoji when chunked one codepoint at a time";
- #135 panic at chunk end;
- #170 "Some panics found in GraphemeCursor" (afl, 1.13.2);
- #20 forward/reverse word iterator mismatch.

Issue #83 "Word navigation" says that `split_word_bound_indices` alone does not give editor word motion; you still need the "skip separators" layer, which is what AppKit does.

### 2.5 Recommendation for pile-markdown / pile-editor

- **Never segment across rope chunks.** Segment the block's text as one contiguous `&str` (a block or line is bounded; copy into a scratch `String` if it spans chunks). This avoids every `GraphemeCursor` bug above. ICU takes `&str` too.
- **Caret ←/→, selection extension, hit-test snapping:** extended grapheme clusters (unicode-segmentation 1.13 `graphemes(true)`). This matches AppKit everywhere tested.
- **Backspace:** delete the previous grapheme cluster, **except** when the cluster's base is in a decompose-on-backspace script, where you delete the last code point. Observed scripts: Arabic, Hebrew, Devanagari, Bengali, Tamil, Thai, Lao, Khmer, Myanmar. The exact set beyond these is [INFERENCE]. Needs a Script property lookup (`unicode-script` or `icu_properties` — not evaluated). Forward-delete (fn-⌫) and ⌃⌫ should be specified the same way.
- **Word ops (⌥←/⌥→, ⌥⌫/⌥⌦, double-click):** put a `WordBreaker` trait in pile-markdown with two queries, `motion_boundaries` and `selection_word_at`, so that pile-editor can honour AppKit's two granularities. Default implementation: UAX #29 via unicode-segmentation plus the AppKit "skip separators" rule. That has exact parity for Latin, markdown punctuation, Hebrew, Devanagari and emoji. For CJK/Thai, choose one of:
  - (a) an optional `icu-dictionary` feature (icu_segmenter `new_dictionary`, **+~3.8 MB binary**); it matches AppKit double-click for zh/th and nearly for ja;
  - (b) a pile-editor macOS implementation calling `CFStringTokenizer` (exact AppKit parity, 0 MB, macOS only) for spans that contain complex-script characters. This is a design proposal [INFERENCE: CoreFoundation is already linked by gpui-pre-macos].
- **AccessKit `word_starts` must come from the same `WordBreaker`.** AccessKit says users "will get unpredictable results if the word boundaries exposed by the accessibility tree don't match the editor's behavior" (`REG/accesskit-0.24.1/src/lib.rs:2048-2072`).

---

## 3. macOS standard text key bindings and GPUI 0.3.8 delivery

### 3.1 `StandardKeyBinding.dict` (decoded with `plutil` + `jq`; `noop:` entries omitted)

Legend: ⌃ ctrl, ⌥ opt, ⌘ cmd, ⇧ shift; an uppercase letter after ⌃ means ⌃⇧. "line" means the **visual (soft-wrapped) line** and "paragraph" the hard line (verified, §3.2).

| Keys | Selector |
|---|---|
| ← → ↑ ↓ / ⇧ variants | `moveLeft:` `moveRight:` `moveUp:` `moveDown:` / `…AndModifySelection:` |
| ⌥← ⌥→ / ⌥⇧← ⌥⇧→ | `moveWordLeft:` `moveWordRight:` / `…AndModifySelection:` |
| ⌥↑ ⌥↓ | `[moveBackward:, moveToBeginningOfParagraph:]`, `[moveForward:, moveToEndOfParagraph:]` |
| ⌥⇧↑ ⌥⇧↓ | `moveParagraphBackwardAndModifySelection:` / `moveParagraphForwardAndModifySelection:` |
| ⌘← ⌘→ (and ⌃← ⌃→) / ⌘⇧← ⌘⇧→ (and ⌃⇧←→) | `moveToLeftEndOfLine:` `moveToRightEndOfLine:` / `…AndModifySelection:` |
| ⌘↑ ⌘↓ / ⌘⇧↑ ⌘⇧↓, ⇧Home ⇧End | `moveToBeginningOfDocument:` `moveToEndOfDocument:` / `…AndModifySelection:` |
| Home End PgUp PgDn (no modifier) | `scrollToBeginningOfDocument:` `scrollToEndOfDocument:` `scrollPageUp:` `scrollPageDown:` (scroll only, caret stays) |
| ⌥PgUp ⌥PgDn / ⇧PgUp ⇧PgDn, ⌃V | `pageUp:` `pageDown:` / `pageUpAndModifySelection:` …, `⌃v` → `pageDown:` |
| ⌃↑ ⌃↓ | `scrollPageUp:` `scrollPageDown:` (Mission Control usually captures these [INFERENCE]) |
| ⌃A ⌃E / ⌃⇧A ⌃⇧E | `moveToBeginningOfParagraph:` `moveToEndOfParagraph:` / `…AndModifySelection:` |
| ⌃F ⌃B ⌃N ⌃P / ⌃⇧ variants | `moveForward:` `moveBackward:` `moveDown:` `moveUp:` / `…AndModifySelection:` |
| ⌥⌃F ⌥⌃B / ⌥⌃⇧ | `moveWordForward:` `moveWordBackward:` / `…AndModifySelection:` |
| ⌫, ⌃H | `deleteBackward:` |
| ⌃⌫ | `deleteBackwardByDecomposingPreviousCharacter:` |
| fn-⌫ (⌦), ⌃D | `deleteForward:` |
| ⌥⌫, ⌥⌃⌫, ⌥⌃H | `deleteWordBackward:` |
| ⌥⌦ | `deleteWordForward:` |
| ⌘⌫ | `deleteToBeginningOfLine:` (visual line) |
| ⌃K | `deleteToEndOfParagraph:` (into the kill buffer) |
| ⌃Y | `yank:` |
| ⌃T | `transpose:` |
| ⌃O | `[insertNewlineIgnoringFieldEditor:, moveBackward:]` (open line) |
| ⌃L | `centerSelectionInVisibleArea:` |
| Return, Enter, LF | `insertNewline:`; ⌃Return → `insertLineBreak:`; ⌥Return → `insertNewlineIgnoringFieldEditor:` |
| Tab / ⇧Tab / ⌥Tab / ⌃Tab | `insertTab:` / `insertBacktab:` / `insertTabIgnoringFieldEditor:` / `selectNextKeyView:` |
| Esc, ⌘. / F5, ⌥Esc | `cancelOperation:` / `complete:` |
| ⌃' ⌃" | `insertSingleQuoteIgnoringSubstitution:` / `insertDoubleQuoteIgnoringSubstitution:` |
| ⌘⌃← → ↓ / ⌘⌥⌃← → ↓ | `makeBaseWritingDirection{RightToLeft,LeftToRight,Natural}:` / `makeTextWritingDirection…:` |
| ⌃/ | `insertRightToLeftSlash:` |

### 3.2 Semantics verified on a real NSTextView (`seg-probe/line.swift`, `kill.swift`)

Setup: a 160 pt wide view, caret inside "kappa" at 53 in a 93-char paragraph that wraps.

| Command | Result | Scope |
|---|---|---|
| ⌘← | caret → 51 | visual line |
| ⌃A | caret → 0 | paragraph |
| ⌘→ | caret → 73 | visual line |
| ⌃E | caret → 93 | paragraph |
| ⌘⌫ | removes 2 chars | visual line |
| ⌃K | removes 40 chars | paragraph |
| ⌃K, then ⌃Y at 0 | ⌃K leaves the general pasteboard unchanged ("CLIPBOARD"); ⌃Y re-inserts the killed text | separate kill buffer |
| ⌃T in `a|bc` | `bac` | — |
| ⌃O in `a|bc` | `a\nbc`, caret stays at 1 | — |

### 3.3 What GPUI 0.3.8 does with these keys

Read in `REG/gpui-pre-macos-0.3.8/src/window.rs` and `events.rs`.

1. **Registration.** The view class registers `performKeyEquivalent:` and `keyDown:` (`window.rs:136-141`), `insertText:replacementRange:` (`:258`) and `doCommandBySelector:` (`:278-279`).
2. **Plain non-printing keys go to the IME first.** In `handle_key_event` (`:2637-2776`), a keystroke with no `key_char` (arrows, ⌫, fn-⌫, Esc, Home…) and no ⌃/fn/⌘ is first sent to `[inputContext handleEvent:]` (`:2708-2725`). AppKit's `interpretKeyEvents` then resolves it through the key-binding dictionary to a selector and calls `doCommandBySelector:`. ⌥ and ⇧ variants follow this route too. The comment at `:2680-2692` says "The input handler may call `do_command_by_selector` if it doesn't know how to handle a key".
3. **The selector is discarded.** `do_command_by_selector` re-dispatches the **original keystroke** to GPUI's keymap: "We ignore which selector it asks us to do because the user may have bound the shortcut to something else" (`:3481-3497`). So `moveWordLeft:` arrives as keystroke `alt-left`, never as a command.
4. **⌃, ⌘ and fn chords skip the input context.** They are dispatched straight to the keymap (`:2737`). Unhandled key equivalents with modifiers return `NO` (`:2757-2761`). Other unhandled keys go to `handleEvent:` at `:2763-2766`, but `keystroke_for_do_command` was only set in the step-2 branch (`:2717`), so a resulting `doCommandBySelector:` finds `None` and does nothing (`:3486-3490`). **An unbound ⌃K, ⌃T, ⌃O or ⌃Y does nothing in a GPUI app** [INFERENCE from code paths; consistent with gpui-base binding ⌃A/⌃E itself].
5. **Key names.** fn-⌫ arrives as key `"delete"` (`events.rs:383`). The `function` modifier is dropped for function-key characters (`events.rs:354-356`), so bind `"delete"`, not `"fn-backspace"`. ⌫ is `"backspace"` (`:372`).
6. **Press-and-hold.** Handled at `:2742-2755` via `apple_press_and_hold_enabled`.
7. **User customisations are ignored.** `~/Library/KeyBindings/DefaultKeyBinding.dict` customisations are effectively ignored, because selectors are dropped and ⌃ chords never reach AppKit [INFERENCE].

### 3.4 What other GPUI code does

- **gpui-base `Input`** (`vendor/gpui-base/src/input/base/state.rs:135-307`) binds on macOS:
  - `cmd-backspace`, `cmd-delete`, `alt-backspace`, `alt-delete`, `ctrl-backspace` (as plain Backspace, which differs from AppKit's decompose);
  - `ctrl-a` / `ctrl-e` → `MoveHome` / `MoveEnd` (the same as `cmd-left`, i.e. **not** paragraph);
  - `ctrl-shift-a/e`, `alt-left/right`, `alt-shift-left/right`, `cmd-up/down`.
  - It has **no** ⌃F/⌃B/⌃N/⌃P/⌃K/⌃Y/⌃T/⌃O/⌃D/⌃H on macOS. `ctrl-f` and `ctrl-h` are non-mac Search/Replace (`:302,306`).
- **Zed** (`assets/keymaps/default-macos.json`, GPL, read for ideas) binds:
  - `ctrl-h` Backspace (`:61`), `ctrl-d` Delete (`:63`), `ctrl-t` Transpose (`:67`), `ctrl-k` `KillRingCut` / `ctrl-y` `KillRingYank` (`:68-69`), `ctrl-p/n/b/f` (`:94-98`);
  - `ctrl-a` → `MoveToBeginningOfLine { stop_at_soft_wraps: false }` (`:104`), which matches AppKit's paragraph semantics, while `cmd-left` uses `stop_at_soft_wraps: true` (`:103`);
  - `ctrl-alt-backspace` → subword delete (`:861`), which differs from AppKit's `deleteWordBackward:`.

### 3.5 Implications for pile-editor

- pile-editor must ship its own **macOS default keymap** that reproduces §3.1 as GPUI `KeyBinding`s (context e.g. `"PileEditor"`). Name the actions after the selectors (`MoveWordLeft`, `MoveToBeginningOfParagraph`, `DeleteToEndOfParagraph`, `Yank`, `Transpose`, `InsertNewlineIgnoringFieldEditor`…) so the mapping can be checked by a table-driven test against the decoded dict.
- The commands live in pile-markdown (pure). They need **visual-line vs paragraph** queries, so pile-markdown commands take a `LineGeometry` provider for "visual line" (soft wraps come from pile-editor layout). "Paragraph" = hard line in the block's source [INFERENCE: for Typora-style blocks, decide whether ⌃A goes to the block start or the source-line start; AppKit's answer is "up to the previous `\n`"].
- Kill buffer: an editor-local `Option<String>`, separate from the clipboard (verified).
- Do **not** copy gpui-base's `ctrl-a = MoveHome` (visual line); AppKit moves to the paragraph start.
- Scroll-only keys (Home/End/PgUp/PgDn without modifiers) move the viewport, not the caret.

---

## 4. AccessKit text for a custom editor (gpui-pre 0.3.8 → accesskit 0.24.1 / accesskit_macos 0.26.3)

### 4.1 AccessKit's text model (read in `REG/accesskit-0.24.1/src/lib.rs`)

- **Roles.**
  - `Role::TextRun` (`:65`), `TextInput` (`:89`), `MultilineTextInput` (`:104`), `Document`, `Label`, `Paragraph`, `GenericContainer` ("should be ignored by assistive technologies", `:80-83`).
- **Text run properties.** The editor owns all of these; AccessKit computes none of them.
  - **`character_lengths: [u8]`**: "the length … of each character in UTF-8 code units … A character is defined as the smallest unit of text that can be selected. This isn't necessarily a single Unicode scalar value … this information must be provided by the text editing implementation." A hard line break is included at the end of the last run of a line and counts as one character, and "When the caret is at the end of such a line, the focus … should be on the line break, not after it" (`:2026-2043`).
  - **`word_starts: [u8]`** (there is **no `word_lengths`** in 0.24.1): sorted start indices, in characters. "Trailing whitespace is typically considered part of the word that precedes it" (`:2045-2074`).
  - `character_positions` / `character_widths: [f32]`: optional; needed for magnifiers and caret highlight (`:2077-2114`).
  - Also `text_direction` (`:2140`); font family, size and weight, italic, colours and decorations are inherited text attributes.
- **Length limit.** `length_slice_property` is `&[u8]` (`:1580`). Indices are u8, so **a run holds at most 255–256 characters**. egui: "AccessKit's `word_starts` uses `u8` indices, so text runs cannot exceed this length" (`egui/…/accesskit_text.rs:8-9`). Parley: `MAX_CHARACTERS_PER_SPAN = u8::MAX as usize + 1` (`parley/examples/editor/src/accessibility.rs:28-31`).
- **Selection.**
  - `TextPosition { node /* must be a TextRun */, character_index }` (`:771-779`);
  - `TextSelection { anchor, focus }`, where a caret is `anchor == focus` (`:784-797`). It is set on the **text input node**.
- **Actions.** `SetTextSelection` with `ActionData::SetTextSelection` (`:336-337`, `:2941`), `ReplaceSelectedText` (`:313`), `ScrollIntoView` (`:326`).
- **Consumer rules** (`REG/accesskit_consumer-0.38.0/src/text.rs`):
  - a node supports text ranges iff it `is_text_input()` (or is Label, Document or Terminal) **and has at least one TextRun descendant** (`:1402-1406`);
  - runs are found with `text_node_filter`, which includes TextRun nodes and *descends through* every other node (`ExcludeNode`, `:932-938`). Runs may therefore sit under intermediate containers. The global order is tree order.
  - Word navigation binary-searches `word_starts` as `u8` (`:390-470`).

### 4.2 What VoiceOver gets on macOS (`REG/accesskit_macos-0.26.3/src`)

- **Roles.** `MultilineTextInput` → `NSAccessibilityTextAreaRole` (`node.rs:84`); `TextRun` → Unknown role and is filtered out of the children (`accesskit_consumer/src/filters.rs:31-34`).
- **Parameterised attributes.** When `supports_text_ranges()` holds, these are implemented: `accessibilityNumberOfCharacters`, `SelectedText`, `SelectedTextRange`, `InsertionPointLineNumber`, `RangeForLine:`, `RangeForPosition:`, `StringForRange:`, `AttributedStringForRange:` (with font and colour attributes), `FrameForRange:`, `LineForIndex:`, `RangeForIndex:`, `StyleRangeForIndex:`, `setAccessibilitySelectedTextRange:` (`node.rs:1222-1239`). Positions are converted with `to_global_utf16_index` (`node.rs:734`, `:964`).
- **Writes.** `setAccessibilitySelectedTextRange:` becomes `Action::SetTextSelection` on the input node (`node.rs:1006-1021`).
- **Notifications.** Raised by diffing successive trees: `NSAccessibilitySelectedTextChangedNotification` when `text_selection` changes, and `ValueChangedNotification` (`event.rs:242-295`).
- **Rich text is not supported.** README: platform adapters support "single-line and multi-line text input controls. They don't yet support rich text or hypertext" (`accesskit/README.md:35`). Bold and italic can be described per run, but there are no links or headings inside the text area.
- **Open issues touching text:** #704 "Don't clamp character indices when converting a text selection to a range" (NVDA skips the deleted-character announcement when the run count changes), #578 "Which text properties are required?", #614 docs for text selection.

### 4.3 What GPUI 0.3.8 exposes

- `Element::a11y_role()` and `Element::a11y_synthetic_children(&mut self, prepaint, &mut A11ySubtreeBuilder)` (`REG/gpui-pre-0.3.8/src/element.rs:114,133`); the div equivalent is at `elements/div.rs:1385`.
- The guide's own example (`src/_accessibility.rs:223-272`) is a custom text field with `Role::TextInput`. It sets `run.set_character_lengths(text.chars().map(|c| c.len_utf8() as u8))`, gets an ID from `builder.synthetic_node_id(0)` and calls `builder.push_child`, then `builder.parent_node().set_text_selection(...)`. Note: this uses **chars, not graphemes**, so it is not correct as written.
- `A11ySubtreeBuilder`:
  - `synthetic_node_id(key: impl Hash)` hashes the parent ID with the key, so keys must be unique per call and **stable across frames** (`window/a11y.rs:329-340`);
  - `push_child` "Append[s] a synthetic **leaf** node" (`:342-361`); there is no nesting from one element;
  - a duplicate ID is a `debug_assert!` and is "silently discarded" in release (`:410-421`).
- **The tree is rebuilt every frame**: "Every frame, we build a `TreeUpdate` … the adapter … diffs it against the previous update" (`a11y.rs:43-65`). Synthetic children are added after prepaint (`:67-83`), so a virtualised editor only contributes nodes for blocks it prepainted [INFERENCE: VoiceOver would see only the viewport unless pile-editor emits runs for off-screen blocks].
- Actions: `Window::on_a11y_action(node_id, action, listener)` (`window.rs:6882`); `on_a11y_action` on divs (`div.rs:1503`). Listeners are cleared every frame and re-registered in paint (`a11y.rs:85-97`).
- Platform: `accesskit_macos::SubclassingAdapter::for_window` per window (`gpui-pre-macos/src/window.rs:710,2365`).
- **Nobody implements this for an editor yet.** gpui-base `Input` only sets a role (prior research `block-editor/gpui.md`). There is no `TextRun` anywhere in gpui-base (grep) or Zed (`grep -rl set_character_lengths ~/ref/zed/crates` → only `_accessibility.rs`).

### 4.4 Implementations to copy the shape from

- **parley `examples/editor/src/accessibility.rs`** (Apache-2.0 OR MIT, "meant to be copied and adapted", `:1-12`). It is the best template.
  - One `TextRun` per (visual line × style span × ≤256 clusters) (`:106-236`). Runs are sorted into logical order per line (`:114-126`) and linked with `previous_on_line` / `next_on_line` (`link_spans`).
  - **Characters are clusters (graphemes)**: `character_lengths.push(cluster_text.len())`. Word starts come from `cluster.is_word_boundary()` (`:218-226`).
  - It sets `text_direction` from `run.is_rtl()`, plus font family, size, weight and italic (`:362-410`).
  - **Stable IDs** come from reusing span IDs by span index across passes (`:370-381`).
  - It handles `SetTextSelection` (`:439-510`).
  - Parley removed this from the library because "the current API … is not a great fit for many consumers" (parley#716, prior research `block-editor/engines.md:46`).
- **egui `text_selection/accesskit_text.rs`** (201 lines, MIT/Apache).
  - One run per visual row, chunked at 255 chars with `previous_on_line` / `next_on_line` (`:128-196`). A row ending in `\n` gets the `\n` as a 1-byte character with width 0 (`:89-94`). The selection is mapped (row, column) → (run, index) with care at chunk boundaries (`:13-27`).
  - Pitfall: it uses one character per `char` (`:76-87`), not per grapheme, and always `LeftToRight` (`:104`).
- **Masonry `TextArea`:**
  - role `MultilineTextInput` / `TextInput` when editable, `Document` when read-only (`xilem/masonry/src/widgets/text_area.rs:1053-1062`);
  - **ignores `SetTextSelection` while IME is composing** (`:837-841`).

### 4.5 Implications for pile-editor

- The editor element gets `a11y_role() = MultilineTextInput` and emits **flat synthetic `TextRun` leaves in document order**: one per (block, visual line, style span) and ≤255 graphemes. The text is the **displayed** text: hidden markers excluded, revealed markers included [INFERENCE: what a sighted user sees is what VoiceOver reads; source offsets map back through the decoration map].
  - `character_lengths` = grapheme byte lengths;
  - `word_starts` from the shared `WordBreaker`;
  - `character_positions` / `widths` from the shaped line;
  - block or line separators end with `\n`.
- Node-ID key = (block stable ID, line index within block, run index). Block IDs must survive edits elsewhere, because run IDs change whenever a block's ID changes, and NVDA issue #704 shows announcements break when runs churn.
- Selection mapping: `ByteOffset` ↔ (`run`, `grapheme_index`), using the same display↔source map as the caret.
- Handle `SetTextSelection` (ignore while composing, as Masonry does). `ReplaceSelectedText` is optional.
- Decision for Main: whether to emit runs for off-screen blocks (full-document VoiceOver reading; cost proportional to document size every frame) or the viewport only.

---

## 5. Bidi (scope only)

- **Shaping already reorders.** GPUI on macOS shapes each line with `CTLine::new_with_attributed_string` (`REG/gpui-pre-macos-0.3.8/src/text_system.rs:532-628`). CoreText applies UAX #9: glyphs come back in **visual** order carrying **logical** UTF-8 indices (`:599-616`). Base direction is CoreText's default (natural, first strong character) because no paragraph style is set [INFERENCE from the absence of `kCTParagraphStyle*` in `layout_line`].
- **GPUI's index↔x mapping assumes LTR.**
  - `LineLayout::x_for_index` returns "the first glyph whose `glyph.index >= index`" (`REG/gpui-pre-0.3.8/src/text_system/line_layout.rs:108-117`). The same holds for `index_for_x` and `closest_index_for_x` (`:61,78`). In RTL every offset collapses to one x. gpui-bidi's analysis says so explicitly (`gpui-bidi-0.1.1/src/lib.rs:1-24`).
  - `ShapedLineCursor` notes "Bidirectional shaping can put glyphs out of byte order" and falls back to `split_at` (`gpui-pre-0.3.8/src/text_system/line.rs:258-301`).
- **Wrapping is visual-order and Latin-centric.**
  - `compute_wrap_boundaries` walks glyphs by ascending x (`line_layout.rs:193`), so a wrapped RTL paragraph "reads bottom-to-top" (`gpui-bidi/src/paragraph.rs:1-28`).
  - `LineWrapper::is_word_char` knows ASCII, Latin-1/Ext-A/B, Cyrillic, Vietnamese and Bengali only (`gpui-pre-0.3.8/src/text_system/line_wrapper.rs:501-526`). Arabic, Hebrew, Devanagari and Thai fall into the per-character break path.
  - Thai also needs dictionary line breaking (UAX #14 `SA` class). unicode-linebreak 0.1.5, already in pile's lock via gpui-base, does not do dictionaries [INFERENCE: UAX14 pair table only]. icu_segmenter `LineSegmenter` does.
- **What pile-editor needs per block (RTL scope):**
  1. paragraph direction per block from the first strong character (unicode-bidi 0.3.18 `BidiInfo` / `ParagraphInfo`; MIT/Apache);
  2. line breaking in **logical** order, then shaping each line;
  3. a logical-index↔x map built from the glyph table plus embedding levels: caret, selection rects (possibly several per line) and hit-testing;
  4. visual vs logical arrow movement (AppKit's `moveLeft:` is visual: in the Hebrew probe → from offset 0 did not move, `seg-probe/probe.swift` "he →");
  5. alignment (start = right for RTL blocks);
  6. hidden markdown markers inside RTL runs. `**` is a neutral, so hiding or revealing it can change resolved levels [INFERENCE].
- **gpui-bidi 0.1.1** (MIT, zorite; `gpui-bidi-0.1.1/Cargo.toml` deps: `gpui-pre 0.3`, `unicode-bidi 0.3` with `hardcoded-data`) already implements 2–4 for GPUI:
  - `VisualMap::{from_glyphs, with_levels, x_for_index, index_for_x, rects_for_range, step_visual, is_rtl_range}` (`src/lib.rs:80-299`);
  - `paragraph::{insert_breaks, layout_rows, paint_row}` (`src/paragraph.rs:54,292,359`).
  - It is 1,671 lines and copyable with attribution. Adopt it or vendor it rather than design this now. Version compatibility with gpui-pre 0.3.8 has not been checked (zorite research: compiled against 0.3.2).

---

## 6. Recommendation

| Component | Crate + version | Why |
|---|---|---|
| Text buffer (pile-markdown, private behind `Text` newtype) | `ropey =2.0.0-beta.1`, features `metric_utf16` + default `metric_lines_lf_cr` | Byte-indexed API; LF_CR = CommonMark line endings; O(1) `Arc` clone (3.8–4.6 ns), ~3.9 KB/edit path copy at 1 MB; already in pile's graph via gpui-base (same exact pin, one copy); MIT OR Apache-2.0. Risks: beta, 29 unreleased fixes (CRLF slices, `try_slice`). Mitigate with the newtype and CRLF property tests. |
| Rejected: ropey 1.6.1 | — | Char-indexed (a conversion on every op, slower), Unicode-lines default ≠ CommonMark, a second rope in pile's graph. |
| Rejected: crop 0.4.3 | — | Data race in the clone/mutate pattern unfixed in a release (`291ebca`); no lone-CR lines; trailing-newline line model. Re-evaluate at 0.4.4: it had the best snapshot memory (2.6 KB/edit). |
| Rejected: xi-rope / lapce-xi-rope | — | ~10× slower inserts; upstream discontinued. |
| Graphemes (caret, Backspace base) | `unicode-segmentation 1.13.3` (`graphemes(true)` on contiguous block `&str`) | Matched AppKit → in all 8 scripts tested; already in the graph; avoid chunked `GraphemeCursor` (#115, #139, #170). |
| Backspace rule | the above + Script lookup (`unicode-script` or `icu_properties`, unevaluated) | AppKit deletes whole clusters for Latin, Cyrillic, emoji and Hangul but single code points for Arabic, Hebrew, Indic and SE Asian scripts (probe). |
| Word ops (⌥←→, ⌥⌫⌦, double-click, AccessKit `word_starts`) | `WordBreaker` trait; default UAX #29 via unicode-segmentation, plus the AppKit skip-separator rule | Exact AppKit parity for Latin, markdown, Hebrew, Devanagari and emoji. |
| CJK/Thai words | choose: `icu_segmenter =2.3` `new_dictionary` behind a feature (+3.8 MB, Unicode-3.0) **or** macOS `CFStringTokenizer` in pile-editor (0 MB, exact parity) | UAX #29 yields per-ideograph / per-grapheme "words"; ICU dictionary = AppKit double-click for zh/th. |
| macOS key bindings | own keymap in pile-editor generated from `StandardKeyBinding.dict` §3.1; kill buffer in the editor | GPUI drops selectors and dispatches keystrokes (`window.rs:3481-3497`); ⌃ chords never reach AppKit; gpui-base lacks ⌃F/B/N/P/K/Y/T/O/D/H. |
| Accessibility | `accesskit 0.24` via gpui-pre `a11y_role` + `a11y_synthetic_children` | Only path to VoiceOver; macOS adapter implements text-range attributes; copy parley's example shape (runs ≤256 graphemes, stable IDs, RTL direction). |
| Bidi | `unicode-bidi 0.3.18` + adopt or vendor `gpui-bidi 0.1.1` (MIT) | GPUI shapes RTL correctly but its index↔x mapping and wrap boundaries assume LTR; gpui-bidi fixes exactly these. |
| Soft-wrap line breaking (non-Latin) | out of scope here; note GPUI `LineWrapper::is_word_char` is Latin/Cyrillic/Bengali-only | Thai needs dictionary UAX #14 (icu_segmenter `LineSegmenter`). |
