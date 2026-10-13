//! Snapshots of the whole pile into a folder you choose: an external disk, iCloud Drive, a NAS.
//!
//! ```text
//! <folder>/<pile folder name>-<first 8 chars of the pile id>/
//!   objects/<first 2 hex>/<blake3 of the file's bytes>
//!   snapshots/<UTC YYYYMMDDTHHMMSSZ>.json
//! ```
//!
//! Nothing in the folder is ever rewritten or deleted. An object is named by its content, so a file
//! that didn't change costs nothing, and a manifest is written once under a new name. Sync
//! services only ever see new files appear, so there's nothing for them to conflict on. Every
//! object is checked against its hash when it's restored.
//!
//! A snapshot covers every regular file in the pile, hidden ones and `.pile/` included (the edit
//! log and threads are history worth keeping), except `.git` folders, `.DS_Store`, pile's perf log,
//! the backup cache, pile's in-flight temp files and the backup folder itself if it's inside the
//! pile. Symlinks are skipped, never followed. `.gitignore` doesn't apply: a backup shouldn't skip
//! a file because git does.
//!
//! The pile id (a ULID in `.pile/pile-id`, made by the first snapshot) keeps two piles with the
//! same folder name apart in one backup folder.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::save::{full_sync, write_atomic};

const VERSION: u32 = 1;
/// The pile's id, in `.pile/`.
const PILE_ID: &str = "pile-id";
/// In `.pile/`: each file's size, modification time and hash at the last snapshot, so a snapshot
/// reads only the files that changed.
const CACHE: &str = "backup-cache.json";
/// Never backed up: perf samples are noise, and the cache describes the backup itself.
const SKIP_PATHS: &[&str] = &[".pile/perf.jsonl", ".pile/backup-cache.json"];
/// `save::write_atomic`'s temp files: a page mid-save, never content of its own.
const SAVE_TEMP: &str = ".pile-tmp";

/// What `snapshot` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The new snapshot's name, or `None` when every file is as the latest snapshot has it (then
    /// nothing was written to the backup folder).
    pub snapshot: Option<String>,
    pub files: usize,
    pub bytes: u64,
    /// Files read and hashed because they're new or their size or modification time changed.
    pub hashed: usize,
    pub new_objects: usize,
    pub new_bytes: u64,
}

/// One snapshot, as `list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub name: String,
    pub created: Timestamp,
    pub host: String,
    pub files: usize,
    pub bytes: u64,
}

/// What `restore` wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    pub snapshot: String,
    pub files: usize,
    pub bytes: u64,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    /// RFC 3339.
    created: String,
    host: String,
    /// Where the pile was when the snapshot was taken.
    root: String,
    /// By path.
    files: Vec<FileEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct FileEntry {
    /// Relative to the pile, `/`-separated.
    path: String,
    hash: String,
    size: u64,
    /// RFC 3339.
    modified: String,
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Cache {
    files: BTreeMap<String, Cached>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Cached {
    size: u64,
    /// Nanoseconds since the Unix epoch.
    mtime: i64,
    hash: String,
}

/// Backs up the pile at `root` into `folder`, which must exist (a disk that isn't connected is an
/// error, not a reason to start a backup on the boot disk). Writes a new snapshot only if a file
/// was added, removed or changed since the latest one.
///
/// Only files whose size or modification time changed since the last snapshot are read. pile
/// writes atomically, so a file read while it's being saved is the old or the new one, whole; a
/// file that disappears during the walk is left out.
pub fn snapshot(root: &Path, folder: &Path, now: Timestamp) -> io::Result<Outcome> {
    let root = root.canonicalize().map_err(|e| at(e, root))?;
    let folder = existing_folder(folder)?;
    let store = folder.join(store_name(&root, &pile_id(&root)?));
    let objects = store.join("objects");
    let snapshots = store.join("snapshots");
    fs::create_dir_all(&objects).map_err(|e| at(e, &objects))?;
    fs::create_dir_all(&snapshots).map_err(|e| at(e, &snapshots))?;

    let latest = latest_manifest(&snapshots)?;
    // Objects a manifest names were on disk before it was written.
    let mut present: HashSet<String> = latest
        .iter()
        .flat_map(|m| m.files.iter().map(|f| f.hash.clone()))
        .collect();
    let cache_path = root.join(".pile").join(CACHE);
    let cache: Cache = fs::read(&cache_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut next_cache = Cache::default();
    let mut files = Vec::new();
    let mut outcome = Outcome::default();
    let mut new_dirs = BTreeSet::new();

    for (path, rel) in walk(&root, &[&folder, &store])? {
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(at(e, &path)),
        };
        let mtime = meta
            .mtime()
            .saturating_mul(1_000_000_000)
            .saturating_add(meta.mtime_nsec());
        let mut size = meta.len();
        let cached = cache
            .files
            .get(&rel)
            .filter(|c| c.size == size && c.mtime == mtime && is_hash(&c.hash));
        let (mut hash, mut bytes) = match cached {
            Some(c) => (c.hash.clone(), None),
            None => {
                let Some(read) = read_file(&path)? else {
                    continue;
                };
                outcome.hashed += 1;
                size = read.len() as u64;
                (hash_of(&read), Some(read))
            }
        };
        if !present.contains(&hash) {
            if !object_path(&objects, &hash).exists() {
                // A cached hash whose object isn't here (a new backup folder): read it now.
                let read = match bytes.take() {
                    Some(read) => read,
                    None => {
                        let Some(read) = read_file(&path)? else {
                            continue;
                        };
                        outcome.hashed += 1;
                        size = read.len() as u64;
                        hash = hash_of(&read);
                        read
                    }
                };
                let dest = object_path(&objects, &hash);
                let dir = dest.parent().expect("objects have a folder");
                if !dir.exists() {
                    fs::create_dir(dir).or_else(|e| match e.kind() {
                        io::ErrorKind::AlreadyExists => Ok(()),
                        _ => Err(at(e, dir)),
                    })?;
                    new_dirs.insert(objects.clone());
                }
                if write_once(&dest, &read, false)? {
                    outcome.new_objects += 1;
                    outcome.new_bytes += size;
                    new_dirs.insert(dir.to_path_buf());
                }
            }
            present.insert(hash.clone());
        }
        outcome.files += 1;
        outcome.bytes += size;
        next_cache.files.insert(
            rel.clone(),
            Cached {
                size,
                mtime,
                hash: hash.clone(),
            },
        );
        files.push(FileEntry {
            path: rel,
            hash,
            size,
            modified: Timestamp::new(meta.mtime(), meta.mtime_nsec() as i32)
                .unwrap_or(Timestamp::UNIX_EPOCH)
                .to_string(),
        });
    }

    let unchanged = latest.as_ref().is_some_and(|m| {
        m.files
            .iter()
            .map(|f| (&f.path, &f.hash))
            .eq(files.iter().map(|f| (&f.path, &f.hash)))
    });
    if !unchanged {
        for dir in &new_dirs {
            sync_dir(dir)?;
        }
        let manifest = Manifest {
            version: VERSION,
            created: now.to_string(),
            host: hostname(),
            root: root.to_string_lossy().into_owned(),
            files,
        };
        let json = serde_json::to_vec(&manifest)?;
        let base = now.strftime("%Y%m%dT%H%M%SZ").to_string();
        // Two snapshots in one second: the second gets `-1`, and so on. The full sync flushes the
        // drive's whole cache, so the objects reach the disk before the manifest that names them.
        let mut n = 0;
        let name = loop {
            let name = if n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            if write_once(&snapshots.join(format!("{name}.json")), &json, true)? {
                break name;
            }
            n += 1;
        };
        sync_dir(&snapshots)?;
        outcome.snapshot = Some(name);
    }
    if next_cache != cache {
        let mut json = serde_json::to_vec(&next_cache)?;
        json.push(b'\n');
        write_atomic(&cache_path, &json).map_err(|e| at(e, &cache_path))?;
    }
    Ok(outcome)
}

/// The pile's snapshots in `folder`, newest first. None yet is an empty list.
pub fn list(root: &Path, folder: &Path) -> io::Result<Vec<Info>> {
    let Some(store) = find_store(root, folder)? else {
        return Ok(Vec::new());
    };
    let snapshots = store.join("snapshots");
    let mut infos = Vec::new();
    for name in names(&snapshots)?.into_iter().rev() {
        let path = snapshots.join(format!("{name}.json"));
        let manifest = read_manifest(&path)?;
        let created = manifest
            .created
            .parse()
            .map_err(|_| invalid(format!("{}: unreadable creation time", path.display())))?;
        infos.push(Info {
            name,
            created,
            host: manifest.host,
            files: manifest.files.len(),
            bytes: manifest.files.iter().map(|f| f.size).sum(),
        });
    }
    Ok(infos)
}

/// Writes the files of `snapshot` (a name from `list`, or `latest`) into `dest`, which must not
/// exist or be an empty folder: restoring never overwrites anything, the journal least of all.
/// With `paths`, only those files and the files under those folders. Each object is checked
/// against its hash before it's written; one that doesn't match is an error naming the file.
pub fn restore(
    root: &Path,
    folder: &Path,
    snapshot: &str,
    dest: &Path,
    paths: &[String],
) -> io::Result<Restored> {
    let store = find_store(root, folder)?.ok_or_else(|| {
        not_found(format!(
            "no backups of {} in {}",
            root.display(),
            folder.display()
        ))
    })?;
    let snapshots = store.join("snapshots");
    let name = if snapshot == "latest" {
        names(&snapshots)?
            .pop()
            .ok_or_else(|| not_found(format!("no snapshots in {}", store.display())))?
    } else {
        let name = snapshot.strip_suffix(".json").unwrap_or(snapshot);
        if parse_name(name).is_none() || !snapshots.join(format!("{name}.json")).exists() {
            return Err(not_found(format!("no snapshot named {snapshot}")));
        }
        name.to_owned()
    };
    let manifest = read_manifest(&snapshots.join(format!("{name}.json")))?;

    let filters: Vec<&str> = paths
        .iter()
        .map(|p| p.trim_start_matches("./").trim_end_matches('/'))
        .collect();
    let wanted: Vec<&FileEntry> = manifest
        .files
        .iter()
        .filter(|f| {
            filters.is_empty()
                || filters.iter().any(|p| {
                    p.is_empty()
                        || *p == "."
                        || f.path == *p
                        || f.path
                            .strip_prefix(p)
                            .is_some_and(|rest| rest.starts_with('/'))
                })
        })
        .collect();
    if !paths.is_empty() && wanted.is_empty() {
        return Err(not_found(format!(
            "nothing in snapshot {name} matches {}",
            paths.join(" ")
        )));
    }

    match fs::read_dir(dest) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!(
                        "{} isn't empty: restore into a new or empty folder",
                        dest.display()
                    ),
                ));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(dest).map_err(|e| at(e, dest))?
        }
        Err(e) => return Err(at(e, dest)),
    }

    let objects = store.join("objects");
    let mut restored = Restored {
        snapshot: name,
        files: 0,
        bytes: 0,
    };
    for file in wanted {
        let rel = safe_relative(&file.path)?;
        if !is_hash(&file.hash) {
            return Err(invalid(format!(
                "{}: the snapshot names no valid object",
                file.path
            )));
        }
        let object = object_path(&objects, &file.hash);
        let bytes = fs::read(&object).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("{}: backup object {}: {e}", file.path, object.display()),
            )
        })?;
        if bytes.len() as u64 != file.size || hash_of(&bytes) != file.hash {
            return Err(invalid(format!(
                "{}: backup object {} is damaged (its content doesn't match its hash)",
                file.path,
                object.display()
            )));
        }
        let target = dest.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| at(e, parent))?;
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| at(e, &target))?;
        out.write_all(&bytes).map_err(|e| at(e, &target))?;
        if let Ok(modified) = file.modified.parse::<Timestamp>() {
            out.set_modified(SystemTime::from(modified))
                .map_err(|e| at(e, &target))?;
        }
        restored.files += 1;
        restored.bytes += file.size;
    }
    Ok(restored)
}

/// Every file to back up under `root`, with its `/`-separated path relative to it, by that path.
/// Folders in `skip` aren't entered.
fn walk(root: &Path, skip: &[&Path]) -> io::Result<Vec<(PathBuf, String)>> {
    let mut out = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            // Removed since its parent was listed.
            Err(e) if e.kind() == io::ErrorKind::NotFound && dir != root => continue,
            Err(e) => return Err(at(e, &dir)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| at(e, &dir))?;
            let path = entry.path();
            // Not followed: a symlink is skipped, whatever it points to.
            let kind = entry.file_type().map_err(|e| at(e, &path))?;
            let name = entry.file_name();
            if kind.is_dir() {
                if name != ".git" && !skip.contains(&path.as_path()) {
                    dirs.push(path);
                }
                continue;
            }
            if !kind.is_file() || name == ".DS_Store" || name.to_string_lossy().ends_with(SAVE_TEMP)
            {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .ok()
                .and_then(|rel| {
                    rel.components()
                        .map(|c| c.as_os_str().to_str())
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| invalid(format!("{}: name isn't UTF-8", path.display())))?
                .join("/");
            if !SKIP_PATHS.contains(&rel.as_str()) {
                out.push((path, rel));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(out)
}

/// The pile's id from `.pile/pile-id`, made on first use.
fn pile_id(root: &Path) -> io::Result<String> {
    let path = root.join(".pile").join(PILE_ID);
    if let Some(id) = read_pile_id(&path)? {
        return Ok(id);
    }
    fs::create_dir_all(root.join(".pile")).map_err(|e| at(e, root))?;
    // Another pile process may make one at the same moment; whichever lands first is the id.
    write_once(&path, format!("{}\n", Ulid::generate()).as_bytes(), true)?;
    read_pile_id(&path)?.ok_or_else(|| not_found(format!("{}: missing", path.display())))
}

fn read_pile_id(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => {
            let id = text.trim();
            id.parse::<Ulid>()
                .map_err(|_| invalid(format!("{}: not a pile id", path.display())))?;
            Ok(Some(id.to_owned()))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(at(e, path)),
    }
}

fn pile_name(root: &Path) -> String {
    root.file_name()
        .map_or_else(|| "pile".to_owned(), |n| n.to_string_lossy().into_owned())
}

fn store_name(root: &Path, id: &str) -> String {
    format!("{}-{}", pile_name(root), &id[..8])
}

/// This pile's folder inside `folder`, if it has backups there. A pile that was lost and is being
/// restored has no id any more; then its backups are found by its folder name, if that's unique.
fn find_store(root: &Path, folder: &Path) -> io::Result<Option<PathBuf>> {
    let folder = existing_folder(folder)?;
    if let Some(id) = read_pile_id(&root.join(".pile").join(PILE_ID))? {
        let store = folder.join(store_name(root, &id));
        return Ok(store.join("snapshots").is_dir().then_some(store));
    }
    let prefix = format!("{}-", pile_name(root));
    let mut found: Vec<PathBuf> = fs::read_dir(&folder)
        .map_err(|e| at(e, &folder))?
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.len() == prefix.len() + 8 && name.starts_with(&prefix)
        })
        .map(|e| e.path())
        .filter(|p| p.join("snapshots").is_dir())
        .collect();
    match found.len() {
        0 | 1 => Ok(found.pop()),
        _ => {
            found.sort();
            Err(invalid(format!(
                "several piles named {} are backed up in {}: {}",
                pile_name(root),
                folder.display(),
                found
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )))
        }
    }
}

fn existing_folder(folder: &Path) -> io::Result<PathBuf> {
    match fs::metadata(folder) {
        Ok(meta) if meta.is_dir() => folder.canonicalize().map_err(|e| at(e, folder)),
        Ok(_) => Err(invalid(format!(
            "backup folder {} isn't a folder",
            folder.display()
        ))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(not_found(format!(
            "backup folder {} isn't there (is its disk connected?)",
            folder.display()
        ))),
        Err(e) => Err(at(e, folder)),
    }
}

/// Snapshot names in `snapshots`, oldest first.
fn names(snapshots: &Path) -> io::Result<Vec<String>> {
    let mut names: Vec<(String, u32)> = fs::read_dir(snapshots)
        .map_err(|e| at(e, snapshots))?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_str()?.strip_suffix(".json")?.to_owned();
            let n = parse_name(&name)?.1;
            Some((name, n))
        })
        .collect();
    names.sort_by(|a, b| (&a.0[..16], a.1).cmp(&(&b.0[..16], b.1)));
    Ok(names.into_iter().map(|(name, _)| name).collect())
}

/// `20261013T120000Z` → (`20261013T120000Z`, 0); `20261013T120000Z-2` → (…, 2).
fn parse_name(name: &str) -> Option<(&str, u32)> {
    let (base, n) = match name.split_once('-') {
        Some((base, n)) => (base, n.parse().ok().filter(|n| *n > 0)?),
        None => (name, 0),
    };
    let b = base.as_bytes();
    let shape = b.len() == 16
        && b[8] == b'T'
        && b[15] == b'Z'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 8 || i == 15 || c.is_ascii_digit());
    shape.then_some((base, n))
}

/// The newest snapshot that reads; one that doesn't is no reason not to take a new one.
fn latest_manifest(snapshots: &Path) -> io::Result<Option<Manifest>> {
    Ok(names(snapshots)?
        .iter()
        .rev()
        .find_map(|name| read_manifest(&snapshots.join(format!("{name}.json"))).ok()))
}

fn read_manifest(path: &Path) -> io::Result<Manifest> {
    let bytes = fs::read(path).map_err(|e| at(e, path))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| invalid(format!("{}: {e}", path.display())))?;
    if manifest.version != VERSION {
        return Err(invalid(format!(
            "{}: snapshot version {} (this pile reads {VERSION})",
            path.display(),
            manifest.version
        )));
    }
    Ok(manifest)
}

fn object_path(objects: &Path, hash: &str) -> PathBuf {
    objects.join(&hash[..2]).join(hash)
}

fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn hash_of(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

/// A manifest path as a relative path that stays inside the restore folder.
fn safe_relative(path: &str) -> io::Result<&Path> {
    let rel = Path::new(path);
    let inside = !path.is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)));
    inside
        .then_some(rel)
        .ok_or_else(|| invalid(format!("{path}: not a path inside the pile")))
}

/// The file's bytes, or `None` if it's gone. Read whole: the object must be exactly the bytes that
/// were hashed, and journal files are small.
fn read_file(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(at(e, path)),
    }
}

static TEMP: AtomicU64 = AtomicU64::new(0);

/// Writes `bytes` to `dest` unless something is already there, and says whether it wrote. The
/// bytes go to a temp file in the same folder and are renamed into place without replacing
/// anything, so `dest` is never half-written and never overwritten. `full` also flushes the
/// drive's cache (`save::full_sync`).
fn write_once(dest: &Path, bytes: &[u8], full: bool) -> io::Result<bool> {
    let dir = dest
        .parent()
        .ok_or_else(|| invalid(format!("{}: no folder", dest.display())))?;
    let name = dest.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(bytes)?;
        if full {
            full_sync(&file)?;
        } else {
            file.sync_all()?;
        }
        drop(file);
        rename_new(&tmp, dest)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&tmp);
    }
    result.map_err(|e| at(e, dest))
}

/// Renames `from` to `to` unless `to` exists; says whether it did.
fn rename_new(from: &Path, to: &Path) -> io::Result<bool> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let from = CString::new(from.as_os_str().as_bytes())?;
        let to = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: both are valid NUL-terminated paths that outlive the call.
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(true);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EEXIST) => return Ok(false),
            // Volumes without an exclusive rename (some network and FAT ones): check, then
            // rename, below.
            Some(libc::ENOTSUP | libc::EINVAL) => {}
            _ => return Err(error),
        }
    }
    if fs::symlink_metadata(to).is_ok() {
        return Ok(false);
    }
    fs::rename(from, to).map(|()| true)
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| at(e, dir))
}

fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for its whole length.
    if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

/// The error, saying which file it's about.
fn at(error: io::Error, path: &Path) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn not_found(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pile folder named `journal` and an empty backup folder, side by side.
    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let root = base.join("journal");
        let folder = base.join("backups");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&folder).unwrap();
        (dir, root, folder)
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn at_second(n: i64) -> Timestamp {
        Timestamp::from_second(1_760_000_000 + n).unwrap()
    }

    /// What a backup of `dir` would hold, by path.
    fn tree(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        walk(dir, &[])
            .unwrap()
            .into_iter()
            .map(|(path, rel)| (rel, fs::read(path).unwrap()))
            .collect()
    }

    /// The pile's folder in the backup folder.
    fn store(folder: &Path) -> PathBuf {
        let stores: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("journal-")
            })
            .collect();
        assert_eq!(stores.len(), 1, "{stores:?}");
        stores.into_iter().next().unwrap()
    }

    fn latest_paths(folder: &Path) -> Vec<String> {
        let manifest = latest_manifest(&store(folder).join("snapshots"))
            .unwrap()
            .unwrap();
        manifest.files.into_iter().map(|f| f.path).collect()
    }

    fn count_files(dir: &Path) -> usize {
        walk(dir, &[]).unwrap().len()
    }

    #[test]
    fn snapshots_restore_byte_for_byte() {
        let (dir, root, folder) = setup();
        put(&root, "days/2026-10-12.md", "one");
        put(&root, "notes/a.md", "alpha");
        put(&root, ".pile/log/doc.log", "log");
        let first = snapshot(&root, &folder, at_second(0)).unwrap();
        // Three files and the pile id (26 characters and a newline) it made.
        assert_eq!(first.files, 4);
        assert_eq!(first.hashed, 4);
        assert_eq!(first.new_objects, 4);
        assert_eq!(first.new_bytes, 11 + 27);
        let first_tree = tree(&root);
        let first_name = first.snapshot.unwrap();
        assert_eq!(first_name, "20251009T085320Z");

        put(&root, "days/2026-10-12.md", "one two");
        put(&root, "days/2026-10-13.md", "three");
        let second_tree = tree(&root);
        let second = snapshot(&root, &folder, at_second(60)).unwrap();
        assert_eq!((second.files, second.hashed, second.new_objects), (5, 2, 2));
        let second_name = second.snapshot.unwrap();

        let infos = list(&root, &folder).unwrap();
        let names: Vec<&str> = infos.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, [second_name.as_str(), first_name.as_str()]);
        assert_eq!((infos[0].files, infos[0].bytes), (5, 20 + 27));
        assert_eq!(infos[1].created, at_second(0));

        let r1 = dir.path().join("r1");
        let restored = restore(&root, &folder, &first_name, &r1, &[]).unwrap();
        assert_eq!((restored.files, restored.bytes), (4, 11 + 27));
        assert_eq!(tree(&r1), first_tree);
        let r2 = dir.path().join("r2");
        let restored = restore(&root, &folder, "latest", &r2, &[]).unwrap();
        assert_eq!(restored.snapshot, second_name);
        assert_eq!(tree(&r2), second_tree);
        // Modification times come back too.
        assert_eq!(
            fs::metadata(r2.join("notes/a.md"))
                .unwrap()
                .modified()
                .unwrap(),
            fs::metadata(root.join("notes/a.md"))
                .unwrap()
                .modified()
                .unwrap()
        );

        // Only some paths: a folder and a file.
        let r3 = dir.path().join("r3");
        let paths = ["days/".to_owned(), "notes/a.md".to_owned()];
        restore(&root, &folder, "latest", &r3, &paths).unwrap();
        let mut only = second_tree.clone();
        only.remove(".pile/log/doc.log");
        only.remove(".pile/pile-id");
        assert_eq!(tree(&r3), only);
        let missing = restore(
            &root,
            &folder,
            "latest",
            &dir.path().join("r4"),
            &["nope".into()],
        );
        assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn unchanged_files_write_nothing_and_equal_content_is_stored_once() {
        let (_dir, root, folder) = setup();
        put(&root, "a.md", "same");
        put(&root, "b/c.md", "same");
        put(&root, "d.md", "other");
        let first = snapshot(&root, &folder, at_second(0)).unwrap();
        assert_eq!((first.files, first.new_objects), (4, 3));
        let objects = store(&folder).join("objects");
        assert_eq!(count_files(&objects), 3);

        let again = snapshot(&root, &folder, at_second(60)).unwrap();
        assert_eq!(again.snapshot, None);
        assert_eq!((again.files, again.hashed, again.new_objects), (4, 0, 0));
        // A new modification time alone is read again, but the content is the same.
        File::options()
            .write(true)
            .open(root.join("a.md"))
            .unwrap()
            .set_modified(SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        let touched = snapshot(&root, &folder, at_second(120)).unwrap();
        assert_eq!((touched.snapshot, touched.hashed), (None, 1));
        assert_eq!(count_files(&store(&folder).join("snapshots")), 1);
        assert_eq!(count_files(&objects), 3);
    }

    #[test]
    fn leaves_out_git_ds_store_perf_log_specials_links_and_the_backup_folder() {
        let (_dir, root, _) = setup();
        for rel in [
            "a.md",
            ".hidden.md",
            ".pile/settings.json",
            ".pile/log/doc.log",
            ".git/HEAD",
            "code/.git/config",
            ".DS_Store",
            "notes/.DS_Store",
            ".pile/perf.jsonl",
            "days/.2026-10-13.md.pile-tmp",
            "Backups/old.md",
        ] {
            put(&root, rel, "x");
        }
        std::os::unix::fs::symlink(root.join("a.md"), root.join("link.md")).unwrap();
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(root.join("s.sock")).unwrap();
        // The backup folder inside the pile.
        let folder = root.join("Backups");

        snapshot(&root, &folder, at_second(0)).unwrap();
        assert_eq!(
            latest_paths(&folder),
            [
                ".hidden.md",
                ".pile/log/doc.log",
                ".pile/pile-id",
                ".pile/settings.json",
                "a.md"
            ]
        );
        // The cache it wrote isn't backed up either.
        assert!(root.join(".pile").join(CACHE).exists());
        put(&root, "b.md", "y");
        snapshot(&root, &folder, at_second(60)).unwrap();
        assert!(!latest_paths(&folder).contains(&format!(".pile/{CACHE}")));
    }

    #[test]
    fn a_file_whose_size_and_time_match_the_cache_is_not_read_again() {
        let (_dir, root, folder) = setup();
        put(&root, "a.md", "aaaa");
        put(&root, "b.md", "bbbb");
        snapshot(&root, &folder, at_second(0)).unwrap();

        // Same size, same modification time, different bytes: only reading it would notice.
        let path = root.join("a.md");
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        fs::write(&path, "AAAA").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let trusted = snapshot(&root, &folder, at_second(60)).unwrap();
        assert_eq!((trusted.snapshot, trusted.hashed), (None, 0));

        // A new time and it's read.
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified + std::time::Duration::from_secs(1))
            .unwrap();
        let read = snapshot(&root, &folder, at_second(120)).unwrap();
        assert_eq!((read.hashed, read.new_objects), (1, 1));
        assert!(read.snapshot.is_some());
    }

    #[test]
    fn a_tampered_object_fails_the_restore_naming_the_file() {
        let (dir, root, folder) = setup();
        put(&root, "notes/a.md", "alpha");
        snapshot(&root, &folder, at_second(0)).unwrap();
        let objects = store(&folder).join("objects");
        let object = object_path(&objects, &hash_of(b"alpha"));
        fs::write(&object, "alphb").unwrap();

        let error = restore(&root, &folder, "latest", &dir.path().join("r"), &[]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().starts_with("notes/a.md: "), "{error}");
    }

    #[test]
    fn restore_refuses_a_folder_that_has_anything_in_it() {
        let (dir, root, folder) = setup();
        put(&root, "a.md", "a");
        snapshot(&root, &folder, at_second(0)).unwrap();
        let error = restore(&root, &folder, "latest", &root, &[]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(root.join("a.md")).unwrap(), b"a");

        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        restore(&root, &folder, "latest", &empty, &[]).unwrap();
        assert_eq!(fs::read(empty.join("a.md")).unwrap(), b"a");
    }

    #[test]
    fn the_pile_id_is_made_once_and_names_the_backup() {
        let (_dir, root, folder) = setup();
        put(&root, "a.md", "a");
        snapshot(&root, &folder, at_second(0)).unwrap();
        let id = fs::read_to_string(root.join(".pile/pile-id")).unwrap();
        put(&root, "a.md", "b");
        snapshot(&root, &folder, at_second(60)).unwrap();
        assert_eq!(fs::read_to_string(root.join(".pile/pile-id")).unwrap(), id);
        let id = id.trim();
        assert!(id.parse::<Ulid>().is_ok());
        assert_eq!(
            store(&folder).file_name().unwrap().to_str().unwrap(),
            format!("journal-{}", &id[..8])
        );
    }

    #[test]
    fn snapshots_in_the_same_second_get_new_names() {
        let (_dir, root, folder) = setup();
        let names: Vec<String> = ["a", "b", "c"]
            .iter()
            .map(|text| {
                put(&root, "a.md", text);
                snapshot(&root, &folder, at_second(0))
                    .unwrap()
                    .snapshot
                    .unwrap()
            })
            .collect();
        assert_eq!(
            names,
            [
                "20251009T085320Z",
                "20251009T085320Z-1",
                "20251009T085320Z-2"
            ]
        );
        let listed: Vec<String> = list(&root, &folder)
            .unwrap()
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(
            listed,
            [
                "20251009T085320Z-2",
                "20251009T085320Z-1",
                "20251009T085320Z"
            ]
        );
    }

    #[test]
    fn a_lost_pile_is_restored_by_its_folder_name() {
        let (dir, root, folder) = setup();
        put(&root, "days/2026-10-13.md", "today");
        snapshot(&root, &folder, at_second(0)).unwrap();
        let lost = dir.path().join("elsewhere/journal");
        let restored = restore(&lost, &folder, "latest", &lost, &[]).unwrap();
        assert_eq!(restored.files, 2);
        assert_eq!(fs::read(lost.join("days/2026-10-13.md")).unwrap(), b"today");
        assert_eq!(list(&lost, &folder).unwrap().len(), 1);
    }

    #[test]
    fn a_missing_backup_folder_is_an_error_and_is_not_created() {
        let (dir, root, _) = setup();
        put(&root, "a.md", "a");
        let folder = dir.path().join("Volumes/Disk");
        let error = snapshot(&root, &folder, at_second(0)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!folder.exists());
    }
}
