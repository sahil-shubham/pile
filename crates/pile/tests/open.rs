//! Opening any file or folder, as a person does: from Finder or `pile path` (both arrive as
//! `windows::open`), ⌘P, the sidebar, back and forward, day stepping. Through the real windows and
//! key bindings; every flow checks what's on screen and what's on disk.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AppContext as _, TestAppContext};
use pile::pad::Shown;
use pile::sidebar::View;
use pile::style::Style;
use pile::windows::{self, PadWindow};
use pile_core::PileDir;
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;

struct App<'a> {
    cx: &'a mut TestAppContext,
}

fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> App<'a> {
    cx.update(pile::init);
    let p = pile.clone();
    cx.update(|cx| {
        windows::init(p, cx);
        windows::open_main(cx);
    });
    cx.run_until_parked();
    App { cx }
}

impl App<'_> {
    fn windows(&mut self) -> Vec<PadWindow> {
        self.cx.update(|cx| windows::pads(cx))
    }

    fn main(&mut self) -> PadWindow {
        self.cx
            .update(|cx| windows::main_window(cx))
            .expect("main window")
    }

    /// Finder, the Dock and `pile path` all end here.
    fn open(&mut self, path: &Path, line: Option<usize>) {
        let path = path.to_path_buf();
        self.cx.update(|cx| windows::open(&path, line, cx));
        self.wait(50);
    }

    fn keys(&mut self, w: &PadWindow, keys: &str) {
        self.cx.simulate_keystrokes(w.window, keys);
        self.wait(90);
    }

    fn type_text(&mut self, w: &PadWindow, text: &str) {
        self.cx.simulate_input(w.window, text);
        self.wait(90);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        for w in self.windows() {
            self.cx
                .update(|cx| w.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        }
        self.cx.run_until_parked();
    }

    fn title(&mut self, w: &PadWindow) -> String {
        self.cx.update(|cx| w.pad.read(cx).title())
    }

    fn shown(&mut self, w: &PadWindow) -> Option<Shown> {
        self.cx.update(|cx| w.pad.read(cx).shown().cloned())
    }

    fn body(&mut self, w: &PadWindow) -> String {
        self.cx.update(|cx| w.pad.read(cx).body(cx))
    }

    fn caret(&mut self, w: &PadWindow) -> usize {
        self.cx.update(|cx| w.pad.read(cx).caret(cx))
    }

    fn root(&mut self, w: &PadWindow) -> PathBuf {
        self.cx.update(|cx| w.pad.read(cx).root().to_path_buf())
    }

    fn notice(&mut self, w: &PadWindow) -> Option<String> {
        self.cx
            .update(|cx| w.pad.read(cx).notice().map(str::to_owned))
    }

    /// The window in front.
    fn active(&mut self) -> Option<gpui_kit::AnyWindowHandle> {
        self.cx.update(|cx| cx.active_window())
    }

    /// Clicks `w` to the front.
    fn activate(&mut self, w: &PadWindow) {
        self.cx
            .update_window(w.window, |_, window, _| window.activate_window())
            .unwrap();
        self.wait(16);
    }

    /// ⌘P in `w`, the file named `query`, then `key` (`enter` or `cmd-enter`).
    fn pick(&mut self, w: &PadWindow, query: &str, key: &str) {
        self.activate(w);
        self.keys(w, "cmd-p");
        self.type_text(w, query);
        self.keys(w, key);
    }

    /// The quads painted in `w`'s last frame in `colour`, in logical pixels.
    fn quads(
        &mut self,
        w: &PadWindow,
        colour: impl Fn(&Style) -> gpui_kit::Hsla,
    ) -> Vec<gpui_kit::Bounds<f32>> {
        self.cx
            .update_window(w.window, |_, window, cx| {
                let background: gpui_kit::Background = colour(Style::get(cx)).into();
                let scale = window.scale_factor();
                window
                    .painted_quads()
                    .into_iter()
                    .filter(|q| q.background == background)
                    .map(|q| gpui_kit::Bounds {
                        origin: gpui_kit::point(
                            q.bounds.origin.x.as_f32() / scale,
                            q.bounds.origin.y.as_f32() / scale,
                        ),
                        size: gpui_kit::size(
                            q.bounds.size.width.as_f32() / scale,
                            q.bounds.size.height.as_f32() / scale,
                        ),
                    })
                    .collect()
            })
            .unwrap()
    }

    /// The carets painted in `w`: quads in the caret's colour where the page's caret is.
    fn carets(&mut self, w: &PadWindow) -> Vec<gpui_kit::Bounds<f32>> {
        let at = self
            .cx
            .update(|cx| w.pad.read(cx).caret_bounds(cx))
            .expect("the caret's place is in view");
        let x = f32::from(at.origin.x);
        self.quads(w, |s| s.palette.accent)
            .into_iter()
            .filter(|q| (q.origin.x - x).abs() < 1.0)
            .collect()
    }

    fn quit(self) {
        self.cx.update(|cx| cx.shutdown());
        self.cx.run_until_parked();
    }
}

/// A pile and, beside it, a folder that isn't part of it. Paths are canonical (macOS's temp
/// folder is behind a symlink), as the app sees them.
struct Disk {
    _dir: tempfile::TempDir,
    pile: PileDir,
    outside: PathBuf,
}

impl Disk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let pile = PileDir::new(base.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        let outside = base.join("code");
        std::fs::create_dir_all(outside.join("docs")).unwrap();
        Disk {
            _dir: dir,
            pile,
            outside,
        }
    }

    fn write(&self, path: &Path, text: &str) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        path.to_path_buf()
    }

    fn read(&self, path: &Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }
}

fn today() -> Shown {
    Shown::Day(day_of(&now()))
}

#[gpui_kit::test]
fn a_note_in_the_pile_opens_in_place_and_back_returns_to_today(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let idea = disk.write(
        &disk.pile.root().join("notes/idea.md"),
        "# Idea\n\nTry a pile.\n",
    );
    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    app.type_text(&main, "Morning.");
    app.wait(1_000);

    app.open(&idea, None);
    assert_eq!(app.windows().len(), 1, "inside the pile: no new window");
    assert_eq!(app.shown(&main), Some(Shown::File(idea.clone())));
    assert_eq!(app.title(&main), "idea", "the name it was made with");
    assert_eq!(app.caret(&main), 0, "a file opens at its top");

    // Edits go to the file, whole, with nothing added.
    app.keys(&main, "cmd-down");
    app.type_text(&main, "Then write.\n");
    app.wait(1_000);
    assert_eq!(disk.read(&idea), "# Idea\n\nTry a pile.\nThen write.\n");

    // ⌘[ goes back to today with the caret where it was; ⌘] returns to the note, likewise.
    let idea_caret = app.caret(&main);
    app.keys(&main, "cmd-[");
    assert_eq!(app.shown(&main), Some(today()));
    assert_eq!(app.body(&main), "Morning.");
    assert_eq!(app.caret(&main), "Morning.".len());
    app.keys(&main, "cmd-]");
    assert_eq!(app.shown(&main), Some(Shown::File(idea.clone())));
    assert_eq!(app.caret(&main), idea_caret);

    // `pile notes/idea.md:3` (already on screen): the caret moves to line 3.
    app.open(&idea, Some(3));
    assert_eq!(app.caret(&main), "# Idea\n\n".len());

    // ⌘T: today, at its end.
    app.keys(&main, "cmd-t");
    assert_eq!(app.shown(&main), Some(today()));
    app.quit();
}

#[gpui_kit::test]
fn files_outside_the_pile_open_in_a_window_for_their_folder(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let readme = disk.write(&disk.outside.join("README.md"), "# code\n");
    let guide = disk.write(&disk.outside.join("docs/guide.md"), "Guide.\n");
    let mut app = launch(cx, &disk.pile);

    app.open(&guide, None);
    let windows = app.windows();
    assert_eq!(windows.len(), 2, "outside the pile: its own window");
    let docs = windows
        .iter()
        .find(|w| !app.cx.update(|cx| w.pad.read(cx).is_main()))
        .unwrap()
        .clone();
    assert_eq!(app.root(&docs), disk.outside.join("docs"));
    assert_eq!(app.body(&docs), "Guide.\n");

    // A file in the folder's parent isn't in that window's folder: another window.
    app.open(&readme, None);
    assert_eq!(app.windows().len(), 3);
    // Opening what's already on screen brings its window forward instead of a duplicate.
    app.open(&guide, None);
    assert_eq!(app.windows().len(), 3);
    // With windows on both `code/` and `code/docs/`, a new file in docs goes to the closer one.
    let install = disk.write(&disk.outside.join("docs/install.md"), "Install.\n");
    app.open(&install, None);
    assert_eq!(app.windows().len(), 3);
    assert_eq!(app.shown(&docs), Some(Shown::File(install)));

    // ⌘W closes a window. The guide is now under the README window's folder, so it opens
    // there, in place, rather than in a new window.
    app.keys(&docs, "cmd-w");
    assert_eq!(app.windows().len(), 2);
    let readme_window = app
        .windows()
        .into_iter()
        .find(|w| app.cx.update(|cx| w.pad.read(cx).root() == disk.outside))
        .unwrap();
    app.open(&guide, None);
    assert_eq!(app.windows().len(), 2);
    assert_eq!(app.shown(&readme_window), Some(Shown::File(guide)));
    app.keys(&readme_window, "cmd-[");
    assert_eq!(app.shown(&readme_window), Some(Shown::File(readme)));
    app.quit();
}

#[gpui_kit::test]
fn a_folder_opens_with_its_files_and_quick_open(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write(&disk.outside.join("README.md"), "# code\n");
    let guide = disk.write(
        &disk.outside.join("docs/guide.md"),
        "# Guide\n\n## Install\n\nRun it.\n",
    );
    let mut app = launch(cx, &disk.pile);

    app.open(&disk.outside, None);
    let windows = app.windows();
    assert_eq!(windows.len(), 2);
    let folder = windows
        .into_iter()
        .find(|w| app.cx.update(|cx| !w.pad.read(cx).is_main()))
        .unwrap();
    assert_eq!(app.shown(&folder), None, "nothing chosen yet");
    assert_eq!(app.title(&folder), "code");
    let sidebar = app
        .cx
        .update(|cx| folder.pad.read(cx).sidebar().cloned())
        .expect("sidebar shown");
    assert_eq!(
        app.cx.update(|cx| sidebar.read(cx).rows()),
        ["docs/", "README.md"]
    );

    // ⌘P in this window searches this folder.
    app.keys(&folder, "cmd-p");
    app.type_text(&folder, "guide");
    app.keys(&folder, "enter");
    assert_eq!(app.shown(&folder), Some(Shown::File(guide.clone())));
    assert!(
        app.cx
            .update(|cx| folder.pad.read(cx).quick_open_panel().is_none())
    );

    // ⌃⌘2: the outline; enter on a heading moves the caret there.
    app.keys(&folder, "ctrl-cmd-2");
    assert_eq!(app.cx.update(|cx| sidebar.read(cx).view()), View::Outline);
    app.keys(&folder, "down enter");
    assert_eq!(app.caret(&folder), "# Guide\n\n".len());

    // Opening the folder again brings this window forward.
    app.open(&disk.outside, None);
    assert_eq!(app.windows().len(), 2);
    app.quit();
}

/// `pile .` on a cold start opens only that folder. ⌘T then brings today in beside it, and the
/// folder window stays the home for its files.
#[gpui_kit::test]
fn launched_on_a_folder_today_comes_when_asked(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let readme = disk.write(&disk.outside.join("README.md"), "# code\n");
    cx.update(pile::init);
    let pile = disk.pile.clone();
    // As `pile .` hands it over: the working directory joined with ".".
    let dot = disk.outside.join(".");
    cx.update(|cx| {
        windows::init(pile, cx);
        windows::open(&dot, None, cx);
    });
    cx.run_until_parked();
    let mut app = App { cx };

    let windows = app.windows();
    assert_eq!(windows.len(), 1, "only the folder, no today window");
    let folder = windows[0].clone();
    assert_eq!(app.root(&folder), disk.outside);

    app.keys(&folder, "cmd-t");
    assert_eq!(app.windows().len(), 2);
    let main = app.main();
    assert_eq!(app.shown(&main), Some(today()));

    app.open(&readme, None);
    assert_eq!(app.windows().len(), 2, "no second window on the folder");
    assert_eq!(app.shown(&folder), Some(Shown::File(readme)));
    app.quit();
}

/// Started to open one note in the pile (Finder, `pile note.md`): the main window opens on that
/// note without visiting today's page first, so there's nothing to go back to until you move.
#[gpui_kit::test]
fn launched_on_a_pile_note_opens_just_that_note(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let note = disk.write(
        &disk.pile.root().join("notes/idea.md"),
        "# Idea\n\nline two\n",
    );
    cx.update(pile::init);
    let pile = disk.pile.clone();
    cx.update(|cx| {
        windows::init(pile, cx);
        windows::open(&note, Some(3), cx);
    });
    cx.run_until_parked();
    let mut app = App { cx };

    let windows = app.windows();
    assert_eq!(windows.len(), 1);
    let main = app.main();
    assert_eq!(app.shown(&main), Some(Shown::File(note.clone())));
    app.keys(&main, "cmd-[");
    assert_eq!(
        app.shown(&main),
        Some(Shown::File(note.clone())),
        "today was never shown, so back has nowhere to go"
    );

    app.keys(&main, "cmd-t");
    assert_eq!(app.shown(&main), Some(today()));
    app.keys(&main, "cmd-[");
    assert_eq!(app.shown(&main), Some(Shown::File(note)));
    app.quit();
}

#[gpui_kit::test]
fn the_sidebar_and_day_keys_move_through_the_pile(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let today_date = day_of(&now());
    let earlier = today_date.yesterday().unwrap().yesterday().unwrap();
    let page = format!(
        "---\nid: 01J9ZK3Q6V8M2T4N7R1B5C0D9E\ncreated: {earlier}T09:00:00+05:30\nupdated: {earlier}T09:00:00+05:30\n---\n\nEarlier day.\n"
    );
    disk.write(&disk.pile.day_page(earlier), &page);
    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    app.type_text(&main, "Today.");
    app.wait(1_000);

    // ⌥⌘[ skips days without a page.
    app.keys(&main, "alt-cmd-[");
    assert_eq!(app.shown(&main), Some(Shown::Day(earlier)));
    assert_eq!(app.body(&main), "Earlier day.\n");
    app.type_text(&main, " More.");
    app.wait(1_000);
    let saved = Page::parse(&disk.read(&disk.pile.day_page(earlier)));
    assert_eq!(saved.body(), "Earlier day.\n More.");
    assert_eq!(
        saved.field("updated"),
        Some(format!("{earlier}T09:00:00+05:30").as_str()),
        "saving leaves the frontmatter alone"
    );
    app.keys(&main, "alt-cmd-]");
    assert_eq!(app.shown(&main), Some(today()));

    // ⌘⇧L: the sidebar with focus in it; days are listed newest first; enter opens one as a day.
    app.keys(&main, "cmd-shift-l");
    let sidebar = app
        .cx
        .update(|cx| main.pad.read(cx).sidebar().cloned())
        .expect("sidebar shown");
    let rows = app.cx.update(|cx| sidebar.read(cx).rows());
    assert_eq!(
        rows[..3],
        ["agent/", "days/", format!("  {today_date}.md").as_str()]
    );
    app.keys(&main, "down down down enter");
    assert_eq!(app.shown(&main), Some(Shown::Day(earlier)));
    // Esc from the sidebar goes back to the page; ⌘⇧L hides it.
    app.keys(&main, "cmd-shift-l");
    assert!(app.cx.update(|cx| main.pad.read(cx).sidebar().is_none()));
    app.quit();
}

/// ⌘↩ in ⌘P opens the file in a window of its own on the same folder. A file is on screen in one
/// window at a time (so it has one writer): anything that would show it in another brings its
/// window forward instead.
#[gpui_kit::test]
fn cmd_enter_opens_a_new_window_and_a_file_is_shown_in_one(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let idea = disk.write(&disk.pile.root().join("notes/idea.md"), "An idea.\n");
    let mut app = launch(cx, &disk.pile);
    let main = app.main();

    app.pick(&main, "idea", "cmd-enter");
    let windows = app.windows();
    assert_eq!(windows.len(), 2);
    let second = windows
        .into_iter()
        .find(|w| w.window != main.window)
        .unwrap();
    assert_eq!(app.shown(&second), Some(Shown::File(idea.clone())));
    assert_eq!(app.root(&second), disk.pile.root(), "on the same folder");
    assert_eq!(app.shown(&main), Some(today()), "this window stays put");

    // ⌘↩ again, or ↩ to open it here: the window showing it comes forward.
    app.pick(&main, "idea", "cmd-enter");
    assert_eq!(app.windows().len(), 2);
    assert_eq!(app.active(), Some(second.window));
    app.pick(&main, "idea", "enter");
    assert_eq!(app.windows().len(), 2);
    assert_eq!(app.active(), Some(second.window));
    assert_eq!(
        app.shown(&main),
        Some(today()),
        "not loaded here a second time"
    );
    assert_eq!(app.notice(&main), None);
    // Its one window writes it.
    app.type_text(&second, "More. ");
    app.wait(1_000);
    assert_eq!(disk.read(&idea), "More. An idea.\n");

    // ⌘W lets go of it: it opens here now. Back and forward bring forward the window showing
    // their file too.
    app.keys(&second, "cmd-w");
    app.pick(&main, "idea", "enter");
    assert_eq!(app.shown(&main), Some(Shown::File(idea.clone())));
    assert_eq!(app.body(&main), "More. An idea.\n");
    assert_eq!(app.notice(&main), None);
    app.keys(&main, "cmd-[");
    assert_eq!(app.shown(&main), Some(today()));
    app.pick(&main, "idea", "cmd-enter");
    let second = app
        .windows()
        .into_iter()
        .find(|w| w.window != main.window)
        .unwrap();
    app.activate(&main);
    app.keys(&main, "cmd-]");
    assert_eq!(app.shown(&main), Some(today()));
    assert_eq!(app.active(), Some(second.window));
    // With that window closed, forward goes there here.
    app.keys(&second, "cmd-w");
    app.keys(&main, "cmd-]");
    assert_eq!(app.shown(&main), Some(Shown::File(idea.clone())));
    assert_eq!(app.body(&main), "More. An idea.\n");
    app.quit();
}

/// Two windows on the pile (Sahil, 2026-10-26): only the window in front shows a caret, thin or
/// Vim's block. The one behind keeps its caret's place and its selection, still drawn, and shows
/// the caret where it was when it comes back.
#[gpui_kit::test]
fn only_the_window_in_front_shows_its_caret(cx: &mut TestAppContext) {
    let disk = Disk::new();
    disk.write(
        &disk.pile.root().join("notes/idea.md"),
        "An idea worth keeping.\n",
    );
    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    app.pick(&main, "idea", "cmd-enter");
    let second = app
        .windows()
        .into_iter()
        .find(|w| w.window != main.window)
        .unwrap();
    app.activate(&main);
    app.type_text(&main, "Today.");
    let at = app.caret(&main);
    let painted = app.carets(&main);
    assert_eq!(painted.len(), 1, "the window in front shows its caret");

    app.activate(&second);
    assert_eq!(
        app.carets(&second).len(),
        1,
        "the window now in front shows its caret"
    );
    assert_eq!(app.carets(&main), vec![], "the window behind shows none");
    app.keys(&second, "shift-right shift-right shift-right");
    let selection = app.quads(&second, |s| s.palette.selection);
    assert!(!selection.is_empty());

    app.activate(&main);
    assert_eq!(app.caret(&main), at, "the caret kept its place");
    assert_eq!(app.carets(&main), painted, "and shows there again");
    assert_eq!(
        app.quads(&second, |s| s.palette.selection),
        selection,
        "the selection behind stays drawn"
    );

    // Vim's Normal mode block, the same.
    app.cx.dispatch_action(main.window, pile::ToggleVim);
    app.keys(&main, "escape");
    let block = app.carets(&main);
    assert_eq!(block.len(), 1, "the block in front");
    assert!(
        block[0].size.width > painted[0].size.width,
        "a block, not the bar: {block:?}"
    );
    app.activate(&second);
    assert_eq!(app.carets(&main), vec![], "no block behind");
    app.activate(&main);
    assert_eq!(app.carets(&main), block, "back where it was");
    app.quit();
}

#[gpui_kit::test]
fn files_that_are_not_text_or_not_pile_pages(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let image = disk.outside.join("logo.png");
    std::fs::write(&image, [0x89, b'P', b'N', b'G', 0xff, 0xfe, 0x00]).unwrap();
    let dendron = "---\nid: k3x9wq2bz7c1v0n8m4l5j6h\ntitle: Garden\nupdated: 1696000000000\ncreated: 1696000000000\n---\n\nTomatoes.\n";
    let note = disk.write(&disk.pile.root().join("vault/garden.md"), dendron);
    let mut app = launch(cx, &disk.pile);

    app.open(&image, None);
    let window = app
        .windows()
        .into_iter()
        .find(|w| app.cx.update(|cx| !w.pad.read(cx).is_main()))
        .unwrap();
    let card = app
        .cx
        .update(|cx| window.pad.read(cx).card().cloned())
        .expect("a card, not garbled text");
    assert_eq!((card.path, card.size), (image.clone(), 7));
    app.type_text(&window, "typing goes nowhere");
    assert_eq!(std::fs::read(&image).unwrap().len(), 7);
    // The window's keys still work without a document to type in.
    app.keys(&window, "cmd-w");
    assert_eq!(app.windows().len(), 1);

    // Someone else's frontmatter is part of the text and is never stamped.
    let main = app.main();
    app.open(&note, None);
    assert_eq!(app.body(&main), dendron);
    app.keys(&main, "cmd-down");
    app.type_text(&main, "Basil.\n");
    app.wait(1_000);
    assert_eq!(disk.read(&note), format!("{dendron}Basil.\n"));
    app.quit();
}

/// A log line as pile writes one: CRC-32C of the JSON, in hex, then the JSON.
fn log_line(json: &str) -> Vec<u8> {
    let mut crc = !0u32;
    for &byte in json.as_bytes() {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0x82F6_3B78
            } else {
                crc >> 1
            };
        }
    }
    format!("{:08x} {json}\n", !crc).into_bytes()
}

#[gpui_kit::test]
fn a_page_a_newer_pile_wrote_opens_read_only_and_its_history_stays_as_it_was(
    cx: &mut TestAppContext,
) {
    let disk = Disk::new();
    let note = disk.write(
        &disk.pile.root().join("notes/plan.md"),
        "# Plan\n\nShip it.\n",
    );
    // This device wrote it, then a newer pile on this device went on in a format of its own
    // (`pile_core::format`), with records this build has never seen.
    let (doc, _) = pile_core::Doc::open(note.clone(), &disk.pile, &now()).unwrap();
    doc.close(&now()).unwrap();
    let log = disk.pile.private().join("log");
    let doc_dir = std::fs::read_dir(&log)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let newer = doc_dir.join(disk.pile.writer()).join("2099-01-01.log");
    let mut bytes = log_line(r#"{"k":"snap","s":0,"t":"2099-01-01T00:00:00Z","f":2}"#);
    bytes.extend(log_line(r#"{"k":"mark","s":0,"what":"something new"}"#));
    std::fs::write(&newer, &bytes).unwrap();

    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    app.open(&note, None);
    assert_eq!(
        app.body(&main),
        "# Plan\n\nShip it.\n",
        "the file, as it is"
    );
    let notice = app.notice(&main).unwrap_or_default();
    assert!(notice.contains("newer version of pile"), "{notice:?}");
    assert!(app.cx.update(|cx| main.pad.read(cx).read_only()));
    app.type_text(&main, "typing goes nowhere");
    app.wait(1_000);
    assert_eq!(disk.read(&note), "# Plan\n\nShip it.\n");
    assert_eq!(
        std::fs::read(&newer).unwrap(),
        bytes,
        "nothing cut or added"
    );
    app.quit();
}

#[gpui_kit::test]
fn a_narrow_window_folds_the_sidebar(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    let layout = |app: &mut App| {
        app.cx
            .update_window(main.window, |_, window, cx| {
                main.pad.read(cx).layout(window.viewport_size().width, cx)
            })
            .unwrap()
    };
    let resize = |app: &mut App, w: f32| {
        app.cx.simulate_window_resize(
            main.window,
            gpui_kit::size(gpui_kit::px(w), gpui_kit::px(800.)),
        );
        app.wait(16);
    };

    app.keys(&main, "cmd-shift-l");
    assert!(layout(&mut app).sidebar);
    // Narrow: the sidebar folds away and the caret goes back to the page, where typing works.
    resize(&mut app, 520.);
    assert_eq!(layout(&mut app), pile::pad::Layout { sidebar: false });
    app.type_text(&main, "narrow");
    assert_eq!(app.body(&main), "narrow");
    // Wide again: it comes back as it was.
    resize(&mut app, 1100.);
    assert!(layout(&mut app).sidebar);
    app.quit();
}

/// The writing column never runs under the sidebar or off the window, and a wider window never
/// gets a narrower one.
#[gpui_kit::test]
fn the_column_fits_the_page_at_every_width(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    let main = app.main();
    let px = gpui_kit::px;
    let measure = |app: &mut App, w: f32| {
        app.cx
            .simulate_window_resize(main.window, gpui_kit::size(px(w), px(800.)));
        app.wait(16);
        app.cx
            .update_window(main.window, |_, window, cx| {
                let pad = main.pad.read(cx);
                let width = window.viewport_size().width;
                (pad.layout(width, cx), pad.column(width, cx))
            })
            .unwrap()
    };
    let style = app.cx.update(|cx| pile::style::Style::get(cx).space);
    let widths = [480., 700., 900., 1060., 1300., 1400., 1700., 1800., 2400.];
    for sidebar in [false, true] {
        if sidebar {
            app.keys(&main, "cmd-shift-l");
        }
        let mut last = px(0.);
        for w in widths {
            let (layout, column) = measure(&mut app, w);
            let mut page = px(w) - style.side * 2.;
            if layout.sidebar {
                page -= style.sidebar;
            }
            assert!(
                column.margin + column.editor <= page,
                "{w} pt, sidebar {sidebar}: {column:?} in {page:?}"
            );
            if !sidebar {
                assert!(column.text >= last, "{w} pt narrowed the column");
                last = column.text;
            }
        }
        if sidebar {
            app.keys(&main, "cmd-shift-l");
        }
    }
    app.quit();
}
