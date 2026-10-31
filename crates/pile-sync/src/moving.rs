//! Moving a pile that syncs straight to a bucket onto pile's own server in front of that same
//! bucket, going back, and finishing (`docs/research/migration.md`): what `pile sync server
//! move` and Settings → Move to pile's server do, step by step (`Step`).
//!
//! Nothing in the bucket is rewritten: the server is bound to it as it is (on Cloudflare,
//! `Session::install_server_onto`; or one already there, by its setup code), this device joins
//! it with a new device key and the pile's key it has (no words typed), and its sync state,
//! named by that key (`state_tag`), makes the first sync through the server send nothing. The
//! bucket connection stays kept beside the server's (`Connection::moving`), its token working,
//! so going back (`back`) is one step and moving again (`forward`) too, until the move is
//! finished: then (`finish`), once every device that syncs straight to the bucket is on the
//! server (`Finishing::waiting`), the tokens pile made for the bucket are deleted, last, and
//! checked gone.

use std::collections::BTreeSet;
use std::io;
use std::time::{Duration, Instant};

use pile_core::PileDir;
use pile_protocol::device::DeviceKey;
use pile_protocol::invite::Invite;

use crate::cloudflare::{Failure, Installed, Session};
use crate::connection::{Connection, Server, Unfinished, check_store, holds_pile, opens_pile};
use crate::server::ServerStore;
use crate::server_bundle::ServerBundle;
use crate::store::Store;
use crate::{Keys, manifest_prefix};

/// Where this device is in a move between its bucket and pile's server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Straight to a bucket, nothing of a move kept: a move can start.
    Bucket,
    /// On pile's server, the bucket connection kept beside: going back is one step, and
    /// finishing deletes the bucket's old tokens.
    Moved,
    /// Back on the bucket after going back, the server connection kept beside: moving again is
    /// one step.
    Back,
    /// On pile's server with nothing kept: set up there, joined, or the move finished.
    Server,
}

/// Where `connection` is in a move.
pub fn stage(connection: &Connection) -> Stage {
    let kept = connection.moving.as_deref();
    match (&connection.server, kept) {
        (None, Some(kept)) if kept.server.is_some() => Stage::Back,
        (None, _) => Stage::Bucket,
        (Some(_), Some(kept)) if kept.server.is_none() => Stage::Moved,
        (Some(_), _) => Stage::Server,
    }
}

/// A move's steps, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    CheckBucket,
    Install,
    Register,
    CheckServer,
    Switch,
    FirstSync,
}

impl Step {
    pub const ALL: [Step; 6] = [Step::CheckBucket, Step::Install, Step::Register, Step::CheckServer, Step::Switch, Step::FirstSync];

    /// What the step does, as the CLI prints it and Settings shows it.
    pub fn says(self) -> &'static str {
        match self {
            Step::CheckBucket => "Check the bucket holds this pile, and this device's key opens it",
            Step::Install => "Put pile's server in front of the bucket",
            Step::Register => "Add this device to pile's server, with the key it has",
            Step::CheckServer => "Check the server shows the same pile, and writes to that same bucket",
            Step::Switch => "Sync through the server from now on (the bucket's key is kept, for going back)",
            Step::FirstSync => "Sync once through the server",
        }
    }
}

/// How a step went, as it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Started,
    Done(String),
    /// Not needed this time: why.
    Skipped(String),
    Failed(String),
    /// Joining by another device's invite: the six digits to compare with the ones it shows.
    Compare(String),
}

/// Where the server comes from.
pub enum How<'a> {
    /// Put up on Cloudflare in front of the bucket (`Session::install_server_onto`), with the
    /// bundle this pile carries; taken back if the move stops before the switch.
    Install { session: &'a Session, bundle: &'a ServerBundle },
    /// One that's there: its setup code, or an invite from a device already on it (`wait`: how
    /// long for that device to confirm).
    Code { code: Invite, wait: Duration },
    /// The one kept beside after going back (`Stage::Back`).
    Again,
}

/// The connection a move switches to, once its checks passed, and what it put up (to take
/// back should the switch fail).
#[derive(Debug)]
pub struct Prepared {
    pub connection: Connection,
    pub installed: Option<Installed>,
}

fn other(message: impl Into<String>) -> io::Error {
    io::Error::other(message.into())
}

/// The Cloudflare account and bucket of a bucket connection on R2: pile minted its token, or
/// its endpoint is R2's.
pub fn on_cloudflare(bucket: &Connection) -> Option<(String, String)> {
    if bucket.server.is_some() || bucket.bucket.is_empty() {
        return None;
    }
    let account = bucket.minted.as_ref().map(|m| m.account.clone()).or_else(|| {
        bucket.endpoint.strip_prefix("https://")?.strip_suffix(".r2.cloudflarestorage.com").map(str::to_owned)
    })?;
    Some((account, bucket.bucket.clone()))
}

/// Step 1: the bucket this device syncs straight to holds a pile, and this device's key opens
/// it. Reads only.
pub fn check_bucket(bucket: &Connection) -> io::Result<()> {
    if bucket.server.is_some() {
        return Err(other("this device syncs through pile's server already"));
    }
    let (store, keys) = (bucket.store()?, bucket.keys()?);
    if !holds_pile(store.as_ref())? {
        return Err(other(format!("{} holds no pile yet: sync once first", bucket.place())));
    }
    if !opens_pile(store.as_ref(), &keys)? {
        return Err(other(format!("this device's key doesn't open the pile in {}", bucket.place())));
    }
    Ok(())
}

/// Step 3: this device joins the server `code` names, with a new device key: as its first
/// device by a setup code, or by an invite from a device on it (`show` gets the six digits to
/// compare; a key handed over must be this pile's, `master`).
pub fn register(code: &Invite, master: &[u8; 32], wait: Duration, show: impl FnOnce(&str)) -> io::Result<Server> {
    let key = DeviceKey::generate()?;
    if code.setup() {
        let store = ServerStore::setup(code, key.clone())?;
        return Ok(Server::new(store.server(), &key));
    }
    let (store, handed) = ServerStore::join(code, key.clone(), wait, show)?;
    if handed.is_some_and(|handed| &handed != master) {
        return Err(other("the device that invited this one is on another pile: its key isn't this pile's"));
    }
    Ok(Server::new(store.server(), &key))
}

/// Step 4: through `server`, the pile is there and this device's key opens it, writing works
/// as on a bucket (`check_store`), and what the server writes shows up in `bucket`, read
/// straight: it's in front of that same bucket. Writes and removes two probes, nothing else.
pub fn check_server(server: &Server, bucket: &Connection) -> io::Result<()> {
    let keys = bucket.keys()?;
    let through = server.store()?;
    let place = bucket.place();
    if !holds_pile(&through)? {
        return Err(other(format!("pile's server shows no pile: is it in front of {place}?")));
    }
    if !opens_pile(&through, &keys)? {
        return Err(other("the pile pile's server shows isn't this one: this device's key doesn't open it"));
    }
    check_store(&through, &keys).map_err(|e| other(format!("pile's server failed pile's test: {e}")))?;
    if !same_bucket(&through, bucket.store()?.as_ref(), &keys)? {
        return Err(other(format!("pile's server isn't in front of {place}: what it wrote doesn't show up there")));
    }
    Ok(())
}

/// Writes a probe through `through`, reads it from `straight`, and removes it (through
/// `through`) whatever was read: whether both reach the same bucket.
fn same_bucket(through: &dyn Store, straight: &dyn Store, keys: &Keys) -> io::Result<bool> {
    let random: [u8; 32] = pile_protocol::random()?;
    let name = format!("probe/{}", keys.name(&format!("probe/move/{}", pile_protocol::hex(&random))));
    let sealed = keys.seal(&name, &random)?;
    if !through.put_new(&name, &sealed)? {
        return Err(other("pile's server said a new probe's name was taken"));
    }
    let seen = straight.get(&name);
    let removed = through.delete(&name);
    let seen = seen?;
    removed?;
    Ok(seen.as_deref() == Some(&sealed[..]))
}

/// The connection after the move: the server's, with the pile's key and kit, and the bucket
/// connection kept beside. The server remembers where its bucket is, for the recovery kit.
pub fn onto(bucket: Connection, mut server: Server) -> Connection {
    if let Some((account, name)) = on_cloudflare(&bucket) {
        server.bucket.get_or_insert(name);
        server.account.get_or_insert(account);
    }
    Connection {
        key: bucket.key.clone(),
        kit: bucket.kit.clone(),
        server: Some(server),
        moving: Some(Box::new(Connection { moving: None, ..bucket })),
        ..Connection::default()
    }
}

/// Going back: the bucket connection kept beside, in place again, and the server's kept beside
/// it for moving again. Only while moved (`Stage::Moved`).
pub fn back(current: &Connection) -> io::Result<Connection> {
    if stage(current) != Stage::Moved {
        return Err(other("this device isn't moving onto pile's server: there's nothing to go back to"));
    }
    let bucket = current.moving.as_deref().cloned().expect("moved: the bucket is kept");
    let server = Connection { moving: None, ..current.clone() };
    Ok(Connection { kit: bucket.kit.clone().or_else(|| current.kit.clone()), moving: Some(Box::new(server)), ..bucket })
}

/// Checks, then registers if needed, for a move from `current` (steps 1 to 4); each step says
/// how it went through `step`. The connection to switch to; nothing is kept here. A server put
/// up for this move is taken back if a later step fails.
pub fn prepare(current: &Connection, how: How<'_>, step: &mut dyn FnMut(Step, Progress)) -> Result<Prepared, String> {
    fn fail<T>(step: &mut dyn FnMut(Step, Progress), at: Step, why: String) -> Result<T, String> {
        step(at, Progress::Failed(why.clone()));
        Err(why)
    }
    let kept = match (stage(current), &how) {
        (Stage::Bucket, How::Install { .. } | How::Code { .. }) => None,
        (Stage::Back, How::Again) => current.moving.as_deref().and_then(|k| k.server.clone()),
        (Stage::Back, _) => {
            return fail(step, Step::CheckBucket, "this device moved once already and went back: move again, onto the server it kept".into());
        }
        (Stage::Bucket, How::Again) => return fail(step, Step::CheckBucket, "this device has no server kept from a move".into()),
        (Stage::Moved | Stage::Server, _) => return fail(step, Step::CheckBucket, "this device syncs through pile's server already".into()),
    };
    let bucket = Connection { moving: None, ..current.clone() };
    step(Step::CheckBucket, Progress::Started);
    if let Err(e) = check_bucket(&bucket) {
        return fail(step, Step::CheckBucket, e.to_string());
    }
    step(Step::CheckBucket, Progress::Done(format!("{} holds this pile, and this device's key opens it", bucket.place())));
    let master = bucket.master().map_err(|e| e.to_string())?;
    // What to take back should a later step fail: the Worker this move put up.
    let mut installed: Option<(Installed, &Session)> = None;
    let server = match (kept, how) {
        (Some(server), _) => {
            step(Step::Install, Progress::Skipped(format!("the server this device moved to before, at {}", server.url)));
            step(Step::Register, Progress::Skipped("this device is on it already".into()));
            server
        }
        (None, How::Install { session, bundle }) => {
            let Some((account, name)) = on_cloudflare(&bucket) else {
                return fail(
                    step,
                    Step::Install,
                    "this bucket isn't on Cloudflare R2, so pile can't put its server in front of it: set one up there and move with its setup code".into(),
                );
            };
            step(Step::Install, Progress::Started);
            let made = match session.install_server_onto(&account, &name, bundle) {
                Ok(made) => made,
                Err(failure) => return fail(step, Step::Install, failure.to_string()),
            };
            step(Step::Install, Progress::Done(format!("pile's server is up at {}, in front of {name} as it is", made.url)));
            step(Step::Register, Progress::Started);
            let mut server = match register(&made.setup, &master, Duration::ZERO, |_| {}) {
                Ok(server) => server,
                Err(e) => {
                    session.take_back_server(&made.undo);
                    return fail(step, Step::Register, format!("{e}. pile's server was taken back; the bucket is as it was."));
                }
            };
            server.worker = Some(made.name.clone());
            installed = Some((made, session));
            server
        }
        (None, How::Code { code, wait }) => {
            step(Step::Install, Progress::Skipped(format!("pile's server at {} is there already", code.server)));
            step(Step::Register, Progress::Started);
            match register(&code, &master, wait, |shown| step(Step::Register, Progress::Compare(shown.to_owned()))) {
                Ok(server) => server,
                Err(e) => return fail(step, Step::Register, e.to_string()),
            }
        }
        (None, How::Again) => unreachable!("a move again has its server kept"),
    };
    if stage(current) == Stage::Bucket {
        let device = server.device_key().map(|k| k.id().to_string()).unwrap_or_default();
        step(Step::Register, Progress::Done(format!("this device is {device} there, with the pile's key it has")));
    }
    step(Step::CheckServer, Progress::Started);
    if let Err(e) = check_server(&server, &bucket) {
        let said = match &installed {
            Some((made, session)) => {
                session.take_back_server(&made.undo);
                format!("{e}. pile's server was taken back; the bucket is as it was.")
            }
            None => format!("{e}. This device still syncs straight to the bucket."),
        };
        return fail(step, Step::CheckServer, said);
    }
    step(Step::CheckServer, Progress::Done("the same pile, and what it writes lands in the bucket".into()));
    Ok(Prepared { connection: onto(bucket, server), installed: installed.map(|(made, _)| made) })
}

/// How long the bucket may go on taking a token Cloudflare deleted before finishing says so.
pub const REFUSED_WITHIN: Duration = Duration::from_secs(60);

/// A token pile made for the bucket, which finishing the move deletes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OldToken {
    pub id: String,
    /// Its name in Cloudflare: `pile · <device> · <date> · <id>`.
    pub name: String,
    /// The device it's for: this one, or one this device added.
    pub device: String,
    /// This device's own.
    pub own: bool,
}

/// What finishing a move would delete, and what it waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finishing {
    /// The Cloudflare account pile's tokens for the bucket are in; `None` when the bucket's key
    /// was entered by hand: pile didn't make it, and doesn't delete it.
    pub account: Option<String>,
    /// Every token pile made for the bucket on this device: its own, and those of the devices
    /// it added (`Connection::invites`), its own last.
    pub tokens: Vec<OldToken>,
    /// Adds that didn't finish (`Connection::unfinished`): a token by that name may be in the
    /// account, and goes too if it is.
    pub unfinished: Vec<Unfinished>,
    /// Devices that sync straight to the bucket and haven't synced through the server yet, by
    /// name: finishing waits until there are none.
    pub waiting: Vec<String>,
}

/// What finishing the move of `current` (`Stage::Moved`) would delete, and which devices it
/// waits for: every device the bucket knows (`devices::list`, through the bucket connection
/// still kept) but this one must have published through the server, which binds the
/// manifests it publishes under to it (`s/b/<device>.json`, read straight from the bucket),
/// and still be on the server's list. Reads only.
pub fn finishing(pile: &PileDir, current: &Connection, name: &str) -> io::Result<Finishing> {
    if stage(current) != Stage::Moved {
        return Err(other("this device isn't moving onto pile's server: there's no move to finish"));
    }
    let bucket = current.moving.as_deref().expect("moved: the bucket is kept");
    let keys = current.keys()?;
    let server = current.server.as_ref().expect("moved: on the server").store()?;
    let active: BTreeSet<String> =
        server.devices()?.devices.into_iter().filter(|d| d.removed.is_none()).map(|d| d.id).collect();
    let straight = bucket.store()?;
    let mut bound = BTreeSet::new();
    for note in straight.list("s/b/")? {
        let id = note.trim_start_matches("s/b/").trim_end_matches(".json");
        if !active.contains(id) {
            continue;
        }
        let Some(bytes) = straight.get(&note)? else { continue };
        if let Some(prefix) = serde_json::from_slice::<serde_json::Value>(&bytes).ok().and_then(|v| v["prefix"].as_str().map(str::to_owned)) {
            bound.insert(prefix);
        }
    }
    let waiting = crate::devices::list(pile, bucket, name)?
        .into_iter()
        .filter(|d| !d.this)
        .filter_map(|d| {
            let writer = d.writer?;
            (!bound.contains(&manifest_prefix(&keys, &writer))).then_some(d.name)
        })
        .collect();
    let Some(minted) = &bucket.minted else {
        return Ok(Finishing { account: None, tokens: Vec::new(), unfinished: Vec::new(), waiting });
    };
    let mut tokens: Vec<OldToken> = bucket
        .invites
        .iter()
        .map(|i| OldToken { id: i.token.clone(), name: i.name.clone(), device: i.device.clone(), own: false })
        .collect();
    tokens.push(OldToken { id: bucket.key_id.clone(), name: minted.name.clone(), device: name.to_owned(), own: true });
    Ok(Finishing { account: Some(minted.account.clone()), tokens, unfinished: bucket.unfinished.clone(), waiting })
}

/// What finishing did.
#[derive(Debug)]
pub struct Finished {
    /// The connection to keep: the server's, nothing kept beside.
    pub connection: Connection,
    pub deleted: Vec<OldToken>,
    /// Tokens left from adds that didn't finish, found and deleted.
    pub cleaned: usize,
    /// The bucket still took this device's old token `REFUSED_WITHIN` after Cloudflare deleted
    /// it (and stopped listing it): R2 may take a while longer to forget it.
    pub still_taken: bool,
}

/// Finishes the move of `current` as `finishing` says, once nothing waits: deletes the tokens
/// of the devices this one added, any left from an add that didn't finish, then this device's
/// own, last, through `session` (a sign-in with `TOKEN_SCOPES`; none needed when pile made no
/// token); then checks Cloudflare lists none of them and the bucket refuses this device's old
/// token. Tokens pile didn't make are never touched. `progress` hears each step. The
/// connection to keep is in what it returns; on a failure, nothing changes on this device and
/// going back still works (this device's own token goes last).
pub fn finish(session: Option<&Session>, current: &Connection, finishing: &Finishing, progress: &mut dyn FnMut(&str)) -> Result<Finished, Failure> {
    if stage(current) != Stage::Moved {
        return Err(Failure::Api("this device isn't moving onto pile's server: there's no move to finish".into()));
    }
    if !finishing.waiting.is_empty() {
        return Err(Failure::Api(format!(
            "{} still {} straight to the bucket: move {} onto pile's server first",
            finishing.waiting.join(", "),
            if finishing.waiting.len() == 1 { "syncs" } else { "sync" },
            if finishing.waiting.len() == 1 { "it" } else { "them" },
        )));
    }
    let bucket = current.moving.as_deref().expect("moved: the bucket is kept");
    let finished = |deleted, cleaned, still_taken| Finished { connection: Connection { moving: None, ..current.clone() }, deleted, cleaned, still_taken };
    let Some(account) = &finishing.account else {
        return Ok(finished(Vec::new(), 0, false));
    };
    let session = session.ok_or_else(|| Failure::Api("deleting the bucket's tokens needs a Cloudflare sign-in".into()))?;
    let mut deleted = Vec::new();
    let (others, own): (Vec<&OldToken>, Vec<&OldToken>) = finishing.tokens.iter().partition(|t| !t.own);
    for token in others {
        progress(&format!("Deleting {} ({})", token.name, token.device));
        session.remove(account, &token.id)?;
        deleted.push(token.clone());
    }
    let mut cleaned = 0;
    for adding in &finishing.unfinished {
        progress(&format!("Looking for a token left by adding {} ({})", adding.device, adding.name));
        cleaned += session.clean_up(bucket, adding, &[])?;
    }
    for token in own {
        progress(&format!("Deleting {} (this device's)", token.name));
        session.remove(account, &token.id)?;
        deleted.push(token.clone());
    }
    progress("Checking Cloudflare lists none of them");
    let listed = session.tokens(account)?;
    if let Some(left) = deleted.iter().find(|t| listed.iter().any(|(id, _)| *id == t.id)) {
        return Err(Failure::LeftBehind { name: left.name.clone(), why: "Cloudflare still lists it after deleting it.".into() });
    }
    // A folder (a stand-in) takes no token; a bucket over HTTPS must refuse the deleted one.
    let mut still_taken = false;
    if deleted.iter().any(|t| t.own) && bucket.endpoint.starts_with("https://") {
        progress("Checking the bucket refuses this device's old token");
        still_taken = !refused(bucket, REFUSED_WITHIN);
    }
    Ok(finished(deleted, cleaned, still_taken))
}

/// Whether the bucket refuses `bucket`'s token within `within`.
fn refused(bucket: &Connection, within: Duration) -> bool {
    let Ok(store) = bucket.store() else { return true };
    let until = Instant::now() + within;
    loop {
        if store.list("m/").is_err() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
