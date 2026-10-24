//! Pasting several lines into a list item or a quote (Typora row 56, `research/editor-core/e5/fold-source.md`
//! §3.2). Each pasted line break continues the container as ⇧⏎ does, and pasted list items become siblings of
//! the caret's item with the first one's marker dropped (MarkText's rule): `- ‸` + `- a\n- b` gives `- a\n- b`.
//! The paste replaces the selection and nothing else (I1): the items after it keep their numbers.

use std::collections::HashMap;
use std::ops::Range;

use super::{Piece, continuation, item_first_line, leaf_at, next_bullet, pieces, trimmed};
use crate::change::{ChangeSet, Edit};
use crate::commands::{content_start, line_break_at, line_text};
use crate::selection::Selection;
use crate::state::EditorState;
use crate::syntax::{MarkerKind, NodeKind, SpanKind, Syntax, is_blank_line};
use crate::text::Text;
use crate::transaction::{Changes, TransactionSpec};

/// The list item holding the caret, as its pasted siblings are written.
struct Item {
    /// The containers around the item, as a line inside them continues them.
    outer: String,
    /// The item's bullet: indentation through spacing, without its task box.
    range: Range<usize>,
    marker: Range<usize>,
    /// The first pasted item's task box is kept (it becomes this item's): the item has none and the caret is at
    /// its text's start.
    keeps_box: bool,
}

/// A pasted line's own list bullet, in bytes from the line's start.
#[derive(Clone, Copy)]
struct Bullet {
    /// Where the marker is.
    column: usize,
    /// Where the item's text starts: after the marker's spacing, at its task box if it has one.
    text: usize,
    /// After the task box (and the space after it), or `text`.
    after_box: usize,
}

/// Each line's bullet, for the lines of `doc` that start with one (after spacing only, so not inside a quote),
/// from one parse and one pass over its spans.
fn bullets(doc: &Text) -> Vec<Option<Bullet>> {
    let syntax = Syntax::parse(doc);
    let mut out: Vec<Option<Bullet>> = vec![None; doc.line_count()];
    for (start, block) in syntax.blocks() {
        let boxes: HashMap<usize, usize> = block
            .spans()
            .iter()
            .filter(|s| matches!(s.kind, SpanKind::TaskMarker { .. }))
            .map(|s| (start + s.range.start, start + s.range.end))
            .collect();
        for span in block.spans().iter().filter(|s| s.kind == SpanKind::Marker(MarkerKind::ListBullet)) {
            let (marker_start, marker_end) = (start + span.range.start, start + span.range.end);
            let line = doc.line_at(marker_start);
            let column = marker_start - line.from;
            if out[line.number].is_some_and(|b| b.column <= column) || !doc.slice_to_string(line.from..marker_start).bytes().all(|b| matches!(b, b' ' | b'\t')) {
                continue;
            }
            let mut text = marker_end;
            while text < line.to && matches!(doc.byte(text), b' ' | b'\t') {
                text += 1;
            }
            let after_box = boxes.get(&text).map_or(text, |&end| if end < line.to && doc.byte(end) == b' ' { end + 1 } else { end });
            out[line.number] = Some(Bullet { column, text: text - line.from, after_box: after_box - line.from });
        }
    }
    out
}

/// `text` pasted at the selection when it has more than one line and the caret's line is in a list item or a
/// quote; `text` is cleaned already, its line breaks the document's own (`inline::clean_paste`). In code there,
/// lines only continue the containers. `None` otherwise, and in HTML or a table, where the text goes in as it
/// is. The caret ends after the paste.
pub(crate) fn paste_lines(state: &EditorState, text: &str) -> Option<TransactionSpec> {
    if state.config().read_only || state.selection().ranges().len() != 1 || !text.contains(['\n', '\r']) {
        return None;
    }
    let range = state.selection().main();
    if !range.is_empty() {
        // The selection goes first; then the rule applies at the caret, as Enter does it.
        let deleted = state.update(TransactionSpec::edits([Edit::delete(range.from()..range.to())]).with_selection(Selection::cursor(range.from())));
        let next = deleted.state();
        let rest = paste_lines(&next, text)?;
        let changes = deleted.changes().compose(&match &rest.changes {
            Changes::Set(set) => set.clone(),
            Changes::Edits(edits) => ChangeSet::of(edits.clone(), next.doc().len()),
        });
        return Some(TransactionSpec { changes: Changes::Set(changes), ..rest });
    }
    let doc = state.doc();
    let pos = range.head();
    let line = doc.line_at(pos);
    let here = pieces(state, &line);
    let start = content_start(state, &line);
    let leaf = leaf_at(state, pos);
    if here.is_empty() || pos < start || matches!(leaf, Some((NodeKind::Html | NodeKind::Table, _))) {
        return None;
    }
    // In code, each line continues the containers and is otherwise the code's own.
    let in_code = matches!(leaf, Some((NodeKind::Code { .. }, _)));
    let lb = line_break_at(doc, pos);
    let cont = continuation(doc, &here);
    // Siblings only when the caret's innermost container is the item (not a quote inside it), outside code. A
    // bullet on the caret's line is its item's (the parse's item can end before an empty item's spacing).
    let item_line = if here.iter().any(|p| matches!(p, Piece::Bullet { .. })) { Some(line) } else { item_first_line(state, pos) };
    let item = item_line.filter(|_| !in_code).and_then(|item_line| {
        let item_pieces = pieces(state, &item_line);
        let i = item_pieces.iter().rposition(|p| matches!(p, Piece::Bullet { .. }))?;
        let Piece::Bullet { range, marker, task } = &item_pieces[i] else { return None };
        (continuation(doc, &item_pieces[..=i]) == cont).then(|| Item {
            outer: continuation(doc, &item_pieces[..i]),
            range: range.start..task.as_ref().map_or(range.end, |t| t.start),
            marker: marker.clone(),
            keeps_box: task.is_none() && item_line.number == line.number && pos == start,
        })
    });

    // The paste's own list items, when they can become siblings.
    let paste_doc = Text::from_str(text);
    let bullets = if item.is_some() { bullets(&paste_doc) } else { Vec::new() };
    let mut out = String::with_capacity(text.len());
    // What a line inside the latest pasted item starts with, and the pasted item's own content column.
    let mut content = cont.clone();
    let mut inside: Option<usize> = None;
    let mut siblings = 0;
    for n in 0..paste_doc.line_count() {
        let pasted_text = line_text(&paste_doc, &paste_doc.line(n));
        // A pasted item at the paste's top level.
        let top = bullets.get(n).copied().flatten().filter(|b| inside.is_none_or(|column| b.column < column));
        if let Some(top) = top {
            inside = Some(top.text);
        }
        if n == 0 {
            // At the caret; in an item, without its marker (and without its box unless the item takes it).
            let from = match (top, &item) {
                (Some(top), Some(item)) => if item.keeps_box { top.text } else { top.after_box },
                _ => 0,
            };
            out.push_str(&pasted_text[from..]);
            continue;
        }
        out.push_str(lb);
        let last = n + 1 == paste_doc.line_count();
        match (top, &item) {
            // Blank: the containers' markers only, no trailing spaces, unless the caret line's rest follows it.
            _ if is_blank_line(&pasted_text) => out.push_str(if last && pos < line.to { content.as_str() } else { trimmed(&content) }),
            (Some(top), Some(item)) => {
                siblings += 1;
                let bullet = next_bullet(doc, &item.range, &item.marker, &None, siblings, false);
                content = format!("{}{}", item.outer, bullet.chars().map(|c| if c == '\t' { '\t' } else { ' ' }).collect::<String>());
                out.push_str(&item.outer);
                out.push_str(&bullet);
                // The pasted box, if any, stays as it is.
                out.push_str(&pasted_text[top.text..]);
            }
            _ => {
                // Inside the pasted item: its indentation becomes the sibling's content column.
                let strip = inside.map_or(0, |column| pasted_text.bytes().take(column).take_while(|b| matches!(b, b' ' | b'\t')).count());
                out.push_str(&content);
                out.push_str(&pasted_text[strip..]);
            }
        }
    }
    let caret = pos + out.len();
    Some(TransactionSpec::edits([Edit::insert(pos, out.as_str())]).with_selection(Selection::cursor(caret)))
}
