//! Which documents' histories grew since sync last looked (`docs/research/sync-release.md` §3.7,
//! item 4), so a push reads only those instead of every document's log folder.
//!
//! - In this process: every record a `DocLog` writes notes its document here, at once (an
//!   atomic load when it's already noted since the last `take`, else a lock).
//! - Other processes writing the same pile (`pile sync now` in a terminal while the app runs):
//!   a `DocLog` that wrote leaves a marker, `.pile/dirty/<doc-id>`, when it flushes or closes;
//!   `take` removes the markers it reads, before the caller reads the logs, so writing after that
//!   leaves a new one. A pile that never syncs keeps one empty marker per document it wrote.
//! - A process's first `take` of a pile says `All`: whatever happened before it started (a crash
//!   between a write and its marker, a pile copied in) is found by looking at everything once.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// What grew since the last `take`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dirty {
    /// Look at every document: the first `take` in this process.
    All,
    Docs(BTreeSet<String>),
}

impl Dirty {
    /// The documents named; empty for `All`.
    pub fn docs(&self) -> BTreeSet<String> {
        match self {
            Dirty::All => BTreeSet::new(),
            Dirty::Docs(docs) => docs.clone(),
        }
    }
}

#[derive(Default)]
struct Pile {
    taken: bool,
    docs: BTreeSet<String>,
}

static PILES: Mutex<BTreeMap<PathBuf, Pile>> = Mutex::new(BTreeMap::new());
/// Counts `take`s: a `DocLog` that noted its document since the last one needn't again.
static TAKES: AtomicU64 = AtomicU64::new(1);

fn markers(private: &Path) -> PathBuf {
    private.join("dirty")
}

/// Notes that `doc`'s history in `private` grew (called after the bytes are written).
/// `noted`: the `take` count when this writer last noted it, so most records cost a load.
pub(crate) fn wrote(private: &Path, doc: &str, noted: &mut u64) {
    if *noted == TAKES.load(Ordering::SeqCst) {
        return;
    }
    let mut piles = PILES.lock().unwrap_or_else(|e| e.into_inner());
    piles
        .entry(private.to_owned())
        .or_default()
        .docs
        .insert(doc.to_owned());
    *noted = TAKES.load(Ordering::SeqCst);
}

/// Leaves the marker another process's `take` finds (called when a writer that wrote flushes).
pub(crate) fn mark(private: &Path, doc: &str) -> io::Result<()> {
    let dir = markers(private);
    let path = dir.join(doc);
    match std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
    {
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            std::fs::create_dir_all(&dir)?;
            std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .map(|_| ())
        }
        Err(e) => Err(e),
    }
}

/// Notes `doc` in this process and leaves its marker: history that changed without a record
/// (moved to another id).
pub fn touched(private: &Path, doc: &str) -> io::Result<()> {
    let mut noted = 0;
    wrote(private, doc, &mut noted);
    mark(private, doc)
}

/// What grew in `private`'s histories since the last `take`, and starts over. Read the logs
/// after this: anything written meanwhile is in the next `take`. A caller that couldn't finish
/// with some (`put_back`) hands them back. On an error nothing is lost: what it had taken goes
/// back for the next `take`.
pub fn take(private: &Path) -> io::Result<Dirty> {
    take_with(private, |path| std::fs::remove_file(path))
}

/// `take`, removing each marker with `remove`.
fn take_with(private: &Path, remove: impl Fn(&Path) -> io::Result<()>) -> io::Result<Dirty> {
    let found = {
        let mut piles = PILES.lock().unwrap_or_else(|e| e.into_inner());
        let pile = piles.entry(private.to_owned()).or_default();
        TAKES.fetch_add(1, Ordering::SeqCst);
        let docs = std::mem::take(&mut pile.docs);
        if !std::mem::replace(&mut pile.taken, true) {
            None
        } else {
            Some(docs)
        }
    };
    // Everything taken goes back: the set this process noted, the markers already removed
    // (now noted here instead), and `All` if this was the first.
    let restore = |removed: &[String]| {
        match &found {
            None => put_back_all(private),
            Some(docs) => put_back(private, docs.iter().cloned()),
        }
        put_back(private, removed.iter().cloned());
    };
    // Every marker is listed before any is removed.
    let dir = markers(private);
    let names: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(entries) => match entries
            .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
            .collect()
        {
            Ok(names) => names,
            Err(e) => {
                restore(&[]);
                return Err(e);
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            restore(&[]);
            return Err(e);
        }
    };
    for (i, name) in names.iter().enumerate() {
        match remove(&dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                restore(&names[..i]);
                return Err(e);
            }
            _ => {}
        }
    }
    // Markers are taken whichever way: `All` covers them.
    Ok(match found {
        None => Dirty::All,
        Some(mut docs) => {
            docs.extend(names);
            Dirty::Docs(docs)
        }
    })
}

/// Hands documents back for the next `take` (a push that failed, or held some back).
pub fn put_back(private: &Path, docs: impl IntoIterator<Item = String>) {
    let mut piles = PILES.lock().unwrap_or_else(|e| e.into_inner());
    piles
        .entry(private.to_owned())
        .or_default()
        .docs
        .extend(docs);
}

/// Hands everything back: the next `take` says `All` (a push that failed before it knew what it
/// had looked at).
pub fn put_back_all(private: &Path) {
    let mut piles = PILES.lock().unwrap_or_else(|e| e.into_inner());
    piles.entry(private.to_owned()).or_default().taken = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_take_is_everything_then_what_was_written_since() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path();
        let mut noted = 0;
        wrote(private, "a", &mut noted);
        assert_eq!(take(private).unwrap(), Dirty::All);
        assert_eq!(take(private).unwrap(), Dirty::Docs(BTreeSet::new()));
        // Noted again after a take, even by the same writer.
        wrote(private, "a", &mut noted);
        wrote(private, "a", &mut noted);
        // Another process's marker.
        mark(private, "b").unwrap();
        assert_eq!(
            take(private).unwrap(),
            Dirty::Docs(["a".to_owned(), "b".to_owned()].into())
        );
        assert!(!private.join("dirty/b").exists(), "markers taken are gone");
        wrote(private, "a", &mut noted);
        assert_eq!(take(private).unwrap().docs(), ["a".to_owned()].into());
        put_back(private, ["c".to_owned()]);
        assert_eq!(take(private).unwrap().docs(), ["c".to_owned()].into());
        put_back_all(private);
        assert_eq!(take(private).unwrap(), Dirty::All);
    }

    #[test]
    fn a_take_that_fails_part_way_hands_everything_back() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path();
        let mut noted = 0;
        assert_eq!(take(private).unwrap(), Dirty::All);
        wrote(private, "noted", &mut noted);
        for doc in ["m1", "m2", "m3"] {
            mark(private, doc).unwrap();
        }
        // The second removal fails: one marker is gone already.
        let calls = std::cell::Cell::new(0);
        let err = take_with(private, |path| {
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                return Err(io::Error::other("the disk said no"));
            }
            std::fs::remove_file(path)
        });
        assert!(err.is_err());
        let docs = take(private).unwrap().docs();
        for doc in ["noted", "m1", "m2", "m3"] {
            assert!(docs.contains(doc), "{doc} kept: {docs:?}");
        }
        // The first take failing leaves the next one looking at everything.
        let other = tempfile::tempdir().unwrap();
        mark(other.path(), "x").unwrap();
        assert!(take_with(other.path(), |_| Err(io::Error::other("no"))).is_err());
        assert_eq!(take(other.path()).unwrap(), Dirty::All);
    }
}
