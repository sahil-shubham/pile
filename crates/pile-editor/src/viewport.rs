//! The viewport, the scroll anchor and autoscroll (D12, `e3/layout.md` §4).
//!
//! The viewport is the run of blocks the element lays out: the visible ones plus CM6's 1000 px margin, biased
//! toward the scroll direction, kept while it still covers the screen (hysteresis), plus the blocks holding the
//! selection's ends wherever they are. The scroll position is not a pixel offset but a [`ScrollAnchor`]: a block
//! and an offset into it, so measuring or editing blocks above the screen doesn't move what's on it.

#[cfg(test)]
mod tests;

use std::ops::Range;

use pile_markdown::syntax::{BlockId, Syntax};
use pile_markdown::{Assoc, ChangeDesc};

use crate::heights::HeightTree;

/// How far past the screen the viewport reaches, split between above and below (CM6 `VP.Margin`,
/// `viewstate.ts:53-56`).
pub const MARGIN: f32 = 1000.0;
/// The least cover a kept viewport must have past the screen's edges (CM6 `VP.MinCoverMargin`).
const MIN_COVER_MARGIN: f32 = 10.0;
/// The most cover a scroll's bias can ask a kept viewport for (CM6 `VP.MaxCoverMargin`).
const MAX_COVER_MARGIN: f32 = 250.0;
/// Where under the scroll top the anchor block is taken (CM6 `scrollAnchorAt`, `viewstate.ts:602-605`): a block
/// whose last few pixels are still on screen doesn't anchor.
const ANCHOR_PROBE: f32 = 8.0;

/// The blocks to lay out, and the y span they cover.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
    /// Block indices.
    pub blocks: Range<usize>,
    /// The top of the first block.
    pub top: f32,
    /// The bottom of the last block.
    pub bottom: f32,
}

impl Viewport {
    /// `blocks` (clamped to the tree) with the y span they cover now.
    fn over(heights: &HeightTree, blocks: Range<usize>) -> Viewport {
        let end = blocks.end.min(heights.len());
        let start = blocks.start.min(end);
        Viewport { blocks: start..end, top: heights.top_of(start), bottom: heights.top_of(end) }
    }

    /// Whether this viewport still serves the screen `visible_top..visible_bottom` while scrolling by `bias`: it
    /// covers the screen with some margin (more toward the scroll) and doesn't reach past twice [`MARGIN`]
    /// (CM6 `viewportIsAppropriate`, `viewstate.ts:427-436`). Its `top`/`bottom` must be current.
    fn is_appropriate(&self, heights: &HeightTree, visible_top: f32, visible_bottom: f32, bias: f32) -> bool {
        let cover_top = (-bias).clamp(MIN_COVER_MARGIN, MAX_COVER_MARGIN);
        let cover_bottom = bias.clamp(MIN_COVER_MARGIN, MAX_COVER_MARGIN);
        (self.blocks.start == 0 || self.top <= visible_top - cover_top)
            && (self.blocks.end == heights.len() || self.bottom >= visible_bottom + cover_bottom)
            && self.top > visible_top - 2.0 * MARGIN
            && self.bottom < visible_bottom + 2.0 * MARGIN
    }

    /// The viewport after `changes` took the document from `old` (its blocks are `old`'s) to `new`: the blocks
    /// now around where its first and last blocks were (CM6 `mapViewport`, `viewstate.ts:419-423`). Check it
    /// with [`viewport`] as `prev`, which recomputes its y span.
    pub fn map(&self, old: &Syntax, changes: &ChangeDesc, new: &Syntax) -> Viewport {
        let from = old.block(self.blocks.start).map_or(old.len(), |(start, _)| start);
        let to = match self.blocks.end.checked_sub(1).and_then(|last| old.block(last)) {
            Some((start, block)) if !self.blocks.is_empty() => start + block.len(),
            _ => from,
        };
        let from = changes.map_pos(from, Assoc::Before);
        let to = changes.map_pos(to, Assoc::After);
        let first = new.block_at(from).map_or(0, |(index, _, _)| index);
        // `to` is an end: the block holding the byte before it.
        let last = new.block_at(to.saturating_sub(1).max(from)).map_or(0, |(index, _, _)| index);
        let end = if new.len_blocks() == 0 || self.blocks.is_empty() { first } else { last + 1 };
        Viewport { blocks: first..end.max(first), top: self.top, bottom: self.bottom }
    }
}

/// The viewport for the screen at `scroll_top`, `view_height` high, and the endpoint blocks it leaves out.
///
/// - `prev` (current for this document: mapped through edits with [`Viewport::map`]) is kept while it is still
///   appropriate, so a small scroll doesn't change the laid-out set (hysteresis).
/// - `bias` is the scroll delta since the last frame when both screen edges moved the same way, else 0 (CM6
///   `viewstate.ts:347-348`). It moves the margin toward the scroll: `+MARGIN` or more puts all of it below.
/// - `endpoint_blocks` (the blocks of the selection's anchor and head) are laid out even when off screen, so
///   the caret, `bounds_for_range` and accessibility have real geometry (CM6 `viewstate.ts:194-205`); those
///   outside the viewport come back sorted and deduplicated.
pub fn viewport(
    heights: &HeightTree,
    scroll_top: f32,
    view_height: f32,
    prev: Option<&Viewport>,
    bias: f32,
    endpoint_blocks: &[usize],
) -> (Viewport, Vec<usize>) {
    let visible_top = scroll_top;
    let visible_bottom = scroll_top + view_height;
    let kept = prev
        .map(|prev| Viewport::over(heights, prev.blocks.clone()))
        .filter(|vp| vp.is_appropriate(heights, visible_top, visible_bottom, bias));
    let vp = kept.unwrap_or_else(|| {
        // CM6 `getViewport` (`viewstate.ts:391-417`): the share of the margin above the screen.
        let margin_top = 0.5 - (bias / MARGIN / 2.0).clamp(-0.5, 0.5);
        let (first, _) = heights.block_at_y(visible_top - margin_top * MARGIN);
        let (last, _) = heights.block_at_y(visible_bottom + (1.0 - margin_top) * MARGIN);
        Viewport::over(heights, first..last + 1)
    });
    let mut extra: Vec<usize> =
        endpoint_blocks.iter().copied().filter(|&i| i < heights.len() && !vp.blocks.contains(&i)).collect();
    extra.sort_unstable();
    extra.dedup();
    (vp, extra)
}

/// The scroll position as a block and an offset from its top, so the block stays put on screen when heights
/// above it change (measurements landing, edits) (`e3/layout.md` §4.2; Zed `scroll.rs:48-57`).
///
/// The block is found by `block_start`, mapped through every change with [`Assoc::Before`] (CM6
/// `changes.mapPos(from, -1)`, `viewstate.ts:237-238`); the id only checks that it's still the same block, since
/// an id → index lookup would need a second index.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollAnchor {
    pub block: BlockId,
    pub block_start: usize,
    /// The scroll top's distance below the block's top. Negative when the block starts just under the scroll
    /// top ([`ANCHOR_PROBE`]).
    pub offset: f32,
}

impl ScrollAnchor {
    /// The anchor for the screen at `scroll_top`: the block a few pixels under it. In an empty document (no
    /// blocks) the block is `BlockId(0)`, an id `Syntax` never gives a block.
    pub fn from_scroll_top(syntax: &Syntax, heights: &HeightTree, scroll_top: f32) -> ScrollAnchor {
        let (index, top) = heights.block_at_y(scroll_top + ANCHOR_PROBE);
        match syntax.block(index) {
            Some((start, block)) => ScrollAnchor { block: block.id(), block_start: start, offset: scroll_top - top },
            None => ScrollAnchor { block: BlockId(0), block_start: 0, offset: scroll_top.max(0.0) },
        }
    }

    /// The anchor after `changes`: the offset stays, the block's start moves with the text before it.
    pub fn map(&self, changes: &ChangeDesc) -> ScrollAnchor {
        ScrollAnchor { block_start: changes.map_pos(self.block_start, Assoc::Before), ..*self }
    }

    /// The scroll top this anchor gives now, at least 0. The caller clamps it to the document's bottom, which
    /// needs the view's height.
    ///
    /// If the anchored block is gone (another id, or `block_start` now inside a block), the block now at
    /// `block_start` takes its place with the offset clamped to its height [INFERENCE: `e3/layout.md` §4.2].
    pub fn resolve(&self, syntax: &Syntax, heights: &HeightTree) -> f32 {
        let Some((index, start, block)) = syntax.block_at(self.block_start) else { return 0.0 };
        let offset = if block.id() == self.block && start == self.block_start {
            self.offset
        } else {
            self.offset.min(heights.height(index))
        };
        (heights.top_of(index) + offset).max(0.0)
    }
}

/// Where in its block the anchor sits, when the block is laid out: a long list is one block, and measuring its
/// items above the screen must not move the item on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UnitAnchor {
    /// The document position of the unit's start, mapped like the block's.
    pub pos: usize,
    /// The scroll top's distance below the unit's top.
    pub offset: f32,
}

/// The scroll position (D12): anchored to a block (and a unit in it), or pinned to the document's bottom, where it
/// stays as text is appended or blocks above are measured (CM6 `editorview.ts:434-436`, the `Bottom` state of
/// `e3/layout.md` §4.2). Any user scroll away from the bottom anchors again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ScrollState {
    Anchored { anchor: ScrollAnchor, unit: Option<UnitAnchor> },
    Bottom,
}

impl ScrollState {
    /// This position after `changes`.
    pub fn map(&self, changes: &ChangeDesc) -> ScrollState {
        match self {
            ScrollState::Anchored { anchor, unit } => ScrollState::Anchored {
                anchor: anchor.map(changes),
                unit: unit.map(|u| UnitAnchor { pos: changes.map_pos(u.pos, Assoc::Before), ..u }),
            },
            ScrollState::Bottom => ScrollState::Bottom,
        }
    }
}

/// Where a scroll request puts its target (Zed `AutoscrollStrategy`, `scroll/autoscroll.rs:100-110`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Autoscroll {
    /// Scroll only as far as needed to show the target with the margin around it.
    Fit,
    /// Centre the target.
    Center,
    /// Put the target at the top, below the margin.
    Top,
    /// Leave the view alone when the target is inside it with the margin around it, otherwise centre it: a find
    /// jump, which shows the most context around a match it had to scroll to (`e7/modes-find.md` §3.5).
    Jump,
    /// Put the target's row `dy` below the view's top (negative: partly above it), whatever the margin: a
    /// relayout that must not move what the user is reading (the source-mode toggle, Typora row 13).
    Keep { dy: f32 },
}

/// The scroll top that shows `target_top..target_bottom` per `req`, or `None` if the scroll stays. At least 0;
/// the caller clamps it to the document's bottom.
///
/// `margin` (Typora's 140 px, D12, is the caller's default) is capped on each side at half the space the target
/// leaves in the view, so a tall target or a short view keeps it centred rather than oscillating (Zed
/// `fit_autoscroll_margins`, `scroll/autoscroll.rs:302-320`). `Fit` scrolls only when exactly one edge is out
/// (Zed `:249-262`): a target taller than the view stays where it is.
pub fn resolve_autoscroll(
    req: Autoscroll,
    target_top: f32,
    target_bottom: f32,
    scroll_top: f32,
    view_height: f32,
    margin: f32,
) -> Option<f32> {
    let margin = margin.min((view_height - (target_bottom - target_top)).max(0.0) / 2.0);
    let new_top = match req {
        Autoscroll::Fit => {
            let up = target_top - margin < scroll_top;
            let down = target_bottom + margin > scroll_top + view_height;
            match (up, down) {
                (true, false) => target_top - margin,
                (false, true) => target_bottom + margin - view_height,
                _ => return None,
            }
        }
        Autoscroll::Center => (target_top + target_bottom) / 2.0 - view_height / 2.0,
        Autoscroll::Jump => {
            if target_top - margin >= scroll_top && target_bottom + margin <= scroll_top + view_height {
                return None;
            }
            (target_top + target_bottom) / 2.0 - view_height / 2.0
        }
        Autoscroll::Top => target_top - margin,
        Autoscroll::Keep { dy } => target_top - dy,
    }
    .max(0.0);
    (new_top != scroll_top).then_some(new_top)
}
