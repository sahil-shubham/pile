//! The layout-dependent commands against a fake layout, a monospace grid over the real document (`e3/layout.md`
//! §6.1: CM6's `cursorLineDown`/`selectLineDown` tests in `commands/test/webtest-commands.ts:108-290`, Zed's
//! `test_beginning_end_of_line`). `‸` is a caret, `«…»` a selection (anchor at `«`), `»…«` one with its head first.

use std::sync::Arc;

use super::*;
use crate::commands::content_start;
use crate::commands::tests::{marked, state_of};
use crate::state::Config;

/// How the fake lays a document out.
#[derive(Clone, Copy)]
struct Style {
    /// Columns per row: a hard line's text wraps every `wrap` bytes (the documents here are ASCII).
    wrap: usize,
    /// Padding above each top-level block but the first.
    gap: f32,
    /// `false`: no block is laid out, `coords_at` answers `None`.
    laid_out: bool,
}

const PLAIN: Style = Style { wrap: 80, gap: 0.0, laid_out: true };
const NARROW: Style = Style { wrap: 10, ..PLAIN };
const PADDED: Style = Style { gap: 30.0, ..PLAIN };
const UNLAID: Style = Style { laid_out: false, ..PLAIN };

/// Row height and column width: body text, and the larger heading lines (`# `).
const BODY: (f32, f32) = (20.0, 10.0);
const HEADING: (f32, f32) = (30.0, 15.0);

/// One visual row: the caret stops `from..=to`, one column apart, from the content's left edge.
struct Row {
    from: usize,
    to: usize,
    top: f32,
    height: f32,
    column: f32,
    /// `false` for a thematic break `***`, a widget with no caret stops.
    stops: bool,
}

impl Row {
    fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// The fake layout. Hidden lines (a setext underline) are collapsed: no row.
struct Grid {
    rows: Vec<Row>,
    height: f32,
    end: usize,
    style: Style,
}

impl Grid {
    fn new(state: &EditorState, style: Style) -> Grid {
        let doc = state.doc();
        let mut rows = Vec::new();
        let mut y = 0.0;
        for n in 0..doc.line_count() {
            let line = doc.line(n);
            if hidden_line(state, &line) {
                continue;
            }
            if n > 0 && state.syntax().block_at(line.from).is_some_and(|(_, start, _)| start == line.from) {
                y += style.gap;
            }
            let text = line_text(doc, &line);
            let (height, column) = if text.starts_with("# ") { HEADING } else { BODY };
            let mut from = content_start(state, &line);
            loop {
                let to = (from + style.wrap).min(line.to);
                rows.push(Row { from, to, top: y, height, column, stops: text != "***" });
                y += height;
                if to == line.to {
                    break;
                }
                from = to;
            }
        }
        Grid { rows, height: y, end: doc.len(), style }
    }
}

impl Layout for Grid {
    fn coords_at(&self, pos: usize, assoc: Assoc) -> Option<Rect> {
        if !self.style.laid_out {
            return None;
        }
        let mut rows = self.rows.iter().filter(|r| r.stops && r.from <= pos && pos <= r.to);
        let first = rows.next()?;
        let row = match (assoc, rows.next()) {
            (Assoc::After, Some(next)) => next,
            _ => first,
        };
        let x = (pos - row.from) as f32 * row.column;
        Some(Rect { left: x, top: row.top, right: x, bottom: row.bottom() })
    }

    fn pos_at(&self, p: Point, scan: Option<bool>) -> (usize, Assoc) {
        let mut y = p.y;
        let row = loop {
            if y < 0.0 {
                let first = self.rows.iter().find(|r| r.stops).expect("a document has a row");
                return (first.from, Assoc::After);
            }
            if y >= self.height {
                return (self.end, Assoc::Before);
            }
            let hit = self.rows.iter().find(|r| r.top <= y && y < r.bottom());
            match (hit, scan) {
                (Some(row), _) if row.stops => break row,
                (Some(row), Some(forward)) => y = if forward { row.bottom() + self.scan_step() } else { row.top - self.scan_step() },
                (None, Some(forward)) => y += if forward { self.scan_step() } else { -self.scan_step() },
                (_, None) => {
                    let distance = |r: &&Row| (r.top - y).max(y - r.bottom()).max(0.0);
                    break self.rows.iter().filter(|r| r.stops).min_by(|a, b| distance(a).total_cmp(&distance(b))).expect("a document has a row");
                }
            }
        };
        let column = ((p.x / row.column).round().max(0.0) as usize).min(row.to - row.from);
        (row.from + column, if column == 0 { Assoc::After } else { Assoc::Before })
    }

    fn scan_step(&self) -> f32 {
        BODY.0 / 2.0
    }

    fn content_bounds(&self) -> (f32, f32) {
        (0.0, self.style.wrap as f32 * HEADING.1)
    }

    fn doc_height(&self) -> f32 {
        self.height
    }
}

type Cmd = fn(&EditorState, &dyn Layout) -> Option<TransactionSpec>;

fn down(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_vertically(state, layout, true, None)
}

fn up(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_vertically(state, layout, false, None)
}

fn select_down(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    select_vertically(state, layout, true, None)
}

fn select_up(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    select_vertically(state, layout, false, None)
}

/// A page of 45 px: from the end of one 20 px row, into the third row below.
fn page_down(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_vertically(state, layout, true, Some(45.0))
}

fn page_up(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_vertically(state, layout, false, Some(45.0))
}

fn far_down(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_vertically(state, layout, true, Some(500.0))
}

fn home(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_to_line_boundary(state, layout, false)
}

fn end(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    move_to_line_boundary(state, layout, true)
}

fn select_home(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    select_to_line_boundary(state, layout, false)
}

fn select_end(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    select_to_line_boundary(state, layout, true)
}

fn delete_back(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    delete_to_line_boundary(state, layout, false)
}

fn delete_forward(state: &EditorState, layout: &dyn Layout) -> Option<TransactionSpec> {
    delete_to_line_boundary(state, layout, true)
}

/// The state after `commands`, each run against a fresh layout of the state it gets.
fn run(style: Style, before: &str, commands: &[Cmd]) -> EditorState {
    let mut state = state_of(before);
    for command in commands {
        if let Some(spec) = command(&state, &Grid::new(&state, style)) {
            state = state.update(spec).state();
        }
    }
    state
}

#[track_caller]
fn check(style: Style, before: &str, commands: &[Cmd], after: &str) {
    assert_eq!(marked(&run(style, before, commands)), after, "{before:?}");
}

/// `last` changes nothing after `commands`.
#[track_caller]
fn no_op(style: Style, before: &str, commands: &[Cmd], last: Cmd) {
    let state = run(style, before, commands);
    assert!(last(&state, &Grid::new(&state, style)).is_none(), "{before:?} should end unchanged");
}

/// The main range's side and goal after `commands`.
fn main_after(style: Style, before: &str, commands: &[Cmd]) -> (Option<Assoc>, Option<Px>) {
    let main = run(style, before, commands).selection().main();
    (main.assoc(), main.goal_x())
}

#[test]
fn up_and_down_move_a_row_and_keep_the_column() {
    check(PLAIN, "on‸e\ntwo", &[down], "one\ntw‸o");
    check(PLAIN, "on‸e\nt", &[down], "one\nt‸");
    check(PLAIN, "on‸e\nt\nthree", &[down, down], "one\nt\nth‸ree");
    check(PLAIN, "one\ntwo‸", &[up], "one‸\ntwo");
    check(PLAIN, "o\ntwo‸", &[up], "o‸\ntwo");
    check(PLAIN, "one\nt\nthr‸ee", &[up, up], "one‸\nt\nthree");
    check(PLAIN, "o‸ne\nt‸wo\nthree", &[down], "one\nt‸wo\nt‸hree");
    // The first and last rows go to the document's edges.
    check(PLAIN, "on‸e", &[down], "one‸");
    check(PLAIN, "on‸e", &[up], "‸one");
    no_op(PLAIN, "one‸", &[], down);
    no_op(PLAIN, "‸one", &[], up);
    // A list item's prefix is no row stop: its text starts the row.
    check(PLAIN, "- on‸e\n- two", &[down], "- one\n- tw‸o");
}

#[test]
fn vertical_motion_through_a_wrapped_line_keeps_the_rows_side() {
    check(NARROW, "da‸ndelion dandelion dandelion", &[down], "dandelion da‸ndelion dandelion");
    check(NARROW, "dandelion dandel‸ion dandelion", &[up], "dandel‸ion dandelion dandelion");
    // "keeps assoc when moving through wrapped text": the wrap point at the second row's start stays there.
    check(NARROW, "‸dandelion dandelion dandelion", &[down, down], "dandelion dandelion ‸dandelion");
    assert_eq!(main_after(NARROW, "‸dandelion dandelion dandelion", &[down, down]).0, Some(Assoc::After));
    // From a row's end, the same position is the earlier row's.
    check(NARROW, "dan‸delion dandelion dandelion", &[end, down], "dandelion dandelion ‸dandelion");
    assert_eq!(main_after(NARROW, "dan‸delion dandelion dandelion", &[end, down]).0, Some(Assoc::Before));
    check(NARROW, "dan‸delion dandelion dandelion", &[end, down, down], "dandelion dandelion dandelion‸");
}

#[test]
fn vertical_motion_skips_rows_without_stops_and_padding() {
    for style in [PLAIN, PADDED] {
        check(style, "on‸e\n***\ntwo", &[down], "one\n***\ntw‸o");
        check(style, "one\n***\n‸two", &[up], "‸one\n***\ntwo");
        check(style, "on‸e\n***\n***\nfour", &[down], "one\n***\n***\nfo‸ur");
        check(style, "one\n***\n***\nfo‸ur", &[up], "on‸e\n***\n***\nfour");
        // A setext underline is collapsed.
        check(style, "Ti‸tle\n===\nbody", &[down], "Title\n===\nbo‸dy");
        check(style, "Title\n===\nbo‸dy", &[up], "Ti‸tle\n===\nbody");
    }
}

#[test]
fn the_goal_is_pixels_between_rows_of_different_sizes() {
    for style in [PLAIN, PADDED] {
        // 2 heading columns are 30 px, 3 body columns; 6 body columns are 60 px, 4 heading columns.
        check(style, "# Ti‸tle\nbody text", &[down], "# Title\nbod‸y text");
        check(style, "# Title\nbody t‸ext", &[up], "# Titl‸e\nbody text");
        check(style, "# Ti‸tle\nbody text", &[down, up], "# Ti‸tle\nbody text");
    }
}

#[test]
fn the_goal_is_set_by_vertical_motion_and_cleared_by_the_rest() {
    assert_eq!(main_after(PLAIN, "on‸e\nt\nthree", &[down]).1, Some(Px(20.0)));
    assert_eq!(main_after(PLAIN, "on‸e\nt\nthree", &[down, down]).1, Some(Px(20.0)));
    assert_eq!(main_after(PLAIN, "on‸e\nt\nthree", &[down, end]).1, None);
    // "clears goal column when hitting the end of doc": the next move starts from where the caret is.
    assert_eq!(main_after(PLAIN, "one\ntwo\nth‸ree", &[down]), (Some(Assoc::Before), None));
    check(PLAIN, "one\ntwo\nth‸ree", &[down, up], "one\ntwo‸\nthree");
    check(PLAIN, "on‸e\ntwo\nthree", &[up, down], "one\n‸two\nthree");
}

#[test]
fn a_selection_collapses_to_its_end_and_moves_from_there() {
    check(PLAIN, "one\nt«wo\nth»ree\nfour", &[down], "one\ntwo\nthree\nfo‸ur");
    check(PLAIN, "one\nt»wo\nth«ree\nfour", &[down], "one\ntwo\nthree\nfo‸ur");
    check(PLAIN, "one\nt«wo\nth»ree\nfour", &[up], "o‸ne\ntwo\nthree\nfour");
}

#[test]
fn page_motion_moves_by_the_distance() {
    check(PLAIN, "o‸ne\ntwo\nthree\nfour\nfive", &[page_down], "one\ntwo\nthree\nf‸our\nfive");
    check(PLAIN, "one\ntwo\nthree\nf‸our\nfive", &[page_up], "o‸ne\ntwo\nthree\nfour\nfive");
    check(PLAIN, "o‸ne\ntwo\nthree", &[far_down], "one\ntwo\nthree‸");
    assert_eq!(main_after(PLAIN, "o‸ne\ntwo\nthree", &[far_down]).1, None);
}

#[test]
fn extending_vertically_keeps_the_anchor_and_the_goal() {
    check(PLAIN, "‸one\ntwo\nthree", &[select_down], "«one\n»two\nthree");
    check(PLAIN, "on‸e\ntwo\nthree", &[select_down], "on«e\ntw»o\nthree");
    check(PLAIN, "on‸e\nt\nthree", &[select_down, select_down], "on«e\nt\nth»ree");
    check(PLAIN, "one\nt‸wo", &[select_down], "one\nt«wo»");
    check(PLAIN, "one\ntwo\nth‸ree", &[select_down, select_up], "one\ntwo»\nth«ree");
    check(PLAIN, "one\ntwo\n‸three", &[select_up], "one\n»two\n«three");
    check(PLAIN, "one\ntwo\nt‸hree", &[select_up], "one\nt»wo\nt«hree");
    check(PLAIN, "one\nt\nthr‸ee", &[select_up, select_up], "one»\nt\nthr«ee");
    check(PLAIN, "on‸e\ntwo", &[select_up], "»on«e\ntwo");
    check(PLAIN, "on‸e\ntwo\nthree", &[select_up, select_down], "on«e\n»two\nthree");
    assert_eq!(main_after(PLAIN, "on‸e\nt\nthree", &[select_down]).1, Some(Px(20.0)));
    // "preserves assoc in wrapped text".
    check(NARROW, "‸dandelion dandelion dandelion", &[select_down, select_down], "«dandelion dandelion »dandelion");
}

#[test]
fn line_boundaries_are_the_visual_rows() {
    const ITEM: &str = "- dandelion dandelion dandelion";
    let at = |n: usize| format!("{}‸{}", &ITEM[..n], &ITEM[n..]);
    // ⌘→ stops at the row's end, on the earlier row; ⌘← at its start, on the later one.
    check(NARROW, &at(5), &[end], &at(12));
    assert_eq!(main_after(NARROW, &at(5), &[end]).0, Some(Assoc::Before));
    no_op(NARROW, &at(5), &[end], end);
    check(NARROW, &at(15), &[home], &at(12));
    assert_eq!(main_after(NARROW, &at(15), &[home]).0, Some(Assoc::After));
    no_op(NARROW, &at(15), &[home], home);
    check(NARROW, &at(15), &[home, end], &at(22));
    check(NARROW, &at(25), &[end], &at(31));
    // The first row starts after the bullet.
    check(NARROW, &at(5), &[home], &at(2));
    check(PLAIN, "- one\n- tw‸o", &[home], "- one\n- ‸two");
    // A caret with no side at a wrap point is on the earlier row.
    check(NARROW, &at(12), &[home], &at(2));
}

#[test]
fn selecting_to_a_line_boundary_moves_the_head() {
    check(NARROW, "- dandelion dan‸delion dandelion", &[select_home], "- dandelion »dan«delion dandelion");
    check(NARROW, "- dandelion dan‸delion dandelion", &[select_end], "- dandelion dan«delion »dandelion");
    assert_eq!(main_after(NARROW, "- dandelion dan‸delion dandelion", &[select_end]).0, Some(Assoc::Before));
    // A head at a wrap point looks into the range: here, the later row.
    check(NARROW, "- dandelion »dan«delion dandelion", &[select_end], "- dandelion dan«delion »dandelion");
}

#[test]
fn delete_to_line_boundary_deletes_to_the_rows_edge() {
    check(NARROW, "- dandelion dan‸delion dandelion", &[delete_back], "- dandelion ‸delion dandelion");
    check(NARROW, "- dandelion da‸ndelion dandelion", &[delete_forward], "- dandelion da‸dandelion");
    // At a wrap point with nothing to the boundary: the character across it.
    check(NARROW, "- dandelion da‸ndelion dandelion", &[home, delete_back], "- dandelion‸dandelion dandelion");
    check(NARROW, "- dan‸delion dandelion dandelion", &[end, delete_forward], "- dandelion ‸andelion dandelion");
    // At a hard line's edge: the line break, with the next line's hidden prefix.
    check(PLAIN, "one\n- ‸two", &[delete_back], "one‸two");
    check(PLAIN, "one‸\n- two", &[delete_forward], "one‸two");
    check(PLAIN, "a«bc»d", &[delete_back], "a‸d");
    no_op(PLAIN, "‸one", &[], delete_back);
    no_op(PLAIN, "one‸", &[], delete_forward);
    let state = state_of("one ‸two").reconfigure(Arc::new(Config { read_only: true, ..Config::default() }));
    assert!(delete_back(&state, &Grid::new(&state, PLAIN)).is_none());
}

#[test]
fn without_layout_motion_follows_hard_lines() {
    check(UNLAID, "- on‸e\n- two", &[down], "- one\n- tw‸o");
    check(UNLAID, "- one\n- t‸wo", &[up], "- o‸ne\n- two");
    check(UNLAID, "Title\n===\nbo‸dy", &[up], "Ti‸tle\n===\nbody");
    check(UNLAID, "on‸e\ntwo", &[up], "‸one\ntwo");
    check(UNLAID, "one\ntw‸o", &[down], "one\ntwo‸");
    assert_eq!(main_after(UNLAID, "on‸e\ntwo", &[down]).1, None);
    check(UNLAID, "- o‸ne\n- two", &[end], "- one‸\n- two");
    check(UNLAID, "- o‸ne\n- two", &[home], "- ‸one\n- two");
    check(UNLAID, "- o‸ne\n- two", &[delete_back], "- ‸ne\n- two");
}

/// One row down or up for a host's own caret ([`row_step`]) from the caret's place, shown as the other commands show
/// theirs.
#[track_caller]
fn stepped(style: Style, before: &str, forward: bool, goal: Option<f32>) -> String {
    let state = state_of(before);
    let at = state.selection().main().head();
    let step = row_step(&state, &Grid::new(&state, style), at, forward, goal.map(Px), false);
    marked(&state.update(TransactionSpec::select(crate::selection::Selection::cursor(step.at))).state())
}

#[test]
fn a_hosts_caret_on_a_rows_first_character_goes_one_row() {
    // Rows of ten: `dandelion `, `dandelion `, `dandelion`. The caret on a row's first character is on that row
    // (the block covers the character after it), whatever side a selection would give it: ↑ goes up exactly one row,
    // not two (to the end of the row above that, which is what a caret with no side did).
    let up = |before: &str| stepped(NARROW, before, false, None);
    let down = |before: &str| stepped(NARROW, before, true, None);
    assert_eq!(up("dandelion dandelion ‸dandelion"), "dandelion ‸dandelion dandelion");
    assert_eq!(up("dandelion ‸dandelion dandelion"), "‸dandelion dandelion dandelion");
    assert_eq!(down("dandelion ‸dandelion dandelion"), "dandelion dandelion ‸dandelion");
    assert_eq!(down("‸dandelion dandelion dandelion"), "dandelion ‸dandelion dandelion");
    // A character in is a row too.
    assert_eq!(up("dandelion dandelion d‸andelion"), "dandelion d‸andelion dandelion");
}

#[test]
fn a_hosts_step_past_a_rows_end_lands_on_its_last_character() {
    // Aiming 100 px across, past the end of a row (its last character is at 90): that last character, which is
    // the trailing space, not the start of the next row, which is where the scan answers.
    let step = |before: &str, forward: bool| stepped(NARROW, before, forward, Some(100.0));
    assert_eq!(step("dan‸delion dandelion dandelion", true), "dandelion dandelion‸ dandelion");
    assert_eq!(step("dandelion dandelion dan‸delion", false), "dandelion dandelion‸ dandelion");
    // The last row of a line has no next row: its end, which the host clamps to a character.
    assert_eq!(step("dandelion ‸dandelion dandelion", true), "dandelion dandelion dandelion‸");
}

#[test]
fn a_hosts_step_gives_back_the_goal_it_aimed_at_even_where_it_ran_out_of_rows() {
    let state = state_of("dandelion dandelion dan‸delion");
    let at = state.selection().main().head();
    let grid = Grid::new(&state, NARROW);
    // ↓ from the last row goes to the document's end and clears the editor's goal; the host keeps its own.
    let step = row_step(&state, &grid, at, true, None, false);
    assert_eq!((step.at, step.goal, step.opens), (29, Some(Px(30.0)), false));
    let again = row_step(&state, &grid, step.at, true, step.goal, false);
    assert_eq!((again.at, again.goal), (29, Some(Px(30.0))), "nowhere to go: it stays, aiming as before");
    // Up from there goes back across the rows to where it aimed.
    let back = row_step(&state, &grid, step.at, false, step.goal, false);
    assert_eq!(back.at, 13, "the second row, three characters in");
}
