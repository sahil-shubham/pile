//! A document's history as the merge takes it (`pile_merge::Edit`): each writer's edits since its
//! `base` snap, each with the edits it came after (`docs/PLAN-sync.md`, "Log v2").
//!
//! - A writer's `edit` record `s` is its merge edit `s - s0 - 1`, where `s0` is the `s` of the
//!   writer's base: one op per record (an insert, or a delete carrying its text), numbered on
//!   without gaps.
//! - A base without a version (`v`) is what the writer found: its text is one insert by a writer
//!   named for the text's hash, so devices that start from the same text start from the same
//!   edit. A base with a version starts from other writers' edits.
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

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// A document's history across writers.
#[derive(Debug)]
pub struct History {
    /// Every writer's edits since its base, each after its parents.
    pub edits: Vec<Edit>,
    /// Each writer's version: where its own text is (its last edit, or the last version it took
    /// in, or what its base starts from).
    pub latest: BTreeMap<String, Vec<EditId>>,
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
    /// What the first edit came after: the import, or other writers' edits.
    start: Start,
    /// Each edit, with the version it came after when that isn't the writer's previous edit
    /// (the first edit after a `merge` record).
    edits: Vec<(Option<Vec<LogId>>, Edit)>,
    /// The version of the last `merge` record when no edit followed it.
    merged: Option<Vec<LogId>>,
}

enum Start {
    Import(Option<Edit>),
    Version(Vec<LogId>),
}

/// Every writer's edits to a document since its base, each after its parents, and where each
/// writer is. A writer that has recorded the document only before log v2 has nothing to merge
/// yet and is left out. Fails on a history that breaks the rules above (a gap, an op that isn't
/// one insert or one delete, a version no writer has), and for a writer whose own records
/// don't reproduce the text they say they make.
pub fn history(private: &Path, doc_id: &str) -> io::Result<History> {
    let doc = private.join("log").join(doc_id);
    let mut writers = Vec::new();
    for name in writer_names(&doc)? {
        let records = log::history(private, &name, doc_id)?;
        if let Some(w) = writer_log(private, &name, &records)? {
            writers.push(w);
        }
    }
    writers.sort_by(|a, b| a.writer.cmp(&b.writer));
    order(writers)
}

/// Just the edits (`history`).
pub fn merge_edits(private: &Path, doc_id: &str) -> io::Result<Vec<Edit>> {
    history(private, doc_id).map(|h| h.edits)
}

/// The writers with a folder in a document's history (`log/<doc-id>/<writer>`).
pub fn writer_names(doc: &Path) -> io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(doc) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_dir() && device::is_writer(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// A writer's records from its first base on.
fn writer_log(private: &Path, writer: &str, records: &[Record]) -> io::Result<Option<WriterLog>> {
    let objects = private.join("objects");
    let Some(at) = records.iter().position(|r| {
        matches!(
            r,
            Record::Snap {
                why: SnapWhy::Base,
                ..
            }
        )
    }) else {
        return Ok(None);
    };
    let Record::Snap {
        s: s0, obj, len, v, ..
    } = &records[at]
    else {
        unreachable!("found a snap");
    };
    let base = log::get_object(&objects, obj, *len)
        .ok_or_else(|| invalid(format!("{writer}: the base snap's text is missing")))?;
    let start = match v {
        Some(version) => Start::Version(version.clone()),
        None => Start::Import((!base.is_empty()).then(|| import(&base))),
    };
    // The writer's own text, checked against every hash and snap it recorded.
    let mut text = base;
    let mut last = *s0;
    let mut edits = Vec::new();
    let mut merged: Option<Vec<LogId>> = None;
    for record in &records[at + 1..] {
        match record {
            Record::Edit { s, t0, ops, h, .. } => {
                if *s != last + 1 {
                    return Err(invalid(format!("{writer}: edit {s} follows {last}")));
                }
                last = *s;
                let op = match ops.as_slice() {
                    [op] => merge_op(op),
                    _ => None,
                }
                .ok_or_else(|| invalid(format!("{writer}: edit {s} isn't one insert or delete")))?;
                if !log::apply(&mut text, ops) || state_hash(&text) != *h {
                    return Err(invalid(format!("{writer}: edit {s} doesn't reproduce {h}")));
                }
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
            }
            Record::Merge { s, v, ops, h, .. } => {
                if *s != last {
                    return Err(invalid(format!(
                        "{writer}: a merge at {s} after edit {last}"
                    )));
                }
                if !log::apply(&mut text, ops) || state_hash(&text) != *h {
                    return Err(invalid(format!(
                        "{writer}: the merge at {s} doesn't reproduce {h}"
                    )));
                }
                merged = Some(v.clone());
            }
            Record::Snap { s, obj, len, .. } => {
                if *s != last {
                    return Err(invalid(format!(
                        "{writer}: a snap at {s} after edit {last}"
                    )));
                }
                let same = log::get_object(&objects, obj, *len).is_some_and(|t| t == text);
                if !same {
                    return Err(invalid(format!("{writer}: the snap at {s} isn't the text")));
                }
            }
            Record::Save { .. }
            | Record::Open { .. }
            | Record::Close { .. }
            | Record::Move { .. } => {}
        }
    }
    Ok(Some(WriterLog {
        writer: writer.to_owned(),
        s0: *s0,
        start,
        edits,
        merged,
    }))
}

/// The base text as one insert, by a writer named for its hash.
fn import(text: &str) -> Edit {
    let hash = blake3::hash(text.as_bytes()).to_hex();
    Edit {
        id: EditId::new(&Writer::new(&format!("import-{}", &hash[..32])), 0),
        parents: Vec::new(),
        time: 0,
        op: Op::Insert {
            at: 0,
            text: text.to_owned(),
        },
    }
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

/// Parents filled in, and every edit after its parents.
fn order(writers: Vec<WriterLog>) -> io::Result<History> {
    let bases: BTreeMap<String, u64> = writers.iter().map(|w| (w.writer.clone(), w.s0)).collect();
    let mut imports = BTreeMap::new();
    for w in &writers {
        if let Start::Import(Some(edit)) = &w.start {
            imports.insert(edit.id.clone(), edit.clone());
        }
    }
    let id = |(writer, s): &LogId| -> io::Result<EditId> {
        match bases.get(writer.as_str()) {
            Some(s0) if s > s0 => Ok(EditId::new(&Writer::new(writer), (s - s0 - 1) as u32)),
            None if *s == 0 && imports.contains_key(&EditId::new(&Writer::new(writer), 0)) => {
                Ok(EditId::new(&Writer::new(writer), 0))
            }
            _ => Err(invalid(format!("no edit {writer}#{s} to come after"))),
        }
    };
    let ids = |list: &[LogId]| -> io::Result<Vec<EditId>> {
        let mut out = list.iter().map(id).collect::<io::Result<Vec<_>>>()?;
        out.sort();
        Ok(out)
    };
    let mut queues = Vec::new();
    let mut latest = BTreeMap::new();
    for w in &writers {
        let start = match &w.start {
            Start::Import(Some(edit)) => vec![edit.id.clone()],
            Start::Import(None) => Vec::new(),
            Start::Version(version) => ids(version)?,
        };
        let mut queue = Vec::with_capacity(w.edits.len());
        let mut previous = start;
        for (merged, edit) in &w.edits {
            let mut edit = edit.clone();
            edit.parents = match merged {
                Some(v) => ids(v)?,
                None => previous,
            };
            previous = vec![edit.id.clone()];
            queue.push(edit);
        }
        if let Some(v) = &w.merged {
            previous = ids(v)?;
        }
        latest.insert(w.writer.clone(), previous);
        queues.push(queue.into_iter().peekable());
    }
    let mut out: Vec<Edit> = imports.into_values().collect();
    let mut done: BTreeSet<EditId> = out.iter().map(|e| e.id.clone()).collect();
    let total: usize = out.len() + queues.iter().map(|q| q.len()).sum::<usize>();
    while out.len() < total {
        let mut moved = false;
        for queue in &mut queues {
            while let Some(edit) = queue.next_if(|e| e.parents.iter().all(|p| done.contains(p))) {
                done.insert(edit.id.clone());
                out.push(edit);
                moved = true;
            }
        }
        if !moved {
            return Err(invalid("edits wait on edits no writer has".into()));
        }
    }
    for version in latest.values() {
        if let Some(missing) = version.iter().find(|id| !done.contains(id)) {
            return Err(invalid(format!(
                "a version names {missing}, which no writer has"
            )));
        }
    }
    Ok(History {
        edits: out,
        latest,
        bases,
    })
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
        let id = crate::doc::doc_id(&crate::Page::whole(""), &path, &pile.private());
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

    #[test]
    fn the_same_text_found_on_two_devices_starts_from_one_edit() {
        let text = "the same day page on two devices\n";
        assert_eq!(import(text), import(text));
        assert_ne!(import(text).id, import("another").id);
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
    fn a_gap_in_a_writers_history_is_refused() {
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
        let err = merge_edits(&pile.private(), "doc").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }
}
