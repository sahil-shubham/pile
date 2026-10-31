//! Doing a `Plan`: each file written into the pile, never over one that's there, the vault only
//! read; each note's history started the way pile starts it for any page made outside pile
//! (`Doc::open`: its text as found, recorded as written from outside), so what's written in pile
//! later merges onto it; and a report note.

use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use pile_core::PileDir;
use pile_core::doc::Doc;

use crate::plan::{Kind, Plan};

/// What an import did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done {
    pub days: usize,
    pub notes: usize,
    pub files: usize,
    /// Notes whose history was started.
    pub histories: usize,
    /// What couldn't be done, one line each; the rest went ahead.
    pub problems: Vec<String>,
    /// The report note.
    pub report: Option<PathBuf>,
}

/// Copies the plan's files into `pile`, starts each note's history, and writes the report note.
/// `progress` hears how many files of how many are done.
pub fn apply(
    plan: &Plan,
    pile: &PileDir,
    now: &Zoned,
    progress: &mut dyn FnMut(usize, usize),
) -> io::Result<Done> {
    pile.ensure()?;
    let mut done = Done::default();
    let mut written: Vec<PathBuf> = Vec::new();
    let total = plan.items.len();
    for (n, item) in plan.items.iter().enumerate() {
        let from = plan.vault.join(&item.from);
        let to = pile.root().join(&item.to);
        let result = (|| -> io::Result<bool> {
            if let Some(parent) = to.parent() {
                pile_core::save::create_dirs(parent)?;
            }
            match &item.text {
                Some(text) => put_new(to.as_path(), |tmp| std::fs::write(tmp, text.as_bytes())),
                None => put_new(to.as_path(), |tmp| std::fs::copy(&from, tmp).map(|_| ())),
            }
        })();
        match result {
            Ok(true) => {
                match item.kind {
                    Kind::Day(_) => done.days += 1,
                    Kind::Note => done.notes += 1,
                    Kind::File => done.files += 1,
                }
                if item.kind != Kind::File {
                    written.push(to);
                }
            }
            Ok(false) => done
                .problems
                .push(format!("{}: something was already there, so it wasn't copied", item.to)),
            Err(e) => done.problems.push(format!("{}: {e}", item.from)),
        }
        progress(n + 1, total);
    }
    for path in written {
        match Doc::open(path.clone(), pile, now).and_then(|(doc, _)| doc.close(now)) {
            Ok(()) => done.histories += 1,
            Err(e) => done.problems.push(format!(
                "{}: its history couldn't be started: {e}",
                path.strip_prefix(pile.root()).unwrap_or(&path).display()
            )),
        }
    }
    let notes = pile.root().join("notes");
    pile_core::save::create_dirs(&notes)?;
    let date = now.date();
    for n in 1.. {
        let name = if n == 1 {
            format!("Imported from Obsidian {date}.md")
        } else {
            format!("Imported from Obsidian {date} {n}.md")
        };
        let path = notes.join(name);
        let body = crate::report::note(plan, &done, now);
        if Doc::create_page(&path, pile, &body, now)?.is_some() {
            done.report = Some(path);
            break;
        }
    }
    Ok(done)
}

/// Makes a new file at `to` with `fill` (a copy is a clone on APFS, so no disk is used until one
/// changes), never over a file that's there: filled under a short temporary name beside it
/// (a vault's names can be near the 255-byte limit), flushed, then linked in, which fails rather
/// than replace. Returns false when `to` was taken.
fn put_new(to: &Path, fill: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<bool> {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = to.with_file_name(format!(".pile-import-{}-{n}", std::process::id()));
    let filled = fill(&tmp).and_then(|()| std::fs::File::open(&tmp)?.sync_all());
    let linked = filled.and_then(|()| std::fs::hard_link(&tmp, to));
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => {
            if let Some(dir) = to.parent() {
                std::fs::File::open(dir)?.sync_all()?;
            }
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}
