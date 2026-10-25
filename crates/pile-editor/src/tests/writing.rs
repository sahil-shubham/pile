//! Writing feel (`research/editor-core/writing-feel.md` §4) as the editor shows it: the heading marker hung in the
//! margin of the caret's line (W4), and the line being typed read as typed text until it commits, in one step the
//! scroll anchor absorbs (W1, W5, I4′); and a quote's first line typed key by key, through a window resize, lays out
//! as the same line laid out fresh (`writing-sessions.md` B8).

use gpui::{px, size};
use pile_markdown::{Assoc, Config, EnterMode, Selection};

use super::Harness;
use crate::style::EditorStyle;

fn line_mode(text: &str, width: f32, height: f32) -> Harness {
    let config = Config { enter: EnterMode::Line, ..Config::default() };
    Harness::build(text, width, height, EditorStyle { max_width: None, ..EditorStyle::default() }, config)
}

/// The window x of the text column's left edge.
fn column_left(h: &mut Harness) -> f32 {
    h.read(|ed| ed.view.placement.unwrap().column_left)
}

#[test]
fn the_caret_heading_line_hangs_its_marker_left_of_the_text() {
    let mut h = Harness::new("Intro\n\n", 700., 400.);
    h.press("cmd-down");
    h.input("## Agenda");
    let heading = "Intro\n\n".len();
    let marker = h.read(|ed| ed.hanging_marker()).expect("the caret's heading line hangs its marker");
    assert_eq!(marker.text.as_ref(), "##");
    assert_eq!(marker.range, heading..heading + 2);
    // Left of the text, the line itself unchanged: the text starts where it does without the caret.
    let text_x = f32::from(h.caret(heading + 3, Assoc::After).origin.x);
    assert!(column_left(&mut h) + marker.right < text_x, "the marker ends left of the heading's text");
    let row_top = f32::from(h.caret(heading + 3, Assoc::After).origin.y);
    let top = h.read(|ed| ed.view.placement.unwrap().origin_y()) + marker.top;
    assert!(top <= row_top && row_top < top + marker.line_height, "on the heading's row");

    // The caret leaves: the margin clears and nothing on the heading's line moves.
    h.select(Selection::cursor(0));
    assert_eq!(h.read(|ed| ed.hanging_marker()), None);
    assert_eq!(f32::from(h.caret(heading + 3, Assoc::After).origin.x), text_x);
    // Back on it by arrow: the marker again, the text where it was.
    h.select(Selection::cursor(heading + 5));
    assert!(h.read(|ed| ed.hanging_marker()).is_some());
    assert_eq!(f32::from(h.caret(heading + 3, Assoc::After).origin.x), text_x);
}

#[test]
fn a_hash_shows_as_typed_and_its_space_hangs_it_at_once() {
    let mut h = Harness::new("", 700., 400.);
    h.input("#");
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("#"), "a bare marker is text (W2)");
    assert_eq!(h.read(|ed| ed.hanging_marker()), None);
    h.input(" ");
    let marker = h.read(|ed| ed.hanging_marker()).expect("`# ` is a heading, its marker in the margin");
    assert_eq!(marker.text.as_ref(), "#");
    // `###` stays text until its space too.
    h.press("enter");
    h.input("###");
    assert_eq!(h.read(|ed| ed.hanging_marker()), None);
    h.input(" T");
    assert_eq!(h.read(|ed| ed.hanging_marker()).map(|m| m.text.to_string()).as_deref(), Some("###"));
}

#[test]
fn source_mode_hangs_nothing() {
    let config = Config { mode: pile_markdown::ViewMode::Source, ..Config::default() };
    let mut h = Harness::build("# Title", 700., 400., EditorStyle { max_width: None, ..EditorStyle::default() }, config);
    h.select(Selection::cursor(4));
    assert_eq!(h.read(|ed| ed.hanging_marker()), None);
}

/// I4′: a line committed off screen above the view (its underline makes the paragraph above it a heading) changes
/// heights there in one step, and the line the writer clicked stays where it was on screen.
#[test]
fn a_commit_above_the_view_keeps_the_view_still() {
    let tail: String = (0..80).map(|i| format!("Line {i} of the page.\n\n")).collect();
    let mut h = line_mode(&format!("something\n\n{tail}"), 700., 400.);
    h.select(Selection::cursor("something".len()));
    h.press("enter");
    h.input("---");
    assert_eq!(h.text(), format!("something\n---\n\n{tail}"));
    let body = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    let row = |h: &mut Harness| f32::from(h.caret(0, Assoc::After).size.height);
    assert!(row(&mut h) <= body, "`something` stays a paragraph while `---` is typed under it");
    // Scroll the typed line out of view, then click a line on screen.
    h.wheel(-600.);
    assert!(h.read(|ed| ed.scroll_top()) > 500.0);
    let (text, vis) = (h.text(), h.read(|ed| ed.visible_range()));
    let first = vis.start + text[vis.start..].find("Line ").unwrap();
    let target = first + 1 + text[first + 1..].find("Line ").unwrap();
    let before = h.caret(target, Assoc::After);
    let p = h.point_at(target);
    h.click(p, 1);
    assert_eq!(h.read(|ed| ed.state().provisional()), None, "the click committed the line");
    assert_eq!(h.caret(target, Assoc::After).origin.y, before.origin.y, "the line clicked didn't move");
    // Scrolled back, the page reads the bytes: a heading over its underline.
    h.wheel(100_000.);
    assert!(row(&mut h) > body, "`something` reads as the heading its bytes make");
}

/// B8 (seen once headful): a quote's first line typed key by key, the window resized partway as the headful
/// replay does, drew its letters spread apart. Every caret stop on the typed line stands where it does on the same
/// text laid out fresh, so no stale shaping survives the typing or the resize.
#[test]
fn a_quote_typed_key_by_key_through_a_resize_lays_out_as_fresh() {
    let line = "> The best way out is always through.";
    let mut typed = Harness::new("", 700., 400.);
    for (i, c) in line.chars().enumerate() {
        if i == 10 {
            typed.with_window(|_, window, _| window.resize(size(px(700.), px(640.))));
        }
        typed.input(&c.to_string());
    }
    let mut fresh = Harness::new(line, 700., 640.);
    assert_eq!(typed.text(), line);
    for pos in 2..=line.len() {
        let (a, b) = (typed.caret(pos, Assoc::Before), fresh.caret(pos, Assoc::Before));
        assert!((f32::from(a.origin.x) - f32::from(b.origin.x)).abs() < 0.5, "x at {pos}: typed {a:?}, fresh {b:?}");
        assert_eq!(a.origin.y, b.origin.y, "row at {pos}");
    }
}
