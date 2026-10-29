//! Quint traces replayed against pile-server's real rules (`Gateway`, `LocalControl`,
//! `Registry`) over its in-memory bucket. A trace comes from `quint run --mbt --out-itf`: each
//! state carries the action Quint took (`mbt::actionTaken`) and its nondeterministic picks
//! (`mbt::nondetPicks`); the harness does the same thing to the real code and compares.

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::executor::block_on;
use pile_protocol::api::{self, InviteState, JoinState};
use pile_protocol::device::{DeviceId, DeviceKey};
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{b64, handover, request, sha256, unb64};
use pile_server::memory::Memory;
use pile_server::registry::Setup;
use pile_server::{Gateway, LocalControl, Request, Silent};
use serde::de::DeserializeOwned;

/// One state of a trace: the action that led to it, its picks (`None` picks left out), and the
/// model's variables after it.
pub struct Step<S> {
    pub action: String,
    pub picks: BTreeMap<String, serde_json::Value>,
    pub state: S,
}

/// A trace from `path` (relative to this crate), decoded with the `itf` crate.
pub fn trace<S: DeserializeOwned>(path: &str) -> Vec<Step<S>> {
    let path = format!("{}/{path}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut taken = Vec::new();
    for state in json["states"].as_array_mut().expect("an ITF trace") {
        let map = state.as_object_mut().unwrap();
        // An instance's variables are named `registryOld::registry::acked`: keep the last part.
        let renamed: serde_json::Map<_, _> =
            std::mem::take(map).into_iter().map(|(k, v)| (k.rsplit("::").next().unwrap().to_owned(), v)).collect();
        *map = renamed;
        let action = map.remove("actionTaken").and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        let picks = match map.remove("nondetPicks") {
            Some(serde_json::Value::Object(picks)) => picks
                .into_iter()
                .filter(|(_, v)| v["tag"] == "Some")
                .map(|(k, v)| (k, v["value"].clone()))
                .collect(),
            _ => BTreeMap::new(),
        };
        taken.push((action, picks));
    }
    if let Some(vars) = json["vars"].as_array_mut() {
        for var in vars.iter_mut() {
            let name = var.as_str().unwrap().rsplit("::").next().unwrap().to_owned();
            *var = name.into();
        }
    }
    let decoded: itf::Trace<S> = itf::trace_from_value(json).unwrap_or_else(|e| panic!("{path}: {e}"));
    decoded
        .states
        .into_iter()
        .zip(taken)
        .map(|(state, (action, picks))| Step { action, picks, state: state.value })
        .collect()
}

pub fn pick_str<'a>(picks: &'a BTreeMap<String, serde_json::Value>, name: &str) -> &'a str {
    picks[name].as_str().unwrap_or_else(|| panic!("pick {name}"))
}

pub fn pick_bool(picks: &BTreeMap<String, serde_json::Value>, name: &str) -> bool {
    picks[name].as_bool().unwrap_or_else(|| panic!("pick {name}"))
}

pub type Server = Gateway<Arc<Memory>, LocalControl<Arc<Memory>, Silent>>;

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

const SERVER: &str = "https://pile.test";

/// A pile with three devices, "A", "B" and "C" (the model's names), joined through the real
/// invite flow, over an in-memory bucket. `server` is the control plane's current instance
/// (on Cloudflare: the Durable Object's), `None` while it's reset.
pub struct Pile {
    pub bucket: Arc<Memory>,
    pub server: Option<Server>,
    pub now: i64,
    pub epoch: u64,
    nonce: u64,
    keys: BTreeMap<String, DeviceKey>,
}

impl Pile {
    pub fn new() -> Pile {
        let bucket = Arc::new(Memory::new());
        let now = 1_000_000;
        let (registry, _) = block_on(pile_server::Registry::load(&bucket, now, 1)).unwrap();
        let server = Gateway { bucket: bucket.clone(), control: LocalControl::new(bucket.clone(), Silent, registry), build: "replay" };
        let keys = [("A", 1u8), ("B", 2), ("C", 3)]
            .into_iter()
            .map(|(name, seed)| (name.to_owned(), DeviceKey::from_seed(&[seed; 32])))
            .collect();
        let mut pile = Pile { bucket, server: Some(server), now, epoch: 1, nonce: 0, keys };
        // "A" by the setup code, then "A" invites "B" and "C".
        let setup = Invite { flags: invite::SETUP, id: [0xaa; 16], secret: [0xbb; 16], server: SERVER.into() };
        let control = &pile.server().control;
        block_on(control.add_setup(&Setup { id: setup.id, verifier: setup.verifier(), expires: now + 600 }, now)).unwrap();
        let joined = pile.join("A", &setup, &KeyPair::from_secret([1; 32]).public());
        assert_eq!(joined.status, 200);
        pile.add("A", "B", 7);
        pile.add("A", "C", 8);
        pile
    }

    pub fn server(&self) -> &Server {
        self.server.as_ref().expect("the control plane is running")
    }

    pub fn id(&self, device: &str) -> DeviceId {
        self.keys[device].id()
    }

    /// The device the model calls `device` sends a signed request.
    pub fn send(&mut self, device: &str, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> Answer {
        self.nonce += 1;
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&self.nonce.to_be_bytes());
        let key = &self.keys[device];
        let mut headers: Vec<(String, String)> = request::sign(key, method, target, self.now, &nonce, &sha256(body))
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v))
            .collect();
        headers.push(("Content-Length".into(), body.len().to_string()));
        headers.extend(extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())));
        let request = Request { method: method.into(), target: target.into(), headers, body: body.to_vec() };
        let response = block_on(self.server().handle(request, self.now));
        Answer { status: response.status, body: response.body.unwrap_or_default(), headers: response.headers }
    }

    fn join(&mut self, device: &str, invite: &Invite, hpke: &[u8; 32]) -> Answer {
        let key = self.keys[device].public();
        let join = api::Join {
            invite: b64(&invite.id),
            hpke: b64(hpke),
            proof: b64(&invite.join_proof(&key, hpke)),
            confirm: b64(&invite.confirm_proof(&key, hpke)),
        };
        self.send(device, "POST", "/v1/join", &serde_json::to_vec(&join).unwrap(), &[])
    }

    /// The whole join, as `crates/pile-server/tests/rules.rs` does it: `by` invites, `new`
    /// joins, `by` checks and confirms, `new` opens the key.
    fn add(&mut self, by: &str, new: &str, secret: u8) {
        let invite = Invite { flags: 0, id: [secret; 16], secret: [secret.wrapping_add(1); 16], server: SERVER.into() };
        let made = api::NewInvite {
            id: b64(&invite.id),
            verifier: b64(&invite.verifier()),
            flags: 0,
            expires: self.now + invite::LIFETIME,
            name: b64(b"sealed name"),
        };
        assert_eq!(self.send(by, "POST", "/v1/invites", &serde_json::to_vec(&made).unwrap(), &[]).status, 201);
        let one_time = KeyPair::from_secret([secret; 32]);
        assert_eq!(self.join(new, &invite, &one_time.public()).status, 202);
        let status = self.send(by, "GET", &format!("/v1/invites/{}", b64(&invite.id)), b"", &[]);
        let status: api::InviteStatus = serde_json::from_slice(&status.body).unwrap();
        assert_eq!(status.state, InviteState::Claimed);
        let claim = status.claim.unwrap();
        let hpke: [u8; 32] = unb64(&claim.hpke).unwrap().try_into().unwrap();
        let new_key = self.keys[new].public();
        let sealed = handover::seal(&invite, &new_key, &hpke, &KeyPair::from_secret([9; 32]), &[0x5e; 32]).unwrap();
        let confirm = api::Confirm { sealed: Some(b64(&sealed)) };
        let path = format!("/v1/invites/{}/confirm", b64(&invite.id));
        assert_eq!(self.send(by, "POST", &path, &serde_json::to_vec(&confirm).unwrap(), &[]).status, 200);
        let got = self.send(new, "GET", &format!("/v1/join/{}", b64(&invite.id)), b"", &[]);
        let got: api::JoinStatus = serde_json::from_slice(&got.body).unwrap();
        assert_eq!(got.state, JoinState::Active);
    }

    /// The bucket's names under `prefix`.
    pub fn names(&self, prefix: &str) -> Vec<String> {
        self.bucket.contents().into_iter().map(|(name, _)| name).filter(|n| n.starts_with(prefix)).collect()
    }
}

impl Default for Pile {
    fn default() -> Self {
        Pile::new()
    }
}
