//! Every device that synced a pile is lost: its recovery words (`phrase`) bring it back from
//! the bucket (a folder standing in for R2) on a new device, and words for another key change
//! nothing.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use common::{Device, MAC, PHONE, files, now};
use pile_core::{Doc, Src};
use pile_sync::connection::{Connection, Minted};
use pile_sync::devices::{self, Key};
use pile_sync::{FolderStore, Keys, Store, holds_pile, opens_pile, phrase};

/// Everything in a pile, by path, as it is on disk (pile's own state aside): pages, pictures
/// and other files.
fn pages(root: &Path) -> BTreeMap<String, Vec<u8>> {
    files(root)
        .into_iter()
        .map(|f| {
            let rel = f.strip_prefix(root).unwrap().to_string_lossy().into_owned();
            (rel, fs::read(&f).unwrap())
        })
        .filter(|(rel, _)| !rel.starts_with('.'))
        .collect()
}

/// A connection pile minted for one device, through the folder `bucket`.
fn minted(bucket: &Path, token: &str, device: &str, master: &[u8; 32]) -> Connection {
    Connection {
        endpoint: format!("file://{}", bucket.display()),
        bucket: "pile-k3f9abcd".into(),
        key_id: token.into(),
        secret: format!("{token}-secret"),
        minted: Some(Minted {
            account: "acct".into(),
            name: format!("pile · {device} · 2026-10-18"),
        }),
        ..Connection::default()
    }
    .with_master(master)
}

#[test]
fn every_device_lost_the_words_bring_the_pile_back() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let master = Keys::generate().unwrap();
    let words = phrase::words(&master).join(" ");

    // The Mac: a day page, a nested note, an older page edited, a picture and a PDF; then
    // synced, and lost.
    let mac_connection = minted(bucket.path(), "mac-token", "Mac", &master);
    let lost = {
        let mac = Device::new(MAC, "Mac");
        mac_connection.claim(MAC, "Mac", "2026-10-18").unwrap();
        let (mut doc, _) = Doc::open_day(&mac.pile, "2026-10-18".parse().unwrap(), &now()).unwrap();
        doc.update("the river was low\n", Src::Key, &now(), &now())
            .unwrap();
        doc.close(&now()).unwrap();
        mac.write("garden/beds/tomatoes.md", |_| "stake them in May\n".into());
        mac.write("older.md", |_| "first thought\n".into());
        fs::create_dir_all(mac.path("assets")).unwrap();
        fs::write(mac.path("assets/river.png"), (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect::<Vec<_>>()).unwrap();
        fs::write(mac.path("garden/plan.pdf"), b"%PDF-1.7 beds by the wall".repeat(1000)).unwrap();
        mac.sync(&store, &mac_connection.keys().unwrap());
        mac.write("older.md", |body| format!("{body}second thought\n"));
        mac.sync(&store, &mac_connection.keys().unwrap());
        pages(mac.pile.root())
    };
    assert_eq!(lost.len(), 5, "{:?}", lost.keys());

    // Words for another key fit together but open nothing: nothing is synced or written.
    let other = phrase::key(&phrase::words(&Keys::generate().unwrap()).join(" ")).unwrap();
    let objects = store.list("").unwrap();
    assert!(holds_pile(&store).unwrap());
    assert!(!opens_pile(&store, &Keys::new(&other)).unwrap());
    assert_eq!(store.list("").unwrap(), objects, "the bucket is as it was");

    // A new Mac, from the words alone: the same pages, pictures and files, byte for byte.
    let key = phrase::key(&words).unwrap();
    assert_eq!(key, master);
    assert!(opens_pile(&store, &Keys::new(&key)).unwrap());
    let new_mac = Device::new(PHONE, "New Mac");
    let recovered = minted(bucket.path(), "new-mac-token", "New Mac", &key);
    recovered.claim(PHONE, "New Mac", "2026-10-27").unwrap();
    new_mac.sync(&store, &recovered.keys().unwrap());
    assert_eq!(pages(new_mac.pile.root()), lost);

    // It writes; a second device recovered from the words sees both writers' text.
    new_mac.write("older.md", |body| format!("{body}written after\n"));
    new_mac.sync(&store, &recovered.keys().unwrap());
    let another = Device::new("01JB0000000000000000000003", "iPad");
    another.sync(&store, &Keys::new(&phrase::key(&words).unwrap()));
    let older = another.read("older.md").unwrap();
    assert!(
        older.contains("second thought") && older.contains("written after"),
        "{older}"
    );

    // Devices: the lost Mac, with its own key, and removable from here. Removed, it's gone
    // from the list and its writing stays.
    let listed = devices::list(&new_mac.pile, &recovered, "New Mac").unwrap();
    let mac = listed
        .iter()
        .find(|d| d.writer.as_deref() == Some(MAC))
        .unwrap_or_else(|| panic!("{listed:#?}"));
    assert!(mac.removable && matches!(mac.key, Key::Own { .. }), "{mac:?}");
    let (token, name) = mac.key.token().unwrap();
    recovered.removed(token, name, "2026-10-27").unwrap();
    let listed = devices::list(&new_mac.pile, &recovered, "New Mac").unwrap();
    assert!(
        !listed.iter().any(|d| d.writer.as_deref() == Some(MAC)),
        "{listed:#?}"
    );
    assert!(
        new_mac
            .read("garden/beds/tomatoes.md")
            .unwrap()
            .contains("stake them in May")
    );
}

/// What says a bucket holds a pile, and whether a key opens it: the manifests, or with those
/// removed (they aren't locked), the devices' notes (which are).
#[test]
fn a_pile_is_found_and_opened_by_its_manifests_or_its_devices_notes() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let (master, other) = ([5u8; 32], [6u8; 32]);
    assert!(!holds_pile(&store).unwrap(), "an empty bucket");
    assert!(!opens_pile(&store, &Keys::new(&master)).unwrap());

    let mac = Device::new(MAC, "Mac");
    let connection = minted(bucket.path(), "mac-token", "Mac", &master);
    connection.claim(MAC, "Mac", "2026-10-18").unwrap();
    mac.write("a.md", |_| "a\n".into());
    mac.sync(&store, &Keys::new(&master));
    assert!(holds_pile(&store).unwrap());
    assert!(opens_pile(&store, &Keys::new(&master)).unwrap());
    assert!(!opens_pile(&store, &Keys::new(&other)).unwrap());

    for manifest in store.list("m/").unwrap() {
        store.delete(&manifest).unwrap();
    }
    assert!(holds_pile(&store).unwrap(), "the notes are left");
    assert!(opens_pile(&store, &Keys::new(&master)).unwrap());
    assert!(!opens_pile(&store, &Keys::new(&other)).unwrap());
}

/// The bucket isn't trusted: many objects put there under the pile's kinds of names, newer
/// than the real ones and ahead of them in the listing, don't make the right words look wrong.
#[test]
fn objects_made_to_look_like_the_piles_dont_hide_it() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let master = [5u8; 32];
    let mac = Device::new(MAC, "Mac");
    minted(bucket.path(), "mac-token", "Mac", &master)
        .claim(MAC, "Mac", "2026-10-18")
        .unwrap();
    mac.write("a.md", |_| "a\n".into());
    mac.sync(&store, &Keys::new(&master));
    let real = store.list("m/").unwrap();
    let writer = real[0].split('/').nth(1).unwrap().to_owned();
    for i in 0..40 {
        let noise = format!("not a manifest {i}").into_bytes();
        // Newer manifests for the real device, and for devices that never were.
        store
            .put_new(&format!("m/{writer}/{:012}", 900 + i), &noise)
            .unwrap();
        store
            .put_new(&format!("m/{:032x}/{:012}", i, 1), &noise)
            .unwrap();
        store.put_new(&format!("j/{:032x}", i), &noise).unwrap();
    }
    assert!(opens_pile(&store, &Keys::new(&master)).unwrap());
    assert!(!opens_pile(&store, &Keys::new(&[6; 32])).unwrap());
    // The real manifests gone too: the real note, among the made-up ones, still opens.
    for manifest in real {
        store.delete(&manifest).unwrap();
    }
    assert!(opens_pile(&store, &Keys::new(&master)).unwrap());
}

/// Another S3 bucket…: an empty bucket takes a new key; a pile's bucket only its own words, so
/// a second key never writes into it; words for nothing are refused too.
#[test]
fn a_bucket_entered_by_hand_with_a_pile_takes_only_its_words() {
    use pile_sync::connection::Taking;
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let master = [5u8; 32];
    let by_hand = |bucket: &Path| Connection {
        endpoint: format!("file://{}", bucket.display()),
        key_id: "dashboard-key".into(),
        ..Connection::default()
    }
    .with_master(&[9; 32]);

    let fresh = by_hand(bucket.path()).take_bucket(None, "Mac", "2026-10-27").unwrap();
    assert_eq!(fresh.master().unwrap(), [9; 32], "an empty bucket: the new key");

    // Anything in it but a pile (pile's locked objects left over, someone's files): no new key.
    for left in ["c/left-over", "photos/cat.jpg"] {
        let other = tempfile::tempdir().unwrap();
        FolderStore::new(other.path()).put_new(left, b"x").unwrap();
        assert!(
            matches!(
                by_hand(other.path()).take_bucket(None, "Mac", "2026-10-27"),
                Err(Taking::NotEmpty)
            ),
            "{left}"
        );
        assert!(matches!(
            by_hand(other.path()).take_bucket(Some(&master), "Mac", "2026-10-27"),
            Err(Taking::NoPile)
        ));
    }
    assert!(matches!(
        by_hand(bucket.path()).take_bucket(Some(&master), "Mac", "2026-10-27"),
        Err(Taking::NoPile)
    ));

    let mac = Device::new(MAC, "Mac");
    mac.write("a.md", |_| "a\n".into());
    mac.sync(&store, &Keys::new(&master));
    let objects = store.list("").unwrap();
    assert!(matches!(
        by_hand(bucket.path()).take_bucket(None, "New Mac", "2026-10-27"),
        Err(Taking::NeedsWords)
    ));
    assert!(matches!(
        by_hand(bucket.path()).take_bucket(Some(&[6; 32]), "New Mac", "2026-10-27"),
        Err(Taking::WrongWords)
    ));
    let taken = by_hand(bucket.path())
        .take_bucket(Some(&master), "New Mac", "2026-10-27")
        .unwrap();
    assert_eq!(taken.master().unwrap(), master);
    assert_eq!(taken.kit.unwrap().device, "New Mac");
    assert_eq!(store.list("").unwrap(), objects, "nothing written");
}

/// A link carries the kit, so a device that joins after it was saved doesn't ask; one from
/// before reads as not saved; a connection with words typed keeps everything but its key.
#[test]
fn the_kit_travels_in_links_and_words_change_only_the_key() {
    let bucket = tempfile::tempdir().unwrap();
    let mut mac = minted(bucket.path(), "mac-token", "Mac", &[1; 32]);
    assert_eq!(Connection::from_link(&mac.link()).unwrap().kit, None);
    mac.kit = Some(pile_sync::connection::Kit {
        saved: "2026-10-27".into(),
        device: "Mac".into(),
    });
    assert_eq!(Connection::from_link(&mac.link()).unwrap().kit, mac.kit);

    let other = mac.clone().with_master(&[2; 32]);
    assert_eq!(other.master().unwrap(), [2; 32]);
    assert_eq!(
        Connection {
            key: mac.key.clone(),
            ..other.clone()
        },
        mac
    );
    assert_eq!(other.words().unwrap(), phrase::words(&[2; 32]));
}
