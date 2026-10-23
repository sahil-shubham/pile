# Spec: pile interval set (D9)

Sources are `~/ref/codemirror/state/src/rangeset.ts` (RS), `~/ref/codemirror/view/src/decoration.ts` (DECO) and `state/src/change.ts` (CH). Pile's `ChangeDesc::map_pos` / `map_pos_tracked` (`crates/pile-markdown/src/change.rs:129-168`) is already a line-for-line port of `mapPos`. `Assoc::{Before,After}`, `Track::{Del,Before,After}` and `Touch` exist, so the set needs no new change-mapping primitive.

## 0. Findings and corrections to the plan

- **D9's cites are loose.** The builder's order assertion is RS:491-494 (the plan says 492-494), and `mapMode` is assigned at DECO:333. The side enum is DECO:171-185.
- **The order assertion fires only when ranges touch or overlap.** It is evaluated only when `diff <= 0`, where `diff = (from - lastTo) || (startSide - last.endSide)`. When `diff > 0`, `from >= lastTo >= lastFrom`, so ordering is implied. The effective rule is `(from, startSide) >= (lastFrom, lastStartSide)` lexicographically, with equality allowed.
- **Overlap goes to a spill layer, not an error.** In `RangeSetBuilder.add`, `addInner` returns false when `diff < 0` (RS:495) and the range goes to `nextLayer`. Each layer is non-overlapping, so `to` is sorted within a layer and chunks can binary-search by `to`. Pile's spans nest (strong inside emphasis, link containing emphasis). A flat Vec has no `to` order, so pile needs a replacement (§4).
- **`spans()` active order is innermost first.** `addActive` (RS:757-766) advances past entries while `(rank - r_i || to - to_i) > 0`. The list is therefore ordered by rank ascending, then `to` ascending, and a new range goes before existing ranges with an equal `to`. Tests at `test-rangeset.ts:281` (`two/one`) and `:337` (`a/x`) confirm it. Higher-precedence decorations (lower rank) get the inner DOM nodes.
- **One upstream test looks wrong.** `webtest-draw-decoration.ts:101-105` ("drops entirely deleted decorations") is named as a drop. A mark `d(1,2)` with `inclusiveStart` and `inclusiveEnd` has sides (-1, +1). Mapping it through a replace of 0..3 with 1 char gives from = `mapPos(1,-1)` = 0 and to = `mapPos(2,+1)` = 1. By my trace of `Chunk.map` (RS:133-160) that is `[0,1]`, which is kept. The test asserts no `<strong>`. I did not run it. [INFERENCE] Do not port it as-is. The pile test for "a replaced-away inclusive mark" should assert the traced result `[0,1]`, or be checked against a real run first.

## 1. Types

```rust
pub struct Entry<V> { from: usize, to: usize, value: V }   // block-relative byte offsets (D8: spans are block-relative)
pub struct IntervalSet<V: DecoValue> { entries: Vec<Entry<V>>, max_to: Vec<usize> } // max_to = prefix max of `to` (see §4)
pub trait DecoValue { fn start_side(&self)->i32; fn end_side(&self)->i32; fn map_mode(&self)->Track; fn is_point(&self)->bool; }
```

Sides and map mode are derived from the value enum. They are not stored (CM6 stores them as fields, DECO:174-185).

CM6 also has `RangeValue.eq` and `cmpVal` (RS:38-39: identical, or same constructor and `eq`). Pile derives `PartialEq` on the value enum, including the sides.

- **CM6 quirk not to copy:** `MarkDecoration.eq` (DECO:292-294) ignores sides. Pile's derived `PartialEq` includes them.
- **Widget identity:** `WidgetType.compare` (DECO:124-126) is same class and `eq`. `PointDecoration.eq` (DECO:343-348) is widgets-eq, same `block`, and equal sides. A pile widget enum with a derived `PartialEq` covers this. The table grid's `eq` is structural (D9), and that needs its own test.

## 2. Side bands (DECO:171-185)

All values are `i32`. The largest is ±6e8 + 10000, which fits.

| Const | Value | Meaning |
|---|---|---|
| NonIncEnd | -6e8 | end of a non-inclusive range |
| GapStart | -5e8 | block gap start (drop) |
| BlockBefore | -4e8 (+side) | block widget before |
| BlockIncStart | -3e8 | start of an inclusive block range |
| Line | -2e8 | line decoration |
| InlineBefore | -1e8 (+side) | inline widget with side <= 0 |
| InlineIncStart | -1 | start of an inclusive inline range |
| InlineIncEnd | +1 | end of an inclusive inline range |
| InlineAfter | +1e8 (+side) | inline widget with side > 0 |
| BlockIncEnd | 2e8 | end of an inclusive block range |
| BlockAfter | 3e8 (+side) | block widget after |
| GapEnd | 4e8 | block gap end (drop) |
| NonIncStart | 5e8 | start of a non-inclusive range |

How each kind sets its sides:

| Kind | startSide | endSide | point | mapMode | Constraint | Cite |
|---|---|---|---|---|---|---|
| mark | inc ? -1 : 5e8 | inc ? +1 : -6e8 | no | TrackDel (default) | `from < to` | DECO:285-288, 299 |
| line | -2e8 | -2e8 | yes | TrackBefore | `from == to` | DECO:307, 318, 323-324 |
| widget (inline) | clamp(side, ±10000) + (side > 0 ? 1e8 : -1e8) | same as start | yes | TrackDel | `from == to` | DECO:238-244, 333, 356 |
| widget (block, default) | clamp(side) + (side > 0 ? 3e8 : -4e8) | same as start | yes | TrackBefore if startSide <= 0, else TrackAfter | `from == to` | DECO:239-241, 333 |
| widget (block, `inlineOrder`) | uses inline bands | same | yes | as block | | DECO:239 |
| replace (inline) | (incStart ? -1 : 5e8) - 1 | (incEnd ? +1 : -6e8) + 1 | yes | TrackDel | not (`from > to`, or `from == to && start > 0 && end <= 0`) | DECO:253-257, 354-355 |
| replace (block) | (inc ? -3e8 : 5e8) - 1 | (inc ? 2e8 : -6e8) + 1 | yes | TrackBefore if startSide <= 0, else TrackAfter | same | DECO:253-257 |

`getInclusive` (DECO:364-371): `inclusiveStart ?? inclusive ?? block` for the start, and the same for the end. Replace defaults to non-inclusive inline and inclusive block. Mark defaults to non-inclusive.

### Ordering at one position (sort key `(from, startSide)`)

The order at a shared `from` is: block-before widgets, block-inclusive replace starts, line decorations, inline-before widgets (side <= 0), inclusive replace starts (-2), inclusive marks (-1), inline-after widgets (side > 0), block-after widgets, non-inclusive replace starts (5e8-1), non-inclusive mark starts (5e8).

The same numbers order ends against widgets at position `p`:

- A non-inclusive mark ending at `p` (end = -6e8+...) ends before an inline widget at `p` with side <= 0 (-1e8). The widget is outside the mark.
- An inclusive mark ending at `p` (end = +1) ends after a side <= 0 widget and before a side > 0 widget. It wraps a before-widget at its end and a after-widget at its start. Tests at `webtest-draw-decoration.ts:407` and `:413` check this.

Cursor tie-break (RS:631-633): `from`, `startSide`, `rank`, `to`, `endSide`. In a single-set pile this is `(from, start_side)` plus insertion order, then `to`, then `end_side`.

## 3. Builder (RS:457-535)

`add(from, to, value)` panics if `(from, start_side) < (last_from, last_start_side)`. Equal is allowed. The panic message contains "sorted" (test `:70`).

Pile adds these assertions on top of CM6:

| Assertion | Reason / source |
|---|---|
| `from <= to <= block_len` and both on char boundaries | I3 |
| Mark: `from < to` | DECO:299 |
| Widget: `from == to` | DECO:356 |
| Replace/Hide: `from <= to`; not (`from == to && start > 0 && end <= 0`) | DECO:354 |
| Inline Hide and Mark: `[from,to)` has no `\n` | D9 "no constructor for anything spanning a line break" |
| Widget side clamped to ±10000 | DECO:238 |

`RangeSet::of(ranges, sort)` is `lazySort` (RS:442-448) then `add` each. The sort is `a.from - b.from || a.startSide - b.startSide` and is stable. The sort only happens if an out-of-order pair is found.

## 4. Pile's structure: what to keep and what to drop

### Structure

Use one flat sorted `Vec<Entry>` per top block, positions relative to the block start.

- **Keep:** `RangeValue` sides and point, `Range`, the builder with its order assertion, `of(sort)`, `map`, `between`, `iter(from)`, `spans` (single set), size.
- **Drop:** `Chunk` and `ChunkSize`; layers and `nextLayer`; `update` (add/filter); `join`; `addChunk` and chunk reuse; `maxPoint` skipping and `minPointSize`; `HeapCursor` and multi-set `rank`; `goto`/`forward`; `compare` and `boundChange`; `RangeSet.eq`; `RangeComparator`.
- **Why `compare` and chunk reuse are unnecessary:** pile never diffs decoration sets. Blocks are rebuilt per reparse, keyed by `BlockId`. Use `Vec<Entry> ==` to ask "did this block's decorations change?". [INFERENCE]

### Why a flat Vec is enough

CM6's 250-entry chunks exist so a huge set can be updated incrementally and compared by identity. Both needs go away under D7:

- `TopBlock.spans` is already a flat per-block Vec. Decorations are about 1-2 entries per span (a mark plus marker hides).
- Positions are block-relative. A change outside a block touches no block data, which is better than CM6 shifting `chunkPos`.
- Only the changed blocks need a rebuild or a map.

| Operation | Flat Vec per block | CM6 chunks |
|---|---|---|
| build | O(n) (builder, with an optional stable sort) | O(n) |
| map through ChangeDesc | O(n) per touched block, plus O(log s) `map_pos` per endpoint on a cursor | O(touched chunks × 250) + O(chunks) |
| `between(from,to)` | O(log n + k) | O(chunks + log 250 + k) |
| `iter(from)` | O(log n), then O(1) per step | O(log) |
| `spans` | O(n log a), where a = active depth | same |

For a worst-case 100k-span paragraph, one map is about 100k `map_pos` pairs. [INFERENCE] That is sub-millisecond if `map_pos` walks the sections with a monotone cursor, not from the start each call. Add a cursor-based mapper, since CM6 calls `mapPos` from scratch for every endpoint. If a bench shows more than about 1 ms, chunking is the escalation, not the starting point.

### `between` without layers

Nested ranges break binary search on `to`. Store `max_to[i] = max(entries[0..=i].to)`, a prefix maximum built in the builder and kept on map.

- The first candidate is `partition_point(|m| m < from)` on `max_to`.
- The upper bound is `partition_point(|e| e.from <= to)`.
- Then filter `e.to >= from`.

[INFERENCE] The prefix-max is my substitute for CM6's layers, not something CM6 does.

CM6 `between` semantics (RS:128-131, 311-320), all inclusive:

- It returns every range with `to >= from_q && from <= to_q`, including ones that merely touch.
- A zero-length query hits a zero-length range at that position (test `:375`).
- CM6 guarantees no order. Pile's single set returns sorted order.
- A callback returning `false` stops the walk.

`iter(from)` visits ranges with `to >= from` in cursor order (RS:323, `findIndex(pos, -Far, end=true)`). The test at `:353` shows that `iter.from` can be < `from`.

### Merging parse marks and reveal hides

`InlineDecorations` comes from `(BlockDecorations, RevealInput)`. Produce a single set per block by merging two sorted sources into one builder, with a stable tie-break of parse first. That removes the need for multi-set `rank`. [INFERENCE]

Mapping is needed for the frozen reveal set (I5). It is tiny and can be absolute, or block-relative if the ChangeDesc is sliced to the block. [INFERENCE] Parse-derived sets are rebuilt after a reparse.

## 5. Mapping rules (RS:133-160, CH:120-141)

`mapPos(pos, assoc, mode)` is `map_pos_tracked`. The assoc for a side `s` is `Before` iff `s < 0`, and a side of 0 counts as `After` (CH:135, pile `change.rs:129-168`).

The Track table (CH:131-133, and pile `Track` in `change.rs:24`) applies only when `end_a >= pos`:

| Track | Returns None when |
|---|---|
| Simple (`None`) | never |
| Del | the section covers `pos` strictly inside (`pos_a < pos && end_a > pos`) |
| Before | `pos_a < pos`, i.e. the char before `pos` is deleted or replaced |
| After | `end_a > pos`, i.e. the char after `pos` is deleted or replaced |

### Per entry

| Case | Rule | Cite |
|---|---|---|
| `from == to` (point, or an already-collapsed range) | `nf = nt = map_pos_tracked(from, side(start), value.map_mode)`; None drops the entry. If `start != end` then `nt = map_pos(from, side(end))` (Simple), and `nt < nf` drops. | RS:137-144 |
| `from != to` | `nf = map_pos(from, side(start))`; `nt = map_pos(to, side(end))` (both Simple, never tracked). Drop if `nf > nt`, or `nf == nt && start > 0 && end <= 0`. | RS:146-148 |
| final check (both cases) | Drop if `(nt - nf) == 0 && end < start`. This also covers `nt < nf`. | RS:150 |
| point | Keeps `max_point`; no pile equivalent is needed. | RS:152 |

Consequence: a collapsed range survives iff `end_side >= start_side`.

- Inclusive mark (-1, +1): survives collapsed.
- Non-inclusive mark (5e8, -6e8): dropped when collapsed.
- Inclusive start with a non-inclusive end, or the reverse: dropped when collapsed.

### Behaviour by kind

| Kind | Inserting exactly at `from` | Inserting exactly at `to` | Deleted across it |
|---|---|---|---|
| mark, non-inclusive | insert goes before the mark (start side After, so the mark moves right) | insert goes after the mark (end side Before) | shrinks; dropped if it collapses |
| mark, inclusive | insert inside (start Before) | insert inside (end After) | shrinks; survives collapsed |
| inline widget side <= 0 | stays before the insert | n/a | TrackDel: dropped only if a deletion strictly spans it |
| inline widget side > 0 | moves after the insert | | same |
| line decoration | | | TrackBefore: dropped if the preceding newline is deleted (tests `:683`, `:695`) |
| block widget before / after | | | TrackBefore / TrackAfter |
| replace (hide) | as mark by inclusiveness | | as mark |

### Pile's choices

- Hide is inline and non-inclusive by default (sides 5e8-1 and -6e8+1). A hide is dropped when its content is deleted or collapsed.
- Pile needs only these kinds: Mark, Hide, inline Widget (side), and block-level entries (widget before/after, line style) in BlockDecorations.
- BlockDecorations is built from the parse only. Giving it a `map` is optional, but the builder and sides are shared.
- Mapping never pauses (I5). It is a pure function of the `ChangeDesc`.

## 6. Queries: `spans` (RS:297-308, SpanCursor 708-833)

`spans(from, to, iterator)` calls `span(from, to, active, openStart)` for every stretch not covered by a point, and `point(from, to, value, active, openStart, index)` for each point.

- **Active list:** ordered innermost first, as in the §0 correction (rank, then `to` ascending). With a single set, rank is always 0, so the order is `to` ascending, newer first on ties.
- **Zero-length spans** are not emitted (`curTo > pos`).
- **Points:**
  - A non-empty point shadows everything inside it. Covered ranges are not reported through `span`.
  - A non-empty point that ends exactly where the previous point ended is skipped (RS:788-790, test `:328`).
  - `active` for a point (`activeForPoint`) holds the ranges that continue past the point's end (`activeTo > to`, or equal with `endSide >= point.endSide`), outer-to-inner reversed.
  - Zero-length points at one position are all reported (test `:309`).
- **`openStart`:** counts, from the end of `active`, the entries that started before the span's `from`. For a point, it is `active.length + 1` if the point started before the iterated range, `active.length` if `startSide < 0`, and otherwise `min(active.length, openRanges)`. `openEnd(to)` counts the entries whose `activeTo > to`.
- **Return value:** the open count at the end of the iteration.

Worked example for pile: `**bold**` at 0..8 has Mark(0..8), Hide(0..2) and Hide(6..8). `spans(0,8)` gives `point(0,2)`, `span(2,6, [strong])`, `point(6,8)`, and the strong mark is open at both ends. That is exactly the "properly resyncs active ranges after points" shape (test `:314`).

## 7. Tests to port

Upstream helper quirks to carry over (`state/test/test-rangeset.ts:5-58`):

- `Value` defaults to `startSide = spec.startSide || 1` and `endSide = spec.endSide || (empty ? 1 : -1)`.
- A zero-length value is a point.
- `eq` compares `name`.
- `changeSet([from,to,len])` builds `ChangeSet.of` edits (an insert of `len` x's, plus a delete if `from < to`) on a 5100-long doc.
- Pile's `ChangeDesc::from_sections` or `ChangeSet::of` (`change.rs:251`) can build these. The "drops point ranges" test relies on `ChangeSet.of` normalising an insert and a delete at the same position into one replace section.

### Port (state/test/test-rangeset.ts)

| Line | Name | Checks |
|---|---|---|
| 70 | complains about misordered ranges | `[(8,9),(7,10)]` and `[(1,1,start 1),(1,1,start -1)]` panic with "sorted". Pile adds: equal keys do NOT panic, and `from > to`, empty mark, non-empty widget and line-break-spanning hide do. |
| 135 | can map through changes | points `1,4,10` through `[0,0,1],[2,3,0],[8,8,20]` give `2,4,30` |
| 138 | takes inclusivity into account | `(1,2)` with sides -1/+1 through inserts of 2 at 1 and at 2 gives `[1,6]` |
| 141 | uses side to determine mapping of points | points at 1 with side -1 and +1, insert 2 at 1, gives `1,3` |
| 144 | defaults to exclusive on both sides | `(1,2)` through inserts at 1 and 4 gives `[3,4]` |
| 147 | drops point ranges | `(1,2)` through a replace of 1..2 gives `[]` (collapsed, start > 0, end <= 0) |
| 150 | drops ranges in deleted regions | `(1,2)` and point 3 through delete 0..4 give `[]` |
| 153 | shrinks ranges | `(2,4),(2,8),(6,8)` through delete 3..7 give `[2,3],[2,4],[3,4]` |
| 156 | leaves point ranges on change boundaries | points 2 and 4 through a replace of 2..4 with 6 chars give `2,8` |
| 281 | separates the range in covering spans | active `two/one` order (inner first) |
| 286 | can retrieve a limited range | a sub-range query reports only the covering spans |
| 309 | doesn't get confused by same-place points | three points at 1: `1 [a] [b] [c] 1` |
| 314 | properly resyncs active ranges after points | `1=r1 2=r2/r1 9=[p] 8=r4/r1` |
| 319 | doesn't split spans on ignored ranges | only if pile implements `minPointSize`; otherwise drop |
| 328 | omits points that are covered by the previous point | one point, not two |
| 337 | puts smaller spans inside bigger ones with the same rank | `1=a/x 1=b/x 1=c/x` |
| 343 | iterates over ranges | `iter()` yields everything in order |
| 353 | can iterate over a subset | `iter(1000)` starts at ranges with `to >= 1000` |
| 363 | between: iterates over ranges | the inclusive-touch window; 103 hits |
| 375 | between: returns ranges in a zero-length set | `[0,0]` found by `between(0,0)` |

Replace the `set0()` 5000-range fixtures (`:53-58`, `:62-68`) with blocks of about 5000 entries to check ordering and `between` counts. Do not assert chunk counts.

### Drop

| Lines | Reason |
|---|---|
| 62 | asserts chunk and layer structure |
| 76-122 | `update` (add, filter) is not in pile |
| 159 | asserts chunk count |
| 177-262 | `RangeSet.compare` is not in pile |
| 296, 302 | multi-set spans; keep only if you keep two sets |

### Decoration tests (view/test)

All of these are DOM-level (`webtest-*`), and most check rendering. Port only the ordering and mapping assertions as pure set tests.

| File:line | Check | Port as |
|---|---|---|
| `webtest-draw-decoration.ts:407` | an inclusive mark ending at `p` includes a side -1 widget at `p` | order test: start -1 / end +1 vs widget -1e8 |
| `:413` | an inclusive mark starting at `p` includes a side +1 widget at `p` | same |
| `:331` | widgets at one position order by side (-1, 0, 10) | sort-order test |
| `:419` | a non-inclusive replace is wrapped by a mark starting at the same offset | sort-order test |
| `:355` | widgets keep their place beside edits regardless of side | map test, the side/assoc rule |
| `:683`, `:689`, `:695` | line decoration through join, split and insert | map test for TrackBefore |
| `:101` | "drops entirely deleted decorations" | do NOT port as stated; see §0 |
| `:107`, `:150` | adjacent equal marks stay separate through a delete | map test: ranges are not merged |
| `:210` | random decorations and changes | pile's own proptest: map(set) vs rebuild from mapped endpoints |
| `:553-640` (replaced) | replace ranges across edits | Hide map and shrink tests |
| `:730-833` (block widgets) | block widget before/after/range order and replacements | BlockDecorations ordering only |
| `test-heightmap.ts:75-111` | block widget order at one position: `block(0)-block(0)-line(3)-block(0)`; empty line with before, range and after widgets | block-side-band ordering test |

`test-heightmap.ts` is otherwise about height math (not relevant). The remaining `Decoration.` hits in `webtest-bidi.ts`, `webtest-composition.ts`, `webtest-coords.ts`, `webtest-domchange.ts` and `webtest-draw.ts` are fixtures for DOM and coordinate behaviour, with no ordering or mapping assertions worth porting.

### Pile-original tests to add

- Every row of the §2 side table: its `start_side` and `end_side`, and the §5 collapse rule for each kind.
- The builder panics for each §3 assertion.
- The prefix-max `between` against a brute-force filter, on nested ranges.
- `spans` over `**bold**` with hides (§6).
- Frozen-reveal mapping through random ChangeSets (I5).
- Differential: `map` equals "map each endpoint independently, then apply the collapse rule", on random sets and changes.