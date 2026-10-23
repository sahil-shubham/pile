use proptest::prelude::*;

use super::*;
use crate::change::{ChangeSet, Edit};
use crate::selection::Selection;
use crate::syntax::Syntax;

fn lines(doc: &str) -> Vec<LineStyle> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .flat_map(|(start, block)| {
            BlockDecorations::for_block(&text, start, block)
                .set()
                .entries()
                .iter()
                .filter_map(|e| match &e.value {
                    BlockDeco::Line(style) => Some(*style),
                    BlockDeco::Widget(_) => None,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn style(kind: LineKind, quote_depth: u8, list_depth: u8) -> LineStyle {
    LineStyle { kind, quote_depth, list_depth }
}

#[test]
fn every_line_gets_a_style() {
    let item = |first, task| LineKind::Item { ordered: false, task, first };
    assert_eq!(
        lines("# H\n\npara\nmore\n\n- a\n  cont\n- [x] b\n\n> - q\n>   r\n"),
        [
            style(LineKind::Heading(1), 0, 0),
            style(LineKind::Blank, 0, 0),
            style(LineKind::Paragraph, 0, 0),
            style(LineKind::Paragraph, 0, 0),
            style(LineKind::Blank, 0, 0),
            style(item(true, None), 0, 1),
            style(item(false, None), 0, 1),
            style(item(true, Some(true)), 0, 1),
            style(LineKind::Blank, 0, 0),
            style(item(true, None), 1, 1),
            style(item(false, None), 1, 1),
        ]
    );
    assert_eq!(lines("a\r\nb\rc"), [style(LineKind::Paragraph, 0, 0); 3]);
}

fn widgets(doc: &str) -> Vec<BlockWidget> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .flat_map(|(start, block)| {
            BlockDecorations::for_block(&text, start, block)
                .set()
                .entries()
                .iter()
                .filter_map(|e| match &e.value {
                    BlockDeco::Widget(w) => Some(w.clone()),
                    BlockDeco::Line(_) => None,
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn block_widgets() {
    assert_eq!(
        widgets("---\nk: v\n---\n\n```rust title\nx\n```\n\n    code\n\n***\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n"),
        [
            BlockWidget::Frontmatter,
            BlockWidget::CodeCard { fenced: true, language: Some("rust".into()) },
            BlockWidget::CodeCard { fenced: false, language: None },
            BlockWidget::Rule,
            BlockWidget::Table { rows: 3, columns: 2 },
        ]
    );
}

#[test]
fn a_table_grid_is_equal_across_typing_in_a_cell() {
    let doc = "| a | b |\n|---|---|\n| 1 | 2 |\n";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let before = widgets(doc);
    let changes = ChangeSet::of([Edit::insert(22, "xyz")], text.len());
    let new = changes.apply(&text);
    let after = syntax.update(&text, &new, &changes);
    let (start, block) = after.blocks().next().unwrap();
    let widget = BlockDecorations::for_block(&new, start, block);
    assert!(widget.set().entries().iter().any(|e| before.iter().any(|b| e.value == BlockDeco::Widget(b.clone()))));
}

#[test]
#[should_panic(expected = "crosses a line break")]
fn nothing_inline_may_cross_a_line_break() {
    InlineDecorations::new("a\nb", vec![Entry { from: 0, to: 3, value: InlineDeco::Replace(None) }]);
}

#[test]
fn a_style_over_two_lines_is_a_mark_per_line() {
    let text = Text::from_str("==a\nb==");
    let syntax = Syntax::parse(&text);
    let (start, block) = syntax.blocks().next().unwrap();
    let decos = InlineDecorations::for_block(&text, start, block, &Reveal::default());
    let marks: Vec<(usize, usize)> = decos
        .set()
        .entries()
        .iter()
        .filter(|e| e.value == InlineDeco::Mark(InlineStyle::Highlight(Colour::Yellow)))
        .map(|e| (e.from, e.to))
        .collect();
    assert_eq!(marks, [(0, 3), (4, 7)]);
}

fn token() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(
        &[
            "a", " ", "\n", "\r\n", "\r", "**", "*", "_", "`", "==", "<mark>", "</mark>", "[", "]", "(", ")", "# ", "- ", "> ", "[ ] ",
            "```", "|", "|---|", "\\", "https://x.y", "[[a|b]]", "![[a.png]]", "[a]: /u", "\n\n", "é",
        ][..],
    )
}

proptest! {
    #![proptest_config(crate::proptest_config(500))]

    /// For any document and caret, decorations build (no range crosses a line break), and hides never overlap
    /// a line break or each other's text badly enough to lose it: the shown text keeps every line break.
    #[test]
    fn decorations_build_for_any_document(parts in proptest::collection::vec(token(), 0..40), at in 0.0..=1.0f64) {
        let doc: String = parts.concat();
        let text = Text::from_str(&doc);
        let syntax = Syntax::parse(&text);
        let caret = text.floor_char_boundary((at * text.len() as f64) as usize);
        let none = ChangeSet::empty(text.len());
        let reveal = Reveal::compute(&syntax, &Selection::cursor(caret), crate::reveal::RevealInput { freeze: None }, &Reveal::default(), none.desc());
        for (start, block) in syntax.blocks() {
            let inline = InlineDecorations::for_block(&text, start, block, &reveal);
            let block_text = text.slice_to_string(start..start + block.len());
            for e in inline.set().entries() {
                prop_assert!(!block_text[e.from..e.to].contains(['\n', '\r']));
            }
            let lines = BlockDecorations::for_block(&text, start, block);
            let line_count = lines.set().entries().iter().filter(|e| matches!(e.value, BlockDeco::Line(_))).count();
            let expected = block_text.split_inclusive('\n').flat_map(split_cr).count().max(1);
            prop_assert_eq!(line_count, expected);
        }
    }
}
