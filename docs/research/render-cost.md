# What a frame costs, and how much of it repeats the last one

Research, 2026-10-31. Measured on the frame bench (`crates/pile/benches/frame.rs`, 25 KB page, 900×820 window) with
retired instructions: per-thread counters (`thread_selfcounts`) at every draw phase and window area through a
temporary patch of gpui-pre 0.3.9, pile and pile-editor (removed), scene fingerprints to tell repeated output from
changed output, a Time Profiler sampling profile of the `profiling` build, and whole-process counts
(`/usr/bin/time -l`) of separate experiment binaries, 6 alternating runs each, load under 6. The experiments were
reverted; E3, E1, the sidebar's flush work and E4 then shipped, with a permanent one-draw-per-key bench section (§7).
`[INFERENCE]` marks what wasn't measured.

## 0. Summary

- **One keystroke frame costs 3.4 M instructions; about 78 % of it redraws what the last frame already showed.** The
  edited line, its shaping and the caret are about 0.75 M. The title bar alone is 1.29 M (38 %), the unchanged lines'
  glyphs 0.71 M.
- **The title bar is the biggest repeat.** Its week strip sits inside the title's `.truncate()`, so every label is
  measured with an ellipsis, which turns off the text element's measure cache: 108 measure calls a frame, each
  shaping twice (cache hits), plus 31 of the window's 40 taffy nodes. A cached title bar saves 35 % of a keystroke
  frame and 19 % of the direct-mode bench; dropping the ellipsis alone saves 7 %.
- **41 % of keystrokes draw a second, identical frame**: a list or quote block is sent to the code highlighter (it
  could hold a fenced block); the empty result lands and relays out and redraws the whole window. 1.18 M per
  keystroke on average. A 10-line fix saves 11.4 % of the direct-mode bench (§4, E3).
- **An open sidebar triples the cost of typing**: +2.8 M in every frame (outline of 30 headings) or +5 M (60 files),
  and `update_sidebar` re-lists the folder, re-parses every heading and notifies on every edit-log flush, which draws
  another full frame per keystroke (7.5 M). Caching the sidebar view saves 21–30 % of that bench.
- **The bench measures three draws per keystroke, not one.** gpui-kit's `input`/`press` draw before and after the
  key, the bench draws again, and `render_frame` calls `refresh()`, which no cached view survives. Half of its
  12.3 B instructions are the unmeasured `left` presses that walk the caret into a link in the peek rounds.
- Shaping is not the problem: one line misses the cache per keystroke (the edited one, ~0.19 M) and none while
  scrolling. pile-editor already keeps unit layouts by content; the cost is re-emitting every glyph every frame.

## 1. Method

| What | How |
|---|---|
| Instructions by phase × area | A copy of gpui-pre 0.3.9 patched in through `[patch.crates-io]` (removed): a thread-local counter charged at each switch between phases (`outside` = input and effects, `pre`, `render` = `Render::render`, `request_layout`, `taffy` = `compute_layout` without measuring, `measure` = taffy's text measure closures, `prepaint`, `paint`, `post` = frame finish, `shape` = line-cache misses into CoreText) and areas (a layout-free wrapper element in `Pad::render`; deferred draws keep the area they were deferred in; measure closures the area they were made in). Each counter read costs ~1,600 instructions; every span is corrected by it. |
| Repeated vs changed | Every primitive the scene takes is hashed per area (order zeroed) and, in the editor's text pass, per block, absolute and relative to the block's top: an area whose hash equals the last draw's repeated its work; a block is *identical*, *moved* (same pixels, other y) or *changed*. |
| Production-like frames | `PILE_BENCH_DIRECT=1` (temporary): keys sent with `dispatch_keystroke` as the platform delivers them, no `render_frame`; the app's own effect flush draws once when dirty, as the display link would. Now the bench's `direct` section (§7). |
| Profile | `cargo build --profile profiling` (line tables; the profile exists already), 8 recordings of the direct-mode bench with `xctrace` Time Profiler (`DEVELOPER_DIR=/Applications/Xcode.app/...`), 4,837 main-thread samples; 4 recordings of the stock bench. |
| Experiments | Separate release bench binaries in one folder, alternated 6 times, whole-process instructions; spread ≤ 0.5 % for every binary. |

## 2. Where a frame goes

### 2.1 One keystroke frame (direct mode: one draw), k instructions, average over the 248-key session

| Phase \ area | root (Pad, window) | title bar | page chrome | editor layout | editor text | **sum** |
|---|---:|---:|---:|---:|---:|---:|
| input + effects (outside draw) | 344 | | | | | **344** |
| render (build elements) | 72 | 106 | 2 | | | **180** |
| request_layout | 17 | 119 | 13 | | | **149** |
| taffy (31 of 40 nodes are the title bar's) | 546 | | | | | **546** |
| measure (text in taffy) | | 282 | | | | **282** |
| prepaint | 15 | 52 | 27 | 236 | | **330** |
| paint | 31 | 135 | 72 | | 804 | **1,042** |
| post (frame finish, swap) | 314 | | | | | **314** |
| shape (CoreText, cache misses) | | | | 193 | | **193** |
| **sum** | 1,343 | 693 | 113 | 430 | 804 | **3,383** |

Sidebar and overlays: 0 here (closed). The title bar's full cost including its share of taffy and frame finish,
from replacing it with an empty box of its height: **1,289 k (38 %)**. Per frame: 767 glyphs in the editor, 47 in
the title bar; 830 primitives.

### 2.2 Other frames (k instructions, direct mode)

| Frame | Total | Title bar (with its taffy share) | Editor text paint | Editor layout + shaping | Input/outside | Note |
|---|---:|---:|---:|---:|---:|---|
| Keystroke | 3,383 | 1,289 | 804 | 430 | 344 | |
| Wheel scroll (1 MB page, 40 px) | 3,590 | 1,206 | 1,049 | 93 | 585 | no shaping misses; 14 of 16 blocks moved, 2 new |
| Keystroke, note preview open | 4,170 | ~1,260 | 876 | 980 | 372 | card itself 82 k; the link line reshaped (729 k) |
| Keystroke, preview closed | 3,594 | ~1,260 | 850 | 562 | 369 | |
| Keystroke, sidebar on Outline (30 headings) | 6,222 | ~1,290 | 618 | 461 | 396 | sidebar 2,020 + taffy +670 + finish +240 |
| Keystroke, sidebar on Files (60 notes) | 8,435 | | | | | sidebar 3,636 |
| Highlight landing redraw (41 % of keys) | 2,890 per draw, 1,184 per key | | | | | identical output in every area |
| With the sidebar open, after each key | 7,480 per key | | | | 2,174 | `update_sidebar`: re-list, re-parse headings, notify → a full extra draw |

### 2.3 By work type (sampling profile, direct-mode bench, % of main-thread time)

| Work | % | What dominates |
|---|---:|---|
| Editor glyph painting (`paint_text` → `paint_line` → `paint_glyph`) | 25.4 | per glyph: `Scene::insert_primitive` (Vec push, the primitive kept twice: typed vec and `paint_operations`, `BoundsTree` insert), atlas `get_or_insert_with` (lock + hash of `RenderGlyphParams`), `raster_bounds` lookup, colour dilation |
| taffy compute | 11.7 | flex intrinsic sizing over the title bar's columns |
| taffy measure (text) | 8.8 | ellipsis path: `shape_text` twice per call; `TextSystem::line_wrapper` moves a large `LineWrapper` out of and back into its pool on every call |
| Frame finish | 9.1 | stable sort of ~800 `MonochromeSprite`s (~100 B each) by (order, tile) |
| Other paint | 6.5 | title bar, page chrome |
| Element building (render) | 5.4 | `Pad::render`, title bar |
| request_layout / other prepaint / editor layout | 4.1 / 3.1 / 2.5 | |
| Outside draw (input, effects, background tasks) | 21.7 | |

Leaf time in draw: `memmove` 9.9 % (sprite sort, line-wrapper pool), malloc/free 7.8 %, taffy 7.8 %, glyph atlas 3.7 %,
CoreText 0.8 %. The two methods agree: paint and layout of unchanged things, not shaping.

### 2.4 Text shaping and caches, per keystroke frame

| | Title bar | Editor |
|---|---|---|
| measure calls | 108 | 0 (the editor is one fixed node) |
| line-cache hits (this frame / last frame) | 91 / 11 (wrapped lines) | — |
| line-cache misses | 0 | 0.95 (the edited line: 193 k in CoreText) |
| blocks laid out | — | 14 revalidated through `LayoutCache::layout` (117 k), 1 reshaped (257 k), 3 straight from `laid` |

pile-editor does cache line layouts: `LayoutCache` keeps shaped units by content (`UnitKey`) and block layouts by
id, so an unchanged line is never reshaped and a scroll shapes almost nothing (0.03 units a frame). `laid` is cleared
on every transaction, which costs the 14 revalidations (3 % of the frame). GPUI's own line cache only lasts two
frames; the title bar's text hits it every frame but pays for the lookups, `SharedString` building and wrapper
churn 108 times.

## 3. Necessary or repeated (keystroke frame, direct mode)

| Work | k instr | Output | Class |
|---|---:|---|---|
| Input handling, transaction, Pad's edit bookkeeping | 344 | the edit | necessary |
| Laying out and shaping the edited block | 257 | changed line | necessary |
| Painting the changed and moved blocks (1.09 + 0.33 of 12.2 blocks) | 93 | changed | necessary |
| Other editor prepare (viewport, autoscroll) | ~120 | — | per-frame bookkeeping |
| Title bar: render, layout, taffy share, measure, paint, finish share | 1,289 | identical every frame | **repeated** |
| Painting the 10.8 identical blocks (88 % of block paint) | 711 | identical | **repeated** |
| Revalidating 14 unchanged blocks after `laid.clear()` | 117 | identical | **repeated** |
| Page chrome (column div, fade gradient, footer) | 113 | identical | **repeated** |
| Pad's own render/layout/paint, the page's taffy | ~200 | identical | **repeated** |
| Frame finish beyond the title bar (sorting mostly identical sprites) | ~230 | — | mostly repeated `[INFERENCE: proportional to primitives]` |
| **Repeated share** | **≈ 2.65 M of 3.38 M** | | **≈ 78 %** |

Adding the identical redraw after highlight landings (1.18 M per key on average), **≈ 3.8 M of 4.6 M per keystroke
(84 %) produces nothing new**. While scrolling the same split is: title bar 1.2 M repeated; the editor's blocks all
*moved* (same glyphs at another y), which GPUI can only repaint.

## 4. Experiments

Whole-process instructions, release builds, 6 alternating runs, median; per-frame deltas from the instrumented build.

| # | Change (reverted) | Stock bench (12.289 B) | Direct mode (9.836 B) | Per keystroke frame | Behaviour |
|---|---|---:|---:|---:|---|
| E1 | Week strip without the ellipsis (`windows::titlebar` keeps `overflow_hidden` + `nowrap`, drops `text_ellipsis` when the title is the strip) | **−6.68 %** | **−6.39 %** | −7.0 % (measure 282 k → 51 k) | same primitives; the strip only shows when it fits. Differs only if a proportional font made it overflow: clipped instead of ellipsized |
| E2 | Title bar as its own entity, `.cached(flex_none, w_full, h(titlebar))`, rendering `Pad::titlebar` | **−8.66 %** (even with `refresh()`: a definite-size subtree lays out alone) | **−18.92 %** | **−34.6 %** (3.38 M → 2.22 M); upper bound by removing it: −38 % | same primitives replayed. Needs invalidation wiring before it can ship (below) |
| E3 | `Highlights::landed` reports a change only if the result shows something new; otherwise the queued blocks are sent at once instead of waiting for the frame | **−9.91 %** | **−11.42 %** | removes the 0.41 extra draws per key | identical: no classes before, none after |
| E4 | Sidebar `.cached(w(sidebar), h_full)` | — | Outline open: **−21.15 %** (19.411 → 15.306 B); Files open: **−29.53 %** (25.966 → 18.300 B) | Outline 6.22 → 3.92 M; Files 8.44 → 4.15 M | the sidebar notifies itself on every change; still re-renders on each `update_sidebar` |

Not run, with reasons: caching the editor view (it is notified by every keystroke and every scroll, so it never
hits); skipping identical blocks' paint (GPUI rebuilds the scene every frame and can reuse paint only per cached
view, so a block-level skip needs a block per entity or a GPUI change); keeping `laid` across transactions (worth
at most 117 k, 3 %).

E2's invalidation, for shipping: notify the title bar's entity from what it shows (`shown`, back/forward stacks,
the week and its notes, the fades, which already ask for frames, `save_state`'s indicator, "Today →" and its clock,
private mode, window activation), or keep a key of those in `Pad::render` and notify when it changes. Its listeners
already go to `Pad`. Without it the title bar shows stale state; with it, typing never re-renders the title bar.

E3 as a patch (10 lines in `crates/pile-editor/src/highlight.rs`):

```rust
fn landed(&mut self, generation: u64, id: BlockId, key: BlockKey, spans: Spans) -> bool {
    if generation != self.generation { return false; }
    self.in_flight.remove(&id);
    self.clock += 1;
    // No code where none shows: the block looks as it does.
    let shows = !spans.is_empty() || self.blocks.get(&id).is_some_and(|s| !s.spans.is_empty());
    self.results.insert(key, (spans.into(), self.clock));
    self.trim();
    shows
}
// in request_highlights' task:
if ed.highlights.landed(generation, id, key, spans) { ed.view.laid.clear(); cx.notify(); }
else { ed.request_highlights(cx); } // what waited for this block goes now, as the skipped frame would have sent it
```

Its test belongs in `highlight/tests.rs` `flows`: type into `- one\n- two\n`, count the editor's notifications with
`cx.observe` from after the keystroke's frame until `settle`, expect none while the fake highlighter was called. The
unit helper `land()` asserts every landing returns true and would need to assert on `in_flight` instead.

## 5. Recommendations, ranked by saving against risk

| # | Change | Saving | Risk |
|---|---|---|---|
| 1 | E3: don't relayout/redraw when a highlight result shows nothing new (**shipped**, §7) | −11 % direct bench; an identical frame on 41 % of keys in lists and quotes | low: local to `highlight.rs`, one test |
| 2 | E1: no ellipsis on the week strip (**shipped**, §7) | −7 % of every frame with the strip | low; touches `windows::titlebar`'s signature (3 callers) |
| 3 | E2: cache the title bar view, with notify wiring | −35 % of a keystroke frame, −32 % of a scroll frame | medium: every input the bar shows must notify it |
| 4 | Sidebar: `update_sidebar` notifies only on change, lists folders on disk events not every flush, parses headings only for the Outline view and incrementally; then E4 (**shipped**, §7: folders by modification time, there being no disk events; headings only for the Outline, not incrementally) | −5 M per keystroke with the sidebar open (an extra frame and 2.2 M of listing/parsing), −21–30 % with E4 | medium |
| 5 | Bench: a direct-dispatch mode (one draw per key, no `refresh()`) next to today's (**shipped**, §7), and the peek rounds' caret walk with `direct` keys or a click (not done: the stock sections stay as they were) | makes cached views measurable; the stock total is half unmeasured harness work | none for the app |
| 6 | Upstream to gpui-pre: the text measure cache keyed by truncate width too; `LineWrapper` pool by index not by move; `Scene` keeping each primitive once (`paint_operations` holds a second copy); sort keys instead of 100-byte sprites in `Scene::finish` | ~5–15 % of every frame `[INFERENCE from the profile shares]` | needs a vendored gpui-pre or upstream |
| 7 | Editor: keep `laid` for blocks a transaction didn't touch | ≤ 3 % | medium (indices shift) |

## 6. Binary size

The installed build (`target-install/release/pile`, HEAD) is 22,523,792 bytes = **21.48 MiB**; `scripts/bench.sh`
measures a build with `--features profiler`, so its figure includes the profiler (~0.1 MiB `[INFERENCE]`).

| Segment / section | Bytes |
|---|---:|
| `__TEXT` | 21,331,968 |
| `__text` (code) | 15,896,576 |
| `__const` | 2,935,264 |
| `__eh_frame` | 1,420,432 |
| `__gcc_except_tab` | 636,708 |
| `__unwind_info` | 237,120 |
| `__cstring` | 176,131 |
| `__DATA_CONST` | 737,280 |

`cargo bloat --profile profiling --crates` (installed under `~/.cache/cargo-bloat`; `.text` 15.2 MiB, crate guesses
approximate under fat LTO): std 2.4 MiB, gpui 1.6, pile 1.3, pile_markdown 0.70, image 0.56, pile_editor 0.54,
pile_sync 0.38, pile_core 0.36, regex_automata 0.35, ratex_parser 0.34, usvg 0.34, zune_jpeg 0.33, gpui_base 0.30,
image_webp 0.29, exr 0.24, rustybuzz 0.24, gpui_macos 0.22, taffy 0.21, serde_json 0.20, serde_core 0.20,
ratex_layout 0.15, regex_syntax 0.15, tiff 0.14, tiny_skia 0.14, jiff 0.14, ureq 0.12, pile_vim 0.12,
pulldown_cmark 0.11. By symbol: image decoders 1.07 MiB (EXR 0.29, TIFF 0.22 of it; encoders only 0.07), the regex
engines 0.80 MiB, RaTeX 0.64, usvg/resvg 0.45, ureq 0.16.

What the last batch (ba63e33) put in, by symbol (inlining blurs these; the previous commit wasn't rebuilt, so the
rest of the +1.4 MiB is unattributed, part of it the unwind tables and constants that grow with the code):

| Added | `.text` |
|---|---:|
| `pile check` (`pile::check`) | 227 KiB |
| Sharing (`pile::share` 89, `pile_share` 81, `share_sheet` 56) | 226 KiB |
| `pile_sync::cloudflare` (bucket and Worker deploy API) | 110 KiB |
| Settings with the server panel (`settings_page`, panel inlined into it) | 447 KiB in all |
| `sha2` (for `pile check`) | 23 KiB |
| Swipes | 7 KiB |

No Worker code is compiled into the app: the wasm bundle ships beside it (`pile-server.bundle`, 1.37 MB) and
`pile-server-native` is a dev-dependency only.

Reductions, not made, savings from symbol sizes (`.text` plus about 13 % in unwind tables `[INFERENCE]`):

| Reduction | Saving |
|---|---:|
| Drop TIFF and EXR decoding: pile lists `tiff`; EXR comes in through another crate's `image` features `[INFERENCE: find with cargo tree -e features -i image]` | ~0.5 MiB |
| `pile check` and other terminal-only commands (`sync server …`, snapshots) into a separate CLI binary or a cargo feature | ~0.3 MiB (check + sha2 alone) |
| One regex engine: `regex` + `regex_lite` + `fancy_regex` (syntect) + `ignore`/`globset` | part of 0.8 MiB `[INFERENCE]` |
| `opt-level = "s"` for cold crates (image codecs, RaTeX, usvg, syntect) through `[profile.release.package.*]` | 20–30 % of ~2.5 MiB `[INFERENCE, not built]` |
| Worker deploy and Cloudflare API behind a feature (Mac-only Settings path) | ~0.1–0.2 MiB |
| `panic = "abort"` | ~2 MiB of unwind tables, but pile-markdown's `catch_unwind` (D23) needs unwinding: not recommended |
| Measure the budget on the shipped build, not `--features profiler` | ~0.1 MiB of the reported figure `[INFERENCE]` |

## 7. Shipped (2026-10-31)

In this order, each measured against the build before it: release bench binaries in one folder, 6 alternating runs,
load under 6 (it stayed 2–4). *Stock* is the stock section's whole-process instructions; the direct columns are the
new section's instructions per key (all a key costs until the next: its frame, the edit log, highlight results, the
sidebar), medians; spread ≤ 0.6 % everywhere.

| Step | Stock bench | Direct, sidebar closed | Direct, Outline open | Direct, Files open |
|---|---:|---:|---:|---:|
| HEAD + the bench section | 12.320 B | 4.44 M | 13.71 M | 17.30 M |
| E3: no frame for a highlight result that shows nothing new | 11.102 B, **−9.89 %** | 3.38 M, **−23.9 %** | 11.62 M, −15.3 % | 14.47 M, −16.3 % |
| E1: the week strip without the ellipsis | 10.369 B, **−6.62 %** | 3.16 M, **−6.5 %** | 11.25 M, −3.2 % | 14.11 M, −2.6 % |
| Sidebar: listing, outline and redraws only on change | 10.381 B, +0.01 % (noise) | 3.16 M, +0.2 % (noise) | 8.23 M, **−26.9 %** | 9.13 M, **−35.3 %** |
| E4: the sidebar a cached view | 10.390 B, +0.07 % (noise) | 3.15 M, 0 % | 6.07 M, **−26.3 %** | 5.27 M, **−42.3 %** |
| **All four** | **−15.7 %** | **−29 %** | **−55.7 %** | **−69.6 %** |

Time to a key's frame (direct p50): 0.19 → 0.18 ms closed, 0.34 → 0.21 ms with the Outline open, 0.44 → 0.21 ms
with Files open; stock keystroke p50 0.49 → 0.45 ms, scroll p50 0.215 → 0.20 ms. The stock bench can't show E4
(`render_frame` refreshes, which no cached view survives) nor the sidebar's flushes (it never opens the sidebar).

- **The bench** (`crates/pile/benches/frame.rs`, section `direct`; `cargo bench -p pile --bench frame -- direct`
  runs it alone, `-- stock` the old one): the stock session sent as the platform sends keys (key down, its text
  through the input handler, key up), no `render_frame`: the effect flush draws when something changed. Three runs:
  sidebar closed (the stock page, 900 wide) and open on Outline and on Files (1140 wide, so the page column and
  where `up` goes stay the same; a heading every six paragraphs, 32, and 60 notes in the folder). It reports p50/p99
  time to the key's frame and instructions per key (`proc_pid_rusage`, whole process) against new budgets in
  `bench/budgets.json` (instructions about 10 % over today's, time about twice), so `scripts/bench.sh` prints them
  with the rest.
- **E3** as §4 has it: `Highlights::landed` returns whether the block may look different (classes come, or it shows
  some); otherwise the task sends what waited for that block at once. Tests: `a_keystroke_in_a_list_or_quote_without_code_draws_one_frame`
  (two notifications before, one after) and `a_result_changes_the_block_only_if_it_or_the_block_has_classes`; `land()`
  asserts each result was taken.
- **E1**: `windows::titlebar` takes a `Title`: `Text` (from `&str`/`SharedString`, so Settings and Shortcuts are
  unchanged) keeps `truncate()`; `Fitted`, the week, is clipped (`overflow_hidden` + `whitespace_nowrap`) without the
  ellipsis. The strip only shows when it fits (`render_week`), so nothing is ever clipped; `back_forward`
  (560–900 wide, the strip 10 pt clear of forward) and `week_strip` (labels on the buttons' line) pass unchanged.
- **Sidebar**: on a flush `update_sidebar` passes the body as a rope slice (no copy). `Sidebar::set_current` lists a
  folder again only if its modification time changed since it was read (a time under 2 s old isn't trusted, for
  FAT's granularity; a new document, not an edit, lists everything as before); reads the headings only while the
  Outline shows (the tab reads them when chosen); and notifies only if a row, the current file, a selection, or the
  selected row being out of view (so it scrolls back right after the flush, as before) changed. Heading offsets
  update silently: they aren't shown. Tests in `tests/sidebar.rs`: the outline follows typed headings and jumps to
  a moved one; the page's file appears after its first save and a file made or removed elsewhere appears or goes
  (in frames drawn, not just rows); no redraw while writing changes no row, in either view; the page's row comes
  back into view after scrolling away.
- **E4**: `Pad::render` puts the sidebar in as `.cached(w(sidebar), h_full)`. Invalidation was simple once the
  sidebar notifies on every change it shows: everything it draws is its own state, and the rest refreshes the
  window (focus, private mode, style), or notifies the view itself (its scroll and scrollbar). Its one deferred
  effect, `scroll_to_item`, is covered by the out-of-view notify above.
  Since the sidebar slides out and back (2026-10-31, `pad/reveal.rs`), it's drawn afresh each frame of a slide
  (its bounds change, and GPUI keys a cached view on its bounds and content mask), ~10 frames for 200 ms; at rest
  it's the same `.cached` element as before, and nothing asks for frames. The direct section opens it already out
  (`Pad::settle_sidebar`, as a window restoring it does), so its numbers are typing beside it at rest.
- **E2** (shipped later the same day, with the title bar's icons): the title bar is its own view
  (`pad/titlebar.rs`), drawn from `Pad::render_titlebar` inside it. Rather than notifying it from each place
  that changes what it shows, `Pad::render` compares a cheap record of all of it (`Shows`: the page, a thread's
  page, the week strip's listing generation, fade, unlisted-page dot and midnight, back/forward emptiness, the
  buttons' fades, the sidebar, the shared dot, a failed save or backup, Vim's line, "Today →", touch mode, the
  appearance; nothing copied unless it changed) and puts the bar in uncached for the one frame something
  changed, `.cached` otherwise. A notify issued during the draw would land a frame late, which is why it isn't
  notified from `render`. Its fades notify it through `request_animation_frame` from inside the view. Tests in
  `tests/titlebar.rs`: each input redraws it and shows, and typing on a day page or a note never draws it.
  The direct section on this tree (not an A/B; the machine shared with other builds): 2.24 M instructions a key
  closed, 5.18 M with the Outline, 4.40 M with Files (against 3.15 / 6.07 / 5.27 M in the table above, from an
  older tree).
  Share on day pages (2026-10-31) measured against the tree before it, per piece of the change (main-thread
  instructions, 12 processes × 4 rounds of the direct section): the button costs each window once, +0.65 M on its first
  frame (its glyph rasterized into that window's atlas), and ~4.5 k a key after (+3.4 M over the 750 keys, 0.1–0.2 %):
  the bar is still drawn once a session, but GPUI replays every element of a cached view each frame (its hitbox,
  listeners, element state and sprite), so a new button costs that much while typing whatever caches it. The sidebar's
  slide (+0.6 M over 750 keys) and the bar's drag and double-click handling (−0.8 M) are within the noise; the share
  popover's keys, the popover itself and the first-sync changes, nothing. In the stock section, which draws the whole
  window three times a key, the button was ~38 k a draw (+105 M). With the buttons' glyphs centred by padding rather
  than a flex box, and back and forward placed rather than flowed (`pad/nav.rs`), every whole title bar draw costs
  about half of that less, so stock is +0.54 % rather than +1.03 %; typing never draws the whole bar.

What's left with the sidebar open (6.07 M Outline, 5.27 M Files, against 3.15 M closed) `[INFERENCE, not split]`:
reading the headings with pulldown-cmark on each flush (Outline), `thread_items`, and the wider window's title bar and
page.
