//! pile's change 10 (VENDOR.md): GitHub's extended autolinks, checked against the GFM spec's examples
//! (`third_party/GitHub/spec.txt`, "Autolinks (extension)", the non-email ones) and cmark-gfm's behaviour.

use crate::pulldown::{html, Options, Parser};

fn render(input: &str) -> String {
    let mut out = String::new();
    let options = Options::ENABLE_GFM_AUTOLINKS | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES;
    html::push_html(&mut out, Parser::new_ext(input, options));
    out.replace(">\n<", "><").trim_end().to_string()
}

#[track_caller]
fn check(input: &str, expected: &str) {
    assert_eq!(render(input), expected.replace(">\n<", "><"), "{input:?}");
}

#[test]
fn spec_examples() {
    check("www.commonmark.org\n", r#"<p><a href="http://www.commonmark.org">www.commonmark.org</a></p>"#);
    check(
        "Visit www.commonmark.org/help for more information.\n",
        r#"<p>Visit <a href="http://www.commonmark.org/help">www.commonmark.org/help</a> for more information.</p>"#,
    );
    check(
        "Visit www.commonmark.org.\n\nVisit www.commonmark.org/a.b.\n",
        "<p>Visit <a href=\"http://www.commonmark.org\">www.commonmark.org</a>.</p>\n<p>Visit <a href=\"http://www.commonmark.org/a.b\">www.commonmark.org/a.b</a>.</p>",
    );
    check(
        "www.google.com/search?q=Markup+(business)\n\n(www.google.com/search?q=Markup+(business))\n",
        "<p><a href=\"http://www.google.com/search?q=Markup+(business)\">www.google.com/search?q=Markup+(business)</a></p>\n<p>(<a href=\"http://www.google.com/search?q=Markup+(business)\">www.google.com/search?q=Markup+(business)</a>)</p>",
    );
    check(
        "www.google.com/search?q=(business))+ok\n",
        r#"<p><a href="http://www.google.com/search?q=(business))+ok">www.google.com/search?q=(business))+ok</a></p>"#,
    );
    check(
        "www.google.com/search?q=commonmark&hl=en\n\nwww.google.com/search?q=commonmark&hl;\n",
        "<p><a href=\"http://www.google.com/search?q=commonmark&amp;hl=en\">www.google.com/search?q=commonmark&amp;hl=en</a></p>\n<p><a href=\"http://www.google.com/search?q=commonmark\">www.google.com/search?q=commonmark</a>&amp;hl;</p>",
    );
    check("www.commonmark.org/he<lp\n", r#"<p><a href="http://www.commonmark.org/he">www.commonmark.org/he</a>&lt;lp</p>"#);
    check(
        "http://commonmark.org\n\n(Visit https://encrypted.google.com/search?q=Markup+(business))\n\nAnonymous FTP is available at ftp://foo.bar.baz.\n",
        "<p><a href=\"http://commonmark.org\">http://commonmark.org</a></p>\n<p>(Visit <a href=\"https://encrypted.google.com/search?q=Markup+(business)\">https://encrypted.google.com/search?q=Markup+(business)</a>)</p>\n<p>Anonymous FTP is available at <a href=\"ftp://foo.bar.baz\">ftp://foo.bar.baz</a>.</p>",
    );
}

#[test]
fn cmark_gfm_behaviour() {
    // The URL is matched on the source, so emphasis delimiters inside it stay in it.
    check("http://a.b/_x_/c", r#"<p><a href="http://a.b/_x_/c">http://a.b/_x_/c</a></p>"#);
    check("**https://c.x**.", r#"<p><strong><a href="https://c.x">https://c.x</a></strong>.</p>"#);
    // No link while a `[` is open; links, code and HTML keep their own.
    check("[see https://x.y]", "<p>[see https://x.y]</p>");
    check("[t](https://x.y)", r#"<p><a href="https://x.y">t</a></p>"#);
    check("`a http://b.c`", "<p><code>a http://b.c</code></p>");
    check("<https://x.y>", r#"<p><a href="https://x.y">https://x.y</a></p>"#);
    check("x <a title=\"(https://x.y)\">", "<p>x <a title=\"(https://x.y)\"></p>");
    // The scheme must stand alone and be followed by a host.
    check("xhttps://x.y", "<p>xhttps://x.y</p>");
    check("\"https://x.y\"", "<p>\"<a href=\"https://x.y\">https://x.y</a>\"</p>");
    check("http://x", r#"<p><a href="http://x">http://x</a></p>"#);
    check("https:// x", "<p>https:// x</p>");
    check("HTTP://x.y", r#"<p><a href="HTTP://x.y">HTTP://x.y</a></p>"#);
    // `www.` only at a boundary, and with a dot in its domain; no underscore in the last two labels.
    check("awww.x.y", "<p>awww.x.y</p>");
    check("(www.x.y)", r#"<p>(<a href="http://www.x.y">www.x.y</a>)</p>"#);
    check("www.xxx.yyy._zzz", "<p>www.xxx.yyy._zzz</p>");
    check("www._xxx.yyy.zzz", r#"<p><a href="http://www._xxx.yyy.zzz">www._xxx.yyy.zzz</a></p>"#);
    // Many trailing parentheses stay linear (comrak's DoS test).
    let input = alloc::format!("http://a.b{}", ")".repeat(100_000));
    let start = std::time::Instant::now();
    let _ = render(&input);
    assert!(start.elapsed().as_secs_f64() < 1.0);
}

#[test]
fn a_candidate_at_the_end_of_a_block_is_not_read_past_it() {
    // Found by pile's `ranges` fuzzer (kept whole: it doesn't reduce): the first pass saw `www.` and `://` in the
    // text after a table cell's end, and pass 1 read past the block's text.
    let _ = render(include_str!("data/fuzz-ranges-1.md"));
}
