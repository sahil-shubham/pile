//! Math, line numbers and the inline HTML subset as the editor lays them out (PLAN E6, decided 2026-10-24;
//! `e6/code-images.md` §1.2, §3.2, §4): an inline formula is an atom as wide as its render and reveals in place, a
//! taller one raises its line (never the caret), a display formula and a ```` ```math ```` block draw centred under
//! their source, an error keeps the last good render (rows 90, 91, 94); code lines are numbered on demand and the
//! numbers follow a resize (row 82); `<sub>`/`<sup>` shrink and `<br>` ends its row.

use std::rc::Rc;

use pile_markdown::{Assoc, ChangeSet, Edit, Origin, Selection};

use super::Harness;
use crate::atom::AtomArt;
use crate::editor::ViewConfig;
use crate::layout::{BlockLayout, UnitLayout};

/// Frames, each running what it sent to the executor, until every formula asked for has rendered.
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

fn harness(text: &str) -> Harness {
    let mut h = Harness::new(text, 700., 900.);
    settle(&mut h);
    h
}

fn layout_at(h: &mut Harness, pos: usize) -> Rc<BlockLayout> {
    h.read(|ed| {
        let (i, _, _) = ed.state().syntax().block_at(pos).expect("a block");
        ed.view.laid.get(&i).cloned().expect("laid out")
    })
}

/// The laid-out unit holding document position `pos`, with its top in its block.
fn unit_at(h: &mut Harness, pos: usize) -> (Rc<UnitLayout>, f32) {
    let (layout, start) = h.read(|ed| {
        let (i, start, _) = ed.state().syntax().block_at(pos).expect("a block");
        (ed.view.laid.get(&i).cloned().expect("laid out"), start)
    });
    let k = layout.plan.unit_at(pos - start);
    (layout.slots[k].unit.clone().expect("unit laid out"), layout.slots[k].top)
}

/// Each formula atom's placeholder width and its render's width, in the unit holding `pos`.
fn formula_atoms(h: &mut Harness, pos: usize) -> Vec<(f32, Option<f32>)> {
    let (unit, _) = unit_at(h, pos);
    unit.atom_boxes()
        .filter_map(|(b, art)| match art {
            AtomArt::Formula(f) => Some((b.width(), f.as_ref().map(|f| f32::from(f.size.width)))),
            _ => None,
        })
        .collect()
}

#[test]
fn an_inline_formula_is_its_render_in_place_and_its_source_shows_with_the_caret_in_it() {
    let text = "Energy $E=mc^2$ here.\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    let (unit, _) = unit_at(&mut h, 0);
    assert!(!unit.display.text.contains("mc"), "the source is hidden: {:?}", unit.display.text);
    let atoms = formula_atoms(&mut h, 0);
    assert_eq!(atoms.len(), 1);
    let (placeholder, render) = atoms[0];
    let render = render.expect("rendered");
    assert!((placeholder - render).abs() <= 1.5, "the placeholder is the render's width: {placeholder} vs {render}");
    let height = layout_at(&mut h, 0).height;

    // The caret at the formula's edge reveals its source in place (D10).
    let start = text.find('$').unwrap();
    h.select(Selection::cursor(start));
    let (unit, _) = unit_at(&mut h, 0);
    assert!(unit.display.text.contains("$E=mc^2$"), "revealed: {:?}", unit.display.text);
    assert!(unit.atoms.is_empty());
    assert_eq!(layout_at(&mut h, 0).height, height, "no height depends on the caret (I4)");
    // ← and → walk the source once in it: every stop is a visible grapheme and typing moves by what was typed.
    h.press("right right");
    assert_eq!(h.head(), start + 2);
    h.input("x");
    assert_eq!(h.text(), "Energy $Ex=mc^2$ here.\n\nNext\n");
    assert_eq!(h.head(), start + 3);
}

#[test]
fn a_tall_formula_raises_its_line_from_the_render_never_the_caret() {
    let text = "a $\\displaystyle\\frac{a+b}{\\sum_{i=1}^n c_i}$ b\n\nplain line\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    let (tall, _) = unit_at(&mut h, 0);
    let (plain, _) = unit_at(&mut h, text.find("plain").unwrap());
    assert!(tall.line_height > plain.line_height, "{} vs {}", tall.line_height, plain.line_height);
    let (b, art) = tall.atom_boxes().next().unwrap();
    let AtomArt::Formula(Some(f)) = art else { panic!("rendered") };
    let top = b.top + tall.baseline() - f32::from(f.ascent);
    assert!(top >= -0.5 && top + f32::from(f.size.height) <= tall.line_height + 0.5, "the render fits its raised line");
    let height = layout_at(&mut h, 0).height;
    h.select(Selection::cursor(text.find("\\frac").unwrap()));
    assert_eq!(layout_at(&mut h, 0).height, height, "revealing the source keeps the line's height (I4)");
}

#[test]
fn before_its_render_lands_a_formula_takes_an_estimated_width() {
    let text = "x $\\alpha+\\beta$ y\n";
    let mut h = Harness::new(text, 700., 400.);
    h.select(Selection::cursor(text.len()));
    let estimate = crate::atom::estimate_width("\\alpha+\\beta", 16.);
    // Frames until a layout shows a frame for it, before the render lands, or the render already in place.
    let atoms = formula_atoms(&mut h, 0);
    match atoms[0] {
        (w, None) => assert!((w - estimate).abs() <= 3.0, "{w} vs {estimate}"),
        (w, Some(r)) => assert!((w - r).abs() <= 1.5),
    }
    settle(&mut h);
    assert!(formula_atoms(&mut h, 0)[0].1.is_some(), "the render landed");
}

#[test]
fn an_error_keeps_the_last_good_render_and_shows_the_error_while_inside() {
    // Rows 91 and 98's math half: type a bad command into a formula that rendered.
    let text = "see $\\frac{a}{b}$ ok\n\nNext\n";
    let mut h = harness(text);
    let inside = text.find("{b}").unwrap() + 2;
    h.select(Selection::cursor(inside));
    h.input("\\nosuchcommand");
    settle(&mut h);
    let (unit, _) = unit_at(&mut h, 0);
    assert!(!unit.errors.is_empty(), "the error shows while the caret is inside");
    // Leaving it: the last good render shows in its place.
    let next = h.text().find("Next").unwrap();
    h.select(Selection::cursor(next));
    settle(&mut h);
    let atoms = formula_atoms(&mut h, 0);
    assert_eq!(atoms.len(), 1);
    assert!(atoms[0].1.is_some(), "the last good render stays");
    let (unit, _) = unit_at(&mut h, 0);
    assert!(unit.errors.is_empty(), "the error shows only while inside");

    // A display formula keeps its last good render too.
    let text = "$$\n\\frac{a}{b}\n$$\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("{b}").unwrap() + 2));
    h.input("\\nosuchcommand");
    settle(&mut h);
    let row = layout_at(&mut h, 0).maths[0].clone();
    assert!(row.render.is_some() && row.error.is_some() && row.revealed, "{row:?}");
}

#[test]
fn display_math_draws_centred_under_its_source_and_its_height_never_follows_the_caret() {
    let text = "Above\n\n$$\nx^2 + y^2 = z^2\n$$\n\nBelow\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Below").unwrap()));
    let start = text.find("$$").unwrap();
    let layout = layout_at(&mut h, start);
    let row = layout.maths[0].clone();
    assert!(row.render.is_some() && row.hidden && !row.revealed);
    let column = h.read(|ed| ed.view.placement.unwrap().column_width);
    let centre = (row.rect.left + row.rect.right) / 2.0;
    assert!((centre - column / 2.0).abs() <= 1.0, "centred: {centre} in {column}");
    let source_rows = &layout.slots[..layout.plan.math[0].last + 1];
    assert!(source_rows.iter().all(|s| s.unit.as_ref().is_none_or(|u| u.display.text.trim().is_empty())), "the source hides outside");
    let height = layout.height;

    h.select(Selection::cursor(text.find("x^2").unwrap()));
    let layout = layout_at(&mut h, start);
    let row = &layout.maths[0];
    assert!(row.revealed && !row.hidden);
    let last = &layout.slots[layout.plan.math[0].last];
    assert!(row.rect.top >= last.top + last.height, "the render sits under its source");
    assert!(layout.slots.iter().any(|s| s.unit.as_ref().is_some_and(|u| u.display.text.contains("x^2"))), "the source shows in place");
    assert_eq!(layout.height, height, "heights come from the parse and the render, never the caret");
}

#[test]
fn a_double_backslash_in_display_math_draws_two_lines() {
    // Row 90: `\\` reaches RaTeX unchanged and breaks the display formula's line.
    let two = "$$\na \\\\ b\n$$\n";
    let one = "$$\na  b\n$$\n";
    let mut h2 = harness(two);
    let mut h1 = harness(one);
    let r2 = layout_at(&mut h2, 0).maths[0].clone();
    let r1 = layout_at(&mut h1, 0).maths[0].clone();
    assert!(r2.size.1 > r1.size.1 * 1.6, "two lines: {:?} vs {:?}", r2.size, r1.size);
}

#[test]
fn a_math_fence_renders_like_display_math() {
    // Row 94: a ```` ```math ```` block is a formula: centred alone outside it, its card and source inside.
    let text = "Above\n\n```math\n\\int_0^1 x\\,dx\n```\n\nBelow\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Below").unwrap()));
    let start = text.find("```").unwrap();
    let layout = layout_at(&mut h, start);
    assert_eq!(layout.maths.len(), 1);
    let row = layout.maths[0].clone();
    assert!(row.render.is_some() && row.hidden);
    assert!(layout.card_hidden, "the card goes while the formula shows alone");
    let height = layout.height;
    h.select(Selection::cursor(text.find("\\int").unwrap()));
    let layout = layout_at(&mut h, start);
    assert!(!layout.card_hidden && layout.maths[0].revealed);
    assert_eq!(layout.height, height);
    // Its TeX, as written, is what rendered: the same formula as `$$…$$`.
    let mut d = harness("$$\\int_0^1 x\\,dx$$\n");
    let display = layout_at(&mut d, 0).maths[0].clone();
    assert_eq!(display.size, row.size);
}

#[test]
fn a_new_document_never_shows_the_old_ones_formulas() {
    // Block ids start again with each parse: the old page's first formula mustn't stand in for the new page's.
    let old = "$\\frac{1}{2}$ old\n";
    let mut h = harness(old);
    h.select(Selection::cursor(old.len()));
    assert!(formula_atoms(&mut h, 0)[0].1.is_some());
    let new = "$\\nosuchcommand$ new\n";
    h.update(|ed, cx| ed.set_document(pile_markdown::Text::from(new), Selection::cursor(new.len()), cx));
    settle(&mut h);
    let (unit, _) = unit_at(&mut h, 0);
    assert!(unit.atoms.is_empty() && unit.display.text.contains("nosuchcommand"), "never rendered, it shows its source: {:?}", unit.display.text);
}

#[test]
fn a_formula_typed_before_another_never_takes_its_render() {
    let text = "a $\\text{secret}$ b\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    let before = formula_atoms(&mut h, 0);
    assert_eq!(before.len(), 1);
    // One that doesn't render, before it: it has no last good render, and the other keeps its own.
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(2, "$\\nosuchcommand$ ")], ed.text().len()), Origin::agent(), cx));
    settle(&mut h);
    let (unit, _) = unit_at(&mut h, 0);
    assert!(unit.display.text.contains("nosuchcommand"), "the new one shows its source: {:?}", unit.display.text);
    let after = formula_atoms(&mut h, 0);
    assert_eq!(after.len(), 1);
    assert!((after[0].0 - before[0].0).abs() < 0.01 && after[0].1 == before[0].1, "the other is its own render: {after:?} vs {before:?}");
}

#[test]
fn a_long_list_asks_for_its_formulas_on_screen_only() {
    // A list is one block: its first screen's formulas are rendered, not all 400 (I10).
    let text: String = (0..400).map(|i| format!("- item $x_{{{i}}}$\n")).collect();
    let mut h = harness(&text);
    let asked = |h: &mut Harness| h.read(|ed| ed.formulas.borrow().asked());
    let first = asked(&mut h);
    assert!(first > 10 && first < 150, "{first} of 400 asked for");
    h.select(Selection::cursor(2));
    h.input("y");
    settle(&mut h);
    assert_eq!(asked(&mut h), first, "typing in the first item asks for nothing more");
}

#[test]
fn a_long_display_formula_keeps_its_height_when_its_source_wraps_into_view() {
    // I4: the source's rows are its height whether it shows or not, however many rows it wraps to.
    let tex = (0..60).map(|i| format!("a_{{{i}}}")).collect::<Vec<_>>().join(" + ");
    let text = format!("$$\n{tex}\n$$\n\nNext\n");
    let mut h = harness(&text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    settle(&mut h);
    let hidden = layout_at(&mut h, 0).height;
    h.select(Selection::cursor(text.find("a_{1}").unwrap()));
    settle(&mut h);
    let layout = layout_at(&mut h, 0);
    assert!(layout.maths[0].revealed);
    assert!(layout.laid_units().any(|(_, u)| u.rows() > 1), "the source wraps");
    assert_eq!(layout.height, hidden);
}

#[test]
fn private_mode_paints_formulas_as_mosaics_and_never_their_renders() {
    // D25: the layout stays exactly as it was; what's painted is the formula's mosaic, and while that's on its way
    // a frame where the real render is.
    let text = "Plan $\\text{Project Falcon}$ now\n\n$$\n\\text{Secret} + x\n$$\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    settle(&mut h);
    let display = text.find("$$").unwrap();
    let (atoms, height, row) = (formula_atoms(&mut h, 0), layout_at(&mut h, 0).height, layout_at(&mut h, display).maths[0].clone());
    let transform: crate::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
    let editor = h.editor.clone();
    h.cx.update(|cx| editor.update(cx, |ed, cx| ed.set_display_transform(Some(transform), cx)));
    // One frame, the mosaics not rendered yet.
    h.with_window(|_, window, cx| super::render(window, cx));
    let (unit, _) = unit_at(&mut h, 0);
    let Some((_, AtomArt::Formula(Some(real)))) = unit.atom_boxes().next() else { panic!("a render holds the place") };
    assert!(!real.private);
    let frame = h.read(|ed| ed.style.code_background);
    let same = |q: &gpui::Bounds<f32>, f: &crate::math::Formula| (q.size.width - f32::from(f.size.width)).abs() < 0.5 && (q.size.height - f32::from(f.size.height)).abs() < 0.5;
    assert!(h.quads_with(frame).iter().any(|q| same(q, real)), "the real render's place painted as a frame");

    settle(&mut h);
    let (unit, _) = unit_at(&mut h, 0);
    let Some((_, AtomArt::Formula(Some(mosaic)))) = unit.atom_boxes().next() else { panic!("rendered") };
    assert!(mosaic.private, "its mosaic");
    assert!(!h.quads_with(frame).iter().any(|q| same(q, mosaic)), "painted as itself");
    let now = layout_at(&mut h, display).maths[0].clone();
    assert!(now.render.as_ref().is_some_and(|f| f.private) && now.size == row.size && now.rect == row.rect);
    assert_eq!(formula_atoms(&mut h, 0), atoms, "laid out exactly as before");
    assert_eq!(layout_at(&mut h, 0).height, height);

    // An error names what the TeX says: it's disguised too.
    h.select(Selection::cursor(text.find("Falcon").unwrap()));
    h.input("\\nosuchcommand ");
    settle(&mut h);
    let (unit, _) = unit_at(&mut h, 0);
    assert!(!unit.errors.is_empty() && unit.errors.iter().all(|(_, e)| !e.contains("nosuch")), "{:?}", unit.errors);
}

#[test]
fn a_page_of_formulas_renders_each_once_and_a_keystroke_elsewhere_renders_none() {
    // Row 92 (its budget is the frame bench's): Sahil's 228 formulas.
    let text = include_str!("../../tests/fixtures/math.md");
    let mut h = harness(text);
    let laid = h.read(|ed| ed.view.laid.values().map(|l| l.slots.iter().filter_map(|s| s.unit.as_ref()).map(|u| u.atoms.len()).sum::<usize>()).sum::<usize>());
    assert!(laid > 5, "formulas on screen show as renders: {laid}");
    let end = text.len();
    h.select(Selection::cursor(end));
    h.input("x");
    assert!(h.read(|ed| ed.math_idle()), "typing outside every formula renders nothing");
}

#[test]
fn with_line_numbers_a_resize_rewraps_and_the_numbers_follow_their_lines() {
    // Row 82.
    let long = "let x = ".to_string() + &"value + ".repeat(20) + "1;";
    let text = format!("```rust\nfn main() {{\n{long}\n}}\n```\n");
    let mut h = Harness::new(&text, 700., 600.);
    let numbers = |h: &mut Harness| {
        let layout = layout_at(h, 0);
        layout.slots.iter().filter_map(|s| s.unit.as_ref().and_then(|u| u.number.map(|n| (n, s.top, u.rows())))).collect::<Vec<_>>()
    };
    assert!(numbers(&mut h).is_empty(), "off by default");
    let without = unit_at(&mut h, text.find("fn").unwrap()).0.inset;
    h.update(|ed, cx| ed.set_view_config(ViewConfig { line_numbers: true, ..ed.view_config().clone() }, cx));
    let shown = numbers(&mut h);
    assert_eq!(shown.iter().map(|n| n.0).collect::<Vec<_>>(), [1, 2, 3], "code lines, not fences");
    let with = unit_at(&mut h, text.find("fn").unwrap()).0.inset;
    assert!(with > without, "the code inset grows by the gutter");
    let rows_wide = shown[1].2;
    // A narrower column, as a narrower window gives (the element lays out at its bounds' width).
    h.update(|ed, cx| {
        let style = crate::style::EditorStyle { max_width: Some(gpui::px(320.)), ..ed.style.clone() };
        ed.set_style(style, cx);
    });
    let narrow = numbers(&mut h);
    assert!(narrow[1].2 > rows_wide, "the long line wraps to more rows");
    let layout = layout_at(&mut h, 0);
    for (n, top, _) in &narrow {
        let slot = layout.slots.iter().find(|s| s.unit.as_ref().is_some_and(|u| u.number == Some(*n))).unwrap();
        assert_eq!(*top, slot.top, "number {n} at its line's top");
    }
    assert!(narrow[2].1 > narrow[1].1 + (narrow[1].2 as f32 - 1.0) * 10.0, "line 3 moved down under line 2's rows");
}

#[test]
fn sub_and_sup_draw_at_three_quarters_shifted_and_br_ends_its_row() {
    let text = "H<sub>2</sub>O and x<sup>2</sup> then a<br>b\n\nNext\n";
    let mut h = harness(text);
    h.select(Selection::cursor(text.find("Next").unwrap()));
    let (unit, _) = unit_at(&mut h, 0);
    let scripts: Vec<(f32, f32)> = unit
        .atom_boxes()
        .filter_map(|(_, art)| match art {
            AtomArt::Script { line, shift } => Some((f32::from(line.font_size), *shift)),
            _ => None,
        })
        .collect();
    assert_eq!(scripts.len(), 2, "{:?}", unit.display.text);
    assert_eq!(scripts[0].0, 12.0, "0.75 em");
    assert!(scripts[0].1 < 0.0 && scripts[1].1 > 0.0, "sub down, sup up: {scripts:?}");
    assert_eq!(unit.rows(), 2, "the <br> ends its row");
    let b = text.find("<br>").unwrap() + 4;
    let after = h.caret(b + 1, Assoc::Before);
    let before = h.caret(text.find("a<br>").unwrap(), Assoc::After);
    assert!(after.origin.y > before.origin.y, "b is on the next row");

    // The caret in a script shows it as source at the line's size.
    h.select(Selection::cursor(text.find('2').unwrap()));
    let (unit, _) = unit_at(&mut h, 0);
    assert!(unit.display.text.contains("<sub>2</sub>"));
    assert_eq!(unit.rows(), 2, "the break holds whether or not the tag shows");
}
