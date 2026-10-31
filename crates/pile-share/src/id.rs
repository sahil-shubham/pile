//! A share's id: 128 random bits, written as 26 characters of lowercase base32 (RFC 4648's alphabet, `a`–`z` and
//! `2`–`7`, no padding). Unguessable: the link is the only way to the page, so the id must not be found by
//! trying (2^128 of them), and it says nothing about the note (no name, no date, no order).

use std::fmt;
use std::str::FromStr;

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// The characters an id is written in.
pub const LEN: usize = 26;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ShareId([u8; 16]);

impl ShareId {
    /// A fresh id from the system's random source.
    pub fn random() -> std::io::Result<ShareId> {
        let mut bytes = [0u8; 16];
        getrandom::getrandom(&mut bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(ShareId(bytes))
    }

    pub fn from_bytes(bytes: [u8; 16]) -> ShareId {
        ShareId(bytes)
    }

    pub fn bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Where its files are in the bucket: `p/<id>/`.
    pub fn prefix(&self) -> String {
        format!("p/{self}/")
    }

    /// The bucket name of one of its files: `p/<id>/<file>`.
    pub fn name(&self, file: &str) -> String {
        format!("p/{self}/{file}")
    }
}

impl fmt::Display for ShareId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // 128 bits in 5-bit groups: 25 full groups and 3 bits left, padded with zeros.
        let mut out = [0u8; LEN];
        let (mut buffer, mut bits, mut at) = (0u32, 0u32, 0usize);
        for byte in self.0 {
            buffer = (buffer << 8) | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                out[at] = ALPHABET[((buffer >> bits) & 31) as usize];
                at += 1;
            }
        }
        if bits > 0 {
            out[at] = ALPHABET[((buffer << (5 - bits)) & 31) as usize];
        }
        f.write_str(std::str::from_utf8(&out).map_err(|_| fmt::Error)?)
    }
}

impl fmt::Debug for ShareId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ShareId({self})")
    }
}

/// Not an id: wrong length, a character outside the alphabet, or bits set past the 128th.
#[derive(Debug, PartialEq, Eq)]
pub struct BadId;

impl fmt::Display for BadId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a share id")
    }
}

impl std::error::Error for BadId {}

impl FromStr for ShareId {
    type Err = BadId;

    fn from_str(s: &str) -> Result<ShareId, BadId> {
        if s.len() != LEN {
            return Err(BadId);
        }
        let mut out = [0u8; 16];
        let (mut buffer, mut bits, mut at) = (0u32, 0u32, 0usize);
        for c in s.bytes() {
            let value = ALPHABET.iter().position(|&a| a == c).ok_or(BadId)? as u32;
            buffer = (buffer << 5) | value;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                *out.get_mut(at).ok_or(BadId)? = (buffer >> bits) as u8;
                at += 1;
            }
            buffer &= (1 << bits) - 1;
        }
        // The last character's 2 spare bits must be zero, so each id has one spelling.
        if buffer != 0 || at != 16 {
            return Err(BadId);
        }
        Ok(ShareId(out))
    }
}

impl serde::Serialize for ShareId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> serde::Deserialize<'de> for ShareId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<ShareId, D::Error> {
        let s = String::deserialize(d)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_26_base32_characters_and_reads_back() {
        for _ in 0..200 {
            let id = ShareId::random().unwrap();
            let text = id.to_string();
            assert_eq!(text.len(), LEN);
            assert!(text.bytes().all(|b| ALPHABET.contains(&b)), "{text}");
            assert_eq!(text.parse::<ShareId>(), Ok(id));
        }
    }

    #[test]
    fn known_values_match_rfc_4648() {
        // RFC 4648 §10, lowercased: "f" is "my======", so 0x66 then zeros starts "my".
        let mut bytes = [0u8; 16];
        bytes[0] = 0x66;
        assert!(ShareId::from_bytes(bytes).to_string().starts_with("my"));
        assert_eq!(ShareId::from_bytes([0; 16]).to_string(), "a".repeat(26));
        // 125 bits of `7`s, then the last 3 bits padded with two zeros: 0b11100 is `4`.
        assert_eq!(
            ShareId::from_bytes([0xff; 16]).to_string(),
            format!("{}4", "7".repeat(25))
        );
    }

    #[test]
    fn anything_else_is_not_an_id() {
        let good = ShareId::random().unwrap().to_string();
        assert_eq!(good[..25].parse::<ShareId>(), Err(BadId));
        assert_eq!(format!("{good}a").parse::<ShareId>(), Err(BadId));
        assert_eq!(good.to_uppercase().parse::<ShareId>(), Err(BadId));
        assert_eq!(format!("{}1", &good[..25]).parse::<ShareId>(), Err(BadId));
        // Spare bits set: `7` as the last character is 0b11111, past the 128th bit.
        assert_eq!(
            format!("{}7", "a".repeat(25)).parse::<ShareId>(),
            Err(BadId)
        );
        assert_eq!("../../etc/passwd".parse::<ShareId>(), Err(BadId));
    }

    #[test]
    fn its_files_live_under_p() {
        let id = ShareId::from_bytes([0; 16]);
        assert_eq!(
            id.name("index.html"),
            format!("p/{}/index.html", "a".repeat(26))
        );
        assert_eq!(id.prefix(), format!("p/{}/", "a".repeat(26)));
    }
}
