//! Which bucket a pile syncs through, with what keys: kept in the Keychain on each device, never
//! in the pile (a copy of the pile mustn't carry them). A device joins with a link another made
//! (`pile sync link`), which holds all of it, the encryption key included: treat it as a password.

use std::io;

use serde::{Deserialize, Serialize};

use crate::crypto::Keys;
use crate::store::{FolderStore, S3Store, Store};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct Connection {
    /// `https://<account id>.r2.cloudflarestorage.com` for Cloudflare R2, any other
    /// S3-compatible endpoint, or `file:///path` for a folder (one another program syncs, a
    /// disk, a test), where `bucket` and the token are unused.
    pub endpoint: String,
    pub bucket: String,
    pub key_id: String,
    pub secret: String,
    /// The master encryption key, hex.
    pub key: String,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("key_id", &self.key_id)
            .finish_non_exhaustive()
    }
}

const SERVICE: &str = "quest.pile.sync";
const LINK: &str = "pile-sync:";

impl Connection {
    /// The bucket for R2, Cloudflare's account id given.
    pub fn r2(account: &str, bucket: &str, key_id: &str, secret: &str) -> io::Result<Connection> {
        let key = Keys::generate()?;
        Ok(Connection {
            endpoint: format!("https://{}.r2.cloudflarestorage.com", account.trim()),
            bucket: bucket.trim().to_owned(),
            key_id: key_id.trim().to_owned(),
            secret: secret.trim().to_owned(),
            key: to_hex(&key),
        })
    }

    pub fn store(&self) -> io::Result<Box<dyn Store>> {
        match self.endpoint.strip_prefix("file://") {
            Some(path) => Ok(Box::new(FolderStore::new(path))),
            None => Ok(Box::new(S3Store::new(
                &self.endpoint,
                &self.bucket,
                &self.key_id,
                &self.secret,
            )?)),
        }
    }

    /// Writes, reads back and removes a probe, so a wrong account, bucket or token shows before
    /// anything is kept.
    pub fn check(&self) -> io::Result<()> {
        let store = self.store()?;
        let mut nonce = [0u8; 8];
        getrandom::getrandom(&mut nonce)
            .map_err(|e| io::Error::other(format!("no randomness: {e}")))?;
        let name = format!("probe/{}", to_hex(&nonce));
        store.put_new(&name, b"pile")?;
        let got = store.get(&name)?;
        store.delete(&name)?;
        match got {
            Some(bytes) if bytes == b"pile" => Ok(()),
            _ => Err(io::Error::other("what was written didn't read back")),
        }
    }

    /// Where it syncs, for people: the bucket, or the folder.
    pub fn place(&self) -> String {
        match self.endpoint.strip_prefix("file://") {
            Some(path) => path.to_owned(),
            None => self.bucket.clone(),
        }
    }

    pub fn keys(&self) -> io::Result<Keys> {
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
        Ok(Keys::new(&key))
    }

    /// Everything another device needs to join, as one line.
    pub fn link(&self) -> String {
        let json = serde_json::to_vec(self).expect("a connection serializes");
        format!("{LINK}{}", to_hex(&json))
    }

    pub fn from_link(link: &str) -> io::Result<Connection> {
        let bad = || io::Error::new(io::ErrorKind::InvalidInput, "that isn't a pile sync link");
        let hex = link.trim().strip_prefix(LINK).ok_or_else(bad)?;
        let json = from_hex(hex).ok_or_else(bad)?;
        serde_json::from_slice(&json).map_err(|_| bad())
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

    pub fn forget(account: &str) -> io::Result<()> {
        keychain::delete(SERVICE, account)
    }
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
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
mod keychain {
    use std::io;

    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };

    const NOT_FOUND: i32 = -25300; // errSecItemNotFound

    pub fn get(service: &str, account: &str) -> io::Result<Option<Vec<u8>>> {
        match get_generic_password(service, account) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.code() == NOT_FOUND => Ok(None),
            Err(e) => Err(io::Error::other(format!("Keychain: {e}"))),
        }
    }

    pub fn set(service: &str, account: &str, bytes: &[u8]) -> io::Result<()> {
        set_generic_password(service, account, bytes)
            .map_err(|e| io::Error::other(format!("Keychain: {e}")))
    }

    pub fn delete(service: &str, account: &str) -> io::Result<()> {
        match delete_generic_password(service, account) {
            Err(e) if e.code() != NOT_FOUND => Err(io::Error::other(format!("Keychain: {e}"))),
            _ => Ok(()),
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
mod keychain {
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
        };
        assert_eq!(Connection::from_link(&c.link()).unwrap(), c);
        assert!(Connection::from_link("pile-sync:zz").is_err());
        assert!(Connection::from_link("https://example.com").is_err());
        assert!(
            !format!("{c:?}").contains("secret"),
            "secrets stay out of logs"
        );
    }
}
