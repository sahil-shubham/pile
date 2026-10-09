//! Ask, as a person uses it: select a passage, ⌘L, type a question, ⌘↩, read the answer, go back
//! to writing. Against a fake model server on this machine, through the real window and bindings.

use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext};
use pile::ask::{Ask, Status, Turn};
use pile::pad::Pad;
use pile::settings::{AgentSettings, Settings};
use pile_agent::fake::{FakeModel, Reply};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;
use serde_json::json;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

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
    fn type_text(&mut self, text: &str) {
        for line in text.split_inclusive('\n') {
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
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn ask(&mut self) -> Entity<Ask> {
        self.cx.update(|cx| self.pad.read(cx).ask().clone())
    }

    /// Waits until the agent has answered everything it was sent.
    fn settle_answer(&mut self) {
        let ask = self.ask();
        self.cx.update(|cx| ask.read(cx).settle());
        self.wait(50);
    }

    fn turns(&mut self) -> Vec<Turn> {
        let ask = self.ask();
        self.cx.update(|cx| ask.read(cx).turns().to_vec())
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn page_focused(&mut self) -> bool {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.read(cx).editor_focused(window, cx)
            })
            .unwrap()
    }

    fn panel_focused(&mut self) -> bool {
        let ask = self.ask();
        self.cx
            .update_window(self.window, |_, window, cx| {
                ask.read(cx).contains_focus(window, cx)
            })
            .unwrap()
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
        };
        settings.save(&disk.pile).unwrap();
        disk
    }

    fn empty() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path());
        pile.ensure().unwrap();
        Disk { _dir: dir, pile }
    }

    fn page_rel(&self) -> String {
        format!("days/{}.md", day_of(&now()))
    }

    fn read(&self, rel: &str) -> Option<String> {
        std::fs::read_to_string(self.pile.root().join(rel)).ok()
    }
}

#[gpui_kit::test]
fn asking_about_a_passage_and_going_back_to_writing(cx: &mut TestAppContext) {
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

    app.keys("cmd-l");
    assert!(app.cx.update(|cx| app.pad.read(cx).panel_open()));
    assert!(app.panel_focused(), "the composer has the caret");
    let ask = app.ask();
    assert_eq!(
        app.cx.update(|cx| ask.read(cx).quote().map(str::to_owned)),
        Some("apples".into())
    );

    // Enter is a newline in the composer; it doesn't reach the page.
    app.type_text("what did I buy?\nonly fruit");
    app.keys("cmd-enter");
    app.settle_answer();
    let turns = app.turns();
    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].question, "what did I buy?\nonly fruit");
    assert_eq!(turns[0].quote.as_deref(), Some("apples"));
    assert_eq!(turns[0].tools, ["search \"pears\""]);
    assert_eq!(turns[0].answer, "You bought **apples**.");
    assert_eq!(turns[0].status, Status::Done);

    let first = &model.requests()[0]["messages"][1]["content"];
    assert_eq!(
        first,
        &json!(format!(
            "From {}:\n> apples\n\nwhat did I buy?\nonly fruit",
            disk.page_rel()
        ))
    );
    // The search saw the page as it was on screen, before any save.
    let tool = &model.requests()[1]["messages"][3]["content"];
    assert_eq!(
        tool,
        &json!(format!("{}:1: Market: pears, then apples", disk.page_rel()))
    );

    // Esc: back to the page, where the caret was; the panel stays.
    app.keys("escape");
    assert!(app.page_focused());
    assert!(app.cx.update(|cx| app.pad.read(cx).panel_open()));
    app.keys("right");
    app.type_text(" and figs");
    assert_eq!(app.body(), "Market: pears, then apples and figs");
    app.wait(1_000);
    assert!(
        disk.read(&disk.page_rel())
            .unwrap()
            .ends_with("Market: pears, then apples and figs")
    );

    // ⌘J from the page goes to the panel; ⌘J again hides it and returns to the page.
    app.keys("cmd-j");
    assert!(app.panel_focused());
    app.keys("cmd-j");
    assert!(!app.cx.update(|cx| app.pad.read(cx).panel_open()));
    assert!(app.page_focused());

    let threads = std::fs::read_dir(disk.pile.private().join("threads"))
        .unwrap()
        .count();
    assert_eq!(threads, 1, "the thread is kept in .pile/threads");
}

#[gpui_kit::test]
fn feedback_said_while_writing_is_written_down(cx: &mut TestAppContext) {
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

    // No selection: the question is about the whole page.
    app.keys("cmd-l");
    let ask = app.ask();
    assert_eq!(
        app.cx.update(|cx| ask.read(cx).quote().map(str::to_owned)),
        None
    );
    app.type_text("the caret is too thin on dark");
    app.keys("cmd-enter");
    app.settle_answer();
    let sent = model.requests()[0]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        sent.contains("<page>\nWriting at night.\n</page>"),
        "{sent}"
    );

    let feedback = disk.read("agent/feedback.md").unwrap();
    assert!(
        feedback.ends_with(&format!(
            "· caret\nThe caret is too thin on dark. (said while in {})\n",
            disk.page_rel()
        )),
        "{feedback}"
    );
    assert_eq!(app.turns()[0].tools, ["note_feedback caret"]);
    assert_eq!(
        disk.read(&disk.page_rel()).unwrap(),
        page_before,
        "the page is untouched"
    );
}

#[gpui_kit::test]
fn stopping_an_answer_stops_it_at_once(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![
        Reply::Hang("Half an"),
        Reply::Text(vec!["Go on, then."]),
    ]);
    let disk = Disk::with_model(&model);
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    app.type_text("tell me everything");
    app.keys("cmd-enter");
    // The first words are on their way to the panel when ⌘. is pressed, from the page.
    std::thread::sleep(Duration::from_millis(300));
    app.keys("escape cmd-.");
    assert_eq!(app.turns()[0].status, Status::Stopped, "stopped at once");
    model.release();
    app.settle_answer();
    // Nothing more appears after ⌘.
    assert_eq!(app.turns()[0].answer, "");
    assert_eq!(app.turns()[0].status, Status::Stopped);

    // The thread goes on, and the model sees what it had said.
    app.keys("cmd-j");
    app.type_text("go on");
    app.keys("cmd-enter");
    app.settle_answer();
    assert_eq!(app.turns()[1].answer, "Go on, then.");
    assert_eq!(
        model.requests()[1]["messages"][2],
        json!({"role": "assistant", "content": "Half an"})
    );
}

#[gpui_kit::test]
fn the_first_ask_connects_a_model(cx: &mut TestAppContext) {
    let model = FakeModel::start(vec![Reply::Text(vec!["Hello."])]);
    let disk = Disk::empty();
    let mut app = launch(cx, &disk.pile);
    app.keys("cmd-l");
    let ask = app.ask();
    assert!(app.cx.update(|cx| ask.read(cx).is_setting_up()));

    // An endpoint off this machine needs https.
    app.keys("cmd-a");
    app.type_text("http://llm.example.com/v1");
    app.keys("tab");
    app.type_text("fake");
    app.keys("enter");
    assert_eq!(
        app.cx
            .update(|cx| ask.read(cx).setup_error().map(str::to_owned)),
        Some("Llm.example.com isn't this machine, so it needs https://".into())
    );

    app.keys("shift-tab cmd-a");
    app.type_text(&model.url);
    app.keys("enter");
    assert!(!app.cx.update(|cx| ask.read(cx).is_setting_up()));
    assert_eq!(
        Settings::load(&disk.pile).agent,
        Some(AgentSettings {
            base_url: model.url.clone(),
            model: "fake".into()
        })
    );
    assert!(app.panel_focused());

    app.type_text("hi");
    app.keys("cmd-enter");
    app.settle_answer();
    assert_eq!(app.turns()[0].answer, "Hello.");
    assert_eq!(
        app.body(),
        "",
        "nothing typed in the panel reached the page"
    );
}
