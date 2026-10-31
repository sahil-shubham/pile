//! The control plane: who is a device, invites, removal, the manifests' generation. One
//! `LocalControl` per pile: in the native server's process, or inside the Worker's Durable
//! Object, which the Worker reaches through `wire`. Its registry sits behind one lock, so the
//! notes it writes go one at a time, as a Durable Object's requests do.
//!
//! A change under `m/` is begun by the request's own `auth` (its `begin`: the change is pending
//! from the moment the device is let in, stored by a Durable Object before it answers, so before
//! the bucket is touched) and finished after the bucket's part (`manifests_changed`: the
//! generation moves on, the others are rung). One call to the control plane, not two: a refused
//! `auth` begins nothing. If the end never comes (the request was dropped between them: a client
//! that hung up, a Worker that ran out of time), the pending entry keeps listings of `m/` from
//! answering 304. Past `PENDING_GRACE` it's finished as if the end had come, but only once
//! the bucket shows the change done (a write's name there, a removal's gone): a write still
//! on its way (a slow upload, or one that outlived a Durable Object instance) can land later,
//! and a generation moved before it would leave a device that listed between told "nothing
//! new" from then on. A change the bucket never shows (its request died before the bucket
//! took it) stays pending until it's sent again, costing listings their 304, never a manifest.
//!
//! **Writing that didn't pass through it.** A device still syncing straight to the bucket (on
//! a token, during a move or going back: `docs/research/migration.md`) writes and removes
//! manifests the generation never hears of. So a listing of `m/` that would answer 304 (its
//! `ETag` the generation, nothing pending) has the control plane look at the bucket itself
//! when it last did `BUCKET_CHECK` or more ago (`look_due`): it lists `m/` and compares the
//! names and ETags with what it knows (`Looked`: its last look's listing, with the changes
//! made through it since); any difference moves the generation, so the listing answers 200,
//! and rings the others (`api::BY_BUCKET`). Every change it knows of moved the generation as
//! it learned it, so a listing that matches is nothing new to anyone. A new instance lists
//! `m/` as it loads, before any device can hold its epoch's generation. At most one listing
//! of `m/` a pile per `BUCKET_CHECK`, and only while devices look: the R2 operation a 304
//! otherwise spares, a minute's worth at a time (`docs/research/server-cpu.md`: in the
//! Durable Object, so none of the Worker's CPU).
//!
//! The nonces of the strict requests it lets in are kept by its `Registry`; a Durable Object
//! stores them (`unstored`, `replay_floor`) before it answers, and a new instance takes them back
//! (`resume_replay`), so a woken object refuses exactly what the ones before it took.

use std::collections::BTreeMap;
use std::io;

use futures::lock::Mutex;
use pile_protocol::api::{self, Code, Event, Gen};
use pile_protocol::device::{DeviceId, DevicePublic};
use pile_protocol::replay::Entry;
use pile_protocol::request::Signed;
use serde::{Deserialize, Serialize};
use vstd::prelude::*;

use crate::registry::{Fresh, Op, Refused, Registry, Setup};
use crate::{Bell, Bucket, get_note, list_all, list_tagged};

/// How long a begun change under `m/` may wait for its `manifests_changed` before the bucket
/// is asked whether it's done; and how long until it's asked again, if it isn't.
pub const PENDING_GRACE: i64 = 30;

verus! {

/// How long at least between two of the control plane's looks at the bucket's `m/`, for
/// manifests written or removed straight there: one R2 listing a minute, at most, a pile.
pub const BUCKET_CHECK: i64 = 60;

/// C1: a look is due when none was made in this instance, when the last was `BUCKET_CHECK` or
/// more ago, or when the clock went back past it.
pub open spec fn look_due_spec(last: Option<i64>, now: int) -> bool {
    match last {
        None => true,
        Some(l) => now < l || now - l >= BUCKET_CHECK,
    }
}

/// Whether a look at the bucket is due at `now`, the last having been at `last`; for any
/// clock, without overflow.
pub fn look_due(last: Option<i64>, now: i64) -> (due: bool)
    ensures
        due == look_due_spec(last, now as int),
{
    match last {
        None => true,
        // Injected bug (`--cfg verus_bug_look_overflows`): the plain subtraction, which
        // overflows for a clock far enough from the last look.
        #[cfg(verus_bug_look_overflows)]
        Some(l) => now < l || now - l >= BUCKET_CHECK,
        #[cfg(not(verus_bug_look_overflows))]
        Some(l) => now < l || (now as i128) - (l as i128) >= BUCKET_CHECK as i128,
    }
}

/// C2: a listing of `m/` makes the control plane look exactly when it would otherwise answer
/// 304 (the `ETag` it sent is the generation, nothing is pending) and a look is due.
pub fn looks(current: bool, pending: bool, last: Option<i64>, now: i64) -> (l: bool)
    ensures
        l == (current && !pending && look_due_spec(last, now as int)),
{
    current && !pending && look_due(last, now)
}

} // verus!

/// A device the registry let through, and the manifests' generation when it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    pub device: DeviceId,
    pub generation: Gen,
    /// A manifest change begun and not finalized: the generation may be behind the bucket.
    pub pending: bool,
}

/// What a change under `m/` does to its name.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    /// A write: done once the bucket has the name.
    #[default]
    Write,
    /// A removal: done once the bucket hasn't.
    Removal,
}

/// A change under `m/` begun and not yet finished, as a Durable Object keeps it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub name: String,
    pub by: String,
    /// A copy stored before changes said what they were reads as a write.
    #[serde(default)]
    pub change: Change,
    /// When it was begun, or the bucket last didn't show it done.
    pub since: i64,
}

/// A pending change in memory: `Pending` without its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Begun {
    by: DeviceId,
    change: Change,
    since: i64,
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
    /// A device's signed request, for `op`, as fresh as `fresh` says. With `begin`, a write or
    /// removal (`Change`) of that name under `m/` by the device let in: recorded as pending
    /// (durably, where that means anything) before it answers; a refusal begins nothing, and an
    /// error fails the request before the bucket is touched. With `look`, a listing's first page
    /// under `m/` and the generation its `ETag` names: if that's the generation, nothing is
    /// pending and a look is due (`looks`), the bucket's `m/` is looked at first, and the
    /// generation moves if it holds what this doesn't know.
    fn auth(
        &self,
        signed: &Signed,
        op: Op<'_>,
        fresh: Fresh,
        begin: Option<(&str, Change)>,
        look: Option<Gen>,
        now: i64,
    ) -> impl Future<Output = Result<Grant, Refused>>;
    /// After the bucket's part of a change begun by `auth`, whatever the bucket said: the
    /// pending entry is cleared, the generation moves on, and if `written` (the ETag of the
    /// manifest the bucket took) the others are rung. The generation after it; `None` if it
    /// isn't known (a control plane that didn't answer).
    fn manifests_changed(&self, by: DeviceId, name: &str, written: Option<&str>, now: i64) -> impl Future<Output = Option<Gen>>;
    /// A control request with its body: an answer's status and JSON.
    fn call(&self, call: &Call, signed: &Signed, body: &[u8], now: i64) -> impl Future<Output = Result<(u16, Vec<u8>), Refused>>;
}

/// What the control plane knows of the bucket's `m/` (`BUCKET_CHECK`).
#[derive(Default)]
struct Looked {
    /// When it last listed `m/`; none: not in this instance.
    at: Option<i64>,
    /// The manifests it knows the bucket holds, name → ETag: its last listing, with every change
    /// made through it since. Each moved the generation as it was learned. None: not known, so
    /// the next look moves the generation whatever it finds.
    known: Option<BTreeMap<String, String>>,
}

pub struct LocalControl<B, L> {
    bucket: B,
    bell: L,
    registry: Mutex<Registry>,
    /// Changes under `m/` begun and not finished, by name.
    pending: std::sync::Mutex<BTreeMap<String, Begun>>,
    looked: std::sync::Mutex<Looked>,
}

fn json<T: Serialize>(status: u16, value: &T) -> Result<(u16, Vec<u8>), Refused> {
    Ok((status, serde_json::to_vec(value).expect("JSON")))
}

fn body<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Result<T, Refused> {
    serde_json::from_slice(bytes).map_err(|e| Refused::new(Code::BadRequest, format!("the body isn't right: {e}")))
}

/// The bucket's `m/`, name → ETag.
async fn manifests_in<B: Bucket>(bucket: &B) -> io::Result<BTreeMap<String, String>> {
    Ok(list_tagged(bucket, "m/").await?.into_iter().collect())
}

impl<B: Bucket, L: Bell> LocalControl<B, L> {
    /// A control plane that knows nothing of the bucket's `m/` yet: its first look moves the
    /// generation.
    pub fn new(bucket: B, bell: L, registry: Registry) -> Self {
        LocalControl { bucket, bell, registry: Mutex::new(registry), pending: Default::default(), looked: Default::default() }
    }

    /// `new`, knowing the bucket's `m/` as it is at `now`: before any request, so no device
    /// holds this generation yet (a bucket that doesn't answer leaves it unknown).
    async fn knowing(bucket: B, bell: L, registry: Registry, now: i64) -> Self {
        let control = LocalControl::new(bucket, bell, registry);
        if let Ok(known) = manifests_in(&control.bucket).await {
            *control.looked() = Looked { at: Some(now), known: Some(known) };
        }
        control
    }

    /// The registry the bucket's notes say, for a server starting at `now`, and its `m/`.
    pub async fn load(bucket: B, bell: L, now: i64, epoch: u64) -> io::Result<(Self, Vec<String>)> {
        let (registry, problems) = Registry::load(&bucket, now, epoch).await?;
        Ok((LocalControl::knowing(bucket, bell, registry, now).await, problems))
    }

    /// The registry from the bucket's `s/`, in one listing, reading only the notes not in
    /// `known` (a Durable Object's copy): what a fresh Durable Object instance does every time.
    /// The bucket's notes are the registry: the server writes a note to the bucket before it
    /// keeps it anywhere, so a note only in `known` was never written and is dropped, and a
    /// note `known` lacks (its copy lost, or reset before it was kept) is read. Then its `m/`,
    /// in one more listing.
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
        Ok((LocalControl::knowing(bucket, bell, registry, now).await, problems))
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

    /// The nonces taken since this was last asked, with the floor below which nothing is taken:
    /// what a Durable Object stores before it answers (`Registry::unstored`).
    pub async fn unstored(&self) -> (i64, Vec<Entry>) {
        let mut registry = self.registry.lock().await;
        (registry.replay_floor(), registry.unstored())
    }

    /// What the instances before this one stored (`Registry::resume_replay`).
    pub async fn resume_replay(&self, floor: i64, entries: &[Entry]) {
        self.registry.lock().await.resume_replay(floor, entries);
    }

    fn begun(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Begun>> {
        self.pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn looked(&self) -> std::sync::MutexGuard<'_, Looked> {
        self.looked.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Looks at the bucket's `m/` for writing that didn't pass through this (`BUCKET_CHECK`):
    /// if it isn't what's known, the generation moves and every device but `by` (whose
    /// listing this is, and which lists now) is rung. A bucket that doesn't answer shows
    /// nothing: looked at again once the next look is due.
    async fn look(&self, registry: &mut Registry, by: DeviceId, now: i64) {
        let listed = manifests_in(&self.bucket).await;
        let mut looked = self.looked();
        looked.at = Some(now);
        let Ok(listed) = listed else { return };
        if looked.known.as_ref() != Some(&listed) {
            looked.known = Some(listed);
            drop(looked);
            let generation = registry.manifests_changed();
            self.bell.ring(&Event::Manifests { generation: generation.to_string(), by: api::BY_BUCKET.into() }, Some(by));
        }
    }

    /// The changes under `m/` begun and not finished, for a Durable Object to keep.
    pub fn pending(&self) -> Vec<Pending> {
        let begun = self.begun();
        begun.iter().map(|(name, b)| Pending { name: name.clone(), by: b.by.to_string(), change: b.change, since: b.since }).collect()
    }

    /// Changes a Durable Object kept from an instance before this one: pending again, as they
    /// were. Their writes may still be on their way (a Worker's request outlives the instance
    /// it asked), so they're finished as any other: by their end, or once the bucket shows
    /// them done. (This instance's generations have a new epoch, so every device's next
    /// listing is a whole one meanwhile.)
    pub fn restore_pending(&self, pending: Vec<Pending>) {
        let mut begun = self.begun();
        for p in pending {
            if let Some(by) = DeviceId::parse(&p.by) {
                begun.insert(p.name, Begun { by, change: p.change, since: p.since });
            }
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

    /// Asks the bucket about every pending change older than `PENDING_GRACE`: one it shows
    /// done is finished (a write rings, as its end would have), one it doesn't is asked about
    /// again a grace later. Whether any is left pending.
    ///
    /// Never on time alone: a write may land any time before its request ends, and a request
    /// has no bound here (an upload stalls; a Worker's request outlives the instance it
    /// began with). Moving the generation before the write lands would let a device list
    /// between and keep that generation with the manifest missing; finished only once the
    /// bucket shows it, any listing under the new generation lists it.
    ///
    /// One more way a write is over: the bucket holds a later manifest under its prefix. A
    /// device writes its manifests one after another, the next number after its last in the
    /// bucket (`pile-sync` `push_dirty`), so this one landed and was removed since (by the
    /// same device on a bucket connection, which removes its old manifests straight there), or
    /// its request is long over. Left pending, it would cost every listing its 304 for good;
    /// and should it land after all, the next look at the bucket finds it.
    async fn finish_stale(&self, registry: &mut Registry, now: i64) -> bool {
        let stale: Vec<(String, Begun)> =
            self.begun().iter().filter(|(_, b)| now - b.since > PENDING_GRACE).map(|(n, b)| (n.clone(), *b)).collect();
        for (name, begun) in stale {
            // A bucket that doesn't answer shows nothing: asked again later.
            let found = found(&self.bucket, &name).await;
            let write = begun.change == Change::Write;
            let mut done = found.as_ref().is_ok_and(|there| there.is_some() == write);
            if write && !done && found.is_ok() {
                done = superseded(&self.bucket, &name).await.unwrap_or(false);
            }
            let mut pending = self.begun();
            match pending.get_mut(&name) {
                // Begun again while the bucket was asked: that one's own.
                Some(b) if *b != begun => {}
                Some(_) if done => {
                    pending.remove(&name);
                    drop(pending);
                    self.learn(&name, Some(begun.change), found.ok().flatten().as_deref());
                    self.finish(registry, begun.by, write);
                }
                Some(b) => b.since = now,
                None => {}
            }
        }
        !self.begun().is_empty()
    }

    /// What's known of the bucket's `m/` takes a change made through this, as the generation
    /// moves for it: a write the bucket took (`etag`), a removal. Anything else (a write that
    /// didn't land, a change of a kind no longer known) is left to the next look.
    fn learn(&self, name: &str, change: Option<Change>, etag: Option<&str>) {
        if let Some(known) = self.looked().known.as_mut() {
            match (etag, change) {
                (Some(etag), _) => {
                    known.insert(name.to_owned(), etag.to_owned());
                }
                (None, Some(Change::Removal)) => {
                    known.remove(name);
                }
                (None, _) => {}
            }
        }
    }
}

/// `name`'s ETag if the bucket has it: a listing of one name from it.
async fn found<B: Bucket>(bucket: &B, name: &str) -> io::Result<Option<String>> {
    let page = bucket.list(name, None, 1).await?;
    Ok(page.names.into_iter().next().filter(|(n, _)| n == name).map(|(_, etag)| etag))
}

/// Whether the bucket holds a manifest later than `name` under its prefix (`m/<writer>/`, the
/// numbers zero-padded, so later is after): a listing of one name from it.
async fn superseded<B: Bucket>(bucket: &B, name: &str) -> io::Result<bool> {
    let Some(pile_protocol::names::Kind::Manifest { prefix }) = pile_protocol::names::kind(name) else {
        return Ok(false);
    };
    let page = bucket.list(prefix, Some(name), 1).await?;
    Ok(page.names.first().is_some_and(|(n, _)| n.as_str() > name))
}

impl<B: Bucket, L: Bell> Control for LocalControl<B, L> {
    async fn auth(
        &self,
        signed: &Signed,
        op: Op<'_>,
        fresh: Fresh,
        begin: Option<(&str, Change)>,
        look: Option<Gen>,
        now: i64,
    ) -> Result<Grant, Refused> {
        let mut registry = self.registry.lock().await;
        let device = registry.auth(&self.bucket, signed, op, fresh, now).await?;
        let pending = self.finish_stale(&mut registry, now).await;
        if let Some(tag) = look {
            let last = self.looked().at;
            if looks(tag == registry.generation(), pending, last, now) {
                self.look(&mut registry, device, now).await;
            }
        }
        if let Some((name, change)) = begin {
            self.begun().insert(name.to_owned(), Begun { by: device, change, since: now });
        }
        Ok(Grant { device, generation: registry.generation(), pending })
    }

    async fn manifests_changed(&self, by: DeviceId, name: &str, written: Option<&str>, _now: i64) -> Option<Gen> {
        let mut registry = self.registry.lock().await;
        let begun = self.begun().remove(name);
        self.learn(name, begun.map(|b| b.change), written);
        Some(self.finish(&mut registry, by, written.is_some()))
    }

    async fn call(&self, call: &Call, signed: &Signed, bytes: &[u8], now: i64) -> Result<(u16, Vec<u8>), Refused> {
        let mut registry = self.registry.lock().await;
        let r = &mut *registry;
        self.finish_stale(r, now).await;
        match call {
            Call::Join => {
                let join: api::Join = body(bytes)?;
                let joined = r.join(&self.bucket, &self.bell, signed, &join, now).await?;
                json(if joined.state == api::JoinState::Active { 200 } else { 202 }, &joined)
            }
            Call::JoinStatus(id) => json(200, &r.join_status(signed, id, now)?),
            _ => {
                let by = r.auth(&self.bucket, signed, Op::Any, Fresh::Strict, now).await?;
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

    /// `POST /auth`: `write_once`, the length of a write-once write (`Fresh::WriteOnce`; none:
    /// strict); `begin`, the change under `m/` the request makes; `look`, the generation a
    /// listing's first page under `m/` sent as its `ETag` (`Control::auth`).
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Auth {
        pub signed: SignedWire,
        pub op: OpWire,
        #[serde(default)]
        pub write_once: Option<u64>,
        #[serde(default)]
        pub begin: Option<Begin>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub look: Option<String>,
        pub now: i64,
    }

    impl Auth {
        pub fn fresh(&self) -> Fresh {
            match self.write_once {
                Some(len) => Fresh::WriteOnce { len },
                None => Fresh::Strict,
            }
        }
    }

    /// `/auth`'s answer.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Granted {
        pub device: String,
        pub generation: String,
        pub pending: bool,
    }

    /// A change under `m/` begun by `/auth`.
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Begin {
        pub name: String,
        pub change: Change,
    }

    /// `POST /manifests`: answered with an `Answer` whose body is the generation after, as a
    /// JSON string. `written`: the ETag of the manifest the bucket took (none for a removal, or
    /// a write it didn't take).
    #[derive(Serialize, Deserialize, Clone, Debug)]
    pub struct Changed {
        pub by: String,
        pub name: String,
        #[serde(default)]
        pub written: Option<String>,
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
                let begin = auth.begin.as_ref().map(|b| (b.name.as_str(), b.change));
                let look = auth.look.as_deref().and_then(Gen::parse);
                match control.auth(&signed, auth.op.op(), auth.fresh(), begin, look, auth.now).await {
                    Ok(g) => {
                        let granted = Granted { device: g.device.to_string(), generation: g.generation.to_string(), pending: g.pending };
                        Answer { status: 200, body: serde_json::to_string(&granted).expect("JSON"), refused: None }
                    }
                    Err(r) => refused(r),
                }
            }
            "/manifests" => {
                let changed: Changed = serde_json::from_slice(bytes).map_err(parse_err)?;
                let by = DeviceId::parse(&changed.by).ok_or("a malformed device")?;
                let generation = control.manifests_changed(by, &changed.name, changed.written.as_deref(), changed.now).await;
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
