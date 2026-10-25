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
                    BlockDeco::Widget(_) | BlockDeco::Math(_) => None,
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
                    BlockDeco::Line(_) | BlockDeco::Math(_) => None,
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

/// Each formula of `doc` as its block decorations give it: its source, TeX and display flag.
fn math(doc: &str) -> Vec<(String, String, bool)> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .flat_map(|(start, block)| {
            BlockDecorations::for_block(&text, start, block)
                .math()
                .map(|(range, m)| (doc[start + range.start..start + range.end].to_string(), m.tex.clone(), m.display))
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn every_formula_is_a_block_decoration_with_its_tex() {
    let doc = "a $x^2$ and $5 and $10\n\n$$\na \\\\ b\n$$\n\n```math\n\\int f\n```\n\n```python\nx = 1\n```\n";
    assert_eq!(
        math(doc),
        [
            ("$x^2$".into(), "x^2".into(), false),
            ("$$\na \\\\ b\n$$".into(), "\na \\\\ b\n".into(), true),
            ("```math\n\\int f\n```".into(), "\\int f\n".into(), true),
        ]
    );
    // A math block is still a code card, with its language as written (row 94).
    assert!(widgets("```math\nx\n```\n").contains(&BlockWidget::CodeCard { fenced: true, language: Some("math".into()) }));
}

#[test]
fn formulas_come_from_the_parse_and_not_the_caret() {
    // I4: what a formula's line is sized by can't depend on the caret; the reveal only shows its `$`s.
    let doc = "see $\\frac{a}{b}$ here";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let (start, block) = syntax.blocks().next().unwrap();
    let blocks = BlockDecorations::for_block(&text, start, block);
    assert_eq!(blocks.math().count(), 1);
    let none = crate::change::ChangeSet::empty(text.len());
    let styles = |caret: usize| {
        let reveal = Reveal::compute(&text, &syntax, &Selection::cursor(caret), crate::reveal::RevealInput { freeze: None }, &Reveal::default(), none.desc());
        let decos = InlineDecorations::for_block(&text, start, block, &reveal);
        decos.set().entries().iter().map(|e| (e.from..e.to, e.value.clone())).collect::<Vec<_>>()
    };
    let (inside, outside) = (styles(8), styles(0));
    let math = InlineDeco::Mark(InlineStyle::Math);
    for decos in [&inside, &outside] {
        assert!(decos.contains(&(4..17, math.clone())), "{decos:?}");
    }
    assert!(inside.contains(&(4..5, InlineDeco::Mark(InlineStyle::Marker))) && inside.contains(&(16..17, InlineDeco::Mark(InlineStyle::Marker))));
    assert!(outside.contains(&(4..5, InlineDeco::Replace(None))) && outside.contains(&(16..17, InlineDeco::Replace(None))));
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

/// The inline decorations of `doc`'s first block with no reveal, as `(text, value)`.
fn page_decorations(doc: &str) -> Vec<(String, InlineDeco)> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let (start, block) = syntax.blocks().next().unwrap();
    let decos = InlineDecorations::for_block(&text, start, block, &Reveal::default());
    decos.set().entries().iter().map(|e| (doc[start + e.from..start + e.to].to_string(), e.value.clone())).collect()
}

#[test]
fn the_html_subset_is_styled_and_its_tags_hide() {
    let decos = page_decorations("H<sub>2</sub>O x<sup>*2*</sup> <u>u</u> <b>no</b>");
    let has = |s: &str, v: InlineDeco| decos.contains(&(s.to_string(), v));
    assert!(has("<sub>2</sub>", InlineDeco::Mark(InlineStyle::Sub)));
    assert!(has("<sup>*2*</sup>", InlineDeco::Mark(InlineStyle::Sup)));
    assert!(has("*2*", InlineDeco::Mark(InlineStyle::Emphasis)));
    assert!(has("<u>u</u>", InlineDeco::Mark(InlineStyle::Underline)));
    for tag in ["<sub>", "</sub>", "<sup>", "</sup>", "<u>", "</u>"] {
        assert!(has(tag, InlineDeco::Replace(None)), "{tag} hides");
    }
    // Other HTML is faint source.
    assert!(has("<b>", InlineDeco::Mark(InlineStyle::Html)) && has("</b>", InlineDeco::Mark(InlineStyle::Html)));
    // A subscript over a soft break is a mark per line.
    let decos = page_decorations("<sub>a\nb</sub>");
    let subs: Vec<&str> = decos.iter().filter(|(_, v)| *v == InlineDeco::Mark(InlineStyle::Sub)).map(|(s, _)| s.as_str()).collect();
    assert_eq!(subs, ["<sub>a", "b</sub>"]);
}

#[test]
fn a_br_breaks_where_it_stands_unless_it_ends_its_line() {
    let breaks = |doc: &str| -> Vec<usize> {
        let text = Text::from_str(doc);
        let syntax = Syntax::parse(&text);
        let (start, block) = syntax.blocks().next().unwrap();
        let decos = InlineDecorations::for_block(&text, start, block, &Reveal::default());
        let widgets = decos.set().entries().iter().filter(|e| e.value == InlineDeco::Replace(Some(InlineWidget::LineBreak)));
        widgets.inspect(|e| assert_eq!(e.from, e.to, "a point")).map(|e| e.from).collect()
    };
    assert_eq!(breaks("a<br>b"), [5]);
    assert_eq!(breaks("a<br><br/>b"), [5, 10]);
    assert_eq!(breaks("a<br>\nb"), [] as [usize; 0], "the line's own break serves");
    assert_eq!(breaks("a<br></sub>"), [5], "an unmatched tag is text");
    assert_eq!(breaks("a<sub>b<br></sub>"), [] as [usize; 0]);
    assert_eq!(breaks("a<sub>x<br></sub>\nb"), [] as [usize; 0], "only markers follow it");
    assert_eq!(breaks("| a<br>b |\n|---|\n"), [7], "in a cell");
    assert_eq!(breaks("`a<br>b`"), [] as [usize; 0], "in code it's code");
    // Under joined line breaks, a `<br>` ending its line keeps the next line apart, as a hard break does.
    let joins = |doc: &str| {
        let text = Text::from_str(doc);
        let syntax = Syntax::parse(&text);
        let (start, block) = syntax.blocks().next().unwrap();
        let infos = line_infos(&text, start, block, doc, 0);
        soft_breaks(block, &infos, LineBreaks::Joined)
    };
    assert_eq!(joins("a<br>\nb"), [false, false]);
    assert_eq!(joins("a<u>x<br/></u>\nb"), [false, false]);
    assert_eq!(joins("a<br>c\nb"), [true, false]);
    assert_eq!(joins("a\nb"), [true, false]);
    // Source mode shows the tag and breaks nowhere.
    for (block_text, decos) in source_decorations("a<br>b <sub>x</sub>") {
        assert!(decos.set().entries().iter().all(|e| matches!(e.value, InlineDeco::Mark(_))), "{block_text:?}");
    }
}

/// Every block's inline decorations in source mode.
fn source_decorations(doc: &str) -> Vec<(String, InlineDecorations)> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .map(|(start, block)| {
            let block_text = text.slice_to_string(start..start + block.len());
            let infos = line_infos(&text, start, block, &block_text, 0);
            (block_text, InlineDecorations::for_lines(&text, start, block, &Reveal::default(), &infos, 0, ViewMode::Source))
        })
        .collect()
}

#[test]
fn source_mode_hides_nothing_and_marks_every_marker() {
    let doc = "# Title\n\n- [x] done **b** [l](https://u) H<sub>2</sub>O a<br>b\n  > quote\n\nSetext\n---\n\n| a | b |\n|---|---|\n| c | d |\n\n```rs\nx\n```\n\n***\n";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    for ((block_text, decos), (_, block)) in source_decorations(doc).into_iter().zip(syntax.blocks()) {
        let entries = decos.set().entries();
        assert!(entries.iter().all(|e| matches!(e.value, InlineDeco::Mark(_))), "nothing hides or becomes a widget in {block_text:?}");
        let marked = |range: &Range<usize>, style: InlineStyle| {
            split_lines(&block_text, range.clone()).iter().all(|piece| {
                entries.iter().any(|e| e.value == InlineDeco::Mark(style) && e.from <= piece.start && piece.end <= e.to)
            })
        };
        for span in block.spans() {
            match span.kind {
                SpanKind::Marker(_) | SpanKind::TaskMarker { .. } => {
                    assert!(marked(&span.range, InlineStyle::Marker), "{:?} at {:?} in {block_text:?}", span.kind, span.range);
                }
                SpanKind::Url => assert!(marked(&span.range, InlineStyle::Url), "the URL shows in {block_text:?}"),
                _ => {}
            }
        }
    }
}

#[test]
fn source_mode_is_the_same_whatever_the_reveal() {
    // The page reveals around the caret; source shows everything always, so a reveal changes nothing.
    let doc = "a **b** [c](u) `d`\n";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let (start, block) = syntax.blocks().next().unwrap();
    let infos = line_infos(&text, start, block, doc, 0);
    let none = InlineDecorations::for_lines(&text, start, block, &Reveal::default(), &infos, 0, ViewMode::Source);
    let caret = Selection::cursor(4);
    let reveal = Reveal::compute(&text, &syntax, &caret, crate::reveal::RevealInput { freeze: None }, &Reveal::default(), ChangeSet::empty(text.len()).desc());
    let revealed = InlineDecorations::for_lines(&text, start, block, &reveal, &infos, 0, ViewMode::Source);
    assert_eq!(none, revealed);
}

fn token() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(
        &[
            "a", " ", "\n", "\r\n", "\r", "**", "*", "_", "`", "==", "<mark>", "</mark>", "[", "]", "(", ")", "# ", "- ", "> ", "[ ] ",
            "```", "|", "|---|", "\\", "https://x.y", "[[a|b]]", "![[a.png]]", "[a]: /u", "\n\n", "é", "<sub>", "</sub>", "<sup>", "</sup>",
            "<u>", "</u>", "<br>", "<br/>", "<img src=a.png>",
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
        let reveal = Reveal::compute(&text, &syntax, &Selection::cursor(caret), crate::reveal::RevealInput { freeze: None }, &Reveal::default(), none.desc());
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

proptest! {
    #![proptest_config(crate::proptest_config(500))]

    /// The one-sweep line table equals asking line by line, and decorating any run of whole lines equals the
    /// block's decorations over those lines: what lets an editor decorate the part of a long list it shows.
    #[test]
    fn line_infos_and_partial_decorations_agree_with_the_whole_block(
        parts in proptest::collection::vec(prop_oneof![token(), proptest::sample::select(&["  - ", "    ", "1. ", "\t", "    code", "> > "][..])], 0..40),
        at in 0.0..=1.0f64,
        cut in (0usize..8, 0usize..8),
    ) {
        let doc: String = parts.concat();
        let text = Text::from_str(&doc);
        let syntax = Syntax::parse(&text);
        let caret = text.floor_char_boundary((at * text.len() as f64) as usize);
        let none = ChangeSet::empty(text.len());
        let reveal = Reveal::compute(&text, &syntax, &Selection::cursor(caret), crate::reveal::RevealInput { freeze: None }, &Reveal::default(), none.desc());
        for (start, block) in syntax.blocks() {
            let block_text = text.slice_to_string(start..start + block.len());
            let infos = line_infos(&text, start, block, &block_text, 0);
            let styles: Vec<LineStyle> = BlockDecorations::for_block(&text, start, block)
                .set()
                .entries()
                .iter()
                .filter_map(|e| match e.value { BlockDeco::Line(s) => Some(s), BlockDeco::Widget(_) | BlockDeco::Math(_) => None })
                .collect();
            prop_assert_eq!(infos.iter().map(|l| l.style).collect::<Vec<_>>(), styles);
            for line in &infos {
                prop_assert_eq!(line.style, line_style(block, line.start, &block_text[line.start..line.end]));
                prop_assert_eq!(line.prefix, line_prefix(block, &block_text, line.start));
            }
            let (a, b) = (cut.0.min(infos.len() - 1), cut.1.min(infos.len() - 1));
            let (a, b) = (a.min(b), a.max(b));
            // A sweep that starts at a later line agrees with the whole one.
            let from = infos[a].start;
            prop_assert_eq!(&line_infos(&text, start, block, &block_text[from..], from)[..], &infos[a..]);
            let lines = infos[a].start..infos[b].end;
            // The context `for_lines` documents: no span reaching in starts before the lines' run of non-blank
            // lines.
            let blank = |l: &LineInfo| block_text[l.start..l.end].trim().is_empty();
            let run = (0..=a).rev().take_while(|&i| i == a || !blank(&infos[i])).last().unwrap_or(a);
            let whole = InlineDecorations::for_block(&text, start, block, &reveal);
            let part = InlineDecorations::for_lines(&text, start, block, &reveal, &infos[a..=b], infos[run].start, ViewMode::Page);
            let inside = |e: &&Entry<InlineDeco>| e.from >= lines.start && e.to <= lines.end && !(e.from == e.to && (e.from == lines.end && lines.start < lines.end));
            let mut expected: Vec<&Entry<InlineDeco>> = whole.set().entries().iter().filter(inside).collect();
            let mut got: Vec<&Entry<InlineDeco>> = part.set().entries().iter().filter(inside).collect();
            expected.sort_by_key(|e| (e.from, e.to, format!("{:?}", e.value)));
            got.sort_by_key(|e| (e.from, e.to, format!("{:?}", e.value)));
            prop_assert_eq!(got, expected);
        }
    }
}
