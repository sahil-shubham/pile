//! Every request a device sends is signed (`docs/research/sync-server.md` §4.2), rather than a
//! token being handed out: removal takes effect on the next request, and a request seen in
//! passing can't be sent again (`replay`) or changed.
//!
//! The headers:
//!
//! | Header | Holds |
//! |---|---|
//! | `Pile-Key` | The device's public key, base64url: the server checks the signature before it looks anything up |
//! | `Pile-Time` | Unix seconds, by the server's clock as the device last heard it |
//! | `Pile-Nonce` | 16 random bytes, base64url, never sent twice |
//! | `Pile-Content-SHA256` | The body's SHA-256, hex (of nothing, for a request without one) |
//! | `Pile-Signature` | Ed25519 over `canonical`, base64url |
//!
//! The body's hash is signed but not hashed again by a Worker: it hands the hash to R2, which
//! refuses a write whose bytes don't match it, so a 32 MiB write costs the Worker no CPU for
//! it; the native server hashes as it streams.

use vstd::prelude::*;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;

use crate::device::{DeviceId, DeviceKey, DevicePublic};

pub const KEY: &str = "Pile-Key";
pub const TIME: &str = "Pile-Time";
pub const NONCE: &str = "Pile-Nonce";
pub const CONTENT_SHA256: &str = "Pile-Content-SHA256";
pub const SIGNATURE: &str = "Pile-Signature";

/// The SHA-256 of an empty body, hex.
pub const EMPTY_SHA256: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// What a request is, as signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub key: DevicePublic,
    pub time: i64,
    pub nonce: [u8; 16],
    pub content_sha256: [u8; 32],
}

impl Signed {
    pub fn device(&self) -> DeviceId {
        self.key.id()
    }
}

/// Why a request's signature wasn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsigned {
    /// A header is missing or isn't well formed.
    Malformed(&'static str),
    /// The signature isn't the key's over this request.
    BadSignature,
}

/// The bytes signed: a label, then the request's parts, one per line. `target` is the path and
/// query exactly as sent (pile's names need no escaping, `names::valid`), and can't hold a line
/// break, so no two requests sign the same bytes.
pub fn canonical(
    method: &str,
    target: &str,
    time: i64,
    nonce: &[u8; 16],
    content_sha256: &[u8; 32],
) -> Vec<u8> {
    format!(
        "pile-request-1\n{method}\n{target}\n{time}\n{}\n{}",
        crate::b64(nonce),
        crate::hex(content_sha256)
    )
    .into_bytes()
}

verus! {

/// R1 (specs/README.md, Verus): a method and target that can be signed: an uppercase token, and
/// printable ASCII without spaces, starting with `/`. Neither holds a line break, so
/// `canonical`'s lines can't run into each other.
pub open spec fn signable_spec(method: Seq<u8>, target: Seq<u8>) -> bool {
    &&& method.len() > 0 && forall|i: int| 0 <= i < method.len() ==> b'A' <= #[trigger] method[i] <= b'Z'
    &&& target.len() > 0 && target[0] == b'/'
    &&& forall|i: int| 0 <= i < target.len() ==> 0x21 <= #[trigger] target[i] <= 0x7e
}

/// A method and target that can be signed: an uppercase token, and printable ASCII without
/// spaces.
pub fn signable(method: &str, target: &str) -> (ok: bool)
    ensures
        ok == signable_spec(method.spec_bytes(), target.spec_bytes()),
        ok ==> forall|i: int| 0 <= i < target.spec_bytes().len() ==> #[trigger] target.spec_bytes()[i] != b'\n',
{
    let m = method.as_bytes();
    let t = target.as_bytes();
    // Injected bug (`--cfg verus_bug_request_space`): a space in the target is let through.
    #[cfg(verus_bug_request_space)]
    let graphic = all_within(t, 0x20, 0x7e);
    #[cfg(not(verus_bug_request_space))]
    let graphic = all_within(t, 0x21, 0x7e);
    !m.is_empty() && all_within(m, b'A', b'Z') && !t.is_empty() && t[0] == b'/' && graphic
}

/// Whether every byte of `s` is in `low..=high`.
fn all_within(s: &[u8], low: u8, high: u8) -> (ok: bool)
    ensures
        ok == forall|i: int| 0 <= i < s.len() ==> low <= #[trigger] s@[i] <= high,
{
    let mut i = 0;
    while i < s.len()
        invariant
            i <= s.len(),
            forall|k: int| 0 <= k < i ==> low <= #[trigger] s@[k] <= high,
        decreases s.len() - i,
    {
        if !(low <= s[i] && s[i] <= high) {
            assert(!(low <= s@[i as int] <= high));
            return false;
        }
        i += 1;
    }
    true
}

/// The value of decimal digits.
pub open spec fn decimal(digits: Seq<u8>) -> int
    decreases digits.len(),
{
    if digits.len() == 0 {
        0
    } else {
        decimal(digits.drop_last()) * 10 + (digits.last() - b'0')
    }
}

pub open spec fn pow10(n: nat) -> int
    decreases n,
{
    if n == 0 {
        1
    } else {
        10 * pow10((n - 1) as nat)
    }
}

proof fn lemma_pow10_grows(i: nat, j: nat)
    requires
        i <= j,
    ensures
        1 <= pow10(i) <= pow10(j),
    decreases j - i,
{
    if i < j {
        lemma_pow10_grows(i, (j - 1) as nat);
    } else {
        lemma_pow10_positive(i);
    }
}

proof fn lemma_pow10_positive(n: nat)
    ensures
        pow10(n) >= 1,
    decreases n,
{
    if n > 0 {
        lemma_pow10_positive((n - 1) as nat);
    }
}

/// The longest `Pile-Time` taken: twelve digits, more than enough until the year 33658.
pub const MAX_TIME_DIGITS: usize = 12;

/// R2: `Pile-Time` is 1 to 12 ASCII digits, read as decimal: never negative, never past
/// 999 999 999 999, and whatever the digits say.
pub open spec fn time_post(text: Seq<u8>, time: Option<i64>) -> bool {
    &&& time is Some <==> (1 <= text.len() <= MAX_TIME_DIGITS && forall|i: int| 0 <= i < text.len() ==> b'0' <= #[trigger] text[i] <= b'9')
    &&& time matches Some(t) ==> t == decimal(text) && 0 <= t < pow10(MAX_TIME_DIGITS as nat)
}

/// A `Pile-Time` header's value: Unix seconds.
#[allow(clippy::manual_range_contains)] // Verus reads comparisons, not `RangeInclusive`.
pub fn parse_time(text: &str) -> (time: Option<i64>)
    ensures
        time_post(text.spec_bytes(), time),
{
    let s = text.as_bytes();
    if s.is_empty() || s.len() > MAX_TIME_DIGITS {
        return None;
    }
    let mut value: i64 = 0;
    let mut i = 0;
    while i < s.len()
        invariant
            i <= s.len() <= MAX_TIME_DIGITS,
            s@ == text.spec_bytes(),
            0 <= value < pow10(i as nat),
            value == decimal(s@.subrange(0, i as int)),
            forall|k: int| 0 <= k < i ==> b'0' <= #[trigger] s@[k] <= b'9',
        decreases s.len() - i,
    {
        let b = s[i];
        if !(b'0' <= b && b <= b'9') {
            return None;
        }
        proof {
            lemma_pow10_grows(i as nat, 11);
            assert(pow10(11) == 100_000_000_000) by (compute_only);
            assert(s@.subrange(0, i + 1).drop_last() =~= s@.subrange(0, i as int));
        }
        value = value * 10 + (b - b'0') as i64;
        i += 1;
    }
    proof {
        assert(s@.subrange(0, s.len() as int) =~= s@);
        lemma_pow10_grows(i as nat, MAX_TIME_DIGITS as nat);
    }
    Some(value)
}

} // verus!

/// The headers that sign a request, in the order they're listed above.
pub fn sign(
    key: &DeviceKey,
    method: &str,
    target: &str,
    time: i64,
    nonce: &[u8; 16],
    content_sha256: &[u8; 32],
) -> [(&'static str, String); 5] {
    debug_assert!(signable(method, target), "{method} {target}");
    let signature = key.sign(&canonical(method, target, time, nonce, content_sha256));
    [
        (KEY, key.public().to_b64()),
        (TIME, time.to_string()),
        (NONCE, crate::b64(nonce)),
        (CONTENT_SHA256, crate::hex(content_sha256)),
        (SIGNATURE, crate::b64(&signature)),
    ]
}

/// The request's signature checked: who signed it, when, with which nonce and body hash. Says
/// nothing yet of whether the device is one the server knows, or the time is near: that's the
/// server's (`replay`).
pub fn verify<'a>(
    method: &str,
    target: &str,
    header: impl Fn(&str) -> Option<&'a str>,
) -> Result<Signed, Unsigned> {
    if !signable(method, target) {
        return Err(Unsigned::Malformed("method or target"));
    }
    let key = header(KEY)
        .and_then(DevicePublic::from_b64)
        .ok_or(Unsigned::Malformed(KEY))?;
    let time = header(TIME)
        .and_then(parse_time)
        .ok_or(Unsigned::Malformed(TIME))?;
    let nonce = header(NONCE)
        .and_then(crate::unb64_exact::<16>)
        .ok_or(Unsigned::Malformed(NONCE))?;
    let content_sha256 = header(CONTENT_SHA256)
        .and_then(crate::unhex::<32>)
        .ok_or(Unsigned::Malformed(CONTENT_SHA256))?;
    let signature = header(SIGNATURE)
        .and_then(crate::unb64_exact::<64>)
        .ok_or(Unsigned::Malformed(SIGNATURE))?;
    let message = canonical(method, target, time, &nonce, &content_sha256);
    if !key.verifies(&message, &signature) {
        return Err(Unsigned::BadSignature);
    }
    Ok(Signed {
        key,
        time,
        nonce,
        content_sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> DeviceKey {
        DeviceKey::from_seed(&[7; 32])
    }

    fn headers<'a>(signed: &'a [(&'static str, String); 5]) -> impl Fn(&str) -> Option<&'a str> + 'a {
        move |name| {
            signed
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }
    }

    /// The vector a client in another language (the browser clipper) checks against: these
    /// inputs sign to exactly these headers. Checked against another Ed25519 (Node's
    /// `crypto.sign`) and `shasum -a 256`, not only against this code.
    #[test]
    fn a_request_signs_to_the_pinned_vector() {
        let target = "/v1/o/c/0123456789abcdef0123456789abcdef";
        let body = crate::sha256(b"sealed bytes");
        assert_eq!(
            String::from_utf8(canonical("PUT", target, 1_793_000_000, &[9; 16], &body)).unwrap(),
            "pile-request-1\nPUT\n/v1/o/c/0123456789abcdef0123456789abcdef\n1793000000\n\
             CQkJCQkJCQkJCQkJCQkJCQ\nf35cf5b361b0eaf7b0c02e75808e260e3f379c4745abe45552ba768e85687749"
        );
        let signed = sign(&key(), "PUT", target, 1_793_000_000, &[9; 16], &body);
        let text: Vec<String> = signed.iter().map(|(n, v)| format!("{n}: {v}")).collect();
        assert_eq!(
            text,
            [
                "Pile-Key: 6kpsY-KcUgq-9VB7Ey7F-ZVHdq6-vnuSQh7qaRRG0iw",
                "Pile-Time: 1793000000",
                "Pile-Nonce: CQkJCQkJCQkJCQkJCQkJCQ",
                "Pile-Content-SHA256: f35cf5b361b0eaf7b0c02e75808e260e3f379c4745abe45552ba768e85687749",
                "Pile-Signature: ehziV9hRRZXKzIzazRyMaJ2IaFLRBkbNTRfKbObs6bIz9xJi8bKSUlQDqJiHkq0_uwmjgyGDuOIm8FCoN36jDw",
            ]
        );
    }

    #[test]
    fn a_signed_request_verifies_and_any_change_to_it_doesnt() {
        let body = crate::sha256(b"{}");
        let signed = sign(&key(), "POST", "/v1/invites", 100, &[1; 16], &body);
        let got = verify("POST", "/v1/invites", headers(&signed)).unwrap();
        assert_eq!(got.device(), key().id());
        assert_eq!((got.time, got.nonce, got.content_sha256), (100, [1; 16], body));

        // Another method, target, or any header changed: refused.
        assert_eq!(verify("PUT", "/v1/invites", headers(&signed)), Err(Unsigned::BadSignature));
        assert_eq!(verify("POST", "/v1/invites?x", headers(&signed)), Err(Unsigned::BadSignature));
        for (i, changed) in [
            (1, "101".to_owned()),
            (2, crate::b64(&[2; 16])),
            (3, crate::hex(&crate::sha256(b"[]"))),
            (0, DeviceKey::from_seed(&[8; 32]).public().to_b64()),
        ] {
            let mut other = signed.clone();
            other[i].1 = changed;
            assert_eq!(verify("POST", "/v1/invites", headers(&other)), Err(Unsigned::BadSignature), "{i}");
        }
        // Missing or malformed headers name themselves.
        let mut other = signed.clone();
        other[4].1 = "!".into();
        assert_eq!(verify("POST", "/v1/invites", headers(&other)), Err(Unsigned::Malformed(SIGNATURE)));
        other = signed.clone();
        other[1].1 = "-5".into();
        assert_eq!(verify("POST", "/v1/invites", headers(&other)), Err(Unsigned::Malformed(TIME)));
        assert_eq!(verify("POST", "/v1/invites", |_| None), Err(Unsigned::Malformed(KEY)));
        assert_eq!(verify("POST", "/v1/a b", headers(&signed)), Err(Unsigned::Malformed("method or target")));
    }

    #[test]
    fn the_empty_body_hash_is_sha256_of_nothing() {
        assert_eq!(crate::hex(&crate::sha256(b"")), EMPTY_SHA256);
    }
}
