//! Every edit a document has taken, in the order they arrived (each after its parents), with what
//! the merge needs to find its way through them: parents as indices, each writer's edits by
//! sequence number, where each insert's bytes are numbered, and which versions are critical.

use std::collections::{BTreeMap, BinaryHeap};

use crate::{Edit, EditId, Op, Rejected, Writer};

/// An edit's index in arrival order. Parents always have smaller indices.
pub(crate) type Lv = usize;

/// Item ids at and above this are the placeholder's (the text at a critical version); inserted
/// bytes are numbered below it.
pub(crate) const PLACEHOLDER: u32 = 1 << 31;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub edit: Edit,
    /// Sorted ascending.
    pub parents: Vec<Lv>,
    /// The id of an insert's first byte; its bytes are numbered on from there.
    pub items: u32,
    /// After this edit, in arrival order, it's the only head: everything before it is in its
    /// version.
    pub single: bool,
    /// The text's length at this edit's version, kept for edits that were `single` when merged:
    /// a merge can start from there without the text itself.
    pub len_after: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Oplog {
    pub entries: Vec<Entry>,
    by_writer: BTreeMap<Writer, Vec<Lv>>,
    pub heads: Vec<Lv>,
    next_item: u32,
    /// The inserts, in arrival order (so by `items`), to find a byte by its id.
    inserts: Vec<Lv>,
}

/// Where to roll back to if a batch is refused.
pub(crate) struct Mark {
    pub len: usize,
    heads: Vec<Lv>,
    next_item: u32,
}

impl Oplog {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn lv(&self, id: &EditId) -> Option<Lv> {
        self.by_writer
            .get(&id.writer)?
            .get(id.seq as usize)
            .copied()
    }

    pub fn next_seq(&self, writer: &Writer) -> u32 {
        self.by_writer.get(writer).map_or(0, |lvs| lvs.len() as u32)
    }

    pub fn mark(&self) -> Mark {
        Mark {
            len: self.entries.len(),
            heads: self.heads.clone(),
            next_item: self.next_item,
        }
    }

    pub fn rollback(&mut self, mark: Mark) {
        while self.entries.len() > mark.len {
            let entry = self.entries.pop().expect("longer than the mark");
            let lvs = self
                .by_writer
                .get_mut(&entry.edit.id.writer)
                .expect("its writer");
            lvs.pop();
            if lvs.is_empty() {
                self.by_writer.remove(&entry.edit.id.writer);
            }
            if self.inserts.last() == Some(&self.entries.len()) {
                self.inserts.pop();
            }
        }
        self.heads = mark.heads;
        self.next_item = mark.next_item;
    }

    /// Checks everything about an edit that doesn't need the text, in the reference's order.
    /// `Ok(None)` if exactly this edit is already here.
    pub fn check(&self, edit: &Edit) -> Result<Option<Vec<Lv>>, Rejected> {
        if let Some(lv) = self.lv(&edit.id) {
            return if self.entries[lv].edit == *edit {
                Ok(None)
            } else {
                Err(Rejected::Conflicting(edit.id.clone()))
            };
        }
        let id = &edit.id;
        if !id.writer.is_valid() {
            return Err(Rejected::BadWriter(id.writer.clone()));
        }
        let expected = self.next_seq(&id.writer);
        if id.seq != expected {
            return Err(Rejected::OutOfOrder {
                id: id.clone(),
                expected,
            });
        }
        let mut parents = Vec::with_capacity(edit.parents.len());
        for p in &edit.parents {
            parents.push(
                self.lv(p)
                    .ok_or_else(|| Rejected::UnknownParent(p.clone()))?,
            );
        }
        if edit.parents.windows(2).any(|w| w[0] > w[1]) {
            return Err(Rejected::UnsortedParents(id.clone()));
        }
        for (n, &p) in parents.iter().enumerate() {
            let implied = parents
                .iter()
                .enumerate()
                .any(|(m, &other)| m != n && (other == p || self.contains(&[other], p)));
            if implied {
                return Err(Rejected::RedundantParent(self.entries[p].edit.id.clone()));
            }
        }
        if expected > 0 {
            let previous = self.by_writer[&id.writer][expected as usize - 1];
            if !self.contains(&parents, previous) {
                return Err(Rejected::OwnEditNotSeen(id.clone()));
            }
        }
        let empty = match &edit.op {
            Op::Insert { text, .. } | Op::Delete { text, .. } => text.is_empty(),
        };
        if empty {
            return Err(Rejected::Empty(id.clone()));
        }
        if let Op::Insert { text, .. } = &edit.op
            && u64::from(self.next_item) + text.len() as u64 >= u64::from(PLACEHOLDER)
        {
            // Two billion bytes inserted into one document: past what the numbering holds.
            return Err(Rejected::OutOfRange(id.clone()));
        }
        parents.sort_unstable();
        Ok(Some(parents))
    }

    /// Appends a checked edit.
    pub fn push(&mut self, edit: Edit, parents: Vec<Lv>) -> Lv {
        let lv = self.entries.len();
        let items = self.next_item;
        if let Op::Insert { text, .. } = &edit.op {
            self.next_item += text.len() as u32;
            self.inserts.push(lv);
        }
        self.heads.retain(|h| !parents.contains(h));
        self.heads.push(lv);
        self.by_writer
            .entry(edit.id.writer.clone())
            .or_default()
            .push(lv);
        self.entries.push(Entry {
            single: self.heads.len() == 1,
            edit,
            parents,
            items,
            len_after: None,
        });
        lv
    }

    /// The edits no other edit came after, as ids, sorted.
    pub fn head_ids(&self) -> Vec<EditId> {
        let mut ids: Vec<EditId> = self
            .heads
            .iter()
            .map(|&h| self.entries[h].edit.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Whether `target` is in the version `version` (it or one of its ancestors).
    pub fn contains(&self, version: &[Lv], target: Lv) -> bool {
        let mut queue: BinaryHeap<Lv> = version.iter().copied().filter(|&v| v >= target).collect();
        while let Some(v) = queue.pop() {
            if v == target {
                return true;
            }
            while queue.peek() == Some(&v) {
                queue.pop();
            }
            queue.extend(
                self.entries[v]
                    .parents
                    .iter()
                    .copied()
                    .filter(|&p| p >= target),
            );
        }
        false
    }

    /// Edits in `a`'s version but not `b`'s, and in `b`'s but not `a`'s.
    pub fn diff(&self, a: &[Lv], b: &[Lv]) -> (Vec<Lv>, Vec<Lv>) {
        const A: u8 = 1;
        const B: u8 = 2;
        let mut queue: BinaryHeap<(Lv, u8)> = BinaryHeap::new();
        let mut open = 0usize;
        fn push(queue: &mut BinaryHeap<(Lv, u8)>, open: &mut usize, lv: Lv, side: u8) {
            if side != A | B {
                *open += 1;
            }
            queue.push((lv, side));
        }
        for &v in a {
            push(&mut queue, &mut open, v, A);
        }
        for &v in b {
            push(&mut queue, &mut open, v, B);
        }
        let (mut only_a, mut only_b) = (Vec::new(), Vec::new());
        while open > 0 {
            let (lv, mut side) = queue.pop().expect("open entries are queued");
            if side != A | B {
                open -= 1;
            }
            while let Some(&(next, other)) = queue.peek() {
                if next != lv {
                    break;
                }
                queue.pop();
                if other != A | B {
                    open -= 1;
                }
                side |= other;
            }
            match side {
                A => only_a.push(lv),
                B => only_b.push(lv),
                _ => {}
            }
            for &p in &self.entries[lv].parents {
                push(&mut queue, &mut open, p, side);
            }
        }
        (only_a, only_b)
    }

    /// For merging the edits from `first` on into the text at the edits before it: the latest
    /// critical version before `first` (`None`: the empty document), and whether each version
    /// from there on is critical. A version is critical when it's a single edit that everything
    /// before it led to and everything after it came after: the merge can forget what came
    /// before and start from the text there.
    pub fn critical(&self, first: Lv) -> (Option<Lv>, Vec<bool>) {
        let n = self.entries.len();
        // The smallest parent of any edit after i; an edit with no parents counts as -1.
        let mut later_min = vec![i64::MAX; n + 1];
        for j in (0..n).rev() {
            let own = self.entries[j].parents.first().map_or(-1, |&p| p as i64);
            later_min[j] = later_min[j + 1].min(own);
        }
        let critical = |i: Lv| self.entries[i].single && later_min[i + 1] >= i as i64;
        let base = (0..first).rev().find(|&i| critical(i));
        let start = base.unwrap_or(0);
        (base, (start..n).map(critical).collect())
    }

    /// The insert that made the byte with this id (not the placeholder's).
    pub fn owner(&self, item: u32) -> &Entry {
        let at = self
            .inserts
            .partition_point(|&lv| self.entries[lv].items <= item)
            - 1;
        &self.entries[self.inserts[at]]
    }

    /// The byte with this item id (an inserted byte, not the placeholder's).
    pub fn byte(&self, item: u32) -> u8 {
        let entry = self.owner(item);
        match &entry.edit.op {
            Op::Insert { text, .. } => text.as_bytes()[(item - entry.items) as usize],
            Op::Delete { .. } => unreachable!("only inserts are indexed"),
        }
    }

    /// Every edit in `version`, in arrival order.
    pub fn closure(&self, version: &[Lv]) -> Vec<Lv> {
        let mut seen = vec![false; self.entries.len()];
        let mut stack: Vec<Lv> = version.to_vec();
        while let Some(v) = stack.pop() {
            if !seen[v] {
                seen[v] = true;
                stack.extend(&self.entries[v].parents);
            }
        }
        (0..self.entries.len()).filter(|&i| seen[i]).collect()
    }
}
