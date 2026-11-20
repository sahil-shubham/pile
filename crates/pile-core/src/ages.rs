//! When each part of a document last changed, and what changed it: rebuilt from the edit log and
//! kept current as you type. The page shows it at the end of the caret's line when you stop, as a
//! code editor shows blame.
//!
//! Ages are runs over the document's bytes. Bytes pile has no history for (a file's content when
//! pile first opened it, or after a damaged log) have no change and show nothing.

use std::ops::Range;

use jiff::{SignedDuration, Timestamp};

use crate::log::{Record, Src};

/// Adjacent runs from the same source this close together merge, so a long stretch of typing
/// stays a handful of runs. Labels are no finer than a minute, so nothing visible is lost.
const MERGE_WITHIN: SignedDuration = SignedDuration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: Timestamp,
    pub src: Src,
}

impl Change {
    /// "You, 3 days ago", relative to `now`.
    pub fn label(&self, now: Timestamp) -> String {
        let who = match self.src {
            Src::Key | Src::Paste | Src::Undo | Src::Redo | Src::Aid => "You",
            Src::Agent => "Agent",
            Src::Ext => "Outside pile",
            Src::Meta => "pile",
        };
        format!("{who}, {}", ago(self.at, now))
    }
}

/// "just now", "5 min ago", "3 h ago", "yesterday", "4 days ago", "2 months ago", "3 years ago".
pub fn ago(then: Timestamp, now: Timestamp) -> String {
    let secs = now.duration_since(then).as_secs().max(0);
    let (minutes, hours, days) = (secs / 60, secs / 3_600, secs / 86_400);
    match () {
        _ if minutes < 1 => "just now".to_owned(),
        _ if hours < 1 => format!("{minutes} min ago"),
        _ if days < 1 => format!("{hours} h ago"),
        _ if days < 2 => "yesterday".to_owned(),
        _ if days < 30 => format!("{days} days ago"),
        _ if days < 365 => plural(days / 30, "month"),
        _ => plural(days / 365, "year"),
    }
}

fn plural(n: i64, unit: &str) -> String {
    if n == 1 {
        format!("1 {unit} ago")
    } else {
        format!("{n} {unit}s ago")
    }
}

/// (length in bytes, last change), covering the document in order. Never a zero length.
type Run = (usize, Option<Change>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ages {
    runs: Vec<Run>,
    /// The sum of the runs' lengths.
    len: usize,
}

impl Ages {
    /// A document of `len` bytes with no known history.
    pub fn unknown(len: usize) -> Self {
        let mut ages = Ages::default();
        ages.replace(0..0, len, None);
        ages
    }

    /// Replays a document's records (`log::history`). `None` if an edit doesn't fit the text it
    /// applies to, so a damaged history never puts wrong ages on screen.
    pub fn from_history(records: &[Record]) -> Option<Ages> {
        let mut ages: Option<Ages> = None;
        for record in records {
            match record {
                Record::Snap { len, .. } => {
                    // A snapshot of the same text keeps what's known; anything else (a damaged
                    // stretch skipped) starts again from unknown.
                    if ages.as_ref().is_none_or(|a| a.len() != *len) {
                        ages = Some(Ages::unknown(*len));
                    }
                }
                Record::Edit { ops, .. } | Record::Merge { ops, .. } => {
                    let ages = ages.as_mut()?;
                    // Another writer's text has the age its writer gave it, which this writer's
                    // records don't hold: it has none here until ages read every writer.
                    let change = match record {
                        Record::Edit { src, .. } => {
                            record.timestamp().map(|at| Change { at, src: *src })
                        }
                        _ => None,
                    };
                    for op in ops {
                        if op.from > op.to || op.to > ages.len() {
                            return None;
                        }
                        ages.replace(op.from..op.to, op.text.len(), change);
                    }
                }
                Record::Save { .. }
                | Record::Open { .. }
                | Record::Close { .. }
                | Record::Move { .. } => {}
            }
        }
        ages
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Bytes `range` were replaced by `inserted` bytes, changed by `change`.
    pub fn replace(&mut self, range: Range<usize>, inserted: usize, change: Option<Change>) {
        let first = self.cut(range.start);
        let last = self.cut(range.end);
        let new = (inserted > 0).then_some((inserted, change));
        self.runs.splice(first..last, new);
        self.len = self.len - (range.end - range.start) + inserted;
        // Join the new run with its neighbours where they read the same.
        if new.is_some() {
            self.join(first + 1);
        }
        self.join(first);
    }

    /// The latest change to the bytes in `range`. An empty range (an empty line) asks about the
    /// byte at its start, the line break that made it.
    pub fn latest(&self, range: Range<usize>) -> Option<Change> {
        let range = if range.is_empty() {
            range.start..range.start + 1
        } else {
            range
        };
        let mut at = 0;
        let mut latest: Option<Change> = None;
        for (len, change) in &self.runs {
            let run = at..at + len;
            at += len;
            if run.end <= range.start {
                continue;
            }
            if run.start >= range.end {
                break;
            }
            if let Some(change) = change
                && latest.is_none_or(|l| change.at > l.at)
            {
                latest = Some(*change);
            }
        }
        latest
    }

    /// The earliest of the last changes to the bytes in `range`: how far back the writing there
    /// reaches. `None` for an empty range or bytes with no known history.
    pub fn earliest(&self, range: Range<usize>) -> Option<Change> {
        if range.is_empty() {
            return None;
        }
        let mut at = 0;
        let mut earliest: Option<Change> = None;
        for (len, change) in &self.runs {
            let run = at..at + len;
            at += len;
            if run.end <= range.start {
                continue;
            }
            if run.start >= range.end {
                break;
            }
            if let Some(change) = change
                && earliest.is_none_or(|e| change.at < e.at)
            {
                earliest = Some(*change);
            }
        }
        earliest
    }

    /// The byte ranges whose last change came from `src`, in order, neighbours joined.
    pub fn written_by(&self, src: Src) -> Vec<Range<usize>> {
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut at = 0;
        for (len, change) in &self.runs {
            if change.is_some_and(|c| c.src == src) {
                match ranges.last_mut() {
                    Some(last) if last.end == at => last.end += len,
                    _ => ranges.push(at..at + len),
                }
            }
            at += len;
        }
        ranges
    }

    /// Makes byte `at` the start of a run (splitting the run that straddles it) and returns that
    /// run's index (`runs.len()` at the end). Searches from the nearer end: typing happens mostly
    /// near the end of a document.
    fn cut(&mut self, at: usize) -> usize {
        let (index, start) = if at > self.len / 2 {
            let mut end = self.len;
            let mut i = self.runs.len();
            while i > 0 && end > at {
                i -= 1;
                end -= self.runs[i].0;
            }
            (i, end)
        } else {
            let mut start = 0;
            let mut i = 0;
            while i < self.runs.len() && start + self.runs[i].0 <= at {
                start += self.runs[i].0;
                i += 1;
            }
            (i, start)
        };
        if start == at || index == self.runs.len() {
            return index;
        }
        // `at` falls inside run `index`, which starts at `start`.
        let (len, change) = self.runs[index];
        self.runs[index].0 = at - start;
        self.runs.insert(index + 1, (start + len - at, change));
        index + 1
    }

    /// Merges run `i` into run `i - 1` when they read the same: no history for either, or the
    /// same source within `MERGE_WITHIN` (the later time is kept).
    fn join(&mut self, i: usize) {
        if i == 0 || i >= self.runs.len() {
            return;
        }
        let (len, b) = self.runs[i];
        let a = &mut self.runs[i - 1];
        let same = match (a.1, b) {
            (None, None) => true,
            (Some(x), Some(y)) => x.src == y.src && x.at.duration_until(y.at).abs() <= MERGE_WITHIN,
            _ => false,
        };
        if !same {
            return;
        }
        a.0 += len;
        if let (Some(x), Some(y)) = (a.1.as_mut(), b)
            && y.at > x.at
        {
            x.at = y.at;
        }
        self.runs.remove(i);
    }
}

#[cfg(test)]
mod tests {
    const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
    use super::*;
    use crate::log::{DocLog, history};
    use jiff::Zoned;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    fn change(t: &str, src: Src) -> Option<Change> {
        Some(Change {
            at: at(t).timestamp(),
            src,
        })
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn what_the_agent_wrote_is_found_even_after_edits_inside_it() {
        let mut ages = Ages::unknown(0);
        ages.replace(0..0, 4, change("2026-10-14T09:00:00[UTC]", Src::Key)); // "ask "
        ages.replace(4..4, 6, change("2026-10-14T09:00:01[UTC]", Src::Agent)); // "answer"
        ages.replace(10..10, 6, change("2026-10-14T09:00:02[UTC]", Src::Agent)); // " more."
        assert_eq!(ages.written_by(Src::Agent), [4..16]);
        // You change a word in the middle of the answer: the answer is now in two parts.
        ages.replace(6..8, 3, change("2026-10-14T09:01:00[UTC]", Src::Key));
        assert_eq!(ages.written_by(Src::Agent), [4..6, 9..17]);
        assert_eq!(ages.written_by(Src::Key), [0..4, 6..9]);
    }

    #[test]
    fn a_line_shows_its_latest_change_and_old_lines_keep_theirs() {
        let dir = tempfile::tempdir().unwrap();
        let (private, page) = (dir.path().join(".pile"), dir.path().join("p.md"));
        let monday = at("2026-10-05T09:00:00[Asia/Kolkata]");
        let (mut log, _) = DocLog::open(&private, W, "doc", &page, &monday).unwrap();
        log.record("first line\n", Src::Key, &monday, &monday)
            .unwrap();
        // Wednesday: a new line under it, then the agent changes a word in the first.
        let wed = at("2026-10-07T18:00:00[Asia/Kolkata]");
        log.record("first line\nsecond line\n", Src::Key, &wed, &wed)
            .unwrap();
        let wed_later = at("2026-10-07T18:30:00[Asia/Kolkata]");
        log.record(
            "first LINE\nsecond line\n",
            Src::Agent,
            &wed_later,
            &wed_later,
        )
        .unwrap();
        drop(log);

        let ages = Ages::from_history(&history(&private, W, "doc").unwrap()).unwrap();
        assert_eq!(ages.len(), "first LINE\nsecond line\n".len());
        assert_eq!(
            ages.latest(0..10),
            change("2026-10-07T18:30:00[Asia/Kolkata]", Src::Agent)
        );
        assert_eq!(
            ages.latest(11..22),
            change("2026-10-07T18:00:00[Asia/Kolkata]", Src::Key)
        );
        // "first" alone was typed on Monday and never touched again.
        assert_eq!(
            ages.latest(0..5),
            change("2026-10-05T09:00:00[Asia/Kolkata]", Src::Key)
        );
    }

    #[test]
    fn text_from_before_pile_has_no_age() {
        let dir = tempfile::tempdir().unwrap();
        let (private, page) = (dir.path().join(".pile"), dir.path().join("p.md"));
        std::fs::write(&page, "theirs\n").unwrap();
        let t = at("2026-10-05T09:00:00[Asia/Kolkata]");
        let (mut log, _) = DocLog::open(&private, W, "doc", &page, &t).unwrap();
        log.record("theirs\nmine\n", Src::Key, &t, &t).unwrap();
        drop(log);

        let ages = Ages::from_history(&history(&private, W, "doc").unwrap()).unwrap();
        assert_eq!(ages.latest(0..6), None);
        assert_eq!(
            ages.latest(7..11),
            change("2026-10-05T09:00:00[Asia/Kolkata]", Src::Key)
        );
    }

    #[test]
    fn an_empty_line_is_as_old_as_its_line_break() {
        let t1 = change("2026-10-05T09:00:00Z[UTC]", Src::Meta);
        let t2 = change("2026-10-06T09:00:00Z[UTC]", Src::Key);
        let mut ages = Ages::unknown(0);
        ages.replace(0..0, 4, t1); // "---\n"
        ages.replace(4..4, 3, t2); // "a\n\n" typed a day later
        assert_eq!(ages.latest(6..6), t2, "the empty last line");
        assert_eq!(ages.latest(0..1), t1);
        assert_eq!(ages.latest(7..7), None, "past the end");
    }

    #[test]
    fn typing_in_one_minute_stays_one_run() {
        let mut ages = Ages::unknown(0);
        for i in 0..100 {
            let t = jiff::Timestamp::from_second(1_000_000 + i / 10).unwrap();
            ages.replace(
                i as usize..i as usize,
                1,
                Some(Change {
                    at: t,
                    src: Src::Key,
                }),
            );
        }
        assert_eq!(ages.runs.len(), 1);
        assert_eq!(ages.len(), 100);
    }

    /// Random edits anywhere in a document agree with the obvious model: one change per byte.
    #[test]
    fn runs_agree_with_a_change_per_byte() {
        let mut seed: u64 = 0x5eed;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n.max(1)
        };
        let mut ages = Ages::unknown(40);
        let mut model: Vec<Option<Change>> = vec![None; 40];
        for step in 0..2_000 {
            // Changes far enough apart that runs never merge across them.
            let change = (step % 7 != 0).then(|| Change {
                at: jiff::Timestamp::from_second(1_000_000 + step as i64 * 120).unwrap(),
                src: if step % 2 == 0 { Src::Key } else { Src::Agent },
            });
            let len = model.len();
            let from = next(len + 1);
            let to = from + next(len - from + 1).min(8);
            let inserted = next(6);
            ages.replace(from..to, inserted, change);
            model.splice(from..to, std::iter::repeat_n(change, inserted));
            assert_eq!(ages.len(), model.len(), "step {step}");
            let a = next(model.len() + 1);
            let b = a + next(model.len() - a + 1);
            let range = if a == b {
                a..(a + 1).min(model.len())
            } else {
                a..b
            };
            let expected = model[range].iter().flatten().max_by_key(|c| c.at).copied();
            assert_eq!(ages.latest(a..b), expected, "step {step}, {a}..{b}");
        }
    }

    #[test]
    fn labels_read_like_a_person_would_say_them() {
        let now = at("2026-10-12T12:00:00Z[UTC]").timestamp();
        let before = |secs: i64| now - SignedDuration::from_secs(secs);
        assert_eq!(ago(before(20), now), "just now");
        assert_eq!(ago(before(5 * 60), now), "5 min ago");
        assert_eq!(ago(before(3 * 3_600), now), "3 h ago");
        assert_eq!(ago(before(30 * 3_600), now), "yesterday");
        assert_eq!(ago(before(4 * 86_400), now), "4 days ago");
        assert_eq!(ago(before(40 * 86_400), now), "1 month ago");
        assert_eq!(ago(before(800 * 86_400), now), "2 years ago");
        let agent = Change {
            at: before(120),
            src: Src::Agent,
        };
        assert_eq!(agent.label(now), "Agent, 2 min ago");
    }
}
