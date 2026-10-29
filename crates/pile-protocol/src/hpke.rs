//! HPKE (RFC 9180) for one suite: DHKEM(X25519, HKDF-SHA256), HKDF-SHA256, ChaCha20-Poly1305
//! (`kem_id` 0x0020, `kdf_id` 0x0001, `aead_id` 0x0003), in the base and PSK modes. What pile
//! seals to a key another device holds: the encryption key handed to a joining device
//! (`handover`), later the inbox's items (`docs/research/sync-server.md` §7.2). Checked against
//! the RFC's own vectors (Appendix A.2).

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};

const KEM_SUITE: [u8; 5] = *b"KEM\x00\x20";
const HPKE_SUITE: [u8; 10] = *b"HPKE\x00\x20\x00\x01\x00\x03";
const MODE_BASE: u8 = 0;
const MODE_PSK: u8 = 1;
/// `Nenc`, `Npk`: an X25519 public key.
pub const ENC_LEN: usize = 32;
/// `Nt`: the AEAD's tag.
pub const TAG_LEN: usize = 16;

/// Why something didn't open (or couldn't be sealed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The key exchange came out all zeroes: a public key of small order (RFC 9180 §7.1.4).
    BadKey,
    /// The sealed bytes aren't what was sealed for this key, info, PSK and associated data.
    Open,
    /// A PSK without its id, or an id without its PSK, or one shorter than 32 bytes.
    BadPsk,
}

/// A recipient's key pair.
pub struct KeyPair {
    secret: StaticSecret,
    public: [u8; 32],
}

impl KeyPair {
    /// The key pair whose private key is `secret` (clamped on use, as X25519 is).
    pub fn from_secret(secret: [u8; 32]) -> KeyPair {
        let secret = StaticSecret::from(secret);
        let public = PublicKey::from(&secret).to_bytes();
        KeyPair { secret, public }
    }

    /// `DeriveKeyPair(ikm)` (RFC 9180 §7.1.3).
    pub fn derive(ikm: &[u8]) -> KeyPair {
        let prk = labeled_extract(&KEM_SUITE, b"", b"dkp_prk", ikm);
        let mut sk = [0u8; 32];
        labeled_expand(&KEM_SUITE, &prk, b"sk", b"", &mut sk);
        KeyPair::from_secret(sk)
    }

    /// A fresh one.
    #[cfg(feature = "random")]
    pub fn generate() -> std::io::Result<KeyPair> {
        Ok(KeyPair::derive(&crate::random::<32>()?))
    }

    pub fn public(&self) -> [u8; 32] {
        self.public
    }

    pub fn secret(&self) -> [u8; 32] {
        self.secret.to_bytes()
    }
}

/// `LabeledExtract`: HKDF-Extract of `"HPKE-v1" ‖ suite ‖ label ‖ ikm` under `salt`.
fn labeled_extract(suite: &[u8], salt: &[u8], label: &[u8], ikm: &[u8]) -> [u8; 32] {
    let mut input = Vec::with_capacity(7 + suite.len() + label.len() + ikm.len());
    input.extend_from_slice(b"HPKE-v1");
    input.extend_from_slice(suite);
    input.extend_from_slice(label);
    input.extend_from_slice(ikm);
    let (prk, _) = Hkdf::<Sha256>::extract(Some(salt), &input);
    prk.into()
}

/// `LabeledExpand`: HKDF-Expand of `prk` with `I2OSP(L, 2) ‖ "HPKE-v1" ‖ suite ‖ label ‖ info`.
fn labeled_expand(suite: &[u8], prk: &[u8; 32], label: &[u8], info: &[u8], out: &mut [u8]) {
    let mut labeled = Vec::with_capacity(9 + suite.len() + label.len() + info.len());
    labeled.extend_from_slice(&(out.len() as u16).to_be_bytes());
    labeled.extend_from_slice(b"HPKE-v1");
    labeled.extend_from_slice(suite);
    labeled.extend_from_slice(label);
    labeled.extend_from_slice(info);
    Hkdf::<Sha256>::from_prk(prk)
        .expect("a 32-byte PRK")
        .expand(&labeled, out)
        .expect("at most 255 × 32 bytes");
}

/// DHKEM's `ExtractAndExpand` of the exchange and its context (`enc ‖ pkR`).
fn shared_secret(dh: &[u8; 32], enc: &[u8; 32], pk_r: &[u8; 32]) -> [u8; 32] {
    let prk = labeled_extract(&KEM_SUITE, b"", b"eae_prk", dh);
    let mut context = [0u8; 64];
    context[..32].copy_from_slice(enc);
    context[32..].copy_from_slice(pk_r);
    let mut out = [0u8; 32];
    labeled_expand(&KEM_SUITE, &prk, b"shared_secret", &context, &mut out);
    out
}

fn exchange(secret: &StaticSecret, public: &[u8; 32]) -> Result<[u8; 32], Error> {
    let dh = secret.diffie_hellman(&PublicKey::from(*public));
    if !dh.was_contributory() {
        return Err(Error::BadKey);
    }
    Ok(dh.to_bytes())
}

/// An encryption context (RFC 9180 §5.2): the key, the base nonce, the sequence number.
pub struct Context {
    aead: ChaCha20Poly1305,
    base_nonce: [u8; 12],
    seq: u64,
    exporter_secret: [u8; 32],
}

impl Context {
    fn nonce(&self) -> Nonce {
        let mut nonce = self.base_nonce;
        for (n, s) in nonce[4..].iter_mut().zip(self.seq.to_be_bytes()) {
            *n ^= s;
        }
        nonce.into()
    }

    pub fn seal(&mut self, aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
        let sealed = self
            .aead
            .encrypt(&self.nonce(), Payload { msg: plaintext, aad })
            .expect("ChaCha20-Poly1305 seals any length pile seals");
        self.seq += 1;
        sealed
    }

    pub fn open(&mut self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, Error> {
        let opened = self
            .aead
            .decrypt(&self.nonce(), Payload { msg: sealed, aad })
            .map_err(|_| Error::Open)?;
        self.seq += 1;
        Ok(opened)
    }

    /// `Export(exporter_context, L)` (RFC 9180 §5.3).
    pub fn export(&self, context: &[u8], out: &mut [u8]) {
        labeled_expand(&HPKE_SUITE, &self.exporter_secret, b"sec", context, out);
    }
}

/// `KeySchedule` (RFC 9180 §5.1).
fn key_schedule(shared: &[u8; 32], info: &[u8], psk: Option<(&[u8], &[u8])>) -> Result<Context, Error> {
    let (mode, psk, psk_id) = match psk {
        None => (MODE_BASE, &[][..], &[][..]),
        Some((psk, id)) if psk.len() >= 32 && !id.is_empty() => (MODE_PSK, psk, id),
        Some(_) => return Err(Error::BadPsk),
    };
    let psk_id_hash = labeled_extract(&HPKE_SUITE, b"", b"psk_id_hash", psk_id);
    let info_hash = labeled_extract(&HPKE_SUITE, b"", b"info_hash", info);
    let mut context = [0u8; 65];
    context[0] = mode;
    context[1..33].copy_from_slice(&psk_id_hash);
    context[33..].copy_from_slice(&info_hash);
    let secret = labeled_extract(&HPKE_SUITE, shared, b"secret", psk);
    let mut key = [0u8; 32];
    labeled_expand(&HPKE_SUITE, &secret, b"key", &context, &mut key);
    let mut base_nonce = [0u8; 12];
    labeled_expand(&HPKE_SUITE, &secret, b"base_nonce", &context, &mut base_nonce);
    let mut exporter_secret = [0u8; 32];
    labeled_expand(&HPKE_SUITE, &secret, b"exp", &context, &mut exporter_secret);
    Ok(Context {
        aead: ChaCha20Poly1305::new(&key.into()),
        base_nonce,
        seq: 0,
        exporter_secret,
    })
}

/// `SetupBaseS` / `SetupPSKS` with the ephemeral key given: `enc` and the sender's context.
/// `psk` is `(psk, psk_id)`.
pub fn setup_sender(
    ephemeral: &KeyPair,
    pk_r: &[u8; 32],
    info: &[u8],
    psk: Option<(&[u8], &[u8])>,
) -> Result<([u8; 32], Context), Error> {
    let dh = exchange(&ephemeral.secret, pk_r)?;
    let enc = ephemeral.public;
    let context = key_schedule(&shared_secret(&dh, &enc, pk_r), info, psk)?;
    Ok((enc, context))
}

/// `SetupBaseR` / `SetupPSKR`.
pub fn setup_receiver(
    enc: &[u8; 32],
    recipient: &KeyPair,
    info: &[u8],
    psk: Option<(&[u8], &[u8])>,
) -> Result<Context, Error> {
    let dh = exchange(&recipient.secret, enc)?;
    key_schedule(&shared_secret(&dh, enc, &recipient.public), info, psk)
}

/// Single-shot sealing (RFC 9180 §6.1) with the ephemeral key given: `enc ‖ ciphertext`.
pub fn seal(
    ephemeral: &KeyPair,
    pk_r: &[u8; 32],
    info: &[u8],
    psk: Option<(&[u8], &[u8])>,
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    let (enc, mut context) = setup_sender(ephemeral, pk_r, info, psk)?;
    let mut out = enc.to_vec();
    out.extend(context.seal(aad, plaintext));
    Ok(out)
}

/// What `seal` sealed, opened.
pub fn open(
    recipient: &KeyPair,
    info: &[u8],
    psk: Option<(&[u8], &[u8])>,
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, Error> {
    if sealed.len() < ENC_LEN + TAG_LEN {
        return Err(Error::Open);
    }
    let enc: [u8; 32] = sealed[..ENC_LEN].try_into().expect("32 bytes");
    setup_receiver(&enc, recipient, info, psk)?.open(aad, &sealed[ENC_LEN..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hex;

    fn bytes(text: &str) -> Vec<u8> {
        let text: String = text.split_whitespace().collect();
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    struct Vector {
        info: &'static str,
        ikm_e: &'static str,
        pk_em: &'static str,
        ikm_r: &'static str,
        pk_rm: &'static str,
        sk_rm: &'static str,
        psk: Option<(&'static str, &'static str)>,
        shared: &'static str,
        base_nonce: &'static str,
        exporter_secret: &'static str,
        /// (sequence number, ciphertext); every one seals the same plaintext, aad
        /// `Count-<seq>`.
        encryptions: [(u64, &'static str); 6],
        /// (exporter context, exported value, L = 32).
        exports: [(&'static str, &'static str); 3],
    }

    const PT: &str = "4265617574792069732074727574682c20747275746820626561757479";

    /// RFC 9180 Appendix A.2.1.
    const BASE: Vector = Vector {
        info: "4f6465206f6e2061204772656369616e2055726e",
        ikm_e: "909a9b35d3dc4713a5e72a4da274b55d3d3821a37e5d099e74a647db583a904b",
        pk_em: "1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a",
        ikm_r: "1ac01f181fdf9f352797655161c58b75c656a6cc2716dcb66372da835542e1df",
        pk_rm: "4310ee97d88cc1f088a5576c77ab0cf5c3ac797f3d95139c6c84b5429c59662a",
        sk_rm: "8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb",
        psk: None,
        shared: "0bbe78490412b4bbea4812666f7916932b828bba79942424abb65244930d69a7",
        base_nonce: "5c4d98150661b848853b547f",
        exporter_secret: "a3b010d4994890e2c6968a36f64470d3c824c8f5029942feb11e7a74b2921922",
        encryptions: [
            (0, "1c5250d8034ec2b784ba2cfd69dbdb8af406cfe3ff938e131f0def8c8b60b4db21993c62ce81883d2dd1b51a28"),
            (1, "6b53c051e4199c518de79594e1c4ab18b96f081549d45ce015be002090bb119e85285337cc95ba5f59992dc98c"),
            (2, "71146bd6795ccc9c49ce25dda112a48f202ad220559502cef1f34271e0cb4b02b4f10ecac6f48c32f878fae86b"),
            (4, "63357a2aa291f5a4e5f27db6baa2af8cf77427c7c1a909e0b37214dd47db122bb153495ff0b02e9e54a50dbe16"),
            (255, "18ab939d63ddec9f6ac2b60d61d36a7375d2070c9b683861110757062c52b8880a5f6b3936da9cd6c23ef2a95c"),
            (256, "7a4a13e9ef23978e2c520fd4d2e757514ae160cd0cd05e556ef692370ca53076214c0c40d4c728d6ed9e727a5b"),
        ],
        exports: [
            ("", "4bbd6243b8bb54cec311fac9df81841b6fd61f56538a775e7c80a9f40160606e"),
            ("00", "8c1df14732580e5501b00f82b10a1647b40713191b7c1240ac80e2b68808ba69"),
            ("54657374436f6e74657874", "5acb09211139c43b3090489a9da433e8a30ee7188ba8b0a9a1ccf0c229283e53"),
        ],
    };

    /// RFC 9180 Appendix A.2.2.
    const PSK: Vector = Vector {
        info: "4f6465206f6e2061204772656369616e2055726e",
        ikm_e: "35706a0b09fb26fb45c39c2f5079c709c7cf98e43afa973f14d88ece7e29c2e3",
        pk_em: "2261299c3f40a9afc133b969a97f05e95be2c514e54f3de26cbe5644ac735b04",
        ikm_r: "26b923eade72941c8a85b09986cdfa3f1296852261adedc52d58d2930269812b",
        pk_rm: "13640af826b722fc04feaa4de2f28fbd5ecc03623b317834e7ff4120dbe73062",
        sk_rm: "77d114e0212be51cb1d76fa99dd41cfd4d0166b08caa09074430a6c59ef17879",
        psk: Some((
            "0247fd33b913760fa1fa51e1892d9f307fbe65eb171e8132c2af18555a738b82",
            "456e6e796e20447572696e206172616e204d6f726961",
        )),
        shared: "4be079c5e77779d0215b3f689595d59e3e9b0455d55662d1f3666ec606e50ea7",
        base_nonce: "112e0465562045b7368653e7",
        exporter_secret: "73b506dc8b6b4269027f80b0362def5cbb57ee50eed0c2873dac9181f453c5ac",
        encryptions: [
            (0, "4a177f9c0d6f15cfdf533fb65bf84aecdc6ab16b8b85b4cf65a370e07fc1d78d28fb073214525276f4a89608ff"),
            (1, "5c3cabae2f0b3e124d8d864c116fd8f20f3f56fda988c3573b40b09997fd6c769e77c8eda6cda4f947f5b704a8"),
            (2, "14958900b44bdae9cbe5a528bf933c5c990dbb8e282e6e495adf8205d19da9eb270e3a6f1e0613ab7e757962a4"),
            (4, "c2a7bc09ddb853cf2effb6e8d058e346f7fe0fb3476528c80db6b698415c5f8c50b68a9a355609e96d2117f8d3"),
            (255, "2414d0788e4bc39a59a26d7bd5d78e111c317d44c37bd5a4c2a1235f2ddc2085c487d406490e75210c958724a7"),
            (256, "c567ae1c3f0f75abe1dd9e4532b422600ed4a6e5b9484dafb1e43ab9f5fd662b28c00e2e81d3cde955dae7e218"),
        ],
        exports: [
            ("", "813c1bfc516c99076ae0f466671f0ba5ff244a41699f7b2417e4c59d46d39f40"),
            ("00", "2745cf3d5bb65c333658732954ee7af49eb895ce77f8022873a62a13c94cb4e1"),
            ("54657374436f6e74657874", "ad40e3ae14f21c99bfdebc20ae14ab86f4ca2dc9a4799d200f43a25f99fa78ae"),
        ],
    };

    fn check(v: &Vector) {
        let ephemeral = KeyPair::derive(&bytes(v.ikm_e));
        let recipient = KeyPair::derive(&bytes(v.ikm_r));
        assert_eq!(hex(&ephemeral.public()), v.pk_em);
        assert_eq!(hex(&recipient.public()), v.pk_rm);
        assert_eq!(hex(&recipient.secret()), v.sk_rm);
        let info = bytes(v.info);
        let psk = v.psk.map(|(p, id)| (bytes(p), bytes(id)));
        let psk_ref = psk.as_ref().map(|(p, id)| (&p[..], &id[..]));

        let dh = exchange(&ephemeral.secret, &recipient.public()).unwrap();
        assert_eq!(hex(&shared_secret(&dh, &ephemeral.public(), &recipient.public())), v.shared);

        let (enc, mut sender) = setup_sender(&ephemeral, &recipient.public(), &info, psk_ref).unwrap();
        assert_eq!(hex(&enc), v.pk_em, "enc is the ephemeral public key");
        assert_eq!(hex(&sender.base_nonce), v.base_nonce);
        assert_eq!(hex(&sender.exporter_secret), v.exporter_secret);
        let mut receiver = setup_receiver(&enc, &recipient, &info, psk_ref).unwrap();
        let pt = bytes(PT);
        for (seq, ct) in v.encryptions {
            let aad = format!("Count-{seq}");
            sender.seq = seq;
            assert_eq!(hex(&sender.seal(aad.as_bytes(), &pt)), ct, "seq {seq}");
            receiver.seq = seq;
            assert_eq!(receiver.open(aad.as_bytes(), &bytes(ct)).unwrap(), pt, "seq {seq}");
        }
        for (context, value) in v.exports {
            let mut out = [0u8; 32];
            receiver.export(&bytes(context), &mut out);
            assert_eq!(hex(&out), value);
        }
    }

    #[test]
    fn base_mode_matches_rfc_9180_a_2_1() {
        check(&BASE);
    }

    #[test]
    fn psk_mode_matches_rfc_9180_a_2_2() {
        check(&PSK);
    }

    #[test]
    fn sealed_bytes_open_only_with_the_same_key_info_psk_and_aad() {
        let ephemeral = KeyPair::from_secret([3; 32]);
        let recipient = KeyPair::from_secret([4; 32]);
        let psk = [5u8; 32];
        let sealed = seal(&ephemeral, &recipient.public(), b"info", Some((&psk, b"id")), b"aad", b"key").unwrap();
        assert_eq!(sealed.len(), ENC_LEN + 3 + TAG_LEN);
        let opened = open(&recipient, b"info", Some((&psk, b"id")), b"aad", &sealed).unwrap();
        assert_eq!(opened, b"key");
        let wrong = [
            open(&KeyPair::from_secret([6; 32]), b"info", Some((&psk, b"id")), b"aad", &sealed),
            open(&recipient, b"other", Some((&psk, b"id")), b"aad", &sealed),
            open(&recipient, b"info", Some((&[6; 32], b"id")), b"aad", &sealed),
            open(&recipient, b"info", Some((&psk, b"di")), b"aad", &sealed),
            open(&recipient, b"info", None, b"aad", &sealed),
            open(&recipient, b"info", Some((&psk, b"id")), b"daa", &sealed),
            open(&recipient, b"info", Some((&psk, b"id")), b"aad", &sealed[..40]),
        ];
        for (i, w) in wrong.iter().enumerate() {
            assert_eq!(*w, Err(Error::Open), "{i}");
        }
        let mut flipped = sealed.clone();
        flipped[40] ^= 1;
        assert_eq!(open(&recipient, b"info", Some((&psk, b"id")), b"aad", &flipped), Err(Error::Open));
    }

    #[test]
    fn a_short_psk_a_missing_id_and_a_small_order_key_are_refused() {
        let ephemeral = KeyPair::from_secret([3; 32]);
        let recipient = KeyPair::from_secret([4; 32]).public();
        assert_eq!(seal(&ephemeral, &recipient, b"", Some((&[1; 31], b"id")), b"", b"").err(), Some(Error::BadPsk));
        assert_eq!(seal(&ephemeral, &recipient, b"", Some((&[1; 32], b"")), b"", b"").err(), Some(Error::BadPsk));
        // The identity point: every exchange with it is zero.
        assert_eq!(seal(&ephemeral, &[0; 32], b"", None, b"", b"").err(), Some(Error::BadKey));
    }
}
