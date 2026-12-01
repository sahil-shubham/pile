//! In-app updates on the Mac (`pile_update`). Once a day while pile is in front, and whenever
//! pile → Check for Updates… asks, pile fetches pile.quest's `latest.json`: one plain GET with no
//! identifiers. A newer release is downloaded, verified (its SHA-256, and pile's minisign
//! signature) and staged beside this pile.app in the background; the window in front then says so
//! quietly, as its notice ("pile 0.2.0 is ready — restart to update"), and pile → Restart to
//! Update appears. The new pile.app goes in as pile quits, however it quits: two renames on the
//! same disk. Restart to Update quits as ⌘Q does, every page saving on the way out, and starts the
//! new one. A copy that can't replace itself where it is (translocated, on a disk image, in a
//! folder it can't write to) says the release is out and offers pile.quest instead.
//!
//! Settings → Updates turns the daily check off (`update.check` in `.pile/settings.json`) and
//! shows this build, `pile 0.1.0 (1a2b3c4)`, which pile → About pile shows too. Only a release
//! checks (`pile_update::RELEASE`); another build checks only when `PILE_UPDATE_URL` points it at a
//! server of its own. Failed checks go to the log, and to the notice when asked for by hand.
//!
//! Like `crate::backup`, a look once a minute against the wall clock decides when, since timers
//! only count the time the Mac is awake. The day is counted from the last check this install
//! made, in this run or an earlier one (`Updater::last_check`).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Global, Hsla, Menu, MenuItem, SharedString, actions, div, px,
};
use pile_update::{Outcome, Staged, Updater};

use crate::pad::Lasts;
use crate::settings::Settings;
use crate::style::Style;
use crate::windows;

actions!(
    pile,
    [
        /// pile → About pile: the system's About panel, with this build's version and commit.
        AboutPile,
        /// pile → Check for Updates…: check now, and say what was found.
        CheckForUpdates,
        /// pile → Restart to Update: quit as ⌘Q does, put the new pile in place and start it.
        RestartToUpdate,
        /// pile → Download pile <version>…: pile.quest, for a copy that can't replace itself.
        DownloadUpdate,
    ]
);

/// The first look waits until launch is long over.
const FIRST: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Settings → Updates.
const UPDATES_LINE: &str = "A newer pile downloads in the background, is checked against pile's signature, and goes in when pile next quits.";
const CHECKS_ABOUT: &str = "Once a day while pile is in front: one plain request to pile.quest, with nothing that identifies you or this Mac.";
const NOT_A_RELEASE: &str = "This build doesn't update itself: releases from pile.quest do.";

/// What updating knows: set up by `start`, a default (a build that doesn't update itself) where
/// it never ran (benchmark runs, tests).
#[derive(Default)]
struct Updates {
    /// `None`: this build doesn't update itself (`pile_update::Install::detect`).
    updater: Option<Arc<Updater>>,
    /// Whether the daily check is on (`update.check`), once read.
    on: Option<bool>,
    /// When the last check started, once known.
    last: Option<SystemTime>,
    running: bool,
    /// Asked for by hand: the notice says what the running check finds.
    report: bool,
    /// What earlier runs left is removed before the first check.
    cleaned: bool,
    /// What the last check said when it found nothing newer: up to date, or why it failed.
    said: Option<Result<(), String>>,
    /// A newer pile, once a check finds one.
    found: Option<Found>,
    /// Restart to Update was chosen: the new pile starts once this one has quit.
    restart: bool,
}
impl Global for Updates {}

struct Found {
    version: String,
    /// The release's notes (`CHANGELOG.md`'s section for it), shown in Settings.
    notes: Option<String>,
    how: How,
}

enum How {
    /// Verified and beside this pile.app, ready to go in.
    Staged(Staged),
    /// This copy can't replace itself: the page to download it from.
    Download(String),
}

impl Found {
    /// What the window in front says once it's found.
    fn notice(&self) -> String {
        match self.how {
            How::Staged(_) => format!("pile {} is ready — restart to update", self.version),
            How::Download(_) => {
                format!("pile {} is out — download it from pile.quest", self.version)
            }
        }
    }
}

/// The actions. Called from `crate::init`.
pub fn init(cx: &mut App) {
    cx.on_action(|_: &AboutPile, _| about());
    cx.on_action(|_: &CheckForUpdates, cx| check_now(true, cx));
    cx.on_action(|_: &RestartToUpdate, cx| restart(cx));
    cx.on_action(|_: &DownloadUpdate, cx| download(cx));
}

/// Starts the daily check and the install on quit. The app calls this once, after
/// `windows::init`. Not in benchmark runs, nor in a build that doesn't update itself.
pub fn start(cx: &mut App) {
    if crate::perf::bench_mode() {
        return;
    }
    if let Some(updater) = Updater::new() {
        start_with(updater, cx);
    }
}

/// `start`, with `updater` checking: a test's, against a server of its own.
pub fn start_with(updater: Updater, cx: &mut App) {
    let updater = Arc::new(updater);
    cx.default_global::<Updates>().updater = Some(updater.clone());
    cx.on_app_quit(|cx| {
        // Deferred until every quit handler has run, the pages' among them: what was typed last
        // is saved before pile.app is touched.
        cx.defer(install_on_quit);
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST).await;
        let last = cx
            .background_spawn(async move { updater.last_check() })
            .await;
        cx.update(|cx| {
            let updates = cx.global_mut::<Updates>();
            updates.last = updates.last.max(last);
        });
        loop {
            cx.update(|cx| {
                if due(cx) {
                    check_now(false, cx);
                }
            });
            cx.background_executor().timer(LOOK_EVERY).await;
        }
    })
    .detach();
}

/// The daily check is on, pile is in front, nothing's found or running, and a day has passed since
/// the last check (or the clock went back past it).
fn due(cx: &mut App) -> bool {
    let updates = cx.default_global::<Updates>();
    if updates.running || updates.found.is_some() {
        return false;
    }
    let since = updates
        .last
        .and_then(|last| SystemTime::now().duration_since(last).ok());
    since.is_none_or(|since| since >= EVERY) && checks_on(cx) && in_front(cx)
}

/// Whether the daily check is on, read from the settings the first time it's asked.
fn checks_on(cx: &mut App) -> bool {
    if let Some(on) = cx.default_global::<Updates>().on {
        return on;
    }
    let on = Settings::load(&windows::pile(cx)).update.check;
    cx.global_mut::<Updates>().on = Some(on);
    on
}

/// Settings → Updates' switch: the daily check on or off, remembered.
fn set_checks(on: bool, cx: &mut App) {
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.update.check = on;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
    cx.default_global::<Updates>().on = Some(on);
}

/// Whether one of pile's windows is active, as `crate::sync` tells that pile is in front.
fn in_front(cx: &mut App) -> bool {
    cx.windows().into_iter().any(|window| {
        window
            .update(cx, |_, window, _| window.is_window_active())
            .unwrap_or(false)
    })
}

/// A check on the background executor, one at a time; `report` has the notice say what it finds
/// (pile → Check for Updates…), which is said anyway once a newer pile is found.
fn check_now(report: bool, cx: &mut App) {
    let updates = cx.default_global::<Updates>();
    if let Some(found) = &updates.found {
        if report {
            let notice = found.notice();
            say(notice, Lasts::UntilTyping, true, cx);
        }
        return;
    }
    let Some(updater) = updates.updater.clone() else {
        if report {
            say(NOT_A_RELEASE.into(), Lasts::UntilTyping, true, cx);
        }
        return;
    };
    updates.report |= report;
    let running = std::mem::replace(&mut updates.running, true);
    if report {
        say("Checking for updates…".into(), Lasts::UntilTyping, true, cx);
    }
    if running {
        return;
    }
    let updates = cx.global_mut::<Updates>();
    updates.last = Some(SystemTime::now());
    let clean = !std::mem::replace(&mut updates.cleaned, true);
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move {
                if clean {
                    updater.install.clean_up(&updater.cache);
                }
                updater.check()
            })
            .await;
        cx.update(|cx| finish(result, cx));
    })
    .detach();
}

fn finish(result: Result<Outcome, pile_update::Error>, cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    updates.running = false;
    let report = std::mem::take(&mut updates.report);
    let said = match result {
        Ok(Outcome::Ready {
            version,
            notes,
            staged,
        }) => {
            updates.found = Some(Found {
                version,
                notes,
                how: How::Staged(staged),
            });
            None
        }
        Ok(Outcome::Manual { version, url }) => {
            updates.found = Some(Found {
                version,
                notes: None,
                how: How::Download(url),
            });
            None
        }
        Ok(Outcome::UpToDate) => Some(Ok(())),
        Err(error) => {
            eprintln!("pile: update check failed: {error}");
            Some(Err(error.to_string()))
        }
    };
    if let Some(found) = &updates.found {
        let notice = found.notice();
        crate::set_menus(cx);
        say(notice, Lasts::UntilTyping, report, cx);
    } else if let Some(said) = said {
        let current = updates
            .updater
            .as_ref()
            .map(|updater| updater.current.clone())
            .unwrap_or_default();
        updates.said = Some(said.clone());
        if report {
            match said {
                Ok(()) => say(
                    format!("pile is up to date ({current})"),
                    Lasts::Briefly,
                    true,
                    cx,
                ),
                Err(error) => say(
                    format!("Couldn't check for updates: {error}"),
                    Lasts::UntilTyping,
                    true,
                    cx,
                ),
            }
        }
    }
    cx.refresh_windows();
}

/// pile → Restart to Update: pile quits as ⌘Q quits in a page's window, and the new pile starts
/// once it has (`install_on_quit`). A page that can't be let go of yet holds pile open, saying
/// why, and the restart waits for the quit that follows.
fn restart(cx: &mut App) {
    let staged = cx
        .try_global::<Updates>()
        .and_then(|updates| updates.found.as_ref())
        .is_some_and(|found| matches!(found.how, How::Staged(_)));
    if !staged {
        return;
    }
    cx.global_mut::<Updates>().restart = true;
    let active = cx.active_window();
    let pads = windows::pads(cx);
    let Some(front) = pads
        .iter()
        .find(|w| Some(w.window) == active)
        .or_else(|| pads.first())
        .map(|w| w.window)
    else {
        cx.quit();
        return;
    };
    // Deferred: a menu's action is dispatched inside the window in front, which holds it.
    cx.defer(move |cx| {
        let _ = front.update(cx, |_, window, cx| {
            window.dispatch_action(Box::new(crate::Quit), cx)
        });
    });
}

/// pile → Download pile <version>…: the page to get it from, for a copy that can't replace itself.
fn download(cx: &mut App) {
    let url = cx
        .try_global::<Updates>()
        .and_then(|updates| match &updates.found.as_ref()?.how {
            How::Download(url) => Some(url.clone()),
            How::Staged(_) => None,
        });
    if let Some(url) = url {
        cx.open_url(&url);
    }
}

/// As pile quits, however it quits: the new pile goes in, and starts once this one has exited when
/// Restart to Update asked for it (this one again, if it couldn't go in). Renames on one disk,
/// done in milliseconds; this pile runs on from the old files until it exits.
fn install_on_quit(cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    let restart = std::mem::take(&mut updates.restart);
    let Some(Found {
        how: How::Staged(staged),
        ..
    }) = updates.found.take()
    else {
        return;
    };
    let start = match staged.apply() {
        Ok(start) => start,
        Err(error) => {
            eprintln!("pile: couldn't install the update: {error}");
            match staged {
                Staged::MacBundle { app, .. } => Some(app),
                _ => None,
            }
        }
    };
    if restart
        && let Some(start) = start
        && let Err(error) = pile_update::install::start_after_exit(&start)
    {
        eprintln!("pile: couldn't start pile again: {error}");
    }
}

/// Says `text` as the notice of the window in front, or of the first window when none of pile's
/// is. Unless `asked` for, it doesn't take the place of a notice that's up (a save that failed, a
/// page opened read-only): the menu and Settings say it too.
fn say(text: String, lasts: Lasts, asked: bool, cx: &mut App) {
    let active = cx.active_window();
    let pads = windows::pads(cx);
    if let Some(front) = pads
        .iter()
        .find(|w| Some(w.window) == active)
        .or_else(|| pads.first())
    {
        front.pad.update(cx, |pad, cx| {
            if asked || pad.notice().is_none() {
                pad.say(text, lasts, cx);
            }
        });
    }
}

/// `menus` with pile → Restart to Update (or Download pile <version>…) under Check for Updates…,
/// once a newer pile is found.
pub fn with_found(mut menus: Vec<Menu>, cx: &App) -> Vec<Menu> {
    let Some(found) = cx
        .try_global::<Updates>()
        .and_then(|updates| updates.found.as_ref())
    else {
        return menus;
    };
    let item = match found.how {
        How::Staged(_) => MenuItem::action("Restart to Update", RestartToUpdate),
        How::Download(_) => {
            MenuItem::action(format!("Download pile {}…", found.version), DownloadUpdate)
        }
    };
    let check = |item: &MenuItem| match item {
        MenuItem::Action { action, .. } => action.partial_eq(&CheckForUpdates),
        _ => false,
    };
    if let Some(menu) = menus.iter_mut().find(|menu| menu.items.iter().any(check))
        && let Some(at) = menu.items.iter().position(check)
    {
        menu.items.insert(at + 1, item);
    }
    menus
}

/// `pile 0.1.0 (1a2b3c4)`: this build's version, and the commit it was made from when that's
/// known (a release-profile build's).
pub fn version_line() -> String {
    match pile_update::COMMIT {
        Some(commit) => format!("pile {} ({commit})", pile_update::VERSION),
        None => format!("pile {}", pile_update::VERSION),
    }
}

/// Settings → Updates: the daily check's switch and what it sends, then this build and what the
/// last check found, with what can be done about it, and a newer release's notes.
pub fn settings_section(style: &Style, cx: &mut App) -> AnyElement {
    use crate::settings_page::{
        fact, group, overline, primary, row_item, secondary, section, toggle,
    };
    let p = style.palette;
    let on = checks_on(cx);
    let switch = div()
        .id("update-check")
        .cursor_pointer()
        .child(toggle(on, style))
        .on_click(move |_: &ClickEvent, _, cx| {
            set_checks(!on, cx);
            cx.refresh_windows();
        });
    let updates = cx.global::<Updates>();
    let (under, control): (Option<(SharedString, Hsla)>, Option<AnyElement>) =
        match (&updates.found, &updates.updater) {
            (Some(found), _) => match found.how {
                How::Staged(_) => (
                    Some((found.notice().into(), p.ink)),
                    Some(
                        primary("update-restart", "Restart to Update", style)
                            .on_click(|_: &ClickEvent, _, cx| restart(cx))
                            .into_any_element(),
                    ),
                ),
                How::Download(_) => (
                    Some((
                        format!(
                            "pile {} is out. This copy can't replace itself where it is: move \
                             pile to Applications, or download the new one from pile.quest.",
                            found.version
                        )
                        .into(),
                        p.ink,
                    )),
                    Some(
                        secondary("update-download", "Download…", style)
                            .on_click(|_: &ClickEvent, _, cx| download(cx))
                            .into_any_element(),
                    ),
                ),
            },
            (None, None) => (Some((NOT_A_RELEASE.into(), p.muted)), None),
            (None, Some(_)) => {
                let under = match &updates.said {
                    _ if updates.running => Some(("Checking…".into(), p.muted)),
                    Some(Ok(())) => Some(("Up to date".into(), p.muted)),
                    Some(Err(error)) => Some((format!("Couldn't check: {error}").into(), p.danger)),
                    None => None,
                };
                let check = secondary("update-now", "Check Now", style)
                    .on_click(|_: &ClickEvent, _, cx| check_now(false, cx));
                (under, Some(check.into_any_element()))
            }
        };
    let notes = updates
        .found
        .as_ref()
        .and_then(|found| found.notes.as_deref())
        .map(str::trim)
        .filter(|notes| !notes.is_empty())
        .map(str::to_owned);
    section(style, "Updates", UPDATES_LINE)
        .child(group(
            style,
            vec![
                row_item(
                    style,
                    "Check for updates",
                    Some((CHECKS_ABOUT.into(), p.muted)),
                    Some(switch.into_any_element()),
                )
                .into_any_element(),
                row_item(style, version_line(), under, control).into_any_element(),
            ],
        ))
        .children(notes.map(|notes| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(overline(style, "What's new"))
                .child(fact(style, notes, p.ink))
        }))
        .into_any_element()
}

/// pile → About pile: the system's About panel, with pile's icon and name and `Version 0.1.0
/// (1a2b3c4)` (`version_line`'s; the bundle's own build number is a counter).
fn about() {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    fn string(text: &str) -> Option<Retained<AnyObject>> {
        let text = std::ffi::CString::new(text).ok()?;
        // SAFETY: a NUL-terminated UTF-8 string that lives for the call.
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    let mut options = vec![
        ("ApplicationName", "pile"),
        ("ApplicationVersion", pile_update::VERSION),
    ];
    options.extend(pile_update::COMMIT.map(|commit| ("Version", commit)));
    // SAFETY: AppKit's application and a dictionary of strings (the panel's option keys are these
    // strings), on the main thread, where menu actions run.
    unsafe {
        let dictionary: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
        for (key, value) in options {
            if let (Some(key), Some(value)) = (string(key), string(value)) {
                let _: () = msg_send![&dictionary, setObject: &*value, forKey: &*key];
            }
        }
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![&app, orderFrontStandardAboutPanelWithOptions: &*dictionary];
    }
}
