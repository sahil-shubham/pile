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
    app.click("share-share");
    app.wait(100);
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Shared. Link copied. With 1 linked note.")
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
    assert!(page.contains("noindex"), "search engines asked not to list it");
    assert!(!app.read_sheet(ShareSheet::changed));

    // Copy link, then Update: the same page, its text as on screen now.
    app.cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("x".into()));
    app.click("share-copy");
    assert_eq!(
        app.cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some(url.as_str())
    );
    app.click("share-update");
    app.wait(100);
    assert_eq!(app.read_sheet(ShareSheet::status).as_deref(), Some("Updated."));
    assert_eq!(
        app.read_sheet(|s| s.url().map(str::to_owned)),
        Some(url.clone())
    );
    assert_eq!(shares(&pile).len(), 2);

    // Saved since its last share: it says so when it opens again.
    app.on_sheet(|s, cx| s.close(cx));
    let mut registry = pile::share::Registry::load(&pile);
    for e in &mut registry.shares {
        e.updated = 1;
    }
    registry.save(&pile).unwrap();
    app.cx.simulate_keystrokes(app.window, "cmd-shift-s");
    app.wait(50);
    assert!(app.read_sheet(ShareSheet::changed), "Changed since shared");

    // Unshare… asks once, then deletes.
    app.click("share-unshare");
    assert!(app.read_sheet(ShareSheet::is_shared));
    app.click("share-unshare-yes");
    app.wait(100);
    assert!(!app.read_sheet(ShareSheet::is_shared));
    assert!(!std::path::Path::new(url.trim_start_matches("file://")).exists());
    assert_eq!(shares(&pile).len(), 1, "the seeds' page stays shared");

    app.on_sheet(|s, cx| s.close(cx));
    assert!(app.sheet().is_none());
}

#[gpui_kit::test]
fn search_engines_may_list_a_page_if_asked(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden));
    app.click("share-button");
    assert!(!app.read_sheet(ShareSheet::listed), "off at first");
    app.click("share-index");
    assert!(app.read_sheet(ShareSheet::listed));
    app.click("share-share");
    app.wait(100);
    let url = app
        .read_sheet(|s| s.url().map(str::to_owned))
        .expect("an address");
    let page = std::fs::read_to_string(url.trim_start_matches("file://")).unwrap();
    assert!(!page.contains("noindex"), "{page}");
}

/// Under the title bar's Share button, its right edge on the button's; Esc or a click outside
/// closes it.
#[gpui_kit::test]
fn share_is_a_popover_under_its_button(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden));
    let button = app.visual().debug_bounds("share-button").unwrap();
    app.click("share-button");
    let card = app.visual().debug_bounds("share-sheet-card").unwrap();
    assert!(
        (card.right() - button.right()).abs() < gpui_kit::px(0.5),
        "{card:?} under {button:?}"
    );
    assert!(card.top() > button.bottom() && card.top() < button.bottom() + gpui_kit::px(10.));
    assert!(card.size.width < gpui_kit::px(320.), "small: {card:?}");

    app.cx.simulate_keystrokes(app.window, "escape");
    app.wait(50);
    assert!(app.sheet().is_none(), "Esc closes it");

    app.click("share-button");
    assert!(app.sheet().is_some());
    let outside = card.bottom_left() + gpui_kit::point(gpui_kit::px(-40.), gpui_kit::px(80.));
    app.visual()
        .simulate_click(outside, gpui_kit::Modifiers::none());
    app.wait(50);
    assert!(app.sheet().is_none(), "a click outside closes it");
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

impl App<'_> {
    fn visual(&mut self) -> gpui_kit::VisualTestContext {
        gpui_kit::VisualTestContext::from_window(self.window, self.cx)
    }

    fn drawn(&mut self, selector: &'static str) -> bool {
        self.visual().debug_bounds(selector).is_some()
    }

    fn click(&mut self, selector: &'static str) {
        let at = self
            .visual()
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .center();
        self.visual()
            .simulate_click(at, gpui_kit::Modifiers::none());
        self.wait(50);
    }

    fn shared(&mut self) -> bool {
        self.cx.update(|cx| self.pad.read(cx).is_shared())
    }
}

#[gpui_kit::test]
fn share_is_in_the_title_bar_on_a_note_and_never_on_a_day(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let today = day_of(&now());
    std::fs::write(pile.day_page(today), "x\n").unwrap();
    let stem = pile.days().join(format!("{today}.work.md"));
    std::fs::write(&stem, "Standup.\n").unwrap();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    assert!(!app.drawn("share-button"), "not on a day page");
    app.show(Shown::File(stem));
    assert!(!app.drawn("share-button"), "not on a day's stem");
    app.show(Shown::File(garden));
    assert!(app.drawn("share-button"), "on a note");
    assert!(!app.drawn("shared-dot"), "not shared yet");

    app.click("share-button");
    assert!(app.sheet().is_some(), "a click opens the share sheet");
}

#[gpui_kit::test]
fn the_shared_dot_follows_sharing_and_unsharing(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let other = note(&pile, "notes/Other.md", "Peas.\n");
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden.clone()));
    assert!(!app.shared());

    // ⌘⇧S opens the sheet, as the button and the menu do.
    app.cx.simulate_keystrokes(app.window, "cmd-shift-s");
    app.wait(50);
    app.on_sheet(|s, cx| s.share(cx));
    app.wait(100);
    assert!(app.shared(), "set after sharing");
    assert!(app.drawn("shared-dot"));

    // Another note isn't shared; coming back reads it again.
    app.on_sheet(|s, cx| s.close(cx));
    app.show(Shown::File(other));
    assert!(!app.shared());
    assert!(!app.drawn("shared-dot"));
    app.show(Shown::File(garden));
    assert!(app.shared(), "read when the note opens");
    assert!(app.drawn("shared-dot"));

    app.click("share-button");
    app.on_sheet(|s, cx| s.unshare(cx));
    app.on_sheet(|s, cx| s.unshare(cx));
    app.wait(100);
    assert!(!app.shared(), "cleared after unsharing");
    assert!(!app.drawn("shared-dot"));
}
