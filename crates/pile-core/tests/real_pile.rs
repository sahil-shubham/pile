//! Your real pile through the merge and log v2, on a copy (the pile itself is only read):
//!
//! `PILE_REAL_PILE=~/Pile cargo test -p pile-core --release --test real_pile -- --ignored --nocapture`
//!
//! 1. Every document's history (as recorded before log v2) replays through the merge engine to
//!    every hash it records.
//! 2. Each history is forked at a point and continued by a second writer while the real edits go
//!    on; every arrival order gives the same text, and small documents match the slow reference.
//! 3. Opening every page moves its history under the device's writer (log v2): the old records
//!    read exactly as before, and the merge from the new base gives the page's text.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use pile_core::doc::doc_id;
use pile_core::edits::merge_edits;
use pile_core::log::{self, Record, state_hash};
use pile_core::{Doc, Page, PileDir};
use pile_merge::reference::Reference;
use pile_merge::{Edit, EditId, Op, Writer};

const DEVICE: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" {
            continue;
        }
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy(&entry.path(), &to.join(&name));
        } else if kind.is_file() {
            fs::copy(entry.path(), to.join(&name)).unwrap();
        }
    }
}

/// A history from before log v2 as merge edits, replaying it as it goes: each replacement a
/// delete (with the text it removed) and an insert. A snap that isn't the replayed text (a
/// stretch set aside as damaged) starts again from its text. Returns the stretches.
fn stretches(private: &Path, records: &[Record]) -> Vec<Vec<Edit>> {
    let objects = private.join("objects");
    let mut out: Vec<Vec<Edit>> = Vec::new();
    let mut text = String::new();
    let mut doc = pile_merge::Doc::new();
    let writer = Writer::new("real");
    let mut seq = 0;
    for record in records {
        match record {
            Record::Snap { obj, len, .. } => {
                let path = objects.join(&obj[3..5]).join(&obj[5..]);
                let snap = fs::read_to_string(path).unwrap();
                assert_eq!(snap.len(), *len);
                if out.is_empty() || snap != text {
                    // A new stretch: what the snap holds, found.
                    text = snap.clone();
                    doc = pile_merge::Doc::new();
                    seq = 0;
                    let mut stretch = Vec::new();
                    if !snap.is_empty() {
                        let found = Edit {
                            id: EditId::new(&Writer::new(&format!("found{}", out.len())), 0),
                            parents: Vec::new(),
                            time: 0,
                            op: Op::Insert { at: 0, text: snap },
                        };
                        doc.merge(std::slice::from_ref(&found)).unwrap();
                        stretch.push(found);
                    }
                    out.push(stretch);
                }
            }
            Record::Edit { ops, h, t0, .. } => {
                let time = t0
                    .parse::<jiff::Timestamp>()
                    .map_or(0, |t| t.as_millisecond().max(0) as u64);
                for op in ops {
                    let removed = text[op.from..op.to].to_owned();
                    if let Some(recorded) = &op.removed {
                        assert_eq!(*recorded, removed, "a delete carries what was there");
                    }
                    let mut parts = Vec::new();
                    if !removed.is_empty() {
                        parts.push(Op::Delete {
                            at: op.from,
                            text: removed,
                        });
                    }
                    if !op.text.is_empty() {
                        parts.push(Op::Insert {
                            at: op.from,
                            text: op.text.clone(),
                        });
                    }
                    for part in parts {
                        let edit = doc.edit(&writer, time, part).expect("the engine takes it");
                        seq += 1;
                        out.last_mut().unwrap().push(edit);
                    }
                    text.replace_range(op.from..op.to, &op.text);
                }
                assert_eq!(doc.text(), text);
                assert_eq!(
                    state_hash(doc.text()),
                    *h,
                    "the engine reproduces every hash"
                );
            }
            _ => {}
        }
    }
    let _ = seq;
    out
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

fn boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The real edits forked at a point: the real ones go on, another writer edits its own copy
/// from there. Every arrival order gives one text; small documents match the reference.
fn fork(edits: &[Edit], rng: &mut Rng) -> (usize, bool) {
    if edits.len() < 4 {
        return (0, false);
    }
    let k = 1 + rng.below(edits.len() - 2);
    let (shared, theirs) = edits.split_at(k);
    let mut mine = pile_merge::Doc::new();
    mine.merge(shared).unwrap();
    let other = Writer::new("fork");
    let start = shared.last().unwrap().time;
    for n in 0..30u64 {
        let text = mine.text().to_owned();
        let op = if rng.below(3) == 0 && !text.is_empty() {
            let at = boundary(&text, rng.below(text.len()));
            let end = boundary(&text, at + 1 + rng.below(12)).max(at);
            let end = if end == at {
                text.len()
                    .min(at + text[at..].chars().next().map_or(0, char::len_utf8))
            } else {
                end
            };
            if end == at {
                continue;
            }
            Op::Delete {
                at,
                text: text[at..end].to_owned(),
            }
        } else {
            let at = boundary(&text, rng.below(text.len() + 1));
            Op::Insert {
                at,
                text: ["[fork]", " é", "\n- ", "日"][rng.below(4)].to_owned(),
            }
        };
        mine.edit(&other, start + n * 997, op).unwrap();
    }
    let forked: Vec<Edit> = mine.edits().skip(shared.len()).cloned().collect();

    let mut a = pile_merge::Doc::new();
    a.merge(shared).unwrap();
    a.merge(theirs).unwrap();
    a.merge(&forked).unwrap();
    let mut b = pile_merge::Doc::new();
    b.merge(shared).unwrap();
    b.merge(&forked).unwrap();
    b.merge(theirs).unwrap();
    assert_eq!(a.text(), b.text(), "either order, one text");
    // Interleaved one at a time.
    let mut c = pile_merge::Doc::new();
    c.merge(shared).unwrap();
    let (mut i, mut j) = (0, 0);
    while i < theirs.len() || j < forked.len() {
        if j == forked.len() || (i < theirs.len() && rng.below(2) == 0) {
            c.merge(std::slice::from_ref(&theirs[i])).unwrap();
            i += 1;
        } else {
            c.merge(std::slice::from_ref(&forked[j])).unwrap();
            j += 1;
        }
    }
    assert_eq!(c.text(), a.text(), "interleaved, the same text");
    let small = a.text().len() < 3_000 && edits.len() < 400;
    if small {
        let mut reference = Reference::new();
        for edit in shared.iter().chain(theirs).chain(&forked) {
            reference.add(edit.clone()).unwrap();
        }
        assert_eq!(reference.text(), a.text(), "the reference agrees");
    }
    (1, small)
}

fn pages(root: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            pages(&path, out);
        } else if name.ends_with(".md") {
            out.push(path);
        }
    }
}

#[test]
#[ignore = "reads your pile: PILE_REAL_PILE=~/Pile, --ignored"]
fn your_pile_replays_forks_and_moves_to_log_v2() {
    let Some(source) = std::env::var_os("PILE_REAL_PILE") else {
        eprintln!("PILE_REAL_PILE isn't set");
        return;
    };
    let source = fs::canonicalize(source).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("pile");
    copy(&source, &root);
    let pile = PileDir::new(&root, DEVICE);
    let private = pile.private();

    // 1 and 2: every history through the engine, then forked.
    let mut before = BTreeMap::new();
    let (mut docs, mut edits, mut forks, mut checked, mut restarts) = (0, 0, 0, 0, 0);
    let mut rng = Rng(0x5eed);
    for entry in fs::read_dir(private.join("log")).unwrap() {
        let id = entry.unwrap().file_name().to_string_lossy().into_owned();
        let records = log::history(&private, DEVICE, &id).unwrap();
        if records.is_empty() {
            continue;
        }
        let parts = stretches(&private, &records);
        docs += 1;
        restarts += parts.len() - 1;
        for part in &parts {
            edits += part.len();
            let (f, small) = fork(part, &mut rng);
            forks += f;
            checked += usize::from(small);
        }
        before.insert(id, records);
    }
    eprintln!(
        "{docs} histories, {edits} edits replayed to their hashes ({restarts} restarts after a damaged stretch); {forks} forks converged, {checked} matched the reference"
    );
    assert!(docs > 0);

    // 3: opening every page moves its history to log v2.
    let mut files = Vec::new();
    pages(&root, &mut files);
    let now: jiff::Zoned = "2026-10-18T12:00:00[Asia/Kolkata]".parse().unwrap();
    let mut merged = 0;
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        let id = doc_id(&Page::parse(&text), &path, &private);
        let had = before.contains_key(&id);
        let (doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        drop(doc);
        if !had {
            continue;
        }
        let after = log::history(&private, DEVICE, &id).unwrap();
        assert_eq!(
            after[..before[&id].len()],
            before[&id][..],
            "{id}: the old records read as before"
        );
        assert!(
            !private
                .join("log")
                .join(&id)
                .join("2026-10-08.log")
                .exists()
        );
        let edits = merge_edits(&private, &id).unwrap();
        let mut doc = pile_merge::Doc::new();
        doc.merge(&edits).unwrap();
        assert_eq!(
            doc.text(),
            fs::read_to_string(&path).unwrap(),
            "{id}: merged from its base"
        );
        merged += 1;
    }
    // Histories whose page is gone (a deleted thread) or outside the pile have nothing to open.
    let on_disk = before
        .keys()
        .filter(|id| {
            let seen = log::last_seen(&private, DEVICE, id).unwrap();
            seen.and_then(|s| s.path.strip_prefix(&source).ok().map(|rel| root.join(rel)))
                .is_some_and(|path| path.exists())
        })
        .count();
    eprintln!(
        "{merged} documents moved to log v2 and merged from their base to their file ({} histories have no page in the pile)",
        before.len() - on_disk
    );
    assert!(
        merged >= on_disk,
        "every history last seen at a page in the pile"
    );
}
