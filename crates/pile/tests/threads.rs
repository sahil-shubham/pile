//! Threads, as a person uses them: select a passage, ⌘L, write in the card, ⌘↩, the answer streams
//! into the note, keep writing, Esc back to the page. Against a fake model server on this machine,
//! through the real window and bindings (`docs/PLAN-threads.md`).

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, Modifiers, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use pile::pad::{Pad, Shown, ThreadStatus};
use pile::settings::{AgentSettings, Settings};
use pile_agent::fake::{FakeModel, Reply};
use pile_core::log::{Record, history};
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::{Page, PileDir, Src};
use serde_json::json;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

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
    fn type_text(&mut self, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.cx.simulate_keystrokes(self.window, "enter");
            }
            if !line.is_empty() {
                self.cx.simulate_input(self.window, line);
            }
        }
        self.wait(90);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(90);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        let pads = [Some(self.pad.clone()), self.card()];
        for pad in pads.into_iter().flatten() {
            self.cx
                .update(|cx| pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        }
        self.cx.run_until_parked();
    }

    /// The open card's page.
    fn card(&mut self) -> Option<Entity<Pad>> {
        self.cx
            .update(|cx| self.pad.read(cx).thread_card().cloned())
    }

    fn note(&mut self) -> Entity<Pad> {
        self.card().expect("a card is open")
    }

    /// Waits until the agent has answered everything it was sent, and its answer is in.
    fn settle_answer(&mut self, pad: &Entity<Pad>) {
        self.cx.update(|cx| pad.read(cx).settle_thread());
        self.wait(50);
    }

    fn body(&mut self, pad: &Entity<Pad>) -> String {
        self.cx.update(|cx| pad.read(cx).body(cx))
    }

    fn status(&mut self, pad: &Entity<Pad>) -> Option<ThreadStatus> {
        self.cx.update(|cx| pad.read(cx).thread_status().cloned())
    }

    fn focused(&mut self, pad: &Entity<Pad>) -> bool {
        let pad = pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.read(cx).editor_focused(window, cx)
            })
            .unwrap()
    }

    fn path(&mut self, pad: &Entity<Pad>) -> PathBuf {
        self.cx.update(|cx| pad.read(cx).path().unwrap())
    }

    /// Puts the page's selection on `range`, as a click or drag would.
    fn select(&mut self, range: std::ops::Range<usize>) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| {
                    pad.set_selection(range, cx);
                    pad.focus_page(window, cx);
                })
            })
            .unwrap();
        self.wait(16);
    }

    fn places(&mut self) -> Vec<Option<std::ops::Range<usize>>> {
        self.cx.update(|cx| self.pad.read(cx).thread_places(cx))
    }

    /// The setup under the card's note, while it's shown.
    fn setup(&mut self, note: &Entity<Pad>) -> Option<Entity<pile::agent::Setup>> {
        self.cx.update(|cx| note.read(cx).agent_setup().cloned())
    }

    /// Where the card is on screen in the frame drawn last, if it's in it.
    fn card_on_screen(&mut self) -> Option<Bounds<Pixels>> {
        VisualTestContext::from_window(self.window, self.cx).debug_bounds("thread-card")
    }

    fn click(&mut self, at: Point<Pixels>) {
        VisualTestContext::from_window(self.window, self.cx).simulate_click(at, Modifiers::none());
        self.wait(16);
    }

    fn go_away(&mut self) {
        VisualTestContext::from_window(self.window, self.cx).deactivate_window();
        self.wait(16);
    }

    fn come_forward(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.wait(16);
    }

    /// Draws a frame, as the window does after an event.
    fn frame(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
    }
}

struct Disk {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Disk {
    /// A pile whose agent is the fake model.
    fn with_model(model: &FakeModel) -> Self {
        let disk = Self::empty();
        let settings = Settings {
            agent: Some(AgentSettings {
                base_url: model.url.clone(),
                model: "fake".into(),
            }),
            ..Default::default()
        };
        settings.save(&disk.pile).unwrap();
        disk
    }

    fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        // As the app resolves it, so paths compare equal.
        let pile = pile.at(pile.root().canonicalize().unwrap());
        Disk { _dir: dir, pile }
    }

    fn page_rel(&self) -> String {
        format!("days/{}.md", day_of(&now()))
    }

    fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.pile.root().join(rel)).ok()
    }

    /// The note's edits as logged: (source, inserted text).
    fn logged(&self, path: &std::path::Path) -> Vec<(Src, String)> {
        let text = std::fs::read_to_string(path).unwrap();
        let id = pile_core::doc::doc_id(&Page::parse(&text), path, &self.pile);
        history(&self.pile.private(), self.pile.writer(), &id)
            .unwrap()
            .into_iter()
            .filter_map(|record| match record {
                Record::Edit { src, ops, .. } => {
                    Some((src, ops.into_iter().map(|op| op.text).collect()))
                }
                _ => None,
            })
            .collect()
    }
}

#[gpui_kit::test]
fn a_thread_about_a_passage_answers_into_its_note(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![
        Reply::Tool {
            name: "search",
            arguments: json!({"query": "pears"}),
        },
        Reply::Text(vec!["You bought ", "**apples**."]),
    ]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.type_text("Market: pears, then apples");
    app.keys("alt-shift-left");

    // ⌘L: a card under the line, the caret in it, after the note's opening.
    app.keys("cmd-l");
    let note = app.note();
    assert!(app.focused(&note));
    let path = app.path(&note);
    assert_eq!(path.parent().unwrap(), disk.pile.root().join("threads"));
    let opening = "> apples\n\n".to_owned();
    assert_eq!(app.body(&note), opening);

    // Writing in it is writing in a note: Enter is a new line.
    app.type_text("what did I buy?\nonly fruit");
    app.keys("cmd-enter");
    app.settle_answer(&note);
    let answered = format!("{opening}what did I buy?\nonly fruit\n\nYou bought **apples**.\n\n");
    assert_eq!(app.body(&note), answered);
    assert_eq!(app.status(&note), Some(ThreadStatus::Idle));
    // The caret is at the end, where the next message goes.
    let caret = app.cx.update(|cx| note.read(cx).caret(cx));
    assert_eq!(caret, app.body(&note).len());

    // What was sent: the page as it was, the note as it was, and nothing marked as the agent's.
    let sent = model.requests()[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        sent.contains("<page>\n---\nid: ") && sent.contains("Market: pears, then apples\n</page>"),
        "{sent}"
    );
    assert!(
        sent.ends_with(&format!(
            "<note>\n{opening}what did I buy?\nonly fruit\n</note>"
        )),
        "{sent}"
    );
    // The search saw the page.
    let tool = &model.requests()[1]["messages"][3]["content"];
    assert_eq!(
        tool,
        &json!(format!("{}:6: Market: pears, then apples", disk.page_rel()))
    );

    // On disk, and the log says who wrote what.
    app.wait(1_000);
    assert_eq!(
        std::fs::read_to_string(&path)
            .unwrap()
            .split_once("---\n\n")
            .unwrap()
            .1,
        answered
    );
    let logged = disk.logged(&path);
    let agent: Vec<&str> = logged
        .iter()
        .filter(|(src, _)| *src == Src::Agent)
        .map(|(_, t)| t.as_str())
        .collect();
    assert_eq!(agent, ["You bought ", "**apples**."]);
    assert!(
        logged
            .iter()
            .any(|(src, text)| *src == Src::Key && text.contains("fruit"))
    );

    // Esc: back to the page, where the caret was; the card closes.
    app.keys("escape");
    assert!(app.card().is_none());
    assert!(app.focused(&app.pad.clone()));
    // ⌘L where it hung opens the same thread again.
    app.keys("cmd-l");
    assert_eq!(app.card().map(|c| c.entity_id()), Some(note.entity_id()));
    app.keys("escape right");
    app.type_text(" and figs");
    assert_eq!(
        app.body(&app.pad.clone()),
        "Market: pears, then apples and figs"
    );
    assert_eq!(
        std::fs::read_dir(disk.pile.root().join("threads"))
            .unwrap()
            .count(),
        1
    );
}

#[gpui_kit::test]
fn the_next_question_sends_the_note_as_it_is_and_works_from_the_note_as_a_page(
    cx: &mut TestAppContext,
) {
    let model = FakeModel::start(vec![
        Reply::Text(vec!["Pears are ripe."]),
        Reply::Text(vec!["Then buy them."]),
    ]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.type_text("Shopping");
    // No selection: a thread on the caret's spot, about the page.
    app.keys("cmd-l");
    let note = app.note();
    let path = app.path(&note);
    app.type_text("what's ripe?");
    app.keys("cmd-enter");
    app.settle_answer(&note);
    app.keys("escape");

    // The note opened as a page: ⌘↩ works there too. Change a word of the answer, then ask more.
    app.cx
        .update_window(app.window, |_, window, cx| {
            app.pad.update(cx, |pad, cx| {
                pad.show(Shown::File(path.clone()), window, cx)
            })
        })
        .unwrap();
    app.wait(50);
    let page = app.pad.clone();
    let body = app.body(&page);
    let ripe = body.find("ripe.").unwrap();
    // Select "ripe" and type over it.
    app.cx
        .update(|cx| page.update(cx, |page, cx| page.set_selection(ripe..ripe + 4, cx)));
    app.type_text("sweet");
    app.keys("cmd-down");
    app.type_text("and plums?");
    app.keys("cmd-enter");
    app.settle_answer(&page);

    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    let messages = requests[1]["messages"].as_array().unwrap();
    assert_eq!(
        messages.len(),
        2,
        "nothing carried over: the note is the conversation"
    );
    let sent = messages[1]["content"].as_str().unwrap();
    let note_sent = sent.split_once("<note>\n").unwrap().1;
    assert_eq!(
        note_sent,
        format!(
            "{}what's ripe?\n\n<pile-agent>Pears are </pile-agent>sweet\
             <pile-agent>.</pile-agent>\n\nand plums?\n</note>",
            note_sent.split_once("what's").unwrap().0
        )
    );
    assert!(
        app.body(&page)
            .ends_with("and plums?\n\nThen buy them.\n\n")
    );
}

#[gpui_kit::test]
fn writing_while_the_answer_streams_and_stopping_it(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![Reply::Hang("Half an")]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("tell me everything");
    app.keys("cmd-enter");
    // The first words arrive; meanwhile the next thought is written at the end.
    for _ in 0..50 {
        if app.body(&note).contains("Half an") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        app.wait(16);
    }
    app.type_text("and then");
    let body = app.body(&note);
    assert!(
        body.ends_with("tell me everything\n\nHalf an\n\nand then"),
        "{body:?}"
    );
    assert!(matches!(
        app.status(&note),
        Some(ThreadStatus::Answering { .. })
    ));

    // ⌘. stops it at once; nothing more arrives.
    app.keys("cmd-.");
    assert_eq!(app.status(&note), Some(ThreadStatus::Stopped));
    model.release();
    app.settle_answer(&note);
    assert!(!app.body(&note).contains("after release"));

    // ⌘Z takes back what you wrote, not the answer.
    app.keys("cmd-z");
    assert!(
        app.body(&note)
            .ends_with("tell me everything\n\nHalf an\n\n")
    );
}

/// A thread note has one writer. Opened as a page while its card's answer streams in, it stays in
/// the card, with a notice; once the answer is in, the card lets go of it and it opens as the
/// page, with everything in it.
#[gpui_kit::test]
fn a_thread_note_opens_as_a_page_once_its_card_lets_go(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![Reply::Hang("Half an")]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let note = app.note();
    let path = app.path(&note);
    app.type_text("tell me everything");
    app.keys("cmd-enter");
    for _ in 0..50 {
        if app.body(&note).contains("Half an") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        app.wait(16);
    }
    let page = app.pad.clone();
    let show_note = |app: &mut App| {
        app.cx
            .update_window(app.window, |_, window, cx| {
                page.update(cx, |pad, cx| {
                    pad.show(Shown::File(path.clone()), window, cx)
                })
            })
            .unwrap();
        app.wait(50);
    };
    let shown = |app: &mut App| app.cx.update(|cx| app.pad.read(cx).shown().cloned());

    let today = shown(&mut app);
    show_note(&mut app);
    assert_eq!(shown(&mut app), today);
    assert_eq!(app.card().map(|c| c.entity_id()), Some(note.entity_id()));
    let notice = app
        .cx
        .update(|cx| app.pad.read(cx).notice().map(str::to_owned));
    assert!(notice.unwrap().contains("still coming in"));

    app.keys("cmd-.");
    model.release();
    app.settle_answer(&note);
    show_note(&mut app);
    assert_eq!(shown(&mut app), Some(Shown::File(path.clone())));
    let body = app.body(&page);
    assert!(
        body.ends_with("tell me everything\n\nHalf an\n\n"),
        "{body:?}"
    );
    assert!(app.card().is_none());
}

#[gpui_kit::test]
fn the_first_send_connects_openrouter(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("hello");
    app.keys("cmd-enter");
    let setup = app
        .cx
        .update(|cx| note.read(cx).agent_setup().cloned())
        .expect("the setup is shown");
    let error = |app: &mut App| {
        app.cx
            .update(|cx| setup.read(cx).error().map(str::to_owned))
    };

    // The key comes first; without one there's nothing to connect.
    app.keys("enter");
    assert_eq!(error(&mut app), Some("Paste your OpenRouter key".into()));
    // Enter in the setup connects; it never reaches the note.
    app.type_text("sk-or-test");
    app.keys("tab cmd-a backspace enter");
    assert_eq!(error(&mut app), Some("Choose a model".into()));
    app.type_text("openai/gpt-5-mini");
    app.keys("enter");
    assert!(app.cx.update(|cx| note.read(cx).agent_setup().is_none()));
    assert_eq!(
        Settings::load(&disk.pile).agent,
        Some(AgentSettings {
            base_url: pile_agent::endpoint::OPENROUTER.into(),
            model: "openai/gpt-5-mini".into()
        })
    );
    assert!(app.focused(&note), "back in the note, ready to send");
    assert!(
        app.body(&note).ends_with("hello"),
        "nothing typed in the setup reached the note"
    );
    assert_eq!(app.status(&note), Some(ThreadStatus::Idle));
}

#[gpui_kit::test]
fn feedback_is_written_down_and_the_page_is_untouched(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![
        Reply::Tool {
            name: "note_feedback",
            arguments: json!({"text": "The caret is too thin on dark.", "about": "caret"}),
        },
        Reply::Text(vec!["Noted in feedback.md."]),
    ]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.type_text("Writing at night.");
    app.wait(1_000);
    let page_before = disk.read(&disk.page_rel()).unwrap();
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("the caret is too thin on dark");
    app.keys("cmd-enter");
    app.settle_answer(&note);
    let feedback = disk.read("agent/feedback.md").unwrap();
    assert!(
        feedback.ends_with(&format!(
            "· caret\nThe caret is too thin on dark. (said while in {})\n",
            disk.page_rel()
        )),
        "{feedback}"
    );
    app.wait(1_000);
    assert_eq!(disk.read(&disk.page_rel()).unwrap(), page_before);
}

#[gpui_kit::test]
fn in_vim_esc_leaves_insert_then_closes_the_card(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.wait(16);
    app.keys("i");
    app.type_text("a line");
    // Space a on a Visual line selection: a thread about that line.
    app.keys("escape V space a");
    let note = app.card().expect("Space a starts a thread");
    assert!(app.focused(&note));
    assert!(
        app.body(&note).starts_with("> a line\n"),
        "{:?}",
        app.body(&note)
    );
    app.keys("i");
    app.type_text("question");
    app.keys("escape");
    assert!(app.card().is_some(), "the first Esc leaves Insert mode");
    assert_eq!(
        app.cx.update(|cx| note.read(cx).vim_mode()),
        Some(pile_vim::Mode::Normal)
    );
    app.keys("escape");
    assert!(app.card().is_none());
    assert!(app.focused(&app.pad.clone()));
}

/// An answer of eighty lines, streamed a line at a time.
static EIGHTY_LINES: LazyLock<String> =
    LazyLock::new(|| (0..80).map(|i| format!("line {i}\n")).collect());

#[gpui_kit::test]
fn a_long_answer_keeps_the_end_in_view(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![Reply::Text(
        EIGHTY_LINES.split_inclusive('\n').collect(),
    )]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("count to eighty");
    app.keys("cmd-enter");
    app.settle_answer(&note);
    app.wait(50);
    // Measured from a frame drawn now.
    app.cx
        .update_window(app.window, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let (caret, len, at, view) = app.cx.update(|cx| {
        let note = note.read(cx);
        (
            note.caret(cx),
            note.body(cx).len(),
            note.caret_bounds(cx),
            note.view_bounds(cx),
        )
    });
    assert_eq!(caret, len, "the caret is at the end, where you write next");
    let at = at.expect("the caret is laid out");
    assert!(
        at.top() >= view.top() && at.bottom() <= view.bottom(),
        "the caret is in view: {at:?} in {view:?}"
    );
}

/// Writing in a card: it grows with the note on the frame the text changes, never scrolls while
/// it's still growing, and keeps two empty rows under the line you write on. Once at its cap,
/// that line stays put and the text above it moves up.
#[gpui_kit::test]
fn the_card_grows_as_you_write_and_keeps_room_under_the_caret(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let note = app.note();
    let row = |app: &mut App| app.cx.update(|cx| note.read(cx).row_height(cx));
    // (scroll, height, caret top) after each line.
    let mut seen = Vec::new();
    for i in 0..40 {
        // A long line wraps, so rows and lines differ.
        let words = if i % 5 == 0 {
            " and more".repeat(30)
        } else {
            String::new()
        };
        app.type_text(&format!("line {i}{words}\n"));
        // Measured from the frame the keystroke drew, not one after it.
        app.cx
            .update_window(app.window, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let line = row(&mut app).unwrap();
        let (scroll, view, caret) = app.cx.update(|cx| {
            let note = note.read(cx);
            (
                note.scroll_top(cx),
                note.view_bounds(cx),
                note.caret_bounds(cx).expect("the caret is laid out"),
            )
        });
        let room = view.bottom() - caret.bottom();
        assert!(
            room >= line * 2. - gpui_kit::px(0.5),
            "line {i}: two rows to write in under the caret, got {room:?} ({caret:?} in {view:?})"
        );
        seen.push((scroll, view.size.height, caret.top()));
    }
    let heights: Vec<_> = seen.iter().map(|s| s.1).collect();
    assert!(
        heights.windows(2).all(|w| w[0] <= w[1]),
        "it never shrinks while you write: {heights:?}"
    );
    let cap = *heights.last().unwrap();
    let below_cap: Vec<_> = seen.iter().filter(|s| s.1 < cap).collect();
    assert!(
        below_cap.len() >= 3,
        "the card grew before its cap: {heights:?}"
    );
    assert!(
        below_cap.iter().all(|s| s.0 == gpui_kit::px(0.)),
        "no scrolling while the card grows: {seen:?}"
    );
    let capped_tops: Vec<_> = seen.iter().filter(|s| s.1 == cap).map(|s| s.2).collect();
    assert!(
        capped_tops.len() > 5,
        "the card reached its cap: {heights:?}"
    );
    assert!(
        capped_tops.windows(2).all(|w| w[0] == w[1]),
        "at the cap the line you write on stays put: {capped_tops:?}"
    );
}

#[gpui_kit::test]
fn a_thread_sits_on_its_text_and_opens_as_the_caret_comes_to_it(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    let page = app.pad.clone();
    app.type_text("Market: pears, then apples. Later, figs.");
    let body = app.body(&page);
    let apples = body.find("apples").unwrap()..body.find("apples").unwrap() + 6;
    app.select(apples.clone());
    app.keys("cmd-l");
    app.type_text("which apples?");
    app.keys("escape");
    assert!(app.card().is_none());
    assert_eq!(app.places(), [Some(apples.clone())]);

    // The caret onto its text opens nothing by itself; ⌘L there opens it, with the caret in it.
    app.select(apples.start + 2..apples.start + 2);
    assert!(app.card().is_none(), "only asking opens a thread");
    // Typing inside its text: the thread grows with it.
    app.type_text("p");
    app.wait(150);
    assert_eq!(app.places(), [Some(apples.start..apples.end + 1)]);
    app.keys("cmd-l");
    let note = app.note();
    assert!(app.focused(&note));
    assert!(
        app.body(&note).ends_with("which apples?"),
        "the same thread"
    );
    app.keys("escape");
    assert!(app.card().is_none());
    assert!(app.focused(&page));
    // Edits before it move it.
    app.select(0..0);
    app.type_text("Note. ");
    app.wait(150);
    assert_eq!(app.places(), [Some(apples.start + 6..apples.end + 7)]);

    // A thread on a spot: ⌘L anywhere on its line opens it.
    app.keys("cmd-down");
    app.type_text("\nPlan the week");
    app.keys("cmd-l");
    app.type_text("what first?");
    app.keys("escape");
    let end = app.body(&page).len();
    assert_eq!(app.places()[0], Some(end..end), "the newest first");
    app.select(end - 4..end - 4);
    assert!(app.card().is_none());
    app.keys("cmd-l");
    let spot = app.note();
    let spot_note = app.path(&spot);
    assert!(app.body(&spot).ends_with("what first?"));
    assert_ne!(spot_note, app.path(&note));
    app.keys("escape");

    // Saved with the page and found again when it's shown again, after a change made elsewhere.
    app.select(0..0);
    app.wait(1_000);
    let today = disk.pile.root().join(disk.page_rel());
    let elsewhere = disk.pile.root().join("notes/elsewhere.md");
    std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
    std::fs::write(&elsewhere, "another note").unwrap();
    app.cx
        .update_window(app.window, |_, window, cx| {
            page.update(cx, |pad, cx| {
                pad.show(Shown::File(elsewhere.clone()), window, cx)
            })
        })
        .unwrap();
    app.wait(100);
    let text = std::fs::read_to_string(&today).unwrap();
    std::fs::write(
        &today,
        text.replace("Note. ", "Note. Edited in another app. "),
    )
    .unwrap();
    app.keys("cmd-[");
    let body = app.body(&page);
    assert!(
        body.starts_with("Note. Edited in another app. Market"),
        "{body}"
    );
    let apples = body.find("appples").unwrap();
    assert_eq!(app.places()[1], Some(apples..apples + 7));
    let end = body.len();
    assert_eq!(app.places()[0], Some(end..end));

    // Its text deleted: the thread is off the page, kept with "text removed".
    app.select(apples..apples + 7);
    app.keys("backspace");
    app.wait(150);
    assert_eq!(app.places()[1], None);

    // The Threads tab lists both, newest first, the removed one too; Enter opens a thread's card.
    app.keys("ctrl-cmd-3");
    let sidebar = app
        .cx
        .update(|cx| page.read(cx).sidebar().cloned())
        .unwrap();
    let rows = app.cx.update(|cx| sidebar.read(cx).rows());
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[0].starts_with("A spot on line 2 · "), "{rows:?}");
    assert!(
        rows[1].starts_with("appples · ") && rows[1].ends_with(" · text removed"),
        "{rows:?}"
    );
    app.keys("enter");
    let card = app.card().expect("Enter opens the thread");
    assert!(app.focused(&card));
    assert_eq!(app.path(&card), spot_note);
}

#[gpui_kit::test]
fn command_backspace_in_the_card_deletes_the_thread(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let trash = tempfile::tempdir().unwrap();
    cx.update(|cx| cx.set_global(pile::thread::TrashDir(trash.path().to_path_buf())));
    let mut app = launch(cx, &disk.pile);
    let page = app.pad.clone();
    app.type_text("keep this, ask about that");
    let body = app.body(&page);
    let that = body.find("that").unwrap();
    app.select(that..that + 4);
    app.keys("cmd-l");
    app.type_text("why?");
    let note = app.note();
    let path = app.path(&note);
    app.keys("escape");
    // Another thread, which stays.
    app.select(0..4);
    app.keys("cmd-l");
    app.type_text("and this?");
    app.keys("escape");
    assert_eq!(app.places().len(), 2);

    // Back into the first, ⌘⌫: its note goes to the Trash, its place and record go.
    app.select(that + 1..that + 1);
    app.keys("cmd-l");
    app.keys("cmd-backspace");
    assert!(app.card().is_none());
    assert!(app.focused(&page));
    assert!(!path.exists());
    let trashed = trash.path().join(path.file_name().unwrap());
    assert!(std::fs::read_to_string(&trashed).unwrap().ends_with("why?"));
    assert_eq!(app.places(), [Some(0..4)]);
    assert_eq!(
        app.body(&page),
        "keep this, ask about that",
        "the page is untouched"
    );
    let metas = std::fs::read_dir(disk.pile.private().join("threads"))
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "json")
        })
        .count();
    assert_eq!(metas, 1);
    // And it stays gone when the page is shown again.
    app.cx
        .update_window(app.window, |_, window, cx| {
            page.update(cx, |pad, cx| pad.go_today(window, cx))
        })
        .unwrap();
    app.wait(50);
    assert_eq!(app.places(), [Some(0..4)]);
}

/// `research/onboarding.md` §1.2 rows 6-7: ⌘L, a question, ⌘↩ on a pile with no agent: the
/// setup. Esc leaves it (it bound none, so two did nothing), the question kept; the next Esc
/// closes the card; the setup is back only when asked for again with ⌘↩.
#[gpui_kit::test]
fn esc_leaves_the_setup_and_the_question_stays(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.type_text("Trying pile for the first time. What is this?");
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("What did I write today?");
    app.keys("cmd-enter");
    assert!(app.setup(&note).is_some(), "no agent yet: the setup");
    app.type_text("sk-or-half");

    app.keys("escape");
    assert!(app.setup(&note).is_none(), "Esc leaves the setup");
    assert!(app.card().is_some(), "back in the card, not out of it");
    assert!(app.focused(&note), "the caret is back in the question");
    assert!(
        app.body(&note).ends_with("What did I write today?"),
        "the question is kept, and nothing typed in the setup reached it: {:?}",
        app.body(&note)
    );
    assert_eq!(Settings::load(&disk.pile).agent, None, "nothing connected");

    app.keys("escape");
    assert!(app.card().is_none(), "the next Esc closes the card");
    assert!(app.focused(&app.pad.clone()));
    let path = app.path(&note);
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .ends_with("What did I write today?"),
        "the question is in its note on disk"
    );

    // Nothing brings it back but asking: the window going and coming, a key in the page.
    app.go_away();
    app.come_forward();
    app.keys("left");
    assert!(app.card().is_none());
    // ⌘L on the thread's line: the same note, without the setup; ⌘↩ asks for it again.
    app.keys("end cmd-l");
    let again = app.note();
    assert_eq!(app.path(&again), path);
    assert!(app.setup(&again).is_none(), "the setup stays closed");
    app.keys("cmd-enter");
    assert!(app.setup(&again).is_some(), "⌘↩ asks for it again");
}

/// Row 7 again: a click in the page left the card open (the page's editor takes its clicks, so
/// the close never ran), and it seemed to close and come back as the page was drawn: when the
/// window lost focus, on a second click below the text, after a key in the page. A click in the
/// page closes it, and it stays closed through all of those.
#[gpui_kit::test]
fn a_click_in_the_page_closes_the_setup_card_for_good(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.come_forward();
    let page = app.pad.clone();
    app.type_text("Trying pile for the first time. What is this?\nSome bold\nmake this bold");
    app.select(10..10);
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("What did I write today?");
    app.keys("cmd-enter");
    assert!(app.setup(&note).is_some());
    app.frame();
    let card = app.card_on_screen().expect("the card is drawn");
    let view = app.cx.update(|cx| page.read(cx).view_bounds(cx));
    // Under the card, in the page: below its text.
    let below = point(view.left() + px(20.), card.bottom() + px(40.));
    assert!(view.contains(&below), "{below:?} in {view:?}");

    let shut = |app: &mut App, after: &str| {
        app.frame();
        assert!(app.card().is_none(), "{after}: the card is closed");
        assert!(app.card_on_screen().is_none(), "{after}: and not drawn");
    };
    app.click(below);
    shut(&mut app, "a click in the page");
    assert!(app.focused(&page), "the caret is in the page");
    app.go_away();
    shut(&mut app, "the window losing focus");
    app.come_forward();
    shut(&mut app, "the window coming forward");
    app.click(below);
    shut(&mut app, "a click below the text");
    app.click(below);
    shut(&mut app, "the same click again");
    app.keys("cmd-backspace");
    shut(&mut app, "⌘⌫ on a page line");
    let body = app.body(&page);
    assert!(
        body.starts_with("Trying pile for the first time. What is this?\nSome bold")
            && !body.contains("make this bold"),
        "⌘⌫ went to the page: {body:?}"
    );
    assert!(
        app.body(&note).ends_with("What did I write today?"),
        "the question is kept"
    );
}

/// A card stays on screen while the page lays its rows out again (the window coming forward
/// drops them until the frame's paint). It used to be left out of that frame, and of the screen
/// until the window drew again: the card the walk saw "shut" and "come back" by itself.
#[gpui_kit::test]
fn an_open_card_is_in_every_frame(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.come_forward();
    app.type_text("Trying pile for the first time.");
    app.keys("cmd-l");
    app.type_text("What is this?");
    app.frame();
    let drawn = app.card_on_screen().expect("the card is drawn");
    app.go_away();
    app.come_forward();
    assert_eq!(
        app.card_on_screen(),
        Some(drawn),
        "the first frame after the window comes forward has the card, where it was"
    );
    app.frame();
    assert_eq!(app.card_on_screen(), Some(drawn));
}

/// The card's caret, as the page's (Sahil, 2026-10-26): drawn only while its window is in front,
/// and back where it was when the window comes forward.
#[gpui_kit::test]
fn the_cards_caret_shows_only_in_front(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.come_forward();
    app.type_text("Trying pile for the first time.");
    app.keys("cmd-l");
    app.type_text("What is this?");
    let note = app.note();
    assert!(app.focused(&note));
    let carets = |app: &mut App| {
        let at = app
            .cx
            .update(|cx| note.read(cx).caret_bounds(cx))
            .expect("the card's caret is in view");
        app.frame();
        app.cx
            .update_window(app.window, |_, window, cx| {
                let accent: gpui_kit::Background =
                    pile::style::Style::get(cx).palette.accent.into();
                let scale = window.scale_factor();
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|q| {
                        q.background == accent
                            && (q.bounds.origin.x.as_f32() / scale - f32::from(at.origin.x)).abs()
                                < 1.0
                    })
                    .count()
            })
            .unwrap()
    };
    assert_eq!(carets(&mut app), 1, "in front, the card shows its caret");
    app.go_away();
    assert_eq!(carets(&mut app), 0, "behind, none");
    app.come_forward();
    assert_eq!(carets(&mut app), 1, "in front again");
    assert!(app.focused(&note), "still in the card");
}

#[gpui_kit::test]
fn the_setup_links_to_where_keys_are_made(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    app.type_text("hello");
    app.keys("cmd-enter");
    app.frame();
    let link = VisualTestContext::from_window(app.window, app.cx)
        .debug_bounds("openrouter-keys")
        .expect("the link is drawn");
    assert_eq!(app.cx.opened_url(), None);
    app.click(link.center());
    assert_eq!(app.cx.opened_url().as_deref(), Some(pile::agent::KEYS_URL));
    assert!(app.card().is_some(), "the card stays open");
}

/// Enter in the setup, then Esc (or the card closing) while the keychain is still writing the key:
/// nothing is kept, saved or connected, and ⌘↩ asks for the setup again.
#[gpui_kit::test]
fn leaving_the_setup_while_the_key_is_being_kept_keeps_nothing(cx: &mut TestAppContext) {
    let disk = Disk::empty();
    let keychain = std::rc::Rc::new(pile::agent::MemoryCredentials::default());
    keychain.hold.set(true);
    let store = keychain.clone();
    cx.update(|cx| pile::agent::use_credentials(store, cx));
    let mut app = launch(cx, &disk.pile);
    app.come_forward();
    let page = app.pad.clone();
    app.type_text("Trying pile for the first time.");
    app.keys("cmd-l");
    let note = app.note();
    app.type_text("What did I write today?");
    let nothing_kept = |app: &mut App, after: &str| {
        while keychain.release() > 0 {
            app.wait(16);
        }
        let openrouter = pile_agent::endpoint::OPENROUTER;
        assert_eq!(keychain.kept(openrouter), None, "{after}: no key kept");
        assert_eq!(
            Settings::load(&disk.pile).agent,
            None,
            "{after}: no model saved"
        );
        assert!(
            app.cx.update(|cx| pile::agent::endpoint(cx)).is_none(),
            "{after}: nothing connected"
        );
    };

    app.keys("cmd-enter");
    app.type_text("sk-or-test");
    app.keys("enter");
    assert!(
        app.setup(&note).is_some(),
        "the keychain is still taking the key"
    );
    app.keys("enter");
    app.keys("escape");
    assert!(app.setup(&note).is_none());
    nothing_kept(&mut app, "Esc");
    assert!(app.body(&note).ends_with("What did I write today?"));

    // The setup again, Enter, and the caret into the page before the keychain is done.
    app.keys("cmd-enter");
    assert!(app.setup(&note).is_some(), "⌘↩ asks again");
    app.type_text("sk-or-test");
    app.keys("enter");
    app.select(0..0);
    assert!(app.focused(&page), "the caret is in the page");
    assert!(app.card().is_none(), "so the card closed");
    nothing_kept(&mut app, "the card closing");
    assert_eq!(
        app.status(&note),
        Some(ThreadStatus::Idle),
        "nothing was sent"
    );
}
