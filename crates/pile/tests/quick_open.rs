//! ⌘P quick open, as a person uses it: the panel lists the folder, typing narrows it, arrows move
//! the highlight, Enter / ⌘Enter open, Esc closes. Through a real (headless) window and the real
//! key bindings, on a folder on disk.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::{
    AnyWindowHandle, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render,
    Styled, TestAppContext, Window, div,
};
use pile::quick_open::{QuickOpen, QuickOpenEvent};
use pile_core::PileDir;

/// The window's root view: just the panel.
struct Host {
    quick_open: Entity<QuickOpen>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.quick_open.clone())
    }
}

struct Panel<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    quick_open: Entity<QuickOpen>,
    events: Rc<RefCell<Vec<QuickOpenEvent>>>,
}

/// Opens quick open on `disk`'s folder, focused, and waits for the listing.
fn open<'a>(cx: &'a mut TestAppContext, disk: &Disk, recent: &[&str]) -> Panel<'a> {
    cx.update(pile::init);
    let root = disk.root().to_path_buf();
    let pile = disk.pile.clone();
    let recent: Vec<PathBuf> = recent.iter().map(|rel| root.join(rel)).collect();
    let (window, host) = cx.update(|cx| {
        let options = pile::window_options(true, cx);
        gpui_kit::open_window(options, cx, |window, cx| {
            let quick_open = cx.new(|cx| QuickOpen::new(root, pile, recent, window, cx));
            quick_open.focus_handle(cx).focus(window, cx);
            cx.new(|_| Host { quick_open })
        })
        .expect("open window")
    });
    let quick_open = cx.update(|cx| host.read(cx).quick_open.clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|cx| {
        cx.subscribe(&quick_open, move |_, event: &QuickOpenEvent, _| {
            sink.borrow_mut().push(event.clone())
        })
        .detach()
    });
    cx.run_until_parked();
    Panel {
        cx,
        window,
        quick_open,
        events,
    }
}

impl Panel<'_> {
    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.cx.run_until_parked();
    }

    fn labels(&mut self) -> Vec<String> {
        self.cx.update(|cx| {
            self.quick_open
                .read(cx)
                .matches()
                .into_iter()
                .map(|(_, label)| label)
                .collect()
        })
    }

    fn paths(&mut self) -> Vec<PathBuf> {
        self.cx.update(|cx| {
            self.quick_open
                .read(cx)
                .matches()
                .into_iter()
                .map(|(path, _)| path)
                .collect()
        })
    }

    fn selected(&mut self) -> usize {
        self.cx.update(|cx| self.quick_open.read(cx).selected())
    }

    fn events(&self) -> Vec<QuickOpenEvent> {
        self.events.borrow().clone()
    }
}

/// A pile with day pages and notes, each modified a known time ago, plus things quick open must
/// leave out: a hidden file and a `node_modules` folder.
struct Disk {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Disk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        // Canonical, so paths compare equal to what the walk produces (macOS: /var → /private/var).
        let pile = PileDir::new(dir.path().canonicalize().unwrap());
        pile.ensure().unwrap();
        let disk = Disk { _dir: dir, pile };
        let minutes = |m: u64| Duration::from_secs(m * 60);
        disk.file(
            "days/2026-10-08.md",
            "---\nid: 01J\ncreated: 2026-10-08T07:12:00+01:00\nupdated: 2026-10-08T07:40:00+01:00\n---\n\n# Morning pages\n\nSlept well.\n",
            minutes(60),
        );
        disk.file(
            "days/2026-10-07.md",
            "---\nid: 01K\n---\n\nCalled the plumber about the sink\n",
            minutes(2 * 24 * 60),
        );
        disk.file(
            "notes/garden-plans.md",
            "Tomatoes, beans.\n",
            minutes(3 * 60),
        );
        disk.file("projects/website.md", "Redo the about page.\n", minutes(10));
        disk.file("reading.md", "Middlemarch\n", minutes(5 * 24 * 60));
        disk.file(".scratch.md", "hidden\n", minutes(1));
        disk.file(
            "node_modules/pkg/index.js",
            "module.exports = 1\n",
            minutes(1),
        );
        disk
    }

    fn root(&self) -> &Path {
        self.pile.root()
    }

    fn file(&self, rel: &str, text: &str, age: Duration) {
        let path = self.root().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(SystemTime::now() - age).unwrap();
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.root().join(rel)
    }
}

#[gpui_kit::test]
fn with_no_query_it_lists_recent_files_then_the_newest(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, &["reading.md", "days/2026-10-07.md"]);

    assert_eq!(
        panel.labels(),
        [
            "reading.md",
            "Wed 7 Oct 2026 · Called the plumber about the sink",
            "projects/website.md",
            "Thu 8 Oct 2026 · Morning pages",
            "notes/garden-plans.md",
        ]
    );
    assert_eq!(panel.paths()[1], disk.path("days/2026-10-07.md"));
    assert_eq!(panel.selected(), 0);
}

#[gpui_kit::test]
fn a_fuzzy_query_finds_the_note_and_enter_opens_it_here(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, &["reading.md"]);

    panel.type_text("gdnplan");
    assert_eq!(
        panel.labels().first().map(String::as_str),
        Some("notes/garden-plans.md")
    );

    panel.keys("enter");
    assert_eq!(
        panel.events(),
        [QuickOpenEvent::Open {
            path: disk.path("notes/garden-plans.md"),
            new_window: false,
        }]
    );
}

#[gpui_kit::test]
fn arrows_move_the_highlight_and_cmd_enter_opens_in_a_new_window(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, &[]);
    let rows = panel.labels().len();
    assert_eq!(rows, 5);

    panel.keys("up");
    assert_eq!(panel.selected(), 0, "the highlight stops at the top");
    panel.keys("down down down up");
    assert_eq!(panel.selected(), 2);
    panel.keys("ctrl-n ctrl-n ctrl-n ctrl-n");
    assert_eq!(
        panel.selected(),
        rows - 1,
        "the highlight stops at the bottom"
    );
    panel.keys("ctrl-p");
    assert_eq!(panel.selected(), rows - 2);

    let highlighted = panel.paths()[rows - 2].clone();
    panel.keys("cmd-enter");
    assert_eq!(
        panel.events(),
        [QuickOpenEvent::Open {
            path: highlighted,
            new_window: true,
        }]
    );

    panel.type_text("md");
    assert_eq!(panel.selected(), 0, "typing goes back to the best match");
}

#[gpui_kit::test]
fn escape_closes_and_enter_on_no_matches_does_nothing(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, &[]);

    panel.type_text("zzzz");
    assert!(panel.labels().is_empty());
    panel.keys("enter");
    assert!(panel.events().is_empty());

    panel.keys("escape");
    assert_eq!(panel.events(), [QuickOpenEvent::Dismiss]);
}
