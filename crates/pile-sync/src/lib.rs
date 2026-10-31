//! Carrying each device's history of a pile to the others through a bucket (`docs/PLAN-sync.md`,
//! Sync 5). Every device writes only its own history (`log/<doc-id>/<writer>/`), so carrying is
//! copying files nobody else writes:
//!
//! - **Push**: the bytes this device's segments gained since it last pushed go up as write-once
//!   chunks (whole records only), with the snapshot objects they name, then a manifest: every
//!   document this device has history of, where it is in the pile, which chunks hold it, and a
//!   digest of each segment's chunks. A name that's taken is read back: it must hold what this
//!   device would have written (its own earlier try), or sync stops (`forked`). Only documents
//!   whose history grew are looked at (`pile_core::dirty`); growth that's only bookkeeping
//!   (taking in, opening, saving) waits for the next push with writing in it, or a few minutes.
//! - **Manifests** (`docs/research/sync-release.md` §3.8): a full one says everything; a delta
//!   says what changed since the device's latest full one (`base`), so a push sends what it
//!   changed rather than the whole pile's list. A full one goes again once the delta would be a
//!   quarter of it, or its base has gone from the bucket.
//! - **Pull**: each other device's newest manifest that opens and makes sense says what it has
//!   (one older than one already taken is a rollback: reported, not taken; the same number
//!   already taken whole isn't read again); the chunks this device hasn't got are appended,
//!   whole, to its copy of that device's segments, after the snapshots their records name, and
//!   each page that changed takes them in (`pile_core::Doc::take_in`): pages not open here are
//!   updated on disk now, open ones by their window. A page this device hasn't got is made from
//!   the others' history. It goes in waves, the pages written most recently first, each wave's
//!   pages landing before the next is asked for: on a first pull, today's page and the days
//!   before it are there in seconds.
//! - **Formats** (`pile_core::format`): every manifest says the format it's in and the newest
//!   its device reads; a device writes no newer format than every device seen reads, and stops
//!   taking a device's writing it can't read, saying so.
//!
//! Up to eight writes go at once when there are many, and up to `READS` reads (a first sync, a
//! device joining).
//!
//! The bucket isn't trusted: everything is sealed on the device (`crypto`), and what comes back
//! is checked before it's used. The devices holding the key are: any of them could write as
//! another (`docs/PLAN-sync.md`, "Threat model"). Names in the bucket: `c/<keyed hash>` chunks,
//! `o/<keyed hash>` objects (snapshots, and the parts of files: `files`), `m/<keyed hash of the
//! writer>/<seq>` manifests (each device lists the others'; it keeps its own last ten and the full
//! ones they build on), `j/<keyed hash>` join claims (`connection`).
//! - **Files** (`files`): everything in the pile that isn't a page goes as sealed parts, and its
//!   records in the manifest; a pull brings, moves aside or removes files to match.

pub mod cloudflare;
pub mod connection;
pub mod devices;
pub mod crypto;
pub mod files;
pub mod moving;
pub mod phrase;
pub mod server;
pub mod server_bundle;
pub mod store;
#[cfg(test)]
mod test_http;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Zoned;
use pile_core::dirty::{self, Dirty};
use pile_core::doc::{self, doc_id};
use pile_core::format;
use pile_core::log::{self, Record, SnapWhy};
use pile_core::{Doc, Page, PileDir};
use serde::{Deserialize, Serialize};

pub use connection::{Capability, CheckFailed, check_store, holds_pile, opens_pile};
pub use crypto::Keys;
pub use store::{FolderStore, S3Store, Store, Usage, usage};

/// The sync formats a build reads and writes (`pile_core::format`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Formats {
    /// The newest it reads.
    pub reads: u32,
    /// The newest it writes, once every device seen reads it.
    pub writes: u32,
}

impl Formats {
    /// This build's.
    pub const BUILD: Formats = Formats {
        reads: format::READS,
        writes: format::WRITES,
    };
}

/// What a device has published of one document.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct DocEntry {
    /// Where it is, relative to the pile's folder, with `/` between parts.
    path: String,
    /// Segment file name → the chunks holding it: `[offset, length]`, in order from 0.
    segments: BTreeMap<String, Vec<(u64, u64)>>,
    /// Segment file name → the digest of its chunks (`chain`), so a device that lost track of
    /// what it published can check its history still holds it. Missing for segments last
    /// published before digests were (2026-10-19).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    digests: BTreeMap<String, String>,
    /// Snapshot objects its segments name.
    objects: BTreeSet<String>,
    /// Segment file name → its format, for segments in a format after the first
    /// (`pile_core::format`): the manifest never says less than the newest of these.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    formats: BTreeMap<String, u32>,
}

/// The newest format of the history a manifest names.
fn history_format(manifest: &Manifest) -> u32 {
    manifest
        .docs
        .values()
        .flat_map(|entry| entry.formats.values().copied())
        .fold(format::FIRST, u32::max)
}

fn first() -> u32 {
    format::FIRST
}

/// What a device has published. Full (`base` absent): all of it. A delta: what changed since
/// its full manifest number `base`, which with it says all of it: the documents whose entries
/// changed, whole, and those that went.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Manifest {
    /// The format it's written in (absent: 1).
    #[serde(default = "first")]
    f: u32,
    /// The newest format its device reads.
    #[serde(default = "first")]
    reads: u32,
    writer: String,
    /// The device's name, for pages it has that land beside another (`aside`).
    name: String,
    seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<u64>,
    docs: BTreeMap<String, DocEntry>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    gone: BTreeSet<String>,
    /// Path → this device's latest record of the file there (`files`): all of them in a full
    /// manifest, those changed since the base in a delta. Older builds read past it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    files: BTreeMap<String, files::Record>,
}

impl Manifest {
    /// Everything but the documents.
    fn header(&self) -> Manifest {
        Manifest {
            f: self.f,
            reads: self.reads,
            writer: self.writer.clone(),
            name: self.name.clone(),
            seq: self.seq,
            base: None,
            docs: BTreeMap::new(),
            gone: BTreeSet::new(),
            files: BTreeMap::new(),
        }
    }

    /// The full manifest a delta and its base make.
    fn on(self, mut base: Manifest) -> Manifest {
        for doc in &self.gone {
            base.docs.remove(doc);
        }
        let mut full = self.header();
        full.docs = base.docs;
        full.docs.extend(self.docs);
        full.files = base.files;
        full.files.extend(self.files);
        full
    }
}

/// What any format's manifest says first: enough to tell one this build can't read.
#[derive(Deserialize)]
struct Head {
    #[serde(default = "first")]
    f: u32,
    #[serde(default = "first")]
    reads: u32,
    #[serde(default)]
    writer: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    seq: u64,
}

/// A manifest read from the bucket.
enum Got {
    /// Opened and checked; the size of its plaintext and a digest of its sealed bytes.
    Manifest(Manifest, usize, String),
    /// In a format this build can't read.
    Newer(Head),
}

/// A device's own full manifest that its deltas say what changed since.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Base {
    seq: u64,
    /// Its plaintext's size: a delta past a quarter of it means a full one again.
    size: usize,
    /// BLAKE3 of its sealed bytes, as written: manifests aren't locked, so something else
    /// written in its place (with a leaked token) is told from it.
    #[serde(default)]
    digest: String,
    /// What the bucket's list says of it (`Store::list_tagged`) once it was seen to hold
    /// `digest`: while the list says the same, it's still that.
    #[serde(default)]
    tag: Option<String>,
    /// The format it's in (absent: 1, as every base before it was kept): a delta goes on it only
    /// while that's no newer than the delta's, so a device that reads the delta reads its base.
    #[serde(default = "first")]
    f: u32,
}

/// What this device remembers between syncs through one connection (`Sync::state_path`).
#[derive(Serialize, Deserialize, Default)]
struct State {
    /// What this device has published, all of it (its `seq` the latest manifest's).
    published: Option<Manifest>,
    /// Its latest full manifest.
    #[serde(default)]
    base: Option<Base>,
    /// Documents whose entries changed or went since then: the next delta's.
    #[serde(default)]
    since_base: BTreeSet<String>,
    /// Files whose records changed since then: the next delta's.
    #[serde(default)]
    files_since_base: BTreeSet<String>,
    /// This device's manifests → the full one each builds on (itself, for a full one), so
    /// pruning keeps what the kept ones need.
    #[serde(default)]
    own: BTreeMap<u64, u64>,
    /// When growth that's only bookkeeping was first held back (Unix seconds).
    #[serde(default)]
    held_since: Option<i64>,
    /// Every page has a log v2 base (`prepare`).
    prepared: bool,
    /// The inode of each of this device's published segments (`<doc>/<segment>`) when it was
    /// last read: another file in its place (one restored from a copy) is checked against what
    /// was published before more of it is sent.
    #[serde(default)]
    files: BTreeMap<String, u64>,
    /// Each other device's manifest last taken: an older one later is a rollback.
    #[serde(default)]
    seen: BTreeMap<String, Seen>,
    /// Writer → document → segment → the bytes of it taken in, always whole chunks. Sync is the
    /// only writer of other devices' segments here, so a file longer than this has bytes that
    /// aren't theirs, and a shorter one lost some.
    #[serde(default)]
    received: BTreeMap<String, BTreeMap<String, BTreeMap<String, u64>>>,
    /// This device's newest manifest as written (its `size` unused): something else written in
    /// its place, and the next push that has nothing else to send sends it again.
    #[serde(default)]
    latest: Option<Base>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Seen {
    seq: u64,
    name: String,
    /// The full manifest it builds on (its own number, for a full one).
    #[serde(default)]
    base: u64,
    /// Every document it names was taken whole: the same number again needn't be read.
    #[serde(default)]
    whole: bool,
    /// Every document its base names that no delta since changed was taken whole: a delta on
    /// the same base needs only itself.
    #[serde(default)]
    base_whole: bool,
    /// The newest format the device reads.
    #[serde(default = "first")]
    reads: u32,
    /// It's in a format this device can't read.
    #[serde(default)]
    newer: bool,
    /// The format it's in.
    #[serde(default = "first")]
    f: u32,
    /// What the bucket's list said of it, and of its base, when they were taken: something
    /// written in their place is read again rather than taken as known.
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    base_tag: Option<String>,
}

/// Whether what the list says of an object now is what it said when it was taken. A store that
/// can't say (`None` now) leaves only the number to go by.
fn same_tag(now: Option<&Option<String>>, then: &Option<String>) -> bool {
    match now {
        Some(None) => true,
        Some(now) => now == then,
        None => false,
    }
}

/// What `latest_own` found: this device's publication, all of it, and its base.
struct Found {
    view: Manifest,
    base: Base,
    since_base: BTreeSet<String>,
    files_since_base: BTreeSet<String>,
}

/// One document's growth, read and checked, before it goes up.
struct Grown {
    doc: String,
    path: String,
    segments: Vec<GrownSegment>,
    /// It holds writing (an edit, or text this device found), not just bookkeeping.
    writing: bool,
}

struct GrownSegment {
    name: String,
    /// Where what was published of it ends.
    end: u64,
    ino: u64,
    /// The whole records after `end`.
    bytes: Vec<u8>,
}

/// One document's growth, sent.
struct Sent {
    doc: String,
    entry: DocEntry,
    files: Vec<(String, u64)>,
    chunks: usize,
}

/// Another device's newest manifest, read and checked, whose documents a pull takes
/// (`take_all`), and what taking them came to.
struct Taking {
    writer: String,
    name: String,
    seq: u64,
    base_seq: u64,
    reads: u32,
    f: u32,
    /// All it says, or (`from_base` false: its base was taken whole before) what changed since.
    docs: BTreeMap<String, DocEntry>,
    /// The documents the manifest itself names (a delta's: what changed since its base).
    delta: BTreeSet<String>,
    from_base: bool,
    /// What was taken of the device before.
    before: Option<Seen>,
    tag: Option<String>,
    base_tag: Option<String>,
    /// Every document taken whole; every one from its base; one in a format this build can't
    /// read.
    whole: bool,
    base_whole: bool,
    newer: bool,
}

/// One device's document in a pull's wave: `i` in `taking`; `ledger`, segment → bytes taken in.
struct Job {
    i: usize,
    doc: String,
    entry: DocEntry,
    ledger: BTreeMap<String, u64>,
}

/// A `Job` done: whether anything came and all of it did (`append_doc`), and whether the ledger
/// changed.
struct Took {
    i: usize,
    doc: String,
    entry: DocEntry,
    ledger: BTreeMap<String, u64>,
    saved: bool,
    took: io::Result<(bool, bool)>,
}

/// What a pull lacks of one segment: where this device's copy ends, and the chunks after it.
struct Wanted {
    segment: String,
    path: PathBuf,
    have: u64,
    chunks: Vec<(u64, u64)>,
}

/// What a sync did.
#[derive(Debug, Default)]
pub struct Report {
    /// Chunks this device sent.
    pub sent: usize,
    /// Documents whose growth was only bookkeeping, held back for a later push.
    pub held: usize,
    /// Pages updated on disk with what other devices wrote.
    pub updated: Vec<PathBuf>,
    /// Pages open here, which their windows take the new writing into.
    pub open: Vec<PathBuf>,
    /// Pages made here from other devices' history.
    pub made: Vec<PathBuf>,
    /// Pages moved beside another that has their place (`aside`).
    pub moved: Vec<PathBuf>,
    /// What couldn't be done, page by page; the rest went on.
    pub problems: Vec<String>,
    /// Files brought, moved aside or removed here with what other devices did (`files`).
    pub files: Vec<PathBuf>,
    /// Parts of files this device sent and brought.
    pub parts_sent: usize,
    pub parts_got: usize,
}

/// The part of a sync state's name that says which connection key it's for (`Sync::state_path`):
/// a keyed hash, which says nothing of the key.
pub fn state_tag(keys: &Keys) -> String {
    keys.name("sync state")[..16].to_owned()
}

/// Where the device `writer` publishes its manifests: `m/<keyed hash>/`, the prefix pile's
/// server binds to the device that first writes under it (`s/b/<device>.json`).
pub fn manifest_prefix(keys: &Keys, writer: &str) -> String {
    format!("m/{}/", keys.name(&format!("w/{writer}")))
}

/// What one of the sync states in a pile's `.pile/sync/` says, for `pile check`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct StateSummary {
    /// Its file's name.
    pub file: String,
    /// The device it's for.
    pub writer: String,
    /// The connection key it's for (`state_tag`); empty for one kept before states were per key.
    pub key_tag: String,
    /// When it was last written (RFC 3339): the last sync that changed anything.
    pub saved: Option<String>,
    /// The number of this device's latest manifest (what it last pushed), and the documents
    /// that names: what other devices get of this one's.
    pub pushed: Option<u64>,
    pub pushed_docs: BTreeSet<String>,
    /// Each other device's manifest last taken (what was last pulled from it), by writer.
    pub pulled: BTreeMap<String, Pulled>,
    /// Bytes of other devices' history taken in, all told.
    pub received_bytes: u64,
    /// Why it couldn't be read, if it couldn't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Pulled {
    /// The device's name, as its manifest gives it.
    pub name: String,
    pub seq: u64,
}

/// Every sync state kept in the pile whose private folder is `private`, by file name. Reads only.
pub fn state_summaries(private: &Path) -> io::Result<Vec<StateSummary>> {
    let dir = private.join("sync");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = file.strip_suffix(".json") else {
            continue;
        };
        let (writer, key_tag) = stem.split_once('.').unwrap_or((stem, ""));
        let saved = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| jiff::Timestamp::try_from(t).ok())
            .map(|t| t.to_string());
        let mut summary = StateSummary {
            file: file.clone(),
            writer: writer.to_owned(),
            key_tag: key_tag.to_owned(),
            saved,
            pushed: None,
            pushed_docs: BTreeSet::new(),
            pulled: BTreeMap::new(),
            received_bytes: 0,
            unreadable: None,
        };
        match std::fs::read(entry.path())
            .map_err(|e| e.to_string())
            .and_then(|bytes| serde_json::from_slice::<State>(&bytes).map_err(|e| e.to_string()))
        {
            Ok(state) => {
                if let Some(published) = &state.published {
                    summary.pushed = Some(published.seq);
                    summary.pushed_docs = published.docs.keys().cloned().collect();
                }
                summary.pulled = state
                    .seen
                    .iter()
                    .map(|(writer, seen)| {
                        let pulled = Pulled {
                            name: seen.name.clone(),
                            seq: seen.seq,
                        };
                        (writer.clone(), pulled)
                    })
                    .collect();
                summary.received_bytes = state
                    .received
                    .values()
                    .flat_map(BTreeMap::values)
                    .flat_map(BTreeMap::values)
                    .sum();
            }
            Err(e) => summary.unreadable = Some(e),
        }
        out.push(summary);
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    Ok(out)
}

pub struct Sync<'a> {
    pile: &'a PileDir,
    store: &'a dyn Store,
    keys: &'a Keys,
    /// This device's name, for pages it moves aside.
    name: String,
    formats: Formats,
    /// Told of each page open here that gained writing, as it does (`on_open`).
    on_open: Option<&'a (dyn Fn(&Path) + std::marker::Sync)>,
    /// What this device keeps of other devices' files.
    keep: files::Keep,
}

/// Own manifests kept in the bucket: a device that finds the newest damaged takes an older one.
const KEEP_MANIFESTS: usize = 10;
/// A delta goes while it's at most 1/`DELTA_SHARE` of its base's size; past that, a full one.
const DELTA_SHARE: usize = 4;
/// How long growth that's only bookkeeping waits for a push with writing in it.
const HOLD_SECS: i64 = 5 * 60;
/// Requests in flight at once, when there are many; and pages landed at once.
const PARALLEL: usize = 8;
/// Reads in flight at once on a pull. Each is a round trip that waits on the bucket (about half
/// a second through pile's Worker from India, `tests/worker_pull.rs`), and up to 64 at once take
/// no longer each, so a first pull goes as fast as there are reads in flight.
pub(crate) const READS: usize = 32;
/// One chunk a wave asked for: its bytes, `None` when the carrier doesn't have it, or the error.
type Fetched = io::Result<Option<Vec<u8>>>;
/// A pull's first wave: the documents written most recently, landed before the rest is asked for.
const FIRST_WAVE: usize = 32;
/// Every later wave: at most this many documents, and about this many bytes of chunks.
const WAVE_DOCS: usize = 512;
const WAVE_BYTES: u64 = 64 << 20;
/// The most one chunk holds; a push sends more as several, split between records.
const MAX_CHUNK: u64 = 32 << 20;
/// Bounds on what a manifest may claim, far past any real pile.
const MAX_DOCS: usize = 1 << 20;
const MAX_SEGMENTS: usize = 1 << 16;
const MAX_CHUNKS: usize = 1 << 16;
const MAX_OBJECTS: usize = 1 << 20;
const MAX_TEXT: usize = 4096;

impl<'a> Sync<'a> {
    pub fn new(pile: &'a PileDir, store: &'a dyn Store, keys: &'a Keys, name: &str) -> Self {
        Sync {
            pile,
            store,
            keys,
            name: name.to_owned(),
            formats: Formats::BUILD,
            on_open: None,
            keep: files::Keep::Everything,
        }
    }

    /// Syncs as a build with other formats would: for tests playing an older or newer pile.
    pub fn with_formats(mut self, formats: Formats) -> Self {
        self.formats = formats;
        self
    }

    /// Tells `tell` of each page open here (`Report::open`) as soon as a pull brings it writing,
    /// so its window takes it in then, not once the whole pull is done (on a first pull, minutes
    /// later for today's page).
    pub fn on_open(mut self, tell: &'a (dyn Fn(&Path) + std::marker::Sync)) -> Self {
        self.on_open = Some(tell);
        self
    }

    /// What this device keeps of the files other devices have (`files::Keep`; every one unless
    /// told).
    pub fn keep(mut self, keep: files::Keep) -> Self {
        self.keep = keep;
        self
    }

    fn writer(&self) -> &str {
        self.pile.writer()
    }

    /// `.pile/sync/<writer>.<keyed hash>.json`: one per connection key (`state_tag`), so a device
    /// that moves to another bucket starts over there rather than taking this one's record for it.
    fn state_path(&self) -> PathBuf {
        self.pile
            .private()
            .join("sync")
            .join(format!("{}.{}.json", self.writer(), state_tag(self.keys)))
    }

    /// Where the state was kept before it was per connection (2026-10-19), read until the first
    /// save under the new name.
    fn old_state_path(&self) -> PathBuf {
        self.pile
            .private()
            .join("sync")
            .join(format!("{}.json", self.writer()))
    }

    fn load_state(&self) -> State {
        std::fs::read(self.state_path())
            .or_else(|_| std::fs::read(self.old_state_path()))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save_state(&self, state: &State) -> io::Result<()> {
        let json = serde_json::to_vec(state).map_err(io::Error::other)?;
        pile_core::save::write_atomic(&self.state_path(), &json)?;
        match std::fs::remove_file(self.old_state_path()) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn manifest_prefix(&self, writer: &str) -> String {
        manifest_prefix(self.keys, writer)
    }

    /// The format this device writes: the newest it writes that every device seen reads.
    fn writing(&self, state: &State) -> u32 {
        self.writing_for(state.seen.values().map(|seen| seen.reads))
    }

    /// The newest format this device writes that every one of `reads` reads.
    fn writing_for(&self, reads: impl Iterator<Item = u32>) -> u32 {
        reads.fold(self.formats.writes, u32::min).max(format::FIRST)
    }

    /// Pushes, then pulls. A push that fails (the server refusing this device's manifests, say)
    /// doesn't keep the other devices' writing out: the pull runs anyway, and then the push's
    /// error is the answer.
    pub fn run(&self, now: &Zoned) -> io::Result<Report> {
        let mut report = Report::default();
        let pushed = self.push(now, &mut report);
        self.pull(now, &mut report)?;
        pushed?;
        Ok(report)
    }

    /// Every page gets a log v2 base and its history moved under this device, so all of them
    /// can be published. Whether every page was reached and opened: until then it's tried again
    /// on every sync.
    fn prepare(&self, now: &Zoned, report: &mut Report) -> bool {
        let (files, problems) = pile_core::files::walk_all(self.pile.root());
        let mut complete = problems.is_empty();
        for problem in problems {
            report
                .problems
                .push(format!("not prepared for sync: {problem}"));
        }
        for rel in files {
            if !is_markdown(&rel) {
                continue;
            }
            let path = self.pile.root().join(&rel);
            match Doc::open(path.clone(), self.pile, now) {
                Ok((doc, _)) => {
                    if let Err(e) = doc.close(now) {
                        complete = false;
                        report.problems.push(format!("{}: {e}", path.display()));
                    }
                }
                // Open in a window: it has its base already.
                Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {}
                Err(e) => {
                    complete = false;
                    report.problems.push(format!("{}: {e}", path.display()));
                }
            }
        }
        complete
    }

    /// Sends what this device's history gained since the last push.
    pub fn push(&self, now: &Zoned, report: &mut Report) -> io::Result<()> {
        let mut state = self.load_state();
        let mut save = false;
        if !state.prepared && self.prepare(now, report) {
            state.prepared = true;
            save = true;
        }
        let private = self.pile.private();
        // After preparing, so the pages it opened are in it.
        let dirty = dirty::take(&private)?;
        match self.push_dirty(now, report, state, save, &dirty) {
            Ok(held) => {
                dirty::put_back(&private, held);
                Ok(())
            }
            Err(e) => {
                match dirty {
                    Dirty::All => dirty::put_back_all(&private),
                    Dirty::Docs(docs) => dirty::put_back(&private, docs),
                }
                Err(e)
            }
        }
    }

    /// `push`, looking at the documents in `dirty` (or every one, when it says so or when what
    /// was published must be worked out again). The documents held back.
    fn push_dirty(
        &self,
        now: &Zoned,
        report: &mut Report,
        mut state: State,
        mut save: bool,
        dirty: &Dirty,
    ) -> io::Result<Vec<String>> {
        let private = self.pile.private();
        let prefix = self.manifest_prefix(self.writer());
        let listed = self.store.list_tagged(&prefix)?;
        let tags: BTreeMap<String, Option<String>> = listed.iter().cloned().collect();
        let own = manifest_names(listed.into_iter().map(|(name, _)| name).collect(), &prefix);
        let in_bucket = own.last().map_or(0, |(seq, _)| *seq);
        let mut walk_all = matches!(dirty, Dirty::All);
        let (mut view, mut publish) = match state.published.take() {
            Some(m) if m.seq == in_bucket => (m, false),
            // The bucket hasn't got what this device published (another bucket, or one rolled
            // back): it all goes again, landing on whichever chunks are still there.
            Some(m) if m.seq > in_bucket => {
                walk_all = true;
                state.base = None;
                state.since_base.clear();
                state.files_since_base.clear();
                let mut fresh = self.fresh();
                fresh.seq = m.seq;
                // Its files' records go again too; their parts are locked where chunks are.
                fresh.files = m.files;
                (fresh, true)
            }
            // No record of what was published, or the bucket has newer from this writer than
            // this device remembers: the bucket's says what was sent, once this device's history
            // is shown to hold it.
            known => {
                walk_all = true;
                match self.latest_own(&own, &prefix, report)? {
                    Some(found) => {
                        self.check_own(&found.view, known.as_ref(), &mut state.files)?;
                        save = true;
                        state.base = Some(found.base);
                        state.since_base = found.since_base;
                        state.files_since_base = found.files_since_base;
                        (found.view, true)
                    }
                    None => {
                        state.base = None;
                        state.since_base.clear();
                        state.files_since_base.clear();
                        (self.fresh(), true)
                    }
                }
            }
        };
        if view.name != self.name {
            view.name = self.name.clone();
            publish = true;
        }
        // The base, as this device wrote it: gone from the bucket, or something else in its
        // place (manifests aren't locked: a leaked token can remove or write over one), and a
        // full one goes again, so a device joining can read this one's.
        if let Some(base) = &state.base {
            let name = format!("{prefix}{:012}", base.seq);
            let tag = tags.get(&name);
            let known = tag.is_some_and(Option::is_some) && same_tag(tag, &base.tag);
            if !known {
                // Seen for the first time since it was written, or the list says another
                // object: what's there must be what was written.
                let holds = tag.is_some()
                    && self
                        .store
                        .get(&name)?
                        .is_some_and(|sealed| digest_hex(&sealed) == base.digest);
                match (holds, &mut state.base) {
                    (true, Some(base)) => base.tag = tag.cloned().flatten(),
                    _ => {
                        state.base = None;
                        publish = true;
                    }
                }
                save = true;
            }
        }

        let log = private.join("log");
        let docs: BTreeSet<String> = if walk_all {
            list_dirs(&log)?.into_iter().collect()
        } else {
            dirty.docs()
        };
        let mut grown = Vec::new();
        // Documents with growth this build can't send yet: looked at again next time.
        let mut waiting = Vec::new();
        for doc in &docs {
            let (found, waits) = self.examine(doc, &view, &mut state.files, &mut save, report)?;
            grown.extend(found);
            if waits {
                waiting.push(doc.clone());
            }
        }
        let gone = self.forget_gone(&log, &mut view, (!walk_all).then_some(&docs));
        if !gone.is_empty() {
            publish = true;
            state.files.retain(|key, _| {
                key.split_once('/').is_some_and(|(doc, segment)| {
                    view.docs
                        .get(doc)
                        .is_some_and(|e| e.segments.contains_key(segment))
                })
            });
        }

        // Files that changed here: their parts go up now, their records with the manifest.
        let (files_changed, files_pushed) = self.push_files(&mut view, report)?;
        publish |= !files_changed.is_empty();
        state.files_since_base.extend(files_changed);

        // Growth that's only bookkeeping waits for writing to go with, or a few minutes
        // (§3.7 item 3): a device taking in another's writing doesn't answer each time.
        let mut held = waiting;
        if !grown.is_empty() && !publish && !grown.iter().any(|g| g.writing) {
            let at = now.timestamp().as_second();
            let since = match state.held_since {
                Some(since) => since,
                None => {
                    state.held_since = Some(at);
                    save = true;
                    at
                }
            };
            if at - since < HOLD_SECS {
                report.held = grown.len();
                held.extend(grown.drain(..).map(|g| g.doc));
            }
        }
        if !grown.is_empty() && state.held_since.take().is_some() {
            save = true;
        }

        let changed = self.upload(&private, &mut view, grown, &mut state.files, report)?;
        publish |= !changed.is_empty();
        state.since_base.extend(changed);
        state.since_base.extend(gone);
        // The format it says, and its log writes: what every device seen reads, never less
        // than the newest in what it has published (no way down from that, §5.8).
        let f = self.writing(&state).max(history_format(&view));
        format::agree(&private, f)?;
        if (view.f, view.reads) != (f, self.formats.reads) {
            (view.f, view.reads) = (f, self.formats.reads);
            publish = true;
        }
        // The newest manifest, as this device wrote it: written over (manifests aren't locked),
        // what it said goes again, or the others never get it. Only when nothing else goes (a new
        // one says everything since its base, the old one with it), only when it isn't the base
        // (checked above), and read only when the list says other than when it was last seen:
        // the push's listing costs no more requests otherwise. A store that can't say (no tag)
        // leaves it unchecked.
        let base_seq = state.base.as_ref().map(|b| b.seq);
        if !publish
            && let Some(latest) = state
                .latest
                .as_mut()
                .filter(|l| l.seq == view.seq && Some(l.seq) != base_seq)
        {
            let name = format!("{prefix}{:012}", latest.seq);
            match tags.get(&name) {
                Some(Some(tag)) if latest.tag.as_ref() == Some(tag) => {}
                Some(None) => {}
                tag => {
                    let holds = tag.is_some()
                        && self
                            .store
                            .get(&name)?
                            .is_some_and(|sealed| digest_hex(&sealed) == latest.digest);
                    if holds {
                        latest.tag = tag.cloned().flatten();
                    } else {
                        publish = true;
                    }
                    save = true;
                }
            }
        }
        if publish || view.seq == 0 {
            view.seq = view.seq.max(in_bucket) + 1;
            let (json, mut base) = self.manifest_bytes(&view, &mut state, &own)?;
            let name = format!("{prefix}{:012}", view.seq);
            let sealed = self.keys.seal(&name, &json)?;
            let digest = if self.store.put_new(&name, &sealed)? {
                digest_hex(&sealed)
            } else {
                // Taken: this device's own earlier try, whose answer was lost, or not.
                let there = self.store.get(&name)?.ok_or_else(|| {
                    io::Error::other(format!("{name} is taken but can't be read yet; try again"))
                })?;
                if self.keys.open(&name, &there).ok().as_deref() != Some(&json[..]) {
                    return Err(forked(&format!(
                        "this device's manifest {} is already in the bucket, different",
                        view.seq
                    )));
                }
                digest_hex(&there)
            };
            if base.seq == view.seq {
                base.digest = digest.clone();
            }
            state.latest = Some(Base {
                seq: view.seq,
                size: json.len(),
                digest,
                tag: None,
                f,
            });
            state.own.insert(view.seq, base.seq);
            state.base = Some(base);
            let prunable = prunable(&own, view.seq, &mut state.own);
            state.published = Some(view);
            self.save_state(&state)?;
            if let Some(view) = &state.published {
                self.files_pushed(view, files_pushed)?;
            }
            self.prune(&prunable, report);
            return Ok(held);
        }
        state.published = Some(view);
        if save {
            self.save_state(&state)?;
        }
        if let Some(view) = &state.published {
            self.files_pushed(view, files_pushed)?;
        }
        Ok(held)
    }

    fn fresh(&self) -> Manifest {
        Manifest {
            f: format::FIRST,
            reads: self.formats.reads,
            writer: self.writer().to_owned(),
            name: String::new(),
            seq: 0,
            base: None,
            docs: BTreeMap::new(),
            gone: BTreeSet::new(),
            files: BTreeMap::new(),
        }
    }

    /// The plaintext of the manifest `view` (everything published) goes up as: a delta on the
    /// latest full one while it's small, else a full one; and the full one it is or builds on.
    fn manifest_bytes(
        &self,
        view: &Manifest,
        state: &mut State,
        own: &[(u64, String)],
    ) -> io::Result<(Vec<u8>, Base)> {
        // A base in a newer format than this manifest's (written before a device that reads
        // only this one was seen) would leave that device unable to take the delta: a full one.
        let base = state
            .base
            .clone()
            .filter(|base| own.iter().any(|(seq, _)| *seq == base.seq) && base.f <= view.f);
        if let Some(base) = base {
            let mut delta = view.header();
            delta.base = Some(base.seq);
            for doc in &state.since_base {
                match view.docs.get(doc) {
                    Some(entry) => {
                        delta.docs.insert(doc.clone(), entry.clone());
                    }
                    None => {
                        delta.gone.insert(doc.clone());
                    }
                }
            }
            for path in &state.files_since_base {
                if let Some(record) = view.files.get(path) {
                    delta.files.insert(path.clone(), record.clone());
                }
            }
            let json = serde_json::to_vec(&delta).map_err(io::Error::other)?;
            if json.len() * DELTA_SHARE <= base.size {
                return Ok((json, base));
            }
        }
        let json = serde_json::to_vec(view).map_err(io::Error::other)?;
        state.since_base.clear();
        state.files_since_base.clear();
        let size = json.len();
        Ok((
            json,
            Base {
                seq: view.seq,
                size,
                digest: String::new(),
                tag: None,
                f: view.f,
            },
        ))
    }

    /// What one document's segments gained, read and checked (`None` if nothing), and whether
    /// some of it waits for a build that can read it. Segments that didn't grow cost a stat;
    /// those that did are read from where they were published to.
    fn examine(
        &self,
        doc: &str,
        view: &Manifest,
        files: &mut BTreeMap<String, u64>,
        save: &mut bool,
        report: &mut Report,
    ) -> io::Result<(Option<Grown>, bool)> {
        let private = self.pile.private();
        let dir = private.join("log").join(doc).join(self.writer());
        if !dir.is_dir() {
            return Ok((None, false));
        }
        // Any of it written by a newer pile on this device: this build can't say what those
        // records name, nor send what came after them, so the page waits here for a pile that
        // can (one that reads it would never write on after it).
        for segment in list_files(&dir)? {
            let path = dir.join(&segment);
            if segment.ends_with(".log") && format::of_file(&path)? > self.formats.reads {
                report.problems.push(format!(
                    "{}: written by a newer version of pile; update pile on this device to send it",
                    path.display()
                ));
                return Ok((None, true));
            }
        }
        let entry = view.docs.get(doc);
        let mut segments = Vec::new();
        for segment in list_files(&dir)? {
            if !segment.ends_with(".log") {
                continue;
            }
            let path = dir.join(&segment);
            let meta = std::fs::metadata(&path)?;
            let chunks = entry
                .and_then(|e| e.segments.get(&segment))
                .map_or(&[][..], Vec::as_slice);
            let end = end_of(chunks);
            if end > 0 {
                let key = format!("{doc}/{segment}");
                let replaced = files.get(&key).is_some_and(|&ino| ino != meta.ino());
                if meta.len() < end || replaced {
                    let digest = entry.and_then(|e| e.digests.get(&segment));
                    if !self.holds_published(&path, doc, &segment, chunks, digest)? {
                        return Err(forked(&format!(
                            "{} no longer starts with what was published of it",
                            path.display()
                        )));
                    }
                }
                if files.insert(key, meta.ino()) != Some(meta.ino()) {
                    *save = true;
                }
            }
            if meta.len() <= end {
                continue;
            }
            let mut bytes = read_from(&path, end)?;
            // Whole records only: the writer may be appending one now.
            let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            if whole == 0 {
                continue;
            }
            bytes.truncate(whole);
            segments.push(GrownSegment {
                name: segment,
                end,
                ino: meta.ino(),
                bytes,
            });
        }
        if segments.is_empty() {
            return Ok((None, false));
        }
        // Only pages in the pile travel: a file elsewhere on this Mac stays here.
        let Some(seen) = log::last_seen(&private, self.writer(), doc)? else {
            return Ok((None, false));
        };
        let Some(path) = relative(self.pile.root(), &seen.path) else {
            return Ok((None, false));
        };
        let renamed = entry.is_some_and(|e| e.path != path);
        let writing = renamed
            || segments
                .iter()
                .any(|s| log::records_in(&s.bytes).iter().any(carries_writing));
        let grown = Grown {
            doc: doc.to_owned(),
            path,
            segments,
            writing,
        };
        Ok((Some(grown), false))
    }

    /// Sends what grew, up to `PARALLEL` documents at once; snapshots before the manifest names
    /// anything. The documents whose entries changed.
    fn upload(
        &self,
        private: &Path,
        view: &mut Manifest,
        grown: Vec<Grown>,
        files: &mut BTreeMap<String, u64>,
        report: &mut Report,
    ) -> io::Result<BTreeSet<String>> {
        let uploaded = Mutex::new(BTreeSet::new());
        let stop = AtomicBool::new(false);
        let jobs: Vec<(Grown, DocEntry)> = grown
            .into_iter()
            .map(|g| {
                let entry = view.docs.get(&g.doc).cloned().unwrap_or_default();
                (g, entry)
            })
            .collect();
        let results = parallel(jobs, |(grown, entry)| {
            // One failed: the push stops; what went up is landed on next time.
            if stop.load(Ordering::SeqCst) {
                return Ok(None);
            }
            let sent = self.upload_doc(private, grown, entry, &uploaded);
            if sent.is_err() {
                stop.store(true, Ordering::SeqCst);
            }
            sent.map(Some)
        });
        let mut changed = BTreeSet::new();
        let mut failed = None;
        for result in results {
            match result {
                Ok(Some(sent)) => {
                    files.extend(sent.files);
                    report.sent += sent.chunks;
                    changed.insert(sent.doc.clone());
                    view.docs.insert(sent.doc, sent.entry);
                }
                Ok(None) => {}
                Err(e) => {
                    failed.get_or_insert(e);
                }
            }
        }
        match failed {
            Some(e) => Err(e),
            None => Ok(changed),
        }
    }

    /// Sends one document's growth: its segments' new bytes as chunks, after the snapshots they
    /// name that haven't gone (`uploaded`: by any document in this push).
    fn upload_doc(
        &self,
        private: &Path,
        grown: Grown,
        mut entry: DocEntry,
        uploaded: &Mutex<BTreeSet<String>>,
    ) -> io::Result<Sent> {
        let dir = private.join("log").join(&grown.doc).join(self.writer());
        entry.path = grown.path;
        let mut files = Vec::new();
        let mut sent = 0;
        for segment in grown.segments {
            let file = dir.join(&segment.name);
            // Its format, from its first line, as it starts going up.
            if segment.end == 0 {
                let f = format::of_segment(&segment.bytes);
                if f > format::FIRST {
                    entry.formats.insert(segment.name.clone(), f);
                }
            }
            let chunks = entry.segments.entry(segment.name.clone()).or_default();
            let mut digest = match entry.digests.get(&segment.name) {
                Some(hex) => blake3::Hash::from_hex(hex).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "a published digest isn't one")
                })?,
                // Published before digests were: this device's history is what it sent.
                None => digest_of(&read_prefix(&file, segment.end)?, chunks),
            };
            let bytes = &segment.bytes;
            let mut at = 0;
            while at < bytes.len() {
                let piece = &bytes[at..at + chunk_len(&bytes[at..])?];
                // The snapshots these records name go up before anything points at them.
                for record in log::records_in(piece) {
                    if let Record::Snap { obj, .. } = record
                        && !entry.objects.contains(&obj)
                    {
                        let first = uploaded
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(obj.clone());
                        if first {
                            self.put_object(private, &obj)?;
                        }
                        entry.objects.insert(obj);
                    }
                }
                let offset = segment.end + at as u64;
                let n = self.put_chunk(&grown.doc, &segment.name, offset, piece)?;
                chunks.push((offset, n as u64));
                digest = chain(&digest, &piece[..n]);
                at += n;
                sent += 1;
            }
            entry
                .digests
                .insert(segment.name.clone(), digest.to_hex().to_string());
            files.push((format!("{}/{}", grown.doc, segment.name), segment.ino));
        }
        Ok(Sent {
            doc: grown.doc,
            entry,
            files,
            chunks: sent,
        })
    }

    /// Writes a chunk of this device's segment at `offset`; how many of `bytes` the chunk there
    /// holds. A chunk already there must be this device's own earlier try (written, though the
    /// bucket's answer was lost), which these bytes start with.
    fn put_chunk(&self, doc: &str, segment: &str, offset: u64, bytes: &[u8]) -> io::Result<usize> {
        let logical = format!("l/{}/{doc}/{segment}/{offset}", self.writer());
        let name = format!("c/{}", self.keys.name(&logical));
        if self
            .store
            .put_new(&name, &self.keys.seal(&logical, bytes)?)?
        {
            return Ok(bytes.len());
        }
        match self.taken(&name, &logical)? {
            Some(there) if !there.is_empty() && bytes.starts_with(&there) => Ok(there.len()),
            _ => Err(forked(&format!(
                "the bucket holds other writing as this device's {doc}/{segment} at {offset}"
            ))),
        }
    }

    fn put_object(&self, private: &Path, obj: &str) -> io::Result<()> {
        let path = log::object_file(private, obj).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, format!("bad object {obj}"))
        })?;
        let bytes = std::fs::read(&path)?;
        if object_id(&bytes) != obj {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("snapshot {obj} is damaged on this device"),
            ));
        }
        let logical = format!("o/{obj}");
        let name = format!("o/{}", self.keys.name(&logical));
        if self
            .store
            .put_new(&name, &self.keys.seal(&logical, &bytes)?)?
            || self.taken(&name, &logical)?.as_deref() == Some(&bytes[..])
        {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "the bucket holds something else as snapshot {obj}, so the pages naming it can't be sent"
        )))
    }

    /// What's at a name this device was about to write, if it opens as `logical`.
    fn taken(&self, name: &str, logical: &str) -> io::Result<Option<Vec<u8>>> {
        let sealed = self.store.get(name)?.ok_or_else(|| {
            io::Error::other(format!("{name} is taken but can't be read yet; try again"))
        })?;
        Ok(self.keys.open(logical, &sealed).ok())
    }

    /// Whether this device's segment still starts with the chunks it published of it: checked
    /// against their digest, or, published before digests were, against the chunks themselves.
    fn holds_published(
        &self,
        path: &Path,
        doc: &str,
        segment: &str,
        chunks: &[(u64, u64)],
        digest: Option<&String>,
    ) -> io::Result<bool> {
        let end = end_of(chunks);
        let bytes = read_prefix(path, end)?;
        if (bytes.len() as u64) < end {
            return Ok(false);
        }
        Ok(match digest {
            Some(hex) => digest_of(&bytes, chunks).to_hex().as_str() == hex,
            None => self.verified_len(self.writer(), doc, segment, chunks, &bytes)? == end,
        })
    }

    /// Checks this device's history holds everything `manifest` (its own, from the bucket) says
    /// it published. A segment that's gone from here is fine only if `known` (what this device
    /// remembers publishing) has it: its history moved to another id, or was set aside as
    /// damaged, after it went. One this device never had is another's writing under its name.
    fn check_own(
        &self,
        manifest: &Manifest,
        known: Option<&Manifest>,
        files: &mut BTreeMap<String, u64>,
    ) -> io::Result<()> {
        let log = self.pile.private().join("log");
        for (doc, entry) in &manifest.docs {
            let dir = log.join(doc).join(self.writer());
            for (segment, chunks) in &entry.segments {
                let path = dir.join(segment);
                let meta = match std::fs::metadata(&path) {
                    Ok(meta) => meta,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        let mine = known
                            .and_then(|k| k.docs.get(doc))
                            .is_some_and(|e| e.segments.contains_key(segment));
                        if mine || chunks.is_empty() {
                            continue;
                        }
                        return Err(forked(&format!(
                            "the bucket has history of {} from this device, which hasn't got it",
                            entry.path
                        )));
                    }
                    Err(e) => return Err(e),
                };
                if !self.holds_published(&path, doc, segment, chunks, entry.digests.get(segment))? {
                    return Err(forked(&format!(
                        "{} doesn't start with what the bucket has of it",
                        path.display()
                    )));
                }
                files.insert(format!("{doc}/{segment}"), meta.ino());
            }
        }
        Ok(())
    }

    /// Leaves out of the manifest the segments gone from here since they were published (a
    /// page's history moved to another id goes again under that one; a segment set aside as
    /// damaged was followed by a fresh one), so it names only history this device has. Other
    /// devices keep what they took. Looks only at `only`, when given. The documents whose
    /// entries changed or went.
    fn forget_gone(
        &self,
        log: &Path,
        manifest: &mut Manifest,
        only: Option<&BTreeSet<String>>,
    ) -> BTreeSet<String> {
        let mut gone = BTreeSet::new();
        // No history here at all (the pile's folder not there just now): nothing is forgotten.
        if !log.is_dir() {
            return gone;
        }
        manifest.docs.retain(|doc, entry| {
            if only.is_some_and(|only| !only.contains(doc)) {
                return true;
            }
            let dir = log.join(doc).join(self.writer());
            let before = entry.segments.len();
            entry
                .segments
                .retain(|segment, _| dir.join(segment).try_exists().unwrap_or(true));
            entry
                .digests
                .retain(|segment, _| entry.segments.contains_key(segment));
            entry
                .formats
                .retain(|segment, _| entry.segments.contains_key(segment));
            let keep = !entry.segments.is_empty() || dir.is_dir();
            if !keep || entry.segments.len() != before {
                gone.insert(doc.clone());
            }
            keep
        });
        gone
    }

    /// This device's newest manifest in the bucket that opens and makes sense, as everything it
    /// says (a delta on its base); damaged newer ones are reported.
    fn latest_own(
        &self,
        own: &[(u64, String)],
        prefix: &str,
        report: &mut Report,
    ) -> io::Result<Option<Found>> {
        for (seq, name) in own.iter().rev() {
            let (manifest, size, digest) = match self.load_manifest(name, prefix, *seq) {
                Ok(Got::Manifest(manifest, size, digest)) => (manifest, size, digest),
                Ok(Got::Newer(head)) => {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!(
                            "this device's own manifest {} is in a newer format of pile's sync \
                             ({}); update pile on this device to sync again",
                            head.seq, head.f
                        ),
                    ));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    report.problems.push(format!("skipped: {e}"));
                    continue;
                }
                Err(e) => return Err(e),
            };
            let Some(base_seq) = manifest.base else {
                let base = Base {
                    seq: manifest.seq,
                    size,
                    digest,
                    tag: None,
                    f: manifest.f,
                };
                return Ok(Some(Found {
                    view: manifest,
                    base,
                    since_base: BTreeSet::new(),
                    files_since_base: BTreeSet::new(),
                }));
            };
            match self.load_base(prefix, base_seq) {
                Ok(Got::Manifest(base, size, digest)) => {
                    let since_base = manifest
                        .docs
                        .keys()
                        .chain(&manifest.gone)
                        .cloned()
                        .collect();
                    let files_since_base = manifest.files.keys().cloned().collect();
                    let f = base.f;
                    return Ok(Some(Found {
                        view: manifest.on(base),
                        base: Base {
                            seq: base_seq,
                            size,
                            digest,
                            tag: None,
                            f,
                        },
                        since_base,
                        files_since_base,
                    }));
                }
                Ok(Got::Newer(_)) => {
                    report
                        .problems
                        .push(format!("skipped: {name}: its base is in a newer format"));
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    report.problems.push(format!("skipped: {name}: its base: {e}"));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// The full manifest number `seq` under `prefix`, which a delta builds on.
    fn load_base(&self, prefix: &str, seq: u64) -> io::Result<Got> {
        let name = format!("{prefix}{seq:012}");
        match self.load_manifest(&name, prefix, seq)? {
            Got::Manifest(m, _, _) if m.base.is_some() => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{name}: a delta's base isn't a full manifest"),
            )),
            got => Ok(got),
        }
    }

    /// The manifest at `name` (listed under `prefix` as number `seq`), opened and checked.
    /// `NotFound` if it went; `InvalidData`, saying why, if it doesn't open or make sense; one
    /// in a format this device can't read is `Got::Newer`, its writer checked.
    fn load_manifest(&self, name: &str, prefix: &str, seq: u64) -> io::Result<Got> {
        let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {why}"));
        let sealed = self
            .store
            .get(name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} went")))?;
        let json = self
            .keys
            .open(name, &sealed)
            .map_err(|_| bad("it doesn't open with this pile's key"))?;
        let head: Head = serde_json::from_slice(&json).map_err(|_| bad("it isn't a manifest"))?;
        if head.f > self.formats.reads {
            if !pile_core::device::is_writer(&head.writer)
                || self.manifest_prefix(&head.writer) != prefix
            {
                return Err(bad("it's under another device's name"));
            }
            if head.seq != seq {
                return Err(bad("its number isn't its name's"));
            }
            return Ok(Got::Newer(head));
        }
        let manifest: Manifest =
            serde_json::from_slice(&json).map_err(|_| bad("it isn't a manifest"))?;
        self.validate(&manifest, prefix, seq).map_err(bad)?;
        Ok(Got::Manifest(manifest, json.len(), digest_hex(&sealed)))
    }

    /// Whether a manifest's claims are ones its writer could make: its own name, numbers in
    /// order, and chunks that tile each segment from the start. Page paths are checked page by
    /// page as they're taken (`safe_relative`).
    fn validate(&self, m: &Manifest, prefix: &str, seq: u64) -> Result<(), &'static str> {
        if !pile_core::device::is_writer(&m.writer) {
            return Err("its writer isn't one");
        }
        if self.manifest_prefix(&m.writer) != prefix {
            return Err("it's under another device's name");
        }
        if m.seq != seq {
            return Err("its number isn't its name's");
        }
        if m.f < format::FIRST || m.reads < m.f {
            return Err("its formats don't make sense");
        }
        if history_format(m) > m.f {
            return Err("it says an older format than the history it names");
        }
        match m.base {
            Some(base) if base == 0 || base >= m.seq => return Err("its base isn't before it"),
            None if !m.gone.is_empty() => return Err("a full manifest names pages gone"),
            _ => {}
        }
        if m.name.len() > MAX_TEXT || m.docs.len() > MAX_DOCS || m.gone.len() > MAX_DOCS {
            return Err("it's too big");
        }
        for doc in &m.gone {
            if !safe_id(doc) || doc.len() > MAX_TEXT || m.docs.contains_key(doc) {
                return Err("a page gone isn't one");
            }
        }
        for (doc, entry) in &m.docs {
            if !safe_id(doc) || doc.len() > MAX_TEXT {
                return Err("a document id isn't one");
            }
            if entry.path.len() > MAX_TEXT {
                return Err("a page's path is too long");
            }
            if entry.segments.len() > MAX_SEGMENTS
                || entry.objects.len() > MAX_OBJECTS
                || entry.digests.len() > entry.segments.len()
            {
                return Err("a document has too many parts");
            }
            for (segment, chunks) in &entry.segments {
                if segment.len() > MAX_TEXT || !segment.strip_suffix(".log").is_some_and(safe_id) {
                    return Err("a segment name isn't one");
                }
                if chunks.len() > MAX_CHUNKS {
                    return Err("a segment has too many chunks");
                }
                let mut end: u64 = 0;
                for &(offset, len) in chunks {
                    if offset != end || len == 0 || len > MAX_CHUNK {
                        return Err("a segment's chunks overlap, leave a gap or are too long");
                    }
                    end = end.checked_add(len).ok_or("a segment's chunks overflow")?;
                }
            }
            for (segment, digest) in &entry.digests {
                if !entry.segments.contains_key(segment) || !is_hex(digest, 64) {
                    return Err("a segment's digest isn't one");
                }
            }
            for (segment, &f) in &entry.formats {
                if !entry.segments.contains_key(segment) || f <= format::FIRST {
                    return Err("a segment's format isn't one");
                }
            }
            if !entry.objects.iter().all(|obj| is_object_id(obj)) {
                return Err("a snapshot id isn't one");
            }
        }
        files::validate(&m.writer, &m.files)?;
        Ok(())
    }

    /// Removes this device's old manifests (`prunable`), saying what couldn't be.
    fn prune(&self, names: &[String], report: &mut Report) {
        for name in names {
            if let Err(e) = self.store.delete(name) {
                report
                    .problems
                    .push(format!("an old manifest wasn't removed: {e}"));
            }
        }
    }

    /// Takes what the other devices published.
    pub fn pull(&self, now: &Zoned, report: &mut Report) -> io::Result<()> {
        let mut state = self.load_state();
        let mut save = false;
        let mut taken = Vec::new();
        let pulled = self.pull_manifests(&mut state, &mut save, &mut taken, now, report);
        // What came is kept track of even if the bucket stopped answering part way.
        if save {
            self.save_state(&state)?;
        }
        // Files: what every path holds, from the records known now, brought or noted here (and
        // tried again each pull, so one that couldn't be brought comes later).
        let empty = BTreeMap::new();
        let own = state.published.as_ref().map_or(&empty, |m| &m.files);
        let settled = self.settle_files(own, taken, report);
        pulled?;
        settled?;
        // The format this pile's history is written in follows what every device reads, never
        // below the newest in what it has published.
        let published = state.published.as_ref().map_or(format::FIRST, history_format);
        format::agree(&self.pile.private(), self.writing(&state).max(published))?;
        Ok(())
    }

    /// Brings every other device's newest good manifest's chunks, and lands the pages that
    /// gained writing as they come (`take_all`).
    fn pull_manifests(
        &self,
        state: &mut State,
        save: &mut bool,
        taken: &mut Vec<files::TakenFiles>,
        now: &Zoned,
        report: &mut Report,
    ) -> io::Result<()> {
        let own = self.manifest_prefix(self.writer());
        let mut listed: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
        // What the list says of each object (`Store::list_tagged`).
        let mut tags = BTreeMap::new();
        for (name, tag) in self.store.list_tagged("m/")? {
            if let Some((prefix, seq)) = manifest_name(&name)
                && prefix != own
            {
                listed
                    .entry(prefix.to_owned())
                    .or_default()
                    .push((seq, name.clone()));
                tags.insert(name, tag);
            }
        }
        // Which remembered device each prefix is.
        let mut known = BTreeMap::new();
        for (writer, seen) in &state.seen {
            let prefix = self.manifest_prefix(writer);
            if !listed.contains_key(&prefix) {
                report.problems.push(format!(
                    "{}: what it published is gone from the bucket",
                    seen.name
                ));
            }
            known.insert(prefix, writer.clone());
        }
        // What this device took of each device's file records: read again if it isn't what was
        // taken of the device (a build from before files, or a lost index).
        let files_taken = self.files_taken();
        let mut taking = Vec::new();
        for (prefix, mut names) in listed {
            names.sort();
            let mut before = known.get(&prefix).and_then(|w| state.seen.get(w)).cloned();
            let newest = names.last().map_or(0, |(seq, _)| *seq);
            if let Some(before) = &mut before {
                // An older number than one taken is a rollback, as it would be read.
                if newest < before.seq {
                    report.problems.push(rolled_back(&before.name, newest, before.seq));
                    continue;
                }
                // The same number, but something else in its place (manifests aren't locked):
                // read again rather than taken as known.
                let newest_name = names.last().map(|(_, name)| name.as_str()).unwrap_or("");
                let same = same_tag(tags.get(newest_name), &before.tag);
                // (Still newer than this build reads: one updated since reads it now.)
                if newest == before.seq && before.newer && before.f > self.formats.reads && same {
                    report.problems.push(update_to_get(&before.name));
                    continue;
                }
                // This device's copy of their history changed outside sync (cut short, added
                // to): everything they published is read again, which puts it right.
                let writer = &known[&prefix];
                if !self.copies_intact(writer, state.received.get(writer))? {
                    before.whole = false;
                    before.base_whole = false;
                }
                match files_taken.get(writer) {
                    Some(&(seq, base)) => {
                        if base != before.base {
                            before.base_whole = false;
                        }
                        if seq != before.seq {
                            before.whole = false;
                        }
                    }
                    None => {
                        before.whole = false;
                        before.base_whole = false;
                    }
                }
                // The base taken whole, something else written in its place since: read again.
                // (One gone from the bucket is no matter here: what it said is.)
                let base_name = format!("{prefix}{:012}", before.base);
                if let Some(tag) = tags.get(&base_name)
                    && !same_tag(Some(tag), &before.base_tag)
                {
                    before.base_whole = false;
                }
                // Nothing new (§3.7 item 1): the list says so without reading anything.
                if newest == before.seq && before.whole && same {
                    continue;
                }
            }
            let Some(got) = self.newest_usable(&prefix, &names, before.as_ref(), report)? else {
                continue;
            };
            let tag_of = |seq: u64| {
                names
                    .iter()
                    .find(|(s, _)| *s == seq)
                    .and_then(|(_, name)| tags.get(name).cloned().flatten())
            };
            let (manifest, base) = match got {
                (Got::Newer(head), _) => {
                    if let Some(before) = &before
                        && before.seq > head.seq
                    {
                        report.problems.push(rolled_back(&before.name, head.seq, before.seq));
                        continue;
                    }
                    report.problems.push(update_to_get(&head.name));
                    let seen = Seen {
                        seq: head.seq,
                        name: head.name,
                        base: before.as_ref().map_or(0, |b| b.base),
                        whole: false,
                        base_whole: before.as_ref().is_some_and(|b| b.base_whole),
                        reads: head.reads,
                        newer: true,
                        f: head.f,
                        tag: tag_of(head.seq),
                        base_tag: before.as_ref().and_then(|b| b.base_tag.clone()),
                    };
                    if before.as_ref() != Some(&seen) {
                        state.seen.insert(head.writer, seen);
                        *save = true;
                    }
                    continue;
                }
                (Got::Manifest(manifest, _, _), base) => (manifest, base),
            };
            let base_seq = manifest.base.unwrap_or(manifest.seq);
            if let Some(before) = &before {
                if before.seq > manifest.seq {
                    report.problems.push(rolled_back(&manifest.name, manifest.seq, before.seq));
                    continue;
                }
                if before.base > base_seq {
                    report.problems.push(format!(
                        "{}: the bucket's latest from it ({}) builds on an older one ({}) than \
                         one taken before ({}), so it wasn't taken",
                        manifest.name, manifest.seq, base_seq, before.base
                    ));
                    continue;
                }
            }
            // What to look at: everything, or, on a base already taken whole, what changed since.
            let delta: BTreeSet<String> = manifest.docs.keys().cloned().collect();
            let (tag, base_tag) = (tag_of(manifest.seq), tag_of(base_seq));
            let (writer, name, seq, reads, f) =
                (manifest.writer.clone(), manifest.name.clone(), manifest.seq, manifest.reads, manifest.f);
            let (docs, files, from_base) = match (manifest.base, base) {
                (None, _) => (manifest.docs, manifest.files, true),
                (Some(_), None) => (manifest.docs, manifest.files, false),
                (Some(_), Some(base)) => {
                    let full = manifest.on(base);
                    (full.docs, full.files, true)
                }
            };
            taken.push(files::TakenFiles {
                writer: writer.clone(),
                name: name.clone(),
                seq,
                base: base_seq,
                files,
                whole: from_base,
            });
            taking.push(Taking {
                writer,
                name,
                seq,
                base_seq,
                reads,
                f,
                docs,
                delta,
                from_base,
                before,
                tag,
                base_tag,
                whole: true,
                base_whole: true,
                newer: false,
            });
        }
        let took = self.take_all(&mut taking, state, save, now, report);
        for t in taking {
            let seen = Seen {
                seq: t.seq,
                name: t.name,
                base: t.base_seq,
                whole: t.whole,
                base_whole: if t.from_base {
                    t.base_whole
                } else {
                    t.before.as_ref().is_some_and(|b| b.base_whole)
                },
                reads: t.reads,
                newer: false,
                f: t.f,
                tag: t.tag,
                base_tag: if t.from_base {
                    t.base_tag
                } else {
                    t.before.as_ref().and_then(|b| b.base_tag.clone())
                },
            };
            if t.before.as_ref() != Some(&seen) {
                state.seen.insert(t.writer, seen);
                *save = true;
            }
        }
        took
    }

    /// The newest of a device's manifests (`names`, oldest first) that can be taken, with the
    /// base it builds on unless that was taken whole already (`before`); damaged ones are
    /// skipped and said.
    fn newest_usable(
        &self,
        prefix: &str,
        names: &[(u64, String)],
        before: Option<&Seen>,
        report: &mut Report,
    ) -> io::Result<Option<(Got, Option<Manifest>)>> {
        for (seq, name) in names.iter().rev() {
            let manifest = match self.load_manifest(name, prefix, *seq) {
                Ok(Got::Manifest(manifest, size, digest)) => (manifest, size, digest),
                Ok(newer) => return Ok(Some((newer, None))),
                // Pruned between listing and reading: an older one will do until next time.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    report.problems.push(format!("skipped: {e}"));
                    continue;
                }
                Err(e) => return Err(e),
            };
            let Some(base_seq) = manifest.0.base else {
                return Ok(Some((Got::Manifest(manifest.0, manifest.1, manifest.2), None)));
            };
            if before.is_some_and(|b| b.base == base_seq && b.base_whole && !b.newer) {
                return Ok(Some((Got::Manifest(manifest.0, manifest.1, manifest.2), None)));
            }
            match self.load_base(prefix, base_seq) {
                Ok(Got::Manifest(base, _, _)) => {
                    return Ok(Some((
                        Got::Manifest(manifest.0, manifest.1, manifest.2),
                        Some(base),
                    )));
                }
                Ok(newer) => return Ok(Some((newer, None))),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::InvalidData
                    ) =>
                {
                    report.problems.push(format!("skipped: {name}: its base: {e}"));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// Whether this device's copies of `writer`'s segments are as long as what was taken in of
    /// them (`ledger`): a stat each, nothing read.
    fn copies_intact(
        &self,
        writer: &str,
        ledger: Option<&BTreeMap<String, BTreeMap<String, u64>>>,
    ) -> io::Result<bool> {
        let log = self.pile.private().join("log");
        for (doc, segments) in ledger.into_iter().flatten() {
            let dir = log.join(doc).join(writer);
            for (segment, &taken) in segments {
                let len = match std::fs::metadata(dir.join(segment)) {
                    Ok(meta) => meta.len(),
                    Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
                    Err(e) => return Err(e),
                };
                if len != taken {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Brings the chunks of every document the manifests in `taking` name, in waves, the most
    /// recently written first: a wave's chunks are asked for `READS` at once, then the snapshots
    /// their records name, then each document's chunks are appended in order; its pages land
    /// (`land_all`) and what was taken is saved before the next wave. So on a first pull today's
    /// page and the days before it are there in a few round trips, and a pull cut short keeps
    /// what it took. Sets each manifest's `whole` (every document taken whole), `base_whole`
    /// (every one from its base) and `newer`.
    fn take_all(
        &self,
        taking: &mut [Taking],
        state: &mut State,
        save: &mut bool,
        now: &Zoned,
        report: &mut Report,
    ) -> io::Result<()> {
        let private = self.pile.private();
        let mut docs: BTreeMap<String, Vec<(usize, DocEntry)>> = BTreeMap::new();
        for (i, t) in taking.iter_mut().enumerate() {
            for (doc, entry) in std::mem::take(&mut t.docs) {
                if !safe_relative(&entry.path) {
                    report
                        .problems
                        .push(format!("{}: a page named {:?} was skipped", t.name, entry.path));
                    continue;
                }
                docs.entry(doc).or_default().push((i, entry));
            }
        }
        if docs.is_empty() {
            return Ok(());
        }
        // Pages land as they come, before the state is saved: in the format `pull` agrees once
        // it's all taken (every device seen, those taken as their manifests say), but never newer
        // than this pile writes now, since the state that would raise it isn't saved yet.
        let published = state.published.as_ref().map_or(format::FIRST, history_format);
        let untaken = state.seen.iter().filter(|(w, _)| !taking.iter().any(|t| &t.writer == *w));
        let after = self.writing_for(untaken.map(|(_, seen)| seen.reads).chain(taking.iter().map(|t| t.reads)));
        format::agree(&private, after.max(published).min(format::writing(&private)))?;
        // A segment is named by the day it began (`pile_core::log`): a document's newest says
        // when it was last written.
        let mut docs: Vec<(String, Vec<(usize, DocEntry)>)> = docs.into_iter().collect();
        docs.sort_by_cached_key(|(_, entries)| {
            std::cmp::Reverse(entries.iter().filter_map(|(_, e)| e.segments.keys().next_back()).max().cloned())
        });
        let mut docs = docs.into_iter().peekable();
        let mut most = FIRST_WAVE;
        while docs.peek().is_some() {
            let mut wave = Vec::new();
            let (mut count, mut bytes) = (0, 0);
            while count < most && bytes < WAVE_BYTES {
                let Some((doc, entries)) = docs.next() else {
                    break;
                };
                count += 1;
                for (i, entry) in entries {
                    let ledger = state
                        .received
                        .entry(taking[i].writer.clone())
                        .or_default()
                        .remove(&doc)
                        .unwrap_or_default();
                    bytes += entry
                        .segments
                        .iter()
                        .map(|(s, c)| end_of(c).saturating_sub(ledger.get(s).copied().unwrap_or(0)))
                        .sum::<u64>();
                    wave.push(Job { i, doc: doc.clone(), entry, ledger });
                }
            }
            most = WAVE_DOCS;
            let mut changed = BTreeMap::new();
            for took in self.take_wave(&private, taking, wave) {
                let t = &mut taking[took.i];
                *save |= took.saved;
                let complete = match took.took {
                    Ok((came, complete)) => {
                        if came {
                            changed.insert(took.doc.clone(), (took.entry.path.clone(), t.name.clone()));
                        }
                        complete
                    }
                    Err(e) if e.kind() == io::ErrorKind::Unsupported => {
                        t.newer = true;
                        false
                    }
                    Err(e) => {
                        report.problems.push(format!("{}: {e}", took.entry.path));
                        false
                    }
                };
                if !complete {
                    t.whole = false;
                    if !t.delta.contains(&took.doc) {
                        t.base_whole = false;
                    }
                }
                state.received.entry(t.writer.clone()).or_default().insert(took.doc, took.ledger);
            }
            self.land_all(changed, now, report);
            if std::mem::take(save) {
                self.save_state(state)?;
            }
        }
        for t in taking.iter().filter(|t| t.newer) {
            report.problems.push(update_to_get(&t.name));
        }
        Ok(())
    }

    /// Brings a wave's chunks: where each segment here stands (`received`), then every chunk
    /// missing asked for `READS` at once, then the snapshots their records name that aren't here,
    /// then each document's chunks appended in order (`append_doc`).
    fn take_wave(&self, private: &Path, taking: &[Taking], wave: Vec<Job>) -> Vec<Took> {
        let writer = |job: &Job| taking[job.i].writer.as_str();
        let planned = parallel(wave, |mut job| {
            let mut saved = false;
            let plan = self.plan_doc(private, writer(&job), &job.doc, &job.entry, &mut job.ledger, &mut saved);
            (job, saved, plan)
        });
        let mut asks = Vec::new();
        for (n, (_, _, plan)) in planned.iter().enumerate() {
            for wanted in plan.iter().flatten() {
                for &(offset, len) in &wanted.chunks {
                    asks.push((n, wanted.segment.clone(), offset, len));
                }
            }
        }
        let mut chunks: Vec<BTreeMap<(String, u64), Fetched>> = planned.iter().map(|_| BTreeMap::new()).collect();
        let fetched = parallel_with(READS, asks, |(n, segment, offset, len)| {
            let job = &planned[n].0;
            let got = self.fetch_chunk(writer(job), &job.doc, &segment, offset, len);
            (n, segment, offset, got)
        });
        for (n, segment, offset, got) in fetched {
            chunks[n].insert((segment, offset), got);
        }
        // Asked for ahead, all at once: one that doesn't come is asked for again as its chunk
        // is appended, which says why (`fetch_object`).
        let mut objects = BTreeSet::new();
        for bytes in chunks.iter().flat_map(|c| c.values()).filter_map(|got| got.as_ref().ok()?.as_ref()) {
            for record in log::records_in(bytes) {
                if let Record::Snap { obj, .. } = record
                    && log::object_file(private, &obj).is_some_and(|path| !path.exists())
                {
                    objects.insert(obj);
                }
            }
        }
        parallel_with(READS, objects.into_iter().collect(), |obj: String| {
            let _ahead = self.fetch_object(private, &obj);
        });
        let jobs: Vec<_> = planned.into_iter().zip(chunks).collect();
        parallel(jobs, |((mut job, mut saved, plan), mut got)| {
            let took = plan.and_then(|plan| self.append_doc(private, &job.doc, plan, &mut got, &mut job.ledger, &mut saved));
            Took { i: job.i, doc: job.doc, entry: job.entry, ledger: job.ledger, saved, took }
        })
    }

    /// What of `writer`'s document this device lacks, segment by segment: where its copy stands
    /// (`received`, which puts it right), and the chunks after that. `ledger`: segment → bytes
    /// taken in.
    fn plan_doc(
        &self,
        private: &Path,
        writer: &str,
        doc: &str,
        entry: &DocEntry,
        ledger: &mut BTreeMap<String, u64>,
        save: &mut bool,
    ) -> io::Result<Vec<Wanted>> {
        let dir = private.join("log").join(doc).join(writer);
        let mut plan = Vec::new();
        for (segment, chunks) in &entry.segments {
            let path = dir.join(segment);
            let have = self.received(writer, doc, segment, &path, chunks, ledger.get(segment))?;
            if ledger.get(segment) != Some(&have) {
                ledger.insert(segment.clone(), have);
                *save = true;
            }
            let chunks = chunks.iter().copied().filter(|&(offset, len)| offset + len > have).collect();
            plan.push(Wanted { segment: segment.clone(), path, have, chunks });
        }
        Ok(plan)
    }

    /// Appends a device's chunks of a document (`got`, as `take_wave` fetched them) to the
    /// segments `plan` names, whole, in order, each after the snapshots its records name.
    /// Whether anything came, and whether all of it did (a chunk not in the bucket yet waits for
    /// next time). A segment in a format this device can't read is `Unsupported`, and nothing
    /// more of it is taken.
    fn append_doc(
        &self,
        private: &Path,
        doc: &str,
        plan: Vec<Wanted>,
        got: &mut BTreeMap<(String, u64), io::Result<Option<Vec<u8>>>>,
        ledger: &mut BTreeMap<String, u64>,
        save: &mut bool,
    ) -> io::Result<(bool, bool)> {
        let mut came = false;
        let mut complete = true;
        for Wanted { segment, path, mut have, chunks } in plan {
            for (offset, len) in chunks {
                if offset != have {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{segment}'s chunks don't line up with what came before"),
                    ));
                }
                let fetched = got.remove(&(segment.clone(), offset)).expect("every chunk wanted was asked for");
                let Some(bytes) = fetched? else {
                    // Not in the bucket yet: next time.
                    complete = false;
                    break;
                };
                if offset == 0 && format::of_segment(&bytes) > self.formats.reads {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        format!("{segment} is in a newer format"),
                    ));
                }
                let records = log::records_in(&bytes);
                for record in &records {
                    if let Record::Snap { obj, .. } = record {
                        self.fetch_object(private, obj)?;
                    }
                }
                append(&path, &bytes)?;
                have += len;
                ledger.insert(segment.clone(), have);
                *save = true;
                // Their opening, saving and taking in don't change the text here; only their
                // edits do (so two devices don't keep answering each other's bookkeeping).
                came |= records.iter().any(|r| matches!(r, Record::Edit { .. }));
            }
        }
        // A page this device hasn't got yet is made here whatever came.
        let here = private.join("log").join(doc).join(self.writer());
        Ok((came || !here.exists(), complete))
    }

    /// Lands each page that gained writing (`land`): up to `PARALLEL` side by side, documents
    /// for one place one after another. `changed`: document → (its path, the device's name).
    /// A page open here is told at once (`on_open`).
    fn land_all(&self, changed: BTreeMap<String, (String, String)>, now: &Zoned, report: &mut Report) {
        let mut places: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
        for (doc, (path, from)) in changed {
            places.entry(path).or_default().push((doc, from));
        }
        let landed = parallel(places.into_iter().collect(), |(path, docs)| {
            let mut landed = Report::default();
            for (doc, from) in docs {
                if let Err(e) = self.land(&doc, &path, &from, now, &mut landed) {
                    landed.problems.push(format!("{path}: {e}"));
                }
            }
            landed
        });
        for landed in landed {
            if let Some(tell) = self.on_open {
                landed.open.iter().for_each(|path| tell(path));
            }
            report.updated.extend(landed.updated);
            report.open.extend(landed.open);
            report.made.extend(landed.made);
            report.moved.extend(landed.moved);
            report.problems.extend(landed.problems);
        }
    }

    /// How much of `writer`'s segment at `path` is theirs, whole chunks, having put it right:
    /// bytes past what was taken in are cut off; a file shorter than that, or one from before
    /// sync kept track (`taken`: `None`), is checked against their chunks and cut after the
    /// last that matches.
    fn received(
        &self,
        writer: &str,
        doc: &str,
        segment: &str,
        path: &Path,
        chunks: &[(u64, u64)],
        taken: Option<&u64>,
    ) -> io::Result<u64> {
        let len = match std::fs::metadata(path) {
            Ok(meta) => meta.len(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
            Err(e) => return Err(e),
        };
        match taken {
            Some(&n) if len == n => Ok(n),
            Some(&n) if len > n => {
                truncate(path, n)?;
                Ok(n)
            }
            _ if len == 0 => Ok(0),
            _ => {
                let bytes = std::fs::read(path)?;
                let good = self.verified_len(writer, doc, segment, chunks, &bytes)?;
                if good != len {
                    truncate(path, good)?;
                }
                Ok(good)
            }
        }
    }

    /// How far `bytes` (`writer`'s segment as this device has it) matches their chunks, chunk by
    /// chunk from the start.
    fn verified_len(
        &self,
        writer: &str,
        doc: &str,
        segment: &str,
        chunks: &[(u64, u64)],
        bytes: &[u8],
    ) -> io::Result<u64> {
        let mut good = 0;
        for &(offset, len) in chunks {
            let Some(here) = usize::try_from(offset + len)
                .ok()
                .and_then(|end| bytes.get(offset as usize..end))
            else {
                break;
            };
            match self.fetch_chunk(writer, doc, segment, offset, len)? {
                Some(there) if there == here => good = offset + len,
                _ => break,
            }
        }
        Ok(good)
    }

    /// `writer`'s chunk of a segment at `offset`, opened and checked; `None` if it isn't in the
    /// bucket.
    fn fetch_chunk(
        &self,
        writer: &str,
        doc: &str,
        segment: &str,
        offset: u64,
        len: u64,
    ) -> io::Result<Option<Vec<u8>>> {
        let logical = format!("l/{writer}/{doc}/{segment}/{offset}");
        let name = format!("c/{}", self.keys.name(&logical));
        let Some(sealed) = self.store.get(&name)? else {
            return Ok(None);
        };
        let bytes = self.keys.open(&logical, &sealed)?;
        if bytes.len() as u64 != len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{logical} isn't {len} bytes"),
            ));
        }
        Ok(Some(bytes))
    }

    /// Brings the snapshot `obj` unless it's here, checked against its id.
    fn fetch_object(&self, private: &Path, obj: &str) -> io::Result<()> {
        let path = log::object_file(private, obj).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, format!("bad snapshot id {obj}"))
        })?;
        if path.exists() {
            return Ok(());
        }
        let logical = format!("o/{obj}");
        let name = format!("o/{}", self.keys.name(&logical));
        let Some(sealed) = self.store.get(&name)? else {
            return Err(io::Error::other(format!(
                "snapshot {obj} isn't in the bucket yet"
            )));
        };
        let text = String::from_utf8(self.keys.open(&logical, &sealed)?)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "a snapshot isn't text"))?;
        if log::store_object(private, &text)? != obj {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("snapshot {obj} doesn't match its name"),
            ));
        }
        Ok(())
    }

    /// A page whose history gained another device's writing: updated on disk, made here, or
    /// left to its window if it's open.
    fn land(
        &self,
        doc: &str,
        rel: &str,
        from: &str,
        now: &Zoned,
        report: &mut Report,
    ) -> io::Result<()> {
        let path = self.pile.root().join(rel);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let Some(text) = text else {
            match doc::create_from_elsewhere(&path, self.pile, doc, now) {
                Ok(true) => report.made.push(path),
                Ok(false) => {}
                // Open here before its first keystroke (the day page the app shows): its window
                // takes it in (`Doc::take_in`).
                Err(e) if e.kind() == io::ErrorKind::ResourceBusy => report.open.push(path),
                Err(e) => return Err(e),
            }
            return Ok(());
        };
        let here = doc_id(&Page::parse(&text), &path, self.pile);
        if here == doc {
            return self.update(&path, now, report);
        }
        // Two pages for one place (day pages started on two devices before their ids came
        // from the date): the earlier keeps it, the later goes beside it, on every device. A
        // page started before ids came from the date keeps its place over one that has the
        // date's id, so the day you'd already been writing in stays where it was.
        let rank = |id: &str| {
            (
                self.pile
                    .day_of(&path)
                    .is_some_and(|d| pile_core::page::day_id(d).to_string() == id),
                id.to_owned(),
            )
        };
        if rank(doc) < rank(&here) {
            let aside = aside(&path, &self.name);
            if doc::move_page(&path, &aside, self.pile, now)? {
                report.moved.push(aside);
            }
            if doc::create_from_elsewhere(&path, self.pile, doc, now)? {
                report.made.push(path);
            }
        } else {
            let aside = aside(&path, from);
            match std::fs::read_to_string(&aside) {
                Ok(there) if doc_id(&Page::parse(&there), &aside, self.pile) == doc => {
                    self.update(&aside, now, report)?;
                }
                Ok(_) => {}
                Err(_) => {
                    if doc::create_from_elsewhere(&aside, self.pile, doc, now)? {
                        report.made.push(aside);
                    }
                }
            }
        }
        Ok(())
    }

    fn update(&self, path: &Path, now: &Zoned, report: &mut Report) -> io::Result<()> {
        match Doc::open(path.to_owned(), self.pile, now) {
            // Opening takes the new writing in and saves it.
            Ok((doc, _)) => {
                doc.close(now)?;
                report.updated.push(path.to_owned());
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                report.open.push(path.to_owned());
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

/// Of this device's manifests listed before this push (`own`) and the one it just wrote
/// (`newest`), those to remove: all but the newest `KEEP_MANIFESTS` and the full ones they build
/// on (`bases`, which forgets the removed). None while a kept one's base isn't known (this
/// device's record of them was lost): they go once newer ones say.
fn prunable(own: &[(u64, String)], newest: u64, bases: &mut BTreeMap<u64, u64>) -> Vec<String> {
    let kept: Vec<u64> = own
        .iter()
        .rev()
        .take(KEEP_MANIFESTS - 1)
        .map(|(seq, _)| *seq)
        .chain([newest])
        .collect();
    let mut needed: BTreeSet<u64> = kept.iter().copied().collect();
    for seq in &kept {
        match bases.get(seq) {
            Some(base) => {
                needed.insert(*base);
            }
            None => return Vec::new(),
        }
    }
    bases.retain(|seq, _| needed.contains(seq));
    own.iter()
        .filter(|(seq, _)| !needed.contains(seq))
        .map(|(_, name)| name.clone())
        .collect()
}

/// Whether a record of this device's own carries writing another device needs now: an edit, or
/// the text a history starts from when this device found it (not when it came from others).
fn carries_writing(record: &Record) -> bool {
    match record {
        Record::Edit { .. } => true,
        Record::Snap { why, v, .. } => match why {
            SnapWhy::Base => v.is_none(),
            SnapWhy::First => true,
            SnapWhy::Segment | SnapWhy::Every | SnapWhy::Ext | SnapWhy::Damaged => false,
        },
        Record::Merge { .. }
        | Record::Save { .. }
        | Record::Open { .. }
        | Record::Close { .. }
        | Record::Move { .. } => false,
    }
}

fn rolled_back(name: &str, latest: u64, taken: u64) -> String {
    format!(
        "{name}: the bucket's latest from it ({latest}) is older than one taken before ({taken}), \
         so it wasn't taken"
    )
}

fn update_to_get(name: &str) -> String {
    format!(
        "{name} writes a newer format of pile's sync: update pile on this device to get its writing"
    )
}

/// `work` on every item, up to `PARALLEL` at once (one thread when there's one item); the
/// results in the items' order.
fn parallel<T: Send, R: Send>(items: Vec<T>, work: impl Fn(T) -> R + std::marker::Sync) -> Vec<R> {
    parallel_with(PARALLEL, items, work)
}

/// `parallel`, up to `lanes` at once.
fn parallel_with<T: Send, R: Send>(lanes: usize, items: Vec<T>, work: impl Fn(T) -> R + std::marker::Sync) -> Vec<R> {
    let n = items.len();
    if n <= 1 {
        return items.into_iter().map(work).collect();
    }
    let queue = Mutex::new(items.into_iter().enumerate());
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..n).map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..lanes.min(n) {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((i, item)) = next else {
                        break;
                    };
                    let result = work(item);
                    results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(result);
                }
            });
        }
    });
    results
        .into_inner()
        .unwrap_or_else(|e| e.into_inner())
        .into_iter()
        .map(|r| r.expect("every item was worked"))
        .collect()
}

/// This device's history and what the bucket has from it disagree: sending more would publish
/// two histories under one writer, which no device could take in. Sync stops instead.
fn forked(what: &str) -> io::Error {
    io::Error::other(format!(
        "{what}. Either another device is syncing as this one (a copy of this one's disk or app \
         data), or this device's pile was restored from an earlier copy. Nothing more is sent from \
         here, so what the other devices have stays intact."
    ))
}

/// Manifest names under `prefix`, by number.
fn manifest_names(names: Vec<String>, prefix: &str) -> Vec<(u64, String)> {
    let mut out: Vec<(u64, String)> = names
        .into_iter()
        .filter_map(|name| {
            let (p, seq) = manifest_name(&name)?;
            (p == prefix).then_some((seq, name))
        })
        .collect();
    out.sort();
    out
}

/// `m/<32 hex>/<digits>` as (`m/<32 hex>/`, its number).
fn manifest_name(name: &str) -> Option<(&str, u64)> {
    let rest = name.strip_prefix("m/")?;
    let (writer, seq) = rest.split_once('/')?;
    if !is_hex(writer, 32) || seq.is_empty() || !seq.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((&name[..2 + writer.len() + 1], seq.parse().ok()?))
}

/// Where a segment's published chunks end.
fn end_of(chunks: &[(u64, u64)]) -> u64 {
    chunks.last().map_or(0, |(offset, len)| offset + len)
}

/// The digest after one more chunk: BLAKE3 of the previous digest and the chunk.
fn chain(previous: &blake3::Hash, chunk: &[u8]) -> blake3::Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(previous.as_bytes());
    hasher.update(chunk);
    hasher.finalize()
}

/// The digest of a segment's `chunks`, read from `bytes` (from the segment's start); the first
/// chunk's previous digest is all zeroes.
fn digest_of(bytes: &[u8], chunks: &[(u64, u64)]) -> blake3::Hash {
    chunks
        .iter()
        .fold(blake3::Hash::from([0; 32]), |digest, &(offset, len)| {
            let range = offset as usize..(offset + len) as usize;
            chain(&digest, bytes.get(range).unwrap_or_default())
        })
}

/// How much of `bytes` (whole records) the next chunk takes: all of it, or as many records as
/// fit in `MAX_CHUNK`.
fn chunk_len(bytes: &[u8]) -> io::Result<usize> {
    if bytes.len() as u64 <= MAX_CHUNK {
        return Ok(bytes.len());
    }
    bytes[..MAX_CHUNK as usize]
        .iter()
        .rposition(|&b| b == b'\n')
        .map(|i| i + 1)
        .ok_or_else(|| io::Error::other("a record too long to send"))
}

/// The file's bytes from `offset` on.
fn read_from(path: &Path, offset: u64) -> io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// The file's first `len` bytes, or all of it if it's shorter.
fn read_prefix(path: &Path, len: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?.take(len).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// BLAKE3 of an object's bytes as the bucket holds them, in hex.
fn digest_hex(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn object_id(bytes: &[u8]) -> String {
    format!("b3:{}", blake3::hash(bytes).to_hex())
}

fn is_object_id(id: &str) -> bool {
    id.strip_prefix("b3:").is_some_and(|hex| is_hex(hex, 64))
}

/// `len` lowercase hex digits.
fn is_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `day.md` beside itself as `day.<device>.md`: a stem of the page, in pile's terms.
fn aside(path: &Path, device: &str) -> PathBuf {
    let slug: String = device
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let slug = if slug.is_empty() {
        "other".to_owned()
    } else {
        slug
    };
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
    path.with_file_name(format!("{stem}.{slug}.md"))
}

fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mdown" | "mkd" | "mdx"
        )
    })
}

/// `path` relative to the pile's folder, with `/`, if it's inside it.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let root = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    let path = path
        .parent()
        .and_then(|p| p.canonicalize().ok())
        .and_then(|p| path.file_name().map(|n| p.join(n)))
        .unwrap_or_else(|| path.to_owned());
    let rel = path.strip_prefix(&root).ok()?;
    let parts: Vec<&str> = rel.iter().map(|p| p.to_str()).collect::<Option<_>>()?;
    Some(parts.join("/"))
}

/// A name from another device that can only name something inside this pile.
fn safe_relative(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.starts_with('/')
        && rel
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != ".." && !p.starts_with('.'))
}

/// A document id or segment name: letters, digits, `-` and `_` only (a folder name).
fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn list_dirs(dir: &Path) -> io::Result<Vec<String>> {
    list(dir, true)
}

fn list_files(dir: &Path) -> io::Result<Vec<String>> {
    list(dir, false)
}

fn list(dir: &Path, dirs: bool) -> io::Result<Vec<String>> {
    let mut out = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(e),
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_type()?.is_dir() == dirs {
            out.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    out.sort();
    Ok(out)
}

/// Appends a whole chunk to another device's segment, durably: the bytes, the file's name in
/// its folder, and every folder made for it in its parent, each fully flushed
/// (`pile_core::save::create_dirs`, `disk::sync_dir`: a plain `fsync` of a folder doesn't reach
/// the disk on APFS).
fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use pile_core::disk::{self, FileOps, Open};
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a segment has no folder"))?;
    pile_core::save::create_dirs(dir)?;
    let new = !disk::exists(path);
    let mut file = disk::open(path, &Open::write().create().append())?;
    file.write_all(bytes)?;
    file.full_sync()?;
    if new {
        disk::sync_dir(dir)?;
    }
    Ok(())
}

/// Cuts another device's segment back to `len` bytes, durably.
fn truncate(path: &Path, len: u64) -> io::Result<()> {
    use pile_core::disk::{self, FileOps, Open};
    let file = disk::open(path, &Open::write())?;
    file.set_len(len)?;
    file.full_sync()
}

#[cfg(test)]
mod tests {
    use pile_core::disk::{self, sim::Sim};

    #[test]
    fn a_segment_appended_in_new_folders_survives_a_power_cut_right_after() {
        let sim = Sim::new();
        let path = sim.root().join("pile/.pile/log/doc/writer/2026-10-30.log");
        super::append(&path, b"chunk").unwrap();
        sim.crash();
        assert_eq!(disk::read(&path).unwrap(), b"chunk");
    }
}
