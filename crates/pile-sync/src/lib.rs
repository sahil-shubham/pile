//! Carrying each device's history of a pile to the others through a bucket (`docs/PLAN-sync.md`,
//! Sync 5). Every device writes only its own history (`log/<doc-id>/<writer>/`), so carrying is
//! copying files nobody else writes:
//!
//! - **Push**: the bytes this device's segments gained since it last pushed go up as write-once
//!   chunks (whole records only), with the snapshot objects they name, then a manifest: every
//!   document this device has history of, where it is in the pile, which chunks hold it, and a
//!   digest of each segment's chunks. A name that's taken is read back: it must hold what this
//!   device would have written (its own earlier try), or sync stops (`forked`).
//! - **Pull**: each other device's newest manifest that opens and makes sense says what it has
//!   (one older than one already taken is a rollback: reported, not taken); the chunks this
//!   device hasn't got are appended, whole, to its copy of that device's segments, after the
//!   snapshots their records name, and each page that changed takes them in
//!   (`pile_core::Doc::take_in`): pages not open here are updated on disk now, open ones by their
//!   window. A page this device hasn't got is made from the others' history.
//!
//! The bucket isn't trusted: everything is sealed on the device (`crypto`), and what comes back
//! is checked before it's used. The devices holding the key are: any of them could write as
//! another (`docs/PLAN-sync.md`, "Threat model"). Names in the bucket: `c/<keyed hash>` chunks,
//! `o/<keyed hash>` objects, `m/<keyed hash of the writer>/<seq>` manifests (each device lists
//! the others'; it keeps its own last ten).

pub mod cloudflare;
pub mod connection;
pub mod crypto;
pub mod store;
#[cfg(test)]
mod test_http;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use pile_core::doc::{self, doc_id};
use pile_core::log::{self, Record};
use pile_core::{Doc, Page, PileDir};
use serde::{Deserialize, Serialize};

pub use connection::{Capability, CheckFailed, check_store};
pub use crypto::Keys;
pub use store::{FolderStore, S3Store, Store};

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
}

/// What a device has published: all of it, so the latest manifest is all another needs.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct Manifest {
    writer: String,
    /// The device's name, for pages it has that land beside another (`aside`).
    name: String,
    seq: u64,
    docs: BTreeMap<String, DocEntry>,
}

/// What this device remembers between syncs through one connection (`Sync::state_path`).
#[derive(Serialize, Deserialize, Default)]
struct State {
    /// The manifest last published (its `seq` and docs).
    published: Option<Manifest>,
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
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Seen {
    seq: u64,
    name: String,
}

/// What a sync did.
#[derive(Debug, Default)]
pub struct Report {
    /// Chunks this device sent.
    pub sent: usize,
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
}

pub struct Sync<'a> {
    pile: &'a PileDir,
    store: &'a dyn Store,
    keys: &'a Keys,
    /// This device's name, for pages it moves aside.
    name: String,
}

/// Own manifests kept in the bucket: a device that finds the newest damaged takes an older one.
const KEEP_MANIFESTS: usize = 10;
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
        }
    }

    fn writer(&self) -> &str {
        self.pile.writer()
    }

    /// `.pile/sync/<writer>.<keyed hash>.json`: one per connection key, so a device that moves
    /// to another bucket starts over there rather than taking this one's record for it.
    fn state_path(&self) -> PathBuf {
        let tag = &self.keys.name("sync state")[..16];
        self.pile
            .private()
            .join("sync")
            .join(format!("{}.{tag}.json", self.writer()))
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
        format!("m/{}/", self.keys.name(&format!("w/{writer}")))
    }

    /// Pushes, then pulls.
    pub fn run(&self, now: &Zoned) -> io::Result<Report> {
        let mut report = Report::default();
        self.push(now, &mut report)?;
        self.pull(now, &mut report)?;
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
        let prefix = self.manifest_prefix(self.writer());
        let own = manifest_names(self.store.list(&prefix)?, &prefix);
        let in_bucket = own.last().map_or(0, |(seq, _)| *seq);
        let fresh = || Manifest {
            writer: self.writer().to_owned(),
            ..Manifest::default()
        };
        let (mut manifest, mut publish) = match state.published.take() {
            Some(m) if m.seq == in_bucket => (m, false),
            // The bucket hasn't got what this device published (another bucket, or one rolled
            // back): it all goes again, landing on whichever chunks are still there.
            Some(m) if m.seq > in_bucket => (
                Manifest {
                    seq: m.seq,
                    ..fresh()
                },
                true,
            ),
            // No record of what was published, or the bucket has newer from this writer than
            // this device remembers: the bucket's says what was sent, once this device's history
            // is shown to hold it.
            known => match self.latest_own(&own, &prefix, report)? {
                Some(m) => {
                    self.check_own(&m, known.as_ref(), &mut state.files)?;
                    save = true;
                    (m, true)
                }
                None => (fresh(), true),
            },
        };
        if manifest.name != self.name {
            manifest.name = self.name.clone();
            publish = true;
        }
        let log = self.pile.private().join("log");
        for doc in list_dirs(&log)? {
            publish |= self.push_doc(&doc, &mut manifest, &mut state.files, &mut save, report)?;
        }
        if self.forget_gone(&log, &mut manifest) {
            publish = true;
            state.files.retain(|key, _| {
                key.split_once('/').is_some_and(|(doc, segment)| {
                    manifest
                        .docs
                        .get(doc)
                        .is_some_and(|e| e.segments.contains_key(segment))
                })
            });
        }
        if publish || manifest.seq == 0 {
            manifest.seq = manifest.seq.max(in_bucket) + 1;
            let name = format!("{prefix}{:012}", manifest.seq);
            let json = serde_json::to_vec(&manifest).map_err(io::Error::other)?;
            if !self.store.put_new(&name, &self.keys.seal(&name, &json)?)?
                && self.taken(&name, &name)?.as_deref() != Some(&json[..])
            {
                return Err(forked(&format!(
                    "this device's manifest {} is already in the bucket, different",
                    manifest.seq
                )));
            }
            state.published = Some(manifest);
            self.save_state(&state)?;
            self.prune_own(&own, report);
            return Ok(());
        }
        state.published = Some(manifest);
        if save {
            self.save_state(&state)?;
        }
        Ok(())
    }

    /// Sends what one document's segments gained; whether its entry changed. Segments that
    /// didn't grow cost a stat; those that did are read from where they were published to.
    fn push_doc(
        &self,
        doc: &str,
        manifest: &mut Manifest,
        files: &mut BTreeMap<String, u64>,
        save: &mut bool,
        report: &mut Report,
    ) -> io::Result<bool> {
        let private = self.pile.private();
        let dir = private.join("log").join(doc).join(self.writer());
        if !dir.is_dir() {
            return Ok(false);
        }
        let mut grown = Vec::new();
        for segment in list_files(&dir)? {
            if !segment.ends_with(".log") {
                continue;
            }
            let path = dir.join(&segment);
            let meta = std::fs::metadata(&path)?;
            let entry = manifest.docs.get(doc);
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
            if meta.len() > end {
                grown.push((segment, end, meta.ino()));
            }
        }
        if grown.is_empty() {
            return Ok(false);
        }
        // Only pages in the pile travel: a file elsewhere on this Mac stays here.
        let Some(seen) = log::last_seen(&private, self.writer(), doc)? else {
            return Ok(false);
        };
        let Some(path) = relative(self.pile.root(), &seen.path) else {
            return Ok(false);
        };
        let entry = manifest.docs.entry(doc.to_owned()).or_default();
        let mut changed = entry.path != path;
        entry.path = path;
        for (segment, end, ino) in grown {
            let file = dir.join(&segment);
            let bytes = read_from(&file, end)?;
            // Whole records only: the writer may be appending one now.
            let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
            if whole == 0 {
                continue;
            }
            let chunks = entry.segments.entry(segment.clone()).or_default();
            let mut digest = match entry.digests.get(&segment) {
                Some(hex) => blake3::Hash::from_hex(hex).map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "a published digest isn't one")
                })?,
                // Published before digests were: this device's history is what it sent.
                None => digest_of(&read_prefix(&file, end)?, chunks),
            };
            let mut at = 0;
            while at < whole {
                let piece = &bytes[at..at + chunk_len(&bytes[at..whole])?];
                // The snapshots these records name go up before anything points at them.
                for record in log::records_in(piece) {
                    if let Record::Snap { obj, .. } = record
                        && !entry.objects.contains(&obj)
                    {
                        self.put_object(&private, &obj)?;
                        entry.objects.insert(obj);
                    }
                }
                let offset = end + at as u64;
                let n = self.put_chunk(doc, &segment, offset, piece)?;
                chunks.push((offset, n as u64));
                digest = chain(&digest, &piece[..n]);
                at += n;
                report.sent += 1;
            }
            entry
                .digests
                .insert(segment.clone(), digest.to_hex().to_string());
            files.insert(format!("{doc}/{segment}"), ino);
            changed = true;
        }
        Ok(changed)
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
    /// devices keep what they took. Whether anything went.
    fn forget_gone(&self, log: &Path, manifest: &mut Manifest) -> bool {
        // No history here at all (the pile's folder not there just now): nothing is forgotten.
        if !log.is_dir() {
            return false;
        }
        let mut gone = false;
        manifest.docs.retain(|doc, entry| {
            let dir = log.join(doc).join(self.writer());
            entry.segments.retain(|segment, _| {
                let here = dir.join(segment).try_exists().unwrap_or(true);
                gone |= !here;
                here
            });
            entry
                .digests
                .retain(|segment, _| entry.segments.contains_key(segment));
            let keep = !entry.segments.is_empty() || dir.is_dir();
            gone |= !keep;
            keep
        });
        gone
    }

    /// This device's newest manifest in the bucket that opens and makes sense; damaged newer
    /// ones are reported.
    fn latest_own(
        &self,
        own: &[(u64, String)],
        prefix: &str,
        report: &mut Report,
    ) -> io::Result<Option<Manifest>> {
        for (seq, name) in own.iter().rev() {
            match self.load_manifest(name, prefix, *seq) {
                Ok(m) => return Ok(Some(m)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    report.problems.push(format!("skipped: {e}"));
                }
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    /// The manifest at `name` (listed under `prefix` as number `seq`), opened and checked.
    /// `NotFound` if it went; `InvalidData`, saying why, if it doesn't open or make sense.
    fn load_manifest(&self, name: &str, prefix: &str, seq: u64) -> io::Result<Manifest> {
        let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, format!("{name}: {why}"));
        let sealed = self
            .store
            .get(name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} went")))?;
        let json = self
            .keys
            .open(name, &sealed)
            .map_err(|_| bad("it doesn't open with this pile's key"))?;
        let manifest: Manifest =
            serde_json::from_slice(&json).map_err(|_| bad("it isn't a manifest"))?;
        self.validate(&manifest, prefix, seq).map_err(bad)?;
        Ok(manifest)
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
        if m.name.len() > MAX_TEXT || m.docs.len() > MAX_DOCS {
            return Err("it's too big");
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
            if !entry.objects.iter().all(|obj| is_object_id(obj)) {
                return Err("a snapshot id isn't one");
            }
        }
        Ok(())
    }

    /// Removes this device's manifests older than the newest few (`own`: those listed before
    /// this push wrote its own, which is newer than all of them and stays).
    fn prune_own(&self, own: &[(u64, String)], report: &mut Report) {
        for (_, name) in own.iter().rev().skip(KEEP_MANIFESTS - 1) {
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
        let mut changed = BTreeMap::new();
        let pulled = self.pull_manifests(&mut state, &mut save, &mut changed, report);
        // What came is kept track of even if the bucket stopped answering part way.
        if save {
            self.save_state(&state)?;
        }
        pulled?;
        for (doc, (path, from)) in changed {
            if let Err(e) = self.land(&doc, &path, &from, now, report) {
                report.problems.push(format!("{path}: {e}"));
            }
        }
        Ok(())
    }

    /// Brings every other device's newest good manifest's chunks. `changed`: document → (its
    /// path, the device's name) for those whose history gained edits.
    fn pull_manifests(
        &self,
        state: &mut State,
        save: &mut bool,
        changed: &mut BTreeMap<String, (String, String)>,
        report: &mut Report,
    ) -> io::Result<()> {
        let own = self.manifest_prefix(self.writer());
        let mut listed: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
        for name in self.store.list("m/")? {
            if let Some((prefix, seq)) = manifest_name(&name)
                && prefix != own
            {
                listed
                    .entry(prefix.to_owned())
                    .or_default()
                    .push((seq, name));
            }
        }
        for (writer, seen) in &state.seen {
            if !listed.contains_key(&self.manifest_prefix(writer)) {
                report.problems.push(format!(
                    "{}: what it published is gone from the bucket",
                    seen.name
                ));
            }
        }
        let private = self.pile.private();
        for (prefix, mut names) in listed {
            names.sort();
            let mut accepted = None;
            for (seq, name) in names.iter().rev() {
                match self.load_manifest(name, &prefix, *seq) {
                    Ok(m) => {
                        accepted = Some(m);
                        break;
                    }
                    // Pruned between listing and reading: an older one will do until next time.
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                        report.problems.push(format!("skipped: {e}"));
                    }
                    Err(e) => return Err(e),
                }
            }
            let Some(manifest) = accepted else {
                continue;
            };
            let seen = Seen {
                seq: manifest.seq,
                name: manifest.name.clone(),
            };
            match state.seen.get(&manifest.writer) {
                Some(before) if before.seq > seen.seq => {
                    report.problems.push(format!(
                        "{}: the bucket's latest from it ({}) is older than one taken before ({}), \
                         so it wasn't taken",
                        manifest.name, seen.seq, before.seq
                    ));
                    continue;
                }
                Some(before) if *before == seen => {}
                _ => {
                    state.seen.insert(manifest.writer.clone(), seen);
                    *save = true;
                }
            }
            let ledger = state.received.entry(manifest.writer.clone()).or_default();
            for (doc, entry) in &manifest.docs {
                if !safe_relative(&entry.path) {
                    report.problems.push(format!(
                        "{}: a page named {:?} was skipped",
                        manifest.name, entry.path
                    ));
                    continue;
                }
                let segments = ledger.entry(doc.clone()).or_default();
                match self.pull_doc(&private, &manifest.writer, doc, entry, segments, save) {
                    Ok(true) => {
                        changed.insert(doc.clone(), (entry.path.clone(), manifest.name.clone()));
                    }
                    Ok(false) => {}
                    Err(e) => report.problems.push(format!("{}: {e}", entry.path)),
                }
            }
        }
        Ok(())
    }

    /// Brings `writer`'s chunks of a document this device hasn't got, whole, each after the
    /// snapshots its records name. `ledger`: segment → bytes taken in. Whether anything came.
    fn pull_doc(
        &self,
        private: &Path,
        writer: &str,
        doc: &str,
        entry: &DocEntry,
        ledger: &mut BTreeMap<String, u64>,
        save: &mut bool,
    ) -> io::Result<bool> {
        let dir = private.join("log").join(doc).join(writer);
        let mut came = false;
        for (segment, chunks) in &entry.segments {
            let path = dir.join(segment);
            let mut have =
                self.received(writer, doc, segment, &path, chunks, ledger.get(segment))?;
            if ledger.get(segment) != Some(&have) {
                ledger.insert(segment.clone(), have);
                *save = true;
            }
            for &(offset, len) in chunks {
                if offset + len <= have {
                    continue;
                }
                if offset != have {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{segment}'s chunks don't line up with what came before"),
                    ));
                }
                let Some(bytes) = self.fetch_chunk(writer, doc, segment, offset, len)? else {
                    // Not in the bucket yet: next time.
                    break;
                };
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
        Ok(came || !here.exists())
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
            if doc::create_from_elsewhere(&path, self.pile, doc, now)? {
                report.made.push(path);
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
/// its folder, and every folder made for it in its parent.
fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a segment has no folder"))?;
    make_dirs(dir)?;
    let new = !path.exists();
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(bytes)?;
    pile_core::save::full_sync(&file)?;
    if new {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Makes `dir` and its missing parents, each one's name synced into its parent.
fn make_dirs(dir: &Path) -> io::Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    let parent = dir
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder to make it in"))?;
    make_dirs(parent)?;
    match std::fs::create_dir(dir) {
        Ok(()) => File::open(parent)?.sync_all(),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// Cuts another device's segment back to `len` bytes, durably.
fn truncate(path: &Path, len: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    file.set_len(len)?;
    pile_core::save::full_sync(&file)
}
