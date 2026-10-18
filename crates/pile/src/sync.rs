//! Syncing this pile with your other devices through a bucket (`pile_sync`, `PLAN-sync.md`
//! Sync 5): every 30 seconds while pile is in front, when it comes to the front, and when it
//! goes to the back. The network runs off the UI thread; pages open in a window take the new
//! writing in through the window (`Pad::take_in_elsewhere`), others are updated on disk.
//!
//! The connection (bucket, keys) is in the Keychain: `pile sync connect` makes one,
//! `pile sync link` prints it for another device, `pile sync join <link>` takes one.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::{App, AppContext, Global};
use pile_core::PileDir;
use pile_core::time::now;
use pile_sync::connection::{self, Connection};
use pile_sync::{Keys, Sync};

use crate::windows;

/// The Keychain item a device keeps its connection under: one pile per device for now
/// (`PILE_SYNC_ACCOUNT` names another, for trying sync on a scratch pile without touching it).
fn account() -> String {
    std::env::var("PILE_SYNC_ACCOUNT").unwrap_or_else(|_| "default".into())
}
const EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Schedule {
    running: bool,
    again: bool,
    /// The last sync's outcome, for `last` (`Ok(when)`, or what went wrong).
    last: Option<Result<String, String>>,
    lock: Arc<Mutex<()>>,
}
impl Global for Schedule {}

/// The device's name for pages it moves aside (`pile_sync::Sync`).
struct DeviceName(String);
impl Global for DeviceName {}

/// Starts syncing if this device is connected. The app calls this once, after `windows::init`;
/// iOS passes its own device name.
pub fn start(name: Option<String>, cx: &mut App) {
    if crate::perf::bench_mode() || !connected() {
        return;
    }
    cx.set_global(DeviceName(name.unwrap_or_else(connection::device_name)));
    cx.default_global::<Schedule>();
    cx.spawn(async move |cx| {
        loop {
            cx.update(sync_now);
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// Whether this device has a connection (asked once per call: the Keychain).
pub fn connected() -> bool {
    Connection::load(&account()).ok().flatten().is_some()
}

/// The last sync's outcome: when it finished, or what stopped it.
pub fn last(cx: &App) -> Option<Result<String, String>> {
    cx.try_global::<Schedule>()?.last.clone()
}

/// Syncs now (on the background executor); one at a time, a request during one runs after it.
pub fn sync_now(cx: &mut App) {
    let Some(schedule) = cx.try_global::<Schedule>() else {
        return;
    };
    if schedule.running {
        cx.global_mut::<Schedule>().again = true;
        return;
    }
    let lock = schedule.lock.clone();
    cx.global_mut::<Schedule>().running = true;
    let pile = windows::pile(cx);
    let name = cx.global::<DeviceName>().0.clone();
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move {
                let _one = lock.lock().unwrap_or_else(PoisonError::into_inner);
                run(&pile, &name)
            })
            .await;
        cx.update(|cx| {
            let outcome = match result {
                Ok(report) => {
                    for problem in &report.problems {
                        eprintln!("pile sync: {problem}");
                    }
                    // Pages open here take what came through their window.
                    for pad in windows::pads(cx) {
                        let shown = pad.pad.read(cx).path();
                        if shown.is_some_and(|p| report.open.contains(&p)) {
                            pad.update(cx, |pad, window, cx| pad.take_in_elsewhere(window, cx));
                        }
                    }
                    Ok(now().strftime("%H:%M:%S").to_string())
                }
                Err(error) => {
                    eprintln!("pile sync: {error}");
                    Err(error.to_string())
                }
            };
            let schedule = cx.global_mut::<Schedule>();
            schedule.running = false;
            schedule.last = Some(outcome);
            if std::mem::take(&mut schedule.again) {
                sync_now(cx);
            }
        });
    })
    .detach();
}

fn run(pile: &PileDir, name: &str) -> io::Result<pile_sync::Report> {
    let connection = Connection::load(&account())?
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not connected"))?;
    let store = connection.store()?;
    let keys = connection.keys()?;
    Sync::new(pile, &store, &keys, name).run(&now())
}

/// A link another device wrote into this one's folder (`scripts/ios.sh device --sync`): taken
/// into the Keychain, and the file removed. Whether there was one.
pub fn take_link_file(path: &std::path::Path) -> io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let connection = Connection::from_link(&text)?;
    connection.save(&account())?;
    std::fs::remove_file(path)?;
    Ok(true)
}

// ---- `pile sync …` --------------------------------------------------------------------------

const USAGE: &str = "usage: pile sync connect | link | join <link> | now | status | forget\n\
connect   ask for a bucket's details (Cloudflare R2: account id, bucket, an R2 API token's key id and secret), \
check it, and keep it in the Keychain with a new encryption key\n\
link      print this device's connection, for another device to join with (it holds the key: treat it as a password)\n\
join      connect this device with a link another printed\n\
now       sync this pile once and say what happened\n\
status    say whether this device is connected, and where to\n\
forget    remove this device's connection (nothing in the bucket or the pile changes)";

pub fn cli(args: &[String]) -> i32 {
    match cli_run(args) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

fn cli_run(args: &[String]) -> Result<(), String> {
    let saved = |c: &Connection| c.save(&account()).map_err(|e| e.to_string());
    match args.first().map(String::as_str) {
        Some("connect") => {
            let account = ask("Cloudflare account id: ")?;
            let bucket = ask("R2 bucket: ")?;
            let key_id = ask("R2 API token: Access Key ID: ")?;
            let secret = ask_secret("R2 API token: Secret Access Key: ")?;
            let key = Keys::generate().map_err(|e| e.to_string())?;
            let connection = Connection {
                endpoint: format!("https://{account}.r2.cloudflarestorage.com"),
                bucket,
                key_id,
                secret,
                key: key.iter().map(|b| format!("{b:02x}")).collect(),
            };
            check(&connection)?;
            saved(&connection)?;
            println!("Connected. `pile sync link` prints the link your other devices join with.");
            Ok(())
        }
        Some("join") => {
            let link = match args.get(1) {
                Some(link) => link.clone(),
                None => ask("link: ")?,
            };
            let connection = Connection::from_link(&link).map_err(|e| e.to_string())?;
            check(&connection)?;
            saved(&connection)?;
            println!("Connected to {}.", connection.bucket);
            Ok(())
        }
        Some("link") => {
            let connection = load()?;
            println!("{}", connection.link());
            Ok(())
        }
        Some("now") => {
            let pile = PileDir::from_env().map_err(|e| e.to_string())?;
            let report = run(&pile, &connection::device_name()).map_err(|e| e.to_string())?;
            println!(
                "sent {} chunks; updated {}, made {}, moved aside {}; {} open in a window",
                report.sent,
                report.updated.len(),
                report.made.len(),
                report.moved.len(),
                report.open.len()
            );
            for path in report.made.iter().chain(&report.moved) {
                println!("  {}", path.display());
            }
            for problem in &report.problems {
                eprintln!("  {problem}");
            }
            Ok(())
        }
        Some("status") => {
            match Connection::load(&account()).map_err(|e| e.to_string())? {
                Some(c) => println!("connected: {} at {}", c.bucket, c.endpoint),
                None => println!("not connected"),
            }
            Ok(())
        }
        Some("forget") => Connection::forget(&account()).map_err(|e| e.to_string()),
        _ => Err(USAGE.into()),
    }
}

fn load() -> Result<Connection, String> {
    Connection::load(&account())
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "not connected: `pile sync connect` or `pile sync join <link>`".into())
}

/// Writes and reads back a probe, so a wrong account, bucket or token shows now.
fn check(connection: &Connection) -> Result<(), String> {
    use pile_sync::Store;
    let store = connection.store().map_err(|e| e.to_string())?;
    let name = format!("probe/{}", std::process::id());
    store
        .put_new(&name, b"pile")
        .and_then(|_| store.get(&name))
        .and_then(|got| {
            store.delete(&name)?;
            got.filter(|g| g == b"pile")
                .map(|_| ())
                .ok_or_else(|| io::Error::other("what was written didn't read back"))
        })
        .map_err(|e| format!("The bucket didn't take a test write: {e}"))
}

fn ask(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let line = line.trim().to_owned();
    if line.is_empty() {
        return Err("nothing entered".into());
    }
    Ok(line)
}

/// Like `ask`, without echoing what's typed.
fn ask_secret(prompt: &str) -> Result<String, String> {
    let quiet = std::process::Command::new("/bin/stty")
        .arg("-echo")
        .status()
        .is_ok_and(|s| s.success());
    let answer = ask(prompt);
    if quiet {
        let _ = std::process::Command::new("/bin/stty").arg("echo").status();
        println!();
    }
    answer
}
