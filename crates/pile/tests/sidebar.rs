//! The sidebar, as a person uses it: walk the pile's folders with the arrow keys, open a file,
//! jump to a heading, Esc back to the page. Through the real bindings in a real window. And as
//! the page beside it is written: the outline and the files follow, and nothing else redraws it.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::{
    AnyWindowHandle, AppContext, Bounds, Entity, Focusable, Pixels, ScrollDelta, ScrollWheelEvent,
    TestAppContext, VisualTestContext, point, px,
};
use pile::pad::Pad;
use pile::sidebar::{Sidebar, SidebarEvent, View};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;

struct Bar<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    sidebar: Entity<Sidebar>,
    events: Rc<RefCell<Vec<SidebarEvent>>>,
}

/// A window showing just the sidebar over `pile`'s folder, with keyboard focus in it.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> Bar<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let (window, sidebar) = cx.update(|cx| {
        let options = pile::window_options(true, cx);
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Sidebar::new(pile.root().to_path_buf(), pile, window, cx))
        })
        .expect("open window")
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|cx| {
        cx.subscribe(&sidebar, move |_, e: &SidebarEvent, _| {
            sink.borrow_mut().push(e.clone())
        })
        .detach()
    });
    cx.update_window(window, |_, window, cx| {
        sidebar.read(cx).focus_handle(cx).focus(window, cx)
    })
    .unwrap();
    cx.run_until_parked();
    Bar {
        cx,
        window,
        sidebar,
        events,
    }
}

impl Bar<'_> {
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.cx.run_until_parked();
    }

    fn rows(&mut self) -> Vec<String> {
        self.cx.update(|cx| self.sidebar.read(cx).rows())
    }

    /// The highlighted row, as shown.
    fn selected(&mut self) -> String {
        self.cx.update(|cx| {
            let sidebar = self.sidebar.read(cx);
            sidebar.rows()[sidebar.selected()].clone()
        })
    }

    fn update(&mut self, f: impl FnOnce(&mut Sidebar, &mut gpui_kit::Context<Sidebar>)) {
        self.cx.update(|cx| self.sidebar.update(cx, f));
        self.cx.run_until_parked();
    }

    fn events(&self) -> Vec<SidebarEvent> {
        self.events.borrow().clone()
    }

    fn marks(&mut self) -> Vec<Option<&'static str>> {
        self.cx.update(|cx| self.sidebar.read(cx).row_marks())
    }

    /// Clicks the middle of what the last frame drew for `selector`.
    fn click(&mut self, selector: &'static str) {
        let mut visual = VisualTestContext::from_window(self.window, self.cx);
        visual.run_until_parked();
        let at = visual
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        visual.simulate_click(at, gpui_kit::Modifiers::none());
        self.cx.run_until_parked();
    }
}

/// A pile with three day pages, a notes folder with a nested file, a top-level page and hidden
/// files.
fn pile() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let write = |rel: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "text\n").unwrap();
    };
    for rel in [
        "days/2026-10-01.md",
        "days/2026-10-02.md",
        "days/2026-10-03.md",
        "notes/todo.md",
        "notes/ideas/plan.md",
        "notes/.draft.md",
        "readme.md",
        ".secret.md",
    ] {
        write(rel);
    }
    (dir, pile)
}

fn file(root: &Path, rel: &str) -> PathBuf {
    root.join(rel)
}

/// `docs/research/onboarding.md` §1.2 row 5: the first view of a new pile's files showed
/// `agent/`, which pile made and nothing explained. That folder says what it's for; a folder of
/// the same name elsewhere doesn't.
#[gpui_kit::test]
fn the_piles_agent_folder_says_what_its_for(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    std::fs::create_dir_all(pile.root().join("notes/agent")).unwrap();
    let mut bar = launch(cx, &pile);
    assert_eq!(bar.rows(), ["agent/", "days/", "notes/", "readme.md"]);
    let notes = |bar: &mut Bar| bar.cx.update(|cx| bar.sidebar.read(cx).row_notes());
    assert_eq!(notes(&mut bar), [Some(pile::sidebar::AGENT_NOTE), None, None, None]);
    bar.click("sidebar disclosure notes");
    let rows = bar.rows();
    let nested = rows.iter().position(|r| r == "  agent/").expect("notes/agent/ is listed");
    assert_eq!(notes(&mut bar)[nested], None);
    assert_eq!(notes(&mut bar)[0], Some(pile::sidebar::AGENT_NOTE));
}

#[gpui_kit::test]
fn files_lists_folders_first_and_days_newest_first(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);

    assert_eq!(bar.rows(), ["agent/", "days/", "notes/", "readme.md"]);

    bar.keys("down right");
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "  2026-10-03.md",
            "  2026-10-02.md",
            "  2026-10-01.md",
            "notes/",
            "readme.md",
        ]
    );
    assert_eq!(bar.selected(), "days/");

    bar.keys("down down down down");
    assert_eq!(bar.selected(), "notes/");
    bar.keys("right");
    assert_eq!(
        bar.rows()[5..],
        ["notes/", "  ideas/", "  todo.md", "readme.md"]
    );
}

#[gpui_kit::test]
fn opening_a_nested_file_from_the_keyboard(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);

    bar.keys("down down right right");
    assert_eq!(bar.selected(), "  ideas/");
    bar.keys("right down");
    assert_eq!(bar.selected(), "    plan.md");
    bar.keys("enter");
    assert_eq!(
        bar.events(),
        [SidebarEvent::Open(file(pile.root(), "notes/ideas/plan.md"))]
    );

    // ← steps out to the folder, then closes it.
    bar.keys("left");
    assert_eq!(bar.selected(), "  ideas/");
    bar.keys("left");
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "notes/",
            "  ideas/",
            "  todo.md",
            "readme.md"
        ]
    );
}

#[gpui_kit::test]
fn the_current_document_is_revealed(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);
    let plan = file(pile.root(), "notes/ideas/plan.md");

    bar.update(|s, cx| s.set_current(Some(plan.clone()), "text\n".into(), cx));
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "notes/",
            "  ideas/",
            "    plan.md",
            "  todo.md",
            "readme.md",
        ]
    );
    assert_eq!(bar.selected(), "    plan.md");

    bar.keys("enter");
    assert_eq!(bar.events(), [SidebarEvent::Open(plan)]);
}

#[gpui_kit::test]
fn outline_jumps_to_headings(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);
    let text = "# One\n\nbody\n\n## Two\n\nSetext\n------\n\n### Three\n";

    bar.update(|s, cx| {
        s.set_current(None, text.into(), cx);
        s.set_view(View::Outline, cx);
    });
    assert_eq!(bar.rows(), ["One", "  Two", "  Setext", "    Three"]);

    bar.keys("down enter down enter down down enter");
    let jumps: Vec<&str> = bar
        .events()
        .iter()
        .map(|e| match e {
            SidebarEvent::Jump(at) => &text[*at..],
            other => panic!("expected a jump, got {other:?}"),
        })
        .collect();
    assert_eq!(jumps.len(), 3);
    assert!(jumps[0].starts_with("## Two"), "{:?}", jumps[0]);
    assert!(jumps[1].starts_with("Setext\n---"), "{:?}", jumps[1]);
    assert!(jumps[2].starts_with("### Three"), "{:?}", jumps[2]);

    bar.update(|s, cx| s.set_current(None, "no headings here\n".into(), cx));
    assert!(bar.rows().is_empty());
    bar.keys("enter");
    assert_eq!(bar.events().len(), 3);
}

/// W11 (Sahil, 2026-10-26): `- ` typed under a line starts an item; the outline lists no heading for it, as the
/// page shows none. Two dashes and `=` are still underlines, in files written elsewhere too.
#[gpui_kit::test]
fn a_line_over_a_lone_dash_is_no_heading_in_the_outline(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);
    let text = "Groceries\n- \n\nNotes\n-\n\n> Quoted\n> - \n\nReal\n--\n\nTitle\n=\n";
    bar.update(|s, cx| {
        s.set_current(None, text.into(), cx);
        s.set_view(View::Outline, cx);
    });
    assert_eq!(bar.rows(), ["  Real", "Title"]);
}

#[gpui_kit::test]
fn escape_goes_back_to_the_page(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);

    bar.keys("escape");
    assert_eq!(bar.events(), [SidebarEvent::Dismiss]);
}

/// pile's main window on today's page (not made yet), the sidebar open on `view` beside it and
/// the keys going to the page, with a count of the sidebar's redraws.
struct Writing<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    sidebar: Entity<Sidebar>,
    redraws: Rc<Cell<usize>>,
}

fn write_beside<'a>(cx: &'a mut TestAppContext, pile: &PileDir, view: View) -> Writing<'a> {
    cx.update(pile::init);
    let main = cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::windows::open_main(cx)
    });
    cx.run_until_parked();
    // Out at once, as a window opening with it has it: these are about the sidebar at rest.
    cx.update_window(main.window, |_, window, cx| {
        main.pad.update(cx, |pad, cx| {
            pad.open_sidebar(view, false, window, cx);
            pad.settle_sidebar();
        })
    })
    .unwrap();
    cx.run_until_parked();
    let sidebar = cx
        .update(|cx| main.pad.read(cx).sidebar().cloned())
        .expect("the sidebar is open");
    let redraws = Rc::new(Cell::new(0));
    let count = redraws.clone();
    cx.update(|cx| {
        cx.observe(&sidebar, move |_, _| count.set(count.get() + 1))
            .detach()
    });
    Writing {
        cx,
        window: main.window,
        pad: main.pad,
        sidebar,
        redraws,
    }
}

impl Writing<'_> {
    /// Types `text` into the page, then waits long enough for the edit log to take it.
    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(250);
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(self.window, keys);
        self.wait(250);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    fn rows(&mut self) -> Vec<String> {
        self.cx.update(|cx| self.sidebar.read(cx).rows())
    }

    fn redraws(&self) -> usize {
        self.redraws.get()
    }

    /// Where the last frame drew `selector`.
    fn drawn(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        VisualTestContext::from_window(self.window, self.cx).debug_bounds(selector)
    }
}

/// Sets `dir`'s modification time an hour back, as a folder nobody has touched lately has.
fn settle(dir: &Path) {
    std::fs::File::open(dir)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
}

#[gpui_kit::test]
fn the_outline_follows_the_headings_typed(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut page = write_beside(cx, &pile, View::Outline);
    assert!(page.rows().is_empty());

    page.type_text("# Plans");
    assert_eq!(page.rows(), ["Plans"]);
    page.keys("enter");
    page.type_text("What comes first.");
    page.keys("enter enter");
    page.type_text("## Later");
    assert_eq!(page.rows(), ["Plans", "  Later"]);
    page.keys("backspace backspace");
    assert_eq!(page.rows(), ["Plans", "  Lat"]);

    // Typed above it, a heading moves (no row changes); the outline jumps to where it is now.
    let redraws = page.redraws();
    page.keys("up up");
    page.type_text("Now ");
    assert_eq!(page.redraws(), redraws);
    let sidebar = page.sidebar.clone();
    page.cx
        .update_window(page.window, |_, window, cx| {
            sidebar.read(cx).focus_handle(cx).focus(window, cx)
        })
        .unwrap();
    page.keys("down enter");
    let pad = page.pad.clone();
    let (caret, body) = page
        .cx
        .update(|cx| (pad.read(cx).caret(cx), pad.read(cx).body(cx)));
    assert!(body.contains("Now "), "{body:?}");
    assert_eq!(caret, body.find("## Lat").unwrap(), "{body:?}");
}

#[gpui_kit::test]
fn files_follow_the_pages_file_and_files_made_or_removed_elsewhere(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    // Folders nobody has touched in a while: only a change on disk lists them again.
    settle(pile.root());
    settle(&pile.days());
    let today = pile.day_page(day_of(&now()));
    let row = format!("  {}", today.file_name().unwrap().to_string_lossy());
    let mut page = write_beside(cx, &pile, View::Files);
    assert!(
        !page.rows().contains(&row),
        "not made yet: {:?}",
        page.rows()
    );

    // Its first save makes it; the next edit's flush shows it.
    page.type_text("First words");
    page.wait(1_000);
    assert!(today.exists());
    page.type_text(" and more");
    assert!(page.rows().contains(&row), "{:?}", page.rows());

    // What the frame shows, not just the rows: the sidebar is drawn again when they change.
    let elsewhere = pile.root().join("elsewhere.md");
    std::fs::write(&elsewhere, "text\n").unwrap();
    page.type_text(".");
    assert!(
        page.rows().contains(&"elsewhere.md".to_owned()),
        "{:?}",
        page.rows()
    );
    assert!(page.drawn("sidebar elsewhere.md").is_some());
    std::fs::remove_file(&elsewhere).unwrap();
    page.type_text(".");
    assert!(
        !page.rows().contains(&"elsewhere.md".to_owned()),
        "{:?}",
        page.rows()
    );
    assert!(page.drawn("sidebar elsewhere.md").is_none());
}

/// Scrolled away from the page's row, Files brings it back into view at the next edit's flush.
#[gpui_kit::test]
fn the_pages_row_comes_back_into_view_as_the_page_is_written(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    for i in 1..=80 {
        std::fs::write(pile.root().join(format!("Note {i:02}.md")), "text\n").unwrap();
    }
    let today = pile.day_page(day_of(&now()));
    std::fs::write(&today, "Today.\n").unwrap();
    let selector: &'static str =
        format!("sidebar {}", today.file_name().unwrap().to_string_lossy()).leak();
    let mut page = write_beside(cx, &pile, View::Files);
    let first = page.drawn("sidebar agent").expect("drawn");
    let row = page.drawn(selector).expect("drawn");
    let window = page.window;
    VisualTestContext::from_window(window, page.cx).simulate_event(ScrollWheelEvent {
        position: first.center(),
        delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
        ..Default::default()
    });
    page.wait(50);
    let scrolled = page.drawn(selector).expect("drawn");
    assert!(
        scrolled.top() < first.top() - px(100.),
        "{row:?} → {scrolled:?}"
    );

    page.type_text(" More.");
    let back = page.drawn(selector).expect("drawn");
    assert!(
        back.top() >= first.top() - px(0.5),
        "{back:?}, the list from {first:?}"
    );
}

/// The page beside the sidebar written below its headings: nothing the sidebar shows changes,
/// and it isn't redrawn; a heading typed redraws the outline.
fn writing_that_changes_no_row(cx: &mut TestAppContext, view: View) {
    let (_dir, pile) = pile();
    std::fs::write(
        pile.day_page(day_of(&now())),
        "# Plans\n\nWhat comes first.\n\n## Later\n\nUnder it.",
    )
    .unwrap();
    settle(pile.root());
    settle(&pile.days());
    let mut page = write_beside(cx, &pile, view);
    let rows = page.rows();
    let before = page.redraws();
    for word in [" More", " words,", " then"] {
        page.type_text(word);
    }
    page.keys("enter");
    page.type_text("a new line.");
    page.wait(1_000);
    assert_eq!(page.rows(), rows, "{view:?}");
    assert_eq!(page.redraws(), before, "{view:?}: no redraw");
    page.keys("enter enter");
    page.type_text("# Last");
    if view == View::Outline {
        assert_eq!(page.rows(), ["Plans", "  Later", "Last"]);
        assert!(page.redraws() > before);
    } else {
        assert_eq!(page.redraws(), before, "{view:?}: no redraw");
    }
}

#[gpui_kit::test]
fn writing_that_changes_no_file_row_never_redraws_the_files(cx: &mut TestAppContext) {
    writing_that_changes_no_row(cx, View::Files);
}

#[gpui_kit::test]
fn writing_that_changes_no_heading_never_redraws_the_outline(cx: &mut TestAppContext) {
    writing_that_changes_no_row(cx, View::Outline);
}

#[gpui_kit::test]
fn a_folders_chevron_opens_and_closes_it_and_keeps_the_selection(cx: &mut TestAppContext) {
    let (_dir, pile) = pile();
    let mut bar = launch(cx, &pile);
    assert_eq!(
        bar.marks(),
        [Some("closed"), Some("closed"), Some("closed"), None]
    );

    bar.keys("down down down");
    assert_eq!(bar.selected(), "readme.md");
    bar.click("sidebar disclosure notes");
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "notes/",
            "  ideas/",
            "  todo.md",
            "readme.md"
        ]
    );
    assert_eq!(bar.marks()[2], Some("open"));
    assert_eq!(bar.selected(), "readme.md");
    assert!(bar.events().is_empty(), "the chevron opens no file");

    bar.click("sidebar disclosure notes");
    assert_eq!(bar.rows(), ["agent/", "days/", "notes/", "readme.md"]);
    assert_eq!(bar.marks()[2], Some("closed"));
    assert_eq!(bar.selected(), "readme.md");
    assert!(bar.events().is_empty());
}

/// The pile, with stems of the 3rd (one with a stem of its own) and a stem of a day with no
/// page yet.
fn pile_with_stems() -> (tempfile::TempDir, PileDir) {
    let (dir, pile) = pile();
    for name in [
        "2026-10-03.work.md",
        "2026-10-03.work.agenda.md",
        "2026-10-03.Home.md",
        "2026-10-04.zed.md",
    ] {
        std::fs::write(pile.days().join(name), "text\n").unwrap();
    }
    (dir, pile)
}

#[gpui_kit::test]
fn a_days_stems_nest_under_its_page(cx: &mut TestAppContext) {
    let (_dir, pile) = pile_with_stems();
    let mut bar = launch(cx, &pile);

    bar.keys("down right");
    // Closed at first; the stem with no page yet stays a row of its own, by its full name.
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "  2026-10-04.zed.md",
            "  2026-10-03.md",
            "  2026-10-02.md",
            "  2026-10-01.md",
            "notes/",
            "readme.md",
        ]
    );
    assert_eq!(
        bar.marks()[1..6],
        [Some("open"), None, Some("closed"), None, None]
    );

    bar.click("sidebar disclosure 2026-10-03.md");
    assert_eq!(
        bar.rows()[3..7],
        [
            "  2026-10-03.md",
            "    .Home",
            "    .work",
            "  2026-10-02.md"
        ]
    );
    assert_eq!(bar.marks()[3..6], [Some("open"), None, Some("closed")]);
    assert_eq!(bar.selected(), "days/");
    assert!(bar.events().is_empty());

    bar.click("sidebar disclosure 2026-10-03.work.md");
    assert_eq!(
        bar.rows()[3..8],
        [
            "  2026-10-03.md",
            "    .Home",
            "    .work",
            "      .agenda",
            "  2026-10-02.md"
        ]
    );

    // A stem opens as a page does.
    bar.keys("down down down down down");
    assert_eq!(bar.selected(), "      .agenda");
    bar.keys("enter");
    assert_eq!(
        bar.events(),
        [SidebarEvent::Open(file(
            pile.root(),
            "days/2026-10-03.work.agenda.md"
        ))]
    );
}

#[gpui_kit::test]
fn a_shown_stem_opens_its_days_page(cx: &mut TestAppContext) {
    let (_dir, pile) = pile_with_stems();
    let mut bar = launch(cx, &pile);
    let agenda = file(pile.root(), "days/2026-10-03.work.agenda.md");

    bar.update(|s, cx| s.set_current(Some(agenda.clone()), "text\n".into(), cx));
    assert_eq!(
        bar.rows()[3..8],
        [
            "  2026-10-03.md",
            "    .Home",
            "    .work",
            "      .agenda",
            "  2026-10-02.md"
        ]
    );
    assert_eq!(bar.selected(), "      .agenda");

    // Closing the day keeps the selection on it, the nearest row shown.
    bar.keys("left left left");
    assert_eq!(bar.selected(), "  2026-10-03.md");
    bar.keys("left");
    assert_eq!(bar.rows()[3..5], ["  2026-10-03.md", "  2026-10-02.md"]);
    assert_eq!(bar.marks()[3], Some("closed"));
}

#[gpui_kit::test]
fn files_that_arent_pages_are_marked(cx: &mut TestAppContext) {
    let (dir, pile) = pile();
    std::fs::write(dir.path().join("notes/photo.PNG"), b"").unwrap();
    std::fs::write(dir.path().join("notes/data.csv"), b"").unwrap();
    let mut bar = launch(cx, &pile);

    bar.keys("down down right");
    assert_eq!(
        bar.rows(),
        [
            "agent/",
            "days/",
            "notes/",
            "  ideas/",
            "  data.csv",
            "  photo.PNG",
            "  todo.md",
            "readme.md",
        ]
    );
    assert_eq!(
        bar.marks(),
        [
            Some("closed"),
            Some("closed"),
            Some("open"),
            Some("closed"),
            Some("file"),
            Some("image"),
            None,
            None,
        ]
    );
}

#[gpui_kit::test]
fn private_mode_leaves_the_rows_as_they_are(cx: &mut TestAppContext) {
    let (_dir, pile) = pile_with_stems();
    let mut bar = launch(cx, &pile);
    bar.keys("down right");
    bar.click("sidebar disclosure 2026-10-03.md");
    let (rows, marks) = (bar.rows(), bar.marks());

    // The mode retitles every window of the pile, so the app has one registered.
    bar.cx.update(|cx| {
        pile::windows::init(pile.clone(), cx);
        pile::private::toggle(cx);
    });
    bar.cx.run_until_parked();
    assert_eq!(bar.rows(), rows);
    assert_eq!(bar.marks(), marks);
    // Disguised, the tree still draws, chevrons and all.
    bar.click("sidebar disclosure 2026-10-03.md");
    assert_eq!(bar.rows()[3..5], ["  2026-10-03.md", "  2026-10-02.md"]);
}
