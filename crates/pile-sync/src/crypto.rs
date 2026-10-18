//! Everything leaves the device encrypted, under a key only your devices hold
//! (`docs/PLAN-sync.md`): the bucket sees opaque names and sealed bytes.
//!
//! - One 32-byte master key per pile connection; two keys derived from it with BLAKE3: one names
//!   objects (a keyed hash of what the object is), one seals them.
//! - Sealed: `pile1`, a random 24-byte nonce, then XChaCha20-Poly1305 of the bytes with the
//!   object's logical name as associated data, so an object moved to another name doesn't open.

use std::io;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

const MAGIC: &[u8] = b"pile1";

#[derive(Clone)]
pub struct Keys {
    names: [u8; 32],
    seal: XChaCha20Poly1305,
}

impl Keys {
    pub fn new(master: &[u8; 32]) -> Keys {
        let names = blake3::derive_key("pile sync names v1", master);
        let seal = blake3::derive_key("pile sync data v1", master);
        Keys {
            names,
            seal: XChaCha20Poly1305::new((&seal).into()),
        }
    }

    /// A fresh master key.
    pub fn generate() -> io::Result<[u8; 32]> {
        let mut key = [0u8; 32];
        getrandom::getrandom(&mut key)
            .map_err(|e| io::Error::other(format!("no randomness: {e}")))?;
        Ok(key)
    }

    /// The opaque name for a logical one: 32 hex digits of a keyed hash.
    pub fn name(&self, logical: &str) -> String {
        blake3::keyed_hash(&self.names, logical.as_bytes()).to_hex()[..32].to_owned()
    }

    pub fn seal(&self, logical: &str, bytes: &[u8]) -> io::Result<Vec<u8>> {
        let mut nonce = [0u8; 24];
        getrandom::getrandom(&mut nonce)
            .map_err(|e| io::Error::other(format!("no randomness: {e}")))?;
        let sealed = self
            .seal
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: bytes,
                    aad: logical.as_bytes(),
                },
            )
            .map_err(|_| io::Error::other("sealing failed"))?;
        let mut out = Vec::with_capacity(MAGIC.len() + nonce.len() + sealed.len());
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        Ok(out)
    }

    /// The bytes sealed for `logical`; an error if they were sealed for another name, under
    /// another key, or changed.
    pub fn open(&self, logical: &str, sealed: &[u8]) -> io::Result<Vec<u8>> {
        let bad = || {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{logical} doesn't open with this key"),
            )
        };
        let rest = sealed.strip_prefix(MAGIC).ok_or_else(bad)?;
        if rest.len() < 24 {
            return Err(bad());
        }
        let (nonce, body) = rest.split_at(24);
        self.seal
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: body,
                    aad: logical.as_bytes(),
                },
            )
            .map_err(|_| bad())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_bytes_open_only_under_their_name_and_key() {
        let keys = Keys::new(&[7; 32]);
        let sealed = keys
            .seal("l/a/doc/2026-10-18.log/0", b"the river was low")
            .unwrap();
        assert!(
            !sealed.windows(5).any(|w| w == b"river"),
            "nothing readable leaves"
        );
        assert_eq!(
            keys.open("l/a/doc/2026-10-18.log/0", &sealed).unwrap(),
            b"the river was low"
        );
        assert!(
            keys.open("l/a/doc/2026-10-18.log/1", &sealed).is_err(),
            "moved to another name"
        );
        assert!(
            Keys::new(&[8; 32])
                .open("l/a/doc/2026-10-18.log/0", &sealed)
                .is_err()
        );
        let mut changed = sealed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(keys.open("l/a/doc/2026-10-18.log/0", &changed).is_err());
        assert_eq!(keys.name("x"), keys.name("x"));
        assert_ne!(keys.name("x"), Keys::new(&[8; 32]).name("x"));
    }

    #[test]
    fn cut_short_or_made_up_envelopes_are_refused_without_a_panic() {
        let keys = Keys::new(&[7; 32]);
        let sealed = keys.seal("o/x", b"a snapshot").unwrap();
        // Every cut of a real envelope, the header alone included.
        for len in 0..sealed.len() {
            assert!(keys.open("o/x", &sealed[..len]).is_err(), "cut at {len}");
        }
        let mut longer = sealed.clone();
        longer.push(0);
        assert!(keys.open("o/x", &longer).is_err());
        // Made-up ones: no magic, magic and nothing, a nonce and no tag, noise.
        let mut noise = vec![0u8; 4096];
        getrandom::getrandom(&mut noise).unwrap();
        for bytes in [
            &b""[..],
            b"pile",
            b"pile1",
            &[b"pile1".as_slice(), &[0; 24]].concat(),
            &[b"pile1".as_slice(), &[0; 39]].concat(),
            &[b"pile1".as_slice(), &noise].concat(),
            &noise,
        ] {
            assert!(keys.open("o/x", bytes).is_err());
        }
    }

    #[test]
    fn every_seal_has_its_own_nonce() {
        let keys = Keys::new(&[7; 32]);
        let mut nonces = std::collections::HashSet::new();
        for _ in 0..20_000 {
            let sealed = keys.seal("m/a/1", b"the same bytes").unwrap();
            assert!(nonces.insert(sealed[MAGIC.len()..MAGIC.len() + 24].to_vec()));
        }
    }

    #[test]
    fn one_kind_of_object_never_opens_as_another() {
        // A snapshot, a chunk and a manifest with the same id are three logical names.
        let keys = Keys::new(&[7; 32]);
        let sealed = keys.seal("o/b3:00", b"x").unwrap();
        assert!(keys.open("l/b3:00", &sealed).is_err());
        assert!(keys.open("m/b3:00", &sealed).is_err());
        assert_ne!(keys.name("o/b3:00"), keys.name("l/b3:00"));
    }
}
