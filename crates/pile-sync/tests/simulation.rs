//! Three devices and a folder bucket through a seeded run of what happens to them: writing and
//! deleting lines on three pages, syncs, pushes and pulls on their own, pushes and pulls cut off
//! part way (some writes lost, some gone through with their answer lost), a device's memory of
//! what it noticed lost as a restart loses it, manifests deleted from the bucket (newest or any,
//! as a leaked token could), a copy of one device syncing as it, and one device on an older
//! build (`Formats`). Then everything settles, and:
//!
//! - every device holds the same text on every page (G4);
//! - every line any device typed is there, unless a device deleted it (G5);
//! - a deleted manifest a device had taken is reported as a rollback, the copy is stopped, and
//!   nothing it wrote reaches anyone (G8);
//! - the older build was never sent a manifest it couldn't read once it had been seen.
//!
//! Each seed runs the same steps every time (`PILE_SIM_SEED=<n>` runs just that one); requests
//! within one push or pull go in parallel, so which of them a cut-off push got through first can
//! vary, never what's checked.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use common::{Device, files};
use jiff::{ToSpan, Zoned};
use pile_core::{Doc, PileDir, Src, log};
use pile_sync::{FolderStore, Formats, Keys, Report, Store, Sync};

const A: &str = "01JA00000000000000000000AA";
const B: &str = "01JA00000000000000000000BB";
const C: &str = "01JA00000000000000000000CC";
const PAGES: [&str; 3] = ["a.md", "b.md", "c.md"];
const NEWER: Formats = Formats {
    reads: Formats::BUILD.reads + 1,
    writes: Formats::BUILD.writes + 1,
};

/// xorshift64*: the same steps for a seed on every run.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// What a cut-off push or pull does to requests.
#[derive(Clone, Copy, Debug)]
struct Cut {
    put: bool,
    /// Names starting with this…
    prefix: &'static str,
    /// …whose next hex digit is one of these (bits) fail…
    digits: u16,
    /// …after going through (a write whose answer was lost).
    through: bool,
}

/// The folder bucket, cut off on cue. Which names fail depends only on the names, so a seed
/// cuts off the same requests whatever order they go in.
struct Bucket {
    inner: Box<dyn Store>,
    cut: Mutex<Option<Cut>>,
}

impl Bucket {
    fn hit(&self, put: bool, name: &str) -> Option<Cut> {
        let cut = (*self.cut.lock().unwrap())?;
        let digit = name.strip_prefix(cut.prefix)?.chars().next()?.to_digit(16)?;
        (cut.put == put && cut.digits & (1 << digit) != 0).then_some(cut)
    }
}

fn dropped() -> io::Error {
    io::Error::other("the connection dropped")
}

impl Store for Bucket {
    fn put_new(&self, name: &str, bytes: &[u8]) -> io::Result<bool> {
        match self.hit(true, name) {
            Some(cut) => {
                if cut.through {
                    self.inner.put_new(name, bytes)?;
                }
                Err(dropped())
            }
            None => self.inner.put_new(name, bytes),
        }
    }

    fn get(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        if self.hit(false, name).is_some() {
            return Err(dropped());
        }
        self.inner.get(name)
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

struct Sim {
    devices: Vec<(Device, Formats)>,
    bucket_dir: tempfile::TempDir,
    /// The bucket, as each device reaches it: the folder itself, or pile's own server over it,
    /// each device signing with a key of its own.
    stores: Vec<Bucket>,
    /// The folder, read straight.
    raw: FolderStore,
    server: Option<pile_server_native::Running>,
    keys: Keys,
    rng: Rng,
    t: Zoned,
    typed: BTreeSet<String>,
    deleted: BTreeSet<String>,
    n: usize,
    rollbacks: usize,
}

impl Sim {
    fn new(seed: u64, through_server: bool) -> Sim {
        let bucket = tempfile::tempdir().unwrap();
        let master = [seed as u8; 32];
        let (server, inner): (_, Vec<Box<dyn Store>>) = if through_server {
            let (server, stores) = common::server_with(bucket.path(), &master, 3);
            (Some(server), stores.into_iter().map(|s| Box::new(s) as Box<dyn Store>).collect())
        } else {
            (None, (0..3).map(|_| Box::new(FolderStore::new(bucket.path())) as Box<dyn Store>).collect())
        };
        Sim {
            // The Mac and the phone run a newer build than the iPad.
            devices: vec![
                (Device::new(A, "Mac"), NEWER),
                (Device::new(B, "iPhone"), NEWER),
                (Device::new(C, "iPad"), Formats::BUILD),
            ],
            stores: inner.into_iter().map(|inner| Bucket { inner, cut: Mutex::new(None) }).collect(),
            raw: FolderStore::new(bucket.path()),
            bucket_dir: bucket,
            server,
            keys: Keys::new(&master),
            rng: Rng::new(seed),
            t: "2026-10-26T09:00:00[Asia/Kolkata]".parse().unwrap(),
            typed: BTreeSet::new(),
            deleted: BTreeSet::new(),
            n: 0,
            rollbacks: 0,
        }
    }

    fn sync_of<'a>(&'a self, i: usize) -> Sync<'a> {
        let (device, formats) = &self.devices[i];
        Sync::new(&device.pile, &self.stores[i], &self.keys, device.name).with_formats(*formats)
    }

    fn run(&self, i: usize) -> io::Result<Report> {
        self.sync_of(i).run(&self.t)
    }

    /// Writes on a page as an editor would, with the change exactly where it's made (a diff of
    /// whole texts can move an insert next to repeated text): a new line at a line's start, or
    /// one whole line taken out.
    fn edit(&mut self, i: usize, page: &str) {
        let pile = &self.devices[i].0.pile;
        let (mut doc, _) = Doc::open(pile.root().join(page), pile, &self.t).unwrap();
        let text = doc.text();
        let body = doc.body().to_owned();
        assert!(text.ends_with(&body));
        let front = text.len() - body.len();
        let mut starts = vec![front];
        starts.extend(body.match_indices('\n').map(|(at, _)| front + at + 1));
        let lines = starts.len() - 1;
        let op = if lines > 0 && self.rng.below(5) == 0 {
            let k = self.rng.below(lines as u64) as usize;
            let gone = &text[starts[k]..starts[k + 1]];
            self.deleted.insert(gone.to_owned());
            log::Op::replace(starts[k], starts[k + 1], "")
        } else {
            self.n += 1;
            let line = format!("{} wrote line {}\n", self.devices[i].0.name, self.n);
            let at = starts[self.rng.below(starts.len() as u64) as usize];
            self.typed.insert(line.clone());
            log::Op::replace(at, at, line)
        };
        doc.apply(vec![op], Src::Key, &self.t, &self.t).unwrap();
        doc.close(&self.t).unwrap();
    }

    fn prefix(&self, writer: &str) -> String {
        format!("m/{}/", self.keys.name(&format!("w/{writer}")))
    }

    /// `writer`'s manifests in the bucket, oldest first: (number, name).
    fn manifests(&self, writer: &str) -> Vec<(u64, String)> {
        let prefix = self.prefix(writer);
        let mut out: Vec<(u64, String)> = self
            .raw
            .list(&prefix)
            .unwrap()
            .into_iter()
            .map(|name| (name[prefix.len()..].parse().unwrap(), name))
            .collect();
        out.sort();
        out
    }

    /// The number of `writer`'s manifest device `i` last took, from its sync state.
    fn taken(&self, i: usize, writer: &str) -> Option<u64> {
        let sync = self.devices[i].0.pile.private().join("sync");
        let state = files(&sync)
            .into_iter()
            .find(|p| p.extension().is_some_and(|e| e == "json"))?;
        let json: serde_json::Value = serde_json::from_slice(&fs::read(state).ok()?).ok()?;
        json["seen"][writer]["seq"].as_u64()
    }

    /// A manifest's plaintext, as the bucket holds it; `None` for one written over.
    fn try_open(&self, name: &str) -> Option<serde_json::Value> {
        let sealed = self.raw.get(name).unwrap()?;
        serde_json::from_slice(&self.keys.open(name, &sealed).ok()?).ok()
    }

    fn open(&self, name: &str) -> serde_json::Value {
        self.try_open(name).expect("a manifest")
    }

    fn step(&mut self) {
        let i = self.rng.below(3) as usize;
        match self.rng.below(100) {
            0..40 => {
                let page = PAGES[self.rng.below(PAGES.len() as u64) as usize];
                self.edit(i, page);
            }
            40..62 => {
                self.run(i).unwrap();
            }
            62..69 => {
                let mut report = Report::default();
                self.sync_of(i).push(&self.t, &mut report).unwrap();
            }
            69..76 => {
                let mut report = Report::default();
                self.sync_of(i).pull(&self.t, &mut report).unwrap();
            }
            76..88 => {
                // Cut off part way through a push (or a pull), perhaps then restarted, which
                // forgets what this process noticed being written.
                let put = self.rng.below(4) != 0;
                let prefix = if put {
                    ["c/", "o/", "m/"][self.rng.below(3) as usize]
                } else {
                    ["c/", "m/"][self.rng.below(2) as usize]
                };
                *self.stores[i].cut.lock().unwrap() = Some(Cut {
                    put,
                    prefix,
                    digits: self.rng.next() as u16,
                    through: self.rng.below(2) == 0,
                });
                // Cut off: an error, or nothing it touched was cut.
                let _ = self.run(i);
                *self.stores[i].cut.lock().unwrap() = None;
                if self.rng.below(2) == 0 {
                    pile_core::dirty::put_back_all(&self.devices[i].0.pile.private());
                }
            }
            88..94 => self.delete_manifest(i),
            _ => {}
        }
        self.t = self.t.checked_add((5 + self.rng.below(85) as i64).seconds()).unwrap();
    }

    /// One of device `i`'s manifests goes from the bucket, or has something else written over
    /// it, as a leaked token could (manifests aren't locked): the newest, or any. A device that
    /// had taken the newest is told the bucket went back.
    fn delete_manifest(&mut self, i: usize) {
        let writer = self.devices[i].0.pile.writer().to_owned();
        let own = self.manifests(&writer);
        if own.is_empty() {
            return;
        }
        let newest = self.rng.below(2) == 0;
        let at = if newest {
            own.len() - 1
        } else {
            self.rng.below(own.len() as u64) as usize
        };
        let (seq, name) = own[at].clone();
        if self.server.is_some() {
            // Through the server nothing is written over, and only a device removes its own
            // manifests: this one does (as a pruning gone wrong would).
            self.stores[i].inner.delete(&name).unwrap();
        } else if self.rng.below(2) == 0 {
            self.raw.delete(&name).unwrap();
        } else {
            fs::write(self.bucket_dir.path().join(&name), b"written over").unwrap();
        }
        if !newest {
            return;
        }
        for j in 0..3 {
            if j == i || self.taken(j, &writer) != Some(seq) {
                continue;
            }
            let mut report = Report::default();
            self.sync_of(j).pull(&self.t, &mut report).unwrap();
            assert!(
                report.problems.iter().any(|p| {
                    p.contains("older than one taken before")
                        || p.contains("gone from the bucket")
                        || p.contains("skipped")
                }),
                "{}: {:?}",
                self.devices[j].0.name,
                report.problems
            );
            self.rollbacks += 1;
        }
    }

    /// A copy of device `i` (its disk cloned) writes and syncs as it, after the device itself
    /// published more: it's stopped, and nothing it wrote is published.
    fn fork(&mut self, i: usize) -> (tempfile::TempDir, String) {
        let copy_dir = tempfile::tempdir().unwrap();
        let root = copy_dir.path().canonicalize().unwrap().join("Pile");
        copy(self.devices[i].0.pile.root(), &root);
        let writer = self.devices[i].0.pile.writer().to_owned();
        let clone = PileDir::new(root, writer);
        self.edit(i, PAGES[0]);
        self.run(i).unwrap();
        let line = "the copy wrote this\n".to_owned();
        let (mut doc, _) = Doc::open(clone.root().join(PAGES[0]), &clone, &self.t).unwrap();
        let body = format!("{}{line}", doc.body());
        doc.update(&body, Src::Key, &self.t, &self.t).unwrap();
        doc.close(&self.t).unwrap();
        // Through the server the copy signs as the device it was copied from (its Keychain
        // came along, as a restored backup's does).
        let err = Sync::new(&clone, &self.stores[i], &self.keys, "copy")
            .with_formats(self.devices[i].1)
            .run(&self.t)
            .unwrap_err();
        assert!(err.to_string().contains("syncing as this one"), "{err}");
        (copy_dir, line)
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// The pages a device has, by their place in the pile.
fn pages(root: &Path) -> BTreeSet<PathBuf> {
    files(root)
        .into_iter()
        .filter(|p| !p.starts_with(root.join(".pile")))
        .map(|p| p.strip_prefix(root).unwrap().to_owned())
        .collect()
}

/// One seeded run; how many rollbacks devices were told of.
fn simulate(seed: u64, steps: usize, through_server: bool) -> usize {
    let mut sim = Sim::new(seed, through_server);

    // The newer builds start before the iPad is seen: the Mac's first manifest is in the newer
    // format, which the iPad says it can't read, and takes nothing of.
    sim.edit(0, PAGES[0]);
    sim.run(0).unwrap();
    let mac = sim.manifests(A);
    assert_eq!(sim.open(&mac.last().unwrap().1)["f"], NEWER.writes, "{seed}");
    let report = sim.run(2).unwrap();
    assert!(
        report
            .problems
            .iter()
            .any(|p| p.contains("Mac writes a newer format")),
        "{seed}: {:?}",
        report.problems
    );
    assert_eq!(sim.devices[2].0.read(PAGES[0]), None, "{seed}");
    // Once the Mac has seen it, it writes what the iPad reads, and the iPad takes it.
    sim.run(0).unwrap();
    sim.run(0).unwrap();
    assert_eq!(
        sim.open(&sim.manifests(A).last().unwrap().1)["f"],
        Formats::BUILD.writes,
        "{seed}"
    );
    sim.run(2).unwrap();
    assert_eq!(
        sim.devices[2].0.read(PAGES[0]),
        sim.devices[0].0.read(PAGES[0]),
        "{seed}"
    );

    let fork_at = sim.rng.below(steps as u64) as usize;
    let mut forked = None;
    for step in 0..steps {
        if step == fork_at {
            let i = sim.rng.below(3) as usize;
            forked = Some(sim.fork(i));
        }
        sim.step();
    }

    // Everything settles: no more cuts, every device syncs in turn, minutes apart, so what was
    // held back goes too.
    for _ in 0..5 {
        sim.t = sim.t.checked_add(6.minutes()).unwrap();
        for i in 0..3 {
            sim.run(i).unwrap();
        }
    }

    // G5, all of it: every device's whole history, bookkeeping included, is on every other
    // device byte for byte.
    for (writer, _) in &sim.devices {
        let log = writer.pile.private().join("log");
        let own: Vec<PathBuf> = files(&log)
            .into_iter()
            .filter(|p| {
                p.extension().is_some_and(|e| e == "log")
                    && p.parent()
                        .and_then(|d| d.file_name())
                        .is_some_and(|d| d == writer.pile.writer())
            })
            .collect();
        assert!(!own.is_empty(), "{seed}: {} has history", writer.name);
        for (other, _) in &sim.devices {
            if other.pile.writer() == writer.pile.writer() {
                continue;
            }
            for segment in &own {
                let theirs = other
                    .pile
                    .private()
                    .join("log")
                    .join(segment.strip_prefix(&log).unwrap());
                let (there, here) = (fs::read(&theirs).ok(), fs::read(segment).unwrap());
                assert!(
                    there.as_ref() == Some(&here),
                    "{seed}: {}'s {} on {}: {:?} bytes of {}",
                    writer.name,
                    segment.display(),
                    other.name,
                    there.map(|b| b.len()),
                    here.len()
                );
            }
        }
    }

    // G4: every device has the same pages, with the same text.
    let roots: Vec<PathBuf> = sim
        .devices
        .iter()
        .map(|(d, _)| d.pile.root().to_owned())
        .collect();
    let have = pages(&roots[0]);
    for root in &roots[1..] {
        assert_eq!(pages(root), have, "{seed}: the same pages");
    }
    let wanted: BTreeSet<PathBuf> = PAGES.iter().map(PathBuf::from).collect();
    assert!(have.is_subset(&wanted), "{seed}: nothing set aside: {have:?}");
    let mut all = String::new();
    for page in &have {
        let text = fs::read_to_string(roots[0].join(page)).unwrap();
        for root in &roots[1..] {
            assert_eq!(
                fs::read_to_string(root.join(page)).unwrap(),
                text,
                "{seed}: {} converged",
                page.display()
            );
        }
        all.push_str(&text);
    }
    // G5: every line typed is there, once, unless it was deleted.
    for line in sim.typed.difference(&sim.deleted) {
        assert_eq!(all.matches(line.as_str()).count(), 1, "{seed}: {line:?} kept, once");
    }
    // G8: the copy's writing reached nobody.
    let (_copy, copied) = forked.expect("the copy ran");
    assert!(!all.contains(&copied), "{seed}: the copy's writing went nowhere");
    // Once a device writes what the iPad reads, it never goes back to what it can't.
    // (Those written over in the bucket say nothing.)
    for writer in [A, B] {
        let formats: Vec<serde_json::Value> = sim
            .manifests(writer)
            .iter()
            .filter_map(|(_, name)| Some(sim.try_open(name)?["f"].clone()))
            .collect();
        let first = formats
            .iter()
            .position(|f| *f == Formats::BUILD.writes)
            .unwrap_or_else(|| panic!("{seed}: {writer} came down to the iPad's: {formats:?}"));
        assert!(
            formats[first..].iter().all(|f| *f == Formats::BUILD.writes),
            "{seed}: {writer}: {formats:?}"
        );
    }
    sim.rollbacks
}

fn seeds() -> Vec<u64> {
    match std::env::var("PILE_SIM_SEED") {
        Ok(s) => vec![s.parse().unwrap()],
        Err(_) => (1..=12).collect(),
    }
}

#[test]
fn three_devices_converge_and_lose_nothing_through_cuts_deletions_a_copy_and_an_older_build() {
    let rollbacks: usize = seeds().into_iter().map(|seed| simulate(seed, 70, false)).sum();
    assert!(rollbacks > 0, "some seed deleted a manifest a device had taken");
}

/// The same, each device through pile's own server with its own key.
#[test]
fn three_devices_converge_and_lose_nothing_through_pile_s_own_server() {
    let rollbacks: usize = seeds().into_iter().map(|seed| simulate(seed, 70, true)).sum();
    assert!(rollbacks > 0, "some seed removed a manifest a device had taken");
}
