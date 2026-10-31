//! A simulated filesystem that keeps what macOS keeps through a power cut, for running the real
//! saving and log code over power cuts at every step (`docs/PLAN-guarantees.md` §6, the method
//! of ALICE and CrashMonkey with the persistence rules of `specs/save.qnt`).
//!
//! Every change (a write, a new size, a name made, renamed, swapped or removed) is in one of three
//! places: the OS's cache, the drive's cache, or the disk.
//! - A change starts in the OS's cache.
//! - `fsync` (`FileOps::sync`) moves the file's changes to the drive's cache: still lost or kept
//!   by a power cut.
//! - `F_FULLFSYNC` (`FileOps::full_sync`) of a file or folder puts its changes on the disk and
//!   drains the drive's cache (every change an earlier `fsync` handed it), but not other files'
//!   changes still in the OS's cache.
//! - Names belong to their folder: a new name, a rename or a removal is on the disk once the
//!   folder is fully flushed (a rename between two folders, once both are). A rename or swap is
//!   atomic: a power cut keeps all of it or none of it.
//! - A power cut keeps any subset of what isn't on the disk, each change whole, lost, or (a write)
//!   torn: only a prefix of its bytes kept. A write kept past a lost one leaves zeros between.
//! - Another process (another app) can act between any two of pile's steps (`Sim::before`).
//!
//! A path under `Sim::root` reaches the simulation from any thread through the `disk` functions
//! (`Routed`), so a writer thread's saves land in it too. Each call is one step, counted
//! (`Sim::steps`) and traced (`Sim::trace`); a power cut before step `n` (`Sim::cut_at`) fails
//! that call and every later one with `EIO`, and what the disk may hold then is `Sim::images`.
//! Deterministic: the same calls give the same steps, the same images in the same order.
//!
//! Not modelled: symlinks, permissions refusing access, a volume that ignores `F_FULLFSYNC`, and
//! another app holding a file open across several of pile's steps (its write lands at one step).

use std::collections::{BTreeMap, HashSet};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::SystemTime;

use super::{EntryOps, FileOps, Fs, Kind, Meta, Open, Real};

/// Where simulations' roots are: `/pile-sim/<id>`. Nothing real is there.
const PREFIX: &[u8] = b"/pile-sim/";
const ROOT_INO: Ino = 1;
/// The simulated clock's start (2026-09-21), in nanoseconds; each change moves it 1 µs on.
const EPOCH_NS: i64 = 1_790_000_000_000_000_000;

type Ino = u64;

fn error(code: i32) -> io::Error {
    io::Error::from_raw_os_error(code)
}

/// The error every step after a power cut fails with.
fn power_cut() -> io::Error {
    error(libc::EIO)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Node {
    File {
        data: Vec<u8>,
        mode: u32,
        mtime: i64,
    },
    Dir {
        entries: BTreeMap<OsString, Ino>,
    },
}

/// What a disk holds: every file and folder, by inode. `Sim::images` gives what a power cut may
/// leave; `Sim::reboot` starts again from one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Image {
    nodes: BTreeMap<Ino, Node>,
}

impl Image {
    fn new() -> Image {
        let mut nodes = BTreeMap::new();
        nodes.insert(
            ROOT_INO,
            Node::Dir {
                entries: BTreeMap::new(),
            },
        );
        Image { nodes }
    }

    fn lookup(&self, rel: &[OsString]) -> io::Result<Ino> {
        let mut at = ROOT_INO;
        for name in rel {
            match self.nodes.get(&at) {
                Some(Node::Dir { entries }) => {
                    at = *entries.get(name).ok_or_else(|| error(libc::ENOENT))?;
                }
                _ => return Err(error(libc::ENOTDIR)),
            }
        }
        Ok(at)
    }

    /// The folder `rel` is in, and its name there.
    fn parent(&self, rel: &[OsString]) -> io::Result<(Ino, OsString)> {
        let (name, dir) = rel.split_last().ok_or_else(|| error(libc::EEXIST))?;
        let dir = self.lookup(dir)?;
        match self.nodes.get(&dir) {
            Some(Node::Dir { .. }) => Ok((dir, name.clone())),
            _ => Err(error(libc::ENOTDIR)),
        }
    }

    fn kind(&self, ino: Ino) -> Kind {
        match self.nodes.get(&ino) {
            Some(Node::Dir { .. }) => Kind::Dir,
            _ => Kind::File,
        }
    }

    fn file(&mut self, ino: Ino) -> (&mut Vec<u8>, &mut i64) {
        let node = self.nodes.entry(ino).or_insert_with(|| Node::File {
            data: Vec::new(),
            mode: 0o644,
            mtime: EPOCH_NS,
        });
        match node {
            Node::File { data, mtime, .. } => (data, mtime),
            Node::Dir { .. } => panic!("inode {ino} is a folder"),
        }
    }

    fn entries(&mut self, ino: Ino) -> &mut BTreeMap<OsString, Ino> {
        let node = self.nodes.entry(ino).or_insert_with(|| Node::Dir {
            entries: BTreeMap::new(),
        });
        match node {
            Node::Dir { entries } => entries,
            Node::File { .. } => panic!("inode {ino} is a file"),
        }
    }

    /// Applies `change`, a write kept only up to `torn` bytes if given.
    fn apply(&mut self, change: &Change, torn: Option<usize>) {
        match change {
            Change::Write {
                ino,
                off,
                bytes,
                mtime,
            } => {
                let bytes = &bytes[..torn.unwrap_or(bytes.len()).min(bytes.len())];
                let (data, at) = self.file(*ino);
                let off = *off as usize;
                if data.len() < off + bytes.len() {
                    data.resize(off + bytes.len(), 0);
                }
                data[off..off + bytes.len()].copy_from_slice(bytes);
                *at = *mtime;
            }
            Change::SetLen { ino, len, mtime } => {
                let (data, at) = self.file(*ino);
                data.resize(*len as usize, 0);
                *at = *mtime;
            }
            Change::Mode { ino, mode: new } => {
                self.file(*ino);
                if let Some(Node::File { mode, .. }) = self.nodes.get_mut(ino) {
                    *mode = *new;
                }
            }
            Change::Mtime { ino, mtime } => *self.file(*ino).1 = *mtime,
            Change::Names(names) => {
                for (dir, name, target) in names {
                    match target {
                        Some((ino, kind)) => {
                            self.entries(*dir).insert(name.clone(), *ino);
                            match kind {
                                Kind::Dir => {
                                    self.entries(*ino);
                                }
                                _ => {
                                    self.file(*ino);
                                }
                            }
                        }
                        None => {
                            self.entries(*dir).remove(name);
                        }
                    }
                }
            }
        }
    }

    /// Drops what no name reaches.
    fn collect(&mut self) {
        let mut reached = HashSet::new();
        let mut todo = vec![ROOT_INO];
        while let Some(ino) = todo.pop() {
            if reached.insert(ino)
                && let Some(Node::Dir { entries }) = self.nodes.get(&ino)
            {
                todo.extend(entries.values().copied());
            }
        }
        self.nodes.retain(|ino, _| reached.contains(ino));
    }

    /// The file at `rel` (components under the root), if there is one.
    fn read(&self, rel: &[OsString]) -> Option<&[u8]> {
        match self.nodes.get(&self.lookup(rel).ok()?)? {
            Node::File { data, .. } => Some(data),
            Node::Dir { .. } => None,
        }
    }
}

/// A change not yet on the disk.
#[derive(Clone, Debug)]
enum Change {
    Write {
        ino: Ino,
        off: u64,
        bytes: Vec<u8>,
        mtime: i64,
    },
    SetLen {
        ino: Ino,
        len: u64,
        mtime: i64,
    },
    Mode {
        ino: Ino,
        mode: u32,
    },
    Mtime {
        ino: Ino,
        mtime: i64,
    },
    /// Names set (`Some`) or removed (`None`) in folders, all at once.
    Names(Vec<Name>),
}

/// A name in a folder, and the inode (and its kind) it now names, or `None`: removed.
type Name = (Ino, OsString, Option<(Ino, Kind)>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Level {
    /// In the OS's cache.
    Os,
    /// In the drive's cache (`fsync`).
    Drive,
}

#[derive(Clone, Debug)]
struct Pending {
    change: Change,
    /// What it waits for, file or folder, and where it is for each; on the disk when empty.
    waits: Vec<(Ino, Level)>,
    /// What it is, for `Unflushed`.
    what: String,
    /// The step of pile's that made it; `None` for another app's or a test's own.
    step: Option<u64>,
}

/// What one of pile's filesystem calls was.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Read,
    Stat,
    Open,
    ReadDir,
    Canonicalize,
    Mkdir,
    Rename,
    Swap,
    RenameExcl,
    Link,
    Unlink,
    /// A write through an open file.
    Write,
    /// A read through an open file.
    FileRead,
    FileStat,
    SetLen,
    SetMode,
    SetModified,
    /// `fsync`.
    Sync,
    /// `F_FULLFSYNC`.
    FullSync,
}

/// One step: one of pile's filesystem calls under a simulation's root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Counted from 0 since the simulation started or last rebooted.
    pub n: u64,
    pub op: Op,
    pub path: PathBuf,
    /// A rename's, swap's or link's second path.
    pub to: Option<PathBuf>,
}

/// What survives of a change a power cut finds unflushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Survive {
    Lost,
    Kept,
    /// A write's first bytes only.
    Torn(usize),
}

/// A change a power cut now would find unflushed (`Sim::unflushed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unflushed {
    /// What it is: `write 12 bytes at 0 of /pile-sim/1/a`, `rename … to …`.
    pub what: String,
    /// A write's length; 0 for anything else.
    pub len: usize,
    /// The step of pile's that made it (`Step::n`); `None` for another app's (`Outside`).
    pub step: Option<u64>,
    /// `fsync` handed it to the drive's cache; else it's in the OS's.
    pub in_drive: bool,
}

type Hook = Box<dyn FnOnce(&Outside) + Send>;
type CutWhen = Box<dyn FnMut(&Step) -> bool + Send>;
type FailWhen = Box<dyn FnMut(&Step) -> Option<io::ErrorKind> + Send>;

struct State {
    /// What the OS shows: everything done so far.
    live: Image,
    /// What's on the disk.
    durable: Image,
    /// Done but not on the disk, oldest first.
    pending: Vec<Pending>,
    next_ino: Ino,
    clock: i64,
    steps: u64,
    /// Counts reboots: a file opened before one is closed by it.
    boot: u64,
    cut: bool,
    /// Swaps, exclusive renames and hard links (APFS, HFS+); without, `ENOTSUP` (FAT, exFAT).
    apfs: bool,
    trace: Vec<Step>,
    cut_at: Option<u64>,
    cut_when: Option<CutWhen>,
    fail_when: Option<FailWhen>,
    before: BTreeMap<u64, Hook>,
    /// The step of pile's being carried out, which the changes made now belong to.
    acting: Option<u64>,
}

impl State {
    fn tick(&mut self) -> i64 {
        self.clock += 1_000;
        self.clock
    }

    /// Does `change` now (the OS's view) and leaves it waiting on `waits` for the disk.
    fn record(&mut self, change: Change, waits: &[Ino], what: String) {
        self.live.apply(&change, None);
        let mut on = Vec::with_capacity(waits.len());
        for &ino in waits {
            if !on.iter().any(|(at, _)| *at == ino) {
                on.push((ino, Level::Os));
            }
        }
        let step = self.acting;
        self.pending.push(Pending {
            change,
            waits: on,
            what,
            step,
        });
    }

    fn fsync(&mut self, ino: Ino) {
        for pending in &mut self.pending {
            for (at, level) in &mut pending.waits {
                if *at == ino {
                    *level = Level::Drive;
                }
            }
        }
    }

    fn full_sync(&mut self, ino: Ino) {
        for pending in &mut self.pending {
            pending
                .waits
                .retain(|(at, level)| *at != ino && *level != Level::Drive);
        }
        let pending = std::mem::take(&mut self.pending);
        for p in pending {
            if p.waits.is_empty() {
                self.durable.apply(&p.change, None);
            } else {
                self.pending.push(p);
            }
        }
    }

    /// Everything on the disk, as if every file and folder were fully flushed.
    fn drain(&mut self) {
        for p in std::mem::take(&mut self.pending) {
            self.durable.apply(&p.change, None);
        }
    }

    fn new_ino(&mut self) -> Ino {
        self.next_ino += 1;
        self.next_ino
    }

    fn meta(&self, ino: Ino, dev: u64) -> Meta {
        match self.live.nodes.get(&ino) {
            Some(Node::File { data, mode, mtime }) => Meta {
                kind: Kind::File,
                dev,
                ino,
                len: data.len() as u64,
                mode: libc::S_IFREG as u32 | mode,
                mtime: mtime.div_euclid(1_000_000_000),
                mtime_nsec: mtime.rem_euclid(1_000_000_000),
            },
            _ => Meta {
                kind: Kind::Dir,
                dev,
                ino,
                len: 0,
                mode: libc::S_IFDIR as u32 | 0o755,
                mtime: EPOCH_NS / 1_000_000_000,
                mtime_nsec: 0,
            },
        }
    }

    fn data(&self, ino: Ino) -> io::Result<&Vec<u8>> {
        match self.live.nodes.get(&ino) {
            Some(Node::File { data, .. }) => Ok(data),
            _ => Err(error(libc::EISDIR)),
        }
    }

    fn write_at(&mut self, ino: Ino, off: u64, bytes: &[u8], what: &Path) {
        let mtime = self.tick();
        let describe = format!(
            "write {} bytes at {off} of {}",
            bytes.len(),
            what.display()
        );
        self.record(
            Change::Write {
                ino,
                off,
                bytes: bytes.to_vec(),
                mtime,
            },
            &[ino],
            describe,
        );
    }

    fn set_len(&mut self, ino: Ino, len: u64, what: &Path) {
        let mtime = self.tick();
        self.record(
            Change::SetLen { ino, len, mtime },
            &[ino],
            format!("cut {} to {len}", what.display()),
        );
    }

    /// Opens (making it if asked) the file at `rel`: its inode.
    fn open(&mut self, rel: &[OsString], how: &Open, path: &Path) -> io::Result<Ino> {
        match self.live.lookup(rel) {
            Ok(ino) => {
                if how.create_new {
                    return Err(error(libc::EEXIST));
                }
                let dir = self.live.kind(ino) == Kind::Dir;
                if dir && (how.write || how.append) {
                    return Err(error(libc::EISDIR));
                }
                if how.truncate && !dir && !self.data(ino)?.is_empty() {
                    self.set_len(ino, 0, path);
                }
                Ok(ino)
            }
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) && (how.create || how.create_new) => {
                let (dir, name) = self.live.parent(rel)?;
                let ino = self.new_ino();
                self.record(
                    Change::Names(vec![(dir, name, Some((ino, Kind::File)))]),
                    &[dir],
                    format!("make {}", path.display()),
                );
                let mtime = self.tick();
                if let Some(Node::File {
                    mode, mtime: at, ..
                }) = self.live.nodes.get_mut(&ino)
                {
                    *at = mtime;
                    *mode = how.mode.unwrap_or(0o644) & 0o7777;
                }
                if let Some(new) = how.mode.filter(|mode| mode & 0o7777 != 0o644) {
                    self.record(
                        Change::Mode {
                            ino,
                            mode: new & 0o7777,
                        },
                        &[ino],
                        format!("mode of {}", path.display()),
                    );
                }
                Ok(ino)
            }
            Err(e) => Err(e),
        }
    }

    fn rename(
        &mut self,
        from: &[OsString],
        to: &[OsString],
        exclusive: bool,
        paths: (&Path, &Path),
    ) -> io::Result<()> {
        let ino = self.live.lookup(from)?;
        let (from_dir, from_name) = self.live.parent(from)?;
        let (to_dir, to_name) = self.live.parent(to)?;
        let kind = self.live.kind(ino);
        if let Ok(there) = self.live.lookup(to) {
            if exclusive {
                return Err(error(libc::EEXIST));
            }
            if there == ino {
                return Ok(());
            }
            match (kind, self.live.kind(there)) {
                (Kind::Dir, Kind::Dir) => {
                    if matches!(self.live.nodes.get(&there), Some(Node::Dir { entries }) if !entries.is_empty())
                    {
                        return Err(error(libc::ENOTEMPTY));
                    }
                }
                (Kind::Dir, _) => return Err(error(libc::ENOTDIR)),
                (_, Kind::Dir) => return Err(error(libc::EISDIR)),
                _ => {}
            }
        }
        self.record(
            Change::Names(vec![
                (to_dir, to_name, Some((ino, kind))),
                (from_dir, from_name, None),
            ]),
            &[to_dir, from_dir],
            format!("rename {} to {}", paths.0.display(), paths.1.display()),
        );
        Ok(())
    }

    fn swap(&mut self, a: &[OsString], b: &[OsString], paths: (&Path, &Path)) -> io::Result<()> {
        let a_ino = self.live.lookup(a)?;
        let b_ino = self.live.lookup(b)?;
        let (a_dir, a_name) = self.live.parent(a)?;
        let (b_dir, b_name) = self.live.parent(b)?;
        let (a_kind, b_kind) = (self.live.kind(a_ino), self.live.kind(b_ino));
        self.record(
            Change::Names(vec![
                (a_dir, a_name, Some((b_ino, b_kind))),
                (b_dir, b_name, Some((a_ino, a_kind))),
            ]),
            &[a_dir, b_dir],
            format!("swap {} and {}", paths.0.display(), paths.1.display()),
        );
        Ok(())
    }

    fn remove(&mut self, rel: &[OsString], path: &Path) -> io::Result<()> {
        let ino = self.live.lookup(rel)?;
        if self.live.kind(ino) == Kind::Dir {
            return Err(error(libc::EPERM));
        }
        let (dir, name) = self.live.parent(rel)?;
        self.record(
            Change::Names(vec![(dir, name, None)]),
            &[dir],
            format!("remove {}", path.display()),
        );
        Ok(())
    }

    fn mkdir(&mut self, rel: &[OsString], path: &Path) -> io::Result<()> {
        if self.live.lookup(rel).is_ok() {
            return Err(error(libc::EEXIST));
        }
        let (dir, name) = self.live.parent(rel)?;
        let ino = self.new_ino();
        self.record(
            Change::Names(vec![(dir, name, Some((ino, Kind::Dir)))]),
            &[dir],
            format!("make folder {}", path.display()),
        );
        Ok(())
    }

    /// Writes `bytes` over the file at `rel` (made if missing), as `std::fs::write` does.
    fn write_file(&mut self, rel: &[OsString], bytes: &[u8], path: &Path) -> io::Result<Ino> {
        let ino = self.open(rel, &Open::write().create().truncate(), path)?;
        if !bytes.is_empty() {
            self.write_at(ino, 0, bytes, path);
        }
        Ok(ino)
    }
}

struct Shared {
    id: u64,
    root: PathBuf,
    state: Mutex<State>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        SIMS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

static SIMS: Mutex<BTreeMap<u64, Weak<Shared>>> = Mutex::new(BTreeMap::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// The simulation `path` is in, if any.
fn find(path: &Path) -> Option<Sim> {
    let rest = path.as_os_str().as_bytes().strip_prefix(PREFIX)?;
    let end = rest.iter().position(|&b| b == b'/').unwrap_or(rest.len());
    let id: u64 = std::str::from_utf8(&rest[..end]).ok()?.parse().ok()?;
    let sims = SIMS.lock().unwrap_or_else(|e| e.into_inner());
    sims.get(&id)?.upgrade().map(Sim)
}

/// A simulated filesystem (see the module's documentation). Cloning shares it.
#[derive(Clone)]
pub struct Sim(Arc<Shared>);

impl Default for Sim {
    fn default() -> Sim {
        Sim::new()
    }
}

impl Sim {
    /// An empty disk, swapping as APFS does.
    pub fn new() -> Sim {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = PathBuf::from(format!(
            "{}{id}",
            std::str::from_utf8(PREFIX).expect("ASCII")
        ));
        let state = State {
            live: Image::new(),
            durable: Image::new(),
            pending: Vec::new(),
            next_ino: ROOT_INO,
            clock: EPOCH_NS,
            steps: 0,
            boot: 0,
            cut: false,
            apfs: true,
            trace: Vec::new(),
            cut_at: None,
            cut_when: None,
            fail_when: None,
            before: BTreeMap::new(),
            acting: None,
        };
        let shared = Arc::new(Shared {
            id,
            root,
            state: Mutex::new(state),
        });
        SIMS.lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, Arc::downgrade(&shared));
        Sim(shared)
    }

    /// A volume that can't swap, rename exclusively or hard-link (FAT, exFAT, some network
    /// volumes): those calls fail with `ENOTSUP`, as `renamex_np` does there.
    pub fn without_swap(self) -> Sim {
        self.lock().apfs = false;
        self
    }

    /// The folder the simulation is: paths under it reach it through `disk`.
    pub fn root(&self) -> &Path {
        &self.0.root
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dev(&self) -> u64 {
        0x5157_0000 + self.0.id
    }

    /// `path`'s components under the root. A name over 255 bytes is refused, as real file
    /// systems (APFS, ext4) do.
    fn rel(&self, path: &Path) -> io::Result<Vec<OsString>> {
        let rest = path
            .strip_prefix(&self.0.root)
            .map_err(|_| error(libc::EXDEV))?;
        let mut rel = Vec::new();
        for component in rest.components() {
            match component {
                Component::Normal(name) if name.len() > 255 => {
                    return Err(error(libc::ENAMETOOLONG));
                }
                Component::Normal(name) => rel.push(name.to_owned()),
                Component::CurDir => {}
                Component::ParentDir => {
                    rel.pop().ok_or_else(|| error(libc::EACCES))?;
                }
                Component::RootDir | Component::Prefix(_) => return Err(error(libc::EINVAL)),
            }
        }
        Ok(rel)
    }

    /// Counts and traces one of pile's calls, after letting another app act first
    /// (`before`); fails it if the power is cut (`cut_at`, `cut_when`) or a failure is injected
    /// (`fail_when`).
    fn step(&self, op: Op, path: &Path, to: Option<&Path>) -> io::Result<MutexGuard<'_, State>> {
        let mut state = self.lock();
        if state.cut {
            return Err(power_cut());
        }
        let n = state.steps;
        state.acting = None;
        if let Some(hook) = state.before.remove(&n) {
            drop(state);
            hook(&Outside(self.clone()));
            state = self.lock();
        }
        state.steps += 1;
        let step = Step {
            n,
            op,
            path: path.to_owned(),
            to: to.map(Path::to_owned),
        };
        let cut = state.cut_at == Some(n) || state.cut_when.as_mut().is_some_and(|f| f(&step));
        if cut {
            state.cut = true;
            return Err(power_cut());
        }
        let fail = state.fail_when.as_mut().and_then(|f| f(&step));
        state.trace.push(step);
        state.acting = Some(n);
        match fail {
            Some(kind) => Err(io::Error::new(kind, "a failure the test injected")),
            None => Ok(state),
        }
    }

    /// Steps taken since the simulation started or last rebooted.
    pub fn steps(&self) -> u64 {
        self.lock().steps
    }

    /// The steps taken, oldest first (not the one the power was cut before).
    pub fn trace(&self) -> Vec<Step> {
        self.lock().trace.clone()
    }

    /// Cuts the power before step `n`: it fails, and every step after it, with `EIO`.
    pub fn cut_at(&self, n: u64) {
        self.lock().cut_at = Some(n);
    }

    /// Cuts the power before the first step `cut` says yes to.
    pub fn cut_when(&self, cut: impl FnMut(&Step) -> bool + Send + 'static) {
        self.lock().cut_when = Some(Box::new(cut));
    }

    /// Whether the power has been cut.
    pub fn is_cut(&self) -> bool {
        self.lock().cut
    }

    /// Fails each step `fail` gives an error kind for, changing nothing.
    pub fn fail_when(&self, fail: impl FnMut(&Step) -> Option<io::ErrorKind> + Send + 'static) {
        self.lock().fail_when = Some(Box::new(fail));
    }

    /// Stops injecting failures.
    pub fn stop_failing(&self) {
        self.lock().fail_when = None;
    }

    /// Lets another app act just before step `n` (`Outside`).
    pub fn before(&self, n: u64, act: impl FnOnce(&Outside) + Send + 'static) {
        self.lock().before.insert(n, Box::new(act));
    }

    /// Writes `bytes` to `path` (folders made as needed) straight onto the disk, as a test's
    /// starting point; not a step.
    pub fn put(&self, path: &Path, bytes: &[u8]) {
        let rel = self.rel(path).expect("a path in the simulation");
        let mut state = self.lock();
        state.acting = None;
        for end in 1..rel.len() {
            if state.live.lookup(&rel[..end]).is_err() {
                state.mkdir(&rel[..end], path).expect("a folder");
            }
        }
        state.write_file(&rel, bytes, path).expect("a file");
        state.drain();
    }

    /// The file at `path` as the OS shows it now; not a step.
    pub fn file(&self, path: &Path) -> Option<Vec<u8>> {
        let rel = self.rel(path).ok()?;
        self.lock().live.read(&rel).map(<[u8]>::to_vec)
    }

    /// The file at `path` as the disk holds it now (what a power cut that keeps nothing unflushed
    /// leaves); not a step.
    pub fn file_on_disk(&self, path: &Path) -> Option<Vec<u8>> {
        let rel = self.rel(path).ok()?;
        self.lock().durable.read(&rel).map(<[u8]>::to_vec)
    }

    /// What a power cut now would find unflushed, oldest first.
    pub fn unflushed(&self) -> Vec<Unflushed> {
        self.lock()
            .pending
            .iter()
            .map(|p| Unflushed {
                what: p.what.clone(),
                len: match &p.change {
                    Change::Write { bytes, .. } => bytes.len(),
                    _ => 0,
                },
                step: p.step,
                in_drive: p.waits.iter().all(|(_, level)| *level == Level::Drive),
            })
            .collect()
    }

    /// What the disk holds after a power cut now, each unflushed change surviving as `choose`
    /// says (given its place among `unflushed`).
    pub fn image(&self, mut choose: impl FnMut(usize, &Unflushed) -> Survive) -> Image {
        let unflushed = self.unflushed();
        let state = self.lock();
        let mut image = state.durable.clone();
        for (i, (pending, info)) in state.pending.iter().zip(&unflushed).enumerate() {
            match choose(i, info) {
                Survive::Lost => {}
                Survive::Kept => image.apply(&pending.change, None),
                Survive::Torn(len) => image.apply(&pending.change, Some(len)),
            }
        }
        image.collect();
        image
    }

    /// Every disk a power cut now may leave, when there are at most `limit` ways the unflushed
    /// changes can survive (each lost or kept, a write of 2 bytes or more also torn at half its
    /// length); else `limit` drawn at random from `seed` (each write torn anywhere), with the two
    /// extremes (nothing unflushed kept, everything kept). Distinct disks only, in a fixed order.
    /// The flag says whether the list is every one.
    pub fn images(&self, limit: usize, seed: u64) -> (Vec<Image>, bool) {
        let unflushed = self.unflushed();
        let options: Vec<Vec<Survive>> = unflushed
            .iter()
            .map(|u| {
                let mut ways = vec![Survive::Lost, Survive::Kept];
                if u.len >= 2 {
                    ways.push(Survive::Torn(u.len / 2));
                }
                ways
            })
            .collect();
        let total = options
            .iter()
            .try_fold(1usize, |n, ways| n.checked_mul(ways.len()));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut keep = |image: Image| {
            if seen.insert(image.clone()) {
                out.push(image);
            }
        };
        match total {
            Some(total) if total <= limit => {
                for mut k in 0..total {
                    keep(self.image(|i, _| {
                        let ways = &options[i];
                        let way = ways[k % ways.len()];
                        k /= ways.len();
                        way
                    }));
                }
                (out, true)
            }
            _ => {
                keep(self.image(|_, _| Survive::Lost));
                keep(self.image(|_, _| Survive::Kept));
                let mut rng = Rng::new(seed);
                for _ in 0..limit {
                    keep(self.image(|_, u| match rng.below(3) {
                        0 => Survive::Lost,
                        1 => Survive::Kept,
                        _ if u.len >= 2 => Survive::Torn(1 + rng.below(u.len as u64 - 1) as usize),
                        _ => Survive::Kept,
                    }));
                }
                (out, false)
            }
        }
    }

    /// Starts again from `image`, as the machine does after a power cut: nothing unflushed, no
    /// file open, the power on, no failures or other apps waiting, the steps counted from 0.
    pub fn reboot(&self, image: &Image) {
        let mut state = self.lock();
        state.live = image.clone();
        state.durable = image.clone();
        state.pending.clear();
        state.boot += 1;
        state.cut = false;
        state.steps = 0;
        state.trace.clear();
        state.cut_at = None;
        state.cut_when = None;
        state.fail_when = None;
        state.before.clear();
        state.acting = None;
        let top = image.nodes.keys().max().copied().unwrap_or(ROOT_INO);
        state.next_ino = state.next_ino.max(top);
    }

    /// A power cut that keeps nothing unflushed, and the reboot after it.
    pub fn crash(&self) {
        let image = self.image(|_, _| Survive::Lost);
        self.reboot(&image);
    }

    /// Everything done so far reaches the disk, as if every file and folder were fully flushed
    /// (a test's starting point); not a step.
    pub fn settle(&self) {
        self.lock().drain();
    }

    fn file_handle(&self, ino: Ino, path: &Path, how: &Open, boot: u64) -> File {
        File {
            sim: self.clone(),
            ino,
            path: path.to_owned(),
            boot,
            read: how.read,
            write: how.write || how.append,
            append: how.append,
            pos: 0,
        }
    }
}

/// Another app, acting on the simulation between two of pile's steps (`Sim::before`). What it
/// does is unflushed, as an app that doesn't sync leaves it; none of it is a step of pile's.
pub struct Outside(Sim);

impl Outside {
    /// Writes over the file in place (same inode), as `echo … > file` does; makes it if missing.
    pub fn write_in_place(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let rel = self.0.rel(path)?;
        self.0.lock().write_file(&rel, bytes, path).map(|_| ())
    }

    /// Saves the file as most editors do: a new file beside it, renamed over it.
    pub fn replace(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let rel = self.0.rel(path)?;
        let mut tmp = rel.clone();
        let name = tmp.pop().ok_or_else(|| error(libc::EINVAL))?;
        let mut tmp_name = OsString::from(".outside-");
        tmp_name.push(&name);
        tmp.push(tmp_name);
        let tmp_path = path.with_file_name(tmp.last().expect("a name"));
        let mut state = self.0.lock();
        state.write_file(&tmp, bytes, &tmp_path)?;
        state.rename(&tmp, &rel, false, (&tmp_path, path))
    }

    pub fn remove(&self, path: &Path) -> io::Result<()> {
        let rel = self.0.rel(path)?;
        self.0.lock().remove(&rel, path)
    }

    /// The file as the OS shows it now.
    pub fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.0.file(path)
    }
}

/// An open file in a simulation.
pub struct File {
    sim: Sim,
    ino: Ino,
    path: PathBuf,
    boot: u64,
    read: bool,
    write: bool,
    append: bool,
    pos: u64,
}

impl File {
    /// A step on this file: fails once the machine has rebooted since it was opened.
    fn step(&self, op: Op) -> io::Result<MutexGuard<'_, State>> {
        let state = self.sim.step(op, &self.path, None)?;
        if state.boot != self.boot {
            return Err(error(libc::EBADF));
        }
        Ok(state)
    }
}

impl Read for File {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let ino = self.ino;
        let pos = self.pos as usize;
        if !self.read {
            return Err(error(libc::EBADF));
        }
        let n = {
            let state = self.step(Op::FileRead)?;
            let data = state.data(ino)?;
            let n = data.len().saturating_sub(pos).min(buf.len());
            if n > 0 {
                buf[..n].copy_from_slice(&data[pos..pos + n]);
            }
            n
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for File {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !self.write {
            return Err(error(libc::EBADF));
        }
        let (ino, append, pos) = (self.ino, self.append, self.pos);
        let end = {
            let mut state = self.step(Op::Write)?;
            let off = if append {
                state.data(ino)?.len() as u64
            } else {
                pos
            };
            if !buf.is_empty() {
                let path = self.path.clone();
                state.write_at(ino, off, buf, &path);
            }
            off + buf.len() as u64
        };
        self.pos = end;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl FileOps for File {
    fn meta(&self) -> io::Result<Meta> {
        let dev = self.sim.dev();
        Ok(self.step(Op::FileStat)?.meta(self.ino, dev))
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        if !self.write {
            return Err(error(libc::EINVAL));
        }
        let mut state = self.step(Op::SetLen)?;
        state.data(self.ino)?;
        state.set_len(self.ino, len, &self.path);
        Ok(())
    }

    fn set_mode(&self, mode: u32) -> io::Result<()> {
        let mut state = self.step(Op::SetMode)?;
        state.data(self.ino)?;
        let what = format!("mode of {}", self.path.display());
        state.record(
            Change::Mode {
                ino: self.ino,
                mode: mode & 0o7777,
            },
            &[self.ino],
            what,
        );
        Ok(())
    }

    fn set_modified(&self, time: SystemTime) -> io::Result<()> {
        let mut state = self.step(Op::SetModified)?;
        state.data(self.ino)?;
        let mtime = match time.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(after) => after.as_nanos() as i64,
            Err(before) => -(before.duration().as_nanos() as i64),
        };
        let what = format!("time of {}", self.path.display());
        state.record(
            Change::Mtime {
                ino: self.ino,
                mtime,
            },
            &[self.ino],
            what,
        );
        Ok(())
    }

    fn sync(&self) -> io::Result<()> {
        self.step(Op::Sync)?.fsync(self.ino);
        Ok(())
    }

    fn full_sync(&self) -> io::Result<()> {
        self.step(Op::FullSync)?.full_sync(self.ino);
        Ok(())
    }
}

/// An entry a simulation's `read_dir` lists.
pub struct Entry {
    path: PathBuf,
    kind: Kind,
}

impl EntryOps for Entry {
    fn path(&self) -> PathBuf {
        self.path.clone()
    }

    fn file_name(&self) -> OsString {
        self.path.file_name().unwrap_or_default().to_owned()
    }

    fn kind(&self) -> io::Result<Kind> {
        Ok(self.kind)
    }
}

impl Fs for Sim {
    type File = File;
    type Entry = Entry;
    type Entries = std::vec::IntoIter<io::Result<Entry>>;

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        let rel = self.rel(path)?;
        let state = self.step(Op::Read, path, None)?;
        let ino = state.live.lookup(&rel)?;
        state.data(ino).cloned()
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        let rel = self.rel(path)?;
        let state = self.step(Op::Stat, path, None)?;
        let ino = state.live.lookup(&rel)?;
        Ok(state.meta(ino, self.dev()))
    }

    fn symlink_metadata(&self, path: &Path) -> io::Result<Meta> {
        self.metadata(path)
    }

    fn open(&self, path: &Path, how: &Open) -> io::Result<File> {
        let rel = self.rel(path)?;
        let mut state = self.step(Op::Open, path, None)?;
        let ino = state.open(&rel, how, path)?;
        let boot = state.boot;
        drop(state);
        Ok(self.file_handle(ino, path, how, boot))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let (a, b) = (self.rel(from)?, self.rel(to)?);
        self.step(Op::Rename, from, Some(to))?
            .rename(&a, &b, false, (from, to))
    }

    fn rename_swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        let (ra, rb) = (self.rel(a)?, self.rel(b)?);
        let mut state = self.step(Op::Swap, a, Some(b))?;
        if !state.apfs {
            return Err(error(libc::ENOTSUP));
        }
        state.swap(&ra, &rb, (a, b))
    }

    fn rename_excl(&self, from: &Path, to: &Path) -> io::Result<()> {
        let (a, b) = (self.rel(from)?, self.rel(to)?);
        let mut state = self.step(Op::RenameExcl, from, Some(to))?;
        if !state.apfs {
            return Err(error(libc::ENOTSUP));
        }
        state.rename(&a, &b, true, (from, to))
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        let (a, b) = (self.rel(from)?, self.rel(to)?);
        let mut state = self.step(Op::Link, from, Some(to))?;
        if !state.apfs {
            return Err(error(libc::ENOTSUP));
        }
        let ino = state.live.lookup(&a)?;
        if state.live.kind(ino) == Kind::Dir {
            return Err(error(libc::EPERM));
        }
        if state.live.lookup(&b).is_ok() {
            return Err(error(libc::EEXIST));
        }
        let (dir, name) = state.live.parent(&b)?;
        state.record(
            Change::Names(vec![(dir, name, Some((ino, Kind::File)))]),
            &[dir],
            format!("link {} to {}", to.display(), from.display()),
        );
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        let rel = self.rel(path)?;
        self.step(Op::Unlink, path, None)?.remove(&rel, path)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        let rel = self.rel(path)?;
        self.step(Op::Mkdir, path, None)?.mkdir(&rel, path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        let rel = self.rel(path)?;
        let mut state = self.step(Op::Mkdir, path, None)?;
        for end in 1..=rel.len() {
            match state.live.lookup(&rel[..end]) {
                Ok(ino) if state.live.kind(ino) == Kind::Dir => {}
                Ok(_) => return Err(error(libc::EEXIST)),
                Err(_) => {
                    let at = self.0.root.join(rel[..end].iter().collect::<PathBuf>());
                    state.mkdir(&rel[..end], &at)?;
                }
            }
        }
        Ok(())
    }

    fn read_dir(&self, path: &Path) -> io::Result<Self::Entries> {
        let rel = self.rel(path)?;
        let state = self.step(Op::ReadDir, path, None)?;
        let ino = state.live.lookup(&rel)?;
        match state.live.nodes.get(&ino) {
            Some(Node::Dir { entries }) => Ok(entries
                .iter()
                .map(|(name, ino)| {
                    Ok(Entry {
                        path: path.join(name),
                        kind: state.live.kind(*ino),
                    })
                })
                .collect::<Vec<_>>()
                .into_iter()),
            _ => Err(error(libc::ENOTDIR)),
        }
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let rel = self.rel(path)?;
        let state = self.step(Op::Canonicalize, path, None)?;
        state.live.lookup(&rel)?;
        Ok(self.0.root.join(rel.iter().collect::<PathBuf>()))
    }
}

/// xorshift64*: the images drawn at random, the same for the same seed.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) % n.max(1)
    }
}

// ---- routing --------------------------------------------------------------------------------

/// The implementation tests and the `sim` feature build with: a path under a simulation's root
/// goes to it, any other to `Real`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Routed;

/// A file `Routed` opened.
pub enum RoutedFile {
    Real(std::fs::File),
    Sim(File),
}

/// An entry `Routed`'s `read_dir` lists. Tests only, where one boxed entry costs nothing.
pub enum RoutedEntry {
    Real(Box<std::fs::DirEntry>),
    Sim(Entry),
}

pub enum RoutedEntries {
    Real(std::fs::ReadDir),
    Sim(std::vec::IntoIter<io::Result<Entry>>),
}

impl Iterator for RoutedEntries {
    type Item = io::Result<RoutedEntry>;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            RoutedEntries::Real(entries) => entries
                .next()
                .map(|e| e.map(|e| RoutedEntry::Real(Box::new(e)))),
            RoutedEntries::Sim(entries) => entries.next().map(|e| e.map(RoutedEntry::Sim)),
        }
    }
}

impl EntryOps for RoutedEntry {
    fn path(&self) -> PathBuf {
        match self {
            RoutedEntry::Real(e) => EntryOps::path(&**e),
            RoutedEntry::Sim(e) => e.path(),
        }
    }

    fn file_name(&self) -> OsString {
        match self {
            RoutedEntry::Real(e) => EntryOps::file_name(&**e),
            RoutedEntry::Sim(e) => e.file_name(),
        }
    }

    fn kind(&self) -> io::Result<Kind> {
        match self {
            RoutedEntry::Real(e) => EntryOps::kind(&**e),
            RoutedEntry::Sim(e) => e.kind(),
        }
    }
}

impl Read for RoutedFile {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            RoutedFile::Real(f) => f.read(buf),
            RoutedFile::Sim(f) => f.read(buf),
        }
    }
}

impl Write for RoutedFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            RoutedFile::Real(f) => f.write(buf),
            RoutedFile::Sim(f) => f.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            RoutedFile::Real(f) => f.flush(),
            RoutedFile::Sim(f) => f.flush(),
        }
    }
}

macro_rules! both {
    ($self:ident, $f:ident, $method:ident($($arg:expr),*)) => {
        match $self {
            RoutedFile::Real($f) => FileOps::$method($f, $($arg),*),
            RoutedFile::Sim($f) => FileOps::$method($f, $($arg),*),
        }
    };
}

impl FileOps for RoutedFile {
    fn meta(&self) -> io::Result<Meta> {
        both!(self, f, meta())
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        both!(self, f, set_len(len))
    }

    fn set_mode(&self, mode: u32) -> io::Result<()> {
        both!(self, f, set_mode(mode))
    }

    fn set_modified(&self, time: SystemTime) -> io::Result<()> {
        both!(self, f, set_modified(time))
    }

    fn sync(&self) -> io::Result<()> {
        both!(self, f, sync())
    }

    fn full_sync(&self) -> io::Result<()> {
        both!(self, f, full_sync())
    }
}

/// The simulation both paths are in, `None` if neither is; `EXDEV` if they differ.
fn find2(a: &Path, b: &Path) -> io::Result<Option<Sim>> {
    match (find(a), find(b)) {
        (None, None) => Ok(None),
        (Some(x), Some(y)) if Arc::ptr_eq(&x.0, &y.0) => Ok(Some(x)),
        _ => Err(error(libc::EXDEV)),
    }
}

impl Fs for Routed {
    type File = RoutedFile;
    type Entry = RoutedEntry;
    type Entries = RoutedEntries;

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        match find(path) {
            Some(sim) => sim.read(path),
            None => Real.read(path),
        }
    }

    fn metadata(&self, path: &Path) -> io::Result<Meta> {
        match find(path) {
            Some(sim) => sim.metadata(path),
            None => Real.metadata(path),
        }
    }

    fn symlink_metadata(&self, path: &Path) -> io::Result<Meta> {
        match find(path) {
            Some(sim) => sim.symlink_metadata(path),
            None => Real.symlink_metadata(path),
        }
    }

    fn open(&self, path: &Path, how: &Open) -> io::Result<RoutedFile> {
        match find(path) {
            Some(sim) => sim.open(path, how).map(RoutedFile::Sim),
            None => Real.open(path, how).map(RoutedFile::Real),
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        match find2(from, to)? {
            Some(sim) => sim.rename(from, to),
            None => Real.rename(from, to),
        }
    }

    fn rename_swap(&self, a: &Path, b: &Path) -> io::Result<()> {
        match find2(a, b)? {
            Some(sim) => sim.rename_swap(a, b),
            None => Real.rename_swap(a, b),
        }
    }

    fn rename_excl(&self, from: &Path, to: &Path) -> io::Result<()> {
        match find2(from, to)? {
            Some(sim) => sim.rename_excl(from, to),
            None => Real.rename_excl(from, to),
        }
    }

    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        match find2(from, to)? {
            Some(sim) => sim.hard_link(from, to),
            None => Real.hard_link(from, to),
        }
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        match find(path) {
            Some(sim) => sim.remove_file(path),
            None => Real.remove_file(path),
        }
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        match find(path) {
            Some(sim) => sim.create_dir(path),
            None => Real.create_dir(path),
        }
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        match find(path) {
            Some(sim) => sim.create_dir_all(path),
            None => Real.create_dir_all(path),
        }
    }

    fn read_dir(&self, path: &Path) -> io::Result<RoutedEntries> {
        match find(path) {
            Some(sim) => sim.read_dir(path).map(RoutedEntries::Sim),
            None => Real.read_dir(path).map(RoutedEntries::Real),
        }
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        match find(path) {
            Some(sim) => sim.canonicalize(path),
            None => Real.canonicalize(path),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk;

    fn write(path: &Path, bytes: &[u8]) -> disk::File {
        let mut file = disk::open(path, &Open::write().create().truncate()).unwrap();
        file.write_all(bytes).unwrap();
        file
    }

    #[test]
    fn fsync_reaches_the_drive_cache_and_only_a_full_flush_the_disk() {
        let sim = Sim::new();
        let path = sim.root().join("a");
        sim.put(&path, b"");
        let file = write(&path, b"one");
        file.sync().unwrap();
        assert_eq!(sim.file_on_disk(&path).unwrap(), b"", "fsync isn't the disk");
        // Any full flush drains the drive's cache, the file's bytes with it.
        let other = write(&sim.root().join("b"), b"two");
        other.full_sync().unwrap();
        assert_eq!(sim.file_on_disk(&path).unwrap(), b"one");
        // A new file's name waits for its folder, its flushed bytes with it.
        assert_eq!(sim.file_on_disk(&sim.root().join("b")), None);
        disk::sync_dir(sim.root()).unwrap();
        assert_eq!(sim.file_on_disk(&sim.root().join("b")).unwrap(), b"two");
    }

    #[test]
    fn a_rename_is_atomic_and_on_the_disk_once_its_folder_is_flushed() {
        let sim = Sim::new();
        let (page, tmp) = (sim.root().join("page"), sim.root().join("tmp"));
        sim.put(&page, b"old");
        write(&tmp, b"new").full_sync().unwrap();
        disk::rename(&tmp, &page).unwrap();
        let after_cut = |sim: &Sim| -> HashSet<_> {
            sim.images(100, 0)
                .0
                .iter()
                .map(|image| {
                    let sim = Sim::new();
                    sim.reboot(image);
                    let at = |path: &Path| sim.file(&sim.root().join(path.file_name().unwrap()));
                    (at(&page), at(&tmp))
                })
                .collect()
        };
        let (old, new) = (Some(b"old".to_vec()), Some(b"new".to_vec()));
        // The temp file's own name was never flushed: lost with the rename, or kept beside.
        let unflushed: HashSet<_> = [
            (old.clone(), None),
            (old.clone(), new.clone()),
            (new.clone(), None),
        ]
        .into();
        assert_eq!(after_cut(&sim), unflushed, "old or new, never half or neither");
        disk::sync_dir(sim.root()).unwrap();
        assert_eq!(after_cut(&sim), [(new, None)].into());
    }

    #[test]
    fn a_power_cut_fails_every_step_after_it_and_keeps_what_was_flushed() {
        let sim = Sim::new();
        let path = sim.root().join("log");
        sim.put(&path, b"");
        let mut file = disk::open(&path, &Open::write().append()).unwrap();
        file.write_all(b"first\n").unwrap();
        file.full_sync().unwrap();
        sim.cut_at(sim.steps() + 1);
        file.write_all(b"second\n").unwrap();
        assert_eq!(
            file.full_sync().unwrap_err().raw_os_error(),
            Some(libc::EIO)
        );
        assert!(disk::read(&path).is_err());
        let (images, every) = sim.images(100, 0);
        assert!(every);
        let mut kept: Vec<Vec<u8>> = images
            .iter()
            .map(|image| {
                sim.reboot(image);
                sim.file(&path).unwrap()
            })
            .collect();
        kept.sort();
        assert_eq!(
            kept,
            [b"first\n".to_vec(), b"first\nsec".to_vec(), b"first\nsecond\n".to_vec()]
        );
    }

    #[test]
    fn another_app_acts_between_two_steps() {
        let sim = Sim::new();
        let path = sim.root().join("page");
        sim.put(&path, b"pile");
        let at = path.clone();
        sim.before(1, move |app| app.write_in_place(&at, b"theirs").unwrap());
        assert_eq!(disk::read(&path).unwrap(), b"pile");
        assert_eq!(disk::read(&path).unwrap(), b"theirs");
        assert_eq!(
            sim.trace().iter().map(|s| s.op).collect::<Vec<_>>(),
            [Op::Read, Op::Read]
        );
    }
}
