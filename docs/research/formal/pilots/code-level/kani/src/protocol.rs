//! pile-protocol: the invite code and the signed request's headers.

use pile_protocol::invite::{self, Invite, MAX_SERVER, MAX_TEXT};
use pile_protocol::{b64, hex, unb64_exact, unhex};

use crate::{any_ascii, any_str};

/// P1 (G8): a body hash travels as hex and reads back as itself.
#[kani::proof]
fn hex_round_trip() {
    let bytes: [u8; 32] = kani::any();
    assert_eq!(unhex::<32>(&hex(&bytes)), Some(bytes));
}

/// P2 (G8): one hash, one header text. Whatever `unhex` takes is exactly what `hex` writes back,
/// so no two texts mean the same hash; any other text is refused without a panic.
#[kani::proof]
#[kani::unwind(67)]
fn unhex_takes_only_what_hex_writes() {
    let bytes: [u8; 66] = kani::any();
    let text = any_ascii(&bytes);
    if let Some(value) = unhex::<32>(text) {
        assert_eq!(hex(&value), text);
    }
}

/// P3 (G8): a nonce travels as base64url and reads back as itself.
#[kani::proof]
fn nonce_round_trip() {
    let nonce: [u8; 16] = kani::any();
    assert_eq!(unb64_exact::<16>(&b64(&nonce)), Some(nonce));
}

/// I1: every invite pile makes (`generate`: an address of at most `MAX_SERVER` bytes) has a code
/// of at most `MAX_TEXT` characters, so it fits a version 8-M QR code. Any address content.
#[kani::proof]
#[kani::unwind(80)]
fn invite_code_fits_the_qr_code() {
    let server: [u8; MAX_SERVER] = kani::any();
    let invite = Invite {
        flags: kani::any(),
        id: kani::any(),
        secret: kani::any(),
        server: any_ascii(&server).to_owned(),
    };
    assert!(invite.code().len() <= MAX_TEXT);
}

/// The address part of an invite: a scheme and up to `N` more bytes the parser accepts.
fn any_server<const N: usize>(rest: &[u8; N]) -> String {
    let scheme = if kani::any() { "https://" } else { "http://" };
    let server = format!("{scheme}{}", any_ascii(rest));
    kani::assume(invite::server_ok(&server));
    server
}

/// I2: an invite's code reads back as the same invite: flags, id, secret and address.
#[kani::proof]
#[kani::unwind(40)]
fn invite_round_trip() {
    let rest: [u8; 12] = kani::any();
    let invite = Invite {
        flags: kani::any(),
        id: kani::any(),
        secret: kani::any(),
        server: any_server(&rest),
    };
    assert_eq!(Invite::parse(&invite.code()), Ok(invite));
}

/// I3: any text at all is read as an invite or refused, never a panic; and what's read is one
/// pile would talk to, whose code is the text it was read from (one invite, one code).
#[kani::proof]
#[kani::unwind(70)]
fn invite_parse_takes_any_text() {
    let bytes: [u8; 64] = kani::any();
    let text = any_str(&bytes);
    if let Ok(invite) = Invite::parse(text) {
        assert!(invite::server_ok(&invite.server));
        assert_eq!(invite.code(), text.trim());
    }
}

/// N1 (protocol side): a name `names::valid` takes has no `.`, `..` or empty part and doesn't
/// start with `/`, so it can't climb out of the bucket or alias another name. Any name of up
/// to `N` bytes.
fn names_have_no_traversal<const N: usize>() {
    let bytes: [u8; N] = kani::any();
    let name = any_ascii(&bytes);
    if pile_protocol::names::valid(name) {
        assert!(!name.starts_with('/'));
        for part in name.split('/') {
            assert!(!part.is_empty() && part != "." && part != "..");
        }
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn names_have_no_traversal_4() {
    names_have_no_traversal::<4>();
}

#[kani::proof]
#[kani::unwind(10)]
fn names_have_no_traversal_8() {
    names_have_no_traversal::<8>();
}
