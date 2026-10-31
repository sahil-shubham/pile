//! When this device syncs (`pile::sync`): as pile comes to the front, every 30 seconds while it
//! stays there, once as it goes to the back, and never while it's in the back; one sync at a
//! time, with requests during one folded into one more after it; a disconnect while one runs
//! stays disconnected; what a sync skipped shows in Settings until one goes through clean; a
//! link left in the folder is removed as soon as it's read; a page shown takes in what a sync
//! brings it while the sync runs. On GPUI's test clock, with each sync counted instead of run.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, TestAppContext, VisualTestContext};
use pile::pad::Pad;
use pile::sync::{self, EVERY, InMemory, Secrets, Synced};
use pile_core::PileDir;
use pile_sync::Report;
use pile_sync::connection::Connection;

const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";

/// What a sync does while it runs, with what it tells of pages open here.
type During = Box<dyn FnOnce(&sync::Opened) + Send>;

/// What the syncs did: how many ran, what the next ones report (clean when none is queued), and
/// what the next ones do while they run.
#[derive(Clone, Default)]
struct Syncs(Arc<Mutex<Queued>>);

/// How many syncs ran, the reports the next ones give, and what the next ones do while they run.
type Queued = (usize, VecDeque<io::Result<Report>>, VecDeque<During>);

impl Syncs {
    fn ran(&self) -> usize {
        self.0.lock().unwrap().0
    }

    fn next_reports(&self, report: io::Result<Report>) {
        self.0.lock().unwrap().1.push_back(report);
    }

    fn next_does(&self, during: impl FnOnce(&sync::Opened) + Send + 'static) {
        self.0.lock().unwrap().2.push_back(Box::new(during));
    }

    fn run(&self, open: &sync::Opened) -> io::Result<Report> {
        let mut syncs = self.0.lock().unwrap();
        syncs.0 += 1;
        if let Some(during) = syncs.2.pop_front() {
            during(open);
        }
        syncs.1.pop_front().unwrap_or_else(|| Ok(Report::default()))
    }
}

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
    syncs: Syncs,
    _dir: tempfile::TempDir,
}

fn launch(cx: &mut TestAppContext) -> App<'_> {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), MAC);
    pile.ensure().unwrap();
    let secrets = InMemory::default();
    secrets
        .save(&Connection {
            endpoint: format!("file://{}", dir.path().display()),
            key: "05".repeat(32),
            ..Connection::default()
        })
        .unwrap();
    let syncs = Syncs::default();
    cx.update(|cx| {
        pile::init(cx);
        // Settings asks OpenRouter which models keep nothing unless it's known.
        pile::agent::set_retention(
            pile_agent::zdr::ZeroRetention::parse(br#"{"data": []}"#).unwrap(),
            cx,
        );
    });
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        let counted = syncs.clone();
        sync::init_with(
            Some("Mac".into()),
            Arc::new(secrets),
            Arc::new(move |_: &PileDir, _: &Connection, _: &str, open: &sync::Opened| counted.run(open)),
            cx,
        );
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let pile = cx.update(|cx| pile::windows::pile(cx));
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
        syncs,
        _dir: dir,
    }
}

impl App<'_> {
    fn wait(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn come_forward(&mut self, window: AnyWindowHandle) {
        self.cx
            .update_window(window, |_, window, _| window.activate_window())
            .unwrap();
        self.cx.run_until_parked();
    }

    fn go_back(&mut self) {
        let active = self.cx.update(|cx| cx.active_window()).expect("in front");
        VisualTestContext::from_window(active, self.cx).deactivate_window();
        self.cx.run_until_parked();
    }

    fn ask(&mut self) {
        self.cx.update(sync::sync_now);
    }

    fn status(&mut self) -> sync::Status {
        self.cx.update(|cx| sync::status(cx))
    }
}

#[gpui_kit::test]
fn syncs_coming_to_the_front_every_30_seconds_there_and_once_going_to_the_back(
    cx: &mut TestAppContext,
) {
    let mut app = launch(cx);
    app.wait(EVERY * 10);
    assert_eq!(app.syncs.ran(), 0, "nothing while no window is in front");

    let main = app.window;
    app.come_forward(main);
    assert_eq!(app.syncs.ran(), 1, "one as it comes to the front");
    app.wait(EVERY - Duration::from_secs(1));
    assert_eq!(app.syncs.ran(), 1);
    app.wait(Duration::from_secs(1));
    assert_eq!(app.syncs.ran(), 2);
    app.wait(EVERY);
    assert_eq!(app.syncs.ran(), 3);

    // From one of pile's windows to another: pile stays in front.
    app.cx.update(pile::settings_page::open);
    app.cx.run_until_parked();
    let (settings, _) = app.cx.update(|cx| pile::settings_page::window(cx)).unwrap();
    app.come_forward(settings);
    app.come_forward(main);
    assert_eq!(
        app.syncs.ran(),
        3,
        "switching windows isn't coming to the front"
    );

    app.go_back();
    assert_eq!(app.syncs.ran(), 4, "one as it goes to the back");
    app.wait(EVERY * 10);
    assert_eq!(app.syncs.ran(), 4, "none while it's in the back");

    app.come_forward(main);
    assert_eq!(app.syncs.ran(), 5);
    app.wait(EVERY);
    assert_eq!(app.syncs.ran(), 6, "one timer, not one per stay in front");
}

#[gpui_kit::test]
fn asking_while_a_sync_runs_runs_one_more_after_it(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.ask();
    assert!(app.status().running);
    app.ask();
    app.ask();
    app.cx.run_until_parked();
    assert_eq!(
        app.syncs.ran(),
        2,
        "the one running, then one for both asks"
    );
    assert!(!app.status().running);
}

#[gpui_kit::test]
fn disconnecting_while_a_sync_runs_stays_disconnected(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.ask();
    app.ask();
    app.cx.update(sync::disconnect).expect("forgotten");
    app.cx.run_until_parked();
    assert_eq!(
        app.syncs.ran(),
        1,
        "the one running finishes; the one asked for doesn't"
    );
    let status = app.status();
    assert_eq!(status.place, None);
    assert_eq!(status.last, None, "a sync from before says nothing now");
    let main = app.window;
    app.come_forward(main);
    app.wait(EVERY * 3);
    assert_eq!(app.syncs.ran(), 1, "nothing syncs while disconnected");
}

#[gpui_kit::test]
fn a_sync_that_skipped_pages_says_so_until_one_goes_through_clean(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    app.syncs.next_reports(Ok(Report {
        problems: vec!["days/2026-10-19.md: unreadable".into()],
        ..Report::default()
    }));
    app.ask();
    app.cx.run_until_parked();
    let Some(Ok(Synced { problems, .. })) = app.status().last else {
        panic!("{:?}", app.status());
    };
    assert_eq!(problems, ["days/2026-10-19.md: unreadable"]);

    app.cx.update(pile::settings_page::open);
    app.cx.run_until_parked();
    let shown = || {
        move |cx: &mut gpui_kit::App| {
            let (_, page) = pile::settings_page::window(cx).unwrap();
            page.read(cx).visible_text(cx)
        }
    };
    let text = app.cx.update(shown());
    assert!(
        text.contains("with a problem: days/2026-10-19.md: unreadable"),
        "{text}"
    );

    app.syncs
        .next_reports(Err(io::Error::other("the bucket is gone")));
    app.ask();
    app.cx.run_until_parked();
    let text = app.cx.update(shown());
    assert!(text.contains("Couldn't sync: the bucket is gone"), "{text}");

    app.syncs.next_reports(Ok(Report {
        problems: vec!["a.md: unreadable".into(), "b.md: unreadable".into()],
        ..Report::default()
    }));
    app.ask();
    app.cx.run_until_parked();
    let text = app.cx.update(shown());
    assert!(
        text.contains("with 2 problems. The first: a.md: unreadable"),
        "{text}"
    );

    app.ask();
    app.cx.run_until_parked();
    let text = app.cx.update(shown());
    assert!(
        text.contains("Synced just now") && !text.contains("problem"),
        "a clean sync clears it: {text}"
    );
}

#[gpui_kit::test]
fn a_link_left_in_the_folder_is_gone_once_read_even_if_it_cant_be_used(cx: &mut TestAppContext) {
    let app = launch(cx);
    app.cx.update(sync::disconnect).expect("forgotten");
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("sync-link");
    let bucket = tempfile::tempdir().unwrap();

    std::fs::write(&file, "not a link").unwrap();
    let taken = app.cx.update(|cx| sync::take_link_file(&file, cx));
    assert!(taken.is_err());
    assert!(!file.exists(), "it held a key: it doesn't stay behind");

    // A link carrying a token pile minted for this device: checked, taken, kept.
    let minted = Connection {
        endpoint: format!("file://{}", bucket.path().display()),
        key_id: "phone-token".into(),
        key: "07".repeat(32),
        minted: Some(pile_sync::connection::Minted {
            account: "acct".into(),
            name: "pile · iPhone · 2026-10-26".into(),
        }),
        ..Connection::default()
    };
    std::fs::write(&file, minted.link()).unwrap();
    let joining = app
        .cx
        .update(|cx| sync::take_link_file(&file, cx))
        .unwrap()
        .expect("a link");
    assert!(!file.exists());
    let joined = std::rc::Rc::new(std::cell::RefCell::new(None));
    let into = joined.clone();
    app.cx
        .update(|cx| cx.spawn(async move |_| *into.borrow_mut() = Some(joining.await)))
        .detach();
    app.cx.run_until_parked();
    assert_eq!(joined.borrow_mut().take(), Some(Ok(())));
    assert_eq!(
        app.cx.update(|cx| sync::connection(cx)),
        Some(minted.clone())
    );
    let notes: Vec<_> = std::fs::read_dir(bucket.path().join("j"))
        .unwrap()
        .collect();
    assert_eq!(notes.len(), 1, "the token is taken for this device");
    // Its own token isn't handed on as a link: another device gets one of its own.
    assert_eq!(app.cx.update(|cx| sync::link(cx)), None);
    assert!(
        app.cx
            .update(|cx| sync::take_link_file(&file, cx))
            .unwrap()
            .is_none()
    );
}

#[gpui_kit::test]
fn going_to_the_back_keeps_pile_running_until_its_syncs_are_done(cx: &mut TestAppContext) {
    let mut app = launch(cx);
    // What the system was asked, and how many syncs had run by then.
    let asked = Arc::new(Mutex::new(Vec::<(&str, usize)>::new()));
    let (syncs, log) = (app.syncs.clone(), asked.clone());
    app.cx.update(|cx| {
        sync::keep_running_with(
            Arc::new(move || {
                log.lock().unwrap().push(("keep", syncs.ran()));
                let (syncs, log) = (syncs.clone(), log.clone());
                Box::new(move || log.lock().unwrap().push(("let go", syncs.ran())))
            }),
            cx,
        )
    });
    let main = app.window;
    app.come_forward(main);
    assert_eq!(app.syncs.ran(), 1);
    assert!(asked.lock().unwrap().is_empty(), "coming to the front keeps nothing");

    // A sync running as pile goes to the back: the one going there asks for runs after it, and
    // pile is let go only once both are done.
    app.ask();
    app.go_back();
    assert_eq!(app.syncs.ran(), 3);
    let got = asked.lock().unwrap().clone();
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!(got[0].0, "keep");
    assert_eq!(got[1], ("let go", 3), "after the last sync");

    // Not connected: nothing runs, and pile is let go at once.
    app.come_forward(main);
    app.cx.update(sync::disconnect).expect("forgotten");
    app.go_back();
    assert_eq!(app.syncs.ran(), 4);
    assert_eq!(asked.lock().unwrap()[2..], [("keep", 4), ("let go", 4)]);
}

/// A first sync on a big pile takes minutes; today's page, shown as pile starts (empty: no file
/// before its first keystroke), takes in what the sync brings it as the sync tells of it, while
/// the sync still runs: the report at its end says nothing of the page here.
#[gpui_kit::test]
fn a_page_shown_takes_in_what_a_sync_brings_it_while_the_sync_runs(cx: &mut TestAppContext) {
    use pile_core::time::now;
    let mut app = launch(cx);
    let day = now().date();
    let today = app.pile.day_page(day);
    let pad = app.pad.clone();
    assert_eq!(app.cx.update(|cx| pad.read(cx).path()), Some(today.clone()), "pile shows today");
    let (private, at) = (app.pile.private(), today.clone());
    app.syncs.next_does(move |open| {
        // What a pull appends: another device's history of the day. Then it tells of the page,
        // and goes on.
        let start = pile_core::Page::day(day).text();
        let id = pile_core::page::day_id(day).to_string();
        let mut theirs =
            pile_core::log::DocLog::start(&private, "01JA0000000000000000000001", &id, &at, &start, None, &now()).unwrap();
        theirs.record(&format!("{start}Written on the phone.\n"), pile_core::Src::Key, &now(), &now()).unwrap();
        theirs.sync().unwrap();
        open(&at);
    });
    app.ask();
    let body = |app: &mut App| app.cx.update(|cx| pad.read(cx).body(cx));
    for _ in 0..1000 {
        app.cx.run_until_parked();
        if body(&mut app).ends_with("Written on the phone.\n") {
            break;
        }
        // The writer works the merge out on its own thread; the page looks on its clock.
        std::thread::sleep(Duration::from_millis(10));
        app.cx.executor().advance_clock(Duration::from_millis(10));
    }
    assert!(body(&mut app).ends_with("Written on the phone.\n"), "{:?}", body(&mut app));
    assert_eq!(app.syncs.ran(), 1);
}
