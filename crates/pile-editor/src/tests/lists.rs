//! How a list looks (Sahil's feedback, 2026-10-25): an item's wrapped rows hang at its text column (D9), with or
//! without a highlight and with its tags revealed or not, and a quote's do too; bullets are drawn at
//! `EditorStyle::bullet_size`, each nesting level in its own shape.

use std::collections::BTreeMap;

use pile_markdown::{Assoc, Selection};

use super::Harness;
use crate::layout::{BulletShape, Gutter};
use crate::style::EditorStyle;

const WIDTH: f32 = 360.;

/// The leftmost caret x on each visual row of `range`, top to bottom.
fn row_lefts(h: &mut Harness, range: std::ops::Range<usize>) -> Vec<f32> {
    let text = h.text();
    let mut rows: BTreeMap<i64, f32> = BTreeMap::new();
    for pos in range.filter(|&p| text.is_char_boundary(p)) {
        let b = h.caret(pos, Assoc::After);
        let x = f32::from(b.origin.x);
        let row = rows.entry(f32::from(b.center().y).round() as i64).or_insert(x);
        *row = row.min(x);
    }
    rows.into_values().collect()
}

/// The window x of the text column's left edge.
fn column_left(h: &mut Harness) -> f32 {
    h.read(|ed| ed.view.placement.unwrap().column_left)
}

#[track_caller]
fn assert_hung(rows: &[f32], column: f32, what: &str) {
    assert!(rows.len() >= 2, "{what} wraps: {rows:?}");
    for (r, x) in rows.iter().enumerate() {
        assert!((x - column).abs() < 0.5, "{what}: row {r} starts at {x}, the text column is {column} ({rows:?})");
    }
}

#[test]
fn a_wrapped_item_hangs_its_rows_at_its_text_column() {
    let words = "I don't like how the bullets look, very small, and this line goes on long enough to wrap twice";
    let plain = format!("- {words}\n\nafter");
    let marked = format!("- <mark style=\"background: #ABF7F7A6;\">{words}</mark>\n\nafter");
    let equals = format!("- =={words}==\n\nafter");
    for doc in [&plain, &marked, &equals] {
        let mut h = Harness::new(doc, WIDTH, 600.);
        let end = doc.find("\n\n").unwrap();
        let indent = h.read(|ed| f32::from(ed.style.indent));
        let column = column_left(&mut h) + indent;
        // The caret elsewhere: the tags hidden.
        h.select(Selection::cursor(doc.len()));
        assert_hung(&row_lefts(&mut h, 2..end), column, &format!("{doc:?}, caret away"));
        // The caret inside the words, as in Sahil's screenshot: the tags revealed in the line, its rows still hung
        // at the text column (the first row starting with the opening tag).
        let inside = doc.find("look").unwrap() + 2;
        h.select(Selection::cursor(inside));
        assert_hung(&row_lefts(&mut h, 2..end), column, &format!("{doc:?}, caret inside"));
    }
}

#[test]
fn nested_items_and_quotes_hang_their_rows_too() {
    let long = "long enough to wrap onto a second row in this narrow window, and then a third";
    let doc = format!("- top\n    - nested item {long}\n\n> a quote {long}\n\nafter");
    let mut h = Harness::new(&doc, WIDTH, 600.);
    h.select(Selection::cursor(doc.len()));
    let indent = h.read(|ed| f32::from(ed.style.indent));
    let left = column_left(&mut h);
    let nested = doc.find("nested").unwrap();
    assert_hung(&row_lefts(&mut h, nested..doc.find("\n\n").unwrap()), left + 2.0 * indent, "a nested item");
    let quote = doc.find("a quote").unwrap();
    assert_hung(&row_lefts(&mut h, quote..doc.rfind("\n\n").unwrap()), left + indent, "a quote");
}

#[test]
fn bullets_are_drawn_at_the_styles_size_in_a_shape_per_level() {
    let doc = "- one\n    - two\n        - three\n            - four\n\nafter";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(doc.len()));
    let style = h.read(|ed| ed.style.clone());
    let body = f32::from(style.body_size);
    let bullets = h.read(|ed| {
        let layout = &ed.view.laid[&0];
        layout
            .slots
            .iter()
            .filter_map(|slot| slot.unit.as_ref())
            .filter_map(|u| {
                let Some(Gutter::Bullet { x_height, .. }) = u.gutter else { return None };
                let (shape, r) = u.bullet_box(&ed.style)?;
                Some((shape, r, x_height, u.baseline(), u.inset))
            })
            .collect::<Vec<_>>()
    });
    let shapes: Vec<BulletShape> = bullets.iter().map(|b| b.0).collect();
    assert_eq!(shapes, [BulletShape::Disc, BulletShape::Circle, BulletShape::Square, BulletShape::Disc]);
    for (shape, r, x_height, baseline, inset) in bullets {
        let width = r.right - r.left;
        let full = body * style.bullet_size;
        let expect = if shape == BulletShape::Square { full * 0.85 } else { full };
        assert!((width - expect).abs() < 0.01 && (r.bottom - r.top - expect).abs() < 0.01, "{shape:?}: {r:?}");
        // Readable beside the letters: more than half the x-height across (Iosevka's own `•` is a third of it).
        assert!((0.35..0.65).contains(&(x_height / body)), "a text face's x-height: {x_height}");
        assert!(full >= 0.55 * x_height, "{full} across against an x-height of {x_height}");
        // Centred on the x-height, left of the text with the number's gap.
        assert!(((r.top + r.bottom) / 2.0 - (baseline - x_height / 2.0)).abs() < 0.01);
        assert!(r.right <= inset - body * 0.4 + 0.01 && r.left > inset - f32::from(style.indent));
    }
    // Painted: the discs filled in the list marker's colour, at their size.
    let discs: Vec<f32> = h.quads_with(style.list_marker).iter().map(|q| q.size.width).filter(|w| (w - body * style.bullet_size).abs() < 0.5).collect();
    assert_eq!(discs.len(), 2, "two discs, the square a little smaller and the ring unfilled");
}

#[test]
fn the_bullet_size_is_the_styles() {
    let doc = "- item\n\nafter";
    let big = EditorStyle { max_width: None, bullet_size: 0.5, ..EditorStyle::default() };
    let mut h = Harness::with_style(doc, 600., 400., big);
    h.select(Selection::cursor(doc.len()));
    let width = h.read(|ed| {
        let unit = ed.view.laid[&0].slots[0].unit.as_ref().unwrap();
        let (_, r) = unit.bullet_box(&ed.style).unwrap();
        r.right - r.left
    });
    assert_eq!(width, 8.0, "half of 16 px");
}

/// The list-marker shapes painted (discs, rings, squares, a task's box), window px, top to bottom.
fn painted_markers(h: &mut Harness) -> Vec<gpui::Bounds<f32>> {
    let color = h.read(|ed| ed.style.list_marker);
    let fill: gpui::Background = color.into();
    h.with_window(|_, window, _| {
        let scale = window.scale_factor();
        let mut quads: Vec<gpui::Bounds<f32>> = window
            .painted_quads()
            .into_iter()
            .filter(|q| q.background == fill || q.border_color == color)
            .map(|q| gpui::Bounds {
                origin: gpui::point(q.bounds.origin.x.as_f32() / scale, q.bounds.origin.y.as_f32() / scale),
                size: gpui::size(q.bounds.size.width.as_f32() / scale, q.bounds.size.height.as_f32() / scale),
            })
            .collect();
        quads.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
        quads
    })
}

/// An item with nothing typed yet draws its bullet (or box) and its caret where they are once a letter is in it
/// (Sahil, 2026-10-26: "the bullet is not centred vertically until I write something"): an empty line shapes no
/// glyph, so its height and baseline come from its font, not from 0.
#[test]
fn an_empty_items_bullet_sits_where_it_does_with_text() {
    let cases = [
        ("- ", "a"),
        ("* ", "a"),
        ("+ ", "a"),
        ("1. ", "a"),
        ("- [ ] ", "a"),
        ("- one\n    - two\n    - ", "a"),
        ("- one\n    - two\n        - three\n        - ", "a"),
        ("Intro\n\n- one\n- ", "a"),
    ];
    for (empty, letter) in cases {
        let typed = format!("{empty}{letter}");
        let look = |doc: &str| {
            let mut h = Harness::new(doc, 600., 400.);
            h.select(Selection::cursor(empty.len()));
            let marker = painted_markers(&mut h).last().copied();
            let caret = h.caret(empty.len(), Assoc::After);
            (marker, f32::from(caret.origin.y), f32::from(caret.size.height))
        };
        let (a, b) = (look(empty), look(&typed));
        assert!((a.1 - b.1).abs() < 0.5 && (a.2 - b.2).abs() < 0.5, "{empty:?}: the caret's top and height, empty {a:?} vs typed {b:?}");
        if empty.starts_with("1.") {
            assert_eq!((a.0, b.0), (None, None), "a number is text, not a shape");
            continue;
        }
        let (Some(e), Some(t)) = (a.0, b.0) else { panic!("{empty:?}: a marker drawn empty {a:?} and typed {b:?}") };
        for (what, x, y) in [("top", e.origin.y, t.origin.y), ("left", e.origin.x, t.origin.x), ("height", e.size.height, t.size.height)] {
            assert!((x - y).abs() < 0.5, "{empty:?}: the marker's {what} empty {e:?} vs typed {t:?}");
        }
    }
}
