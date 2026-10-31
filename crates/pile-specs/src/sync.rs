//! specs/sync.qnt's traces against the real pile-sync: devices with real piles in temporary
//! folders, a `FolderStore` bucket, and the carrier's faults played through the `Store` trait
//! (`Cut`) and on the folder itself. Each step of a trace does to the real devices what the
//! model's step did (`Replay::step`), then the real state is compared with the model's
//! (`Replay::check`): what each device published (every manifest in the bucket: its number,
//! formats, form, and the edits it names), what each holds of its own and the other writer's
//! history, what its pages say, what it took (`seen`), what its pushes and pulls answered, and
//! that the bucket shows nothing readable.
//!
//! An edit is a line `pile-plain-<device><n>` added at the end of the model's page `p`
//! (`pile-plain-p.md`); a model's bookkeeping record is whatever pile writes besides edits.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jiff::{ToSpan, Zoned};
use pile_core::log::{self, Record};
use pile_core::{Doc, Page, PileDir, Src};
use pile_sync::{FolderStore, Formats, Keys, Report, Store, Sync};

use crate::itf::{Step, pick_int, pick_str};

/// A pick a step may make or leave to a literal (`stepDelta` pushes and pulls without cuts).
fn pick_or<'a>(picks: &'a BTreeMap<String, serde_json::Value>, name: &str, or: &'a str) -> &'a str {
    picks.get(name).and_then(|v| v.as_str()).unwrap_or(or)
}

/// The model's state, as much of it as the replay compares (`World` in specs/sync.qnt).
pub mod model {
    use std::collections::{BTreeMap, BTreeSet};

    use serde::Deserialize;

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Edit {
        pub by: String,
        pub n: i64,
        pub doc: String,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Name {
        pub kind: String,
        pub w: String,
        pub doc: String,
        pub n: i64,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Chunk {
        pub f: i64,
        pub edits: Vec<Edit>,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Entry {
        pub f: i64,
        pub chunks: Vec<(i64, i64)>,
        pub digest: Vec<Edit>,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Manifest {
        pub f: i64,
        pub reads: i64,
        pub w: String,
        pub seq: i64,
        pub base: i64,
        pub docs: BTreeMap<String, Entry>,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Body {
        pub kind: String,
        pub chunk: Chunk,
        pub man: Manifest,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Obj {
        pub aad: Name,
        pub body: Body,
        pub sealed: bool,
        pub nonce: i64,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct Stored {
        pub obj: Obj,
        pub tag: i64,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct Seen {
        pub has: bool,
        pub seq: i64,
        pub newer: bool,
    }

    #[derive(Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct St {
        pub has_pub: bool,
        #[serde(rename = "pub")]
        pub published: Manifest,
        pub seen: BTreeMap<String, Seen>,
        pub ledger: BTreeMap<String, BTreeMap<String, i64>>,
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct Dev {
        pub hist: BTreeMap<String, Vec<Edit>>,
        pub recv: BTreeMap<String, BTreeMap<String, Chunk>>,
        pub st: St,
        pub file: BTreeMap<String, BTreeSet<Edit>>,
        pub n: i64,
    }

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq)]
    #[serde(rename_all = "camelCase")]
    pub struct Report {
        pub rolled_back: bool,
        pub update: bool,
        pub gone: bool,
        pub skipped: bool,
        pub failed: bool,
    }

    #[derive(Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct World {
        pub dev: BTreeMap<String, Dev>,
        pub bucket: BTreeMap<Name, Stored>,
        pub inflight: BTreeSet<(Name, Obj)>,
        pub cloned: bool,
        pub last_push: BTreeMap<String, String>,
        pub last_pull: BTreeMap<String, Report>,
        pub deps: BTreeMap<Edit, BTreeSet<Edit>>,
    }

    impl World {
        /// The numbers of writer `w`'s manifests in the bucket.
        pub fn seqs(&self, w: &str) -> BTreeSet<i64> {
            self.bucket
                .keys()
                .filter(|n| n.kind == "m" && n.w == w)
                .map(|n| n.n)
                .collect()
        }

        pub fn active(&self, d: &str) -> bool {
            d != "K" || self.cloned
        }

        /// Whether every edit device `d`'s log holds of `doc` has its causes there too (else the
        /// merge can't place it, and what the page shows isn't the model's to say).
        pub fn placeable(&self, d: &str, doc: &str) -> bool {
            let dev = &self.dev[d];
            let log: BTreeSet<&Edit> = dev.hist[doc]
                .iter()
                .chain(dev.recv.values().flat_map(|r| r[doc].edits.iter()))
                .filter(|e| e.n > 0)
                .collect();
            log.iter()
                .all(|e| self.deps[*e].iter().all(|c| log.contains(c)))
        }
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct State {
        pub s: World,
    }

    /// The edits (not bookkeeping) in a list of records, as (device, number).
    pub fn edits<'a>(records: impl IntoIterator<Item = &'a Edit>) -> Vec<(String, i64)> {
        records
            .into_iter()
            .filter(|e| e.n > 0)
            .map(|e| (e.by.clone(), e.n))
            .collect()
    }
}

/// The writer ids the model's writers "A" (devices A and K) and "B" are.
pub const WRITER_A: &str = "01JA00000000000000000000AA";
pub const WRITER_B: &str = "01JA00000000000000000000BB";
/// What every edit's line starts with: the bucket must never show it.
pub const MARK: &str = "pile-plain-";
/// A and its copy run a build a format ahead of B's (`Sync::with_formats`, as
/// crates/pile-sync/tests/simulation.rs plays them); every log is written in today's format.
pub const NEWER: Formats = Formats {
    reads: Formats::BUILD.reads + 1,
    writes: Formats::BUILD.writes + 1,
};

pub fn writer_id(w: &str) -> &'static str {
    if w == "B" { WRITER_B } else { WRITER_A }
}

fn writer_of(d: &str) -> &'static str {
    if d == "B" { "B" } else { "A" }
}

fn other(w: &str) -> &'static str {
    if w == "A" { "B" } else { "A" }
}

pub fn page(doc: &str) -> String {
    format!("{MARK}{doc}.md")
}

/// What the carrier does to the requests of one push or pull (the model's `cut`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    None,
    ChunkDrop,
    ChunkDelay,
    ManDrop,
    ManDelay,
    ManThrough,
    ManGet,
    ChunkGet,
}

impl Mode {
    fn of(cut: &str) -> Mode {
        match cut {
            "chunkDrop" => Mode::ChunkDrop,
            "chunkDelay" => Mode::ChunkDelay,
            "manDrop" => Mode::ManDrop,
            "manDelay" => Mode::ManDelay,
            "manThrough" => Mode::ManThrough,
            "manGet" => Mode::ManGet,
            "chunkGet" => Mode::ChunkGet,
            _ => Mode::None,
        }
    }
}

/// The folder bucket as the carrier delivers it: a request dropped, delivered with its answer
/// lost, or held back (`held`) to land later.
pub struct Cut {
    inner: FolderStore,
    mode: Mutex<Mode>,
    held: Mutex<Vec<(String, Vec<u8>)>>,
}

fn dropped() -> io::Error {
    io::Error::other("the connection dropped")
}

impl Store for Cut {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let mode = *self.mode.lock().unwrap();
        let chunk = name.starts_with("c/");
        let manifest = name.starts_with("m/");
        match mode {
            Mode::ChunkDrop if chunk => Err(dropped()),
            Mode::ManDrop if manifest => Err(dropped()),
            Mode::ChunkDelay if chunk => {
                self.held
                    .lock()
                    .unwrap()
                    .push((name.to_owned(), bytes.to_vec()));
                Err(dropped())
            }
            Mode::ManDelay if manifest => {
                self.held
                    .lock()
                    .unwrap()
                    .push((name.to_owned(), bytes.to_vec()));
                Err(dropped())
            }
            Mode::ManThrough if manifest => {
                self.inner.put_new(name, bytes)?;
                Err(dropped())
            }
            _ => self.inner.put_new(name, bytes),
        }
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        match *self.mode.lock().unwrap() {
            Mode::ManGet if name.starts_with("m/") => Err(dropped()),
            Mode::ChunkGet if name.starts_with("c/") => Err(dropped()),
            _ => self.inner.get(name),
        }
    }

    fn list(&self, prefix: &str) -> io::Result<Vec<String>> {
        self.inner.list(prefix)
    }

    fn list_tagged(&self, prefix: &str) -> io::Result<Vec<(String, Option<String>)>> {
        self.inner.list_tagged(prefix)
    }

    fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name)
    }
}

pub struct Device {
    _dir: tempfile::TempDir,
    pub pile: PileDir,
    formats: Formats,
    /// Its clock. Fixed, so growth that's only bookkeeping is held as the model holds it; the copy's
    /// is a minute on, so what it writes differs from what the device it copies writes.
    now: Zoned,
}

impl Device {
    fn new(writer: &str, formats: Formats, now: Zoned) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), writer);
        pile.ensure().unwrap();
        Device {
            _dir: dir,
            pile,
            formats,
            now,
        }
    }

    fn sync<'a>(&'a self, store: &'a dyn Store, keys: &'a Keys, name: &str) -> Sync<'a> {
        Sync::new(&self.pile, store, keys, name).with_formats(self.formats)
    }

    fn doc_id(&self, doc: &str) -> String {
        let path = self.pile.root().join(page(doc));
        pile_core::doc::doc_id(&Page::parse(""), &path, &self.pile)
    }

    /// Writer `writer`'s segments of `doc` here, oldest first.
    fn segments(&self, doc: &str, writer: &str) -> Vec<PathBuf> {
        let dir = self
            .pile
            .private()
            .join("log")
            .join(self.doc_id(doc))
            .join(writer);
        let mut out: Vec<PathBuf> = fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "log"))
            .collect();
        out.sort();
        out
    }

    /// The sync state (`<writer>.<key>.json`; not the files index beside it, `….files.json`).
    fn state(&self) -> Option<serde_json::Value> {
        let dir = self.pile.private().join("sync");
        let file = fs::read_dir(dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "json") && !p.to_string_lossy().ends_with(".files.json"))?;
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    }
}

/// The edits in a segment's bytes, as (device, number), in order.
pub fn marks(bytes: &[u8]) -> Vec<(String, i64)> {
    let mut out = Vec::new();
    for record in log::records_in(bytes) {
        if let Record::Edit { ops, .. } = record {
            for op in ops {
                out.extend(marks_in(&op.text));
            }
        }
    }
    out
}

/// The edit lines in a text.
pub fn marks_in(text: &str) -> Vec<(String, i64)> {
    text.lines()
        .filter_map(|line| line.strip_prefix(MARK))
        .filter_map(|rest| {
            let (by, n) = rest.split_at(1);
            Some((by.to_owned(), n.parse().ok()?))
        })
        .collect()
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() {
            out.extend(files(&entry.path()));
        } else {
            out.push(entry.path());
        }
    }
    out
}

pub struct Replay {
    bucket: tempfile::TempDir,
    raw: FolderStore,
    store: Cut,
    keys: Keys,
    pub devices: BTreeMap<String, Device>,
    /// Requests the carrier holds back: the model's (name, object), the real name and bytes.
    held: Vec<((model::Name, model::Obj), String, Vec<u8>)>,
    /// Where the trace is, for messages.
    at: String,
}

impl Replay {
    /// Devices A and B, empty piles; A with a page of its own written on `padding` earlier days,
    /// one segment each, so its full manifests are big enough that a change to the model's page
    /// goes as a delta (the model's `stepDelta`). A page B takes in from A adds one segment to
    /// B's, so B's stay small and go full.
    pub fn new(padding: usize) -> Replay {
        let bucket = tempfile::tempdir().unwrap();
        let now: Zoned = "2026-10-29T09:00:00[Asia/Kolkata]".parse().unwrap();
        let mut devices = BTreeMap::new();
        devices.insert("A".to_owned(), Device::new(WRITER_A, NEWER, now.clone()));
        devices.insert(
            "B".to_owned(),
            Device::new(WRITER_B, Formats::BUILD, now.clone()),
        );
        let a = &devices["A"];
        for i in 0..padding {
            let day = now.checked_sub(((padding - i) as i64).days()).unwrap();
            let (mut doc, _) = Doc::open(a.pile.root().join("padding.md"), &a.pile, &day).unwrap();
            let body = format!("{}Padding, day {i}.\n", doc.body());
            doc.update(&body, Src::Key, &day, &day).unwrap();
            doc.close(&day).unwrap();
        }
        Replay {
            raw: FolderStore::new(bucket.path()),
            store: Cut {
                inner: FolderStore::new(bucket.path()),
                mode: Mutex::new(Mode::None),
                held: Mutex::new(Vec::new()),
            },
            bucket,
            keys: Keys::new(&[7; 32]),
            devices,
            held: Vec::new(),
            at: String::new(),
        }
    }

    /// Plays a whole trace, checking every state.
    pub fn run(path: &Path, padding: usize) {
        let steps: Vec<Step<model::State>> = crate::itf::load(path);
        let mut replay = Replay::new(padding);
        let mut before = steps[0].state.s.clone();
        replay.at = format!("{} state 0", path.display());
        replay.check(&before);
        for (i, step) in steps.iter().enumerate().skip(1) {
            replay.at = format!(
                "{} state {i} ({} {:?})",
                path.display(),
                step.action,
                step.picks
            );
            replay.step(&step.action, &step.picks, &before, &step.state.s);
            replay.check(&step.state.s);
            before = step.state.s.clone();
        }
    }

    fn device(&self, d: &str) -> &Device {
        self.devices
            .get(d)
            .unwrap_or_else(|| panic!("{}: no device {d}", self.at))
    }

    fn prefix(&self, w: &str) -> String {
        format!("m/{}/", self.keys.name(&format!("w/{}", writer_id(w))))
    }

    /// Does to the real devices what the model's `action` did.
    pub fn step(
        &mut self,
        action: &str,
        picks: &BTreeMap<String, serde_json::Value>,
        before: &model::World,
        after: &model::World,
    ) {
        match action {
            "write" => {
                let d = pick_str(picks, "d");
                let doc = pick_str(picks, "doc");
                let n = after.dev[d].n;
                let dev = self.device(d);
                let (mut page_doc, _) =
                    Doc::open(dev.pile.root().join(page(doc)), &dev.pile, &dev.now).unwrap();
                let end = page_doc.text().len();
                let op = log::Op::replace(end, end, format!("{MARK}{d}{n}\n"));
                page_doc
                    .apply(vec![op], Src::Key, &dev.now, &dev.now)
                    .unwrap();
                page_doc.close(&dev.now).unwrap();
            }
            "push" => {
                let d = pick_str(picks, "d");
                let mode = Mode::of(pick_or(picks, "pushCut", "none"));
                let answer = self.push(d, mode);
                self.expect_push(d, &answer, after);
                self.hold(before, after);
                if picks
                    .get("restart")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    pile_core::dirty::put_back_all(&self.device(d).pile.private());
                }
            }
            "pull" => {
                let d = pick_str(picks, "d");
                let cut = pick_or(picks, "pullCut", "none");
                let (answer, report) = match cut {
                    "crashBeforeSave" | "crashBeforeLand" => {
                        self.crashing_pull(d, cut == "crashBeforeSave")
                    }
                    _ => self.pull(d, Mode::of(cut)),
                };
                self.expect_pull(d, &answer, &report, after);
            }
            "sync" => {
                let d = pick_str(picks, "d");
                let answer = self.push(d, Mode::None);
                self.expect_push(d, &answer, after);
                if answer.is_ok() {
                    let (answer, report) = self.pull(d, Mode::None);
                    self.expect_pull(d, &answer, &report, after);
                }
            }
            "deliver" | "lose" => {
                let x: (model::Name, model::Obj) = ::itf::from_value(picks["x"].clone()).unwrap();
                let at = self
                    .held
                    .iter()
                    .position(|(m, _, _)| *m == x)
                    .unwrap_or_else(|| panic!("{}: nothing held as {x:?}", self.at));
                let (_, name, bytes) = self.held.remove(at);
                if action == "deliver" {
                    self.raw.put_new(&name, &bytes).unwrap();
                }
            }
            "rollback" => {
                let drop = picks
                    .get("dropChunks")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                assert!(!drop, "{}: chunks are locked in the replay", self.at);
                let v = pick_str(picks, "v");
                let prefix = self.prefix(v);
                let newest = self
                    .raw
                    .list(&prefix)
                    .unwrap()
                    .into_iter()
                    .max()
                    .expect("a manifest to roll back");
                self.raw.delete(&newest).unwrap();
            }
            "garble" => {
                let v = pick_str(picks, "v");
                let name = format!("{}{:012}", self.prefix(v), pick_int(picks, "seq"));
                fs::write(self.bucket.path().join(name), b"written over").unwrap();
            }
            "clone" => {
                let a = self.device("A");
                let now = a.now.checked_add(1.minute()).unwrap();
                let copy = Device::new(WRITER_A, NEWER, now);
                fs::remove_dir_all(copy.pile.root()).unwrap();
                copy_dir(a.pile.root(), copy.pile.root());
                self.devices.insert("K".to_owned(), copy);
            }
            other => panic!("{}: no such action {other}", self.at),
        }
    }

    fn push(&self, d: &str, mode: Mode) -> io::Result<()> {
        let dev = self.device(d);
        *self.store.mode.lock().unwrap() = mode;
        let answer = dev
            .sync(&self.store, &self.keys, writer_of(d))
            .push(&dev.now, &mut Report::default());
        *self.store.mode.lock().unwrap() = Mode::None;
        answer
    }

    fn pull(&self, d: &str, mode: Mode) -> (io::Result<()>, Report) {
        let dev = self.device(d);
        let mut report = Report::default();
        *self.store.mode.lock().unwrap() = mode;
        let answer = dev
            .sync(&self.store, &self.keys, writer_of(d))
            .pull(&dev.now, &mut report);
        *self.store.mode.lock().unwrap() = Mode::None;
        (answer, report)
    }

    /// A pull killed before it landed the pages (`landed` = false) or after, before it saved its
    /// state (`landed` = true), and the device restarted: the pull runs, then everything it wrote
    /// after that point is undone. What stays: the other writer's segments it appended to, the
    /// snapshots it fetched, the format it agreed before taking anything (`take_all`), and, once
    /// landed, everything but the sync state.
    fn crashing_pull(&self, d: &str, landed: bool) -> (io::Result<()>, Report) {
        let dev = self.device(d);
        let root = dev.pile.root().to_owned();
        let snapshot = tempfile::tempdir_in(root.parent().unwrap()).unwrap();
        let copy = snapshot.path().join("Pile");
        copy_dir(&root, &copy);
        let answer = self.pull(d, Mode::None);
        let theirs = writer_id(other(writer_of(d)));
        for file in files(&root) {
            let rel = file.strip_prefix(&root).unwrap();
            let parts: Vec<&str> = rel.iter().map(|p| p.to_str().unwrap()).collect();
            // The format as agreed before anything was taken: never newer than before the pull.
            let agreed = |path: &Path| fs::read_to_string(path).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(1);
            let keep = match parts.as_slice() {
                [".pile", "sync", ..] => false,
                [".pile", "format"] => agreed(&file) <= agreed(&copy.join(rel)),
                _ if landed => true,
                [".pile", "log", _, w, ..] => *w == theirs,
                [".pile", "objects", ..] => true,
                _ => false,
            };
            if keep {
                let to = copy.join(rel);
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::copy(&file, &to).unwrap();
            }
        }
        fs::remove_dir_all(&root).unwrap();
        fs::rename(&copy, &root).unwrap();
        pile_core::dirty::put_back_all(&dev.pile.private());
        answer
    }

    fn expect_push(&self, d: &str, answer: &io::Result<()>, after: &model::World) {
        let real = match answer {
            Ok(()) => "ok",
            Err(e) if e.to_string().contains("syncing as this one") => "forked",
            Err(_) => "failed",
        };
        assert_eq!(
            real, after.last_push[d],
            "{}: {d}'s push answered {answer:?}",
            self.at
        );
    }

    fn expect_pull(&self, d: &str, answer: &io::Result<()>, report: &Report, after: &model::World) {
        let says = |what: &[&str]| {
            report
                .problems
                .iter()
                .any(|p| what.iter().any(|w| p.contains(w)))
        };
        let real = model::Report {
            rolled_back: says(&["older than one taken before", "builds on an older one"]),
            update: says(&["writes a newer format"]),
            gone: says(&["gone from the bucket"]),
            skipped: says(&["skipped:"]),
            failed: answer.is_err(),
        };
        assert_eq!(
            real, after.last_pull[d],
            "{}: {d}'s pull said {:?}, answered {answer:?}",
            self.at, report.problems
        );
    }

    /// What the carrier held back in this step, paired with what the model says it holds.
    fn hold(&mut self, before: &model::World, after: &model::World) {
        let new: Vec<(model::Name, model::Obj)> = after
            .inflight
            .difference(&before.inflight)
            .cloned()
            .collect();
        let real: Vec<(String, Vec<u8>)> = std::mem::take(&mut *self.store.held.lock().unwrap());
        assert_eq!(
            new.len(),
            real.len(),
            "{}: held back {:?}, the model {new:?}",
            self.at,
            real.iter().map(|(n, _)| n).collect::<Vec<_>>()
        );
        for (m, (name, bytes)) in new.into_iter().zip(real) {
            assert_eq!(
                name.starts_with("m/"),
                m.0.kind == "m",
                "{}: {name} held as {m:?}",
                self.at
            );
            self.held.push((m, name, bytes));
        }
    }

    /// The edits writer `w`'s manifest `json` names of the model's page `doc`.
    fn named(&self, w: &str, json: &serde_json::Value, doc: &str) -> Vec<(String, i64)> {
        let mut out = Vec::new();
        let Some(docs) = json["docs"].as_object() else {
            return out;
        };
        for (id, entry) in docs {
            if entry["path"] != page(doc) {
                continue;
            }
            for (segment, chunks) in entry["segments"].as_object().unwrap() {
                for chunk in chunks.as_array().unwrap() {
                    let offset = chunk[0].as_u64().unwrap();
                    let logical = format!("l/{}/{id}/{segment}/{offset}", writer_id(w));
                    let sealed = self
                        .raw
                        .get(&format!("c/{}", self.keys.name(&logical)))
                        .unwrap();
                    let Some(sealed) = sealed else {
                        panic!(
                            "{}: {w}'s manifest names a chunk not in the bucket",
                            self.at
                        )
                    };
                    out.extend(marks(&self.keys.open(&logical, &sealed).unwrap()));
                }
            }
        }
        out
    }

    /// The real state against the model's.
    pub fn check(&self, s: &model::World) {
        // What's published: every manifest of each writer, as the bucket holds it.
        for w in ["A", "B"] {
            let prefix = self.prefix(w);
            let real: BTreeMap<i64, String> = self
                .raw
                .list(&prefix)
                .unwrap()
                .into_iter()
                .map(|name| (name[prefix.len()..].parse().unwrap(), name))
                .collect();
            let seqs: BTreeSet<i64> = real.keys().copied().collect();
            assert_eq!(seqs, s.seqs(w), "{}: {w}'s manifests", self.at);
            for (seq, name) in &real {
                let key = model::Name {
                    kind: "m".into(),
                    w: w.into(),
                    doc: String::new(),
                    n: *seq,
                };
                let obj = &s.bucket[&key].obj;
                let opened = self
                    .raw
                    .get(name)
                    .unwrap()
                    .and_then(|sealed| self.keys.open(name, &sealed).ok());
                let opens = obj.sealed && obj.aad == key && obj.body.kind == "m";
                assert_eq!(
                    opened.is_some(),
                    opens,
                    "{}: whether {w}'s manifest {seq} opens",
                    self.at
                );
                let Some(json) = opened else { continue };
                let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
                let m = &obj.body.man;
                assert_eq!(
                    json["seq"].as_i64(),
                    Some(m.seq),
                    "{}: {w}'s manifest {seq}",
                    self.at
                );
                assert_eq!(
                    json["f"].as_i64().unwrap_or(1),
                    m.f,
                    "{}: {w}'s manifest {seq}'s format",
                    self.at
                );
                assert_eq!(
                    json["reads"].as_i64().unwrap_or(1),
                    m.reads,
                    "{}: {w}'s manifest {seq} reads",
                    self.at
                );
                assert_eq!(
                    json["base"].as_i64().unwrap_or(0),
                    m.base,
                    "{}: {w}'s manifest {seq}'s base",
                    self.at
                );
                for doc in m.docs.keys().chain(std::iter::once(&"p".to_owned())) {
                    let want = m
                        .docs
                        .get(doc)
                        .map(|e| model::edits(&e.digest))
                        .unwrap_or_default();
                    assert_eq!(
                        self.named(w, &json, doc),
                        want,
                        "{}: what {w}'s manifest {seq} names of {doc}",
                        self.at
                    );
                }
            }
        }
        // Nothing in the bucket is readable: no edit, page name or writer id, in names or bytes.
        for file in files(self.bucket.path()) {
            let name = file
                .strip_prefix(self.bucket.path())
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let bytes = fs::read(&file).unwrap();
            for word in [MARK, WRITER_A, WRITER_B, "01JA0000"] {
                assert!(
                    !name.contains(word),
                    "{}: the bucket's name {name} shows {word}",
                    self.at
                );
                assert!(
                    !bytes.windows(word.len()).any(|b| b == word.as_bytes()),
                    "{}: {name} shows {word}",
                    self.at
                );
            }
        }
        // Each device: its history, its copy of the other's, its pages, what it took.
        let mut texts: Vec<(&str, BTreeSet<model::Edit>, String)> = Vec::new();
        for (d, dev) in &self.devices {
            if !s.active(d) {
                continue;
            }
            let m = &s.dev[d.as_str()];
            let w = writer_of(d);
            let v = other(w);
            for (doc, hist) in &m.hist {
                let own: Vec<(String, i64)> = dev
                    .segments(doc, writer_id(w))
                    .iter()
                    .flat_map(|p| marks(&fs::read(p).unwrap()))
                    .collect();
                assert_eq!(
                    own,
                    model::edits(hist),
                    "{}: {d}'s own history of {doc}",
                    self.at
                );
                let theirs: Vec<u8> = dev
                    .segments(doc, writer_id(v))
                    .iter()
                    .flat_map(|p| fs::read(p).unwrap())
                    .collect();
                assert_eq!(
                    marks(&theirs),
                    model::edits(&m.recv[v][doc].edits),
                    "{}: {d}'s copy of {v}'s {doc}",
                    self.at
                );
                if !s.placeable(d, doc) {
                    continue;
                }
                let text = fs::read_to_string(dev.pile.root().join(page(doc))).unwrap_or_default();
                let lines: BTreeSet<(String, i64)> = marks_in(&text).into_iter().collect();
                let want: BTreeSet<(String, i64)> =
                    model::edits(&m.file[doc]).into_iter().collect();
                assert_eq!(lines, want, "{}: {d}'s page {doc}", self.at);
                assert_eq!(
                    marks_in(&text).len(),
                    lines.len(),
                    "{}: {d}'s page {doc} has a line twice",
                    self.at
                );
                if !m.file[doc].is_empty() {
                    texts.push((d, m.file[doc].clone(), text));
                }
            }
            let state = dev.state();
            let seen = &m.st.seen[v];
            let real_seen = state
                .as_ref()
                .map(|j| &j["seen"][writer_id(v)])
                .filter(|j| !j.is_null());
            assert_eq!(
                real_seen.is_some(),
                seen.has,
                "{}: whether {d} took {v}'s",
                self.at
            );
            if let Some(real) = real_seen {
                assert_eq!(
                    real["seq"].as_i64(),
                    Some(seen.seq),
                    "{}: the manifest of {v}'s {d} took",
                    self.at
                );
                assert_eq!(
                    real["newer"].as_bool().unwrap_or(false),
                    seen.newer,
                    "{}: whether {d} found {v}'s newer",
                    self.at
                );
            }
            if m.st.has_pub {
                let real = state.as_ref().and_then(|j| j["published"]["seq"].as_i64());
                assert_eq!(
                    real,
                    Some(m.st.published.seq),
                    "{}: what {d} remembers publishing",
                    self.at
                );
            }
        }
        // G4: pages with the same edits are the same text.
        for (i, (d1, set1, text1)) in texts.iter().enumerate() {
            for (d2, set2, text2) in &texts[i + 1..] {
                if set1 == set2 {
                    assert_eq!(
                        text1, text2,
                        "{}: {d1} and {d2} hold the same edits",
                        self.at
                    );
                }
            }
        }
    }
}
