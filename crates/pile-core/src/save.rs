//! Atomic, durable file writes: temp file in the same folder, full sync, rename, full sync the
//! folder. A crash leaves the old file or the new one, never half of one.
//!
//! The folder gets the same full sync as the file: on APFS a plain `fsync` of a folder after a
//! rename returns in microseconds without reaching the disk, so a power cut can undo the rename.
//! Every file operation goes through `disk`, so this runs over the simulated disk in tests.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::Timestamp;

use crate::disk::{self, EntryOps, FileOps, Meta, Open};

/// A file as pile wrote or found it: enough to tell, without reading it, that it's still the same
/// file holding the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub ino: u64,
    pub mtime: Timestamp,
    pub len: u64,
}

/// Makes `dir` and any folders missing above it, flushing the folder each new one is made in
/// (`FileOps::full_sync`): a file flushed into a folder whose own entry was lost is lost with it.
/// A folder made here whose flush failed is flushed again the next time any `create_dirs` reaches
/// it (`UNENTERED`), before anything is written into it.
pub fn create_dirs(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() {
        return Ok(());
    }
    if disk::is_dir(dir) {
        return enter_unentered(dir);
    }
    create_dirs(parent_of(dir))?;
    match disk::create_dir(dir) {
        Ok(()) => {
            made(dir);
            enter(dir)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && disk::is_dir(dir) => {
            enter_unentered(dir)
        }
        Err(e) => Err(e),
    }
}

/// Names made (folders by `create_dirs`; a backup's object folders and objects) that may not be
/// on the disk: flushing the folder they're in failed, or hasn't happened yet. Anything flushed
/// into a folder whose name is lost is lost with it, so `create_dirs` reaching one, or the next
/// backup, flushes the folder it's in again. Only this process's: one killed between making a
/// folder and flushing its parent leaves an entry the next run doesn't know of
/// (`docs/PLAN-guarantees.md` §1).
static UNENTERED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// The folder `path` is in (`.` for a bare name).
fn parent_of(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Notes `path` as just made: its name isn't on the disk until the folder it's in is flushed.
pub(crate) fn made(path: &Path) {
    UNENTERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(path.to_owned());
}

/// Flushes the folder `path` is in, so its name is on the disk.
fn enter(path: &Path) -> io::Result<()> {
    let parent = parent_of(path);
    disk::sync_dir(parent)?;
    entered_in(parent);
    Ok(())
}

/// `folder` was flushed: the names made in it are on the disk.
pub(crate) fn entered_in(folder: &Path) {
    UNENTERED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|path| parent_of(path) != folder);
}

/// Flushes the folders holding names made but not yet on the disk, for names that are `scope`,
/// above it or below it, outermost first.
pub(crate) fn enter_unentered(scope: &Path) -> io::Result<()> {
    let folders: BTreeSet<PathBuf> = {
        let unentered = UNENTERED.lock().unwrap_or_else(|e| e.into_inner());
        if unentered.is_empty() {
            return Ok(());
        }
        unentered
            .iter()
            .filter(|path| scope.starts_with(path) || path.starts_with(scope))
            .map(|path| parent_of(path).to_owned())
            .collect()
    };
    for folder in folders {
        disk::sync_dir(&folder)?;
        entered_in(&folder);
    }
    Ok(())
}

pub fn stat(path: &Path) -> io::Result<Saved> {
    disk::metadata(path).map(|meta| saved(&meta))
}

fn saved(meta: &Meta) -> Saved {
    Saved {
        ino: meta.ino,
        mtime: Timestamp::new(meta.mtime, meta.mtime_nsec as i32).unwrap_or(Timestamp::UNIX_EPOCH),
        len: meta.len,
    }
}

/// The permission bits of the file at `path`, or 0o644 when there's none.
fn mode_of(path: &Path) -> u32 {
    disk::metadata(path)
        .map(|meta| meta.mode)
        .unwrap_or(0o644)
}

/// A temp file beside `name` in `dir` that no other write uses: this process's id and a count
/// make it unique, so two writes of the same file never share one. It ends in `suffix`.
fn temp_path(dir: &Path, name: &OsStr, suffix: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    dir.join(format!(".{}.{pid}-{n}{suffix}", name.to_string_lossy()))
}

/// Writes `bytes` to `path` atomically. Keeps the existing file's permissions. Creates the parent
/// folder if needed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<Saved> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    create_dirs(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let tmp = temp_path(dir, name, TEMP);
    let mode = mode_of(path);

    let result = (|| {
        let mut file = disk::open(&tmp, &Open::write().create().truncate().mode(mode))?;
        file.write_all(bytes)?;
        file.set_mode(mode)?;
        file.full_sync()?;
        drop(file);
        disk::rename(&tmp, path)?;
        disk::sync_dir(dir)
    })();
    if result.is_err() {
        let _ = disk::remove_file(&tmp);
    }
    result?;
    stat(path)
}

/// What `replace` did once the new file was in place.
#[derive(Debug)]
pub struct Replaced {
    /// The file as written, not whatever may have replaced it since.
    pub saved: Saved,
    /// Syncing the folder afterwards. The file is in place either way; until this succeeds, a
    /// crash could still bring back what was there.
    pub synced: io::Result<()>,
}

/// A swap `replace` couldn't undo (`swap_in`): the file holds the new text, and what was there
/// (another app's write) is kept beside it at `kept`. The error `replace` fails with carries it
/// (`displaced`), so the caller can take that write in rather than lose it.
#[derive(Debug)]
pub struct Displaced {
    pub kept: PathBuf,
    error: io::Error,
}

impl std::fmt::Display for Displaced {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}; what was there is kept at {}",
            self.error,
            self.kept.display()
        )
    }
}

impl std::error::Error for Displaced {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Where the file a failed `replace` displaced is kept, when that's why it failed (`Displaced`).
pub fn displaced(error: &io::Error) -> Option<&Path> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Displaced>())
        .map(|displaced| displaced.kept.as_path())
}

/// Replaces the file at `path` with `bytes`, atomically, only while what's there is what
/// `expected` says it should be: it's called with the file being replaced, or `None` when
/// there's none, at the moment of replacing. Returns `None`, leaving what's there as it was, when
/// `expected` says no. Keeps the existing file's permissions; creates the parent folder if needed.
/// Once the new file is in place it's `Some`; an error means nothing was replaced, but for one
/// that says where the file that was there is kept (it couldn't be put back).
///
/// On Apple file systems that can swap (APFS, which every Mac startup disk and every iPhone
/// has; HFS+ too) the new file is swapped in (`RENAME_SWAP`) and the old one checked once it's
/// out: a write that landed on it right up to the swap is caught, and the old file swapped back.
/// Elsewhere (FAT, exFAT, some network volumes) an existing file is checked just before the
/// rename, so a write landing between the check and the rename, a moment, is still lost; a
/// missing one is only ever created where nothing is (`rename_new`).
pub fn replace(
    path: &Path,
    bytes: &[u8],
    expected: impl Fn(Option<&Path>) -> io::Result<bool>,
) -> io::Result<Option<Replaced>> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    create_dirs(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    // Temp files an earlier save couldn't remove go first: those only, never another temp
    // beside the file (one may hold another app's text a failed save displaced).
    let mut left = Vec::new();
    LEFT_BEHIND
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(of, tmp)| {
            let mine = of == path;
            if mine {
                left.push(tmp.clone());
            }
            !mine
        });
    for tmp in left {
        discard(&tmp, path);
    }
    let tmp = temp_path(dir, name, TEMP);
    let mode = mode_of(path);
    let written = (|| -> io::Result<Saved> {
        let mut file = disk::open(&tmp, &Open::write().create().truncate().mode(mode))?;
        file.write_all(bytes)?;
        file.set_mode(mode)?;
        file.full_sync()?;
        // Renaming keeps the inode and the modification time.
        file.meta().map(|meta| saved(&meta))
    })();
    let written = match written {
        Ok(written) => written,
        Err(error) => {
            discard(&tmp, path);
            return Err(error);
        }
    };
    if !swap_in(&tmp, path, &expected)? {
        return Ok(None);
    }
    Ok(Some(Replaced {
        saved: written,
        synced: disk::sync_dir(dir),
    }))
}

/// What `temp_path` names `replace`'s and `write_atomic`'s temp files with.
const TEMP: &str = ".pile-tmp";

/// Temp files a save couldn't remove (`discard`), with the file each was a save of: the next
/// save of that file removes them (`replace`).
static LEFT_BEHIND: Mutex<BTreeSet<(PathBuf, PathBuf)>> = Mutex::new(BTreeSet::new());

/// Removes `tmp`, a temp file of a save of `path`. One that won't go is said on stderr and
/// removed on the next save of `path`, or looked at when it's opened again (`temps`).
fn discard(tmp: &Path, path: &Path) {
    match disk::remove_file(tmp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            eprintln!(
                "pile: couldn't remove {}: {error}; trying again on the next save",
                tmp.display()
            );
            LEFT_BEHIND
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert((path.to_owned(), tmp.to_owned()));
        }
        _ => {}
    }
}

/// Removes `tmp`, a temp file saves of `path` left beside it (`temps`) that holds nothing to
/// keep.
pub fn remove_temp(tmp: &Path, path: &Path) {
    discard(tmp, path);
}

/// Where text that was in `path` is kept beside it, under a name no cleaning removes
/// (`.<name>.<process>-<count>.pile-kept`).
fn kept_path(path: &Path) -> Option<PathBuf> {
    let (dir, name) = (path.parent()?, path.file_name()?);
    Some(temp_path(dir, name, KEPT))
}

/// What `kept_path` names kept files with.
const KEPT: &str = ".pile-kept";

/// Keeps `tmp`, a temp file saves of `path` left beside it (`temps`) holding text pile can't
/// account for, under a name no cleaning removes (`kept_path`), flushed into its folder. Returns
/// where it is.
pub fn keep_temp(tmp: &Path, path: &Path) -> io::Result<PathBuf> {
    let kept = kept_path(path)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    disk::rename(tmp, &kept)?;
    disk::sync_dir(parent_of(path))?;
    Ok(kept)
}

/// Temp files saves of `path` left beside it (a crash mid-save, a removal that failed, a swap
/// that couldn't be undone and then couldn't be kept): only names `temp_path` gives,
/// `.<name>.<process>-<count>.pile-tmp`. Each holds pile's text, or what another app wrote to
/// `path`: the caller tells which (`Doc::open`), then removes it (`remove_temp`) or keeps it
/// (`keep_temp`).
pub fn temps(path: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return Vec::new();
    };
    let Ok(entries) = disk::read_dir(dir) else {
        return Vec::new();
    };
    let prefix = format!(".{}.", name.to_string_lossy());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    entries
        .flatten()
        .filter(|entry| {
            EntryOps::file_name(entry)
                .to_string_lossy()
                .strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(TEMP))
                .and_then(|middle| middle.split_once('-'))
                .is_some_and(|(process, count)| digits(process) && digits(count))
        })
        .map(|entry| EntryOps::path(&entry))
        .collect()
}

/// Moves `tmp` to `path` if what's at `path` is `expected` (`replace`), and removes whatever is
/// left at `tmp`. Says whether it did.
fn swap_in(
    tmp: &Path,
    path: &Path,
    expected: &impl Fn(Option<&Path>) -> io::Result<bool>,
) -> io::Result<bool> {
    match disk::rename_swap(tmp, path) {
        Ok(()) => {
            // `tmp` now holds what `path` held until this moment.
            let held = expected(Some(tmp));
            if !matches!(held, Ok(true))
                && let Err(error) = disk::rename_swap(tmp, path)
            {
                // Couldn't put it back: it's kept beside, under a name no cleaning removes, and
                // the error says where, so the caller takes it in (`Displaced`).
                let kept = kept_path(path).unwrap_or_else(|| tmp.to_owned());
                let kept = if disk::rename(tmp, &kept).is_ok() {
                    kept
                } else {
                    tmp.to_owned()
                };
                return Err(io::Error::new(error.kind(), Displaced { kept, error }));
            }
            discard(tmp, path);
            if !matches!(held, Ok(true)) {
                // Swapped back: the folder is flushed so the undo reaches the disk with the swap.
                // Else a power cut may keep the swap and lose the undo, putting pile's text over
                // what another app wrote, with nothing else flushing the folder after.
                disk::sync_dir(parent_of(path))?;
            }
            return held;
        }
        Err(error) => match error.raw_os_error() {
            // Nothing at `path`: below.
            Some(libc::ENOENT) => {}
            // Volumes without swapping (FAT, exFAT, some network ones), and systems without
            // `renamex_np`: check, then rename, below.
            Some(libc::ENOTSUP | libc::EINVAL) => {}
            _ => {
                discard(tmp, path);
                return Err(error);
            }
        },
    }
    let moved = (|| {
        let there = disk::symlink_metadata(path).is_ok();
        if !expected(there.then_some(path))? {
            return Ok(false);
        }
        if there {
            // A write landing between the check above and this rename is lost: the one window
            // left, on volumes that can't swap.
            disk::rename(tmp, path).map(|()| true)
        } else {
            // Never over a file that appeared since.
            rename_new(tmp, path)
        }
    })();
    if !matches!(moved, Ok(true)) {
        discard(tmp, path);
    }
    moved
}

/// Writes `bytes` to a new file at `path`, atomically, unless something is already there. Returns
/// `None` when the path was taken: an existing file is never replaced, even one that appears
/// between a check and the write.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<Option<Saved>> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    create_dirs(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let tmp = temp_path(dir, name, ".pile-new");
    let result = (|| -> io::Result<bool> {
        let mut file = disk::open(&tmp, &Open::write().create().truncate().mode(0o644))?;
        file.write_all(bytes)?;
        file.full_sync()?;
        drop(file);
        let created = rename_new(&tmp, path)?;
        if created {
            disk::sync_dir(dir)?;
        }
        Ok(created)
    })();
    if !matches!(result, Ok(true)) {
        let _ = disk::remove_file(&tmp);
    }
    if result? {
        stat(path).map(Some)
    } else {
        Ok(None)
    }
}

/// Renames `from` to `to` unless `to` exists; says whether it did. Never over a file at `to`,
/// even one that appears meanwhile: an exclusive rename (`RENAME_EXCL`), else a hard link (made
/// only where nothing is), else a file created only where nothing is (`O_EXCL`) and filled from
/// `from`, which a crash part way leaves part written.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<bool> {
    match disk::rename_excl(from, to) {
        Ok(()) => return Ok(true),
        Err(error) => match error.raw_os_error() {
            Some(libc::EEXIST) => return Ok(false),
            // Volumes without an exclusive rename (some network and FAT ones), and systems
            // without `renamex_np`: below.
            Some(libc::ENOTSUP | libc::EINVAL) => {}
            _ => return Err(error),
        },
    }
    match disk::hard_link(from, to) {
        Ok(()) => return disk::remove_file(from).map(|()| true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        // Volumes without hard links: below.
        Err(_) => {}
    }
    let mut file = match disk::open(to, &Open::write().create_new()) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    io::copy(&mut disk::open(from, &Open::read())?, &mut file)?;
    file.full_sync()?;
    disk::remove_file(from).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn writes_creates_and_keeps_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/page.md");
        write_atomic(&path, b"one").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"one");

        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let left: Vec<_> = fs::read_dir(dir.path().join("nested"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["page.md"], "no temp file is left behind");
    }

    #[test]
    fn every_write_has_its_own_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let a = temp_path(dir.path(), OsStr::new("page.md"), ".pile-tmp");
        let b = temp_path(dir.path(), OsStr::new("page.md"), ".pile-tmp");
        assert_ne!(a, b);
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with(".page.md.") && name.ends_with(".pile-tmp"));
    }

    #[test]
    fn a_replace_leaves_a_file_that_is_not_the_one_expected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.md");
        fs::write(&path, b"pile wrote this").unwrap();
        let holding = |want: &'static [u8]| {
            move |there: Option<&Path>| -> io::Result<bool> {
                Ok(there.is_some_and(|there| fs::read(there).is_ok_and(|b| b == want)))
            }
        };
        let replaced = replace(&path, b"typed on", holding(b"pile wrote this"))
            .unwrap()
            .unwrap();
        replaced.synced.unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"typed on");
        assert_eq!(replaced.saved, stat(&path).unwrap());

        // Another app wrote it, right up to the moment of replacing: it stays.
        fs::write(&path, b"another app wrote this").unwrap();
        let next = replace(&path, b"typed on, more", holding(b"typed on")).unwrap();
        assert!(next.is_none());
        assert_eq!(fs::read(&path).unwrap(), b"another app wrote this");
        // Gone: it isn't made again.
        fs::remove_file(&path).unwrap();
        let next = replace(&path, b"typed on, more", holding(b"typed on")).unwrap();
        assert!(next.is_none());
        assert!(!path.exists());
        // Where no file was expected one is made, but never over one that appeared.
        let none = |there: Option<&Path>| -> io::Result<bool> { Ok(there.is_none()) };
        assert!(replace(&path, b"new", none).unwrap().is_some());
        assert!(replace(&path, b"newer", none).unwrap().is_none());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        let left: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["page.md"], "no temp file is left behind");
    }

    #[test]
    fn only_temp_files_a_save_left_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.md");
        fs::write(&path, b"page").unwrap();
        let left = [".page.md.1-17.pile-tmp", ".page.md.4242-0.pile-tmp"];
        let other = [
            ".page.md.4242-1.pile-kept",
            ".page.md.backup.pile-tmp",
            ".other.md.4242-0.pile-tmp",
            "page.md.4242-0.pile-tmp",
        ];
        for name in left.iter().chain(&other) {
            fs::write(dir.path().join(name), b"old").unwrap();
        }
        let mut found: Vec<_> = temps(&path)
            .iter()
            .map(|t| t.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        assert_eq!(found, left);
    }
}
