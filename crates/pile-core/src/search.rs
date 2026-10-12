//! Text search across a folder (`Space /`, ⌘⇧F): ripgrep's searcher over the files quick open
//! lists (`files::walk`), most recently modified first. Nothing is held: files are read one at a
//! time and each matching line goes to the caller as it's found. The query is plain text,
//! case-insensitive unless it has a capital (smart case). Binary files (images) are skipped.

use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use grep_matcher::Matcher;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkMatch};

use crate::files::walk;

/// The most of a matching line kept, in bytes; longer lines keep a window around the match.
pub const MAX_LINE: usize = 240;
/// Context kept before the first match when a long line is cut.
const LEAD: usize = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// Relative to the searched folder.
    pub rel: PathBuf,
    /// 1-based.
    pub line: usize,
    /// The line (or a window of it, starting with `…`), without its line break.
    pub text: String,
    /// Byte ranges of the matches in `text`.
    pub matches: Vec<Range<usize>>,
}

/// Searches up to `max_files` files under `root` for `query`, handing each matching line to
/// `found` until it returns false, `stop` is set, or the files run out.
pub fn search(
    root: &Path,
    query: &str,
    max_files: usize,
    stop: &AtomicBool,
    mut found: impl FnMut(Hit) -> bool,
) {
    let Some(matcher) = matcher(query) else {
        return;
    };
    let mut files = walk(root, max_files);
    files.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.path.cmp(&b.path))
    });
    let mut searcher = SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(b'\0'))
        .line_number(true)
        .build();
    for file in files {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let path = root.join(&file.path);
        let mut sink = Lines {
            matcher: &matcher,
            path: &path,
            rel: &file.path,
            stop,
            found: &mut found,
            done: false,
        };
        // An unreadable file is skipped like a binary one.
        let _ = searcher.search_path(&matcher, &path, &mut sink);
        if sink.done {
            return;
        }
    }
}

/// Plain text, smart case. `None` for a blank query.
fn matcher(query: &str) -> Option<RegexMatcher> {
    if query.trim().is_empty() {
        return None;
    }
    RegexMatcherBuilder::new()
        .case_smart(true)
        .fixed_strings(true)
        .line_terminator(Some(b'\n'))
        .build(query)
        .ok()
}

struct Lines<'a, F> {
    matcher: &'a RegexMatcher,
    path: &'a Path,
    rel: &'a Path,
    stop: &'a AtomicBool,
    found: &'a mut F,
    /// The caller has enough, or the search was stopped.
    done: bool,
}

impl<F: FnMut(Hit) -> bool> Sink for Lines<'_, F> {
    type Error = io::Error;

    fn matched(&mut self, _: &Searcher, m: &SinkMatch<'_>) -> Result<bool, io::Error> {
        if self.stop.load(Ordering::Relaxed) {
            self.done = true;
            return Ok(false);
        }
        let line = String::from_utf8_lossy(m.bytes());
        let line = line.trim_end_matches(['\n', '\r']);
        let mut matches = Vec::new();
        let _ = self.matcher.find_iter(line.as_bytes(), |found| {
            matches.push(found.start()..found.end());
            true
        });
        let (text, matches) = clip(line, matches);
        let hit = Hit {
            path: self.path.to_path_buf(),
            rel: self.rel.to_path_buf(),
            line: m.line_number().map_or(0, |n| n as usize),
            text,
            matches,
        };
        if !(self.found)(hit) {
            self.done = true;
            return Ok(false);
        }
        Ok(true)
    }
}

/// Keeps at most `MAX_LINE` bytes of `line`: from the start if the first match fits, else from a
/// little before the first match, marked with `…`. Matches are moved and cut to fit.
fn clip(line: &str, matches: Vec<Range<usize>>) -> (String, Vec<Range<usize>>) {
    if line.len() <= MAX_LINE {
        return (line.to_owned(), matches);
    }
    let first = matches.first().map_or(0..0, Range::clone);
    let (start, lead) = if first.end < MAX_LINE {
        (0, "")
    } else {
        (floor(line, first.start.saturating_sub(LEAD)), "…")
    };
    let end = floor(line, (start + MAX_LINE - lead.len()).min(line.len()));
    let shift = |at: usize| at - start + lead.len();
    let matches = matches
        .into_iter()
        .filter(|m| m.start >= start && m.start < end)
        .map(|m| shift(m.start)..shift(m.end.min(end)))
        .collect();
    (format!("{lead}{}", &line[start..end]), matches)
}

fn floor(text: &str, mut at: usize) -> usize {
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn touch(path: &Path, text: &[u8], age_days: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let at = SystemTime::now() - Duration::from_secs(age_days * 86_400);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    fn all(root: &Path, query: &str) -> Vec<(String, usize, String, Vec<Range<usize>>)> {
        let mut out = Vec::new();
        search(root, query, 1000, &AtomicBool::new(false), |hit| {
            out.push((
                hit.rel.display().to_string(),
                hit.line,
                hit.text,
                hit.matches,
            ));
            true
        });
        out
    }

    #[test]
    fn newest_files_first_smart_case_binaries_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        touch(&root.join("days/2025-01-01.md"), b"Call the bank\n", 300);
        touch(
            &root.join("days/2026-10-12.md"),
            b"one\nbank holiday, BANK\n",
            0,
        );
        touch(&root.join("assets/x.png"), b"bank\0\x89PNG", 1);
        touch(&root.join(".pile/log"), b"bank", 0);

        assert_eq!(
            all(root, "bank"),
            [
                (
                    "days/2026-10-12.md".into(),
                    2,
                    "bank holiday, BANK".into(),
                    vec![0..4, 14..18]
                ),
                (
                    "days/2025-01-01.md".into(),
                    1,
                    "Call the bank".into(),
                    vec![9..13]
                ),
            ]
        );
        // A capital makes it exact.
        assert_eq!(all(root, "BANK").len(), 1);
        assert!(all(root, "  ").is_empty());
        // Plain text, not a pattern.
        assert!(all(root, "b.nk").is_empty());
    }

    #[test]
    fn stops_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..20 {
            touch(&dir.path().join(format!("{i}.md")), b"x\nx\n", i);
        }
        let mut seen = 0;
        search(dir.path(), "x", 1000, &AtomicBool::new(false), |_| {
            seen += 1;
            seen < 5
        });
        assert_eq!(seen, 5);
        let stop = AtomicBool::new(true);
        search(dir.path(), "x", 1000, &stop, |_| panic!("stopped"));
    }

    #[test]
    fn a_long_line_keeps_a_window_around_the_match() {
        let line = format!("{}needle{}", "é".repeat(200), "z".repeat(100));
        let start = line.find("needle").unwrap();
        let (text, matches) = clip(&line, vec![start..start + 6]);
        assert!(text.starts_with('…') && text.len() <= MAX_LINE);
        assert_eq!(&text[matches[0].clone()], "needle");
        let (text, matches) = clip("short needle", vec![6..12]);
        assert_eq!((text.as_str(), matches), ("short needle", vec![6..12]));
    }
}
