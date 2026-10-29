//! Atomic, durable file writes: temp file in the same folder, full sync, rename, full sync the
//! folder. A crash leaves the old file or the new one, never half of one.
//!
//! The folder gets the same full sync as the file: on APFS a plain `fsync` of a folder after a
//! rename returns in microseconds without reaching the disk, so a power cut can undo the rename.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::Timestamp;

/// A file as pile wrote or found it: enough to tell, without reading it, that it's still the same
/// file holding the same bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub ino: u64,
    pub mtime: Timestamp,
    pub len: u64,
}

/// Flushes a file's data, or a folder's entries (a rename into it), to stable storage. On macOS
/// `fsync` doesn't force the drive cache; `F_FULLFSYNC` does, and APFS takes it on a folder too.
pub fn full_sync(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: fcntl on a valid, owned descriptor.
        if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_FULLFSYNC) } != -1 {
            return Ok(());
        }
        // Some filesystems (network, FUSE) refuse F_FULLFSYNC; fall back to fsync.
    }
    file.sync_all()
}

/// Makes `dir` and any folders missing above it, flushing the folder each new one is made in
/// (`full_sync`): a file flushed into a folder whose own entry was lost is lost with it.
pub fn create_dirs(dir: &Path) -> io::Result<()> {
    if dir.as_os_str().is_empty() || dir.is_dir() {
        return Ok(());
    }
    let parent = match dir.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    create_dirs(parent)?;
    match fs::create_dir(dir) {
        Ok(()) => full_sync(&File::open(parent)?),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
        Err(e) => Err(e),
    }
}

pub fn stat(path: &Path) -> io::Result<Saved> {
    fs::metadata(path).map(|meta| saved(&meta))
}

fn saved(meta: &fs::Metadata) -> Saved {
    Saved {
        ino: meta.ino(),
        mtime: Timestamp::new(meta.mtime(), meta.mtime_nsec() as i32)
            .unwrap_or(Timestamp::UNIX_EPOCH),
        len: meta.len(),
    }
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
    let mode = fs::metadata(path)
        .map(|m| m.permissions().mode())
        .unwrap_or(0o644);

    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        full_sync(&file)?;
        drop(file);
        fs::rename(&tmp, path)?;
        full_sync(&File::open(dir)?)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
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
    // Temp files an earlier save couldn't remove go first.
    let left = LEFT_BEHIND
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(path);
    if left {
        clear_temps(path);
    }
    let tmp = temp_path(dir, name, TEMP);
    let mode = fs::metadata(path)
        .map(|m| m.permissions().mode())
        .unwrap_or(0o644);
    let written = (|| -> io::Result<Saved> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        full_sync(&file)?;
        // Renaming keeps the inode and the modification time.
        file.metadata().map(|meta| saved(&meta))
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
        synced: File::open(dir).and_then(|dir| full_sync(&dir)),
    }))
}

/// What `temp_path` names `replace`'s and `write_atomic`'s temp files with.
const TEMP: &str = ".pile-tmp";

/// Files whose temp files a save couldn't remove (`discard`): the next save of the file clears
/// them (`replace`).
static LEFT_BEHIND: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Removes `tmp`, a temp file of a save of `path`. One that won't go is said on stderr and
/// cleared on the next save of `path` or when it's opened again (`clear_temps`).
fn discard(tmp: &Path, path: &Path) {
    match fs::remove_file(tmp) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            eprintln!(
                "pile: couldn't remove {}: {error}; trying again on the next save",
                tmp.display()
            );
            LEFT_BEHIND
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(path.to_owned());
        }
        _ => {}
    }
}

/// Removes temp files saves of `path` left beside it (a crash mid-save, a removal that failed):
/// only names `temp_path` gives, `.<name>.<process>-<count>.pile-tmp`.
pub fn clear_temps(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix = format!(".{}.", name.to_string_lossy());
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    for entry in entries.flatten() {
        let file = entry.file_name();
        let file = file.to_string_lossy();
        let ours = file
            .strip_prefix(&prefix)
            .and_then(|rest| rest.strip_suffix(TEMP))
            .and_then(|middle| middle.split_once('-'))
            .is_some_and(|(process, count)| digits(process) && digits(count));
        if ours {
            discard(&entry.path(), path);
        }
    }
}

/// Moves `tmp` to `path` if what's at `path` is `expected` (`replace`), and removes whatever is
/// left at `tmp`. Says whether it did.
fn swap_in(
    tmp: &Path,
    path: &Path,
    expected: &impl Fn(Option<&Path>) -> io::Result<bool>,
) -> io::Result<bool> {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let swap = |a: &Path, b: &Path| -> io::Result<()> {
            let a = CString::new(a.as_os_str().as_bytes())?;
            let b = CString::new(b.as_os_str().as_bytes())?;
            // SAFETY: both are valid NUL-terminated paths that outlive the call.
            if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        };
        match swap(tmp, path) {
            Ok(()) => {
                // `tmp` now holds what `path` held until this moment.
                let held = expected(Some(tmp));
                if !matches!(held, Ok(true))
                    && let Err(error) = swap(tmp, path)
                {
                    // Couldn't put it back: it's kept beside, under a name no cleaning removes.
                    let kept = match (path.parent(), path.file_name()) {
                        (Some(dir), Some(name)) => temp_path(dir, name, ".pile-kept"),
                        _ => tmp.to_owned(),
                    };
                    let at = if fs::rename(tmp, &kept).is_ok() {
                        kept
                    } else {
                        tmp.to_owned()
                    };
                    return Err(io::Error::new(
                        error.kind(),
                        format!("{error}; what was there is kept at {}", at.display()),
                    ));
                }
                discard(tmp, path);
                return held;
            }
            Err(error) => match error.raw_os_error() {
                // Nothing at `path`: below.
                Some(libc::ENOENT) => {}
                // Volumes without swapping (FAT, exFAT, some network ones): check, then rename,
                // below.
                Some(libc::ENOTSUP | libc::EINVAL) => {}
                _ => {
                    discard(tmp, path);
                    return Err(error);
                }
            },
        }
    }
    let moved = (|| {
        let there = fs::symlink_metadata(path).is_ok();
        if !expected(there.then_some(path))? {
            return Ok(false);
        }
        if there {
            // A write landing between the check above and this rename is lost: the one window
            // left, on volumes that can't swap.
            fs::rename(tmp, path).map(|()| true)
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
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&tmp)?;
        file.write_all(bytes)?;
        full_sync(&file)?;
        drop(file);
        let created = rename_new(&tmp, path)?;
        if created {
            full_sync(&File::open(dir)?)?;
        }
        Ok(created)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&tmp);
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
    #[cfg(any(target_os = "macos", target_os = "ios"))]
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
            // Volumes without an exclusive rename (some network and FAT ones): below.
            Some(libc::ENOTSUP | libc::EINVAL) => {}
            _ => return Err(error),
        }
    }
    match fs::hard_link(from, to) {
        Ok(()) => return fs::remove_file(from).map(|()| true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        // Volumes without hard links: below.
        Err(_) => {}
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(to) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    };
    io::copy(&mut File::open(from)?, &mut file)?;
    full_sync(&file)?;
    fs::remove_file(from).map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn temp_files_a_save_left_are_cleared_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("page.md");
        fs::write(&path, b"page").unwrap();
        let left = [".page.md.4242-0.pile-tmp", ".page.md.1-17.pile-tmp"];
        let kept = [
            ".page.md.4242-1.pile-kept",
            ".page.md.backup.pile-tmp",
            ".other.md.4242-0.pile-tmp",
            "page.md.4242-0.pile-tmp",
        ];
        for name in left.iter().chain(&kept) {
            fs::write(dir.path().join(name), b"old").unwrap();
        }
        clear_temps(&path);
        let mut there: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        there.sort();
        let mut want: Vec<_> = kept.iter().map(|k| k.to_string()).collect();
        want.push("page.md".into());
        want.sort();
        assert_eq!(there, want);
    }
}
