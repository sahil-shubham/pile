//! Entry points for the cargo-fuzz targets in `fuzz/` (D23): each panics on what it finds wrong. Behind the
//! `fuzz` feature; not part of the API.

use crate::change::{ChangeSet, Edit};
use crate::pulldown::{Options, Parser};
use crate::syntax::{SpanKind, Syntax, parser_options};
use crate::text::Text;

/// The start of the line holding the byte at `fraction` (of `u16::MAX`) of `text`: a provisional line to read.
fn line_at_fraction(text: &Text, fraction: u16) -> usize {
    text.line_at(text.floor_char_boundary(usize::from(fraction) * text.len() / usize::from(u16::MAX))).from
}

/// pulldown's offset iterator over pile's options and over none, and over pile's with the middle line read as
/// typed: every range in bounds and on char boundaries, as ingest needs before it checks them itself.
pub fn parser_ranges(text: &str) {
    let pile = parser_options();
    let middle = line_at_fraction(&Text::from_str(text), u16::MAX / 2);
    for (options, provisional) in [(pile, None), (Options::empty(), None), (pile, Some(middle))] {
        let callbacks = crate::pulldown::DefaultParserCallbacks;
        let mut iter = Parser::new_provisional(text, options, callbacks, provisional).into_offset_iter();
        for (event, range) in iter.by_ref() {
            assert!(
                range.start <= range.end && range.end <= text.len() && text.is_char_boundary(range.start) && text.is_char_boundary(range.end),
                "{event:?} at {range:?} in a text of {} bytes",
                text.len()
            );
        }
        for (_, def) in iter.reference_definitions().iter() {
            assert!(def.span.end <= text.len(), "definition span {:?} past the end", def.span);
        }
    }
}

/// A full parse, and one with the middle line read as typed (W3, W5): no parser fault, and blocks that tile the
/// document with every span and node inside its block.
pub fn parse(text: &str) {
    let doc = Text::from_str(text);
    for provisional in [None, Some(line_at_fraction(&doc, u16::MAX / 2))] {
        let syntax = Syntax::parse_provisional(&doc, provisional);
        assert!(syntax.fault().is_none(), "the parse panicked: {:?}", syntax.fault());
        check(&syntax, &doc);
        assert!(syntax.provisional().is_none() || syntax.provisional() == provisional, "read {:?} as typed, not {provisional:?}", syntax.provisional());
    }
}

fn check(syntax: &Syntax, doc: &Text) {
    assert_eq!(syntax.len(), doc.len(), "blocks cover the document");
    for (start, block) in syntax.blocks() {
        for span in block.spans() {
            assert!(span.range.start <= span.range.end && span.range.end <= block.len(), "span {span:?} in block at {start}");
            if matches!(span.kind, SpanKind::InlineMath | SpanKind::DisplayMath) {
                assert!(block.tex(&span.range).is_some(), "formula {span:?} in block at {start} has no TeX");
            }
            if span.kind == SpanKind::InlineMath {
                let end = start + span.range.end;
                let after = doc.slice_to_string(end..doc.ceil_char_boundary((end + 1).min(doc.len())));
                assert!(!after.starts_with(|c: char| c.is_ascii_digit()), "formula {span:?} in block at {start} closes before a digit");
            }
        }
        for node in block.nodes() {
            assert!(node.range.start <= node.range.end && node.range.end <= block.len(), "node {node:?} in block at {start}");
        }
    }
}

/// Edits applied one by one, the incremental parse compared with a full parse after each (I9), each with the line
/// it names (if any) read as typed (I4′): an edit of nothing only moves that line, as the caret leaving a line
/// does. Positions are fractions of the document, snapped to char boundaries.
pub fn edits(doc: &str, edits: &[(u16, u8, String, Option<u16>)]) {
    let mut text = Text::from_str(doc);
    let mut syntax = Syntax::parse(&text);
    for (at, del, insert, provisional) in edits {
        let from = text.floor_char_boundary(usize::from(*at) * text.len() / usize::from(u16::MAX).max(1));
        let to = text.ceil_char_boundary((from + usize::from(*del)).min(text.len()));
        let changes = ChangeSet::of([Edit::replace(from..to, insert.as_str())], text.len());
        let new = changes.apply(&text);
        let provisional = provisional.map(|p| line_at_fraction(&new, p));
        let next = syntax.update_provisional(&text, &new, &changes, provisional);
        let full = Syntax::parse_provisional(&new, provisional);
        assert!(next.fault().is_none() && full.fault().is_none(), "a parse panicked");
        let shape = |s: &Syntax| (s.blocks().map(|(start, b)| (start, b.len(), b.data().clone())).collect::<Vec<_>>(), s.provisional());
        assert_eq!(
            shape(&next),
            shape(&full),
            "incremental ≠ full after {from}..{to} → {insert:?}, {provisional:?} read as typed, in {:?} read with {:?}",
            text.to_string(),
            syntax.provisional()
        );
        check(&next, &new);
        text = new;
        syntax = next;
    }
}
