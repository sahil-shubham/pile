//! Touch selection through the element, as GPUI delivers a finger (`e4/ime.md` §6.9): long presses and handle drags
//! as `LongPressEvent`s and `TouchDragEvent`s, taps as the mouse presses GPUI synthesizes after a touch. Mirrors
//! gpui-base's `input/base/touch.rs` tests (`:375-584`) over this editor.

use gpui::{Bounds, LongPressEvent, Pixels, Point, TouchDragEvent, TouchPhase, point, px};
use pile_markdown::{Assoc, SelRange, Selection};

use crate::tests::Harness;
use crate::touch::{SelectionEdge, TouchMenuItem};

const TEXT: &str = "quick select value";

fn long_press(h: &mut Harness, phase: TouchPhase, start: Point<Pixels>, at: Point<Pixels>) {
    h.event(LongPressEvent { phase, start_position: start, position: at });
}

fn touch_drag(h: &mut Harness, phase: TouchPhase, start: Point<Pixels>, at: Point<Pixels>) {
    h.event(TouchDragEvent { phase, start_position: start, position: at });
}

/// A finger going down somewhere and lifting without moving: what GPUI offers before it becomes a tap.
fn finger_down(h: &mut Harness, at: Point<Pixels>) {
    touch_drag(h, TouchPhase::Started, at, at);
}

fn selected(h: &mut Harness) -> String {
    h.read(|ed| ed.selected_text())
}

fn range(h: &mut Harness) -> (usize, usize) {
    let main = h.main();
    (main.from(), main.to())
}

/// A long press on "select" (byte 8), released where it started.
fn long_press_select(h: &mut Harness) {
    let at = h.point_at(8);
    long_press(h, TouchPhase::Started, at, at);
    long_press(h, TouchPhase::Ended, at, at);
    assert_eq!(selected(h), "select");
}

/// The caret line box of `edge` in the live touch selection.
fn handle(h: &mut Harness, edge: SelectionEdge) -> Bounds<Pixels> {
    h.read(|ed| ed.touch_selection().expect("a live touch selection").edge(edge))
}

/// Takes `edge`'s knob (above the line for the start, below for the end) and drags it so the text point under the
/// handle lands just inside the character after `to`. Returns the finger's last position.
fn drag_handle(h: &mut Harness, edge: SelectionEdge, to: &[usize]) -> Point<Pixels> {
    let caret = handle(h, edge);
    let finger = match edge {
        SelectionEdge::Start => point(caret.left(), caret.top() - px(6.)),
        SelectionEdge::End => point(caret.left(), caret.bottom() + px(6.)),
    };
    touch_drag(h, TouchPhase::Started, finger, finger);
    assert!(h.read(|ed| ed.touch_selection().unwrap().dragging.is_some()), "the knob takes the finger");
    let offset = caret.center() - finger;
    let mut last = finger;
    for &pos in to {
        let target = h.point_at(pos);
        last = point(target.x - offset.x, target.y - offset.y);
        touch_drag(h, TouchPhase::Moved, finger, last);
    }
    last
}

#[test]
fn long_press_selects_the_word_then_sweeps_by_words_and_release_opens_the_menu() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    let start = h.point_at(8);
    long_press(&mut h, TouchPhase::Started, start, start);
    assert_eq!(selected(&mut h), "select");
    let snapshot = h.read(|ed| ed.touch_selection()).expect("the press made a touch selection");
    assert!(!snapshot.menu_open, "no menu while the finger is down");
    assert!(h.read(|ed| ed.touch_menu()).is_none());

    // The sweep grows the selection a word at a time, from the pressed word.
    let end = h.point_at(15);
    long_press(&mut h, TouchPhase::Moved, start, end);
    assert_eq!(selected(&mut h), "select value");
    long_press(&mut h, TouchPhase::Ended, start, end);
    assert_eq!(selected(&mut h), "select value");

    let snapshot = h.read(|ed| ed.touch_selection()).unwrap();
    assert!(snapshot.menu_open);
    assert!(snapshot.start.left() < snapshot.end.left());
    assert_eq!(snapshot.start.size.width, px(0.), "ends are caret line boxes");
    assert_eq!(snapshot.start.origin, h.caret(6, Assoc::After).origin);
    assert_eq!(snapshot.end.origin, h.caret(18, Assoc::Before).origin);
    let menu = h.read(|ed| ed.touch_menu()).expect("the menu opens on release");
    assert!(menu.has_selection && menu.editable);
    // The menu keeps clear of both ends and their knobs.
    assert!(menu.anchor.top() < snapshot.start.top() && menu.anchor.bottom() > snapshot.end.bottom());
}

#[test]
fn long_press_on_whitespace_places_the_caret_with_a_menu_and_no_handles() {
    let mut h = Harness::new("ab     cd", 600.0, 200.0);
    let at = h.point_at(4);
    long_press(&mut h, TouchPhase::Started, at, at);
    assert!(h.main().is_empty(), "whitespace places the caret");
    let caret = h.main().head();
    assert!((2..=7).contains(&caret));
    // The sweep carries the caret, it doesn't select.
    let to = h.point_at(8);
    long_press(&mut h, TouchPhase::Moved, at, to);
    assert!(h.main().is_empty());
    assert_eq!(h.main().head(), 8);
    long_press(&mut h, TouchPhase::Ended, at, to);
    let snapshot = h.read(|ed| ed.touch_selection()).expect("a caret still gets a menu");
    assert!(snapshot.is_empty() && snapshot.menu_open);
    let menu = h.read(|ed| ed.touch_menu()).unwrap();
    assert!(!menu.has_selection);
    // No handles on a bare caret: only the caret is painted in the caret's colour.
    let color = h.read(|ed| ed.style().caret.color);
    assert_eq!(h.quads_with(color).len(), 1);
}

#[test]
fn handles_are_painted_at_both_ends_and_go_with_the_touch_selection() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    let color = h.read(|ed| ed.style().caret.color);
    let quads = h.quads_with(color);
    // Two bars and two knobs, no caret (the selection isn't empty).
    assert_eq!(quads.len(), 4, "{quads:?}");
    let start = handle(&mut h, SelectionEdge::Start);
    let start_knob = quads.iter().find(|q| q.size.width == 10.0 && q.origin.y < f32::from(start.top())).copied();
    assert!(start_knob.is_some(), "the start's knob sits above its line: {quads:?}");
    let end = handle(&mut h, SelectionEdge::End);
    assert!(quads.iter().any(|q| q.size.width == 10.0 && q.origin.y >= f32::from(end.bottom()) - 0.5), "the end's knob hangs below");

    h.select(Selection::single(SelRange::cursor(0)));
    assert!(h.read(|ed| ed.touch_selection()).is_none());
    // The caret is all that's left in that colour.
    assert_eq!(h.quads_with(color).len(), 1);
}

#[test]
fn dragging_a_handle_moves_that_end_only_and_reopens_the_menu() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    let finger = drag_handle(&mut h, SelectionEdge::End, &[15, 18]);
    assert_eq!(selected(&mut h), "select value");
    assert!(!h.read(|ed| ed.touch_selection().unwrap().menu_open), "the menu steps aside during the drag");
    touch_drag(&mut h, TouchPhase::Ended, finger, finger);
    assert_eq!(selected(&mut h), "select value");
    assert!(h.read(|ed| ed.touch_menu()).is_some());
    assert_eq!(h.read(|ed| ed.touch_selection().unwrap().dragging), None);

    // The start handle now: the end stays at 18.
    let finger = drag_handle(&mut h, SelectionEdge::Start, &[1]);
    touch_drag(&mut h, TouchPhase::Ended, finger, finger);
    assert_eq!(range(&mut h), (1, 18));
}

#[test]
fn dragging_one_handle_past_the_other_swaps_them() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    // Pull the start past the end of "select": the selection now runs from the old end forward, and the finger holds
    // what became the end.
    drag_handle(&mut h, SelectionEdge::Start, &[15]);
    assert_eq!(range(&mut h), (12, 15));
    assert_eq!(h.main().anchor(), 12, "the end that stays is the anchor");
    assert_eq!(h.read(|ed| ed.touch_selection().unwrap().dragging), Some(SelectionEdge::End));

    // And back across again within one drag: the start once more.
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    let finger = drag_handle(&mut h, SelectionEdge::Start, &[15, 1]);
    assert_eq!(range(&mut h), (1, 12));
    assert_eq!(h.main().anchor(), 12);
    assert_eq!(h.read(|ed| ed.touch_selection().unwrap().dragging), Some(SelectionEdge::Start));
    touch_drag(&mut h, TouchPhase::Ended, finger, finger);
    assert_eq!(selected(&mut h), "uick select");
    assert!(h.read(|ed| ed.touch_menu()).is_some());
}

#[test]
fn a_handle_never_collapses_the_selection() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    // The end dragged onto the start stops short: the selection stays as it was.
    drag_handle(&mut h, SelectionEdge::End, &[6]);
    assert_eq!(range(&mut h), (6, 12));
    assert!(h.read(|ed| ed.touch_selection()).is_some());
}

#[test]
fn a_tap_inside_the_selection_reopens_the_menu_and_a_tap_elsewhere_ends_it() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    h.update(|ed, cx| ed.close_touch_menu(cx));
    assert!(h.read(|ed| ed.touch_menu()).is_none());
    assert!(h.read(|ed| ed.touch_selection()).is_some(), "closing the menu keeps the handles");

    let inside = h.point_at(9);
    finger_down(&mut h, inside);
    h.click(inside, 1);
    assert_eq!(selected(&mut h), "select", "the tap didn't move the caret");
    assert!(h.read(|ed| ed.touch_menu()).is_some());

    let outside = h.point_at(2);
    finger_down(&mut h, outside);
    h.click(outside, 1);
    assert!(h.main().is_empty());
    assert_eq!(h.main().head(), 2);
    assert!(h.read(|ed| ed.touch_selection()).is_none());
}

#[test]
fn a_double_tap_selects_the_word_with_handles_and_menu_and_a_double_click_does_not() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    let at = h.point_at(8);
    finger_down(&mut h, at);
    h.click(at, 2);
    assert_eq!(selected(&mut h), "select");
    let snapshot = h.read(|ed| ed.touch_selection()).expect("a double tap is a touch selection");
    assert!(snapshot.menu_open);

    // The same clicks from a mouse select the word and nothing more.
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    let at = h.point_at(8);
    h.click(at, 2);
    assert_eq!(selected(&mut h), "select");
    assert!(h.read(|ed| ed.touch_selection()).is_none());
}

#[test]
fn menu_actions() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    // Copy: the menu closes, the handles stay.
    h.with_window(|ed, window, cx| ed.update(cx, |ed, cx| ed.touch_menu_action(TouchMenuItem::Copy, window, cx)));
    h.frame();
    assert!(h.read(|ed| ed.touch_menu()).is_none());
    assert!(h.read(|ed| ed.touch_selection()).is_some());
    // Select All: everything, still a touch selection, menu open over it.
    h.with_window(|ed, window, cx| ed.update(cx, |ed, cx| ed.touch_menu_action(TouchMenuItem::SelectAll, window, cx)));
    h.frame();
    assert_eq!(range(&mut h), (0, TEXT.len()));
    assert!(h.read(|ed| ed.touch_menu()).is_some());
    // Cut: the text goes, and with it the touch selection.
    h.with_window(|ed, window, cx| ed.update(cx, |ed, cx| ed.touch_menu_action(TouchMenuItem::Cut, window, cx)));
    h.frame();
    assert_eq!(h.text(), "");
    assert!(h.read(|ed| ed.touch_selection()).is_none());
}

#[test]
fn typing_ends_the_touch_selection() {
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    long_press_select(&mut h);
    h.input("x");
    assert_eq!(h.text(), "quick x value");
    assert!(h.read(|ed| ed.touch_selection()).is_none());
    assert!(h.read(|ed| ed.touch_menu()).is_none());
}

#[test]
fn a_long_press_outside_any_text_still_takes_the_nearest_word() {
    // Below the last line: the press lands on the last line's nearest stop, as a click does.
    let mut h = Harness::new(TEXT, 600.0, 200.0);
    let below = point(px(20.), px(150.));
    long_press(&mut h, TouchPhase::Started, below, below);
    long_press(&mut h, TouchPhase::Ended, below, below);
    assert!(h.read(|ed| ed.touch_selection()).is_some());
}
