//! Note previews: the caret on a link to a note shows the note in a card under the line, and
//! off it hides it. Through a real (headless) window, on a pile in a temporary folder.

use std::path::Path;
use std::time::Duration;

use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, Pixels, TestAppContext};
use pile::pad::{Pad, PeekShown};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_vim::Mode;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

const PAGE: &str = "Plans: see [[Trip]] and [[Reading|books]] today.\n\
Then [[Trip#Packing]], [[Nobody Yet]], [[.work]].\n\
Web: [site](https://example.com) and [a file](notes/plan.pdf), [md](notes/Reading.md).\n\
The last line.\n";

/// A pile whose day page is `PAGE`, with the notes it links to, opened on that day.
fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let today = day_of(&now()).to_string();
    let trip = format!(
        "# Trip to Lisbon\n\nFly out Friday.\n\n{}## Packing\n\n- passport\n- charger\n",
        "Filler line.\n\n".repeat(30)
    );
    for (rel, text) in [
        ("notes/Trip.md".to_owned(), trip.as_str()),
        ("notes/Reading.md".to_owned(), "Books to read.\n"),
        ("notes/plan.pdf".to_owned(), "%PDF"),
        (format!("days/{today}.work.md"), "Standup at ten.\n"),
        (format!("days/{today}.md"), PAGE),
    ] {
        let path = pile.root().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    let mut app = App {
        cx,
        window: main.window,
        pad: main.pad,
    };
    app.settle();
    app
}

impl App<'_> {
    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
    }

    fn caret_to(&mut self, offset: usize) {
        let pad = self.pad.clone();
        self.cx
            .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(offset..offset, cx)));
        self.settle();
    }

    /// The caret onto the first `needle` of the page, `into` bytes in.
    fn caret_at(&mut self, needle: &str, into: usize) {
        let at = PAGE.find(needle).expect(needle) + into;
        self.caret_to(at);
    }

    fn peek(&mut self) -> Option<PeekShown> {
        // A frame, so the card is drawn where it shows.
        self.cx
            .update_window(self.window, |_, window, _| window.refresh())
            .ok();
        self.settle();
        self.cx.update(|cx| self.pad.read(cx).note_peek(cx))
    }

    /// Each line's top, from the view's top.
    fn line_tops(&mut self) -> Vec<Pixels> {
        let starts: Vec<usize> = std::iter::once(0)
            .chain(PAGE.match_indices('\n').map(|(i, _)| i + 1))
            .filter(|&i| i < PAGE.len())
            .collect();
        self.cx.update(|cx| {
            let pad = self.pad.read(cx);
            let view = pad.view_bounds(cx).top();
            starts
                .iter()
                .map(|&i| pad.bounds_at(i, cx).expect("laid out").top() - view)
                .collect()
        })
    }
}

#[gpui_kit::test]
fn the_caret_on_a_link_shows_its_note_and_off_it_hides_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.caret_at("The last", 0);
    assert_eq!(app.peek(), None, "no link under the caret: nothing");
    let tops = app.line_tops();

    app.caret_at("[[Trip]]", 3);
    let peek = app.peek().expect("the caret on [[Trip]] shows Trip");
    assert_eq!(peek.title, "Trip to Lisbon");
    assert_eq!(peek.path, "notes/Trip.md");
    assert!(
        peek.text.starts_with("# Trip to Lisbon\n\nFly out Friday."),
        "{}",
        peek.text
    );
    let card = peek.bounds.expect("drawn");
    let line = app.cx.update(|cx| {
        let pad = app.pad.read(cx);
        pad.bounds_at(PAGE.find("[[Trip]]").unwrap(), cx).unwrap()
    });
    assert!(
        card.top() >= line.bottom(),
        "under the caret's line: {card:?} {line:?}"
    );
    assert_eq!(app.line_tops(), tops, "the page's rows don't move");

    // The other link on the same line: its note instead.
    app.caret_at("[[Reading|books]]", 12);
    let peek = app.peek().expect("the second link on the line");
    assert_eq!(
        (peek.title.as_str(), peek.text.as_str()),
        ("Reading", "Books to read.\n")
    );

    // Off the link, on the same line: gone.
    app.caret_at(" today.", 2);
    assert_eq!(app.peek(), None);
    assert_eq!(app.line_tops(), tops);
}

#[gpui_kit::test]
fn a_link_to_a_heading_starts_there_and_a_missing_note_says_so_quietly(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.caret_at("[[Trip#Packing]]", 4);
    let peek = app.peek().expect("a heading link");
    assert_eq!(
        peek.title, "Trip to Lisbon",
        "the note's title, not the heading's"
    );
    assert!(
        peek.text.starts_with("## Packing\n\n- passport"),
        "{}",
        peek.text
    );

    app.caret_at("[[Nobody Yet]]", 4);
    let peek = app.peek().expect("a missing note's card");
    assert_eq!(
        peek.missing.as_deref(),
        Some("No note named Nobody Yet yet")
    );
    assert!(peek.bounds.is_some());

    // A stem of the day: the day's `.work`.
    app.caret_at("[[.work]]", 3);
    assert_eq!(
        app.peek().map(|p| p.text),
        Some("Standup at ten.\n".to_owned())
    );
}

#[gpui_kit::test]
fn markdown_links_to_notes_peek_and_web_and_other_files_dont(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.caret_at("[md]", 1);
    assert_eq!(app.peek().map(|p| p.title), Some("Reading".to_owned()));
    app.caret_at("[site]", 1);
    assert_eq!(app.peek(), None, "a web address");
    app.caret_at("[a file]", 1);
    assert_eq!(app.peek(), None, "a PDF isn't a note");
}

#[gpui_kit::test]
fn the_card_follows_the_note_as_it_changes_on_disk(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.caret_at("[[Reading|books]]", 3);
    assert_eq!(
        app.peek().map(|p| p.text),
        Some("Books to read.\n".to_owned())
    );
    let path = dir.path().join("Pile/notes/Reading.md");
    std::fs::write(&path, "Books to read.\nDune, again.\n").unwrap();
    // Another window's writer or sync wrote it: the card shows it within a second or so.
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(std::time::SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    app.cx.executor().advance_clock(Duration::from_millis(1100));
    app.settle();
    assert_eq!(
        app.peek().map(|p| p.text),
        Some("Books to read.\nDune, again.\n".to_owned())
    );
}

#[gpui_kit::test]
fn vims_normal_caret_on_a_link_shows_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.cx.dispatch_action(app.window, pile::ToggleVim);
    app.settle();
    assert_eq!(
        app.cx.update(|cx| app.pad.read(cx).vim_mode()),
        Some(Mode::Normal)
    );
    app.caret_at("The last", 0);
    assert_eq!(app.peek(), None);
    app.caret_at("[[Trip]]", 2);
    assert_eq!(
        app.peek().map(|p| p.title),
        Some("Trip to Lisbon".to_owned())
    );
}
