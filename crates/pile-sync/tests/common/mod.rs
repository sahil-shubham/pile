//! Two devices and the scenario every store must carry (`devices.rs` on a folder, `s3.rs` on a
//! real bucket).
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use pile_core::{Doc, PileDir, Src};
use pile_sync::{Keys, Report, Store, Sync};

pub const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
pub const PHONE: &str = "01JA0000000000000000000001";

pub fn now() -> Zoned {
    "2026-10-18T09:00:00[Asia/Kolkata]".parse().unwrap()
}

pub struct Device {
    _dir: tempfile::TempDir,
    pub pile: PileDir,
    pub name: &'static str,
}

impl Device {
    pub fn new(writer: &str, name: &'static str) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), writer);
        pile.ensure().unwrap();
        Device {
            _dir: dir,
            pile,
            name,
        }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.pile.root().join(rel)
    }

    pub fn read(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.path(rel)).ok()
    }

    /// Opens a page (made if missing), sets its body, and closes it, as typing would.
    pub fn write(&self, rel: &str, body: impl FnOnce(&str) -> String) {
        let (mut doc, _) = Doc::open(self.path(rel), &self.pile, &now()).unwrap();
        let next = body(doc.body());
        doc.update(&next, Src::Key, &now(), &now()).unwrap();
        doc.close(&now()).unwrap();
    }

    pub fn sync(&self, store: &dyn Store, keys: &Keys) -> Report {
        let report = Sync::new(&self.pile, store, keys, self.name)
            .run(&now())
            .unwrap();
        assert!(
            report.problems.is_empty(),
            "{}: {:?}",
            self.name,
            report.problems
        );
        report
    }
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() {
            out.extend(files(&entry.path()));
        } else {
            out.push(entry.path());
        }
    }
    out
}

/// A pile travels from the Mac to an empty phone, writing on both merges, and the bucket shows
/// nothing readable (`seen`: every object's bytes, as the bucket holds them).
pub fn travels(store: &dyn Store, keys: &Keys, seen: impl Fn() -> Vec<Vec<u8>>) {
    let mac = Device::new(MAC, "Sahil's MacBook Pro");
    let phone = Device::new(PHONE, "iPhone");

    // The Mac's pile before sync: a note pile never opened, and one with history.
    fs::create_dir_all(mac.path("notes")).unwrap();
    fs::write(
        mac.path("notes/lease.md"),
        "# Lease\n\nCall about the deposit.\n",
    )
    .unwrap();
    mac.write("notes/river.md", |_| "The river was low and gold.\n".into());
    mac.sync(store, keys);

    // The phone has none of it, and gets all of it.
    let report = phone.sync(store, keys);
    assert_eq!(report.made.len(), 2, "{report:?}");
    assert_eq!(phone.read("notes/lease.md"), mac.read("notes/lease.md"));
    assert_eq!(phone.read("notes/river.md"), mac.read("notes/river.md"));

    // Offline on both, then both sync: each has the other's writing.
    mac.write("notes/river.md", |b| format!("{b}Walked home after.\n"));
    phone.write("notes/river.md", |b| format!("Saturday.\n{b}"));
    phone.write("notes/new.md", |_| "Written on the phone.\n".into());
    phone.sync(store, keys);
    mac.sync(store, keys);
    phone.sync(store, keys);
    let both = "Saturday.\nThe river was low and gold.\nWalked home after.\n";
    assert_eq!(mac.read("notes/river.md").as_deref(), Some(both));
    assert_eq!(phone.read("notes/river.md").as_deref(), Some(both));
    assert_eq!(
        mac.read("notes/new.md").as_deref(),
        Some("Written on the phone.\n")
    );

    // Nothing readable left either device.
    for bytes in seen() {
        for word in [&b"river"[..], b"Lease", b"phone", b"notes/"] {
            assert!(
                !bytes.windows(word.len()).any(|w| w == word),
                "the bucket shows {word:?}"
            );
        }
    }

    // What's left to say is said once; then both go quiet.
    mac.sync(store, keys);
    phone.sync(store, keys);
    let quiet = mac.sync(store, keys);
    assert_eq!(
        (quiet.sent, quiet.updated.len(), quiet.made.len()),
        (0, 0, 0)
    );
    let quiet = phone.sync(store, keys);
    assert_eq!(
        (quiet.sent, quiet.updated.len(), quiet.made.len()),
        (0, 0, 0)
    );
}
