//! What pile's devices and pile's own server say to each other (`docs/research/sync-server.md`
//! §4). The server never holds the encryption key and never opens anything in the bucket; what
//! it shares with the app is this crate, small and without I/O:
//!
//! - `device`: each device's own Ed25519 key, and the id the server knows it by;
//! - `request`: every request signed (method, target, time, a nonce, the body's SHA-256), and
//!   `replay`: the window and the nonces that refuse one sent again;
//! - `invite`: the one-time invite a QR code holds, and the proofs a joining device makes;
//! - `hpke` (RFC 9180) and `handover`: the encryption key sealed to the joining device, so the
//!   server carries it without being able to open it;
//! - `names`: which names in the bucket a device may write, read or remove;
//! - `api`: the bodies of the server's answers and requests, and its doorbell's events.
//!
//! The protocol's version is in every path (`/v1/`) and in `hello`; within it, only additions.

pub mod api;
pub mod device;
pub mod handover;
pub mod hpke;
pub mod invite;
pub mod names;
#[cfg(feature = "qr")]
pub mod qr;
pub mod replay;
pub mod request;

use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::utf8::{encode_utf8, is_ascii_chars, is_ascii_chars_encode_utf8};

/// The protocol versions this build speaks, newest last.
pub const PROTOCOLS: [u32; 1] = [1];

/// The most bytes an object's body may have through the server: chunks are at most 32 MiB
/// (`pile-sync`'s `MAX_CHUNK`), and a Worker on the free plan takes request bodies of up to
/// 100 MB.
pub const MAX_BODY: u64 = 64 << 20;

// ---- base64url and hex (specs/README.md, Verus: H1, H2; B1 to B3 trusted) ----

verus! {

/// base64url's length: 4 characters for 3 bytes, rounded up, no padding.
pub open spec fn b64_len(n: nat) -> nat {
    (4 * n + 2) / 3
}

/// base64url's alphabet: `A`-`Z`, `a`-`z`, `0`-`9`, `-`, `_`.
pub open spec fn b64_char(c: u8) -> bool {
    (b'A' <= c <= b'Z') || (b'a' <= c <= b'z') || (b'0' <= c <= b'9') || c == b'-' || c == b'_'
}

/// What `b64` makes of `bytes`, and what `unb64` makes of a text's bytes: the `base64` crate,
/// not read by Verus.
pub uninterp spec fn b64_spec(bytes: Seq<u8>) -> Seq<u8>;

pub uninterp spec fn unb64_spec(text: Seq<u8>) -> Option<Seq<u8>>;

/// Trusted: what the proofs assume of the `base64` crate, each checked by a property test
/// (`tests::base64_is_what_the_proofs_assume`). B1: its length is `b64_len`; B2: `unb64` reads
/// it back; B3: it's all of base64url's alphabet (so ASCII, no space, no line break).
pub broadcast axiom fn axiom_b64(bytes: Seq<u8>)
    ensures
        #[trigger] b64_spec(bytes).len() == b64_len(bytes.len()),
        unb64_spec(b64_spec(bytes)) == Some(bytes),
        forall|i: int| 0 <= i < b64_spec(bytes).len() ==> b64_char(#[trigger] b64_spec(bytes)[i]),
;

/// Base64url without padding: how keys, nonces, signatures and sealed blobs travel.
#[verifier::external_body]
pub fn b64(bytes: &[u8]) -> (text: String)
    ensures
        is_ascii_chars(text@),
        encode_utf8(text@) == b64_spec(bytes@),
{
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// `b64`, read back; `None` for anything else (padding, other alphabets, bad length).
#[verifier::external_body]
pub fn unb64(text: &str) -> (bytes: Option<Vec<u8>>)
    ensures
        match bytes {
            Some(v) => unb64_spec(text.spec_bytes()) == Some(v@),
            None => unb64_spec(text.spec_bytes()) is None,
        },
{
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .ok()
}

/// `unb64` of exactly `N` bytes.
pub fn unb64_exact<const N: usize>(text: &str) -> (bytes: Option<[u8; N]>)
    ensures
        match bytes {
            Some(a) => unb64_spec(text.spec_bytes()) == Some(a@),
            None => !(unb64_spec(text.spec_bytes()) matches Some(v) && v.len() == N),
        },
{
    match unb64(text) {
        Some(v) if v.len() == N => {
            let mut out = [0u8; N];
            let mut i = 0;
            while i < N
                invariant
                    i <= N == v.len(),
                    out@.len() == N,
                    forall|k: int| 0 <= k < i ==> out@[k] == v@[k],
                decreases N - i,
            {
                out[i] = v[i];
                i += 1;
            }
            assert(out@ =~= v@);
            Some(out)
        },
        _ => None,
    }
}

/// A hex digit: `0`-`9`, `a`-`f`.
pub open spec fn hex_digit(n: u8) -> u8 {
    if n < 10 {
        (b'0' + n) as u8
    } else {
        (b'a' + n - 10) as u8
    }
}

/// Lowercase hex of `bytes`: two digits each, the high half first.
pub open spec fn hex_spec(bytes: Seq<u8>) -> Seq<u8> {
    Seq::new(
        2 * bytes.len(),
        |i: int| if i % 2 == 0 { hex_digit(bytes[i / 2] / 16) } else { hex_digit(bytes[i / 2] % 16) },
    )
}

proof fn lemma_hex_injective(a: Seq<u8>, b: Seq<u8>)
    requires
        a.len() == b.len(),
        hex_spec(a) == hex_spec(b),
    ensures
        a == b,
{
    assert forall|i: int| 0 <= i < a.len() implies a[i] == b[i] by {
        assert((2 * i) / 2 == i && (2 * i) % 2 == 0);
        assert((2 * i + 1) / 2 == i && (2 * i + 1) % 2 == 1);
        let (x, y) = (a[i], b[i]);
        assert(hex_spec(a)[2 * i] == hex_digit(x / 16));
        assert(hex_spec(b)[2 * i] == hex_digit(y / 16));
        assert(hex_spec(a)[2 * i + 1] == hex_digit(x % 16));
        assert(hex_spec(b)[2 * i + 1] == hex_digit(y % 16));
        lemma_digit_injective(x / 16, y / 16);
        lemma_digit_injective(x % 16, y % 16);
        assert(x == 16 * (x / 16) + x % 16 && y == 16 * (y / 16) + y % 16) by (nonlinear_arith);
    }
    assert(a =~= b);
}

proof fn lemma_digit_injective(m: u8, n: u8)
    requires
        m < 16,
        n < 16,
        hex_digit(m) == hex_digit(n),
    ensures
        m == n,
{
}

fn digit(n: u8) -> (d: u8)
    requires
        n < 16,
    ensures
        d == hex_digit(n),
{
    if n < 10 {
        b'0' + n
    } else {
        b'a' + (n - 10)
    }
}

#[allow(clippy::manual_range_contains)] // Verus reads comparisons, not `RangeInclusive`.
fn undigit(d: u8) -> (n: Option<u8>)
    ensures
        match n {
            Some(n) => n < 16 && hex_digit(n) == d,
            None => forall|m: u8| m < 16 ==> hex_digit(m) != d,
        },
{
    if b'0' <= d && d <= b'9' {
        Some(d - b'0')
    } else if b'a' <= d && d <= b'f' {
        Some(d - b'a' + 10)
    } else {
        None
    }
}

/// Lowercase hex.
pub fn hex(bytes: &[u8]) -> (text: String)
    ensures
        is_ascii_chars(text@),
        encode_utf8(text@) == hex_spec(bytes@),
{
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    let mut i = 0;
    while i < bytes.len()
        invariant
            i <= bytes.len(),
            out@.len() == 2 * i,
            forall|j: int| 0 <= j < 2 * i ==> (#[trigger] out@[j]) as u8 == hex_spec(bytes@)[j] && out@[j] <= '\u{7f}',
        decreases bytes.len() - i,
    {
        let b = bytes[i];
        // Injected bug (`--cfg verus_bug_hex_low_first`): the halves swapped.
        #[cfg(verus_bug_hex_low_first)]
        let (high, low) = (b % 16, b / 16);
        #[cfg(not(verus_bug_hex_low_first))]
        let (high, low) = (b / 16, b % 16);
        out.push(digit(high) as char);
        out.push(digit(low) as char);
        proof {
            assert((2 * i as int) / 2 == i && (2 * i as int) % 2 == 0);
            assert((2 * i as int + 1) / 2 == i && (2 * i as int + 1) % 2 == 1);
        }
        i += 1;
    }
    proof {
        assert(is_ascii_chars(out@));
        is_ascii_chars_encode_utf8(out@);
        assert(encode_utf8(out@) =~= hex_spec(bytes@));
    }
    out
}

/// Lowercase hex of exactly `N` bytes, read back.
#[allow(clippy::manual_is_multiple_of)] // Verus doesn't read `is_multiple_of`.
pub fn unhex<const N: usize>(text: &str) -> (bytes: Option<[u8; N]>)
    ensures
        // H1: only what `hex` writes is read, and it reads back the bytes it was made from.
        bytes matches Some(out) ==> hex_spec(out@) == text.spec_bytes(),
        // H2: whatever `hex` writes of `N` bytes is read back to them.
        forall|b: Seq<u8>| b.len() == N && hex_spec(b) == text.spec_bytes() ==> (bytes matches Some(out) && out@ == b),
{
    let digits = text.as_bytes();
    if digits.len() % 2 != 0 || digits.len() / 2 != N {
        return None;
    }
    let mut out = [0u8; N];
    let mut i = 0;
    while i < N
        invariant
            i <= N,
            digits.len() == 2 * N,
            digits@ == text.spec_bytes(),
            out@.len() == N,
            forall|j: int| 0 <= j < i ==> hex_digit(#[trigger] out@[j] / 16) == digits@[2 * j] && hex_digit(out@[j] % 16) == digits@[2 * j + 1],
        decreases N - i,
    {
        let high = match undigit(digits[2 * i]) {
            Some(h) => h,
            None => {
                proof {
                    assert forall|b: Seq<u8>| b.len() == N implies hex_spec(b) != text.spec_bytes() by {
                        assert(hex_spec(b)[2 * i as int] == hex_digit(b[i as int] / 16));
                    }
                }
                return None;
            },
        };
        let low = match undigit(digits[2 * i + 1]) {
            Some(l) => l,
            None => {
                proof {
                    assert forall|b: Seq<u8>| b.len() == N implies hex_spec(b) != text.spec_bytes() by {
                        assert((2 * i as int + 1) / 2 == i && (2 * i as int + 1) % 2 == 1);
                        assert(hex_spec(b)[2 * i + 1] == hex_digit(b[i as int] % 16));
                    }
                }
                return None;
            },
        };
        out[i] = high * 16 + low;
        assert((high * 16 + low) as u8 / 16 == high && (high * 16 + low) as u8 % 16 == low);
        i += 1;
    }
    proof {
        assert forall|j: int| 0 <= j < 2 * N implies hex_spec(out@)[j] == digits@[j] by {
            assert(j == 2 * (j / 2) + j % 2);
        }
        assert(hex_spec(out@) =~= digits@);
        assert forall|b: Seq<u8>| b.len() == N && hex_spec(b) == text.spec_bytes() implies out@ == b by {
            lemma_hex_injective(out@, b);
        }
    }
    Some(out)
}

/// `text` split after its first `n` bytes, all ASCII. Trusted: std's `str::split_at`, which
/// splits there without panicking (an ASCII byte is a whole character), as
/// `tests::split_after_ascii_is_what_the_proofs_assume` checks.
#[verifier::external_body]
pub(crate) fn split_after_ascii(text: &str, n: usize) -> (parts: (&str, &str))
    requires
        n <= text.spec_bytes().len(),
        forall|k: int| 0 <= k < n ==> #[trigger] text.spec_bytes()[k] < 0x80,
    ensures
        parts.0.spec_bytes() == text.spec_bytes().subrange(0, n as int),
        parts.1.spec_bytes() == text.spec_bytes().subrange(n as int, text.spec_bytes().len() as int),
{
    text.split_at(n)
}

/// Trusted: std's `String::with_capacity` makes an empty string.
pub assume_specification[ String::with_capacity ](capacity: usize) -> (s: String)
    ensures
        s@ == Seq::<char>::empty(),
;

} // verus!

/// SHA-256, the hash R2 checks a write against (`docs/research/sync-server.md` §4.2).
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).into()
}

/// Fresh random bytes from the system.
#[cfg(feature = "random")]
pub fn random<const N: usize>() -> std::io::Result<[u8; N]> {
    let mut out = [0u8; N];
    getrandom::getrandom(&mut out)
        .map_err(|e| std::io::Error::other(format!("no randomness: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_base64url_read_back_and_refuse_anything_else() {
        let bytes = [0u8, 1, 0x7f, 0x80, 0xfe, 0xff];
        assert_eq!(hex(&bytes), "00017f80feff");
        assert_eq!(unhex::<6>("00017f80feff"), Some(bytes));
        assert_eq!(unhex::<6>("00017F80FEFF"), None, "uppercase");
        assert_eq!(unhex::<6>("00017f80fe"), None, "short");
        assert_eq!(unb64(&b64(&bytes)).as_deref(), Some(&bytes[..]));
        assert_eq!(b64(&[0xfb, 0xff]), "-_8");
        assert_eq!(unb64("+/8"), None, "standard alphabet");
        assert_eq!(unb64("-_8="), None, "padding");
        assert_eq!(unb64_exact::<3>(&b64(&[1, 2])), None);
    }

    proptest::proptest! {
        /// B1 to B3, the `base64` crate as the proofs take it (`axiom_b64`): its length, that
        /// `unb64` reads it back, its alphabet.
        #[test]
        fn base64_is_what_the_proofs_assume(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..300)) {
            let text = b64(&bytes);
            proptest::prop_assert_eq!(text.len(), (4 * bytes.len()).div_ceil(3));
            proptest::prop_assert_eq!(unb64(&text), Some(bytes.clone()));
            proptest::prop_assert!(text.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'), "{text}");
            proptest::prop_assert_eq!(unb64_exact::<16>(&text).map(Vec::from), (bytes.len() == 16).then_some(bytes));
        }

        /// `split_after_ascii` (std's `str::split_at`) after ASCII bytes, and
        /// `String::with_capacity`, as the proofs take them.
        #[test]
        fn split_after_ascii_is_what_the_proofs_assume(head in "[\\x00-\\x7f]{0,40}", tail in proptest::prelude::any::<String>(), capacity in 0usize..1000) {
            let text = format!("{head}{tail}");
            let (a, b) = split_after_ascii(&text, head.len());
            proptest::prop_assert_eq!((a, b), (head.as_str(), tail.as_str()));
            proptest::prop_assert_eq!(String::with_capacity(capacity), "");
        }

        /// H1 and H2 over the compiled code, as a cross-check of the proof.
        #[test]
        fn hex_reads_back_exactly_what_it_wrote(bytes in proptest::array::uniform32(proptest::num::u8::ANY), text in "[0-9a-fA-F]{64}") {
            proptest::prop_assert_eq!(unhex::<32>(&hex(&bytes)), Some(bytes));
            if let Some(read) = unhex::<32>(&text) {
                proptest::prop_assert_eq!(hex(&read), text);
            }
        }
    }
}
