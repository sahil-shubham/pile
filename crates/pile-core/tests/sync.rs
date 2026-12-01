//! Two devices writing one page, their histories carried between them as folders (what a folder
//! carrier or R2 will do, `docs/PLAN-sync.md` Sync 5): each takes in what the other wrote, on
//! opening and while the page is open, and both end with the same text. While the page is open
//! its writer takes in in two steps, the merge worked out and then taken only onto the text it
//! was worked out from, and an editor that typed meanwhile or went away loses nothing.

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use jiff::Zoned;
use pile_core::doc::Opened;
use pile_core::log::{self, Record, Src};
use pile_core::writer::Writer;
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

/// The Mac with the page open, and the phone's writing carried over: `(mac, doc, phone)`.
fn open_with_the_phones_writing() -> (Device, Doc, Device) {
    let start = "shared start\n";
    let mac = Device::new(MAC, start);
    let phone = Device::new(PHONE, start);
    mac.write("shared start\nmac\n");
    phone.receive(&mac);
    phone.write("phone\nshared start\nmac\n");
    let (doc, _) = mac.open();
    mac.receive(&phone);
    (mac, doc, phone)
}

/// The inserted text of each edit the Mac logged as its own.
fn typed_on_the_mac(mac: &Device) -> Vec<String> {
    log::history(&mac.pile.private(), MAC, &only_doc(&mac.pile))
        .unwrap()
        .into_iter()
        .filter_map(|r| match r {
            Record::Edit { ops, .. } => Some(ops[0].text.clone()),
            _ => None,
        })
        .filter(|t| !t.is_empty())
        .collect()
}

fn merges(mac: &Device) -> usize {
    log::history(&mac.pile.private(), MAC, &only_doc(&mac.pile))
        .unwrap()
        .iter()
        .filter(|r| matches!(r, Record::Merge { .. }))
        .count()
}

#[test]
fn a_merge_is_taken_only_onto_the_text_it_was_worked_out_from() {
    let (mac, mut doc, _phone) = open_with_the_phones_writing();
    let incoming = doc
        .incoming(&now())
        .unwrap()
        .expect("the phone's line is new");
    assert_eq!(
        mac.file(),
        "shared start\nmac\n",
        "working it out writes nothing"
    );
    // Typing lands between working the merge out and taking it.
    doc.update("shared start\nmac, more\n", Src::Key, &now(), &now())
        .unwrap();
    let refused = doc.take(incoming, &now()).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::InvalidData);
    assert_eq!(
        doc.body(),
        "shared start\nmac, more\n",
        "the typing is kept"
    );
    assert_eq!(merges(&mac), 0);

    // Worked out again, onto the typing, it's taken.
    let incoming = doc.incoming(&now()).unwrap().unwrap();
    let mut applied = doc.text();
    assert!(log::apply(&mut applied, incoming.ops()));
    doc.take(incoming, &now()).unwrap();
    assert_eq!(doc.body(), "phone\nshared start\nmac, more\n");
    assert_eq!(applied, doc.text());
    assert_eq!(merges(&mac), 1);
}

#[test]
fn typing_sent_while_a_take_in_waits_is_recorded_after_the_merge_as_typing_alone() {
    let (mac, doc, _phone) = open_with_the_phones_writing();
    let writer = Writer::spawn(doc, |_| {});
    let take_in = writer.take_in();
    let ops = take_in.arrival().unwrap().ops;
    let mut body = "shared start\nmac\n".to_owned();
    assert!(log::apply(&mut body, &ops));
    assert_eq!(body, "phone\nshared start\nmac\n");
    // The editor applies the ops, then types; the typing reaches the writer after the merge.
    assert!(take_in.apply());
    writer.update(format!("{body}typed\n"), Src::Key, now());
    writer.close().unwrap();

    assert_eq!(mac.file(), "phone\nshared start\nmac\ntyped\n");
    assert_eq!(merges(&mac), 1);
    assert_eq!(
        typed_on_the_mac(&mac),
        ["mac\n", "typed\n"],
        "the phone's line isn't logged as the Mac's"
    );
}

#[test]
fn a_take_in_the_editor_drops_leaves_the_page_and_the_typing_sent_meanwhile() {
    let (mac, doc, _phone) = open_with_the_phones_writing();
    let writer = Writer::spawn(doc, |_| {});
    let take_in = writer.take_in();
    assert!(!take_in.arrival().unwrap().ops.is_empty());
    // Typing went out before the ops came back: the editor calls the take-in off.
    writer.update("shared start\nmac, typed\n".into(), Src::Key, now());
    drop(take_in);
    writer.save();
    writer.settle();
    assert_eq!(mac.file(), "shared start\nmac, typed\n");
    assert_eq!(merges(&mac), 0);

    // Asked again, it lands onto the typing.
    let take_in = writer.take_in();
    let mut body = "shared start\nmac, typed\n".to_owned();
    assert!(log::apply(&mut body, &take_in.arrival().unwrap().ops));
    assert!(take_in.apply());
    writer.close().unwrap();
    assert_eq!(body, "phone\nshared start\nmac, typed\n");
    assert_eq!(mac.file(), body);
    assert_eq!(merges(&mac), 1);
    assert!(
        typed_on_the_mac(&mac).iter().all(|t| !t.contains("phone")),
        "{:?}",
        typed_on_the_mac(&mac)
    );
}

/// Runs `f` on its own thread; panics if it hasn't finished in 10 seconds.
fn finishes<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(f());
    });
    result
        .recv_timeout(Duration::from_secs(10))
        .unwrap_or_else(|_| panic!("{what} never finished"))
}

#[test]
fn a_writer_closing_or_settling_while_a_take_in_waits_calls_it_off() {
    let (mac, doc, _phone) = open_with_the_phones_writing();
    let writer = Writer::spawn(doc, |_| {});
    let take_in = writer.take_in();
    assert!(!take_in.arrival().unwrap().ops.is_empty());
    // The editor still holds the take-in, undecided; settling must not wait on it.
    let writer = finishes("settling", move || {
        writer.settle();
        writer
    });
    assert!(!take_in.apply(), "called off: the editor applies nothing");

    let take_in = writer.take_in();
    assert!(!take_in.arrival().unwrap().ops.is_empty());
    finishes("closing", move || writer.close()).unwrap();
    assert!(!take_in.apply());
    assert_eq!(mac.file(), "shared start\nmac\n");
    assert_eq!(merges(&mac), 0);
}

#[test]
fn pages_that_started_different_on_two_devices_merge_line_by_line() {
    let mac = Device::new(MAC, "alpha\n");
    let phone = Device::new(PHONE, "alpha\ngamma\n");
    mac.write("alpha\nbeta\n");
    let (doc, _) = phone.open();
    doc.close(&now()).unwrap();

    phone.receive(&mac);
    let (doc, opened) = phone.open();
    assert_eq!(opened, Opened::Normal);
    doc.close(&now()).unwrap();
    let merged = phone.file();
    for line in ["alpha", "beta", "gamma"] {
        assert_eq!(
            merged.lines().filter(|l| *l == line).count(),
            1,
            "{line:?} once in {merged:?}"
        );
    }

    mac.receive(&phone);
    let (doc, _) = mac.open();
    doc.close(&now()).unwrap();
    assert_eq!(mac.file(), merged, "both devices end with the same text");
}

const TABLET: &str = "01JA0000000000000000000002";

#[test]
fn writing_from_a_device_whose_history_breaks_is_left_out_and_the_rest_merges() {
    let start = "shared start\n";
    let mac = Device::new(MAC, start);
    let phone = Device::new(PHONE, start);
    let tablet = Device::new(TABLET, start);
    phone.write("shared start\none\n");
    phone.write("shared start\none\ntwo\n");
    phone.write("shared start\none\ntwo\nthree\n");
    tablet.write("tablet\nshared start\n");
    let (mut doc, _) = mac.open();
    mac.receive(&phone);
    mac.receive(&tablet);
    // The phone's "two" is lost on the way: a gap in its history.
    let segment = mac
        .pile
        .private()
        .join("log")
        .join(only_doc(&mac.pile))
        .join(PHONE)
        .join("2026-10-18.log");
    let bytes = fs::read(&segment).unwrap();
    let kept: Vec<u8> = bytes
        .split_inclusive(|b| *b == b'\n')
        .filter(|line| !line.windows(3).any(|w| w == b"two"))
        .flatten()
        .copied()
        .collect();
    assert!(kept.len() < bytes.len());
    fs::write(&segment, kept).unwrap();

    let incoming = doc
        .incoming(&now())
        .unwrap()
        .expect("the tablet's writing and the phone's first");
    assert_eq!(incoming.problems().len(), 1, "{:?}", incoming.problems());
    assert!(incoming.problems()[0].starts_with(PHONE));
    doc.take(incoming, &now()).unwrap();
    assert_eq!(doc.body(), "tablet\nshared start\none\n");
}
