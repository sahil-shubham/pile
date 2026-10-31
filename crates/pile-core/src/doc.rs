//! One open document: the page on disk, its edit log, and the write-ahead save path.
//!
//! The editor holds the whole file (`text`); pages pile created (day pages and notes: `id` and
//! `created` frontmatter) keep that frontmatter apart as their `Page`'s, and the editor folds it
//! away (D26). Every other file is saved as it is, and pile never adds anything to it. Every change
//! goes to the log first (`apply` with the editor's own changes, `replace` or `update` with the
//! whole text or body), then reaches the file on `save`. pile keeps carets and thread places as
//! body offsets and converts them with `body_start`.
//!
//! Files pile didn't create are known by their path. When one is renamed or moved while pile
//! isn't looking, opening it at the new path takes its history along (`index`).
//!
//! Another app may change the file while it's open here. As it writes, a save reads what the
//! file holds (by its text, never its size and time): when it isn't what pile last wrote or read
//! there, nothing is written over it. The change is taken in as an outside edit, merged with the
//! writing here (`incoming`, `take`), and the page is saved with both (`docs/PLAN-sync.md`,
//! "Edits from outside pile").
//!
//! A file has one writer: while a `Doc` holds it, opening it again in the same process fails with
//! `io::ErrorKind::ResourceBusy` (`Claim`).

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use jiff::Zoned;
use jiff::civil::Date;
use ulid::Ulid;

use crate::ages::Ages;
use crate::disk;
use crate::edits;
use crate::index;
use crate::log::{self, By, DocLog, Record, Recovery, SnapWhy, Src, Target, state_hash};
use crate::page::{self, Page};
use crate::pile::PileDir;
use crate::save::{self, Saved};

/// What opening found, for the one-line notice the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Nothing to say.
    Normal,
    /// Typing that hadn't reached the file was restored from the log and saved.
    Recovered,
    /// The file changed elsewhere while there was unsaved typing here; that typing is kept in the
    /// history at `unsaved_seq`.
    Conflict { unsaved_seq: u64 },
    /// Edits from other devices couldn't be taken in: this device's own history doesn't fit
    /// what they merge to (`Doc::take_in`). Its text is kept as it was; nothing was merged.
    Unmerged(String),
    /// A save cut short left text beside the file that isn't pile's (another app's, which the
    /// save swapped out and couldn't put back): kept at `at`, nothing taken from it.
    Kept { at: PathBuf },
}

/// What saving did (`Doc::save_unless_changed`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saving {
    /// The file holds the page now.
    Wrote,
    /// Nothing needed writing.
    Nothing,
    /// The file changed outside pile since pile last wrote or read it, so nothing was written
    /// over it. `Doc::incoming` takes the change in, and saves the page with it.
    ChangedOutside,
}

/// How the file changed outside pile while it was open (`Incoming::outside`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outside {
    /// Nothing here was unsaved: the page becomes what the file holds.
    Taken,
    /// Merged with writing here that wasn't saved yet: the page holds both.
    Merged,
    /// Writing here that wasn't saved couldn't be merged with it (what the file held before it
    /// changed is unknown): the page becomes what the file holds, and that writing is kept in
    /// the history at `unsaved_seq`, as opening does (`Opened::Conflict`).
    Kept { unsaved_seq: u64 },
}

/// Other writers' edits merged but not yet taken in (`Doc::incoming`): nothing is recorded or
/// written until `Doc::take` takes it, and only onto the text it was worked out from. Or the
/// file's own change, made outside pile (`file`).
#[derive(Debug)]
pub struct Incoming {
    /// The text it was worked out from.
    base: String,
    heads: Vec<log::LogId>,
    ops: Vec<log::Op>,
    next: String,
    /// What was left out of the merge and why (`edits::History::problems`).
    problems: Vec<String>,
    /// The file changed outside pile: this is that change, not other writers' edits.
    file: Option<FromFile>,
}

/// The file as a change made outside pile left it (`Incoming::file`).
#[derive(Debug)]
struct FromFile {
    text: String,
    stat: Saved,
    outside: Outside,
    /// What the file itself holds, when the change is another app's write a failed save
    /// displaced (`Doc::displaced`): pile's own text, not `text`.
    holds: Option<String>,
}

impl Incoming {
    /// How the file changes, in order, for the editor to apply as changes from elsewhere.
    pub fn ops(&self) -> &[log::Op] {
        &self.ops
    }

    /// Writing from other devices that couldn't be read, so isn't in this merge: one plain
    /// sentence each.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    /// When this is a change made to the file outside pile, how it lands.
    pub fn outside(&self) -> Option<&Outside> {
        self.file.as_ref().map(|file| &file.outside)
    }
}

/// What the file holds, as pile last wrote or read it there: by its text's hash, which is always
/// what's compared (a file's size and time can stay the same through a rewrite on volumes with
/// coarse times).
#[derive(Debug)]
struct OnDisk {
    hash: String,
    /// What it holds, while that isn't a state in the history (a change from outside merged
    /// with writing here, not written yet): what the next change made outside started from.
    text: Option<String>,
}

/// The file compared with what pile last knew it held (`Doc::look`).
enum Disk {
    Same,
    /// Another app's text (`holds`: what the file holds, when that text was displaced from it).
    Changed {
        text: String,
        stat: Saved,
        holds: Option<String>,
    },
    Gone,
}

/// How many times a save takes in a file that keeps changing outside pile before it gives up.
const SAVE_TRIES: usize = 3;

/// Reads a document's ages from its history (`Doc::ages_job`); `Send`, for a background thread.
pub struct AgesJob {
    dir: Option<PathBuf>,
    /// The length of the text the log ends at; a history that replays to another length is
    /// wrong and gives no ages.
    logged: usize,
    /// The file's length, for a history without ages.
    len: usize,
}

impl AgesJob {
    pub fn run(self) -> Ages {
        let unknown = || Ages::unknown(self.len);
        self.dir
            .as_deref()
            .and_then(|dir| crate::log::read_history(dir).ok())
            .and_then(|records| Ages::from_history(&records))
            .filter(|ages| ages.len() == self.logged)
            .unwrap_or_else(unknown)
    }
}

/// The files this process has open as a `Doc`, by canonical path, each with its holder's `Claim`
/// number.
static CLAIMED: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());
static NEXT_CLAIM: AtomicU64 = AtomicU64::new(0);

/// A file held for writing; let go when dropped.
struct Claim {
    path: PathBuf,
    id: u64,
}

impl Claim {
    fn take(path: &Path) -> io::Result<Claim> {
        let path = canonical(path);
        let mut claimed = CLAIMED.lock().unwrap_or_else(|e| e.into_inner());
        if claimed.contains_key(&path) {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                format!("{} is already open", path.display()),
            ));
        }
        let id = NEXT_CLAIM.fetch_add(1, Ordering::Relaxed);
        claimed.insert(path.clone(), id);
        Ok(Claim { path, id })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut claimed = CLAIMED.lock().unwrap_or_else(|e| e.into_inner());
        if claimed.get(&self.path) == Some(&self.id) {
            claimed.remove(&self.path);
        }
    }
}

/// Lets go of every file under `root` as a crash would, though the `Doc`s holding them live on.
/// For tests that start a second pile in this process to stand for the next launch after a crash.
#[doc(hidden)]
pub fn forget_open_files(root: &Path) {
    let root = canonical(root);
    CLAIMED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|path, _| !path.starts_with(&root));
}

/// `path` as the file system resolves it, for a file that may not exist yet: its nearest
/// existing folder resolved, the rest as given.
fn canonical(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut at = path;
    loop {
        if let Ok(real) = disk::canonicalize(at) {
            return rest.iter().rev().fold(real, |real, name| real.join(name));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                at = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

pub struct Doc {
    path: PathBuf,
    private: PathBuf,
    /// Who this device writes as (`PileDir::writer`).
    writer: String,
    page: Page,
    /// `None` for a day page before its first keystroke: nothing exists on disk yet.
    log: Option<DocLog>,
    /// The log is ahead of the file.
    unsaved: bool,
    /// A change that reached the page but not the log (its write failed), with the source and start
    /// of the batch that made it: the log catches up with one diff, recorded as that batch, before
    /// anything else is recorded, synced, saved or merged (`catch_up`).
    pending: Option<(Src, Zoned)>,
    /// The doc id, for files known by their path: saves keep the index of where they are current.
    path_id: Option<String>,
    /// A pile page: the editor sees the body, pile keeps the frontmatter. Otherwise the whole file.
    managed: bool,
    /// Created as a pile page (with frontmatter) on its first keystroke: day pages.
    new_page: bool,
    /// The day, for a day page: its id and frontmatter come from the date (`Page::day`).
    day: Option<Date>,
    /// What the file holds, as pile last wrote or read it there; `None` when pile knows of no
    /// file (a page before its first keystroke). A save writes only over that (`look`).
    disk: Option<OnDisk>,
    /// The text a save that failed part way was writing (its hash, and it): it may be in the
    /// file now (`save::replace` can fail after the swap), and is pile's own, not another app's
    /// (`look`).
    writing: Option<(String, String)>,
    /// Where another app's write is kept that a failed save swapped out of the file and couldn't
    /// put back (`save::Displaced`): taken in as a change from outside before anything is
    /// written (`look`).
    displaced: Option<PathBuf>,
    /// This file's one writer is this `Doc`.
    _claim: Claim,
}

impl Doc {
    /// A day page: created as a pile page on its first keystroke.
    pub fn open_day(pile: &PileDir, date: Date, now: &Zoned) -> io::Result<(Doc, Opened)> {
        let (mut doc, opened) = Self::open_as(pile.day_page(date), pile, true, now)?;
        doc.day = Some(date);
        // Before its first keystroke a day page is its frontmatter, as every device makes it.
        if doc.log.is_none() {
            doc.page = Page::day(date);
        }
        Ok((doc, opened))
    }

    /// Any file. A missing one is created, plain, on its first keystroke. Fails with
    /// `io::ErrorKind::ResourceBusy` while another `Doc` has the file open.
    pub fn open(path: PathBuf, pile: &PileDir, now: &Zoned) -> io::Result<(Doc, Opened)> {
        Self::open_as(path, pile, false, now)
    }

    /// Makes a new pile page at `path` (`id`, `created`, then `body`), written at once, so a link to
    /// it leads somewhere before anything is typed in it; all of it is logged as pile's (`meta`).
    /// Returns its id, or `None` when a file is already there: that file is left exactly as it is.
    /// Fails with `io::ErrorKind::ResourceBusy` while a `Doc` has the missing path open.
    pub fn create_page(
        path: &Path,
        pile: &PileDir,
        body: &str,
        now: &Zoned,
    ) -> io::Result<Option<String>> {
        if disk::symlink_metadata(path).is_ok() {
            return Ok(None);
        }
        let _claim = Claim::take(path)?;
        let ulid = Ulid::generate();
        let id = ulid.to_string();
        let page = Page::new(ulid, now);
        let text = page.text() + body;
        // The log first, as for a day page's first keystroke: its history starts empty and the
        // frontmatter is pile's first edit. Flushed before the file is written (write-ahead,
        // proved: `save::order::write_new`); the `save` after it is left to the next flush
        // (`DocLog::open` records it if it's lost).
        let (mut log, _) = DocLog::open(&pile.private(), pile.writer(), &id, path, now)?;
        log.record(&text, Src::Meta, now, now)?;
        // Written without replacing anything, even a file that appeared since the check (its
        // history, under a fresh id, is then simply never used).
        let written = save::write_new_logged(path, text.as_bytes(), || log.sync());
        let Some(saved) = written.map_err(save::Failed::into_error)? else {
            return Ok(None);
        };
        log.saved(path, saved, By::Pile, now)?;
        Ok(Some(id))
    }

    fn open_as(
        path: PathBuf,
        pile: &PileDir,
        new_page: bool,
        now: &Zoned,
    ) -> io::Result<(Doc, Opened)> {
        let _claim = Claim::take(&path)?;
        let mut doc = Doc {
            path,
            private: pile.private(),
            writer: pile.writer().to_owned(),
            page: Page::whole(""),
            log: None,
            unsaved: false,
            pending: None,
            path_id: None,
            managed: new_page,
            new_page,
            day: None,
            disk: None,
            writing: None,
            displaced: None,
            _claim,
        };
        let Some((text, _)) = read_file(&doc.path)? else {
            // A page with no file yet: its temps are of a first save (a day page's id is its
            // date's; any other file is known by its path).
            let id = match pile.day_of(&doc.path).filter(|_| new_page) {
                Some(date) => page::day_id(date).to_string(),
                None => path_id(&doc.path, &doc.private),
            };
            let opened = match sort_temps(&doc.path, &doc.private, &doc.writer, &id) {
                Some(at) => Opened::Kept { at },
                None => Opened::Normal,
            };
            return Ok((doc, opened));
        };
        doc.disk = Some(OnDisk {
            hash: state_hash(&text),
            text: None,
        });
        let parsed = Page::parse(&text);
        doc.managed = is_pile_page(&parsed);
        let id = resolve_id(&parsed, &doc.path, &doc.private, &doc.writer);
        let by_path = own_id(&parsed) != Some(id.as_str());
        // What a save cut short left beside it, sorted out before anything is written.
        let kept = sort_temps(&doc.path, &doc.private, &doc.writer, &id);
        let moved_from = by_path
            .then(|| index::adopt(&doc.private, &doc.writer, &id, &doc.path, &text))
            .flatten();
        let (mut log, recovery) = DocLog::open(&doc.private, &doc.writer, &id, &doc.path, now)?;
        if let Some(from) = &moved_from {
            log.moved(from, &doc.path, now)?;
        }
        doc.path_id = by_path.then_some(id);
        doc.page = doc.page_of(log.text());
        log.opened(now)?;
        log.sync()?;
        doc.log = Some(log);
        let opened = match recovery {
            Recovery::Fresh | Recovery::Clean | Recovery::External => Opened::Normal,
            Recovery::Unsaved { .. } => {
                doc.unsaved = true;
                doc.save(now)?;
                Opened::Recovered
            }
            Recovery::Both { unsaved_seq } => Opened::Conflict { unsaved_seq },
        };
        if let (Some(id), Some(log)) = (&doc.path_id, &doc.log) {
            // The file now holds the latest state, whichever way opening went.
            index::note(&doc.private, id, &doc.path, &state_hash(log.text()));
        }
        // What other devices wrote while this one wasn't looking.
        let opened = match doc.take_in(now) {
            Ok(_) => opened,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => match opened {
                Opened::Normal => Opened::Unmerged(error.to_string()),
                other => other,
            },
            // The file went just after it was read: the next save says so (`gone`).
            Err(error) if error.kind() == io::ErrorKind::NotFound => opened,
            Err(error) => return Err(error),
        };
        // Another app's text a save swapped out and couldn't put back: the most important.
        let opened = match (kept, opened) {
            (Some(at), Opened::Normal | Opened::Recovered) => Opened::Kept { at },
            (_, opened) => opened,
        };
        Ok((doc, opened))
    }

    fn page_of(&self, text: &str) -> Page {
        if self.managed {
            Page::parse(text)
        } else {
            Page::whole(text)
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn body(&self) -> &str {
        self.page.body()
    }

    /// The whole file as the page holds it, frontmatter and all: what the editor shows.
    pub fn text(&self) -> String {
        self.page.text()
    }

    /// Where the body starts in the file (`body_start`): the frontmatter's length on a pile page,
    /// else 0.
    pub fn body_start(&self) -> usize {
        self.page.front_len()
    }

    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// What reading the file's ages needs, to run off the UI thread: running the job reads the
    /// whole history. Bytes without history (the file as pile first found it, a damaged
    /// stretch) have no age.
    pub fn ages_job(&self) -> AgesJob {
        AgesJob {
            dir: self.log.as_ref().map(|log| log.dir().to_path_buf()),
            logged: self.log.as_ref().map_or(0, |log| log.text().len()),
            len: self.page.front_len() + self.body().len(),
        }
    }

    /// Whether the page exists on disk (a day page doesn't until its first keystroke).
    pub fn has_file(&self) -> bool {
        self.log
            .as_ref()
            .is_some_and(|log| log.last_save().is_some())
    }

    /// Records the editor's body into the log. The first non-empty body of a new day page creates
    /// the page (id, created) and writes the file at once, so its id is findable after a crash.
    pub fn update(&mut self, body: &str, src: Src, t0: &Zoned, now: &Zoned) -> io::Result<()> {
        self.catch_up(now)?;
        if body == self.page.body() {
            return Ok(());
        }
        self.open_log(now)?;
        self.page.set_body(body);
        self.pending = Some((src, t0.clone()));
        let log = self.log.as_mut().expect("open_log opened it");
        log.record(&self.page.text(), src, t0, now)?;
        self.pending = None;
        self.unsaved = true;
        if log.last_save().is_none() {
            // A file that appeared meanwhile is taken in by the editor (`incoming`), not here.
            self.save_unless_changed(now)?;
        }
        Ok(())
    }

    /// Records the editor's changes to the file (what `text` returns): `ops` in order, each
    /// against the text the ones before it made, as `pile_markdown::ChangeSet::iter_sequential`
    /// gives an editor's change. The path that needs no diff and no copy of the whole text when
    /// the changes stay out of the frontmatter; the first change to a new day page creates it, as
    /// `update` does. Fails with `ErrorKind::InvalidData`, changing nothing, when an op doesn't
    /// fit the text: the editor and the page disagree, and the whole text (`replace`) settles it.
    pub fn apply(
        &mut self,
        ops: Vec<log::Op>,
        src: Src,
        t0: &Zoned,
        now: &Zoned,
    ) -> io::Result<()> {
        if ops.iter().all(log::Op::is_empty) {
            return Ok(());
        }
        self.catch_up(now)?;
        let front = self.page.front_len();
        let steps = if ops.iter().all(|op| op.from >= front) {
            // Only the body changes (an op at the body's start is the body's), so the frontmatter
            // the ops pass by stays where it is.
            let body_ops = ops.into_iter().map(|op| op.shifted_back(front));
            log::steps(self.page.body_mut(), body_ops)
                .map(|steps| steps.into_iter().map(|op| op.shifted(front)).collect())
        } else {
            // Into the frontmatter (open in the editor): the page is split again after.
            let mut text = self.page.text();
            let steps = log::steps(&mut text, ops);
            if steps.is_some() {
                self.page = self.page_of(&text);
            }
            steps
        };
        let Some(file_ops) = steps else {
            return Err(invalid(
                "an edit doesn't fit the page it was made to".into(),
            ));
        };
        // The page has the change now; from here a failure leaves the log behind it.
        self.pending = Some((src, t0.clone()));
        self.open_log(now)?;
        let log = self.log.as_mut().expect("open_log opened it");
        log.record_ops(file_ops, src, t0, now)?;
        self.pending = None;
        self.unsaved = true;
        if log.last_save().is_none() {
            self.save_unless_changed(now)?;
        }
        Ok(())
    }

    /// Records the editor's whole text, as one change from what the page holds: how the editor
    /// settles the page after a batch failed to fit (`apply`).
    pub fn replace(&mut self, text: &str, src: Src, t0: &Zoned, now: &Zoned) -> io::Result<()> {
        self.catch_up(now)?;
        match log::diff(&self.page.text(), text) {
            Some(op) => self.apply(vec![op], src, t0, now),
            None => Ok(()),
        }
    }

    /// Opens the log when the page has none yet: a new day page's history starts from its
    /// frontmatter, which it has held from the start (`open_day`); a missing file starts its
    /// history empty. The page is left as it is: the editor holds the whole file, so a first
    /// change may already have changed the frontmatter, and the ops it records are against the
    /// text the history starts from.
    fn open_log(&mut self, now: &Zoned) -> io::Result<()> {
        if self.log.is_none() {
            let log = if self.new_page {
                let (id, start) = match self.day {
                    Some(date) => (page::day_id(date), Page::day(date)),
                    None => {
                        let id = Ulid::generate();
                        (id, Page::new(id, now))
                    }
                };
                // A day page's history starts from its frontmatter, which every device makes the
                // same, so their histories start from the same text and merge (`PLAN-sync.md`).
                DocLog::start(
                    &self.private,
                    &self.writer,
                    &id.to_string(),
                    &self.path,
                    &start.text(),
                    None,
                    now,
                )?
            } else {
                let id = path_id(&self.path, &self.private);
                let (log, _) = DocLog::open(&self.private, &self.writer, &id, &self.path, now)?;
                self.path_id = Some(id);
                log
            };
            self.log = Some(log);
        }
        Ok(())
    }

    /// Brings the log up to the page when a change reached the page but not the log: the
    /// difference, recorded as `update` records it, as the batch that made it.
    fn catch_up(&mut self, now: &Zoned) -> io::Result<()> {
        let Some((src, t0)) = self.pending.take() else {
            return Ok(());
        };
        let caught_up = self.open_log(now).and_then(|()| {
            let log = self.log.as_mut().expect("open_log opened it");
            log.record(&self.page.text(), src, &t0, now)
        });
        if let Err(error) = caught_up {
            self.pending = Some((src, t0));
            return Err(error);
        }
        self.unsaved = true;
        Ok(())
    }

    /// Writes the file if the log is ahead of it. A change made to the file outside pile since
    /// pile last wrote or read it is taken in first, merged with the writing here, so neither is
    /// lost (`incoming`); for a page open in an editor, which must see that change too, use
    /// `save_unless_changed`. Returns whether anything was written. Fails with
    /// `ErrorKind::NotFound` when the file was moved or deleted outside pile: it isn't made again,
    /// and the writing stays in the history (`gone`).
    pub fn save(&mut self, now: &Zoned) -> io::Result<bool> {
        for _ in 0..SAVE_TRIES {
            let saving = match self.save_unless_changed(now)? {
                Saving::ChangedOutside => match self.outside_change(now)? {
                    Some(incoming) => self.take(incoming, now)?,
                    // Changed back meanwhile.
                    None => continue,
                },
                saving => saving,
            };
            match saving {
                Saving::Wrote => return Ok(true),
                Saving::Nothing => return Ok(false),
                Saving::ChangedOutside => {}
            }
        }
        Err(io::Error::other(
            "the file keeps changing outside pile; the next save tries again",
        ))
    }

    /// Writes the file if the log is ahead of it and the file holds what pile last wrote or read
    /// there. When it doesn't (another app changed it), nothing is written over it:
    /// `Saving::ChangedOutside`, and `incoming` takes the change in. Fails with
    /// `ErrorKind::NotFound` when the file was moved or deleted outside pile (`gone`).
    pub fn save_unless_changed(&mut self, now: &Zoned) -> io::Result<Saving> {
        // Write-ahead: what the page holds is in the log, flushed, before it's in the file, so
        // the file never holds text the log can't reproduce, whenever the power goes.
        self.catch_up(now)?;
        if self.log.is_none() || !self.unsaved {
            return Ok(Saving::Nothing);
        }
        // Another app's write a failed save displaced is taken in first, never written over.
        if self.displaced.is_some() {
            return Ok(Saving::ChangedOutside);
        }
        let text = self.page.text();
        let hash = state_hash(&text);
        let known = self.disk.as_ref().map(|disk| disk.hash.as_str());
        let log = self.log.as_ref().expect("checked above");
        // What's there is read at the moment of writing (on Apple disks, the file just swapped
        // out): only what pile last wrote or read there, or this very text, is written over. The
        // log is flushed first (proved: `save::order::replace`).
        let replaced = match save::replace(
            &self.path,
            text.as_bytes(),
            || log.sync(),
            |there| holds(known, &hash, there),
        ) {
            Ok(replaced) => replaced,
            Err(save::Failed::Log(error)) => return Err(error),
            Err(save::Failed::Save(error)) => {
                if let Some(kept) = save::displaced(&error) {
                    self.displaced = Some(kept.to_owned());
                }
                self.writing = Some((hash, text));
                return Err(error);
            }
        };
        let Some(replaced) = replaced else {
            return match (&self.disk, disk::symlink_metadata(&self.path)) {
                (Some(_), Err(e)) if e.kind() == io::ErrorKind::NotFound => Err(gone()),
                _ => Ok(Saving::ChangedOutside),
            };
        };
        // The file holds the page from here, whatever fails next: a retry mustn't take pile's
        // own text for a change from outside.
        self.disk = Some(OnDisk { hash, text: None });
        replaced.synced?;
        // Left to the next flush: lost, the file still holds the log's latest state, which
        // `look` and `DocLog::open` take as pile's own (the latter records the `save` again).
        let log = self.log.as_mut().expect("checked above");
        log.saved(&self.path, replaced.saved, By::Pile, now)?;
        self.unsaved = false;
        if let (Some(id), Some(disk)) = (&self.path_id, &self.disk) {
            index::note(&self.private, id, &self.path, &disk.hash);
        }
        Ok(Saving::Wrote)
    }

    /// The file compared with what pile last wrote or read there, by what it holds. pile's own
    /// text (a save whose record failed after the file was in place) counts as the same. Another
    /// app's write a failed save displaced (`displaced`) comes first, while the file holds pile's
    /// own text.
    fn look(&mut self) -> io::Result<Disk> {
        let Some((text, stat)) = read_file(&self.path)? else {
            return Ok(match self.disk {
                Some(_) => Disk::Gone,
                None => Disk::Same,
            });
        };
        let hash = state_hash(&text);
        let known =
            |disk: &Option<OnDisk>, hash: &str| disk.as_ref().is_some_and(|d| d.hash == hash);
        if let Some(kept) = &self.displaced {
            let own = known(&self.disk, &hash)
                || self.writing.as_ref().is_some_and(|(h, _)| *h == hash)
                || self
                    .log
                    .as_ref()
                    .is_some_and(|log| state_hash(log.text()) == hash);
            if own {
                match read_file(kept)? {
                    Some((theirs, stat)) if !known(&self.disk, &state_hash(&theirs)) => {
                        return Ok(Disk::Changed {
                            text: theirs,
                            stat,
                            holds: Some(text),
                        });
                    }
                    // Gone, or what pile last knew the file held: nothing to take in.
                    _ => self.displaced = None,
                }
            }
        }
        if known(&self.disk, &hash) {
            return Ok(Disk::Same);
        }
        // What a failed save left in place: pile's own text, which the history holds.
        if let Some((_, written)) = self.writing.take_if(|(h, _)| *h == hash) {
            self.disk = Some(OnDisk {
                hash,
                text: Some(written),
            });
            return Ok(Disk::Same);
        }
        if self
            .log
            .as_ref()
            .is_some_and(|log| state_hash(log.text()) == hash)
        {
            self.disk = Some(OnDisk { hash, text: None });
            return Ok(Disk::Same);
        }
        Ok(Disk::Changed {
            text,
            stat,
            holds: None,
        })
    }

    /// What the file held when pile last wrote or read it: where a change made outside since
    /// started from. `None` when pile can't tell.
    fn known_text(&self) -> io::Result<Option<Cow<'_, str>>> {
        let Some(log) = &self.log else {
            return Ok(None);
        };
        let Some(known) = &self.disk else {
            // There was no file: what's there now started from nothing, as the page did (a day
            // page from the frontmatter every device starts it with).
            return Ok(Some(Cow::Owned(
                self.day.map(|day| Page::day(day).text()).unwrap_or_default(),
            )));
        };
        if let Some(text) = &known.text {
            return Ok(Some(Cow::Borrowed(text)));
        }
        if state_hash(log.text()) == known.hash {
            return Ok(Some(Cow::Borrowed(log.text())));
        }
        // An earlier state of the history: the latest one saved as it.
        let records = log::history(&self.private, &self.writer, log.doc_id())?;
        let Some(at) = records
            .iter()
            .rposition(|r| matches!(r, Record::Save { h, .. } if *h == known.hash))
        else {
            return Ok(None);
        };
        let state = log::state_at(
            &self.private,
            &self.writer,
            log.doc_id(),
            Target::Record(at),
        )?;
        Ok(state
            .map(|(_, text)| text)
            .filter(|text| state_hash(text) == known.hash)
            .map(Cow::Owned))
    }

    /// A change made to the file outside pile, worked out as an `Incoming`: merged with the
    /// writing here that isn't saved yet. `None` when the file holds what pile last knew it
    /// held. Fails with `ErrorKind::NotFound` when it was moved or deleted (`gone`).
    fn outside_change(&mut self, now: &Zoned) -> io::Result<Option<Incoming>> {
        let (text, stat, holds) = match self.look()? {
            Disk::Same => return Ok(None),
            Disk::Gone => return Err(gone()),
            Disk::Changed { text, stat, holds } => (text, stat, holds),
        };
        // What the editor holds; a page with no history yet starts one (opening it may read
        // the file into it already).
        let shown = self.page.text();
        self.open_log(now)?;
        let log = self.log.as_ref().expect("open_log opened it");
        let ours = log.text();
        let (next, outside) = if !self.unsaved {
            (text.clone(), Outside::Taken)
        } else {
            let merged = self
                .known_text()?
                .and_then(|base| edits::merge_texts(&base, ours, &text).ok());
            match merged {
                Some(merged) => (merged, Outside::Merged),
                None => (
                    text.clone(),
                    Outside::Kept {
                        unsaved_seq: log.seq(),
                    },
                ),
            }
        };
        Ok(Some(Incoming {
            base: ours.to_owned(),
            heads: Vec::new(),
            ops: log::diff(&shown, &next).into_iter().collect(),
            next,
            problems: Vec::new(),
            file: Some(FromFile {
                text,
                stat,
                outside,
                holds,
            }),
        }))
    }

    /// Edits other writers made to this page that this device hasn't taken in yet (their
    /// folders in `log/<doc-id>/`, `docs/PLAN-sync.md` Sync 3), and a change made to the file
    /// outside pile: merged into the text, recorded and saved. Returns how the file changed, in
    /// order, for the editor to apply as changes from elsewhere; empty when there was nothing
    /// new. Fails, changing nothing, when this device's own text isn't what its history merges
    /// to (`ErrorKind::InvalidData`): your text is kept and nothing is merged.
    pub fn take_in(&mut self, now: &Zoned) -> io::Result<Vec<log::Op>> {
        let mut ops = Vec::new();
        // The file's change, then other writers' edits.
        for _ in 0..=SAVE_TRIES {
            let Some(incoming) = self.incoming(now)? else {
                break;
            };
            ops.extend_from_slice(&incoming.ops);
            self.take(incoming, now)?;
        }
        Ok(ops)
    }

    /// `take_in`'s first half: the merge worked out, nothing recorded or written. `None` when
    /// there's nothing new. The editor applies `Incoming::ops` and then this `Doc` takes
    /// it (`take`), or it's dropped and nothing happened. A change made to the file outside
    /// pile comes first, on its own (`Incoming::outside`); other writers' edits come with the
    /// next. A day page open before its first keystroke (no history here yet) takes what other
    /// devices wrote of it whole (`written_elsewhere`). Fails with `ErrorKind::NotFound` when the
    /// file was moved or deleted outside pile (`gone`).
    pub fn incoming(&mut self, now: &Zoned) -> io::Result<Option<Incoming>> {
        // Worked out from what the page holds.
        self.catch_up(now)?;
        match self.outside_change(now) {
            Ok(Some(incoming)) => return Ok(Some(incoming)),
            Ok(None) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(error),
            // A file that can't be read can't be taken in; saving won't write over it, and says
            // why.
            Err(_) => {}
        }
        let Some(log) = &self.log else {
            return self.written_elsewhere();
        };
        let doc = log.dir().parent().expect("log/<doc-id>/<writer>");
        if !edits::writer_names(doc)?.iter().any(|w| *w != self.writer) {
            return Ok(None);
        }
        let history = edits::history(&self.private, log.doc_id())?;
        let Some(local) = history.latest.get(&self.writer) else {
            // This device's own history left out entirely: what it merges to is unknown.
            let own = format!("{}:", self.writer);
            return match history.problems.iter().find(|p| p.starts_with(&own)) {
                Some(problem) => Err(invalid(problem.clone())),
                None => Ok(None),
            };
        };
        let mine = history.closure(local);
        let (known, new): (Vec<_>, Vec<_>) = history
            .edits
            .iter()
            .cloned()
            .partition(|edit| mine.contains(&edit.id));
        if new.is_empty() {
            return Ok(None);
        }
        let refused = |why: pile_merge::Rejected| invalid(why.to_string());
        let mut merged = pile_merge::Doc::new();
        merged.merge(&known).map_err(refused)?;
        if merged.text() != log.text() {
            return Err(invalid(
                "this device's text isn't what its history merges to".into(),
            ));
        }
        let base = merged.text().to_owned();
        let ops: Vec<log::Op> = merged
            .merge(&new)
            .map_err(refused)?
            .iter()
            .map(edits::log_op)
            .collect();
        let mut heads: Vec<log::LogId> =
            merged.heads().iter().map(|id| history.log_id(id)).collect();
        heads.sort();
        let next = merged.text().to_owned();
        Ok(Some(Incoming {
            base,
            heads,
            ops,
            next,
            problems: history.problems,
            file: None,
        }))
    }

    /// `incoming` for a day page open before its first keystroke, so with no history here, that
    /// other devices wrote (a first sync brought it while the page was open): their merged text,
    /// which `take` starts this device's history from, as a page made from elsewhere starts
    /// (`create_from_elsewhere`). `None` for any other page with no history.
    fn written_elsewhere(&self) -> io::Result<Option<Incoming>> {
        let Some(date) = self.day.filter(|_| self.new_page) else {
            return Ok(None);
        };
        let id = page::day_id(date).to_string();
        if !edits::writer_names(&self.private.join("log").join(&id))?.iter().any(|w| *w != self.writer) {
            return Ok(None);
        }
        let history = edits::history(&self.private, &id)?;
        if history.edits.is_empty() || history.latest.contains_key(&self.writer) {
            return Ok(None);
        }
        let mut merged = pile_merge::Doc::new();
        merged.merge(&history.edits).map_err(|why| invalid(why.to_string()))?;
        let base = self.page.text();
        let next = merged.text().to_owned();
        let Some(op) = log::diff(&base, &next) else {
            return Ok(None);
        };
        let mut heads: Vec<log::LogId> = merged.heads().iter().map(|id| history.log_id(id)).collect();
        heads.sort();
        Ok(Some(Incoming {
            base,
            heads,
            ops: vec![op],
            next,
            problems: history.problems,
            file: None,
        }))
    }

    /// `take_in`'s second half: records what `incoming` worked out and saves
    /// (`save_unless_changed`, whose outcome it returns). Fails, changing nothing, when the text
    /// has changed since it was worked out (`ErrorKind::InvalidData`); a failed save leaves it
    /// recorded and the page unsaved, for the next save to retry.
    ///
    /// A change made to the file outside pile is recorded as edits from outside (`Src::Ext`):
    /// what it adds to the writing here. Writing here it couldn't be merged with stays in the
    /// history before it (`Outside::Kept`).
    pub fn take(&mut self, incoming: Incoming, now: &Zoned) -> io::Result<Saving> {
        let next_page = self.page_of(&incoming.next);
        let Some(log) = &mut self.log else {
            return self.start_from(incoming, next_page, now);
        };
        if log.text() != incoming.base {
            return Err(invalid(
                "the page changed since the merge was worked out".into(),
            ));
        }
        match incoming.file {
            None => {
                log.merged(incoming.heads, incoming.ops, &incoming.next, now)?;
                self.page = next_page;
            }
            Some(file) => {
                // From here the page holds the change and the file is known as it is, whatever
                // fails: the editor has applied the change already, and a record that fails is
                // caught up before anything is saved (`pending`). Else the next save would take
                // the same change in again, from a base without it, and write it twice.
                let mut left_in_temp = None;
                let (hash, known) = match file.holds {
                    // Another app's displaced write: the file holds pile's own text, which the
                    // merge is written over.
                    Some(holds) => {
                        let hash = state_hash(&holds);
                        // Left in a save's temp file, it goes once the history holds it: else
                        // the next open would keep it again (`sort_temps`).
                        left_in_temp = self
                            .displaced
                            .take()
                            .filter(|at| at.to_string_lossy().ends_with(".pile-tmp"));
                        self.writing.take_if(|(h, _)| *h == hash);
                        (hash, Some(holds))
                    }
                    None => (state_hash(&file.text), None),
                };
                let holds_page = known.is_none() && file.text == incoming.next;
                self.disk = Some(OnDisk {
                    hash,
                    text: Some(known.unwrap_or(file.text)),
                });
                self.page = next_page;
                self.unsaved = true;
                self.pending = Some((Src::Ext, now.clone()));
                let recorded = log.record(&incoming.next, Src::Ext, now, now)?;
                self.pending = None;
                if recorded {
                    log.snap(SnapWhy::Ext, now)?;
                }
                if let Some(tmp) = left_in_temp {
                    log.sync()?;
                    save::remove_temp(&tmp, &self.path);
                }
                if holds_page {
                    // The file holds the page already: nothing to write.
                    if let Some(disk) = &mut self.disk {
                        disk.text = None;
                    }
                    log.saved(&self.path, file.stat, By::Ext, now)?;
                    log.sync()?;
                    if let (Some(id), Some(disk)) = (&self.path_id, &self.disk) {
                        index::note(&self.private, id, &self.path, &disk.hash);
                    }
                    self.unsaved = false;
                    return Ok(Saving::Nothing);
                }
            }
        }
        self.unsaved = true;
        self.save_unless_changed(now)
    }

    /// `take` of what `written_elsewhere` worked out: this device's history of the day page starts
    /// from the other devices' version, and the page is written.
    fn start_from(&mut self, incoming: Incoming, next_page: Page, now: &Zoned) -> io::Result<Saving> {
        let Some(date) = self.day.filter(|_| self.new_page && incoming.file.is_none()) else {
            return Err(invalid("this page has no history to merge into".into()));
        };
        if self.page.text() != incoming.base {
            return Err(invalid(
                "the page changed since the merge was worked out".into(),
            ));
        }
        let id = page::day_id(date).to_string();
        let log = DocLog::start(
            &self.private,
            &self.writer,
            &id,
            &self.path,
            &incoming.next,
            Some(incoming.heads),
            now,
        )?;
        // History of this writer's own appeared meanwhile: that's what the page continues.
        if log.text() != incoming.next {
            return Err(invalid(
                "the page changed since the merge was worked out".into(),
            ));
        }
        self.log = Some(log);
        self.page = next_page;
        self.unsaved = true;
        self.save_unless_changed(now)
    }

    /// Forces the log, caught up with the page, to stable storage.
    pub fn sync(&mut self, now: &Zoned) -> io::Result<()> {
        self.catch_up(now)?;
        self.log.as_ref().map_or(Ok(()), DocLog::sync)
    }

    /// Saves, records the close, and syncs. The file is free to open again afterwards.
    pub fn close(mut self, now: &Zoned) -> io::Result<()> {
        self.save(now)?;
        if let Some(log) = &mut self.log {
            log.closed(now)?;
            log.sync()?;
        }
        Ok(())
    }
}

/// A page this device hasn't got, made from what other devices wrote of it (`log/<doc-id>/`
/// holds their histories): written at `path` with their merged text, and this device's history
/// of it starts from their version, so its own edits merge with theirs. `false`, leaving
/// everything as it was, when a file is already at `path`, or this device has history of the
/// page already (its file was deleted here; deletes aren't synced yet, so it isn't brought back).
pub fn create_from_elsewhere(
    path: &Path,
    pile: &PileDir,
    doc_id: &str,
    now: &Zoned,
) -> io::Result<bool> {
    if disk::symlink_metadata(path).is_ok() {
        return Ok(false);
    }
    let _claim = Claim::take(path)?;
    let private = pile.private();
    let history = edits::history(&private, doc_id)?;
    if history.latest.contains_key(pile.writer()) || history.edits.is_empty() {
        return Ok(false);
    }
    let mut merged = pile_merge::Doc::new();
    merged
        .merge(&history.edits)
        .map_err(|why| invalid(why.to_string()))?;
    let mut v: Vec<log::LogId> = merged.heads().iter().map(|id| history.log_id(id)).collect();
    v.sort();
    let text = merged.text().to_owned();
    let mut log = DocLog::start(&private, pile.writer(), doc_id, path, &text, Some(v), now)?;
    // Write-ahead, as `save_unless_changed` (proved: `save::order::write_new`).
    let written = save::write_new_logged(path, text.as_bytes(), || log.sync());
    let Some(saved) = written.map_err(save::Failed::into_error)? else {
        return Ok(false);
    };
    log.saved(path, saved, By::Pile, now)?;
    if doc_id.starts_with("path-") {
        index::note(&private, doc_id, path, &state_hash(&text));
    }
    Ok(true)
}

/// Moves the page at `from` to `to` (never over a file there) and records the move in this
/// device's history of it, so where it is travels with it. `false` if `to` is taken or `from` is
/// gone.
pub fn move_page(from: &Path, to: &Path, pile: &PileDir, now: &Zoned) -> io::Result<bool> {
    let _from = Claim::take(from)?;
    let _to = Claim::take(to)?;
    if disk::symlink_metadata(to).is_ok() {
        return Ok(false);
    }
    let text = match disk::read_to_string(from) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let private = pile.private();
    let id = doc_id(&Page::parse(&text), from, pile);
    if let Some(dir) = to.parent() {
        disk::create_dir_all(dir)?;
    }
    if !save::rename_new(from, to)? {
        return Ok(false);
    }
    let (mut log, _) = DocLog::open(&private, pile.writer(), &id, to, now)?;
    log.moved(from, to, now)?;
    log.sync()?;
    Ok(true)
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The file was moved or deleted outside pile while it was open. It isn't made again where it
/// was, which would bring back what was deleted or leave a second copy beside what was moved.
fn gone() -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        "the file was moved or deleted outside pile, so pile isn't saving to it; what you write \
         here is kept in the page's history",
    )
}

/// Sorts out the temp files saves of `path` left beside it (`save::temps`) before the page is
/// opened: one holding pile's own text goes, anything else is kept (`save::keep_temp`). pile's
/// own: empty, a state the history of `doc_id` holds (by hash: an edit's, a merge's, a save's),
/// or the start of its latest (a write cut short). Anything else is what another app wrote to
/// the file, which a save swapped out, couldn't put back, and couldn't keep under its own name
/// (`save::swap_in`); a crash before the page took it in leaves it only here. Returns where the
/// first kept one is. One that can't be read or kept stays as it is, for the next open.
fn sort_temps(path: &Path, private: &Path, writer: &str, doc_id: &str) -> Option<PathBuf> {
    let temps = save::temps(path);
    if temps.is_empty() {
        return None;
    }
    let records = log::history(private, writer, doc_id).unwrap_or_default();
    let latest = records
        .len()
        .checked_sub(1)
        .and_then(|at| log::state_at(private, writer, doc_id, Target::Record(at)).ok())
        .flatten()
        .map(|(_, text)| text);
    let held = |hash: &str| {
        records.iter().any(|record| {
            matches!(record,
                Record::Edit { h, .. } | Record::Merge { h, .. } | Record::Save { h, .. }
                    if h == hash)
        })
    };
    let mut kept = None;
    for tmp in temps {
        let Ok(bytes) = disk::read(&tmp) else {
            continue;
        };
        let own = std::str::from_utf8(&bytes).is_ok_and(|text| {
            text.is_empty()
                || held(&state_hash(text))
                || latest.as_deref().is_some_and(|latest| latest.starts_with(text))
        });
        if own {
            save::remove_temp(&tmp, path);
        } else if let Ok(at) = save::keep_temp(&tmp, path) {
            kept.get_or_insert(at);
        }
    }
    kept
}

/// The text of the file at `path`, and its size and time taken just before reading it (for the
/// history's record of it). `None` when there's no file.
fn read_file(path: &Path) -> io::Result<Option<(String, Saved)>> {
    let read = save::stat(path).and_then(|stat| Ok((disk::read(path)?, stat)));
    let (bytes, stat) = match read {
        Ok(read) => read,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8"))?;
    Ok(Some((text, stat)))
}

/// Whether `there` (`None`: no file) may be written over (`save::replace`): it holds what pile
/// last wrote or read there (`known`, by hash; `None`: no file), or already holds the text being
/// written (`own`). Always by what it holds: size and time can stay the same through a rewrite.
fn holds(known: Option<&str>, own: &str, there: Option<&Path>) -> io::Result<bool> {
    let Some(there) = there else {
        return Ok(known.is_none());
    };
    let bytes = disk::read(there)?;
    Ok(std::str::from_utf8(&bytes).is_ok_and(|text| {
        let hash = state_hash(text);
        known == Some(hash.as_str()) || hash == own
    }))
}

/// Whether pile manages this page's frontmatter: a ULID `id` and a `created`, as pile writes them.
/// (Dendron's notes have `id` and `created` too, with other formats; those are left alone.)
fn is_pile_page(page: &Page) -> bool {
    page.id().is_some_and(|id| id.parse::<Ulid>().is_ok()) && page.field("created").is_some()
}

/// Where the body starts in a file's `text`, as `Doc` splits it: after a pile page's frontmatter,
/// else at 0. Reads only the frontmatter. An editor holding the whole file (D26) converts what pile
/// keeps as body offsets (carets, thread places) with `file_offset` and `body_offset`.
pub fn body_start(text: &str) -> usize {
    page::front_len(text)
        .filter(|&len| is_pile_page(&Page::parse(&text[..len])))
        .unwrap_or(0)
}

/// An offset on the body that starts at `start` (`body_start`) as an offset in the whole file.
pub fn file_offset(start: usize, body: usize) -> usize {
    start + body
}

/// An offset in the whole file as an offset on the body that starts at `start` (`body_start`);
/// one inside the frontmatter is the body's start.
pub fn body_offset(start: usize, file: usize) -> usize {
    file.saturating_sub(start)
}

/// The id a page carries in its frontmatter, if it's usable as a folder name.
fn own_id(page: &Page) -> Option<&str> {
    page.id().filter(|id| {
        id.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
}

/// The id of a file known by its path: inside the pile, its path relative to the pile folder, so
/// moving the whole pile (or reaching it through a symlink) keeps every history; elsewhere, its
/// absolute path.
fn path_id(path: &Path, private: &Path) -> String {
    let inside = private
        .parent()
        .and_then(|root| path.strip_prefix(root).ok());
    let key = match inside {
        Some(rel) => [b"pile:".as_slice(), rel.as_os_str().as_encoded_bytes()].concat(),
        None => path.as_os_str().as_encoded_bytes().to_vec(),
    };
    let hash = blake3::hash(&key).to_hex();
    format!("path-{}", &hash[..16])
}

/// The page's own id, or a stable id derived from its path for files pile didn't create
/// (`path_id`). A file that moved while pile wasn't looking has its history moved to its new
/// path's id when opened.
pub fn doc_id(page: &Page, path: &Path, pile: &PileDir) -> String {
    resolve_id(page, path, &pile.private(), pile.writer())
}

/// The id a page inside the pile at `private`'s parent goes by before copies are told apart
/// (`doc_id`): its own id, or one from its path relative to the pile. It reads nothing but the
/// page, so a copy of the whole pile elsewhere gives every page the same id it has here (`pile
/// check`).
pub fn id_in_pile(page: &Page, path: &Path, private: &Path) -> String {
    own_id(page).map_or_else(|| path_id(path, private), str::to_owned)
}

/// `doc_id`, for the pile's private folder and the writer this device writes as.
///
/// A copy of a page (Finder's Duplicate) carries the page's own id, so both would write one
/// history and whichever opened last would take the other's text. A page is a copy when this
/// writer last saw its id at another path that is still there, is another file, and still
/// carries the id: the copy is then known by its path and starts its own history. When the
/// other path is gone, this is the page itself, moved, and it keeps its id.
fn resolve_id(page: &Page, path: &Path, private: &Path, writer: &str) -> String {
    let Some(id) = own_id(page) else {
        return path_id(path, private);
    };
    if is_copy(id, path, private, writer) {
        path_id(path, private)
    } else {
        id.to_owned()
    }
}

/// Whether the page carrying `id` at `path` is a copy of one this writer last saw elsewhere
/// (`resolve_id`). Anything unreadable counts as not a copy: the page keeps its id, as before.
fn is_copy(id: &str, path: &Path, private: &Path, writer: &str) -> bool {
    let Ok(Some(seen)) = log::last_seen(private, writer, id) else {
        return false;
    };
    if seen.path == path {
        return false;
    }
    let (Ok(here), Ok(there)) = (disk::metadata(path), disk::metadata(&seen.path)) else {
        return false;
    };
    if (here.dev, here.ino) == (there.dev, there.ino) {
        return false;
    }
    disk::read_to_string(&seen.path)
        .is_ok_and(|text| own_id(&Page::parse(&text)) == Some(id))
}

#[cfg(test)]
mod tests {
    const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
    use super::*;
    use crate::log::{Record, Target, has_history, history, state_at};

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn setup() -> (tempfile::TempDir, PileDir, Date) {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), W);
        pile.ensure().unwrap();
        (dir, pile, "2026-10-08".parse().unwrap())
    }

    #[test]
    fn opening_a_new_day_writes_nothing() {
        let (_dir, pile, day) = setup();
        let (doc, opened) =
            Doc::open_day(&pile, day, &at("2026-10-08T09:00[Asia/Kolkata]")).unwrap();
        assert_eq!(opened, Opened::Normal);
        assert_eq!(doc.body(), "");
        assert!(!pile.day_page(day).exists());
        assert!(!pile.private().join("log").exists());
    }

    #[test]
    fn a_note_with_a_name_near_the_limit_saves() {
        let (_dir, pile, _) = setup();
        let name = format!("{}.md", "é".repeat(124));
        assert_eq!(name.len(), 251);
        let path = pile.root().join(&name);
        std::fs::write(&path, "Clipped.\n").unwrap();
        let now = at("2026-10-08T09:14:03[Asia/Kolkata]");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        let end = doc.text().len();
        doc.apply(vec![(end, end, "Typed.\n".to_owned()).into()], Src::Key, &now, &now)
            .unwrap();
        doc.save(&now).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().ends_with("Clipped.\nTyped.\n"));
        let left: Vec<_> = std::fs::read_dir(pile.root())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("pile-tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn first_keystroke_creates_the_page_with_frontmatter() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:14:03[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        doc.update("M", Src::Key, &now, &now).unwrap();
        let on_disk = std::fs::read_to_string(pile.day_page(day)).unwrap();
        let id = page::day_id(day);
        assert_eq!(
            on_disk,
            format!("---\nid: {id}\ncreated: 2026-10-08\n---\n\nM"),
            "only id and created, both from the date; when it changed is in the log"
        );
        assert_eq!(
            id.timestamp_ms(),
            1_791_417_600_000,
            "a ULID of the date's midnight, UTC"
        );

        // Another device starting the same day, at another hour, starts it with the same bytes.
        let other = tempfile::tempdir().unwrap();
        let phone = PileDir::new(other.path(), "01JA0000000000000000000001");
        phone.ensure().unwrap();
        let later = at("2026-10-08T22:40:00[America/New_York]");
        let (mut doc, _) = Doc::open_day(&phone, day, &later).unwrap();
        doc.update("M", Src::Key, &later, &later).unwrap();
        assert_eq!(
            std::fs::read_to_string(phone.day_page(day)).unwrap(),
            on_disk
        );
    }

    #[test]
    fn a_new_page_is_made_once_and_never_over_a_file() {
        let (_dir, pile, _) = setup();
        let t = at("2026-10-14T09:00[Asia/Kolkata]");
        let path = pile.root().join("days/2026-10-14.work.md");
        let made_id = Doc::create_page(&path, &pile, "", &t).unwrap();
        let made = std::fs::read_to_string(&path).unwrap();
        assert!(
            made.starts_with("---\nid: ") && made.ends_with("---\n\n"),
            "{made:?}"
        );
        // It opens as a pile page, empty, and its history begins with its making.
        let (doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        assert_eq!(doc.body(), "");
        let id = doc_id(&Page::parse(&made), &path, &pile);
        assert_eq!(made_id.as_ref(), Some(&id));
        let records = history(&pile.private(), W, &id).unwrap();
        assert!(
            records
                .iter()
                .any(|r| matches!(r, Record::Edit { src: Src::Meta, .. }))
        );

        // Asked again, or over a file someone else wrote: nothing changes.
        assert_eq!(Doc::create_page(&path, &pile, "", &t).unwrap(), None);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), made);
        let theirs = pile.root().join("notes/Mine.md");
        std::fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        std::fs::write(&theirs, "my words").unwrap();
        assert_eq!(Doc::create_page(&theirs, &pile, "", &t).unwrap(), None);
        assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "my words");
        // No temporary files left behind.
        let left: Vec<_> = std::fs::read_dir(pile.root().join("notes"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left, ["Mine.md"]);
    }

    #[test]
    fn saving_never_rewrites_frontmatter() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let t2 = at("2026-10-08T10:00[Asia/Kolkata]");
        let t3 = at("2026-10-08T11:00[Asia/Kolkata]");

        // A new day page, edited and saved twice.
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("one", Src::Key, &t1, &t1).unwrap();
        let front = |text: &str| text[..text.len() - Page::parse(text).body().len()].to_owned();
        let created = front(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        doc.update("one two", Src::Key, &t2, &t2).unwrap();
        assert!(doc.save(&t2).unwrap());
        doc.update("one two three", Src::Key, &t3, &t3).unwrap();
        assert!(doc.save(&t3).unwrap());
        assert!(!doc.save(&t3).unwrap(), "nothing new to save");
        assert_eq!(
            std::fs::read_to_string(pile.day_page(day)).unwrap(),
            format!("{created}one two three")
        );
        doc.close(&t3).unwrap();

        // A page an earlier pile wrote with an `updated` line keeps it byte for byte.
        let old = "---\nid: 01J9ZK3Q6V8M2T4N7R1B5C0D9E\ncreated: 2026-10-07T09:00:00+05:30\nupdated: 2026-10-07T09:00:00+05:30\n---\n\n";
        let yesterday = pile.day_page("2026-10-07".parse().unwrap());
        std::fs::write(&yesterday, format!("{old}one\n")).unwrap();
        let (mut doc, _) = Doc::open(yesterday.clone(), &pile, &t1).unwrap();
        assert_eq!(doc.body(), "one\n");
        doc.update("one\ntwo\n", Src::Key, &t2, &t2).unwrap();
        assert!(doc.save(&t2).unwrap());
        doc.update("one\ntwo\nthree\n", Src::Key, &t3, &t3).unwrap();
        assert!(doc.save(&t3).unwrap());
        assert_eq!(
            std::fs::read_to_string(&yesterday).unwrap(),
            format!("{old}one\ntwo\nthree\n")
        );
        let sources: Vec<Src> = history(&pile.private(), W, "01J9ZK3Q6V8M2T4N7R1B5C0D9E")
            .unwrap()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { src, .. } => Some(src),
                _ => None,
            })
            .collect();
        assert_eq!(sources, [Src::Key, Src::Key], "no meta edits on save");
    }

    #[test]
    fn reopening_without_typing_leaves_the_file_byte_identical() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("words", Src::Key, &t1, &t1).unwrap();
        doc.close(&t1).unwrap();
        let before = std::fs::read(pile.day_page(day)).unwrap();
        let later = at("2026-10-08T15:00[Asia/Kolkata]");
        let (doc, opened) = Doc::open_day(&pile, day, &later).unwrap();
        assert_eq!(opened, Opened::Normal);
        doc.close(&later).unwrap();
        assert_eq!(std::fs::read(pile.day_page(day)).unwrap(), before);
    }

    #[test]
    fn typing_logged_but_not_saved_is_recovered_on_reopen() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("saved", Src::Key, &t1, &t1).unwrap();
        doc.update("saved, then typed", Src::Key, &t1, &t1).unwrap();
        drop(doc); // killed before the debounced save

        let (doc, opened) =
            Doc::open_day(&pile, day, &at("2026-10-08T09:05[Asia/Kolkata]")).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(doc.body(), "saved, then typed");
        let on_disk = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        assert_eq!(on_disk.body(), "saved, then typed");
    }

    #[test]
    fn typing_after_midnight_logged_but_not_saved_is_recovered_on_reopen() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T23:50[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("saved", Src::Key, &t1, &t1).unwrap();
        doc.close(&t1).unwrap();
        // Opened again after midnight: the history goes on in a new day's segment.
        let t2 = at("2026-10-09T00:09[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t2).unwrap();
        doc.update("saved, then typed", Src::Key, &t2, &t2).unwrap();
        drop(doc); // killed before the debounced save

        let (doc, opened) =
            Doc::open_day(&pile, day, &at("2026-10-09T00:19[Asia/Kolkata]")).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(doc.body(), "saved, then typed");
        let on_disk = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        assert_eq!(on_disk.body(), "saved, then typed");
    }

    #[test]
    fn history_holds_every_state_including_meta() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("a", Src::Key, &t1, &t1).unwrap();
        doc.update("ab", Src::Key, &t1, &t1).unwrap();
        doc.close(&t1).unwrap();
        let id = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap())
            .id()
            .unwrap()
            .to_owned();
        // The history starts from the frontmatter, which the date decides.
        let with_front = state_at(&pile.private(), W, &id, Target::Seq(0))
            .unwrap()
            .unwrap()
            .1;
        assert!(with_front.starts_with("---\nid: ") && Page::parse(&with_front).body().is_empty());
        let a = state_at(&pile.private(), W, &id, Target::Seq(1))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(Page::parse(&a).body(), "a");
    }

    #[test]
    fn files_pile_did_not_create_are_edited_whole_and_never_stamped() {
        let (dir, pile, _) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        // Dendron's frontmatter has an id and created too, in its own formats.
        let skill = "---\nid: k3x9wq2bz7c1v0n8m4l5j6h\ncreated: 1696000000000\nupdated: 1696000000000\n---\n# Weekly\n";
        let path = dir.path().join("agent/skills/SKILL.md");
        std::fs::write(&path, skill).unwrap();
        let (mut doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        assert_eq!(doc.body(), skill, "frontmatter is part of what you edit");
        let edited = skill.replace("# Weekly", "# Weekly review");
        doc.update(&edited, Src::Key, &now, &now).unwrap();
        doc.save(&at("2026-10-08T10:00[Asia/Kolkata]")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            edited,
            "nothing stamped or added"
        );

        // A missing file is created plain on the first keystroke, and reopens the same way.
        let new = dir.path().join("notes/idea.md");
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        let (mut doc, _) = Doc::open(new.clone(), &pile, &now).unwrap();
        doc.update("an idea\n", Src::Key, &now, &now).unwrap();
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "an idea\n");
        doc.close(&now).unwrap();
        let (doc, opened) = Doc::open(new, &pile, &now).unwrap();
        assert_eq!((doc.body(), opened), ("an idea\n", Opened::Normal));
    }

    #[test]
    fn a_file_has_one_writer_at_a_time() {
        let (dir, pile, day) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        std::fs::write(&path, "words\n").unwrap();
        let busy = |result: io::Result<(Doc, Opened)>| matches!(result, Err(e) if e.kind() == io::ErrorKind::ResourceBusy);

        let (doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        assert!(busy(Doc::open(path.clone(), &pile, &now)));
        // However the path is spelled.
        let other = dir.path().join(".").join("note.md");
        assert!(busy(Doc::open(other, &pile, &now)));
        // Closing lets it go.
        doc.close(&now).unwrap();
        let (doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        assert_eq!(doc.body(), "words\n");
        drop(doc);
        Doc::open(path, &pile, &now).unwrap();

        // A day page not yet on disk is held as well: as a day, as a file, and from being made.
        let (_today, _) = Doc::open_day(&pile, day, &now).unwrap();
        assert!(busy(Doc::open_day(&pile, day, &now)));
        assert!(busy(Doc::open(pile.day_page(day), &pile, &now)));
        assert!(matches!(
            Doc::create_page(&pile.day_page(day), &pile, "", &now),
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy
        ));
    }

    #[test]
    fn a_day_page_opened_as_a_file_is_still_a_pile_page() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        doc.update("morning\n", Src::Key, &now, &now).unwrap();
        doc.close(&now).unwrap();
        let before = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        let (mut doc, _) = Doc::open(pile.day_page(day), &pile, &now).unwrap();
        assert_eq!(doc.body(), "morning\n");
        doc.update("morning\nnoon\n", Src::Key, &now, &now).unwrap();
        doc.save(&at("2026-10-08T12:00[Asia/Kolkata]")).unwrap();
        let page = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        assert_eq!(page.body(), "morning\nnoon\n");
        assert_eq!(
            page.text().strip_suffix(page.body()),
            before.text().strip_suffix(before.body()),
            "the frontmatter is as it was"
        );
    }

    fn write(path: &Path, text: &str) {
        use std::io::Write as _;
        disk::create_dir_all(path.parent().unwrap()).unwrap();
        disk::open(path, &disk::Open::write().create().truncate())
            .and_then(|mut file| file.write_all(text.as_bytes()))
            .unwrap();
    }

    /// A pile on a simulated disk (`disk::sim`), its folders on the disk.
    fn on_sim() -> (disk::sim::Sim, PileDir) {
        let sim = disk::sim::Sim::new();
        let pile = PileDir::new(sim.root().join("pile"), W);
        pile.ensure().unwrap();
        sim.settle();
        (sim, pile)
    }

    /// A plain file: written, opened, edited once at `t`, closed.
    fn edited(pile: &PileDir, path: &Path, t: &Zoned) {
        write(path, "first\n");
        let (mut doc, _) = Doc::open(path.to_owned(), pile, t).unwrap();
        doc.update("first\nsecond\n", Src::Key, t, t).unwrap();
        doc.close(t).unwrap();
    }

    fn plain_id(pile: &PileDir, path: &Path) -> String {
        doc_id(&Page::whole(""), path, pile)
    }

    fn edits(pile: &PileDir, path: &Path) -> usize {
        history(&pile.private(), W, &plain_id(pile, path))
            .unwrap()
            .iter()
            .filter(|r| matches!(r, Record::Edit { .. }))
            .count()
    }

    #[test]
    fn history_follows_a_file_moved_while_pile_was_closed() {
        let (dir, pile, _) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let t2 = at("2026-10-09T10:00[Asia/Kolkata]");
        let old = dir.path().join("notes/plan.md");
        edited(&pile, &old, &t1);

        let new = dir.path().join("archive/plan 2026.md");
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(&old, &new).unwrap();
        let (mut doc, opened) = Doc::open(new.clone(), &pile, &t2).unwrap();
        assert_eq!((doc.body(), opened), ("first\nsecond\n", Opened::Normal));
        let ages = doc.ages_job().run();
        assert_eq!(ages.latest(0..5), None, "as pile first found it");
        assert_eq!(ages.latest(6..12).map(|c| c.at), Some(t1.timestamp()));
        doc.update("first\nsecond\nthird\n", Src::Key, &t2, &t2)
            .unwrap();
        doc.close(&t2).unwrap();

        // One history, now under the new path's id, recording the move.
        assert!(!has_history(&pile.private(), &plain_id(&pile, &old)));
        assert_eq!(edits(&pile, &new), 2);
        let moves = |records: &[Record]| -> Vec<(String, String)> {
            records
                .iter()
                .filter_map(|r| match r {
                    Record::Move { from, to, .. } => Some((from.clone(), to.clone())),
                    _ => None,
                })
                .collect()
        };
        let lossy = |p: &Path| p.to_string_lossy().into_owned();
        let records = history(&pile.private(), W, &plain_id(&pile, &new)).unwrap();
        assert_eq!(moves(&records), [(lossy(&old), lossy(&new))]);

        // The new path finds it directly from now on, and it can move again.
        let (doc, opened) = Doc::open(new.clone(), &pile, &t2).unwrap();
        assert_eq!(
            (doc.body(), opened),
            ("first\nsecond\nthird\n", Opened::Normal)
        );
        drop(doc);
        assert_eq!(
            moves(&history(&pile.private(), W, &plain_id(&pile, &new)).unwrap()).len(),
            1
        );
        let again = dir.path().join("plan.md");
        std::fs::rename(&new, &again).unwrap();
        let (doc, _) = Doc::open(again.clone(), &pile, &t2).unwrap();
        assert_eq!(doc.body(), "first\nsecond\nthird\n");
        assert_eq!(edits(&pile, &again), 2);
    }

    #[test]
    fn a_case_only_rename_keeps_history() {
        let (dir, pile, _) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let old = dir.path().join("plan.md");
        edited(&pile, &old, &t1);
        let new = dir.path().join("Plan.md");
        std::fs::rename(&old, &new).unwrap();
        let (doc, _) = Doc::open(new.clone(), &pile, &t1).unwrap();
        assert_eq!(doc.body(), "first\nsecond\n");
        assert_eq!(edits(&pile, &new), 1);
    }

    #[test]
    fn a_copy_or_an_ambiguous_move_starts_fresh() {
        let (dir, pile, _) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let original = dir.path().join("plan.md");
        edited(&pile, &original, &t1);
        let copy = dir.path().join("plan copy.md");
        std::fs::copy(&original, &copy).unwrap();
        let (doc, opened) = Doc::open(copy.clone(), &pile, &t1).unwrap();
        assert_eq!((doc.body(), opened), ("first\nsecond\n", Opened::Normal));
        assert_eq!(edits(&pile, &copy), 0, "the copy starts fresh");
        let (doc, _) = Doc::open(original.clone(), &pile, &t1).unwrap();
        assert_eq!(doc.body(), "first\nsecond\n");
        assert_eq!(edits(&pile, &original), 1, "the original keeps its history");

        // Two files that were left holding the same text, both moved: which is which is unknown.
        let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
        edited(&pile, &a, &t1);
        edited(&pile, &b, &t1);
        let (a2, b2) = (dir.path().join("x/a.md"), dir.path().join("x/b.md"));
        std::fs::create_dir_all(a2.parent().unwrap()).unwrap();
        std::fs::rename(&a, &a2).unwrap();
        std::fs::rename(&b, &b2).unwrap();
        let (doc, _) = Doc::open(a2.clone(), &pile, &t1).unwrap();
        assert_eq!(doc.body(), "first\nsecond\n");
        assert_eq!(edits(&pile, &a2), 0);
        assert_eq!(edits(&pile, &a), 1, "nothing lost");
    }

    #[test]
    fn without_a_usable_index_a_moved_file_opens_fresh() {
        for damage in [None, Some("{\"path-0\": [not json")] {
            let (dir, pile, _) = setup();
            let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
            let old = dir.path().join("plan.md");
            edited(&pile, &old, &t1);
            let index = pile.private().join("docs.json");
            match damage {
                None => std::fs::remove_file(&index).unwrap(),
                Some(bytes) => std::fs::write(&index, bytes).unwrap(),
            }
            let new = dir.path().join("moved.md");
            std::fs::rename(&old, &new).unwrap();
            let (mut doc, opened) = Doc::open(new.clone(), &pile, &t1).unwrap();
            assert_eq!((doc.body(), opened), ("first\nsecond\n", Opened::Normal));
            assert_eq!(edits(&pile, &new), 0, "fresh history");
            assert_eq!(edits(&pile, &old), 1, "the old history is still there");

            // Saving rewrites the index, so the next move is followed again.
            doc.update("first\nsecond\nthird\n", Src::Key, &t1, &t1)
                .unwrap();
            doc.close(&t1).unwrap();
            let again = dir.path().join("again.md");
            std::fs::rename(&new, &again).unwrap();
            let (doc, _) = Doc::open(again.clone(), &pile, &t1).unwrap();
            assert_eq!(doc.body(), "first\nsecond\nthird\n");
            assert_eq!(edits(&pile, &again), 1);
        }
    }

    /// Every bit of text any edit in `id`'s history (this writer's) inserted.
    fn typed(pile: &PileDir, id: &str) -> String {
        history(&pile.private(), W, id)
            .unwrap()
            .iter()
            .filter_map(|r| match r {
                Record::Edit { ops, .. } => Some(ops.iter().map(|op| op.text.clone())),
                _ => None,
            })
            .flatten()
            .collect()
    }

    #[test]
    fn a_copied_page_keeps_its_own_history() {
        let (dir, pile, _) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let a = dir.path().join("a.md");
        let b = dir.path().join("a copy.md");
        let id = Doc::create_page(&a, &pile, "original\n", &now)
            .unwrap()
            .unwrap();
        std::fs::copy(&a, &b).unwrap(); // Finder's Duplicate: the same `id`
        let (mut copy, _) = Doc::open(b.clone(), &pile, &now).unwrap();
        copy.update("the copy\n", Src::Key, &now, &now).unwrap();
        drop(copy); // a crash before the copy's typing is saved
        forget_open_files(dir.path());

        let (original, opened) = Doc::open(a.clone(), &pile, &now).unwrap();
        assert_eq!((original.body(), opened), ("original\n", Opened::Normal));
        assert!(std::fs::read_to_string(&a).unwrap().ends_with("\noriginal\n"));
        assert!(!typed(&pile, &id).contains("the copy"), "not in the original's history");
        original.close(&now).unwrap();

        let (copy, opened) = Doc::open(b.clone(), &pile, &now).unwrap();
        assert_eq!((copy.body(), opened), ("the copy\n", Opened::Recovered));
        copy.close(&now).unwrap();
        let (copy, opened) = Doc::open(b.clone(), &pile, &now).unwrap();
        assert_eq!((copy.body(), opened), ("the copy\n", Opened::Normal));
    }

    #[test]
    fn reopening_a_page_after_editing_its_copy_finds_nothing_changed() {
        let (dir, pile, _) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let a = dir.path().join("a.md");
        let b = dir.path().join("b.md");
        Doc::create_page(&a, &pile, "original\n", &now).unwrap();
        std::fs::copy(&a, &b).unwrap();
        let (mut copy, _) = Doc::open(b.clone(), &pile, &now).unwrap();
        copy.update("the copy\n", Src::Key, &now, &now).unwrap();
        copy.close(&now).unwrap();

        let (log, recovery) = DocLog::open(
            &pile.private(),
            W,
            &doc_id(&Page::parse(&std::fs::read_to_string(&a).unwrap()), &a, &pile),
            &a,
            &now,
        )
        .unwrap();
        assert_eq!(recovery, Recovery::Clean);
        drop(log);
        let (original, opened) = Doc::open(a.clone(), &pile, &now).unwrap();
        assert_eq!((original.body(), opened), ("original\n", Opened::Normal));
    }

    #[test]
    fn a_moved_page_keeps_its_history() {
        let (dir, pile, _) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let a = dir.path().join("a.md");
        let id = Doc::create_page(&a, &pile, "original\n", &now)
            .unwrap()
            .unwrap();
        let (mut doc, _) = Doc::open(a.clone(), &pile, &now).unwrap();
        doc.update("original, edited\n", Src::Key, &now, &now)
            .unwrap();
        doc.close(&now).unwrap();
        let moved = dir.path().join("moved.md");
        std::fs::rename(&a, &moved).unwrap();

        let text = std::fs::read_to_string(&moved).unwrap();
        assert_eq!(doc_id(&Page::parse(&text), &moved, &pile), id);
        let (doc, opened) = Doc::open(moved.clone(), &pile, &now).unwrap();
        assert_eq!((doc.body(), opened), ("original, edited\n", Opened::Normal));
        assert!(typed(&pile, &id).contains("edited"));
    }

    #[test]
    fn a_damaged_line_keeps_the_history_before_it_and_merging_goes_on() {
        let (dir, pile, _) = setup();
        let path = dir.path().join("plain.md");
        std::fs::write(&path, "start\n").unwrap();
        let day1 = at("2026-10-17T09:00[Asia/Kolkata]");
        let day2 = at("2026-10-18T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &day1).unwrap();
        doc.update("start\nday one\n", Src::Key, &day1, &day1)
            .unwrap();
        doc.close(&day1).unwrap();
        let (mut doc, _) = Doc::open(path.clone(), &pile, &day2).unwrap();
        let mut body = "start\nday one\n".to_owned();
        for n in 1..=5 {
            body.push_str(&format!("{n}\n"));
            doc.update(&body, Src::Key, &day2, &day2).unwrap();
        }
        doc.close(&day2).unwrap();

        let id = doc_id(&Page::whole(""), &path, &pile);
        let segment = pile
            .private()
            .join(format!("log/{id}/{W}/2026-10-18.log"));
        let mut bytes = std::fs::read(&segment).unwrap();
        let lines: Vec<usize> = (0..bytes.len()).filter(|&i| bytes[i] == b'\n').collect();
        // The day's lines: a snap, the open, five updates, the save and the close. Damage the
        // third update's.
        let third = 4;
        bytes[lines[third - 1] + 20] ^= 0x01;
        std::fs::write(&segment, &bytes).unwrap();
        forget_open_files(dir.path());

        let later = at("2026-10-18T10:00[Asia/Kolkata]");
        let (doc, opened) = Doc::open(path.clone(), &pile, &later).unwrap();
        // The save went with the damaged lines, so the file reads as changed outside pile while
        // typing was unsaved: the file is kept and that typing stays in the history.
        assert_eq!(doc.body(), body);
        assert!(matches!(opened, Opened::Conflict { .. }), "{opened:?}");
        let kept = std::fs::read(&segment).unwrap();
        assert_eq!(
            kept[..lines[third - 1] + 1],
            bytes[..lines[third - 1] + 1],
            "the verified lines stay byte for byte"
        );
        let history = edits::history(&pile.private(), &id).unwrap();
        assert!(history.problems.is_empty(), "{:?}", history.problems);
        let mut merged = pile_merge::Doc::new();
        merged.merge(&history.edits).unwrap();
        assert_eq!(merged.text(), body, "every verified edit, then the file as found");
    }

    // ---- the op path (`apply`) ----

    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % n.max(1) as u64) as usize
        }
    }

    /// A batch as the editor sends one: a few transactions' change sets composed, each a few
    /// edits at character boundaries, multi-byte text and line breaks included.
    fn batch(rng: &mut Rng, body: &str) -> pile_markdown::ChangeSet {
        const WORDS: [&str; 6] = ["a", "日本", "🙂 ", "\n", "- item\n", ""];
        let mut text = pile_markdown::Text::from(body);
        let mut batch: Option<pile_markdown::ChangeSet> = None;
        for _ in 0..1 + rng.below(3) {
            let string = text.slice_to_string(0..text.len());
            let mut bounds: Vec<usize> = string.char_indices().map(|(i, _)| i).collect();
            bounds.push(string.len());
            let mut points: Vec<usize> = (0..2 * (1 + rng.below(3)))
                .map(|_| bounds[rng.below(bounds.len())])
                .collect();
            points.sort();
            let edits = points.chunks(2).map(|pair| {
                pile_markdown::Edit::replace(pair[0]..pair[1], WORDS[rng.below(WORDS.len())])
            });
            let change = pile_markdown::ChangeSet::of(edits.collect::<Vec<_>>(), text.len());
            text = change.apply(&text);
            batch = Some(match batch {
                Some(before) => before.compose(&change),
                None => change,
            });
        }
        batch.expect("at least one change")
    }

    fn ops_of(change: &pile_markdown::ChangeSet) -> Vec<log::Op> {
        change
            .iter_sequential()
            .into_iter()
            .map(log::Op::from)
            .collect()
    }

    /// Ops on `doc`'s body as the editor, which holds the whole file, sends them.
    fn on_body(doc: &Doc, ops: Vec<log::Op>) -> Vec<log::Op> {
        ops.into_iter()
            .map(|op| op.shifted(doc.body_start()))
            .collect()
    }

    fn body_op(doc: &Doc, from: usize, to: usize, text: &str) -> log::Op {
        log::Op::replace(from, to, text).shifted(doc.body_start())
    }

    /// What a history says, without when it was said.
    fn said(pile: &PileDir, id: &str) -> Vec<(u64, Src, Vec<log::Op>, String)> {
        history(&pile.private(), W, id)
            .unwrap()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { s, src, ops, h, .. } => Some((s, src, ops, h)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn applying_the_editors_changes_is_updating_with_the_body_they_make() {
        let (_dir, by_body, day) = setup();
        let (_other, by_ops, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut updated, _) = Doc::open_day(&by_body, day, &t).unwrap();
        let (mut applied, _) = Doc::open_day(&by_ops, day, &t).unwrap();
        let mut rng = Rng(11);
        for n in 0..300 {
            let change = batch(&mut rng, applied.body());
            let next = change.apply(&pile_markdown::Text::from(applied.body()));
            let next = next.slice_to_string(0..next.len());
            let src = if n % 7 == 0 { Src::Paste } else { Src::Key };
            updated.update(&next, src, &t, &t).unwrap();
            let ops = on_body(&applied, ops_of(&change));
            applied.apply(ops, src, &t, &t).unwrap();
            assert_eq!(applied.body(), next);
            if n % 50 == 49 {
                updated.save(&t).unwrap();
                applied.save(&t).unwrap();
            }
        }
        updated.close(&t).unwrap();
        applied.close(&t).unwrap();
        assert_eq!(
            std::fs::read(by_ops.day_page(day)).unwrap(),
            std::fs::read(by_body.day_page(day)).unwrap()
        );
        let id = page::day_id(day).to_string();
        let (by_ops_said, by_body_said) = (said(&by_ops, &id), said(&by_body, &id));
        // `update` records the one replacement covering a batch; `apply` each of its edits.
        assert!(by_ops_said.len() >= by_body_said.len());
        let (_, text) = state_at(&by_ops.private(), W, &id, Target::Seq(u64::MAX))
            .unwrap()
            .unwrap();
        assert_eq!(
            text.as_bytes(),
            std::fs::read(by_ops.day_page(day)).unwrap(),
            "the history replays to the file"
        );
    }

    #[test]
    fn applying_a_diff_records_exactly_what_update_records() {
        let (_dir, by_body, day) = setup();
        let (_other, by_ops, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut updated, _) = Doc::open_day(&by_body, day, &t).unwrap();
        let (mut applied, _) = Doc::open_day(&by_ops, day, &t).unwrap();
        let mut rng = Rng(5);
        for _ in 0..200 {
            let change = batch(&mut rng, applied.body());
            let next = change.apply(&pile_markdown::Text::from(applied.body()));
            let next = next.slice_to_string(0..next.len());
            let ops = on_body(&applied, log::diff(applied.body(), &next).into_iter().collect());
            updated.update(&next, Src::Key, &t, &t).unwrap();
            applied.apply(ops, Src::Key, &t, &t).unwrap();
        }
        let id = page::day_id(day).to_string();
        assert_eq!(said(&by_ops, &id), said(&by_body, &id));
    }

    #[test]
    fn the_first_change_creates_the_day_page_as_update_does() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:14:03[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        doc.apply(vec![body_op(&doc, 0, 0, "M")], Src::Key, &now, &now)
            .unwrap();
        let id = page::day_id(day);
        assert_eq!(
            std::fs::read_to_string(pile.day_page(day)).unwrap(),
            format!("---\nid: {id}\ncreated: 2026-10-08\n---\n\nM")
        );
        assert_eq!(
            doc.body_start(),
            format!("---\nid: {id}\ncreated: 2026-10-08\n---\n\n").len()
        );
        assert!(!doc.is_unsaved());
    }

    #[test]
    fn a_first_change_into_a_new_day_pages_frontmatter_is_saved_as_made() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        let front = doc.text().len();
        // The editor's first change replaces the whole frontmatter.
        doc.apply(vec![log::Op::replace(0, front, "x")], Src::Key, &now, &now)
            .unwrap();
        assert_eq!(doc.text(), "x");
        assert_eq!(std::fs::read_to_string(pile.day_page(day)).unwrap(), "x");
        let id = page::day_id(day).to_string();
        let (_, logged) = state_at(&pile.private(), W, &id, Target::Seq(u64::MAX))
            .unwrap()
            .unwrap();
        assert_eq!(logged, "x", "the history ends at what was saved");
        doc.close(&now).unwrap();
        let (doc, opened) = Doc::open_day(&pile, day, &now).unwrap();
        assert_eq!(opened, Opened::Normal, "the save and the history agree");
        assert_eq!(doc.text(), "x");
    }

    #[test]
    fn changes_that_do_not_fit_the_body_change_nothing() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        // Nothing on a new day page: no file, no history. (Past its end: before its first
        // keystroke a day page is its frontmatter.)
        let past = doc.text().len() + 1;
        let error = doc
            .apply(vec![log::Op::replace(past, past, "x")], Src::Key, &now, &now)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(!pile.day_page(day).exists());
        assert!(!pile.private().join("log").exists());

        doc.update("日本", Src::Key, &now, &now).unwrap();
        let id = page::day_id(day).to_string();
        let before = said(&pile, &id);
        for bad in [
            // The second fits only if the first went in; the first does, the second doesn't.
            vec![body_op(&doc, 0, 0, "a"), body_op(&doc, 9, 9, "b")],
            // Inside a character.
            vec![body_op(&doc, 1, 1, "x")],
            // Removes something other than it says.
            vec![log::Op {
                from: 0,
                to: 3,
                text: String::new(),
                removed: Some("本".into()),
            }
            .shifted(doc.body_start())],
        ] {
            let error = doc.apply(bad, Src::Key, &now, &now).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(doc.body(), "日本");
            assert_eq!(said(&pile, &id), before);
        }
        // Ops that change nothing are nothing to record, wherever they are.
        doc.apply(vec![log::Op::replace(1, 1, "")], Src::Key, &now, &now)
            .unwrap();
        doc.apply(vec![body_op(&doc, 3, 3, "")], Src::Key, &now, &now)
            .unwrap();
        assert_eq!(said(&pile, &id), before);
    }

    #[test]
    fn a_change_the_log_missed_is_caught_up_before_the_next_and_before_saving() {
        use std::os::unix::fs::PermissionsExt;
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let t2 = at("2026-10-09T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.apply(vec![body_op(&doc, 0, 0, "one")], Src::Key, &t1, &t1)
            .unwrap();
        // The next day's segment can't be made: the change reaches the page, not the log.
        let id = page::day_id(day).to_string();
        let dir = pile.private().join("log").join(&id).join(W);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        assert!(
            doc.apply(vec![body_op(&doc, 3, 3, " two")], Src::Key, &t2, &t2)
                .is_err()
        );
        assert_eq!(doc.body(), "one two");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        doc.apply(vec![body_op(&doc, 7, 7, " three")], Src::Key, &t2, &t2)
            .unwrap();
        doc.save(&t2).unwrap();
        let on_disk = std::fs::read_to_string(pile.day_page(day)).unwrap();
        assert!(on_disk.ends_with("\n\none two three"), "{on_disk:?}");
        let (_, logged) = state_at(&pile.private(), W, &id, Target::Seq(u64::MAX))
            .unwrap()
            .unwrap();
        assert_eq!(logged, on_disk);
    }

    /// A day page whose second batch (a paste begun at `began`) reached the page but not the log:
    /// the next day's segment couldn't be made. The folder is writable again afterwards.
    fn missed_a_paste(pile: &PileDir, day: Date, began: &Zoned) -> Doc {
        use std::os::unix::fs::PermissionsExt;
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let t2 = at("2026-10-09T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(pile, day, &t1).unwrap();
        doc.apply(vec![body_op(&doc, 0, 0, "one")], Src::Key, &t1, &t1)
            .unwrap();
        let id = page::day_id(day).to_string();
        let dir = pile.private().join("log").join(&id).join(W);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        let missed = doc.apply(vec![body_op(&doc, 3, 3, " two")], Src::Paste, began, &t2);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(missed.is_err());
        assert_eq!(doc.body(), "one two");
        doc
    }

    #[test]
    fn every_way_on_from_a_missed_change_logs_it_first_as_the_batch_that_made_it() {
        let began = at("2026-10-09T08:59:30[Asia/Kolkata]");
        let later = at("2026-10-09T10:00[Asia/Kolkata]");
        type Next = fn(&mut Doc, &Zoned);
        let nexts: [(&str, Next); 5] = [
            ("the same body again", |doc, now| {
                doc.update("one two", Src::Key, now, now).unwrap()
            }),
            ("a sync", |doc, now| doc.sync(now).unwrap()),
            ("working out a merge", |doc, now| {
                assert!(doc.incoming(now).unwrap().is_none())
            }),
            ("a save", |doc, now| {
                doc.save(now).unwrap();
            }),
            ("the next batch", |doc, now| {
                doc.apply(vec![body_op(doc, 7, 7, "!")], Src::Key, now, now)
                    .unwrap()
            }),
        ];
        for (name, next) in nexts {
            let (_dir, pile, day) = setup();
            let mut doc = missed_a_paste(&pile, day, &began);
            next(&mut doc, &later);
            let id = page::day_id(day).to_string();
            let (_, logged) = state_at(&pile.private(), W, &id, Target::Seq(u64::MAX))
                .unwrap()
                .unwrap();
            assert_eq!(
                logged,
                format!("{}{}", Page::day(day).text(), doc.body()),
                "{name}"
            );
            let caught_up = history(&pile.private(), W, &id)
                .unwrap()
                .into_iter()
                .filter_map(|r| match r {
                    Record::Edit { src, t0, ops, .. } if ops[0].text == " two" => Some((src, t0)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(
                caught_up,
                [(Src::Paste, crate::time::stamp(&began))],
                "{name}"
            );
        }
    }

    #[test]
    fn body_offsets_convert_around_pile_frontmatter_only() {
        let day: Date = "2026-10-08".parse().unwrap();
        let page = Page::day(day).text();
        let file = format!("{page}hello");
        let start = body_start(&file);
        assert_eq!(start, page.len());
        assert_eq!(&file[start..], "hello");
        assert_eq!(file_offset(start, 2), page.len() + 2);
        assert_eq!(body_offset(start, page.len() + 2), 2);
        assert_eq!(
            body_offset(start, 3),
            0,
            "inside the frontmatter is the body's start"
        );
        // Frontmatter pile didn't write is part of what's shown, as `Doc` shows it.
        for other in [
            "---\ntitle: x\n---\nhello",
            "---\nid: 1\ncreated: today\n---\n",
            "hello",
            "---\nunclosed",
        ] {
            assert_eq!(body_start(other), 0, "{other:?}");
        }
    }

    #[test]
    fn body_start_agrees_with_what_doc_shows() {
        let (dir, pile, day) = setup();
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        doc.update("body", Src::Key, &now, &now).unwrap();
        let text = std::fs::read_to_string(pile.day_page(day)).unwrap();
        assert_eq!(body_start(&text), doc.body_start());
        assert_eq!(&text[doc.body_start()..], doc.body());

        let path = dir.path().join("plain.md");
        std::fs::write(&path, "---\ntitle: mine\n---\nbody").unwrap();
        let (doc, _) = Doc::open(path, &pile, &now).unwrap();
        assert_eq!(doc.body_start(), 0);
        assert_eq!(doc.body(), "---\ntitle: mine\n---\nbody");
    }

    /// Adds `text` to the end of the file at `path`, as `printf … >>` does: in place.
    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn read(path: &Path) -> String {
        disk::read_to_string(path).unwrap()
    }

    /// The latest text in a plain file's history.
    fn logged(pile: &PileDir, path: &Path) -> String {
        state_at(&pile.private(), W, &plain_id(pile, path), Target::Seq(u64::MAX))
            .unwrap()
            .unwrap()
            .1
    }

    /// What the history says came from outside pile.
    fn from_outside(pile: &PileDir, path: &Path) -> String {
        said(pile, &plain_id(pile, path))
            .into_iter()
            .filter(|(_, src, _, _)| *src == Src::Ext)
            .flat_map(|(_, _, ops, _)| ops)
            .map(|op| op.text)
            .collect()
    }

    #[test]
    fn writing_added_outside_while_a_page_is_open_survives_typing_and_saving() {
        let (dir, pile, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        write(&path, "first line\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        append(&path, "from another app\n");
        doc.update("typed here\nfirst line\n", Src::Key, &t, &t).unwrap();
        assert!(doc.save(&t).unwrap());
        let both = "typed here\nfirst line\nfrom another app\n";
        assert_eq!(read(&path), both);
        assert_eq!(doc.text(), both);
        assert_eq!(logged(&pile, &path), both);
        assert_eq!(from_outside(&pile, &path), "from another app\n");
    }

    #[test]
    fn a_change_made_outside_with_nothing_typed_here_is_taken_in_and_not_written_over() {
        use std::os::unix::fs::MetadataExt;
        let (dir, pile, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        write(&path, "first line\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        append(&path, "from another app\n");
        let written = std::fs::metadata(&path).unwrap();
        assert!(!doc.save(&t).unwrap(), "nothing typed here, nothing to write");

        // The page takes it in, as the window does when it comes forward.
        let mut shown = doc.text();
        let ops = doc.take_in(&t).unwrap();
        assert!(log::apply(&mut shown, &ops));
        assert_eq!(shown, "first line\nfrom another app\n");
        assert_eq!(doc.text(), shown);
        let now = std::fs::metadata(&path).unwrap();
        assert_eq!(
            (now.ino(), now.mtime(), now.mtime_nsec()),
            (written.ino(), written.mtime(), written.mtime_nsec()),
            "the file is left as the other app wrote it"
        );
        assert_eq!(from_outside(&pile, &path), "from another app\n");
        assert!(doc.take_in(&t).unwrap().is_empty(), "taken in once");

        // Typing on saves on top of it.
        doc.update("first line\nfrom another app\nmine\n", Src::Key, &t, &t)
            .unwrap();
        assert!(doc.save(&t).unwrap());
        assert_eq!(read(&path), "first line\nfrom another app\nmine\n");
    }

    #[test]
    fn changes_made_here_and_outside_to_one_line_both_land() {
        let (dir, pile, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        write(&path, "the cat sat\nthe end\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        // Another editor rewrites the whole file, as most do.
        std::fs::write(&path, "the cat sat down\nthe end\n").unwrap();
        doc.update("the big cat sat\nthe end\n", Src::Key, &t, &t)
            .unwrap();

        // With the page open in an editor: the save writes nothing over it, and the change
        // comes in for the editor to apply.
        assert_eq!(doc.save_unless_changed(&t).unwrap(), Saving::ChangedOutside);
        assert_eq!(read(&path), "the cat sat down\nthe end\n");
        let mut shown = doc.text();
        let incoming = doc.incoming(&t).unwrap().unwrap();
        assert_eq!(incoming.outside(), Some(&Outside::Merged));
        assert!(log::apply(&mut shown, incoming.ops()));
        assert_eq!(doc.take(incoming, &t).unwrap(), Saving::Wrote);
        let both = "the big cat sat down\nthe end\n";
        assert_eq!(read(&path), both);
        assert_eq!(shown, both);
        assert_eq!(logged(&pile, &path), both);
        assert_eq!(from_outside(&pile, &path), " down");
    }

    #[test]
    fn a_change_landing_while_one_is_taken_in_is_not_written_over() {
        let (dir, pile, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        write(&path, "one\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        doc.update("one\nmine\n", Src::Key, &t, &t).unwrap();
        append(&path, "theirs\n");
        let incoming = doc.incoming(&t).unwrap().unwrap();
        // Another write lands after the merge was worked out, before it's saved.
        append(&path, "later\n");
        assert_eq!(doc.take(incoming, &t).unwrap(), Saving::ChangedOutside);
        assert_eq!(read(&path), "one\ntheirs\nlater\n");
        doc.take_in(&t).unwrap();
        assert_eq!(read(&path), "one\nmine\ntheirs\nlater\n");
        assert_eq!(doc.text(), "one\nmine\ntheirs\nlater\n");
        assert_eq!(logged(&pile, &path), "one\nmine\ntheirs\nlater\n");
    }

    #[test]
    fn a_file_deleted_or_moved_outside_while_open_is_not_made_again() {
        let (dir, pile, _) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let gone = |result: io::Result<bool>| {
            matches!(result, Err(e) if e.kind() == io::ErrorKind::NotFound)
        };

        // Deleted: saving says so and makes nothing; the writing is in the history.
        let path = dir.path().join("deleted.md");
        write(&path, "words\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
        std::fs::remove_file(&path).unwrap();
        doc.update("words\nmore\n", Src::Key, &t, &t).unwrap();
        assert!(gone(doc.save(&t)));
        assert!(matches!(doc.incoming(&t), Err(e) if e.kind() == io::ErrorKind::NotFound));
        assert!(doc.close(&t).is_err());
        assert!(!path.exists(), "not made again");
        assert_eq!(logged(&pile, &path), "words\nmore\n");

        // Moved: the file where it went is left alone. Opened there, the writing comes back.
        let from = dir.path().join("before.md");
        let to = dir.path().join("after.md");
        write(&from, "other words\n");
        let (mut doc, _) = Doc::open(from.clone(), &pile, &t).unwrap();
        std::fs::rename(&from, &to).unwrap();
        doc.update("other words\nmore\n", Src::Key, &t, &t).unwrap();
        assert!(gone(doc.save(&t)));
        assert!(!from.exists());
        assert_eq!(read(&to), "other words\n");
        drop(doc);
        let (doc, opened) = Doc::open(to.clone(), &pile, &t).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(doc.text(), "other words\nmore\n");
        assert_eq!(read(&to), "other words\nmore\n");
    }

    #[test]
    fn a_save_whose_record_fails_after_the_file_is_written_is_not_taken_for_a_change_outside() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, pile, _) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        // The next day: recording the save needs a new segment, in a folder that can't take one.
        let t2 = at("2026-10-09T09:00[Asia/Kolkata]");
        let path = dir.path().join("note.md");
        write(&path, "a\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t1).unwrap();
        doc.update("a\nb\n", Src::Key, &t1, &t1).unwrap();
        let segments = pile
            .private()
            .join("log")
            .join(plain_id(&pile, &path))
            .join(W);
        let mode = |m| std::fs::set_permissions(&segments, std::fs::Permissions::from_mode(m));
        mode(0o500).unwrap();
        let failed = doc.save(&t2);
        mode(0o755).unwrap();
        assert!(failed.is_err(), "the file is written, its record isn't");
        assert_eq!(read(&path), "a\nb\n");

        assert!(doc.save(&t2).unwrap());
        assert_eq!(read(&path), "a\nb\n", "nothing doubled");
        assert_eq!(doc.text(), "a\nb\n");
        assert_eq!(from_outside(&pile, &path), "");
    }

    #[test]
    fn a_power_cut_right_after_the_file_is_replaced_leaves_a_file_the_history_reproduces() {
        let (sim, pile) = on_sim();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = pile.root().join("note.md");
        write(&path, "a\n");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t1).unwrap();
        doc.update("a\nb\n", Src::Key, &t1, &t1).unwrap();
        // The power goes as the save's record is written: the file is in place, the record isn't.
        sim.cut_when(|step| {
            step.op == disk::sim::Op::Write && step.path.extension().is_some_and(|e| e == "log")
        });
        assert!(doc.save(&t1).is_err());
        assert_eq!(sim.file(&path).unwrap(), b"a\nb\n", "the file is in place");
        drop(doc);
        sim.crash();

        let t2 = at("2026-10-08T09:05[Asia/Kolkata]");
        let (doc, opened) = Doc::open(path.clone(), &pile, &t2).unwrap();
        assert_eq!(opened, Opened::Normal);
        assert_eq!(doc.text(), "a\nb\n", "no text lost");
        assert_eq!(
            from_outside(&pile, &path),
            "",
            "the history holds the file's text as typed here, not as a change from outside"
        );
        assert_eq!(
            doc.log.as_ref().unwrap().last_save().unwrap().1,
            state_hash("a\nb\n"),
            "the lost `save` is recorded on reopening"
        );
    }

    #[test]
    fn a_power_cut_that_loses_the_rename_brings_back_the_newer_text_from_the_history() {
        let (sim, pile) = on_sim();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = pile.root().join("note.md");
        write(&path, "a\n");
        sim.settle();
        let (mut doc, _) = Doc::open(path.clone(), &pile, &t1).unwrap();
        doc.update("a\nb\n", Src::Key, &t1, &t1).unwrap();
        // The power goes before the folder is flushed after the swap: the rename is lost.
        let folder = pile.root().to_owned();
        sim.cut_when(move |step| step.op == disk::sim::Op::FullSync && step.path == folder);
        assert!(doc.save(&t1).is_err());
        assert_eq!(sim.file(&path).unwrap(), b"a\nb\n", "swapped in");
        drop(doc);
        sim.crash();
        assert_eq!(read(&path), "a\n", "the old file is back");

        let t2 = at("2026-10-08T09:05[Asia/Kolkata]");
        let (doc, opened) = Doc::open(path.clone(), &pile, &t2).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(doc.text(), "a\nb\n", "the history had it before the file did");
        assert_eq!(read(&path), "a\nb\n", "written again");
        assert_eq!(from_outside(&pile, &path), "", "the older file isn't a change from outside");
    }

    #[test]
    fn a_file_made_outside_before_the_first_keystroke_keeps_both() {
        let (_dir, pile, day) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t).unwrap();
        // Another copy of pile (or a sync app) writes today's page first.
        let path = pile.day_page(day);
        let theirs = format!("{}theirs\n", Page::day(day).text());
        write(&path, &theirs);
        doc.update("mine\n", Src::Key, &t, &t).unwrap();
        assert_eq!(read(&path), theirs, "the first keystroke's save wrote nothing over it");
        let mut shown = doc.text();
        let incoming = doc.incoming(&t).unwrap().unwrap();
        assert_eq!(incoming.outside(), Some(&Outside::Merged));
        assert!(log::apply(&mut shown, incoming.ops()));
        doc.take(incoming, &t).unwrap();
        assert_eq!(doc.body(), "mine\ntheirs\n");
        assert_eq!(Page::parse(&read(&path)).body(), "mine\ntheirs\n");
        assert_eq!(shown, doc.text());
    }

    #[test]
    fn a_day_page_open_before_its_first_keystroke_takes_in_another_devices_writing() {
        let (_dir, pile, day) = setup();
        let t = at("2026-10-08T09:00[Asia/Kolkata]");
        let path = pile.day_page(day);
        // Open as the app shows today, nothing typed: no file, no history here.
        let (mut doc, _) = Doc::open_day(&pile, day, &t).unwrap();
        assert!(doc.incoming(&t).unwrap().is_none(), "nothing elsewhere yet");
        // A first sync brings another device's writing of the day meanwhile.
        let start = Page::day(day).text();
        let mut theirs =
            DocLog::start(&pile.private(), "01JA0000000000000000000001", &page::day_id(day).to_string(), &path, &start, None, &t).unwrap();
        theirs.record(&format!("{start}theirs\n"), Src::Key, &t, &t).unwrap();
        theirs.sync().unwrap();
        let mut shown = doc.text();
        let incoming = doc.incoming(&t).unwrap().unwrap();
        assert!(log::apply(&mut shown, incoming.ops()));
        assert_eq!(doc.take(incoming, &t).unwrap(), Saving::Wrote);
        assert_eq!(doc.body(), "theirs\n");
        assert_eq!(shown, doc.text());
        assert_eq!(read(&path), doc.text(), "written");
        assert!(doc.incoming(&t).unwrap().is_none(), "taken");
        // Typing goes on from their version, and the history holds both.
        doc.update("theirs\nmine\n", Src::Key, &t, &t).unwrap();
        doc.close(&t).unwrap();
        let (doc, _) = Doc::open_day(&pile, day, &t).unwrap();
        assert_eq!(doc.body(), "theirs\nmine\n");
        assert_eq!(Page::parse(&read(&path)).body(), "theirs\nmine\n");
    }
}
