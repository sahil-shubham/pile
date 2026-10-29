// Verus pilot (b): the log's line scanning and torn-tail cutting (crates/pile-core/src/log.rs
// `scan`, `decode`, `encode`).
//
// REWRITTEN, not pile's code: `scan` is the same loop over `&[u8]`, but `iter().position` is an
// index loop, `Option::is_none_or` an `if`, and a record is a `u64` standing for `Record`.
// `decode` (crc32c + serde_json) and `encode` are TRUSTED: uninterpreted functions, with one
// axiom: a record's line has no newline and decodes back to the record. Kani's L1 checks that
// axiom on the real serde_json/crc32c for small records; here it's assumed.
//
// What's proved, for bytes of any length:
//  - S1 (G3): whatever `scan` keeps is whole lines that verified, back to back from the start,
//    and `good_len` is where the last one ends;
//  - S2 (G1, G3): for any records written whole, then any torn tail (bytes with no newline: a
//    line cut off part way), `scan` returns exactly those records, cuts at their end, and says
//    `TornTail` iff there was a tail.
//
// Run: verus log_scan.rs                              (verifies)
//      verus log_scan.rs --cfg bug_next_at_newline    (the next line starts at the newline: S1 fails)
use vstd::prelude::*;

verus! {

pub const NL: u8 = 0x0a;

pub type Rec = u64;

pub uninterp spec fn enc(r: Rec) -> Seq<u8>;
pub uninterp spec fn dec(line: Seq<u8>) -> Option<Rec>;

// The trusted codec: what `encode` writes before its newline, `decode` reads back.
#[verifier::external_body]
pub proof fn axiom_codec(r: Rec)
    ensures dec(enc(r)) == Some(r), forall|i: int| 0 <= i < enc(r).len() ==> enc(r)[i] != NL,
{
}

#[verifier::external_body]
fn decode(line: &[u8]) -> (r: Option<Rec>)
    ensures r == dec(line@)
{
    unimplemented!("crc32c and serde_json: trusted")
}

pub open spec fn line(r: Rec) -> Seq<u8> { enc(r).push(NL) }

pub open spec fn lines(rs: Seq<Rec>) -> Seq<u8>
    decreases rs.len()
{
    if rs.len() == 0 { seq![] } else { lines(rs.drop_last()) + line(rs.last()) }
}

pub open spec fn no_nl(s: Seq<u8>) -> bool { forall|i: int| 0 <= i < s.len() ==> s[i] != NL }

pub enum Damage { None, TornTail, Mid }

pub struct Scan {
    pub records: Vec<Rec>,
    pub ends: Vec<usize>,
    pub good_len: usize,
    pub damage: Damage,
}

// Where the `k`th kept line starts.
pub open spec fn start(ends: Seq<usize>, k: int) -> int { if k == 0 { 0 } else { ends[k - 1] as int } }

// S1: the kept records are whole verified lines, back to back from the start, up to `good`.
pub open spec fn kept(bytes: Seq<u8>, records: Seq<Rec>, ends: Seq<usize>, good: int) -> bool {
    &&& records.len() == ends.len()
    &&& good == start(ends, ends.len() as int)
    &&& good <= bytes.len()
    &&& forall|k: int| 0 <= k < ends.len() ==> {
            &&& start(ends, k) < #[trigger] ends[k] <= good
            &&& bytes[ends[k] - 1] == NL
            &&& no_nl(bytes.subrange(start(ends, k), ends[k] - 1))
            &&& dec(bytes.subrange(start(ends, k), ends[k] - 1)) == Some(records[k])
        }
}

proof fn lemma_lines_append(a: Seq<Rec>, b: Seq<Rec>)
    ensures lines(a + b) == lines(a) + lines(b)
    decreases b.len()
{
    if b.len() == 0 {
        assert(a + b =~= a);
        assert(lines(a) + lines(b) =~= lines(a));
    } else {
        lemma_lines_append(a, b.drop_last());
        assert((a + b).drop_last() =~= a + b.drop_last());
        assert(lines(a) + lines(b.drop_last()) + line(b.last()) =~= lines(a) + (lines(b.drop_last()) + line(b.last())));
    }
}

// The bytes from record `k` on: its line, then the rest.
proof fn lemma_split(rs: Seq<Rec>, k: int)
    requires 0 <= k < rs.len()
    ensures
        lines(rs) == lines(rs.take(k)) + line(rs[k]) + lines(rs.skip(k + 1)),
        lines(rs.take(k + 1)) == lines(rs.take(k)) + line(rs[k]),
{
    assert(rs.take(k + 1).drop_last() =~= rs.take(k));
    assert(rs =~= rs.take(k + 1) + rs.skip(k + 1));
    lemma_lines_append(rs.take(k + 1), rs.skip(k + 1));
}

fn find_nl(bytes: &[u8], from: usize) -> (r: Option<usize>)
    requires from <= bytes.len()
    ensures
        r matches Some(e) ==> from <= e < bytes.len() && bytes@[e as int] == NL && no_nl(bytes@.subrange(from as int, e as int)),
        r is None ==> no_nl(bytes@.subrange(from as int, bytes.len() as int)),
{
    let mut i = from;
    while i < bytes.len()
        invariant from <= i <= bytes.len(), no_nl(bytes@.subrange(from as int, i as int)),
        decreases bytes.len() - i
    {
        if bytes[i] == NL { return Some(i); }
        assert(bytes@.subrange(from as int, i + 1) =~= bytes@.subrange(from as int, i as int).push(bytes@[i as int]));
        i += 1;
    }
    None
}

#[verifier::external_body]
fn slice(s: &[u8], from: usize, to: usize) -> (out: &[u8])
    requires from <= to <= s.len()
    ensures out@ == s@.subrange(from as int, to as int)
{
    &s[from..to]
}

pub fn scan(bytes: &[u8], Ghost(rs): Ghost<Seq<Rec>>, Ghost(tail): Ghost<Seq<u8>>) -> (s: Scan)
    ensures
        kept(bytes@, s.records@, s.ends@, s.good_len as int),
        s.damage is None ==> s.good_len == bytes.len(),
        // S2
        bytes@ == lines(rs) + tail && no_nl(tail) ==> {
            &&& s.records@ == rs
            &&& s.good_len == lines(rs).len()
            &&& (s.damage is None <==> tail.len() == 0)
            &&& (tail.len() > 0 ==> s.damage is TornTail)
        },
{
    let ghost written = bytes@ == lines(rs) + tail && no_nl(tail);
    let mut records: Vec<Rec> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut offset: usize = 0;
    while offset < bytes.len()
        invariant
            kept(bytes@, records@, ends@, offset as int),
            written == (bytes@ == lines(rs) + tail && no_nl(tail)),
            written ==> records.len() <= rs.len() && records@ == rs.take(records.len() as int)
                && offset == lines(rs.take(records.len() as int)).len(),
        decreases bytes.len() - offset
    {
        let ghost k = records.len() as int;
        proof {
            if written && k < rs.len() {
                lemma_split(rs, k);
                axiom_codec(rs[k]);
                assert(bytes@.subrange(offset as int, offset + enc(rs[k]).len()) =~= enc(rs[k]));
                assert(bytes@[offset + enc(rs[k]).len()] == NL);
            }
            if written && k == rs.len() {
                assert(rs.take(k) =~= rs);
                assert(bytes@.subrange(offset as int, bytes.len() as int) =~= tail);
            }
        }
        let end = find_nl(bytes, offset);
        let decoded = match end {
            Some(e) => decode(slice(bytes, offset, e)),
            None => None,
        };
        proof {
            if written && k < rs.len() {
                // The first newline from `offset` is the one ending record k's line.
                let e = offset + enc(rs[k]).len();
                if end != Some(e as usize) {
                    match end {
                        Some(x) => {
                            if x < e { assert(bytes@[x as int] == enc(rs[k])[x - offset]); }
                            else { assert(bytes@.subrange(offset as int, x as int)[e - offset] == NL); }
                        }
                        None => { assert(bytes@.subrange(offset as int, bytes.len() as int)[e - offset] == NL); }
                    }
                }
            }
        }
        match (end, decoded) {
            (Some(e), Some(record)) => {
                let ghost old_ends = ends@;
                let ghost old_records = records@;
                records.push(record);
                // Injected bug: the next line starts at the newline, not after it.
                #[cfg(not(bug_next_at_newline))]
                let next = e + 1;
                #[cfg(bug_next_at_newline)]
                let next = e;
                offset = next;
                ends.push(offset);
                proof {
                    assert(start(ends@, ends@.len() - 1) == start(ends@, k));
                    assert forall|j: int| 0 <= j < ends@.len() implies {
                        &&& start(ends@, j) < #[trigger] ends@[j] <= offset
                        &&& bytes@[ends@[j] - 1] == NL
                        &&& no_nl(bytes@.subrange(start(ends@, j), ends@[j] - 1))
                        &&& dec(bytes@.subrange(start(ends@, j), ends@[j] - 1)) == Some(records@[j])
                    } by {
                        if j < k { assert(ends@[j] == old_ends[j] && records@[j] == old_records[j]); }
                    }
                    if written {
                        assert(records@ =~= rs.take(k + 1));
                    }
                }
            }
            (end, _) => {
                let is_last = match end { None => true, Some(e) => e + 1 >= bytes.len() };
                let damage = if is_last { Damage::TornTail } else { Damage::Mid };
                proof {
                    if written {
                        assert(k == rs.len());
                        assert(tail.len() > 0);
                    }
                }
                return Scan { records, ends, good_len: offset, damage };
            }
        }
    }
    proof {
        if written {
            let k = records.len() as int;
            if k < rs.len() {
                lemma_split(rs, k);
                assert(false);
            }
            assert(rs.take(k) =~= rs);
        }
    }
    Scan { records, ends, good_len: offset, damage: Damage::None }
}

fn main() {}

} // verus!
