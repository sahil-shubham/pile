//! Replacing matches (`e7/modes-find.md` §3.4): the replacement takes the place and style of the match's first
//! character. The rest of the match's visible text goes; markers and hidden content inside the match stay, except
//! that a span left with no visible text goes whole, markers and hidden content with it (an escape goes with its
//! character always: a lone backslash would escape what follows). Inside a table cell the replacement is written as
//! a cell takes it (`\|`). A line break in a replacement is refused in a heading or a destination.

use std::collections::HashMap;
use std::ops::Range;

use crate::change::{ChangeSet, Edit};
use crate::commands::table::{Table, cell_text, outer_pipes};
use crate::state::EditorState;
use crate::syntax::{SpanKind, TopBlock};
use crate::transaction::{Changes, HistoryPolicy, Input, Isolate, TransactionSpec, UserEvent};

use super::{BlockText, Matcher, Piece, PieceKind, SearchIndex, SearchOptions};

/// Spans that go whole when a replacement leaves them no visible text. Not images: an image with no alt text
/// still shows its picture.
fn emptiable(kind: SpanKind) -> bool {
    matches!(
        kind,
        SpanKind::Strong
            | SpanKind::Emphasis
            | SpanKind::Strike
            | SpanKind::Highlight(_)
            | SpanKind::Sub
            | SpanKind::Sup
            | SpanKind::Underline
            | SpanKind::Code
            | SpanKind::Link
            | SpanKind::Autolink
            | SpanKind::InlineMath
            | SpanKind::DisplayMath
            | SpanKind::Escape
    )
}

/// One match's edits and the source range they stay in: from its first character to its last, widened over the
/// whole of any span it empties.
#[derive(Clone, Debug)]
pub(crate) struct Planned {
    pub edits: Vec<Edit>,
    pub extended: Range<usize>,
    /// The match's own range: its first character's source start to its last's source end. Read by the I1
    /// property (the widening holds no visible byte).
    #[cfg_attr(not(test), allow(dead_code))]
    pub range: Range<usize>,
}

/// The edits replacing the match `display` of `piece` (in the block `block` starting at `start`) with `text`, or
/// `None` where the replacement is refused.
fn plan_one(state: &EditorState, start: usize, block: &TopBlock, piece: &Piece, display: Range<usize>, text: &str) -> Option<Planned> {
    if matches!(piece.kind(), PieceKind::Heading | PieceKind::Address) && !piece.in_cell() && text.contains(['\n', '\r']) {
        return None;
    }
    let doc = state.doc();
    let src = piece.to_source(display.clone());
    let p0 = src.start;
    let mut deleted: Vec<Range<usize>> = Vec::new();
    for seg in &piece.segs[piece.segs.partition_point(|s| s.display.end <= display.start)..] {
        if seg.display.start >= display.end {
            break;
        }
        if seg.copy {
            let (a, b) = (seg.display.start.max(display.start), seg.display.end.min(display.end));
            deleted.push(seg.source.start + (a - seg.display.start)..seg.source.start + (b - seg.display.start));
        } else {
            deleted.push(seg.source.clone());
        }
    }
    if !piece.is_hidden() {
        // The spans the match touches start no earlier than the line the piece starts on.
        let first_line = doc.line_at(start + piece.segs.first().map_or(0, |s| s.source.start)).from - start;
        let spans = block.spans();
        let lo = spans.partition_point(|s| s.range.start < first_line);
        let hi = spans.partition_point(|s| s.range.start < src.end);
        for span in &spans[lo..hi] {
            if !emptiable(span.kind) || span.range.end <= src.start {
                continue;
            }
            let (mut any, mut inside) = (false, true);
            for seg in &piece.segs[piece.segs.partition_point(|s| s.source.end <= span.range.start)..] {
                if seg.source.start >= span.range.end {
                    break;
                }
                let shown = if seg.copy {
                    let (a, b) = (seg.source.start.max(span.range.start), seg.source.end.min(span.range.end));
                    (a < b).then(|| seg.display.start + (a - seg.source.start)..seg.display.start + (b - seg.source.start))
                } else {
                    (span.range.start <= seg.source.start && seg.source.end <= span.range.end).then(|| seg.display.clone())
                };
                if let Some(d) = shown {
                    any = true;
                    inside &= display.start <= d.start && d.end <= display.end;
                }
            }
            let holds_first = span.range.start <= p0 && p0 < span.range.end;
            if any && inside && (span.kind == SpanKind::Escape || text.is_empty() || !holds_first) {
                deleted.push(span.range.clone());
            }
        }
    }
    deleted.sort_by_key(|r| r.start);
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(deleted.len());
    for r in deleted {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    let abs = |r: &Range<usize>| start + r.start..start + r.end;
    let target = merged.iter().position(|r| r.start <= p0 && p0 < r.end)?;
    let out = if piece.in_cell() { cell_text(doc, &abs(&merged[target]), text).0 } else { text.to_string() };
    let mut edits: Vec<Edit> =
        merged.iter().enumerate().map(|(i, r)| if i == target { Edit::replace(abs(r), out.as_str()) } else { Edit::delete(abs(r)) }).collect();
    // A row written without outer pipes keeps an emptied first or last cell by gaining the pipe it lacks there
    // (both, for its only cell), as clearing cells does.
    if piece.kind() == PieceKind::Cell && out.is_empty() {
        let deleted: Vec<Range<usize>> = merged.iter().map(abs).collect();
        if let Some(table) = Table::at(state, deleted[0].start) {
            edits.extend(outer_pipes(&table, &deleted));
        }
    }
    edits.sort_by_key(|e| (e.from, e.to));
    let extended = start + merged.first()?.start..start + merged.last()?.end;
    Some(Planned { edits, extended, range: abs(&src) })
}

/// The plans for `items` (block start, block, piece, display range, replacement), in document order; a match
/// whose range meets an earlier one's (an emptied link taking a match in its destination with it) is dropped.
fn plan_many<'a>(state: &EditorState, items: impl Iterator<Item = (usize, &'a Piece, Range<usize>, String)>) -> Vec<Planned> {
    let syntax = state.syntax();
    let mut plans: Vec<Planned> = items
        .filter_map(|(start, piece, display, text)| {
            let (_, _, block) = syntax.block_at(start)?;
            plan_one(state, start, block, piece, display, &text)
        })
        .collect();
    plans.sort_by_key(|p| (p.extended.start, p.extended.end));
    let mut kept: Vec<Planned> = Vec::with_capacity(plans.len());
    for plan in plans {
        if kept.last().is_none_or(|last| plan.extended.start >= last.extended.end) {
            kept.push(plan);
        }
    }
    kept
}

/// Every match of `index` (made from `state`) replaced, planned.
pub(crate) fn plan_all(state: &EditorState, index: &SearchIndex, matcher: &Matcher, replacement: &str) -> Vec<Planned> {
    let matches: Vec<_> = index.matches(matcher).collect();
    plan_many(
        state,
        matches.into_iter().filter_map(|m| {
            let (piece, display) = index.piece_of(&m)?;
            let text = matcher.expand(piece, display.clone(), replacement);
            Some((index.block_start(m.at.0), piece, display, text))
        }),
    )
}

fn spec(state: &EditorState, plans: Vec<Planned>) -> Option<TransactionSpec> {
    if state.config().read_only || plans.is_empty() {
        return None;
    }
    let edits = plans.into_iter().flat_map(|p| p.edits);
    let changes = ChangeSet::of(edits, state.doc().len());
    let spec = TransactionSpec { changes: Changes::Set(changes), ..TransactionSpec::default() };
    Some(spec.with_user_event(UserEvent::Input(Input::Replace)).with_history(HistoryPolicy::Isolate(Isolate::Full)))
}

/// Replaces the matches of `matcher` at `ranges` (each a [`Match::range`](super::Match::range) in `state`'s
/// document; one that isn't a match there now is skipped) with `replacement`, in one transaction and undo step.
/// The selection is mapped; the host sets it on the next match, mapping through the spec's
/// [`Changes::Set`]. `None` when nothing is replaced, or read-only.
pub fn replace(state: &EditorState, matcher: &Matcher, ranges: &[Range<usize>], replacement: &str) -> Option<TransactionSpec> {
    let options = SearchOptions::of(state.config());
    let page_start = state.fold().map_or(0, |f| f.end);
    let mut texts: HashMap<usize, BlockText> = HashMap::new();
    for r in ranges.iter().filter(|r| r.start >= page_start) {
        if let Some((_, start, block)) = state.syntax().block_at(r.start) {
            texts.entry(start).or_insert_with(|| BlockText::build(state.doc(), start, block, options));
        }
    }
    let mut items = Vec::new();
    for r in ranges {
        let Some((_, start, _)) = state.syntax().block_at(r.start) else { continue };
        let Some(text) = texts.get(&start) else { continue };
        let found = text.pieces().iter().find_map(|piece| {
            matcher.find_in(piece).into_iter().find(|d| piece.to_source(d.clone()) == (r.start - start..r.end - start)).map(|d| (piece, d))
        });
        if let Some((piece, display)) = found {
            let replaced = matcher.expand(piece, display.clone(), replacement);
            items.push((start, piece, display, replaced));
        }
    }
    spec(state, plan_many(state, items.into_iter()))
}

/// Replaces every match of `matcher` in `index` (made from `state`: [`SearchIndex::new`] or
/// [`SearchIndex::update`]) with `replacement`: one transaction, one undo step, never searching a replacement
/// again. `None` without a match, or read-only.
pub fn replace_all(state: &EditorState, index: &SearchIndex, matcher: &Matcher, replacement: &str) -> Option<TransactionSpec> {
    spec(state, plan_all(state, index, matcher, replacement))
}
