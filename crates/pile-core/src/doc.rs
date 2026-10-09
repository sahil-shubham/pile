//! One open document: the page on disk, its edit log, and the write-ahead save path.
//!
//! The editor only sees the body. Every change goes to the log first (`update`), then reaches the
//! file on `save`, which also stamps `updated` when the body changed.

use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use jiff::civil::Date;
use ulid::Ulid;

use crate::log::{By, DocLog, Recovery, Src};
use crate::page::Page;
use crate::pile::PileDir;
use crate::save;

/// What opening found, for the one-line notice the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Nothing to say.
    Normal,
    /// Typing that hadn't reached the file was restored from the log and saved.
    Recovered,
    /// The file changed elsewhere while there was unsaved typing here; that typing is kept in the
    /// history at `unsaved_seq`.
    Conflict { unsaved_seq: u64 },
}

pub struct Doc {
    path: PathBuf,
    private: PathBuf,
    page: Page,
    /// `None` for a day page before its first keystroke: nothing exists on disk yet.
    log: Option<DocLog>,
    /// The log is ahead of the file.
    unsaved: bool,
    /// The body changed since the last save (so `updated` should move).
    body_changed: bool,
}

impl Doc {
    pub fn open_day(pile: &PileDir, date: Date, now: &Zoned) -> io::Result<(Doc, Opened)> {
        Self::open(pile.day_page(date), pile.private(), now)
    }

    pub fn open(path: PathBuf, private: PathBuf, now: &Zoned) -> io::Result<(Doc, Opened)> {
        let mut doc = Doc {
            path,
            private,
            page: Page::parse(""),
            log: None,
            unsaved: false,
            body_changed: false,
        };
        let text = match std::fs::read(&doc.path) {
            Ok(bytes) => String::from_utf8(bytes)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8"))?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((doc, Opened::Normal)),
            Err(e) => return Err(e),
        };
        let id = doc_id(&Page::parse(&text), &doc.path);
        let (mut log, recovery) = DocLog::open(&doc.private, &id, &doc.path, now)?;
        doc.page = Page::parse(log.text());
        log.opened(now)?;
        log.sync()?;
        doc.log = Some(log);
        let opened = match recovery {
            Recovery::Fresh | Recovery::Clean | Recovery::External => Opened::Normal,
            Recovery::Unsaved { .. } => {
                doc.unsaved = true;
                doc.save(now)?;
                Opened::Recovered
            }
            Recovery::Both { unsaved_seq } => Opened::Conflict { unsaved_seq },
        };
        Ok((doc, opened))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn body(&self) -> &str {
        self.page.body()
    }

    pub fn is_unsaved(&self) -> bool {
        self.unsaved
    }

    /// Whether the page exists on disk (a day page doesn't until its first keystroke).
    pub fn has_file(&self) -> bool {
        self.log
            .as_ref()
            .is_some_and(|log| log.last_save().is_some())
    }

    /// Records the editor's body into the log. The first non-empty body of a new day page creates
    /// the page (id, created, updated) and writes the file at once, so its id is findable after a
    /// crash.
    pub fn update(&mut self, body: &str, src: Src, t0: &Zoned, now: &Zoned) -> io::Result<()> {
        if body == self.page.body() {
            return Ok(());
        }
        let log = match &mut self.log {
            Some(log) => log,
            None => {
                let id = Ulid::generate();
                self.page = Page::new(id, now);
                let (mut log, _) = DocLog::open(&self.private, &id.to_string(), &self.path, now)?;
                log.record(&self.page.text(), Src::Meta, now, now)?;
                self.log.insert(log)
            }
        };
        self.page.set_body(body);
        log.record(&self.page.text(), src, t0, now)?;
        self.unsaved = true;
        self.body_changed = true;
        if log.last_save().is_none() {
            self.save(now)?;
        }
        Ok(())
    }

    /// Writes the file if the log is ahead of it. Returns whether anything was written.
    pub fn save(&mut self, now: &Zoned) -> io::Result<bool> {
        let Some(log) = &mut self.log else {
            return Ok(false);
        };
        if !self.unsaved {
            return Ok(false);
        }
        if self.body_changed && self.page.set_updated(now) {
            log.record(&self.page.text(), Src::Meta, now, now)?;
        }
        let saved = save::write_atomic(&self.path, self.page.text().as_bytes())?;
        log.saved(&self.path, saved, By::Pile, now)?;
        log.sync()?;
        self.unsaved = false;
        self.body_changed = false;
        Ok(true)
    }

    /// Forces the log to stable storage.
    pub fn sync(&self) -> io::Result<()> {
        self.log.as_ref().map_or(Ok(()), DocLog::sync)
    }

    /// Saves, records the close, and syncs.
    pub fn close(&mut self, now: &Zoned) -> io::Result<()> {
        self.save(now)?;
        if let Some(log) = &mut self.log {
            log.closed(now)?;
            log.sync()?;
        }
        Ok(())
    }
}

/// The page's own id, or a stable id derived from its path for files pile didn't create.
pub fn doc_id(page: &Page, path: &Path) -> String {
    match page.id() {
        Some(id)
            if id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
        {
            id.to_owned()
        }
        _ => {
            let hash = blake3::hash(path.as_os_str().as_encoded_bytes()).to_hex();
            format!("path-{}", &hash[..16])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{Target, state_at};

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn setup() -> (tempfile::TempDir, PileDir, Date) {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path());
        pile.ensure().unwrap();
        (dir, pile, "2026-10-08".parse().unwrap())
    }

    #[test]
    fn opening_a_new_day_writes_nothing() {
        let (_dir, pile, day) = setup();
        let (doc, opened) =
            Doc::open_day(&pile, day, &at("2026-10-08T09:00[Asia/Kolkata]")).unwrap();
        assert_eq!(opened, Opened::Normal);
        assert_eq!(doc.body(), "");
        assert!(!pile.day_page(day).exists());
        assert!(!pile.private().join("log").exists());
    }

    #[test]
    fn first_keystroke_creates_the_page_with_frontmatter() {
        let (_dir, pile, day) = setup();
        let now = at("2026-10-08T09:14:03[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &now).unwrap();
        doc.update("M", Src::Key, &now, &now).unwrap();
        let on_disk = std::fs::read_to_string(pile.day_page(day)).unwrap();
        let page = Page::parse(&on_disk);
        assert_eq!(page.body(), "M");
        assert_eq!(page.field("created"), Some("2026-10-08T09:14:03+05:30"));
        assert!(page.id().is_some());
    }

    #[test]
    fn save_moves_updated_only_when_the_body_changed() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let t2 = at("2026-10-08T10:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("one", Src::Key, &t1, &t1).unwrap();
        doc.update("one two", Src::Key, &t2, &t2).unwrap();
        assert!(doc.save(&t2).unwrap());
        let page = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        assert_eq!(page.field("updated"), Some("2026-10-08T10:00:00+05:30"));
        assert!(
            !doc.save(&at("2026-10-08T11:00[Asia/Kolkata]")).unwrap(),
            "nothing new to save"
        );
    }

    #[test]
    fn reopening_without_typing_leaves_the_file_byte_identical() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("words", Src::Key, &t1, &t1).unwrap();
        doc.close(&t1).unwrap();
        let before = std::fs::read(pile.day_page(day)).unwrap();
        let later = at("2026-10-08T15:00[Asia/Kolkata]");
        let (mut doc, opened) = Doc::open_day(&pile, day, &later).unwrap();
        assert_eq!(opened, Opened::Normal);
        doc.close(&later).unwrap();
        assert_eq!(std::fs::read(pile.day_page(day)).unwrap(), before);
    }

    #[test]
    fn typing_logged_but_not_saved_is_recovered_on_reopen() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("saved", Src::Key, &t1, &t1).unwrap();
        doc.update("saved, then typed", Src::Key, &t1, &t1).unwrap();
        drop(doc); // killed before the debounced save

        let (doc, opened) =
            Doc::open_day(&pile, day, &at("2026-10-08T09:05[Asia/Kolkata]")).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(doc.body(), "saved, then typed");
        let on_disk = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap());
        assert_eq!(on_disk.body(), "saved, then typed");
    }

    #[test]
    fn history_holds_every_state_including_meta() {
        let (_dir, pile, day) = setup();
        let t1 = at("2026-10-08T09:00[Asia/Kolkata]");
        let (mut doc, _) = Doc::open_day(&pile, day, &t1).unwrap();
        doc.update("a", Src::Key, &t1, &t1).unwrap();
        doc.update("ab", Src::Key, &t1, &t1).unwrap();
        doc.close(&t1).unwrap();
        let id = Page::parse(&std::fs::read_to_string(pile.day_page(day)).unwrap())
            .id()
            .unwrap()
            .to_owned();
        let empty = state_at(&pile.private(), &id, Target::Seq(0))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(empty, "");
        let with_front = state_at(&pile.private(), &id, Target::Seq(1))
            .unwrap()
            .unwrap()
            .1;
        assert!(with_front.starts_with("---\nid: ") && Page::parse(&with_front).body().is_empty());
        let a = state_at(&pile.private(), &id, Target::Seq(2))
            .unwrap()
            .unwrap()
            .1;
        assert_eq!(Page::parse(&a).body(), "a");
    }
}
