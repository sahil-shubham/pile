//! The edit log: a write-ahead, append-only history that can rebuild a document at any moment.
//! Format and rules: `docs/PLAN-v0-edit-log.md`; log v2 (writers, parents, deletes carrying their
//! text): `docs/PLAN-sync.md`.
//!
//! Layout under the private folder (`~/Pile/.pile`):
//! - `log/<doc-id>/<writer>/<YYYY-MM-DD>.log`: one segment per document per writer per local day;
//!   each starts with a `snap`. Each file has one writer anywhere. Before log v2 the segments sat
//!   in `log/<doc-id>/` itself; opening a document moves them under this device's writer.
//! - `objects/<2 hex>/<62 hex>`: snapshot contents, addressed by BLAKE3.
//!
//! Each line is `<crc32c as 8 hex> <json>\n`.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::disk::{self, EntryOps, FileOps, Open};
use crate::save::{self, Saved};
use crate::{dirty, format};
use crate::time::stamp;

/// One change: replace UTF-8 byte range `from..to` with `text`.
///
/// Since log v2 an op is an insert (`from == to`) or a delete (`text` empty) that carries the
/// text it `removed`; a replacement is a delete record, then an insert record. Every byte that
/// was ever in a document is then known from some record, which merging needs. Records from
/// before v2 are replacements without `removed`. On disk: `[from, to, "text"]`, or
/// `[from, to, "", "removed"]`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(from = "OpWire", into = "OpWire")]
pub struct Op {
    pub from: usize,
    pub to: usize,
    pub text: String,
    pub removed: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum OpWire {
    Delete(usize, usize, String, String),
    Replace(usize, usize, String),
}

impl From<OpWire> for Op {
    fn from(wire: OpWire) -> Op {
        match wire {
            OpWire::Delete(from, to, text, removed) => Op {
                from,
                to,
                text,
                removed: Some(removed),
            },
            OpWire::Replace(from, to, text) => Op {
                from,
                to,
                text,
                removed: None,
            },
        }
    }
}

impl From<Op> for OpWire {
    fn from(op: Op) -> OpWire {
        match op.removed {
            Some(removed) => OpWire::Delete(op.from, op.to, op.text, removed),
            None => OpWire::Replace(op.from, op.to, op.text),
        }
    }
}

impl Op {
    /// Replaces `from..to` with `text`; what it removes is filled in when it's recorded.
    pub fn replace(from: usize, to: usize, text: impl Into<String>) -> Op {
        Op {
            from,
            to,
            text: text.into(),
            removed: None,
        }
    }

    /// Changes nothing.
    pub fn is_empty(&self) -> bool {
        self.from == self.to && self.text.is_empty()
    }

    /// The same op `by` bytes later: an op on a page's body as one on its whole file.
    pub(crate) fn shifted(self, by: usize) -> Op {
        Op {
            from: self.from + by,
            to: self.to + by,
            ..self
        }
    }

    /// The same op `by` bytes earlier: an op on a whole file as one on its page's body.
    pub(crate) fn shifted_back(self, by: usize) -> Op {
        Op {
            from: self.from - by,
            to: self.to - by,
            ..self
        }
    }
}

/// `(from, to, text)`, as `pile_markdown::ChangeSet::iter_sequential` gives an editor's change.
impl From<(usize, usize, String)> for Op {
    fn from((from, to, text): (usize, usize, String)) -> Op {
        Op::replace(from, to, text)
    }
}

/// An edit in log terms: a writer and its edit's sequence number (`s` of an `edit` record).
pub type LogId = (String, u64);

const SNAP_EVERY_EDITS: u32 = 2_000;
const SNAP_EVERY_BYTES: usize = 256 * 1024;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Src {
    Key,
    Paste,
    Undo,
    Redo,
    Aid,
    Meta,
    Ext,
    Agent,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SnapWhy {
    First,
    Segment,
    Every,
    Ext,
    Damaged,
    /// Where a writer's mergeable history starts (log v2): a new document's first state, or the
    /// state an older document was in when this device first opened it under v2. What came
    /// before stays readable but isn't merged.
    Base,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Pile,
    Ext,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Record {
    Snap {
        s: u64,
        t: String,
        obj: String,
        len: usize,
        why: SnapWhy,
        /// The version the text is at, when it isn't just this writer's own edits: other
        /// writers' edits it took in (sorted).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        v: Option<Vec<LogId>>,
        /// On a segment's opening snap: the last `save` before it, `(s, h)`, or `null` when there
        /// was none, so a segment knows what the file was saved as without the ones before it.
        /// Absent on other snaps, and on opening snaps written before it existed (2026-10-25).
        #[serde(
            default,
            deserialize_with = "present",
            skip_serializing_if = "Option::is_none"
        )]
        sv: Option<Option<(u64, String)>>,
        /// On a segment's opening snap: the sync format the segment is written in
        /// (`crate::format`). Absent on other snaps, and on opening snaps written before formats
        /// were numbered (2026-10-26), which are format 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        f: Option<u32>,
    },
    Edit {
        s: u64,
        t: String,
        t0: String,
        src: Src,
        ops: Vec<Op>,
        h: String,
    },
    /// Other writers' edits taken in (log v2, `docs/PLAN-sync.md`): the text went from this
    /// writer's state by `ops` (inserts, and deletes carrying their text) to the state with hash
    /// `h`, which is the version `v` (sorted heads: `[writer, s]`, an import as `[import-…, 0]`).
    /// This writer's next edit comes after `v`. `s` stays this writer's last edit's.
    Merge {
        s: u64,
        t: String,
        v: Vec<LogId>,
        ops: Vec<Op>,
        h: String,
    },
    Save {
        s: u64,
        t: String,
        h: String,
        path: String,
        ino: u64,
        mtime: String,
        by: By,
    },
    Open {
        s: u64,
        t: String,
        h: String,
    },
    Close {
        s: u64,
        t: String,
        h: String,
    },
    /// The file moved from `from` to `to` (found at the new path holding state `s`).
    Move {
        s: u64,
        t: String,
        from: String,
        to: String,
    },
}

/// Deserializes a field that's there, even as `null`, as `Some`: with `#[serde(default)]`, an
/// absent field stays `None`.
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

impl Record {
    pub fn seq(&self) -> u64 {
        match self {
            Record::Snap { s, .. }
            | Record::Edit { s, .. }
            | Record::Merge { s, .. }
            | Record::Save { s, .. }
            | Record::Open { s, .. }
            | Record::Close { s, .. }
            | Record::Move { s, .. } => *s,
        }
    }

    pub fn time(&self) -> &str {
        match self {
            Record::Snap { t, .. }
            | Record::Edit { t, .. }
            | Record::Merge { t, .. }
            | Record::Save { t, .. }
            | Record::Open { t, .. }
            | Record::Close { t, .. }
            | Record::Move { t, .. } => t,
        }
    }

    pub fn timestamp(&self) -> Option<Timestamp> {
        self.time().parse().ok()
    }
}

/// 64-bit BLAKE3 prefix of a state, as carried by `edit`, `save`, `open` and `close`.
pub fn state_hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..16].to_owned()
}

/// The single replacement turning `old` into `new` (with what it removed), or `None` if they're
/// equal. Ranges fall on character boundaries.
pub fn diff(old: &str, new: &str) -> Option<Op> {
    if old == new {
        return None;
    }
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let max_suffix = a.len().min(b.len()) - prefix;
    let mut suffix = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take(max_suffix)
        .take_while(|(x, y)| x == y)
        .count();
    while !old.is_char_boundary(a.len() - suffix) || !new.is_char_boundary(b.len() - suffix) {
        suffix -= 1;
    }
    let (from, to) = (prefix, a.len() - suffix);
    Some(Op {
        from,
        to,
        text: new[prefix..b.len() - suffix].to_owned(),
        removed: (from < to).then(|| old[from..to].to_owned()),
    })
}

/// Applies ops in order. Returns false (leaving `text` partly edited) on an out-of-range or
/// non-boundary offset, or a delete whose `removed` isn't what's there.
#[must_use]
pub fn apply(text: &mut String, ops: &[Op]) -> bool {
    for op in ops {
        let ok = op.from <= op.to
            && op.to <= text.len()
            && text.is_char_boundary(op.from)
            && text.is_char_boundary(op.to)
            && op
                .removed
                .as_deref()
                .is_none_or(|removed| text[op.from..op.to] == *removed);
        if !ok {
            return false;
        }
        text.replace_range(op.from..op.to, &op.text);
    }
    true
}

/// `ops`, each against the text the ones before it made, as the ops records carry: a replacement
/// becomes a delete carrying what it removed, then an insert; ops that change nothing go. They're
/// applied to `text` in place. All or nothing: `None`, leaving `text` as it was, when an op is out of
/// range, off a character boundary, or removes something other than its `removed`.
pub(crate) fn steps(text: &mut String, ops: impl IntoIterator<Item = Op>) -> Option<Vec<Op>> {
    let ops = ops.into_iter();
    let mut steps = Vec::with_capacity(ops.size_hint().0);
    for op in ops {
        let fits = op.from <= op.to
            && op.to <= text.len()
            && text.is_char_boundary(op.from)
            && text.is_char_boundary(op.to)
            && op
                .removed
                .as_deref()
                .is_none_or(|removed| text[op.from..op.to] == *removed);
        if !fits {
            undo(text, &steps);
            return None;
        }
        if op.from < op.to {
            let delete = Op {
                from: op.from,
                to: op.to,
                text: String::new(),
                removed: Some(
                    op.removed
                        .unwrap_or_else(|| text[op.from..op.to].to_owned()),
                ),
            };
            text.replace_range(op.from..op.to, "");
            steps.push(delete);
        }
        if !op.text.is_empty() {
            text.insert_str(op.from, &op.text);
            steps.push(Op {
                from: op.from,
                to: op.from,
                text: op.text,
                removed: None,
            });
        }
    }
    Some(steps)
}

/// Takes `steps` (as `steps` made them) back out of `text`, last first.
fn undo(text: &mut String, steps: &[Op]) {
    for step in steps.iter().rev() {
        undo_step(text, step);
    }
}

fn undo_step(text: &mut String, step: &Op) {
    match &step.removed {
        Some(removed) => text.insert_str(step.from, removed),
        None => text.replace_range(step.from..step.from + step.text.len(), ""),
    }
}

// ---- line encoding: `lines`, proved with Verus ---------------------------------------------

mod lines;
mod segment;

pub(crate) use lines::encode;
pub(crate) use lines::{Cut, cut, scan};
use segment::Segment;

// ---- objects --------------------------------------------------------------------------------

fn object_path(objects: &Path, obj: &str) -> Option<PathBuf> {
    let hex = obj.strip_prefix("b3:")?;
    (hex.len() == 64).then(|| objects.join(&hex[..2]).join(&hex[2..]))
}

/// Where the object `obj` (`b3:<hex>`) is kept in a pile's private folder.
pub fn object_file(private: &Path, obj: &str) -> Option<PathBuf> {
    object_path(&private.join("objects"), obj)
}

/// Keeps `text` as an object in a pile's private folder and returns its id (`b3:<hex>`).
pub fn store_object(private: &Path, text: &str) -> io::Result<String> {
    put_object(&private.join("objects"), text)
}

/// The records in a segment's bytes, up to the first that doesn't verify.
pub fn records_in(bytes: &[u8]) -> Vec<Record> {
    scan(bytes).records
}

pub(crate) fn put_object(objects: &Path, text: &str) -> io::Result<String> {
    let obj = format!("b3:{}", blake3::hash(text.as_bytes()).to_hex());
    let path = object_path(objects, &obj).expect("well-formed object id");
    if !disk::exists(&path) {
        save::write_atomic(&path, text.as_bytes())?;
    }
    Ok(obj)
}

pub(crate) fn get_object(objects: &Path, obj: &str, len: usize) -> Option<String> {
    let bytes = disk::read(&object_path(objects, obj)?).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let ok = text.len() == len && format!("b3:{}", blake3::hash(text.as_bytes()).to_hex()) == obj;
    ok.then_some(text)
}

// ---- replay ---------------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct State {
    seq: u64,
    text: String,
    /// The last `save`: (sequence number, state hash).
    saved: Option<(u64, String)>,
    edits_since_snap: u32,
    bytes_since_snap: usize,
}

/// Replays a segment's records. Stops before the first record that doesn't verify; returns the
/// state so far and how many records were applied. `None` if not even the opening snap verifies.
///
/// Edits are applied in place and their hashes checked where a run of edits ends (before any
/// other record, at `stop`, at the end of the segment). If such a check fails, the segment is
/// replayed again checking every edit, to stop exactly before the bad one.
fn replay(
    objects: &Path,
    records: &[Record],
    stop: impl Fn(&Record) -> bool,
) -> Option<(State, usize)> {
    // No opening snap at all: a segment made just before a crash, its first record lost.
    if records.is_empty() {
        return None;
    }
    replay_pass(objects, records, &stop, false).unwrap_or_else(|| {
        replay_pass(objects, records, &stop, true).expect("a checked pass always completes")
    })
}

/// One replay pass. In the fast pass (`check_each == false`), `None` means a check failed and the
/// caller should replay checking every edit.
fn replay_pass(
    objects: &Path,
    records: &[Record],
    stop: &dyn Fn(&Record) -> bool,
    check_each: bool,
) -> Option<Option<(State, usize)>> {
    let mut state = State::default();
    // The hash of the last edit applied without checking.
    let mut unchecked: Option<&str> = None;
    for (i, record) in records.iter().enumerate() {
        let stopping = i > 0 && stop(record);
        if (stopping || !matches!(record, Record::Edit { .. }))
            && let Some(h) = unchecked.take()
            && state_hash(&state.text) != h
        {
            return None;
        }
        if stopping {
            return Some(Some((state, i)));
        }
        let ok = match record {
            Record::Snap {
                s, obj, len, sv, ..
            } => match get_object(objects, obj, *len) {
                Some(text) if i == 0 => {
                    state.seq = *s;
                    state.text = text;
                    state.saved = sv.clone().flatten().filter(|(saved, _)| saved <= s);
                    true
                }
                Some(text) => *s == state.seq && text == state.text,
                None => false,
            },
            _ if i == 0 => false,
            Record::Edit { s, ops, h, .. } => {
                let in_sequence = *s == state.seq + 1;
                let ok = if check_each {
                    let mut next = state.text.clone();
                    let ok = in_sequence && apply(&mut next, ops) && state_hash(&next) == *h;
                    if ok {
                        state.text = next;
                    }
                    ok
                } else {
                    if !(in_sequence && apply(&mut state.text, ops)) {
                        return None;
                    }
                    unchecked = Some(h);
                    true
                };
                if ok {
                    state.seq = *s;
                    state.edits_since_snap += 1;
                    state.bytes_since_snap += ops.iter().map(|op| op.text.len()).sum::<usize>();
                }
                ok
            }
            Record::Merge { s, ops, h, .. } => {
                let mut next = state.text.clone();
                let ok = *s == state.seq && apply(&mut next, ops) && state_hash(&next) == *h;
                if ok {
                    state.text = next;
                    state.bytes_since_snap += ops.iter().map(|op| op.text.len()).sum::<usize>();
                }
                ok
            }
            Record::Save { s, h, .. } => {
                let ok = *s <= state.seq;
                if ok {
                    state.saved = Some((*s, h.clone()));
                }
                ok
            }
            Record::Open { s, .. } | Record::Close { s, .. } | Record::Move { s, .. } => {
                *s <= state.seq
            }
        };
        if !ok {
            return Some((i > 0).then_some((state, i)));
        }
        if matches!(record, Record::Snap { .. }) {
            state.edits_since_snap = 0;
            state.bytes_since_snap = 0;
        }
    }
    if let Some(h) = unchecked
        && state_hash(&state.text) != h
    {
        return None;
    }
    Some(Some((state, records.len())))
}

fn segment_date(path: &Path) -> Option<Date> {
    path.file_name()?
        .to_str()?
        .strip_suffix(".log")?
        .parse()
        .ok()
}

/// Segment files directly in `dir`, oldest first.
fn segments(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = match disk::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok().map(|e| EntryOps::path(&e)))
            .filter(|p| segment_date(p).is_some())
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    out.sort();
    Ok(out)
}

/// The document id a writer's folder (`log/<doc-id>/<writer>`) is under.
fn doc_id_of(dir: &Path) -> &str {
    dir.parent()
        .and_then(|doc| doc.file_name())
        .and_then(|name| name.to_str())
        .expect("log/<doc-id>/<writer>")
}

/// A document's folder (`log/<doc-id>`) and one writer's folder in it.
fn doc_dirs(private: &Path, writer: &str, doc_id: &str) -> (PathBuf, PathBuf) {
    let doc = private.join("log").join(doc_id);
    let writer = doc.join(writer);
    (doc, writer)
}

/// A writer's segments, oldest first: those in its folder and any from before log v2 still
/// directly in the document's folder (a move interrupted part way leaves some in each).
fn writer_segments(doc: &Path, writer: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out = segments(doc)?;
    out.extend(segments(writer)?);
    out.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    Ok(out)
}

/// Files a document's history kept directly in its folder before log v2: segments and
/// set-aside segments.
fn unmoved(doc: &Path) -> io::Result<Vec<PathBuf>> {
    match disk::read_dir(doc) {
        Ok(entries) => Ok(entries
            .filter_map(|e| e.ok().map(|e| EntryOps::path(&e)))
            .filter(|p| {
                disk::is_file(p)
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.contains(".log"))
            })
            .collect()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Moves a document's history from before log v2 into this device's writer folder, file by
/// file, never replacing anything: a file whose name is taken there is set aside where it is.
fn move_unmoved(doc: &Path, writer: &Path, files: Vec<PathBuf>) -> io::Result<()> {
    save::create_dirs(writer)?;
    for file in files {
        let target = writer.join(file.file_name().expect("a file name"));
        if disk::try_exists(&target)? {
            set_aside(&file)?;
        } else {
            disk::rename(&file, &target)?;
        }
    }
    disk::sync_dir(writer)?;
    disk::sync_dir(doc)
}

fn set_aside(path: &Path) -> io::Result<()> {
    let mut n = 0;
    loop {
        let suffix = if n == 0 {
            "damaged".to_owned()
        } else {
            format!("{n}.damaged")
        };
        let target = path.with_extension(format!("log.{suffix}"));
        if !disk::exists(&target) {
            return disk::rename(path, &target);
        }
        n += 1;
    }
}

// ---- the writer -----------------------------------------------------------------------------

/// What opening a document found, comparing the file on disk (F), the last logged state (L) and
/// the last saved state (S). See the recovery table in the spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// No history existed; it starts now.
    Fresh,
    /// F = L.
    Clean,
    /// pile stopped before saving the latest typing. Open L and save it.
    Unsaved { saved_seq: Option<u64> },
    /// Changed outside pile while closed. Folded in; L is now F.
    External,
    /// Changed outside pile *and* unsaved typing. L is now F; the typing is the state at `unsaved_seq`.
    Both { unsaved_seq: u64 },
}

pub struct DocLog {
    dir: PathBuf,
    objects: PathBuf,
    file: Option<Segment>,
    segment: Option<Date>,
    state: State,
    /// When this log last noted its document as grown for sync (`dirty::wrote`).
    noted: u64,
    /// Written since the last marker for other processes (`dirty::mark`), left on flushing.
    unmarked: AtomicBool,
    /// The open segment is new and its folder not yet flushed: its name reaches the disk with
    /// the next flush, or records flushed into it would be lost with it.
    unentered: AtomicBool,
}

impl DocLog {
    /// Opens a document's history as `writer` (this device) and reconciles it with the file at
    /// `path` (absent is allowed: a day page before its first keystroke). History from before
    /// log v2 is moved under `writer`, after a `base` snap of where it ends.
    pub fn open(
        private: &Path,
        writer: &str,
        doc_id: &str,
        path: &Path,
        now: &Zoned,
    ) -> io::Result<(DocLog, Recovery)> {
        let file_text = match disk::read(path) {
            Ok(bytes) => Some(
                String::from_utf8(bytes)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8"))?,
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let (doc, dir) = doc_dirs(private, writer, doc_id);
        let objects = private.join("objects");
        let before_v2 = !unmoved(&doc)?.is_empty();

        let Some(mut log) = Self::load(&doc, &dir, &objects, now)? else {
            let mut log = DocLog::new(dir, objects, None, None, State::default());
            log.state.text = file_text.clone().unwrap_or_default();
            log.snap(SnapWhy::Base, now)?;
            if file_text.is_some() {
                log.saved(path, save::stat(path)?, By::Ext, now)?;
            }
            if before_v2 {
                log.sync()?;
                move_unmoved(&doc, &log.dir, unmoved(&doc)?)?;
            }
            return Ok((log, Recovery::Fresh));
        };
        if before_v2 {
            // Merging starts here; the move then makes the history this device's. Interrupted,
            // it's done again: a second `base` is just a snap.
            log.snap(SnapWhy::Base, now)?;
            log.sync()?;
            move_unmoved(&doc, &log.dir, unmoved(&doc)?)?;
        }

        let l_hash = state_hash(&log.state.text);
        let l_is_saved = match &log.state.saved {
            Some((_, h)) => *h == l_hash,
            None => log.state.text.is_empty(),
        };
        let recovery = match file_text {
            None if log.state.text.is_empty() => Recovery::Clean,
            None => Recovery::Unsaved {
                saved_seq: log.state.saved.as_ref().map(|s| s.0),
            },
            Some(f) if state_hash(&f) == l_hash => {
                // The file holds the latest state, but the `save` saying so was lost (a power
                // cut after the file was replaced: a save flushes the history before it writes
                // the file, and leaves its `save` record to the next flush). Recorded now, as if
                // it had landed.
                if !l_is_saved {
                    log.saved(path, save::stat(path)?, By::Pile, now)?;
                }
                Recovery::Clean
            }
            Some(f) => {
                let f_hash = state_hash(&f);
                // A state this history holds (its last save, or an earlier state of pile's own:
                // a save cut short left it in place, or a power cut lost a later one) is pile's
                // own text, not a change from outside: the page is saved forward from it.
                let own = log.state.saved.as_ref().is_some_and(|(_, h)| *h == f_hash)
                    || log.holds_state(&f_hash)?;
                if own {
                    Recovery::Unsaved {
                        saved_seq: log.state.saved.as_ref().map(|s| s.0),
                    }
                } else {
                    let unsaved_seq = log.state.seq;
                    log.record(&f, Src::Ext, now, now)?;
                    log.snap(SnapWhy::Ext, now)?;
                    log.saved(path, save::stat(path)?, By::Ext, now)?;
                    if l_is_saved {
                        Recovery::External
                    } else {
                        Recovery::Both { unsaved_seq }
                    }
                }
            }
        };
        Ok((log, recovery))
    }

    /// Starts this writer's history of a document from `text` rather than from its file: a new
    /// day page's frontmatter, or a page that arrives from other devices (then `v` is their
    /// version, and this writer's history joins theirs). A writer that already has history of
    /// the document opens it as `open` does. Nothing is written to the file.
    pub fn start(
        private: &Path,
        writer: &str,
        doc_id: &str,
        path: &Path,
        text: &str,
        v: Option<Vec<LogId>>,
        now: &Zoned,
    ) -> io::Result<DocLog> {
        let (doc, dir) = doc_dirs(private, writer, doc_id);
        let objects = private.join("objects");
        if !writer_segments(&doc, &dir)?.is_empty() || !unmoved(&doc)?.is_empty() {
            return Self::open(private, writer, doc_id, path, now).map(|(log, _)| log);
        }
        let mut log = DocLog::new(dir, objects, None, None, State::default());
        log.state.text = text.to_owned();
        log.roll_at(now, SnapWhy::Base, v)?;
        Ok(log)
    }

    /// Loads the writer's newest usable segment. Truncates a torn tail. Mid-file damage (or a
    /// record that doesn't verify) is set aside, and a segment of the same name starts again
    /// with the verified records before it, byte for byte, then a `Damaged` snap: the history
    /// stays continuous, and what sync already sent of the segment stays the same. The segment's
    /// opening snap says what the file was last saved as before it (`sv`); one written before
    /// snaps said so, recording no `save`, takes it from the segments before it (`last_save_in`).
    fn load(doc: &Path, dir: &Path, objects: &Path, now: &Zoned) -> io::Result<Option<DocLog>> {
        let paths = writer_segments(doc, dir)?;
        // Written by a newer pile, anywhere in this writer's history: its records aren't damage,
        // just records this build can't read, and writing on after them would make history on
        // top of what it can't see. Nothing is cut or set aside, and nothing is written.
        for path in &paths {
            if format::of_file(path)? > format::reads() {
                return Err(format::newer_error("This page's history"));
            }
        }
        for (i, path) in paths.iter().enumerate().rev() {
            let bytes = disk::read(path)?;
            let scan = scan(&bytes);
            let Some((mut state, applied)) = replay(objects, &scan.records, |_| false) else {
                set_aside(path)?;
                continue;
            };
            let says_saved = matches!(scan.records.first(), Some(Record::Snap { sv: Some(_), .. }));
            if state.saved.is_none() && !says_saved {
                state.saved = last_save_in(&paths[..i], state.seq)?;
            }
            let mut log = DocLog::new(dir.to_owned(), objects.to_owned(), None, None, state);
            // Proved (`lines::cut`): what stays is exactly the lines of the records replay applied.
            let keep = cut(&scan, applied);
            if let Cut::Rewrite(len) = keep {
                let verified = &bytes[..len];
                set_aside(path)?;
                // Written whole and synced before it's used, never over a file that appeared.
                if save::write_new(path, verified)?.is_none() {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!("{} appeared while it was set aside", path.display()),
                    ));
                }
                log.file = Some(Segment::new(disk::open(path, &Open::write().append())?));
                log.segment = segment_date(path);
                log.snap(SnapWhy::Damaged, now)?;
            } else {
                let file = disk::open(path, &Open::write().append())?;
                if let Cut::Trim(len) = keep {
                    FileOps::set_len(&file, len as u64)?;
                }
                log.file = Some(Segment::new(file));
                log.segment = segment_date(path);
                // Made, perhaps, by a run that stopped before flushing its folder.
                log.unentered.store(true, Ordering::Relaxed);
            }
            return Ok(Some(log));
        }
        Ok(None)
    }

    /// The latest state (L).
    pub fn text(&self) -> &str {
        &self.state.text
    }

    pub fn seq(&self) -> u64 {
        self.state.seq
    }

    /// The last saved state: (sequence number, state hash).
    pub fn last_save(&self) -> Option<(u64, &str)> {
        self.state.saved.as_ref().map(|(s, h)| (*s, h.as_str()))
    }

    /// This document's whole history, oldest first (as `history`).
    pub fn history(&self) -> io::Result<Vec<Record>> {
        read_history(&self.dir)
    }

    /// Whether `hash` is a state this history reached (an edit's, a merge's) or saved, by its
    /// records. Reads the whole history.
    fn holds_state(&self, hash: &str) -> io::Result<bool> {
        Ok(self.history()?.iter().any(|record| {
            matches!(record,
                Record::Edit { h, .. } | Record::Merge { h, .. } | Record::Save { h, .. }
                    if h == hash)
        }))
    }

    /// The folder holding this writer's history of the document (`log/<doc-id>/<writer>`).
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The document's id, as its history folder is named.
    pub fn doc_id(&self) -> &str {
        doc_id_of(&self.dir)
    }

    fn new(
        dir: PathBuf,
        objects: PathBuf,
        file: Option<Segment>,
        segment: Option<Date>,
        state: State,
    ) -> DocLog {
        DocLog {
            dir,
            objects,
            file,
            segment,
            state,
            noted: 0,
            unmarked: AtomicBool::new(false),
            unentered: AtomicBool::new(false),
        }
    }

    /// The pile's private folder (`.pile`), which holds `objects` and `log`.
    fn private(&self) -> &Path {
        self.objects.parent().expect("<private>/objects")
    }

    fn write(&mut self, record: &Record) -> io::Result<()> {
        let line = encode(record);
        self.file.as_mut().expect("segment is open").append(&line)?;
        let private = self.objects.parent().expect("<private>/objects");
        dirty::wrote(private, doc_id_of(&self.dir), &mut self.noted);
        self.unmarked.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Opens today's segment if the current one is from an earlier day (or none is open), starting
    /// it with a snap of the current state. The segment it leaves is flushed first (`sync`): the
    /// new one's snap is a later state than the old one's last records, and a power cut that
    /// kept the snap but lost those records would leave a gap in the edits, which merging
    /// refuses (`edits::history`). Once a day per document: one more `F_FULLFSYNC`.
    fn roll(&mut self, now: &Zoned, why: SnapWhy) -> io::Result<()> {
        self.roll_at(now, why, None)
    }

    /// Whether `now` is past the open segment's day, or none is open. The day only moves forward:
    /// when the local date goes back (a clock set back at midnight, flying west across it) the
    /// segment in use goes on, so the newest segment by name always holds the latest state.
    fn rolls(&self, now: &Zoned) -> bool {
        self.segment.is_none_or(|day| day < now.date())
    }

    fn roll_at(&mut self, now: &Zoned, why: SnapWhy, v: Option<Vec<LogId>>) -> io::Result<()> {
        if !self.rolls(now) {
            return Ok(());
        }
        let today = now.date();
        save::create_dirs(&self.dir)?;
        self.sync()?;
        let path = self.dir.join(format!("{today}.log"));
        if disk::exists(&path) {
            set_aside(&path)?;
        }
        self.file = Some(Segment::new(disk::open(
            &path,
            &Open::write().append().create_new(),
        )?));
        self.unentered.store(true, Ordering::Relaxed);
        self.segment = Some(today);
        self.write_snap_at(now, why, v, true)
    }

    fn write_snap(&mut self, now: &Zoned, why: SnapWhy) -> io::Result<()> {
        self.write_snap_at(now, why, None, false)
    }

    fn write_snap_at(
        &mut self,
        now: &Zoned,
        why: SnapWhy,
        v: Option<Vec<LogId>>,
        opening: bool,
    ) -> io::Result<()> {
        let obj = put_object(&self.objects, &self.state.text)?;
        let record = Record::Snap {
            s: self.state.seq,
            t: stamp(now),
            obj,
            len: self.state.text.len(),
            why,
            v,
            sv: opening.then(|| self.state.saved.clone()),
            f: opening.then(|| format::writing(self.private())),
        };
        self.write(&record)?;
        self.state.edits_since_snap = 0;
        self.state.bytes_since_snap = 0;
        Ok(())
    }

    /// Records a full copy of the current state.
    pub fn snap(&mut self, why: SnapWhy, now: &Zoned) -> io::Result<()> {
        if self.rolls(now) {
            return self.roll(now, why);
        }
        self.write_snap(now, why)
    }

    /// Records the change from the current state to `next`: an insert, a delete, or a delete and
    /// then an insert. `t0` is when the batch began. Returns false if nothing changed.
    pub fn record(&mut self, next: &str, src: Src, t0: &Zoned, now: &Zoned) -> io::Result<bool> {
        let Some(op) = diff(&self.state.text, next) else {
            return Ok(false);
        };
        self.roll(now, SnapWhy::Segment)?;
        let (t, t0) = (stamp(now), stamp(t0));
        let delete = op.removed.map(|removed| Op {
            from: op.from,
            to: op.to,
            text: String::new(),
            removed: Some(removed),
        });
        let insert = (!op.text.is_empty()).then_some(Op {
            from: op.from,
            to: op.from,
            text: op.text,
            removed: None,
        });
        for op in delete.into_iter().chain(insert) {
            let mut after = self.state.text.clone();
            after.replace_range(op.from..op.to, &op.text);
            let inserted = op.text.len();
            let record = Record::Edit {
                s: self.state.seq + 1,
                t: t.clone(),
                t0: t0.clone(),
                src,
                h: state_hash(&after),
                ops: vec![op],
            };
            self.write(&record)?;
            self.state.text = after;
            self.state.seq += 1;
            self.state.edits_since_snap += 1;
            self.state.bytes_since_snap += inserted;
        }
        debug_assert_eq!(self.state.text, next);
        if self.state.edits_since_snap >= SNAP_EVERY_EDITS
            || self.state.bytes_since_snap >= SNAP_EVERY_BYTES
        {
            self.write_snap(now, SnapWhy::Every)?;
        }
        Ok(true)
    }

    /// Records `ops`, each against the text the ones before it made (an editor's change as
    /// `pile_markdown::ChangeSet::iter_sequential` gives it): the path beside `record` that needs no
    /// diff and no copy of the whole text. A replacement is recorded as `record` records one, a
    /// delete then an insert. Fails with `ErrorKind::InvalidData`, recording nothing, when an op
    /// doesn't fit the current state (`steps`); a failed write leaves the state at the last record
    /// written. Returns false if nothing changed.
    pub fn record_ops(
        &mut self,
        ops: Vec<Op>,
        src: Src,
        t0: &Zoned,
        now: &Zoned,
    ) -> io::Result<bool> {
        if ops.iter().all(Op::is_empty) {
            return Ok(false);
        }
        // Checked whole before anything is written: applied to see that each fits, then taken back
        // out so the segment's first snap (`roll`) and each record see the state before them.
        let Some(steps) = steps(&mut self.state.text, ops) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "an edit doesn't fit the text it was made to",
            ));
        };
        undo(&mut self.state.text, &steps);
        self.roll(now, SnapWhy::Segment)?;
        let (t, t0) = (stamp(now), stamp(t0));
        for step in steps {
            let inserted = step.text.len();
            self.state
                .text
                .replace_range(step.from..step.to, &step.text);
            let record = Record::Edit {
                s: self.state.seq + 1,
                t: t.clone(),
                t0: t0.clone(),
                src,
                h: state_hash(&self.state.text),
                ops: vec![step],
            };
            if let Err(error) = self.write(&record) {
                if let Record::Edit { ops, .. } = &record {
                    undo_step(&mut self.state.text, &ops[0]);
                }
                return Err(error);
            }
            self.state.seq += 1;
            self.state.edits_since_snap += 1;
            self.state.bytes_since_snap += inserted;
        }
        if self.state.edits_since_snap >= SNAP_EVERY_EDITS
            || self.state.bytes_since_snap >= SNAP_EVERY_BYTES
        {
            self.write_snap(now, SnapWhy::Every)?;
        }
        Ok(true)
    }

    /// Records that the file at `path` now equals the current state.
    pub fn saved(&mut self, path: &Path, saved: Saved, by: By, now: &Zoned) -> io::Result<()> {
        self.roll(now, SnapWhy::Segment)?;
        let h = state_hash(&self.state.text);
        let record = Record::Save {
            s: self.state.seq,
            t: stamp(now),
            h: h.clone(),
            path: path.to_string_lossy().into_owned(),
            ino: saved.ino,
            mtime: saved.mtime.to_string(),
            by,
        };
        self.write(&record)?;
        self.state.saved = Some((self.state.seq, h));
        Ok(())
    }

    pub fn opened(&mut self, now: &Zoned) -> io::Result<()> {
        self.roll(now, SnapWhy::Segment)?;
        let record = Record::Open {
            s: self.state.seq,
            t: stamp(now),
            h: state_hash(&self.state.text),
        };
        self.write(&record)
    }

    pub fn closed(&mut self, now: &Zoned) -> io::Result<()> {
        self.roll(now, SnapWhy::Segment)?;
        let record = Record::Close {
            s: self.state.seq,
            t: stamp(now),
            h: state_hash(&self.state.text),
        };
        self.write(&record)
    }

    /// Records that other writers' edits were taken in: `ops` turn the current state into
    /// `next`, the text at version `v` (`Record::Merge`).
    pub fn merged(
        &mut self,
        v: Vec<LogId>,
        ops: Vec<Op>,
        next: &str,
        now: &Zoned,
    ) -> io::Result<()> {
        self.roll(now, SnapWhy::Segment)?;
        let record = Record::Merge {
            s: self.state.seq,
            t: stamp(now),
            v,
            h: state_hash(next),
            ops,
        };
        self.write(&record)?;
        if let Record::Merge { ops, .. } = &record {
            self.state.bytes_since_snap += ops.iter().map(|op| op.text.len()).sum::<usize>();
        }
        self.state.text.clear();
        self.state.text.push_str(next);
        Ok(())
    }

    /// Records that the file is now at `to`; pile last knew it at `from`.
    pub fn moved(&mut self, from: &Path, to: &Path, now: &Zoned) -> io::Result<()> {
        self.roll(now, SnapWhy::Segment)?;
        let record = Record::Move {
            s: self.state.seq,
            t: stamp(now),
            from: from.to_string_lossy().into_owned(),
            to: to.to_string_lossy().into_owned(),
        };
        self.write(&record)
    }

    /// Forces everything written so far to stable storage (`F_FULLFSYNC`), and a new segment's
    /// name in its folder.
    pub fn sync(&self) -> io::Result<()> {
        if let Some(segment) = &self.file {
            segment.file.full_sync()?;
            if self.unentered.swap(false, Ordering::Relaxed)
                && let Err(e) = disk::sync_dir(&self.dir)
            {
                self.unentered.store(true, Ordering::Relaxed);
                return Err(e);
            }
        }
        self.mark()
    }

    /// Leaves the marker another process's sync finds, if anything was written since the last.
    fn mark(&self) -> io::Result<()> {
        if self.unmarked.swap(false, Ordering::Relaxed)
            && let Err(e) = dirty::mark(self.private(), self.doc_id())
        {
            self.unmarked.store(true, Ordering::Relaxed);
            return Err(e);
        }
        Ok(())
    }
}

impl Drop for DocLog {
    fn drop(&mut self) {
        let _ = self.mark();
    }
}

// ---- reading history ------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Seq(u64),
    Time(Timestamp),
    /// Just after the record at this index of `history` (same order): exact even where records
    /// share a sequence number, as a merge does with the edit before it.
    Record(usize),
}

/// All verifiable records of what `writer` (this device) recorded of a document, oldest first,
/// including what it recorded before log v2. Damaged lines end their segment's reading; a
/// segment in a format this build can't read ends the whole reading there (`history_read`).
pub fn history(private: &Path, writer: &str, doc_id: &str) -> io::Result<Vec<Record>> {
    history_read(private, writer, doc_id).map(|(records, _)| records)
}

/// `history`, and whether it stopped at a segment in a format this build can't read.
pub fn history_read(
    private: &Path,
    writer: &str,
    doc_id: &str,
) -> io::Result<(Vec<Record>, bool)> {
    let (doc, dir) = doc_dirs(private, writer, doc_id);
    read_segments(writer_segments(&doc, &dir)?)
}

pub(crate) fn read_history(dir: &Path) -> io::Result<Vec<Record>> {
    read_segments(segments(dir)?).map(|(records, _)| records)
}

fn read_segments(paths: Vec<PathBuf>) -> io::Result<(Vec<Record>, bool)> {
    let mut out = Vec::new();
    for path in paths {
        let bytes = disk::read(&path)?;
        // What follows can't be read, and history after a gap means nothing.
        if format::of_segment(&bytes) > format::reads() {
            return Ok((out, true));
        }
        out.extend(scan(&bytes).records);
    }
    Ok((out, false))
}

/// The latest `save` at or before state `seq` in `paths` (segments, oldest first): what the file
/// was last saved as, for a segment written before opening snaps carried it (`sv`) that records
/// no `save` of its own. Without it, typing that reached the log after the day changed but not
/// the file would read as the file changed elsewhere. Stops at an opening snap that carries it.
fn last_save_in(paths: &[PathBuf], seq: u64) -> io::Result<Option<(u64, String)>> {
    for path in paths.iter().rev() {
        for record in scan(&disk::read(path)?).records.into_iter().rev() {
            match record {
                // A later state's save (a segment named for an earlier day can hold one, from
                // before the day only moved forward) says nothing about this state's file.
                Record::Save { s, h, .. } if s <= seq => return Ok(Some((s, h))),
                // A segment that says what came before it ends the search.
                Record::Snap {
                    s, sv: Some(sv), ..
                } if s <= seq => {
                    return Ok(sv.filter(|(saved, _)| *saved <= seq));
                }
                _ => {}
            }
        }
    }
    Ok(None)
}

/// Whether a document has a history folder (even one holding only set-aside segments).
pub fn has_history(private: &Path, doc_id: &str) -> bool {
    disk::try_exists(&private.join("log").join(doc_id)).unwrap_or(true)
}

/// Where pile last recorded a document's file and what it held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastSeen {
    /// The state hash of the latest `save`.
    pub h: String,
    /// The path named by the latest `save` or `move`.
    pub path: PathBuf,
}

/// Reads `writer`'s segments newest first until the latest `save`. `None` if nothing was ever
/// saved.
pub fn last_seen(private: &Path, writer: &str, doc_id: &str) -> io::Result<Option<LastSeen>> {
    let mut moved_to = None;
    let (doc, dir) = doc_dirs(private, writer, doc_id);
    for segment in writer_segments(&doc, &dir)?.into_iter().rev() {
        for record in scan(&disk::read(&segment)?).records.into_iter().rev() {
            match record {
                Record::Move { to, .. } => {
                    moved_to.get_or_insert(to);
                }
                Record::Save { h, path, .. } => {
                    let path = PathBuf::from(moved_to.unwrap_or(path));
                    return Ok(Some(LastSeen { h, path }));
                }
                _ => {}
            }
        }
    }
    Ok(None)
}

/// Moves a document's whole history (every writer's) to another id. Fails if `to` already has
/// history.
pub fn rename_history(private: &Path, from: &str, to: &str) -> io::Result<()> {
    let from = private.join("log").join(from);
    let to = private.join("log").join(to);
    if disk::try_exists(&to)? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists", to.display()),
        ));
    }
    disk::rename(&from, &to)?;
    disk::sync_dir(&private.join("log"))?;
    // Both ids' histories changed for sync: one is gone, the other new.
    for id in [&from, &to] {
        if let Some(id) = id.file_name().and_then(|n| n.to_str()) {
            dirty::touched(private, id)?;
        }
    }
    Ok(())
}

/// The document as `writer` had it at `target`: (sequence number, text). `None` if the target is
/// before any history.
pub fn state_at(
    private: &Path,
    writer: &str,
    doc_id: &str,
    target: Target,
) -> io::Result<Option<(u64, String)>> {
    let (doc, dir) = doc_dirs(private, writer, doc_id);
    let objects = private.join("objects");
    if let Target::Record(index) = target {
        let mut start = 0;
        for path in writer_segments(&doc, &dir)? {
            let records = scan(&disk::read(&path)?).records;
            if index < start + records.len() {
                let upto = &records[..=index - start];
                return Ok(replay(&objects, upto, |_| false).map(|(s, _)| (s.seq, s.text)));
            }
            start += records.len();
        }
        return Ok(None);
    }
    let after = |record: &Record| match target {
        Target::Seq(n) => record.seq() > n,
        Target::Time(at) => record.timestamp().is_none_or(|t| t > at),
        Target::Record(_) => unreachable!("handled above"),
    };
    let mut best = None;
    for path in writer_segments(&doc, &dir)? {
        let records = scan(&disk::read(&path)?).records;
        match records.first() {
            Some(first) if !after(first) => best = Some(records),
            _ => break,
        }
    }
    let Some(records) = best else {
        return Ok(None);
    };
    Ok(replay(&objects, &records, |r| after(r)).map(|(state, _)| (state.seq, state.text)))
}

/// What a writer's history of a document replays to (`replay_latest`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replayed {
    pub seq: u64,
    pub text: String,
    /// The latest `save`: (sequence number, state hash).
    pub saved: Option<(u64, String)>,
}

/// The latest state of `writer`'s history of a document, found as `DocLog::open` finds it (the
/// newest segment whose opening snap verifies, replayed up to the first record that doesn't), but
/// writing nothing: no torn tail is cut, nothing is set aside or moved, no snap is taken. For
/// `pile check`, which must leave the pile as it found it. `None` if no segment verifies; an
/// error, as opening would give, if the history holds a format this build can't read.
pub fn replay_latest(private: &Path, writer: &str, doc_id: &str) -> io::Result<Option<Replayed>> {
    let (doc, dir) = doc_dirs(private, writer, doc_id);
    let objects = private.join("objects");
    let paths = writer_segments(&doc, &dir)?;
    for path in &paths {
        if format::of_file(path)? > format::reads() {
            return Err(format::newer_error("This page's history"));
        }
    }
    for (i, path) in paths.iter().enumerate().rev() {
        let records = scan(&disk::read(path)?).records;
        let Some((mut state, _)) = replay(&objects, &records, |_| false) else {
            continue;
        };
        let says_saved = matches!(records.first(), Some(Record::Snap { sv: Some(_), .. }));
        if state.saved.is_none() && !says_saved {
            state.saved = last_save_in(&paths[..i], state.seq)?;
        }
        return Ok(Some(Replayed {
            seq: state.seq,
            text: state.text,
            saved: state.saved,
        }));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use segment::Sink;
    use std::fs;
    use std::io::Write;

    const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn day1(h: u32, m: u32) -> Zoned {
        at(&format!("2026-10-08T{h:02}:{m:02}:00[Asia/Kolkata]"))
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: usize) -> usize {
            (self.next() % n.max(1) as u64) as usize
        }
    }

    /// A random edit at character boundaries, including multi-byte text.
    fn mutate(rng: &mut Rng, text: &str) -> String {
        let bounds: Vec<usize> = text
            .char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .collect();
        let a = bounds[rng.below(bounds.len())];
        let b = bounds[rng.below(bounds.len())];
        let (from, to) = (a.min(b), a.max(b));
        let pieces = ["a", "pile ", "\n", "é", "日本", "🙂", "- [ ] ", ""];
        let mut out = text.to_owned();
        out.replace_range(from..to, pieces[rng.below(pieces.len())]);
        out
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        private: PathBuf,
        page: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join(".pile");
        let page = dir.path().join("days/2026-10-08.md");
        Fixture {
            private,
            page,
            _dir: dir,
        }
    }

    fn segment(f: &Fixture, day: &str) -> PathBuf {
        f.private.join("log/doc").join(W).join(format!("{day}.log"))
    }

    #[test]
    fn diff_then_apply_reproduces_the_target() {
        let mut rng = Rng(7);
        let mut text = String::from("Morning. 日本 🙂");
        for _ in 0..2_000 {
            let next = mutate(&mut rng, &text);
            let mut replayed = text.clone();
            if let Some(op) = diff(&text, &next) {
                assert!(apply(&mut replayed, &[op]));
            }
            assert_eq!(replayed, next);
            text = next;
        }
    }

    #[test]
    fn hash_chain_replays_every_recorded_state() {
        let f = fixture();
        let (mut log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        assert_eq!(recovery, Recovery::Fresh);
        let mut rng = Rng(42);
        let mut states = vec![(0, String::new())];
        let mut text = String::new();
        for _ in 0..500 {
            text = mutate(&mut rng, &text);
            if log
                .record(&text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap()
            {
                states.push((log.seq(), text.clone()));
            }
        }
        drop(log);
        for (seq, expected) in states {
            let (got_seq, got) = state_at(&f.private, W, "doc", Target::Seq(seq))
                .unwrap()
                .unwrap();
            assert_eq!((got_seq, got), (seq, expected));
        }
    }

    #[test]
    fn state_at_time_picks_the_last_edit_before_it() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("one", Src::Key, &day1(9, 10), &day1(9, 10))
            .unwrap();
        log.record("one two", Src::Key, &day1(11, 0), &day1(11, 0))
            .unwrap();
        let noon_minus = day1(10, 59).timestamp();
        assert_eq!(
            state_at(&f.private, W, "doc", Target::Time(noon_minus))
                .unwrap()
                .unwrap()
                .1,
            "one"
        );
        let before = day1(8, 0).timestamp();
        assert_eq!(
            state_at(&f.private, W, "doc", Target::Time(before)).unwrap(),
            None
        );
    }

    #[test]
    fn torn_tail_at_every_offset_recovers_the_previous_record() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("abc", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        log.record("abcdef", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log);
        let path = segment(&f, "2026-10-08");
        let full = fs::read(&path).unwrap();
        let last_start = full[..full.len() - 1]
            .iter()
            .rposition(|&b| b == b'\n')
            .unwrap()
            + 1;
        for cut in last_start..full.len() {
            fs::write(&path, &full[..cut]).unwrap();
            let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 3)).unwrap();
            assert_eq!(log.text(), "abc", "cut at {cut}");
            assert_eq!(
                fs::read(&path).unwrap(),
                &full[..last_start],
                "tail truncated at {cut}"
            );
        }
    }

    /// A line as the log writes one, from any JSON (records this build doesn't know included).
    fn raw_line(json: &str) -> Vec<u8> {
        let mut line = format!("{:08x} ", crc32c::crc32c(json.as_bytes())).into_bytes();
        line.extend_from_slice(json.as_bytes());
        line.push(b'\n');
        line
    }

    #[test]
    fn every_segment_starts_by_saying_its_format() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("one", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        let next_day = at("2026-10-09T09:00:00[Asia/Kolkata]");
        log.record("one two", Src::Key, &next_day, &next_day)
            .unwrap();
        drop(log);
        for day in ["2026-10-08", "2026-10-09"] {
            let bytes = fs::read(segment(&f, day)).unwrap();
            assert!(
                matches!(scan(&bytes).records.first(), Some(Record::Snap { f: Some(1), .. })),
                "{day}"
            );
            assert_eq!(format::of_segment(&bytes), 1);
        }
        // One from before formats were numbered says none, and is the first.
        let records = history(&f.private, W, "doc").unwrap();
        let mut old = Vec::new();
        for record in &records[..2] {
            let mut record = record.clone();
            if let Record::Snap { f, .. } = &mut record {
                *f = None;
            }
            old.extend(encode(&record));
        }
        assert_eq!(format::of_segment(&old), format::FIRST);
    }

    #[test]
    fn a_newer_format_in_its_own_log_opens_read_only_and_nothing_is_cut() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("written here", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        drop(log);
        let ours = fs::read(segment(&f, "2026-10-08")).unwrap();
        // The next day a newer pile wrote on this device (installed, then this one put back):
        // a segment in format 2, with records this build has never heard of, mid-file and last.
        let newer = segment(&f, "2026-10-09");
        let mut bytes = raw_line(
            r#"{"k":"snap","s":1,"t":"2026-10-09T03:30:00Z","obj":"b3:00","len":12,"why":"segment","f":2}"#,
        );
        bytes.extend(raw_line(r#"{"k":"mark","s":1,"at":[0,7]}"#));
        bytes.extend(raw_line(r#"{"k":"edit","s":2,"something":"new"}"#));
        bytes.extend(raw_line(r#"{"k":"mark","s":2}"#));
        fs::write(&newer, &bytes).unwrap();

        let later = at("2026-10-09T10:00:00[Asia/Kolkata]");
        let err = DocLog::open(&f.private, W, "doc", &f.page, &later)
            .err()
            .expect("refused");
        assert_eq!(err.kind(), io::ErrorKind::Unsupported, "{err}");
        assert!(err.to_string().contains("newer version of pile"), "{err}");
        // Nothing cut, set aside or written after it; the older day untouched.
        assert_eq!(fs::read(&newer).unwrap(), bytes);
        assert_eq!(fs::read(segment(&f, "2026-10-08")).unwrap(), ours);
        let dir = f.private.join("log/doc").join(W);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2, "no file set aside");
        assert!(
            DocLog::start(&f.private, W, "doc", &f.page, "x", None, &later).is_err(),
            "starting it over is refused the same way"
        );
        // Reading the history stops before what it can't read, and says so.
        let (records, stopped) = history_read(&f.private, W, "doc").unwrap();
        assert!(stopped);
        assert_eq!(records, scan(&ours).records);
    }

    #[test]
    fn a_newer_format_anywhere_in_its_own_log_opens_read_only_not_just_the_newest() {
        let f = fixture();
        // A newer pile wrote the first day; the next day's segment is in this build's format
        // (written by the newer pile too, before it agreed a newer one). This build mustn't go on
        // from the second as if the first were readable.
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("one", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        let next_day = at("2026-10-09T09:00:00[Asia/Kolkata]");
        log.record("one two", Src::Key, &next_day, &next_day)
            .unwrap();
        drop(log);
        let first = segment(&f, "2026-10-08");
        let bytes = fs::read(&first).unwrap();
        let end = bytes.iter().position(|&b| b == b'\n').unwrap();
        let mut snap: serde_json::Value = serde_json::from_slice(&bytes[9..end]).unwrap();
        snap["f"] = 2.into();
        let mut newer = raw_line(&snap.to_string());
        newer.extend(&bytes[end + 1..]);
        fs::write(&first, &newer).unwrap();
        let second = fs::read(segment(&f, "2026-10-09")).unwrap();

        let later = at("2026-10-09T10:00:00[Asia/Kolkata]");
        let err = DocLog::open(&f.private, W, "doc", &f.page, &later)
            .err()
            .expect("refused");
        assert_eq!(err.kind(), io::ErrorKind::Unsupported, "{err}");
        assert_eq!(fs::read(&first).unwrap(), newer);
        assert_eq!(fs::read(segment(&f, "2026-10-09")).unwrap(), second, "nothing written");
        // A build that reads it goes on as usual.
        let (log, _) = format::playing(2, 2, || {
            DocLog::open(&f.private, W, "doc", &f.page, &later).unwrap()
        });
        assert_eq!(log.text(), "one two");
    }

    #[test]
    fn an_edit_that_does_not_reproduce_its_hash_stops_replay_just_before_it() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        for text in ["a", "ab", "abc", "abcd"] {
            log.record(text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
        }
        drop(log);
        let path = segment(&f, "2026-10-08");
        let mut records = scan(&fs::read(&path).unwrap()).records;
        if let Record::Edit { ops, .. } = &mut records[3] {
            ops[0].text = "x".into(); // a well-formed, checksummed line whose edit is wrong
        }
        fs::write(&path, records.iter().flat_map(encode).collect::<Vec<u8>>()).unwrap();

        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 5)).unwrap();
        assert_eq!(log.text(), "ab");
        assert!(path.with_extension("log.damaged").exists());
    }

    #[test]
    fn mid_file_damage_is_set_aside_and_never_deleted() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        for text in ["a", "ab", "abc", "abcd"] {
            log.record(text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
        }
        drop(log);
        let path = segment(&f, "2026-10-08");
        let mut bytes = fs::read(&path).unwrap();
        let lines: Vec<usize> = bytes
            .iter()
            .enumerate()
            .filter(|(_, b)| **b == b'\n')
            .map(|(i, _)| i)
            .collect();
        bytes[lines[2] + 5] ^= 0x20; // corrupt the 4th line ("abc"), leaving "abcd" after it
        fs::write(&path, &bytes).unwrap();

        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 5)).unwrap();
        assert_eq!(log.text(), "ab");
        assert_eq!(fs::read(path.with_extension("log.damaged")).unwrap(), bytes);
        drop(log);
        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 6)).unwrap();
        assert_eq!(log.text(), "ab", "the fresh segment replays on its own");
    }

    fn save(log: &mut DocLog, path: &Path, now: &Zoned) {
        let saved = save::write_atomic(path, log.text().as_bytes()).unwrap();
        log.saved(path, saved, By::Pile, now).unwrap();
    }

    #[test]
    fn crash_between_log_and_file_write_recovers_the_typing() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("saved", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        log.record("saved and typed", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log); // crash: file still says "saved"

        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 3)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: Some(1) });
        assert_eq!(log.text(), "saved and typed");
    }

    /// A history on a simulated disk (`disk::sim`), where a power cut keeps only what was
    /// flushed: the private folder, the page, and the disk.
    fn on_sim() -> (disk::sim::Sim, PathBuf, PathBuf) {
        let sim = disk::sim::Sim::new();
        let private = sim.root().join(".pile");
        let page = sim.root().join("days/2026-10-08.md");
        (sim, private, page)
    }

    #[test]
    fn crash_between_rename_and_save_record_is_clean() {
        let (sim, private, page) = on_sim();
        let (mut log, _) = DocLog::open(&private, W, "doc", &page, &day1(9, 0)).unwrap();
        log.record("typed", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        log.sync().unwrap();
        save(&mut log, &page, &day1(9, 1));
        drop(log);
        sim.crash(); // the save record is lost

        let (log, recovery) = DocLog::open(&private, W, "doc", &page, &day1(9, 2)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
        assert_eq!(log.text(), "typed");
        assert_eq!(
            log.last_save().unwrap().1,
            state_hash("typed"),
            "the lost save record is made again"
        );
    }

    #[test]
    fn a_new_days_segment_keeps_what_was_flushed_into_it_through_a_power_cut() {
        let (sim, private, page) = on_sim();
        let segment = private.join("log/doc").join(W).join("2026-10-09.log");
        let (mut log, _) = DocLog::open(&private, W, "doc", &page, &day1(9, 0)).unwrap();
        log.record("day one", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        log.sync().unwrap();
        let day2 = at("2026-10-09T09:00[Asia/Kolkata]");
        log.record("day one, day two", Src::Key, &day2, &day2)
            .unwrap();
        assert!(disk::exists(&segment), "a new segment");
        log.sync().unwrap();
        drop(log);
        // Its name is lost too unless the flush also flushed its folder.
        sim.crash();

        let (log, _) = DocLog::open(&private, W, "doc", &page, &day2).unwrap();
        assert!(disk::exists(&segment));
        assert_eq!(log.text(), "day one, day two");
    }

    #[test]
    fn a_segment_whose_opening_snap_was_lost_is_set_aside_and_the_file_starts_the_history() {
        // A power cut kept the new segment's name but none of its bytes (`disk::sim` finds it).
        let f = fixture();
        fs::create_dir_all(f.page.parent().unwrap()).unwrap();
        fs::write(&f.page, "typed before\n").unwrap();
        let empty = segment(&f, "2026-10-08");
        fs::create_dir_all(empty.parent().unwrap()).unwrap();
        fs::write(&empty, b"").unwrap();

        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        assert_eq!(recovery, Recovery::Fresh, "not an empty text changed from outside");
        assert_eq!(log.text(), "typed before\n");
        let edits_from_outside = log
            .history()
            .unwrap()
            .into_iter()
            .filter(|r| matches!(r, Record::Edit { src: Src::Ext, .. }))
            .count();
        assert_eq!(edits_from_outside, 0);
        assert!(empty.with_extension("log.damaged").exists(), "set aside");
    }

    #[test]
    fn day_page_that_was_never_written_is_clean_or_unsaved() {
        let f = fixture();
        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        drop(log);
        let (mut log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 1)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
        log.record("first words", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log);
        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 3)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: None });
        assert_eq!(log.text(), "first words");
    }

    #[test]
    fn external_change_while_closed_is_folded_in() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("mine", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        drop(log);
        fs::write(&f.page, "mine, edited elsewhere").unwrap();

        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(10, 0)).unwrap();
        assert_eq!(recovery, Recovery::External);
        assert_eq!(log.text(), "mine, edited elsewhere");
        assert_eq!(
            log.last_save().unwrap().1,
            state_hash("mine, edited elsewhere")
        );
        drop(log);
        let (_, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(10, 1)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
    }

    #[test]
    fn external_change_with_unsaved_typing_keeps_both() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("mine", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        log.record("mine, unsaved", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log);
        fs::write(&f.page, "theirs").unwrap();

        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(10, 0)).unwrap();
        assert_eq!(recovery, Recovery::Both { unsaved_seq: 2 });
        assert_eq!(log.text(), "theirs");
        drop(log);
        let kept = state_at(&f.private, W, "doc", Target::Seq(2))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(kept, "mine, unsaved");
    }

    #[test]
    fn every_save_record_matches_the_bytes_written() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        let mut rng = Rng(3);
        let mut text = String::new();
        let mut written = Vec::new();
        for i in 0..200 {
            text = mutate(&mut rng, &text);
            log.record(&text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
            if i % 17 == 0 {
                save(&mut log, &f.page, &day1(9, 1));
                written.push((log.seq(), fs::read_to_string(&f.page).unwrap()));
            }
        }
        drop(log);
        for (seq, bytes) in written {
            assert_eq!(
                state_at(&f.private, W, "doc", Target::Seq(seq))
                    .unwrap()
                    .unwrap()
                    .1,
                bytes
            );
        }
    }

    #[test]
    fn segments_roll_daily_and_replay_independently() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(23, 58)).unwrap();
        log.record("late", Src::Key, &day1(23, 59), &day1(23, 59))
            .unwrap();
        let next_day = at("2026-10-09T00:01:00[Asia/Kolkata]");
        log.record("late, then early", Src::Key, &next_day, &next_day)
            .unwrap();
        drop(log);

        fs::remove_file(segment(&f, "2026-10-08")).unwrap();
        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &next_day).unwrap();
        assert_eq!(log.text(), "late, then early");
        assert_eq!(log.seq(), 2);
    }

    /// The names in this writer's history folder, sorted.
    fn segment_names(f: &Fixture) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(f.private.join("log/doc").join(W))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn typing_after_midnight_that_never_reached_the_file_is_recovered() {
        // Local midnight, wherever UTC's midnight falls; the day's first record either the
        // page being opened (a new segment holding no `save`) or the typing itself.
        for zone in ["Asia/Kolkata", "UTC", "America/Los_Angeles"] {
            for open_first in [true, false] {
                let f = fixture();
                let t = |s: &str| at(&format!("2026-10-{s}:00[{zone}]"));
                let (mut log, _) =
                    DocLog::open(&f.private, W, "doc", &f.page, &t("08T23:50")).unwrap();
                log.record("written", Src::Key, &t("08T23:51"), &t("08T23:51"))
                    .unwrap();
                save(&mut log, &f.page, &t("08T23:51"));
                drop(log);

                let (mut log, recovery) =
                    DocLog::open(&f.private, W, "doc", &f.page, &t("09T00:05")).unwrap();
                assert_eq!(recovery, Recovery::Clean, "{zone}");
                if open_first {
                    log.opened(&t("09T00:05")).unwrap();
                }
                log.record(
                    "written, then more",
                    Src::Key,
                    &t("09T00:06"),
                    &t("09T00:06"),
                )
                .unwrap();
                drop(log); // crash: the file still says "written"
                assert_eq!(segment_names(&f), ["2026-10-08.log", "2026-10-09.log"]);

                let (log, recovery) =
                    DocLog::open(&f.private, W, "doc", &f.page, &t("09T00:20")).unwrap();
                assert_eq!(
                    recovery,
                    Recovery::Unsaved { saved_seq: Some(1) },
                    "{zone} {open_first}"
                );
                assert_eq!(log.text(), "written, then more");
                assert_eq!(log.last_save(), Some((1, state_hash("written").as_str())));
            }
        }
    }

    #[test]
    fn each_segment_says_what_the_file_was_last_saved_as() {
        let f = fixture();
        let day =
            |d: u32, h: u32, m: u32| at(&format!("2026-10-{d:02}T{h:02}:{m:02}:00[Asia/Kolkata]"));
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day(8, 9, 0)).unwrap();
        log.record("written", Src::Key, &day(8, 9, 1), &day(8, 9, 1))
            .unwrap();
        save(&mut log, &f.page, &day(8, 9, 1));
        drop(log);
        // Only opened the next day: its segment records no `save`.
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day(9, 9, 0)).unwrap();
        log.opened(&day(9, 9, 0)).unwrap();
        drop(log);
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day(10, 9, 0)).unwrap();
        log.record(
            "written, then more",
            Src::Key,
            &day(10, 9, 1),
            &day(10, 9, 1),
        )
        .unwrap();
        drop(log); // crash: the file still says "written"

        let first_line = |name: &str| {
            let bytes = fs::read(segment(&f, name)).unwrap();
            String::from_utf8(bytes)
                .unwrap()
                .lines()
                .next()
                .unwrap()
                .to_owned()
        };
        assert!(first_line("2026-10-08").contains(r#""sv":null"#));
        let carried = format!(r#""sv":[1,"{}"]"#, state_hash("written"));
        assert!(first_line("2026-10-09").contains(&carried));
        assert!(first_line("2026-10-10").contains(&carried));

        // Reading the newest segment is enough: the ones before it can go.
        fs::remove_file(segment(&f, "2026-10-08")).unwrap();
        fs::remove_file(segment(&f, "2026-10-09")).unwrap();
        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day(10, 9, 5)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: Some(1) });
        assert_eq!(log.text(), "written, then more");
    }

    #[test]
    fn a_segment_from_before_snaps_said_what_was_saved_takes_it_from_the_ones_before() {
        let f = fixture();
        let objects = f.private.join("objects");
        let t = "2026-10-08T09:00:00.000+05:30".to_owned();
        let snap = |s: u64, text: &str| Record::Snap {
            s,
            t: t.clone(),
            obj: put_object(&objects, text).unwrap(),
            len: text.len(),
            why: SnapWhy::Segment,
            v: None,
            sv: None,
            f: None,
        };
        let edit = |s: u64, from: usize, text: &str, after: &str| Record::Edit {
            s,
            t: t.clone(),
            t0: t.clone(),
            src: Src::Key,
            ops: vec![Op::replace(from, from, text)],
            h: state_hash(after),
        };
        let saved = |s: u64, text: &str| Record::Save {
            s,
            t: t.clone(),
            h: state_hash(text),
            path: f.page.display().to_string(),
            ino: 0,
            mtime: t.clone(),
            by: By::Pile,
        };
        let write = |day: &str, records: &[Record]| {
            let path = segment(&f, day);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, records.iter().flat_map(encode).collect::<Vec<u8>>()).unwrap();
        };
        // As the day going back used to leave it: the segment named for the 8th holds states after
        // the newest segment's (the 9th's), saved at 3; the 7th saved state 1, as the file holds.
        write(
            "2026-10-07",
            &[snap(0, ""), edit(1, 0, "a", "a"), saved(1, "a")],
        );
        write("2026-10-09", &[snap(1, "a"), edit(2, 1, " b", "a b")]);
        write(
            "2026-10-08",
            &[snap(2, "a b"), edit(3, 3, " c", "a b c"), saved(3, "a b c")],
        );
        fs::create_dir_all(f.page.parent().unwrap()).unwrap();
        fs::write(&f.page, "a").unwrap();

        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: Some(1) });
        assert_eq!(log.text(), "a b");
        drop(log);

        // Without the segment holding that save, nothing is assumed: the typing is kept aside.
        fs::remove_file(segment(&f, "2026-10-07")).unwrap();
        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 1)).unwrap();
        assert_eq!(recovery, Recovery::Both { unsaved_seq: 2 });
        assert_eq!(log.text(), "a");
    }

    #[test]
    fn a_day_that_goes_back_keeps_writing_the_segment_it_is_in() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(23, 50)).unwrap();
        log.record("a", Src::Key, &day1(23, 51), &day1(23, 51))
            .unwrap();
        save(&mut log, &f.page, &day1(23, 51));
        // 19:00 UTC, then flying west: 19:30 UTC is still the 8th in London.
        let past_midnight = at("2026-10-09T00:30:00[Asia/Kolkata]");
        log.record("a b", Src::Key, &past_midnight, &past_midnight)
            .unwrap();
        save(&mut log, &f.page, &past_midnight);
        let west = at("2026-10-08T20:30:00[Europe/London]");
        assert!(west.timestamp() > past_midnight.timestamp() && west.date() < past_midnight.date());
        log.record("a b c", Src::Key, &west, &west).unwrap();
        drop(log); // crash: the file still says "a b"

        assert_eq!(
            segment_names(&f),
            ["2026-10-08.log", "2026-10-09.log"],
            "nothing set aside"
        );
        let (log, recovery) = DocLog::open(&f.private, W, "doc", &f.page, &west).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: Some(2) });
        assert_eq!(log.text(), "a b c");
        let seqs: Vec<u64> = history(&f.private, W, "doc")
            .unwrap()
            .iter()
            .map(Record::seq)
            .collect();
        assert!(seqs.is_sorted(), "history reads in order: {seqs:?}");
        assert_eq!(seqs.last(), Some(&3));
    }

    #[test]
    fn periodic_snaps_bound_replay() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        let mut text = String::new();
        for _ in 0..(SNAP_EVERY_EDITS + 5) {
            text.push('x');
            log.record(&text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
        }
        drop(log);
        let snaps = history(&f.private, W, "doc")
            .unwrap()
            .into_iter()
            .filter(|r| {
                matches!(
                    r,
                    Record::Snap {
                        why: SnapWhy::Every,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(snaps, 1);
        let (log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 2)).unwrap();
        assert_eq!(log.text(), text);
    }

    #[test]
    fn each_record_of_the_history_has_its_own_state_though_a_merge_shares_a_seq() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("mine", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        let theirs = Op {
            from: 4,
            to: 4,
            text: " theirs".into(),
            removed: None,
        };
        log.merged(
            vec![("other".into(), 1)],
            vec![theirs],
            "mine theirs",
            &day1(9, 2),
        )
        .unwrap();
        log.record("mine theirs, more", Src::Key, &day1(9, 3), &day1(9, 3))
            .unwrap();
        log.sync().unwrap();
        let records = history(&f.private, W, "doc").unwrap();
        let at = |kind: fn(&Record) -> bool, nth: usize| {
            let index = records
                .iter()
                .enumerate()
                .filter(|(_, r)| kind(r))
                .nth(nth)
                .unwrap()
                .0;
            state_at(&f.private, W, "doc", Target::Record(index))
                .unwrap()
                .unwrap()
                .1
        };
        let edit = |r: &Record| matches!(r, Record::Edit { .. });
        let merge = |r: &Record| matches!(r, Record::Merge { .. });
        assert_eq!(at(edit, 0), "mine");
        assert_eq!(at(merge, 0), "mine theirs");
        assert_eq!(at(edit, 1), "mine theirs, more");
        assert_eq!(
            state_at(&f.private, W, "doc", Target::Record(records.len())).unwrap(),
            None
        );
    }

    /// The edit records of a history, without when they were made.
    fn edits_of(f: &Fixture, doc: &str) -> Vec<(u64, Src, Vec<Op>, String)> {
        history(&f.private, W, doc)
            .unwrap()
            .into_iter()
            .filter_map(|r| match r {
                Record::Edit { s, src, ops, h, .. } => Some((s, src, ops, h)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn recording_a_diffs_op_records_what_recording_the_text_records() {
        let f = fixture();
        let t = day1(9, 1);
        let (mut by_text, _) = DocLog::open(&f.private, W, "text", &f.page, &t).unwrap();
        let (mut by_ops, _) = DocLog::open(&f.private, W, "ops", &f.page, &t).unwrap();
        let mut rng = Rng(9);
        let mut text = String::new();
        for _ in 0..500 {
            let next = mutate(&mut rng, &text);
            // As an editor sends it: what it removed isn't said.
            let ops: Vec<Op> = diff(&text, &next)
                .map(|op| Op::replace(op.from, op.to, op.text))
                .into_iter()
                .collect();
            let a = by_text.record(&next, Src::Key, &t, &t).unwrap();
            let b = by_ops.record_ops(ops, Src::Key, &t, &t).unwrap();
            assert_eq!(a, b);
            assert_eq!(by_ops.text(), next);
            text = next;
        }
        assert_eq!(edits_of(&f, "ops"), edits_of(&f, "text"));
    }

    #[test]
    fn several_ops_record_one_state_each_in_order() {
        let f = fixture();
        let t = day1(9, 1);
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &t).unwrap();
        log.record("hello world", Src::Key, &t, &t).unwrap();
        let start = log.seq();
        let ops = vec![
            Op::replace(0, 5, "HÉLLO"),
            Op::replace(12, 12, "!"),
            Op::replace(7, 8, ""),
        ];
        assert!(log.record_ops(ops, Src::Paste, &t, &t).unwrap());
        assert_eq!(log.text(), "HÉLLO orld!");
        // The replacement is a delete, then an insert.
        let expected = [" world", "HÉLLO world", "HÉLLO world!", "HÉLLO orld!"];
        assert_eq!(log.seq(), start + expected.len() as u64);
        for (n, text) in expected.iter().enumerate() {
            let (_, got) = state_at(&f.private, W, "doc", Target::Seq(start + 1 + n as u64))
                .unwrap()
                .unwrap();
            assert_eq!(&got, text);
        }
        let edits = edits_of(&f, "doc");
        let (_, src, ops, _) = &edits[start as usize];
        assert_eq!(*src, Src::Paste);
        assert_eq!(
            ops[0].removed.as_deref(),
            Some("hello"),
            "a delete carries what it removed"
        );
    }

    #[test]
    fn ops_that_do_not_fit_record_nothing() {
        let f = fixture();
        let t = day1(9, 1);
        let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &t).unwrap();
        log.record("日本", Src::Key, &t, &t).unwrap();
        let (seq, before) = (log.seq(), edits_of(&f, "doc"));
        for bad in [
            // The first fits; after it, the second falls inside 日.
            vec![Op::replace(0, 0, "a"), Op::replace(2, 2, "x")],
            vec![Op::replace(0, 7, "")],
            vec![Op::replace(3, 2, "")],
            vec![Op {
                from: 0,
                to: 3,
                text: "x".into(),
                removed: Some("本".into()),
            }],
        ] {
            let error = log.record_ops(bad, Src::Key, &t, &t).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!((log.seq(), log.text()), (seq, "日本"));
        }
        assert!(
            !log.record_ops(vec![Op::replace(1, 1, "")], Src::Key, &t, &t)
                .unwrap()
        );
        assert_eq!(edits_of(&f, "doc"), before);
    }

    /// A sink that takes `room` more bytes and then fails, and can refuse to be cut.
    struct Flaky {
        bytes: std::cell::RefCell<Vec<u8>>,
        room: usize,
        cuts: bool,
    }

    impl Write for Flaky {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::Error::other("disk full"));
            }
            let n = buf.len().min(self.room);
            self.room -= n;
            self.bytes.borrow_mut().extend_from_slice(&buf[..n]);
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Sink for Flaky {
        fn len(&self) -> io::Result<u64> {
            Ok(self.bytes.borrow().len() as u64)
        }

        fn set_len(&mut self, len: u64) -> io::Result<()> {
            if !self.cuts {
                return Err(io::Error::other("can't cut"));
            }
            self.bytes.borrow_mut().truncate(len as usize);
            Ok(())
        }

        fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
            Write::write_all(self, buf)
        }
    }

    #[test]
    fn a_record_that_fails_part_way_is_cut_back_off_before_the_next() {
        let line = |s: u64| {
            encode(&Record::Open {
                s,
                t: "2026-10-08T03:30:00Z".into(),
                h: state_hash(""),
            })
        };
        let mut segment = Segment::new(Flaky {
            bytes: Default::default(),
            room: usize::MAX,
            cuts: true,
        });
        segment.append(&line(1)).unwrap();
        // Part of the second goes in, then the disk fails: it's cut back off at once.
        segment.file.room = 10;
        segment.append(&line(2)).unwrap_err();
        assert_eq!(*segment.file.bytes.borrow(), line(1));
        // When cutting fails too, the torn part goes before the next line.
        segment.file.room = 10;
        segment.file.cuts = false;
        segment.append(&line(3)).unwrap_err();
        assert_eq!(segment.file.bytes.borrow().len(), line(1).len() + 10);
        segment.file.room = usize::MAX;
        segment.file.cuts = true;
        segment.append(&line(4)).unwrap();
        let records = scan(&segment.file.bytes.borrow()).records;
        assert_eq!(records.iter().map(Record::seq).collect::<Vec<_>>(), [1, 4]);
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]

        /// What `lines::cut` trusts of replay, as `DocLog::load` calls it: it applies the opening
        /// snap and at most every record, or returns `None`. On a real segment with records
        /// removed, added (any record), replaced and repeated.
        #[test]
        fn replay_applies_some_records(
            seed in 1u64..,
            changes in proptest::collection::vec(
                (0usize..64, 0u8..4, lines::tests::record()),
                0..6,
            ),
        ) {
            let f = fixture();
            let (mut log, _) = DocLog::open(&f.private, W, "doc", &f.page, &day1(9, 0)).unwrap();
            let mut rng = Rng(seed);
            let mut text = String::new();
            for m in 1..12 {
                text = mutate(&mut rng, &text);
                log.record(&text, Src::Key, &day1(9, m), &day1(9, m)).unwrap();
                if m % 4 == 0 {
                    save(&mut log, &f.page, &day1(9, m));
                }
            }
            drop(log);
            let mut records = scan(&fs::read(segment(&f, "2026-10-08")).unwrap()).records;
            for (at, kind, other) in changes {
                let at = at % (records.len() + 1);
                match kind {
                    0 if at < records.len() => {
                        records.remove(at);
                    }
                    1 => records.insert(at, other),
                    2 if at < records.len() => records[at] = other,
                    3 if at < records.len() => records.insert(at, records[at].clone()),
                    _ => {}
                }
            }
            if let Some((_, applied)) = replay(&f.private.join("objects"), &records, |_| false) {
                proptest::prop_assert!(1 <= applied && applied <= records.len());
            }
        }
    }
}
