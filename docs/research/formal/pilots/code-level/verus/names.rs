// Verus pilot (c): the bucket's name rules (crates/pile-protocol/src/names.rs `valid`,
// `valid_prefix`, `kind`) and the gateway's removal rule (crates/pile-server/src/gateway.rs
// `Route::Delete`, crates/pile-server/src/registry.rs `Registry::auth`, `Op::RemoveManifest`).
//
// REWRITTEN, not pile's code: Verus doesn't take `str::split`, `split_once`, iterator adaptors
// (`enumerate().all`), `matches!` over byte ranges in closures, or `async`. The functions
// below are the same rules over `&[u8]` with index loops; what's proved is that THESE meet the
// spec. Tying them to pile's code takes a differential test (or replacing pile's code with them).
//
// Run: verus names.rs                        (verifies)
//      verus names.rs --cfg bug_any_bound     (any device with a bound prefix removes any manifest:
//                                              `deletes`' N3 fails)
use vstd::prelude::*;

verus! {

// ---- The spec: what a name may be ----

pub open spec fn allowed(b: u8) -> bool {
    (0x61 <= b <= 0x7a) || (0x30 <= b <= 0x39) || b == 0x2e || b == 0x2d || b == 0x5f || b == 0x2f
}

pub open spec fn is_hex(b: u8) -> bool { (0x30 <= b <= 0x39) || (0x61 <= b <= 0x66) }
pub open spec fn is_digit(b: u8) -> bool { 0x30 <= b <= 0x39 }

// A part starts at `i`: the name's start or just after a `/`.
pub open spec fn starts_part(s: Seq<u8>, i: int) -> bool { i == 0 || s[i - 1] == 0x2f }
// A part ends at `j`: the name's end or a `/`.
pub open spec fn ends_part(s: Seq<u8>, j: int) -> bool { j == s.len() || s[j] == 0x2f }

// No traversal: no part is `.` or `..`; no part is empty but the last (a prefix may end in `/`).
pub open spec fn no_traversal(s: Seq<u8>) -> bool {
    &&& forall|i: int| 0 <= i < s.len() && starts_part(s, i) && s[i] == 0x2e ==> !ends_part(s, i + 1)
    &&& forall|i: int| 0 <= i < s.len() - 1 && starts_part(s, i) && s[i] == 0x2e && s[i + 1] == 0x2e
            ==> !ends_part(s, i + 2)
    &&& forall|i: int| 0 <= i < s.len() && s[i] == 0x2f ==> !starts_part(s, i)
}

pub open spec fn prefix_spec(s: Seq<u8>) -> bool {
    s.len() <= 512 && (forall|i: int| 0 <= i < s.len() ==> allowed(#[trigger] s[i])) && no_traversal(s)
}

pub open spec fn name_spec(s: Seq<u8>) -> bool {
    prefix_spec(s) && s.len() > 0 && s[s.len() - 1] != 0x2f
}

// ---- The rules, executable ----

pub fn valid_prefix(s: &[u8]) -> (ok: bool)
    ensures ok == prefix_spec(s@)
{
    if s.len() > 512 { return false; }
    let mut i: usize = 0;
    while i < s.len()
        invariant
            i <= s.len() <= 512,
            forall|k: int| 0 <= k < i ==> allowed(#[trigger] s@[k]),
            forall|k: int| 0 <= k < i && starts_part(s@, k) && s@[k] == 0x2e ==> !ends_part(s@, k + 1),
            forall|k: int| 0 <= k < i && k < s@.len() - 1 && starts_part(s@, k) && s@[k] == 0x2e && s@[k + 1] == 0x2e
                ==> !ends_part(s@, k + 2),
            forall|k: int| 0 <= k < i && s@[k] == 0x2f ==> !starts_part(s@, k),
        decreases s.len() - i
    {
        let b = s[i];
        if !((0x61 <= b && b <= 0x7a) || (0x30 <= b && b <= 0x39) || b == 0x2e || b == 0x2d || b == 0x5f || b == 0x2f) {
            return false;
        }
        let start = i == 0 || s[i - 1] == 0x2f;
        if b == 0x2f && start { return false; }
        if start && b == 0x2e {
            if i + 1 == s.len() || s[i + 1] == 0x2f { return false; }
            if s[i + 1] == 0x2e && (i + 2 == s.len() || s[i + 2] == 0x2f) {
                assert(starts_part(s@, i as int) && s@[i as int] == 0x2e && s@[i + 1] == 0x2e && ends_part(s@, i + 2));
                return false;
            }
        }
        i += 1;
    }
    true
}

pub fn valid(s: &[u8]) -> (ok: bool)
    ensures ok == name_spec(s@)
{
    valid_prefix(s) && s.len() > 0 && s[s.len() - 1] != 0x2f
}

fn hex32(s: &[u8], from: usize) -> (ok: bool)
    requires from + 32 <= s.len()
    ensures ok == forall|k: int| from <= k < from + 32 ==> is_hex(#[trigger] s@[k])
{
    let mut i = from;
    while i < from + 32
        invariant from <= i <= from + 32 <= s.len(), forall|k: int| from <= k < i ==> is_hex(#[trigger] s@[k]),
        decreases from + 32 - i
    {
        let b = s[i];
        if !((0x30 <= b && b <= 0x39) || (0x61 <= b && b <= 0x66)) { return false; }
        i += 1;
    }
    true
}

// `m/<32 hex>/<1 to 20 digits>`: a manifest, whose prefix is the first 35 bytes.
pub open spec fn manifest_spec(s: Seq<u8>) -> bool {
    &&& 36 <= s.len() <= 55
    &&& s[0] == 0x6d && s[1] == 0x2f && s[34] == 0x2f
    &&& forall|k: int| 2 <= k < 34 ==> is_hex(#[trigger] s[k])
    &&& forall|k: int| 35 <= k < s.len() ==> is_digit(#[trigger] s[k])
}

pub enum Kind { Chunk, Object, Join, Manifest { prefix_len: usize }, Probe, Server, Other }

// `kind`, for the two kinds a device may remove: a manifest and a probe; everything else is
// one of the kept kinds (`Other` here stands for chunk, object, join, other).
pub fn kind(s: &[u8]) -> (k: Option<Kind>)
    ensures
        k is None <==> !name_spec(s@),
        k matches Some(Kind::Manifest { prefix_len }) ==> prefix_len == 35 && manifest_spec(s@) && name_spec(s@),
        k matches Some(Kind::Probe) ==> s@.len() == 38 && s@.subrange(0, 6) == seq![0x70u8, 0x72, 0x6f, 0x62, 0x65, 0x2f],
        k matches Some(Kind::Server) ==> s@[0] == 0x73 && s@[1] == 0x2f,
{
    if !valid(s) { return None; }
    if s.len() >= 2 && s[0] == 0x73 && s[1] == 0x2f { return Some(Kind::Server); }
    if s.len() >= 36 && s.len() <= 55 && s[0] == 0x6d && s[1] == 0x2f && s[34] == 0x2f && hex32(s, 2) {
        let mut i: usize = 35;
        while i < s.len()
            invariant 35 <= i <= s.len(), name_spec(s@), forall|k: int| 35 <= k < i ==> is_digit(#[trigger] s@[k]),
            decreases s.len() - i
        {
            if !(0x30 <= s[i] && s[i] <= 0x39) { return Some(Kind::Other); }
            i += 1;
        }
        return Some(Kind::Manifest { prefix_len: 35 });
    }
    if s.len() == 38 && s[0] == 0x70 && s[1] == 0x72 && s[2] == 0x6f && s[3] == 0x62 && s[4] == 0x65 && s[5] == 0x2f
        && hex32(s, 6)
    {
        assert(s@.subrange(0, 6) =~= seq![0x70u8, 0x72, 0x6f, 0x62, 0x65, 0x2f]);
        return Some(Kind::Probe);
    }
    Some(Kind::Other)
}

// ---- The gateway's removal and the registry's check, as one decision ----

// `Registry::auth(.., Op::RemoveManifest(prefix))`: only the device's bound prefix.
pub fn may_remove_manifest(bound: Option<&[u8]>, prefix: &[u8]) -> (ok: bool)
    ensures ok <==> (bound matches Some(b) && b@ == prefix@)
{
    match bound {
        Some(b) => {
            if b.len() != prefix.len() { return false; }
            let mut i = 0;
            while i < b.len()
                invariant
                    i <= b.len() == prefix.len(),
                    bound == Some(b),
                    forall|k: int| 0 <= k < i ==> b@[k] == prefix@[k],
                decreases b.len() - i
            {
                if b[i] != prefix[i] {
                    assert(b@[i as int] != prefix@[i as int]);
                    assert(b@ != prefix@);
                    return false;
                }
                i += 1;
            }
            assert(b@ =~= prefix@);
            true
        }
        None => false,
    }
}

// `Route::Delete`: whether the bucket's `delete(name)` is called, for a device whose bound
// prefix is `bound`.
pub fn deletes(name: &[u8], bound: Option<&[u8]>) -> (d: bool)
    ensures
        // N1: the name is one of pile's names: no traversal, never the server's notes.
        d ==> name_spec(name@) && !(name@[0] == 0x73 && name@[1] == 0x2f),
        // N3: a manifest directly under the device's own bound prefix, or a probe.
        d ==> (bound matches Some(b) && b@.len() == 35 && b@ == name@.subrange(0, 35) && manifest_spec(name@))
              || (name@.len() == 38 && name@.subrange(0, 6) == seq![0x70u8, 0x72, 0x6f, 0x62, 0x65, 0x2f]),
{
    match kind(name) {
        Some(Kind::Manifest { prefix_len }) => {
            let prefix = slice_subrange(name, 0, prefix_len);
            // Injected bug: any device with a bound prefix may remove any manifest.
            #[cfg(bug_any_bound)]
            let ok = bound.is_some();
            #[cfg(not(bug_any_bound))]
            let ok = may_remove_manifest(bound, prefix);
            ok
        }
        Some(Kind::Probe) => true,
        _ => false,
    }
}

#[verifier::external_body]
fn slice_subrange(s: &[u8], from: usize, to: usize) -> (out: &[u8])
    requires from <= to <= s.len()
    ensures out@ == s@.subrange(from as int, to as int)
{
    &s[from..to]
}

fn main() {}

} // verus!
