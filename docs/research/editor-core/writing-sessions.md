# Writing sessions: the editor tested as a writer uses it

44 realistic writing sessions (a journal entry, a todo list built by typing, meeting notes, a table, a code snippet,
a typo fixed mid-line, …) replayed key by key through `pile_editor::MarkdownEditor` over `pile_markdown`, under
pile's configuration and Typora's, with what a writer relies on checked after **every** key. Written 2026-10-25,
on 4497655, after Sahil found the new editor finicky to write in ("test it like a user using it").

**Status (2026-10-25, after W1–W9 of [`writing-feel.md`](writing-feel.md) §4 and Sahil's answers there).** B1–B7
fixed; pile's Enter was paragraph Enter for an afternoon and is one line again (`EnterMode::Line`, Sahil reverted
it the evening of 2026-10-25 after trying it). The suite runs every session under `line` (pile's Enter, as shipped)
and `paragraph` (`EnterMode::Paragraph`); all 51 pass un-ignored, the only `allow`s left are W3's (a space commits a bullet,
number, box or bar and shows as it) and D10's fence hide on ↓ (S09). Locality exempts the one-step commit of a line
the page read differently while it was typed (I4′: the line above, its block, below an opening fence). What changed
for the writer: every lone marker shows as typed (`#`, `-`, `*`, `+`, `>`, `1.`, `2024.`: S01–S06, S14–S16, S21–S27,
S32–S35, S37–S38, S41–S43); a heading's `#`s show muted in the line while the caret is on it (S01, S04, S12,
S14, S33, S35, S46); a box ticked, a number retyped and a heading's level changed by editing the marker's source
once ← steps into it (W10: S45–S47), ⌘← and ⌃A from inside it land at the text (S48), and Vim's Tab and ⇧Tab nest
and lift items (S49, a `vim:` session the harness runs through `pile-vim`); Enter after text leaves a blank line (S01, S04, S06, S09, S12, S14, S20, S35, S36); `something⏎-`
never turns `something` into a heading (S20, B2) and Tab on an empty bullet never heads the item above (S37, B3);
Tab/⇧Tab nest and lift empty tasks (S02, S23, S44, B4); leaving a quote writes the blank line in Line mode (S06,
B5); ↓ from a code block's last line leaves it (S09, B6); ```` ``` ```` typed mid-page changes nothing below until
Enter closes it (S36, B7); `---` shows as dashes until Enter makes the rule, under text too (S16, S17); ⌫ on an
empty task ends the list in one press (S42), `- ␣⌫` gives back `-` and `1.⌫` gives `1` (S43); a table left by Enter
gets one blank line, not two (S07, S39). Headful replays on this build: `target/sessions/` 01, 02, 04, 06 (three
complete runs), 09, 17, 20, 23, 37, 42, 44, each `page.md` equal to the headless `pile` bytes. B8 did not recur;
`tests::writing` pins a quote typed key by key through a resize to its fresh layout. The driver twice delivered no
keys to a window it had just launched (blank frames, no `page.md`): 43's headful run is one of those. W10's
sessions 45, 46 and 48 replayed headful after a warm-up run of 01 (keys only: 45 and 46 reach their lines with ↑ and
↓, 47 keeps its clicks for the headless run), each `page.md` the expected bytes; 49 is a `vim:` session, headless only.
52–55 (2026-10-26) are `vim:` sessions too: `jk` typed as letters with no escape in the writer's Vim config (52) and
leaving Insert mode with one given as `vimrc:` (53, with a `<pause>` longer than `timeoutlen` typing both), commands
pile's Vim refuses by name, their notices checked with `said:` (54), and `:q!` keeping the page (55). 82–85 are
Vim's search on the page's highlights, checked with `<lit:…>` (what the search highlights after the keys before it):
every match while `/` is typed and Esc clearing them with the caret where it was (82), `n` and `N` moving the current
match with the matches kept through an edit (83), `:noh` clearing them and `n` bringing them back (84), and `d/word`
and `dn` before the page's search text is made applying their `d` when it lands (85, `set noincsearch`).

**Where things are.**
- Sessions: `crates/pile-editor/tests/sessions/*.session`, one per file, data only (format in the module doc of
  `crates/pile-editor/src/tests/sessions.rs`). Each holds the keys (`<enter>`, `<bs>`, `<tab>`, `<s-tab>`,
  `<cmd-b>`, `<pause>`, `<paste:…>`, `<click:…>`, `<click-box>`, typed text), the bytes a writer expects per setup
  (`unsure` where the expectation itself is open, with why), and the violations that are the design (`allow`) or a
  clear bug tracked elsewhere (`known`).
- Suite: `crates/pile-editor/src/tests/sessions.rs`, one `#[test]` per session (in-crate, because the checks read
  the laid-out units: kinds, insets, gutters, hidden runs). As written on 4497655: 35 sessions passed and the 9 that
  showed a clear bug were `#[ignore]`d. **Since W1–W9 (see Status below): all 44 pass, none ignored**, under the
  setups `line` (`EnterMode::Line`, as pile ships) and `paragraph` (the same page with `EnterMode::Paragraph`).
- Report: `cargo test -p pile-editor --lib writing_sessions_report -- --ignored` writes every violation with the
  page before and after to `target/sessions/report.md` / `report.json` (`SESSION=quote` filters).
- Headful: `cargo run -p pile --release --example session_replay -- <session>…` plays a session into a real pile
  window (its own scratch pile, `HOME` and sync account; keys only while that window is frontmost) and screenshots
  after every key into `target/sessions/<session>/NN.png`, with `sheet.png`, `index.html` and the saved `page.md`.
- Old editor: `/tmp/old-pile/sim` (scratch, not committed) replays the pile sessions against pile's raw-Markdown
  editor at 47a4603 using that commit's own `markdown::on_enter`, `ListItem`, `marks` (extracted from the
  worktree `/tmp/old-pile/wt`) and `Pad::new_line` / `Pad::indent_item` rules; output `/tmp/old-pile/old-editor.tsv`.

## Method (current)

**Setups.** *line*: `pile::pad::page_config` as shipped: `EnterMode::Line` (Enter writes one `\n`; W6's mode),
`LineBreaks::Shown`, `link_pasted_urls` on, history depth 10 000. *paragraph*: the same with `EnterMode::Paragraph`
(Enter starts a new paragraph, ⇧Enter writes one `\n`), Typora's Enter, which pile shipped for an afternoon of
2026-10-25 and other hosts can choose. Both page
mode, `EditorStyle::default()` without a max width, a 700 × 3000 window (the whole page laid out, never scrolled), a
manual clock advanced 150 ms per key and 3 s per `<pause>`. Typed characters go as keystrokes with their
`key_char` through the real keymap and the real Apple text system; `<s-tab>` goes as its action, because the
headless window would otherwise type a tab where a Mac types nothing (checked headful:
`target/sessions/23-nested-task-shift-tab/page.md`).

**Checks, after every key** (violations recorded, never stopping at the first):
- **echo**: a printable character just typed shows as itself at the caret: the unit's display text holds it
  (`DisplayUnit::to_display` over its bytes) and its line isn't collapsed. A closer typed over its auto-paired twin
  counts as shown where it stands; a heading's `#`s and their space, and a marker shown as its source, count as
  shown in the line (W4, W10). The time between keys (150 ms, three seconds for `<pause>`) passes for the editor's
  timers too, so a click's reveal freeze has ended by the next key, as it has for a writer.
- **locality**: every line the key didn't write in (followed through the key's `ChangeSet`) keeps its kind, its
  size (row height and text height), its inset and its gutter kind. Exempt: ⌘ keys, ⌃X and the checkbox click
  (all lines), Tab / ⇧Tab / Enter / Backspace on a list item (the lines of that list's block), and the one-step
  commit of a line the page read differently while it was typed (I4′, `Syntax::provisional`): the line above it,
  its block, and every line below an opening fence.
- **stability**: while the caret stays on the same source line, that line's row top stays where it was on screen
  (its own row may grow, wrap or gain a gutter).
- **undo symmetry**: Backspace right after a typed character gives back the bytes and the page from before it.
- **bytes**: the page's final bytes against the writer's expectation.

A violation's *signature* is its check, key and line (`echo # line="#"`), which is what `allow`/`known` name.

**Results.** All 44 sessions pass in both setups (88 runs), none ignored, final bytes as the writer expects in
every run but the two whose expectation is still `unsure` (07: the cell padding the editor writes, D7; 19: ⌘B
pressed twice, D5, not measured). The violations left are `allow`ed design: the space that commits a bullet,
number, box or quote bar shows as that structure (W3: 02, 04, 05, 06, 15, 20, 21, 23, 24, 25, 27, 32, 34, 35, 37,
38, 41, 42, 43), and in 09 the fence lines' hidden caret size on ↓ out of the block (D10).

**Expectations.** Written as a writer would expect, before running anything, then judged against what happened:
where the result differed only in bytes no writer sees (a rule followed by `\n\n` instead of `\n`) the
expectation took the editor's bytes; where the writer's intent can't be told from the keys, the session says
`unsure` and why. The expectations now follow the decided behaviour (`writing-feel.md` §5, §6).

## Historical baseline: the suite as first run on 4497655, before W1–W9

Everything from here to the end of this document (Summary, Clear bugs, Design questions, Old editor, Headful,
Sessions) records the editor at 4497655, run under the setups of that day: *pile* = `page_config` with
`EnterMode::Line`, *typora* = `Config::default()` (`EnterMode::Paragraph`, history depth 100). It is the baseline
the fixes in Status are measured against, not the current behaviour. Totals then, over the 83 runs (44 sessions ×
their setups): echo/locality/stability/undo violations by class B1 78, D1 66, B2 11, B7 10, B3 6, D3 4, D2 2, D4 2;
final bytes differed from the writer's expectation in 9 runs (B4 ×6, B6 ×2, B5 ×1), expectation unsure in 13.

## Summary

| | what the writer sees | sessions (focus first) | pile | typora | old pile |
|---|---|---|---|---|---|
| **B1** | a lone marker (`#`, `##`, `-`, `*`, `+`, `>`, `1.`, `2024.`) vanishes the moment it is typed; Backspace after `1.` takes both characters | **43**, 01 02 04 05 06 14 15 16 21 22 23 24 25 27 32 33 34 35 37 38 41 42 | yes | yes | no (all visible) |
| **B2** | a `-` typed on the line under text turns that text into a big heading, the `-` line collapses to nothing and the caret jumps onto the heading's end; back to normal at the first letter | **20**, 17 | yes | n/a (Enter leaves a blank line) | text turns bold accent, `-` stays visible |
| **B3** | Tab on the empty bullet Enter made turns the item above into a heading (same cause as B2, nested) | **37** | yes | yes | text turns bold accent |
| **B4** | Tab on the empty task Enter made writes an invisible tab (nothing seems to happen; the task never nests); ⇧Tab on an empty nested task does nothing | **23 44**, 02 | yes | yes | no: Tab nests by two spaces, ⇧Tab un-nests |
| **B5** | Enter, Enter to leave a quote: the next paragraph is still in the quote | **06** | yes | no | no |
| **B6** | ↓ from a code block's last line stops on the closing fence; typing there writes ```` ```Done. ```` and the code block no longer ends | **09** | yes | yes | (no closing fence written at all) |
| **B7** | typing ```` ``` ```` on a line above other text turns every line below into code until Enter, and the backticks hide while typed | **36** | yes | yes | lines below turn code-coloured; no closing fence |
| **B8** | headful only, seen once: the first line of a quote typed key by key drawn with growing gaps between letters | 06 (first headful run) | seen once | – | – |

Design questions (behaviour as built, kept by `allow` or `unsure` so the suite pins it until decided):
D1 marker hidden on the caret's line once complete; D2 a rule's dashes hide at the third dash; D3 a line becoming a
code card moves down by the card's padding; D4 Backspace right after `- ` removes the bullet, not the space; D5 ⌘B
pressed again un-bolds the word; D6 Backspace on an empty task removes the box first; D7 Enter on a table's last
row leaves the table, cell padding; D8 Enter on an empty nested item goes up one level (old pile ended the list);
D9 a pasted URL becomes `[url](url)` in pile; D10 `text⏎---` in pile's Line mode; D11 `2024. ` starts a list.

Nothing violated in: 03 (ticking tasks by click and ⌃X), 10 (typo fixed mid-line), 11 (deleting a bullet), 13
(⌘2/⌘0), 18 (emphasis typed), 26 (inserting into a numbered list renumbers), 28 (a long wrapping paragraph with
accents and an emoji), 29 (inline code), 30 (a link typed by hand: `[` and `(` pair, `]` and `)` step over), 31
(undo after a pause takes back only the last burst), 05 beyond B1 (a list growing past nine keeps every line's
inset), 07 and 39 beyond D7, 40 (D8 only), 44 (B4 bytes only).

## Clear bugs

### B1. A lone marker vanishes as it is typed

Keys: `#` (or `-`, `*`, `+`, `>`, `1.`) at the start of an empty line or page. CommonMark reads each as a complete
empty block (an empty heading, list item, quote), and the page hides block markers, so the character disappears:
`#` leaves an empty H1 row (text height 18.6 → 38.4, the caret grows), `-`/`*`/`+` a bullet, `1.` a number, `>` a
quote bar. The writer sees their key do something else than type. Focus: `43-lone-markers-change-of-mind`
(ignored), which also shows the undo asymmetry: `1.` then Backspace leaves `""`, not `1` (Backspace at an item's
start lifts the item, and `1.` already is one). Headful: `target/sessions/01-journal-entry/01.png` (after `#`: an
empty page with a tall caret). Not where a line can't start a block: under a paragraph line `+`, `*` and `1.` stay
text (an empty item can't interrupt a paragraph), which is why 22's `+1` only vanishes after a blank line.

Options, judged: (a) **don't render a block marker as structure until something follows it**, i.e. while the
block is only its marker (Typora and Obsidian both show `#` until the space); the space then completes it (D1).
Cost: one rule in the page's conceal for "marker-only block with the caret at its end"; files that really hold an
empty `#` line show it as `#` text with the caret there, and as an empty heading otherwise. (b) **reveal block
markers on the caret's line** (Obsidian's live preview): fixes B1 and answers D1 at once, but moves the line's
text sideways by the marker's width whenever the caret enters or leaves a heading or item (a stability cost on
every arrow key), and is the opposite of the Typora model the plan chose (D10). (c) both. (a) alone fixes what
the writer reported with the smallest change to the model; (b) is a larger product decision (D1).

### B2. A `-` under a line makes that line a heading (pile's Line mode)

Keys: `something⏎-␣a␣thing` (Sahil's report; session 20, ignored). After `-` the bytes are `something\n-`, a
setext H2: `something` goes from body to H2 (row 26 → 34 px, text 18.6 → 28.6), the `-` line is collapsed (no
height: the typed `-` is nowhere, the caret is drawn at the end of `something`, headful
`target/sessions/20-dash-under-text/11.png`), and the caret's row jumps 8 px. The space keeps it (`something\n- `
is still setext); the `a` turns it back (paragraph + list), jumping the other way. 17 is the same with `---`
(writer meant a rule, D10). Typora's Enter leaves a blank line, so it never meets this; pile's Enter writes one
line break, so every list started under a line passes through it. Old pile showed it too, as styling only
(`something` bold accent for two keys, the `-` visible).

Options: (a) **don't treat the caret's own line as a setext underline while it is being typed** (a `-`/`=` run
the caret stands at the end of is shown as typed; it becomes an underline once the caret leaves): the display
then never flips under the writer; the bytes are unchanged, so a file with a real setext heading shows as one.
(b) Drop `-` setext underlines in pile's parse (pile never writes them): non-CommonMark, and wrong for pages
pasted or synced from elsewhere. (c) In Line mode, Enter under a paragraph writes a blank line before a list
marker typed next (rewriting bytes behind the writer's back). (d) Show the collapsed underline line with the caret
on it (it keeps a row): the heading flip remains. (a) is the one that removes what the writer sees without
touching bytes; it must cover B3.

### B3. Tab on an empty bullet turns the item above into a heading

Keys: `-␣fruit⏎⇥apple` (session 37, ignored). Tab writes `- fruit\n  - `: inside the item, `fruit` over `-` is a
setext underline (B2's cause one level down). `fruit` loses its bullet and grows to H2, the nested line collapses,
the caret jumps 8 px; `a` puts it back. Headful `target/sessions/37-nested-bullets/09.png`. Old pile: the same
parse, as bold accent. Locality didn't flag the item line on Tab itself (Tab on a list item may restructure its
list), stability did, and locality caught the turn back. Fixed by B2 (a) if it covers nested underlines.

### B4. Tab and ⇧Tab on an empty task

Keys: `-␣[␣]␣pack⏎⇥passport` (23, ignored; 02 the long version). Tab on the `- [ ] ` that Enter made writes a tab
character after the box (`- [ ] \tpassport`): the task never nests and the tab is invisible, so it looks like
nothing happened. ⇧Tab on an empty *nested* task (`- [ ] pack\n  - [ ] passport⏎⇧⇥`, session 44, ignored) does
nothing (`structure::outdent` returns `None`); in the app the keystroke then types nothing, so the empty task
stays nested (headful `page.md` of 23 matches the headless bytes). Tab on a task with text (38) and ⇧Tab on an
empty nested plain bullet (probe, `- a\n  - b⏎⇧⇥c` → `- a\n  - b\n- c`) work; only the empty task fails,
[INFERENCE] because pulldown reads `- [ ] ` with nothing after as an item holding the text `[ ]`, not a task
(the comment on `structure::enter`'s empty-task rule says as much), so the list-item paths don't see an item to
move. Old pile: Tab nests by two spaces, ⇧Tab un-nests (its `ListItem::parse` reads `- [ ] ` as an item).

### B5. Leaving a quote with Enter in pile's Line mode keeps the next line in it

Keys: `>␣The best way out is always through.⏎— Robert Frost⏎⏎I keep coming back to this.` (06, ignored). The
second Enter on the empty `> ` line removes the `> ` and leaves one line break, so the next line is a lazy
continuation: shown inside the quote (bar and quote colour; headful `target/sessions/06-quote/81.png`), bytes
`…Frost\nI keep…`. Lists in the same mode leave with a blank line (24: `- [ ] water plants\n\nNext paragraph`),
Typora's Paragraph mode writes `\n\n` (06 typora passes), and old pile wrote the blank line. Fix: leaving a quote
writes a blank line in Line mode as leaving a list does.

### B6. ↓ out of a code block stops on its closing fence, and typing there breaks it

Keys: `Run this:⏎```⏎let x = 1;⏎let y = 2;↓Done.` (09, ignored). `` ``` ``⏎ writes the closing fence (and a final
`\n`); ↓ from the last code line puts the caret at the end of the closing fence (fences show while the caret is in
the block), and `Done.` is written onto it: ```` ```Done. ```` is not a closing fence, so the block now runs to
the end of the page. Headful `target/sessions/09-code-fence/` last frames. Expected: ↓ from the last code line
leaves the block (to the line after it, which exists here). Old pile had no auto-closing fence at all.

### B7. Three backticks typed above other lines turn the page below into code

Keys: start `Intro line.\n\nOutro line.`, click after `Intro line.`, `⏎```⏎x = 1` (36, ignored). The third
backtick opens an unclosed fence: every following line becomes code (`Outro line.` P → code, inset 0 → 12, text
18.6 → 16.3) until Enter writes the closing fence. The backticks themselves hide with the caret on them here,
while the same `` ``` `` at the end of a page shows (09, key 12): the fence's visibility depends on what follows
it. Old pile: the lines below turned code-coloured too, and stayed so (no closing fence written). Options: treat
an unclosed fence at the caret as a paragraph until Enter (Typora converts on Enter), or show it but don't
restyle the lines below until it is closed.

### B8. Letters spread apart on a quote's first line (headful, seen once)

In the first headful run of 06 the line typed after `>␣` was drawn with growing gaps between letters (`The b es t
w a y …`, wrapping early) while the bytes were right and the next quote line was normal. Not reproduced: the
headless suite (default style, caret x per character normal), pile's own headless render with pile's style typed
key by key (`cargo run -p pile --release --example snapshot` with `PILE_SNAPSHOT_KEYS`), and a second headful run
all draw it correctly. The frames of that run were overwritten by the re-run; the next replays of 06 are the way
to catch it again. [INFERENCE] stale shaped glyph positions reused for a changed unit (the window had just been
resized by the replay).

## Design questions

- **D1. A complete marker stays hidden on the caret's line.** After `#␣` the `#` never shows, even with the caret
  in the heading (Typora's model); Obsidian shows `#␣` on the caret's line. Sahil's first complaint was B1, but
  D1 decides whether a writer can see which heading level they are in. Allowed in every session (`echo <sp>`).
- **D2. A rule hides its dashes at the third dash.** 16: the line becomes a rule while typing `---` (the caret on
  it); Typora shows the dashes until Enter.
- **D3. A line that becomes a code card moves down by the card's padding** (6 px, 09 and 36): the line's own row
  growing, allowed.
- **D4. Backspace right after `-␣` removes the whole bullet** (43: `- ` → `""`, not `-`): Typora's "Backspace at
  an item's start lifts it". A writer who typed the space by mistake loses the dash too.
- **D5. ⌘B, type, ⌘B un-bolds the word** (19: `This is bold text.`): Typora's toggle; a word processor's writer
  expects the second ⌘B to end bold for what follows (`**bold**`).
- **D6. Backspace on an empty task removes the box first** (42: `- [ ] a\n- b`): one step at a time, as Typora;
  Notes and Docs remove the item's structure at once.
- **D7. Tables.** Enter on a table's last row leaves the table (39: `3\t4` typed as text after it; Tab from the
  last cell adds a row, 07). Cells are filled after the first padding space, so bytes read `| Mon  | Pasta  |`
  and later rows `| Tue     | Soup       |` (invisible to the writer, noisy in the file).
- **D8. Enter on an empty nested item goes up one level** (40: `- [ ] tickets` at the top level), as Typora, Notes
  and Docs. Old pile ended the whole list (`…passport\n\ntickets`). This is the Enter rule Sahil found different
  from the old editor.
- **D9. A pasted URL becomes `[url](url)` in pile** (08): `page_config` leaves `link_pasted_urls` at its default
  (on), while `Config::link_pasted_urls`'s doc says pile pastes URLs as written.
- **D10. `text⏎---` in pile's Line mode** (17): CommonMark makes `text` a heading; the writer meant a separator.
  B2's fix keeps the display still while typing; what the line becomes when the caret leaves is this question.
- **D11. `2024.␣` at a line's start is an ordered list** (32), numbered 2024; Typora escapes it (`2024\.`) when it
  knows the writer meant text.

## Old editor (47a4603) on the list and checklist sessions

Replayed with that commit's own rules; raw Markdown, so every character always shows (no B1) and nothing changes
size (setext shows as bold accent text, not a bigger row). Where the old editor met the writer and the new one
doesn't: 02, 23, 44 (Tab/⇧Tab on empty tasks, B4), 06 (leaving a quote, B5). Where the new one is better: 26
(inserting into a numbered list renumbers; old left `2. sugar\n2. eggs\n3. milk`), 27 (⇧Enter continues the item;
old `- item one\ncontinued here\nitem two`), 11/25/42 (Backspace on a marker removes the structure; old deleted
one character: `-second thought`, `-two`, `- [ ]b`), 09/36 (fences closed on Enter), 03 (ticking tasks).
Different by design: 40 (old ended the whole list on an empty nested task, D8), 16 (old wrote `---\nSecond part.`,
the same page). Both show the setext flip of 20 and 37 (old: style only).

## Headful

`target/sessions/<name>/` for 01-journal-entry, 20-dash-under-text, 23-nested-task-shift-tab, 37-nested-bullets,
06-quote and 09-code-fence, recorded on scratch piles under `/tmp/pile-sessions` (`PILE_SYNC_ACCOUNT=
headful-scratch`, `HOME` scratch) with `target/release/pile` built from 4497655. Every bug the headless run found
in these six shows the same way on screen (frames cited above), and each run's `page.md` holds the bytes pile
saved. One thing only the screen showed: B8. Keys go as CGEvents (drive.swift's calls, ported to the example), only
while the scratch window is frontmost; `<click:…>` sessions aren't replayable headful (they need the layout).

## Agreement with WritingFeel

WritingFeel (the rule-table agent) was sent the session directory and the findings above with three questions
(empty nested item: up one level or end the list, D8; Enter on a table's last row, D7; heading markers on the
caret's line, D1) and agreed the `/tmp/drive/screen.lock` scheme for headful runs. No rule table had arrived when
this was written, so the expectations here are the writer's as judged in this document; where its table settles
D1, D7 or D8 differently, the sessions' `unsure`/`allow` lines are the places to change.

## Sessions

Per session: the keys and bytes per setup, old pile's result, the headful frames, then each violation with its
key, the page before and after (`kind gutter text-height │ shown text`, `‸` the caret) and the bytes. Violations
of B1 and D1–D4 outside their focus session are listed by key only.

### 01-journal-entry: A journal entry: a heading, then two paragraphs

- **pile** `#␣Saturday<enter>Woke␣up␣late␣and␣made␣coffee.<enter><enter>Walked␣to␣the␣market.`: bytes as expected, `# Saturday\nWoke up late and made coffee.\n\nWalked to the market.`
- **typora** `#␣Saturday<enter>Woke␣up␣late␣and␣made␣coffee.<enter>Walked␣to␣the␣market.`: bytes as expected, `# Saturday\n\nWoke up late and made coffee.\n\nWalked to the market.`
- **old pile (47a4603)**: as expected, `# Saturday\nWoke up late and made coffee.\n\nWalked to the market.`
- **headful**: `target/sessions/01-journal-entry/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

Also: B1 at `#`, D1 at `<sp>`.

### 02-todo-list: A todo list built by typing: a task, more tasks, one nested, back out, a paragraph after (B4)

- **pile** `-␣[␣]␣buy␣milk<enter>call␣mum<enter><tab>find␣her␣new␣number<enter><shift-tab>book␣flights<enter><enter>That's␣it␣for␣today.`: bytes **differ**: got `- [ ] buy milk\n- [ ] call mum\n- [ ] \tfind her new number\n- [ ] book flights\n\nThat's it for today.`, the writer expects `- [ ] buy milk\n- [ ] call mum\n  - [ ] find her new number\n- [ ] book flights\n\nThat's it for today.`
- **typora** `-␣[␣]␣buy␣milk<enter>call␣mum<enter><tab>find␣her␣new␣number<enter><shift-tab>book␣flights<enter><enter>That's␣it␣for␣today.`: bytes **differ**: got `- [ ] buy milk\n- [ ] call mum\n- [ ] \tfind her new number\n- [ ] book flights\n\nThat's it for today.`, the writer expects `- [ ] buy milk\n- [ ] call mum\n  - [ ] find her new number\n- [ ] book flights\n\nThat's it for today.`
- **old pile (47a4603)**: as expected, `- [ ] buy milk\n- [ ] call mum\n  - [ ] find her new number\n- [ ] book flights\n\nThat's it for today.`

Also: B1 at `-`, D1 at `<sp>`.

### 03-check-tasks: Ticking tasks off: a click on one box, ⌃X on another

- **pile** `<click:buy milk><click-box><click:call mum><ctrl-x>`: bytes as expected, `- [x] buy milk\n- [x] call mum\n- [ ] book flights`
- **typora** `<click:buy milk><click-box><click:call mum><ctrl-x>`: bytes as expected, `- [x] buy milk\n- [x] call mum\n- [ ] book flights`
- **old pile (47a4603)**: differs, `- [ ] buy milk\n- [ ] call mum\n- [ ] book flights`; no equivalent for <click-box> <ctrl-x>

No violations.

### 04-meeting-notes: Meeting notes: `##` sections with bullets under each

- **pile** `##␣Agenda<enter>-␣budget<enter>hiring<enter><enter>##␣Decisions<enter>-␣hire␣two␣engineers<enter><enter>##␣Next␣steps<enter>-␣Sam␣drafts␣the␣job␣post`: bytes as expected, `## Agenda\n- budget\n- hiring\n\n## Decisions\n- hire two engineers\n\n## Next steps\n- Sam drafts the job post`
- **typora** `##␣Agenda<enter>-␣budget<enter>hiring<enter><enter>##␣Decisions<enter>-␣hire␣two␣engineers<enter><enter>##␣Next␣steps<enter>-␣Sam␣drafts␣the␣job␣post`: bytes as expected, `## Agenda\n\n- budget\n- hiring\n\n## Decisions\n\n- hire two engineers\n\n## Next steps\n\n- Sam drafts the job post`
- **old pile (47a4603)**: as expected, `## Agenda\n- budget\n- hiring\n\n## Decisions\n- hire two engineers\n\n## Next steps\n- Sam drafts the job post`

Also: B1 at `#`, D1 at `<sp>`, B1 at `-`.

### 05-numbered-past-nine: A numbered list that grows past nine

- **pile** `1.␣one<enter>two<enter>three<enter>four<enter>five<enter>six<enter>seven<enter>eight<enter>nine<enter>ten<enter>eleven`: bytes as expected, `1. one\n2. two\n3. three\n4. four\n5. five\n6. six\n7. seven\n8. eight\n9. nine\n10. ten\n11. eleven`
- **typora** `1.␣one<enter>two<enter>three<enter>four<enter>five<enter>six<enter>seven<enter>eight<enter>nine<enter>ten<enter>eleven`: bytes as expected, `1. one\n2. two\n3. three\n4. four\n5. five\n6. six\n7. seven\n8. eight\n9. nine\n10. ten\n11. eleven`
- **old pile (47a4603)**: as expected, `1. one\n2. two\n3. three\n4. four\n5. five\n6. six\n7. seven\n8. eight\n9. nine\n10. ten\n11. eleven`

Also: B1 at `.`, D1 at `<sp>`.

### 06-quote: A quote with its source, then a paragraph after it (B5 (pile))

- **pile** `>␣The␣best␣way␣out␣is␣always␣through.<enter>—␣Robert␣Frost<enter><enter>I␣keep␣coming␣back␣to␣this.`: bytes **differ**: got `> The best way out is always through.\n> — Robert Frost\nI keep coming back to this.`, the writer expects `> The best way out is always through.\n> — Robert Frost\n\nI keep coming back to this.`
- **typora** `>␣The␣best␣way␣out␣is␣always␣through.<enter>—␣Robert␣Frost<enter><enter>I␣keep␣coming␣back␣to␣this.`: bytes as expected, `> The best way out is always through.\n>\n> — Robert Frost\n\nI keep coming back to this.`
- **old pile (47a4603)**: as expected, `> The best way out is always through.\n> — Robert Frost\n\nI keep coming back to this.`
- **headful**: `target/sessions/06-quote/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

Also: B1 at `>`, D1 at `<sp>`.

### 07-table: A quick three-column table: the header typed, Enter, cells with Tab (Tab from the last cell adds a row), Enter to leave (D7)

- **pile** `|␣Day␣|␣Food␣|␣Cost␣|<enter>Mon<tab>Pasta<tab>12<tab>Tue<tab>Soup<tab>8<enter>Cheap␣week.`: bytes expectation unsure (the writer cares about the cells, not the padding the editor writes between pipes); got `| Day | Food | Cost |\n|---|---|---|\n| Mon  | Pasta  | 12  |\n| Tue     | Soup       | 8    |\n\n\nCheap week.`
- **typora** `|␣Day␣|␣Food␣|␣Cost␣|<enter>Mon<tab>Pasta<tab>12<tab>Tue<tab>Soup<tab>8<enter>Cheap␣week.`: bytes expectation unsure (the writer cares about the cells, not the padding the editor writes between pipes); got `| Day | Food | Cost |\n|---|---|---|\n| Mon  | Pasta  | 12  |\n| Tue     | Soup       | 8    |\n\n\nCheap week.`
- **old pile (47a4603)**: (expectation unsure), `| Day | Food | Cost |\nMon  Pasta  12  Tue  Soup  8\nCheap week.`

No violations.

### 08-pasted-link: A link pasted into a sentence, then one pasted over a word (D9)

- **pile** `Read␣this␣later:␣<paste:https://example.com/essay>␣—␣it's␣long.␣Also␣this<alt-shift-left><paste:https://example.com/b><cmd-right>.`: bytes expectation unsure (pile's page keeps `link_pasted_urls` at the default (on), though pile-markdown's doc says pile pastes URLs as written; a bare URL already reads as a link in pile); got `Read this later: [https://example.com/essay](https://example.com/essay) — it's long. Also [this](https://example.com/b).`
- **typora** `Read␣this␣later:␣<paste:https://example.com/essay>␣—␣it's␣long.␣Also␣this<alt-shift-left><paste:https://example.com/b><cmd-right>.`: bytes as expected, `Read this later: [https://example.com/essay](https://example.com/essay) — it's long. Also [this](https://example.com/b).`
- **old pile (47a4603)**: (expectation unsure), `Read this later: https://example.com/essay — it's long. Also thishttps://example.com/b.`; no equivalent for <alt-shift-left>

No violations.

### 09-code-fence: A code snippet in a fence, then a line of prose after it (B6)

- **pile** ```` Run␣this:<enter>```<enter>let␣x␣=␣1;<enter>let␣y␣=␣2;<down>Done. ````: bytes **differ**: got ```` Run this:\n```\nlet x = 1;\nlet y = 2;\n```Done.\n ````, the writer expects ```` Run this:\n```\nlet x = 1;\nlet y = 2;\n```\nDone. ````
- **typora** ```` Run␣this:<enter>```<enter>let␣x␣=␣1;<enter>let␣y␣=␣2;<down>Done. ````: bytes **differ**: got ```` Run this:\n\n```\nlet x = 1;\nlet y = 2;\n```Done.\n ````, the writer expects ```` Run this:\n\n```\nlet x = 1;\nlet y = 2;\n```\n\nDone. ````
- **old pile (47a4603)**: differs, ```` Run this:\n```\nlet x = 1;\nlet y = 2;Done. ````
- **headful**: `target/sessions/09-code-fence/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

Also: D3 at `` ` ``.

### 10-typo-fix: Fixing a typo mid-line, then going on at the end

- **pile** `I␣went␣to␣the␣stroe␣yesterday.<click:stroe><backspace><backspace><backspace>ore<cmd-right>␣It␣was␣closed.`: bytes as expected, `I went to the store yesterday. It was closed.`
- **typora** `I␣went␣to␣the␣stroe␣yesterday.<click:stroe><backspace><backspace><backspace>ore<cmd-right>␣It␣was␣closed.`: bytes as expected, `I went to the store yesterday. It was closed.`
- **old pile (47a4603)**: as expected, `I went to the store yesterday. It was closed.`

No violations.

### 11-remove-list-marker: Deleting a bullet to turn an item back into text

- **pile** `<click:first thought
- ><backspace>`: bytes as expected, `- first thought\n\nsecond thought`
- **typora** `<click:first thought
- ><backspace>`: bytes as expected, `- first thought\n\nsecond thought`
- **old pile (47a4603)**: differs, `- first thought\n-second thought`

No violations.

### 12-heading-after-writing: Turning a line into a heading after writing it: `# ` typed at its start

- **pile** `Groceries<cmd-left>#␣<cmd-right><enter>Eggs`: bytes as expected, `# Groceries\nEggs`
- **typora** `Groceries<cmd-left>#␣<cmd-right><enter>Eggs`: bytes as expected, `# Groceries\n\nEggs`
- **old pile (47a4603)**: as expected, `# Groceries\nEggs`

Also: D1 at `<sp>`.

### 13-heading-by-shortcut: Turning a line into a heading with ⌘2, then back to text with ⌘0

- **pile** `Plans<cmd-2><cmd-0><cmd-right><shift-enter>Trip`: bytes as expected, `Plans\nTrip`
- **typora** `Plans<cmd-2><cmd-0><cmd-right><shift-enter>Trip`: bytes as expected, `Plans\nTrip`
- **old pile (47a4603)**: as expected, `Plans\nTrip`; no equivalent for <cmd-2> <cmd-0>

No violations.

### 14-under-a-heading: Writing directly under a heading, a line per thought

- **pile** `#␣Plans<enter>Go␣running<enter>Call␣the␣bank<enter>Buy␣a␣lamp`: bytes as expected, `# Plans\nGo running\nCall the bank\nBuy a lamp`
- **typora** `#␣Plans<enter>Go␣running<enter>Call␣the␣bank<enter>Buy␣a␣lamp`: bytes as expected, `# Plans\n\nGo running\n\nCall the bank\n\nBuy a lamp`
- **old pile (47a4603)**: as expected, `# Plans\nGo running\nCall the bank\nBuy a lamp`

Also: B1 at `#`, D1 at `<sp>`.

### 15-list-then-paragraph: A short list, then a paragraph after it

- **pile** `-␣apples<enter>pears<enter><enter>That␣should␣do.`: bytes as expected, `- apples\n- pears\n\nThat should do.`
- **typora** `-␣apples<enter>pears<enter><enter>That␣should␣do.`: bytes as expected, `- apples\n- pears\n\nThat should do.`
- **old pile (47a4603)**: as expected, `- apples\n- pears\n\nThat should do.`

Also: B1 at `-`, D1 at `<sp>`.

### 16-separator: `---` as a separator between two parts, a blank line before it

- **pile** `First␣part.<enter><enter>---<enter>Second␣part.`: bytes as expected, `First part.\n\n---\n\nSecond part.`
- **typora** `First␣part.<enter>---<enter>Second␣part.`: bytes as expected, `First part.\n\n---\n\nSecond part.`
- **old pile (47a4603)**: differs, `First part.\n\n---\nSecond part.`

Also: B1 at `-`, D2 at `-`.

### 17-separator-straight-under: `---` typed on the line straight under a paragraph (pile's Enter writes one line break) (D10)

- **pile** `First␣part.<enter>---<enter>Second␣part.`: bytes expectation unsure (CommonMark reads `text\n---` as a setext heading; the writer meant a separator, which needs a blank line in the bytes, or the editor to write one); got `First part.\n---\nSecond part.`
- **old pile (47a4603)**: (expectation unsure), `First part.\n---\nSecond part.`; style changes: step 12 Char('-'): line "First part." P→H

- pile key 12 `-`: **B2** echo: '-' its line takes no height (collapsed); **B2** locality: kind P→H2; size 26.0/18.6→34.0/28.6; **B2** stability: the caret's line moved +8.0 px; its own line went blank→H2(collapsed). Bytes `First part.\n` → `First part.\n-`.

  ~~~
  before:
  P                    18.6 │First part.
  blank                19.2 │‸
  after:
  H2                   28.6 │First part.
  H2(collapsed)        28.8 │‸
  ~~~

- pile key 13 `-`: **B2** echo: '-' its line takes no height (collapsed). Bytes `First part.\n-` → `First part.\n--`.

  ~~~
  before:
  H2                   28.6 │First part.
  H2(collapsed)        28.8 │‸
  after:
  H2                   28.6 │First part.
  H2(collapsed)        28.8 │‸
  ~~~

- pile key 14 `-`: **B2** echo: '-' its line takes no height (collapsed). Bytes `First part.\n--` → `First part.\n---`.

  ~~~
  before:
  H2                   28.6 │First part.
  H2(collapsed)        28.8 │‸
  after:
  H2                   28.6 │First part.
  H2(collapsed)        28.8 │‸
  ~~~

### 18-emphasis-typed: Emphasis typed inline with asterisks

- **pile** `This␣is␣*really*␣important␣and␣**bold**␣too.`: bytes as expected, `This is *really* important and **bold** too.`
- **typora** `This␣is␣*really*␣important␣and␣**bold**␣too.`: bytes as expected, `This is *really* important and **bold** too.`
- **old pile (47a4603)**: as expected, `This is *really* important and **bold** too.`

No violations.

### 19-bold-by-shortcut: Bold with ⌘B around a word as it is typed (D5)

- **pile** `This␣is␣<cmd-b>bold<cmd-b>␣text.`: bytes expectation unsure (⌘B pressed again after the bold word takes the bold off it (Typora's toggle); a word processor's writer expects it to end bold for what follows and keep the word bold); got `This is bold text.`
- **typora** `This␣is␣<cmd-b>bold<cmd-b>␣text.`: bytes expectation unsure (⌘B pressed again after the bold word takes the bold off it (Typora's toggle); a word processor's writer expects it to end bold for what follows and keep the word bold); got `This is bold text.`
- **old pile (47a4603)**: (expectation unsure), `This is bold text.`; no equivalent for <cmd-b> <cmd-b>

No violations.

### 20-dash-under-text: Sahil's report: a line, Enter, then a bulleted line under it

- **pile** `something<enter>-␣a␣thing`: bytes as expected, `something\n- a thing`
- **old pile (47a4603)**: as expected, `something\n- a thing`; style changes: step 10 Char('-'): line "something" P→H | step 12 Char('a'): line "something" H→P
- **headful**: `target/sessions/20-dash-under-text/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

- pile key 10 `-`: **B2** echo: '-' its line takes no height (collapsed); **B2** locality: kind P→H2; size 26.0/18.6→34.0/28.6; **B2** stability: the caret's line moved +8.0 px; its own line went blank→H2(collapsed). Frames `10.png` → `11.png`. Bytes `something\n` → `something\n-`.

  ~~~
  before:
  P                    18.6 │something
  blank                19.2 │‸
  after:
  H2                   28.6 │something
  H2(collapsed)        28.8 │‸
  ~~~

- pile key 11 `<sp>`: **B2** echo: ' ' its line takes no height (collapsed). Frames `11.png` → `12.png`. Bytes `something\n-` → `something\n- `.

  ~~~
  before:
  H2                   28.6 │something
  H2(collapsed)        28.8 │‸
  after:
  H2                   28.6 │something
  H2(collapsed)        28.8 │‸
  ~~~

- pile key 12 `a`: **B2** locality: kind H2→P; size 34.0/28.6→26.0/18.6; **B2** stability: the caret's line moved -8.0 px; its own line went H2(collapsed)→ul·1. Frames `12.png` → `13.png`. Bytes `something\n- ` → `something\n- a`.

  ~~~
  before:
  H2                   28.6 │something
  H2(collapsed)        28.8 │‸
  after:
  P                    18.6 │something
  ul·1              •  18.6 │       a‸
  ~~~

### 21-lone-dash: A bullet typed on an empty page

- **pile** `-␣milk`: bytes as expected, `- milk`
- **typora** `-␣milk`: bytes as expected, `- milk`
- **old pile (47a4603)**: as expected, `- milk`

Also: B1 at `-`, D1 at `<sp>`.

### 22-prose-starting-with-symbols: Thoughts that start with a symbol but are prose (a tag, +1, emphasis, a decimal), a blank line between

- **pile** `#travel␣ideas<enter><enter>+1␣for␣Lisbon<enter><enter>*not*␣by␣car<enter><enter>1.5␣hours␣by␣train`: bytes as expected, `#travel ideas\n\n+1 for Lisbon\n\n*not* by car\n\n1.5 hours by train`
- **old pile (47a4603)**: as expected, `#travel ideas\n\n+1 for Lisbon\n\n*not* by car\n\n1.5 hours by train`

Also: B1 at `#`, B1 at `+`, B1 at `*`, B1 at `.`.

### 23-nested-task-shift-tab: Sahil's report: an empty nested task, ⇧Tab to come back out (B4)

- **pile** `-␣[␣]␣pack<enter><tab>passport<enter><shift-tab>tickets`: bytes **differ**: got `- [ ] pack\n- [ ] \tpassport\n- [ ] tickets`, the writer expects `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **typora** `-␣[␣]␣pack<enter><tab>passport<enter><shift-tab>tickets`: bytes **differ**: got `- [ ] pack\n- [ ] \tpassport\n- [ ] tickets`, the writer expects `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **old pile (47a4603)**: as expected, `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **headful**: `target/sessions/23-nested-task-shift-tab/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

Also: B1 at `-`, D1 at `<sp>`.

### 24-enter-twice-ends-checklist: Enter twice at the end of a checklist, then a paragraph

- **pile** `-␣[␣]␣water␣plants<enter><enter>Next␣paragraph`: bytes as expected, `- [ ] water plants\n\nNext paragraph`
- **typora** `-␣[␣]␣water␣plants<enter><enter>Next␣paragraph`: bytes as expected, `- [ ] water plants\n\nNext paragraph`
- **old pile (47a4603)**: as expected, `- [ ] water plants\n\nNext paragraph`

Also: B1 at `-`, D1 at `<sp>`.

### 25-backspace-empty-bullet: Backspace on the empty bullet Enter made, then plain text

- **pile** `-␣one<enter><backspace>two`: bytes as expected, `- one\n\ntwo`
- **typora** `-␣one<enter><backspace>two`: bytes as expected, `- one\n\ntwo`
- **old pile (47a4603)**: differs, `- one\n-two`

Also: B1 at `-`, D1 at `<sp>`.

### 26-insert-into-numbered-list: Adding an item in the middle of a numbered list

- **pile** `<click:flour><enter>sugar`: bytes as expected, `1. flour\n2. sugar\n3. eggs\n4. milk`
- **typora** `<click:flour><enter>sugar`: bytes as expected, `1. flour\n2. sugar\n3. eggs\n4. milk`
- **old pile (47a4603)**: differs, `1. flour\n2. sugar\n2. eggs\n3. milk`

No violations.

### 27-line-break-in-item: ⇧Enter for a second line inside a list item, then the next item

- **pile** `-␣item␣one<shift-enter>continued␣here<enter>item␣two`: bytes as expected, `- item one\n  continued here\n- item two`
- **typora** `-␣item␣one<shift-enter>continued␣here<enter>item␣two`: bytes as expected, `- item one\n  continued here\n- item two`
- **old pile (47a4603)**: differs, `- item one\ncontinued here\nitem two`

Also: B1 at `-`, D1 at `<sp>`.

### 28-long-paragraph: A long paragraph that wraps, with accents and an emoji

- **pile** `Café␣at␣nine␣☕␣—␣the␣naïve␣plan␣was␣to␣write␣for␣an␣hour␣before␣anyone␣else␣woke␣up,␣and␣it␣mostly␣worked␣until␣the␣neighbour's␣dog␣decided␣otherwise.`: bytes as expected, `Café at nine ☕ — the naïve plan was to write for an hour before anyone else woke up, and it mostly worked until the neighbour's dog decided otherwise.`
- **typora** `Café␣at␣nine␣☕␣—␣the␣naïve␣plan␣was␣to␣write␣for␣an␣hour␣before␣anyone␣else␣woke␣up,␣and␣it␣mostly␣worked␣until␣the␣neighbour's␣dog␣decided␣otherwise.`: bytes as expected, `Café at nine ☕ — the naïve plan was to write for an hour before anyone else woke up, and it mostly worked until the neighbour's dog decided otherwise.`
- **old pile (47a4603)**: as expected, `Café at nine ☕ — the naïve plan was to write for an hour before anyone else woke up, and it mostly worked until the neighbour's dog decided otherwise.`

No violations.

### 29-inline-code: Inline code typed with backticks

- **pile** `` Run␣`cargo␣test`␣first. ``: bytes as expected, `` Run `cargo test` first. ``
- **typora** `` Run␣`cargo␣test`␣first. ``: bytes as expected, `` Run `cargo test` first. ``
- **old pile (47a4603)**: as expected, `` Run `cargo test` first. ``

No violations.

### 30-link-typed: A link typed by hand

- **pile** `See␣[the␣docs](https://example.com)␣for␣more.`: bytes as expected, `See [the docs](https://example.com) for more.`
- **typora** `See␣[the␣docs](https://example.com)␣for␣more.`: bytes as expected, `See [the docs](https://example.com) for more.`
- **old pile (47a4603)**: as expected, `See [the docs](https://example.com) for more.`

No violations.

### 31-undo-after-pause: Two sentences with a pause between, then ⌘Z

- **pile** `First␣sentence.<pause>␣Second␣one.<pause><cmd-z>`: bytes as expected, `First sentence.`
- **typora** `First␣sentence.<pause>␣Second␣one.<pause><cmd-z>`: bytes as expected, `First sentence.`
- **old pile (47a4603)**: differs, `First sentence. Second one.`; no equivalent for <cmd-z>

No violations.

### 32-year-at-line-start: A line that starts with a year and a full stop (D11)

- **pile** `2024.␣What␣a␣year.`: bytes expectation unsure (CommonMark reads `2024. ` at a line's start as an ordered list item numbered 2024; the writer meant a sentence (the escape `2024\.` is what Typora writes when it knows)); got `2024. What a year.`
- **old pile (47a4603)**: (expectation unsure), `2024. What a year.`

Also: B1 at `.`, D1 at `<sp>`.

### 33-backspace-heading-to-text: Backspace at a heading's start turns it back into text

- **pile** `#␣Title<cmd-left><backspace>`: bytes as expected, `Title`
- **typora** `#␣Title<cmd-left><backspace>`: bytes as expected, `Title`
- **old pile (47a4603)**: differs, `# Title`

Also: B1 at `#`, D1 at `<sp>`.

### 34-star-bullets: A list with `*` bullets

- **pile** `*␣one<enter>two`: bytes as expected, `* one\n* two`
- **typora** `*␣one<enter>two`: bytes as expected, `* one\n* two`
- **old pile (47a4603)**: as expected, `* one\n* two`

Also: B1 at `*`, D1 at `<sp>`.

### 35-task-list-under-heading: A checklist under a heading, a paragraph after, in pile's line-per-thought writing

- **pile** `##␣Today<enter>-␣[␣]␣write<enter>run<enter><enter>Felt␣good.`: bytes as expected, `## Today\n- [ ] write\n- [ ] run\n\nFelt good.`
- **old pile (47a4603)**: as expected, `## Today\n- [ ] write\n- [ ] run\n\nFelt good.`

Also: B1 at `#`, D1 at `<sp>`, B1 at `-`.

### 36-code-fence-mid-page: Adding a code snippet between two lines already written

- **pile** ```` <click:Intro line.><enter>```<enter>x␣=␣1<click:Outro line.> ````: bytes as expected, ```` Intro line.\n```\nx = 1\n```\n\nOutro line. ````
- **typora** ```` <click:Intro line.><enter>```<enter>x␣=␣1<click:Outro line.> ````: bytes as expected, ```` Intro line.\n\n```\nx = 1\n```\n\nOutro line. ````
- **old pile (47a4603)**: differs, ```` Intro line.\n```\nx = 1\n\nOutro line. ````; style changes: step 4 Char('`'): line "Outro line." P→C

- pile key 4, typora key 4 `` ` ``: **B7** echo: '`' hidden; **B7** locality: kind blank→code; size 26.0/19.2→23.0/16.8; indent 0.0→12.0; **B7** locality: kind P→code; size 26.0/18.6→23.0/16.3; indent 0.0→12.0. Bytes ``` Intro line.\n``\n\nOutro line. ``` → ```` Intro line.\n```\n\nOutro line. ````.

  ~~~
  before:
  P                    18.6 │Intro line.
  P                    18.6 │``‸
  blank                19.2 │
  P                    18.6 │Outro line.
  after:
  P                    18.6 │Intro line.
  code                 16.8 │   ‸
  code                 16.8 │   
  code                 16.3 │   Outro line.
  ~~~

- pile key 5, typora key 5 `<enter>`: **B7** locality: kind code→blank; size 23.0/16.8→26.0/19.2; indent 12.0→0.0; **B7** locality: kind code→P; size 23.0/16.3→26.0/18.6; indent 12.0→0.0. Bytes ```` Intro line.\n```\n\nOutro line. ```` → ```` Intro line.\n```\n\n```\n\nOutro line. ````.

  ~~~
  before:
  P                    18.6 │Intro line.
  code                 16.8 │   ‸
  code                 16.8 │   
  code                 16.3 │   Outro line.
  after:
  P                    18.6 │Intro line.
  code                 16.8 │   
  code                 16.8 │   ‸
  code                 16.8 │   
  blank                19.2 │
  P                    18.6 │Outro line.
  ~~~

Also: D3 at `` ` ``.

### 37-nested-bullets: Bullets with a nested level: Tab right after Enter, ⇧Tab to come back

- **pile** `-␣fruit<enter><tab>apple<enter>pear<enter><shift-tab>veg`: bytes as expected, `- fruit\n  - apple\n  - pear\n- veg`
- **typora** `-␣fruit<enter><tab>apple<enter>pear<enter><shift-tab>veg`: bytes as expected, `- fruit\n  - apple\n  - pear\n- veg`
- **old pile (47a4603)**: as expected, `- fruit\n  - apple\n  - pear\n- veg`; style changes: step 8 Key("tab"): line "- fruit" P→H | step 9 Char('a'): line "- fruit" H→P
- **headful**: `target/sessions/37-nested-bullets/` (`index.html` names each frame's key; frame NN is the window after key NN, 00 before the first; `page.md` the bytes pile saved)

- pile key 8, typora key 8 `<tab>`: **B3** stability: the caret's line moved +8.0 px; its own line went ul·1→H2·1(collapsed). Frames `08.png` → `09.png`. Bytes `- fruit\n- ` → `- fruit\n  - `.

  ~~~
  before:
  ul·1              •  18.6 │       fruit
  ul·1              •  19.2 │       ‸
  after:
  H2·1                 28.6 │       fruit
  H2·1(collapsed)       28.8 │       ‸
  ~~~

- pile key 9, typora key 9 `a`: **B3** locality: kind H2·1→ul·1; size 34.0/28.6→26.0/18.6; gutter ""→"marker"; **B3** stability: the caret's line moved -8.0 px; its own line went H2·1(collapsed)→ul·2. Frames `09.png` → `10.png`. Bytes `- fruit\n  - ` → `- fruit\n  - a`.

  ~~~
  before:
  H2·1                 28.6 │       fruit
  H2·1(collapsed)       28.8 │       ‸
  after:
  ul·1              •  18.6 │       fruit
  ul·2              ◦  18.6 │              a‸
  ~~~

Also: B1 at `-`, D1 at `<sp>`.

### 38-tab-after-typing-task: A task typed, then nested with Tab from its text's start

- **pile** `-␣[␣]␣pack<enter>passport<cmd-left><tab>`: bytes as expected, `- [ ] pack\n  - [ ] passport`
- **typora** `-␣[␣]␣pack<enter>passport<cmd-left><tab>`: bytes as expected, `- [ ] pack\n  - [ ] passport`
- **old pile (47a4603)**: as expected, `- [ ] pack\n  - [ ] passport`

Also: B1 at `-`, D1 at `<sp>`.

### 39-table-enter-for-next-row: Filling a table row by row with Enter, as in a spreadsheet (D7)

- **pile** `|␣a␣|␣b␣|<enter>1<tab>2<enter>3<tab>4`: bytes expectation unsure (Enter on a table's last row leaves the table (Typora's rule, e6/tables.md); a spreadsheet's writer expects a new row. Which one a writer reaches for first is the question); got `| a | b |\n|---|---|\n| 1  | 2  |\n\n\n3\t4`
- **typora** `|␣a␣|␣b␣|<enter>1<tab>2<enter>3<tab>4`: bytes expectation unsure (Enter on a table's last row leaves the table (Typora's rule, e6/tables.md); a spreadsheet's writer expects a new row. Which one a writer reaches for first is the question); got `| a | b |\n|---|---|\n| 1  | 2  |\n\n\n3\t4`
- **old pile (47a4603)**: (expectation unsure), `| a | b |\n1  2\n3  4`

No violations.

### 40-enter-on-empty-nested-task: Enter on an empty nested task: back out one level and go on (D8)

- **pile** `<enter><enter>tickets`: bytes expectation unsure (Typora, Apple Notes and Google Docs take an empty nested item out one level (what the editor does); pile's old editor ended the whole list (47a4603 `on_enter`: `- [ ] pack\n  - [ ] passport\n\ntickets`)); got `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **typora** `<enter><enter>tickets`: bytes expectation unsure (Typora, Apple Notes and Google Docs take an empty nested item out one level (what the editor does); pile's old editor ended the whole list (47a4603 `on_enter`: `- [ ] pack\n  - [ ] passport\n\ntickets`)); got `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **old pile (47a4603)**: (expectation unsure), `- [ ] pack\n  - [ ] passport\n\ntickets`

No violations.

### 41-done-task-then-enter: Enter after a ticked task: the next one starts open

- **pile** `-␣[x]␣done<enter>next`: bytes as expected, `- [x] done\n- [ ] next`
- **typora** `-␣[x]␣done<enter>next`: bytes as expected, `- [x] done\n- [ ] next`
- **old pile (47a4603)**: as expected, `- [x] done\n- [ ] next`

Also: B1 at `-`, D1 at `<sp>`.

### 42-backspace-empty-task: Backspace on the empty task Enter made, then plain text (D6)

- **pile** `-␣[␣]␣a<enter><backspace>b`: bytes expectation unsure (Backspace on an empty task takes the box off first and leaves a bullet (Typora's one-step-at-a-time); Apple Notes and Google Docs take the whole item's structure off at once); got `- [ ] a\n- b`
- **typora** `-␣[␣]␣a<enter><backspace>b`: bytes expectation unsure (Backspace on an empty task takes the box off first and leaves a bullet (Typora's one-step-at-a-time); Apple Notes and Google Docs take the whole item's structure off at once); got `- [ ] a\n- b`
- **old pile (47a4603)**: (expectation unsure), `- [ ] a\n- [ ]b`

Also: B1 at `-`, D1 at `<sp>`.

### 43-lone-markers-change-of-mind: Starting a line with a marker, changing one's mind with Backspace, writing plain text

- **pile** `#<backspace>-<backspace>><backspace>*<backspace>+<backspace>1.<backspace><backspace>-␣<backspace><backspace>Plain␣text`: bytes as expected, `Plain text`
- **typora** `#<backspace>-<backspace>><backspace>*<backspace>+<backspace>1.<backspace><backspace>-␣<backspace><backspace>Plain␣text`: bytes as expected, `Plain text`
- **old pile (47a4603)**: as expected, `Plain text`

- pile key 0, typora key 0 `#`: **B1** echo: '#' hidden. Bytes `` → `#`.

  ~~~
  before:
  after:
  H1                   38.4 │‸
  ~~~

- pile key 14, typora key 14 `-`: **B1** echo: '-' hidden. Bytes `` → `-`.

  ~~~
  before:
  after:
  ul·1              •  19.2 │       ‸
  ~~~

- pile key 4, typora key 4 `>`: **B1** echo: '>' hidden. Bytes `` → `>`.

  ~~~
  before:
  after:
  >P                   19.2 │       ‸
  ~~~

- pile key 6, typora key 6 `*`: **B1** echo: '*' hidden. Bytes `` → `*`.

  ~~~
  before:
  after:
  ul·1              •  19.2 │       ‸
  ~~~

- pile key 8, typora key 8 `+`: **B1** echo: '+' hidden. Bytes `` → `+`.

  ~~~
  before:
  after:
  ul·1              •  19.2 │       ‸
  ~~~

- pile key 11, typora key 11 `.`: **B1** echo: '.' hidden. Bytes `1` → `1.`.

  ~~~
  before:
  P                    18.6 │1‸
  after:
  ol·1             1.  19.2 │       ‸
  ~~~

- pile key 12, typora key 12 `<backspace>`: **B1** undo: bytes "1." → "", not back to "1". Bytes `1.` → ``.

  ~~~
  before:
  ol·1             1.  19.2 │       ‸
  after:
  ~~~

Also: D1 at `<sp>`, D4 at `<backspace>`.

### 44-shift-tab-empty-nested-task: Sahil's report: Enter under a nested task, then ⇧Tab on the empty task to come back out (B4)

- **pile** `<enter><shift-tab>tickets`: bytes **differ**: got `- [ ] pack\n  - [ ] passport\n  - [ ] tickets`, the writer expects `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **typora** `<enter><shift-tab>tickets`: bytes **differ**: got `- [ ] pack\n  - [ ] passport\n  - [ ] tickets`, the writer expects `- [ ] pack\n  - [ ] passport\n- [ ] tickets`
- **old pile (47a4603)**: as expected, `- [ ] pack\n  - [ ] passport\n- [ ] tickets`

No violations.
