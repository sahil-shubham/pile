//! Editing commands: pure functions from a state to the change they make (D14, D16). Each returns `None` when
//! it doesn't apply (read-only, nothing to do), so a key can fall through to the next binding.
//!
//! Positions are bytes; a line break is the whole of it (`\n`, `\r` or `\r\n`). Motion and deletion step over
//! extended grapheme clusters within a line, cross lines whole, and never leave the caret inside a line's
//! container prefix (quote markers, a bullet, the indentation inside a list item), which doesn't show (D10).
//! Rules and their sources: `research/editor-core/e2/commands.md`.

pub mod inline;
pub mod structure;
pub mod table;
pub mod words;

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_script::{Script, UnicodeScript};

use crate::change::{Assoc, Edit};
use crate::decoration::line_prefix;
use crate::selection::{SelRange, Selection};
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

/// Whether `line` is all hidden syntax the caret never stops on: a table's delimiter row, a setext underline.
fn hidden_line(state: &EditorState, line: &Line) -> bool {
    let Some((_, start, block)) = state.syntax().block_at(line.from) else { return false };
    line.to > line.from
        && block.spans().iter().any(|s| {
            matches!(s.kind, SpanKind::Marker(MarkerKind::TableDelimiter | MarkerKind::Heading))
                && start + s.range.start <= content_start(state, line)
                && start + s.range.end >= line.to
        })
}

/// One step from `pos`: the next or previous grapheme boundary in the line, or across the line break to where
/// the adjacent line's text starts or ends. `None` at the document's edges.
pub(crate) fn step(state: &EditorState, pos: usize, forward: bool) -> Option<usize> {
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let mut target = if forward {
        if pos >= line.to {
            let next = line.number + 1;
            if next >= doc.line_count() {
                return None;
            }
            line = doc.line(next);
            content_start(state, &line)
        } else {
            let from = content_start(state, &line).max(pos);
            let text = line_text(doc, &line);
            line.from + next_grapheme(&text, from - line.from)
        }
    } else {
        let start = content_start(state, &line);
        if pos <= start {
            if line.number == 0 {
                return (pos < start).then_some(start);
            }
            line = doc.line(line.number - 1);
            line.to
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
        let next = if forward { line.number + 1 } else { line.number.checked_sub(1)? };
        if next >= doc.line_count() {
            return None;
        }
        line = doc.line(next);
        target = if forward { content_start(state, &line) } else { line.to };
    }
    Some(target)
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

/// ⌥→'s target: the end of the next word, on this line or the lines after it (AppKit's skip-separators rule).
fn word_end_after(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let mut at = pos.max(content_start(state, &line));
    loop {
        let text = line_text(doc, &line);
        if let Some(end) = words::next_word_end(state.config().words.as_ref(), &text, at - line.from) {
            return Some(line.from + end);
        }
        if line.number + 1 >= doc.line_count() {
            return (pos < doc.len()).then_some(doc.len());
        }
        line = doc.line(line.number + 1);
        at = content_start(state, &line);
    }
}

/// ⌥←'s target: the start of the previous word.
fn word_start_before(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let mut line = doc.line_at(pos);
    let mut at = pos.min(line.to);
    loop {
        let text = line_text(doc, &line);
        let start = content_start(state, &line);
        // Only words in the line's text count: a task's hidden `[x]` is not one.
        if let Some(s) = words::prev_word_start(state.config().words.as_ref(), &text, at - line.from).filter(|&s| line.from + s >= start) {
            return Some(line.from + s);
        }
        if line.number == 0 {
            return (pos > start).then_some(start);
        }
        line = doc.line(line.number - 1);
        at = line.to;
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

/// ⌃A: where the paragraph's (hard line's) text starts.
fn paragraph_start(state: &EditorState, pos: usize) -> Option<usize> {
    Some(content_start(state, &state.doc().line_at(pos)))
}

/// ⌃E: the end of the hard line, before its break.
fn paragraph_end(state: &EditorState, pos: usize) -> Option<usize> {
    Some(state.doc().line_at(pos).to)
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

fn doc_start(state: &EditorState) -> usize {
    content_start(state, &state.doc().line(0))
}

pub fn move_to_document_start(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |_| caret(doc_start(state), false)).map(|spec| single(state, spec))
}

pub fn move_to_document_end(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |_| caret(state.doc().len(), true)).map(|spec| single(state, spec))
}

pub fn select_to_document_start(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |_| Some(doc_start(state)))
}

pub fn select_to_document_end(state: &EditorState) -> Option<TransactionSpec> {
    extend_by(state, |_| Some(state.doc().len()))
}

pub fn select_all(state: &EditorState) -> Option<TransactionSpec> {
    select(state, |_| SelRange::range(0, state.doc().len())).map(|spec| single(state, spec))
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
    let start = content_start(state, &line);
    if line.to == start {
        return SelRange::cursor(start);
    }
    let forward = pos <= start || (pos < line.to && assoc == Assoc::After);
    let text = line_text(doc, &line);
    let segment = words::segment_at(state.config().words.as_ref(), &text, pos.max(start) - line.from, forward);
    SelRange::range((line.from + segment.start).max(start), line.from + segment.end)
}

/// The hard line at `pos` with its break (triple-click), from where its text starts.
pub fn line_at(state: &EditorState, pos: usize) -> SelRange {
    let line = state.doc().line_at(pos);
    SelRange::range(content_start(state, &line), line.next)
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
        SelRange::range(content_start(state, &first), last.next)
    })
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

/// Deletes per range: a non-empty range's text, or `target(head)` to the caret when that's something. `None` when
/// read-only or nothing would change.
fn delete_by(state: &EditorState, target: impl Fn(usize) -> Option<usize>) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let mut event = Delete::Selection;
    let mut changed = false;
    let doc = state.doc();
    let spec = state.change_by_range(|r| {
        // A caret inside a CRLF deletes from the break's start: the break is one unit.
        let r = if r.is_empty() { SelRange::cursor(r.head().min(doc.line_at(r.head()).to)) } else { r };
        let (from, to) = if r.is_empty() {
            match target(r.head()) {
                Some(t) if t != r.head() => {
                    event = if t < r.head() { Delete::Backward } else { Delete::Forward };
                    (t.min(r.head()), t.max(r.head()))
                }
                _ => (r.head(), r.head()),
            }
        } else {
            (r.from(), r.to())
        };
        changed |= from < to;
        let assoc = if from < r.head() { Assoc::After } else { Assoc::Before };
        RangeChange { edits: vec![Edit::delete(from..to)], range: SelRange::cursor(from).with_assoc(Some(assoc)), effects: Vec::new() }
    });
    changed.then(|| spec.with_user_event(UserEvent::Delete(event)).scrolled())
}

/// ⌫'s target: the line break before the line's text (with the line's hidden prefix), or the cluster before the
/// caret, or for Arabic, Hebrew, Indic and Southeast Asian scripts only its last code point (AppKit).
fn char_before(state: &EditorState, pos: usize) -> Option<usize> {
    let doc = state.doc();
    let line = doc.line_at(pos);
    let start = content_start(state, &line);
    if pos <= start {
        return (line.number > 0).then(|| doc.line(line.number - 1).to);
    }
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

/// ⌦'s target: the next cluster, or the line break with the next line's hidden prefix.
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
    let from = pos.max(content_start(state, &line));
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
        let from = pos.max(content_start(state, &line)) - line.from;
        Some(line.from + words::delete_word_end(state.config().words.as_ref(), &text, from))
    })
}

/// The pure part of ⌘⌫: to where the paragraph's text starts, or the line break when already there.
pub fn delete_to_paragraph_start(state: &EditorState) -> Option<TransactionSpec> {
    delete_by(state, |pos| {
        let line = state.doc().line_at(pos);
        let start = content_start(state, &line);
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
    let mut changed = false;
    let spec = state.change_by_range(|r| {
        if !r.is_empty() {
            changed = true;
            return RangeChange { edits: vec![Edit::delete(r.from()..r.to())], range: SelRange::cursor(r.from()), effects: Vec::new() };
        }
        let pos = r.head();
        let line = doc.line_at(pos);
        let start = content_start(state, &line);
        if pos <= start {
            return match char_before(state, pos) {
                Some(t) => {
                    changed = true;
                    RangeChange { edits: vec![Edit::delete(t..pos)], range: SelRange::cursor(t), effects: Vec::new() }
                }
                None => RangeChange { edits: Vec::new(), range: r, effects: Vec::new() },
            };
        }
        let text = line_text(doc, &line);
        let at = pos.min(line.to) - line.from;
        let from = prev_grapheme(&text, at);
        let mut decomposed: Vec<char> = text[from..at].nfd().collect();
        decomposed.pop();
        let replacement: String = decomposed.into_iter().collect();
        changed = true;
        let new_end = line.from + from + replacement.len();
        RangeChange { edits: vec![Edit::replace(line.from + from..pos, replacement.as_str())], range: SelRange::cursor(new_end), effects: Vec::new() }
    });
    changed.then(|| spec.with_user_event(UserEvent::Delete(Delete::Backward)).scrolled())
}

// --- ⌃O, ⌃T. ---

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

/// ⌃O: a line break at each caret, which stays where it was.
pub fn split_line(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let spec = state.change_by_range(|r| {
        let brk = line_break_at(state.doc(), r.from());
        RangeChange { edits: vec![Edit::replace(r.from()..r.to(), brk)], range: SelRange::cursor(r.from()), effects: Vec::new() }
    });
    Some(spec.with_user_event(UserEvent::Input(Input::Type)).scrolled())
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
            return (line.number > 0).then(|| doc.line(line.number - 1).to..pos);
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
        let pair = if pos == line.to && pos > line.from {
            // At a line's end: the two clusters before the caret.
            unit_before(pos).and_then(|b| unit_before(b.start).map(|a| (a, b)))
        } else {
            unit_before(pos).zip(unit_after(pos))
        };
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
        let spec = delete_by(state, |pos| {
            let line = doc.line_at(pos);
            Some(if pos < line.to { line.to } else { line.next })
        })?;
        for r in state.selection().ranges() {
            let range = if r.is_empty() {
                let line = doc.line_at(r.head());
                r.head()..if r.head() < line.to { line.to } else { line.next }
            } else {
                r.from()..r.to()
            };
            removed.push_str(&doc.slice_to_string(range));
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
mod tests;
