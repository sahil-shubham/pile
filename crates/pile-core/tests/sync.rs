//! Two devices writing one page, their histories carried between them as folders (what a folder
//! carrier or R2 will do, `docs/PLAN-sync.md` Sync 5): each takes in what the other wrote, on
//! opening and while the page is open, and both end with the same text.

use std::fs;
use std::path::Path;

use jiff::Zoned;
use pile_core::doc::Opened;
use pile_core::log::{self, Record, Src};
use pile_core::{Doc, PileDir};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const PHONE: &str = "01JA0000000000000000000001";

fn now() -> Zoned {
    "2026-10-18T09:00:00[Asia/Kolkata]".parse().unwrap()
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Device {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Device {
    fn new(writer: &str, start: &str) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path().canonicalize().unwrap(), writer);
        pile.ensure().unwrap();
        fs::write(pile.root().join("note.md"), start).unwrap();
        Device { _dir: dir, pile }
    }

    fn path(&self) -> std::path::PathBuf {
        self.pile.root().join("note.md")
    }

    fn open(&self) -> (Doc, Opened) {
        Doc::open(self.path(), &self.pile, &now()).unwrap()
    }

    fn write(&self, body: &str) {
        let (mut doc, _) = self.open();
        doc.update(body, Src::Key, &now(), &now()).unwrap();
        doc.close(&now()).unwrap();
    }

    fn file(&self) -> String {
        fs::read_to_string(self.path()).unwrap()
    }

    /// The other device's history and snapshots arrive here, as a carrier would bring them.
    fn receive(&self, from: &Device) {
        let doc = only_doc(&from.pile);
        let writer = from.pile.writer();
        let theirs = from.pile.private().join("log").join(&doc).join(writer);
        let mine = self.pile.private().join("log").join(&doc).join(writer);
        let _ = fs::remove_dir_all(&mine);
        copy(&theirs, &mine);
        copy(
            &from.pile.private().join("objects"),
            &self.pile.private().join("objects"),
        );
    }
}

fn only_doc(pile: &PileDir) -> String {
    let mut ids: Vec<String> = fs::read_dir(pile.private().join("log"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(ids.len(), 1, "{ids:?}");
    ids.pop().unwrap()
}

#[test]
fn two_devices_take_in_each_others_writing_and_agree() {
    let start = "shared start\n";
    let mac = Device::new(MAC, start);
    let phone = Device::new(PHONE, start);
    // Offline on both.
    mac.write("shared start\nfrom the mac\n");
    phone.write("from the phone\nshared start\n");

    // Each takes in the other's on opening.
    mac.receive(&phone);
    phone.receive(&mac);
    let (doc, opened) = mac.open();
    assert_eq!(opened, Opened::Normal);
    drop(doc);
    let (doc, _) = phone.open();
    drop(doc);
    let both = "from the phone\nshared start\nfrom the mac\n";
    assert_eq!(mac.file(), both);
    assert_eq!(phone.file(), both);

    // Taking in again brings nothing new; reopening replays the merge from the log alone.
    let (mut doc, _) = mac.open();
    assert_eq!(doc.take_in(&now()).unwrap(), []);
    assert_eq!(doc.body(), both);
    // The Mac keeps the page open and types; the phone writes meanwhile.
    doc.update(
        &format!("{both}more from the mac\n"),
        Src::Key,
        &now(),
        &now(),
    )
    .unwrap();
    phone.receive(&mac);
    phone.write("from the phone, edited\nshared start\nfrom the mac\nmore from the mac\n");
    mac.receive(&phone);
    let before = doc.body().to_owned();
    let ops = doc.take_in(&now()).unwrap();
    assert!(!ops.is_empty());
    let mut applied = before;
    assert!(
        log::apply(&mut applied, &ops),
        "the ops apply to the body the editor has"
    );
    let after = "from the phone, edited\nshared start\nfrom the mac\nmore from the mac\n";
    assert_eq!(applied, after);
    assert_eq!(doc.body(), after);
    assert_eq!(mac.file(), after, "saved");
    doc.close(&now()).unwrap();

    // The Mac's log records the merge, and the phone, taking in the Mac's, agrees.
    let records = log::history(&mac.pile.private(), MAC, &only_doc(&mac.pile)).unwrap();
    assert!(records.iter().any(|r| matches!(r, Record::Merge { .. })));
    phone.receive(&mac);
    drop(phone.open());
    assert_eq!(phone.file(), after);
}

#[test]
fn a_history_that_doesnt_fit_is_refused_and_the_text_kept() {
    let start = "shared start\n";
    let mac = Device::new(MAC, start);
    let phone = Device::new(PHONE, start);
    phone.write("shared start\nphone\n");
    mac.receive(&phone);
    drop(mac.open());
    assert_eq!(mac.file(), "shared start\nphone\n");

    // Another device writing as the same phone (a cloned disk) brings a different history under
    // the same name: what the Mac took in no longer fits it.
    let clone = Device::new(PHONE, start);
    clone.write("shared start\nclone\n");
    clone.write("shared start\nclone, more\n");
    mac.receive(&clone);
    let (doc, opened) = mac.open();
    assert!(matches!(opened, Opened::Unmerged(_)), "{opened:?}");
    assert_eq!(doc.body(), "shared start\nphone\n", "the text is kept");
}
