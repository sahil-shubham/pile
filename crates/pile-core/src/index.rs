//! Where pile last saw each document it keys by path (files it didn't create), so a document's
//! history can follow its file when the file is renamed or moved while pile isn't looking.
//!
//! `.pile/docs.json` maps doc id → the path pile last saw the file at and the state hash of what
//! it held there: `{"path-1f0c…": {"path": "/Users/…/plan.md", "h": "3b9a0c7e51d2f6a4"}}`. It's
//! rewritten atomically when such a document is opened or saved, and read only when a file without
//! history is opened. It's an aid, never the truth: a missing or damaged index reads as empty (no
//! history is adopted) and the next write replaces it, and a failed write is ignored.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::log::{self, state_hash};
use crate::save;

/// Writer threads of different windows update the index; one read-modify-write at a time.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    h: String,
}

type Index = BTreeMap<String, Entry>;

fn index_path(private: &Path) -> PathBuf {
    private.join("docs.json")
}

fn load(private: &Path) -> Index {
    fs::read(index_path(private))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn store(private: &Path, index: &Index) {
    if let Ok(json) = serde_json::to_vec(index) {
        // Ignored on failure: without the entry, a later move starts fresh history, as before.
        let _ = save::write_atomic(&index_path(private), &json);
    }
}

/// Records that `doc_id`'s file is at `path` and holds the state hashed `h`.
pub(crate) fn note(private: &Path, doc_id: &str, path: &Path, h: &str) {
    let _lock = LOCK.lock();
    let mut index = load(private);
    if index
        .get(doc_id)
        .is_some_and(|entry| entry.path == path && entry.h == h)
    {
        return;
    }
    index.insert(
        doc_id.to_owned(),
        Entry {
            path: path.to_owned(),
            h: h.to_owned(),
        },
    );
    store(private, &index);
}

/// For the file at `path`, holding `text`, whose `doc_id` has no history yet: if exactly one
/// document was last seen holding the same text at a path where that file no longer is, moves
/// that document's history to `doc_id` and returns the path it was last seen at.
///
/// An empty file never adopts history: emptiness says nothing about which file it was.
pub(crate) fn adopt(
    private: &Path,
    writer: &str,
    doc_id: &str,
    path: &Path,
    text: &str,
) -> Option<PathBuf> {
    if text.is_empty() {
        return None;
    }
    let _lock = LOCK.lock();
    if log::has_history(private, doc_id) {
        return None;
    }
    let mut index = load(private);
    let h = state_hash(text);
    let mut found = index
        .iter()
        .filter(|(id, entry)| *id != doc_id && entry.h == h && gone(&entry.path, path))
        .filter_map(|(id, _)| {
            // The log has the final say: the index may lag it.
            let seen = log::last_seen(private, writer, id).ok()??;
            (seen.h == h && gone(&seen.path, path)).then(|| (id.clone(), seen.path))
        });
    let (Some((from_id, from)), None) = (found.next(), found.next()) else {
        return None;
    };
    log::rename_history(private, &from_id, doc_id).ok()?;
    index.remove(&from_id);
    index.insert(
        doc_id.to_owned(),
        Entry {
            path: path.to_owned(),
            h,
        },
    );
    store(private, &index);
    Some(from)
}

/// Whether the file last seen at `old` is gone from there: nothing is at `old` any more, or `old`
/// names this same file differently only in case (a case-only rename on a case-insensitive volume).
/// Anything else at `old` (the original of a copy, a new file) means it wasn't a move.
fn gone(old: &Path, new: &Path) -> bool {
    match fs::metadata(old) {
        Err(e) => e.kind() == io::ErrorKind::NotFound,
        Ok(at_old) => {
            old.to_string_lossy().to_lowercase() == new.to_string_lossy().to_lowercase()
                && fs::metadata(new).is_ok_and(|at_new| {
                    (at_old.dev(), at_old.ino()) == (at_new.dev(), at_new.ino())
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_index_reads_as_empty_and_is_replaced_on_write() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(index_path(dir.path()), b"{not json").unwrap();
        assert!(load(dir.path()).is_empty());
        note(dir.path(), "path-a", Path::new("/x/a.md"), "00");
        note(dir.path(), "path-b", Path::new("/x/b.md"), "11");
        let index = load(dir.path());
        assert_eq!(index.len(), 2);
        assert_eq!(index["path-a"].path, Path::new("/x/a.md"));
        assert_eq!(index["path-b"].h, "11");
    }
}
