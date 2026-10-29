//! The control plane: who is a device, invites, removal, the manifests' generation. One
//! `LocalControl` per pile: in the native server's process, or inside the Worker's Durable
//! Object, which the Worker reaches through `wire`. Its registry sits behind one lock, so the
//! notes it writes go one at a time, as a Durable Object's requests do.
//!
//! A change under `m/` is two calls around the bucket's part: `manifest_begin` before it (the
//! change is pending), `manifests_changed` after (the generation moves on, the others are
//! rung). If the second never comes (the request was dropped between them: a client that
//! hung up, a Worker that ran out of time), the pending entry keeps listings of `m/` from
//! answering 304, and after `PENDING_GRACE` it's finished as if the second had come: the write
//! either landed or didn't, and a generation moved for nothing costs one listing.

use std::collections::BTreeMap;
use std::io;

use futures::lock::Mutex;
use pile_protocol::api::{self, Code, Event, Gen};
use pile_protocol::device::{DeviceId, DevicePublic};
use pile_protocol::request::Signed;
use serde::{Deserialize, Serialize};

use crate::registry::{Op, Refused, Registry, Setup};
use crate::{Bell, Bucket, get_note, list_all};

/// How long a begun change under `m/` may wait for its `manifests_changed`.
pub const PENDING_GRACE: i64 = 30;

/// A device the registry let through, and the manifests' generation when it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub device: DeviceId,
    pub generation: Gen,
    /// A manifest change begun and not finalized: the generation may be behind the bucket.
    pub pending: bool,
}

/// A change under `m/` begun and not yet finished, as a Durable Object keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub name: String,
    pub by: String,
    pub since: i64,
}

/// The control plane's requests, past the signature check.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "call", content = "id", rename_all = "kebab-case")]
pub enum Call {
    CreateInvite,
    InviteStatus(String),
    Confirm(String),
    Join,
    JoinStatus(String),
    Devices,
    Remove(String),
}

/// The control plane, wherever it runs.
pub trait Control {
    /// A device's signed request, for `op`.
    fn auth(&self, signed: &Signed, op: Op<'_>, now: i64) -> impl Future<Output = Result<Grant, Refused>>;
    /// Before a write or removal of `name` under `m/` by `by`: recorded (durably, where that
    /// means anything) before it answers; an error fails the request before the bucket is
    /// touched.
    fn manifest_begin(&self, by: DeviceId, name: &str, now: i64) -> impl Future<Output = Result<(), Refused>>;
    /// After it, whatever the bucket said: the pending entry is cleared, the generation moves
    /// on, and the others are rung if `ring`. The generation after it; `None` if it isn't
    /// known (a control plane that didn't answer).
    fn manifests_changed(&self, by: DeviceId, name: &str, ring: bool, now: i64) -> impl Future<Output = Option<Gen>>;
    /// A control request with its body: an answer's status and JSON.
    fn call(&self, call: &Call, signed: &Signed, body: &[u8], now: i64) -> impl Future<Output = Result<(u16, Vec<u8>), Refused>>;
}

pub struct LocalControl<B, L> {
    bucket: B,
    bell: L,
    registry: Mutex<Registry>,
    /// Changes under `m/` begun and not finished: name → (by, since).
    pending: std::sync::Mutex<BTreeMap<String, (DeviceId, i64)>>,
}

fn json<T: Serialize>(status: u16, value: &T) -> Result<(u16, Vec<u8>), Refused> {
    Ok((status, serde_json::to_vec(value).expect("JSON")))
}

fn body<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, Refused> {
    serde_json::from_slice(bytes).map_err(|e| Refused::new(Code::BadRequest, format!("the body isn't right: {e}")))
}

impl<B: Bucket, L: Bell> LocalControl<B, L> {
    pub fn new(bucket: B, bell: L, registry: Registry) -> Self {
        LocalControl { bucket, bell, registry: Mutex::new(registry), pending: Default::default() }
    }

    /// The registry the bucket's notes say, for a server starting at `now`.
    pub async fn load(bucket: B, bell: L, now: i64, epoch: u64) -> io::Result<(Self, Vec<String>)> {
        let (registry, problems) = Registry::load(&bucket, now, epoch).await?;
        Ok((LocalControl::new(bucket, bell, registry), problems))
    }

    /// The registry from the bucket's `s/`, in one listing, reading only the notes not in
    /// `known` (a Durable Object's copy): what a fresh Durable Object instance does every time.
    /// The bucket's notes are the registry: the server writes a note to the bucket before it
    /// keeps it anywhere, so a note only in `known` was never written and is dropped, and a
    /// note `known` lacks (its copy lost, or reset before it was kept) is read.
    pub async fn load_reconciled(bucket: B, bell: L, now: i64, epoch: u64, known: Vec<(String, Vec<u8>)>) -> io::Result<(Self, Vec<String>)> {
        let mut known: BTreeMap<String, Vec<u8>> = known.into_iter().collect();
        let mut notes = Vec::new();
        for name in list_all(&bucket, "s/").await? {
            let bytes = match known.remove(&name) {
                Some(bytes) => Some(bytes),
                None => get_note(&bucket, &name).await?,
            };
            if let Some(bytes) = bytes {
                notes.push((name, bytes));
            }
        }
        let (registry, problems) = Registry::from_notes(notes, now, epoch);
        Ok((LocalControl::new(bucket, bell, registry), problems))
    }

    pub fn bell(&self) -> &L {
        &self.bell
    }

    pub fn bucket(&self) -> &B {
        &self.bucket
    }

    /// Puts a setup invite in, if it isn't there.
    pub async fn add_setup(&self, setup: &Setup, now: i64) -> Result<(), Refused> {
        self.registry.lock().await.add_setup(&self.bucket, setup, now).await
    }

    pub async fn has_devices(&self) -> bool {
        self.registry.lock().await.has_devices()
    }

    /// Whether `device` is on the list and not removed.
    pub async fn is_active(&self, device: DeviceId) -> bool {
        self.registry.lock().await.is_active(device)
    }

    /// The registry's notes, for a snapshot, and how many there are.
    pub async fn notes(&self) -> Vec<(String, Vec<u8>)> {
        self.registry.lock().await.notes().map(|(n, b)| (n.clone(), b.clone())).collect()
    }

    /// The changes under `m/` begun and not finished, for a Durable Object to keep.
    pub fn pending(&self) -> Vec<Pending> {
        let pending = self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        pending.iter().map(|(name, (by, since))| Pending { name: name.clone(), by: by.to_string(), since: *since }).collect()
    }

    /// Changes a Durable Object kept from an instance before this one: finished at once (this
    /// instance's generations have a new epoch anyway, so a device's next listing is a whole
    /// one), each ringing the others as a finished change would.
    pub async fn restore_pending(&self, pending: Vec<Pending>) {
        let mut registry = self.registry.lock().await;
        for by in pending.iter().filter_map(|p| DeviceId::parse(&p.by)) {
            self.finish(&mut registry, by, true);
        }
    }

    /// The generation moves on; the others are rung if `ring`.
    fn finish(&self, registry: &mut Registry, by: DeviceId, ring: bool) -> Gen {
        let generation = registry.manifests_changed();
        if ring {
            self.bell.ring(&Event::Manifests { generation: generation.to_string(), by: by.to_string() }, Some(by));
        }
        generation
    }

    /// Finishes every pending change older than `PENDING_GRACE`: whether any is left.
    fn finish_stale(&self, registry: &mut Registry, now: i64) -> bool {
        let stale: Vec<DeviceId> = {
            let mut pending = self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut stale = Vec::new();
            pending.retain(|_, (by, since)| {
                let keep = now - *since <= PENDING_GRACE;
                if !keep {
                    stale.push(*by);
                }
                keep
            });
            stale
        };
        for by in stale {
            self.finish(registry, by, true);
        }
        !self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty()
    }
}

impl<B: Bucket, L: Bell> Control for LocalControl<B, L> {
    async fn auth(&self, signed: &Signed, op: Op<'_>, now: i64) -> Result<Grant, Refused> {
        let mut registry = self.registry.lock().await;
        let device = registry.auth(&self.bucket, signed, op, now).await?;
        let pending = self.finish_stale(&mut registry, now);
        Ok(Grant { device, generation: registry.generation(), pending })
    }

    async fn manifest_begin(&self, by: DeviceId, name: &str, now: i64) -> Result<(), Refused> {
        self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(name.to_owned(), (by, now));
        Ok(())
    }

    async fn manifests_changed(&self, by: DeviceId, name: &str, ring: bool, _now: i64) -> Option<Gen> {
        let mut registry = self.registry.lock().await;
        self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(name);
        Some(self.finish(&mut registry, by, ring))
    }

    async fn call(&self, call: &Call, signed: &Signed, bytes: &[u8], now: i64) -> Result<(u16, Vec<u8>), Refused> {
        let mut registry = self.registry.lock().await;
        let r = &mut *registry;
        self.finish_stale(r, now);
        match call {
            Call::Join => {
                let join: api::Join = body(bytes)?;
                let joined = r.join(&self.bucket, &self.bell, signed, &join, now).await?;
                json(if joined.state == api::JoinState::Active { 200 } else { 202 }, &joined)
            }
            Call::JoinStatus(id) => json(200, &r.join_status(signed, id, now)?),
            _ => {
                let by = r.auth(&self.bucket, signed, Op::Any, now).await?;
                match call {
                    Call::CreateInvite => {
                        let new: api::NewInvite = body(bytes)?;
                        r.create_invite(&self.bucket, by, &new, now).await?;
                        json(201, &serde_json::json!({}))
                    }
                    Call::InviteStatus(id) => json(200, &r.invite_status(by, id, now)?),
                    Call::Confirm(id) => {
                        let confirm: api::Confirm = body(bytes)?;
                        r.confirm(&self.bucket, &self.bell, by, id, &confirm, now).await?;
                        json(200, &serde_json::json!({}))
                    }
                    Call::Devices => json(200, &r.devices()),
                    Call::Remove(target) => json(200, &r.remove(&self.bucket, &self.bell, by, target, now).await?),
                    Call::Join | Call::JoinStatus(_) => unreachable!("answered above"),
                }
            }
        }
    }
}

/// How a Worker asks its Durable Object: each `Control` call as one small JSON request.
pub mod wire {
    use super::*;

    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct SignedWire {
        pub key: String,
        pub time: i64,
        pub nonce: String,
        pub sha256: String,
    }

    impl From<&Signed> for SignedWire {
        fn from(s: &Signed) -> Self {
            SignedWire {
                key: s.key.to_b64(),
                time: s.time,
                nonce: pile_protocol::b64(&s.nonce),
                sha256: pile_protocol::hex(&s.content_sha256),
            }
        }
    }

    impl SignedWire {
        pub fn signed(&self) -> Option<Signed> {
            Some(Signed {
                key: DevicePublic::from_b64(&self.key)?,
                time: self.time,
                nonce: pile_protocol::unb64_exact(&self.nonce)?,
                content_sha256: pile_protocol::unhex(&self.sha256)?,
            })
        }
    }

    #[derive(Serialize, Deserialize, Clone, Debug)]
    #[serde(tag = "op", content = "prefix", rename_all = "kebab-case")]
    pub enum OpWire {
        Any,
        WriteManifest(String),
        RemoveManifest(String),
    }

    impl OpWire {
        pub fn of(op: Op<'_>) -> OpWire {
            match op {
                Op::Any => OpWire::Any,
                Op::WriteManifest(p) => OpWire::WriteManifest(p.to_owned()),
                Op::RemoveManifest(p) => OpWire::RemoveManifest(p.to_owned()),
            }
        }

        pub fn op(&self) -> Op<'_> {
            match self {
                OpWire::Any => Op::Any,
                OpWire::WriteManifest(p) => Op::WriteManifest(p),
                OpWire::RemoveManifest(p) => Op::RemoveManifest(p),
            }
        }
    }

    /// `POST /auth`.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Auth {
        pub signed: SignedWire,
        pub op: OpWire,
        pub now: i64,
    }

    /// `/auth`'s answer.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Granted {
        pub device: String,
        pub generation: String,
        pub pending: bool,
    }

    /// `POST /manifest-begin`: answered with an `Answer`, `{}` or the refusal.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Begin {
        pub by: String,
        pub name: String,
        pub now: i64,
    }

    /// `POST /manifests`: answered with an `Answer` whose body is the generation after, as a
    /// JSON string.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Changed {
        pub by: String,
        pub name: String,
        pub ring: bool,
        pub now: i64,
    }

    /// `POST /call`.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct CallWire {
        pub call: Call,
        pub signed: SignedWire,
        pub body: String,
        pub now: i64,
    }

    /// Any answer: `ok` with a status and JSON, or a refusal.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Answer {
        pub status: u16,
        pub body: String,
        pub refused: Option<(String, String)>,
    }

    impl Answer {
        pub fn of(result: Result<(u16, Vec<u8>), Refused>) -> Answer {
            match result {
                Ok((status, body)) => Answer { status, body: String::from_utf8(body).expect("JSON"), refused: None },
                Err(r) => Answer { status: r.code.status(), body: String::new(), refused: Some((r.code.as_str().into(), r.message)) },
            }
        }

        pub fn result(self) -> Result<(u16, Vec<u8>), Refused> {
            match self.refused {
                None => Ok((self.status, self.body.into_bytes())),
                Some((code, message)) => Err(Refused::new(Code::parse(&code).unwrap_or(Code::Unavailable), message)),
            }
        }
    }

    /// What the Durable Object does with each: `path` and the JSON body in, the JSON answer out.
    pub async fn answer<B: Bucket, L: Bell>(control: &LocalControl<B, L>, path: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let parse_err = |e: serde_json::Error| format!("{path}: {e}");
        let refused = |r: Refused| Answer::of(Err(r));
        let answer = match path {
            "/auth" => {
                let auth: Auth = serde_json::from_slice(bytes).map_err(parse_err)?;
                let signed = auth.signed.signed().ok_or("a malformed signature")?;
                match control.auth(&signed, auth.op.op(), auth.now).await {
                    Ok(g) => {
                        let granted = Granted { device: g.device.to_string(), generation: g.generation.to_string(), pending: g.pending };
                        Answer { status: 200, body: serde_json::to_string(&granted).expect("JSON"), refused: None }
                    }
                    Err(r) => refused(r),
                }
            }
            "/manifest-begin" => {
                let begin: Begin = serde_json::from_slice(bytes).map_err(parse_err)?;
                let by = DeviceId::parse(&begin.by).ok_or("a malformed device")?;
                Answer::of(control.manifest_begin(by, &begin.name, begin.now).await.map(|()| (200, b"{}".to_vec())))
            }
            "/manifests" => {
                let changed: Changed = serde_json::from_slice(bytes).map_err(parse_err)?;
                let by = DeviceId::parse(&changed.by).ok_or("a malformed device")?;
                let generation = control.manifests_changed(by, &changed.name, changed.ring, changed.now).await;
                let generation = generation.expect("a local control plane knows its generation");
                Answer { status: 200, body: serde_json::to_string(&generation.to_string()).expect("JSON"), refused: None }
            }
            "/call" => {
                let call: CallWire = serde_json::from_slice(bytes).map_err(parse_err)?;
                let signed = call.signed.signed().ok_or("a malformed signature")?;
                let body = pile_protocol::unb64(&call.body).ok_or("a malformed body")?;
                Answer::of(control.call(&call.call, &signed, &body, call.now).await)
            }
            other => return Err(format!("no such call: {other}")),
        };
        Ok(serde_json::to_vec(&answer).expect("JSON"))
    }
}
