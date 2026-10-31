//! Moving a pile that syncs straight to a bucket onto pile's server in front of that same
//! bucket (`pile_sync::moving`, `docs/research/migration.md`), on a folder bucket and the native
//! server over it: the whole move, going back and moving again, each step's failure leaving the
//! device on its bucket and the bucket as it was, and finishing waiting for every device.

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use common::{Device, MAC, PHONE, files};
use pile_protocol::invite::Invite;
use pile_server_native::{Options, Running};
use pile_sync::connection::Connection;
use pile_sync::moving::{self, How, Progress, Stage, Step};
use pile_sync::server::ServerStore;
use pile_sync::{FolderStore, Keys};

const WAIT: Duration = common::JOIN_WAIT;

/// Every object in a folder bucket, by name, with its bytes (the native server's own files,
/// which start with a dot, left out).
fn objects(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    files(dir)
        .into_iter()
        .map(|p| p.strip_prefix(dir).unwrap().to_owned())
        .filter(|p| !p.to_string_lossy().starts_with('.'))
        .map(|p| (p.clone(), std::fs::read(dir.join(&p)).unwrap()))
        .collect()
}

/// The objects in `after` that aren't in `before`, by name; asserts nothing in `before` went or
/// changed.
fn added(before: &BTreeMap<PathBuf, Vec<u8>>, after: &BTreeMap<PathBuf, Vec<u8>>) -> Vec<String> {
    for (name, bytes) in before {
        assert_eq!(after.get(name), Some(bytes), "{name:?} went or changed");
    }
    after.keys().filter(|n| !before.contains_key(*n)).map(|n| n.to_string_lossy().into_owned()).collect()
}

/// A bucket connection to the folder `dir`, with the pile's key.
fn bucket(dir: &Path, master: &[u8; 32]) -> Connection {
    Connection::folder(&format!("file://{}", dir.display())).unwrap().with_master(master)
}

/// The steps a move went through, and how each ended.
fn steps(current: &Connection, how: How<'_>) -> (Result<moving::Prepared, String>, Vec<(Step, Progress)>) {
    let mut seen = Vec::new();
    let prepared = moving::prepare(current, how, &mut |step, progress| seen.push((step, progress)));
    (prepared, seen)
}

/// A Mac syncing straight to a folder bucket, three times, with thirteen pages.
fn mac_on_a_bucket(dir: &Path, master: &[u8; 32]) -> Device {
    let mac = Device::new(MAC, "Mac");
    let keys = Keys::new(master);
    let store = FolderStore::new(dir);
    for i in 0..12 {
        mac.write(&format!("notes/{i}.md"), |_| format!("note {i}\n"));
    }
    for round in 0..3 {
        mac.write("days/2026-10-31.md", |b| format!("{b}round {round}\n"));
        mac.sync(&store, &keys);
    }
    mac
}

#[test]
fn a_device_moves_onto_the_server_in_front_of_its_bucket_goes_back_and_moves_again_and_nothing_in_the_bucket_changes() {
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let mac = mac_on_a_bucket(dir.path(), &master);
    let on_bucket = bucket(dir.path(), &master);
    assert_eq!(moving::stage(&on_bucket), Stage::Bucket);
    let before = objects(dir.path());

    // The server over the same folder, and the move with its setup code.
    let server = Running::folder(dir.path(), Options::default()).unwrap();
    let code = server.started.setup.clone().unwrap();
    let (prepared, seen) = steps(&on_bucket, How::Code { code, wait: WAIT });
    let prepared = prepared.unwrap();
    let said: Vec<Step> = seen.iter().map(|(s, _)| *s).collect();
    assert_eq!(said.first(), Some(&Step::CheckBucket));
    assert!(seen.iter().any(|(s, p)| *s == Step::Install && matches!(p, Progress::Skipped(_))), "{seen:?}");
    assert!(seen.iter().any(|(s, p)| *s == Step::CheckServer && matches!(p, Progress::Done(_))), "{seen:?}");
    assert!(!seen.iter().any(|(_, p)| matches!(p, Progress::Failed(_))), "{seen:?}");
    assert!(prepared.installed.is_none());
    let moved = prepared.connection;
    assert_eq!(moving::stage(&moved), Stage::Moved);
    assert_eq!(moved.key, on_bucket.key, "the pile's key, as it was: no words typed");
    assert_eq!(moved.bucket_side(), Some(&on_bucket), "the bucket connection, kept beside as it was");
    assert!(!moved.link().contains(&on_bucket.endpoint), "a link never carries what's kept beside");

    // The first sync through the server sends nothing; nothing in the bucket went or changed,
    // and the server added only its notes.
    let through = moved.server.as_ref().unwrap().store().unwrap();
    assert_eq!(mac.sync(&through, &keys).sent, 0, "nothing is sent again");
    let new = added(&before, &objects(dir.path()));
    assert!(!new.is_empty() && new.iter().all(|n| n.starts_with("s/")), "only the server's notes: {new:?}");

    // Going back: the bucket connection in place again, still working; the server kept.
    let back = moving::back(&moved).unwrap();
    assert_eq!(moving::stage(&back), Stage::Back);
    assert!(back.same_place(&on_bucket));
    assert_eq!(back.moving.as_ref().unwrap().server, moved.server, "the server kept, for moving again");
    mac.write("days/2026-10-31.md", |b| format!("{b}back on the bucket\n"));
    assert!(mac.sync(back.store().unwrap().as_ref(), &keys).sent > 0, "its key still works");
    assert!(moving::back(&back).is_err(), "nothing to go back to from the bucket");

    // Moving again: no code, no new device; the same server and key.
    let (again, seen) = steps(&back, How::Again);
    let again = again.unwrap();
    assert!(seen.iter().any(|(s, p)| *s == Step::Register && matches!(p, Progress::Skipped(_))), "{seen:?}");
    assert_eq!(again.connection.server, moved.server);
    assert_eq!(moving::stage(&again.connection), Stage::Moved);
    mac.write("days/2026-10-31.md", |b| format!("{b}through the server again\n"));
    assert!(mac.sync(&through, &keys).sent > 0);

    // A device reading the bucket straight has all of it.
    let straight = Device::new("01JA00000000000000000000CC", "reader");
    straight.sync(&FolderStore::new(dir.path()), &keys);
    assert_eq!(straight.read("days/2026-10-31.md"), mac.read("days/2026-10-31.md"));
    for i in 0..12 {
        assert_eq!(straight.read(&format!("notes/{i}.md")), Some(format!("note {i}\n")));
    }

    // Finishing a bucket whose key was entered by hand deletes nothing and drops the kept side.
    let finishing = moving::finishing(&mac.pile, &again.connection, "Mac").unwrap();
    assert_eq!((finishing.account.as_ref(), finishing.tokens.len(), finishing.waiting.len()), (None, 0, 0), "{finishing:?}");
    let finished = moving::finish(None, &again.connection, &finishing, &mut |_| {}).unwrap();
    assert_eq!(moving::stage(&finished.connection), Stage::Server);
    assert!(finished.deleted.is_empty());
    assert!(moving::back(&finished.connection).is_err(), "finished: nothing kept to go back to");
}

#[test]
fn a_move_that_stops_at_any_step_leaves_the_device_on_its_bucket_and_the_bucket_as_it_was() {
    let master = [0x42; 32];

    // 1. The bucket holds no pile, or another pile's.
    let empty = tempfile::tempdir().unwrap();
    let server = Running::folder(empty.path(), Options::default()).unwrap();
    let code = server.started.setup.clone().unwrap();
    let (stopped, seen) = steps(&bucket(empty.path(), &master), How::Code { code: code.clone(), wait: WAIT });
    assert!(stopped.unwrap_err().contains("holds no pile"));
    assert_eq!(seen.last().map(|(s, _)| *s), Some(Step::CheckBucket));
    let dir = tempfile::tempdir().unwrap();
    let _mac = mac_on_a_bucket(dir.path(), &master);
    let before = objects(dir.path());
    let (stopped, _) = steps(&bucket(dir.path(), &[0x17; 32]), How::Code { code, wait: WAIT });
    assert!(stopped.unwrap_err().contains("doesn't open"));
    assert_eq!(objects(dir.path()), before, "checking reads only");

    // 3. The setup code is spent: another device took it.
    let ours = Running::folder(dir.path(), Options::default()).unwrap();
    let code = ours.started.setup.clone().unwrap();
    ServerStore::setup(&code, pile_protocol::device::DeviceKey::generate().unwrap()).unwrap();
    let after_setup = objects(dir.path());
    let (stopped, seen) = steps(&bucket(dir.path(), &master), How::Code { code, wait: WAIT });
    assert!(stopped.is_err());
    assert_eq!(seen.last().map(|(s, p)| (*s, matches!(p, Progress::Failed(_)))), Some((Step::Register, true)));
    assert_eq!(added(&before, &after_setup).iter().filter(|n| !n.starts_with("s/")).count(), 0);
    assert_eq!(objects(dir.path()), after_setup, "a refused code wrote nothing");
    ours.stop();

    // 4. A server in front of another pile: its key doesn't open it.
    let other = tempfile::tempdir().unwrap();
    let _elsewhere = mac_on_a_bucket(other.path(), &[0x99; 32]);
    let theirs = Running::folder(other.path(), Options::default()).unwrap();
    let before = objects(dir.path());
    let (stopped, seen) = steps(&bucket(dir.path(), &master), How::Code { code: theirs.started.setup.clone().unwrap(), wait: WAIT });
    let why = stopped.unwrap_err();
    assert!(why.contains("isn't this one") && why.contains("still syncs straight to the bucket"), "{why}");
    assert_eq!(seen.last().map(|(s, _)| *s), Some(Step::CheckServer));
    assert_eq!(objects(dir.path()), before, "the bucket wasn't touched");

    // 4. A server in front of a copy of this bucket: the same pile, but not this bucket.
    let copy = tempfile::tempdir().unwrap();
    for (name, bytes) in objects(dir.path()) {
        let path = copy.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    let beside = Running::folder(copy.path(), Options { setup: true, ..Options::default() }).unwrap();
    let (stopped, _) = steps(&bucket(dir.path(), &master), How::Code { code: beside.started.setup.clone().unwrap(), wait: WAIT });
    let why = stopped.unwrap_err();
    assert!(why.contains("isn't in front of"), "{why}");
    assert_eq!(objects(dir.path()), before, "the bucket wasn't touched");

    // A device on the server already, or with nothing kept, can't move or go back.
    let moved = moving::onto(bucket(dir.path(), &master), pile_sync::connection::Server::new("http://127.0.0.1:1", &pile_protocol::device::DeviceKey::generate().unwrap()));
    let (stopped, _) = steps(&moved, How::Again);
    assert!(stopped.unwrap_err().contains("already"));
    let (stopped, _) = steps(&bucket(dir.path(), &master), How::Again);
    assert!(stopped.unwrap_err().contains("no server kept"));
}

#[test]
fn finishing_waits_for_every_device_on_the_bucket_until_it_has_synced_through_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let master = [0x42; 32];
    let keys = Keys::new(&master);
    let mac = mac_on_a_bucket(dir.path(), &master);
    let phone = Device::new(PHONE, "iPhone");
    let straight = FolderStore::new(dir.path());
    phone.sync(&straight, &keys);
    phone.write("phone.md", |_| "from the phone\n".into());
    phone.sync(&straight, &keys);
    mac.sync(&straight, &keys);

    let server = Running::folder(dir.path(), Options::default()).unwrap();
    let (prepared, _) = steps(&bucket(dir.path(), &master), How::Code { code: server.started.setup.clone().unwrap(), wait: WAIT });
    let moved = prepared.unwrap().connection;
    let mac_store = moved.server.as_ref().unwrap().store().unwrap();
    mac.write("days/2026-10-31.md", |b| format!("{b}on the server\n"));
    mac.sync(&mac_store, &keys);
    let finishing = moving::finishing(&mac.pile, &moved, "Mac").unwrap();
    assert_eq!(finishing.waiting, vec!["iPhone".to_owned()], "the phone still syncs straight to the bucket");
    assert!(moving::finish(None, &moved, &finishing, &mut |_| {}).is_err(), "not while a device is on the bucket");

    // The phone moves too, with an invite from the Mac: the key it has is the one handed over.
    let invitation = mac_store.invite(false, "iPhone", &keys).unwrap();
    let (shown, seen) = std::sync::mpsc::channel();
    let phone_bucket = bucket(dir.path(), &master);
    let phone_moved = std::thread::scope(|s| {
        let moving = s.spawn(|| {
            let code = Invite::parse(&invitation.code()).unwrap();
            moving::prepare(&phone_bucket, How::Code { code, wait: WAIT }, &mut |step, progress| {
                if let (Step::Register, Progress::Compare(code)) = (step, progress) {
                    shown.send(code).unwrap();
                }
            })
        });
        mac_store.confirm(&invitation, Some(&master), WAIT, |code| seen.recv_timeout(WAIT).as_deref() == Ok(code)).unwrap();
        moving.join().unwrap().unwrap().connection
    });
    let phone_store = phone_moved.server.as_ref().unwrap().store().unwrap();
    assert_eq!(phone.sync(&phone_store, &keys).sent, 0, "nothing sent again from the phone either");
    // Moved but not yet published through the server: the server hasn't seen it there.
    let finishing = moving::finishing(&mac.pile, &moved, "Mac").unwrap();
    assert_eq!(finishing.waiting, vec!["iPhone".to_owned()]);
    phone.write("phone.md", |b| format!("{b}through the server\n"));
    phone.sync(&phone_store, &keys);
    let finishing = moving::finishing(&mac.pile, &moved, "Mac").unwrap();
    assert!(finishing.waiting.is_empty(), "{finishing:?}");
    let finished = moving::finish(None, &moved, &finishing, &mut |_| {}).unwrap();
    assert_eq!(moving::stage(&finished.connection), Stage::Server);
    mac.sync(&mac_store, &keys);
    assert_eq!(mac.read("phone.md"), phone.read("phone.md"));
}
