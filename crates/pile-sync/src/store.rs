//! Where devices leave their history for each other: a bucket of write-once objects. Every name
//! is written once, by one device (`put_new`); nothing is ever overwritten, so nothing needs a
//! lock (`docs/PLAN-sync.md`, "Moving edits between devices").

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusty_s3::actions::ListObjectsV2;
use rusty_s3::actions::list_objects_v2::ListObjectsContent;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

pub trait Store: Send + Sync {
    /// Writes `bytes` at `name` unless something is already there: `true` if this wrote it.
    /// `false` says nothing about what's there: the caller reads it back to know.
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool>;
    /// The object at `name`, if there is one.
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// Every name starting with `prefix`, sorted.
    fn list(&self, prefix: &str) -> io::Result<Vec<String>>;
    /// `list`, each name with what tells the object there now from another written in its place
    /// (an ETag; a file's inode, size and time), or `None` when the store can't say.
    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        Ok(self.list(prefix)?.into_iter().map(|n| (n, None)).collect())
    }
    /// `list`, each name with its object's size in bytes, as the listing says it (no object is
    /// read). A store that can't say answers `Unsupported`.
    fn list_sized(&self, prefix: &str) -> io::Result<Vec<(String, u64)>> {
        let _ = prefix;
        Err(io::Error::new(io::ErrorKind::Unsupported, "this bucket doesn't list sizes"))
    }
    /// Removes `name` (only ever a device's own superseded manifests, and a connection's probe).
    fn delete(&self, name: &str) -> io::Result<()>;
}

/// How much of the bucket the pile takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub bytes: u64,
    pub objects: u64,
}

/// What the bucket holds, from one listing of all of it: every object but a connection check's
/// (`probe/`), which is removed as soon as it's read back.
pub fn usage(store: &dyn Store) -> io::Result<Usage> {
    let mut usage = Usage::default();
    for (name, size) in store.list_sized("")? {
        if !name.starts_with("probe/") {
            usage.bytes += size;
            usage.objects += 1;
        }
    }
    Ok(usage)
}

/// A folder as the bucket: for tests, and for carrying a pile through any synced folder.
pub struct FolderStore {
    root: PathBuf,
}

impl FolderStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        FolderStore { root: root.into() }
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        let ok = !name.is_empty()
            && name
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..");
        if !ok {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("bad name {name:?}"),
            ));
        }
        Ok(self.root.join(name))
    }

    /// Every file whose name starts with `prefix`, sorted, with its metadata; hidden ones left
    /// out.
    fn listed(&self, prefix: &str) -> io::Result<Vec<(String, std::fs::Metadata)>> {
        fn walk(
            dir: &Path,
            rel: &str,
            prefix: &str,
            out: &mut Vec<(String, std::fs::Metadata)>,
        ) -> io::Result<()> {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            };
            for entry in entries {
                let entry = entry?;
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let rel = if rel.is_empty() {
                    name
                } else {
                    format!("{rel}/{name}")
                };
                if entry.file_type()?.is_dir() {
                    walk(&entry.path(), &rel, prefix, out)?;
                } else if rel.starts_with(prefix) {
                    out.push((rel, entry.metadata()?));
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        walk(&self.root, "", prefix, &mut out)?;
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    }
}

impl Store for FolderStore {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        Ok(pile_core::save::write_new(&self.path(name)?, bytes)?.is_some())
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        match std::fs::read(self.path(name)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        Ok(self.listed(prefix)?.into_iter().map(|(name, _)| name).collect())
    }

    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        use std::os::unix::fs::MetadataExt;
        Ok(self
            .listed(prefix)?
            .into_iter()
            .map(|(name, meta)| {
                let tag = format!("{}-{}-{}.{}", meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec());
                (name, Some(tag))
            })
            .collect())
    }

    fn list_sized(&self, prefix: &str) -> io::Result<Vec<(String, u64)>> {
        Ok(self.listed(prefix)?.into_iter().map(|(name, meta)| (name, meta.len())).collect())
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        match std::fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// An S3-compatible bucket: Cloudflare R2 (`https://<account>.r2.cloudflarestorage.com`), AWS
/// S3, MinIO, or any other that honours `If-None-Match: *` on writes, as R2 does atomically
/// (`connection::check_store` finds out). Requests are signed with SigV4 for `region` (`auto` on
/// R2), and name the bucket in the path (`https://host/bucket/key`) or, `UrlStyle::VirtualHost`,
/// in the host (`https://bucket.host/key`), which AWS prefers.
pub struct S3Store {
    bucket: Bucket,
    credentials: Credentials,
    http: ureq::Agent,
}

/// How long a signed request stays valid: it's sent at once.
const SIGNED_FOR: Duration = Duration::from_secs(120);

impl S3Store {
    pub fn new(
        endpoint: &str,
        region: &str,
        style: UrlStyle,
        bucket: &str,
        key_id: &str,
        secret: &str,
    ) -> io::Result<S3Store> {
        let url = endpoint
            .parse()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("endpoint: {e}")))?;
        let bucket = Bucket::new(url, style, bucket.to_owned(), region.to_owned())
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("bucket: {e}")))?;
        Ok(S3Store {
            bucket,
            credentials: Credentials::new(key_id, secret),
            http: agent(),
        })
    }

    /// Where an object is, unsigned: what the addressing style makes of the endpoint.
    pub fn url(&self, name: &str) -> io::Result<String> {
        self.bucket
            .object_url(name)
            .map(String::from)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("{name}: {e}")))
    }

    /// Every object whose name starts with `prefix`, all pages, sorted by name.
    fn listed(&self, prefix: &str) -> io::Result<Vec<ListObjectsContent>> {
        let mut out = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut action = self.bucket.list_objects_v2(Some(&self.credentials));
            action.with_prefix(prefix);
            if let Some(token) = &token {
                action.with_continuation_token(token);
            }
            let url = action.sign(SIGNED_FOR);
            let response = self.http.get(url.as_str()).call().map_err(unreachable)?;
            let status = response.status().as_u16();
            let text = response
                .into_body()
                .read_to_string()
                .map_err(|e| io::Error::other(format!("listing: {e}")))?;
            if status != 200 {
                return Err(failed("listing", status, &text));
            }
            let page = ListObjectsV2::parse_response(&text)
                .map_err(|e| io::Error::other(format!("listing: {e}")))?;
            out.extend(page.contents);
            match page.next_continuation_token {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        out.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(out)
    }
}

/// An HTTPS client with the system's trust store, answering every status as a response.
pub(crate) fn agent() -> ureq::Agent {
    configured(None)
}

/// `agent`, answering a redirect as it is instead of following it: pile's own server never
/// sends one, and a signed request (and its body) goes to the server it was signed for only.
pub(crate) fn agent_without_redirects() -> ureq::Agent {
    configured(Some(0))
}

fn configured(redirects: Option<u32>) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    // A connection kept for each read a pull has in flight (`READS`): ureq keeps three a host
    // by default, and every other read would open a new one (a TCP and a TLS handshake: two
    // round trips more, about 0.3 s through pile's Worker from India).
    let mut config = ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_idle_connections(crate::READS)
        .max_idle_connections_per_host(crate::READS)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(120)));
    if let Some(redirects) = redirects {
        config = config.max_redirects(redirects).max_redirects_will_error(false);
    }
    config.build().into()
}

/// An S3 error answers `<Error><Code>…</Code><Message>…</Message></Error>`: those, when it's
/// that, else the start of whatever came.
fn failed(what: &str, status: u16, body: &str) -> io::Error {
    let tag = |name: &str| {
        let start = body.find(&format!("<{name}>"))? + name.len() + 2;
        let len = body[start..].find(&format!("</{name}>"))?;
        Some(body[start..start + len].trim())
    };
    let detail: String = match (tag("Code"), tag("Message")) {
        (Some(code), Some(message)) => format!("{code}: {message}"),
        (Some(code), None) => code.to_owned(),
        _ => body.trim().chars().take(300).collect(),
    };
    io::Error::other(
        format!("{what}: HTTP {status} {detail}")
            .trim_end()
            .to_owned(),
    )
}

fn unreachable(e: ureq::Error) -> io::Error {
    io::Error::other(format!("can't reach the bucket ({e})"))
}

impl Store for S3Store {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let url = self
            .bucket
            .put_object(Some(&self.credentials), name)
            .sign(SIGNED_FOR);
        let response = self
            .http
            .put(url.as_str())
            .header("If-None-Match", "*")
            .send(bytes)
            .map_err(unreachable)?;
        match response.status().as_u16() {
            200..=299 => Ok(true),
            // Already there (412), or the bucket answering a concurrent write to the same name.
            412 | 409 => Ok(false),
            status => Err(failed(
                &format!("writing {name}"),
                status,
                &response.into_body().read_to_string().unwrap_or_default(),
            )),
        }
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let url = self
            .bucket
            .get_object(Some(&self.credentials), name)
            .sign(SIGNED_FOR);
        let response = self.http.get(url.as_str()).call().map_err(unreachable)?;
        let status = response.status().as_u16();
        let mut body = response.into_body();
        match status {
            200 => body
                .with_config()
                .limit(256 * 1024 * 1024)
                .read_to_vec()
                .map(Some)
                .map_err(|e| io::Error::other(format!("reading {name}: {e}"))),
            404 => Ok(None),
            status => Err(failed(
                &format!("reading {name}"),
                status,
                &body.read_to_string().unwrap_or_default(),
            )),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        Ok(self.listed(prefix)?.into_iter().map(|o| o.key).collect())
    }

    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        Ok(self
            .listed(prefix)?
            .into_iter()
            .map(|o| (o.key, (!o.etag.is_empty()).then_some(o.etag)))
            .collect())
    }

    /// ListObjectsV2's `Size`.
    fn list_sized(&self, prefix: &str) -> io::Result<Vec<(String, u64)>> {
        Ok(self.listed(prefix)?.into_iter().map(|o| (o.key, o.size)).collect())
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        let url = self
            .bucket
            .delete_object(Some(&self.credentials), name)
            .sign(SIGNED_FOR);
        let response = self.http.delete(url.as_str()).call().map_err(unreachable)?;
        match response.status().as_u16() {
            200..=299 | 404 => Ok(()),
            status => Err(failed(
                &format!("removing {name}"),
                status,
                &response.into_body().read_to_string().unwrap_or_default(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn usage_counts_every_object_but_a_probe_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let store = FolderStore::new(dir.path());
        assert_eq!(usage(&store).unwrap(), Usage::default());
        let large = vec![7u8; (4 << 20) + 17];
        assert!(store.put_new(&format!("o/{H}"), &large).unwrap());
        assert!(store.put_new(&format!("c/{H}"), b"chunk").unwrap());
        assert!(store.put_new(&format!("m/{H}/1"), b"manifest").unwrap());
        // A connection's check, between its write and its removal.
        assert!(store.put_new(&format!("probe/{H}"), b"probe").unwrap());
        assert_eq!(
            usage(&store).unwrap(),
            Usage { bytes: large.len() as u64 + 5 + 8, objects: 3 }
        );
    }
}
