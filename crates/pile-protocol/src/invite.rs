//! A one-time invite (`docs/research/sync-server.md` §4.4): what a QR code holds, and the
//! proofs the device that scans it makes.
//!
//! The code is `pile:j1.` and base64url of: one byte of flags, the invite's id (16 bytes), its
//! secret (16 bytes), and the server's address. At most `MAX_TEXT` characters, so it fits a
//! version 8 QR code at medium error correction (152 bytes in byte mode): an address of up to
//! `MAX_SERVER` bytes, `https://pile-poc-abcdefgh.sahil-example.workers.dev` with room to spare.
//!
//! From the secret come three keys, each by HKDF-SHA256 with the id as salt:
//!
//! - the **verifier**, which the inviting device gives the server: the joining device proves
//!   it saw the code with `join_proof`, and five wrong proofs end the invite. The verifier
//!   can't be turned back into the secret, so the server can check a proof but not make the
//!   other two;
//! - the **confirm key**: `confirm_proof` tells the inviting device that the device asking is
//!   the one that scanned its code, not one the server made up. Only then does it hand over
//!   the encryption key;
//! - the **PSK** the encryption key is sealed with (`handover`, HPKE's PSK mode), so the device
//!   that opens it knows it came from the inviting device and not from the server.
//!
//! The plan's draft put the inviting device's one-time X25519 key in the code too; the PSK does
//! that job from the secret the code already holds, and leaves 32 more bytes for the address.

use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::device::DevicePublic;

/// How the code starts: pile, a join, format 1.
pub const PREFIX: &str = "pile:j1.";
/// The most characters a code may have: a version 8-M QR code's byte capacity.
pub const MAX_TEXT: usize = 152;
/// The most bytes the server's address may have, so the code stays within `MAX_TEXT`.
pub const MAX_SERVER: usize = (MAX_TEXT - PREFIX.len()) / 4 * 3 - 1 - 16 - 16;
/// How long an invite lasts.
pub const LIFETIME: i64 = 10 * 60;
/// Wrong proofs an invite takes before it's dead.
pub const MISSES: u32 = 5;

/// The joining device already has the encryption key (one moving to the server): it joins
/// with its device key, and nothing is handed over.
pub const HAS_KEY: u8 = 1;
/// The first device of a server that has none (its setup code): no device is there to
/// confirm, so it's a device as soon as it proves the code.
pub const SETUP: u8 = 2;

#[derive(Clone, PartialEq, Eq)]
pub struct Invite {
    pub flags: u8,
    pub id: [u8; 16],
    pub secret: [u8; 16],
    /// `https://…`, or `http://` to this machine or a Tailscale `*.ts.net` name (`server_ok`).
    pub server: String,
}

impl std::fmt::Debug for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invite")
            .field("flags", &self.flags)
            .field("id", &crate::hex(&self.id))
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

/// Why a code wasn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    NotAnInvite,
    /// A newer kind of code than this build reads.
    Newer,
    TooLong,
    BadServer,
}

impl std::fmt::Display for Unreadable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Unreadable::NotAnInvite => "that isn't a pile invite",
            Unreadable::Newer => "that invite is from a newer pile: update pile on this device",
            Unreadable::TooLong => "that invite is too long to be one pile made",
            Unreadable::BadServer => "that invite names a server pile won't talk to",
        })
    }
}

/// An address pile sends signed requests to: `https://<host>[:port][/path]` anywhere, plain
/// `http://` only to this machine (`localhost`, `127.x`, `[::1]`) or a Tailscale MagicDNS name
/// (`<machine>.<tailnet>.ts.net`), whose traffic WireGuard carries encrypted. A bare
/// `100.64.0.0/10` address isn't taken in the clear: that range is also carrier-grade NAT,
/// where it's someone else's network. No query, no fragment, no trailing slash, no user info.
pub fn server_ok(server: &str) -> bool {
    let (rest, plain) = match server.strip_prefix("https://") {
        Some(rest) => (rest, false),
        None => match server.strip_prefix("http://") {
            Some(rest) => (rest, true),
            None => return false,
        },
    };
    if rest.is_empty()
        || server.ends_with('/')
        || !rest.bytes().all(|b| b.is_ascii_graphic())
        || rest.contains(['?', '#', '@', '\\'])
    {
        return false;
    }
    let authority = rest.split('/').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => match v6.split_once(']') {
            Some((host, port)) if port.is_empty() || port.starts_with(':') => host,
            _ => return false,
        },
        None => authority.split(':').next().unwrap_or(""),
    };
    if host.is_empty() {
        return false;
    }
    if !plain {
        return true;
    }
    let local = host == "localhost" || host == "::1";
    let v4: Vec<u8> = host.split('.').filter_map(|p| p.parse().ok()).collect();
    let loopback = v4.len() == 4 && host.split('.').count() == 4 && v4[0] == 127;
    let tailnet = host.strip_suffix(".ts.net").is_some_and(|name| !name.is_empty() && !name.starts_with('.') && !name.ends_with('.'));
    local || loopback || tailnet
}

impl Invite {
    /// The code: `pile:j1.<base64url>`.
    pub fn code(&self) -> String {
        let mut bytes = Vec::with_capacity(33 + self.server.len());
        bytes.push(self.flags);
        bytes.extend_from_slice(&self.id);
        bytes.extend_from_slice(&self.secret);
        bytes.extend_from_slice(self.server.as_bytes());
        format!("{PREFIX}{}", crate::b64(&bytes))
    }

    /// A code read back; surrounding space (a pasted line) is ignored.
    pub fn parse(text: &str) -> Result<Invite, Unreadable> {
        let text = text.trim();
        let Some(body) = text.strip_prefix(PREFIX) else {
            return Err(match text.strip_prefix("pile:j") {
                Some(rest) if rest.starts_with(|c: char| c.is_ascii_digit()) => Unreadable::Newer,
                _ => Unreadable::NotAnInvite,
            });
        };
        if text.len() > MAX_TEXT {
            return Err(Unreadable::TooLong);
        }
        let bytes = crate::unb64(body).ok_or(Unreadable::NotAnInvite)?;
        if bytes.len() < 33 {
            return Err(Unreadable::NotAnInvite);
        }
        let server = String::from_utf8(bytes[33..].to_vec()).map_err(|_| Unreadable::BadServer)?;
        if !server_ok(&server) {
            return Err(Unreadable::BadServer);
        }
        Ok(Invite {
            flags: bytes[0],
            id: bytes[1..17].try_into().expect("16 bytes"),
            secret: bytes[17..33].try_into().expect("16 bytes"),
            server,
        })
    }

    /// A fresh invite to `server`.
    #[cfg(feature = "random")]
    pub fn generate(server: &str, flags: u8) -> std::io::Result<Invite> {
        if !server_ok(server) || server.len() > MAX_SERVER {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "a server's address must be https:// (or http:// to this machine), at most \
                     {MAX_SERVER} bytes: {server:?}"
                ),
            ));
        }
        Ok(Invite {
            flags,
            id: crate::random()?,
            secret: crate::random()?,
            server: server.to_owned(),
        })
    }

    pub fn has_key(&self) -> bool {
        self.flags & HAS_KEY != 0
    }

    pub fn setup(&self) -> bool {
        self.flags & SETUP != 0
    }

    fn derive(&self, label: &[u8]) -> [u8; 32] {
        let mut out = [0u8; 32];
        Hkdf::<Sha256>::new(Some(&self.id), &self.secret)
            .expand(label, &mut out)
            .expect("32 bytes");
        out
    }

    /// What the server keeps to check `join_proof`.
    pub fn verifier(&self) -> [u8; 32] {
        self.derive(b"pile invite verifier 1")
    }

    fn confirm_key(&self) -> [u8; 32] {
        self.derive(b"pile invite confirm 1")
    }

    /// The PSK the encryption key is sealed under (`handover`).
    pub fn psk(&self) -> [u8; 32] {
        self.derive(b"pile invite psk 1")
    }

    /// The proof the server checks.
    pub fn join_proof(&self, device: &DevicePublic, hpke: &[u8; 32]) -> [u8; 32] {
        mac(&self.verifier(), &transcript(&self.id, device, hpke))
    }

    /// The proof the inviting device checks.
    pub fn confirm_proof(&self, device: &DevicePublic, hpke: &[u8; 32]) -> [u8; 32] {
        mac(&self.confirm_key(), &transcript(&self.id, device, hpke))
    }

    /// Whether `proof` is `confirm_proof`'s: the device asking scanned this code.
    pub fn confirms(&self, device: &DevicePublic, hpke: &[u8; 32], proof: &[u8; 32]) -> bool {
        verify_mac(&self.confirm_key(), &transcript(&self.id, device, hpke), proof)
    }
}

/// Whether `proof` is the join proof for `verifier`: the server's check.
pub fn joins(
    verifier: &[u8; 32],
    id: &[u8; 16],
    device: &DevicePublic,
    hpke: &[u8; 32],
    proof: &[u8; 32],
) -> bool {
    verify_mac(verifier, &transcript(id, device, hpke), proof)
}

/// Six digits both devices show while one joins: from SHA-256 of `pile compare 1` and the
/// transcript, so they agree only when the inviting device sees the claim the joining device
/// made (its key, its one-time key). Shown `123 456`; the person compares them before the key
/// is handed over, which catches a code someone else scanned and raced in with.
pub fn compare_code(id: &[u8; 16], device: &DevicePublic, hpke: &[u8; 32]) -> String {
    let mut message = b"pile compare 1".to_vec();
    message.extend_from_slice(&transcript(id, device, hpke));
    let hash = crate::sha256(&message);
    let n = u32::from_be_bytes([hash[0], hash[1], hash[2], hash[3]]) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

/// What both proofs are over: the invite, the joining device's key, and the key the
/// encryption key will be sealed to, so a proof for one pair can't be used for another.
pub fn transcript(id: &[u8; 16], device: &DevicePublic, hpke: &[u8; 32]) -> Vec<u8> {
    let mut t = b"pile-join-1".to_vec();
    t.extend_from_slice(id);
    t.extend_from_slice(&device.to_bytes());
    t.extend_from_slice(hpke);
    t
}

fn mac(key: &[u8; 32], message: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("any key length");
    m.update(message);
    m.finalize().into_bytes().into()
}

/// In constant time.
fn verify_mac(key: &[u8; 32], message: &[u8], proof: &[u8; 32]) -> bool {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("any key length");
    m.update(message);
    m.verify_slice(proof).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceKey;

    fn invite(server: &str) -> Invite {
        Invite {
            flags: HAS_KEY,
            id: [1; 16],
            secret: [2; 16],
            server: server.into(),
        }
    }

    #[test]
    fn a_code_reads_back_and_fits_a_version_8_qr_code() {
        let longest = format!("https://{}", "a".repeat(MAX_SERVER - 8));
        for server in ["https://pile-poc-abcdefgh.example.workers.dev", "http://127.0.0.1:8080", &longest] {
            let code = invite(server).code();
            assert!(code.len() <= MAX_TEXT, "{} > {MAX_TEXT}: {code}", code.len());
            assert_eq!(Invite::parse(&format!(" {code}\n")).unwrap(), invite(server));
        }
        assert_eq!(MAX_SERVER, 75);
        // An address like Sahil's today: 104 characters.
        assert_eq!(invite("https://pile-j0urnal1.example.workers.dev").code().len(), 104);
    }

    #[test]
    fn a_code_pinned_vector() {
        assert_eq!(
            invite("https://pile.example").code(),
            "pile:j1.AQEBAQEBAQEBAQEBAQEBAQECAgICAgICAgICAgICAgICaHR0cHM6Ly9waWxlLmV4YW1wbGU"
        );
    }

    #[test]
    fn what_isnt_a_code_or_names_a_server_in_the_clear_is_refused() {
        assert_eq!(Invite::parse("pile-sync:{}"), Err(Unreadable::NotAnInvite));
        assert_eq!(Invite::parse("pile:j2.AAAA"), Err(Unreadable::Newer));
        assert_eq!(Invite::parse("pile:j1.AAAA"), Err(Unreadable::NotAnInvite));
        assert_eq!(Invite::parse(&format!("pile:j1.{}", "A".repeat(200))), Err(Unreadable::TooLong));
        let refused = [
            "http://example.com",
            "ftp://x",
            "https://",
            "https://x/",
            "https://u@x",
            "https://x?q",
            "http://100.200.1.1",
            "http://127.0.0.1.evil.com",
            // Carrier-grade NAT shares Tailscale's range: someone else's network, in the clear.
            "http://100.101.2.3",
            "http://ts.net",
            "http://mac.ts.net.evil.com",
        ];
        for server in refused {
            assert!(!server_ok(server), "{server}");
            assert_eq!(Invite::parse(&invite(server).code()), Err(Unreadable::BadServer), "{server}");
        }
        for server in ["https://x.workers.dev", "http://localhost:8080", "http://127.0.0.1:1", "http://mac.tail1234.ts.net:8080", "http://[::1]:80", "https://h:443/pile"] {
            assert!(server_ok(server), "{server}");
        }
    }

    #[test]
    fn the_proofs_hold_for_this_device_and_key_only_and_the_server_cant_make_the_confirm() {
        let inv = invite("https://x");
        let phone = DeviceKey::from_seed(&[3; 32]).public();
        let other = DeviceKey::from_seed(&[4; 32]).public();
        let hpke = [5u8; 32];
        let proof = inv.join_proof(&phone, &hpke);
        assert!(joins(&inv.verifier(), &inv.id, &phone, &hpke, &proof));
        assert!(!joins(&inv.verifier(), &inv.id, &other, &hpke, &proof));
        assert!(!joins(&inv.verifier(), &inv.id, &phone, &[6; 32], &proof));
        assert!(!joins(&inv.verifier(), &[9; 16], &phone, &hpke, &proof));
        let confirm = inv.confirm_proof(&phone, &hpke);
        assert!(inv.confirms(&phone, &hpke, &confirm));
        assert!(!inv.confirms(&other, &hpke, &confirm));
        // What the server holds makes the join proof, never the confirm proof or the PSK.
        assert_ne!(confirm, proof);
        assert_ne!(inv.psk(), inv.verifier());
        assert!(!inv.confirms(&phone, &hpke, &proof));
    }

    #[test]
    fn both_devices_show_the_same_comparison_code_only_for_the_same_claim() {
        let inv = invite("https://x");
        let phone = DeviceKey::from_seed(&[3; 32]).public();
        let other = DeviceKey::from_seed(&[4; 32]).public();
        let code = compare_code(&inv.id, &phone, &[5; 32]);
        assert_eq!(code.len(), 7);
        assert!(code.chars().enumerate().all(|(i, c)| if i == 3 { c == ' ' } else { c.is_ascii_digit() }), "{code}");
        assert_eq!(code, compare_code(&inv.id, &phone, &[5; 32]));
        assert_ne!(code, compare_code(&inv.id, &other, &[5; 32]));
        assert_ne!(code, compare_code(&inv.id, &phone, &[6; 32]));
    }
}
