//! `pile sync server …`: syncing through pile's own server from a terminal
//! (`docs/research/sync-server.md`), as Settings does. The connection (the server, this
//! device's own key, the pile's encryption key) is this device's one sync connection in the
//! Keychain (`Connection` with `server`, under `PILE_SYNC_ACCOUNT`): setting up or joining is
//! refused on a device that syncs through a bucket already, so nothing replaces that by
//! accident; moving a pile onto a server waits for its own, checked step.

use std::time::{Duration, Instant};

use pile_core::PileDir;
use pile_core::time::now;
use pile_protocol::api::Event;
use pile_protocol::device::{DeviceId, DeviceKey};
use pile_protocol::invite::{self, Invite};
use pile_sync::connection::{self, Connection};
use pile_sync::server::{Doorbell, ServerStore, Woken};
use pile_sync::{Keys, Sync, check_store, phrase};

use crate::sync::{account, ask_or_blank, ask_secret, ask_secret_or_blank, print_words};

const USAGE: &str = "usage: pile sync server setup | invite <device> | join | devices | remove <device> | kit | now | watch | status | forget\n\
setup     connect this device as a server's first, with the setup code the server printed (asked for), and the pile's \
recovery words if it holds a pile already (blank for a new pile)\n\
invite    add the device named <device>: shows a QR code (and its text) that works once, for ten minutes, waits for \
that device to join, checks it's the one that scanned it, asks you to compare the code both show, and hands it the key \
sealed to it\n\
devices   the server's devices, with who added each and which were removed\n\
remove    remove a device (its id, or the start of its id, or its name): the server refuses it from its next request\n\
kit       print the 24 recovery words that open this pile if every device is lost, and the server it's on\n\
now       sync this pile once through the server\n\
watch     sync, then again whenever another device publishes (the doorbell), or every few minutes\n\
status    where this device syncs through, and whether the server answers\n\
forget    remove this device's connection from the Keychain (nothing on the server changes)";

/// How long `invite` waits for the device to join.
const INVITE_WAIT: Duration = Duration::from_secs(invite::LIFETIME as u64);

pub fn cli(args: &[String]) -> Result<(), String> {
    let e = |e: std::io::Error| e.to_string();
    match args.first().map(String::as_str) {
        Some("setup") => {
            unconnected()?;
            let code = ask_secret("Setup code: ")?;
            let setup = Invite::parse(&code).map_err(|e| e.to_string())?;
            let words = ask_secret_or_blank("Recovery words, if this pile exists already (blank for a new pile): ")?;
            let new_key = words.trim().is_empty();
            let master = if new_key {
                pile_sync::Keys::generate().map_err(e)?
            } else {
                phrase::key(&words).map_err(|e| e.to_string())?
            };
            let key = DeviceKey::generate().map_err(e)?;
            let store = ServerStore::setup(&setup, key.clone()).map_err(e)?;
            finish(&store, &key, &master)?;
            println!("Connected to pile's server at {} as its first device ({}).", store.server(), store.device());
            if new_key {
                eprintln!(
                    "This pile has a new key. Run `pile sync server kit` now and write its words on paper: if every \
                     device is lost, they're the only way to read your notes again."
                );
            }
            Ok(())
        }
        Some("kit") => {
            let (connection, server) = load()?;
            let master = connection.master().map_err(e)?;
            let answer = ask_or_blank(&format!(
                "Show the recovery words for the pile on {}? Anyone who sees them and can read that server's \
                 bucket can read your notes. [y/N] ",
                server
            ))?;
            if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
                return Err("Not shown.".into());
            }
            println!("pile's server · {server}");
            print_words(&phrase::words(&master));
            eprintln!(
                "Write them on paper and keep it with your important papers: with the server (a new setup code \
                 from it, `pile-server --setup`), they bring your notes back if every device is lost. Never type \
                 them anywhere but pile."
            );
            Ok(())
        }
        Some("invite") => {
            let name = args[1..].join(" ");
            if name.trim().is_empty() {
                return Err("`pile sync server invite <device>`: the device's name, like iPhone".into());
            }
            let (connection, _) = load()?;
            let (store, keys) = (connection.store_on_server()?, connection.keys().map_err(e)?);
            let invitation = store.invite(false, name.trim(), &keys).map_err(e)?;
            let code = invitation.code();
            if let Some((_, qr)) = pile_protocol::qr::terminal(&code) {
                println!("{qr}");
            }
            println!("{code}\n");
            eprintln!("Scan it on {name} (or paste it into `pile sync server join` there). It works once, for ten minutes.");
            let master = connection.master().map_err(e)?;
            let approve = |code: &str| {
                let answer = ask_or_blank(&format!("{name} shows a code: is it {code}? [y/N] ")).unwrap_or_default();
                matches!(answer.to_lowercase().as_str(), "y" | "yes")
            };
            let device = store.confirm(&invitation, Some(&master), INVITE_WAIT, approve).map_err(e)?;
            println!("Added {name} ({device}).");
            Ok(())
        }
        Some("join") => {
            unconnected()?;
            if args.len() > 1 {
                return Err("`pile sync server join` asks for the invite; don't type it after `join`, where your shell's history keeps it".into());
            }
            let code = ask_secret("Invite: ")?;
            let invite = Invite::parse(&code).map_err(|e| e.to_string())?;
            if invite.setup() {
                return Err("that's a server's setup code: `pile sync server setup`".into());
            }
            let key = DeviceKey::generate().map_err(e)?;
            let show = |code: &str| {
                eprintln!("This device's code is {code}: check the device that showed the invite shows the same.");
                eprintln!("Waiting for it to confirm…");
            };
            let (store, handed) = ServerStore::join(&invite, key.clone(), INVITE_WAIT, show).map_err(e)?;
            let master = handed.ok_or("the inviting device handed over no key")?;
            finish(&store, &key, &master)?;
            println!("Connected to pile's server at {} ({}).", store.server(), store.device());
            Ok(())
        }
        Some("devices") => {
            let (connection, _) = load()?;
            let (store, keys) = (connection.store_on_server()?, connection.keys().map_err(e)?);
            print_devices(&store, &keys)
        }
        Some("remove") => {
            let which = args[1..].join(" ");
            if which.trim().is_empty() {
                return Err("`pile sync server remove <device>`: its id (from `devices`), the start of it, or its name".into());
            }
            let (connection, _) = load()?;
            let (store, keys) = (connection.store_on_server()?, connection.keys().map_err(e)?);
            let devices = store.devices().map_err(e)?;
            let matching: Vec<&pile_protocol::api::Device> = devices
                .devices
                .iter()
                .filter(|d| d.removed.is_none())
                .filter(|d| d.id.starts_with(which.trim()) || ServerStore::device_name(&keys, d).as_deref() == Some(which.trim()))
                .collect();
            let target = match matching.as_slice() {
                [one] => DeviceId::parse(&one.id).ok_or("a malformed device id")?,
                [] => return Err(format!("no device of this pile's is {which:?}: `pile sync server devices`")),
                _ => return Err(format!("{which:?} is more than one device: give more of its id")),
            };
            store.remove(target).map_err(e)?;
            println!("Removed {target}. The server refuses it from now on, and every open device was told.");
            if target == store.device() {
                eprintln!("That was this device: `pile sync server forget` drops its connection.");
            }
            eprintln!("It keeps its copy of the pile and the key: protecting what you write next from it needs a new key.");
            Ok(())
        }
        Some("now") => {
            let (connection, _) = load()?;
            let (store, keys) = (connection.store_on_server()?, connection.keys().map_err(e)?);
            let report = sync_once(&pile()?, &store, &keys)?;
            println!("sent {} chunks; updated {}, made {}", report.sent, report.updated.len(), report.made.len());
            for problem in &report.problems {
                eprintln!("  {problem}");
            }
            Ok(())
        }
        Some("watch") => {
            let (connection, _) = load()?;
            // One store for every sync: it keeps the manifests' listing, so a sync that finds
            // nothing new costs the bucket nothing.
            let (pile, store, keys) = (pile()?, connection.store_on_server()?, connection.keys().map_err(e)?);
            let bell = Doorbell::open(&store);
            loop {
                match sync_once(&pile, &store, &keys) {
                    Ok(report) => println!(
                        "{}: sent {} chunks; updated {}, made {}{}",
                        now().strftime("%H:%M:%S"),
                        report.sent,
                        report.updated.len(),
                        report.made.len(),
                        if bell.is_open() { "" } else { " (no doorbell: looking every 30 s)" }
                    ),
                    Err(message) => eprintln!("{message}"),
                }
                let synced = Instant::now();
                loop {
                    match bell.next(synced) {
                        Woken::Due | Woken::Event(Event::Manifests { .. }) => break,
                        Woken::Event(Event::Removed { device, by }) if device == store.device().to_string() => {
                            return Err(format!("this device was removed from pile's server by {by}"));
                        }
                        Woken::Event(Event::Removed { device, by }) => println!("{device} was removed by {by}"),
                        Woken::Event(Event::Added { device }) => println!("{device} was added"),
                        Woken::Event(_) => {}
                    }
                }
            }
        }
        Some("status") => {
            match Connection::load(&account()).map_err(e)?.filter(|c| c.server.is_some()) {
                None => println!("not connected to a server: `pile sync server setup` or `pile sync server join`"),
                Some(connection) => {
                    let store = connection.store_on_server()?;
                    println!("server {} · this device {}", store.server(), store.device());
                    match store.hello() {
                        Ok(hello) => println!(
                            "it answers: protocols {:?}, build {}, bucket {}{}",
                            hello.protocols,
                            hello.build,
                            hello.bucket,
                            hello.bundle.map_or(String::new(), |b| format!(", bundle {b}"))
                        ),
                        Err(error) => println!("it doesn't answer: {error}"),
                    }
                }
            }
            Ok(())
        }
        Some("forget") => {
            load()?;
            Connection::forget(&account()).map_err(e)
        }
        _ => Err(USAGE.into()),
    }
}

/// This device's connection, when it's to pile's server, and the server's address.
fn load() -> Result<(Connection, String), String> {
    let connection = Connection::load(&account()).map_err(|e| e.to_string())?;
    match connection {
        Some(c) if c.server.is_some() => {
            let url = c.server.as_ref().map(|s| s.url.clone()).unwrap_or_default();
            Ok((c, url))
        }
        Some(_) => Err("this device syncs through a bucket, not pile's server: `pile sync …`".into()),
        None => Err("not connected to a server: `pile sync server setup` or `pile sync server join`".into()),
    }
}

/// Refuses to connect a device that syncs already: its connection would be replaced.
fn unconnected() -> Result<(), String> {
    match Connection::load(&account()).map_err(|e| e.to_string())? {
        None => Ok(()),
        Some(c) => Err(format!(
            "this device syncs through {} already, and connecting would replace that: `pile sync forget` first, or \
             try it on another pile with PILE_SYNC_ACCOUNT=<name>",
            c.place()
        )),
    }
}

trait OnServer {
    fn store_on_server(&self) -> Result<ServerStore, String>;
}

impl OnServer for Connection {
    fn store_on_server(&self) -> Result<ServerStore, String> {
        self.server.as_ref().ok_or("not a server connection")?.store().map_err(|e| e.to_string())
    }
}

/// Checks the server takes this device's writing as a bucket would (`check_store`, unchanged
/// through it), and that the key opens the pile there if there is one, then keeps the
/// connection.
fn finish(store: &ServerStore, key: &DeviceKey, master: &[u8; 32]) -> Result<(), String> {
    let keys = Keys::new(master);
    check_store(store, &keys).map_err(|e| format!("pile's server failed pile's test: {e}"))?;
    if connection::holds_pile(store).map_err(|e| e.to_string())? && !connection::opens_pile(store, &keys).map_err(|e| e.to_string())? {
        return Err("the server holds a pile this key doesn't open: these are another pile's words".into());
    }
    Connection::on_server(store.server(), key, master).save(&account()).map_err(|e| e.to_string())
}

fn pile() -> Result<PileDir, String> {
    PileDir::from_env().map_err(|e| e.to_string())
}

fn sync_once(pile: &PileDir, store: &ServerStore, keys: &Keys) -> Result<pile_sync::Report, String> {
    Sync::new(pile, store, keys, &connection::device_name()).run(&now()).map_err(|e| e.to_string())
}

fn print_devices(store: &ServerStore, keys: &Keys) -> Result<(), String> {
    let devices = store.devices().map_err(|e| e.to_string())?;
    let when = |t: i64| {
        jiff::Timestamp::from_second(t).map_or_else(|_| t.to_string(), |ts| ts.strftime("%Y-%m-%d %H:%M").to_string())
    };
    for d in &devices.devices {
        let name = ServerStore::device_name(keys, d).unwrap_or_else(|| "(first device)".into());
        let this = if d.id == store.device().to_string() { " · this device" } else { "" };
        let by = d.by.as_deref().map_or(String::new(), |b| format!(" by {b}"));
        let state = match &d.removed {
            Some(r) => format!(" · removed {} by {}", when(r.at), r.by),
            None => String::new(),
        };
        println!("{} {name} · added {}{by}{state}{this}", d.id, when(d.added));
    }
    Ok(())
}
