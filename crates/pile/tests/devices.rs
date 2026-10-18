//! Writing from another device arriving on a page that's open and being typed in
//! (`PLAN-sync.md` Sync 3): it lands as changes from elsewhere, so the caret stays on your own
//! text, ⌘Z takes back only what you typed here, nothing of it is logged as this device's, and
//! both devices end with the same text. The other device is a second pile with its own writer,
//! its history carried over as folders (what a carrier will do); through a real (headless) window.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use pile::pad::{Pad, Shown};
use pile_core::log::{Record, history};
use pile_core::time::now;
use pile_core::{Doc, Page, PileDir, Src};

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const PHONE: &str = "01JA0000000000000000000001";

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

/// `from`'s history of the note and its snapshots, as a carrier would bring them to `to`.
fn carry(from: &PileDir, to: &PileDir, doc: &str) {
    let theirs = from.private().join("log").join(doc).join(from.writer());
    let mine = to.private().join("log").join(doc).join(from.writer());
    let _ = fs::remove_dir_all(&mine);
    copy(&theirs, &mine);
    copy(
        &from.private().join("objects"),
        &to.private().join("objects"),
    );
}

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
    note: PathBuf,
}

const START: &str = "# Saturday\n\nshared start\n";

fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), MAC);
    pile.ensure().unwrap();
    let note = pile.root().join("note.md");
    fs::write(&note, START).unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let pile = cx.update(|cx| pile::windows::pile(cx));
    let note = pile.root().join("note.md");
    cx.update_window(main.window, |_, window, cx| {
        main.pad.update(cx, |pad, cx| {
            pad.show(Shown::File(note.clone()), window, cx)
        })
    })
    .unwrap();
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
        note,
    }
}

impl App<'_> {
    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
    }

    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn caret(&mut self) -> usize {
        self.cx
            .update(|cx| self.pad.read(cx).editor().read(cx).selected_range().end)
    }

    fn place_caret(&mut self, at: usize) {
        let pad = self.pad.clone();
        self.cx.update(|cx| {
            pad.update(cx, |pad, cx| {
                pad.editor()
                    .update(cx, |editor, cx| editor.set_selected_range(at..at, cx))
            })
        });
        self.cx.run_until_parked();
    }

    fn take_in(&mut self) -> usize {
        let pad = self.pad.clone();
        let landed = self
            .cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.take_in_elsewhere(window, cx))
            })
            .unwrap();
        self.cx.run_until_parked();
        landed
    }

    fn doc_id(&self) -> String {
        let text = fs::read_to_string(&self.note).unwrap();
        pile_core::doc::doc_id(&Page::parse(&text), &self.note, &self.pile.private())
    }

    /// What this device logged as its own: the inserted text of each edit.
    fn typed_here(&self) -> Vec<String> {
        history(&self.pile.private(), MAC, &self.doc_id())
            .unwrap()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { ops, .. } => Some(ops[0].text.clone()),
                _ => None,
            })
            .filter(|t| !t.is_empty())
            .collect()
    }
}

/// The phone: the same note, its own pile and writer.
struct Phone {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Phone {
    fn new() -> Phone {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path().canonicalize().unwrap(), PHONE);
        pile.ensure().unwrap();
        fs::write(pile.root().join("note.md"), START).unwrap();
        Phone { _dir: dir, pile }
    }

    fn write(&self, body: impl FnOnce(&str) -> String) {
        let (mut doc, _) = Doc::open(self.pile.root().join("note.md"), &self.pile, &now()).unwrap();
        let next = body(doc.body());
        doc.update(&next, Src::Key, &now(), &now()).unwrap();
        doc.close(&now()).unwrap();
    }

    fn file(&self) -> String {
        fs::read_to_string(self.pile.root().join("note.md")).unwrap()
    }
}

#[gpui_kit::test]
fn the_phones_writing_lands_on_the_open_page_around_your_caret(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, &dir.path().canonicalize().unwrap());
    let phone = Phone::new();
    let doc = app.doc_id();

    // On the Mac: a line at the end, the caret staying there.
    let end = START.len();
    app.place_caret(end);
    app.input("mac line");
    app.settle();
    // Offline on the phone: a line above, and a word changed in the heading.
    phone.write(|body| body.replace("# Saturday\n\n", "# Saturday, rain\n\nphone line\n"));
    carry(&phone.pile, &app.pile, &doc);

    let caret_text_before = app.caret();
    assert_eq!(
        app.body()[..caret_text_before].to_string(),
        format!("{START}mac line")
    );
    assert!(app.take_in() > 0);
    let merged = "# Saturday, rain\n\nphone line\nshared start\nmac line";
    assert_eq!(app.body(), merged);
    assert_eq!(
        app.caret(),
        merged.len(),
        "the caret is still after what you typed"
    );
    app.settle();
    assert_eq!(fs::read_to_string(&app.note).unwrap(), merged, "saved");

    // ⌘Z takes back what you typed here, not the phone's lines; ⇧⌘Z puts it back.
    app.keys("cmd-z");
    assert_eq!(app.body(), "# Saturday, rain\n\nphone line\nshared start\n");
    app.keys("cmd-shift-z");
    assert_eq!(app.body(), merged);
    app.settle();
    assert_eq!(
        app.typed_here(),
        ["mac line", "mac line"],
        "this device logged only its own typing (undone and redone), none of the phone's"
    );

    // The phone takes in the Mac's and both have the same text.
    carry(&app.pile, &phone.pile, &doc);
    phone.write(|body| body.to_owned());
    assert_eq!(phone.file(), merged);

    // Nothing new: nothing lands.
    assert_eq!(app.take_in(), 0);
}
