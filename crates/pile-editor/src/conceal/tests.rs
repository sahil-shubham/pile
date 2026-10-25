// Runs are ranges; a one-run list is the normal case here, not a mistaken `Vec` of a range.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;

use pile_markdown::decoration::{InlineDecorations, InlineStyle, InlineWidget, LineKind, LineStyle, line_infos};
use pile_markdown::{LineBreaks, ViewMode};
use pile_markdown::reveal::{Reveal, RevealInput};
use pile_markdown::syntax::Syntax;
use pile_markdown::{ChangeSet, Selection, Text};
use proptest::prelude::*;
use smallvec::SmallVec;

use super::*;

const PLAIN: LineStyle = LineStyle { kind: LineKind::Paragraph, quote_depth: 0, list_depth: 0 };

fn map(src: &str, prefix: usize, hidden: &[Range<usize>]) -> ConcealMap {
    ConcealMap::new(src.len(), prefix, hidden.iter().cloned(), [])
}

/// `src` with every byte inside a hidden run dropped: the naive cut the map must agree with.
fn cut(src: &str, map: &ConcealMap) -> String {
    src.char_indices().filter(|(i, _)| !map.hidden().iter().any(|h| h.contains(i))).map(|(_, c)| c).collect()
}

/// A hand-made display line over `src` (block-relative at 0, no terminator).
fn line(src: &str, map: ConcealMap) -> DisplayLine {
    DisplayLine { src: 0..src.len(), term: 0, text: cut(src, &map), marks: Vec::new(), map, style: PLAIN, collapsed: false }
}

/// Every block's display lines for `doc`, with the caret at `caret` (`None`: nothing revealed), each source line
/// shown as a line (the default).
fn layout(doc: &str, caret: Option<usize>) -> Vec<Vec<DisplayLine>> {
    blocks(doc, caret, LineBreaks::Shown).into_iter().map(|(lines, _)| lines).collect()
}

/// Every block's display lines and soft-break joins under `mode`.
fn blocks(doc: &str, caret: Option<usize>, mode: LineBreaks) -> Vec<(Vec<DisplayLine>, Vec<bool>)> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let reveal = match caret {
        Some(at) => Reveal::compute(&text, &syntax, &Selection::cursor(at), RevealInput { freeze: None }, &Reveal::default(), ChangeSet::empty(text.len()).desc()),
        None => Reveal::default(),
    };
    syntax
        .blocks()
        .map(|(start, block)| {
            let block_text = text.slice_to_string(start..start + block.len());
            let infos = line_infos(&text, start, block, &block_text, 0);
            let inline = InlineDecorations::for_block(&text, start, block, &reveal);
            let joins = pile_markdown::decoration::soft_breaks(block, &infos, mode);
            // As the layout does: a line whose marker shows (W10) hides only what comes before it.
            let shown: Vec<_> = infos.iter().map(|l| pile_markdown::decoration::LineInfo { prefix: pile_markdown::decoration::hidden_prefix(block, l, start, &reveal), ..*l }).collect();
            (display_lines(&block_text, 0, block, &shown, &inline, &joins, false, &Extra::default()), joins)
        })
        .collect()
}

/// Every block's display lines in source mode, as the layout makes them: prefixes not hidden, nothing collapsed.
fn source_layout(doc: &str) -> Vec<Vec<DisplayLine>> {
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    syntax
        .blocks()
        .map(|(start, block)| {
            let block_text = text.slice_to_string(start..start + block.len());
            let infos: Vec<LineInfo> =
                line_infos(&text, start, block, &block_text, 0).into_iter().map(|l| LineInfo { prefix: 0, ..l }).collect();
            let inline = InlineDecorations::for_lines(&text, start, block, &Reveal::default(), &infos, 0, ViewMode::Source);
            display_lines(&block_text, 0, block, &infos, &inline, &vec![false; infos.len()], true, &Extra::default())
        })
        .collect()
}

#[test]
fn source_mode_shows_every_marker_and_hides_nothing() {
    let doc = "# H\n\n- [ ] task [l](u)\n  > q\n\nSetext\n===\n\n| a |\n|---|\n\n```\nx\n```\n";
    let syntax = Syntax::parse(&Text::from_str(doc));
    let mut shown = 0;
    for (lines, (start, _)) in source_layout(doc).iter().zip(syntax.blocks()) {
        for line in lines {
            let src = &doc[start + line.src.start..start + line.src.end];
            assert_eq!(line.text, src, "every byte of the line shows");
            assert!(!line.collapsed, "no line collapses: {src:?}");
            assert!(line.map.hidden().is_empty());
            shown += line.text.len() + line.term;
        }
    }
    assert_eq!(shown, doc.len(), "every line is there, the setext underline and the delimiter row too");
}

/// Every block's units, soft breaks joined.
fn unit_texts(doc: &str) -> Vec<Vec<String>> {
    unit_texts_in(doc, LineBreaks::Joined)
}

fn unit_texts_in(doc: &str, mode: LineBreaks) -> Vec<Vec<String>> {
    blocks(doc, None, mode).into_iter().map(|(lines, joins)| units(lines, &joins).into_iter().map(|u| u.text).collect()).collect()
}

fn texts(lines: &[DisplayLine]) -> Vec<&str> {
    lines.iter().map(|l| l.text.as_str()).collect()
}

// Zed `test_basic_folds` (`fold_map.rs:1836`).
#[test]
fn a_hidden_run_cuts_the_display_text() {
    let src = "abcdefghijkl";
    let m = map(src, 0, &[5..8]);
    assert_eq!(cut(src, &m), "abcdeijkl");
    assert_eq!(m.display_len(), 9);
    assert_eq!(m.to_display(4, Bias::Left), 4);
    assert_eq!(m.to_display(6, Bias::Left), 5);
    assert_eq!(m.to_display(9, Bias::Right), 6);
    assert_eq!(m.to_source(6, Bias::Right), 9);
    assert_eq!((m.to_source(5, Bias::Left), m.to_source(5, Bias::Right)), (5, 8));
}

// Zed `test_adjacent_folds` (`fold_map.rs:1915-1996`): `](`, the URL and `)` hide as separate entries.
#[test]
fn adjacent_runs_merge_into_one_display_offset_with_two_source_ends() {
    let src = "[a](url)";
    let m = map(src, 0, &[0..1, 2..4, 4..7, 7..8]);
    assert_eq!(m.hidden(), [0..1, 2..8]);
    assert_eq!(cut(src, &m), "a");
    assert_eq!((m.to_source(1, Bias::Left), m.to_source(1, Bias::Right)), (2, 8));
    for s in 2..=8 {
        assert_eq!(m.to_display(s, Bias::Left), 1);
    }
}

// Zed `test_overlapping_folds` (`fold_map.rs:1999-2013`).
#[test]
fn overlapping_runs_union() {
    let src = "abcdefghij";
    let m = map(src, 0, &[2..5, 3..7, 4..5, 9..10, 8..10]);
    assert_eq!(m.hidden(), [2..7, 8..10]);
    assert_eq!(cut(src, &m), "abh");
}

#[test]
fn a_run_at_the_line_end_ends_the_display_text() {
    let src = "text**";
    let m = map(src, 0, &[4..6]);
    assert_eq!(m.to_display(6, Bias::Left), m.display_len());
    assert_eq!(m.to_source(4, Bias::Left), 4);
    assert_eq!(m.to_source(4, Bias::Right), 6);
}

#[test]
fn a_run_at_the_line_start_that_is_not_the_prefix_has_two_ends() {
    let src = "**b**";
    let m = map(src, 0, &[0..2, 3..5]);
    assert_eq!(m.to_source(0, Bias::Left), 0);
    assert_eq!(m.to_source(0, Bias::Right), 2);
    assert_eq!(m.clip(1, Bias::Left), 0);
    assert_eq!(m.clip(1, Bias::Right), 2);
}

#[test]
fn the_caret_never_stops_in_or_before_the_prefix_under_either_bias() {
    let src = "- a";
    let m = map(src, 2, &[]);
    assert_eq!(m.hidden(), [0..2]);
    for bias in [Bias::Left, Bias::Right] {
        assert_eq!(m.to_source(0, bias), 2);
        assert_eq!(m.clip(0, bias), 2);
        assert_eq!(m.clip(1, bias), 2);
    }
    // A hidden `**` straight after the prefix merges into it; the rule then gives the merged run's end.
    let src = "- **b**";
    let m = map(src, 2, &[2..4, 5..7]);
    assert_eq!(m.hidden(), [0..4, 5..7]);
    for bias in [Bias::Left, Bias::Right] {
        assert_eq!(m.to_source(0, bias), 4);
    }
    // An item with no text: the caret sits after the bullet.
    let m = map("- ", 2, &[]);
    assert_eq!((m.display_len(), m.to_source(0, Bias::Left)), (0, 2));
}

#[test]
fn an_empty_line_maps_zero_to_zero() {
    let m = map("", 0, &[]);
    assert_eq!((m.display_len(), m.to_display(0, Bias::Left), m.to_source(0, Bias::Right)), (0, 0, 0));
    let blocks = layout("a\n\n\nb", None);
    let lines: Vec<_> = blocks.iter().flatten().collect();
    assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["a", "", "", "b"]);
    assert!(lines.iter().all(|l| !l.collapsed));
    assert_eq!(lines[1].style.kind, LineKind::Blank);
}

#[test]
fn lines_end_at_lf_cr_and_crlf_and_record_their_terminator() {
    let lines = &layout("a\r\nb\rc\nd", None)[0];
    assert_eq!(texts(lines), ["a", "b", "c", "d"]);
    let shape: Vec<_> = lines.iter().map(|l| (l.src.clone(), l.term)).collect();
    assert_eq!(shape, [(0..1, 2), (3..4, 1), (5..6, 1), (7..8, 0)]);
}

// Zed `test_clip_at_line_ends` (`display_map.rs:4320-4336`).
#[test]
fn between_cr_and_lf_clips_to_the_line_end_or_the_next_line_start() {
    let para = &layout("ab\r\ncd", None)[0];
    assert_eq!(texts(para), ["ab", "cd"]);
    assert_eq!(clip(para, 3, Bias::Left), 2);
    assert_eq!(clip(para, 3, Bias::Right), 4);
    assert_eq!(clip(para, 2, Bias::Right), 2);
    assert_eq!(clip(para, 4, Bias::Left), 4);
    // Into a line with a prefix, `Right` lands after it.
    let quote = &layout("> ab\r\n> cd", None)[0];
    assert_eq!(clip(quote, 5, Bias::Right), 8);
    assert_eq!(clip(quote, 5, Bias::Left), 4);
}

#[test]
fn a_task_checkbox_is_a_widget_inside_the_prefix() {
    let lines = &layout("- [x] task", None)[0];
    let line = &lines[0];
    assert_eq!(line.text, "task");
    assert_eq!(line.map.widgets(), [(0, 2..5, InlineWidget::Checkbox { checked: true })]);
    for bias in [Bias::Left, Bias::Right] {
        assert_eq!(line.map.to_source(0, bias), 6);
    }
}

#[test]
fn a_widget_with_no_source_is_never_a_run() {
    let m = ConcealMap::new(5, 0, [1..2], [(3..3, InlineWidget::Checkbox { checked: false })]);
    assert_eq!(m.hidden(), [1..2]);
    assert_eq!(m.widgets(), [(2, 3..3, InlineWidget::Checkbox { checked: false })]);
    assert_eq!(m.display_len(), 4);
    assert_eq!(m.to_source(2, Bias::Left), 3);
}

#[test]
fn an_atom_shows_as_its_placeholder_and_maps_to_its_edges() {
    // `a $x$ b`: the formula 2..5 shown as a placeholder of 4 bytes.
    let m = ConcealMap::with_atoms(8, 0, [], [], [(2..5, 4)]);
    assert_eq!(m.display_len(), 9);
    assert_eq!(m.atoms().collect::<Vec<_>>(), [(2..6, 2..5)]);
    assert_eq!(m.to_display(2, Bias::Left), 2, "before the placeholder");
    assert_eq!(m.to_display(3, Bias::Left), 2, "inside the source: before");
    assert_eq!(m.to_display(5, Bias::Left), 6, "after the placeholder");
    assert_eq!(m.to_display(7, Bias::Left), 8);
    for d in 3..6 {
        assert_eq!(m.to_source(d, Bias::Left), 2, "inside the placeholder, Left is the atom's start");
        assert_eq!(m.to_source(d, Bias::Right), 5, "and Right its end");
    }
    assert_eq!(m.to_source(6, Bias::Left), 5);
    assert_eq!(m.to_source(8, Bias::Left), 7);
}

#[test]
fn an_atom_merges_with_hidden_runs_beside_it_and_a_sourceless_one_is_inserted() {
    // `**$x$**`: the stars hide, the formula is the atom, one run of 0..7.
    let m = ConcealMap::with_atoms(7, 0, [0..2, 5..7], [], [(2..5, 3)]);
    assert_eq!(m.hidden(), [0..7]);
    assert_eq!(m.display_len(), 3);
    assert_eq!(m.to_source(0, Bias::Left), 0);
    assert_eq!(m.to_source(0, Bias::Right), 2, "before the placeholder, Right is the atom's start");
    assert_eq!(m.to_source(3, Bias::Left), 5);
    assert_eq!(m.to_source(3, Bias::Right), 7);
    // A `<br>`'s room: no source, inserted after the hidden tag, its position after it.
    let m = ConcealMap::with_atoms(9, 0, [1..5], [], [(5..5, 3)]);
    assert_eq!(m.display_len(), 8);
    assert_eq!(m.to_display(5, Bias::Left), 4, "the position after the tag shows after the room");
    assert_eq!(m.to_display(1, Bias::Left), 1, "the tag's start before it");
    // Two atoms side by side stay apart.
    let m = ConcealMap::with_atoms(6, 0, [], [], [(0..3, 2), (3..6, 2)]);
    assert_eq!(m.atoms().count(), 2);
}

// Zed `test_inlay_utf8_boundaries` and `test_inlay_utf8_boundary_panic_fix` (`inlay_map.rs:2519, 2581`).
#[test]
fn runs_next_to_multi_byte_text_map_to_char_boundaries() {
    let src = "é**✋**🍐中";
    let (a, b) = ("é".len(), "é**✋".len());
    let m = map(src, 0, &[a..a + 2, b..b + 2]);
    let l = line(src, m.clone());
    assert_eq!(l.text, "é✋🍐中");
    for d in 0..=l.text.len() {
        for bias in [Bias::Left, Bias::Right] {
            let s = m.to_source(d, bias);
            if l.text.is_char_boundary(d) {
                assert!(src.is_char_boundary(s), "display {d} → source {s} ({bias:?})");
            }
            assert!(src.is_char_boundary(l.clip(s, bias)));
        }
    }
    assert_eq!(m.to_source(a, Bias::Left), a);
    assert_eq!(m.to_source(a, Bias::Right), a + 2);
}

// Zed `test_clip_point` (`display_map.rs:4270-4317`).
#[test]
fn clip_inside_a_char_and_inside_a_run() {
    let src = "a✋**b";
    let star = "a✋".len();
    let l = line(src, map(src, 0, &[star..star + 2]));
    // Inside ✋ (bytes 1..4).
    for s in 2..4 {
        assert_eq!(l.clip(s, Bias::Left), 1);
        assert_eq!(l.clip(s, Bias::Right), star + 2, "after ✋ comes the hidden run, whose end `Right` takes");
    }
    // Inside the run.
    assert_eq!(l.clip(star + 1, Bias::Left), star);
    assert_eq!(l.clip(star + 1, Bias::Right), star + 2);
    // Past the end.
    assert_eq!(l.clip(99, Bias::Left), src.len());
}

#[test]
fn a_setext_underline_and_a_table_delimiter_collapse() {
    let heading = &layout("Title\n===\n", None)[0];
    assert_eq!(texts(heading), ["Title", ""]);
    assert_eq!(heading.iter().map(|l| l.collapsed).collect::<Vec<_>>(), [false, true]);
    let table = &layout("| a |\n|---|\n| b |", None)[0];
    assert_eq!(table.iter().map(|l| l.collapsed).collect::<Vec<_>>(), [false, true, false]);
}

#[test]
fn reveal_dependent_hides_and_an_empty_heading_never_collapse() {
    for caret in [None, Some(5)] {
        let code = &layout("```\ncode\n```", caret)[0];
        assert!(code.iter().all(|l| !l.collapsed), "{caret:?}");
    }
    let code = &layout("```\ncode\n```", None)[0];
    assert_eq!(texts(code), ["", "code", ""]);
    // `# ` is an empty heading, its row kept; a bare `#` is text (W2, `writing-feel.md` §4).
    let heading = &layout("# ", None)[0];
    assert_eq!((heading[0].text.as_str(), heading[0].collapsed), ("", false));
    let bare = &layout("#", None)[0];
    assert_eq!((bare[0].text.as_str(), bare[0].collapsed, bare[0].style.kind), ("#", false, LineKind::Paragraph));
}

#[test]
fn marks_project_through_hidden_markers() {
    let lines = &layout("a **b** c", None)[0];
    assert_eq!(lines[0].text, "a b c");
    assert!(lines[0].marks.contains(&(2..3, InlineStyle::Strong)));
    // Revealed, the markers show as `Marker` and the strong mark spans them.
    let lines = &layout("a **b** c", Some(4))[0];
    assert_eq!(lines[0].text, "a **b** c");
    assert!(lines[0].marks.contains(&(2..7, InlineStyle::Strong)));
    assert!(lines[0].marks.contains(&(2..4, InlineStyle::Marker)));
}

#[test]
fn flatten_covers_the_line_with_the_styles_over_each_piece() {
    let marks = [(2..7, InlineStyle::Strong), (2..4, InlineStyle::Marker), (5..7, InlineStyle::Marker), (4..5, InlineStyle::Emphasis)];
    let runs = flatten(&marks, 9);
    let expect: Vec<(Range<usize>, SmallVec<[InlineStyle; 4]>)> = vec![
        (0..2, SmallVec::new()),
        (2..4, [InlineStyle::Strong, InlineStyle::Marker].into_iter().collect()),
        (4..5, [InlineStyle::Strong, InlineStyle::Emphasis].into_iter().collect()),
        (5..7, [InlineStyle::Strong, InlineStyle::Marker].into_iter().collect()),
        (7..9, SmallVec::new()),
    ];
    assert_eq!(runs, expect);
    // Touching marks of one style join; no marks is one plain run; an empty line has none.
    assert_eq!(flatten(&[(0..2, InlineStyle::Code), (2..4, InlineStyle::Code)], 4), [(0..4, [InlineStyle::Code].into_iter().collect())]);
    assert_eq!(flatten(&[], 3), [(0..3, SmallVec::new())]);
    assert!(flatten(&[], 0).is_empty());
}

fn token() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(
        &[
            "a", " ", "\n", "\r\n", "\r", "**", "*", "_", "`", "==", "<mark>", "</mark>", "[", "]", "(", ")", "# ", "- ", "> ", "[ ] ",
            "```", "|", "|---|", "\\", "https://x.y", "[[a|b]]", "![[a.png]]", "[a]: /u", "\n\n", "é", "✋", "🍐", "中", "===",
        ][..],
    )
}

/// The §1.6 round trips over every source and display offset of `m`, and the naive cut.
fn check_map(src: &str, m: &ConcealMap, text: &str) -> Result<(), TestCaseError> {
    prop_assert_eq!(text, cut(src, m));
    let in_run = |s: usize| m.hidden().iter().any(|h| h.start <= s && s <= h.end);
    for bias in [Bias::Left, Bias::Right] {
        let mut last = 0;
        for s in (0..=src.len()).filter(|&s| src.is_char_boundary(s)) {
            let d = m.to_display(s, bias);
            prop_assert!(d >= last, "to_display not monotone at {}", s);
            last = d;
            prop_assert_eq!(m.to_source(d, bias), m.clip(s, bias));
            if !in_run(s) {
                prop_assert_eq!(m.to_source(d, bias), s);
            }
        }
        for d in (0..=text.len()).filter(|&d| text.is_char_boundary(d)) {
            let s = m.to_source(d, bias);
            prop_assert!(src.is_char_boundary(s));
            prop_assert_eq!(m.to_display(s, bias), d);
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    /// For markdown from pile-markdown's parser under any caret, every line round-trips, its display text is the
    /// source minus its hidden runs, and clipping always gives a char boundary.
    #[test]
    fn markdown_lines_round_trip(parts in proptest::collection::vec(token(), 0..40), at in 0.0..=1.0f64) {
        let doc: String = parts.concat();
        let text = Text::from_str(&doc);
        let caret = text.floor_char_boundary((at * text.len() as f64) as usize);
        let syntax = Syntax::parse(&text);
        for ((start, block), lines) in syntax.blocks().zip(layout(&doc, Some(caret))) {
            let block_text = &doc[start..start + block.len()];
            let mut end = 0;
            for l in &lines {
                prop_assert_eq!(l.src.start, end);
                end = l.src.end + l.term;
                let src = &block_text[l.src.clone()];
                check_map(src, &l.map, &l.text)?;
                prop_assert!(!src.contains(['\n', '\r']));
                prop_assert!(!l.collapsed || l.text.is_empty());
                for s in 0..=src.len() + 1 {
                    for bias in [Bias::Left, Bias::Right] {
                        prop_assert!(src.is_char_boundary(l.clip(s, bias)));
                    }
                }
            }
            prop_assert_eq!(end, block_text.len());
        }
    }

    /// Zed `test_random_folds` (`fold_map.rs:2074-2260`): random hides over random text.
    #[test]
    fn random_hides_round_trip(
        chars in proptest::collection::vec(proptest::sample::select(&['a', 'b', ' ', 'é', '✋', '🍐', '中'][..]), 0..30),
        hides in proptest::collection::vec((0..31usize, 0..31usize), 0..6),
        prefix in 0..4usize,
    ) {
        let src: String = chars.iter().collect();
        let bounds: Vec<usize> = (0..=src.len()).filter(|&i| src.is_char_boundary(i)).collect();
        let at = |i: usize| bounds[i.min(bounds.len() - 1)];
        let hidden: Vec<Range<usize>> = hides.iter().map(|&(a, b)| at(a.min(b))..at(a.max(b))).collect();
        let m = ConcealMap::new(src.len(), at(prefix), hidden, []);
        let l = line(&src, m);
        check_map(&src, &l.map, &l.text)?;
    }
}

// --- Soft breaks: a paragraph's lines as one unit (D11, CommonMark's soft break as a space). ---

/// Under `LineBreaks::Joined` (CommonMark's rendering).
#[test]
fn a_paragraphs_lines_join_at_soft_breaks_with_one_space() {
    assert_eq!(unit_texts("one\ntwo\nthree\n"), [["one two three"]]);
    // Trailing spaces before a soft break and indentation after it are what the break swallows.
    assert_eq!(unit_texts("one \n   two\n"), [["one two"]]);
    // A list item's continuation lines join its text; the next item starts its own unit.
    assert_eq!(unit_texts("- a\n  b\n- c\n"), [["a b", "c"]]);
    // A quote's lines join, its markers hidden as before.
    assert_eq!(unit_texts("> a\n> b\n"), [["a b"]]);
    // A setext heading's lines join; its underline stays its own (collapsed) unit.
    assert_eq!(unit_texts("Title\nmore\n===\n"), [["Title more", ""]]);
}

#[test]
fn with_line_breaks_shown_each_source_line_is_its_own_unit() {
    // Typora's and Obsidian's default: a single line break inside a paragraph shows as one.
    assert_eq!(unit_texts_in("one\ntwo\nthree\n", LineBreaks::Shown), [["one", "two", "three"]]);
    assert_eq!(unit_texts_in("one \n   two\n", LineBreaks::Shown), [["one ", "two"]], "the space before the break shows");
    assert_eq!(unit_texts_in("- a\n  b\n- c\n", LineBreaks::Shown), [["a", "b", "c"]]);
    assert_eq!(unit_texts_in("> a\n> b\n", LineBreaks::Shown), [["a", "b"]]);
}

#[test]
fn hard_breaks_code_and_blank_lines_keep_their_rows() {
    assert_eq!(unit_texts("a  \nb\n"), [["a  ", "b"]], "two trailing spaces");
    assert_eq!(unit_texts("a\\\nb\n"), [["a", "b"]], "a backslash, which hides like an escape's");
    assert_eq!(unit_texts("```\nx\ny\n```\n"), [["", "x", "y", ""]], "code keeps one unit per line");
    assert_eq!(unit_texts("a\n\n"), [["a", ""]], "a blank line is its own");
    assert_eq!(unit_texts("- a\n  - b\n"), [["a", "b"]], "a nested item is another leaf");
}

#[test]
fn the_space_of_a_soft_break_maps_to_each_lines_edge() {
    let (lines, joins) = blocks("one\ntwo\n", None, LineBreaks::Joined).remove(0);
    let unit = units(lines, &joins).remove(0);
    assert_eq!(unit.text, "one two");
    // Before the space is the first line's end, after it the second line's start.
    assert_eq!(unit.to_source(3, Bias::Left), 3);
    assert_eq!(unit.to_source(3, Bias::Right), 3);
    assert_eq!(unit.to_source(4, Bias::Left), 4);
    // The line break itself clips to either side.
    assert_eq!(unit.to_display(3, Bias::Left), 3);
    assert_eq!(unit.to_display(4, Bias::Left), 4);
    assert_eq!(unit.clip(3, Bias::Right), 3);
    // A CRLF's middle is no stop.
    let (lines, joins) = blocks("one\r\ntwo\r\n", None, LineBreaks::Joined).remove(0);
    let unit = units(lines, &joins).remove(0);
    assert_eq!(unit.clip(4, Bias::Left), 3);
    assert_eq!(unit.clip(4, Bias::Right), 5);
}

#[test]
fn a_style_across_a_soft_break_covers_its_space() {
    let (lines, joins) = blocks("**one\ntwo**\n", None, LineBreaks::Joined).remove(0);
    let unit = units(lines, &joins).remove(0);
    assert_eq!(unit.text, "one two");
    assert!(unit.marks.contains(&(0..7, InlineStyle::Strong)), "{:?}", unit.marks);
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    /// Units round-trip as lines do, in both modes: every display offset maps to a source position that maps back,
    /// every source position clips to a stop that is its own clip, and the text is the lines' texts joined by one
    /// space (one line per unit when line breaks show).
    #[test]
    fn joined_units_round_trip(
        parts in proptest::collection::vec(prop_oneof![token(), proptest::sample::select(&["\n", "  - ", "a b", "  \n"][..])], 0..40),
        joined in any::<bool>(),
    ) {
        let doc: String = parts.concat();
        let mode = if joined { LineBreaks::Joined } else { LineBreaks::Shown };
        for (lines, joins) in blocks(&doc, None, mode) {
            prop_assert!(joined || !joins.contains(&true));
            let texts: Vec<String> = lines.iter().map(|l| l.text.clone()).collect();
            let mut at = 0;
            for unit in units(lines, &joins) {
                let n = unit.lines.len();
                prop_assert_eq!(&unit.text, &texts[at..at + n].join(" "));
                at += n;
                for bias in [Bias::Left, Bias::Right] {
                    for d in (0..=unit.text.len()).filter(|&d| unit.text.is_char_boundary(d)) {
                        let s = unit.to_source(d, bias);
                        prop_assert_eq!(unit.to_display(s, bias), d);
                    }
                    for s in unit.src() {
                        let c = unit.clip(s, bias);
                        prop_assert_eq!(unit.clip(c, bias), c);
                    }
                }
            }
        }
    }
}
