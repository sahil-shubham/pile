//! The menu bar and what it reaches: every command is in a menu, wired to its action; choosing
//! one does what its key does, with the caret in the page (Edit's items reach the editor, the
//! rest reach pile); Help → Keyboard Shortcuts lists the keys the keymap has; File → Move to Trash
//! moves the page shown to the Trash and goes back to the page before.
//!
//! Choosing an item goes the way the platform sends it: `App::dispatch_action` on the item's
//! action, to the window in front.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{
    Action, AnyWindowHandle, AppContext as _, Entity, KeyBinding, OwnedMenuItem, TestAppContext,
};
use pile::pad::{Pad, Shown};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

/// Launches pile on `pile`, as the binary does, menus and all.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> App<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    let (window, pad) = (main.window, main.pad);
    cx.update(pile::set_menus);
    // In front, as the app's window is: the menu bar sends its commands to the window in front.
    cx.update_window(window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    App { cx, window, pad }
}

impl App<'_> {
    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(self.window, text);
        self.wait(90);
    }

    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.cx
            .update(|cx| self.pad.update(cx, |pad, cx| pad.wait_for_disk(cx)));
        self.cx.run_until_parked();
    }

    /// Chooses `item` in `menu`, as a click in the menu bar does.
    fn choose(&mut self, menu: &str, item: &str) {
        let action = menu_action(self.cx, menu, item);
        self.cx.update(|cx| cx.dispatch_action(action.as_ref()));
        self.wait(90);
    }

    fn body(&mut self) -> String {
        self.cx.update(|cx| self.pad.read(cx).body(cx))
    }

    fn shown(&mut self) -> Option<Shown> {
        self.cx.update(|cx| self.pad.read(cx).shown().cloned())
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn show(&mut self, shown: Shown) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx))
            })
            .unwrap();
        self.wait(90);
    }
}

/// The action behind `item` in `menu`.
fn menu_action(cx: &mut TestAppContext, menu: &str, item: &str) -> Box<dyn Action> {
    let menus = cx.update(|cx| cx.get_menus()).expect("a menu bar");
    let menu = menus
        .iter()
        .find(|m| m.name.as_ref() == menu)
        .unwrap_or_else(|| panic!("no {menu} menu"));
    menu.items
        .iter()
        .find_map(|i| match i {
            OwnedMenuItem::Action { name, action, .. } if name == item => {
                Some(action.boxed_clone())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {item} in {menu:?}", menu = menu.name))
}

struct Disk {
    _dir: tempfile::TempDir,
    pile: PileDir,
}

impl Disk {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        // Paths as the app compares them (the temporary folder is behind a symlink on macOS).
        let pile = pile.at(dir.path().canonicalize().unwrap());
        Disk { _dir: dir, pile }
    }

    fn note(&self, name: &str, text: &str) -> PathBuf {
        let path = self.pile.root().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
}

#[gpui_kit::test]
fn the_vim_keys_item_says_whether_theyre_on(cx: &mut TestAppContext) {
    let disk = Disk::new();
    launch(cx, &disk.pile);
    // Vim Keys says whether they're on.
    let vim_checked = |cx: &mut TestAppContext| {
        cx.update(|cx| cx.get_menus()).unwrap()[0]
            .items
            .iter()
            .any(|i| matches!(i, OwnedMenuItem::Action { name, checked: true, .. } if name == "Vim Keys"))
    };
    assert!(!vim_checked(cx));
    let toggle = menu_action(cx, "pile", "Vim Keys");
    cx.update(|cx| cx.dispatch_action(toggle.as_ref()));
    cx.run_until_parked();
    assert!(vim_checked(cx));
}

#[gpui_kit::test]
fn menu_items_reach_the_page_and_its_editor(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.type_text("first words, then more");

    // Edit's items reach the editor that has the caret.
    app.choose("Edit", "Undo");
    assert_eq!(app.body(), "");
    app.choose("Edit", "Redo");
    assert_eq!(app.body(), "first words, then more");
    app.choose("Edit", "Select All");
    app.choose("Edit", "Copy");
    let copied = app.cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some("first words, then more"));
    app.choose("Edit", "Cut");
    assert_eq!(app.body(), "");
    app.choose("Edit", "Paste");
    assert_eq!(app.body(), "first words, then more");

    // The rest reach pile: the page's own commands, and the app's.
    let today = Shown::Day(day_of(&now()));
    let note = disk.note("Plan.md", "a plan\n");
    app.show(Shown::File(note.clone()));
    app.choose("Go", "Back");
    assert_eq!(app.shown(), Some(today.clone()));
    app.choose("Go", "Forward");
    assert_eq!(app.shown(), Some(Shown::File(note)));
    app.choose("Go", "Today");
    assert_eq!(app.shown(), Some(today));
    app.choose("Go", "Open a File…");
    assert!(
        app.cx
            .update(|cx| app.pad.read(cx).quick_open_panel().is_some())
    );
    app.cx.simulate_keystrokes(app.window, "escape");
    app.wait(90);
    app.choose("View", "Files");
    assert!(app.cx.update(|cx| app.pad.read(cx).sidebar().is_some()));
    app.choose("View", "Bigger");
    let size = app
        .cx
        .update(|cx| f32::from(pile::style::Style::get(cx).type_.body_size));
    assert_eq!(size, 18.);
}

#[gpui_kit::test]
fn keyboard_shortcuts_lists_the_keys_the_keymap_has(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let mut app = launch(cx, &disk.pile);
    app.choose("Help", "Keyboard Shortcuts");
    let keys = |cx: &mut TestAppContext, title: &str, what: &str| -> Vec<String> {
        let (_, list) = shortcuts_window(cx).expect("open");
        let sections = cx.update(|cx| list.read(cx).sections().to_vec());
        let section = sections
            .iter()
            .find(|s| s.title.as_ref() == title)
            .unwrap_or_else(|| panic!("no {title} section"));
        section
            .rows
            .iter()
            .find(|r| r.what.as_ref() == what)
            .unwrap_or_else(|| panic!("no {what} in {title}"))
            .keys
            .clone()
    };
    assert_eq!(keys(app.cx, "Go", "Open a File…"), ["⌘P"]);
    assert_eq!(keys(app.cx, "Go", "Search Text…"), ["⌘⇧F"]);
    assert_eq!(keys(app.cx, "File", "New Note"), ["⌘N"]);
    assert_eq!(keys(app.cx, "Go", "Page History…"), ["⌘⇧H"]);
    assert_eq!(keys(app.cx, "Go", "Previous Day"), ["⌥⌘["]);
    assert_eq!(keys(app.cx, "View", "Files"), ["⌃⌘1"]);
    assert_eq!(keys(app.cx, "View", "Bigger"), ["⌘=", "⌘+"]);
    assert_eq!(keys(app.cx, "Edit", "Copy"), ["⌘C"]);
    assert_eq!(keys(app.cx, "Edit", "Open Link"), ["⌥↩"]);
    assert_eq!(keys(app.cx, "Edit", "Open Link in New Window"), ["⌥⇧↩"]);
    assert_eq!(keys(app.cx, "Thread notes", "Send the note"), ["⌘↩"]);
    assert_eq!(keys(app.cx, "Picker", "Open in a new window"), ["⌘↩"]);
    assert_eq!(
        keys(app.cx, "Space, the leader", "Open a file"),
        ["Space Space"]
    );
    assert_eq!(keys(app.cx, "Space, the leader", "Page history"), ["Space h"]);
    // Vim's own tables: what it does, by kind, under one heading.
    assert_eq!(keys(app.cx, "Moving", "Half a page down, up"), ["⌃D", "⌃U"]);
    assert_eq!(
        keys(app.cx, "Operators", "The same, on whole lines"),
        ["dd", "cc", "yy", ">>", "<<"]
    );
    assert_eq!(keys(app.cx, "Insert mode", "Back to Normal mode"), ["⎋", "⌃["]);
    let (_, list) = shortcuts_window(app.cx).unwrap();
    let vim: Vec<String> = app.cx.update(|cx| {
        list.read(cx)
            .sections()
            .iter()
            .filter(|s| s.under.as_deref() == Some(pile::shortcuts::VIM))
            .map(|s| s.title.to_string())
            .collect()
    });
    assert_eq!(
        vim,
        [
            "Moving",
            "Operators",
            "Text objects, after an operator or in Visual mode",
            "Editing",
            "Insert mode",
            "Visual mode",
            "Search",
            "Command line",
            "Space, the leader"
        ]
    );

    // Esc closes it.
    let (window, _) = shortcuts_window(app.cx).unwrap();
    app.cx.simulate_keystrokes(window, "escape");
    app.cx.run_until_parked();
    assert!(shortcuts_window(app.cx).is_none());

    // It reads the keymap as it is: a key bound since shows up when it opens again; ⌘W closes it.
    app.cx
        .update(|cx| cx.bind_keys([KeyBinding::new("cmd-shift-o", pile::QuickOpenFile, None)]));
    app.choose("Help", "Keyboard Shortcuts");
    assert_eq!(keys(app.cx, "Go", "Open a File…"), ["⌘P", "⌘⇧O"]);
    let (window, _) = shortcuts_window(app.cx).unwrap();
    app.cx.simulate_keystrokes(window, "cmd-w");
    app.cx.run_until_parked();
    assert!(shortcuts_window(app.cx).is_none());

    // The writer's own way back to Normal mode, from their Vim config, as Settings → Editor →
    // See the keys opens it.
    let vimrc = std::path::PathBuf::from(std::env::var_os("HOME").unwrap()).join(".vimrc");
    let config = pile_vim::config::Config::parse(
        pile_vim::config::Syntax::Vimscript,
        "inoremap jk <Esc>",
        &vimrc,
    );
    app.cx.update(|cx| {
        cx.set_global(pile::vim_config::VimConfig(std::sync::Arc::new(config)));
        pile::shortcuts::open_vim(cx);
    });
    app.cx.run_until_parked();
    assert_eq!(
        keys(app.cx, "Insert mode", "Back to Normal (from ~/.vimrc)"),
        ["jk"]
    );
}

fn shortcuts_window(
    cx: &mut TestAppContext,
) -> Option<(AnyWindowHandle, Entity<pile::shortcuts::Shortcuts>)> {
    cx.update(|cx| pile::shortcuts::window(cx))
}

#[gpui_kit::test]
fn move_to_trash_moves_the_page_and_goes_back(cx: &mut TestAppContext) {
    let disk = Disk::new();
    let trash = tempfile::tempdir().unwrap();
    cx.update(|cx| cx.set_global(pile::thread::TrashDir(trash.path().to_path_buf())));
    let mut app = launch(cx, &disk.pile);
    let today = Shown::Day(day_of(&now()));

    // Today's page before its first keystroke: no file, nothing to move.
    app.choose("File", "Move to Trash");
    assert_eq!(
        app.notice().as_deref(),
        Some("Nothing to move to the Trash")
    );
    assert_eq!(app.shown(), Some(today.clone()));
    assert_eq!(std::fs::read_dir(trash.path()).map_or(0, |d| d.count()), 0);

    // A note written in: everything typed goes with it, and the page before comes back.
    app.type_text("today's line");
    let note = disk.note("Plan.md", "a plan\n");
    app.show(Shown::File(note.clone()));
    app.cx.simulate_keystrokes(app.window, "cmd-down");
    app.type_text("and one more step");
    app.choose("File", "Move to Trash");
    assert!(!note.exists());
    let trashed = std::fs::read_to_string(trash.path().join("Plan.md")).unwrap();
    assert!(
        trashed.ends_with("a plan\nand one more step"),
        "{trashed:?}"
    );
    assert_eq!(app.shown(), Some(today.clone()));
    assert_eq!(app.body(), "today's line");
    assert_eq!(
        app.notice().as_deref(),
        Some("Moved “Plan.md” to the Trash")
    );

    // It's gone from where Back and Forward go; another of the same name goes in beside it.
    app.choose("Go", "Forward");
    assert_eq!(app.shown(), Some(today.clone()));
    let again = disk.note("Plan.md", "a second plan\n");
    app.show(Shown::File(again.clone()));
    app.choose("File", "Move to Trash");
    assert_eq!(
        std::fs::read_to_string(trash.path().join("Plan 2.md")).unwrap(),
        "a second plan\n"
    );

    // Nothing to go back to: today's page. A day page goes to the Trash too.
    app.choose("File", "Move to Trash");
    assert!(!disk.pile.day_page(day_of(&now())).exists());
    assert_eq!(app.shown(), Some(today));
    assert_eq!(app.body(), "");
}

#[gpui_kit::test]
fn a_page_that_cant_be_moved_stays_as_it_was(cx: &mut TestAppContext) {
    let disk = Disk::new();
    // The "Trash" is a file, so nothing can go into it.
    let blocked = tempfile::NamedTempFile::new().unwrap();
    cx.update(|cx| cx.set_global(pile::thread::TrashDir(blocked.path().to_path_buf())));
    let mut app = launch(cx, &disk.pile);
    let note = disk.note("Plan.md", "a plan");
    app.show(Shown::File(note.clone()));
    app.choose("File", "Move to Trash");
    assert!(note.exists());
    assert_eq!(app.shown(), Some(Shown::File(note)));
    assert_eq!(app.body(), "a plan");
    let notice = app.notice().unwrap();
    assert!(
        notice.starts_with("Couldn't move “Plan.md” to the Trash: "),
        "{notice}"
    );
    // The page still writes.
    app.type_text("!");
    assert_eq!(app.body(), "!a plan");
}
