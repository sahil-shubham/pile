//! The line under a final code block or table (row 139, `e6/code-images.md` §1.5): ↓ reaches an empty line under
//! the card or grid that writes nothing until typed in, and typing there makes a paragraph, not a code line or a
//! table row.

use pile_markdown::syntax::BlockKind;
use pile_markdown::{Assoc, Selection};

use super::{Harness, caret_y};

fn down_then_type(text: &str, start: usize, expected: &str) {
    let mut h = Harness::new(text, 600., 400.);
    h.select(Selection::cursor(start));
    let bottom = h.read(|ed| {
        let (i, _, _) = ed.state().syntax().block_at(start).unwrap();
        let layout = &ed.view.laid[&i];
        let p = ed.view.placement.unwrap();
        let end = layout.card.as_ref().map(|c| c.end).or(layout.grids.last().map(|g| g.bottom)).unwrap();
        p.origin_y() + ed.view.heights.top_of(i) + end
    });
    for _ in 0..4 {
        if h.head() == text.len() {
            break;
        }
        h.press("down");
    }
    assert_eq!(h.head(), text.len(), "{text:?}: ↓ reaches the document's end");
    assert_eq!(h.text(), text, "nothing written by standing there");
    let main = h.main();
    let caret = h.caret(main.head(), main.assoc().unwrap_or(Assoc::After));
    assert!(caret_y(caret) > bottom, "{text:?}: on a line under the card or grid ({caret:?}, bottom {bottom})");

    h.input("x");
    assert_eq!(h.text(), expected);
    assert_eq!(h.head(), expected.len());
    let kind = h.read(|ed| {
        let syntax = ed.state().syntax();
        syntax.block(syntax.len_blocks() - 1).unwrap().1.kind()
    });
    assert_eq!(kind, BlockKind::Paragraph, "{expected:?}: a paragraph, not a code line or a table row");
}

#[test]
fn down_from_a_final_code_block_lands_on_an_empty_line_that_writes_nothing_until_typed_in() {
    down_then_type("```\ncode\n```\n", 5, "```\ncode\n```\nx");
    down_then_type("```\ncode\n```", 5, "```\ncode\n```\nx");
    down_then_type("| a | b |\n| - | - |\n| 1 | 2 |\n", 22, "| a | b |\n| - | - |\n| 1 | 2 |\n\nx");
    down_then_type("| a | b |\n| - | - |\n| 1 | 2 |", 22, "| a | b |\n| - | - |\n| 1 | 2 |\n\nx");
}

#[test]
fn typing_after_enter_leaves_a_final_table_writes_no_second_blank_line() {
    // Enter in the last row leaves the table with a blank line (D7); the line the caret is on is real, a paragraph.
    let text = "| a | b |\n| - | - |\n| 1 | 2 |";
    let mut h = Harness::new(text, 600., 400.);
    h.select(Selection::cursor(text.len()));
    h.press("enter");
    let left = h.text();
    assert!(left.ends_with("|\n\n"), "{left:?}");
    h.input("z");
    assert_eq!(h.text(), format!("{left}z"));
}

#[test]
fn a_fence_its_last_line_doesnt_close_gets_no_virtual_line() {
    // A shorter fence, or the other character, doesn't close: the last line is code, and typing under it would be
    // too.
    for text in ["````\ncode\n```", "~~~\ncode\n```", "```\ncode\n~~~", "```"] {
        let mut h = Harness::new(text, 600., 400.);
        assert!(!h.read(|ed| ed.view.laid[&0].plan.virtual_tail), "{text:?}");
    }
    let mut h = Harness::new("````\ncode\n`````", 600., 400.);
    assert!(h.read(|ed| ed.view.laid[&0].plan.virtual_tail), "a longer fence closes");
}

#[test]
fn the_virtual_line_keeps_the_fences_end_apart_and_counts_in_the_height_estimate() {
    let text = "```\ncode\n```";
    let mut h = Harness::new(text, 600., 400.);
    // The closing fence's end and the virtual line are one position, two sides.
    h.select(Selection::cursor(5));
    let before = h.caret(text.len(), Assoc::Before);
    let after = h.caret(text.len(), Assoc::After);
    assert!(caret_y(after) > caret_y(before), "the virtual line is under the fence line");
    let estimate = |h: &mut Harness| {
        h.read(|ed| {
            let (start, block) = ed.state().syntax().block(0).unwrap();
            ed.view.oracle.estimate(ed.state().doc(), start, block)
        })
    };
    let with = estimate(&mut h);
    let line = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    // With a final line break the line under the card is real, and the estimate counts no virtual row.
    let without = estimate(&mut Harness::new("```\ncode\n```\n", 600., 400.));
    assert!((with - without - line).abs() < 0.5, "the estimate counts the virtual row: {with} vs {without}");
}
