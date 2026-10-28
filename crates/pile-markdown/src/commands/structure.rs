//! Structure editing (D16): Enter, Shift-Enter, Backspace at a block's start, Tab and Shift-Tab, as Typora does
//! them (`research/editor-core/e2/structure.md`). Every command is one minimal change (I1) that closes the undo
//! step on both sides (D6). The caret is always at or after a line's text start (its container prefix doesn't
//! show), so these read the prefix from the parse and the bytes.

use std::ops::Range;

use crate::change::{Assoc, ChangeSet, Edit};
use crate::commands::{content_start, line_break_at, line_text};
use crate::selection::{SelRange, Selection};
use crate::state::EditorState;
use crate::syntax::{MarkerKind, NodeKind, Span, SpanKind, TopBlock};
use crate::text::{Line, Text};
use crate::transaction::{Changes, HistoryPolicy, Isolate, TransactionSpec, UserEvent};

/// One piece of a line's container prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    /// `>` and the space after it, if any.
    Quote(Range<usize>),
    /// A list item's marker, with the indentation before it and the spacing after it; its task box, if any.
    Bullet { range: Range<usize>, marker: Range<usize>, task: Option<Range<usize>> },
    /// Indentation that puts the line inside an item (or quote) without a marker of its own.
    Indent(Range<usize>),
}

/// The pieces of `line`'s prefix, in order.
fn pieces(state: &EditorState, line: &Line) -> Vec<Piece> {
    let start = content_start(state, line);
    let Some((_, block_start, block)) = state.syntax().block_at(line.from) else { return Vec::new() };
    let doc = state.doc();
    let mut out = Vec::new();
    let mut pos = line.from;
    let span_at = |pos: usize, kinds: &dyn Fn(SpanKind) -> bool| {
        block.spans().iter().find(|s| block_start + s.range.start == pos && kinds(s.kind)).map(|s| block_start + s.range.start..block_start + s.range.end)
    };
    while pos < start {
        if let Some(r) = span_at(pos, &|k| k == SpanKind::Marker(MarkerKind::Quote)) {
            out.push(Piece::Quote(r.clone()));
            pos = r.end;
            continue;
        }
        if let Some(r) = span_at(pos, &|k| matches!(k, SpanKind::Marker(MarkerKind::ListBullet | MarkerKind::Heading))) {
            if block.spans().iter().any(|s| block_start + s.range.start == pos && s.kind == SpanKind::Marker(MarkerKind::ListBullet)) {
                // The indentation before the bullet joins it.
                let indent_from = match out.last() {
                    Some(Piece::Indent(i)) if i.end == pos => {
                        let from = i.start;
                        out.pop();
                        from
                    }
                    _ => pos,
                };
                // The spacing after the marker belongs to it (`*   ` stays `*   `).
                let mut end = r.end;
                while end < start && matches!(doc.byte(end), b' ' | b'\t') {
                    end += 1;
                }
                let task = span_at(end, &|k| matches!(k, SpanKind::TaskMarker { .. })).map(|t| {
                    let task_end = if doc.byte(t.end.min(doc.len().saturating_sub(1))) == b' ' && t.end < start { t.end + 1 } else { t.end };
                    end = task_end;
                    t.start..task_end
                });
                out.push(Piece::Bullet { range: indent_from..end, marker: r, task });
                pos = end;
            } else {
                // A heading's `#`s: not a container.
                pos = r.end;
            }
            continue;
        }
        let next = (pos + 1..=start).find(|&p| p == start || span_at(p, &|_| true).is_some()).unwrap_or(start);
        match out.last_mut() {
            Some(Piece::Indent(i)) if i.end == pos => i.end = next,
            _ => out.push(Piece::Indent(pos..next)),
        }
        pos = next;
    }
    out
}

/// The text of the prefix pieces, with the innermost bullet transformed by `bullet`.
fn prefix_text(doc: &Text, pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Quote(r) | Piece::Indent(r) => doc.slice_to_string(r.clone()),
            Piece::Bullet { range, .. } => doc.slice_to_string(range.clone()),
        })
        .collect()
}

/// A bullet's text as the next sibling's: the number moved by `step` (`9.` → `10.`, `2)` → `3)`), a task box
/// unchecked unless `keep_box`.
fn next_bullet(doc: &Text, range: &Range<usize>, marker: &Range<usize>, task: &Option<Range<usize>>, step: i64, keep_box: bool) -> String {
    let indent = doc.slice_to_string(range.start..marker.start);
    let marker_text = doc.slice_to_string(marker.clone());
    let digits: String = marker_text.chars().take_while(char::is_ascii_digit).collect();
    let marker_text = if digits.is_empty() {
        marker_text
    } else {
        let n: i64 = digits.parse().unwrap_or(1);
        format!("{}{}", (n + step).max(0), &marker_text[digits.len()..])
    };
    let task_text = task.as_ref().map(|t| {
        if keep_box {
            return doc.slice_to_string(t.clone());
        }
        let after = doc.slice_to_string(t.start + 3..t.end);
        format!("[ ]{after}")
    });
    let tail = doc.slice_to_string(marker.end..task.as_ref().map_or(range.end, |t| t.start));
    format!("{indent}{marker_text}{tail}{}", task_text.unwrap_or_default())
}

/// Pieces with their bullets turned into the indentation that continues them (`- ` → `  `), quotes kept.
fn continuation(doc: &Text, pieces: &[Piece]) -> String {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Quote(r) | Piece::Indent(r) => doc.slice_to_string(r.clone()),
            Piece::Bullet { range, .. } => {
                let text = doc.slice_to_string(range.clone());
                text.chars().map(|c| if c == '\t' { '\t' } else { ' ' }).collect()
            }
        })
        .collect()
}

/// A quote prefix with trailing spaces trimmed, for a blank line inside the quote (`>` not `> `).
fn trimmed(prefix: &str) -> &str {
    prefix.trim_end_matches([' ', '\t'])
}

/// The prefix that continues `line`'s containers on a new line after it (`- ` → `  `, quotes kept).
pub(crate) fn line_continuation(state: &EditorState, line: &Line) -> String {
    continuation(state.doc(), &pieces(state, line))
}

fn structural(spec: TransactionSpec, name: &'static str) -> TransactionSpec {
    spec.with_user_event(UserEvent::Structure(name)).with_history(HistoryPolicy::Isolate(Isolate::Full)).scrolled()
}

fn edit(edits: Vec<Edit>, caret: usize, name: &'static str) -> Option<TransactionSpec> {
    Some(structural(TransactionSpec::edits(edits).with_selection(Selection::cursor(caret)), name))
}

/// The top block holding `pos`, with its start.
fn block_at(state: &EditorState, pos: usize) -> Option<(usize, &TopBlock)> {
    state.syntax().block_at(pos).map(|(_, start, block)| (start, block))
}

/// The innermost leaf node holding `pos`, in document positions.
pub(crate) fn leaf_at(state: &EditorState, pos: usize) -> Option<(NodeKind, Range<usize>)> {
    let (start, block) = block_at(state, pos)?;
    let at = pos - start;
    block
        .nodes()
        .iter()
        .rev()
        .find(|n| {
            matches!(n.kind, NodeKind::Paragraph | NodeKind::Heading { .. } | NodeKind::Code { .. } | NodeKind::Html | NodeKind::Table | NodeKind::Rule)
                && n.range.start <= at
                && at <= n.range.end
        })
        .map(|n| (n.kind, start + n.range.start..start + n.range.end))
}

// --- Enter. ---

/// Enter (⏎): splits the block at the caret by Typora's rules, continuing lists, quotes and headings, leaving an
/// empty item or quote line one level, and converting a fence, a rule or a table header line. The line being typed
/// is read as its bytes say first (W5: the fence closes, the rule gets its paragraph), unless it shows an empty
/// item (W3), which Enter leaves as it leaves any; an underline straight under text gets a blank line above it, so
/// typing never makes a setext heading (W6). Every transaction it makes is `UserEvent::Structure("enter")`,
/// whatever it does: the state ends the line being typed on it (W1).
pub fn enter(state: &EditorState) -> Option<TransactionSpec> {
    enter_by_rule(state).map(|spec| spec.with_user_event(UserEvent::Structure("enter")))
}

fn enter_by_rule(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    // From inside a line's marker shown as its source, Enter does what it does where the text starts (W10).
    if let Some(at_text) = super::caret_out_of_marker(state, false) {
        return enter(&at_text);
    }
    if let Some(committed) = committed_for_enter(state) {
        return enter(&committed);
    }
    if let Some(spec) = super::table::enter_in_table(state) {
        return Some(spec);
    }
    // A document that isn't Markdown (`Config::parse` off): AppKit's plain newline, no rule applies.
    if !state.config().parse {
        return crate::commands::insert_newline_ignoring_field_editor(state);
    }
    let range = state.selection().main();
    if !range.is_empty() {
        // Typora deletes the selection first; then the rules apply at the caret (`source.md` §5.2). On the page a
        // table it reaches into keeps its pipes and delimiter row (D17).
        let (edits, caret) = crate::commands::delete_range(state, range);
        let deleted = state.update(TransactionSpec::edits(edits).with_selection(Selection::cursor(caret)));
        let next = deleted.state();
        let rest = enter(&next)?;
        let changes = deleted.changes().compose(&match &rest.changes {
            crate::transaction::Changes::Set(set) => set.clone(),
            crate::transaction::Changes::Edits(edits) => crate::change::ChangeSet::of(edits.clone(), next.doc().len()),
        });
        return Some(TransactionSpec { changes: crate::transaction::Changes::Set(changes), ..rest });
    }
    let doc = state.doc();
    let pos = range.head();
    let line = doc.line_at(pos);
    let leaf = leaf_at(state, pos);
    if let Some(spec) = underline_enter(state, &line, &leaf) {
        return Some(spec);
    }
    let start = content_start(state, &line);
    let lb = line_break_at(doc, pos);
    let pieces = pieces(state, &line);
    let text = line_text(doc, &line);
    let content = &text[start - line.from..];
    // A caret inside the container prefix, which only source mode allows (on the page a caret in the line's marker
    // went to the text's start above): a plain line break, the spaces after the caret going with it
    // (`e2/structure.md` §0.2; Zed's `test_newline_unordered_list_continuation` case 8:
    // `‸- item` gives a blank line above, `-‸ item` gives `-\nitem`).
    if pos < start {
        let gap = &text[pos - line.from..start - line.from];
        let spaces = gap.len() - gap.trim_start_matches([' ', '\t']).len();
        return edit(vec![Edit::replace(pos..pos + spaces, lb)], pos + lb.len(), "enter");
    }

    // A fence typed on a line of its own, still open: the closing fence, and the caret between (E-f1).
    if pos == line.to
        && let Some((ch, len)) = crate::syntax::scan_fence_open(content)
        && unclosed_fence_at(state, &line)
    {
        let fence: String = std::iter::repeat_n(ch as char, len).collect();
        let cont = continuation(doc, &pieces);
        let at_end = line.next == doc.len();
        let tail = if at_end { lb } else { "" };
        let insert = format!("{lb}{cont}{lb}{cont}{fence}{tail}");
        let caret = pos + lb.len() + cont.len();
        return edit(vec![Edit::insert(pos, insert.as_str())], caret, "enter");
    }
    // In code: a line break and the line's indentation.
    if let Some((NodeKind::Code { .. }, _)) = leaf {
        let indent: String = content.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let insert = format!("{lb}{}{indent}", continuation(doc, &pieces));
        return edit(vec![Edit::insert(pos, insert.as_str())], pos + insert.len(), "enter");
    }
    let prefix = prefix_text(doc, &pieces);
    let cont = continuation(doc, &pieces);

    // A thematic break: a paragraph below it (E-f3).
    if let Some((NodeKind::Rule, _)) = leaf
        && pos == line.to
    {
        let insert = format!("{lb}{lb}{cont}");
        return edit(vec![Edit::insert(pos, insert.as_str())], pos + insert.len(), "enter");
    }
    // A table header typed as a paragraph line: the delimiter row and an empty body row (E-f4).
    if pos == line.to
        && matches!(leaf, Some((NodeKind::Paragraph, _)))
        && let Some(columns) = table_header_columns(content)
    {
        let delimiter: String = format!("|{}", "---|".repeat(columns));
        let body: String = format!("|{}", "   |".repeat(columns));
        let insert = format!("{lb}{cont}{delimiter}{lb}{cont}{body}");
        let caret = pos + lb.len() + cont.len() + delimiter.len() + lb.len() + cont.len() + 2;
        return edit(vec![Edit::insert(pos, insert.as_str())], caret, "enter");
    }

    // An empty line in a list item or quote: leave one level (E-l12..18, E-q2, E-q3).
    if start == line.to && !pieces.is_empty() {
        return leave_level(state, &line, &pieces, lb);
    }

    // A list item's line: a new item (E-l1..11, E-l22..26).
    if matches!(leaf, None | Some((NodeKind::Paragraph, _)))
        && let Some(item_line) = item_first_line(state, pos)
    {
        let item_pieces = self::pieces(state, &item_line);
        if let Some(Piece::Bullet { range, marker, task }) = item_pieces.iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
            let outer: Vec<Piece> = item_pieces.iter().take_while(|p| !matches!(p, Piece::Bullet { range: r, .. } if r == range)).cloned().collect();
            let outer_text = continuation(doc, &outer);
            // At a task's text start, the new (empty, unchecked) item goes before, and the box stays with the
            // text (E-l9).
            if pos == start && item_line.number == line.number && start < line.to && task.is_some() {
                let new_item = format!("{outer_text}{}{lb}", next_bullet(doc, range, marker, task, 0, false));
                return edit(vec![Edit::insert(line.from, new_item.as_str())], pos + new_item.len(), "enter");
            }
            // A task split mid-text keeps its state in both halves; at the end the new one is unchecked (E-l6, E-l8).
            let bullet = next_bullet(doc, range, marker, task, 1, pos < line.to);
            let pos = split_point(state, pos);
            let (left, right, shift) = smart_split(state, pos);
            // A loose list keeps a blank line between items (E-l23).
            let gap = if innermost_list_tight(state, pos) == Some(false) { format!("{}{lb}", trimmed(&outer_text)) } else { String::new() };
            let insert = format!("{left}{lb}{gap}{outer_text}{bullet}{right}");
            let caret = pos + left.len() + lb.len() + gap.len() + outer_text.len() + bullet.len() + shift;
            let mut edits = vec![Edit::insert(pos, insert.as_str())];
            edits.extend(renumber_after(state, &item_line, range, marker, 1));
            return edit(edits, caret, "enter");
        }
    }

    // One line break (`EnterMode::Line`): in a heading or a paragraph, the next line starts under it, a quote's
    // continued; a heading's text after the caret becomes the next line's.
    if state.config().enter == crate::state::EnterMode::Line
        && matches!(&leaf, None | Some((NodeKind::Paragraph | NodeKind::Heading { .. }, _)))
    {
        let insert = format!("{lb}{cont}");
        return edit(vec![Edit::insert(pos, insert.as_str())], pos + insert.len(), "enter");
    }

    // A heading: two headings of the same level, or a paragraph after it at the end (E-h1..3).
    if let Some((NodeKind::Heading { setext: false, .. }, heading)) = &leaf {
        let marker = doc.slice_to_string(line.from..start);
        if pos == line.to || doc.slice_to_string(pos..line.to).trim_start_matches('#').trim().is_empty() && pos >= heading.end.min(line.to) {
            let insert = format!("{lb}{lb}{cont}");
            return edit(vec![Edit::insert(line.to, insert.as_str())], line.to + insert.len(), "enter");
        }
        if pos == start {
            let insert = format!("{lb}{lb}");
            return edit(vec![Edit::insert(line.from, insert.as_str())], pos + insert.len(), "enter");
        }
        let pos = split_point(state, pos);
        let (left, right, shift) = smart_split(state, pos);
        let insert = format!("{left}{lb}{lb}{marker}{right}");
        let caret = pos + left.len() + 2 * lb.len() + marker.len() + shift;
        return edit(vec![Edit::insert(pos, insert.as_str())], caret, "enter");
    }

    // A paragraph (in a quote or not): a new paragraph (E-p1..4, E-q1).
    let between = if prefix.is_empty() { String::new() } else { trimmed(&cont).to_string() };
    // A soft line break next to the caret becomes the paragraph break (E-p4).
    if pos == line.to && line.next < doc.len() && matches!(&leaf, Some((NodeKind::Paragraph, p)) if p.end > line.next) {
        let next = doc.line(line.number + 1);
        let next_start = content_start(state, &next);
        let insert = format!("{between}{lb}");
        return edit(vec![Edit::insert(line.next, insert.as_str())], next_start + insert.len(), "enter");
    }
    let pos = split_point(state, pos);
    let (left, right, shift) = smart_split(state, pos);
    let insert = format!("{left}{lb}{between}{lb}{cont}{right}");
    let caret = pos + left.len() + 2 * lb.len() + between.len() + cont.len() + shift;
    edit(vec![Edit::insert(pos, insert.as_str())], caret, "enter")
}

/// The state Enter reads the caret's line by when that is the line being typed and reading it as typed changed
/// the parse: the bytes' own reading when they make the line markup that was held as typed text (W5: a setext
/// underline, a thematic break, a code fence), so Enter converts it; the line as shown otherwise, an empty item
/// shown under text (W3) or an item whose box waits for its space.
fn committed_for_enter(state: &EditorState) -> Option<EditorState> {
    let pos = state.selection().main().head();
    let line = state.doc().line_at(pos);
    if state.syntax().provisional() != Some(line.from) {
        return None;
    }
    if matches!(pieces(state, &line).last(), Some(Piece::Bullet { .. })) && content_start(state, &line) == line.to {
        return None;
    }
    let committed = state.committed();
    let held = match leaf_at(&committed, pos) {
        Some((NodeKind::Heading { setext: true, .. } | NodeKind::Rule, _)) => true,
        _ => is_fence_line(&committed, &line),
    };
    held.then_some(committed)
}

/// W6: Enter on a setext underline straight under text writes a blank line above it first, then does what Enter
/// does on what the line has become: `---` a rule with a line after it, `--` and `===` text. (A lone `-` is never
/// an underline, W11.)
fn underline_enter(state: &EditorState, line: &Line, leaf: &Option<(NodeKind, Range<usize>)>) -> Option<TransactionSpec> {
    let doc = state.doc();
    let Some((NodeKind::Heading { setext: true, .. }, heading)) = leaf else { return None };
    let underline = doc.line_at(heading.end.saturating_sub(1).max(heading.start));
    if underline.number != line.number || doc.line_at(heading.start).number == line.number {
        return None;
    }
    let pos = state.selection().main().head();
    let blank = format!("{}{}", trimmed(&continuation(doc, &pieces(state, line))), line_break_at(doc, pos));
    let inserted = state.update(TransactionSpec::edits([Edit::insert(line.from, blank.as_str())]).with_selection(Selection::cursor(pos + blank.len())));
    let next = inserted.state();
    let rest = enter(&next)?;
    let changes = inserted.changes().compose(&match &rest.changes {
        Changes::Set(set) => set.clone(),
        Changes::Edits(edits) => ChangeSet::of(edits.clone(), next.doc().len()),
    });
    Some(TransactionSpec { changes: Changes::Set(changes), ..rest })
}

/// Shift-Enter (⇧⏎): a soft line break in the same paragraph, inline spans split as Enter splits them; from inside
/// a line's marker shown as its source, where the text starts (W10).
pub fn soft_break(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 || !state.selection().main().is_empty() {
        return None;
    }
    if let Some(at_text) = super::caret_out_of_marker(state, false) {
        return soft_break(&at_text);
    }
    let doc = state.doc();
    let pos = state.selection().main().head();
    let line = doc.line_at(pos);
    let cont = continuation(doc, &pieces(state, &line));
    let lb = line_break_at(doc, pos);
    let pos = split_point(state, pos);
    let (left, right, shift) = smart_split(state, pos);
    let insert = format!("{left}{lb}{cont}{right}");
    edit(vec![Edit::insert(pos, insert.as_str())], pos + left.len() + lb.len() + cont.len() + shift, "soft break")
}

// --- Task boxes. ---

/// The task box (`[ ]`, `[x]`) of the innermost list item holding `pos`, in document positions.
fn task_box(state: &EditorState, pos: usize) -> Option<Range<usize>> {
    item_task_box(state, &item_first_line(state, pos)?)
}

/// The task box of the innermost item starting on `line`.
fn item_task_box(state: &EditorState, line: &Line) -> Option<Range<usize>> {
    let task = pieces(state, line).into_iter().rev().find_map(|p| match p {
        Piece::Bullet { task, .. } => Some(task),
        _ => None,
    })??;
    Some(task.start..task.start + 3)
}

/// Whether a box is checked (`[x]` or `[X]`).
fn is_checked(doc: &Text, task: &Range<usize>) -> bool {
    doc.byte(task.start + 1) != b' '
}

/// The one-byte edit that checks or empties a box; Typora writes `x`.
fn set_box(task: &Range<usize>, checked: bool) -> Edit {
    let mid = task.start + 1;
    Edit::replace(mid..mid + 1, if checked { "x" } else { " " })
}

/// A click on a checkbox (`e3/interaction.md` §3.3): flips the box of the item holding `pos`, as its own undo
/// step, leaving the selection and the scroll position alone.
pub fn toggle_task_at(state: &EditorState, pos: usize) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let task = task_box(state, pos)?;
    Some(
        TransactionSpec::edits([set_box(&task, !is_checked(state.doc(), &task))])
            .with_user_event(UserEvent::Structure("toggle task"))
            .with_history(HistoryPolicy::Isolate(Isolate::Full)),
    )
}

/// Typora's ⌃X (Toggle Task Status, `research/typora/style.md` §8): each selection range sets the task items it
/// touches, each once, to the opposite of the first one's state, so a caret flips its item and a selection over
/// mixed items makes them agree (Typora 1.10 fixed a selection hitting the wrong items, typora-bugs.md row 58,
/// but says nothing of mixed ones; this is the common editors' rule). `None` when no range touches a task item.
pub fn toggle_task(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only {
        return None;
    }
    let doc = state.doc();
    let mut seen: Vec<Range<usize>> = Vec::new();
    let mut edits = Vec::new();
    for range in state.selection().ranges() {
        let boxes: Vec<Range<usize>> =
            touched_items(state, range, true).iter().filter_map(|line| item_task_box(state, line)).filter(|t| !seen.contains(t)).collect();
        let Some(first) = boxes.first() else { continue };
        let checked = !is_checked(doc, first);
        edits.extend(boxes.iter().filter(|t| is_checked(doc, t) != checked).map(|t| set_box(t, checked)));
        seen.extend(boxes);
    }
    if seen.is_empty() {
        return None;
    }
    Some(structural(TransactionSpec::edits(edits), "toggle task"))
}

/// The lines `range` covers; a non-empty range ending at a line's start leaves that line out.
fn covered_lines(doc: &Text, range: &SelRange) -> std::ops::RangeInclusive<usize> {
    let first = doc.line_at(range.from()).number;
    let end = doc.line_at(range.to());
    let last = if range.to() > range.from() && range.to() == end.from && end.number > first { end.number - 1 } else { end.number };
    first..=last
}

/// The first lines of the innermost list items `range` touches, in document order: the item holding each covered
/// line's text, and on the first line the one at the range's start once that's in the text (a range starting in
/// the line's indentation or marker, as Vim's Visual-line one does, touches the line's own item, not the item
/// around it). A line in code touches its item only when `in_code`.
fn touched_items(state: &EditorState, range: &SelRange, in_code: bool) -> Vec<Line> {
    let doc = state.doc();
    let lines = covered_lines(doc, range);
    let first = *lines.start();
    let mut out: Vec<Line> = Vec::new();
    for n in lines {
        let pos = if n == first { range.from().max(content_start(state, &doc.line(n))) } else { content_start(state, &doc.line(n)) };
        if !in_code && matches!(leaf_at(state, pos), Some((NodeKind::Code { .. }, _))) {
            continue;
        }
        if let Some(item) = item_first_line(state, pos)
            && !out.contains(&item)
        {
            out.push(item);
        }
    }
    out.sort_by_key(|l| l.number);
    out
}

/// Whether `line` opens a fenced code block that has no closing fence.
fn unclosed_fence_at(state: &EditorState, line: &Line) -> bool {
    let Some((start, block)) = block_at(state, line.from) else { return false };
    let code = block.nodes().iter().find(|n| matches!(n.kind, NodeKind::Code { fenced: true }) && start + n.range.start >= line.from && start + n.range.start <= line.to);
    code.is_some_and(|n| {
        block.spans().iter().filter(|s| s.kind == SpanKind::Marker(MarkerKind::Fence) && s.range.start >= n.range.start && s.range.end <= n.range.end.max(s.range.end) && s.range.start < n.range.end.max(n.range.start + 1)).count() < 2
    })
}

/// Whether the innermost list holding `pos` is tight.
fn innermost_list_tight(state: &EditorState, pos: usize) -> Option<bool> {
    let (start, block) = block_at(state, pos)?;
    let at = pos - start;
    block.nodes().iter().rev().find_map(|n| match n.kind {
        NodeKind::List { tight, .. } if n.range.start <= at && at <= n.range.end => Some(tight),
        _ => None,
    })
}

/// The first line of the innermost list item holding `pos`, or ending on `pos`'s line before it (an empty task
/// `- [ ] ` ends at its box, before the space: B4).
fn item_first_line(state: &EditorState, pos: usize) -> Option<Line> {
    let (start, block) = block_at(state, pos)?;
    let doc = state.doc();
    let at = pos - start;
    let line_from = doc.line_at(pos).from;
    let item = block.nodes().iter().rev().find(|n| {
        matches!(n.kind, NodeKind::Item { .. })
            && n.range.start <= at
            && (at <= n.range.end || doc.line_at(start + n.range.end).from == line_from)
    })?;
    Some(doc.line_at(start + item.range.start))
}

/// A paired span's opening and closing markers, if it has both.
fn markers_of(spans: &[Span], range: &Range<usize>) -> Option<(Range<usize>, Range<usize>)> {
    let mut inside = spans.iter().filter(|s| matches!(s.kind, SpanKind::Marker(_)) && s.range.start >= range.start && s.range.end <= range.end);
    let open = inside.next()?.range.clone();
    let close = inside.next_back()?.range.clone();
    (open.start == range.start && close.end == range.end && open.end <= close.start).then_some((open, close))
}

fn is_paired(kind: SpanKind) -> bool {
    matches!(
        kind,
        SpanKind::Strong | SpanKind::Emphasis | SpanKind::Strike | SpanKind::Highlight(_) | SpanKind::Sub | SpanKind::Sup | SpanKind::Underline | SpanKind::Code
    )
}

/// Where Enter and ⇧⏎ split for a caret at `pos` (`e2/structure.md` E-s): a caret touching a span's markers from
/// inside splits outside them (`**|bold**` before the opener, `**bold|**` after the closer), and one inside a link,
/// image, autolink, inline HTML or escape splits after it.
fn split_point(state: &EditorState, pos: usize) -> usize {
    let Some((start, block)) = block_at(state, pos) else { return pos };
    let spans = block.spans();
    let mut at = pos - start;
    // Leaving one span can land on the edge of the one around it; each move leaves a span, so this ends.
    for _ in 0..=spans.len() {
        let moved = spans.iter().find_map(|span| match span.kind {
            kind if is_paired(kind) => {
                let (open, close) = markers_of(spans, &span.range)?;
                if open.start < at && at <= open.end {
                    Some(open.start)
                } else if close.start <= at && at < close.end {
                    Some(close.end)
                } else {
                    None
                }
            }
            SpanKind::Link | SpanKind::Image | SpanKind::Autolink | SpanKind::HtmlInline | SpanKind::BreakTag | SpanKind::Escape => {
                (span.range.start < at && at < span.range.end).then_some(span.range.end)
            }
            _ => None,
        });
        match moved {
            Some(m) if m != at => at = m,
            _ => break,
        }
    }
    start + at
}

/// Typora's `smartSplit` as insertions (`e2/structure.md` E-s): the closing markers of the inline spans the caret
/// splits (innermost first) to insert before it, the opening ones (outermost first) after it, and how many
/// bytes of openers the caret moves past. Callers split at [`split_point`].
fn smart_split(state: &EditorState, pos: usize) -> (String, String, usize) {
    let Some((start, block)) = block_at(state, pos) else { return Default::default() };
    let doc = state.doc();
    let at = pos - start;
    let spans = block.spans();
    let mut split: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for span in spans.iter().filter(|s| is_paired(s.kind)) {
        let Some((open, close)) = markers_of(spans, &span.range) else { continue };
        if open.end < at && at < close.start {
            split.push((open, close));
        }
    }
    split.sort_by_key(|(open, _)| open.start);
    let left: String = split.iter().rev().map(|(_, close)| doc.slice_to_string(start + close.start..start + close.end)).collect();
    let right: String = split.iter().map(|(open, _)| doc.slice_to_string(start + open.start..start + open.end)).collect();
    let shift = right.len();
    (left, right, shift)
}

/// Whether `line` reads as a table header someone just typed (`| a | b |`), and how many columns it has. An
/// escaped pipe doesn't count (E-f5).
fn table_header_columns(line: &str) -> Option<usize> {
    let t = line.trim();
    if !t.starts_with('|') || !t.ends_with('|') || t.len() < 3 {
        return None;
    }
    let bytes = t.as_bytes();
    let pipes = (0..bytes.len()).filter(|&i| bytes[i] == b'|' && (i == 0 || bytes[i - 1] != b'\\')).count();
    let inner = t.trim_start_matches('|').trim_end_matches('|');
    (pipes >= 2 && !inner.trim().is_empty()).then(|| pipes - 1)
}

/// Leaves one level of an empty item or quote line.
fn leave_level(state: &EditorState, line: &Line, pieces: &[Piece], lb: &str) -> Option<TransactionSpec> {
    let doc = state.doc();
    let last = pieces.iter().rposition(|p| !matches!(p, Piece::Indent(_)))?;
    let outer = &pieces[..last];
    match &pieces[last] {
        Piece::Bullet { range, marker, task: _ } => {
            // A nested item outdents to its parent's level, numbered after the parent (E-l17, E-l19).
            let parent_item = outer.iter().rposition(|p| matches!(p, Piece::Bullet { .. }));
            let nested_by_indent = outer.iter().rev().any(|p| matches!(p, Piece::Indent(_))) || range.start < marker.start && parent_line(state, line, marker.start).is_some();
            if parent_item.is_none()
                && nested_by_indent
                && let Some((parent_line, parent_bullet)) = parent_line(state, line, marker.start)
            {
                let Piece::Bullet { range: pr, marker: pm, task: _ } = parent_bullet else { return None };
                let parent_pieces = self::pieces(state, &parent_line);
                let parent_outer: Vec<Piece> = parent_pieces.iter().take_while(|p| !matches!(p, Piece::Bullet { range: r, .. } if *r == pr)).cloned().collect();
                let own_marker = doc.slice_to_string(marker.clone());
                let ordered = own_marker.starts_with(|c: char| c.is_ascii_digit());
                let bullet = if ordered {
                    next_bullet(doc, &pr, &pm, &None, 1, false)
                } else {
                    format!("{}{}", doc.slice_to_string(pr.start..pm.start), doc.slice_to_string(marker.start..range.end))
                };
                let replacement = format!("{}{bullet}", continuation(doc, &parent_outer));
                let new_end = line.from + replacement.len();
                return edit(vec![Edit::replace(line.from..line.to, replacement.as_str())], new_end, "leave item");
            }
            // The list ends: the marker becomes a blank line inside what holds the list (E-l12, E-l13).
            let outer_text = continuation(doc, outer);
            let above_blank = line.number > 0 && crate::syntax::is_blank_line(&line_text(doc, &doc.line(line.number - 1))[..]);
            let only_item = line.number == 0 || {
                let above = doc.line(line.number - 1);
                content_start(state, &above) == above.to && above.to == above.from
            };
            let replacement = if above_blank || only_item || line.number == 0 {
                outer_text.clone()
            } else {
                format!("{}{lb}{outer_text}", trimmed(&outer_text))
            };
            let caret = line.from + replacement.len();
            edit(vec![Edit::replace(line.from..line.to, replacement.as_str())], caret, "leave item")
        }
        Piece::Quote(_) => {
            // One quote level goes; an empty quote line above (from the Enter before) goes with it (E-q2, E-q3).
            let remaining = &pieces[..last];
            let remaining_text = continuation(doc, remaining);
            let above = line.number.checked_sub(1).map(|n| doc.line(n));
            let empty_quote_above = above.as_ref().is_some_and(|a| {
                let t = line_text(doc, a);
                !t.is_empty() && t.trim_start_matches(['>', ' ', '\t']).is_empty()
            });
            if let Some(above) = above.filter(|_| empty_quote_above) {
                let replacement = format!("{}{lb}{remaining_text}", trimmed(&remaining_text));
                let caret = above.from + replacement.len();
                return edit(vec![Edit::replace(above.from..line.to, replacement.as_str())], caret, "leave quote");
            }
            // Under the quote's text (Line Enter wrote no empty quote line): a blank line, or what follows would be
            // the quote's lazy continuation (B5).
            let quotes = |pieces: &[Piece]| pieces.iter().filter(|p| matches!(p, Piece::Quote(_))).count();
            let under_text = above.as_ref().is_some_and(|a| {
                !crate::syntax::is_blank_line(&line_text(doc, a)) && quotes(&self::pieces(state, a)) >= quotes(pieces)
            });
            let replacement = if under_text { format!("{}{lb}{remaining_text}", trimmed(&remaining_text)) } else { remaining_text };
            let caret = line.from + replacement.len();
            edit(vec![Edit::replace(line.from..line.to, replacement.as_str())], caret, "leave quote")
        }
        Piece::Indent(_) => None,
    }
}

/// The line holding the item a nested item at column `marker_start - line.from` belongs to: the nearest line
/// above with a bullet at a smaller column. Its bullet piece too.
fn parent_line(state: &EditorState, line: &Line, marker_start: usize) -> Option<(Line, Piece)> {
    let doc = state.doc();
    let column = marker_start - line.from;
    let mut n = line.number;
    while n > 0 {
        n -= 1;
        let above = doc.line(n);
        let above_pieces = pieces(state, &above);
        // The innermost bullet on the line left of the column (`- - A` holds two).
        if let Some(bullet) = above_pieces.iter().rev().find(|p| matches!(p, Piece::Bullet { marker, .. } if marker.start - above.from < column)) {
            return Some((above, bullet.clone()));
        }
        if crate::syntax::is_blank_line(&line_text(doc, &above)) {
            continue;
        }
    }
    None
}

/// Renumbers the ordered items after the item at `item_line` in the same list, while the numbers run on.
fn renumber_after(state: &EditorState, item_line: &Line, range: &Range<usize>, marker: &Range<usize>, by: i64) -> Vec<Edit> {
    let doc = state.doc();
    let column = marker.start - item_line.from;
    let first = doc.slice_to_string(marker.clone());
    let digits: String = first.chars().take_while(char::is_ascii_digit).collect();
    let Ok(mut expected) = digits.parse::<i64>() else { return Vec::new() };
    let _ = range;
    let mut edits = Vec::new();
    let mut n = item_line.number + 1;
    while n < doc.line_count() {
        let line = doc.line(n);
        let p = pieces(state, &line);
        match p.iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
            Some(Piece::Bullet { marker: m, .. }) if m.start - line.from == column => {
                let text = doc.slice_to_string(m.clone());
                let d: String = text.chars().take_while(char::is_ascii_digit).collect();
                let Ok(number) = d.parse::<i64>() else { break };
                if number != expected + 1 {
                    break;
                }
                expected = number;
                edits.push(Edit::replace(m.start..m.start + d.len(), (number + by).to_string().as_str()));
            }
            Some(Piece::Bullet { marker: m, .. }) if m.start - line.from < column => break,
            _ => {
                if !crate::syntax::is_blank_line(&line_text(doc, &line)) && content_start(state, &line) == line.from {
                    break;
                }
            }
        }
        n += 1;
    }
    edits
}

mod paste;
pub(crate) use paste::paste_lines;

#[cfg(test)]
mod tests;

// --- Backspace at a block's start. ---

/// Backspace (⌫): at a block's text start, removes one level of structure per press (Typora's chain,
/// `e2/structure.md` §3): a list item's whole marker, box and bullet together (outdenting a nested item, turning
/// a top-level one into a paragraph that splits the list), a quote level, a heading's or fence's markup, or merges
/// with the block above. On an empty item it does what Enter does; right after the space that completed a marker
/// was typed, it takes only that space, so the marker is text again (W7, `research/editor-core/writing-feel.md`
/// §4). At the start of a line's marker shown as its source it does what it does at the text's start; elsewhere in
/// the marker it takes one character, as in text (W10). In a table, at a cell's text start, it goes to the previous
/// cell's text end. Anywhere else, and with a selection, it is the plain ⌫
/// ([`crate::commands::delete_char_backward`]), which on the page clears a selection reaching into a table per
/// cell, keeping every pipe and the delimiter row (D17).
pub fn backspace(state: &EditorState) -> Option<TransactionSpec> {
    let plain = || crate::commands::delete_char_backward(state);
    if state.config().read_only || state.selection().ranges().len() != 1 || !state.selection().main().is_empty() {
        return plain();
    }
    let doc = state.doc();
    if let Some(spec) = super::table::backspace_in_cell(state) {
        return Some(spec);
    }
    if let Some(at_text) = super::caret_out_of_marker(state, true) {
        return backspace(&at_text);
    }
    let pos = state.selection().main().head();
    let line = doc.line_at(pos);
    let start = content_start(state, &line);
    if pos != start {
        return plain();
    }
    // Right after typing the space that made a marker: only the space goes (Word's and Notes' undo of an
    // autoformat).
    if state.provisional().and_then(|p| p.space) == Some(pos) && pos > line.from && doc.byte(pos - 1) == b' ' {
        let spec = TransactionSpec::edits([Edit::delete(pos - 1..pos)]).with_selection(Selection::cursor(pos - 1));
        return Some(spec.with_user_event(UserEvent::Delete(crate::transaction::Delete::Backward)).scrolled());
    }
    let pieces = pieces(state, &line);
    let leaf = leaf_at(state, pos);
    let leaf_starts_here = leaf.as_ref().is_none_or(|(_, r)| doc.line_at(r.start).number == line.number);

    // An empty item: as Enter, one level out (D6).
    if matches!(pieces.last(), Some(Piece::Bullet { .. })) && start == line.to {
        return leave_level(state, &line, &pieces, line_break_at(doc, pos));
    }
    // A list item's first line: outdent a nested item, or make a top-level one a paragraph (B2..B5).
    if let Some(Piece::Bullet { range, marker, .. }) = pieces.last()
        && leaf_starts_here
    {
        let outer = &pieces[..pieces.len() - 1];
        if outer.iter().all(|p| !matches!(p, Piece::Bullet { .. }))
            && let Some((parent, Piece::Bullet { range: pr, marker: pm, .. })) = parent_line(state, &line, marker.start)
            && parent.number < line.number
            && pm.start - parent.from < marker.start - line.from
        {
            // Nested: out to the parent's level, numbered after the parent (B5).
            let ordered = doc.slice_to_string(marker.clone()).starts_with(|c: char| c.is_ascii_digit());
            let bullet = if ordered {
                next_bullet(doc, &pr, &pm, &None, 1, false)
            } else {
                format!("{}{}", doc.slice_to_string(pr.start..pm.start), doc.slice_to_string(marker.start..range.end))
            };
            return edit(vec![Edit::replace(range.clone(), bullet.as_str())], range.start + bullet.len(), "backspace");
        }
        // Top level: the item becomes a paragraph, apart from the items around it.
        let lb = line_break_at(doc, pos);
        let mut edits = Vec::new();
        let outer_text = trimmed(&continuation(doc, outer)).to_string();
        let above_is_item = line.number > 0 && is_item_line(state, &doc.line(line.number - 1));
        if above_is_item {
            edits.push(Edit::insert(line.from, format!("{outer_text}{lb}").as_str()));
        }
        edits.push(Edit::delete(range.clone()));
        // The item's last line, and whether an item follows it.
        let last = item_last_line(state, &line);
        if last.number + 1 < doc.line_count() && is_item_line(state, &doc.line(last.number + 1)) {
            edits.push(Edit::insert(last.to, format!("{lb}{outer_text}").as_str()));
            edits.extend(renumber_from(state, last.number + 1, marker.start - line.from, 1));
        }
        return edit(edits, range.start + if above_is_item { lb.len() + outer_text.len() } else { 0 }, "backspace");
    }
    // A quote: one level comes off the paragraph's lines (B6, B7).
    if let Some(Piece::Quote(_)) = pieces.last()
        && leaf_starts_here
    {
        let last = leaf.as_ref().map_or(line.number, |(_, r)| doc.line_at(r.end.max(r.start)).number);
        let mut edits = Vec::new();
        for n in line.number..=last.max(line.number) {
            let l = doc.line(n);
            if let Some(Piece::Quote(q)) = self::pieces(state, &l).iter().rev().find(|p| matches!(p, Piece::Quote(_))) {
                edits.push(Edit::delete(q.clone()));
            }
        }
        // A blank quote line after the paragraph loses its level too, so what follows stays apart.
        if last + 1 < doc.line_count() {
            let next = doc.line(last + 1);
            let text = line_text(doc, &next);
            if !text.is_empty() && text.trim_start_matches(['>', ' ', '\t']).is_empty()
                && let Some(gt) = text.rfind('>')
            {
                edits.push(Edit::delete(next.from + gt..next.to));
            }
        }
        let removed: usize = edits.iter().filter(|e| e.to <= pos).map(|e| e.to - e.from).sum();
        return edit(edits, pos - removed, "backspace");
    }
    match &leaf {
        // A heading: its markup goes (B8, B9).
        Some((NodeKind::Heading { setext: false, .. }, heading)) if leaf_starts_here => {
            let (block_start, block) = block_at(state, pos)?;
            let markers: Vec<Range<usize>> = block
                .spans()
                .iter()
                .filter(|s| s.kind == SpanKind::Marker(MarkerKind::Heading) && block_start + s.range.start >= heading.start && block_start + s.range.end <= heading.end.max(line.to))
                .map(|s| block_start + s.range.start..block_start + s.range.end)
                .collect();
            let opening = markers.iter().find(|m| m.end <= pos).cloned()?;
            let mut edits = vec![Edit::delete(opening.clone())];
            // The closing `##` run, and the space before it.
            if let Some(closing) = markers.iter().find(|m| m.start >= pos) {
                let space_from = doc.slice_to_string(pos..closing.start).trim_end().len() + pos;
                edits.push(Edit::delete(space_from..closing.end));
            }
            edit(edits, opening.start, "backspace")
        }
        Some((NodeKind::Heading { setext: true, .. }, heading)) if leaf_starts_here => {
            let underline = doc.line_at(heading.end.saturating_sub(1).max(heading.start));
            let above = doc.line(underline.number.saturating_sub(1));
            edit(vec![Edit::delete(above.to..underline.to)], pos, "backspace")
        }
        // A fenced code block's first line: the fences go and the code becomes text (B13).
        Some((NodeKind::Code { fenced: true }, code)) if doc.line_at(code.start).number + 1 == line.number => {
            let open = doc.line_at(code.start);
            let close = doc.line_at(code.end.saturating_sub(1).max(code.start));
            let mut edits = vec![Edit::delete(open.from..line.from)];
            if close.number > line.number && crate::syntax::scan_fence_open(&line_text(doc, &close)).is_some() {
                let before = doc.line(close.number - 1);
                edits.push(Edit::delete(before.to..close.to));
            }
            edit(edits, open.from + (start - line.from), "backspace")
        }
        _ if leaf_starts_here && pieces.is_empty() => merge_above(state, &line, pos),
        _ => plain(),
    }
}

/// Merges the line at `pos` into the text above it, across blank lines (B10); a rule above is selected first
/// (B12). Nothing at the document's start (B11). At the page's start below a frontmatter, folded or shown, only the
/// page's blank lines above go: merging into its closing line would turn it into a paragraph and a rule (D26).
fn merge_above(state: &EditorState, line: &Line, pos: usize) -> Option<TransactionSpec> {
    let doc = state.doc();
    let page_start = state.page_start();
    let mut n = line.number;
    while n > 0 {
        n -= 1;
        let above = doc.line(n);
        if line.from >= page_start && above.from < page_start {
            return if pos > page_start { edit(vec![Edit::delete(page_start..pos)], page_start, "backspace") } else { None };
        }
        if crate::syntax::is_blank_line(&line_text(doc, &above)) {
            continue;
        }
        if let Some((NodeKind::Rule, rule)) = leaf_at(state, above.from) {
            let select = Selection::range(rule.start, above.to);
            if state.selection().eq_with(&select, false) {
                return None;
            }
            return Some(structural(TransactionSpec::select(select), "backspace"));
        }
        return edit(vec![Edit::delete(above.to..pos)], above.to, "backspace");
    }
    None
}

/// Whether `line` holds a list bullet.
fn is_item_line(state: &EditorState, line: &Line) -> bool {
    pieces(state, line).iter().any(|p| matches!(p, Piece::Bullet { .. }))
}

/// The last line of the item whose first line is `line`.
fn item_last_line(state: &EditorState, line: &Line) -> Line {
    let doc = state.doc();
    let Some((start, block)) = block_at(state, line.from) else { return *line };
    let item = block.nodes().iter().rev().find(|n| matches!(n.kind, NodeKind::Item { .. }) && start + n.range.start >= line.from && start + n.range.start <= line.to);
    item.map_or(*line, |n| doc.line_at((start + n.range.end).saturating_sub(1).max(line.from)))
}

/// Renumbers the contiguous ordered items from line `from` on whose bullet sits at `column`, starting at `first`.
fn renumber_from(state: &EditorState, from: usize, column: usize, first: i64) -> Vec<Edit> {
    let doc = state.doc();
    let mut edits = Vec::new();
    let mut number = first;
    for n in from..doc.line_count() {
        let line = doc.line(n);
        match pieces(state, &line).iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
            Some(Piece::Bullet { marker, .. }) if marker.start - line.from == column => {
                let text = doc.slice_to_string(marker.clone());
                let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
                if digits.is_empty() {
                    break;
                }
                if digits != number.to_string() {
                    edits.push(Edit::replace(marker.start..marker.start + digits.len(), number.to_string().as_str()));
                }
                number += 1;
            }
            Some(Piece::Bullet { marker, .. }) if marker.start - line.from < column => break,
            _ if crate::syntax::is_blank_line(&line_text(doc, &line)) || content_start(state, &line) > line.from => {}
            _ => break,
        }
    }
    edits
}

// --- Tab and Shift-Tab. ---

/// Tab (⇥): in a table, the next cell (D17). Over list items, nests each item the selection touches under its
/// previous sibling by the list's indent unit, with everything in it (typora-bugs.md row 57); a run of touched
/// siblings nests under the sibling before the run. Otherwise a caret inserts the block's indent unit in code
/// (D17) and a tab in a paragraph; a selection, even within one line, indents each line it covers instead, its
/// text kept (row 80). The selection maps through the change. From inside a line's marker shown as its source, it
/// does what it does where the text starts (W10).
pub fn indent(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    if let Some(at_text) = super::caret_out_of_marker(state, false) {
        return indent(&at_text);
    }
    if let Some(spec) = super::table::next_cell(state) {
        return Some(spec);
    }
    if let Some(spec) = list_items(state, false) {
        return Some(spec);
    }
    let doc = state.doc();
    let range = state.selection().main();
    // A caret takes the unit or a tab; a selection, even of one line, indents its lines and keeps its text.
    if range.is_empty() {
        let unit = match leaf_at(state, range.head()) {
            Some((NodeKind::Code { .. }, code)) => code_unit(state, &code),
            _ => "\t".to_string(),
        };
        return Some(structural(state.replace_selection(&unit), "indent"));
    }
    let lines = covered_lines(doc, &range);
    let edits: Vec<Edit> = lines.filter_map(|n| line_indent(state, &doc.line(n))).map(|(at, unit, _)| Edit::insert(at, unit.as_str())).collect();
    Some(mapped(state, edits, "indent"))
}

/// Shift-Tab (⇧⇥): in a table, the previous cell. Over list items, moves each item the selection touches out
/// to its parent's level, with everything in it, an ordered one renumbered after its parent (row 57). Otherwise
/// it removes one tab, or up to two spaces (code: the block's indent unit), from the start of each line the
/// selection covers (row 80). The selection maps through the change. From inside a line's marker shown as its
/// source, as from where the text starts (W10).
pub fn outdent(state: &EditorState) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    if let Some(at_text) = super::caret_out_of_marker(state, false) {
        return outdent(&at_text);
    }
    if let Some(spec) = super::table::previous_cell(state) {
        return Some(spec);
    }
    if let Some(spec) = list_items(state, true) {
        return Some(spec);
    }
    let doc = state.doc();
    let range = state.selection().main();
    let mut edits = Vec::new();
    for n in covered_lines(doc, &range) {
        let line = doc.line(n);
        let Some((at, _, spaces)) = line_indent(state, &line) else { continue };
        let text = doc.slice_to_string(at..line.to);
        let removable = if text.starts_with('\t') { 1 } else { text.bytes().take(spaces).take_while(|b| *b == b' ').count() };
        if removable > 0 {
            edits.push(Edit::delete(at..at + removable));
        }
    }
    if edits.is_empty() {
        return None;
    }
    Some(mapped(state, edits, "outdent"))
}

/// Tab and Shift-Tab (`out`) on list items only, `count` times: what [`indent`] and [`outdent`] do to the items the
/// selection touches (from inside a line's marker too, W10), each time over the selection as the last one mapped
/// it, as one structural step; `None` when it touches none or there's more than one range. A host's own Tab
/// (pile's Vim, in Normal and Visual mode, a count repeating it) changes no text that isn't a list item.
pub fn nest_list_items(state: &EditorState, out: bool, count: usize) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 {
        return None;
    }
    if let Some(at_text) = super::caret_out_of_marker(state, false) {
        return nest_list_items(&at_text, out, count);
    }
    let first = list_items(state, out)?;
    if count <= 1 {
        return Some(first);
    }
    let tr = state.update(first);
    let mut changes = tr.changes().clone();
    let mut current = tr.state();
    for _ in 1..count {
        let Some(spec) = list_items(&current, out) else { break };
        let tr = current.update(spec);
        changes = changes.compose(tr.changes());
        current = tr.state();
    }
    let spec = TransactionSpec { changes: Changes::Set(changes), ..TransactionSpec::default() }.with_selection(current.selection().clone());
    Some(structural(spec, if out { "outdent" } else { "indent" }))
}

/// The list items the main selection touches nested under their previous siblings, or moved out one level (`out`).
fn list_items(state: &EditorState, out: bool) -> Option<TransactionSpec> {
    let items = touched_items(state, &state.selection().main(), false);
    if items.is_empty() {
        return None;
    }
    Some(if out { lift_items(state, &items) } else { nest_items(state, &items) })
}

/// `edits` as one structural step, the selection mapped through them.
fn mapped(state: &EditorState, edits: Vec<Edit>, name: &'static str) -> TransactionSpec {
    let changes = ChangeSet::of(edits, state.doc().len());
    let selection = state.selection().map(changes.desc(), Assoc::After);
    structural(TransactionSpec { changes: Changes::Set(changes), ..TransactionSpec::default() }.with_selection(selection), name)
}

/// The innermost bullet on `line`: its range (indentation and spacing included) and its marker.
fn bullet_of(state: &EditorState, line: &Line) -> Option<(Range<usize>, Range<usize>)> {
    pieces(state, line).into_iter().rev().find_map(|p| match p {
        Piece::Bullet { range, marker, .. } => Some((range, marker)),
        _ => None,
    })
}

/// Nests each of `items` (first lines, in order) under its previous sibling, with everything in it. A run of
/// them nests under the sibling before the run, by that sibling's unit, and the items after the run renumber; an
/// item inside one that moves goes with it. When none has a sibling to nest under, the key is used up (T4).
fn nest_items(state: &EditorState, items: &[Line]) -> TransactionSpec {
    let doc = state.doc();
    let mut edits = Vec::new();
    let mut moved: Vec<(usize, usize)> = Vec::new();
    // Per run: the sibling it nests under, its last item, and its length.
    let mut runs: Vec<(usize, Line, i64)> = Vec::new();
    for item in items {
        if moved.iter().any(|&(first, last)| first < item.number && item.number <= last) {
            continue;
        }
        let Some((range, marker)) = bullet_of(state, item) else { continue };
        let column = marker.start - item.from;
        let mut sibling = previous_sibling(state, item, column);
        while let Some(s) = sibling
            && items.contains(&s)
        {
            sibling = previous_sibling(state, &s, column);
        }
        // The list's first item: nothing to nest under.
        let Some(sibling) = sibling else { continue };
        let unit = indent_unit(state, &sibling, column);
        let last = item_last_line(state, item);
        let quote_len = range.start - item.from;
        for n in item.number..=last.number {
            let l = doc.line(n);
            if crate::syntax::is_blank_line(&line_text(doc, &l)) {
                continue;
            }
            let at = if n == item.number { range.start } else { (l.from + quote_len).min(l.to) };
            edits.push(Edit::insert(at, unit.as_str()));
        }
        moved.push((item.number, last.number));
        match runs.last_mut() {
            Some((under, last, len)) if *under == sibling.number => {
                *last = *item;
                *len += 1;
            }
            _ => runs.push((sibling.number, *item, 1)),
        }
    }
    if edits.is_empty() {
        return TransactionSpec::default();
    }
    for (_, last, len) in &runs {
        if let Some((range, marker)) = bullet_of(state, last) {
            edits.extend(renumber_after(state, last, &range, &marker, -*len));
        }
    }
    mapped(state, edits, "indent")
}

/// Moves each of `items` (first lines, in order) out to its parent's level, with everything in it; an ordered
/// one takes the number after its parent's, the k-th moved out of one parent the parent's plus k, and the
/// contiguous ordered siblings after it at that level number on. An item inside one that moves goes with it.
/// When all are top-level, nothing changes (T9).
fn lift_items(state: &EditorState, items: &[Line]) -> TransactionSpec {
    let doc = state.doc();
    let mut edits = Vec::new();
    // Per moved item: its first and last line numbers.
    let mut moved: Vec<(usize, usize)> = Vec::new();
    // Per parent that ordered items moved out of: its line number, its bullet's column, the number the next
    // sibling at its level takes, and the last line moved there.
    let mut parents: Vec<(usize, usize, i64, usize)> = Vec::new();
    for item in items {
        if moved.iter().any(|&(first, last)| first < item.number && item.number <= last) {
            continue;
        }
        let Some((range, marker)) = bullet_of(state, item) else { continue };
        let Some((parent, Piece::Bullet { marker: pm, .. })) = parent_line(state, item, marker.start) else { continue };
        let parent_column = pm.start - parent.from;
        let shift = (marker.start - item.from) - parent_column;
        let last = item_last_line(state, item);
        let quote_len = range.start - item.from;
        for n in item.number..=last.number {
            let l = doc.line(n);
            let at = (l.from + quote_len).min(l.to);
            let text = doc.slice_to_string(at..l.to);
            let removable = text.bytes().take(shift).take_while(|b| *b == b' ' || *b == b'\t').count();
            if removable > 0 {
                edits.push(Edit::delete(at..at + removable));
            }
        }
        let digits = doc.slice_to_string(marker.clone()).chars().take_while(char::is_ascii_digit).count();
        if digits > 0 {
            let number = match parents.iter_mut().find(|p| p.0 == parent.number) {
                Some(p) => {
                    p.3 = last.number;
                    p.2 += 1;
                    p.2 - 1
                }
                None => {
                    let parent_number: i64 = doc.slice_to_string(pm.clone()).chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
                    parents.push((parent.number, parent_column, parent_number + 2, last.number));
                    parent_number + 1
                }
            };
            edits.push(Edit::replace(marker.start..marker.start + digits, number.to_string().as_str()));
        }
        moved.push((item.number, last.number));
    }
    if moved.is_empty() {
        return TransactionSpec::default();
    }
    for &(_, column, next, last) in &parents {
        edits.extend(renumber_from(state, last + 1, column, next));
    }
    mapped(state, edits, "outdent")
}

/// Where Tab and Shift-Tab indent `line` outside list items, by what, and how many spaces Shift-Tab takes off at
/// most: a code line at its text start by its block's unit (D17), any other line after its quote markers by a
/// tab, two spaces at most. `None` for a line with no text or a fence line.
fn line_indent(state: &EditorState, line: &Line) -> Option<(usize, String, usize)> {
    let doc = state.doc();
    let start = content_start(state, line);
    if crate::syntax::is_blank_line(&doc.slice_to_string(start..line.to)) || is_fence_line(state, line) {
        return None;
    }
    if let Some((NodeKind::Code { .. }, code)) = leaf_at(state, start) {
        let unit = code_unit(state, &code);
        let spaces = if unit == "\t" { 4 } else { unit.len() };
        return Some((start, unit, spaces));
    }
    let at = pieces(state, line)
        .iter()
        .rev()
        .find_map(|p| match p {
            Piece::Quote(r) => Some(r.end),
            _ => None,
        })
        .unwrap_or(line.from);
    Some((at, "\t".to_string(), 2))
}

/// Whether `line` holds a code fence.
fn is_fence_line(state: &EditorState, line: &Line) -> bool {
    block_at(state, line.from).is_some_and(|(start, block)| {
        block.spans().iter().any(|s| s.kind == SpanKind::Marker(MarkerKind::Fence) && (line.from..=line.to).contains(&(start + s.range.start)))
    })
}

/// The indent unit of the code block at `code` (D17): a tab if its lines indent with tabs, else the smallest run
/// of spaces they indent by, else four spaces. Indentation counts from each line's text start, fences left out.
fn code_unit(state: &EditorState, code: &Range<usize>) -> String {
    let doc = state.doc();
    let (first, last) = (doc.line_at(code.start).number, doc.line_at(code.end.saturating_sub(1).max(code.start)).number);
    let mut tabs = false;
    let mut least: Option<usize> = None;
    for n in first..=last {
        let line = doc.line(n);
        if is_fence_line(state, &line) {
            continue;
        }
        let text = doc.slice_to_string(content_start(state, &line)..line.to);
        let indent = text.len() - text.trim_start_matches([' ', '\t']).len();
        if indent == 0 || indent == text.len() {
            continue;
        }
        tabs |= text.starts_with('\t');
        least = Some(least.map_or(indent, |l| l.min(indent)));
    }
    if tabs { "\t".to_string() } else { " ".repeat(least.unwrap_or(4).min(8)) }
}

/// The previous item of the same list as the item at `line` (bullet at `column`), if any.
fn previous_sibling(state: &EditorState, line: &Line, column: usize) -> Option<Line> {
    let doc = state.doc();
    let mut n = line.number;
    while n > 0 {
        n -= 1;
        let above = doc.line(n);
        match pieces(state, &above).iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
            Some(Piece::Bullet { marker, .. }) if marker.start - above.from == column => return Some(above),
            Some(Piece::Bullet { marker, .. }) if marker.start - above.from < column => return None,
            _ => {
                let text = line_text(doc, &above);
                if !crate::syntax::is_blank_line(&text) && content_start(state, &above) == above.from {
                    return None;
                }
            }
        }
    }
    None
}

/// The indentation that nests an item under `sibling` (whose bullet is at `column`): an existing child list's,
/// else the sibling's marker width with its spacing (`- ` 2, `1. ` 3), or a tab where the list uses tabs.
fn indent_unit(state: &EditorState, sibling: &Line, column: usize) -> String {
    let doc = state.doc();
    // A child list already under the sibling.
    let mut n = sibling.number + 1;
    while n < doc.line_count() {
        let l = doc.line(n);
        match pieces(state, &l).iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
            Some(Piece::Bullet { marker, .. }) if marker.start - l.from > column => {
                return doc.slice_to_string(l.from + column..marker.start);
            }
            Some(Piece::Bullet { .. }) => break,
            _ => {}
        }
        n += 1;
    }
    let sibling_pieces = pieces(state, sibling);
    match sibling_pieces.iter().rev().find(|p| matches!(p, Piece::Bullet { .. })) {
        Some(Piece::Bullet { range, marker, task }) => {
            let indent = doc.slice_to_string(range.start..marker.start);
            if indent.contains('\t') {
                return "\t".to_string();
            }
            let width = task.as_ref().map_or(range.end, |t| t.start) - marker.start;
            " ".repeat(width.max(2))
        }
        _ => "  ".to_string(),
    }
}
