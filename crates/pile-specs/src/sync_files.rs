//! specs/sync_files.qnt's traces against the real pile-sync files (`pile_sync::files`): the
//! model's devices as real piles in temporary folders over one `FolderStore` bucket, the
//! carrier's faults played through a `Store` wrapper (`Cut`). Each step does to the real devices
//! what the model's did (`Replay::step`): a file saved, removed or renamed in a pile, a push, a
//! pull, `Sync::run`, `files::fetch` on the iPhone. Then the real state is compared with the
//! model's (`Replay::check`): every file on each device's disk (its bytes and time), what each
//! device's index says of every path (`here`, the conflicts it recorded, the others' records it
//! took), each device's newest manifest's records, the parts in the bucket, and that the bucket
//! shows nothing readable.
//!
//! A model content `h` is the bytes `pile-plain-file-<h>`; a model path `x` the file
//! `pile-plain-x.bin`, `x` beside itself from `A` the file `pile-plain-x (from A).bin`; a model
//! time `m` the modification time `BASE + m` (Unix seconds).
//!
//! The older designs the model keeps must fail; their counterexamples are played too (`drive`),
//! the real code taking every step whatever it answers, and the claim the design broke checked
//! on the real devices at the end (`Replay::settle` and the `holds_*` checks).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, UNIX_EPOCH};

use jiff::Zoned;
use pile_core::PileDir;
use pile_sync::files::{self, Keep};
use pile_sync::{FolderStore, Keys, Report, Store, Sync};
use serde_json::Value;

use crate::itf::{Step, pick_bool, pick_int, pick_str};

/// The model's state, as much of it as the replay compares (`World` in specs/sync_files.qnt).
pub mod model {
    use std::collections::{BTreeMap, BTreeSet};

    use serde::Deserialize;

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Path {
        pub base: String,
        pub from: Vec<String>,
    }

    #[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Cnt {
        pub h: i64,
        pub m: i64,
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct Rec {
        pub s: i64,
        pub t: i64,
        pub v: BTreeMap<String, i64>,
        pub gone: bool,
        pub c: Cnt,
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct Here {
        pub c: Cnt,
        pub v: BTreeMap<String, i64>,
        pub on: bool,
        pub fetched: bool,
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct Dev {
        pub disk: BTreeMap<Path, Cnt>,
        pub here: BTreeMap<Path, Here>,
        pub pending: BTreeMap<Path, Rec>,
        pub others: BTreeMap<String, BTreeMap<Path, Rec>>,
    }

    pub type Id = (String, i64);

    #[derive(Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Ver {
        pub id: Id,
        pub p: Path,
        pub c: i64,
        pub after: BTreeSet<Id>,
    }

    #[derive(Deserialize, Clone, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct World {
        pub dev: BTreeMap<String, Dev>,
        pub parts: BTreeSet<i64>,
        pub man: BTreeMap<String, BTreeMap<Path, Rec>>,
        pub seq: BTreeMap<String, i64>,
        pub vers: BTreeSet<Ver>,
        pub alias: BTreeSet<(Id, BTreeSet<Id>)>,
        pub last_push: BTreeMap<String, String>,
        pub last_pull: BTreeMap<String, String>,
    }

    impl World {
        /// Whether a version came after `x` (`superseded` in the model).
        pub fn superseded(&self, x: &Ver) -> bool {
            self.vers.iter().any(|y| {
                y.after.contains(&x.id)
                    || self
                        .alias
                        .iter()
                        .any(|(a, ids)| *a == x.id && !ids.is_empty() && ids.is_subset(&y.after))
            })
        }
    }

    #[derive(Deserialize, Clone, Debug)]
    pub struct State {
        pub fs: World,
    }
}

/// What every file name and file's bytes start with: the bucket must never show it.
pub const MARK: &str = "pile-plain-";
/// The model's time 0, as a file's modification time.
pub const BASE: i64 = 1_800_000_000;
/// The model's devices' writer ids, in the model's order (a tie of times goes to the later id).
pub fn writer_id(d: &str) -> &'static str {
    match d {
        "A" => "01JA00000000000000000000AA",
        "B" => "01JA00000000000000000000BB",
        "P" => "01JA00000000000000000000PP",
        other => panic!("no device {other} in the model"),
    }
}

/// The model's phone.
const PHONE: &str = "P";

/// The file a model path is, relative to the pile.
pub fn rel(p: &model::Path) -> String {
    let mut stem = format!("{MARK}{}", p.base);
    for d in &p.from {
        stem.push_str(&format!(" (from {d})"));
    }
    format!("{stem}.bin")
}

/// A model content's bytes, and its BLAKE3 as the records say it.
pub fn bytes(h: i64) -> Vec<u8> {
    format!("{MARK}file-{h}\n").into_bytes()
}

pub fn hash(h: i64) -> String {
    if h == 0 {
        String::new()
    } else {
        blake3::hash(&bytes(h)).to_hex().to_string()
    }
}

/// What the carrier does to the requests of one push or pull (the model's cuts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    None,
    PartDrop,
    PartThrough,
    ManDrop,
    ManThrough,
    ManGet,
    PartGet,
}

impl Mode {
    fn of(cut: &str) -> Mode {
        match cut {
            "partDrop" => Mode::PartDrop,
            "partThrough" => Mode::PartThrough,
            "manDrop" => Mode::ManDrop,
            "manThrough" => Mode::ManThrough,
            "manGet" => Mode::ManGet,
            "partGet" => Mode::PartGet,
            _ => Mode::None,
        }
    }
}

/// The folder bucket as the carrier delivers it: a part (`o/`) or a manifest (`m/`) dropped,
/// or delivered with its answer lost; a manifest or a part not coming back.
pub struct Cut {
    inner: FolderStore,
    mode: Mutex<Mode>,
}

fn dropped() -> io::Error {
    io::Error::other("the connection dropped")
}

impl Store for Cut {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        let part = name.starts_with("o/");
        let manifest = name.starts_with("m/");
        match *self.mode.lock().unwrap() {
            Mode::PartDrop if part => Err(dropped()),
            Mode::ManDrop if manifest => Err(dropped()),
            Mode::PartThrough if part => {
                self.inner.put_new(name, bytes)?;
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
            Mode::PartGet if name.starts_with("o/") => Err(dropped()),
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

/// A device's files: name → (model content, modification time in Unix seconds).
type Disk = BTreeMap<String, (i64, i64)>;

pub struct Device {
    _dir: tempfile::TempDir,
    pub pile: PileDir,
    name: String,
    keep: Keep,
}

impl Device {
    fn new(d: &str) -> Device {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path().canonicalize().unwrap().join("Pile"), writer_id(d));
        pile.ensure().unwrap();
        let keep = if d == PHONE {
            Keep::OnView { cap: files::PHONE_CAP }
        } else {
            Keep::Everything
        };
        Device {
            _dir: dir,
            pile,
            name: d.to_owned(),
            keep,
        }
    }

    fn sync<'a>(&'a self, store: &'a dyn Store, keys: &'a Keys) -> Sync<'a> {
        Sync::new(&self.pile, store, keys, &self.name).keep(self.keep)
    }

    fn path(&self, p: &model::Path) -> PathBuf {
        self.pile.root().join(rel(p))
    }

    /// The files in the pile (not pages, nothing under `.pile/`): name → (content, time).
    fn disk(&self) -> Disk {
        let mut out = BTreeMap::new();
        for entry in fs::read_dir(self.pile.root()).unwrap().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.ends_with(".md") || !entry.file_type().unwrap().is_file() {
                continue;
            }
            let read = fs::read(entry.path()).unwrap();
            let h = content_of(&read).unwrap_or_else(|| panic!("{name} holds {read:?}"));
            let mtime = entry
                .metadata()
                .unwrap()
                .modified()
                .unwrap()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            out.insert(name, (h, mtime));
        }
        out
    }

    /// This device's index of files (`files.json` under `.pile/sync/`), empty before its first.
    fn index(&self) -> Value {
        let dir = self.pile.private().join("sync");
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with(".files.json"))
            .map(|p| serde_json::from_slice(&fs::read(p).unwrap()).unwrap())
            .unwrap_or(Value::Null)
    }
}

/// The model content a file's bytes are.
fn content_of(read: &[u8]) -> Option<i64> {
    std::str::from_utf8(read)
        .ok()?
        .strip_prefix(MARK)?
        .strip_prefix("file-")?
        .trim_end()
        .parse()
        .ok()
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().unwrap().is_dir() {
            out.extend(files_in(&entry.path()));
        } else {
            out.push(entry.path());
        }
    }
    out
}

fn set_time(path: &Path, m: i64) {
    let at = UNIX_EPOCH + Duration::from_secs((BASE + m) as u64);
    fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
}

fn answer<T>(r: &io::Result<T>) -> &'static str {
    if r.is_ok() { "ok" } else { "failed" }
}

pub struct Replay {
    bucket: tempfile::TempDir,
    raw: FolderStore,
    store: Cut,
    keys: Keys,
    pub devices: BTreeMap<String, Device>,
    now: Zoned,
    /// Whether each step's real state is compared with the model's (else the real code only
    /// takes the steps: a design that must fail).
    follow: bool,
    at: String,
}

impl Replay {
    pub fn new(devices: impl IntoIterator<Item = String>, follow: bool) -> Replay {
        let bucket = tempfile::tempdir().unwrap();
        Replay {
            raw: FolderStore::new(bucket.path()),
            store: Cut {
                inner: FolderStore::new(bucket.path()),
                mode: Mutex::new(Mode::None),
            },
            bucket,
            keys: Keys::new(&[9; 32]),
            devices: devices.into_iter().map(|d| (d.clone(), Device::new(&d))).collect(),
            now: "2026-10-31T09:00:00[Asia/Kolkata]".parse().unwrap(),
            follow,
            at: String::new(),
        }
    }

    /// Plays a whole trace of the model as built, checking every state.
    pub fn run(path: &Path) -> (Replay, model::World) {
        Replay::play(path, true)
    }

    /// Plays a design's counterexample: every step taken, nothing compared.
    pub fn drive(path: &Path) -> (Replay, model::World) {
        Replay::play(path, false)
    }

    fn play(path: &Path, follow: bool) -> (Replay, model::World) {
        let steps: Vec<Step<model::State>> = crate::itf::load(path);
        let first = &steps[0].state.fs;
        let mut replay = Replay::new(first.dev.keys().cloned(), follow);
        replay.at = format!("{} state 0", path.display());
        if follow {
            replay.check(first);
        }
        for (i, step) in steps.iter().enumerate().skip(1) {
            replay.at = format!("{} state {i} ({} {:?})", path.display(), step.action, step.picks);
            replay.step(&step.action, &step.picks, &step.state.fs);
            if follow {
                replay.check(&step.state.fs);
            }
        }
        let last = steps.last().unwrap().state.fs.clone();
        (replay, last)
    }

    fn device(&self, d: &str) -> &Device {
        self.devices
            .get(d)
            .unwrap_or_else(|| panic!("{}: no device {d}", self.at))
    }

    fn path_pick(&self, picks: &BTreeMap<String, Value>, name: &str) -> model::Path {
        ::itf::from_value(picks[name].clone()).unwrap_or_else(|e| panic!("{}: pick {name}: {e}", self.at))
    }

    /// Does to the real devices what the model's `action` did.
    pub fn step(&mut self, action: &str, picks: &BTreeMap<String, Value>, after: &model::World) {
        match action {
            "save" => {
                let d = pick_str(picks, "d");
                let p = self.path_pick(picks, "p");
                let h = pick_int(picks, "c");
                let m = after.dev[d].disk[&p].m;
                let path = self.device(d).path(&p);
                fs::write(&path, bytes(h)).unwrap();
                set_time(&path, m);
            }
            "remove" => {
                let d = pick_str(picks, "d");
                let p = self.path_pick(picks, "p");
                let gone = fs::remove_file(self.device(d).path(&p));
                assert!(gone.is_ok() || !self.follow, "{}: {gone:?}", self.at);
            }
            "rename" => {
                let d = pick_str(picks, "d");
                let (p, q) = (self.path_pick(picks, "p"), self.path_pick(picks, "q"));
                let dev = self.device(d);
                let moved = if dev.path(&q).exists() {
                    Err(io::Error::other("taken"))
                } else {
                    fs::rename(dev.path(&p), dev.path(&q))
                };
                assert!(moved.is_ok() || !self.follow, "{}: {moved:?}", self.at);
            }
            "push" => {
                let d = pick_str(picks, "d");
                let got = self.push(d, Mode::of(pick_str(picks, "pushCut")));
                self.expect("push", d, answer(&got), &after.last_push[d], &got);
            }
            "pull" => {
                let d = pick_str(picks, "d");
                let got = self.pull(d, Mode::of(pick_str(picks, "pullCut")));
                self.expect("pull", d, answer(&got), &after.last_pull[d], &got);
            }
            "sync" => {
                // `Sync::run`: the pull runs whatever the push answered.
                let d = pick_str(picks, "d");
                let pushed = self.push(d, Mode::None);
                self.expect("push", d, answer(&pushed), &after.last_push[d], &pushed);
                let pulled = self.pull(d, Mode::None);
                self.expect("pull", d, answer(&pulled), &after.last_pull[d], &pulled);
            }
            "view" => {
                let p = self.path_pick(picks, "p");
                let cap = if pick_bool(picks, "letGo") { 0 } else { u64::MAX };
                let dev = self.device(PHONE);
                let got = files::fetch(&dev.pile, &self.store, &self.keys, &rel(&p), cap);
                assert!(got.is_ok() || !self.follow, "{}: the fetch answered {got:?}", self.at);
            }
            other => panic!("{}: no such action {other}", self.at),
        }
    }

    fn expect(&self, what: &str, d: &str, real: &str, model: &str, got: &io::Result<Report>) {
        if self.follow {
            assert_eq!(real, model, "{}: {d}'s {what} answered {:?}", self.at, got.as_ref().map(|r| &r.problems));
        }
    }

    pub fn push(&self, d: &str, mode: Mode) -> io::Result<Report> {
        let dev = self.device(d);
        *self.store.mode.lock().unwrap() = mode;
        let mut report = Report::default();
        let got = dev.sync(&self.store, &self.keys).push(&self.now, &mut report);
        *self.store.mode.lock().unwrap() = Mode::None;
        got.map(|()| report)
    }

    pub fn pull(&self, d: &str, mode: Mode) -> io::Result<Report> {
        let dev = self.device(d);
        *self.store.mode.lock().unwrap() = mode;
        let mut report = Report::default();
        let got = dev.sync(&self.store, &self.keys).pull(&self.now, &mut report);
        *self.store.mode.lock().unwrap() = Mode::None;
        got.map(|()| report)
    }

    /// Every device syncs, round after round, until a round changes nothing on any disk or in the
    /// bucket (what the model's fairness comes to once writing stops).
    pub fn settle(&self) {
        let mut before = None;
        for _ in 0..8 {
            for d in self.devices.keys() {
                let _ = self.push(d, Mode::None);
                let _ = self.pull(d, Mode::None);
            }
            let now = self.snapshot();
            if before.as_ref() == Some(&now) {
                return;
            }
            before = Some(now);
        }
        panic!("{}: the devices never settled", self.at);
    }

    fn snapshot(&self) -> (Vec<Disk>, Vec<PathBuf>) {
        (
            self.devices.values().map(Device::disk).collect(),
            files_in(self.bucket.path()),
        )
    }

    /// Each writer's newest manifest, opened: its number and JSON (a delta laid on its base, so
    /// `files` is every record).
    fn newest(&self, d: &str) -> Option<(i64, Value)> {
        let prefix = pile_sync::manifest_prefix(&self.keys, writer_id(d));
        let name = self.raw.list(&prefix).unwrap().into_iter().max()?;
        let seq = name[prefix.len()..].parse().unwrap();
        let open = |name: &str| -> Value {
            let sealed = self.raw.get(name).unwrap().unwrap();
            serde_json::from_slice(&self.keys.open(name, &sealed).unwrap()).unwrap()
        };
        let mut json = open(&name);
        if let Some(base) = json["base"].as_u64().filter(|&b| b as i64 != seq) {
            let full = open(&format!("{prefix}{base:012}"));
            let mut files = full["files"].as_object().cloned().unwrap_or_default();
            for (path, r) in json["files"].as_object().into_iter().flatten() {
                files.insert(path.clone(), r.clone());
            }
            json["files"] = Value::Object(files);
        }
        Some((seq, json))
    }

    fn name_of(&self, writer: &str) -> String {
        for d in ["A", "B", "P"] {
            if writer_id(d) == writer {
                return d.to_owned();
            }
        }
        panic!("{}: a version names writer {writer}", self.at)
    }

    /// A record's or index entry's `v`, by model device.
    fn v_of(&self, json: &Value) -> BTreeMap<String, i64> {
        json.get("v")
            .and_then(Value::as_object)
            .map(|v| v.iter().map(|(w, s)| (self.name_of(w), s.as_i64().unwrap())).collect())
            .unwrap_or_default()
    }

    fn same_record(&self, real: &Value, want: &model::Rec, what: &str) {
        let gone = real["gone"].as_bool().unwrap_or(false);
        assert_eq!(gone, want.gone, "{}: {what}: whether it's a delete ({real})", self.at);
        assert_eq!(real["s"].as_i64(), Some(want.s), "{}: {what}'s number ({real})", self.at);
        assert_eq!(self.v_of(real), want.v, "{}: {what}'s v ({real})", self.at);
        assert_eq!(real["h"].as_str().unwrap_or(""), hash(want.c.h), "{}: {what}'s content ({real})", self.at);
        if want.c.h != 0 {
            assert_eq!(real["m"].as_i64(), Some(BASE + want.c.m), "{}: {what}'s time ({real})", self.at);
        }
        if !want.gone {
            assert_eq!(real["t"].as_i64(), Some(BASE + want.t), "{}: {what}'s t ({real})", self.at);
        }
    }

    fn same_records(&self, real: &Value, want: &BTreeMap<model::Path, model::Rec>, what: &str) {
        let real: BTreeMap<String, Value> = real
            .as_object()
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
            .unwrap_or_default();
        let names: BTreeSet<String> = want.keys().map(rel).collect();
        assert_eq!(real.keys().cloned().collect::<BTreeSet<_>>(), names, "{}: the paths {what} names", self.at);
        for (p, r) in want {
            self.same_record(&real[&rel(p)], r, &format!("{what} at {}", rel(p)));
        }
    }

    /// The real state against the model's.
    pub fn check(&self, s: &model::World) {
        for (d, dev) in &self.devices {
            let m = &s.dev[d];
            // The files on its disk: their bytes and times.
            let want: BTreeMap<String, (i64, i64)> = m.disk.iter().map(|(p, c)| (rel(p), (c.h, BASE + c.m))).collect();
            assert_eq!(dev.disk(), want, "{}: {d}'s files", self.at);
            // What its index says of each path.
            let index = dev.index();
            let here: BTreeMap<String, Value> = index["here"]
                .as_object()
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect())
                .unwrap_or_default();
            let names: BTreeSet<String> = m.here.keys().map(rel).collect();
            assert_eq!(here.keys().cloned().collect::<BTreeSet<_>>(), names, "{}: the paths {d}'s index knows", self.at);
            for (p, h) in &m.here {
                let real = &here[&rel(p)];
                let what = format!("{d}'s index at {}", rel(p));
                assert_eq!(real["h"].as_str().unwrap_or(""), hash(h.c.h), "{}: {what} ({real})", self.at);
                if h.c.h != 0 {
                    assert_eq!(real["m"].as_i64(), Some(BASE + h.c.m), "{}: {what}: time ({real})", self.at);
                }
                assert_eq!(self.v_of(real), h.v, "{}: {what}: v ({real})", self.at);
                assert_eq!(!real["stat"].is_null(), h.on, "{}: {what}: whether it's here ({real})", self.at);
                assert_eq!(real["fetched"].as_bool().unwrap_or(false), h.fetched, "{}: {what}: fetched ({real})", self.at);
            }
            self.same_records(&index["pending"], &m.pending, &format!("{d}'s recorded conflicts"));
            for (x, records) in &m.others {
                if x == d {
                    continue;
                }
                self.same_records(&index["others"][writer_id(x)]["files"], records, &format!("what {d} took of {x}'s"));
            }
        }
        // Each device's newest manifest: its number and its records.
        for (d, &seq) in &s.seq {
            let newest = self.newest(d);
            assert_eq!(newest.as_ref().map_or(0, |(n, _)| *n), seq, "{}: {d}'s newest manifest", self.at);
            if let Some((_, json)) = newest {
                self.same_records(&json["files"], &s.man[d], &format!("{d}'s manifest"));
            }
        }
        // The parts in the bucket: every content the model says is there, and nothing else.
        let parts: BTreeSet<String> = self.raw.list("o/").unwrap().into_iter().collect();
        let want: BTreeSet<String> = s
            .parts
            .iter()
            .map(|&h| format!("o/{}", self.keys.name(&format!("f/{}", hash(h)))))
            .collect();
        assert_eq!(parts, want, "{}: the parts in the bucket", self.at);
        self.nothing_readable();
    }

    /// Nothing in the bucket is readable: no file's name or bytes, no writer id, in its names or
    /// bytes.
    pub fn nothing_readable(&self) {
        for file in files_in(self.bucket.path()) {
            let name = file.strip_prefix(self.bucket.path()).unwrap().to_string_lossy().into_owned();
            let read = fs::read(&file).unwrap();
            for word in [MARK, "01JA0000"] {
                assert!(!name.contains(word), "{}: the bucket's name {name} shows {word}", self.at);
                assert!(!read.windows(word.len()).any(|b| b == word.as_bytes()), "{}: {name} shows {word}", self.at);
            }
        }
    }

    /// G5 on the real devices, settled: every version of the trace that no version came after is
    /// on every Mac (at its path or beside it) and known to the iPhone with its parts in the
    /// bucket.
    pub fn holds_every_version(&self, s: &model::World) {
        let parts: BTreeSet<String> = self.raw.list("o/").unwrap().into_iter().collect();
        for x in &s.vers {
            if x.c == 0 || s.superseded(x) {
                continue;
            }
            for (d, dev) in &self.devices {
                let beside = |name: &str| {
                    let stem = format!("{MARK}{}", x.p.base);
                    name == format!("{stem}.bin") || (name.starts_with(&format!("{stem} (from ")) && name.ends_with(".bin"))
                };
                let on_disk = dev.disk().iter().any(|(name, (h, _))| beside(name) && *h == x.c);
                let known = d == PHONE
                    && parts.contains(&format!("o/{}", self.keys.name(&format!("f/{}", hash(x.c)))))
                    && dev.index()["here"]
                        .as_object()
                        .is_some_and(|here| here.iter().any(|(name, h)| beside(name) && h["h"] == hash(x.c)));
                assert!(on_disk || known, "{}: version {:?} ({} at {}) isn't on {d}", self.at, x.id, x.c, rel(&x.p));
            }
        }
    }

    /// G4 on the real devices, settled: every Mac holds the same files; what the iPhone knows of
    /// each path is that, and what it has is that.
    pub fn holds_agreement(&self) {
        let macs: Vec<(&String, BTreeMap<String, i64>)> = self
            .devices
            .iter()
            .filter(|(d, _)| *d != PHONE)
            .map(|(d, dev)| (d, dev.disk().into_iter().map(|(n, (h, _))| (n, h)).collect()))
            .collect();
        for (d, files) in &macs[1..] {
            assert_eq!(*files, macs[0].1, "{}: {d} and {} hold different files", self.at, macs[0].0);
        }
        if let Some(phone) = self.devices.get(PHONE) {
            let knows: BTreeMap<String, String> = phone.index()["here"]
                .as_object()
                .map(|here| {
                    here.iter()
                        .filter(|(_, h)| !h["h"].as_str().unwrap_or("").is_empty())
                        .map(|(n, h)| (n.clone(), h["h"].as_str().unwrap().to_owned()))
                        .collect()
                })
                .unwrap_or_default();
            let mac: BTreeMap<String, String> = macs[0].1.iter().map(|(n, &h)| (n.clone(), hash(h))).collect();
            assert_eq!(knows, mac, "{}: what the iPhone knows of each path", self.at);
        }
    }

    /// G8: every delete in a newest manifest is of a file its device's user removed (`removed`:
    /// the model paths each device removed or renamed away).
    pub fn holds_no_delete_unasked(&self, removed: &BTreeMap<String, BTreeSet<String>>) {
        for d in self.devices.keys() {
            let Some((_, json)) = self.newest(d) else { continue };
            for (name, r) in json["files"].as_object().into_iter().flatten() {
                if r["gone"].as_bool().unwrap_or(false) {
                    assert!(
                        removed.get(d).is_some_and(|r| r.contains(name)),
                        "{}: {d} published a delete of {name}, which its user never removed",
                        self.at
                    );
                }
            }
        }
    }

    /// G5: every record in a newest manifest names parts that are in the bucket.
    pub fn holds_parts_named(&self) {
        let parts: BTreeSet<String> = self.raw.list("o/").unwrap().into_iter().collect();
        for d in self.devices.keys() {
            let Some((_, json)) = self.newest(d) else { continue };
            for (name, r) in json["files"].as_object().into_iter().flatten() {
                for part in r["p"].as_array().into_iter().flatten() {
                    let hash = part[0].as_str().unwrap();
                    let object = format!("o/{}", self.keys.name(&format!("f/{hash}")));
                    assert!(parts.contains(&object), "{}: {d}'s record of {name} names a part not in the bucket", self.at);
                }
            }
        }
    }
}
