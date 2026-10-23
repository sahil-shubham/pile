//! Upstream's doctests, ported: same inputs and assertions, crate paths instead of `pulldown_cmark::`, and the
//! `write_html_*` results unwrapped. Doctests cannot reach a private module, so their fences in the vendored
//! source are `ignore` and they run here instead (VENDOR.md).

use crate::pulldown::{html, BrokenLink, CowStr, Event, Options, Parser, ParserCallbacks, Tag, TextMergeStream};

/// mod.rs, crate docs, first example.
#[test]
fn crate_docs_example() {
    let markdown_input = "Hello world, this is a ~~complicated~~ *very simple* example.";

    // Set up options and parser. Strikethroughs are not part of the CommonMark standard
    // and we therefore must enable it explicitly.
    let mut options = Options::empty();
    options.insert(Options::ENABLE_STRIKETHROUGH);
    let parser = Parser::new_ext(markdown_input, options);

    // Write to String buffer.
    let mut html_output = String::new();
    html::push_html(&mut html_output, parser);

    // Check that the output is what we expected.
    let expected_html = "<p>Hello world, this is a <del>complicated</del> <em>very simple</em> example.</p>\n";
    assert_eq!(expected_html, &html_output);
}

/// mod.rs, crate docs, `TextMergeStream` example.
#[test]
fn crate_docs_text_merge_stream() {
    let markdown_input = "Hello world, this is a ~~complicated~~ *very simple* example.";

    let iterator = TextMergeStream::new(Parser::new(markdown_input));

    for event in iterator {
        match event {
            Event::Text(text) => println!("{}", text),
            _ => {}
        }
    }
}

/// parse.rs, `Parser::new_with_callbacks`.
#[test]
fn parser_new_with_callbacks() {
    struct CustomCallbacks;
    impl<'input> ParserCallbacks<'input> for CustomCallbacks {
        fn handle_broken_link(&mut self, link: BrokenLink<'input>) -> Option<(CowStr<'input>, CowStr<'input>)> {
            Some(("https://target".into(), link.reference))
        }
    }

    let mut parser = Parser::new_with_callbacks("[broken]", Options::empty(), CustomCallbacks);

    assert!(matches!(parser.nth(1), Some(Event::Start(Tag::Link { .. }))));
}

const HTML_INPUT: &str = r#"
hello
=====

* alpha
* beta
"#;

const HTML_OUTPUT: &str = r#"<h1>hello</h1>
<ul>
<li>alpha</li>
<li>beta</li>
</ul>
"#;

/// html.rs, `push_html`.
#[test]
fn html_push_html() {
    let parser = Parser::new(HTML_INPUT);
    let mut html_buf = String::new();
    html::push_html(&mut html_buf, parser);
    assert_eq!(html_buf, HTML_OUTPUT);
}

/// html.rs, `write_html_io`.
#[test]
fn html_write_html_io() {
    let mut bytes = Vec::new();
    let parser = Parser::new(HTML_INPUT);
    html::write_html_io(std::io::Cursor::new(&mut bytes), parser).unwrap();
    assert_eq!(&String::from_utf8_lossy(&bytes)[..], HTML_OUTPUT);
}

/// html.rs, `write_html_fmt`.
#[test]
fn html_write_html_fmt() {
    let mut buf = String::new();
    let parser = Parser::new(HTML_INPUT);
    html::write_html_fmt(&mut buf, parser).unwrap();
    assert_eq!(buf, HTML_OUTPUT);
}
