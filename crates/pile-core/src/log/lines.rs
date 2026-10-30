//! A segment's lines: how a record is written as one, and how a segment's bytes are read back into
//! records, proved with Verus (`scripts/check-verus.sh`; `docs/research/formal/code-level.md`).
//!
//! Proved, for bytes of any length:
//! - `scan` keeps only whole lines that verified, back to back from the start, and `good_len` is
//!   where the last of them ends (`kept`); it stops only at the end, or at a line that is cut off
//!   or doesn't verify (`stops`);
//! - so for any records written whole and then any torn tail (bytes with no newline: a line cut
//!   off part way), `scan` reads back exactly those records and cuts at their end
//!   (`lemma_reads_back`; G1, G3 in `docs/PLAN-guarantees.md`);
//! - `cut`, the cut `DocLog::load` makes: what it keeps is exactly the lines of the records replay
//!   applied, ending at a newline.
//!
//! Trusted, each checked by a property test below: the codec (`axiom_codec`: what `encode` writes
//! before its newline has no newline and `decode` reads it back); that replay applies at least the
//! opening snap and no more records than there are (`cut`'s `requires`).

use vstd::prelude::*;

use super::Record;

verus! {

/// Records are opaque to the proof: only `encode` and `decode` look inside one.
#[cfg(verus_keep_ghost)]
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExRecord(Record);

pub(crate) const NL: u8 = 0x0a;

/// What `encode` writes for a record, before its newline.
pub(crate) uninterp spec fn enc(r: Record) -> Seq<u8>;

/// What `decode` makes of a line (without its newline).
pub(crate) uninterp spec fn dec(line: Seq<u8>) -> Option<Record>;

/// Trusted: a record's line has no newline in it and decodes back to the record
/// (`tests::the_codec_reads_back_what_it_writes`).
#[verifier::external_body]
pub(crate) proof fn axiom_codec(r: Record)
    ensures
        no_nl(enc(r)),
        dec(enc(r)) == Some(r),
{
}

pub(crate) open spec fn no_nl(s: Seq<u8>) -> bool {
    forall|i: int| 0 <= i < s.len() ==> s[i] != NL
}

/// A record's whole line.
pub(crate) open spec fn line(r: Record) -> Seq<u8> {
    enc(r).push(NL)
}

/// Records written whole, one after another.
pub(crate) open spec fn lines(rs: Seq<Record>) -> Seq<u8>
    decreases rs.len(),
{
    if rs.len() == 0 {
        seq![]
    } else {
        lines(rs.drop_last()) + line(rs.last())
    }
}

/// Trusted: crc32c and serde_json (`axiom_codec`).
#[verifier::external_body]
pub(crate) fn encode(record: &Record) -> (out: Vec<u8>)
    ensures
        out@ == line(*record),
{
    let json = serde_json::to_vec(record).expect("records always serialize");
    let mut line = format!("{:08x} ", crc32c::crc32c(&json)).into_bytes();
    line.extend_from_slice(&json);
    line.push(b'\n');
    line
}

/// Trusted: crc32c and serde_json (`axiom_codec`).
#[verifier::external_body]
fn decode(line: &[u8]) -> (r: Option<Record>)
    ensures
        r == dec(line@),
{
    if line.len() < 10 || line[8] != b' ' {
        return None;
    }
    let crc = u32::from_str_radix(std::str::from_utf8(&line[..8]).ok()?, 16).ok()?;
    let json = &line[9..];
    (crc32c::crc32c(json) == crc).then(|| serde_json::from_slice(json).ok())?
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Damage {
    None,
    /// The last line is incomplete or corrupt: an interrupted append.
    TornTail,
    /// A bad line with more data after it.
    Mid,
}

pub(crate) struct Scan {
    pub(crate) records: Vec<Record>,
    /// Where each record's line ends (just past its newline), so a verified prefix can be kept
    /// byte for byte.
    pub(crate) ends: Vec<usize>,
    /// Byte length of the valid prefix.
    pub(crate) good_len: usize,
    pub(crate) damage: Damage,
}

/// Where the `k`th kept line starts.
pub(crate) open spec fn start(ends: Seq<usize>, k: int) -> int {
    if k == 0 {
        0
    } else {
        ends[k - 1] as int
    }
}

/// The kept records are whole lines that verified, back to back from the start, up to `good`.
pub(crate) open spec fn kept(bytes: Seq<u8>, records: Seq<Record>, ends: Seq<usize>, good: int) -> bool {
    &&& records.len() == ends.len()
    &&& good == start(ends, ends.len() as int)
    &&& good <= bytes.len()
    &&& forall|k: int|
        0 <= k < ends.len() ==> {
            &&& start(ends, k) < #[trigger] ends[k] <= good
            &&& bytes[ends[k] - 1] == NL
            &&& no_nl(bytes.subrange(start(ends, k), ends[k] - 1))
            &&& dec(bytes.subrange(start(ends, k), ends[k] - 1)) == Some(records[k])
        }
}

/// Reading stopped at `good` only at the end, or at a line that is cut off (no newline) or doesn't
/// verify; `TornTail` when that line is the last.
pub(crate) open spec fn stops(bytes: Seq<u8>, good: int, damage: Damage) -> bool {
    match damage {
        Damage::None => good == bytes.len(),
        _ => good < bytes.len() && (
            (no_nl(bytes.subrange(good, bytes.len() as int)) && damage is TornTail)
            || exists|e: int|
                good <= e < bytes.len() && bytes[e] == NL
                && no_nl(#[trigger] bytes.subrange(good, e))
                && dec(bytes.subrange(good, e)) is None
                && (damage is TornTail <==> e + 1 == bytes.len())
        ),
    }
}

fn find_nl(bytes: &[u8], from: usize) -> (r: Option<usize>)
    requires
        from <= bytes.len(),
    ensures
        r matches Some(e) ==> from <= e < bytes.len() && bytes@[e as int] == NL && no_nl(
            bytes@.subrange(from as int, e as int),
        ),
        r is None ==> no_nl(bytes@.subrange(from as int, bytes.len() as int)),
{
    let mut i = from;
    while i < bytes.len()
        invariant
            from <= i <= bytes.len(),
            no_nl(bytes@.subrange(from as int, i as int)),
        decreases bytes.len() - i,
    {
        if bytes[i] == NL {
            return Some(i);
        }
        assert(bytes@.subrange(from as int, i + 1) =~= bytes@.subrange(from as int, i as int).push(
            bytes@[i as int],
        ));
        i += 1;
    }
    None
}

/// The records in a segment's bytes, up to the first line that is cut off or doesn't verify.
pub(crate) fn scan(bytes: &[u8]) -> (s: Scan)
    ensures
        kept(bytes@, s.records@, s.ends@, s.good_len as int),
        stops(bytes@, s.good_len as int, s.damage),
{
    let mut records: Vec<Record> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut offset: usize = 0;
    while offset < bytes.len()
        invariant
            kept(bytes@, records@, ends@, offset as int),
        decreases bytes.len() - offset,
    {
        let end = find_nl(bytes, offset);
        let decoded = match end {
            Some(e) => decode(vstd::slice::slice_subrange(bytes, offset, e)),
            None => None,
        };
        match (end, decoded) {
            (Some(e), Some(record)) => {
                let ghost k = records.len() as int;
                let ghost old_ends = ends@;
                let ghost old_records = records@;
                records.push(record);
                // Injected bug: the next line starts at the newline, not after it.
                #[cfg(not(verus_bug_scan_next_at_newline))]
                let next = e + 1;
                #[cfg(verus_bug_scan_next_at_newline)]
                let next = e;
                offset = next;
                ends.push(offset);
                proof {
                    assert(start(ends@, ends@.len() - 1) == start(old_ends, k));
                    assert forall|j: int| 0 <= j < ends@.len() implies {
                        &&& start(ends@, j) < #[trigger] ends@[j] <= offset
                        &&& bytes@[ends@[j] - 1] == NL
                        &&& no_nl(bytes@.subrange(start(ends@, j), ends@[j] - 1))
                        &&& dec(bytes@.subrange(start(ends@, j), ends@[j] - 1)) == Some(records@[j])
                    } by {
                        if j < k {
                            assert(ends@[j] == old_ends[j] && records@[j] == old_records[j]);
                            assert(start(ends@, j) == start(old_ends, j));
                        }
                    }
                }
            },
            (end, _) => {
                let is_last = match end {
                    None => true,
                    Some(e) => e + 1 >= bytes.len(),
                };
                let damage = if is_last {
                    Damage::TornTail
                } else {
                    Damage::Mid
                };
                proof {
                    if let Some(e) = end {
                        assert(no_nl(bytes@.subrange(offset as int, e as int)));
                    }
                }
                return Scan { records, ends, good_len: offset, damage };
            },
        }
    }
    Scan { records, ends, good_len: offset, damage: Damage::None }
}

proof fn lemma_lines_append(a: Seq<Record>, b: Seq<Record>)
    ensures
        lines(a + b) == lines(a) + lines(b),
    decreases b.len(),
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(lines(a) + lines(b) =~= lines(a));
    } else {
        lemma_lines_append(a, b.drop_last());
        assert((a + b).drop_last() =~= a + b.drop_last());
        assert(lines(a) + lines(b.drop_last()) + line(b.last()) =~= lines(a) + (lines(
            b.drop_last(),
        ) + line(b.last())));
    }
}

/// The bytes from record `k` on: its line, then the rest.
proof fn lemma_split(rs: Seq<Record>, k: int)
    requires
        0 <= k < rs.len(),
    ensures
        lines(rs) == lines(rs.take(k)) + line(rs[k]) + lines(rs.skip(k + 1)),
        lines(rs.take(k + 1)) == lines(rs.take(k)) + line(rs[k]),
{
    assert(rs.take(k + 1).drop_last() =~= rs.take(k));
    assert(rs =~= rs.take(k + 1) + rs.skip(k + 1));
    lemma_lines_append(rs.take(k + 1), rs.skip(k + 1));
}

/// Where record `k`'s line sits in `lines(rs) + tail`: its text from `lines(rs.take(k)).len()`,
/// then its newline, the first one from there.
proof fn lemma_line_at(rs: Seq<Record>, tail: Seq<u8>, k: int)
    requires
        0 <= k < rs.len(),
    ensures
        ({
            let bytes = lines(rs) + tail;
            let a = lines(rs.take(k)).len() as int;
            let e = a + enc(rs[k]).len();
            &&& e < lines(rs).len()
            &&& lines(rs.take(k + 1)).len() == e + 1
            &&& bytes.subrange(a, e) == enc(rs[k])
            &&& bytes[e] == NL
            &&& no_nl(bytes.subrange(a, e))
        }),
{
    let bytes = lines(rs) + tail;
    let a = lines(rs.take(k)).len() as int;
    let e = a + enc(rs[k]).len();
    lemma_split(rs, k);
    axiom_codec(rs[k]);
    assert(bytes.subrange(a, e) =~= enc(rs[k]));
    assert(bytes[e] == line(rs[k])[enc(rs[k]).len() as int]);
}

/// A newline at `x` from `a` on, in `lines(rs) + tail`, with none between: it's the newline of
/// record `k`'s line.
proof fn lemma_first_nl(rs: Seq<Record>, tail: Seq<u8>, k: int, x: int)
    requires
        0 <= k < rs.len(),
        lines(rs.take(k)).len() <= x < (lines(rs) + tail).len(),
        (lines(rs) + tail)[x] == NL,
        no_nl((lines(rs) + tail).subrange(lines(rs.take(k)).len() as int, x)),
    ensures
        x == lines(rs.take(k)).len() + enc(rs[k]).len(),
{
    let bytes = lines(rs) + tail;
    let a = lines(rs.take(k)).len() as int;
    let e = a + enc(rs[k]).len();
    lemma_line_at(rs, tail, k);
    if x < e {
        assert(bytes.subrange(a, e)[x - a] == bytes[x]);
    } else if x > e {
        assert(bytes.subrange(a, x)[e - a] == bytes[e]);
    }
}

/// The kept lines up to `k` are the first `k` records' lines.
proof fn lemma_prefix(
    bytes: Seq<u8>,
    records: Seq<Record>,
    ends: Seq<usize>,
    good: int,
    rs: Seq<Record>,
    tail: Seq<u8>,
    k: int,
)
    requires
        kept(bytes, records, ends, good),
        bytes == lines(rs) + tail,
        0 <= k <= records.len(),
        k <= rs.len(),
    ensures
        start(ends, k) == lines(rs.take(k)).len(),
        records.take(k) == rs.take(k),
    decreases k,
{
    if k == 0 {
        assert(records.take(0) =~= rs.take(0));
        assert(lines(rs.take(0)) =~= seq![]);
    } else {
        let j = k - 1;
        lemma_prefix(bytes, records, ends, good, rs, tail, j);
        lemma_line_at(rs, tail, j);
        let a = start(ends, j);
        assert(bytes[ends[j] - 1] == NL);
        assert(no_nl(bytes.subrange(a, ends[j] - 1)));
        lemma_first_nl(rs, tail, j, ends[j] - 1);
        axiom_codec(rs[j]);
        assert(dec(bytes.subrange(a, ends[j] - 1)) == Some(records[j]));
        assert(records[j] == rs[j]);
        assert(records.take(k) =~= records.take(j).push(records[j]));
        assert(rs.take(k) =~= rs.take(j).push(rs[j]));
    }
}

/// No line is kept past the records written: the next would end at a newline in the tail.
proof fn lemma_no_more(
    bytes: Seq<u8>,
    records: Seq<Record>,
    ends: Seq<usize>,
    good: int,
    rs: Seq<Record>,
    tail: Seq<u8>,
)
    requires
        kept(bytes, records, ends, good),
        bytes == lines(rs) + tail,
        no_nl(tail),
    ensures
        records.len() <= rs.len(),
{
    let m = rs.len() as int;
    if records.len() > m {
        lemma_prefix(bytes, records, ends, good, rs, tail, m);
        assert(rs.take(m) =~= rs);
        assert(start(ends, m) < ends[m] <= good);
        assert(bytes[ends[m] - 1] == tail[ends[m] - 1 - lines(rs).len()]);
    }
}

/// Reading doesn't stop before the last record written: its next line is whole and verifies.
proof fn lemma_no_fewer(
    bytes: Seq<u8>,
    records: Seq<Record>,
    ends: Seq<usize>,
    good: int,
    damage: Damage,
    rs: Seq<Record>,
    tail: Seq<u8>,
)
    requires
        kept(bytes, records, ends, good),
        stops(bytes, good, damage),
        bytes == lines(rs) + tail,
    ensures
        records.len() >= rs.len(),
{
    let n = records.len() as int;
    if n < rs.len() {
        lemma_prefix(bytes, records, ends, good, rs, tail, n);
        lemma_line_at(rs, tail, n);
        let e = good + enc(rs[n]).len();
        if !(damage is None) {
            if no_nl(bytes.subrange(good, bytes.len() as int)) {
                assert(bytes.subrange(good, bytes.len() as int)[e - good] == bytes[e]);
            } else {
                let x = choose|x: int|
                    good <= x < bytes.len() && bytes[x] == NL && no_nl(
                        #[trigger] bytes.subrange(good, x),
                    ) && dec(bytes.subrange(good, x)) is None && (damage is TornTail <==> x + 1
                        == bytes.len());
                lemma_first_nl(rs, tail, n, x);
                axiom_codec(rs[n]);
            }
        }
    }
}

/// For any records written whole and then any torn tail, `scan` (`kept` and `stops`) reads back
/// exactly those records and cuts at their end; the tail, if any, is a torn tail.
pub(crate) proof fn lemma_reads_back(
    bytes: Seq<u8>,
    records: Seq<Record>,
    ends: Seq<usize>,
    good: int,
    damage: Damage,
    rs: Seq<Record>,
    tail: Seq<u8>,
)
    requires
        kept(bytes, records, ends, good),
        stops(bytes, good, damage),
        bytes == lines(rs) + tail,
        no_nl(tail),
    ensures
        records == rs,
        good == lines(rs).len(),
        damage is None <==> tail.len() == 0,
        tail.len() > 0 ==> damage is TornTail,
{
    lemma_no_more(bytes, records, ends, good, rs, tail);
    lemma_no_fewer(bytes, records, ends, good, damage, rs, tail);
    let n = records.len() as int;
    let lm = lines(rs).len() as int;
    lemma_prefix(bytes, records, ends, good, rs, tail, n);
    assert(rs.take(n) =~= rs);
    assert(records.take(n) =~= records);
    if tail.len() > 0 && !(damage is None) && !no_nl(bytes.subrange(good, bytes.len() as int)) {
        let x = choose|x: int|
            good <= x < bytes.len() && bytes[x] == NL && no_nl(#[trigger] bytes.subrange(good, x))
                && dec(bytes.subrange(good, x)) is None && (damage is TornTail <==> x + 1
                == bytes.len());
        assert(bytes[x] == tail[x - lm]);
    }
}

/// How `DocLog::load` leaves a segment once replay applied `applied` of its records: as it is,
/// cut back (`set_len`) to a length, or set aside and rewritten as its first bytes.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cut {
    Keep,
    Trim(usize),
    Rewrite(usize),
}

/// The length a cut leaves, `good` being the scan's.
pub(crate) open spec fn cut_len(c: Cut, good: int) -> int {
    match c {
        Cut::Keep => good,
        Cut::Trim(n) => n as int,
        Cut::Rewrite(n) => n as int,
    }
}

/// What's left after `DocLog::load` is exactly the lines of the records replay applied, in place
/// when that's all of them (cut back at a torn tail), else set aside and rewritten; never a line
/// past a record that didn't apply.
pub(crate) fn cut(scan: &Scan, applied: usize) -> (c: Cut)
    requires
        // Trusted: replay applies the opening snap or returns `None` (`tests::replay_applies_some_records`).
        1 <= applied <= scan.records.len(),
        scan.records.len() == scan.ends.len(),
        scan.good_len == start(scan.ends@, scan.ends.len() as int),
    ensures
        cut_len(c, scan.good_len as int) == start(scan.ends@, applied as int),
        c is Keep ==> scan.damage is None,
        c is Trim ==> scan.damage is TornTail,
        !(c is Rewrite) ==> applied == scan.records.len(),
{
    if matches!(scan.damage, Damage::Mid) || applied < scan.records.len() {
        // Injected bug: keep every line that verified, even past one replay refused.
        #[cfg(verus_bug_cut_at_good_len)]
        let len = scan.good_len;
        #[cfg(not(verus_bug_cut_at_good_len))]
        let len = scan.ends[applied - 1];
        Cut::Rewrite(len)
    } else if let Damage::TornTail = scan.damage {
        Cut::Trim(scan.good_len)
    } else {
        Cut::Keep
    }
}

} // verus!

#[cfg(test)]
pub(crate) mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::log::{By, Op, SnapWhy, Src};

    /// Any text: newlines, control characters, quotes, any Unicode.
    fn text() -> impl Strategy<Value = String> {
        prop_oneof![any::<String>(), "[\\n\\r\\t\"\\\\a-z\u{0}\u{1f}\u{2028}é日🙂]{0,12}"]
    }

    fn op() -> impl Strategy<Value = Op> {
        (any::<usize>(), any::<usize>(), text(), proptest::option::of(text()))
            .prop_map(|(from, to, text, removed)| Op { from, to, text, removed })
    }

    fn ops() -> impl Strategy<Value = Vec<Op>> {
        proptest::collection::vec(op(), 0..4)
    }

    fn ids() -> impl Strategy<Value = Vec<(String, u64)>> {
        proptest::collection::vec((text(), any::<u64>()), 0..3)
    }

    fn src() -> impl Strategy<Value = Src> {
        prop_oneof![
            Just(Src::Key),
            Just(Src::Paste),
            Just(Src::Undo),
            Just(Src::Redo),
            Just(Src::Aid),
            Just(Src::Meta),
            Just(Src::Ext),
            Just(Src::Agent),
        ]
    }

    fn why() -> impl Strategy<Value = SnapWhy> {
        prop_oneof![
            Just(SnapWhy::First),
            Just(SnapWhy::Segment),
            Just(SnapWhy::Every),
            Just(SnapWhy::Ext),
            Just(SnapWhy::Damaged),
            Just(SnapWhy::Base),
        ]
    }

    /// Any record of every kind, every optional field present or not.
    pub(crate) fn record() -> impl Strategy<Value = Record> {
        let snap = (
            any::<u64>(),
            text(),
            text(),
            any::<usize>(),
            why(),
            proptest::option::of(ids()),
            proptest::option::of(proptest::option::of((any::<u64>(), text()))),
            proptest::option::of(any::<u32>()),
        )
            .prop_map(|(s, t, obj, len, why, v, sv, f)| Record::Snap {
                s,
                t,
                obj,
                len,
                why,
                v,
                sv,
                f,
            });
        let edit = (any::<u64>(), text(), text(), src(), ops(), text())
            .prop_map(|(s, t, t0, src, ops, h)| Record::Edit { s, t, t0, src, ops, h });
        let merge = (any::<u64>(), text(), ids(), ops(), text())
            .prop_map(|(s, t, v, ops, h)| Record::Merge { s, t, v, ops, h });
        let save = (
            any::<u64>(),
            text(),
            text(),
            text(),
            any::<u64>(),
            text(),
            prop_oneof![Just(By::Pile), Just(By::Ext)],
        )
            .prop_map(|(s, t, h, path, ino, mtime, by)| Record::Save {
                s,
                t,
                h,
                path,
                ino,
                mtime,
                by,
            });
        let open = (any::<u64>(), text(), text()).prop_map(|(s, t, h)| Record::Open { s, t, h });
        let close = (any::<u64>(), text(), text()).prop_map(|(s, t, h)| Record::Close { s, t, h });
        let moved =
            (any::<u64>(), text(), text(), text()).prop_map(|(s, t, from, to)| Record::Move {
                s,
                t,
                from,
                to,
            });
        prop_oneof![snap, edit, merge, save, open, close, moved]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]

        /// `axiom_codec`, which the proofs of `scan` and `cut` trust: a record's line is its text,
        /// then one newline, the only one; and the text decodes back to the record.
        #[test]
        fn the_codec_reads_back_what_it_writes(record in record()) {
            let line = encode(&record);
            let (last, text) = line.split_last().expect("a line");
            prop_assert_eq!(*last, NL);
            prop_assert!(!text.contains(&NL));
            prop_assert_eq!(decode(text), Some(record));
        }
    }
}
