//! The server's rules over a bucket in memory (`docs/research/sync-server.md` §9, tests):
//! every row of the name-rules table allowed and refused; invites expired, used, raced and
//! guessed; removal; a request sent again; versions.

use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use pile_protocol::api::{self, Event, InviteState, JoinState};
use pile_protocol::device::{DeviceId, DeviceKey};
use pile_protocol::hpke::KeyPair;
use pile_protocol::invite::{self, Invite};
use pile_protocol::replay::Entry;
use pile_protocol::{b64, handover, request, sha256, unb64};
use pile_server::control::Change;
use pile_server::memory::Memory;
use pile_server::registry::{Fresh, Op, Setup};
use pile_server::{Bell, Control, Gateway, LocalControl, Registry, Request, Response};

const H: &str = "0123456789abcdef0123456789abcdef";
const H2: &str = "fedcba9876543210fedcba9876543210";

type Events = Arc<Mutex<Vec<(Event, Option<DeviceId>)>>>;

#[derive(Clone, Default)]
struct Rung(Events, Arc<Mutex<Vec<DeviceId>>>);

impl Bell for Rung {
    fn ring(&self, event: &Event, except: Option<DeviceId>) {
        self.0.lock().unwrap().push((event.clone(), except));
    }
    fn hang_up(&self, device: DeviceId) {
        self.1.lock().unwrap().push(device);
    }
}

type Server = Gateway<Arc<Memory>, LocalControl<Arc<Memory>, Rung>>;

struct World {
    server: Server,
    bucket: Arc<Memory>,
    rung: Rung,
    now: i64,
    nonce: u64,
}

struct Answer {
    status: u16,
    body: Vec<u8>,
    headers: Vec<(&'static str, String)>,
}

impl Answer {
    fn json(&self) -> serde_json::Value {
        serde_json::from_slice(&self.body).unwrap_or(serde_json::Value::Null)
    }
    fn code(&self) -> String {
        self.json()["code"].as_str().unwrap_or("").to_owned()
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn answer(r: Response<Vec<u8>>) -> Answer {
    Answer { status: r.status, body: r.body.unwrap_or_default(), headers: r.headers }
}

const SERVER: &str = "https://pile.test";

impl World {
    fn new() -> World {
        let bucket = Arc::new(Memory::new());
        let rung = Rung::default();
        let (control, _) = block_on(LocalControl::load(bucket.clone(), rung.clone(), 1_000_000, 1)).unwrap();
        World { server: Gateway { bucket: bucket.clone(), control, build: "test", bundle: None }, bucket, rung, now: 1_000_000, nonce: 0 }
    }

    fn signed_request(&mut self, key: &DeviceKey, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)], time: i64) -> Request<Vec<u8>> {
        self.nonce += 1;
        let mut nonce = [0u8; 16];
        nonce[..8].copy_from_slice(&self.nonce.to_be_bytes());
        let mut headers: Vec<(String, String)> = request::sign(key, method, target, time, &nonce, &sha256(body))
            .into_iter()
            .map(|(n, v)| (n.to_owned(), v))
            .collect();
        headers.push(("Content-Length".into(), body.len().to_string()));
        headers.extend(extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())));
        Request { method: method.into(), target: target.into(), headers, body: body.to_vec() }
    }

    fn send(&mut self, key: &DeviceKey, method: &str, target: &str, body: &[u8], extra: &[(&str, &str)]) -> Answer {
        let request = self.signed_request(key, method, target, body, extra, self.now);
        self.raw(request)
    }

    fn raw(&self, request: Request<Vec<u8>>) -> Answer {
        answer(block_on(self.server.handle(request, self.now)))
    }

    fn put(&mut self, key: &DeviceKey, name: &str, bytes: &[u8]) -> Answer {
        self.send(key, "PUT", &format!("/v1/o/{name}"), bytes, &[("If-None-Match", "*")])
    }

    /// A server with its first device, joined by the setup code.
    fn with_first(key: &DeviceKey) -> World {
        let mut w = World::new();
        let setup = Invite { flags: invite::SETUP, id: [0xaa; 16], secret: [0xbb; 16], server: SERVER.into() };
        block_on(w.server.control.add_setup(&Setup { id: setup.id, verifier: setup.verifier(), expires: w.now + 600 }, w.now)).unwrap();
        let (hpke, _) = (KeyPair::from_secret([1; 32]), ());
        let joined = w.join(key, &setup, &hpke.public());
        assert_eq!(joined.status, 200, "{:?}", joined.json());
        assert_eq!(joined.json()["state"], "active");
        w
    }

    fn join(&mut self, key: &DeviceKey, invite: &Invite, hpke: &[u8; 32]) -> Answer {
        let join = api::Join {
            invite: b64(&invite.id),
            hpke: b64(hpke),
            proof: b64(&invite.join_proof(&key.public(), hpke)),
            confirm: b64(&invite.confirm_proof(&key.public(), hpke)),
        };
        let body = serde_json::to_vec(&join).unwrap();
        self.send(key, "POST", "/v1/join", &body, &[])
    }

    /// `by` makes an invite for a device without the key.
    fn invite(&mut self, by: &DeviceKey, flags: u8, secret: u8) -> Invite {
        let invite = Invite { flags, id: [secret; 16], secret: [secret.wrapping_add(1); 16], server: SERVER.into() };
        let new = api::NewInvite {
            id: b64(&invite.id),
            verifier: b64(&invite.verifier()),
            flags,
            expires: self.now + invite::LIFETIME,
            name: b64(b"sealed name"),
        };
        let answer = self.send(by, "POST", "/v1/invites", &serde_json::to_vec(&new).unwrap(), &[]);
        assert_eq!(answer.status, 201, "{:?}", answer.json());
        invite
    }

    /// The whole join: `new` joins with `by`'s invite, `by` checks and confirms, `new` opens
    /// the key.
    fn add(&mut self, by: &DeviceKey, new: &DeviceKey, secret: u8) -> [u8; 32] {
        let invite = self.invite(by, 0, secret);
        let one_time = KeyPair::from_secret([secret; 32]);
        assert_eq!(self.join(new, &invite, &one_time.public()).status, 202);
        let status = self.send(by, "GET", &format!("/v1/invites/{}", b64(&invite.id)), b"", &[]);
        let status: api::InviteStatus = serde_json::from_slice(&status.body).unwrap();
        assert_eq!(status.state, InviteState::Claimed);
        let claim = status.claim.unwrap();
        let hpke: [u8; 32] = unb64(&claim.hpke).unwrap().try_into().unwrap();
        assert!(invite.confirms(&new.public(), &hpke, &unb64(&claim.confirm).unwrap().try_into().unwrap()));
        let key = [0x5e; 32];
        let sealed = handover::seal(&invite, &new.public(), &hpke, &KeyPair::from_secret([9; 32]), &key).unwrap();
        let confirm = api::Confirm { sealed: Some(b64(&sealed)) };
        let path = format!("/v1/invites/{}/confirm", b64(&invite.id));
        assert_eq!(self.send(by, "POST", &path, &serde_json::to_vec(&confirm).unwrap(), &[]).status, 200);
        let got = self.send(new, "GET", &format!("/v1/join/{}", b64(&invite.id)), b"", &[]);
        let got: api::JoinStatus = serde_json::from_slice(&got.body).unwrap();
        assert_eq!(got.state, JoinState::Active);
        handover::open(&invite, &new.public(), &one_time, &unb64(&got.sealed.unwrap()).unwrap()).unwrap()
    }

    /// A device looking for news under `m/` with the ETag it keeps, as its sync does: the
    /// names listed, or `None` for 304.
    fn look(&mut self, key: &DeviceKey, etag: &mut String) -> Option<Vec<String>> {
        let a = self.send(key, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", etag.as_str())]);
        *etag = a.header("ETag").unwrap().to_owned();
        match a.status {
            304 => None,
            200 => Some(a.json()["names"].as_array().unwrap().iter().map(|n| n["name"].as_str().unwrap().to_owned()).collect()),
            s => panic!("a listing answered {s}: {:?}", a.json()),
        }
    }

    /// The rings since the `from`th, as (event, except).
    fn rung_since(&self, from: usize) -> Vec<(Event, Option<DeviceId>)> {
        self.rung.0.lock().unwrap()[from..].to_vec()
    }

    /// A change under `m/` begun as the gateway begins it (the request's own `auth`), and
    /// nothing more of its request.
    fn begin(&mut self, key: &DeviceKey, name: &str, change: Change) {
        let method = if change == Change::Write { "PUT" } else { "DELETE" };
        let r = self.signed_request(key, method, &format!("/v1/o/{name}"), b"", &[], self.now);
        let signed = request::verify(&r.method, &r.target, |n| {
            r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v.as_str())
        })
        .unwrap();
        let op = if change == Change::Write { Op::WriteManifest(&name[..35]) } else { Op::RemoveManifest(&name[..35]) };
        block_on(self.server.control.auth(&signed, op, Fresh::Strict, Some((name, change)), None, self.now)).unwrap();
    }

    /// An unsigned request, as anyone's browser sends it.
    fn public(&self, method: &str, target: &str, extra: &[(&str, &str)]) -> Answer {
        let headers = extra.iter().map(|(n, v)| ((*n).to_owned(), (*v).to_owned())).collect();
        self.raw(Request { method: method.into(), target: target.into(), headers, body: vec![] })
    }

    /// The Durable Object evicted and woken: a fresh control plane over the same bucket, with
    /// the nonces and floor the last one stored (`LocalControl::unstored`).
    fn wake(&mut self, stored: &mut Vec<Entry>, floor: &mut i64) {
        let (f, fresh) = block_on(self.server.control.unstored());
        stored.extend(fresh);
        *floor = f.min(*floor);
        let notes = block_on(self.server.control.notes());
        let (control, _) = block_on(LocalControl::load_reconciled(self.bucket.clone(), self.rung.clone(), self.now, 2, notes)).unwrap();
        block_on(control.resume_replay(*floor, stored));
        self.server.control = control;
    }
}

fn mac() -> DeviceKey {
    DeviceKey::from_seed(&[1; 32])
}
fn phone() -> DeviceKey {
    DeviceKey::from_seed(&[2; 32])
}
fn stranger() -> DeviceKey {
    DeviceKey::from_seed(&[3; 32])
}

/// The same writer joining again as a new device (its connection forgotten and joined again,
/// the app reinstalled with its writer restored, or rejoining after being removed): never two
/// active devices under one prefix, and the new one can always publish once the old one is
/// gone; a removed device's binding never stands in the way.
#[test]
fn the_same_writer_joining_again_takes_its_prefix_once_the_old_device_is_gone() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let own = format!("m/{H}/");
    assert_eq!(w.put(&phone, &format!("{own}000000000001"), b"m1").status, 201);

    // Forgotten and joined again (or reinstalled): a new key for the same writer. The old
    // device is still active, so the new one is told who holds the prefix, plainly.
    let again = DeviceKey::from_seed(&[4; 32]);
    w.add(&mac, &again, 8);
    let held = w.put(&again, &format!("{own}000000000002"), b"m2");
    assert_eq!((held.status, held.code()), (409, "prefix-held".to_owned()));
    let holder = phone.id().to_string();
    assert!(held.json()["error"].as_str().unwrap().contains(&holder), "{:?}", held.json());
    // The devices list says which device holds which prefix.
    let devices = w.send(&mac, "GET", "/v1/devices", b"", &[]).json();
    let listed = devices["devices"].as_array().unwrap().iter().find(|d| d["id"] == holder.as_str()).unwrap().clone();
    assert_eq!(listed["prefix"], own.as_str());

    // Replacing it: the old device removed (by the new one: any device may remove any), the
    // new one publishes under the writer's prefix; the old one can't any more.
    assert_eq!(w.send(&again, "POST", &format!("/v1/devices/{holder}/remove"), b"", &[]).status, 200);
    assert_eq!(w.put(&again, &format!("{own}000000000002"), b"m2").status, 201);
    assert_eq!(w.put(&phone, &format!("{own}000000000003"), b"m3").code(), "removed");

    // Removed, then joined again with yet another key: the removed binding doesn't block, but
    // the active one does until it's removed too.
    let third = DeviceKey::from_seed(&[5; 32]);
    w.add(&mac, &third, 9);
    assert_eq!(w.put(&third, &format!("{own}000000000003"), b"m3").code(), "prefix-held");
    let again_id = again.id().to_string();
    assert_eq!(w.send(&mac, "POST", &format!("/v1/devices/{again_id}/remove"), b"", &[]).status, 200);
    assert_eq!(w.put(&third, &format!("{own}000000000003"), b"m3").status, 201);
    // And the registry, read again from the bucket's notes, agrees: one active device per prefix.
    let notes = block_on(w.server.control.notes());
    let (control, _) = block_on(LocalControl::load_reconciled(w.bucket.clone(), w.rung.clone(), w.now, 2, notes)).unwrap();
    w.server.control = control;
    assert_eq!(w.put(&third, &format!("{own}000000000004"), b"m4").status, 201);
}

#[test]
fn hello_says_the_versions_and_needs_no_signature() {
    let w = World::new();
    let a = w.raw(Request { method: "GET".into(), target: "/v1/hello".into(), headers: vec![], body: vec![] });
    assert_eq!(a.status, 200);
    assert_eq!(a.json()["protocols"], serde_json::json!([1]));
    assert_eq!(a.json()["time"], 1_000_000);
    let a = w.raw(Request { method: "GET".into(), target: "/v2/hello".into(), headers: vec![], body: vec![] });
    assert_eq!(a.status, 404);
}

#[test]
fn every_name_rule_is_allowed_and_refused_as_the_table_says() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let own = format!("m/{H}/");
    let other = format!("m/{H2}/");

    // c/ o/ j/ probe/: written once; a second write is 412, the bytes stay the first.
    for prefix in ["c", "o", "j", "probe"] {
        let name = format!("{prefix}/{H}");
        assert_eq!(w.put(&mac, &name, b"first").status, 201, "{name}");
        assert_eq!(w.put(&mac, &name, b"second").status, 412, "{name}");
        let got = w.send(&mac, "GET", &format!("/v1/o/{name}"), b"", &[]);
        assert_eq!((got.status, got.body.as_slice()), (200, &b"first"[..]));
    }
    // History is never removed, by anyone; the probe is.
    for prefix in ["c", "o", "j"] {
        assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/{prefix}/{H}"), b"", &[]).code(), "forbidden");
    }
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/probe/{H}"), b"", &[]).status, 204);

    // The first manifest binds the prefix; after it, only that prefix.
    assert_eq!(w.put(&mac, &format!("{own}000000000001"), b"m1").status, 201);
    assert_eq!(w.put(&mac, &format!("{other}000000000001"), b"x").code(), "forbidden");
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/{own}000000000001"), b"", &[]).status, 204);

    // Another device can read and list the Mac's manifests, never write or remove them.
    let phone = phone();
    w.add(&mac, &phone, 7);
    assert_eq!(w.put(&mac, &format!("{own}000000000002"), b"m2").status, 201);
    assert_eq!(w.put(&phone, &format!("{own}000000000003"), b"forged").code(), "prefix-held");
    assert_eq!(w.send(&phone, "DELETE", &format!("/v1/o/{own}000000000002"), b"", &[]).code(), "forbidden");
    assert_eq!(w.send(&phone, "GET", &format!("/v1/o/{own}000000000002"), b"", &[]).status, 200);
    assert_eq!(w.put(&phone, &format!("{other}000000000001"), b"p1").status, 201);

    // The server's notes: never written, read, or listed by a device.
    assert_eq!(w.put(&mac, "s/d/x.json", b"{}").code(), "forbidden");
    let notes: Vec<String> = w.bucket.contents().into_iter().map(|(n, _)| n).filter(|n| n.starts_with("s/")).collect();
    assert!(!notes.is_empty());
    assert_eq!(w.send(&mac, "GET", &format!("/v1/o/{}", notes[0]), b"", &[]).code(), "forbidden");
    let all = w.send(&mac, "GET", "/v1/list?prefix=", b"", &[]).json();
    assert!(all["names"].as_array().unwrap().iter().all(|n| !n["name"].as_str().unwrap().starts_with("s/")), "{all}");
    assert!(w.send(&mac, "GET", "/v1/list?prefix=s/", b"", &[]).json()["names"].as_array().unwrap().is_empty());

    // Names pile doesn't use: readable if there, never written.
    assert_eq!(w.put(&mac, "i/x", b"x").code(), "forbidden");
    assert_eq!(w.put(&mac, &format!("c/{}", &H[1..]), b"x").code(), "forbidden");
    assert_eq!(w.put(&mac, "c/../s/x", b"x").code(), "bad-request");

    // Writes say they're write-once and how long they are, and the bytes must be the signed ones.
    assert_eq!(w.send(&mac, "PUT", &format!("/v1/o/c/{H2}"), b"x", &[]).code(), "bad-request");
    let mut forged = w.signed_request(&mac, "PUT", &format!("/v1/o/c/{H2}"), b"signed", &[("If-None-Match", "*")], w.now);
    forged.body = b"swaped".to_vec();
    assert_eq!(w.raw(forged).code(), "bad-request");
    assert_eq!(w.send(&mac, "GET", &format!("/v1/o/c/{H2}"), b"", &[]).status, 404);
}

#[test]
fn a_device_nobody_added_and_a_request_nobody_signed_are_refused() {
    let mut w = World::with_first(&mac());
    assert_eq!(w.put(&stranger(), &format!("c/{H}"), b"x").code(), "unknown-device");
    assert_eq!(w.send(&stranger(), "GET", "/v1/list?prefix=", b"", &[]).code(), "unknown-device");
    let mut bad = w.signed_request(&mac(), "GET", "/v1/devices", b"", &[], w.now);
    bad.target = "/v1/list?prefix=".into();
    assert_eq!(w.raw(bad).code(), "bad-signature");
    let a = w.raw(Request { method: "GET".into(), target: "/v1/devices".into(), headers: vec![], body: vec![] });
    assert_eq!((a.status, a.code().as_str()), (401, "unsigned"));
}

#[test]
fn a_request_sent_again_is_refused_and_so_is_one_signed_too_long_ago() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let request = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now);
    let again = Request { method: request.method.clone(), target: request.target.clone(), headers: request.headers.clone(), body: vec![] };
    assert_eq!(w.raw(request).status, 200);
    assert_eq!(w.raw(again).code(), "replayed");
    // A write of a name that can be removed, sent again, is refused before the bucket.
    let manifest = format!("m/{H}/000000000001");
    let put = w.signed_request(&mac, "PUT", &format!("/v1/o/{manifest}"), b"m", &[("If-None-Match", "*")], w.now);
    let put_again = Request { method: put.method.clone(), target: put.target.clone(), headers: put.headers.clone(), body: b"m".to_vec() };
    assert_eq!(w.raw(put).status, 201);
    let delete = w.signed_request(&mac, "DELETE", &format!("/v1/o/{manifest}"), b"", &[], w.now);
    let delete_again = Request { method: delete.method.clone(), target: delete.target.clone(), headers: delete.headers.clone(), body: vec![] };
    assert_eq!(w.raw(delete).status, 204);
    // Neither brings the removed manifest back, nor removes again.
    assert_eq!(w.raw(put_again).code(), "replayed");
    assert_eq!(w.raw(delete_again).code(), "replayed");
    assert!(w.bucket.contents().iter().all(|(n, _)| *n != manifest));
    // A write-once write sent again finds its name taken: 412, nothing written, no nonce kept.
    let put = w.signed_request(&mac, "PUT", &format!("/v1/o/c/{H}"), b"x", &[("If-None-Match", "*")], w.now);
    let put_again = Request { method: put.method.clone(), target: put.target.clone(), headers: put.headers.clone(), body: b"x".to_vec() };
    assert_eq!(w.raw(put).status, 201);
    assert_eq!(w.raw(put_again).status, 412);

    let old = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now - 121);
    let stale = w.raw(old);
    assert_eq!((stale.status, stale.code().as_str()), (401, "stale"));
    assert_eq!(stale.json()["time"], w.now, "the refusal says the server's time, to sign with");
    let early = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now + 120);
    assert_eq!(w.raw(early).status, 200, "a clock two minutes fast is fine");
    // Natively nothing stores the nonces, so nothing collects them for storing.
    assert!(block_on(w.server.control.unstored()).1.is_empty());
}

#[test]
fn a_device_joins_by_invite_and_only_it_can_open_the_key() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    assert_eq!(w.add(&mac, &phone, 7), [0x5e; 32]);
    assert_eq!(w.put(&phone, &format!("c/{H}"), b"x").status, 201, "the phone is a device now");
    let devices: api::Devices = serde_json::from_slice(&w.send(&phone, "GET", "/v1/devices", b"", &[]).body).unwrap();
    assert_eq!(devices.devices.len(), 2);
    let added = devices.devices.iter().find(|d| d.id == phone.id().to_string()).unwrap();
    assert_eq!(added.by.as_deref(), Some(&*mac.id().to_string()));
    assert_eq!(added.name, b64(b"sealed name"));
    // The Mac was rung when the phone joined, and everyone when it was added.
    let rung: Vec<Event> = w.rung.0.lock().unwrap().iter().map(|(e, _)| e.clone()).collect();
    assert!(rung.contains(&Event::Joining { invite: b64(&[7; 16]) }), "{rung:?}");
    assert!(rung.contains(&Event::Added { device: phone.id().to_string() }), "{rung:?}");
    // What the bucket holds of the hand-over opens nowhere without the code.
    for (name, bytes) in w.bucket.contents() {
        assert!(!bytes.windows(32).any(|win| win == [0x5e; 32]), "{name} holds the key");
    }
}

#[test]
fn an_invite_expired_used_raced_or_guessed_is_refused() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    let hpke = [4u8; 32];

    // Expired: ten minutes on, nobody joins.
    let late = w.invite(&mac, 0, 10);
    w.now += invite::LIFETIME + 1;
    assert_eq!(w.join(&phone, &late, &hpke).code(), "expired");

    // Used: one device joined, another can't.
    let used = w.invite(&mac, 0, 11);
    assert_eq!(w.join(&phone, &used, &hpke).status, 202);
    assert_eq!(w.join(&stranger(), &used, &hpke).code(), "used");
    // The same device asking again is told where it stands.
    assert_eq!(w.join(&phone, &used, &hpke).status, 202);

    // Raced: two devices with the same code, one after the other in one server: one winner.
    let raced = w.invite(&mac, 0, 12);
    let racers: Vec<DeviceKey> = (20..26).map(|s| DeviceKey::from_seed(&[s; 32])).collect();
    let answers: Vec<u16> = racers.iter().map(|k| w.join(k, &raced, &hpke).status).collect();
    assert_eq!(answers.iter().filter(|s| **s == 202).count(), 1, "{answers:?}");
    assert!(answers.iter().filter(|s| **s != 202).all(|s| *s == 409), "{answers:?}");

    // Guessed: wrong proofs; the fifth ends it, even for the right one after.
    let guessed = w.invite(&mac, 0, 13);
    let wrong = Invite { secret: [0; 16], ..guessed.clone() };
    for i in 1..invite::MISSES {
        assert_eq!(w.join(&stranger(), &wrong, &hpke).code(), "wrong-proof", "try {i}");
    }
    assert_eq!(w.join(&stranger(), &wrong, &hpke).code(), "dead");
    assert_eq!(w.join(&phone, &guessed, &hpke).code(), "dead");
    // An invite nobody made.
    let made_up = Invite { id: [0x77; 16], ..guessed };
    assert_eq!(w.join(&phone, &made_up, &hpke).code(), "not-found");
}

#[test]
fn only_the_inviting_device_sees_the_claim_and_confirms_it() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    let other = DeviceKey::from_seed(&[9; 32]);
    w.add(&mac, &other, 8);
    let invite = w.invite(&mac, 0, 14);
    assert_eq!(w.join(&phone, &invite, &[4; 32]).status, 202);
    let path = format!("/v1/invites/{}", b64(&invite.id));
    assert_eq!(w.send(&other, "GET", &path, b"", &[]).code(), "forbidden");
    let confirm = serde_json::to_vec(&api::Confirm { sealed: Some(b64(&[0; handover::SEALED_LEN])) }).unwrap();
    assert_eq!(w.send(&other, "POST", &format!("{path}/confirm"), &confirm, &[]).code(), "forbidden");
    // Until confirmed, the phone isn't a device and gets no key.
    assert_eq!(w.put(&phone, &format!("c/{H}"), b"x").code(), "unknown-device");
    let status = w.send(&phone, "GET", &format!("/v1/join/{}", b64(&invite.id)), b"", &[]).json();
    assert_eq!(status["state"], "pending");
    // Nobody else may ask after the phone's join.
    assert_eq!(w.send(&other, "GET", &format!("/v1/join/{}", b64(&invite.id)), b"", &[]).code(), "forbidden");
    // A device with the key joins with no key handed over; one without can't be confirmed so.
    let has_key = w.invite(&mac, invite::HAS_KEY, 15);
    let moving = DeviceKey::from_seed(&[10; 32]);
    assert_eq!(w.join(&moving, &has_key, &[4; 32]).status, 202);
    let none = serde_json::to_vec(&api::Confirm { sealed: None }).unwrap();
    assert_eq!(w.send(&mac, "POST", &format!("{path}/confirm"), &none, &[]).code(), "bad-request");
    let has_key_path = format!("/v1/invites/{}/confirm", b64(&has_key.id));
    assert_eq!(w.send(&mac, "POST", &has_key_path, &none, &[]).status, 200);
    assert_eq!(w.put(&moving, &format!("c/{H}"), b"x").status, 201);
}

#[test]
fn a_removed_device_is_refused_at_once_every_device_is_told_and_it_cant_come_back_as_itself() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    assert_eq!(w.put(&phone, &format!("m/{H2}/000000000001"), b"p").status, 201);

    // The phone removes the Mac: any device may remove any.
    let removed = w.send(&phone, "POST", &format!("/v1/devices/{}/remove", mac.id()), b"", &[]);
    assert_eq!(removed.status, 200, "{:?}", removed.json());
    let devices: api::Devices = serde_json::from_slice(&removed.body).unwrap();
    let gone = devices.devices.iter().find(|d| d.id == mac.id().to_string()).unwrap();
    assert_eq!(gone.removed, Some(api::Removal { at: w.now, by: phone.id().to_string() }));

    // At once, for everything.
    for answer in [
        w.put(&mac, &format!("c/{H}"), b"x"),
        w.send(&mac, "GET", "/v1/list?prefix=", b"", &[]),
        w.send(&mac, "GET", "/v1/devices", b"", &[]),
    ] {
        assert_eq!((answer.status, answer.code().as_str()), (403, "removed"));
        assert!(answer.json()["error"].as_str().unwrap().contains(&phone.id().to_string()));
    }
    // Told, and hung up on.
    let rung = w.rung.0.lock().unwrap().clone();
    assert!(rung.iter().any(|(e, _)| *e == Event::Removed { device: mac.id().to_string(), by: phone.id().to_string() }));
    assert_eq!(*w.rung.1.lock().unwrap(), vec![mac.id()]);
    // Removing again changes nothing; the removal stays the first one's.
    w.now += 5;
    let again: api::Devices = serde_json::from_slice(&w.send(&phone, "POST", &format!("/v1/devices/{}/remove", mac.id()), b"", &[]).body).unwrap();
    assert_eq!(again, devices);

    // Its key can't join again; a new key, invited, can.
    let invite = w.invite(&phone, 0, 30);
    assert_eq!(w.join(&mac, &invite, &[4; 32]).code(), "forbidden");
    let mac_again = DeviceKey::from_seed(&[11; 32]);
    assert_eq!(w.join(&mac_again, &invite, &[4; 32]).status, 202);

    // The removal is in the bucket: a server starting again knows it.
    let (registry, problems) = block_on(Registry::load(&w.bucket, w.now, 9)).unwrap();
    assert!(problems.is_empty());
    assert_eq!(registry.devices().devices.iter().filter(|d| d.removed.is_some()).count(), 1);
}

#[test]
fn a_listing_of_manifests_with_nothing_new_costs_the_bucket_nothing() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let first = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[]);
    assert_eq!(first.status, 200);
    let etag = first.header("ETag").unwrap().to_owned();
    let same = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &etag)]);
    assert_eq!(same.status, 304);
    // A manifest written: the generation moves, the writer is told the next one, the others
    // rung, not the writer.
    let wrote = w.put(&mac, &format!("m/{H}/000000000001"), b"m");
    let next = wrote.header(api::MANIFESTS).unwrap().to_owned();
    assert_eq!(api::Gen::parse(&etag).unwrap().next(), api::Gen::parse(&next).unwrap());
    let (last, except) = w.rung.0.lock().unwrap().last().cloned().unwrap();
    assert_eq!((last, except), (Event::Manifests { generation: next.clone(), by: mac.id().to_string() }, Some(mac.id())));
    let changed = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &etag)]);
    assert_eq!(changed.status, 200);
    assert_eq!(changed.json()["names"][0]["name"], format!("m/{H}/000000000001"));
    // Other prefixes are listed as asked, every time.
    assert_eq!(w.send(&phone, "GET", "/v1/list?prefix=c/", b"", &[("If-None-Match", &next)]).status, 200);
}

#[test]
fn manifests_written_or_removed_straight_in_the_bucket_are_listed_once_a_look_is_due() {
    use pile_server::control::BUCKET_CHECK;
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let mine = format!("m/{H}/000000000001");
    assert_eq!(w.put(&mac, &mine, b"m").status, 201);
    let mut etag = String::new();
    assert_eq!(w.look(&phone, &mut etag), Some(vec![mine.clone()]));
    let rung_before = w.rung.0.lock().unwrap().len();

    // A device still on a bucket connection writes straight to the bucket: the server isn't
    // told. Within BUCKET_CHECK of its last look the server answers from what it knows.
    let theirs = format!("m/{H2}/000000000001");
    assert!(block_on(pile_server::put_note(&w.bucket, &theirs, b"straight".to_vec())).unwrap());
    w.now += BUCKET_CHECK - 1;
    assert_eq!(w.look(&phone, &mut etag), None);
    // Once a look is due, the listing that would answer 304 has it look: the generation moves,
    // the listing is whole, and every device but the one listing is rung, by the bucket.
    w.now += 1;
    let before = etag.clone();
    assert_eq!(w.look(&phone, &mut etag), Some(vec![mine.clone(), theirs.clone()]));
    assert_eq!(api::Gen::parse(&etag), api::Gen::parse(&before).map(|g| g.next()));
    let generation = etag.trim_matches('"').to_owned();
    assert_eq!(w.rung_since(rung_before), vec![(Event::Manifests { generation, by: api::BY_BUCKET.into() }, Some(phone.id()))]);
    // Nothing new is nothing new again, and a look that finds the bucket as known moves
    // nothing and rings nobody.
    assert_eq!(w.look(&phone, &mut etag), None);
    w.now += BUCKET_CHECK;
    assert_eq!(w.look(&phone, &mut etag), None);
    assert_eq!(w.rung_since(rung_before).len(), 1);

    // The Mac, on the server, sees it too: its ETag is older, so it lists whole.
    let mut mac_etag = before;
    assert_eq!(w.look(&mac, &mut mac_etag), Some(vec![mine.clone(), theirs.clone()]));

    // A removal straight in the bucket: the same.
    block_on(pile_server::Bucket::delete(&*w.bucket, &mine)).unwrap();
    assert_eq!(w.look(&phone, &mut etag), None, "no look is due yet");
    w.now += BUCKET_CHECK;
    assert_eq!(w.look(&phone, &mut etag), Some(vec![theirs.clone()]));
    assert_eq!(w.look(&mac, &mut mac_etag), Some(vec![theirs]));
    assert_eq!(w.look(&mac, &mut mac_etag), None);
}

#[test]
fn writing_through_the_server_moves_the_generation_once_and_its_looks_find_nothing_new() {
    use pile_server::control::{BUCKET_CHECK, Change, PENDING_GRACE};
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let mut etag = String::new();
    w.look(&phone, &mut etag);
    // A write and a removal through the server, each answered with its generation: what the
    // server knows of the bucket takes them, so its looks after find nothing to move for.
    let one = format!("m/{H}/000000000001");
    let two = format!("m/{H}/000000000002");
    assert_eq!(w.put(&mac, &one, b"m1").status, 201);
    assert_eq!(w.put(&mac, &two, b"m2").status, 201);
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/{one}"), b"", &[]).status, 204);
    assert_eq!(w.look(&phone, &mut etag), Some(vec![two.clone()]));
    w.now += BUCKET_CHECK;
    assert_eq!(w.look(&phone, &mut etag), None);
    // A write whose end was lost, finished past the grace once the bucket shows it: known too.
    let three = format!("m/{H}/000000000003");
    w.begin(&mac, &three, Change::Write);
    assert!(block_on(pile_server::put_note(&w.bucket, &three, b"m3".to_vec())).unwrap());
    w.now += PENDING_GRACE.max(BUCKET_CHECK) + 1;
    assert_eq!(w.look(&phone, &mut etag), Some(vec![two.clone(), three.clone()]));
    w.now += BUCKET_CHECK;
    assert_eq!(w.look(&phone, &mut etag), None);
    // A fresh instance lists `m/` as it loads: it knows the bucket, so its first look moves
    // nothing (its new epoch has every device list once, whole).
    let notes = block_on(w.server.control.notes());
    let (control, _) = block_on(LocalControl::load_reconciled(w.bucket.clone(), w.rung.clone(), w.now, 2, notes)).unwrap();
    w.server.control = control;
    assert_eq!(w.look(&phone, &mut etag), Some(vec![two, three]));
    w.now += BUCKET_CHECK;
    assert_eq!(w.look(&phone, &mut etag), None);
}

#[test]
fn a_listing_comes_in_pages() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    for i in 0..1203u32 {
        assert_eq!(w.put(&mac, &format!("c/{:032x}", i), b"x").status, 201);
    }
    let mut names = Vec::new();
    let mut target = "/v1/list?prefix=c/".to_owned();
    loop {
        let page: api::ListPage = serde_json::from_slice(&w.send(&mac, "GET", &target, b"", &[]).body).unwrap();
        names.extend(page.names.into_iter().map(|l| l.name));
        match page.next {
            Some(next) => target = format!("/v1/list?prefix=c/&after={next}"),
            None => break,
        }
    }
    assert_eq!(names.len(), 1203);
    assert!(names.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn a_manifest_change_whose_end_was_lost_keeps_listings_honest_and_is_finished_after_the_grace() {
    use pile_server::control::{Change, PENDING_GRACE};
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    assert_eq!(w.put(&mac, &format!("m/{H}/000000000001"), b"m1").status, 201);
    let etag = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[]).header("ETag").unwrap().to_owned();
    // The Mac's next write is begun and lands in the bucket, and then its request is dropped
    // (the client hung up): the generation never hears of it.
    let name = format!("m/{H}/000000000002");
    w.begin(&mac, &name, Change::Write);
    assert!(block_on(pile_server::put_note(&w.bucket, &name, b"m2".to_vec())).unwrap());
    let rung_before = w.rung.0.lock().unwrap().len();

    // While it's pending, a listing with the last ETag isn't told "nothing new".
    let listed = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &etag)]);
    assert_eq!(listed.status, 200);
    assert_eq!(listed.json()["names"][1]["name"], name);
    w.now += PENDING_GRACE;
    assert_eq!(w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &etag)]).status, 200);

    // Past the grace the bucket shows it, so it's finished as if the write had answered: the
    // generation moves on and the others are rung.
    w.now += 1;
    let after = w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &etag)]);
    assert_eq!(after.status, 200);
    let next = after.header("ETag").unwrap().to_owned();
    assert_eq!(api::Gen::parse(&next), api::Gen::parse(&etag).map(|g| g.next()));
    let rung = w.rung.0.lock().unwrap()[rung_before..].to_vec();
    assert_eq!(rung, vec![(Event::Manifests { generation: next.trim_matches('"').to_owned(), by: mac.id().to_string() }, Some(mac.id()))]);
    // And nothing new is nothing new again.
    assert_eq!(w.send(&phone, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &next)]).status, 304);
}

#[test]
fn a_manifest_change_still_on_its_way_is_not_finished_before_the_bucket_shows_it() {
    use pile_server::control::{Change, PENDING_GRACE};
    // Two ways a change used to be finished before its write landed: an upload slower than the
    // grace, and a fresh control plane (a new Durable Object instance) taking over a change
    // its last instance stored as pending. Either way, the phone lists between, the write
    // lands, its end is lost, and the phone must not be told "nothing new" while it lacks it.
    for fresh_instance in [false, true] {
        let (mac, phone) = (mac(), phone());
        let mut w = World::with_first(&mac);
        w.add(&mac, &phone, 7);
        assert_eq!(w.put(&mac, &format!("m/{H}/000000000001"), b"m1").status, 201);
        let mut etag = String::new();
        assert!(w.look(&phone, &mut etag).is_some());
        let rung_before = w.rung.0.lock().unwrap().len();

        let name = format!("m/{H}/000000000002");
        w.begin(&mac, &name, Change::Write);
        if fresh_instance {
            let pending = w.server.control.pending();
            let notes = block_on(w.server.control.notes());
            let (control, _) = block_on(LocalControl::load_reconciled(w.bucket.clone(), w.rung.clone(), w.now, 2, notes)).unwrap();
            control.restore_pending(pending);
            w.server.control = control;
        } else {
            w.now += PENDING_GRACE + 1;
        }
        // The phone looks while the body is still on its way: nothing new is listed yet.
        let seen = w.look(&phone, &mut etag).expect("a change is pending: no 304");
        assert!(!seen.contains(&name));
        // The write lands, and its end is lost.
        assert!(block_on(pile_server::put_note(&w.bucket, &name, b"m2".to_vec())).unwrap());
        let seen = w.look(&phone, &mut etag);
        assert!(seen.is_some_and(|n| n.contains(&name)), "fresh instance: {fresh_instance}: the phone was told nothing new");

        // Past the grace the bucket shows it, so it's finished: the generation moves on, the
        // others are rung once, and nothing new is nothing new again.
        w.now += PENDING_GRACE + 1;
        assert!(w.look(&phone, &mut etag).is_some_and(|n| n.contains(&name)));
        let generation = etag.trim_matches('"').to_owned();
        assert_eq!(w.rung_since(rung_before), vec![(Event::Manifests { generation, by: mac.id().to_string() }, Some(mac.id()))]);
        assert_eq!(w.look(&phone, &mut etag), None);
    }
}

#[test]
fn a_write_whose_end_was_lost_and_whose_device_removed_it_in_the_bucket_is_finished() {
    use pile_server::control::{BUCKET_CHECK, Change, PENDING_GRACE};
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let mut etag = String::new();
    w.look(&phone, &mut etag);
    // The Mac's write lands and its end is lost; then the Mac, back on its bucket connection,
    // writes its next manifest and removes that one, straight in the bucket.
    let (two, three) = (format!("m/{H}/000000000002"), format!("m/{H}/000000000003"));
    w.begin(&mac, &two, Change::Write);
    assert!(block_on(pile_server::put_note(&w.bucket, &two, b"m2".to_vec())).unwrap());
    assert!(block_on(pile_server::put_note(&w.bucket, &three, b"m3".to_vec())).unwrap());
    block_on(pile_server::Bucket::delete(&*w.bucket, &two)).unwrap();
    assert_eq!(w.look(&phone, &mut etag), Some(vec![three.clone()]), "pending: listed in full");
    // Past the grace the bucket never shows it again, but it holds a later manifest under its
    // prefix: the write is over, so it's finished, not left costing every listing its 304.
    w.now += PENDING_GRACE.max(BUCKET_CHECK) + 1;
    assert_eq!(w.look(&phone, &mut etag), Some(vec![three.clone()]));
    // The next look learns what went straight to the bucket (one more listing), then 304s.
    assert_eq!(w.look(&phone, &mut etag), Some(vec![three]));
    assert_eq!(w.look(&phone, &mut etag), None);
}

#[test]
fn a_stale_change_waits_for_the_bucket_to_show_it_done() {
    use pile_server::control::{Change, PENDING_GRACE};
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let old = format!("m/{H}/000000000001");
    assert_eq!(w.put(&mac, &old, b"m1").status, 201);
    let mut etag = String::new();
    assert!(w.look(&phone, &mut etag).is_some());
    let rung_before = w.rung.0.lock().unwrap().len();

    // A removal whose delete hasn't reached the bucket past the grace stays pending.
    w.begin(&mac, &old, Change::Removal);
    w.now += PENDING_GRACE + 1;
    assert!(w.look(&phone, &mut etag).is_some_and(|n| n.contains(&old)));
    // It lands, its end lost: listed gone at once, and finished (unrung, as a removal is)
    // once the bucket shows it, a grace after it was last asked.
    block_on(pile_server::Bucket::delete(&*w.bucket, &old)).unwrap();
    assert_eq!(w.look(&phone, &mut etag), Some(vec![]));
    w.now += PENDING_GRACE + 1;
    let before = etag.clone();
    assert_eq!(w.look(&phone, &mut etag), Some(vec![]));
    assert_eq!(api::Gen::parse(&etag), api::Gen::parse(&before).map(|g| g.next()));
    assert_eq!(w.look(&phone, &mut etag), None);

    // A write whose request died before the bucket took it: never shown, so never finished
    // on time alone. Listings answer in full until it's sent again, which ends it.
    let name = format!("m/{H}/000000000002");
    w.begin(&mac, &name, Change::Write);
    for _ in 0..3 {
        w.now += PENDING_GRACE + 1;
        assert_eq!(w.look(&phone, &mut etag), Some(vec![]));
    }
    assert_eq!(w.put(&mac, &name, b"m2").status, 201);
    assert_eq!(w.look(&phone, &mut etag), Some(vec![name.clone()]));
    assert_eq!(w.look(&phone, &mut etag), None);
    let rung: Vec<_> = w.rung_since(rung_before).into_iter().map(|(e, _)| e).collect();
    assert_eq!(rung.len(), 1, "only the write that landed rang: {rung:?}");
}

#[test]
fn a_manifest_write_that_was_refused_still_finishes_its_change() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let name = format!("m/{H}/000000000001");
    assert_eq!(w.put(&mac, &name, b"m1").status, 201);
    let etag = w.send(&mac, "GET", "/v1/list?prefix=m/", b"", &[]).header("ETag").unwrap().to_owned();
    // The same name again: taken. Nothing is pending after it, so listings go back to 304.
    assert_eq!(w.put(&mac, &name, b"again").status, 412);
    let now = w.send(&mac, "GET", "/v1/list?prefix=m/", b"", &[]).header("ETag").unwrap().to_owned();
    assert_eq!(w.send(&mac, "GET", "/v1/list?prefix=m/", b"", &[("If-None-Match", &now)]).status, 304);
    assert_ne!(now, etag, "a refused write moves the generation: harmless, one listing");
}

#[test]
fn a_listing_never_names_the_servers_notes_not_even_in_its_cursor() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    // Pages end inside `s/`, and one page is all `s/`; a name past `s/` is still listed.
    for i in 0..998u32 {
        assert_eq!(w.put(&mac, &format!("c/{:032x}", i), b"x").status, 201);
    }
    for i in 0..1500u32 {
        assert!(block_on(pile_server::put_note(&w.bucket, &format!("s/x/{i:05}.json"), b"{}".to_vec())).unwrap());
    }
    assert!(block_on(pile_server::put_note(&w.bucket, "t/past", b"x".to_vec())).unwrap());
    let mut names = Vec::new();
    let mut target = "/v1/list?prefix=".to_owned();
    loop {
        let page: api::ListPage = serde_json::from_slice(&w.send(&mac, "GET", &target, b"", &[]).body).unwrap();
        names.extend(page.names.into_iter().map(|l| l.name));
        match page.next {
            Some(next) => {
                assert!(!next.starts_with("s/"), "the cursor names a note: {next}");
                target = format!("/v1/list?prefix=&after={next}");
            }
            None => break,
        }
    }
    assert!(names.iter().all(|n| !n.starts_with("s/")));
    assert_eq!(names.len(), 999, "the chunks and t/past");
    assert_eq!(names.last().map(String::as_str), Some("t/past"));
    // A cursor inside `s/` (one this server never gave) starts past it.
    let page: api::ListPage = serde_json::from_slice(&w.send(&mac, "GET", "/v1/list?prefix=&after=s/x/00001.json", b"", &[]).body).unwrap();
    assert_eq!(page.names.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["t/past"]);
}

#[test]
fn a_join_with_an_invite_nobody_made_doesnt_spend_the_requests_nonce() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    let invite = w.invite(&mac, 0, 7);
    let made_up = Invite { id: [0x77; 16], ..invite.clone() };
    assert_eq!(w.join(&phone, &made_up, &[4; 32]).code(), "not-found");
    // The same key and nonce, for the invite that is: the server kept nothing of the first.
    w.nonce -= 1;
    assert_eq!(w.join(&phone, &invite, &[4; 32]).status, 202);
}

#[test]
fn a_fresh_control_plane_takes_the_bucket_s_notes_over_its_own_copy() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    // A copy kept before the phone was removed: the removal is only in the bucket.
    let copy = block_on(w.server.control.notes());
    assert_eq!(w.send(&mac, "POST", &format!("/v1/devices/{}/remove", phone.id()), b"", &[]).status, 200);
    // And a note the copy has that the bucket never got: it was never written.
    let mut known = copy;
    known.push((format!("s/r/{}.json", mac.id()), br#"{"by":"x","at":1}"#.to_vec()));

    let (control, problems) = block_on(LocalControl::load_reconciled(w.bucket.clone(), Rung::default(), w.now, 2, known)).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert!(!block_on(control.is_active(phone.id())), "the removal in the bucket holds");
    assert!(block_on(control.is_active(mac.id())), "a note the bucket doesn't have isn't the registry's");
}

/// `docs/research/server-cpu.md` §5: the server checks a request once its body has arrived.
#[test]
fn a_32_mib_chunk_signed_270_s_before_it_reached_the_server_lands() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let body = vec![0x42u8; 32 << 20];
    let slow = w.signed_request(&mac, "PUT", &format!("/v1/o/c/{H}"), &body, &[("If-None-Match", "*")], w.now - 270);
    let again = Request { method: slow.method.clone(), target: slow.target.clone(), headers: slow.headers.clone(), body: body.clone() };
    assert_eq!(w.raw(slow).status, 201);
    assert_eq!(w.bucket.contents().iter().find(|(n, _)| *n == format!("c/{H}")).map(|(_, b)| b.len()), Some(32 << 20));
    // Sent again (a replay, or a retry whose answer was lost): the name is taken.
    assert_eq!(w.raw(again).status, 412);
    // The window is the upload's at 16 KB/s, no more: 2,217 s for 32 MiB.
    let too_old = w.signed_request(&mac, "PUT", &format!("/v1/o/c/{H2}"), &body, &[("If-None-Match", "*")], w.now - 2218);
    assert_eq!(w.raw(too_old).code(), "stale");
    let just = w.signed_request(&mac, "PUT", &format!("/v1/o/c/{H2}"), &body, &[("If-None-Match", "*")], w.now - 2217);
    assert_eq!(w.raw(just).status, 201);
    // A small write-once write gets the skew and no more; a manifest's write, strict, too.
    let small = w.signed_request(&mac, "PUT", &format!("/v1/o/o/{H}"), b"o", &[("If-None-Match", "*")], w.now - 121);
    assert_eq!(w.raw(small).code(), "stale");
    let manifest = w.signed_request(&mac, "PUT", &format!("/v1/o/m/{H}/1"), &body[..1 << 20], &[("If-None-Match", "*")], w.now - 200);
    assert_eq!(w.raw(manifest).code(), "stale");
}

#[test]
fn a_removed_devices_slow_upload_is_refused_however_young_its_window() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let body = vec![0x17u8; 4 << 20];
    // Signed while the phone was the pile's, arriving after its removal.
    let slow = w.signed_request(&phone, "PUT", &format!("/v1/o/c/{H}"), &body, &[("If-None-Match", "*")], w.now - 60);
    assert_eq!(w.send(&mac, "POST", &format!("/v1/devices/{}/remove", phone.id()), b"", &[]).status, 200);
    assert_eq!(w.raw(slow).code(), "removed");
    assert!(w.bucket.contents().iter().all(|(n, _)| *n != format!("c/{H}")));
}

/// The wake floor (`docs/research/server-cpu.md` §5): a Durable Object woken by a request knew
/// no nonces and took nothing signed more than `GRACE` (2 s) before it woke. The nonces are now
/// stored before each answer and taken back at the wake.
#[test]
fn a_request_signed_just_before_a_wake_is_taken_and_one_taken_before_it_is_not() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    // As the Durable Object starts: nothing stored yet, the floor of its start.
    block_on(w.server.control.resume_replay(w.now - pile_protocol::replay::GRACE, &[]));
    let (mut stored, mut floor) = (Vec::new(), i64::MAX);
    let before = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now);
    let before_again = Request { method: before.method.clone(), target: before.target.clone(), headers: before.headers.clone(), body: vec![] };
    let manifest = format!("m/{H}/000000000001");
    let put = w.signed_request(&mac, "PUT", &format!("/v1/o/{manifest}"), b"m", &[("If-None-Match", "*")], w.now);
    let put_again = Request { method: put.method.clone(), target: put.target.clone(), headers: put.headers.clone(), body: b"m".to_vec() };
    assert_eq!(w.raw(before).status, 200);
    assert_eq!(w.raw(put).status, 201);
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/{manifest}"), b"", &[]).status, 204);
    // Signed, then held up on a slow network while the object is evicted; it wakes the object.
    w.now += 30;
    let held = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now - 30);
    w.wake(&mut stored, &mut floor);
    assert_eq!(w.raw(held).status, 200, "signed 30 s before the wake, inside the window: taken");
    // What the object before took is refused by the woken one: the removed manifest stays removed.
    assert_eq!(w.raw(before_again).code(), "replayed");
    assert_eq!(w.raw(put_again).code(), "replayed");
    assert!(w.bucket.contents().iter().all(|(n, _)| *n != manifest));
    // And across a second wake, the first's and the second's.
    let second = w.signed_request(&mac, "GET", "/v1/devices", b"", &[], w.now);
    let second_again = Request { method: second.method.clone(), target: second.target.clone(), headers: second.headers.clone(), body: vec![] };
    assert_eq!(w.raw(second).status, 200);
    w.now += 5;
    w.wake(&mut stored, &mut floor);
    assert_eq!(w.raw(second_again).code(), "replayed");
}

const SHARE: &str = "abcdefghijklmnopqrstuvwxyz";

#[test]
fn a_shared_page_is_served_to_anyone_with_its_headers_and_nothing_else_is() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let image = format!("{H}.png");
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/{image}"), b"png bytes").status, 201);
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/index.html"), b"<p>hello</p>").status, 201);
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/manifest.json"), b"{}").status, 201);
    assert_eq!(w.put(&mac, &format!("c/{H}"), b"sealed").status, 201);

    let page = w.public("GET", &format!("/p/{SHARE}/"), &[]);
    assert_eq!((page.status, page.body.as_slice()), (200, &b"<p>hello</p>"[..]));
    assert_eq!(page.header("Content-Type"), Some("text/html; charset=utf-8"));
    assert_eq!(page.header("X-Robots-Tag"), Some("noindex"));
    assert_eq!(page.header("Cache-Control"), Some("no-cache"));
    assert_eq!(page.header("Referrer-Policy"), Some("no-referrer"));
    assert_eq!(page.header("X-Content-Type-Options"), Some("nosniff"));
    assert!(page.header("Content-Security-Policy").is_some_and(|c| c.starts_with("default-src 'none'")));
    let png = w.public("GET", &format!("/p/{SHARE}/{image}"), &[]);
    assert_eq!((png.status, png.header("Content-Type")), (200, Some("image/png")));
    // Asked again with its ETag: 304, no body. HEAD: the headers alone.
    let etag = page.header("ETag").unwrap().to_owned();
    let again = w.public("GET", &format!("/p/{SHARE}/index.html"), &[("If-None-Match", &etag)]);
    assert_eq!((again.status, again.body.len()), (304, 0));
    let head = w.public("HEAD", &format!("/p/{SHARE}/"), &[]);
    assert_eq!((head.status, head.body.len(), head.header("Content-Length")), (200, 0, Some("12")));
    let dir = w.public("GET", &format!("/p/{SHARE}"), &[]);
    assert_eq!((dir.status, dir.header("Location")), (301, Some(&*format!("/p/{SHARE}/"))));

    // Nothing but a page and its images, whatever the path says.
    for private in [
        format!("/p/{SHARE}/manifest.json"),
        format!("/p/{SHARE}/indexable"),
        format!("/p/{SHARE}/gone"),
        format!("/p/{SHARE}/../../v1/o/c/{H}"),
        format!("/p/{SHARE}/%2e%2e/c/{H}"),
        format!("/p/x/c/{H}"),
        format!("/p/{SHARE}x/index.html"),
        "/p/s/d/x.json".into(),
    ] {
        let a = w.public("GET", &private, &[]);
        assert_eq!((a.status, a.body.as_slice()), (404, &b"This page isn't shared.\n"[..]), "{private}");
    }
    for refused in [("PUT", format!("/p/{SHARE}/index.html")), ("DELETE", format!("/p/{SHARE}/index.html")), ("GET", format!("/v1/o/c/{H}"))] {
        assert!(w.public(refused.0, &refused.1, &[]).status >= 400, "{refused:?}");
    }
    // A device reads a share's files like any name.
    assert_eq!(w.send(&mac, "GET", &format!("/v1/o/p/{SHARE}/manifest.json"), b"", &[]).body, b"{}");
}

#[test]
fn a_share_may_be_indexed_its_page_replaced_and_its_images_never() {
    let mac = mac();
    let mut w = World::with_first(&mac);
    let page = format!("p/{SHARE}/index.html");
    assert_eq!(w.put(&mac, &page, b"one").status, 201);
    // Indexing allowed: the flag's there.
    assert_eq!(w.send(&mac, "PUT", &format!("/v1/o/p/{SHARE}/indexable"), b"", &[]).status, 201);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/"), &[]).header("X-Robots-Tag"), None);
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/p/{SHARE}/indexable"), b"", &[]).status, 204);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/"), &[]).header("X-Robots-Tag"), Some("noindex"));
    // The page written over, in one request (no If-None-Match); write-once, refused.
    assert_eq!(w.put(&mac, &page, b"two").status, 412);
    assert_eq!(w.send(&mac, "PUT", &format!("/v1/o/{page}"), b"two", &[]).status, 201);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/"), &[]).body, b"two");
    // Images, chunks and the tombstone are never written over.
    let image = format!("p/{SHARE}/{H}.jpg");
    assert_eq!(w.put(&mac, &image, b"jpg").status, 201);
    assert_eq!(w.send(&mac, "PUT", &format!("/v1/o/{image}"), b"other", &[]).code(), "bad-request");
    assert_eq!(w.send(&mac, "PUT", &format!("/v1/o/c/{H}"), b"x", &[]).code(), "bad-request");
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/gone"), b"").code(), "forbidden");
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/other.html"), b"x").code(), "forbidden");
    // At most 8 MiB a file.
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/{H2}.png"), &vec![0; (8 << 20) + 1]).code(), "too-large");
}

#[test]
fn a_share_taken_down_is_never_served_again() {
    let (mac, phone) = (mac(), phone());
    let mut w = World::with_first(&mac);
    w.add(&mac, &phone, 7);
    let image = format!("p/{SHARE}/{H}.gif");
    assert_eq!(w.put(&mac, &format!("p/{SHARE}/index.html"), b"page").status, 201);
    assert_eq!(w.put(&mac, &image, b"gif").status, 201);
    // An image write signed before the takedown, still on its way.
    let late = w.signed_request(&mac, "PUT", &format!("/v1/o/p/{SHARE}/{H2}.gif"), b"late", &[("If-None-Match", "*")], w.now);
    let page_again = w.signed_request(&mac, "PUT", &format!("/v1/o/p/{SHARE}/index.html"), b"again", &[], w.now);

    // Any of the pile's devices takes it down: 404 at once, everything but the tombstone gone.
    assert_eq!(w.send(&phone, "DELETE", &format!("/v1/shares/{SHARE}"), b"", &[]).status, 204);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/"), &[]).status, 404);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/{H}.gif"), &[]).status, 404);
    let left: Vec<String> = w.bucket.contents().into_iter().map(|(n, _)| n).filter(|n| n.starts_with("p/")).collect();
    assert_eq!(left, [format!("p/{SHARE}/gone")]);
    // The late write lands, and the page is even written again: still nothing served.
    assert_eq!(w.raw(late).status, 201);
    assert_eq!(w.raw(page_again).status, 201);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/"), &[]).status, 404);
    assert_eq!(w.public("GET", &format!("/p/{SHARE}/{H2}.gif"), &[]).status, 404);
    // The tombstone can't be removed; taking it down again cleans up what landed.
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/o/p/{SHARE}/gone"), b"", &[]).code(), "forbidden");
    assert_eq!(w.send(&mac, "DELETE", &format!("/v1/shares/{SHARE}"), b"", &[]).status, 204);
    let left: Vec<String> = w.bucket.contents().into_iter().map(|(n, _)| n).filter(|n| n.starts_with("p/")).collect();
    assert_eq!(left, [format!("p/{SHARE}/gone")]);
    // Only the pile's devices, and only a share's id.
    assert_eq!(w.send(&stranger(), "DELETE", &format!("/v1/shares/{SHARE}"), b"", &[]).code(), "unknown-device");
    assert_eq!(w.send(&mac, "DELETE", "/v1/shares/../c", b"", &[]).status, 404);
    assert_eq!(w.send(&mac, "DELETE", "/v1/shares/ABC", b"", &[]).code(), "bad-request");
}
