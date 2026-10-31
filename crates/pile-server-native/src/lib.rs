//! pile's own server as one ordinary program (`docs/research/sync-server.md` §3, §5.2): the
//! `pile-server` core behind axum, keeping the bucket in a folder on its own disk (`Folder`)
//! or in any S3 bucket that honours `If-None-Match: *` (`S3`, checked at start), with the
//! doorbell in memory (`Hub`) and the device list in the bucket's `s/`, as every build keeps it.
//!
//! A server with no device yet makes a setup code (an invite for the first device, which
//! needs no device to confirm it, good for `SETUP_LIFETIME`); `Options::setup` makes one even
//! when there are devices, for recovery. `pile-server` shows it only on a terminal.
//!
//! Every request and every bucket operation is counted (`Counts`), so the tests can say what
//! a day of syncing costs (`docs/research/sync-server.md`, the request budget).

mod bell;
mod counted;
mod faults;
pub mod folder;
pub mod s3;

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{FromRequestParts, State};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use futures::StreamExt;
use pile_protocol::api::{Code, Event};
use pile_protocol::device::DeviceId;
use pile_protocol::invite::{self, Invite};
use pile_server::gateway::{Route, refusal, route};
use pile_server::registry::{Refused, Setup};
use pile_server::{Bucket, Gateway, LocalControl, Response};

pub use bell::Hub;
pub use counted::{Counted, Counts, Tally};
pub use faults::{Faults, Held};
pub use folder::Folder;
pub use s3::S3;

use faults::Faulty;

/// How long a setup code works.
pub const SETUP_LIFETIME: i64 = 3600;

/// A request's or an object's bytes as axum streams them.
pub struct Body(pub axum::body::Body);

impl pile_server::Body for Body {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        Body(axum::body::Body::from(bytes))
    }

    async fn bytes(self, limit: usize) -> io::Result<Vec<u8>> {
        axum::body::to_bytes(self.0, limit)
            .await
            .map(|b| b.to_vec())
            .map_err(|e| io::Error::other(format!("reading the body: {e}")))
    }
}

/// Where this server keeps the bucket. One type, not a generic: the server's request handler
/// must be `Send`, which only a known bucket lets the compiler see.
pub enum Storage {
    Folder(Folder),
    S3(Box<S3>),
}

impl From<Folder> for Storage {
    fn from(f: Folder) -> Self {
        Storage::Folder(f)
    }
}

impl From<S3> for Storage {
    fn from(s: S3) -> Self {
        Storage::S3(Box::new(s))
    }
}

impl Bucket for Storage {
    type Body = Body;

    fn kind(&self) -> &'static str {
        match self {
            Storage::Folder(b) => b.kind(),
            Storage::S3(b) => b.kind(),
        }
    }

    async fn get(&self, name: &str) -> io::Result<Option<pile_server::Object<Body>>> {
        match self {
            Storage::Folder(b) => b.get(name).await,
            Storage::S3(b) => b.get(name).await,
        }
    }

    async fn put_new(&self, name: &str, body: Body, len: u64, sha256: [u8; 32]) -> Result<pile_server::Put, pile_server::PutError> {
        match self {
            Storage::Folder(b) => b.put_new(name, body, len, sha256).await,
            Storage::S3(b) => b.put_new(name, body, len, sha256).await,
        }
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<pile_server::Page> {
        match self {
            Storage::Folder(b) => b.list(prefix, after, limit).await,
            Storage::S3(b) => b.list(prefix, after, limit).await,
        }
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        match self {
            Storage::Folder(b) => b.delete(name).await,
            Storage::S3(b) => b.delete(name).await,
        }
    }
}

/// The server's clock: the system's, moved by `Clock::advance` in tests.
#[derive(Clone, Default)]
pub struct Clock(Arc<AtomicI64>);

impl Clock {
    pub fn now(&self) -> i64 {
        let system = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        system + self.0.load(Ordering::Relaxed)
    }

    /// Moves the server's time on by `secs`.
    pub fn advance(&self, secs: i64) {
        self.0.fetch_add(secs, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct Options {
    /// Where devices reach this server, for the setup code: `https://…`, or `http://` to this
    /// machine or a Tailscale `*.ts.net` name. `None`: `http://<the address it listens on>`.
    pub url: Option<String>,
    /// Make a setup code even when the server has devices (a device lost, recovering).
    pub setup: bool,
    pub clock: Clock,
    /// What a test makes go wrong inside the server.
    pub faults: Faults,
    /// A setup code's verifier to take, as a Worker takes its `PILE_SETUP` binding, in place of
    /// making a code of its own (a stand-in for Cloudflare running this server as the Worker
    /// Settings uploaded).
    pub setup_given: Option<Setup>,
    /// The bundle's hash it says in `hello`, as a Worker says its `PILE_BUNDLE` (the stand-in).
    pub bundle: Option<String>,
}

type Native = Gateway<Arc<Counted<Faulty<Storage>>>, LocalControl<Arc<Counted<Faulty<Storage>>>, Hub>>;

struct Server {
    gateway: Native,
    hub: Hub,
    counts: Arc<Counts>,
    clock: Clock,
    faults: Faults,
}

/// A server listening.
pub struct Started {
    pub addr: SocketAddr,
    pub url: String,
    pub counts: Arc<Counts>,
    /// The setup code made at start, if one was.
    pub setup: Option<Invite>,
    /// Problems with the server's own notes, said once at start.
    pub problems: Vec<String>,
    pub clock: Clock,
    pub faults: Faults,
}

/// Checks `bucket` keeps what's written first: a name written twice must be refused the second
/// time. Everything pile's server promises (nothing is overwritten, one winner of two racing
/// for an invite) rests on it, and an S3 that ignores `If-None-Match: *` would quietly break it.
/// The probe is removed after.
pub async fn check_write_once<B: Bucket>(bucket: &B) -> io::Result<()> {
    let name = format!("probe/{}", pile_protocol::hex(&pile_protocol::random::<16>()?));
    let first = pile_server::put_note(bucket, &name, b"first".to_vec()).await?;
    let second = pile_server::put_note(bucket, &name, b"second".to_vec()).await;
    bucket.delete(&name).await?;
    match (first, second?) {
        (true, false) => Ok(()),
        (false, _) => Err(io::Error::other(format!("the bucket said a fresh name ({name}) was taken"))),
        (true, true) => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the bucket overwrote an object written with If-None-Match: *: pile's server needs one that writes each name once",
        )),
    }
}

/// Starts serving on `listener` from `bucket`; runs until the runtime stops.
pub async fn start(listener: tokio::net::TcpListener, bucket: Storage, options: Options) -> io::Result<Started> {
    let addr = listener.local_addr()?;
    let url = options.url.unwrap_or_else(|| format!("http://{addr}"));
    if !invite::server_ok(&url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("devices can't be sent to {url}: https://, or http:// to this machine or a *.ts.net name"),
        ));
    }
    if let Storage::S3(s3) = &bucket {
        check_write_once(&**s3).await?;
    }
    let counts = Arc::new(Counts::default());
    let faults = options.faults;
    let bucket = Arc::new(Counted::new(Faulty::new(bucket, faults.clone()), counts.clone()));
    let hub = Hub::new();
    let clock = options.clock;
    let now = clock.now();
    let epoch = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let (control, problems) = LocalControl::load(bucket.clone(), hub.clone(), now, epoch).await?;
    let setup = if let Some(given) = &options.setup_given {
        control.add_setup(given, now).await.map_err(|r| io::Error::other(r.message))?;
        None
    } else if options.setup || !control.has_devices().await {
        let code = Invite::generate(&url, invite::SETUP)?;
        let setup = Setup { id: code.id, verifier: code.verifier(), expires: now + SETUP_LIFETIME };
        control.add_setup(&setup, now).await.map_err(|r| io::Error::other(r.message))?;
        Some(code)
    } else {
        None
    };
    let server = Arc::new(Server {
        gateway: Gateway { bucket, control, build: env!("CARGO_PKG_VERSION"), bundle: options.bundle },
        hub,
        counts: counts.clone(),
        clock: clock.clone(),
        faults: faults.clone(),
    });
    let app = axum::Router::new().fallback(handle).with_state(server);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("pile-server: {e}");
        }
    });
    Ok(Started { addr, url, counts, setup, problems, clock, faults })
}

async fn handle(State(server): State<Arc<Server>>, req: axum::extract::Request) -> axum::response::Response {
    let now = server.clock.now();
    let (mut parts, body) = req.into_parts();
    let target = parts.uri.path_and_query().map_or_else(|| parts.uri.path().to_owned(), |p| p.as_str().to_owned());
    let headers: Vec<(String, String)> = parts
        .headers
        .iter()
        .filter_map(|(n, v)| Some((n.as_str().to_owned(), v.to_str().ok()?.to_owned())))
        .collect();
    let method = parts.method.as_str().to_owned();
    let head = pile_server::Head { method, target, headers };
    let routed = route(&head.method, &head.target);
    server.counts.request(routed.as_ref());
    if routed == Some(Route::Events) {
        // Listening first, then the check: a removal that lands between the two still reaches
        // this socket, which hangs up at once.
        let receiver = server.hub.subscribe();
        let grant = match server.gateway.events(&head, now).await {
            Ok(grant) => grant,
            Err(refused) => return into_axum(refused),
        };
        server.faults.doorbell_checked().await;
        return match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => {
                let counts = server.counts.clone();
                upgrade.on_upgrade(move |socket| ring_to(socket, receiver, grant.device, counts))
            }
            Err(_) => into_axum(refusal::<Body>(&Refused::new(Code::BadRequest, "the doorbell is a WebSocket"), now)),
        };
    }
    let losing = match &routed {
        Some(Route::Put(name)) => server.faults.losing(name),
        _ => None,
    };
    let request = pile_server::Request { method: head.method, target: head.target, headers: head.headers, body: Body(body) };
    let handled = server.gateway.handle(request, now);
    let response = match losing {
        None => handled.await,
        Some(landed) => {
            tokio::select! {
                response = handled => response,
                // The bucket has it: the request is dropped here, as axum drops it when the
                // client goes, and the connection with it.
                _ = landed => return dropped(),
            }
        }
    };
    if response.status == 304 {
        server.counts.unchanged();
    }
    into_axum(response)
}

/// An answer that never arrives: its body fails, so the connection is cut.
fn dropped() -> axum::response::Response {
    let failing = futures::stream::once(async { Err::<axum::body::Bytes, io::Error>(io::Error::other("dropped")) });
    let mut response = axum::response::Response::new(axum::body::Body::from_stream(failing));
    *response.status_mut() = axum::http::StatusCode::INTERNAL_SERVER_ERROR;
    response
}

fn into_axum(response: Response<Body>) -> axum::response::Response {
    let mut builder = axum::response::Response::builder().status(response.status);
    for (name, value) in &response.headers {
        builder = builder.header(*name, value);
    }
    let body = response.body.map_or_else(axum::body::Body::empty, |b| b.0);
    builder.body(body).unwrap_or_else(|_| {
        let mut r = axum::response::Response::new(axum::body::Body::empty());
        *r.status_mut() = axum::http::StatusCode::INTERNAL_SERVER_ERROR;
        r
    })
}

/// One device's doorbell: every event for it, until it hangs up or is removed.
async fn ring_to(mut socket: WebSocket, mut events: tokio::sync::broadcast::Receiver<bell::Signal>, device: DeviceId, counts: Arc<Counts>) {
    loop {
        tokio::select! {
            signal = events.recv() => match signal {
                Ok(bell::Signal::Event(event, except)) => {
                    if except == Some(device) {
                        continue;
                    }
                    let removed = matches!(&event, Event::Removed { device: d, .. } if *d == device.to_string());
                    let text = serde_json::to_string(&event).expect("JSON");
                    if socket.send(Message::Text(text.into())).await.is_err() {
                        return;
                    }
                    counts.delivered();
                    if removed {
                        let _ = socket.send(Message::Close(Some(axum::extract::ws::CloseFrame { code: 4003, reason: "removed".into() }))).await;
                        return;
                    }
                }
                Ok(bell::Signal::HangUp(gone)) if gone == device => {
                    let _ = socket.send(Message::Close(Some(axum::extract::ws::CloseFrame { code: 4003, reason: "removed".into() }))).await;
                    return;
                }
                Ok(bell::Signal::HangUp(_)) => {}
                // Too far behind to say what it missed: it reconnects and syncs.
                Err(_) => return,
            },
            message = socket.next() => match message {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                // Pings are answered by axum; anything else a device says is ignored.
                Some(Ok(_)) => {}
            },
        }
    }
}

/// A server on its own thread and runtime: what the tests and `pile-server` run.
pub struct Running {
    pub started: Started,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Running {
    /// Serves `bucket` on `addr` (`127.0.0.1:0` for any free port).
    pub fn spawn(addr: &str, bucket: impl Into<Storage>, options: Options) -> io::Result<Running> {
        let bucket = bucket.into();
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build()?;
        let std_listener = std::net::TcpListener::bind(addr)?;
        std_listener.set_nonblocking(true)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let thread = std::thread::spawn(move || {
            runtime.block_on(async move {
                let started = async {
                    let listener = tokio::net::TcpListener::from_std(std_listener)?;
                    start(listener, bucket, options).await
                };
                let _ = tx.send(started.await);
                let _ = stopped.await;
            });
            runtime.shutdown_background();
        });
        let started = rx.recv().map_err(|_| io::Error::other("the server didn't start"))??;
        Ok(Running { started, stop: Some(stop), thread: Some(thread) })
    }

    /// A server over the folder `root`.
    pub fn folder(root: &Path, options: Options) -> io::Result<Running> {
        Running::spawn("127.0.0.1:0", Folder::new(root), options)
    }

    pub fn url(&self) -> &str {
        &self.started.url
    }

    pub fn counts(&self) -> Tally {
        self.started.counts.tally()
    }

    /// Stops serving: connections are dropped, as a server that goes away drops them.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.halt();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pile_server::memory::Memory;
    use pile_server::{Object, Page, Put, PutError};

    /// A bucket that ignores `If-None-Match: *`, as some S3 work-alikes do.
    struct Overwrites(Memory);

    impl Bucket for Overwrites {
        type Body = Vec<u8>;
        fn kind(&self) -> &'static str {
            "s3"
        }
        async fn get(&self, name: &str) -> io::Result<Option<Object<Vec<u8>>>> {
            self.0.get(name).await
        }
        async fn put_new(&self, name: &str, body: Vec<u8>, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
            self.0.delete(name).await?;
            self.0.put_new(name, body, len, sha256).await
        }
        async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
            self.0.list(prefix, after, limit).await
        }
        async fn delete(&self, name: &str) -> io::Result<()> {
            self.0.delete(name).await
        }
    }

    #[test]
    fn a_bucket_that_overwrites_is_refused_and_one_that_writes_once_is_taken_and_left_clean() {
        tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async {
            let overwrites = Overwrites(Memory::new());
            let e = check_write_once(&overwrites).await.unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::Unsupported, "{e}");
            assert!(overwrites.0.contents().is_empty(), "the probe is removed");
            let once = Memory::new();
            check_write_once(&once).await.unwrap();
            assert!(once.contents().is_empty(), "the probe is removed");
        });
    }

    #[test]
    fn a_folder_writes_once() {
        let dir = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(check_write_once(&Folder::new(dir.path()))).unwrap();
    }
}
