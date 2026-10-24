//! `e7/modes-find.md` §1.7 #1: the lit unit for each context of §1.2's table. `‸` is a caret, `«…»` a selection;
//! the expected text marks each lit range with `[…]`.

use std::sync::Arc;

use proptest::prelude::*;

use super::{focus_ranges, unit_at, unit_with};
use crate::syntax::Node;
use crate::commands::tests::{state_in, state_of};
use crate::decoration::ViewMode;
use crate::state::EditorState;

fn lit(state: &EditorState) -> String {
    let doc = state.doc().to_string();
    let mut out = String::new();
    let mut at = 0;
    for r in focus_ranges(state) {
        out.push_str(&doc[at..r.start]);
        out.push('[');
        out.push_str(&doc[r.clone()]);
        out.push(']');
        at = r.end;
    }
    out.push_str(&doc[at..]);
    out
}

#[test]
fn the_lit_unit_by_context() {
    let cases: &[(&str, &str, &str)] = &[
        ("paragraph", "one\ntw‸o\n\nthree\n", "[one\ntwo]\n\nthree\n"),
        ("paragraph in a quote", "> a\n> b‸\n>\n> c\n", "[> a\n> b]\n>\n> c\n"),
        ("quote, second paragraph", "> a\n>\n> c‸\n", "> a\n>\n[> c]\n"),
        ("quote, blank line", ">> a\n>‸\n> c\n", ">> a\n[>]\n> c\n"),
        ("ATX heading", "# Ti‸tle\n\npara\n", "[# Title]\n\npara\n"),
        ("setext heading", "Ti‸tle\n===\n\npara\n", "[Title\n===]\n\npara\n"),
        ("tight item", "- a‸\n- b\n", "[- a]\n- b\n"),
        ("tight item, nested list excluded", "- b‸\n  - c\n- d\n", "[- b]\n  - c\n- d\n"),
        ("nested item: the innermost", "- b\n  - c‸\n  - e\n- d\n", "- b\n[  - c]\n  - e\n- d\n"),
        ("loose item, first paragraph", "- a‸\n\n  second\n- b\n", "[- a]\n\n  second\n- b\n"),
        ("loose item, later paragraph", "- a\n\n  sec‸ond\n- b\n", "- a\n\n[  second]\n- b\n"),
        ("task item", "- [ ] ta‸sk\n- [x] done\n", "[- [ ] task]\n- [x] done\n"),
        ("table header", "| a‸ | b |\n|---|---|\n| 1 | 2 |\n", "[| a | b |]\n|---|---|\n| 1 | 2 |\n"),
        ("table row", "| a | b |\n|---|---|\n| 1 | 2‸ |\n| 3 | 4 |\n", "| a | b |\n|---|---|\n[| 1 | 2 |]\n| 3 | 4 |\n"),
        ("code: the caret's line", "```\none\ntw‸o\n```\n", "```\none\n[two]\n```\n"),
        ("code: a fence line", "```rust‸\none\n```\n", "[```rust]\none\n```\n"),
        ("indented code", "    a\n    b‸\n", "    a\n[    b]\n"),
        ("HTML block", "<div>\na‸\n</div>\n", "<div>\n[a]\n</div>\n"),
        ("math block: whole", "```math\nx‸^2\ny\n```\n\npara\n", "[```math\nx^2\ny\n```]\n\npara\n"),
        ("rule", "a\n\n---‸\n\nb\n", "a\n\n[---]\n\nb\n"),
        ("blank line", "a\n‸\nb\n", "a\n[]\nb\n"),
        ("the virtual tail line", "a\n‸", "a\n[]"),
        ("definitions", "[x]: http://y‸\n[z]: http://w\n\npara\n", "[[x]: http://y]\n[z]: http://w\n\npara\n"),
        ("open frontmatter", "---\ntitle: x‸\ntags: y\n---\n\nbody\n", "---\n[title: x]\ntags: y\n---\n\nbody\n"),
        ("selection over three paragraphs", "a\n\nb«b\n\nc\n\nd»d\n\ne\n", "a\n\n[bb\n\nc\n\ndd]\n\ne\n"),
        ("selection ending at a line start", "a\n\n«bb\n»cc\n", "a\n\n[bb\ncc]\n"),
        ("selection of a whole paragraph and its break", "«a\n»\nb\n", "[a]\n\nb\n"),
        ("two ranges", "a‸\n\nb\n\nc‸\n", "[a]\n\nb\n\n[c]\n"),
        ("two ranges in one unit", "a‸ b‸\n\nc\n", "[a b]\n\nc\n"),
    ];
    for (name, doc, want) in cases {
        assert_eq!(lit(&state_of(doc)), *want, "{name}");
    }
}

#[test]
fn source_mode_lights_the_same_units() {
    for (doc, want) in [
        ("one\ntw‸o\n\nthree\n", "[one\ntwo]\n\nthree\n"),
        ("‸- b\n  - c\n", "[- b]\n  - c\n"),
        ("> a\n> b‸\n", "[> a\n> b]\n"),
        ("```\none‸\ntwo\n```\n", "```\n[one]\ntwo\n```\n"),
    ] {
        assert_eq!(lit(&state_in(doc, ViewMode::Source)), want);
    }
}

#[test]
fn an_unparsed_document_lights_paragraphs() {
    let state = state_of("a\nb‸\n\nc\n");
    let plain = state.reconfigure(Arc::new(crate::state::Config { parse: false, ..(**state.config()).clone() }));
    assert_eq!(lit(&plain), "[a\nb]\n\nc\n");
}

/// The innermost node holding `rel` by a scan of every node: what `innermost` finds by binary search.
fn scanned(nodes: &[Node], rel: usize) -> Option<usize> {
    nodes.iter().rposition(|n| n.range.start <= rel && rel <= n.range.end)
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    /// The binary search lights what a scan of every node would, anywhere in real documents, in both modes.
    #[test]
    fn the_unit_is_found_as_a_scan_finds_it(doc in 0usize..10_000, source: bool, at in proptest::collection::vec(0.0..=1.0f64, 40)) {
        let docs = &*crate::commands::tests::corpus::DOCS;
        let mode = if source { ViewMode::Source } else { ViewMode::Page };
        let state = state_in(&docs[doc % docs.len()], mode);
        let d = state.doc();
        for at in at {
            let pos = d.floor_char_boundary((at * d.len() as f64) as usize);
            prop_assert_eq!(unit_at(&state, pos), unit_with(&state, pos, scanned), "at {} in {:?}", pos, d.to_string());
        }
    }
}

/// Finding the caret's unit doesn't scan its block: a list of 100,000 items (one block) costs about what one of
/// 1,000 does, with the caret on the first item, which a scan from the end reaches last.
#[test]
fn the_unit_is_found_without_scanning_the_block() {
    let time = |items: usize| {
        let state = state_of(&format!("- ‸a\n{}", "- a\n".repeat(items - 1)));
        (0..20)
            .map(|_| {
                let start = std::time::Instant::now();
                std::hint::black_box(focus_ranges(&state));
                start.elapsed().as_secs_f64()
            })
            .fold(f64::MAX, f64::min)
    };
    let (small, large) = (time(1_000), time(100_000));
    assert!(large < small * 10.0 || large < 20e-6, "{small:.6}s for 1,000 items, {large:.6}s for 100,000");
}
