//! Threads: conversations with the agent, each a note in the pile's `threads/`
//! (`docs/PLAN-threads.md`). The note is the conversation and pile never parses it: who wrote
//! what comes from the edit log. What pile keeps beside it, in `.pile/threads/<note id>.json`, is
//! only what isn't the note: the page it's about.

use std::io;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use serde::{Deserialize, Serialize};

use crate::links;

/// Where thread notes live, in the pile.
pub const FOLDER: &str = "threads";

/// A new thread note's path: the day and time it started, `threads/2026-10-14 1502.md` (no dot,
/// which would make it a stem), then ` 2`, ` 3` for more in the same minute.
pub fn new_note_path(root: &Path, now: &Zoned) -> PathBuf {
    let dir = root.join(FOLDER);
    let base = now.strftime("%Y-%m-%d %H%M").to_string();
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{base}.md")),
            n => dir.join(format!("{base} {n}.md")),
        })
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .expect("some name is free")
}

/// Whether `path` is a thread note of the pile at `root`.
pub fn is_note(root: &Path, path: &Path) -> bool {
    path.parent() == Some(root.join(FOLDER).as_path())
        && path.extension().is_some_and(|e| e == "md")
}

/// How a new note starts: a link back to what it's about and the selection, quoted. For reading
/// only: nothing depends on it, and it can be edited or deleted.
pub fn opening(note: &Path, about: Option<(&Path, &str)>, quote: Option<&str>) -> String {
    let mut text = String::new();
    if let Some((page, title)) = about {
        let dir = note.parent().unwrap_or(note);
        text.push_str(&format!("About {}\n\n", links::link(dir, page, title)));
    }
    if let Some(quote) = quote.map(str::trim_end).filter(|q| !q.is_empty()) {
        for line in quote.lines() {
            text.push_str(if line.is_empty() { ">" } else { "> " });
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
    }
    text
}

/// The line before each reply: who, and when. For reading only.
pub fn reply_heading(now: &Zoned) -> String {
    format!("**pile** · {}", now.strftime("%H:%M"))
}

/// What pile keeps about a thread beside its note.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// The page it's about, relative to the pile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

fn meta_path(private: &Path, id: &str) -> PathBuf {
    private.join("threads").join(format!("{id}.json"))
}

pub fn save_meta(private: &Path, id: &str, meta: &Meta) -> io::Result<()> {
    let path = meta_path(private, id);
    std::fs::create_dir_all(path.parent().expect("in a folder"))?;
    let json = serde_json::to_vec_pretty(meta).map_err(io::Error::other)?;
    pile_core::save::write_atomic(&path, &json).map(|_| ())
}

/// The thread's meta; a note pile knows nothing about (written elsewhere, or its meta lost) is a
/// thread about nothing in particular.
pub fn load_meta(private: &Path, id: &str) -> Meta {
    std::fs::read(meta_path(private, id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_named_for_when_it_started_and_opens_with_what_its_about() {
        let dir = tempfile::tempdir().unwrap();
        let now: Zoned = "2026-10-14T15:02:00[Asia/Kolkata]".parse().unwrap();
        let first = new_note_path(dir.path(), &now);
        assert_eq!(first, dir.path().join("threads/2026-10-14 1502.md"));
        std::fs::create_dir_all(first.parent().unwrap()).unwrap();
        std::fs::write(&first, "").unwrap();
        assert_eq!(
            new_note_path(dir.path(), &now),
            dir.path().join("threads/2026-10-14 1502 2.md")
        );
        assert!(is_note(dir.path(), &first));
        assert!(!is_note(dir.path(), &dir.path().join("days/2026-10-14.md")));

        let page = dir.path().join("days/2026-10-14.md");
        assert_eq!(
            opening(
                &first,
                Some((&page, "Wednesday, 14 October")),
                Some("one\n\ntwo\n")
            ),
            "About [Wednesday, 14 October](../days/2026-10-14.md)\n\n> one\n>\n> two\n\n"
        );
        assert_eq!(opening(&first, None, None), "");
        assert_eq!(reply_heading(&now), "**pile** · 15:02");
    }
}
