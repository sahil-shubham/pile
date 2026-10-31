//! The names in a pile's bucket and what a device may do with each
//! (`docs/research/sync-server.md` §4.3, the bucket's layout in `docs/PLAN-sync.md`). Every
//! name pile writes is a keyed hash in hex under a one-letter prefix, so the server can tell
//! what kind of thing a name is without being able to tell anything else.
//!
//! | Name | Holds | A device may |
//! |---|---|---|
//! | `c/<32 hex>` | a history chunk | write once, read |
//! | `o/<32 hex>` | a snapshot, or a part of a file (a picture, a PDF: `pile_sync::files`) | write once, read |
//! | `j/<32 hex>` | a note of a join or removal, from before the server | write once, read |
//! | `m/<32 hex>/<digits>` | a device's manifests, under its own prefix | write once and remove under its own prefix; read all |
//! | `probe/<32 hex>` | the connection check | write once, read, remove |
//! | `p/<26 base32>/<file>` | a shared page, public by the user's choice (`ShareFile`) | write, replace the page's own files, remove; read; anyone reads the page and its images |
//! | `s/…` | the server's own notes: devices, invites | nothing: the server's alone, never listed |
//!
//! Anything else a device may read if it's there, and never write.
//!
//! Proved with Verus (`scripts/check-verus.sh`; specs/README.md, Verus, N1 and N2), for names
//! of any length: `valid` and `valid_prefix` take exactly the names and prefixes `name_spec`
//! and `prefix_spec` describe (no part `.`, `..` or empty, nothing outside the alphabet), and
//! `kind` tells each kind by exactly its shape, a manifest's prefix being its first 35 bytes and
//! a share's its first 29.

// Verus reads comparisons, not `RangeInclusive::contains`.
#![allow(clippy::manual_range_contains)]

use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;

verus! {

/// What a name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<'a> {
    Chunk,
    Object,
    Join,
    /// `prefix` is `m/<32 hex>/`.
    Manifest { prefix: &'a str },
    Probe,
    /// A file of a shared page; `share` is `p/<26 base32>/`.
    Share { share: &'a str, file: ShareFile },
    Server,
    Other,
}

/// The files a shared page has (`p/<26 base32>/<file>`), and nothing else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareFile {
    /// `index.html`: the page, public.
    Page,
    /// `<32 hex>.jpg`, `.png`, `.gif` or `.webp`: an image on the page, public.
    Image,
    /// `manifest.json`: what the sharing device keeps about the share; read by devices only.
    Manifest,
    /// `indexable`: present, the page may be indexed by search engines (the default is not).
    Indexable,
    /// `gone`: the share was taken down; written by the server alone and never removed, so
    /// nothing of the share is served again.
    Gone,
}

/// How long a share's prefix is: `p/`, 26 base32 characters, `/`.
pub const SHARE_PREFIX: usize = 29;

/// The longest name the server takes.
pub const MAX_NAME: usize = 512;

// ---- What the proofs say ----

/// A byte a name may hold: `a`-`z`, `0`-`9`, `.`, `-`, `_`, `/`.
pub open spec fn allowed(b: u8) -> bool {
    (b'a' <= b <= b'z') || (b'0' <= b <= b'9') || b == b'.' || b == b'-' || b == b'_' || b == b'/'
}

pub open spec fn is_hex(b: u8) -> bool {
    (b'0' <= b <= b'9') || (b'a' <= b <= b'f')
}

pub open spec fn is_digit(b: u8) -> bool {
    b'0' <= b <= b'9'
}

/// A part starts at `i`: the name's start or just after a `/`.
pub open spec fn starts_part(s: Seq<u8>, i: int) -> bool {
    i == 0 || s[i - 1] == b'/'
}

/// A part ends at `j`: the name's end or a `/`.
pub open spec fn ends_part(s: Seq<u8>, j: int) -> bool {
    j == s.len() || s[j] == b'/'
}

/// N1, no traversal: no part is `.` or `..`, and none is empty but the last (a prefix may end
/// in `/`).
pub open spec fn no_traversal(s: Seq<u8>) -> bool {
    &&& forall|i: int| 0 <= i < s.len() && starts_part(s, i) && s[i] == b'.' ==> !ends_part(s, i + 1)
    &&& forall|i: int|
        0 <= i < s.len() - 1 && starts_part(s, i) && s[i] == b'.' && s[i + 1] == b'.' ==> !ends_part(s, i + 2)
    &&& forall|i: int| 0 <= i < s.len() && s[i] == b'/' ==> !starts_part(s, i)
}

pub open spec fn prefix_spec(s: Seq<u8>) -> bool {
    &&& s.len() <= MAX_NAME
    &&& forall|i: int| 0 <= i < s.len() ==> allowed(#[trigger] s[i])
    &&& no_traversal(s)
}

pub open spec fn name_spec(s: Seq<u8>) -> bool {
    prefix_spec(s) && s.len() > 0 && s[s.len() - 1] != b'/'
}

pub open spec fn hex32_at(s: Seq<u8>, from: int) -> bool {
    from + 32 <= s.len() && forall|k: int| from <= k < from + 32 ==> is_hex(#[trigger] s[k])
}

/// `s/…`
pub open spec fn server_spec(s: Seq<u8>) -> bool {
    s.len() >= 2 && s[0] == b's' && s[1] == b'/'
}

/// `<head>/<32 hex>`
pub open spec fn hashed_spec(s: Seq<u8>, head: u8) -> bool {
    s.len() == 34 && s[0] == head && s[1] == b'/' && hex32_at(s, 2)
}

/// `probe/<32 hex>`
pub open spec fn probe_spec(s: Seq<u8>) -> bool {
    s.len() == 38 && s.subrange(0, 6) == seq![b'p', b'r', b'o', b'b', b'e', b'/'] && hex32_at(s, 6)
}

/// `m/<32 hex>/<1 to 20 digits>`: a manifest, whose prefix is the first 35 bytes.
pub open spec fn manifest_spec(s: Seq<u8>) -> bool {
    &&& 36 <= s.len() <= 55
    &&& s[0] == b'm' && s[1] == b'/' && s[34] == b'/'
    &&& hex32_at(s, 2)
    &&& forall|k: int| 35 <= k < s.len() ==> is_digit(#[trigger] s[k])
}

/// RFC 4648 base32, lowercase: `a`-`z`, `2`-`7`.
pub open spec fn is_b32(b: u8) -> bool {
    (b'a' <= b <= b'z') || (b'2' <= b <= b'7')
}

/// `p/<26 base32>/`, then at least one byte: a share's prefix (its first 29 bytes).
pub open spec fn share_head_spec(s: Seq<u8>) -> bool {
    &&& s.len() > 29 && s[0] == b'p' && s[1] == b'/' && s[28] == b'/'
    &&& forall|k: int| 2 <= k < 28 ==> is_b32(#[trigger] s[k])
}

/// `…/index.html`
pub open spec fn share_page_spec(s: Seq<u8>) -> bool {
    &&& s.len() == 39 && s[29] == b'i' && s[30] == b'n' && s[31] == b'd' && s[32] == b'e' && s[33] == b'x'
    &&& s[34] == b'.' && s[35] == b'h' && s[36] == b't' && s[37] == b'm' && s[38] == b'l'
}

/// `…/manifest.json`
pub open spec fn share_manifest_spec(s: Seq<u8>) -> bool {
    &&& s.len() == 42 && s[29] == b'm' && s[30] == b'a' && s[31] == b'n' && s[32] == b'i' && s[33] == b'f'
    &&& s[34] == b'e' && s[35] == b's' && s[36] == b't' && s[37] == b'.' && s[38] == b'j' && s[39] == b's'
    &&& s[40] == b'o' && s[41] == b'n'
}

/// `…/indexable`
pub open spec fn share_indexable_spec(s: Seq<u8>) -> bool {
    &&& s.len() == 38 && s[29] == b'i' && s[30] == b'n' && s[31] == b'd' && s[32] == b'e' && s[33] == b'x'
    &&& s[34] == b'a' && s[35] == b'b' && s[36] == b'l' && s[37] == b'e'
}

/// `…/gone`
pub open spec fn share_gone_spec(s: Seq<u8>) -> bool {
    s.len() == 33 && s[29] == b'g' && s[30] == b'o' && s[31] == b'n' && s[32] == b'e'
}

/// `…/<32 hex>.jpg`, `.png`, `.gif` or `.webp`
pub open spec fn share_image_spec(s: Seq<u8>) -> bool {
    &&& s.len() > 61 && hex32_at(s, 29) && s[61] == b'.'
    &&& (s.len() == 65 && s[62] == b'j' && s[63] == b'p' && s[64] == b'g')
        || (s.len() == 65 && s[62] == b'p' && s[63] == b'n' && s[64] == b'g')
        || (s.len() == 65 && s[62] == b'g' && s[63] == b'i' && s[64] == b'f')
        || (s.len() == 66 && s[62] == b'w' && s[63] == b'e' && s[64] == b'b' && s[65] == b'p')
}

/// A share's file `f`, exactly by its shape.
pub open spec fn share_spec(s: Seq<u8>, f: ShareFile) -> bool {
    share_head_spec(s) && match f {
        ShareFile::Page => share_page_spec(s),
        ShareFile::Image => share_image_spec(s),
        ShareFile::Manifest => share_manifest_spec(s),
        ShareFile::Indexable => share_indexable_spec(s),
        ShareFile::Gone => share_gone_spec(s),
    }
}

/// Any share's file.
pub open spec fn any_share_spec(s: Seq<u8>) -> bool {
    share_head_spec(s) && (share_page_spec(s) || share_image_spec(s) || share_manifest_spec(s)
        || share_indexable_spec(s) || share_gone_spec(s))
}

/// One of pile's names with a kind: a valid name with a `/` in it (one without has none, as
/// `kind` has always said).
pub open spec fn kinded(s: Seq<u8>) -> bool {
    name_spec(s) && exists|i: int| 0 <= i < s.len() && s[i] == b'/'
}

/// N2: what `kind` says of a name, exactly.
pub open spec fn kind_spec(s: Seq<u8>, k: Option<Kind>) -> bool {
    &&& k is None <==> !kinded(s)
    &&& (k matches Some(Kind::Server)) <==> kinded(s) && server_spec(s)
    &&& (k matches Some(Kind::Chunk)) <==> kinded(s) && hashed_spec(s, b'c')
    &&& (k matches Some(Kind::Object)) <==> kinded(s) && hashed_spec(s, b'o')
    &&& (k matches Some(Kind::Join)) <==> kinded(s) && hashed_spec(s, b'j')
    &&& (k matches Some(Kind::Probe)) <==> kinded(s) && probe_spec(s)
    &&& (k matches Some(Kind::Manifest { .. })) <==> kinded(s) && manifest_spec(s)
    &&& k matches Some(Kind::Manifest { prefix }) ==> prefix.spec_bytes() == s.subrange(0, 35)
    &&& (k matches Some(Kind::Share { .. })) <==> kinded(s) && any_share_spec(s)
    &&& k matches Some(Kind::Share { share, file }) ==> share.spec_bytes() == s.subrange(0, 29) && share_spec(s, file)
}

// ---- The rules ----

/// A name pile can use: lowercase letters, digits, `.`, `-`, `_` and `/` between parts, none of
/// them empty, `.` or `..`. Nothing that needs escaping in a URL, so a name is signed as it's
/// sent.
pub fn valid(name: &str) -> (ok: bool)
    ensures
        ok == name_spec(name.spec_bytes()),
{
    let s = name.as_bytes();
    valid_prefix(name) && !s.is_empty() && s[s.len() - 1] != b'/'
}

/// A prefix to list by: a name, a name's start (`m/`), or nothing (everything).
pub fn valid_prefix(prefix: &str) -> (ok: bool)
    ensures
        ok == prefix_spec(prefix.spec_bytes()),
{
    prefix_ok(prefix.as_bytes())
}

fn prefix_ok(s: &[u8]) -> (ok: bool)
    ensures
        ok == prefix_spec(s@),
{
    if s.len() > MAX_NAME {
        return false;
    }
    let mut i: usize = 0;
    while i < s.len()
        invariant
            i <= s.len() <= MAX_NAME,
            forall|k: int| 0 <= k < i ==> allowed(#[trigger] s@[k]),
            forall|k: int| 0 <= k < i && starts_part(s@, k) && s@[k] == b'.' ==> !ends_part(s@, k + 1),
            forall|k: int|
                0 <= k < i && k < s@.len() - 1 && starts_part(s@, k) && s@[k] == b'.' && s@[k + 1] == b'.'
                    ==> !ends_part(s@, k + 2),
            forall|k: int| 0 <= k < i && s@[k] == b'/' ==> !starts_part(s@, k),
        decreases s.len() - i,
    {
        let b = s[i];
        if !((b'a' <= b && b <= b'z') || (b'0' <= b && b <= b'9') || b == b'.' || b == b'-' || b == b'_' || b == b'/') {
            assert(!allowed(s@[i as int]));
            return false;
        }
        let start = i == 0 || s[i - 1] == b'/';
        if b == b'/' && start {
            assert(s@[i as int] == b'/' && starts_part(s@, i as int));
            return false;
        }
        if start && b == b'.' {
            // Injected bug (`--cfg verus_bug_names_dot_part`): a part `.` is let through.
            #[cfg(not(verus_bug_names_dot_part))]
            if i + 1 == s.len() || s[i + 1] == b'/' {
                assert(starts_part(s@, i as int) && s@[i as int] == b'.' && ends_part(s@, i + 1));
                return false;
            }
            if i + 1 < s.len() && s[i + 1] == b'.' && (i + 2 == s.len() || s[i + 2] == b'/') {
                assert(starts_part(s@, i as int) && s@[i as int] == b'.' && s@[i + 1] == b'.' && ends_part(s@, i + 2));
                return false;
            }
        }
        i += 1;
    }
    true
}

fn hex32(s: &[u8], from: usize) -> (ok: bool)
    requires
        from + 32 <= s.len(),
    ensures
        ok == hex32_at(s@, from as int),
{
    let mut i = from;
    while i < from + 32
        invariant
            from <= i <= from + 32 <= s.len(),
            forall|k: int| from <= k < i ==> is_hex(#[trigger] s@[k]),
        decreases from + 32 - i,
    {
        let b = s[i];
        if !((b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'f')) {
            return false;
        }
        i += 1;
    }
    true
}

fn digits_from(s: &[u8], from: usize) -> (ok: bool)
    requires
        from <= s.len(),
    ensures
        ok == forall|k: int| from <= k < s.len() ==> is_digit(#[trigger] s@[k]),
{
    let mut i = from;
    while i < s.len()
        invariant
            from <= i <= s.len(),
            forall|k: int| from <= k < i ==> is_digit(#[trigger] s@[k]),
        decreases s.len() - i,
    {
        if !(b'0' <= s[i] && s[i] <= b'9') {
            assert(!is_digit(s@[i as int]));
            return false;
        }
        i += 1;
    }
    true
}

fn has_slash(s: &[u8]) -> (found: bool)
    ensures
        found == exists|i: int| 0 <= i < s.len() && s[i] == b'/',
{
    let mut i = 0;
    while i < s.len()
        invariant
            i <= s.len(),
            forall|k: int| 0 <= k < i ==> s@[k] != b'/',
        decreases s.len() - i,
    {
        if s[i] == b'/' {
            return true;
        }
        i += 1;
    }
    false
}

fn b32_26(s: &[u8]) -> (ok: bool)
    requires
        28 <= s.len(),
    ensures
        ok == forall|k: int| 2 <= k < 28 ==> is_b32(#[trigger] s@[k]),
{
    let mut i: usize = 2;
    while i < 28
        invariant
            2 <= i <= 28 <= s.len(),
            forall|k: int| 2 <= k < i ==> is_b32(#[trigger] s@[k]),
        decreases 28 - i,
    {
        let b = s[i];
        if !((b'a' <= b && b <= b'z') || (b'2' <= b && b <= b'7')) {
            assert(!is_b32(s@[i as int]));
            return false;
        }
        i += 1;
    }
    true
}

/// Which of a share's files `s` names, past its prefix (`share_head_spec`).
fn share_file(s: &[u8]) -> (f: Option<ShareFile>)
    requires
        share_head_spec(s@),
    ensures
        f matches Some(file) ==> share_spec(s@, file),
        f is None ==> !any_share_spec(s@),
{
    let n = s.len();
    if n == 39 && s[29] == b'i' && s[30] == b'n' && s[31] == b'd' && s[32] == b'e' && s[33] == b'x' && s[34] == b'.'
        && s[35] == b'h' && s[36] == b't' && s[37] == b'm' && s[38] == b'l'
    {
        return Some(ShareFile::Page);
    }
    if n == 42 && s[29] == b'm' && s[30] == b'a' && s[31] == b'n' && s[32] == b'i' && s[33] == b'f' && s[34] == b'e'
        && s[35] == b's' && s[36] == b't' && s[37] == b'.' && s[38] == b'j' && s[39] == b's' && s[40] == b'o'
        && s[41] == b'n'
    {
        return Some(ShareFile::Manifest);
    }
    if n == 38 && s[29] == b'i' && s[30] == b'n' && s[31] == b'd' && s[32] == b'e' && s[33] == b'x' && s[34] == b'a'
        && s[35] == b'b' && s[36] == b'l' && s[37] == b'e'
    {
        return Some(ShareFile::Indexable);
    }
    if n == 33 && s[29] == b'g' && s[30] == b'o' && s[31] == b'n' && s[32] == b'e' {
        return Some(ShareFile::Gone);
    }
    if (n == 65 || n == 66) && s[61] == b'.' && hex32(s, 29) {
        let jpg = n == 65 && s[62] == b'j' && s[63] == b'p' && s[64] == b'g';
        let png = n == 65 && s[62] == b'p' && s[63] == b'n' && s[64] == b'g';
        let gif = n == 65 && s[62] == b'g' && s[63] == b'i' && s[64] == b'f';
        let webp = n == 66 && s[62] == b'w' && s[63] == b'e' && s[64] == b'b' && s[65] == b'p';
        if jpg || png || gif || webp {
            return Some(ShareFile::Image);
        }
    }
    None
}

/// What `name` is; `None` if it isn't `valid`, or has no `/`.
#[allow(clippy::collapsible_if)] // Verus doesn't read `if … && let`.
pub fn kind(name: &str) -> (k: Option<Kind<'_>>)
    ensures
        kind_spec(name.spec_bytes(), k),
{
    let s = name.as_bytes();
    if !valid(name) || !has_slash(s) {
        return None;
    }
    if s.len() >= 2 && s[0] == b's' && s[1] == b'/' {
        return Some(Kind::Server);
    }
    if s.len() == 34 && s[1] == b'/' && hex32(s, 2) {
        if s[0] == b'c' {
            return Some(Kind::Chunk);
        } else if s[0] == b'o' {
            return Some(Kind::Object);
        } else if s[0] == b'j' {
            return Some(Kind::Join);
        }
    }
    if s.len() == 38 && s[0] == b'p' && s[1] == b'r' && s[2] == b'o' && s[3] == b'b' && s[4] == b'e' && s[5] == b'/'
        && hex32(s, 6)
    {
        assert(s@.subrange(0, 6) =~= seq![b'p', b'r', b'o', b'b', b'e', b'/']);
        return Some(Kind::Probe);
    }
    if 36 <= s.len() && s.len() <= 55 && s[0] == b'm' && s[1] == b'/' && s[34] == b'/' && hex32(s, 2)
        && digits_from(s, 35)
    {
        return Some(Kind::Manifest { prefix: crate::split_after_ascii(name, 35).0 });
    }
    if s.len() > 29 && s[0] == b'p' && s[1] == b'/' && s[28] == b'/' && b32_26(s) {
        if let Some(file) = share_file(s) {
            return Some(Kind::Share { share: crate::split_after_ascii(name, 29).0, file });
        }
    }
    Some(Kind::Other)
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn each_kind_of_name_is_told_apart_by_its_shape() {
        assert_eq!(kind(&format!("c/{H}")), Some(Kind::Chunk));
        assert_eq!(kind(&format!("o/{H}")), Some(Kind::Object));
        assert_eq!(kind(&format!("j/{H}")), Some(Kind::Join));
        assert_eq!(kind(&format!("probe/{H}")), Some(Kind::Probe));
        assert_eq!(
            kind(&format!("m/{H}/000000000012")),
            Some(Kind::Manifest { prefix: &format!("m/{H}/") })
        );
        assert_eq!(kind("s/d/x.json"), Some(Kind::Server));
        // A valid name with no `/` has no kind.
        assert_eq!(kind("notes.md"), None);
        // Near misses are someone else's: readable if there, never written.
        for other in [
            format!("c/{}", &H[1..]),
            format!("c/{H}0"),
            format!("c/{}", H.replace('a', "g")),
            format!("m/{H}/"),
            format!("m/{H}/12x"),
            format!("m/{H}/{}", "1".repeat(21)),
            format!("m/{H}"),
            format!("m/{H}/1/2"),
            "i/x".into(),
            "notes.md".into(),
        ] {
            assert!(matches!(kind(&other), Some(Kind::Other) | None), "{other}");
            assert_ne!(kind(&other), Some(Kind::Chunk));
        }
    }

    #[test]
    fn a_shares_files_are_told_apart_and_nothing_else_under_p_is_one() {
        const ID: &str = "abcdefghijklmnopqrstuvwxyz";
        let share = format!("p/{ID}/");
        for (file, want) in [
            ("index.html", ShareFile::Page),
            ("manifest.json", ShareFile::Manifest),
            ("indexable", ShareFile::Indexable),
            ("gone", ShareFile::Gone),
            (&*format!("{H}.jpg"), ShareFile::Image),
            (&*format!("{H}.png"), ShareFile::Image),
            (&*format!("{H}.gif"), ShareFile::Image),
            (&*format!("{H}.webp"), ShareFile::Image),
        ] {
            assert_eq!(kind(&format!("{share}{file}")), Some(Kind::Share { share: &share, file: want }), "{file}");
        }
        assert_eq!(kind("p/234567abcdefghijklmnopqrst/gone"), Some(Kind::Share { share: "p/234567abcdefghijklmnopqrst/", file: ShareFile::Gone }));
        for other in [
            format!("{share}index.htm"),
            format!("{share}page.html"),
            format!("{share}{H}.svg"),
            format!("{share}{H}.jpeg"),
            format!("{share}{}.png", &H[1..]),
            format!("{share}sub/index.html"),
            "p/abcdefghijklmnopqrstuvwxy/index.html".into(),
            "p/abcdefghijklmnopqrstuvwxy1/index.html".into(),
            "p/abcdefghijklmnopqrstuvwxy8/index.html".into(),
            format!("p/{ID}x/index.html"),
        ] {
            assert!(matches!(kind(&other), Some(Kind::Other) | None), "{other}");
        }
    }

    #[test]
    fn names_that_would_need_escaping_or_climb_out_are_refused() {
        for bad in ["", "/c/x", "c//x", "c/./x", "c/../x", "C/x", "c/x y", "c/x?y", "c/x%2f", "c/ü", "c/x/"] {
            assert!(!valid(bad), "{bad:?}");
        }
        assert!(!valid(&"a".repeat(MAX_NAME + 1)));
        for prefix in ["", "m/", "probe/", &format!("m/{H}/")] {
            assert!(valid_prefix(prefix), "{prefix:?}");
        }
        assert!(!valid_prefix("../"));
        assert!(!valid_prefix("m//"));
    }
}
