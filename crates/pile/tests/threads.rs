//! Threads, as a person uses them: select a passage, ⌘L, write in the card, ⌘↩, the answer streams
//! into the note, keep writing, Esc back to the page. Against a fake model server on this machine,
//! through the real window and bindings (`docs/PLAN-threads.md`).

use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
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
        let pile = PileDir::new(dir.path());
        pile.ensure().unwrap();
        // As the app resolves it, so paths compare equal.
        let pile = PileDir::new(pile.root().canonicalize().unwrap());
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
        let id = pile_core::doc::doc_id(&Page::parse(&text), path, &self.pile.private());
        history(&self.pile.private(), &id)
            .unwrap()
            .into_iter()
            .filter_map(|record| match record {
                Record::Edit { src, ops, .. } => {
                    Some((src, ops.into_iter().map(|(_, _, text)| text).collect()))
                }
                _ => None,
            })
            .collect()
    }
}

/// The reply heading's time is whenever the test runs.
fn without_time(text: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        match line.strip_prefix("**pile** · ") {
            Some(rest) if rest.len() >= 5 => {
                out.push_str(&format!("**pile** · HH:MM{}", &rest[5..]))
            }
            _ => out.push_str(line),
        }
    }
    out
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
    let date = day_of(&now());
    let title = date.strftime("%A, %-d %B").to_string();
    let opening = format!("About [{title}](../days/{date}.md)\n\n> apples\n\n");
    assert_eq!(app.body(&note), opening);

    // Writing in it is writing in a note: Enter is a new line.
    app.type_text("what did I buy?\nonly fruit");
    app.keys("cmd-enter");
    app.settle_answer(&note);
    let answered = format!(
        "{opening}what did I buy?\nonly fruit\n\n**pile** · HH:MM\n\nYou bought **apples**.\n\n"
    );
    assert_eq!(without_time(&app.body(&note)), answered);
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
        without_time(&std::fs::read_to_string(&path).unwrap())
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
    let editor = app.cx.update(|cx| page.read(cx).editor().clone());
    app.cx
        .update(|cx| editor.update(cx, |e, cx| e.set_selected_range(ripe..ripe + 4, cx)));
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
        without_time(note_sent),
        format!(
            "{}what's ripe?\n\n**pile** · HH:MM\n\n<pile-agent>Pears are </pile-agent>sweet\
             <pile-agent>.</pile-agent>\n\nand plums?\n</note>",
            note_sent.split_once("what's").unwrap().0
        )
    );
    assert!(
        without_time(&app.body(&page))
            .ends_with("and plums?\n\n**pile** · HH:MM\n\nThen buy them.\n\n")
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
    let body = without_time(&app.body(&note));
    assert!(
        body.ends_with("tell me everything\n\n**pile** · HH:MM\n\nHalf an\n\nand then"),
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
    assert!(without_time(&app.body(&note)).ends_with("**pile** · HH:MM\n\nHalf an\n\n"));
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
    app.keys("escape cmd-l");
    let note = app.note();
    app.keys("i");
    app.type_text("question");
    app.keys("escape");
    assert!(app.card().is_some(), "the first Esc leaves Insert mode");
    assert_eq!(
        app.cx.update(|cx| note.read(cx).vim_mode()),
        Some(pile::vim::Mode::Normal)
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
    let editor = app.cx.update(|cx| note.read(cx).editor().clone());
    let (caret, len, at, view) = app.cx.update(|cx| {
        let editor = editor.read(cx);
        let caret = editor.cursor();
        (
            caret,
            editor.text().len(),
            editor.range_to_bounds(&(caret..caret)),
            editor.input_bounds(),
        )
    });
    assert_eq!(caret, len, "the caret is at the end, where you write next");
    let at = at.expect("the caret is laid out");
    assert!(
        at.top() >= view.top() && at.bottom() <= view.bottom(),
        "the caret is in view: {at:?} in {view:?}"
    );
}
