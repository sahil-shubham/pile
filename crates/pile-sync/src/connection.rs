//! Which bucket a pile syncs through, with what keys: kept in the Keychain on each device, never
//! in the pile (a copy of the pile mustn't carry them), and on the iPhone only on that phone (not
//! in its backups). A device joins with a link another made (`pile sync link`), which holds all
//! of it, the encryption key included: treat it as a password. A bucket is reached over HTTPS
//! only, so the token never travels in the clear.

use std::io;

use serde::{Deserialize, Serialize};

use crate::crypto::Keys;
use crate::store::{FolderStore, S3Store, Store};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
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
        let account = account.trim();
        // Part of a host name: anything else could make the URL name another host.
        if account.is_empty()
            || !account
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a Cloudflare account id is letters and digits",
            ));
        }
        let key = Keys::generate()?;
        Ok(Connection {
            endpoint: format!("https://{account}.r2.cloudflarestorage.com"),
            bucket: bucket.trim().to_owned(),
            key_id: key_id.trim().to_owned(),
            secret: secret.trim().to_owned(),
            key: to_hex(&key),
        })
    }

    /// The bucket, if its endpoint is one pile reaches (`endpoint_ok`).
    pub fn store(&self) -> io::Result<Box<dyn Store>> {
        if !endpoint_ok(&self.endpoint) {
            return Err(not_https());
        }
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

    /// Checks the bucket takes, gives back and removes a write (`check_store`), so a wrong
    /// account, bucket, token or key shows before anything is kept.
    pub fn check(&self) -> io::Result<()> {
        check_store(self.store()?.as_ref(), &self.keys()?)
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
        let connection: Connection = serde_json::from_slice(&json).map_err(|_| bad())?;
        if !endpoint_ok(&connection.endpoint) {
            return Err(not_https());
        }
        Ok(connection)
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

/// Writes a probe, reads it back, and removes it whatever happened. The probe is random bytes
/// sealed with `keys` under an opaque name, like everything else pile writes: the bucket never
/// holds anything readable, even if the check fails part way or the removal does. A failed
/// check and a failed removal say which they were.
pub fn check_store(store: &dyn Store, keys: &Keys) -> io::Result<()> {
    let mut probe = [0u8; 32];
    getrandom::getrandom(&mut probe)
        .map_err(|e| io::Error::other(format!("no randomness: {e}")))?;
    let name = format!("probe/{}", keys.name(&format!("probe/{}", to_hex(&probe))));
    let sealed = keys.seal(&name, &probe)?;
    let checked = (|| {
        if !store.put_new(&name, &sealed)? {
            return Err(io::Error::other("the bucket said a new name was taken"));
        }
        match store.get(&name)? {
            Some(bytes) if keys.open(&name, &bytes).is_ok_and(|b| b == probe) => Ok(()),
            _ => Err(io::Error::other("what was written didn't read back")),
        }
    })();
    let removed = store.delete(&name);
    match (checked, removed) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(e), Ok(())) => Err(e),
        (Err(e), Err(r)) => Err(io::Error::new(
            e.kind(),
            format!("{e}; and the test write couldn't be removed ({r})"),
        )),
        (Ok(()), Err(r)) => Err(io::Error::new(
            r.kind(),
            format!(
                "the bucket took a test write but pile couldn't remove it ({r}); pile removes its \
                 own old manifests, so the token needs to be allowed to delete"
            ),
        )),
    }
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
mod keychain {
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

    #[test]
    fn a_token_is_only_ever_sent_over_https() {
        let at = |endpoint: &str| Connection {
            endpoint: endpoint.into(),
            bucket: "pile".into(),
            key_id: "id".into(),
            secret: "secret".into(),
            key: "00".repeat(32),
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
        }
        assert!(Connection::from_link(&at("https://acct.r2.cloudflarestorage.com").link()).is_ok());
        assert!(Connection::from_link(&at("file:///Users/x/bucket").link()).is_ok());
        // An account id can't make the URL name another host.
        for account in ["evil.com/", "x@evil.com", "a b", "", "acct:80"] {
            assert!(Connection::r2(account, "b", "k", "s").is_err(), "{account}");
        }
        let c = Connection::r2(" acct-1 ", "b", "k", "s").unwrap();
        assert_eq!(c.endpoint, "https://acct-1.r2.cloudflarestorage.com");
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
