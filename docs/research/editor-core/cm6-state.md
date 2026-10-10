# CodeMirror 6 state core: evidence for pile-markdown

> Evidence for `docs/PLAN-editor.md` (2026-10-10). Clones are under `~/ref/` at the commits listed below.
> `/tmp/editor-plan/…` paths were scratch: the benchmark and AppKit probe sources are kept in `probes/` here.

Notes by `Cm6State`, 2026-10-10. Every code claim below was read in source.

**Sources (shallow clones under `~/ref/`):**

| Short name | Path | Commit (date) | Version | Licence |
|---|---|---|---|---|
| `state/` | `~/ref/codemirror/state` | `9c80127` (2026-04-15) | @codemirror/state 6.6.0 | MIT (`state/LICENSE:1`) |
| `commands/` | `~/ref/codemirror/commands` | `5b9bac9` (2026-04-15) | @codemirror/commands 6.10.3 | MIT |
| `language/` | `~/ref/codemirror/language` | `8e97000` (2026-04-15) | @codemirror/language 6.12.3 | MIT |
| `view/` | `~/ref/codemirror/view` (already present) | `fbff59b` (2026-04-15) | — | MIT |
| `lezer-common/` | `~/ref/lezer/common` (already present) | `d87b56c` | — | MIT |
| `lezer-md/` | `~/ref/lezer/markdown` (already present) | `30fe1b1` | — | MIT |

- **The GitHub repos are frozen mirrors.** Each README's first line says "This repository has moved to
  https://code.haverbeke.berlin/codemirror/state" (`state/README.md:1`). The issue tracker is now
  https://code.haverbeke.berlin/codemirror/dev/issues (`state/README.md:5`). The last GitHub commit is "Add forwarding link".
- **Licence:** everything here is MIT, so pile can copy algorithms and port code with attribution. Zed's rope/text
  are GPL, so pile reads them for ideas only (`docs/research/editor-crates.md:35`).
- **Units:** all CM6 positions are **UTF-16 code units**, because JS strings are UTF-16. Below, "pos" means
  that unless I say otherwise.

## 1. `Text`: a persistent B-tree of lines

### 1.1 How CM6 does it

- **Two node kinds** (`state/src/text.ts:163-251`):
  - `TextLeaf` holds `text: readonly string[]`. These are the lines, without separators.
  - `TextNode` holds `children: Text[]`. Line breaks are implied *between* children and between leaf strings.
  - Comments: "There are always line breaks between these strings" (`text.ts:163-165`); "There are implied line
    breaks _between_ the children of a node" (`text.ts:247-250`).
- **Branch factor:** 32, from `BranchShift = 5; Branch = 1 << 5` (`text.ts:1-7`). It caps both the lines per leaf and
  the children per node.
- **Cached summary:** each node stores `length` (chars, counting each `\n` as 1) and `lines`. `TextNode` sums its
  children's `lines` in the constructor (`text.ts:251-257`). Leaves compute `length = Σ(line.length+1) - 1`
  (`textLength`, `text.ts:378-382`).
- **Line lookup:** `lineAt(pos)` and `line(n)` share one descent, `lineInner(target, isLine, line, offset)`
  (`text.ts:38-51`).
  - Each level scans its ≤32 children linearly and accumulates `offset` and `line` (`text.ts:259-267`).
  - The leaf scans its ≤32 strings (`text.ts:175-183`).
  - The result is a `Line {from, to, number, text}` built on demand. Here `to` is the position *before* the break
    (`text.ts:560-578`).
  - Cost is O(32·depth). depth is ≈ log₃₂(lines), so it stays ≤ 2 for 2,000 lines. The test
    `"creates a balanced tree when loading a document"` asserts this (`state/test/test-text.ts:26-29`).
- **`replace(from, to, text)`** (`text.ts:54-61`):
  - `decompose` the left part, the inserted text and the right part into a flat list of subtrees. `Open.From/To` flags
    say whether a boundary line must be glued to its neighbour (`text.ts:185-200, 269-279`).
  - Then `TextNode.from(parts)` rebalances into chunks of `lines >> 5`, bounded by `[chunk/2, chunk*2]`
    (`text.ts:333-373`).
  - **Fast path:** if the edit falls inside one child and that child's line count stays in band, CM6 copies only the
    parent's child array and replaces that one slot (`text.ts:283-298`). That makes typing O(depth) path-copying.
  - Tests `"rebalances on insert"` / `"collapses on delete"` hold `depth ≤ 2` and `depth == 1` after edits
    (`test-text.ts:31-44`).
- **`slice`** returns a `Text` that shares untouched subtrees (`decompose` pushes whole children,
  `text.ts:274`). **`sliceString`** walks only the overlapping children (`text.ts:304-314`).
- **`eq`** skips structurally identical prefixes and suffixes by pointer comparison (`scanIdentical`,
  `text.ts:86-99, 320-331`). Sharing makes "did the doc change?" cheap.
- **Iteration:** `iter`/`iterRange`/`iterLines` are stack cursors yielding line strings and `"\n"` separately;
  `next(skip)` skips without materialising, negative skip walks back (`text.ts:402-552, 463-469`). Lezer reads via
  `DocInput`, one line string at a time (`lineChunks = true`, `language/src/language.ts:254-286`).
- **Invariants:**
  - `Text.of([])` throws "A document must have at least one line" (`text.ts:154`). The empty doc is `[""]`
    (`text.ts:376`), so `lines ≥ 1` always holds (`text.ts:34-35`).
  - Out-of-range `lineAt`/`line` throw `RangeError` (`text.ts:39-47`). `replace`/`slice` silently `clip`
    (`text.ts:580-583`).

### 1.2 Why lines

1. The leaf unit is the line, so `lineAt`/`line(n)` are the primitive operations, and every command and every
   view-layer `lineBlockAt` builds on them (`commands/src/commands.ts:57, 559, 589, 703`).
2. Newline counting falls out of the structure. The tree never searches for `\n`.
3. Separators are not stored. `ChangeSet.of` and `EditorState.toText` split on `lineSeparator || /\r\n?|\n/`
   (`state/src/change.ts:3, 335`; `state/src/state.ts:184-186`). The doc is rejoined with `"\n"` by default
   (`state.ts:275-286`).

### 1.3 Implications for pile-markdown

- **CM6 normalises CRLF by default.** Only a configured `lineSeparator` round-trips without normalising
  (`state.ts:275-282`). pile's invariant ("untouched bytes never change") rules that out. [Opinion] Store raw bytes
  with a newline-count summary; mixed `\n`/`\r\n` files are legal markdown and must round-trip.
- **Line leaves are weak on long lines.** A leaf string is a whole line and edits re-slice it (`text.ts:384-400`).
  Prose paragraphs are often one source line, so a 10 KB paragraph is re-copied per keystroke. [Opinion] Use
  byte-bounded chunks + a `newlines` summary (ropey/crop/sum-tree, `docs/research/editor-crates.md:30-34`), keeping
  CM6's API shape (`line_at`, `line(n)`, `slice`, `replace`, cursors).
- **Index UTF-8 bytes** (pulldown-cmark, tree-sitter and GPUI `shape_text` are byte-based); convert to UTF-16 only at
  `EntityInputHandler` (`docs/research/block-editor.md:76`). Invariant: every stored position is a char boundary,
  checked in `ChangeSet::new` and `Selection::new`.
- **Persistence is mandatory.** Undo stores inverted changes, and the background parser holds old snapshots.
  Cheap `clone()` (Arc-shared tree) is what makes CM6's immutable `EditorState` affordable.
- **Port the tests:** depth bounds after bulk load, insert and delete (`test-text.ts:26-44`); out-of-range clipping
  (`test-text.ts:229`); reverse and partial iteration (`test-text.ts:137-169`).

### 1.4 Pitfalls CM6 hit

- 6.3.2: "`Text.slice` and `Text.replace` could return objects with incorrect `length` when the given `from`/`to`
  values were out of range" (`state/CHANGELOG.md:63`, section 6.3.2 at :65).
- 6.3.1: "`Text.iterLines` [did] not return empty lines at the end" (`state/CHANGELOG.md:71`).
- Both are boundary bugs. A Rust port should property-test against `String` (as `test-change.ts:290-316` does for
  changes).

## 2. `ChangeSet` / `ChangeDesc`

### 2.1 Representation

- **Sections** are a flat list of `(len, ins)` pairs: "the second is -1 for unaffected sections, and the length of
  the replacement content otherwise. So an insertion would be (0, n>0), a deletion (n>0, 0)" (`change.ts:22-31`).
- **Whole-document coverage:** `length = Σ len`, `newLength = Σ (ins<0 ? len : ins)` (`change.ts:34-48`), so `apply`
  can throw "Applying change set to a document with the wrong length" (`change.ts:207-211`).
- **`ChangeDesc`** is sections only ("can't be applied, but is cheaper", `change.ts:18-21`); **`ChangeSet`** adds
  `inserted: Text[]` indexed by section `i>>1`, padded with `Text.empty` (`change.ts:196-203, 393-402`).
- **Canonical form** comes from the single append path `addSection` (`change.ts:384-391`): drop empty
  retains/deletes; merge adjacent retains, adjacent deletes, and insert-after-insert. Replacements are **not** merged
  (unless `forceJoin`), so `mapPos` can keep positions between them (`test-change.ts:177-178`; `change.ts:76-81`).
- **Construction:** `ChangeSet.of(spec, length, lineSep)` validates `0 ≤ from ≤ to ≤ length` ("Invalid change
  range", `change.ts:333-334`). Specs in **any order** refer to the original doc; a backwards spec flushes and
  combines via `total.compose(set.map(total))` (`change.ts:316-322, 338`). Callers never compute shifted offsets.

### 2.2 Operations

- **`mapPos(pos, assoc = -1, mode = Simple)`** (`change.ts:105-142`): inside a retain → `posB + (pos - posA)`. At an
  insertion point or inside a replaced range: `return pos == posA || assoc < 0 ? posB : posB + ins` (`:134-135`), so
  `assoc < 0` sticks to the start and `≥ 0` to the end. `MapMode` (`:5-16`): `TrackDel` → null if a deletion spans
  the position; `TrackBefore`/`TrackAfter` → null if the char before/after was deleted (`:130-133`). Past the end
  throws (`:140`). The case table `test-change.ts:132-179` is the spec (`"4 4:0 4"` maps 5→4, but null under D/B/A).
- **`compose(other)`** (`composeSets`, `change.ts:494-528`) walks A's output side (`len2`) against B's input side.
  A's deletions and B's insertions pass through; overlaps emit pieces, and `open` force-joins the pieces of one
  spanning replacement (`:523`). `textBit` clips A's inserted text that B partly deletes (`:560-564`;
  `test-change.ts:210`). Precondition `A.newLength == B.length`, else "Mismatched change set lengths" (`:508-509`).
- **`map(other, before)`** (`mapSet`, `change.ts:428-490`) is the OT transform. Ties order by start, length, then
  `before` (`:446-449`); A's insertions inside a range B deleted survive, inserted once (`:454-458, 480-482`). Law:
  "`A.compose(B.map(A))` and `B.compose(A.map(B, true))` will produce the same document" (`:246-250`).
- **`invert(doc)`** swaps `(len, ins)` and fills `inserted` from the *pre-change* doc (`change.ts:219-232`);
  `invertedDesc` does it without text (`:84-92`).
- **`iterChanges(f(fromA,toA,fromB,toB,inserted), individual)`** (`change.ts:404-424`) reports maximal changed runs.
  It is how every consumer learns what changed: parser fragments (`language.ts:421-423`), history adjacency
  (`history.ts:228-238`), pile's edit log. `iterGaps` reports unchanged runs (`change.ts:56-67`).
- **`touchesRange`** → `true | "cover" | false` (`change.ts:144-154`); **`filter(ranges)`** (internal, `:269-296`)
  splits kept/suppressed parts for `changeFilter` (§3); **JSON** `[retain | [del] | [del, ...lines]]`
  (`:299-308, 358-376`) is what history persistence uses (`history.ts:85-91, 182-199`).

### 2.3 How positions and selections survive changes

- A cursor maps with its own `assoc` (§4). A non-empty range maps `from` with `assoc=1` and `to` with `-1`, so it
  **shrinks rather than grows** when text is inserted at its edges (`selection.ts:69-78`).
- `EditorSelection.map` maps every range, then calls `create`, which re-normalises because ranges may now overlap
  (`selection.ts:123-126`).
- If a transaction gives no explicit selection, the new selection is `startState.selection.map(changes)`
  (`transaction.ts:211-213`).
- Effects carry their own `map` function, which may delete the effect (`transaction.ts:38-44, 77-82, 97-106`).
- Parser viewport and skipped ranges map with `-1`/`+1` assoc (`language.ts:426-432`).

### 2.4 Invariants and their tests

- **Length guards** (all throw): `apply` (`change.ts:208`), compose/map mismatch (`:438-439, 486-487, 508-509`),
  `ChangeSet.of` bounds (`:333-334`), nested set length (`:327-328`); "Selection points outside of document"
  (`selection.ts:229-232`), checked in the `Transaction` constructor (`transaction.ts:185`).
- **Randomised laws:** map convergence for 2 and 3 sets (`test-change.ts:239-268`), compose = sequential apply
  (`:270-277`), associativity (`:279-288`), 50×50 random edits with invert round-trip (`:290-316`), JSON (`:318`).
  Example tables: compose (`:33-68`), map (`:70-130`), mapPos (`:132-179`).

### 2.5 Implications for pile-markdown

- [Opinion] Port nearly verbatim (~580 lines, MIT). `enum Section { Keep(usize), Replace { del, ins } }` replaces the
  `-1` sentinel; `addSection` stays the only push path; `inserted` holds one `Text` per `Replace` (CM6's padding is a
  pair-indexing artifact). Private fields: only `new`/`compose`/`map`/`invert` build sets, so non-canonical sets
  cannot be constructed.
- **pile's edit log** subscribes to `changes()` per committed transaction, together with the origin (§3): a
  `ChangeSet` alone doesn't say user vs remote vs undo.
- **Port the property tests** with `proptest`: the laws in §2.4, plus "every mapped selection is in bounds".

### 2.6 Pitfalls CM6 hit

- 6.1.0: "Refine change mapping to preserve insertions made by concurrent changes" (`state/CHANGELOG.md:127`, section
  at :123). Concurrent insert-inside-delete is the hard case, which is why the `inserted` guard exists.
- 6.0.1: "effects' `map` methods [were] called with an incorrect change set when filtering changes"
  (`state/CHANGELOG.md:137`). Filtering has to map effects through `back`, the inverse of the *suppressed* part
  (`transaction.ts:372-377`).

## 3. `Transaction`, `TransactionSpec`, and the extension system

### 3.1 Spec → Transaction → State

- **`TransactionSpec`** (`transaction.ts:121-154`): `changes`, `selection`, `effects` (positions in the doc *after*
  this spec's changes, `:125-131`), `annotations`, `userEvent`, `scrollIntoView`, `filter` (false = skip filters),
  `sequential` (positions refer to the doc produced by previous specs, `:147-153`).
- **`state.update(...specs)`** → `resolveTransaction` (`state.ts:91-93`; `transaction.ts:343-353`):
  1. resolve each spec to `{changes: ChangeSet, selection, effects, annotations}` (`:330-341`);
  2. `mergeTransaction` (`:310-328`): non-sequential uses `mapForA = b.changes.map(a.changes)` and
     `mapForB = a.changes.mapDesc(b.changes, true)`; changes compose as `a ∘ mapForA`; each side's selection and
     effects map through its own mapping; the later selection wins;
  3. `filterTransaction` (`:356-390`): `changeFilter`s return `true`/`false`/suppress-ranges, unioned by
     `joinRanges` (`:290-300`) and cut with `ChangeSet.filter`; selection/effects map through the inverse of what
     was dropped (`:366-379`). Then `transactionFilter`s run in **reverse precedence**; returned specs are
     re-resolved **with filters off** (`:382-388`);
  4. `extendTransaction` (`:392-401`): `transactionExtender`s add only effects/annotations and run even with
     `filter:false` (`state.ts:432-443`).
- **`Transaction`** (`transaction.ts:163-188`) holds `startState`, `changes`, explicit `selection?`, `effects`,
  `annotations`, `scrollIntoView`. The constructor **always** adds `Transaction.time.of(Date.now())` (`:186-187`).
  `newDoc`/`newSelection`/`state` are lazy and memoised (`:203-222`); filters should use `newDoc` to avoid forcing a
  state they may discard (`:197-202`).
- **Annotations** (`transaction.ts:249-287`): `time`; `userEvent`, a dot hierarchy (`input.type.compose`,
  `delete.backward`, `select.pointer`) matched by prefix + `.` (`:244-247`); `addToHistory`; `remote`. Nothing in
  state or commands reads `remote` (its definition at `:287` is the only hit); history keys on
  `addToHistory === false` (`history.ts:71-72`).
- **`applyTransaction`** (`state.ts:95-125`) rebuilds `Configuration` only if a reconfigure effect is present
  (`:98-122`), then constructs the new state, eagerly computing every dynamic slot (`:54-60`). Without
  `allowMultipleSelections` the selection is forced `asSingle()` (`:123, 251`).
- **`changeByRange(f)`** (`state.ts:144-171`): `f` runs per range against the *start* state; each range's changes map
  over the accumulated ones and earlier ranges map forward. Every editing command uses it (`commands.ts:522, 804,
  839`).

### 3.2 The extension system: `Facet`, `StateField`, `Compartment`

- **`StateField<V>`** `{create, update(value, tr), compare?, provide?, toJSON?, fromJSON?}` (`facet.ts:259-289`). It
  stores a new value only when `!compare(old, new)` and then reports `Changed` (`:329-335`); it survives reconfigure
  if present before (`:336-348`; `test-state.ts:91`).
- **`Facet<I, O>`**: multi-input value with `combine`/`compare`/`compareInput`/`static`/`enables` (`facet.ts:6-76`).
  Inputs are static `of(value)` or dynamic `compute(deps, get)`/`computeN`/`from(field)`, recomputed only when a
  declared dep (`"doc"`, `"selection"`, field, facet) changed (`:78-111, 152-173`).
- **Resolution** (`facet.ts:468-555`): flatten, sort by `Prec` then order, dedupe (higher precedence wins,
  `:523-529`), assign addresses (low bit = static), evaluate lazily via `ensureAddr`, whose `Computing` status throws
  "Cyclic dependency between fields and/or facets" (`:557-573`).
- **`Compartment`**: a replaceable extension sub-tree, reconfigured by an effect (`facet.ts:412-442`); using one
  twice throws (`:534-535`; `test-state.ts:112`).
- **Why it exists** [Opinion]: independent npm packages (history, language, autocomplete, view plugins) must feed
  shared slots (keymaps, `changeFilter`s, `languageData`) without knowing each other, inside one immutable state,
  under hot reconfiguration. The cost shows in "multiple instances of @codemirror/state are loaded, breaking
  instanceof checks" (`facet.ts:549`).

### 3.3 Is a simpler Rust equivalent enough?

[Opinion, recommended] Yes.

- pile-markdown's state is a **closed set** known at compile time: doc, selection, history, block tree, reveal
  inputs, config. Make `EditorState` a concrete struct; each field's update is a plain function called in a fixed
  order in `apply`, which is the static form of CM6's dependency graph.
- Keep: (1) **effects as data** with `map`: a closed `enum Effect` plus `Host(Arc<dyn HostEffect>)`; (2) **typed
  annotations**: `user_event: Option<UserEvent>` (enum with a parent relation), `history: HistoryPolicy {Record,
  Skip, Isolate(..)}`, `remote`, `time` from an **injected clock** (CM6 tests inject `Transaction.time.of(atTime)`,
  `test-history.ts:18-21`); (3) **a filter list** on the config with CM6's two powers, suppress ranges and rewrite
  the spec (pile: "don't edit frontmatter while syncing"); (4) **`change_by_range`**, even with a single caret.
- Drop facets, precedence, compartments and lazy slots. pile-editor owns keymaps/view config as plain Rust;
  reconfiguring is swapping `Arc<Config>`. Cost: third parties can't add fields; an `AnyMap` keyed by `TypeId` can
  be added later without breaking the core.

## 4. `EditorSelection` / `SelectionRange`

### 4.1 Representation

- **`SelectionRange`** = `from ≤ to` + packed `flags` (`selection.ts:3-32`): 3 bits bidi level (7 = unset), 2 bits
  assoc, 1 bit `Inverted` (head < anchor), the rest goal column (`0xffffff` = none); `anchor`/`head` derive from
  `Inverted` (`:36-40`).
- **`assoc`**: "-1 means the character before its position, 1 the character after, and 0 means no association"
  (`:45-49`). It is the mapping assoc for empty ranges (`:71-73`) and picks the visual line of a wrap-boundary caret
  (`view/src/cursor.ts:66-68, 117`). Motion sets it: `byCharLogical` returns `cursor(pos, forward ? -1 : 1)`,
  sticking to the char just crossed (`commands.ts:62`); line end `-1`, line start `+1` (`commands.ts:284-286`).
  Non-empty ranges point it at the anchor (`selection.ts:207`; 0.19.7, `state/CHANGELOG.md:189`).
- **`goalColumn`** is pixels from the content's left edge, not chars (`view/src/cursor.ts:115-121`). Vertical motion
  keeps it (`:136`); any other motion builds fresh cursors without it. `eq` compares it (`selection.ts:88-91`).
- **`bidiLevel`** is only stored, for the view's bidi caret placement (`selection.ts:51-56`).
- **`EditorSelection {ranges, mainIndex}`**: "sorted by position. Ranges cannot overlap (but they may touch, if they
  aren't empty)" (`selection.ts:110-119`).

### 4.2 Normalisation invariant

- `EditorSelection.create` (`selection.ts:184-192`) checks sortedness (empty ranges strictly after `prev.to`,
  non-empty `from ≥ prev.to`) and otherwise calls `normalized` (`:213-226`): sort, merge overlaps (points merge when
  touching), keep the later range's direction, track `mainIndex`. Zero ranges throw (`:185`). Tests:
  `state/test/test-selection.ts:14-42`. `asSingle()` applies when multi-select is off, the default (`state.ts:123,
  251`; `extension.ts:12-15`).

### 4.3 Implications for pile-markdown

- **`assoc` disambiguates Typora reveal.** With the caret at `**bold**|`, "touching the span" depends on the side.
  [Opinion] The reveal rule takes `(pos, assoc)`, and motion sets assoc as CM6 does. The same bit fixes GPUI's
  wrap-point affinity gap (`docs/research/block-editor.md:79`).
- **`goal_x: Option<f32>`** in layout px, opaque to pile-markdown, cleared by building new ranges on non-vertical
  motion.
- [Opinion] Keep the multi-range `Selection` (+ `main`, CM6 normalisation) but default to single: the mapping code is
  the same, `SmallVec<[_; 1]>` avoids allocation, and `change_by_range` fits table-column edits [INFERENCE]. Private
  fields make an unnormalised selection unrepresentable; bounds-check in `Transaction::new`.

## 5. History (`commands/src/history.ts`)

### 5.1 Data

- **`HistoryState {done, undone, prevTime, prevUserEvent}`** in a `StateField` (`history.ts:50-92, 309-313`). Each
  `HistEvent` (`:158-176`): `changes` = the **inverted** set, `tr.changes.invert(tr.startState.doc)` (`:211`);
  `effects` from `invertedEffects` (`:21, 205-209`); `mapped` (pending mapping for events below); `startSelection`;
  `selectionsAfter` (for `undoSelection`). A changes-less selection event may sit on top (`:162-164, 214-216`).
- **Config** (`:23-48`): `minDepth` 100 (combined by max), `newGroupDelay` 500 ms (min), `joinToEvent(tr,
  isAdjacent)` (default `isAdjacent`, OR-combined).

### 5.2 Grouping (`addChanges`, `history.ts:319-337`)

A new event joins the last one only if all of these hold:

- the last event has non-empty changes;
- the userEvent is absent or matches `/^(input\.type|delete)($|\.)/` (`:307`);
- either:
  - no selection-only change happened since (`!lastEvent.selectionsAfter.length`), **and**
    `time - prevTime < newGroupDelay`, **and** `joinToEvent(tr, isAdjacent(last.changes, event.changes))`;
  - **or** the userEvent is exactly `"input.type.compose"`. IME composition always joins (`:327-328`).

More details:

- `isAdjacent` (`:228-238`): any range changed by the last (inverted) event touches the new change's range in the new
  doc, inclusive (`t >= from && f <= to`).
- Joining composes `event.changes.compose(lastEvent.changes)`. That is new-inverse first, then old-inverse, because
  undoing reverses order (`:330`). The **first** event's `startSelection` is kept (`:332`).
- `prevTime` is updated to the latest transaction's time (`:336`). So the 500 ms is measured **since the last
  keystroke**, not since the group started.
- Any new change clears `undone`: `new HistoryState(done, none, …)` (`:336`).
- Selection-only transactions (`:339-347`) are appended to `selectionsAfter`. Consecutive `select.*` events of the
  same shape (same count, same emptiness, `eqSelectionShape` `:240-243`) within the delay collapse into one entry.
  Tests: `test-history.ts:404-452`.
- `isolateHistory` annotation `"before" | "after" | "full"` (`:9-14, 68-69, 81`) sets `prevTime = 0` via
  `isolate()`, so the next join test fails (`:315-317`). Test: `test-history.ts:344-353`.

### 5.3 Undo / redo (`pop`, `history.ts:355-382`)

- Undo dispatches `{changes: event.changes, selection: event.startSelection, effects, annotations: fromHistory…,
  filter: false, userEvent: "undo"|"redo", scrollIntoView: true}`. `filter: false` keeps filters away from undo.
- The field sees `fromHistory` (`:58-66`) and turns the undo transaction into an inverse event on the **other**
  branch. Its selection is `selectionsAfter[0]`, or `startSelection` mapped through the inverse (`:358-359`), so redo
  restores the post-change selection (6.3.1, `commands/CHANGELOG.md:117`). Depths ignore a top selection-only event
  (`:142-154`).

### 5.4 Mapping through remote / non-history changes

- `addToHistory: false` is not recorded; `addMapping(tr.changes.desc)` maps **both** branches (`history.ts:71-72,
  349-353, 276-292`). Only the **top** event is rebased eagerly by `mapEvent` (`:294-305`): changes, effects,
  selections. Its `mapped` accumulates `mapping.mapDesc(event.changes, true)` for the events *below*, applied lazily
  when it is popped (`:370-371`). An event mapped down to nothing is dropped and its mapping passed on (`:281-289`).
- Tests: `test-history.ts:152-161` (changes mapped through each other), `:204-213` (remote deletes everything → undo
  returns false), `:355-362` (grouping around a non-history transaction), `:364-375` (selections).

### 5.5 Depth limit

- `updateBranch` (`history.ts:221-226`) cuts with `start = to + 1 > maxLen + 20 ? to - maxLen - 1 : 0`: amortised
  truncation, up to 20 over `minDepth` before an O(n) slice. Test: `test-history.ts:327-334`.

### 5.6 Implications for pile-markdown

- **Use inverted `ChangeSet` + selection, not snapshots.** That makes undo O(edit) in memory and lets it survive
  remote edits (pile's agents and multi-writer sync; `docs/research/old-pile-and-openrouter.md:42` mentions a
  multi-writer MW-P0..P3 history). Agent writes should be `HistoryPolicy::Skip` + `remote: true` and get mapped
  through, exactly as `receive()` does in the tests (`test-history.ts:22-25`).
- **Typora's grouping differs from CM6's.** Typora coalesces typing in one block for <3 s **since the command
  started**, and breaks on insert↔delete switches, Enter, block change and structural ops
  (`docs/research/typora/source.md:387-396`). CM6 measures 500 ms since the **last** edit and lets `input.type` and
  `delete` join each other (`history.ts:307, 322-328`).
  - [Opinion] Keep CM6's mechanism (`joinToEvent` + `isolate`) but store `group_started_at`, so a Typora-style
    predicate is expressible. CM6's `joinToEvent` cannot see the group start.
  - Use `isolate(Before)` on structural commands (block split, list toggle, table ops).
- Keep `"input.type.compose"`-always-joins for IME. Marked-text updates must also not split groups. A related lesson
  from zorite: marked text is not undo-recorded (`docs/research/block-editor/gpui.md:106`).
- Port the history tests as-is. They are pure state tests with an injectable clock.

### 5.7 Pitfalls CM6 hit

- 6.6.1: "incorrectly track inverted effects when adding multiple edits to a single history event"
  (`commands/CHANGELOG.md:75`). The fix is visible at `history.ts:331`: the new event's effects are mapped through
  `lastEvent.changes` before concatenation.
- 6.10.1: "Move the selection to a less surprising place when undoing, moving the selection, redoing, then undoing
  again" (`commands/CHANGELOG.md:11`).
- Test name `"restores the selection before the first change in an item (#46)"` (`test-history.ts:275`) records an
  old bug: the group must keep the *first* `startSelection`.

## 6. Commands for prose

### 6.1 Shape

- A command is `(target: {state, dispatch}) => boolean` (`StateCommand`, `state/src/extension.ts:10`) or `(view) =>
  boolean`.
- Motion goes through `moveSel(target, how)` (`commands.ts:25-31`): map every range, return false if nothing changed
  (`eq(…, true)` includes assoc), and dispatch with `userEvent: "select"` + `scrollIntoView` (`:19-21`).
- Extension goes through `extendSel`, which keeps the anchor and takes the new head's goal, bidi and assoc
  (`commands.ts:311-319`).
- **A non-empty range collapses to its edge on plain motion** rather than moving (`rangeEnd`, `commands.ts:33-39,
  78`).

### 6.2 Character motion

- `cursorCharLeft` = `cursorByChar(view, !ltrAtCursor(view))` (`commands.ts:47`). Left/right is mapped to
  backward/forward by text direction at the main head.
- `view.moveByChar` (`view/src/cursor.ts:79-100`) steps visually through bidi spans with `moveVisually`. At the line
  end it crosses into the next line and reports `"\n"` as the char moved over (`:85-91`).
  - It takes an optional `by(initial) => (next) => bool` predicate and continues while the predicate holds. This is
    the hook for group motion.
- The logical variant `byCharLogical` (`commands.ts:56-63`) uses `findClusterBreak(line.text, pos - line.from,
  forward)`.
- **`findClusterBreak(str, pos, forward, includeExtending)`** delegates to `@marijn/find-cluster-break`
  (`state/src/char.ts:1-11`; dependency `state/package.json:29`). It skips surrogates, extending chars, ZWJ sequences
  and flag pairs (doc comment `char.ts:3-8`).

### 6.3 Group motion

- `byGroup(view, pos, start)` (`view/src/cursor.ts:102-110`) takes `cat = categorize(firstChar)`. While the category
  is `Space` it adopts the next category, then continues while `nextCat == cat`. So "skip leading spaces, then one
  run of one category".
- `CharCategory {Word, Space, Other}` (`state/src/charcategory.ts:4-35`): `Space` = no `\S`; `Word` =
  `\p{Alphabetic}`, `\p{Number}`, `_` or language `wordChars`; else `Other`. Punctuation runs are their own group
  (`**` is one).
- The Windows variant `toGroupStart` ends at the start of the next group (`commands.ts:92-109`).
- `groupAt` (double-click word) expands both ways over the same category, using cluster breaks
  (`view/src/cursor.ts:15-36`). `state.wordAt` is the Word-only version (`state.ts:382-397`).

### 6.4 Line boundary

- `moveByLineBoundary` (`commands.ts:257-266`):
  - first the visual wrap boundary (`moveToLineBoundary(…, includeWrap=true)`). If that didn't move and we're not at
    the logical end, it uses the logical boundary.
  - **Backward only:** if it landed at `line.from` and the line has leading whitespace, it stops at the end of the
    indentation first (Home toggles).
- The view implementation (`view/src/cursor.ts:65-77`) hit-tests at the editor's left/right edge at the caret's
  y-centre. It returns `assoc` `-1` at the end and `+1` at the start.

### 6.5 Deletion

- `deleteBy(target, by)` (`commands.ts:519-548`):
  - Per range via `changeByRange`. An empty range deletes to `by(range)`. The userEvent is `delete.backward`,
    `delete.forward` or `delete.selection`.
  - Both ends are expanded out of **atomic ranges** (`skipAtomic`, `:550-556`).
  - The new cursor gets assoc toward the deleted side (`:539`).
- `deleteCharBackward` = `deleteByChar(view, false, byIndentUnit=true)` (`commands.ts:558-578`):
  - In leading whitespace it deletes back to the previous indent-unit column.
  - Otherwise `findClusterBreak(line.text, pos, forward=false, includeExtending=forward)`. **Backward deletion passes
    `includeExtending=false`**, so it removes combining marks one at a time (changelog 0.19.8, `commands/CHANGELOG.md:241`).
  - At a line start it deletes the `\n` (`:568-569`).
  - It special-cases variation selectors U+FE00–FE0F so they are not left orphaned (`:570-571`; changelog 6.3.1,
    `commands/CHANGELOG.md:119`).
- `deleteGroupBackward` (`commands.ts:588-605`) walks clusters with the categorizer. It skips one leading single
  space, stops at the line boundary, and deletes the `\n` only when nothing else moved.

### 6.6 Newline

- `insertNewlineAndIndent` (`commands.ts:836-859`), per range: indent via `IndentContext` (`simulateBreak`) or the
  line's leading whitespace (`:843-846`); strip whitespace after the cursor (`:848`); replace from `line.from` if the
  prefix is blank (`:850`); explode between brackets (`:841, 849, 852`); insert `Text.of(["", indent])`
  (`:851-854`); userEvent `"input"` (`:856`).

### 6.7 Line selection

- `selectLine` (`commands.ts:447-451`) uses `selectedLineBlocks` (`:700-715`). It merges ranges on the same or
  adjacent lines. A range ending exactly at a line start does not include that line (`:704`). Then it selects
  `[from, min(to+1, len)]`, including the newline.

### 6.8 Implications for pile-markdown / pile-editor

- **Split commands by what they need:**
  - **Pure state commands** live in pile-markdown: logical char/group motion, delete by char/group, newline, select
    line/word, history. They are `fn(&EditorState) -> Option<TransactionSpec>`.
  - **Layout-dependent motion** (visual left/right in bidi, vertical, wrap boundary) needs a trait implemented by
    pile-editor, the way CM6 puts it on `EditorView`.
- **Markers must count as atomic.** In Typora mode, hidden markers behave like CM6's `atomicRanges`: motion and
  deletion skip over them (`skipAtomic`, `commands.ts:550-556`; `view/src/cursor.ts:140-180`). The atomic set is
  derived from reveal state, so it must be recomputed *after* the caret moves (the reveal follows the caret).
  [INFERENCE] pile-editor will need CM6's two-step approach: compute the target, then `skipAtoms(oldPos, newPos)`
  with the direction bias (`cursor.ts:177-180`).
- **Graphemes:** use `unicode-segmentation` (already cloned at `~/ref/unicode-segmentation`) for `find_cluster_break`.
  Replicate CM6's backward-delete exceptions: per-extending-char deletion and the VS16 rule.
- **Prose word groups:** `CharCategory` is enough, plus `wordChars` for `'` inside words [INFERENCE: "don't" should
  be one group in prose; CM6 splits it, because `'` is Other].
- `insertNewlineAndIndent` is the wrong default for markdown. List continuation is a markdown command, not an indent
  computation. Keep CM6's shape (per-range `changeByRange`, strip trailing whitespace, `isolate`).

### 6.9 Pitfalls CM6 hit

- 6.3.2: "a regression that caused `deleteCharBackward` to sometimes delete a large chunk of text"
  (`commands/CHANGELOG.md:111`).
- 0.19.3: "`deleteCharForward`/`Backward` behaved incorrectly when deleting directly before or after an atomic range"
  (`commands/CHANGELOG.md:277`).
- "Fix a bug in `insertNewlineAndIndent` that would delete text between brackets if it had no corresponding AST node"
  (`commands/CHANGELOG.md:141`).

## 7. Language / syntax state: incremental, non-blocking parsing

### 7.1 Structure

- **`Language.state` is a `StateField<LanguageState>`** (`language.ts:553-560`). `LanguageState` holds an immutable
  `tree` plus a **mutable** `ParseContext` that "is used to preserve work done during the lifetime of a state when
  moving to the next state" (`:520-531`).
  - This is the one deliberate hole in the immutability.
- **`syntaxTree(state)`** returns `field.tree`, documented as "possibly incomplete" (`language.ts:199-206`). Every
  consumer must accept a partial tree.
- **`ParseContext`** (`language.ts:319-347`) holds `parser`, `state`, `fragments: TreeFragment[]` (reusable old
  subtrees), `tree`, `treeLen` (how far the tree is valid), `viewport`, `skipped` regions and `scheduleOn`.
- **Incrementality comes from fragments:**
  - On a doc change, `ParseContext.changes` calls `takeTree()` to keep any partial work. It then converts the
    `ChangeDesc` to `ChangedRange`s via `iterChangedRanges` and calls `TreeFragment.applyChanges(fragments, ranges)`.
  - It resets `tree = empty, treeLen = 0` and maps `viewport`/`skipped` (`language.ts:417-436`).
  - `applyChanges` cuts fragments at changed ranges, keeps gaps ≥ `minGap = 128`, and records the offset shift and
    `openStart/openEnd` (`lezer-common/src/parse.ts:75-100`).
  - The next `startParse(new DocInput(doc), fragments)` reuses untouched subtrees (`language.ts:354-356`).

### 7.2 Work budget (`const enum Work`, `language.ts:288-314`)

`Apply = 20` ms sync per transaction; `MinSlice = 25` / `Slice = 100` ms idle slices; `MinPause = 100` /
`MaxPause = 500` ms pacing; `ChunkBudget = 3000` ms per `ChunkTime = 30000` ms (≤10% CPU); `ChangeBonus = 50` ms per
focused change; `MaxParseAhead = 1e5` chars past the viewport; `InitViewport = 3000` chars at state creation.

### 7.3 Sync part

- **`LanguageState.apply(tr)`** (`language.ts:533-543`) does at most 20 ms of work per transaction, up to
  `max(mapPos(old treeLen), viewport.to)` if the previous parse was incomplete. If time runs out, it calls
  `takeTree()`.
- `takeTree()` (`language.ts:391-401`) forces the partial parse to `stopAt(parsedPos)` and finishes it, so a valid
  prefix tree is always published.
- **`ParseContext.work(until, upto)`** (`language.ts:359-388`) loops `parse.advance()` until done or `until()`. When a
  parse finishes short of `upto` (because `stopAt` was hit), it starts a new parse from the fragments.
- **`ensureSyntaxTree(state, upto, timeout=50)`** (`language.ts:211-219`): for commands that *need* the tree
  (indentation, folding, bracket matching). It widens the viewport temporarily, does up to `timeout` ms of work, and
  returns `null` on failure.
  - `syntaxTreeAvailable` is the non-blocking check (`:228-230`). `forceParsing` dispatches an empty transaction to
    publish the result (`:236-240`).

### 7.4 Async part

- **The `parseWorker` ViewPlugin** (`language.ts:577-655`) schedules `requestIdleCallback` behind a `MinPause`
  `setTimeout` (`:562-572`).
- Each slice works ≤ `min(chunkBudget, Slice, deadline.timeRemaining()-5)` and yields early if
  `navigator.scheduling.isInputPending()` (`:620-625, 574-575`).
- It parses **viewport first** when the tree is behind the viewport and the doc is large (`viewportFirst`, `:622`),
  then up to `MaxParseAhead` beyond it.
- When done or out of budget, it publishes with `view.dispatch({effects: Language.setState.of(new
  LanguageState(cx))})` (`:627-630`). **The tree reaches the state only through a transaction.**
- The budget is replenished per 30 s chunk only while focused (`:612-616`). Changes while focused add a 50 ms bonus
  (`:595`).
- **Viewport-limited parsing:**
  - A parser may call `skipUntilInView(from, to)` (`language.ts:466-468`).
  - When the viewport later overlaps a skipped range, `updateViewport` cuts those fragments and resets the parse
    (`:439-453`).
  - `getSkippingParser(promise)` stands in for not-yet-loaded nested languages (`:477-502`).

### 7.5 How lezer-markdown reuses blocks

- Relevant because pile parses markdown. In `lezer-md/src/markdown.ts:705`, each block start tries
  `reuseFragment(line.basePos)`.
- `FragmentCursor.moveTo` finds a fragment node starting exactly at this line inside an unchanged fragment
  (`:1843-1864`). It is reused only if `tree.prop(NodeProp.contextHash) == this.block.hash` (`:1866-1869`).
- So **a block is reused only when its container context (list/blockquote nesting) is identical**, and
  `fragmentEnd` drops the last line of a fragment so a changed following line can't extend a reused paragraph
  (`:1846-1850, 1872`).
- `stopAt` can only move backwards (`:737-740`).

### 7.6 Implications for pile-markdown

- **The tree is a versioned, possibly-partial field.** Hold `blocks: Arc<BlockTree>` + `parsed_upto: usize` in the
  state. Readers handle "not parsed yet" by falling back to raw text styling, which is CM6's contract.
- **Synchronous budget for the caret's block.** Typora reveal and input rules need the *edited* block's structure
  immediately. Do a bounded synchronous reparse of the changed block range in `apply` (the equivalent of
  `Work.Apply`). Hand the rest of the document to a GPUI background task over an O(1) `Text` snapshot.
  [INFERENCE] Markdown block boundaries are line-local in practice (blank lines, fences, lists), which lets the
  sync part stay small. The exception is fences and HTML blocks, whose opening can retype everything below.
- **Publish background results as an effect.** The result arrives as `Effect::SyntaxParsed { base_version, tree }`.
  If the doc moved on, either map the tree via `ChangeDesc` (fragment-style offset shift) or discard it and
  reschedule. Never mutate state outside a transaction; CM6 publishes via `setState` for the same reason.
- **Fragment reuse needs a context key.** pulldown-cmark is not incremental (`docs/research/editor-crates.md:70`).
  pile can still get lezer-style reuse at **block granularity**: keep the previous block list, map it through the
  `ChangeDesc`, and reparse from the last unchanged block start before the edit to the first block after the edit
  whose start offset and container-context hash match the old one.
  - This is lezer-markdown's `contextHash` + "drop the fragment's last line" rule (`lezer-md/src/markdown.ts:1846-1850,
    1866-1869`) restated for a Rust block scanner.
- **Budgeting:** a user-visible doc is a single note, so CM6's 10% CPU cap and idle callbacks are overkill. Keep
  "viewport first" ordering and "yield when input pending" (in GPUI: cancel the background task on each new
  transaction and restart from the new fragments).

### 7.7 Pitfalls CM6 hit

- 0.19.9: "the parser sometimes wouldn't reuse parsing work done in the background on transactions"
  (`language/CHANGELOG.md:271`). That is why `changes()` calls `takeTree()` first (`language.ts:419`).
- 0.19.6: "background parse work would be scheduled too aggressively, degrading responsiveness on a newly-created
  editor with a large document". Also "limit the amount of parsing done on state creation" (`language/CHANGELOG.md:289,
  291`), hence `InitViewport = 3000`.
- 0.19.7: "the parse worker could incorrectly stop working when the parse tree has skipped gaps" (`:283`).
- 6.3.1: "`ensureSyntaxTree` [returned] incomplete trees when using a viewport-aware parser" (`:177`).
- 0.19.3: "a parse that skipped content with `skipUntilInView` would in some cases not be restarted when the range
  came into view" (`:311`).
- 0.17.3: "Prevent parser from running too far past the current viewport in huge documents" (`:393`).

## 8. Cross-cutting invariants worth copying

1. **No silent desync.** Every ChangeSet is whole-document and length-checked at `apply`, `compose` and `map`. In
   Rust, enforce this with private fields plus `assert!` (not `debug_assert!`); it is cheap (one usize compare).
2. **Positions in a spec refer to the post-change doc** (`transaction.ts:125-131`). Combined specs are reconciled by
   mapping, never by callers doing arithmetic.
3. **Selections are always normalised and in bounds** (`selection.ts:184-192, 229-232`).
4. **State changes only through transactions.** That includes async parse results (`language.ts:629`) and history
   (`history.ts:117-127`).
5. **Filters never see undo.** History pops with `filter: false` (`history.ts:377`).
6. **Inverted changes, mapped lazily**, keep undo correct under remote edits (`history.ts:276-305`).

## A Rust shape for pile-markdown's state core

```rust
// text.rs — persistent byte-indexed tree; leaves are byte chunks (≤1 KiB), summaries {bytes, newlines}.
#[derive(Clone)] pub struct Text(Arc<Node>);           // O(1) clone; bytes stored verbatim (no EOL normalisation)
pub struct Line<'a> { pub from: usize, pub to: usize, pub number: NonZeroUsize, text: &'a Text }
impl Text {
    pub fn from_str(s: &str) -> Self;  pub fn len(&self) -> usize;  pub fn lines(&self) -> NonZeroUsize;
    pub fn line_at(&self, pos: usize) -> Line<'_>;     // panics if pos > len or not a char boundary
    pub fn line(&self, n: NonZeroUsize) -> Line<'_>;
    pub fn slice(&self, r: Range<usize>) -> Text;      // shares subtrees
    pub fn chunks(&self, r: Range<usize>) -> impl DoubleEndedIterator<Item = &str>;
    pub fn ptr_eq_prefix(&self, other: &Text) -> usize; // scanIdentical analogue
}
// change.rs — port of change.ts; private fields ⇒ canonical form is unforgeable.
#[derive(Clone, Copy)] enum Section { Keep(usize), Replace { del: usize, ins: usize } }
#[derive(Clone)] pub struct ChangeDesc { sections: SmallVec<[Section; 4]> }
#[derive(Clone)] pub struct ChangeSet { desc: ChangeDesc, inserted: SmallVec<[Text; 2]> } // one per Replace
pub struct Edit { pub range: Range<usize>, pub insert: Text }   // all against the base doc, any order
#[derive(Clone, Copy)] pub enum Assoc { Before, After }
#[derive(Clone, Copy)] pub enum Track { Del, Before, After }
impl ChangeDesc {
    pub fn len(&self) -> usize;  pub fn new_len(&self) -> usize;  pub fn is_empty(&self) -> bool;
    pub fn map_pos(&self, pos: usize, assoc: Assoc) -> usize;
    pub fn map_pos_tracked(&self, pos: usize, assoc: Assoc, t: Track) -> Option<usize>;
    pub fn compose(&self, next: &ChangeDesc) -> ChangeDesc;
    pub fn map(&self, over: &ChangeDesc, before: bool) -> ChangeDesc;
    pub fn inverted(&self) -> ChangeDesc;  pub fn touches(&self, r: Range<usize>) -> Touch;
    pub fn changed_ranges(&self, individual: bool) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + '_;
}
impl ChangeSet {
    pub fn new(doc_len: usize, edits: impl IntoIterator<Item = Edit>) -> Result<Self, ChangeError>;
    pub fn empty(doc_len: usize) -> Self;  pub fn desc(&self) -> &ChangeDesc;
    pub fn apply(&self, doc: &Text) -> Text;                       // assert!(doc.len() == self.len())
    pub fn invert(&self, base: &Text) -> ChangeSet;
    pub fn compose(&self, next: &ChangeSet) -> ChangeSet;          // assert!(self.new_len() == next.len())
    pub fn map(&self, over: &ChangeDesc, before: bool) -> ChangeSet;
    pub fn changes(&self) -> impl Iterator<Item = (Range<usize>, Range<usize>, &Text)> + '_;
}
// selection.rs
#[derive(Clone, Copy, PartialEq)] pub struct SelRange { anchor: usize, head: usize, assoc: Option<Assoc>,
    goal_x: Option<f32>, bidi: Option<u8> }                      // goal_x is opaque layout px
#[derive(Clone)] pub struct Selection { ranges: SmallVec<[SelRange; 1]>, main: usize } // sorted, merged
impl Selection {
    pub fn cursor(pos: usize, assoc: Option<Assoc>) -> Self;
    pub fn new(ranges: impl IntoIterator<Item = SelRange>, main: usize) -> Self; // normalises (CM6 create)
    pub fn map(&self, ch: &ChangeDesc) -> Self;  pub fn main(&self) -> &SelRange;  pub fn as_single(self) -> Self;
}
// transaction.rs
pub enum UserEvent { InputType, InputCompose, InputPaste, InputDrop, DeleteBackward, DeleteForward,
    DeleteSelection, DeleteCut, MoveDrop, Select, SelectPointer, Undo, Redo, Structural(&'static str) }
pub enum HistoryPolicy { Record, Skip, Isolate(Isolate) }   pub enum Isolate { Before, After, Full }
pub struct Origin { pub user_event: Option<UserEvent>, pub history: HistoryPolicy, pub remote: bool, pub time: Instant }
pub enum Effect { SyntaxParsed { base: DocVersion, tree: Arc<BlockTree> }, Host(Arc<dyn HostEffect>) }
pub trait HostEffect: Send + Sync { fn map(&self, ch: &ChangeDesc) -> Option<Arc<dyn HostEffect>>; }
#[derive(Default)] pub struct TransactionSpec { pub edits: Vec<Edit>, pub selection: Option<Selection>,
    pub effects: Vec<Effect>, pub origin: Option<Origin>, pub scroll_into_view: bool, pub filter: bool }
pub struct Transaction { start: EditorState, changes: ChangeSet, selection: Option<Selection>,
    effects: Vec<Effect>, origin: Origin, scroll_into_view: bool }
pub trait TransactionFilter: Send + Sync {
    fn suppress(&self, tr: &Transaction) -> Suppress { Suppress::None } // None | All | Ranges(Vec<Range<usize>>)
    fn rewrite(&self, tr: Transaction) -> Transaction { tr }
}
// state.rs — concrete fields instead of Facet/StateField; update order is fixed in `apply`.
#[derive(Clone)] pub struct EditorState { doc: Text, version: DocVersion, selection: Selection,
    history: Arc<History>, blocks: Arc<BlockTree>, parsed_upto: usize, config: Arc<Config> }
impl EditorState {
    pub fn new(doc: Text, config: Arc<Config>) -> Self;
    pub fn update(&self, specs: impl IntoIterator<Item = TransactionSpec>, clock: &dyn Clock) -> Transaction;
    pub fn apply(&self, tr: &Transaction) -> EditorState;      // doc → selection → history → blocks (sync budget)
    pub fn change_by_range(&self, f: impl FnMut(&SelRange) -> (Vec<Edit>, SelRange)) -> TransactionSpec;
}
// history.rs / commands.rs
pub struct History { done: Vec<HistEvent>, undone: Vec<HistEvent>, prev_time: Option<Instant>,
    group_started: Option<Instant>, prev_event: Option<UserEvent> }
struct HistEvent { inverse: Option<ChangeSet>, effects: Vec<Effect>, mapped: Option<ChangeDesc>,
    start_selection: Option<Selection>, selections_after: Vec<Selection> }
pub type Command = fn(&EditorState) -> Option<TransactionSpec>;  // undo, redo, delete_char_backward, …
pub trait Layout { fn move_visual(&self, r: &SelRange, forward: bool) -> SelRange;
    fn line_boundary(&self, r: &SelRange, forward: bool) -> SelRange;
    fn move_vertical(&self, r: &SelRange, forward: bool, px: Option<f32>) -> SelRange; } // impl'd by pile-editor
```
