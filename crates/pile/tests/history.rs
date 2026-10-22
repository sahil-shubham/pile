//! A page's history in the picker (⌘⇧H), as a person uses it: the moments writing paused, newest
//! first; the preview showing the page as it was; Enter putting it back as one edit ⌘Z takes
//! back; and the notices that point to it. Through a real (headless) window and the real key
//! bindings, on a pile in a temporary folder whose history was written beforehand at known
//! times.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use jiff::{ToSpan, Zoned};
use pile::pad::{Pad, Shown};
use pile::quick_open::Mode;
use pile_core::time::now;
use pile_core::{Doc, PileDir, Src};

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

fn pile_in(dir: &Path) -> PileDir {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    pile
}

/// `minutes` ago.
fn ago(minutes: i64) -> Zoned {
    now().checked_sub(minutes.minutes()).unwrap()
}

/// A note written in two sittings: "Plums" and "Pears" a minute apart, then "Figs" twenty
/// minutes later.
fn written_note(pile: &PileDir) -> PathBuf {
    let path = pile.root().join("notes/Fruit.md");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    Doc::create_page(&path, pile, "", &ago(60))
        .unwrap()
        .unwrap();
    let (mut doc, _) = Doc::open(path.clone(), pile, &ago(60)).unwrap();
    for (minutes, body) in [
        (59, "Plums\n"),
        (58, "Plums\nPears\n"),
        (38, "Plums\nPears\nFigs\n"),
    ] {
        doc.update(body, Src::Key, &ago(minutes), &ago(minutes))
            .unwrap();
    }
    doc.close(&ago(38)).unwrap();
    path
}

/// Opens the main window on `pile`, then `path` in it.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir, path: Option<&Path>) -> App<'a> {
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let mut app = App {
        cx,
        window: main.window,
        pad: main.pad,
    };
    if let Some(path) = path {
        let (pad, path) = (app.pad.clone(), path.to_path_buf());
        app.cx
            .update_window(app.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(Shown::File(path), window, cx))
            })
            .unwrap();
        app.settle();
    }
    app
}

impl App<'_> {
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.settle();
    }

    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn picker<T>(&mut self, read: impl FnOnce(&pile::quick_open::QuickOpen) -> T) -> Option<T> {
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            pad.quick_open_panel().map(|panel| read(panel.read(cx)))
        })
    }

    fn labels(&mut self) -> Vec<String> {
        self.picker(|p| p.matches().into_iter().map(|(_, l)| l).collect())
            .unwrap_or_default()
    }
}

#[gpui_kit::test]
fn history_lists_where_writing_paused_and_restores_a_moment_undoably(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = written_note(&pile);
    let mut app = launch(cx, &pile, Some(&note));
    assert_eq!(app.body(), "Plums\nPears\nFigs\n");

    app.keys("cmd-shift-h");
    assert_eq!(app.picker(|p| p.mode()), Some(Mode::History));
    let labels = app.labels();
    assert_eq!(labels.len(), 2, "two sittings: {labels:?}");
    assert!(labels[0].ends_with("You +5"), "newest first: {labels:?}");
    assert!(labels[1].contains("You +"), "{labels:?}");

    // The older moment, previewed as the page was then, from where it differs from now.
    app.keys("down down");
    assert_eq!(app.picker(|p| p.selected()), Some(1));
    assert_eq!(
        app.picker(|p| p.preview_text()).flatten(),
        Some(vec!["Plums".to_owned(), "Pears".to_owned()])
    );
    assert_eq!(
        app.picker(|p| p.previewed())
            .flatten()
            .map(|(path, _)| path),
        Some(note)
    );

    app.keys("enter");
    assert!(app.picker(|_| ()).is_none(), "the picker closes");
    assert_eq!(app.body(), "Plums\nPears\n");
    let notice = app.notice().unwrap();
    assert!(
        notice.starts_with("Restored the page as it was ")
            && notice.ends_with(". ⌘Z takes it back."),
        "{notice}"
    );

    // One edit: ⌘Z takes it all back.
    app.keys("cmd-z");
    assert_eq!(app.body(), "Plums\nPears\nFigs\n");

    // The restore and its undo are your writing, in the history like any other.
    app.keys("cmd-shift-h");
    assert!(app.labels()[0].starts_with("Today "), "{:?}", app.labels());
    assert!(app.labels()[0].contains("You +5 −5"), "{:?}", app.labels());
}

#[gpui_kit::test]
fn restoring_the_page_as_it_is_changes_nothing(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = written_note(&pile);
    let mut app = launch(cx, &pile, Some(&note));

    app.keys("cmd-shift-h");
    app.keys("down");
    assert_eq!(
        app.picker(|p| p.preview_text()).flatten().unwrap()[0],
        "Plums"
    );
    app.keys("enter");
    assert_eq!(app.body(), "Plums\nPears\nFigs\n");
    assert_eq!(app.notice(), None);
}

#[gpui_kit::test]
fn the_filter_narrows_the_moments_by_their_label(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = written_note(&pile);
    let mut app = launch(cx, &pile, Some(&note));

    app.keys("cmd-shift-h");
    app.cx.simulate_input(app.window, "+5");
    app.settle();
    let labels = app.labels();
    assert_eq!(labels.len(), 1, "{labels:?}");
    assert!(labels[0].ends_with("You +5"));
}

#[gpui_kit::test]
fn a_day_without_a_page_has_no_history(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let mut app = launch(cx, &pile, None);

    app.keys("cmd-shift-h");
    assert!(app.picker(|_| ()).is_none());
    assert_eq!(app.notice().as_deref(), Some("Nothing written here yet"));
}

#[gpui_kit::test]
fn recovered_writing_points_to_the_history(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = written_note(&pile);
    // Typing that reached the history but not the file: pile quit before saving it.
    let (mut doc, _) = Doc::open(note.clone(), &pile, &ago(10)).unwrap();
    doc.update("Plums\nPears\nFigs\nDates\n", Src::Key, &ago(10), &ago(10))
        .unwrap();
    drop(doc);

    let mut app = launch(cx, &pile, Some(&note));
    assert_eq!(app.body(), "Plums\nPears\nFigs\nDates\n");
    assert_eq!(
        app.notice().as_deref(),
        Some("Recovered writing that hadn't been saved yet. ⌘⇧H shows its history.")
    );
}

#[gpui_kit::test]
fn writing_kept_aside_in_a_conflict_is_highlighted_in_the_history(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = written_note(&pile);
    // Unsaved typing here, and meanwhile the file changed elsewhere.
    let (mut doc, _) = Doc::open(note.clone(), &pile, &ago(10)).unwrap();
    doc.update("Plums\nPears\nFigs\nMine\n", Src::Key, &ago(10), &ago(10))
        .unwrap();
    drop(doc);
    let text = std::fs::read_to_string(&note).unwrap();
    std::fs::write(&note, text.replace("Figs\n", "Figs\nTheirs\n")).unwrap();

    let mut app = launch(cx, &pile, Some(&note));
    assert_eq!(
        app.notice().as_deref(),
        Some(
            "This page changed outside pile while you had unsaved writing. \
             Your version is kept in its history: ⌘⇧H."
        )
    );
    app.keys("cmd-shift-h");
    assert_eq!(app.picker(|p| p.browsing()), Some(true));
    let preview = app.picker(|p| p.preview_text()).flatten().unwrap();
    assert!(preview.contains(&"Mine".to_owned()), "{preview:?}");
}

#[gpui_kit::test]
fn the_moment_before_a_merge_restores_the_page_without_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let pile = pile_in(dir.path());
    let note = pile.root().join("notes/Fruit.md");
    std::fs::create_dir_all(note.parent().unwrap()).unwrap();
    Doc::create_page(&note, &pile, "", &ago(60))
        .unwrap()
        .unwrap();
    let (mut doc, _) = Doc::open(note.clone(), &pile, &ago(60)).unwrap();
    doc.update("Plums\n", Src::Key, &ago(59), &ago(59)).unwrap();
    doc.close(&ago(59)).unwrap();
    // Another device's writing merged in, recorded under the same sequence number as the edit
    // before it.
    let text = std::fs::read_to_string(&note).unwrap();
    let id = pile_core::doc::doc_id(&pile_core::Page::parse(&text), &note, &pile);
    let (mut log, _) =
        pile_core::DocLog::open(&pile.private(), pile.writer(), &id, &note, &ago(40)).unwrap();
    let merged = format!("{text}Kiwis\n");
    let op = pile_core::log::Op {
        from: text.len(),
        to: text.len(),
        text: "Kiwis\n".into(),
        removed: None,
    };
    log.merged(vec![("other".into(), 1)], vec![op], &merged, &ago(40))
        .unwrap();
    log.sync().unwrap();
    drop(log);

    let mut app = launch(cx, &pile, Some(&note));
    assert_eq!(app.body(), "Plums\nKiwis\n");
    app.keys("cmd-shift-h");
    let labels = app.labels();
    assert!(labels[0].ends_with("Another device +6"), "{labels:?}");
    app.keys("down");
    app.keys("down");
    assert_eq!(
        app.picker(|p| p.preview_text()).flatten(),
        Some(vec!["Plums".to_owned()])
    );
    app.keys("enter");
    assert_eq!(app.body(), "Plums\n");
}
