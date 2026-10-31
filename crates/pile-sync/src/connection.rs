//! Which bucket a pile syncs through, with what keys: kept in the Keychain on each device, never
//! in the pile (a copy of the pile mustn't carry them), and on the iPhone only on that phone (not
//! in its backups). A device joins with a link another made, which holds all of it, the
//! encryption key included: treat it as a password. A bucket is reached over HTTPS only, so the
//! token never travels in the clear.
//!
//! On a bucket pile made by signing in with Cloudflare, each device has a token of its own
//! (`Minted`): another device's link carries a token minted for it (`cloudflare::Session::invite`)
//! and works once (`Connection::claim`), so removing one device removes only its token. A bucket
//! entered by hand (the S3 section) has the one key its owner made, which every link shares.
//!
//! A pile on pile's own server (`Server`, `docs/research/sync-server.md`) keeps the server's
//! address and this device's own key instead of a bucket and token: the server holds the
//! bucket, and devices join it by invite (`server::ServerStore::join`), never by link.

use std::io;

use rusty_s3::UrlStyle;
use serde::{Deserialize, Serialize};

use crate::crypto::Keys;
use crate::store::{FolderStore, S3Store, Store};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Connection {
    /// `https://<account id>.r2.cloudflarestorage.com` for Cloudflare R2, any other
    /// S3-compatible endpoint over HTTPS, or `file:///path` for a folder (one another program syncs, a
    /// disk, a test), where `bucket` and the token are unused.
    pub endpoint: String,
    pub bucket: String,
    pub key_id: String,
    pub secret: String,
    /// The master encryption key, hex.
    pub key: String,
    /// The region requests are signed for: `auto` on R2, the bucket's on AWS (`us-east-1`) or
    /// Backblaze (`us-west-004`). Empty means `auto`: connections kept before there was a
    /// choice are all R2's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
    /// The bucket is named in the host (`https://<bucket>.s3.<region>.amazonaws.com/<key>`),
    /// as AWS prefers, rather than the path (`https://<host>/<bucket>/<key>`), which the others
    /// take.
    #[serde(default, skip_serializing_if = "is_false")]
    pub virtual_host: bool,
    /// The token pile made for this device alone on a Cloudflare account (signing in, or
    /// another device's Add a device): removing it removes this device only. `None`: a key
    /// entered by hand (the S3 section), which every device joining by link shares. Links and
    /// connections from before there was a choice have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minted: Option<Minted>,
    /// The devices this one added (Add a device), by their tokens, so one that never joined
    /// can be removed as well as one that did. Kept with this device's connection; never in a
    /// link.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invites: Vec<Invite>,
    /// Devices being added: kept before their token is made and dropped once the token is
    /// remembered (`invites`) or removed again, so a key made just as pile quit is found later
    /// (Settings → Clean up, `cloudflare::Session::clean_up`). Never in a link.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished: Vec<Unfinished>,
    /// The recovery kit for this connection's key, once someone saved it and typed back three
    /// of its words (`phrase`): kept with the connection and carried in its links, so a device
    /// that joins afterwards doesn't ask again. `None`: not saved yet, or from before there
    /// was a kit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kit: Option<Kit>,
    /// pile's own server, when the pile syncs through one: then the bucket fields are empty
    /// (the server holds the bucket) and `key` is the pile's key, as for any connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<Server>,
    /// The other side of a move between a bucket and pile's server over it, while the move
    /// isn't finished (`moving`, `pile sync server move`): on the server, the bucket
    /// connection it moved from, whose token still works, so going back is putting it in
    /// place again; back on the bucket, the server connection, so moving again is one step.
    /// Finishing the move deletes the bucket's tokens and drops it. Never in a link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<Box<Connection>>,
}

/// pile's own server, as a device that syncs through it keeps it.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Default)]
pub struct Server {
    /// Its address (`https://pile-….<subdomain>.workers.dev`, or a native `pile-server`).
    pub url: String,
    /// This device's own key's seed, hex: what it signs every request with.
    pub device_key: String,
    /// The Worker's name on Cloudflare, when this device put it up (Settings → Sign in with
    /// Cloudflare), for updating it; others read it from a workers.dev address.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<String>,
    /// The bucket behind it, when this device knows: it put the server up, or moved onto it
    /// from that bucket. For the recovery kit, which says where the notes are if the server
    /// goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    /// The Cloudflare account the bucket and the Worker are in, when this device knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server").field("url", &self.url).finish_non_exhaustive()
    }
}

impl Server {
    pub fn new(url: &str, device: &pile_protocol::device::DeviceKey) -> Server {
        Server { url: url.to_owned(), device_key: to_hex(&device.seed()), ..Server::default() }
    }

    pub fn device_key(&self) -> io::Result<pile_protocol::device::DeviceKey> {
        pile_protocol::unhex::<32>(&self.device_key)
            .map(|seed| pile_protocol::device::DeviceKey::from_seed(&seed))
            .ok_or_else(|| io::Error::other("the kept device key isn't well formed"))
    }

    /// The server, through this device's key. One per server and device in this process, so
    /// the manifests' listing it keeps between syncs (which makes a sync that finds nothing
    /// new cost the bucket nothing) outlives each sync.
    pub fn store(&self) -> io::Result<crate::server::ServerStore> {
        use std::sync::{Mutex, PoisonError};
        static OPEN: Mutex<Vec<(Server, crate::server::ServerStore)>> = Mutex::new(Vec::new());
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, store)) = open.iter().find(|(s, _)| s == self) {
            return Ok(store.clone());
        }
        let store = crate::server::ServerStore::new(&self.url, self.device_key()?)?;
        open.push((self.clone(), store.clone()));
        Ok(store)
    }
}

impl Connection {
    /// A pile on pile's own server at `url`, as the device `device`, with the pile's key.
    pub fn on_server(url: &str, device: &pile_protocol::device::DeviceKey, master: &[u8; 32]) -> Connection {
        Connection { key: to_hex(master), server: Some(Server::new(url, device)), ..Connection::default() }
    }
}

/// A bucket token pile minted for one device on a Cloudflare account: its id is the
/// connection's `key_id` (R2's access key id is the token's id).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Minted {
    /// The Cloudflare account the bucket and its tokens are in.
    pub account: String,
    /// The token's name in Cloudflare: `pile · <device> · <date> · <id>`.
    pub name: String,
}

/// A device this one added: the token minted for it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Invite {
    /// The token's id.
    pub token: String,
    /// The token's name in Cloudflare: `pile · <device> · <date> · <id>`.
    pub name: String,
    /// The device, as it was named when it was added.
    pub device: String,
}

/// A device being added whose token may exist without this device knowing its id: what it's
/// named. The name carries an id no other of pile's tokens has (`cloudflare::token_name`), so
/// the token is found by it alone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Unfinished {
    /// The token's name in Cloudflare: `pile · <device> · <date> · <id>`.
    pub name: String,
    /// The device, as it's being added.
    pub device: String,
}

/// A recovery kit someone saved and checked.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Kit {
    /// The day it was checked, `YYYY-MM-DD`.
    pub saved: String,
    /// On which device.
    pub device: String,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("key_id", &self.key_id)
            .field("region", &self.region)
            .field("virtual_host", &self.virtual_host)
            .field("minted", &self.minted)
            .field("invites", &self.invites)
            .field("unfinished", &self.unfinished)
            .field("kit", &self.kit)
            .field("server", &self.server)
            .field("moving", &self.moving)
            .finish_non_exhaustive()
    }
}

const SERVICE: &str = "quest.pile.sync";
const LINK: &str = "pile-sync:";

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned())
}

impl Connection {
    /// The bucket for R2, Cloudflare's account id given.
    pub fn r2(account: &str, bucket: &str, key_id: &str, secret: &str) -> io::Result<Connection> {
        Connection::s3(&r2_endpoint(account)?, "auto", bucket, key_id, secret)
    }

    /// A folder (`file:///<path>`: one another program syncs, a disk, a stand-in for a bucket),
    /// with a new encryption key, as links take one.
    pub fn folder(endpoint: &str) -> io::Result<Connection> {
        let endpoint = endpoint.trim().trim_end_matches('/');
        if !endpoint.starts_with("file:///") || !endpoint_ok(endpoint) {
            return Err(invalid("A folder is file:/// and its full path, like file:///Volumes/Disk/pile."));
        }
        Ok(Connection { endpoint: endpoint.to_owned(), key: to_hex(&Keys::generate()?), ..Connection::default() })
    }

    /// A bucket at any S3-compatible endpoint (`https://host[:port]`), with a new encryption
    /// key. A blank `region` is the one the endpoint names (`region_for`). An endpoint ending in
    /// the bucket's name (R2's dashboard shows it so) gives the bucket when it's left blank.
    /// Each problem says which field it's in.
    pub fn s3(
        endpoint: &str,
        region: &str,
        bucket: &str,
        key_id: &str,
        secret: &str,
    ) -> io::Result<Connection> {
        let endpoint = endpoint.trim().trim_end_matches('/');
        let Some(rest) = endpoint.strip_prefix("https://") else {
            return Err(invalid(if endpoint.is_empty() {
                "The endpoint is needed: https://… (the presets fill it in)."
            } else if endpoint.starts_with("http://") {
                "The endpoint must be https://: pile sends your keys only over an encrypted connection."
            } else {
                "The endpoint starts https://, like https://s3.us-east-1.amazonaws.com."
            }));
        };
        let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
        if host.is_empty()
            || !host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':'))
        {
            return Err(invalid(
                "The endpoint is https:// and a host name, like https://s3.us-east-1.amazonaws.com.",
            ));
        }
        let mut bucket = bucket.trim();
        match path {
            "" => {}
            name if !name.contains('/') && (bucket.is_empty() || bucket == name) => bucket = name,
            _ => {
                return Err(invalid(
                    "The endpoint is just https:// and the host: the bucket goes in its own field.",
                ));
            }
        }
        if !bucket_name_ok(bucket) {
            return Err(invalid(if bucket.is_empty() {
                "The bucket's name is needed."
            } else {
                "A bucket's name is 3–63 lowercase letters, digits, dots and hyphens, starting and ending with a letter or digit."
            }));
        }
        let region = match region.trim() {
            "" => region_for(host),
            region
                if region.len() <= 64
                    && region
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) =>
            {
                region.to_owned()
            }
            _ => {
                return Err(invalid(
                    "A region is letters, digits and hyphens, like us-east-1 (auto on R2).",
                ));
            }
        };
        let (key_id, secret) = (key_id.trim(), secret.trim());
        if key_id.is_empty() {
            return Err(invalid("The access key ID is needed."));
        }
        if secret.is_empty() {
            return Err(invalid("The secret access key is needed."));
        }
        let key = Keys::generate()?;
        Ok(Connection {
            endpoint: format!("https://{host}"),
            bucket: bucket.to_owned(),
            key_id: key_id.to_owned(),
            secret: secret.to_owned(),
            key: to_hex(&key),
            // AWS's wildcard certificate covers one label: a bucket with dots stays in the path.
            virtual_host: host_of(host).ends_with(".amazonaws.com") && !bucket.contains('.'),
            region,
            minted: None,
            invites: Vec::new(),
            unfinished: Vec::new(),
            kit: None,
            server: None,
            moving: None,
        })
    }

    /// The region requests are signed for.
    pub fn region(&self) -> &str {
        if self.region.is_empty() {
            "auto"
        } else {
            &self.region
        }
    }

    /// The bucket, if its endpoint is one pile reaches (`endpoint_ok`), or pile's server.
    pub fn store(&self) -> io::Result<Box<dyn Store>> {
        if let Some(server) = &self.server {
            return Ok(Box::new(server.store()?));
        }
        if !endpoint_ok(&self.endpoint) {
            return Err(not_https());
        }
        match self.endpoint.strip_prefix("file://") {
            Some(path) => Ok(Box::new(FolderStore::new(path))),
            None => Ok(Box::new(S3Store::new(
                &self.endpoint,
                self.region(),
                if self.virtual_host {
                    UrlStyle::VirtualHost
                } else {
                    UrlStyle::Path
                },
                &self.bucket,
                &self.key_id,
                &self.secret,
            )?)),
        }
    }

    /// Checks the bucket does what pile needs of it (`check_store`), so a wrong endpoint, region,
    /// bucket, key or a bucket that can't refuse a second write shows before anything is kept.
    pub fn check(&self) -> io::Result<()> {
        check_store(self.store()?.as_ref(), &self.keys()?)
    }

    /// Where it syncs, for people: the bucket, the folder, or the server's address.
    pub fn place(&self) -> String {
        if let Some(server) = &self.server {
            return server.url.trim_start_matches("https://").trim_start_matches("http://").to_owned();
        }
        match self.endpoint.strip_prefix("file://") {
            Some(path) => path.to_owned(),
            None => self.bucket.clone(),
        }
    }

    /// The master encryption key.
    pub fn master(&self) -> io::Result<[u8; 32]> {
        let bytes = from_hex(&self.key)
            .filter(|b| b.len() == 32)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the sync key isn't 32 bytes of hex",
                )
            })?;
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        Ok(key)
    }

    pub fn keys(&self) -> io::Result<Keys> {
        Ok(Keys::new(&self.master()?))
    }

    /// This connection with `master` as its encryption key instead: for a bucket that holds a
    /// pile already, whose recovery words were typed.
    pub fn with_master(self, master: &[u8; 32]) -> Connection {
        Connection {
            key: to_hex(master),
            ..self
        }
    }

    /// The recovery words for this connection's key (`phrase::words`).
    pub fn words(&self) -> io::Result<[&'static str; crate::phrase::COUNT]> {
        Ok(crate::phrase::words(&self.master()?))
    }

    /// Everything another device needs to join, as one line: this connection, but never the
    /// devices this one added or is adding, nor the other side of a move.
    pub fn link(&self) -> String {
        let shared = Connection {
            invites: Vec::new(),
            unfinished: Vec::new(),
            moving: None,
            ..self.clone()
        };
        let json = serde_json::to_vec(&shared).expect("a connection serializes");
        format!("{LINK}{}", to_hex(&json))
    }

    /// The bucket this device reaches straight, with a key: this connection when it's a
    /// bucket's, or the bucket kept beside a server connection while a move to it isn't
    /// finished (`moving`). `None` on a server with nothing kept.
    pub fn bucket_side(&self) -> Option<&Connection> {
        if self.server.is_none() {
            return Some(self);
        }
        self.moving.as_deref().filter(|kept| kept.server.is_none())
    }

    pub fn from_link(link: &str) -> io::Result<Connection> {
        let bad = || io::Error::new(io::ErrorKind::InvalidInput, "that isn't a pile sync link");
        let hex = link.trim().strip_prefix(LINK).ok_or_else(bad)?;
        let json = from_hex(hex).ok_or_else(bad)?;
        let connection: Connection = serde_json::from_slice(&json).map_err(|_| bad())?;
        if !endpoint_ok(&connection.endpoint) {
            return Err(not_https());
        }
        // A link carries no move: what a device goes back to is only ever what it had.
        Ok(Connection { moving: None, ..connection })
    }

    /// Takes this connection's token for the device `writer` (named `device`), as it starts
    /// syncing: a sealed, write-once note in the bucket (`j/…`, locked like the history on a
    /// bucket pile made, so nothing removes it) saying which device took it. A link works
    /// once: a token another device took already is refused (`AlreadyExists`, naming that
    /// device), and the same device joining again is let through. A connection whose token
    /// isn't pile's (`minted` is `None`) is shared by design and takes nothing. Never taken
    /// back: a device that took a link and couldn't keep it has still used it.
    pub fn claim(&self, writer: &str, device: &str, date: &str) -> io::Result<()> {
        let Some(minted) = &self.minted else {
            return Ok(());
        };
        let (store, keys) = (self.store()?, self.keys()?);
        let name = claim_name(&keys, &self.key_id);
        let claim = Claim {
            token: self.key_id.clone(),
            name: minted.name.clone(),
            writer: writer.to_owned(),
            device: device.to_owned(),
            joined: date.to_owned(),
            removed: None,
        };
        let json = serde_json::to_vec(&claim).map_err(io::Error::other)?;
        if store.put_new(&name, &keys.seal(&name, &json)?)? {
            return Ok(());
        }
        let sealed = store.get(&name)?.ok_or_else(|| {
            io::Error::other("this link's note in the bucket can't be read yet; try again")
        })?;
        let taken = open_claim(&keys, &name, &sealed)?;
        if taken.writer == writer {
            return Ok(());
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!(
                "This link was used already, by {} on {}: each link adds one device. Make \
                 another on your Mac (Settings → Add a device…).",
                taken.device, taken.joined
            ),
        ))
    }

    /// Says in the bucket that the token `token` (named `name`) was removed on `date`, so
    /// every device's list of devices leaves its device out: a second write-once note beside
    /// the device's own, never replacing it. Removed before already is fine.
    pub fn removed(&self, token: &str, name: &str, date: &str) -> io::Result<()> {
        let (store, keys) = (self.store()?, self.keys()?);
        let stored = removal_name(&keys, token);
        let note = Claim {
            token: token.to_owned(),
            name: name.to_owned(),
            writer: String::new(),
            device: String::new(),
            joined: String::new(),
            removed: Some(date.to_owned()),
        };
        let json = serde_json::to_vec(&note).map_err(io::Error::other)?;
        store.put_new(&stored, &keys.seal(&stored, &json)?)?;
        Ok(())
    }

    /// This device's connection for the pile whose id is `account` (its writer), from the
    /// Keychain.
    pub fn load(account: &str) -> io::Result<Option<Connection>> {
        keychain::get(SERVICE, account)?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other))
            .transpose()
    }

    pub fn save(&self, account: &str) -> io::Result<()> {
        let json = serde_json::to_vec(self).map_err(io::Error::other)?;
        keychain::set(SERVICE, account, &json)
    }

    /// Changes this device's connection for `account` as the Keychain holds it now: another
    /// pile on this device (the app, `pile sync invite`) may have changed it since this one
    /// read it. Every pile process takes the same lock around it (a file beside pile's state,
    /// `sync-<account>.lock`), so neither's change is lost. The connection as kept; an error
    /// if none is kept, `change` refused, or the Keychain did.
    pub fn update(
        account: &str,
        change: impl FnOnce(&mut Connection) -> io::Result<()>,
    ) -> io::Result<Connection> {
        let dir = pile_core::device::state_dir()
            .ok_or_else(|| io::Error::other("no home folder for pile's state"))?;
        let file: String = account
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        locked_update(
            &dir.join(format!("sync-{file}.lock")),
            || Connection::load(account),
            |c| c.save(account),
            change,
        )
    }

    /// Whether `other` is this same connection: the same bucket, through the same key, with
    /// the same encryption key (what it remembers beside, like the devices it added, aside).
    pub fn same_place(&self, other: &Connection) -> bool {
        (&self.endpoint, &self.bucket, &self.key_id, &self.key, self.server.as_ref().map(|s| &s.url))
            == (&other.endpoint, &other.bucket, &other.key_id, &other.key, other.server.as_ref().map(|s| &s.url))
    }

    pub fn forget(account: &str) -> io::Result<()> {
        keychain::delete(SERVICE, account)
    }

    /// A bucket entered by hand, before it's kept: an empty one (nothing in it at all: pile
    /// locks what it writes) takes this connection's new key; one that holds a pile only with
    /// that pile's recovery words (`master`, from `phrase::key`), which must open it
    /// (`opens_pile`), so a second key never ends up writing into a pile's bucket. With the
    /// words, the connection has their key and its kit is saved (on `device`, on `date`): they
    /// were just typed. Nothing is written.
    pub fn take_bucket(
        self,
        master: Option<&[u8; 32]>,
        device: &str,
        date: &str,
    ) -> Result<Connection, Taking> {
        let store = self.store().map_err(Taking::Failed)?;
        let held = store.list("").map_err(Taking::Failed)?;
        let pile = held
            .iter()
            .any(|n| n.starts_with("m/") || n.starts_with("j/"));
        let Some(master) = master else {
            return match (pile, held.is_empty()) {
                (true, _) => Err(Taking::NeedsWords),
                (false, false) => Err(Taking::NotEmpty),
                (false, true) => Ok(self),
            };
        };
        if !pile {
            return Err(Taking::NoPile);
        }
        if !opens_pile(store.as_ref(), &Keys::new(master)).map_err(Taking::Failed)? {
            return Err(Taking::WrongWords);
        }
        Ok(Connection {
            kit: Some(Kit {
                saved: date.to_owned(),
                device: device.to_owned(),
            }),
            ..self.with_master(master)
        })
    }
}

/// Why a bucket entered by hand wasn't taken (`Connection::take_bucket`), as Settings says it.
#[derive(Debug)]
pub enum Taking {
    /// It holds a pile, and no recovery words were given.
    NeedsWords,
    /// The words given don't open the pile there.
    WrongWords,
    /// Words were given, but there's no pile for them to open.
    NoPile,
    /// No words, and the bucket holds something other than a pile.
    NotEmpty,
    /// The bucket couldn't be looked in.
    Failed(io::Error),
}

impl std::fmt::Display for Taking {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Taking::NeedsWords => f.write_str(
                "This bucket already holds a pile. Type its 24 recovery words to bring it here, \
                 or use an empty bucket.",
            ),
            Taking::WrongWords => f.write_str(
                "These words don't open the pile in this bucket. Check them against the kit for \
                 this bucket, or use another bucket. Nothing was changed.",
            ),
            Taking::NoPile => f.write_str(
                "This bucket doesn't hold a pile, so there's nothing for the words to open. Use \
                 the bucket your kit names. Nothing was changed.",
            ),
            Taking::NotEmpty => f.write_str(
                "This bucket isn't empty. pile locks what it writes there against removal, so it \
                 takes only an empty bucket, or one that holds your pile (with its recovery \
                 words).",
            ),
            Taking::Failed(e) => write!(f, "Couldn't look in the bucket: {}", with_hint(e)),
        }
    }
}

/// A recovery under way on this device (`cloudflare::prepare_recovery`): the token it makes,
/// and in which Cloudflare account. Kept before the token is made and dropped once that token
/// is this device's own or removed again, so one made just as pile quit (or that couldn't be
/// removed) is known: it joins the `unfinished` adds of the next connection kept to that
/// account, where Settings → Clean up removes it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub account: String,
    pub adding: Unfinished,
}

impl Recovery {
    /// The recoveries under way on this device for the pile whose id is `account`, from the
    /// Keychain.
    pub fn load_all(account: &str) -> io::Result<Vec<Recovery>> {
        keychain::get(SERVICE, &format!("{account}.recovering"))?
            .map(|bytes| serde_json::from_slice(&bytes).map_err(io::Error::other))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    pub fn save_all(account: &str, all: &[Recovery]) -> io::Result<()> {
        let item = format!("{account}.recovering");
        if all.is_empty() {
            return keychain::delete(SERVICE, &item);
        }
        let json = serde_json::to_vec(all).map_err(io::Error::other)?;
        keychain::set(SERVICE, &item, &json)
    }
}

/// Loads, changes and saves a connection holding an exclusive lock on the file `lock` (made if
/// missing), which every pile process takes for this: `Connection::update`.
fn locked_update(
    lock: &std::path::Path,
    load: impl FnOnce() -> io::Result<Option<Connection>>,
    save: impl FnOnce(&Connection) -> io::Result<()>,
    change: impl FnOnce(&mut Connection) -> io::Result<()>,
) -> io::Result<Connection> {
    if let Some(dir) = lock.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let held = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock)?;
    held.lock()?;
    let mut connection = load()?.ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "this device doesn't sync any more")
    })?;
    change(&mut connection)?;
    save(&connection)?;
    // The lock goes with the file.
    drop(held);
    Ok(connection)
}

/// A note in the bucket about a token pile minted (`j/…`, sealed under its name): which device
/// took it (`Connection::claim`, at `j/<keyed hash of "j/<token id>">`), or, beside that, that
/// it was removed (`Connection::removed`, at `j/<keyed hash of "j/<token id>/removed">`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Claim {
    /// The token's id.
    pub token: String,
    /// The token's name in Cloudflare.
    pub name: String,
    /// The device that took it, and its name then (empty in a removal).
    pub writer: String,
    pub device: String,
    /// The day it joined, `YYYY-MM-DD` (empty in a removal).
    pub joined: String,
    /// The day it was removed: this note says only that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<String>,
}

/// Where in the bucket the claim on `token` is.
pub(crate) fn claim_name(keys: &Keys, token: &str) -> String {
    format!("j/{}", keys.name(&format!("j/{token}")))
}

/// Where in the bucket the note that `token` was removed is.
pub(crate) fn removal_name(keys: &Keys, token: &str) -> String {
    format!("j/{}", keys.name(&format!("j/{token}/removed")))
}

/// The note at `name`: it opens under that name, and is the note that name is for (that
/// token's claim, or its removal).
pub(crate) fn open_claim(keys: &Keys, name: &str, sealed: &[u8]) -> io::Result<Claim> {
    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {why}"));
    let claim: Claim = serde_json::from_slice(&keys.open(name, sealed)?)
        .map_err(|_| bad("it isn't a device's note"))?;
    let at = match claim.removed {
        None => claim_name(keys, &claim.token),
        Some(_) => removal_name(keys, &claim.token),
    };
    if at != name {
        return Err(bad("it's another token's note"));
    }
    Ok(claim)
}

/// What pile needs of a bucket, in the order `check_store` tries them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    /// Listing names under a prefix.
    List,
    /// Writing a new object.
    Write,
    /// Refusing a write to a name that's taken (`If-None-Match: *`): what keeps every object
    /// written once, so a device's earlier try is read back, never replaced.
    WriteOnce,
    /// Reading back what was written.
    Read,
    /// Removing an object (a device's superseded manifests).
    Delete,
}

impl Capability {
    pub const ALL: [Capability; 5] = [
        Capability::List,
        Capability::Write,
        Capability::WriteOnce,
        Capability::Read,
        Capability::Delete,
    ];

    /// What it is, for people.
    pub fn what(self) -> &'static str {
        match self {
            Capability::List => "listing",
            Capability::Write => "writing",
            Capability::WriteOnce => "write-once (If-None-Match: *)",
            Capability::Read => "reading back",
            Capability::Delete => "removing",
        }
    }
}

/// A bucket that failed `check_store`: which capability, and what it said. The `io::Error`
/// `check_store` returns carries one (`CheckFailed::of`).
#[derive(Debug)]
pub struct CheckFailed {
    pub capability: Capability,
    pub detail: String,
    /// The probe couldn't be removed after the failure, and why.
    pub left_behind: Option<String>,
}

impl CheckFailed {
    /// The failed check in `error`, if it is one.
    pub fn of(error: &io::Error) -> Option<&CheckFailed> {
        error.get_ref()?.downcast_ref::<CheckFailed>()
    }
}

impl std::fmt::Display for CheckFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let lead = match self.capability {
            Capability::List => "Couldn't list the bucket",
            Capability::Write => "Couldn't write to the bucket",
            Capability::WriteOnce => "Write-once doesn't work",
            Capability::Read => "Couldn't read back a test write",
            Capability::Delete => "Couldn't remove a test write",
        };
        write!(f, "{lead}: {}", self.detail)?;
        if let Some(r) = &self.left_behind {
            write!(f, "; and the test write couldn't be removed ({r})")?;
        }
        Ok(())
    }
}

impl std::error::Error for CheckFailed {}

/// Why a request failed, with what to look at when the bucket's answer says.
fn with_hint(e: &io::Error) -> String {
    let text = e.to_string();
    let hint = if text.contains("NoSuchBucket") {
        " (is the bucket's name right, and does it exist?)"
    } else if text.contains("SignatureDoesNotMatch")
        || text.contains("InvalidAccessKeyId")
        || text.contains("InvalidArgument: Credential")
    {
        " (check the access key ID and secret)"
    } else if text.contains("AuthorizationHeaderMalformed")
        || text.contains("PermanentRedirect")
        || text.contains("IllegalLocationConstraint")
        || text.contains("HTTP 301")
    {
        " (check the region: it must be the bucket's)"
    } else if text.contains("AccessDenied") || text.contains("HTTP 403") {
        " (the key may not be allowed this, or not on this bucket)"
    } else if text.contains("can't reach") {
        " (check the endpoint, and this device's network)"
    } else {
        ""
    };
    format!("{text}{hint}")
}

/// Tries each `Capability` on a probe and removes it whatever happened. The probe is random
/// bytes sealed with `keys` under an opaque name, like everything else pile writes: the bucket
/// never holds anything readable, even if the check fails part way or the removal does. The
/// error carries a `CheckFailed` saying which capability failed, and whether the probe was
/// left behind.
pub fn check_store(store: &dyn Store, keys: &Keys) -> io::Result<()> {
    let random = || -> io::Result<[u8; 32]> {
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes)
            .map_err(|e| io::Error::other(format!("no randomness: {e}")))?;
        Ok(bytes)
    };
    let (probe, second) = (random()?, random()?);
    let name = format!("probe/{}", keys.name(&format!("probe/{}", to_hex(&probe))));
    let sealed = keys.seal(&name, &probe)?;
    let sealed_second = keys.seal(&name, &second)?;
    let fail = |capability, detail: String| (capability, detail);
    let checked = (|| {
        store
            .list("probe/")
            .map_err(|e| fail(Capability::List, with_hint(&e)))?;
        match store.put_new(&name, &sealed) {
            Ok(true) => {}
            Ok(false) => {
                return Err(fail(
                    Capability::Write,
                    "the bucket said a new name was taken".into(),
                ));
            }
            Err(e) => return Err(fail(Capability::Write, with_hint(&e))),
        }
        match store.put_new(&name, &sealed_second) {
            Ok(false) => {}
            Ok(true) => {
                return Err(fail(
                    Capability::WriteOnce,
                    "the bucket replaced an object that was already there. It ignores \
                     If-None-Match: *, which pile needs so nothing it wrote is ever replaced. \
                     Cloudflare R2, AWS S3, MinIO and Tigris honour it; Backblaze B2 doesn't."
                        .into(),
                ));
            }
            Err(e) => return Err(fail(Capability::WriteOnce, with_hint(&e))),
        }
        match store.get(&name) {
            Ok(Some(bytes)) if keys.open(&name, &bytes).is_ok_and(|b| b == probe) => Ok(()),
            Ok(_) => Err(fail(
                Capability::Read,
                "what was written didn't read back".into(),
            )),
            Err(e) => Err(fail(Capability::Read, with_hint(&e))),
        }
    })();
    let removed = store.delete(&name);
    let failed = match (checked, removed) {
        (Ok(()), Ok(())) => return Ok(()),
        (Err((capability, detail)), removed) => CheckFailed {
            capability,
            detail,
            left_behind: removed.err().map(|r| r.to_string()),
        },
        (Ok(()), Err(r)) => CheckFailed {
            capability: Capability::Delete,
            detail: format!(
                "the bucket took a test write but pile couldn't remove it ({}); pile removes \
                 its own old manifests, so the key needs to be allowed to delete",
                with_hint(&r)
            ),
            left_behind: None,
        },
    };
    Err(io::Error::other(failed))
}

/// Whether the bucket holds a pile: a device's manifests, or the devices' notes (locked, so
/// they stay when a leaked token removed the manifests). What `opens_pile` can check.
pub fn holds_pile(store: &dyn Store) -> io::Result<bool> {
    for prefix in ["m/", "j/"] {
        if !store.list(prefix)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `keys` open the pile in the bucket: any of its devices' manifests, or, since
/// manifests aren't locked (a leaked token may have removed them), any of the devices' notes,
/// which are. Tried until one opens, however many don't (the bucket isn't trusted: objects
/// put there to look like the pile's mustn't make the right key look wrong): each device's
/// newest manifest first, then the notes, then the older manifests. A wrong key opens none.
pub fn opens_pile(store: &dyn Store, keys: &Keys) -> io::Result<bool> {
    let mut manifests: Vec<(&str, u64, String)> = Vec::new();
    let listed = store.list("m/")?;
    for name in &listed {
        if let Some((writer, seq)) = crate::manifest_name(name) {
            manifests.push((writer, seq, name.clone()));
        }
    }
    // By device, newest first; each device's newest leads.
    manifests.sort_by(|a, b| a.0.cmp(b.0).then(b.1.cmp(&a.1)));
    let mut newest = Vec::new();
    let mut older = Vec::new();
    for (i, (writer, _, name)) in manifests.iter().enumerate() {
        if i == 0 || manifests[i - 1].0 != *writer {
            newest.push(name.clone());
        } else {
            older.push(name.clone());
        }
    }
    let notes = store.list("j/")?;
    for name in newest.into_iter().chain(notes).chain(older) {
        if let Some(sealed) = store.get(&name)?
            && keys.open(&name, &sealed).is_ok()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// An endpoint pile sends a token to: `https://<host>…`, or a folder, `file:///<path>`.
fn endpoint_ok(endpoint: &str) -> bool {
    match endpoint.strip_prefix("https://") {
        Some(rest) => rest
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|host| !host.is_empty()),
        None => endpoint
            .strip_prefix("file://")
            .is_some_and(|path| path.starts_with('/')),
    }
}

fn not_https() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "a bucket is reached over https:// only (or a folder, file:///…)",
    )
}

/// R2's endpoint for a Cloudflare account id.
pub fn r2_endpoint(account: &str) -> io::Result<String> {
    let account = account.trim();
    // Part of a host name: anything else could make the URL name another host.
    if account.is_empty()
        || !account
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(invalid("A Cloudflare account ID is letters and digits."));
    }
    Ok(format!("https://{account}.r2.cloudflarestorage.com"))
}

/// `host[:port]` without the port, lowercased.
fn host_of(host: &str) -> String {
    host.rsplit_once(':')
        .map_or(host, |(name, _)| name)
        .to_ascii_lowercase()
}

/// The region an endpoint names: `auto` on R2; `s3.<region>.amazonaws.com`,
/// `s3.<region>.backblazeb2.com` and `s3.<region>.wasabisys.com` say theirs; elsewhere
/// (MinIO and most self-hosted stores) `us-east-1`, their default.
pub fn region_for(endpoint: &str) -> String {
    let host = endpoint.strip_prefix("https://").unwrap_or(endpoint);
    let host = host_of(host.split('/').next().unwrap_or(host));
    if host.ends_with(".r2.cloudflarestorage.com") {
        return "auto".into();
    }
    for provider in [".amazonaws.com", ".backblazeb2.com", ".wasabisys.com"] {
        if let Some(rest) = host.strip_suffix(provider)
            && let Some(region) = rest
                .split('.')
                .rev()
                .find(|label| !matches!(*label, "s3" | "dualstack" | "s3-accelerate"))
        {
            return region.to_owned();
        }
    }
    "us-east-1".into()
}

/// The naming rule every provider here shares (AWS's, for general-purpose buckets).
fn bucket_name_ok(name: &str) -> bool {
    let bytes = name.as_bytes();
    (3..=63).contains(&bytes.len())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
}

fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(DIGITS[usize::from(b >> 4)] as char);
        out.push(DIGITS[usize::from(b & 15)] as char);
    }
    out
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    fn digit(c: u8) -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    }
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    pairs
        .iter()
        .map(|&[high, low]| Some(digit(high)? << 4 | digit(low)?))
        .collect()
}

/// This device's name as people know it ("Sahil's MacBook Pro"), for pages it moves aside.
pub fn device_name() -> String {
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        && out.status.success()
    {
        let name = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !name.is_empty() {
            return name;
        }
    }
    if cfg!(target_os = "ios") {
        "iPhone".into()
    } else {
        "Mac".into()
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub(crate) mod keychain {
    use std::io;

    use security_framework::passwords::{delete_generic_password, get_generic_password};

    const NOT_FOUND: i32 = -25300; // errSecItemNotFound

    pub fn get(service: &str, account: &str) -> io::Result<Option<Vec<u8>>> {
        match get_generic_password(service, account) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(io::Error::other(format!("Keychain: {e}"))),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn set(service: &str, account: &str, bytes: &[u8]) -> io::Result<()> {
        security_framework::passwords::set_generic_password(service, account, bytes)
            .map_err(|e| io::Error::other(format!("Keychain: {e}")))
    }

    /// On the iPhone the item is readable once the phone has been unlocked after starting (so a
    /// sync while it's locked in a pocket works), and only on this phone: it never moves to
    /// another through a backup or a restore. An existing item is updated in place, its
    /// accessibility with it; never removed and added again, so a failure part way can't lose
    /// it.
    #[cfg(target_os = "ios")]
    pub fn set(service: &str, account: &str, bytes: &[u8]) -> io::Result<()> {
        use core_foundation::base::{CFType, TCFType};
        use core_foundation::data::CFData;
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::string::{CFString, CFStringRef};
        use security_framework_sys::access_control::kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly;
        use security_framework_sys::base::{errSecDuplicateItem, errSecSuccess};
        use security_framework_sys::item::{
            kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecValueData,
        };
        use security_framework_sys::keychain_item::{SecItemAdd, SecItemUpdate};

        #[link(name = "Security", kind = "framework")]
        unsafe extern "C" {
            static kSecAttrAccessible: CFStringRef;
        }
        // SAFETY: the Security framework's constant strings live for the whole process.
        let constant = |s: CFStringRef| unsafe { CFString::wrap_under_get_rule(s) };
        let query: Vec<(CFString, CFType)> = unsafe {
            vec![
                (
                    constant(kSecClass),
                    constant(kSecClassGenericPassword).into_CFType(),
                ),
                (
                    constant(kSecAttrService),
                    CFString::new(service).into_CFType(),
                ),
                (
                    constant(kSecAttrAccount),
                    CFString::new(account).into_CFType(),
                ),
            ]
        };
        let attributes: Vec<(CFString, CFType)> = unsafe {
            vec![
                (
                    constant(kSecValueData),
                    CFData::from_buffer(bytes).into_CFType(),
                ),
                (
                    constant(kSecAttrAccessible),
                    constant(kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly).into_CFType(),
                ),
            ]
        };
        let update = || {
            // SAFETY: both dictionaries are valid CFDictionaries for the call's duration.
            unsafe {
                SecItemUpdate(
                    CFDictionary::from_CFType_pairs(&query).as_concrete_TypeRef(),
                    CFDictionary::from_CFType_pairs(&attributes).as_concrete_TypeRef(),
                )
            }
        };
        let mut status = update();
        if status == NOT_FOUND {
            let all: Vec<(CFString, CFType)> = query.iter().chain(&attributes).cloned().collect();
            // SAFETY: a valid CFDictionary; no result is asked for.
            status = unsafe {
                SecItemAdd(
                    CFDictionary::from_CFType_pairs(&all).as_concrete_TypeRef(),
                    std::ptr::null_mut(),
                )
            };
            // Added by someone else in between: update theirs.
            if status == errSecDuplicateItem {
                status = update();
            }
        }
        if status == errSecSuccess {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "Keychain: {}",
                security_framework::base::Error::from_code(status)
            )))
        }
    }

    pub fn delete(service: &str, account: &str) -> io::Result<()> {
        match delete_generic_password(service, account) {
            Err(e) if e.code() != NOT_FOUND => Err(io::Error::other(format!("Keychain: {e}"))),
            _ => Ok(()),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
pub(crate) mod keychain {
    use std::io;

    pub fn get(_: &str, _: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }

    pub fn set(_: &str, _: &str, _: &[u8]) -> io::Result<()> {
        Err(io::Error::other("no keychain on this platform"))
    }

    pub fn delete(_: &str, _: &str) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_carries_the_whole_connection_and_nothing_else_reads_as_one() {
        let c = Connection {
            endpoint: "https://acct.r2.cloudflarestorage.com".into(),
            bucket: "pile".into(),
            key_id: "id".into(),
            secret: "secret".into(),
            key: "00".repeat(32),
            ..Connection::default()
        };
        assert_eq!(Connection::from_link(&c.link()).unwrap(), c);
        let aws = Connection {
            endpoint: "https://s3.eu-west-2.amazonaws.com".into(),
            region: "eu-west-2".into(),
            virtual_host: true,
            ..c.clone()
        };
        assert_eq!(Connection::from_link(&aws.link()).unwrap(), aws);
        assert!(Connection::from_link("pile-sync:zz").is_err());
        assert!(Connection::from_link("https://example.com").is_err());
        assert!(
            !format!("{c:?}").contains("secret"),
            "secrets stay out of logs"
        );
    }

    /// A link or Keychain entry from before regions were kept is R2's, path-style.
    #[test]
    fn a_connection_kept_before_regions_reads_as_r2s() {
        let old = r#"{"endpoint":"https://acct.r2.cloudflarestorage.com","bucket":"pile","key_id":"id","secret":"s","key":"00"}"#;
        let c: Connection = serde_json::from_str(old).unwrap();
        assert_eq!((c.region(), c.virtual_host), ("auto", false));
        // And one written now, for R2, reads the same on a build from before.
        let json =
            serde_json::to_string(&Connection::r2("acct", "pile", "k", "s").unwrap()).unwrap();
        assert!(!json.contains("virtual_host"), "{json}");
    }

    /// A device's own token and the devices it added: a link carries the first, never the
    /// second; a link or connection from before either reads as a shared key.
    #[test]
    fn a_link_round_trips_a_minted_token_and_leaves_the_added_devices_behind() {
        let mac = Connection {
            endpoint: "https://acct.r2.cloudflarestorage.com".into(),
            bucket: "pile-abcd1234".into(),
            key_id: "mac-token".into(),
            secret: "mac-secret".into(),
            key: "00".repeat(32),
            minted: Some(Minted {
                account: "acct".into(),
                name: "pile · Mac · 2026-10-25".into(),
            }),
            invites: vec![Invite {
                token: "phone-token".into(),
                name: "pile · iPhone · 2026-10-26".into(),
                device: "iPhone".into(),
            }],
            unfinished: vec![Unfinished {
                name: "pile · iPad · 2026-10-26 · k3f9".into(),
                device: "iPad".into(),
            }],
            ..Connection::default()
        };
        let joined = Connection::from_link(&mac.link()).unwrap();
        assert_eq!(joined.minted, mac.minted);
        assert!(joined.invites.is_empty(), "the devices it added stay here");
        assert!(joined.unfinished.is_empty(), "and those it's adding");
        assert_eq!(
            joined,
            Connection {
                invites: Vec::new(),
                unfinished: Vec::new(),
                ..mac.clone()
            }
        );
        // Kept in the Keychain whole.
        let kept: Connection = serde_json::from_slice(&serde_json::to_vec(&mac).unwrap()).unwrap();
        assert_eq!(kept, mac);

        // From before: none of either, and nothing new written for a connection without them.
        let old = r#"{"endpoint":"https://acct.r2.cloudflarestorage.com","bucket":"pile","key_id":"id","secret":"s","key":"00"}"#;
        let c: Connection = serde_json::from_str(old).unwrap();
        assert_eq!((c.minted.as_ref(), c.invites.len()), (None, 0));
        let link = format!("pile-sync:{}", to_hex(old.as_bytes()));
        assert_eq!(Connection::from_link(&link).unwrap(), c);
        let json = serde_json::to_string(&c).unwrap();
        assert!(
            !json.contains("minted") && !json.contains("invites"),
            "{json}"
        );
    }

    /// A link pile minted a token for works once: the first device to join takes it; it
    /// joining again is let through, another device isn't.
    #[test]
    fn a_minted_link_is_taken_by_the_first_device_and_refused_to_others() {
        let bucket = tempfile::tempdir().unwrap();
        let phone = Connection {
            endpoint: format!("file://{}", bucket.path().display()),
            key_id: "phone-token".into(),
            key: "07".repeat(32),
            minted: Some(Minted {
                account: "acct".into(),
                name: "pile · iPhone · 2026-10-26".into(),
            }),
            ..Connection::default()
        };
        const PHONE: &str = "01JA0000000000000000000001";
        const OTHER: &str = "01JA0000000000000000000002";
        phone.claim(PHONE, "iPhone", "2026-10-26").unwrap();
        phone.claim(PHONE, "iPhone", "2026-10-27").unwrap();
        let refused = phone.claim(OTHER, "iPad", "2026-10-27").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert!(
            refused.to_string().contains("by iPhone on 2026-10-26"),
            "{refused}"
        );
        // In the bucket: one sealed note under an opaque name.
        let store = phone.store().unwrap();
        let names = store.list("").unwrap();
        assert_eq!(names.len(), 1, "{names:?}");
        assert!(names[0].starts_with("j/") && !names[0].contains("phone-token"));
        let sealed = store.get(&names[0]).unwrap().unwrap();
        assert!(!String::from_utf8_lossy(&sealed).contains(PHONE));
        let claim = open_claim(&phone.keys().unwrap(), &names[0], &sealed).unwrap();
        assert_eq!(
            (claim.writer.as_str(), claim.name.as_str()),
            (PHONE, "pile · iPhone · 2026-10-26")
        );
        // Moved to another token's name, it doesn't open as that token's.
        let keys = phone.keys().unwrap();
        let elsewhere = claim_name(&keys, "ipad-token");
        assert!(open_claim(&keys, &elsewhere, &sealed).is_err());

        // Removed: a second note beside it, opening as the removal; again is fine.
        phone
            .removed("phone-token", "pile · iPhone · 2026-10-26", "2026-10-28")
            .unwrap();
        phone
            .removed("phone-token", "pile · iPhone · 2026-10-26", "2026-10-29")
            .unwrap();
        let names = store.list("j/").unwrap();
        assert_eq!(names.len(), 2, "{names:?}");
        let removal = removal_name(&keys, "phone-token");
        let note = open_claim(&keys, &removal, &store.get(&removal).unwrap().unwrap()).unwrap();
        assert_eq!(note.removed.as_deref(), Some("2026-10-28"));
        // A claim moved to the removal's name doesn't open as one.
        assert!(open_claim(&keys, &removal, &sealed).is_err());

        // The device's note stays: nothing takes it back, so the link stays used.
        assert!(
            store
                .list("j/")
                .unwrap()
                .contains(&claim_name(&keys, "phone-token"))
        );
        assert!(phone.claim(OTHER, "iPad", "2026-10-29").is_err());

        // A key entered by hand is shared by design: nothing is written.
        let elsewhere = tempfile::tempdir().unwrap();
        let shared = Connection {
            endpoint: format!("file://{}", elsewhere.path().display()),
            minted: None,
            ..phone.clone()
        };
        shared.claim(PHONE, "iPhone", "2026-10-26").unwrap();
        shared.claim(OTHER, "iPad", "2026-10-26").unwrap();
        assert!(shared.store().unwrap().list("").unwrap().is_empty());
    }

    /// Two pile processes changing the kept connection at once (the app adding one device,
    /// `pile sync invite` another), each reading it, waiting, then writing it back: under the
    /// lock, neither change is lost. A file stands in for the Keychain.
    #[test]
    fn changes_to_the_kept_connection_from_two_processes_both_stay() {
        let dir = tempfile::tempdir().unwrap();
        let (lock, kept) = (
            dir.path().join("sync-default.lock"),
            dir.path().join("kept.json"),
        );
        let start = Connection {
            key: "07".repeat(32),
            ..Connection::default()
        };
        std::fs::write(&kept, serde_json::to_vec(&start).unwrap()).unwrap();
        let add = |device: &'static str| {
            let (lock, kept) = (lock.clone(), kept.clone());
            std::thread::spawn(move || {
                locked_update(
                    &lock,
                    || {
                        Ok(Some(
                            serde_json::from_slice(&std::fs::read(&kept)?).unwrap(),
                        ))
                    },
                    |c| std::fs::write(&kept, serde_json::to_vec(c).unwrap()),
                    |c| {
                        // Long enough for the other to read the same connection, were it
                        // let in.
                        std::thread::sleep(std::time::Duration::from_millis(100));
                        c.invites.push(Invite {
                            token: format!("{device}-token"),
                            name: format!("pile · {device} · 2026-10-26 · k3f9"),
                            device: device.into(),
                        });
                        Ok(())
                    },
                )
                .unwrap()
            })
        };
        let (a, b) = (add("iPhone"), add("iPad"));
        a.join().unwrap();
        b.join().unwrap();
        let after: Connection = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
        let mut devices: Vec<&str> = after.invites.iter().map(|i| i.device.as_str()).collect();
        devices.sort();
        assert_eq!(devices, ["iPad", "iPhone"]);

        // Nothing kept: refused, and nothing written.
        let none = locked_update(&lock, || Ok(None), |_| panic!("saved"), |_| Ok(()));
        assert_eq!(none.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_token_is_only_ever_sent_over_https() {
        let at = |endpoint: &str| Connection {
            endpoint: endpoint.into(),
            bucket: "pile".into(),
            key_id: "id".into(),
            secret: "secret".into(),
            key: "00".repeat(32),
            ..Connection::default()
        };
        for endpoint in [
            "http://acct.r2.cloudflarestorage.com",
            "HTTP://acct.r2.cloudflarestorage.com",
            "ftp://host",
            "acct.r2.cloudflarestorage.com",
            "https://",
            "https:///path",
            "file://relative/path",
            "",
        ] {
            let c = at(endpoint);
            let err = Connection::from_link(&c.link()).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{endpoint}");
            assert!(c.store().is_err(), "{endpoint}");
            assert!(
                Connection::s3(endpoint, "", "pile", "k", "s").is_err(),
                "{endpoint}"
            );
        }
        assert!(Connection::from_link(&at("https://acct.r2.cloudflarestorage.com").link()).is_ok());
        assert!(Connection::from_link(&at("file:///Users/x/bucket").link()).is_ok());
        // An account id can't make the URL name another host.
        for account in ["evil.com/", "x@evil.com", "a b", "", "acct:80"] {
            assert!(
                Connection::r2(account, "pile", "k", "s").is_err(),
                "{account}"
            );
        }
        let c = Connection::r2(" acct-1 ", "pile", "k", "s").unwrap();
        assert_eq!(c.endpoint, "https://acct-1.r2.cloudflarestorage.com");
        assert_eq!(c.region(), "auto");
        // Nor can an endpoint hide another host, or carry credentials.
        for endpoint in [
            "https://user:pw@host",
            "https://host?x",
            "https://ho st",
            "https://host#x",
        ] {
            assert!(
                Connection::s3(endpoint, "", "pile", "k", "s").is_err(),
                "{endpoint}"
            );
        }
    }

    #[test]
    fn any_s3_bucket_takes_what_it_needs_and_each_problem_names_its_field() {
        let c = Connection::s3(
            " https://s3.us-west-004.backblazeb2.com/ ",
            "",
            "my-pile",
            " key ",
            " secret ",
        )
        .unwrap();
        assert_eq!(c.endpoint, "https://s3.us-west-004.backblazeb2.com");
        assert_eq!(
            (
                c.region(),
                c.bucket.as_str(),
                c.key_id.as_str(),
                c.secret.as_str()
            ),
            ("us-west-004", "my-pile", "key", "secret")
        );
        assert!(!c.virtual_host, "only AWS takes the bucket in the host");
        c.keys().unwrap();

        let aws =
            Connection::s3("https://s3.eu-west-2.amazonaws.com", "", "notes", "k", "s").unwrap();
        assert_eq!((aws.region(), aws.virtual_host), ("eu-west-2", true));
        let dotted = Connection::s3(
            "https://s3.eu-west-2.amazonaws.com",
            "",
            "my.notes",
            "k",
            "s",
        )
        .unwrap();
        assert!(
            !dotted.virtual_host,
            "AWS's certificate doesn't cover a dotted bucket's host"
        );
        let minio =
            Connection::s3("https://minio.home.example:9000", "", "pile", "k", "s").unwrap();
        assert_eq!((minio.region(), minio.virtual_host), ("us-east-1", false));
        let given = Connection::s3(
            "https://minio.home.example:9000",
            "home-1",
            "pile",
            "k",
            "s",
        )
        .unwrap();
        assert_eq!(given.region(), "home-1");
        // R2's dashboard shows the endpoint with the bucket on the end.
        let r2 = Connection::s3(
            "https://acct.r2.cloudflarestorage.com/pile",
            "",
            "",
            "k",
            "s",
        )
        .unwrap();
        assert_eq!(
            (r2.endpoint.as_str(), r2.bucket.as_str(), r2.region()),
            ("https://acct.r2.cloudflarestorage.com", "pile", "auto")
        );

        let problem = |endpoint: &str, region: &str, bucket: &str, key_id: &str, secret: &str| {
            Connection::s3(endpoint, region, bucket, key_id, secret)
                .unwrap_err()
                .to_string()
        };
        let ok = "https://s3.us-east-1.amazonaws.com";
        assert!(problem("", "", "pile", "k", "s").contains("endpoint is needed"));
        assert!(problem("http://minio:9000", "", "pile", "k", "s").contains("must be https://"));
        assert!(problem("https://host/a/b", "", "pile", "k", "s").contains("own field"));
        assert!(problem("https://host/other", "", "pile", "k", "s").contains("own field"));
        assert!(problem(ok, "", "", "k", "s").contains("bucket's name is needed"));
        for bucket in ["ab", "My-Pile", "-pile", "pile-", "pi_le", &"a".repeat(64)] {
            assert!(
                problem(ok, "", bucket, "k", "s").contains("3–63 lowercase"),
                "{bucket}"
            );
        }
        assert!(problem(ok, "us east", "pile", "k", "s").contains("region"));
        assert!(problem(ok, "", "pile", "", "s").contains("access key ID"));
        assert!(problem(ok, "", "pile", "k", " ").contains("secret access key"));
    }

    #[test]
    fn the_region_is_the_one_the_endpoint_names() {
        for (endpoint, region) in [
            ("https://acct.r2.cloudflarestorage.com", "auto"),
            ("https://acct.eu.r2.cloudflarestorage.com", "auto"),
            ("https://s3.amazonaws.com", "us-east-1"),
            ("https://s3.ap-south-1.amazonaws.com", "ap-south-1"),
            ("https://s3.dualstack.eu-west-1.amazonaws.com", "eu-west-1"),
            ("https://s3.us-west-004.backblazeb2.com", "us-west-004"),
            ("https://s3.eu-central-2.wasabisys.com", "eu-central-2"),
            ("https://s3.wasabisys.com", "us-east-1"),
            ("https://minio.local:9000", "us-east-1"),
        ] {
            assert_eq!(region_for(endpoint), region, "{endpoint}");
        }
    }

    mod bucket {
        //! `check_store` through `S3Store` against a stand-in S3 that can be told to ignore
        //! `If-None-Match` or refuse removals, and wants requests signed for one region.

        use std::collections::BTreeMap;
        use std::sync::{Arc, Mutex};

        use super::*;
        use crate::test_http::{Reply, Request, serve};

        #[derive(Clone, Copy, Default)]
        struct Quirks {
            ignores_if_none_match: bool,
            refuses_delete: bool,
            read_only: bool,
        }

        /// What the stand-in holds, by name.
        type Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

        fn fake_s3(quirks: Quirks) -> (crate::test_http::Server, Objects) {
            let objects: Objects = Arc::default();
            let kept = objects.clone();
            let error = |status, code: &str| {
                Reply::new(
                    status,
                    format!("<Error><Code>{code}</Code><Message>{code} here</Message></Error>"),
                )
            };
            let server = serve(move |r: &Request| {
                if !r.target.contains("%2Fus-west-004%2Fs3%2Faws4_request") {
                    return error(400, "AuthorizationHeaderMalformed");
                }
                let mut objects = kept.lock().unwrap();
                let key = r
                    .path()
                    .trim_start_matches("/pile")
                    .trim_start_matches('/')
                    .to_owned();
                match r.method.as_str() {
                    "GET" if r.target.contains("list-type=2") => {
                        let contents: String = objects
                            .iter()
                            .map(|(k, v)| format!("<Contents><Key>{k}</Key><LastModified>2026-10-25T00:00:00Z</LastModified><ETag>\"x\"</ETag><Size>{}</Size></Contents>", v.len()))
                            .collect();
                        Reply::new(
                            200,
                            format!(
                                "<ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\"><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
                            ),
                        )
                    }
                    "GET" => match objects.get(&key) {
                        Some(bytes) => Reply::new(200, bytes.clone()),
                        None => error(404, "NoSuchKey"),
                    },
                    "PUT" if quirks.read_only => error(403, "AccessDenied"),
                    "PUT" => {
                        let guarded =
                            r.header("if-none-match") == Some("*") && !quirks.ignores_if_none_match;
                        if guarded && objects.contains_key(&key) {
                            return error(412, "PreconditionFailed");
                        }
                        objects.insert(key, r.body.clone());
                        Reply::new(200, "")
                    }
                    "DELETE" if quirks.refuses_delete => error(403, "AccessDenied"),
                    "DELETE" => {
                        objects.remove(&key);
                        Reply::new(204, "")
                    }
                    _ => error(405, "MethodNotAllowed"),
                }
            });
            (server, objects)
        }

        fn store(url: &str, region: &str) -> S3Store {
            S3Store::new(url, region, UrlStyle::Path, "pile", "key", "secret").unwrap()
        }

        fn failed(error: &io::Error) -> (Capability, String) {
            let failed = CheckFailed::of(error).expect("a failed check says which");
            (failed.capability, error.to_string())
        }

        #[test]
        fn a_bucket_that_does_everything_passes_and_keeps_nothing() {
            let (s3, objects) = fake_s3(Quirks::default());
            check_store(&store(&s3.url, "us-west-004"), &Keys::new(&[3; 32])).unwrap();
            assert!(objects.lock().unwrap().is_empty());
            let methods: Vec<String> = s3.requests().iter().map(|r| r.method.clone()).collect();
            assert_eq!(
                methods,
                ["GET", "PUT", "PUT", "GET", "DELETE"],
                "list, write, write again, read, remove"
            );
        }

        #[test]
        fn each_missing_capability_is_named() {
            let keys = Keys::new(&[3; 32]);

            let (s3, _) = fake_s3(Quirks::default());
            let (capability, text) =
                failed(&check_store(&store(&s3.url, "auto"), &keys).unwrap_err());
            assert_eq!(capability, Capability::List);
            assert!(
                text.contains("AuthorizationHeaderMalformed") && text.contains("check the region"),
                "{text}"
            );

            let (s3, objects) = fake_s3(Quirks {
                ignores_if_none_match: true,
                ..Quirks::default()
            });
            let (capability, text) =
                failed(&check_store(&store(&s3.url, "us-west-004"), &keys).unwrap_err());
            assert_eq!(capability, Capability::WriteOnce);
            assert!(
                text.contains("If-None-Match") && text.contains("Backblaze B2 doesn't"),
                "{text}"
            );
            assert!(objects.lock().unwrap().is_empty(), "the probe is removed");

            let (s3, _) = fake_s3(Quirks {
                read_only: true,
                ..Quirks::default()
            });
            let (capability, text) =
                failed(&check_store(&store(&s3.url, "us-west-004"), &keys).unwrap_err());
            assert_eq!(capability, Capability::Write);
            assert!(text.contains("AccessDenied"), "{text}");

            let (s3, objects) = fake_s3(Quirks {
                refuses_delete: true,
                ..Quirks::default()
            });
            let (capability, text) =
                failed(&check_store(&store(&s3.url, "us-west-004"), &keys).unwrap_err());
            assert_eq!(capability, Capability::Delete);
            assert!(text.contains("allowed to delete"), "{text}");
            assert_eq!(objects.lock().unwrap().len(), 1, "left behind, and said so");
        }

        #[test]
        fn usage_is_what_the_listing_says_of_each_object() {
            let (s3, _) = fake_s3(Quirks::default());
            let store = store(&s3.url, "us-west-004");
            let h = "0123456789abcdef0123456789abcdef";
            let large = vec![7u8; (4 << 20) + 17];
            assert!(store.put_new(&format!("o/{h}"), &large).unwrap());
            assert!(store.put_new(&format!("c/{h}"), b"chunk").unwrap());
            assert!(store.put_new(&format!("probe/{h}"), b"probe").unwrap());
            let requests = s3.requests().len();
            assert_eq!(
                crate::usage(&store).unwrap(),
                crate::Usage { bytes: large.len() as u64 + 5, objects: 2 }
            );
            let read: Vec<String> = s3.requests()[requests..].iter().map(|r| r.method.clone()).collect();
            assert_eq!(read, ["GET"], "one listing, no object read");
        }

        #[test]
        fn the_bucket_goes_in_the_host_or_the_path() {
            let path = S3Store::new(
                "https://s3.us-west-004.backblazeb2.com",
                "us-west-004",
                UrlStyle::Path,
                "pile",
                "k",
                "s",
            )
            .unwrap();
            assert_eq!(
                path.url("c/x").unwrap(),
                "https://s3.us-west-004.backblazeb2.com/pile/c/x"
            );
            let aws = Connection::s3("https://s3.eu-west-2.amazonaws.com", "", "notes", "k", "s")
                .unwrap();
            let store = S3Store::new(
                &aws.endpoint,
                aws.region(),
                UrlStyle::VirtualHost,
                &aws.bucket,
                "k",
                "s",
            )
            .unwrap();
            assert_eq!(
                store.url("c/x").unwrap(),
                "https://notes.s3.eu-west-2.amazonaws.com/c/x"
            );
            aws.store().unwrap();
        }
    }

    #[test]
    fn hex_round_trips_and_refuses_what_isnt() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(from_hex(&to_hex(&bytes)).unwrap(), bytes);
        assert_eq!(to_hex(&[0x0f, 0xa0]), "0fa0");
        for bad in ["0", "zz", "0g", "é0"] {
            assert_eq!(from_hex(bad), None, "{bad}");
        }
    }
}
