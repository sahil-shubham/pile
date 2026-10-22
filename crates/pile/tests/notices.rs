//! The notice under the title bar, and how long it stays: that something was done goes after a
//! few seconds or once you type; that something didn't work stays until you type; what's true of
//! the page shown (writing recovered on opening) stays as long as the page does. Through a real
//! (headless) window, on a pile in a temporary folder, on the executor's clock.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use pile::pad::{Pad, Shown};
use pile_core::time::now;
use pile_core::{Doc, PileDir, Src};

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(50);
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn note(&self, name: &str, text: &str) -> PathBuf {
        let path = self.pile.root().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn show(&mut self, path: PathBuf) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(Shown::File(path), window, cx))
            })
            .unwrap();
        self.wait(50);
    }

    fn trash_it(&mut self) {
        self.cx.dispatch_action(self.window, pile::MoveToTrash);
        self.wait(50);
    }
}

#[gpui_kit::test]
fn a_notice_that_something_was_done_goes_after_a_few_seconds_or_once_you_type(
    cx: &mut TestAppContext,
) {
    let trash = tempfile::tempdir().unwrap();
    cx.update(|cx| cx.set_global(pile::thread::TrashDir(trash.path().to_path_buf())));
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    let plan = app.note("Plan.md", "a plan\n");
    app.show(plan);
    app.trash_it();
    let moved = Some("Moved “Plan.md” to the Trash".to_owned());
    assert_eq!(app.notice(), moved);
    app.wait(3_000);
    assert_eq!(app.notice(), moved, "still up after three seconds");
    app.wait(2_000);
    assert_eq!(app.notice(), None, "gone after a few");

    let list = app.note("List.md", "a list\n");
    app.show(list);
    app.trash_it();
    app.wait(1_000);
    assert!(app.notice().is_some());
    app.type_text("t");
    assert_eq!(app.notice(), None, "typing takes it away");
}

#[gpui_kit::test]
fn a_notice_that_something_failed_stays_until_you_type(cx: &mut TestAppContext) {
    // The "Trash" is a file, so nothing can go into it.
    let blocked = tempfile::NamedTempFile::new().unwrap();
    cx.update(|cx| cx.set_global(pile::thread::TrashDir(blocked.path().to_path_buf())));
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let plan = app.note("Plan.md", "a plan\n");
    app.show(plan);

    app.trash_it();
    let failed = |notice: Option<String>| {
        notice.is_some_and(|n| n.starts_with("Couldn't move “Plan.md” to the Trash"))
    };
    assert!(failed(app.notice()));
    app.wait(30_000);
    assert!(failed(app.notice()), "still up after half a minute");
    app.type_text("!");
    assert_eq!(app.notice(), None, "typing takes it away");
}

#[gpui_kit::test]
fn a_notice_about_the_page_stays_while_its_shown(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // Typing that reached the history but not the file: pile quit before saving it.
    let note = app.pile.root().join("Fruit.md");
    Doc::create_page(&note, &app.pile, "Plums\n", &now())
        .unwrap()
        .unwrap();
    let (mut doc, _) = Doc::open(note.clone(), &app.pile, &now()).unwrap();
    doc.update("Plums\nPears\n", Src::Key, &now(), &now())
        .unwrap();
    drop(doc);

    app.show(note);
    let recovered = |notice: Option<String>| {
        notice.is_some_and(|n| n.starts_with("Recovered writing that hadn't been saved yet."))
    };
    assert!(recovered(app.notice()));
    app.wait(30_000);
    app.type_text("Figs");
    assert!(recovered(app.notice()), "there while the page is");

    let other = app.note("Other.md", "other\n");
    app.show(other);
    assert_eq!(app.notice(), None, "another page, another state");
}
