//! The slow reference: the merge written as plainly as it can be, to check the engine against.
//!
//! Every byte ever inserted stays in one list, in document order, with the bytes either side of
//! where it was typed (its origins). A byte is in the text at a version if the edit that inserted
//! it is in that version and no edit that deleted it is. Each insert is placed among the bytes it
//! didn't see by the YjsMod rule (the ordering Eg-walker and diamond-types share, also called
//! FugueMax): text typed at one spot by writers who didn't see each other stays in whole runs,
//! ordered by [`Edit::order_key`]. No runs, no shortcuts, no replaying between versions; quadratic,
//! and meant to be obviously right rather than fast.

use std::collections::BTreeMap;

use crate::{Edit, EditId, Op, Rejected, Writer};

/// One inserted byte.
#[derive(Clone, Debug)]
struct Item {
    byte: u8,
    /// Index of the inserting edit.
    edit: usize,
    /// The byte just before it in the text it was typed into, or the start.
    origin_left: Option<usize>,
    /// The first byte after it that existed when it was typed (deleted or not), or the end.
    origin_right: Option<usize>,
}

/// A set of edit indices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Bits(Vec<u64>);

impl Bits {
    fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| (w >> (i % 64)) & 1 == 1)
    }

    fn set(&mut self, i: usize) {
        if self.0.len() <= i / 64 {
            self.0.resize(i / 64 + 1, 0);
        }
        self.0[i / 64] |= 1 << (i % 64);
    }

    fn union(&mut self, other: &Bits) {
        if self.0.len() < other.0.len() {
            self.0.resize(other.0.len(), 0);
        }
        for (w, o) in self.0.iter_mut().zip(&other.0) {
            *w |= o;
        }
    }
}

/// Edits and the text they make, at any version.
#[derive(Clone, Debug, Default)]
pub struct Reference {
    edits: Vec<Edit>,
    by_id: BTreeMap<EditId, usize>,
    next_seq: BTreeMap<Writer, u32>,
    /// Per edit: every edit in its version, itself included.
    seen: Vec<Bits>,
    items: Vec<Item>,
    /// Item indices in document order.
    order: Vec<usize>,
    /// Per item: the edits that deleted it.
    deleted_by: Vec<Vec<usize>>,
}

impl Reference {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every edit, in the order they arrived (each after its parents).
    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn contains(&self, id: &EditId) -> bool {
        self.by_id.contains_key(id)
    }

    /// Takes an edit. `Ok(false)` if exactly this edit arrived before; rejected, with nothing
    /// changed, if anything about it doesn't hold.
    pub fn add(&mut self, edit: Edit) -> Result<bool, Rejected> {
        if let Some(&i) = self.by_id.get(&edit.id) {
            return if self.edits[i] == edit {
                Ok(false)
            } else {
                Err(Rejected::Conflicting(edit.id))
            };
        }
        let id = edit.id.clone();
        if !id.writer.is_valid() {
            return Err(Rejected::BadWriter(id.writer));
        }
        let expected = self.next_seq.get(&id.writer).copied().unwrap_or(0);
        if id.seq != expected {
            return Err(Rejected::OutOfOrder { id, expected });
        }
        let mut parents = Vec::with_capacity(edit.parents.len());
        for p in &edit.parents {
            let &pi = self
                .by_id
                .get(p)
                .ok_or_else(|| Rejected::UnknownParent(p.clone()))?;
            parents.push(pi);
        }
        if edit.parents.windows(2).any(|w| w[0] > w[1]) {
            return Err(Rejected::UnsortedParents(id));
        }
        let mut seen = Bits::default();
        for (n, &pi) in parents.iter().enumerate() {
            let implied = parents
                .iter()
                .enumerate()
                .any(|(m, &other)| m != n && (other == pi || self.seen[other].has(pi)));
            if implied {
                return Err(Rejected::RedundantParent(self.edits[pi].id.clone()));
            }
            seen.union(&self.seen[pi]);
        }
        if expected > 0 {
            let previous = &self.by_id[&EditId::new(&id.writer, expected - 1)];
            if !seen.has(*previous) {
                return Err(Rejected::OwnEditNotSeen(id));
            }
        }
        let visible = self.visible(&seen);
        let boundary = |at: usize| {
            at == visible.len() || !is_continuation(self.items[self.order[visible[at]]].byte)
        };
        match &edit.op {
            Op::Insert { at, text } => {
                if text.is_empty() {
                    return Err(Rejected::Empty(id));
                }
                if *at > visible.len() {
                    return Err(Rejected::OutOfRange(id));
                }
                if !boundary(*at) {
                    return Err(Rejected::NotCharBoundary(id));
                }
            }
            Op::Delete { at, text } => {
                if text.is_empty() {
                    return Err(Rejected::Empty(id));
                }
                let end = at
                    .checked_add(text.len())
                    .filter(|end| *end <= visible.len());
                let Some(end) = end else {
                    return Err(Rejected::OutOfRange(id));
                };
                if !boundary(*at) || !boundary(end) {
                    return Err(Rejected::NotCharBoundary(id));
                }
                let there = visible[*at..end]
                    .iter()
                    .map(|&p| self.items[self.order[p]].byte);
                if !there.eq(text.bytes()) {
                    return Err(Rejected::DeletedTextDiffers(id));
                }
            }
        }

        // Everything holds: take it.
        let e = self.edits.len();
        match &edit.op {
            Op::Insert { at, text } => {
                let (mut left, start) = match at {
                    0 => (None, 0),
                    at => {
                        let p = visible[at - 1];
                        (Some(self.order[p]), p + 1)
                    }
                };
                // The first byte after the spot that existed when this was typed.
                let right = (start..self.order.len())
                    .find(|&i| seen.has(self.items[self.order[i]].edit))
                    .map(|i| self.order[i]);
                for &byte in text.as_bytes() {
                    let item = self.items.len();
                    self.items.push(Item {
                        byte,
                        edit: e,
                        origin_left: left,
                        origin_right: right,
                    });
                    self.deleted_by.push(Vec::new());
                    self.integrate(item, &edit);
                    left = Some(item);
                }
            }
            Op::Delete { at, text } => {
                for &p in &visible[*at..at + text.len()] {
                    self.deleted_by[self.order[p]].push(e);
                }
            }
        }
        seen.set(e);
        self.seen.push(seen);
        self.by_id.insert(id.clone(), e);
        self.next_seq.insert(id.writer.clone(), expected + 1);
        self.edits.push(edit);
        Ok(true)
    }

    /// Places a new item among the ones its edit didn't see (YjsMod).
    fn integrate(&mut self, item: usize, edit: &Edit) {
        let position = |order: &[usize], item: Option<usize>| {
            item.map(|it| {
                order
                    .iter()
                    .position(|&x| x == it)
                    .expect("an origin is in the list")
            })
        };
        let left = position(&self.order, self.items[item].origin_left).map_or(-1, |p| p as isize);
        let right =
            position(&self.order, self.items[item].origin_right).unwrap_or(self.order.len());
        let start = (left + 1) as usize;
        let mut dest = start;
        let mut scanning = false;
        let mut i = start;
        loop {
            if !scanning {
                dest = i;
            }
            if i == self.order.len() || i == right {
                break;
            }
            let other = self.order[i];
            let oleft =
                position(&self.order, self.items[other].origin_left).map_or(-1, |p| p as isize);
            let oright =
                position(&self.order, self.items[other].origin_right).unwrap_or(self.order.len());
            let other_edit = &self.edits[self.items[other].edit];
            if oleft < left
                || (oleft == left && oright == right && edit.order_key() < other_edit.order_key())
            {
                break;
            }
            if oleft == left {
                scanning = oright < right;
            }
            i += 1;
        }
        self.order.insert(dest, item);
    }

    /// Positions in `order` of the bytes in the text at the version `seen`.
    fn visible(&self, seen: &Bits) -> Vec<usize> {
        (0..self.order.len())
            .filter(|&p| {
                let item = self.order[p];
                seen.has(self.items[item].edit)
                    && !self.deleted_by[item].iter().any(|&d| seen.has(d))
            })
            .collect()
    }

    fn text_seen(&self, seen: &Bits) -> String {
        let bytes = self
            .visible(seen)
            .into_iter()
            .map(|p| self.items[self.order[p]].byte)
            .collect();
        String::from_utf8(bytes).expect("the text at every version is UTF-8")
    }

    /// The edits no other edit came after, sorted (the spelling parents use).
    pub fn heads(&self) -> Vec<EditId> {
        let mut named = vec![false; self.edits.len()];
        for edit in &self.edits {
            for p in &edit.parents {
                named[self.by_id[p]] = true;
            }
        }
        let mut heads: Vec<EditId> = self
            .edits
            .iter()
            .zip(named)
            .filter(|(_, named)| !named)
            .map(|(edit, _)| edit.id.clone())
            .collect();
        heads.sort();
        heads
    }

    /// The text with every edit in.
    pub fn text(&self) -> String {
        let mut seen = Bits::default();
        for e in 0..self.edits.len() {
            seen.set(e);
        }
        self.text_seen(&seen)
    }

    /// The text at the version made of `version` and everything before it.
    pub fn text_at(&self, version: &[EditId]) -> Result<String, Rejected> {
        let mut seen = Bits::default();
        for id in version {
            let &i = self
                .by_id
                .get(id)
                .ok_or_else(|| Rejected::UnknownParent(id.clone()))?;
            seen.union(&self.seen[i]);
        }
        Ok(self.text_seen(&seen))
    }

    /// Pairs (run, intruder) where bytes of `intruder` sit between the first and last byte `run`
    /// inserted though `intruder` didn't see `run`. Text typed in one go is only ever split by
    /// edits made after it, so this is empty.
    pub fn split_runs(&self) -> Vec<(EditId, EditId)> {
        let mut found = Vec::new();
        for (e, edit) in self.edits.iter().enumerate() {
            if !matches!(edit.op, Op::Insert { .. }) {
                continue;
            }
            let at: Vec<usize> = (0..self.order.len())
                .filter(|&p| self.items[self.order[p]].edit == e)
                .collect();
            let (Some(&first), Some(&last)) = (at.first(), at.last()) else {
                continue;
            };
            for p in first..=last {
                let other = self.items[self.order[p]].edit;
                if other != e && !self.seen[other].has(e) {
                    found.push((edit.id.clone(), self.edits[other].id.clone()));
                }
            }
        }
        found
    }
}

fn is_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(writer: &str, seq: u32, parents: &[(&str, u32)], time: u64, op: Op) -> Edit {
        Edit {
            id: EditId::new(&Writer::new(writer), seq),
            parents: parents
                .iter()
                .map(|(w, s)| EditId::new(&Writer::new(w), *s))
                .collect(),
            time,
            op,
        }
    }

    fn ins(at: usize, text: &str) -> Op {
        Op::Insert {
            at,
            text: text.into(),
        }
    }

    #[test]
    fn concurrent_appends_keep_whole_runs_earlier_first() {
        let mut doc = Reference::new();
        doc.add(edit("mac", 0, &[], 1, ins(0, "day: "))).unwrap();
        // The iPhone wrote later by its clock, so its passage comes second.
        doc.add(edit("phone", 0, &[("mac", 0)], 20, ins(5, "apples")))
            .unwrap();
        doc.add(edit("mac", 1, &[("mac", 0)], 10, ins(5, "pears")))
            .unwrap();
        assert_eq!(doc.text(), "day: pearsapples");
        assert!(doc.split_runs().is_empty());
    }

    #[test]
    fn an_edit_means_what_its_writer_saw() {
        let mut doc = Reference::new();
        doc.add(edit("a", 0, &[], 1, ins(0, "hello world")))
            .unwrap();
        doc.add(edit("b", 0, &[("a", 0)], 2, del(0, "hello ")))
            .unwrap();
        // Typed after "hello " by a writer who hadn't seen it deleted.
        doc.add(edit("a", 1, &[("a", 0)], 3, ins(6, "big ")))
            .unwrap();
        assert_eq!(doc.text(), "big world");
        assert_eq!(
            doc.text_at(&[EditId::new(&Writer::new("a"), 1)]).unwrap(),
            "hello big world"
        );
    }

    fn del(at: usize, text: &str) -> Op {
        Op::Delete {
            at,
            text: text.into(),
        }
    }

    #[test]
    fn malformed_edits_are_rejected_and_change_nothing() {
        let mut doc = Reference::new();
        doc.add(edit("a", 0, &[], 1, ins(0, "éa"))).unwrap();
        doc.add(edit("c", 0, &[], 1, ins(0, "z"))).unwrap();
        let before = doc.text();
        let b0 = || EditId::new(&Writer::new("b"), 0);
        let cases = [
            (
                edit("a", 0, &[], 1, ins(0, "x")),
                Rejected::Conflicting(EditId::new(&Writer::new("a"), 0)),
            ),
            (
                edit("a", 2, &[("a", 0)], 1, ins(0, "x")),
                Rejected::OutOfOrder {
                    id: EditId::new(&Writer::new("a"), 2),
                    expected: 1,
                },
            ),
            (
                edit("b", 0, &[("x", 0)], 1, ins(0, "x")),
                Rejected::UnknownParent(EditId::new(&Writer::new("x"), 0)),
            ),
            (
                edit("b", 0, &[("c", 0), ("a", 0)], 1, ins(0, "x")),
                Rejected::UnsortedParents(b0()),
            ),
            (
                edit("b", 0, &[("a", 0), ("a", 0)], 1, ins(0, "x")),
                Rejected::RedundantParent(EditId::new(&Writer::new("a"), 0)),
            ),
            (
                edit("a", 1, &[], 1, ins(0, "x")),
                Rejected::OwnEditNotSeen(EditId::new(&Writer::new("a"), 1)),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, ins(0, "")),
                Rejected::Empty(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, del(0, "")),
                Rejected::Empty(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, ins(4, "x")),
                Rejected::OutOfRange(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, del(2, "ab")),
                Rejected::OutOfRange(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, ins(1, "x")),
                Rejected::NotCharBoundary(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, del(1, "x")),
                Rejected::NotCharBoundary(b0()),
            ),
            (
                edit("b", 0, &[("a", 0)], 1, del(2, "b")),
                Rejected::DeletedTextDiffers(b0()),
            ),
            (
                edit("", 0, &[], 1, ins(0, "x")),
                Rejected::BadWriter(Writer::new("")),
            ),
        ];
        for (bad, why) in cases {
            assert_eq!(doc.add(bad), Err(why.clone()), "{why}");
            assert_eq!(doc.text(), before, "{why}: nothing changed");
        }
        assert_eq!(
            doc.add(edit("a", 0, &[], 1, ins(0, "éa"))),
            Ok(false),
            "a resend is a no-op"
        );
    }
}
