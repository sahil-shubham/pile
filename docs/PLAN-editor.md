# pile-editor — a Typora-model markdown editor for GPUI, built to last

Status: **Plan (2026-10-10), revised 2026-10-23. E0 built (2026-10-23), E1–E6 built (2026-10-24; diagrams deferred; pending: E4's manual input-method matrix and iPhone device run, Sahil's week on the new editor); E7–E8 not yet.**
It replaces the editor half of `PLAN-v0-core-flows.md` §4 once it lands; the rest of pile (edit log, writer,
windows, Ask) stays as it is.

Revised with Sahil on 2026-10-23, after two weeks of pile on his own notes:
- **Compatibility is a rule, not a hope (I11, D24).** pile writes only Markdown that other tools already read: no
  pile dialect, no settings in the file, nothing kept beside the file that changes how a document looks. The bytes
  are the only representation.
- **pile switches to the new editor before tables (E5),** so hidden markers, sized headings and highlights reach
  the page first. Until tables land (E6), a table shows as styled source, as it does today.
- **Everything pile does with today's editor carries over at the switch** (E5's parity list): Vim, threads, other
  devices' writing landing in an open page, the right-click menu, highlights, the iPhone.
- **Tables:** column widths are the dashes in the delimiter row (pandoc's rule); rows grow with their content and
  have no height of their own (D17).
- **Highlights** (`==…==` and `<mark style=…>`) are spans whose markers hide like `**` (D8, D10).
- **Typora's model, with today's look as source mode.** Markers and `#` are hidden as Typora hides them (D10);
  what pile shows today, styled source with every marker visible, stays as source mode (View → Source Mode, D18).
  No in-between "quieter markers" step on today's editor.
- **Diagrams as Notion shows them:** a mermaid block is just the diagram, and becomes its source above the diagram
  while the caret is in it (D28). Which renderer is decided later; merman's weight is too much for now.
- **View modes:** focus, typewriter, and a private mode that shows made-up words of the same shape, so the page
  still looks used (D25), after tables (E7).
- **pile's own frontmatter** stays out of sight and out of reach, and opens when you move up from the page's first
  line (D26).

This plan is the result of reading, not recalling. The exemplars were cloned at `~/ref/` and read in source:
**CodeMirror 6** (state, view, commands, language, lang-markdown, four live-preview projects built on it),
**@lezer/markdown**, **Zed** (rope, sum_tree, text, editor, gpui), **pulldown-cmark**, **comrak**,
**markdown-rs**, **ropey 1 and 2**, **crop**, **xi-rope**, **unicode-segmentation**, **icu4x segmenter**,
**AccessKit**, **parley**, **egui**, **masonry**, plus the editors studied earlier: **Typora 1.14** (its shipped
source and behaviour on Sahil's machine), **Muya** (MarkText), **velotype**, **writ**, **zorite**, **Vellum**.
Measurements were taken on this Mac (M4). The evidence, with file:line citations, is in
`research/editor-core/` (this plan's companion) and in `research/typora.md` and `research/block-editor.md`
(the two studies that led here).

Decided with Sahil (2026-10-10):
- Two crates, **`pile-markdown`** (no GPUI) and **`pile-editor`** (GPUI). Both names were free on crates.io
  (404 from the API, 2026-10-10).
- Licence **MIT OR Apache-2.0**.
- GPUI is **`gpui-pre`, pinned to whatever gpui-kit pins** (`=0.3.9` as of 2026-10-23,
  `vendor/gpui-kit/Cargo.toml:404-406`).
- The crates live **in this repo** and are published to crates.io from it.
- **No spike-shaped shortcuts.** Each piece is built to the architecture below the first time.

---

## The thesis, in one paragraph

**Every Typora-style editor we read either rewrites the file or lets the caret move the page.** The ones that
store a tree and serialise it back rewrite bytes nobody touched: velotype changed 11 untouched lines for one typed
word, including `company_type` → `company*type` (`research/block-editor.md` §1), and Muya normalised 9 of 20
hand-written samples by design (`research/block-editor/muya.md` §0). The ones that keep the source and hide markers
with decorations let selection-dependent hiding leak into vertical layout: atomic-editor shipped a heightmap
corruption from exactly that (`research/editor-core/cm6-view.md` §6.3), and layout shift on reveal is "the single
most repeated complaint across the category" (silkdown `docs/ux-guide.md:24-27`). Typora gets both right, and its
release notes show what that cost: caret bugs around inline atoms in 10 releases, IME in 9, lists in 12
(`research/typora/releases.md` §3). pile-editor takes Typora's model and makes its two failure modes
**unrepresentable**: the document is the file's bytes and can only change through a `ChangeSet`, and nothing that
depends on the caret is allowed, by type, to change vertical structure.

---

## Invariants (the contract every tranche is tested against)

| # | Invariant | Made true by |
|---|---|---|
| I1 | **The document is the file's bytes.** No normalisation of line endings, trailing newline, table padding, list markers or emphasis characters. Bytes outside an edit's range never change. | `Text` stores raw bytes (D2). The only mutation is `ChangeSet::apply` (D3). Commands produce minimal edits (D16, D17). A property test asserts it for every command (D20). |
| I2 | **State changes only through transactions.** Typing, IME, commands, undo, parse results, external reloads and agent writes are all transactions. | `EditorState` has no `&mut` API; `apply(&Transaction) -> EditorState` (D4). |
| I3 | **Positions are UTF-8 byte offsets on char boundaries.** UTF-16 (IME, AccessKit), display offsets (hidden markers) and pixels are separate types, converted at named boundaries. | Newtypes; `Transaction::new` and `Selection::new` assert boundaries (D3, D5, D11). |
| I4 | **Structure comes from the document, appearance from the caret.** Block kinds, block heights and block widgets come from the parse. The caret can only hide or show markers inside a line. A block's line height never depends on reveal state. **I4′** (Sahil, 2026-10-25, `research/editor-core/writing-feel.md` §4): block kinds and heights come from the document, read with the provisional line's markup taken as typed text (W5) or as an empty item (W3). Moving the caret over lines it hasn't edited never changes a height; leaving the provisional line commits it in one step. | Two decoration types; reveal can only produce `InlineDecorations` (D9). The provisional line (`EditorState::provisional`) is part of the state, so the installed `Syntax` is the parse of that reading and the commit is one reparse the height tree and scroll anchor absorb. |
| I5 | **Reveal freezes during IME composition and pointer drags; position mapping never freezes.** | `RevealInput` carries the freeze; decorations are always mapped through changes (D10). |
| I6 | **Undo restores bytes and selection exactly, and grouping is explicit.** | Inverted `ChangeSet` + selections per event; isolate barriers for structural commands (D6). |
| I7 | **IME composition is document text inside one undo group.** Input rules, auto-pair and reveal are suspended while text is marked. | D13. |
| I8 | **`pile-markdown` has no GPUI; neither crate knows about pile.** pile-specific behaviour comes through config and host traits. | Crate graph; CI builds `pile-markdown` alone (D20). |
| I9 | **The incremental parse equals a full parse.** | Differential oracle after every edit in tests and fuzzing (D7). |
| I10 | **No frame waits on work proportional to the document above 1 MB.** | Window reparse; background full parse above the threshold; budgets in CI (D7, D23). |
| I11 | **Compatible with other Markdown tools, both ways.** pile reads what they write and writes only what they read. There is no pile dialect and no second representation: how a document looks is decided by its bytes alone. | D24's syntax list; a corpus test that every command writes only that syntax and that a stock GFM parser sees the same text and blocks (D20). |

---

## Current state: what pile has, and what carries over

- **The editor today** is gpui-base's code `Editor`, vendored and patched (`vendor/README.md`: steady caret, caret
  width, wrap headroom, edits from elsewhere that leave the caret and undo alone, scrolling to an offset), with
  pile's highlighter (`crates/pile/src/markdown.rs`: `marks()` assigns roles to every byte, highlight colours
  included; `on_enter` continues lists) and pile's style projection. It draws every character in one font at one
  line height. It cannot hide markers, size headings, or lay a table out as a grid (`research/block-editor.md` §3).
- **What pile has built on it**, all of which the switch keeps (E5's parity list): Vim keys (`vim.rs` drives the
  editor through effects), threads (cards under a line, anchors that follow edits, author bars, answers streamed in
  without touching the caret or undo), other devices' writing merged into an open page, line ages, the `[[` list,
  image previews under the caret's line, highlights and the right-click menu (drawn by pile), read-only pages, text
  size, and the iPhone's touch selection (gpui-base's long press, handles and edit menu).
- **The edit log already speaks changes.** A logged edit is a list of sequential `(from, to, insert)` ops
  (`crates/pile-core/src/log.rs:33`), today produced by diffing the whole body against the last state
  (`DocLog::record`, `log.rs:873`; `Doc::update(&str)`, `doc.rs:344`). A `ChangeSet` iterates into exactly that
  shape, so the diff goes away and the log records what the user did rather than what a diff guessed.
- **The writer thread, atomic save, recovery and history CLI** (`pile-core`) are unchanged by this plan.
- **Tests and tooling that carry over:** whole-flow tests through the real window (`crates/pile/tests/*.rs`),
  mutation-checking as a habit, the headless Metal snapshot tool (`crates/pile/examples/snapshot.rs`), the launch
  and keystroke bench (`scripts/bench.sh`, `docs/SPIKES.md`).
- **Found and fixed while writing this plan:** pulldown-cmark's YAML metadata option fires at *any* block start and
  scans ahead for a closing `---`, so a document with two thematic breaks around a paragraph was styled as
  frontmatter (probe in `research/editor-core/parsing.md` §2; fix and regression test in `72628f7`).

---

## Architecture

```
                         ┌──────────────────────── pile (app) ────────────────────────┐
                         │ windows, day pages, Ask, writer thread, edit log, settings │
                         │ host impls: Highlighter, ImageSource, LinkOpener, Style    │
                         └──────────────▲───────────────────────────┬─────────────────┘
               Changed{changes, origin} │                           │ new(text, config), dispatch(command),
               SelectionChanged         │                           │ apply_external(changes, origin)
┌───────────────────────────────────────┴─────── pile-editor (GPUI) ┴────────────────────────────────┐
│ MarkdownEditor entity ── EditorElement (one element: layout, paint, hit-test, a11y)                  │
│   layout/: BlockLayout cache (shape_text per block), ConcealMap (display↔source, Bias)               │
│   heightmap/: SumTree<BlockHeight> (estimated → measured px), viewport, scroll anchor               │
│   input/: EntityInputHandler + IME, mouse, keymap (macOS StandardKeyBinding), clipboard             │
│   widgets/: table grid, code card, checkbox, image, rule, frontmatter                               │
│   impl pile_markdown::Layout (vertical / visual motion) for the laid-out document                   │
└───────────────────────────────────────▲────────────────────────────────────────────────────────────┘
                                        │ EditorState (immutable, O(1) clone)
┌─────────────────────────────── pile-markdown (no GPUI) ────────────────────────────────────────────┐
│ text (Text over ropey) · change (ChangeSet) · selection · transaction · state · history            │
│ syntax: frontmatter scan, window reparse (pulldown-cmark), SumTree<TopBlock>, marker spans, refdefs │
│ decorations: BlockDecorations (from parse) · InlineDecorations (reveal) · side bands, mapping       │
│ commands (pure): edit, structure (Enter/Backspace/Tab), auto-pair, input rules, tables, kill ring  │
│ segment: graphemes, backspace rule, WordBreaker                                                     │
└─────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

One keystroke, end to end:

```mermaid
sequenceDiagram
  participant K as Key / IME
  participant E as pile-editor
  participant S as pile-markdown
  participant P as pile
  K->>E: action or replace_text_in_range
  E->>S: command(&state, &layout) → TransactionSpec
  S->>S: update(): resolve, filter, Transaction
  S->>S: apply(): doc → selection → history → syntax window → decorations
  S-->>E: new EditorState
  E->>E: relayout changed blocks, remap scroll anchor, paint
  E-->>P: Changed { changes, origin }
  P->>P: writer thread: log ops, save on its schedule
```

---

## Decisions

Each decision states what, why (with evidence), and what it rules out. Alternatives get a paragraph each at the
end.

### D1 — The source text is the document

The document is the file's bytes, edited in place. Markers are hidden by decorations over the source, as in
CodeMirror 6 and in Typora (whose leaf blocks keep their raw inline markdown, `research/typora/source.md` §1.1).
Rendering is a function of `(text, parse, selection)`.

- Evidence: Typora changed only the edited line when editing a deliberately odd file
  (`research/typora/hands.md` §9). velotype and Muya, which store trees, rewrote untouched lines.
- Rules out: an attribute tree, ProseMirror-style schemas, serialise-on-save.

### D2 — `Text`: a private newtype over `ropey =2.0.0-beta.1`

- **Byte-indexed** edits and queries (`ropey-2.x/CHANGELOG.md:48`), matching pulldown-cmark and GPUI shaping.
- **Line metric `LF_CR`**, which is CommonMark's definition of a line ending (`ropey-2.x/src/lib.rs:250-275`).
  ropey 1's default counts Unicode line separators CommonMark doesn't; crop doesn't treat a lone CR as a break.
- **O(1) clone** (3.8–4.6 ns measured), so `EditorState` is a value. One edit after a clone path-copies about
  3.9 KB at 1 MB (`research/editor-core/infra.md` §1.2).
- **Already in pile's graph** at the same exact pin through gpui-base, so there is one copy.
- **Private:** `pub struct Text(ropey::Rope)` exposes ~15 methods (`len`, `line_at`, `line`, `slice`, `chunks`,
  `byte_to_utf16`, `utf16_to_byte`, `is_char_boundary`, `floor_char_boundary`, `ptr_eq`, …). ropey 2 is a beta
  with 29 unreleased fixes (CRLF pairs split by slices, `try_slice` panics); the newtype confines a swap to one
  module.
- Mitigations for the beta: build with `Rope::from_str` (not the chunked builder), query lines on the rope rather
  than on slices that may cut a CRLF, CRLF-heavy property tests, run tests with ropey's small-chunk feature so
  chunk boundaries are hit constantly (`ropey-2.x/src/tree/mod.rs:17-20`).

### D3 — `ChangeSet`: a port of CodeMirror 6's `change.ts` (MIT)

- **Representation:** whole-document sections `Keep(len) | Replace { del, ins }` plus one inserted `Text` per
  `Replace`. Canonical form is kept by a single append path (`addSection`, `change.ts:384-391`). Fields are
  private, so a non-canonical set cannot be built.
- **Operations:** `apply` (asserts the document length), `compose`, `map(over, before)` (the OT transform),
  `invert(base)`, `map_pos(pos, Assoc)`, `map_pos_tracked(pos, Assoc, Track)`, `changed_ranges()`
  (`change.ts:105-142, 219-232, 404-424, 428-528`).
- **Specs refer to the base document in any order;** callers never compute shifted offsets (`change.ts:316-338`).
- **Length mismatches are `assert!`, not `debug_assert!`:** one integer compare, and it turns silent corruption into
  a crash at the call site.
- **Laws as property tests**, ported from `state/test/test-change.ts:239-316`: `A∘B.map(A) == B∘A.map(B,true)`,
  compose = sequential apply, associativity, invert round-trips, plus "every mapped position is in bounds and on a
  char boundary".
- **What pile's edit log receives:** `changes.iter_sequential()` → `Vec<(from, to, String)>` in the log's existing
  format. No diffing.
- Unlike CM6, there is **no line-separator splitting** in `ChangeSet::new` (CM6 splits on `/\r\n?|\n/` and rejoins,
  `change.ts:335`; `state.ts:275-282`). Inserted text is stored verbatim (I1).

### D4 — `EditorState` and `Transaction`: CM6's model without its extension system

- **State is a concrete struct:** `{ doc: Text, version: u64, selection: Selection, history: Arc<History>,
  syntax: Arc<Syntax>, decorations: Arc<BlockDecorations>, config: Arc<Config> }`. `apply` updates fields in a
  fixed order: doc → selection → history → syntax window → block decorations. That is the static form of CM6's
  facet dependency graph (`research/editor-core/cm6-state.md` §3.3).
- **`TransactionSpec`:** `edits` (against the base doc), `selection`, `effects`, `origin`, `scroll_into_view`,
  `filter`. Multiple specs merge by mapping, as `mergeTransaction` does (`transaction.ts:310-328`).
- **`Origin`** is typed: `user_event: UserEvent` (an enum with a parent relation: `Input::{Type, Compose, Paste,
  Drop}`, `Delete::{Backward, Forward, Selection, Cut}`, `Select::{Keyboard, Pointer}`, `Undo`, `Redo`,
  `Structure(&'static str)`, `External`, `Agent`), `history: HistoryPolicy::{Record, Skip, Isolate(_)}`,
  `remote: bool`, and `time` from an **injected `Clock`** (CM6 adds `Date.now()` in the constructor,
  `transaction.ts:186-187`; tests inject it, `test-history.ts:18-21`).
- **Effects** are a closed enum (`SyntaxParsed { base_version, syntax }`, `ScrollTo`, `SetRevealFreeze`, …) plus
  `Host(Arc<dyn HostEffect>)` with a `map` method.
- **Filters:** a list on `Config` with CM6's two powers, suppress ranges and rewrite the spec
  (`transaction.ts:356-390`). Undo never passes through filters (`history.ts:377`).
- **Background results enter through transactions.** A finished background parse is
  `Effect::SyntaxParsed`; if the document moved on, it is mapped or discarded and rescheduled, never applied
  in place (CM6 `language.ts:627-630`).
- No `Facet`, `StateField`, `Compartment` or precedence. Reconfiguring is swapping `Arc<Config>`. If third parties
  need their own state later, an `AnyMap` keyed by `TypeId` can be added without breaking the core.

### D5 — `Selection`: ranges with `assoc` and a pixel goal

- `SelRange { anchor, head, assoc: Option<Assoc>, goal_x: Option<Px>, bidi: Option<u8> }`, CM6's shape
  (`selection.ts:3-65`). `Selection { ranges: SmallVec<[SelRange; 1]>, main }`, sorted and merged on construction
  (`selection.ts:184-226`).
- **`assoc` matters twice:** it decides whether a caret at `**bold**|` touches the span (D10), and it decides which
  visual row a caret at a wrap point is drawn on. GPUI has no affinity at wrap points: the first byte of a wrapped
  row reports the end of the previous row (experiment, `research/block-editor/gpui.md` §1.1).
- **`goal_x` is in layout pixels**, opaque to pile-markdown, kept by vertical motion and dropped by any other
  motion (CM6 `cursor.ts:115-136`; Zed `SelectionGoal::HorizontalPosition`, `movement.rs:119-155`). Headings,
  tables and code blocks have different fonts, so a column index is meaningless.
- **Mapping:** a non-empty range maps `from` with `After` and `to` with `Before`, so it does not grow when text is
  typed at its edges (`selection.ts:69-78`; Zed `selections_collection.rs:1166-1182`).
- Multiple ranges are supported by the model from day one (tables' column edits use `change_by_range`); the UI
  exposes a single selection until there is a reason not to.

### D6 — History: inverted changes, Typora's grouping, explicit barriers

- **An event stores** the inverted `ChangeSet`, inverted effects, the selection before and the selections after
  (`history.ts:158-216`). Memory is proportional to the edit, not the document (snapshot undo would cost about
  4 MB per 1,000 steps on a 1 MB note, `infra.md` §1.2).
- **Grouping is Typora's**, which measures from the group's start: typing in one block joins the open group for
  up to **3 s from its first keystroke**, and switching between insert and delete closes it
  (`research/typora/source.md` §8; `hands.md` §10). CM6 measures 500 ms since the *last* edit
  (`history.ts:319-337`), so pile's `History` stores `group_started` in addition to `prev_time`. The window and
  rule are `Config`, defaulting to Typora's.
- **Barriers are data:** structural commands (Enter, list toggles, table operations, paste, formatting) close the
  group before and after (`Isolate::Full`), as Zed's `finalize_last_transaction` does (`text.rs:339-345`).
- **IME composition always joins** its own group, and the commit lands in the same group (CM6
  `history.ts:327-328`; Zed `input.rs:3073-3085`).
- **External and agent edits** are `HistoryPolicy::Skip, remote: true`: they are mapped into the top event
  eagerly and into older events lazily when those are popped (`history.ts:276-305`). Undo after an agent edit
  undoes the user's own edit, shifted correctly.
- **Undo clears marked text** (Zed `editor.rs:7981-7999`) and carries `scroll_into_view`.
- **A held group** (`Effect::HoldHistory`, Vim's Insert session from `o` or `cw` to Esc) joins every edit into
  one step whatever its isolation, but never across a paste or a drop (each is a step of its own) or a pause of
  `held_pause_ms` (pile: 120 s, the pause between moments in History), and the host starts its next step when the
  window goes to the background. pile keeps Insert mode as a resting state, so an unbounded session once held a
  whole day's page: one ⌘Z took it back and the paste after it ended redo (feedback 2026-11-19). An undo that
  takes back 200 bytes or more of writing from before such a pause says so under the title bar, with ⌘⇧Z and
  History (⌘⇧H).
- **Tests run with an injected clock and grouping off unless opted in** ("a footgun", Zed `text.rs:225-230`). The
  CM6 history test suite is ported as-is (`commands/test/test-history.ts`).

### D7 — Parsing: pulldown-cmark as a window parser over a block tree

Measured on this Mac, release, 20 runs (`research/editor-core/parsing.md` §4):

| Parser | 10 KB | 100 KB | 1 MB | 5 MB (p50) |
|---|---|---|---|---|
| pulldown-cmark 0.13.4, offset iter | 18 µs | 206 µs | 2.53 ms | 11.4 ms |
| comrak | 86 µs | 746 µs | 7.16 ms | 26.6 ms |
| markdown-rs | 0.70 ms | 9.94 ms | 252 ms | 2.5 s (super-linear) |
| @lezer/markdown full / 1-char incremental | 0.80 / 0.10 ms | 6.7 / 0.26 ms | 72 / 0.39 ms | 410 / 3.4 ms |
| pulldown, one 3–16 KB window | 6–24 µs | | | |

- **Parser:** pulldown-cmark (MIT), **vendored into pile-markdown** at a reviewed upstream `main` commit (D23 says
  why: no release has the fixes, and crates.io refuses git dependencies). It is the fastest measured, passes all 652
  CommonMark 0.31.2 examples with extensions on (`pulldown-cmark/tests/lib.rs:24-62`), gives byte ranges and a
  broken-link callback. Options: `TABLES | TASKLISTS | STRIKETHROUGH | HIGHLIGHT | WIKILINKS`, plus pile's own
  `GFM_AUTOLINKS` (below), and `OLD_FOOTNOTES` and `MATH` when those features arrive. **Never**
  `YAML_STYLE_METADATA_BLOCKS` (it is structurally absent from `ParseConfig`).
- **Bare URLs are GitHub's autolink extension, inside pulldown's inline pass 1** (`parsing.md` §7.4): cmark-gfm's
  rules (`www.`, `http(s)://`, `ftp://`, emails; domain checks; trailing punctuation, `&entity;` and unbalanced `)`
  trimmed; never while a `[` is open), matched on the raw source so the URL swallows `_x_` instead of becoming
  emphasis, as cmark-gfm and comrak do; emails are found after parsing, in the decoded text outside links, as
  cmark-gfm finds them. A local change to the vendored copy, offered upstream under issue #518.
- **Frontmatter** is pile-markdown's own scanner at byte 0 (`---` line, closing `---` or `...`), as `72628f7` now
  does in pile.
- **Window reparse at top-level-block granularity** (`parsing.md` §7.2, Lezer's rule). **Start:** keep every block
  whose last non-blank line is at least two lines above the edit; drop the last kept block if it is a list,
  indented code or a definitions block (they continue across blank lines). At most two blocks step back. **End:**
  the first old block start after the edit at which the window parse, extended through that line, starts a
  top-level block exactly there; every block before it is then final. Unclosed fences and HTML 1–5 need no special
  case (no block starts inside them); a candidate whose line starts with `[` is checked with its whole old block
  read, since a reference definition is only recognised with the lines after it; and no window starts or resumes
  where the non-blank lines just above hold a `[` (definitions are read with look-ahead). The window grows by
  doubling, so one that runs to the end costs O(log n) parses. The cases testing added are in `parsing.md` §7.2.
- **Blocks live in a `SumTree<TopBlock>`** (`gpui-pre-sum-tree` 0.3.8, Apache-2.0, identical to Zed's `sum_tree` at
  `f16f965`, `research/editor-core/zed.md` §0) with **relative lengths**, so the shift after an edit is O(log n).
  `TopBlock`s **tile** the document after the frontmatter with no gaps; blank lines and reference definitions belong
  to the preceding block, so blocks start only where pulldown starts one.
- **Stable block ids**: reused by content-hash and position matching across a splice (Vellum `document.rs:615-640`
  does this by signature). Every cache (layout, height, a11y node ids) is keyed by them.
- **Document-global dependencies:** reference definitions are kept in a document-level table and injected through
  the broken-link callback; if the effective definition for any label changes, or a window redefines a label
  defined earlier, the parse widens to the whole document (`parsing.md` §5.4). Footnotes use the old syntax so
  their existence is resolved in pile-markdown, not by the parser.
- **Gaps in pulldown's ranges become explicit marker spans at ingest:** the table delimiter row, list markers,
  emphasis and strong delimiters, code-span backticks, link brackets and URLs, reference definitions
  (`parsing.md` §2.2). The decoration layer never infers syntax from gaps.
- **Sync vs background:** the window reparse runs synchronously in `apply`. A widen-to-end parse runs synchronously
  up to 2 MB (about 4.5 ms per MB, D21) and on a background task above that, with the stale blocks shown until
  `Effect::SyntaxParsed` arrives (I10).
- **Verification (I9):** a differential oracle compares `(event, range)` sequences of the incremental parse against a
  full parse after every edit in tests, and in debug builds behind a feature; a locality floor asserts that a
  one-character edit in a paragraph reparses no more than that block and its predecessor; an exhaustive sweep
  inserts and deletes each token of a hazard alphabet at every offset of every CommonMark/GFM example;
  `cargo-fuzz` targets for edit scripts and for the parser alone; a super-linearity test (time `n` vs `2n`); and
  range goldens with one case per span kind enforced by an exhaustive `match` (comrak `src/tests/sourcepos.rs:520-646`).
- **Crashes:** see D23. The parse never takes the editor down.

### D8 — The block model and span kinds

- `TopBlock { len, kind, id, closed: bool, spans: Vec<Span> }` with spans relative to the block start and asserted
  to lie within it.
- `BlockKind`: `Paragraph`, `Heading(1..=6, Atx|Setext)`, `Quote`, `List { ordered, tight }`, `Code(Fenced|Indented)`,
  `Table`, `Html(1..=7)`, `Rule`, `Frontmatter`, `Math` (when added). Nested structure (list items, quote
  children, table rows and cells) is a tree inside the top block.
- `SpanKind` is an exhaustive enum: `Strong`, `Emphasis`, `Strike`, `Highlight(Colour)`, `Code`, `Link`, `Image`,
  `Autolink`, `TaskMarker`, `Marker(MarkerKind)`, `Url`, `RefDef`, `FootnoteRef`, `Escape`, `HtmlInline`,
  `HardBreak`. Every kind has a range golden (D7).
- **`Highlight`** covers `==text==` (yellow; pulldown's `ENABLE_HIGHLIGHT`, paired like `~~` so it nests with other
  spans) and `<mark style="background: #RRGGBBAA;">text</mark>`, its colour read from the tag and snapped to the
  nearest of the named colours, so any colour another tool wrote is drawn as one of pile's (as pile does today,
  `crates/pile/src/highlight.rs`). A `<mark>` is a span with two markers, never `HtmlInline`, so its tags hide like
  `==`; it is paired from pulldown's inline-HTML events within one leaf block. **Both may cross a soft line break,**
  as in Obsidian's reading view and Live Preview (`parsing.md` §7.3; corrected 2026-10-23).
- **Wikilinks** (`ENABLE_WIKILINKS`): `[[target]]`, `[[target|text]]` are `Link` spans, `![[name.png]]` and
  `![[name.png|500]]` are `Image` spans, each with `[[`, `|` and `]]` as markers and the target as `Url`. As in
  Obsidian, a target with a line break is not a link, targets are trimmed and lose one trailing `\` (a pipe escaped
  in a table), and an embed of a note (no image extension) is not an image.
- pile's current `marks()` tests become goldens for the new ingest, so today's behaviour is the floor.

### D9 — Decorations: two types, so the caret cannot change structure

CM6 enforces "selection-dependent decorations may not add block widgets or hide line breaks" with a runtime throw
(`buildtile.ts:515-519`), and atomic-editor still shipped a heightmap corruption by freezing rebuilds on edits
(`atomic-editor/CHANGELOG.md:147-157`). pile-markdown makes it a type:

- **`BlockDecorations`**, computed from the parse only: block styles (heading level, quote depth, list indent,
  code block, frontmatter), block widgets (table grid, code card, image, rule, checkbox list item) and
  multi-line hides (fence lines when the caret is outside a fence are handled as a block widget state, not a
  hide). The heightmap reads only these.
- **`InlineDecorations`**, computed from `(BlockDecorations, RevealInput)`: marks (styles over spans), hides
  (ranges inside one line, never containing a line break), inline widgets (task checkbox, inline image). The type
  has no constructor for anything that spans a line break.
- Both are **sorted interval sets with integer side bands** for a total order at one position (CM6
  `decoration.ts:171-185`), built only through a builder that asserts order (`rangeset.ts:492-494`), and mapped
  through every `ChangeSet` with a per-kind `MapMode` (`decoration.ts:333`). Mapping never pauses (I5).
- **Widget identity** (`eq`) is part of the widget type, and for the table grid it is structural (rows × columns),
  so the grid keeps its layout and the caret and IME survive keystrokes inside a cell (atomic-editor
  `docs/architecture.md:221-252`). Widget `eq` has its own tests (rich-markdoc's `eq` compared a value with itself
  and never re-rendered, `renderBlock.ts:24-26`).
- **Block widgets have no external margins;** their height includes all spacing (atomic-editor
  `CHANGELOG.md:278-285`; CM6 `decoration.ts:63-67`).

### D10 — The reveal rule

- **Inline:** reveal the markers of the **outermost inline span whose closed range `[from, to]` contains the head**,
  using `assoc` at the edges, with every marker nested inside it (Typora `brush.expand`,
  `research/typora/source.md` §1.3; closest open implementation: rich-markdoc `richEdit.ts:55-57`). A caret in
  plain text reveals nothing. With a selection, the spans at both ends reveal (Typora `:6401-6415`); spans the
  selection merely covers do not.
- **Highlights** reveal like any inline span: `==` or the `<mark …>` and `</mark>` tags show, muted, while the caret
  is in the highlight; otherwise only the colour shows. This is what makes `<mark style=…>` readable at all.
- **Block markers** (`#`, list bullets and numbers, task boxes, `>`, table pipes) are drawn, not shown, and structure
  is edited with keys (Space, Enter, Backspace, Tab rules in D16), as in Typora (`expandSimpleBlock: false`,
  `frame.pretty.js:32585`), with two exceptions so a writer sees the Markdown behind the page (Sahil 2026-10-25;
  `research/editor-core/writing-feel.md` W4, W10):
  - **Headings (W4):** while a selection end is on an ATX heading's line, its `#`s and their space show in the
    line, muted, before the text; the text moves right by their width, the row keeps its height. Setext underlines
    and closing `#`s never show. (An earlier build hung them in a left margin, `EditorStyle::marker_gutter`; the
    margin is gone and the text column, thread dots and author bars are back where they were.)
  - **Items and quotes (W10):** a list item's bullet or number with its task box (`- `, `1. `, `- [ ] `), or a quote
    line's `>`, on the item's first line, shows as its source, muted, where it was drawn, while a selection end is
    inside it (`reveal::MarkerRegion`, from the marker's first byte to where the text starts); the drawing isn't
    painted meanwhile, and a ticked task's `- [x] ` isn't struck through with its text (Obsidian's way). The line's
    marker is its innermost one (`- > q`: the `>`, the bullet staying drawn; `> - q`: the `-`). Indentation and
    outer markers stay hidden; a selection that only covers a marker leaves it drawn, and a selection's end at a
    line's start (its association looking back) belongs to the line above.
  - **Stops:** where the text starts is the text's (the marker stays drawn there). ← from it steps into the marker
    a character at a time and ← from the marker's start goes to the line above (`commands::marker_floor`);
    arriving from another line, paragraph motions and clicks on the text land where the text starts
    (`caret_floor`). ⌘←, ⌘⇧← and ⌃A land where the text starts, from inside the marker too; ⌥← inside it goes to
    its start. Coming back from source mode, a caret in a marker stays (`page_selection`); one in indentation
    moves to the text.
  - **Keys:** typing, ⌫ and ⌦ edit the source like text (`[ ]`→`[x]`, `1.`→`2.`, `##`→`#`). Enter, ⇧Enter, Tab
    and ⇧Tab inside a marker act as at the text's start, and so does ⌫ at the marker's start
    (`commands::caret_out_of_marker`). pile's Vim: `0` to the marker's start, `^`/`I` to the text's, `h` stops at
    the marker's start; `+`, `-`, `gg`, `G` and `j`, `k` with a count or an operator (`3j`, `dj`) count columns from
    where each line's text starts and land in the text, never in a marker or hidden indentation; plain `j` and `k`
    and the arrows go by display rows, one step of ↓ and ↑ (`commands::layout::row_step`: a block caret sits on a
    character, so on the row that character starts when it starts one, and it lands on a row's last character, never
    at its end), `k` out of the page's first row opens the frontmatter (D26), and the x they aim at holds while the
    caret stays where they left it (Sahil, 2026-11-20, after feedback 2026-11-12: a paragraph is one line, and `j`
    crossed all of it, while `k` on the page's first line walked its rows and `j` on its last did nothing);
    Tab and ⇧Tab in Normal and Visual mode nest and lift list items only (`structure::nest_list_items`; a count
    repeats over the selection each time leaves, one undo step, Visual mode ends, `.` doesn't repeat them).
  - **Clicks:** a click in a shown source puts the caret there; a click on a drawn box ticks it.
  - **I4:** a heading keeps the rows its text takes with its `#`s shown, whether or not the caret is there
    (`layout.rs`, the same reserve as a display formula's source), since its `#`s show anywhere on its line and
    moving through headings never changes a height. List, task and quote lines keep only the rows their drawn
    text takes (Sahil, 2026-11-20, after feedback 2026-11-02 and -16: the old reserve left a spare row under
    about one task in nine of 80+ characters, moving the next item down); the caret inside such a marker can
    rewrap its line by a row until it leaves, as inline reveals do.
  - Not on an unparsed page (`Config::parse` off: no markers in its syntax, every line as written) nor in source
    mode, which shows everything.
  - **Bare markers:** a marker with nothing after it (`#`, `-`, `1.`, `>`) is text on every line (W2), so what is
    typed always shows.
- **Fences:** the whole fence (both fence lines) shows while the caret is inside the code block
  (atomic-editor `inline-preview.ts:439-452`). Diagram blocks go further: their source shows only while the caret
  is in them (D28).
- **Frozen while marked text exists and while the pointer is down** (atomic-editor's pointer-down freeze until
  100 ms after pointer-up, `docs/architecture.md:123-142`; silkdown's composition guard, `plugin.ts:68-71`).
  `RevealInput { head, anchor, assoc, freeze: Option<Freeze> }`; while frozen, the previous reveal set is mapped,
  not recomputed.
- **What still shifts:** revealing `**` changes a line's width and can change its wrap count. Line height never
  changes (I4). Typora accepts this; atomic-editor measured ~0.003 CLS per 10 caret moves for inline reveal against
  ~0.1 for block-level reveal (`docs/architecture.md:44-62`). Revealed markers are drawn in the muted marker colour.
- **Mid-typing flicker:** `**foo **` isn't emphasis by CommonMark flanking rules, so bold toggles on each space.
  While the caret is between delimiters it just typed, the span keeps its style until the caret leaves
  (atomic-editor `docs/architecture.md:277-289`).

### D11 — Layout: one shaped paragraph per block, a conceal map per block

- Each block is shaped with `window.text_system().shape_text(display_text, font_size, runs, wrap_width)` at its
  kind's font size. One size per call is GPUI's limit (`TextRun` has no size, `gpui/text_system.rs:1228-1241`) and
  Typora's model never needs more: a heading is its own block.
- `display_text` is the block's source minus hidden ranges. A **`ConcealMap`** per block maps display ↔ source with
  `clip(pos, Bias)` semantics: a position inside a hidden range snaps to its start with `Left` and its end with
  `Right` (Zed `fold_map.rs:1079-1100`). Hit-testing, caret placement, `bounds_for_range` and AccessKit all go
  through it. Blocks are small, so the map is a sorted vector per block, not a global tree.
- **A line break inside a paragraph shows as a line break** (`LineBreaks::Shown`, the default), as Typora and
  Obsidian show it in the editor (`research/typora/hands.md:312`; Obsidian's "Strict line breaks" is off by
  default), and as Sahil's notes are written; ⇧⏎ inserts one and the caret stays on the new row (Typora 0.9.71's
  caret jump, `typora-bugs.md` row 21). `LineBreaks::Joined` is CommonMark's and GitHub's rendering: a paragraph's
  lines flow as one, each soft break a space. Paragraph keys (⌃A, ⌃E, ⌃K, ⌥↑/⌥↓, triple-click) take the paragraph
  as it shows in either mode (decided 2026-10-24, after the E3 headful run showed both sides).
- **Caret stops are visible graphemes.** Motion steps, then clips; motion code never knows about hiding (Zed
  `movement.rs:39-47`). Because the reveal rule shows markers next to the caret, the caret never needs to enter a
  hidden range, which avoids CM6's two-stops-per-atom problem (`cm6-view.md` §1.3).
- **Inline atoms** (checkbox, inline image) are `LineFragment::Element { width, len }` between shaped text runs, as
  Zed lays out fold placeholders and inlays (`element.rs:7354-7372`).
- **Caches:** GPUI's two-frame `LineLayoutCache` handles reshaping of unchanged lines
  (`line_layout.rs:458-485`). pile-editor keeps a `BlockLayout` cache keyed by `(block id, content hash, width,
  reveal key, style epoch)` holding the wrapped lines, the conceal map and the measured height. The edited block is
  laid out **synchronously before** input handlers and bounds queries read it; zorite and Vellum both carry
  one-frame-stale geometry bugs from not doing this (`block-editor/gpui.md` §2.3).
- **Mixed sizes inside one line** (superscript, inline math) are rendered as inline atoms. If a real need appears,
  Cditor's Parley-shaping-painted-through-GPUI bridge (`layout_adapter/paint.rs:150-341`) is the escape hatch.

### D12 — Heights, viewport and scrolling: one element, a pixel height tree, an anchored scroll

- **One `EditorElement`** lays out and paints the visible blocks itself, rather than GPUI's `list()`. Cross-block
  selection painting, vertical motion, hit-testing, IME geometry and AccessKit runs all need every visible block's
  layout in one coordinate space, and motion past the viewport needs height estimates for blocks `list()` has
  never rendered (`zed.md` §5.2; `block-editor/gpui.md` §4).
- **Heights:** `SumTree<BlockHeight { px, measured }>` aligned with the block tree. Estimates come from an oracle
  (`line_height(kind) × estimated_rows(len − hidden, width)`) that refreshes when a new line height appears; layout
  overwrites estimates with measurements; an edited block keeps its old measured height until re-laid out
  (CM6 `heightmap.ts:12-75, 315-334`).
- **Viewport:** visible range plus 1,000 px of over-render biased toward the scroll direction, recomputed only when
  the current one no longer covers the screen (hysteresis, CM6 `viewstate.ts:391-436`), plus the blocks holding the
  selection's endpoints so the caret and IME always have real geometry (`viewstate.ts:194-205`).
- **Scroll position is `(block id, offset px)`,** not a pixel y (Zed `scroll.rs:35-57`). After an edit the anchor is
  mapped through the change; after layout the difference is corrected, but only while focused or within 100 ms of
  user scrolling, and any user scroll drops the anchor (CM6 `editorview.ts:426-500`).
- **Autoscroll requests are data** resolved in prepaint with fresh metrics (Zed `autoscroll.rs:493-496`,
  `element.rs:8656-8683`). The normal margin is Typora's 140 px (`research/typora/source.md` §3).
- **Layout converges in a bounded loop:** lay out visible blocks → if measured heights moved the anchor, correct →
  lay out again, at most a fixed number of passes with a debug assertion beyond it (Zed's depth-limited
  re-prepaint, `element.rs:9257-9279`; CM6's 6-iteration loop with "Viewport failed to stabilize").

### D13 — Input and IME

- **One `EntityInputHandler` on the editor.** GPUI activates one handler per frame
  (`gpui/window.rs:5253-5267`); one owner keeps cross-block selection, undo and the change stream in one place.
- **The IME sees the active block only** via `text_input_editable_range` (`gpui/platform.rs:2327-2343`), as CM6's
  EditContext path exposes a window of the document (`domobserver.ts:530-534`).
- **UTF-16 conversion goes through the rope's metric** (O(log n)), never through `str` scans.
- **Composition is real document text** inside one transaction group, drawn with an underline decoration; the
  commit joins the group (Zed `input.rs:2948-3086`). While marked text exists: auto-pair, input rules and list
  continuation are off (Zed disables autoclose for dead-key layouts, `input.rs:3040-3047`), and reveal is frozen.
  Enter during composition commits first; a composition never spans a block split (CM6 refuses multi-line
  compositions, `docview.ts:610-611`).
- **`bounds_for_range` returns the real union rectangle** of the range from the block layout, wrap- and
  conceal-aware. Zed returns a caret-sized rectangle and has an open bug about it (#59636).
- **`character_index_for_point`** goes through the conceal map with `Bias::Left`.
- `window.invalidate_character_coordinates()` after every selection or layout change (Zed `selection.rs:1543`).
- **Not copied:** the IME selection mapping in GPUI's `examples/input.rs`, which is wrong (#64389, open).
- **Platform gap:** gpui-pre-macos has no way to tell AppKit to discard marked text (no `discardMarkedText`;
  `zed.md` §4.3). Without it, a dead-key backtick left pending survives a click and lands at the old position
  (#62058, open); backtick is markdown's code marker. pile carries a vendor patch to `gpui-pre-macos` that sends
  it when AppKit holds marked text and the app reports none (no new API, `e4/ime.md` §4.2): the editor ends its
  composition on mouse-down, focus loss, ⌘Z and commands, and its per-frame invalidate does the rest. Offered
  upstream (`e4/upstream-pr.md`).

### D14 — Motion, segmentation and deletion

- **Pure commands** (logical character and word motion, deletion, newline, select word and line, history) are
  `fn(&EditorState) -> Option<TransactionSpec>` in pile-markdown. **Layout-dependent commands** (vertical motion,
  visual line boundaries, visual left/right in bidi text) take `&dyn Layout`, implemented by pile-editor (CM6 puts
  these on `EditorView`, `cm6-state.md` §6.8).
- **Vertical motion** is CM6's y-scan: step half a line in y, hit-test at `goal_x`, stop when the found position's
  midline has passed the start (`cursor.ts:128-137`). It handles headings, wrapped lines, tables and images without
  special cases, and falls back to height estimates outside the laid-out region.
- **Graphemes:** extended clusters from `unicode-segmentation 1.13` on each block's contiguous text (never the
  chunked `GraphemeCursor`, which has open correctness and panic bugs #115, #139, #170). This matched AppKit's →
  stops in all eight scripts tested on a real `NSTextView` (`infra.md` §2.2).
- **Backspace is not plain cluster deletion on macOS:** AppKit deletes a whole cluster for Latin, Cyrillic, emoji
  and Hangul, but one code point at a time for Arabic, Hebrew, Indic, Thai, Lao, Khmer and Myanmar (probe,
  `infra.md` §2.2). pile-markdown follows AppKit, with a Unicode Script lookup for the base character.
- **Words:** a `WordBreaker` trait with two queries, motion boundaries and the word at a point, because AppKit has
  two granularities (⌥→ stops at `CFStringTokenizer` boundaries, 北京大学 as one word; double-click and ⌥⌫ split
  北京|大学). **Each platform uses its own segmenter** (decided 2026-10-10), so word motion feels native everywhere
  and costs nothing where the OS already has one:

  | Platform | Segmenter | Cost |
  |---|---|---|
  | Any (pile-markdown's default) | UAX #29 (`unicode-segmentation`) plus AppKit's skip-separators rule: matched AppKit exactly for Latin, markdown punctuation, Hebrew, Devanagari and emoji (`infra.md` §2.2) | none |
  | macOS | `CFStringTokenizer` for spans with CJK or Thai: exact AppKit parity | none: system framework |
  | Windows | ICU's break iterator (`ubrk_open`), part of Windows since 10 1703 (`icuuc.dll`) and in `icu.dll` since 1903 ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/intl/international-components-for-unicode--icu-)). Whether its data includes the CJK/Thai dictionaries is checked when the Windows port starts | none: system DLL |
  | Linux | `icu_segmenter` dictionaries (matched AppKit's double-click for Chinese and Thai), in Linux builds only; there is no system segmenter to rely on | +~3.8 MB |
- **Kill ring:** ⌃K kills to the end of the paragraph into a buffer separate from the clipboard and ⌃Y yanks it
  (verified on `NSTextView`, `infra.md` §3.2).

### D15 — Keys: pile-editor's own macOS keymap

GPUI ignores the selector AppKit resolves and re-dispatches the original keystroke
(`gpui-pre-macos/window.rs:3481-3497`), and ⌃ chords never reach AppKit's text system (`:2708-2737`). So no GPUI
app gets the Mac text keys for free, and gpui-base binds only some of them (⌃A goes to the visual line start, which
AppKit doesn't do).

- pile-editor ships a keymap reproducing `StandardKeyBinding.dict` (decoded in `infra.md` §3.1), with actions named
  after the selectors (`MoveWordLeft`, `MoveToBeginningOfParagraph`, `DeleteToEndOfParagraph`, `Yank`, `Transpose`,
  `InsertNewlineIgnoringFieldEditor`, …). A table-driven test checks every binding against the decoded dictionary.
- Semantics verified on a real `NSTextView`: ⌘←/⌘→/⌘⌫ act on the visual line, ⌃A/⌃E/⌃K on the paragraph; Home,
  End, PgUp and PgDn without modifiers scroll without moving the caret.
- Printable keys are never bound in the editor context, so GPUI's "IME first for printable keys" path keeps working
  (`window.rs:2637-2776`).
- Markdown keys (⌘B, ⌘I, ⌘K, ⌘1–⌘6, ⌥⌘T, …) are Typora's defaults (`research/typora/style.md` §8), as commands the
  host can rebind.
- `~/Library/KeyBindings/DefaultKeyBinding.dict` is not honoured; open question 6.

### D16 — Structure editing, input rules and auto-pair

Behaviour is specified by Typora's observed rules (`research/typora/hands.md` §2-3, `source.md` §4-5), checked
against Muya's test names (`research/block-editor/muya.md` §4, §10), and settled for writing feel by the rule set
W1–W10 of `research/editor-core/writing-feel.md` §4 (measured against Typora, Obsidian and pile's old editor; Sahil's
decisions of 2026-10-25), replayed key by key in `research/editor-core/writing-sessions.md`.

- **Enter in pile writes one line break** (`EnterMode::Line`): pile switched to Typora's new paragraph
  (`EnterMode::Paragraph`) on 2026-10-25 and Sahil reverted it that evening after trying it; lists still continue
  and ⇧Enter is a line break too. W6 below is Line mode's part of the rules. `EnterMode::Paragraph` (a blank line
  between, ⇧Enter the line break; a marker typed on the next line can never reshape the line above) stays Typora's
  and other hosts' option, and the editor's default.
- **The line being typed is provisional** (W1, I4′) from its first edit until the selection leaves it, Enter is
  pressed, or undo/redo or an external change replaces it. Moving the caret over lines never changes anything.
- **A bare marker is text, everywhere** (W2): a line that is only `#`…`######`, `-`, `*`, `+`, `>`, `1.`, `1)` shows
  as typed, in paragraph style with the marker colour. Enter on it is Enter on a text line; Backspace takes one
  character.
- **Convert on Space** (W3): `- `, `* `, `+ `, `1. `, `1) `, `> `, `- [ ] `, `- [x] ` become a bullet, number, bar,
  box at once, `# `…`###### ` a heading (its `#`s show in the line on the caret's line, D10). On the provisional
  line an empty `- `/`* `/`+ `/`1. `/`1) ` straight under text shows as an empty item. **On Enter or leaving the
  line** (W5): a setext underline, `---`/`***`/`___`/`- - -` and an opening fence ```` ``` ````/`~~~` show as typed
  text while typed, nothing above or below changing; Enter converts (the fence closes with the caret inside, the
  rule gets a line after it), leaving the line lets them read as CommonMark reads them. `|a|b|` converts on Enter.
  Conversion is a source edit only when the source must change (it usually doesn't: `- ` already is a list).
- **Enter on an underline straight under text writes a blank line above it** (W6, Line Enter): `text⏎---⏎` is a
  rule (`text\n\n---\n\n`), `-` and `===` stay text. pile never makes a setext heading out of typing.
- **Enter** continues lists and tasks (copying the sibling's marker style, `*   ` stays `*   `,
  `hands.md` §9; a ticked task's next one starts open), leaves an empty item one level (out one level when nested,
  the list ending with a blank line at the top level), leaves an empty quote line with a blank line (W7), splits
  inline formatting balanced (Typora `smartSplit`, `source.md` §5.2). Enter in a table's last row leaves the table.
- **Backspace** (W7): at an item's text start the whole marker goes at once, box and bullet together (a nested
  item moves out one level, a top-level one becomes a paragraph after the list); on an empty item it does what
  Enter does; right after the space that committed a marker it removes only that space (`- ␣⌫` gives back `-`);
  at a heading's text start the heading becomes a paragraph; after a rule, the first press selects it.
- **Tab / Shift-Tab** (W8) nest an item under its previous sibling and move it out one level, every item kind
  including an empty task, with the list's existing indent unit and everything in the item; on a list's first item
  Tab does nothing and on a top-level item Shift-Tab does nothing. A selection moves every item it touches, the
  first line's own item even when the selection starts in its indentation (Vim's Visual Line). Elsewhere a tab in
  text, the indent unit in code. Inside a marker shown as its source (W10) these keys, Enter, ⇧Enter, and ⌫ at the
  marker's start act as at the text's start.
- **Vim in pile** lives in its own crate, `crates/pile-vim` (no dependencies, no GPUI), moved out of pile so the
  writing-sessions harness runs the real Vim on a `vim:` session (S49) and applies its effects as the pad does;
  headful replay (`session_replay`) refuses those sessions, since a scratch pile starts with Vim off.
- **↓ from a code block's last line leaves the block** past its closing fence; ↑ into a block from below lands on
  its last code line (W9).
- **Auto-pair:** brackets and quotes on, markdown symbols off by default (Typora's defaults); typing a closer steps
  over it; Backspace after an opener deletes both; a selection is wrapped. Each pairing is its own undo step.
  Off while marked text exists (D13).
- **Pasting a URL** (as Zed, CodeMirror, GitHub, VS Code and Obsidian 1.11 do, `research/editor-core/parsing.md`
  §7.5). When the clipboard is exactly one URL (`http`, `https` or `mailto`, no spaces):
  - **over a selection,** the selection becomes `[selection](url)`: two inserts, `[` and `](url)`, so the selected
    bytes don't change (I1), in one undo step that gives back the selected text;
  - **with nothing selected,** the paste writes `[url](url)` (Sahil's call, 2026-10-24: a link in any Markdown
    tool, not only those with GitHub's autolinks; other editors paste the URL bare, `parsing.md` §7.5), in one
    undo step;
  - **plain instead** when the selection is itself a URL (it is replaced), spans a line, crosses the edge of a span,
    contains `[` or `]`, or sits in code, a link, an image, inline HTML, a table cell or frontmatter;
  - a URL with unbalanced parentheses or spaces is written `[selection](<url>)` (`[url](<url>)` with nothing selected);
  - ⇧⌘V always pastes plain. pile never fetches a page title (D24: no remote content).
- Every structural command is a minimal `ChangeSet` (I1) with `Isolate::Full` history (D6).

### D17 — Tables and code blocks

**Tables** (Typora's single largest feature and two of its data-loss bugs, `releases.md` §2.5):

- A `Table` top block is rendered as a **grid block widget**. Long cells **wrap** and their row grows. A row is one
  source line, so its height is only ever how far its cells wrap: there is no row height to set, and nothing to
  store.
- **Column widths are the delimiter row.** When the dash runs differ (`|---|-----------|`), columns share the page
  width in proportion to their dashes. This is pandoc's rule: when a pipe table wraps, "the relative cell widths
  [are] determined by the number of dashes in the line separating the table header from the table body" (pandoc
  manual, pipe tables). When the runs are all equal (`|---|---|`, what nearly every table has), columns are sized
  from their content between a minimum and a maximum. When the columns' minimums don't fit, the table scrolls
  sideways inside the widget (Typora `base.css` `figure{overflow-x:auto}`, `style.md` §2).
- **Resizing a column** is dragging the border between two columns. Width moves between those two, and both reflow
  as you drag. Letting go writes the new dash counts into the delimiter row, one edit that ⌘Z takes back; no other
  line changes, padded rows included (I1), so a padded table's source can stop lining up after a resize. Every run
  keeps at least three dashes and its alignment colons. Double-clicking a border fits that column to its content;
  **Reset Column Widths** in the right-click menu sets the runs back to equal (content sizing). GitHub, Obsidian
  and Typora ignore dash counts and show the table as they always did; pandoc uses them as meant.
- **Cells are source ranges.** A caret in a cell is an ordinary source position; typing in a cell is an ordinary
  edit of that row's line. The grid never flips to source wholesale (a "category-killing" failure,
  silkdown `docs/ux-guide.md:650-663`).
- **Keys:** Tab / Shift-Tab to the next / previous cell selecting its content (Tab in the last cell adds a row),
  Enter to the cell below and out of the table from the last row, ⌘Enter adds a row, ⇧⌘⌫ deletes one, ⌥↑/⌥↓ move
  a row (Typora, `hands.md` §4).
- **Source style is preserved:** rows nobody edited are never re-padded. A row pile-editor creates copies its
  neighbour's style (padded or compact); a column added to a padded table pads that column only. Typora keeps an
  untouched table verbatim and pads to 4–60 columns once it restructures (`source.md` §6); pile-editor never
  re-pads rows the user didn't touch. `|` inside a cell is escaped except inside code spans.
- Table model operations (insert/delete row and column, move, align) are pure functions in pile-markdown from
  `(Table, op) → ChangeSet`, property-tested for minimality.

**Code blocks:**

- A fenced or indented code block is a **card block widget** with the code font, its own line height, and the
  language label at the top right shown while the caret is inside (Typora, `hands.md` §5).
- **Highlighting** comes from a host `Highlighter` trait (`fn highlight(lang: Option<&str>, text) -> Vec<(Range,
  CodeClass)>`), run off the UI thread and cached by `(block id, content hash, language)`; until it returns, the
  block shows unhighlighted. `CodeClass` is a fixed vocabulary of nine classes: plain, comment, string, number,
  keyword, type, function, constant, operator (gpu-lexer's output classes, `~/ref/gpu-lexer/architecture.md:5`),
  so an `EditorStyle` colours code the same whichever highlighter produced it, and a theme like xydark's Oceanic
  palette maps onto it directly. pile-editor ships no highlighter of its own.
- **Which highlighter pile provides is measured in E6, not chosen now.** Three candidates:

  | Candidate | For | Against |
  |---|---|---|
  | syntect | Pure Rust, TextMate grammars, every language Sahil uses | Grammar bundle size; regex cost per block |
  | tree-sitter-highlight | Exact for its grammars | A grammar per language (0.5–1 MB each, `research/awesome-gpui.md` §2.1) |
  | gpu-lexer, ported to the CPU | MIT, one 41,321-weight model (31 KB) for every language, no language tag needed; 83.0% per-part agreement with Shiki on held-out code (`~/ref/gpu-lexer/MODEL_CARD.md`) | Colours 33% of plain tokens; its card names Markdown, SQL and shell as weak; it runs on WebGPU, which GPUI doesn't expose, so it means porting its tokenizer and ~1,100-line shader to Rust (its authors note CPU wins for small snippets anyway) |

  Sahil's fences pull both ways: of ~7,800 code blocks in his notes, skills and docs (2026-10-10 count), **20% have
  no language**, which only gpu-lexer can colour, while bash/sh are 34% of the labelled ones, Python 21%, Go 9%,
  SQL 3.5% (gpu-lexer's weak spots include his most common). E6 measures each on that corpus: binary size, p99
  latency per block, agreement with a reference labelling, and the false-colour rate on plain tokens (the "calm"
  measure). A grammar for labelled fences plus the model for unlabelled ones is a possible outcome.
- **Measured and chosen (E6, 2026-10-24): syntect.** On 1,003 of Sahil's labelled fences against Shiki, syntect agrees
  on 94.8% of parts and false-colours 2.5% of plain ones; tree-sitter 68.1% / 32.7%; gpu-lexer 77.4% / 35.9%. On 100
  hand-labelled shell blocks (arguments plain), pile's provider agrees on 96.9% and false-colours 8.3%. Of 100
  unlabelled fences, 72 are plain by nature (output, trees, prose), so unlabelled and `text` fences stay plain and
  no gpu-lexer port is made. Remeasured counts: 4,485 fences, 24.6% unlabelled; bash and sh 47.5% of the labelled.
  +0.57 MB; p99 2.7 ms per block, always off the UI thread (`research/editor-core/e6/code-images.md` §1.4,
  `e6/highlight-eval/`).
- **Caret in and out:** ↑ on the first line and ↓ on the last leave the block keeping `goal_x`; an empty paragraph
  is always available after a code block or table at the end of the document, written to disk only when it gets
  text (Typora's "unholdable" paragraph, `source.md` §7).
- Tab inside a code block inserts the block's indent unit; Shift-Tab outdents.

### D18 — Style and host API

- **`EditorStyle`** (fonts, sizes per block kind, line heights, colours for text, markers, URLs, selection, caret,
  code, table rules, focus-mode dim), supplied by the host. pile-editor depends on GPUI only, not gpui-kit, so any
  GPUI app can use it; pile maps its own `Style` into it.
  Two rules from Sahil's first day on it (2026-10-25): **bullets are drawn**, not the font's `•` (Iosevka's is a
  third of its x-height and read as a dot), a disc, ring and square by level at `EditorStyle::bullet_size` (0.32 em,
  about 0.6 of the x-height, between Obsidian's half and Typora's two thirds), centred on the x-height of the line's
  font, so an item with nothing typed yet (GPUI shapes an empty line with no ascent or descent) has its bullet, box
  and caret where its first letter will put them (Sahil, 2026-10-26); and **quiet
  colours on a highlight** (revealed markers and tags, URLs, struck text) move toward the text's colour until they
  reach 3 : 1 against the highlight as painted (a revealed `<mark style=…>` in the faint marker grey was about
  1.2 : 1 on its own green wash on the dark page), keeping the highlight whole behind its source.
- **Host API:** `MarkdownEditor::new(text, config, style, providers, cx)`; `text()`, `selection()`,
  `dispatch(command)`, `apply_external(changes, origin)` (for reloads and agent writes); events `Changed { changes,
  origin, version }` and `SelectionChanged`. **Providers:** `Highlighter`, `ImageSource` (async, returns size and
  pixels), `LinkOpener`, `WordBreaker` (default given). pile's edit log subscribes to `Changed`.
- **View modes:** source mode is the switch's (E5): pile as it looks today, styled source with every marker
  visible, for when you want to see and edit the raw Markdown; toggled from View → Source Mode with a key, keeping
  caret and scroll exactly (which Typora took until 1.13 to get right, `releases.md` §2.1). Focus, typewriter and
  private modes are D25. Find and replace highlights matches through hidden markers by revealing them.

### D19 — Accessibility and bidi

- **Accessibility:** the element's role is `MultilineTextInput`; it emits synthetic `TextRun` leaves in document
  order, one per (block, visual line, style span) and at most 255 graphemes (AccessKit indexes with `u8`,
  `accesskit-0.24.1/src/lib.rs:1580`). The text is the **displayed** text; `character_lengths` are grapheme byte
  lengths; `word_starts` come from the same `WordBreaker` as motion (AccessKit warns that mismatched word boundaries
  give "unpredictable results", `lib.rs:2048-2072`). Node ids are `(block id, line index, run index)` so they
  survive edits elsewhere. The template is parley's `examples/editor/src/accessibility.rs`; GPUI's own guide
  example counts chars, not graphemes, and is not copied. `SetTextSelection` is ignored while composing (Masonry
  `text_area.rs:837-841`).
- **Bidi:** CoreText already orders RTL glyphs, but GPUI's index↔x mapping and wrapping assume left-to-right
  (`line_layout.rs:108-117, 193`). Paragraph direction per block from the first strong character
  (`unicode-bidi 0.3.18`), logical-order line breaking, a level-aware index↔x map and visual arrow motion. zorite's
  `gpui-bidi 0.1.1` (MIT, `gpui-pre 0.3`) implements this for GPUI and is adopted or vendored after a compile check
  against 0.3.8.

### D20 — Testing: what proves each invariant

| Layer | Test | Proves |
|---|---|---|
| Text, ChangeSet | proptests of the CM6 laws (`test-change.ts:239-316`), CRLF-heavy text, ropey small chunks | I1, I3 |
| History | CM6's history suite ported with an injected clock; Typora's grouping cases from `hands.md` §10 | I6 |
| Syntax | differential oracle after every edit; locality floor; spec sweep × hazard alphabet; fuzz; super-linearity; range goldens per span kind | I9, I10 |
| Decorations | reveal tables in the style of silkdown's `reveal.spec.ts` (caret positions × expected visible markers); a compile-fail test that reveal cannot build a block decoration | I4, D10 |
| Commands | Typora's input-rule, Enter, Backspace, Tab and auto-pair tables (`hands.md` §2-3) as table tests; **byte fidelity**: random documents from the 905-file corpus × random command scripts, asserting bytes outside each `ChangeSet` are identical | I1, D16 |
| Tables | model ops minimal and style-preserving; Typora's table scenarios (`hands.md` §4); a resize changes only the delimiter row, and equal runs size by content | D17 |
| Compatibility | every command over the corpus writes only D24's syntax; a stock GFM parser sees the same text and blocks before and after each command, apart from the edit itself | I11, D24 |
| Element | headless GPUI flows through real bindings (pile's harness), layout snapshots through the headless Metal renderer, scroll-anchor stability under edits above the viewport | D11, D12 |
| IME | `replace_and_mark_text_in_range` sequences for Japanese, Chinese, Korean and dead keys in headless GPUI; reveal frozen; one undo group; plus a manual matrix on real input methods before each release | I7, D13 |
| Keymap | every binding against the decoded `StandardKeyBinding.dict`; AppKit parity cases from the `probes/appkit` Swift probes | D15 |
| View modes | private mode: every string shown has the real one's byte length and character classes, no real word of three or more letters appears on any surface (headless render), and the layout is identical with the mode on and off; focus and typewriter flows | D25 |
| Frontmatter | ↑ from the first line opens it and ↓ past it folds it; a selection, ⌘A or Backspace from the page never reaches a folded frontmatter; the scroll keeps the page's line while it opens | D26 |
| a11y | the AccessKit tree for a fixture document: runs ≤255 graphemes, ids stable across an edit in another block | D19 |
| Performance | D21's budgets in CI | I10 |
| Crash-freedom | fuzz targets per PR and nightly; super-linearity tests; small-stack parse tests; a `ParserFault` flow test that a forced panic leaves the window plain and editing working | D23 |

Every permanent test follows pile's rule: it must fail when the behaviour breaks (mutation-checked when written),
and it never pins wording or incidental structure.

### D21 — Performance budgets

| Measure | Budget | Today / evidence |
|---|---|---|
| Window reparse per keystroke (paragraph, heading, table) | ≤ 50 µs p99 | 5 µs p50, 15–23 µs p99 in 1 MB of pile's docs (2026-10-24, `parsing.md` §7.7) |
| Window reparse inside a long list (the whole list) | ≤ 2 ms for 150 KB | 0.93–1.16 ms for a 150 KB list with a link and bold on every item; pulldown-cmark alone takes 0.6 ms |
| Full parse (synchronous up to 2 MB) | ≤ 9 ms p99 per MB | 4.2–4.9 ms; pulldown-cmark alone 2.5–2.7 ms (budgets reset 2026-10-24 at twice the measured cost: the old 2.7 ms was pulldown's time alone, `parsing.md` §7.7) |
| Keystroke → frame, CPU, 25 KB page (headless) | ≤ 2 ms p99 | 2.2 ms p99 with today's editor (`docs/SPIKES.md`) |
| Keystroke → frame, CPU, 1 MB document | ≤ 4 ms p99 | target |
| Keystroke → painted, real window | within the next frame | 17.9 ms p99 at 60 Hz today (`docs/SPIKES.md`) |
| Scroll frame, CPU | ≤ 4 ms p99 | target |
| Open a 1 MB file to first frame | ≤ 50 ms | target |
| Undo history memory | proportional to edits, not document size | inverted changes (D6) |

### D22 — Versioning and publishing

- Both crates start at `0.1.0` and follow semver; `pile-markdown` is usable without GPUI and can stabilise first.
- A pile-editor release pins the same `gpui-pre` as gpui-kit and moves only when gpui-kit does; the release notes say
  which gpui-kit it matches.
- `NOTICE` lists ported and vendored code and its licences (CodeMirror 6 MIT, pulldown-cmark MIT (D23), parley
  example Apache-2.0/MIT, velotype Apache-2.0 if any code is taken, gpui-bidi MIT). **No code from Zed's GPL
  crates** (rope, text, editor, multi_buffer, language); they are read for ideas only.
- docs.rs documentation with a runnable minimal example app, and pile as the real one.

### D23 — Parsing never crashes the editor

Sahil's bar (2026-10-10): the markdown parser never crashes. Measured while deciding this
(`research/editor-core/probes/never-panic/`):

- **pile was crashable by a typed document.** pulldown-cmark 0.13.4's offset iterator panics on `- [o]:u` followed by
  a line of spaces and a tab (issue #1129). pile's release build aborts on panic, so a day page containing it would
  have closed pile on every launch. Fixed in pile (`e1aa85b`) by moving to upstream `main`, with a regression test.
- **No release has the fix.** The 0.13.x releases branch from 0.13.0 (Feb 2025); `main` fixed #1129 in `edee73b`
  (2025-02-15, found by bisecting) and it was never released. 0.13.4 also panics on #1084's input and is quadratic on
  footnote definitions with footnotes on (100k definitions: 2.29 s on 0.13.4, 33 ms on `main`).
- **Upstream doesn't fuzz the editor's path.** Its fuzz target iterates events (`fuzz/fuzz_targets/parse.rs`); nothing
  exercises `into_offset_iter`, where #1129 lives. A libFuzzer target on that path, seeded with Sahil's markdown,
  rediscovered #1129 on 0.13.4 in about 3.5 minutes (4.1M inputs). `main` under the same target:
  25 minutes, 6 workers, 42.1M inputs: **no failure with pile's options or with
  none**; 2,737 failures with every option on, all one family: the unreleased `:::` container extension reports a
  range past the end of the text (`:::s`, 4 bytes → `ContainerBlock` at `0..5`). An editor slicing by that range
  panics. pile never enables that extension, the vendored copy's option set is fixed in code, and the bug goes
  upstream.
- **Depth doesn't overflow the stack.** 1M nested `>`, brackets and emphasis and 3,000-deep lists parse in linear time
  on both versions; nothing recursive was hit.

Four layers, each covering what the one before can't:

1. **Own the parser source.** pulldown-cmark (MIT, 14.8k lines) is vendored as a private module of pile-markdown at a
   reviewed `main` commit, recorded in `VENDOR.md` with every local change. crates.io refuses git dependencies, and a
   crash fix can't wait for upstream's release cadence. Each fix goes upstream as a PR; when a release contains
   everything the vendored copy has, pile-markdown depends on it and the copy is deleted.
2. **Fuzz the paths pile uses, continuously.** cargo-fuzz targets: the offset iterator over pile's option sets,
   asserting every range is in bounds and on a char boundary; ingest into `TopBlock`s; edit scripts through
   `EditorState::apply` with the differential oracle (D7); and a super-linearity layer in the style of upstream's
   `dos-fuzzer` plus the probe's 30 repetition patterns as permanent `n` vs `2n` tests. Seeds: the CommonMark spec,
   upstream's regression specs, Sahil's corpus and every crasher ever found. Each PR runs every target for 5 minutes;
   a nightly run goes for hours. Any finding becomes a failing regression test before it is fixed. (ASan builds hang
   at startup on this macOS; Rust needs none to catch panics, so targets build with `-s none`.)
3. **Our side can't panic by construction.** pile-markdown's syntax and decoration modules deny `clippy::unwrap_used`,
   `expect_used`, `panic`, `indexing_slicing`, `string_slice` and `unreachable`. Ingest checks every range the parser
   returns (in bounds, on a char boundary, inside its parent) and treats a bad one as plain text. Tree walks are
   iterative, and parse tests run on a thread with a 256 KB stack so recursion fails in tests, not for users.
4. **Contain whatever is left.** pile builds with `panic = "unwind"`, and each window parse plus ingest runs under
   `catch_unwind`. On a panic, that window shows as plain paragraphs (text visible, unstyled), the document is
   untouched (parsing never writes), editing continues, and the next edit retries. The input goes to the host as a
   `ParserFault` event; pile writes it to `.pile/faults/` so it becomes a regression test. Measured cost: pile's
   release binary goes from 11.6 to 13.8 MB (+2.2 MB, within the 20 MB budget). Hosts that build with
   `panic = "abort"` lose only this layer.

What `catch_unwind` can't catch, the layers above cover: stack overflow (no recursion, small-stack tests), aborts
(none in the parser path), and hangs (the super-linearity layer, and parses above the threshold already run off the
UI thread, D7).

### D24 — Compatibility: the Markdown other tools read, and nothing else

The file is the product. Someone who opens a pile page in Obsidian, Typora, iA Writer, GitHub or a terminal sees
what pile shows, without the styling; someone who stops using pile loses nothing. pile is not a layer anyone has to
learn or carry.

- **pile reads and writes:** CommonMark 0.31.2; GitHub's tables, task lists, strikethrough and autolinks; YAML
  frontmatter; Obsidian's `[[links]]`, `![[embeds]]` and `==highlights==`, and the Highlightr plugin's
  `<mark style="background: #RRGGBBA6;">` for other colours; pandoc's dash-count column widths (D17).
- **pile writes nothing else.** No pile syntax, no HTML comments carrying settings, no attributes on blocks. A
  feature that needs to put something in a file uses a form one of these tools already reads, or it stays out of
  the file.
- **Nothing about how a document looks lives outside it.** Column widths and highlight colours are in the bytes or
  nowhere. pile's private folder (`.pile/`) keeps the edit log, history and thread anchors: what happened to a
  document and what was said about it, never what it is.
- **Reading is generous, writing is minimal (I1).** Inline HTML from the subset pile renders (`<img>`, `<sub>`,
  `<sup>`, `<br>`, `<u>`, `<mark>`: everything in Sahil's notes) is drawn; any other HTML, and anything pile can't
  render, shows as styled source and survives byte for byte. pile never runs scripts or loads remote content.
- **Not MDX** (decided 2026-10-23). MDX is JSX and JavaScript expressions in Markdown, needs a JS runtime, and
  reads ordinary Markdown differently (indented code, `<https://…>` autolinks, HTML comments, a bare `<` or `{`;
  mdxjs.com, "What is MDX"); 56 of Sahil's 2,205 notes contain one of those. What components give, pile gets from
  forms other tools read: fenced blocks with a language, GitHub's `> [!NOTE]` alerts, the HTML subset. MDX can be
  an export format.
- Rules out: a document model between the bytes and the screen (velotype's, Muya's), a sidecar of display
  settings, "pile-flavoured" Markdown.

### D25 — View modes: focus, typewriter, private

All three change only how the page is painted or scrolled, never its layout or its bytes (I4). Each is a View menu
item with a key, and none is saved in the file. They come after tables (E7).

- **Focus** (built 2026-10-25, View → Focus Mode, F8). Everything outside the caret's leaf block (a selection lights
  its ends' blocks and all between) fades under a veil of the page's colour at 70 %, painted before the caret
  (`e7/modes-find.md` §1): in a table the caret's row stays, in code the caret's line, in a list the item's own
  text. The swap is instant, with no fade to wait for. A wheel or page-key scroll lifts it so you can read around,
  in focus mode alone too (Typora only with typewriter on), and so does the outline's jump; the next selection
  change or edit brings it back.
- **Typewriter** (built 2026-10-25, View → Typewriter Mode, F9). The caret's row stays at the middle of the window:
  half a viewport of room above the first line and below the last, from padding and overscroll, never layout;
  arrows, Enter, undo and find jumps centre at once, typing re-centres about 200 ms after it pauses rather than on
  every keystroke, which makes it judder, and clicks, drags, the wheel and edits from elsewhere never centre (row
  35); wheel input is ignored until it has been quiet for 60 ms after an automatic scroll, so the two don't fight
  (Typora's numbers, `source.md` §3); turning it on or off keeps the top line (row 138).
- **Private,** for showing pile to people without them reading real notes (Sahil's feedback, 2026-10-23, after
  fold.money's and Arc's demo modes). The page has to look **used**, not hidden, or nobody can judge the tool, so
  every word is shown as a **made-up word of the same shape**: the same length and capitals, built from syllables so
  it reads like a language rather than noise (`Morning pages with Ana` → `Pelving darit lomo Esu`). Punctuation,
  spaces and Markdown syntax stay; digits become other digits; links keep their `https://` and dots. Styling comes
  from the real text's parse, so headings, bold, highlights, links and tables look exactly as they do.
  - **The words can't be worked back out.** Each replacement is BLAKE3 in its keyed mode over the word and the
    word before it on the line, with a 256-bit key from the system's secure random source, made each time the
    mode is turned on and kept only in memory. Without the key nothing maps back, and knowing what some words say
    reveals neither the key nor any other word. Because the word before takes part, a common word comes out
    differently in different places, so counting words gives nothing away. Two screenshots taken without turning
    the mode off share a key; turning it off and on makes the next ones unrelated.
  - **Byte lengths are kept:** an ASCII letter becomes an ASCII letter, a two-byte letter a two-byte letter of the
    same script, a CJK character a CJK character. So every byte offset in what's shown is the offset in the real
    text: the caret, selection, clicks, highlights and links need no mapping at all, and in pile's monospaced font
    each character keeps its width, so lines wrap exactly as they would.
  - **Display only.** The document, the edit log, saves, copy, the agent and sync all see the real text. What you
    type is shown made-up as you type it; an option keeps the caret's block real, for showing typing itself.
  - **What still shows:** word lengths, capitals, punctuation and emoji, the page's structure and highlight
    colours; single letters (`a`, `I`, the `x` in `[x]`), `http`, `https`, `www` and `md` stay as they are. Enough
    to share a screenshot; someone who already suspects an exact sentence can check its word lengths.
  - **Cost:** measured on the Mac (release build): 110 µs for 50 visible lines, 0.75 ms for a whole 25 KB page,
    with no caching.
  - **The app's mode, not only the editor's:** pile applies the same function to every surface that shows note
    text (the sidebar, ⌘P's rows, input and preview, thread cards, the window title). Images are shown as a coarse
    mosaic of themselves (decoded at a few pixels and scaled up), so a page with images still looks like one. It
    always starts off.
- Rules out: bars and blurs (they show that something is hidden, not what pile looks like in use; GPUI's only blur
  is a box shadow's, `gpui-pre` `style.rs:355`), per-letter scrambles (they read as noise), and replacing the
  characters in the document (that would be an edit).
- **Built ahead of the switch (2026-10-23)** in today's editor: `crates/pile/src/private.rs`, and a small patch
  to the vendored gpui-base editor (`DisplayTransform`, `vendor/README.md`) applying it where a line is shaped.
  Not yet: keeping the caret's block real, and disguising notices (which can name a file).

### D26 — Frontmatter: pile's own hidden, one step up from the page

pile's day pages and notes carry a few lines of frontmatter (`id`, `created`) that are for pile, not for reading.
Today `Doc` hands the editor only the body, which hides them and keeps them from being deleted by accident. At the
switch (E5) the editor gets the whole file, and it keeps both properties:

- **Folded away.** pile's own frontmatter (only keys pile writes) is a folded block of no height. Frontmatter with
  anything else in it, yours or Obsidian's properties, stays shown as the muted block decided on 2026-10-10.
- **One step up opens it.** ↑ (or Vim `k`: it goes by display rows, like ↑) from the page's first row, or ⌘↑ twice,
  moves the caret into the frontmatter's last line and opens it above; ↓ past its closing `---`, a click in the page
  or Esc fold it again.
  The page keeps its place while it opens: the scroll stays anchored to the line you were on, then the caret is
  scrolled into view. A fold opened by moving into it is a deliberate move across a boundary, not reveal, so I4
  still holds for everything the caret merely passes over.
- **Protected while folded.** A selection from the page stops at the page's start, ⌘A selects the page, Backspace
  at the page's start doesn't reach into it, and find doesn't match inside it. pile's `id` can't be deleted by
  editing the page, as today.
- The bytes don't change: other tools show the frontmatter as they always do (D24).

### D27 — Export, reviewed as what it is

Sahil (2026-10-23): previews only make sense as a review of the HTML or PDF that will be shared. So pile has no
preview pane; it has export, and the review is the exported file itself.

- **HTML first:** one self-contained `.html` file from pulldown-cmark's HTML writer: highlights as `<mark>`, math and
  diagrams as inline SVG (the same math and diagram output the editor draws), images embedded, the HTML subset
  passed through and nothing else, a small stylesheet from pile's style. It opens the same in any browser or mail
  client.
- **Reviewing:** File → Export → "Review in Browser" writes the file and opens it in the default browser, and keeps
  it current while you go on writing (rewritten after each save; the page reloads itself). What you review is
  exactly what you'll send.
- **PDF** comes from that HTML through macOS's own WebKit (`WKWebView`'s PDF creation, off screen), so it matches
  the HTML. Paging and headers are its own question, decided when it's built.
- **Copy as Rich Text** puts the same HTML on the clipboard beside the Markdown, for pasting into mail or docs.
- Rules out: a live preview pane; a second renderer for export (the editor's renderers are the only ones).

### D28 — Diagrams: the diagram, and its source above it while you're in it

A ```` ```mermaid ```` fence is shown as Notion shows a Mermaid block (Sahil's screenshot, 2026-10-23), with the
choice made by the caret instead of a menu:

- **Caret elsewhere:** only the diagram, centred in a card, as if the block were an image. Clicking it, or moving
  into it with ↑ ↓, puts the caret in the source.
- **Caret in the block:** the source as a code card (fences, language label) with the diagram under it, redrawn as
  you type: Notion's "split" view. ↑ on the source's first line or ↓ past its last leaves the block, and it goes
  back to the diagram alone.
- **This is a deliberate exception to I4**, as D26's frontmatter is: the block grows when the caret enters it by a
  click or an arrow key, never because the caret passes over something. The scroll stays anchored so the line you
  came from doesn't move, and the block's diagram keeps its place in the card.
- **Nothing is stored about the view.** Notion keeps a per-block "code / split / preview" setting; pile can't
  without writing to the file (D24). Source mode (D18) shows every diagram as its source.
- **A diagram that doesn't parse** keeps its last good render, with the error under it while the caret is in the
  block; never rendered, it shows its source.
- **The renderer is decided later.** Measured 2026-10-23 (release build, the seven diagrams in pile's docs plus six
  common types): merman, Zed's Mermaid engine, drew each in 0.05–4.4 ms with Mermaid's own layout, but pulls in 213
  crates and adds 9.3 MB stripped for ten diagram types (18.9 MB for all), too much for a notes app for now;
  mermaid-rs-renderer took 5–190 ms per flowchart (its own layout), size not measured. Whatever is chosen draws
  through GPUI's SVG path (resvg), and merman's empty placeholder rects would have to be removed first: resvg paints
  them over the labels. Export (D27) uses the same output.
- **Deferred 2026-10-24, after measuring nine renderers on 64 diagrams** (`research/editor-core/e6/diagrams.md`,
  the diagrams in `e6/diagrams/corpus/`): mermaid.js in a hidden `WKWebView` is the only exact Mermaid but held
  209–415 MB while alive and took 0.8–1.3 s to start; merman with flowchart and sequence only is +6.8 MB; the lean
  ports (mermaid-svg +1.2 MB, warp's `mermaid_to_svg` +1.5 MB, git-only) clip, misplace or drop parts of real
  diagrams. Sahil: too heavy for diagrams; ```` ```mermaid ```` stays a code card until a lean port is good enough
  (warp's is the one to re-check when it reaches crates.io). `~/Pile` has no diagrams; pile's docs and skills have 10.

---

## Scope

### In

In two steps, so the page gets better before the blocks are done:

- **At the switch (E5):** the state core, the window parser, decorations and reveal (hidden markers, highlights,
  sized headings), structure editing, the element with its heightmap and scrolling, input and IME on the Mac and
  the iPhone, the macOS keymap, Vim, source mode, the host API, and everything on the parity list.
- **After it:** tables, code cards, image, diagram and math blocks (E6); focus, typewriter and private modes, find
  and replace, and export (E7); accessibility beyond the parity list, bidi, publishing (E8).
- **No separate reading view or preview.** Everything is read where it's written. The only rendered copy is an
  export, reviewed as the HTML or PDF it is (D27).

### Out (deliberately deferred)

- **Display math across blank lines** (Typora's `$$` block with an empty line inside): pulldown-cmark's math is
  inline-only (`parsing.md` §5.1). `$…$`, `$$…$$` on lines without a blank between, and ```` ```math ```` fences
  are in (E6).
- **Spell checking.** NSSpellChecker underlines and the suggestion menu are a macOS integration of their own.
- **Rich paste** (HTML → markdown). Plain-text paste with markdown parsing is in; HTML conversion needs a converter
  and has Typora's longest bug tail (`releases.md` §2.8).
- **Multi-cursor UI.** The selection model supports it (D5).
- **Collaboration and CRDTs.** Single writer; external and agent edits are remote transactions (D6).
- **Export to anything but HTML and PDF** (MDX, DOCX).

---

## Tranches

Ordered so each makes the next cheaper, and so nothing is built on a layer that is about to change. pile keeps
today's editor until E5 replaces it; E0–E4 change nothing in the app.

### E0 — The state core (`pile-markdown`: text, change, selection, transaction, state, history)

The foundation everything maps through. No markdown yet.

1. `Text` over ropey with the D2 surface and its CRLF and small-chunk tests.
2. `ChangeSet` ported from `change.ts`, with the CM6 example tables (`test-change.ts:33-179`) and the laws as
   proptests.
3. `Selection` with `assoc` and `goal_x`; normalisation tests (`test-selection.ts:14-42`).
4. `TransactionSpec`, `Origin`, `Effect`, filters, `EditorState::update` / `apply`, the injected `Clock`.
5. `History` with Typora grouping, barriers, remote mapping; the CM6 history suite ported.

Gate: all ported suites green; proptests run with 10k cases in CI; `pile-markdown` builds with no GPUI in its graph.

**Built 2026-10-23** (`crates/pile-markdown`): `text`, `change`, `selection`, `transaction`, `state`, `history`.
CM6's change, selection and history suites are ported test for test (the history JSON test is not: pile doesn't
serialise history). Grouping is a `Grouping` enum: `FromStart` (Typora's, the default), `SinceLast` (CM6's, used by
the ported suite) and `Off`. Redo puts the caret where CM6 does (the step's start selection mapped forward), so I6's
"exactly" holds for undo's bytes and selection and for redo's bytes. Gate run: `PROPTEST_CASES=10000 cargo test -p
pile-markdown --release -F small-chunks` (there is no CI yet; `small-chunks` makes ropey's chunks tiny, D2);
`cargo tree -p pile-markdown` is ropey and smallvec only.

### E1 — Syntax (`pile-markdown::syntax`)

1. Vendor pulldown-cmark at a reviewed `main` commit with `VENDOR.md`; its spec suite runs in our CI (D23).
2. Frontmatter scanner (from `72628f7`, moved here).
3. Ingest of pulldown events into `TopBlock`s with marker spans, range checks and the no-panic lints; range goldens
   per span kind, `Highlight` included; today's `marks()` and `highlight.rs` tests as goldens.
4. `SumTree<TopBlock>` with relative lengths and stable ids.
5. Window reparse (§D7, Lezer's start rule and the exact end test); reference-definition and footnote tables.
6. pulldown's `HIGHLIGHT` and `WIKILINKS` options with pile's post-checks; GitHub autolinks in the vendored
   parser's inline pass (D7); `<mark>` paired from inline HTML.
7. Oracle, locality floor, Lezer's incremental tests, spec sweep, fuzz targets (offset path, ingest, edit scripts),
   super-linearity tests, small-stack tests, `catch_unwind` containment with `ParserFault`; budgets measured in CI.

Gate: oracle green over the sweep; 1 h of every fuzz target with no failure; no super-linear pattern; D21's parse
budgets met.

**Built 2026-10-24** (`crates/pile-markdown`: `syntax/`, `colour`, the vendored `pulldown/` with ten local changes
in `VENDOR.md`, `fuzz/`, `benches/parse.rs`). The first build missed every budget; the rework after measuring and
re-reading Lezer, cmark-gfm and Obsidian is `parsing.md` §7. Footnote tables wait for footnotes (D7). Gate run:
`PROPTEST_CASES=20000 cargo test -p pile-markdown --release -- --include-ignored` (the full spec sweep, the
super-linearity patterns); an hour of each of `ranges`, `parse` and `edits` with no failure, after fixes for every
failure the earlier hours found (each a regression test); `cargo bench -p pile-markdown --bench parse` within
`bench/budgets.json` (keystroke p99 15–17 µs, 150 KB list ~1 ms, 1 MB full parse 4.2–4.9 ms). There is no CI yet:
the gate is run by hand.

### E2 — Decorations, reveal and commands (`pile-markdown`, still no GPUI)

1. `BlockDecorations` and `InlineDecorations` with side bands, builders and mapping.
2. The reveal rule with `assoc`, selection ends and freeze; reveal tables.
3. Commands: logical motion and deletion with graphemes and AppKit's backspace rule, `WordBreaker`, kill ring,
   Enter / Backspace / Tab structure rules, input rules, auto-pair, formatting toggles, highlight in a colour and
   remove (today's `highlight::apply` as the reference), pasting a URL (D16).
4. Table model operations, column widths from and to the delimiter row included.

Gate: Typora rule tables and the byte-fidelity property over the corpus green.

**Built 2026-10-24** (`crates/pile-markdown`: `rangeset`, `decoration`, `reveal`, `commands/` with `words`,
`structure`, `inline` and `table`). The research behind each is `research/editor-core/e2/` (`rangeset.md`,
`commands.md`, `structure.md`, `tables.md`); the rule tables there are the unit tests, case for case. Gate run:
`PROPTEST_CASES=20000 cargo test -p pile-markdown --release -- commands:: rangeset:: reveal:: decoration::`,
which includes the byte-fidelity property over a corpus (pile's `docs/` and the CommonMark spec's examples): any
command at any caret or selection keeps the parse exact (I9) and changes nothing outside the blocks around the
caret; the table properties check that every operation keeps one table with the expected columns, touches only
the lines it is about, and is undone by its inverse. Writing them found and fixed two E1 bugs (a list item's start
after a container prefix; a top-level block that pulldown starts after its indentation now starts at its line).
Convert on Space needs no edit (the source already is the structure, `structure.md` §1); Enter's fence and
table-header conversions are in `structure`, and ⌃K's kill buffer is `commands::KillRing`.

### E3 — The element (`pile-editor`)

1. `BlockLayout` per block with `ConcealMap`; the layout cache.
2. Height tree, oracle, viewport with endpoint blocks, scroll anchor, autoscroll in prepaint, the bounded layout
   loop.
3. Caret and selection painting (CM6's top / between / bottom decomposition per block, `layer.ts:102-191`),
   hit-testing, mouse (click, double, triple, drag with autoscroll, pointer freeze).
4. `impl Layout`: vertical y-scan, visual line boundaries.
5. The macOS keymap and its table test.
6. `EditorStyle`, host API, events.

Gate: headless flows for typing, motion and selection across headings, lists and quotes; snapshot images reviewed;
keystroke → frame CPU budget at 25 KB and 1 MB.

**Built 2026-10-24** (`crates/pile-editor`: `conceal`, `layout`, `heights`, `viewport`, `element`, `editor`,
`keymap`, `style`; `pile-markdown::commands::layout` with the `Layout` trait). The recipe, read from gpui-pre 0.3.9,
CM6 and Zed, is `research/editor-core/e3/` (`gpui.md`, `layout.md`, `interaction.md`). Where it departs from the
decisions above:
- **The layout unit is a display paragraph, not a block:** the source lines of one paragraph (plain, list item,
  quote, setext heading) joined at soft breaks, each break shown as a space; hard breaks, code, HTML and tables keep
  one unit per line. Each unit is one `shape_text` call at its kind's size, so a long list reshapes only the units
  near the screen and the caret, and a heading block's trailing blank lines get body height.
- **Inline atoms:** the only one, the task checkbox, replaces the list marker and is painted in the indent, so no
  `LineFragment::Element` is needed yet (GPUI's wrapper measures one font, `e3/gpui.md`).
- **Fence lines hidden outside a code block keep their rows,** so no height depends on the caret (D9).
- **Drag autoscroll** steps on each drag event: GPUI on macOS already repeats the last drag every 16 ms.
- Decided while building (Sahil to confirm): Typora's selection look (hugging the text, a space-wide stub at a
  selected line break); a steady caret, with the measured macOS blink (650 ms on, 350 ms off) as an option; the
  caret (the bar or Vim's block, in the page and a thread's card) is drawn only in the window in front, as on macOS:
  a window behind keeps its caret's place and draws its selection as before (there's no inactive selection colour in
  the theme), and coming back shows the caret at once with its blink started over (Sahil, 2026-10-26); the
  first click on an inactive window only activates it; pile-editor's keymap is AppKit's `StandardKeyBinding.dict`
  plus Typora's keys, and its clashes with pile's own (⌘0/⌘=/⌘-, ⌘[/⌘], ⌘L, ⌘↩, ⌥↑/⌥↓) are settled at E5; D18's
  events gain `Blurred`, `Scrolled`, `SecondaryClick`, and `set_host_marks` for thread anchors.
- Building it found two pile-markdown bugs, fixed with tests: a loose list's task markers were dropped (pulldown
  reports them before their paragraph's start), and motion skipped an ATX heading being typed (`# `) as if it were
  a setext underline.
- Not built: Typora's block commands without written rules (Clear Format, Select Styled Scope/Block, Insert
  Table/Fence/Rule and the list conversions), frontmatter folding (D26, at E5), providers (highlighter, images,
  link opener: ⌘-click emits `LinkClicked`).

Gate run: `cargo test -p pile-editor` (headless flows with the real Apple text system: typing, structure keys,
motion across headings, lists and quotes, vertical motion with `goal_x`, mouse selection with drag autoscroll,
scroll anchoring, painted selection quads); `PROPTEST_CASES=5000` on its properties; snapshot PNGs from
`examples/snapshot.rs` (a sample document and this plan) reviewed; `cargo bench -p pile-editor --bench frame`:
keystroke → frame p99 0.22 ms at 25 KB and 0.12 ms at 1 MB, first frame 12 ms and 17 ms (today's editor: p99
1.19 ms and 45 ms at 25 KB); typing inside one 150 KB list 1.28 ms p99, where the whole-list reparse dominates (a 1 MB
list costs 8 ms, reported, not budgeted). **Run headful 2026-10-24** (the demo in a real window, driven by
synthesized macOS events with `PILE_DEMO_DUMP` reading back text and selection, screenshots reviewed): typing,
Enter/Tab/Backspace in lists, quotes, code and tables, headings by key, format toggles, ⌘K, URL and plain paste,
auto-pair, undo/redo to the original bytes, click/double/triple/shift/⌘-click, checkbox clicks, drag selection with
autoscroll past the window, wheel scrolling and caret autoscroll, PgDn, ⌘↑/⌘↓ and paragraph keys in this plan
(105 KB), grapheme motion over emoji and flags. It found four bugs, fixed with tests: a paragraph whose first line
is indented neither flowed nor hid its indentation; ⌃A/⌃E/⌃K and ⌥↑/⌥↓ stopped at soft breaks inside a flowing
paragraph (they now take the paragraph as it shows, `decoration::soft_breaks`, shared with the layout); Tab in code
inserted a tab instead of the block's indent unit (D17); a backslash hard break showed its `\`.

### E4 — Input and IME

1. `EntityInputHandler` with the active-block editable range and rope-backed UTF-16.
2. Composition as document text, grouping, suspensions, freeze; real `bounds_for_range`.
3. The `gpui-pre-macos` vendor patch for discarding marked text; upstream PR.
4. **The iPhone:** the same handler under gpui-mobile; touch selection on gpui-base's `touch_selection` geometry
   (long press, handles, and an edit menu drawn by pile like the right-click menu); autocorrect, predictive text and
   dictation as ordinary replacements.

Gate: IME sequences in headless GPUI; the manual matrix (Japanese Kotoeri, Chinese Pinyin, Korean, dead keys on a
US International layout, emoji picker, dictation) passes on the real app; on the iPhone, long-press selection,
handles, autocorrect and dictation pass on a device. Typora's regressions to not repeat (`research/editor-core/
typora-bugs.md`, rows): the caret's byte and painted position after every marked-text update (119); macOS Text
Replacement inside code (52); real input methods and dictation (115, 117, 122,
in the matrix); a composition step in the frame bench (118); `DefaultKeyBinding.dict` (133).

**Built, macOS input (2026-10-24), items 1–3** (`e4/ime.md` §2.2's gaps G1–G17):
- **The handler** (`editor.rs`, `impl EntityInputHandler`): UTF-16 through the rope's metric; the editable range is
  the caret's block (G1; macOS and iOS don't read it yet, §1.3); `bounds_for_range` is the union of the range's
  rows, `None` off screen; `character_index_for_point` maps through the conceal map with `Bias::Left` and is `None`
  off the text (G10); read-only answers no selection and accepts no input (G15); `text_input_configuration` turns
  autocorrect and suggestions off in code (row 52; nothing on a Mac reads it); `set_selected_text_range` for
  UIKit's reverse flow.
- **Composition** (one `end_composition(Commit | Cancel)`): marked text is underlined in the text colour, the
  clause the input method is converting gets a thick underline instead of a selection highlight (G2). A click,
  focus loss, a selection set from elsewhere, and every bound command commit first (G3, G6, G7, G9); ⌘Z cancels
  the composition only (decided for E4). Marked text with a line break commits; a composition started over a
  selection across blocks deletes it first, as its own typing step (G5). Secondary carets go when one starts (G14).
- **Undo** (decided for E4, G13): a commit is typing and joins the typing around it under the history's grouping
  rule, so Korean's commit per syllable doesn't cost one ⌘Z per syllable; updates are never steps; a cancel leaves
  nothing to undo. A replacement the system names (autocorrect, dictation, the emoji picker, press-and-hold) maps
  the caret through it rather than moving it, and is a step of its own (G12).
- **The platform** (G16): `vendor/gpui-pre-macos`, gpui-pre 0.3.9's macOS crate with the §4.2 patch (AppKit is told
  `discardMarkedText` when it marked something and the app reports nothing), wired by `[patch.crates-io]`; the PR
  text and a diff that applies to zed `f16f965` are in `e4/upstream-pr.md`, not yet sent. `DefaultKeyBinding.dict`
  (133, open question 6) was not taken into it: it needs AppKit's resolved selector, a second, larger change.
- Found while building, fixed with a test: a point in the left half of a row's last glyph hit after it (GPUI's
  `closest_index_for_x` returns the text's end past the last glyph's start).

Gate run (headless): `cargo test -p pile-editor` with `src/tests/ime.rs` (§6's sequences for Kotoeri with candidate
replacement, clauses and reconversion, Pinyin with a partial commit, Korean 2-set, dead keys and the #62058 click,
the emoji picker, dictation and autocorrect replacements, geometry and contract checks, each asserting bytes,
selection, undo depth and, after every marked-text update, the caret's byte and painted position; a property test
over random interleavings of updates, commits, cancels, typing, clicks, ⌘Z and Enter, `PROPTEST_CASES=1000`
clean); clippy clean; `cargo bench -p pile-editor --bench frame`: a Kotoeri composition's worst frame 0.17 ms at
25 KB and 0.15 ms at 1 MB (keystroke p99 0.26 ms and 0.31 ms). Not run: the manual matrix on a real Mac (§6.11),
which is where the discard patch, candidate-window placement and the real input methods' call sequences get
checked.

**Built, the iPhone (2026-10-24), item 4:** `pile-editor/src/touch.rs` (long press selects the word and sweeps by
words, handles that each move one end and swap past the other, a host-drawn edit menu; handle geometry copied from
gpui-base with attribution, since pile-editor can't depend on it, D18) and a `vendor/gpui-mobile` patch that
mirrors the caret's block into UIKit's hidden text view (`ime_mirror.rs`, after gpui-pre-web's), so autocorrect,
predictive text and dictation see the page's words and arrive as range replacements guarded by the text the
keyboard saw; a composition the editor no longer holds is rebased, never replayed at stale offsets. Smart quotes
and dashes are off; autocorrect is off in code. Checked: touch tests, the mirror's tests (20,000 random edits keep
the page and the keyboard's text equal), `scripts/ios.sh test` in the simulator (pile's 5 UI tests and 4 on the
editor demo, `PILE_EDITOR_DEMO=1`). Not checkable without the phone: autocorrect, predictive picks, dictation, the
input methods and where iOS draws its floating UI; the steps are `e4/device-test.md`. Both slices were reviewed
and their findings fixed with tests (a multi-line first preedit in a table cell, corrections as their own undo step,
read-only mid-composition, character queries past a short row; the mirror's stale composition and a queued
selector outliving its window).

### E5 — pile switches to the new editor

Before tables, so hidden markers, sized headings and highlights reach the page first. A table stays styled source
until E6, as it is today.

1. `pad.rs` uses `MarkdownEditor`; the edit log takes `Changed` events (no more whole-body diff in
   `Doc::update`); agent writes, other devices' merges and external reloads go through `apply_external`, which never
   moves the caret or joins the user's undo. The editor gets the whole file; pile's own frontmatter is folded and
   protected (D26) instead of cut off by `Doc`. pile's release profile switches to `panic = "unwind"` here, the
   first build in which pile parses with pile-markdown (D23 layer 4; +2.2 MB). Until then nothing ships the parser.
2. **The parity list.** Everything pile does with today's editor, each kept with its existing flow tests passing:

   | Today | On the new editor |
   |---|---|
   | Vim keys (`vim.rs`: modes, counts, operators, `/` search, `u`) | The same `Vim` state machine; its effects become pile-markdown commands and selections; the block caret is a caret style |
   | Threads: cards under a line, anchors that follow edits, author bars, answers streamed in | Cards stay host overlays anchored to source ranges; anchors map through `ChangeSet`s; streamed text is `apply_external` |
   | Other devices' writing landing in an open page | `apply_external` with the merge's ops |
   | Line ages, thread dots, the `[[` list, the image preview under the caret's line | Host overlays placed with `bounds_for_range` (today's `range_to_bounds`) |
   | Highlights in five colours; the right-click menu | `SpanKind::Highlight`; the menu stays pile's, opened from the editor's secondary-click event |
   | Read-only pages; files over 10 MB unstyled | `Config::read_only`; no decorations above the size limit |
   | Text size (⌘= ⌘- ⌘0), light and dark | `EditorStyle` |
   | The iPhone: touch selection, the panel, pull gestures | E4's touch input; pile's gestures unchanged |
   | Day pages' frontmatter out of sight and out of reach (today: `Doc`'s body split) | Folded and protected (D26) |
   | What VoiceOver reads in today's editor | At least that, measured before the switch (full support is E8) |

3. Source mode (D18): what pile shows today, as View → Source Mode, so nothing about today's view is lost.
4. **Delete** what this replaces: pile's highlighter and `on_enter` list aids in `markdown.rs` (moved into
   pile-markdown commands), the gpui-base `Editor` usage and the patches made only for it (`vendor/README.md`).
5. Benchmarks against today: keystroke and launch numbers in `docs/SPIKES.md` must not regress.

Gate: pile's whole flow suite and the iPhone's UI tests green on the new editor; Sahil uses it on his own notes and
skill files for a week before the old path is deleted. Typora's regressions (`typora-bugs.md` rows): source mode and
back keep the selection and the top line (12, 13) and run the same Enter/Backspace/Tab rules (14); moving a
paragraph or item once the ⌥↑/⌥↓ clash is settled (46); multi-line paste into a list item, decided first (56);
paste into a cell, switch pages, bytes saved (68); control and zero-width characters in a paste, decided first
(102); a 1 MB paste within budget (103); the scroll-frame budget measured (112); byte-order-mark and CRLF files
round-trip through save (121); two windows on one page (127).

**Built 2026-10-24, wave 1** (the APIs the switch needs; recipes `research/editor-core/e5/
parity.md` and `fold-source.md`): the D26 fold (`Config::own_frontmatter`, `page_start`, a built-in filter that
keeps a user's edits and selection out of folded frontmatter, re-applied to host filters' replacements; ↑ from the
page's first row opens it; it folds again on mouse-up; the page starts after the closing `---` and at most one
empty line, as `pile_core::page::front_len` cuts today); source mode (`Config::mode`, same bytes from
Enter/Backspace/Tab in both modes, the top row kept on toggle; no hanging indent yet); held undo groups for Vim's
Insert, host undo/redo, a `ParserFault` event, an unstyled mode, the display-transform hook for private mode, host
marks with text colours, an accessibility role and label, `measured_height`; paste cleaned of control characters
and turned into sibling items in a list (MarkText's rule; ordered items after it are not renumbered, so a paste
changes no bytes outside its selection); pile-core's op path (`Doc::apply`, `DocLog::record_ops`,
`Writer::apply`, body offsets) beside today's diff, with failed writes cut back and caught up under their own
source; pile's `Style` mapped to `EditorStyle`; pile's tests through `Pad` methods. Decided while building (Sahil to
confirm): inside pile, pile's own shortcuts win the clashes; one page, one window; indent guides not ported; parser
faults per device under `.pile/faults/`. Reviewed (three reviewers, findings fixed with tests), 20k property cases,
parse and edits fuzzed 18 min each. Today's editor exposes nothing to VoiceOver, so parity there is nothing.

**Wave 2, the switch (2026-10-24):** `Pad` holds `MarkdownEditor` over the whole file, pile's frontmatter folded;
each `Changed` goes to `Writer::apply` as edits (no whole-body diff; a change event arriving after a version gap
replaces the text rather than dropping every later edit); agents' writes, streamed thread answers and other devices'
edits go through `apply_external`, which never moves the caret or joins undo; a failed write is resent with the
editor's full text at once, and closing a page reconciles it. Vim, threads (cards, anchors as host marks, author
bars), line ages, thread dots, the `[[` list, image preview, highlights, the right-click menu, read-only, files
over 10 MB, text size, light and dark, private mode, the iPhone's touch and edit menu all run on the new editor;
markdown.rs's highlighter and Enter handling are gone. Decided while building, for parity with today's pile (Sahil
to confirm): Enter in a paragraph writes one line break (`EnterMode::Line`; Typora's new paragraph stays the
default for other hosts), **reversed 2026-10-25** (Sahil, after writing in it; `research/editor-core/writing-feel.md`
§2, §6 Q6): pile's Enter is Typora's new paragraph (D16) and ⇧Enter the line break, **reversed again the evening of
2026-10-25** (Sahil, after trying it): pile's Enter writes one line break (`EnterMode::Line`); Home and End move the caret
(D15's scroll-only keys stay pile-editor's default); a pasted URL with nothing selected becomes `[url](url)` (D16,
as decided); source mode on ⌘/ (not remembered per page);
headings at 2, 1.5 and 1.25 times the text size; undo depth 10,000. Two reviewers on the data path and parity,
findings fixed with tests (a failed batch never resent, a missing page's first edit, remembered carets as file
offsets, Vim's `k` into the fold, the touch menu in thread cards and its paste). Gate: pile's whole flow suite and
the iPhone's UI tests green; flows for Typora rows 68, 121 and 127; the corpus property runs every command in every
combination of Enter, line-break, view and URL-paste modes. Measured (`research/editor-core/e5/measurements.md`,
load 2.5, medians of 3) against today's editor at 47a4603:

| Measure | Before | Now | Budget |
|---|---|---|---|
| Keystroke → frame p50, 25 KB | 0.76 ms | 0.33 ms | — |
| Keystroke → frame p99, 25 KB | 1.18 ms | 0.57 ms | 16 ms |
| First render, 25 KB | 42.4 ms | 26.0 ms | 100 ms |
| 1 MB paste → frame | — | 14.6 ms | 28 ms |
| Scroll frame p99, 1 MB | — | 0.26 ms | 0.5 ms |
| Mac binary (release) | 12.5 MB | 15.7 MB | 20 MB |

Of the binary's 3.2 MB, the editor is 0.65 MiB and `panic = "unwind"` 2.4 MiB (D23 layer 4; R11 estimated 2.2 MB).
Launch to typing, p50 (3 rounds of 12 at load under 4, alternating with 47a4603): the journal 189 → 183 ms, a 2.4 KB
note 266 → 275 ms (noise: pile's own phases are 17 ms), a 104 KB note 370 → 205 ms (its first draw went from 156 to 4
ms); idle memory 7–12 MB lower on notes. Keystroke → painted p99 is 17–19 ms both before and after (the 16 ms
tripwire was already missed). The iPhone's release size is pending (no phone attached). Still to come for the gate: Sahil's week on his own notes before the old path
and the vendored patches it needed are deleted.

### E6 — Blocks: tables, code, images

Tables first, as Sahil asked; then code; they stand on E0–E5.

1. Table grid: wrapping cells, column widths from the delimiter row, dragging a border, fit and reset, horizontal
   scroll, keys, structural ops through the model, cell editing through ordinary source positions.
2. Code card, language label, `Highlighter` provider, caret in and out, the trailing paragraph.
3. ~~**Diagrams (D28)**~~ **Deferred (Sahil, 2026-10-24):** ```` ```mermaid ```` fences stay highlighted code cards.
   No renderer was lean enough: see D28.
4. **Math:** `$…$` (Typora's rule: no space inside the `$`, no digit after the closing one, so `$5 and $10`
   stays text), `$$…$$` and ```` ```math ```` through RaTeX (KaTeX-compatible, pure Rust): all 160 expressions in
   Sahil's notes rendered, median 0.11 ms, at most 3.8 ms; +3.6 MB. Inline math is an inline atom; the source
   shows while the caret is in it.
5. Images through `ImageSource` with estimated heights until loaded (replacing today's preview under the caret's
   line); the inline HTML subset (D24); task checkboxes; rules; frontmatter block.

Decided with Sahil (2026-10-24, from `research/editor-core/e6/code-images.md`):
- **An image draws in its own row under the line that holds it**, several on one line side by side; the line stays
  editable source showing the alt text as a caption. Screenshots share lines with text in his notes (26 of 63), so
  an inline atom would shrink them to a line's height. No height depends on the caret (I4).
- **An image shows at its own DPI**: a Retina screenshot (144 dpi) at the size it had on screen, as Preview and Notes
  do, capped to the column; `![[x.png|500]]`, `<img width>` and `zoom` as written. Display only; bytes unchanged.
- **`![](x.png)` alone on its line** shows the file name faintly as its caption row (the caret's stop for editing it).
- **Line numbers in code:** off, with a View setting.
- **Inline math reveals in place** like any span (D10): the arrows walk its source once the caret reaches it. Row
  18/40's "one stop" wording becomes: every stop is a visible grapheme, and typing inside or right after `$…$` moves
  the caret by what was typed. For images, ↑/↓ cross the image row in one step.
- **A formula taller than a line raises that line's height** (from the text and the render, never the caret).
- **Table columns re-lay on screen first:** when typing changes a column's width, rows on screen re-lay at once and
  rows off screen when they come into view (`e6/tables.md` §4.3), so typing stays within budget.

Gate: Typora's table and fence scenarios (`hands.md` §4-5) as flows; byte fidelity and compatibility hold through
every table op; a resized table renders unchanged in a stock GFM renderer. Typora's regressions (`typora-bugs.md`
rows): the HTML subset rendered and revealed (1); the caret through inline math and images (18, 40) and after
inserting an image (30); a 30-column grid (71); copying from the grid gives source bytes (72); line numbers follow a
resize (82); the fence's language word reaches the highlighter unchanged (88); `\\` in math (90); math keeps its last
good render on an error (91); many math expressions within budget (92); ```` ```math ```` blocks (94); many and
missing images (100, 101); image paths with a `#fragment` (108); table and fence flows (137); the unholdable
paragraph after a final code block (139). Rows 11, 98 and 113 (diagrams) wait with D28's renderer.

**Built 2026-10-24** (recipes `research/editor-core/e6/tables.md`, `code-images.md`; `diagrams.md` for the deferral):
- **Tables:** a grid per table, top-level or nested, with one conceal map per cell so empty cells keep a stop.
  Columns size to their content and wrap, or follow the dash runs once they differ; past their minimums the table
  scrolls sideways. Geometry is measured with nothing revealed, so the caret entering a cell never moves a column;
  when typing changes a width, rows on screen re-lay at once and the rest when they come into view. Dragging a border
  previews exactly the dash runs it writes (`runs_for`); double-click fits, the context menu resets. Every motion,
  deletion and replacement in page mode is cell-aware: pipes, padding and the delimiter row are never removed unless
  the whole table is (`table::clear_range`, `page_replace`, inside `EditorState::replace_selection`). ⌥⌘T inserts
  Typora's 3×4 table.
- **Code:** syntect through a host `Highlighter`, off the UI thread, cached by block content, colours carried
  through edits until the new result lands; unlabelled fences plain; the language label while the caret is inside;
  line numbers under View, off by default.
- **Images:** a row under each line holding image references, sized at the file's DPI and capped to the column,
  several side by side; the file name faintly when there's no alt text; missing and web placeholders; decoded off
  the UI thread under a 50-megapixel cap and a shared memory budget (JPEGs at reduced scale), refreshed when the file
  changes; pile's old preview under the caret's line is gone as the default, and came back as a setting (below).
- **Math:** `$…$`, `$$…$$` and ```` ```math ```` (pulldown's math with Typora's digit rule) rendered by RaTeX off the
  UI thread; inline formulas are atoms of the render's width that reveal their source in place; a taller formula
  raises its line; display math is centred under source rows that keep their height either way; the last good
  render stays on an error. All 228 formulas in Sahil's notes render.
- **The HTML subset:** `<sub>`, `<sup>`, `<u>`, `<br>`, `<img>` (with a source) drawn, revealed like `<mark>`; other
  HTML stays faint source.
- **The line after a final code block or table** (row 139): a virtual line the caret can reach; typing there
  writes the separator with the text.
- **Private mode** covers every new surface: formulas paint as mosaics of the same size, image notes, captions and
  code labels go through the display transform.

Not built: diagrams (deferred, D28); formulas inside table cells and inline formulas across two lines show as
styled source; a composition started on the virtual trailing line doesn't add the separator; a `<br>` followed only
by a space leaves a near-empty row. Checked: four reviewers over the whole diff, every finding fixed with a test
except one declined (images outside the pile folder still show, as in Typora and Obsidian); 20,000-case properties
including "no deletion or replacement in page mode removes table syntax"; parse and edits fuzzed 10 minutes each after
the last syntax change. Frame bench at load under 4, keystroke p99: 100-row table in 25 KB 1.04 ms, 30-column table
0.43 ms, 85 images 0.72 ms, the 228-formula page 1.6 ms, a 100 KB code block 1.19 ms (budgets 2–4 ms). The Mac
release binary is 19.0 MB (15.7 at E5; syntect 0.6 MB, RaTeX with its fonts most of the rest), 1 MB under the 20 MB
budget: the next large dependency needs that budget revisited.

**Images, both ways, and a viewer** (decided with Sahil 2026-10-25: "Both, a setting"; built 2026-10-25):
- **View → Image Previews: In Page / Under the Caret's Line** (`ViewConfig::images`, `figure::ImagePlacement`;
  pile's `editor.image_previews`, in every window, remembered). In Page is E6's rows and the default. Under the
  Caret's Line is pile's way before E6: no rows, the references stay text (alt text with hidden markers, the file
  name faintly when there's none), and while the page has focus the image of the caret's line (the one the caret is
  in, else the nearest, the one before it on a tie) shows in a card just under that line, or above it when there's
  no room below, at its own size scaled down to the room right of the line's start and under 45 % of the view's
  height; a missing, web or unreadable image shows why instead. **I4 holds without an exception:** the card is
  painted over the page after the text, rows and focus veil, and takes no room, so no height depends on the caret in
  either mode (an image row's height never did). Switching keeps the caret and its line where they are on screen
  (the top row when the caret is out of view), the way the source-mode toggle keeps the top row.
- **A click on an image opens it** (`EditorEvent::OpenImage`): on a row's image the caret also goes to the end of
  its reference, as before; on the preview card, which lies over other text, the caret stays. A note saying why an
  image can't show opens nothing.
- **The viewer** (`pile_editor::viewer`, host-independent: it reads through the editor's `ImageSource`; pile shows it
  over the whole window, a thread note's too): the image at fit (whole, with a margin, never above 100 %), where
  100 % is the image at its own DPI, so a Retina screenshot is one of its pixels to one of the screen's. Zoom around
  the pointer by pinch, mouse wheel, ⌘ with a trackpad scroll, ⌘+ and ⌘− (25 % steps), ⌘0 (100 %) and ⌘9 (fit), as
  Preview's keys; double-click toggles fit and 100 % around the pointer; zoom runs from fit to 1,600 %. A drag or a
  trackpad's scroll pans, never taking an edge inside the view; a smaller axis stays centred. Esc, a click off the
  image or Done closes it; ← and → step through the page's images in order; the bar names the file and gives its
  size in pixels, its place among the page's images and the zoom. Pixels are decoded off the UI thread at the size
  shown times the window's scale, then once whole when zoomed past that. Private mode shows the mosaic and a
  made-up name (D25). On the iPhone a tap opens it full screen; pinch arrives through a `UIPinchGestureRecognizer`
  added to the vendored gpui-mobile (gpui's touch recognizer has none, `vendor/README.md`), pans as GPUI's touch
  scrolls, double tap toggles.
- Tests: `figure.rs` (the image a preview picks, file names), `viewer/tests.rs` (fit, zoom around the pointer, the
  pan held inside the view, fit and 100 %, resizing), `tests/images.rs` (a click opens with the page's images; the
  switch keeps the caret's line both ways; the preview takes no room and a click on it opens the image, the caret
  staying; private-mode notes; the viewer end to end: decode sizes, keys, wheel, pinch, double-click, drag, arrows,
  Esc and a click off the image, private mode), pile's `tests/image_viewer.rs` (the menu, the setting remembered, the
  caret's line kept, a click opening the viewer over the window and Esc giving the page back). Snapshots
  (`cargo run -p pile-editor --example snapshot`): `images-in-page.png`, `images-under-caret.png`, `viewer-fit.png`,
  `viewer-zoomed.png`.

### E7 — View modes and find

1. Focus, typewriter and private modes (D25), private across every surface that shows note text.
2. Find and replace through hidden markers.
3. **Export (D27).**

Gate: the D20 view-mode tests; a screen of the private mode reviewed by Sahil before he shows it to anyone.
Typora's regressions (`typora-bugs.md` rows): clicks in typewriter mode (35) and its flows (124); replace next to
HTML entities (55); find in table cells and code (75, 85) and on a 5 MB page (114); Copy as Rich Text (105); a
first-use explanation of focus and typewriter modes (123); view modes keep the selection and top line (138).

**In progress (2026-10-25)** (research `research/editor-core/e7/`: `modes-find.md`, `export.md`, `pdf.md`, `caret.md`):
- **Built:** focus mode (F8: a veil of the page colour at α 0.7 over everything outside the caret's block, lifted by
  scrolling until the next caret move or edit) and typewriter mode (F9: the caret's row centred, typing re-centring
  200 ms after a pause, arrows and Enter at once, clicks never; half a view of room from padding, no height
  change); both in the View menu, remembered, explained once. In pile-markdown: `focus_ranges` and the find and
  replace core (`search`): it matches the page as shown, markers transparent, addresses and TeX as hidden pieces,
  raw bytes in source mode; case folding by Unicode's simple folds, accents one-way as Safari (an option),
  Whole Word and Regex; replace takes the first character's place and style; replace-all is one undo step and
  changes no byte outside its matches. Measured at load ~50: a 1 MB index in 17 ms, plain queries under 1 ms per MB.
- **Caret** (`caret.md`, measured in TextEdit, Typora, Obsidian and Zed): the bar stays 2 px and as tall as the
  line's letters; Vim's block is the next character's own cell, or the line's own `0` at its end and on empty lines.
- **Built (2026-10-26): the find bar.** pile-editor `find.rs`: a search session off the UI thread over a cached
  per-block index, matches painted where host marks go (current one stronger), mapped through edits, capped at
  5000 with ⌘G searching on past it, jumps by `Autoscroll::Jump` (centre only when off screen; typewriter always
  centres), replace / replace all as one undo step, focus lifted while the bar shows matches. pile `pad/find.rs`:
  the bar under the title bar (query, Aa / W / .* / é, "n of m", ‹ ›, ⌥⌘F replace row with Replace and All),
  ⌘F ⌥⌘F ⌘G ⇧⌘G ⌘E and Edit → Find, the Mac's find pasteboard, Esc selecting the match; the iPhone opens it from
  the edit menu's Find. Vim's `/ ? n N` on the same matcher (`pile_editor::PageSearch`). Bench (`FRAME_BENCH_ONLY=
  find`, load 15–126): a query key's UI-thread frame ≤ 3 ms at 1 MB and 5 MB; search 92 ms cold / 3.7 ms warm at
  1 MB, 573 ms / 7.7 ms at 5 MB; a ⌘G frame through "e" (5000+ painted) ≤ 3.7 ms p99.
- **Not yet:** export, waiting on Sahil's choices (`pdf.md`, `export.md`: profiles in `~/Pile/export/<name>/` with CSS,
  minijinja templates and declarative transforms as the one control surface for HTML and PDF; PDF printed by a
  WebKit view that lives only for the export, or Typst at +27 MB).
- Choices Sahil will try (`modes-find.md` §5): the focus unit and veil strength, scrolling lifting focus, which
  moves re-centre, find through markers and accent folding, the replace rule, centring on a jump, F8/F9.

### E8 — Accessibility, bidi, publishing

1. AccessKit runs and selection, `SetTextSelection`.
2. Bidi through `gpui-bidi`.
3. `NOTICE`, docs.rs docs, the example app, CHANGELOG; publish `pile-markdown 0.1.0` and `pile-editor 0.1.0`.

Gate: VoiceOver reads and navigates a fixture document; an RTL fixture places the caret correctly; `cargo publish
--dry-run` clean for both crates. Typora's regression: VoiceOver (`typora-bugs.md` row 132).

---

## What is already right in pile, and should not be "improved"

- **The edit log and the writer thread.** The UI never waits on the disk, every change is logged before it can be
  lost, saves are atomic and fsynced (`pile-core/src/{log,writer,save}.rs`). The editor only changes what feeds
  them: real changes instead of a diff.
- **Byte-faithful saving of files pile didn't create** (`doc.rs`, "edited whole and never stamped",
  `557ece1`). pile-editor's I1 is the same rule one layer up.
- **The flow-test discipline:** tests drive the real window through real key bindings and are checked to fail when
  the behaviour breaks. pile-editor's tests follow it.
- **The steady caret and the thin / wide caret tokens** (`style.rs`). They become `EditorStyle` fields.
- **`markdown.rs`'s role tests.** They encode what pile already gets right about markers, setext headings, closing
  `#`s, quotes and fences; they become E1's goldens.
- **Typora's measured numbers in `research/typora.md`** are the default values here (3 s grouping, 140 px scroll
  margin, 200 ms typewriter re-centre), so behaviour is chosen once, with a source. Its table padding is not:
  pile never re-pads rows nobody edited (D17).

---

## Risk + mitigations

| Risk | Mitigation |
|---|---|
| ropey 2 is a beta with known unreleased fixes (CRLF pairs split by slices, `try_slice` panics) | The `Text` newtype limits a swap to one module; build with `from_str`; no slice-based line queries; CRLF proptests with small chunks. Re-evaluate at ropey 2.0 final or crop 0.4.4 (crop had the best snapshot memory, 2.6 KB per edit, but a data race fixed only in an unreleased commit). |
| The parser panics or goes quadratic on some input (0.13.4 does both) | D23: vendored upstream `main` with fixes upstreamed, continuous fuzzing of the offset path, panic-free ingest by lint, `catch_unwind` containment with `panic = "unwind"` (+2.2 MB). |
| The window reparse is subtly wrong for some construct | The differential oracle runs after every edit in tests and fuzzing, and in debug builds; any disagreement is a failing test with the edit script attached. Worst case, widening to a full parse is always correct. |
| gpui-pre moves weekly and every gpui-kit bump moves it | pile-markdown has no GPUI. pile-editor touches a known set of GPUI APIs (text system, input handler, element, a11y); a CI job builds against gpui-kit's pin. Releases follow gpui-kit's bumps, not GPUI's. |
| IME bugs only appear with real input methods | Headless sequences cover the protocol; a manual matrix runs on the real app before each release; the composition is document text, which is Zed's proven model. |
| GPUI drops AppKit selectors and has no marked-text discard | pile-editor binds the full standard keymap itself; the discard is a small vendor patch to `gpui-pre-macos` offered upstream. If upstream declines, it stays a documented patch in `vendor/README.md`. |
| Reveal shifts text sideways and annoys people | Line height never changes (I4); only the touched span reveals; pointer and composition freezes; revealed markers drawn muted. Measured against atomic-editor's CLS method in E3's snapshot tests. |
| Heights drift from reality and clicks land wrong (atomic-editor's margin bug) | Block widgets have no external margins; heights are measured after layout; the bounded layout loop asserts convergence; a test clicks every block of a long fixture after scrolling. |
| Scope grows and pile goes months without editor improvements | pile keeps today's editor until E5; the switch comes before tables, so hidden markers and highlights land first; each tranche has a gate and lands on its own. |
| The switch loses something pile does today | E5's parity list, each item with the flow tests it already has; a week of real use before the old path is deleted. |
| A table resize surprises someone reading the file elsewhere | Only the delimiter row changes; tools other than pandoc ignore dash counts, and pandoc uses them as widths, as meant. |
| AccessKit cost grows with document size if every block emits runs | Viewport and endpoint blocks only, until open question 3 says otherwise. |
| Licence contamination from reading GPL code | No code from Zed's GPL crates; `NOTICE` lists every port; MIT/Apache sources only. |

---

## Phasing

1. **E0 → `pile-markdown` state core**, merged when its suites are green. Not published.
2. **E1, E2** on top; still no GPUI.
3. **E3, E4** in `pile-editor`, exercised by its own example app, not by pile.
4. **E5** pile switches over: the parity list, a week of Sahil's real use, then deletion of the old path.
5. **E6** tables, code, images.
6. **E7** focus, typewriter, private; find and replace.
7. **E8**; publish 0.1.0 of both crates.
8. Move this plan to `docs/archive/` when E8 ships; the design moves into the crates' docs.

Deferred work (math, diagrams, rich paste, spell check, multi-cursor UI) gets its own plans, not paragraphs here.

---

## Pre-flight verifications (done while writing this plan)

1. **Both crate names are free:** `GET https://crates.io/api/v1/crates/{pile-markdown,pile-editor}` → 404
   (2026-10-10).
2. **`gpui-pre-sum-tree` 0.3.8 is already in pile's graph** through gpui-base (`cargo tree -i gpui-pre-sum-tree`),
   and its `src/` is identical to Zed's Apache-2.0 `sum_tree` at `f16f965` (`diff -rq`, `zed.md` §0).
3. **`ropey =2.0.0-beta.1` is already in pile's graph** at the same exact pin through gpui-base
   (`cargo tree -i ropey`; `vendor/gpui-base/Cargo.toml:115-121`).
4. **gpui-kit pins `gpui-pre =0.3.8`** (`vendor/gpui-kit/Cargo.toml:374-376`; `=0.3.9` as of 2026-10-23).
5. **pulldown-cmark's metadata option swallows mid-document text:** `a\n\n---\ntext\n\nmore\n---\n` parses as
   `MetadataBlock 3..21` (probe `parsing.md` §2). pile's highlighter had it on; fixed in `72628f7` with a
   regression test.
6. **pulldown-cmark 0.13.4 panics on #1129's input and on a typable variant**, `- [o]:u` then a line of spaces and a
   tab; pile's release profile is `panic = "abort"` (`Cargo.toml:28`), so pile was crashable. Fixed on upstream
   `main` by `edee73b` (bisected) and never released; pile moved to `main` in `e1aa85b` (D23).
11. **`panic = "unwind"` costs 2.2 MB:** pile release 11.6 MB with abort, 13.8 MB with unwind (same commit, both
    built 2026-10-10).
7. **The edit log already takes sequential ops** `(from, to, insert)` (`log.rs:67-74, 156-171`), so `ChangeSet`
   feeds it without a diff.
8. **GPUI facts this design rests on:** one font size per `shape_text` call (`text_system.rs:1228-1241`); no caret
   affinity at wrap points (experiment); one active input handler per frame (`window.rs:5253-5267`);
   `text_input_editable_range` exists (`platform.rs:2327-2343`); selectors dropped (`gpui-pre-macos/window.rs:3481-3497`);
   no marked-text discard (grep); AccessKit 0.24 synthetic children are leaves rebuilt every frame
   (`window/a11y.rs:43-83, 342-361`).
9. **AppKit behaviour** this design copies was observed on a real `NSTextView` on macOS 27: visual vs paragraph line
   commands, the separate kill buffer, per-script backspace, two word granularities (`probes/appkit/*.swift`,
   `infra.md` §2-3).
10. **Parse costs** were measured, not estimated (`probes/parse-bench`, `parsing.md` §4).

---

## Open questions

1. ~~How is frontmatter shown?~~ **Decided 2026-10-10:** shown, as a muted source block (as pile does today). Folding
   it can come later; it is a block decoration from the parse either way.
2. ~~Should pile still hide its own day-page frontmatter?~~ **Decided 2026-10-23:** yes, folded and protected
   in the editor rather than cut off by `Doc`, and reachable by moving up from the page's first line (D26).
3. **Accessibility for off-screen blocks.** Viewport-only is cheap; the whole document lets VoiceOver read past the
   viewport but costs per frame in proportion to the document (GPUI rebuilds the tree every frame). Lean:
   viewport plus a "read all" path that lays out ahead on demand. Decide in E8 with measurements.
4. ~~Which highlighter?~~ **Decided 2026-10-10:** measured in E6 on Sahil's fences (D17): syntect, tree-sitter, and a
   CPU port of gpu-lexer, behind one nine-class `CodeClass` vocabulary. **Measured 2026-10-24: syntect** (D17).
5. ~~CJK and Thai word boundaries?~~ **Decided 2026-10-10:** each platform's own segmenter (D14): `CFStringTokenizer`
   on macOS, ICU in Windows, `icu_segmenter` dictionaries on Linux, UAX #29 as the portable default.
6. **`DefaultKeyBinding.dict`.** Honouring users' custom key bindings needs GPUI to pass the selector through
   `doCommandBySelector`. Lean: include it in the same `gpui-pre-macos` patch as the marked-text discard, mapping
   selector names to pile-editor actions.
7. ~~Parser panics with `panic = "abort"`?~~ **Decided 2026-10-10:** the parser never crashes the editor (D23).
8. ~~Block-marker reveal.~~ **Decided 2026-10-23: Typora's.** `#`, bullets and `>` are never shown in the page
   (`research/typora/source.md` §1.4); a focused h3–h6 gets Typora's small level badge in the margin; source mode
   (D18) shows every marker, as pile does today. **Changed 2026-10-25 (Sahil):** the caret's heading line shows its
   `#`s in the line, and a list item's or quote's marker shows as its source while the caret is in it (D10, W4, W10).
9. ~~Where do table column widths live?~~ **Decided 2026-10-23:** in the delimiter row's dash counts, pandoc's rule;
   equal runs mean content sizing (D17). Not in an HTML comment, not beside the file (D24).
10. ~~Tables before the switch?~~ **Decided 2026-10-23:** the switch first (E5), tables right after (E6).
11. ~~Private mode before E7?~~ **Decided and built 2026-10-23** in today's editor (D25).

---

## Alternatives considered (one paragraph each)

**Port velotype to gpui-pre.** It is the only large GPUI Typora-style editor (591★, Apache-2.0, ~48k lines of
editor core) and it already has per-block IME, cross-block selection and tables. Rejected: it stores inline text as
an attribute tree and serialises markdown canonically by design (a test asserts `1)` becomes `1.`,
`src/editor/document.rs:2375`), and one typed word rewrote 11 untouched lines including a semantic change
(`research/block-editor.md` §1). Making the source the truth touches its core assumption everywhere, so a port is
not shorter than building on the right model. Its IME tests and table code remain reference reading.

**Fork zorite-editor.** MIT, line-based, with live preview, tables and code cards. Rejected: the buffer is one
`String` rebuilt on every edit, undo is whole-document snapshots capped at 256, the host cannot read or set the
selection, undo emits no change event (so pile's log would miss it), and markers stay hidden at the caret
(`research/block-editor.md` §1, `block-editor/gpui.md` §2.1).

**Extend gpui-base's `Editor`.** It is a good code editor with IME and a rope. Rejected: uniform line height is
assumed across wrapping, scrolling and hit-testing, so heading sizes, conceal and block widgets each need invasive
patches (estimated 600–1,200 risky lines for the block layer alone, `research/block-editor.md` §4), carried as a
vendor diff against a crate that moves with every gpui-kit release.

**A hidden input widget bridged to a painted surface (Vellum).** It gets IME for free from an invisible text field.
Rejected: three copies of the text, ~3.3k lines of bridge code, and vertical motion computed from the invisible
field's layout rather than what is on screen (`block-editor/gpui.md` §2.2).

**One entity per block, each with its own input handler (velotype).** Simple, and IME stays per block. Rejected in
favour of one handler: GPUI activates one handler per frame anyway, and one owner keeps cross-block selection, undo
grouping and the change stream for the edit log in one place.

**GPUI's `list()` for virtualisation.** It gives variable heights and scroll anchoring for free. Rejected: items
are separate elements, so cross-block selection painting, hit-testing, IME geometry and AccessKit runs would be
stitched across per-item bounds, and motion beyond the rendered items still needs our own height estimates (D12).

**Parley shaping painted through GPUI (Cditor).** It gives real mixed sizes and inline boxes inside one line.
Not now: the block model never mixes sizes within a block, and owning font fallback and rasterisation edge cases
(Cditor needs an exact-raster fallback for TTC, variable, synthesized and colour fonts) is a cost with no current
payoff. Kept as the escape hatch (D11).

**tree-sitter-md, a lezer-markdown port, comrak or markdown-rs as the parser.** tree-sitter-md is incremental but
its README advises against it where correctness matters; porting lezer's container-level reuse means owning a
CommonMark block parser; comrak is about 3× slower with line:column positions; markdown-rs is super-linear
(2.5 s at 5 MB) and has had no commit since 2025-04 (`parsing.md` §3, §5.7). pulldown-cmark as a window parser is
fast enough that top-level granularity costs microseconds.

**A CRDT text model (Zed's `text` crate).** It makes concurrent edits converge. Rejected: pile has one writer;
external reloads and agent writes are remote transactions mapped through history (D6). The CRDT machinery (clocks,
fragments, visibility-toggle undo) solves a problem pile doesn't have, and the crate is GPL.

**CodeMirror 6's extension system (facets, state fields, compartments).** It lets independent packages share one
immutable state. Rejected: pile-markdown's state is a closed set known at compile time; a concrete struct with a
fixed update order is simpler, faster and easier to read, and an `AnyMap` can be added later without breaking it.

**Snapshot undo.** Simplest to write. Rejected: about 4 MB per 1,000 steps on a 1 MB note (measured), and snapshots
cannot be mapped through an agent's edit, so undo after an agent write would discard it.

---

## Reference reading

Cloned at `~/ref/`, and worth keeping for the next design question:

| Exemplar | What to read it for |
|---|---|
| `codemirror/state/src/change.ts`, `selection.ts`, `transaction.ts`, `rangeset.ts` | the change algebra, selections with `assoc`, transactions, sorted interval sets with mapping |
| `codemirror/commands/src/history.ts` | inverted-change undo, grouping, isolation, lazy mapping through remote changes |
| `codemirror/view/src/heightmap.ts`, `viewstate.ts`, `editorview.ts:426-500`, `cursor.ts`, `layer.ts` | estimated vs measured heights, viewport hysteresis, scroll anchoring, vertical motion as a y-scan, selection rectangles |
| `codemirror/view/src/domobserver.ts:527-746` | an app-owned text model talking to the platform IME (EditContext), the closest analogue to GPUI's input handler |
| `codemirror/atomic-editor/docs/architecture.md`, `CHANGELOG.md` | the bugs a live-preview editor actually hits: layout shift, pointer freeze, stale decorations, widget margins |
| `codemirror/silkdown/docs/ux-guide.md`, `gotchas.md` | what users of live preview complain about, and IME testing limits |
| `lezer/markdown/src/markdown.ts:705, 1819-1872`, `test/test-incremental.ts` | block reuse by context hash; the incremental-vs-full test design |
| `pulldown-cmark/pulldown-cmark/src/firstpass.rs`, `tests/` | the block state machine pile's window rules rest on; spec harness |
| `comrak/src/tests/sourcepos.rs:520-646` | position goldens enforced exhaustively over node kinds |
| `zed/crates/sum_tree`, `rope/src/{rope,chunk}.rs` | summaries and dimensions; per-chunk bitmaps (ideas only for rope) |
| `zed/crates/editor/src/display_map/{fold_map,block_map}.rs`, `movement.rs`, `input.rs:2798-3143` | hiding as clip-with-bias, custom-height blocks, pixel goal motion, IME as real text (GPL: ideas only) |
| `ropey-2.x/src` | the byte-indexed rope pile-markdown wraps |
| `parley/examples/editor/src/accessibility.rs` | AccessKit text runs for a custom editor |
| `velotype/src/components/block/input.rs`, `runtime/tests.rs:2041-2164`, `markdown/table.rs` | per-block IME on GPUI with tests; table layout |
| `writ/src/segment_map.rs`, `GUI-EVAL.md` (history before `42ea311`) | the display↔source map as the load-bearing invariant; a toolkit comparison by someone who left GPUI |
| `marktext/packages/muya/src/__tests__/`, `e2e/tests/` | an acceptance list for Typora behaviour, named after real issues |
