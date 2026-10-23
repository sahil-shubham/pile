//! Graphemes and words within one line (D14). Extended grapheme clusters come from `unicode-segmentation` run
//! on a line's contiguous text, never the chunked cursor (its open bugs, `infra.md` §2.2).

use std::ops::Range;

use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

/// The grapheme boundary after `at` in `line` (`at` itself at the end).
pub fn next_grapheme(line: &str, at: usize) -> usize {
    line.get(at..).and_then(|rest| rest.graphemes(true).next()).map_or(at, |g| at + g.len())
}

/// The grapheme boundary before `at` in `line` (0 at the start).
pub fn prev_grapheme(line: &str, at: usize) -> usize {
    line.get(..at).and_then(|before| before.graphemes(true).next_back()).map_or(0, |g| at - g.len())
}

/// Where words are, in one line of text. Two granularities, because AppKit has two: ⌥→/⌥← stop at motion
/// boundaries; double-click and ⌥⌫ use the finer selection segments (北京大学 is one word to move over, two to
/// select). The default is UAX #29 with AppKit's skip-separators rule, which matched AppKit for Latin, Markdown
/// punctuation, Hebrew, Devanagari and emoji (`infra.md` §2.2); a platform segmenter replaces it for CJK and Thai.
pub trait WordBreaker: Send + Sync {
    /// The line cut into segments (words, single punctuation, whitespace runs), as start offsets, ascending, with
    /// the line's length last. Used for motion.
    fn motion_segments(&self, line: &str) -> Vec<Range<usize>>;
    /// The same for selection and deletion.
    fn selection_segments(&self, line: &str) -> Vec<Range<usize>> {
        self.motion_segments(line)
    }
}

/// UAX #29 word boundaries.
#[derive(Clone, Copy, Debug, Default)]
pub struct Uax29;

impl WordBreaker for Uax29 {
    fn motion_segments(&self, line: &str) -> Vec<Range<usize>> {
        line.split_word_bound_indices().map(|(i, s)| i..i + s.len()).collect()
    }
}

/// A segment ⌥→ and ⌥← stop at: one with a letter or a digit in it (`unicode_words`' test).
pub fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// A segment ⌥⌫ deletes as a unit: anything but whitespace and punctuation (ASCII's, and Unicode's general
/// category P), so emoji and flags are units too.
pub fn is_deletable_word(segment: &str) -> bool {
    segment
        .chars()
        .any(|c| !c.is_whitespace() && !c.is_ascii_punctuation() && c.general_category_group() != GeneralCategoryGroup::Punctuation)
}

/// ⌥→: the end of the first word whose end is after `at`, skipping separators before it. `None` when no word
/// remains in the line.
pub fn next_word_end(breaker: &dyn WordBreaker, line: &str, at: usize) -> Option<usize> {
    breaker.motion_segments(line).into_iter().find(|s| s.end > at && is_word(&line[s.clone()])).map(|s| s.end)
}

/// ⌥←: the start of the last word whose start is before `at`.
pub fn prev_word_start(breaker: &dyn WordBreaker, line: &str, at: usize) -> Option<usize> {
    breaker.motion_segments(line).into_iter().rev().find(|s| s.start < at && is_word(&line[s.clone()])).map(|s| s.start)
}

/// ⌥⌫'s target: back over separators, then over one word (selection segments). `None` when nothing but
/// separators precede `at` in the line (then the separators alone go, or the line break).
pub fn delete_word_start(breaker: &dyn WordBreaker, line: &str, at: usize) -> usize {
    let segments = breaker.selection_segments(line);
    let mut target = at;
    for s in segments.iter().rev().filter(|s| s.start < at) {
        let seg = &line[s.start..s.end.min(at)];
        target = s.start;
        if is_deletable_word(seg) {
            break;
        }
    }
    target
}

/// ⌥⌦'s target: over separators, then one word.
pub fn delete_word_end(breaker: &dyn WordBreaker, line: &str, at: usize) -> usize {
    let segments = breaker.selection_segments(line);
    let mut target = at;
    for s in segments.iter().filter(|s| s.end > at) {
        let seg = &line[s.start.max(at)..s.end];
        target = s.end;
        if is_deletable_word(seg) {
            break;
        }
    }
    target
}

/// The selection segment holding the character on `forward`'s side of `at` (double-click).
pub fn segment_at(breaker: &dyn WordBreaker, line: &str, at: usize, forward: bool) -> Range<usize> {
    let segments = breaker.selection_segments(line);
    let probe = if forward { at } else { at.saturating_sub(1) };
    segments.into_iter().find(|s| s.start <= probe && probe < s.end).unwrap_or(at..at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces ⌥⌫ removes, from the end of `line` back to its start.
    fn deletions(line: &str) -> Vec<String> {
        let mut at = line.len();
        let mut out = Vec::new();
        while at > 0 {
            let to = delete_word_start(&Uax29, line, at);
            out.push(line[to..at].to_string());
            at = to;
        }
        out
    }

    /// Where ⌥→ stops, from the start.
    fn stops(line: &str) -> Vec<usize> {
        let mut at = 0;
        let mut out = Vec::new();
        while let Some(end) = next_word_end(&Uax29, line, at) {
            out.push(end);
            at = end;
        }
        out
    }

    #[test]
    fn option_backspace_takes_trailing_punctuation_and_space_with_the_word() {
        // AppKit, `infra.md` §2.2.
        assert_eq!(deletions("Hello, world! It's e.g. foo_bar"), ["foo_bar", "e.g. ", "It's ", "world! ", "Hello, "]);
        assert_eq!(deletions("a é 👨\u{200d}👩\u{200d}👧 🇯🇵🇺🇸"), ["🇺🇸", "🇯🇵", "👨\u{200d}👩\u{200d}👧 ", "é ", "a "]);
    }

    #[test]
    fn option_arrow_stops_at_word_ends() {
        let line = "Hello, world! It's e.g. foo_bar 3.14 well-known";
        let ends: Vec<&str> = stops(line).iter().map(|&e| &line[..e]).collect();
        assert_eq!(ends.last().copied(), Some(line));
        assert_eq!(&line[..stops(line)[0]], "Hello");
        assert!(ends.contains(&"Hello, world! It's"), "It's is one word");
        assert!(ends.contains(&"Hello, world! It's e.g"), "e.g is one word");
        assert!(ends.contains(&"Hello, world! It's e.g. foo_bar 3.14 well"), "well-known splits");
        assert_eq!(prev_word_start(&Uax29, line, line.len()), Some(line.len() - "known".len()));
    }

    #[test]
    fn double_click_selects_one_segment() {
        let line = "**bold** it's";
        assert_eq!(segment_at(&Uax29, line, 0, true), 0..1, "punctuation isn't grouped");
        assert_eq!(&line[segment_at(&Uax29, line, 3, true)], "bold");
        assert_eq!(&line[segment_at(&Uax29, line, 10, true)], "it's");
        assert_eq!(&line[segment_at(&Uax29, line, 8, true)], " ");
    }

    #[test]
    fn graphemes() {
        let line = "e\u{301}👍🏽a";
        assert_eq!(next_grapheme(line, 0), 3);
        assert_eq!(next_grapheme(line, 3), 11);
        assert_eq!(prev_grapheme(line, 11), 3);
        assert_eq!(prev_grapheme(line, 0), 0);
        assert_eq!(next_grapheme(line, line.len()), line.len());
    }
}
