//! Carrying each device's history of a pile to the others through a bucket (`docs/PLAN-sync.md`,
//! Sync 5). Every device writes only its own history (`log/<doc-id>/<writer>/`), so carrying is
//! copying files nobody else writes:
//!
//! - **Push**: the bytes this device's segments gained since it last pushed go up as write-once
//!   chunks (whole records only), with the snapshot objects they name, then a manifest: every
//!   document this device has history of, where it is in the pile, and which chunks hold it.
//! - **Pull**: each other device's latest manifest says what it has; the chunks this device
//!   hasn't got are appended to its copy of that device's segments, and each page that changed
//!   takes them in (`pile_core::Doc::take_in`): pages not open here are updated on disk now,
//!   open ones by their window. A page this device hasn't got is made from the others' history.
//!
//! Everything is sealed on the device (`crypto`). Names in the bucket:
//! `c/<keyed hash>` chunks, `o/<keyed hash>` objects, `m/<keyed hash of the writer>/<seq>`
//! manifests (each device lists the others'; it keeps its own last three).

pub mod connection;
pub mod crypto;
pub mod store;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use pile_core::doc::{self, doc_id};
use pile_core::log::{self, Record};
use pile_core::{Doc, Page, PileDir};
use serde::{Deserialize, Serialize};

pub use crypto::Keys;
pub use store::{FolderStore, S3Store, Store};

/// What a device has published of one document.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
struct DocEntry {
    /// Where it is, relative to the pile's folder, with `/` between parts.
    path: String,
    /// Segment file name → the chunks holding it: `[offset, length]`, in order.
    segments: BTreeMap<String, Vec<(u64, u64)>>,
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

/// What this device remembers between syncs (`.pile/sync/<writer>.json`).
#[derive(Serialize, Deserialize, Default)]
struct State {
    /// The manifest last published (its `seq` and docs).
    published: Option<Manifest>,
    /// Every page has a log v2 base (`prepare`).
    prepared: bool,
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

const KEEP_MANIFESTS: usize = 3;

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

    fn state_path(&self) -> PathBuf {
        self.pile
            .private()
            .join("sync")
            .join(format!("{}.json", self.writer()))
    }

    fn load_state(&self) -> State {
        std::fs::read(self.state_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save_state(&self, state: &State) -> io::Result<()> {
        let json = serde_json::to_vec(state).map_err(io::Error::other)?;
        pile_core::save::write_atomic(&self.state_path(), &json).map(|_| ())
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
    /// can be published: done once, on the first sync.
    fn prepare(&self, now: &Zoned, report: &mut Report) {
        for entry in pile_core::files::walk(self.pile.root(), 100_000) {
            if !is_markdown(&entry.path) {
                continue;
            }
            let path = self.pile.root().join(&entry.path);
            match Doc::open(path.clone(), self.pile, now) {
                Ok((doc, _)) => {
                    if let Err(e) = doc.close(now) {
                        report.problems.push(format!("{}: {e}", path.display()));
                    }
                }
                // Open in a window: it has its base already.
                Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {}
                Err(e) => report.problems.push(format!("{}: {e}", path.display())),
            }
        }
    }

    /// Sends what this device's history gained since the last push.
    pub fn push(&self, now: &Zoned, report: &mut Report) -> io::Result<()> {
        let mut state = self.load_state();
        if !state.prepared {
            self.prepare(now, report);
            state.prepared = true;
        }
        let mut manifest = match state.published.take() {
            Some(m) => m,
            // No record of what was published (a fresh state file): start from what the bucket
            // has of this device's, so nothing is sent twice and the sequence carries on.
            None => self.latest_own()?.unwrap_or_else(|| Manifest {
                writer: self.writer().to_owned(),
                ..Manifest::default()
            }),
        };
        manifest.name = self.name.clone();
        let before = (manifest.docs.clone(), manifest.name.clone());
        let private = self.pile.private();
        let root = self.pile.root();
        for doc in list_dirs(&private.join("log"))? {
            let dir = private.join("log").join(&doc).join(self.writer());
            if !dir.is_dir() {
                continue;
            }
            // Only pages in the pile travel: a file elsewhere on this Mac stays here.
            let Some(seen) = log::last_seen(&private, self.writer(), &doc)? else {
                continue;
            };
            let Some(path) = relative(root, &seen.path) else {
                continue;
            };
            let entry = manifest.docs.entry(doc.clone()).or_default();
            entry.path = path;
            for segment in list_files(&dir)? {
                if !segment.ends_with(".log") {
                    continue;
                }
                let bytes = std::fs::read(dir.join(&segment))?;
                // Whole records only: the writer may be appending one now.
                let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                let chunks = entry.segments.entry(segment.clone()).or_default();
                let sent: u64 = chunks.last().map_or(0, |(off, len)| off + len);
                if whole as u64 <= sent {
                    continue;
                }
                let new = &bytes[sent as usize..whole];
                // The snapshots these records name go up before anything points at them.
                for record in log::records_in(new) {
                    if let Record::Snap { obj, .. } = record
                        && !entry.objects.contains(&obj)
                    {
                        self.put_object(&private, &obj)?;
                        entry.objects.insert(obj);
                    }
                }
                let logical = format!("l/{}/{doc}/{segment}/{sent}", self.writer());
                let name = format!("c/{}", self.keys.name(&logical));
                self.store.put_new(&name, &self.keys.seal(&logical, new)?)?;
                chunks.push((sent, new.len() as u64));
                report.sent += 1;
            }
        }
        if (manifest.docs.clone(), manifest.name.clone()) != before || manifest.seq == 0 {
            manifest.seq += 1;
            loop {
                let name = format!(
                    "{}{:012}",
                    self.manifest_prefix(self.writer()),
                    manifest.seq
                );
                let json = serde_json::to_vec(&manifest).map_err(io::Error::other)?;
                if self.store.put_new(&name, &self.keys.seal(&name, &json)?)? {
                    break;
                }
                // That number is taken (a state file restored from a backup): the next one.
                manifest.seq += 1;
            }
            self.prune_own()?;
        }
        state.published = Some(manifest);
        self.save_state(&state)
    }

    fn put_object(&self, private: &Path, obj: &str) -> io::Result<()> {
        let path = log::object_file(private, obj).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, format!("bad object {obj}"))
        })?;
        let bytes = std::fs::read(&path)?;
        let logical = format!("o/{obj}");
        let name = format!("o/{}", self.keys.name(&logical));
        self.store
            .put_new(&name, &self.keys.seal(&logical, &bytes)?)?;
        Ok(())
    }

    /// This device's latest manifest in the bucket.
    fn latest_own(&self) -> io::Result<Option<Manifest>> {
        let names = self.store.list(&self.manifest_prefix(self.writer()))?;
        match names.last() {
            Some(name) => self.manifest(name).map(Some),
            None => Ok(None),
        }
    }

    fn manifest(&self, name: &str) -> io::Result<Manifest> {
        let sealed = self
            .store
            .get(name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{name} went")))?;
        serde_json::from_slice(&self.keys.open(name, &sealed)?).map_err(io::Error::other)
    }

    fn prune_own(&self) -> io::Result<()> {
        let names = self.store.list(&self.manifest_prefix(self.writer()))?;
        for name in names.iter().rev().skip(KEEP_MANIFESTS) {
            self.store.delete(name)?;
        }
        Ok(())
    }

    /// Takes what the other devices published.
    pub fn pull(&self, now: &Zoned, report: &mut Report) -> io::Result<()> {
        let own = self.manifest_prefix(self.writer());
        let mut latest: BTreeMap<String, String> = BTreeMap::new();
        for name in self.store.list("m/")? {
            let Some(prefix) = name.rfind('/').map(|i| &name[..=i]) else {
                continue;
            };
            if prefix != own {
                // Sorted: the last of each device's is its latest.
                latest.insert(prefix.to_owned(), name);
            }
        }
        let private = self.pile.private();
        let mut changed: BTreeMap<String, (String, String)> = BTreeMap::new();
        for name in latest.values() {
            let manifest = match self.manifest(name) {
                Ok(m) => m,
                // Pruned between listing and reading: the next sync gets the newer one.
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                // Not sealed with this pile's key: something else in the bucket.
                Err(e) if e.kind() == io::ErrorKind::InvalidData => continue,
                Err(e) => return Err(e),
            };
            if manifest.writer == self.writer() || !pile_core::device::is_writer(&manifest.writer) {
                continue;
            }
            for (doc, entry) in &manifest.docs {
                if !safe_id(doc) || !safe_relative(&entry.path) {
                    report.problems.push(format!(
                        "{}: a page named {:?} was skipped",
                        manifest.name, entry.path
                    ));
                    continue;
                }
                match self.pull_doc(&private, &manifest.writer, doc, entry) {
                    Ok(true) => {
                        changed.insert(doc.clone(), (entry.path.clone(), manifest.name.clone()));
                    }
                    Ok(false) => {}
                    Err(e) => report.problems.push(format!("{}: {e}", entry.path)),
                }
            }
        }
        for (doc, (path, from)) in changed {
            if let Err(e) = self.land(&doc, &path, &from, now, report) {
                report.problems.push(format!("{path}: {e}"));
            }
        }
        Ok(())
    }

    /// Brings `writer`'s chunks of a document this device hasn't got. Whether anything came.
    fn pull_doc(
        &self,
        private: &Path,
        writer: &str,
        doc: &str,
        entry: &DocEntry,
    ) -> io::Result<bool> {
        let dir = private.join("log").join(doc).join(writer);
        let mut came = false;
        // Their snapshots first: their records name them.
        for obj in &entry.objects {
            let Some(path) = log::object_file(private, obj) else {
                continue;
            };
            if path.exists() {
                continue;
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
            if log::store_object(private, &text)? != *obj {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("snapshot {obj} doesn't match its name"),
                ));
            }
        }
        for (segment, chunks) in &entry.segments {
            if !segment.ends_with(".log") || !safe_id(segment.trim_end_matches(".log")) {
                continue;
            }
            let path = dir.join(segment);
            let mut have = std::fs::metadata(&path).map_or(0, |m| m.len());
            for &(offset, len) in chunks {
                if offset + len <= have {
                    continue;
                }
                if offset > have {
                    // A gap: the chunk before it hasn't come. Next time.
                    break;
                }
                let logical = format!("l/{writer}/{doc}/{segment}/{offset}");
                let name = format!("c/{}", self.keys.name(&logical));
                let Some(sealed) = self.store.get(&name)? else {
                    break;
                };
                let bytes = self.keys.open(&logical, &sealed)?;
                if bytes.len() as u64 != len {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{logical} isn't {len} bytes"),
                    ));
                }
                let new = &bytes[(have - offset) as usize..];
                append(&path, new)?;
                have = offset + len;
                // Their opening, saving and taking in don't change the text here; only their
                // edits do (so two devices don't keep answering each other's bookkeeping).
                came |= log::records_in(new)
                    .iter()
                    .any(|r| matches!(r, Record::Edit { .. }));
            }
        }
        // A page this device hasn't got yet is made here whatever came.
        let here = private.join("log").join(doc).join(self.writer());
        Ok(came || !here.exists())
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
        let here = doc_id(&Page::parse(&text), &path, &self.pile.private());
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
                Ok(there) if doc_id(&Page::parse(&there), &aside, &self.pile.private()) == doc => {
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

fn append(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}
