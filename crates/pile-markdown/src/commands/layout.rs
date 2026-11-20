//! Motion that depends on where rows fall (D14): ↑/↓, page motion, the visual line boundaries of ⌘←/⌘→ and ⌘⌫.
//! The editor lays the document out; these commands ask it through [`Layout`] and stay pure, ports of CodeMirror
//! 6's `view/src/cursor.ts` (MIT, © Marijn Haverbeke and others). Recipe: `research/editor-core/e3/layout.md` §5.

use std::cell::Cell;

use super::words::next_grapheme;
use super::{caret, caret_floor, char_after, char_before, delete_by, doc_start, first_line, hidden_line, line_text, select};
use crate::change::Assoc;
use crate::selection::{Px, SelRange};
use crate::state::EditorState;
use crate::syntax::{MarkerKind, NodeKind, SpanKind};
use crate::transaction::{Select, TransactionSpec, UserEvent};

/// A point in document layout coordinates, in pixels: x from the content column's left edge, y from the
/// document's top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A caret or text rectangle in the same coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn mid_y(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
}

/// The document's geometry, as the editor laid it out (`e3/layout.md` §5.1). Positions are source bytes.
pub trait Layout {
    /// The caret rectangle at `pos` on `assoc`'s side: at a wrap point `Before` is the end of the earlier row,
    /// `After` the start of the next. `None` when the block holding `pos` has no layout (not laid out).
    fn coords_at(&self, pos: usize, assoc: Assoc) -> Option<Rect>;
    /// The caret stop nearest `p`, with its side (`Before` when past a row's end, `After` at a row start).
    /// `scan: Some(forward)` is vertical motion: rows with no caret stops (rule widgets, collapsed lines) and the
    /// padding between blocks are skipped in that direction (CM6 cursor.ts:192-205). y < 0 gives the document's
    /// first stop, y >= doc_height() its end. Outside laid-out blocks the result is an estimate.
    fn pos_at(&self, p: Point, scan: Option<bool>) -> (usize, Assoc);
    /// The scan's y step: half the smallest line height in the style (e3/layout.md §5.2 "Variable step").
    fn scan_step(&self) -> f32;
    /// The content column's left and right x (left is normally 0).
    fn content_bounds(&self) -> (f32, f32);
    fn doc_height(&self) -> f32;
}

/// Where vertical motion takes the caret `start`: a caret with the goal x it keeps, or without one at the
/// document's edges (`e3/layout.md` §5.2, CM6 `moveVertically`, cursor.ts:112-138). With `open`, ↑ from anywhere on
/// the page's first row (and only there) opens the host's folded frontmatter instead (D26); `opened` says so.
fn vertical(state: &EditorState, layout: &dyn Layout, start: SelRange, forward: bool, distance: Option<f32>, open: bool, opened: &Cell<bool>) -> SelRange {
    let head = start.head();
    let opening = |goal: Option<Px>| {
        let target = state.unfold_target().filter(|_| open && !forward && distance.is_none())?;
        opened.set(true);
        Some(SelRange::cursor(target).with_goal_x(goal))
    };
    // Step 1: already at the edge in this direction; the goal goes (cursor.ts:114).
    let edge = if forward { state.doc().len() } else { doc_start(state) };
    if head == edge {
        return opening(start.goal_x()).unwrap_or(SelRange::cursor(head).with_assoc(start.assoc()));
    }
    // A caret with no side looks the way it moves; a range's head looks into the range (cursor.ts:117).
    let side = start.assoc().unwrap_or(if forward { Assoc::After } else { Assoc::Before });
    let Some(rect) = layout.coords_at(head, side) else {
        let (moved, past_edge) = hard_line_neighbour(state, head, forward);
        return if past_edge { opening(start.goal_x()).unwrap_or(moved) } else { moved };
    };
    let (left, _) = layout.content_bounds();
    // The goal is measured from the content's left edge, not the line's inset, so it survives moving between
    // a nested list item and a paragraph (§5.5).
    let goal = start.goal_x().map_or(rect.left - left, |Px(x)| x);
    let start_y = if forward { rect.bottom } else { rect.top };
    let dir = if forward { 1.0 } else { -1.0 };
    let step = layout.scan_step();
    debug_assert!(step > 0.0, "a scan step of {step} never leaves the row");
    let dist = distance.unwrap_or(step);
    // Step 3: probe further each time until the stop found sits on another row than the start (cursor.ts:129-137).
    let mut scan = 0.0;
    loop {
        let y = start_y + (dist + scan) * dir;
        let (pos, assoc) = layout.pos_at(Point { x: left + goal, y }, Some(forward));
        let cursor = SelRange::cursor(pos).with_assoc(Some(assoc));
        // Past the document's edge: its start or end, and the goal is cleared ("clears goal column when hitting
        // the end of doc").
        let past_edge = if forward { y >= layout.doc_height() } else { y < 0.0 };
        if past_edge {
            return opening(Some(Px(goal))).unwrap_or(cursor);
        }
        let moved = layout.coords_at(pos, assoc).is_none_or(|r| if forward { r.mid_y() > start_y } else { r.mid_y() < start_y });
        if moved {
            return cursor.with_goal_x(Some(Px(goal)));
        }
        scan += step;
    }
}

/// Vertical motion when the head's block has no layout (D11 lays it out before handlers run, so only before the
/// first layout): the hard line above or below at the same grapheme column, as CM6 estimates the column without
/// geometry (cursor.ts:122-126). Hidden lines are passed over; past the first or last line, the document's edge,
/// and `true`. There are no pixels, so no goal.
fn hard_line_neighbour(state: &EditorState, head: usize, forward: bool) -> (SelRange, bool) {
    let doc = state.doc();
    let line = doc.line_at(head);
    let text = line_text(doc, &line);
    let (mut at, end) = (caret_floor(state, &line) - line.from, head.min(line.to) - line.from);
    let mut column = 0;
    while at < end {
        at = next_grapheme(&text, at);
        column += 1;
    }
    let mut number = line.number;
    let (pos, past_edge) = loop {
        number = match if forward { Some(number + 1) } else { number.checked_sub(1).filter(|&n| n >= first_line(state)) } {
            Some(n) if n < doc.line_count() => n,
            _ => break (if forward { doc.len() } else { doc_start(state) }, true),
        };
        let target = doc.line(number);
        if hidden_line(state, &target) {
            continue;
        }
        let text = line_text(doc, &target);
        let mut at = caret_floor(state, &target) - target.from;
        for _ in 0..column {
            at = next_grapheme(&text, at);
        }
        break (target.from + at, false);
    };
    (caret(pos, forward), past_edge)
}

/// ↑/↓ (and page motion with `distance = Some(view height)`): each caret moves a row by CM6's y-scan, keeping
/// `goal_x`. A non-empty range first collapses to its end in the motion's direction and moves from there (AppKit's
/// moveUp:/moveDown:). At the document's first row (up) / last row (down) the caret goes to the document start/end
/// and the goal is cleared (CM6 "clears goal column when hitting the end of doc"). A fenced code block's closing
/// fence is passed over: ↓ from its last code line leaves the block, ↑ from below lands on that line (W9,
/// `research/editor-core/writing-feel.md` §4), so typing never lands on the fence.
pub fn move_vertically(state: &EditorState, layout: &dyn Layout, forward: bool, distance: Option<f32>) -> Option<TransactionSpec> {
    let opened = Cell::new(false);
    let spec = select(state, |r| {
        let start = if r.is_empty() {
            r
        } else {
            let end = if forward { r.to() } else { r.from() };
            // The goal is the head's x; moving from the anchor end starts afresh.
            caret(end, forward).with_goal_x(r.goal_x().filter(|_| end == r.head()))
        };
        step_over_fences(state, layout, start, forward, distance, &opened)
    })?;
    Some(if opened.get() { spec.with_user_event(UserEvent::Select(Select::Unfold)) } else { spec })
}

/// One vertical step of a caret, over a fenced code block's closing fence if it would land there (W9). Page motion
/// (`distance`) lands where it lands.
fn step_over_fences(state: &EditorState, layout: &dyn Layout, start: SelRange, forward: bool, distance: Option<f32>, opened: &Cell<bool>) -> SelRange {
    let moved = vertical(state, layout, start, forward, distance, true, opened);
    if distance.is_none() && crosses_onto_closing_fence(state, start.head(), moved.head(), forward) {
        return vertical(state, layout, moved, forward, None, true, opened);
    }
    moved
}

/// What one row down or up came to for a caret of a host's own ([`row_step`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowStep {
    /// Where the caret lands: on a row's last character, never at the end of a row that wraps (which is the next
    /// row's start, drawn on that row); at the document's start or end where the step ran out of rows.
    pub at: usize,
    /// The x the step aimed at, to give the next one. Kept at the document's edges, where ↑ and ↓ clear it: a host
    /// whose caret stays put there keeps its column.
    pub goal: Option<Px>,
    /// The step went up out of the page's first row into the frontmatter folded above it (D26): `at` is where the
    /// caret goes once the host opens it ([`super::open_frontmatter`]).
    pub opens: bool,
}

/// One row down or up from a caret a host keeps itself, as Vim does its block: the step ↓ and ↑ take
/// ([`move_vertically`]: from the page's first row, ↑ opens the frontmatter; a code fence's closing line is passed
/// over), or with `select` the step ⇧↓ and ⇧↑ take a selection's head ([`select_vertically`]). `at` is the character
/// the caret is on, so the side `After`, whatever the host's selection says: a block covers the character after its
/// place, which at a row's start is on that row, and ↑ from there goes up exactly one row. `goal` is the x the steps
/// before it aimed at; `None` aims where the caret is.
pub fn row_step(state: &EditorState, layout: &dyn Layout, at: usize, forward: bool, goal: Option<Px>, select: bool) -> RowStep {
    let (left, _) = layout.content_bounds();
    let goal = goal.or_else(|| layout.coords_at(at, Assoc::After).map(|r| Px(r.left - left)));
    let start = SelRange::cursor(at).with_assoc(Some(Assoc::After)).with_goal_x(goal);
    let opened = Cell::new(false);
    let moved = if select { vertical(state, layout, start, forward, None, false, &opened) } else { step_over_fences(state, layout, start, forward, None, &opened) };
    let head = moved.head();
    // Past a row's end the scan answers with the next row's start on its `Before` side, the end of the row it came
    // to: its last character is where a block caret goes.
    let row_end = moved.assoc() == Some(Assoc::Before)
        && matches!((layout.coords_at(head, Assoc::Before), layout.coords_at(head, Assoc::After)), (Some(a), Some(b)) if a.top != b.top);
    let at = if row_end { char_before(state, head).unwrap_or(head) } else { head };
    RowStep { at, goal, opens: opened.get() }
}

/// Whether a row's motion from `from` to `to` lands on a fenced code block's closing fence line, coming from
/// inside the block going down or from below it going up.
fn crosses_onto_closing_fence(state: &EditorState, from: usize, to: usize, forward: bool) -> bool {
    let doc = state.doc();
    let (from_line, to_line) = (doc.line_at(from), doc.line_at(to));
    let Some((_, start, block)) = state.syntax().block_at(to_line.from) else { return false };
    let fences: Vec<usize> = block
        .spans()
        .iter()
        .filter(|s| s.kind == SpanKind::Marker(MarkerKind::Fence))
        .map(|s| doc.line_at(start + s.range.start).number)
        .collect();
    block.nodes().iter().filter(|n| n.kind == NodeKind::Code { fenced: true }).any(|code| {
        let open = doc.line_at(start + code.range.start).number;
        let last = doc.line_at((start + code.range.end).saturating_sub(1).max(start + code.range.start)).number;
        let closed = last > open && last == to_line.number && fences.contains(&last);
        closed && if forward { open <= from_line.number && from_line.number < last } else { from_line.number > last }
    })
}

/// ⇧↑/⇧↓, page-select: the head moves as above; the anchor stays. The head keeps the side the scan found, so a
/// head at a wrap point stays on its row ("preserves assoc in wrapped text"). A selection stops at the page's
/// start: it never opens the host's folded frontmatter (D26).
pub fn select_vertically(state: &EditorState, layout: &dyn Layout, forward: bool, distance: Option<f32>) -> Option<TransactionSpec> {
    select(state, |r| {
        let moved = vertical(state, layout, r, forward, distance, false, &Cell::new(false));
        SelRange::range(r.anchor(), moved.head()).with_assoc(moved.assoc()).with_goal_x(moved.goal_x())
    })
}

/// The start or end of the visual row holding `pos` on `assoc`'s side (`e3/layout.md` §5.4, CM6
/// `moveToLineBoundary`, cursor.ts:65-77): the stop at the content's edge on the caret's midline. A caret with no
/// side is on the earlier row at a wrap point. CM6 probes 1 px inside the edge because DOM hit-testing can miss at
/// the border; `pos_at` has no border. Without layout, the hard line's text start or end (cursor.ts:76).
fn row_boundary(state: &EditorState, layout: &dyn Layout, pos: usize, assoc: Option<Assoc>, forward: bool) -> usize {
    match layout.coords_at(pos, assoc.unwrap_or(Assoc::Before)) {
        Some(rect) => {
            let (left, right) = layout.content_bounds();
            layout.pos_at(Point { x: if forward { right } else { left }, y: rect.mid_y() }, None).0
        }
        None => {
            let line = state.doc().line_at(pos);
            if forward { line.to } else { caret_floor(state, &line) }
        }
    }
}

/// ⌘←/⌘→: the visual row's start/end (`After` at a row start, `Before` at a row end, CM6 cursor.ts:65-77); goal
/// cleared. Unlaid-out fallback: the hard line's caret floor / end.
pub fn move_to_line_boundary(state: &EditorState, layout: &dyn Layout, forward: bool) -> Option<TransactionSpec> {
    select(state, |r| caret(text_side(state, row_boundary(state, layout, r.head(), r.assoc(), forward)), forward))
}

/// ⌘⇧←/⌘⇧→. The head takes the boundary's side, so a head at a row end that is also the next row's start is
/// drawn at the end it went to.
pub fn select_to_line_boundary(state: &EditorState, layout: &dyn Layout, forward: bool) -> Option<TransactionSpec> {
    select(state, |r| {
        let head = text_side(state, row_boundary(state, layout, r.head(), r.assoc(), forward));
        SelRange::range(r.anchor(), head).with_assoc(caret(head, forward).assoc())
    })
}

/// A row's start at the latest where its line's text starts: a row shown with its marker as source (W10) starts at
/// the marker, and ⌘← lands on the text, as it does with the marker drawn.
fn text_side(state: &EditorState, pos: usize) -> usize {
    pos.max(caret_floor(state, &state.doc().line_at(pos)))
}

/// ⌘⌫ (forward = false) and its forward twin: deletes from each caret to the visual row's start/end; a non-empty
/// range deletes itself; with nothing between the caret and the boundary, it behaves like
/// `delete_to_paragraph_start` at a line start (deletes the line break before) / the line break after. At a wrap
/// point that is the character on the other side of it, as AppKit's `deleteToBeginningOfLine:` falls back to
/// `deleteBackward:`. Read-only → None.
pub fn delete_to_line_boundary(state: &EditorState, layout: &dyn Layout, forward: bool) -> Option<TransactionSpec> {
    delete_by(state, |pos| {
        // `delete_by` hands over the caret's position only; its side decides the row at a wrap point. Carets are
        // distinct after normalisation, so the position finds it.
        let assoc = state.selection().ranges().iter().find(|r| r.is_empty() && r.head() == pos).and_then(|r| r.assoc());
        let boundary = row_boundary(state, layout, pos, assoc, forward);
        if boundary != pos {
            Some(boundary)
        } else if forward {
            char_after(state, pos)
        } else {
            char_before(state, pos)
        }
    })
}

#[cfg(test)]
mod tests;
