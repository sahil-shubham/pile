use std::ops::Range;
use std::sync::Arc;

use pile_markdown::{Config, Edit, EditorState, Text, TransactionSpec};
use proptest::prelude::*;

use super::*;

fn state(doc: &str) -> EditorState {
    EditorState::new(Text::from_str(doc), Arc::new(Config::default()))
}

/// 20 px rows of 10 px characters, no wrapping.
fn flat() -> HeightOracle {
    HeightOracle::uniform(20.0, 10.0, f32::INFINITY)
}

fn tree(state: &EditorState, oracle: &HeightOracle) -> HeightTree {
    HeightTree::new(state.syntax(), state.doc(), oracle)
}

/// Applies one edit as a transaction and follows the new syntax, as the element does per installed `Syntax`.
fn edit(state: &EditorState, heights: &mut HeightTree, oracle: &HeightOracle, at: Range<usize>, insert: &str) -> EditorState {
    let tr = state.update(TransactionSpec::edits([Edit::replace(at, insert)]));
    let next = state.apply(&tr);
    follow(state, &next, heights, oracle);
    next
}

fn follow(old: &EditorState, new: &EditorState, heights: &mut HeightTree, oracle: &HeightOracle) {
    if !Arc::ptr_eq(old.syntax(), new.syntax()) {
        let reparse = new.syntax().last_reparse().expect("an installed syntax describes its reparse");
        heights.apply_reparse(new.syntax(), new.doc(), reparse, oracle);
    }
}

fn estimates(doc: &str, oracle: &HeightOracle) -> Vec<f32> {
    let s = state(doc);
    s.syntax().blocks().map(|(start, block)| oracle.estimate(s.doc(), start, block)).collect()
}

fn items(heights: &HeightTree) -> Vec<(BlockId, f64, HeightState)> {
    heights.tree.iter().map(|h| (h.id, h.px, h.state)).collect()
}

#[test]
fn estimate_rule_table() {
    let body = LineMetrics { line_height: 20.0, char_width: 10.0 };
    let mut oracle = HeightOracle::uniform(20.0, 10.0, 100.0);
    oracle.headings[0] = LineMetrics { line_height: 40.0, char_width: 20.0 };
    oracle.code = LineMetrics { line_height: 18.0, char_width: 9.0 };
    oracle.indent = 20.0;
    assert_eq!(oracle.body, body);

    let cases: &[(&str, &[f32], &str)] = &[
        ("Hello", &[20.0], "one short line"),
        ("Hello\n\nWorld", &[40.0, 20.0], "the blank line after a block is a body row of it"),
        (&"x".repeat(25), &[60.0], "250 px of text wraps to three 100 px rows"),
        ("# Title", &[40.0], "a heading's row; its `# ` is prefix, 5 × 20 px fits one row"),
        ("# Titles", &[80.0], "6 heading characters wrap"),
        ("**abcdefghij**", &[20.0], "hidden markers don't count: 10 characters, one row"),
        ("- abcdefgh", &[20.0], "the bullet is prefix: 8 characters in 80 px"),
        ("- abcdefghi", &[40.0], "one level of indent narrows the width to 80 px"),
        ("Title\n===", &[40.0], "a setext underline collapses"),
        // These end in a line break: a final table or code block without one gets a virtual line under it (row 139).
        ("a|b\n-|-\nc|d\n", &[40.0], "a table's delimiter row collapses"),
        ("```\nx\n```\n", &[54.0], "code rows; fence lines keep their rows (they show with the card)"),
        ("---", &[20.0], "a rule is one row"),
    ];
    for &(doc, want, why) in cases {
        assert_eq!(estimates(doc, &oracle), want, "{why}: {doc:?}");
    }

    oracle.block_spacing = 5.0;
    assert_eq!(estimates("a\n\nb", &oracle), [45.0, 25.0], "spacing once per block");
}

#[test]
fn estimate_without_wrapping_is_one_row_per_unit() {
    let joined = HeightOracle { line_breaks: LineBreaks::Joined, ..flat() };
    assert_eq!(estimates(&"word ".repeat(400), &flat()), [20.0]);
    assert_eq!(estimates("a\nb\nc", &flat()), [60.0], "line breaks shown: a row per source line");
    assert_eq!(estimates("a\nb\nc", &joined), [20.0], "joined: a paragraph's three source lines flow as one");
    assert_eq!(estimates("a  \nb\\\nc", &joined), [60.0], "hard breaks keep their rows");
    assert_eq!(estimates("```\na\nb\n```\n", &joined), [80.0], "code keeps one row per line");
    assert_eq!(estimates("```\na\n```", &flat()), [80.0], "and a final one with no line break, a virtual line under it");
}

/// CM6 `test-heightmap.ts:134-140` "materializes lines for measured heights".
#[test]
fn measurements_replace_estimates() {
    let s = state("a\n\nb\n\nc\n\nd");
    let mut heights = tree(&s, &flat());
    assert_eq!(heights.len(), 4);
    assert_eq!(heights.total(), 40.0 * 3.0 + 20.0);
    assert!(heights.set_measured(1, 100.0));
    assert!(heights.set_measured(2, 50.0));
    assert_eq!(heights.total(), 40.0 + 100.0 + 50.0 + 20.0);
    assert_eq!((0..4).map(|i| heights.is_measured(i)).collect::<Vec<_>>(), [false, true, true, false]);
    assert_eq!((0..=4).map(|i| heights.top_of(i)).collect::<Vec<_>>(), [0.0, 40.0, 140.0, 190.0, 210.0]);
}

/// CM6 `test-heightmap.ts:142-150` "doesn't set the heightChanged flag for small within-line replacements".
#[test]
fn edited_block_keeps_its_measured_height_until_measured() {
    let oracle = flat();
    let s = state("one two\n\nthree\n\nfour");
    let mut heights = tree(&s, &oracle);
    for i in 0..3 {
        heights.set_measured(i, 33.0);
    }
    let s = edit(&s, &mut heights, &oracle, 10..10, "x");
    assert_eq!(heights.len(), 3);
    assert_eq!(heights.height(1), 33.0, "the edited block keeps its pixels");
    assert!(!heights.is_measured(1), "but is stale");
    assert!(!heights.set_measured(1, 33.2), "a measurement within half a pixel moves nothing");
    assert!(heights.is_measured(1));
    assert_eq!(s.syntax().len_blocks(), 3);
}

/// CM6 `test-heightmap.ts:185-215` "can handle inserting a line break" and friends, at block granularity.
#[test]
fn splitting_a_paragraph_splices() {
    let oracle = flat();
    let s = state("aaa bbb\n\nccc\n\nddd\n");
    let mut heights = tree(&s, &oracle);
    for i in 0..3 {
        heights.set_measured(i, 30.0 + i as f32);
    }
    let before = items(&heights);
    let s = edit(&s, &mut heights, &oracle, 3..4, "\n\n");
    assert_eq!(s.syntax().len_blocks(), 4);
    assert_eq!(heights.len(), 4);
    let after = items(&heights);
    for (i, (_, block)) in s.syntax().blocks().enumerate() {
        assert_eq!(after[i].0, block.id(), "ids aligned at {i}");
    }
    assert_eq!(after[0], (before[0].0, 30.0, HeightState::Stale), "the split block keeps its id and pixels");
    assert_eq!(after[1].2, HeightState::Estimated, "the new block is estimated");
    assert_eq!(after[2..], before[1..], "the untouched suffix keeps its measurements");
}

/// CM6 `test-heightmap.ts:216-302` "finds blocks in a gap" / "finds lines in lines".
#[test]
fn block_at_y_on_boundaries() {
    let s = state("a\n\nb\n\nc\n\nd");
    let mut heights = tree(&s, &flat());
    assert_eq!(heights.block_at_y(-5.0), (0, 0.0), "above the document: the first block");
    assert_eq!(heights.block_at_y(0.0), (0, 0.0));
    assert_eq!(heights.block_at_y(39.9), (0, 0.0));
    assert_eq!(heights.block_at_y(40.0), (1, 40.0), "a boundary belongs to the block below");
    assert_eq!(heights.block_at_y(130.0), (3, 120.0));
    assert_eq!(heights.block_at_y(140.0), (3, 120.0), "the document's end: the last block");
    assert_eq!(heights.block_at_y(1e9), (3, 120.0));

    heights.set_measured(1, 0.0);
    assert_eq!(heights.block_at_y(40.0), (2, 40.0), "a zero-height block is skipped");
    heights.set_measured(3, 0.0);
    assert_eq!(heights.block_at_y(80.0), (3, 80.0), "unless nothing follows it");

    let empty = HeightTree::new(&Syntax::parse(&Text::new()), &Text::new(), &flat());
    assert_eq!(empty.block_at_y(10.0), (0, 0.0));
    assert_eq!((empty.total(), empty.top_of(0)), (0.0, 0.0));
}

/// A full reparse (here a background parse adopted) realigns by id: measured pixels survive, stale.
#[test]
fn full_reparse_keeps_heights_by_id() {
    let oracle = flat();
    let s = state("a\n\nb\n\nc");
    let mut heights = tree(&s, &oracle);
    heights.set_measured(0, 70.0);
    heights.set_measured(2, 90.0);
    let adopted = s.syntax().adopt(&Syntax::parse(s.doc()));
    let reparse = adopted.last_reparse().expect("adopt reports a full reparse");
    assert!(reparse.full);
    heights.apply_reparse(&adopted, s.doc(), reparse, &oracle);
    assert_eq!(
        items(&heights).into_iter().map(|(_, px, state)| (px, state)).collect::<Vec<_>>(),
        [(70.0, HeightState::Stale), (40.0, HeightState::Estimated), (90.0, HeightState::Stale)]
    );
}

#[test]
fn reestimate_refreshes_estimates_and_keeps_measured_pixels() {
    let s = state("a\n\nb\n\nc");
    let mut heights = tree(&s, &flat());
    heights.set_measured(1, 55.0);
    heights.reestimate(s.syntax(), s.doc(), &HeightOracle::uniform(30.0, 10.0, f32::INFINITY));
    assert_eq!(
        items(&heights).into_iter().map(|(_, px, state)| (px, state)).collect::<Vec<_>>(),
        [(60.0, HeightState::Estimated), (55.0, HeightState::Stale), (30.0, HeightState::Estimated)]
    );
}

/// `e3/layout.md` §6.3 "Reparse accumulation": two transactions before one frame, each reparse applied as its
/// syntax is installed.
#[test]
fn two_transactions_before_a_frame_stay_aligned() {
    let oracle = flat();
    let s0 = state("a\n\nb\n\nc");
    let mut heights = tree(&s0, &oracle);
    let s1 = edit(&s0, &mut heights, &oracle, 0..0, "x\n\n");
    let s2 = edit(&s1, &mut heights, &oracle, s1.doc().len()..s1.doc().len(), "\n\n# d");
    assert_eq!(heights.len(), s2.syntax().len_blocks());
    assert!(s2.syntax().blocks().zip(items(&heights)).all(|((_, b), (id, _, _))| b.id() == id));
}

const FRAGMENTS: &[&str] = &[
    "para text", "# Head", "- item", "> quote", "```", "", "a|b", "-|-", "    code", "1. one", "===", "[x]: /u",
    "**b** t", "\n", "\n\n", "x", " ",
];

fn fragment() -> impl Strategy<Value = &'static str> {
    prop::sample::select(FRAGMENTS)
}

fn document() -> impl Strategy<Value = String> {
    prop::collection::vec(fragment(), 1..40).prop_map(|parts| parts.join("\n"))
}

#[derive(Clone, Debug)]
struct Step {
    /// Where, as fractions of the document.
    at: f64,
    len: f64,
    insert: Vec<&'static str>,
    /// A block to measure afterwards (fraction of the block count) and its height.
    measure: Option<(f64, f32)>,
}

fn step() -> impl Strategy<Value = Step> {
    (0.0..=1.0f64, 0.0..0.2f64, prop::collection::vec(fragment(), 0..3), prop::option::of((0.0..1.0f64, 1.0..200.0f32)))
        .prop_map(|(at, len, insert, measure)| Step { at, len, insert, measure })
}

fn check_invariants(heights: &HeightTree, syntax: &Syntax) {
    assert_eq!(heights.len(), syntax.len_blocks());
    let mut top = 0.0f64;
    for (i, ((_, block), item)) in syntax.blocks().zip(heights.tree.iter()).enumerate() {
        assert_eq!(item.id, block.id(), "ids aligned at {i}");
        assert!((f64::from(heights.top_of(i)) - top).abs() < 1e-2, "top {i} is a prefix sum");
        if item.px > 0.0 {
            assert_eq!(heights.block_at_y(heights.top_of(i)).0, i, "block_at_y(top_of({i}))");
        }
        top += item.px;
    }
    assert!((f64::from(heights.total()) - top).abs() < 1e-2);
}

proptest! {
    #![proptest_config(crate::proptest_config(200))]

    /// Random edits through `EditorState`, a reparse applied per transaction: the tree stays aligned, tops are
    /// prefix sums, and blocks outside each reparse keep exactly what they had (measurements survive edits
    /// elsewhere); replaced blocks that keep their id keep their pixels.
    #[test]
    fn random_edits_keep_the_tree_aligned(doc in document(), steps in prop::collection::vec(step(), 1..12)) {
        let oracle = HeightOracle::uniform(20.0, 10.0, 300.0);
        let mut s = state(&doc);
        let mut heights = tree(&s, &oracle);
        check_invariants(&heights, s.syntax());
        for step in steps {
            let len = s.doc().len();
            let from = ((step.at * len as f64) as usize).min(len);
            let to = (from + (step.len * len as f64) as usize).min(len);
            let before = items(&heights);
            let tr = s.update(TransactionSpec::edits([Edit::replace(from..to, step.insert.concat())]));
            let next = s.apply(&tr);
            follow(&s, &next, &mut heights, &oracle);
            check_invariants(&heights, next.syntax());
            let after = items(&heights);
            if let Some(r) = next.syntax().last_reparse().filter(|_| !Arc::ptr_eq(s.syntax(), next.syntax())) {
                let carried = |id: BlockId| before.iter().find(|(old, _, state)| *old == id && *state != HeightState::Estimated);
                if r.full {
                    for &(id, px, state) in &after {
                        if let Some(&(_, old_px, _)) = carried(id) {
                            prop_assert_eq!((px, state), (old_px, HeightState::Stale));
                        }
                    }
                } else {
                    prop_assert_eq!(&after[..r.new_blocks.start], &before[..r.old_blocks.start]);
                    prop_assert_eq!(&after[r.new_blocks.end..], &before[r.old_blocks.end..]);
                    let removed = &before[r.old_blocks.clone()];
                    for &(id, px, state) in &after[r.new_blocks.clone()] {
                        if let Some(&(_, old_px, _)) = removed.iter().find(|(old, _, st)| *old == id && *st != HeightState::Estimated) {
                            prop_assert_eq!((px, state), (old_px, HeightState::Stale));
                        }
                    }
                }
            }
            s = next;
            if let Some((which, px)) = step.measure
                && !heights.is_empty()
            {
                let index = ((which * heights.len() as f64) as usize).min(heights.len() - 1);
                heights.set_measured(index, px);
                prop_assert!(heights.is_measured(index));
                prop_assert_eq!(heights.height(index), px);
                check_invariants(&heights, s.syntax());
            }
        }
    }
}
