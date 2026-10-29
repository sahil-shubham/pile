//! pile-server's real code, set up as its tests set it up (crates/pile-server/tests/rules.rs):
//! two devices joined by setup invites, and signed requests sent straight to `Gateway::handle`.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::executor::block_on;
use pile_protocol::api;
use pile_protocol::device::DeviceKey;
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{b64, request, sha256};
use pile_server::control::Control;
use pile_server::memory::Memory;
use pile_server::registry::Setup;
use pile_server::{Bucket, Gateway, LocalControl, Registry, Request, Silent};

pub const NOW: i64 = 1_000_000;
pub const EPOCH: u64 = 1;
pub type Notes = BTreeMap<String, Vec<u8>>;

/// The device that removes and writes.
pub fn mac() -> DeviceKey {
    DeviceKey::from_seed(&[1; 32])
}
/// The device that is removed, or that waits for the manifest.
pub fn phone() -> DeviceKey {
    DeviceKey::from_seed(&[2; 32])
}

pub fn bucket_of(notes: &Notes) -> Arc<Memory> {
    let bucket = Arc::new(Memory::new());
    for (name, bytes) in notes {
        block_on(bucket.put_new(name, bytes.clone(), bytes.len() as u64, sha256(bytes))).unwrap();
    }
    bucket
}

pub fn notes_of(bucket: &Memory) -> Notes {
    bucket.contents().into_iter().filter(|(n, _)| n.starts_with("s/")).collect()
}

pub struct Answer {
    pub status: u16,
    pub body: String,
    pub headers: Vec<(&'static str, String)>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

/// A request signed by `key` at `time`, as `ServerStore` sends it.
pub fn signed(key: &DeviceKey, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)], time: i64, nonce: u64) -> Request<Vec<u8>> {
    let mut n = [0u8; 16];
    n[..8].copy_from_slice(&nonce.to_be_bytes());
    let headers = request::sign(key, method, target, time, &n, &sha256(body))
        .into_iter()
        .map(|(n, v)| (n.to_owned(), v))
        .chain([("Content-Length".to_owned(), body.len().to_string())])
        .chain(extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())))
        .collect();
    Request { method: method.into(), target: target.into(), headers, body: body.to_vec() }
}

pub fn answer<B: Bucket<Body = Vec<u8>>, C: Control>(server: &Gateway<B, C>, request: Request<Vec<u8>>, now: i64) -> Answer {
    let r = block_on(server.handle(request, now));
    Answer { status: r.status, body: String::from_utf8_lossy(&r.body.unwrap_or_default()).into_owned(), headers: r.headers }
}

/// Both devices joined through setup invites by the real join flow: R2's `s/` notes after it.
pub fn joined() -> Notes {
    let bucket = Arc::new(Memory::new());
    let (registry, _) = block_on(Registry::load(&bucket, NOW, EPOCH)).unwrap();
    let server = Gateway { bucket: bucket.clone(), control: LocalControl::new(bucket.clone(), Silent, registry), build: "model" };
    for (i, key) in [mac(), phone()].iter().enumerate() {
        let n = i as u8;
        let setup = Invite { flags: invite::SETUP, id: [0xa0 + n; 16], secret: [0xb0 + n; 16], server: "https://pile.test".into() };
        block_on(server.control.add_setup(&Setup { id: setup.id, verifier: setup.verifier(), expires: NOW + 600 }, NOW)).unwrap();
        let hpke = KeyPair::from_secret([1 + n; 32]).public();
        let join = api::Join {
            invite: b64(&setup.id),
            hpke: b64(&hpke),
            proof: b64(&setup.join_proof(&key.public(), &hpke)),
            confirm: b64(&setup.confirm_proof(&key.public(), &hpke)),
        };
        let a = answer(&server, signed(key, "POST", "/v1/join", &serde_json::to_vec(&join).unwrap(), &[], NOW, 10 + i as u64), NOW);
        assert_eq!(a.status, 200, "{}", a.body);
    }
    notes_of(&bucket)
}
