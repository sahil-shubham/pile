//! The filesystem seam: every file operation saving (`save`), the edit log (`log`), a document
//! (`doc`) and backups (`backup`) make, and those of the helpers they call (`dirty`, `format`,
//! `index`, `edits`), goes through here.
//!
//! `Fs` names the operations; `Real` is the operating system's, the code that ran before the seam,
//! unchanged. The functions below call the active implementation with static dispatch: in the app
//! it's `Real`, so each is the `std::fs` call (or `fcntl`, `renamex_np`) it replaced, inlined. In
//! tests, and with the `sim` feature (the replay crate's tests), it's `sim::Routed`: a path under
//! a simulated filesystem's root (`sim::Sim::root`) goes to that simulation, from any thread,
//! and every other path to `Real`. The simulation keeps what macOS keeps through a power cut
//! (`sim`), so the real `Doc`, `DocLog` and `save` code runs over power cuts at every step.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(any(test, feature = "sim"))]
pub mod sim;

/// What a path names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Dir,
    Symlink,
    Other,
}

/// A file's or folder's metadata, as far as pile reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meta {
    pub kind: Kind,
    pub dev: u64,
    pub ino: u64,
    pub len: u64,
    /// Permission bits and file type, as `st_mode`.
    pub mode: u32,
    /// Modification time: seconds and nanoseconds since the Unix epoch.
    pub mtime: i64,
    pub mtime_nsec: i64,
}

impl Meta {
    pub fn is_file(&self) -> bool {
        self.kind == Kind::File
    }

    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }
}

impl From<&std::fs::Metadata> for Meta {
    #[inline]
    fn from(meta: &std::fs::Metadata) -> Meta {
        use std::os::unix::fs::MetadataExt;
        let kind = meta.file_type();
        Meta {
            kind: if kind.is_file() {
                Kind::File
            } else if kind.is_dir() {
                Kind::Dir
            } else if kind.is_symlink() {
                Kind::Symlink
            } else {
                Kind::Other
            },
            dev: meta.dev(),
            ino: meta.ino(),
            len: meta.len(),
            mode: meta.mode(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
        }
    }
}

/// How to open a file: `std::fs::OpenOptions`, as a value either implementation takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Open {
    pub read: bool,
    pub write: bool,
    pub append: bool,
    pub create: bool,
    pub create_new: bool,
    pub truncate: bool,
    /// Permission bits for a file it creates (`OpenOptionsExt::mode`); 0o666 less the umask if
    /// unset.
    pub mode: Option<u32>,
}

impl Open {
    /// For reading, as `File::open`: a file, or a folder to flush.
    pub const fn read() -> Open {
        Open {
            read: true,
            write: false,
            append: false,
            create: false,
            create_new: false,
            truncate: false,
            mode: None,
        }
    }

    /// For writing, creating nothing: set the rest with the methods below.
    pub const fn write() -> Open {
        Open {
            read: false,
            write: true,
            append: false,
            create: false,
            create_new: false,
            truncate: false,
            mode: None,
        }
    }

    pub const fn append(mut self) -> Open {
        self.append = true;
        self
    }

    pub const fn create(mut self) -> Open {
        self.create = true;
        self
    }

    pub const fn create_new(mut self) -> Open {
        self.create_new = true;
        self
    }

    pub const fn truncate(mut self) -> Open {
        self.truncate = true;
        self
    }

    pub const fn mode(mut self, mode: u32) -> Open {
        self.mode = Some(mode);
        self
    }
}

/// An open file (or folder, opened to flush it).
pub trait FileOps: Read + Write {
    fn meta(&self) -> io::Result<Meta>;
    fn set_len(&self, len: u64) -> io::Result<()>;
    /// Its permission bits (`set_permissions`).
    fn set_mode(&self, mode: u32) -> io::Result<()>;
    fn set_modified(&self, time: SystemTime) -> io::Result<()>;
    /// `fsync` (`sync_all`): on macOS it reaches the drive's cache, not the disk.
    fn sync(&self) -> io::Result<()>;
    /// Flushes the file's data, or a folder's entries, to stable storage: `F_FULLFSYNC` on
    /// macOS, which drains the drive's cache too; `fsync` where it's refused (network volumes,
    /// FUSE) and elsewhere.
    fn full_sync(&self) -> io::Result<()>;
}

/// An entry `read_dir` lists.
pub trait EntryOps {
    fn path(&self) -> PathBuf;
    fn file_name(&self) -> OsString;
    /// What it is, not following a symlink.
    fn kind(&self) -> io::Result<Kind>;
}

/// The filesystem operations pile makes. Errors carry the OS's error codes where callers look at
/// them (`ENOENT`, `EEXIST`, `ENOTSUP`, `EINVAL`).
pub trait Fs {
    type File: FileOps;
    type Entry: EntryOps;
    type Entries: Iterator<Item = io::Result<Self::Entry>>;

    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    /// Following a symlink.
    fn metadata(&self, path: &Path) -> io::Result<Meta>;
    /// Not following one.
    fn symlink_metadata(&self, path: &Path) -> io::Result<Meta>;
    fn open(&self, path: &Path, how: &Open) -> io::Result<Self::File>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Swaps two names atomically (`renamex_np` with `RENAME_SWAP`). `ENOTSUP` or `EINVAL` where
    /// the volume can't.
    fn rename_swap(&self, a: &Path, b: &Path) -> io::Result<()>;
    /// Renames unless `to` exists (`renamex_np` with `RENAME_EXCL`): `EEXIST` if it does,
    /// `ENOTSUP` or `EINVAL` where the volume can't.
    fn rename_excl(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn create_dir(&self, path: &Path) -> io::Result<()>;
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
    fn read_dir(&self, path: &Path) -> io::Result<Self::Entries>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
}

/// The operating system's filesystem.
#[derive(Clone, Copy, Debug, Default)]
pub struct Real;

impl FileOps for std::fs::File {
    #[inline]
    fn meta(&self) -> io::Result<Meta> {
        self.metadata().map(|meta| Meta::from(&meta))
    }

    #[inline]
    fn set_len(&self, len: u64) -> io::Result<()> {
        std::fs::File::set_len(self, len)
    }

    #[inline]
    fn set_mode(&self, mode: u32) -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        self.set_permissions(std::fs::Permissions::from_mode(mode))
    }

    #[inline]
    fn set_modified(&self, time: SystemTime) -> io::Result<()> {
        std::fs::File::set_modified(self, time)
    }

    #[inline]
    fn sync(&self) -> io::Result<()> {
        self.sync_all()
    }

    fn full_sync(&self) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            // SAFETY: fcntl on a valid, owned descriptor.
            if unsafe { libc::fcntl(self.as_raw_fd(), libc::F_FULLFSYNC) } != -1 {
                return Ok(());
            }
            // Some filesystems (network, FUSE) refuse F_FULLFSYNC; fall back to fsync.
        }
        self.sync_all()
    }
}

impl EntryOps for std::fs::DirEntry {
    #[inline]
    fn path(&self) -> PathBuf {
        std::fs::DirEntry::path(self)
    }

    #[inline]
    fn file_name(&self) -> OsString {
        std::fs::DirEntry::file_name(self)
    }

    #[inline]
    fn kind(&self) -> io::Result<Kind> {
        self.file_type().map(|kind| {
            if kind.is_file() {
                Kind::File
            } else if kind.is_dir() {
                Kind::Dir
            } else if kind.is_symlink() {
                Kind::Symlink
            } else {
                Kind::Other
            }
        })
    }
}

/// `renamex_np(a, b, flags)`.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn renamex(a: &Path, b: &Path, flags: libc::c_uint) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both are valid NUL-terminated paths that outlive the call.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), flags) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

impl Fs for Real {
    type File = std::fs::File;
    type Entry = std::fs::DirEntry;
    type Entries = std::fs::ReadDir;

    #[inline]
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    #[inline]
    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        std::fs::metadata(path).map(|meta| Meta::from(&meta))
    }

    #[inline]
    fn symlink_metadata(&self, path: &Path) -> io::Result<Meta> {
        std::fs::symlink_metadata(path).map(|meta| Meta::from(&meta))
    }

    #[inline]
    fn open(&self, path: &Path, how: &Open) -> io::Result<std::fs::File> {
        use std::os::unix::fs::OpenOptionsExt;
        let mut options = std::fs::OpenOptions::new();
        options
            .read(how.read)
            .write(how.write)
            .append(how.append)
            .create(how.create)
            .create_new(how.create_new)
            .truncate(how.truncate);
        if let Some(mode) = how.mode {
            options.mode(mode);
        }
        options.open(path)
    }

    #[inline]
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    #[inline]
    fn rename_swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        return renamex(a, b, libc::RENAME_SWAP);
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        {
            let _ = (a, b);
            Err(io::Error::from_raw_os_error(libc::ENOTSUP))
        }
    }

    #[inline]
    fn rename_excl(&self, from: &Path, to: &Path) -> io::Result<()> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        return renamex(from, to, libc::RENAME_EXCL);
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        {
            let _ = (from, to);
            Err(io::Error::from_raw_os_error(libc::ENOTSUP))
        }
    }

    #[inline]
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::hard_link(from, to)
    }

    #[inline]
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }

    #[inline]
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir(path)
    }

    #[inline]
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }

    #[inline]
    fn read_dir(&self, path: &Path) -> io::Result<std::fs::ReadDir> {
        std::fs::read_dir(path)
    }

    #[inline]
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        path.canonicalize()
    }
}

/// The implementation the functions below call.
#[cfg(not(any(test, feature = "sim")))]
pub type Active = Real;
#[cfg(not(any(test, feature = "sim")))]
const ACTIVE: Active = Real;
#[cfg(any(test, feature = "sim"))]
pub type Active = sim::Routed;
#[cfg(any(test, feature = "sim"))]
const ACTIVE: Active = sim::Routed;

/// An open file of the active implementation.
pub type File = <Active as Fs>::File;
/// An entry the active implementation's `read_dir` lists.
pub type Entry = <Active as Fs>::Entry;

#[inline]
pub fn read(path: &Path) -> io::Result<Vec<u8>> {
    ACTIVE.read(path)
}

/// `std::fs::read_to_string`: `InvalidData` for bytes that aren't UTF-8.
#[inline]
pub fn read_to_string(path: &Path) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "stream did not contain valid UTF-8",
        )
    })
}

#[inline]
pub fn metadata(path: &Path) -> io::Result<Meta> {
    ACTIVE.metadata(path)
}

#[inline]
pub fn symlink_metadata(path: &Path) -> io::Result<Meta> {
    ACTIVE.symlink_metadata(path)
}

/// `Path::exists`: anything there, following a symlink.
#[inline]
pub fn exists(path: &Path) -> bool {
    metadata(path).is_ok()
}

/// `Path::try_exists`.
#[inline]
pub fn try_exists(path: &Path) -> io::Result<bool> {
    match metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// `Path::is_dir`.
#[inline]
pub fn is_dir(path: &Path) -> bool {
    metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// `Path::is_file`.
#[inline]
pub fn is_file(path: &Path) -> bool {
    metadata(path).is_ok_and(|meta| meta.is_file())
}

#[inline]
pub fn open(path: &Path, how: &Open) -> io::Result<File> {
    ACTIVE.open(path, how)
}

#[inline]
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    ACTIVE.rename(from, to)
}

#[inline]
pub fn rename_swap(a: &Path, b: &Path) -> io::Result<()> {
    ACTIVE.rename_swap(a, b)
}

#[inline]
pub fn rename_excl(from: &Path, to: &Path) -> io::Result<()> {
    ACTIVE.rename_excl(from, to)
}

#[inline]
pub fn hard_link(from: &Path, to: &Path) -> io::Result<()> {
    ACTIVE.hard_link(from, to)
}

#[inline]
pub fn remove_file(path: &Path) -> io::Result<()> {
    ACTIVE.remove_file(path)
}

#[inline]
pub fn create_dir(path: &Path) -> io::Result<()> {
    ACTIVE.create_dir(path)
}

#[inline]
pub fn create_dir_all(path: &Path) -> io::Result<()> {
    ACTIVE.create_dir_all(path)
}

#[inline]
pub fn read_dir(path: &Path) -> io::Result<<Active as Fs>::Entries> {
    ACTIVE.read_dir(path)
}

#[inline]
pub fn canonicalize(path: &Path) -> io::Result<PathBuf> {
    ACTIVE.canonicalize(path)
}

/// Flushes a folder's entries (a rename or a new name in it) to stable storage
/// (`FileOps::full_sync`).
#[inline]
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    open(dir, &Open::read())?.full_sync()
}
