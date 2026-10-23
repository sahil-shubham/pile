//! `Text`: the document's bytes, as an immutable rope with O(1) clone (D2).
//!
//! A private newtype over ropey 2, so the beta is confined to this module. Positions are UTF-8 byte offsets
//! (I3). Lines end at LF, CR or CRLF, CommonMark's definition; nothing is ever normalised (I1).

use std::fmt;
use std::ops::Range;

use ropey::{LineType, Rope};

const LINES: LineType = LineType::LF_CR;

/// The document's bytes. Cloning is O(1); edits return a new `Text` and leave the old one intact.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Text(Rope);

/// One line of a [`Text`]: `from..to` is its content, `to..next` its line break (empty on the last line).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// Zero-based line number.
    pub number: usize,
    pub from: usize,
    pub to: usize,
    /// Start of the next line, or the document's length on the last line.
    pub next: usize,
}

impl Line {
    pub fn range(&self) -> Range<usize> {
        self.from..self.to
    }

    pub fn break_len(&self) -> usize {
        self.next - self.to
    }
}

impl Text {
    pub fn new() -> Self {
        Self(Rope::new())
    }

    /// Whole-string construction (D2: not the chunked builder).
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(text: &str) -> Self {
        Self(Rope::from_str(text))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.len() == 0
    }

    /// True when both are the same rope instance (an O(1) "nothing changed" check).
    pub fn ptr_eq(&self, other: &Text) -> bool {
        ropey::extra::esoterica::ropes_are_instances(&self.0, &other.0)
    }

    pub fn is_char_boundary(&self, pos: usize) -> bool {
        pos <= self.len() && self.0.is_char_boundary(pos)
    }

    pub fn floor_char_boundary(&self, pos: usize) -> usize {
        self.0.floor_char_boundary(pos.min(self.len()))
    }

    pub fn ceil_char_boundary(&self, pos: usize) -> usize {
        self.0.ceil_char_boundary(pos.min(self.len()))
    }

    pub fn byte(&self, pos: usize) -> u8 {
        self.0.byte(pos)
    }

    /// The char starting at `pos`, which must be a char boundary below `len()`.
    pub fn char_at(&self, pos: usize) -> char {
        self.0.char(pos)
    }

    /// The char ending at `pos`, if any.
    pub fn char_before(&self, pos: usize) -> Option<char> {
        if pos == 0 {
            return None;
        }
        Some(self.0.char(self.0.floor_char_boundary(pos - 1)))
    }

    /// A copy of `range`, sharing the rope's nodes where it can.
    pub fn slice(&self, range: Range<usize>) -> Text {
        self.check_range(&range);
        let slice = self.0.slice(range);
        Text(ropey::extra::esoterica::disconnect_slice(slice).unwrap_or_else(|| Rope::from(slice)))
    }

    pub fn slice_to_string(&self, range: Range<usize>) -> String {
        self.check_range(&range);
        String::from(self.0.slice(range))
    }

    /// The rope's chunks, in order. Their boundaries are arbitrary (always char boundaries).
    pub fn chunks(&self) -> impl Iterator<Item = &str> + '_ {
        self.0.chunks()
    }

    /// The chunks covering `range`, trimmed to it.
    pub fn chunks_in(&self, range: Range<usize>) -> impl Iterator<Item = &str> + '_ {
        self.check_range(&range);
        self.0.slice(range).chunks()
    }

    /// `self` with `range` replaced by `insert`. Bytes outside `range` are untouched.
    pub fn replace(&self, range: Range<usize>, insert: &Text) -> Text {
        self.check_range(&range);
        let mut rope = self.0.clone();
        if !range.is_empty() {
            rope.remove(range.clone());
        }
        let mut at = range.start;
        for chunk in insert.chunks() {
            rope.insert(at, chunk);
            at += chunk.len();
        }
        Text(rope)
    }

    /// `self` followed by `other`.
    pub fn append(&self, other: &Text) -> Text {
        if other.is_empty() {
            return self.clone();
        }
        if self.is_empty() {
            return other.clone();
        }
        self.replace(self.len()..self.len(), other)
    }

    /// Number of lines: line breaks plus one, so an empty text has one line.
    pub fn line_count(&self) -> usize {
        self.0.len_lines(LINES)
    }

    /// The line containing `pos`. A position between a CR and its LF belongs to the CR's line.
    pub fn line_of(&self, pos: usize) -> usize {
        assert!(pos <= self.len(), "position {pos} past the end of a text of length {}", self.len());
        self.0.byte_to_line_idx(pos, LINES)
    }

    /// Line `number` (zero-based), queried on the rope so a CRLF is never split (D2).
    pub fn line(&self, number: usize) -> Line {
        let count = self.line_count();
        assert!(number < count, "line {number} out of range for a text of {count} lines");
        let from = self.0.line_to_byte_idx(number, LINES);
        let next = if number + 1 < count { self.0.line_to_byte_idx(number + 1, LINES) } else { self.len() };
        let to = if next > from && number + 1 < count {
            match self.0.byte(next - 1) {
                b'\n' if next - 1 > from && self.0.byte(next - 2) == b'\r' => next - 2,
                _ => next - 1,
            }
        } else {
            next
        };
        Line { number, from, to, next }
    }

    /// The line containing `pos`.
    pub fn line_at(&self, pos: usize) -> Line {
        self.line(self.line_of(pos))
    }

    pub fn byte_to_utf16(&self, pos: usize) -> usize {
        self.0.byte_to_utf16_idx(pos)
    }

    /// The byte offset of a UTF-16 offset. One inside a surrogate pair maps to the start of its char.
    pub fn utf16_to_byte(&self, utf16: usize) -> usize {
        self.0.utf16_to_byte_idx(utf16)
    }

    pub fn len_utf16(&self) -> usize {
        self.0.len_utf16()
    }

    fn check_range(&self, range: &Range<usize>) {
        assert!(
            range.start <= range.end && range.end <= self.len(),
            "range {range:?} out of bounds for a text of length {}",
            self.len()
        );
        assert!(
            self.0.is_char_boundary(range.start) && self.0.is_char_boundary(range.end),
            "range {range:?} is not on char boundaries"
        );
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Text::from_str(text)
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Text::from_str(&text)
    }
}

impl fmt::Display for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for chunk in self.chunks() {
            f.write_str(chunk)?;
        }
        Ok(())
    }
}

impl fmt::Debug for Text {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_string(), f)
    }
}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// CommonMark's lines, computed directly on a string.
    fn reference_lines(s: &str) -> Vec<Line> {
        let b = s.as_bytes();
        let mut lines = Vec::new();
        let (mut from, mut i) = (0, 0);
        while i < b.len() {
            let brk = match b[i] {
                b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
                b'\r' | b'\n' => 1,
                _ => 0,
            };
            if brk > 0 {
                lines.push(Line { number: lines.len(), from, to: i, next: i + brk });
                i += brk;
                from = i;
            } else {
                i += 1;
            }
        }
        lines.push(Line { number: lines.len(), from, to: b.len(), next: b.len() });
        lines
    }

    fn check_lines(s: &str) {
        let text = Text::from_str(s);
        let expected = reference_lines(s);
        assert_eq!(text.line_count(), expected.len(), "line count of {s:?}");
        for line in &expected {
            assert_eq!(text.line(line.number), *line, "line {} of {s:?}", line.number);
            for pos in line.from..line.next {
                if s.is_char_boundary(pos) {
                    assert_eq!(text.line_of(pos), line.number, "line_of({pos}) in {s:?}");
                }
            }
        }
        assert_eq!(text.line_of(s.len()), expected.len() - 1);
    }

    #[test]
    fn lines_end_at_lf_cr_and_crlf() {
        for s in ["", "a", "\n", "\r", "\r\n", "a\nb", "a\rb", "a\r\nb", "a\n", "a\r\n\r\n", "\n\r", "\r\r\n\n", "é\r\nü\rx"] {
            check_lines(s);
        }
    }

    #[test]
    fn unicode_line_separators_are_not_breaks() {
        let text = Text::from_str("a\u{2028}b\u{85}c\u{0B}d");
        assert_eq!(text.line_count(), 1);
    }

    #[test]
    fn crlf_split_by_an_edit_becomes_two_breaks_and_rejoins() {
        let text = Text::from_str("a\r\nb");
        let split = text.replace(2..2, &Text::from_str("x"));
        assert_eq!(split, "a\rx\nb");
        assert_eq!(split.line_count(), 3);
        let joined = split.replace(2..3, &Text::new());
        assert_eq!(joined, "a\r\nb");
        assert_eq!(joined.line_count(), 2);
        assert_eq!(joined.line(0), Line { number: 0, from: 0, to: 1, next: 3 });
    }

    #[test]
    fn replace_keeps_other_bytes_and_the_original() {
        let text = Text::from_str("one\r\ntwo\n");
        let edited = text.replace(5..8, &Text::from_str("2"));
        assert_eq!(edited, "one\r\n2\n");
        assert_eq!(text, "one\r\ntwo\n");
        assert!(!edited.ptr_eq(&text));
        assert!(text.clone().ptr_eq(&text));
    }

    #[test]
    fn slices_and_utf16() {
        let text = Text::from_str("a😀é\r\nb");
        assert_eq!(text.slice(1..5), "😀");
        assert_eq!(text.slice_to_string(5..7), "é");
        assert_eq!(text.byte_to_utf16(5), 3);
        assert_eq!(text.utf16_to_byte(3), 5);
        assert_eq!(text.utf16_to_byte(2), 1, "inside a surrogate pair maps to the char's start");
        assert_eq!(text.char_before(5), Some('😀'));
        assert_eq!(text.char_before(0), None);
        assert!(!text.is_char_boundary(2));
        assert!(!text.is_char_boundary(100));
        assert_eq!(text.floor_char_boundary(3), 1);
        assert_eq!(text.ceil_char_boundary(3), 5);
    }

    #[test]
    #[should_panic(expected = "not on char boundaries")]
    fn slicing_inside_a_char_panics() {
        Text::from_str("é").slice(0..1);
    }

    fn text_strategy() -> impl Strategy<Value = String> {
        proptest::collection::vec(prop_oneof!["a", "é", "😀", "\n", "\r", "\r\n", " "], 0..200)
            .prop_map(|parts| parts.concat())
    }

    proptest! {
        #![proptest_config(crate::proptest_config(2000))]

        #[test]
        fn lines_match_commonmark(s in text_strategy()) {
            check_lines(&s);
        }

        #[test]
        fn edits_match_string_edits(s in text_strategy(), ins in text_strategy(), a in 0usize..400, b in 0usize..400) {
            let text = Text::from_str(&s);
            let mut from = a.min(s.len());
            let mut to = b.min(s.len());
            if from > to { std::mem::swap(&mut from, &mut to); }
            while !s.is_char_boundary(from) { from -= 1; }
            while !s.is_char_boundary(to) { to += 1; }
            let edited = text.replace(from..to, &Text::from_str(&ins));
            let expected = format!("{}{}{}", &s[..from], ins, &s[to..]);
            prop_assert_eq!(edited.to_string(), expected.clone());
            prop_assert_eq!(text.to_string(), s.clone());
            check_lines(&expected);
            prop_assert_eq!(text.slice(from..to).to_string(), &s[from..to]);
            let tail = text.slice(from..s.len());
            prop_assert_eq!(tail.append(&Text::from_str(&ins)).to_string(), format!("{}{}", &s[from..], ins));
        }
    }
}
