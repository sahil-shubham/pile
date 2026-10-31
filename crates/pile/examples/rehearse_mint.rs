//! Rehearsal only (`docs/research/migration.md` §10): gives a scratch pile that syncs straight
//! to a `pile-poc-*` R2 bucket a key pile minted, as the app's own devices have, so that
//! `pile sync server move --finish` later deletes it and checks the bucket refuses it.
//!
//! ```text
//! PILE_SYNC_ACCOUNT=pile-rehearsal-… cargo run -p pile --example rehearse_mint
//! ```
//!
//! One Cloudflare consent in the browser (`DEVICE_SCOPES`, pile's own OAuth client), then a
//! token named `pile-poc-rehearsal-<time>` for that bucket alone replaces the connection's key
//! (the pile's key stays). Refuses any Keychain account but `pile-rehearsal-*`, any bucket but
//! `pile-poc-*`, and a device mid-move.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pile_sync::cloudflare::{Cloudflare, SignIn};
use pile_sync::connection::Connection;
use pile_sync::moving::{self, Stage};

fn main() -> Result<(), String> {
    let account = std::env::var("PILE_SYNC_ACCOUNT").unwrap_or_default();
    if !account.starts_with("pile-rehearsal-") {
        return Err("PILE_SYNC_ACCOUNT must name a pile-rehearsal-* Keychain account".into());
    }
    let current = Connection::load(&account).map_err(|e| e.to_string())?.ok_or("that account holds no connection")?;
    if !current.bucket.starts_with("pile-poc-") || current.server.is_some() || moving::stage(&current) == Stage::Moved {
        return Err(format!("{account} must sync straight to a pile-poc-* bucket (moved back, or not yet moved)"));
    }
    let (cf_account, _) = moving::on_cloudflare(&current).ok_or("not an R2 bucket")?;
    let client = Cloudflare::configured().ok_or("no Cloudflare OAuth client in this build")?;
    let (sign_in, url) = SignIn::consent(&client).map_err(|e| e.to_string())?;
    eprintln!("Allow pile in your browser (one consent: make a key for {}): {url}", current.bucket);
    let _ = std::process::Command::new("/usr/bin/open").arg(&url).status();
    let session = sign_in.finish(&AtomicBool::new(false), Duration::from_secs(600)).map_err(|e| e.to_string())?;
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let name = format!("pile-poc-rehearsal-{at}");
    let rekeyed = session.rekey(&cf_account, &current, &name);
    session.revoke();
    // Plain bucket connection, nothing kept beside: `pile sync server move` then puts pile's
    // server up itself (`install_server_onto`, a consent without R2) rather than going back
    // to one a rehearsal put up before.
    let rekeyed = Connection { moving: None, ..rekeyed.map_err(|e| e.to_string())? };
    Connection::update(&account, |kept| {
        if *kept != current {
            return Err(std::io::Error::other("the connection changed meanwhile"));
        }
        *kept = rekeyed.clone();
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    println!("{account} now syncs to {} with the key {name} (id {}), minted by pile.", rekeyed.bucket, rekeyed.key_id);
    // The same key under `<account>-probe`, bucket only, so a rehearsal can ask the bucket with
    // it after `--finish` deletes it and time when it's refused.
    let probe = Connection { moving: None, ..rekeyed.clone() };
    probe.save(&format!("{account}-probe")).map_err(|e| e.to_string())?;
    Ok(())
}
