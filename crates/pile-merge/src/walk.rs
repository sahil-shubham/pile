//! The merge: Eg-walker (Gentle & Kleppmann, EuroSys 2025) over the oplog.
//!
//! Edits are replayed in arrival order from the latest critical version before the new ones,
//! where the text is known only by its length (the placeholder). While edits run one after
//! another they're applied directly. Where they're concurrent, a list of spans of bytes says, for
//! each byte, whether it's in the version the next edit was typed on (`state`, its *prepare*
//! version) and whether it's in the text being built (`deleted`, the *effect* version):
//! `retreat` and `advance` move the prepare version to the next edit's parents, `apply` places
//! the edit there, and the same placement in the effect version is the op to apply to the text.
//! Concurrent inserts at one spot are ordered as the reference orders them (YjsMod: origins, then
//! [`crate::Edit::order_key`]).
//!
//! Edits that were already in the text are replayed into the spans without output; the new ones
//! produce the ops. Every byte is known (from its insert, from the text, or from the delete that
//! removed it), so new edits are checked against exactly what their writer saw before anything
//! changes.

use std::collections::BTreeMap;

use vstd::prelude::*;

use crate::oplog::{Lv, Oplog, PLACEHOLDER};
use crate::{Op, Rejected};

/// Not yet inserted in the prepare version.
const NOT_YET: i32 = -1;
/// In the prepare version; above it, deleted that many times.
const INSERTED: i32 = 0;

verus! {

/// Consecutive bytes from one insert (or the placeholder) that share their state.
#[derive(Clone, Copy, Debug)]
struct Span {
    id: u32,
    len: u32,
    /// The first byte's origin; each later byte's left origin is the byte before it.
    origin_left: Option<u32>,
    origin_right: Option<u32>,
    state: i32,
    /// Deleted in the effect version.
    deleted: bool,
}

/// The left origin of a span's byte `i`.
spec fn left_of(s: Span, i: int) -> Option<u32> {
    if i == 0 {
        s.origin_left
    } else {
        Some((s.id + i - 1) as u32)
    }
}

/// Two spans, `a` then `b`, are exactly the bytes of `s`: the same ids, each byte with the same
/// origins and states.
spec fn same_bytes(s: Span, a: Span, b: Span) -> bool {
    &&& a.len + b.len == s.len
    &&& a.id == s.id
    &&& b.id == s.id + a.len
    &&& forall|i: int| 0 <= i < s.len ==> #[trigger] left_of(s, i) == if i < a.len {
        left_of(a, i)
    } else {
        left_of(b, i - a.len)
    }
    &&& a.origin_right == s.origin_right && b.origin_right == s.origin_right
    &&& a.state == s.state && b.state == s.state
    &&& a.deleted == s.deleted && b.deleted == s.deleted
}

impl Span {
    /// The part from `offset` on, leaving `self` the part before it. Proved
    /// (`scripts/check-verus.sh`): together they're exactly the bytes it was, none's id, origins
    /// or state changed. Trusted: callers split inside a span whose ids fit (`debug_assert` and
    /// debug builds' overflow checks, which every test of the merge runs with).
    fn split(&mut self, offset: u32) -> (rest: Span)
        requires
            0 < offset < old(self).len,
            old(self).id + old(self).len <= u32::MAX,
        ensures
            same_bytes(*old(self), *final(self), rest),
            final(self).len == offset,
    {
        #[cfg(not(verus_keep_ghost))]
        debug_assert!(offset > 0 && offset < self.len);
        // Injected bug: the rest's first byte takes its own id as its origin.
        #[cfg(verus_bug_split_origin)]
        let origin = self.id + offset;
        #[cfg(not(verus_bug_split_origin))]
        let origin = self.id + offset - 1;
        let rest = Span {
            id: self.id + offset,
            len: self.len - offset,
            origin_left: Some(origin),
            ..*self
        };
        self.len = offset;
        rest
    }
}

} // verus!

impl Span {
    fn end(&self) -> u32 {
        self.id + self.len
    }

    fn visible(&self) -> bool {
        self.state == INSERTED
    }
}

pub(crate) struct Merged {
    pub text: String,
    /// Turn the old text into the new one, applied in order.
    pub ops: Vec<Op>,
    /// Lengths at the versions of edits that were `single`, to keep in the oplog.
    pub lens: Vec<(Lv, usize)>,
}

struct Walk<'a> {
    log: &'a Oplog,
    /// `None` at a critical version: the text is just the placeholder.
    spans: Option<Vec<Span>>,
    /// The version the spans' `state` describes.
    prepare: Vec<Lv>,
    /// Per delete replayed in the spans: the ids it removed.
    targets: BTreeMap<Lv, Vec<(u32, u32)>>,
    /// The placeholder's bytes; `None` until known.
    placeholder: Vec<Option<u8>>,
    /// The text at the effect version once the new edits start; the old text before.
    text: String,
    effect_len: usize,
    ops: Vec<Op>,
}

/// Merges the edits from `first` on (the new ones) into `old`, the text at the version of every
/// edit before `first`. Nothing is kept unless it all succeeds.
pub(crate) fn merge(log: &Oplog, first: Lv, old: &str) -> Result<Merged, Rejected> {
    let (base, critical) = log.critical(first);
    let start = base.map_or(0, |b| b + 1);
    let crit = |lv: Option<Lv>| match lv {
        None => true,
        Some(lv) => {
            let at = lv - base.unwrap_or(0);
            critical.get(at).copied().unwrap_or(false)
        }
    };
    let effect_len = match base {
        None => 0,
        Some(b) => log.entries[b]
            .len_after
            .expect("a critical edit has its length"),
    };
    let mut walk = Walk {
        log,
        spans: None,
        prepare: base.into_iter().collect(),
        targets: BTreeMap::new(),
        placeholder: Vec::new(),
        text: old.to_string(),
        effect_len,
        ops: Vec::new(),
    };
    let mut lens = Vec::new();
    for lv in start..log.len() {
        if lv == first {
            walk.enter_output();
        }
        let output = lv >= first;
        let before = lv.checked_sub(1).filter(|&b| Some(b) >= base);
        let direct = walk.spans.is_none() && crit(before) && crit(Some(lv));
        if direct {
            walk.direct(lv, output)?;
        } else {
            if walk.spans.is_none() {
                walk.start_spans(output);
            }
            walk.move_to(lv);
            walk.apply(lv, output)?;
            if crit(Some(lv)) {
                walk.spans = None;
                walk.targets.clear();
            }
        }
        walk.prepare = vec![lv];
        if log.entries[lv].single {
            lens.push((lv, walk.effect_len));
        }
    }
    if first == log.len() {
        walk.enter_output();
    }
    debug_assert_eq!(walk.text.len(), walk.effect_len);
    Ok(Merged {
        text: walk.text,
        ops: walk.ops,
        lens,
    })
}

impl Walk<'_> {
    /// An edit typed at the version everything so far makes, that everything after builds on:
    /// applied as it is.
    fn direct(&mut self, lv: Lv, output: bool) -> Result<(), Rejected> {
        let entry = &self.log.entries[lv];
        let op = &entry.edit.op;
        if output {
            check_against(&self.text, op, &entry.edit.id)?;
            op.apply(&mut self.text);
            self.ops.push(op.clone());
        }
        match op {
            Op::Insert { text, .. } => self.effect_len += text.len(),
            Op::Delete { text, .. } => self.effect_len -= text.len(),
        }
        Ok(())
    }

    /// The spans for the text at the current (critical) version: one placeholder.
    fn start_spans(&mut self, output: bool) {
        let len = self.effect_len as u32;
        self.placeholder = if output {
            self.text.bytes().map(Some).collect()
        } else {
            vec![None; len as usize]
        };
        let mut spans = Vec::new();
        if len > 0 {
            spans.push(Span {
                id: PLACEHOLDER,
                len,
                origin_left: None,
                origin_right: None,
                state: INSERTED,
                deleted: false,
            });
        }
        self.spans = Some(spans);
    }

    /// From here on the effect version's text is the old text: every byte still in it is known.
    fn enter_output(&mut self) {
        let Some(spans) = &self.spans else {
            return;
        };
        let bytes = self.text.as_bytes();
        let mut at = 0usize;
        for span in spans {
            if span.deleted {
                continue;
            }
            if span.id >= PLACEHOLDER {
                for k in 0..span.len {
                    self.placeholder[(span.id - PLACEHOLDER + k) as usize] =
                        Some(bytes[at + k as usize]);
                }
            }
            at += span.len as usize;
        }
        debug_assert_eq!(at, self.text.len(), "the effect version is the old text");
    }

    fn byte(&self, item: u32) -> u8 {
        if item >= PLACEHOLDER {
            self.placeholder[(item - PLACEHOLDER) as usize].expect("a known placeholder byte")
        } else {
            self.log.byte(item)
        }
    }

    fn spans(&self) -> &Vec<Span> {
        self.spans.as_ref().expect("in span mode")
    }

    fn spans_mut(&mut self) -> &mut Vec<Span> {
        self.spans.as_mut().expect("in span mode")
    }

    /// Moves the prepare version to the edit's parents: every byte an edit only in the old
    /// version inserted or deleted goes back a step, every one only in the new goes forward.
    fn move_to(&mut self, lv: Lv) {
        let parents = &self.log.entries[lv].parents;
        let (back, forward) = self.log.diff(&self.prepare, parents);
        if back.is_empty() && forward.is_empty() {
            return;
        }
        // How much each id's state changes, as sorted, non-overlapping segments.
        let mut points: Vec<(u32, i32)> = Vec::new();
        for (lvs, delta) in [(back, -1), (forward, 1)] {
            for lv in lvs {
                let entry = &self.log.entries[lv];
                match &entry.edit.op {
                    Op::Insert { text, .. } => {
                        points.push((entry.items, delta));
                        points.push((entry.items + text.len() as u32, -delta));
                    }
                    Op::Delete { .. } => {
                        for &(start, len) in self.targets.get(&lv).expect("a replayed delete") {
                            points.push((start, delta));
                            points.push((start + len, -delta));
                        }
                    }
                }
            }
        }
        points.sort_unstable_by_key(|&(id, _)| id);
        let mut segments: Vec<(u32, u32, i32)> = Vec::new();
        let mut value = 0;
        for pair in points.windows(2) {
            value += pair[0].1;
            let (from, to) = (pair[0].0, pair[1].0);
            if value != 0 && from < to {
                match segments.last_mut() {
                    Some(last) if last.1 == from && last.2 == value => last.1 = to,
                    _ => segments.push((from, to, value)),
                }
            }
        }
        // One pass: each span split where a segment starts or ends inside it.
        let old = std::mem::take(self.spans_mut());
        let mut spans = Vec::with_capacity(old.len() + segments.len());
        for mut span in old {
            let mut s = segments.partition_point(|&(_, to, _)| to <= span.id);
            while let Some(&(from, to, delta)) = segments.get(s) {
                if from >= span.end() {
                    break;
                }
                if from > span.id {
                    let rest = span.split(from - span.id);
                    spans.push(span);
                    span = rest;
                }
                if to < span.end() {
                    let rest = span.split(to - span.id);
                    span.state += delta;
                    spans.push(span);
                    span = rest;
                    s += 1;
                } else {
                    span.state += delta;
                    break;
                }
            }
            spans.push(span);
        }
        *self.spans_mut() = spans;
    }

    /// Runs `f` on the spans covering ids `start..start + len`, splitting spans at the ends.
    fn each_in(&mut self, start: u32, len: u32, mut f: impl FnMut(&mut Span)) {
        let end = start + len;
        let spans = self.spans_mut();
        let mut i = 0;
        while i < spans.len() {
            let span = spans[i];
            if span.end() <= start || span.id >= end {
                i += 1;
                continue;
            }
            if span.id < start {
                let rest = spans[i].split(start - span.id);
                spans.insert(i + 1, rest);
                i += 1;
                continue;
            }
            if span.end() > end {
                let rest = spans[i].split(end - span.id);
                spans.insert(i + 1, rest);
            }
            f(&mut spans[i]);
            i += 1;
        }
    }

    /// Where the bytes in front of index `i` end, counted over all bytes in the list.
    fn global(&self, i: usize) -> u64 {
        self.spans()[..i].iter().map(|s| u64::from(s.len)).sum()
    }

    /// The index of an item over all bytes in the list.
    fn index_of(&self, item: u32) -> u64 {
        let mut at = 0u64;
        for span in self.spans() {
            if item >= span.id && item < span.end() {
                return at + u64::from(item - span.id);
            }
            at += u64::from(span.len);
        }
        unreachable!("every origin is in the list")
    }

    fn apply(&mut self, lv: Lv, output: bool) -> Result<(), Rejected> {
        let entry = &self.log.entries[lv];
        match &entry.edit.op {
            Op::Insert { at, text } => self.insert(lv, *at, text, output),
            Op::Delete { at, text } => self.delete(lv, *at, text, output),
        }
    }

    fn insert(&mut self, lv: Lv, at: usize, text: &str, output: bool) -> Result<(), Rejected> {
        let entry = &self.log.entries[lv];
        let id = &entry.edit.id;
        // The spot right after the at-th byte of the prepare version; `g` counts every byte in the
        // list before it, `effect` the effect version's.
        let (mut idx, mut effect, mut g) = (0usize, 0usize, 0u64);
        if at > 0 {
            let mut seen = 0usize;
            loop {
                let Some(&span) = self.spans().get(idx) else {
                    return Err(Rejected::OutOfRange(id.clone()));
                };
                if span.visible() && seen + span.len as usize >= at {
                    let offset = (at - seen) as u32;
                    if !span.deleted {
                        effect += offset as usize;
                    }
                    g += u64::from(offset);
                    if offset < span.len {
                        let rest = self.spans_mut()[idx].split(offset);
                        self.spans_mut().insert(idx + 1, rest);
                    }
                    idx += 1;
                    break;
                }
                if span.visible() {
                    seen += span.len as usize;
                }
                if !span.deleted {
                    effect += span.len as usize;
                }
                g += u64::from(span.len);
                idx += 1;
            }
        }
        let spans = self.spans();
        // The next byte of the prepare version must start a character.
        if output
            && let Some(next) = spans[idx..].iter().find(|s| s.visible())
            && is_continuation(self.byte(next.id))
        {
            return Err(Rejected::NotCharBoundary(id.clone()));
        }
        let origin_left = idx.checked_sub(1).map(|i| spans[i].end() - 1);
        let left = g as i64 - 1;
        // The first byte after the spot that existed when this was typed, and its place.
        let (mut right, mut origin_right) = (g, None);
        for span in &spans[idx..] {
            if span.state != NOT_YET {
                origin_right = Some(span.id);
                break;
            }
            right += u64::from(span.len);
        }
        let key = entry.edit.order_key();
        // Only needed when there are bytes this edit didn't see between its origins.
        let total = || self.global(spans.len());

        // YjsMod among the bytes this edit didn't see.
        let (mut dest, mut scanning, mut i) = (idx, false, idx);
        loop {
            if !scanning {
                dest = i;
            }
            if i == spans.len() || g == right {
                break;
            }
            let other = spans[i];
            debug_assert_eq!(
                other.state, NOT_YET,
                "only unseen bytes lie between the origins"
            );
            let oleft = other.origin_left.map_or(-1, |o| self.index_of(o) as i64);
            let oright = other.origin_right.map_or_else(total, |o| self.index_of(o));
            if oleft < left || (oleft == left && oright == right && key < self.owner_key(other.id))
            {
                break;
            }
            if oleft == left {
                scanning = oright < right;
            }
            g += u64::from(other.len);
            i += 1;
        }
        effect += spans[idx..dest]
            .iter()
            .filter(|s| !s.deleted)
            .map(|s| s.len as usize)
            .sum::<usize>();
        let span = Span {
            id: entry.items,
            len: text.len() as u32,
            origin_left,
            origin_right,
            state: INSERTED,
            deleted: false,
        };
        // Typing on from the byte before: one run, as the reference would place it byte by byte.
        let spans = self.spans_mut();
        match dest.checked_sub(1).map(|d| &mut spans[d]) {
            Some(prev)
                if prev.end() == span.id
                    && Some(prev.end() - 1) == span.origin_left
                    && prev.origin_right == span.origin_right
                    && prev.state == INSERTED
                    && !prev.deleted =>
            {
                prev.len += span.len;
            }
            _ => spans.insert(dest, span),
        }
        self.effect_len += text.len();
        if output {
            let op = Op::Insert {
                at: effect,
                text: text.to_string(),
            };
            op.apply(&mut self.text);
            self.ops.push(op);
        }
        Ok(())
    }

    /// The order key of the edit that inserted `item`.
    fn owner_key(&self, item: u32) -> (u64, &crate::Writer, u32) {
        self.log.owner(item).edit.order_key()
    }

    fn delete(&mut self, lv: Lv, at: usize, text: &str, output: bool) -> Result<(), Rejected> {
        let id = &self.log.entries[lv].edit.id;
        let spans = self.spans();
        // The at-th byte of the prepare version.
        let (mut idx, mut seen) = (0usize, 0usize);
        let start_offset = loop {
            let Some(span) = spans.get(idx) else {
                return Err(Rejected::OutOfRange(id.clone()));
            };
            if span.visible() {
                if seen + span.len as usize > at {
                    break (at - seen) as u32;
                }
                seen += span.len as usize;
            }
            idx += 1;
        };
        // The bytes it removes, in order: (span, offset, len).
        let mut pieces: Vec<(usize, u32, u32)> = Vec::new();
        let (mut left, mut j, mut offset) = (text.len(), idx, start_offset);
        while left > 0 {
            let Some(span) = spans.get(j) else {
                return Err(Rejected::OutOfRange(id.clone()));
            };
            if span.visible() {
                let take = (span.len - offset).min(left as u32);
                pieces.push((j, offset, take));
                left -= take as usize;
                offset += take;
                if offset < span.len {
                    break;
                }
            }
            j += 1;
            offset = 0;
        }
        let items =
            |&(s, from, len): &(usize, u32, u32)| (0..len).map(move |k| spans[s].id + from + k);
        if output {
            // Checked against exactly what its writer saw, before anything changes.
            let (first_span, first_from, _) = pieces[0];
            if is_continuation(self.byte(spans[first_span].id + first_from)) {
                return Err(Rejected::NotCharBoundary(id.clone()));
            }
            let (last_span, last_from, last_len) =
                *pieces.last().expect("a delete removes something");
            let after = if last_from + last_len < spans[last_span].len {
                Some(spans[last_span].id + last_from + last_len)
            } else {
                spans[last_span + 1..]
                    .iter()
                    .find(|s| s.visible())
                    .map(|s| s.id)
            };
            if after.is_some_and(|b| is_continuation(self.byte(b))) {
                return Err(Rejected::NotCharBoundary(id.clone()));
            }
            if !pieces
                .iter()
                .flat_map(items)
                .map(|item| self.byte(item))
                .eq(text.bytes())
            {
                return Err(Rejected::DeletedTextDiffers(id.clone()));
            }
        } else {
            // Replayed: the bytes it removed are how the placeholder's removed bytes are known.
            let learned: Vec<(u32, u8)> = pieces.iter().flat_map(items).zip(text.bytes()).collect();
            for (item, byte) in learned {
                if item >= PLACEHOLDER {
                    self.placeholder[(item - PLACEHOLDER) as usize] = Some(byte);
                }
            }
        }

        // Delete them in the prepare version, and in the effect version where they're still there.
        let ranges: Vec<(u32, u32)> = pieces
            .iter()
            .map(|&(s, from, len)| (self.spans()[s].id + from, len))
            .collect();
        let mut removed: Vec<(u32, u32)> = Vec::new();
        for &(start, len) in &ranges {
            self.each_in(start, len, |span| {
                span.state += 1;
                if !span.deleted {
                    span.deleted = true;
                    removed.push((span.id, span.len));
                }
            });
        }
        self.effect_len -= removed.iter().map(|&(_, len)| len as usize).sum::<usize>();
        if output {
            // Left to right: each piece's place is the bytes still there before it, which is where
            // it is once the pieces before it are gone.
            removed.sort_by_key(|&(item, _)| self.index_of(item));
            for (item, len) in removed {
                let at = self.effect_position(item);
                let bytes: Vec<u8> = (0..len).map(|k| self.byte(item + k)).collect();
                let text = String::from_utf8(bytes).expect("whole characters");
                self.text.replace_range(at..at + text.len(), "");
                match self.ops.last_mut() {
                    Some(Op::Delete {
                        at: last_at,
                        text: last,
                    }) if *last_at == at => last.push_str(&text),
                    _ => self.ops.push(Op::Delete { at, text }),
                }
            }
        }
        self.targets.insert(lv, ranges);
        Ok(())
    }

    /// Bytes not deleted in the effect version before `item`.
    fn effect_position(&self, item: u32) -> usize {
        let mut at = 0usize;
        for span in self.spans() {
            if item >= span.id && item < span.end() {
                return at;
            }
            if !span.deleted {
                at += span.len as usize;
            }
        }
        unreachable!("a removed byte is in the list")
    }
}

/// Checks an op against the text it applies to.
pub(crate) fn check_against(text: &str, op: &Op, id: &crate::EditId) -> Result<(), Rejected> {
    match op {
        Op::Insert { at, .. } => {
            if *at > text.len() {
                return Err(Rejected::OutOfRange(id.clone()));
            }
            if !text.is_char_boundary(*at) {
                return Err(Rejected::NotCharBoundary(id.clone()));
            }
        }
        Op::Delete { at, text: removed } => {
            let end = at.checked_add(removed.len()).filter(|&e| e <= text.len());
            let Some(end) = end else {
                return Err(Rejected::OutOfRange(id.clone()));
            };
            if !text.is_char_boundary(*at) || !text.is_char_boundary(end) {
                return Err(Rejected::NotCharBoundary(id.clone()));
            }
            if &text[*at..end] != removed {
                return Err(Rejected::DeletedTextDiffers(id.clone()));
            }
        }
    }
    Ok(())
}

fn is_continuation(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}
