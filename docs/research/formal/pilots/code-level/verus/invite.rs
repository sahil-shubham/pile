// Verus pilot (a): the invite code (crates/pile-protocol/src/invite.rs `Invite::code`,
// `Invite::parse`, `MAX_SERVER`, `MAX_TEXT`).
//
// REWRITTEN, not pile's code: text is bytes (`&str`, `trim`, `strip_prefix`, `format!` and
// `String::from_utf8` aren't available to Verus), and these are TRUSTED, unverified:
//  - base64url (the `base64` crate): an uninterpreted encoder with two axioms, its length
//    (4n/3 rounded up, no padding) and that decoding reads it back;
//  - `server_ok` (string splitting and `parse::<u8>`): an uninterpreted predicate;
//  - UTF-8 checking of the address and `trim`: left out.
// Kani checks the real code for all of these (protocol.rs I1-I3), to a size.
//
// What's proved, for every invite and every text of any length:
//  - I1: an address of at most MAX_SERVER bytes gives a code of at most MAX_TEXT bytes;
//  - I2: such an invite's code parses back to the same invite;
//  - I3: `parse` never panics (no index out of bounds, no overflow) on any bytes.
//
// Run: verus invite.rs                         (verifies)
//      verus invite.rs --cfg bug_max_server    (an address one byte longer than fits: I1 fails)
use vstd::prelude::*;

verus! {

pub const MAX_TEXT: usize = 152;
pub const PREFIX_LEN: usize = 8;
#[cfg(not(bug_max_server))]
pub const MAX_SERVER: usize = 75;  // (MAX_TEXT - PREFIX.len()) / 4 * 3 - 1 - 16 - 16
// Injected bug: one byte more than fits.
#[cfg(bug_max_server)]
pub const MAX_SERVER: usize = 76;

pub open spec fn prefix() -> Seq<u8> { seq![0x70u8, 0x69, 0x6c, 0x65, 0x3a, 0x6a, 0x31, 0x2e] } // "pile:j1."

pub uninterp spec fn server_ok_spec(server: Seq<u8>) -> bool;

// The base64 crate, trusted: its length and that decoding reads its output back.
pub mod trusted {
    use vstd::prelude::*;

    // base64url without padding: 4 characters per 3 bytes, rounded up.
    pub open spec fn b64_len(n: nat) -> nat { (4 * n + 2) / 3 }
    pub uninterp spec fn b64_spec(bytes: Seq<u8>) -> Seq<u8>;
    pub uninterp spec fn unb64_spec(text: Seq<u8>) -> Option<Seq<u8>>;

    #[verifier::external_body]
    pub broadcast proof fn axiom_b64(bytes: Seq<u8>)
        ensures
            #[trigger] b64_spec(bytes).len() == b64_len(bytes.len()),
            unb64_spec(b64_spec(bytes)) == Some(bytes),
    {
    }
}

use trusted::{b64_len, b64_spec, unb64_spec};
broadcast use trusted::axiom_b64;

#[verifier::external_body]
fn b64(bytes: &[u8]) -> (out: Vec<u8>)
    ensures out@ == b64_spec(bytes@)
{
    unimplemented!("the base64 crate: trusted")
}

#[verifier::external_body]
fn unb64(text: &[u8]) -> (out: Option<Vec<u8>>)
    ensures out matches Some(v) ==> unb64_spec(text@) == Some(v@), out is None ==> unb64_spec(text@) is None
{
    unimplemented!("the base64 crate: trusted")
}

#[verifier::external_body]
fn server_ok(server: &[u8]) -> (ok: bool)
    ensures ok == server_ok_spec(server@)
{
    unimplemented!("invite::server_ok: trusted")
}

#[verifier::external_body]
fn slice(s: &[u8], from: usize, to: usize) -> (out: &[u8])
    requires from <= to <= s.len()
    ensures out@ == s@.subrange(from as int, to as int)
{
    &s[from..to]
}

pub struct Invite {
    pub flags: u8,
    pub id: [u8; 16],
    pub secret: [u8; 16],
    pub server: Vec<u8>,
}

pub open spec fn body(i: &Invite) -> Seq<u8> {
    seq![i.flags] + i.id@ + i.secret@ + i.server@
}

pub enum Unreadable { NotAnInvite, TooLong, BadServer }

fn push_all(out: &mut Vec<u8>, bytes: &[u8])
    ensures final(out)@ == old(out)@ + bytes@
{
    let mut i = 0;
    while i < bytes.len()
        invariant i <= bytes.len(), out@ == old(out)@ + bytes@.subrange(0, i as int),
        decreases bytes.len() - i
    {
        out.push(bytes[i]);
        assert(bytes@.subrange(0, i + 1) =~= bytes@.subrange(0, i as int).push(bytes@[i as int]));
        i += 1;
    }
    assert(bytes@.subrange(0, bytes.len() as int) =~= bytes@);
}

pub fn code(i: &Invite) -> (text: Vec<u8>)
    ensures
        text@ == prefix() + b64_spec(body(i)),
        // I1
        i.server.len() <= MAX_SERVER ==> text.len() <= MAX_TEXT,
{
    let mut bytes = Vec::new();
    bytes.push(i.flags);
    push_all(&mut bytes, i.id.as_slice());
    push_all(&mut bytes, i.secret.as_slice());
    push_all(&mut bytes, i.server.as_slice());
    assert(bytes@ =~= body(i));
    let encoded = b64(bytes.as_slice());
    let mut text = Vec::new();
    push_all(&mut text, &[0x70u8, 0x69, 0x6c, 0x65, 0x3a, 0x6a, 0x31, 0x2e]);
    push_all(&mut text, encoded.as_slice());
    proof {
        trusted::axiom_b64(body(i));
        assert(text@ =~= prefix() + b64_spec(body(i)));
    }
    text
}

fn copy16(bytes: &[u8], from: usize) -> (out: [u8; 16])
    requires from + 16 <= bytes.len()
    ensures out@ == bytes@.subrange(from as int, from + 16)
{
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16
        invariant i <= 16, from + 16 <= bytes.len(),
            forall|k: int| 0 <= k < i ==> out@[k] == bytes@[from + k],
        decreases 16 - i
    {
        out[i] = bytes[from + i];
        i += 1;
    }
    assert(out@ =~= bytes@.subrange(from as int, from + 16));
    out
}

// `text` is the code of `i`, an invite pile would make (`generate`).
pub open spec fn made_from(text: Seq<u8>, i: Invite) -> bool {
    text == prefix() + b64_spec(body(&i)) && i.server.len() <= MAX_SERVER && server_ok_spec(i.server@)
}

pub fn parse(text: &[u8]) -> (r: Result<Invite, Unreadable>)
    ensures
        // I2: a code read back is the invite it was made from.
        forall|i: Invite| #[trigger] made_from(text@, i)
            ==> (r matches Ok(j) && j.flags == i.flags && j.id@ == i.id@ && j.secret@ == i.secret@ && j.server@ == i.server@),
{
    proof {
        assert forall|i: Invite| #[trigger] made_from(text@, i)
            implies text@.len() <= MAX_TEXT && unb64_spec(text@.subrange(8, text@.len() as int)) == Some(body(&i))
        by {
            trusted::axiom_b64(body(&i));
            assert(text@.subrange(8, text@.len() as int) =~= b64_spec(body(&i)));
        }
    }
    if text.len() < PREFIX_LEN || text[0] != 0x70 || text[1] != 0x69 || text[2] != 0x6c || text[3] != 0x65
        || text[4] != 0x3a || text[5] != 0x6a || text[6] != 0x31 || text[7] != 0x2e
    {
        return Err(Unreadable::NotAnInvite);
    }
    if text.len() > MAX_TEXT {
        return Err(Unreadable::TooLong);
    }
    let encoded = slice(text, PREFIX_LEN, text.len());
    let bytes = match unb64(encoded) {
        Some(bytes) => bytes,
        None => return Err(Unreadable::NotAnInvite),
    };
    if bytes.len() < 33 {
        return Err(Unreadable::NotAnInvite);
    }
    let server_bytes = slice(bytes.as_slice(), 33, bytes.len());
    if !server_ok(server_bytes) {
        proof {
            assert forall|i: Invite| #[trigger] made_from(text@, i) implies false by {
                assert(server_bytes@ =~= i.server@);
            }
        }
        return Err(Unreadable::BadServer);
    }
    let mut server = Vec::new();
    push_all(&mut server, server_bytes);
    let out = Invite { flags: bytes[0], id: copy16(bytes.as_slice(), 1), secret: copy16(bytes.as_slice(), 17), server };
    proof {
        assert forall|i: Invite| #[trigger] made_from(text@, i)
            implies out.flags == i.flags && out.id@ == i.id@ && out.secret@ == i.secret@ && out.server@ == i.server@
        by {
            assert(bytes@ == body(&i));
            assert(bytes@.subrange(1, 17) =~= i.id@);
            assert(bytes@.subrange(17, 33) =~= i.secret@);
            assert(bytes@.subrange(33, bytes@.len() as int) =~= i.server@);
        }
    }
    Ok(out)
}

fn main() {}

} // verus!
