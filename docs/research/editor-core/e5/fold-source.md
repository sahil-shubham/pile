# E5: the frontmatter fold (D26), source mode (D18), and paste rows 56 and 102

Research for PLAN-editor E5 item 1 (the editor gets the whole file, and pile's own frontmatter is folded and
protected), item 3 (source mode), and the E5 gate rows of `typora-bugs.md`: 12, 13 and 14 (source mode), 56
(multi-line paste into a list item) and 102 (control and zero-width characters in a paste). Claims about
code cite file:line. Anything I reasoned out but did not read is marked [INFERENCE].

Path roots:

| Root | Path |
|---|---|
| `PM` | `crates/pile-markdown/src` |
| `ED` | `crates/pile-editor/src` |
| `P` | `crates/pile/src` |
| `PC` | `crates/pile-core/src` |
| `GP` | `~/.cargo/registry/src/*/gpui-pre-0.3.9/src` |
| `GB` | `vendor/gpui-base/src` |
| `CM` | `~/ref/codemirror` |
| `Z` | `~/ref/zed/crates` |
| `MT` | `~/ref/marktext/packages/muya/src` |
| `OH` | `~/ref/obsidian-help` |

## 0. Summary

**The fold (D26)**

- **Which frontmatter is pile's own.** Pile writes only `id` (a ULID) and `created` (`PC/page.rs:19-43`). Today
  any page with a ULID `id` and a `created` counts as a pile page, whatever else its frontmatter holds
  (`PC/doc.rs:635-639`), and `Doc` hides that whole frontmatter. D26 narrows this to "only keys pile writes", so
  a pile page that has gained a `tags:` key will show its frontmatter after E5. Day pages and new notes keep
  today's behaviour.
- **Where the state lives.** Folded or open is not stored anywhere. It is derived:
  - The fold is **open exactly when a selection end lies inside the frontmatter block**. Every way D26 opens
    or closes the fold is a caret move into or out of the block, so this gives the right state each time.
  - pile-markdown gets a host predicate in `Config` that decides whether a frontmatter is pile's own, plus
    `EditorState::page_start()` and `EditorState::fold()`.
  - Protection is a built-in transaction filter. It clamps the selection to the page and suppresses edits
    before `page_start` while the fold is closed. It never applies to undo, which skips filters, or to
    `apply_external`.
  - The commands that would step into the block are made aware of the page start, so they return `None`
    instead of a no-op the filter has to clamp.
- **In the view.** A folded block is a block whose units are collapsed. Collapsed units already exist, with
  zero height, no caret stops and skipped by vertical scans (`ED/layout.rs:425-434, 471-492, 780-787`). The
  height tree already never returns a zero-height block at a y (`ED/heights.rs:331-343`). So the scroll anchor
  sits on the page's first block, the page stays put when the block above opens, and the existing autoscroll
  then brings the caret into view.
  - The conceal map is not involved. Hides never cross a line break (D9), so a fold cannot be expressed as one.
- **Two bugs found that matter beyond the fold:**
  - `DocLayout::first_stop` and `commands::doc_start` both return `content_start(line 0)`. Once the editor
    holds the whole file, that position is inside the frontmatter (`ED/editor.rs:1474-1477`,
    `PM/commands/mod.rs:329-331`).
  - Backspace at the first body line merges it into the closing `---` line (`merge_above`,
    `PM/commands/structure.rs:783-800`). That breaks the frontmatter. It already happens with the shown
    (Obsidian) block.

**Source mode (D18)**

- **Today's look.** One monospaced family (Iosevka, else Menlo) at one size, every character shown, faint
  markers, bold accent headings, muted frontmatter (`P/style.rs:72-75, 95-97, 240-294`; `P/markdown.rs:1-2`).
  Wrapped list items hang under their text (`vendor/README.md` row 13, `crates/pile/tests/indent.rs:56-89`).
- **Where the switch lives.** Source mode has to be a `pile_markdown::Config` mode next to `line_breaks`, not a
  view-only flag:
  - The caret floor (`content_start`) keeps the caret out of the hidden prefix.
  - Hidden lines are skipped by motion.
  - The conceal map always hides the prefix.
  - The height oracle drops markers and prefixes.

  All four have to change with the mode (§2.2). `parity.md` §2.7 has been corrected to match.
- **The toggle.** It keeps the selection's bytes. Going back to the page moves a caret only if it stood
  somewhere the page can't hold it: a prefix or a collapsed line. It keeps the top line by resolving a one-shot
  "keep this row at this y" request in prepaint, which is the same mechanism autoscroll already uses
  (`ED/editor.rs:835-847`).
- **Same keys.** Enter, Backspace and Tab give the same bytes because the structure commands keep using
  `content_start`. Only motion gets the line-start floor.

**Paste**

- **Row 102.**
  - Clean every paste in one place.
  - Strip C0 controls except `\t` `\n` `\r`, plus DEL and C1.
  - Turn line breaks (CRLF, CR, U+2028, U+2029) into the document's own line break (`line_break_at`), not
    always LF. Otherwise a paste would put LF lines into a CRLF file (I1, row 121).
  - Keep ZWJ, ZWNJ, ZWSP, WJ, bidi controls, NBSP and a BOM in the middle. Drop a BOM at the paste's start.
  - CodeMirror 6 and Zed keep all of these and draw placeholders. Typora 1.2 strips "invisible control
    characters".
- **Row 56.** Insert the paste as if each pasted line break were ⇧⏎, which adds the item's continuation
  prefix (`PM/commands/structure.rs:307-321`). Pasted list items become siblings of the caret's item, and the
  first pasted item's marker is dropped. That is MarkText's tested rule (`MT/clipboard/paste.ts:294-370`). So
  `- ‸` plus `- a\n- b` gives `- a\n- b`.

## 1. D26: pile's own frontmatter, folded and protected

### 1.1 Which frontmatter is pile's own

- **What pile writes.** Pile writes a frontmatter block only when it creates a page:
  - A note gets `---\nid: {ulid}\ncreated: {RFC 3339 to the second}\n---\n\n` (`PC/page.rs:19-29`;
    `PC/time.rs:32-35`).
  - A day page gets `---\nid: {day_id(date)}\ncreated: {YYYY-MM-DD}\n---\n\n` (`PC/page.rs:31-43`). Its id is a
    ULID derived from the date alone, so every device writes the same bytes (`PC/page.rs:112-122`).
- **What counts as a pile page today.**
  - `is_pile_page` requires a ULID `id` and a `created` (`PC/doc.rs:635-639`). The ULID check exists because
    Dendron notes also have `id` and `created`, in other formats (`:636`).
  - Such a page is "managed": the editor gets `page.body()` (`PC/doc.rs:180-181, 262-263, 303-308`).
  - The block it cuts off runs through at most one blank line after the closing `---` (`PC/page.rs:12-13,
    124-139`).
  - `hidden_lines` maps file line numbers to body lines (`PC/doc.rs:641-650`). Pile uses it at
    `P/pad.rs:835-837` (open at a line) and `P/quick_open.rs:1475`.
- **D26's rule** (`PLAN-editor.md:810-811`): the block is folded only if it holds **nothing but keys pile
  writes**. Anything else, whether yours or Obsidian's properties, stays shown as the muted block decided on
  2026-10-10 (open question 1, `PLAN-editor.md:1256-1257`).
- **Recommended predicate.** Add `pile_core::page::is_own_frontmatter(front: &str) -> bool`, true when:
  - every non-blank line between the delimiters is a top-level `id:` or `created:` line;
  - `is_pile_page` holds.

  Pile passes it to the editor, so pile-markdown stays free of pile's key names.
- **What changes.** A pile page whose frontmatter gained other keys (`tags:` added in Obsidian, say) is fully
  hidden today, but after E5 it will be shown, muted. This is D26's intent, not a regression. The parity table's
  row "Day pages' frontmatter out of sight" still holds, because day pages carry only the two keys.

### 1.2 What the code already gives

- **The block.**
  - The frontmatter is recognised only at byte 0, after an optional BOM. It closes on a `---` or `...` line
    (`PM/syntax/frontmatter.rs:1-50`).
  - It is one top block, `BlockKind::Frontmatter`, with its two delimiter lines as `Marker(Frontmatter)` spans
    (`PM/syntax/mod.rs:363-371`).
  - The block runs from 0 to `first_end = fm.end() + lead`, so **the blank lines after the closing line belong
    to it** (`PM/syntax/mod.rs:519-531`).
  - In this note, `page_start` means `block(1).start`, or `doc.len()` when the frontmatter is the whole
    document.
- **Zero-height blocks.** `HeightTree::block_at_y` gives a y on a boundary to the block below, "so zero-height
  blocks are never returned unless nothing follows them" (`ED/heights.rs:331-343`; tested at
  `ED/heights/tests.rs:154-157`).
  - `ScrollAnchor::from_scroll_top` uses that function (`ED/viewport.rs:133-138`). With the frontmatter
    folded, the anchor is therefore always the page's first block.
- **Collapsed units.** The layout already has units that take no height and hold no caret: a setext
  underline, a table's delimiter row.
  - `estimate` returns 0 for them (`ED/layout.rs:780-787`).
  - `unit_index` sends a position on one to the nearest shown unit (`:425-434`).
  - `unit_at_y` scans past them (`:471-492`).
  - `rects` skips them (`:546`).
  - `lay_out_unit` doesn't shape them (`:844-845`).

  A folded block is the same thing, applied to every unit before `page_start`.
- **Not the conceal map.**
  - Inline hides never contain a line break (D9; `ED/conceal.rs:7`). The decoration type has no constructor
    for one (`PM/decoration.rs:1-9`).
  - A collapsed `DisplayLine` must show nothing (`debug_assert!`, `ED/conceal.rs:270-272`). The frontmatter's
    text is not hidden by inline decorations, so the fold cannot reuse `parse_hidden`.
  - The fold is therefore a block-layout state, like `fences` in the layout cache key (`ED/layout.rs:643-652`),
    not a decoration.
- **Code-aware already.** `in_code` already counts frontmatter as code, which turns platform text assistance
  off there (`ED/editor.rs:1398-1407`).
- **Today's E3 look of a shown block.** Its `---` lines are hidden as block markers
  (`PM/decoration.rs:152-157`). They are not collapsed, because `parse_hidden` only covers table and setext
  lines (`:633-653`). They show as two empty muted rows.
  - Today's pile marks them faint instead (`P/markdown.rs:244-248`), and "as pile does today" is what was
    decided.
  - Recommendation: mark `Marker(Frontmatter)` with `InlineStyle::Marker` instead of hiding it. That needs a
    one-line change at `PM/decoration.rs:157`. The open fold then looks the same.

### 1.3 Design

**a) State, in pile-markdown.**

- `Config::own_frontmatter: Option<Arc<dyn Fn(&str) -> bool + Send + Sync>>`.
  - `None` (the default) means every frontmatter is shown, so the crate stays generic.
  - Pile passes `is_own_frontmatter`.
- `EditorState` caches `Option<(page_start, own)>`. It recomputes the value in `apply` whenever the syntax
  changed (`PM/state.rs:208-219`). The frontmatter is a few lines, but layout asks for it per frame, so it is
  worth caching. It derives:
  - `page_start() -> usize`: 0 without frontmatter.
  - `fold() -> Option<Range<usize>>`: `Some(0..page_start)` when the frontmatter is pile's own **and no
    selection range has an end `< page_start`**.
- **Why derive it rather than store an `open` flag?** Every transition in D26 is a caret crossing the block's
  edge, so the derived value is always right:
  - ↑ or `k` from the first line, ⌘↑ twice, undo of an edit made inside, or a selection coming back from history
    all put the caret inside, so the fold opens.
  - ↓ past the closing `---`, a click in the page or Esc all take it out, so the fold closes.

  A stored flag could disagree with the selection, and every path would have to keep it in sync, including
  undo, external maps and the pointer.

**b) Protection: one built-in filter.**

pile-markdown already has CM6's filters (`PM/transaction.rs:370-382, 450-489`). Add a built-in check that runs
first in `filter_transaction`, not as a host closure. It applies when the start state's `fold()` is `Some(0..p)`
and the transaction is the user's (`!origin.remote`):

- **Changes.** Suppress `(0, p)`. `ChangeSet::filter` keeps an insertion exactly at `p`: the loop condition
  `pos < next || (pos == next && iter.len == 0)` passes it, and the range end is exclusive
  (`PM/change.rs:379-417`). So typing at the page's start still works, and a deletion reaching back across `p`
  loses only its part before `p`.
- **Selection.** Every range end `< p` becomes `p`, unless the transaction carries
  `UserEvent::Select(Select::Unfold)`. That is a new variant beside `Keyboard` and `Pointer`
  (`PM/transaction.rs:49-56`), and only the opening commands set it.
- **Not filtered.**
  - Undo and redo resolve without filters (`PM/transaction.rs:205-206`). Undoing an edit made inside the open
    frontmatter therefore reopens it, which is a deliberate move back.
  - `apply_external` (agent, other devices, reload) passes `remote`. Day pages from two devices start with the
    same frontmatter and must merge as they do today (`PC/page.rs:31-34`; `parity.md` §1.3).
- The filter is a safety net. Every path that can carry a position goes through it: pointer drags, the
  host's `set_selection`, Vim effects, and the input method's `replace_text_in_range` with a range from the
  platform.

**c) Commands that know the page start.**

These return `None` at the page's start, rather than a step into the block that the filter would turn into a
no-op:

| Command | Today | Change |
|---|---|---|
| `doc_start` (⌘↑, ⌘⇧↑, the vertical edge) | `content_start(line 0)` (`PM/commands/mod.rs:329-331`; `layout.rs:57`) | `page_start` when folded |
| `select_all` (⌘A) | `0..len` (`mod.rs:349-351`) | `page_start..len` when folded. ⌘A ⌘C then copies the body, as today |
| `step` back at the first line | treats only `line.number == 0` as the edge (`mod.rs:84-90`) | the page's first line is the edge |
| `word_start_before`, `delete_word_backward` (crosses the line break), `delete_to_paragraph_start` (`char_before`), `transpose` ("nothing at the document's start") | `mod.rs:177-195, 512-525, 541-545, 647-652` | the same edge |
| `merge_above` (Backspace, B11 "nothing at the document's start") | walks up across blank lines into the frontmatter and deletes `above.to..pos` (`structure.rs:783-800`) | stops at `page_start` **for both folded and shown frontmatter**. Merging a body line into the closing `---` turns the block into a paragraph plus a rule |
| `hard_line_neighbour` (vertical motion before the first layout) | first line is the edge (`layout.rs:93-126`) | the page's first line |

**d) Opening and closing.**

- **Opening.** Two pure commands produce a selection tagged `Select::Unfold`. It is a caret at the end of the
  last property line, the line above the closing delimiter, with the goal x kept for vertical motion.
  - In `vertical()`, when moving up with `distance == None`, either "head == edge" (`PM/commands/layout.rs:57-60`)
    or `past_edge` (`:81-83`) with `fold()` closed gives the opening target instead of the document start. This
    covers ↑ anywhere on the page's first visual row.
    - It does not cover a later row of a wrapped first paragraph: Obsidian shipped that bug and fixed it twice,
      §1.4.
    - `select_vertically` and page motion never open. D26 says a selection stops at the page's start.
  - In `move_to_document_start`, a caret already at `page_start` with the fold closed gets the opening target.
    That gives "⌘↑ twice".
  - Vim's `k` is the same layout command once Vim drives pile-markdown commands at E5 (`parity.md` §1.4).
- **Why the property line and not the `---` line.** D26 says "the frontmatter's last line". Taken literally,
  that is the closing `---`, or the blank line after it that belongs to the block. Typing on either would break
  the frontmatter or add nothing. The last property line is where a reader looks and an editor types. The
  delimiter lines are still reachable once the block is open, since it is source.
- **Closing.** It is a consequence of the caret leaving.
  - Esc is left to the host by pile-editor's keymap (`ED/keymap.rs:16-17`), and Vim owns Esc
    (`P/vim.rs:56-58`). So pile-editor offers `MarkdownEditor::close_frontmatter(cx)`, which moves the caret to
    `page_start`.
  - Pile calls it on Esc when Vim is off, or in Vim Normal mode.

**e) The view, in pile-editor.**

- **Fold flag.** `View::folded: bool` is computed in `apply` (`ED/editor.rs:585-653`), `set_document`
  (`:489-504`) and `set_config`.
  - Recompute it only when the reveal would be recomputed: hold it while the pointer is down or text is being
    composed (`compute_reveal`, `:572-581`; the freeze at `:990-992`; the tail at `:1046-1062`).
  - So a click in the page closes the fold after the button comes up. Otherwise the clicked line would jump
    under the pointer mid-click: atomic-editor's click-reveal problem (`cm6-view.md` §6.3 item 2).
- **Layout.** When folded, `BlockPlan` marks every unit whose source lies before `page_start` as `collapsed`.
  - The plan's key gains `folded`, the way it carries `line_breaks` (`ED/layout.rs:367-375`). Those units are
    never shaped: give `lay_out_unit` an empty collapsed `DisplayUnit`, or treat collapsed slots as satisfied in
    `LayoutCache::layout`'s `missing` filter (`:673`). Today's `satisfies` would ask for them because
    `units_in` covers zero-height slots at its lower edge (`:447-451, 511-516`).
  - **The terminal line stays.** The document's final line break opens a line of its own (`ED/layout.rs:324-327`).
    A page that is all frontmatter has its caret at `doc.len() == page_start`, which is that line, in block 0.
    So a new, empty day page still has a caret row.
- **Heights.** On folding, `set_measured(0, folded_px)`: 0, or the terminal line's height.
  - Repeat it after `apply_reparse`, `rebuild` and `reestimate` whenever block 0 was re-estimated
    (`ED/heights.rs:242-293`). Otherwise one frame shows the estimate, which is Obsidian's "flicker when the
    properties appeared" (§1.4).
  - `HeightOracle::estimate` stays parse-only (I4). The fold is D26's declared exception, applied by the editor.
- **Hit tests.** A press above the first block gives `first_stop()` (`ED/editor.rs:1525-1526`). That must be
  `page_start` (§0 bug 1), which is what `e3/interaction.md:342-353` already assumed.
  - `bounds_for_range` inside the fold is `None`, because `rects` skips collapsed units (`ED/layout.rs:546`).
    The host's overlays (line ages, thread dots) therefore draw nothing there.
- **The viewport** needs no change. A zero-height block 0 may be in `vp.blocks`, but it lays out to nothing.
  Selection ends are never in it while it is folded.

**f) Scrolling while it opens and closes.**

- **Opening.**
  - The anchor is block 1, because zero-height blocks are skipped (§1.2). When block 0 grows by `H`,
    `resolve_scroll` gives `top_of(1) + offset`, so the page line stays where it was on screen. That is
    D26's "the scroll stays anchored to the line you were on".
  - The opening transaction is `scrolled()`, so `apply` queues `Autoscroll::Fit` on the caret
    (`ED/editor.rs:639-643`). Prepaint then scrolls just enough to show the caret with the 140 px margin
    (`:835-847`; `ED/viewport.rs:205-236`). That is "then the caret is scrolled into view".
  - At the top of a document the Fit has nowhere to go but 0, so the page moves down by up to `H`. Tests should
    assert both steps: the anchored line doesn't move before the autoscroll, and after it moves exactly as much
    as Fit asks.
- **Closing.**
  - If the view's top is inside the open block, the anchor is block 0. Collapsing it then lands the scroll at
    the page's top. When the scroll top is less than `H`, the page moves up by `H − scroll_top`, which is
    unavoidable without a negative scroll.
  - D26 asks for stability only when opening. The pointer freeze in e) makes the click case land after release.

**g) The shown, Obsidian-property block.**

- It is styled muted in the code font (`ED/style.rs:141, 160, 186`), with its delimiters shown faint (§1.2).
- Backspace at the page's start does nothing (the `merge_above` row in c), the same as at a document's start
  (B11).
- Typora is different: Backspace at the start of the front matter block turns it into a paragraph
  (`research/typora/source.md:301`). That case is out of reach here: the page's first block is never the
  frontmatter.

**h) What pile, the host, has to change.**

`parity.md` §3 covers the offsets. These items come from the fold:

- **Delete `hidden_lines` at `P/pad.rs:835-837`.** File line numbers now equal editor lines. A target line inside
  a folded block clamps to `page_start`, through the filter.
- **Ages.** Drop `ages.skip(frontmatter)` (`PC/doc.rs:96-97`). The frontmatter's ages exist but are never drawn
  (`bounds_for_range` returns `None`).
- **Vim.**
  - `gg` goes to the page start, through the `doc_start` change.
  - `O` on the page's first line opens a line at `page_start`. Obsidian had to fix this case
    (`OH/Release notes/v1.5.0.md:59`).
  - `/` search must search from `page_start`: today `vim.rs:1816` searches the text it is given, which will be
    the whole file. Without that, a match in `created:` would be clamped to the page's start. The same rule
    applies to find, at E7 (D26 "find doesn't match inside it").
- **A new day page.** `parity.md` §1.2 proposes opening a day page as `Page::day(date).text()` from the first
  frame. That text is all frontmatter, folded, with the caret on its terminal line. It needs the "terminal line
  stays" rule in e). If pile instead inserts the frontmatter on the first keystroke (`PC/doc.rs:348-371`), it
  has to go through `apply_external`:
  - The caret maps past it.
  - The block arrives folded with height 0.
  - Undo takes back only the typed text.

### 1.4 Typora and Obsidian evidence

**Typora**

- Front matter is a block in the document, a `pre.md-meta-block` in a smaller font with a grey background
  (`research/typora/style.md:139-144`).
- `---` typed at the top of a file opens one (`style.md:549`; `source.md:276`).
- Backspace at its start makes it a paragraph (`source.md:301`).
- It never hides front matter [INFERENCE: no option for that among the settings read in `style.md`].

**Obsidian**

- **Display modes.** "Properties in document" can be Visible (the default), **Hidden** (only in the Properties
  side panel), or **Source** (plain YAML) (`OH/en/Editing and formatting/Properties.md:65-71`). Hidden is the
  nearest thing to pile's fold, but it can't be reached from the editor. Pile's ↑ can reach it.
- **Moving between the editor and properties.**
  - The arrow keys move from the editor into the properties editor at the note's first line. Version 1.4.9
    fixed "the arrow keys would jump from the editor to properties editor even if the cursor isn't on the first
    line of the file" (`OH/Release notes/v1.4.9.md:18`), and 1.4.10 fixed it again (`v1.4.10.md:45`).
  - 1.4.4 fixed being unable to use ↑ and ↓ while the frontmatter was showing (`v1.4.4.md:30`).
  - From the inline title, ↓ goes to the editor when there are no properties, or when they are hidden
    (`v1.4.14.md:19`, `v1.7.md:57`, `v1.8.8.md:27`).
  - Inside properties: ↑ and ↓ move between properties, Esc focuses a property, and ⌥↓ jumps to the editor
    (`Properties.md:93-119`).
- **Other edge cases Obsidian had to fix.**
  - Vim `O` on the first line of a file with properties put the cursor in the wrong place (`v1.5.0.md:59`).
  - Word and character counts now ignore frontmatter (`v1.5.0.md:49`).
  - `Home` and `End` didn't always reach the top and bottom (`v1.5.8.md:12`).
  - The properties list flickered when moving between notes (`v1.11.md:34`).

Each of these becomes a test below.

### 1.5 Tests

pile-markdown tests are pure; pile-editor tests run headless GPUI (`ED/tests.rs`); pile tests are flows.

**pile-markdown**

- **Folding:**
  - `own_frontmatter_folds_and_others_show`: `id` plus `created` folds; `id` plus `created` plus `tags` shows;
    a non-ULID `id` shows (Dendron); no predicate shows.
  - `the_fold_is_open_exactly_while_a_selection_end_is_inside`.
  - `page_start_includes_the_blank_lines_after_the_closing_line`: `---\nid: …\n---\n\n\nbody` gives the start
    of `body`. With a BOM it is the same, shifted by the BOM's three bytes.
- **Protection** (each case leaves the bytes and the selection unchanged, `None` where it is a command):
  - ← at the page start.
  - ⌥⌫, ⌘⌫ and ⌃T at the page start.
  - ⌘⇧↑, and ⇧↑ on the first row.
  - A pointer selection whose anchor is at y < 0.
  - `set_selection(0..5)` from the host. It is clamped to `page_start..`.
  - `replace_text_in_range(Some(0..3))` from the input method. Suppressed.
- **Page-start edges:**
  - `select_all_takes_the_page_when_folded_and_everything_when_open`.
  - `backspace_at_the_page_start_merges_nothing`, for both the folded and the shown case (the `merge_above`
    fix).
  - `typing_at_the_page_start_inserts_after_the_frontmatter`, checking that `ChangeSet::filter` keeps the
    insertion at the edge.
- **Opening:**
  - `up_on_the_first_row_opens_with_the_caret_on_the_last_property_line`.
  - `up_on_the_second_row_of_a_wrapped_first_paragraph_moves_a_row` (Obsidian 1.4.9/1.4.10).
  - `cmd_up_twice_opens`.
  - `shift_up_and_page_up_never_open`.
  - `down_past_the_closing_line_folds`.
- **Undo and external edits:**
  - `undo_of_an_edit_made_inside_reopens`. Undo skips the filter.
  - `an_external_change_inside_a_folded_frontmatter_applies_and_it_stays_folded`.
  - `an_external_change_that_adds_a_key_shows_the_block`.

**pile-editor**

- **Geometry:**
  - `a_folded_frontmatter_has_no_height_from_the_first_frame`. Block 0's height is 0 at the first prepaint and
    no frame paints it (Obsidian 1.11's flicker).
  - `a_frontmatter_only_document_has_a_caret_row_at_its_end` (new day page).
  - `click_above_the_page_lands_at_the_page_start` (`e3/interaction.md:417`).
- **Scrolling:**
  - `opening_keeps_the_page_line_then_scrolls_the_caret_in`. Test it at scroll 0 and scrolled: record
    `bounds_for_offset(page_start)` before; after open, the line has moved by exactly Fit's delta, or 0 when the
    caret was already in view.
  - `folding_back_keeps_the_caret_on_screen`.
- **Freezes:**
  - `a_click_in_the_page_folds_after_release_not_during_it`, using the `FREEZE_TAIL` clock.
  - `composition_never_starts_inside_a_folded_frontmatter`.
- **Host-facing:**
  - `bounds_for_range_inside_the_fold_is_none`.
  - `shown_frontmatter_delimiters_are_drawn_faint`.

**pile flows**

- `a_day_page_opens_with_its_frontmatter_out_of_sight`. This is the parity row, and it ports today's
  `Doc`-split flows.
- `select_all_and_copy_takes_the_body_only`.
- `vim_gg_and_O_stay_on_the_page`.
- `vim_search_never_matches_in_the_frontmatter`.
- `opening_at_a_file_line_inside_the_frontmatter_goes_to_the_page_start`.
- `a_note_with_obsidian_properties_shows_them_muted`.

**E7** gets `find_never_matches_inside_a_folded_frontmatter`.

## 2. Source mode (D18, E5 item 3)

### 2.1 What "what pile shows today" is

- **Font.** "One monospaced family for everything on the page: every character is the same width, so the
  column is a count of characters and Vim's block caret is one cell" (`P/style.rs:72-75`). The family is
  Iosevka, else Menlo (`:95-97`).
- **Styling.** "Every character stays visible; structure is shown with weight, colour and quiet markers"
  (`P/markdown.rs:1-2`). "Markers are quiet; nothing changes size" (`P/style.rs:240`).
  - Markers are faint (`:249`).
  - Headings are bold and in the accent colour (`:251-256`).
  - Code blocks have a faint background tint (`:274-278`).
  - Frontmatter is muted (`:294`).
  - Highlights get their background colours (`:306-309`).
- **Layout.**
  - A wrapped list item or quote continues under its text, not under its marker. This is the
    `WrappingIndent::Markdown` patch (`P/pad.rs:353-354`; `vendor/README.md` row 13;
    `GB/input/editor/display_map/text_wrapper.rs:34-50`), tested by
    `crates/pile/tests/indent.rs::a_wrapped_list_item_hangs_under_its_text` (`:56-89`).
  - Indent guides run beside nested items (`vendor/README.md` row 14; `indent.rs:11-43`).
  - There are no line numbers and no folding (`P/pad.rs:355-357`).
- **Typora differs.** Typora's source mode keeps the **same proportional body font** and the same width
  (`research/typora/hands.md:252-253`; `typora.md:166-170`). Pile's source mode is today's look instead, as
  D18 says.

### 2.2 Why source mode belongs in `pile_markdown::Config`, not a view flag

Four mechanisms show the prefix and markers differently, and three of them live in pile-markdown:

| Mechanism | Page mode | Source mode | Where |
|---|---|---|---|
| Caret floor | `content_start` = after the container prefix; the caret never stands in `- ` or `> ` | line start: the prefix shows, so `-` must be editable | `PM/commands/mod.rs:38-42` and every motion site (§2.3 c) |
| Hidden lines | a setext underline and a delimiter row are skipped by motion | stops like any line | `PM/commands/mod.rs:44-63, 101-109` |
| Inline decorations | block markers, fences outside the caret, link URLs and the prefix gap are hidden; task markers become a checkbox widget | all marked: markers as `Marker`, URLs as `Url`, `[ ]` as text | `PM/decoration.rs:147-221` |
| Collapsed lines and estimates | `parse_hidden` lines take no height; the oracle drops the prefix and markers | every line has a height; markers count | `PM/decoration.rs:633-653`; `ED/conceal.rs:270`; `ED/heights.rs:89-126` |
| Soft-break joins (`LineBreaks::Joined`) | lines of a paragraph flow as one | one row per source line: source shows lines as written | `PM/decoration.rs:594-628` |
| Prefix in the conceal map | always hidden, "whatever `hidden` says" | not hidden: prefix length 0 | `ED/conceal.rs:43-45, 59` |

`Config::line_breaks` is the precedent: a display choice that commands must also read, kept in the state's
config. `set_config` already re-estimates and relayouts when it changes (`ED/editor.rs:533-547`), and the plan
cache is keyed by it (`ED/layout.rs:367-375`).

- **Proposal.** `Config::mode: ViewMode { Page, Source }`, with `Page` as the default. Name to be decided.
- **What reads it:** every row of the table above, `BlockPlan::is_for`, `HeightOracle` (a field, like
  `line_breaks`, `ED/heights.rs:56-58`), and the element.

### 2.3 What source mode changes, layer by layer

**a) Decorations: "reveal everything".**

- In `InlineDecorations::for_lines` (`PM/decoration.rs:118-223`), source mode turns each `hide` into a `mark`:
  - block markers, frontmatter delimiters and fences become `InlineStyle::Marker`;
  - a link URL becomes `Url`;
  - the task marker is plain text marked `Marker`, with no checkbox widget;
  - the prefix-gap pass (`:200-221`) is skipped, because indentation shows as its own spaces.
- This is cheaper and simpler than putting every span into `Reveal::spans`. Revealing everything is a property
  of the mode, not of the selection.
- `Reveal` keeps computing for the caret, but nothing reads it in source mode.

**b) Layout and paint.**

- Prefix length is 0 in `display_lines`. `collapsed` is false: `parse_hidden` is not consulted
  (`ED/conceal.rs:248-273`).
- `gutter()` returns `None`, so bullets and numbers are text (`ED/layout.rs:828, 884-906`).
- The element draws no quote bars (`ED/element.rs:378-379`), no rule line (`:381`) and no checkbox (`:416`).
- **Code blocks.** The card background stays as the code tint, with the source style's `code_padding`
  (see the style below).
- **Tables and diagrams** stay source. E6's grid and D28's diagram are block widgets, and source mode makes
  none (`PLAN-editor.md:853`).
- **The fold stays folded in source mode.** That is "what pile shows today": `Doc` hides pile's frontmatter
  today. It also keeps ⌘A, Delete from reaching the `id`, and ↑ opens it as in page mode. Main or Sahil may
  prefer source mode to show everything, as Typora's does (§4).

**The hanging indent is the one real piece of work.**

- GPUI wraps with no indent:
  - `shape_text` takes only a wrap width (`GP/text_system.rs:750-756`).
  - `WrappedLine::paint` draws every row from one origin x (`GP/text_system/line.rs:460-487`).
  - `LineWrapper::wrap_line` has `IndentAdjustment`, but `shape_text` doesn't expose it
    (`GP/text_system/line_wrapper.rs:16-27, 52-57`).
- Page mode gets the hang for free: the prefix is hidden and the unit's `inset` is the nesting depth
  (`ED/style.rs:172-178`), so every row starts under the text.
- **Recommendation for source mode:** draw the shown prefix as a text fragment in the gutter.
  - Shape a unit's container prefix separately as a small `ShapedLine`, painted at `inset − width`, the way
    page mode paints a bullet gutter (`ED/element.rs:398-401`).
  - The shaped `WrappedLine` holds only the text after the prefix. With `inset` = the prefix's width, every
    row hangs under the text.
  - Unlike page mode's `Gutter::Marker`, the fragment is **caret text**:
    - `row_box`, `hit` and `range_rects` map positions `< prefix` to x inside the fragment on row 0 (D11's
      `LineFragment::Element` idea, `PLAN-editor.md:413-414`);
    - motion uses the line-start floor (c).
  - Iosevka and Menlo are monospaced, so "inset = prefix width" also keeps nested items aligned by column.
- **Fallback:** no hang in source mode at E5. That loses `vendor/README.md` row 13's behaviour, and
  `indent.rs:56-89` would have to run in page mode only.
- **Indent guides** (row 14 of `vendor/README.md`): page mode has none, and today's look does. Either draw them
  in source mode from `LineStyle::list_depth` at the bullet columns, or drop them. This is a decision (§4). The
  pure test at `indent.rs:11-43` exercises gpui-base's `indent_guide_depths`, which is deleted with the vendor
  patch.

**c) Commands: two floors.**

- **`content_start`** stays the **structure** floor in both modes. Enter, Backspace, Tab and the inline format
  toggles decide "at the text's start" with it (`PM/commands/structure.rs:29, 190, 668`;
  `PM/commands/inline.rs:262, 348, 386`). So row 14's "same bytes" holds by construction for a caret in the
  text.
- **A new `caret_floor(state, line)`** returns `line.from` in source mode and `content_start` in page mode.
  The motion and selection sites use it:
  - `step` (`PM/commands/mod.rs:77-108`) and word motion (`:163-187`);
  - `paragraph_start` (`:236`) and `next_paragraph_start` (`:282`);
  - `doc_start` (`:330`);
  - `word_at`, `line_at` and `select_line` (`:367, 382, 394`);
  - `char_before` and `char_after` (`:468, 492-495`);
  - layout motion's column and line boundary (`PM/commands/layout.rs:101, 118, 165`);
  - `DocLayout::estimate` and `first_stop` (`ED/editor.rs:1474-1487`).
- `hidden_line` returns false in source mode.
- **A caret inside the prefix** only exists in source mode. `e2/structure.md:37` already gives its rule: Enter
  inserts a plain line break (Zed's `test_newline_unordered_list_continuation` case 8: `ˇ- item` gives a blank
  line above, `-ˇ item` gives `-\nitem`). Row 186 of the Backspace table (`>   |` → `> |`) is marked
  "as-is (source mode)" (`e2/structure.md:449`).
  - **This is not implemented.** `structure::enter` has no source-mode branch. It is needed, with the
    structure.md rows as tests.
  - Backspace inside the prefix is a plain ⌫: `pos != start`, so it falls to `plain()`
    (`PM/commands/structure.rs:668-671`).
- **Table cells.** `type_in_cell` escapes a typed `|` and folds line breaks (D17). In source mode, typing
  should write what you type. Recommendation: skip `type_in_cell` for typing and paste in source mode, but keep
  Tab and Backspace's cell rules (row 14 says Tab must match).

**d) Style.** Pile supplies a second `EditorStyle` for source mode: today's look mapped onto the fields at
`ED/style.rs:45-91`.

- **Fonts and sizes:**
  - `font_family = code_font_family =` the page family.
  - `heading_sizes = [body; 6]`, `heading_line_height = line_height`, `code_size = body_size`.
- **Geometry:** `indent = 0`, since indentation shows as text. `code_padding` small or 0, so columns match.
- **Colours:** `heading` is the accent colour, `marker` the faint colour, and the muted and highlight colours
  as today.
- **Swapping styles.** Swapping the style bumps the epoch (`ED/editor.rs:517-524`), which keys every unit
  layout.
- **Page mode's font at E5** is a separate choice. Pile is all Iosevka today, and Sahil's Typora theme, xydark,
  uses Iosevka (`P/style.rs:95-96`). If page mode keeps it, the two modes differ only in sizes and marker
  visibility.

### 2.4 The toggle: keeping the caret and the scroll exactly

The API is one call, because the editor needs its layout from before and after the switch:

```
MarkdownEditor::set_view_mode(mode: ViewMode, style: EditorStyle, cx)
```

It does the following, in order:

1. **Take the top row.** From the current layout, find the first visual row whose bottom is below
   `scroll_top + ANCHOR_PROBE`. Take its first caret stop `pos` and `dy = row_top − scroll_top` (which is
   negative when the row is partly above the view). `ScrollState::Bottom` stays `Bottom`.
2. **Reconfigure.** `set_config(mode)` reconfigures the state and re-estimates the heights, the existing path
   for `line_breaks` (`:533-547`). Then `set_style(style)` bumps the epoch.
3. **Selection:**
   - **Page → source:** nothing to do. Every caret position the page allows exists in source, which has no
     hidden runs.
   - **Source → page:** move each range end that the page can't hold:
     - in a prefix, to `content_start` (`Assoc::After`);
     - on a collapsed line (an underline or a delimiter row), to the end of the line above.

     Use `select` with no history step. Selection-only changes are not text edits; whether they belong in
     `undo_selection` is not material here.
   - Clear `goal_x`. It is in pixels of the old layout (`PM/selection.rs`; D5).
4. **Scroll.** Queue `AutoscrollRequest { pos, assoc: After, strategy: Autoscroll::Keep { dy } }`. This is a
   new strategy that puts the row holding `pos` at `dy` from the top. Prepaint resolves autoscrolls with fresh
   layout: it lays out `pos`'s unit and reads its `row_box` (`ED/editor.rs:835-847`). Resolve `Keep` as
   `rect.top − dy`, clamped to the bottom.
   - This is Zed's "autoscroll requests are data" (D12) and Typora's 1.13 fix (`releases.md:110-113`).
   - Do **not** also scroll the caret into view. Typora keeps the scroll, not the caret
     (`research/typora/hands.md:258`), and row 13's gate is about the top line.
   - The existing unit anchor (`UnitAnchor`, `ED/viewport.rs:162-170`) can't do this alone. It anchors a
     unit's start plus pixels, and the row inside a wrapped unit changes when the font changes.
5. **Repaint.** `cx.notify()`. `SelectionChanged` is emitted only if step 3 moved something.

**Undo across modes.** An undo in page mode can restore a selection-before recorded in source mode, possibly
inside a prefix. Undo skips filters, so `apply` runs the same normalisation as step 3 whenever the mode is
`Page`. That costs one `line_prefix` per range end.

**Private mode** (D25) must keep working in both modes. It swaps words for made-up words of the same byte
length, so markers are untouched [INFERENCE from `PLAN-editor.md:649`]. `parity.md` §1.10 covers carrying it
over.

### 2.5 Tests

- **Row 12** (`typora-bugs.md:41`). `source_mode_twice_returns_the_same_selection`: (anchor, head, assoc) are
  equal after two toggles, for:
  - a caret inside a revealed `**bold**`;
  - a caret at a list item's text start with `Assoc::After`;
  - a caret in a table cell;
  - a caret on a fence line while the fence shows;
  - a range across a heading and a list.

  Also `source_to_page_moves_a_caret_out_of_a_prefix_only`: carets in `- ` and on a setext underline move to
  the documented place, others don't. And `goal_x_is_cleared_by_the_toggle`.
- **Row 13** (`:42`). `the_top_line_keeps_its_y_across_the_toggle`. Use a fixture with H1–H3, a nested list, a
  table, a fenced block, a paragraph wrapped over 6 rows, and an image line. Put the top at each of:
  - a block start;
  - the 4th row of the wrapped paragraph;
  - the middle of the nested list, which is one block;
  - partly above a heading.

  After the toggle, `bounds_for_offset(pos).top` is within 0.5 px of where it was, in both directions. Also
  `at_the_bottom_it_stays_at_the_bottom`. Near the end of a document that gets shorter, the clamp is
  documented and asserted.
- **Row 14** (`:43`). `structure_tables_give_the_same_bytes_in_source_mode`. Run every Enter, Backspace and Tab
  table test in `PM/commands/structure/tests.rs` (and the table key tests) twice, with
  `ViewMode::{Page, Source}`, and assert the same document and selection. Add source-only tests:
  - `enter_in_a_prefix_is_a_plain_line_break` (structure.md:37, both of Zed's case 8 strings);
  - `backspace_in_a_prefix_deletes_one_character`;
  - `typing_a_pipe_in_a_table_row_writes_a_pipe`.

  Flow: `lists_continue_and_end_themselves` in both modes (`parity.md` §7).
- **Layout:**
  - `source_mode_shows_every_marker_and_hides_nothing`: the display text equals the source per line.
  - `source_mode_has_no_collapsed_lines_and_one_row_per_source_line`, with `LineBreaks::Joined` set.
  - `a_wrapped_list_item_hangs_under_its_text_in_source_mode` (`indent.rs:56-89` in source mode).
  - `the_caret_can_stand_before_a_bullet_in_source_mode`.
  - `heights_estimate_with_markers_in_source_mode`: the oracle's estimate is within one row of the measured
    height on the fixture.

## 3. Paste: rows 56 and 102

Pile today:

- `MarkdownEditor::paste` tries a table cell (`type_in_cell`), then one URL over a selection
  (`inline::paste`). Otherwise it calls `replace_selection(text)` as its own undo step
  (`ED/editor.rs:1205-1220`).
- The clipboard is read as text only (`:1171-1174`). Images are captured by pile first (`parity.md` §1.8).
- `replace_selection` inserts bytes verbatim (`PM/state.rs:263-271`).
- The only normalisation anywhere is `type_in_cell` folding line breaks to a space
  (`PM/commands/table.rs:691-695`).

### 3.1 Row 102: control and zero-width characters (`typora-bugs.md:166`)

| Tool | Line breaks in a paste | Controls and invisibles |
|---|---|---|
| Typora 1.2 | [INFERENCE: not stated; its "Default Line Ending" setting is LF, Windows/Linux only, set from Edit → Line Endings on a Mac, `research/typora/style.md:309`] | "Strip invisible control characters when paste into Typora" (`research/typora/releases.md:249`); which characters is not stated |
| CodeMirror 6 | every insertion splits on `/\r\n?\|\n/` (`CM/state/src/change.ts:3`); paste goes through `state.toText` (`CM/view/src/input.ts:466-468`) | kept in the document; drawn as placeholders by `highlightSpecialChars`, whose default set is C0 except `\t`, DEL, C1, U+00AD, U+061C, U+200B, U+200E/F, U+2028/9, U+202D/E, U+2066/7/9, U+FEFF, U+FFF9–FFFC (`CM/view/src/special-chars.ts:31`); **not** ZWNJ, ZWJ, U+2060 or NBSP. Hosts can strip in `clipboardInputFilter` (`input.ts:467`) |
| Zed | `\r\n\|\r` normalised on every edit (`Z/text/src/text.rs:48-49`); the file's ending is restored on save | kept; `is_invisible` covers C0 except `\t\n\r`, C1, whitespace other than U+3000, and format characters (`Z/editor/src/display_map/invisibles.rs:36-48`); drawn as control pictures or a fixed-width space, except characters that are part of a combining sequence (`:51-62`) |
| MarkText | `data.text.replace(/\r\n?/g, '\n')` before any paste logic (`MT/clipboard/paste.ts:625-627`) | not stripped [scout: grep of `MT/` found only its own U+200B seed] |
| Obsidian | [INFERENCE: CM6's behaviour; nothing in `OH`] | [INFERENCE: CM6's] |

**Why a blanket strip is wrong.**

- ZWJ (U+200D) joins emoji sequences. Pile's motion and deletion step over extended grapheme clusters, but
  its tests use modifier and flag sequences (`PM/commands/tests.rs:95, 196-198`), not a ZWJ sequence; add one.
  MarkText tests a ZWJ family (`MT/…/graphemeDelete.spec.ts:27`).
- ZWNJ (U+200C) is required in Persian and used in Indic scripts [INFERENCE: Unicode general knowledge].
- The bidi controls are needed for mixed RTL and LTR text.
- NBSP is a visible space.

**Recommendation.** One pure function, `pile_markdown::commands::clean_paste(text, line_break) -> Cow<str>`.

- **Where it runs.** `MarkdownEditor::paste` calls it before the three-way dispatch, for ⌘V and ⇧⌘V alike, and
  for drops (`Input::Drop`).
- **Where it does not run.** Typing, input-method commits, `apply_external` and file loads stay verbatim (I1).
- **What it does:**
  1. **Line breaks.** CRLF, lone CR, U+2028 and U+2029 become `line_break_at(doc, pos)`, which is the
     document's own ending (`PM/commands/mod.rs:589-597`), not always LF.
     - pile-markdown stores inserted line breaks verbatim (`PM/change/tests.rs:383-386`), and its commands insert
       the document's own ending, so CRLF files stay CRLF (`line_break_at`). Row 121's gate is a CRLF
       round-trip. An LF paste into a CRLF file would mix the endings.
     - U+2028 and U+2029 are not line endings in CommonMark or in pile's `LF_CR` metric (D2), so in a line
       they would be an invisible mid-line character. They arrive from rich-text sources [INFERENCE], so treat
       them as the line breaks they mean. This is the one choice that goes beyond CM6 and Zed, which show them.
  2. **Remove** U+0000–0008, U+000B, U+000C, U+000E–001F, U+007F and U+0080–009F. Keep `\t`. That is
     Typora 1.2's "invisible control characters" [INFERENCE on the set] and CM6/Zed's control set, minus what
     is legitimate.
  3. **Drop** a U+FEFF at the very start of the paste, from a copied file with a BOM. Keep it anywhere else.
  4. **Keep** U+200B–200F, U+2060, U+202A–202E, U+2066–2069, U+00A0 and U+00AD.
     - Drawing them as placeholders, as CM6 and Zed do, is a separate later item. Pile-editor draws nothing for
       them today, and files can contain them regardless of paste.
  5. **Cost.** One scan, returning `Cow::Borrowed` when nothing changes. Row 103 requires a 1 MB paste within
     the keystroke budget (`typora-bugs.md:167`; `parity.md` §6).
- **What it changes for the caret.** The caret after a paste lands after the cleaned text, and the paste stays
  one undo step (`ED/editor.rs:1214`).

**Tests:**

- Removal and keeping:
  - `a\0b\x07c\x7fd\u{85}e` pastes as `abcde`.
  - `\t` is kept.
  - A ZWJ family emoji is byte-identical after the paste.
  - Persian `می‌خواهم` keeps its ZWNJ.
  - A U+200B mid-text is kept.
  - A U+FEFF at the paste's start is dropped, and one mid-text is kept.
  - Bidi controls and NBSP are kept.
- Line breaks:
  - `a\r\nb` into an LF document writes `a\nb`.
  - `a\nb` into a CRLF document writes `a\r\nb`.
  - U+2029 becomes a line break.
- Paths:
  - ⇧⌘V cleans too.
  - A table-cell paste is cleaned, then folds its line breaks to a space.
  - `clean_paste` returns `Cow::Borrowed` for clean input (an allocation check).
- Properties: idempotent, and every kept character appears in order.

### 3.2 Row 56: multi-line paste into a list item (`typora-bugs.md:100`)

Today `- ‸` plus `- a\n- b` writes `- - a\n- b`. The E5 gate is that it makes siblings.

| Tool | What a multi-line plain paste into a list item does |
|---|---|
| Typora | parses the text as Markdown blocks and splices them in by splitting the current block; the first and last pasted paragraphs merge with the text around them; pasted list items are grouped into lists (`research/typora/source.md:415-424`, Typora's JS L45998, L46024-46065, L46305-46329) [exact indent rules: INFERENCE, the JS at L46305 was not read] |
| CodeMirror 6 | `doPaste`: one line per range when the line count equals the range count, linewise pastes at line start, otherwise `replaceSelection(text)`, verbatim (`CM/view/src/input.ts:466-493`); `lang-markdown`'s commands are Enter and Backspace only (`insertNewlineContinueMarkup`, `CM/lang-markdown/src/commands.ts:98-185`; `deleteMarkupBackward`, `:238`), with no paste rule |
| Zed | `do_paste` inserts verbatim, then re-indents by the copied text's original indent columns when `auto_indent_on_paste` is on (`Z/editor/src/clipboard.rs:60, 93-99, 103-159`); the only Markdown paste rule is a URL over a selection (`edit_for_markdown_paste`, `:713`); no list-marker knowledge [INFERENCE] |
| MarkText | `tryMergeListPaste` (`MT/clipboard/paste.ts:294-370`): a pasted list whose kind and marker match the caret's item folds its **first item's text in at the caret** and inserts the rest as **siblings after the item**; the tail of the item is sewn onto the last pasted line; tasks never fold; a different marker falls back to a normal paste. Tests at `MT/clipboard/__tests__/pasteListMerge.spec.ts:89-152`: `- a` with `- x\n- y` gives `- ax\n- y`; an empty item with `- Item 1..3` gives three siblings in order; an ordered list into an empty middle item renumbers |
| Obsidian | no documented rule (`OH`); [INFERENCE: CM6 verbatim] |

**Recommendation.** A pure command, `structure::paste_text(state, text) -> Option<TransactionSpec>`, called
after cleaning and before the `replace_selection` fallback. It applies when all of these hold:

- the cleaned text has a line break;
- there is one range;
- the caret's line has a container prefix (a list item, a quote, or both);
- the caret is not in code, HTML, frontmatter or a table cell (`type_in_cell` comes first).

The insertion is built from what ⇧⏎ and Enter already insert:

1. **Each pasted line break** becomes `lb` plus `continuation(pieces)`, exactly ⇧⏎'s insertion
   (`PM/commands/structure.rs:307-321`, `continuation` `:116-128`). Continuation lines then sit at the item's
   content column, inside the quote.
   - Verbatim insertion works only for plain paragraph lines, through CommonMark's lazy continuation. A pasted
     blank line, or a line starting with `#`, `>` or `-`, would leave the item.
2. **Blank pasted lines** get only the trimmed quote prefix, never trailing spaces (`trimmed`, `:130-133`).
3. **List lines in the paste.**
   - When the caret is in a list item and the paste's first line is a list item, that first marker is dropped:
     its text goes in at the caret. With the caret in an empty item, that is the gate:
     `- ‸` + `- a\n- b` → `- a\n- b`.
   - Each later top-level pasted item becomes a **sibling**: its marker is replaced by the item's next bullet
     (`next_bullet`, `:93-114`), and the ordered items after it renumber (`renumber_after`, `:611-612`).
   - A pasted task keeps its own box state.
   - Pasted nested items keep their indentation relative to the paste's top level, rebased onto the sibling's
     content column.
   - This is MarkText's rule, which has tests, written as ⇧⏎ and Enter. Pile's rule does one thing
     differently: siblings take the list's marker even when the pasted marker differs. In CommonMark a
     different bullet character starts a new list, so keeping `*` inside a `-` list would split it. MarkText
     declines to merge in that case.
4. **The text after the caret** stays after the last pasted line (MarkText's `sewTail`). It falls out of the
   insertion with no extra step.
5. The caret goes to the end of the pasted text. The paste is one undo step (`Isolate::Full`, as now).
6. **⇧⌘V** follows the same rule. In pile, "plain" means only "don't make a link" (`inline::paste`). Where the
   bytes go is not formatting, and a three-line paste into a quote should stay in the quote. **Source mode**
   follows it too, in the spirit of row 14.

**Tests** (pure, with `|` marking the caret):

- Items:
  - `- |` + `- a\n- b` gives `- a\n- b|`.
  - `- x|` + `a\nb` gives `- xa\n  b|`.
  - `- a|cd` + `- x\n- y` gives `- ax\n- y|cd`.
- Numbers and tasks:
  - `1. |` + `1. a\n2. b`, followed by `2. c`, gives `1. a\n2. b|\n3. c`.
  - `- [ ] |` + `- [ ] a\n- [x] b` gives two sibling tasks, the second checked.
- Nesting:
  - `  - x|` + `a\nb` indents the continuation to the nested content column.
  - `- |` + `- a\n  - n\n- b` keeps `n` nested under `a`.
- Quotes and blank lines:
  - `> - |` + `a\n\nb` gives `> - a\n>\n>   b`, with no trailing spaces.
- Fall-throughs:
  - A pasted marker that differs (`*`) is still a sibling with `-`.
  - Pasting in a fence, a table cell or the frontmatter is unchanged.
  - A single-line paste is unchanged.
  - A selection inside an item is replaced, then the same rule applies.
- Modes and undo:
  - ⇧⌘V gives the same bytes.
  - Source mode gives the same bytes.
  - One ⌘Z takes it all back.
- Property: after the paste, the parse's item count equals the old count plus the pasted top-level items, less
  one when the first one folded in.

## 4. Decisions for Main and Sahil

1. **D26 caret target.** "The frontmatter's last line" read as the last property line, not the closing `---`
   (§1.3 d).
2. **Pages that are pile pages plus other keys** are shown after E5 (§1.1). This is D26's rule, but it changes
   what some pages show.
3. **Source mode and pile's frontmatter.** Recommended: it stays folded and protected (§2.3 b). The alternative
   is Typora's way, which shows everything.
4. **Source mode's hanging indent:** the gutter-text fragment (recommended) or no hang at E5. **Indent guides:**
   draw them or drop them (§2.3 b).
5. **Typing in a table row in source mode** writes raw `|` (recommended), with Tab and Backspace cell rules
   unchanged (§2.3 c).
6. **Row 102:** line breaks become the document's ending, and U+2028 and U+2029 become line breaks (§3.1).
7. **Row 56:** siblings take the list's own marker even when the pasted one differs. The rule applies to ⇧⌘V
   and to source mode (§3.2).
