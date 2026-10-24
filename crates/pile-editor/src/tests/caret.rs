//! The caret's size and place in each context (`e7/caret.md`): both shapes are the line's text height (its font's
//! ascent plus descent) centred in the row, on a heading, body, code, a table cell, beside a script atom and on a
//! line a tall formula raised; the bar keeps one width unless the style scales it; a block is a solid cell over the
//! next grapheme, and one `0` of the line's font wide where nothing follows (a line's end, an empty line). The
//! block redraws its grapheme as shaped (combining marks at their height, a ligature's letter alone, private
//! mode's disguise), and a header cell's end is a `0` of the header's weight.

use std::rc::Rc;

use gpui::{Bounds, FontWeight, GlyphId, TextRun, px};
use pile_markdown::decoration::LineKind;
use pile_markdown::{Assoc, SelRange, Selection};

use super::Harness;
use crate::layout::CaretBox;
use crate::style::{CaretShape, CaretStyle, EditorStyle};

/// Every context on one page (`tests/fixtures/caret.md`, also the snapshot example's `caret-*.png`).
const DOC: &str = include_str!("../../tests/fixtures/caret.md");

fn at(s: &str, k: usize) -> usize {
    DOC.find(s).unwrap() + k
}

/// Where nothing follows the caret on its row.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Grapheme,
    Nothing,
}

/// Each context: its name, the caret, the kind whose font the line is shaped in, and what follows the caret.
fn contexts() -> Vec<(&'static str, usize, Assoc, LineKind, Next)> {
    use Next::*;
    let code = LineKind::Code { fenced: true };
    let body = LineKind::Paragraph;
    vec![
        ("h1", at("Heading one", 3), Assoc::After, LineKind::Heading(1), Grapheme),
        ("h1 end", at("Heading one", 11), Assoc::Before, LineKind::Heading(1), Nothing),
        ("h2", at("Heading two", 3), Assoc::After, LineKind::Heading(2), Grapheme),
        ("h3 end", at("Heading three", 13), Assoc::Before, LineKind::Heading(3), Nothing),
        ("body", at("Body", 2), Assoc::After, body, Grapheme),
        ("body end", at(" here", 5), Assoc::Before, body, Nothing),
        ("inline code", at("`code`", 2), Assoc::After, body, Grapheme),
        ("empty line", at(" here", 7), Assoc::After, LineKind::Blank, Nothing),
        ("code", at("code line", 2), Assoc::After, code, Grapheme),
        ("code end", at("code line", 9), Assoc::Before, code, Nothing),
        ("cell", at("cell", 2), Assoc::After, body, Grapheme),
        ("cell end", at("cell", 4), Assoc::Before, body, Nothing),
        ("beside sup", at(" and H", 1), Assoc::After, body, Grapheme),
        ("raised", at("raised", 2), Assoc::After, body, Grapheme),
        ("raised end", at("line end", 8), Assoc::Before, body, Nothing),
    ]
}

/// Frames until every formula asked for has rendered, so the raised line has its height.
fn settle(h: &mut Harness) {
    for _ in 0..50 {
        h.frame();
        if h.read(|ed| ed.math_idle()) {
            h.frame();
            if h.read(|ed| ed.math_idle()) {
                return;
            }
        }
    }
    panic!("the formulas never rendered");
}

fn harness(shape: CaretShape, f: impl FnOnce(&mut EditorStyle)) -> Harness {
    let mut style = EditorStyle { max_width: None, ..EditorStyle::default() };
    style.caret.shape = shape;
    f(&mut style);
    let mut h = Harness::with_style(DOC, 700., 1200., style);
    settle(&mut h);
    h
}

/// Puts the caret at `pos` on `assoc`'s side and returns the one quad painted in the caret's colour (solid: a block
/// is no translucent tint).
fn painted(h: &mut Harness, pos: usize, assoc: Assoc) -> Bounds<f32> {
    h.select(Selection::single(SelRange::cursor(pos).with_assoc(Some(assoc))));
    let color = h.read(|ed| ed.style.caret.color);
    let quads = h.quads_with(color);
    assert_eq!(quads.len(), 1, "one caret at {pos}: {quads:?}");
    quads[0]
}

/// `kind`'s font from the text system at its size: its ascent plus descent, and a `0`'s advance.
fn metrics(h: &mut Harness, kind: LineKind) -> (f32, f32) {
    h.with_window(|editor, window, cx| {
        let style = &editor.read(cx).style;
        let ts = window.text_system();
        let font = ts.resolve_font(&style.base_font(kind));
        let size = style.font_size(kind);
        // The font's descent is negative (below the baseline).
        let height = f32::from(ts.ascent(font, size)) + f32::from(ts.descent(font, size)).abs();
        (height, f32::from(ts.ch_advance(font, size).unwrap()))
    })
}

fn caret_box(h: &mut Harness, pos: usize, assoc: Assoc) -> CaretBox {
    h.with_window(|editor, window, cx| editor.read(cx).caret_box(pos, assoc, window)).expect("laid out")
}

/// The height rule and the centring, shared by both shapes.
fn assert_height(h: &mut Harness, name: &str, pos: usize, assoc: Assoc, kind: LineKind, caret: Bounds<f32>) {
    let (text, _) = metrics(h, kind);
    assert!((caret.size.height - text).abs() < 1.0, "{name}: {} tall, the font's ascent plus descent is {text}", caret.size.height);
    let row = h.caret(pos, assoc);
    let (mid, row_mid) = (caret.origin.y + caret.size.height / 2.0, f32::from(row.center().y));
    assert!((mid - row_mid).abs() < 0.75, "{name}: centred in its row ({mid} vs {row_mid})");
}

#[test]
fn the_bar_is_the_lines_text_height_centred_in_its_row_and_one_width_everywhere() {
    let mut h = harness(CaretShape::Bar, |_| {});
    for (name, pos, assoc, kind, _) in contexts() {
        let caret = painted(&mut h, pos, assoc);
        assert_eq!(caret.size.width, 2.0, "{name}: the style's width at every size");
        assert_height(&mut h, name, pos, assoc, kind, caret);
    }
    // The raised line is taller than a body line, and the caret on it stays the text's height.
    let body = h.read(|ed| f32::from(ed.style.line_height(LineKind::Paragraph)));
    let row = h.caret(at("raised", 2), Assoc::After);
    assert!(f32::from(row.size.height) > body + 4.0, "the formula raised its line: {row:?}");
    let heading = painted(&mut h, at("Heading one", 3), Assoc::After).size.height;
    let text = painted(&mut h, at("Body", 2), Assoc::After).size.height;
    assert!(heading > text * 1.8, "a 2 em heading's caret is as tall as its letters: {heading} vs {text}");
}

#[test]
fn a_block_is_a_solid_cell_one_zero_wide_where_nothing_follows() {
    let mut h = harness(CaretShape::Block, |_| {});
    for (name, pos, assoc, kind, next) in contexts() {
        let caret = painted(&mut h, pos, assoc);
        assert_height(&mut h, name, pos, assoc, kind, caret);
        let width = caret.size.width;
        match next {
            Next::Nothing => {
                let (_, cell) = metrics(&mut h, kind);
                assert!((width - cell).abs() < 0.5, "{name}: one `0` of the line's font ({cell}), not a hairline: {width}");
            }
            Next::Grapheme => {
                let advance = f32::from(h.caret(pos + 1, Assoc::After).origin.x - h.caret(pos, Assoc::After).origin.x);
                assert!((width - advance).abs() < 0.5, "{name}: the next grapheme's advance ({advance}): {width}");
            }
        }
        assert!(width > 2.0, "{name}: wider than a bar: {width}");
    }
    let (_, h1) = metrics(&mut h, LineKind::Heading(1));
    let (_, body) = metrics(&mut h, LineKind::Paragraph);
    assert!(h1 > body * 1.8, "a heading's end takes its own size's cell: {h1} vs {body}");
}

#[test]
fn a_block_redraws_the_grapheme_under_it_and_nothing_at_a_lines_end() {
    let mut h = harness(CaretShape::Block, |_| {});
    let mid = caret_box(&mut h, at("Body", 2), Assoc::After);
    assert_eq!(mid.glyphs.len(), 1, "`d`'s glyph: {mid:?}");
    assert!(mid.glyphs[0].x.abs() < 0.01, "at the caret's x");
    assert!(mid.baseline > mid.rect.top && mid.baseline < mid.rect.bottom, "on the row's baseline, inside the cell");
    let end = caret_box(&mut h, at(" here", 5), Assoc::Before);
    assert!(end.glyphs.is_empty(), "nothing follows: {end:?}");
    let empty = caret_box(&mut h, at(" here", 7), Assoc::After);
    assert!(empty.glyphs.is_empty() && empty.cell > 2.0, "an empty line's cell: {empty:?}");
}

#[test]
fn with_one_monospaced_family_a_block_is_one_cell_everywhere() {
    let mut h = harness(CaretShape::Block, |s| {
        s.font_family = "Menlo".into();
        s.code_size = s.body_size;
    });
    let widths: Vec<f32> = [(at("Body", 2), Assoc::After), (at(" here", 5), Assoc::Before), (at(" here", 7), Assoc::After), (at("code line", 9), Assoc::Before)]
        .into_iter()
        .map(|(pos, assoc)| painted(&mut h, pos, assoc).size.width)
        .collect();
    assert!(widths.iter().all(|w| (w - widths[0]).abs() < 0.01), "one cell mid-line, at a line's end, on an empty line and in code: {widths:?}");
}

#[test]
fn a_bar_that_scales_with_the_text_is_wider_in_a_heading() {
    let mut h = harness(CaretShape::Bar, |s| s.caret.width_scales = true);
    assert_eq!(painted(&mut h, at("Body", 2), Assoc::After).size.width, 2.0, "the style's width at the body size");
    assert_eq!(painted(&mut h, at("Heading one", 3), Assoc::After).size.width, 4.0, "twice it in a 2 em heading");
    assert_eq!(painted(&mut h, at("Heading three", 3), Assoc::After).size.width, 2.5);
}

/// A block-caret editor over `doc` in the default style, changed by `f`.
fn block(doc: &str, f: impl FnOnce(&mut EditorStyle)) -> Harness {
    let mut style = EditorStyle { max_width: None, caret: CaretStyle { shape: CaretShape::Block, ..EditorStyle::default().caret }, ..EditorStyle::default() };
    f(&mut style);
    Harness::with_style(doc, 600., 400., style)
}

/// `text` shaped alone in the body font: its width, and each glyph's id and position (x, y from the baseline).
fn alone(h: &mut Harness, text: &str) -> (f32, Vec<(GlyphId, f32, f32)>) {
    h.with_window(|editor, window, cx| {
        let style = &editor.read(cx).style;
        let run = TextRun { len: text.len(), font: style.base_font(LineKind::Paragraph), ..TextRun::default() };
        let line = window.text_system().shape_line(text.to_string().into(), style.body_size, &[run], None);
        let glyphs = line.runs.iter().flat_map(|r| r.glyphs.iter().map(|g| (g.id, f32::from(g.position.x), f32::from(g.position.y)))).collect();
        (f32::from(line.width), glyphs)
    })
}

#[test]
fn an_empty_documents_block_is_a_body_cell_its_bar_the_body_text_height() {
    let mut h = block("", |_| {});
    let (text, cell) = metrics(&mut h, LineKind::Paragraph);
    let caret = painted(&mut h, 0, Assoc::After);
    assert!((caret.size.width - cell).abs() < 0.5, "{caret:?} vs a `0` of {cell}");
    assert!((caret.size.height - text).abs() < 1.0, "{caret:?} vs {text}");
}

#[test]
fn a_blocks_combining_marks_are_drawn_at_their_shaped_height() {
    // `x` with two acutes: Helvetica Neue stacks the second one, a glyph off the baseline.
    let doc = "x\u{301}\u{301} and more";
    let mut h = block(doc, |_| {});
    let (_, line) = alone(&mut h, doc);
    let caret = caret_box(&mut h, 0, Assoc::After);
    let cluster: Vec<(GlyphId, f32, f32)> = line.iter().copied().take(caret.glyphs.len()).collect();
    assert_eq!(caret.glyphs.len(), 3, "the base and both marks: {caret:?}");
    assert!(cluster.iter().any(|g| g.2.abs() > 1.0), "a mark sits off the baseline: {cluster:?}");
    for (g, (id, x, y)) in caret.glyphs.iter().zip(&cluster) {
        assert_eq!((g.id, g.x, g.y), (*id, *x, *y), "as the line shaped it");
    }
    let drawn = crate::element::block_glyphs(px(100.), px(50.), &caret.glyphs);
    for ((origin, g), (_, x, y)) in drawn.iter().zip(&cluster) {
        assert_eq!((f32::from(origin.x), f32::from(origin.y)), (100. + x, 50. + y), "{g:?}: on the baseline plus its offset");
    }
}

#[test]
fn inside_a_ligature_a_block_is_its_letter_alone() {
    // Helvetica Neue ligates `ffi`: one glyph for three letters, so its inner boundaries have no x of their own.
    let doc = "affi and more";
    let mut h = block(doc, |_| {});
    let (ligature, _) = alone(&mut h, "ffi");
    let (f, f_glyphs) = alone(&mut h, "f");
    assert!(ligature < 3.0 * f - 0.5, "`ffi` is one ligature, narrower than three `f`s: {ligature} vs {f}");
    for pos in [1, 2, 3] {
        let caret = caret_box(&mut h, pos, Assoc::After);
        let letter = if pos == 3 { alone(&mut h, "i") } else { (f, f_glyphs.clone()) };
        assert!((caret.cell - letter.0).abs() < 0.01, "at {pos}: the letter's own advance {}, not the cluster's or a `0`: {}", letter.0, caret.cell);
        let ids: Vec<GlyphId> = caret.glyphs.iter().map(|g| g.id).collect();
        assert_eq!(ids, letter.1.iter().map(|g| g.0).collect::<Vec<_>>(), "at {pos}: the letter's glyph");
        // Painted quads land on device pixels.
        let quad = painted(&mut h, pos, Assoc::After);
        assert!((quad.size.width - letter.0).abs() < 0.5, "at {pos}: painted {quad:?}");
    }
    let after = caret_box(&mut h, 4, Assoc::After);
    assert!((after.cell - alone(&mut h, " ").0).abs() < 0.01, "a space after the ligature is its own cluster");
}

#[test]
fn a_header_cells_end_is_a_zero_of_the_header_weight() {
    // Georgia's bold `0` is wider than its regular one.
    let doc = "| a | b |\n|---|---|\n| c | d |\n";
    let mut h = block(doc, |s| s.font_family = "Georgia".into());
    let (regular, bold) = h.with_window(|editor, window, cx| {
        let style = &editor.read(cx).style;
        let ts = window.text_system();
        let mut font = style.base_font(LineKind::Paragraph);
        let regular = ts.ch_advance(ts.resolve_font(&font), style.body_size).unwrap();
        font.weight = FontWeight::BOLD;
        (f32::from(regular), f32::from(ts.ch_advance(ts.resolve_font(&font), style.body_size).unwrap()))
    });
    assert!(bold > regular + 0.5, "{bold} vs {regular}");
    let (a, c) = (doc.find('a').unwrap() + 1, doc.find('c').unwrap() + 1);
    let header = caret_box(&mut h, a, Assoc::Before).cell;
    assert!((header - bold).abs() < 0.01, "the header's bold `0`: {header} vs {bold}");
    let body = caret_box(&mut h, c, Assoc::Before).cell;
    assert!((body - regular).abs() < 0.01, "a body cell's regular `0`: {body} vs {regular}");
    // Painted, on device pixels.
    assert!((painted(&mut h, a, Assoc::Before).size.width - bold).abs() < 0.5);
    assert!((painted(&mut h, c, Assoc::Before).size.width - regular).abs() < 0.5);
}

#[test]
fn in_private_mode_the_block_redraws_the_disguised_letter() {
    let doc = "Body text";
    let mut h = block(doc, |_| {});
    let upper: crate::DisplayTransform = Rc::new(|s: &str| s.to_ascii_uppercase());
    h.update(|ed, cx| ed.set_display_transform(Some(upper), cx));
    let caret = caret_box(&mut h, 2, Assoc::After);
    let ids: Vec<GlyphId> = caret.glyphs.iter().map(|g| g.id).collect();
    let (_, shown) = alone(&mut h, "D");
    let (_, real) = alone(&mut h, "d");
    assert_ne!(shown[0].0, real[0].0);
    assert_eq!(ids, vec![shown[0].0], "the shown `D`, never the real `d` (D25)");
}
