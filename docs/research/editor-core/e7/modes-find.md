# E7: focus mode, typewriter mode, and find and replace through hidden markers

Research for PLAN-editor E7 items 1 and 2: focus and typewriter modes (D25; private mode is built) and find and
replace (D18, E7). It reads the plan (D9–D12, D18, D25, D26, E7), Typora's source, CodeMirror 6, Zed, Obsidian and
its typewriter plugin, iA Writer, Ulysses and Bear, then judges each option and recommends one. Read-only: nothing in
the repo changed except this note. Reasoning that wasn't read or measured is marked [INFERENCE].

Path roots and sources:

- `ED` = `crates/pile-editor/src`, `PM` = `crates/pile-markdown/src`, `P` = `crates/pile/src` (line numbers as of
  2026-10-24; the E7 caret change was editing `ED/element.rs` and `ED/editor.rs` at the time, so those may have moved).
- `GP` = `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-pre-0.3.9/src`; `GM` = `vendor/gpui-pre-macos/src`.
- `T` = Typora 1.14.10's `frame.js` prettified again on 2026-10-24 to `/tmp/typora-lab/frame.pretty.js`
  (`npx prettier@3 --parser babel`). Its line numbers equal `research/typora/source.md`'s (spot-checked: L10025,
  L18447, L29282 and others line up). `bc.css` = `TypeMark/style/base-control.css`.
- `CMS` = `@codemirror/search` upstream `main` (not in `~/ref/codemirror`), cited by file and symbol; `CM` =
  `~/ref/codemirror`. `Z` = `~/ref/zed/crates`; `ZU` = Zed upstream `main` for the files the local clone lacks
  (`search/src/buffer_search.rs`, `project/src/search.rs`), fetched 2026-10-24.
- `OTM` = davisriedel/obsidian-typewriter-mode at `3bed45b` (cloned to `/tmp/otm`); `OBS` = Obsidian 1.8.10's
  `app.js` from `obsidian.asar` (`/tmp/obs/app.js`), cited by byte offset.

---

## 0. Summary

**Focus mode.**
- **Unit:** the leaf block holding the caret, as in Typora: a paragraph, a heading, a list item's own text, a
  quote's paragraph, a table row, and one line in code. A selection lights every block from its start to its end
  (§1.2).
- **Look:** a veil in the page's background colour at about 70 % opacity, painted over everything outside the focus
  band (§1.3). It needs no layout, works in light and dark themes alike, and fades images, bullets and code cards
  with the text. Cost: one or two quads a frame.
- **Lifting:** wheel and trackpad scrolling, an outline jump and an open find bar lift the dim. The next selection
  change or edit brings it back (§1.4).

**Typewriter mode.**
- **What centres:** the caret's visual row (§2.2).
- **When:** typing re-centres 200 ms after it pauses. Keyboard motion, Enter, undo and find jumps re-centre at once.
  Clicks, drags, the wheel and edits from elsewhere never do. Composition waits for the commit (§2.3).
- **Room:** half a viewport of room above and below comes from the view's top padding and overscroll. Neither is
  layout, and heights never change (§2.4).
- **Wheel:** after an automatic scroll, the wheel is ignored until it has been quiet for 60 ms or a new gesture
  starts (§2.5).

**Find and replace.**
- **What is searched:** what the page shows. Markers are transparent, so "bold text" finds `**bold** text`. Hidden
  content (link and image addresses, formulas' TeX) is searchable as separate pieces (§3.2).
- **Options:**
  - Literal, case-insensitive and accent-insensitive in one direction by default.
  - Match Case, Whole Word (UAX #29) and Regex toggles.
  - Source mode (⌘/) searches the bytes (§3.3).
- **Replace:** the replacement takes the place and style of the match's first character. The rest of the match's
  text goes. Syntax inside the match stays, unless its span is left with no text (§3.4).
- **Replace all:** one transaction and one undo step. No byte outside a match changes (§3.4).
- **Engine:** matches are searched off the UI thread, over search texts cached per block. 1 MB costs about 11 ms to
  index once and 0.1–1.6 ms per query (§3.6).
- **Highlighting:** an editor-owned layer, not host marks (§3.5).
- **Exclusions:** the folded frontmatter, fence lines and delimiter rows.
- **Private mode:** the real text is searched; the bar's fields are shown disguised.

**Corrections to existing docs found on the way.**
- **D25** cites Typora for lifting the dim while the wheel scrolls. Typora does that **only when typewriter mode is
  on too** (T L29048-29051, L29105-29106, L11632-11635). Pile should lift in focus mode alone (§1.4).
- **Typora's find searches the raw Markdown** (T L10671-10690), so "bold text" does not match `**bold** text`.
  D18's "highlights matches through hidden markers by revealing them" describes Typora's `md-search-expand`, which
  reveals the markers a source search matched (T L10711-10729). This note recommends a different model (§3.2).
- **`source.md`:**
  - §10 omits Typora's regex option (`useRegexp`, T L10023, L10155-10172).
  - §3 overstates when arrows re-centre: plain ↑/↓ go through `scrollAdjust` only with `scrollWithCursor` on
    (T L18131-18148).
  - Esc selects the whole current hit, not just a caret at it (T L10497-10501).

---

## 1. Focus mode

### 1.1 References

- **Typora** (F8; `source.md` §2, T verified):
  - **Unit:** the leaf block holding the caret gets `md-focus`. Its `li` or `tr` gets `md-focus-container` only when
    the block is the item's first child (T L6604-6619, L26717-26739).
  - **CSS** (`bc.css` 2394-2447, `style.md` §4):
    - Every other leaf block's text turns `--blur-text-color` (#C8C8C8).
    - Images and task boxes go to opacity .2–.3.
    - In a focused fence only CodeMirror's active line stays lit.
  - **Dark theme:** Night overrides the dim with its own rules to #686868 (`style.md:208`).
  - **Timing:** no transition (T `bc.css`; observed instant, `hands.md:237`). The dim is re-applied on every
    `selectionchange` (T L27451-27463).
  - **Lifting:** lifted only in focus **and** typewriter mode, about 200 ms after a wheel event: `post-wheel` fires
    100 ms after it, then `exitFocusMode` another 100 ms later (T L29173-29179, L28507-28509). Also lifted by an
    outline click (T L20400).
  - **Units by case** (read from T L6604-6629, L26717-26739, L1859, L1884, L2046, L5629-5631):
    - Quote: the caret's paragraph only.
    - List item: in its first paragraph, that paragraph and its bullet. In a later paragraph, the paragraph alone.
    - Nested list: only the innermost item; parent bullets dim.
    - Table: the row.
    - Math block and front matter: the whole block.
    - Selection across blocks: the focus end's block. The middle blocks stay dim [INFERENCE].
- **iA Writer:**
  - Focus scope is Sentence, Paragraph, or Typewriter on the Mac, and the Typewriter scope dims nothing
    (https://ia.net/writer/support/editor/focus-mode).
  - On Windows typewriter scrolling is a separate toggle
    (https://ia.net/writer/support/editor/focus-mode/focus-mode-windows).
  - iA documents "screen jumping vertically" when a selection conflicts with centring, and advises turning Focus off
    while editing (same pages).
- **Ulysses:** Typewriter mode offers "Highlight: current line, sentence or paragraph", with the rest fading
  (https://help.ulysses.app/en_US/dive-into-editing/editor-customization-guide).
- **Obsidian typewriter plugin:**
  - Dims at opacity 0.25 (`OTM settings.ts:156`), by "paragraphs" or "sentences" (`:158`).
  - Its "paragraph" is CM6's `.cm-line:not(.cm-active)` (`_dim-unfocused.scss:59-62`). Sentences are found within
    one line by punctuation and an abbreviation list (`highlight-sentence.ts:55-130`).
  - Scrolling adds `ptm-scroll`, which pauses dimming by default (`settings.ts:163`; `plugin.ts:584-604`).
  - Options: dim a table as one unit, and un-dim list parents.
- **Bear 2:** no focus or typewriter mode. Staff said in 2026-09 that typewriter is coming
  (https://community.bear.app/t/basically-a-perfect-app-but-typewriter-scrolling-focus-mode/17397).

### 1.2 What "the caret's block" is

A sentence unit (iA, Ulysses, the Obsidian plugin) was judged against the block. A sentence fits prose. It depends on
punctuation rules and abbreviations: OTM ships an abbreviation list, and "e.g." needs a special case. It splits
oddly in lists and tables. And it changes as you type a full stop, so the lit area jumps mid-sentence. Typora's leaf
block is stable and matches pile's block model.

**Recommendation:** the block, as Typora does, with a sentence scope as a possible later option.

Computed in pile-markdown from the parse. A pure function, so it is testable without GPUI (I8):
`focus_ranges(&EditorState) -> SmallVec<[Range<usize>; 1]>`. Each range is widened to whole lines. Nodes are
`PM/syntax/mod.rs:100-126`; a tight item has no `Paragraph` node (`PM/syntax/ingest.rs:343-355`).

| Caret in | Lit range | Typora |
|---|---|---|
| Paragraph (incl. in a quote, any depth) | the `Paragraph` node's lines | same |
| Heading (ATX or setext) | the heading's lines (the setext underline is collapsed anyway) | same |
| Tight list item | the `Item` from its start to its first child block, so nested lists are excluded; the bullet is on that line | item + bullet |
| Loose item, any paragraph | that `Paragraph`; the bullet is lit only when it's the first paragraph (it sits on that line) | same |
| Nested item | the innermost item, as above; parent bullets are on other lines and dim | same |
| Table | the row (`TableRow`, or `TableHead` for the header) | same |
| Code block, HTML block, open frontmatter, definitions | the caret's line, including a fence line while it shows | same for code/HTML; Typora lights a whole front matter |
| ```` ```math ```` / diagram block | the whole block (one picture) | same for math |
| Rule, blank line, the virtual tail line (row 139) | the caret's line | n/a |
| Selection | from the first range end's unit to the last's, everything between included | only the ends [INFERENCE] |
| Several ranges | the union, one band per range | n/a |
| Source mode (⌘/) | the same rules, from the same parse | Typora's source mode: active line |

**Selections.** Lighting the middle blocks keeps a selection readable and painted at full strength. This matters
because the selection highlight sits under text the veil would otherwise cover (§1.3).

**Private mode.** D25's not-yet-built option "keep the caret's block real" should use the same function, so "the
caret's block" means one thing.

### 1.3 The dim: what colour, and where it is painted

Today's paint order (`ED/element.rs:298-337`):

1. The page background.
2. Code cards, quote bars and grids.
3. Host-mark backgrounds and the selection.
4. Text (`WrappedLine::paint`).
5. Figures, labels and the IME underline.
6. Checkboxes.
7. The caret.

Text colours are baked into each unit's shaped line when it is laid out (`ED/layout.rs:187-223`). Host-mark text
colours are part of the layout cache key (`ED/layout.rs:128-152, 1509-1522`).

Options judged:

| | How | Per frame | Fit |
|---|---|---|---|
| **A. Recolour at shaping** | add `dimmed` to `UnitKey`; a dimmed unit is shaped with every run in the dim colour | a unit entering or leaving focus is laid out again (GPUI's line cache hits only within two frames, so often real shaping); twice the cached units on screen | exact uniform grey like Typora, but bullets (`Gutter::Marker`, shaped apart), line numbers, checkboxes, images, formulas, cards and grids each need their own dimming. It puts a view mode into the layout cache, against D25's "paint only" |
| **B. Paint the same layout with dim decoration runs** | `WrappedLine::decoration_runs` is `pub(crate)` (`GP/text_system/line.rs:443-450`); the public `LineLayout::paint(.., decoration_runs, ..)` has no wrap boundaries (`:382-409`) | n/a | not possible without patching gpui-pre (not vendored), or painting each wrapped row through a content mask, which paints every glyph once per row |
| **C. Veil** | after text, figures and checkboxes and before the caret, paint `focus_veil` (the page background at α) over the element outside the focus bands | ≤ bands + 1 quads, no shaping, no cache | dims everything outside, including images, formulas, bullets, cards, grids and highlight fills, in proportion. Correct in dark mode by construction. Shows the selection inside the band at full strength |
| **D. Element opacity** | `Window::with_element_opacity` | n/a | `pub(crate)` (`GP/window.rs:4212-4227`); only `Div` reaches it (`GP/elements/div.rs:2544`) |
| **E. Paint dimmed units glyph by glyph** | walk the shaped runs and `paint_glyph` with the dim colour, as the block caret already does for its grapheme (`ED/element.rs:329-335`) | the same as normal text paint | exact grey with no shaping, but re-implements GPUI's `paint_line` (wrap boundaries, alignment in cells, underline, strikethrough, emoji), which drifts with each gpui-pre update. Images and gutters still need their own handling |

**Recommendation: C, the veil.**

- **Why:** it is the only option that is paint-only, O(1) and complete. Everything outside the band fades together,
  which is what Typora's per-element rules approximate: text grey, images and checkboxes at .2–.3, bullets via
  `li`.
- **The one visible difference** from Typora is that colours fade toward the page rather than all turning one
  grey. A link is pale blue, not grey. That keeps a hint of the page's structure.
- **Dark mode needs no second dim colour.** Typora's Night theme had to add its own (#686868).

**Colour.**
- A new `EditorStyle::focus_veil: Hsla` (D18 already lists "focus-mode dim").
- pile sets it to `paper` at about α 0.7:
  - Light: ink #1F1D1A over paper #FBFAF7 comes to about #BAB9B6, near Typora's #C8C8C8 and pile's `faint` #B4AFA6.
  - Dark: ink #E8E5DF over paper #1B1A18 comes to about #575553, near pile's dark `faint` #5E5A54 (palette in
    `P/style.rs:168-184`).
- The Obsidian plugin's 0.25 opacity is the same idea at α 0.75.
- Tune α with Sahil on a screen (§5).

**The band.**
- A focus range covers whole lines, so it is a run of units. Its band is block-relative, from its first unit's slot
  top to the next unit's slot top (or the block's end).
- This takes in the image and formula rows placed after a unit (`ED/layout.rs:1971-2001`) and a code card's padding
  between lines.
- A band runs the element's full width, so the list bullet, quote bars and a table row's rules inside it stay lit.
- A range whose block isn't laid out (scrolled away) has no band: everything visible is veiled.

**Order.**
- The veil is painted after checkboxes and before the caret and touch handles, so the caret is never dimmed.
- Find highlights don't need to sit above the veil, because an open find bar lifts it (§1.4).
- IME underlines are in the band, because composition is at the caret.

### 1.4 Lifted while scrolling, and when it comes back

- **Lift** on a user scroll that moved the page (`scroll_wheel` → `scroll_by` returning true,
  `ED/editor.rs:1298-1341`), on host jumps that move the view and not the caret (pile's outline, `scroll_into_view`),
  and while the find bar is open with matches.
- **Don't lift** for autoscroll that follows the caret or for edits from elsewhere.
- **Return** on the next transaction that changes the selection or the document, as Typora returns on the next
  `selectionchange` (T L27451-27463, L29621-29627). Closing the find bar also returns it.
- A timer that re-dims after the scrolling stops was rejected. It would dim the text you scrolled to read.
- **In focus mode alone too**, unlike Typora (§0). Reading around is the same need with or without typewriter, and
  the Obsidian plugin pauses dimming on any scroll (`OTM settings.ts:163`).
- **State:** one `focus_lifted: bool`, set in `scroll_wheel` and cleared in `apply` (`ED/editor.rs:884-965`).
- **No fade:** instant both ways, as D25 says and Typora does.
- **First use** (row 123): pile shows its one-line notice under the title bar (`P/pad.rs:102-106`) the first time
  each mode is turned on. Typora added the same banner after "bug" reports (`releases.md:298`; observed,
  `hands.md:238`).

### 1.5 Private mode with focus

- **They are independent.**
  - Private changes what is shaped. Its transform keeps byte lengths, so layout is unchanged in pile's monospaced
    font (`ED/editor.rs:774-779`; `P/private.rs:33-66`).
  - Focus only paints a veil over the result.
- **Both on:** made-up words, the caret's block lit.
- **"Keep the caret's block real"** (D25, not built) should take `focus_ranges` as its block. That relayouts those
  units with the real text. It is a layout change, so it stays private mode's option, not focus mode's.

### 1.6 Cost per frame

- **Focus ranges:**
  - Recomputed only when the selection or the document changes.
  - One `block_at` (O(log n)), then a scan of the block's nodes. Nodes are in pre-order, so a binary search by start
    plus a walk back finds the innermost container. A list of thousands of items stays O(log n + depth).
- **Paint:**
  - One `units_in`/`unit_at` lookup per band and at most bands + 1 `paint_quad`s.
  - Nothing is reshaped, so `shaped_units()` stays unchanged when the caret moves between blocks. That is the test
    for "paint only" (§1.7).
  - [INFERENCE] Well under 10 µs a frame. Confirm with the frame bench (D21 scroll frame ≤ 4 ms).

### 1.7 Tests

PM (pure):
1. A `focus_ranges` table over the cases in §1.2: each context's expected byte ranges, including a 3-paragraph
   selection, two ranges, and source mode.

ED (headless):
2. A fixture with a quote, nested list, table, code and an image. The painted veil leaves exactly the caret unit's
   band clear. It covers the image row under another unit and keeps an image row under the focused unit clear.
3. **Paint only (I4):** moving the caret from block to block with focus on changes neither `shaped_units()` nor any
   block height. Turning focus on and off changes neither.
4. A wheel scroll lifts the veil, and autoscroll after typing does not. The next arrow key or keystroke brings it
   back.
5. **Row 138:** turning focus on and off keeps the selection and the top row (`top_row()` before and after).
6. Private and focus together: the layout is identical to private alone, and a veil is painted.
7. The frame bench with focus on stays within D21's scroll budget.

P (flows):
8. **Row 123:** the first time each mode is turned on shows the notice; the second time doesn't.

---

## 2. Typewriter mode

### 2.1 References

**Typora** (F9; every number below checked against T on 2026-10-24):

- **Padding:**
  - `#write{padding-top:(H − lineH)/2 − lineH}` and `#write:after{height:(H − lineH)/2 + lineH}`, injected 100 ms
    after the mode turns on (T L29290-29301).
  - `transition:.4s padding-top` animates it in (`bc.css` 147).
  - First and last block margins are zeroed (`style.md:222`).
- **Centring:** `delta = caretRect.top − H/2 + lineH/2`, applied only if |delta| > 2 (T L18447-18489).
  - Instant, except a 120 ms swing on the click path (T L28973-28979).
  - The rect is the caret's own visual row. A multi-row selection centres the top of its first range
    (T L19473-19491, L18477-18482).
- **When it centres:**
  - Typing: 200 ms after the last `input` on Mac, or 2 s in busy mode (T L28153-28163).
  - Enter (T L29605) and table cell moves (T L18230).
  - Undo (T L88166).
  - Search hits, whatever the settings (T L10946-10958).
  - Plain ↑/↓ only with `scrollWithCursor` on (T L18131-18148). Its code default is false (T L32584). The
    preferences pane shows "keep caret in middle" as on by default (`style.md:223, 311`). Typora's docs say it
    centres "even when you change selection by mouse click" (https://support.typora.io/Focus-and-Typewriter-Mode).
- **When it doesn't:**
  - Composition: `insertCompositionText` is skipped (T L28144-28145).
  - ⇧-arrow selection (keyup skips `refocus`, T L27897).
  - The wheel never re-centres.
- **The wheel blocker:** `lockNativeScroll` installs a non-passive wheel blocker after every programmatic scroll. It
  is removed once no scroll has happened for 60 ms, polled every 100 ms (T L18430-18446, L29109-29115).
- **Toggle:** observed not re-centring at once. The first ↓ jumps to the middle (`hands.md:242-243`).
- **History:** "Improve typewriter mode" in 0.9.90 and "Fix triple click in typewriter mode" in 0.9.98
  (`releases.md:299`; rows 35, 124).

**Others:**

- **iA Writer:** "The cursor remains vertically centered … when typing or moving up or down". Jumping when a
  selection conflicts with centring is a documented problem (§1.1).
- **Ulysses:** fixed scrolling at the top, middle or bottom, or **variable**: "you can freely move your cursor with
  the mouse or arrow keys … Only after you start typing will the current line remain fixed" (help page, §1.1).
- **Obsidian plugin:**
  - The offset is a fraction of the height, default 0.5 (`OTM settings.ts:198`; `typewriter-offset-calculator.ts:44`).
  - CSS padding of that size goes top and bottom (`plugin.ts:674-686`).
  - It centres with `scrollIntoView(head, {y:"start", yMargin})` (`plugin.ts:699-709`).
  - It re-centres on `select|input|delete|undo|redo` but **not** `select.pointer` (`plugin.ts:27-30`). An option
    drops arrow keys.
  - The wheel never re-centres (`plugin.ts:584-604`).

### 2.2 Which line: the caret's visual row

- **The row:** the caret's own visual row, `BlockLayout::row_box(pos, assoc)`, the same rect autoscroll already
  targets (`ED/editor.rs:1195-1221`).
  - With `assoc` this is right at a wrap point too (D5).
  - Typora, the Obsidian plugin and iA all centre the caret, not the line.
  - Centring the source line's first row would put the caret off-centre in a long paragraph and move nothing while
    you type down through its rows.
- **A selection:** centre its head, the moving end (pile's autoscroll already targets the head). Typora's "top of the
  first range" makes ⇧↓ never scroll [INFERENCE from T], so you can extend a selection off the bottom of the screen.
- **A tall row** (a raised formula line) is centred on its middle, which `resolve_autoscroll`'s `Center` already
  does (`ED/viewport.rs:234`).

### 2.3 When it centres

Classified by the transaction's `UserEvent` (`PM/transaction.rs:16-58`), in `apply` where `Fit` is requested today
(`ED/editor.rs:944-948`):

| What happened | Typewriter does | Why |
|---|---|---|
| Typing, deleting, paste (`Input::Type/Paste/Drop`, `Delete::*`) | schedule `Center` 200 ms after the last one; meanwhile today's `Fit` (140 px margin) still applies | Typora's 200 ms. Re-centring per keystroke judders when a word wraps back and forth (D25) |
| Composition (`Input::Compose`) | nothing while text is marked; the commit schedules the 200 ms `Center` | Typora skips composition. A scroll mid-composition moves the candidate window (pile re-sends coordinates every frame, `ED/element.rs:352-358`, so it would follow, but needlessly) |
| Enter and other structure commands (`Structure(_)`, already `.scrolled()`, `PM/commands/structure.rs:140-142`) | `Center` now | Typora centres on Enter. The row changed on purpose |
| Keyboard motion and selection (`Select::Keyboard`: arrows, ⇧-arrows, ⌘↑/↓, page keys, Vim motions) | `Center` now | the typewriter feel. Typora with its preference on and the Obsidian plugin by default. Ulysses' "variable" mode is the alternative (§5) |
| Undo, redo | `Center` now | Typora |
| A find jump (new `Select::Search`) | `Center` now | Typora centres hits in this mode |
| Click, double and triple click, drag (`Select::Pointer`) | nothing | the Obsidian plugin's rule. A click is pointing, and moving the text under the pointer between the clicks of a double or triple click is exactly Typora's 0.9.98 bug (row 35). The next keystroke centres |
| Edits from elsewhere (`External`, `Agent`), reparses | nothing | the scroll anchor keeps the view (D12) |
| Opening the folded frontmatter (`Select::Unfold`, D26) | the page keeps its place first (D26), then `Center` | D26 says "then the caret is scrolled into view"; in this mode, into the middle |

- **The debounce:** a `Task` replaced on each input (as `restart_blink` does, `ED/editor.rs:991-1017`). It sets
  `view.autoscroll = Center` on the caret and notifies.
- **The 2 px rule:** Typora's "only if |delta| > 2" is `resolve_autoscroll`'s `new_top != scroll_top` with a 2 px
  tolerance for `Center` in this mode.

### 2.4 Half a viewport of room, without layout

- **Today:**
  - The top room is `Placement::pad` = `style.padding` (`ED/editor.rs:176-207, 1179`).
  - The bottom room is `ViewConfig::overscroll` inside `max_scroll` (`ED/editor.rs:83-99, 1108-1110`).
  - Neither is in the height tree.
- **In typewriter mode:**
  - `pad = max(style.padding, (H − lh)/2)`.
  - The bottom room is `max(overscroll, (H − lh)/2)`.
  - `H` is the view height and `lh` the body line height (Typora's `lineH` is `#write p`'s line height, T
    L16746-16755).
  - The first and last body rows can then sit at the centre at scroll 0 and at the maximum scroll.
  - Heights, units and wrap widths are untouched (I4).
- **Turning the mode on or off** changes `pad`, which shifts the page.
  - Keep the top row with the mechanism the source-mode toggle uses: `top_row()` before, then
    `Autoscroll::Keep { dy }` (`ED/editor.rs:682-717`).
  - That satisfies row 138. Like Typora, the toggle itself doesn't centre; the next keystroke does.
  - Typora's 0.4 s padding animation is not worth copying, because Keep makes the toggle invisible.
- **A window resize** in this mode changes `pad`.
  - If the caret was centred by the mode and the user hasn't scrolled since, issue `Center` again. Otherwise `Keep`
    the top row.
  - The scroll anchor stores content y including `pad` (`ScrollAnchor::from_scroll_top` takes the content scroll
    top, `ED/viewport.rs:133-139`; `ED/editor.rs:1137-1150`). So without one of these requests a `pad` change moves
    the page by the change.
- **Embedded editors** (thread notes, `P/pad.rs:2578-2590`) never get the mode.

### 2.5 The wheel

- **Why Typora blocks it:** a trackpad flick's momentum keeps sending wheel events after an automatic scroll. Unblocked,
  they carry the page off the centre the mode just set.
- **GPUI can't tell momentum apart:**
  - It maps `NSEvent.phase` to `TouchPhase::Started/Moved/Ended` (`GM/events.rs:258-285`).
  - Momentum events have no phase, only `momentumPhase`, so they arrive as `Moved`.
  - `ScrollWheelEvent` has no momentum field (`GP/interactive.rs:522-534`).
  - Adding one means patching gpui-pre itself, which pile doesn't vendor.
- **Rule:**
  - After a typewriter scroll, wheel deltas are swallowed while wheel events keep arriving less than 60 ms apart
    (Typora's quiet time).
  - A `TouchPhase::Started` (a new finger gesture) ends the lock at once.
  - The 60 ms is measured from the last wheel event, not from the scroll. So a deliberate mouse-wheel notch after a
    pause always scrolls, and only a stream that was already running is eaten.
  - State: `wheel_lock: Option<Instant>` in `scroll_wheel` (`ED/editor.rs:1322-1341`). Table side-scrolling (x
    deltas) is not locked.
- **The wheel never re-centres** (Typora, OTM).

### 2.6 How it composes

- **Scroll anchor and autoscroll:**
  - Centring is an autoscroll request, data resolved in prepaint with fresh metrics (D12, `ED/editor.rs:1195-1221`).
    The anchor is re-taken after it.
  - Measurements landing above, and agent edits, move nothing (D12).
- **The D26 fold:** see §2.3. Opening keeps the page, and the next frame centres the frontmatter's last line. The top
  room means even byte 0's line can be centred.
- **Find:** the current match is centred (§3.5).
- **Vertical motion:** `goal_x` is in layout pixels and scrolling doesn't change x (D5). ↓ held down re-centres each
  step, scrolling one row at a time.
- **IME:** §2.3. Bounds stay correct because coordinates are re-sent each frame.
- **Focus mode:** independent, and both can be on. The wheel lifts the dim in either case (§1.4).
- **Source mode:** the same, through the same autoscroll.

### 2.7 Tests (rows 35, 124, 138)

ED (headless, injected clock or `advance_clock`):
1. Typing a line and waiting 200 ms centres the caret's row (|row centre − H/2| ≤ 2). Typing faster than 200 ms
   doesn't, apart from `Fit`.
2. Each ↓ centres at once, as do ⇧↓ (on the head) and ⌘↓. On the last line the row still centres (bottom room). On
   the first line at scroll 0 the row is centred (top room).
3. **Row 35:** a click, double click and triple click select the same ranges with the mode on and off, and none of
   them scrolls.
4. **Wheel:** a stream of `Moved` events 16 ms apart, started before a centring, is swallowed until 60 ms of quiet. A
   `Started` event scrolls at once. An isolated event 100 ms later scrolls.
5. **IME:** marked text never centres. The commit plus 200 ms does.
6. **Row 138:** toggling keeps the selection and the top row's y.
7. A resize keeps a centred caret centred.
8. A wrapped paragraph: the caret on its third row centres that row.
9. `apply_external` above the caret moves nothing on screen.
10. ↑ from the first line opens the frontmatter. The page keeps its place for a frame, then the frontmatter's last
    line is centred.
11. **Row 124 (Typora's typewriter fixes):** the flows above, as D20 lists them.

---

## 3. Find and replace

### 3.1 References

| | What is searched | Options | Replace | Speed, caps | Keys |
|---|---|---|---|---|---|
| **Typora** | **raw Markdown** of each leaf block (`rawText`, hidden `md-meta` included, T L10671-10690); one block at a time, never across (L10614-10626). A hit touching markers force-reveals its span (`md-search-expand`, L10711-10729). Code: CodeMirror value or node text (`isFutureCm`, L10699-10708); math blocks only while edited; HTML blocks' rendered text; front matter yes; TOC, hr no (L10769-10822) | case (default off), whole word (`\b`, ASCII only), regex (`useRegexp`, L10023); no Unicode folding (L10555-10566) | one hit: the hit's DOM span becomes text, the block re-read (L10316-10430); a hit across `**` loses those markers [INFERENCE]; all: on the model, **one undo step** (L10259-10283) | 50 ms after input (L10546, L10575-10580), IME waits for `compositionend` + 100 ms (L10096-10112); 100 ms slices (L10628-10635); **cap 5000**, shown "5000+" (L10626, L10528-10531) | ⌘F, ⌥⌘F, ⌘G/⇧⌘G, ⌥⌘E replace next (`source.md` §10); Esc selects the current hit (L10497-10501) |
| **CM6** | the doc's text; folds and replace decorations ignored (CMS `cursor.ts`, `regexp.ts`); a selection head entering a fold unfolds it (`CM/language/src/fold.ts:117-118, 139-146`) | case (`toLowerCase`), **NFKD always** in literal mode (`basicNormalize`), whole word by `charCategorizer` (`CM/state/src/charcategory.ts:16, 28-34`), regex `gmu`, multi-line when the pattern has `\n`/`\s`/`[^` | `replaceNext` replaces only if the match is selected; `replaceAll` one transaction, `input.replace.all`; `$&`, `$n` | highlights the viewport only; `matchAll` cap 1000 for select, none for replace-all | Mod-f, Mod-g/F3, Escape, Mod-d, Mod-Shift-l (CMS `searchKeymap`); no replace key |
| **Zed** | buffer bytes; a match in a fold is found and `activate_match` unfolds it (`Z/editor/src/items.rs:1856-1878`) | case (AhoCorasick ASCII, Unicode via regex), whole word by language char class, `fancy_regex`; **no Unicode folding** (`ZU/project/src/search.rs:114-143, 231-278, 526-540`) | one transaction for replace-all (`items.rs:1915-1944`); `$1` | **background** over a snapshot, chunked by CPU (`items.rs:2007-2090`); no debounce, the old task dropped; no cap | cmd-f, cmd-g/cmd-shift-g, cmd-e, alt-enter select all, cmd-enter replace all (`~/ref/zed/assets/keymaps/default-macos.json:163-165, 448-465, 557-564`); Esc leaves the last match selected (`ZU buffer_search.rs:831-869`); macOS find pasteboard |
| **Obsidian** (Live Preview) | source, via CM6's `SearchCursor` with `toLowerCase` (`OBS` @1648679): `**` is found, "bold text" isn't; Reading view searches rendered `textContent` (@1463400) | no options | replace-all one transaction (`"searchReplace"`) | count stops at 9999 | F3/Mod-G, Alt-Enter all, Mod-Alt-Enter replace all; on close the current match becomes the selection (@1600500) |
| **iA, Ulysses, Bear** | not documented | iA iPad 7.0: match style and case (https://ia.net/writer/support/help/version-history/release-notes-ipad) | Bear: Replace / All | n/a | all three: ⌘F, ⌥⌘F, ⌘G/⇧⌘G; iA ⌘E use selection (https://ia.net/writer/support/basics/shortcuts?tab=mac, https://help.ulysses.app/en_US/general/how-can-i-search-in-ulysses, https://bear.app/faq/how-to-search-text-inside-notes-in-bear) |

### 3.2 What is searched

**The question.** On the page `**bold** text` reads "bold text". Should the query "bold text" find it, and should
`**` find markers you can't see?

**S1. The source bytes** (Typora, CM6, Zed, Obsidian's editor).
- **Good:**
  - Exact and simple: a match is a byte range, and replace writes bytes.
  - A regex can restyle Markdown (`\*\*(.+?)\*\*` → `_$1_`).
  - Every reference does it.
- **Bad:**
  - The page reads "bold text" and find says no match. Every hidden-marker editor fails this.
  - A query that lands in markers has to force-reveal them, as Typora's `md-search-expand` does. That shifts lines
    while you type the query.
  - Replacing across markers deletes them [INFERENCE for Typora].

**S2. What the page shows.**
- Markers are transparent: the query is matched against the visible text, and each match maps back to a source range
  through a per-block map.
- **Good:**
  - Finds what you read.
  - Hits in visible text need no reveal, so nothing shifts while you type a query.
  - Matches the thesis that the page is what you see.
- **Bad:**
  - Needs a display-text index and a rule for replacing across hidden syntax (§3.4).
  - `**` can't be searched on the page.

**S3. Both at once.** Union the source matches and the display matches.
- **Bad:** two hits for the same words with different ranges, which need de-duplication. A count that means nothing.
  A replace whose behaviour depends on which matcher hit.

**Recommendation: S2 in page mode, and S1 in source mode (⌘/).**
- Each mode searches what it shows.
- Markdown-level regex work (restyling, marker hunting) is one ⌘/ away, where the markers are visible and replace is
  plain bytes.

**What "shows" means precisely.** Search uses the page's **canonical** display: the conceal with nothing revealed
(`Reveal::default()`, `PM/reveal.rs:31-38`). Matches therefore don't depend on where the caret is.

| Source | In the search text | Reason |
|---|---|---|
| Inline markers (`**`, `_`, `~~`, `==`, backticks, `$`, `<mark …>`, `<sub>`/`<sup>`/`<u>` tags, `[`, `](`, `)`, `<`/`>`, escape backslashes; `MarkerKind`, `PM/syntax/mod.rs:175-222`) | transparent: left out, so text either side joins | syntax |
| Container prefixes (`#`, `>`, bullets, numbers, indentation; `line_prefix`, `PM/decoration.rs:546-561`) | left out | syntax; list numbers show in the gutter, not as text |
| Parse-hidden lines (delimiter rows, setext underlines; `parse_hidden`, `PM/decoration.rs:740-763`), fence lines | left out | syntax (fences show only around the caret) |
| Link text, image alt (`InlineStyle::Image`, `PM/decoration.rs:226`), autolinks, wikilink names, `<sub>`/`<sup>` text, code span and code block text, entities as written (row 33), escaped characters, HTML shown as source, definitions, a non-pile frontmatter (shown muted) | visible text | shown |
| Link and image destinations and titles (`SpanKind::Url`, hidden in a link, `PM/decoration.rs:192-197`), formulas' TeX (`InlineMath`, `DisplayMath`, ```` ```math ````) | **hidden content**: searchable, each as its own piece; a formula's place in the visible text is U+FFFC so words around it don't join across it | content the user wrote: replacing `http://` with `https://` in every link is a real task. Typora searches URLs (they're in `rawText`) |
| A table | each cell is its own piece; pipes left out | a match never spans cells (Typora searches cells one by one) |
| Line breaks | the display's: `\n` under `LineBreaks::Shown`, a space where `LineBreaks::Joined` joins a paragraph (as `DisplayUnit` does, `ED/conceal.rs:447-462`) | shown |
| Block boundaries | hard: a match never crosses blocks | Typora, and a match across a blank line isn't something you read as one |
| pile's folded frontmatter (D26) | **left out while folded** (search starts at `page_start()`, `PM/state.rs:297-311`); included while open | D26 "find doesn't match inside it"; `vim.rs` already starts at the page (`P/vim.rs:2392`) |
| Task boxes, checkbox widgets | left out | shown as a widget |

**Hidden-content hits.**
- A hit inside a URL or TeX has nothing visible to highlight, so it is drawn on the visible text of the span it
  belongs to: the link text, or the formula's render, outlined in the match colour.
- When it becomes the current match and is selected, the reveal rule (D10) shows the span's source, and the hit is
  highlighted in place.
- Typora's alternative, revealing every such span while the bar is open, was judged. It is simpler to explain, but
  each query keystroke re-wraps lines all over the screen.

**Measured** (`/tmp/e7find`, a throwaway probe linking pile-markdown: for each block, `InlineDecorations::for_block`
under `Reveal::default()`, then each line's text minus its prefix and hidden runs, parse-hidden lines skipped; the
corpus is the `.md` files of `docs/`, `docs/research/`, `docs/research/editor-core/` and `docs/research/typora/`,
repeated to size; release; the Mac under load average ~218, so these are upper bounds; best of 5):
- **1 MB** of pile's docs: 1,881 blocks. The canonical search text is 1,012,995 B in 29,129 pieces, with 30,155 B
  of hidden inline runs (markers and addresses together) left out. **Built in 11–13 ms**.
- **5 MB:** 150–275 ms (noisy under the load).
- **The bold case:** "Some `**bold**` text and `[a link](https://example.com/bold)` here." gives the search text
  "Some bold text and a link here." with pieces `(0,0) (5,7) (9,13) (19,24) (25,57)`. "bold text" maps to source
  7..18.

### 3.3 Matching options

**Case.**
- Insensitive by default (Typora, Zed, CM6, every Mac app), with a Match Case toggle.
- Unicode simple case folding (the `regex` crate's `(?i)`), not ASCII-only like Zed's AhoCorasick path or pile's Vim
  search today (`P/vim.rs:1835-1845`).
- Smartcase (Vim's) only for Vim's `/`.

**Accents.**

| Option | Who | Judgement |
|---|---|---|
| none | Typora, Zed, VS Code (request closed 2026, microsoft/vscode#303532) | "jose" misses "José" in a notes app full of names |
| symmetric, `e` ↔ `é` | Chrome (issues.chromium.org/40518349) | "café" also finds "cafe": a query typed with an accent can't be precise |
| **asymmetric**, `e` finds `é`, `é` finds only `é` | Safari since 2013 (trac.webkit.org/changeset/151505) | **recommended**: forgiving when you type plainly, precise when you type the accent |
| a toggle, default insensitive | Firefox's Match Diacritics | one more control for a rare need |

- Canonical equivalence (precomposed vs NFD `é`, which macOS file names produce) is always folded. CM6 does this by
  normalising with NFKD in literal mode.
- Match Case makes both case and accents exact.
- macOS has the same pair of flags (`.caseInsensitive`, `.diacriticInsensitive`; observed: "cafe" finds "Café" only
  with the second).

**Whole word.**
- A toggle. A match must start and end on UAX #29 word boundaries, from the segmentation ⌥→ already uses
  (`unicode-segmentation`, `PM/commands/words.rs`).
- This is not JavaScript's ASCII `\b` (Typora's breaks around é and CJK) and not a language char class (Zed).

**Regex.**
- A toggle, using the `regex` crate (1.13.1 is already in `Cargo.lock`), with `(?i)` from Match Case, multi-line
  mode, and `$1`/`${name}` in replacements.
- An invalid pattern shows an error state and no matches (Zed). Empty matches are skipped (CM6).
- `fancy_regex`'s look-around is not worth a dependency.
- Regex runs per piece (§3.2), so it can't cross cells, blocks or into hidden content. `\n` crosses lines inside a
  piece. Accent folding is literal mode only, as in CM6.

**Line breaks.**
- A literal space matches the space a `Joined` soft break shows. A `Shown` break is `\n` and needs regex.
- Nobody types a line break into a find field (Typora's can't hold one), and matching across a visible break would
  surprise.

**Engine.**
- **Literal:** memchr's `memmem` over a folded copy, then a check of the accents where the query has any.
- **Regex:** over the unfolded text.
- **Folding cost:** done naively (NFD + strip + lowercase through char iterators), the folded copy cost 15–64 ms per
  MB in the probe. It needs an ASCII fast path, since most pages are ASCII and an ASCII-lowercased copy is cheap, and
  it is cached per block (§3.6).

### 3.4 Replace

**The rule:** the replacement takes the place and style of the match's **first visible character**. The rest of the
match's visible text is deleted. Markers and hidden content inside the match stay, except that a span left with no
visible text at all is removed whole, markers and hidden content with it.

This is Google Docs' and Word's rule (the replacement inherits the first character's formatting), applied to bytes.

**What "the match" covers in source.** It is the smallest source range from its first visible character to the end
of its last. It extends over hidden syntax at either end only to take in an emptied span's markers. Those markers
have no width, so the visual match is the same.

| Document | Find → Replace | Result | Note |
|---|---|---|---|
| `**bold**` | bold → brave | `**brave**` | style kept |
| `**bold** text` | bold text → X | `**X**` | the first character's style; the closing `**` stays and " text" goes |
| `plain **bold**` | plain bold → X | `X` | the strong span is emptied, so it goes with both markers (the closing `**` is the hidden end the match extends over) |
| `plain **bold**` | plain b → X | `X**old**` | span not emptied, opener kept |
| `**bold text** more` | text more → X | `**bold X**` | |
| `[a](url) b` | a b → X | `[X](url)` | link kept |
| `a [b](url)` | a b → X | `X` | link emptied, so it goes with its URL (as a rich-text editor drops the link) |
| `[docs](http://x)` | `http://` → `https://` (hidden-content hit) | `[docs](https://x)` | hidden content is replaced like any text |
| quote `foo↵> bar`, `Joined` | foo bar → X | `X` | the displayed space stood for the break and the next line's prefix, so both go |
| cell `\| a b \|` | a → x\|y | `\| x\|y b \|` with the `\|` escaped | inside a cell, a replacement goes through the cell's own escaping, as typing a `\|` there does |
| `a &amp; b &#35; c` | b → x | `a &amp; x &#35; c` | row 55: entities show as written, so only matched bytes change |

- **Inserted verbatim:** the replacement is not escaped, as in all four references, except where pile's own typing
  path escapes (a `|` in a table cell; a line break in a cell, heading or table row is refused, or written as
  `<br>` in a cell, matching paste).
- **Known edge:** a replacement that ends with a space inside a span (`**bold X **`) breaks the emphasis, as typing
  that space would (D10's flanking note).

**Replace (one).**
- If the selection is the current match, replace it and select the next (CM6 `replaceNext`, Zed, Typora); otherwise
  select the next match first.
- One transaction per replacement: user event `Input::Replace` (new, CM6's `input.replace`), isolated
  (`Isolate::Full`), selection on the next match.

**Replace all.**
- All matches are found against one state and their changes built into **one `ChangeSet`**, one transaction, one undo
  step (Typora L10259-10283; CM6 `input.replace.all`; Zed `items.rs:1915-1944`).
- It is non-recursive: a replacement is never searched again.
- No cap (Typora visits only blocks before its 5000th hit [INFERENCE]).
- Undo restores bytes and the selection (I6).
- The fold's protection still applies (`PM/transaction.rs:517-555`): a user transaction can't write into a folded
  frontmatter, which search excludes anyway.

**I1.** Bytes outside the matches' extended ranges never change. A property test checks this (§3.10).

### 3.5 Highlighting and the current match

**Where matches are painted.** Options judged:

1. **pile sets them as host marks** (`HostMark { background }`, `ED/editor.rs:57-79, 848-856`). Rejected:
   - Host marks are one `RangeSet` pile already fills with thread anchors (`P/pad/thread.rs:323-356`), so pile would
     have to merge the two.
   - The editor would know nothing of the current match, hidden-content hits, focus lifting or typewriter centring.
2. **An editor-owned layer** (Zed's `highlight_background::<BufferSearchHighlights>`, `Z/editor/src/items.rs:1743-1769`).
   **Recommended:**
   - Matches are a sorted `Vec<Range<usize>>` mapped through every change.
   - At paint, binary-search to the visible blocks' range (`visible_range`, `ED/editor.rs:459-468`).
   - Turn each into rects with the same `in_blocks` closure host marks use (`ED/element.rs:169-181, 211-216`).
   - Paint them where host-mark backgrounds go: behind the text, before the selection.

**Row 75.** `range_rects` already places rects inside a grid cell and clips them to the table's viewport, because it
is the selection's path. A match in a cell is highlighted in the grid.

**Colours.** New `EditorStyle` fields `find_match` and `find_current`. Typora uses `rgba(248,192,116,.3)` for hits
and black/white for the current one; CM6 uses yellow and orange at about 33 % alpha.

**The current match while you type the query.**
- Options:
  - **Zed:** the selection moves to it on every keystroke.
  - **Typora and CM6:** a highlight only; the selection moves on Enter, ⌘G or close. Typora 0.9.80 "split Find vs
    Find Next so the selection is not changed" (`releases.md:322`).
- Recommendation: Typora's.
  - While you type, the current match (the first at or after where the search started) is drawn in `find_current`
    and scrolled to. The selection, the reveal and the focus band don't move, so nothing re-wraps under the query.
  - **Enter/⌘G:** the selection moves to the match, with user event `Select::Search`, which also triggers the
    typewriter `Center`.
  - **Esc:** closes the bar and selects the current match (Typora, Zed, Obsidian).
  - **With no match:** Esc leaves the selection where it was and scrolls back to it (Typora restores `lastCursor`).

**Scrolling to a match.**
- Options:
  - Typora outside typewriter mode: off-screen only, with 200 px of margin (T L10942-10965, L18490-18606).
  - Zed: `Autoscroll::fit` unless `center_on_match`.
  - Browsers: centre.
  - Pile today: `Fit` with 140 px.
- Recommendation: no scroll if the match is inside the view's 140 px margins, otherwise **`Center`**, which shows the
  most context around a jump. In typewriter mode always `Center` (Typora).
- **Row 85:** the gate wording becomes "a match in a code block lands where the same match in a paragraph would" (the
  bug was CodeMirror's nested scroller; pile has none). See §5.

**Other modes.**
- **Focus mode:** lifted while the bar is open with matches (§1.4). When it closes, the current match is the
  selection, so its block is the lit one.
- **Private mode:** see §3.7.

### 3.6 Speed: off the UI thread, cached per block (row 114)

- **Background.** The search runs on the background executor over a snapshot. `Text` is a rope and `Syntax` an
  `Arc`; both already cross threads for the background parse (`ED/editor.rs:969-986`). A new query drops the old task
  (Zed). Results land as one `matches` swap and a notify.
  - Typora's 50 ms debounce was judged. With cancellation there is nothing to save, and Zed shows none is needed.
  - The query field's marked text never triggers a search; the commit does (Typora waits for `compositionend`).
- **Cache.**
  - Each block's search text (pieces, map, folded copy) is kept by `(BlockId, text_hash, len)`
    (`PM/syntax/mod.rs:294-299`).
  - The first query on a 1 MB page builds it in about 11–13 ms. Later queries only scan: `memmem` 0.1–0.3 ms per MB,
    `regex` with `(?i)` 0.6–1.6 ms per MB, every "e" (90,277 hits) 1.3–1.7 ms. 5 MB scans in 0.3–12 ms.
  - Edits rebuild only the changed blocks. Their ids or hashes change, as the layout cache relies on (D7).
- **While the bar is open and you edit:**
  - Matches are mapped through each `ChangeSet` at once, so highlights stay put.
  - The changed blocks are searched again in the background, and their matches spliced in.
- **Cap.**
  - Keep and highlight at most **5000** matches from the search origin, and show "5000+" (Typora's number, row 114;
    Obsidian stops counting at 9999).
  - ⌘G past the last kept match searches on from there, so navigation never dead-ends.
  - Replace-all is uncapped.
  - The cap bounds the mapping work per keystroke: 5000 ranges through a `ChangeSet` is about 10 µs [INFERENCE].
- **I10:** no frame waits on the document's size. The UI thread's share is the swap and painting the visible matches.
- **Paint:** proportional to the visible matches (a binary search plus one `range_rects` each), the same as a
  selection.

### 3.7 Private mode

- **The search:** it runs over the real text. The disguise keeps every byte offset (D25, `ED/layout.rs:169-171`), so
  match ranges and rects are exact with the mode on or off.
- **The find bar's fields:** shown disguised, as pile's other inputs are (`P/private.rs:1-9`: gpui-base's
  `DisplayTransform`).
- **The count:** stays real.
- **A screenshot shows:** where the hits are and how long the query is, which is no more than the page already shows.

### 3.8 The bar in pile, and on iPhone

**Placement.** Under the title bar, above the page, as Typora's panel and Zed's toolbar sit. It holds:
- Query and replace fields (gpui-kit inputs).
- Aa, whole word and `.*` toggles.
- "n of m" (Zed's label, red when 0).
- Previous and next buttons, and Replace / All.

**Keys.** ⌘F, ⌘G, ⇧⌘G, ⌥⌘F and ⌘E are free in pile: ⌘E is one of Typora's keys deliberately left unbound
(`ED/keymap/tests.rs:88-90`).

| Key | Does | From |
|---|---|---|
| ⌘F | open with the query field focused and its text selected; seeded from a one-line selection of at most 100 chars, else the last query | CM6 `defaultQuery`, Typora `showPanel` |
| ⌥⌘F | open with the replace row | Typora, iA, Ulysses, Bear |
| ⌘G / ⇧⌘G | next / previous, selecting the match; works with the bar closed, using the last query | macOS, Zed |
| ⌘E | use the selection for find, without opening the bar | macOS, iA, Zed |
| Enter / ⇧Enter in the query | next / previous | everyone |
| Enter in the replace field | replace and go to next | CM6, Zed, Typora |
| ⌥⌘Enter, or the All button | replace all | Obsidian (Mod-Alt-Enter); Zed uses cmd-enter |
| Tab | between the fields | Typora |
| Esc | close, select the current match, focus the page | Typora, Zed, Obsidian |

- **Find pasteboard:** GPUI exposes macOS's find pasteboard (`cx.read_from_find_pasteboard` /
  `write_to_find_pasteboard`, `GP/app.rs:1774-1784`; `GM/platform.rs:1242-1247`). So ⌘E in another app then ⌘G in
  pile works, as Zed does.
- **Esc:** with focus in the bar, the bar's key context takes it before pile's page Esc (frontmatter fold, Vim's
  Insert exit, `P/pad.rs:2153-2165`).
- **Vim:** `/` and `?` keep their own command line and smartcase. Their matcher should be the shared one
  (`P/vim.rs:1829-1866` today does a byte search of the source), so `/bold text` finds what the page shows and `n`
  after ⌘F walks the same matches. See §5.
  Done since (2026-10-26): Vim's search also shows its matches with the bar's highlights (`pile_editor::find`'s
  Vim view). Before, ⌘F painted every match, the current one in its own colour, while the query was typed, with
  "1 of 4" in the bar; Vim's `/` painted nothing while typed or after Enter (only the block caret on the match),
  showed no count, and refused `:noh`. Now, as Vim's `incsearch` and `hlsearch` (from the writer's config, both on
  when it says nothing, as Neovim's defaults and Sahil's vimrc; `set nohls` paints only the current match while
  typing and none after): while the pattern is typed every match highlights, the one it would land on (after the
  caret; before it for `?`) current and scrolled to, the caret staying, focus mode lifted as for the bar; after
  Enter, `n`, `N`, `*`, `#` the matches stay, through edits, the one at the caret current, focus mode back; `:noh`
  clears them until the next search or `n`; Esc while typing clears them, the view and the query back as before.
  The count shows where Vim shows its command line, the title bar's right side ("/sun  2 of 4", "No results" in the
  danger colour), until the next key that isn't a search. One session: ⌘F opened after shows Vim's pattern with its
  case, the bar's query goes to Vim's `n`, Vim's `/` closes the bar. `d/word` and `dn` before the search text is made
  wait for it (`pile_vim::Found::NotYet`, `EditorEvent::PageSearchReady`) with their operator. Nothing is queued: a
  key (or ⌘G, ⌘E from the menu) that comes before it lands makes the search text at once on the UI thread, as Replace
  All does, and the waiting search runs first, so commands run in the order typed, each key at its own time and into
  whatever has the focus when it's typed; a click elsewhere ends it, as it ends Vim's pending operator; the page
  changing while it's made costs one more build, made at once. Measured (debug build, `SearchIndex::new`): 7 ms for
  17 KB, 255 ms for 740 KB, 1.08 s for 3.8 MB; that wait only falls on a key typed before the background build lands.
  Building at once below a size and deferring above it was judged and not taken: the deferred path stays for large
  pages anyway, and small pages' builds land before the next key.
- **Not in v1:** search in selection (Zed; Typora and CM6 have none), select all matches (Zed alt-enter;
  multi-cursor editing is not pile's), and preserve case (no reference has it).

**iPhone.**
- The system's `UIFindInteraction` needs a `UITextSearching` UIView. A GPUI view can't host it without bridging
  [INFERENCE] (https://developer.apple.com/documentation/uikit/uifindinteraction).
- So the same GPUI bar sits above the keyboard, where Ulysses and the system put theirs, using gpui-mobile's keyboard
  height (`vendor/gpui-mobile/src/lib.rs:301-318`).
- Entry points: ⌘F on a hardware keyboard and a toolbar button.
- This waits until pile on iOS uses pile-editor (today only its demo does, `crates/pile-ios/src/lib.rs:15-16`). The
  engine and the editor API are the same.

### 3.9 API sketch

- **pile-markdown `search`** (pure, `Send`):
  - `SearchQuery { text, regex, match_case, whole_word }`.
  - `SearchText::of_block(doc, start, block, mode, line_breaks)`.
  - `find(&SearchQuery, &SearchText) -> impl Iterator<Item = Match { range, hidden: bool }>`.
  - `replace(state, &[Match], replacement) -> Option<TransactionSpec>`, the §3.4 rule, one spec for one or many.
  - New user events `Input::Replace` and `Select::Search`.
- **pile-editor:**
  - `set_search(Option<SearchQuery>)`; `search_status() -> { count, capped, current, error }`;
    `select_match(Direction)`; `replace_current(&str)`; `replace_all(&str)`; event `SearchChanged`.
  - It owns the cache, the background task, the highlight layer and the scroll and lift rules.
- **pile:** the bar, keys, find pasteboard, private disguise of the fields, and Vim's `/` on `pile_markdown::search`.

### 3.10 Tests (rows 55, 75, 85, 114)

PM (pure):
1. **Through markers:**
   - "bold text" finds `**bold** text` once (range 2..13).
   - `bo**ld**` finds "bold".
   - `**` finds nothing in page mode and the markers in source mode.
2. **Hidden content:** "docs" in `[docs](https://x/docs)` gives two matches, the text and the URL (`hidden`). A
   formula's TeX matches as hidden. "a b" doesn't join across a formula (U+FFFC).
3. **Boundaries:** no match across blocks, table cells, or a visible/hidden piece. `Shown` vs `Joined` line breaks.
   Fence lines and delimiter rows unmatched.
4. **Frontmatter:** no match in a folded pile frontmatter; matches when open; an Obsidian frontmatter matches.
5. **Folding:**
   - Case: Unicode, plus the Match Case toggle.
   - Accents: "cafe" finds "café" (precomposed and NFD); "café" doesn't find "cafe"; Match Case is exact.
   - Whole word: no hit in "foobar"; a hit in "(foo)"; CJK by UAX #29.
6. **Regex:** `\d+`; `^` per line; an invalid pattern is an error with no matches; empty matches skipped; `$1` in a
   replacement.
7. **The §3.4 table**, row by row, including row 55 (`&amp;`, `&#35;`).
8. **Replace-all:** one transaction and one undo step. Undo restores bytes and selection. Non-recursive ("a" → "aa").
9. **Property test** (D20's byte-fidelity harness: the 905-file corpus × random queries × replace-all):
   - Bytes outside the extended match ranges are identical (I1).
   - Every span that no match touched keeps its marker bytes and kind after reparsing ("never breaks markers").
   - A stock GFM parse differs only inside replaced ranges (I11).

ED (headless):
10. **Row 75:** a match in a table cell paints a rect inside that cell's column, clipped to the table's viewport,
    including after the table is scrolled sideways.
11. **Row 85:** going to a match on a code block's 30th line scrolls exactly as going to the same text in a paragraph
    at that place.
12. **Row 114:** with a 5 MB page, typing a 5-letter query one key at a time never makes the UI thread's frame wait
    on the search (each frame's CPU within D21). Results arrive, the count shows "5000+" for "e", and ⌘G past the
    5000th keeps going.
13. **Edits while open:** typing above a match keeps its highlight on the same text the same frame (mapped). A new
    match typed into a block appears after the background pass.
14. **Current match:** typing the query moves neither the selection nor the reveal. Enter selects the match and
    reveals its spans (D10). Esc keeps it selected. Esc with no match keeps the old selection.
15. **Private:** match rects are identical with the mode on and off.
16. **Focus:** the veil is lifted while the bar is open and returns when it closes, on the match's block.
17. **Typewriter:** ⌘G centres the match.

P (flows):
18. ⌘F seeds from the selection.
19. Enter, ⇧Enter, ⌘G and ⇧⌘G cycle and wrap.
20. ⌥⌘F shows replace. Esc closes and focuses the page.
21. ⌘E then ⌘G with the bar closed.
22. The find pasteboard round-trips.
23. Vim `/bold text` finds `**bold** text`, and `vim_search_never_matches_in_the_frontmatter` still holds
    (`e5/fold-source.md:414`).

---

## 4. Implementation order

Each step lands with its tests. Focus and typewriter don't depend on find.

1. **PM `focus_ranges`** with the §1.2 table test. Private's "keep the caret's block real" can use it from here on.
2. **ED focus veil:** `ViewConfig::focus`, `EditorStyle::focus_veil`, the band computation, the veil in paint, and
   `focus_lifted` set in `scroll_wheel` and cleared in `apply`. Tests 1.7 #2–#7.
3. **ED typewriter:**
   - `ViewConfig::typewriter`.
   - `pad` and the bottom room in `prepare_frame` and `max_scroll`.
   - The trigger table in `apply`, the 200 ms debounce task, and the wheel lock.
   - `Keep` on toggle, and `Center` on resize.
   - `Select::Search` and `Input::Replace` in PM, needed by step 6.
   - Tests 2.7.
4. **P:**
   - View menu items "Focus Mode" and "Typewriter Mode" next to Source Mode and Private Mode (`P/lib.rs:371-384`).
   - Keys (§5).
   - Settings persistence like Line Numbers (`P/settings.rs:21-34`).
   - The first-use notice (row 123).
   - The outline jump lifting focus.
   - Flows for rows 123 and 138.
5. **PM `search`:** the search text, matcher, folding and the replace rule. Tests 3.10 #1–#9. Add `regex` as a direct
   dependency (already in the lock).
6. **ED search session:**
   - The background task, the cache, the cap and continuation.
   - The highlight layer, the current match, the scroll rule, hidden-content outlines.
   - Mapping through edits, and the lifting and centring hooks.
   - Tests 3.10 #10–#17.
7. **P find bar:**
   - Fields, toggles and count.
   - Keys, the find pasteboard, the private disguise, Esc order.
   - Vim `/` on the shared matcher.
   - Flows 3.10 #18–#23.
8. **iPhone:** the bar above the keyboard, once pile on iOS hosts pile-editor.

---

## 5. Open questions for Sahil

1. **Focus unit:** the block (recommended, Typora), or also a sentence scope (iA, Ulysses, the Obsidian plugin)
   later?
2. **Focus look:** the veil fades everything outside the block in proportion, links pale blue and images faded.
   Typora's look is one grey for all text, with highlight fills kept bright. Is the veil right? What α (0.7 suggested,
   to try on screen in light and dark)?
3. **Scrolling lifts the dim in focus mode alone**, not only with typewriter as in Typora. Agreed, as D25 wrote it?
4. **Typewriter and clicks:** clicks never re-centre (recommended, the Obsidian plugin's rule, and row 35's cause in
   Typora). Typora by default re-centres even on clicks. And should arrows re-centre (recommended), or only typing
   (Ulysses' "variable")?
5. **Find sees through markers** (S2) in page mode, with source mode (⌘/) for byte-level search. Is that the meaning
   of "through hidden markers"? D18's sentence would change from "by revealing them" to "matching the text as shown;
   hits in hidden addresses or TeX reveal when you go to them".
6. **Accents:** asymmetric like Safari (`cafe` finds `café`, not the reverse; recommended), symmetric like Chrome,
   none like Typora and Zed, or a toggle like Firefox?
7. **Replace style:** the first character's style (Google Docs, Word), so `**bold** text` with "bold text" → "X"
   gives a bold `**X**`. Or plain, dropping any span the match fully covers?
8. **Scrolling to a match:** centre when off-screen (recommended) or Typora's margin? This sets row 85's gate wording.
9. **Persistence:** keep focus and typewriter on across launches, as Line Numbers and Typora do? Private stays
   always-off.
10. **Keys for the modes:** Typora's F8/F9 (a laptop needs fn). iA's ⌘D is pile's Select Word, ⌃⌘F is the system's
    Full Screen, and ⇧⌘F is Search Text. F8/F9 plus the View menu, or another pair?
11. **Vim's `/` on the shared matcher**, so it sees through markers as ⌘F does (recommended), or keep searching
    source bytes?
12. **The 5000 cap with continuation** (recommended, row 114), or keep every match?
