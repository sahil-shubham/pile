//! The pile folder: `days/`, `agent/`, and the app-private `.pile/`.

use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use jiff::civil::Date;

/// A pile as this device opens it: the folder, and the writer this device writes it as
/// (`device::writer`).
#[derive(Clone, Debug)]
pub struct PileDir {
    root: PathBuf,
    writer: String,
}

impl PileDir {
    pub fn new(root: impl Into<PathBuf>, writer: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            writer: writer.into(),
        }
    }

    /// `$PILE_DIR` if set, else `~/Pile`, as the file system resolves it (the pile may be behind
    /// a symlink), so paths inside it compare the same however it was reached; written as this
    /// device's writer.
    pub fn from_env() -> io::Result<Self> {
        let root = match std::env::var_os("PILE_DIR") {
            Some(dir) => PathBuf::from(dir),
            None => {
                let home = std::env::var_os("HOME")
                    .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
                Path::new(&home).join("Pile")
            }
        };
        let state = crate::device::state_dir()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        let writer = crate::device::writer(&state, crate::device::machine().as_deref())?;
        Ok(Self::new(root.canonicalize().unwrap_or(root), writer))
    }

    /// The same pile reached by another path (resolved, say), written as the same writer.
    pub fn at(&self, root: impl Into<PathBuf>) -> Self {
        Self::new(root, self.writer.clone())
    }

    /// Who this device writes as.
    pub fn writer(&self) -> &str {
        &self.writer
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn days(&self) -> PathBuf {
        self.root.join("days")
    }

    pub fn day_page(&self, date: Date) -> PathBuf {
        self.days().join(format!("{date}.md"))
    }

    /// App-private state: the edit log, snapshots, window state.
    pub fn private(&self) -> PathBuf {
        self.root.join(".pile")
    }

    /// The dates that have a day page, oldest first.
    pub fn day_pages(&self) -> Vec<Date> {
        let mut dates: Vec<Date> = crate::disk::read_dir(&self.days())
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|e| day_of_path(&crate::disk::EntryOps::path(&e)))
            .collect();
        dates.sort();
        dates
    }

    /// The date of `path` if it's one of this pile's day pages.
    pub fn day_of(&self, path: &Path) -> Option<Date> {
        let date = day_of_path(path)?;
        (path.parent()? == self.days()).then_some(date)
    }

    /// Whether `path` is inside this pile (lexically; resolve symlinks first if it matters).
    pub fn contains(&self, path: &Path) -> bool {
        path.starts_with(&self.root)
    }

    /// Makes the pile's folders, each flushed into its parent (`save::create_dirs`): a page or
    /// history flushed into a folder whose own name a power cut lost is lost with it.
    pub fn ensure(&self) -> io::Result<()> {
        crate::save::create_dirs(&self.days())?;
        crate::save::create_dirs(&self.root.join("agent").join("skills"))?;
        crate::save::create_dirs(&self.private())?;
        Ok(())
    }
}

/// `days/2026-10-09.md` → 2026-10-09.
fn day_of_path(path: &Path) -> Option<Date> {
    if path.extension()? != "md" {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

/// The day a moment belongs to: its local calendar date. Days start at local midnight.
pub fn day_of(at: &Zoned) -> Date {
    at.date()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_pages_are_found_by_name_in_days_only() {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        for name in [
            "2026-10-09.md",
            "2026-09-30.md",
            "notes.md",
            "2026-13-01.md",
            "2026-10-08.txt",
        ] {
            std::fs::write(pile.days().join(name), "").unwrap();
        }
        let d = |s: &str| s.parse::<Date>().unwrap();
        assert_eq!(pile.day_pages(), [d("2026-09-30"), d("2026-10-09")]);
        assert_eq!(
            pile.day_of(&pile.days().join("2026-10-09.md")),
            Some(d("2026-10-09"))
        );
        assert_eq!(pile.day_of(&dir.path().join("2026-10-09.md")), None);
    }

    #[test]
    fn the_folders_ensure_makes_survive_a_power_cut_right_after() {
        let sim = crate::disk::sim::Sim::new();
        let pile = PileDir::new(sim.root().join("pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        sim.crash();
        for dir in [
            pile.days(),
            pile.root().join("agent").join("skills"),
            pile.private(),
        ] {
            assert!(crate::disk::is_dir(&dir), "{} is on the disk", dir.display());
        }
    }
}
