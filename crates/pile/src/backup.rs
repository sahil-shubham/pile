//! Snapshots while the app runs (`pile_core::backup`), into the folder chosen in pile → Backup
//! Folder… (`backup.folder` in `.pile/settings.json`). With no folder set, nothing happens.
//!
//! When: 60 s after launch, then every hour, once when the day changes, and on quit. A check
//! once a minute against the wall clock decides, rather than a timer set for an hour ahead or for
//! midnight: timers count only the time the Mac is awake, so one set before the lid closes would
//! fire hours late, while the check notices a new day or an hour gone within a minute of waking.
//!
//! Snapshots run on the background executor, one at a time; one asked for while another runs
//! follows it. The UI thread never waits for one, except on quit: the last snapshot finishes
//! before pile exits (it's incremental, usually milliseconds).

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, Global, PathPromptOptions};
use jiff::{SignedDuration, Timestamp, Zoned};
use pile_core::PileDir;
use pile_core::backup::{self, Outcome};
use pile_core::pile::day_of;
use pile_core::time::now;

use crate::settings::{BackupSettings, Settings};
use crate::windows;

/// The first snapshot waits until launch is long over.
const FIRST: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(60);
const EVERY: SignedDuration = SignedDuration::from_hours(1);

/// How the last snapshot went, for the page to show a failure. Absent until the first attempt
/// with a folder set.
pub struct BackupStatus {
    /// When a snapshot last succeeded (wrote one, or found nothing changed since the last).
    pub last: Option<Timestamp>,
    /// Why the last attempt failed (the folder is missing, unwritable…), until one succeeds.
    pub error: Option<String>,
}
impl Global for BackupStatus {}

pub fn status(cx: &App) -> Option<&BackupStatus> {
    cx.try_global()
}

#[derive(Default)]
struct Schedule {
    /// When the last snapshot started, by the clock or by hand.
    started: Option<Zoned>,
    running: bool,
    /// Asked for while one was running: run again when it ends.
    again: bool,
    /// Held while a snapshot runs, so the one on quit waits for one in flight.
    running_lock: Arc<Mutex<()>>,
}
impl Global for Schedule {}

/// Starts the schedule and the snapshot on quit. The app calls this once, after `windows::init`.
/// Not in benchmark runs: they run on a copy of a pile, settings and all, and would back the copy
/// (and the typing the benchmark does into it) up into the real backup folder.
pub fn start(cx: &mut App) {
    if crate::perf::bench_mode() {
        return;
    }
    cx.default_global::<Schedule>();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST).await;
        loop {
            cx.update(|cx| {
                if due(cx) {
                    back_up_now(cx);
                }
            });
            cx.background_executor().timer(CHECK_EVERY).await;
        }
    })
    .detach();
    cx.on_app_quit(|cx| {
        // Deferred until every quit handler has run, the pages' among them: they save what was
        // typed last, and this snapshot should have it.
        cx.defer(back_up_on_quit);
        async {}
    })
    .detach();
}

/// Never run, an hour since the last, or a new day.
fn due(cx: &App) -> bool {
    let Some(started) = &cx.global::<Schedule>().started else {
        return true;
    };
    let now = now();
    day_of(&now) != day_of(started) || now.timestamp().duration_since(started.timestamp()) >= EVERY
}

/// pile → Back Up Now, and the schedule: a snapshot on the background executor, if a folder is
/// set.
pub fn back_up_now(cx: &mut App) {
    let schedule = cx.default_global::<Schedule>();
    schedule.started = Some(now());
    if schedule.running {
        schedule.again = true;
        return;
    }
    schedule.running = true;
    let lock = schedule.running_lock.clone();
    let pile = windows::pile(cx);
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move {
                let _running = lock.lock().unwrap_or_else(PoisonError::into_inner);
                run(&pile)
            })
            .await;
        cx.update(|cx| {
            let schedule = cx.global_mut::<Schedule>();
            schedule.running = false;
            let again = std::mem::take(&mut schedule.again);
            if let Some(result) = result {
                record(result, cx);
            }
            if again {
                back_up_now(cx);
            }
        });
    })
    .detach();
}

/// pile → Backup Folder…: the system's folder picker. The folder chosen is saved and backed up to
/// at once.
pub fn choose_folder(cx: &mut App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Back Up Here".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(folder) = paths.into_iter().next()
        {
            cx.update(|cx| {
                let pile = windows::pile(cx);
                let mut settings = Settings::load(&pile);
                settings.backup = Some(BackupSettings { folder });
                match settings.save(&pile) {
                    Ok(()) => back_up_now(cx),
                    Err(error) => record(
                        Err(io::Error::new(
                            error.kind(),
                            format!("couldn't save the backup folder: {error}"),
                        )),
                        cx,
                    ),
                }
            });
        }
    })
    .detach();
}

/// Runs to completion on the UI thread: the app is quitting, after one in flight if there is one.
fn back_up_on_quit(cx: &mut App) {
    let pile = windows::pile(cx);
    let lock = cx.default_global::<Schedule>().running_lock.clone();
    let _running = lock.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(result) = run(&pile) {
        record(result, cx);
    }
}

/// A snapshot into the folder in the settings, or `None` if there isn't one.
fn run(pile: &PileDir) -> Option<io::Result<Outcome>> {
    let folder = Settings::load(pile).backup?.folder;
    Some(backup::snapshot(pile.root(), &folder, Timestamp::now()))
}

fn record(result: io::Result<Outcome>, cx: &mut App) {
    let status = match result {
        Ok(_) => BackupStatus {
            last: Some(Timestamp::now()),
            error: None,
        },
        Err(error) => {
            eprintln!("pile: backup failed: {error}");
            BackupStatus {
                last: status(cx).and_then(|s| s.last),
                error: Some(error.to_string()),
            }
        }
    };
    cx.set_global(status);
}
