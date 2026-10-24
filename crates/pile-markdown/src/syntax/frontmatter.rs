//! YAML frontmatter, recognised only at byte 0 (D7), or right after a UTF-8 byte order mark there (the mark stays
//! in the document, I1): a `---` line, then a closing `---` or `...` line.
//! pulldown-cmark's own option fires at any block start and scans ahead to the end of the document, so a
//! document with two thematic breaks around a paragraph would read as metadata (pile `72628f7`).

use std::ops::Range;

use crate::text::Text;

/// Where the frontmatter is: its opening and closing lines, line breaks excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Frontmatter {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Frontmatter {
    /// The end of the closing line, before its line break.
    pub fn end(&self) -> usize {
        self.close.end
    }
}

fn line_is(doc: &Text, number: usize, any: &[&str]) -> Option<Range<usize>> {
    let line = doc.line(number);
    let text = doc.slice_to_string(line.range());
    any.contains(&text.trim_end_matches([' ', '\t'])).then(|| line.range())
}

/// The frontmatter at the start of `doc`, if it has one.
pub(crate) fn scan(doc: &Text) -> Option<Frontmatter> {
    let open = opening(doc)?;
    (1..doc.line_count()).find_map(|n| line_is(doc, n, &["---", "..."])).map(|close| Frontmatter { open, close })
}

/// Whether the first line is an opening `---`, so a closing line typed anywhere below would make frontmatter.
pub(crate) fn opens(doc: &Text) -> bool {
    opening(doc).is_some()
}

/// The opening `---` line, after a byte order mark if the document starts with one.
fn opening(doc: &Text) -> Option<Range<usize>> {
    let bom = if doc.len() >= 3 && (doc.byte(0), doc.byte(1), doc.byte(2)) == (0xEF, 0xBB, 0xBF) { 3 } else { 0 };
    if doc.len() <= bom || doc.byte(bom) != b'-' {
        return None;
    }
    let line = doc.line(0);
    let open = line.from + bom..line.to;
    (doc.slice_to_string(open.clone()).trim_end_matches([' ', '\t']) == "---").then_some(open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fm(text: &str) -> Option<(String, String)> {
        let doc = Text::from_str(text);
        scan(&doc).map(|f| (doc.slice_to_string(f.open), doc.slice_to_string(f.close)))
    }

    #[test]
    fn only_at_the_start_and_only_when_closed() {
        assert_eq!(fm("---\nk: v\n---\nbody"), Some(("---".into(), "---".into())));
        assert_eq!(fm("---\r\nk: v\r\n...\r\n"), Some(("---".into(), "...".into())));
        assert_eq!(fm("--- \nk: v\n---  \n"), Some(("--- ".into(), "---  ".into())));
        assert_eq!(fm("---\nno close\n"), None);
        assert_eq!(fm("a\n\n---\ntext\n\nmore\n---\n"), None);
        assert_eq!(fm("----\nx\n---\n"), None);
        assert_eq!(fm(""), None);
        assert_eq!(fm("---"), None);
    }

    #[test]
    fn a_byte_order_mark_stays_before_the_opening_line() {
        assert_eq!(fm("\u{feff}---\nk: v\n---\n"), Some(("---".into(), "---".into())));
        assert_eq!(scan(&Text::from_str("\u{feff}---\n---\n")).map(|f| f.open), Some(3..6));
        assert_eq!(fm("\u{feff}\u{feff}---\n---\n"), None);
        assert_eq!(fm("\u{feff}"), None);
    }

    #[test]
    fn an_empty_frontmatter_closes_on_the_next_line() {
        assert_eq!(fm("---\n---\n# h"), Some(("---".into(), "---".into())));
    }
}
