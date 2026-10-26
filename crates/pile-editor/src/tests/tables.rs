//! The table grid (D17, E6; `e6/tables.md` §5): geometry, caret stops and motion, selection painting, horizontal
//! scroll, column resizing whose preview is what gets written, nested tables, source mode, input methods, and
//! Typora's table flow (row 137) with rows 71 and 72.

use std::rc::Rc;

use gpui::{EntityInputHandler, Modifiers, Pixels, Point, ScrollDelta, ScrollWheelEvent, point, px};
use pile_markdown::commands::layout::{Layout, Point as DocPoint};
use pile_markdown::commands::table::split_cells;
use pile_markdown::decoration::LineKind;
use pile_markdown::{Assoc, SelRange, Selection, ViewMode};

use super::{Harness, caret_x, caret_y, clipboard, ime};
use crate::layout::{BlockLayout, GridFrame, column_widths, grid_margin, row_chrome};
use crate::style::{CaretShape, CaretStyle, EditorStyle};

/// The laid-out block holding document position `pos`.
fn layout_at(h: &mut Harness, pos: usize) -> Rc<BlockLayout> {
    h.read(|ed| {
        let (i, _, _) = ed.state().syntax().block_at(pos).expect("a block");
        ed.view.laid.get(&i).cloned().expect("laid out")
    })
}

/// The grid of the table holding `pos` (the first in its block).
pub(super) fn grid_at(h: &mut Harness, pos: usize) -> GridFrame {
    layout_at(h, pos).grids.first().cloned().expect("a grid")
}

/// Column `c`'s left and right edges in window x, as scrolled now.
pub(super) fn column_x(h: &mut Harness, pos: usize, c: usize) -> (f32, f32) {
    let g = grid_at(h, pos);
    let left = h.read(|ed| ed.view.placement.unwrap().column_left) + g.left - g.scroll;
    (left + g.geometry.xs[c], left + g.geometry.xs[c + 1])
}

/// A window point in column `c` of the row holding `pos`, at its middle.
fn in_column(h: &mut Harness, pos: usize, c: usize) -> Point<Pixels> {
    let (l, r) = column_x(h, pos, c);
    point(px((l + r) / 2.0), px(caret_y(h.caret(pos, Assoc::After))))
}

/// The window point on border `b` (column `b`'s left rule) at the row holding `pos`.
fn on_border(h: &mut Harness, pos: usize, b: usize) -> Point<Pixels> {
    let (x, _) = column_x(h, pos, b);
    point(px(x + 0.5), px(caret_y(h.caret(pos, Assoc::After))))
}

/// Every cell's content range in `doc`, by the split every table command uses.
fn contents(doc: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in doc.split_inclusive('\n') {
        let text = line.trim_end_matches('\n');
        let prefix = text.len() - text.trim_start_matches(['>', ' ']).len();
        if let Some(split) = split_cells(&text[prefix..]) {
            out.extend(split.cells.iter().map(|c| at + prefix + c.content.start..at + prefix + c.content.end));
        }
        at += line.len();
    }
    out
}

fn line_height(h: &mut Harness) -> f32 {
    h.read(|ed| f32::from(ed.style.cell_line_height()))
}

fn wheel_at(h: &mut Harness, p: Point<Pixels>, dx: f32, dy: f32) {
    h.event(ScrollWheelEvent { position: p, delta: ScrollDelta::Pixels(point(px(dx), px(dy))), ..Default::default() });
}

fn drag_border(h: &mut Harness, from: Point<Pixels>, dx: f32) -> GridFrame {
    h.down(from, 1, Modifiers::default());
    let to = point(from.x + px(dx), from.y);
    h.drag_to(to);
    let during = grid_at(h, 0);
    h.up(to, 1);
    during
}

// --- Geometry (`e6/tables.md` §4.1, §4.3). ---

#[test]
fn grid_row_is_one_unit_and_delimiter_collapses() {
    let doc = "| a | b |\n| - | - |\n| c | d |\n| e | f |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let layout = layout_at(&mut h, 0);
    assert_eq!(layout.grids.len(), 1);
    let g = &layout.grids[0];
    assert_eq!(g.units, 0..4);
    assert_eq!(layout.slots[1].height, 0.0, "the delimiter row takes no height");
    let lh = line_height(&mut h);
    let chrome = h.read(|ed| row_chrome(&ed.style));
    for i in [0, 2, 3] {
        let unit = layout.slots[i].unit.as_ref().expect("laid out");
        assert_eq!(unit.row.as_ref().expect("a grid row").cells.len(), 2);
        assert_eq!(layout.slots[i].height, lh + chrome, "row {i} is one line of cells");
    }
    let rows: f32 = (0..4).map(|i| layout.slots[i].height).sum();
    assert_eq!(g.bottom - g.top, rows + 1.0, "the outline holds the rows and the top rule");
    let margin = h.read(|ed| grid_margin(&ed.style));
    assert_eq!(g.top, margin);
}

#[test]
fn content_sizing() {
    // The pure rule first: maxima that fit fill the width in proportion; minima that fit share the rest by how
    // much more each wants; minima that don't fit stay and scroll.
    assert_eq!(column_widths(&[50., 50.], &[100., 200.], &[3, 3], 600., 40.), vec![200., 400.]);
    let w = column_widths(&[50., 50.], &[400., 600.], &[3, 3], 500., 40.);
    assert_eq!(w.iter().sum::<f32>(), 500.);
    assert!((w[0] - 206.).abs() <= 1.0 && (w[1] - 294.).abs() <= 1.0, "{w:?}");
    assert_eq!(column_widths(&[300., 300.], &[400., 600.], &[3, 3], 500., 40.), vec![300., 300.]);

    let doc = "| Name | Kind | Notes |\n| --- | --- | --- |\n| pile | app | A long sentence that keeps going to see how a table cell wraps text when it is much longer than the other cells in its row. |\n| last | x | y |\n";
    let mut h = Harness::new(doc, 600., 600.);
    let layout = layout_at(&mut h, 0);
    let g = &layout.grids[0].geometry;
    assert_eq!(g.content_width, g.view, "the table fills the column");
    assert_eq!(g.widths().iter().sum::<f32>(), g.view - 1.0);
    assert!(g.widths()[2] > g.widths()[0], "the long column is the wide one: {:?}", g.widths());
    let lh = line_height(&mut h);
    let chrome = h.read(|ed| row_chrome(&ed.style));
    assert!(layout.slots[2].height >= 2.0 * lh + chrome, "the long cell wraps and its row grows");
    assert_eq!(layout.slots[0].height, lh + chrome, "the header keeps one line");
    assert_eq!(layout.slots[3].height, lh + chrome, "so does the short row");
}

#[test]
fn widths_ignore_reveal() {
    let doc = "| a | **bold** |\n|---|---|\n| c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let before = grid_at(&mut h, 0).geometry;
    h.select(Selection::cursor(doc.find("bold").unwrap() + 1));
    assert!(!h.read(|ed| ed.reveal.spans().is_empty()), "the markers show");
    let after = grid_at(&mut h, 0).geometry;
    assert_eq!(before.xs, after.xs, "the columns don't move when the caret enters a cell");
}

#[test]
fn proportional_from_dash_runs() {
    let doc = "| a | b |\n|---|------|\n| c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let g = grid_at(&mut h, 0).geometry;
    assert!(g.proportional);
    let w = g.widths();
    assert!((w[1] - 2.0 * w[0]).abs() <= 1.5, "1:2 by the dashes: {w:?}");
}

#[test]
fn estimate_close_to_measure() {
    // §4.4: the oracle's cell-aware estimate of a table before it is laid out, against its measured height.
    let long = "word ".repeat(40);
    let doc = format!("| a | b | c |\n|---|---|---|\n| {long} | x | y |\n| p | {long} | r |\n| 1 | 2 | 3 |\n");
    let mut h = Harness::new(&doc, 600., 800.);
    let (estimate, measured) = h.read(|ed| {
        let (start, block) = ed.state().syntax().block(0).unwrap();
        (ed.view.oracle.estimate(ed.state().doc(), start, block), ed.view.heights.height(0))
    });
    let ratio = estimate / measured;
    assert!((0.7..=1.4).contains(&ratio), "estimate {estimate} vs measured {measured}");
}

// --- Caret stops, hit-testing and motion (§4.2, §4.5). ---

#[test]
fn empty_cells_have_a_caret_stop() {
    let doc = "|a||b|\n|-|-|-|\n";
    let mut h = Harness::new(doc, 600., 400.);
    let p = in_column(&mut h, 1, 1);
    h.click(p, 1);
    assert_eq!(h.head(), 3, "the empty middle cell's stop");
    h.select(Selection::cursor(1));
    let mut seen = Vec::new();
    for _ in 0..3 {
        h.press("right");
        seen.push(h.head());
    }
    assert_eq!(seen, [2, 3, 4], "a's end, the empty cell, b's start");
}

#[test]
fn caret_never_stands_in_a_gap() {
    let doc = "| a | **b** |  |\n|---|---|---|\n|c|d||\n";
    let mut h = Harness::new(doc, 600., 400.);
    let cells = contents(doc);
    let rows: Vec<std::ops::Range<usize>> = [0, 2].iter().map(|&n| {
        let start: usize = doc.split_inclusive('\n').take(n).map(str::len).sum();
        start..start + doc.split('\n').nth(n).unwrap().len()
    }).collect();
    let bad = h.read(|ed| {
        let layout = ed.doc_layout();
        let mut bad = Vec::new();
        for row in &rows {
            for pos in row.start..=row.end {
                for assoc in [Assoc::Before, Assoc::After] {
                    let Some(r) = layout.coords_at(pos, assoc) else { continue };
                    let (hit, _) = layout.pos_at(DocPoint { x: r.left, y: r.mid_y() }, None);
                    if !cells.iter().any(|c| c.start <= hit && hit <= c.end) {
                        bad.push((pos, assoc, hit));
                    }
                }
            }
        }
        bad
    });
    assert!(bad.is_empty(), "positions whose caret lands outside every cell: {bad:?}");
}

#[test]
fn arrows_cross_cells_not_pipes() {
    let doc = "| a | b |\n| - | - |\n| c | d |";
    let mut h = Harness::new(doc, 600., 400.);
    let (a, b, c) = (doc.find('a').unwrap(), doc.find('b').unwrap(), doc.find('c').unwrap());
    h.select(Selection::cursor(a + 1));
    h.press("right");
    assert_eq!(h.head(), b);
    h.press("left");
    assert_eq!(h.head(), a + 1);
    h.select(Selection::cursor(b + 1));
    h.press("right");
    assert_eq!(h.head(), c, "from the last cell to the next row's first");
}

#[test]
fn vertical_motion_keeps_the_column() {
    let long = "two three four five six seven eight nine ten eleven twelve thirteen fourteen";
    let doc = format!("A paragraph of plain text above the table\n\n| a | b | c |\n|---|---|---|\n| one | {long} | x |\n| p | q | r |\n");
    let mut h = Harness::new(&doc, 520., 600.);
    let b = doc.find("| b").unwrap() + 2;
    let goal = in_column(&mut h, b, 1);
    let start = doc.find("plain").unwrap();
    let y = caret_y(h.caret(start, Assoc::After));
    h.click(point(goal.x, px(y)), 1);
    let middle = doc.find("two").unwrap()..doc.find(" | x").unwrap();
    let q = doc.find('q').unwrap();
    let header = doc.find("| a").unwrap();
    let mut visits = Vec::new();
    for _ in 0..12 {
        h.press("down");
        let head = h.head();
        if head >= header {
            visits.push(head);
        }
        if (q..=q + 1).contains(&head) {
            break;
        }
    }
    assert!((b..=b + 1).contains(&visits[0]), "into the header's column 2: {visits:?}");
    let in_middle: Vec<usize> = visits.iter().copied().filter(|p| middle.start <= *p && *p <= middle.end).collect();
    assert!(in_middle.len() >= 2, "the wrapped cell's rows one by one: {visits:?}");
    assert!(in_middle.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(visits.len(), in_middle.len() + 2, "nothing but column 2 on the way: {visits:?}");
    assert!((q..=q + 1).contains(visits.last().unwrap()), "then the next row's same column: {visits:?}");
    let mut back = Vec::new();
    for _ in 0..visits.len() - 1 {
        h.press("up");
        back.push(h.head());
    }
    assert!((b..=b + 1).contains(back.last().unwrap()), "↑ mirrors it: {back:?}");
    assert!(back.iter().filter(|p| middle.contains(p)).count() >= 2, "{back:?}");
}

#[test]
fn align_offsets_match_paint() {
    let doc = "| a | center | right |\n|---|:---:|---:|\n| x | yy | zz |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let layout = layout_at(&mut h, 0);
    let left = h.read(|ed| ed.view.placement.unwrap().column_left) + layout.grids[0].left;
    let row = layout.slots[2].unit.as_ref().unwrap().row.as_ref().unwrap();
    let zz = doc.rfind("zz").unwrap();
    let (rx, right) = (row.cells[2].x, &row.cells[2].unit);
    let end = caret_x(h.caret(zz + 2, Assoc::Before));
    assert!((end - (left + rx + right.inset + right.align_width)).abs() < 0.6, "right: the text ends at the cell's right edge");
    let yy = doc.rfind("yy").unwrap();
    let (cx, center) = (row.cells[1].x, &row.cells[1].unit);
    let (s, e) = (caret_x(h.caret(yy, Assoc::After)), caret_x(h.caret(yy + 2, Assoc::Before)));
    let mid = left + cx + center.inset + center.align_width / 2.0;
    assert!(((s + e) / 2.0 - mid).abs() < 0.6, "center: the text's middle is the cell's: {s} {e} {mid}");
}

#[test]
fn copy_from_grid_is_source() {
    // Row 72: what a selection across the grid copies is the source bytes, pipes and all.
    let doc = "| Name | Kind |\n| --- | --- |\n| pile | app |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let from = h.point_at(doc.find("ame").unwrap());
    let to = h.point_at(doc.find("app").unwrap() + 1);
    h.down(from, 1, Modifiers::default());
    h.drag_to(to);
    h.up(to, 1);
    let main = h.main();
    assert!(main.to() > doc.find("pile").unwrap(), "the drag selects into the body");
    h.press("cmd-c");
    assert_eq!(clipboard(&mut h).as_deref(), Some(&doc[main.from()..main.to()]));
    assert!(clipboard(&mut h).unwrap().contains("| --- |"), "the delimiter row comes along");
}

#[test]
fn a_selection_across_cells_paints_in_each_cell() {
    let doc = "| aa | bb | cc |\n|---|---|---|\n";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::single(SelRange::range(doc.find("aa").unwrap() + 1, doc.find("cc").unwrap() + 1)));
    let colour = h.read(|ed| ed.style.selection);
    let quads = h.quads_with(colour);
    assert_eq!(quads.len(), 3, "a piece per covered cell: {quads:?}");
    for (c, q) in quads.iter().enumerate() {
        let (l, r) = column_x(&mut h, 0, c);
        assert!(q.origin.x >= l && q.origin.x + q.size.width <= r, "piece {c} inside its column");
    }
}

#[test]
fn delete_at_any_cell_end_keeps_pipes_and_cut_clears_per_cell() {
    let doc = "| ab | cd |\n|---|---|\n";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(doc.find('b').unwrap() + 1));
    h.press("delete");
    assert_eq!(h.text(), doc, "⌦ at a cell's end stays in the cell");
    let (from, to) = (doc.find('b').unwrap(), doc.find('c').unwrap() + 1);
    h.select(Selection::single(SelRange::range(from, to)));
    h.press("cmd-x");
    assert_eq!(clipboard(&mut h).as_deref(), Some(&doc[from..to]), "the clipboard has the source");
    let header = h.text().lines().next().unwrap().to_string();
    assert_eq!(header.matches('|').count(), 3, "every pipe stays: {header:?}");
    assert!(header.contains('a') && header.contains('d') && !header.contains('b') && !header.contains('c'), "{header:?}");
}

#[test]
fn width_change_relays_only_rows_on_screen() {
    // §4.3: a keystroke that moves a table's widths relays the rows on screen; the rest go stale, keeping their
    // heights, and re-lay at the new widths when they come on screen, with nothing on screen moving.
    let rows: String = (0..60).map(|r| format!("| r{r} | row {r}: a note with some words in it | x |\n")).collect();
    let doc = format!("| a | b | c |\n|---|---|---|\n{rows}");
    let mut h = Harness::new(&doc, 600., 400.);
    let at = doc.find("row 1: a note with some words in it").unwrap() + "row 1: a note with some words in it".len();
    h.select(Selection::cursor(at));
    let before = grid_at(&mut h, 0).geometry;
    for _ in 0..40 {
        h.input(" more");
        if grid_at(&mut h, 0).geometry.xs != before.xs {
            break;
        }
    }
    let layout = layout_at(&mut h, 0);
    let g = layout.grids[0].clone();
    assert_ne!(g.geometry.xs, before.xs, "the typing moved the widths");
    let screen = h.read(|ed| ed.view.placement.unwrap().visible());
    let stale: Vec<usize> = g.units.clone().filter(|&i| layout.slots[i].stale).collect();
    assert!(!stale.is_empty(), "rows in the over-render margin went stale");
    for &i in &stale {
        let s = &layout.slots[i];
        assert!(s.unit.is_none() && s.top >= screen.end, "row {i} is off screen and not laid out");
    }
    for i in g.units.clone().filter(|&i| layout.slots[i].top + layout.slots[i].height <= screen.end && layout.slots[i].height > 0.0) {
        assert!(layout.slots[i].unit.is_some(), "row {i} on screen is laid out at the new widths");
    }
    // Scroll the first stale row onto the screen: it shows at the new widths, and the view moved by the wheel only.
    let first = stale[0];
    let top_before = h.read(|ed| ed.scroll_top());
    let dy = layout.slots[first].top - screen.start + 10.0;
    let center = h.read(|ed| ed.bounds().unwrap().center());
    wheel_at(&mut h, center, 0.0, -dy);
    assert!((h.read(|ed| ed.scroll_top()) - top_before - dy).abs() < 1.0, "the anchored view moved by the wheel's distance only");
    let layout = layout_at(&mut h, 0);
    let slot = &layout.slots[first];
    assert!(!slot.stale, "laid out once on screen");
    let row = slot.unit.as_ref().expect("laid out").row.as_ref().expect("a grid row");
    let xs = &layout.grids[0].geometry.xs;
    assert_eq!(row.cells.iter().map(|c| c.x).collect::<Vec<_>>(), xs[..row.cells.len()].to_vec(), "at the new widths");
    let pos = doc.find(&format!("| r{} ", first - 2)).unwrap() + 2;
    let y = caret_y(h.caret(pos, Assoc::After));
    h.frame();
    assert_eq!(caret_y(h.caret(pos, Assoc::After)), y, "nothing jumps after the relayout");
}

// --- Horizontal scroll (row 71, §4.6). ---

pub(super) fn thirty_columns() -> String {
    let header: String = (1..=30).map(|i| format!("| c{i} ")).collect::<String>() + "|";
    let delimiter = "| --- ".repeat(30) + "|";
    let row = "| word ".repeat(30) + "|";
    format!("{header}\n{delimiter}\n{row}\n")
}

#[test]
fn thirty_columns_scroll_sideways() {
    let doc = thirty_columns();
    let mut h = Harness::new(&doc, 700., 500.);
    let g = grid_at(&mut h, 0);
    assert!(g.geometry.content_width > g.geometry.view, "30 columns don't fit in 700 px");
    let first = doc.find("word").unwrap();
    h.select(Selection::cursor(first));
    for _ in 0..29 {
        h.press("tab");
    }
    let last = doc.rfind("word").unwrap();
    assert_eq!((h.main().from(), h.main().to()), (last, last + 4), "Tab selects the last column's text");
    let g = grid_at(&mut h, 0);
    assert!(g.scroll > 0.0, "the table scrolled to the last column");
    let (l, r) = column_x(&mut h, 0, 29);
    let view = h.read(|ed| ed.view.placement.unwrap().column_left) + g.left;
    assert!(l >= view - 0.5 && r <= view + g.geometry.view + 0.5, "column 29 in view: {l}..{r}");
    h.press("shift-tab");
    assert_eq!(h.main().to(), doc[..last].rfind("word").unwrap() + 4, "⇧Tab works there");
    h.press("tab tab");
    let rows = h.text().lines().count();
    assert_eq!(rows, 4, "Tab in the last cell adds a row");
    assert_eq!(grid_at(&mut h, 0).scroll, 0.0, "the new row's first cell: back to x = 0");
    h.press("shift-tab");
    assert!(grid_at(&mut h, 0).scroll > 0.0);
    h.press("cmd-enter");
    assert_eq!(h.text().lines().count(), 5, "⌘Enter adds a row from the last column");
    assert_eq!(grid_at(&mut h, 0).scroll, 0.0);
}

#[test]
fn a_block_caret_reaching_past_a_scrolled_tables_edge_is_clipped_to_its_viewport() {
    let doc = thirty_columns();
    let caret = CaretStyle { shape: CaretShape::Block, ..EditorStyle::default().caret };
    let mut h = Harness::with_style(&doc, 700., 500., EditorStyle { max_width: None, caret, ..EditorStyle::default() });
    // The end of the first body row's 20th cell, scrolled to 2 px inside the viewport's right edge: the block, a
    // `0` wide, reaches past it.
    let end = doc.find("\n| word").unwrap() + 1 + 7 * 19 + 6;
    h.select(Selection::single(SelRange::cursor(end).with_assoc(Some(Assoc::Before))));
    let g = grid_at(&mut h, 0);
    let right = h.read(|ed| ed.view.placement.unwrap().column_left) + g.left + g.geometry.view;
    let x = caret_x(h.caret(end, Assoc::Before));
    let over = point(px(right - 50.), px(caret_y(h.caret(end, Assoc::Before))));
    wheel_at(&mut h, over, -(x - (right - 2.0)), 0.0);
    let x = caret_x(h.caret(end, Assoc::Before));
    assert!((x - (right - 2.0)).abs() < 0.5, "the cell's end at {x}, the edge at {right}");
    let quads: Vec<(f32, f32)> = h.with_window(|editor, window, cx| {
        let scale = window.scale_factor();
        let background: gpui::Background = editor.read(cx).style.caret.color.into();
        window
            .painted_quads()
            .into_iter()
            .filter(|q| q.background == background)
            .map(|q| ((q.bounds.origin.x + q.bounds.size.width).as_f32() / scale, (q.content_mask.bounds.origin.x + q.content_mask.bounds.size.width).as_f32() / scale))
            .collect()
    });
    assert_eq!(quads.len(), 1, "{quads:?}");
    let (quad_right, mask_right) = quads[0];
    assert!(quad_right > right + 1.0, "the block reaches past the edge: {quad_right} vs {right}");
    assert!(mask_right <= right + 0.01, "and is clipped to the viewport: {mask_right} vs {right}");
}

#[test]
fn horizontal_wheel_scrolls_the_table_only() {
    let doc = thirty_columns() + &"\nA paragraph below.\n".repeat(60);
    let mut h = Harness::new(&doc, 700., 400.);
    let over = in_column(&mut h, doc.find("word").unwrap(), 2);
    wheel_at(&mut h, over, -120.0, 0.0);
    assert_eq!(grid_at(&mut h, 0).scroll, 120.0, "the x delta scrolls the table");
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0, "not the page");
    let below = point(over.x, over.y + px(200.));
    wheel_at(&mut h, below, -120.0, 0.0);
    assert_eq!(grid_at(&mut h, 0).scroll, 120.0, "an x delta off the table moves nothing");
    wheel_at(&mut h, over, 0.0, -100.0);
    assert!(h.read(|ed| ed.scroll_top()) > 0.0, "the y delta scrolls the page");
    assert_eq!(grid_at(&mut h, 0).scroll, 120.0);
}

#[test]
fn a_new_document_opens_its_tables_unscrolled_and_drops_a_drag() {
    // Block ids start again with each parse: the old page's scroll and drag mustn't land on the new page's table.
    let doc = thirty_columns() + &"\nA paragraph below.\n".repeat(60);
    let mut h = Harness::new(&doc, 700., 400.);
    let over = in_column(&mut h, doc.find("word").unwrap(), 2);
    wheel_at(&mut h, over, -120.0, 0.0);
    assert_eq!(grid_at(&mut h, 0).scroll, 120.0);
    let p = on_border(&mut h, doc.find("word").unwrap(), 3);
    h.down(p, 1, Modifiers::default());
    assert!(h.read(|ed| ed.column_drag.is_some()), "a drag started");
    h.update(|ed, cx| ed.set_document(pile_markdown::Text::from(doc.as_str()), Selection::cursor(0), cx));
    assert_eq!(grid_at(&mut h, 0).scroll, 0.0, "the new page's table opens at its start");
    assert!(h.read(|ed| ed.column_drag.is_none() && ed.view.table_scroll.is_empty()));
}

// --- Resizing (D17, §4.7). ---

const RESIZE: &str = "| aa | bb | cc |\n|----|----|----|\n| 1 | 2 | 3 |\n\npara\n";

#[test]
fn resize_writes_only_the_delimiter_row() {
    let mut h = Harness::new(RESIZE, 600., 400.);
    let before = grid_at(&mut h, 0).geometry.widths();
    let p = on_border(&mut h, 2, 1);
    drag_border(&mut h, p, 80.0);
    let text = h.text();
    let (old, new): (Vec<&str>, Vec<&str>) = (RESIZE.lines().collect(), text.lines().collect());
    assert_eq!(old.len(), new.len());
    let changed: Vec<usize> = (0..old.len()).filter(|&i| old[i] != new[i]).collect();
    assert_eq!(changed, [1], "only the delimiter row: {text:?}");
    let after = grid_at(&mut h, 0).geometry;
    assert!(after.proportional);
    assert!(after.widths()[0] > before[0] + 40.0, "{:?} -> {:?}", before, after.widths());
    h.press("cmd-z");
    assert_eq!(h.text(), RESIZE, "⌘Z takes it back");
}

#[test]
fn resize_preview_equals_release() {
    let mut h = Harness::new(RESIZE, 600., 400.);
    let p = on_border(&mut h, 2, 2);
    let during = drag_border(&mut h, p, -60.0);
    let after = grid_at(&mut h, 0);
    assert_ne!(h.text(), RESIZE);
    assert_eq!(during.geometry.xs, after.geometry.xs, "nothing moves when the button goes up");
}

#[test]
fn resize_with_caret_elsewhere() {
    let mut h = Harness::new(RESIZE, 600., 400.);
    let para = RESIZE.find("para").unwrap();
    h.select(Selection::cursor(para + 2));
    let p = on_border(&mut h, 2, 1);
    drag_border(&mut h, p, 50.0);
    let runs = grid_at(&mut h, 0).geometry.runs.clone();
    assert!(runs.windows(2).any(|w| w[0] != w[1]), "the table's runs change: {runs:?}");
    assert_eq!(h.head(), para + 2 + (h.text().len() - RESIZE.len()), "the caret stays in the paragraph");
}

#[test]
fn fit_and_reset() {
    let doc = "| a | a much longer header text |\n|---|---|\n| b | c |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let max0 = grid_at(&mut h, 0).geometry.max[0];
    let p = on_border(&mut h, 2, 1);
    h.click(p, 2);
    let g = grid_at(&mut h, 0).geometry;
    assert!(g.proportional, "{:?}", h.text());
    assert!((g.widths()[0] - max0).abs() <= 0.05 * g.view, "column 0 fits its content: {} vs {max0}", g.widths()[0]);
    let done = h.text();
    h.update(|ed, cx| {
        ed.reset_table_widths(2, cx);
    });
    assert_ne!(h.text(), done);
    let g = grid_at(&mut h, 0).geometry;
    assert!(!g.proportional, "equal runs again: content sizing");
    assert!(g.runs.windows(2).all(|w| w[0] == w[1]));
}

// --- Nesting, modes, input methods (§0.7, §4.9, §4.5). ---

#[test]
fn nested_table_is_a_grid() {
    let doc = "> | a | b |\n> |---|---|\n> | c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let g = grid_at(&mut h, 0);
    let indent = h.read(|ed| f32::from(ed.style.indent));
    assert_eq!(g.left, indent, "inset by the quote");
    assert_eq!(g.geometry.view, h.read(|ed| ed.view.placement.unwrap().column_width) - indent);
    let c = doc.find('c').unwrap();
    let p = in_column(&mut h, c, 0);
    h.click(p, 1);
    assert!((c..=c + 1).contains(&h.head()), "a click lands in the cell");
}

#[test]
fn source_mode_shows_table_source() {
    let doc = "| a | b |\n|---|---|\n| c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let sel = Selection::single(SelRange::range(doc.find('a').unwrap(), doc.find('d').unwrap()));
    h.select(sel.clone());
    h.update(|ed, cx| ed.set_view_mode(ViewMode::Source, EditorStyle { max_width: None, ..EditorStyle::default() }, cx));
    let layout = layout_at(&mut h, 0);
    assert!(layout.grids.is_empty(), "no grid in source");
    assert!(layout.slots[1].height > 0.0, "the delimiter row shows");
    assert_eq!(layout.slots[0].unit.as_ref().unwrap().display.style().kind, LineKind::Table);
    assert_eq!(h.main(), sel.main(), "the selection is kept");
    h.update(|ed, cx| ed.set_view_mode(ViewMode::Page, EditorStyle { max_width: None, ..EditorStyle::default() }, cx));
    assert_eq!(layout_at(&mut h, 0).grids.len(), 1);
    assert_eq!((h.main().from(), h.main().to()), (sel.main().from(), sel.main().to()), "and back");
}

#[test]
fn ime_in_a_cell() {
    let doc = "| a | b | c |\n|---|---|---|\n";
    let mut h = Harness::new(doc, 600., 400.);
    let b = doc.find('b').unwrap();
    h.select(Selection::cursor(b + 1));
    let depth = h.read(|ed| ed.state().history().undo_depth());
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "にほん", None, w, cx));
    let marked = h.read(|ed| ed.marked_range()).expect("composing");
    let utf16 = h.read(|ed| {
        let doc = ed.text();
        doc.byte_to_utf16(marked.start)..doc.byte_to_utf16(marked.end)
    });
    let editor = h.editor.clone();
    let bounds = h
        .with_window(|_, window, cx| editor.update(cx, |ed, cx| ed.bounds_for_range(utf16, gpui::Bounds::default(), window, cx)))
        .expect("on screen");
    let (l, r) = column_x(&mut h, 0, 1);
    assert!(f32::from(bounds.origin.x) >= l && f32::from(bounds.origin.x + bounds.size.width) <= r, "inside the cell: {bounds:?} in {l}..{r}");
    ime(&mut h, |ed, w, cx| ed.replace_text_in_range(None, "日本", w, cx));
    assert_eq!(h.text().lines().next().unwrap(), "| a | b日本 | c |");
    assert_eq!(h.read(|ed| ed.state().history().undo_depth()), depth + 1, "the commit is one step");
    let head = h.head();
    let (l, r) = column_x(&mut h, 0, 1);
    let x = caret_x(h.caret(head, Assoc::Before));
    assert!(l < x && x < r, "the caret stays in the cell");

    // A composition over a selection across cells starts in one cell, the others cleared, the pipes kept.
    let text = h.text();
    let (from, to) = (text.find('a').unwrap(), text.find('c').unwrap() + 1);
    h.select(Selection::single(SelRange::range(from, to)));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "か", None, w, cx));
    let header = h.text().lines().next().unwrap().to_string();
    assert_eq!(header.matches('|').count(), 4, "{header:?}");
    let marked = h.read(|ed| ed.marked_range()).expect("composing");
    assert!(!h.text()[marked].contains('|'), "the marked text doesn't cross a pipe");
}

// --- Typora's table flow (row 137, `hands.md` §4). ---

#[test]
fn typora_table_flow() {
    let mut h = Harness::new("Table test\n\n", 700., 600.);
    h.select(Selection::cursor(12));
    h.press("alt-cmd-t");
    let empty = "|      |      |      |";
    assert_eq!(h.text(), format!("Table test\n\n{empty}\n| ---- | ---- | ---- |\n{empty}\n{empty}\n{empty}"));
    assert_eq!(layout_at(&mut h, 12).grids.len(), 1, "a grid at once");
    h.input("Name");
    h.press("tab");
    h.input("Kind");
    h.press("tab");
    h.input("Notes");
    h.press("tab");
    h.input("pile");
    h.press("tab");
    h.input("app");
    h.press("tab");
    let long = "A long sentence that keeps going to see how a table cell wraps text when it is much longer than the other cells in its row.";
    h.input(long);
    let lines: Vec<String> = h.text().lines().map(str::to_string).collect();
    assert!(lines[2].contains("Name") && lines[2].contains("Kind") && lines[2].contains("Notes"), "{lines:?}");
    assert_eq!(lines[3], "| ---- | ---- | ---- |", "the delimiter row is untouched");
    assert!(lines[4].contains("pile") && lines[4].contains("app") && lines[4].contains(long));
    assert_eq!(lines[5], empty, "rows nobody touched aren't re-padded");
    h.press("shift-tab");
    let text = h.text();
    let app = text.find("app").unwrap();
    assert_eq!((h.main().from(), h.main().to()), (app, app + 3), "⇧Tab selects the cell's text");
    // The long sentence wraps and its row grows; its neighbours keep one line.
    let layout = layout_at(&mut h, app);
    let g = &layout.grids[0];
    let heights: Vec<f32> = g.units.clone().map(|i| layout.slots[i].height).collect();
    assert!(heights[2] > heights[0] && heights[2] > heights[3], "{heights:?}");
    // ⌘Return adds a row below, the caret in its first cell.
    h.press("cmd-enter");
    let lines: Vec<String> = h.text().lines().map(str::to_string).collect();
    assert_eq!(lines.len(), 8, "{lines:?}");
    assert_eq!(lines[5].matches('|').count(), 4);
    assert!(lines[5].trim_matches(['|', ' ']).is_empty(), "the new row is empty: {:?}", lines[5]);
    let head = h.head();
    let row5: usize = h.text().split_inclusive('\n').take(5).map(str::len).sum();
    assert!(head > row5 && head < row5 + 4, "in the new row's first cell");
    h.input("last");
    // Add Column After puts the caret in the new column on the same row.
    let kind = h.text().find("Kind").unwrap();
    h.select(Selection::cursor(kind + 1));
    h.update(|ed, cx| {
        let spec = pile_markdown::commands::table::insert_column(ed.state(), true);
        ed.dispatch(spec, cx);
    });
    let text = h.text();
    let header = text.lines().nth(2).unwrap();
    assert_eq!(header.matches('|').count(), 5, "{header:?}");
    let head = h.head();
    assert!(head > text.find("Kind").unwrap() + 4 && head < text.find("Notes").unwrap(), "the caret in the new column");
    h.input("NEW");
    assert!(h.text().lines().nth(2).unwrap().contains("NEW"));
    // Return in the last row leaves the table.
    let end = h.text().trim_end().len();
    h.select(Selection::cursor(end - 2));
    h.press("enter");
    h.input("afterEnter");
    let text = h.text();
    assert!(text.ends_with("afterEnter"), "{text:?}");
    let last_row = text.lines().rev().find(|l| l.starts_with('|')).unwrap();
    assert_eq!(last_row.matches('|').count(), 5, "the table is intact: {text:?}");
    assert_eq!(layout_at(&mut h, 12).grids.len(), 1);
}
