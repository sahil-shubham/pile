//! Writing feel (`research/editor-core/writing-feel.md` §4) as the editor shows it: a block marker in the line as
//! its source while the caret is in it (W10: a heading's `#`s on the caret's line, an item's bullet, number or box
//! and a quote's `>` once the caret steps into them), never changing a height; the line being typed read as typed
//! text until it commits, in one step the scroll anchor absorbs (W1, W5, I4′); and a quote's first line typed key
//! by key, through a window resize, lays out as the same line laid out fresh (`writing-sessions.md` B8).

use gpui::{px, size};
use pile_markdown::syntax::BlockKind;
use pile_markdown::{Assoc, Config, EnterMode, Selection};

use super::Harness;
use crate::layout::Gutter;
use crate::style::EditorStyle;

fn line_mode(text: &str, width: f32, height: f32) -> Harness {
    let config = Config { enter: EnterMode::Line, ..Config::default() };
    Harness::build(text, width, height, EditorStyle { max_width: None, ..EditorStyle::default() }, config)
}

/// The window x of the text column's left edge.
fn column_left(h: &mut Harness) -> f32 {
    h.read(|ed| ed.view.placement.unwrap().column_left)
}

/// What the unit holding `pos` draws left of its text (`""`, `•`, `[ ]`, `1.`…) and its height.
fn unit_look(h: &mut Harness, pos: usize) -> (String, f32) {
    h.read(|ed| {
        let (i, start, _) = ed.state().syntax().block_at(pos).unwrap();
        let layout = &ed.view.laid[&i];
        let unit = layout.slots[layout.plan.unit_at(pos - start)].unit.as_ref().unwrap();
        let gutter = match &unit.gutter {
            Some(Gutter::Marker(line)) => line.text.to_string(),
            Some(Gutter::Bullet { shape, .. }) => shape.glyph().to_string(),
            Some(Gutter::Checkbox { checked, .. }) => (if *checked { "[x]" } else { "[ ]" }).to_string(),
            None => String::new(),
        };
        (gutter, unit.height())
    })
}

#[test]
fn the_caret_heading_line_shows_its_marker_in_the_line() {
    let mut h = Harness::new("Intro\n\n", 700., 400.);
    h.press("cmd-down");
    h.input("## Agenda");
    let heading = "Intro\n\n".len();
    // In the line, muted, before the text: the text moves right by its width, the row keeps its height.
    assert_eq!(h.read(|ed| ed.shown_text(heading)).as_deref(), Some("## Agenda"));
    let shown_x = f32::from(h.caret(heading + 3, Assoc::After).origin.x);
    let height = unit_look(&mut h, heading).1;
    assert!(shown_x > column_left(&mut h) + 10.0, "the text starts after the `## `");

    // The caret leaves: the marker hides, the text starts at the column's edge, nothing changes height.
    h.select(Selection::cursor(0));
    assert_eq!(h.read(|ed| ed.shown_text(heading)).as_deref(), Some("Agenda"));
    let hidden_x = f32::from(h.caret(heading + 3, Assoc::After).origin.x);
    assert!((hidden_x - column_left(&mut h)).abs() < 0.5 && hidden_x < shown_x, "{hidden_x} {shown_x}");
    assert_eq!(unit_look(&mut h, heading).1, height);
    // Back on it, anywhere on the line: the marker again.
    h.select(Selection::cursor(heading + 5));
    assert_eq!(h.read(|ed| ed.shown_text(heading)).as_deref(), Some("## Agenda"));
    assert_eq!(f32::from(h.caret(heading + 3, Assoc::After).origin.x), shown_x);
}

#[test]
fn a_hash_shows_as_typed_and_its_space_makes_a_heading_at_once() {
    let mut h = line_mode("", 700., 400.);
    h.input("#");
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("#"), "a bare marker is text (W2)");
    h.input(" ");
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("# "), "`# ` is a heading, its marker in the line");
    // `###` stays text until its space too.
    h.press("enter");
    h.input("###");
    assert_eq!(h.read(|ed| ed.shown_text(3)).as_deref(), Some("###"));
    h.input(" T");
    assert_eq!(h.read(|ed| ed.shown_text(3)).as_deref(), Some("### T"));
}

#[test]
fn left_into_a_task_shows_its_source_and_right_draws_the_box_again() {
    let mut h = Harness::new("Plan\n- [ ] pack\n", 700., 400.);
    let item = "Plan\n".len();
    h.select(Selection::cursor(item + 6));
    assert_eq!((h.read(|ed| ed.shown_text(item)).as_deref(), unit_look(&mut h, item).0.as_str()), (Some("pack"), "[ ]"));
    let (_, height) = unit_look(&mut h, item);
    let text_x = f32::from(h.caret(item + 6, Assoc::After).origin.x);
    h.press("left");
    assert_eq!(h.main().head(), item + 5);
    // The source in the line, no box: the text moves right of `- [ ] `, the row's height is the same.
    assert_eq!((h.read(|ed| ed.shown_text(item)).as_deref(), unit_look(&mut h, item)), (Some("- [ ] pack"), (String::new(), height)));
    assert!(f32::from(h.caret(item + 6, Assoc::After).origin.x) > text_x);
    // A click in the shown source puts the caret there (inside the box's brackets); the keys after it come once
    // the pointer's freeze is over, as a writer's do.
    let p = h.point_at(item + 3);
    h.click(p, 1);
    h.cx.advance_clock(crate::editor::FREEZE_TAIL);
    assert_eq!(h.main().head(), item + 3);
    assert_eq!(h.read(|ed| ed.shown_text(item)).as_deref(), Some("- [ ] pack"));
    // → to where the text starts draws the box again, the text back where it was.
    h.press("right right right");
    assert_eq!(h.main().head(), item + 6);
    assert_eq!((h.read(|ed| ed.shown_text(item)).as_deref(), unit_look(&mut h, item).0.as_str()), (Some("pack"), "[ ]"));
    assert_eq!(f32::from(h.caret(item + 6, Assoc::After).origin.x), text_x);
    // ⌘← from inside the marker lands where the text starts.
    h.press("left left cmd-left");
    assert_eq!(h.main().head(), item + 6);
}

/// The display ranges struck through in the unit holding `pos`.
fn struck(h: &mut Harness, pos: usize) -> Vec<std::ops::Range<usize>> {
    h.read(|ed| {
        let (i, start, _) = ed.state().syntax().block_at(pos).unwrap();
        let layout = &ed.view.laid[&i];
        layout.slots[layout.plan.unit_at(pos - start)].unit.as_ref().unwrap().text_struck().to_vec()
    })
}

/// A ticked task's text is struck; its `- [x] ` shown as source is not (Obsidian's way).
#[test]
fn a_ticked_tasks_shown_source_is_not_struck() {
    let mut h = Harness::new("Plan\n- [x] pack\n", 700., 400.);
    let item = "Plan\n".len();
    h.select(Selection::cursor(item + 6));
    assert_eq!(struck(&mut h, item), vec![0..4], "drawn: the text struck");
    h.press("left");
    assert_eq!(h.read(|ed| ed.shown_text(item)).as_deref(), Some("- [x] pack"));
    let runs = struck(&mut h, item);
    assert!(runs.iter().all(|r| r.start >= 6) && runs.iter().map(|r| r.end).max() == Some(10), "{runs:?}");
}

/// An item whose text is a quote (`- > q`): the caret in the `>` shows only `> `, the bullet still drawn.
#[test]
fn a_quote_in_an_item_shows_its_own_marker_with_the_bullet_drawn() {
    let mut h = Harness::new("Plan\n- > quote\n", 700., 400.);
    let item = "Plan\n".len();
    h.select(Selection::cursor(item + 4));
    let drawn = unit_look(&mut h, item).0;
    assert!(!drawn.is_empty(), "a bullet");
    h.press("left");
    assert_eq!(h.main().head(), item + 3);
    assert_eq!(h.read(|ed| ed.shown_text(item)).as_deref(), Some("> quote"));
    assert_eq!(unit_look(&mut h, item).0, drawn, "the bullet stays drawn");
    h.press("left");
    assert_eq!(h.main().head(), item + 2, "the `>`'s start: the marker's first stop");
    h.press("left");
    assert_eq!(h.main().head(), item - 1, "then the line above, never the hidden `- `");
}

/// I4 under W10: a heading's `#`s shown as their source can make its line wrap; the line keeps the rows that takes
/// whether or not the caret is on it, so moving through headings never changes a height.
#[test]
fn a_shown_heading_marker_never_changes_a_height() {
    for words in 1..40 {
        let text = format!("## {}", vec!["word"; words].join(" "));
        let mut h = Harness::new(&format!("{text}\n\nend"), 300., 800.);
        h.select(Selection::cursor(text.len() + 2));
        let away = h.read(|ed| ed.content_height());
        h.select(Selection::cursor(0));
        let shown = h.read(|ed| ed.shown_text(0)).unwrap();
        assert!(shown.starts_with("##"), "{shown:?}");
        assert_eq!(h.read(|ed| ed.content_height()), away, "{text:?}");
    }
}

/// A list item, a task or a quote holds the rows its drawn text takes and no more: a line that only just fits beside
/// its bullet, box or bar has no empty row under it, so the next item sits right under it (feedback 2026-11-02 and
/// -16). ← into the marker shows its source, and the line may take one more row until the caret leaves it.
#[test]
fn an_item_holds_only_the_rows_its_drawn_text_takes() {
    for marker in ["- [ ] ", "1. ", "- ", "> "] {
        for words in 1..40 {
            let text = format!("{marker}{}", vec!["word"; words].join(" "));
            let doc = format!("{text}\n\nend");
            let mut h = Harness::new(&doc, 300., 800.);
            h.select(Selection::cursor(doc.len()));
            let (rows, height, line) = h.read(|ed| {
                let (i, _, _) = ed.state().syntax().block_at(0).unwrap();
                let layout = &ed.view.laid[&i];
                let unit = layout.slots[layout.plan.unit_at(0)].unit.as_ref().unwrap();
                (unit.rows(), unit.height(), unit.line_height)
            });
            assert_eq!(height, line * rows as f32, "{text:?}: {rows} drawn rows");
            let away = h.read(|ed| ed.content_height());
            h.select(Selection::cursor(marker.len()));
            h.press("left");
            assert!(h.read(|ed| ed.shown_text(0)).unwrap().starts_with(marker.trim_end()));
            let more = h.read(|ed| ed.content_height()) - away;
            assert!(more.abs() < 0.5 || (more - line).abs() < 0.5, "{text:?}: at most one row more with the marker shown");
            h.select(Selection::cursor(doc.len()));
            assert_eq!(h.read(|ed| ed.content_height()), away, "{text:?}: back once the caret leaves");
        }
    }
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

/// Sahil, 2026-10-26: `- ` typed on the line under a text line made that line a heading once the caret left. A
/// lone `-` is never a setext underline (pile's reading, as Obsidian's): `- ` stays the empty item it showed as
/// it was typed, `-` stays text, and the line above keeps its paragraph row, away from the line and back on it.
/// Two dashes still underline, as every reader says.
#[test]
fn a_dash_typed_under_text_never_makes_the_line_above_a_heading() {
    let body = |h: &mut Harness| f32::from(h.read(|ed| ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    let row = |h: &mut Harness| f32::from(h.caret(0, Assoc::After).size.height);
    for (typed, gutter, heading) in [("- ", "•", false), ("-", "", false), ("--", "", true)] {
        let mut h = line_mode("something\n\nend", 700., 400.);
        h.select(Selection::cursor("something".len()));
        h.press("enter");
        h.input(typed);
        let item = "something\n".len();
        assert_eq!(h.text(), format!("something\n{typed}\n\nend"));
        assert!(row(&mut h) <= body(&mut h), "{typed:?}: `something` stays a paragraph while typed under");
        // Leave the line: click `end`, then come back with the arrows.
        let end = h.text().len() - 1;
        let p = h.point_at(end);
        h.click(p, 1);
        assert_eq!(h.read(|ed| ed.state().provisional()), None, "the click committed the line");
        let kind = h.read(|ed| ed.state().syntax().block_at(0).unwrap().2.kind());
        if heading {
            assert!(row(&mut h) > body(&mut h), "{typed:?}: two dashes underline `something`");
            assert_eq!(kind, BlockKind::Heading { level: 2, setext: true });
            continue;
        }
        assert!(row(&mut h) <= body(&mut h), "{typed:?}: `something` keeps its paragraph row once the line is left");
        assert_eq!(kind, BlockKind::Paragraph, "{typed:?}");
        assert_eq!(unit_look(&mut h, item + typed.len()).0, gutter, "{typed:?}: what the typed line draws");
        h.press("up up");
        assert!(row(&mut h) <= body(&mut h), "{typed:?}: and back on it");
        assert_eq!(h.text(), format!("something\n{typed}\n\nend"), "no byte changed");
    }
}

/// B8 (seen once headful): a quote's first line typed key by key, the window resized partway as the headful
/// replay does, drew its letters spread apart. Every caret stop on the typed line stands where it does on the same
/// text laid out fresh, so no stale shaping survives the typing or the resize: with the caret after the text, the
/// `>` drawn as the quote's bar, and with it in the `>`, shown as its source (W10).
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
    for caret in [line.len(), 0] {
        typed.select(Selection::cursor(caret));
        fresh.select(Selection::cursor(caret));
        assert_eq!(typed.read(|ed| ed.shown_text(0)), fresh.read(|ed| ed.shown_text(0)));
        for pos in 2..=line.len() {
            let (a, b) = (typed.caret(pos, Assoc::Before), fresh.caret(pos, Assoc::Before));
            assert!((f32::from(a.origin.x) - f32::from(b.origin.x)).abs() < 0.5, "x at {pos}: typed {a:?}, fresh {b:?}");
            assert_eq!(a.origin.y, b.origin.y, "row at {pos}");
        }
    }
}
