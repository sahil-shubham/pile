//! Atomic, durable file writes: temp file in the same folder, full sync, rename, sync the folder.
//! A crash leaves the old file or the new one, never half of one.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::Timestamp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    pub ino: u64,
    pub mtime: Timestamp,
}

/// Flushes file data to stable storage. On macOS `fsync` doesn't force the drive cache;
/// `F_FULLFSYNC` does.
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

pub fn stat(path: &Path) -> io::Result<Saved> {
    let meta = fs::metadata(path)?;
    Ok(Saved {
        ino: meta.ino(),
        mtime: Timestamp::new(meta.mtime(), meta.mtime_nsec() as i32)
            .unwrap_or(Timestamp::UNIX_EPOCH),
    })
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
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
    let tmp = temp_path(dir, name, ".pile-tmp");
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
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result?;
    stat(path)
}

/// Writes `bytes` to a new file at `path`, atomically, unless something is already there. Returns
/// `None` when the path was taken: an existing file is never replaced, even one that appears
/// between a check and the write.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<Option<Saved>> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?;
    fs::create_dir_all(dir)?;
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
            File::open(dir)?.sync_all()?;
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

/// Renames `from` to `to` unless `to` exists; says whether it did.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<bool> {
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
}
