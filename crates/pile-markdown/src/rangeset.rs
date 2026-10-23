//! Interval sets for decorations (D9): sorted ranges whose order at one position is fixed by integer side bands,
//! built through a builder that asserts order, mapped through any change. CodeMirror 6's `RangeSet`
//! (`state/src/rangeset.ts`, MIT, © Marijn Haverbeke and others) without its chunks and layers: pile keeps one
//! small set per top-level block, so a flat `Vec` with a prefix maximum of range ends answers every query
//! (`research/editor-core/e2/rangeset.md` §4).

use crate::change::{Assoc, ChangeDesc, Track};

/// Side bands: where a range's ends sort against others at the same position (CM6 `decoration.ts:171-185`).
pub mod side {
    /// The end of a range that doesn't take text typed at its end.
    pub const NON_INCLUSIVE_END: i32 = -600_000_000;
    /// A block widget before a position.
    pub const BLOCK_BEFORE: i32 = -400_000_000;
    /// A line decoration.
    pub const LINE: i32 = -200_000_000;
    /// An inline widget before a position (its own side `<= 0` is added).
    pub const INLINE_BEFORE: i32 = -100_000_000;
    /// The start of a range that takes text typed at its start.
    pub const INCLUSIVE_START: i32 = -1;
    /// The end of a range that takes text typed at its end.
    pub const INCLUSIVE_END: i32 = 1;
    /// An inline widget after a position (its own side `> 0` is added).
    pub const INLINE_AFTER: i32 = 100_000_000;
    /// A block widget after a position.
    pub const BLOCK_AFTER: i32 = 300_000_000;
    /// The start of a range that doesn't take text typed at its start.
    pub const NON_INCLUSIVE_START: i32 = 500_000_000;
    /// A widget's own side is clamped to this, so it stays inside its band.
    pub const MAX_WIDGET_SIDE: i32 = 10_000;
}

/// What a set holds. The sides order ranges at one position; the map mode decides when a point is deleted.
pub trait RangeValue: Clone + PartialEq {
    fn start_side(&self) -> i32;
    fn end_side(&self) -> i32;
    /// A point covers its range as one unit (a hidden marker, a widget); a range does not (a style).
    fn is_point(&self) -> bool;
    /// When an empty range is dropped by a change around it; `None` never drops it.
    fn map_mode(&self) -> Option<Track> {
        Some(Track::Del)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry<V> {
    pub from: usize,
    pub to: usize,
    pub value: V,
}

/// A sorted set of ranges: by start, then start side, then insertion order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeSet<V> {
    entries: Vec<Entry<V>>,
    /// `max_to[i]` is the largest `to` among `entries[..=i]`: nested ranges have no order by end, and this
    /// finds the first entry that can reach a position.
    max_to: Vec<usize>,
}

impl<V> Default for RangeSet<V> {
    fn default() -> Self {
        RangeSet { entries: Vec::new(), max_to: Vec::new() }
    }
}

fn assoc(side: i32) -> Assoc {
    if side < 0 { Assoc::Before } else { Assoc::After }
}

/// Order of two entries' starts: position, then side.
fn start_key<V: RangeValue>(entry: &Entry<V>) -> (usize, i32) {
    (entry.from, entry.value.start_side())
}

impl<V: RangeValue> RangeSet<V> {
    pub fn empty() -> Self {
        RangeSet::default()
    }

    /// A set from entries in any order (a stable sort by start).
    pub fn of(mut entries: Vec<Entry<V>>) -> Self {
        if entries.windows(2).any(|w| start_key(&w[0]) > start_key(&w[1])) {
            entries.sort_by_key(start_key);
        }
        let mut builder = Builder::new();
        for entry in entries {
            builder.add(entry.from, entry.to, entry.value);
        }
        builder.finish()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[Entry<V>] {
        &self.entries
    }

    /// Every range touching `[from, to]` (ends included, so a range ending at `from` counts), in order.
    pub fn between(&self, from: usize, to: usize) -> impl Iterator<Item = &Entry<V>> + '_ {
        let first = self.max_to.partition_point(|&m| m < from);
        self.entries
            .get(first..)
            .unwrap_or_default()
            .iter()
            .take_while(move |e| e.from <= to)
            .filter(move |e| e.to >= from)
    }

    /// Every range ending at or after `pos`, in order.
    pub fn iter_from(&self, pos: usize) -> impl Iterator<Item = &Entry<V>> + '_ {
        self.between(pos, usize::MAX)
    }

    /// The set after `changes` (positions must be in the document `changes` starts from). Ranges map their
    /// ends by their sides; an empty range is dropped when its map mode says it was deleted; a range collapsed
    /// to nothing survives only when its end side doesn't sort before its start side (CM6 `rangeset.ts:133-160`).
    pub fn map(&self, changes: &ChangeDesc) -> Self {
        if changes.is_empty() {
            return self.clone();
        }
        let mut mapped = Vec::with_capacity(self.entries.len());
        for Entry { from, to, value } in &self.entries {
            let (start, end) = (value.start_side(), value.end_side());
            let (new_from, new_to) = if from == to {
                let at = match value.map_mode() {
                    Some(track) => changes.map_pos_tracked(*from, assoc(start), track),
                    None => Some(changes.map_pos(*from, assoc(start))),
                };
                let Some(at) = at else { continue };
                if start == end {
                    (at, at)
                } else {
                    let to = changes.map_pos(*from, assoc(end));
                    if to < at {
                        continue;
                    }
                    (at, to)
                }
            } else {
                let new_from = changes.map_pos(*from, assoc(start));
                let new_to = changes.map_pos(*to, assoc(end));
                if new_from > new_to || (new_from == new_to && start > 0 && end <= 0) {
                    continue;
                }
                (new_from, new_to)
            };
            if new_from == new_to && end < start {
                continue;
            }
            mapped.push(Entry { from: new_from, to: new_to, value: value.clone() });
        }
        RangeSet::of(mapped)
    }

    /// Walks `[from, to)` as CM6's `RangeSet.spans` does for one set: `span` for each stretch no point covers,
    /// with the ranges active there innermost first (shortest, then newest), and `point` for each point.
    /// A non-empty point hides what it covers; one ending where the previous point ended is skipped; empty
    /// points are all reported.
    pub fn spans(&self, from: usize, to: usize, visitor: &mut impl SpanVisitor<V>) {
        let mut pos = from;
        let mut active: Vec<&Entry<V>> = Vec::new();
        let mut covered_to = from;
        let first = self.max_to.partition_point(|&m| m < from);
        let flush = |pos: &mut usize, target: usize, active: &mut Vec<&Entry<V>>, visitor: &mut dyn SpanVisitor<V>| {
            while *pos < target {
                let next = active.iter().map(|e| e.to).filter(|&t| t > *pos).min().unwrap_or(target).min(target);
                let values: Vec<&V> = active.iter().map(|e| &e.value).collect();
                visitor.span(*pos, next, &values);
                *pos = next;
                active.retain(|e| e.to > *pos);
            }
            active.retain(|e| e.to > *pos);
        };
        for entry in self.entries.get(first..).unwrap_or_default() {
            let empty_point_at_end = entry.from == to && entry.from == entry.to && entry.value.is_point();
            if entry.from > to || (entry.from == to && !empty_point_at_end) {
                break;
            }
            if entry.to < from || (entry.to == from && entry.from < from) {
                continue;
            }
            let start = entry.from.max(pos);
            if entry.value.is_point() {
                if entry.from == entry.to {
                    if entry.from >= pos {
                        flush(&mut pos, entry.from, &mut active, visitor);
                        let values: Vec<&V> = active.iter().map(|e| &e.value).collect();
                        visitor.point(entry.from, entry.to, &entry.value, &values);
                    }
                    continue;
                }
                if entry.to <= covered_to {
                    continue;
                }
                flush(&mut pos, start, &mut active, visitor);
                let end = entry.to.min(to);
                let values: Vec<&V> = active.iter().filter(|e| e.to > end).map(|e| &e.value).collect();
                visitor.point(start, end, &entry.value, &values);
                pos = end;
                covered_to = entry.to;
                active.retain(|e| e.to > pos);
            } else if entry.to > pos {
                flush(&mut pos, start, &mut active, visitor);
                let at = active.partition_point(|a| a.to < entry.to);
                active.insert(at, entry);
            }
        }
        flush(&mut pos, to, &mut active, visitor);
    }
}

/// Receives [`RangeSet::spans`]'s walk.
pub trait SpanVisitor<V> {
    fn span(&mut self, from: usize, to: usize, active: &[&V]);
    fn point(&mut self, from: usize, to: usize, value: &V, active: &[&V]);
}

/// Builds a set from ranges added in order.
pub struct Builder<V> {
    entries: Vec<Entry<V>>,
}

impl<V: RangeValue> Default for Builder<V> {
    fn default() -> Self {
        Builder::new()
    }
}

impl<V: RangeValue> Builder<V> {
    pub fn new() -> Self {
        Builder { entries: Vec::new() }
    }

    /// Adds a range. Panics unless `(from, start side)` is at or after the last range's, and `from <= to`.
    pub fn add(&mut self, from: usize, to: usize, value: V) {
        assert!(from <= to, "range {from}..{to} ends before it starts");
        if let Some(last) = self.entries.last() {
            assert!(
                (from, value.start_side()) >= start_key(last),
                "ranges must be added sorted by `from` and start side: {from} after {}",
                last.from
            );
        }
        self.entries.push(Entry { from, to, value });
    }

    pub fn finish(self) -> RangeSet<V> {
        let mut max = 0;
        let max_to = self
            .entries
            .iter()
            .map(|e| {
                max = max.max(e.to);
                max
            })
            .collect();
        RangeSet { entries: self.entries, max_to }
    }
}

#[cfg(test)]
mod tests;
