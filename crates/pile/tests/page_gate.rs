//! What the page must keep doing when it moves to pile-editor (docs/PLAN-editor.md, E5): a file
//! over 10 MB opens whole, read-only and unstyled, and the page follows the system into dark mode
//! and back without losing your place. Written against `Pad`'s accessors only, so the same flows
//! run on either editor. (VoiceOver can't be a flow here: GPUI's test window never activates
//! accessibility, so no tree is built; `e5/parity.md` §1.12 records today's baseline.)

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use pile::pad::{Pad, Shown};
use pile::style::{Appearance, Style};
use pile_core::PileDir;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(
        dir.canonicalize().unwrap().join("Pile"),
        "01J9ZK3Q6V8M2T4N7R1B5C0D9E",
    );
    pile.ensure().unwrap();
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    fn wait(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(500));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn input(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait();
    }

    /// Shows `path` in the page, as ⌘P does.
    fn open(&mut self, path: &Path) {
        let pad = self.pad.clone();
        let shown = Shown::File(path.to_path_buf());
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx))
            })
            .unwrap();
        self.wait();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn selection(&mut self) -> std::ops::Range<usize> {
        self.cx.update(|cx| self.pad.read(cx).selection(cx))
    }

    /// The system's appearance changing, as the window reports it (`style::follow_window`).
    fn appearance(&mut self, appearance: Appearance) {
        self.cx.update(|cx| pile::style::set(appearance, cx));
        self.wait();
    }

    /// The paper and ink the page is drawn with, and those of the style for `appearance`.
    fn colours(&mut self) -> ((gpui_kit::Hsla, gpui_kit::Hsla), Appearance) {
        self.cx
            .update(|cx| (self.pad.read(cx).page_colours(), Style::get(cx).appearance))
    }

    fn style_colours(&mut self) -> (gpui_kit::Hsla, gpui_kit::Hsla) {
        self.cx.update(|cx| {
            let p = Style::get(cx).palette;
            (p.paper, p.ink)
        })
    }

    fn file(&self, name: &str) -> PathBuf {
        self.pile.root().join(name)
    }
}

/// Over 10 MB a file opens whole but read-only and without styling, says so, and typing changes
/// neither the page nor the file. A Markdown file under the limit is styled and takes typing.
#[gpui_kit::test]
fn a_file_over_10_mb_opens_read_only_and_unstyled(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());

    let small = app.file("small.md");
    std::fs::write(&small, "# Small\n\n**bold**\n").unwrap();
    app.open(&small);
    assert_eq!(app.body(), "# Small\n\n**bold**\n");
    let (read_only, styled) = app
        .cx
        .update(|cx| (app.pad.read(cx).read_only(), app.pad.read(cx).styled(cx)));
    assert!(
        !read_only && styled,
        "a small Markdown file is styled and editable"
    );

    let big = app.file("big.md");
    let line = "# A heading, **bold**, a [link](https://example.com) and `code`\n";
    let text = line.repeat(10 * 1024 * 1024 / line.len() + 1);
    assert!(text.len() > 10 * 1024 * 1024);
    std::fs::write(&big, &text).unwrap();
    app.open(&big);
    let body = app.body();
    assert_eq!(body.len(), text.len(), "the whole file");
    assert!(body == text);
    let (read_only, styled, notice) = app.cx.update(|cx| {
        let pad = app.pad.read(cx);
        (
            pad.read_only(),
            pad.styled(cx),
            pad.notice().map(str::to_owned),
        )
    });
    assert!(read_only, "read-only");
    assert!(!styled, "without styling");
    let notice = notice.expect("a notice");
    assert!(
        notice.contains("read-only, without styling"),
        "says so: {notice}"
    );

    app.input("typed");
    assert!(app.body() == text, "typing changes nothing");
    assert!(
        std::fs::read_to_string(&big).unwrap() == text,
        "nor the file"
    );
}

/// The system going dark takes the page with it at once, and back; your writing, caret and
/// selection stay as they were.
#[gpui_kit::test]
fn the_page_follows_the_system_into_dark_mode_and_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.appearance(Appearance::Light);
    app.input("Night falls on the **page**.");
    let pad = app.pad.clone();
    app.cx
        .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(6..11, cx)));
    app.wait();
    let (light, appearance) = app.colours();
    assert_eq!(appearance, Appearance::Light);
    assert_eq!(light, app.style_colours());

    app.appearance(Appearance::Dark);
    let (dark, appearance) = app.colours();
    assert_eq!(appearance, Appearance::Dark);
    assert_eq!(
        dark,
        app.style_colours(),
        "the page is drawn in the dark palette"
    );
    assert_ne!(dark, light);
    assert!(dark.0.l < dark.1.l, "light ink on dark paper: {dark:?}");
    assert_eq!(app.body(), "Night falls on the **page**.");
    assert_eq!(app.selection(), 6..11, "the selection stays");

    // Typing in the dark goes where the selection was.
    app.input("rises");
    assert_eq!(app.body(), "Night rises on the **page**.");

    app.appearance(Appearance::Light);
    assert_eq!(app.colours(), (light, Appearance::Light), "and back");
    assert_eq!(app.body(), "Night rises on the **page**.");
}

/// Typora row 68: a paste into a table cell, then a switch to another page at once (no pause for
/// autosave): the pasted bytes are on disk, and there when the page is opened again.
#[gpui_kit::test]
fn a_paste_into_a_table_cell_survives_switching_pages_at_once(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let table = app.file("table.md");
    let other = app.file("other.md");
    let text = "| a | b |\n|---|---|\n| one | two |\n";
    std::fs::write(&table, text).unwrap();
    std::fs::write(&other, "Another page.\n").unwrap();
    app.open(&table);
    assert_eq!(app.body(), text);

    let at = text.find("one").unwrap() + 3;
    let pad = app.pad.clone();
    app.cx
        .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(at..at, cx)));
    app.cx.update(|cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
            " and pasted words".into(),
        ))
    });
    app.cx.simulate_keystrokes(app.window, "cmd-v");
    let pasted = "| a | b |\n|---|---|\n| one and pasted words | two |\n";
    assert_eq!(app.body(), pasted);

    // Straight to another page, before any autosave timer fires.
    let shown = Shown::File(other.clone());
    app.cx
        .update_window(app.window, |_, window, cx| {
            pad.update(cx, |pad, cx| pad.show(shown, window, cx))
        })
        .unwrap();
    app.wait();
    assert_eq!(app.body(), "Another page.\n");
    assert_eq!(
        std::fs::read_to_string(&table).unwrap(),
        pasted,
        "the bytes are saved"
    );

    app.open(&table);
    assert_eq!(app.body(), pasted, "and there on reopening");
}

/// Typora row 121: a file that starts with a byte-order mark, and one with CRLF line ends, come
/// back from open → edit → save with every byte outside the edit as it was: no second BOM, no
/// line ends rewritten.
#[gpui_kit::test]
fn bom_and_crlf_files_round_trip_byte_for_byte_outside_the_edit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    for (name, text) in [
        ("bom.md", "\u{feff}# With a mark\n\nfirst line\nsecond line\n"),
        ("crlf.md", "# Windows\r\n\r\nfirst line\r\nsecond line\r\n"),
        ("both.md", "\u{feff}# Both\r\n\r\nfirst line\r\nsecond line\r\n"),
    ] {
        let path = app.file(name);
        std::fs::write(&path, text).unwrap();
        app.open(&path);
        let body = app.body();
        let at = body.find("first line").unwrap() + "first".len();
        let pad = app.pad.clone();
        app.cx
            .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(at..at, cx)));
        app.input(" typed");
        app.wait();
        let at = text.find("first line").unwrap() + "first".len();
        let want = format!("{} typed{}", &text[..at], &text[at..]);
        let saved = String::from_utf8(std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved, want, "{name}: only the edit changed");
    }
}

/// Typora row 127, decided for pile as one page, one window: opening a page another window
/// already shows brings that window forward; no second window or editor opens on it, so there's
/// never a second copy of the page to fall out of step.
#[gpui_kit::test]
fn a_page_already_open_brings_its_window_forward(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let note = app.file("note.md");
    std::fs::write(&note, "One page.\n").unwrap();
    app.open(&note);
    let before = app.cx.update(|cx| pile::windows::pads(cx).len());

    let root = app.pile.root().to_path_buf();
    let again = note.clone();
    app.cx
        .update(|cx| pile::windows::open_in_new_window(root, again, None, cx));
    app.wait();
    app.cx.update(|cx| pile::windows::open(&note, None, cx));
    app.wait();

    let (count, showing) = app.cx.update(|cx| {
        let pads = pile::windows::pads(cx);
        let showing: Vec<_> = pads
            .iter()
            .filter(|w| w.pad.read(cx).path().as_deref() == Some(note.as_path()))
            .map(|w| w.window)
            .collect();
        (pads.len(), showing)
    });
    assert_eq!(count, before, "no second window");
    assert_eq!(showing, vec![app.window], "one window on the page: its own");
    assert_eq!(app.body(), "One page.\n");
}
