//! Two devices syncing a pile through one bucket (a folder standing in for R2): pages travel,
//! writing on both merges, pages started on both for the same day end up side by side, a page
//! open on one is left to its window, and nothing readable reaches the bucket.

mod common;

use std::fs;

use common::{Device, MAC, PHONE, files, now};
use pile_core::{Doc, Src};
use pile_sync::{FolderStore, Keys};

#[test]
fn a_pile_travels_writing_merges_and_the_bucket_reads_as_noise() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    common::travels(&store, &Keys::new(&[42; 32]), || {
        files(bucket.path())
            .iter()
            .map(|f| fs::read(f).unwrap())
            .collect()
    });
}

#[test]
fn today_started_on_both_devices_is_one_page() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[1; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    let day = "2026-10-19".parse().unwrap();
    for (device, line) in [(&mac, "mac\n"), (&phone, "phone\n")] {
        let (mut doc, _) = Doc::open_day(&device.pile, day, &now()).unwrap();
        doc.update(line, Src::Key, &now(), &now()).unwrap();
        doc.close(&now()).unwrap();
    }
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    let page = mac.read("days/2026-10-19.md").unwrap();
    assert_eq!(
        phone.read("days/2026-10-19.md").as_deref(),
        Some(page.as_str())
    );
    assert!(
        page.ends_with("\n\nmac\nphone\n") || page.ends_with("\n\nphone\nmac\n"),
        "{page:?}"
    );
    assert_eq!(page.matches("id: ").count(), 1, "one frontmatter");
}

#[test]
fn pages_made_on_both_before_day_ids_end_up_side_by_side() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[2; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // Day pages as older builds made them: a random id each, made at different moments.
    fs::create_dir_all(mac.path("days")).unwrap();
    fs::create_dir_all(phone.path("days")).unwrap();
    let older = "---\nid: 01M4AAAAAAAAAAAAAAAAAAAAAA\ncreated: 2026-10-17T08:00:00+05:30\n---\n\nfrom the mac\n";
    let newer = "---\nid: 01M4BBBBBBBBBBBBBBBBBBBBBB\ncreated: 2026-10-17T09:00:00+05:30\n---\n\nfrom the phone\n";
    fs::write(mac.path("days/2026-10-17.md"), older).unwrap();
    fs::write(phone.path("days/2026-10-17.md"), newer).unwrap();
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    for device in [&mac, &phone] {
        assert_eq!(
            device.read("days/2026-10-17.md").as_deref(),
            Some(older),
            "{}",
            device.name
        );
        assert_eq!(
            device.read("days/2026-10-17.iphone.md").as_deref(),
            Some(newer),
            "{}",
            device.name
        );
    }
}

#[test]
fn a_page_open_here_is_left_to_its_window() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[3; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    mac.write("note.md", |_| "start\n".into());
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    phone.write("note.md", |b| format!("{b}phone\n"));
    phone.sync(&store, &keys);

    let (mut open, _) = Doc::open(mac.path("note.md"), &mac.pile, &now()).unwrap();
    let report = mac.sync(&store, &keys);
    assert_eq!(report.open, [mac.path("note.md")]);
    assert_eq!(
        open.body(),
        "start\n",
        "untouched until its window takes it in"
    );
    let ops = open.take_in(&now()).unwrap();
    assert!(!ops.is_empty());
    assert_eq!(open.body(), "start\nphone\n");
}

#[test]
fn the_day_you_were_already_writing_keeps_its_place_over_one_with_the_dates_id() {
    let bucket = tempfile::tempdir().unwrap();
    let store = FolderStore::new(bucket.path());
    let keys = Keys::new(&[4; 32]);
    let mac = Device::new(MAC, "Mac");
    let phone = Device::new(PHONE, "iPhone");
    // The Mac's page for the day, made by an older build this morning (an id later than the
    // date's midnight); the phone starts the same day with the date's id.
    fs::create_dir_all(mac.path("days")).unwrap();
    let morning = "---\nid: 01M58ZZZZZZZZZZZZZZZZZZZZZ\ncreated: 2026-10-18T07:00:00+05:30\n---\n\nmorning pages\n";
    fs::write(mac.path("days/2026-10-18.md"), morning).unwrap();
    let (mut doc, _) = Doc::open_day(&phone.pile, "2026-10-18".parse().unwrap(), &now()).unwrap();
    doc.update("on the phone\n", Src::Key, &now(), &now())
        .unwrap();
    doc.close(&now()).unwrap();
    mac.sync(&store, &keys);
    phone.sync(&store, &keys);
    mac.sync(&store, &keys);
    for device in [&mac, &phone] {
        assert_eq!(
            device.read("days/2026-10-18.md").as_deref(),
            Some(morning),
            "{}",
            device.name
        );
        assert!(
            device
                .read("days/2026-10-18.iphone.md")
                .is_some_and(|t| t.ends_with("on the phone\n")),
            "{}",
            device.name
        );
    }
}
