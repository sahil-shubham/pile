//! pile-server's real rules (`Gateway`, `LocalControl`, `Registry`) over an in-memory bucket,
//! with devices that sign their requests, for `specs/server.qnt`'s traces to drive. Every
//! request the server is sent is kept (`received`), so a test can look through everything the
//! server was ever shown; and a request can be cut with its bucket writes on their way
//! (`cut`), to land later (`land`), as a Durable Object reset mid-request leaves them.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use pile_protocol::api::{self, InviteState, JoinState};
use pile_protocol::device::{DeviceId, DeviceKey};
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{b64, handover, hex, request, sha256, unb64};
use pile_server::control::{Change, Pending};
use pile_server::registry::{Fresh, Op};
use pile_server::Control as _;
use pile_server::memory::Memory;
use pile_server::registry::Setup;
use pile_server::{Bucket, Gateway, LocalControl, Object, Page, Put, PutError, Request, Silent};

/// Writes on their way to the bucket: name and bytes.
type Held = Vec<(String, Vec<u8>)>;

/// The in-memory bucket every instance of the control plane shares. While `held` is `Some`,
/// writes don't reach it: they're kept there, on their way, and the writer is told the bucket
/// didn't answer.
#[derive(Clone, Default)]
pub struct Shared {
    pub memory: Arc<Memory>,
    held: Arc<Mutex<Option<Held>>>,
}

impl Bucket for Shared {
    type Body = Vec<u8>;

    fn kind(&self) -> &'static str {
        "memory"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<Vec<u8>>>> {
        self.memory.get(name).await
    }

    async fn put_new(&self, name: &str, body: Vec<u8>, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        if let Some(held) = self.held.lock().unwrap().as_mut() {
            held.push((name.to_owned(), body));
            return Err(PutError::Io(io::Error::other("the instance went away with this write on its way")));
        }
        self.memory.put_new(name, body, len, sha256).await
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        self.memory.list(prefix, after, limit).await
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        self.memory.delete(name).await
    }
}

pub type Control = LocalControl<Shared, Silent>;
pub type Server = Gateway<Shared, Control>;

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
    pub headers: Vec<(&'static str, String)>,
}

impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// A refusal's code (`api::Refusal`), `None` for an answer that isn't one.
    pub fn code(&self) -> Option<String> {
        let refusal: api::Refusal = serde_json::from_slice(&self.body).ok()?;
        Some(refusal.code)
    }
}

pub const SERVER: &str = "https://pile.test";

/// The pile's encryption key, as the inviting devices hand it over.
pub const PILE_KEY: [u8; 32] = [0x5e; 32];

/// A pile with three devices, "A", "B" and "C" (the models' names), joined through the real
/// invite flow, over an in-memory bucket. `server` is the control plane's current instance
/// (on Cloudflare: the Durable Object's), `None` while it's reset.
pub struct Pile {
    pub bucket: Shared,
    pub server: Option<Server>,
    pub now: i64,
    pub epoch: u64,
    /// Every request the server was sent: its target, headers and body.
    pub received: Vec<Vec<u8>>,
    nonce: u64,
    keys: BTreeMap<String, DeviceKey>,
}

impl Pile {
    pub fn new() -> Pile {
        let bucket = Shared::default();
        let now = 1_000_000;
        let (registry, _) = block_on(pile_server::Registry::load(&bucket, now, 1)).unwrap();
        let server = Gateway { bucket: bucket.clone(), control: LocalControl::new(bucket.clone(), Silent, registry), build: "replay", bundle: None };
        let mut pile = Pile { bucket, server: Some(server), now, epoch: 1, received: Vec::new(), nonce: 0, keys: BTreeMap::new() };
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

    pub fn control(&self) -> &Control {
        &self.server().control
    }

    /// A fresh instance of the control plane, as a Durable Object starts one
    /// (doorbell.rs `Inner::control`): a new epoch; the registry from the bucket's `s/`,
    /// reading only the notes `known` (its stored copy) lacks; the stored pending changes put
    /// back.
    pub fn start(&mut self, known: Vec<(String, Vec<u8>)>, pending: Vec<Pending>) {
        self.epoch += 1;
        let (control, problems) = block_on(LocalControl::load_reconciled(self.bucket.clone(), Silent, self.now, self.epoch, known)).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        control.restore_pending(pending);
        self.server = Some(Gateway { bucket: self.bucket.clone(), control, build: "replay", bundle: None });
    }

    /// `request`, cut: the instance goes while the bucket writes it sent are on their way.
    /// Those writes, to land later (`land`) or never.
    pub fn cut(&mut self, request: impl FnOnce(&mut Pile)) -> Vec<(String, Vec<u8>)> {
        *self.bucket.held.lock().unwrap() = Some(Vec::new());
        request(self);
        self.server = None;
        self.bucket.held.lock().unwrap().take().unwrap_or_default()
    }

    /// A write a cut request left on its way reaches the bucket (put-if-absent, as it was
    /// sent): whether it wrote.
    pub fn land(&self, name: &str, bytes: Vec<u8>) -> bool {
        block_on(pile_server::put_note(&self.bucket, name, bytes)).unwrap()
    }

    /// The signing key of the device the models call `device`.
    pub fn key(&mut self, device: &str) -> &DeviceKey {
        self.keys.entry(device.to_owned()).or_insert_with(|| device_key(device))
    }

    pub fn id(&mut self, device: &str) -> DeviceId {
        self.key(device).id()
    }

    /// The device the models call `device` sends a signed request.
    pub fn send(&mut self, device: &str, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> Answer {
        let request = self.sign(device, method, target, body, extra);
        self.deliver(request)
    }

    /// A request `device` signs now, to be delivered (`deliver`) now or later, once or more.
    pub fn sign(&mut self, device: &str, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> Request<Vec<u8>> {
        self.nonce += 1;
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&self.nonce.to_be_bytes());
        let now = self.now;
        let key = self.key(device);
        let mut headers: Vec<(String, String)> =
            request::sign(key, method, target, now, &nonce, &sha256(body)).into_iter().map(|(n, v)| (n.to_owned(), v)).collect();
        headers.push(("Content-Length".into(), body.len().to_string()));
        headers.extend(extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())));
        Request { method: method.into(), target: target.into(), headers, body: body.to_vec() }
    }

    /// `request` reaches the server now (kept in `received`).
    pub fn deliver(&mut self, request: Request<Vec<u8>>) -> Answer {
        let mut shown = format!("{} {}\n", request.method, request.target).into_bytes();
        for (n, v) in &request.headers {
            shown.extend_from_slice(format!("{n}: {v}\n").as_bytes());
        }
        shown.extend_from_slice(&request.body);
        self.received.push(shown);
        let response = block_on(self.server().handle(request, self.now));
        Answer { status: response.status, body: response.body.unwrap_or_default(), headers: response.headers }
    }

    /// Anyone's unsigned request (a shared page's reader).
    pub fn public(&mut self, method: &str, target: &str) -> Answer {
        self.deliver(Request { method: method.into(), target: target.into(), headers: Vec::new(), body: Vec::new() })
    }

    pub fn send_json<T: serde::Serialize>(&mut self, device: &str, method: &str, target: &str, value: &T) -> Answer {
        self.send(device, method, target, &serde_json::to_vec(value).unwrap(), &[])
    }

    /// A change under `m/` begun as the gateway begins it: the writing request's own `auth`
    /// (`Control::auth` with its `begin`), and nothing more of that request.
    pub fn begin(&mut self, device: &str, name: &str, change: Change) {
        self.nonce += 1;
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&self.nonce.to_be_bytes());
        let (method, op) = match change {
            Change::Write => ("PUT", Op::WriteManifest(&name[..35])),
            Change::Removal => ("DELETE", Op::RemoveManifest(&name[..35])),
        };
        let now = self.now;
        let target = format!("/v1/o/{name}");
        let headers = request::sign(self.key(device), method, &target, now, &nonce, &sha256(b""));
        let signed = request::verify(method, &target, |n| headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_str()))
            .expect("a request just signed");
        block_on(self.control().auth(&signed, op, Fresh::Strict, Some((name, change)), now)).expect("the device is let in");
    }

    /// `by` makes `invite` (`POST /v1/invites`): the status.
    pub fn create_invite(&mut self, by: &str, invite: &Invite) -> u16 {
        let made = api::NewInvite {
            id: b64(&invite.id),
            verifier: b64(&invite.verifier()),
            flags: invite.flags,
            expires: self.now + invite::LIFETIME,
            name: b64(b"sealed name"),
        };
        self.send_json(by, "POST", "/v1/invites", &made).status
    }

    /// `device` joins with what it read from `invite`'s code (`POST /v1/join`), with the
    /// one-time key `hpke`.
    pub fn join(&mut self, device: &str, invite: &Invite, hpke: &[u8; 32]) -> Answer {
        let key = self.key(device).public();
        let join = api::Join {
            invite: b64(&invite.id),
            hpke: b64(hpke),
            proof: b64(&invite.join_proof(&key, hpke)),
            confirm: b64(&invite.confirm_proof(&key, hpke)),
        };
        self.send_json(device, "POST", "/v1/join", &join)
    }

    /// `by`'s look at its invite (`GET /v1/invites/<id>`).
    pub fn invite_status(&mut self, by: &str, invite: &Invite) -> api::InviteStatus {
        let answer = self.send(by, "GET", &format!("/v1/invites/{}", b64(&invite.id)), b"", &[]);
        assert_eq!(answer.status, 200, "{}", String::from_utf8_lossy(&answer.body));
        serde_json::from_slice(&answer.body).unwrap()
    }

    /// `by` confirms `invite` with `sealed` (`POST /v1/invites/<id>/confirm`).
    pub fn confirm(&mut self, by: &str, invite: &Invite, sealed: &[u8]) -> Answer {
        let confirm = api::Confirm { sealed: Some(b64(sealed)) };
        self.send_json(by, "POST", &format!("/v1/invites/{}/confirm", b64(&invite.id)), &confirm)
    }

    /// The joining device's look at its join (`GET /v1/join/<id>`).
    pub fn join_status(&mut self, device: &str, invite: &Invite) -> Answer {
        self.send(device, "GET", &format!("/v1/join/{}", b64(&invite.id)), b"", &[])
    }

    /// The whole join, as `crates/pile-server/tests/rules.rs` does it: `by` invites, `new`
    /// joins, `by` checks the claim and seals the key, `new` opens it.
    fn add(&mut self, by: &str, new: &str, secret: u8) {
        let invite = Invite { flags: 0, id: [secret; 16], secret: [secret.wrapping_add(1); 16], server: SERVER.into() };
        assert_eq!(self.create_invite(by, &invite), 201);
        let one_time = KeyPair::from_secret([secret; 32]);
        assert_eq!(self.join(new, &invite, &one_time.public()).status, 202);
        let status = self.invite_status(by, &invite);
        assert_eq!(status.state, InviteState::Claimed);
        let claim = status.claim.unwrap();
        let hpke: [u8; 32] = unb64(&claim.hpke).unwrap().try_into().unwrap();
        let new_key = self.key(new).public();
        assert!(invite.confirms(&new_key, &hpke, &unb64(&claim.confirm).unwrap().try_into().unwrap()));
        let sealed = handover::seal(&invite, &new_key, &hpke, &KeyPair::from_secret([9; 32]), &PILE_KEY).unwrap();
        assert_eq!(self.confirm(by, &invite, &sealed).status, 200);
        let got: api::JoinStatus = serde_json::from_slice(&self.join_status(new, &invite).body).unwrap();
        assert_eq!(got.state, JoinState::Active);
        let opened = handover::open(&invite, &new_key, &one_time, &unb64(&got.sealed.unwrap()).unwrap()).unwrap();
        assert_eq!(opened, PILE_KEY);
    }

    /// The bucket's names under `prefix`.
    pub fn names(&self, prefix: &str) -> Vec<String> {
        self.bucket.memory.contents().into_iter().map(|(name, _)| name).filter(|n| n.starts_with(prefix)).collect()
    }

    /// Whether `secret` is anywhere the server could read it (`within`): in a request it was
    /// sent, or in its bucket (names or bytes).
    pub fn server_has(&self, secret: &[u8]) -> bool {
        self.received.iter().any(|r| within(r, secret))
            || self.bucket.memory.contents().iter().any(|(n, b)| within(n.as_bytes(), secret) || within(b, secret))
    }
}

impl Default for Pile {
    fn default() -> Self {
        Pile::new()
    }
}

/// The signing key of the device the models call `device`, made from its name.
pub fn device_key(device: &str) -> DeviceKey {
    let mut seed = [0x70u8; 32];
    let n = device.len().min(31);
    seed[..n].copy_from_slice(&device.as_bytes()[..n]);
    DeviceKey::from_seed(&seed)
}

/// Whether `secret` is in `hay` as bytes, base64 or hex.
pub fn within(hay: &[u8], secret: &[u8]) -> bool {
    [secret.to_vec(), b64(secret).into_bytes(), hex(secret).into_bytes()]
        .iter()
        .any(|form| hay.windows(form.len()).any(|w| w == form.as_slice()))
}
