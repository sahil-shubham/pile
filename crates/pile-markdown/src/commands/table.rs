//! Tables (D17): a model read from the source on demand, and operations that are minimal edits to it
//! (`research/editor-core/e2/tables.md`). Rows nobody touched are never re-padded; new rows and cells copy their
//! neighbours' style; a literal `|` typed into a cell is always written `\|` (GFM splits cells at any unescaped
//! pipe, in code spans too).

use std::ops::Range;

use unicode_width::UnicodeWidthStr;

use crate::change::{Assoc, ChangeSet, Edit};
use crate::commands::{content_start, line_break_at};
use crate::selection::Selection;
use crate::state::EditorState;
use crate::syntax::NodeKind;
use crate::text::{Line, Text};
use crate::transaction::{Changes, HistoryPolicy, Input, Isolate, TransactionSpec, UserEvent};

/// A column's alignment, from its delimiter cell's colons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

/// One cell: its segment between pipes (padding included) and its content (the segment trimmed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub seg: Range<usize>,
    pub content: Range<usize>,
}

/// One row, all positions in the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: Line,
    /// Where the row's text starts, after a container prefix (`> `).
    pub start: usize,
    /// A leading separator pipe.
    pub lead: Option<usize>,
    /// A trailing separator pipe (only whitespace after it).
    pub trail: Option<usize>,
    /// Every cell, excess ones included.
    pub cells: Vec<Cell>,
}

/// A table: header, delimiter row, body rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub rows: Vec<Row>,
    pub columns: usize,
    pub aligns: Vec<Align>,
    /// The `-` count of each delimiter cell.
    pub runs: Vec<usize>,
}

/// Splits a row's text into cells as pulldown does: at every `|` not preceded by `\`; empty segments before the
/// first and after the last pipe aren't cells.
fn split_row(doc: &Text, line: Line, start: usize) -> Option<Row> {
    let text = doc.slice_to_string(start..line.to);
    let bytes = text.as_bytes();
    let pipes: Vec<usize> = (0..bytes.len()).filter(|&i| bytes[i] == b'|' && (i == 0 || bytes[i - 1] != b'\\')).collect();
    let mut bounds = vec![0];
    bounds.extend(pipes.iter().flat_map(|&p| [p, p + 1]));
    bounds.push(bytes.len());
    let mut segs: Vec<Range<usize>> = bounds.chunks(2).map(|c| c[0]..c[1]).collect();
    let blank = |r: &Range<usize>| text[r.clone()].trim().is_empty();
    let mut lead = None;
    let mut trail = None;
    if !pipes.is_empty() && segs.first().is_some_and(blank) {
        segs.remove(0);
        lead = Some(start + pipes[0]);
    }
    if !pipes.is_empty() && segs.last().is_some_and(blank) {
        segs.pop();
        trail = pipes.last().map(|&p| start + p);
    }
    if segs.is_empty() {
        return None;
    }
    let cells = segs
        .into_iter()
        .map(|r| {
            let s = &text[r.clone()];
            let lead_ws = s.len() - s.trim_start_matches([' ', '\t']).len();
            let trimmed = s.trim_matches([' ', '\t']);
            let content = if trimmed.is_empty() {
                let at = start + r.start + (r.len()).min(1);
                at..at
            } else {
                start + r.start + lead_ws..start + r.start + lead_ws + trimmed.len()
            };
            Cell { seg: start + r.start..start + r.end, content }
        })
        .collect();
    Some(Row { line, start, lead, trail, cells })
}

impl Table {
    /// The table holding `pos`, if any.
    pub fn at(state: &EditorState, pos: usize) -> Option<Table> {
        let doc = state.doc();
        let (_, block_start, block) = state.syntax().block_at(pos)?;
        let at = pos - block_start;
        // The table's first line counts from its start: a caret in the indentation before the header is in it.
        let table = block.nodes().iter().find(|n| {
            n.kind == NodeKind::Table && doc.line_at(block_start + n.range.start).from - block_start <= at && at <= n.range.end
        })?;
        let head = block.nodes().iter().find(|n| n.kind == NodeKind::TableHead && n.range.start >= table.range.start)?;
        let header_line = doc.line_at(block_start + head.range.start);
        let mut lines = vec![header_line, doc.line(header_line.number + 1)];
        for n in block.nodes().iter().filter(|n| n.kind == NodeKind::TableRow && n.range.start >= table.range.start && n.range.end <= table.range.end) {
            lines.push(doc.line_at(block_start + n.range.start));
        }
        let rows: Vec<Row> = lines.into_iter().filter_map(|line| split_row(doc, line, content_start(state, &line))).collect();
        let columns = rows.first()?.cells.len().max(1);
        let delimiter = rows.get(1)?;
        let (aligns, runs) = delimiter
            .cells
            .iter()
            .map(|c| {
                let s = doc.slice_to_string(c.content.clone());
                let align = match (s.starts_with(':'), s.ends_with(':') && s.len() > 1) {
                    (true, true) => Align::Center,
                    (true, false) => Align::Left,
                    (false, true) => Align::Right,
                    (false, false) => Align::None,
                };
                (align, s.matches('-').count())
            })
            .unzip();
        Some(Table { rows, columns, aligns, runs })
    }

    /// The row and column of the cell holding `pos` (its segment, or a pipe's position counts for the cell
    /// after it).
    pub fn cell_at(&self, pos: usize) -> Option<(usize, usize)> {
        let row = self.rows.iter().position(|r| r.line.from <= pos && pos <= r.line.to)?;
        let cells = &self.rows[row].cells;
        let column = cells.iter().position(|c| c.seg.start <= pos && pos <= c.seg.end).unwrap_or_else(|| {
            cells.iter().rposition(|c| c.seg.end <= pos).map_or(0, |i| (i + 1).min(cells.len() - 1))
        });
        Some((row, column))
    }
}

/// Whether a row is written with spaces around its cells' text.
fn padded(doc: &Text, row: &Row) -> bool {
    let non_empty: Vec<&Cell> = row.cells.iter().filter(|c| !c.content.is_empty()).collect();
    if non_empty.is_empty() {
        // An empty row (`|   |   |`) is padded when its cells hold spaces.
        return row.cells.iter().any(|c| !c.seg.is_empty());
    }
    non_empty.iter().all(|c| c.content.start > c.seg.start && c.content.end < c.seg.end && doc.byte(c.seg.start) == b' ')
}

/// An empty segment for column `column` in the style of `neighbour`: as wide as its cell there when padded,
/// nothing when compact.
fn empty_seg(doc: &Text, neighbour: &Row, column: usize) -> String {
    if !padded(doc, neighbour) {
        return String::new();
    }
    let width = neighbour.cells.get(column).map_or(3, |c| doc.slice_to_string(c.seg.clone()).width());
    " ".repeat(width.max(2))
}

/// A whole empty row like `neighbour`, with `columns` cells. It has both outer pipes whatever the neighbour's
/// style: a blank segment before the first pipe or after the last isn't a cell, so `|` alone or `a|` empty
/// would end the table.
fn empty_row(doc: &Text, neighbour: &Row, columns: usize) -> String {
    let mut out = String::from("|");
    for column in 0..columns {
        out.push_str(&empty_seg(doc, neighbour, column));
        out.push('|');
    }
    out
}

fn table_spec(edits: Vec<Edit>, doc: &Text, select: impl FnOnce(&ChangeSet) -> Selection, name: &'static str) -> Option<TransactionSpec> {
    let changes = ChangeSet::of(edits, doc.len());
    let selection = select(&changes);
    Some(
        TransactionSpec { changes: Changes::Set(changes), ..TransactionSpec::default() }
            .with_selection(selection)
            .with_user_event(UserEvent::Structure(name))
            .with_history(HistoryPolicy::Isolate(Isolate::Full))
            .scrolled(),
    )
}

/// The caret's table and cell, when the caret is in a table and alone.
fn here(state: &EditorState) -> Option<(Table, usize, usize)> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    let pos = state.selection().main().head();
    let table = Table::at(state, pos)?;
    let (row, column) = table.cell_at(pos)?;
    // Cells past the header's count aren't the table's (GFM drops them): the caret there is in the last column.
    let column = column.min(table.columns - 1);
    Some((table, row, column))
}

/// The selection of a cell after a change: its content, or a caret at its content start when empty.
fn select_cell(content: Range<usize>) -> Selection {
    if content.is_empty() { Selection::cursor(content.start) } else { Selection::range(content.start, content.end) }
}

// --- Rows. ---

/// ⌘Enter: an empty row below the caret's row (below the delimiter for the header), the caret in its first cell.
pub fn insert_row_below(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, _) = here(state)?;
    insert_row(state, &table, row.max(1), true)
}

/// An empty row above the caret's row (the first body row's place for the header and delimiter).
pub fn insert_row_above(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, _) = here(state)?;
    if row < 2 {
        return insert_row(state, &table, 1, true);
    }
    insert_row(state, &table, row, false)
}

fn insert_row(state: &EditorState, table: &Table, at: usize, below: bool) -> Option<TransactionSpec> {
    let doc = state.doc();
    let anchor = &table.rows[at];
    let neighbour = table.rows.get(2).filter(|_| at < 2).or_else(|| table.rows.get(at.max(2))).unwrap_or(&table.rows[0]);
    let text = empty_row(doc, neighbour, table.columns);
    let prefix = doc.slice_to_string(anchor.line.from..anchor.start);
    let lb = line_break_at(doc, anchor.line.from);
    let (edit, row_start) = if below {
        let insert = format!("{lb}{prefix}{text}");
        (Edit::insert(anchor.line.to, insert.as_str()), anchor.line.to + lb.len() + prefix.len())
    } else {
        let insert = format!("{prefix}{text}{lb}");
        (Edit::insert(anchor.line.from, insert.as_str()), anchor.line.from + prefix.len())
    };
    // The caret goes in the new row's first cell.
    let first = row_start + 1;
    let first_seg = empty_seg(doc, neighbour, 0);
    let caret = first + first_seg.len().min(1);
    table_spec(vec![edit], doc, |_| Selection::cursor(caret), "insert row")
}

/// ⇧⌘⌫: deletes the caret's body row (the header's cells are emptied instead; the delimiter row stays). The
/// caret goes to the same column in the next row, else the previous one.
pub fn delete_row(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let doc = state.doc();
    match row {
        0 => {
            // A header of empty cells is a table only with an outer pipe.
            if table.rows[0].lead.is_none() && table.rows[0].trail.is_none() {
                return None;
            }
            let edits: Vec<Edit> = table.rows[0].cells.iter().filter(|c| !c.content.is_empty()).map(|c| Edit::delete(c.content.clone())).collect();
            if edits.is_empty() {
                return None;
            }
            let at = table.rows[0].cells[column].content.start;
            table_spec(edits, doc, |changes| Selection::cursor(changes.desc().map_pos(at, Assoc::Before)), "delete row")
        }
        1 => None,
        _ => {
            let r = &table.rows[row];
            let range = if r.line.next > r.line.to { r.line.from..r.line.next } else { table.rows[row - 1].line.to..r.line.to };
            let survivor = table.rows.get(row + 1).unwrap_or(&table.rows[if row > 2 { row - 1 } else { 0 }]);
            let target = survivor.cells.get(column).or(survivor.cells.last()).map(|c| c.content.clone()).unwrap_or(survivor.start..survivor.start);
            table_spec(vec![Edit::delete(range)], doc, |changes| {
                let d = changes.desc();
                select_cell(d.map_pos(target.start, Assoc::After)..d.map_pos(target.end, Assoc::Before).max(d.map_pos(target.start, Assoc::After)))
            }, "delete row")
        }
    }
}

/// ⌥↑/⌥↓: swaps the caret's body row with the one above or below; the header and delimiter don't move.
pub fn move_row(state: &EditorState, up: bool) -> Option<TransactionSpec> {
    let (table, row, _) = here(state)?;
    let doc = state.doc();
    let other = if up { row.checked_sub(1)? } else { row + 1 };
    if row < 2 || other < 2 || other >= table.rows.len() {
        return None;
    }
    let (a, b) = (&table.rows[row], &table.rows[other]);
    let a_text = doc.slice_to_string(a.start..a.line.to);
    let b_text = doc.slice_to_string(b.start..b.line.to);
    let pos = state.selection().main().head();
    let offset = pos - a.start;
    let edits = vec![Edit::replace(a.start..a.line.to, b_text.as_str()), Edit::replace(b.start..b.line.to, a_text.as_str())];
    table_spec(edits, doc, |changes| {
        let start = changes.desc().map_pos(b.start, Assoc::After);
        Selection::cursor(start + offset)
    }, "move row")
}

// --- Columns. ---

/// Inserts an empty column after (or before) the caret's, in every row long enough to have that cell; the caret
/// goes into the new cell.
pub fn insert_column(state: &EditorState, after: bool) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let doc = state.doc();
    let k = if after { column + 1 } else { column };
    let equal = table.runs.windows(2).all(|w| w[0] == w[1]);
    let run = if equal { table.runs.first().copied().unwrap_or(3) } else { ((table.runs.iter().sum::<usize>() as f64 / table.runs.len().max(1) as f64).round() as usize).max(3) };
    let mut edits = Vec::new();
    let mut caret_at: Option<(usize, usize)> = None;
    for (r, line) in table.rows.iter().enumerate() {
        if line.cells.len() < k {
            continue;
        }
        let seg = if r == 1 {
            let neighbour = &line.cells[k.min(line.cells.len() - 1)];
            let s = doc.slice_to_string(neighbour.seg.clone());
            let lead = s.len() - s.trim_start().len();
            let trail = s.len() - s.trim_end().len();
            format!("{}{}{}", " ".repeat(lead), "-".repeat(run), " ".repeat(trail))
        } else {
            let neighbour_row = if r == 0 { table.rows.get(2).unwrap_or(line) } else { line };
            empty_seg(doc, if padded(doc, line) || padded(doc, neighbour_row) { line } else { neighbour_row }, k.min(line.cells.len().saturating_sub(1)))
        };
        let (at, insert, pipe_first) = if k == 0 && line.lead.is_none() && !line.cells.is_empty() && seg.trim().is_empty() {
            // An empty first cell needs a pipe before it, or it isn't a cell.
            (line.cells[0].seg.start, format!("|{seg}|"), true)
        } else if k < line.cells.len() {
            (line.cells[k].seg.start, format!("{seg}|"), false)
        } else if let Some(trail) = line.trail {
            (trail + 1, format!("{seg}|"), false)
        } else if seg.trim().is_empty() {
            // An empty last cell needs a pipe after it, or it isn't a cell.
            (line.line.to, format!("|{seg}|"), true)
        } else {
            (line.line.to, format!("|{seg}"), true)
        };
        if r == row {
            // In the new cell: past a leading pipe, and one space in when padded.
            caret_at = Some((at, usize::from(pipe_first) + seg.len().min(1)));
        }
        edits.push(Edit::insert(at, insert.as_str()));
    }
    if edits.is_empty() {
        return None;
    }
    let (at, offset) = caret_at.unwrap_or((table.rows[row].start, 0));
    table_spec(edits, doc, |changes| Selection::cursor(changes.desc().map_pos(at, Assoc::Before) + offset), "insert column")
}

/// Deletes the caret's column from every row that has it. The last column can't go (clear it instead).
pub fn delete_column(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    if table.columns <= 1 {
        return None;
    }
    let doc = state.doc();
    let mut edits = Vec::new();
    for r in &table.rows {
        let Some(cell) = r.cells.get(column) else { continue };
        // One column left in a row without outer pipes would leave it without any: the header and delimiter
        // rows wouldn't be a table any more.
        let needs_pipe = table.columns == 2 && r.lead.is_none() && r.trail.is_none();
        let range = if column == 0 && r.lead.is_none() {
            // The segment and the pipe after it.
            cell.seg.start..(cell.seg.end + 1).min(r.line.to)
        } else if column + 1 == r.cells.len() && r.lead.is_none() && let Some(trail) = r.trail {
            // The last cell of a row without a leading pipe: its trailing pipe goes too (pipeless rows have one
            // only to hold an empty last cell).
            cell.seg.start - 1..trail + 1
        } else {
            cell.seg.start - 1..cell.seg.end
        };
        if needs_pipe && column == 0 {
            edits.push(Edit::replace(range, "|"));
        } else {
            edits.push(Edit::delete(range));
            if needs_pipe {
                edits.push(Edit::insert(r.start, "|"));
            }
        }
    }
    let target_column = if column + 1 < table.columns { column + 1 } else { column - 1 };
    let target = table.rows[row].cells.get(target_column).map(|c| c.content.clone()).unwrap_or(table.rows[row].start..table.rows[row].start);
    table_spec(edits, doc, |changes| {
        let d = changes.desc();
        let from = d.map_pos(target.start, Assoc::After);
        select_cell(from..d.map_pos(target.end, Assoc::Before).max(from))
    }, "delete column")
}

/// Swaps the caret's column with the one left or right of it, in every row that has both cells.
pub fn move_column(state: &EditorState, right: bool) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let doc = state.doc();
    let other = if right { column + 1 } else { column.checked_sub(1)? };
    if other >= table.columns {
        return None;
    }
    let mut edits = Vec::new();
    for r in &table.rows {
        let (Some(a), Some(b)) = (r.cells.get(column), r.cells.get(other)) else { continue };
        edits.push(Edit::replace(a.seg.clone(), doc.slice_to_string(b.seg.clone()).as_str()));
        edits.push(Edit::replace(b.seg.clone(), doc.slice_to_string(a.seg.clone()).as_str()));
    }
    let pos = state.selection().main().head();
    // A short row (fewer cells than the header) keeps its caret where it is.
    let (Some(cell), Some(dest)) = (table.rows[row].cells.get(column), table.rows[row].cells.get(other)) else {
        return table_spec(edits, doc, |changes| Selection::cursor(changes.desc().map_pos(pos, Assoc::After)), "move column");
    };
    let offset = pos.saturating_sub(cell.seg.start).min(cell.seg.len());
    let dest = dest.seg.clone();
    let moved_len = cell.seg.len();
    table_spec(edits, doc, |changes| {
        let d = changes.desc();
        let start = if right { d.map_pos(dest.end, Assoc::Before) - moved_len } else { d.map_pos(dest.start, Assoc::After) };
        Selection::cursor(start + offset)
    }, "move column")
}

/// Sets the caret's column's alignment in the delimiter row: a colon takes the place of a padding space on its
/// side, or is inserted when there's none; a colon removed gives its space back in a padded table.
pub fn align_column(state: &EditorState, align: Align) -> Option<TransactionSpec> {
    let (table, _, column) = here(state)?;
    let doc = state.doc();
    if table.aligns.get(column) == Some(&align) {
        return None;
    }
    let cell = table.rows[1].cells.get(column)?;
    let seg = doc.slice_to_string(cell.seg.clone());
    let core = doc.slice_to_string(cell.content.clone());
    let (left, right) = match align {
        Align::None => (false, false),
        Align::Left => (true, false),
        Align::Right => (false, true),
        Align::Center => (true, true),
    };
    let had_left = core.starts_with(':');
    let had_right = core.ends_with(':') && core.len() > 1;
    let lead = seg.len() - seg.trim_start().len();
    let trail = seg.len() - seg.trim_end().len();
    let padded_table = table.rows.iter().any(|r| padded(doc, r));
    // Left side: colon into the last lead space, or inserted; removed colon gives a space back when padded.
    let (lead_after, left_text) = match (left, had_left) {
        (true, true) => (lead, ":"),
        (true, false) if lead > 0 => (lead - 1, ":"),
        (true, false) => (0, ":"),
        (false, true) if padded_table => (lead + 1, ""),
        (false, _) => (lead, ""),
    };
    let (trail_after, right_text) = match (right, had_right) {
        (true, true) => (trail, ":"),
        (true, false) if trail > 0 => (trail - 1, ":"),
        (true, false) => (0, ":"),
        (false, true) if padded_table => (trail + 1, ""),
        (false, _) => (trail, ""),
    };
    // Each side is edited on its own, and only where it differs: the dashes never change.
    let left_old = cell.seg.start..cell.content.start + usize::from(had_left);
    let right_old = cell.content.end - usize::from(had_right)..cell.seg.end;
    let edits: Vec<Edit> = [
        (left_old, format!("{}{left_text}", " ".repeat(lead_after))),
        (right_old, format!("{right_text}{}", " ".repeat(trail_after))),
    ]
    .into_iter()
    .filter_map(|(range, new)| minimal_replace(doc, range, &new))
    .collect();
    let pos = state.selection().main().head();
    table_spec(edits, doc, |changes| Selection::cursor(changes.desc().map_pos(pos, Assoc::Before)), "align column")
}

/// Replacing `range` with `new`, trimmed to the bytes that differ; `None` when nothing does. ASCII only.
fn minimal_replace(doc: &Text, range: Range<usize>, new: &str) -> Option<Edit> {
    let old = doc.slice_to_string(range.clone());
    let (o, n) = (old.as_bytes(), new.as_bytes());
    let prefix = o.iter().zip(n).take_while(|(a, b)| a == b).count();
    let suffix = o[prefix..].iter().rev().zip(n[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    if prefix == o.len() && prefix == n.len() {
        return None;
    }
    Some(Edit::replace(range.start + prefix..range.end - suffix, &new[prefix..n.len() - suffix]))
}

/// Sets column widths as dash counts in the delimiter row, in proportion to `fractions` (each run at least 3);
/// only the dash runs that change are rewritten.
pub fn set_widths(state: &EditorState, fractions: &[f64]) -> Option<TransactionSpec> {
    let (table, _, _) = here(state)?;
    if fractions.len() != table.columns || fractions.iter().any(|f| !f.is_finite() || *f <= 0.0) {
        return None;
    }
    let sum: f64 = fractions.iter().sum();
    let fracs: Vec<f64> = fractions.iter().map(|f| f / sum).collect();
    let min = fracs.iter().copied().fold(f64::MAX, f64::min);
    let total = (table.runs.iter().sum::<usize>()).max((3.0 / min).ceil() as usize).min(120.max(3 * table.columns));
    // Largest remainder.
    let exact: Vec<f64> = fracs.iter().map(|f| f * total as f64).collect();
    let mut runs: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut left = total - runs.iter().sum::<usize>();
    let mut order: Vec<usize> = (0..runs.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    for &i in &order {
        if left == 0 {
            break;
        }
        runs[i] += 1;
        left -= 1;
    }
    for i in 0..runs.len() {
        while runs[i] < 3 {
            let largest = (0..runs.len()).max_by_key(|&j| runs[j]).unwrap_or(i);
            runs[i] += 1;
            if largest != i && runs[largest] > 3 {
                runs[largest] -= 1;
            }
        }
    }
    write_runs(state, &table, &runs)
}

/// Sets every column's dash run to the same length again, so columns size to their content.
pub fn reset_widths(state: &EditorState) -> Option<TransactionSpec> {
    let (table, _, _) = here(state)?;
    let mean = ((table.runs.iter().sum::<usize>() as f64 / table.runs.len().max(1) as f64).round() as usize).max(3);
    write_runs(state, &table, &vec![mean; table.columns])
}

fn write_runs(state: &EditorState, table: &Table, runs: &[usize]) -> Option<TransactionSpec> {
    let doc = state.doc();
    let edits: Vec<Edit> = table.rows[1]
        .cells
        .iter()
        .zip(runs)
        .filter_map(|(cell, &run)| {
            let core = doc.slice_to_string(cell.content.clone());
            let first = core.find('-')?;
            let count = core.matches('-').count();
            (count != run).then(|| Edit::replace(cell.content.start + first..cell.content.start + first + count, "-".repeat(run).as_str()))
        })
        .collect();
    if edits.is_empty() {
        return None;
    }
    let pos = state.selection().main().head();
    table_spec(edits, doc, |changes| Selection::cursor(changes.desc().map_pos(pos, Assoc::Before)), "column widths")
}

// --- Keys in a table. ---

/// The selection for row `r`, column `c` of `table`, materialising the cell if the row is short.
fn go_to(state: &EditorState, table: &Table, r: usize, c: usize) -> Option<TransactionSpec> {
    let doc = state.doc();
    let row = &table.rows[r];
    if let Some(cell) = row.cells.get(c) {
        let content = cell.content.clone();
        return Some(TransactionSpec::select(select_cell(content)).with_user_event(UserEvent::Select(crate::transaction::Select::Keyboard)).scrolled());
    }
    // A short row: its missing cells are written, in its own style.
    let mut insert = String::new();
    if row.trail.is_none() {
        insert.push('|');
    }
    for k in row.cells.len()..=c {
        insert.push_str(&empty_seg(doc, row, k.min(row.cells.len().saturating_sub(1))));
        insert.push('|');
    }
    let seg_len = empty_seg(doc, row, c.min(row.cells.len().saturating_sub(1))).len();
    let caret = row.line.to + insert.len() - 1 - seg_len + seg_len.min(1);
    table_spec(vec![Edit::insert(row.line.to, insert.as_str())], doc, |_| Selection::cursor(caret), "next cell")
}

/// Tab in a table: the next cell, row by row past the delimiter, its text selected; from the last cell, a new
/// row. `None` outside a table.
pub fn next_cell(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let (r, c) = if column + 1 < table.columns {
        (row, column + 1)
    } else if row + 1 < table.rows.len() {
        (if row == 0 { 2 } else { row + 1 }, 0)
    } else {
        return insert_row(state, &table, row, true);
    };
    if r >= table.rows.len() {
        return insert_row(state, &table, row.max(1), true);
    }
    go_to(state, &table, r, c)
}

/// Shift-Tab in a table: the previous cell; nothing from the header's first cell.
pub fn previous_cell(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let (r, c) = if column > 0 {
        (row, column - 1)
    } else if row > 2 {
        (row - 1, table.columns - 1)
    } else if row == 2 {
        (0, table.columns - 1)
    } else {
        return Some(TransactionSpec::default());
    };
    go_to(state, &table, r, c)
}

/// Enter in a table: the same column one row down; on the last row, out of the table (a paragraph after it).
pub fn enter_in_table(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let doc = state.doc();
    let below = if row == 0 { 2 } else { row + 1 };
    if below < table.rows.len() {
        return go_to(state, &table, below, column);
    }
    // Out: a blank line and an empty paragraph after the table, unless a blank line is already there.
    let last = &table.rows[row];
    let lb = line_break_at(doc, last.line.from);
    let next_blank = last.line.number + 1 < doc.line_count() && doc.line(last.line.number + 1).to == doc.line(last.line.number + 1).from;
    if next_blank {
        let after = doc.line(last.line.number + 1);
        if after.number + 1 < doc.line_count() {
            let target = doc.line(after.number + 1).from;
            return Some(TransactionSpec::select(Selection::cursor(target)).scrolled());
        }
        return table_spec(vec![Edit::insert(after.to, lb)], doc, |_| Selection::cursor(after.to + lb.len()), "leave table");
    }
    let insert = format!("{lb}{lb}");
    table_spec(vec![Edit::insert(last.line.to, insert.as_str())], doc, |_| Selection::cursor(last.line.to + insert.len()), "leave table")
}

/// Backspace at a cell's text start: to the previous cell's text end, never deleting a pipe. `None` elsewhere.
pub fn backspace_in_cell(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let pos = state.selection().main().head();
    let cell = table.rows[row].cells.get(column)?;
    if !state.selection().main().is_empty() || pos > cell.content.start {
        return None;
    }
    let target = if column > 0 {
        table.rows[row].cells[column - 1].content.end
    } else if row > 2 {
        table.rows[row - 1].cells.last()?.content.end
    } else if row == 2 {
        table.rows[0].cells.last()?.content.end
    } else {
        pos
    };
    Some(TransactionSpec::select(Selection::cursor(target)).scrolled())
}

/// Delete at the end of the last cell does nothing (it would pull what follows into the table).
pub fn delete_at_table_end(state: &EditorState) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let pos = state.selection().main().head();
    let last_row = row + 1 == table.rows.len();
    let cell = table.rows[row].cells.get(column)?;
    (state.selection().main().is_empty() && last_row && column + 1 == table.columns && pos >= cell.content.end).then(TransactionSpec::default)
}

/// Typing or pasting `text` into a cell (`e2/tables.md` §6): a `|` is written `\|` unless the backslash run
/// before it is odd (it completes a `\|`; after an even run pulldown and Lezer disagree, so it is escaped); a line
/// break (CRLF, CR or LF) becomes one space; a `\` ending the text right before a separator pipe gets a space
/// after it (the caret before it), so the separator stays one. A selection across cells clears the cell text it covers, keeping every
/// pipe and the delimiter row, and the text goes where the cleared text starts. `None` outside a cell, or for a
/// selection reaching outside the table.
pub fn type_in_cell(state: &EditorState, text: &str) -> Option<TransactionSpec> {
    let (table, _, _) = here(state)?;
    let doc = state.doc();
    let sel = state.selection().main();
    let (from, to) = (sel.from(), sel.to());
    if from < table.rows.first()?.line.from || to > table.rows.last()?.line.to {
        return None;
    }
    let one_cell = table.rows.iter().flat_map(|r| &r.cells).any(|c| c.seg.start <= from && to <= c.seg.end);
    let cleared: Vec<Range<usize>> = if one_cell {
        std::iter::once(from..to).collect()
    } else {
        table
            .rows
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != 1)
            .flat_map(|(_, r)| r.cells.iter().map(|c| from.max(c.content.start)..to.min(c.content.end)))
            .filter(|r| r.start < r.end)
            .collect()
    };
    let target = cleared.first().cloned()?;
    let mut run = doc.slice_to_string(doc.line_at(target.start).from..target.start).bytes().rev().take_while(|&b| b == b'\\').count();
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '|' if run % 2 == 0 => out.push_str("\\|"),
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push(' ');
            }
            c => out.push(c),
        }
        run = if c == '\\' { run + 1 } else { 0 };
    }
    let guard = run % 2 == 1 && target.end < doc.len() && doc.byte(target.end) == b'|';
    if guard {
        out.push(' ');
    }
    // The caret stays before the guard space.
    let caret = target.start + out.len() - usize::from(guard);
    let mut edits = vec![Edit::replace(target, out.as_str())];
    edits.extend(cleared[1..].iter().map(|r| Edit::delete(r.clone())));
    let spec = TransactionSpec::edits(edits).with_selection(Selection::cursor(caret));
    Some(spec.with_user_event(UserEvent::Input(Input::Type)))
}

#[cfg(test)]
mod tests;
