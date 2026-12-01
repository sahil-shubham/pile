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

use vstd::prelude::*;
use vstd::slice::slice_subrange;
#[cfg(verus_keep_ghost)]
use vstd::string::StringSliceAdditionalSpecFns;
#[cfg(verus_keep_ghost)]
use vstd::utf8::{encode_utf8, is_ascii_chars, is_ascii_chars_encode_utf8};

#[cfg(verus_keep_ghost)]
use crate::{axiom_b64, b64_spec, unb64_spec};
use crate::{b64, unb64};
use crate::device::DevicePublic;

verus! {

/// How the code starts: pile, a join, format 1.
#[allow(clippy::redundant_static_lifetimes)] // Verus wants the lifetime said.
pub const PREFIX: &'static str = "pile:j1.";
/// The most characters a code may have: a version 8-M QR code's byte capacity.
pub const MAX_TEXT: usize = 152;
/// The most bytes the server's address may have, so the code stays within `MAX_TEXT`.
// Injected bug (`--cfg verus_bug_invite_max_server`): one byte more than fits.
#[cfg(not(verus_bug_invite_max_server))]
pub const MAX_SERVER: usize = (MAX_TEXT - PREFIX_LEN) / 4 * 3 - 1 - 16 - 16;
#[cfg(verus_bug_invite_max_server)]
pub const MAX_SERVER: usize = (MAX_TEXT - PREFIX_LEN) / 4 * 3 - 1 - 16 - 16 + 1;
/// `PREFIX`'s length.
pub const PREFIX_LEN: usize = 8;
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
#[verifier::allow(autoderive_clone_without_spec)]
pub struct Invite {
    pub flags: u8,
    pub id: [u8; 16],
    pub secret: [u8; 16],
    /// `https://…`, or `http://` to this machine or a Tailscale `*.ts.net` name (`server_ok`).
    pub server: String,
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

// ---- What the proofs say (specs/README.md, Verus: I1 to I3) ----

/// `PREFIX`, as bytes.
pub open spec fn prefix_bytes() -> Seq<u8> {
    seq![b'p', b'i', b'l', b'e', b':', b'j', b'1', b'.']
}

/// What the code holds, before base64url: the flags, the id, the secret, the address.
pub open spec fn body(invite: Invite) -> Seq<u8> {
    seq![invite.flags] + invite.id@ + invite.secret@ + encode_utf8(invite.server@)
}

/// The code of `invite`, as bytes.
pub open spec fn code_spec(invite: Invite) -> Seq<u8> {
    prefix_bytes() + b64_spec(body(invite))
}

/// An invite pile makes (`generate`): an address `server_ok` takes, of at most `MAX_SERVER`
/// bytes.
pub open spec fn made(invite: Invite) -> bool {
    encode_utf8(invite.server@).len() <= MAX_SERVER && server_ok_spec(invite.server@)
}

pub open spec fn same(a: Invite, b: Invite) -> bool {
    a.flags == b.flags && a.id@ == b.id@ && a.secret@ == b.secret@ && a.server@ == b.server@
}

/// `server_ok`, which the proofs take as it is: they need only that it's the same check when
/// an invite is made and when it's read.
pub uninterp spec fn server_ok_spec(server: Seq<char>) -> bool;

/// An address pile sends signed requests to: `https://<host>[:port][/path]` anywhere, plain
/// `http://` only to this machine (`localhost`, `127.x`, `[::1]`) or a Tailscale MagicDNS name
/// (`<machine>.<tailnet>.ts.net`), whose traffic WireGuard carries encrypted. A bare
/// `100.64.0.0/10` address isn't taken in the clear: that range is also carrier-grade NAT,
/// where it's someone else's network. No query, no fragment, no trailing slash, no user info.
#[verifier::external_body]
pub fn server_ok(server: &str) -> (ok: bool)
    ensures
        ok == server_ok_spec(server@),
{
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
    pub fn code(&self) -> (text: String)
        ensures
            encode_utf8(text@) == code_spec(*self),
            // I1: an address of at most `MAX_SERVER` bytes makes a code that fits the QR code.
            encode_utf8(self.server@).len() <= MAX_SERVER ==> encode_utf8(text@).len() <= MAX_TEXT,
    {
        #[allow(clippy::redundant_as_str)] // Verus knows `str::as_bytes`, not `String`'s.
        let server = self.server.as_str().as_bytes();
        let mut bytes = Vec::with_capacity(server.len().saturating_add(33));
        bytes.push(self.flags);
        push_all(&mut bytes, &self.id);
        push_all(&mut bytes, &self.secret);
        push_all(&mut bytes, server);
        assert(bytes@ =~= body(*self));
        let mut text = PREFIX.to_owned();
        text.push_str(&b64(&bytes));
        proof {
            lemma_prefix_bytes();
            broadcast use vstd::utf8::encode_utf8_concat;
            axiom_b64(body(*self));
        }
        text
    }

    /// A code read back; surrounding space (a pasted line) is ignored.
    pub fn parse(text: &str) -> (r: Result<Invite, Unreadable>)
        ensures
            // I2: the code of an invite pile makes reads back to that invite.
            forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                ==> (r matches Ok(read) && same(read, invite)),
    {
        proof {
            assert forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                implies text.spec_bytes().len() <= MAX_TEXT && text.spec_bytes().len() > PREFIX_LEN
                    && graphic(text.spec_bytes()[0]) && graphic(text.spec_bytes().last())
            by {
                axiom_b64(body(invite));
                assert(text.spec_bytes()[0] == b'p');
                assert(text.spec_bytes().last() == b64_spec(body(invite)).last());
            }
        }
        let trimmed = trim(text);
        let t = trimmed.as_bytes();
        if !(t.len() >= PREFIX_LEN && t[0] == b'p' && t[1] == b'i' && t[2] == b'l' && t[3] == b'e' && t[4] == b':'
            && t[5] == b'j' && t[6] == b'1' && t[7] == b'.')
        {
            return Err(
                if t.len() >= 7 && t[0] == b'p' && t[1] == b'i' && t[2] == b'l' && t[3] == b'e' && t[4] == b':'
                    && t[5] == b'j' && b'0' <= t[6] && t[6] <= b'9'
                {
                    Unreadable::Newer
                } else {
                    Unreadable::NotAnInvite
                },
            );
        }
        if t.len() > MAX_TEXT {
            return Err(Unreadable::TooLong);
        }
        let (_, encoded) = crate::split_after_ascii(trimmed, PREFIX_LEN);
        proof {
            // What an invite's code holds, after its prefix.
            assert forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                implies unb64_spec(encoded.spec_bytes()) == Some(body(invite)) && body(invite).len() >= 33
            by {
                axiom_b64(body(invite));
                assert(encoded.spec_bytes() =~= b64_spec(body(invite)));
            }
        }
        let bytes = match unb64(encoded) {
            Some(bytes) => bytes,
            None => return Err(Unreadable::NotAnInvite),
        };
        if bytes.len() < 33 {
            return Err(Unreadable::NotAnInvite);
        }
        let tail = slice_subrange(bytes.as_slice(), 33, bytes.len());
        proof {
            assert forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                implies encode_utf8(invite.server@) == tail@
            by {
                assert(bytes@ == body(invite));
                assert(tail@ =~= encode_utf8(invite.server@));
            }
        }
        let server = match utf8(tail) {
            Some(server) => server,
            None => return Err(Unreadable::BadServer),
        };
        proof {
            assert forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                implies server@ == invite.server@
            by {
                vstd::utf8::encode_utf8_decode_utf8(invite.server@);
                vstd::utf8::encode_utf8_decode_utf8(server@);
            }
        }
        if !server_ok(server.as_str()) {
            return Err(Unreadable::BadServer);
        }
        let read = Invite { flags: bytes[0], id: copy16(bytes.as_slice(), 1), secret: copy16(bytes.as_slice(), 17), server };
        proof {
            assert forall|invite: Invite| made(invite) && #[trigger] code_spec(invite) == text.spec_bytes()
                implies same(read, invite)
            by {
                assert(bytes@ == body(invite));
                assert(bytes@.subrange(1, 17) =~= invite.id@);
                assert(bytes@.subrange(17, 33) =~= invite.secret@);
            }
        }
        Ok(read)
    }
}

/// An ASCII letter, digit or punctuation: not a space, not a line break.
pub open spec fn graphic(b: u8) -> bool {
    0x21 <= b <= 0x7e
}

proof fn lemma_prefix_bytes()
    ensures
        encode_utf8(PREFIX@) == prefix_bytes(),
{
    reveal_strlit("pile:j1.");
    assert(is_ascii_chars(PREFIX@));
    is_ascii_chars_encode_utf8(PREFIX@);
    assert(encode_utf8(PREFIX@) =~= prefix_bytes());
}

fn push_all(out: &mut Vec<u8>, bytes: &[u8])
    ensures
        final(out)@ == old(out)@ + bytes@,
{
    let mut i = 0;
    while i < bytes.len()
        invariant
            i <= bytes.len(),
            out@ == old(out)@ + bytes@.subrange(0, i as int),
        decreases bytes.len() - i,
    {
        out.push(bytes[i]);
        assert(bytes@.subrange(0, i + 1) =~= bytes@.subrange(0, i as int).push(bytes@[i as int]));
        i += 1;
    }
    assert(bytes@.subrange(0, bytes.len() as int) =~= bytes@);
}

fn copy16(bytes: &[u8], from: usize) -> (out: [u8; 16])
    requires
        from + 16 <= bytes.len(),
    ensures
        out@ == bytes@.subrange(from as int, from + 16),
{
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16
        invariant
            i <= 16,
            from + 16 <= bytes.len(),
            out@.len() == 16,
            forall|k: int| 0 <= k < i ==> out@[k] == bytes@[from + k],
        decreases 16 - i,
    {
        out[i] = bytes[from + i];
        i += 1;
    }
    assert(out@ =~= bytes@.subrange(from as int, from + 16));
    out
}

/// Trusted: std's `str::trim` gives back a text that starts and ends with ASCII letters, digits
/// or punctuation (`tests::trim_and_utf8_are_what_the_proofs_assume`).
#[verifier::external_body]
fn trim(text: &str) -> (trimmed: &str)
    ensures
        text.spec_bytes().len() > 0 && graphic(text.spec_bytes()[0]) && graphic(text.spec_bytes().last())
            ==> trimmed.spec_bytes() == text.spec_bytes(),
{
    text.trim()
}

/// Trusted: std's `String::from_utf8` takes the UTF-8 of any text back to that text
/// (`tests::trim_and_utf8_are_what_the_proofs_assume`).
#[verifier::external_body]
fn utf8(bytes: &[u8]) -> (text: Option<String>)
    ensures
        text matches Some(t) ==> encode_utf8(t@) == bytes@,
        forall|chars: Seq<char>| #[trigger] encode_utf8(chars) == bytes@ ==> text is Some,
{
    String::from_utf8(bytes.to_vec()).ok()
}

} // verus!

const _: () = assert!(PREFIX.len() == PREFIX_LEN);

impl std::fmt::Debug for Invite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Invite")
            .field("flags", &self.flags)
            .field("id", &crate::hex(&self.id))
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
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

impl Invite {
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
        // A typical workers.dev address: 107 characters.
        assert_eq!(invite("https://pile-j0urnal1.example.workers.dev").code().len(), 107);
    }

    #[test]
    fn a_code_pinned_vector() {
        assert_eq!(
            invite("https://pile.example").code(),
            "pile:j1.AQEBAQEBAQEBAQEBAQEBAQECAgICAgICAgICAgICAgICaHR0cHM6Ly9waWxlLmV4YW1wbGU"
        );
    }

    proptest::proptest! {
        /// `trim` and `utf8` (std's `str::trim`, `String::from_utf8`) as the proofs take them.
        #[test]
        fn trim_and_utf8_are_what_the_proofs_assume(
            first in "[!-~]",
            middle in proptest::prelude::any::<String>(),
            last in "[!-~]",
            bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..64),
        ) {
            for text in [first.clone(), format!("{first}{middle}{last}")] {
                proptest::prop_assert_eq!(trim(&text), text.as_str());
            }
            proptest::prop_assert_eq!(utf8(middle.as_bytes()), Some(middle.clone()));
            if let Some(text) = utf8(&bytes) {
                proptest::prop_assert_eq!(text.as_bytes(), &bytes[..]);
            }
        }

        /// I1 and I2 over the compiled code, as a cross-check of the proof.
        #[test]
        fn every_invite_pile_makes_fits_and_reads_back(
            flags in proptest::num::u8::ANY,
            id in proptest::array::uniform16(proptest::num::u8::ANY),
            secret in proptest::array::uniform16(proptest::num::u8::ANY),
            host in "[a-z0-9.-]{1,67}",
        ) {
            let invite = Invite { flags, id, secret, server: format!("https://{host}") };
            let code = invite.code();
            proptest::prop_assert!(code.len() <= MAX_TEXT);
            proptest::prop_assert_eq!(Invite::parse(&code), Ok(invite));
        }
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
