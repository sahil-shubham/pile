//! The picker, as a person uses it: files mode lists the folder and typing narrows it; text mode
//! finds lines; ↓ goes into the list (the preview opens) and ↑ from the first row back to the
//! input; Enter / ⌘Enter open, Esc goes back, then closes. Through a real (headless) window and
//! the real key bindings, on a folder on disk.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::{
    AnyWindowHandle, AppContext, Context, Entity, Focusable, IntoElement, ParentElement, Render,
    Styled, TestAppContext, Window, div,
};
use pile::quick_open::{Mode, PreviewKind, QuickOpen, QuickOpenEvent};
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

/// Opens the picker in `mode` on `disk`'s folder, focused, and waits for the listing.
fn open<'a>(cx: &'a mut TestAppContext, disk: &Disk, mode: Mode, recent: &[&str]) -> Panel<'a> {
    cx.update(pile::init);
    let root = disk.root().to_path_buf();
    let pile = disk.pile.clone();
    let recent: Vec<PathBuf> = recent.iter().map(|rel| root.join(rel)).collect();
    let (window, host) = cx.update(|cx| {
        let options = pile::window_options(true, cx);
        gpui_kit::open_window(options, cx, |window, cx| {
            let quick_open = cx.new(|cx| QuickOpen::new(mode, root, pile, recent, window, cx));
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

    fn browsing(&mut self) -> bool {
        self.cx.update(|cx| self.quick_open.read(cx).browsing())
    }

    fn previewed(&mut self) -> Option<(PathBuf, usize)> {
        self.cx.update(|cx| self.quick_open.read(cx).previewed())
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
        let pile = PileDir::new(
            dir.path().canonicalize().unwrap(),
            "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
        );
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
    let mut panel = open(
        cx,
        &disk,
        Mode::Files,
        &["reading.md", "days/2026-10-07.md"],
    );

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
    let mut panel = open(cx, &disk, Mode::Files, &["reading.md"]);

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
            line: None,
            new_window: false,
        }]
    );
}

#[gpui_kit::test]
fn arrows_go_into_the_list_and_back_and_cmd_enter_opens_in_a_new_window(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, Mode::Files, &[]);
    let rows = panel.labels().len();
    assert_eq!(rows, 5);
    assert!(!panel.browsing());

    panel.keys("up");
    assert_eq!(
        (panel.selected(), panel.browsing()),
        (0, false),
        "nothing above the input"
    );
    // The first ↓ goes from the input into the list, on the first row, and opens its preview.
    panel.keys("down");
    assert_eq!((panel.selected(), panel.browsing()), (0, true));
    assert_eq!(panel.previewed(), Some((panel.paths()[0].clone(), 1)));
    panel.keys("down down up");
    assert_eq!(panel.selected(), 1);
    assert_eq!(
        panel.previewed().map(|p| p.0),
        Some(panel.paths()[1].clone())
    );
    panel.keys("ctrl-n ctrl-j ctrl-n ctrl-n");
    assert_eq!(
        panel.selected(),
        rows - 1,
        "the highlight stops at the bottom"
    );
    panel.keys("ctrl-k");
    assert_eq!(panel.selected(), rows - 2);

    let highlighted = panel.paths()[rows - 2].clone();
    panel.keys("cmd-enter");
    assert_eq!(
        panel.events(),
        [QuickOpenEvent::Open {
            path: highlighted,
            line: None,
            new_window: true,
        }]
    );

    panel.type_text("md");
    assert_eq!(panel.selected(), 0, "typing goes back to the best match");
    // ↑ from the first row goes back to the input; the preview folds away.
    panel.keys("up");
    assert_eq!((panel.selected(), panel.browsing()), (0, false));
}

#[gpui_kit::test]
fn escape_closes_and_enter_on_no_matches_does_nothing(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, Mode::Files, &[]);

    // A query that can't be a note's name: no row offers to make it.
    panel.type_text("zz:zz");
    assert!(panel.labels().is_empty());
    panel.keys("enter");
    assert!(panel.events().is_empty());

    panel.keys("down");
    assert!(!panel.browsing(), "an empty list can't be gone into");
    panel.keys("escape");
    assert_eq!(panel.events(), [QuickOpenEvent::Dismiss]);
}

#[gpui_kit::test]
fn text_mode_finds_lines_newest_first_and_opens_at_the_line(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, Mode::Text, &[]);
    assert!(panel.labels().is_empty(), "nothing until you type");

    panel.type_text("the");
    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    // "the" is in website.md (10 min old) and the 7 Oct day page (2 days old), newest first.
    assert_eq!(
        panel.labels(),
        [
            "projects/website.md:1  Redo the about page.",
            "days/2026-10-07.md:5  Called the plumber about the sink",
        ]
    );

    // Into the list: the preview shows the day page from a few lines before the hit (line 5).
    panel.keys("down down");
    assert_eq!(
        panel.previewed(),
        Some((disk.path("days/2026-10-07.md"), 2))
    );
    panel.keys("enter");
    assert_eq!(
        panel.events(),
        [QuickOpenEvent::Open {
            path: disk.path("days/2026-10-07.md"),
            line: Some(5),
            new_window: false,
        }]
    );

    // Esc goes back to the input first, then closes.
    panel.keys("escape");
    assert!(!panel.browsing());
    assert_eq!(panel.events().len(), 1);
    panel.keys("escape");
    assert_eq!(panel.events().last(), Some(&QuickOpenEvent::Dismiss));
}

#[gpui_kit::test]
fn text_mode_says_when_nothing_matches_and_a_capital_makes_it_exact(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, Mode::Text, &[]);
    panel.type_text("Tomatoes");
    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    assert_eq!(
        panel.labels(),
        ["notes/garden-plans.md:1  Tomatoes, beans."]
    );
    panel.type_text("X");
    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    assert!(panel.labels().is_empty());
    let note = |panel: &mut Panel| panel.cx.update(|cx| panel.quick_open.read(cx).note(cx));
    assert_eq!(note(&mut panel), Some("No lines match"));

    // Typing on past a miss: the note stays while the next search runs, not blinking off.
    panel.cx.simulate_input(panel.window, "Y");
    panel.cx.run_until_parked();
    assert_eq!(note(&mut panel), Some("No lines match"));
    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    assert_eq!(note(&mut panel), Some("No lines match"));
}

/// Typing more keeps the last query's lines on screen until the new search has a listful (or has
/// finished), then swaps them in one go: the list never empties between keystrokes.
#[gpui_kit::test]
fn text_mode_keeps_the_last_results_until_the_new_ones_are_ready(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut panel = open(cx, &disk, Mode::Text, &[]);
    panel.type_text("the");
    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    let before = panel.labels();
    assert_eq!(before.len(), 2);

    // The next key starts a new search; until it lands, the old lines stay.
    panel.cx.simulate_input(panel.window, " ");
    panel.cx.run_until_parked();
    assert_eq!(panel.labels(), before);
    panel.cx.simulate_input(panel.window, "plumber");
    panel.cx.run_until_parked();
    assert_eq!(panel.labels(), before);

    panel
        .cx
        .executor()
        .advance_clock(Duration::from_millis(100));
    panel.cx.run_until_parked();
    assert_eq!(
        panel.labels(),
        ["days/2026-10-07.md:5  Called the plumber about the sink"]
    );
}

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

/// The preview shows an image as the image and another binary file as a note, not as garbled
/// text; a note is still text.
#[gpui_kit::test]
fn the_preview_shows_images_and_says_when_a_file_is_binary(cx: &mut TestAppContext) {
    let disk = Disk::new();
    std::fs::create_dir_all(disk.path("assets")).unwrap();
    std::fs::write(disk.path("assets/photo.png"), png(40, 30, 200)).unwrap();
    let mut blob = b"PK\x03\x04".to_vec();
    blob.extend([0u8; 2048]);
    std::fs::write(disk.path("assets/archive.bin"), blob).unwrap();
    let mut panel = open(cx, &disk, Mode::Files, &[]);
    let kind = |panel: &mut Panel| {
        panel
            .cx
            .update(|cx| panel.quick_open.read(cx).preview_kind())
    };

    panel.type_text("photo");
    panel.keys("down");
    assert_eq!(
        kind(&mut panel),
        Some((disk.path("assets/photo.png"), PreviewKind::Image(40, 30)))
    );
    assert_eq!(panel.previewed(), None, "no text lines for an image");

    panel.keys("up");
    panel.keys("cmd-a backspace");
    panel.type_text("archive");
    panel.keys("down");
    assert_eq!(
        kind(&mut panel),
        Some((
            disk.path("assets/archive.bin"),
            PreviewKind::Note("Binary file · 2 KB".into())
        ))
    );

    panel.keys("up cmd-a backspace");
    panel.type_text("gdnplan");
    panel.keys("down");
    assert_eq!(
        kind(&mut panel),
        Some((disk.path("notes/garden-plans.md"), PreviewKind::Text))
    );
    assert_eq!(
        panel.previewed(),
        Some((disk.path("notes/garden-plans.md"), 1))
    );
}
