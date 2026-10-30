//! The order a save makes its file operations in, proved with Verus against the macOS crash model
//! (`scripts/check-verus.sh`; the model is `specs/save.qnt`'s and the simulated disk's,
//! `disk::sim`; the pilot was `docs/research/formal/pilots/verus/bench2_save.rs`).
//!
//! Every step goes through a `Seam`, whose operations are specified by what a power cut can leave
//! after each (`Fs`, `outcome`): a file's unflushed bytes are lost or partly kept, a rename or a
//! new name is atomic but kept only once its folder is flushed, the log keeps what was flushed.
//! Proved, for every path through `write_atomic`, `replace` (with `swap_in`), `write_new` and
//! `rename_new`, failures included: before and after every step, whatever a power cut leaves
//! (`crash_safe`) has the page holding what it held before or the whole new text, never part of
//! it; the new text only once the log has it (write-ahead, G2 in `docs/PLAN-guarantees.md`); and
//! once a save is acknowledged, the new text whatever happens (G1). One exception, said where
//! it's allowed (`torn_copy`): on a volume with neither exclusive renames nor hard links,
//! `rename_new` copies into a file made at the page's name, and a cut part way leaves part of the
//! text there (the log has all of it).
//!
//! Not modelled: another app writing between steps (G7: `expected` reads, and the simulated tests
//! check it), several pages, the log's segments (`log::segment`).
//!
//! Trusted: that each `Seam` operation of `Disk` does what its `ensures` say under the crash
//! model (`tests::every_save_leaves_old_or_new_and_acked_means_new`, on the simulated disk with a
//! power cut before every step); that each caller starts from a clean state (`start`).

use std::io;
use std::path::Path;

use vstd::prelude::*;

use super::{Saved, create_dirs, discard, kept_path, mode_of, parent_of, saved, temp_path};
use super::{Displaced, LEFT_BEHIND, NEW, TEMP};
use crate::disk::{self, File, FileOps, Open};

#[cfg(verus_keep_ghost)]
use super::crash::*;

verus! {

broadcast use super::crash::lemma_safe;

#[cfg(verus_keep_ghost)]
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExSaved(Saved);

/// The file operations a save makes, each specified by what it does to `Fs`. Each may only be
/// made where a power cut is safe (`crash_safe`): so the state between any two is checked.
pub(crate) trait Seam: Sized {
    spec fn fs(&self) -> Fs;

    /// Flushes the log (`DocLog::sync`).
    fn sync_log(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { logged_d: old(self).fs().logged_v, ..old(self).fs() }),
            final(self).fs() == old(self).fs() || final(self).fs() == (Fs {
                logged_d: old(self).fs().logged_v,
                ..old(self).fs()
            }),
    ;

    /// Makes the folder and picks the temp file's name and mode; fails for a path with no folder
    /// or no name.
    fn prepare(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Creates (or empties) the temp file.
    fn create_temp(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            only_new(old(self).fs(), final(self).fs()),
            r is Ok ==> final(self).fs().new == Seq::<u8>::empty() && !final(self).fs().new_flushed,
    ;

    fn write_temp(&mut self, buf: &[u8]) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            only_new(old(self).fs(), final(self).fs()),
            r is Ok ==> final(self).fs().new == old(self).fs().new + buf@
                && !final(self).fs().new_flushed,
    ;

    /// Gives the temp file the page's permissions.
    fn set_mode(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Flushes the temp file (`F_FULLFSYNC`).
    fn sync_temp(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { new_flushed: true, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    fn stat_temp(&self) -> (r: io::Result<Saved>)
        requires
            crash_safe(self.fs(), false),
    ;

    /// Closes the temp file.
    fn close_temp(&mut self)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Swaps the temp file and the page (`RENAME_SWAP`).
    fn swap(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
            !(old(self).fs().dir_v is Copy),
        ensures
            r is Ok ==> final(self).fs() == (Fs {
                dir_v: if old(self).fs().dir_v is Old {
                    Ptr::New
                } else {
                    Ptr::Old
                },
                ..old(self).fs()
            }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// Whether what's `at` is what the page is expected to hold, as the caller says.
    fn expected(&mut self, at: At) -> (r: io::Result<bool>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Whether anything is at the page's name.
    fn there(&mut self) -> (r: bool)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Renames the temp file over the page.
    fn rename(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { dir_v: Ptr::New, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// Renames the temp file to the page's name unless something is there (`RENAME_EXCL`).
    fn rename_excl(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { dir_v: Ptr::New, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// Links the temp file at the page's name unless something is there.
    fn hard_link(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { dir_v: Ptr::New, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// Removes the temp file's name (what it names is left to whatever else names it).
    fn remove_temp(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// `remove_temp`, remembering a temp file that won't go for the next save (`discard`).
    fn discard(&mut self)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Creates a file at the page's name unless something is there (`O_EXCL`).
    fn create_copy(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs {
                dir_v: Ptr::Copy,
                copy: Seq::<u8>::empty(),
                copy_flushed: false,
                copied: true,
                ..old(self).fs()
            }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// Copies the temp file into the copy.
    fn copy(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == (Fs { copy: final(self).fs().copy, ..old(self).fs() }),
            final(self).fs().copy.is_prefix_of(old(self).fs().new),
            r is Ok ==> final(self).fs().copy == old(self).fs().new,
    ;

    fn sync_copy(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { copy_flushed: true, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    fn close_copy(&mut self)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;

    /// Flushes the folder `prepare` made the page's (`F_FULLFSYNC`): its name is kept as it
    /// points now.
    fn sync_dir(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { dir_d: old(self).fs().dir_v, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// `sync_dir`, the folder named as `parent_of` names it (`.` for a bare name).
    fn sync_parent(&mut self) -> (r: io::Result<()>)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            r is Ok ==> final(self).fs() == (Fs { dir_d: old(self).fs().dir_v, ..old(self).fs() }),
            r is Err ==> final(self).fs() == old(self).fs(),
    ;

    /// A swap that couldn't be undone: the temp file, now holding what was at the page, kept
    /// under a name no cleaning removes, and the error saying where (`Displaced`).
    fn displaced(&mut self, error: io::Error) -> (r: io::Error)
        requires
            crash_safe(old(self).fs(), false),
        ensures
            final(self).fs() == old(self).fs(),
    ;
}

/// What `Seam::expected` is asked about.
pub(crate) enum At {
    /// The temp file, holding what was at the page just before a swap.
    Temp,
    /// The page.
    Page,
    /// Nothing is at the page.
    Nothing,
}

#[verifier::external_body]
fn not_there(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::ENOENT)
}

/// Volumes without swaps, exclusive renames or hard links (FAT, exFAT, some network ones), and
/// systems without `renamex_np`.
#[verifier::external_body]
fn unsupported(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL))
}

#[verifier::external_body]
fn taken(error: &io::Error) -> bool {
    error.raw_os_error() == Some(libc::EEXIST)
}

#[verifier::external_body]
fn already_exists(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::AlreadyExists
}

/// Writes `bytes` to the temp file and flushes it; nothing points at it yet.
fn fill_temp<S: Seam>(s: &mut S, bytes: &[u8], mode: bool) -> (r: io::Result<()>)
    requires
        crash_safe(old(s).fs(), false),
        old(s).fs().text == bytes@,
        old(s).fs().dir_v is Old,
        old(s).fs().dir_d is Old,
    ensures
        only_new(old(s).fs(), final(s).fs()),
        r is Ok ==> final(s).fs().new == bytes@ && final(s).fs().new_flushed,
{
    s.create_temp()?;
    s.write_temp(bytes)?;
    proof {
        assert(Seq::<u8>::empty() + bytes@ =~= bytes@);
    }
    if mode {
        s.set_mode()?;
    }
    s.sync_temp()
}

/// `save::write_atomic`: writes `bytes` to a temp file beside the page, flushes it, renames it
/// over the page and flushes the folder; on failure, removes the temp file. Ok: acknowledged.
pub(crate) fn write_atomic<S: Seam>(s: &mut S, bytes: &[u8]) -> (r: io::Result<()>)
    requires
        start(old(s).fs(), bytes@),
        // No log to wait for.
        old(s).fs().logged_d,
    ensures
        crash_safe(final(s).fs(), r is Ok),
{
    s.prepare()?;
    let result = write_atomic_steps(s, bytes);
    if result.is_err() {
        let _ = s.remove_temp();
    }
    result
}

fn write_atomic_steps<S: Seam>(s: &mut S, bytes: &[u8]) -> (r: io::Result<()>)
    requires
        start(old(s).fs(), bytes@),
        old(s).fs().logged_d,
    ensures
        crash_safe(final(s).fs(), r is Ok),
{
    let filled = fill_temp(s, bytes, true);
    s.close_temp();
    filled?;
    s.rename()?;
    s.sync_dir()
}

/// Why a save whose text must reach the log first failed: flushing the log, or the save.
#[derive(Debug)]
pub(crate) enum Failed {
    Log(io::Error),
    Save(io::Error),
}

impl Failed {
    /// The error, whichever step failed.
    pub(crate) fn into_error(self) -> io::Error {
        match self {
            Failed::Log(error) | Failed::Save(error) => error,
        }
    }
}

/// The result of a save that's acknowledged: the new file in place (`Some`) and its folder
/// flushed.
pub(crate) open spec fn acked(r: Result<Option<(Saved, io::Result<()>)>, Failed>) -> bool {
    r matches Ok(Some((_, synced))) && synced is Ok
}

/// `save::replace`: the log flushed (write-ahead), then the new file written whole and flushed
/// under a temp name, swapped in for the page only while the page is what's expected
/// (`swap_in`), then the folder flushed. `Some` once the new file is in place; acknowledged
/// once the folder is flushed too.
pub(crate) fn replace<S: Seam>(s: &mut S, bytes: &[u8]) -> (r: Result<
    Option<(Saved, io::Result<()>)>,
    Failed,
>)
    requires
        start(old(s).fs(), bytes@),
    ensures
        crash_safe(final(s).fs(), acked(r)),
{
    // Injected bug: the page is replaced before its text is flushed to the log.
    #[cfg(not(verus_bug_save_rename_first))]
    if let Err(error) = s.sync_log() {
        return Err(Failed::Log(error));
    }
    if let Err(error) = s.prepare() {
        return Err(Failed::Save(error));
    }
    let written = match fill_temp(s, bytes, true) {
        Ok(()) => s.stat_temp(),
        Err(error) => Err(error),
    };
    s.close_temp();
    let written = match written {
        Ok(written) => written,
        Err(error) => {
            s.discard();
            return Err(Failed::Save(error));
        },
    };
    match swap_in(s) {
        Ok(true) => {},
        Ok(false) => return Ok(None),
        Err(error) => return Err(Failed::Save(error)),
    }
    #[cfg(verus_bug_save_rename_first)]
    let _ = s.sync_log();
    // Injected bug: acknowledged before the folder is flushed.
    #[cfg(verus_bug_save_ack_early)]
    let synced = Ok(());
    #[cfg(not(verus_bug_save_ack_early))]
    let synced = s.sync_dir();
    Ok(Some((written, synced)))
}

/// Moves the temp file to the page if what's at the page is what's expected, and removes
/// whatever is left at the temp name. Says whether it did.
fn swap_in<S: Seam>(s: &mut S) -> (r: io::Result<bool>)
    requires
        crash_safe(old(s).fs(), false),
        old(s).fs().logged_d,
        old(s).fs().new_flushed,
        old(s).fs().new == old(s).fs().text,
        old(s).fs().dir_v is Old,
        old(s).fs().dir_d is Old,
        !old(s).fs().copied,
    ensures
        crash_safe(final(s).fs(), false),
        r matches Ok(true) ==> installed(final(s).fs()),
{
    match s.swap() {
        Ok(()) => {
            // The temp name now holds what the page held until this moment.
            let held = s.expected(At::Temp);
            let held_true = matches!(held, Ok(true));
            // Nested, not a let chain: Verus doesn't take let chains.
            #[allow(clippy::collapsible_if)]
            if !held_true {
                if let Err(error) = s.swap() {
                    // Couldn't put it back: it's kept beside, and the error says where.
                    return Err(s.displaced(error));
                }
            }
            s.discard();
            if !held_true {
                // Swapped back: the folder is flushed so the undo reaches the disk with the swap.
                s.sync_parent()?;
            }
            return held;
        },
        Err(error) => {
            // Nothing at the page, or a volume that can't swap: below.
            if !not_there(&error) && !unsupported(&error) {
                s.discard();
                return Err(error);
            }
        },
    }
    let moved = move_in(s);
    let moved_true = matches!(moved, Ok(true));
    if !moved_true {
        s.discard();
    }
    moved
}

/// Without a swap: checks what's at the page, then renames over it (a write landing between the
/// check and the rename is lost: the one window left, on volumes that can't swap), or, where
/// nothing is, moves the temp file there without replacing anything that appeared since.
fn move_in<S: Seam>(s: &mut S) -> (r: io::Result<bool>)
    requires
        crash_safe(old(s).fs(), false),
        old(s).fs().logged_d,
        old(s).fs().new_flushed,
        old(s).fs().new == old(s).fs().text,
        old(s).fs().dir_v is Old,
        old(s).fs().dir_d is Old,
        !old(s).fs().copied,
    ensures
        crash_safe(final(s).fs(), false),
        r matches Ok(true) ==> installed(final(s).fs()),
{
    let there = s.there();
    let at = if there {
        At::Page
    } else {
        At::Nothing
    };
    if !s.expected(at)? {
        return Ok(false);
    }
    if there {
        s.rename()?;
        Ok(true)
    } else {
        rename_new(s)
    }
}

/// `save::rename_new`: moves the temp file to the page unless something is there; says whether
/// it did. Never over a file at the page, even one that appears meanwhile: an exclusive rename,
/// else a hard link (made only where nothing is), else a file created only where nothing is and
/// filled from the temp file, which a power cut part way leaves part written (`torn_copy`).
pub(crate) fn rename_new<S: Seam>(s: &mut S) -> (r: io::Result<bool>)
    requires
        crash_safe(old(s).fs(), false),
        old(s).fs().logged_d,
        old(s).fs().new_flushed,
        old(s).fs().new == old(s).fs().text,
        old(s).fs().dir_v is Old,
        old(s).fs().dir_d is Old,
        !old(s).fs().copied,
    ensures
        crash_safe(final(s).fs(), false),
        r matches Ok(true) ==> installed(final(s).fs()),
{
    match s.rename_excl() {
        Ok(()) => return Ok(true),
        Err(error) => {
            if taken(&error) {
                return Ok(false);
            }
            if !unsupported(&error) {
                return Err(error);
            }
        },
    }
    match s.hard_link() {
        Ok(()) => {
            s.remove_temp()?;
            return Ok(true);
        },
        Err(error) => {
            if already_exists(&error) {
                return Ok(false);
            }
        },
    }
    if let Err(error) = s.create_copy() {
        return if already_exists(&error) {
            Ok(false)
        } else {
            Err(error)
        };
    }
    let filled = fill_copy(s);
    s.close_copy();
    filled
}

fn fill_copy<S: Seam>(s: &mut S) -> (r: io::Result<bool>)
    requires
        crash_safe(old(s).fs(), false),
        old(s).fs().logged_d,
        old(s).fs().new_flushed,
        old(s).fs().new == old(s).fs().text,
        old(s).fs().dir_v is Copy,
        old(s).fs().dir_d is Old,
        old(s).fs().copied,
        old(s).fs().copy == Seq::<u8>::empty(),
        !old(s).fs().copy_flushed,
    ensures
        crash_safe(final(s).fs(), false),
        final(s).fs().dir_v is Copy,
        final(s).fs().dir_d is Old,
        r matches Ok(true) ==> installed(final(s).fs()),
{
    proof {
        assert(Seq::<u8>::empty().is_prefix_of(old(s).fs().text));
    }
    s.copy()?;
    s.sync_copy()?;
    s.remove_temp()?;
    Ok(true)
}

/// `save::write_new`: the log flushed (write-ahead), then `bytes` written whole to a temp file,
/// flushed, moved to the page unless something is there (`rename_new`) and the folder flushed;
/// the temp file removed unless it was moved. `Ok(true)`: acknowledged.
pub(crate) fn write_new<S: Seam>(s: &mut S, bytes: &[u8]) -> (r: Result<bool, Failed>)
    requires
        start(old(s).fs(), bytes@),
    ensures
        crash_safe(final(s).fs(), r matches Ok(true)),
{
    if let Err(error) = s.sync_log() {
        return Err(Failed::Log(error));
    }
    if let Err(error) = s.prepare() {
        return Err(Failed::Save(error));
    }
    let result = write_new_steps(s, bytes);
    let created = matches!(result, Ok(true));
    if !created {
        let _ = s.remove_temp();
    }
    match result {
        Ok(created) => Ok(created),
        Err(error) => Err(Failed::Save(error)),
    }
}

fn write_new_steps<S: Seam>(s: &mut S, bytes: &[u8]) -> (r: io::Result<bool>)
    requires
        start(old(s).fs(), bytes@),
        old(s).fs().logged_d,
    ensures
        crash_safe(final(s).fs(), r matches Ok(true)),
{
    let filled = fill_temp(s, bytes, false);
    s.close_temp();
    filled?;
    let created = rename_new(s)?;
    if created {
        s.sync_dir()?;
    }
    Ok(created)
}

/// Which save a `Disk` makes, for what `Seam::prepare` does.
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// `write_atomic`: the page's permissions kept.
    Atomic,
    /// `replace`: the page's permissions kept, temp files an earlier save of it couldn't remove
    /// removed first.
    Replace,
    /// `write_new`: a new file, `0o644`.
    New,
    /// `rename_new`: the temp file given, nothing to prepare.
    Rename,
}

/// The real file system, through `disk`. Outside the proof (`external`): the verified functions
/// are generic over `Seam`, and only unverified code picks this one, so the closures stay
/// statically dispatched.
#[verifier::external]
pub(crate) struct Disk<'a, L, E> {
    path: &'a Path,
    kind: Kind,
    tmp: std::path::PathBuf,
    mode: u32,
    file: Option<File>,
    copy: Option<File>,
    /// Flushes the log holding the text (`DocLog::sync`), or nothing for a save needing none.
    flush_log: L,
    /// Says whether what's at the page (`None`: nothing) may be replaced (`replace`).
    expected: E,
}

#[verifier::external]
impl<'a, L, E> Disk<'a, L, E>
where
    L: FnMut() -> io::Result<()>,
    E: Fn(Option<&Path>) -> io::Result<bool>,
{
    /// A save of `path`.
    pub(crate) fn new(path: &'a Path, kind: Kind, flush_log: L, expected: E) -> Self {
        Disk {
            path,
            kind,
            tmp: std::path::PathBuf::new(),
            mode: 0,
            file: None,
            copy: None,
            flush_log,
            expected,
        }
    }

    /// Moving `from` to `path` (`rename_new`).
    pub(crate) fn rename(from: &Path, path: &'a Path, flush_log: L, expected: E) -> Self {
        Disk {
            path,
            kind: Kind::Rename,
            tmp: from.to_owned(),
            mode: 0,
            file: None,
            copy: None,
            flush_log,
            expected,
        }
    }
}

/// Trusted: what each operation does under the crash model
/// (`tests::every_save_leaves_old_or_new_and_acked_means_new`).
#[verifier::external]
impl<'a, L, E> Seam for Disk<'a, L, E>
where
    L: FnMut() -> io::Result<()>,
    E: Fn(Option<&Path>) -> io::Result<bool>,
{
    // Never read: the proofs see only `Seam`'s specification, never this impl.
    closed spec fn fs(&self) -> Fs {
        arbitrary()
    }

    fn sync_log(&mut self) -> (r: io::Result<()>) {
        (self.flush_log)()
    }

    fn prepare(&mut self) -> (r: io::Result<()>) {
        if let Kind::Rename = self.kind {
            return Ok(());
        }
        let dir = self.path.parent().ok_or_else(
            || io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"),
        )?;
        create_dirs(dir)?;
        let name = self.path.file_name().ok_or_else(
            || io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"),
        )?;
        if let Kind::Replace = self.kind {
            // Temp files an earlier save couldn't remove go first: those only, never another
            // temp beside the file (one may hold another app's text a failed save displaced).
            let mut left = Vec::new();
            LEFT_BEHIND.lock().unwrap_or_else(|e| e.into_inner()).retain(|(of, tmp)| {
                let mine = of == self.path;
                if mine {
                    left.push(tmp.clone());
                }
                !mine
            });
            for tmp in left {
                discard(&tmp, self.path);
            }
        }
        let suffix = match self.kind {
            Kind::New => NEW,
            _ => TEMP,
        };
        self.tmp = temp_path(dir, name, suffix);
        self.mode = match self.kind {
            Kind::New => 0o644,
            _ => mode_of(self.path),
        };
        Ok(())
    }

    fn create_temp(&mut self) -> (r: io::Result<()>) {
        self.file = Some(disk::open(&self.tmp, &Open::write().create().truncate().mode(self.mode))?);
        Ok(())
    }

    fn write_temp(&mut self, buf: &[u8]) -> (r: io::Result<()>) {
        io::Write::write_all(self.file.as_mut().expect("the temp file is open"), buf)
    }

    fn set_mode(&mut self) -> (r: io::Result<()>) {
        self.file.as_ref().expect("the temp file is open").set_mode(self.mode)
    }

    fn sync_temp(&mut self) -> (r: io::Result<()>) {
        self.file.as_ref().expect("the temp file is open").full_sync()
    }

    fn stat_temp(&self) -> (r: io::Result<Saved>) {
        // Renaming keeps the inode and the modification time.
        self.file.as_ref().expect("the temp file is open").meta().map(|meta| saved(&meta))
    }

    fn close_temp(&mut self) {
        self.file = None;
    }

    fn swap(&mut self) -> (r: io::Result<()>) {
        disk::rename_swap(&self.tmp, self.path)
    }

    fn expected(&mut self, at: At) -> (r: io::Result<bool>) {
        match at {
            At::Temp => (self.expected)(Some(&self.tmp)),
            At::Page => (self.expected)(Some(self.path)),
            At::Nothing => (self.expected)(None),
        }
    }

    fn there(&mut self) -> (r: bool) {
        disk::symlink_metadata(self.path).is_ok()
    }

    fn rename(&mut self) -> (r: io::Result<()>) {
        disk::rename(&self.tmp, self.path)
    }

    fn rename_excl(&mut self) -> (r: io::Result<()>) {
        disk::rename_excl(&self.tmp, self.path)
    }

    fn hard_link(&mut self) -> (r: io::Result<()>) {
        disk::hard_link(&self.tmp, self.path)
    }

    fn remove_temp(&mut self) -> (r: io::Result<()>) {
        disk::remove_file(&self.tmp)
    }

    fn discard(&mut self) {
        discard(&self.tmp, self.path)
    }

    fn create_copy(&mut self) -> (r: io::Result<()>) {
        self.copy = Some(disk::open(self.path, &Open::write().create_new())?);
        Ok(())
    }

    fn copy(&mut self) -> (r: io::Result<()>) {
        let copy = self.copy.as_mut().expect("the copy is open");
        io::copy(&mut disk::open(&self.tmp, &Open::read())?, copy).map(|_| ())
    }

    fn sync_copy(&mut self) -> (r: io::Result<()>) {
        self.copy.as_ref().expect("the copy is open").full_sync()
    }

    fn close_copy(&mut self) {
        self.copy = None;
    }

    fn sync_dir(&mut self) -> (r: io::Result<()>) {
        disk::sync_dir(self.path.parent().expect("a folder `prepare` made"))
    }

    fn sync_parent(&mut self) -> (r: io::Result<()>) {
        disk::sync_dir(parent_of(self.path))
    }

    fn displaced(&mut self, error: io::Error) -> (r: io::Error) {
        let kept = kept_path(self.path).unwrap_or_else(|| self.tmp.clone());
        let kept = if disk::rename(&self.tmp, &kept).is_ok() {
            kept
        } else {
            self.tmp.clone()
        };
        io::Error::new(error.kind(), Displaced { kept, error })
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use proptest::prelude::*;

    use super::super::{rename_new, replace, write_atomic, write_new_logged};
    use crate::disk::sim::Sim;
    use crate::disk::{self, FileOps, Open};

    /// Which of the proved saves.
    #[derive(Clone, Copy, Debug)]
    enum Save {
        Atomic,
        Replace,
        New,
        Rename,
    }

    struct Run {
        sim: Sim,
        page: PathBuf,
        log: PathBuf,
        acked: bool,
    }

    /// Sets up the page (holding `old`, or absent) and a log holding `new`, unflushed, on a fresh
    /// disk; cuts the power before step `cut` of the save and fails step `fail` with it; runs it.
    fn run(save: Save, old: Option<&str>, new: &str, swaps: bool, cut: u64, fail: Option<u64>) -> Run {
        let sim = if swaps { Sim::new() } else { Sim::new().without_swap() };
        let page = sim.root().join("days/page.md");
        let log = sim.root().join("log");
        let tmp = sim.root().join("days/.page.md.1-0.pile-new");
        if let Some(old) = old {
            sim.put(&page, old.as_bytes());
        }
        sim.put(&log, b"");
        if let Save::Rename = save {
            sim.put(&tmp, new.as_bytes());
        }
        sim.settle();
        let mut file = disk::open(&log, &Open::write().append()).unwrap();
        file.write_all(new.as_bytes()).unwrap();
        let start = sim.steps();
        sim.cut_at(start + cut);
        if let Some(fail) = fail {
            sim.fail_when(move |step| (step.n == start + fail).then_some(std::io::ErrorKind::Other));
        }
        let flush = || file.full_sync();
        let acked = match save {
            Save::Atomic => write_atomic(&page, new.as_bytes()).is_ok(),
            Save::Replace => matches!(
                replace(&page, new.as_bytes(), flush, |_: Option<&Path>| Ok(true)),
                Ok(Some(replaced)) if replaced.synced.is_ok()
            ),
            Save::New => matches!(write_new_logged(&page, new.as_bytes(), flush), Ok(Some(_))),
            // Not acknowledged: the caller flushes the folder.
            Save::Rename => {
                let _ = rename_new(&tmp, &page);
                false
            }
        };
        Run { sim, page, log, acked }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(1024))]

        /// What `order`'s proofs trust of the real file operations (`Disk`, specified by `Seam`):
        /// each save, on the simulated disk (macOS's crash model, `disk::sim`) with the power cut
        /// before any of its steps and any step failing, leaves on every disk the cut may leave
        /// the page as it was or the whole new text (`good`); part of it only after a copy where
        /// nothing was (`torn_copy`); the new text only with the log holding it, for the saves
        /// that flush one first (`replace`, `write_new`); and once acknowledged, the new text.
        #[test]
        fn every_save_leaves_old_or_new_and_acked_means_new(
            save in prop_oneof![Just(Save::Atomic), Just(Save::Replace), Just(Save::New), Just(Save::Rename)],
            old in proptest::option::of("[a-z]{0,6}"),
            new in "[A-Z]{1,12}",
            swaps in any::<bool>(),
            cut in 0u64..24,
            fail in proptest::option::of(0u64..24),
            seed in any::<u64>(),
        ) {
            let Run { sim, page, log, acked } = run(save, old.as_deref(), &new, swaps, cut, fail);
            let logs = matches!(save, Save::Replace | Save::New);
            let (images, _) = sim.images(64, seed);
            for image in &images {
                sim.reboot(image);
                let there = sim.file(&page);
                let whole = there.as_deref() == Some(new.as_bytes());
                let as_was = there.as_deref() == old.as_deref().map(str::as_bytes);
                let torn_copy = !swaps
                    && old.is_none()
                    && there.as_ref().is_some_and(|b| new.as_bytes().starts_with(b));
                prop_assert!(as_was || whole || torn_copy, "{save:?}: the page holds {there:?}");
                if whole && logs {
                    let logged = sim.file(&log);
                    prop_assert_eq!(logged.as_deref(), Some(new.as_bytes()), "{:?}: the page is ahead of the log", save);
                }
                if acked {
                    prop_assert!(whole, "{save:?}: acknowledged, but the page holds {there:?}");
                }
            }
        }
    }
}
