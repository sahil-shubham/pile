//! Writing from another device arriving on a page that's open and being typed in
//! (`PLAN-sync.md` Sync 3): it lands as changes from elsewhere, so the caret stays on your own
//! text, ⌘Z takes back only what you typed here, nothing of it is logged as this device's, and
//! both devices end with the same text. It lands without the window waiting on the writer, and
//! typing while it's on its way is kept, with the other device's writing landing after. The
//! other device is a second pile with its own writer, its history carried over as folders (what
//! a carrier will do); through a real (headless) window.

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
        self.cx.update(|cx| self.pad.read(cx).selection(cx).end)
    }

    fn place_caret(&mut self, at: usize) {
        let pad = self.pad.clone();
        self.cx.update(|cx| {
            pad.update(cx, |pad, cx| pad.set_selection(at..at, cx))
        });
        self.cx.run_until_parked();
    }

    /// Asks for the other device's writing, as a sync or the window coming forward does.
    fn ask_take_in(&mut self) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.take_in_elsewhere(window, cx))
            })
            .unwrap();
    }

    /// Waits for what was asked for to land: the writer works it out on its own thread, and the
    /// page looks for it on its clock, which moves no faster than real time meanwhile (a clock
    /// running ahead of the writer's thread ages the page's notices past their life).
    fn land(&mut self) {
        let step = Duration::from_millis(10);
        for _ in 0..1000 {
            if !self.cx.update(|cx| self.pad.read(cx).taking_in()) {
                return;
            }
            std::thread::sleep(step);
            self.cx.executor().advance_clock(step);
            self.cx.run_until_parked();
        }
        panic!("the other device's writing never landed");
    }

    fn take_in(&mut self) {
        self.ask_take_in();
        self.land();
    }

    fn doc_id(&self) -> String {
        let text = fs::read_to_string(&self.note).unwrap();
        pile_core::doc::doc_id(&Page::parse(&text), &self.note, &self.pile)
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
    app.take_in();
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
    app.take_in();
    assert_eq!(app.body(), merged);
}

#[gpui_kit::test]
fn typing_while_the_phones_writing_is_on_its_way_keeps_both(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, &dir.path().canonicalize().unwrap());
    let phone = Phone::new();
    let doc = app.doc_id();
    app.place_caret(START.len());
    app.input("mac line");
    app.settle();
    phone.write(|body| body.replace("# Saturday", "# Saturday, rain"));
    carry(&phone.pile, &app.pile, &doc);

    // Asked for; before the page looks at what the writer worked out, typing at the top moves
    // everything the phone's change is about. The writer waits for the page meanwhile: if the
    // page waited for the writer anywhere on this path, the test would never end.
    app.place_caret(0);
    app.ask_take_in();
    app.input("Hi ");
    assert_eq!(
        app.body(),
        format!("Hi {START}mac line"),
        "nothing landed yet"
    );
    app.land();
    let merged = "Hi # Saturday, rain\n\nshared start\nmac line";
    assert_eq!(app.body(), merged);
    assert_eq!(app.caret(), 3, "the caret is still after what you typed");
    app.settle();
    assert_eq!(fs::read_to_string(&app.note).unwrap(), merged, "saved");
    assert_eq!(
        app.typed_here(),
        ["mac line", "Hi "],
        "the phone's change isn't logged as this device's"
    );

    // Again, the typing still unsent when the page looks: the writer has worked it out (the
    // real wait), and the page looks before its next save tick sends the typing.
    carry(&app.pile, &phone.pile, &doc);
    phone.write(|body| body.replace("shared start", "shared start, sunny"));
    carry(&phone.pile, &app.pile, &doc);
    app.place_caret(0);
    app.ask_take_in();
    std::thread::sleep(Duration::from_millis(200));
    app.cx.executor().advance_clock(Duration::from_millis(50));
    app.input("Oh ");
    app.cx.executor().advance_clock(Duration::from_millis(50));
    app.cx.run_until_parked();
    app.land();
    let merged = "Oh Hi # Saturday, rain\n\nshared start, sunny\nmac line";
    assert_eq!(app.body(), merged);
    app.settle();
    assert_eq!(app.typed_here(), ["mac line", "Hi ", "Oh "]);

    carry(&app.pile, &phone.pile, &doc);
    phone.write(|body| body.to_owned());
    assert_eq!(phone.file(), merged, "both agree");
}

/// A device's first sync: pile shows today's page, empty (no file before its first keystroke),
/// and the other device's writing of the day arrives; the window takes it in as it would any,
/// and typing goes on after it, saved with it.
#[gpui_kit::test]
fn todays_page_shown_empty_takes_in_the_other_devices_writing_of_the_day(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, &dir.path().canonicalize().unwrap());
    let day = now().date();
    let pad = app.pad.clone();
    app.cx
        .update_window(app.window, |_, window, cx| pad.update(cx, |pad, cx| pad.show(Shown::Day(day), window, cx)))
        .unwrap();
    app.cx.run_until_parked();
    let path = app.pile.day_page(day);
    assert!(!path.exists(), "nothing typed yet");

    let phone = Phone::new();
    let (mut today, _) = Doc::open_day(&phone.pile, day, &now()).unwrap();
    today.update("Written on the phone.\n", Src::Key, &now(), &now()).unwrap();
    today.close(&now()).unwrap();
    carry(&phone.pile, &app.pile, &pile_core::page::day_id(day).to_string());
    app.take_in();
    assert!(app.body().ends_with("Written on the phone.\n"), "{:?}", app.body());

    let end = app.body().len();
    app.place_caret(end);
    app.input("Typed here.\n");
    app.settle();
    let file = fs::read_to_string(&path).unwrap();
    assert!(file.ends_with("Written on the phone.\nTyped here.\n"), "{file:?}");
    assert_eq!(file.matches("id: ").count(), 1, "one frontmatter: {file:?}");
}

#[gpui_kit::test]
fn where_a_thread_sits_is_kept_as_soon_as_the_phones_writing_lands(cx: &mut TestAppContext) {
    use pile::thread::{Meta, load_meta, quote_at, save_meta};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let private = PileDir::new(root.join("Pile"), MAC).private();
    let about = START.find("shared start").unwrap();
    let place = about..about + "shared start".len();
    let meta = Meta {
        about: Some("note.md".into()),
        range: Some([place.start, place.end]),
        quote: Some(quote_at(START, &place)),
        ..Meta::default()
    };
    save_meta(&private, "thread", &meta).unwrap();
    let mut app = launch(cx, &root);
    let phone = Phone::new();
    let doc = app.doc_id();
    app.place_caret(START.len());
    app.input("mac line");
    app.settle();
    phone.write(|body| body.replace("# Saturday", "# Saturday, rain"));
    carry(&phone.pile, &app.pile, &doc);

    app.take_in();
    let moved = place.start + ", rain".len()..place.end + ", rain".len();
    assert_eq!(
        app.body()[moved.clone()].to_string(),
        "shared start",
        "the thread's text moved"
    );
    assert_eq!(
        load_meta(&private, "thread").range,
        Some([moved.start, moved.end]),
        "kept on disk without waiting for a save"
    );
}
