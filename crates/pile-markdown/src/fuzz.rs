//! Entry points for the cargo-fuzz targets in `fuzz/` (D23): each panics on what it finds wrong. Behind the
//! `fuzz` feature; not part of the API.

use crate::change::{ChangeSet, Edit};
use crate::pulldown::{Options, Parser};
use crate::syntax::{SpanKind, Syntax, parser_options};
use crate::text::Text;

/// pulldown's offset iterator over pile's options and over none: every range in bounds and on char
/// boundaries, as ingest needs before it checks them itself.
pub fn parser_ranges(text: &str) {
    let pile = parser_options();
    for options in [pile, Options::empty()] {
        let mut iter = Parser::new_ext(text, options).into_offset_iter();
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

/// A full parse: no parser fault, and blocks that tile the document with every span and node inside its block.
pub fn parse(text: &str) {
    let doc = Text::from_str(text);
    let syntax = Syntax::parse(&doc);
    assert!(syntax.fault().is_none(), "the parse panicked: {:?}", syntax.fault());
    check(&syntax, &doc);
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

/// Edits applied one by one, the incremental parse compared with a full parse after each (I9). Positions are
/// fractions of the document, snapped to char boundaries.
pub fn edits(doc: &str, edits: &[(u16, u8, String)]) {
    let mut text = Text::from_str(doc);
    let mut syntax = Syntax::parse(&text);
    for (at, del, insert) in edits {
        let from = text.floor_char_boundary(usize::from(*at) * text.len() / usize::from(u16::MAX).max(1));
        let to = text.ceil_char_boundary((from + usize::from(*del)).min(text.len()));
        let changes = ChangeSet::of([Edit::replace(from..to, insert.as_str())], text.len());
        let new = changes.apply(&text);
        let next = syntax.update(&text, &new, &changes);
        let full = Syntax::parse(&new);
        assert!(next.fault().is_none() && full.fault().is_none(), "a parse panicked");
        let shape = |s: &Syntax| s.blocks().map(|(start, b)| (start, b.len(), b.data().clone())).collect::<Vec<_>>();
        assert_eq!(shape(&next), shape(&full), "incremental ≠ full after {from}..{to} → {insert:?} in {:?}", text.to_string());
        check(&next, &new);
        text = new;
        syntax = next;
    }
}
