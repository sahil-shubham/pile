//! Upstream's integration tests (tests/lib.rs, tests/errors.rs, tests/html.rs, tests/suite/), run as unit tests
//! of the vendored module.

use crate::pulldown::{Options, Parser};

mod doc_examples;
mod errors;
mod gfm_autolinks;
mod html;
#[rustfmt::skip]
mod suite;

#[inline(never)]
pub fn test_markdown_html(
    input: &str,
    output: &str,
    smart_punct: bool,
    metadata_blocks: bool,
    old_footnotes: bool,
    subscript: bool,
    wikilinks: bool,
    deflists: bool,
    container_extensions: bool,
    cjk_friendly_emphasis: bool,
    strikethrough: bool,
) {
    let mut s = String::new();

    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_MATH);
    opts.insert(Options::ENABLE_TABLES);
    if strikethrough {
        opts.insert(Options::ENABLE_STRIKETHROUGH);
    }
    opts.insert(Options::ENABLE_HIGHLIGHT);
    opts.insert(Options::ENABLE_SUPERSCRIPT);
    if wikilinks {
        opts.insert(Options::ENABLE_WIKILINKS);
    }
    if subscript {
        opts.insert(Options::ENABLE_SUBSCRIPT);
    }
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_GFM);
    if old_footnotes {
        opts.insert(Options::ENABLE_OLD_FOOTNOTES);
    } else {
        opts.insert(Options::ENABLE_FOOTNOTES);
    }
    if metadata_blocks {
        opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
        opts.insert(Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS);
    }
    if smart_punct {
        opts.insert(Options::ENABLE_SMART_PUNCTUATION);
    }
    opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    if deflists {
        opts.insert(Options::ENABLE_DEFINITION_LIST);
    }
    if container_extensions {
        opts.insert(Options::ENABLE_CONTAINER_EXTENSIONS);
    }
    if cjk_friendly_emphasis {
        opts.insert(Options::ENABLE_CJK_FRIENDLY_EMPHASIS);
    }

    let p = Parser::new_ext(input, opts);
    crate::pulldown::html::push_html(&mut s, p);

    // normalizing the HTML using html5ever may hide actual errors
    // assert_eq!(html_standardize(output), html_standardize(&s));
    assert_eq!(html_standardize(output), html_standardize(&s));
}

fn html_standardize(s: &str) -> String {
    s.replace("<br>", "<br />")
        .replace("<br/>", "<br />")
        .replace("<hr>", "<hr />")
        .replace("<hr/>", "<hr />")
        // permit extra or missing line breaks only between tags
        .replace(">\n<", "><")
}

/// pile's change 9 (VENDOR.md): an embed followed by a stray `](…)` stays an embed.
#[test]
fn wikilink_embed_followed_by_a_link_tail() {
    use crate::pulldown::{Event, LinkType, Tag};
    for input in ["x ![[a.png]]](u)", "[![[a.png]]](u)", "[![[a.png]]][r]\n\n[r]: /r"] {
        let events: Vec<Event<'_>> = Parser::new_ext(input, Options::ENABLE_WIKILINKS).collect();
        let embed = events.iter().find_map(|e| match e {
            Event::Start(Tag::Image { link_type, dest_url, .. }) => Some((*link_type, dest_url.to_string())),
            _ => None,
        });
        assert!(
            matches!(embed, Some((LinkType::WikiLink { .. }, ref dest)) if dest == "a.png"),
            "{input:?}: {events:?}"
        );
    }
}
