//! The sidebar, as a person uses it: walk the pile's folders with the arrow keys, open a file,
//! jump to a heading, Esc back to the page. Through the real bindings in a real window.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::{AnyWindowHandle, AppContext, Entity, Focusable, TestAppContext};
use pile::sidebar::{Sidebar, SidebarEvent, View};
use pile_core::PileDir;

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

    bar.update(|s, cx| s.set_current(Some(plan.clone()), "text\n", cx));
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
        s.set_current(None, text, cx);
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

    bar.update(|s, cx| s.set_current(None, "no headings here\n", cx));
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
        s.set_current(None, text, cx);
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
