//! Focus mode's lit unit (D25; `research/editor-core/e7/modes-find.md` §1.2): the leaf block holding the caret, as
//! Typora's `md-focus` has it, from the parse alone, so the editor paints its veil without layout (I8).
//!
//! The unit is a paragraph (in a quote or a loose list item too), a heading, a tight list item's own lines (its
//! nested lists excluded), a table row, a ```` ```math ```` block whole, and otherwise the caret's line: in code,
//! HTML, an open frontmatter, definitions, a rule, a blank line, the delimiter row. A selection lights everything
//! from its start's unit to its end's; several ranges light their union. Source mode uses the same rules.

use std::ops::Range;

use smallvec::SmallVec;

use crate::state::EditorState;
use crate::syntax::{Node, NodeKind, TopBlock};
use crate::text::Text;

/// The document ranges focus mode keeps lit, each whole lines (from a line's start to the end of a line, its
/// terminator excluded), sorted and disjoint. A selection range ending at a line's start (a paragraph selected with
/// its line break) ends on the line before: nothing of the next line is selected.
pub fn focus_ranges(state: &EditorState) -> SmallVec<[Range<usize>; 1]> {
    let doc = state.doc();
    let mut out: SmallVec<[Range<usize>; 1]> = state
        .selection()
        .ranges()
        .iter()
        .map(|r| {
            let (from, to) = (r.from(), r.to());
            let last = if to > from && doc.line_at(to).from == to { doc.floor_char_boundary(to - 1) } else { to };
            let first = unit_at(state, from);
            let end = if last == from { first.end } else { unit_at(state, last).end };
            first.start..end.max(first.end)
        })
        .collect();
    out.sort_by_key(|r| r.start);
    let mut merged: SmallVec<[Range<usize>; 1]> = SmallVec::new();
    for r in out.drain(..) {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// The lit unit holding `pos`, widened to whole lines.
fn unit_at(state: &EditorState, pos: usize) -> Range<usize> {
    unit_with(state, pos, innermost)
}

/// [`unit_at`] with the innermost node found by `innermost` (the tests pass a linear scan to compare).
fn unit_with(state: &EditorState, pos: usize, innermost: fn(&[Node], usize) -> Option<usize>) -> Range<usize> {
    let doc = state.doc();
    let line = doc.line_at(pos);
    let caret_line = line.from..line.to;
    let Some((_, start, block)) = state.syntax().block_at(pos) else { return caret_line };
    let rel = pos - start;
    let nodes = block.nodes();
    let is_row = |n: &Node| matches!(n.kind, NodeKind::TableHead | NodeKind::TableRow);
    let Some(at) = innermost(nodes, rel) else { return caret_line };
    let node = &nodes[at];
    let lines = |range: Range<usize>| whole_lines(doc, start + range.start, start + range.end);
    match node.kind {
        NodeKind::Paragraph | NodeKind::Heading { .. } | NodeKind::TableHead | NodeKind::TableRow => lines(node.range.clone()),
        // The cell's row is the node before the row's cells.
        NodeKind::TableCell => match nodes[..at].iter().rposition(|n| n.kind != NodeKind::TableCell).map(|r| &nodes[r]).filter(|r| is_row(r)) {
            Some(row) => lines(row.range.clone()),
            None => caret_line,
        },
        NodeKind::Code { fenced: true } if is_formula(block, node) => lines(node.range.clone()),
        NodeKind::Item { .. } => {
            // The item's own text: from its start to its first child block (a nested list, a code block). A caret
            // past that, between children (a blank line in a loose item), lights its own line.
            let child = nodes[at + 1..].iter().take_while(|n| n.depth > node.depth).find(|n| n.depth == node.depth + 1);
            match child {
                Some(child) if rel >= child.range.start => caret_line,
                Some(child) if child.range.start > node.range.start => {
                    // Up to the line the child starts on: its indentation is on that line.
                    let child_line = doc.line_at(start + child.range.start).from - start;
                    lines(node.range.start..child_line.max(node.range.start))
                }
                _ => lines(node.range.clone()),
            }
        }
        _ => caret_line,
    }
}

/// The innermost node holding block offset `rel`, or `None` when no node whose kind lights more than the caret's
/// line holds it. O(log n): a list of thousands of items is one block, and this runs on every selection change.
///
/// Nodes are in pre-order and sorted by start, so the last node starting at or before `rel` is the only candidate
/// deeper than every other holder: one starting later can't hold it, and one before it that holds it holds its
/// start, so is its ancestor. When the candidate ends before `rel`, the holders are its ancestors, and among them
/// only a table row lights more than the caret's line (an item holding a deeper node lights the line, a list,
/// quote or table the line too): a cell's row is found right before the row's cells.
fn innermost(nodes: &[Node], rel: usize) -> Option<usize> {
    let holds = |n: &Node| n.range.start <= rel && rel <= n.range.end;
    let at = nodes.partition_point(|n| n.range.start <= rel).checked_sub(1)?;
    if holds(&nodes[at]) {
        return Some(at);
    }
    if nodes[at].kind != NodeKind::TableCell {
        return None;
    }
    let row = nodes[..at].iter().rposition(|n| n.kind != NodeKind::TableCell)?;
    (matches!(nodes[row].kind, NodeKind::TableHead | NodeKind::TableRow) && holds(&nodes[row])).then_some(row)
}

/// A ```` ```math ```` block: one picture, lit whole.
fn is_formula(block: &TopBlock, node: &Node) -> bool {
    block.tex(&node.range).is_some()
}

/// `from..to` widened to whole lines. A range ending at a line's start ends on the line before.
fn whole_lines(doc: &Text, from: usize, to: usize) -> Range<usize> {
    let end = if to > from && doc.line_at(to).from == to { to - 1 } else { to };
    doc.line_at(from).from..doc.line_at(end).to
}

#[cfg(test)]
mod tests;
