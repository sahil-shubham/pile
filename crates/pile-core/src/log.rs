//! The edit log: a write-ahead, append-only history that can rebuild a document at any moment.
//! Format and rules: `docs/PLAN-v0-edit-log.md`.
//!
//! Layout under the private folder (`~/Pile/.pile`):
//! - `log/<doc-id>/<YYYY-MM-DD>.log`: one segment per document per local day; each starts with a `snap`.
//! - `objects/<2 hex>/<62 hex>`: snapshot contents, addressed by BLAKE3.
//!
//! Each line is `<crc32c as 8 hex> <json>\n`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use serde::{Deserialize, Serialize};

use crate::save::{self, Saved};
use crate::time::stamp;

/// Replace UTF-8 byte range `from..to` with the text.
pub type Op = (usize, usize, String);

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
    },
    Edit {
        s: u64,
        t: String,
        t0: String,
        src: Src,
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

impl Record {
    pub fn seq(&self) -> u64 {
        match self {
            Record::Snap { s, .. }
            | Record::Edit { s, .. }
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

/// The single replacement turning `old` into `new`, or `None` if they're equal. Ranges fall on
/// character boundaries.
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
    Some((
        prefix,
        a.len() - suffix,
        new[prefix..b.len() - suffix].to_owned(),
    ))
}

/// Applies ops in order. Returns false (leaving `text` partly edited) on an out-of-range or
/// non-boundary offset.
#[must_use]
pub fn apply(text: &mut String, ops: &[Op]) -> bool {
    for (from, to, insert) in ops {
        let ok = from <= to
            && *to <= text.len()
            && text.is_char_boundary(*from)
            && text.is_char_boundary(*to);
        if !ok {
            return false;
        }
        text.replace_range(*from..*to, insert);
    }
    true
}

// ---- line encoding --------------------------------------------------------------------------

fn encode(record: &Record) -> Vec<u8> {
    let json = serde_json::to_vec(record).expect("records always serialize");
    let mut line = format!("{:08x} ", crc32c::crc32c(&json)).into_bytes();
    line.extend_from_slice(&json);
    line.push(b'\n');
    line
}

fn decode(line: &[u8]) -> Option<Record> {
    if line.len() < 10 || line[8] != b' ' {
        return None;
    }
    let crc = u32::from_str_radix(std::str::from_utf8(&line[..8]).ok()?, 16).ok()?;
    let json = &line[9..];
    (crc32c::crc32c(json) == crc).then(|| serde_json::from_slice(json).ok())?
}

#[derive(Debug, PartialEq, Eq)]
enum Damage {
    None,
    /// The last line is incomplete or corrupt: an interrupted append.
    TornTail,
    /// A bad line with more data after it.
    Mid,
}

struct Scan {
    records: Vec<Record>,
    /// Byte length of the valid prefix.
    good_len: usize,
    damage: Damage,
}

fn scan(bytes: &[u8]) -> Scan {
    let mut records = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let end = bytes[offset..]
            .iter()
            .position(|&b| b == b'\n')
            .map(|i| offset + i);
        let decoded = end.and_then(|end| decode(&bytes[offset..end]));
        match (end, decoded) {
            (Some(end), Some(record)) => {
                records.push(record);
                offset = end + 1;
            }
            (end, _) => {
                let is_last = end.is_none_or(|end| end + 1 >= bytes.len());
                let damage = if is_last {
                    Damage::TornTail
                } else {
                    Damage::Mid
                };
                return Scan {
                    records,
                    good_len: offset,
                    damage,
                };
            }
        }
    }
    Scan {
        records,
        good_len: offset,
        damage: Damage::None,
    }
}

// ---- objects --------------------------------------------------------------------------------

fn object_path(objects: &Path, obj: &str) -> Option<PathBuf> {
    let hex = obj.strip_prefix("b3:")?;
    (hex.len() == 64).then(|| objects.join(&hex[..2]).join(&hex[2..]))
}

fn put_object(objects: &Path, text: &str) -> io::Result<String> {
    let obj = format!("b3:{}", blake3::hash(text.as_bytes()).to_hex());
    let path = object_path(objects, &obj).expect("well-formed object id");
    if !path.exists() {
        save::write_atomic(&path, text.as_bytes())?;
    }
    Ok(obj)
}

fn get_object(objects: &Path, obj: &str, len: usize) -> Option<String> {
    let bytes = fs::read(object_path(objects, obj)?).ok()?;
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
            Record::Snap { s, obj, len, .. } => match get_object(objects, obj, *len) {
                Some(text) if i == 0 => {
                    state.seq = *s;
                    state.text = text;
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
                    state.bytes_since_snap += ops.iter().map(|(_, _, t)| t.len()).sum::<usize>();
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

/// Segment files, oldest first.
fn segments(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut out: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| segment_date(p).is_some())
            .collect(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    out.sort();
    Ok(out)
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
        if !target.exists() {
            return fs::rename(path, target);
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
    file: Option<File>,
    segment: Option<Date>,
    state: State,
}

impl DocLog {
    fn paths(private: &Path, doc_id: &str) -> (PathBuf, PathBuf) {
        (private.join("log").join(doc_id), private.join("objects"))
    }

    /// Opens a document's history and reconciles it with the file at `path` (absent is allowed:
    /// a day page before its first keystroke).
    pub fn open(
        private: &Path,
        doc_id: &str,
        path: &Path,
        now: &Zoned,
    ) -> io::Result<(DocLog, Recovery)> {
        let file_text = match fs::read(path) {
            Ok(bytes) => Some(
                String::from_utf8(bytes)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8"))?,
            ),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let (dir, objects) = Self::paths(private, doc_id);

        let Some(mut log) = Self::load(&dir, &objects, now)? else {
            let mut log = DocLog {
                dir,
                objects,
                file: None,
                segment: None,
                state: State::default(),
            };
            log.state.text = file_text.clone().unwrap_or_default();
            log.snap(SnapWhy::First, now)?;
            if file_text.is_some() {
                log.saved(path, save::stat(path)?, By::Ext, now)?;
            }
            return Ok((log, Recovery::Fresh));
        };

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
            Some(f) if state_hash(&f) == l_hash => Recovery::Clean,
            Some(f) => {
                let f_hash = state_hash(&f);
                if log.state.saved.as_ref().is_some_and(|(_, h)| *h == f_hash) {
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

    /// Loads the newest usable segment. Truncates a torn tail; sets aside mid-file damage and
    /// continues from the last verified state in a fresh segment.
    fn load(dir: &Path, objects: &Path, now: &Zoned) -> io::Result<Option<DocLog>> {
        for path in segments(dir)?.into_iter().rev() {
            let bytes = fs::read(&path)?;
            let scan = scan(&bytes);
            let Some((state, applied)) = replay(objects, &scan.records, |_| false) else {
                set_aside(&path)?;
                continue;
            };
            let mut log = DocLog {
                dir: dir.to_owned(),
                objects: objects.to_owned(),
                file: None,
                segment: None,
                state,
            };
            if scan.damage == Damage::Mid || applied < scan.records.len() {
                set_aside(&path)?;
                log.snap(SnapWhy::Damaged, now)?;
            } else {
                let file = OpenOptions::new().append(true).open(&path)?;
                if scan.damage == Damage::TornTail {
                    file.set_len(scan.good_len as u64)?;
                }
                log.file = Some(file);
                log.segment = segment_date(&path);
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

    /// The folder holding this document's history.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    fn write(&mut self, record: &Record) -> io::Result<()> {
        let line = encode(record);
        self.file
            .as_mut()
            .expect("segment is open")
            .write_all(&line)
    }

    /// Opens today's segment if the current one is from another day (or none is open), starting it
    /// with a snap of the current state.
    fn roll(&mut self, now: &Zoned, why: SnapWhy) -> io::Result<()> {
        let today = now.date();
        if self.segment == Some(today) {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{today}.log"));
        if path.exists() {
            set_aside(&path)?;
        }
        self.file = Some(
            OpenOptions::new()
                .create_new(true)
                .append(true)
                .open(&path)?,
        );
        self.segment = Some(today);
        self.write_snap(now, why)
    }

    fn write_snap(&mut self, now: &Zoned, why: SnapWhy) -> io::Result<()> {
        let obj = put_object(&self.objects, &self.state.text)?;
        let record = Record::Snap {
            s: self.state.seq,
            t: stamp(now),
            obj,
            len: self.state.text.len(),
            why,
        };
        self.write(&record)?;
        self.state.edits_since_snap = 0;
        self.state.bytes_since_snap = 0;
        Ok(())
    }

    /// Records a full copy of the current state.
    pub fn snap(&mut self, why: SnapWhy, now: &Zoned) -> io::Result<()> {
        if self.segment != Some(now.date()) {
            return self.roll(now, why);
        }
        self.write_snap(now, why)
    }

    /// Records the change from the current state to `next`. `t0` is when the batch began.
    /// Returns false if nothing changed.
    pub fn record(&mut self, next: &str, src: Src, t0: &Zoned, now: &Zoned) -> io::Result<bool> {
        let Some(op) = diff(&self.state.text, next) else {
            return Ok(false);
        };
        self.roll(now, SnapWhy::Segment)?;
        let inserted = op.2.len();
        let record = Record::Edit {
            s: self.state.seq + 1,
            t: stamp(now),
            t0: stamp(t0),
            src,
            ops: vec![op],
            h: state_hash(next),
        };
        self.write(&record)?;
        self.state.seq += 1;
        self.state.text.clear();
        self.state.text.push_str(next);
        self.state.edits_since_snap += 1;
        self.state.bytes_since_snap += inserted;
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

    /// Forces everything written so far to stable storage (`F_FULLFSYNC`).
    pub fn sync(&self) -> io::Result<()> {
        match &self.file {
            Some(file) => save::full_sync(file),
            None => Ok(()),
        }
    }
}

// ---- reading history ------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub enum Target {
    Seq(u64),
    Time(Timestamp),
}

/// All verifiable records of a document, oldest first. Damaged lines end their segment's reading.
pub fn history(private: &Path, doc_id: &str) -> io::Result<Vec<Record>> {
    read_history(&DocLog::paths(private, doc_id).0)
}

pub(crate) fn read_history(dir: &Path) -> io::Result<Vec<Record>> {
    let mut out = Vec::new();
    for path in segments(dir)? {
        out.extend(scan(&fs::read(path)?).records);
    }
    Ok(out)
}

/// Whether a document has a history folder (even one holding only set-aside segments).
pub fn has_history(private: &Path, doc_id: &str) -> bool {
    DocLog::paths(private, doc_id)
        .0
        .try_exists()
        .unwrap_or(true)
}

/// Where pile last recorded a document's file and what it held.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastSeen {
    /// The state hash of the latest `save`.
    pub h: String,
    /// The path named by the latest `save` or `move`.
    pub path: PathBuf,
}

/// Reads segments newest first until the latest `save`. `None` if nothing was ever saved.
pub fn last_seen(private: &Path, doc_id: &str) -> io::Result<Option<LastSeen>> {
    let mut moved_to = None;
    for segment in segments(&DocLog::paths(private, doc_id).0)?
        .into_iter()
        .rev()
    {
        for record in scan(&fs::read(&segment)?).records.into_iter().rev() {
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

/// Moves a document's whole history to another id. Fails if `to` already has history.
pub fn rename_history(private: &Path, from: &str, to: &str) -> io::Result<()> {
    let (from, _) = DocLog::paths(private, from);
    let (to, _) = DocLog::paths(private, to);
    if to.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} exists", to.display()),
        ));
    }
    fs::rename(&from, &to)?;
    File::open(private.join("log"))?.sync_all()
}

/// The document as it was at `target`: (sequence number, text). `None` if the target is before
/// any history.
pub fn state_at(private: &Path, doc_id: &str, target: Target) -> io::Result<Option<(u64, String)>> {
    let (dir, objects) = DocLog::paths(private, doc_id);
    let after = |record: &Record| match target {
        Target::Seq(n) => record.seq() > n,
        Target::Time(at) => record.timestamp().is_none_or(|t| t > at),
    };
    let mut best = None;
    for path in segments(&dir)? {
        let records = scan(&fs::read(&path)?).records;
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

#[cfg(test)]
mod tests {
    use super::*;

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
        f.private.join("log/doc").join(format!("{day}.log"))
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
        let (mut log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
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
            let (got_seq, got) = state_at(&f.private, "doc", Target::Seq(seq))
                .unwrap()
                .unwrap();
            assert_eq!((got_seq, got), (seq, expected));
        }
    }

    #[test]
    fn state_at_time_picks_the_last_edit_before_it() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("one", Src::Key, &day1(9, 10), &day1(9, 10))
            .unwrap();
        log.record("one two", Src::Key, &day1(11, 0), &day1(11, 0))
            .unwrap();
        let noon_minus = day1(10, 59).timestamp();
        assert_eq!(
            state_at(&f.private, "doc", Target::Time(noon_minus))
                .unwrap()
                .unwrap()
                .1,
            "one"
        );
        let before = day1(8, 0).timestamp();
        assert_eq!(
            state_at(&f.private, "doc", Target::Time(before)).unwrap(),
            None
        );
    }

    #[test]
    fn torn_tail_at_every_offset_recovers_the_previous_record() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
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
            let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 3)).unwrap();
            assert_eq!(log.text(), "abc", "cut at {cut}");
            assert_eq!(
                fs::read(&path).unwrap(),
                &full[..last_start],
                "tail truncated at {cut}"
            );
        }
    }

    #[test]
    fn an_edit_that_does_not_reproduce_its_hash_stops_replay_just_before_it() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        for text in ["a", "ab", "abc", "abcd"] {
            log.record(text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
        }
        drop(log);
        let path = segment(&f, "2026-10-08");
        let mut records = scan(&fs::read(&path).unwrap()).records;
        if let Record::Edit { ops, .. } = &mut records[3] {
            ops[0].2 = "x".into(); // a well-formed, checksummed line whose edit is wrong
        }
        fs::write(&path, records.iter().flat_map(encode).collect::<Vec<u8>>()).unwrap();

        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 5)).unwrap();
        assert_eq!(log.text(), "ab");
        assert!(path.with_extension("log.damaged").exists());
    }

    #[test]
    fn mid_file_damage_is_set_aside_and_never_deleted() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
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

        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 5)).unwrap();
        assert_eq!(log.text(), "ab");
        assert_eq!(fs::read(path.with_extension("log.damaged")).unwrap(), bytes);
        drop(log);
        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 6)).unwrap();
        assert_eq!(log.text(), "ab", "the fresh segment replays on its own");
    }

    fn save(log: &mut DocLog, path: &Path, now: &Zoned) {
        let saved = save::write_atomic(path, log.text().as_bytes()).unwrap();
        log.saved(path, saved, By::Pile, now).unwrap();
    }

    #[test]
    fn crash_between_log_and_file_write_recovers_the_typing() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("saved", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        log.record("saved and typed", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log); // crash: file still says "saved"

        let (log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 3)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: Some(1) });
        assert_eq!(log.text(), "saved and typed");
    }

    #[test]
    fn crash_between_rename_and_save_record_is_clean() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("typed", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save::write_atomic(&f.page, b"typed").unwrap();
        drop(log); // crash before the save record

        let (_, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 2)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
    }

    #[test]
    fn day_page_that_was_never_written_is_clean_or_unsaved() {
        let f = fixture();
        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        drop(log);
        let (mut log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 1)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
        log.record("first words", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log);
        let (log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 3)).unwrap();
        assert_eq!(recovery, Recovery::Unsaved { saved_seq: None });
        assert_eq!(log.text(), "first words");
    }

    #[test]
    fn external_change_while_closed_is_folded_in() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("mine", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        drop(log);
        fs::write(&f.page, "mine, edited elsewhere").unwrap();

        let (log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(10, 0)).unwrap();
        assert_eq!(recovery, Recovery::External);
        assert_eq!(log.text(), "mine, edited elsewhere");
        assert_eq!(
            log.last_save().unwrap().1,
            state_hash("mine, edited elsewhere")
        );
        drop(log);
        let (_, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(10, 1)).unwrap();
        assert_eq!(recovery, Recovery::Clean);
    }

    #[test]
    fn external_change_with_unsaved_typing_keeps_both() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        log.record("mine", Src::Key, &day1(9, 1), &day1(9, 1))
            .unwrap();
        save(&mut log, &f.page, &day1(9, 1));
        log.record("mine, unsaved", Src::Key, &day1(9, 2), &day1(9, 2))
            .unwrap();
        drop(log);
        fs::write(&f.page, "theirs").unwrap();

        let (log, recovery) = DocLog::open(&f.private, "doc", &f.page, &day1(10, 0)).unwrap();
        assert_eq!(recovery, Recovery::Both { unsaved_seq: 2 });
        assert_eq!(log.text(), "theirs");
        drop(log);
        let kept = state_at(&f.private, "doc", Target::Seq(2))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(kept, "mine, unsaved");
    }

    #[test]
    fn every_save_record_matches_the_bytes_written() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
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
                state_at(&f.private, "doc", Target::Seq(seq))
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
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(23, 58)).unwrap();
        log.record("late", Src::Key, &day1(23, 59), &day1(23, 59))
            .unwrap();
        let next_day = at("2026-10-09T00:01:00[Asia/Kolkata]");
        log.record("late, then early", Src::Key, &next_day, &next_day)
            .unwrap();
        drop(log);

        fs::remove_file(segment(&f, "2026-10-08")).unwrap();
        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &next_day).unwrap();
        assert_eq!(log.text(), "late, then early");
        assert_eq!(log.seq(), 2);
    }

    #[test]
    fn periodic_snaps_bound_replay() {
        let f = fixture();
        let (mut log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 0)).unwrap();
        let mut text = String::new();
        for _ in 0..(SNAP_EVERY_EDITS + 5) {
            text.push('x');
            log.record(&text, Src::Key, &day1(9, 1), &day1(9, 1))
                .unwrap();
        }
        drop(log);
        let snaps = history(&f.private, "doc")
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
        let (log, _) = DocLog::open(&f.private, "doc", &f.page, &day1(9, 2)).unwrap();
        assert_eq!(log.text(), text);
    }
}
