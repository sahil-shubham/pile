//! D16's rule tables (`research/editor-core/e2/structure.md`): CodeMirror's `lang-markdown` command tests, as
//! they are or changed to Typora's rule where the spec says so (≠), Zed's list tests, Typora's observed rows.
//! Every row runs on the page and in source mode, with the same result (`typora-bugs.md` row 14).

use super::*;
use crate::commands::tests::{marked, state_in, state_of};
use crate::decoration::ViewMode;

/// The command's result from the marked `before`, on the page and in source: both must be `after`.
#[track_caller]
fn check(before: &str, command: crate::commands::Command, after: &str) {
    for mode in [ViewMode::Page, ViewMode::Source] {
        let state = state_in(before, mode);
        let result = command(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
        assert_eq!(result, after, "{before:?} in {mode:?}");
    }
}

/// A command in source mode only: a caret inside a prefix exists only there.
#[track_caller]
fn check_source(before: &str, command: crate::commands::Command, after: &str) {
    let state = state_in(before, ViewMode::Source);
    let result = command(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
    assert_eq!(result, after, "{before:?} in source");
}

/// `enter` with `EnterMode::Line` (pile's journal), on the page and in source.
#[track_caller]
fn check_line(before: &str, after: &str) {
    for mode in [ViewMode::Page, ViewMode::Source] {
        let state = state_in(before, mode);
        let config = crate::Config { enter: crate::EnterMode::Line, ..(**state.config()).clone() };
        let state = state.reconfigure(std::sync::Arc::new(config));
        let result = enter(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
        assert_eq!(result, after, "{before:?} in {mode:?}");
    }
}

#[test]
fn enter_as_a_line_break_keeps_lists_but_writes_one_line_break_elsewhere() {
    // pile's flows (`lists_continue_and_end_themselves`): one line break after prose and headings, lists and
    // quotes continue, an empty item leaves the list.
    check_line("Today:‸", "Today:\n‸");
    check_line("one‸two", "one\n‸two");
    check_line("# Title‸", "# Title\n‸");
    check_line("> quoted‸", "> quoted\n> ‸");
    check_line("- coffee‸", "- coffee\n- ‸");
    check_line("1. first‸", "1. first\n2. ‸");
    check_line("- [x] milk‸", "- [x] milk\n- [ ] ‸");
    check_line("- one\n- ‸", "- one\n\n‸");
}

#[test]
fn enter_in_a_prefix_is_a_plain_line_break() {
    // `e2/structure.md` §0.2, Zed's `test_newline_unordered_list_continuation` case 8.
    check_source("‸- item", enter, "\n‸- item");
    check_source("-‸ item", enter, "-\n‸item");
    check_source("> -‸ a", enter, "> -\n‸a");
    check_source("a\r\n‸- b", enter, "a\r\n\r\n‸- b");
}

#[test]
fn backspace_in_a_prefix_deletes_one_character() {
    check_source("- ‸item", backspace, "‸item");
    check_source("-‸ item", backspace, "‸ item");
    check_source("a\n‸- b", backspace, "a‸- b");
}

#[test]
fn cm6_insert_newline_continue_markup() {
    // `lang-markdown/test/test-commands.ts`, `insertNewlineContinueMarkup`.
    check("one‸", enter, "one\n\n‸");
    check("> one‸", enter, "> one\n>\n> ‸"); // ≠ CM (E-q1)
    check("> one\n>\n> ‸", enter, "> one\n\n‸");
    check("> > one\n> >\n> > ‸", enter, "> > one\n>\n> ‸");
    check("> > one‸", enter, "> > one\n> >\n> > ‸");
    check(" - one‸", enter, " - one\n - ‸");
    check(" *  one‸", enter, " *  one\n *  ‸");
    check("+ one‸", enter, "+ one\n+ ‸");
    check(" 1. one‸", enter, " 1. one\n 2. ‸");
    check("2)  one‸", enter, "2)  one\n3)  ‸");
    check("> - one‸", enter, "> - one\n> - ‸");
    check(" - one\n    1. two‸", enter, " - one\n    1. two\n    2. ‸");
    check(" - one\n - ‸", enter, " - one\n\n‸"); // ≠ CM (E-l14)
    check(" - one\n\n - two‸", enter, " - one\n\n - two\n\n - ‸");
    check(" - one\n - two‸", enter, " - one\n - two\n - ‸");
    check(" - one\n - two\n - ‸", enter, " - one\n - two\n\n‸"); // ≠ CM (E-l13)
    check(" - one\n\n - ‸", enter, " - one\n\n‸");
    check(" - ‸", enter, "‸");
    check(" 1. one\n 2. ‸", enter, " 1. one\n\n‸"); // ≠ CM (E-l14)
    check("> 1. one\n> 2. ‸", enter, "> 1. one\n>\n> ‸"); // ≠ CM
    check("1. one‸\n2. two", enter, "1. one\n2. ‸\n3. two");
    check("1. one‸\n2. two\n3. three\n1. four", enter, "1. one\n2. ‸\n3. two\n4. three\n1. four");
    check("1. a\n\n   1. b\n\n   2. ‸", enter, "1. a\n\n   1. b\n\n2. ‸");
    check("- a\n  b‸", enter, "- a\n  b\n- ‸"); // ≠ CM (E-l22)
    check("- ```foo‸", enter, "- ```foo\n  ‸\n  ```\n");
    check("- [ ] item 1\n  - [ ] item 1.1‸", enter, "- [ ] item 1\n  - [ ] item 1.1\n  - [ ] ‸");
    check(" - one\n\t- two‸", enter, " - one\n\t- two\n\t- ‸");
}

#[test]
fn enter_splits_paragraphs_and_spans() {
    check("hello‸ world", enter, "hello\n\n‸ world");
    check("‸hello", enter, "\n\n‸hello");
    check("ab‸\ncd", enter, "ab\n\n‸cd");
    check("**bo‸ld**", enter, "**bo**\n\n**‸ld**");
    check("*a **b‸c** d*", enter, "*a **b***\n\n***‸c** d*");
    check("`co‸de`", enter, "`co`\n\n`‸de`");
    check("a\r\nb‸c", enter, "a\r\nb\r\n\r\n‸c");
    check("ab«cd»ef", enter, "ab\n\n‸ef");
    // A caret touching a span's markers from inside splits outside them; one in a link splits after it.
    check("a **‸bold**", enter, "a \n\n‸**bold**");
    check("**bold‸** b", enter, "**bold**\n\n‸ b");
    check("a [li‸nk](u) b", enter, "a [link](u)\n\n‸ b");
    // The HTML subset splits balanced like any paired span; a `<br>` or `<img>` splits after it.
    check("H<sub>a‸b</sub>O", enter, "H<sub>a</sub>\n\n<sub>‸b</sub>O");
    check("<u>*a‸b*</u>", enter, "<u>*a*</u>\n\n<u>*‸b*</u>");
    check("<sub‸>ab</sub>", enter, "\n\n‸<sub>ab</sub>");
    check("a<b‸r>b", enter, "a<br>\n\n‸b");
}

#[test]
fn enter_in_headings() {
    check("## Title‸", enter, "## Title\n\n‸");
    check("## ‸Title", enter, "\n\n## ‸Title");
    check("## Ti‸tle", enter, "## Ti\n\n## ‸tle");
}

#[test]
fn enter_in_lists_and_tasks() {
    check("- [x] done‸", enter, "- [x] done\n- [ ] ‸");
    check("- [X] x‸", enter, "- [X] x\n- [ ] ‸");
    check("- [x] ‸text", enter, "- [ ] \n- [x] ‸text");
    check("- [ ] ta‸sk", enter, "- [ ] ta\n- [ ] ‸sk");
    check("- [x] ta‸sk", enter, "- [x] ta\n- [x] ‸sk");
    check("- it‸em", enter, "- it\n- ‸em");
    check("10. tenth‸", enter, "10. tenth\n11. ‸");
    check("*   star‸", enter, "*   star\n*   ‸");
    check("- [ ] ‸", enter, "‸");
    // `- a\n  - ` alone is an empty nested item too (a setext heading in CommonMark; never in pile, W11).
    check("- a\n  - ‸", enter, "- a\n- ‸");
    check("- a\n  - b\n  - ‸", enter, "- a\n  - b\n- ‸");
    check("1. a\n   1. b\n   2. ‸", enter, "1. a\n   1. b\n2. ‸");
    check("- item\n  - sub\n- ‸", enter, "- item\n  - sub\n\n‸");
    check("- a‸\n  - b", enter, "- a\n- ‸\n  - b");
    check("1. ‸x\n2. y", enter, "1. \n2. ‸x\n3. y");
    check("1) paren‸\n2) second", enter, "1) paren\n2) ‸\n3) second");
}

#[test]
fn enter_converts_fences_rules_and_tables() {
    check("```js‸", enter, "```js\n‸\n```\n");
    check("```js‸\n\nmore", enter, "```js\n‸\n```\n\nmore");
    check("~~~~‸", enter, "~~~~\n‸\n~~~~\n");
    check("> ```‸", enter, "> ```\n> ‸\n> ```\n");
    check("---‸", enter, "---\n\n‸");
    check("| a | b |‸", enter, "| a | b |\n|---|---|\n| ‸  |   |");
    check("| a \\| b |‸", enter, "| a \\| b |\n|---|\n| ‸  |");
}

#[test]
fn enter_in_code_keeps_indentation() {
    check("```\n  x‸\n```", enter, "```\n  x\n  ‸\n```");
    check("    code‸", enter, "    code\n    ‸");
}

#[test]
fn shift_enter_is_a_soft_break() {
    check("ab‸cd", soft_break, "ab\n‸cd");
    check("**bo‸ld**", soft_break, "**bo**\n**‸ld**");
    check("> ab‸cd", soft_break, "> ab\n> ‸cd");
}

#[test]
fn backspace_at_a_block_start_removes_one_level() {
    // Typora's chain (`e2/structure.md` §3) and CM6's `deleteMarkupBackward` where they agree; a task's box and
    // bullet go together (W7, `writing-feel.md` §4: real Typora; Sahil's call, 2026-10-25).
    check("- [ ] ‸text", backspace, "‸text");
    check("1. [x] ‸x", backspace, "‸x");
    check("- [ ] a\n  - [x] ‸b", backspace, "- [ ] a\n- [x] ‸b");
    check("- ‸item one\n- item two", backspace, "‸item one\n\n- item two");
    check("> x\n\n1. ‸first\n2. second", backspace, "> x\n\n‸first\n\n1. second");
    check("- a\n- ‸b\n- c", backspace, "- a\n\n‸b\n\n- c");
    check("- a\n  - ‸b", backspace, "- a\n- ‸b");
    check("1. a\n   1. ‸b", backspace, "1. a\n2. ‸b");
    check("> ‸quote line", backspace, "‸quote line");
    check("> > ‸x", backspace, "> ‸x");
    check("> ‸a\n> b\n>\n> c", backspace, "‸a\nb\n\n> c");
    check("## ‸Head", backspace, "‸Head");
    check("## ‸Head ##", backspace, "‸Head");
    check("Heading\n---\n\n‸x", backspace, "Heading\n---‸x");
    check("‸Heading\n===", backspace, "‸Heading");
    check("quote line\n\n‸first", backspace, "quote line‸first");
    check("```\n‸x\n```", backspace, "‸x");
    no_op_check("‸first");
    // After a rule: the first press selects it, the second deletes it.
    check("---\n\n‸text", backspace, "«---»\n\ntext");
    // Not at a block start: the plain backspace.
    check("ab‸c", backspace, "a‸c");
    check("- a\n  ‸b", backspace, "- a‸b");
}

fn no_op_check(before: &str) {
    assert!(backspace(&crate::commands::tests::state_of(before)).is_none(), "{before:?}");
}

#[test]
fn tab_nests_items_under_their_previous_sibling() {
    check("- a\n- b‸", indent, "- a\n  - b‸");
    check("1. a\n2. b‸\n3. c", indent, "1. a\n   2. b‸\n2. c");
    check("- [ ] a\n  - b\n- [ ] c‸", indent, "- [ ] a\n  - b\n  - [ ] c‸");
    check("- a\n- b‸\n  more\n  - child", indent, "- a\n  - b‸\n    more\n    - child");
    check("> - a\n> - b‸", indent, "> - a\n>   - b‸");
    check(" - one\n\t- two\n\t- three‸", indent, " - one\n\t- two\n\t\t- three‸");
    // The first item has nothing to nest under: the key is used up, nothing changes.
    check("- a‸", indent, "- a‸");
    // In a paragraph: a tab. In code: the block's indent unit (D17), four spaces when it has none.
    check("ab‸c", indent, "ab\t‸c");
    check("```\nx‸\n```", indent, "```\nx    ‸\n```");
    check("```\nif x:\n  y\n‸\n```", indent, "```\nif x:\n  y\n  ‸\n```");
    check("```\nif x:\n\ty\n‸\n```", indent, "```\nif x:\n\ty\n\t‸\n```");
}

#[test]
fn shift_tab_moves_items_out() {
    check("- a\n  - b‸", outdent, "- a\n- b‸");
    check("1. a\n   1. b‸", outdent, "1. a\n2. b‸");
    check("- [ ] a\n  - [ ] b‸", outdent, "- [ ] a\n- [ ] b‸");
    check("- a\n  - b‸\n    more", outdent, "- a\n- b‸\n  more");
    check("- - A\n  - B‸", outdent, "- - A\n- B‸");
    // A top-level item: nothing.
    check("- a‸", outdent, "- a‸");
    // A paragraph: one tab or up to two spaces off the line.
    check("\tab‸", outdent, "ab‸");
    check("   ab‸", outdent, " ab‸");
}

#[test]
fn tab_over_several_items_nests_each() {
    // Typora 1.5 "Fix indent behavior for multiple list items": every item the selection touches moves in.
    check("- a\n- «b\n- c»", indent, "- a\n  - «b\n  - c»");
    check("- a\n  - «b\n  - c»", outdent, "- a\n- «b\n- c»");
    // A run of siblings nests under the one before it, by its unit, and the items after renumber.
    check("1. a\n2. «b\n3. c»\n4. d", indent, "1. a\n   2. «b\n   3. c»\n2. d");
    check("1. a\n   1. «b\n   2. c»", outdent, "1. a\n2. «b\n3. c»");
    // Ordered siblings after the parent number on past the items moved out to their level.
    check("1. a\n   1. «b\n   2. c»\n2. d", outdent, "1. a\n2. «b\n3. c»\n4. d");
    check("1. a\n   1. b‸\n2. c\n\nx", outdent, "1. a\n2. b‸\n3. c\n\nx");
    // An item's children go with it, once; the list's first item holds the run back; a selection ending at a
    // line's start leaves that line's item alone.
    check("- a\n- «b\n  - c»", indent, "- a\n  - «b\n    - c»");
    check("- «a\n- b»", indent, "- «a\n- b»");
    check("- a\n- «b\n»- c", indent, "- a\n  - «b\n»- c");
    check("- «a\n  - b»", outdent, "- «a\n- b»");
    // A selection starting in a line's indentation (Vim's Visual-line) touches that line's item, not its parent.
    check("- a\n«  - b\n    - c»", outdent, "- a\n«- b\n  - c»");
}

#[test]
fn a_counted_nest_repeats_over_the_selection_each_time_leaves() {
    // pile's Vim `2⇧Tab` over two items: both move out twice, one step.
    check("- a\n  - b\n    - «c\n    - d»", |s| nest_list_items(s, true, 2), "- a\n  - b\n- «c\n- d»");
    // `2Tab`: under `b`, then no item above at that level.
    check("- a\n- b\n- «c»", |s| nest_list_items(s, false, 2), "- a\n- b\n  - «c»");
    check("text‸", |s| nest_list_items(s, false, 3), "text‸");
}

#[test]
fn tab_and_shift_tab_over_selected_code_lines_indent_each_line() {
    // Typora 1.5 "Shift + Tab will outdent selected contents in code block": a selection of code lines is
    // indented or outdented line by line, its text kept.
    check("```\n«a\nb»\n```", indent, "```\n    «a\n    b»\n```");
    check("```\n    «a\n    b»\n```", outdent, "```\n«a\nb»\n```");
    // Fences stay; code in a quote or an item keeps its container prefix.
    check("«```\na\n```»", indent, "«```\n    a\n```»");
    check("> ```\n> «a\n> b»\n> ```", indent, "> ```\n>     «a\n>     b»\n> ```");
    check("> ```\n>     «a\n>     b»\n> ```", outdent, "> ```\n> «a\n> b»\n> ```");
    check("- a\n  ```\n  «x\n  y»\n  ```", indent, "- a\n  ```\n      «x\n      y»\n  ```");
    // Over several paragraph lines, each line moves in by a tab after its quote markers, never replaced.
    check("> «a\n> b»", indent, "> \t«a\n> \tb»");
    check("> \t«a\n> \tb»", outdent, "> «a\n> b»");
    // A selection within one line, or of one whole line, indents that line too: Tab never deletes it.
    check("```\n«a\n»b\n```", indent, "```\n    «a\n»b\n```");
    check("```\na«b»c\n```", indent, "```\n    a«b»c\n```");
    check("a«b»c", indent, "\ta«b»c");
}

#[test]
fn shift_tab_in_code_outdents_the_carets_line() {
    check("```\n    x‸\n```", outdent, "```\nx‸\n```");
    check("```\n\tx‸\n```", outdent, "```\nx‸\n```");
}

#[test]
fn toggle_task_flips_the_carets_item() {
    check("- [ ] a‸", toggle_task, "- [x] a‸");
    check("- [x] a‸", toggle_task, "- [ ] a‸");
    check("- [X] a‸", toggle_task, "- [ ] a‸");
    check("> 1. [ ] a‸", toggle_task, "> 1. [x] a‸");
    // The innermost item; a caret on an item's later line is still in it.
    check("- [ ] a\n  - [ ] b‸", toggle_task, "- [ ] a\n  - [x] b‸");
    check("- [ ] a‸\n  - [ ] b", toggle_task, "- [x] a‸\n  - [ ] b");
    check("- [ ] a\n  more‸", toggle_task, "- [x] a\n  more‸");
    // Each item once, however many carets it holds.
    check("- [ ] a‸\n- [x] b‸", toggle_task, "- [x] a‸\n- [ ] b‸");
    check("- [ ] a‸b‸", toggle_task, "- [x] a‸b‸");
    assert!(toggle_task(&state_of("- a‸")).is_none(), "not a task");
    assert!(toggle_task(&state_of("a‸")).is_none());
    // A click on a box: that item's, the selection untouched.
    check("- [ ] a\n- [ ] b‸", |s| toggle_task_at(s, 2), "- [x] a\n- [ ] b‸");
    assert!(toggle_task_at(&state_of("a‸"), 0).is_none());
}

#[test]
fn toggle_task_over_a_selection_flips_the_items_it_covers() {
    // Typora 1.10 "Fix select lists items and toggle list type be applied on wrong blocks": a selection from
    // one item into the next flips both, and nothing outside it.
    check("- [ ] a\n- [ ] «b\n- [ ] c»\n- [ ] d", toggle_task, "- [ ] a\n- [x] «b\n- [x] c»\n- [ ] d");
    // Mixed boxes take the opposite of the first one's state; an item without a box is skipped.
    check("- [x] «a\n- [ ] b»", toggle_task, "- [ ] «a\n- [ ] b»");
    check("- [ ] «a\n- b\n- [ ] c»", toggle_task, "- [x] «a\n- b\n- [x] c»");
}
