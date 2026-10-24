use std::sync::Arc;

use pile_markdown::{Config, Edit, EditorState, Text, TransactionSpec};
use proptest::prelude::*;

use super::*;
use crate::heights::HeightOracle;

fn state(doc: &str) -> EditorState {
    EditorState::new(Text::from_str(doc), Arc::new(Config::default()))
}

/// 20 px rows, no wrapping: a paragraph and its blank line are 40 px.
fn oracle() -> HeightOracle {
    HeightOracle::uniform(20.0, 10.0, f32::INFINITY)
}

/// `n` paragraphs of 40 px each (the last 20 px, without a blank line after it).
fn paragraphs(n: usize) -> String {
    (0..n).map(|i| format!("paragraph {i}")).collect::<Vec<_>>().join("\n\n")
}

fn heights_of(s: &EditorState) -> HeightTree {
    HeightTree::new(s.syntax(), s.doc(), &oracle())
}

/// Applies an edit and follows it: heights per installed syntax, and the anchor mapped through the changes.
fn edit(
    s: &EditorState,
    heights: &mut HeightTree,
    anchor: &mut ScrollAnchor,
    at: std::ops::Range<usize>,
    insert: &str,
) -> (EditorState, ChangeDesc) {
    let tr = s.update(TransactionSpec::edits([Edit::replace(at, insert)]));
    let next = s.apply(&tr);
    if !Arc::ptr_eq(s.syntax(), next.syntax()) {
        let reparse = next.syntax().last_reparse().expect("an installed syntax describes its reparse");
        heights.apply_reparse(next.syntax(), next.doc(), reparse, &oracle());
    }
    *anchor = anchor.map(tr.changes().desc());
    (next, tr.changes().desc().clone())
}

/// CM6 `webtest-draw.ts:95-108` "only draws visible content".
#[test]
fn covers_the_screen_and_the_margin_only() {
    let s = state(&paragraphs(1000));
    let heights = heights_of(&s);
    assert_eq!(heights.total(), 999.0 * 40.0 + 20.0);
    let (vp, extra) = viewport(&heights, 3000.0, 600.0, None, 0.0, &[]);
    assert!(extra.is_empty());
    assert!(vp.top <= 3000.0 - 500.0 && vp.top > 3000.0 - 500.0 - 40.0, "{vp:?}");
    assert!(vp.bottom >= 3600.0 + 500.0 && vp.bottom <= 3600.0 + 500.0 + 40.0, "{vp:?}");
    assert_eq!((vp.top, vp.bottom), (heights.top_of(vp.blocks.start), heights.top_of(vp.blocks.end)));
}

#[test]
fn the_margin_leans_toward_the_scroll() {
    let s = state(&paragraphs(1000));
    let heights = heights_of(&s);
    let (down, _) = viewport(&heights, 3000.0, 600.0, None, 1000.0, &[]);
    assert_eq!(down.top, 3000.0, "scrolling down: nothing above the screen");
    assert_eq!(down.bottom, 4640.0, "and the whole margin below (4600 is the top of the block below it)");
    let (up, _) = viewport(&heights, 3000.0, 600.0, None, -1000.0, &[]);
    assert_eq!((up.top, up.bottom), (2000.0, 3640.0), "scrolling up: the margin above");
    let (half, _) = viewport(&heights, 3000.0, 600.0, None, 500.0, &[]);
    assert_eq!((half.top, half.bottom), (2720.0, 4360.0), "a 500 px scroll splits it 1:3");
}

/// CM6 `viewportIsAppropriate` (`viewstate.ts:427-436`): a viewport is kept while it covers the screen.
#[test]
fn hysteresis_keeps_a_covering_viewport() {
    let s = state(&paragraphs(1000));
    let heights = heights_of(&s);
    let (vp, _) = viewport(&heights, 3000.0, 600.0, None, 0.0, &[]);

    assert_eq!((vp.top, vp.bottom), (2480.0, 4120.0));
    let (kept, _) = viewport(&heights, 3250.0, 600.0, Some(&vp), 400.0, &[]);
    assert_eq!(kept, vp, "4120 covers 3850 + 250 (the bias's cover is capped at 250)");
    let (moved, _) = viewport(&heights, 3450.0, 600.0, Some(&vp), 100.0, &[]);
    assert_ne!(moved, vp, "4120 doesn't cover 4050 + 100");
    let (kept, _) = viewport(&heights, 3510.0, 600.0, Some(&vp), 0.0, &[]);
    assert_eq!(kept, vp, "standing still, 10 px of cover is enough");
    let (moved, _) = viewport(&heights, 3520.0, 600.0, Some(&vp), 0.0, &[]);
    assert_ne!(moved, vp);

    let wide = Viewport { blocks: 0..1000, top: 0.0, bottom: 0.0 };
    let (narrowed, _) = viewport(&heights, 3000.0, 600.0, Some(&wide), 0.0, &[]);
    assert_eq!(narrowed, vp, "a viewport reaching past twice the margin is replaced");
}

#[test]
fn document_edges_need_no_cover() {
    let s = state(&paragraphs(1000));
    let heights = heights_of(&s);
    let (top, _) = viewport(&heights, 0.0, 600.0, None, 0.0, &[]);
    assert_eq!(top.blocks.start, 0);
    let (kept, _) = viewport(&heights, 0.0, 600.0, Some(&top), -300.0, &[]);
    assert_eq!(kept, top, "nothing above the first block to cover");

    let end = heights.total() - 600.0;
    let (bottom, _) = viewport(&heights, end, 600.0, None, 0.0, &[]);
    assert_eq!(bottom.blocks.end, 1000);
    let (kept, _) = viewport(&heights, end, 600.0, Some(&bottom), 300.0, &[]);
    assert_eq!(kept, bottom);

    let s = state("");
    let heights = heights_of(&s);
    let (vp, extra) = viewport(&heights, 0.0, 600.0, None, 0.0, &[0]);
    assert!(vp.blocks.is_empty() && extra.is_empty(), "{vp:?} {extra:?}");
}

/// CM6 `webtest-draw.ts:142-150` "keeps a drawn area around selection ends".
#[test]
fn endpoint_blocks_outside_the_viewport_are_extra() {
    let s = state(&paragraphs(1000));
    let heights = heights_of(&s);
    let (vp, extra) = viewport(&heights, 20000.0, 600.0, None, 0.0, &[999, 0, 500, 0, 1000]);
    assert!(vp.blocks.contains(&500));
    assert_eq!(extra, [0, 999], "sorted, deduplicated, in range, outside the viewport");
    let (kept, extra) = viewport(&heights, 20000.0, 600.0, Some(&vp), 0.0, &[0]);
    assert_eq!((kept, extra), (vp, vec![0]), "they stay extra while the viewport is kept");
}

/// CM6 `mapViewport` (`viewstate.ts:419-423`): an edit above shifts the viewport's blocks with their text.
#[test]
fn viewport_maps_through_edits() {
    let s = state(&paragraphs(200));
    let mut heights = heights_of(&s);
    let (vp, _) = viewport(&heights, 4000.0, 600.0, None, 0.0, &[]);
    let mut anchor = ScrollAnchor::from_scroll_top(s.syntax(), &heights, 4000.0);
    let (next, changes) = edit(&s, &mut heights, &mut anchor, 0..0, "new one\n\nnew two\n\n");
    let mapped = vp.map(s.syntax(), &changes, next.syntax());
    assert_eq!(mapped.blocks, vp.blocks.start + 2..vp.blocks.end + 2);
    let (kept, _) = viewport(&heights, anchor.resolve(next.syntax(), &heights), 600.0, Some(&mapped), 0.0, &[]);
    assert_eq!(kept.blocks, mapped.blocks, "still appropriate at the anchored scroll top");
    assert_eq!((kept.top, kept.bottom), (vp.top + 80.0, vp.bottom + 80.0), "its y span is recomputed");

    let all = Viewport { blocks: 0..200, top: 0.0, bottom: 0.0 };
    let (empty, changes) = edit(&s, &mut heights_of(&s), &mut anchor, 0..s.doc().len(), "");
    let emptied = all.map(s.syntax(), &changes, empty.syntax());
    assert!(emptied.blocks.is_empty(), "{emptied:?}");
}

#[test]
fn the_anchor_is_the_block_just_under_the_scroll_top() {
    let s = state(&paragraphs(10));
    let heights = heights_of(&s);
    let at = |y: f32| ScrollAnchor::from_scroll_top(s.syntax(), &heights, y);
    let block = |i: usize| s.syntax().block(i).map(|(start, b)| (b.id(), start)).expect("block");
    let a = at(100.0);
    assert_eq!(((a.block, a.block_start), a.offset), (block(2), 20.0));
    let a = at(115.0);
    assert_eq!(((a.block, a.block_start), a.offset), (block(3), -5.0), "8 px under the top is the next block");
    assert_eq!(a.resolve(s.syntax(), &heights), 115.0);
}

/// CM6 `webtest-draw.ts:245-251` "stabilizes the scroll position in the middle": blocks above the anchor are
/// measured far taller than their estimates; the anchored block stays where it was on screen.
#[test]
fn measurements_above_the_anchor_dont_move_it() {
    let s = state(&paragraphs(1000));
    let mut heights = heights_of(&s);
    let scroll_top = 20010.0;
    let anchor = ScrollAnchor::from_scroll_top(s.syntax(), &heights, scroll_top);
    let (index, _, _) = s.syntax().block_at(anchor.block_start).expect("block");
    let screen_y = heights.top_of(index) - scroll_top;
    for i in index - 30..index {
        heights.set_measured(i, 130.0);
    }
    let scroll_top = anchor.resolve(s.syntax(), &heights);
    assert!((heights.top_of(index) - scroll_top - screen_y).abs() < 2.0);
    assert_eq!(scroll_top, 20010.0 + 30.0 * 90.0);
}

/// `e3/layout.md` §6.3 "Edit above the viewport doesn't move visible text" (D20 scroll-anchor stability).
#[test]
fn an_edit_above_the_viewport_doesnt_move_the_screen() {
    let s = state(&paragraphs(400));
    let mut heights = heights_of(&s);
    let scroll_top = heights.top_of(300) + 7.0;
    let mut anchor = ScrollAnchor::from_scroll_top(s.syntax(), &heights, scroll_top);
    let id = anchor.block;
    let (s, _) = edit(&s, &mut heights, &mut anchor, 0..0, "a new paragraph\nof two lines\n\n");
    let index = s.syntax().block_at(anchor.block_start).map(|(i, _, b)| (i, b.id())).expect("block");
    assert_eq!(index, (301, id));
    let scroll_top = anchor.resolve(s.syntax(), &heights);
    assert_eq!(heights.top_of(301) - scroll_top, -7.0, "the anchored block's screen y is unchanged");
}

#[test]
fn a_deleted_anchor_falls_back_to_the_block_at_its_start() {
    let s = state(&paragraphs(10));
    let mut heights = heights_of(&s);
    let scroll_top = heights.top_of(4) + 30.0;
    let mut anchor = ScrollAnchor::from_scroll_top(s.syntax(), &heights, scroll_top);
    let (start, block) = s.syntax().block(4).expect("block");
    let (next, _) = edit(&s, &mut heights, &mut anchor, start..start + block.len(), "");
    let (index, _, now) = next.syntax().block_at(anchor.block_start).expect("block");
    assert_eq!(index, 4);
    assert_ne!(now.id(), anchor.block);
    assert_eq!(anchor.resolve(next.syntax(), &heights), heights.top_of(4) + 30.0);

    let mut short = anchor;
    short.offset = 500.0;
    assert_eq!(short.resolve(next.syntax(), &heights), heights.top_of(4) + heights.height(4), "offset clamped to the block");
}

/// Zed `test_autoscroll` (`editor_tests.rs:3682`) with Typora's 140 px margin.
#[test]
fn autoscroll_fit() {
    let fit = |top: f32, bottom: f32, scroll: f32| resolve_autoscroll(Autoscroll::Fit, top, bottom, scroll, 600.0, 140.0);
    assert_eq!(fit(300.0, 320.0, 0.0), None, "inside the margins");
    assert_eq!(fit(460.0, 480.0, 0.0), Some(20.0), "below: bottom + margin at the view's bottom");
    assert_eq!(fit(1000.0, 1020.0, 0.0), Some(560.0));
    assert_eq!(fit(200.0, 220.0, 50.0), None);
    assert_eq!(fit(100.0, 120.0, 200.0), Some(0.0), "above: top − margin, not past the document's top");
    assert_eq!(fit(500.0, 520.0, 600.0), Some(360.0));
    assert_eq!(fit(100.0, 1000.0, 300.0), None, "a target taller than the view stays");
}

/// Zed `test_autoscroll_high_margin_keeps_cursor_centered` (`editor_tests.rs:3783`): the margin is capped at
/// half the free space.
#[test]
fn autoscroll_margin_capped_by_a_short_view() {
    let r = resolve_autoscroll(Autoscroll::Fit, 1000.0, 1020.0, 0.0, 200.0, 140.0);
    assert_eq!(r, Some(1000.0 - 90.0), "margin 90 each side: the target is centred");
    assert_eq!(resolve_autoscroll(Autoscroll::Fit, 1000.0, 1020.0, 910.0, 200.0, 140.0), None);
}

#[test]
fn autoscroll_center_and_top() {
    assert_eq!(resolve_autoscroll(Autoscroll::Center, 1000.0, 1020.0, 0.0, 600.0, 140.0), Some(710.0));
    assert_eq!(resolve_autoscroll(Autoscroll::Center, 1000.0, 1020.0, 710.0, 600.0, 140.0), None);
    assert_eq!(resolve_autoscroll(Autoscroll::Top, 1000.0, 1020.0, 0.0, 600.0, 140.0), Some(860.0));
    assert_eq!(resolve_autoscroll(Autoscroll::Top, 50.0, 70.0, 300.0, 600.0, 140.0), Some(0.0));
}

const WORDS: &[&str] = &["lorem", "ipsum", " ", "\n", "\n\n", "dolor sit"];

proptest! {
    #![proptest_config(crate::proptest_config(200))]

    /// Edits anywhere above the anchored block (plain words and line breaks, so they can't open a construct that
    /// swallows it) keep its on-screen y, as estimates above it change.
    #[test]
    fn edits_above_keep_the_anchored_block_on_screen(
        anchor_block in 40usize..60,
        into in 0.0..60.0f32,
        edits in prop::collection::vec((0.0..1.0f64, 0usize..30, prop::collection::vec(prop::sample::select(WORDS), 0..6)), 1..10),
    ) {
        let mut s = state(&paragraphs(60));
        let mut heights = HeightTree::new(s.syntax(), s.doc(), &HeightOracle::uniform(20.0, 10.0, 120.0));
        let scroll_top = heights.top_of(anchor_block) + into.min(heights.height(anchor_block) - 9.0);
        let mut anchor = ScrollAnchor::from_scroll_top(s.syntax(), &heights, scroll_top);
        let id = anchor.block;
        let screen_y = heights.top_of(anchor_block) - scroll_top;
        for (at, len, insert) in edits {
            // Edits end before the blank line above the anchored block.
            let limit = anchor.block_start.saturating_sub(2);
            let from = (at * limit as f64) as usize;
            let to = (from + len).min(limit);
            let tr = s.update(TransactionSpec::edits([Edit::replace(from..to, insert.concat())]));
            let next = s.apply(&tr);
            if !Arc::ptr_eq(s.syntax(), next.syntax()) {
                let reparse = next.syntax().last_reparse().expect("reparse");
                heights.apply_reparse(next.syntax(), next.doc(), reparse, &HeightOracle::uniform(20.0, 10.0, 120.0));
            }
            anchor = anchor.map(tr.changes().desc());
            s = next;
            let (index, start, block) = s.syntax().block_at(anchor.block_start).expect("block");
            prop_assert_eq!((block.id(), start), (id, anchor.block_start));
            let y = heights.top_of(index) - anchor.resolve(s.syntax(), &heights);
            prop_assert!((y - screen_y).abs() < 1e-2, "screen y {} became {}", screen_y, y);
        }
    }
}
