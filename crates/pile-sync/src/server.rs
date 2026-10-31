//! Syncing through pile's own server (`docs/research/sync-server.md` §4): `ServerStore` is a
//! `Store` like the folder and S3 ones, so sync runs on it unchanged, but holds no bucket key:
//! it signs every request with this device's own key (`pile_protocol::request`), and the
//! server, which knows the pile's devices, stands in front of the bucket.
//!
//! What it does to cost little on a free plan (§ "Request budget" in that file):
//!
//! - **Manifests are listed once and kept**: a listing under `m/` is asked for with the
//!   `ETag` of the last, and the server answers 304 with no bucket operation when no device
//!   wrote or removed a manifest since. This device's own writes and removals answer the
//!   generation after them, and when that's the very next one, the kept listing takes the
//!   change itself instead of listing again. So the two listings each sync makes (its own
//!   manifests, then everyone's) are a request each with nothing new, and no bucket operation.
//! - **Writes are one request**: `If-None-Match: *`, never a read first.
//! - **The doorbell** (`Doorbell`): while it's open, another device's publishing arrives in
//!   about a second, and polling can slow to a safety net (`POLL_WITH_BELL`).
//!
//! The server's clock is the one signed with: every answer says it (`api::TIME`), and a
//! request refused as stale is sent once more at the server's time.

use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use pile_protocol::api::{self, Code, Event, Gen, JoinState};
use pile_protocol::device::{DeviceId, DeviceKey, DevicePublic};
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{b64, handover, request, sha256, unb64, unb64_exact};
use serde::Deserialize;

use crate::crypto::Keys;
use crate::store::Store;

/// How often to look for news while the doorbell is open: a safety net for a ring missed.
pub const POLL_WITH_BELL: Duration = Duration::from_secs(5 * 60);
/// How often without it: as today.
pub const POLL_WITHOUT_BELL: Duration = Duration::from_secs(30);
/// How long a sealed device name is: the logical name it's sealed under.
const NAME_SEALED_AS: &str = "server/device-name";

struct Inner {
    base: String,
    key: DeviceKey,
    http: ureq::Agent,
    /// The server's clock less this machine's, in seconds.
    offset: AtomicI64,
    requests: AtomicU64,
    /// The last listing under `m/`, whole, at its generation.
    manifests: Mutex<Option<(Gen, BTreeMap<String, String>)>>,
}

/// The server's store: a `Store` through pile's own server.
#[derive(Clone)]
pub struct ServerStore {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ServerStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerStore").field("server", &self.inner.base).field("device", &self.inner.key.id()).finish()
    }
}

/// A listing whole: the manifests' generation it was taken at (for `m/`), and the names, each
/// with its ETag and size.
type Listing = (Option<Gen>, Vec<api::Listed>);

/// An answer, read whole.
struct Reply {
    status: u16,
    body: Vec<u8>,
    etag: Option<String>,
    manifests: Option<Gen>,
}

fn http_agent() -> ureq::Agent {
    crate::store::agent_without_redirects()
}

fn local_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What a refusal says, as an error a person can read; a removed device's says so plainly.
fn refused(status: u16, body: &[u8], what: &str) -> io::Error {
    match serde_json::from_slice::<api::Refusal>(body) {
        Ok(r) => {
            let kind = match Code::parse(&r.code) {
                Some(Code::Removed) | Some(Code::UnknownDevice) | Some(Code::Forbidden) => io::ErrorKind::PermissionDenied,
                Some(Code::NotFound) => io::ErrorKind::NotFound,
                _ => io::ErrorKind::Other,
            };
            let said = match Code::parse(&r.code) {
                Some(Code::Removed) => format!("this device was removed from pile's server ({})", r.error),
                _ => r.error,
            };
            io::Error::new(kind, format!("{what}: {said} ({})", r.code))
        }
        Err(_) => io::Error::other(format!("{what}: pile's server answered HTTP {status}")),
    }
}

impl ServerStore {
    /// A device already on the server's list, by its key.
    pub fn new(server: &str, key: DeviceKey) -> io::Result<ServerStore> {
        if !invite::server_ok(server) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("pile's server must be https:// (or http:// on this machine): {server:?}"),
            ));
        }
        Ok(ServerStore {
            inner: Arc::new(Inner {
                base: server.to_owned(),
                key,
                http: http_agent(),
                offset: AtomicI64::new(0),
                requests: AtomicU64::new(0),
                manifests: Mutex::new(None),
            }),
        })
    }

    pub fn server(&self) -> &str {
        &self.inner.base
    }

    pub fn device(&self) -> DeviceId {
        self.inner.key.id()
    }

    /// Every HTTP request this store made, the doorbell's included.
    pub fn requests(&self) -> u64 {
        self.inner.requests.load(Ordering::Relaxed)
    }

    fn now(&self) -> i64 {
        local_now() + self.inner.offset.load(Ordering::Relaxed)
    }

    /// The server's time from an answer: kept when this machine's clock is off by more than a
    /// few seconds.
    fn heard(&self, time: Option<i64>) {
        if let Some(time) = time {
            let offset = time - local_now();
            if (offset - self.inner.offset.load(Ordering::Relaxed)).abs() > 5 {
                self.inner.offset.store(offset, Ordering::Relaxed);
            }
        }
    }

    fn send(&self, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> io::Result<Reply> {
        let reply = self.send_once(method, target, body, extra)?;
        // Refused as stale: the clock it says is now this device's, and the request goes once more.
        if reply.status == 401
            && serde_json::from_slice::<api::Refusal>(&reply.body).is_ok_and(|r| r.code == Code::Stale.as_str())
        {
            return self.send_once(method, target, body, extra);
        }
        Ok(reply)
    }

    fn send_once(&self, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> io::Result<Reply> {
        let nonce: [u8; 16] = pile_protocol::random()?;
        let signed = request::sign(&self.inner.key, method, target, self.now(), &nonce, &sha256(body));
        let url = format!("{}{target}", self.inner.base);
        let http = &self.inner.http;
        let mut builder = match method {
            "GET" => http.get(&url).force_send_body(),
            "DELETE" => http.delete(&url).force_send_body(),
            "PUT" => http.put(&url),
            _ => http.post(&url),
        };
        for (name, value) in &signed {
            builder = builder.header(*name, value);
        }
        for (name, value) in extra {
            builder = builder.header(*name, *value);
        }
        self.inner.requests.fetch_add(1, Ordering::Relaxed);
        let response = if body.is_empty() && matches!(method, "GET" | "DELETE") {
            builder.send_empty()
        } else {
            builder.send(body)
        }
        .map_err(|e| io::Error::other(format!("can't reach pile's server ({e})")))?;
        let status = response.status().as_u16();
        let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let time = header(api::TIME).and_then(|t| t.parse().ok());
        let etag = header("etag").map(|e| e.trim_matches('"').to_owned());
        let manifests = header(api::MANIFESTS).and_then(|g| Gen::parse(&g));
        let body = response
            .into_body()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| io::Error::other(format!("reading pile's server's answer: {e}")))?;
        let reply = Reply { status, body, etag, manifests };
        let refused_time = (status == 401).then(|| serde_json::from_slice::<api::Refusal>(&reply.body).ok().map(|r| r.time)).flatten();
        self.heard(refused_time.or(time));
        Ok(reply)
    }

    fn json<T: for<'a> Deserialize<'a>>(&self, reply: Reply, what: &str) -> io::Result<T> {
        if !(200..300).contains(&reply.status) {
            return Err(refused(reply.status, &reply.body, what));
        }
        serde_json::from_slice(&reply.body).map_err(|e| io::Error::other(format!("{what}: {e}")))
    }

    pub fn hello(&self) -> io::Result<api::Hello> {
        let reply = self.send("GET", "/v1/hello", b"", &[])?;
        self.json(reply, "asking pile's server what it speaks")
    }

    /// The server's devices, removed ones with when and by which.
    pub fn devices(&self) -> io::Result<api::Devices> {
        let reply = self.send("GET", "/v1/devices", b"", &[])?;
        self.json(reply, "listing devices")
    }

    /// Removes `device` (any device may remove any, itself too): from its next request on, the
    /// server refuses it, and every open device is told.
    pub fn remove(&self, device: DeviceId) -> io::Result<api::Devices> {
        let reply = self.send("POST", &format!("/v1/devices/{device}/remove"), b"", &[])?;
        self.json(reply, "removing the device")
    }

    /// The active device other than this one that publishes under `prefix` (this device's
    /// writer's, `crate::manifest_prefix`): an earlier join of the same writer (its connection
    /// forgotten, the app reinstalled with its writer restored). While it's there, the server
    /// refuses this device's manifests (`prefix-held`); `remove` it to publish from here. Never
    /// two active devices under one prefix.
    pub fn holder_of(&self, prefix: &str) -> io::Result<Option<api::Device>> {
        let me = self.device().to_string();
        Ok(self.devices()?.devices.into_iter().find(|d| d.id != me && d.removed.is_none() && d.prefix.as_deref() == Some(prefix)))
    }

    /// The name of a device as people know it, from the server's list: sealed with the pile's
    /// key, so only a device can read it. `None` for the first device, or a name that doesn't open.
    pub fn device_name(keys: &Keys, device: &api::Device) -> Option<String> {
        let sealed = unb64(&device.name)?;
        String::from_utf8(keys.open(NAME_SEALED_AS, &sealed).ok()?).ok()
    }

    /// A one-time invite for a device named `name` (`has_key`: one that has the encryption key
    /// already, which joins with no key handed over). Its code goes in a QR code.
    pub fn invite(&self, has_key: bool, name: &str, keys: &Keys) -> io::Result<Invitation> {
        let flags = if has_key { invite::HAS_KEY } else { 0 };
        let invite = Invite::generate(&self.inner.base, flags)?;
        let new = api::NewInvite {
            id: b64(&invite.id),
            verifier: b64(&invite.verifier()),
            flags,
            expires: self.now() + invite::LIFETIME,
            name: b64(&keys.seal(NAME_SEALED_AS, name.as_bytes())?),
        };
        let body = serde_json::to_vec(&new).map_err(io::Error::other)?;
        let reply = self.send("POST", "/v1/invites", &body, &[])?;
        let _: serde_json::Value = self.json(reply, "making the invite")?;
        Ok(Invitation { invite })
    }

    /// Waits up to `wait` for a device to join with `invitation`, checks it's the one that
    /// scanned its code (the server can't make that proof), asks `approve` whether the
    /// comparison code (`invite::compare_code`) is the one the joining device shows, and
    /// confirms it, handing over `master` sealed to it (none for an invite whose device has the
    /// key). The new device.
    pub fn confirm(
        &self,
        invitation: &Invitation,
        master: Option<&[u8; 32]>,
        wait: Duration,
        approve: impl FnOnce(&str) -> bool,
    ) -> io::Result<DeviceId> {
        let invite = &invitation.invite;
        let id = b64(&invite.id);
        let until = Instant::now() + wait;
        let claim = loop {
            let reply = self.send("GET", &format!("/v1/invites/{id}"), b"", &[])?;
            let status: api::InviteStatus = self.json(reply, "asking after the invite")?;
            match (status.state, status.claim) {
                (api::InviteState::Claimed, Some(claim)) => break claim,
                (api::InviteState::Confirmed, _) => return Err(io::Error::other("this invite was confirmed already")),
                (api::InviteState::Expired, _) => return Err(io::Error::other("nobody joined in time: the invite has expired")),
                (api::InviteState::Dead, _) => return Err(io::Error::other("the invite took too many wrong tries")),
                _ if Instant::now() >= until => return Err(io::Error::new(io::ErrorKind::TimedOut, "nobody has joined yet")),
                _ => std::thread::sleep(Duration::from_millis(250)),
            }
        };
        let bad = || io::Error::other("pile's server named a joining device that didn't scan this code: not confirmed");
        let device = DevicePublic::from_b64(&claim.key).ok_or_else(bad)?;
        let hpke = unb64_exact::<32>(&claim.hpke).ok_or_else(bad)?;
        let proof = unb64_exact::<32>(&claim.confirm).ok_or_else(bad)?;
        if !invite.confirms(&device, &hpke, &proof) {
            return Err(bad());
        }
        if !approve(&invite::compare_code(&invite.id, &device, &hpke)) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the codes didn't match: not confirmed, and the key wasn't handed over",
            ));
        }
        let sealed = match (invite.has_key(), master) {
            (true, _) => None,
            (false, Some(master)) => {
                let ephemeral = KeyPair::generate()?;
                let sealed = handover::seal(invite, &device, &hpke, &ephemeral, master)
                    .map_err(|e| io::Error::other(format!("sealing the key: {e:?}")))?;
                Some(b64(&sealed))
            }
            (false, None) => return Err(io::Error::other("this invite is for a device without the key: hand it over")),
        };
        let body = serde_json::to_vec(&api::Confirm { sealed }).map_err(io::Error::other)?;
        let reply = self.send("POST", &format!("/v1/invites/{id}/confirm"), &body, &[])?;
        let _: serde_json::Value = self.json(reply, "confirming the device")?;
        Ok(device.id())
    }

    /// Joins with `invite` as the device `key`: proves the code, shows the comparison code
    /// (`show`, for the person to check it's the one the inviting device shows), then waits up
    /// to `wait` for the inviting device to confirm and opens the encryption key it sealed to
    /// this device. The store, and the key (none if this device has it already). A setup code
    /// has no device to compare with, and shows nothing.
    pub fn join(invite: &Invite, key: DeviceKey, wait: Duration, show: impl FnOnce(&str)) -> io::Result<(ServerStore, Option<[u8; 32]>)> {
        let store = ServerStore::new(&invite.server, key)?;
        let one_time = KeyPair::generate()?;
        let public = store.inner.key.public();
        let join = api::Join {
            invite: b64(&invite.id),
            hpke: b64(&one_time.public()),
            proof: b64(&invite.join_proof(&public, &one_time.public())),
            confirm: b64(&invite.confirm_proof(&public, &one_time.public())),
        };
        let body = serde_json::to_vec(&join).map_err(io::Error::other)?;
        let reply = store.send("POST", "/v1/join", &body, &[])?;
        let joined: api::Joined = store.json(reply, "joining")?;
        if invite.setup() {
            if joined.state != JoinState::Active {
                return Err(io::Error::other("pile's server didn't take the setup code"));
            }
            return Ok((store, None));
        }
        show(&invite::compare_code(&invite.id, &public, &one_time.public()));
        let until = Instant::now() + wait;
        let id = b64(&invite.id);
        loop {
            let reply = store.send("GET", &format!("/v1/join/{id}"), b"", &[])?;
            let status: api::JoinStatus = store.json(reply, "waiting to be confirmed")?;
            if status.state == JoinState::Active {
                let key = match status.sealed {
                    None if invite.has_key() => None,
                    None => return Err(io::Error::other("confirmed, but no key was handed over")),
                    Some(sealed) => {
                        let sealed = unb64(&sealed).ok_or_else(|| io::Error::other("the sealed key isn't well formed"))?;
                        let key = handover::open(invite, &public, &one_time, &sealed).map_err(|_| {
                            io::Error::other("the key handed over doesn't open: it wasn't sealed by the device that showed this code")
                        })?;
                        Some(key)
                    }
                };
                return Ok((store, key));
            }
            if Instant::now() >= until {
                return Err(io::Error::new(io::ErrorKind::TimedOut, "the inviting device hasn't confirmed yet"));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// The first device of a server, by its setup code.
    pub fn setup(invite: &Invite, key: DeviceKey) -> io::Result<ServerStore> {
        if !invite.setup() {
            return Err(io::Error::other("that's an invite from a device, not a server's setup code"));
        }
        ServerStore::join(invite, key, Duration::ZERO, |_| {}).map(|(store, _)| store)
    }

    /// Every name under `prefix`, with its ETag and size, page by page.
    fn list_pages(&self, prefix: &str, if_none_match: Option<&Gen>) -> io::Result<Option<Listing>> {
        let mut names = Vec::new();
        let mut after: Option<String> = None;
        let mut generation = None;
        loop {
            let target = match &after {
                None => format!("/v1/list?prefix={prefix}"),
                Some(after) => format!("/v1/list?prefix={prefix}&after={after}"),
            };
            let condition = if_none_match.filter(|_| after.is_none()).map(|g| format!("\"{g}\""));
            let extra: Vec<(&str, &str)> = condition.iter().map(|c| ("If-None-Match", c.as_str())).collect();
            let reply = self.send("GET", &target, b"", &extra)?;
            if reply.status == 304 {
                return Ok(None);
            }
            if after.is_none() {
                generation = reply.etag.as_deref().and_then(Gen::parse);
            }
            let page: api::ListPage = self.json(reply, "listing")?;
            names.extend(page.names);
            match page.next {
                Some(next) => after = Some(next),
                None => return Ok(Some((generation, names))),
            }
        }
    }

    /// Every manifest, kept between calls while no other device writes one.
    fn manifests(&self) -> io::Result<BTreeMap<String, String>> {
        let kept = self.inner.manifests.lock().unwrap().clone();
        match self.list_pages("m/", kept.as_ref().map(|(g, _)| g))? {
            None => Ok(kept.expect("304 only to a listing sent with its generation").1),
            Some((generation, names)) => {
                let names: BTreeMap<String, String> = names.into_iter().map(|l| (l.name, l.etag)).collect();
                *self.inner.manifests.lock().unwrap() = generation.map(|g| (g, names.clone()));
                Ok(names)
            }
        }
    }

    /// This device wrote (`Some(etag)`) or removed (`None`) a manifest, and the server says
    /// the generation after: the kept listing follows when it's the next one, and is
    /// forgotten when another device got in between.
    fn own_change(&self, name: &str, etag: Option<String>, after: Option<Gen>) {
        let mut kept = self.inner.manifests.lock().unwrap();
        let follows = matches!((&*kept, after), (Some((g, _)), Some(after)) if g.next() == after);
        if !follows {
            *kept = None;
            return;
        }
        let (g, names) = kept.as_mut().expect("checked");
        *g = after.expect("checked");
        match etag {
            Some(etag) => names.insert(name.to_owned(), etag),
            None => names.remove(name),
        };
    }

    /// Writes a shared page's file (`p/<26 base32>/<file>`, `pile_protocol::names::ShareFile`):
    /// the page (`index.html`), its `manifest.json` and the `indexable` flag in place of what's
    /// there; an image once (`Ok(false)` if its name is taken). Public from then on, by the
    /// user's choice: these bytes are not sealed.
    pub fn share_put(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        use pile_protocol::names::{Kind, ShareFile};
        let replaceable = matches!(
            pile_protocol::names::kind(name),
            Some(Kind::Share { file: ShareFile::Page | ShareFile::Manifest | ShareFile::Indexable, .. })
        );
        let extra: &[(&str, &str)] = if replaceable { &[] } else { &[("If-None-Match", "*")] };
        let reply = self.send("PUT", &format!("/v1/o/{name}"), bytes, extra)?;
        match reply.status {
            201 => Ok(true),
            412 => Ok(false),
            status => Err(refused(status, &reply.body, &format!("sharing {name}"))),
        }
    }

    /// Takes a share down for good (`DELETE /v1/shares/<id>`): the server answers 404 for all of
    /// it from then on, whatever lands later, and removes its files. The id is never served
    /// again; sharing again takes a new one. Sent again, it finishes a cleanup that failed.
    pub fn unshare(&self, id: &str) -> io::Result<()> {
        let reply = self.send("DELETE", &format!("/v1/shares/{id}"), b"", &[])?;
        match reply.status {
            204 => Ok(()),
            status => Err(refused(status, &reply.body, &format!("taking down share {id}"))),
        }
    }

    /// Where anyone reads share `id`'s page: `<server>/p/<id>/`.
    pub fn public_url(&self, id: &str) -> String {
        format!("{}/p/{id}/", self.inner.base)
    }
}

impl Store for ServerStore {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let reply = self.send("PUT", &format!("/v1/o/{name}"), bytes, &[("If-None-Match", "*")])?;
        match reply.status {
            201 => {
                if name.starts_with("m/") {
                    self.own_change(name, Some(reply.etag.clone().unwrap_or_default()), reply.manifests);
                }
                Ok(true)
            }
            412 => Ok(false),
            status => Err(refused(status, &reply.body, &format!("writing {name}"))),
        }
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let reply = self.send("GET", &format!("/v1/o/{name}"), b"", &[])?;
        match reply.status {
            200 => Ok(Some(reply.body)),
            404 => Ok(None),
            status => Err(refused(status, &reply.body, &format!("reading {name}"))),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        Ok(self.list_tagged(prefix)?.into_iter().map(|(n, _)| n).collect())
    }

    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        if prefix.starts_with("m/") {
            return Ok(self
                .manifests()?
                .into_iter()
                .filter(|(n, _)| n.starts_with(prefix))
                .map(|(n, e)| (n, Some(e)))
                .collect());
        }
        let (_, names) = self.list_pages(prefix, None)?.expect("no condition, no 304");
        Ok(names.into_iter().map(|l| (l.name, Some(l.etag))).collect())
    }

    /// From the listing's sizes; a server from before they were listed says 0 for each.
    fn list_sized(&self, prefix: &str) -> io::Result<Vec<(String, u64)>> {
        let (_, names) = self.list_pages(prefix, None)?.expect("no condition, no 304");
        Ok(names.into_iter().map(|l| (l.name, l.size)).collect())
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        let reply = self.send("DELETE", &format!("/v1/o/{name}"), b"", &[])?;
        match reply.status {
            204 | 200 | 404 => {
                if name.starts_with("m/") {
                    self.own_change(name, None, reply.manifests);
                }
                Ok(())
            }
            status => Err(refused(status, &reply.body, &format!("removing {name}"))),
        }
    }
}

/// An invite this device made, waiting for its device to join.
#[derive(Debug)]
pub struct Invitation {
    pub invite: Invite,
}

impl Invitation {
    /// What the QR code holds, and what can be pasted instead.
    pub fn code(&self) -> String {
        self.invite.code()
    }
}

/// The doorbell: a WebSocket to the server while pile is open, on a thread of its own, that
/// says when another device published. It reconnects when the connection drops (waiting
/// longer each time, up to a minute, and starting again from a second only once a connection
/// stayed up `STAYED_OPEN`), and pings every 30 s so nothing in between drops it as idle; a
/// WebSocket protocol ping costs nothing on Cloudflare. In between it sleeps: it reads until
/// the next ping is due, and is stopped by shutting its socket down.
pub struct Doorbell {
    signals: mpsc::Receiver<Signal>,
    open: Arc<AtomicBool>,
    /// When it last went from open to closed.
    closed: Arc<Mutex<Option<Instant>>>,
    stop: Arc<Stop>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// What the doorbell's thread says.
enum Signal {
    Event(Event),
    /// The socket dropped.
    Closed,
}

/// What `Doorbell::next` woke for.
#[derive(Debug, PartialEq, Eq)]
pub enum Woken {
    Event(Event),
    /// Time to look for news.
    Due,
}

const PING_EVERY: Duration = Duration::from_secs(30);
/// How long a connection must have stayed up for the next to be tried after a second again.
const STAYED_OPEN: Duration = Duration::from_secs(30);
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
const MOST_BACKOFF: Duration = Duration::from_secs(60);

/// How the doorbell's thread is stopped: a flag and a wake for its waits, and its socket shut
/// down under a read that would otherwise run until the next ping.
#[derive(Default)]
struct Stop {
    stopped: Mutex<bool>,
    woken: std::sync::Condvar,
    socket: Mutex<Option<std::net::TcpStream>>,
}

impl Stop {
    fn stop(&self) {
        *self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.woken.notify_all();
        if let Some(socket) = self.socket.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }

    fn is_stopped(&self) -> bool {
        *self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Sleeps `wait`, or less if stopped: whether it was.
    fn sleep(&self, wait: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (stopped, _) = self
            .woken
            .wait_timeout_while(stopped, wait, |stopped| !*stopped)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *stopped
    }

    /// The socket to shut down on `stop`; shut down at once if that came already.
    fn hold(&self, socket: Option<std::net::TcpStream>) {
        let mut held = self.socket.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        *held = socket;
        if self.is_stopped()
            && let Some(socket) = held.take()
        {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// The wait before the next connection, after one that was open `open_for` (`None`: it never
/// opened): from a second again only after one that stayed up, so a server that takes the
/// socket and drops it at once isn't asked every second.
fn next_backoff(backoff: Duration, open_for: Option<Duration>) -> Duration {
    match open_for {
        Some(open) if open >= STAYED_OPEN => FIRST_BACKOFF,
        _ => (backoff * 2).min(MOST_BACKOFF),
    }
}

/// When the next look for news is due, after one at `since`: `POLL_WITH_BELL` on while the
/// doorbell is open; `POLL_WITHOUT_BELL` on from whichever came later, that look or the
/// doorbell closing (`closed`), while it's not.
fn due(since: Instant, open: bool, closed: Option<Instant>) -> Instant {
    if open {
        return since + POLL_WITH_BELL;
    }
    since.max(closed.unwrap_or(since)) + POLL_WITHOUT_BELL
}

impl Doorbell {
    pub fn open(store: &ServerStore) -> Doorbell {
        let (tx, signals) = mpsc::channel();
        let open = Arc::new(AtomicBool::new(false));
        let closed = Arc::new(Mutex::new(None));
        let stop = Arc::new(Stop::default());
        let (store, is_open, closed_at, stopping) = (store.clone(), open.clone(), closed.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("pile doorbell".into())
            .spawn(move || {
                let mut backoff = FIRST_BACKOFF;
                while !stopping.is_stopped() {
                    let mut opened = None;
                    let listened = store.listen(&tx, &is_open, &stopping, &mut opened);
                    if is_open.swap(false, Ordering::Relaxed) {
                        *closed_at.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now());
                        let _ = tx.send(Signal::Closed);
                    }
                    // This device was removed: nothing to listen for any more.
                    if listened.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied) {
                        return;
                    }
                    backoff = next_backoff(backoff, opened.map(|at: Instant| at.elapsed()));
                    if stopping.sleep(backoff) {
                        return;
                    }
                }
            })
            .expect("a thread");
        Doorbell { signals, open, closed, stop, thread: Some(thread) }
    }

    /// The next event, or `None` if none came within `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<Event> {
        let until = Instant::now() + timeout;
        loop {
            match self.signals.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Signal::Event(event)) => return Some(event),
                Ok(Signal::Closed) => {}
                Err(_) => return None,
            }
        }
    }

    /// The next event, or `Due` when it's time to look for news after the look at `since`
    /// (`due`): if the doorbell closes while this waits, the shorter wait starts then.
    pub fn next(&self, since: Instant) -> Woken {
        loop {
            let closed = *self.closed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let until = due(since, self.is_open(), closed);
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                return Woken::Due;
            };
            match self.signals.recv_timeout(left) {
                Ok(Signal::Event(event)) => return Woken::Event(event),
                // Open or closed, the wait is worked out again.
                Ok(Signal::Closed) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => return Woken::Due,
                // The thread ended (this device was removed): only polling is left.
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    std::thread::sleep(left);
                    return Woken::Due;
                }
            }
        }
    }

    /// Whether the socket is up now.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }

    /// How long until the next look for news: long while the doorbell is open.
    pub fn poll_every(&self) -> Duration {
        if self.is_open() { POLL_WITH_BELL } else { POLL_WITHOUT_BELL }
    }
}

impl Drop for Doorbell {
    fn drop(&mut self) {
        self.stop.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl ServerStore {
    /// One connection of the doorbell, until it drops or `stop`; `opened` says when it opened,
    /// if it did.
    fn listen(&self, tx: &mpsc::Sender<Signal>, open: &AtomicBool, stop: &Stop, opened: &mut Option<Instant>) -> io::Result<()> {
        use tungstenite::client::IntoClientRequest;
        use tungstenite::stream::MaybeTlsStream;
        let target = "/v1/events";
        let url = format!("{}{target}", self.inner.base).replacen("http", "ws", 1);
        let mut request = url.into_client_request().map_err(|e| io::Error::other(e.to_string()))?;
        let nonce: [u8; 16] = pile_protocol::random()?;
        for (name, value) in request::sign(&self.inner.key, "GET", target, self.now(), &nonce, &sha256(b"")) {
            request.headers_mut().insert(name, value.parse().map_err(|_| io::Error::other("a header"))?);
        }
        self.inner.requests.fetch_add(1, Ordering::Relaxed);
        let (mut socket, _) = match tungstenite::connect(request) {
            Ok(connected) => connected,
            Err(tungstenite::Error::Http(response)) => {
                let status = response.status().as_u16();
                let body = response.into_body().unwrap_or_default();
                if let Ok(r) = serde_json::from_slice::<api::Refusal>(&body) {
                    self.heard(Some(r.time));
                }
                return Err(refused(status, &body, "opening the doorbell"));
            }
            Err(e) => return Err(io::Error::other(format!("opening the doorbell: {e}"))),
        };
        let tcp = match socket.get_ref() {
            MaybeTlsStream::Plain(s) => s,
            MaybeTlsStream::NativeTls(s) => s.get_ref(),
            _ => return Err(io::Error::other("opening the doorbell: a connection of a kind pile doesn't make")),
        };
        let tcp = tcp.try_clone()?;
        stop.hold(Some(tcp.try_clone()?));
        open.store(true, Ordering::Relaxed);
        *opened = Some(Instant::now());
        let mut pinged = Instant::now();
        let ended = loop {
            if stop.is_stopped() {
                let _ = socket.close(None);
                break Ok(());
            }
            let next_ping = pinged + PING_EVERY;
            let Some(wait) = next_ping.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else {
                if let Err(e) = socket.send(tungstenite::Message::Ping(Vec::new().into())) {
                    break Err(io::Error::other(e.to_string()));
                }
                pinged = Instant::now();
                continue;
            };
            tcp.set_read_timeout(Some(wait))?;
            match socket.read() {
                Ok(tungstenite::Message::Text(text)) => {
                    if let Ok(event) = serde_json::from_str::<Event>(&text) {
                        let removed = matches!(&event, Event::Removed { device, .. } if *device == self.device().to_string());
                        let _ = tx.send(Signal::Event(event));
                        if removed {
                            break Err(io::Error::new(io::ErrorKind::PermissionDenied, "this device was removed"));
                        }
                    }
                }
                Ok(tungstenite::Message::Close(frame)) => {
                    if frame.is_some_and(|f| u16::from(f.code) == 4003) {
                        break Err(io::Error::new(io::ErrorKind::PermissionDenied, "this device was removed"));
                    }
                    break Ok(());
                }
                Ok(_) => {}
                // The next ping is due.
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
                Err(_) => break Ok(()),
            }
        };
        stop.hold(None);
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_request_isnt_sent_on_to_where_a_redirect_points() {
        use crate::test_http::{Reply, serve};
        let elsewhere = serve(|_| Reply::json(200, serde_json::json!({})));
        let to = format!("{}/v1/devices", elsewhere.url);
        let server = serve(move |_| Reply::redirect(&to));
        let store = ServerStore::new(&server.url, DeviceKey::from_seed(&[1; 32])).unwrap();
        let e = store.devices().unwrap_err();
        assert!(e.to_string().contains("302"), "{e}");
        assert_eq!(server.requests().len(), 1);
        assert!(elsewhere.requests().is_empty(), "the signed request went on: {:?}", elsewhere.requests());
    }

    #[test]
    fn the_doorbell_waits_longer_after_each_drop_and_from_a_second_again_only_after_it_stayed_up() {
        let s = Duration::from_secs;
        assert_eq!(next_backoff(s(1), None), s(2), "never opened");
        assert_eq!(next_backoff(s(4), Some(s(5))), s(8), "open a moment: taken and dropped");
        assert_eq!(next_backoff(s(32), Some(Duration::from_millis(29_999))), s(60));
        assert_eq!(next_backoff(s(60), Some(s(1))), s(60));
        assert_eq!(next_backoff(s(60), Some(STAYED_OPEN)), s(1));
    }

    #[test]
    fn when_the_doorbell_drops_the_short_wait_starts_then() {
        let synced = Instant::now();
        assert_eq!(due(synced, true, None), synced + POLL_WITH_BELL);
        // Closed a minute after the look: 30 s from the closing, not five minutes from the look.
        let dropped = synced + Duration::from_secs(60);
        assert_eq!(due(synced, false, Some(dropped)), dropped + POLL_WITHOUT_BELL);
        // Closed before the look (or never open): 30 s from the look.
        assert_eq!(due(dropped, false, Some(synced)), dropped + POLL_WITHOUT_BELL);
        assert_eq!(due(synced, false, None), synced + POLL_WITHOUT_BELL);
    }
}
