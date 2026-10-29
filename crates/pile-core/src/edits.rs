//! A document's history as the merge takes it (`pile_merge::Edit`): each writer's edits since its
//! `base` snap, each with the edits it came after (`docs/PLAN-sync.md`, "Log v2").
//!
//! - A writer's `edit` record `s` is its merge edit `s - s0 - 1`, where `s0` is the `s` of the
//!   writer's base: one op per record (an insert, or a delete carrying its text), numbered on
//!   without gaps.
//! - A base without a version (`v`) is what the writer found. Every such text is imported
//!   together: the lines they all share are one insert, and each text is that insert followed
//!   by inserts of its own lines, by a writer named for the text's hash. So devices that start
//!   from the same text start from the same edit, and texts that differ merge line by line
//!   instead of standing side by side. A base with a version starts from other writers' edits.
//! - An edit comes after the writer's previous edit (or what its base starts from), or, after a
//!   `merge` record, after the version that record names.
//!
//! What a writer recorded before its base (before log v2) stays readable history but isn't
//! merged. `Doc::take_in` (`crate::doc`) is what uses this.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use jiff::Timestamp;
use pile_merge::{Edit, EditId, Op, Writer};

use crate::device;
use crate::log::{self, LogId, Record, SnapWhy, state_hash};

/// A document's history across writers.
#[derive(Debug)]
pub struct History {
    /// Every writer's edits since its base, each after its parents.
    pub edits: Vec<Edit>,
    /// Each writer's version: where its own text is (its last edit, or the last version it took
    /// in, or what its base starts from).
    pub latest: BTreeMap<String, Vec<EditId>>,
    /// What was left out and why: a writer whose records break the rules is cut where they
    /// do, and an edit that comes after edits no writer has is left out with the rest of its
    /// writer's edits. Plain sentences, for a notice.
    pub problems: Vec<String>,
    /// Each writer's base `s`, for naming its edits in records.
    bases: BTreeMap<String, u64>,
}

impl History {
    /// An edit as records name it: `[writer, s]`, an import as `[import-…, 0]`.
    pub fn log_id(&self, id: &EditId) -> LogId {
        let writer = id.writer.0.to_string();
        match self.bases.get(&writer) {
            Some(s0) => (writer, s0 + u64::from(id.seq) + 1),
            None => (writer, 0),
        }
    }

    /// Every edit in the version `version` (it and everything it came after).
    pub fn closure(&self, version: &[EditId]) -> BTreeSet<EditId> {
        let parents: BTreeMap<&EditId, &[EditId]> = self
            .edits
            .iter()
            .map(|e| (&e.id, e.parents.as_slice()))
            .collect();
        let mut seen = BTreeSet::new();
        let mut stack: Vec<&EditId> = version.iter().collect();
        while let Some(id) = stack.pop() {
            if seen.insert(id.clone()) {
                stack.extend(parents.get(id).copied().unwrap_or_default());
            }
        }
        seen
    }
}

/// One writer's mergeable history.
struct WriterLog {
    writer: String,
    /// The base snap's `s`.
    s0: u64,
    /// What the first edit came after: the import of the text the writer found, or other
    /// writers' edits.
    start: Start,
    /// Each edit, with the version it came after when that isn't the writer's previous edit
    /// (the first edit after a `merge` record).
    edits: Vec<(Option<Vec<LogId>>, Edit)>,
    /// The version of the last `merge` record when no edit followed it.
    merged: Option<Vec<LogId>>,
}

enum Start {
    Import(String),
    Version(Vec<LogId>),
}

/// Every writer's edits to a document since its base, each after its parents, and where each
/// writer is. A writer that has recorded the document only before log v2 has nothing to merge
/// yet and is left out. A writer whose records break the rules above (a gap, an op that isn't
/// one insert or one delete, a version no writer has, records that don't reproduce the text
/// they say they make) is cut where they do, and that's noted in `History::problems`; one
/// damaged history doesn't stop the others merging. Fails only when the history can't be read.
pub fn history(private: &Path, doc_id: &str) -> io::Result<History> {
    let doc = private.join("log").join(doc_id);
    let mut writers = Vec::new();
    let mut problems = Vec::new();
    for name in writer_names(&doc)? {
        let (records, newer) = log::history_read(private, &name, doc_id)?;
        if newer {
            problems.push(format!(
                "{name}: writing from a newer version of pile is left out until pile is updated here"
            ));
        }
        if let Some(w) = writer_log(private, &name, &records, &mut problems) {
            writers.push(w);
        }
    }
    writers.sort_by(|a, b| a.writer.cmp(&b.writer));
    Ok(order(writers, problems))
}

/// Just the edits (`history`).
pub fn merge_edits(private: &Path, doc_id: &str) -> io::Result<Vec<Edit>> {
    history(private, doc_id).map(|h| h.edits)
}

/// The writers with a folder in a document's history (`log/<doc-id>/<writer>`).
pub fn writer_names(doc: &Path) -> io::Result<Vec<String>> {
    let entries = match crate::disk::read_dir(doc) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = crate::disk::EntryOps::file_name(&entry)
            .to_string_lossy()
            .into_owned();
        if crate::disk::EntryOps::kind(&entry)? == crate::disk::Kind::Dir && device::is_writer(&name)
        {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// A writer's records from its first base on, up to the first that breaks the rules (noted in
/// `problems`).
fn writer_log(
    private: &Path,
    writer: &str,
    records: &[Record],
    problems: &mut Vec<String>,
) -> Option<WriterLog> {
    let objects = private.join("objects");
    let at = records.iter().position(|r| {
        matches!(
            r,
            Record::Snap {
                why: SnapWhy::Base,
                ..
            }
        )
    })?;
    let Record::Snap {
        s: s0, obj, len, v, ..
    } = &records[at]
    else {
        unreachable!("found a snap");
    };
    let Some(base) = log::get_object(&objects, obj, *len) else {
        problems.push(format!("{writer}: the base snap's text is missing"));
        return None;
    };
    let start = match v {
        Some(version) => Start::Version(version.clone()),
        None => Start::Import(base.clone()),
    };
    // The writer's own text, checked against every hash and snap it recorded.
    let mut text = base;
    let mut last = *s0;
    let mut edits = Vec::new();
    let mut merged: Option<Vec<LogId>> = None;
    for record in &records[at + 1..] {
        let broken = match record {
            Record::Edit { s, t0, ops, h, .. } => {
                let op = match ops.as_slice() {
                    [op] => merge_op(op),
                    _ => None,
                };
                match op {
                    _ if *s != last + 1 => Some(format!("{writer}: edit {s} follows {last}")),
                    None => Some(format!("{writer}: edit {s} isn't one insert or delete")),
                    Some(_) if !log::apply(&mut text, ops) || state_hash(&text) != *h => {
                        Some(format!("{writer}: edit {s} doesn't reproduce {h}"))
                    }
                    Some(op) => {
                        last = *s;
                        let time = t0
                            .parse::<Timestamp>()
                            .map_or(0, |t| t.as_millisecond().max(0) as u64);
                        let edit = Edit {
                            id: EditId::new(&Writer::new(writer), (s - s0 - 1) as u32),
                            parents: Vec::new(),
                            time,
                            op,
                        };
                        edits.push((merged.take(), edit));
                        None
                    }
                }
            }
            Record::Merge { s, v, ops, h, .. } => {
                if *s != last {
                    Some(format!("{writer}: a merge at {s} after edit {last}"))
                } else if !log::apply(&mut text, ops) || state_hash(&text) != *h {
                    Some(format!("{writer}: the merge at {s} doesn't reproduce {h}"))
                } else {
                    merged = Some(v.clone());
                    None
                }
            }
            Record::Snap { s, obj, len, .. } => {
                if *s != last {
                    Some(format!("{writer}: a snap at {s} after edit {last}"))
                } else if !log::get_object(&objects, obj, *len).is_some_and(|t| t == text) {
                    Some(format!("{writer}: the snap at {s} isn't the text"))
                } else {
                    None
                }
            }
            Record::Save { .. }
            | Record::Open { .. }
            | Record::Close { .. }
            | Record::Move { .. } => None,
        };
        if let Some(problem) = broken {
            problems.push(problem);
            break;
        }
    }
    Some(WriterLog {
        writer: writer.to_owned(),
        s0: *s0,
        start,
        edits,
        merged,
    })
}

/// The writer an imported text's edits are by: named for the text's hash.
fn import_writer(text: &str) -> String {
    let hash = blake3::hash(text.as_bytes()).to_hex();
    format!("import-{}", &hash[..32])
}

/// The texts writers found, imported together (`texts` holds no empty text). The lines they
/// all share are one insert, by the writer named for that common text; each text is then
/// inserts of its own lines after it, by the writer named for the text. Returns the edits,
/// each after its parents, and each text's whole import (its last edit) by its writer's name:
/// what a version's `[import-…, 0]` names. One text, or the same text everywhere, is one
/// insert by the writer named for it, as it always was.
fn imports(texts: &BTreeSet<&str>) -> (Vec<Edit>, BTreeMap<String, EditId>) {
    let mut named: Vec<(String, &str)> = texts.iter().map(|t| (import_writer(t), *t)).collect();
    // In hash order, so every device works out the same common text.
    named.sort();
    let mut edits = Vec::new();
    let mut heads = BTreeMap::new();
    let Some(((_, first), rest)) = named.split_first() else {
        return (edits, heads);
    };
    let common = rest
        .iter()
        .fold((*first).to_owned(), |c, (_, text)| common_lines(&c, text));
    let root = (!common.is_empty()).then(|| {
        let id = EditId::new(&Writer::new(&import_writer(&common)), 0);
        edits.push(Edit {
            id: id.clone(),
            parents: Vec::new(),
            time: 0,
            op: Op::Insert {
                at: 0,
                text: common.clone(),
            },
        });
        id
    });
    for (name, text) in &named {
        let mut previous: Option<EditId> = root.clone();
        if *text != common {
            for (seq, op) in steps(&common, text).into_iter().enumerate() {
                let id = EditId::new(&Writer::new(name), seq as u32);
                edits.push(Edit {
                    id: id.clone(),
                    parents: previous.into_iter().collect(),
                    time: 0,
                    op,
                });
                previous = Some(id);
            }
        }
        heads.insert(name.clone(), previous.expect("a text that isn't empty"));
    }
    (edits, heads)
}

fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// The lines `a` and `b` share, in order.
fn common_lines(a: &str, b: &str) -> String {
    let (old, new) = (lines(a), lines(b));
    let mut out = String::new();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new) {
        if let similar::DiffOp::Equal { old_index, len, .. } = op {
            out.extend(old[old_index..old_index + len].iter().copied());
        }
    }
    out
}

/// The edits that turn `from` into `to`, line by line, each at its byte offset in the text so
/// far. `from` is lines `to` shares with others, so this is only inserts.
fn steps(from: &str, to: &str) -> Vec<Op> {
    let (old, new) = (lines(from), lines(to));
    let mut at = 0;
    let mut out = Vec::new();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new) {
        let (old_range, new_range) = (op.old_range(), op.new_range());
        if matches!(op, similar::DiffOp::Equal { .. }) {
            at += old[old_range].concat().len();
            continue;
        }
        if !old_range.is_empty() {
            out.push(Op::Delete {
                at,
                text: old[old_range].concat(),
            });
        }
        if !new_range.is_empty() {
            let text = new[new_range].concat();
            let len = text.len();
            out.push(Op::Insert { at, text });
            at += len;
        }
    }
    out
}

/// Two versions of `base`, made without seeing each other, merged as devices' writing merges:
/// pile's own (`ours`) and a file changed outside pile (`theirs`). What either added is kept,
/// what either removed is gone; where both changed one spot, both insertions stay, `ours` first.
/// Changes are found line by line, then narrowed to what changed within the lines, so two
/// changes to one line both land.
pub(crate) fn merge_texts(
    base: &str,
    ours: &str,
    theirs: &str,
) -> Result<String, pile_merge::Rejected> {
    let mut edits = Vec::new();
    let root = (!base.is_empty()).then(|| {
        let id = EditId::new(&Writer::new("0-base"), 0);
        edits.push(Edit {
            id: id.clone(),
            parents: Vec::new(),
            time: 0,
            op: Op::Insert {
                at: 0,
                text: base.to_owned(),
            },
        });
        id
    });
    // Same time, so the writer's name orders insertions at one spot.
    for (name, text) in [("1-ours", ours), ("2-theirs", theirs)] {
        let writer = Writer::new(name);
        let mut previous = root.clone();
        for (seq, op) in changes(base, text).into_iter().enumerate() {
            let id = EditId::new(&writer, seq as u32);
            edits.push(Edit {
                id: id.clone(),
                parents: previous.into_iter().collect(),
                time: 0,
                op,
            });
            previous = Some(id);
        }
    }
    let mut doc = pile_merge::Doc::new();
    doc.merge(&edits)?;
    Ok(doc.text().to_owned())
}

/// The edits that turn `from` into `to`, each at its byte offset in the text so far: the lines
/// that changed, each run of them narrowed to the part that differs (`log::diff`).
fn changes(from: &str, to: &str) -> Vec<Op> {
    let (old, new) = (lines(from), lines(to));
    let mut at = 0;
    let mut out = Vec::new();
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &old, &new) {
        if matches!(op, similar::DiffOp::Equal { .. }) {
            at += old[op.old_range()].iter().map(|line| line.len()).sum::<usize>();
            continue;
        }
        let (was, now) = (old[op.old_range()].concat(), new[op.new_range()].concat());
        if let Some(change) = log::diff(&was, &now) {
            if let Some(removed) = change.removed {
                out.push(Op::Delete {
                    at: at + change.from,
                    text: removed,
                });
            }
            if !change.text.is_empty() {
                out.push(Op::Insert {
                    at: at + change.from,
                    text: change.text,
                });
            }
        }
        at += now.len();
    }
    out
}

/// A log v2 op as the merge's: an insert, or a delete that carries what it removed.
fn merge_op(op: &log::Op) -> Option<Op> {
    match &op.removed {
        None if op.from == op.to && !op.text.is_empty() => Some(Op::Insert {
            at: op.from,
            text: op.text.clone(),
        }),
        Some(removed)
            if op.text.is_empty() && op.to - op.from == removed.len() && op.from < op.to =>
        {
            Some(Op::Delete {
                at: op.from,
                text: removed.clone(),
            })
        }
        _ => None,
    }
}

/// The merge's op as a log v2 op.
pub fn log_op(op: &Op) -> log::Op {
    match op {
        Op::Insert { at, text } => log::Op {
            from: *at,
            to: *at,
            text: text.clone(),
            removed: None,
        },
        Op::Delete { at, text } => log::Op {
            from: *at,
            to: at + text.len(),
            text: String::new(),
            removed: Some(text.clone()),
        },
    }
}

/// One writer's edits with their parents filled in, as far as they can be.
struct Placed {
    writer: String,
    /// What its first edit came after; `None` when that names edits no writer has.
    start: Option<Vec<EditId>>,
    edits: Vec<Edit>,
    /// The version of a `merge` record after its last edit, when every edit is kept.
    merged: Option<Vec<EditId>>,
}

/// Parents filled in, and every edit after its parents. What can't be placed is left out, with
/// a line in `problems`.
fn order(writers: Vec<WriterLog>, mut problems: Vec<String>) -> History {
    let bases: BTreeMap<String, u64> = writers.iter().map(|w| (w.writer.clone(), w.s0)).collect();
    let found: BTreeSet<&str> = writers
        .iter()
        .filter_map(|w| match &w.start {
            Start::Import(text) if !text.is_empty() => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let (imported, heads) = imports(&found);
    let id = |(writer, s): &LogId| -> Option<EditId> {
        match bases.get(writer.as_str()) {
            Some(s0) if s > s0 => Some(EditId::new(&Writer::new(writer), (s - s0 - 1) as u32)),
            None if *s == 0 => heads.get(writer.as_str()).cloned(),
            _ => None,
        }
    };
    let ids = |list: &[LogId]| -> Result<Vec<EditId>, String> {
        let mut out = Vec::with_capacity(list.len());
        for log_id in list {
            let (writer, s) = log_id;
            out.push(id(log_id).ok_or_else(|| format!("no edit {writer}#{s} to come after"))?);
        }
        out.sort();
        Ok(out)
    };
    let mut placed = Vec::with_capacity(writers.len());
    for w in &writers {
        let start = match &w.start {
            Start::Import(text) if text.is_empty() => Ok(Vec::new()),
            Start::Import(text) => Ok(vec![heads[&import_writer(text)].clone()]),
            Start::Version(version) => ids(version),
        };
        let start = start
            .map_err(|why| problems.push(format!("{}: its base: {why}", w.writer)))
            .ok();
        let mut edits = Vec::with_capacity(w.edits.len());
        let mut previous = start.clone();
        let mut cut = false;
        for (merged, edit) in &w.edits {
            let parents = match merged {
                Some(v) => ids(v).map_err(|why| {
                    problems.push(format!("{}: edit {}: {why}", w.writer, edit.id));
                }),
                None => previous.ok_or(()),
            };
            let Ok(parents) = parents else {
                cut = true;
                break;
            };
            let mut edit = edit.clone();
            edit.parents = parents;
            previous = Some(vec![edit.id.clone()]);
            edits.push(edit);
        }
        let merged = match &w.merged {
            Some(v) if !cut => ids(v)
                .map_err(|why| problems.push(format!("{}: its last merge: {why}", w.writer)))
                .ok(),
            _ => None,
        };
        placed.push(Placed {
            writer: w.writer.clone(),
            start,
            edits,
            merged,
        });
    }
    let mut out: Vec<Edit> = imported;
    let mut done: BTreeSet<EditId> = out.iter().map(|e| e.id.clone()).collect();
    // How many of each writer's edits are placed.
    let mut kept = vec![0; placed.len()];
    loop {
        let mut moved = false;
        for (p, n) in placed.iter().zip(&mut kept) {
            while let Some(edit) = p.edits.get(*n)
                && edit.parents.iter().all(|parent| done.contains(parent))
            {
                done.insert(edit.id.clone());
                out.push(edit.clone());
                *n += 1;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    let mut latest = BTreeMap::new();
    for (p, n) in placed.into_iter().zip(kept) {
        // An edit left unplaced waits on one no writer has (everything placeable was placed).
        let blocked = p.edits.get(n).map(|edit| {
            let missing = edit.parents.iter().find(|parent| !done.contains(parent));
            let missing = missing.expect("an unplaced edit waits on a missing one");
            problems.push(format!(
                "{}: edit {} comes after {missing}, which no writer has",
                p.writer, edit.id
            ));
        });
        let version = match (n, p.merged) {
            (n, Some(merged)) if n == p.edits.len() => Some(merged),
            (0, _) => p.start,
            (n, _) => Some(vec![p.edits[n - 1].id.clone()]),
        };
        match version {
            Some(version) if version.iter().all(|id| done.contains(id)) => {
                latest.insert(p.writer, version);
            }
            Some(version) if blocked.is_none() => {
                let missing = version.iter().find(|id| !done.contains(id)).expect("one");
                problems.push(format!(
                    "{}: its version names {missing}, which no writer has",
                    p.writer
                ));
            }
            _ => {}
        }
    }
    History {
        edits: out,
        latest,
        problems,
        bases,
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use jiff::Zoned;

    use super::*;
    use crate::log::{DocLog, Src, encode, put_object};
    use crate::{Doc, PileDir};

    const MAC: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
    const PHONE: &str = "01JA0000000000000000000001";

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn merged(edits: &[Edit]) -> String {
        let mut doc = pile_merge::Doc::new();
        doc.merge(edits).expect("the merge takes the history");
        doc.text().to_owned()
    }

    #[test]
    fn a_page_typed_on_one_device_merges_to_what_it_saved() {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), MAC);
        let path = dir.path().join("note.md");
        let now = at("2026-10-18T09:00:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open(path.clone(), &pile, &now).unwrap();
        // Typing, a selection typed over (a delete then an insert), a deletion, multibyte text.
        for body in [
            "morning",
            "morning pages",
            "morning notes",
            "notes",
            "notes 日本 🙂",
        ] {
            doc.update(body, Src::Key, &now, &now).unwrap();
        }
        doc.save(&now).unwrap();
        let id = crate::doc::doc_id(&crate::Page::whole(""), &path, &pile);
        let edits = merge_edits(&pile.private(), &id).unwrap();
        assert_eq!(merged(&edits), fs::read_to_string(&path).unwrap());
        assert!(
            edits.iter().all(|e| e.id.writer.0.as_ref() == MAC),
            "a new page has no import"
        );
        assert_eq!(
            edits.len(),
            6,
            "typing over \"pag\" was a delete and an insert"
        );
    }

    /// Writes a history from before log v2: replacements without what they removed, directly in
    /// the document's folder.
    fn legacy(private: &Path, doc: &str, states: &[&str]) {
        let objects = private.join("objects");
        let first = states[0];
        let mut records = vec![Record::Snap {
            s: 0,
            t: "2026-10-08T03:30:00Z".into(),
            obj: put_object(&objects, first).unwrap(),
            len: first.len(),
            why: SnapWhy::First,
            v: None,
            sv: None,
            f: None,
        }];
        for (n, pair) in states.windows(2).enumerate() {
            let op = log::diff(pair[0], pair[1]).unwrap();
            records.push(Record::Edit {
                s: n as u64 + 1,
                t: "2026-10-08T03:31:00Z".into(),
                t0: "2026-10-08T03:31:00Z".into(),
                src: Src::Key,
                ops: vec![log::Op {
                    removed: None,
                    ..op
                }],
                h: state_hash(pair[1]),
            });
        }
        let dir = private.join("log").join(doc);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("2026-10-08.log"),
            records.iter().flat_map(encode).collect::<Vec<u8>>(),
        )
        .unwrap();
    }

    #[test]
    fn history_from_before_v2_moves_under_this_device_stays_readable_and_merges_from_its_base() {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), MAC);
        let private = pile.private();
        let page = dir.path().join("days/2026-10-08.md");
        fs::create_dir_all(page.parent().unwrap()).unwrap();
        legacy(
            &private,
            "doc",
            &["found", "found it", "found it again", "it again"],
        );
        fs::write(&page, "it again").unwrap();

        let now = at("2026-10-18T09:00:00[Asia/Kolkata]");
        let (mut log, _) = DocLog::open(&private, MAC, "doc", &page, &now).unwrap();
        assert!(!private.join("log/doc/2026-10-08.log").exists(), "moved");
        assert!(
            private
                .join(format!("log/doc/{MAC}/2026-10-08.log"))
                .exists()
        );
        log.record("it again, here", Src::Key, &now, &now).unwrap();
        log.record("it once, here", Src::Key, &now, &now).unwrap();
        drop(log);

        // The old records read as before, under the writer, and `pile history --seq` still works.
        let records = log::history(&private, MAC, "doc").unwrap();
        assert!(matches!(
            records[0],
            Record::Snap {
                why: SnapWhy::First,
                ..
            }
        ));
        let (_, at2) = log::state_at(&private, MAC, "doc", log::Target::Seq(2))
            .unwrap()
            .unwrap();
        assert_eq!(at2, "found it again");

        // The merge starts where v2 did: the text then, then the edits since.
        let edits = merge_edits(&private, "doc").unwrap();
        assert_eq!(
            edits[0].op,
            Op::Insert {
                at: 0,
                text: "it again".into()
            }
        );
        assert!(edits[0].id.writer.0.starts_with("import-"));
        assert_eq!(merged(&edits), "it once, here");
        assert_eq!(edits.len(), 1 + 3);

        // Reopening doesn't make a second base.
        let (log, _) = DocLog::open(&private, MAC, "doc", &page, &now).unwrap();
        drop(log);
        let bases = log::history(&private, MAC, "doc")
            .unwrap()
            .into_iter()
            .filter(|r| {
                matches!(
                    r,
                    Record::Snap {
                        why: SnapWhy::Base,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(bases, 1);
    }

    fn imported(texts: &[&str]) -> (Vec<Edit>, BTreeMap<String, EditId>) {
        imports(&texts.iter().copied().collect())
    }

    /// What the edits up to `head` (it and everything it came after) make.
    fn text_at(edits: &[Edit], head: &EditId) -> String {
        let history = History {
            edits: edits.to_vec(),
            latest: BTreeMap::new(),
            problems: Vec::new(),
            bases: BTreeMap::new(),
        };
        let keep = history.closure(std::slice::from_ref(head));
        let upto: Vec<Edit> = edits
            .iter()
            .filter(|e| keep.contains(&e.id))
            .cloned()
            .collect();
        merged(&upto)
    }

    fn sorted_lines(text: &str) -> Vec<&str> {
        let mut lines: Vec<&str> = text.lines().collect();
        lines.sort();
        lines
    }

    #[test]
    fn the_same_text_found_on_two_devices_starts_from_one_edit() {
        let text = "the same day page on two devices\n";
        let (edits, heads) = imported(&[text]);
        let id = EditId::new(&Writer::new(&import_writer(text)), 0);
        assert_eq!(
            edits,
            [Edit {
                id: id.clone(),
                parents: Vec::new(),
                time: 0,
                op: Op::Insert {
                    at: 0,
                    text: text.into()
                },
            }],
            "one insert named for the text, as before texts were imported together"
        );
        assert_eq!(heads[&import_writer(text)], id);
        assert_ne!(import_writer(text), import_writer("another"));
    }

    #[test]
    fn two_texts_that_differ_share_their_common_lines() {
        let (a, b) = ("alpha\nbeta\n", "alpha\ngamma\n");
        let (edits, heads) = imported(&[a, b]);
        assert_eq!(edits[0].id.writer.0.as_ref(), import_writer("alpha\n"));
        assert_eq!(text_at(&edits, &heads[&import_writer(a)]), a);
        assert_eq!(text_at(&edits, &heads[&import_writer(b)]), b);
        assert_eq!(
            sorted_lines(&merged(&edits)),
            ["alpha", "beta", "gamma"],
            "no line twice, and both kept"
        );
        assert_eq!(imported(&[b, a]), (edits, heads), "the same in any order");
    }

    #[test]
    fn three_texts_that_differ_share_their_common_lines() {
        let texts = ["a\nb\nc\n", "a\nx\nc\n", "a\nb\ny\n"];
        let (edits, heads) = imported(&texts);
        for text in texts {
            assert_eq!(text_at(&edits, &heads[&import_writer(text)]), text);
        }
        // Only the lines all three share are one edit; a line two of them share is each one's.
        let all = merged(&edits);
        assert_eq!(all.lines().filter(|l| *l == "a").count(), 1, "{all:?}");
        assert!(["x", "y"].iter().all(|l| all.lines().any(|m| m == *l)));
    }

    #[test]
    fn texts_with_no_line_in_common_import_as_they_always_did() {
        let (edits, heads) = imported(&["one\n", "two\n"]);
        assert_eq!(edits.len(), 2);
        for text in ["one\n", "two\n"] {
            let id = EditId::new(&Writer::new(&import_writer(text)), 0);
            assert!(edits.iter().any(|e| e.id == id && e.parents.is_empty()));
            assert_eq!(heads[&import_writer(text)], id);
        }
    }

    /// Two writers' logs as they look once devices sync: the phone's history starts from the
    /// Mac's first edit (`v` on its base), and it takes in the Mac's second (a `merge` record)
    /// before writing again.
    #[test]
    fn two_writers_edits_follow_their_versions_and_merge() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join(".pile");
        let objects = private.join("objects");
        let edit = |s: u64, op: log::Op, h: &str| Record::Edit {
            s,
            t: "2026-10-18T03:30:00Z".into(),
            t0: format!("2026-10-18T03:{:02}:00Z", 30 + s),
            src: Src::Key,
            ops: vec![op],
            h: state_hash(h),
        };
        let ins = |at: usize, text: &str| log::Op {
            from: at,
            to: at,
            text: text.into(),
            removed: None,
        };
        let snap = |s: u64, text: &str, v: Option<Vec<LogId>>| Record::Snap {
            s,
            t: "2026-10-18T03:30:00Z".into(),
            obj: put_object(&objects, text).unwrap(),
            len: text.len(),
            why: SnapWhy::Base,
            v,
            sv: None,
            f: None,
        };
        let write = |writer: &str, records: &[Record]| {
            let dir = private.join("log/doc").join(writer);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("2026-10-18.log"),
                records.iter().flat_map(encode).collect::<Vec<u8>>(),
            )
            .unwrap();
        };
        // The Mac starts the page and writes twice.
        write(
            MAC,
            &[
                snap(0, "", None),
                edit(1, ins(0, "day: "), "day: "),
                edit(2, ins(5, "pears"), "day: pears"),
            ],
        );
        let mac = |s| (MAC.to_owned(), s);
        let phone = |s| (PHONE.to_owned(), s);
        // The phone wrote at the same spot, then took in "pears" (earlier by the clock, so it
        // goes after "apples"), then wrote after it.
        write(
            PHONE,
            &[
                snap(0, "day: ", Some(vec![mac(1)])),
                edit(1, ins(5, "apples"), "day: apples"),
                Record::Merge {
                    s: 1,
                    t: "2026-10-18T03:40:00Z".into(),
                    v: vec![mac(2), phone(1)],
                    ops: vec![ins(11, "pears")],
                    h: state_hash("day: applespears"),
                },
                edit(2, ins(16, "!"), "day: applespears!"),
            ],
        );
        let history = history(&private, "doc").unwrap();
        assert_eq!(history.edits.len(), 4);
        // The Mac wrote "pears" at 3:32, the phone "apples" at 3:31: earlier first.
        assert_eq!(merged(&history.edits), "day: applespears!");
        assert_eq!(
            history.latest[PHONE],
            [EditId::new(&Writer::new(PHONE), 1)],
            "the phone is at its last edit"
        );
        assert_eq!(history.log_id(&history.latest[PHONE][0]), phone(2));
        let mut reversed = history.edits.clone();
        reversed.reverse();
        let mut doc = pile_merge::Doc::new();
        for edit in common_causal(&reversed) {
            doc.merge(std::slice::from_ref(&edit)).unwrap();
        }
        assert_eq!(
            doc.text(),
            "day: applespears!",
            "another arrival order, the same text"
        );
    }

    /// The edits again, each after its parents, starting from the end of the list.
    fn common_causal(edits: &[Edit]) -> Vec<Edit> {
        let mut out: Vec<Edit> = Vec::new();
        let mut left: Vec<Edit> = edits.to_vec();
        while !left.is_empty() {
            let i = left
                .iter()
                .position(|e| {
                    e.parents.iter().all(|p| out.iter().any(|o| o.id == *p))
                        && (e.id.seq == 0
                            || out
                                .iter()
                                .any(|o| o.id == EditId::new(&e.id.writer, e.id.seq - 1)))
                })
                .unwrap();
            out.push(left.remove(i));
        }
        out
    }

    #[test]
    fn a_gap_in_a_writers_history_cuts_it_there() {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), MAC);
        let page = dir.path().join("a.md");
        let now = at("2026-10-18T09:00:00[Asia/Kolkata]");
        let (mut log, _) = DocLog::open(&pile.private(), MAC, "doc", &page, &now).unwrap();
        for text in ["a", "ab", "abc"] {
            log.record(text, Src::Key, &now, &now).unwrap();
        }
        drop(log);
        let path = pile.private().join(format!("log/doc/{MAC}/2026-10-18.log"));
        let mut records = log::scan(&fs::read(&path).unwrap()).records;
        records.remove(2); // "ab" goes missing
        fs::write(&path, records.iter().flat_map(encode).collect::<Vec<u8>>()).unwrap();
        let history = history(&pile.private(), "doc").unwrap();
        assert_eq!(merged(&history.edits), "a", "what came before the gap");
        assert_eq!(history.problems, [format!("{MAC}: edit 3 follows 1")]);
    }

    const TABLET: &str = "01JA0000000000000000000002";

    fn write_log(private: &Path, writer: &str, records: &[Record]) {
        let dir = private.join("log/doc").join(writer);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("2026-10-18.log"),
            records.iter().flat_map(encode).collect::<Vec<u8>>(),
        )
        .unwrap();
    }

    fn insert(s: u64, at: usize, text: &str, makes: &str) -> Record {
        Record::Edit {
            s,
            t: "2026-10-18T03:30:00Z".into(),
            t0: format!("2026-10-18T03:{:02}:00Z", 30 + s),
            src: Src::Key,
            ops: vec![log::Op {
                from: at,
                to: at,
                text: text.into(),
                removed: None,
            }],
            h: state_hash(makes),
        }
    }

    fn base(private: &Path, text: &str, v: Option<Vec<LogId>>) -> Record {
        Record::Snap {
            s: 0,
            t: "2026-10-18T03:30:00Z".into(),
            obj: put_object(&private.join("objects"), text).unwrap(),
            len: text.len(),
            why: SnapWhy::Base,
            v,
            sv: None,
            f: None,
        }
    }

    #[test]
    fn a_writer_whose_records_break_the_rules_is_cut_and_the_others_still_merge() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join(".pile");
        let mac1 = || Some(vec![(MAC.to_owned(), 1)]);
        write_log(
            &private,
            MAC,
            &[base(&private, "", None), insert(1, 0, "day: ", "day: ")],
        );
        // The phone's second edit says it makes a text it doesn't.
        write_log(
            &private,
            PHONE,
            &[
                base(&private, "day: ", mac1()),
                insert(1, 5, "apples", "day: apples"),
                insert(2, 11, "!", "day: apples?"),
                insert(3, 12, "?", "day: apples!?"),
            ],
        );
        write_log(
            &private,
            TABLET,
            &[
                base(&private, "day: ", mac1()),
                insert(1, 5, "pears", "day: pears"),
            ],
        );
        let history = history(&private, "doc").unwrap();
        assert_eq!(merged(&history.edits), "day: applespears");
        assert_eq!(
            history.latest[PHONE],
            [EditId::new(&Writer::new(PHONE), 0)],
            "the phone is where its records stop making sense"
        );
        assert_eq!(history.problems.len(), 1, "{:?}", history.problems);
        assert!(history.problems[0].starts_with(&format!("{PHONE}: edit 2")));
    }

    #[test]
    fn edits_after_a_version_no_writer_has_are_left_out_with_their_writer() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join(".pile");
        write_log(
            &private,
            MAC,
            &[base(&private, "", None), insert(1, 0, "day: ", "day: ")],
        );
        // The phone starts from a Mac edit that never arrived.
        write_log(
            &private,
            PHONE,
            &[
                base(&private, "day: pears", Some(vec![(MAC.to_owned(), 2)])),
                insert(1, 10, "!", "day: pears!"),
            ],
        );
        let history = history(&private, "doc").unwrap();
        assert_eq!(merged(&history.edits), "day: ");
        assert!(!history.latest.contains_key(PHONE));
        assert_eq!(history.problems.len(), 1, "{:?}", history.problems);
        assert!(history.problems[0].starts_with(PHONE));
    }
}
