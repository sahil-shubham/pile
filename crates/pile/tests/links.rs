//! Links between notes, as a person types them: the list under `[[`, what moving the caret does
//! to it, making a note and linking it, and following links. Through a real (headless) window and
//! the real key bindings, on a pile in a temporary folder.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, AppContext as _, ClipboardItem, Entity, Modifiers, TestAppContext,
    VisualTestContext, point, px,
};
use pile::markdown::{Role, marks};
use pile::pad::{MenuShown, Pad, Shown};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_vim::Mode;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    pile: PileDir,
}

/// A pile with two notes and an older day page, opened as the app opens it (on today).
fn launch<'a>(cx: &'a mut TestAppContext, dir: &Path) -> App<'a> {
    let pile = PileDir::new(dir.join("Pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    for (rel, text) in [
        ("notes/Bio-Hackathon.md", "# Bio-Hackathon\n"),
        ("notes/Reading.md", "Books.\n"),
        ("days/2024-10-01.md", "An old day.\n"),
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
    let pile = cx.update(|cx| pile::windows::pile(cx));
    App {
        cx,
        window: main.window,
        pad: main.pad,
        pile,
    }
}

impl App<'_> {
    /// Types `text` key by key (the editor pairs brackets as it would for a person); a newline
    /// is the Enter key.
    fn input(&mut self, text: &str) {
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.cx.simulate_keystrokes(self.window, "enter");
            }
            if !line.is_empty() {
                self.cx.simulate_input(self.window, line);
            }
        }
        self.settle();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.settle();
    }

    /// Lets background work (listing the folder, saving) land.
    fn settle(&mut self) {
        self.cx.executor().advance_clock(Duration::from_millis(50));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn caret(&mut self) -> usize {
        self.cx.update(|cx| self.pad.read(cx).caret(cx))
    }

    fn menu(&mut self) -> Option<MenuShown> {
        self.cx.update(|cx| self.pad.read(cx).link_menu())
    }

    fn labels(&mut self) -> Vec<String> {
        self.menu()
            .map(|m| m.rows.into_iter().map(|(label, _)| label).collect())
            .unwrap_or_default()
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn vim(&mut self) {
        self.cx.dispatch_action(self.window, pile::ToggleVim);
        self.settle();
    }

    fn mode(&mut self) -> Option<Mode> {
        self.cx.update(|cx| self.pad.read(cx).vim_mode())
    }

    fn today(&self) -> String {
        day_of(&now()).to_string()
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.pile.root().join(rel)
    }

    /// ⌘-clicks the character at byte `offset` of the page.
    fn command_click(&mut self, offset: usize) {
        self.click(offset, Modifiers::command());
    }

    /// Clicks the character at byte `offset` of the page with `modifiers` held.
    fn click(&mut self, offset: usize, modifiers: Modifiers) {
        let pad = self.pad.clone();
        let at = self
            .cx
            .update(|cx| pad.read(cx).bounds_at(offset, cx))
            .expect("laid out");
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.simulate_click(
            point(at.left() + px(2.), at.top() + at.size.height / 2.),
            modifiers,
        );
        self.settle();
    }

    /// Every window, and what each shows.
    fn windows(&mut self) -> Vec<(AnyWindowHandle, Option<Shown>)> {
        self.cx.update(|cx| {
            pile::windows::pads(cx)
                .into_iter()
                .map(|w| (w.window, w.pad.read(cx).shown().cloned()))
                .collect()
        })
    }

    fn active(&mut self) -> Option<AnyWindowHandle> {
        self.cx.update(|cx| cx.active_window())
    }

    fn activate_main(&mut self) {
        self.cx
            .update_window(self.window, |_, window, _| window.activate_window())
            .unwrap();
        self.settle();
    }

    /// Puts the caret at byte `offset` of the page.
    fn caret_to(&mut self, offset: usize) {
        let pad = self.pad.clone();
        self.cx
            .update(|cx| pad.update(cx, |pad, cx| pad.set_selection(offset..offset, cx)));
        self.settle();
    }
}

#[gpui_kit::test]
fn the_list_shows_notes_as_you_type_and_enter_links_one(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("Plan: ");
    assert_eq!(app.menu(), None);

    app.input("[[");
    assert_eq!(app.body(), "Plan: [[]]", "the editor pairs the brackets");
    let MenuShown {
        query,
        rows,
        selected,
    } = app.menu().expect("open on [[");
    assert_eq!((query.as_str(), selected), ("", 0));
    assert!(
        rows.iter()
            .any(|(l, f)| l == "Bio-Hackathon" && f == "notes/Bio-Hackathon.md"),
        "{rows:?}"
    );
    assert!(
        rows.iter().any(|(l, _)| l == "2024-10-01"),
        "days too: {rows:?}"
    );

    app.input("bio");
    assert_eq!(app.labels(), ["Bio-Hackathon", "New note bio"]);
    app.input("-h");
    assert_eq!(app.labels(), ["Bio-Hackathon", "New note bio-h"]);

    app.keys("enter");
    assert_eq!(app.menu(), None);
    let body = app.body();
    assert_eq!(body, "Plan: [Bio-Hackathon](../notes/Bio-Hackathon.md)");
    assert_eq!(app.caret(), body.len(), "the caret after the link");
    assert!(!app.path("notes/bio-h.md").exists(), "nothing made");

    // Typing on after it doesn't bring the list back.
    app.input(" and more");
    assert_eq!(app.menu(), None);
}

#[gpui_kit::test]
fn a_name_no_note_has_makes_the_note_and_links_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let today = app.today();

    app.input("Work: [[.work");
    assert_eq!(
        app.menu().unwrap().rows,
        [(
            format!("New note {today}.work"),
            format!("days/{today}.work.md")
        )]
    );
    app.keys("enter");
    assert_eq!(app.body(), format!("Work: [work]({today}.work.md)"));
    let made = app.path(&format!("days/{today}.work.md"));
    let text = std::fs::read_to_string(&made).expect("the note is made");
    assert!(
        text.starts_with("---\nid: ") && text.contains("\ncreated: "),
        "{text}"
    );
    assert!(text.ends_with("---\n\n"), "empty: {text:?}");

    // Next time the name is there: it's linked, not made again.
    app.input("\n[[.wo");
    assert_eq!(
        app.labels(),
        ["work".to_owned(), format!("New note {today}.wo")]
    );
    app.keys("tab");
    assert_eq!(
        app.body(),
        format!("Work: [work]({today}.work.md)\n[work]({today}.work.md)")
    );

    // A lasting note goes in notes/, with spaces kept and the path in <…>.
    app.input("\n[[Field Trip");
    assert_eq!(app.labels(), ["New note Field Trip"]);
    app.keys("enter");
    assert!(
        app.body()
            .ends_with("[Field Trip](<../notes/Field Trip.md>)")
    );
    assert!(app.path("notes/Field Trip.md").is_file());

    // A name that can't be a file says why and can't be chosen.
    app.input("\n[[a/b");
    assert_eq!(app.labels(), ["A name can't have / \\ or :"]);
    app.keys("enter");
    assert!(app.body().ends_with("[[a/b]]"), "nothing happens");
    assert!(app.menu().is_some());
}

#[gpui_kit::test]
fn moving_the_caret_narrows_the_name_and_leaving_closes_the_list(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("a [[Rea");
    assert_eq!(app.body(), "a [[Rea]]");
    assert_eq!(app.menu().unwrap().query, "Rea");

    // Left inside the name: it's what's before the caret.
    app.keys("left");
    assert_eq!(app.menu().unwrap().query, "Re");
    app.keys("left left");
    assert_eq!(app.menu().unwrap().query, "", "right after [[");
    // Into the brackets: closed.
    app.keys("left");
    assert_eq!(app.menu(), None);
    // Moving back doesn't open it: only typing does.
    app.keys("right");
    assert_eq!(app.menu(), None);
    app.input("x");
    assert_eq!(app.menu().unwrap().query, "x");
    app.keys("right right right");
    assert_eq!(app.menu().unwrap().query, "xRea", "moving right inside it");
    // Past the `]]`: closed; back before it: still closed.
    app.keys("cmd-right");
    assert_eq!(app.menu(), None, "past the link");
    app.keys("left left");
    assert_eq!(app.menu(), None);

    // A selection closes it.
    app.input("d");
    assert_eq!(app.menu().unwrap().query, "xRead");
    app.keys("shift-left");
    assert_eq!(app.menu(), None, "a selection");
    app.keys("right");
    assert_eq!(app.menu(), None);

    // Esc closes it, and it stays closed while the caret is in that [[.
    app.input("e");
    assert!(app.menu().is_some());
    app.keys("escape");
    assert_eq!(app.menu(), None);
    app.input("r");
    assert_eq!(app.menu(), None, "typing on after Esc: [[ as text");
    assert_eq!(app.body(), "a [[xReader]]");
    // Leave it and come back: typing opens it again. (On the page the link's closing `]]` is
    // hidden while the caret is outside it: the line's end is after the name's last letter.)
    app.keys("cmd-left cmd-right");
    app.input("s");
    assert_eq!(app.menu().unwrap().query, "xReaders");

    // Another line: closed.
    app.keys("escape cmd-right");
    app.input("\nnext line");
    assert_eq!(app.menu(), None);
    assert_eq!(app.body(), "a [[xReaders]]\nnext line");
}

#[gpui_kit::test]
fn arrows_move_wrap_and_choose(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("[[r");
    let rows = app.labels();
    assert!(rows.len() >= 2, "{rows:?}");
    let last = rows.len() - 1;
    assert_eq!(app.menu().unwrap().selected, 0);
    app.keys("down");
    assert_eq!(app.menu().unwrap().selected, 1);
    app.keys("up up");
    assert_eq!(app.menu().unwrap().selected, last, "wraps to the bottom");
    app.keys("ctrl-n");
    assert_eq!(app.menu().unwrap().selected, 0, "and back to the top");
    app.keys("ctrl-j ctrl-k ctrl-p");
    assert_eq!(app.menu().unwrap().selected, last);
    assert_eq!(
        app.body(),
        "[[r]]",
        "moving in the list doesn't move the caret or type"
    );

    // Choosing the first one (Reading matches r best).
    app.keys("ctrl-n enter");
    assert_eq!(app.body(), "[Reading](../notes/Reading.md)");
}

#[gpui_kit::test]
fn links_already_written_code_and_embeds(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    // A wiki link typed out in full: the list closes at `]`, and the text stays as typed.
    app.input("see [[Old note]] here");
    assert_eq!(app.menu(), None);
    assert_eq!(app.body(), "see [[Old note]] here");
    // Moving into it: no list. Typing in it: the list, for the whole link.
    app.keys("cmd-left right right right right right right right right right");
    assert_eq!(app.menu(), None);
    app.input("X");
    assert_eq!(app.menu().unwrap().query, "OldX");
    app.keys("escape");

    app.keys("cmd-right");
    app.input("\n![[shot");
    assert_eq!(app.menu(), None, "an image embed");
}

#[gpui_kit::test]
fn no_list_in_code(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let code = app.path("notes/Code.md");
    std::fs::write(&code, "```\nlet x = 1;\n").unwrap();
    app.cx.update(|cx| pile::windows::open(&code, Some(2), cx));
    app.settle();
    assert_eq!(app.shown(), Some(Shown::File(code)));
    app.keys("cmd-right");
    app.input(" [[x");
    assert_eq!(app.menu(), None, "inside a fenced code block");
}

#[gpui_kit::test]
fn choosing_replaces_the_whole_link_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("x [[Read");
    app.keys("enter");
    assert_eq!(app.body(), "x [Reading](../notes/Reading.md)");
    app.keys("cmd-z");
    assert_eq!(app.body(), "x [[Read]]");

    // Typing inside an old wiki link and choosing replaces all of it, brackets and all.
    app.keys("escape cmd-right");
    app.input("\nand [[Bio Hack]] too");
    // To just after "[[Bio ": ten characters in.
    app.keys("cmd-left right right right right right right right right right right");
    app.input("x");
    assert_eq!(app.menu().unwrap().query, "Bio x");
    app.keys("backspace backspace");
    assert_eq!(app.menu().unwrap().query, "Bio");
    app.keys("enter");
    assert_eq!(
        app.body(),
        "x [[Read]]\nand [Bio-Hackathon](../notes/Bio-Hackathon.md) too"
    );
}

#[gpui_kit::test]
fn in_vim_the_list_is_for_insert_mode_and_gd_follows(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.vim();
    app.keys("i");
    app.input("one [[Bio");
    assert!(app.menu().is_some());
    // Esc closes it and, as always, leaves Insert mode.
    app.keys("escape");
    assert_eq!(app.menu(), None);
    assert_eq!(app.mode(), Some(Mode::Normal));
    // Normal mode moves never open it.
    app.keys("0 l l l l l l l");
    assert_eq!(app.menu(), None);

    // Back into Insert inside the name, finish it, choose.
    app.keys("f ] i");
    app.input("-H");
    assert_eq!(app.labels()[0], "Bio-Hackathon");
    app.keys("enter");
    assert_eq!(app.body(), "one [Bio-Hackathon](../notes/Bio-Hackathon.md)");
    assert_eq!(app.mode(), Some(Mode::Insert));

    // gd on the link opens the note.
    app.keys("escape 0 w w g d");
    assert_eq!(
        app.shown(),
        Some(Shown::File(app.path("notes/Bio-Hackathon.md")))
    );
    app.keys("cmd-[");
    assert!(matches!(app.shown(), Some(Shown::Day(_))));
}

/// ⌥↩ (Obsidian's key; Edit → Open Link) follows the link at the caret without Vim, and ⌥⇧↩ opens
/// it in a new window. Off a link ⌥↩ is still the Mac's plain line break.
#[gpui_kit::test]
fn option_return_follows_the_link_at_the_caret(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("a [Reading](../notes/Reading.md) b");
    let body = app.body();
    assert_eq!(body, "a [Reading](../notes/Reading.md) b");

    app.caret_to(body.len());
    app.keys("alt-enter");
    assert_eq!(app.body(), format!("{body}\n"), "off a link, a line break");
    assert!(matches!(app.shown(), Some(Shown::Day(_))));

    app.caret_to(body.find("Reading]").unwrap() + 2);
    app.keys("alt-enter");
    assert_eq!(app.shown(), Some(Shown::File(app.path("notes/Reading.md"))));
    assert_eq!(app.windows().len(), 1);

    app.keys("cmd-[");
    assert!(matches!(app.shown(), Some(Shown::Day(_))));
    app.caret_to(body.find("Reading]").unwrap() + 2);
    app.keys("alt-shift-enter");
    let windows = app.windows();
    assert_eq!(windows.len(), 2);
    assert!(windows.iter().any(|(w, shown)| {
        *w != app.window && *shown == Some(Shown::File(app.path("notes/Reading.md")))
    }));
}

#[gpui_kit::test]
fn command_click_follows_markdown_wiki_and_day_links(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("a [Reading](../notes/Reading.md) b [[Oct 01, 2024]] c [[Nowhere]]");
    app.keys("escape");
    let body = app.body();
    assert_eq!(
        body,
        "a [Reading](../notes/Reading.md) b [[Oct 01, 2024]] c [[Nowhere]]"
    );

    app.command_click(body.find("Reading]").unwrap() + 2);
    assert_eq!(app.shown(), Some(Shown::File(app.path("notes/Reading.md"))));
    app.keys("cmd-[");
    app.command_click(body.find("Oct").unwrap() + 1);
    assert_eq!(
        app.shown(),
        Some(Shown::Day("2024-10-01".parse().unwrap())),
        "Obsidian's day link: that day's page"
    );
    app.keys("cmd-[");
    app.command_click(body.find("Nowhere").unwrap() + 1);
    assert!(matches!(app.shown(), Some(Shown::Day(_))), "nowhere to go");
    assert_eq!(app.notice().as_deref(), Some("No note at Nowhere"));
}

#[gpui_kit::test]
fn a_pasted_bare_address_is_a_link_that_opens_in_the_browser(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    let url = "https://github.com/example/repo/pull/6811";
    app.input("- [ ] review PR -- ");
    app.cx
        .write_to_clipboard(ClipboardItem::new_string(url.into()));
    // ⌘V with nothing selected writes a Markdown link (D16, 2026-10-24).
    app.keys("cmd-v");
    assert_eq!(app.body(), format!("- [ ] review PR -- [{url}]({url})"));
    // ⇧⌘V pastes it as written: a bare address, which reads as a link.
    app.keys("cmd-z cmd-shift-v");
    app.input(". Then `see https://code.x`");
    app.keys("escape");
    let body = app.body();
    assert_eq!(
        body,
        format!("- [ ] review PR -- {url}. Then `see https://code.x`")
    );
    let roles = marks(&body);
    let start = body.find(url).unwrap();
    assert!(
        (start..start + url.len()).all(|i| roles[i].has(Role::Link)),
        "styled as a link"
    );
    assert!(
        !roles[start + url.len()].has(Role::Link),
        "not its full stop"
    );

    app.command_click(body.find("code.x").unwrap());
    assert_eq!(app.cx.opened_url(), None, "code isn't followed");
    app.command_click(body.find("pull").unwrap());
    assert_eq!(app.cx.opened_url().as_deref(), Some(url));
    assert!(matches!(app.shown(), Some(Shown::Day(_))), "the page stays");
}

#[gpui_kit::test]
fn command_shift_click_and_gd_capital_open_the_link_in_a_new_window(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = launch(cx, dir.path());
    app.input("a [Reading](../notes/Reading.md) b [[Bio-Hackathon]] c [[Nowhere]]");
    app.keys("escape");
    let body = app.body();
    let today = app.shown();
    let reading = app.path("notes/Reading.md");

    // ⌘⇧-click: the note in a window of its own; this window stays on today.
    app.click(
        body.find("Reading]").unwrap() + 2,
        Modifiers::command_shift(),
    );
    let windows = app.windows();
    assert_eq!(windows.len(), 2);
    let (second, shown) = windows.into_iter().find(|(w, _)| *w != app.window).unwrap();
    assert_eq!(shown, Some(Shown::File(reading.clone())));
    assert_eq!(app.shown(), today);

    // Again, or ⌘-click to open it here: the window showing it comes forward, and the note is
    // shown (and written) in that one window only.
    app.activate_main();
    app.click(
        body.find("Reading]").unwrap() + 2,
        Modifiers::command_shift(),
    );
    assert_eq!(app.windows().len(), 2);
    assert_eq!(app.active(), Some(second));
    app.activate_main();
    app.command_click(body.find("Reading]").unwrap() + 2);
    assert_eq!(app.windows().len(), 2);
    assert_eq!(app.active(), Some(second));
    assert_eq!(app.shown(), today, "not loaded here a second time");
    assert_eq!(app.notice(), None);

    // A link to nowhere: the notice gd gives, and no window.
    app.click(
        body.find("Nowhere").unwrap() + 1,
        Modifiers::command_shift(),
    );
    assert_eq!(app.notice().as_deref(), Some("No note at Nowhere"));
    assert_eq!(app.windows().len(), 2);

    // gD in Vim does the same for a wiki link.
    app.vim();
    app.caret_to(body.find("Bio-").unwrap() + 1);
    app.keys("g shift-d");
    let windows = app.windows();
    assert_eq!(windows.len(), 3);
    assert!(windows.iter().any(|(w, shown)| {
        *w != app.window && *shown == Some(Shown::File(app.path("notes/Bio-Hackathon.md")))
    }));
    assert_eq!(app.shown(), today);
}
