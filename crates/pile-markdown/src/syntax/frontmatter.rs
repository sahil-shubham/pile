//! YAML frontmatter, recognised only at byte 0 (D7): a `---` line, then a closing `---` or `...` line.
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
    if !opens(doc) {
        return None;
    }
    let open = line_is(doc, 0, &["---"])?;
    (1..doc.line_count()).find_map(|n| line_is(doc, n, &["---", "..."])).map(|close| Frontmatter { open, close })
}

/// Whether the first line is an opening `---`, so a closing line typed anywhere below would make frontmatter.
pub(crate) fn opens(doc: &Text) -> bool {
    !doc.is_empty() && doc.byte(0) == b'-' && line_is(doc, 0, &["---"]).is_some()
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
    fn an_empty_frontmatter_closes_on_the_next_line() {
        assert_eq!(fm("---\n---\n# h"), Some(("---".into(), "---".into())));
    }
}
