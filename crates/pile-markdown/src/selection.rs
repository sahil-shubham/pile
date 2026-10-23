//! The selection: one or more ranges with an association side and a pixel goal (D5), the shape of CodeMirror
//! 6's `state/src/selection.ts` (MIT, © Marijn Haverbeke and others).

use smallvec::{SmallVec, smallvec};

use crate::change::{Assoc, ChangeDesc};
use crate::text::Text;

/// A horizontal position in layout pixels. Opaque to pile-markdown: only the layout makes and reads it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Px(pub f32);

/// One selection range: `anchor` stays put when it's extended, `head` moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelRange {
    anchor: usize,
    head: usize,
    /// For a caret: which side's character it belongs to (decides span touching and the row at a wrap).
    assoc: Option<Assoc>,
    /// Kept by vertical motion, dropped by any other.
    goal_x: Option<Px>,
    bidi: Option<u8>,
}

impl SelRange {
    /// A caret at `pos`.
    pub fn cursor(pos: usize) -> SelRange {
        SelRange { anchor: pos, head: pos, assoc: None, goal_x: None, bidi: None }
    }

    /// A range from `anchor` to `head`. A non-empty range is associated inward, so its ends stay with it.
    pub fn range(anchor: usize, head: usize) -> SelRange {
        let assoc = match head.cmp(&anchor) {
            std::cmp::Ordering::Less => Some(Assoc::After),
            std::cmp::Ordering::Greater => Some(Assoc::Before),
            std::cmp::Ordering::Equal => None,
        };
        SelRange { anchor, head, assoc, goal_x: None, bidi: None }
    }

    pub fn with_assoc(self, assoc: Option<Assoc>) -> SelRange {
        SelRange { assoc, ..self }
    }

    pub fn with_goal_x(self, goal_x: Option<Px>) -> SelRange {
        SelRange { goal_x, ..self }
    }

    pub fn with_bidi(self, bidi: Option<u8>) -> SelRange {
        SelRange { bidi: bidi.map(|level| level.min(6)), ..self }
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn head(&self) -> usize {
        self.head
    }

    pub fn from(&self) -> usize {
        self.anchor.min(self.head)
    }

    pub fn to(&self) -> usize {
        self.anchor.max(self.head)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn assoc(&self) -> Option<Assoc> {
        self.assoc
    }

    pub fn goal_x(&self) -> Option<Px> {
        self.goal_x
    }

    pub fn bidi(&self) -> Option<u8> {
        self.bidi
    }

    /// The range in the document after `change`. A caret maps with `assoc`; a non-empty range maps its
    /// start forward and its end backward, so typing at its edges doesn't grow it (`selection.ts:69-78`).
    pub fn map(&self, change: &ChangeDesc, assoc: Assoc) -> SelRange {
        let (from, to) = if self.is_empty() {
            let pos = change.map_pos(self.anchor, assoc);
            (pos, pos)
        } else {
            (change.map_pos(self.from(), Assoc::After), change.map_pos(self.to(), Assoc::Before))
        };
        // A range whose contents were all deleted collapses; it keeps its direction otherwise.
        let to = to.max(from);
        let (anchor, head) = if self.anchor <= self.head { (from, to) } else { (to, from) };
        SelRange { anchor, head, ..*self }
    }

    /// This range extended to cover at least `from..to`, keeping its anchor unless the anchor is inside.
    pub fn extend(&self, from: usize, to: usize) -> SelRange {
        if from <= self.anchor && to >= self.anchor {
            return SelRange::range(from, to);
        }
        let head = if from.abs_diff(self.anchor) > to.abs_diff(self.anchor) { from } else { to };
        SelRange::range(self.anchor, head)
    }

    /// Same anchor, head and goal; with `include_assoc`, carets must also agree on their side.
    pub fn eq_with(&self, other: &SelRange, include_assoc: bool) -> bool {
        self.anchor == other.anchor
            && self.head == other.head
            && self.goal_x == other.goal_x
            && (!include_assoc || !self.is_empty() || self.assoc == other.assoc)
    }
}

/// The selection: sorted, non-overlapping ranges (touching only when non-empty) and the main one's index.
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    ranges: SmallVec<[SelRange; 1]>,
    main: usize,
}

impl Selection {
    pub fn single(range: SelRange) -> Selection {
        Selection { ranges: smallvec![range], main: 0 }
    }

    pub fn cursor(pos: usize) -> Selection {
        Selection::single(SelRange::cursor(pos))
    }

    pub fn range(anchor: usize, head: usize) -> Selection {
        Selection::single(SelRange::range(anchor, head))
    }

    /// Sorts and merges `ranges` into a valid selection (`selection.ts:184-226`). Panics when empty.
    pub fn new(ranges: impl IntoIterator<Item = SelRange>, main: usize) -> Selection {
        let mut indexed: SmallVec<[(usize, SelRange); 1]> = ranges.into_iter().enumerate().collect();
        assert!(!indexed.is_empty(), "a selection needs at least one range");
        assert!(main < indexed.len(), "main range {main} out of {}", indexed.len());
        indexed.sort_by_key(|&(_, range)| range.from());
        let mut main = indexed.iter().position(|&(i, _)| i == main).expect("main is among the ranges");
        let mut ranges: SmallVec<[SelRange; 1]> = indexed.into_iter().map(|(_, range)| range).collect();
        let mut i = 1;
        while i < ranges.len() {
            let (range, prev) = (ranges[i], ranges[i - 1]);
            if if range.is_empty() { range.from() <= prev.to() } else { range.from() < prev.to() } {
                let from = prev.from();
                let to = range.to().max(prev.to());
                if i <= main {
                    main -= 1;
                }
                let merged = if range.anchor > range.head { SelRange::range(to, from) } else { SelRange::range(from, to) };
                ranges.remove(i);
                ranges[i - 1] = merged;
            } else {
                i += 1;
            }
        }
        Selection { ranges, main }
    }

    pub fn ranges(&self) -> &[SelRange] {
        &self.ranges
    }

    pub fn main_index(&self) -> usize {
        self.main
    }

    pub fn main(&self) -> SelRange {
        self.ranges[self.main]
    }

    /// Only the main range.
    pub fn as_single(&self) -> Selection {
        if self.ranges.len() == 1 { self.clone() } else { Selection::single(self.main()) }
    }

    /// Adds a range, as the new main range unless `main` is false.
    pub fn add_range(&self, range: SelRange, main: bool) -> Selection {
        let ranges = std::iter::once(range).chain(self.ranges.iter().copied());
        Selection::new(ranges, if main { 0 } else { self.main + 1 })
    }

    /// Replaces range `which` and renormalises.
    pub fn replace_range(&self, range: SelRange, which: usize) -> Selection {
        let mut ranges = self.ranges.clone();
        ranges[which] = range;
        Selection::new(ranges, self.main)
    }

    /// The selection in the document after `change` (carets map with `assoc`).
    pub fn map(&self, change: &ChangeDesc, assoc: Assoc) -> Selection {
        if change.is_empty() {
            return self.clone();
        }
        Selection::new(self.ranges.iter().map(|range| range.map(change, assoc)), self.main)
    }

    /// Same ranges by position (and goal); with `include_assoc`, carets must also agree on their side.
    pub fn eq_with(&self, other: &Selection, include_assoc: bool) -> bool {
        self.main == other.main
            && self.ranges.len() == other.ranges.len()
            && self.ranges.iter().zip(&other.ranges).all(|(a, b)| a.eq_with(b, include_assoc))
    }

    /// Asserts that every end is inside `doc` and on a char boundary there (I3).
    pub fn check(&self, doc: &Text) {
        for range in &self.ranges {
            for pos in [range.anchor, range.head] {
                assert!(doc.is_char_boundary(pos), "selection end {pos} is outside the document or inside a char (length {})", doc.len());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{ChangeSet, Edit};

    fn shape(sel: &Selection) -> Vec<(usize, usize)> {
        sel.ranges().iter().map(|r| (r.anchor(), r.head())).collect()
    }

    // CM6 `state/test/test-selection.ts`.
    #[test]
    fn stores_ranges_with_a_primary_range() {
        let sel = Selection::new([SelRange::range(0, 1), SelRange::range(3, 2), SelRange::range(4, 5)], 1);
        assert_eq!(sel.main().from(), 2);
        assert_eq!(sel.main().to(), 3);
        assert_eq!(sel.main().anchor(), 3);
        assert_eq!(sel.main().head(), 2);
        assert_eq!(shape(&sel), [(0, 1), (3, 2), (4, 5)]);
    }

    #[test]
    fn merges_and_sorts_ranges_when_normalizing() {
        let sel = Selection::new(
            [
                SelRange::range(10, 12),
                SelRange::range(6, 7),
                SelRange::range(4, 5),
                SelRange::range(3, 4),
                SelRange::range(0, 6),
                SelRange::range(7, 8),
                SelRange::range(9, 13),
                SelRange::range(13, 14),
            ],
            0,
        );
        assert_eq!(shape(&sel), [(0, 6), (6, 7), (7, 8), (9, 13), (13, 14)]);
        assert_eq!(sel.main_index(), 3);
    }

    #[test]
    fn merges_adjacent_point_ranges_when_normalizing() {
        let sel = Selection::new(
            [SelRange::range(10, 12), SelRange::range(12, 12), SelRange::range(12, 12), SelRange::range(10, 10), SelRange::range(8, 10)],
            0,
        );
        assert_eq!(shape(&sel), [(8, 10), (10, 12)]);
    }

    #[test]
    fn merging_keeps_an_inverted_range_inverted() {
        let sel = Selection::new([SelRange::range(1, 3), SelRange::range(5, 2)], 0);
        assert_eq!(shape(&sel), [(5, 1)]);
    }

    #[test]
    fn carets_at_one_place_merge() {
        let sel = Selection::new([SelRange::cursor(0), SelRange::cursor(0)], 1);
        assert_eq!(shape(&sel), [(0, 0)]);
        assert_eq!(sel.main_index(), 0);
    }

    #[test]
    fn non_empty_ranges_may_touch() {
        let sel = Selection::new([SelRange::range(0, 2), SelRange::range(2, 4)], 1);
        assert_eq!(shape(&sel), [(0, 2), (2, 4)]);
        assert_eq!(sel.main_index(), 1);
    }

    #[test]
    fn a_range_does_not_grow_when_typing_at_its_edges() {
        let sel = Selection::range(2, 5);
        let change = ChangeSet::of([Edit::insert(2, "x"), Edit::insert(5, "y")], 8);
        assert_eq!(shape(&sel.map(change.desc(), Assoc::Before)), [(3, 6)]);
    }

    #[test]
    fn carets_follow_assoc_through_an_insertion_at_them() {
        let change = ChangeSet::of([Edit::insert(2, "xy")], 4);
        assert_eq!(Selection::cursor(2).map(change.desc(), Assoc::Before).main().head(), 2);
        assert_eq!(Selection::cursor(2).map(change.desc(), Assoc::After).main().head(), 4);
    }

    #[test]
    fn a_range_whose_text_is_deleted_collapses() {
        let change = ChangeSet::of([Edit::delete(1..6)], 8);
        let mapped = Selection::range(5, 2).map(change.desc(), Assoc::Before);
        assert_eq!(shape(&mapped), [(1, 1)]);
    }

    #[test]
    fn mapping_keeps_goal_and_assoc() {
        let range = SelRange::cursor(3).with_goal_x(Some(Px(40.0))).with_assoc(Some(Assoc::After));
        let change = ChangeSet::of([Edit::insert(0, "ab")], 4);
        let mapped = range.map(change.desc(), Assoc::Before);
        assert_eq!(mapped.head(), 5);
        assert_eq!(mapped.goal_x(), Some(Px(40.0)));
        assert_eq!(mapped.assoc(), Some(Assoc::After));
    }

    #[test]
    fn extend_keeps_the_anchor_unless_covered() {
        let range = SelRange::range(5, 7);
        assert_eq!((range.extend(9, 9).anchor(), range.extend(9, 9).head()), (5, 9));
        assert_eq!((range.extend(1, 2).anchor(), range.extend(1, 2).head()), (5, 1));
        let covered = range.extend(3, 8);
        assert_eq!((covered.anchor(), covered.head()), (3, 8));
    }

    #[test]
    fn eq_compares_assoc_only_when_asked_and_only_for_carets() {
        let a = Selection::single(SelRange::cursor(2).with_assoc(Some(Assoc::Before)));
        let b = Selection::single(SelRange::cursor(2).with_assoc(Some(Assoc::After)));
        assert!(a.eq_with(&b, false));
        assert!(!a.eq_with(&b, true));
    }

    #[test]
    #[should_panic(expected = "inside a char")]
    fn check_rejects_positions_inside_a_char() {
        Selection::cursor(1).check(&Text::from_str("é"));
    }
}
