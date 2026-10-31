//! Threads: conversations with the agent, each a note in the pile's `threads/`
//! (`docs/PLAN-threads.md`). The note is the conversation and pile never parses it: who wrote
//! what comes from the edit log. What pile keeps beside it, in `.pile/threads/<note id>.json`, is
//! only what isn't the note: the page it's about.

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use jiff::Zoned;
use serde::{Deserialize, Serialize};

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

/// How a new note starts: the selection it's about, quoted (nothing for a thread on a spot). For
/// reading only: nothing depends on it, and it can be edited or deleted.
pub fn opening(quote: &str) -> String {
    let mut text = String::new();
    let quote = quote.trim_end();
    if !quote.is_empty() {
        for line in quote.lines() {
            text.push_str(if line.is_empty() { ">" } else { "> " });
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
    }
    text
}

/// What pile keeps about a thread beside its note.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    /// The page it's about, relative to the pile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// The note, relative to the pile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// When it started (RFC 3339): the Threads tab lists newest first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    /// Where it sits in the page, as byte offsets of the page's text when last saved: the text
    /// it's about, or an empty range for a spot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[usize; 2]>,
    /// That text and a little either side, to find it again after edits made elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<Quote>,
    /// The text it was about is gone from the page.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub exact: String,
    pub prefix: String,
    pub suffix: String,
}

/// How much text either side of a thread's place is kept to find it again.
const CONTEXT: usize = 32;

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

/// Every thread about `page` (relative to the pile), newest first, with its id.
pub fn about(private: &Path, page: &str) -> Vec<(String, Meta)> {
    let Ok(entries) = std::fs::read_dir(private.join("threads")) else {
        return Vec::new();
    };
    let mut threads: Vec<(String, Meta)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let id = name.strip_suffix(".json")?.to_owned();
            let meta: Meta = serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok()?;
            (meta.about.as_deref() == Some(page)).then_some((id, meta))
        })
        .collect();
    threads.sort_by(|a, b| b.1.started.cmp(&a.1.started).then(b.0.cmp(&a.0)));
    threads
}

/// Forgets a thread: its place and what it's about. Its note is the caller's to keep or trash.
pub fn remove_meta(private: &Path, id: &str) -> io::Result<()> {
    match std::fs::remove_file(meta_path(private, id)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Where deleted thread notes and pages go: Finder's Trash (`~/.Trash`) unless set otherwise
/// (tests).
pub struct TrashDir(pub PathBuf);
impl gpui_kit::Global for TrashDir {}

pub fn trash_dir(cx: &gpui_kit::App) -> Option<PathBuf> {
    match cx.try_global::<TrashDir>() {
        Some(dir) => Some(dir.0.clone()),
        None => std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".Trash")),
    }
}

/// Moves `path` into the Trash folder `bin` under a free name (its own, or with ` 2`, ` 3` before
/// the extension, as Finder does), so it can be put back. Returns where it went; nothing moves if
/// it can't be done in one rename.
pub fn trash(path: &Path, bin: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(bin)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("no file name"))?;
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map_or(String::new(), |e| format!(".{e}"));
    let to = (1..)
        .map(|n| {
            let count = if n == 1 { String::new() } else { format!(" {n}") };
            // A name near the 255-byte limit loses the end of its stem to make room.
            let room = 255usize.saturating_sub(count.len() + extension.len());
            let stem = pile_core::save::truncate_bytes(name, room);
            bin.join(format!("{stem}{count}{extension}"))
        })
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .expect("some name is free");
    std::fs::rename(path, &to)?;
    Ok(to)
}

/// The text at `range` of `body` and up to `CONTEXT` bytes either side.
pub fn quote_at(body: &str, range: &Range<usize>) -> Quote {
    let mut start = range.start.saturating_sub(CONTEXT);
    while !body.is_char_boundary(start) {
        start += 1;
    }
    let mut end = (range.end + CONTEXT).min(body.len());
    while !body.is_char_boundary(end) {
        end -= 1;
    }
    Quote {
        exact: body[range.clone()].to_owned(),
        prefix: body[start..range.start].to_owned(),
        suffix: body[range.end..end].to_owned(),
    }
}

/// A thread's place after `from..to` was replaced by `inserted` bytes: it never grows at its
/// edges, grows or shrinks with changes inside it, becomes the replacement when exactly its text
/// is replaced, and is gone (`None`) when its text is deleted. A spot stays before text typed at
/// it.
pub fn map_place(
    place: &Range<usize>,
    from: usize,
    to: usize,
    inserted: usize,
) -> Option<Range<usize>> {
    let (s, e) = (place.start, place.end);
    let shift = |at: usize| at + inserted - (to - from);
    if s == e {
        return Some(match () {
            _ if to <= s && from < s => shift(s)..shift(s),
            _ if from >= s => s..s,
            // Deleted around it: where the deletion was.
            _ => from..from,
        });
    }
    Some(match () {
        _ if to <= s => shift(s)..shift(e),
        _ if from >= e => s..e,
        _ if from == s && to == e => {
            if inserted == 0 {
                return None;
            }
            s..s + inserted
        }
        _ if from <= s && to >= e => return None,
        // Over its start: what's left of it, with what replaced the start.
        _ if from < s => from..shift(e),
        // Over its end.
        _ if to > e => s..from + inserted,
        // Inside.
        _ => s..shift(e),
    })
}

/// Where a thread's quote is in `body` now: at `place` if it's still there, else the nearest
/// place it's found (with its context, for a spot). `None` when it's gone.
pub fn refind(body: &str, place: &Range<usize>, quote: &Quote) -> Option<Range<usize>> {
    let fits = |range: &Range<usize>| {
        range.end <= body.len()
            && body.is_char_boundary(range.start)
            && body.is_char_boundary(range.end)
    };
    if quote.exact.is_empty() {
        let at = place.start;
        if fits(&(at..at))
            && body[..at].ends_with(&quote.prefix)
            && body[at..].starts_with(&quote.suffix)
        {
            return Some(at..at);
        }
        let joined = format!("{}{}", quote.prefix, quote.suffix);
        if joined.is_empty() {
            let at = at.min(body.len());
            return Some(at..at);
        }
        return nearest(body, &joined, at).map(|i| i + quote.prefix.len()..i + quote.prefix.len());
    }
    if fits(place) && body[place.clone()] == quote.exact {
        return Some(place.clone());
    }
    nearest(body, &quote.exact, place.start).map(|i| i..i + quote.exact.len())
}

fn nearest(body: &str, needle: &str, near: usize) -> Option<usize> {
    body.match_indices(needle)
        .map(|(i, _)| i)
        .min_by_key(|i| i.abs_diff(near))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_named_for_when_it_started_and_opens_with_its_quote() {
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

        assert_eq!(opening("one\n\ntwo\n"), "> one\n>\n> two\n\n");
        assert_eq!(opening(""), "");
    }

    #[test]
    fn a_threads_place_follows_edits_as_the_plan_says() {
        let place = 10..15;
        // Edit before it: the same text, moved.
        assert_eq!(map_place(&place, 0, 0, 3), Some(13..18));
        assert_eq!(map_place(&place, 2, 5, 0), Some(7..12));
        // Change words inside it: it grows or shrinks.
        assert_eq!(map_place(&place, 12, 13, 4), Some(10..18));
        // Type at its start or end: unchanged, the new text outside.
        assert_eq!(map_place(&place, 10, 10, 2), Some(12..17));
        assert_eq!(map_place(&place, 15, 15, 2), Some(10..15));
        // Replace exactly its text: the replacement.
        assert_eq!(map_place(&place, 10, 15, 3), Some(10..13));
        // Delete it, or more around it: gone.
        assert_eq!(map_place(&place, 10, 15, 0), None);
        assert_eq!(map_place(&place, 8, 20, 1), None);
        // Over one edge: what's left of it.
        assert_eq!(map_place(&place, 8, 12, 0), Some(8..11));
        assert_eq!(map_place(&place, 13, 18, 1), Some(10..14));
        // A spot: moved by edits before it, stays before text typed at it.
        assert_eq!(map_place(&(5..5), 0, 0, 2), Some(7..7));
        assert_eq!(map_place(&(5..5), 5, 5, 2), Some(5..5));
        assert_eq!(map_place(&(5..5), 3, 8, 0), Some(3..3));
    }

    #[test]
    fn a_thread_is_found_again_by_its_quote() {
        let body = "Market: pears, then apples. Later, apples again.";
        let first = body.find("apples").unwrap();
        let quote = quote_at(body, &(first..first + 6));
        assert_eq!(quote.prefix, "Market: pears, then ");
        // Unchanged: where it was.
        assert_eq!(
            refind(body, &(first..first + 6), &quote),
            Some(first..first + 6)
        );
        // Edited elsewhere (in another app): the nearest "apples" to where it was.
        let edited = format!("Note. {body}");
        assert_eq!(
            refind(&edited, &(first..first + 6), &quote),
            Some(first + 6..first + 12)
        );
        // Gone.
        assert_eq!(refind("Market: pears.", &(first..first + 6), &quote), None);
        // A spot, by what's around it.
        let spot = body.find(" Later").unwrap();
        let around = quote_at(body, &(spot..spot));
        assert_eq!(
            refind(&edited, &(spot..spot), &around),
            Some(spot + 6..spot + 6)
        );
    }
}
