//! Making and renaming notes through the picker, as a person does it: ⌘N names a new note (or
//! finds the one already called that), ⌘P offers to make the note it can't find, and Rename moves
//! the page's file with its history. Through a real (headless) window and the real key
//! bindings, on a pile in a temporary folder.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use pile::pad::{Pad, Shown};
use pile::quick_open::Mode;
use pile_core::PileDir;
use pile_core::page::Page;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

/// A pile with two notes, opened as the app opens it (on today).
fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    for (rel, text) in [
        ("notes/Bio-Hackathon.md", "# Bio-Hackathon\n"),
        ("notes/Reading.md", "Books.\n"),
    ] {
        let path = pile.root().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let pile = cx.update(|cx| pile::windows::pile(cx));
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.settle();
    }

    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn show(&mut self, path: PathBuf) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(Shown::File(path), window, cx))
            })
            .unwrap();
        self.settle();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn caret(&mut self) -> usize {
        self.cx.update(|cx| self.pad.read(cx).caret(cx))
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn mode(&mut self) -> Option<Mode> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.quick_open_panel().map(|panel| panel.read(cx).mode())
        })
    }

    fn labels(&mut self) -> Vec<String> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.quick_open_panel().map_or_else(Vec::new, |panel| {
                panel
                    .read(cx)
                    .matches()
                    .into_iter()
                    .map(|(_, l)| l)
                    .collect()
            })
        })
    }

    fn picker_note(&mut self) -> Option<&'static str> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.quick_open_panel()
                .and_then(|panel| panel.read(cx).note(cx))
        })
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.pile.root().join(rel)
    }

    fn rename(&mut self) {
        self.cx.dispatch_action(self.window, pile::RenameNote);
        self.settle();
    }
}

#[gpui_kit::test]
fn cmd_n_makes_a_note_and_opens_it_ready_to_write(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    app.keys("cmd-n");
    assert_eq!(app.mode(), Some(Mode::NewNote));
    // Before a name, nothing to choose: Enter doesn't open some other note.
    assert!(app.labels().is_empty(), "{:?}", app.labels());
    let before = app.shown();
    app.keys("enter");
    assert_eq!((app.mode(), app.shown()), (Some(Mode::NewNote), before));
    app.type_text("Groceries");
    assert_eq!(app.labels()[0], "New note “Groceries”");
    app.keys("enter");

    let path = app.path("notes/Groceries.md");
    assert_eq!(app.mode(), None);
    assert_eq!(app.shown(), Some(Shown::File(path.clone())));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(Page::parse(&text).id().is_some(), "a pile page: {text}");
    assert_eq!((app.body(), app.caret()), (String::new(), 0));
    app.type_text("Milk");
    assert_eq!(app.body(), "Milk");
}

#[gpui_kit::test]
fn a_name_already_taken_opens_that_note(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    app.keys("cmd-n");
    app.type_text("reading");
    assert_eq!(app.labels(), ["notes/Reading.md"], "nothing new to make");
    app.keys("enter");
    assert_eq!(app.shown(), Some(Shown::File(app.path("notes/Reading.md"))));
    assert_eq!(app.body(), "Books.\n");
}

#[gpui_kit::test]
fn a_name_that_cant_be_a_note_says_why(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.keys("cmd-n");
    app.type_text("a/b");
    assert_eq!(app.picker_note(), Some("A name can't have / \\ or :"));
    assert!(app.labels().iter().all(|l| !l.starts_with("New note")));
    app.keys("enter");
    assert_eq!(app.mode(), Some(Mode::NewNote), "nothing to choose");
    assert!(!app.path("notes/a").exists());
}

#[gpui_kit::test]
fn cmd_p_offers_to_make_a_note_it_cant_find(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    app.keys("cmd-p");
    app.type_text("Plums");
    assert_eq!(app.labels(), ["New note “Plums”"]);
    app.keys("enter");
    let path = app.path("notes/Plums.md");
    assert!(path.exists());
    assert_eq!(app.shown(), Some(Shown::File(path)));

    // A file of that name is there: nothing to make.
    app.keys("cmd-p");
    app.type_text("reading");
    assert!(app.labels().iter().all(|l| !l.starts_with("New note")));
}

#[gpui_kit::test]
fn renaming_moves_the_file_with_its_history_and_caret(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let from = app.path("notes/Reading.md");
    app.show(from.clone());
    app.keys("cmd-down");
    app.type_text("Maps.\n");
    let caret = app.caret();

    app.rename();
    assert_eq!(app.mode(), Some(Mode::Rename));
    // The name is all selected: typing replaces it.
    app.type_text("Books");
    assert_eq!(app.labels(), ["Rename to “Books”"]);
    app.keys("enter");

    let to = app.path("notes/Books.md");
    assert!(!from.exists());
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "Books.\nMaps.\n");
    assert_eq!(app.shown(), Some(Shown::File(to.clone())));
    assert_eq!(
        (app.body(), app.caret()),
        ("Books.\nMaps.\n".to_owned(), caret)
    );

    // The history is the renamed file's: the edit made before the rename is in it.
    let text = std::fs::read_to_string(&to).unwrap();
    let id = pile_core::doc::doc_id(&Page::parse(&text), &to, &app.pile);
    let history = pile_core::log::history(&app.pile.private(), app.pile.writer(), &id).unwrap();
    assert!(
        history.iter().any(|r| matches!(
            r,
            pile_core::log::Record::Edit { ops, .. } if ops.iter().any(|op| op.text.contains("Maps"))
        )),
        "{history:?}"
    );
}

#[gpui_kit::test]
fn renaming_refuses_a_taken_name_and_day_pages(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    // Today's page, as the app opens.
    app.type_text("Morning.");
    app.rename();
    assert_eq!(app.mode(), None);
    assert_eq!(
        app.notice().as_deref(),
        Some("Day pages are named by their date")
    );

    let from = app.path("notes/Reading.md");
    app.show(from.clone());
    app.rename();
    app.type_text("Bio-Hackathon");
    assert_eq!(app.picker_note(), Some("A file has that name already"));
    assert!(app.labels().is_empty());
    app.keys("enter");
    assert_eq!(app.mode(), Some(Mode::Rename));
    assert!(from.exists());
}
