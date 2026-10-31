//! `pile sync server …`: syncing through pile's own server from a terminal
//! (`docs/research/sync-server.md`), as Settings does. The connection (the server, this
//! device's own key, the pile's encryption key) is this device's one sync connection in the
//! Keychain (`Connection` with `server`, under `PILE_SYNC_ACCOUNT`): setting up or joining is
//! refused on a device that syncs through a bucket already, so nothing replaces that by
//! accident; moving a pile onto a server is its own, checked step (`move`, `pile_sync::moving`,
//! `docs/research/migration.md`).

use std::time::{Duration, Instant};

use pile_core::PileDir;
use pile_core::time::now;
use pile_protocol::api::Event;
use pile_protocol::device::{DeviceId, DeviceKey};
use pile_protocol::invite::{self, Invite};
use pile_sync::cloudflare::{self, Cloudflare, Session, SignIn};
use pile_sync::connection::{self, Connection};
use pile_sync::moving::{self, How, Progress, Stage, Step};
use pile_sync::server::{Doorbell, ServerStore, Woken};
use pile_sync::server_bundle::ServerBundle;
use pile_sync::{Keys, Sync, check_store, phrase};

use crate::sync::{CONSENT_TIMEOUT, account, ask_or_blank, ask_secret, ask_secret_or_blank, print_words};

const USAGE: &str = "usage: pile sync server setup | invite <device> | join | devices | remove <device> | kit | now | watch | status | forget | move [--rollback | --finish] | recover\n\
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
forget    remove this device's connection from the Keychain (nothing on the server changes)\n\
move      move this device from the bucket it syncs straight to onto pile's server in front of that same bucket, \
step by step: asks for the server's setup code (or an invite from a device already on it), or, left blank, puts \
pile's server onto the bucket with Cloudflare; nothing in the bucket is rewritten, no words are typed (the key is \
this device's), and the bucket connection is kept\n\
move --rollback   sync straight to the bucket again (the server is kept beside: `move` moves onto it again)\n\
move --finish     once every device is on the server: list the bucket's keys pile made, ask, delete them, and \
check they're gone; going back needs a new key after that\n\
recover   every device is lost: a new setup code from pile's server on Cloudflare (one consent), then this \
device joins it with the recovery words (for your own `pile-server`: `pile-server --setup`, then `setup`)";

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
            println!("{}", kit_line(&connection));
            print_words(&phrase::words(&master));
            eprintln!(
                "Write them on paper and keep it with your important papers: with the server (a new setup code \
                 from it: `pile sync server recover` for one on Cloudflare, `pile-server --setup` for your own), \
                 they bring your notes back if every device is lost. Never type them anywhere but pile."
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
            let kept = Connection::load(&account()).map_err(e)?;
            if let Some(c) = kept.as_ref().filter(|c| moving::stage(c) == Stage::Back) {
                let server = c.moving.as_deref().and_then(|s| s.server.as_ref()).map(|s| s.url.clone()).unwrap_or_default();
                println!(
                    "this device syncs straight to {} (it went back from a move); pile's server {server} is kept: \
                     `pile sync server move` moves onto it again",
                    c.place()
                );
            }
            match kept.filter(|c| c.server.is_some()) {
                None => println!("not connected to a server: `pile sync server setup`, `join`, or `move`"),
                Some(connection) => {
                    let store = connection.store_on_server()?;
                    println!("server {} · this device {}", store.server(), store.device());
                    if let Some(bucket) = connection.bucket_side() {
                        println!(
                            "moving: the bucket {} is kept beside, its key still working: `pile sync server move \
                             --rollback` goes back to it; `pile sync server move --finish` once every device is here",
                            bucket.place()
                        );
                    }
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
        Some("move") => match args.get(1).map(String::as_str) {
            None => move_onto(),
            Some("--rollback") if args.len() == 2 => move_back(),
            Some("--finish") if args.len() == 2 => move_finish(),
            _ => Err("usage: pile sync server move [--rollback | --finish]".into()),
        },
        Some("recover") => recover(),
        _ => Err(USAGE.into()),
    }
}

/// The line a recovery kit has above the words: the server, and its bucket when known.
fn kit_line(connection: &Connection) -> String {
    let server = connection.server.as_ref().map(|s| s.url.as_str()).unwrap_or_default();
    match connection.server.as_ref().and_then(|s| Some((s.bucket.as_deref()?, s.account.as_deref()))) {
        Some((bucket, Some(account))) => format!("pile's server · {server} · Cloudflare account {account} · bucket {bucket}"),
        Some((bucket, None)) => format!("pile's server · {server} · bucket {bucket}"),
        None => format!("pile's server · {server}"),
    }
}

/// Says how each of a move's steps goes, as it goes: its number and what it does, once, then
/// what came of it.
fn print_step(seen: &mut Vec<Step>, step: Step, progress: Progress) {
    if !seen.contains(&step) {
        seen.push(step);
        let n = Step::ALL.iter().position(|s| *s == step).map_or(0, |i| i + 1);
        println!("{n}/{}. {}", Step::ALL.len(), step.says());
    }
    match progress {
        Progress::Started => {}
        Progress::Done(said) => println!("     done: {said}"),
        Progress::Skipped(why) => println!("     not needed: {why}"),
        Progress::Failed(why) => println!("     STOPPED: {why}"),
        Progress::Compare(code) => println!(
            "     This device shows {code}: check the device that showed the invite shows the same, and confirm \
             there. Waiting for it…"
        ),
    }
}

/// A Cloudflare sign-in asked for in the browser (`ask` starts it), for `why`.
fn sign_in(ask: impl FnOnce(&Cloudflare) -> Result<(SignIn, String), cloudflare::Failure>, why: &str) -> Result<Session, String> {
    let client = Cloudflare::configured().ok_or(
        "This build of pile has no Cloudflare sign-in (it's built with PILE_CLOUDFLARE_CLIENT_ID): use a setup code instead.",
    )?;
    let (sign_in, url) = ask(&client).map_err(|e| e.to_string())?;
    eprintln!("Allow pile in your browser to {why}: {url}");
    let _ = std::process::Command::new("/usr/bin/open").arg(&url).status();
    sign_in.finish(&std::sync::atomic::AtomicBool::new(false), CONSENT_TIMEOUT).map_err(|e| e.to_string())
}

/// This build's server bundle, for putting pile's server on Cloudflare.
fn bundle() -> Result<ServerBundle, String> {
    match ServerBundle::shipped() {
        Some(bundle) => bundle.map_err(|e| format!("this build's server bundle doesn't read: {e}")),
        None => Err("This build of pile carries no server (pile.app does; PILE_SERVER_BUNDLE names one for a build run from target/)".into()),
    }
}

/// `pile sync server move`: from the bucket this device syncs straight to onto pile's server in
/// front of it, each step printed (`pile_sync::moving`).
fn move_onto() -> Result<(), String> {
    let current = Connection::load(&account())
        .map_err(|e| e.to_string())?
        .ok_or("this device doesn't sync: there's nothing to move (`pile sync server setup` for a new pile)")?;
    let pile = pile()?;
    let stage = moving::stage(&current);
    match stage {
        Stage::Moved => {
            return Err("this device has moved onto pile's server already: `pile sync server move --finish` once every \
                        device is there, or `pile sync server move --rollback` to go back"
                .into());
        }
        Stage::Server => return Err("this device syncs through pile's server already".into()),
        Stage::Bucket | Stage::Back => {}
    }
    println!(
        "Moving this device from {} onto pile's server in front of it. Quit pile on this device first: it syncs \
         through the connection it had when it started. This device writes as {} before and after.",
        current.place(),
        pile.writer()
    );
    let mut session: Option<Session> = None;
    let shipped;
    let how = if stage == Stage::Back {
        How::Again
    } else {
        let code = ask_secret_or_blank(&format!(
            "Setup code of pile's server in front of {} (or an invite from a device on it); blank to put pile's \
             server onto {} with Cloudflare: ",
            current.place(),
            current.place()
        ))?;
        if code.trim().is_empty() {
            if moving::on_cloudflare(&current).is_none() {
                return Err(format!("{} isn't a Cloudflare R2 bucket: put pile-server in front of it and move with its setup code", current.place()));
            }
            shipped = bundle()?;
            let signed_in = session.insert(sign_in(SignIn::onto, "put its server in front of your bucket")?);
            How::Install { session: signed_in, bundle: &shipped }
        } else {
            let code = Invite::parse(&code).map_err(|e| e.to_string())?;
            How::Code { code, wait: INVITE_WAIT }
        }
    };
    let mut seen = Vec::new();
    let prepared = moving::prepare(&current, how, &mut |step, progress| print_step(&mut seen, step, progress));
    if let Some(session) = &session {
        session.revoke();
    }
    let prepared = prepared?;
    print_step(&mut seen, Step::Switch, Progress::Started);
    let switched = Connection::update(&account(), |kept| {
        if !kept.same_place(&current) {
            return Err(std::io::Error::other("this device's connection changed meanwhile"));
        }
        *kept = prepared.connection.clone();
        Ok(())
    });
    if let Err(e) = switched {
        let mut why = format!("{e}. This device still syncs straight to {}.", current.place());
        if let Some(installed) = &prepared.installed {
            why.push_str(&format!(" pile's server {} stays up; remove it in Cloudflare's dashboard if you won't move again.", installed.name));
        }
        print_step(&mut seen, Step::Switch, Progress::Failed(why.clone()));
        return Err(why);
    }
    print_step(&mut seen, Step::Switch, Progress::Done(format!("{} is kept beside, its key still working", current.place())));
    print_step(&mut seen, Step::FirstSync, Progress::Started);
    let connection = prepared.connection;
    let synced = connection.store_on_server().and_then(|store| sync_once(&pile, &store, &connection.keys().map_err(|e| e.to_string())?));
    match synced {
        Ok(report) => {
            let said = match report.sent {
                0 => "sent nothing: everything was in the bucket already".to_owned(),
                n => format!("sent {n} chunks: writing that wasn't in the bucket yet"),
            };
            print_step(&mut seen, Step::FirstSync, Progress::Done(format!("{said}; updated {}, made {}", report.updated.len(), report.made.len())));
            for problem in &report.problems {
                eprintln!("     {problem}");
            }
        }
        Err(e) => print_step(&mut seen, Step::FirstSync, Progress::Failed(format!("{e}. `pile sync server move --rollback` goes back"))),
    }
    println!(
        "\nMoved. Check now: `pile check` against the fingerprint from before (`pile check --compare`), and \
         `pile check --bucket` (through the bucket's key, still kept). `pile sync server move --rollback` goes back. \
         Once every device is on the server, `pile sync server move --finish` deletes the bucket's old keys."
    );
    Ok(())
}

/// `pile sync server move --rollback`: straight to the bucket again, then a sync through it.
fn move_back() -> Result<(), String> {
    let current = Connection::load(&account()).map_err(|e| e.to_string())?.ok_or("this device doesn't sync")?;
    let back = moving::back(&current).map_err(|e| e.to_string())?;
    Connection::update(&account(), |kept| {
        if *kept != current {
            return Err(std::io::Error::other("this device's connection changed meanwhile: try again"));
        }
        *kept = back.clone();
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    println!("Back: this device syncs straight to {} again, with its key.", back.place());
    let store = back.store().map_err(|e| e.to_string())?;
    let keys = back.keys().map_err(|e| e.to_string())?;
    match Sync::new(&pile()?, store.as_ref(), &keys, &connection::device_name()).run(&now()) {
        Ok(report) => println!("Synced through it: sent {} chunks; updated {}, made {}", report.sent, report.updated.len(), report.made.len()),
        Err(e) => eprintln!("Syncing through it didn't work: {e}"),
    }
    let server = current.server.as_ref().map(|s| s.url.as_str()).unwrap_or_default();
    println!(
        "pile's server at {server} is kept (this device stays on its list): `pile sync server move` moves onto it \
         again. If you won't, remove its Worker in Cloudflare's dashboard; nothing of the pile is in it."
    );
    Ok(())
}

/// `pile sync server move --finish`: once every device is on the server, the bucket's old keys
/// pile made, listed, asked for, deleted (this device's last) and checked gone.
fn move_finish() -> Result<(), String> {
    let current = Connection::load(&account()).map_err(|e| e.to_string())?.ok_or("this device doesn't sync")?;
    let name = connection::device_name();
    let finishing = moving::finishing(&pile()?, &current, &name).map_err(|e| e.to_string())?;
    let bucket = current.bucket_side().map(Connection::place).unwrap_or_default();
    if !finishing.waiting.is_empty() {
        return Err(format!(
            "Not yet: {} still sync{} straight to {bucket} (or hasn't synced through pile's server since moving). \
             Move each (`pile sync server invite <name>` here, `pile sync server move` there with that invite), \
             sync it once, then finish.",
            finishing.waiting.join(", "),
            if finishing.waiting.len() == 1 { "s" } else { "" }
        ));
    }
    if finishing.account.is_none() {
        println!(
            "{bucket}'s key was entered by hand: pile didn't make it, so finishing deletes nothing. Delete it in your \
             provider's dashboard once you're sure."
        );
    } else {
        println!("Every device is on pile's server. Finishing deletes these keys to {bucket}, which pile made on Cloudflare:");
        for token in &finishing.tokens {
            let whose = if token.own { "this device's" } else { "a device this one added" };
            println!("  {} ({whose}: {})", token.name, token.device);
        }
        for adding in &finishing.unfinished {
            println!("  any key named {} (adding {} didn't finish)", adding.name, adding.device);
        }
        println!("Nothing else in your account is touched. After this, going back to the bucket takes a new key.");
    }
    let answer = ask_or_blank("Finish the move? [y/N] ")?;
    if !matches!(answer.to_lowercase().as_str(), "y" | "yes") {
        return Err("Not finished: nothing changed.".into());
    }
    let session = match finishing.account {
        Some(_) => Some(sign_in(SignIn::tokens, "delete the bucket's old keys")?),
        None => None,
    };
    let finished = moving::finish(session.as_ref(), &current, &finishing, &mut |said| println!("  {said}…"));
    if let Some(session) = &session {
        session.revoke();
    }
    let finished = finished.map_err(|e| e.to_string())?;
    Connection::update(&account(), |kept| {
        if !kept.same_place(&current) {
            return Err(std::io::Error::other("this device's connection changed meanwhile"));
        }
        *kept = finished.connection.clone();
        Ok(())
    })
    .map_err(|e| format!("The keys are deleted, but this device couldn't drop the bucket connection ({e}): run `pile sync server move --finish` again"))?;
    if finished.still_taken {
        eprintln!(
            "Cloudflare deleted this device's old key, but {bucket} still took it a minute later; R2 may take a while \
             longer to forget it."
        );
    }
    println!(
        "Finished: {} deleted{}. This device keeps no key to the bucket; it syncs through pile's server only.",
        finished.deleted.len(),
        if finished.cleaned > 0 { format!(", and {} left from adds that didn't finish", finished.cleaned) } else { String::new() }
    );
    Ok(())
}

/// `pile sync server recover`: every device is lost; a new setup code from pile's server on
/// Cloudflare (`Session::fresh_setup`, one consent), then this device joins it with the
/// recovery words, which must open the pile there.
fn recover() -> Result<(), String> {
    unconnected()?;
    let url = ask_or_blank("pile's server's address, from your recovery kit (pile-….workers.dev): ")?;
    let url = url.trim().trim_end_matches('/');
    // The kit writes it without its scheme.
    let url = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
    let (name, _) = cloudflare::worker_of(&url).ok_or(
        "That isn't a pile server on Cloudflare (https://pile-….<subdomain>.workers.dev). For your own pile-server: \
         `pile-server --setup` there, then `pile sync server setup` here.",
    )?;
    let words = ask_secret("Recovery words: ")?;
    let master = phrase::key(&words).map_err(|e| e.to_string())?;
    let shipped = bundle()?;
    let session = sign_in(SignIn::update, "give pile's server a new setup code")?;
    let setup = session.fresh_setup(&name, &url, &shipped);
    session.revoke();
    let setup = setup.map_err(|e| e.to_string())?;
    let key = DeviceKey::generate().map_err(|e| e.to_string())?;
    let store = ServerStore::setup(&setup, key.clone()).map_err(|e| e.to_string())?;
    let keys = Keys::new(&master);
    if !connection::opens_pile(&store, &keys).map_err(|e| e.to_string())? {
        return Err("These words don't open the pile on that server: check them against your kit. This device is on the \
                    server's list now; remove it from another device if you find one."
            .into());
    }
    finish(&store, &key, &master)?;
    println!("Recovered: this device is on pile's server at {} ({}). `pile sync server now` brings the notes back.", store.server(), store.device());
    Ok(())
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
    replace_earlier_self(store, &keys)?;
    Connection::on_server(store.server(), key, master).save(&account()).map_err(|e| e.to_string())
}

/// This pile's writer joined the server before as another device (its connection forgotten,
/// the app reinstalled with its writer restored): while that one's on the list, the server
/// refuses this device's writing (`prefix-held`). Says so plainly and offers to replace it.
fn replace_earlier_self(store: &ServerStore, keys: &Keys) -> Result<(), String> {
    let Ok(pile) = pile() else { return Ok(()) };
    let prefix = pile_sync::manifest_prefix(keys, pile.writer());
    let Some(earlier) = store.holder_of(&prefix).map_err(|e| e.to_string())? else { return Ok(()) };
    let name = ServerStore::device_name(keys, &earlier).unwrap_or_else(|| "the first device".into());
    eprintln!(
        "This pile already publishes on the server as {name} ({}), an earlier join of this device. While it's there, \
         the server won't take what you write here.",
        earlier.id
    );
    let answer = ask_or_blank("Replace it (remove the earlier one)? [y/N] ")?;
    if !answer.trim().eq_ignore_ascii_case("y") {
        eprintln!("Kept it: this device takes in everyone's writing, but sends nothing until it's removed (`pile sync server remove {}`).", earlier.id);
        return Ok(());
    }
    let id = DeviceId::parse(&earlier.id).ok_or("a malformed device id")?;
    store.remove(id).map_err(|e| e.to_string())?;
    eprintln!("Removed {}: this device publishes for this pile from now on.", earlier.id);
    Ok(())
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
