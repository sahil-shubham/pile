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
fn widths_are_dash_runs() {
    run("| a‸ | b | c |\n| --- | --- | --- |", |s| set_widths(s, &[0.25, 0.25, 0.5]), "| a‸ | b | c |\n| --- | --- | ------ |");
    run("| a‸ | b |\n| --- | ------ |", reset_widths, "| a‸ | b |\n| ----- | ----- |");
    run("| a‸ | b |\n| --- | --- |", |s| set_widths(s, &[0.5, 0.5]), "| a‸ | b |\n| --- | --- |");
    run("|a‸|b|\n|:-|-:|", |s| set_widths(s, &[0.9, 0.1]), "|a‸|b|\n|:---------------------------|---:|");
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
            11 => set_widths(&state, &vec![1.0; before.columns]),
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
