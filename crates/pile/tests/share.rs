//! File → Share…: on a note it opens the share sheet, which offers the notes the note links to (unticked, never a
//! day page), shares it (the page and the ticked notes into the pile's share folder, since this pile has no
//! server), updates it in place, and unshares it, asking once. On a day page it says why not.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{Action, AnyWindowHandle, AppContext as _, Entity, OwnedMenuItem, TestAppContext};
use pile::pad::{Pad, Shown};
use pile::share_sheet::ShareSheet;
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;

struct App<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    pad: Entity<Pad>,
}

fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir) -> App<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    cx.update(pile::set_menus);
    cx.update_window(main.window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    App {
        cx,
        window: main.window,
        pad: main.pad,
    }
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        for _ in 0..5 {
            self.cx.executor().advance_clock(Duration::from_millis(ms));
            self.cx.run_until_parked();
        }
    }

    fn choose(&mut self, menu: &str, item: &str) {
        let menus = self.cx.update(|cx| cx.get_menus()).expect("a menu bar");
        let action: Box<dyn Action> = menus
            .iter()
            .find(|m| m.name.as_ref() == menu)
            .and_then(|m| {
                m.items.iter().find_map(|i| match i {
                    OwnedMenuItem::Action { name, action, .. } if name == item => {
                        Some(action.boxed_clone())
                    }
                    _ => None,
                })
            })
            .unwrap_or_else(|| panic!("no {item} in {menu}"));
        self.cx.update(|cx| cx.dispatch_action(action.as_ref()));
        self.wait(50);
    }

    fn show(&mut self, shown: Shown) {
        let pad = self.pad.clone();
        self.cx
            .update_window(self.window, |_, window, cx| {
                pad.update(cx, |pad, cx| pad.show(shown, window, cx))
            })
            .unwrap();
        self.wait(50);
    }

    fn sheet(&mut self) -> Option<Entity<ShareSheet>> {
        self.cx
            .update(|cx| self.pad.read(cx).share_sheet().cloned())
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    fn on_sheet(&mut self, f: impl FnOnce(&mut ShareSheet, &mut gpui_kit::Context<ShareSheet>)) {
        let sheet = self.sheet().expect("the share sheet");
        self.cx.update(|cx| sheet.update(cx, f));
        self.wait(50);
    }

    fn read_sheet<T>(&mut self, f: impl FnOnce(&ShareSheet) -> T) -> T {
        let sheet = self.sheet().expect("the share sheet");
        self.cx.update(|cx| f(sheet.read(cx)))
    }
}

fn disk() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let pile = pile.at(dir.path().canonicalize().unwrap());
    std::fs::create_dir_all(pile.root().join("notes")).unwrap();
    (dir, pile)
}

fn note(pile: &PileDir, rel: &str, text: &str) -> PathBuf {
    let path = pile.root().join(rel);
    std::fs::write(&path, text).unwrap();
    path
}

fn shares(pile: &PileDir) -> Vec<String> {
    std::fs::read_dir(pile.private().join("shares").join("p"))
        .map(|d| {
            d.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[gpui_kit::test]
fn a_note_is_shared_updated_and_unshared_from_the_sheet(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    note(&pile, "notes/Seeds.md", "Tomatoes.\n");
    note(&pile, "notes/Compost.md", "Turned it.\n");
    let today = pile.day_page(day_of(&now()));
    std::fs::write(&today, "x\n").unwrap();
    let garden = note(
        &pile,
        "notes/Garden.md",
        &format!("See [[Seeds]], [[Compost]] and [[{}]].\n", day_of(&now())),
    );
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden.clone()));

    app.choose("File", "Share…");
    assert!(!app.read_sheet(ShareSheet::is_shared));
    // Linked notes offered unticked; the day page not at all.
    assert_eq!(
        app.read_sheet(ShareSheet::offered),
        Some(vec![
            ("Seeds".to_owned(), false, false),
            ("Compost".to_owned(), false, false)
        ])
    );

    // Share with Seeds ticked: two pages, the garden's linking to the seeds' and not to the compost.
    app.on_sheet(|s, cx| s.toggle_linked(0, cx));
    app.on_sheet(|s, cx| s.share(cx));
    app.wait(100);
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Shared, and the link is copied. With it, the note you ticked.")
    );
    let url = app
        .read_sheet(|s| s.url().map(str::to_owned))
        .expect("an address");
    assert!(
        url.contains("/.pile/shares/p/") && url.ends_with("/index.html"),
        "{url}"
    );
    assert_eq!(shares(&pile).len(), 2);
    assert_eq!(
        app.cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .as_deref(),
        Some(url.as_str())
    );
    let page = std::fs::read_to_string(url.trim_start_matches("file://")).unwrap();
    assert!(
        page.contains("Compost and") && page.contains(">Seeds</a>"),
        "{page}"
    );

    // Update: the same page, its text as on screen now.
    app.on_sheet(|s, cx| s.share(cx));
    app.wait(100);
    assert_eq!(
        app.read_sheet(|s| s.url().map(str::to_owned)),
        Some(url.clone())
    );
    assert_eq!(shares(&pile).len(), 2);

    // Unshare asks once, then deletes.
    app.on_sheet(|s, cx| s.unshare(cx));
    assert!(app.read_sheet(ShareSheet::is_shared));
    app.on_sheet(|s, cx| s.unshare(cx));
    app.wait(100);
    assert!(!app.read_sheet(ShareSheet::is_shared));
    assert!(!std::path::Path::new(url.trim_start_matches("file://")).exists());
    assert_eq!(shares(&pile).len(), 1, "the seeds' page stays shared");

    app.on_sheet(|s, cx| s.close(cx));
    assert!(app.sheet().is_none());
}

#[gpui_kit::test]
fn a_day_page_is_never_offered_for_sharing(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let mut app = launch(cx, &pile);
    app.cx.simulate_input(app.window, "a day's line");
    app.wait(50);
    app.choose("File", "Share…");
    assert!(app.sheet().is_none());
    assert_eq!(app.notice().as_deref(), Some(pile::share::DAY_LINE));
    assert!(shares(&pile).is_empty());
}
