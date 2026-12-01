//! Where this pile is installed, and how a new one takes its place.
//!
//! Staging puts the verified new pile beside the old one (`<path>.new`), so applying it is a
//! rename on the same disk: there's never a half-written pile at the old path.
//! - macOS: `pile.app` from the tarball, its code signature checked and its signer compared with
//!   this app's; applying swaps the two in one step where the disk can (APFS), else moves this app
//!   aside to `pile.app.old` and the new one in; the old one is then removed.
//! - Linux: the AppImage, or `bin/pile` from the tarball, renamed over this one.
//! - Windows: the installer, run silently once this pile has exited; it starts pile again.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use flate2::read::GzDecoder;

use crate::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Install {
    /// macOS: the running `pile.app`.
    MacBundle(PathBuf),
    /// Linux: the AppImage `$APPIMAGE` names.
    AppImage(PathBuf),
    /// Linux: `bin/pile` from the tarball, or wherever its `install.sh` copied it; either way
    /// beside `../share/applications/quest.pile.desktop`.
    Binary(PathBuf),
    /// Windows: installed by `pile-windows-<arch>-setup.exe`, which leaves its uninstaller
    /// (`unins000.exe`) beside `pile.exe`.
    Installer,
}

/// A verified new pile beside the old one, ready for [`Staged::apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Staged {
    MacBundle {
        new: PathBuf,
        app: PathBuf,
    },
    /// An AppImage or a binary.
    Replace {
        new: PathBuf,
        target: PathBuf,
    },
    Installer {
        setup: PathBuf,
    },
}

impl Install {
    /// This build's install, or `None` when it doesn't update itself: a build that isn't a release
    /// ([`crate::RELEASE`]), or a copy not installed the way releases install (`cargo run`, a
    /// binary copied somewhere). `PILE_UPDATE_URL`, pointing it at a server to test with, lifts
    /// both; a macOS pile still has to be in an app bundle.
    pub fn detect() -> Option<Self> {
        let testing = std::env::var_os("PILE_UPDATE_URL").is_some();
        if !crate::RELEASE && !testing {
            return None;
        }
        let exe = std::env::current_exe().ok()?;
        let exe = exe.canonicalize().unwrap_or(exe);
        let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
        Self::detect_in(std::env::consts::OS, &exe, appimage.as_deref(), testing)
    }

    /// [`Install::detect`] for the running executable `exe` on `os` (`std::env::consts::OS`).
    pub fn detect_in(os: &str, exe: &Path, appimage: Option<&Path>, forced: bool) -> Option<Self> {
        match os {
            "macos" => {
                let contents = exe
                    .parent()
                    .filter(|dir| dir.ends_with("MacOS"))?
                    .parent()?;
                let app = contents
                    .parent()
                    .filter(|_| contents.ends_with("Contents"))?;
                (app.extension()? == "app").then(|| Self::MacBundle(app.to_path_buf()))
            }
            "linux" => {
                if let Some(appimage) = appimage.filter(|p| p.is_absolute() && p.is_file()) {
                    return Some(Self::AppImage(appimage.to_path_buf()));
                }
                let prefix = exe.parent()?.parent()?;
                let desktop = prefix.join("share/applications/quest.pile.desktop");
                (forced || desktop.is_file()).then(|| Self::Binary(exe.to_path_buf()))
            }
            "windows" => {
                (forced || exe.with_file_name("unins000.exe").is_file()).then_some(Self::Installer)
            }
            _ => None,
        }
    }

    /// The manifest's key for what this install takes, on `arch` (`std::env::consts::ARCH`).
    pub fn asset_key(&self, arch: &str) -> Option<String> {
        Some(match self {
            Self::MacBundle(_) => "macos-universal".into(),
            Self::AppImage(_) => format!("linux-{arch}-appimage"),
            Self::Binary(_) => format!("linux-{arch}"),
            Self::Installer => match arch {
                "x86_64" => "windows-x64".into(),
                "aarch64" => "windows-arm64".into(),
                _ => return None,
            },
        })
    }

    /// The file or bundle an update replaces; the installer finds its own.
    fn target(&self) -> Option<&Path> {
        match self {
            Self::MacBundle(path) | Self::AppImage(path) | Self::Binary(path) => Some(path),
            Self::Installer => None,
        }
    }

    /// Whether pile may put a new copy beside this one and rename it into place. Not when the app
    /// runs from a disk image, a translocated (quarantined) location, or a folder of someone else's.
    pub fn writable(&self) -> bool {
        let Some(dir) = self.target().and_then(Path::parent) else {
            return true;
        };
        let probe = dir.join(format!(".pile-update-probe-{}", std::process::id()));
        let writable = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .is_ok();
        let _ = fs::remove_file(&probe);
        writable
    }

    /// Puts the verified `download` beside this install, ready to apply.
    pub fn stage(&self, download: &Path) -> Result<Staged, Error> {
        match self {
            Self::MacBundle(app) => stage_bundle(download, app),
            Self::AppImage(target) => {
                let new = beside(target, "new");
                fs::copy(download, &new)?;
                File::open(&new)?.sync_all()?;
                make_executable(&new)?;
                Ok(Staged::Replace {
                    new,
                    target: target.clone(),
                })
            }
            Self::Binary(target) => {
                let new = beside(target, "new");
                extract_binary(download, &new)?;
                Ok(Staged::Replace {
                    new,
                    target: target.clone(),
                })
            }
            Self::Installer => Ok(Staged::Installer {
                setup: download.to_path_buf(),
            }),
        }
    }

    /// Removes what an earlier run left: a staged copy never applied, the old copy an apply moved
    /// aside (or swapped to where the staged one was), half-unpacked downloads, the download
    /// cache. Errors are ignored: a file still in use (the installer that just ran) goes next time.
    pub fn clean_up(&self, cache: &Path) {
        if let Some(target) = self.target() {
            let _ = remove_all(&beside(target, "new"));
            let _ = remove_all(&beside(target, "old"));
            if let Some(entries) = target.parent().and_then(|dir| fs::read_dir(dir).ok()) {
                for entry in entries.flatten() {
                    if entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.starts_with(UNPACKING))
                    {
                        let _ = remove_all(&entry.path());
                    }
                }
            }
        }
        let _ = fs::remove_dir_all(cache);
    }
}

impl Staged {
    /// Puts the new pile in place of this one and returns what to start: the app or binary now at
    /// the old path, or `None` on Windows, where the installer starts pile once this one has
    /// exited. Call it as pile quits, never during a save; this pile keeps running from the old
    /// files until then.
    pub fn apply(&self) -> Result<Option<PathBuf>, Error> {
        match self {
            Self::MacBundle { new, app } => {
                // One step where the disk can (APFS): the two change places, so there's a
                // pile.app at every moment, and the old one is left at `new` to remove.
                if swap(new, app).is_ok() {
                    let _ = fs::remove_dir_all(new);
                    return Ok(Some(app.clone()));
                }
                let old = beside(app, "old");
                remove_all(&old)?;
                fs::rename(app, &old)?;
                if let Err(error) = fs::rename(new, app) {
                    let _ = fs::rename(&old, app);
                    return Err(error.into());
                }
                let _ = fs::remove_dir_all(&old);
                Ok(Some(app.clone()))
            }
            Self::Replace { new, target } => {
                fs::rename(new, target)?;
                Ok(Some(target.clone()))
            }
            Self::Installer { setup } => {
                run_installer_after_exit(setup)?;
                Ok(None)
            }
        }
    }
}

/// Swaps what's at `a` and `b` in one step: `renamex_np` with `RENAME_SWAP`, which APFS supports.
#[cfg(target_os = "macos")]
pub(crate) fn swap(a: &Path, b: &Path) -> io::Result<()> {
    use std::ffi::{CString, c_char, c_int, c_uint};
    use std::os::unix::ffi::OsStrExt;

    const RENAME_SWAP: c_uint = 0x2;
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: two NUL-terminated paths that live for the call.
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn swap(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::from(io::ErrorKind::Unsupported))
}

/// Starts `path`, what [`Staged::apply`] returned, once this process has exited: on macOS the app,
/// opened as the Finder opens one (opened while this pile still runs, it would only bring this one
/// forward); elsewhere the binary or AppImage itself.
#[cfg(unix)]
pub fn start_after_exit(path: &Path) -> io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    let start = if cfg!(target_os = "macos") {
        r#"exec /usr/bin/open "$1""#
    } else {
        r#"exec "$1""#
    };
    Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(
            r#"while kill -0 "$0" 2>/dev/null; do sleep 0.1; done; {start}"#
        ))
        .arg(std::process::id().to_string())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // A group of its own, so what's sent to this pile's group (a terminal's ^C) doesn't stop it.
        .process_group(0)
        .spawn()
        .map(drop)
}

/// Where downloads go: the platform's per-user cache, under `quest.pile/updates`.
pub fn cache_dir() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        home()?.join("Library/Caches")
    } else if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
    } else {
        match std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
            Some(dir) if dir.is_absolute() => dir,
            _ => home()?.join(".cache"),
        }
    };
    Some(base.join("quest.pile").join("updates"))
}

/// Prefix of the folder a bundle is unpacked into, beside the app.
const UNPACKING: &str = ".pile-update-";

/// `pile.app` → `pile.app.new`.
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

fn remove_all(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Unpacks `pile.app` from the tarball beside `app`, checks its signature and signer, and moves it
/// to `pile.app.new`.
fn stage_bundle(download: &Path, app: &Path) -> Result<Staged, Error> {
    let dir = app
        .parent()
        .ok_or_else(|| io::Error::other("the app has no parent folder"))?;
    let unpack = dir.join(format!("{UNPACKING}{}", std::process::id()));
    remove_all(&unpack)?;
    fs::create_dir(&unpack)?;
    let result = (|| {
        let mut archive = tar::Archive::new(GzDecoder::new(File::open(download)?));
        archive.set_preserve_mtime(true);
        // Refuses entries that would land outside `unpack`.
        archive.unpack(&unpack)?;
        let unpacked = unpack.join("pile.app");
        if !unpacked.join("Contents/Info.plist").is_file() {
            return Err(Error::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "the download has no pile.app",
            )));
        }
        codesign_verify(&unpacked)?;
        let ours = signer(app)?;
        let theirs = signer(&unpacked)?;
        if ours != theirs {
            return Err(Error::CodeSign(format!(
                "it's {theirs}, this pile is {ours}"
            )));
        }
        let new = beside(app, "new");
        remove_all(&new)?;
        fs::rename(&unpacked, &new)?;
        Ok(Staged::MacBundle {
            new,
            app: app.to_path_buf(),
        })
    })();
    let _ = remove_all(&unpack);
    result
}

/// `codesign --verify --deep --strict`: every file in the bundle is as signed.
fn codesign_verify(app: &Path) -> Result<(), Error> {
    let output = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::CodeSign(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ))
    }
}

/// Who signed `app`, as `<identifier> (team <team id>)`; the team is "not set" for an ad hoc
/// signature (a local build), which then only matches another ad hoc one.
fn signer(app: &Path) -> Result<String, Error> {
    let output = Command::new("/usr/bin/codesign")
        .args(["-d", "--verbose=2"])
        .arg(app)
        .output()?;
    let text = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        return Err(Error::CodeSign(text.trim().to_owned()));
    }
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
            .map(str::to_owned)
    };
    match (field("Identifier"), field("TeamIdentifier")) {
        (Some(identifier), Some(team)) => Ok(format!("{identifier} (team {team})")),
        _ => Err(Error::CodeSign(format!(
            "no identifier or team in {}",
            app.display()
        ))),
    }
}

/// Writes `<top>/bin/pile` from the Linux tarball to `new`, executable.
fn extract_binary(download: &Path, new: &Path) -> Result<(), Error> {
    let mut archive = tar::Archive::new(GzDecoder::new(File::open(download)?));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        let parts: Vec<_> = path
            .components()
            .filter(|part| !matches!(part, Component::CurDir))
            .collect();
        let is_pile = matches!(
            parts.as_slice(),
            [Component::Normal(_), Component::Normal(bin), Component::Normal(pile)]
                if *bin == "bin" && *pile == "pile"
        );
        if is_pile && entry.header().entry_type().is_file() {
            remove_all(new)?;
            let mut out = File::create(new)?;
            io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
            make_executable(new)?;
            return Ok(());
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        "the download has no bin/pile",
    )))
}

fn make_executable(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

/// Windows: a hidden PowerShell waits for this pile to exit (it saves on the way out, as Quit
/// does), then runs the installer silently; `/relaunch=1` has it start pile when it's done.
#[cfg(windows)]
fn run_installer_after_exit(setup: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = r#"
        $pileId = $env:PILE_UPDATE_PID
        while (Get-Process -Id $pileId -ErrorAction SilentlyContinue) { Start-Sleep -Milliseconds 100 }
        Start-Process -FilePath $env:PILE_UPDATE_SETUP -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/CLOSEAPPLICATIONS','/relaunch=1'
    "#;
    Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
        ])
        .args(["-WindowStyle", "Hidden", "-Command", script])
        .env("PILE_UPDATE_PID", std::process::id().to_string())
        .env("PILE_UPDATE_SETUP", setup)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
}

#[cfg(not(windows))]
fn run_installer_after_exit(_setup: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "installers run on Windows only",
    ))
}
