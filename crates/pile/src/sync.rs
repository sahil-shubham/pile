//! Syncing this pile with your other devices through a bucket (`pile_sync`, `PLAN-sync.md`
//! Sync 5): when pile comes to the front, every 30 seconds while it stays there, and once as it
//! goes to the back; never while it's in the back. Pile is in front while any of its windows is
//! active (on the iPhone, while the app is). The network runs off the UI thread, one sync at a
//! time; pages open in a window take the new writing in through the window
//! (`Pad::take_in_elsewhere`), others are updated on disk.
//!
//! The connection (bucket, token, encryption key) is kept where `Secrets` says: the Keychain on
//! a device, never in the pile. Settings connects and disconnects (`connect`, `disconnect`);
//! `pile sync …` does the same from a terminal.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::{App, AppContext, Global, Task};
use jiff::Zoned;
use pile_core::PileDir;
use pile_core::time::now;
use pile_sync::Sync;
use pile_sync::connection::{self, Connection};

use crate::windows;

/// The Keychain item a device keeps its connection under: one pile per device for now
/// (`PILE_SYNC_ACCOUNT` names another, for trying sync on a scratch pile without touching it).
fn account() -> String {
    std::env::var("PILE_SYNC_ACCOUNT").unwrap_or_else(|_| "default".into())
}
pub const EVERY: Duration = Duration::from_secs(30);

/// Where this device keeps its connection.
pub trait Secrets: Send + std::marker::Sync {
    fn load(&self) -> io::Result<Option<Connection>>;
    fn save(&self, connection: &Connection) -> io::Result<()>;
    fn forget(&self) -> io::Result<()>;
}

/// The Keychain (macOS and iOS).
pub struct Keychain;

impl Secrets for Keychain {
    fn load(&self) -> io::Result<Option<Connection>> {
        Connection::load(&account())
    }
    fn save(&self, connection: &Connection) -> io::Result<()> {
        connection.save(&account())
    }
    fn forget(&self) -> io::Result<()> {
        Connection::forget(&account())
    }
}

/// Memory only: for tests, which mustn't touch the Keychain.
#[derive(Default)]
pub struct InMemory(Mutex<Option<Connection>>);

impl Secrets for InMemory {
    fn load(&self) -> io::Result<Option<Connection>> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
    fn save(&self, connection: &Connection) -> io::Result<()> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.clone());
        Ok(())
    }
    fn forget(&self) -> io::Result<()> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
        Ok(())
    }
}

/// One sync of `pile` through `connection`, as the device `name` (`pile_sync::Sync`; tests stand
/// in their own).
pub type Run =
    dyn Fn(&PileDir, &Connection, &str) -> io::Result<pile_sync::Report> + Send + std::marker::Sync;

pub struct State {
    secrets: Arc<dyn Secrets>,
    run: Arc<Run>,
    connection: Option<Connection>,
    /// Counts connecting and disconnecting, so a sync that started under an earlier connection
    /// doesn't report on this one.
    connected: u64,
    /// This device's name, for pages it moves aside (`pile_sync::Sync`).
    name: String,
    running: bool,
    /// Another sync was asked for while one ran; it runs next.
    again: bool,
    last: Option<Result<Synced, String>>,
    /// Some window of pile's is active.
    front: bool,
    /// Syncs every 30 seconds while pile is in front; dropped, which stops it, as pile goes to
    /// the back.
    timer: Option<Task<()>>,
}
impl Global for State {}

/// A sync that went through: when it finished, and what it couldn't do
/// (`pile_sync::Report::problems`; the rest went on).
#[derive(Clone, Debug, PartialEq)]
pub struct Synced {
    pub at: Zoned,
    pub problems: Vec<String>,
}

/// What Settings shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    /// Where it syncs (the bucket, or a folder); `None` when this device isn't connected.
    pub place: Option<String>,
    pub running: bool,
    /// The last sync: what it did, or what stopped it.
    pub last: Option<Result<Synced, String>>,
}

/// Starts syncing on this device, with its connection in the Keychain. The app calls this once,
/// after `windows::init`; iOS passes its own name for the device.
pub fn start(name: Option<String>, cx: &mut App) {
    init(name, Arc::new(Keychain), cx);
}

/// Starts syncing with the connection kept in `secrets`, whenever this device is connected (now,
/// or later from Settings).
pub fn init(name: Option<String>, secrets: Arc<dyn Secrets>, cx: &mut App) {
    init_with(name, secrets, Arc::new(run), cx);
}

/// `init`, with `run` doing each sync.
pub fn init_with(name: Option<String>, secrets: Arc<dyn Secrets>, run: Arc<Run>, cx: &mut App) {
    if crate::perf::bench_mode() {
        return;
    }
    let connection = secrets.load().unwrap_or_else(|error| {
        eprintln!("pile sync: {error}");
        None
    });
    cx.set_global(State {
        secrets,
        run,
        connection,
        connected: 0,
        name: name.unwrap_or_else(connection::device_name),
        running: false,
        again: false,
        last: None,
        front: false,
        timer: None,
    });
    // Every window says when it becomes active or stops being active.
    cx.observe_new::<gpui_kit::base::Root>(|_, window, cx| {
        if let Some(window) = window {
            cx.observe_window_activation(window, |_, _, cx| front_changed(cx))
                .detach();
        }
    })
    .detach();
    // A window may be in front before it says so.
    front_changed(cx);
}

/// Looks again at whether pile is in front, once the activations on their way have all arrived:
/// going from one of pile's windows to another arrives as one stopping being active and then the
/// other becoming active, and pile stays in front throughout.
fn front_changed(cx: &mut App) {
    cx.spawn(async move |cx| cx.update(settle_front)).detach();
}

/// Coming to the front syncs and starts the timer; going to the back syncs once more and stops
/// it. Nothing happens while pile stays where it was.
fn settle_front(cx: &mut App) {
    let front = cx.windows().into_iter().any(|w| {
        w.update(cx, |_, window, _| window.is_window_active())
            .unwrap_or(false)
    });
    if cx
        .try_global::<State>()
        .is_none_or(|state| state.front == front)
    {
        return;
    }
    let timer = front.then(|| {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                cx.update(sync_now);
            }
        })
    });
    let state = cx.global_mut::<State>();
    state.front = front;
    state.timer = timer;
    sync_now(cx);
}

pub fn status(cx: &App) -> Status {
    match cx.try_global::<State>() {
        Some(state) => Status {
            place: state.connection.as_ref().map(Connection::place),
            running: state.running,
            last: state.last.clone(),
        },
        None => Status {
            place: None,
            running: false,
            last: None,
        },
    }
}

/// This device's connection as a link another device joins with (it holds the key).
pub fn link(cx: &App) -> Option<String> {
    cx.try_global::<State>()?
        .connection
        .as_ref()
        .map(Connection::link)
}

/// Checks `connection` (a test write, off the UI thread), keeps it, and syncs. The error says
/// what went wrong, for Settings to show; nothing is kept then.
pub fn connect(connection: Connection, cx: &mut App) -> Task<Result<(), String>> {
    let Some(secrets) = cx.try_global::<State>().map(|s| s.secrets.clone()) else {
        return Task::ready(Err("sync isn't running in this app".into()));
    };
    cx.spawn(async move |cx| {
        let checked = connection.clone();
        cx.background_spawn(async move {
            checked
                .check()
                .map_err(|e| format!("The bucket failed pile's test: {e}"))?;
            secrets
                .save(&checked)
                .map_err(|e| format!("Couldn't keep the connection: {e}"))
        })
        .await?;
        cx.update(|cx| {
            keep(Some(connection), cx);
            sync_now(cx);
        });
        Ok(())
    })
}

/// Forgets this device's connection. Nothing in the bucket or the pile changes; syncing stops,
/// and a sync still running says nothing when it ends.
pub fn disconnect(cx: &mut App) -> Result<(), String> {
    let Some(state) = cx.try_global::<State>() else {
        return Ok(());
    };
    state
        .secrets
        .forget()
        .map_err(|e| format!("Couldn't remove the connection: {e}"))?;
    keep(None, cx);
    Ok(())
}

fn keep(connection: Option<Connection>, cx: &mut App) {
    let state = cx.global_mut::<State>();
    state.connection = connection;
    state.connected += 1;
    state.last = None;
}

/// Syncs now (on the background executor) if this device is connected; one at a time, a
/// request during one runs after it (however many came).
pub fn sync_now(cx: &mut App) {
    let Some(state) = cx.try_global::<State>() else {
        return;
    };
    let Some(connection) = state.connection.clone() else {
        return;
    };
    if state.running {
        cx.global_mut::<State>().again = true;
        return;
    }
    let (run, name, connected) = (state.run.clone(), state.name.clone(), state.connected);
    cx.global_mut::<State>().running = true;
    let pile = windows::pile(cx);
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move { run(&pile, &connection, &name) })
            .await;
        cx.update(|cx| {
            let last = match result {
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
                    Ok(Synced {
                        at: now(),
                        problems: report.problems,
                    })
                }
                Err(error) => {
                    eprintln!("pile sync: {error}");
                    Err(error.to_string())
                }
            };
            let state = cx.global_mut::<State>();
            state.running = false;
            if state.connected == connected {
                state.last = Some(last);
            }
            if std::mem::take(&mut state.again) {
                sync_now(cx);
            }
        });
    })
    .detach();
}

fn run(pile: &PileDir, connection: &Connection, name: &str) -> io::Result<pile_sync::Report> {
    let store = connection.store()?;
    let keys = connection.keys()?;
    Sync::new(pile, store.as_ref(), &keys, name).run(&now())
}

/// A link another device wrote into this one's folder (`scripts/ios.sh device --sync`): the file
/// is removed as soon as it's read (it holds the key), then the link is kept. Call after
/// `start`. Whether there was one.
pub fn take_link_file(path: &std::path::Path, cx: &mut App) -> io::Result<bool> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    std::fs::remove_file(path)?;
    let connection = Connection::from_link(&text)?;
    if let Some(state) = cx.try_global::<State>() {
        state.secrets.save(&connection)?;
        keep(Some(connection), cx);
    }
    Ok(true)
}

// ---- `pile sync …` --------------------------------------------------------------------------

const USAGE: &str = "usage: pile sync connect | link | join | now | status | forget\n\
connect   ask for an S3-compatible bucket's details (its endpoint, or a Cloudflare account id for R2; the region; \
the bucket; an access key id and secret), check it, and keep it in the Keychain with a new encryption key\n\
link      print this device's connection, for another device to join with (it holds the key: treat it as a password)\n\
join      connect this device with a link another printed (asked for, not typed after `join`)\n\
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
            let endpoint = ask("Endpoint (https://…), or a Cloudflare account id for R2: ")?;
            let endpoint = if endpoint.contains("://") {
                endpoint
            } else {
                connection::r2_endpoint(&endpoint).map_err(|e| e.to_string())?
            };
            let region = ask_or_blank(&format!(
                "Region (blank for {}): ",
                connection::region_for(&endpoint)
            ))?;
            let bucket = ask("Bucket: ")?;
            let key_id = ask("Access Key ID: ")?;
            let secret = ask_secret("Secret Access Key: ")?;
            let connection = Connection::s3(&endpoint, &region, &bucket, &key_id, &secret)
                .map_err(|e| e.to_string())?;
            check(&connection)?;
            saved(&connection)?;
            println!("Connected. `pile sync link` prints the link your other devices join with.");
            Ok(())
        }
        Some("join") => {
            // A link holds the key and the token: never on a command line, where shell history
            // and process listings keep it.
            if args.len() > 1 {
                return Err(
                    "`pile sync join` asks for the link; don't type it after `join`, where your \
                     shell's history keeps it"
                        .into(),
                );
            }
            let link = ask_secret("link: ")?;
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
            let report =
                run(&pile, &load()?, &connection::device_name()).map_err(|e| e.to_string())?;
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
        .ok_or_else(|| "not connected: `pile sync connect` or `pile sync join`".into())
}

fn check(connection: &Connection) -> Result<(), String> {
    connection
        .check()
        .map_err(|e| format!("The bucket failed pile's test: {e}"))
}

fn ask(prompt: &str) -> Result<String, String> {
    let line = ask_or_blank(prompt)?;
    if line.is_empty() {
        return Err("nothing entered".into());
    }
    Ok(line)
}

fn ask_or_blank(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim().to_owned())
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
