//! Syncing this pile with your other devices through a bucket (`pile_sync`, `PLAN-sync.md`
//! Sync 5): when pile comes to the front, every 30 seconds while it stays there, and once as it
//! goes to the back; never while it's in the back. Pile is in front while any of its windows is
//! active (on the iPhone, while the app is). The network runs off the UI thread, one sync at a
//! time; pages open in a window take the new writing in through the window
//! (`Pad::take_in_elsewhere`), others are updated on disk. Where the system would stop an app
//! that went to the back (iOS), it's asked to let pile finish the sync it started going there
//! (`keep_running_with`), so writing done just before isn't left only on this device.
//!
//! The connection (bucket, token, encryption key) is kept where `Secrets` says: the Keychain on
//! a device, never in the pile. Settings connects and disconnects (`connect`, `disconnect`) and
//! adds and removes devices (`devices`, `change_connection`); `pile sync …` connects, and adds a
//! device (`invite`), from a terminal.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gpui_kit::{App, AppContext, Global, Task};
use jiff::Zoned;
use pile_core::PileDir;
use pile_core::time::now;
use pile_sync::Sync;
use pile_sync::cloudflare::{self, Cloudflare, Session, SignIn};
use pile_sync::connection::{self, Connection, Kit, Recovery, Unfinished};
use pile_sync::moving;
use pile_sync::phrase;

use crate::windows;

/// The Keychain item a device keeps its connection under: one pile per device for now
/// (`PILE_SYNC_ACCOUNT` names another, for trying sync on a scratch pile without touching it).
pub(crate) fn account() -> String {
    std::env::var("PILE_SYNC_ACCOUNT").unwrap_or_else(|_| "default".into())
}
pub const EVERY: Duration = Duration::from_secs(30);

/// Where this device keeps its connection.
pub trait Secrets: Send + std::marker::Sync {
    fn load(&self) -> io::Result<Option<Connection>>;
    fn save(&self, connection: &Connection) -> io::Result<()>;
    fn forget(&self) -> io::Result<()>;
    /// Changes the connection as it's kept now, not as this process last read it: another
    /// pile on this device (`pile sync invite`) may have changed it since. The connection as
    /// kept; an error if none is, or `change` refused.
    fn update(
        &self,
        change: &mut dyn FnMut(&mut Connection) -> io::Result<()>,
    ) -> io::Result<Connection> {
        let mut connection = self.load()?.ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "this device doesn't sync any more")
        })?;
        change(&mut connection)?;
        self.save(&connection)?;
        Ok(connection)
    }
    /// The recoveries under way on this device (`connection::Recovery`): their tokens'
    /// names, kept before the tokens are made.
    fn recoveries(&self) -> io::Result<Vec<Recovery>>;
    fn keep_recoveries(&self, all: &[Recovery]) -> io::Result<()>;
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
    /// Under the lock every pile process takes (`Connection::update`).
    fn update(
        &self,
        change: &mut dyn FnMut(&mut Connection) -> io::Result<()>,
    ) -> io::Result<Connection> {
        Connection::update(&account(), change)
    }
    fn recoveries(&self) -> io::Result<Vec<Recovery>> {
        Recovery::load_all(&account())
    }
    fn keep_recoveries(&self, all: &[Recovery]) -> io::Result<()> {
        Recovery::save_all(&account(), all)
    }
}

/// Memory only: for tests, which mustn't touch the Keychain.
#[derive(Default)]
pub struct InMemory(Mutex<Option<Connection>>, Mutex<Vec<Recovery>>);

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
    fn recoveries(&self) -> io::Result<Vec<Recovery>> {
        Ok(self.1.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }
    fn keep_recoveries(&self, all: &[Recovery]) -> io::Result<()> {
        *self.1.lock().unwrap_or_else(PoisonError::into_inner) = all.to_vec();
        Ok(())
    }
}

/// One sync of `pile` through `connection`, as the device `name` (`pile_sync::Sync`; tests stand
/// in their own), telling `open` of each page open here as it gains writing
/// (`pile_sync::Sync::on_open`).
pub type Run = dyn Fn(&PileDir, &Connection, &str, &Opened) -> io::Result<pile_sync::Report>
    + Send
    + std::marker::Sync;

/// Told of a page open here that a sync brought writing to, from the sync's thread.
pub type Opened = dyn Fn(&std::path::Path) + std::marker::Sync;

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
    /// Asks the system to keep pile running (`keep_running_with`).
    keep_running: Option<Arc<KeepRunning>>,
    /// The system keeping pile running for the sync it started going to the back: called once
    /// no sync is running or waiting.
    kept: Option<Kept>,
    /// Waiting to hear how the next sync to start goes: how many chunks it sent, or what
    /// stopped it (`sync_reporting`).
    reports: Vec<futures::channel::oneshot::Sender<Result<usize, String>>>,
    /// Told when a fetch of a file another device has ends (`images::Fetcher`).
    fetched: futures::channel::mpsc::UnboundedSender<()>,
    /// What the bucket holds, as last measured (`measure_usage`).
    usage: Option<pile_sync::Usage>,
}

/// Asks the system to keep the app running for a while; what it returns says it's done.
pub type KeepRunning = dyn Fn() -> Kept + Send + std::marker::Sync;
/// Says the app needn't be kept running any more.
pub type Kept = Box<dyn FnOnce() + Send>;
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
    let (fetched, mut fetches) = futures::channel::mpsc::unbounded::<()>();
    cx.set_global(State {
        secrets,
        run,
        connection: connection.clone(),
        connected: 0,
        name: name.unwrap_or_else(connection::device_name),
        running: false,
        again: false,
        last: None,
        front: false,
        timer: None,
        keep_running: None,
        kept: None,
        reports: Vec::new(),
        fetched,
        usage: None,
    });
    install_fetcher(connection, cx);
    // A file fetched for a page shows on every page that wants it.
    cx.spawn(async move |cx| {
        while futures::StreamExt::next(&mut fetches).await.is_some() {
            cx.update(images_changed);
        }
    })
    .detach();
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
    let timer = front.then(|| timer(cx));
    let state = cx.global_mut::<State>();
    state.front = front;
    state.timer = timer;
    // Going to the back: kept running until the sync this starts (and any waiting) is done.
    if !front
        && let Some(keep_running) = state.keep_running.clone()
        && let Some(done) = state.kept.replace(keep_running())
    {
        done();
    }
    sync_now(cx);
    let_go_if_idle(cx);
}

/// What syncs while pile is in front: every 30 seconds through a bucket; through pile's own
/// server, whenever another device publishes (its doorbell rings) and otherwise every 5 minutes,
/// or every 30 seconds while the doorbell is down (`Doorbell::next`). The doorbell is a thread of
/// its own, so its long waits hold no executor; it stops once this is dropped and it next wakes.
fn timer(cx: &mut App) -> Task<()> {
    let store = cx
        .try_global::<State>()
        .and_then(|state| state.connection.as_ref()?.server.as_ref()?.store().ok());
    let Some(store) = store else {
        return cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                cx.update(sync_now);
            }
        });
    };
    let (ring, mut rung) = futures::channel::mpsc::unbounded::<()>();
    std::thread::spawn(move || {
        use pile_protocol::api::Event;
        use pile_sync::server::{Doorbell, Woken};
        let bell = Doorbell::open(&store);
        let mut since = std::time::Instant::now();
        loop {
            match bell.next(since) {
                // Who joined says nothing of what to take in.
                Woken::Event(Event::Added { .. }) => continue,
                _ => {
                    if ring.unbounded_send(()).is_err() {
                        return;
                    }
                    since = std::time::Instant::now();
                }
            }
        }
    });
    cx.spawn(async move |cx| {
        while futures::StreamExt::next(&mut rung).await.is_some() {
            cx.update(sync_now);
        }
    })
}

/// How the system keeps pile running after it goes to the back (iOS: `beginBackgroundTask`):
/// asked as pile goes there, and told it's done once no sync is running or waiting.
pub fn keep_running_with(keep_running: Arc<KeepRunning>, cx: &mut App) {
    if cx.has_global::<State>() {
        cx.global_mut::<State>().keep_running = Some(keep_running);
    }
}

/// Tells the system pile needn't be kept running, unless a sync is running.
fn let_go_if_idle(cx: &mut App) {
    if !cx.has_global::<State>() {
        return;
    }
    let state = cx.global_mut::<State>();
    if !state.running
        && let Some(done) = state.kept.take()
    {
        done();
    }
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

/// This device's connection as a link another device joins with (it holds the key): only for
/// a bucket whose key was entered by hand, which every device shares. A device whose token
/// pile minted hands out no link of its own (it would carry that token): it adds a device
/// instead, which gets a token of its own (`invite`).
pub fn link(cx: &App) -> Option<String> {
    cx.try_global::<State>()?
        .connection
        .as_ref()
        .filter(|c| c.minted.is_none() && c.server.is_none())
        .map(Connection::link)
}

/// This device's connection, if it has one.
pub fn connection(cx: &App) -> Option<Connection> {
    cx.try_global::<State>()?.connection.clone()
}

/// This device's name, as sync gives it (its pages moved aside, its recovery kit).
pub fn device(cx: &App) -> String {
    cx.try_global::<State>()
        .map_or_else(connection::device_name, |state| state.name.clone())
}

/// Notes on this device's connection that its recovery kit was saved and checked, today, here
/// (`Connection::kit`, which links carry from now on), as `change_connection` changes it.
pub fn kit_saved(cx: &mut App, from: &Connection) -> Result<(), String> {
    let kit = Kit {
        saved: now().strftime("%Y-%m-%d").to_string(),
        device: device(cx),
    };
    change_connection(cx, from, |c| c.kit = Some(kit))
}

/// How a connection comes to this device, which says when its token is taken
/// (`Connection::claim`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joining {
    /// Another device's link: its token is taken before anything is kept, so a link works
    /// once even when this device then can't keep it (it can try again; any other device is
    /// refused).
    Link,
    /// This device's own (made by signing in, or entered by hand): kept first, then noted in
    /// the bucket (no other device holds its token), so one that can't be kept leaves the
    /// bucket as it was, for signing in to take back.
    Own,
}

/// Checks `connection` (a test write, off the UI thread), takes its token for this device if
/// pile minted it (a link works once: `Connection::claim`), keeps it, and syncs; `joining`
/// says in which order. The error says what went wrong, for Settings to show; nothing is kept
/// then. Kept, a connection to a Cloudflare account takes in the recoveries on this device
/// that left a token there (`note_recovery`): its own is dropped, the others join its
/// unfinished adds, for Settings → Clean up.
pub fn connect(connection: Connection, joining: Joining, cx: &mut App) -> Task<Result<(), String>> {
    let Some(state) = cx.try_global::<State>() else {
        return Task::ready(Err("sync isn't running in this app".into()));
    };
    let (secrets, name) = (state.secrets.clone(), state.name.clone());
    let writer = windows::pile(cx).writer().to_owned();
    cx.spawn(async move |cx| {
        let checked = connection;
        let kept = cx.background_spawn(async move {
            checked
                .check()
                .map_err(|e| format!("The bucket failed pile's test: {e}"))?;
            let today = now().strftime("%Y-%m-%d").to_string();
            let claim = || {
                checked.claim(&writer, &name, &today).map_err(|e| {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        e.to_string()
                    } else {
                        format!("Couldn't note in the bucket that this device joined: {e}")
                    }
                })
            };
            match joining {
                Joining::Link => {
                    claim()?;
                    secrets.save(&checked).map_err(|e| {
                        let used = if checked.minted.is_some() {
                            " The link is this device's now: try again here. If this device \
                             can't keep it, remove it on the Mac that added it (Settings → \
                             Sync & backup) and add it again for a new link."
                        } else {
                            ""
                        };
                        format!("Couldn't keep the connection: {e}.{used}")
                    })
                }
                Joining::Own => {
                    secrets
                        .save(&checked)
                        .map_err(|e| format!("Couldn't keep the connection: {e}"))?;
                    claim().inspect_err(|_| {
                        if let Err(e) = secrets.forget() {
                            eprintln!("pile: couldn't let go of the connection: {e}");
                        }
                    })
                }
            }?;
            Ok::<_, String>(take_in_recoveries(secrets.as_ref(), checked))
        })
        .await?;
        cx.update(|cx| {
            keep(Some(kept), cx);
            sync_now(cx);
        });
        Ok(())
    })
}

/// `kept`, a connection just kept, with the recoveries this device noted for its Cloudflare
/// account taken in: the one that made its own token dropped, the others' tokens noted as
/// unfinished adds (one may be left in the account). What's kept now; `kept` as it was if
/// that couldn't be.
fn take_in_recoveries(secrets: &dyn Secrets, kept: Connection) -> Connection {
    let Some(minted) = kept.minted.clone() else {
        return kept;
    };
    let pending = match secrets.recoveries() {
        Ok(pending) => pending,
        Err(e) => {
            eprintln!("pile: couldn't read the recoveries under way: {e}");
            return kept;
        }
    };
    let (here, elsewhere): (Vec<Recovery>, Vec<Recovery>) = pending
        .into_iter()
        .partition(|r| r.account == minted.account);
    if here.is_empty() {
        return kept;
    }
    let left: Vec<Unfinished> = here
        .into_iter()
        .filter(|r| r.adding.name != minted.name)
        .map(|r| r.adding)
        .collect();
    let updated = if left.is_empty() {
        Ok(kept.clone())
    } else {
        secrets.update(&mut |c| {
            for adding in &left {
                if !c.unfinished.contains(adding) {
                    c.unfinished.push(adding.clone());
                }
            }
            Ok(())
        })
    };
    match updated {
        Ok(updated) => {
            if let Err(e) = secrets.keep_recoveries(&elsewhere) {
                eprintln!("pile: couldn't drop the recoveries taken in: {e}");
            }
            updated
        }
        Err(e) => {
            eprintln!("pile: couldn't note what a recovery may have left: {e}");
            kept
        }
    }
}

/// Notes a recovery about to make its token (`cloudflare::prepare_recovery`), before
/// Cloudflare is asked, so a token made just as pile quits is known later. An error if it
/// can't be kept: then nothing should be made.
pub fn note_recovery(cx: &App, recovery: &Recovery) -> Result<(), String> {
    let Some(state) = cx.try_global::<State>() else {
        return Err("sync isn't running in this app".into());
    };
    let mut all = state
        .secrets
        .recoveries()
        .map_err(|e| format!("Couldn't note the recovery: {e}"))?;
    all.push(recovery.clone());
    state
        .secrets
        .keep_recoveries(&all)
        .map_err(|e| format!("Couldn't note the recovery: {e}"))
}

/// Drops the note of `recovery`: its token is gone again. One that can't be dropped stays,
/// which only means Clean up is offered for a key that isn't there.
pub fn recovery_done(cx: &App, recovery: &Recovery) {
    let Some(state) = cx.try_global::<State>() else {
        return;
    };
    let dropped = state.secrets.recoveries().and_then(|mut all| {
        all.retain(|r| r != recovery);
        state.secrets.keep_recoveries(&all)
    });
    if let Err(e) = dropped {
        eprintln!("pile: couldn't drop the note of a recovery: {e}");
    }
}

/// Changes this device's kept connection in place (the devices it added), as the Keychain
/// holds it now (`Secrets::update`: what `pile sync invite` wrote meanwhile stays), and here,
/// without starting over: syncing goes on as it was. Only while this device still syncs
/// through `from` (the connection an add or remove started on): an error if it doesn't any
/// more, syncs elsewhere now, or the connection couldn't be kept.
pub fn change_connection(
    cx: &mut App,
    from: &Connection,
    change: impl FnOnce(&mut Connection),
) -> Result<(), String> {
    const ELSEWHERE: &str = "This device doesn't sync through that bucket any more.";
    let Some(state) = cx.try_global::<State>() else {
        return Err("sync isn't running in this app".into());
    };
    if !state
        .connection
        .as_ref()
        .is_some_and(|c| c.same_place(from))
    {
        return Err(ELSEWHERE.into());
    }
    let mut change = Some(change);
    let kept = state
        .secrets
        .update(&mut |c| {
            if !c.same_place(from) {
                return Err(io::Error::other(ELSEWHERE));
            }
            if let Some(change) = change.take() {
                change(c);
            }
            Ok(())
        })
        .map_err(|e| format!("Couldn't keep the connection: {e}"))?;
    cx.global_mut::<State>().connection = Some(kept);
    Ok(())
}

/// The devices syncing through this device's bucket (`pile_sync::devices::list`), off the UI
/// thread; none when this device isn't connected.
pub fn devices(cx: &mut App) -> Task<Result<Vec<pile_sync::devices::Device>, String>> {
    let Some(state) = cx.try_global::<State>() else {
        return Task::ready(Ok(Vec::new()));
    };
    let Some(connection) = state.connection.clone() else {
        return Task::ready(Ok(Vec::new()));
    };
    let name = state.name.clone();
    let pile = windows::pile(cx);
    cx.background_spawn(async move {
        pile_sync::devices::list(&pile, &connection, &name)
            .map_err(|e| format!("Couldn't list the devices: {e}"))
    })
}

// ---- pile's own server ----------------------------------------------------------------------

/// How long adding a device by its QR code waits for it to join, and joining for the device
/// that showed the code to confirm: the invite's lifetime.
pub const INVITE_WAIT: Duration = Duration::from_secs(pile_protocol::invite::LIFETIME as u64);

/// This device's connection to pile's server, if it syncs through one.
fn on_server(cx: &App) -> Result<(Connection, pile_sync::server::ServerStore), String> {
    let connection = connection(cx).ok_or("This device doesn't sync.")?;
    let store = connection
        .server
        .as_ref()
        .ok_or("This device doesn't sync through pile's server.")?
        .store()
        .map_err(|e| e.to_string())?;
    Ok((connection, store))
}

/// What pile's server says of itself (its build, and the bundle it runs), off the UI thread.
pub fn server_hello(cx: &mut App) -> Task<Result<pile_protocol::api::Hello, String>> {
    let store = match on_server(cx) {
        Ok((_, store)) => store,
        Err(e) => return Task::ready(Err(e)),
    };
    cx.background_spawn(async move { store.hello().map_err(|e| format!("pile's server doesn't answer: {e}")) })
}

/// Removes the device `id` from pile's server: it's refused from its next request, and every
/// open device is told.
pub fn remove_from_server(id: &str, cx: &mut App) -> Task<Result<(), String>> {
    let store = match on_server(cx) {
        Ok((_, store)) => store,
        Err(e) => return Task::ready(Err(e)),
    };
    let Some(id) = pile_protocol::device::DeviceId::parse(id) else {
        return Task::ready(Err("That isn't a device of this pile's.".into()));
    };
    cx.background_spawn(async move {
        store.remove(id).map(drop).map_err(|e| format!("Couldn't remove it: {e}"))
    })
}

/// Adding a device to pile's server: its one-time code (for the QR code), and the wait for it
/// to join, which sends the comparison code both devices show (`compare`, with where the
/// person's answer goes: whether they match) and then how it ended (`done`). The wait runs on
/// a thread of its own, as long as the invite lasts, so it never holds an executor.
pub struct Adding {
    pub code: String,
    pub compare: futures::channel::mpsc::UnboundedReceiver<(String, std::sync::mpsc::Sender<bool>)>,
    pub done: futures::channel::oneshot::Receiver<Result<(), String>>,
}

/// Invites the device named `name` to pile's server (`ServerStore::invite`), and waits for it
/// (`ServerStore::confirm`): the key goes to it sealed, once the person says the codes match.
pub fn add_to_server(name: &str, cx: &mut App) -> Task<Result<Adding, String>> {
    let (connection, store) = match on_server(cx) {
        Ok(found) => found,
        Err(e) => return Task::ready(Err(e)),
    };
    let name = name.to_owned();
    cx.background_spawn(async move {
        let keys = connection.keys().map_err(|e| e.to_string())?;
        let master = connection.master().map_err(|e| e.to_string())?;
        let invitation = store.invite(false, &name, &keys).map_err(|e| format!("Couldn't make the invite: {e}"))?;
        let code = invitation.code();
        let (ask, compare) = futures::channel::mpsc::unbounded();
        let (end, done) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let approve = |shown: &str| {
                let (answer, answered) = std::sync::mpsc::channel();
                ask.unbounded_send((shown.to_owned(), answer)).is_ok() && answered.recv().unwrap_or(false)
            };
            let added = store.confirm(&invitation, Some(&master), INVITE_WAIT, approve).map(drop).map_err(|e| match e.kind() {
                io::ErrorKind::TimedOut => "Nobody joined within ten minutes: the code has expired. Add the device again.".to_owned(),
                _ => format!("Not added: {e}"),
            });
            end.send(added).ok();
        });
        Ok(Adding { code, compare, done })
    })
}

/// Joining pile's server with the code another device showed (its QR code, or its text):
/// the comparison code to check against the other device's, once it's known, and the join.
pub struct ServerJoin {
    pub compare: futures::channel::oneshot::Receiver<String>,
    pub done: Task<Result<(), String>>,
}

/// Joins pile's server with `code` (`ServerStore::join`, on a thread of its own: it waits as
/// long as the invite lasts): sends the comparison code through `compare`, waits for the device
/// that showed the code to confirm, then keeps the connection with the key it handed over, and
/// syncs (`connect`).
pub fn join_server(code: &str, cx: &mut App) -> Result<ServerJoin, String> {
    let invite = pile_protocol::invite::Invite::parse(code).map_err(|_| "That isn't a code from pile.".to_owned())?;
    if invite.setup() {
        return Err("That's a server's setup code, not another device's.".into());
    }
    let (show, compare) = futures::channel::oneshot::channel();
    let (end, joined) = futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let joining = || {
            let key = pile_protocol::device::DeviceKey::generate().map_err(|e| e.to_string())?;
            let (store, handed) = pile_sync::server::ServerStore::join(&invite, key.clone(), INVITE_WAIT, |code| {
                show.send(code.to_owned()).ok();
            })
            .map_err(|e| match e.kind() {
                io::ErrorKind::TimedOut => "The other device didn't confirm in time. Ask it for a new code.".to_owned(),
                _ => format!("Couldn't join: {e}"),
            })?;
            let master = handed.ok_or("The other device handed over no key.")?;
            Ok::<_, String>(Connection::on_server(store.server(), &key, &master))
        };
        end.send(joining()).ok();
    });
    let done = cx.spawn(async move |cx| {
        let connection = joined.await.map_err(|_| "The join stopped.".to_owned())??;
        cx.update(|cx| connect(connection, Joining::Own, cx)).await
    });
    Ok(ServerJoin { compare, done })
}

// ---- moving between a bucket and pile's server ----------------------------------------------

/// Where pile's server comes from, for a move started in Settings (`pile_sync::moving`).
pub enum MoveFrom {
    /// Put up on Cloudflare in front of the bucket, with this sign-in (`ONTO_SCOPES`) and the
    /// bundle pile.app carries.
    Install { session: Arc<Session>, bundle: Arc<pile_sync::server_bundle::ServerBundle> },
    /// A setup code, or an invite from a device already on the server.
    Code(pile_protocol::invite::Invite),
    /// The server kept from a move this device went back from.
    Again,
}

/// A move or its finish under way: each step as it goes, and how it ended.
pub struct Moving<T> {
    pub steps: futures::channel::mpsc::UnboundedReceiver<(moving::Step, moving::Progress)>,
    pub done: Task<Result<T, String>>,
}

/// Moves this device from the bucket it syncs straight to onto pile's server in front of it:
/// the checks and registering on a thread of their own (a join may wait for another device),
/// then the switch (the bucket kept beside) and a first sync, which says what it sent. A server
/// put up for the move is taken back if the switch fails.
pub fn move_to_server(from: MoveFrom, cx: &mut App) -> Result<Moving<()>, String> {
    let current = connection(cx).ok_or("This device doesn't sync.")?;
    let (tell, steps) = futures::channel::mpsc::unbounded();
    let (end, prepared) = futures::channel::oneshot::channel();
    let told = tell.clone();
    let checking = current.clone();
    std::thread::spawn(move || {
        let mut step = |step, progress| {
            told.unbounded_send((step, progress)).ok();
        };
        let (how, session) = match &from {
            MoveFrom::Install { session, bundle } => (moving::How::Install { session, bundle }, Some(session.clone())),
            MoveFrom::Code(code) => (moving::How::Code { code: code.clone(), wait: INVITE_WAIT }, None),
            MoveFrom::Again => (moving::How::Again, None),
        };
        end.send(moving::prepare(&checking, how, &mut step).map(|prepared| (prepared, session))).ok();
    });
    let done = cx.spawn(async move |cx| {
        use moving::{Progress, Step};
        let (prepared, session) = prepared.await.map_err(|_| "The move stopped.".to_owned())??;
        tell.unbounded_send((Step::Switch, Progress::Started)).ok();
        if let Err(mut why) = cx.update(|cx| switch(&current, prepared.connection.clone(), cx)) {
            if let (Some(installed), Some(session)) = (prepared.installed, session) {
                cx.background_spawn(async move { session.take_back_server(&installed.undo) }).await;
                why.push_str(" pile's server was taken back.");
            }
            tell.unbounded_send((Step::Switch, Progress::Failed(why.clone()))).ok();
            return Err(why);
        }
        let kept = format!("{} is kept beside, its key still working", current.place());
        tell.unbounded_send((Step::Switch, Progress::Done(kept))).ok();
        tell.unbounded_send((Step::FirstSync, Progress::Started)).ok();
        let synced = cx.update(sync_reporting).await;
        let said = match synced {
            Ok(0) => Progress::Done("nothing needed sending: the bucket had everything already".into()),
            Ok(n) => Progress::Done(format!("sent {n} pieces of writing the bucket didn't have yet")),
            Err(e) => Progress::Failed(format!("{e}. Going back to the bucket is one step.")),
        };
        tell.unbounded_send((Step::FirstSync, said)).ok();
        Ok(())
    });
    Ok(Moving { steps, done })
}

/// Goes back from a move: syncs straight to the bucket again (the server kept beside, for moving
/// again), and syncs through it now.
pub fn move_back(cx: &mut App) -> Result<(), String> {
    let current = connection(cx).ok_or("This device doesn't sync.")?;
    let back = moving::back(&current).map_err(|e| e.to_string())?;
    switch(&current, back, cx)?;
    sync_now(cx);
    Ok(())
}

/// What finishing this device's move would delete, and which devices it waits for, off the UI
/// thread.
pub fn finishing(cx: &mut App) -> Task<Result<moving::Finishing, String>> {
    let (Some(current), Some(state)) = (connection(cx), cx.try_global::<State>()) else {
        return Task::ready(Err("This device doesn't sync.".into()));
    };
    let name = state.name.clone();
    let pile = windows::pile(cx);
    cx.background_spawn(async move { moving::finishing(&pile, &current, &name).map_err(|e| e.to_string()) })
}

/// Finishing a move under way: what it's doing, as it goes, and how it ended.
pub struct FinishRun {
    pub said: futures::channel::mpsc::UnboundedReceiver<String>,
    pub done: Task<Result<moving::Finished, String>>,
}

/// Finishes this device's move as `finishing` says (`moving::finish`, with `session` when there
/// are tokens to delete), then drops the bucket connection kept beside.
pub fn finish_move(session: Option<Arc<Session>>, finishing: moving::Finishing, cx: &mut App) -> Result<FinishRun, String> {
    let current = connection(cx).ok_or("This device doesn't sync.")?;
    let (tell, said) = futures::channel::mpsc::unbounded();
    let working = current.clone();
    let done = cx.spawn(async move |cx| {
        let finished = cx
            .background_spawn(async move {
                let mut progress = |said: &str| {
                    tell.unbounded_send(said.to_owned()).ok();
                };
                moving::finish(session.as_deref(), &working, &finishing, &mut progress).map_err(|e| e.to_string())
            })
            .await?;
        cx.update(|cx| switch(&current, finished.connection.clone(), cx)).map_err(|e| {
            format!("The keys are deleted, but this device couldn't drop the bucket's connection ({e}). Finish again.")
        })?;
        Ok(finished)
    });
    Ok(FinishRun { said, done })
}

/// Puts `to` in place of `from` as this device's connection, only while it's still `from`, and
/// syncs through it from now on.
fn switch(from: &Connection, to: Connection, cx: &mut App) -> Result<(), String> {
    let state = cx.try_global::<State>().ok_or("sync isn't running in this app")?;
    let mut to = Some(to);
    let kept = state
        .secrets
        .update(&mut |c| {
            if !c.same_place(from) {
                return Err(io::Error::other("this device's connection changed meanwhile"));
            }
            if let Some(to) = to.take() {
                *c = to;
            }
            Ok(())
        })
        .map_err(|e| format!("Couldn't keep the connection: {e}."))?;
    keep(Some(kept), cx);
    Ok(())
}

/// Syncs now, and says how many chunks that sync sent (or what stopped it): the next sync to
/// start, should one be running.
fn sync_reporting(cx: &mut App) -> Task<Result<usize, String>> {
    let (tell, told) = futures::channel::oneshot::channel();
    match cx.try_global::<State>() {
        Some(state) if state.connection.is_some() => {}
        _ => return Task::ready(Err("This device doesn't sync.".into())),
    }
    cx.global_mut::<State>().reports.push(tell);
    sync_now(cx);
    cx.spawn(async move |_| told.await.unwrap_or_else(|_| Err("The sync stopped.".into())))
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
    state.connection = connection.clone();
    state.connected += 1;
    state.last = None;
    state.usage = None;
    install_fetcher(connection, cx);
    // In front: what syncs follows the connection (a server's doorbell, or the 30 seconds).
    if cx.global::<State>().front {
        let timer = timer(cx);
        cx.global_mut::<State>().timer = Some(timer);
    }
}

/// What this device keeps of the files other devices have: the iPhone what it showed, up to
/// `PHONE_CAP`; the rest everything.
#[cfg(target_os = "ios")]
pub const KEEP: pile_sync::files::Keep = pile_sync::files::Keep::OnView {
    cap: pile_sync::files::PHONE_CAP,
};
#[cfg(not(target_os = "ios"))]
pub const KEEP: pile_sync::files::Keep = pile_sync::files::Keep::Everything;

/// Lets pages bring images other devices have here through `connection` (none: they can't).
fn install_fetcher(connection: Option<Connection>, cx: &mut App) {
    match connection {
        Some(connection) => fetch_through(Box::new(move || Ok((connection.store()?, connection.keys()?))), cx),
        None => *fetcher_slot(cx).lock().unwrap_or_else(PoisonError::into_inner) = None,
    }
}

/// Lets pages bring images other devices have here through the store and keys `open` gives (the
/// connection's; tests stand in their own), keeping what this device keeps (`KEEP`). Each fetch
/// that ends has every open page ask about its images again.
pub fn fetch_through(open: Box<crate::images::Open>, cx: &mut App) {
    let tell = cx.global::<State>().fetched.clone();
    let fetcher = crate::images::Fetcher::new(
        windows::pile(cx),
        open,
        KEEP,
        Box::new(move || {
            // Fails only once nothing listens: pile is quitting.
            tell.unbounded_send(()).ok();
        }),
    );
    *fetcher_slot(cx).lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(fetcher));
}

/// The slot pages' image sources find the fetcher in (`images::Source::with_fetcher`): one per
/// app, there before sync starts, empty while this device doesn't sync.
#[derive(Default)]
struct Fetchers(crate::images::FetcherSlot);
impl Global for Fetchers {}

pub fn fetcher_slot(cx: &mut App) -> crate::images::FetcherSlot {
    cx.default_global::<Fetchers>().0.clone()
}

/// Every open page asks about its images again.
fn images_changed(cx: &mut App) {
    for pad in windows::pads(cx) {
        pad.update(cx, |pad, _, cx| pad.images_changed(cx));
    }
}

/// What the bucket holds, as last measured; `None` until then, or when this device doesn't sync.
pub fn usage(cx: &App) -> Option<pile_sync::Usage> {
    cx.try_global::<State>()?.usage
}

/// Measures what the bucket holds (`pile_sync::usage`) off the UI thread; Settings, which shows
/// it, asks when it opens, and every sync asks after it.
pub fn measure_usage(cx: &mut App) -> Task<()> {
    let Some(state) = cx.try_global::<State>() else {
        return Task::ready(());
    };
    let Some(connection) = state.connection.clone() else {
        return Task::ready(());
    };
    let connected = state.connected;
    cx.spawn(async move |cx| {
        let usage = cx
            .background_spawn(async move { pile_sync::usage(connection.store()?.as_ref()) })
            .await;
        cx.update(|cx| match usage {
            Ok(usage) => {
                let state = cx.global_mut::<State>();
                if state.connected == connected {
                    state.usage = Some(usage);
                    cx.refresh_windows();
                }
            }
            Err(error) => eprintln!("pile sync: couldn't measure the bucket: {error}"),
        });
    })
}

/// Whether `connection`'s bucket is Cloudflare's (R2), whose free tier the usage line names: an
/// R2 endpoint, or a server that's a Worker on Cloudflare.
pub fn on_cloudflare(connection: &Connection) -> bool {
    let host = |url: &str| {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        rest.split(['/', ':']).next().unwrap_or("").to_ascii_lowercase()
    };
    match &connection.server {
        Some(server) => {
            server.account.is_some() || server.bucket.is_some() || host(&server.url).ends_with(".workers.dev")
        }
        None => host(&connection.endpoint).ends_with(".r2.cloudflarestorage.com"),
    }
}

/// Cloudflare's free storage on R2, and where the usage line starts saying replaced files count.
const R2_FREE: u64 = 10_000_000_000;
const R2_NEARLY: u64 = 8_000_000_000;

/// What Settings says the bucket holds: how much, against Cloudflare's free 10 GB on R2, and past
/// 8 GB there, that what's deleted or replaced still takes its space (objects are locked).
pub fn usage_lines(usage: &pile_sync::Usage, cloudflare: bool) -> Vec<String> {
    let used = amount(usage.bytes);
    if !cloudflare {
        return vec![format!("Using {used}")];
    }
    let mut lines = vec![format!("Using {used} of the {} Cloudflare gives free", amount(R2_FREE))];
    if usage.bytes > R2_NEARLY {
        lines.push(
            "Files you delete or replace keep their space for a while: everything in the bucket is locked so it can't be lost."
                .into(),
        );
    }
    lines
}

/// Bytes in decimal units, as Finder and Cloudflare count them: "412 MB", "1.2 GB".
fn amount(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1000 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 999.5 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if value < 9.95 && value.fract() >= 0.05 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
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
    let state = cx.global_mut::<State>();
    state.running = true;
    let reports = std::mem::take(&mut state.reports);
    let pile = windows::pile(cx);
    // Pages open here take what came through their window as it comes: on a first sync, today's
    // page in seconds rather than once the whole pile is here.
    let (opened, mut open) = futures::channel::mpsc::unbounded::<std::path::PathBuf>();
    cx.spawn(async move |cx| {
        while let Some(path) = futures::StreamExt::next(&mut open).await {
            cx.update(|cx| {
                for pad in windows::pads(cx) {
                    if pad.pad.read(cx).path().is_some_and(|shown| shown == path) {
                        pad.update(cx, |pad, window, cx| pad.take_in_elsewhere(window, cx));
                    }
                }
            });
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let result = cx
            .background_spawn(async move {
                // A send fails only once nothing listens: pile is quitting.
                let tell = move |path: &std::path::Path| {
                    opened.unbounded_send(path.to_owned()).ok();
                };
                run(&pile, &connection, &name, &tell)
            })
            .await;
        cx.update(|cx| {
            for report in reports {
                report.send(result.as_ref().map(|r| r.sent).map_err(|e| e.to_string())).ok();
            }
            let mut arrived = false;
            let last = match result {
                Ok(report) => {
                    for problem in &report.problems {
                        eprintln!("pile sync: {problem}");
                    }
                    arrived = !report.files.is_empty();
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
            // Images that came, and those a fetch couldn't get before, show on the open pages.
            // Keeping only what it shows, a sync may have learned of images other devices have
            // that a page couldn't find: it asks again, and fetches them.
            let fetcher = fetcher_slot(cx).lock().unwrap_or_else(PoisonError::into_inner).clone();
            let retried = fetcher.is_some_and(|f| f.retry());
            let learned = matches!(KEEP, pile_sync::files::Keep::OnView { .. }) && last.is_ok();
            if arrived || retried || learned {
                images_changed(cx);
            }
            if last.is_ok() {
                measure_usage(cx).detach();
            }
            let state = cx.global_mut::<State>();
            state.running = false;
            if state.connected == connected {
                state.last = Some(last);
            }
            if std::mem::take(&mut state.again) {
                sync_now(cx);
            }
            let_go_if_idle(cx);
        });
    })
    .detach();
}

fn run(pile: &PileDir, connection: &Connection, name: &str, open: &Opened) -> io::Result<pile_sync::Report> {
    let store = connection.store()?;
    let keys = connection.keys()?;
    Sync::new(pile, store.as_ref(), &keys, name)
        .on_open(open)
        .keep(KEEP)
        .run(&now())
}

/// A link another device wrote into this one's folder (`scripts/ios.sh device --sync`): the file
/// is removed as soon as it's read (it holds the key), then the link connects as one pasted in
/// Settings does (`connect`). Call after `start`. The connecting, if there was a link.
pub fn take_link_file(
    path: &std::path::Path,
    cx: &mut App,
) -> io::Result<Option<Task<Result<(), String>>>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    std::fs::remove_file(path)?;
    let connection = Connection::from_link(&text)?;
    Ok(Some(connect(connection, Joining::Link, cx)))
}

/// How long adding or removing a device waits for the browser to come back from Cloudflare.
pub const CONSENT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// A device was added (`Session::invite`), but its link won't be seen or this device couldn't
/// remember its token (`why`): nothing here could remove it later, so it's removed now, with
/// the consent still open. What to say: `Ok` once it's gone (its `Connection::unfinished`
/// note can go too), `Err` if it may be left (the note stays, for Clean up).
pub fn forget_invite(
    session: &Session,
    from: &Connection,
    invite: &connection::Invite,
    why: &str,
) -> Result<String, String> {
    let account = from.minted.as_ref().map_or("", |m| m.account.as_str());
    match session.remove(account, &invite.token) {
        Ok(()) => Ok(format!(
            "{} wasn't added, and the key made for it is gone again: {why}",
            invite.device
        )),
        Err(e) => Err(cloudflare::Failure::LeftBehind {
            name: invite.name.clone(),
            why: format!(
                "{} wasn't added ({why}), and its key couldn't be removed ({e}).",
                invite.device
            ),
        }
        .to_string()),
    }
}

/// Drops this device's note of adding the key `name` (`Connection::unfinished`): the add
/// finished, or what it made is gone. A note that can't be dropped stays, which only means
/// Clean up is offered for a key that isn't there.
pub fn finished_adding(cx: &mut App, from: &Connection, name: &str) {
    let noted = cx
        .try_global::<State>()
        .and_then(|s| s.connection.as_ref())
        .is_some_and(|c| c.unfinished.iter().any(|u| u.name == name));
    if noted
        && let Err(e) = change_connection(cx, from, |c| c.unfinished.retain(|u| u.name != name))
    {
        eprintln!("pile: couldn't drop the note of adding {name}: {e}");
    }
}

// ---- `pile sync …` --------------------------------------------------------------------------

pub const USAGE: &str = "usage: pile sync connect | invite <device> | link | kit | join | now | status | forget | server …\n\
connect   ask for an S3-compatible bucket's details (its endpoint, or a Cloudflare account id for R2; the region; \
the bucket; an access key id and secret), or a folder (file:///…, as links take), and its recovery words if it \
already holds a pile; check it, and keep it in the Keychain (with a new encryption key for an empty one)\n\
invite    add the device named <device>: on a bucket pile made with Cloudflare, ask Cloudflare (in your browser) for \
a key for that device alone and print its link, which works once; on a bucket entered by hand, print this device's \
link (it holds the key: treat it as a password)\n\
link      print this device's connection, for another device to join with, on a bucket entered by hand\n\
kit       print the 24 recovery words that open this pile's bucket if every device is lost, and where the bucket is\n\
join      connect this device with a link another printed (asked for, not typed after `join`)\n\
now       sync this pile once and say what happened\n\
status    say whether this device is connected, and where to\n\
forget    remove this device's connection (nothing in the bucket or the pile changes)\n\
server    sync through pile's own server instead (a proof of concept): `pile sync server` says how";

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
            if let Some(kept) = Connection::load(&account()).map_err(|e| e.to_string())?
                && kept.moving.is_some()
            {
                return Err(
                    "this device is moving between its bucket and pile's server: finish or go back first \
                     (`pile sync server move --finish` or `--rollback`), so neither connection is lost"
                        .into(),
                );
            }
            let endpoint = ask("Endpoint (https://…, or file:///… for a folder), or a Cloudflare account id for R2: ")?;
            let folder = endpoint.trim().starts_with("file://");
            let connection = if folder {
                Connection::folder(&endpoint).map_err(|e| e.to_string())?
            } else {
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
                Connection::s3(&endpoint, &region, &bucket, &key_id, &secret)
                    .map_err(|e| e.to_string())?
            };
            let words = ask_secret_or_blank(&format!(
                "Recovery words, if this {} holds your pile already (blank for a new pile): ",
                if folder { "folder" } else { "bucket" }
            ))?;
            let master = if words.trim().is_empty() {
                None
            } else {
                Some(phrase::key(&words).map_err(|e| e.to_string())?)
            };
            let connection = connection
                .take_bucket(
                    master.as_ref(),
                    &connection::device_name(),
                    &now().strftime("%Y-%m-%d").to_string(),
                )
                .map_err(|e| e.to_string())?;
            check(&connection)?;
            saved(&connection)?;
            println!("Connected. `pile sync invite <device>` prints the link a device joins with.");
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
            let pile = PileDir::from_env().map_err(|e| e.to_string())?;
            let today = now().strftime("%Y-%m-%d").to_string();
            // Taken first, as Settings does (`Joining::Link`): used once taken.
            connection
                .claim(pile.writer(), &connection::device_name(), &today)
                .map_err(|e| e.to_string())?;
            saved(&connection).map_err(|e| {
                format!(
                    "{e}. The link is this device's now: `pile sync join` again here with it, or \
                     remove the device on the Mac that added it and add it again for a new link."
                )
            })?;
            println!("Connected to {}.", connection.bucket);
            Ok(())
        }
        Some("link") => {
            let connection = load()?;
            if connection.minted.is_some() {
                return Err(
                    "This device's key is its own (pile made it with Cloudflare), so its link would \
                     hand it out: add the device with `pile sync invite <device>` instead, which \
                     makes that device a key of its own."
                        .into(),
                );
            }
            println!("{}", connection.link());
            Ok(())
        }
        Some("kit") => {
            let connection = load()?;
            let words = connection.words().map_err(|e| e.to_string())?;
            let answer = ask_or_blank(&format!(
                "Show the recovery words for {}? Anyone who sees them and can get into your \
                 Cloudflare account can read your notes. [y/N] ",
                connection.place()
            ))?;
            if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
                return Err("Not shown.".into());
            }
            match &connection.minted {
                Some(minted) => println!(
                    "Cloudflare R2 · account {} · bucket {}",
                    minted.account, connection.bucket
                ),
                None => println!(
                    "{} · region {} · bucket {}",
                    connection.endpoint,
                    connection.region(),
                    connection.bucket
                ),
            }
            print_words(&words);
            eprintln!(
                "Write them on paper and keep it with your important papers: with your Cloudflare \
                 login, they bring your notes back if every device is lost. Never type them \
                 anywhere but pile."
            );
            Ok(())
        }
        Some("invite") => {
            let device = args[1..].join(" ").trim().to_owned();
            if device.is_empty() {
                return Err("`pile sync invite <device>`: the device's name, like iPhone".into());
            }
            let connection = load()?;
            if connection.minted.is_none() {
                eprintln!("{}", cloudflare::Failure::NotMinted);
                println!("{}", connection.link());
                return Ok(());
            }
            // The key's name, checked before Cloudflare is asked.
            let today = now().strftime("%Y-%m-%d").to_string();
            let adding = cloudflare::prepare_invite(&connection, &device, &today)
                .map_err(|e| e.to_string())?;
            let client = Cloudflare::configured().ok_or(
                "This build of pile has no Cloudflare sign-in (it's built with \
                 PILE_CLOUDFLARE_CLIENT_ID), so it can't make the device a key.",
            )?;
            let (sign_in, url) = SignIn::consent(&client).map_err(|e| e.to_string())?;
            eprintln!("Allow pile in your browser to add {device}: {url}");
            let _ = std::process::Command::new("/usr/bin/open")
                .arg(&url)
                .status();
            let session = sign_in
                .finish(&std::sync::atomic::AtomicBool::new(false), CONSENT_TIMEOUT)
                .map_err(|e| e.to_string())?;
            if let Err(e) = session.lock_history(&connection) {
                eprintln!(
                    "The bucket's notes of who joined couldn't be locked ({e}): a link stays used \
                     unless something removes its note."
                );
            }
            let result = cli_invite(&session, &connection, &adding);
            session.revoke();
            println!("{}", result?);
            eprintln!(
                "That's {device}'s link: paste it into Settings there, and only there. It works once."
            );
            Ok(())
        }
        Some("now") => {
            let pile = PileDir::from_env().map_err(|e| e.to_string())?;
            let report = run(&pile, &load()?, &connection::device_name(), &|_| {})
                .map_err(|e| e.to_string())?;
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
                Some(c) if c.server.is_some() => println!("connected: pile's server at {}", c.place()),
                Some(c) => println!("connected: {} at {}", c.bucket, c.endpoint),
                None => println!("not connected"),
            }
            Ok(())
        }
        Some("forget") => Connection::forget(&account()).map_err(|e| e.to_string()),
        Some("server") => crate::sync_server::cli(&args[1..]),
        _ => Err(USAGE.into()),
    }
}

fn load() -> Result<Connection, String> {
    Connection::load(&account())
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "not connected: `pile sync connect` or `pile sync join`".into())
}

/// `pile sync invite`, once Cloudflare said yes: notes the add in the Keychain before the key
/// is made (`Connection::unfinished`, so a key made as pile is stopped is found by Settings →
/// Clean up), makes it, then remembers it in place of the note; each change made to the
/// connection as it's kept then, under the lock the app takes too (`Connection::update`), and
/// only while it's still `from`. The link, or what to say.
fn cli_invite(session: &Session, from: &Connection, adding: &Unfinished) -> Result<String, String> {
    let account = account();
    let same = |c: &Connection| {
        if c.same_place(from) {
            Ok(())
        } else {
            Err(io::Error::other(
                "this device syncs through another bucket now",
            ))
        }
    };
    let unnote = || {
        let _ = Connection::update(&account, |c| {
            same(c)?;
            c.unfinished.retain(|u| u != adding);
            Ok(())
        });
    };
    Connection::update(&account, |c| {
        same(c)?;
        c.unfinished.push(adding.clone());
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    let invited = match session.invite(from, adding) {
        Ok(invited) => invited,
        Err(failure) => {
            // `invite` took back what it made, unless it couldn't make sure: then the note
            // stays for Clean up.
            if !matches!(failure, cloudflare::Failure::LeftBehind { .. }) {
                unnote();
            }
            return Err(failure.to_string());
        }
    };
    let kept = Connection::update(&account, |c| {
        same(c)?;
        c.unfinished.retain(|u| u != adding);
        c.invites.push(invited.invite.clone());
        Ok(())
    });
    match kept {
        Ok(_) => Ok(invited.connection.link()),
        // Not remembered here, so not removable from here: it goes now. The note from before
        // the key was made stays for Clean up if it couldn't.
        Err(e) => {
            let said = forget_invite(session, from, &invited.invite, &e.to_string());
            if said.is_ok() {
                unnote();
            }
            Err(said.unwrap_or_else(|said| said))
        }
    }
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

pub(crate) fn ask_or_blank(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim().to_owned())
}

/// The 24 recovery words, four to a line and numbered, as a kit shows them.
pub(crate) fn print_words(words: &[&str]) {
    for (row, chunk) in words.chunks(4).enumerate() {
        let line: Vec<String> = chunk
            .iter()
            .enumerate()
            .map(|(i, w)| format!("{:>2} {w:<10}", row * 4 + i + 1))
            .collect();
        println!("{}", line.join(" ").trim_end());
    }
}

/// Like `ask`, without echoing what's typed.
pub(crate) fn ask_secret(prompt: &str) -> Result<String, String> {
    let line = ask_secret_or_blank(prompt)?;
    if line.is_empty() {
        return Err("nothing entered".into());
    }
    Ok(line)
}

/// Like `ask_or_blank`, without echoing what's typed.
pub(crate) fn ask_secret_or_blank(prompt: &str) -> Result<String, String> {
    let quiet = std::process::Command::new("/bin/stty")
        .arg("-echo")
        .status()
        .is_ok_and(|s| s.success());
    let answer = ask_or_blank(prompt);
    if quiet {
        let _ = std::process::Command::new("/bin/stty").arg("echo").status();
        println!();
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(bytes: u64) -> pile_sync::Usage {
        pile_sync::Usage { bytes, objects: 1 }
    }

    #[test]
    fn settings_says_what_the_bucket_holds_against_cloudflares_free_ten_gb() {
        assert_eq!(usage_lines(&usage(412_300_000), false), ["Using 412 MB"]);
        assert_eq!(
            usage_lines(&usage(412_300_000), true),
            ["Using 412 MB of the 10 GB Cloudflare gives free"]
        );
        assert_eq!(usage_lines(&usage(1_240_000_000), true)[0], "Using 1.2 GB of the 10 GB Cloudflare gives free");
        let nearly = usage_lines(&usage(8_400_000_000), true);
        assert_eq!(nearly[0], "Using 8.4 GB of the 10 GB Cloudflare gives free");
        assert!(nearly[1].contains("delete or replace"), "{nearly:?}");
        assert_eq!(usage_lines(&usage(8_400_000_000), false).len(), 1, "only Cloudflare's tier is named");
        assert_eq!(usage_lines(&usage(0), false), ["Using 0 bytes"]);
    }

    #[test]
    fn cloudflare_is_an_r2_endpoint_or_a_worker() {
        let r2 = Connection { endpoint: "https://acct.r2.cloudflarestorage.com".into(), ..Connection::default() };
        let b2 = Connection { endpoint: "https://s3.us-west-004.backblazeb2.com".into(), ..Connection::default() };
        let folder = Connection { endpoint: "file:///tmp/bucket".into(), ..Connection::default() };
        assert!(on_cloudflare(&r2));
        assert!(!on_cloudflare(&b2));
        assert!(!on_cloudflare(&folder));
        let key = pile_protocol::device::DeviceKey::from_seed(&[7; 32]);
        assert!(on_cloudflare(&Connection::on_server("https://pile-k3f9.someone.workers.dev", &key, &[5; 32])));
        assert!(!on_cloudflare(&Connection::on_server("https://pile.example.net", &key, &[5; 32])));
    }
}
