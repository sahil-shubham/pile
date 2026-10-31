//! File → Share…: on a note, a day page or a stem it opens the share popover, which offers the notes the page
//! links to (unticked), shares it (the page and the ticked notes into the pile's share folder, since this pile has
//! no server), updates it in place, and unshares it, asking once in its button row. One size in every state;
//! while the publisher works, the button says so.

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
    // Linked notes offered unticked, the day page too, by its date.
    assert_eq!(
        app.read_sheet(ShareSheet::offered),
        Some(vec![
            ("Seeds".to_owned(), false, false),
            ("Compost".to_owned(), false, false),
            (pile::share::title_of(&pile, &today), false, false)
        ])
    );

    // Share with Seeds ticked: two pages, the garden's linking to the seeds' and not to the compost.
    app.on_sheet(|s, cx| s.toggle_linked(0, cx));
    app.click("share-share");
    app.wait(100);
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Shared with 1 linked note · link copied")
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
    assert_eq!(app.read_sheet(ShareSheet::status).as_deref(), Some("Updated"));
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
    assert_eq!(card.size.width, gpui_kit::px(320.), "a fixed width: {card:?}");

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
fn a_day_page_shares_as_the_whole_day(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let mut app = launch(cx, &pile);
    app.cx.simulate_input(app.window, "a day's line");
    app.wait(50);
    app.choose("File", "Share…");
    assert!(app.sheet().is_some(), "File → Share… opens it on a day page");
    assert_eq!(
        app.read_sheet(|s| s.line()),
        pile::share::DAY_PUBLIC_LINE
    );
    app.cx.simulate_keystrokes(app.window, "escape");
    app.wait(50);
    app.cx.simulate_keystrokes(app.window, "cmd-shift-s");
    app.wait(50);
    assert!(app.sheet().is_some(), "and ⌘⇧S");
}

/// On a day page Share sits right of the week strip, never over it, at any width (the strip
/// gives way to the date when the window's too narrow for it).
#[gpui_kit::test]
fn share_keeps_clear_of_the_week_strip(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let mut app = launch(cx, &pile);
    for width in (560..=1600).step_by(20) {
        app.visual()
            .simulate_resize(gpui_kit::size(gpui_kit::px(width as f32), gpui_kit::px(600.)));
        app.wait(50);
        let share = app
            .visual()
            .debug_bounds("share-button")
            .unwrap_or_else(|| panic!("Share on a day page {width} wide"));
        if let Some(week) = app.visual().debug_bounds("week") {
            assert!(
                week.right() + gpui_kit::px(8.) <= share.left(),
                "{week:?} clear of {share:?} in a window {width} wide"
            );
        }
    }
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
fn share_is_in_the_title_bar_on_notes_days_and_stems(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let today = day_of(&now());
    std::fs::write(pile.day_page(today), "x\n").unwrap();
    let stem = pile.days().join(format!("{today}.work.md"));
    std::fs::write(&stem, "Standup.\n").unwrap();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    assert!(app.drawn("share-button"), "on a day page");
    app.show(Shown::File(stem));
    assert!(app.drawn("share-button"), "on a day's stem");
    app.click("share-button");
    assert_eq!(app.read_sheet(|s| s.line()), pile::share::PUBLIC_LINE);
    app.cx.simulate_keystrokes(app.window, "escape");
    app.wait(50);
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

/// Shares into the pile's folder, failing every write while `down`.
struct Flaky {
    folder: pile_share::publish::FolderPublisher,
    down: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Flaky {
    fn check(&self) -> std::io::Result<()> {
        if self.down.load(std::sync::atomic::Ordering::SeqCst) {
            Err(std::io::Error::other("the server is away"))
        } else {
            Ok(())
        }
    }
}

impl pile_share::publish::Publisher for Flaky {
    fn page_url(&self, id: &pile_share::ShareId) -> String {
        self.folder.page_url(id)
    }
    fn put(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.check()?;
        self.folder.put(name, bytes)
    }
    fn get(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.folder.get(name)
    }
    fn list(&self, prefix: &str) -> std::io::Result<Vec<String>> {
        self.folder.list(prefix)
    }
    fn delete(&self, name: &str) -> std::io::Result<()> {
        self.folder.delete(name)
    }
    fn unshare(&self, id: &pile_share::ShareId) -> std::io::Result<()> {
        self.check()?;
        self.folder.unshare(id)
    }
}

/// Shares go through a `Flaky` publisher; returns its switch.
fn flaky(app: &mut App, pile: &PileDir) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    let down = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let place = pile::share::Place {
        publisher: std::sync::Arc::new(Flaky {
            folder: pile_share::publish::FolderPublisher::new(pile::share::folder(pile)),
            down: down.clone(),
        }),
        name: "folder".into(),
        label: "a folder".into(),
    };
    app.cx.update(|cx| pile::share::use_place(place, cx));
    down
}

impl App<'_> {
    /// Starts `f` on the sheet and draws, without letting the publisher run: the popover as it is while the
    /// publisher is held.
    fn start(&mut self, f: impl FnOnce(&mut ShareSheet, &mut gpui_kit::Context<ShareSheet>)) {
        let sheet = self.sheet().expect("the share sheet");
        self.cx.update(|cx| sheet.update(cx, f));
        self.draw();
    }

    fn draw(&mut self) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                let drawn = window.draw(cx);
                drawn.clear(cx)
            })
            .unwrap();
    }

    fn card(&mut self) -> gpui_kit::Bounds<gpui_kit::Pixels> {
        self.draw();
        self.visual()
            .debug_bounds("share-sheet-card")
            .expect("the popover is drawn")
    }

    fn size_of(&mut self, selector: &'static str) -> gpui_kit::Size<gpui_kit::Pixels> {
        self.visual()
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is drawn"))
            .size
    }
}

/// Sharing, shared, updating, asking, unsharing, unshared: one size throughout, the work shown in its button
/// while the publisher has it, "Copied" for a moment, and no "Unshared:" sentence after.
#[gpui_kit::test]
fn the_popover_keeps_one_size_through_every_state(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    note(&pile, "notes/Seeds.md", "Tomatoes.\n");
    let garden = note(&pile, "notes/Garden.md", "See [[Seeds]].\n");
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden));
    app.click("share-button");
    let size = app.card();
    assert_eq!(app.read_sheet(ShareSheet::title), "Share this note");
    let share_button = app.size_of("share-share");
    assert_eq!(app.read_sheet(ShareSheet::status), None, "an empty status line");
    assert!(app.visual().debug_bounds("share-status").is_some(), "kept all the same");

    // Sharing: the button says so with a spinner, the same size, and nothing moves.
    app.start(|s, cx| s.share(cx));
    assert_eq!(
        app.read_sheet(ShareSheet::working),
        Some(pile::share_sheet::Work::Sharing)
    );
    assert_eq!(app.size_of("share-share"), share_button);
    assert_eq!(app.card(), size, "sharing");
    app.wait(50);
    assert!(app.read_sheet(ShareSheet::is_shared));
    assert!(app.read_sheet(ShareSheet::copied), "copied as it's shared");
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Shared · link copied")
    );
    assert!(app.visual().debug_bounds("share-link").is_some());
    assert_eq!(app.card(), size, "shared");
    // Copy flips back; the note gives way to when it was shared.
    app.wait(700);
    assert!(!app.read_sheet(ShareSheet::copied));
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Shared · just now")
    );
    app.click("share-copy");
    assert!(app.read_sheet(ShareSheet::copied));
    assert_eq!(app.card(), size, "copied");

    // Updating.
    let update = app.size_of("share-update");
    app.start(|s, cx| s.share(cx));
    assert_eq!(
        app.read_sheet(ShareSheet::working),
        Some(pile::share_sheet::Work::Updating)
    );
    assert_eq!(app.size_of("share-update"), update);
    assert_eq!(app.card(), size, "updating");
    app.wait(50);
    assert_eq!(app.read_sheet(ShareSheet::status).as_deref(), Some("Updated"));

    // The options stay, saying what's published: a change waits for Update.
    assert_eq!(
        app.read_sheet(ShareSheet::offered),
        Some(vec![("Seeds".to_owned(), false, false)])
    );
    app.click("share-index");
    assert!(app.read_sheet(ShareSheet::changed));
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some("Changed since shared")
    );
    assert_eq!(app.card(), size, "changed");
    app.click("share-update");
    assert!(!app.read_sheet(ShareSheet::changed), "Update takes it");
    assert!(app.read_sheet(ShareSheet::listed));

    // Unshare asks in the button row; Cancel puts it back.
    app.click("share-unshare");
    assert!(app.read_sheet(ShareSheet::confirming));
    assert_eq!(
        app.read_sheet(ShareSheet::status).as_deref(),
        Some(pile::share_sheet::UNSHARE_ASK)
    );
    assert_eq!(app.card(), size, "asking");
    app.click("share-unshare-no");
    assert!(!app.read_sheet(ShareSheet::confirming));
    assert!(app.read_sheet(ShareSheet::is_shared));

    // Unsharing, then the not-shared popover straight away.
    app.click("share-unshare");
    app.start(|s, cx| s.unshare(cx));
    assert_eq!(
        app.read_sheet(ShareSheet::working),
        Some(pile::share_sheet::Work::Unsharing)
    );
    assert!(app.visual().debug_bounds("share-unshare").is_some());
    assert_eq!(app.card(), size, "unsharing");
    app.wait(50);
    assert!(!app.read_sheet(ShareSheet::is_shared));
    assert_eq!(app.read_sheet(ShareSheet::status).as_deref(), Some("Unshared"));
    assert!(app.visual().debug_bounds("share-share").is_some());
    assert_eq!(app.card(), size, "unshared");
    app.wait(700);
    assert_eq!(app.read_sheet(ShareSheet::status), None, "only for a moment");
}

/// A failure says so in the status line, in red, with Try again, and the popover keeps its size.
#[gpui_kit::test]
fn a_failed_share_offers_try_again(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    let down = flaky(&mut app, &pile);
    down.store(true, std::sync::atomic::Ordering::SeqCst);
    app.show(Shown::File(garden));
    app.click("share-button");
    let size = app.card();
    app.click("share-share");
    let status = app.read_sheet(ShareSheet::status).unwrap_or_default();
    assert!(status.starts_with("Couldn't share: the server is away"), "{status}");
    assert!(!app.read_sheet(ShareSheet::is_shared));
    assert!(app.visual().debug_bounds("share-retry").is_some());
    assert_eq!(app.card(), size);

    down.store(false, std::sync::atomic::Ordering::SeqCst);
    app.click("share-retry");
    assert!(app.read_sheet(ShareSheet::is_shared), "Try again shared it");
    assert!(app.visual().debug_bounds("share-retry").is_none());
}

/// ↩ does the main thing, ⇥ / ⇧⇥ move along, ⌘C copies the link, Esc closes.
#[gpui_kit::test]
fn the_popover_works_from_the_keyboard(cx: &mut TestAppContext) {
    use pile::share_sheet::Control;
    let (_dir, pile) = disk();
    let garden = note(&pile, "notes/Garden.md", "Beans.\n");
    let mut app = launch(cx, &pile);
    app.show(Shown::File(garden));
    app.cx.simulate_keystrokes(app.window, "cmd-shift-s");
    app.wait(50);
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::Share);
    app.cx.simulate_keystrokes(app.window, "tab");
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::Index, "round to the start");
    app.cx.simulate_keystrokes(app.window, "enter");
    assert!(app.read_sheet(ShareSheet::listed), "↩ ticks what's in focus");
    app.cx.simulate_keystrokes(app.window, "shift-tab");
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::Share);
    app.cx.simulate_keystrokes(app.window, "enter");
    app.wait(50);
    assert!(app.read_sheet(ShareSheet::is_shared), "↩ shares");
    let url = app.read_sheet(|s| s.url().map(str::to_owned)).unwrap();

    app.cx
        .write_to_clipboard(gpui_kit::ClipboardItem::new_string("x".into()));
    app.cx.simulate_keystrokes(app.window, "cmd-c");
    assert_eq!(
        app.cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some(url.as_str())
    );
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::Copy);
    app.cx.simulate_keystrokes(app.window, "tab tab tab");
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::Unshare);
    app.cx.simulate_keystrokes(app.window, "enter");
    assert!(app.read_sheet(ShareSheet::confirming));
    assert_eq!(app.read_sheet(ShareSheet::focused), Control::ConfirmUnshare);
    app.cx.simulate_keystrokes(app.window, "shift-tab enter");
    assert!(!app.read_sheet(ShareSheet::confirming), "Cancel from the keyboard");
    assert!(app.read_sheet(ShareSheet::is_shared));

    app.cx.simulate_keystrokes(app.window, "escape");
    app.wait(50);
    assert!(app.sheet().is_none());
}

/// The popover is as tall as the note needs: shortest with nothing to offer, taller with linked notes, and no
/// taller past four of them (the rest scroll).
#[gpui_kit::test]
fn the_popover_is_as_tall_as_the_note_needs(cx: &mut TestAppContext) {
    let (_dir, pile) = disk();
    let alone = note(&pile, "notes/Alone.md", "Nothing linked.\n");
    let two = note(&pile, "notes/Two.md", "[[A]] and [[B]].\n");
    let links: String = (0..10).map(|i| format!("[[N{i}]] ")).collect();
    let ten = note(&pile, "notes/Ten.md", &format!("{links}\n"));
    let names = ["A".to_owned(), "B".to_owned()]
        .into_iter()
        .chain((0..10).map(|i| format!("N{i}")));
    for name in names {
        note(&pile, &format!("notes/{name}.md"), "x\n");
    }
    let mut app = launch(cx, &pile);
    let height = |app: &mut App, path: &PathBuf| {
        app.show(Shown::File(path.clone()));
        app.click("share-button");
        let card = app.card();
        app.cx.simulate_keystrokes(app.window, "escape");
        app.wait(50);
        card.size.height
    };
    let (none, some, many) = (
        height(&mut app, &alone),
        height(&mut app, &two),
        height(&mut app, &ten),
    );
    assert!(none < some, "{none:?} < {some:?}");
    assert!(some < many, "{some:?} < {many:?}");
    let row = gpui_kit::px(22. + 2.);
    assert!(
        many - some < row * 3.,
        "four and a half rows show, the rest scroll: {some:?} → {many:?}"
    );
}
