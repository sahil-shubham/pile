//! Whole user flows through the real window and key bindings: writing a morning's page with
//! corrections, quitting and coming back, a crash mid-sentence, edits made elsewhere, pasting, and
//! clearing the page. Every flow ends by checking the three places writing lives agree: what's on
//! screen, the file on disk, and the edit log.
//!
//! Typing goes through `simulate_input`/`simulate_keystrokes` (real keystrokes, real bindings) with
//! the clock advanced between words, as a person types.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, ClipboardItem, Entity, TestAppContext};
use pile::pad::{Pad, SaveState};
use pile_core::doc::doc_id;
use pile_core::log::{Record, Target, history, state_at};
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;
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
    let (window, pad) = cx.update(|cx| {
        let options = pile::window_options(true, cx);
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Pad::new(pile, window, cx))
        })
        .expect("open window")
    });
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

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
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
        let pile = PileDir::new(dir.path());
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
        history(&self.pile.private(), &doc_id(&page, &self.page_path())).unwrap()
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
        let id = doc_id(&page, &self.page_path());
        let private = self.pile.private();
        let records = self.records();
        let last = records.iter().map(Record::seq).max().unwrap();
        let (_, latest) = state_at(&private, &id, Target::Seq(last)).unwrap().unwrap();
        assert_eq!(
            latest,
            page.text(),
            "the log rebuilds the file byte for byte"
        );
        for record in &records {
            if let Record::Save { s, h, .. } = record {
                let (_, text) = state_at(&private, &id, Target::Seq(*s)).unwrap().unwrap();
                assert_eq!(
                    &pile_core::log::state_hash(&text),
                    h,
                    "save at seq {s} matches its state"
                );
            }
        }
    }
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
    assert!(matches!(app.save_state(), SaveState::Saved(_)));
    disk.assert_consistent(&body);
    let sources = disk.sources();
    assert_eq!(
        sources.first(),
        Some(&Src::Meta),
        "the page is created with its frontmatter"
    );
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
    app.type_text("First thought of the day.\nSecond line.");
    app.quit();
    let before = disk.bytes().unwrap();
    assert_eq!(
        disk.page().body(),
        "First thought of the day.\nSecond line.",
        "quitting saves"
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
    let id = doc_id(&page, &disk.page_path());
    let seqs: Vec<u64> = disk.records().iter().map(Record::seq).collect();
    let earlier = seqs.iter().rev().nth(3).copied().unwrap();
    let (_, then) = state_at(&disk.pile.private(), &id, Target::Seq(earlier))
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

#[gpui_kit::test]
fn cmd_enter_ticks_tasks_and_turns_lines_into_tasks(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("call the bank");
    app.keys("cmd-enter");
    assert_eq!(app.body(), "- [ ] call the bank");
    assert_eq!(
        app.caret(),
        app.body().len(),
        "the caret stays with the text"
    );
    app.keys("cmd-enter");
    assert_eq!(app.body(), "- [x] call the bank");
    app.keys("cmd-enter");
    assert_eq!(app.body(), "- [ ] call the bank");
    app.pause();
    disk.assert_consistent(&app.body());
}

#[gpui_kit::test]
fn bold_and_italic_wrap_and_unwrap_the_selection(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("then the hard");
    app.keys("shift-alt-left");
    app.keys("cmd-b");
    assert_eq!(app.body(), "then the **hard**");
    // The word stays selected, so a second ⌘B unwraps it and ⌘I can follow.
    app.keys("cmd-b");
    assert_eq!(app.body(), "then the hard");
    app.keys("cmd-i");
    assert_eq!(app.body(), "then the _hard_");
    app.keys("cmd-z");
    assert_eq!(app.body(), "then the hard", "each aid is one undo step");
    app.keys("cmd-shift-z end");
    app.type_text(" thing.");
    assert_eq!(app.body(), "then the _hard_ thing.");
    app.pause();
    disk.assert_consistent(&app.body());
}
