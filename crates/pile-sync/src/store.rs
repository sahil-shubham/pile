//! Where devices leave their history for each other: a bucket of write-once objects. Every name
//! is written once, by one device (`put_new`); nothing is ever overwritten, so nothing needs a
//! lock (`docs/PLAN-sync.md`, "Moving edits between devices").

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

pub trait Store: Send + Sync {
    /// Writes `bytes` at `name` unless something is already there: `true` if this wrote it.
    /// `false` says nothing about what's there: the caller reads it back to know.
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool>;
    /// The object at `name`, if there is one.
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// Every name starting with `prefix`, sorted.
    fn list(&self, prefix: &str) -> io::Result<Vec<String>>;
    /// Removes `name` (only ever a device's own superseded manifests, and a connection's probe).
    fn delete(&self, name: &str) -> io::Result<()>;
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
        fn walk(dir: &Path, rel: &str, out: &mut Vec<String>) -> io::Result<()> {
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
                    walk(&entry.path(), &rel, out)?;
                } else {
                    out.push(rel);
                }
            }
            Ok(())
        }
        let mut out = Vec::new();
        walk(&self.root, "", &mut out)?;
        out.retain(|name| name.starts_with(prefix));
        out.sort();
        Ok(out)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        match std::fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// An S3-compatible bucket: Cloudflare R2 (`https://<account>.r2.cloudflarestorage.com`), or any
/// other that honours `If-None-Match: *` on writes, as R2 does atomically.
pub struct S3Store {
    bucket: Bucket,
    credentials: Credentials,
    http: ureq::Agent,
}

/// How long a signed request stays valid: it's sent at once.
const SIGNED_FOR: Duration = Duration::from_secs(120);

impl S3Store {
    pub fn new(endpoint: &str, bucket: &str, key_id: &str, secret: &str) -> io::Result<S3Store> {
        let url = endpoint
            .parse()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("endpoint: {e}")))?;
        let bucket = Bucket::new(url, UrlStyle::Path, bucket.to_owned(), "auto")
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("bucket: {e}")))?;
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::NativeTls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let http = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .into();
        Ok(S3Store {
            bucket,
            credentials: Credentials::new(key_id, secret),
            http,
        })
    }
}

fn failed(what: &str, status: u16, body: &str) -> io::Error {
    let detail: String = body.chars().take(300).collect();
    io::Error::other(format!("{what}: HTTP {status} {detail}"))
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
            out.extend(page.contents.into_iter().map(|o| o.key));
            match page.next_continuation_token {
                Some(next) => token = Some(next),
                None => break,
            }
        }
        out.sort();
        Ok(out)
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
