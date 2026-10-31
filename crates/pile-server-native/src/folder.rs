//! A folder on the server's own disk as the bucket: the same layout as pile-sync's
//! `FolderStore` (a name is a path under the folder), so a device can always read it straight,
//! without the server.
//!
//! A write streams into a file beside where it goes, checks its length and SHA-256 against
//! the signed ones, makes it durable, and is then hard-linked into place: `link` fails when the
//! name is taken, so two writes of one name can't both land, and a partly written object never
//! appears under its name. Memory stays small whatever the size of the write.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use futures::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::Body;
use pile_server::{Bucket, Listed, Object, Page, Put, PutError};

pub struct Folder {
    root: PathBuf,
}

impl Folder {
    pub fn new(root: impl Into<PathBuf>) -> Folder {
        Folder { root: root.into() }
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        if !pile_protocol::names::valid(name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("bad name {name:?}")));
        }
        Ok(self.root.join(name))
    }
}

/// What tells one file from another written in its place: as pile-sync's `FolderStore` says it.
fn etag(meta: &std::fs::Metadata) -> String {
    format!("{}-{}-{}.{}", meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec())
}

/// A name for the file a write goes into first: hidden (listings skip it), and its own.
fn temp_beside(path: &Path) -> io::Result<PathBuf> {
    let random: [u8; 8] = pile_protocol::random()?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("object");
    Ok(path.with_file_name(format!(".pile-new-{name}-{}", pile_protocol::hex(&random))))
}

impl Bucket for Folder {
    type Body = Body;

    fn kind(&self) -> &'static str {
        "folder"
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<Body>>> {
        let path = self.path(name)?;
        let file = match tokio::fs::File::open(&path).await {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let meta = file.metadata().await?;
        let stream = tokio_util::io::ReaderStream::new(file);
        Ok(Some(Object {
            body: Body(axum::body::Body::from_stream(stream)),
            len: meta.len(),
            etag: etag(&meta),
        }))
    }

    /// The body is read whole even when the name turns out taken: a client still sending a
    /// large body would otherwise see its connection cut instead of the answer.
    async fn put_new(&self, name: &str, body: Body, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        let path = self.path(name)?;
        let dir = path.parent().expect("a name has a folder").to_owned();
        tokio::fs::create_dir_all(&dir).await?;
        let temp = temp_beside(&path)?;
        let written = async {
            let mut file = tokio::fs::OpenOptions::new().write(true).create_new(true).open(&temp).await?;
            let mut hash = Sha256::new();
            let mut seen = 0u64;
            let mut stream = body.0.into_data_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| io::Error::other(format!("reading the body: {e}")))?;
                seen += chunk.len() as u64;
                if seen > len {
                    return Ok(false);
                }
                hash.update(&chunk);
                file.write_all(&chunk).await?;
            }
            if seen != len || <[u8; 32]>::from(hash.finalize()) != sha256 {
                return Ok(false);
            }
            file.sync_all().await?;
            io::Result::Ok(true)
        };
        let result = match written.await {
            Ok(true) => {
                let (temp, path) = (temp.clone(), path.clone());
                tokio::task::spawn_blocking(move || match std::fs::hard_link(&temp, &path) {
                    Ok(()) => {
                        std::fs::File::open(path.parent().expect("a folder"))?.sync_all()?;
                        Ok(Put::Written { etag: etag(&std::fs::metadata(&path)?) })
                    }
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(Put::Taken),
                    Err(e) => Err(PutError::Io(e)),
                })
                .await
                .map_err(|e| PutError::Io(io::Error::other(e)))?
            }
            Ok(false) => Err(PutError::Mismatch),
            Err(e) => Err(PutError::Io(e)),
        };
        let _ = tokio::fs::remove_file(&temp).await;
        result
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        if !pile_protocol::names::valid_prefix(prefix) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("bad prefix {prefix:?}")));
        }
        let (root, prefix, after) = (self.root.clone(), prefix.to_owned(), after.map(str::to_owned));
        tokio::task::spawn_blocking(move || {
            let mut all = Vec::new();
            walk(&root, "", &prefix, &mut all)?;
            all.sort_by(|a, b| a.name.cmp(&b.name));
            let mut names: Vec<Listed> = all
                .into_iter()
                .filter(|l| after.as_ref().is_none_or(|a| &l.name > a))
                .take(limit + 1)
                .collect();
            let next = (names.len() > limit).then(|| {
                names.truncate(limit);
                names.last().map(|l| l.name.clone())
            });
            Ok(Page { names, next: next.flatten() })
        })
        .await
        .map_err(io::Error::other)?
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        match tokio::fs::remove_file(self.path(name)?).await {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

/// Every file under `dir` whose name (from the root) starts with `prefix`, skipping hidden
/// ones; only folders that could hold such names are entered.
fn walk(dir: &Path, rel: &str, prefix: &str, out: &mut Vec<Listed>) -> io::Result<()> {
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
        let rel = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        let kind = entry.file_type()?;
        if kind.is_dir() {
            let folder = format!("{rel}/");
            if folder.starts_with(prefix) || prefix.starts_with(&folder) {
                walk(&entry.path(), &rel, prefix, out)?;
            }
        } else if kind.is_file() && rel.starts_with(prefix) {
            let meta = entry.metadata()?;
            out.push(Listed { name: rel, etag: etag(&meta), size: meta.len() });
        }
    }
    Ok(())
}
