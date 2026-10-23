//! `ChangeSet`: document changes, ported from CodeMirror 6's `state/src/change.ts` (MIT, © Marijn Haverbeke
//! and others) with byte offsets and without line-separator splitting (D3).
//!
//! A change covers the whole document as a run of sections: kept (`len`, untouched) or replaced (`len` bytes
//! of the old document become `ins` bytes). Sections are only appended through [`add_section`], which keeps
//! them canonical, and their fields are private, so a non-canonical set cannot be built.

use std::fmt;
use std::ops::Range;

use crate::text::Text;

/// Which side of a position an insertion at exactly that position goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Assoc {
    /// Stay before text inserted at the position (CM6 `assoc < 0`).
    Before,
    /// Move after text inserted at the position (CM6 `assoc >= 0`).
    After,
}

/// What [`ChangeDesc::map_pos_tracked`] reports as deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Track {
    /// A deletion across the position (not just touching it).
    Del,
    /// A deletion of the character before the position.
    Before,
    /// A deletion of the character after the position.
    After,
}

/// Whether a change touches a range: see [`ChangeDesc::touches_range`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    No,
    Yes,
    /// One change replaces the whole range and more on both sides.
    Cover,
}

/// `ins` of a kept section.
const KEEP: isize = -1;
/// `ins` of an exhausted [`SectionIter`].
const DONE: isize = -2;

/// The shape of a change without its inserted text: enough to map positions, not to apply it.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct ChangeDesc {
    /// `(len, ins)`: `len` bytes of the old document, then `KEEP` or the replacement's length.
    sections: Vec<(usize, isize)>,
}

/// One changed range, from [`ChangeSet::changes`] or [`ChangeDesc::changed_ranges`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The replaced range in the old document.
    pub from_a: usize,
    pub to_a: usize,
    /// The replacement's range in the new document.
    pub from_b: usize,
    pub to_b: usize,
    pub inserted: Text,
}

impl ChangeDesc {
    /// Length of the document before the change.
    pub fn len(&self) -> usize {
        self.sections.iter().map(|&(len, _)| len).sum()
    }

    /// Length of the document after the change.
    pub fn new_len(&self) -> usize {
        self.sections.iter().map(|&(len, ins)| if ins < 0 { len } else { ins as usize }).sum()
    }

    /// True when nothing changes.
    pub fn is_empty(&self) -> bool {
        self.sections.is_empty() || (self.sections.len() == 1 && self.sections[0].1 < 0)
    }

    /// The unchanged parts: `(pos_a, pos_b, len)`.
    pub fn gaps(&self) -> Vec<(usize, usize, usize)> {
        let mut out = Vec::new();
        let (mut pos_a, mut pos_b) = (0, 0);
        for &(len, ins) in &self.sections {
            if ins < 0 {
                out.push((pos_a, pos_b, len));
                pos_b += len;
            } else {
                pos_b += ins as usize;
            }
            pos_a += len;
        }
        out
    }

    /// The changed ranges as `(from_a, to_a, from_b, to_b)`. Adjacent changes are joined unless `individual`.
    pub fn changed_ranges(&self, individual: bool) -> Vec<(usize, usize, usize, usize)> {
        let mut out = Vec::new();
        for_each_change(self, None, individual, |from_a, to_a, from_b, to_b, _| out.push((from_a, to_a, from_b, to_b)));
        out
    }

    /// The description of the inverse change.
    pub fn inverted(&self) -> ChangeDesc {
        let sections = self.sections.iter().map(|&(len, ins)| if ins < 0 { (len, ins) } else { (ins as usize, len as isize) }).collect();
        ChangeDesc { sections }
    }

    /// The combined effect of `self` then `other`; `other` must start where `self` ends.
    pub fn compose(&self, other: &ChangeDesc) -> ChangeDesc {
        if self.is_empty() {
            other.clone()
        } else if other.is_empty() {
            self.clone()
        } else {
            compose_sets(Side::desc(self), Side::desc(other)).0
        }
    }

    /// `self` moved over `other` (both start in the same document), so it applies after `other`. With
    /// `before`, `self` is ordered first where both insert at one position.
    pub fn map(&self, other: &ChangeDesc, before: bool) -> ChangeDesc {
        if other.is_empty() { self.clone() } else { map_set(Side::desc(self), other, before).0 }
    }

    /// `pos` in the new document. `Assoc` decides insertions at `pos` and replacements around it.
    pub fn map_pos(&self, pos: usize, assoc: Assoc) -> usize {
        self.map_pos_inner(pos, assoc, None).expect("simple mapping never reports a deletion")
    }

    /// Like [`map_pos`](Self::map_pos), but `None` when `track` says the position was deleted.
    pub fn map_pos_tracked(&self, pos: usize, assoc: Assoc, track: Track) -> Option<usize> {
        self.map_pos_inner(pos, assoc, Some(track))
    }

    fn map_pos_inner(&self, pos: usize, assoc: Assoc, track: Option<Track>) -> Option<usize> {
        let (mut pos_a, mut pos_b) = (0usize, 0usize);
        for &(len, ins) in &self.sections {
            let end_a = pos_a + len;
            if ins < 0 {
                if end_a > pos {
                    return Some(pos_b + (pos - pos_a));
                }
                pos_b += len;
            } else {
                let ins = ins as usize;
                if let Some(track) = track
                    && end_a >= pos
                    && match track {
                        Track::Del => pos_a < pos && end_a > pos,
                        Track::Before => pos_a < pos,
                        Track::After => end_a > pos,
                    }
                {
                    return None;
                }
                if end_a > pos || (end_a == pos && assoc == Assoc::Before && len == 0) {
                    return Some(if pos == pos_a || assoc == Assoc::Before { pos_b } else { pos_b + ins });
                }
                pos_b += ins;
            }
            pos_a = end_a;
        }
        assert!(pos <= pos_a, "position {pos} is out of range for a change of length {pos_a}");
        Some(pos_b)
    }

    /// Whether a change touches `from..to` (inclusive of its ends).
    pub fn touches_range(&self, from: usize, to: usize) -> Touch {
        let mut pos = 0;
        for &(len, ins) in &self.sections {
            if pos > to {
                break;
            }
            let end = pos + len;
            if ins >= 0 && pos <= to && end >= from {
                return if pos < from && end > to { Touch::Cover } else { Touch::Yes };
            }
            pos = end;
        }
        Touch::No
    }

    /// Builds a description from `(len, ins)` sections as written in CM6's tests (`ins < 0` keeps).
    #[cfg(test)]
    pub(crate) fn from_sections(sections: Vec<(usize, isize)>) -> ChangeDesc {
        ChangeDesc { sections }
    }
}

impl fmt::Display for ChangeDesc {
    /// CM6's notation: `5 0:2 5` keeps 5, inserts 2, keeps 5.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, &(len, ins)) in self.sections.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            if ins >= 0 { write!(f, "{len}:{ins}")? } else { write!(f, "{len}")? }
        }
        Ok(())
    }
}

impl fmt::Debug for ChangeDesc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChangeDesc({self})")
    }
}

/// One edit, against the document the whole change starts from: `from..to` becomes `insert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub from: usize,
    pub to: usize,
    pub insert: Text,
}

impl Edit {
    pub fn insert(at: usize, text: impl Into<Text>) -> Edit {
        Edit { from: at, to: at, insert: text.into() }
    }

    pub fn delete(range: Range<usize>) -> Edit {
        Edit { from: range.start, to: range.end, insert: Text::new() }
    }

    pub fn replace(range: Range<usize>, text: impl Into<Text>) -> Edit {
        Edit { from: range.start, to: range.end, insert: text.into() }
    }
}

/// A change with its inserted text: applies to documents of exactly [`len`](Self::len) bytes.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    desc: ChangeDesc,
    /// The text of each replacing section, indexed like `desc.sections` (empty for kept ones; may be
    /// shorter than `sections`, trailing entries implied empty).
    inserted: Vec<Text>,
}

impl ChangeSet {
    /// No change to a document of `len` bytes.
    pub fn empty(len: usize) -> ChangeSet {
        ChangeSet { desc: ChangeDesc { sections: if len > 0 { vec![(len, KEEP)] } else { Vec::new() } }, inserted: Vec::new() }
    }

    /// The change made by `edits` to a document of `len` bytes. Every edit refers to that document, in any
    /// order; overlapping edits compose as if applied in order, each mapped over the ones before it.
    pub fn of(edits: impl IntoIterator<Item = Edit>, len: usize) -> ChangeSet {
        let mut sections: Vec<(usize, isize)> = Vec::new();
        let mut inserted: Vec<Text> = Vec::new();
        let mut pos = 0;
        let mut total: Option<ChangeSet> = None;

        fn flush(sections: &mut Vec<(usize, isize)>, inserted: &mut Vec<Text>, pos: &mut usize, len: usize, total: &mut Option<ChangeSet>) {
            if *pos < len {
                add_section(sections, len - *pos, KEEP, false);
            }
            let set = ChangeSet { desc: ChangeDesc { sections: std::mem::take(sections) }, inserted: std::mem::take(inserted) };
            *total = Some(match total.take() {
                Some(total) => {
                    let mapped = set.map(total.desc(), false);
                    total.compose(&mapped)
                }
                None => set,
            });
            *pos = 0;
        }

        for Edit { from, to, insert } in edits {
            assert!(from <= to && to <= len, "invalid edit {from}..{to} in a document of length {len}");
            let ins_len = insert.len();
            if from == to && ins_len == 0 {
                continue;
            }
            if from < pos {
                flush(&mut sections, &mut inserted, &mut pos, len, &mut total);
            }
            if from > pos {
                add_section(&mut sections, from - pos, KEEP, false);
            }
            add_section(&mut sections, to - from, ins_len as isize, false);
            add_insert(&mut inserted, &sections, &insert);
            pos = to;
        }
        if total.is_none() || !sections.is_empty() {
            flush(&mut sections, &mut inserted, &mut pos, len, &mut total);
        }
        total.expect("flushed at least once")
    }

    pub fn desc(&self) -> &ChangeDesc {
        &self.desc
    }

    pub fn len(&self) -> usize {
        self.desc.len()
    }

    pub fn new_len(&self) -> usize {
        self.desc.new_len()
    }

    pub fn is_empty(&self) -> bool {
        self.desc.is_empty()
    }

    /// The new document. Asserts that `doc` has the length this change was made for (D3).
    pub fn apply(&self, doc: &Text) -> Text {
        assert_eq!(self.len(), doc.len(), "applying a change set to a document of the wrong length");
        let mut doc = doc.clone();
        for_each_change(&self.desc, Some(&self.inserted), false, |from_a, to_a, from_b, _to_b, text| {
            doc = doc.replace(from_b..from_b + (to_a - from_a), text);
        });
        doc
    }

    /// The change that undoes `self`, given the document `self` applies to.
    pub fn invert(&self, doc: &Text) -> ChangeSet {
        assert_eq!(self.len(), doc.len(), "inverting a change set against a document of the wrong length");
        let mut sections = self.desc.sections.clone();
        let mut inserted = Vec::new();
        let mut pos = 0;
        for (i, section) in sections.iter_mut().enumerate() {
            let (len, ins) = *section;
            if ins >= 0 {
                *section = (ins as usize, len as isize);
                inserted.resize(i, Text::new());
                inserted.push(if len > 0 { doc.slice(pos..pos + len) } else { Text::new() });
            }
            pos += len;
        }
        ChangeSet { desc: ChangeDesc { sections }, inserted }
    }

    /// `self` then `other`, as one change. `other` must start in the document `self` produces.
    pub fn compose(&self, other: &ChangeSet) -> ChangeSet {
        if self.is_empty() {
            return other.clone();
        }
        if other.is_empty() {
            return self.clone();
        }
        let (desc, inserted) = compose_sets(Side::set(self), Side::set(other));
        ChangeSet { desc, inserted: inserted.expect("sets compose to a set") }
    }

    /// `self` moved over `other` (both start in the same document), so it applies after `other`.
    /// `a.compose(b.map(a, false))` and `b.compose(a.map(b, true))` produce the same document.
    pub fn map(&self, other: &ChangeDesc, before: bool) -> ChangeSet {
        if other.is_empty() {
            return self.clone();
        }
        let (desc, inserted) = map_set(Side::set(self), other, before);
        ChangeSet { desc, inserted: inserted.expect("a set maps to a set") }
    }

    /// The changed ranges with their text. Adjacent changes are joined unless `individual`.
    pub fn changes(&self, individual: bool) -> Vec<Change> {
        let mut out = Vec::new();
        for_each_change(&self.desc, Some(&self.inserted), individual, |from_a, to_a, from_b, to_b, text| {
            out.push(Change { from_a, to_a, from_b, to_b, inserted: text.clone() })
        });
        out
    }

    /// The change as sequential replacements, each against the document the previous ones produced: the
    /// shape of pile's edit log, `(from, to, insert)` (D3).
    pub fn iter_sequential(&self) -> Vec<(usize, usize, String)> {
        let mut out = Vec::new();
        for_each_change(&self.desc, Some(&self.inserted), false, |from_a, to_a, from_b, _to_b, text| {
            out.push((from_b, from_b + (to_a - from_a), text.to_string()))
        });
        out
    }

    /// Splits off the parts of `self` inside `ranges` (sorted, disjoint `[from, to)` pairs of the old
    /// document): returns the change with those parts suppressed, and a description of what was suppressed.
    pub(crate) fn filter(&self, ranges: &[(usize, usize)]) -> (ChangeSet, ChangeDesc) {
        let mut result_sections = Vec::new();
        let mut result_inserted = Vec::new();
        let mut filtered_sections = Vec::new();
        let mut iter = SectionIter::new(Side::set(self));
        let mut ranges = ranges.iter().copied();
        let mut pos = 0;
        'done: loop {
            let (next, end) = ranges.next().unwrap_or((usize::MAX, usize::MAX));
            while pos < next || (pos == next && iter.len == 0) {
                if iter.done() {
                    break 'done;
                }
                let len = iter.len.min(next - pos);
                add_section(&mut filtered_sections, len, KEEP, false);
                let ins = if iter.ins == KEEP { KEEP } else if iter.off == 0 { iter.ins } else { 0 };
                add_section(&mut result_sections, len, ins, false);
                if ins > 0 {
                    add_insert(&mut result_inserted, &result_sections, &iter.text());
                }
                iter.forward(len);
                pos += len;
            }
            while pos < end {
                if iter.done() {
                    break 'done;
                }
                let len = iter.len.min(end - pos);
                add_section(&mut result_sections, len, KEEP, false);
                let ins = if iter.ins == KEEP { KEEP } else if iter.off == 0 { iter.ins } else { 0 };
                add_section(&mut filtered_sections, len, ins, false);
                iter.forward(len);
                pos += len;
            }
        }
        (ChangeSet { desc: ChangeDesc { sections: result_sections }, inserted: result_inserted }, ChangeDesc { sections: filtered_sections })
    }
}

impl fmt::Debug for ChangeSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ChangeSet").field("desc", &format_args!("{}", self.desc)).field("inserted", &self.inserted).finish()
    }
}

/// Appends a section, joining it with the last one where the result means the same (`change.ts:384-391`).
fn add_section(sections: &mut Vec<(usize, isize)>, len: usize, ins: isize, force_join: bool) {
    if len == 0 && ins <= 0 {
        return;
    }
    if let Some(last) = sections.last_mut() {
        if ins <= 0 && ins == last.1 {
            last.0 += len;
            return;
        }
        if len == 0 && last.0 == 0 {
            last.1 += ins;
            return;
        }
        if force_join {
            last.0 += len;
            last.1 += ins;
            return;
        }
    }
    sections.push((len, ins));
}

/// Records `value` as the text of the last section, appending to it if that section already has text.
fn add_insert(values: &mut Vec<Text>, sections: &[(usize, isize)], value: &Text) {
    if value.is_empty() {
        return;
    }
    let index = sections.len() - 1;
    if index < values.len() {
        let last = values.last_mut().expect("index < len");
        *last = last.append(value);
    } else {
        values.resize(index, Text::new());
        values.push(value.clone());
    }
}

fn for_each_change(desc: &ChangeDesc, inserted: Option<&[Text]>, individual: bool, mut f: impl FnMut(usize, usize, usize, usize, &Text)) {
    let sections = &desc.sections;
    let (mut pos_a, mut pos_b, mut i) = (0, 0, 0);
    while i < sections.len() {
        let (mut len, mut ins) = sections[i];
        i += 1;
        if ins < 0 {
            pos_a += len;
            pos_b += len;
            continue;
        }
        let (mut end_a, mut end_b) = (pos_a, pos_b);
        let mut text = Text::new();
        loop {
            end_a += len;
            end_b += ins as usize;
            if ins > 0
                && let Some(inserted) = inserted
                && let Some(part) = inserted.get(i - 1)
            {
                text = text.append(part);
            }
            if individual || i == sections.len() || sections[i].1 < 0 {
                break;
            }
            (len, ins) = sections[i];
            i += 1;
        }
        f(pos_a, end_a, pos_b, end_b, &text);
        pos_a = end_a;
        pos_b = end_b;
    }
}

/// A set or description being walked by [`SectionIter`].
#[derive(Clone, Copy)]
struct Side<'a> {
    sections: &'a [(usize, isize)],
    inserted: Option<&'a [Text]>,
}

impl<'a> Side<'a> {
    fn desc(desc: &'a ChangeDesc) -> Side<'a> {
        Side { sections: &desc.sections, inserted: None }
    }

    fn set(set: &'a ChangeSet) -> Side<'a> {
        Side { sections: &set.desc.sections, inserted: Some(&set.inserted) }
    }
}

struct SectionIter<'a> {
    side: Side<'a>,
    i: usize,
    len: usize,
    off: usize,
    ins: isize,
}

impl<'a> SectionIter<'a> {
    fn new(side: Side<'a>) -> Self {
        let mut iter = SectionIter { side, i: 0, len: 0, off: 0, ins: 0 };
        iter.next();
        iter
    }

    fn next(&mut self) {
        if let Some(&(len, ins)) = self.side.sections.get(self.i) {
            self.i += 1;
            self.len = len;
            self.ins = ins;
        } else {
            self.len = 0;
            self.ins = DONE;
        }
        self.off = 0;
    }

    fn done(&self) -> bool {
        self.ins == DONE
    }

    /// Remaining length on the new-document side.
    fn len2(&self) -> usize {
        if self.ins < 0 { self.len } else { self.ins as usize }
    }

    fn text(&self) -> Text {
        self.side.inserted.and_then(|inserted| inserted.get(self.i - 1)).cloned().unwrap_or_default()
    }

    fn text_bit(&self, len: usize) -> Text {
        match self.side.inserted.and_then(|inserted| inserted.get(self.i - 1)) {
            Some(text) => text.slice(self.off..self.off + len),
            None => {
                assert_eq!(len, 0, "missing inserted text");
                Text::new()
            }
        }
    }

    fn forward(&mut self, len: usize) {
        if len == self.len {
            self.next();
        } else {
            self.len -= len;
            self.off += len;
        }
    }

    fn forward2(&mut self, len: usize) {
        if self.ins == KEEP {
            self.forward(len);
        } else if len as isize == self.ins {
            self.next();
        } else {
            self.ins -= len as isize;
            self.off += len;
        }
    }
}

fn map_set(set_a: Side<'_>, set_b: &ChangeDesc, before: bool) -> (ChangeDesc, Option<Vec<Text>>) {
    let mut sections = Vec::new();
    let mut insert: Option<Vec<Text>> = set_a.inserted.map(|_| Vec::new());
    let mut a = SectionIter::new(set_a);
    let mut b = SectionIter::new(Side::desc(set_b));
    // For changes in A processed piece by piece: the index of the last one whose text was inserted.
    let mut inserted: isize = -1;
    loop {
        if (a.done() && b.len > 0) || (b.done() && a.len > 0) {
            panic!("mismatched change set lengths");
        } else if a.ins == KEEP && b.ins == KEEP {
            let len = a.len.min(b.len);
            add_section(&mut sections, len, KEEP, false);
            a.forward(len);
            b.forward(len);
        } else if b.ins >= 0
            && (a.ins < 0 || inserted == a.i as isize || (a.off == 0 && (b.len < a.len || (b.len == a.len && !before))))
        {
            // A change in B comes before the next change in A: skip it, along with what in A it covers.
            let mut len = b.len;
            add_section(&mut sections, b.ins as usize, KEEP, false);
            while len > 0 {
                let piece = a.len.min(len);
                if a.ins >= 0 && inserted < a.i as isize && a.len <= piece {
                    add_section(&mut sections, 0, a.ins, false);
                    if let Some(insert) = insert.as_mut() {
                        add_insert(insert, &sections, &a.text());
                    }
                    inserted = a.i as isize;
                }
                a.forward(piece);
                len -= piece;
            }
            b.next();
        } else if a.ins >= 0 {
            // The part of A's change up to the next non-deletion change in B.
            let mut len = 0;
            let mut left = a.len;
            while left > 0 {
                if b.ins == KEEP {
                    let piece = left.min(b.len);
                    len += piece;
                    left -= piece;
                    b.forward(piece);
                } else if b.ins == 0 && b.len < left {
                    left -= b.len;
                    b.next();
                } else {
                    break;
                }
            }
            let fresh = inserted < a.i as isize;
            add_section(&mut sections, len, if fresh { a.ins } else { 0 }, false);
            if fresh && let Some(insert) = insert.as_mut() {
                add_insert(insert, &sections, &a.text());
            }
            inserted = a.i as isize;
            a.forward(a.len - left);
        } else if a.done() && b.done() {
            return (ChangeDesc { sections }, insert);
        } else {
            panic!("mismatched change set lengths");
        }
    }
}

fn compose_sets(set_a: Side<'_>, set_b: Side<'_>) -> (ChangeDesc, Option<Vec<Text>>) {
    let mut sections = Vec::new();
    let mut insert: Option<Vec<Text>> = (set_a.inserted.is_some() && set_b.inserted.is_some()).then(Vec::new);
    let mut a = SectionIter::new(set_a);
    let mut b = SectionIter::new(set_b);
    let mut open = false;
    loop {
        if a.done() && b.done() {
            return (ChangeDesc { sections }, insert);
        } else if a.ins == 0 {
            // Deletion in A.
            add_section(&mut sections, a.len, 0, open);
            a.next();
        } else if b.len == 0 && !b.done() {
            // Insertion in B.
            add_section(&mut sections, 0, b.ins, open);
            if let Some(insert) = insert.as_mut() {
                add_insert(insert, &sections, &b.text());
            }
            b.next();
        } else if a.done() || b.done() {
            panic!("mismatched change set lengths");
        } else {
            let len = a.len2().min(b.len);
            let section_len = sections.len();
            if a.ins == KEEP {
                let ins_b = if b.ins == KEEP { KEEP } else if b.off > 0 { 0 } else { b.ins };
                add_section(&mut sections, len, ins_b, open);
                if ins_b != 0 && let Some(insert) = insert.as_mut() {
                    add_insert(insert, &sections, &b.text());
                }
            } else if b.ins == KEEP {
                add_section(&mut sections, if a.off > 0 { 0 } else { a.len }, len as isize, open);
                if let Some(insert) = insert.as_mut() {
                    add_insert(insert, &sections, &a.text_bit(len));
                }
            } else {
                add_section(&mut sections, if a.off > 0 { 0 } else { a.len }, if b.off > 0 { 0 } else { b.ins }, open);
                if b.off == 0 && let Some(insert) = insert.as_mut() {
                    add_insert(insert, &sections, &b.text());
                }
            }
            open = (a.ins > len as isize || (b.ins >= 0 && b.len > len)) && (open || sections.len() > section_len);
            a.forward2(len);
            b.forward(len);
        }
    }
}

#[cfg(test)]
mod tests;
