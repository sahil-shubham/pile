//! Editing commands: pure functions from a state to the change they make (D14, D16). Each returns `None` when
//! it doesn't apply (read-only, nothing to do), so a key can fall through to the next binding.
//!
//! Positions are bytes; a line break is the whole of it (`\n`, `\r` or `\r\n`). Motion and deletion step over
//! extended grapheme clusters within a line, cross lines whole, and never leave the caret inside a line's hidden
//! container prefix (outer quote markers, the indentation inside a list item), which doesn't show (D10). A line's
//! own block marker is the exception (W10): ← from where the text starts walks into it, and it shows as its source
//! while the caret is there.
//! Rules and their sources: `research/editor-core/e2/commands.md`.

pub mod inline;
pub mod layout;
pub mod structure;
pub mod table;
pub mod words;

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_script::{Script, UnicodeScript};

use crate::change::{Assoc, ChangeSet, Edit};
use crate::decoration::{self, line_prefix};
use crate::selection::{Px, SelRange, Selection};
use crate::reveal::marker_region;
use crate::state::{EditorState, RangeChange};
use crate::syntax::{MarkerKind, SpanKind};
use crate::text::{Line, Text};
use crate::transaction::{Delete, Input, Select, TransactionSpec, UserEvent};
use words::{next_grapheme, prev_grapheme};

/// A command: the change it makes to a state, or `None` when it doesn't apply.
pub type Command = fn(&EditorState) -> Option<TransactionSpec>;

/// The text of `line`, without its break.
pub(crate) fn line_text(doc: &Text, line: &Line) -> String {
    doc.slice_to_string(line.range())
}

/// Where `line`'s text starts: after its container prefix (D10).
pub fn content_start(state: &EditorState, line: &Line) -> usize {
    let Some((_, start, block)) = state.syntax().block_at(line.from) else { return line.from };
    let block_text = state.doc().slice_to_string(start..start + block.len());
    line.from + line_prefix(block, &block_text, line.from - start).min(line.to - line.from)
}

/// The furthest left the caret lands in `line`: the line's start in source (`Config::shows_source`), where the
/// prefix shows as text; on the page, where its text starts ([`content_start`]), or in a table row its first cell's
/// text (pipes and padding don't show, D17). Arriving from another line, ⌘←, ⌃A and clicks stop here; only ← and
/// ⇧← from here walk on into the line's marker ([`marker_floor`], W10). Structure rules still decide "at the
/// text's start" by [`content_start`], so Enter, Backspace and Tab make the same bytes in both modes
/// (`typora-bugs.md` row 14).
pub fn caret_floor(state: &EditorState, line: &Line) -> usize {
    if state.config().shows_source() {
        return line.from;
    }
    table::page_cells(state, line).map_or_else(|| content_start(state, line), |cells| cells[0].start)
}

/// The furthest left a character step reaches in `line`: on the page, the start of the line's marker region when
/// it has one (W10: the marker shows as its source while the caret is in it), else [`caret_floor`]. With
/// [`caret_floor`], the line's stops a host's own keys use (pile's Vim: `0` and `^`).
pub fn marker_floor(state: &EditorState, line: &Line) -> usize {
    let floor = caret_floor(state, line);
    if state.config().shows_source() {
        return floor;
    }
    marker_region(state.doc(), state.syntax(), line).map_or(floor, |r| r.range.start.min(floor))
}

/// W10: `state` with its one caret moved from inside a marker region shown as its source to where the line's text
/// starts, for the keys that act on the line's structure from anywhere in its marker (Enter, ⇧Enter, Tab, ⇧Tab;
/// ⌫ only from the marker's start, `at_start`). `None` for anything else: a selection, several carets, a caret
/// outside a marker, source mode.
pub(crate) fn caret_out_of_marker(state: &EditorState, at_start: bool) -> Option<EditorState> {
    if state.config().shows_source() || state.selection().ranges().len() != 1 {
        return None;
    }
    let r = state.selection().main();
    let pos = r.head();
    let region = marker_region(state.doc(), state.syntax(), &state.doc().line_at(pos)).filter(|m| r.is_empty() && m.holds(pos))?;
    if at_start && pos != region.range.start {
        return None;
    }
    Some(state.update(TransactionSpec::select(Selection::cursor(region.range.end))).state())
}

/// The furthest right the caret stands in `line`: its end, or on the page in a table row its last cell's text end.
pub(crate) fn caret_ceiling(state: &EditorState, line: &Line) -> usize {
    table::page_cells(state, line).and_then(|cells| cells.last().map(|c| c.end)).unwrap_or(line.to)
}

/// `selection` with every end moved to where the page can show a caret: out of a line's hidden prefix to where
/// its text starts (a line's marker region is a place it can, W10), out of a table row's pipes and padding to the
/// end of the cell before (the first cell's start before it), and off a line that is all hidden syntax (a setext
/// underline, a table's delimiter row) to the end of the line above. `None` when every end already is one, or when
/// the state shows source, where the caret stands anywhere. Coming back from source, and an undo on the page
/// bringing back a selection made in source, run it.
pub fn page_selection(state: &EditorState, selection: &Selection) -> Option<Selection> {
    if state.config().shows_source() {
        return None;
    }
    let doc = state.doc();
    let place = |pos: usize| -> Option<(usize, Assoc)> {
        let line = doc.line_at(pos);
        if line.number > 0 && hidden_line(state, &line) {
            return Some((caret_ceiling(state, &doc.line(line.number - 1)), Assoc::Before));
        }
        if let Some(cells) = table::page_cells(state, &line) {
            if cells.iter().any(|c| c.start <= pos && pos <= c.end) {
                return None;
            }
            return Some(match cells.iter().rposition(|c| c.end < pos) {
                Some(i) => (cells[i].end, Assoc::Before),
                None => (cells[0].start, Assoc::After),
            });
        }
        let start = content_start(state, &line);
        let in_marker = || marker_region(doc, state.syntax(), &line).is_some_and(|r| r.holds(pos));
        (pos < start && !in_marker()).then_some((start, Assoc::After))
    };
    let mut moved = false;
    let ranges: Vec<SelRange> = selection
        .ranges()
        .iter()
        .map(|&r| {
            let (anchor, head) = (place(r.anchor()), place(r.head()));
            if anchor.is_none() && head.is_none() {
                return r;
            }
            moved = true;
            let (a, (h, assoc)) = (anchor.map_or(r.anchor(), |p| p.0), head.unwrap_or((r.head(), r.assoc().unwrap_or(Assoc::After))));
            if a == h { SelRange::cursor(h).with_assoc(Some(assoc)) } else { SelRange::range(a, h) }
        })
        .collect();
    moved.then(|| Selection::new(ranges, selection.main_index()))
}

/// Whether `line` is all hidden syntax the caret never stops on: a table's delimiter row, a setext underline. An
/// ATX heading being typed (`#`, `# `) is all marker too, but it is the line the caret is on: not hidden. In
/// source nothing is hidden.
fn hidden_line(state: &EditorState, line: &Line) -> bool {
    if state.config().shows_source() {
        return false;
    }
    let Some((_, start, block)) = state.syntax().block_at(line.from) else { return false };
    // The underline's whole line, past any quote or list indentation (`line_prefix` counts the run as prefix).
    let underline = || {
        let text = state.doc().slice_to_string(line.from..line.to);
        let text = text.trim_start_matches(['>', ' ', '\t']).trim_end();
        !text.is_empty() && (text.bytes().all(|b| b == b'=') || text.bytes().all(|b| b == b'-'))
    };
    line.to > line.from
        && block.spans().iter().any(|s| {
            let kind_hides = match s.kind {
                SpanKind::Marker(MarkerKind::TableDelimiter) => true,
                SpanKind::Marker(MarkerKind::Heading) => underline(),
                _ => false,
            };
            kind_hides && start + s.range.start <= content_start(state, line) && start + s.range.end >= line.to
        })
}

/// The first line motion and deletion reach going back: the page's first line while the host's frontmatter is
/// folded (D26), else the document's first.
pub(crate) fn first_line(state: &EditorState) -> usize {
    state.fold().map_or(0, |fold| state.doc().line_at(fold.end).number)
}

/// One step from `pos`: the next or previous grapheme boundary in the line, or across the line break to where
/// the adjacent line's text starts or ends. Back from where a line's text starts it walks into the line's marker,
/// grapheme by grapheme (W10, [`marker_floor`]); arriving from another line it lands where the text starts. In a
/// table row on the page it steps within a cell's text, from one cell's text to the next, and out of the row from
/// its last cell (D17, `e6/tables.md` §0.3): never onto a pipe or padding, which don't show. `None` at the
/// document's edges.
pub(crate) fn step(state: &EditorState, pos: usize, forward: bool) -> Option<usize> {
    step_by(state, pos, forward, true)
}

/// [`step`], walking into a line's marker only with `markers` (paragraph motion steps over it, as a word motion
/// does: the marker is not the text).
fn step_by(state: &EditorState, pos: usize, forward: bool, markers: bool) -> Option<usize> {
    let floor = |line: &Line| if markers { marker_floor(state, line) } else { caret_floor(state, line) };
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let cells = table::page_cells(state, &line);
    if let Some(cells) = &cells
        && let Some(target) = step_in_row(doc, &line, cells, pos, forward)
    {
        return Some(target);
    }
    let mut target = if forward {
        if pos >= line.to || cells.is_some() {
            let next = line.number + 1;
            if next >= doc.line_count() {
                return None;
            }
            line = doc.line(next);
            caret_floor(state, &line)
        } else {
            let from = floor(&line).max(pos);
            let text = line_text(doc, &line);
            line.from + next_grapheme(&text, from - line.from)
        }
    } else {
        let start = floor(&line);
        if pos <= start || cells.is_some() {
            if line.number <= first_line(state) {
                return (pos < start).then_some(start);
            }
            line = doc.line(line.number - 1);
            caret_ceiling(state, &line)
        } else {
            let at = pos.min(line.to);
            if at < pos {
                at
            } else {
                let text = line_text(doc, &line);
                (line.from + prev_grapheme(&text, at - line.from)).max(start)
            }
        }
    };
    // Lines that are all hidden syntax are passed over.
    while hidden_line(state, &line) {
        let next = if forward { line.number + 1 } else { line.number.checked_sub(1).filter(|&n| n >= first_line(state))? };
        if next >= doc.line_count() {
            return None;
        }
        line = doc.line(next);
        target = if forward { caret_floor(state, &line) } else { caret_ceiling(state, &line) };
    }
    Some(target)
}

/// One step from `pos` within a table row whose cells' texts are `cells`: a grapheme within a cell's text, or to
/// the next (previous) cell's text start (end). `None` past the row's last (first) cell: the step leaves the row.
fn step_in_row(doc: &Text, line: &Line, cells: &[Range<usize>], pos: usize, forward: bool) -> Option<usize> {
    let text = line_text(doc, line);
    if forward {
        if let Some(cell) = cells.iter().find(|c| c.start <= pos && pos < c.end) {
            return Some((line.from + next_grapheme(&text, pos - line.from)).min(cell.end));
        }
        cells.iter().find(|c| c.start > pos).map(|c| c.start)
    } else {
        if let Some(cell) = cells.iter().find(|c| c.start < pos && pos <= c.end) {
            return Some((line.from + prev_grapheme(&text, pos - line.from)).max(cell.start));
        }
        cells.iter().rev().find(|c| c.end < pos).map(|c| c.end)
    }
}

/// A caret at `pos` after moving: forward, it belongs to the character before it; backward, after.
fn caret(pos: usize, forward: bool) -> SelRange {
    SelRange::cursor(pos).with_assoc(Some(if forward { Assoc::Before } else { Assoc::After }))
}

/// A selection change, or `None` if it changes nothing (CM6 `moveSel`, assoc included).
fn select(state: &EditorState, f: impl Fn(SelRange) -> SelRange) -> Option<TransactionSpec> {
    let old = state.selection();
    let new = Selection::new(old.ranges().iter().map(|&r| f(r)), old.main_index());
    if new.eq_with(old, true) {
        return None;
    }
    Some(TransactionSpec::select(new).with_user_event(UserEvent::Select(Select::Keyboard)).scrolled())
}

/// Moves each caret by `target`, or collapses a non-empty range to its edge in that direction.
fn move_by(state: &EditorState, forward: bool, target: impl Fn(usize) -> Option<usize>) -> Option<TransactionSpec> {
    select(state, |r| {
        if !r.is_empty() {
            return caret(if forward { r.to() } else { r.from() }, forward);
        }
        target(r.head()).map_or(r, |pos| caret(pos, forward))
    })
}

/// Moves each range's head by `target`, keeping its anchor.
fn extend_by(state: &EditorState, target: impl Fn(usize) -> Option<usize>) -> Option<TransactionSpec> {
    select(state, |r| target(r.head()).map_or(r, |head| SelRange::range(r.anchor(), head)))
}

pub fn move_char_forward(state: &EditorState) -> Option<TransactionSpec> {
    move_by(state, true, |pos| step(state, pos, true))
}

pub fn move_char_backward(state: &EditorState) -> Option<TransactionSpec> {
    move_by(state, false, |pos| step(state, pos, false))
}

pub fn select_char_forward(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| step(state, pos, true))
}

pub fn select_char_backward(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| step(state, pos, false))
}

/// ⌥→'s target: the end of the next word, on this line or the lines after it (AppKit's skip-separators rule). A
/// table row's words are its cells' (excess cells don't show).
fn word_end_after(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let mut at = pos.max(caret_floor(state, &line));
    loop {
        let text = line_text(doc, &line);
        let ceiling = caret_ceiling(state, &line);
        if at <= ceiling
            && let Some(end) = words::next_word_end(state.config().words.as_ref(), &text[..ceiling - line.from], at - line.from)
        {
            return Some(line.from + end);
        }
        if line.number + 1 >= doc.line_count() {
            return (pos < ceiling).then_some(ceiling);
        }
        line = doc.line(line.number + 1);
        at = caret_floor(state, &line);
    }
}

/// ⌥←'s target: the start of the previous word. Inside a line's marker shown as its source (W10), the marker's
/// start: a marker is not a word of the text.
fn word_start_before(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let floor = marker_floor(state, &line);
    if floor < pos && pos < caret_floor(state, &line) {
        return Some(floor);
    }
    let mut at = pos.min(caret_ceiling(state, &line));
    loop {
        let text = line_text(doc, &line);
        let start = caret_floor(state, &line);
        // Only words in the line's text count: a task's hidden `[x]` is not one (in source it shows, and is).
        if let Some(s) = words::prev_word_start(state.config().words.as_ref(), &text, at - line.from).filter(|&s| line.from + s >= start) {
            return Some(line.from + s);
        }
        if line.number <= first_line(state) {
            return (pos > start).then_some(start);
        }
        line = doc.line(line.number - 1);
        at = caret_ceiling(state, &line);
    }
}

pub fn move_word_forward(state: &EditorState) -> Option<TransactionSpec> {
    move_by(state, true, |pos| word_end_after(state, pos))
}

pub fn move_word_backward(state: &EditorState) -> Option<TransactionSpec> {
    move_by(state, false, |pos| word_start_before(state, pos))
}

pub fn select_word_forward(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| word_end_after(state, pos))
}

pub fn select_word_backward(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| word_start_before(state, pos))
}

/// The first and last source lines of the paragraph `pos` is in, as it shows: one source line under
/// [`LineBreaks::Shown`](decoration::LineBreaks::Shown); under `Joined`, a paragraph's lines joined at soft breaks
/// flow as one ([`decoration::soft_breaks`], which the layout uses too). ⌃A, ⌃E, ⌃K, ⌥↑/⌥↓ and a triple-click
/// take it as one paragraph, as AppKit does a paragraph of its text.
fn shown_paragraph(state: &EditorState, pos: usize) -> (Line, Line) {
    let doc = state.doc();
    let line = doc.line_at(pos);
    let line_breaks = state.config().shown_line_breaks();
    if line_breaks == decoration::LineBreaks::Shown {
        return (line, line);
    }
    let Some((_, start, block)) = state.syntax().block_at(pos) else { return (line, line) };
    let text = doc.slice_to_string(start..start + block.len());
    let infos = decoration::line_infos(doc, start, block, &text, 0);
    let joins = decoration::soft_breaks(block, &infos, line_breaks);
    let Some(i) = infos.iter().position(|l| start + l.start == line.from) else { return (line, line) };
    let first = (0..i).rev().take_while(|&j| joins[j]).last().unwrap_or(i);
    let last = (i..infos.len()).find(|&j| !joins.get(j).copied().unwrap_or(false)).unwrap_or(i);
    (doc.line_at(start + infos[first].start), doc.line_at(start + infos[last].start))
}

/// ⌃A: where the paragraph's text starts (its line's start in source).
fn paragraph_start(state: &EditorState, pos: usize) -> Option<usize> {
    let (first, _) = shown_paragraph(state, pos);
    Some(caret_floor(state, &first))
}

/// ⌃E: the paragraph's end, before its line break (in a table row, its last cell's text end).
fn paragraph_end(state: &EditorState, pos: usize) -> Option<usize> {
    Some(caret_ceiling(state, &shown_paragraph(state, pos).1))
}

pub fn move_to_paragraph_start(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |r| caret(paragraph_start(state, r.head()).unwrap_or(r.head()), false))
}

pub fn move_to_paragraph_end(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |r| caret(paragraph_end(state, r.head()).unwrap_or(r.head()), true))
}

pub fn select_to_paragraph_start(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| paragraph_start(state, pos))
}

pub fn select_to_paragraph_end(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |pos| paragraph_end(state, pos))
}

/// ⌥↑'s target, AppKit's `[moveBackward:, moveToBeginningOfParagraph:]`: one step back, then where that
/// paragraph's text starts, so a caret already at a paragraph's start reaches the previous one's.
fn paragraph_backward(state: &EditorState, pos: usize) -> usize {
    let pos = step_by(state, pos, false, false).unwrap_or(pos);
    paragraph_start(state, pos).unwrap_or(pos)
}

/// ⌥↓'s target, `[moveForward:, moveToEndOfParagraph:]`: one step forward, then that paragraph's end.
fn paragraph_forward(state: &EditorState, pos: usize) -> usize {
    let pos = step_by(state, pos, true, false).unwrap_or(pos);
    paragraph_end(state, pos).unwrap_or(pos)
}

/// ⌥⇧↓'s target: where the next paragraph's text starts, or the document's end on the last one. Not the
/// composition ⌥↓ uses: `moveParagraphForwardAndModifySelection:` on a real `NSTextView` takes `a‸b\ncd` to
/// `a«b\n»cd` (`research/editor-core/probes/appkit/paragraph.swift`).
fn next_paragraph_start(state: &EditorState, pos: usize) -> usize {
    let doc = state.doc();
    let mut n = shown_paragraph(state, pos).1.number + 1;
    while n < doc.line_count() {
        let line = doc.line(n);
        if !hidden_line(state, &line) {
            return caret_floor(state, &line);
        }
        n += 1;
    }
    doc.len()
}

/// Moves each range's head to `target(head)`, but stops at the anchor when the move would cross it: AppKit's
/// paragraph selection collapses before it turns (`»c«d` then ⌥⇧↓ gives `c‸d`, probed).
fn extend_to_anchor(state: &EditorState, target: impl Fn(usize) -> usize) -> Option<TransactionSpec> {
    select(state, |r| {
        let (anchor, head) = (r.anchor(), r.head());
        let to = target(head);
        let crosses = (head < anchor && to > anchor) || (head > anchor && to < anchor);
        SelRange::range(anchor, if crosses { anchor } else { to })
    })
}

/// ⌥↑: a range collapses to its start and a caret steps back, then to where the paragraph's text starts.
/// Behaviour from `NSTextView` (macOS 27, `research/editor-core/probes/appkit/paragraph.swift`): `ab\ncd‸` →
/// `ab\n‸cd` → `‸ab\ncd`.
pub fn move_paragraph_backward(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |r| {
        let to = if r.is_empty() { paragraph_backward(state, r.head()) } else { paragraph_start(state, r.from()).unwrap_or(r.from()) };
        caret(to, false)
    })
}

/// ⌥↓: a range collapses to its end and a caret steps forward, then to the paragraph's end.
pub fn move_paragraph_forward(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |r| {
        let to = if r.is_empty() { paragraph_forward(state, r.head()) } else { paragraph_end(state, r.to()).unwrap_or(r.to()) };
        caret(to, true)
    })
}

/// ⌥⇧↑ (`moveParagraphBackwardAndModifySelection:`): the head goes where ⌥↑ would take a caret.
pub fn select_paragraph_backward(state: &EditorState) -> Option<TransactionSpec> {
    extend_to_anchor(state, |pos| paragraph_backward(state, pos))
}

/// ⌥⇧↓ (`moveParagraphForwardAndModifySelection:`): the head goes to the next paragraph's start, taking the
/// line break with it.
pub fn select_paragraph_forward(state: &EditorState) -> Option<TransactionSpec> {
    extend_to_anchor(state, |pos| next_paragraph_start(state, pos))
}

/// Where the document starts for ⌘↑, ⌘⇧↑ and vertical motion: the page's first line while the host's
/// frontmatter is folded (D26).
pub fn doc_start(state: &EditorState) -> usize {
    match state.fold() {
        Some(fold) => caret_floor(state, &state.doc().line_at(fold.end)).max(fold.end),
        None => caret_floor(state, &state.doc().line(0)),
    }
}

/// Opens the host's folded frontmatter (D26): a caret at the end of its last property line, keeping `goal` for
/// the vertical motion after it, tagged so the fold's protection lets it in.
pub(crate) fn unfold(state: &EditorState, goal: Option<Px>) -> Option<TransactionSpec> {
    let target = state.unfold_target()?;
    let caret = SelRange::cursor(target).with_goal_x(goal);
    Some(TransactionSpec::select(Selection::single(caret)).with_user_event(UserEvent::Select(Select::Unfold)).scrolled())
}

/// Opens the host's folded frontmatter (D26): a caret at the end of its last property line, as ↑ from the page's
/// first row does. `None` unless it is folded. A host with a caret of its own asks for it where that step says so
/// ([`layout::RowStep::opens`]).
pub fn open_frontmatter(state: &EditorState) -> Option<TransactionSpec> {
    unfold(state, None)
}

/// ⌘↑: the document's start, or the page's while the host's frontmatter is folded; a caret already there opens
/// the frontmatter ("⌘↑ twice", D26).
pub fn move_to_document_start(state: &EditorState) -> Option<TransactionSpec> {
    let start = doc_start(state);
    let selection = state.selection();
    if selection.ranges().len() == 1 && selection.main().is_empty() && selection.main().head() == start {
        return unfold(state, None);
    }
    select(state, |_| caret(start, false)).map(|spec| single(state, spec))
}

/// ⌘↓: the document's end (in a table row, its last cell's text end).
pub fn move_to_document_end(state: &EditorState) -> Option<TransactionSpec> {
    let doc = state.doc();
    let end = caret_ceiling(state, &doc.line(doc.line_count() - 1));
    select(state, |_| caret(end, true)).map(|spec| single(state, spec))
}

pub fn select_to_document_start(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |_| Some(doc_start(state)))
}

pub fn select_to_document_end(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |_| Some(state.doc().len()))
}

/// ⌘A: everything, or the page while the host's frontmatter is folded (D26).
pub fn select_all(state: &EditorState) -> Option<TransactionSpec> {
    let from = state.fold().map_or(0, |fold| fold.end);
    select(state, |_| SelRange::range(from, state.doc().len())).map(|spec| single(state, spec))
}

/// Folds the host's open frontmatter (D26): a caret at the page's start. `None` when there is none or it is
/// already folded. The host binds it (Esc in pile), since pile-editor's keymap leaves Esc to the host.
pub fn close_frontmatter(state: &EditorState) -> Option<TransactionSpec> {
    let own = state.own_frontmatter()?;
    if state.fold().is_some() {
        return None;
    }
    let start = caret_floor(state, &state.doc().line_at(own.end)).max(own.end);
    Some(TransactionSpec::select(Selection::cursor(start)).with_user_event(UserEvent::Select(Select::Keyboard)).scrolled())
}

/// Keeps only the main range of a spec's selection (moving to a document edge merges every caret).
fn single(state: &EditorState, mut spec: TransactionSpec) -> TransactionSpec {
    let _ = state;
    if let Some(selection) = spec.selection.take() {
        spec.selection = Some(selection.as_single());
    }
    spec
}

/// The selection segment at `pos` (double-click): the word, punctuation character or whitespace run on `assoc`'s
/// side; at a line's start it looks forward and at its end back. An empty line gives a caret.
pub fn word_at(state: &EditorState, pos: usize, assoc: Assoc) -> SelRange {
    let doc = state.doc();
    let line = doc.line_at(pos);
    let start = caret_floor(state, &line);
    if line.to == start {
        return SelRange::cursor(start);
    }
    let forward = pos <= start || (pos < line.to && assoc == Assoc::After);
    let text = line_text(doc, &line);
    let segment = words::segment_at(state.config().words.as_ref(), &text, pos.max(start) - line.from, forward);
    SelRange::range((line.from + segment.start).max(start), line.from + segment.end)
}

/// The paragraph at `pos` as it shows, with its break (triple-click, Typora 1.3 "Correct range for triple
/// click"), from where its text starts: the source line under `LineBreaks::Shown`, the lines joined at soft breaks
/// under `Joined`.
pub fn line_at(state: &EditorState, pos: usize) -> SelRange {
    let (first, last) = shown_paragraph(state, pos);
    SelRange::range(caret_floor(state, &first), last.next)
}

/// Selects each range's lines whole, with their breaks; a range ending at a line's start leaves that line out.
pub fn select_line(state: &EditorState) -> Option<TransactionSpec> {
    let doc = state.doc();
    select(state, |r| {
        let first = doc.line_at(r.from());
        let mut last = doc.line_at(r.to());
        if !r.is_empty() && r.to() == last.from && last.number > first.number {
            last = doc.line(last.number - 1);
        }
        SelRange::range(caret_floor(state, &first), last.next)
    })
}

/// Typora's ⌘D (Select Word): each caret becomes the [`word_at`] it is on, looking at the character on its own
/// side (before it unless it belongs after); a non-empty range stays.
pub fn select_word(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |r| if r.is_empty() { word_at(state, r.head(), r.assoc().unwrap_or(Assoc::Before)) } else { r })
}

// --- Deletion. ---

/// Scripts whose clusters AppKit's backspace takes apart one code point at a time (`infra.md` §2.2; the
/// Brahmic scripts after Bengali and Tamil, Sinhala and Tibetan are the same family, unprobed).
fn decomposes(c: char) -> bool {
    matches!(
        c.script(),
        Script::Arabic
            | Script::Hebrew
            | Script::Syriac
            | Script::Thaana
            | Script::Devanagari
            | Script::Bengali
            | Script::Gurmukhi
            | Script::Gujarati
            | Script::Oriya
            | Script::Tamil
            | Script::Telugu
            | Script::Kannada
            | Script::Malayalam
            | Script::Sinhala
            | Script::Thai
            | Script::Lao
            | Script::Tibetan
            | Script::Myanmar
            | Script::Khmer
    )
}

/// What a deletion at one selection range does.
struct Deletion {
    /// Sorted, in the start document: deletions, and the outer pipes a table row may need ([`table::clear_range`]).
    edits: Vec<Edit>,
    /// The caret afterwards, in the document after `edits`.
    caret: usize,
    event: Delete,
    /// Whether a table kept bytes the deletion would otherwise have taken.
    kept: bool,
}

/// What deleting at `r` does: a non-empty range's text goes, or from the caret to `target(head)`. On the page a
/// table keeps its pipes, its cells' padding and its delimiter row (D17, `e6/tables.md` §0.3): a caret in a cell
/// deletes within that cell's text only (nothing at its edge, nothing in the bytes between cells), and a range
/// reaching into a table clears the cell text it covers ([`table::clear_range`]).
fn deletion(state: &EditorState, r: SelRange, target: &dyn Fn(usize) -> Option<usize>) -> Deletion {
    let doc = state.doc();
    let caret_after = |edits: &[Edit], pos: usize, assoc: Assoc| ChangeSet::of(edits.iter().cloned(), doc.len()).desc().map_pos(pos, assoc);
    if !r.is_empty() {
        let (from, to) = (r.from(), r.to());
        let cleared = table::clear_range(state, from, to);
        let kept = cleared.is_some();
        let edits = cleared.unwrap_or_else(|| vec![Edit::delete(from..to)]);
        let start = edits.iter().find(|e| e.from < e.to).map_or(from, |e| e.from);
        let caret = caret_after(&edits, start, Assoc::After);
        return Deletion { edits, caret, event: Delete::Selection, kept };
    }
    // A caret inside a CRLF deletes from the break's start: the break is one unit.
    let pos = r.head().min(doc.line_at(r.head()).to);
    let Some(t) = target(pos).filter(|&t| t != pos) else {
        return Deletion { edits: Vec::new(), caret: pos, event: Delete::Selection, kept: false };
    };
    let (mut from, mut to) = (t.min(pos), t.max(pos));
    let backward = t < pos;
    let event = if backward { Delete::Backward } else { Delete::Forward };
    let mut kept = false;
    if let Some(cell) = table::page_cell(state, pos) {
        let cell = cell.unwrap_or(pos..pos);
        kept = from < cell.start || to > cell.end;
        (from, to) = (from.max(cell.start), to.min(cell.end));
    }
    if from >= to {
        return Deletion { edits: Vec::new(), caret: pos, event, kept };
    }
    let cleared = table::clear_range(state, from, to);
    kept |= cleared.is_some();
    let edits = cleared.unwrap_or_else(|| vec![Edit::delete(from..to)]);
    let caret = caret_after(&edits, pos, if backward { Assoc::Before } else { Assoc::After });
    Deletion { edits, caret, event, kept }
}

/// The edits deleting the non-empty range `r` makes, and the caret after them ([`deletion`]).
pub(crate) fn delete_range(state: &EditorState, r: SelRange) -> (Vec<Edit>, usize) {
    let d = deletion(state, r, &|_| None);
    (d.edits, d.caret)
}

/// Deletes per range: a non-empty range's text, or `target(head)` to the caret when that's something
/// ([`deletion`]). `None` when read-only or nothing would change, unless a table kept what would have gone (then
/// the key is spent and nothing changes).
fn delete_by(state: &EditorState, target: impl Fn(usize) -> Option<usize>) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let mut event = Delete::Selection;
    let (mut changed, mut kept) = (false, false);
    let spec = state.change_by_range(|r| {
        let d = deletion(state, r, &target);
        kept |= d.kept;
        if d.edits.is_empty() {
            return RangeChange { edits: Vec::new(), range: if r.is_empty() { r } else { SelRange::cursor(d.caret) }, effects: Vec::new() };
        }
        changed = true;
        if !matches!(d.event, Delete::Selection) {
            event = d.event;
        }
        let assoc = if d.caret < r.head() { Assoc::After } else { Assoc::Before };
        RangeChange { edits: d.edits, range: SelRange::cursor(d.caret).with_assoc(Some(assoc)), effects: Vec::new() }
    });
    (changed || kept).then(|| spec.with_user_event(UserEvent::Delete(event)).scrolled())
}

/// ⌫'s target: the line break before the line's text (with the line's hidden prefix), or the cluster before the
/// caret, or for Arabic, Hebrew, Indic and Southeast Asian scripts only its last code point (AppKit). In source a
/// caret inside the prefix takes one character of it, and on the page one inside the line's marker shown as its
/// source does (W10); at the text's start the line break goes with the prefix as on the page, so the bytes are the
/// same in both modes (`typora-bugs.md` row 14).
fn char_before(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let line = doc.line_at(pos);
    let start = content_start(state, &line);
    let floor = marker_floor(state, &line);
    if pos <= floor || pos == start {
        return (line.number > first_line(state)).then(|| doc.line(line.number - 1).to);
    }
    let start = if pos > start { start } else { floor };
    let pos = pos.min(line.to);
    let text = line_text(doc, &line);
    let cluster_start = prev_grapheme(&text, pos - line.from);
    let cluster = &text[cluster_start..pos - line.from];
    let first = cluster.chars().next()?;
    if decomposes(first) {
        let last = cluster.chars().next_back()?;
        return Some(pos - last.len_utf8());
    }
    Some((line.from + cluster_start).max(start))
}

/// ⌦'s target: the next cluster (in a line's marker shown as its source too, W10), or the line break with the next
/// line's hidden prefix.
fn char_after(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let line = doc.line_at(pos);
    if pos >= line.to {
        if line.number + 1 >= doc.line_count() {
            return None;
        }
        return Some(content_start(state, &doc.line(line.number + 1)));
    }
    let text = line_text(doc, &line);
    let from = pos.max(marker_floor(state, &line));
    Some(line.from + next_grapheme(&text, from - line.from))
}

pub fn delete_char_backward(state: &EditorState) -> Option<TransactionSpec> {
    delete_by(state, |pos| char_before(state, pos))
}

pub fn delete_char_forward(state: &EditorState) -> Option<TransactionSpec> {
    // At the end of a table's last cell, nothing: it would pull what follows into the table (D17).
    if let Some(spec) = table::delete_at_table_end(state) {
        return Some(spec);
    }
    delete_by(state, |pos| char_after(state, pos))
}

/// ⌥⌫: back over separators and one word; at a line's text start, the line break.
pub fn delete_word_backward(state: &EditorState) -> Option<TransactionSpec> {
    delete_by(state, |pos| {
        let doc = state.doc();
        let line = doc.line_at(pos);
        let start = content_start(state, &line);
        if pos <= start {
            return char_before(state, pos);
        }
        let text = line_text(doc, &line);
        let at = pos.min(line.to) - line.from;
        Some((line.from + words::delete_word_start(state.config().words.as_ref(), &text, at)).max(start))
    })
}

/// ⌥⌦: over separators and one word; at a line's end, the line break.
pub fn delete_word_forward(state: &EditorState) -> Option<TransactionSpec> {
    delete_by(state, |pos| {
        let doc = state.doc();
        let line = doc.line_at(pos);
        if pos >= line.to {
            return char_after(state, pos);
        }
        let text = line_text(doc, &line);
        let from = pos.max(caret_floor(state, &line)) - line.from;
        Some(line.from + words::delete_word_end(state.config().words.as_ref(), &text, from))
    })
}

/// The pure part of ⌘⌫: to where the paragraph's text starts, or the line break when already there.
pub fn delete_to_paragraph_start(state: &EditorState) -> Option<TransactionSpec> {
    delete_by(state, |pos| {
        let start = paragraph_start(state, pos).unwrap_or(pos);
        if pos > start { Some(start) } else { char_before(state, pos) }
    })
}

/// ⌃⌫: one code point, always: the cluster before the caret is decomposed (NFD) and loses its last code point
/// (`é` → `e`, `한` → two jamo).
pub fn delete_backward_by_decomposing(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let doc = state.doc();
    let (mut changed, mut kept) = (false, false);
    let spec = state.change_by_range(|r| {
        let pos = r.head();
        let line = doc.line_at(pos);
        let start = content_start(state, &line);
        // On the page in a table: nothing at a cell's text start, between cells or in the delimiter row
        // ([`deletion`]).
        let cell = table::page_cell(state, pos);
        let at_edge = match &cell {
            Some(c) => c.as_ref().is_none_or(|c| pos <= c.start),
            None => !state.config().shows_source() && table::Table::at(state, pos).is_some(),
        };
        if !r.is_empty() || pos <= start || at_edge {
            let d = deletion(state, r, &|p| char_before(state, p));
            kept |= d.kept;
            if d.edits.is_empty() {
                return RangeChange { edits: Vec::new(), range: r, effects: Vec::new() };
            }
            changed = true;
            return RangeChange { edits: d.edits, range: SelRange::cursor(d.caret), effects: Vec::new() };
        }
        let text = line_text(doc, &line);
        let at = pos.min(line.to) - line.from;
        let floor = cell.flatten().map_or(0, |c| c.start - line.from);
        let from = prev_grapheme(&text, at).max(floor);
        let mut decomposed: Vec<char> = text[from..at].nfd().collect();
        decomposed.pop();
        let replacement: String = decomposed.into_iter().collect();
        changed = true;
        let new_end = line.from + from + replacement.len();
        RangeChange { edits: vec![Edit::replace(line.from + from..pos, replacement.as_str())], range: SelRange::cursor(new_end), effects: Vec::new() }
    });
    (changed || kept).then(|| spec.with_user_event(UserEvent::Delete(Delete::Backward)).scrolled())
}

// --- ⌃O, ⌥↩, ⌥⇥, ⌃' ⌃", ⌃T. ---

/// The line break to insert at `pos`: the current line's own, else the document's first, else `\n` (never mixing
/// endings into a CRLF file, I1).
pub fn line_break_at(doc: &Text, pos: usize) -> &'static str {
    let line = doc.line_at(pos);
    let ending = |l: &Line| match l.next - l.to {
        2 => Some("\r\n"),
        1 if doc.byte(l.to) == b'\r' => Some("\r"),
        1 => Some("\n"),
        _ => None,
    };
    ending(&line).or_else(|| ending(&doc.line(0))).unwrap_or("\n")
}

/// A line break in place of `r`, and where the caret goes, `before` or after it. On the page a range reaching
/// into a table keeps its pipes and delimiter row, and in a cell the break is written as a cell takes it, one
/// space ([`table::page_replace`]).
fn break_at(state: &EditorState, r: SelRange, before: bool) -> RangeChange {
    let brk = line_break_at(state.doc(), r.from());
    let (edits, start, end) = table::page_replace(state, r, brk).unwrap_or_else(|| (vec![Edit::replace(r.from()..r.to(), brk)], r.from(), r.from() + brk.len()));
    RangeChange { edits, range: SelRange::cursor(if before { start } else { end }), effects: Vec::new() }
}

/// ⌃O: a line break at each caret, which stays where it was.
pub fn split_line(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let spec = state.change_by_range(|r| break_at(state, r, true));
    Some(spec.with_user_event(UserEvent::Input(Input::Type)).scrolled())
}

/// ⌥↩ (`insertNewlineIgnoringFieldEditor:`): a bare line break at each range, the caret after it. Unlike ↩
/// ([`structure::enter`]) it continues no list or quote and splits no span: AppKit's plain newline.
pub fn insert_newline_ignoring_field_editor(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let spec = state.change_by_range(|r| break_at(state, r, false));
    Some(spec.with_user_event(UserEvent::Input(Input::Type)).scrolled())
}

/// Replaces each range with `text` as typed, bypassing auto-pair and every structure rule.
fn insert_literal(state: &EditorState, text: &str) -> Option<TransactionSpec> {
    (!state.config().read_only).then(|| state.replace_selection(text).with_user_event(UserEvent::Input(Input::Type)).scrolled())
}

/// ⌥⇥ (`insertTabIgnoringFieldEditor:`): a tab character, where ⇥ ([`structure::indent`]) would nest a list
/// item or move to the next table cell.
pub fn insert_tab_ignoring_field_editor(state: &EditorState) -> Option<TransactionSpec> {
    insert_literal(state, "\t")
}

/// ⌃' (`insertSingleQuoteIgnoringSubstitution:`): a plain `'`, never auto-paired ([`inline::type_text`]).
pub fn insert_single_quote_ignoring_substitution(state: &EditorState) -> Option<TransactionSpec> {
    insert_literal(state, "'")
}

/// ⌃" (`insertDoubleQuoteIgnoringSubstitution:`): a plain `"`, never auto-paired.
pub fn insert_double_quote_ignoring_substitution(state: &EditorState) -> Option<TransactionSpec> {
    insert_literal(state, "\"")
}

/// ⌃T: swaps the clusters on either side of each caret and moves past both; at a line's end, the two before it.
/// A line break counts as one unit. Nothing at the document's start, or with a non-empty range.
pub fn transpose(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().iter().any(|r| !r.is_empty()) {
        return None;
    }
    let doc = state.doc();
    let unit_before = |pos: usize| -> Option<Range<usize>> {
        let line = doc.line_at(pos);
        if pos == line.from {
            return (line.number > first_line(state)).then(|| doc.line(line.number - 1).to..pos);
        }
        let text = line_text(doc, &line);
        Some(line.from + prev_grapheme(&text, pos - line.from)..pos)
    };
    let unit_after = |pos: usize| -> Option<Range<usize>> {
        let line = doc.line_at(pos);
        if pos >= line.to {
            return (line.next > line.to).then_some(line.to..line.next);
        }
        let text = line_text(doc, &line);
        Some(pos..line.from + next_grapheme(&text, pos - line.from))
    };
    let mut swaps: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    // A swap keeps lengths, so no position moves: a caret with nothing to swap stays where it is.
    let mut carets = Vec::new();
    for &r in state.selection().ranges() {
        let pos = r.head();
        let line = doc.line_at(pos);
        // On the page a table cell's text is the line: its end swaps the two clusters before it, and nothing
        // crosses its edges (pipes and padding don't show, D17).
        let cell = table::page_cell(state, pos).map(|c| c.unwrap_or(pos..pos));
        let end = cell.as_ref().map_or(line.to, |c| c.end);
        let pair = if pos == end && pos > cell.as_ref().map_or(line.from, |c| c.start) {
            // At a line's end: the two clusters before the caret.
            unit_before(pos).and_then(|b| unit_before(b.start).map(|a| (a, b)))
        } else {
            unit_before(pos).zip(unit_after(pos))
        };
        let pair = pair.filter(|(a, b)| cell.as_ref().is_none_or(|c| c.start <= a.start && b.end <= c.end));
        match pair {
            Some((a, b)) if swaps.last().is_none_or(|(_, prev)| prev.end <= a.start) => {
                carets.push(SelRange::cursor(b.end));
                swaps.push((a, b));
            }
            _ => carets.push(r),
        }
    }
    if swaps.is_empty() {
        return None;
    }
    let edits: Vec<Edit> = swaps
        .iter()
        .map(|(a, b)| Edit::replace(a.start..b.end, format!("{}{}", doc.slice_to_string(b.clone()), doc.slice_to_string(a.clone()))))
        .collect();
    let selection = Selection::new(carets, state.selection().main_index());
    Some(TransactionSpec::edits(edits).with_selection(selection).with_user_event(UserEvent::Input(Input::Type)).scrolled())
}

// --- ⌃K, ⌃Y. ---

/// The kill buffer: what ⌃K removed, separate from the clipboard (AppKit leaves the pasteboard alone).
/// Successive kills at one place accumulate (Emacs, Zed).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KillRing {
    text: String,
    /// The document version and caret right after the last kill: a kill there appends.
    last: Option<(u64, usize)>,
}

impl KillRing {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// ⌃K: deletes from each caret to the end of its paragraph, or the line break when already there, or a
    /// non-empty range; stores what went. Returns the change and the ring's text after it.
    pub fn kill(&mut self, state: &EditorState) -> Option<TransactionSpec> {
        if state.config().read_only {
            return None;
        }
        let doc = state.doc();
        let mut removed = String::new();
        // To the paragraph's end, or its line break when already there.
        let target = |pos: usize| {
            let (_, last) = shown_paragraph(state, pos);
            if pos < last.to { last.to } else { last.next }
        };
        let target = |pos: usize| Some(target(pos));
        let spec = delete_by(state, target)?;
        for &r in state.selection().ranges() {
            for edit in deletion(state, r, &target).edits {
                removed.push_str(&doc.slice_to_string(edit.from..edit.to));
            }
        }
        let main = state.selection().main();
        let appends = state.selection().ranges().len() == 1 && main.is_empty() && self.last == Some((state.version(), main.head()));
        if appends {
            self.text.push_str(&removed);
        } else {
            self.text = removed;
        }
        let after = main.from().min(main.head());
        self.last = Some((state.version() + 1, after));
        Some(spec)
    }

    /// ⌃Y: inserts the ring's text at each range (replacing a selection); the caret goes after it.
    pub fn yank(&mut self, state: &EditorState) -> Option<TransactionSpec> {
        if state.config().read_only || self.text.is_empty() {
            return None;
        }
        self.last = None;
        Some(state.replace_selection(&self.text).with_user_event(UserEvent::Input(Input::Paste)).scrolled())
    }
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod writing_tests;
