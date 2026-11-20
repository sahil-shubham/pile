# Writing feel: every state a writer types through, measured, and the rules pile should follow

Sahil's report (2026-10-25), after writing in the new editor: a `#` typed at a line's start never appears, the
caret just grows; a `-` turns into a bullet at once; `something`, Enter, `-` turns `something` into a heading;
Enter and Shift-Tab on checklists don't behave as the old editor did. His direction: test it as a writer uses it;
nothing should have to be learned.

This document lists the in-progress states a writer passes through for every construct, measures what Typora,
Obsidian, pile's old editor and pile now show and write at each one, judges the rule options, and recommends one
rule set with the behaviour it gives at every state. It settles the design questions of
[`writing-sessions.md`](writing-sessions.md) (B1–B8, D1–D11), whose session numbers are cited as `S20` etc.

## Method

- **Apps.** Typora 1.14.10 (Enter = new paragraph, `strict_mode` on, inline math off: Sahil's install). Obsidian
  1.14.4, Live Preview, a fresh scratch vault with default settings (`strictLineBreaks` off); its reading view
  was also captured with Strict line breaks off (1.14.4) and on (1.14.5: Obsidian updated itself on the
  relaunch). pile at `4497655` (`target/release/pile`, page mode, `EnterMode::Line`) and pile's old editor at
  `47a4603` (styled raw source), both built from the tree, run with `PILE_DIR=/tmp/wf/…`,
  `PILE_SYNC_ACCOUNT=headful-scratch`, typing into today's page below pile's own frontmatter.
- **Driving.** Real windows, keys as CGEvents (`/tmp/drive/drive`), one state per run: the document cleared,
  the keys typed from an empty document, a screenshot, then the bytes read from disk (Typora saved through its
  File menu, Obsidian after its 2 s autosave, pile's autosave). 243 sequences × 4 editors, plus 31 × 2 Obsidian
  reading-view runs. Sahil's notes were never opened by any app; the corpus counts below come from a copy in
  `/tmp`.
- **Evidence.** [`writing-feel/bytes.json`](writing-feel/bytes.json) has every sequence's keys and the bytes each
  editor wrote. The contact sheets in [`writing-feel/`](writing-feel/) show each state in the four editors side
  by side (row label = keys typed; `␣` space, `⏎` Enter, `⇧⏎` Shift-Enter, `⌫` Backspace, `⇥` Tab, `⇧⇥`
  Shift-Tab, `↑`/`↓` arrows, `⌘→` end of line). The caret is drawn in pile's frames; Typora's and Obsidian's
  blink and are often missing.
- **Caveats.** Synthetic keys typed in one burst made Typora tick the box in `- [ ] x` (3 of 3 runs); typed with a
  pause (as a person does) it stays open, and those rows were re-run that way. ⌘-shortcuts sent this way didn't
  reach Typora or pile, so D5 (⌘B) is not measured here. In both Typora and Obsidian, `---` as the very first
  line of a document is front matter (Typora on Enter, Obsidian at once as "Properties"); pile's pages start
  below pile's own frontmatter, so pile never meets that case.

### What Sahil's notes contain (637 journal pages, 10,649 lines, copied to `/tmp`)

| What | Count | Bearing |
|---|---|---|
| Setext headings (`text` over `---`/`===`) | **0** (one: today's test page, `somethin g\n-`) | the setext reading only ever shows up mid-typing |
| A list item straight under a text line (no blank line) | 87 | `text\n- a` is how Sahil writes lists; it must stay a list without a blank line |
| Empty items left in pages (`- `, `\t- `, `> `) | 70 | an empty item with its space must keep showing as a bullet |
| A bare marker with no space (`-`, `\t\t-`) | 2 | showing a bare marker as text changes almost nothing that exists |
| Heading levels used | H1 199, H2 169, H3 66, H4 5, H5 2 | H4–H5 are body-sized in pile's page, told apart only by their marker |

## 1. The states, and what each editor shows

Contact sheets: [headings](writing-feel/headings.png), [lists and tasks](writing-feel/lists.png),
[quote, fence, rule](writing-feel/quote-fence-rule.png), [under a line](writing-feel/under-a-line.png),
[table and inline](writing-feel/table-inline.png), keys at each state
([headings, bullets](writing-feel/keys-heading-list.png), [tasks, numbers](writing-feel/keys-task-ordered.png),
[quote, fence, rule, table](writing-feel/keys-quote-fence-rule-table.png)),
[checklists](writing-feel/checklists.png), [bullets](writing-feel/bullets.png),
[further sequences](writing-feel/extras.png), [Obsidian's reading view](writing-feel/obsidian-reading.png).
Bytes are identical in all four editors unless a cell gives them.

### 1.1 Typed at the start of an empty line

| State | Typora | Obsidian (Live Preview) | pile now | old pile |
|---|---|---|---|---|
| `#` | `#` as text | `#` muted, the line already H1-sized | **nothing visible**, an H1-tall caret (B1) | `#` muted, body size |
| `# ` | `#` as text | `# ` muted, H1-sized | nothing visible, H1-tall caret (B1, D1) | `# ` muted |
| `# T` | `# T` as text until Enter or leaving the line, then an H1 | `# ` muted + `T` as H1 | `T` as H1, `#` hidden (D1) | `# T` bold accent, body size |
| `##`, `## `, `## T` | the same at H2 | the same at H2 | the same at H2 | the same |
| `#T` | text | a tag | text | text |
| `-` | `-` as text | `-` as text | **a bullet** (B1) | `-` muted |
| `- ` | bullet | bullet | bullet | `- ` muted |
| `- x` | bullet x | bullet x | bullet x | raw, marker muted |
| `- [` | bullet `[]` (`[` pairs; bytes `- []`) | the same | the same | raw `- []` |
| `- [ ]` | bullet `[ ]` | bullet `[ ]` | bullet `[ ]` | raw |
| `- [ ] ` | a box | a box | a box | raw, `[ ]` muted |
| `- [ ] x` | box x | box x | box x | raw |
| `- [x] ` / `- [x] x` | ticked box | ticked box | ticked box | raw |
| `[ ] ` / `[ ] x` | text (not a task) | text | text | text |
| `*` | `*` as text | `**` (Obsidian pairs `*`; bytes `**`) | a bullet (B1) | `*` muted |
| `* ` / `* x` | bullet | bullet and the paired `*` (bytes `* *`, `* x*`) | bullet | raw |
| `+`, `+ `, `+ x` | as `-` | as `-` | as `-` (B1 at `+`) | raw |
| `1` | text | text | text | text |
| `1.` | `1.` as text | `1.` as text | **a list number** (B1) | `1.` muted |
| `1. ` / `1. x` | numbered item | numbered item | numbered item | raw |
| `1)` / `1) ` | text / numbered item (drawn `1.`) | text / item | item / item (B1) | raw |
| `>` | `>` as text | `>` muted, quote bar already drawn | **a quote bar, `>` hidden** (B1) | `>` muted |
| `> ` / `> x` | quote | quote, `>` muted on the caret's line | quote | raw |
| `` ` `` | text | `` `` `` (paired) | text | text |
| ```` ``` ```` | text until Enter | **a closed empty code block at once** (bytes ```` ```\n``` ````) | a code card; every line below turns to code (B7) | backticks muted; lines below code-coloured |
| ```` ```js ```` | text, a language menu | closed block | card | raw |
| `~~~` | text | block | card | raw |
| `--` | text | text | text | text |
| `---` | text until Enter | front matter (Properties), first line only | **a rule at the third dash** (D2) | muted dashes |
| `***`, `___` | text until Enter | text while the caret is on it | a rule at the third character | muted |
| `**`, `_`, `__` | text | text (`_` pairs to `__`) | text | text |
| `\|`, `\| a \| b \|` | text until Enter | text (no table editing) | text until Enter | text |

### 1.2 Typed on the line right under a text line

What Enter writes decides this. Typora's Enter starts a new paragraph (`something\n\n…`), so the line typed next
can't touch `something`: in Typora every row below is `something`, a gap, and the state as in 1.1. Obsidian and
pile write one line break (`something\n…`), so CommonMark reads the new line as part of `something`'s
paragraph: a lone `-`, `--`, `---`, `=` (and `- `, which is an empty item, and an empty item can't interrupt a
paragraph) underline `something` into a heading; `*`, `+`, `1.`, `2.` are just more paragraph text; `***`, `#`,
`>`, `- a`, `1. a` start their own block.

| State | Obsidian LP | Obsidian reading (strict off / on) | pile now | old pile |
|---|---|---|---|---|
| `something⏎-` | `-` as text, `something` unchanged | `something` **H2** / H2 | `something` **H2**, the `-` line collapsed, caret drawn at its end (B2) | `something` bold accent, `-` muted |
| `⏎- ` | **a bullet under `something`** | a bullet / a bullet | H2, collapsed (B2) | bold accent |
| `⏎- a` | paragraph + bullet | the same | paragraph + bullet | the same, styled |
| `⏎--`, `⏎---` | `something` H2, the dashes muted | H2 | H2, collapsed | bold accent |
| `⏎=`, `⏎==`, `⏎===` | `something` H1, the `=`s muted | H1 | **H1**, collapsed | bold accent |
| `⏎= x` | text | text | text | text |
| `⏎*` / `⏎* ` | `**` text / bullet (with the paired `*`) | — | `*` / `* ` as text | text |
| `⏎* a` | bullet | — | bullet | bullet, raw |
| `⏎***` | `***` as text | **a rule** | a rule at once | muted |
| `⏎#` / `⏎# ` | `#` muted, H1-sized | an empty H1 | nothing visible, H1-tall caret | `#` muted |
| `⏎# a` | `# a` H1 | H1 | `a` as H1 | raw |
| `⏎>` / `⏎> a` | quote marker and bar | an empty quote / quote | quote bar, `>` hidden / quote | raw |
| `⏎1.` / `⏎1. ` | `1.` text / **a numbered item** | text | text | text |
| `⏎1. a` | numbered item | numbered item | numbered item | raw |
| `⏎2. a` | **a numbered item** | text / text joined to `something` | text | text |
| `⏎\|` | text | — | text | text |
| ```` ⏎``` ```` | closed empty block | — | card, everything below is code | raw |
| `⏎else` | two lines | two lines / **`something else` on one line** | two lines | two lines |

Typora with Shift-Enter (a soft break, the only way to reach this in Typora): `something⇧⏎-`, `---`, `===` stay
text while typed; `something⇧⏎- ` **converts to a list and writes a blank line above it**
(`something\n\n- `).

Leaving the line with ↑: Obsidian keeps what it showed (its heading keeps the underline revealed while the caret
is anywhere in it). In pile, ↑ from the collapsed `-`/`===` line skips `something` and lands in the frontmatter
above it, unfolding it: the hidden underline row also breaks vertical motion.

Two things this table shows beyond pile: Obsidian's Live Preview disagrees with its own reading view (a lone `-`
under text is a heading in reading, text in Live Preview; `2. a` is a list in Live Preview, text in reading), and
Obsidian's `something\n- ` is a bullet in both, which is not CommonMark (commonmark.js and pulldown read it as a
setext H2). With Strict line breaks on, Obsidian's reading view (like GitHub's rendering of `.md` files
[INFERENCE: not measured here]) joins pile's single-newline lines into one: `something else`.

### 1.3 Enter, Backspace, Tab, Shift-Tab at each state

Bytes after the key (`·` = unchanged from the state). Full set in the contact sheets and `bytes.json`.

| State + key | Typora | Obsidian | pile now | old pile |
|---|---|---|---|---|
| `#⏎` | `#\n\n` (`#` stays text) | `#\n` | `#\n` (an invisible empty H1) | `#\n` |
| `# ⏎` | `# \n\n` (text) | `# \n` | `# \n` (invisible empty H1) | `# \n` |
| `# T⏎` | `# T\n\n`, H1 | `# T\n` | `# T\n` | `# T\n` |
| `#⌫`, `# T⌫` | `` , `# ` | the same | the same | the same |
| `# ⌫` | `#` | `#` | **``** | `#` |
| `#⇥`, `# T⇥` | `#\t`, `# T\t` | `\t#`, `\t# T` (indented code in CommonMark) | `#\t`, `# T\t` | `#  `, `# T  ` |
| `-⏎` | `-\n\n` | `-\n` | **``** (the dash is gone: Enter on an "empty item") | `\n` |
| `- ⏎` | `- \n- ` | `` | `` | `\n` |
| `- ⌫` | `` | `-` | `` | `-` |
| `1.⏎` | `1.\n\n` | `1.\n` | **``** | `\n` |
| `1.⌫` | `1` | `1` | **``** (S43) | `1` |
| `1. ⌫` | `` | `1.` | `` | `1.` |
| `>⏎` | `>\n>\n>` | `\n` | `` | `\n` |
| `> ⏎` | `` | `\n` | `` | `\n` |
| `- x⇥` (first item) | `- x\t` | `\t- x` | · | `  - x` |
| `- x⇧⇥` (top level) | `x` (lifted to text) | · | · | · |
| `- [ ] ⇥` (first item) | `- [ ] ​\t` (a zero-width space and a tab) | `\t- [ ] ` | `- [ ] \t` | `  - [ ] ` |
| ```` ```⏎ ```` | ```` ```\n```\n\n ```` (caret inside) | ```` ```\n\n``` ```` | ```` ```\n\n```\n ```` | ```` ```\n ```` (no closing fence) |
| `---⏎` | front matter (first line) | front matter | `---\n\n` (rule, a paragraph after) | `---\n` |
| `\| a \| b \|⏎` | a padded table, caret in the body row | `\| a \| b \|\n` | `\| a \| b \|\n\|---\|---\|\n\|   \|   \|` | `\| a \| b \|\n` |

### 1.4 Checklists and lists

`a` is an item with text, typed as `- [ ] a`; "empty" is the item Enter made after it.

| Keys | Typora | Obsidian | pile now | old pile |
|---|---|---|---|---|
| `- [ ] a⏎⏎` (Enter on the empty item) | `- [ ] a\n\n` | `- [ ] a\n` | `- [ ] a\n\n` | `- [ ] a\n\n` |
| `- [ ] a⏎⌫` | `- [ ] a\n\n  ` (box and bullet gone at once; an empty paragraph inside item a) | `- [ ] a\n- [ ]` (the space) | `- [ ] a\n- ` (the box only) | `- [ ] a\n- [ ]` |
| `- [ ] a⏎⇥` | `- [ ] a\n  - [ ] ` | `- [ ] a\n\t- [ ] ` | **`- [ ] a\n- [ ] \t`** (B4) | `- [ ] a\n  - [ ] ` |
| `- [ ] a⏎⇧⇥` (top level) | `- [ ] a\n\n` (leaves the list) | · | · | · |
| `- [ ] a⏎⇥⏎` (Enter on an empty nested task) | `- [ ] a\n\n  ` (a paragraph inside a) | `- [ ] a\n- [ ] ` (out one level) | `- [ ] a\n\n` (never nested: B4) | `- [ ] a\n\n` (the whole list ends) |
| `- [ ] a⏎⇥⏎⏎` | `- [ ] a\n- [ ] ` | `- [ ] a\n` | `- [ ] a\n\n\n` | `- [ ] a\n\n\n` |
| `- [ ] a⏎⇥⇧⇥` | `- [ ] a\n- [ ] ` | `- [ ] a\n- [ ] ` | `- [ ] a\n- [ ] \t` (B4) | `- [ ] a\n- [ ] ` |
| `- [ ] a⏎⇥⌫` | `- [ ] a\n\n  ` | `- [ ] a\n\t- [ ]` | `- [ ] a` | `- [ ] a\n  - [ ]` |
| `- [ ] a⏎⇥b⇧⇥` | `- [ ] a\n- [ ] b` | the same | `- [ ] a\n- [ ] \tb` (B4) | the same as Typora |
| `- [ ] a⏎b⏎` | a new open task | the same | the same | the same |
| `- [ ] a⏎b⇥` | `- [ ] a\n  - [ ] b` | with a tab | `- [ ] a\n  - [ ] b` | `- [ ] a\n  - [ ] b` |
| `- [ ] a⏎b⌘←⌫` (⌫ at an item's text start) | `- [ ] a\n\n  b` (a paragraph inside a) | `- [ ] a\n- [ ]b` | `- [ ] a\n- b` | **`- [ ] a- [ ] b`** |
| … `⌫⌫` | `- [ ] ab` | `- [ ] a\n- [ b` | `- [ ] a\n\nb` | `- [ ] - [ ] b` |
| … `⌫⌫⌫` | `- [ ] b` | `- [ ] a\n- [b` | `- [ ] ab` | `- [ ]- [ ] b` |
| `- [x] done⏎` / `⏎⏎` | a new open task / list ends | the same | the same | the same |
| `- a⏎⇥` (empty nested bullet) | `- a\n  - ` | `- a\n\t- ` | `- a\n  - `, **`a` becomes an H2** (B3) | the same bytes, `a` bold accent |
| `- a⏎⇥⏎` | `- a\n\n  ` | `- a\n- ` | `- a\n  - \n` (Enter inside the "heading") | `- a\n\n` |
| `- a⏎⇥⇧⇥` | `- a\n- ` | `- a\n- ` | · (B3) | `- a\n- ` |

Further sequences ([extras](writing-feel/extras.png)): leaving a quote with `> q⏎⏎after` writes `> q\n\nafter`
in Typora, Obsidian and old pile, `> q\nafter` (still quoted) in pile (B5). ↓ from a code block's last line then
typing: Typora goes to the language field below the block (`` ```Done ``), **Obsidian and pile both stop on the
closing fence** and write ```` ```Done ```` (B6). ```` ``` ```` typed between two lines: Typora keeps it text,
Obsidian closes it (```` ```\n``` ````, nothing below changes), pile and old pile turn the rest of the page to code
(B7). `2024. x` is a numbered list in all four (D11). `| a | b |⏎1⇥2⏎z`: Typora and pile leave the table on
Enter in the last row (D7); Obsidian has no table editing.

## 2. Where Enter decides the outcome

- **Paragraph Enter (Typora)** puts a blank line after every line, so a marker typed on the next line can never
  join the line above: no setext flip, no lazy continuation, no `2. a`-is-text surprise. The price is a blank line
  between every thought in the file, and lists Enter-ed out of end with one too.
- **Line Enter (pile's `EnterMode::Line`, Obsidian's default)** keeps the next line in the same paragraph. Every
  B2-family problem comes from that: `-`, `- `, `--`, `---`, `=`… under text are setext underlines; `*`, `+`, `1.`,
  `2.` under text are paragraph text; leaving a quote without a blank line keeps the next line quoted (B5).
  Lists straight under text (`text\n- a`) are fine once the item has text: CommonMark lets a non-empty `-`/`*`/`+`
  item or a `1.` item interrupt a paragraph. 87 of Sahil's lists are written that way.
- Line Enter has a compatibility cost of its own (D24): two lines with one newline are one paragraph to GitHub and
  to Obsidian with Strict line breaks on. pile and Obsidian's default show them as two lines.

## 3. Rule options, judged

Criteria: **intuitive** (nothing to learn; what is typed appears; typing on one line never reshapes another);
**bytes** (D24: what other apps read is what pile showed); **I4** (no height depends on the caret) and the cost of
keeping it; **consistency** (one rule for all markers).

| Option | Intuitive | Bytes (D24) | I4 and cost | Consistency | Verdict |
|---|---|---|---|---|---|
| **(a) Obsidian: the caret's line shows its block markers** (`#`, `-`, `>`, `1.` as source) | Fixes "the `#` never appears" (B1, D1). Doesn't fix B2/B3/B7: the line above (setext) or below (fence) still changes as you type. Lone `#` still makes the line H1-sized at the first key (Obsidian does). Every arrow onto a list or quote line would swap its bullet/bar for source and shift its text | unchanged | inline only, I4 kept; cost: text shifts sideways by the marker's width whenever the caret enters or leaves a block line | one rule for all blocks, but Obsidian itself doesn't apply it to bullets and boxes (it draws them even on the caret's line) | **Take it for headings only** (W4): a heading's level is the one thing its look doesn't show (pile's H4–H6 are body-sized). Bullets, numbers, boxes and quote bars already show the marker's meaning |
| **(b) Commit rule: a marker is structure only once followed by a space and text** | Lone `#`, `-`, `1.`, `>` stay as typed (B1). "Space **and text**" would also make Enter's own empty item `- ` show as text `- `, not a bullet: wrong (every editor shows a bullet after Enter, and 70 empty items exist in the notes). So the commit point must be the **space**, as Typora and Obsidian both do for lists | render-only, unchanged | if applied only while the caret is on the line: the lone `#` line's height depends on the caret (I4); if applied everywhere: no I4 cost, and only 2 of 10,649 lines in the notes read differently than in other apps | uniform | **Take it with "space commits", on every line** (W2, W3) |
| **(c1) Edit-time: `-`/`=` typed directly under a text line inserts a blank line first** | Removes the setext reading, but the typed line jumps down a row at the first key, and it is wrong for `==highlight==` and `-5°` at a line's start | adds bytes the writer didn't type | none | special-cased characters | **Reject.** Narrower form kept: Enter on an underline under text writes the blank line (W6), the moment the writer says the line is done |
| **(c2) Enter = new paragraph (Typora) in pile** | Removes the whole B2 family and B5 by construction | blank lines everywhere; fixes the soft-break mismatch with GitHub | none | uniform | **Sahil's call (Q6).** It changes the look of every journal page (a blank line per thought). Not needed for B2 if W1–W6 are taken. Taken 2026-10-25, then reverted that evening (Sahil, after trying it): pile's Enter is one line break |
| **(d1) Setext only after the caret leaves the line** | No flip while typing; a flip on leaving | unchanged | I4: `something`'s height depends on the caret; if keyed to the caret alone, arrowing over an existing setext heading would also flip it (0 exist in the notes, common in READMEs) | — | **Take it in the form (d2)** |
| **(d2) Setext never while typing** (the underline line being typed shows as text) | No flip while typing; the bytes' meaning appears when the writer leaves, as Typora converts headings on leaving | unchanged | heights depend on the *line being typed*, not on the caret: navigation never changes a height (§4) | the same rule as lone markers, rules and fences | **Take it** (W5) |
| **(d3) No setext at all** | — | pile would show text where every other app shows a heading | none | — | **Reject** (D24, I11) |
| **(e) The old editor's raw look for the caret's line** | Every character shows on the caret's line; bullets and boxes flip to source on every arrow; doesn't fix B2/B3/B7 (other lines) | unchanged | inline only | uniform | **Reject**: the noise of (a) on every line kind, and it fixes the least |
| **(f) Obsidian's fence auto-close at the third backtick** | Fixes B7 (nothing below changes); a closing fence appears that wasn't typed | writes the closing fence at once | none | a one-off | Fallback for B7 if the provisional parse (§4) proves too costly |
| **(g) Caret-independent parse rules** (bare markers and 1–2-character underlines read as text everywhere) | Fixes B1 and the first two keys of B2; `---`/`===` still flip at the third key | bare markers: 2 lines in the notes read differently, and Typora and Obsidian's Live Preview already show a lone `#`, `-`, `1.` as text; the underline-length cut isn't CommonMark | none | arbitrary length cut-off for underlines | **Take the bare-marker half** (W2, no I4 cost); reject the underline half (the third key still flips) |
| **(h) Heading markers hanging in the left margin** (iA Writer's look) | (a) for headings without the sideways shift | unchanged | none | — | **Sahil's call (Q1)**: needs ~50 px of margin at H3–H6 widths. Built, then replaced by (a) for headings (W4, Sahil 2026-10-25) |
| **(i) Block markers as source once the caret steps into them** (Obsidian lets the caret into a list item's `- [ ] ` and shows it as typed; the Bullet plugin's "Keep cursor out of list markers" setting exists to stop it, [obsidian-bullet](https://github.com/kdnk/obsidian-bullet)) | A bullet, number, box or `>` stays drawn on the caret's line; ← from the text's start walks into its source, which is editable like text, and it is drawn again when the caret leaves: the writer sees the Markdown behind each thing without a mode | unchanged | inline only; a shown marker widens the first row and can rewrap the line: kept by reserving the rows the line takes with its markers shown (I4), one spare row when the drawn text only just fits | one rule for every block marker the caret can stand in; headings show on the whole line because a level has no drawing | **Take it** (W10, Sahil 2026-10-25) |
| **(j) Block markers never shown (Typora's `expandSimpleBlock: false`)** | Nothing moves, but a box can't be ticked by typing and a list's Markdown is never seen on the page | unchanged | none | uniform | **Reject** for (i): pile is where writers learn the Markdown they write |

## 4. Recommendation

One idea: **the line you are typing shows what you typed; markup takes effect when it is complete (a space after
a marker) or, if it would reshape other lines, when you finish the line (Enter) or leave it.**

- **W1 — The line being typed.** The caret's line is *provisional* from the first edit on it until the
  selection leaves it, Enter is pressed, or undo/redo/an external change replaces it. Moving the caret over lines
  it hasn't typed on never changes anything.
- **W2 — A bare marker is text, everywhere.** A line that is only `#`…`######`, `-`, `*`, `+`, `>`, `1.`, `1)`
  (nothing after it, not even a space) is shown as typed, in paragraph style with the marker colour, on every
  line, not only the caret's: what Typora and Obsidian's Live Preview show for it. A parse-level reading, so no
  I4 cost; 2 of 10,649 lines in the notes read differently from CommonMark. (Fixes B1, S43's `1.`⌫ asymmetry,
  and `-⏎`/`1.⏎`/`>⏎` deleting what was typed: Enter on a bare marker is Enter on a text line.)
- **W3 — A space commits a block marker**, at once: `- `, `* `, `+ `, `1. `, `1) `, `> `, `- [ ] `, `- [x] ` become
  a bullet, number, bar, box; `# `…`###### ` a heading (with W4 its marker stays visible in the line). On the provisional
  line, an empty `- `/`* `/`+ `/`1. `/`1) ` item directly under text is shown as an empty item, not as a setext
  underline or paragraph text, because typing its first letter makes it one in every reader (`text\n- a` is a
  list); `2. `…`9. ` under text are not (CommonMark keeps `2. a` as text) and stay text.
- **W4 — Heading markers show in the line on the caret's line** (D1; Sahil's choice, §6 Q1, changed from the
  margin to the line 2026-10-25): while a selection end is on an ATX heading's line, its `#`s and their space show,
  muted, before the text, which moves right by their width; the row's height doesn't change (a heading's height is
  its level's either way). `# ` shows its `#` at once. A setext underline and closing `#`s never show. Elsewhere the
  marker doesn't show at all.
- **W5 — Lines that reshape other lines wait.** On the provisional line a setext underline (`--`…, `=`…; a lone
  `-` never is one, W11), a thematic break (`---`, `***`, `___`, `- - -`), and an opening fence
  (```` ``` ````, `~~~`) are shown as typed text; the text above stays a paragraph and the lines below stay what
  they were. They take effect on Enter (D16's conversions: the fence closes, the rule gets its paragraph) or when
  the caret leaves the line, and then they look as CommonMark reads them.
- **W6 — Enter on an underline straight under text writes a blank line above it** (Line mode): a line of only
  `-` or only `=` stops being an underline. `---` becomes a rule (`something\n\n---\n\n`, what a writer typing a
  separator means, D10), `--` and `===` text. pile never makes a setext heading out of typing.
  Leaving the line with an arrow instead leaves the bytes alone, and `something` shows as the heading they are.
- **W7 — Enter and Backspace on items** (D8, D6, B5):
  - Enter on an item with text: the next item, a task open (unchanged).
  - Enter on an empty item: one level out; at the top level the list ends with a blank line (unchanged).
    Leaving a quote the same way also writes the blank line (B5).
  - ⌫ at an item's text start: the whole marker goes in one press, box and bullet together (real Typora; pile
    now takes the box first): a nested item moves out one level, a top-level one becomes a paragraph (with the
    blank line that keeps it out of the item above). On an empty item ⌫ does what Enter does.
  - ⌫ right after the space that committed a marker removes only that space (the "undo the autoformat" rule of
    Word, Docs and Notes): `- ␣⌫` gives back `-` (shown as text by W2), `# ␣⌫` gives `#`.
  - ⌫ at a heading's text start: the heading becomes a paragraph (unchanged).
- **W8 — Tab and Shift-Tab on items**, every item kind including an empty task: nest under the previous sibling /
  move out one level (B4). On a list's first item Tab does nothing (no literal tab, no zero-width space); on a
  top-level item Shift-Tab does nothing. Elsewhere, unchanged (a tab in text, the indent unit in code).
- **W9 — ↓ from a code block's last line leaves the block**, past the closing fence (B6); ↑ into a block from
  below lands on its last code line.
- **W10 — A block marker shows as its source while the caret is in it** (Sahil 2026-10-25, option (i)): so a
  writer learns the Markdown behind what the page draws.
  - **What:** a list item's bullet or number with its task box (`- `, `1. `, `- [ ] `), or a quote line's innermost
    `>`, on the item's first line; the heading's `#`s by W4. The source shows in the line, muted, where the drawn
    marker was, while a selection end is inside it; the drawing (bullet, number, box, bar) isn't painted while its
    source shows; a ticked task's `- [x] ` isn't struck through with its text (Obsidian's way). Indentation and
    outer `>`s stay hidden. A selection that only covers a marker leaves it drawn.
  - **Caret stops:** where the text starts belongs to the text, so a caret there leaves the marker drawn. ← from
    there steps into the marker, one character at a time; ← from the marker's start goes to the line above.
    Arriving from another line (↑, ↓, clicks on the text, a paragraph motion) lands where the text starts, never
    in a marker. ⌘←, ⌘⇧← and ⌃A land where the text starts even from inside the marker; ⌥← inside it goes to its
    start. A click on a shown source puts the caret there; a click on a drawn box still ticks it.
  - **Keys:** typing, ⌫ and ⌦ edit the source a character at a time (`[ ]` → `[x]` ticks the box, `1.` → `2.`
    renumbers, `##` → `#` a level up); Enter, ⇧Enter, Tab and ⇧Tab inside the marker do what they do where the text
    starts, and so does ⌫ at the marker's start (W7, W8). Vim: `0` goes to the marker's start, `^` and `I` to the
    text's, `h` stops at the marker's start; `+`, `-`, `gg`, `G`, and `j`, `k` with a count or an operator, count
    columns from each line's text and land in it, while plain `j` and `k` go by display rows, as ↓ and ↑ do (Sahil,
    2026-11-20), and land in the text too; Normal and Visual mode Tab and ⇧Tab nest list items and move them out (a
    count repeats them over the selection, in one step; text that isn't a list item doesn't change). A line's
    marker is its innermost (`- > q` shows `> `); a selection's end at a line's start belongs to the line above and
    shows nothing there.
  - **Heights (I4):** a marker shown in the line can make it wrap. A heading keeps the rows its text takes with its
    `#`s shown, whether or not the caret is there (the same reserve as a display formula's source). List, task and
    quote lines first kept that reserve too, at the cost of a spare row under a line whose drawn text only just
    fits; reported twice (2026-11-02, -16), it was dropped for them (2026-11-20): the caret inside their marker can
    rewrap the line by a row until it leaves. A shown marker never shows on a page that isn't parsed
    (`Config::parse` off shows every line as written) or in source mode (everything shows).
- **W11 — A lone `-` is never a setext underline** (Sahil 2026-10-26, reported twice: "typing `- ` on a new line
  after a line makes the line above it become a heading"; W5 held it only while typed, and leaving the line let
  CommonMark make `something` an H2). pile's parse (vendored pulldown, `VENDOR.md` change 12) reads a line of one
  `-` with nothing but spaces after it as an item: `something\n- ` is a paragraph and an empty item, as Obsidian
  reads it in both views (§1.2) and as Typora makes it (its ⇧⏎ `- ` converts to a list); `something\n-` is a
  paragraph ending in a bare `-` (W2), as Obsidian's Live Preview shows it. The outline and pile's other readers
  (`pile::markdown`'s roles, which parse with upstream pulldown) skip such a heading too. `--` and longer and `=`
  still underline, while typed held by W5 and on leaving read as CommonMark (Obsidian shows `--` as an H2 at once):
  files with setext headings written elsewhere keep them. The one reading that differs from CommonMark, a
  single-dash underline, occurs nowhere in Sahil's notes but on the test page that typing made ("What Sahil's
  notes contain" above). Opening a file changes no byte.

### What it costs (I4)

W2, W4 and W10 cost nothing against I4 (a parse-level reading; a heading's row keeps its height with its `#`s in
it; the rows a line takes with its markers shown are kept whether or not they show). W1/W3/W5 change block kinds and
heights for the provisional line, the line above it (an underline) and the lines below it (an open fence), so I4
needs one stated exception:

> **I4′** Block kinds and heights come from the document, read with the provisional line's markup taken as
> typed text (W5) or as an empty item (W3). Moving the caret over lines it hasn't edited never changes a
> height; leaving the provisional line commits it in one step.

Implementation shape: a `Provisional { line, since }` field on `EditorState`, set by input transactions and
cleared by a transaction whose selection leaves the line, by Enter, by undo/redo and by external changes; the
block decorations read `(parse, provisional)`; the provisional reading comes from re-parsing the window with that
one line read as paragraph text (or as an empty item), no wider than today's window parse. Costs: one extra
window parse per keystroke on a provisional markup line (it must fit D21's keystroke budget; to measure), the
I9 oracle compares against a full parse of the same provisional reading, the heightmap changes on the commit,
and I5's freezes apply to the provisional state as to reveal. If the fence part proves too costly, (f) is the
fallback for B7.

### The behaviour table (pile, Line mode, with W1–W10)

"Shows" is while the caret is still on the line; "after" is once Enter is pressed or the caret leaves. Bytes are
always exactly what was typed except where W6/W7 say. W2 holds on every line, so its "after" is the same.

| State | Shows | After | Bytes |
|---|---|---|---|
| `#`, `##` | `#`, `##` as text | text | `#` |
| `# `, `## ` | an empty heading row, `# ` muted in the line (W3, W4) | the empty heading, marker hidden | `# ` |
| `# T` | `# ` muted in the line + `T` heading | `T` heading | `# T` |
| `#T` | text | text | `#T` |
| `-`, `*`, `+` | as text | text | `-` |
| `- `, `* `, `+ ` | a bullet | bullet | `- ` |
| `- x` | bullet x | | |
| `- [`, `- [ ]` | bullet + `[]` / `[ ]` text | | `- []`, `- [ ]` |
| `- [ ] `, `- [ ] x`, `- [x] `, `- [x] x` | a box (ticked), text | | |
| `[ ] `, `[ ] x` | text | text | |
| `1`, `1.`, `1)` | text | text | |
| `1. `, `1) `, `1. x` | numbered item | | |
| `>` | `>` as text | text | |
| `> `, `> x` | quote | | |
| `` ` ``, ```` `` ```` | text | text | |
| ```` ``` ````, ```` ```js ````, `~~~` | as typed; nothing below changes (B7) | Enter: the block with its closing fence, caret inside; leaving: an open block to the page's end (what the bytes say) | ```` ``` ```` |
| `--` | text | text | |
| `---`, `***`, `___`, `- - -` | as typed (D2) | Enter: a rule and a new line under it; leaving: a rule | |
| `**`, `_`, `__`, `~~`, `==` | text | text | |
| `\|`, `\| a \| b \|` | text | Enter: a table (delimiter and body row) | |
| `a **`, `a **b`, `a **b*`, `a **b**`, `a *i*`, `a _i_`, `a ~~s~~`, `a ==h==`, `` a `c` ``, `a [l](u)`, `a ![a](u)`, `a $x$` | as now: delimiters show while the caret is in the span (D10); `[`, `(` pair | | |
| `something⏎-` | `something` unchanged, `-` as text (B2) | Enter: a blank line above (W6), `-` stays text; leaving with an arrow: `something` H2 (the bytes) | `something\n-`; after Enter `something\n\n-\n` |
| `something⏎- ` | an empty bullet under `something` (W3) | leaving it empty: `something` H2 (the bytes) | |
| `something⏎- a` | paragraph + bullet; nothing ever flipped | | `something\n- a` |
| `something⏎--` | text | text | |
| `something⏎---` | `something` unchanged, `---` as text | **Enter: a rule** (`something\n\n---\n\n`, W6); leaving with an arrow: `something` H2 | |
| `something⏎=`, `==`, `===` | unchanged, as text (an `==highlight==` can start here) | Enter: a blank line above, `===` text; leaving `===` with an arrow: `something` H1 | |
| `something⏎*`, `* `, `* a` | text, an empty bullet, a bullet | | |
| `something⏎***` | as text | a rule | |
| `something⏎#`, `# `, `# a` | as at a line start | | |
| `something⏎>`, `> a` | text, quote | | |
| `something⏎1.`, `1. `, `1. a` | text, an empty numbered item (W3), numbered item | | |
| `something⏎2. a` | text (CommonMark) | text | |
| ```` something⏎``` ```` | as at a line start | | |
| `- fruit⏎⇥` (B3) | an empty nested bullet; `fruit` unchanged | if left empty: what the bytes say (`fruit` H2 in the item) | `- fruit\n  - ` |
| `#⏎`, `-⏎`, `1.⏎`, `>⏎` | | the text line as typed, then a new line (nothing deleted, W2) | `#\n`, `-\n` |
| `# ⏎` | | an empty heading stays (the bytes); the new line is body | `# \n` |
| `# T⏎` | | `T` heading, a new body line under it (unchanged) | `# T\n` |
| `- ⏎`, `- [ ] ⏎`, `1. ⏎`, `> ⏎` | | the empty item/quote ends: an empty line (unchanged) | `` |
| `- x⏎`, `- [ ] x⏎`, `1. x⏎`, `> x⏎` | | the next item (open task, `2.`), next quote line (unchanged) | |
| `#⌫`, `-⌫`, `1.⌫` | | one character removed (`1.⌫` → `1`) | |
| `# ⌫`, `- ⌫`, `1. ⌫`, `> ⌫`, `- [ ] ⌫` right after typing the space | | only the space goes (W7): `#`, `-`, `1.`, `>`, `- [ ]` as text | |
| `- [ ] x` with ⌫ at `x`'s start | | a paragraph `x` (W7) | |
| `---⌫` | | `--` | |
| ```` ```⌫ ```` | | ```` `` ```` | |
| `#⇥`, `# ⇥`, `# T⇥`, `>⇥`, `---⇥`, ```` ```⇥ ````, `\|…\|⇥` | | a tab where the caret is (unchanged; never an indent that turns the line into code) | |
| `-⇥`, `1.⇥` | | a tab (they are text, W2) | |
| `- ⇥`, `- x⇥`, `- [ ] ⇥`, `1. x⇥` as a list's first item | | nothing (W8) | |
| any `⇧⇥` at the top level | | nothing | |
| `- [ ] a⏎⏎` | | list ends, a blank line, the caret on a new line | `- [ ] a\n\n` |
| `- [ ] a⏎⌫` | | the same as Enter (W7) | `- [ ] a\n\n` |
| `- [ ] a⏎⇥` | | an empty nested task (B4) | `- [ ] a\n  - [ ] ` |
| `- [ ] a⏎⇥⏎` (D8) | | out one level: an empty top-level task | `- [ ] a\n- [ ] ` |
| `- [ ] a⏎⇥⏎⏎` | | the list ends | `- [ ] a\n\n` |
| `- [ ] a⏎⇥⇧⇥` (S23, S44) | | an empty top-level task | `- [ ] a\n- [ ] ` |
| `- [ ] a⏎⇥⌫` | | out one level (as Enter) | `- [ ] a\n- [ ] ` |
| `- [ ] a⏎⇥b⇧⇥`, `⏎` | | `- [ ] b` top level; a new nested open task | |
| `- [ ] a⏎b⌘←⌫` (D6) | | `b` a paragraph after the list | `- [ ] a\n\nb` |
| … `⌫⌫` | | `b` joins `a` | `- [ ] ab` |
| `- [x] done⏎` | | a new open task | `- [x] done\n- [ ] ` |
| `- a⏎⇥⏎`, `- a⏎⇥⇧⇥` | | an empty top-level bullet | `- a\n- ` |
| `> q⏎⏎after` (B5) | | `after` is a paragraph | `> q\n\nafter` |
| ```` ```⏎code↓ ```` (B6) | | the caret on the line after the block | |
| `\| a \| b \|⏎1⇥2⏎` (D7) | | the table ends (unchanged, Typora's rule) | |
| `2024. x` (D11) | | a numbered item 2024 (every app reads it so) | |

## 5. The writing-sessions catalogue, settled

| Item | Settled by | Sessions to change |
|---|---|---|
| **B1** lone marker vanishes | W2 (bare marker is text) and W3 (space commits); `1.⌫` gives `1` | S43 (focus), S01 S02 S04 S05 S06 S14 S15 S16 S21 S22 S23 S24 S25 S27 S32 S33 S34 S35 S37 S38 S41 S42: the B1 echoes become passes |
| **B2** `-` under a line makes it a heading | W5 + W3: `something` never changes while typing; `- ` shows a bullet | S20 passes as is; S17 by W6 |
| **B3** Tab on an empty bullet heads the item above | W5 (nested underline waits) + W3 (shows as an empty nested bullet) | S37 |
| **B4** Tab/⇧Tab on an empty task | W8 (a bug: the empty task must count as an item) | S02 S23 S44: the writer's expected bytes stand |
| **B5** leaving a quote in Line mode | W7: the blank line is written | S06 |
| **B6** ↓ stops on the closing fence | W9 (Obsidian has the same bug; Typora goes to its language field) | S09 |
| **B7** ```` ``` ```` above text turns the page to code | W5 (fence waits until Enter); fallback (f) | S36 |
| **D1** marker hidden on the caret's line | W4: heading markers show in the caret's line; other block markers show as source once the caret steps into them (W10) | `echo <sp>` allowances after `#␣` become "`#␣` shown muted" |
| **D2** rule at the third dash | W5: dashes stay until Enter/leaving (Typora's timing) | S16 |
| **D3** code card padding moves the line | the card appears on Enter (W5), with the closing fence; the move stays, now at Enter | S09 S36 |
| **D4** `-␣⌫` removes the whole bullet | W7: only the space right after it was typed; `-` stays as text | S43 (final bytes unchanged: its second ⌫ removes the `-`) |
| **D5** ⌘B ⌘B un-bolds | not measured here (synthetic ⌘ keys didn't arrive) | — |
| **D6** ⌫ on an empty task takes the box first | W7: the whole marker at once (real Typora does that: `- [ ] a\n\n  `; pile's box-first matches no measured editor) | S42 → `- [ ] a\n\nb` (Q3) |
| **D7** Enter on a table's last row | keep: leave the table (real Typora measured the same; Obsidian has no table editing) | S39 stays `unsure` → Q5 |
| **D8** Enter on an empty nested item | keep: out one level (Obsidian; Notes and Docs per writing-sessions); old pile ended the list; real Typora makes it a paragraph inside the parent | S40 → `- [ ] pack\n  - [ ] passport\n- [ ] tickets` (Q2) |
| **D9** pasted URL | out of scope here | — |
| **D10** `text⏎---` | W5 while typing, W6 on Enter: a rule with a blank line above | S17 → `First part.\n\n---\n\nSecond part.` (Q4) |
| **D11** `2024.␣` | keep a list: Typora, Obsidian and old pile all read it so (Typora didn't escape it here) | S32 |

## 6. Questions only Sahil can answer

1. **Heading markers on the caret's line (W4/D1):** inline, so the heading's text moves right by `# `'s width when
   the caret arrives (Obsidian), or hanging in the margin so nothing moves (iA Writer; needs margin)?
2. **Enter on an empty nested item (D8):** out one level (Obsidian, Notes, Docs, pile now) or end the whole list
   (the old editor)?
3. **Backspace at a task's start (D6):** the whole `- [ ] ` at once (real Typora; recommended) or the box first,
   then the bullet (pile now)?
4. **`---` + Enter straight under a line (D10):** a rule, pile writing the blank line (recommended), or the
   heading CommonMark makes of it?
5. **Enter in a table's last row (D7):** leave the table (Typora, pile now) or add a row (spreadsheets)?
6. **Line Enter and other apps (§2):** pile's one-newline lines are one paragraph on GitHub and in Obsidian with
   Strict line breaks. Keep Line Enter as is (Obsidian's default reads it as pile shows it), switch pile to
   paragraph Enter (Typora's; a blank line per thought), or accept the mismatch only for GitHub?

**Answered (Sahil, 2026-10-25), and built:** (1) hanging in the left margin (changed to the line, below): the caret's heading line shows its
`#`s muted to the left of the text column, nothing moves when the caret arrives, and `# ` shows its `#` there at
once; (2) out one level; (3) the whole `- [ ] ` at once (a nested task moves out a level, a top-level one becomes a
paragraph), ⌫ right after the committing space removing only that space; (4) a rule, pile writing the blank line;
(5) leave the table; (6) **pile's Enter is now paragraph Enter** (Typora's; ⇧Enter a line break), so the B2 family
and B5 can't arise from Enter in pile; W6 stays for `EnterMode::Line`, which other hosts can choose. I4 gained I4′ as
worded in §4 (`docs/PLAN-editor.md`). The behaviour table above is Line mode; in pile's Paragraph mode the rows under
"Typed on the line right under a text line" are reached only with ⇧Enter. Rules W1–W10 live in `pile-markdown`
(provisional reading, bare markers, commands) and `pile-editor` (the caret's markers in the line, the provisional reading laid
out and its commit absorbed by the scroll anchor); the writing-sessions suite checks them key by key under both
Enter modes (`writing-sessions.md`, Status).

**Reverted (Sahil, 2026-10-25 evening), after trying it:** (6) is undone, pile's Enter writes one line break again
(`EnterMode::Line`; "I like the newline of the past gpui editor much more"). Lists still continue, ⇧Enter is a line
break too, and the B2 family under text is handled by W1–W6 as in Line mode; Paragraph Enter stays Typora's and
other hosts' option.

**Changed (Sahil, 2026-10-25, later), and built:** (1) the heading's `#`s show in the line, not the margin (W4): the
margin is gone, the text column, thread dots and author bars back where they were. W10 added: a list item's or
quote's marker shows as its editable source once ← steps into it, drawn again when the caret leaves; Vim's Normal
and Visual Tab and ⇧Tab nest and lift list items. Vim moved into its own crate, `crates/pile-vim` (no
dependencies), so the writing-sessions harness can run the real Vim on a `vim:` session (S49) as pile does.
Sessions S45–S49 check W10 key by key.
