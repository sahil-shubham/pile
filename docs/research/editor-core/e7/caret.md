# E7 caret: its size and place in every context

Sahil's report: "The caret looks thin in normal mode, empty line or end of line." The caret now sits on text of
several sizes: body, headings (2, 1.5, 1.25 em), code, table cells, script atoms (0.75 em), inline formulas, lines a
tall formula raised, empty lines and line ends. It has two shapes: the bar (Insert) and the block (Vim Normal).

This note measures the caret in four editors on this Mac, reads the sources of the rest, judges each option per
dimension, and records what was built. Everything was measured on 2026-10-24 (macOS 27, a 1x display) with
scratch documents under `/tmp/caret`. Pixels are window pixels. "Letters" is the ink of the line's glyphs: the
cap or ascender top down to the descender bottom. Reasoning that wasn't measured is marked [INFERENCE].

## 0. The bug

In Vim Normal mode the block's width came from `rects_for_range(head, next)`. At a line's end or on an empty line,
`head == next`, and the `from == to` branch returns a rect 1 px wide (`editor.rs` `rects_for_range`). The block
then painted 1 px wide at 50 % of the accent (`element.rs`, before this change). That is a faint hairline: the
orchestrator measured one column at rgb(81, 100, 122) in a capture.

A probe of pile-editor before the fix used pile's page: Iosevka 16 px, line height 1.65, and headings at 2, 1.5 and
1.25 em with line height 1.4.

| Context | Row height | Bar (w × h) | Block (w × h) |
|---|---|---|---|
| H1, 32 px | 45 | 2 × 38 | 16 × 38 on a letter, **1 × 38 at the end** |
| H2, 24 px | 34 | 2 × 28 | 12 × 28 |
| H3, 20 px | 28 | 2 × 24 | 10 × 24 |
| Body | 26 | 2 × 19 | 8 × 19, **1 × 19 at the end** |
| In a code span | 26 | 2 × 19 | 8 × 19 |
| Empty line | 26 | 2 × 19 | **1 × 19** |
| Code block line | 26 | 2 × 19 | 8 × 19, **1 × 19 at the end** |
| Table cell | 26 | 2 × 19 | 8 × 19 |
| Beside a `<sup>` atom | 26 | 2 × 19 | 8 × 19 |
| Line raised by a tall formula | 49 | 2 × 19, centred | 8 × 19, **1 × 19 at the end** |

The bar's y is its row's centre in every case, and the line's glyphs are centred the same way
(`atom::baseline`). So the caret and the letters agree even on the raised line.

## 1. References

### 1.1 TextEdit (NSTextView)

Measured in a rich-text document converted from HTML with `textutil`, in dark mode. The caret is the system accent,
rgb(0, 111, 249).

| Context | Width | Height | y (caret / letters) |
|---|---|---|---|
| H1, Helvetica Bold 32 pt, end | 2 | 38 | 100–137 / 107–137 |
| H2, Helvetica Bold 24 pt, end | 2 | 30 | 159–188 / 165–187 |
| Body, Helvetica 16 pt, end and mid-line | 2 | 20 | 208–227 / 211–226 |
| Inside a Menlo run on that body line | 2 | 19 | 208–226 |
| Empty line, Helvetica 16 pt | 2 | 19 | |
| Menlo 16 pt line, end | 2 | 20 | 278–297 / 281–293 |
| A 16 pt line holding one 40 pt word, beside the 16 pt text | 2 | **48** | 100–147 |
| A 16 pt line holding `x²` and `H₂O` | 2 | **29** | (a plain line: 19) |

- **Width:** always 2 px. At a fractional x the 2 px of cover spread over three columns (half, full, half).
- **Height:** the line fragment, which is the font's line height (ascent, descent and leading) of the tallest run
  on the line. The caret runs from above the capitals down to the descenders. On a line that mixes sizes it is the
  big run's height even beside the small text. A superscript or subscript raises the line, and the caret with it.
  Paragraph spacing is not included.

### 1.2 Typora 1.x (WebKit contenteditable)

Measured with the Night theme. Body text is Helvetica Neue 16 px with a 26 px line height (`night.css:44, 94`).
H1 is Lucida Grande 40 px on 44 px (`:109, 120-122`). H2 is 26 px on 30 px (`:130-132`). The caret takes the text's
colour (rgb(174, 183, 190) on body text, rgb(217, 217, 217) on headings). Typora's own CSS only sets `caret-color`
(`TypeMark/style/themes/github.css:383-385`); WebKit draws the caret.

| Context | Width | Height | y (caret / letters) |
|---|---|---|---|
| H1 end | 2 | **47** | 143–189 / 150–188 |
| H2 end | 2 | 30 | 212–241 / 217–241 |
| Body end | 2 | 21 | 268–288 / 273–287 |
| Inside an inline code span | 2 | 21 | 268–288 |
| Empty paragraph (Return at a body line's end) | 2 | 19 | 320–338 |
| End of a line holding `x<sup>2</sup>` and `H<sub>2</sub>O` | 2 | 18 | 320–337 (one sample) |
| Code block line (CodeMirror 5) | **1** | 26 | 427–452 |

- **Width:** 2 px for WebKit's caret at every size. CodeMirror 5's cursor in a code block is a 1 px border
  (`themes/night/codeblock.dark.css:24-27`).
- **Height:** the font's content area (ascent plus descent), not the CSS line height. The H1 caret is 47 px, which
  is taller than the heading's 44 px line height: Lucida Grande's ascent plus descent is 1.178 em, 47.1 px at
  40 px. An empty paragraph gets its font's strut. CodeMirror 5 uses its line box.

### 1.3 Obsidian 1.8.10 (CodeMirror 6, Live Preview)

Measured with the default dark theme and the 16 px body. Obsidian ran with its own `--user-data-dir` on a scratch
vault, so Sahil's vault list was untouched.

| Context | Width | Height | y (caret / letters) |
|---|---|---|---|
| H1 end (`# ` revealed) | 1 | 34 | 174–207 / 180–206 |
| H2 end | 1 | 30 | 232–261 / 238–261 |
| Body end | 1 | 18 | 290–307 / 292–307 |
| Empty line | 1 | 18 | 314–331 |
| End of the `<sup>`/`<sub>` line | 1 | 18 | 340–357 |
| End of a line holding an inline formula | 1 | 18 | 392–409 |
| **Vim Normal:** on a body letter | 8 | 18 | |
| **Vim Normal:** on an H1 letter | 18 | 34 | |
| **Vim Normal:** on an H2 letter (narrow) | 6 | 30 | |
| **Vim Normal:** on an empty line | **4** | 18 | |
| **Vim Normal:** `$` (the last letter, never past it) | 8 | 18 | |

- **Bar:** CM6's `border-left: 1.2px` with `margin-left: -0.6px` (`~/ref/codemirror/view/src/theme.ts:125-129`).
  Obsidian doesn't override it (`app.css:2717-2720`). At 1x it shows as one column.
- **Height:** the bar's height is `coordsAtPos`'s rect (`layer.ts:73-78`), which is the glyph's text box
  (`tile.ts:399-417`). An empty line's comes from its hidden `<br>` (`buildtile.ts:646-650`, `tile.ts:452-462`),
  which measured the same as a body line.
- **Block (codemirror-vim, bundled in `app.js`):**
  - It is a `div` holding the letter after the caret, in that position's computed font, as tall as `coordsAtPos`.
  - At a line's end or on an empty line the letter is a space (`m = " "` when there is no letter or it is `\n`).
    So its width is a space's advance in the line's font. That is 4 px at 16 px in a proportional font.
  - It is an opaque `var(--interactive-accent)` with the letter in `var(--text-on-accent)`.
  - Unfocused, the letter is transparent (`AB` theme in `app.js`; `.cm-fat-cursor` rules at `app.css:2727-2734`).

### 1.4 Zed 1.25.3

Measured with Sahil's settings: Vim mode, JetBrainsMono Nerd Font 12 px, a 19 px line. Zed ran with its own
`--user-data-dir` on `/tmp/caret/zed.txt`.

| Context | Width | Height |
|---|---|---|
| Insert bar at a line's end | 2 | 19 |
| Insert bar on an empty line | 2 | 19 |
| Normal block on a letter | 7 | 19 |
| Normal block on an empty line | **7** | 19 |
| Normal `$` (the last letter) | 7 | 19 |

- **Source** (`~/ref/zed/crates/editor/src/element.rs`):
  - The bar is `size(px(2.0), line_height)` (`:11017-11020`).
  - The block's width is `x_for_index(col + 1) - x_for_index(col)`. Where that is zero (a line's end, an empty
    line) it is `em_advance`, the advance of `m` (`:1207-1221`).
  - Both shapes are the full line height (`:11017-11030`).
- **Colour:** an opaque fill in the cursor colour, with the letter reshaped and painted in the editor's background
  colour (`:1228-1276`, painted at `:11110-11119`). Measured: accent rgb(56, 185, 250) with dark letters.
- **Unfocused:** a hollow outline.

### 1.5 Vim and Neovim GUIs

- Vim's default `guicursor` is `n-v-c:block-Cursor/lCursor, ..., i-ci:ver25-Cursor/lCursor`
  (`/usr/share/vim/vim91/doc/options.txt:4279-4283`).
- **Block:** "block cursor, fills the whole character" (`:4318`). Normal mode never leaves the caret past a line's
  last letter, and on an empty line it sits on the line's one cell.
- **Insert bar:** "ver{N}: vertical bar, {N} percent of the character width" (`:4316`). So Vim's bar is a fraction
  of a cell and scales with the font. Vim has one size per window, though, so the width never changes within a
  page.
- Not measured here: no GUI Vim is installed.

### 1.6 Other sources (`~/ref`)

| Editor | Bar | Height |
|---|---|---|
| egui | 2 px stroke (`egui/src/style.rs:1060-1090`) | row height plus 1.5 px above and below (`text_cursor_state.rs:497-506`) |
| parley / writ | caller's width, 2 px (`writ/src/consts.rs:27-28`) | the line box (`parley/src/editing/cursor.rs:393-405`) |
| velotype (GPUI) | `cursor_width: 2.0` (`theme.rs:1207`) | `line_height` (`block/element.rs:391`) |
| gpui-base (pile's old editor) | 1.5 px on macOS (`e3/interaction.md:203`) | the line height |

### 1.7 pile before E5

pile's own block (`git show 59520c5^:crates/pile/src/pad.rs`, `paint_block_caret` at 2747-2830):

- A solid quad in the accent.
- The letter under it reshaped in the body font, bold or italic as its line styles it, and painted in the paper
  colour on top.
- Width is the letter's advance. At a line's end it is the width of `n` at the body size.
- Height is the glyph's ascent plus descent, centred in the row.

`PLAN-roadmap.md:74` calls it "a solid block caret". `:204` says "Under the block caret the letter is redrawn in the
body font". The 50 % tint pile-editor painted after E5 was a departure from both.

## 2. The options, per dimension

### 2.1 The bar's width: fixed, or scaled with the text's size

- **Fixed, 2 px (pile today).**
  - Every editor measured with mixed sizes keeps one width: TextEdit (2 px at 16 and 32 pt), Typora (2 px from 16
    to 40 px), Obsidian (1.2 px), Zed (2 px).
  - So do egui, parley, writ and velotype, and pile before E5.
  - A fixed width snaps to whole pixels at every size.
- **Scaled** (`width × size / body`: 4 px in a 2 em heading, 2.5 px in a 1.25 em one).
  - Vim's `ver25` is the only precedent, and Vim never mixes sizes in a window.
  - For it: in H1 the 2 px bar beside 38 px letters is half as heavy as it is in body text (1:19 against 1:9.5).
  - Against it: the bar changes width as it moves between lines, and fractional widths (2.5 px) blur at 1x.
  - [INFERENCE] The thinness Sahil saw was the 1 px block, not the bar.
- **Judgement:** fixed, unanimous among the references. The style keeps the option as `CaretStyle::width_scales`
  (pile: `Caret::scales`), off. This is a taste call, listed in §4.

### 2.2 Height: the font's text height, the row, or the line fragment

- **The line's font's ascent plus descent, centred in the row (pile today).** This is the rule
  `e3/interaction.md` §2.2 decided.
  - Typora (47 / 30 / 21 px for H1, H2 and body) and Obsidian (34 / 30 / 18) do the same, as did pile before E5.
  - A heading's caret is as tall as its letters. An empty line's caret is a body line's.
  - With pile's 1.65 line height it leaves about a quarter of the row clear above and below, so carets on adjacent
    lines never touch.
- **The row (line height).** Zed, Vim, egui, parley and velotype, all code editors with one size.
  - In pile a body caret would be 26 px for 16 px text, and 45 px on a heading.
  - It reads as a marker of the line box rather than of the text, and nearly joins the carets of adjacent rows.
- **The line fragment, tallest run included.** TextEdit: 48 px beside 16 px text when the line holds one 40 pt word;
  29 px instead of 19 on a line with a superscript.
  - In pile this would make the caret 49 px tall beside 16 px letters on a line a formula raised. Such a caret
    marks no letters.
- **Judgement:** keep the font's text height. Unambiguous: it is pile's decided rule, and it is what both markdown
  editors with mixed sizes do.

### 2.3 The caret on atoms and raised lines

- **Script atoms.** GPUI shapes a line at one size, so `<sub>`/`<sup>` outside the caret are atoms at 0.75 em, and
  the line keeps the body size (`atom.rs`).
  - Beside an atom the caret is the line's height (19 px). Inside the span the tags reveal, the text is the line's
    size, and so is the caret.
  - TextEdit's taller line (29 px) comes from real superscript runs, which pile doesn't shape.
- **Raised lines.**
  - The row grows to fit the formula (49 px). The text is centred in it (`atom::baseline`), and so is the caret
    (19 px).
  - The caret stays on the letters, matching Typora and Obsidian, whose caret on a formula line was the body
    caret.
  - The row height never depends on the caret (I4), so neither does the caret's place.
- **Judgement:** unchanged, and no option needed.

### 2.4 The block's width where nothing follows (a line's end, an empty line)

| Option | Source | Iosevka 16 px body | 32 px H1 | Proportional 16 px (Helvetica Neue's advances, [INFERENCE] not measured) |
|---|---|---|---|---|
| 1 px | pile-editor (the bug) | 1 | 1 | 1 |
| A space in the line's font | Obsidian / codemirror-vim | 8 | 16 | ~4.4 |
| A `0` in the line's font (CSS `ch`, GPUI `ch_advance`) | **chosen** | 8 | 16 | ~8.9 |
| An `m` in the line's font (`em_advance`) | Zed | 8 | 16 | ~13.3 |
| An `n` at the body size | pile before E5 | 8 | **8** | ~8.9 |
| Half the body size | pile-editor's old fallback | 8 | **8** | 8 |

- Pile's page is one monospaced family, so every option but 1 px is one cell, as Vim's "fills the whole character".
  They differ only in which size they take and in proportional fonts, which pile-editor also serves.
- Options measured at the body size give an H1 line's end a body cell beside 16 px letters. So the cell must be the
  line's own font at its own size.
- In a proportional font:
  - a space is about a quarter of an em. That is Obsidian's 4 px block on an empty line, the same thin look Sahil
    reported;
  - an `m` is the widest letter;
  - a `0` is CSS's definition of a character cell, which GPUI provides directly.
- **Judgement:** a `0`'s advance in the line's font and size (`UnitLayout::cell_width`). The 1 px block was a bug,
  and in pile every other option is the same width.

### 2.5 The block's height

- **The text height** (pile before E5, Obsidian): the same box as the bar, as tall as the letters.
- **The row** (Zed, Vim): at pile's 1.65 line height, blocks on adjacent rows would almost touch, and an H1 block
  would be 45 px tall.
- **Judgement:** text height. The block is the bar's box, widened.

### 2.6 The block's colour

- **50 % of the accent over the letter** (pile-editor until now).
  - The letter shows through, dimmed by the tint.
  - The 1 px end case became a faint hairline: rgb(81, 100, 122) on the dark page.
- **Solid accent, the letter redrawn in the page's colour.**
  - Zed: the background colour. Obsidian: `--text-on-accent`. Vim: inverse video. Pile before E5: the paper colour.
  - It is the highest-contrast way to keep the letter readable, and it is what pile's roadmap describes.
- **Judgement:** solid, with the letter redrawn. This was unambiguous because it restores pile's documented look.
  - The letter is drawn from the line's own shaped glyphs (font, weight, size and position), so bold, a heading's
    size, a code font and private mode's transformed text all match the line.
  - An emoji keeps its colours.

## 3. What was built

- **`UnitLayout::caret`** (`layout.rs`) answers the caret as painted, in one query:
  - the bar's box: the row box narrowed to the line's text height and centred;
  - the line's size;
  - the block's cell: the next shown grapheme's advance on the caret's row, else `cell_width`, a `0` in the line's
    font;
  - that grapheme's glyphs, x from the caret;
  - the row's baseline, by GPUI's `paint_line` formula.

  A grid row answers for its cell. `BlockLayout::caret` replaces `caret_box`, and `MarkdownEditor::caret_box`
  replaces `caret_rect`. An empty document's caret is a body line's, with a body cell.
- **The block** works in display space, so it covers the grapheme that shows. A wrap point on its `Before` side is
  the row's end.
  - **Glyphs as shaped:** each keeps the shaper's y offset as well as its x, so a stacked combining mark is redrawn
    at its height (GPUI's `paint_line` adds `position.y` too).
  - **Inside a ligature** (`ffi` in Helvetica Neue; in a probe of GPUI's shaping, Iosevka's `->` and `!=` came out
    as separate glyphs), the grapheme's boundaries share the cluster's x. A grapheme that isn't its own cluster is
    shaped alone in the cluster's font, and GPUI's line layout cache keeps that shape from frame to frame. The block
    takes that advance and draws that letter. [Not changed: the caret's x at a ligature's inner boundary is GPUI's
    `x_for_index`, the next glyph's x, which is the ligature's end. [INFERENCE] CoreText's own carets split a
    ligature's advance between its letters. Fixing that touches hit-testing and motion, so it is left as a separate
    decision.]
  - **A header cell's end** is a `0` in the heading weight, the font its text is shaped in.
  - **Private mode (D25):** the glyphs are the shaped display text's, so the block redraws the disguised letter,
    never the real one.
- **Painting** (`element.rs`):
  - The bar is `CaretStyle::width`, times the line's size over the body size when `width_scales` is on.
  - The block is a solid quad in the caret's colour, with its glyphs drawn by `paint_glyph` in the background
    colour (`paint_emoji` for an emoji).
  - In a table the caret, quad and glyphs, is clipped to the table's viewport. It is still hidden when its x is
    outside the viewport. A block at a cell's end that reaches past a scrolled table's edge no longer paints over
    what is beside the table.
  - `rects_for_range`'s 1 px rect for an empty range stays: hosts read it through `bounds_for_range`, and the
    caret no longer uses it.
- **Style:**
  - `CaretStyle::width_scales` (default off), and `CaretShape::Block`'s documentation.
  - pile's `Caret::scales` (off), mapped in `Style::markdown_editor`.
- **Tests** (`crates/pile-editor/src/tests/caret.rs`, over `tests/fixtures/caret.md` with the real text system):
  - **Bar:** 2 px everywhere, the font's ascent plus descent of each line's kind (±1 px), centred in its row
    (±0.75 px). Contexts: H1, H2, H3, body, a code span, an empty line, a code block, a table cell, beside a `<sup>`
    atom, and on a raised line, whose row is checked to be raised.
  - **Block:** at every end and on the empty line, a `0` of that line's font (H1's is a heading cell); on a letter,
    that letter's advance; always the text height and solid.
  - The block's glyphs are present on a letter, absent at an end, and sit on a baseline inside the cell.
  - With one monospaced family, the block is one cell mid-line, at an end, on an empty line and in code.
  - `width_scales` gives 2 / 4 / 2.5 px on body, H1 and H3.
  - An empty document's block is a body cell, and its bar is the body text height.
  - On `x` with two acutes, the block's three glyphs are the line's, ids and x and y, one of them off the baseline,
    and they are drawn at the baseline plus their offsets.
  - Inside `affi`'s ligature, at each of its letters, the block is that letter's own advance and glyph, painted that
    wide; the space after the ligature is its own cluster.
  - In Georgia, whose bold `0` is wider, a header cell's end is the bold `0` and a body cell's the regular one.
  - In private mode (an uppercasing transform), the block's glyph is the shown `D`, not the real `d`.
  - In a 30-column table scrolled so a cell's end is 2 px inside the viewport's right edge, the block quad reaches
    past the edge and its content mask stops at it (`tests/tables.rs`).
- **Snapshots:** `cargo run -p pile-editor --example snapshot` writes `target/snapshots/caret-bar-<context>.png` and
  `caret-block-<context>.png` in pile's page style (Iosevka 16 px, line height 1.65) for 14 contexts:
  `heading`, `heading-end`, `heading-3-end`, `body`, `body-end`, `code-span`, `empty-line`, `code-block`,
  `code-block-end`, `cell`, `cell-end`, `beside-sup`, `raised-line` and `raised-line-end`. Measured from them, in
  logical px:
  - the bar is 2 × 19 everywhere, 2 × 38 on H1 and 2 × 24 on H3;
  - the block is 8 × 19 everywhere, including every end and the empty line, 16 × 38 on H1 and its end, and
    10 × 24 at H3's end.

## 4. Choices left for Sahil

1. **Does the bar widen in headings?** `Caret::scales` in `crates/pile/src/style.rs` (`CaretStyle::width_scales`).
   - The default is off: 2 px everywhere, as in every reference.
   - On gives 4 px in H1, 3 px in H2 and 2.5 px in H3.
2. Settled by the evidence, with no switch built. A switch is small if wanted.
   - **The block's height:** the letters' height (pile before E5, Obsidian) against the full row (Zed, Vim).
   - **The block's look when the window isn't focused:** pile shows no caret then. Zed draws a hollow box; CM6
     hides it.
