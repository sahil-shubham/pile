//! The reveal rule (D10): which hidden syntax shows around the selection.
//!
//! Inline: the markers of the outermost inline span whose closed range contains a selection end show, with every
//! marker nested in it (Typora's `brush.expand`, `research/typora/source.md` §1.3). `assoc` decides between two
//! spans that touch at the caret. A caret in plain text reveals nothing; a selection reveals the spans at its
//! two ends, not the ones it merely covers. A fenced code block shows its fences while a selection end is inside
//! it. While text is being composed or the pointer is down, the reveal is frozen: the previous one is mapped
//! through changes, not recomputed.
//!
//! Block markers (W10, `research/editor-core/writing-feel.md` §4): a heading's `#`s show, in the line, while a
//! selection end is on its line; a list item's bullet or number with its task box, and a quote line's `>`, show
//! as their source while a selection end is inside them ([`MarkerRegion`]). Table pipes never show.

use std::ops::Range;

use crate::change::{Assoc, ChangeDesc};
use crate::decoration::{line_infos, line_marker};
use crate::selection::Selection;
use crate::syntax::{BlockId, MarkerKind, NodeKind, SpanKind, Syntax};
use crate::text::{Line, Text};

/// The block marker in front of a line's text that the caret can stand in, and that shows as its source while it
/// does (W10): an ATX heading's `#`s, a list item's bullet or number with its task box (on the item's first line),
/// or a quote line's innermost `>`, each with the spacing up to the text. Indentation before it stays hidden.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkerRegion {
    /// From the marker's first byte to where the line's text starts, in document positions.
    pub range: Range<usize>,
    /// An ATX heading's `#`s: they show while a selection end is anywhere on the line, not only inside them.
    pub heading: bool,
}

impl MarkerRegion {
    /// Whether a selection end at `pos`, on the region's line, shows it. Where the text starts is the text's, not
    /// the marker's: a caret there leaves an item's bullet drawn.
    pub fn shown_at(&self, pos: usize) -> bool {
        self.heading || (self.range.start <= pos && pos < self.range.end)
    }

    /// Whether `pos` is a caret stop inside the marker (before where the text starts).
    pub fn holds(&self, pos: usize) -> bool {
        self.range.start <= pos && pos < self.range.end
    }
}

/// The marker region of `line` ([`MarkerRegion`]), as the parse reads it (the line being typed read as the page
/// shows it, I4′). `None` for a line with none: a paragraph outside a quote, an item's later lines, a setext
/// heading, code, a table row.
pub fn marker_region(doc: &Text, syntax: &Syntax, line: &Line) -> Option<MarkerRegion> {
    let (_, start, block) = syntax.block_at(line.from)?;
    let text = doc.slice_to_string(line.from..line.to);
    let info = *line_infos(doc, start, block, &text, line.from - start).first()?;
    let (range, kind) = line_marker(block, &info)?;
    Some(MarkerRegion { range: start + range.start..start + range.end, heading: kind == MarkerKind::Heading })
}

/// Why the reveal is frozen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freeze {
    /// The input method has marked text (D13).
    Composing,
    /// The pointer is down, until shortly after it's released (atomic-editor's freeze).
    Pointer,
}

/// What the reveal is computed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RevealInput {
    pub freeze: Option<Freeze>,
}

/// What shows: inline spans whose markers are revealed, block markers shown as their source, and code blocks whose
/// fences are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    /// Document ranges of the revealed outermost spans and shown marker regions ([`MarkerRegion::range`]), sorted,
    /// disjoint: a marker region lies before its line's text, where no inline span is.
    spans: Vec<Range<usize>>,
    /// Fenced code blocks whose fence lines show.
    fences: Vec<BlockId>,
}

/// Inline spans that hide syntax and reveal it: the ones that have markers or a hidden destination.
fn reveals(kind: SpanKind) -> bool {
    matches!(
        kind,
        SpanKind::Strong
            | SpanKind::Emphasis
            | SpanKind::Strike
            | SpanKind::Highlight(_)
            | SpanKind::Sub
            | SpanKind::Sup
            | SpanKind::Underline
            | SpanKind::BreakTag
            | SpanKind::Code
            | SpanKind::Link
            | SpanKind::Image
            | SpanKind::Autolink
            | SpanKind::Escape
            | SpanKind::HardBreak
            | SpanKind::InlineMath
            | SpanKind::DisplayMath
    )
}

impl Reveal {
    /// The reveal for `selection` over `syntax` (of `doc`), or `previous` mapped through `changes` while frozen.
    pub fn compute(doc: &Text, syntax: &Syntax, selection: &Selection, input: RevealInput, previous: &Reveal, changes: &ChangeDesc) -> Reveal {
        if input.freeze.is_some() {
            return previous.map(changes);
        }
        let mut reveal = Reveal::default();
        for range in selection.ranges() {
            let ends: &[usize] = if range.is_empty() { &[range.head()] } else { &[range.from(), range.to()] };
            for (i, &end) in ends.iter().enumerate() {
                // A caret uses its association; a selection's start looks forward into it, its end back.
                let assoc = if !range.is_empty() {
                    if i == 0 { Assoc::After } else { Assoc::Before }
                } else {
                    range.assoc().unwrap_or(Assoc::Before)
                };
                reveal.add_at(syntax, end, assoc);
                // A selection's end at a line's start looks back: it ends with the line above's break, not in this
                // line's marker (as `add_at` takes the block before for inline spans).
                let line = doc.line_at(end);
                if !range.is_empty() && assoc == Assoc::Before && end == line.from && line.number > 0 {
                    continue;
                }
                if let Some(region) = marker_region(doc, syntax, &line).filter(|r| r.shown_at(end)) {
                    reveal.spans.push(region.range);
                }
            }
        }
        reveal.spans.sort_by_key(|r| (r.start, r.end));
        reveal.spans.dedup();
        reveal.fences.sort();
        reveal.fences.dedup();
        reveal
    }

    fn add_at(&mut self, syntax: &Syntax, pos: usize, assoc: Assoc) {
        // The block holding `pos`, and the one before when `pos` is its start and the caret looks back.
        let Some((index, start, block)) = syntax.block_at(pos) else { return };
        let candidates = [Some((start, block)), index.checked_sub(1).and_then(|p| syntax.block(p)).filter(|_| pos == start)];
        for (start, block) in candidates.into_iter().flatten() {
            let at = pos - start.min(pos);
            if block.nodes().iter().any(|n| matches!(n.kind, NodeKind::Code { fenced: true }) && n.range.start <= at && at <= n.range.end) {
                self.fences.push(block.id());
            }
            // Spans whose closed range holds the position; when two touch there, the caret's side picks one.
            let touching: Vec<Range<usize>> = block
                .spans()
                .iter()
                .filter(|s| reveals(s.kind) && s.range.start <= at && at <= s.range.end)
                .map(|s| s.range.clone())
                .collect();
            let fits = |r: &Range<usize>| match assoc {
                Assoc::Before => r.start < at || (r.start == at && r.end == at),
                Assoc::After => r.end > at || (r.start == at && r.end == at),
            };
            let preferred: Vec<&Range<usize>> = touching.iter().filter(|r| fits(r)).collect();
            let pool: Vec<&Range<usize>> = if preferred.is_empty() { touching.iter().collect() } else { preferred };
            // The outermost: the longest, then the earliest.
            if let Some(outer) = pool.iter().max_by_key(|r| (r.end - r.start, std::cmp::Reverse(r.start))) {
                self.spans.push(start + outer.start..start + outer.end);
            }
        }
    }

    /// The reveal of a caret inside the span at `span` (document positions) and nowhere else: what a layout measures
    /// a hidden span's source by, so it keeps the room the source takes shown (I4).
    pub fn of_span(span: Range<usize>) -> Reveal {
        Reveal { spans: vec![span], fences: Vec::new() }
    }

    /// This reveal with `ranges` (marker regions) shown too: what a layout measures a line's rows by with its marker
    /// as source, so the caret entering the marker never changes a height (I4, W10).
    pub fn and_shown(&self, ranges: impl IntoIterator<Item = Range<usize>>) -> Reveal {
        let mut spans = self.spans.clone();
        spans.extend(ranges);
        spans.sort_by_key(|r| (r.start, r.end));
        spans.dedup();
        Reveal { spans, fences: self.fences.clone() }
    }

    /// The revealed span ranges, in document positions.
    pub fn spans(&self) -> &[Range<usize>] {
        &self.spans
    }

    /// Whether a fenced code block shows its fences.
    pub fn shows_fences(&self, block: BlockId) -> bool {
        self.fences.binary_search(&block).is_ok()
    }

    /// Whether the syntax at `range` (a marker or a destination) shows: inside a revealed span. The list holds
    /// at most two spans per selection range.
    pub fn shows(&self, range: &Range<usize>) -> bool {
        self.spans.iter().any(|r| r.start <= range.start && range.end <= r.end)
    }

    /// This reveal in the document after `changes`: spans keep what they cover (their ends map inward, so text
    /// inserted at an edge stays outside); a span deleted entirely goes.
    pub fn map(&self, changes: &ChangeDesc) -> Reveal {
        if changes.is_empty() {
            return self.clone();
        }
        let spans = self
            .spans
            .iter()
            .filter_map(|r| {
                let from = changes.map_pos(r.start, Assoc::After);
                let to = changes.map_pos(r.end, Assoc::Before);
                (from < to).then_some(from..to)
            })
            .collect();
        Reveal { spans, fences: self.fences.clone() }
    }
}

#[cfg(test)]
mod tests;
