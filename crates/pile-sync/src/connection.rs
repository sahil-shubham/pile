//! Which bucket a pile syncs through, with what keys: kept in the Keychain on each device, never
//! in the pile (a copy of the pile mustn't carry them), and on the iPhone only on that phone (not
//! in its backups). A device joins with a link another made (`pile sync link`), which holds all
//! of it, the encryption key included: treat it as a password. A bucket is reached over HTTPS
//! only, so the token never travels in the clear.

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

    /// The bucket, if its endpoint is one pile reaches (`endpoint_ok`).
    pub fn store(&self) -> io::Result<Box<dyn Store>> {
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
                            .keys()
                            .map(|k| format!("<Contents><Key>{k}</Key><LastModified>2026-10-25T00:00:00Z</LastModified><ETag>\"x\"</ETag><Size>1</Size></Contents>"))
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
