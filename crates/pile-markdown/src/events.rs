//! pile's parse of a whole note as a stream of events, for readers that render it at once (pile-share's pages,
//! `docs/research/sharing.md`): the vendored parser with exactly the options the editor's syntax parses with
//! (`syntax::parser_options`), so a shared page reads every construct (bare markers, lone dashes, `==highlights==`,
//! wiki links, GFM autolinks, math) as the page does. The editor's own extras that sit on top of the parse (the
//! inline HTML subset, emails written bare) are in the [`Syntax`](crate::syntax::Syntax)'s spans.

use std::ops::Range;

use crate::text::Text;

pub use crate::pulldown::{
    Alignment, BlockQuoteKind, CodeBlockKind, CowStr, Event, HeadingLevel, LinkType, Tag, TagEnd,
};

/// `text`'s events with their byte ranges, as pile's parser reads them. Frontmatter is not pile-markdown's parser's
/// to read (it is pile's own scan at byte 0, D7): parse from [`body_start`] to leave it out.
pub fn parse(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> + '_ {
    crate::pulldown::Parser::new_ext(text, crate::syntax::parser_options()).into_offset_iter()
}

/// Where `text`'s body starts: past its frontmatter's closing line and that line's break, or 0 without frontmatter.
pub fn body_start(text: &str) -> usize {
    let Some(end) = crate::syntax::frontmatter_end(&Text::from(text)) else {
        return 0;
    };
    let rest = text.get(end..).unwrap_or("");
    end + if rest.starts_with("\r\n") {
        2
    } else {
        usize::from(rest.starts_with(['\n', '\r']))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_starts_after_frontmatter_and_its_line_break() {
        assert_eq!(body_start("---\na: 1\n---\n# Title\n"), 13);
        assert_eq!(body_start("---\r\na: 1\r\n---\r\nx"), 16);
        assert_eq!(body_start("# Title\n---\n"), 0);
        assert_eq!(body_start("---\nno close\n"), 0);
    }

    #[test]
    fn a_bare_marker_is_text_as_in_the_editor() {
        let events: Vec<_> = parse("#\n").map(|(e, _)| e).collect();
        assert!(events.contains(&Event::Start(Tag::Paragraph)), "{events:?}");
    }
}
