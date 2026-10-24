//! Table operations (`research/editor-core/e2/tables.md` §5-7): each example, then the properties.

use proptest::prelude::*;

use super::*;
use crate::commands::tests::{marked, state_in, state_of};
use crate::decoration::ViewMode;
use crate::syntax::{BlockKind, Syntax};

/// Runs in both view modes: the table keys make the same bytes and selection in source as on the page
/// (`typora-bugs.md` row 14).
#[track_caller]
fn run(before: &str, f: impl Fn(&EditorState) -> Option<TransactionSpec>, after: &str) {
    for mode in [ViewMode::Page, ViewMode::Source] {
        let state = state_in(before, mode);
        let result = f(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
        assert_eq!(result, after, "{before:?} in {mode:?}");
    }
}

#[test]
fn the_model_splits_rows_as_pulldown_does() {
    let state = state_of("| a | b \\| c |\n|---|:-:|\n| 1 |\n| x | y | z |\n");
    let table = Table::at(&state, 2).unwrap();
    assert_eq!(table.columns, 2);
    assert_eq!(table.aligns, [Align::None, Align::Center]);
    assert_eq!(table.runs, [3, 1]);
    let text = |r: &Range<usize>| state.doc().slice_to_string(r.clone());
    assert_eq!(table.rows[0].cells.iter().map(|c| text(&c.content)).collect::<Vec<_>>(), ["a", "b \\| c"]);
    assert_eq!(table.rows[2].cells.len(), 1, "a short row");
    assert_eq!(table.rows[3].cells.len(), 3, "excess cells kept");
    let state = state_of("a | b\n--|--\n1 | 2");
    let table = Table::at(&state, 0).unwrap();
    assert!(table.rows.iter().all(|r| r.lead.is_none() && r.trail.is_none()));
    assert_eq!(table.columns, 2);
    let state = state_of("> | a |\n> |---|\n> | b |");
    let table = Table::at(&state, 3).unwrap();
    assert_eq!(table.rows[2].start, table.rows[2].line.from + 2, "the quote prefix isn't the row's");
}

#[test]
fn rows() {
    // ⌘Enter, compact and padded (`hands.md:182`, `:306`).
    run("|a|b|\n|-|:-:|\n|1|22‸|", insert_row_below, "|a|b|\n|-|:-:|\n|1|22|\n|‸||");
    run("| Name     | Kind |\n| -------- | ---- |\n| x‸        | y    |", insert_row_below, "| Name     | Kind |\n| -------- | ---- |\n| x        | y    |\n| ‸         |      |");
    run("|a‸|b|\n|-|-|\n|1|2|", insert_row_below, "|a|b|\n|-|-|\n|‸||\n|1|2|");
    run("|a|b|\n|-|-|\n|1‸|2|", insert_row_above, "|a|b|\n|-|-|\n|‸||\n|1|2|");
    run("> |a|\n> |-|\n> |1‸|", insert_row_below, "> |a|\n> |-|\n> |1|\n> |‸|");
    // An empty row has both outer pipes even in a table without them (`|` alone would end the table).
    run("a | b\n--|--\n1‸ | 2", insert_row_below, "a | b\n--|--\n1 | 2\n|‸||");
    // An empty padded row is copied padded.
    run("| a | b |\n|---|---|\n|  ‸ |   |", insert_row_below, "| a | b |\n|---|---|\n|   |   |\n| ‸  |   |");
    // ⇧⌘⌫.
    run("|a|b|\n|-|-|\n|1‸|2|\n|3|4|", delete_row, "|a|b|\n|-|-|\n|«3»|4|");
    run("|a|b|\n|-|-|\n|1|2|\n|3|4‸|", delete_row, "|a|b|\n|-|-|\n|1|«2»|");
    // The last body row: the caret goes up to the header, its cell selected.
    run("|a|b|\n|-|-|\n|1|2‸|", delete_row, "|a|«b»|\n|-|-|");
    run("| a‸ | b |\n|---|---|\n| 1 | 2 |", delete_row, "| ‸ |  |\n|---|---|\n| 1 | 2 |");
    run("|a|\n|-‸|\n|1|", delete_row, "|a|\n|-‸|\n|1|");
    // ⌥↑/⌥↓: contents swap; terminators and prefixes stay put.
    run("|a|\n|-|\n|A|\n|B‸|\n|C|", |s| move_row(s, true), "|a|\n|-|\n|B‸|\n|A|\n|C|");
    run("|a|\n|-|\n|A‸|\n|B|", |s| move_row(s, false), "|a|\n|-|\n|B|\n|A‸|");
    run("|a|\n|-|\n|A‸|\n|B|", |s| move_row(s, true), "|a|\n|-|\n|A‸|\n|B|");
    run("|a‸|\n|-|\n|A|", |s| move_row(s, false), "|a‸|\n|-|\n|A|");
}

#[test]
fn columns() {
    run(
        "| a   | b‸   |\n| --- | --- |\n| 1   | 2   |",
        |s| insert_column(s, false),
        "| a   | ‸    | b   |\n| --- | --- | --- |\n| 1   |     | 2   |",
    );
    run("|a‸|b|\n|-|-|\n|1|2|", |s| insert_column(s, true), "|a|‸|b|\n|-|-|-|\n|1||2|");
    run("|a|b‸|\n|-|-|\n|1|2|", |s| insert_column(s, true), "|a|b|‸|\n|-|-|-|\n|1|2||");
    run("| a‸   | b   |\n| --- | --- |\n| 1   | 2   |", delete_column, "| «b»   |\n| --- |\n| 2   |");
    run("a‸ | b\n--|--\n1 | 2", delete_column, "| «b»\n|--\n| 2");
    run("|a‸|", delete_column, "|a‸|");
    run("|a‸|bb|\n|-|:-:|\n|1|2|", |s| move_column(s, true), "|bb|a‸|\n|:-:|-|\n|2|1|");
    run("|a|bb‸|\n|-|:-:|\n|1|2|", |s| move_column(s, false), "|bb‸|a|\n|:-:|-|\n|2|1|");
    run("|a‸|bb|\n|-|:-:|", |s| move_column(s, false), "|a‸|bb|\n|-|:-:|");
}

#[test]
fn alignment_moves_colons_only() {
    let center = |s: &EditorState| align_column(s, Align::Center);
    run("| a‸ |\n| --- |", center, "| a‸ |\n|:---:|");
    run("| a‸ |\n| --- |", |s| align_column(s, Align::Left), "| a‸ |\n|:--- |");
    run("| a‸ |\n| --- |", |s| align_column(s, Align::Right), "| a‸ |\n| ---:|");
    run("| a‸ |\n|:---:|", |s| align_column(s, Align::None), "| a‸ |\n| --- |");
    run("|a|b‸|\n|-|-|", center, "|a|b‸|\n|-|:-:|");
    run("|a‸|\n|:-:|", center, "|a‸|\n|:-:|");
    // Only colon and padding bytes change: a right colon in `| --- |` replaces one space.
    let state = state_of("| a‸ | b |\n| --- | --- |");
    let tr = state.update(align_column(&state, Align::Right).unwrap());
    assert_eq!(tr.changes().desc().changed_ranges(false).into_iter().map(|(a, b, _, _)| (a, b)).collect::<Vec<_>>(), [(15, 16)]);
}

#[test]
fn alignment_of_several_columns_and_from_a_menu() {
    // Typora 1.4: a selection over cells of one row aligns their columns; over several rows, every column.
    let center = |s: &EditorState| align_column(s, Align::Center);
    run("| «a | b» | c |\n|---|---|---|", center, "| «a | b» | c |\n|:---:|:---:|---|");
    run("| »a | b« | c |\n|---|---|---|", center, "| »a | b« | c |\n|:---:|:---:|---|");
    run("| «a | b | c |\n|---|---|---|\n| 1» | 2 | 3 |", center, "| «a | b | c |\n|:---:|:---:|:---:|\n| 1» | 2 | 3 |");
    // From a menu on the table, wherever the caret is: no scroll, the selection stays.
    let state = state_of("x‸\n\n| a | b |\n|---|---|");
    let spec = align_columns_at(&state, 3, 0..2, Align::Right).unwrap();
    assert!(!spec.scroll_into_view);
    assert_eq!(marked(&state.update(spec).state()), "x‸\n\n| a | b |\n|---:|---:|");
    assert!(align_columns_at(&state, 0, 0..2, Align::Right).is_none(), "not a table");
    let state = state_of("x‸\n\n| a | b |\n|---:|---:|");
    assert!(align_columns_at(&state, 3, 0..2, Align::Right).is_none(), "already aligned");
}

#[test]
fn widths_are_dash_runs() {
    run("| a‸ | b | c |\n| --- | --- | --- |", |s| set_widths_at(s, 0, &[0.25, 0.25, 0.5]), "| a‸ | b | c |\n| -------- | ------- | --------------- |");
    run("| a‸ | b |\n| --- | ------ |", |s| reset_widths_at(s, 0), "| a‸ | b |\n| ----- | ----- |");
    run("| a‸ | b |\n| --- | --- |", |s| set_widths_at(s, 0, &[0.5, 0.5]), "| a‸ | b |\n| --- | --- |");
    run("|a‸|b|\n|:-|-:|", |s| set_widths_at(s, 0, &[0.9, 0.1]), "|a‸|b|\n|:---------------------------|---:|");
    // A border drag happens wherever the caret is (§0.4): the table at the position changes, nothing scrolls.
    let state = state_of("pa«ra»\n\n| a | b |\n| --- | --- |");
    let spec = set_widths_at(&state, 7, &[1.0, 3.0]).unwrap();
    assert!(!spec.scroll_into_view);
    assert_eq!(marked(&state.update(spec).state()), "pa«ra»\n\n| a | b |\n| ----- | --------------- |");
    assert!(set_widths_at(&state, 7, &[1.0]).is_none(), "one fraction per column");
    assert!(set_widths_at(&state, 0, &[1.0, 3.0]).is_none(), "not a table");
    let state = state_of("x‸\n\n| a | b |\n| --- | ------ |");
    assert_eq!(marked(&state.update(reset_widths_at(&state, 4).unwrap()).state()), "x‸\n\n| a | b |\n| ----- | ----- |");
}

#[test]
fn runs_for_snaps_and_keeps_steps_small() {
    // At least 10 dashes a column, so one dash is a small share of the table (§0.5).
    assert_eq!(runs_for(&[3, 3, 3], &[1.0, 1.0, 2.0]), [8, 7, 15]);
    assert_eq!(runs_for(&[3, 3, 3, 3], &[1.0, 2.0, 3.0, 4.0]), [4, 8, 12, 16]);
    // The narrowest column gets 3; the total stays at most 120.
    assert_eq!(runs_for(&[1, 1], &[0.9, 0.1]), [27, 3]);
    assert_eq!(runs_for(&[100, 100], &[1.0, 2.0]), [40, 80]);
    // Runs that already give the widths come back as they are, so a click on a border writes nothing.
    assert_eq!(runs_for(&[3, 6], &[1.0, 2.0]), [3, 6]);
    assert_eq!(runs_for(&[3, 6], &[10.0, 20.0]), [3, 6]);
    // Nothing to go by: the old runs.
    assert_eq!(runs_for(&[3, 4], &[1.0, f64::NAN]), [3, 4]);
    assert_eq!(runs_for(&[3, 4], &[1.0, 0.0]), [3, 4]);
    assert_eq!(runs_for(&[3, 4], &[]), [3, 4]);
    // Many columns: every run at least 3, the total within 3 a column.
    let fractions: Vec<f64> = (1..=50).map(f64::from).collect();
    let runs = runs_for(&[3; 50], &fractions);
    assert!(runs.iter().all(|&r| r >= 3), "{runs:?}");
    assert!(runs.iter().sum::<usize>() <= 150, "{runs:?}");
}

#[test]
fn the_pure_splitter_matches_the_model() {
    let split = split_cells("| a || b \\| c |").unwrap();
    assert_eq!((split.lead, split.trail), (Some(0), Some(14)));
    let cells: Vec<_> = split.cells.iter().map(|c| (c.seg.clone(), c.content.clone())).collect();
    assert_eq!(cells, [(1..4, 2..3), (5..5, 5..5), (6..14, 7..13)]);
    assert_eq!(split_cells("a | b").unwrap().cells.len(), 2);
    assert_eq!(split_cells("|"), None);
    assert_eq!(delimiter_info("|:--|---:|:-:|---|"), (vec![Align::Left, Align::Right, Align::Center, Align::None], vec![2, 3, 1, 3]));
    assert_eq!(delimiter_info("|"), (vec![], vec![]));
    // The model's rows are the splitter's, moved past the container prefix.
    let state = state_of("> | a |  |\n> |---|---|");
    let table = Table::at(&state, 3).unwrap();
    let split = split_cells("| a |  |").unwrap();
    assert_eq!(table.rows[0].cells.iter().map(|c| c.content.start - 2).collect::<Vec<_>>(), split.cells.iter().map(|c| c.content.start).collect::<Vec<_>>());
    assert_eq!(delimiter_info("|---|---|"), (table.aligns.clone(), table.runs.clone()));
}

#[test]
fn insert_table_writes_typoras_default() {
    let e = "|      |      |      |";
    let d = "| ---- | ---- | ---- |";
    let table = |cont: &str| [e, d, e, e, e].join(&format!("\n{cont}"));
    let first = "| ‸     |      |      |";
    let marked_table = |cont: &str| format!("{first}{}", &table(cont)[e.len()..]);
    // An empty document, an empty line between paragraphs (blank lines keep it apart).
    run("‸", insert_table, &marked_table(""));
    run("a\n‸\nb", insert_table, &format!("a\n\n{}\n\nb", marked_table("")));
    // A line with text: after its paragraph.
    run("te‸xt\nmore\n\nafter", insert_table, &format!("text\nmore\n\n{}\n\nafter", marked_table("")));
    run("pa‸ra\n# h", insert_table, &format!("para\n\n{}\n\n# h", marked_table("")));
    // An empty list item takes it; a quote's lines carry the quote.
    run("- a\n- ‸", insert_table, &format!("- a\n- {}", marked_table("  ")));
    run("> a‸", insert_table, &format!("> a\n>\n> {}", marked_table("> ")));
    // Not in a table or code.
    run("| a‸ |\n|---|", insert_table, "| a‸ |\n|---|");
    run("```\nco‸de\n```", insert_table, "```\nco‸de\n```");
    // It is a table: 3 columns, a header and 3 body rows, every cell empty.
    let state = state_of("‸");
    let next = state.update(insert_table(&state).unwrap()).state();
    let t = Table::at(&next, 0).unwrap();
    assert_eq!((t.columns, t.rows.len()), (3, 5));
    assert!(t.rows.iter().enumerate().filter(|(i, _)| *i != 1).all(|(_, r)| r.cells.iter().all(|c| c.content.is_empty())));
}

/// Runs `f` on the page only, where pipes and padding don't show.
#[track_caller]
fn page(before: &str, f: impl Fn(&EditorState) -> Option<TransactionSpec>, after: &str) {
    in_mode(ViewMode::Page, before, f, after);
}

#[track_caller]
fn in_mode(mode: ViewMode, before: &str, f: impl Fn(&EditorState) -> Option<TransactionSpec>, after: &str) {
    let state = state_in(before, mode);
    let result = f(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
    assert_eq!(result, after, "{before:?} in {mode:?}");
}

#[test]
fn arrows_cross_cells_not_pipes() {
    use crate::commands::{move_char_backward as left, move_char_forward as right};
    let doc = |marked: &str| format!("{marked}\n|---|---|\n| 1 | 2 |");
    page(&doc("| a‸ | b |"), right, &doc("| a | ‸b |"));
    page(&doc("| a | ‸b |"), left, &doc("| a‸ | b |"));
    // From the last cell to the next row's first, over the delimiter row; and back.
    page("| a | b‸ |\n|---|---|\n| 1 | 2 |", right, "| a | b |\n|---|---|\n| ‸1 | 2 |");
    page("| a | b |\n|---|---|\n| ‸1 | 2 |", left, "| a | b‸ |\n|---|---|\n| 1 | 2 |");
    // An empty cell is one stop, in compact rows too.
    page("|a‸||b|\n|-|-|-|", right, "|a|‸|b|\n|-|-|-|");
    page("|a|‸|b|\n|-|-|-|", right, "|a||‸b|\n|-|-|-|");
    page("|a||‸b|\n|-|-|-|", left, "|a|‸|b|\n|-|-|-|");
    // Into a table from the lines around it: its first cell's start, its last cell's end.
    page("x\n‸\n| a | b |\n|---|---|", right, "x\n\n| ‸a | b |\n|---|---|");
    page("| a | b |\n|---|---|\n‸\ny", left, "| a | b‸ |\n|---|---|\n\ny");
    page("> | a | b |\n> |---|---|\n> | 1 | 2‸ |\n\nx", right, "> | a | b |\n> |---|---|\n> | 1 | 2 |\n‸\nx");
    // An excess cell doesn't show: the row ends at the last real cell.
    page("| a | b |\n|---|---|\n| 1 | 2‸ | 3 |\n\nx", right, "| a | b |\n|---|---|\n| 1 | 2 | 3 |\n‸\nx");
    // ⇧→ extends the same way.
    page(&doc("| a‸ | b |"), crate::commands::select_char_forward, &doc("| a« | »b |"));
    // Source shows the pipes: the caret steps onto them.
    in_mode(ViewMode::Source, &doc("| a‸ | b |"), right, &doc("| a ‸| b |"));
}

#[test]
fn words_and_line_ends_stay_in_cells() {
    use crate::commands::{move_to_paragraph_end, move_to_paragraph_start, move_word_backward, move_word_forward};
    page("| ab‸ | cd |\n|---|---|\n| 1 | 2 |", move_word_forward, "| ab | cd‸ |\n|---|---|\n| 1 | 2 |");
    page("| ab | cd‸ |\n|---|---|\n| 1 | 2 |", move_word_forward, "| ab | cd |\n|---|---|\n| 1‸ | 2 |");
    page("| ab | cd |\n|---|---|\n| 1 | 2‸ |", move_word_forward, "| ab | cd |\n|---|---|\n| 1 | 2‸ |");
    page("| ab | ‸cd |\n|---|---|", move_word_backward, "| ‸ab | cd |\n|---|---|");
    page("| ab | cd |\n|---|---|\n| ‸1 | 2 |", move_word_backward, "| ab | ‸cd |\n|---|---|\n| 1 | 2 |");
    // ⌃A ⌃E: the row's first and last cell (Typora's ⌘← ⌘→ in a table).
    page("| a‸b | c |\n|---|---|", move_to_paragraph_end, "| ab | c‸ |\n|---|---|");
    page("| ab | c‸ |\n|---|---|", move_to_paragraph_start, "| ‸ab | c |\n|---|---|");
}

#[test]
fn the_page_never_puts_a_caret_between_cells() {
    let clip = |marked_doc: &str| {
        let state = state_in(marked_doc, ViewMode::Page);
        crate::commands::page_selection(&state, state.selection()).map(|s| s.main().head())
    };
    assert_eq!(clip("| a |‸ b |\n|---|---|"), Some(3), "after a cell: its end");
    assert_eq!(clip("‸| a | b |\n|---|---|"), Some(2), "before the first: its start");
    assert_eq!(clip("| a | b |‸\n|---|---|"), Some(7));
    assert_eq!(clip("| a | b‸ |\n|---|---|"), None);
    assert_eq!(clip("| a | b |\n|-‸--|---|"), Some(7), "the delimiter row: the header's last cell");
    let state = state_in("| a |‸ b |\n|---|---|", ViewMode::Source);
    assert_eq!(crate::commands::page_selection(&state, state.selection()), None);
}

#[test]
fn deletions_keep_pipes_padding_and_the_delimiter_row() {
    use crate::commands::structure::backspace;
    use crate::commands::{
        delete_backward_by_decomposing, delete_char_backward, delete_char_forward, delete_to_paragraph_start, delete_word_backward, delete_word_forward, transpose,
    };
    let doc = |marked: &str| format!("{marked}\n|---|---|");
    // ⌦ at any cell's end, ⌫ at any cell's start: nothing (the key is spent).
    for (marked, f) in [
        ("| a‸ | b |", delete_char_forward as crate::commands::Command),
        ("|a‸|b|", delete_char_forward),
        ("| a | ‸b |", delete_char_backward),
        ("| a | ‸b |", delete_word_backward),
        ("| a‸ | b |", delete_word_forward),
        ("| a | ‸b |", delete_backward_by_decomposing),
        ("| a | ‸b |", delete_to_paragraph_start),
        ("| a |  ‸ |", delete_char_backward),
    ] {
        let state = state_in(&doc(marked), ViewMode::Page);
        let spec = f(&state).unwrap_or_else(|| panic!("{marked:?} spends the key"));
        assert_eq!(marked_after(&state, spec), doc(marked), "{marked:?}");
    }
    // Within a cell they delete as anywhere, up to its edges.
    page(&doc("| foo | ba‸r |"), delete_word_backward, &doc("| foo | ‸r |"));
    page(&doc("| fo‸o | bar |"), delete_word_forward, &doc("| fo‸ | bar |"));
    page(&doc("| foo | ba‸r |"), delete_to_paragraph_start, &doc("| foo | ‸r |"));
    page(&doc("| foé‸ | b |"), delete_backward_by_decomposing, &doc("| foe‸ | b |"));
    page(&doc("| ab‸ | c |"), backspace, &doc("| a‸ | c |"));
    // ⌃T in a cell swaps within it; at its start nothing crosses the pipe.
    page(&doc("| ab‸ | c |"), transpose, &doc("| ba‸ | c |"));
    page(&doc("| a | ‸cd |"), transpose, &doc("| a | ‸cd |"));
    // A selection across cells clears their text (rows 68-70), the delimiter row included in the range.
    page(&doc("| «a | b» |"), backspace, &doc("| ‸ |  |"));
    page("| «a | b |\n|---|---|\n| 1» | 2 |", backspace, "| ‸ |  |\n|---|---|\n|  | 2 |");
    page("| «a | b |\n|---|---|\n| 1» | 2 |", clear_cells, "| ‸ |  |\n|---|---|\n|  | 2 |");
    // Reaching in from outside: the text outside goes, the cells it covers are cleared, no line joins the table.
    page("p«ara\n\n| a | b» |\n|---|---|", backspace, "p‸\n\n|  |  |\n|---|---|");
    page("| a | «b |\n|---|---|\n\nmo»re", delete_char_forward, "| a | ‸ |\n|---|---|\n\nre");
    // A row without outer pipes gets the one that keeps an emptied first or last cell a cell.
    page("«a | b»\n--|--", backspace, "|‸ | |\n--|--");
    page("a‸ | b\n--|--", backspace, "|‸ | b\n--|--");
    page("| a | b‸\n|--|--", backspace, "| a | ‸|\n|--|--");
    page("«a | b»\n--|--", |s| type_in_cell(s, ""), "|‸ | |\n--|--");
    // The whole table selected: it goes.
    page("x\n\n«| a | b |\n|---|---|»\n\ny", backspace, "x\n\n‸\n\ny");
    // ⌫ at a paragraph's start right after a table doesn't pull it into the last row.
    page("| a | b |\n|---|---|\n# ‸h", delete_char_backward, "| a | b |\n|---|---|\n# ‸h");
    // Source shows the pipes and deletes them like any text.
    in_mode(ViewMode::Source, &doc("| a‸ | b |"), delete_char_forward, &doc("| a‸| b |"));
    in_mode(ViewMode::Source, &doc("| «a | b» |"), backspace, &doc("| ‸ |"));
    // Cut leaves plain text to the plain deletion.
    assert!(clear_cells(&state_in("«ab»", ViewMode::Page)).is_none());
    assert!(clear_cells(&state_in(&doc("| «a | b» |"), ViewMode::Source)).is_none());
}

#[test]
fn replacements_keep_pipes_and_the_delimiter_row() {
    use crate::commands::{KillRing, inline, insert_newline_ignoring_field_editor, insert_tab_ignoring_field_editor, split_line};
    let typed = |text: &'static str| move |s: &EditorState| Some(s.replace_selection(text));
    // From a cell into the paragraph after: the cells are cleared, the text outside goes, and what is typed or
    // pasted goes where the cleared text starts, as a cell takes it.
    page("| a | «b |\n|---|---|\n\nmo»re", typed("x"), "| a | x‸ |\n|---|---|\n\nre");
    page("| a | «b |\n|---|---|\n\nmo»re", |s| inline::paste(s, "p|q\nr", false), "| a | p\\|q r‸ |\n|---|---|\n\nre");
    page("| a | «b |\n|---|---|\n\nmo»re", |s| inline::paste(s, "- l\n- m", false), "| a | - l - m‸ |\n|---|---|\n\nre");
    page("| a | «b |\n|---|---|\n\nmo»re", |s| KillRing { text: "y\nz".into(), last: None }.yank(s), "| a | y z‸ |\n|---|---|\n\nre");
    // From the paragraph before into a cell: the text goes where the paragraph's text went, as written.
    page("p«ara\n\n| a | b» |\n|---|---|", typed("x|y"), "px|y‸\n\n|  |  |\n|---|---|");
    // ⌃O, ⌥↩ and ⌥⇥ over cells and in one: the break is one space in a cell.
    page("| «a | b» |\n|---|---|", split_line, "| ‸  |  |\n|---|---|");
    page("| «a | b» |\n|---|---|", insert_newline_ignoring_field_editor, "|  ‸ |  |\n|---|---|");
    page("| a‸ | b |\n|---|---|", insert_newline_ignoring_field_editor, "| a ‸ | b |\n|---|---|");
    page("| «a | b» |\n|---|---|", insert_tab_ignoring_field_editor, "| \t‸ |  |\n|---|---|");
    // Typing over a cell's padding alone, or in the delimiter row: the padding and the dashes stay.
    page("a« »| b\n--|--", |s| type_in_cell(s, "x"), "ax‸ | b\n--|--");
    assert!(type_in_cell(&state_in("| a | b |\n|-«-»-|---|", ViewMode::Page), "x").is_none());
    // Nothing but pipes or the delimiter row selected: the text goes into the nearest cell.
    page("| a | b |\n|-«-»-|---|", typed("x"), "| a | bx‸ |\n|---|---|");
    page("| a | b |\n|---|---|\n| 1 | 2 |«\n»| 3 | 4 |", typed("x"), "| a | b |\n|---|---|\n| 1 | 2x‸ |\n| 3 | 4 |");
    // A row without outer pipes keeps its emptied cells.
    page("«a | b»\n--|--", typed(""), "|‸ | |\n--|--");
    // Source shows the pipes: the plain replacement.
    in_mode(ViewMode::Source, "| «a | b» |\n|---|---|", typed("x"), "| x‸ |\n|---|---|");
}

#[test]
fn a_deletion_in_a_table_looks_only_at_the_lines_it_covers() {
    // A table followed by many blank lines: ⌫ in a cell used to scan them all for the next line with text.
    let state = state_in(&format!("| ab‸ | c |\n|---|---|{}x", "\n".repeat(300_000)), ViewMode::Page);
    let start = std::time::Instant::now();
    let spec = crate::commands::structure::backspace(&state).unwrap();
    assert!(start.elapsed() < std::time::Duration::from_millis(500), "{:?}", start.elapsed());
    assert!(marked_after(&state, spec).starts_with("| a‸ | c |\n|---|---|\n"));
}

#[test]
fn kill_in_a_cell_takes_its_text_only() {
    let mut ring = crate::commands::KillRing::default();
    let state = state_in("| a‸bc | d |\n|---|---|", ViewMode::Page);
    let next = state.update(ring.kill(&state).unwrap()).state();
    assert_eq!(marked(&next), "| a‸ | d |\n|---|---|");
    assert_eq!(ring.text(), "bc");
}

fn marked_after(state: &EditorState, spec: TransactionSpec) -> String {
    marked(&state.update(spec).state())
}

#[test]
fn keys_in_a_table() {
    // Tab: the next cell's text selected; across rows past the delimiter; a new row from the last cell.
    run("| a‸ | b |\n|---|---|\n| 1 | 2 |", next_cell, "| a | «b» |\n|---|---|\n| 1 | 2 |");
    run("| a | b‸ |\n|---|---|\n| 1 | 2 |", next_cell, "| a | b |\n|---|---|\n| «1» | 2 |");
    run("| a | b |\n|---|---|\n| 1 | 2‸ |", next_cell, "| a | b |\n|---|---|\n| 1 | 2 |\n| ‸  |   |");
    run("|a|b|\n|-|-|\n|1‸|", next_cell, "|a|b|\n|-|-|\n|1|‸|");
    run("| a | b |\n|---|---|\n| ‸1 | 2 |", previous_cell, "| a | «b» |\n|---|---|\n| 1 | 2 |");
    run("| ‸a | b |\n|---|---|", previous_cell, "| ‸a | b |\n|---|---|");
    // Enter: down a row; out of the table from the last.
    run("| a‸ | b |\n|---|---|\n| 1 | 2 |", enter_in_table, "| a | b |\n|---|---|\n| «1» | 2 |");
    run("| a | b |\n|---|---|\n| 1 | 2‸ |", enter_in_table, "| a | b |\n|---|---|\n| 1 | 2 |\n\n‸");
    run("| a | b |\n|---|---|\n| 1 | 2‸ |\n\nnext", enter_in_table, "| a | b |\n|---|---|\n| 1 | 2 |\n\n‸next");
    // Backspace at a cell's start goes to the previous cell; Delete at the end does nothing.
    run("| a | ‸b |\n|---|---|", backspace_in_cell, "| a‸ | b |\n|---|---|");
    run("| a | b |\n|---|---|\n| ‸1 | 2 |", backspace_in_cell, "| a | b‸ |\n|---|---|\n| 1 | 2 |");
    run("| a | b |\n|---|---|\n| 1 | 2‸ |\n\nx", delete_at_table_end, "| a | b |\n|---|---|\n| 1 | 2‸ |\n\nx");
    // Typed pipes are escaped, in code spans too.
    run("| a‸ |\n|---|", |s| type_in_cell(s, "|b"), "| a\\|b‸ |\n|---|");
    run("| `a‸` |\n|---|", |s| type_in_cell(s, "|"), "| `a\\|‸` |\n|---|");
    run("| a\\‸ |\n|---|", |s| type_in_cell(s, "|"), "| a\\|‸ |\n|---|");
    run("| a‸ |\n|---|", |s| type_in_cell(s, "x\ny"), "| ax y‸ |\n|---|");
    run("| a‸ |\n|---|", |s| type_in_cell(s, "x\r\ny"), "| ax y‸ |\n|---|");
    // After an even backslash run a pipe is escaped (pulldown and Lezer disagree on `\\|`).
    run("| a\\\\‸ |\n|---|", |s| type_in_cell(s, "|"), "| a\\\\\\|‸ |\n|---|");
    // A backslash typed right before a separator gets a space after it, so the separator stays one.
    run("|a‸|b|\n|-|-|", |s| type_in_cell(s, "\\"), "|a\\‸ |b|\n|-|-|");
    // A selection across cells clears their text and keeps every pipe.
    run("| «a | b» |\n|---|---|", |s| type_in_cell(s, "x"), "| x‸ |  |\n|---|---|");
    run("| «a | b |\n|---|---|\n| 1» | 2 |", |s| type_in_cell(s, "x"), "| x‸ |  |\n|---|---|\n|  | 2 |");
}

/// A table document from a seed: compact or padded, with or without outer pipes, ragged rows, in a quote or not.
fn table_doc() -> impl Strategy<Value = (String, usize)> {
    (1usize..4, 0usize..4, any::<bool>(), any::<bool>(), any::<bool>(), proptest::collection::vec(0usize..4, 0..4), 0usize..1000).prop_map(
        |(columns, body, padded, outer, quoted, ragged, caret)| {
            let cell = |s: &str| if padded { format!(" {s:<3} ") } else { s.to_string() };
            let row = |cells: Vec<String>| {
                let inner = cells.join("|");
                if outer || cells.len() == 1 { format!("|{inner}|") } else { inner }
            };
            let prefix = if quoted { "> " } else { "" };
            let mut lines = vec![row((0..columns).map(|c| cell(&format!("h{c}"))).collect())];
            lines.push(row((0..columns).map(|_| if padded { " --- ".to_string() } else { "---".to_string() }).collect()));
            for r in 0..body {
                let n = ragged.get(r).map_or(columns, |&k| k.clamp(1, columns + 1));
                lines.push(row((0..n).map(|c| cell(&format!("{r}{c}"))).collect()));
            }
            let doc = lines.iter().map(|l| format!("{prefix}{l}")).collect::<Vec<_>>().join("\n") + "\n\nafter\n";
            (doc, caret)
        },
    )
}

fn caret_state(doc: &str, caret: usize) -> EditorState {
    let state = state_of(doc);
    let table_end = doc.find("\n\n").unwrap_or(doc.len());
    let pos = state.doc().floor_char_boundary(caret % table_end.max(1));
    let pos = crate::commands::content_start(&state, &state.doc().line_at(pos)).max(pos);
    state.update(TransactionSpec::select(Selection::cursor(pos))).state()
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    /// Every operation keeps one table with the expected columns, never touches a line it isn't about, and
    /// keeps the parse exact.
    #[test]
    fn operations_are_minimal_and_keep_the_table((doc, caret) in table_doc(), op in 0usize..14) {
        let state = caret_state(&doc, caret);
        let Some(before) = Table::at(&state, state.selection().main().head()) else { return Ok(()) };
        let spec = match op {
            0 => insert_row_below(&state),
            1 => insert_row_above(&state),
            2 => delete_row(&state),
            3 => move_row(&state, true),
            4 => move_row(&state, false),
            5 => insert_column(&state, true),
            6 => insert_column(&state, false),
            7 => delete_column(&state),
            8 => move_column(&state, true),
            9 => move_column(&state, false),
            10 => align_column(&state, Align::Center),
            11 => set_widths_at(&state, state.selection().main().head(), &(1..=before.columns).map(|c| c as f64).collect::<Vec<_>>()),
            12 => next_cell(&state),
            _ => previous_cell(&state),
        };
        let Some(spec) = spec else { return Ok(()) };
        let tr = state.update(spec);
        let next = tr.state();
        // The parse stays exact (I9) and the table stays a table.
        let full = Syntax::parse(next.doc());
        let shape = |s: &Syntax| s.blocks().map(|(st, b)| (st, b.len(), b.data().clone())).collect::<Vec<_>>();
        prop_assert_eq!(shape(next.syntax()), shape(&full));
        let first = full.blocks().next().unwrap().1.kind();
        prop_assert!(matches!(first, BlockKind::Table | BlockKind::Quote), "{:?} in {:?}", first, next.doc().to_string());
        let header_start = crate::commands::content_start(&next, &next.doc().line(0));
        let after = Table::at(&next, header_start);
        prop_assert!(after.is_some(), "no table in {:?}", next.doc().to_string());
        let after = after.unwrap();
        let expected_columns = match op {
            5 | 6 => before.columns + 1,
            7 if before.columns > 1 => before.columns - 1,
            _ => before.columns,
        };
        prop_assert_eq!(after.columns, expected_columns, "{:?}", next.doc().to_string());
        // What follows the table is untouched.
        prop_assert!(next.doc().to_string().ends_with("\n\nafter\n"));
        // Column operations don't add or remove lines; row operations change one line's worth.
        let lines = |t: &Text| t.line_count();
        let delta = lines(next.doc()) as isize - lines(state.doc()) as isize;
        match op {
            0 | 1 => prop_assert_eq!(delta, 1),
            2 => prop_assert!(delta == -1 || delta == 0),
            12 => prop_assert!(delta == 0 || delta == 1),
            _ => prop_assert_eq!(delta, 0),
        }
    }

    /// Inverses: a row inserted and deleted, a column inserted and deleted, a move and its reverse, give the
    /// bytes back.
    #[test]
    fn inverse_operations_restore_the_bytes((doc, caret) in table_doc(), which in 0usize..3) {
        let state = caret_state(&doc, caret);
        let Some(table) = Table::at(&state, state.selection().main().head()) else { return Ok(()) };
        let (row, _) = table.cell_at(state.selection().main().head()).unwrap();
        let (first, second): (crate::commands::Command, crate::commands::Command) = match which {
            0 => (insert_row_below, delete_row),
            1 => (|s| insert_column(s, true), delete_column),
            _ => (|s| move_row(s, false), |s| move_row(s, true)),
        };
        if which == 0 && row < 2 {
            return Ok(());
        }
        let Some(spec) = first(&state) else { return Ok(()) };
        let mid = state.update(spec).state();
        let Some(spec) = second(&mid) else { return Ok(()) };
        let back = mid.update(spec).state();
        if which == 1 && table.rows.iter().any(|r| r.cells.len() != table.columns) {
            return Ok(());
        }
        prop_assert_eq!(back.doc().to_string(), doc);
    }
}
