//! Sync through pile's own server (`docs/research/sync-server.md` §9, tests): the native
//! server over a temp folder on a random port of 127.0.0.1, each device a `ServerStore` of its
//! own, signing with its own key. The scenario every store carries (`common::travels`), three
//! devices, joining by invite, removal, a request sent again, the doorbell, faults on the way,
//! and what it all costs in requests (the request budget).

mod common;

use std::io;
use std::time::{Duration, Instant};

use common::{Device, MAC, PHONE, files};
use pile_protocol::api::Event;
use pile_protocol::device::DeviceKey;
use pile_protocol::invite::{self, Invite};
use pile_protocol::{request, sha256};
use pile_server_native::{Options, Running, Tally};
use pile_sync::server::{Doorbell, ServerStore};
use pile_sync::{FolderStore, Keys, Store, Sync};

const WAIT: Duration = common::JOIN_WAIT;

/// A pile's server over a folder, with its first device joined by the setup code.
struct Pile {
    dir: tempfile::TempDir,
    server: Running,
    master: [u8; 32],
    keys: Keys,
    first: ServerStore,
}

impl Pile {
    fn new() -> Pile {
        let dir = tempfile::tempdir().unwrap();
        let master = [0x42; 32];
        let (server, mut stores) = common::server_with(dir.path(), &master, 1);
        Pile { dir, server, master, keys: Keys::new(&master), first: stores.remove(0) }
    }

    /// A device `by` invites, joined and confirmed, with the key handed over.
    fn add(&self, by: &ServerStore, name: &str) -> ServerStore {
        self.add_key(by, name, DeviceKey::generate().unwrap())
    }

    /// `add`, the new device signing with `key`.
    fn add_key(&self, by: &ServerStore, name: &str, key: DeviceKey) -> ServerStore {
        common::invited(by, name, key, &self.master)
    }

    /// Every object's bytes, as the bucket (the server's folder) holds them.
    fn seen(&self) -> Vec<Vec<u8>> {
        files(self.dir.path()).into_iter().map(|p| std::fs::read(p).unwrap()).collect()
    }

    fn counts(&self) -> Tally {
        self.server.counts()
    }
}

#[test]
fn a_pile_travels_between_two_devices_through_the_server_and_its_bucket_reads_as_noise() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    common::travels_between(&pile.first, &phone, &pile.keys, || pile.seen());
    // The bucket is the format every device writes: a device can always read it without the
    // server (a folder here, as `FolderStore`).
    let plain = FolderStore::new(pile.dir.path());
    assert!(pile_sync::connection::opens_pile(&plain, &pile.keys).unwrap());
    // The server's own notes hold public keys, times and sealed names: nothing of the pile, and
    // not the device's name in the clear.
    for (name, bytes) in files(pile.dir.path()).into_iter().map(|p| (p.clone(), std::fs::read(p).unwrap())) {
        assert!(!bytes.windows(6).any(|w| w == b"iPhone"), "{} names the device", name.display());
    }
}

/// The space a pile takes, from the server's listing alone: what devices wrote, a large object
/// too, and none of the server's own notes.
#[test]
fn usage_through_the_server_is_what_devices_wrote() {
    let pile = Pile::new();
    let h = "0123456789abcdef0123456789abcdef";
    let large = vec![7u8; (4 << 20) + 17];
    assert!(pile.first.put_new(&format!("o/{h}"), &large).unwrap());
    assert!(pile.first.put_new(&format!("c/{h}"), b"chunk").unwrap());
    let before = pile.counts();
    assert_eq!(
        pile_sync::usage(&pile.first).unwrap(),
        pile_sync::Usage { bytes: large.len() as u64 + 5, objects: 2 }
    );
    assert_eq!(pile.counts().bucket_gets, before.bucket_gets, "no object is read for it");
}

#[test]
fn three_devices_write_and_agree_through_the_server() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    // The phone invites the iPad: any device can.
    let ipad = pile.add(&phone, "iPad");
    let devices: Vec<(Device, &ServerStore)> = vec![
        (Device::new(MAC, "Mac"), &pile.first),
        (Device::new(PHONE, "iPhone"), &phone),
        (Device::new("01JA00000000000000000000CC", "iPad"), &ipad),
    ];
    for (i, (device, _)) in devices.iter().enumerate() {
        device.write("shared.md", |_| String::new());
        device.write(&format!("own-{i}.md"), |_| format!("{} alone\n", device.name));
    }
    for round in 0..3 {
        for (i, (device, store)) in devices.iter().enumerate() {
            if round == 0 {
                device.write("shared.md", |b| format!("{b}{} was here\n", device.name));
            }
            let _ = i;
            device.sync(*store, &pile.keys);
        }
    }
    let text = devices[0].0.read("shared.md").unwrap();
    for (device, _) in &devices {
        assert_eq!(device.read("shared.md").as_deref(), Some(&*text), "{}", device.name);
        for i in 0..3 {
            assert!(device.read(&format!("own-{i}.md")).is_some(), "{} has own-{i}", device.name);
        }
    }
    for name in ["Mac", "iPhone", "iPad"] {
        assert!(text.contains(&format!("{name} was here")), "{text}");
    }
    // Each device's name, as the others read it from the server's list.
    let names: Vec<Option<String>> =
        pile.first.devices().unwrap().devices.iter().map(|d| ServerStore::device_name(&pile.keys, d)).collect();
    assert!(names.contains(&Some("iPad".into())) && names.contains(&Some("iPhone".into())), "{names:?}");
}

#[test]
fn an_invite_is_used_once_and_an_expired_raced_or_guessed_one_is_refused() {
    let pile = Pile::new();
    let invitation = pile.first.invite(false, "iPhone", &pile.keys).unwrap();

    // Raced: two phones with the same code at once. One wins; the other is told it's used.
    let results: Vec<io::Result<(ServerStore, Option<[u8; 32]>)>> = std::thread::scope(|s| {
        let racers: Vec<_> = (0..2)
            .map(|_| s.spawn(|| ServerStore::join(&invitation.invite, DeviceKey::generate().unwrap(), WAIT, |_| {})))
            .collect();
        pile.first.confirm(&invitation, Some(&pile.master), WAIT, |_| true).unwrap();
        racers.into_iter().map(|r| r.join().unwrap()).collect()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    let lost = results.iter().find_map(|r| r.as_ref().err()).unwrap();
    assert!(lost.to_string().contains("used"), "{lost}");
    // Used: a third, later, too.
    let late = ServerStore::join(&invitation.invite, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap_err();
    assert!(late.to_string().contains("used"), "{late}");

    // Guessed: the right id with a made-up secret, until the invite dies.
    let guessed = pile.first.invite(false, "iPad", &pile.keys).unwrap();
    let wrong = Invite { secret: [7; 16], ..guessed.invite.clone() };
    for _ in 1..invite::MISSES {
        let e = ServerStore::join(&wrong, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap_err();
        assert!(e.to_string().contains("wrong-proof"), "{e}");
    }
    let e = ServerStore::join(&wrong, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap_err();
    assert!(e.to_string().contains("dead"), "{e}");
    let e = ServerStore::join(&guessed.invite, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap_err();
    assert!(e.to_string().contains("dead"), "the right code after: {e}");

    // Expired: ten minutes on, nobody joins.
    let expired = pile.first.invite(false, "Watch", &pile.keys).unwrap();
    pile.server.started.clock.advance(invite::LIFETIME + 1);
    let e = ServerStore::join(&expired.invite, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap_err();
    assert!(e.to_string().contains("expired"), "{e}");
}

#[test]
fn a_device_moving_to_the_server_joins_with_the_key_it_has_and_nothing_is_handed_over() {
    let pile = Pile::new();
    let invitation = pile.first.invite(true, "iPhone", &pile.keys).unwrap();
    let (store, key) = std::thread::scope(|s| {
        let joining = s.spawn(|| ServerStore::join(&invitation.invite, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap());
        pile.first.confirm(&invitation, None, WAIT, |_| true).unwrap();
        joining.join().unwrap()
    });
    assert_eq!(key, None);
    assert!(store.put_new("c/0123456789abcdef0123456789abcdef", b"x").unwrap());
}

#[test]
fn a_device_whose_comparison_code_doesnt_match_is_not_confirmed_and_gets_no_key() {
    let pile = Pile::new();
    let invitation = pile.first.invite(false, "iPhone", &pile.keys).unwrap();
    let (shown, seen) = std::sync::mpsc::channel();
    let (joined, confirmed) = std::thread::scope(|s| {
        let joining = s.spawn(|| {
            ServerStore::join(&invitation.invite, DeviceKey::generate().unwrap(), Duration::from_secs(2), |code| {
                shown.send(code.to_owned()).unwrap()
            })
        });
        // The person sees a different code on the phone than on this device, and says no.
        let confirmed = pile.first.confirm(&invitation, Some(&pile.master), WAIT, |code| {
            let on_the_phone = seen.recv_timeout(WAIT).unwrap();
            assert_eq!(on_the_phone, code, "both devices work the code out alike");
            false
        });
        (joining.join().unwrap(), confirmed)
    });
    let refused = confirmed.unwrap_err();
    assert!(refused.to_string().contains("not confirmed"), "{refused}");
    let waited = joined.unwrap_err();
    assert_eq!(waited.kind(), io::ErrorKind::TimedOut, "{waited}");
    // The invite is claimed and unconfirmed: the phone isn't a device.
    let devices = pile.first.devices().unwrap();
    assert_eq!(devices.devices.len(), 1, "{devices:?}");
}

#[test]
fn a_removed_device_is_refused_at_once_and_its_doorbell_is_told() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    mac.write("a.md", |_| "from the mac\n".into());
    mac.sync(&pile.first, &pile.keys);
    iphone.sync(&phone, &pile.keys);
    let bell = Doorbell::open(&phone);
    wait_open(&bell);

    // The Mac removes the phone (it was stolen).
    let devices = pile.first.remove(phone.device()).unwrap();
    let removed = devices.devices.iter().find(|d| d.id == phone.device().to_string()).unwrap();
    assert_eq!(removed.removed.as_ref().unwrap().by, pile.first.device().to_string());

    // Its very next request is refused, and says so.
    iphone.write("a.md", |b| format!("{b}from the thief\n"));
    let e = Sync::new(&iphone.pile, &phone, &pile.keys, "iPhone").run(&common::now()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::PermissionDenied, "{e}");
    assert!(e.to_string().contains("removed from pile's server"), "{e}");
    // Its doorbell heard it and stopped.
    let heard = until(&bell, |e| matches!(e, Event::Removed { .. }));
    assert_eq!(heard, Some(Event::Removed { device: phone.device().to_string(), by: pile.first.device().to_string() }));
    std::thread::sleep(Duration::from_millis(300));
    assert!(!bell.is_open());
    // Nothing it wrote reached the bucket.
    let mac_again = mac.sync(&pile.first, &pile.keys);
    assert!(mac_again.updated.is_empty() && mac.read("a.md").as_deref() == Some("from the mac\n"));
}

#[test]
fn a_request_sent_again_is_refused() {
    let pile = Pile::new();
    let key = DeviceKey::generate().unwrap();
    pile.add_key(&pile.first, "iPhone", key.clone());
    // A request, signed once and sent twice, as someone who saw it in passing would.
    let target = "/v1/list?prefix=c/";
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let headers = request::sign(&key, "GET", target, time, &[3; 16], &sha256(b""));
    let send = || {
        let mut r = ureq::get(&format!("{}{target}", pile.server.url()));
        for (n, v) in &headers {
            r = r.header(*n, v);
        }
        r.config().http_status_as_error(false).build().call().unwrap()
    };
    assert_eq!(send().status().as_u16(), 200);
    let again = send();
    assert_eq!(again.status().as_u16(), 401);
    assert!(again.into_body().read_to_string().unwrap().contains("replayed"));
}

#[test]
fn a_shared_page_is_read_by_anyone_and_taken_down_for_good() {
    let pile = Pile::new();
    let id = "abcdefghijklmnopqrstuvwxyz";
    let image = format!("p/{id}/0123456789abcdef0123456789abcdef.png");
    assert!(pile.first.share_put(&image, b"png").unwrap());
    assert!(!pile.first.share_put(&image, b"png").unwrap(), "an image is written once");
    assert!(pile.first.share_put(&format!("p/{id}/index.html"), b"<p>one</p>").unwrap());
    assert!(pile.first.share_put(&format!("p/{id}/index.html"), b"<p>two</p>").unwrap(), "the page is written over");
    let url = pile.first.public_url(id);
    assert_eq!(url, format!("{}/p/{id}/", pile.server.url()));
    let get = |url: &str| {
        let r = ureq::get(url).config().http_status_as_error(false).build().call().unwrap();
        let status = r.status().as_u16();
        let robots = r.headers().get("x-robots-tag").map(|v| v.to_str().unwrap().to_owned());
        (status, robots, r.into_body().read_to_string().unwrap())
    };
    assert_eq!(get(&url), (200, Some("noindex".into()), "<p>two</p>".into()));
    assert!(pile.first.share_put(&format!("p/{id}/indexable"), b"").unwrap());
    assert_eq!(get(&url).1, None);
    assert_eq!(get(&format!("{url}manifest.json")).0, 404);
    pile.first.unshare(id).unwrap();
    assert_eq!(get(&url).0, 404);
    assert_eq!(get(&format!("{}/p/{id}/0123456789abcdef0123456789abcdef.png", pile.server.url())).0, 404);
    // Sent again, it's done already.
    pile.first.unshare(id).unwrap();
}

fn wait_open(bell: &Doorbell) {
    let until = Instant::now() + WAIT;
    while !bell.is_open() {
        assert!(Instant::now() < until, "the doorbell didn't open");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The first event `wanted` takes, within `WAIT`.
fn until(bell: &Doorbell, wanted: impl Fn(&Event) -> bool) -> Option<Event> {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some(event) = bell.wait(Duration::from_millis(100))
            && wanted(&event)
        {
            return Some(event);
        }
    }
    None
}

#[test]
fn the_doorbell_wakes_the_other_device_within_a_second_and_not_the_one_that_wrote() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    mac.sync(&pile.first, &pile.keys);
    iphone.sync(&phone, &pile.keys);
    let (bell, own) = (Doorbell::open(&phone), Doorbell::open(&pile.first));
    wait_open(&bell);
    wait_open(&own);
    assert_eq!(bell.poll_every(), pile_sync::server::POLL_WITH_BELL);

    mac.write("a.md", |_| "rung\n".into());
    mac.sync(&pile.first, &pile.keys);
    let published = Instant::now();
    let event = until(&bell, |e| matches!(e, Event::Manifests { .. })).expect("the phone was rung");
    assert!(published.elapsed() < Duration::from_secs(1), "{:?}", published.elapsed());
    assert!(matches!(event, Event::Manifests { by, .. } if by == pile.first.device().to_string()));
    // The ring is all the phone needs: it pulls, and has it.
    iphone.sync(&phone, &pile.keys);
    assert_eq!(iphone.read("a.md").as_deref(), Some("rung\n"));
    // The Mac isn't rung for its own writing.
    assert_eq!(until_for(&own, Duration::from_millis(300), |e| matches!(e, Event::Manifests { .. })), None);
    assert!(pile.counts().delivered >= 1);
}

#[test]
fn a_doorbell_that_sleeps_until_its_next_ping_still_stops_at_once() {
    let pile = Pile::new();
    let bell = Doorbell::open(&pile.first);
    wait_open(&bell);
    // Its thread is in a read that would last until the next ping, 30 s off.
    std::thread::sleep(Duration::from_millis(300));
    let stopping = Instant::now();
    drop(bell);
    assert!(stopping.elapsed() < Duration::from_secs(1), "{:?}", stopping.elapsed());

    // And while it waits to reconnect.
    let bell = Doorbell::open(&pile.first);
    wait_open(&bell);
    pile.server.stop();
    let closed = Instant::now() + WAIT;
    while bell.is_open() {
        assert!(Instant::now() < closed, "the doorbell noticed");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    let stopping = Instant::now();
    drop(bell);
    assert!(stopping.elapsed() < Duration::from_secs(1), "{:?}", stopping.elapsed());
}

#[test]
fn an_idle_sync_costs_two_requests_and_nothing_of_the_bucket() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    mac.write("a.md", |_| "text\n".into());
    for _ in 0..2 {
        mac.sync(&pile.first, &pile.keys);
        iphone.sync(&phone, &pile.keys);
    }
    let before = pile.counts();
    let report = iphone.sync(&phone, &pile.keys);
    assert_eq!((report.sent, report.updated.len()), (0, 0));
    let spent = pile.counts() - before;
    // Its own manifests, then everyone's: both answered 304 from the generation.
    assert_eq!((spent.requests, spent.unchanged), (2, 2), "{spent:?}");
    assert_eq!((spent.class_a(), spent.class_b(), spent.bucket_deletes), (0, 0, 0), "{spent:?}");
}

#[test]
fn a_write_whose_answer_was_lost_on_the_way_back_from_the_server_is_taken_as_written() {
    for what in ["o/", "c/", "m/"] {
        let pile = Pile::new();
        let phone = pile.add(&pile.first, "iPhone");
        let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
        iphone.sync(&phone, &pile.keys);
        // The server writes it to the bucket, and the request is dropped before it answers.
        pile.server.started.faults.lose_answer(what);
        mac.write("note.md", |_| "first\n".into());
        assert!(Sync::new(&mac.pile, &pile.first, &pile.keys, "Mac").run(&common::now()).is_err(), "{what}");
        if what == "m/" {
            // The manifest is in the bucket though the generation never heard of it: the
            // phone's listing isn't told "nothing new".
            iphone.sync(&phone, &pile.keys);
            assert_eq!(iphone.read("note.md").as_deref(), Some("first\n"), "{what}");
        }
        mac.write("note.md", |b| format!("{b}second\n"));
        mac.sync(&pile.first, &pile.keys);
        iphone.sync(&phone, &pile.keys);
        assert_eq!(iphone.read("note.md").as_deref(), Some("first\nsecond\n"), "{what}");
        mac.sync(&pile.first, &pile.keys);
        assert_eq!(mac.sync(&pile.first, &pile.keys).sent, 0, "{what}: quiet");
    }
}

#[test]
fn a_manifest_write_dropped_after_the_bucket_took_it_rings_the_others_once_the_grace_is_over() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    mac.sync(&pile.first, &pile.keys);
    iphone.sync(&phone, &pile.keys);
    let bell = Doorbell::open(&phone);
    wait_open(&bell);
    pile.server.started.faults.lose_answer("m/");
    mac.write("a.md", |_| "dropped\n".into());
    assert!(Sync::new(&mac.pile, &pile.first, &pile.keys, "Mac").run(&common::now()).is_err());
    // Nobody was rung: the request ended before it could.
    assert_eq!(until_for(&bell, Duration::from_millis(300), |e| matches!(e, Event::Manifests { .. })), None);

    // Past the grace, the next request the server checks finishes it, and the phone is rung.
    pile.server.started.clock.advance(pile_server::control::PENDING_GRACE + 1);
    pile.first.devices().unwrap();
    let rung = until(&bell, |e| matches!(e, Event::Manifests { .. })).expect("the phone was rung");
    assert!(matches!(rung, Event::Manifests { by, .. } if by == pile.first.device().to_string()));
    iphone.sync(&phone, &pile.keys);
    assert_eq!(iphone.read("a.md").as_deref(), Some("dropped\n"));
    // And then an idle sync is two 304s again.
    let before = pile.counts();
    iphone.sync(&phone, &pile.keys);
    let spent = pile.counts() - before;
    assert_eq!((spent.requests, spent.unchanged), (2, 2), "{spent:?}");
}

#[test]
fn a_device_removed_while_its_doorbell_opens_is_hung_up_on() {
    let pile = Pile::new();
    let phone = pile.add(&pile.first, "iPhone");
    // The phone's doorbell passes its check, and waits there while the Mac removes the phone.
    let held = pile.server.started.faults.hold_doorbell();
    let bell = Doorbell::open(&phone);
    held.checked.recv_timeout(WAIT).expect("the doorbell reached its check");
    pile.first.remove(phone.device()).unwrap();
    drop(held);
    let heard = until(&bell, |e| matches!(e, Event::Removed { .. }));
    assert_eq!(heard, Some(Event::Removed { device: phone.device().to_string(), by: pile.first.device().to_string() }));
    let closed = Instant::now() + WAIT;
    while bell.is_open() {
        assert!(Instant::now() < closed, "the doorbell was hung up on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_setup_code_works_for_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let server = Running::folder(dir.path(), Options::default()).unwrap();
    let setup = server.started.setup.clone().unwrap();
    server.started.clock.advance(pile_server_native::SETUP_LIFETIME + 1);
    let e = ServerStore::setup(&setup, DeviceKey::generate().unwrap()).unwrap_err();
    assert!(e.to_string().contains("expired"), "{e}");
}

#[test]
fn a_server_that_goes_away_and_comes_back_loses_nothing_and_the_doorbell_finds_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let server = Running::folder(dir.path(), Options::default()).unwrap();
    let (addr, url) = (server.started.addr, server.url().to_owned());
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let first = ServerStore::setup(server.started.setup.as_ref().unwrap(), DeviceKey::generate().unwrap()).unwrap();
    let invitation = first.invite(false, "iPhone", &keys).unwrap();
    let phone = std::thread::scope(|s| {
        let joining = s.spawn(|| ServerStore::join(&invitation.invite, DeviceKey::generate().unwrap(), WAIT, |_| {}).unwrap().0);
        first.confirm(&invitation, Some(&master), WAIT, |_| true).unwrap();
        joining.join().unwrap()
    });
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    mac.write("a.md", |_| "before\n".into());
    mac.sync(&first, &keys);
    let bell = Doorbell::open(&phone);
    wait_open(&bell);

    // Down: writing goes on, syncing says why it can't.
    server.stop();
    mac.write("a.md", |b| format!("{b}while it was down\n"));
    let e = Sync::new(&mac.pile, &first, &keys, "Mac").run(&common::now()).unwrap_err();
    assert!(e.to_string().contains("can't reach pile's server"), "{e}");
    let closed = Instant::now() + WAIT;
    while bell.is_open() {
        assert!(Instant::now() < closed, "the doorbell noticed");
        std::thread::sleep(Duration::from_millis(20));
    }

    // Back, on the same address: its devices and invites are in the bucket's notes.
    let back = Running::spawn(&addr.to_string(), pile_server_native::Folder::new(dir.path()), Options { url: Some(url), ..Options::default() }).unwrap();
    assert!(back.started.setup.is_none(), "it has devices: no setup code");
    wait_open(&bell);
    mac.sync(&first, &keys);
    assert!(until(&bell, |e| matches!(e, Event::Manifests { .. })).is_some());
    iphone.sync(&phone, &keys);
    assert_eq!(iphone.read("a.md").as_deref(), Some("before\nwhile it was down\n"));
}

/// Moving a pile that syncs through a bucket onto pile's server over that same bucket
/// (`docs/research/migration.md`): nothing in the bucket is rewritten or removed, the first sync
/// through the server sends nothing (the sync state is the key's, not the bucket's), the device
/// goes on publishing under the manifests it had, a new device joins by invite and gets every
/// page and the history byte for byte, and the old connection still works until it's dropped.
#[test]
fn a_pile_in_a_bucket_moves_onto_a_server_over_that_bucket_in_place() {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    let objects = |dir: &Path| -> BTreeMap<PathBuf, Vec<u8>> {
        files(dir)
            .into_iter()
            .map(|p| p.strip_prefix(dir).unwrap().to_owned())
            .filter(|p| !p.to_string_lossy().starts_with('.'))
            .map(|p| (p.clone(), std::fs::read(dir.join(&p)).unwrap()))
            .collect()
    };
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));

    // Today: the Mac syncs straight to the bucket, several times.
    let bucket = FolderStore::new(dir.path());
    for i in 0..12 {
        mac.write(&format!("notes/{i}.md"), |_| format!("note {i}\n"));
    }
    for round in 0..3 {
        mac.write("days/2026-10-18.md", |b| format!("{b}round {round}\n"));
        mac.sync(&bucket, &keys);
    }
    let before = objects(dir.path());

    // The server over the same folder; the Mac its first device, with the pile's key.
    let server = Running::folder(dir.path(), Options::default()).unwrap();
    let first = ServerStore::setup(server.started.setup.as_ref().unwrap(), DeviceKey::generate().unwrap()).unwrap();
    assert!(pile_sync::connection::opens_pile(&first, &keys).unwrap(), "the server serves the pile that's there");
    assert_eq!(mac.sync(&first, &keys).sent, 0, "nothing is sent again");
    mac.write("days/2026-10-18.md", |b| format!("{b}through the server\n"));
    assert!(mac.sync(&first, &keys).sent > 0, "and it goes on publishing under its own manifests");

    // The iPhone joins by invite and converges.
    let phone = common::invited(&first, "iPhone", DeviceKey::generate().unwrap(), &master);
    iphone.sync(&phone, &keys);
    mac.sync(&first, &keys);
    iphone.sync(&phone, &keys);
    let pages: Vec<PathBuf> = files(mac.pile.root())
        .into_iter()
        .map(|p| p.strip_prefix(mac.pile.root()).unwrap().to_owned())
        .filter(|p| !p.starts_with(".pile"))
        .collect();
    assert_eq!(pages.len(), 13);
    for page in &pages {
        let rel = page.to_str().unwrap();
        assert_eq!(iphone.read(rel), mac.read(rel), "{rel}");
    }
    let log = |device: &Device| device.pile.private().join("log");
    let mut segments = 0;
    for path in files(&log(&mac)) {
        let rel = path.strip_prefix(log(&mac)).unwrap();
        if rel.components().nth(1).is_some_and(|w| w.as_os_str() == MAC) {
            assert_eq!(std::fs::read(log(&iphone).join(rel)).ok(), Some(std::fs::read(&path).unwrap()), "{rel:?}");
            segments += 1;
        }
    }
    assert!(segments >= 13, "every page's history, as the Mac wrote it");

    // Nothing that was in the bucket went or changed; what's new is the server's notes and
    // what the devices published since.
    let after = objects(dir.path());
    for (name, bytes) in &before {
        assert_eq!(after.get(name), Some(bytes), "{name:?} went or changed");
    }
    let new: Vec<String> = after
        .keys()
        .filter(|n| !before.contains_key(*n))
        .map(|n| n.to_string_lossy().into_owned())
        .collect();
    assert!(new.iter().any(|n| n.starts_with("s/b/")), "the Mac's manifests bound to it: {new:?}");
    assert!(new.iter().all(|n| ["s/", "m/", "c/", "o/"].iter().any(|p| n.starts_with(p))), "{new:?}");

    // Until the old connection is dropped, it still works: the Mac's writing through it lands
    // in the bucket, and a device reading the bucket straight gets all of it.
    mac.write("days/2026-10-18.md", |b| format!("{b}back on the bucket\n"));
    assert!(mac.sync(&bucket, &keys).sent > 0);
    let straight = Device::new("01JA00000000000000000000CC", "reader");
    straight.sync(&bucket, &keys);
    assert_eq!(straight.read("days/2026-10-18.md"), mac.read("days/2026-10-18.md"));
    // The server's devices get it too, with nothing passing through the server: once its look
    // at the bucket is due (`BUCKET_CHECK`), the iPhone's next sync lists it.
    server.started.clock.advance(pile_server::control::BUCKET_CHECK);
    iphone.sync(&phone, &keys);
    assert_eq!(iphone.read("days/2026-10-18.md"), mac.read("days/2026-10-18.md"));
}

/// A device still on a bucket connection and one on the server, over the same bucket (a move
/// half done, or going back: `docs/research/migration.md`): each gets the other's writing with
/// nothing else changing. The bucket device reads the bucket; the server device's listing
/// finds what went straight to the bucket once the server's look at it is due
/// (`BUCKET_CHECK`), and a device on the server with its doorbell open is rung for it.
#[test]
fn a_device_on_the_bucket_and_one_on_the_server_converge_with_nothing_else_changing() {
    use pile_server::control::BUCKET_CHECK;
    let pile = Pile::new();
    let bucket = FolderStore::new(pile.dir.path());
    let ipad = pile.add(&pile.first, "iPad");
    let bell = Doorbell::open(&ipad);
    wait_open(&bell);
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let clock = &pile.server.started.clock;

    // The iPhone, on the server, writes; the Mac, on the bucket, gets it.
    iphone.write("a.md", |_| "from the server\n".into());
    assert!(iphone.sync(&pile.first, &pile.keys).sent > 0);
    mac.sync(&bucket, &pile.keys);
    assert_eq!(mac.read("a.md").as_deref(), Some("from the server\n"));
    // The Mac writes straight to the bucket; the iPhone gets it at its first sync past a look.
    mac.write("b.md", |_| "from the bucket\n".into());
    assert!(mac.sync(&bucket, &pile.keys).sent > 0);
    clock.advance(BUCKET_CHECK);
    iphone.sync(&pile.first, &pile.keys);
    assert_eq!(iphone.read("b.md").as_deref(), Some("from the bucket\n"));
    // The look rang the server's other devices, by the bucket.
    let by_bucket = |e: &Event| matches!(e, Event::Manifests { by, .. } if by == pile_protocol::api::BY_BUCKET);
    assert!(until(&bell, by_bucket).is_some(), "the iPad was rung, by the bucket");

    // Both write the same page, each through its own connection: after a sync on each side
    // and a look, both hold the same text with both lines.
    mac.write("a.md", |b| format!("{b}the Mac, on the bucket\n"));
    iphone.write("a.md", |b| format!("{b}the iPhone, on the server\n"));
    mac.sync(&bucket, &pile.keys);
    iphone.sync(&pile.first, &pile.keys);
    mac.sync(&bucket, &pile.keys);
    clock.advance(BUCKET_CHECK);
    iphone.sync(&pile.first, &pile.keys);
    let text = mac.read("a.md").unwrap();
    assert_eq!(iphone.read("a.md").as_deref(), Some(&*text));
    assert!(text.contains("the Mac, on the bucket") && text.contains("the iPhone, on the server"), "{text}");
}

fn until_for(bell: &Doorbell, wait: Duration, wanted: impl Fn(&Event) -> bool) -> Option<Event> {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if let Some(event) = bell.wait(Duration::from_millis(50))
            && wanted(&event)
        {
            return Some(event);
        }
    }
    None
}

/// The same writer joining the server again as a new device: its connection forgotten and
/// joined again, the app reinstalled with its writer restored, or joined again after it was
/// removed. While the earlier device is active the server refuses the new one's manifests
/// (`prefix-held`), plainly, but its sync still takes in everyone's writing; once the earlier
/// device is removed (`holder_of` finds it), the new one publishes under its writer's prefix.
/// A removed device never stands in the way.
#[test]
fn the_same_writer_joining_again_still_pulls_and_publishes_once_its_old_device_is_removed() {
    let pile = Pile::new();
    let (mac, iphone) = (Device::new(MAC, "Mac"), Device::new(PHONE, "iPhone"));
    let prefix = pile_sync::manifest_prefix(&pile.keys, PHONE);
    let first_phone = pile.add(&pile.first, "iPhone");
    iphone.write("phone.md", |_| "from the phone\n".into());
    iphone.sync(&first_phone, &pile.keys);
    mac.write("mac.md", |_| "from the Mac\n".into());
    mac.sync(&pile.first, &pile.keys);

    // Forgotten and joined again: a new device for the same writer. Its push is refused,
    // saying so; its pull still runs.
    let again = pile.add(&pile.first, "iPhone");
    iphone.write("phone.md", |b| format!("{b}after joining again\n"));
    let refused = Sync::new(&iphone.pile, &again, &pile.keys, "iPhone").run(&common::now()).unwrap_err();
    assert!(refused.to_string().contains("prefix"), "{refused}");
    assert_eq!(iphone.read("mac.md").as_deref(), Some("from the Mac\n"), "pulled though the push was refused");
    // The earlier device is found, replaced, and the new one publishes.
    let holder = again.holder_of(&prefix).unwrap().expect("the earlier join holds the prefix");
    assert_eq!(holder.id, first_phone.device().to_string());
    again.remove(first_phone.device()).unwrap();
    assert!(again.holder_of(&prefix).unwrap().is_none());
    assert!(iphone.sync(&again, &pile.keys).sent > 0);
    mac.sync(&pile.first, &pile.keys);
    assert_eq!(mac.read("phone.md"), iphone.read("phone.md"));

    // Reinstalled with its pile and writer restored (from a backup): a new device again, while
    // the one before is still on the list.
    let third = pile.add(&pile.first, "iPhone");
    assert_eq!(third.holder_of(&prefix).unwrap().map(|d| d.id), Some(again.device().to_string()));
    third.remove(again.device()).unwrap();
    iphone.write("phone.md", |b| format!("{b}reinstalled\n"));
    assert!(iphone.sync(&third, &pile.keys).sent > 0);

    // Removed, then joined again: the removed binding doesn't stand in the way.
    pile.first.remove(third.device()).unwrap();
    let fourth = pile.add(&pile.first, "iPhone");
    assert!(fourth.holder_of(&prefix).unwrap().is_none());
    iphone.write("phone.md", |b| format!("{b}after removal\n"));
    assert!(iphone.sync(&fourth, &pile.keys).sent > 0);
    mac.sync(&pile.first, &pile.keys);
    assert_eq!(mac.read("phone.md"), iphone.read("phone.md"));
}
