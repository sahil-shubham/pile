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

/// The protocol versions this build speaks, newest last.
pub const PROTOCOLS: [u32; 1] = [1];

/// The most bytes an object's body may have through the server: chunks are at most 32 MiB
/// (`pile-sync`'s `MAX_CHUNK`), and a Worker on the free plan takes request bodies of up to
/// 100 MB.
pub const MAX_BODY: u64 = 64 << 20;

/// Base64url without padding: how keys, nonces, signatures and sealed blobs travel.
pub fn b64(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// `b64`, read back; `None` for anything else (padding, other alphabets, bad length).
pub fn unb64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(text)
        .ok()
}

/// `unb64` of exactly `N` bytes.
pub fn unb64_exact<const N: usize>(text: &str) -> Option<[u8; N]> {
    unb64(text)?.try_into().ok()
}

/// Lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}

/// Lowercase hex of exactly `N` bytes, read back.
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits = text.as_bytes();
    if digits.len() != N * 2 {
        return None;
    }
    let digit = |d: u8| match d {
        b'0'..=b'9' => Some(d - b'0'),
        b'a'..=b'f' => Some(d - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; N];
    for (i, &[high, low]) in digits.as_chunks::<2>().0.iter().enumerate() {
        out[i] = digit(high)? << 4 | digit(low)?;
    }
    Some(out)
}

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
}
