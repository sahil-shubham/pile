//! The devices a pile has, its invites, and what's been seen of each request
//! (`docs/research/sync-server.md` §4.1–4.5). Everything it knows is in write-once notes under
//! `s/` in the bucket, so a server that starts again (or a Worker deployed again) finds it all
//! there, and nothing is ever changed in place:
//!
//! | Note | Says |
//! |---|---|
//! | `s/i/<id>.json` | an invite: its verifier, flags, expiry, who made it, the new device's sealed name |
//! | `s/i/<id>.claim.json` | the device that joined with it (its key, its one-time key, its proof for the inviting device) |
//! | `s/i/<id>.confirm.json` | the inviting device confirmed, with the sealed encryption key |
//! | `s/i/<id>.miss.<n>.json` | the `n`th wrong proof (`invite::MISSES` end it) |
//! | `s/r/<device>.json` | the device was removed: when, by which |
//! | `s/b/<device>.json` | the manifest prefix (`m/<32 hex>/`) the device publishes under, bound at its first manifest |
//!
//! A device is a claim on a setup invite, or a confirmed claim on another; removed once a
//! removal note names it. Because two writes of one note can't both land, two devices racing
//! for one invite get one winner, and a request sent again finds what it did already there.

use std::collections::BTreeMap;
use std::io;

use pile_protocol::api::{self, Claim, Code, Event, Gen, InviteState, JoinState};
use pile_protocol::device::{DeviceId, DevicePublic};
use pile_protocol::invite::{self, HAS_KEY, SETUP};
use pile_protocol::replay::{self, Entry, Refused as ReplayRefused, Replay};
use pile_protocol::request::Signed;
use pile_protocol::{b64, hex, unb64, unb64_exact};
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use vstd::prelude::*;

use crate::{Bell, Bucket, get_note, list_all, put_note};

/// How fresh a device's request must be (`docs/research/server-cpu.md` §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fresh {
    /// Within `replay::SKEW` of now, its nonce never taken: the nonce is kept (and, on
    /// Cloudflare, stored before the answer).
    Strict,
    /// A write of `len` bytes to a name written once and never removed
    /// (`gateway::write_once_window`): as old as its upload may take
    /// (`replay::write_once_fresh`), no nonce kept, no floor. Sent again, the name is taken.
    WriteOnce { len: u64 },
}

/// Why a request was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub code: Code,
    pub message: String,
}

impl Refused {
    pub fn new(code: Code, message: impl Into<String>) -> Refused {
        Refused {
            code,
            message: message.into(),
        }
    }

    fn bucket(e: io::Error) -> Refused {
        Refused::new(Code::Unavailable, format!("the bucket didn't answer: {e}"))
    }
}

verus! {

/// What a device asks to do, as far as the registry is concerned.
#[derive(Clone, Copy, Debug)]
pub enum Op<'a> {
    /// Anything but the two below: the gateway's name rules decide the rest.
    Any,
    /// Write a manifest under `prefix`: its own, or the first it writes, which becomes its own.
    WriteManifest(&'a str),
    /// Remove a manifest under `prefix`: only its own.
    RemoveManifest(&'a str),
}

/// What the registry makes of a device's bound prefix for an `Op`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix<'a> {
    Allowed,
    /// The manifests are another device's.
    NotTheirs,
    /// The device has no prefix yet: this one becomes its own, if no other device has it.
    Bind(&'a str),
}

/// P1 (specs/README.md, Verus): a device writes or removes manifests only under its own bound
/// prefix, and binds one only when it has none.
pub open spec fn prefix_post(bound: Option<&str>, op: Op, p: Prefix) -> bool {
    match op {
        Op::Any => p is Allowed,
        Op::RemoveManifest(prefix) => (p is Allowed <==> (bound matches Some(b) && b@ == prefix@)) && !(p is Bind),
        Op::WriteManifest(prefix) => {
            &&& p is Allowed <==> (bound matches Some(b) && b@ == prefix@)
            &&& p is Bind <==> bound is None
            &&& p matches Prefix::Bind(q) ==> q@ == prefix@
        },
    }
}

/// The registry's check of `op` against the prefix the device is bound to.
pub fn prefix_check<'a>(bound: Option<&str>, op: Op<'a>) -> (p: Prefix<'a>)
    ensures
        prefix_post(bound, op, p),
{
    match op {
        Op::Any => Prefix::Allowed,
        Op::RemoveManifest(prefix) => match bound {
            // Injected bug (`--cfg verus_bug_registry_any_bound`): any bound prefix will do.
            #[cfg(verus_bug_registry_any_bound)]
            Some(_) => Prefix::Allowed,
            #[cfg(not(verus_bug_registry_any_bound))]
            Some(b) if b == prefix => Prefix::Allowed,
            _ => Prefix::NotTheirs,
        },
        Op::WriteManifest(prefix) => match bound {
            Some(b) if b == prefix => Prefix::Allowed,
            Some(_) => Prefix::NotTheirs,
            None => Prefix::Bind(prefix),
        },
    }
}

/// What a device's first manifest write under a prefix does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// The prefix becomes the device's own.
    Take,
    /// Another device that's still active publishes under it.
    Held,
}

/// P2: a device binds a prefix exactly when no other active device holds it: a removed
/// device's binding never stands in the way (it can't write any more), an active one's always
/// does (never two active devices under one prefix).
pub open spec fn bind_post(held_by_active: bool, held_by_removed: bool, b: Binding) -> bool {
    b is Take <==> !held_by_active
}

/// Whether a device may take the prefix it first writes under.
pub fn bind_decision(held_by_active: bool, held_by_removed: bool) -> (b: Binding)
    ensures
        bind_post(held_by_active, held_by_removed, b),
{
    // Injected bug (`--cfg verus_bug_removed_keeps_prefix`): a removed device keeps its prefix,
    // so its writer can never publish again from a new device.
    #[cfg(verus_bug_removed_keeps_prefix)]
    let held_by_active = held_by_active || held_by_removed;
    // Built: whether a removed device held it doesn't matter.
    #[cfg(not(verus_bug_removed_keeps_prefix))]
    let _ = held_by_removed;
    if held_by_active { Binding::Held } else { Binding::Take }
}

/// No two active devices are bound to one prefix (devices by index: each one's bound prefix,
/// and whether it's active).
pub open spec fn unique_spec(bound: Seq<Option<Seq<u8>>>, active: Seq<bool>) -> bool {
    forall|j: int, k: int|
        0 <= j < bound.len() && 0 <= k < bound.len() && j != k && active[j] && active[k] && bound[j] is Some
            ==> bound[j] != bound[k]
}

/// N7: a device binding `q` as `bind_decision` lets it (no other active device holds `q`)
/// keeps the prefixes of active devices unique; so does a removal.
pub proof fn binding_keeps_prefixes_unique(bound: Seq<Option<Seq<u8>>>, active: Seq<bool>, i: int, q: Seq<u8>)
    requires
        bound.len() == active.len(),
        0 <= i < bound.len(),
        bound[i] is None,
        unique_spec(bound, active),
        forall|j: int| 0 <= j < bound.len() && j != i && active[j] ==> bound[j] != Some(q),
    ensures
        unique_spec(bound.update(i, Some(q)), active),
        forall|r: int| 0 <= r < active.len() ==> unique_spec(bound, active.update(r, false)),
{
}

} // verus!

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct InviteNote {
    verifier: String,
    flags: u8,
    expires: i64,
    /// The device that made it; none for a setup invite.
    by: Option<String>,
    name: String,
    at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct ClaimNote {
    key: String,
    hpke: String,
    confirm: String,
    at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct ConfirmNote {
    sealed: Option<String>,
    by: String,
    at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct MissNote {
    at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct RemovalNote {
    by: String,
    at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct BindingNote {
    prefix: String,
    at: i64,
}

struct InviteRecord {
    note: InviteNote,
    claim: Option<ClaimNote>,
    confirm: Option<ConfirmNote>,
    misses: u32,
}

struct DeviceRecord {
    key: DevicePublic,
    added: i64,
    by: Option<String>,
    name: String,
    removed: Option<RemovalNote>,
    prefix: Option<String>,
}

/// An invite made at setup, with no device to make it: the setup code's (`invite::SETUP`).
#[derive(Clone, Debug)]
pub struct Setup {
    pub id: [u8; 16],
    pub verifier: [u8; 32],
    pub expires: i64,
}

impl Setup {
    /// As a Worker's `PILE_SETUP` binding carries it: `<id hex>.<verifier b64>.<expires>`.
    pub fn parse(text: &str) -> Option<Setup> {
        let mut parts = text.trim().split('.');
        let setup = Setup {
            id: pile_protocol::unhex::<16>(parts.next()?)?,
            verifier: unb64_exact::<32>(parts.next()?)?,
            expires: parts.next()?.parse().ok()?,
        };
        parts.next().is_none().then_some(setup)
    }

    pub fn to_text(&self) -> String {
        format!("{}.{}.{}", hex(&self.id), b64(&self.verifier), self.expires)
    }
}

pub struct Registry {
    /// Every note, as read or written: a snapshot of the registry is these.
    notes: BTreeMap<String, Vec<u8>>,
    invites: BTreeMap<[u8; 16], InviteRecord>,
    devices: BTreeMap<DeviceId, DeviceRecord>,
    replay: Replay,
    /// Nonces kept since the last `unstored`: what a Durable Object must store before it
    /// answers. Kept only where they're stored (once `resume_replay` was called): natively,
    /// nothing is.
    unstored: Option<Vec<Entry>>,
    generation: Gen,
}

fn note_json<T: Serialize>(note: &T) -> Vec<u8> {
    serde_json::to_vec(note).expect("a note serializes")
}

fn parse<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    serde_json::from_slice(bytes).ok()
}

fn invite_name(id: &[u8; 16], what: &str) -> String {
    format!("s/i/{}{what}.json", hex(id))
}

impl Registry {
    /// The registry these notes say, for a server that started at `now`; `epoch` names this
    /// run in manifest generations. Notes that don't parse are skipped (they're the server's
    /// own, so that's damage, said in the answer).
    pub fn from_notes(notes: impl IntoIterator<Item = (String, Vec<u8>)>, now: i64, epoch: u64) -> (Registry, Vec<String>) {
        let mut registry = Registry {
            notes: notes.into_iter().collect(),
            invites: BTreeMap::new(),
            devices: BTreeMap::new(),
            replay: Replay::starting(now),
            unstored: None,
            generation: Gen { epoch, count: 0 },
        };
        let problems = registry.rebuild();
        (registry, problems)
    }

    /// The registry the bucket's `s/` holds.
    pub async fn load<B: Bucket>(bucket: &B, now: i64, epoch: u64) -> io::Result<(Registry, Vec<String>)> {
        let mut notes = Vec::new();
        for name in list_all(bucket, "s/").await? {
            if let Some(bytes) = get_note(bucket, &name).await? {
                notes.push((name, bytes));
            }
        }
        Ok(Registry::from_notes(notes, now, epoch))
    }

    /// Its notes: what a Durable Object keeps, to wake without listing the bucket.
    pub fn notes(&self) -> impl Iterator<Item = (&String, &Vec<u8>)> {
        self.notes.iter()
    }

    fn rebuild(&mut self) -> Vec<String> {
        let mut problems = Vec::new();
        self.invites.clear();
        self.devices.clear();
        let mut claims = Vec::new();
        let mut confirms = Vec::new();
        let mut misses = Vec::new();
        let mut removals = Vec::new();
        let mut bindings = Vec::new();
        for (name, bytes) in &self.notes {
            let Some(rest) = name.strip_prefix("s/") else { continue };
            let bad = || format!("the server's note {name} doesn't read");
            if let Some(file) = rest.strip_prefix("i/") {
                let (id, what) = file.split_once('.').unwrap_or((file, ""));
                let Some(id) = pile_protocol::unhex::<16>(id) else {
                    problems.push(bad());
                    continue;
                };
                let ok = match what {
                    "json" => parse::<InviteNote>(bytes).map(|note| {
                        self.invites.insert(id, InviteRecord { note, claim: None, confirm: None, misses: 0 });
                    }),
                    "claim.json" => parse::<ClaimNote>(bytes).map(|c| claims.push((id, c))),
                    "confirm.json" => parse::<ConfirmNote>(bytes).map(|c| confirms.push((id, c))),
                    other if other.starts_with("miss.") => parse::<MissNote>(bytes).map(|_| misses.push(id)),
                    _ => None,
                };
                if ok.is_none() {
                    problems.push(bad());
                }
            } else if let Some(file) = rest.strip_prefix("r/") {
                match (DeviceId::parse(file.trim_end_matches(".json")), parse::<RemovalNote>(bytes)) {
                    (Some(id), Some(note)) => removals.push((id, note)),
                    _ => problems.push(bad()),
                }
            } else if let Some(file) = rest.strip_prefix("b/") {
                match (DeviceId::parse(file.trim_end_matches(".json")), parse::<BindingNote>(bytes)) {
                    (Some(id), Some(note)) => bindings.push((id, note)),
                    _ => problems.push(bad()),
                }
            }
        }
        for (id, claim) in claims {
            if let Some(invite) = self.invites.get_mut(&id) {
                invite.claim = Some(claim);
            }
        }
        for (id, confirm) in confirms {
            if let Some(invite) = self.invites.get_mut(&id) {
                invite.confirm = Some(confirm);
            }
        }
        for id in misses {
            if let Some(invite) = self.invites.get_mut(&id) {
                invite.misses += 1;
            }
        }
        for invite in self.invites.values() {
            let Some(claim) = &invite.claim else { continue };
            let Some(key) = DevicePublic::from_b64(&claim.key) else { continue };
            let (added, by) = if invite.note.flags & SETUP != 0 {
                (claim.at, None)
            } else if let Some(confirm) = &invite.confirm {
                (confirm.at, Some(confirm.by.clone()))
            } else {
                continue;
            };
            self.devices.entry(key.id()).or_insert(DeviceRecord {
                key,
                added,
                by,
                name: invite.note.name.clone(),
                removed: None,
                prefix: None,
            });
        }
        for (id, note) in removals {
            if let Some(device) = self.devices.get_mut(&id) {
                device.removed = Some(note);
            }
        }
        for (id, note) in bindings {
            if let Some(device) = self.devices.get_mut(&id) {
                device.prefix = Some(note.prefix);
            }
        }
        problems
    }

    /// Writes a note once and takes it in. One that's there already is read back and taken in
    /// as it is (another run of this server wrote it, or this one did and lost the answer):
    /// `Ok(false)`, for the caller to look at what's there now.
    async fn write<B: Bucket>(&mut self, bucket: &B, name: String, bytes: Vec<u8>) -> Result<bool, Refused> {
        let wrote = put_note(bucket, &name, bytes.clone()).await.map_err(Refused::bucket)?;
        let there = if wrote {
            bytes
        } else {
            get_note(bucket, &name)
                .await
                .map_err(Refused::bucket)?
                .ok_or_else(|| Refused::new(Code::Unavailable, format!("{name} is taken but can't be read")))?
        };
        self.notes.insert(name, there);
        self.rebuild();
        Ok(wrote)
    }

    pub fn generation(&self) -> Gen {
        self.generation
    }

    /// A write or removal under `m/`: the generation after it.
    pub fn manifests_changed(&mut self) -> Gen {
        self.generation = self.generation.next();
        self.generation
    }

    fn take(&mut self, signed: &Signed, now: i64) -> Result<(), Refused> {
        self.replay.take(signed.device(), signed.time, signed.nonce, now).map_err(|e| match e {
            ReplayRefused::Stale => Refused::new(Code::Stale, format!("signed at {}, the server's time is {now}", signed.time)),
            ReplayRefused::Replayed => Refused::new(Code::Replayed, "this request was sent before"),
        })?;
        if let Some(unstored) = &mut self.unstored {
            unstored.push((signed.device(), signed.nonce, signed.time));
        }
        Ok(())
    }

    /// The nonces taken since this was last asked: each must be stored (with `replay_floor`)
    /// before its request is answered, for a later instance to `resume_replay` with.
    pub fn unstored(&mut self) -> Vec<Entry> {
        self.unstored.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Nothing signed before this is taken; stored beside the nonces.
    pub fn replay_floor(&self) -> i64 {
        self.replay.floor_now()
    }

    /// What instances before this one stored: their floor and every nonce they took at or after
    /// it (`replay::stored_spec`; a first instance: the floor of its start and none). This one
    /// then refuses all of them, needs no floor of its own start, and from now on keeps the
    /// nonces it takes for `unstored`.
    pub fn resume_replay(&mut self, floor: i64, entries: &[Entry]) {
        self.replay = Replay::resume(floor, entries, Ghost::assume_new());
        self.unstored.get_or_insert_with(Vec::new);
    }

    fn active(&self, id: DeviceId) -> Result<&DeviceRecord, Refused> {
        match self.devices.get(&id) {
            Some(DeviceRecord { removed: Some(removal), .. }) => Err(Refused::new(
                Code::Removed,
                format!("this device was removed at {} by {}", removal.at, removal.by),
            )),
            Some(device) => Ok(device),
            None => Err(Refused::new(Code::UnknownDevice, "this device isn't one of this pile's")),
        }
    }

    /// A signed request from a device of the pile's, for `op`: the device, or why not. The device
    /// must be active whatever the freshness, so a removal is in force at once.
    pub async fn auth<B: Bucket>(&mut self, bucket: &B, signed: &Signed, op: Op<'_>, fresh: Fresh, now: i64) -> Result<DeviceId, Refused> {
        let id = signed.device();
        let device = self.active(id)?;
        let bound = device.prefix.clone();
        match fresh {
            Fresh::Strict => self.take(signed, now)?,
            Fresh::WriteOnce { len } => {
                if !replay::write_once_fresh(signed.time, len, now) {
                    return Err(Refused::new(
                        Code::Stale,
                        format!("signed at {}, the server's time is {now} (a write of {len} bytes)", signed.time),
                    ));
                }
            }
        }
        match prefix_check(bound.as_deref(), op) {
            Prefix::Allowed => {}
            Prefix::NotTheirs => return Err(Refused::new(Code::Forbidden, "these manifests aren't this device's")),
            Prefix::Bind(prefix) => {
                let holders = self.devices.iter().filter(|(other, d)| **other != id && d.prefix.as_deref() == Some(prefix));
                let (active, removed): (Vec<_>, Vec<_>) = holders.partition(|(_, d)| d.removed.is_none());
                if bind_decision(!active.is_empty(), !removed.is_empty()) == Binding::Held {
                    let holder = active.first().map_or_else(String::new, |(other, _)| other.to_string());
                    return Err(Refused::new(
                        Code::PrefixHeld,
                        format!(
                            "device {holder} publishes for this device's writer (the same writer joined again): remove it, if \
                             it's this device's old self, to publish from here"
                        ),
                    ));
                }
                let note = note_json(&BindingNote { prefix: prefix.to_owned(), at: now });
                self.write(bucket, format!("s/b/{id}.json"), note).await?;
                if self.devices.get(&id).and_then(|d| d.prefix.as_deref()) != Some(prefix) {
                    return Err(Refused::new(Code::Forbidden, "these manifests aren't this device's"));
                }
            }
        }
        Ok(id)
    }

    /// A setup invite: written if it isn't there yet.
    pub async fn add_setup<B: Bucket>(&mut self, bucket: &B, setup: &Setup, now: i64) -> Result<(), Refused> {
        if self.invites.contains_key(&setup.id) {
            return Ok(());
        }
        let note = InviteNote {
            verifier: b64(&setup.verifier),
            flags: SETUP,
            expires: setup.expires,
            by: None,
            name: String::new(),
            at: now,
        };
        self.write(bucket, invite_name(&setup.id, ""), note_json(&note)).await.map(drop)
    }

    /// Whether any device is active.
    pub fn has_devices(&self) -> bool {
        self.devices.values().any(|d| d.removed.is_none())
    }

    /// Whether `device` is on the list and not removed.
    pub fn is_active(&self, device: DeviceId) -> bool {
        self.active(device).is_ok()
    }

    /// `POST /v1/invites`.
    pub async fn create_invite<B: Bucket>(&mut self, bucket: &B, by: DeviceId, new: &api::NewInvite, now: i64) -> Result<(), Refused> {
        let bad = |what: &str| Refused::new(Code::BadRequest, format!("an invite's {what} isn't right"));
        let id = unb64_exact::<16>(&new.id).ok_or_else(|| bad("id"))?;
        unb64_exact::<32>(&new.verifier).ok_or_else(|| bad("verifier"))?;
        if new.flags & !HAS_KEY != 0 {
            return Err(bad("kind"));
        }
        if new.expires <= now || new.expires > now + invite::LIFETIME + pile_protocol::replay::SKEW {
            return Err(bad("expiry"));
        }
        if unb64(&new.name).is_none_or(|n| n.len() > 1024) {
            return Err(bad("name"));
        }
        let note = InviteNote {
            verifier: new.verifier.clone(),
            flags: new.flags,
            expires: new.expires,
            by: Some(by.to_string()),
            name: new.name.clone(),
            at: now,
        };
        if let Some(there) = self.invites.get(&id) {
            // Sent again: what it made is there.
            let same = InviteNote { at: there.note.at, ..note.clone() } == there.note;
            return if same { Ok(()) } else { Err(Refused::new(Code::Used, "an invite with this id exists")) };
        }
        self.write(bucket, invite_name(&id, ""), note_json(&note)).await?;
        Ok(())
    }

    fn invite_of(&self, id: &str) -> Result<([u8; 16], &InviteRecord), Refused> {
        let not_found = || Refused::new(Code::NotFound, "no such invite");
        let id = unb64_exact::<16>(id).ok_or_else(not_found)?;
        self.invites.get(&id).map(|i| (id, i)).ok_or_else(not_found)
    }

    /// `POST /v1/join`: signed by the joining device's own new key. The nonce is taken only
    /// once the invite is one the server has: a key nobody knows, joining with a made-up
    /// invite, leaves nothing behind.
    pub async fn join<B: Bucket, L: Bell>(&mut self, bucket: &B, bell: &L, signed: &Signed, join: &api::Join, now: i64) -> Result<api::Joined, Refused> {
        self.invite_of(&join.invite)?;
        self.take(signed, now)?;
        let key = signed.key;
        let device = key.id();
        let (id, invite) = self.invite_of(&join.invite)?;
        let bad = |what: &str| Refused::new(Code::BadRequest, format!("a join's {what} isn't right"));
        let hpke = unb64_exact::<32>(&join.hpke).ok_or_else(|| bad("one-time key"))?;
        let proof = unb64_exact::<32>(&join.proof).ok_or_else(|| bad("proof"))?;
        unb64_exact::<32>(&join.confirm).ok_or_else(|| bad("confirmation"))?;
        let setup = invite.note.flags & SETUP != 0;
        let state = |setup| if setup { JoinState::Active } else { JoinState::Pending };
        if let Some(claim) = &invite.claim {
            if claim.key == key.to_b64() && claim.hpke == join.hpke {
                return Ok(api::Joined { device: device.to_string(), state: state(setup || invite.confirm.is_some()) });
            }
            return Err(Refused::new(Code::Used, "this invite was used by another device"));
        }
        if invite.misses >= invite::MISSES {
            return Err(Refused::new(Code::Dead, "this invite took too many wrong tries"));
        }
        if now > invite.note.expires {
            return Err(Refused::new(Code::Expired, "this invite has expired: make another"));
        }
        if self.devices.contains_key(&device) {
            return Err(Refused::new(Code::Forbidden, "this key is a device's already: join with a new one"));
        }
        let verifier = unb64_exact::<32>(&invite.note.verifier).expect("written well formed");
        if !invite::joins(&verifier, &id, &key, &hpke, &proof) {
            let n = invite.misses + 1;
            self.write(bucket, invite_name(&id, &format!(".miss.{n}")), note_json(&MissNote { at: now })).await?;
            let dead = self.invites.get(&id).is_some_and(|i| i.misses >= invite::MISSES);
            return Err(if dead {
                Refused::new(Code::Dead, "this invite took too many wrong tries")
            } else {
                Refused::new(Code::WrongProof, "that isn't this invite's proof")
            });
        }
        let claim = ClaimNote { key: key.to_b64(), hpke: join.hpke.clone(), confirm: join.confirm.clone(), at: now };
        self.write(bucket, invite_name(&id, ".claim"), note_json(&claim)).await?;
        let won = self.invites.get(&id).and_then(|i| i.claim.as_ref()) == Some(&claim);
        if !won {
            return Err(Refused::new(Code::Used, "this invite was used by another device"));
        }
        bell.ring(
            &if setup { Event::Added { device: device.to_string() } } else { Event::Joining { invite: b64(&id) } },
            None,
        );
        Ok(api::Joined { device: device.to_string(), state: state(setup) })
    }

    /// `GET /v1/join/<id>`: signed by the joining device's key.
    pub fn join_status(&mut self, signed: &Signed, id: &str, now: i64) -> Result<api::JoinStatus, Refused> {
        self.take(signed, now)?;
        let (_, invite) = self.invite_of(id)?;
        let Some(claim) = invite.claim.as_ref().filter(|c| c.key == signed.key.to_b64()) else {
            return Err(Refused::new(Code::Forbidden, "this device didn't join with this invite"));
        };
        if let Some(removal) = self.devices.get(&signed.device()).and_then(|d| d.removed.as_ref()) {
            return Err(Refused::new(Code::Removed, format!("this device was removed at {} by {}", removal.at, removal.by)));
        }
        if invite.note.flags & SETUP != 0 {
            return Ok(api::JoinStatus { state: JoinState::Active, sealed: None });
        }
        match &invite.confirm {
            Some(confirm) => Ok(api::JoinStatus { state: JoinState::Active, sealed: confirm.sealed.clone() }),
            None if now > claim.at + invite::LIFETIME => Err(Refused::new(Code::Expired, "the inviting device didn't confirm in time")),
            None => Ok(api::JoinStatus { state: JoinState::Pending, sealed: None }),
        }
    }

    /// `GET /v1/invites/<id>`: for the device that made it.
    pub fn invite_status(&self, by: DeviceId, id: &str, now: i64) -> Result<api::InviteStatus, Refused> {
        let (_, invite) = self.invite_of(id)?;
        if invite.note.by.as_deref() != Some(&by.to_string()) {
            return Err(Refused::new(Code::Forbidden, "this invite isn't this device's"));
        }
        let claim = invite.claim.as_ref().map(|c| Claim {
            device: DevicePublic::from_b64(&c.key).map(|k| k.id().to_string()).unwrap_or_default(),
            key: c.key.clone(),
            hpke: c.hpke.clone(),
            confirm: c.confirm.clone(),
            at: c.at,
        });
        let state = if invite.confirm.is_some() {
            InviteState::Confirmed
        } else if invite.claim.is_some() {
            InviteState::Claimed
        } else if invite.misses >= invite::MISSES {
            InviteState::Dead
        } else if now > invite.note.expires {
            InviteState::Expired
        } else {
            InviteState::Open
        };
        Ok(api::InviteStatus { state, claim })
    }

    /// `POST /v1/invites/<id>/confirm`: the device that made it hands over the sealed key, and
    /// the device that claimed it becomes one of the pile's.
    pub async fn confirm<B: Bucket, L: Bell>(&mut self, bucket: &B, bell: &L, by: DeviceId, id: &str, confirm: &api::Confirm, now: i64) -> Result<(), Refused> {
        let (raw, invite) = self.invite_of(id)?;
        if invite.note.by.as_deref() != Some(&by.to_string()) {
            return Err(Refused::new(Code::Forbidden, "this invite isn't this device's"));
        }
        let Some(claim) = invite.claim.clone() else {
            return Err(Refused::new(Code::Pending, "nobody has joined with this invite yet"));
        };
        let has_key = invite.note.flags & HAS_KEY != 0;
        let sealed_ok = match &confirm.sealed {
            None => has_key,
            Some(s) => !has_key && unb64(s).is_some_and(|b| b.len() == pile_protocol::handover::SEALED_LEN),
        };
        if !sealed_ok {
            return Err(Refused::new(Code::BadRequest, "the sealed key isn't right for this invite"));
        }
        let note = ConfirmNote { sealed: confirm.sealed.clone(), by: by.to_string(), at: now };
        if let Some(there) = &invite.confirm {
            return if (ConfirmNote { at: there.at, ..note }) == *there { Ok(()) } else { Err(Refused::new(Code::Used, "confirmed already")) };
        }
        if now > claim.at + invite::LIFETIME {
            return Err(Refused::new(Code::Expired, "confirmed too long after the device joined: invite it again"));
        }
        self.write(bucket, invite_name(&raw, ".confirm"), note_json(&note)).await?;
        if let Some(key) = DevicePublic::from_b64(&claim.key) {
            bell.ring(&Event::Added { device: key.id().to_string() }, None);
        }
        Ok(())
    }

    /// `GET /v1/devices`.
    pub fn devices(&self) -> api::Devices {
        api::Devices {
            devices: self
                .devices
                .iter()
                .map(|(id, d)| api::Device {
                    id: id.to_string(),
                    key: d.key.to_b64(),
                    added: d.added,
                    by: d.by.clone(),
                    name: d.name.clone(),
                    removed: d.removed.as_ref().map(|r| api::Removal { at: r.at, by: r.by.clone() }),
                    prefix: d.prefix.clone(),
                })
                .collect(),
        }
    }

    /// `POST /v1/devices/<id>/remove`: any device may remove any (itself too); every device is
    /// told, and the removed one is hung up on.
    pub async fn remove<B: Bucket, L: Bell>(&mut self, bucket: &B, bell: &L, by: DeviceId, target: &str, now: i64) -> Result<api::Devices, Refused> {
        let Some(target) = DeviceId::parse(target).filter(|t| self.devices.contains_key(t)) else {
            return Err(Refused::new(Code::NotFound, "no such device"));
        };
        if self.devices[&target].removed.is_none() {
            let note = RemovalNote { by: by.to_string(), at: now };
            self.write(bucket, format!("s/r/{target}.json"), note_json(&note)).await?;
            let by = self.devices[&target].removed.as_ref().map_or_else(|| by.to_string(), |r| r.by.clone());
            bell.ring(&Event::Removed { device: target.to_string(), by }, None);
            bell.hang_up(target);
        }
        Ok(self.devices())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Memory;
    use crate::Silent;

    #[test]
    fn a_setup_binding_reads_back() {
        let setup = Setup { id: [1; 16], verifier: [2; 32], expires: 99 };
        let back = Setup::parse(&setup.to_text()).unwrap();
        assert_eq!((back.id, back.verifier, back.expires), (setup.id, setup.verifier, 99));
        assert!(Setup::parse("x.y.z").is_none());
        assert!(Setup::parse(&format!("{}.1", setup.to_text())).is_none());
    }

    #[test]
    fn what_the_notes_say_comes_back_when_the_server_starts_again() {
        futures::executor::block_on(async {
            let bucket = Memory::new();
            let (mut r, _) = Registry::load(&bucket, 1000, 1).await.unwrap();
            let setup = Setup { id: [1; 16], verifier: invite::Invite { flags: SETUP, id: [1; 16], secret: [2; 16], server: "https://x".into() }.verifier(), expires: 2000 };
            r.add_setup(&bucket, &setup, 1000).await.unwrap();
            assert!(!r.has_devices());
            let inv = invite::Invite { flags: SETUP, id: [1; 16], secret: [2; 16], server: "https://x".into() };
            let key = pile_protocol::device::DeviceKey::from_seed(&[3; 32]);
            let hpke = [4u8; 32];
            let join = api::Join {
                invite: b64(&inv.id),
                hpke: b64(&hpke),
                proof: b64(&inv.join_proof(&key.public(), &hpke)),
                confirm: b64(&inv.confirm_proof(&key.public(), &hpke)),
            };
            let signed = Signed { key: key.public(), time: 1000, nonce: [5; 16], content_sha256: [0; 32] };
            let joined = r.join(&bucket, &Silent, &signed, &join, 1000).await.unwrap();
            assert_eq!(joined.state, JoinState::Active);
            assert!(r.has_devices());

            let (again, problems) = Registry::load(&bucket, 1500, 2).await.unwrap();
            assert!(problems.is_empty(), "{problems:?}");
            assert_eq!(again.devices(), r.devices());
            // From its notes alone, as a Durable Object wakes.
            let (snap, _) = Registry::from_notes(r.notes().map(|(n, b)| (n.clone(), b.clone())), 1500, 3);
            assert_eq!(snap.devices(), r.devices());
            assert_eq!(snap.generation().epoch, 3);
        });
    }
}
