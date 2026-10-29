//! A device's own key (`docs/research/sync-server.md` §4.1): Ed25519 (RFC 8032), made on the
//! device when it first connects to a server and kept in its Keychain beside the connection,
//! never in a backup. The server knows the device by a hash of the public half.

use std::fmt;

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};

/// A device's signing key. Its `Debug` shows only the device's id.
#[derive(Clone)]
pub struct DeviceKey(SigningKey);

impl DeviceKey {
    /// The key whose 32-byte seed is `seed` (RFC 8032 §5.1.5: the private key *is* the seed).
    pub fn from_seed(seed: &[u8; 32]) -> DeviceKey {
        DeviceKey(SigningKey::from_bytes(seed))
    }

    /// A fresh key.
    #[cfg(feature = "random")]
    pub fn generate() -> std::io::Result<DeviceKey> {
        Ok(DeviceKey::from_seed(&crate::random::<32>()?))
    }

    /// What to keep: the seed.
    pub fn seed(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn public(&self) -> DevicePublic {
        DevicePublic(self.0.verifying_key())
    }

    pub fn id(&self) -> DeviceId {
        self.public().id()
    }

    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.0.sign(message).to_bytes()
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceKey({})", self.id())
    }
}

/// A device's public key.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DevicePublic(VerifyingKey);

impl DevicePublic {
    /// The key from its 32 bytes; `None` for bytes that aren't a point on the curve.
    pub fn from_bytes(bytes: &[u8; 32]) -> Option<DevicePublic> {
        VerifyingKey::from_bytes(bytes).ok().map(DevicePublic)
    }

    /// The key as it travels (`Pile-Key`), read back.
    pub fn from_b64(text: &str) -> Option<DevicePublic> {
        DevicePublic::from_bytes(&crate::unb64_exact::<32>(text)?)
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        self.0.to_bytes()
    }

    pub fn to_b64(&self) -> String {
        crate::b64(&self.to_bytes())
    }

    /// SHA-256 of a label and the key, its first 16 bytes.
    pub fn id(&self) -> DeviceId {
        let mut input = b"pile device 1\n".to_vec();
        input.extend_from_slice(&self.to_bytes());
        let hash = crate::sha256(&input);
        let mut id = [0u8; 16];
        id.copy_from_slice(&hash[..16]);
        DeviceId(id)
    }

    /// Whether `signature` is this key's over `message`. Strict (RFC 8032 §5.1.7 plus the
    /// small-order and malleability checks), so one message has one valid signature.
    pub fn verifies(&self, message: &[u8], signature: &[u8; 64]) -> bool {
        let signature = ed25519_dalek::Signature::from_bytes(signature);
        self.0.verify_strict(message, &signature).is_ok()
    }
}

impl fmt::Debug for DevicePublic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DevicePublic({})", self.id())
    }
}

/// What the server calls a device: 32 hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceId(pub [u8; 16]);

impl DeviceId {
    pub fn parse(text: &str) -> Option<DeviceId> {
        crate::unhex::<16>(text).map(DeviceId)
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::hex(&self.0))
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 8032 §7.1, TEST 1 (the empty message): the key and signature are Ed25519's own.
    #[test]
    fn a_device_key_signs_as_rfc_8032_says() {
        let seed = crate::unhex::<32>("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").unwrap();
        let key = DeviceKey::from_seed(&seed);
        assert_eq!(
            crate::hex(&key.public().to_bytes()),
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        );
        let signature = key.sign(b"");
        assert_eq!(
            crate::hex(&signature),
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
        );
        assert!(key.public().verifies(b"", &signature));
        assert!(!key.public().verifies(b"x", &signature));
        // Its id, pinned (checked with Python's hashlib): another client checks against this.
        assert_eq!(key.id().to_string(), "63a8ac8396ad4b2cd09813bd05346f02");
    }

    #[test]
    fn a_key_that_isnt_a_point_or_isnt_32_bytes_is_refused() {
        assert!(DevicePublic::from_b64(&crate::b64(&[0u8; 31])).is_none());
        // y = 2 isn't on the curve.
        let mut bytes = [0u8; 32];
        bytes[0] = 2;
        assert!(DevicePublic::from_bytes(&bytes).is_none());
        assert_eq!(DeviceId::parse("B3A25FCFD3A56B0F7BD4FB7B7FBE5F37"), None);
    }
}
