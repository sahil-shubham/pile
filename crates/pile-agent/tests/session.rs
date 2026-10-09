//! Whole conversations against a fake model server: what's sent, what comes back, what's kept.

use std::fs;
use std::sync::mpsc;
use std::time::Duration;

use pile_agent::fake::{FakeModel, Reply};
use pile_agent::store;
use pile_agent::{Config, Endpoint, Event, Question, Session};
use serde_json::json;

struct Setup {
    dir: tempfile::TempDir,
    session: Session,
    events: mpsc::Receiver<Event>,
}

fn setup(model: &FakeModel) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("days")).unwrap();
    fs::write(dir.path().join("days/2026-10-09.md"), "on disk\n").unwrap();
    let (tx, events) = mpsc::channel();
    let config = Config {
        endpoint: Endpoint {
            base_url: model.url.clone(),
            model: "fake".into(),
            key: None,
        },
        root: dir.path().to_path_buf(),
        threads: dir.path().join(".pile/threads"),
    };
    let session = Session::spawn(config, move |e| {
        let _ = tx.send(e);
    });
    Setup {
        dir,
        session,
        events,
    }
}

fn question(text: &str, quote: Option<&str>) -> Question {
    Question {
        text: text.into(),
        page: Some("days/2026-10-09.md".into()),
        quote: quote.map(Into::into),
        page_text: Some("on screen, not saved yet\n".into()),
    }
}

fn thread_records(dir: &std::path::Path) -> Vec<serde_json::Value> {
    let threads = dir.join(".pile/threads");
    let file = fs::read_dir(threads)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    store::read(&file).unwrap()
}

#[test]
fn a_question_about_a_selection_reads_the_page_and_answers() {
    let model = FakeModel::start(vec![
        Reply::Tool {
            name: "read_file",
            arguments: json!({"path": "days/2026-10-09.md"}),
        },
        Reply::Text(vec!["It says ", "\"on screen\"."]),
    ]);
    let s = setup(&model);
    s.session
        .ask(question("what does it say?", Some("a line\nanother")));
    s.session.settle();
    let events: Vec<Event> = s.events.try_iter().collect();
    assert_eq!(
        events,
        [
            Event::Tool {
                name: "read_file".into(),
                detail: "days/2026-10-09.md".into()
            },
            Event::Text("It says ".into()),
            Event::Text("\"on screen\".".into()),
            Event::Done,
        ]
    );

    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    let first = &requests[0]["messages"];
    assert_eq!(first[0]["role"], "system");
    assert_eq!(
        first[1]["content"],
        "From days/2026-10-09.md:\n> a line\n> another\n\nwhat does it say?"
    );
    // The tool read the page as it is on screen, not the disk.
    let second = requests[1]["messages"].as_array().unwrap();
    assert_eq!(
        second.last().unwrap()["content"],
        "1\ton screen, not saved yet\n"
    );
    assert_eq!(
        second[2]["tool_calls"][0]["function"]["arguments"],
        r#"{"path":"days/2026-10-09.md"}"#
    );
    // A local endpoint never gets OpenRouter's routing block.
    assert!(requests.iter().all(|r| r.get("provider").is_none()));

    let kinds: Vec<String> = thread_records(s.dir.path())
        .iter()
        .map(|r| r["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        kinds,
        [
            "user",
            "request",
            "assistant",
            "tool",
            "request",
            "usage",
            "assistant"
        ]
    );

    // A follow-up continues the same thread.
    s.session.ask(question("and?", None));
    s.session.settle();
    let third = &model.requests()[2]["messages"];
    assert_eq!(third.as_array().unwrap().len(), 6);
    assert!(
        third[5]["content"]
            .as_str()
            .unwrap()
            .starts_with("The page days/2026-10-09.md, as it is on screen:")
    );
}

#[test]
fn feedback_about_pile_is_written_down() {
    let model = FakeModel::start(vec![
        Reply::Tool {
            name: "note_feedback",
            arguments: json!({"text": "The caret is too thin.", "about": "caret"}),
        },
        Reply::Text(vec!["Noted in feedback.md."]),
    ]);
    let s = setup(&model);
    s.session.ask(question("the caret is too thin", None));
    s.session.settle();
    let feedback = fs::read_to_string(s.dir.path().join("agent/feedback.md")).unwrap();
    assert!(
        feedback.contains("· caret\nThe caret is too thin. (said while in days/2026-10-09.md)\n"),
        "{feedback}"
    );
    assert_eq!(s.events.try_iter().last(), Some(Event::Done));
}

#[test]
fn stopping_keeps_what_arrived_and_the_thread_goes_on() {
    let model = FakeModel::start(vec![Reply::Hang("Half an"), Reply::Text(vec!["Next."])]);
    let s = setup(&model);
    s.session.ask(question("long answer please", None));
    assert_eq!(
        s.events.recv_timeout(Duration::from_secs(5)).unwrap(),
        Event::Text("Half an".into())
    );
    s.session.stop();
    model.release();
    s.session.settle();
    assert_eq!(s.events.try_iter().collect::<Vec<_>>(), [Event::Stopped]);

    s.session.ask(question("go on", None));
    s.session.settle();
    let messages = &model.requests()[1]["messages"];
    assert_eq!(
        messages[2],
        json!({"role": "assistant", "content": "Half an"})
    );
    assert_eq!(s.events.try_iter().last(), Some(Event::Done));
    assert!(
        thread_records(s.dir.path())
            .iter()
            .any(|r| r["kind"] == "stopped")
    );
}

#[test]
fn errors_say_what_happened() {
    let model = FakeModel::start(vec![
        Reply::Status(
            404,
            r#"{"error":{"message":"No endpoints found matching your data policy"}}"#,
        ),
        Reply::Status(401, r#"{"error":{"message":"User not found."}}"#),
    ]);
    let s = setup(&model);
    s.session.ask(question("hi", None));
    s.session.ask(question("hi", None));
    s.session.settle();
    let events: Vec<Event> = s.events.try_iter().collect();
    assert_eq!(
        events,
        [
            Event::Failed(
                "No zero-retention provider serves this model right now; pick another model".into()
            ),
            Event::Failed("The key was rejected (User not found.)".into()),
        ]
    );

    let s = setup(&FakeModel::start(vec![]));
    drop(s.session);
    let unreachable = Endpoint {
        base_url: "http://127.0.0.1:9/v1".into(),
        model: "m".into(),
        key: None,
    };
    let (tx, rx) = mpsc::channel();
    let session = Session::spawn(
        Config {
            endpoint: unreachable,
            root: s.dir.path().into(),
            threads: s.dir.path().join("t"),
        },
        move |e| {
            let _ = tx.send(e);
        },
    );
    session.ask(question("hi", None));
    session.settle();
    assert!(
        matches!(rx.try_recv(), Ok(Event::Failed(e)) if e.starts_with("Can't reach 127.0.0.1:9"))
    );
}
