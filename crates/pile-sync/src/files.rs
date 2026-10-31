//! Files: images, PDFs and everything else in the pile that isn't a page (`docs/PLAN-sync.md`,
//! "Files"). A page travels as its history; any other file travels as itself:
//!
//! - **Parts**: its bytes cut into `PART`-sized pieces, each sealed under the logical name
//!   `f/<BLAKE3 of the part>` and written once at `o/<keyed hash of that name>`: the objects
//!   prefix, which pile's bucket lock covers and pile's server takes only as write-once.
//! - **Records**: each device's manifest names, per path, its latest record there (`Record`):
//!   the content (whole-file hash, size, modification time, parts) or a delete carrying what it
//!   removed, and `v`, what it came after (per device, the number of that device's record at the
//!   path this device's copy held).
//! - **What a path holds** (`decide`): the records nobody's supersedes; the same content counts
//!   once; an edit wins over a delete; two contents are a conflict, the later saved keeping the
//!   path and each other going beside it as `name (from <device>).ext`, recorded by whichever
//!   device finds it.
//!
//! This device's view of every path is kept in `.pile/sync/<writer>.<key>.files.json` (`Index`),
//! changed only under its lock file, so a sync and a fetch for a page (`fetch`) can run side by
//! side. Which parts are in the bucket is noted as they land (`<writer>.<key>.parts`), so an
//! interrupted upload resumes where it was.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use pile_core::PileDir;
use serde::{Deserialize, Serialize};

use crate::{Keys, Manifest, Report, Store, is_hex, is_markdown, safe_relative, state_tag};

/// The size of a part: what a slow phone uplink sends well inside a minute, and what a broken
/// upload costs to send again (`docs/research/server-cpu.md` §7 item 4).
pub const PART: u64 = 4 << 20;
/// The iPhone's cap: what it fetched, kept up to this, the least recently shown let go first.
pub const PHONE_CAP: u64 = 500 << 20;
/// Bounds on what a manifest may claim of files, far past any real pile.
pub(crate) const MAX_FILES: usize = 1 << 20;
const MAX_PARTS: usize = 1 << 16;
const MAX_VERSIONS: usize = 1 << 10;
/// How often a file being shown is noted as shown (`shown`).
const SHOWN_EVERY: i64 = 60 * 60;
/// Rounds of recording conflicts in one pull: an aside copy can land where another file is,
/// which is a conflict again; each round goes one name further.
const ROUNDS: usize = 8;
/// Files placed per batch of a pull: their parts fetched together, then put in place under one
/// lock of the index.
const BATCH_FILES: usize = 32;
const BATCH_BYTES: u64 = 64 << 20;

/// What a device keeps of the files other devices have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Every file: a pull brings them (the Mac).
    Everything,
    /// Only what a page shows, fetched then (`fetch`), kept up to `cap` bytes (the iPhone).
    OnView { cap: u64 },
}

/// What a file holds.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Content {
    /// BLAKE3 of the whole file, in hex; empty: nothing (a delete of what this device never had).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub h: String,
    /// Its size.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub n: u64,
    /// Its modification time (Unix seconds), as it was saved.
    #[serde(default, skip_serializing_if = "is_zero_i")]
    pub m: i64,
    /// Its parts in order: BLAKE3 in hex and length, every one `PART` long but the last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub p: Vec<(String, u64)>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

fn is_zero_i(n: &i64) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One device's latest version of the file at a path, as its manifest gives it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    /// This device's count of file versions: unique among its records, higher for later ones.
    pub s: u64,
    /// When it was saved (Unix seconds): which of two concurrent versions keeps the path.
    pub t: i64,
    /// What it came after: per device, the number of its record at this path that this
    /// device's copy held (never this record's own number).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub v: BTreeMap<String, u64>,
    /// A delete: `c` is what it removed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub gone: bool,
    #[serde(flatten)]
    pub c: Content,
}

/// Whether `a` (by writer `a.0`) came after `b`: a later record of the same device's, or one
/// whose copy held `b` or something after it.
fn supersedes(a: (&str, &Record), b: (&str, &Record)) -> bool {
    (a.0 == b.0 && a.1.s > b.1.s) || a.1.v.get(b.0).is_some_and(|&s| s >= b.1.s)
}

/// `into` with every version `from` came after.
fn join(into: &mut BTreeMap<String, u64>, from: &BTreeMap<String, u64>) {
    for (w, &s) in from {
        bump(into, w, s);
    }
}

fn bump(into: &mut BTreeMap<String, u64>, w: &str, s: u64) {
    let at = into.entry(w.to_owned()).or_default();
    *at = (*at).max(s);
}

/// What a path holds.
#[derive(Debug, PartialEq)]
pub(crate) enum Holds<'a> {
    /// No file: no record, or only deletes.
    Nothing,
    /// One content (an edit over any delete made without seeing it).
    Content(&'a str, &'a Record),
    /// Two or more contents nobody saw together: the later saved keeps the path, the others go
    /// beside it.
    Conflict {
        keep: (&'a str, &'a Record),
        aside: Vec<(&'a str, &'a Record)>,
    },
}

/// What a path holds, from every device's record at it (`(writer, record)`, one per writer), and
/// every version they came after with their own (what a copy that takes it in has seen).
pub(crate) fn decide<'a>(records: &[(&'a str, &'a Record)]) -> (Holds<'a>, BTreeMap<String, u64>) {
    let mut seen = BTreeMap::new();
    for &(w, r) in records {
        join(&mut seen, &r.v);
        bump(&mut seen, w, r.s);
    }
    // The heads, one per content: the latest saved of each.
    let mut contents: BTreeMap<&str, (&str, &Record)> = BTreeMap::new();
    for &(w, r) in records {
        if r.gone || records.iter().any(|&(w2, r2)| supersedes((w2, r2), (w, r))) {
            continue;
        }
        let best = contents.entry(r.c.h.as_str()).or_insert((w, r));
        if (r.t, w) > (best.1.t, best.0) {
            *best = (w, r);
        }
    }
    let mut heads: Vec<(&str, &Record)> = contents.into_values().collect();
    heads.sort_by(|a, b| (b.1.t, b.0).cmp(&(a.1.t, a.0)));
    let holds = match heads.len() {
        0 => Holds::Nothing,
        1 => Holds::Content(heads[0].0, heads[0].1),
        _ => {
            let keep = heads.remove(0);
            Holds::Conflict { keep, aside: heads }
        }
    };
    (holds, seen)
}

/// `path` beside itself as `name (from <device>).ext`.
pub(crate) fn aside(path: &str, device: &str) -> String {
    let (dir, file) = match path.rsplit_once('/') {
        Some((dir, file)) => (Some(dir), file),
        None => (None, path),
    };
    let (stem, ext) = match file.rfind('.') {
        Some(i) if i > 0 => file.split_at(i),
        _ => (file, ""),
    };
    let device: String = device
        .chars()
        .map(|c| if c == '/' || c.is_control() { ' ' } else { c })
        .collect();
    let device = device.trim().trim_start_matches('.').trim();
    let device = if device.is_empty() { "another device" } else { device };
    // A file name is at most 255 bytes: the device's name kept short, the stem cut to fit.
    let device = pile_core::save::truncate_bytes(device, 64).trim_end();
    let room = 255usize.saturating_sub(" (from )".len() + device.len() + ext.len());
    let stem = pile_core::save::truncate_bytes(stem, room);
    let name = format!("{stem} (from {device}){ext}");
    match dir {
        Some(dir) => format!("{dir}/{name}"),
        None => name,
    }
}

/// Whether a manifest's records are ones a device could make: paths of files in the pile (never
/// a page, nothing hidden), numbers that make sense, parts that tile the file.
pub(crate) fn validate(writer: &str, files: &BTreeMap<String, Record>) -> Result<(), &'static str> {
    if files.len() > MAX_FILES {
        return Err("it names too many files");
    }
    for (path, r) in files {
        if path.len() > crate::MAX_TEXT || !safe_relative(path) || is_markdown(Path::new(path)) {
            return Err("a file's path isn't one");
        }
        if r.s == 0 || r.v.len() > MAX_VERSIONS || r.v.get(writer).is_some_and(|&s| s >= r.s) {
            return Err("a file's version doesn't make sense");
        }
        if r.v.iter().any(|(w, &s)| s == 0 || !pile_core::device::is_writer(w)) {
            return Err("a file's version names no device's");
        }
        let c = &r.c;
        if c.h.is_empty() {
            if !r.gone || c.n != 0 || !c.p.is_empty() {
                return Err("a file has no content");
            }
            continue;
        }
        if !is_hex(&c.h, 64) || c.p.len() > MAX_PARTS {
            return Err("a file's content isn't one");
        }
        let mut total: u64 = 0;
        for (i, (hash, len)) in c.p.iter().enumerate() {
            let last = i + 1 == c.p.len();
            if !is_hex(hash, 64) || *len == 0 || *len > PART || (!last && *len != PART) {
                return Err("a file's parts don't tile it");
            }
            total += len;
        }
        if total != c.n {
            return Err("a file's parts don't add up to it");
        }
    }
    Ok(())
}

// ---- What this device knows of files ---------------------------------------------------------

/// A file's identity on this disk when it was last read or written here.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
struct Stat {
    len: u64,
    /// Modification time, nanoseconds.
    mtime: i128,
    ino: u64,
}

impl Stat {
    fn of(meta: &std::fs::Metadata) -> Stat {
        Stat {
            len: meta.len(),
            mtime: i128::from(meta.mtime()) * 1_000_000_000 + i128::from(meta.mtime_nsec()),
            ino: meta.ino(),
        }
    }

    /// The regular file at `path`'s, `None` if there's none (or it's something else).
    fn at(path: &Path) -> io::Result<Option<Stat>> {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_file() => Ok(Some(Stat::of(&meta))),
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// What this device's copy of a path holds.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct Here {
    /// The content it holds (`stat` set), or knows of without having it (`stat` none: let go, or
    /// never fetched); empty: nothing, knowingly (deleted).
    #[serde(flatten)]
    c: Content,
    /// The versions it holds, with everything they came after.
    #[serde(default)]
    v: BTreeMap<String, u64>,
    /// On this disk, as last read or written here.
    #[serde(default)]
    stat: Option<Stat>,
    /// Here only because a page showed it (`Keep::OnView`): may be let go.
    #[serde(default, skip_serializing_if = "is_false")]
    fetched: bool,
    /// When it was last fetched or shown (Unix seconds).
    #[serde(default, skip_serializing_if = "is_zero_i")]
    used: i64,
}

impl Here {
    /// Known to other devices and not here.
    fn elsewhere(&self) -> bool {
        self.stat.is_none() && !self.c.h.is_empty()
    }
}

/// Another device's records, as last taken from its manifest number `seq` (on its full one
/// `base`), and its name.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Others {
    seq: u64,
    base: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    files: BTreeMap<String, Record>,
}

#[derive(Serialize, Deserialize, Default)]
struct Index {
    /// This device's next record number (at least past every record it published).
    #[serde(default)]
    next: u64,
    #[serde(default)]
    here: BTreeMap<String, Here>,
    /// Records this device made taking in a conflict, for its next push.
    #[serde(default)]
    pending: BTreeMap<String, Record>,
    #[serde(default)]
    others: BTreeMap<String, Others>,
}

impl Index {
    /// A new record number of this device's, past `published`.
    fn number(&mut self, published: &BTreeMap<String, Record>) -> u64 {
        let past = published
            .values()
            .chain(self.pending.values())
            .map(|r| r.s)
            .max()
            .unwrap_or(0);
        self.next = self.next.max(past) + 1;
        self.next
    }
}

/// Where this device keeps what it knows of files, for the connection `keys` opens.
struct Paths {
    index: PathBuf,
    lock: PathBuf,
    parts: PathBuf,
    partial: PathBuf,
}

impl Paths {
    fn new(pile: &PileDir, keys: &Keys) -> Paths {
        let dir = pile.private().join("sync");
        let stem = format!("{}.{}", pile.writer(), state_tag(keys));
        Paths {
            index: dir.join(format!("{stem}.files.json")),
            lock: dir.join(format!("{stem}.files.lock")),
            parts: dir.join(format!("{stem}.parts")),
            partial: dir.join("partial"),
        }
    }

    /// The index as it is now (a missing or unreadable one is empty: every file is looked at
    /// again, and one whose content is what its path holds is taken as it is).
    fn load(&self) -> Index {
        std::fs::read(&self.index)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Changes the index under its lock, as it is when the lock is taken.
    fn update<R>(&self, change: impl FnOnce(&mut Index) -> io::Result<R>) -> io::Result<R> {
        if let Some(dir) = self.lock.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let held = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.lock)?;
        held.lock()?;
        let before = std::fs::read(&self.index).ok();
        let mut index: Index = before
            .as_deref()
            .and_then(|bytes| serde_json::from_slice(bytes).ok())
            .unwrap_or_default();
        let out = change(&mut index)?;
        let json = serde_json::to_vec(&index).map_err(io::Error::other)?;
        // Nothing changed: nothing written (a pull with nothing new costs no flush).
        if before.as_deref() != Some(&json[..]) {
            pile_core::save::write_atomic(&self.index, &json)?;
        }
        drop(held);
        Ok(out)
    }

    /// The parts this device knows are in the bucket.
    fn landed(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        if let Ok(text) = std::fs::read_to_string(&self.parts) {
            // A line cut short by a crash is just not known.
            out.extend(text.lines().filter(|l| is_hex(l, 64)).map(str::to_owned));
        }
        out
    }

    fn note_landed(&self, file: &Mutex<Option<File>>, hash: &str) -> io::Result<()> {
        let mut file = file.lock().unwrap_or_else(|e| e.into_inner());
        if file.is_none() {
            if let Some(dir) = self.parts.parent() {
                std::fs::create_dir_all(dir)?;
            }
            *file = Some(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.parts)?,
            );
        }
        let file = file.as_mut().expect("opened above");
        file.write_all(format!("{hash}\n").as_bytes())
    }
}

/// A file other devices have that isn't here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    pub size: u64,
}

/// What this device knows of a file at `rel` (in the pile, `/` between parts) that isn't here:
/// none when it's here, or no device has one there.
pub fn elsewhere(pile: &PileDir, keys: &Keys, rel: &str) -> Option<Elsewhere> {
    let index = Paths::new(pile, keys).load();
    let here = index.here.get(rel).filter(|h| h.elsewhere())?;
    if pile.root().join(rel).exists() {
        return None;
    }
    Some(Elsewhere { size: here.c.n })
}

/// Every file other devices have that isn't here, by path.
pub fn elsewhere_all(pile: &PileDir, keys: &Keys) -> Vec<String> {
    let index = Paths::new(pile, keys).load();
    index
        .here
        .into_iter()
        .filter(|(_, h)| h.elsewhere())
        .map(|(path, _)| path)
        .collect()
}

/// Notes that `rel` was shown now, so what was shown longest ago is let go first.
pub fn shown(pile: &PileDir, keys: &Keys, rel: &str) {
    let paths = Paths::new(pile, keys);
    let now = jiff::Timestamp::now().as_second();
    let stale = paths
        .load()
        .here
        .get(rel)
        .is_some_and(|h| h.fetched && now - h.used >= SHOWN_EVERY);
    if stale {
        let _ = paths.update(|index| {
            if let Some(here) = index.here.get_mut(rel) {
                here.used = now;
            }
            Ok(())
        });
    }
}

/// Brings the file at `rel` here, every part checked, and lets go of fetched files past `cap`
/// (never `rel`, never one changed here or saved here). The path it's at.
pub fn fetch(pile: &PileDir, store: &dyn Store, keys: &Keys, rel: &str, cap: u64) -> io::Result<PathBuf> {
    let paths = Paths::new(pile, keys);
    let path = pile.root().join(rel);
    let index = paths.load();
    let Some(here) = index.here.get(rel).filter(|h| h.elsewhere()).cloned() else {
        if path.exists() {
            return Ok(path);
        }
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("no device has {rel}"),
        ));
    };
    let got = Mutex::new(0);
    let ready = download(store, keys, &paths, &here.c, &got)?;
    let now = jiff::Timestamp::now().as_second();
    let placed = paths.update(|index| {
        if index.here.get(rel) != Some(&here) {
            // A sync changed what the path holds meanwhile: it says what's next.
            return Ok(false);
        }
        let Some(stat) = place(&ready, &path, None)? else {
            return Ok(false);
        };
        index.here.insert(
            rel.to_owned(),
            Here {
                stat: Some(stat),
                fetched: true,
                used: now,
                ..here.clone()
            },
        );
        let_go(pile.root(), index, cap, rel);
        Ok(true)
    })?;
    let _ = std::fs::remove_file(&ready);
    if placed || path.exists() {
        Ok(path)
    } else {
        Err(io::Error::other(format!("{rel} changed while it was fetched; try again")))
    }
}

/// Lets go of fetched files, the least recently shown first, until they come to `cap` (never
/// `keep`, never one changed since it was fetched).
fn let_go(root: &Path, index: &mut Index, cap: u64, keep: &str) {
    let mut fetched: Vec<(i64, String, u64)> = index
        .here
        .iter()
        .filter(|(_, h)| h.fetched && h.stat.is_some())
        .map(|(p, h)| (h.used, p.clone(), h.c.n))
        .collect();
    let mut total: u64 = fetched.iter().map(|(_, _, n)| n).sum();
    fetched.sort();
    for (_, rel, n) in fetched {
        if total <= cap {
            break;
        }
        if rel == keep {
            continue;
        }
        let here = &index.here[&rel];
        if remove_if_unchanged(&root.join(&rel), here.stat).unwrap_or(false) {
            let here = index.here.get_mut(&rel).expect("listed above");
            here.stat = None;
            here.fetched = false;
            total -= n;
        }
    }
}

// ---- Bytes -----------------------------------------------------------------------------------

/// The bucket name and logical name of the part whose BLAKE3 is `hash`.
fn part_names(keys: &Keys, hash: &str) -> (String, String) {
    let logical = format!("f/{hash}");
    (format!("o/{}", keys.name(&logical)), logical)
}

/// A file's content as read now: its parts' hashes, the whole file's, its size and time.
fn read_content(path: &Path) -> io::Result<(Content, Stat)> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let mut whole = blake3::Hasher::new();
    let mut parts = Vec::new();
    let mut buf = vec![0; PART as usize];
    loop {
        let n = fill(&mut file, &mut buf)?;
        if n == 0 {
            break;
        }
        whole.update(&buf[..n]);
        parts.push((blake3::hash(&buf[..n]).to_hex().to_string(), n as u64));
        if n < buf.len() {
            break;
        }
    }
    let after = file.metadata()?;
    let stat = Stat::of(&meta);
    if Stat::of(&after) != stat {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "it changed while it was read"));
    }
    let n = parts.iter().map(|(_, len)| len).sum();
    Ok((
        Content {
            h: whole.finalize().to_hex().to_string(),
            n,
            m: meta.mtime(),
            p: parts,
        },
        stat,
    ))
}

/// Reads until `buf` is full or the file ends; how much came.
fn fill(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut at = 0;
    while at < buf.len() {
        match file.read(&mut buf[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(at)
}

/// Writes one part, sealed, unless it's there: a name taken must hold this part (this device's
/// earlier try, or another device's copy of the same bytes).
fn put_part(store: &dyn Store, keys: &Keys, hash: &str, bytes: &[u8]) -> io::Result<()> {
    let (name, logical) = part_names(keys, hash);
    if store.put_new(&name, &keys.seal(&logical, bytes)?)? {
        return Ok(());
    }
    let there = store.get(&name)?.ok_or_else(|| {
        io::Error::other(format!("{name} is taken but can't be read yet; try again"))
    })?;
    match keys.open(&logical, &there) {
        Ok(opened) if blake3::hash(&opened).to_hex().as_str() == hash => Ok(()),
        _ => Err(io::Error::other(format!(
            "the bucket holds something else as part {hash} of a file"
        ))),
    }
}

/// A part from the bucket, opened and checked; `None` if it isn't there (yet).
fn get_part(store: &dyn Store, keys: &Keys, hash: &str, len: u64) -> io::Result<Option<Vec<u8>>> {
    let (name, logical) = part_names(keys, hash);
    let Some(sealed) = store.get(&name)? else {
        return Ok(None);
    };
    let bytes = keys.open(&logical, &sealed)?;
    if bytes.len() as u64 != len || blake3::hash(&bytes).to_hex().as_str() != hash {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("part {hash} of a file isn't what its name says"),
        ));
    }
    Ok(Some(bytes))
}

/// Brings `c` into a file of its own under `partial/` (resuming one cut off: parts already
/// there are kept), the whole checked; its path. `got` counts the parts fetched.
fn download(store: &dyn Store, keys: &Keys, paths: &Paths, c: &Content, got: &Mutex<usize>) -> io::Result<PathBuf> {
    let tmp = paths.partial.join(&c.h);
    download_many(store, keys, &[(c, tmp.clone())], got)
        .pop()
        .expect("one asked, one answered")
        .map(|()| tmp)
}

/// `download` for several files, their parts fetched `READS` at once. Each file's result.
fn download_many(store: &dyn Store, keys: &Keys, files: &[(&Content, PathBuf)], got: &Mutex<usize>) -> Vec<io::Result<()>> {
    let mut asks = Vec::new();
    let mut opened: Vec<io::Result<File>> = Vec::new();
    for (i, (c, tmp)) in files.iter().enumerate() {
        let file = (|| {
            pile_core::save::create_dirs(tmp.parent().expect("under partial/"))?;
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(tmp)?;
            if file.metadata()?.len() > c.n {
                file.set_len(c.n)?;
            }
            Ok(file)
        })();
        if let Ok(file) = &file {
            let mut offset = 0;
            for (hash, len) in &c.p {
                // Already here from a fetch cut off: kept.
                if !holds(file, offset, *len, hash) {
                    asks.push((i, offset, hash.clone(), *len));
                }
                offset += len;
            }
        }
        opened.push(file);
    }
    let failed: Vec<Mutex<Option<io::Error>>> = files.iter().map(|_| Mutex::new(None)).collect();
    crate::parallel_with(crate::PARALLEL, asks, |(i, offset, hash, len)| {
        let Ok(file) = &opened[i] else { return };
        if failed[i].lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return;
        }
        let wrote = get_part(store, keys, &hash, len).and_then(|bytes| match bytes {
            Some(bytes) => {
                *got.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                file.write_all_at(&bytes, offset)
            }
            None => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("part {hash} of a file isn't in the bucket yet"),
            )),
        });
        if let Err(e) = wrote {
            failed[i].lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(e);
        }
    });
    files
        .iter()
        .zip(opened)
        .zip(failed)
        .map(|(((c, tmp), file), failed)| {
            let file = file?;
            if let Some(e) = failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
                return Err(e);
            }
            file.set_len(c.n)?;
            file.sync_all()?;
            let (whole, _) = read_content(tmp)?;
            if whole.h != c.h {
                let _ = std::fs::remove_file(tmp);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "a file's parts don't make the file its record says",
                ));
            }
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(c.m.max(0) as u64);
            file.set_modified(at)?;
            Ok(())
        })
        .collect()
}

/// Whether `file` holds the part `hash` at `offset` already.
fn holds(file: &File, offset: u64, len: u64, hash: &str) -> bool {
    let mut buf = vec![0; len as usize];
    file.read_exact_at(&mut buf, offset).is_ok() && blake3::hash(&buf).to_hex().as_str() == hash
}

/// Puts the ready file `from` at `to`, where `was` is what this device last read or wrote there
/// (none: nothing should be there). What's there now isn't that: nothing changes (`None`).
/// What's there is swapped out and checked, and swapped back if another app wrote it meanwhile.
fn place(from: &Path, to: &Path, was: Option<Stat>) -> io::Result<Option<Stat>> {
    use pile_core::disk;
    if let Some(dir) = to.parent() {
        pile_core::save::create_dirs(dir)?;
    }
    match was {
        None => match disk::rename_excl(from, to) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                if disk::hard_link(from, to).is_err() {
                    return Ok(None);
                }
                std::fs::remove_file(from)?;
            }
            Err(e) => return Err(e),
        },
        Some(was) => {
            if Stat::at(to)? != Some(was) {
                return Ok(None);
            }
            match disk::rename_swap(from, to) {
                Ok(()) => {
                    // `from` holds what was at `to` now.
                    if Stat::at(from)? != Some(was) {
                        disk::rename_swap(from, to)?;
                        return Ok(None);
                    }
                    std::fs::remove_file(from)?;
                }
                // A volume that can't swap: checked just before (the window pile's saves have
                // there too).
                Err(e) if e.kind() == io::ErrorKind::Unsupported => std::fs::rename(from, to)?,
                Err(e) => return Err(e),
            }
        }
    }
    if let Some(dir) = to.parent() {
        disk::sync_dir(dir)?;
    }
    Stat::at(to)
}

/// Removes the file at `path` if it's still what this device last read or wrote there
/// (`was`); whether it did (nothing there counts).
fn remove_if_unchanged(path: &Path, was: Option<Stat>) -> io::Result<bool> {
    match Stat::at(path)? {
        None => Ok(true),
        Some(now) if Some(now) == was => {
            std::fs::remove_file(path)?;
            Ok(true)
        }
        Some(_) => Ok(false),
    }
}

// ---- Pushing ---------------------------------------------------------------------------------

/// A change to a file found here.
enum Found {
    /// New content (`v`: what the copy here held).
    Saved { path: String, c: Content, stat: Stat, v: BTreeMap<String, u64> },
    /// Gone from here (what it held).
    Removed { path: String, c: Content, v: BTreeMap<String, u64> },
    /// The same content read again (another inode, or touched): only noted.
    Same { path: String, stat: Stat },
    /// What the path holds already, found here (another copy, or a lost index): taken as it is.
    Adopted { path: String, here: Here },
}

impl crate::Sync<'_> {
    fn file_paths(&self) -> Paths {
        Paths::new(self.pile, self.keys)
    }

    /// Every device's record at each path, this device's own from `own` (its published ones)
    /// and `index.pending`.
    fn records<'r>(&'r self, own: &'r BTreeMap<String, Record>, index: &'r Index) -> BTreeMap<&'r str, Vec<(&'r str, &'r Record)>> {
        let me = self.writer();
        let mut out: BTreeMap<&str, Vec<(&str, &Record)>> = BTreeMap::new();
        let mut mine: BTreeMap<&str, &Record> = own.iter().map(|(p, r)| (p.as_str(), r)).collect();
        for (p, r) in &index.pending {
            let at = mine.entry(p.as_str()).or_insert(r);
            if r.s > at.s {
                *at = r;
            }
        }
        for (p, r) in mine {
            out.entry(p).or_default().push((me, r));
        }
        for (w, others) in &index.others {
            if w == me {
                continue;
            }
            for (p, r) in &others.files {
                out.entry(p.as_str()).or_default().push((w.as_str(), r));
            }
        }
        out
    }

    /// Looks for files that changed here, sends their parts, and puts their records (and the
    /// conflicts a pull recorded) in `view`. The paths whose records changed, and what to note
    /// once they're published.
    pub(crate) fn push_files(&self, view: &mut Manifest, report: &mut Report) -> io::Result<(BTreeSet<String>, Pushed)> {
        let root = self.pile.root();
        let paths = self.file_paths();
        let index = paths.load();
        let mut changed = BTreeSet::new();
        if !root.is_dir() {
            return Ok((changed, Pushed::default()));
        }
        let (walked, problems) = pile_core::files::walk_all(root);
        let complete = problems.is_empty();
        let mut on_disk: BTreeMap<String, Stat> = BTreeMap::new();
        for rel in walked {
            if is_markdown(&rel) {
                continue;
            }
            let Some(name) = rel.to_str().map(|s| s.replace(std::path::MAIN_SEPARATOR, "/")) else {
                report.problems.push(format!("{}: a file name pile can't send", rel.display()));
                continue;
            };
            if !safe_relative(&name) || name.len() > crate::MAX_TEXT {
                continue;
            }
            if let Some(stat) = Stat::at(&root.join(&rel))? {
                on_disk.insert(name, stat);
            }
        }
        let records = self.records(&view.files, &index);
        // Named by a record: this device's, or one its copy took in. A file here that nothing
        // names (its record never got out: the push that made it failed, or what this device
        // published was lost) is looked at again, and goes.
        let named = |path: &str, h: &str| {
            records
                .get(path)
                .is_some_and(|at| at.iter().any(|(_, r)| !r.gone && r.c.h == h))
        };
        let mut found = Vec::new();
        for (path, stat) in &on_disk {
            let here = index.here.get(path);
            let accounted = here.is_some_and(|h| named(path, &h.c.h));
            if accounted && here.is_some_and(|h| h.stat == Some(*stat)) {
                continue;
            }
            let (c, read) = match read_content(&root.join(path)) {
                Ok(read) => read,
                // Being written now: next time.
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::NotFound) => continue,
                Err(e) => {
                    report.problems.push(format!("{path}: {e}"));
                    continue;
                }
            };
            if accounted && here.is_some_and(|h| h.stat.is_some() && h.c.h == c.h) {
                found.push(Found::Same { path: path.clone(), stat: read });
                continue;
            }
            // What the path holds already (a lost index; the same file put here another way).
            if let Some(at) = records.get(path.as_str()) {
                let (holds, seen) = decide(at);
                if let Holds::Content(_, r) = holds
                    && r.c.h == c.h
                {
                    found.push(Found::Adopted {
                        path: path.clone(),
                        here: Here {
                            c: r.c.clone(),
                            v: seen,
                            stat: Some(read),
                            ..Here::default()
                        },
                    });
                    continue;
                }
            }
            // After what this copy held: never what it only knew of.
            let v = match here {
                Some(h) if h.stat.is_some() || h.c.h.is_empty() => h.v.clone(),
                _ => BTreeMap::new(),
            };
            found.push(Found::Saved { path: path.clone(), c, stat: read, v });
        }
        // Gone from here: only when every folder could be looked in.
        if complete {
            for (path, here) in &index.here {
                if here.stat.is_some() && !on_disk.contains_key(path) && !root.join(path).exists() {
                    found.push(Found::Removed {
                        path: path.clone(),
                        c: here.c.clone(),
                        v: here.v.clone(),
                    });
                }
            }
        }

        // The parts not known to be in the bucket go up, eight at a time. Known: noted as they
        // landed, or named by a record (any device's record goes up after its parts).
        let mut landed = paths.landed();
        for at in records.values() {
            for (_, r) in at {
                landed.extend(r.c.p.iter().map(|(hash, _)| hash.clone()));
            }
        }
        let mut asks: Vec<(String, u64, String, u64)> = Vec::new();
        let mut asked = HashSet::new();
        for f in &found {
            if let Found::Saved { path, c, .. } = f {
                let mut offset = 0;
                for (hash, len) in &c.p {
                    if !landed.contains(hash) && asked.insert(hash.clone()) {
                        asks.push((path.clone(), offset, hash.clone(), *len));
                    }
                    offset += len;
                }
            }
        }
        let journal = Mutex::new(None);
        let stop = AtomicBool::new(false);
        let moved: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
        let sent = Mutex::new(0usize);
        let results = crate::parallel(asks, |(path, offset, hash, len)| -> io::Result<()> {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            let mut bytes = vec![0; len as usize];
            let read = File::open(root.join(&path)).and_then(|f| f.read_exact_at(&mut bytes, offset));
            if read.is_err() || blake3::hash(&bytes).to_hex().as_str() != hash {
                // Changed since it was read: it goes next time, as it is then.
                moved.lock().unwrap_or_else(|e| e.into_inner()).insert(path);
                return Ok(());
            }
            let put = put_part(self.store, self.keys, &hash, &bytes).and_then(|()| paths.note_landed(&journal, &hash));
            match put {
                Ok(()) => {
                    *sent.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                    Ok(())
                }
                Err(e) => {
                    stop.store(true, Ordering::SeqCst);
                    Err(e)
                }
            }
        });
        report.parts_sent += sent.into_inner().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = results.into_iter().find_map(Result::err) {
            return Err(e);
        }
        let moved = moved.into_inner().unwrap_or_else(|e| e.into_inner());

        // The records go in the manifest now; what this device's copies hold is noted once it's
        // published (`files_pushed`), so a push that fails finds them all again next time.
        let me = self.writer().to_owned();
        let now = jiff::Timestamp::now().as_second();
        let mut work = index;
        let mut pushed = Pushed::default();
        for f in found {
            match f {
                Found::Saved { path, c, stat, mut v } => {
                    if moved.contains(&path) {
                        continue;
                    }
                    let s = work.number(&view.files);
                    v.remove(&me);
                    if let Some(r) = view.files.get(&path) {
                        v.insert(me.clone(), r.s);
                    }
                    let record = Record { s, t: c.m, v, gone: false, c };
                    let mut held = record.v.clone();
                    bump(&mut held, &me, s);
                    let here = Here { c: record.c.clone(), v: held, stat: Some(stat), fetched: false, used: now };
                    pushed.here.push((path.clone(), here));
                    view.files.insert(path.clone(), record);
                    changed.insert(path);
                }
                Found::Removed { path, mut c, mut v } => {
                    let s = work.number(&view.files);
                    v.remove(&me);
                    if let Some(r) = view.files.get(&path) {
                        // This device's own newest record there, newer than what the index
                        // noted (a push whose answer was lost): what was removed is that.
                        if !r.gone && here_is_older(&work, &path, &me, r.s) {
                            c = r.c.clone();
                        }
                        v.insert(me.clone(), r.s);
                    }
                    let record = Record { s, t: now, v, gone: true, c };
                    let mut held = record.v.clone();
                    bump(&mut held, &me, s);
                    pushed.removed.push(path.clone());
                    pushed.here.push((path.clone(), Here { v: held, ..Here::default() }));
                    view.files.insert(path.clone(), record);
                    changed.insert(path);
                }
                Found::Same { path, stat } => {
                    if let Some(here) = work.here.get(&path) {
                        pushed.here.push((path, Here { stat: Some(stat), ..here.clone() }));
                    }
                }
                Found::Adopted { path, here } => pushed.here.push((path, here)),
            }
        }
        // The conflicts a pull recorded, unless a change here since replaced them.
        for (path, record) in &work.pending {
            if view.files.get(path).is_none_or(|r| r.s < record.s) {
                view.files.insert(path.clone(), record.clone());
                changed.insert(path.clone());
            }
        }
        pushed.next = work.next;
        pushed.pending = !work.pending.is_empty();
        Ok((changed, pushed))
    }

    /// Notes what this device's copies hold once their records were published (or, for files
    /// only read again, at the end of a push), and lets go of the conflicts it published.
    pub(crate) fn files_pushed(&self, view: &Manifest, pushed: Pushed) -> io::Result<()> {
        if pushed.here.is_empty() && !pushed.pending {
            return Ok(());
        }
        self.file_paths().update(|index| {
            for (path, here) in pushed.here {
                // Back meanwhile (a fetch): nothing went.
                if pushed.removed.contains(&path) && index.here.get(&path).is_none_or(|h| h.stat.is_none()) {
                    continue;
                }
                index.here.insert(path, here);
            }
            index.pending.retain(|path, r| view.files.get(path).is_none_or(|mine| mine.s < r.s));
            index.next = index.next.max(pushed.next);
            Ok(())
        })
    }
}

/// Whether this device's copy of `path`, as the index notes it, holds less than its own record
/// number `s` there.
fn here_is_older(index: &Index, path: &str, me: &str, s: u64) -> bool {
    index
        .here
        .get(path)
        .is_none_or(|h| h.v.get(me).is_none_or(|&held| held < s))
}

/// What a push found of files, noted once it's published (`files_pushed`).
#[derive(Default)]
pub(crate) struct Pushed {
    here: Vec<(String, Here)>,
    removed: Vec<String>,
    next: u64,
    pending: bool,
}

impl crate::Sync<'_> {

    // ---- Pulling -----------------------------------------------------------------------------

    /// What this device took of each other device's records: (manifest number, its base).
    pub(crate) fn files_taken(&self) -> BTreeMap<String, (u64, u64)> {
        self.file_paths()
            .load()
            .others
            .into_iter()
            .map(|(w, o)| (w, (o.seq, o.base)))
            .collect()
    }

    /// Takes in the records of the manifests a pull read (`taken`: writer, name, number, base,
    /// its records, and whether they're all of them or only what changed since the base taken
    /// before), works out what every path holds, records the conflicts it finds for the next push,
    /// and brings, moves aside or removes files here to match.
    pub(crate) fn settle_files(&self, own: &BTreeMap<String, Record>, taken: Vec<TakenFiles>, report: &mut Report) -> io::Result<()> {
        let paths = self.file_paths();
        let root = self.pile.root();
        let me = self.writer().to_owned();
        // 1. The records, and the conflicts they make, recorded.
        let plan = paths.update(|index| {
            for t in taken {
                let others = index.others.entry(t.writer).or_default();
                if t.whole {
                    others.files = t.files;
                } else {
                    for (path, r) in t.files {
                        if others.files.get(&path).is_none_or(|was| was.s <= r.s) {
                            others.files.insert(path, r);
                        }
                    }
                }
                (others.seq, others.base, others.name) = (t.seq, t.base, t.name);
            }
            for _ in 0..ROUNDS {
                let mut recorded = Vec::new();
                {
                    let names: BTreeMap<&str, &str> = index
                        .others
                        .iter()
                        .map(|(w, o)| (w.as_str(), o.name.as_str()))
                        .chain([(me.as_str(), self.name.as_str())])
                        .collect();
                    for (path, at) in self.records(own, index) {
                        let (Holds::Conflict { keep, aside: others }, seen) = decide(&at) else {
                            continue;
                        };
                        let mut named = BTreeSet::new();
                        let mut copies = Vec::new();
                        for (w, r) in &others {
                            let device = names.get(w).copied().unwrap_or("");
                            let mut name = aside(path, device);
                            // Two devices of one name: told apart by their ids.
                            if !named.insert(name.clone()) {
                                name = aside(path, &format!("{device} {}", &w[w.len().saturating_sub(4)..]));
                                named.insert(name.clone());
                            }
                            copies.push((name, (*r).clone()));
                        }
                        recorded.push((path.to_owned(), keep.1.clone(), seen, copies));
                    }
                }
                if recorded.is_empty() {
                    break;
                }
                for (path, keep, seen, copies) in recorded {
                    for (name, r) in copies {
                        let s = index.number(own);
                        let mut v = BTreeMap::new();
                        if let Some(mine) = own.get(&name).or(index.pending.get(&name)) {
                            v.insert(me.clone(), mine.s);
                        }
                        index.pending.insert(name, Record { s, t: r.t, v, gone: false, c: r.c });
                    }
                    let s = index.number(own);
                    let mut v = seen;
                    v.remove(&me);
                    if let Some(mine) = own.get(&path).or(index.pending.get(&path)) {
                        v.insert(me.clone(), mine.s);
                    }
                    index.pending.insert(path, Record { s, t: keep.t, v, gone: false, c: keep.c });
                }
            }
            Ok(self.plan_files(own, index))
        })?;
        // 2. The bytes, in batches, each batch put in place under one lock.
        self.carry_out(&paths, root, plan, report)
    }

    /// What to do here for each path whose copy isn't what it holds.
    fn plan_files(&self, own: &BTreeMap<String, Record>, index: &Index) -> Vec<Step> {
        let root = self.pile.root();
        let mut steps = Vec::new();
        for (path, at) in self.records(own, index) {
            let (holds, seen) = decide(&at);
            let here = index.here.get(path).cloned();
            let disk = Stat::at(&root.join(path)).ok().flatten();
            // Changed here since this device last looked (or never looked): its push goes first.
            let as_known = here.as_ref().and_then(|h| h.stat);
            if disk != as_known {
                continue;
            }
            match holds {
                Holds::Nothing => {
                    let wanted = Here { v: seen, ..Here::default() };
                    if here.as_ref() != Some(&wanted) {
                        steps.push(Step { path: path.to_owned(), was: here, to: wanted, get: None });
                    }
                }
                Holds::Content(_, r) => {
                    let holding = here.as_ref().is_some_and(|h| h.c.h == r.c.h && h.stat.is_some());
                    if holding {
                        let h = here.clone().expect("holding");
                        if h.v != seen {
                            steps.push(Step { path: path.to_owned(), was: here, to: Here { v: seen, ..h }, get: None });
                        }
                        continue;
                    }
                    let own_copy = here.as_ref().is_some_and(|h| h.stat.is_some() && !h.fetched);
                    let bring = match self.keep {
                        Keep::Everything => true,
                        // The iPhone brings what it saved itself; what it fetched goes, to be
                        // fetched again when shown.
                        Keep::OnView { .. } => own_copy,
                    };
                    let to = Here {
                        c: r.c.clone(),
                        v: seen,
                        stat: None,
                        fetched: false,
                        used: here.as_ref().map_or(0, |h| h.used),
                    };
                    if !bring && here.as_ref() == Some(&to) {
                        continue;
                    }
                    let get = bring.then(|| r.c.clone());
                    steps.push(Step { path: path.to_owned(), was: here, to, get });
                }
                // Recorded in step 1; never left here.
                Holds::Conflict { .. } => {}
            }
        }
        steps
    }

    /// Brings each step's bytes (from a file here that holds them, else the bucket), then puts
    /// them in place, removes and notes, checking each path is still as planned.
    fn carry_out(&self, paths: &Paths, root: &Path, steps: Vec<Step>, report: &mut Report) -> io::Result<()> {
        let (bring, rest): (Vec<Step>, Vec<Step>) = steps.into_iter().partition(|s| s.get.is_some());
        // Batches by count and bytes; the same bytes twice go in different batches (each is
        // brought into its own file named by its hash, and the second is a copy of the first).
        let mut batches: Vec<Vec<Step>> = Vec::new();
        let (mut count, mut bytes, mut hashes) = (0, 0, BTreeSet::new());
        for step in bring {
            let c = step.get.as_ref().expect("bring");
            if batches.is_empty() || count >= BATCH_FILES || bytes >= BATCH_BYTES || hashes.contains(&c.h) {
                batches.push(Vec::new());
                (count, bytes, hashes) = (0, 0, BTreeSet::new());
            }
            count += 1;
            bytes += c.n;
            hashes.insert(c.h.clone());
            batches.last_mut().expect("pushed").push(step);
        }
        let got = Mutex::new(0usize);
        for batch in batches {
            // Bytes held here already (a rename, an aside copy of this device's own, a file
            // an earlier batch brought).
            let local: BTreeMap<String, String> = paths
                .load()
                .here
                .into_iter()
                .filter(|(_, h)| h.stat.is_some() && !h.c.h.is_empty())
                .map(|(p, h)| (h.c.h, p))
                .collect();
            let mut ready: Vec<(Step, io::Result<PathBuf>)> = Vec::new();
            let mut fetch = Vec::new();
            for step in batch {
                let c = step.get.clone().expect("bring");
                let tmp = paths.partial.join(&c.h);
                // A copy of a file here that holds these bytes.
                if let Some(from) = local.get(&c.h) {
                    let copied = pile_core::save::create_dirs(&paths.partial)
                        .and_then(|()| std::fs::copy(root.join(from), &tmp).map(drop))
                        .and_then(|()| read_content(&tmp))
                        .and_then(|(read, _)| {
                            if read.h == c.h {
                                let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(c.m.max(0) as u64);
                                File::options().write(true).open(&tmp)?.set_modified(at)
                            } else {
                                Err(io::Error::other("changed"))
                            }
                        });
                    if copied.is_ok() {
                        ready.push((step, Ok(tmp)));
                        continue;
                    }
                }
                fetch.push((step, c, tmp));
            }
            let asks: Vec<(&Content, PathBuf)> = fetch.iter().map(|(_, c, tmp)| (c, tmp.clone())).collect();
            let results = download_many(self.store, self.keys, &asks, &got);
            for ((step, _, tmp), result) in fetch.into_iter().zip(results) {
                ready.push((step, result.map(|()| tmp)));
            }
            let now = jiff::Timestamp::now().as_second();
            let placed = paths.update(|index| {
                let mut placed = Vec::new();
                for (step, tmp) in &ready {
                    let tmp = match tmp {
                        Ok(tmp) => tmp,
                        Err(e) => {
                            report.problems.push(format!("{}: {e}", step.path));
                            continue;
                        }
                    };
                    // Changed since it was planned (a fetch, or a push from another process).
                    if index.here.get(&step.path) != step.was.as_ref() {
                        continue;
                    }
                    let to = root.join(&step.path);
                    let stat = match place(tmp, &to, step.was.as_ref().and_then(|h| h.stat)) {
                        Ok(Some(stat)) => stat,
                        Ok(None) => continue,
                        Err(e) => {
                            report.problems.push(format!("{}: {e}", step.path));
                            continue;
                        }
                    };
                    let fetched = matches!(self.keep, Keep::OnView { .. })
                        && step.was.as_ref().is_some_and(|h| h.fetched);
                    index.here.insert(
                        step.path.clone(),
                        Here {
                            stat: Some(stat),
                            fetched,
                            used: now,
                            ..step.to.clone()
                        },
                    );
                    placed.push(to);
                }
                Ok(placed)
            })?;
            for (_, tmp) in &ready {
                if let Ok(tmp) = tmp {
                    let _ = std::fs::remove_file(tmp);
                }
            }
            report.files.extend(placed);
        }
        report.parts_got += got.into_inner().unwrap_or_else(|e| e.into_inner());
        // Removals and notes, after every file was brought (a renamed file's bytes come from its
        // old place).
        let removed = paths.update(|index| {
            let mut removed = Vec::new();
            for step in &rest {
                if index.here.get(&step.path) != step.was.as_ref() {
                    continue;
                }
                // Removed only when the path is to hold nothing here (a delete, or a fetched
                // copy let go); a note keeps the file as it is.
                let at = step.was.as_ref().and_then(|h| h.stat);
                if at.is_some() && step.to.stat.is_none() {
                    if !remove_if_unchanged(&root.join(&step.path), at)? {
                        continue;
                    }
                    removed.push(root.join(&step.path));
                }
                index.here.insert(step.path.clone(), step.to.clone());
            }
            Ok(removed)
        })?;
        report.files.extend(removed);
        Ok(())
    }
}

/// A change a pull makes here: the path's copy from `was` (as the index had it when planned)
/// to `to`, with the bytes of `get` when it brings a file.
struct Step {
    path: String,
    was: Option<Here>,
    to: Here,
    get: Option<Content>,
}

/// Another device's records, as a pull read them.
pub(crate) struct TakenFiles {
    pub writer: String,
    pub name: String,
    pub seq: u64,
    pub base: u64,
    pub files: BTreeMap<String, Record>,
    /// All of them (a full manifest, or a delta on its base): what was known before goes.
    pub whole: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: u64, t: i64, v: &[(&str, u64)], h: &str) -> Record {
        Record {
            s,
            t,
            v: v.iter().map(|(w, s)| ((*w).to_owned(), *s)).collect(),
            gone: h.is_empty(),
            c: Content {
                h: h.to_owned(),
                ..Content::default()
            },
        }
    }

    #[test]
    fn a_version_made_after_another_replaces_it() {
        let a = rec(1, 10, &[], "a");
        let b = rec(1, 5, &[("A", 1)], "b");
        let (holds, seen) = decide(&[("A", &a), ("B", &b)]);
        assert_eq!(holds, Holds::Content("B", &b), "B's came after A's, though its clock is earlier");
        assert_eq!(seen, BTreeMap::from([("A".into(), 1), ("B".into(), 1)]));
    }

    #[test]
    fn two_versions_made_apart_are_both_kept_the_later_at_the_path() {
        let a = rec(1, 10, &[], "a");
        let b = rec(1, 20, &[], "b");
        let (holds, _) = decide(&[("A", &a), ("B", &b)]);
        assert_eq!(holds, Holds::Conflict { keep: ("B", &b), aside: vec![("A", &a)] });
        let same = rec(1, 30, &[], "a");
        let (holds, _) = decide(&[("A", &a), ("B", &same)]);
        assert!(matches!(holds, Holds::Content(_, r) if r.c.h == "a"), "the same content counts once");
    }

    #[test]
    fn an_edit_wins_over_a_delete_made_without_seeing_it() {
        // A saved the file (its record 1), then deleted it (2) without seeing B's edit of 1.
        let gone = rec(2, 30, &[], "");
        let edit = rec(1, 20, &[("A", 1)], "b");
        let (holds, _) = decide(&[("A", &gone), ("B", &edit)]);
        assert_eq!(holds, Holds::Content("B", &edit));
        let after = rec(3, 40, &[("B", 1)], "");
        let (holds, _) = decide(&[("A", &after), ("B", &edit)]);
        assert_eq!(holds, Holds::Nothing, "a delete made after the edit removes it");
    }

    #[test]
    fn a_copy_beside_names_its_device() {
        assert_eq!(aside("assets/cat.png", "iPhone"), "assets/cat (from iPhone).png");
        assert_eq!(aside("notes.pdf", "Sahil's Mac"), "notes (from Sahil's Mac).pdf");
        assert_eq!(aside("Makefile", ""), "Makefile (from another device)");
        assert_eq!(aside(".x/y.tar.gz", "a/b"), ".x/y.tar (from a b).gz");
        // Never past a file name's 255 bytes, cut on a character's boundary.
        let long = format!("dir/{}.png", "é".repeat(200));
        let beside = aside(&long, &"iPhone ".repeat(20));
        let name = beside.rsplit('/').next().unwrap();
        assert!(name.len() <= 255 && name.ends_with(").png") && name.contains("(from iPhone"), "{name}");
    }

    #[test]
    fn records_that_make_no_sense_are_refused() {
        let w = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
        let h = "0".repeat(64);
        let good = Record {
            s: 2,
            t: 1,
            v: BTreeMap::new(),
            gone: false,
            c: Content { h: h.clone(), n: PART + 1, m: 1, p: vec![(h.clone(), PART), (h.clone(), 1)] },
        };
        let ok = |path: &str, r: &Record| validate(w, &BTreeMap::from([(path.to_owned(), r.clone())]));
        assert_eq!(ok("assets/a.png", &good), Ok(()));
        assert!(ok("../a.png", &good).is_err(), "outside the pile");
        assert!(ok(".pile/x", &good).is_err(), "hidden");
        assert!(ok("days/a.md", &good).is_err(), "a page");
        let mut short = good.clone();
        short.c.p = vec![(h.clone(), 1), (h.clone(), PART)];
        assert!(ok("a.png", &short).is_err(), "a short part before the last");
        let mut own = good.clone();
        own.v.insert(w.to_owned(), 2);
        assert!(ok("a.png", &own).is_err(), "after itself");
        let mut sum = good.clone();
        sum.c.n += 1;
        assert!(ok("a.png", &sum).is_err(), "parts don't add up");
    }
}
