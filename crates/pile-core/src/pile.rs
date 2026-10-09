//! The pile folder: `days/`, `agent/`, and the app-private `.pile/`.

use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use jiff::civil::Date;

#[derive(Clone, Debug)]
pub struct PileDir {
    root: PathBuf,
}

impl PileDir {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `$PILE_DIR` if set, else `~/Pile`.
    pub fn from_env() -> io::Result<Self> {
        if let Some(dir) = std::env::var_os("PILE_DIR") {
            return Ok(Self::new(dir));
        }
        let home = std::env::var_os("HOME")
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME is not set"))?;
        Ok(Self::new(Path::new(&home).join("Pile")))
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

    pub fn ensure(&self) -> io::Result<()> {
        std::fs::create_dir_all(self.days())?;
        std::fs::create_dir_all(self.root.join("agent").join("skills"))?;
        std::fs::create_dir_all(self.private())?;
        Ok(())
    }
}

/// The day a moment belongs to: its local calendar date. Days start at local midnight.
pub fn day_of(at: &Zoned) -> Date {
    at.date()
}
