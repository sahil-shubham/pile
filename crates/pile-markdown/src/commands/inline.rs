//! Inline commands (D16): auto-pair, formatting toggles, highlight in a colour, headings, links and pasting a
//! URL, as Typora does them (`research/editor-core/e2/structure.md` §5-7) and as D16 specifies pasting.
//! Wrapping and unwrapping are insertions and deletions of markers only, so the text between keeps its bytes (I1).

use std::borrow::Cow;
use std::ops::Range;

use crate::change::{Assoc, ChangeSet, Edit};
use crate::colour::Colour;
use crate::commands::{content_start, line_break_at, line_text, structure, words};
use crate::selection::Selection;
use crate::state::EditorState;
use crate::text::Line;
use crate::syntax::{MarkerKind, NodeKind, SpanKind};
use crate::transaction::{HistoryPolicy, Input, Isolate, TransactionSpec, UserEvent};

/// Which pairs typing completes (Typora's defaults: brackets and quotes on, Markdown symbols off).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPair {
    pub brackets_and_quotes: bool,
}

impl Default for AutoPair {
    fn default() -> Self {
        AutoPair { brackets_and_quotes: true }
    }
}

fn closer(open: char) -> Option<char> {
    match open {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' => Some('"'),
        '\'' => Some('\''),
        _ => None,
    }
}

fn isolated(spec: TransactionSpec, event: UserEvent) -> TransactionSpec {
    spec.with_user_event(event).with_history(HistoryPolicy::Isolate(Isolate::Full)).scrolled()
}

/// Typing `text` with pairing (`structure.md` §5): an opener wraps a selection in one leaf (P6), or pairs when
/// what follows allows (P1, P3); a closer steps over the same character after the caret (P4). `None` when no
/// pairing rule applies: the host then inserts `text` as typed.
pub fn type_text(state: &EditorState, text: &str, pairing: AutoPair) -> Option<TransactionSpec> {
    if state.config().read_only || !pairing.brackets_and_quotes || state.selection().ranges().len() != 1 {
        return None;
    }
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return None };
    let doc = state.doc();
    let range = state.selection().main();
    let before = doc.char_before(range.from());
    let after = (range.to() < doc.len()).then(|| doc.char_at(range.to()));
    // Step over a closer that's already there.
    if range.is_empty() && matches!(c, ')' | ']' | '}' | '"' | '\'') && after == Some(c) {
        let pos = range.head() + c.len_utf8();
        return Some(TransactionSpec::select(Selection::cursor(pos)).with_user_event(UserEvent::Input(Input::Type)));
    }
    let close = closer(c)?;
    if !range.is_empty() {
        let selected = doc.slice_to_string(range.from()..range.to());
        if selected.contains(['\n', '\r']) {
            return None;
        }
        let open = c.to_string();
        let shut = close.to_string();
        let spec = TransactionSpec::edits([Edit::insert(range.from(), open.as_str()), Edit::insert(range.to(), shut.as_str())])
            .with_selection(Selection::range(range.from() + open.len(), range.to() + open.len()));
        return Some(isolated(spec, UserEvent::Input(Input::Type)));
    }
    let pairs = match c {
        '"' | '\'' => {
            let after_ok = after.is_none_or(|a| a.is_whitespace() || ")]}>.,;:!?".contains(a));
            let before_ok = before.is_none_or(|b| !(b.is_alphanumeric() || ".?,!:~)]\\".contains(b)));
            before_ok && after_ok
        }
        _ => after.is_none_or(|a| a.is_whitespace() || ")]}>\"'`$".contains(a)),
    };
    if !pairs {
        return None;
    }
    let pos = range.head();
    let insert = format!("{c}{close}");
    let spec = TransactionSpec::edits([Edit::insert(pos, insert.as_str())]).with_selection(Selection::cursor(pos + c.len_utf8()));
    Some(isolated(spec, UserEvent::Input(Input::Type)))
}

/// ⌫ between an opener and its partner deletes both (P5). `None` otherwise.
pub fn backspace_pair(state: &EditorState, pairing: AutoPair) -> Option<TransactionSpec> {
    if state.config().read_only || !pairing.brackets_and_quotes || state.selection().ranges().len() != 1 {
        return None;
    }
    let range = state.selection().main();
    if !range.is_empty() {
        return None;
    }
    let doc = state.doc();
    let pos = range.head();
    let open = doc.char_before(pos)?;
    let close = closer(open)?;
    if pos >= doc.len() || doc.char_at(pos) != close {
        return None;
    }
    let from = pos - open.len_utf8();
    // Syntax isn't a pair someone typed: `[](url)`'s brackets are a link's (P5).
    if in_marker(state, from) || in_marker(state, pos) {
        return None;
    }
    let spec = TransactionSpec::edits([Edit::delete(from..pos + close.len_utf8())]).with_selection(Selection::cursor(from));
    Some(isolated(spec, UserEvent::Delete(crate::transaction::Delete::Backward)))
}

/// Whether the character at `at` is part of a syntax marker.
fn in_marker(state: &EditorState, at: usize) -> bool {
    state.syntax().block_at(at).is_some_and(|(_, start, block)| {
        block.spans().iter().any(|s| matches!(s.kind, SpanKind::Marker(_)) && start + s.range.start <= at && at < start + s.range.end)
    })
}

// --- Formatting toggles. ---

/// An inline format ⌘B, ⌘I and their kin toggle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Strong,
    Emphasis,
    Strike,
    Code,
}

impl Format {
    fn kind(self) -> SpanKind {
        match self {
            Format::Strong => SpanKind::Strong,
            Format::Emphasis => SpanKind::Emphasis,
            Format::Strike => SpanKind::Strike,
            Format::Code => SpanKind::Code,
        }
    }

    fn marker(self) -> &'static str {
        match self {
            Format::Strong => "**",
            Format::Emphasis => "*",
            Format::Strike => "~~",
            Format::Code => "`",
        }
    }
}

/// A span in document positions, with its opening and closing markers.
#[derive(Clone, Debug)]
struct Found {
    range: Range<usize>,
    open: Range<usize>,
    close: Range<usize>,
}

/// The spans of `kind` touching `from..to`, with their markers.
fn spans_of(state: &EditorState, kind: impl Fn(SpanKind) -> bool, from: usize, to: usize) -> Vec<(SpanKind, Found)> {
    let syntax = state.syntax();
    let mut out = Vec::new();
    let Some((first, _, _)) = syntax.block_at(from) else { return out };
    let mut index = first;
    while let Some((start, block)) = syntax.block(index) {
        if start > to {
            break;
        }
        for span in block.spans().iter().filter(|s| kind(s.kind)) {
            let range = start + span.range.start..start + span.range.end;
            if range.end < from || range.start > to {
                continue;
            }
            let markers: Vec<Range<usize>> = block
                .spans()
                .iter()
                .filter(|m| matches!(m.kind, SpanKind::Marker(_)) && m.range.start >= span.range.start && m.range.end <= span.range.end)
                .map(|m| start + m.range.start..start + m.range.end)
                .collect();
            let (Some(open), Some(close)) = (markers.first().cloned(), markers.last().cloned()) else { continue };
            if open.start == range.start && close.end == range.end && open.end <= close.start {
                out.push((span.kind, Found { range, open, close }));
            }
        }
        index += 1;
    }
    out
}

fn formatted(spec: TransactionSpec) -> TransactionSpec {
    isolated(spec, UserEvent::Structure("format"))
}

/// Toggles `format` over the selection (`structure.md` §6): inside a span of it, the span's markers go; spans
/// of it the selection overlaps are merged into one over the whole; otherwise the selection is wrapped (edge
/// whitespace left out, per line for several lines); a caret in a word wraps the word, elsewhere it gets an
/// empty pair to type into.
pub fn toggle(state: &EditorState, format: Format) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    let doc = state.doc();
    let sel = state.selection().main();
    let (from, to) = (sel.from(), sel.to());
    let marker = format.marker();
    let found = spans_of(state, |k| k == format.kind(), from, to);
    // Inside one span: unwrap it.
    if let Some((_, span)) = found.iter().find(|(_, s)| s.range.start <= from && to <= s.range.end && (s.open.end <= from || from == to) && (to <= s.close.start || from == to)) {
        let edits = vec![Edit::delete(span.open.clone()), Edit::delete(span.close.clone())];
        let changes = ChangeSet::of(edits.clone(), doc.len());
        let selection = state.selection().map(changes.desc(), Assoc::Before);
        return Some(formatted(TransactionSpec::edits(edits).with_selection(selection)));
    }
    if from == to {
        // An empty pair from the last ⌘B, nothing typed into it yet: it goes.
        let m = marker.len();
        if from >= m
            && from + m <= doc.len()
            && doc.is_char_boundary(from - m)
            && doc.is_char_boundary(from + m)
            && doc.slice_to_string(from - m..from) == marker
            && doc.slice_to_string(from..from + m) == marker
        {
            let spec = TransactionSpec::edits([Edit::delete(from - m..from + m)]).with_selection(Selection::cursor(from - m));
            return Some(formatted(spec));
        }
        let line = doc.line_at(from);
        let text = line_text(doc, &line);
        let at = from - line.from;
        let word = words::segment_at(state.config().words.as_ref(), &text, at, true);
        let in_word = word.start < at && at < word.end && words::is_word(&text[word.clone()]);
        if in_word {
            let (a, b) = (line.from + word.start, line.from + word.end);
            let edits = vec![Edit::insert(a, marker), Edit::insert(b, marker)];
            return Some(formatted(TransactionSpec::edits(edits).with_selection(Selection::cursor(from + marker.len()))));
        }
        let insert = format!("{marker}{marker}");
        let spec = TransactionSpec::edits([Edit::insert(from, insert.as_str())]).with_selection(Selection::cursor(from + marker.len()));
        return Some(formatted(spec));
    }
    // Overlapping spans are absorbed: their markers go, and the whole is wrapped once.
    let mut edits: Vec<Edit> = Vec::new();
    let mut lo = from;
    let mut hi = to;
    for (_, span) in &found {
        if span.range.end <= from || span.range.start >= to {
            continue;
        }
        edits.push(Edit::delete(span.open.clone()));
        edits.push(Edit::delete(span.close.clone()));
        lo = lo.min(span.range.start);
        hi = hi.max(span.range.end);
    }
    // Per line, after its prefix, without edge whitespace.
    let mut wraps: Vec<(usize, usize)> = Vec::new();
    let first = doc.line_at(lo).number;
    let last = doc.line_at(hi).number;
    for n in first..=last {
        let line = doc.line(n);
        let a = lo.max(content_start(state, &line));
        let b = hi.min(line.to);
        if a >= b {
            continue;
        }
        let piece = doc.slice_to_string(a..b);
        let lead = piece.len() - piece.trim_start().len();
        let trail = piece.len() - piece.trim_end().len();
        if lead + trail >= piece.len() {
            continue;
        }
        wraps.push((a + lead, b - trail));
    }
    if wraps.is_empty() {
        return None;
    }
    for &(a, b) in &wraps {
        let (open, close) = match format {
            Format::Code => code_fence(&doc.slice_to_string(a..b)),
            _ => (marker.to_string(), marker.to_string()),
        };
        edits.push(Edit::insert(a, open.as_str()));
        edits.push(Edit::insert(b, close.as_str()));
    }
    let changes = ChangeSet::of(edits.clone(), doc.len());
    let (first_a, _) = wraps[0];
    let (_, last_b) = wraps[wraps.len() - 1];
    let new_from = changes.desc().map_pos(first_a, Assoc::After);
    let new_to = changes.desc().map_pos(last_b, Assoc::Before);
    Some(formatted(TransactionSpec { changes: crate::transaction::Changes::Set(changes), ..TransactionSpec::default() }.with_selection(Selection::range(new_from, new_to))))
}

/// The markers of a code span around `text`: a backtick run longer than any inside it, and a space inside when
/// the text starts or ends with a backtick (CommonMark 6.1).
fn code_fence(text: &str) -> (String, String) {
    let longest = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
    (format!("{fence}{pad}"), format!("{pad}{fence}"))
}

// --- Highlight in a colour. ---

/// The syntax that highlights in `colour`: `==` for yellow (what Obsidian, Typora and Bear write), Highlightr's
/// `<mark>` otherwise.
fn highlight_markers(colour: Colour) -> (String, String) {
    if colour == Colour::Yellow {
        ("==".into(), "==".into())
    } else {
        (format!("<mark style=\"background: #{:06X}A6;\">", colour.rgb()), "</mark>".into())
    }
}

/// Highlights the selection in `colour`, or removes highlighting with `None` (pile's `highlight::apply`, as
/// insertions and deletions of markers). Highlights the selection touches are absorbed; a caret acts on the
/// highlight it's in. Each line is wrapped after its prefix, leaving blank lines alone. `None` when there's
/// nothing to do.
pub fn highlight(state: &EditorState, colour: Option<Colour>) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    let doc = state.doc();
    let sel = state.selection().main();
    let (from, to) = (sel.from(), sel.to());
    let found = spans_of(state, |k| matches!(k, SpanKind::Highlight(_)), from, to);
    let touched: Vec<&(SpanKind, Found)> = found
        .iter()
        .filter(|(_, s)| if from == to { s.range.start < from && from <= s.close.start || s.close.start == from } else { s.range.start < to && from < s.range.end })
        .collect();
    if from == to && touched.is_empty() {
        return None;
    }
    // Already exactly this.
    if let (Some(colour), [(SpanKind::Highlight(have), span)]) = (colour, touched.as_slice())
        && *have == colour
        && (from == to || (span.open.end <= from && to <= span.close.start) || (span.range.start == from && span.range.end == to))
    {
        return None;
    }
    let lo = touched.iter().map(|(_, s)| s.range.start).chain([from]).min()?;
    let hi = touched.iter().map(|(_, s)| s.range.end).chain([to]).max()?;
    let mut edits: Vec<Edit> = touched.iter().flat_map(|(_, s)| [Edit::delete(s.open.clone()), Edit::delete(s.close.clone())]).collect();
    if let Some(colour) = colour {
        let (open, close) = highlight_markers(colour);
        for n in doc.line_at(lo).number..=doc.line_at(hi).number {
            let line = doc.line(n);
            let a = lo.max(content_start(state, &line));
            let b = hi.min(line.to);
            // Whole highlights come off before the line is looked at: its text is what's between markers.
            let piece = doc.slice_to_string(a.min(b)..b);
            if piece.trim().is_empty() {
                continue;
            }
            let lead = piece.len() - piece.trim_start().len();
            let trail = piece.len() - piece.trim_end().len();
            edits.push(Edit::insert(a + lead, open.as_str()));
            edits.push(Edit::insert(b - trail, close.as_str()));
        }
    }
    if edits.is_empty() {
        return None;
    }
    let changes = ChangeSet::of(edits, doc.len());
    let new_from = changes.desc().map_pos(lo, Assoc::Before);
    let new_to = changes.desc().map_pos(hi, Assoc::After);
    let spec = TransactionSpec { changes: crate::transaction::Changes::Set(changes), ..TransactionSpec::default() };
    Some(formatted(spec.with_selection(Selection::range(new_from, new_to))))
}

// --- Headings. ---

/// ⌘1–⌘6 and ⌘0: the line becomes a heading of `level` (0 for a paragraph); the same level again makes it a
/// paragraph. The marker goes after the line's container prefix.
pub fn set_heading(state: &EditorState, level: u8) -> Option<TransactionSpec> {
    if state.config().read_only || level > 6 {
        return None;
    }
    let doc = state.doc();
    let pos = state.selection().main().head();
    if let Some(setext) = setext_heading(state, pos) {
        return set_setext_heading(state, &setext, level);
    }
    let line = doc.line_at(pos);
    let (current, marker) = heading_marker(state, pos);
    let start = content_start(state, &line);
    let marker = marker.unwrap_or(start..start);
    let new_level = if current == level { 0 } else { level };
    let text = if new_level == 0 { String::new() } else { format!("{} ", "#".repeat(new_level as usize)) };
    let edits = vec![Edit::replace(marker.clone(), text.as_str())];
    let changes = ChangeSet::of(edits.clone(), doc.len());
    let selection = state.selection().map(changes.desc(), Assoc::After);
    Some(formatted(TransactionSpec::edits(edits).with_selection(selection)))
}

/// A setext heading: its level, its first text line, its last text line and its underline.
struct Setext {
    level: u8,
    first: Line,
    last: Line,
    underline: Line,
}

fn setext_heading(state: &EditorState, pos: usize) -> Option<Setext> {
    let (_, start, block) = state.syntax().block_at(pos)?;
    let doc = state.doc();
    let at = pos - start;
    let (level, range) = block.nodes().iter().find_map(|n| match n.kind {
        NodeKind::Heading { level, setext: true } if n.range.start <= at && at <= n.range.end => Some((level, n.range.clone())),
        _ => None,
    })?;
    let first = doc.line_at(start + range.start);
    let mut underline = doc.line_at(start + range.end);
    if underline.from == start + range.end && underline.number > first.number {
        underline = doc.line(underline.number - 1);
    }
    let run = line_text(doc, &underline);
    let run = run.trim_start_matches(['>', ' ', '\t']).trim_end();
    let ch = if level == 1 { '=' } else { '-' };
    if underline.number <= first.number || run.is_empty() || !run.chars().all(|c| c == ch) {
        return None;
    }
    Some(Setext { level, first, last: doc.line(underline.number - 1), underline })
}

/// [`set_heading`] on a setext heading: levels 1 and 2 swap the underline's character; any other level takes the
/// underline away (an ATX level needs the heading on one line).
fn set_setext_heading(state: &EditorState, h: &Setext, level: u8) -> Option<TransactionSpec> {
    let doc = state.doc();
    let new_level = if h.level == level { 0 } else { level };
    // The underline's run, after any quote prefix (`setext_heading` checked it is one character repeated).
    let text = line_text(doc, &h.underline);
    let (Some(first), Some(last)) = (text.find(['=', '-']), text.rfind(['=', '-'])) else { return None };
    let run = h.underline.from + first..h.underline.from + last + 1;
    let mut edits = Vec::new();
    if new_level == 1 || new_level == 2 {
        let ch = if new_level == 1 { "=" } else { "-" };
        edits.push(Edit::replace(run.clone(), ch.repeat(run.len()).as_str()));
    } else {
        if new_level > 0 && h.first.number != h.last.number {
            return None;
        }
        // The underline line goes with its break when a blank line or the end follows; otherwise only its run, so
        // the line after doesn't join the paragraph.
        let next_blank = h.underline.number + 1 >= doc.line_count() || {
            let next = doc.line(h.underline.number + 1);
            crate::syntax::is_blank_line(&line_text(doc, &next))
        };
        edits.push(Edit::delete(if next_blank { h.last.to..h.underline.to } else { run }));
        if new_level > 0 {
            let at = content_start(state, &h.first);
            edits.push(Edit::insert(at, format!("{} ", "#".repeat(new_level as usize)).as_str()));
        }
    }
    let changes = ChangeSet::of(edits.clone(), doc.len());
    let selection = state.selection().map(changes.desc(), Assoc::After);
    Some(formatted(TransactionSpec::edits(edits).with_selection(selection)))
}

/// ⌘= makes the line's heading one level bigger (`###` → `##`; a paragraph becomes `######`; `#` stays), ⌘- one
/// smaller (`######` becomes a paragraph; a paragraph stays). Unobserved in Typora (`structure.md` §6).
pub fn change_heading_level(state: &EditorState, bigger: bool) -> Option<TransactionSpec> {
    let pos = state.selection().main().head();
    let current = setext_heading(state, pos).map_or_else(|| heading_marker(state, pos).0, |h| h.level);
    let next = match (current, bigger) {
        (0, true) => 6,
        (0, false) => return None,
        (1, true) => return None,
        (level, true) => level - 1,
        (6, false) => 0,
        (level, false) => level + 1,
    };
    set_heading(state, next)
}

/// The ATX heading level of the line at `pos` (0 if none) and its opening marker with the space after it.
fn heading_marker(state: &EditorState, pos: usize) -> (u8, Option<Range<usize>>) {
    let Some((_, start, block)) = state.syntax().block_at(pos) else { return (0, None) };
    let at = pos - start;
    let line = state.doc().line_at(pos);
    let heading = block.nodes().iter().find_map(|n| match n.kind {
        NodeKind::Heading { level, setext: false } if n.range.start <= at && at <= n.range.end => Some(level),
        _ => None,
    });
    let marker = block
        .spans()
        .iter()
        .find(|s| s.kind == SpanKind::Marker(MarkerKind::Heading) && start + s.range.start >= line.from && start + s.range.end <= line.to && start + s.range.start <= content_start(state, &line))
        .map(|s| start + s.range.start..start + s.range.end);
    (heading.unwrap_or(0), marker)
}

// --- Links and pasting a URL. ---

/// Whether `text` is one URL, as pasting turns into a link: `http`, `https` or `mailto`, no whitespace.
pub fn is_url(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty()
        && !t.contains(char::is_whitespace)
        && (t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).is_some_and(|rest| !rest.is_empty())
            || t.strip_prefix("mailto:").is_some_and(|rest| rest.contains('@')))
}

/// A link destination: as is, or in angle brackets when it has unbalanced parentheses (CommonMark).
fn destination(url: &str) -> String {
    let opens = url.matches('(').count();
    let closes = url.matches(')').count();
    if opens != closes || url.contains(['<', '>']) { format!("<{url}>") } else { url.to_string() }
}

/// ⌘K: the selection becomes `[selection](url)` with `url` from the clipboard when it holds one, else `[selection]()`
/// with the caret between the parentheses; with nothing selected, `[]()` with the caret between the brackets.
pub fn link(state: &EditorState, clipboard: Option<&str>) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    let sel = state.selection().main();
    let url = clipboard.map(str::trim).filter(|c| is_url(c) || (c.len() < 256 && !c.contains(char::is_whitespace) && c.contains('/')));
    if sel.is_empty() {
        let insert = format!("[]({})", url.map(destination).unwrap_or_default());
        let spec = TransactionSpec::edits([Edit::insert(sel.head(), insert.as_str())]).with_selection(Selection::cursor(sel.head() + 1));
        return Some(formatted(spec));
    }
    let tail = format!("]({})", url.map(destination).unwrap_or_default());
    let edits = vec![Edit::insert(sel.from(), "["), Edit::insert(sel.to(), tail.as_str())];
    let caret = if url.is_some() { sel.to() + 1 + tail.len() } else { sel.to() + 1 + 2 };
    Some(formatted(TransactionSpec::edits(edits).with_selection(Selection::cursor(caret))))
}

// --- Pasting and dropping text. ---

/// Whether pasting removes `c`: C0 controls except tab and the line breaks, DEL and C1 (Typora row 102).
/// Zero-width joiners and non-joiners, word joiners, bidi controls and NBSP are text and stay.
pub fn is_stripped(c: char) -> bool {
    matches!(c, '\0'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// Pasted or dropped `text` as it goes into the document (row 102, `e5/fold-source.md` §3.1): every line break
/// (CRLF, CR, LF, U+2028, U+2029) becomes `line_break`, the document's own (`line_break_at`), so a CRLF file
/// stays CRLF; [`is_stripped`] characters go, and so does a byte-order mark at the very start. One scan;
/// borrowed when nothing changes.
pub fn clean_paste<'a>(text: &'a str, line_break: &str) -> Cow<'a, str> {
    let mut out: Option<String> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        // What `c` (with the `\n` of a CRLF) becomes; `None` keeps it as it is.
        let (len, becomes) = match c {
            '\r' if chars.next_if(|&(_, next)| next == '\n').is_some() => (2, (line_break != "\r\n").then_some(line_break)),
            '\r' => (1, (line_break != "\r").then_some(line_break)),
            '\n' => (1, (line_break != "\n").then_some(line_break)),
            '\u{2028}' | '\u{2029}' => (c.len_utf8(), Some(line_break)),
            '\u{feff}' if at == 0 => (c.len_utf8(), Some("")),
            c if is_stripped(c) => (c.len_utf8(), Some("")),
            c => (c.len_utf8(), None),
        };
        match (becomes, &mut out) {
            (Some(becomes), out) => out.get_or_insert_with(|| String::with_capacity(text.len()) + &text[..at]).push_str(becomes),
            (None, Some(out)) => out.push_str(&text[at..at + len]),
            (None, None) => {}
        }
    }
    out.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Pasting `text` (D16, rows 56 and 102), ⌘V or ⇧⌘V (`plain`), as one undo step: cleaned first
/// ([`clean_paste`]), then into a table cell as the cell takes it; one URL over a selection as a link unless
/// `plain`; several lines in a list item or quote continuing it, pasted items as the caret's item's siblings
/// (`structure::paste_lines`); otherwise as it is. `None` when read-only or when nothing is left to paste.
pub fn paste(state: &EditorState, text: &str, plain: bool) -> Option<TransactionSpec> {
    put_text(state, text, plain, Input::Paste)
}

/// Dropping `text` at the selection (the host puts the caret where it was dropped): as pasting it plainly.
pub fn drop_text(state: &EditorState, text: &str) -> Option<TransactionSpec> {
    put_text(state, text, true, Input::Drop)
}

fn put_text(state: &EditorState, text: &str, plain: bool, input: Input) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let text = clean_paste(text, line_break_at(state.doc(), state.selection().main().from()));
    if text.is_empty() {
        return None;
    }
    // In source mode a cell takes the text as written, as typing there does. On the page a selection reaching into
    // a table takes the text through the table's replacement (`EditorState::replace_selection`), never as a link
    // or as lines.
    let into_table = !state.config().shows_source() && state.selection().ranges().iter().any(|&r| super::table::page_replace(state, r, "").is_some());
    let spec = (!state.config().shows_source())
        .then(|| super::table::type_in_cell(state, &text))
        .flatten()
        .or_else(|| into_table.then(|| state.replace_selection(&text)))
        .or_else(|| (!plain && state.config().link_pasted_urls).then(|| paste_url(state, &text)).flatten())
        .or_else(|| structure::paste_lines(state, &text))
        .unwrap_or_else(|| state.replace_selection(&text));
    Some(isolated(spec, UserEvent::Input(input)))
}

/// One URL over a selection becomes `[selection](url)` (two insertions); with nothing selected, `[url](url)`.
/// Not when the selection is itself a URL, spans a line, has brackets, crosses a span's edge or sits in code,
/// a link, an image, inline HTML, a table or frontmatter, or when `text` isn't one URL.
fn paste_url(state: &EditorState, text: &str) -> Option<TransactionSpec> {
    if state.selection().ranges().len() != 1 || !is_url(text) {
        return None;
    }
    let url = text.trim();
    let doc = state.doc();
    let sel = state.selection().main();
    let (from, to) = (sel.from(), sel.to());
    let selected = doc.slice_to_string(from..to);
    if is_url(&selected) || selected.contains(['\n', '\r', '[', ']']) {
        return None;
    }
    // Not where a link can't be written.
    let syntax = state.syntax();
    let (_, start, block) = syntax.block_at(from)?;
    let quiet = |pos: usize| {
        block.spans().iter().any(|s| {
            matches!(
                s.kind,
                SpanKind::Code
                    | SpanKind::Link
                    | SpanKind::Image
                    | SpanKind::Autolink
                    | SpanKind::HtmlInline
                    | SpanKind::BreakTag
                    | SpanKind::Marker(MarkerKind::Tag)
                    | SpanKind::RefDef
            )
                && start + s.range.start < pos.max(from + 1)
                && pos <= start + s.range.end
                && !(start + s.range.start == pos || start + s.range.end == pos)
        }) || block.nodes().iter().any(|n| {
            matches!(n.kind, NodeKind::Code { .. } | NodeKind::Table | NodeKind::Frontmatter | NodeKind::Html) && start + n.range.start <= pos && pos <= start + n.range.end
        })
    };
    if quiet(from) || quiet(to) {
        return None;
    }
    // A selection that starts or ends inside a span's markup but not both in it.
    let crosses = block.spans().iter().any(|s| {
        let r = start + s.range.start..start + s.range.end;
        !matches!(s.kind, SpanKind::Marker(_)) && (r.contains(&from) != (r.contains(&to) || r.end == to)) && r.start != from && r.end != to
    });
    if crosses {
        return None;
    }
    let dest = destination(url);
    let spec = if from == to {
        let insert = format!("[{url}]({dest})");
        TransactionSpec::edits([Edit::insert(from, insert.as_str())]).with_selection(Selection::cursor(from + insert.len()))
    } else {
        let tail = format!("]({dest})");
        TransactionSpec::edits([Edit::insert(from, "["), Edit::insert(to, tail.as_str())]).with_selection(Selection::cursor(to + 1 + tail.len()))
    };
    Some(spec)
}

#[cfg(test)]
mod tests;
