//! The encryption key, handed to a joining device through the server sealed so that only that
//! device can open it, and so that it knows the inviting device sealed it
//! (`docs/research/sync-server.md` §4.4): HPKE's PSK mode to the one-time X25519 key the
//! joining device sent, with the invite's PSK, the transcript both proofs cover as associated
//! data. The server carries 80 bytes it can't open or forge.

use crate::device::DevicePublic;
use crate::hpke::{self, KeyPair};
use crate::invite::{Invite, transcript};

/// `enc` (32) + the key (32) + the tag (16).
pub const SEALED_LEN: usize = hpke::ENC_LEN + 32 + hpke::TAG_LEN;

fn info(invite: &Invite) -> Vec<u8> {
    let mut info = b"pile key handover 1".to_vec();
    info.extend_from_slice(&invite.id);
    info
}

/// The inviting device's half: `key` sealed to the joining device's `hpke` key, with an
/// ephemeral key of the caller's (`KeyPair::generate`).
pub fn seal(
    invite: &Invite,
    device: &DevicePublic,
    hpke: &[u8; 32],
    ephemeral: &KeyPair,
    key: &[u8; 32],
) -> Result<Vec<u8>, hpke::Error> {
    let psk = invite.psk();
    hpke::seal(
        ephemeral,
        hpke,
        &info(invite),
        Some((&psk, &invite.id)),
        &transcript(&invite.id, device, hpke),
        key,
    )
}

/// The joining device's half: the key, if `sealed` is what the inviting device sealed for this
/// device and this invite.
pub fn open(
    invite: &Invite,
    device: &DevicePublic,
    recipient: &KeyPair,
    sealed: &[u8],
) -> Result<[u8; 32], hpke::Error> {
    if sealed.len() != SEALED_LEN {
        return Err(hpke::Error::Open);
    }
    let psk = invite.psk();
    let opened = hpke::open(
        recipient,
        &info(invite),
        Some((&psk, &invite.id)),
        &transcript(&invite.id, device, &recipient.public()),
        sealed,
    )?;
    opened.try_into().map_err(|_| hpke::Error::Open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::DeviceKey;

    #[test]
    fn the_key_opens_only_on_the_device_it_was_sealed_for_and_only_from_its_invite() {
        let invite = Invite { flags: 0, id: [1; 16], secret: [2; 16], server: "https://x".into() };
        let phone = DeviceKey::from_seed(&[3; 32]).public();
        let one_time = KeyPair::from_secret([4; 32]);
        let key = [9u8; 32];
        let sealed = seal(&invite, &phone, &one_time.public(), &KeyPair::from_secret([5; 32]), &key).unwrap();
        assert_eq!(sealed.len(), SEALED_LEN);
        assert_eq!(open(&invite, &phone, &one_time, &sealed), Ok(key));

        // Another device key, another one-time key, another invite: nothing.
        let other = DeviceKey::from_seed(&[6; 32]).public();
        assert!(open(&invite, &other, &one_time, &sealed).is_err());
        assert!(open(&invite, &phone, &KeyPair::from_secret([7; 32]), &sealed).is_err());
        let mut forged = invite.clone();
        forged.secret = [8; 16];
        assert!(open(&forged, &phone, &one_time, &sealed).is_err());
        // The server, which knows the verifier and the public keys but not the secret, can't
        // seal a key the phone would take.
        let mut server_made = invite.clone();
        server_made.secret = [0; 16];
        let fake = seal(&server_made, &phone, &one_time.public(), &KeyPair::from_secret([5; 32]), &[1; 32]).unwrap();
        assert!(open(&invite, &phone, &one_time, &fake).is_err());
    }
}
