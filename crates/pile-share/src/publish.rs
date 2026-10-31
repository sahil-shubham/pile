//! The files a share is, and putting them where they're read. A share is `p/<id>/` in a bucket: `index.html` (the
//! page), its images (named by content hash), `manifest.json` (what the share holds, for listing and tidying; only
//! what the page already shows), and `indexable` while search engines may list it. A [`Publisher`] holds them: a
//! folder ([`FolderPublisher`]) now, pile's own server once connected, which serves `p/<id>/` at
//! `<server>/p/<id>/` (`docs/research/sharing.md` §3).
//!
//! Order matters, so a reader never sees a page without its pictures: new images first, then the page, then the
//! manifest; pictures the page no longer shows go last. Unsharing is the publisher's one call: the server first
//! marks the id gone for good (every address under it answers 404 from then), then deletes its files.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::id::ShareId;

/// The page.
pub const INDEX: &str = "index.html";
/// What the share holds.
pub const MANIFEST: &str = "manifest.json";
/// Present while search engines may list the page: the server then leaves out its `X-Robots-Tag: noindex`.
pub const INDEXABLE: &str = "indexable";

/// Where shares are held. Names are `p/<id>/<file>` ([`valid_name`]).
pub trait Publisher: Send + Sync {
    /// The address a share's page is read at.
    fn page_url(&self, id: &ShareId) -> String;
    /// Makes `name` hold `bytes`, replacing what's there. An image is named by its content, so one already
    /// there holds the same bytes.
    fn put(&self, name: &str, bytes: &[u8]) -> io::Result<()>;
    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>>;
    /// The names under `prefix` (`p/` or `p/<id>/`).
    fn list(&self, prefix: &str) -> io::Result<Vec<String>>;
    /// Removes `name`; nothing there is fine.
    fn delete(&self, name: &str) -> io::Result<()>;
    /// Takes the share down for good: its page and every file of it gone, its address never used again.
    fn unshare(&self, id: &ShareId) -> io::Result<()>;
}

/// What a share holds: public, beside the page, and holding nothing the page doesn't show (no file names, no
/// paths, no dates of the note).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Its format: 1.
    pub v: u32,
    /// The page's title.
    pub title: String,
    /// Every file of the share but this one and `indexable`: the page and its images.
    pub files: Vec<String>,
    /// When it was last shared (Unix seconds): when the page last changed, which its server knows anyway.
    pub updated: i64,
    /// Whether search engines may list it.
    pub index: bool,
}

/// A share, ready to publish.
#[derive(Clone, Debug)]
pub struct Bundle {
    pub id: ShareId,
    pub page: Vec<u8>,
    /// Each image's file name and bytes.
    pub images: Vec<(String, Vec<u8>)>,
    pub title: String,
    pub index: bool,
    pub updated: i64,
}

impl Bundle {
    pub fn manifest(&self) -> Manifest {
        let mut files = vec![INDEX.to_owned()];
        files.extend(self.images.iter().map(|(file, _)| file.clone()));
        Manifest {
            v: 1,
            title: self.title.clone(),
            files,
            updated: self.updated,
            index: self.index,
        }
    }
}

/// Whether `file` may be a file of a share: the page, the manifest, the marker, or an image named
/// `<32 hex>.(jpg|png|gif|webp)`.
pub fn valid_file(file: &str) -> bool {
    if matches!(file, INDEX | MANIFEST | INDEXABLE) {
        return true;
    }
    let Some((hash, extension)) = file.split_once('.') else {
        return false;
    };
    hash.len() == 32
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(extension, "jpg" | "png" | "gif" | "webp")
}

/// A share's id and file from `p/<id>/<file>`, if it is one.
pub fn valid_name(name: &str) -> Option<(ShareId, &str)> {
    let rest = name.strip_prefix("p/")?;
    let (id, file) = rest.split_once('/')?;
    let id: ShareId = id.parse().ok()?;
    valid_file(file).then_some((id, file))
}

/// Puts `bundle` up: a first share or an update of it.
pub fn publish(publisher: &dyn Publisher, bundle: &Bundle) -> io::Result<()> {
    let id = bundle.id;
    let before: Vec<String> = publisher
        .list(&id.prefix())?
        .into_iter()
        .filter_map(|name| valid_name(&name).map(|(_, file)| file.to_owned()))
        .collect();
    for (file, bytes) in &bundle.images {
        if !valid_file(file) || matches!(file.as_str(), INDEX | MANIFEST | INDEXABLE) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{file} can't be an image's name"),
            ));
        }
        if !before.contains(file) {
            publisher.put(&id.name(file), bytes)?;
        }
    }
    publisher.put(&id.name(INDEX), &bundle.page)?;
    let manifest = serde_json::to_vec_pretty(&bundle.manifest()).map_err(io::Error::other)?;
    publisher.put(&id.name(MANIFEST), &manifest)?;
    if bundle.index {
        publisher.put(&id.name(INDEXABLE), b"")?;
    } else if before.iter().any(|f| f == INDEXABLE) {
        publisher.delete(&id.name(INDEXABLE))?;
    }
    for file in &before {
        let kept = matches!(file.as_str(), INDEX | MANIFEST | INDEXABLE)
            || bundle.images.iter().any(|(f, _)| f == file);
        if !kept {
            publisher.delete(&id.name(file))?;
        }
    }
    Ok(())
}

/// Every share the publisher holds, with its manifest when it has one (a share whose manifest is missing was cut
/// off mid-publish: it can still be unshared).
pub fn shares(publisher: &dyn Publisher) -> io::Result<Vec<(ShareId, Option<Manifest>)>> {
    let mut ids: Vec<ShareId> = publisher
        .list("p/")?
        .iter()
        .filter_map(|name| valid_name(name).map(|(id, _)| id))
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .map(|id| {
            let manifest = publisher
                .get(&id.name(MANIFEST))?
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
            Ok((id, manifest))
        })
        .collect()
}

/// Shares as files in a folder, laid out as in the bucket (`<root>/p/<id>/index.html`): what pile publishes to
/// before it has a server, and a site any static host can serve as it is.
#[derive(Clone, Debug)]
pub struct FolderPublisher {
    root: PathBuf,
    /// The address the folder is served at, ending in `/`; a `file://` one opens each page's `index.html`.
    base: String,
}

impl FolderPublisher {
    /// Shares in `root`, read through `file://` addresses.
    pub fn new(root: impl Into<PathBuf>) -> FolderPublisher {
        let root = root.into();
        let base = format!(
            "file://{}/",
            root.to_string_lossy()
                .trim_end_matches('/')
                .replace(' ', "%20")
        );
        FolderPublisher { root, base }
    }

    /// Shares in `root`, served at `base` (`http://127.0.0.1:8000/`).
    pub fn served_at(root: impl Into<PathBuf>, base: &str) -> FolderPublisher {
        let base = if base.ends_with('/') {
            base.to_owned()
        } else {
            format!("{base}/")
        };
        FolderPublisher {
            root: root.into(),
            base,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        valid_name(name)
            .map(|_| self.root.join(name))
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{name} isn't a share's file"),
                )
            })
    }
}

impl Publisher for FolderPublisher {
    fn page_url(&self, id: &ShareId) -> String {
        let file = if self.base.starts_with("file:") {
            INDEX
        } else {
            ""
        };
        format!("{}p/{id}/{file}", self.base)
    }

    fn put(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.path(name)?;
        let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
        std::fs::create_dir_all(dir)?;
        // Written beside it, then renamed over it: a reader sees the old file or the new one, never half of one.
        let temp = dir.join(format!(
            ".{}.part",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("file")
        ));
        std::fs::write(&temp, bytes)?;
        std::fs::rename(&temp, &path)
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        match std::fs::read(self.path(name)?) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        let shares = self.root.join("p");
        let dirs = match std::fs::read_dir(&shares) {
            Ok(dirs) => dirs,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut names = Vec::new();
        for dir in dirs {
            let dir = dir?;
            let Some(id) = dir.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !prefix.starts_with(&format!("p/{id}/")) && !format!("p/{id}/").starts_with(prefix) {
                continue;
            }
            let Ok(files) = std::fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files {
                let file = file?;
                if let Some(file) = file.file_name().to_str() {
                    let name = format!("p/{id}/{file}");
                    if name.starts_with(prefix) && valid_name(&name).is_some() {
                        names.push(name);
                    }
                }
            }
        }
        names.sort();
        Ok(names)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        match std::fs::remove_file(self.path(name)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn unshare(&self, id: &ShareId) -> io::Result<()> {
        // The page first, so it stops being readable even if the rest fails.
        self.delete(&id.name(INDEX))?;
        match std::fs::remove_dir_all(self.root.join("p").join(id.to_string())) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(n: u8) -> (String, Vec<u8>) {
        (format!("{}.png", format!("{n:02x}").repeat(16)), vec![n; 4])
    }

    fn bundle(id: ShareId, images: Vec<(String, Vec<u8>)>, index: bool) -> Bundle {
        Bundle {
            id,
            page: b"<p>hi</p>".to_vec(),
            images,
            title: "A walk".into(),
            index,
            updated: 1_790_000_000,
        }
    }

    #[test]
    fn a_share_is_its_page_images_and_manifest_and_an_update_tidies_up() {
        let dir = tempfile::tempdir().unwrap();
        let folder = FolderPublisher::new(dir.path());
        let id = ShareId::random().unwrap();
        publish(&folder, &bundle(id, vec![image(1), image(2)], true)).unwrap();
        let files = folder.list(&id.prefix()).unwrap();
        assert_eq!(files.len(), 5, "{files:?}");
        assert!(folder.get(&id.name(INDEXABLE)).unwrap().is_some());
        let manifest: Manifest =
            serde_json::from_slice(&folder.get(&id.name(MANIFEST)).unwrap().unwrap()).unwrap();
        assert_eq!(
            manifest.files,
            vec![INDEX.to_owned(), image(1).0, image(2).0]
        );

        // Shared again with one picture changed and search engines no longer allowed.
        publish(&folder, &bundle(id, vec![image(2), image(3)], false)).unwrap();
        let files = folder.list(&id.prefix()).unwrap();
        assert!(
            !files.contains(&id.name(&image(1).0)),
            "the old picture stayed: {files:?}"
        );
        assert!(files.contains(&id.name(&image(3).0)));
        assert!(!files.contains(&id.name(INDEXABLE)));
        assert_eq!(shares(&folder).unwrap().len(), 1);
    }

    #[test]
    fn unsharing_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let folder = FolderPublisher::new(dir.path());
        let (a, b) = (ShareId::random().unwrap(), ShareId::random().unwrap());
        publish(&folder, &bundle(a, vec![image(1)], false)).unwrap();
        publish(&folder, &bundle(b, vec![], false)).unwrap();
        folder.unshare(&a).unwrap();
        assert!(folder.list(&a.prefix()).unwrap().is_empty());
        assert!(!dir.path().join("p").join(a.to_string()).exists());
        let left = shares(&folder).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].0, b);
        assert_eq!(left[0].1.as_ref().map(|m| m.title.as_str()), Some("A walk"));
        // Twice is fine.
        folder.unshare(&a).unwrap();
    }

    #[test]
    fn only_share_files_can_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let folder = FolderPublisher::new(dir.path());
        let id = ShareId::random().unwrap();
        for name in [
            "../x",
            "p/../../x",
            &format!("p/{id}/../../x"),
            &format!("p/{id}/a.html"),
            &format!("p/{id}/"),
            "p/abc/index.html",
        ] {
            assert!(folder.put(name, b"x").is_err(), "{name}");
        }
        let bad = Bundle {
            images: vec![("index.html".into(), vec![1])],
            ..bundle(id, vec![], false)
        };
        assert!(publish(&folder, &bad).is_err());
    }

    #[test]
    fn a_page_url_is_under_p() {
        let id = ShareId::from_bytes([0; 16]);
        let served = FolderPublisher::served_at("/tmp/x", "http://127.0.0.1:8000");
        assert_eq!(
            served.page_url(&id),
            format!("http://127.0.0.1:8000/p/{id}/")
        );
        let file = FolderPublisher::new("/tmp/my shares");
        assert_eq!(
            file.page_url(&id),
            format!("file:///tmp/my%20shares/p/{id}/index.html")
        );
    }
}
