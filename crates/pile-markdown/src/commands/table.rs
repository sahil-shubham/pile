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

/// A row split into cells, positions relative to the text it was split from: the row's text after its container
/// prefix (`> `). [`Table`]'s rows are this, moved to document positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowSplit {
    /// A leading separator pipe.
    pub lead: Option<usize>,
    /// A trailing separator pipe (only whitespace after it).
    pub trail: Option<usize>,
    /// Every cell, excess ones included.
    pub cells: Vec<Cell>,
}

/// Splits a row's text into cells as pulldown does: at every `|` not preceded by `\`; empty segments before the
/// first and after the last pipe aren't cells. An empty cell's content is the empty range one byte into its
/// segment (after the padding space), or at the segment's start when it has none. `None` without any cell.
pub fn split_cells(text: &str) -> Option<RowSplit> {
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
        lead = Some(pipes[0]);
    }
    if !pipes.is_empty() && segs.last().is_some_and(blank) {
        segs.pop();
        trail = pipes.last().copied();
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
                let at = r.start + r.len().min(1);
                at..at
            } else {
                r.start + lead_ws..r.start + lead_ws + trimmed.len()
            };
            Cell { seg: r, content }
        })
        .collect();
    Some(RowSplit { lead, trail, cells })
}

/// A delimiter cell's alignment and `-` count, from its content (`:--:`).
fn delimiter_cell(content: &str) -> (Align, usize) {
    let align = match (content.starts_with(':'), content.ends_with(':') && content.len() > 1) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    };
    (align, content.matches('-').count())
}

/// Each column's alignment and `-` count, from a delimiter row's text after its container prefix.
pub fn delimiter_info(text: &str) -> (Vec<Align>, Vec<usize>) {
    split_cells(text).map_or_else(Default::default, |split| split.cells.iter().map(|c| delimiter_cell(&text[c.content.clone()])).unzip())
}

/// [`split_cells`] for document line `line`, its text starting at `start`.
fn split_row(doc: &Text, line: Line, start: usize) -> Option<Row> {
    let split = split_cells(&doc.slice_to_string(start..line.to))?;
    let at = |r: Range<usize>| start + r.start..start + r.end;
    let cells = split.cells.into_iter().map(|c| Cell { seg: at(c.seg), content: at(c.content) }).collect();
    Some(Row { line, start, lead: split.lead.map(|p| start + p), trail: split.trail.map(|p| start + p), cells })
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
        let (aligns, runs) = delimiter.cells.iter().map(|c| delimiter_cell(&doc.slice_to_string(c.content.clone()))).unzip();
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

// --- The page (D17, `research/editor-core/e6/tables.md` §0.3, §4.2): pipes and padding don't show. ---

/// The caret stops of `line` when it is a table row on the page: the text of each of its cells, in order, up to
/// the header's count (excess cells don't show). `None` in source, off a table, and on the delimiter row (which
/// doesn't show either).
pub(crate) fn page_cells(state: &EditorState, line: &Line) -> Option<Vec<Range<usize>>> {
    if state.config().shows_source() {
        return None;
    }
    let doc = state.doc();
    let (_, block_start, block) = state.syntax().block_at(line.from)?;
    let nodes = block.nodes();
    let table = nodes.iter().find(|n| {
        n.kind == NodeKind::Table && doc.line_at(block_start + n.range.start).number <= line.number && line.from <= block_start + n.range.end
    })?;
    let inside = |n: &&crate::syntax::Node| n.range.start >= table.range.start && n.range.end <= table.range.end;
    let head = nodes.iter().filter(inside).find(|n| n.kind == NodeKind::TableHead)?;
    let header = doc.line_at(block_start + head.range.start);
    let is_row = header.number == line.number
        || nodes.iter().filter(inside).any(|n| n.kind == NodeKind::TableRow && doc.line_at(block_start + n.range.start).number == line.number);
    if !is_row {
        return None;
    }
    let columns = split_row(doc, header, content_start(state, &header))?.cells.len();
    let row = split_row(doc, *line, content_start(state, line))?;
    Some(row.cells.into_iter().take(columns.max(1)).map(|c| c.content).collect())
}

/// On the page, whether `pos` is in a table row, and then the text of the cell holding it (`None` in the hidden
/// bytes between cells).
pub(crate) fn page_cell(state: &EditorState, pos: usize) -> Option<Option<Range<usize>>> {
    let cells = page_cells(state, &state.doc().line_at(pos))?;
    Some(cells.into_iter().find(|c| c.start <= pos && pos <= c.end))
}

/// The edits that delete `from..to` on the page when it reaches into a table and doesn't take all of it
/// (`e6/tables.md` §0.3), sorted: the text of the cells it covers goes, never a pipe, a cell's padding or the
/// delimiter row (as [`type_in_cell`] clears them), and a row written without outer pipes gets the one it needs
/// to keep an emptied first or last cell ([`outer_pipes`]). Outside such a table the range's bytes go as usual,
/// except that text is never joined onto a table's first or last row: the lines between the table and the text
/// next to it stay. `None` when no table is partly covered (nothing to keep: a plain deletion), or in source.
pub(crate) fn clear_range(state: &EditorState, from: usize, to: usize) -> Option<Vec<Edit>> {
    if state.config().shows_source() || from >= to {
        return None;
    }
    let doc = state.doc();
    let end = |t: &Table| t.rows.last().map_or(0, |r| r.line.to);
    let partial = |t: &Table| from > t.rows[0].start || to < end(t);
    let first = Table::at(state, from).filter(partial);
    let last = Table::at(state, to).filter(|t| partial(t) && first.as_ref().is_none_or(|f| f.rows[0].line.from != t.rows[0].line.from));
    if first.is_none() && last.is_none() {
        return None;
    }
    let has_text = |line: &Line| content_start(state, line) < line.to;
    let mut out = Vec::new();
    let mut plain = from..to;
    for (t, is_first) in first.iter().map(|t| (t, true)).chain(last.iter().map(|t| (t, false))) {
        let cleared: Vec<Range<usize>> = t
            .rows
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != 1)
            .flat_map(|(_, row)| row.cells.iter().map(|c| from.max(c.content.start)..to.min(c.content.end)))
            .filter(|r| r.start < r.end)
            .collect();
        out.extend(outer_pipes(t, &cleared));
        out.extend(cleared.into_iter().map(Edit::delete));
        // Only the lines the range covers are looked at, so a deletion inside a table never scans the document.
        if is_first {
            // Text after the table: from where the next line with text starts, when the range reaches it.
            plain.start = plain.start.max(if to <= end(t) {
                end(t)
            } else {
                let lines = t.rows.last()?.line.number + 1..=doc.line_at(to).number;
                lines.map(|n| doc.line(n)).find(has_text).map_or(to, |l| content_start(state, &l))
            });
        } else {
            // Text before it: up to where the last line with text ends, when the range starts there.
            let first_line = t.rows[0].line;
            plain.end = plain.end.min(if from >= first_line.from {
                first_line.from
            } else {
                let lines = doc.line_at(from).number..first_line.number;
                lines.rev().map(|n| doc.line(n)).find(has_text).map_or(from, |l| l.to)
            });
        }
    }
    if plain.start < plain.end {
        out.push(Edit::delete(plain));
    }
    out.sort_by_key(|e| (e.from, e.to));
    Some(out)
}

/// The outer pipes that rows written without them need once the text in `cleared` goes: a blank segment before
/// a row's first pipe or after its last isn't a cell, so emptying the first or last cell of such a row would
/// take the cell away (and a header's, the table). Each goes where the emptied text was, so it stays inside the
/// range being deleted; sorted by position with the deletions, a lead pipe goes before that text and a trailing
/// one after it.
pub(crate) fn outer_pipes(table: &Table, cleared: &[Range<usize>]) -> Vec<Edit> {
    let emptied = |c: &Cell| !c.content.is_empty() && cleared.iter().any(|r| r.start <= c.content.start && c.content.end <= r.end);
    let mut out = Vec::new();
    for (i, row) in table.rows.iter().enumerate() {
        if i == 1 {
            continue;
        }
        if row.lead.is_none()
            && let Some(first) = row.cells.first().filter(|c| emptied(c))
        {
            out.push(Edit::insert(first.content.start, "|"));
        }
        if row.trail.is_none()
            && let Some(last) = row.cells.last().filter(|c| emptied(c))
        {
            out.push(Edit::insert(last.content.end, "|"));
        }
    }
    out
}

/// Cut on the page (D17, `e6/tables.md` §0.3): each selection range is deleted as ⌫ would, so a range reaching into
/// a table clears the cell text it covers and keeps every pipe, padding byte and the delimiter row ([`clear_range`]).
/// `None` when no range reaches into a table, in source, or read-only: then the plain deletion applies. The caller
/// copies the source slice first, as for any cut.
pub fn clear_cells(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || !state.selection().ranges().iter().any(|r| clear_range(state, r.from(), r.to()).is_some()) {
        return None;
    }
    super::delete_by(state, |_| None)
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

// --- Insert Table. ---

/// ⌥⌘T, Typora's Insert Table with its dialog's default: 3 columns, a header and 3 body rows (`hands.md:166`), all
/// empty and written as Typora writes them, each column 4 wide and padded. On a line with no text the table takes
/// the line's place; on a line with text it goes after that line's block (a paragraph, a heading). A blank line
/// keeps it apart from text on either side, and inside a quote or list item each row carries the containers'
/// continuation. The caret goes into the header's first cell. `None` read-only, with several ranges, unparsed, or
/// in code, HTML or a table.
pub fn insert_table(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || !state.config().parse || state.selection().ranges().len() != 1 {
        return None;
    }
    let doc = state.doc();
    let pos = state.selection().main().head();
    let line = doc.line_at(pos);
    let leaf = crate::commands::structure::leaf_at(state, pos);
    if matches!(leaf, Some((NodeKind::Code { .. } | NodeKind::Html | NodeKind::Table, _))) {
        return None;
    }
    let lb = line_break_at(doc, pos);
    let cont = crate::commands::structure::line_continuation(state, &line);
    let blank = cont.trim_end_matches([' ', '\t']);
    let has_text = |l: &Line| content_start(state, l) < l.to;
    let empty = "|      |      |      |";
    let rows = [empty, "| ---- | ---- | ---- |", empty, empty, empty];
    let table = rows.join(&format!("{lb}{cont}"));
    let start = content_start(state, &line);
    let (range, before) = if !has_text(&line) {
        // The table on this line. Its own bullet starts an item; else text right above needs a blank line between.
        let own_bullet = doc.slice_to_string(line.from..start) != cont;
        let apart = !own_bullet && line.number > 0 && has_text(&doc.line(line.number - 1));
        (start..line.to, if apart { format!("{lb}{cont}") } else { String::new() })
    } else {
        let last = leaf.map_or(line, |(_, r)| doc.line_at(r.end.max(r.start)));
        (last.to..last.to, format!("{lb}{blank}{lb}{cont}"))
    };
    let next = doc.line_at(range.end).number + 1;
    let after = if next < doc.line_count() && has_text(&doc.line(next)) { format!("{lb}{blank}") } else { String::new() };
    let caret = range.start + before.len() + 2;
    let insert = format!("{before}{table}{after}");
    table_spec(vec![Edit::replace(range, insert.as_str())], doc, |_| Selection::cursor(caret), "insert table")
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

/// Sets the alignment of the caret's column, or of every column the selection covers in its table (Typora 1.4:
/// "select multiple cols and apply text align… all at once"; a selection over several rows covers every column).
pub fn align_column(state: &EditorState, align: Align) -> Option<TransactionSpec> {
    let (table, row, column) = here(state)?;
    let anchor = state.selection().main().anchor();
    let other = Table::at(state, anchor).filter(|t| t.rows[0].line.from == table.rows[0].line.from).and_then(|t| t.cell_at(anchor));
    let columns = match other {
        Some((r, c)) if r == row => {
            let c = c.min(table.columns - 1);
            c.min(column)..c.max(column) + 1
        }
        Some(_) => 0..table.columns,
        None => column..column + 1,
    };
    let edits = align_edits(state.doc(), &table, columns, align);
    if edits.is_empty() {
        return None;
    }
    table_spec(edits, state.doc(), |changes| state.selection().map(changes.desc(), Assoc::Before), "align column")
}

/// Sets the alignment of `columns` of the table holding `pos`, wherever the caret is (a menu on the table). Nothing
/// scrolls. `None` outside a table, read-only, or when every column already has it.
pub fn align_columns_at(state: &EditorState, pos: usize, columns: Range<usize>, align: Align) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let table = Table::at(state, pos)?;
    let edits = align_edits(state.doc(), &table, columns, align);
    if edits.is_empty() {
        return None;
    }
    table_spec(edits, state.doc(), |changes| state.selection().map(changes.desc(), Assoc::Before), "align column").map(unscrolled)
}

/// A spec that leaves the scroll position alone: an edit made on a table away from the caret.
fn unscrolled(spec: TransactionSpec) -> TransactionSpec {
    TransactionSpec { scroll_into_view: false, ..spec }
}

/// The delimiter row edits that give `columns` alignment `align`: a colon takes the place of a padding space on
/// its side, or is inserted when there's none; a colon removed gives its space back in a padded table. Each side
/// is edited on its own, and only where it differs: the dashes never change. Empty when nothing would.
fn align_edits(doc: &Text, table: &Table, columns: Range<usize>, align: Align) -> Vec<Edit> {
    let (left, right) = match align {
        Align::None => (false, false),
        Align::Left => (true, false),
        Align::Right => (false, true),
        Align::Center => (true, true),
    };
    let padded_table = table.rows.iter().any(|r| padded(doc, r));
    let mut edits = Vec::new();
    for column in columns.start..columns.end.min(table.columns) {
        if table.aligns.get(column) == Some(&align) {
            continue;
        }
        let Some(cell) = table.rows[1].cells.get(column) else { continue };
        let seg = doc.slice_to_string(cell.seg.clone());
        let core = doc.slice_to_string(cell.content.clone());
        let had_left = core.starts_with(':');
        let had_right = core.ends_with(':') && core.len() > 1;
        let lead = seg.len() - seg.trim_start().len();
        let trail = seg.len() - seg.trim_end().len();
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
        let left_old = cell.seg.start..cell.content.start + usize::from(had_left);
        let right_old = cell.content.end - usize::from(had_right)..cell.seg.end;
        edits.extend(
            [(left_old, format!("{}{left_text}", " ".repeat(lead_after))), (right_old, format!("{right_text}{}", " ".repeat(trail_after)))]
                .into_iter()
                .filter_map(|(range, new)| minimal_replace(doc, range, &new)),
        );
    }
    edits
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

/// The dash runs that give columns the widths `fractions` (any positive scale), starting from `old_runs`: the
/// widths a column drag previews are exactly the ones its release writes. The runs keep their total when it is
/// fine enough, else grow to at least 10 per column so a step is a small share of the table (`e6/tables.md`
/// §0.5), and to where the narrowest column gets 3; never past 120 (or 3 per column). Largest remainders round
/// it; each run is at least 3 (GFM). Runs that already give these widths come back unchanged, as do any runs
/// for fractions that aren't all finite and positive.
pub fn runs_for(old_runs: &[usize], fractions: &[f64]) -> Vec<usize> {
    let n = fractions.len();
    if n == 0 || fractions.iter().any(|f| !f.is_finite() || *f <= 0.0) {
        return old_runs.to_vec();
    }
    let sum: f64 = fractions.iter().sum();
    let fracs: Vec<f64> = fractions.iter().map(|f| f / sum).collect();
    let old_total: usize = old_runs.iter().sum();
    if old_runs.len() == n && old_total > 0 && old_runs.iter().zip(&fracs).all(|(&r, f)| (r as f64 / old_total as f64 - f).abs() < 1e-9) {
        return old_runs.to_vec();
    }
    let min = fracs.iter().copied().fold(f64::MAX, f64::min);
    let total = old_total.max((3.0 / min).ceil().min(1e6) as usize).max(10 * n).min(120.max(3 * n));
    // Largest remainder.
    let exact: Vec<f64> = fracs.iter().map(|f| f * total as f64).collect();
    let mut runs: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut left = total.saturating_sub(runs.iter().sum::<usize>());
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| (exact[b] - exact[b].floor()).total_cmp(&(exact[a] - exact[a].floor())));
    for &i in &order {
        if left == 0 {
            break;
        }
        runs[i] += 1;
        left -= 1;
    }
    for i in 0..n {
        while runs[i] < 3 {
            let largest = (0..n).max_by_key(|&j| runs[j]).unwrap_or(i);
            runs[i] += 1;
            if largest != i && runs[largest] > 3 {
                runs[largest] -= 1;
            }
        }
    }
    runs
}

/// Sets the column widths of the table holding `pos` as dash runs in its delimiter row, in proportion to
/// `fractions` ([`runs_for`]); only the dash runs that change are rewritten, and nothing scrolls (a border drag
/// happens wherever the caret is). `None` outside a table, read-only, for the wrong number of fractions, or when
/// no run changes.
pub fn set_widths_at(state: &EditorState, pos: usize, fractions: &[f64]) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let table = Table::at(state, pos)?;
    if fractions.len() != table.columns {
        return None;
    }
    write_runs(state, &table, &runs_for(&table.runs, fractions))
}

/// Sets every dash run of the table holding `pos` to the same length again, so its columns size to their content.
pub fn reset_widths_at(state: &EditorState, pos: usize) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let table = Table::at(state, pos)?;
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
    table_spec(edits, doc, |changes| state.selection().map(changes.desc(), Assoc::Before), "column widths").map(unscrolled)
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
    // A selection in one cell's segment: on the page only its text goes (the padding stays); the delimiter row is
    // never a cell to type in.
    let page = !state.config().shows_source();
    let one_cell = table.rows.iter().enumerate().filter(|&(i, _)| i != 1).flat_map(|(_, r)| &r.cells).find(|c| c.seg.start <= from && to <= c.seg.end);
    let cleared: Vec<Range<usize>> = if let Some(cell) = one_cell {
        let text = from.max(cell.content.start)..to.min(cell.content.end);
        vec![if !page || from == to { from..to } else if text.start < text.end { text } else { from..from }]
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
    let (out, guard) = cell_text(doc, &target, text);
    // Cells emptied in a row without outer pipes keep them ([`outer_pipes`]); one before the text moves it on.
    let emptied: Vec<Range<usize>> = cleared[1..].iter().cloned().chain(out.is_empty().then(|| target.clone())).collect();
    let pipes = outer_pipes(&table, &emptied);
    // The caret stays before the guard space.
    let caret = target.start + out.len() - usize::from(guard) + pipes.iter().filter(|e| e.from <= target.start).count();
    let mut edits = vec![Edit::replace(target, out.as_str())];
    edits.extend(cleared[1..].iter().map(|r| Edit::delete(r.clone())));
    edits.extend(pipes);
    edits.sort_by_key(|e| (e.from, e.to));
    let spec = TransactionSpec::edits(edits).with_selection(Selection::cursor(caret));
    Some(spec.with_user_event(UserEvent::Input(Input::Type)))
}

/// `text` as a cell takes it in place of `target` (`e2/tables.md` §6), and whether it ends with a guard space:
/// a `|` is written `\|` unless the backslash run before it is odd, a line break (CRLF, CR or LF) becomes one
/// space, and a `\` ending the text right before a separator pipe gets a space after it.
pub(crate) fn cell_text(doc: &Text, target: &Range<usize>, text: &str) -> (String, bool) {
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
    (out, guard)
}

/// Replacing the range `r` with `text` on the page where a table is involved (D17, `e6/tables.md` §0.3), the one
/// replacement every insertion over a selection goes through ([`EditorState::replace_selection`], ⌃O, ⌥↩): a
/// range reaching into a table is deleted as [`clear_range`] deletes it, and `text` goes where the deleted text
/// starts; text going into a table row is written as a cell takes it ([`cell_text`]), never onto a pipe or into
/// the delimiter row. Returns the sorted edits, and where the inserted text starts and ends afterwards (before a
/// guard space). `None` in source, or when no table is involved: the plain replacement.
pub(crate) fn page_replace(state: &EditorState, r: crate::selection::SelRange, text: &str) -> Option<(Vec<Edit>, usize, usize)> {
    if state.config().shows_source() {
        return None;
    }
    let doc = state.doc();
    let (from, to) = (r.from(), r.to());
    let mut edits = match clear_range(state, from, to) {
        Some(edits) => edits,
        None if from == to && page_cell(state, from).is_some() => Vec::new(),
        None => return None,
    };
    let target = match edits.iter().position(|e| e.from < e.to) {
        Some(i) => {
            let e = edits.remove(i);
            e.from..e.to
        }
        None => {
            // Nothing goes: the text goes in at `from`, inside a cell's segment (its padding takes it as the cell's
            // text); never before a row's first cell or after its last, where it would make a cell, nor into the
            // delimiter row (then the header's last cell takes it).
            let at = Table::at(state, from).map_or(from, |t| {
                let real = |r: &Row| r.cells[..r.cells.len().min(t.columns)].to_vec();
                let row = t.rows.iter().enumerate().find(|(_, r)| r.line.from <= from && from <= r.line.to).filter(|(i, _)| *i != 1);
                match row.map(|(_, r)| real(r)) {
                    Some(cells) if from < cells[0].seg.start => cells[0].content.start,
                    Some(cells) if from > cells[cells.len() - 1].seg.end => cells[cells.len() - 1].content.end,
                    Some(_) => from,
                    None => real(&t.rows[0]).last().map_or(from, |c| c.content.end),
                }
            });
            at..at
        }
    };
    let (out, guard) = if page_cell(state, target.start).is_some() { cell_text(doc, &target, text) } else { (text.to_string(), false) };
    // Only the outer pipes `clear_range` adds are empty edits; one at or before the target moves the text on.
    let start = target.start + edits.iter().filter(|e| e.from == e.to && e.from <= target.start).count();
    let end = start + out.len() - usize::from(guard);
    edits.push(Edit::replace(target, out.as_str()));
    edits.sort_by_key(|e| (e.from, e.to));
    Some((edits, start, end))
}

#[cfg(test)]
mod tests;
