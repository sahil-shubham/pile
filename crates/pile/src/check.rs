//! `pile check`: a fingerprint of a pile that writes nothing in it, for telling that a move, a
//! restore or a sync left it whole (`docs/research/migration.md`): every page's path, size and
//! SHA-256; every history segment's size, SHA-256 and records; what each writer's history of
//! each page replays to; whether each page holds what its history replays to (G2 in
//! `docs/PLAN-guarantees.md`: the file never holds text the history can't reproduce); the
//! snapshot objects; pile's other files under `.pile/`; and what this device's sync states and
//! connections say. `pile check --compare A B` says in words how two fingerprints differ.
//!
//! Nothing here opens a page as a `Doc` or a history as a `DocLog`, which may record, repair or
//! move things: histories are replayed with `log::replay_latest`, which only reads. The pile is
//! walked without following symlinks; `.git/` and Finder's `.DS_Store` files are left out.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use pile_core::Page;
use pile_core::doc::id_in_pile;
use pile_core::format;
use pile_core::log::{self, Record};
use pile_sync::StateSummary;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const USAGE: &str = "usage: pile check [<pile folder>] [--out FILE] [--writer ID] [--no-keychain]\n       \
pile check --bucket [--out FILE]\n       \
pile check --compare A.json B.json\n\
Writes a fingerprint of the pile (by default $PILE_DIR, else ~/Pile) as JSON to stdout or FILE (never inside the pile), \
writing nothing in the pile. Pages are checked against the history of this device's writer, or --writer's. \
--no-keychain leaves out this device's sync connections (read from the Keychain, secrets never shown).\n\
--bucket lists every object in the bucket this device syncs with (one listing, nothing read or written) with what \
the bucket says of each (an S3 ETag), so a later list shows any object removed or rewritten.\n\
--compare says how two fingerprints, or two bucket lists, differ; it exits 0 when pages and histories (or the \
bucket's kept objects) are the same, 1 when they aren't.";

/// The fingerprint's own format.
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Fingerprint {
    pub pile_check: u32,
    /// The pile's folder, as the file system resolves it.
    pub folder: String,
    /// When it was taken (RFC 3339).
    pub taken: String,
    /// The writer pages were checked against: this device's, unless another was asked for.
    pub writer: Option<String>,
    /// Every file in the pile outside `.pile/` (and `.git/`), by path relative to the pile.
    pub pages: BTreeMap<String, PagePrint>,
    /// Document id → writer → what that writer's history of it replays to.
    pub histories: BTreeMap<String, BTreeMap<String, HistoryPrint>>,
    /// Every file under `.pile/log/`, by path relative to `.pile/`.
    pub segments: BTreeMap<String, SegmentPrint>,
    pub objects: ObjectsPrint,
    /// Every other file under `.pile/`: pile's bookkeeping (window places, settings, sync
    /// states, markers), which changes as pile runs.
    pub bookkeeping: BTreeMap<String, FilePrint>,
    pub sync: SyncPrint,
    /// Anything that couldn't be read or doesn't hold together.
    pub problems: Vec<String>,
    /// What's worth knowing but isn't wrong.
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PagePrint {
    pub size: u64,
    pub sha256: String,
    /// The document id its history is kept under, for a page with history or an id of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub history: Agreement,
}

/// How a page compares with its history (G2).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Agreement {
    /// It holds exactly what its history replays to.
    Same,
    /// It holds an earlier state of its history (a save cut short): pile saves the latest
    /// forward when the page opens.
    Earlier,
    /// It holds text its history doesn't: changed outside pile since pile last saw it, which pile
    /// records as an outside edit when the page opens.
    Differs,
    /// pile has no history of it (a file pile never opened, an image).
    None,
    /// Its history is in a format this build can't read, or no segment of it verifies.
    Unreadable,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HistoryPrint {
    /// Its segments (set-aside ones not counted) and the verified records in them.
    pub segments: usize,
    pub records: usize,
    /// The sequence number, SHA-256 and length of the text it replays to; absent when it
    /// replays to nothing (see `unreadable`).
    pub seq: Option<u64>,
    pub replays_to: Option<String>,
    pub len: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SegmentPrint {
    pub size: u64,
    pub sha256: String,
    /// Records that verify, from the start up to the first that doesn't.
    pub records: usize,
    pub format: u32,
    /// Set aside as damaged (`<day>.log.damaged`), not read as history.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub set_aside: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ObjectsPrint {
    pub count: usize,
    pub bytes: u64,
    /// Their names (BLAKE3, hex), sorted.
    pub names: Vec<String>,
    /// Objects whose contents aren't what their name (their BLAKE3) says.
    pub damaged: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FilePrint {
    pub size: u64,
    pub sha256: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SyncPrint {
    /// The sync states in `.pile/sync/`: what each device last pushed and pulled through each
    /// connection key.
    pub states: Vec<StateSummary>,
    /// This device's connection (none or one), from the Keychain, no secrets; absent with
    /// --no-keychain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connections: Option<Vec<ConnectionPrint>>,
    /// For each of this writer's sync states that pushed: the pages with history its latest
    /// manifest doesn't name, which other devices don't get from this one.
    #[serde(default)]
    pub not_pushed: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ConnectionPrint {
    /// `Cloudflare R2`, `S3`, `folder` or `pile's server`.
    pub kind: String,
    /// The Keychain account it's kept under.
    pub account: String,
    /// Where: the endpoint and bucket, the folder, or the server's address.
    pub place: String,
    /// The bucket, for a bucket connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    /// The bucket token's id (not its secret), and its name in Cloudflare if pile made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_name: Option<String>,
    /// This device's id on the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// The tag of its encryption key (`pile_sync::state_tag`): the sync state it keeps.
    pub key_tag: Option<String>,
}

/// Every object in a bucket, as its listing says (`pile check --bucket`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BucketList {
    pub pile_bucket_list: u32,
    /// The Keychain account and the place it connects to.
    pub account: String,
    pub place: String,
    pub taken: String,
    /// Object → what the listing says of it: an S3 ETag (for what pile writes, an MD5 of its
    /// bytes); for a folder, its inode, size and time.
    pub objects: BTreeMap<String, Option<String>>,
}

/// `pile check …`; exits 0 when done (or, comparing, the same), 1 when comparing found
/// differences or something failed, 2 on a usage error.
pub fn run(args: &[String]) -> i32 {
    match parse(args) {
        Ok(Command::Compare(a, b)) => match compare_files(&a, &b) {
            Ok(same) => i32::from(!same),
            Err(message) => {
                eprintln!("pile check: {message}");
                1
            }
        },
        Ok(Command::Take(options)) => match take(&options) {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("pile check: {message}");
                1
            }
        },
        Ok(Command::Bucket(out)) => match list_bucket(out.as_deref()) {
            Ok(()) => 0,
            Err(message) => {
                eprintln!("pile check: {message}");
                1
            }
        },
        Err(()) => {
            eprintln!("{USAGE}");
            2
        }
    }
}

enum Command {
    Take(Options),
    Bucket(Option<PathBuf>),
    Compare(PathBuf, PathBuf),
}

#[derive(Default)]
struct Options {
    folder: Option<PathBuf>,
    out: Option<PathBuf>,
    writer: Option<String>,
    no_keychain: bool,
}

fn parse(args: &[String]) -> Result<Command, ()> {
    if args.first().map(String::as_str) == Some("--compare") {
        return match &args[1..] {
            [a, b] => Ok(Command::Compare(a.into(), b.into())),
            _ => Err(()),
        };
    }
    if args.first().map(String::as_str) == Some("--bucket") {
        return match &args[1..] {
            [] => Ok(Command::Bucket(None)),
            [flag, out] if flag == "--out" || flag == "-o" => Ok(Command::Bucket(Some(out.into()))),
            _ => Err(()),
        };
    }
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" | "-o" => options.out = Some(args.next().ok_or(())?.into()),
            "--writer" => options.writer = Some(args.next().ok_or(())?.clone()),
            "--no-keychain" => options.no_keychain = true,
            flag if flag.starts_with('-') => return Err(()),
            folder if options.folder.is_none() => options.folder = Some(folder.into()),
            _ => return Err(()),
        }
    }
    Ok(Command::Take(options))
}

fn take(options: &Options) -> Result<(), String> {
    let folder = match &options.folder {
        Some(folder) => folder.clone(),
        None => match std::env::var_os("PILE_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?).join("Pile"),
        },
    };
    let folder = folder
        .canonicalize()
        .map_err(|e| format!("{}: {e}", folder.display()))?;
    if !folder.is_dir() {
        return Err(format!("{} isn't a folder", folder.display()));
    }
    // Written beside the pile, never in it: the fingerprint promises the pile is left as found.
    let out = match &options.out {
        Some(out) => {
            let parent = out
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let parent = parent
                .canonicalize()
                .map_err(|e| format!("{}: {e}", parent.display()))?;
            if parent.starts_with(&folder) {
                return Err(format!(
                    "{} is inside the pile; write the fingerprint somewhere else",
                    out.display()
                ));
            }
            Some(parent.join(out.file_name().ok_or("--out needs a file name")?))
        }
        None => None,
    };
    let writer = options.writer.clone().or_else(this_device);
    let started = Instant::now();
    let mut print = fingerprint(&folder, writer.as_deref());
    if !options.no_keychain {
        print.sync.connections = Some(connections());
    }
    let json = serde_json::to_string_pretty(&print).map_err(|e| e.to_string())? + "\n";
    match out {
        Some(out) => {
            std::fs::write(&out, json).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        None => print!("{json}"),
    }
    eprintln!(
        "pile check: {} pages, {} histories, {} segments, {} objects in {:.2} s{}",
        print.pages.len(),
        print.histories.len(),
        print.segments.len(),
        print.objects.count,
        started.elapsed().as_secs_f64(),
        match print.problems.len() {
            0 => String::new(),
            n => format!("; {n} problems (see \"problems\")"),
        }
    );
    let count = |a: Agreement| print.pages.values().filter(|p| p.history == a).count();
    eprintln!(
        "  pages: {} the same as their history, {} an earlier state of it, {} changed outside pile, {} unreadable, {} without history",
        count(Agreement::Same),
        count(Agreement::Earlier),
        count(Agreement::Differs),
        count(Agreement::Unreadable),
        count(Agreement::None)
    );
    for (file, missing) in &print.sync.not_pushed {
        eprintln!("  {file}: {} pages with history not in its last push", missing.len());
    }
    Ok(())
}

/// This device's writer, if it has one yet: read, never made (`device::writer` would make it).
fn this_device() -> Option<String> {
    let text = std::fs::read_to_string(pile_core::device::state_dir()?.join("writer")).ok()?;
    let id = text.lines().next()?.trim();
    pile_core::device::is_writer(id).then(|| id.to_owned())
}

/// This device's connection as the Keychain holds it for pile's account (`PILE_SYNC_ACCOUNT`),
/// without secrets: none, or one, and during a move the one kept beside it (its kind ends
/// "(kept beside, for going back)" or "(kept from a move)").
fn connections() -> Vec<ConnectionPrint> {
    let account = crate::sync::account();
    let c = match pile_sync::connection::Connection::load(&account) {
        Ok(Some(c)) => c,
        Ok(None) => return Vec::new(),
        Err(e) => {
            eprintln!("pile check: the sync connection couldn't be read: {e}");
            return Vec::new();
        }
    };
    let mut out = vec![connection_print(&c, &account)];
    if let Some(kept) = &c.moving {
        let mut print = connection_print(kept, &account);
        print.kind.push_str(if kept.server.is_none() { " (kept beside, for going back)" } else { " (kept from a move)" });
        out.push(print);
    }
    out
}

fn connection_print(c: &pile_sync::connection::Connection, account: &str) -> ConnectionPrint {
    let key_tag = c.keys().ok().map(|k| pile_sync::state_tag(&k));
    let account = account.to_owned();
    match &c.server {
        Some(server) => ConnectionPrint {
            kind: "pile's server".into(),
            account,
            place: server.url.clone(),
            bucket: None,
            token: None,
            token_name: None,
            device: server.device_key().ok().map(|k| k.id().to_string()),
            key_tag,
        },
        None => {
            let kind = if c.endpoint.starts_with("file://") {
                "folder"
            } else if c.endpoint.ends_with(".r2.cloudflarestorage.com") {
                "Cloudflare R2"
            } else {
                "S3"
            };
            ConnectionPrint {
                kind: kind.into(),
                account,
                place: c.place(),
                bucket: (kind != "folder").then(|| c.bucket.clone()),
                token: (!c.key_id.is_empty()).then(|| c.key_id.clone()),
                token_name: c.minted.as_ref().map(|m| m.name.clone()),
                device: None,
                key_tag,
            }
        }
    }
}

/// The fingerprint of the pile at `folder` (resolved), its pages checked against `writer`'s
/// history. Reads only; anything unreadable is a problem in it, not an error.
pub fn fingerprint(folder: &Path, writer: Option<&str>) -> Fingerprint {
    let private = folder.join(".pile");
    let mut problems = Vec::new();

    let mut files = Vec::new();
    walk(folder, folder, &mut files, &mut problems, &|rel, _| {
        rel != Path::new(".pile") && rel != Path::new(".git")
    });
    let mut segment_files = Vec::new();
    walk(&private, &private.join("log"), &mut segment_files, &mut problems, &|_, _| true);
    let mut object_files = Vec::new();
    walk(&private, &private.join("objects"), &mut object_files, &mut problems, &|_, _| true);
    let mut other_files = Vec::new();
    walk(&private, &private, &mut other_files, &mut problems, &|rel, _| {
        rel != Path::new("log") && rel != Path::new("objects")
    });

    // Segments, and the states each writer's records say it reached or saved.
    let read = par_map(&segment_files, |rel| {
        let bytes = std::fs::read(private.join(rel)).map_err(|e| format!(".pile/{rel}: {e}"))?;
        let name = rel.rsplit('/').next().unwrap_or_default();
        let records = log::records_in(&bytes);
        let print = SegmentPrint {
            size: bytes.len() as u64,
            sha256: sha256(&bytes),
            records: records.len(),
            format: format::of_segment(&bytes),
            set_aside: !name.ends_with(".log"),
        };
        let states: Vec<String> = records
            .into_iter()
            .filter_map(|record| match record {
                Record::Edit { h, .. } | Record::Merge { h, .. } | Record::Save { h, .. } => Some(h),
                _ => None,
            })
            .collect();
        Ok::<_, String>((print, states))
    });
    let mut segments = BTreeMap::new();
    let mut reached: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut counts: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    let mut before_v2 = BTreeSet::new();
    for (rel, read) in segment_files.iter().zip(read) {
        let (print, states) = match read {
            Ok(read) => read,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let parts: Vec<&str> = rel.split('/').collect();
        let is_segment = !print.set_aside
            && parts.last().is_some_and(|name| name.len() == "YYYY-MM-DD.log".len());
        let records = print.records;
        segments.insert(rel.clone(), print);
        if !is_segment {
            continue;
        }
        let key = match parts.as_slice() {
            ["log", doc, writer, _] => (doc.to_string(), writer.to_string()),
            // Kept directly in the document's folder before log v2: this device's.
            ["log", doc, _] => {
                before_v2.insert(doc.to_string());
                (doc.to_string(), BEFORE_V2.to_owned())
            }
            _ => continue,
        };
        let count = counts.entry(key.clone()).or_default();
        count.0 += 1;
        count.1 += records;
        reached.entry(key).or_default().extend(states);
    }

    // What each writer's history replays to.
    let keys: Vec<&(String, String)> = counts.keys().collect();
    let replays = par_map(&keys, |(doc, who)| {
        // History from before log v2 is read as the writer `DocLog::open` moves it to: this
        // device's, or (none known) on its own.
        let as_writer = match (who.as_str(), writer) {
            (BEFORE_V2, Some(writer)) if !counts.contains_key(&(doc.clone(), writer.to_owned())) => {
                writer
            }
            _ => who,
        };
        log::replay_latest(&private, as_writer, doc)
    });
    let mut histories: BTreeMap<String, BTreeMap<String, HistoryPrint>> = BTreeMap::new();
    let mut replayed: BTreeMap<(String, String), String> = BTreeMap::new();
    for (key, replay) in keys.into_iter().zip(replays) {
        let (segments, records) = counts[key];
        let mut print = HistoryPrint {
            segments,
            records,
            seq: None,
            replays_to: None,
            len: None,
            unreadable: None,
        };
        match replay {
            Ok(Some(state)) => {
                print.seq = Some(state.seq);
                print.len = Some(state.text.len());
                print.replays_to = Some(sha256(state.text.as_bytes()));
                replayed.insert(key.clone(), log::state_hash(&state.text));
            }
            Ok(None) => print.unreadable = Some("no segment's opening snap verifies".into()),
            Err(e) => print.unreadable = Some(e.to_string()),
        }
        let (doc, who) = key;
        histories
            .entry(doc.clone())
            .or_default()
            .insert(who.clone(), print);
    }

    // Pages, each compared with its history.
    let read = par_map(&files, |rel| {
        let path = folder.join(rel);
        let bytes = std::fs::read(&path).map_err(|e| format!("{rel}: {e}"))?;
        let (id, history) = match std::str::from_utf8(&bytes) {
            Ok(text) => {
                let page = Page::parse(text);
                let id = id_in_pile(&page, &path, &private);
                let agreement = agreement(text, &id, writer, &histories, &replayed, &reached);
                let keep = agreement != Agreement::None || page.id().is_some();
                (keep.then_some(id), agreement)
            }
            Err(_) => (None, Agreement::None),
        };
        Ok::<_, String>(PagePrint {
            size: bytes.len() as u64,
            sha256: sha256(&bytes),
            id,
            history,
        })
    });
    let mut pages = BTreeMap::new();
    let mut ids: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (rel, read) in files.iter().zip(read) {
        match read {
            Ok(print) => {
                if let Some(id) = &print.id {
                    ids.entry(id.clone()).or_default().push(rel.clone());
                }
                pages.insert(rel.clone(), print);
            }
            Err(problem) => problems.push(problem),
        }
    }
    for (id, paths) in &ids {
        if paths.len() > 1 {
            problems.push(format!(
                "{} carry the same id ({id}): pile keeps one history for it and tells the copies \
                 apart by which it last saw where",
                paths.join(", ")
            ));
        }
    }
    let notes = before_v2
        .iter()
        .map(|doc| {
            format!(
                ".pile/log/{doc}: history from before log v2, not yet moved under a writer (pile \
                 moves it the next time the page opens)"
            )
        })
        .collect();

    let objects = objects(&private, &object_files, &mut problems);

    let read = par_map(&other_files, |rel| {
        let bytes = std::fs::read(private.join(rel)).map_err(|e| format!(".pile/{rel}: {e}"))?;
        Ok::<_, String>(FilePrint {
            size: bytes.len() as u64,
            sha256: sha256(&bytes),
        })
    });
    let mut bookkeeping = BTreeMap::new();
    for (rel, read) in other_files.into_iter().zip(read) {
        match read {
            Ok(print) => {
                bookkeeping.insert(rel, print);
            }
            Err(problem) => problems.push(problem),
        }
    }

    let states = match pile_sync::state_summaries(&private) {
        Ok(states) => states,
        Err(e) => {
            problems.push(format!(".pile/sync: {e}"));
            Vec::new()
        }
    };
    let not_pushed = states
        .iter()
        .filter(|s| s.pushed.is_some() && Some(s.writer.as_str()) == writer)
        .map(|s| {
            let missing = pages
                .iter()
                .filter(|(_, p)| p.history != Agreement::None)
                .filter(|(_, p)| p.id.as_ref().is_some_and(|id| !s.pushed_docs.contains(id)))
                .map(|(path, _)| path.clone())
                .collect();
            (s.file.clone(), missing)
        })
        .collect();

    Fingerprint {
        pile_check: VERSION,
        folder: folder.display().to_string(),
        taken: jiff::Timestamp::now().to_string(),
        writer: writer.map(str::to_owned),
        pages,
        histories,
        segments,
        objects,
        bookkeeping,
        sync: SyncPrint {
            states,
            connections: None,
            not_pushed,
        },
        problems,
        notes,
    }
}

/// The writer name history from before log v2 is listed under.
const BEFORE_V2: &str = "before-log-v2";

/// How the page holding `text`, known as `id`, compares with its history: `writer`'s if it has
/// one, else any writer's.
fn agreement(
    text: &str,
    id: &str,
    writer: Option<&str>,
    histories: &BTreeMap<String, BTreeMap<String, HistoryPrint>>,
    replayed: &BTreeMap<(String, String), String>,
    reached: &BTreeMap<(String, String), BTreeSet<String>>,
) -> Agreement {
    let Some(writers) = histories.get(id) else {
        return Agreement::None;
    };
    let mine: Vec<&String> = match writer {
        Some(writer) if writers.contains_key(writer) => {
            writers.keys().filter(|w| *w == writer).collect()
        }
        _ => writers.keys().collect(),
    };
    let hash = log::state_hash(text);
    let key = |w: &String| (id.to_owned(), w.clone());
    if mine.iter().all(|w| !replayed.contains_key(&key(w))) {
        return Agreement::Unreadable;
    }
    if mine.iter().any(|w| replayed.get(&key(w)) == Some(&hash)) {
        Agreement::Same
    } else if mine
        .iter()
        .any(|w| reached.get(&key(w)).is_some_and(|states| states.contains(&hash)))
    {
        Agreement::Earlier
    } else {
        Agreement::Differs
    }
}

fn objects(private: &Path, files: &[String], problems: &mut Vec<String>) -> ObjectsPrint {
    let read = par_map(files, |rel| {
        let hex = rel
            .strip_prefix("objects/")
            .map(|hex| hex.replace('/', ""))
            .filter(|hex| hex.len() == 64)
            .ok_or_else(|| format!(".pile/{rel}: not a snapshot object's name"))?;
        let bytes = std::fs::read(private.join(rel)).map_err(|e| format!(".pile/{rel}: {e}"))?;
        let whole = blake3::hash(&bytes).to_hex().as_str() == hex;
        Ok::<_, String>((hex, bytes.len() as u64, whole))
    });
    let mut print = ObjectsPrint::default();
    let mut names = Vec::new();
    for read in read {
        match read {
            Ok((hex, size, whole)) => {
                print.count += 1;
                print.bytes += size;
                if !whole {
                    print.damaged.push(format!("b3:{hex}"));
                }
                names.push(hex);
            }
            Err(problem) => problems.push(problem),
        }
    }
    names.sort();
    print.names = names;
    print
}

/// `f` over `items` on a few threads, results in order. Reading a pile is thousands of small
/// files, mostly waiting on the file system, which threads overlap.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let per = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let f = &f;
        let running: Vec<_> = items
            .chunks(per)
            .map(|chunk| scope.spawn(move || chunk.iter().map(f).collect::<Vec<R>>()))
            .collect();
        running
            .into_iter()
            .flat_map(|thread| thread.join().expect("a check thread panicked"))
            .collect()
    })
}

/// Every file under `dir` (regular files and symlinks, not followed), as paths relative to
/// `base` with `/` between parts, sorted, skipping folders `keep` refuses (given the path
/// relative to `base`) and Finder's `.DS_Store`. Sockets and other special files are left out.
fn walk(
    base: &Path,
    dir: &Path,
    out: &mut Vec<String>,
    problems: &mut Vec<String>,
    keep: &dyn Fn(&Path, bool) -> bool,
) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => {
            problems.push(format!("{}: {e}", dir.display()));
            return;
        }
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let Ok(rel) = path.strip_prefix(base) else {
            continue;
        };
        if entry.file_name() == ".DS_Store" {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            problems.push(format!("{}: unreadable", path.display()));
            continue;
        };
        if kind.is_dir() {
            if keep(rel, true) {
                walk(base, &path, out, problems, keep);
            }
        } else if (kind.is_file() || kind.is_symlink()) && keep(rel, false) {
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.push(rel);
        }
    }
}

fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ---- comparing ------------------------------------------------------------------------------

/// How two fingerprints differ: in pages and histories (`data`: none after a move that lost
/// nothing), and in what changes as pile runs (`other`).
#[derive(Debug, Default)]
pub struct Differences {
    pub data: Vec<String>,
    pub other: Vec<String>,
}

/// Lists every object in the bucket this device's connection reaches, into `out` or stdout: its
/// bucket's, or, on pile's server during a move, the bucket's kept beside (its key still works).
fn list_bucket(out: Option<&Path>) -> Result<(), String> {
    let account = crate::sync::account();
    let kept = pile_sync::connection::Connection::load(&account)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("this device keeps no sync connection (Keychain account {account})"))?;
    let connection = kept.bucket_side().unwrap_or(&kept);
    let store = connection.store().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let objects = store
        .list_tagged("")
        .map_err(|e| format!("listing {}: {e}", connection.place()))?
        .into_iter()
        .collect::<BTreeMap<_, _>>();
    let list = BucketList {
        pile_bucket_list: VERSION,
        account,
        place: connection.place(),
        taken: jiff::Timestamp::now().to_string(),
        objects,
    };
    let json = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())? + "\n";
    match out {
        Some(out) => std::fs::write(out, json).map_err(|e| format!("{}: {e}", out.display()))?,
        None => print!("{json}"),
    }
    eprintln!(
        "pile check: {} objects in {} in {:.2} s",
        list.objects.len(),
        list.place,
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

/// Prints how bucket list `b` differs from `a`; whether nothing pile keeps went or changed. A
/// device prunes its own older manifests (`m/`), and the connection check removes its `probe/`,
/// so those going is expected; anything else going, or any object changing, isn't.
fn compare_lists(a: &BucketList, b: &BucketList, path_a: &Path, path_b: &Path) -> bool {
    println!(
        "A: {} — {} ({} objects in {})\nB: {} — {} ({} objects in {})\n",
        path_a.display(),
        a.taken,
        a.objects.len(),
        a.place,
        path_b.display(),
        b.taken,
        b.objects.len(),
        b.place
    );
    let prunable = |name: &str| name.starts_with("m/") || name.starts_with("probe/");
    let (mut bad, mut pruned, mut new) = (Vec::new(), 0, BTreeMap::<String, Vec<&str>>::new());
    for (name, tag) in &a.objects {
        match b.objects.get(name) {
            None if prunable(name) => pruned += 1,
            None => bad.push(format!("{name}: in A, gone from B")),
            Some(t) if t != tag && t.is_some() && tag.is_some() => {
                bad.push(format!("{name}: rewritten (A says {}, B says {})", tag.as_deref().unwrap_or("?"), t.as_deref().unwrap_or("?")))
            }
            Some(_) => {}
        }
    }
    for name in b.objects.keys().filter(|n| !a.objects.contains_key(*n)) {
        let prefix = match name.split('/').collect::<Vec<_>>().as_slice() {
            ["s", kind, ..] => format!("s/{kind}/"),
            [first, ..] => format!("{first}/"),
            [] => String::new(),
        };
        new.entry(prefix).or_default().push(name);
    }
    for line in &bad {
        println!("  {line}");
    }
    if pruned > 0 {
        println!("  {pruned} older manifests or probes in A are gone from B (devices prune their own)");
    }
    for (prefix, names) in &new {
        println!("  {} new under {prefix}", names.len());
        if prefix.starts_with("s/") || prefix == "m/" {
            for name in names {
                println!("    {name}");
            }
        }
    }
    println!();
    match bad.len() {
        0 => println!("Every object A lists that pile keeps is in B, unchanged."),
        n => println!("{n} objects pile keeps went or changed."),
    }
    bad.is_empty()
}

fn compare_files(a: &Path, b: &Path) -> Result<bool, String> {
    let value = |path: &Path| -> Result<serde_json::Value, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: not JSON: {e}", path.display()))
    };
    let (va, vb) = (value(a)?, value(b)?);
    let is_list = |v: &serde_json::Value| v.get("pile_bucket_list").is_some();
    if is_list(&va) || is_list(&vb) {
        let read = |v: serde_json::Value, path: &Path| -> Result<BucketList, String> {
            serde_json::from_value(v).map_err(|e| format!("{}: not a bucket list: {e}", path.display()))
        };
        return Ok(compare_lists(&read(va, a)?, &read(vb, b)?, a, b));
    }
    let read = |v: serde_json::Value, path: &Path| -> Result<Fingerprint, String> {
        serde_json::from_value(v).map_err(|e| format!("{}: not a pile check: {e}", path.display()))
    };
    let (fa, fb) = (read(va, a)?, read(vb, b)?);
    let differences = compare(&fa, &fb);
    println!(
        "A: {} — {} ({} pages, {} histories)\nB: {} — {} ({} pages, {} histories)",
        a.display(),
        fa.taken,
        fa.pages.len(),
        fa.histories.len(),
        b.display(),
        fb.taken,
        fb.pages.len(),
        fb.histories.len()
    );
    if !differences.data.is_empty() {
        println!("\nPages and histories:");
        for line in &differences.data {
            println!("  {line}");
        }
    }
    if !differences.other.is_empty() {
        println!("\nSync and pile's bookkeeping (these change as pile runs):");
        for line in &differences.other {
            println!("  {line}");
        }
    }
    println!();
    match differences.data.len() {
        0 => println!("No differences in pages or histories."),
        1 => println!("1 difference in pages or histories."),
        n => println!("{n} differences in pages or histories."),
    }
    Ok(differences.data.is_empty())
}

/// Says how `b` differs from `a`, in words.
pub fn compare(a: &Fingerprint, b: &Fingerprint) -> Differences {
    let mut d = Differences::default();
    let size = |n: u64| match n {
        n if n < 10_000 => format!("{n} bytes"),
        n => format!("{:.1} KB", n as f64 / 1000.0),
    };

    // Pages.
    for (path, pa) in &a.pages {
        match b.pages.get(path) {
            None => d.data.push(format!("{path}: in A, missing from B")),
            Some(pb) => {
                if pa.sha256 != pb.sha256 {
                    d.data.push(format!(
                        "{path}: different contents ({} in A, {} in B)",
                        size(pa.size),
                        size(pb.size)
                    ));
                }
                if pa.history != pb.history {
                    d.data.push(format!(
                        "{path}: compared with its history it's {} in B (was {} in A)",
                        agreement_words(pb.history),
                        agreement_words(pa.history)
                    ));
                }
                if pa.id != pb.id {
                    d.data.push(format!(
                        "{path}: its history is kept as {} in B ({} in A)",
                        pb.id.as_deref().unwrap_or("nothing"),
                        pa.id.as_deref().unwrap_or("nothing")
                    ));
                }
            }
        }
    }
    for (path, pb) in &b.pages {
        if !a.pages.contains_key(path) {
            d.data.push(format!("{path}: new in B ({})", size(pb.size)));
        }
    }
    for (path, pb) in &b.pages {
        if pb.history != Agreement::Same
            && pb.history != Agreement::None
            && !a.pages.contains_key(path)
        {
            d.data.push(format!(
                "{path}: compared with its history it's {} in B",
                agreement_words(pb.history)
            ));
        }
    }

    // What each history replays to.
    let page_of = |id: &str| {
        b.pages
            .iter()
            .chain(&a.pages)
            .find(|(_, p)| p.id.as_deref() == Some(id))
            .map_or_else(|| format!("history {id}"), |(path, _)| format!("{path}'s history"))
    };
    for (doc, wa) in &a.histories {
        let wb = b.histories.get(doc);
        for (writer, ha) in wa {
            match wb.and_then(|wb| wb.get(writer)) {
                None => d.data.push(format!(
                    "{} as written by {writer}: in A, missing from B",
                    page_of(doc)
                )),
                Some(hb) if ha.replays_to != hb.replays_to => d.data.push(format!(
                    "{} as written by {writer}: replays to different text (state {} in A, {} in B)",
                    page_of(doc),
                    ha.seq.map_or("none".into(), |s| s.to_string()),
                    hb.seq.map_or("none".into(), |s| s.to_string())
                )),
                Some(_) => {}
            }
        }
    }
    // B taken on another device (another writer): B's own history of each page, which a device
    // starts as it joins, isn't a difference in what A holds.
    let own_in_b = |writer: &str| a.writer != b.writer && b.writer.as_deref() == Some(writer);
    let (mut own_histories, mut own_segments) = (0, 0);
    for (doc, wb) in &b.histories {
        for writer in wb.keys() {
            if !a.histories.get(doc).is_some_and(|wa| wa.contains_key(writer)) {
                if own_in_b(writer) {
                    own_histories += 1;
                } else {
                    d.data.push(format!("{} as written by {writer}: new in B", page_of(doc)));
                }
            }
        }
    }

    // Segments: history only ever grows.
    for (rel, sa) in &a.segments {
        match b.segments.get(rel) {
            None => d.data.push(format!(".pile/{rel}: in A, missing from B")),
            Some(sb) if sa.sha256 == sb.sha256 => {}
            Some(sb) if sb.size > sa.size && sb.records >= sa.records => d.data.push(format!(
                ".pile/{rel}: grew from {} to {} records ({} more)",
                sa.records,
                sb.records,
                size(sb.size - sa.size)
            )),
            Some(sb) => d.data.push(format!(
                ".pile/{rel}: changed — {} records, {} in A; {} records, {} in B",
                sa.records,
                size(sa.size),
                sb.records,
                size(sb.size)
            )),
        }
    }
    for (rel, sb) in &b.segments {
        if !a.segments.contains_key(rel) {
            if rel.split('/').nth(2).is_some_and(own_in_b) {
                own_segments += 1;
            } else {
                d.data
                    .push(format!(".pile/{rel}: new in B ({} records)", sb.records));
            }
        }
    }
    if own_histories + own_segments > 0 {
        d.other.push(format!(
            "B's own history ({} pages, {own_segments} segments): B is another device, which keeps its own",
            own_histories
        ));
    }

    // Snapshot objects.
    let (oa, ob) = (&a.objects, &b.objects);
    let missing = oa.names.iter().filter(|n| ob.names.binary_search(n).is_err()).count();
    if missing > 0 {
        d.data.push(format!("{missing} snapshot objects in A are missing from B"));
    }
    let added = ob.names.iter().filter(|n| oa.names.binary_search(n).is_err()).count();
    if added > 0 {
        d.other.push(format!(
            "{added} snapshot objects new in B ({} in all, {}): snapshots of history written since",
            ob.count,
            size(ob.bytes)
        ));
    }
    for name in &ob.damaged {
        if !oa.damaged.contains(name) {
            d.data.push(format!("snapshot object {name}: damaged in B"));
        }
    }
    for problem in &b.problems {
        if !a.problems.contains(problem) {
            d.data.push(format!("a problem in B only: {problem}"));
        }
    }
    for note in &b.notes {
        if !a.notes.contains(note) {
            d.other.push(format!("a note in B only: {note}"));
        }
    }

    // Who's checking, sync, bookkeeping.
    if a.writer != b.writer {
        d.other.push(format!(
            "pages were checked against writer {} in A and {} in B",
            a.writer.as_deref().unwrap_or("(none)"),
            b.writer.as_deref().unwrap_or("(none)")
        ));
    }
    if a.folder != b.folder {
        d.other
            .push(format!("the pile is at {} in A and {} in B", a.folder, b.folder));
    }
    let states = |f: &Fingerprint| -> BTreeMap<String, StateSummary> {
        f.sync.states.iter().map(|s| (s.file.clone(), s.clone())).collect()
    };
    let (sa, sb) = (states(a), states(b));
    for (file, s) in &sa {
        match sb.get(file) {
            None => d.other.push(format!("sync state {file}: in A, missing from B")),
            Some(t) => {
                if s.pushed != t.pushed {
                    d.other.push(format!(
                        "sync state {file}: last pushed manifest {} in A, {} in B",
                        number(s.pushed),
                        number(t.pushed)
                    ));
                }
                for (writer, pulled) in &t.pulled {
                    let before = s.pulled.get(writer).map(|p| p.seq);
                    if before != Some(pulled.seq) {
                        d.other.push(format!(
                            "sync state {file}: last pulled from {} ({writer}) manifest {} in A, {} in B",
                            pulled.name,
                            number(before),
                            pulled.seq
                        ));
                    }
                }
            }
        }
    }
    for (file, t) in &sb {
        if !sa.contains_key(file) {
            d.other.push(format!(
                "sync state {file}: new in B (pushed {}, pulled from {} devices)",
                number(t.pushed),
                t.pulled.len()
            ));
        }
    }
    for (file, missing) in &b.sync.not_pushed {
        let before = a.sync.not_pushed.get(file);
        let newly: Vec<&String> = missing.iter().filter(|p| !before.is_some_and(|b| b.contains(p))).collect();
        if !newly.is_empty() {
            let shown: Vec<&str> = newly.iter().take(5).map(|p| p.as_str()).collect();
            d.other.push(format!(
                "{} pages with history aren't in what {file} last pushed, so other devices don't get them from \
                 it yet: {}{}",
                newly.len(),
                shown.join(", "),
                if newly.len() > shown.len() { ", …" } else { "" }
            ));
        }
    }
    let connections = |f: &Fingerprint| -> BTreeSet<String> {
        f.sync
            .connections
            .iter()
            .flatten()
            .map(|c| format!("{} at {} (key {})", c.kind, c.place, c.key_tag.as_deref().unwrap_or("?")))
            .collect()
    };
    let (ca, cb) = (connections(a), connections(b));
    for c in ca.difference(&cb) {
        d.other.push(format!("connection {c}: in A, not in B"));
    }
    for c in cb.difference(&ca) {
        d.other.push(format!("connection {c}: new in B"));
    }
    for (rel, fa) in &a.bookkeeping {
        match b.bookkeeping.get(rel) {
            None => d.other.push(format!(".pile/{rel}: in A, missing from B")),
            Some(fb) if fa.sha256 != fb.sha256 => {
                d.other.push(format!(".pile/{rel}: changed"));
            }
            Some(_) => {}
        }
    }
    for rel in b.bookkeeping.keys() {
        if !a.bookkeeping.contains_key(rel) {
            d.other.push(format!(".pile/{rel}: new in B"));
        }
    }
    d
}

fn number(n: Option<u64>) -> String {
    n.map_or_else(|| "none".into(), |n| n.to_string())
}

fn agreement_words(agreement: Agreement) -> &'static str {
    match agreement {
        Agreement::Same => "the same",
        Agreement::Earlier => "an earlier state of it",
        Agreement::Differs => "different (changed outside pile)",
        Agreement::None => "without history",
        Agreement::Unreadable => "unreadable",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Zoned;
    use pile_core::log::{By, DocLog, Src};
    use pile_core::save;
    use std::os::unix::fs::MetadataExt;

    const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
    const OTHER: &str = "01JA0000000000000000000001";

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    /// Writes `text` to `rel` in the pile with a history of `who` typing it, saved.
    fn page(root: &Path, who: &str, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let private = root.join(".pile");
        let id = id_in_pile(&Page::parse(text), &path, &private);
        let now = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut log, _) = DocLog::open(&private, who, &id, &path, &now).unwrap();
        let mut typed = String::new();
        for word in text.split_inclusive(' ') {
            typed.push_str(word);
            log.record(&typed, Src::Key, &now, &now).unwrap();
        }
        log.sync().unwrap();
        std::fs::write(&path, text).unwrap();
        log.saved(&path, save::stat(&path).unwrap(), By::Pile, &now).unwrap();
        log.sync().unwrap();
    }

    fn pile() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        page(root, W, "days/2026-10-08.md", "---\nid: 01J9ZK3Q6V8M2T4N7R1B5C0D9F\ncreated: 2026-10-08\n---\n\nwalked to the river and back");
        page(root, W, "notes/plan.md", "a plan with several words in it");
        page(root, OTHER, "notes/phone.md", "written on the phone");
        std::fs::write(root.join("notes/never-opened.md"), "pile never saw this").unwrap();
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/a.png"), [0x89, b'P', b'N', b'G', 0xff, 0x00]).unwrap();
        std::fs::create_dir_all(root.join(".pile/sync")).unwrap();
        std::fs::write(root.join(".pile/settings.json"), "{}").unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        dir
    }

    /// Everything about every entry under `root` that a write could change: kind, size,
    /// contents, permissions, inode, and the modification and change times of files and folders.
    fn tree_hash(root: &Path) -> String {
        fn visit(dir: &Path, root: &Path, hasher: &mut Sha256) {
            let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().map(Result::unwrap).collect();
            entries.sort_by_key(|e| e.file_name());
            let meta = std::fs::symlink_metadata(dir).unwrap();
            hasher.update(format!("{:?} {:?} {} {}\n", dir.strip_prefix(root), meta.modified().unwrap(), meta.ctime_nsec(), meta.mode()));
            for entry in entries {
                let path = entry.path();
                let meta = std::fs::symlink_metadata(&path).unwrap();
                hasher.update(format!(
                    "{:?} {} {} {} {:?} {} {}\n",
                    path.strip_prefix(root),
                    meta.len(),
                    meta.mode(),
                    meta.ino(),
                    meta.modified().unwrap(),
                    meta.ctime(),
                    meta.ctime_nsec()
                ));
                if meta.is_dir() {
                    visit(&path, root, hasher);
                } else {
                    hasher.update(std::fs::read(&path).unwrap());
                }
            }
        }
        let mut hasher = Sha256::new();
        visit(root, root, &mut hasher);
        hex(&hasher.finalize())
    }

    #[test]
    fn checking_writes_nothing_in_the_pile() {
        let dir = pile();
        let root = dir.path().canonicalize().unwrap();
        let before = tree_hash(&root);
        let out = tempfile::tempdir().unwrap();
        let file = out.path().join("check.json");
        let print = fingerprint(&root, Some(W));
        assert_eq!(
            run(&[
                root.display().to_string(),
                "--out".into(),
                file.display().to_string(),
                "--writer".into(),
                W.into(),
                "--no-keychain".into(),
            ]),
            0
        );
        assert_eq!(tree_hash(&root), before, "the pile's tree is byte for byte as it was");
        let written: Fingerprint = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(written.pages, print.pages);
        assert_eq!(written.histories, print.histories);
        // Asked to write inside the pile, it refuses, and still writes nothing.
        let inside = root.join("check.json");
        assert_eq!(run(&[root.display().to_string(), "--out".into(), inside.display().to_string(), "--no-keychain".into()]), 1);
        assert!(!inside.exists());
        assert_eq!(tree_hash(&root), before);
    }

    #[test]
    fn it_fingerprints_pages_histories_and_whether_they_agree() {
        let dir = pile();
        let root = dir.path().canonicalize().unwrap();
        let print = fingerprint(&root, Some(W));
        let names: Vec<&str> = print.pages.keys().map(String::as_str).collect();
        assert_eq!(
            names,
            ["assets/a.png", "days/2026-10-08.md", "notes/never-opened.md", "notes/phone.md", "notes/plan.md"],
            ".pile and .git aren't pages"
        );
        let day = &print.pages["days/2026-10-08.md"];
        assert_eq!(day.id.as_deref(), Some("01J9ZK3Q6V8M2T4N7R1B5C0D9F"));
        assert_eq!(day.history, Agreement::Same);
        assert_eq!(day.sha256, sha256(&std::fs::read(root.join("days/2026-10-08.md")).unwrap()));
        assert_eq!(print.pages["notes/plan.md"].history, Agreement::Same);
        assert_eq!(print.pages["notes/phone.md"].history, Agreement::Same, "another writer's history, none of this one's");
        assert_eq!(print.pages["notes/never-opened.md"].history, Agreement::None);
        assert_eq!(print.pages["notes/never-opened.md"].id, None);
        assert_eq!(print.pages["assets/a.png"].history, Agreement::None);

        let plan = print.pages["notes/plan.md"].id.clone().unwrap();
        let history = &print.histories[&plan][W];
        assert_eq!(history.segments, 1);
        assert_eq!(history.records, 1 + 7 + 1, "the opening snap, a record a word, the save");
        assert_eq!(history.replays_to.as_deref(), Some(sha256(b"a plan with several words in it").as_str()));
        assert_eq!(print.segments.len(), 3);
        assert!(print.segments.keys().all(|k| k.starts_with("log/")));
        assert_eq!(print.objects.count, 1, "each history opens with a snap of the empty page: one object");
        assert!(print.objects.damaged.is_empty());
        assert!(print.bookkeeping.contains_key("settings.json"));
        assert!(print.problems.is_empty(), "{:?}", print.problems);

        // A page changed outside pile, and one put back to an earlier state.
        std::fs::write(root.join("notes/plan.md"), "a plan, rewritten in another app").unwrap();
        std::fs::write(root.join("notes/phone.md"), "written on the ").unwrap();
        let print = fingerprint(&root, Some(W));
        assert_eq!(print.pages["notes/plan.md"].history, Agreement::Differs);
        assert_eq!(print.pages["notes/phone.md"].history, Agreement::Earlier);
    }

    #[test]
    fn comparing_says_what_differs_in_words() {
        let dir = pile();
        let root = dir.path().canonicalize().unwrap();
        let a = fingerprint(&root, Some(W));
        let same = compare(&a, &fingerprint(&root, Some(W)));
        assert!(same.data.is_empty(), "{:?}", same.data);

        // A copy of the whole pile elsewhere fingerprints the same.
        let copy = tempfile::tempdir().unwrap();
        let status = std::process::Command::new("/bin/cp")
            .arg("-Rp")
            .arg(format!("{}/.", root.display()))
            .arg(copy.path())
            .status()
            .unwrap();
        assert!(status.success());
        let copied = compare(&a, &fingerprint(&copy.path().canonicalize().unwrap(), Some(W)));
        assert!(copied.data.is_empty(), "{:?}", copied.data);
        assert!(copied.other.iter().any(|l| l.starts_with("the pile is at")));

        // Then: a page edited, one removed, a segment grown, a segment cut, an object damaged.
        std::fs::write(root.join("notes/never-opened.md"), "changed").unwrap();
        std::fs::remove_file(root.join("assets/a.png")).unwrap();
        let plan_id = a.pages["notes/plan.md"].id.clone().unwrap();
        let grown = a.segments.keys().find(|k| k.contains(&plan_id)).unwrap().clone();
        page(&root, W, "notes/plan.md", "a plan with several words in it and more");
        let phone_id = a.pages["notes/phone.md"].id.clone().unwrap();
        let cut = a.segments.keys().find(|k| k.contains(&phone_id)).unwrap().clone();
        let cut_path = root.join(".pile").join(&cut);
        let bytes = std::fs::read(&cut_path).unwrap();
        std::fs::write(&cut_path, &bytes[..bytes.len() / 2]).unwrap();
        let object = std::fs::read_dir(root.join(".pile/objects")).unwrap().next().unwrap().unwrap().path();
        let object = std::fs::read_dir(object).unwrap().next().unwrap().unwrap().path();
        std::fs::write(&object, "not what it was").unwrap();

        let b = fingerprint(&root, Some(W));
        let d = compare(&a, &b);
        let has = |needle: &str| {
            assert!(d.data.iter().any(|l| l.contains(needle)), "{needle:?} not in {:#?}", d.data)
        };
        has("notes/never-opened.md: different contents");
        has("assets/a.png: in A, missing from B");
        has(&format!(".pile/{grown}: grew from 9 to "));
        has("notes/plan.md's history as written by 01J9ZK3Q6V8M2T4N7R1B5C0D9E: replays to different text");
        has(&format!(".pile/{cut}: changed"));
        has("snapshot object b3:");
        has(": damaged in B");
        assert!(d.other.is_empty(), "{:?}", d.other);
    }

    #[test]
    fn another_devices_own_history_isnt_a_difference_but_a_page_it_lacks_is() {
        let dir = pile();
        let root = dir.path().canonicalize().unwrap();
        let mac = fingerprint(&root, Some(W));
        // The same pile on a device that joined: every page, plus its own history of one.
        let joined = "01JA0000000000000000000002";
        page(&root, joined, "notes/plan.md", "a plan with several words in it");
        let phone = fingerprint(&root, Some(joined));
        let d = compare(&mac, &phone);
        assert!(d.data.is_empty(), "{:?}", d.data);
        assert!(d.other.iter().any(|l| l.starts_with("B's own history (1 pages, 1 segments)")), "{:?}", d.other);
        // Taken on the Mac again, that history is new writing on this pile: a difference.
        assert!(!compare(&mac, &fingerprint(&root, Some(W))).data.is_empty());
        // A page the device lacks is.
        std::fs::remove_file(root.join("notes/phone.md")).unwrap();
        let d = compare(&mac, &fingerprint(&root, Some(joined)));
        assert!(d.data.iter().any(|l| l == "notes/phone.md: in A, missing from B"), "{:?}", d.data);
    }

    #[test]
    fn bucket_lists_tell_pruned_manifests_from_lost_objects() {
        let list = |objects: &[(&str, &str)]| BucketList {
            pile_bucket_list: VERSION,
            account: "test".into(),
            place: "/bucket".into(),
            taken: "2026-10-30T00:00:00Z".into(),
            objects: objects.iter().map(|(n, t)| (n.to_string(), Some(t.to_string()))).collect(),
        };
        let a = list(&[("c/1", "e1"), ("o/1", "e2"), ("m/w/000000000001", "e3"), ("j/1", "e4")]);
        let (pa, pb) = (Path::new("a.json"), Path::new("b.json"));
        // A sync later: an older manifest pruned, a new one, the server's notes.
        let b = list(&[("c/1", "e1"), ("o/1", "e2"), ("m/w/000000000002", "e5"), ("j/1", "e4"), ("s/b/d.json", "e6")]);
        assert!(compare_lists(&a, &b, pa, pb));
        // A chunk gone, an object rewritten.
        let c = list(&[("o/1", "changed"), ("m/w/000000000001", "e3"), ("j/1", "e4")]);
        assert!(!compare_lists(&a, &c, pa, pb));
    }

    /// `cargo test -p pile --lib check::tests::two_thousand_pages -- --ignored --nocapture`; with
    /// `PILE_CHECK_PILE=<new folder>` the pile is made there and kept, for timing a release
    /// `pile check` on it.
    #[test]
    #[ignore = "a measurement"]
    fn two_thousand_pages() {
        let dir = tempfile::tempdir().unwrap();
        let root = match std::env::var_os("PILE_CHECK_PILE") {
            Some(kept) => {
                std::fs::create_dir(&kept).unwrap();
                PathBuf::from(kept).canonicalize().unwrap()
            }
            None => dir.path().canonicalize().unwrap(),
        };
        let private = root.join(".pile");
        let template = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/PLAN-sync.md")).unwrap();
        let made = Instant::now();
        for n in 0..2000 {
            let rel = format!("days/{n:04}.md");
            let end = (n * 37) % 6000 + 500;
            let end = (0..=end).rev().find(|&i| template.is_char_boundary(i)).unwrap();
            let text = format!("page {n}\n{}", &template[..end]);
            let path = root.join(&rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let id = id_in_pile(&Page::parse(&text), &path, &private);
            let now = at("2026-10-08T09:00[Asia/Kolkata]");
            let (mut log, _) = DocLog::open(&private, W, &id, &path, &now).unwrap();
            for cut in [text.len() / 3, text.len() / 2, text.len()] {
                let cut = (0..=cut).rev().find(|&i| text.is_char_boundary(i)).unwrap();
                log.record(&text[..cut], Src::Key, &now, &now).unwrap();
            }
            std::fs::write(&path, &text).unwrap();
            log.saved(&path, save::stat(&path).unwrap(), By::Pile, &now).unwrap();
        }
        eprintln!("made 2,000 pages in {:.1} s", made.elapsed().as_secs_f64());
        for _ in 0..3 {
            let started = Instant::now();
            let print = fingerprint(&root, Some(W));
            assert_eq!(print.pages.len(), 2000);
            assert!(print.pages.values().all(|p| p.history == Agreement::Same));
            eprintln!("checked 2,000 pages in {:.3} s", started.elapsed().as_secs_f64());
        }
    }
}
