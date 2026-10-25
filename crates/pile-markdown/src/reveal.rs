//! The reveal rule (D10): which hidden syntax shows around the selection.
//!
//! Inline: the markers of the outermost inline span whose closed range contains a selection end show, with every
//! marker nested in it (Typora's `brush.expand`, `research/typora/source.md` §1.3). `assoc` decides between two
//! spans that touch at the caret. A caret in plain text reveals nothing; a selection reveals the spans at its
//! two ends, not the ones it merely covers. Block markers (`#`, bullets, `>`, table pipes) never show. A fenced
//! code block shows its fences while a selection end is inside it. While text is being composed or the pointer
//! is down, the reveal is frozen: the previous one is mapped through changes, not recomputed.

use std::ops::Range;

use crate::change::{Assoc, ChangeDesc};
use crate::selection::Selection;
use crate::state::EditorState;
use crate::syntax::{BlockId, MarkerKind, NodeKind, SpanKind, Syntax};

/// A heading's `#`s, shown beside the caret's line (W4, `research/editor-core/writing-feel.md` §4): the editor
/// draws them muted in the margin left of the heading's text, so its level shows and nothing in the text moves.
/// They stay hidden in the text as every block marker is (D10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HangingMarker {
    /// The `#`s in the document, without the space after them.
    pub range: Range<usize>,
    pub level: u8,
}

/// The heading marker to hang beside the main selection head's line: `Some` on the page when that line is an
/// ATX heading's (empty or not), `None` elsewhere, for a setext heading and in source, where markers show.
pub fn hanging_marker(state: &EditorState) -> Option<HangingMarker> {
    if state.config().shows_source() {
        return None;
    }
    let doc = state.doc();
    let line = doc.line_at(state.selection().main().head());
    let (_, start, block) = state.syntax().block_at(line.from)?;
    let (at, end) = (line.from - start, line.to - start);
    let (heading, level) = block.nodes().iter().find_map(|n| match n.kind {
        NodeKind::Heading { level, setext: false } if at <= n.range.start && n.range.start <= end => Some((n.range.start, level)),
        _ => None,
    })?;
    let marker = block.spans().iter().find(|s| s.kind == SpanKind::Marker(MarkerKind::Heading) && s.range.start == heading)?;
    let hashes = doc.slice_to_string(start + marker.range.start..start + marker.range.end).bytes().take_while(|&b| b == b'#').count();
    (hashes > 0).then(|| HangingMarker { range: start + marker.range.start..start + marker.range.start + hashes, level })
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

/// What shows: inline spans whose markers are revealed, and code blocks whose fences are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    /// Document ranges of the revealed outermost spans, sorted, disjoint.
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
    /// The reveal for `selection` over `syntax`, or `previous` mapped through `changes` while frozen.
    pub fn compute(syntax: &Syntax, selection: &Selection, input: RevealInput, previous: &Reveal, changes: &ChangeDesc) -> Reveal {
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
