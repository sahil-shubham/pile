//! In-app updates as the app runs them (`pile::update`), from a server of the test's own whose
//! release is signed with a throwaway key (`pile_update::test_support::mac_release`). Once pile
//! has been in front a while it checks by itself: a newer release is downloaded, verified and
//! staged beside the app, the window in front says so quietly, and pile → Restart to Update appears
//! under Check for Updates…. Checking by hand says what it found; turned off in Settings, pile
//! never checks by itself; a copy that can't replace itself is sent to pile.quest.
#![cfg(target_os = "macos")]

use std::fs;
use std::time::Duration;

use gpui_kit::{AppContext as _, Entity, OwnedMenuItem, TestAppContext};
use pile::pad::Pad;
use pile::settings::{Settings, UpdateSettings};
use pile_core::PileDir;
use pile_update::Updater;
use pile_update::test_support::mac_release;

/// Longer than pile waits after launch before its first look.
const LAUNCH_OVER: u64 = 31_000;

struct App<'a> {
    cx: &'a mut TestAppContext,
    pad: Entity<Pad>,
}

/// pile on `pile`, as the binary launches it and in front, updating with `updater`.
fn launch<'a>(cx: &'a mut TestAppContext, pile: &PileDir, updater: Updater) -> App<'a> {
    cx.update(pile::init);
    let pile = pile.clone();
    let main = cx.update(|cx| {
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx)
    });
    cx.update(|cx| pile::update::start_with(updater, cx));
    cx.update(pile::set_menus);
    cx.update_window(main.window, |_, window, _| window.activate_window())
        .unwrap();
    cx.run_until_parked();
    App { cx, pad: main.pad }
}

impl App<'_> {
    fn wait(&mut self, ms: u64) {
        self.cx.executor().advance_clock(Duration::from_millis(ms));
        self.cx.run_until_parked();
    }

    fn notice(&mut self) -> Option<String> {
        self.cx
            .update(|cx| self.pad.read(cx).notice().map(str::to_owned))
    }

    /// The pile menu's items, by name.
    fn pile_menu(&mut self) -> Vec<String> {
        let menus = self.cx.update(|cx| cx.get_menus()).expect("a menu bar");
        menus[0]
            .items
            .iter()
            .filter_map(|item| match item {
                OwnedMenuItem::Action { name, .. } => Some(name.to_string()),
                _ => None,
            })
            .collect()
    }

    /// Chooses `item` in the pile menu, as a click in the menu bar does.
    fn choose(&mut self, item: &str) {
        let menus = self.cx.update(|cx| cx.get_menus()).expect("a menu bar");
        let action = menus[0]
            .items
            .iter()
            .find_map(|i| match i {
                OwnedMenuItem::Action { name, action, .. } if name == item => {
                    Some(action.boxed_clone())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {item} in the pile menu"));
        self.cx.update(|cx| cx.dispatch_action(action.as_ref()));
        self.cx.run_until_parked();
    }
}

/// A new pile in a temporary folder, with paths as the app compares them.
fn new_pile() -> (tempfile::TempDir, PileDir) {
    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
    pile.ensure().unwrap();
    let pile = pile.at(dir.path().canonicalize().unwrap());
    (dir, pile)
}

#[gpui_kit::test]
fn a_newer_release_is_staged_and_said_quietly(cx: &mut TestAppContext) {
    let (_dir, pile) = new_pile();
    let releases = tempfile::tempdir().unwrap();
    let mut app = launch(cx, &pile, mac_release(releases.path(), "0.1.0", "0.2.0"));
    assert_eq!(app.notice(), None, "nothing at launch");
    assert!(!app.pile_menu().contains(&"Restart to Update".to_owned()));

    app.wait(LAUNCH_OVER);
    assert_eq!(
        app.notice().as_deref(),
        Some("pile 0.2.0 is ready — restart to update")
    );
    let menu = app.pile_menu();
    let check = menu.iter().position(|i| i == "Check for Updates…").unwrap();
    assert_eq!(menu[check - 1], "About pile");
    assert_eq!(menu[check + 1], "Restart to Update");
    let apps = releases.path().join("Applications");
    assert_eq!(
        fs::read_to_string(apps.join("pile.app.new/Contents/Resources/marker")).unwrap(),
        "new"
    );
    assert_eq!(
        fs::read_to_string(apps.join("pile.app/Contents/Resources/marker")).unwrap(),
        "old",
        "pile.app is replaced only as pile quits"
    );

    // Quitting, however pile quits, puts the new pile.app in its place.
    app.cx.quit();
    assert_eq!(
        fs::read_to_string(apps.join("pile.app/Contents/Resources/marker")).unwrap(),
        "new"
    );
    assert!(!apps.join("pile.app.new").exists());
}

#[gpui_kit::test]
fn checking_by_hand_says_what_it_found(cx: &mut TestAppContext) {
    let (_dir, pile) = new_pile();
    let releases = tempfile::tempdir().unwrap();
    let mut app = launch(cx, &pile, mac_release(releases.path(), "0.2.0", "0.2.0"));
    app.choose("Check for Updates…");
    assert_eq!(app.notice().as_deref(), Some("pile is up to date (0.2.0)"));
    assert!(!app.pile_menu().contains(&"Restart to Update".to_owned()));
}

#[gpui_kit::test]
fn turned_off_pile_never_checks_by_itself(cx: &mut TestAppContext) {
    let (_dir, pile) = new_pile();
    Settings {
        update: UpdateSettings { check: false },
        ..Default::default()
    }
    .save(&pile)
    .unwrap();
    let releases = tempfile::tempdir().unwrap();
    let updater = mac_release(releases.path(), "0.1.0", "0.2.0");
    let stamp = updater.stamp.clone();
    let mut app = launch(cx, &pile, updater);
    app.wait(LAUNCH_OVER);
    app.wait(10 * 60 * 1000);
    assert_eq!(app.notice(), None);
    assert!(!stamp.exists(), "nothing was asked of the server");

    // By hand it still checks.
    app.choose("Check for Updates…");
    assert_eq!(
        app.notice().as_deref(),
        Some("pile 0.2.0 is ready — restart to update")
    );
}

/// Gives a folder made read-only for a test its permissions back as the test ends, however it
/// ends, so the temporary folder can go.
struct ReadOnly(std::path::PathBuf);

impl ReadOnly {
    fn new(folder: std::path::PathBuf) -> Self {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        ReadOnly(folder)
    }
}

impl Drop for ReadOnly {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
    }
}

#[gpui_kit::test]
fn a_copy_that_cant_replace_itself_is_sent_to_pile_quest(cx: &mut TestAppContext) {
    let (_dir, pile) = new_pile();
    let releases = tempfile::tempdir().unwrap();
    let updater = mac_release(releases.path(), "0.1.0", "0.2.0");
    let page = updater.manifest_url.replace("/releases/latest.json", "/");
    // Applications that pile can't write to, as a translocated app's or a disk image's folder.
    let apps = releases.path().join("Applications");
    let _read_only = ReadOnly::new(apps.clone());
    if updater.install.writable() {
        // As root every folder is writable: nothing to see.
        return;
    }
    let mut app = launch(cx, &pile, updater);
    app.wait(LAUNCH_OVER);
    assert_eq!(
        app.notice().as_deref(),
        Some("pile 0.2.0 is out — download it from pile.quest")
    );
    assert!(!app.pile_menu().contains(&"Restart to Update".to_owned()));
    app.choose("Download pile 0.2.0…");
    assert_eq!(app.cx.opened_url(), Some(page));
    assert!(!apps.join("pile.app.new").exists(), "nothing downloaded");
}
