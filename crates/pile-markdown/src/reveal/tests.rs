//! The reveal rule as tables (Typora's rules, `research/typora/source.md` §1.3, `hands.md` §1): a document with
//! the selection marked, and what shows. `‸` is a caret (`⁁` one associated with the character after it), `«…»` a
//! selection. What shows is the source with hidden text removed and a task's checkbox drawn as `☐`/`☑`.

use std::ops::Range;

use super::*;
use crate::decoration::{InlineDeco, InlineDecorations, InlineWidget};
use crate::selection::SelRange;
use crate::text::Text;

/// The document without its selection marks, and the selection.
fn parse_marked(marked: &str) -> (String, Selection) {
    let mut doc = String::new();
    let (mut anchor, mut head, mut assoc) = (None, None, None);
    let mut rest = marked;
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix('⁁') {
            head = Some(doc.len());
            assoc = Some(Assoc::After);
            rest = r;
        } else if let Some(r) = rest.strip_prefix('‸') {
            head = Some(doc.len());
            assoc = Some(Assoc::Before);
            rest = r;
        } else if let Some(r) = rest.strip_prefix('«') {
            anchor = Some(doc.len());
            rest = r;
        } else if let Some(r) = rest.strip_prefix('»') {
            head = Some(doc.len());
            rest = r;
        } else {
            doc.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    let head = head.expect("a caret or a selection end");
    let range = match anchor {
        Some(anchor) => SelRange::range(anchor, head),
        None => SelRange::cursor(head).with_assoc(assoc),
    };
    (doc, Selection::single(range))
}

/// What shows of `doc` under `reveal`.
fn shown(doc: &Text, syntax: &Syntax, reveal: &Reveal) -> String {
    let mut out = String::new();
    for (start, block) in syntax.blocks() {
        let text = doc.slice_to_string(start..start + block.len());
        let decos = InlineDecorations::for_block(doc, start, block, reveal);
        let mut hidden: Vec<(Range<usize>, Option<InlineWidget>)> = decos
            .set()
            .entries()
            .iter()
            .filter_map(|e| match e.value {
                InlineDeco::Replace(widget) => Some((e.from..e.to, widget)),
                InlineDeco::Mark(_) => None,
            })
            .collect();
        hidden.sort_by_key(|(r, _)| r.start);
        let mut pos = 0;
        for (range, widget) in hidden {
            if range.start < pos {
                continue;
            }
            out.push_str(&text[pos..range.start]);
            if let Some(InlineWidget::Checkbox { checked }) = widget {
                out.push(if checked { '☑' } else { '☐' });
            }
            pos = range.end;
        }
        out.push_str(&text[pos..]);
    }
    out
}

#[track_caller]
fn check(marked: &str, expected: &str) {
    let (doc, selection) = parse_marked(marked);
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let none = crate::change::ChangeSet::empty(text.len());
    let reveal = Reveal::compute(&syntax, &selection, RevealInput { freeze: None }, &Reveal::default(), none.desc());
    assert_eq!(shown(&text, &syntax, &reveal), expected, "{marked:?}");
}

#[test]
fn a_caret_in_or_touching_a_span_reveals_its_markers() {
    check("a **bo‸ld** c", "a **bold** c");
    check("a **bold**‸ c", "a **bold** c");
    check("a ‸**bold** c", "a **bold** c");
    check("a‸ **bold** c", "a bold c");
    check("plain‸ text **b**", "plain text b");
}

#[test]
fn the_outermost_span_reveals_with_everything_nested_in_it() {
    check("**a *b‸* c**", "**a *b* c**");
    check("**a *b* c‸**", "**a *b* c**");
    check("x *a **b** c‸* y", "x *a **b** c* y");
}

#[test]
fn touching_spans_go_by_the_carets_side() {
    check("**a**‸*b*", "**a**b");
    check("**a**⁁*b*", "a*b*");
}

#[test]
fn a_selection_reveals_the_spans_at_its_ends_only() {
    check("«a **b** c»", "a b c");
    check("**a«b** and `c»d`", "**ab** and `cd`");
    check("x **«b» c**", "x **b c**");
}

#[test]
fn links_show_their_destination_only_when_revealed() {
    check("see [te‸xt](https://x.y) now", "see [text](https://x.y) now");
    check("see‸ [text](https://x.y) now", "see text now");
    check("see [text][r]‸ now\n\n[r]: /u", "see [text][r] now\n\n[r]: /u");
    check("<https://x‸.y>", "<https://x.y>");
    check("<https://x.y> ‸", "https://x.y ");
    check("[[No‸te|shown]]", "[[Note|shown]]");
    check("[[Note|shown]]‸x", "[[Note|shown]]x");
    check("x‸ [[Note|shown]]", "x shown");
}

#[test]
fn block_markers_never_show() {
    check("# Ti‸tle", "Title");
    check("- it‸em", "item");
    check("> qu‸ote", "quote");
    // The space after the box is the widget's to draw: the caret never stops between the box and the text.
    check("- [ ] ta‸sk\n- [x] done", "☐task\n☑done");
    check("1. o‸ne\n2. two", "one\ntwo");
    // Pipes are the grid widget's to draw (the widget covers the table), so only the delimiter row hides inline.
    check("| a‸ | b |\n|---|---|\n| c | d |", "| a | b |\n\n| c | d |");
}

#[test]
fn fences_show_while_the_caret_is_in_the_code() {
    check("```rust\nco‸de\n```", "```rust\ncode\n```");
    check("```rust\ncode\n```\n\npa‸ra", "\ncode\n\n\npara");
    check("    inde‸nted", "    indented");
}

#[test]
fn escapes_highlights_and_code() {
    check("a \\‸* b", "a \\* b");
    check("a \\* b‸", "a * b");
    // A backslash hard break's backslash hides like an escape's, and shows next to the caret.
    check("back\\\nslash‸", "back\nslash");
    check("back‸\\\nslash", "back\\\nslash");
    check("==h‸i== x", "==hi== x");
    check("==hi== x‸", "hi x");
    check("<mark>h‸i</mark>", "<mark>hi</mark>");
    check("<mark>hi</mark> ‸", "hi ");
    check("`co‸de` x", "`code` x");
    check("`code` x‸", "code x");
}

#[test]
fn a_frozen_reveal_is_mapped_not_recomputed() {
    let (doc, selection) = parse_marked("a **bo‸ld** and *em*");
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let none = crate::change::ChangeSet::empty(text.len());
    let first = Reveal::compute(&syntax, &selection, RevealInput { freeze: None }, &Reveal::default(), none.desc());
    // The caret moves into the emphasis while the pointer is down, and a character is typed at the start.
    let changes = crate::change::ChangeSet::of([crate::change::Edit::insert(0, "x")], text.len());
    let moved = Selection::cursor(18);
    let frozen = Reveal::compute(&syntax, &moved, RevealInput { freeze: Some(Freeze::Pointer) }, &first, changes.desc());
    assert_eq!(frozen.spans(), std::slice::from_ref(&(3..11)));
    // Text typed at a revealed span's edges stays outside it: its ends map inward.
    let edges = crate::change::ChangeSet::of([crate::change::Edit::insert(2, "x"), crate::change::Edit::insert(10, "y")], text.len());
    let frozen = Reveal::compute(&syntax, &moved, RevealInput { freeze: Some(Freeze::Pointer) }, &first, edges.desc());
    assert_eq!(frozen.spans(), std::slice::from_ref(&(3..11)));
}

#[test]
fn container_indentation_hides_with_its_markers() {
    check("- a\n  con‸t", "a\ncont");
    check("> - a\n>   b‸", "a\nb");
    check("- [ ] ta‸sk\n  more", "☐task\nmore");
    check("1. x\n\n   ```\n   co‸de\n     in\n   ```", "x\n\n```\ncode\n  in\n```");
    // A paragraph's own indentation is stripped by CommonMark: it hides too.
    check("  plain‸", "plain");
    check(" and more\nThe end‸", "and more\nThe end");
}
