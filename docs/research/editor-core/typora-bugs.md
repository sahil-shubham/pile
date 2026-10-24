# Typora's editor bugs, against pile-editor

Every editor bug, regression or fix in Typora's release notes that falls in pile's scope, with where pile is exposed
and what proves pile doesn't repeat it. Written 2026-10-24, after E3.

**Sources.** `research/typora/releases.md` §2.1–2.12 and §2.17–2.19 (cited as `R:<line>` with Typora's version),
and the bugs named in `research/typora.md`, `hands.md` and `source.md`. File tree, Open Quickly, outline, export
and themes are skipped unless they touch the editor (§2.13–2.16).

**Statuses.**
- **COVERED**: a named test exists, was read, and exercises the scenario.
- **GAP-NOW**: in built scope (E0–E3) with no test before this ledger. Each one got a regression test (below the
  table, by file); a passing one counts as covered from now on, a failing one is kept `#[ignore = "typora-bugs.md
  row N: …"]` and listed in [Failing](#failing-ignored-tests).
- **LATER**: belongs to a tranche not yet built; the tranche is named and the gate check to add is given.
  *Unscheduled* means the feature is in no tranche yet (E3's "Not built" list): the orchestrator places it.
- **N/A**: out of pile's scope, with the reason.

Test names are `crate::module::tests::name`; `md` is `pile-markdown`, `ed` is `pile-editor`. New tests from this
ledger are marked **(new)**.

---

## Ledger

### Live preview and reveal (§2.1)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 1 | 0.9.54 raw HTML shown as source; edit mode when the caret is inside (R:99) | D24 HTML subset, D10 reveal | LATER E6 | `<mark>` already reveals like a span: `md reveal::tests::escapes_highlights_and_code`. E6 gate: `<sub>`, `<sup>`, `<u>`, `<br>`, `<img>` draw rendered with the caret outside and show their tags with the caret inside; any other HTML stays styled source byte for byte |
| 2 | 0.9.90 `id=` anchors (R:100) | link targets | N/A | anchor navigation is the host's `LinkOpener`, not the editor |
| 3 | 0.9.54 a line break inside an inline style broke the style (R:101) | D8 spans across soft breaks, D11 joined paragraphs | COVERED | `md decoration::tests::a_style_over_two_lines_is_a_mark_per_line`, `ed conceal::tests::a_style_across_a_soft_break_covers_its_space`, `md commands::structure::tests::shift_enter_is_a_soft_break` (⇧⏎ inside `**bold**` keeps both halves bold) |
| 4 | 0.9.84, 1.3 footnote navigation; live preview in footnotes (R:102) | D7 | N/A | footnotes are deferred in D7 ("when those features arrive") and in no tranche |
| 5 | 0.11 fences holding backticks needed a zero-width hack (R:103) | I11 parse; inline code writes | COVERED | parse: `md pulldown::tests::suite::spec::spec_test_124` (a ```` fence holding ``` ), with `md syntax::tests::hazards_match_a_full_parse` for the incremental path; writing: `md commands::inline::tests::format_toggles` (code over a backtick gets a longer run) |
| 6 | 0.11 `1)` ordered lists (R:105) | D16 Enter | COVERED | `md commands::structure::tests::cm6_insert_newline_continue_markup` (`2)  one` → `3)  `), `enter_in_lists_and_tasks` (`1) paren`) |
| 7 | 0.11 GFM tables: optional outer pipes, header/delimiter count, a table ends at a block (R:106) | parse, D17 model | COVERED | `md pulldown::tests::suite::gfm_table::gfm_table_test_4`, `_5`, `_6`, `_7`; `md commands::table::tests::the_model_splits_rows_as_pulldown_does` (no outer pipes) |
| 8 | 0.11 front matter may end with `...` (R:107) | D7 frontmatter scanner | COVERED | `md syntax::tests::dashes_further_down_are_rules_not_frontmatter`, `md syntax::frontmatter::tests::only_at_the_start_and_only_when_closed` |
| 9 | 1.9 whitespace inside inline code (R:108) | parse; code toggle | COVERED | `md pulldown::tests::suite::spec::spec_test_329`–`_332`; `md commands::inline::tests::format_toggles` (a space where text touches the backticks) |
| 10 | 1.3 thematic breaks in lists (R:109) | parse | COVERED | `md pulldown::tests::suite::spec::spec_test_60`, `_61` |
| 11 | 1.11 `---` broke Mermaid (R:109) | D28 diagrams | LATER E6 | E6 gate: a mermaid fence containing `---` renders as a diagram, and its bytes stay as written |
| 12 | 0.9.90 caret not restored switching source/hybrid (R:111) | D18 source mode | LATER E5 | E5 gate: ⌘/ twice returns the same selection (anchor, head, assoc) for carets in a hidden-marker span, a list prefix, a table cell, a fence line |
| 13 | 1.13 scroll not kept across the switch (R:112) | D18, D12 anchor | LATER E5 | E5 gate: the line at the view's top stays at the same y across ⌘/, in both directions |
| 14 | 0.9.63, 1.5 source mode: fence end, link highlighting, Enter continuing lists (R:113, R:177) | D18 | LATER E5 | E5 gate: in source mode, D16's Enter/Backspace/Tab tables give the same bytes as in the page |
| 15 | 0.9.66, 1.6, 1.11 emoji autocomplete, escaping `:` (R:114–117) | none | N/A | pile has no `:shortcode:` syntax (not in D24) and no autocomplete |
| 16 | 1.8, 1.10 GitHub alerts; a range of paragraphs to an alert (R:119–121) | D24 reads `> [!NOTE]` | LATER unscheduled | no alert styling or quote command is built or in a tranche. When added: a selection across paragraphs quotes exactly those it covers (see row 39) |
| 17 | 1.14 floating toolbar (R:122) | none | N/A | UI chrome; pile has none |

### Cursor and selection (§2.2)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 18 | 0.9.59, 0.9.71, 1.4 caret moved wrongly in or after inline math; math not updated (R:129, R:134, R:221) | E6 inline math atom | LATER E6 | E6 gate: typing inside `$…$` and right after it moves the caret by what was typed (as row 28's flow), and the render follows each keystroke |
| 19 | 0.9.63 cursor jump typing a quote or task list (R:130) | D16 convert on Space, D11 hidden prefix | COVERED | `ed tests::typing_a_quote_or_a_task_keeps_the_caret_after_the_typing` (new) |
| 20 | 0.9.71, 0.11, 1.7, 1.8 cursor jump or misplaced around emoji (R:131, R:133, R:135, R:136) | D14 graphemes, D11 shaping | COVERED | `ed tests::typing_and_deleting_next_to_emoji_keeps_the_caret_after_it` (new); `md commands::tests::character_motion_steps_over_clusters_and_whole_line_breaks`, `backspace_follows_appkit_per_script`. Typora's `:emoji:` shortcodes are N/A (row 15) |
| 21 | 0.9.71 cursor jump pressing Shift+Enter (R:131) | D16 ⇧⏎ inserts `\n`; D11 line breaks shown (`LineBreaks::Shown`, Typora's and Obsidian's default, `hands.md:312`) | COVERED (fixed) | inside a paragraph: `ed tests::after_a_line_break_inside_a_paragraph_the_caret_is_where_the_next_character_lands`. At a paragraph's end: `ed tests::after_a_line_break_at_a_paragraphs_end_the_caret_is_where_the_next_character_lands`. Found that flowing soft breaks by default broke this; they are now the `Joined` option |
| 22 | 0.9.71 cursor jump clicking the border area (R:131) | D11 hit-testing | COVERED | `ed tests::a_click_in_the_margins_lands_on_the_nearest_caret_stop` (new); `a_click_below_the_last_row_lands_at_the_paragraphs_end`, `a_click_past_a_rows_end_stays_on_that_row` |
| 23 | 0.9.84 cursor after toggling a style by shortcut (R:132) | D16 format toggles | COVERED | `md commands::inline::tests::format_toggles` (each row asserts the caret or selection after); `ed keymap::tests::actions_run_their_commands` (⌘B etc. run them) |
| 24 | 0.9.84 cursor after clicking a task item (R:132) | checkbox click | COVERED | `ed tests::clicking_a_checkbox_toggles_it_without_moving_the_caret` |
| 25 | 0.9.84 cursor after refocusing the window (R:132) | first click only activates (E3) | COVERED | `ed tests::the_click_that_activates_the_window_leaves_the_caret` (new) |
| 26 | 0.9.84 Up/Down around soft breaks (R:132) | D14 y-scan over joined paragraphs | COVERED | `ed tests::down_from_a_paragraph_joined_at_soft_breaks_goes_to_the_next_row` (new); `clicking_and_moving_through_a_joined_paragraph` |
| 27 | 0.9.84 Up/Down around horizontal rules (R:132) | D14 | COVERED | `ed tests::down_passes_over_a_rule`; `md commands::layout::tests::vertical_motion_skips_rows_without_stops_and_padding` |
| 28 | 0.9.84, 1.7 Shift+arrow at a line end; Shift+arrow then arrow (R:132, R:139) | D5, D14 | COVERED | `ed tests::shift_arrows_at_a_line_end_then_an_arrow` (new); `md commands::tests::character_motion_steps_over_clusters_and_whole_line_breaks` (a selection collapses to its edge), `md commands::layout::tests::a_selection_collapses_to_its_end_and_moves_from_there` |
| 29 | 1.6 cursor when typing inside styled links (R:137) | D10 reveal, D11 conceal | COVERED | `ed tests::typing_inside_a_styled_link_moves_the_caret_by_what_was_typed` (new) |
| 30 | 1.6 selection range after inserting an image (R:137) | E6 images | LATER E6 | E6 gate: after an image is inserted or dropped, the caret is right after its source |
| 31 | 1.3 correct range for triple click (R:138) | E3 mouse; D11 paragraphs | COVERED (fixed) | one hard line: `ed tests::double_click_selects_a_word_and_triple_click_the_line`; the paragraph as it shows in both line-break modes: `ed tests::triple_click_selects_the_paragraph_as_it_shows`, `md commands::tests::triple_click_takes_the_paragraph_as_it_shows` |
| 32 | 1.3 select line with the caret at a line's start (R:138) | ⌘L `select_line` | COVERED | `md commands::tests::select_line_from_a_lines_start_takes_that_line` (new); `select_word_and_line` |
| 33 | 1.3 selection position around an HTML entity (R:138) | D11 conceal | N/A | entities are never hidden (no span kind conceals them), so display and source agree there |
| 34 | 1.4 triple click on a code block (R:138) | E3 mouse | COVERED | `ed tests::triple_click_in_code_selects_that_code_line` (new) |
| 35 | 0.9.98 triple click in typewriter mode (R:138) | D25 | LATER E7 | E7 gate: double and triple click select the same ranges with typewriter mode on |
| 36 | 1.7 jump to line start/end; ⌃A/⌃E on macOS (R:139) | D15 keymap | COVERED | `ed tests::visual_line_ends_follow_the_wrapped_rows` (⌘→, ⌘←, ⌃E); `ed keymap::tests::every_dict_binding_is_bound`; `md commands::tests::paragraph_and_document_edges` |
| 37 | 1.7 Shift+Down on task lists (R:139) | D14, hidden task prefix | COVERED | `ed tests::shift_down_through_task_items_keeps_the_anchor_and_the_column` (new) |
| 38 | 0.9.54 select all failed with an image or styled text at the edges (R:140) | ⌘A | COVERED | `md commands::tests::select_all_takes_every_byte_whatever_is_at_the_edges` (new); `ed tests::select_all_then_copy_puts_the_documents_bytes_on_the_clipboard` (new) |
| 39 | 1.5 a range made into a quote took unselected paragraphs (R:142) | D16 commands over a selection | COVERED | for the built range commands: `md commands::inline::tests::a_selection_ending_at_a_paragraphs_start_leaves_that_paragraph_alone` (new). The quote command itself: row 16 |
| 40 | 1.3 caret around video and math with ⌃→ (R:141) | E6 atoms | LATER E6 | E6 gate: ⌥→/⌥← and →/← step over an inline math atom and an image in one stop each way |
| 41 | 1.1 delete block/line/sentence, select range (R:143) | Typora keys | LATER unscheduled | ⌘L is built (row 32); the rest are unbound by design (`ed keymap::tests::typoras_unbuilt_keys_are_unbound`) and in no tranche |
| 42 | 1.1 copy with no selection put an empty string on the clipboard (R:145) | ⌘C | COVERED | `ed tests::copy_and_cut_with_nothing_selected_change_nothing` (new) |
| 43 | 1.5, 1.7 cut didn't reach the clipboard; cut glitches (R:146) | ⌘X | COVERED | `ed tests::cut_puts_the_selection_on_the_clipboard_and_undo_brings_it_back` (new) |
| 44 | 1.7 line-wise cut on an empty line hung (R:146) | ⌃K kill ring (pile has no line-wise cut) | COVERED | `md commands::tests::kill_on_an_empty_line_takes_its_break` (new) |
| 45 | 1.1 copy/cut the whole line with no selection, as an option (R:145) | none | N/A | pile follows AppKit: nothing selected, nothing copied (row 42) |
| 46 | 1.11 move paragraph/row with ⌥↑/⌥↓; move list items (R:147, R:178) | D17 rows; ⌥↑/⌥↓ are AppKit paragraph motion | COVERED / LATER E5 | table rows: `md commands::table::tests::rows` (`move_row`), `ed tests::table_keys_undo_to_the_exact_bytes` (new). Moving a paragraph or list item waits on E5, where the ⌥↑/⌥↓ clash is settled; E5 gate: a moved item takes its children and renumbers, one undo step |
| 47 | 0.11, 1.14 keyboard focus in dialogs and trees (R:148) | none | N/A | not editor |

### Input rules and auto-pair (§2.3)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 48 | 0.9.59, 0.9.66, 0.9.80 auto-pair bugs; quote pairing (R:156) | D16 auto-pair | COVERED | `md commands::inline::tests::brackets_and_quotes_pair_by_typoras_rules`, `backspace_between_a_pair_deletes_both`; `ed tests::typing_inserts_at_the_caret_and_pairs_brackets` |
| 49 | 0.11, 0.9.98 smart quotes and dashes converted in URLs and code; undo of a conversion (R:157) | none | N/A | pile converts no punctuation as you type |
| 50 | 1.6 a setting to turn auto links off (R:158) | D24 GFM autolinks | N/A | a setting, not a bug; parsing is `md syntax::tests::bare_addresses_follow_github` |
| 51 | 1.3 auto-capitalisation after inline math (R:159) | none | N/A | pile capitalises nothing |
| 52 | 0.11 macOS Text Replacement didn't work in code/math (R:160) | D13 input handler | COVERED / N/A on macOS | pile's rule is the reverse of the complaint: no substitution inside code, where it would change what the code says. The handler's hook is `text_input_configuration`, autocorrect and suggestions on in prose and off in code spans, code blocks, HTML and frontmatter: `ed tests::ime::text_assistance_is_off_in_code` (new). On a Mac nothing reads it and nothing is substituted anywhere: GPUI's view is a bare `NSTextInputClient`, never sent through `NSSpellChecker` (no `NSSpellChecker`, `NSTextChecking` or substitution call in `vendor/gpui-pre-macos/src`, grep 2026-10-24; `gpui-pre-macos` has no `set_text_input_configuration`), and Text Replacement is an `NSTextView` feature. A software keyboard's mirror (iPhone, E4 item 4) reads it |
| 53 | 1.6 Backspace/Undo to remove an auto-applied code language (R:161) | none | N/A | pile applies no default language |
| 54 | 0.9.54, 1.5 numeric entities; entities case-sensitive (R:162) | parse | COVERED | numeric references: `md pulldown::tests::suite::spec::spec_test_26`. Case only changes what an entity decodes to, which the editor never shows (entities display as written, row 33); export's HTML is E7's |
| 55 | 1.3, 1.5 find/replace duplicated or removed entities (R:162) | E7 find | LATER E7 | E7 gate: replace-all next to `&amp;` and `&#35;` changes only the matched bytes |

### Lists and tasks (§2.4)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 56 | 0.9.58, 1.11 paste into lists (R:166) | E3 plain paste | LATER E5 | D16 has no rule for multi-line plain text pasted into an item (`- ‸` + `- a\n- b` today gives `- - a\n- b`). Needs a decision; E5 gate: pasting list lines into an empty item makes sibling items |
| 57 | 1.5 indenting several list items (R:166) | D16 Tab | COVERED (fixed) | `md commands::structure::tests::tab_over_several_items_nests_each` (new; was ignored): Tab and ⇧⇥ move every item the selection touches, a run of siblings under the sibling before it, ordered ones renumbered, the selection kept |
| 58 | 0.11, 1.10 toggling list type on selected items hit the wrong blocks (R:167) | ⌃X over a selection; list-type toggles unbuilt | COVERED (fixed) | the built analog: `md commands::structure::tests::toggle_task_over_a_selection_flips_the_items_it_covers` (new; was ignored): ⌃X sets every task item a range touches to the opposite of the first one's state (Typora states no rule for mixed boxes; this is the common editors' one). The list-type toggles (⌥⌘O/U/X) are unscheduled |
| 59 | 1.2, 1.6 task shortcuts; task status under nested lists (R:169–170) | ⌃X | COVERED | `md commands::structure::tests::toggle_task_flips_the_carets_item` (innermost item, in a quote, nested); `ed keymap::tests::actions_run_their_commands` |
| 60 | 1.4, 1.7 completed-task readability; checkbox style (R:171–172) | `EditorStyle` | N/A | theme |
| 61 | 1.11 bullets missing after 999 items (R:174) | gutter numbers | N/A | export-only in Typora. pile draws an ordered item's number as written, right-aligned to the text (`layout.rs` `gutter`), so a long number grows left into the padding |
| 62 | 1.13, 1.14 indentation rendering of lists and quotes (R:175–176) | D9 line styles, `EditorStyle::inset` | COVERED | `ed tests::nested_lists_and_quotes_inset_their_text` (new, painted geometry); `ed style::tests::nesting_insets_the_text`; `md decoration::tests::every_line_gets_a_style` |

### Tables (§2.5)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 63 | 0.11 hybrid mode wrote badly formatted, incompatible table source (R:182) | D17, I1, I11 | COVERED | `md commands::table::tests::operations_are_minimal_and_keep_the_table`, `rows` (a padded table's new row is padded), `md commands::structure::tests::enter_converts_fences_rules_and_tables` |
| 64 | 0.10 one-row tables (R:183) | D17 | COVERED | `md commands::table::tests::rows` (deleting the last body row leaves the header), `alignment_moves_colons_only` (header-only tables) |
| 65 | 0.10 Tab adds a row (R:183) | D17 keys | COVERED | `md commands::table::tests::keys_in_a_table` |
| 66 | 0.10 an alignment change not saved in the source (R:183) | D17 | COVERED | `md commands::table::tests::alignment_moves_colons_only` (asserts the changed bytes) |
| 67 | 0.10 pasting a table from a spreadsheet (R:183) | rich paste | N/A | rich paste is Out of scope |
| 68 | 0.9.58 pasting into a table lost data on switching files (R:184) | I1, `Changed` events; file switch is pile's | COVERED / LATER E5 | editor half: `ed tests::every_edit_reports_a_change_that_rebuilds_the_text` (new; a multi-line paste with a pipe into a cell), `a_paste_into_a_table_cell_is_its_own_undo_step`. E5 gate: paste into a cell, switch pages at once, reopen: the bytes are there |
| 69 | 0.11 table edits not saved (R:184) | `Changed` events | COVERED | `ed tests::every_edit_reports_a_change_that_rebuilds_the_text` (new; typing, paste, ⌘Enter in a table) |
| 70 | 0.9.54 Return and its undo/redo in tables (R:185) | D17 keys, D6 | COVERED | `md commands::table::tests::keys_in_a_table`; `ed tests::table_keys_undo_to_the_exact_bytes` (new) |
| 71 | 1.4 more columns in the table UI; aligning several columns at once (R:186) | E6 grid | LATER E6 | E6 gate: a 30-column table lays out (sideways scroll) and its keys work in the last column |
| 72 | 1.3 copying a table header took control elements (R:187) | E6 grid | LATER E6 | E6 gate: copying a selection in the grid gives source bytes only, no widget text |
| 73 | 0.11 context menu in tables (R:188) | `SecondaryClick` | N/A | the menu is pile's (E5 parity) |
| 74 | 0.9.73 table operations in menus so they take shortcuts (R:189) | D15 keymap | COVERED | `ed keymap::tests::actions_run_their_commands` (⌘Enter, ⇧⌘⌫, ⌃⌘↑/↓/←/→ run the table model) |
| 75 | 1.5 search highlight in tables (R:190) | E7 find | LATER E7 | E7 gate: a match inside a cell is highlighted in the grid |
| 76 | 1.5 scroll bar on tables in PDF (R:191) | export | N/A | export |

### Code fences and blocks (§2.6)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 77 | 0.10, 1.6 language autocomplete, default language (R:196–197) | none | N/A | the language is source text on the fence line |
| 78 | 1.7 language autocomplete with `~~~` (R:198) | Enter conversion | COVERED | tilde fences convert like backticks: `md commands::structure::tests::enter_converts_fences_rules_and_tables` (`~~~~`). Autocomplete N/A |
| 79 | 1.5 IME in the language box (R:199) | none | N/A | no language box; the fence line is ordinary text (IME there is E4's) |
| 80 | 1.5, 1.6 Shift+Tab outdents the selected code lines (R:201–203) | D17 Tab in code | COVERED (fixed) | caret: `md commands::structure::tests::shift_tab_in_code_outdents_the_carets_line` (new), `tab_nests_items_under_their_previous_sibling` (code rows). Selection: `md commands::structure::tests::tab_and_shift_tab_over_selected_code_lines_indent_each_line` (new; was ignored, Tab replaced the selected code with spaces): each line moves by the block's unit, fences and container prefixes kept; several paragraph lines move by a tab each |
| 81 | 1.6 copy all code; ⌘A selects the block (R:204) | ⌘A | N/A | pile's ⌘A is AppKit's select all |
| 82 | line numbers, wrapping long lines, line numbers on resize (R:205) | E6 code card | LATER E6 | E6 gate: with line numbers on, a resize rewraps and the numbers follow their lines |
| 83 | 1.10 typing on a code block's last line hung (R:206) | D7 window reparse | COVERED | `md syntax::tests::a_keystroke_on_a_code_blocks_last_line_reparses_only_that_block` (new), `an_unclosed_fence_swallows_to_the_end_and_closing_it_gives_it_back` |
| 84 | 0.9.54, 1.2 window scrolled typing in code; unnecessary scroll with fences (R:207) | D12 autoscroll | COVERED | `ed tests::typing_in_a_code_block_in_view_does_not_scroll` (new) |
| 85 | 1.5 wrong scroll on code blocks from a search result (R:207) | E7 find | LATER E7 | E7 gate: going to a match inside a code block scrolls it to the margin, as any match |
| 86 | 0.9.54 smart paste of code from web pages (R:208) | rich paste | N/A | Out of scope |
| 87 | 1.7 code indentation lost when copied out (R:208) | ⌘C | COVERED | `ed tests::select_all_then_copy_puts_the_documents_bytes_on_the_clipboard` (new; spaces and a tab in code) |
| 88 | language aliases; `gas` taken as assembly (R:209) | E6 `Highlighter` | LATER E6 | E6 gate: the fence's info word reaches the highlighter unchanged; aliases are the provider's table, tested there |
| 89 | 1.4 code block height not updated entering fullscreen (R:210) | D12 heights on resize | COVERED | `ed tests::resizing_the_window_rewraps_and_moves_what_follows` (new) |

### Math (§2.7)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 90 | MathJax line breaks, `\\` (R:219) | E6 RaTeX | LATER E6 | E6 gate: `\\` in display math renders two lines |
| 91 | 0.11 an error replaced the last good render (R:220) | E6 math, as D28 does for diagrams | LATER E6 | E6 gate: typing an error into rendered math keeps the last good render, the error under it while the caret is in it |
| 92 | 1.3 lag with many math expressions (R:222) | E6 render cache | LATER E6 | E6 gate: a keystroke in a page of 160 expressions stays in D21's keystroke budget (renders cached by source) |
| 93 | numbering, packages, physics (R:223–224) | RaTeX | N/A | pile numbers no equations; package support is RaTeX's |
| 94 | 1.9 ` ```math ` blocks (R:226) | E6 | LATER E6 | in E6's list already |
| 95 | 1.11 `\(…\)`, `\[…\]`, ChatGPT math paste (R:227) | D24 | N/A | not in D24's syntax list; pile doesn't write them |
| 96 | pandoc-crossref attributes; copy as MathML/image; margins (R:228–230) | none | N/A | no equivalent |
| 97 | 1.9, 0.9.80 XSS through math and Mermaid (R:231) | D24 | N/A | pile runs no scripts and loads nothing remote |
| 98 | Mermaid errors, dark theme, copy as image (R:232) | D28 | LATER E6 | E6 gate: D28's last-good-render rule as a flow test |

### Images, paste and drop (§2.8)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 99 | where pasted images go; uploaders; image file lifecycle and its undo (R:236–245) | none | N/A | pile-editor writes no image files; `ImageSource` only reads |
| 100 | 1.2 slow with many images (R:246) | E6 `ImageSource` | LATER E6 | E6 gate: a page with 85 images opens within D21's first-frame budget, with estimated heights until each loads |
| 101 | broken and remote images, reload (R:247) | E6 | LATER E6 | E6 gate: a missing local image shows a placeholder of fixed height and loads when the file appears. Remote images N/A (D24) |
| 102 | 1.2 invisible control characters pasted in (R:249) | E3 plain paste, I1 | LATER E5 | paste inserts bytes verbatim today; D16 has no cleaning rule. Needs a decision; E5 gate: what a paste of C0 controls and zero-width characters writes |
| 103 | 0.9.80 HTML paste; speed pasting large content (R:250) | paste | N/A / LATER E5 | HTML paste is Out of scope. E5 gate: pasting 1 MB of text stays within D21's 1 MB keystroke budget (add to the bench) |
| 104 | 1.1 paste as Markdown source / plain (R:253) | ⇧⌘V | COVERED | `ed tests::paste_falls_back_to_text_and_is_its_own_undo_step` |
| 105 | copy as HTML, without styling, as plain text (R:254–256) | D27 Copy as Rich Text | LATER E7 | E7 gate: Copy as Rich Text puts the export's HTML beside the selection's exact bytes |
| 106 | drop behaviour (R:257) | none | N/A | not in pile-editor's plan |
| 107 | video and media tags (R:258) | D24 | N/A | not in the HTML subset: shown as source |
| 108 | 1.1, 1.10 `image.png#center`; `http` image URLs escaped (R:259) | E6 `ImageSource` | LATER E6 | E6 gate: a path with a `#fragment` loads the file; pile never rewrites an image URL |
| 109 | image alignment (R:260) | none | N/A | theme |

### Undo and redo (§2.9)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 110 | undo tied to features: table Return, image copy, code language, smart quotes (R:265–269) | D6 | COVERED / N/A | tables: row 70; the rest have no pile equivalent |
| 111 | no dedicated undo-stack bug (R:271); Typora's grouping (`source.md` §8, `hands.md` §10) | I6, D6 | COVERED | `md history::tests::undo_and_redo_walk_exact_states`, `a_continuous_run_is_undone_in_three_second_steps`, `the_window_runs_from_the_first_keystroke_not_the_last`, `switching_between_typing_and_deleting_starts_a_step`, `structural_commands_are_their_own_step` |

### Performance (§2.10)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 112 | 0.9.59 typing lag; 1.9 scroll performance (R:275, R:280) | I10, D21 | COVERED / LATER E5 | typing: `ed tests::a_caret_move_inside_one_block_relayouts_only_that_block`, `typing_in_one_item_of_a_long_list_shapes_only_that_item`, `md syntax::tests::a_keystroke_in_a_paragraph_reparses_only_its_block`, and `benches/frame.rs`. D21's scroll-frame budget is still a target: E5 gate measures it |
| 113 | 0.9.71 high CPU on large Mermaid (R:278) | D28 | LATER E6 | E6 gate: rendering runs off the UI thread, and a keystroke elsewhere never waits for it |
| 114 | 1.4 find hangs; video tags slow (R:279) | E7 find | LATER E7 | E7 gate: find over a 5 MB page stays responsive; hits capped as Typora's 5000 |

### IME and CJK (§2.11)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 115 | 0.9.54 Korean IME; Spanish keyboard (R:286) | D13 composition | COVERED / LATER E4 matrix | protocol: `ed tests::korean_syllables_compose_and_commit_in_order`, `a_dead_key_composes_one_character_and_never_pairs`, `tests::ime::korean_jamo_commit_on_the_next_syllable_and_undo_by_word` (new: a word is one ⌘Z), `a_click_during_a_korean_composition_commits_it`, `dead_keys_compose_one_character`, `a_dead_key_pending_at_a_click_stays_where_it_was_typed` (new). Real input methods: E4's manual matrix (`e4/ime.md` §6.11 rows 6–8) |
| 116 | 0.9.71 couldn't type Chinese quotes and brackets (R:287) | D16 auto-pair, D13 | COVERED | `ed tests::fullwidth_brackets_and_quotes_go_in_as_typed` (new) |
| 117 | 0.9.66, 0.9.80, 0.9.98, 1.3 IME compatibility, Sogou (R:285, R:289–290) | D13 | COVERED (protocol) / LATER E4 matrix | the handler's side for each input method's call pattern: `ed tests::ime::japanese_kana_to_kanji_with_a_candidate_replaced`, `japanese_moves_between_clauses_without_changing_the_text`, `japanese_reconversion_over_committed_text_cancels_back_to_it`, `pinyin_composes_with_syllable_spaces_and_commits_one_step`, `pinyin_partial_commit_coalesces_into_one_step`, and the property test `compositions_never_touch_bytes_outside_their_range` (new). The sequences are `e4/ime.md`'s until recorded on a real Mac; Sogou and Google Japanese Input (zed #64687) are in the manual matrix |
| 118 | 1.0 lag when using IME (R:291) | D13 | COVERED | `benches/frame.rs` runs a Kotoeri composition (seven updates and a commit) in its 25 KB and 1 MB sessions and budgets the worst composition frame at the keystroke p99 budget: `composition_frame_worst_25kb` 0.17 ms (≤ 2), `composition_frame_worst_1mb` 0.15 ms (≤ 4), 2026-10-24. CoreText's first load of the fallback fonts for kana and kanji (2–18 ms, once per launch) is paid by the same composition drawn and cancelled before the timed frames |
| 119 | IME and rendered spans: the caret moved while composing (`releases.md` §3 item 3, R:401) | I5, I7 | COVERED | after every marked-text update the IME sequences assert the caret's byte, that the painted caret quad sits at that byte's layout position and right after the marked text, and the underline under it: `ed tests::ime::assert_marked` in every sequence (new), with the reveal frozen at each update over `**ab**` (`japanese_kana_to_kanji_with_a_candidate_replaced`); grouping: `ed tests::a_composition_commit_joins_the_typing_before_it` |
| 120 | 0.9.90 UTF-8 BOM (R:293) | I1, D7 frontmatter at byte 0 | COVERED (fixed) | `md syntax::tests::a_byte_order_mark_before_a_heading_keeps_it` (new), `a_byte_order_mark_before_frontmatter_keeps_it` (new; was ignored), `a_byte_order_mark_follows_edits_like_a_full_parse` (new: a BOM later in the document stays text when a window reparse starts at it); the edit-script fuzzer's documents may start with a BOM |
| 121 | 1.1 several BOMs added on save; encoding detection (R:293, R:367) | pile-core read/write | LATER E5 | E5 gate: a file with a BOM, and one with CRLF, round-trips open → edit → save byte for byte outside the edit |
| 122 | 0.10 dictation (R:294) | D13 | COVERED (protocol) / LATER E4 matrix | a dictated replacement maps the caret instead of moving it, one step: `ed tests::ime::dictation_replacing_a_range_keeps_the_caret`, `a_range_replacement_applies_no_input_rule_or_pair`, autocorrect alike: `autocorrect_keeps_the_caret_after_the_space_and_undoes_on_its_own` (new). Real dictation: the manual matrix |

### Focus, typewriter, scrolling (§2.12)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 123 | 0.9.59 users thought focus/typewriter mode was a bug (R:298; `typora.md` §2.7, §4.4) | D25 | LATER E7 | E7 gate: turning a mode on the first time shows a one-line explanation |
| 124 | 0.9.90 typewriter improvements (R:299) | D25 | LATER E7 | D20's typewriter flows |
| 125 | window state, zoom (R:302–303) | host | N/A | pile's windows and text size |

### File safety (§2.17)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 126 | autosave, recovery, backup-location warning (R:359–364) | pile-core | N/A | the writer thread is unchanged by this plan |
| 127 | 0.9.71 sync between windows of one document (R:365) | `apply_external` (D6) | COVERED / LATER E5 | editor half: `ed tests::changed_events_carry_the_changes_and_external_edits_never_join_undo`, `an_edit_above_the_view_keeps_the_visible_text_in_place`, `md history::tests::undo_after_an_external_edit_undoes_the_users_own_edit_shifted`. E5 gate: two windows on one page see each other's typing |
| 128 | 0.11 final newline option (R:367) | I1 | COVERED | no command adds or drops a final newline it isn't about: `md commands::tests::corpus::commands_change_only_what_they_are_about`, `md text::tests::replace_keeps_other_bytes_and_the_original` |
| 129 | 1.3 save detection editing inside code blocks (R:368) | `Changed` events | COVERED | `ed tests::every_edit_reports_a_change_that_rebuilds_the_text` (new; typing, Tab and Enter in code) |
| 130 | security patches: iframes, XSS (R:369) | D24 | N/A | no scripts, no remote content |

### Accessibility (§2.18)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 131 | dialog focus, scrollbars, contrast (R:374–377) | none | N/A | not editor |
| 132 | no VoiceOver work at all (R:379) | D19 | LATER E8 | E8's gate already |

### Shortcuts (§2.19)

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 133 | shortcuts are menu items; 1.7 a bound shortcut didn't run (R:383–389) | D15 | COVERED / open | `ed keymap::tests::actions_run_their_commands`, `every_editor_binding_is_known`. `DefaultKeyBinding.dict` (open question 6) was not taken into E4's `gpui-pre-macos` patch: it needs AppKit's resolved selector passed through `doCommandBySelector:` (GPUI re-dispatches the keystroke instead, `window.rs:3512-3531`), a second, larger change than the marked-text discard; it stays open, unscheduled |
| 134 | 0.9.80, 1.7 navigation keys (R:391) | D15 | COVERED | `ed keymap::tests::every_dict_binding_is_bound`, `the_fixture_matches_the_system_dict` |

### Named in the other Typora studies

| # | Typora problem | pile exposure | Status | Evidence / gate |
|---|---|---|---|---|
| 135 | Typora changed only the edited line in an odd file (`hands.md` §9) | I1 | COVERED | `md commands::tests::corpus::commands_change_only_what_they_are_about` |
| 136 | reveal reflows sideways, never vertically (`hands.md` §1) | I4, D9 | COVERED | `ed tests::moving_into_a_code_block_keeps_the_text_below_in_place` (new); `ed conceal::tests::reveal_dependent_hides_and_an_empty_heading_never_collapse`; `ed style::tests::line_height_depends_on_the_kind_only` |
| 137 | "lists and tables are where data loss happened; they need the flow tests first" (`typora.md` §4.4) | D17, E6 | LATER E6 | E6's gate (Typora's table and fence scenarios as flows) plus rows 68–72 |
| 138 | every view switch must keep caret and scroll (`typora.md` §4.4) | D18, D25 | LATER E5 / E7 | rows 12–13 for source mode; E7 gate: focus, typewriter and private mode on and off keep the selection and the top line |
| 139 | the "unholdable" paragraph after a final code block or table, not saved while empty (`source.md` §7) | D17 | LATER E6 | E6 gate: ↓ from a final code block lands in an empty paragraph that writes no bytes until typed in |

---

## Counts

| Status | Rows |
|---|---|
| COVERED | 63, of which 35 by tests written for this ledger (they were GAP-NOW) |
| GAP-NOW, failing (ignored) | 0 |
| LATER | 44 |
| N/A | 32 |
| **Total** | **139** |

35 rows were GAP-NOW when the ledger was written; all 35 now pass (21, 31, 57, 58, 80 and 120 after fixes). Rows marked "COVERED / LATER" (or "COVERED / N/A")
count once, as COVERED: the editor's half is proved and the rest is a gate below. Row 103 ("N/A / LATER") counts
as LATER. Row 21 also has a passing new test for its caret case.

## Failing (ignored) tests

None. The six found (rows 21, 31, 57, 58, 80, 120) were fixed; row 80 was data loss (Tab over selected code lines
replaced them).

## LATER, by tranche (gate additions)

**E4 (input and IME):** 119 the caret's byte and painted position after every marked-text update; 52 Text Replacement in code and inline code; 115, 117, 122 real input methods and dictation
(already in the matrix); 118 a composition update in the frame bench; 133 `DefaultKeyBinding.dict` if the patch
takes it.

**E5 (the switch):** 12 ⌘/ keeps the selection; 13 ⌘/ keeps the top line; 14 source mode runs D16's structure tables;
46 moving a paragraph or list item once ⌥↑/⌥↓ is settled; 56 a rule for multi-line paste into a list item; 68 paste
into a cell then switch pages keeps the bytes; 102 a rule for control and zero-width characters in a paste; 103
pasting 1 MB within budget; 112 the scroll-frame budget measured; 121 BOM and CRLF round-trip through save; 127 two
windows on one page.

**E6 (blocks):** 1 the HTML subset rendered and revealed; 11 `---` inside Mermaid; 18, 40 caret through inline math
and images; 30 the caret after inserting an image; 71 a 30-column grid; 72 copying from the grid gives source; 82
line numbers follow a resize; 88 the info word reaches the highlighter; 90 `\\` in math; 91, 98 the last good render
kept on an error (math and diagrams); 92 many expressions within budget; 94 ` ```math `; 100 85 images within the
first-frame budget; 101 missing images; 108 `#fragment` paths; 113 diagrams rendered off the UI thread; 137 table
and fence flows; 139 the unholdable paragraph.

**E7 (view modes, find, export):** 35 clicks in typewriter mode; 55 replace next to entities; 75 matches in table
cells; 85 matches in code blocks; 105 Copy as Rich Text; 114 find on 5 MB; 123 first-use explanation; 124 typewriter
flows; 138 view modes keep the selection and top line.

**E8:** 132 VoiceOver (already its gate).

**Unscheduled (E3's "Not built" block commands):** 16 quote and alert commands over a range; 41 Typora's delete and
select range commands; 58's list-type toggles.
