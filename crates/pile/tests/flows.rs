//! Whole user flows through the real window and key bindings: writing a morning's page with
//! corrections, quitting and coming back, a crash mid-sentence, edits made elsewhere, pasting, and
//! clearing the page. Every flow ends by checking the three places writing lives agree: what's on
//! screen, the file on disk, and the edit log.
//!
//! Typing goes through `simulate_input`/`simulate_keystrokes` (real keystrokes, real bindings) with
//! the clock advanced between words, as a person types.

use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, ClipboardItem, Entity, TestAppContext, VisualTestContext,
};
use pile::pad::{Pad, SaveState};
use pile_core::doc::doc_id;
use pile_core::log::{Record, Target, history, state_at};
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::{now, set_now};
use pile_core::{PileDir, Src};

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

/// Launches pile on `pile`, as the binary does.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> App<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    let (window, pad) = (main.window, main.pad);
    cx.run_until_parked();
    App { cx, window, pad }
}

impl App<'_> {
    /// Types like a person: word by word, with a short pause after each.
    fn type_text(&mut self, text: &str) {
        for word in text.split_inclusive(' ') {
            for line in word.split_inclusive('\n') {
                let (chars, newline) = match line.strip_suffix('\n') {
                    Some(chars) => (chars, true),
                    None => (line, false),
                };
                if !chars.is_empty() {
                    self.cx.simulate_input(self.window, chars);
                }
                if newline {
                    self.cx.simulate_keystrokes(self.window, "enter");
                }
            }
            self.wait(90);
        }
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(90);
    }

    /// Lets `ms` pass. The writer thread runs on real time, so waiting also lets it finish what it
    /// was sent, as it would have in that time, and delivers its results.
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    /// Stops typing long enough for the autosave.
    fn pause(&mut self) {
        self.wait(1_000);
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn caret(&mut self) -> usize {
        self.cx.update(|cx| self.pad.read(cx).caret(cx))
    }

    fn save_state(&mut self) -> SaveState {
        self.cx.update(|cx| self.pad.read(cx).save_state().clone())
    }

    /// What the caret's line says about its last change, if anything: (where it's drawn, text).
    fn line_age(&mut self) -> Option<(usize, String)> {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.read(cx)
                    .line_age(window, cx)
                    .map(|(at, label)| (at, label.to_string()))
            })
            .unwrap()
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn quit(self) {
        self.cx.update(|cx| cx.shutdown());
        self.cx.run_until_parked();
    }
}

struct Disk {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Disk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        Disk { _dir: dir, pile }
    }

    fn page_path(&self) -> std::path::PathBuf {
        self.pile.day_page(day_of(&now()))
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        std::fs::read(self.page_path()).ok()
    }

    fn page(&self) -> Page {
        Page::parse(&String::from_utf8(self.bytes().expect("page exists")).unwrap())
    }

    fn records(&self) -> Vec<Record> {
        let page = self.page();
        history(
            &self.pile.private(),
            self.pile.writer(),
            &doc_id(&page, &self.page_path(), &self.pile),
        )
        .unwrap()
    }

    fn sources(&self) -> Vec<Src> {
        self.records()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { src, .. } => Some(src),
                _ => None,
            })
            .collect()
    }

    /// The screen, the file and the log agree, and every save in the log matches a state the log
    /// can rebuild.
    fn assert_consistent(&self, on_screen: &str) {
        let page = self.page();
        assert_eq!(page.body(), on_screen, "the file holds what's on screen");
        let id = doc_id(&page, &self.page_path(), &self.pile);
        let private = self.pile.private();
        let records = self.records();
        let last = records.iter().map(Record::seq).max().unwrap();
        let (_, latest) = state_at(&private, self.pile.writer(), &id, Target::Seq(last))
            .unwrap()
            .unwrap();
        assert_eq!(
            latest,
            page.text(),
            "the log rebuilds the file byte for byte"
        );
        for record in &records {
            if let Record::Save { s, h, .. } = record {
                let (_, text) = state_at(&private, self.pile.writer(), &id, Target::Seq(*s))
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    &pile_core::log::state_hash(&text),
                    h,
                    "save at seq {s} matches its state"
                );
            }
        }
    }
}

/// Writing that failed to reach the log (here its folder can't be written) is kept in the editor
/// and settled once the disk works again: quitting then saves all of it, not only what got into
/// the page before the first failure.
#[gpui_kit::test]
fn writing_that_failed_to_log_is_all_saved_once_the_disk_works_again(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt;
    let disk = Disk::new();
    let log = disk.pile.private().join("log");
    std::fs::create_dir_all(&log).unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o500)).unwrap();
    let mut app = launch(cx, &disk.pile);
    app.type_text("first ");
    app.wait(200);
    assert!(matches!(app.save_state(), SaveState::Failed(_)));
    app.type_text("second");
    app.wait(200);
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o755)).unwrap();
    app.quit();
    assert_eq!(disk.page().body(), "first second");
}

/// Makes the pile's edit log a folder pile can't write: no typing reaches the history.
fn refuse_the_log(disk: &Disk) {
    use std::os::unix::fs::PermissionsExt;
    let log = disk.pile.private().join("log");
    std::fs::create_dir_all(&log).unwrap();
    std::fs::set_permissions(&log, std::fs::Permissions::from_mode(0o500)).unwrap();
}

/// The texts pile kept aside in `.pile/unsaved/` of pages it let go of unsaved, sorted.
fn kept_aside(disk: &Disk) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(disk.pile.private().join("unsaved")) else {
        return Vec::new();
    };
    let mut texts: Vec<String> = files
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    texts.sort();
    texts
}

/// Closing a window whose writing can't reach the history doesn't lose it: the window stays open
/// once, with the text kept aside in `.pile/unsaved/` and the page saying where; closing it again
/// closes it, keeping no second copy of the same text.
#[gpui_kit::test]
fn closing_a_page_that_cant_be_saved_keeps_its_text_aside_first(cx: &mut TestAppContext) {
    let disk = Disk::new();
    refuse_the_log(&disk);
    let mut app = launch(cx, &disk.pile);
    app.type_text("only on screen");
    app.wait(200);
    assert!(matches!(app.save_state(), SaveState::Failed(_)));

    let mut window = VisualTestContext::from_window(app.window, app.cx);
    assert!(!window.simulate_close(), "the window stays open");
    let kept = kept_aside(&disk);
    assert!(
        matches!(kept.as_slice(), [text] if text.ends_with("only on screen")),
        "{kept:?}"
    );
    let notice = app.notice().unwrap_or_default();
    assert!(notice.contains(".pile/unsaved/"), "{notice}");

    assert!(window.simulate_close(), "closing again closes it");
    assert_eq!(kept_aside(&disk).len(), 1, "the same text isn't kept twice");
}

/// ⌘Q likewise: pile stays open once, with the text kept aside and the page saying where. A quit
/// that can't be held back (the Dock's, logging out) keeps aside what was typed since.
#[gpui_kit::test]
fn quitting_while_a_page_cant_be_saved_keeps_its_text_aside(cx: &mut TestAppContext) {
    let disk = Disk::new();
    refuse_the_log(&disk);
    let mut app = launch(cx, &disk.pile);
    app.type_text("first words");
    app.wait(200);
    app.cx.dispatch_action(app.window, pile::Quit);
    app.cx.run_until_parked();
    let notice = app.notice().unwrap_or_default();
    assert!(notice.contains(".pile/unsaved/"), "{notice}");
    assert_eq!(kept_aside(&disk).len(), 1);

    app.type_text(", then more");
    app.wait(200);
    app.quit();
    let kept = kept_aside(&disk);
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(
        kept.iter()
            .any(|text| text.ends_with("first words, then more")),
        "{kept:?}"
    );
}

/// Going to another page while this one can't be saved keeps its text aside too, and the page
/// shown next says where.
#[gpui_kit::test]
fn leaving_a_page_that_cant_be_saved_keeps_its_text_aside(cx: &mut TestAppContext) {
    let disk = Disk::new();
    refuse_the_log(&disk);
    let mut app = launch(cx, &disk.pile);
    app.type_text("left behind");
    app.wait(200);
    let yesterday = day_of(&now()).yesterday().unwrap();
    let pad = app.pad.clone();
    app.cx
        .update_window(app.window, |_, window, cx| {
            pad.update(cx, |pad, cx| {
                pad.show(pile::pad::Shown::Day(yesterday), window, cx)
            })
        })
        .unwrap();
    app.wait(50);
    let notice = app.notice().unwrap_or_default();
    assert!(
        notice.contains("couldn't be saved") && notice.contains(".pile/unsaved/"),
        "{notice}"
    );
    let kept = kept_aside(&disk);
    assert!(
        matches!(kept.as_slice(), [text] if text.ends_with("left behind")),
        "{kept:?}"
    );
}

/// The caret a window keeps for each page is a place in its body: coming back to a note whose
/// frontmatter changed meanwhile (another tool rewrote `created`) finds it on the same text.
#[gpui_kit::test]
fn a_remembered_caret_is_on_the_same_text_when_the_frontmatter_changed(cx: &mut TestAppContext) {
    use pile::pad::Shown;
    let disk = Disk::new();
    let note = disk.pile.root().join("note.md");
    let id = ulid::Ulid::from_parts(1_760_000_000_000, 7);
    let front = |created: &str| format!("---\nid: {id}\ncreated: {created}\n---\n\n");
    std::fs::write(&note, front("2026-10-08T09:14:03+05:30") + "hello world").unwrap();
    let mut app = launch(cx, &disk.pile);
    let show = |app: &mut App, shown: Shown| {
        let pad = app.pad.clone();
        app.cx
            .update_window(app.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx))
            })
            .unwrap();
        app.wait(50);
    };
    show(&mut app, Shown::File(note.clone()));
    let pad = app.pad.clone();
    app.cx.update(|cx| pad.update(cx, |pad, cx| pad.set_selection(6..6, cx)));
    show(&mut app, Shown::Day(day_of(&now())));
    std::fs::write(&note, front("2026-10-08") + "hello world").unwrap();
    show(&mut app, Shown::File(note));
    assert_eq!(app.body(), "hello world");
    assert_eq!(app.caret(), 6, "before \"world\"");
}

/// With Vim keys, `gg` goes to the page's first line and `k` from there opens pile's frontmatter
/// above it, as ↑ does (PLAN-editor D26); Esc in Normal mode folds it away again.
#[gpui_kit::test]
fn in_vim_k_from_the_first_line_opens_the_frontmatter(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("one\ntwo\nthree");
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    let open = |app: &mut App| app.cx.update(|cx| app.pad.read(cx).frontmatter_open(cx));
    app.keys("escape g g");
    assert_eq!(app.caret(), 0, "the page's first line");
    assert!(!open(&mut app));
    app.keys("k");
    assert!(open(&mut app), "k from the first line goes up into it");
    app.keys("escape");
    assert!(!open(&mut app), "Esc folds it away");
    assert_eq!(app.caret(), 0);
}

#[gpui_kit::test]
fn a_morning_of_writing_ends_up_on_disk_and_in_history(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    assert_eq!(app.save_state(), SaveState::Empty);
    assert!(
        disk.bytes().is_none(),
        "opening an empty day writes nothing"
    );

    app.type_text("Slept badly. Coffee first, then the hard thing.\n\n");
    // The list continues itself; a second Enter on the empty item ends it.
    app.type_text("Today:\n- finish the edit log\ncall the bank\n");
    app.keys("enter");
    // A typo, fixed with backspace, then a whole word removed with option-backspace.
    app.type_text("Notes on teh");
    app.keys("backspace backspace backspace");
    app.type_text("the plan: keep it boring boring");
    app.keys("alt-backspace");
    app.keys("backspace");
    assert!(
        app.body()
            .ends_with("- call the bank\n\nNotes on the plan: keep it boring")
    );

    // Go back up to the end of the list and add an item: the bullet comes by itself.
    app.keys("up up end");
    app.keys("enter");
    app.type_text("read the gpui-base docs");
    // Change of mind, then back again.
    app.keys("cmd-z");
    app.keys("cmd-shift-z");
    app.pause();

    let body = app.body();
    assert!(
        body.contains("- finish the edit log\n- call the bank\n- read the gpui-base docs"),
        "{body}"
    );
    assert!(matches!(app.save_state(), SaveState::Saved));
    disk.assert_consistent(&body);
    let sources = disk.sources();
    let front = disk.page().text().len() - disk.page().body().len();
    assert!(
        matches!(
            disk.records().first(),
            Some(Record::Snap { why: pile_core::log::SnapWhy::Base, len, .. }) if *len == front
        ),
        "the page's history starts from its frontmatter, which the date decides"
    );
    assert_eq!(sources.first(), Some(&Src::Key), "then your typing");
    assert!(
        sources.contains(&Src::Key) && sources.contains(&Src::Undo) && sources.contains(&Src::Redo)
    );
}

#[gpui_kit::test]
fn quitting_and_coming_back_restores_the_page_exactly(
    cx: &mut TestAppContext,
    cx2: &mut TestAppContext,
) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("First thought of the day.\nSecond line");
    // Quit the instant the last key lands: no tick, no autosave has seen it.
    app.cx.simulate_input(app.window, ".");
    app.quit();
    let before = disk.bytes().unwrap();
    assert_eq!(
        disk.page().body(),
        "First thought of the day.\nSecond line.",
        "quitting saves everything typed, including the last keystroke"
    );

    let mut app = launch(cx2, &disk.pile);
    assert_eq!(app.body(), "First thought of the day.\nSecond line.");
    assert_eq!(
        app.caret(),
        app.body().len(),
        "the caret waits at the end of the pile"
    );
    assert_eq!(app.notice(), None);
    app.pause();
    assert_eq!(
        disk.bytes().unwrap(),
        before,
        "opening and waiting rewrites nothing"
    );

    app.type_text("\nAnd a third, after lunch.");
    app.pause();
    assert!(
        app.body()
            .ends_with("Second line.\nAnd a third, after lunch.")
    );
    disk.assert_consistent(&app.body());
}

#[gpui_kit::test]
fn a_crash_mid_sentence_loses_nothing_that_was_logged(
    cx: &mut TestAppContext,
    cx2: &mut TestAppContext,
) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Saved part. ");
    app.pause();
    // Keep typing, and "crash" after the log has the words but before the file does:
    // the second instance opens while the first never got to save.
    app.type_text("Unsaved part that only the log has");
    assert_eq!(app.save_state(), SaveState::Pending);
    assert_eq!(disk.page().body(), "Saved part. ");

    // The crash: the first pile's hold on its files dies with it.
    pile_core::doc::forget_open_files(disk.pile.root());
    let mut after = launch(cx2, &disk.pile);
    assert_eq!(
        after.body(),
        "Saved part. Unsaved part that only the log has"
    );
    assert!(after.notice().is_some_and(|n| n.contains("Recovered")));
    assert_eq!(
        disk.page().body(),
        after.body(),
        "recovered writing is saved straight away"
    );
    disk.assert_consistent(&after.body());
}

#[gpui_kit::test]
fn edits_made_elsewhere_while_pile_was_closed_show_up(
    cx: &mut TestAppContext,
    cx2: &mut TestAppContext,
) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Written in pile.");
    app.quit();

    // Another editor appends a line.
    let mut text = String::from_utf8(disk.bytes().unwrap()).unwrap();
    text.push_str("\nAdded in another editor.");
    std::fs::write(disk.page_path(), &text).unwrap();

    let mut app = launch(cx2, &disk.pile);
    assert_eq!(app.body(), "Written in pile.\nAdded in another editor.");
    assert_eq!(
        app.notice(),
        None,
        "a clean external change needs no notice"
    );
    assert!(disk.sources().contains(&Src::Ext));
    app.type_text(" Back in pile.");
    app.pause();
    disk.assert_consistent(&app.body());
}

/// Adds `text` to the end of the file at `path` as `printf … >>` does: in place.
fn append(path: &std::path::Path, text: &str) {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}

impl App<'_> {
    fn go_back(&mut self) {
        gpui_kit::VisualTestContext::from_window(self.window, self.cx).deactivate_window();
        self.cx.run_until_parked();
    }

    fn come_forward(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.cx.run_until_parked();
    }

    /// Waits for writing from elsewhere to land: the writer works it out on its own thread, and
    /// the page looks for it on its clock, which moves no faster than real time meanwhile: a
    /// clock running ahead of the writer's thread would age a notice the landing shows
    /// (`Lasts::Briefly`, 4 s) past its life while a busy disk slowed the writer.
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
        panic!("the writing from elsewhere never landed");
    }
}

#[gpui_kit::test]
fn a_page_changed_outside_while_open_updates_when_the_window_comes_forward(
    cx: &mut TestAppContext,
) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Written in pile.");
    app.pause();
    app.go_back();
    append(&disk.page_path(), "\nAdded in another editor.");
    let theirs = disk.bytes().unwrap();

    app.come_forward();
    app.land();
    assert_eq!(app.body(), "Written in pile.\nAdded in another editor.");
    assert_eq!(app.notice(), None, "nothing here was unsaved: nothing to say");
    app.pause();
    assert_eq!(disk.bytes().unwrap(), theirs, "nothing written over it");
    assert!(disk.sources().contains(&Src::Ext));
    disk.assert_consistent(&app.body());

    // The caret stayed where you left it.
    app.type_text(" Back in pile.");
    app.pause();
    assert_eq!(
        disk.page().body(),
        "Written in pile. Back in pile.\nAdded in another editor."
    );
    disk.assert_consistent(&app.body());
}

#[gpui_kit::test]
fn typing_and_a_change_made_outside_meanwhile_both_reach_the_file(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Written in pile.");
    app.pause();
    // Another editor adds a line while pile keeps the page open and its writer types on.
    append(&disk.page_path(), "\nAdded in another editor.");
    app.type_text(" Still typing.");
    // The save finds the file changed: nothing is written over it, the change comes in.
    app.pause();
    app.land();
    app.pause();
    let both = "Written in pile. Still typing.\nAdded in another editor.";
    assert_eq!(app.body(), both);
    assert_eq!(disk.page().body(), both);
    assert!(
        app.notice()
            .is_some_and(|n| n.contains("changed outside pile")),
        "{:?}",
        app.notice()
    );
    assert_eq!(app.save_state(), SaveState::Saved);
    disk.assert_consistent(&app.body());
}

#[gpui_kit::test]
fn a_page_deleted_outside_while_open_is_not_made_again(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Written in pile.");
    app.pause();
    let path = disk.page_path();
    std::fs::remove_file(&path).unwrap();

    app.type_text(" More.");
    app.pause();
    assert!(!path.exists(), "typing doesn't make it again");
    assert!(
        matches!(app.save_state(), SaveState::Failed(why) if why.contains("moved or deleted")),
        "{:?}",
        app.save_state()
    );
    app.go_back();
    app.come_forward();
    app.land();
    assert!(
        app.notice()
            .is_some_and(|n| n.contains("moved or deleted outside pile")),
        "{:?}",
        app.notice()
    );
    assert_eq!(app.body(), "Written in pile. More.", "still on screen");
    app.quit();
    assert!(!path.exists(), "quitting doesn't make it again either");
}

#[gpui_kit::test]
fn a_still_caret_says_when_its_line_changed_and_what_changed_it(
    cx: &mut TestAppContext,
    cx2: &mut TestAppContext,
) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Written in pile.");
    app.quit();
    let mut text = String::from_utf8(disk.bytes().unwrap()).unwrap();
    text.push_str("\nAdded in another editor.");
    std::fs::write(disk.page_path(), &text).unwrap();

    // Back in pile, the caret is at the end of today: the line from the other editor.
    let mut app = launch(cx2, &disk.pile);
    // In front, as the window typed in is: only that one shows the caret.
    app.come_forward();
    assert_eq!(app.line_age(), None, "nothing until the page is still");
    app.wait(1_100);
    let body = app.body();
    assert_eq!(
        app.line_age(),
        Some((body.len(), "Outside pile, just now".to_owned()))
    );

    // Moving hides it; once still, the first line's age comes from the history.
    app.keys("up");
    assert_eq!(app.line_age(), None);
    app.wait(1_100);
    assert_eq!(
        app.line_age(),
        Some(("Written in pile.".len(), "You, just now".to_owned()))
    );

    // Typing hides it too, and a selection keeps it away.
    app.keys("end");
    app.type_text(" More.");
    assert_eq!(app.line_age(), None);
    app.wait(1_100);
    assert_eq!(
        app.line_age(),
        Some(("Written in pile. More.".len(), "You, just now".to_owned()))
    );
    // It goes with the caret: not while the window is behind another (Sahil: "shows even when the caret isn't
    // there anymore"), back when it's in front again; not while focus is out of the page either.
    app.go_back();
    assert_eq!(app.line_age(), None, "the window behind: no caret, no age");
    app.come_forward();
    assert_eq!(
        app.line_age(),
        Some(("Written in pile. More.".len(), "You, just now".to_owned()))
    );
    app.keys("cmd-f");
    assert_eq!(app.line_age(), None, "focus in the find bar: no caret, no age");
    app.keys("escape");
    app.keys("shift-left");
    app.wait(1_100);
    assert_eq!(app.line_age(), None);
}

#[gpui_kit::test]
fn vim_keys_edit_the_page_through_the_log(cx: &mut TestAppContext) {
    use pile_vim::Mode;
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    let _home = vim_home(&mut app, Some("\" Leave Insert mode\ninoremap jk <Esc>\n"));
    let mode = |app: &mut App| app.cx.update(|cx| app.pad.read(cx).vim_mode());
    assert_eq!(mode(&mut app), None, "off until asked for");
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    assert_eq!(mode(&mut app), Some(Mode::Normal));
    assert!(
        pile::settings::Settings::load(&disk.pile).editor.vim,
        "remembered"
    );

    // In Normal mode letters are commands, not text.
    app.keys("x");
    assert_eq!(app.body(), "");
    app.keys("i");
    assert_eq!(mode(&mut app), Some(Mode::Insert));
    app.keys("o n e space t w o space t h r e e escape");
    assert_eq!(app.body(), "one two three");
    assert_eq!(mode(&mut app), Some(Mode::Normal));
    assert_eq!(
        app.caret(),
        "one two thre".len(),
        "on the last character typed"
    );

    app.keys("0 d w");
    assert_eq!(app.body(), "two three");
    app.keys("u");
    assert_eq!(app.body(), "one two three");

    // The writer's `jk` (their `.vimrc`'s `inoremap jk <Esc>`) leaves Insert mode and takes its
    // `j` back.
    app.keys("A space f o j k");
    assert_eq!(app.body(), "one two three fo");
    assert_eq!(mode(&mut app), Some(Mode::Normal));
    app.keys("y y p");
    assert_eq!(app.body(), "one two three fo\none two three fo");
    app.keys("d d");
    assert_eq!(app.body(), "one two three fo");
    app.pause();
    disk.assert_consistent(&app.body());
    assert!(
        disk.sources()
            .iter()
            .all(|s| matches!(s, Src::Key | Src::Meta | Src::Undo)),
        "vim's edits are logged as typing: {:?}",
        disk.sources()
    );

    // Off again: keys type.
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("x");
    assert_eq!(
        app.body(),
        "xone two three fo",
        "typed where `dd` left the caret"
    );
}

/// A home of the writer's own, with this `.vimrc` (or none), read as the app reads one
/// (`vim_config::start`). Kept while it's in use.
fn vim_home(app: &mut App, vimrc: Option<&str>) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    if let Some(vimrc) = vimrc {
        std::fs::write(home.path().join(".vimrc"), vimrc).unwrap();
    }
    let places = pile_vim::config::Places {
        home: home.path().to_path_buf(),
        config_home: home.path().join(".config"),
        pile: None,
    };
    app.cx.update(|cx| pile::vim_config::start(places, cx));
    home
}

/// With no escape in the writer's Vim config, `jk` is typed (a Dutch `-lijk` word stays whole);
/// one added to their `.vimrc` while pile runs is followed from the next check on.
#[gpui_kit::test]
fn vim_leaves_insert_mode_with_the_writers_own_escape_only(cx: &mut TestAppContext) {
    use pile_vim::Mode;
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    let home = vim_home(&mut app, Some("set number\n"));
    let mode = |app: &mut App| app.cx.update(|cx| app.pad.read(cx).vim_mode());
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("i n a t u u r l i j k");
    assert_eq!(app.body(), "natuurlijk");
    assert_eq!(mode(&mut app), Some(Mode::Insert));
    app.keys("escape");

    std::fs::write(home.path().join(".vimrc"), "set number\ninoremap jk <Esc>\n").unwrap();
    app.wait(2_100);
    app.keys("A space j k");
    assert_eq!(app.body(), "natuurlijk ");
    assert_eq!(mode(&mut app), Some(Mode::Normal));

    // Gone from the file again: gone from pile.
    std::fs::remove_file(home.path().join(".vimrc")).unwrap();
    app.wait(2_100);
    app.keys("A j k");
    assert_eq!(app.body(), "natuurlijk jk");
    assert_eq!(mode(&mut app), Some(Mode::Insert));
}

/// A Vim command pile lacks says so under the title bar and does nothing; `:q!` says why it
/// throws nothing away and leaves the window open, with what was written in it.
#[gpui_kit::test]
fn vim_refuses_what_it_lacks_and_q_bang_keeps_the_page(cx: &mut TestAppContext) {
    use pile_vim::Mode;
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("i o n e escape");
    app.keys("m a");
    assert_eq!(app.body(), "one");
    assert_eq!(app.cx.update(|cx| app.pad.read(cx).vim_mode()), Some(Mode::Normal));
    assert_eq!(app.notice().as_deref(), Some("pile's Vim doesn't have marks (ma) yet"));

    app.keys(": q ! enter");
    assert_eq!(app.notice().as_deref(), Some(pile_vim::KEEPS_EVERYTHING));
    assert_eq!(app.body(), "one");
    assert!(
        app.cx.update(|cx| pile::windows::pads(cx).iter().any(|w| w.window == app.window)),
        "the window stays open"
    );
}

/// `/word` and Enter search the page: the caret lands on the next match, and nothing is typed
/// into the page. `n` goes on to the one after; Enter in Normal mode moves down a line.
#[gpui_kit::test]
fn vim_slash_searches_and_enter_runs_it(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("alpha\nbeta pear\ngamma\npear again");
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    let body = app.body();

    app.keys("escape g g / p e a r enter");
    assert_eq!(app.body(), body, "the search typed nothing into the page");
    assert_eq!(app.caret(), "alpha\nbeta ".len(), "on the first pear");
    app.keys("n");
    assert_eq!(app.caret(), "alpha\nbeta pear\ngamma\n".len(), "on the next");

    app.keys("g g enter");
    assert_eq!(app.body(), body);
    assert_eq!(app.caret(), "alpha\n".len(), "Enter moved down a line");
}

/// Edit → Highlight: a selection in green becomes Highlightr's `<mark>`, the caret in it turns it
/// yellow (`==`), Remove takes it away, and ⌘Z takes each step back. The file holds what's on
/// screen, logged like any edit.
#[gpui_kit::test]
fn highlighting_a_selection_in_colours_and_taking_it_away(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("a good idea");
    app.keys("alt-left shift-alt-left");
    app.cx.dispatch_action(app.window, pile::HighlightGreen);
    app.wait(16);
    assert_eq!(
        app.body(),
        "a <mark style=\"background: #BBFABBA6;\">good</mark> idea"
    );

    app.keys("left right");
    app.cx.dispatch_action(app.window, pile::HighlightYellow);
    app.wait(16);
    assert_eq!(app.body(), "a ==good== idea", "the caret's highlight, recoloured");

    app.cx.dispatch_action(app.window, pile::RemoveHighlight);
    app.wait(16);
    assert_eq!(app.body(), "a good idea");
    app.keys("cmd-z");
    assert_eq!(app.body(), "a ==good== idea");
    app.pause();
    disk.assert_consistent(&app.body());
}

/// `u` takes back one Vim change at a time: a whole Insert session together with the command
/// that started it (`o`, `cw`), typed word by word with pauses, and a `3J` that joins in two
/// places. `Space e` and `Space o` open the sidebar on files and the outline, and close it again.
#[gpui_kit::test]
fn vim_undo_takes_back_one_change_at_a_time(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("one two\nthree\nfour");
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    let start = app.body();

    app.keys("escape g g o");
    app.type_text("a new line typed slowly");
    app.keys("escape");
    assert_eq!(app.body(), "one two\na new line typed slowly\nthree\nfour");
    app.keys("u");
    assert_eq!(
        app.body(),
        start,
        "the line and the `o` that opened it, in one step"
    );

    app.keys("g g c w");
    app.type_text("ONE");
    app.keys("escape u");
    assert_eq!(
        app.body(),
        start,
        "`cw` and what replaced the word, in one step"
    );

    app.keys("g g 3 shift-j");
    assert_eq!(app.body(), "one two three four");
    app.keys("u");
    assert_eq!(app.body(), start, "both joins of `3J` in one step");

    app.keys("ctrl-r");
    assert_eq!(app.body(), "one two three four");

    let sidebar = |app: &mut App| {
        app.cx
            .update(|cx| app.pad.read(cx).sidebar().map(|s| s.read(cx).view()))
    };
    app.keys("space e");
    assert_eq!(sidebar(&mut app), Some(pile::sidebar::View::Files));
    app.keys("escape space o");
    assert_eq!(sidebar(&mut app), Some(pile::sidebar::View::Outline));
    app.keys("escape space o");
    assert_eq!(sidebar(&mut app), None, "again from the page closes it");
}

/// An Insert session left open isn't one undo of everything in it: a paste is a step of its own, and
/// so is the writing after the window comes back to the front. An undo that takes back writing from
/// before the last pause says where it's kept, since the next keystroke ends redo. (One ⌘Z once took
/// back a morning's page after hours in Insert mode, and the paste after it ended redo.)
#[gpui_kit::test]
fn an_insert_session_left_open_is_undone_a_piece_at_a_time(cx: &mut TestAppContext) {
    set_now(Some("2026-11-19T12:26[Asia/Kolkata]".parse().unwrap()));
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.come_forward();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("i");
    let morning = "The intro through agents isn't done, the profile db needs its s3 setup and \
                   migration, logo.dev remains, local dev photos don't work, and the emails to \
                   interviewees go out today to get a sense of who to talk to next.";
    app.type_text(morning);
    app.pause();
    app.go_back();
    app.come_forward();
    app.type_text(" Desk mats:");
    app.cx.write_to_clipboard(ClipboardItem::new_string(
        " Kawaii Cats (900x400, ₹1,600)".into(),
    ));
    app.keys("cmd-v");
    app.type_text(" maybe");

    app.keys("cmd-z");
    assert_eq!(
        app.body(),
        format!("{morning} Desk mats: Kawaii Cats (900x400, ₹1,600)"),
        "the typing after the paste"
    );
    app.keys("cmd-z");
    assert_eq!(app.body(), format!("{morning} Desk mats:"), "the paste on its own");
    app.keys("cmd-z");
    assert_eq!(app.body(), morning, "the writing since the window came back");
    assert_eq!(app.notice(), None, "nothing from before a pause was taken back");

    // Ten minutes on, one more ⌘Z takes the morning's writing back, and the page says where it is.
    set_now(Some("2026-11-19T12:36[Asia/Kolkata]".parse().unwrap()));
    app.keys("cmd-z");
    assert_eq!(app.body(), "");
    assert_eq!(
        app.notice().as_deref(),
        Some(
            "Undo took back writing begun at 12:26. ⌘⇧Z brings it back; every version is in the \
             page's history: ⌘⇧H."
        )
    );
    app.keys("cmd-shift-z");
    assert_eq!(app.body(), morning);
    app.pause();
    disk.assert_consistent(&app.body());
    set_now(None);
}

#[gpui_kit::test]
fn pasting_a_block_is_recorded_as_a_paste(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Quote from the article:\n");
    app.cx.write_to_clipboard(ClipboardItem::new_string(
        "> Software is a gas; it expands to fill its container.\n".into(),
    ));
    app.keys("cmd-v");
    app.type_text("Agree.");
    app.pause();

    assert!(
        app.body()
            .contains("> Software is a gas; it expands to fill its container.\nAgree.")
    );
    assert!(disk.sources().contains(&Src::Paste));
    disk.assert_consistent(&app.body());
}

#[gpui_kit::test]
fn clearing_the_page_leaves_an_empty_page_not_a_missing_one(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Something I'll regret writing.");
    app.pause();
    app.keys("cmd-a backspace");
    app.pause();

    assert_eq!(app.body(), "");
    let page = disk.page();
    assert!(page.id().is_some(), "the page and its id stay");
    disk.assert_consistent("");
    // The deleted words are still in the history.
    let id = doc_id(&page, &disk.page_path(), &disk.pile);
    let seqs: Vec<u64> = disk.records().iter().map(Record::seq).collect();
    let earlier = seqs.iter().rev().nth(3).copied().unwrap();
    let (_, then) = state_at(
        &disk.pile.private(),
        disk.pile.writer(),
        &id,
        Target::Seq(earlier),
    )
    .unwrap()
    .unwrap();
    assert!(Page::parse(&then).body().contains("regret"));
}

#[gpui_kit::test]
fn lists_continue_and_end_themselves(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Today:\n- coffee\ncall the bank\n");
    app.keys("enter");
    app.type_text("Back to prose.\n1. first\nsecond\n");
    app.keys("enter");
    app.type_text("- [x] milk\nbread");
    app.pause();

    assert_eq!(
        app.body(),
        "Today:\n- coffee\n- call the bank\n\nBack to prose.\n1. first\n2. second\n\n- [x] milk\n- [ ] bread",
        "items continue (numbers count up, new tasks start open) and an empty item ends the list"
    );
    disk.assert_consistent(&app.body());
    assert!(disk.sources().contains(&Src::Aid));
}

#[gpui_kit::test]
fn tab_nests_an_item_and_shift_tab_brings_it_back(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("- plan\n");
    app.keys("tab");
    app.type_text("detail\n");
    app.keys("shift-tab");
    app.type_text("next");
    app.pause();
    assert_eq!(app.body(), "- plan\n  - detail\n- next");
    disk.assert_consistent(&app.body());
}

/// `Space /` searches the folder; Enter on a hit puts the caret on its line, counting the day
/// page's frontmatter (which the page doesn't show) as the file does.
#[gpui_kit::test]
fn space_slash_finds_a_line_and_opens_the_page_at_it(cx: &mut TestAppContext) {
    use pile::quick_open::Mode;
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("first\nsecond needle\nthird");
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("escape g g");
    assert_eq!(app.caret(), 0);

    let mode = |app: &mut App| {
        app.cx.update(|cx| {
            app.pad
                .read(cx)
                .quick_open_panel()
                .map(|p| p.read(cx).mode())
        })
    };
    app.keys("space /");
    assert_eq!(mode(&mut app), Some(Mode::Text));
    app.cx.simulate_input(app.window, "needle");
    app.wait(100);
    app.keys("enter");
    assert_eq!(mode(&mut app), None, "closed");
    assert_eq!(app.caret(), "first\n".len(), "on the hit's line");

    app.keys("space space");
    assert_eq!(mode(&mut app), Some(Mode::Files));
}

/// Normal mode's block caret is drawn wherever the caret is: at the top, at the end of a page
/// long enough to scroll, on a line found by searching in another note, and on the caret a page
/// had when you come back to it.
#[gpui_kit::test]
fn the_block_caret_shows_on_scrolled_pages_and_after_switching_notes(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let long: Vec<String> = (1..=60).map(|i| format!("line {i}")).collect();
    let other: Vec<String> = (1..=60).map(|i| format!("other {i}")).collect();
    std::fs::create_dir_all(disk.pile.root().join("notes")).unwrap();
    std::fs::write(
        disk.pile.root().join("notes/other.md"),
        format!("# Other\n\n{}\n", other.join("\n")),
    )
    .unwrap();
    std::fs::write(disk.pile.root().join("notes/short.md"), "A short note.\n").unwrap();
    let mut app = launch(cx, &disk.pile);
    // The block is drawn only in the window you're using.
    app.cx
        .update_window(app.window, |_, window, _| window.activate_window())
        .unwrap();
    app.type_text(&long.join("\n"));
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    let block = |app: &mut App| {
        let pad = app.pad.clone();
        app.cx
            .update_window(app.window, |_, window, cx| {
                pad.read(cx).block_caret_at(window, cx).is_some()
            })
            .unwrap()
    };

    app.keys("escape g g");
    assert!(block(&mut app), "at the top");
    app.keys("shift-g");
    assert!(block(&mut app), "at the end, scrolled down");

    // From a short note, search for a line far down a long one and go there: it opens scrolled
    // to that line (the editor must measure the new note, not the short one, to scroll).
    app.keys("space space");
    app.cx.simulate_input(app.window, "short");
    app.wait(100);
    app.keys("enter");
    assert!(block(&mut app), "on the short note");
    app.keys("space /");
    app.cx.simulate_input(app.window, "other 55");
    app.wait(100);
    app.keys("enter");
    assert_eq!(
        app.caret(),
        "# Other\n\n".len() + other[..54].join("\n").len() + 1
    );
    assert!(block(&mut app), "on the found line, far down the note");
    app.keys("cmd-[ cmd-[");
    assert!(block(&mut app), "back on the day page's last line");

    // Another note, from the picker, and back.
    app.keys("space space");
    app.cx.simulate_input(app.window, "other");
    app.wait(100);
    app.keys("enter");
    assert!(block(&mut app), "on the note just opened");
    app.keys("shift-g");
    assert!(block(&mut app), "at its end");
    app.keys("cmd-[");
    assert!(block(&mut app), "back on the day page, where its caret was");
    app.keys("cmd-]");
    assert!(block(&mut app), "forward again, at the other note's end");
}

/// Visual mode keeps the end of the selection that moves in view: `90j` from the top scrolls the
/// page down with it (the selection's start stays where it was, above), and `90k` from the end
/// back up.
#[gpui_kit::test]
fn visual_mode_keeps_the_end_that_moves_in_view(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let lines: Vec<String> = (1..=120).map(|i| format!("line {i}")).collect();
    let mut app = launch(cx, &disk.pile);
    app.type_text(&lines.join("\n"));
    app.pause();
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    let line_start = |n: usize| lines[..n - 1].iter().map(|l| l.len() + 1).sum::<usize>();
    // Whether the start of line `n` is inside the page's box as it's drawn now.
    let shown = |app: &mut App, n: usize| {
        let pad = app.pad.clone();
        app.cx
            .update_window(app.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        app.cx.update(|cx| {
            let view = pad.read(cx).view_bounds(cx);
            pad.read(cx)
                .bounds_at(line_start(n), cx)
                .is_some_and(|at| at.top() >= view.top() && at.bottom() <= view.bottom())
        })
    };

    app.keys("escape g g");
    assert!(shown(&mut app, 1));
    app.keys("shift-v 9 0 j");
    assert!(shown(&mut app, 91), "the moving end, below where the page was");

    app.keys("escape shift-g");
    app.keys("shift-v 9 0 k");
    assert!(shown(&mut app, 30), "and above, going up");
}

/// A tiny real PNG, `w`×`h` pixels of one colour.
fn png(w: u32, h: u32, red: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(w, h, image::Rgba([red, 0, 0, 255]))
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

impl App<'_> {
    /// Every image the page lays out: where it leads, and whether it's drawn.
    fn images(&mut self) -> Vec<(pile::images::Target, bool)> {
        self.cx.update(|cx| {
            let shown = self.pad.read(cx).images_shown(cx);
            shown.into_iter().map(|(t, s)| (t, s == pile_editor::figure::Shows::Image)).collect()
        })
    }
}

/// ⌘V with a screenshot on the clipboard: the image is copied into `assets/` under its content's
/// name, the page gets a relative link on its own line, logged as a paste, and the image shows
/// in a row under its line. Pasting the same image again stores nothing new.
#[gpui_kit::test]
fn a_pasted_screenshot_is_kept_in_the_pile_and_shown(cx: &mut TestAppContext) {
    use pile::images::Target;
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Slept badly.");
    let shot = png(40, 20, 200);
    app.cx
        .write_to_clipboard(ClipboardItem::new_image(&gpui_kit::Image::from_bytes(
            gpui_kit::ImageFormat::Png,
            shot.clone(),
        )));
    app.keys("cmd-v");
    app.wait(200);

    let assets = disk.pile.root().join("assets");
    let stored: Vec<_> = std::fs::read_dir(&assets).unwrap().flatten().collect();
    assert_eq!(stored.len(), 1);
    let file = stored[0].path();
    assert_eq!(std::fs::read(&file).unwrap(), shot, "the bytes, unchanged");
    let name = file.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(
        app.body(),
        format!("Slept badly.\n![image](../assets/{name})"),
        "on its own line, linked from days/ to assets/"
    );
    let file = file.canonicalize().unwrap();
    assert_eq!(app.images(), vec![(Target::File(file.clone()), true)]);

    app.keys("enter cmd-v");
    app.wait(200);
    assert_eq!(
        std::fs::read_dir(&assets).unwrap().count(),
        1,
        "stored once"
    );
    app.pause();
    disk.assert_consistent(&app.body());
    assert!(disk.sources().contains(&Src::Paste));

    // Off the image's line, it still shows: images draw in their rows wherever the caret is.
    app.keys("up up");
    assert!(app.images().iter().all(|i| *i == (Target::File(file.clone()), true)));
    assert_eq!(app.images().len(), 2);
}

/// Image files copied in Finder and pasted (the same path as dropping them): images are kept and
/// linked; an Obsidian embed whose folder is gone is found by name; a missing image says so.
#[gpui_kit::test]
fn copied_files_and_old_embeds_find_their_images(cx: &mut TestAppContext) {
    use pile::images::Target;
    let disk = Disk::new();
    let outside = tempfile::tempdir().unwrap();
    let photo = outside
        .path()
        .join("Screenshot 2026-10-13 at 12.07.03 PM.png");
    std::fs::write(&photo, png(10, 10, 50)).unwrap();
    let old = disk.pile.root().join("assets/Pasted image 20240506.png");
    std::fs::create_dir_all(old.parent().unwrap()).unwrap();
    std::fs::write(&old, png(8, 8, 90)).unwrap();
    let mut app = launch(cx, &disk.pile);

    app.cx.write_to_clipboard(ClipboardItem {
        entries: vec![gpui_kit::ClipboardEntry::ExternalPaths(
            gpui_kit::ExternalPaths(vec![photo.clone(), outside.path().join("notes.pdf")].into()),
        )],
    });
    app.keys("cmd-v");
    app.wait(200);
    let body = app.body();
    assert!(
        body.starts_with("![Screenshot 2026-10-13 at 12.07.03 PM](../assets/"),
        "{body}"
    );
    assert!(!body.contains("pdf"), "only images are embedded");
    std::fs::remove_file(&photo).unwrap();
    assert!(
        app.images().iter().any(|(t, shown)| *shown
            && matches!(t, Target::File(f) if f.starts_with(disk.pile.root().canonicalize().unwrap()))),
        "the copy in the pile is shown, with the original gone"
    );

    // An embed from Obsidian, naming a folder that doesn't exist here.
    app.type_text("\n![[Assets/Pasted image 20240506.png|500]]");
    app.wait(300);
    // The file system ignores case, so `Assets/` is the `assets/` folder.
    let expected = old.canonicalize().unwrap().display().to_string();
    assert!(
        app.images().iter().any(|(t, shown)| *shown
            && matches!(t, Target::File(f) if f.display().to_string().eq_ignore_ascii_case(&expected))),
        "{:?}",
        app.images()
    );

    app.type_text("\n![gone](nowhere/lost.png)");
    app.wait(300);
    assert!(
        app.images()
            .contains(&(Target::Missing("nowhere/lost.png".into()), false)),
        "{:?}",
        app.images()
    );
}
