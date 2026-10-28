#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::string_slice)]

//! Syntax tests (D20): the differential oracle after every edit (I9), the locality floor, the spec sweep over
//! a hazard alphabet, range goldens per span kind, pile's own highlighter tests as goldens, and the crash
//! containment layer (D23).

use std::time::Instant;

use proptest::prelude::*;

use super::*;
use crate::change::{ChangeSet, Edit};

fn parse(s: &str) -> Syntax {
    Syntax::parse(&Text::from_str(s))
}

/// Blocks as `(start, len, data)`: everything but ids.
fn shape(syntax: &Syntax) -> Vec<(usize, usize, BlockData)> {
    syntax.blocks().map(|(start, b)| (start, b.len(), (*b.data).clone())).collect()
}

fn assert_tiles(syntax: &Syntax, doc: &Text) {
    assert_eq!(syntax.len(), doc.len(), "blocks cover the document");
    for (_, block) in syntax.blocks() {
        for span in block.spans() {
            assert!(span.range.start <= span.range.end && span.range.end <= block.len(), "span {span:?} inside its block");
        }
        for node in block.nodes() {
            assert!(node.range.end <= block.len(), "node {node:?} inside its block");
        }
    }
}

/// Applies one edit incrementally and checks it against a full parse of the result (the oracle, I9).
fn edit(doc: &Text, syntax: &Syntax, from: usize, to: usize, insert: &str) -> (Text, Syntax) {
    let changes = ChangeSet::of([Edit::replace(from..to, insert)], doc.len());
    let new = changes.apply(doc);
    let inc = syntax.update(doc, &new, &changes);
    let full = Syntax::parse(&new);
    assert_eq!(
        shape(&inc),
        shape(&full),
        "incremental ≠ full after replacing {from}..{to} of {:?} with {insert:?}\nnew: {:?}",
        doc.to_string(),
        new.to_string()
    );
    assert_tiles(&inc, &new);
    (new, inc)
}

// --- pile's `marks()` tests (crates/pile/src/markdown.rs) as goldens: today's behaviour is the floor. ---

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Marker,
    Heading,
    Strong,
    Emphasis,
    Code,
    CodeBlock,
    Link,
    Url,
    Quote,
    Done,
    Meta,
    Image,
    ImageSource,
}

fn inside(spans: &[Span], pos: usize, pred: impl Fn(SpanKind) -> bool) -> bool {
    spans.iter().any(|s| pred(s.kind) && s.range.start <= pos && pos < s.range.end)
}

fn node_has(nodes: &[Node], pos: usize, pred: impl Fn(NodeKind) -> bool) -> bool {
    nodes.iter().any(|n| pred(n.kind) && n.range.start <= pos && pos < n.range.end)
}

/// Whether byte `pos` of a block has `role`, as pile's highlighter assigned roles.
fn has(block: &TopBlock, pos: usize, text: &str, role: Role) -> bool {
    let spans = block.spans();
    let nodes = block.nodes();
    let in_image = inside(spans, pos, |k| k == SpanKind::Image);
    let marker = |pred: &dyn Fn(MarkerKind) -> bool| inside(spans, pos, |k| matches!(k, SpanKind::Marker(m) if pred(m)));
    let image_source = in_image && (marker(&|_| true) || inside(spans, pos, |k| k == SpanKind::Url));
    match role {
        Role::Marker => {
            !in_image && (marker(&|m| m != MarkerKind::RefDefLabel) || inside(spans, pos, |k| matches!(k, SpanKind::TaskMarker { .. })))
        }
        Role::Heading => node_has(nodes, pos, |k| matches!(k, NodeKind::Heading { .. })),
        Role::Strong => inside(spans, pos, |k| k == SpanKind::Strong),
        Role::Emphasis => inside(spans, pos, |k| k == SpanKind::Emphasis),
        Role::Code => inside(spans, pos, |k| k == SpanKind::Code),
        Role::CodeBlock => node_has(nodes, pos, |k| matches!(k, NodeKind::Code { .. })),
        Role::Link => {
            inside(spans, pos, |k| matches!(k, SpanKind::Link | SpanKind::Autolink))
                && !inside(spans, pos, |k| k == SpanKind::Url)
                && !marker(&|m| matches!(m, MarkerKind::LinkMid | MarkerKind::LinkClose))
        }
        Role::Url => inside(spans, pos, |k| k == SpanKind::Url) && !in_image && !inside(spans, pos, |k| k == SpanKind::RefDef),
        Role::Quote => node_has(nodes, pos, |k| k == NodeKind::Quote),
        Role::Done => {
            node_has(nodes, pos, |k| k == NodeKind::Item { task: Some(true) })
                && !marker(&|_| true)
                && !inside(spans, pos, |k| matches!(k, SpanKind::TaskMarker { .. }))
                && !text[pos..].starts_with(char::is_whitespace)
        }
        Role::Meta => node_has(nodes, pos, |k| k == NodeKind::Frontmatter),
        Role::Image => in_image && !image_source,
        Role::ImageSource => image_source,
    }
}

/// The text of every byte with `role`, joined in order; runs separated by `|` (pile's test helper).
fn with(text: &str, role: Role) -> String {
    let syntax = parse(text);
    let mut out = String::new();
    let mut prev = false;
    for (i, c) in text.char_indices() {
        let (_, start, block) = syntax.block_at(i).unwrap();
        let on = has(block, i - start, &text[start..], role);
        if on {
            if !prev && !out.is_empty() {
                out.push('|');
            }
            out.push(c);
        }
        prev = on;
    }
    out
}

#[test]
fn headings_dim_their_hashes_and_bold_their_text() {
    let text = "# Morning\n\n### Plan ###\n";
    assert_eq!(with(text, Role::Marker), "# |### | ###");
    assert_eq!(with(text, Role::Heading), "# Morning|### Plan ###", "nodes end at their text");
}

#[test]
fn inline_marks_dim_only_their_delimiters() {
    let text = "a **bold** and _soft_ and ~~gone~~ and `code` end";
    assert_eq!(with(text, Role::Marker), "**|**|_|_|~~|~~|`|`");
    assert_eq!(with(text, Role::Strong), "**bold**");
    assert_eq!(with(text, Role::Emphasis), "_soft_");
    assert_eq!(with(text, Role::Code), "`code`");
}

#[test]
fn links_show_their_text_and_quiet_their_url() {
    let text = "see [the docs](https://example.com) and <https://pile.quest>";
    assert_eq!(with(text, Role::Link), "[the docs|<https://pile.quest>");
    assert_eq!(with(text, Role::Url), "https://example.com");
    assert_eq!(with(text, Role::Marker), "[|](|)|<|>");
}

#[test]
fn bare_addresses_are_links_outside_code_and_links() {
    let text = "---\nsee: https://meta.x\n---\n- [ ] PR -- https://a.x/6811\n\
                (https://b.x/a_(b)), **https://c.x**. `in https://code.x`\n\
                [t](https://dest.x) <https://auto.x> ![i](https://img.x/i.png)\n\
                ```\nhttps://fence.x\n```\n";
    assert_eq!(with(text, Role::Link), "https://a.x/6811|https://b.x/a_(b)|https://c.x|[t|<https://auto.x>");
    assert_eq!(with(text, Role::Url), "https://dest.x", "not doubled up");
}

#[test]
fn bare_addresses_follow_github() {
    // GitHub's autolink extension (cmark-gfm), which pile's own scanner missed or got wrong.
    let autolinks = |doc: &str| texts_of(doc, SpanKind::Autolink);
    assert_eq!(autolinks("see www.commonmark.org/help."), ["www.commonmark.org/help"]);
    assert_eq!(autolinks("\"https://x.y\" and >https://z.w"), ["https://x.y", "https://z.w"]);
    assert_eq!(autolinks("ftp://foo.bar.baz."), ["ftp://foo.bar.baz"]);
    assert_eq!(autolinks("http://a.b/_x_/c"), ["http://a.b/_x_/c"], "one span, no emphasis inside");
    assert!(texts_of("http://a.b/_x_/c", SpanKind::Emphasis).is_empty());
    assert_eq!(autolinks("https://x.y/[abc]]"), ["https://x.y/[abc]]"], "no bracket balancing");
    assert!(autolinks("[see https://x.y]").is_empty(), "not while a bracket is open");
    assert!(autolinks("| `https://x.y` |\n|---|").is_empty(), "not in code");
    // Emails (GFM examples 630–632).
    assert_eq!(autolinks("foo@bar.baz"), ["foo@bar.baz"]);
    assert_eq!(autolinks("hello@mail+xyz.example isn't valid, but hello+xyz@mail.example is."), ["hello+xyz@mail.example"]);
    assert_eq!(autolinks("a.b-c_d@a.b\n\na.b-c_d@a.b.\n\na.b-c_d@a.b-\n\na.b-c_d@a.b_"), ["a.b-c_d@a.b", "a.b-c_d@a.b"]);
    assert_eq!(autolinks("mailto:foo@bar.baz"), ["mailto:foo@bar.baz"]);
    // cmark-gfm finds emails in decoded text: an escape or a character reference inside one doesn't split it.
    assert_eq!(autolinks("foo\\+bar@example.com"), ["foo\\+bar@example.com"]);
    assert_eq!(autolinks("foo&#43;bar@example.com"), ["foo&#43;bar@example.com"]);
    assert!(autolinks("[a@b.c](u)").iter().all(|s| s != "a@b.c"), "not inside a link");
}

#[test]
fn image_references_get_their_own_colour_not_markers() {
    let text = "see ![a cat](../assets/cat.png) and ![[Pasted image 1.png]] here";
    assert_eq!(with(text, Role::Image), "a cat|Pasted image 1.png");
    assert_eq!(with(text, Role::ImageSource), "![|](../assets/cat.png)|![[|]]");
    assert_eq!(with(text, Role::Marker), "", "not faint like markers");

    let text = "![[Assets/shot.png#crop]] ![[a note]] `![[x.png]]`";
    assert_eq!(with(text, Role::Image), "Assets/shot.png");
    assert_eq!(with(text, Role::ImageSource), "![[|#crop]]");
    assert_eq!(with("![[shot.png|500]]", Role::ImageSource), "![[||500]]");
}

#[test]
fn list_and_task_markers_are_quiet_and_done_tasks_are_marked() {
    let text = "- one\n- [ ] open\n- [x] closed\n1. first\n";
    assert_eq!(with(text, Role::Marker), "- |- [ ]|- [x]|1. ");
    assert_eq!(with(text, Role::Done), "closed");
    // Loose items too: pulldown reports their marker before their paragraph's start.
    let loose = "- [x] done\n\n- [ ] open\n\n  more\n";
    assert_eq!(with(loose, Role::Marker), "- [x]|- [ ]");
    assert_eq!(with(loose, Role::Done), "done");
}

#[test]
fn frontmatter_is_data_not_headings_or_quotes() {
    let text = "---\nname: weekly\ndescription: >\n  Long text\n---\n\n# Weekly\n";
    assert_eq!(with(text, Role::Meta), "---\nname: weekly\ndescription: >\n  Long text\n---");
    assert_eq!(with(text, Role::Heading), "# Weekly");
    assert_eq!(with(text, Role::Quote), "");
    assert_eq!(with(text, Role::Marker), "---|---|# ");
}

#[test]
fn a_list_item_holding_only_a_link_definition_is_styled() {
    // pulldown-cmark 0.13.4's offset iterator panicked on these (issue #1129).
    assert_eq!(with("- [o]:u\n    \t", Role::Marker), "- ");
    assert_eq!(with("> - [o]:u\n>     \t", Role::Marker), "> - |> ");
    assert_eq!(with("+\t[\u{0}]:d\n\u{b}", Role::Marker), "+\t");
}

#[test]
fn dashes_further_down_are_rules_not_frontmatter() {
    assert_eq!(with("a\n\n---\ntext\n\nmore\n---\n", Role::Meta), "");
    assert_eq!(with("---\nno: close\n", Role::Meta), "");
    assert_eq!(with("---\nk: v\n...\nbody\n", Role::Meta), "---\nk: v\n...");
}

#[test]
fn quotes_and_fences() {
    let text = "> quoted\n> more\n\n```rust\nlet x = 1;\n```\n";
    assert_eq!(with(text, Role::Marker), "> |> |```rust|```");
    assert_eq!(with(text, Role::CodeBlock), "```rust\nlet x = 1;\n```");
}

#[test]
fn nested_inline_marks_combine() {
    let text = "# a **b**";
    let syntax = parse(text);
    let (_, start, block) = syntax.block_at(6).unwrap();
    assert!(has(block, 6 - start, text, Role::Heading) && has(block, 6 - start, text, Role::Strong));
}

#[test]
fn plain_prose_and_odd_input_have_no_spans_and_no_panics() {
    let syntax = parse("just words.\nmore words");
    assert!(syntax.blocks().all(|(_, b)| b.spans().is_empty()));
    for odd in ["**", "`", "[x](", "# ", "- [", "~~~", "> ", "日本 **語**", "\n\n\n", "", "\r", "\r\n\r\n"] {
        let doc = Text::from_str(odd);
        assert_tiles(&Syntax::parse(&doc), &doc);
    }
}

// --- pile's highlight tests (crates/pile/src/highlight.rs), on whole documents. ---

fn highlights(text: &str) -> Vec<(String, Colour)> {
    let syntax = parse(text);
    let mut out = Vec::new();
    for (start, block) in syntax.blocks() {
        for span in block.spans() {
            if let SpanKind::Highlight(colour) = span.kind {
                let inner: Vec<_> = block
                    .spans()
                    .iter()
                    .filter(|s| s.kind == SpanKind::Marker(MarkerKind::Highlight) && s.range.start >= span.range.start && s.range.end <= span.range.end)
                    .collect();
                let from = inner.first().map_or(span.range.start, |m| m.range.end);
                let to = inner.last().map_or(span.range.end, |m| m.range.start);
                out.push((text[start + from..start + to].to_string(), colour));
            }
        }
    }
    out
}

#[test]
fn both_highlight_forms_are_read_with_their_colours() {
    let text = "a ==first== b <mark style=\"background: #BBFABBA6;\">second</mark>\n\
                <mark>third</mark> and <mark style=\"background: #FF5582A6;\">fourth</mark>";
    assert_eq!(
        highlights(text),
        [("first".into(), Colour::Yellow), ("second".into(), Colour::Green), ("third".into(), Colour::Yellow), ("fourth".into(), Colour::Red)]
    );
    // A `<mark>` is a highlight with two markers, never inline HTML.
    let syntax = parse(text);
    assert!(syntax.blocks().all(|(_, b)| b.spans().iter().all(|s| s.kind != SpanKind::HtmlInline)));
}

#[test]
fn what_isnt_a_highlight_is_left_alone() {
    assert!(highlights("a == b == c").is_empty(), "spaces inside");
    assert!(highlights("x ==== y").is_empty(), "only equals signs");
    assert!(highlights("== a==").is_empty() && highlights("==a ==").is_empty(), "space just inside");
    assert!(highlights("<markdown>no</markdown>").is_empty(), "another tag");
    assert_eq!(highlights("`==code==` ==real=="), [("real".into(), Colour::Yellow)], "not in code");
    assert!(highlights("```\n==fenced==\n```").is_empty(), "not in a code block");
    assert!(highlights("\\==no==").is_empty(), "escaped");
    assert!(highlights("==a\n\nb==").is_empty(), "not across paragraphs");
    assert!(highlights("a <mark>b\n\nc</mark>").is_empty(), "a <mark> pairs within one paragraph");
}

#[test]
fn highlights_follow_obsidian() {
    // Both Obsidian views highlight across a soft line break (`parsing.md` §7.3).
    assert_eq!(highlights("==open\nclose=="), [("open\nclose".into(), Colour::Yellow)]);
    assert_eq!(highlights("==a==b"), [("a".into(), Colour::Yellow)]);
    assert_eq!(highlights("a==b==c"), [("b".into(), Colour::Yellow)]);
    for doc in ["- [ ] ==call Ana==", "> ==keep it==", "## ==Plan==", "| ==a== |\n|---|"] {
        assert_eq!(highlights(doc).len(), 1, "{doc:?}");
    }
    // Highlights nest with other spans: they pair like `~~`.
    let syntax = parse("==a **b** c== and **x ==y== z**");
    let (_, block) = syntax.blocks().next().unwrap();
    let kinds: Vec<SpanKind> = block.spans().iter().map(|s| s.kind).filter(|k| !matches!(k, SpanKind::Marker(_))).collect();
    assert_eq!(kinds, [SpanKind::Highlight(Colour::Yellow), SpanKind::Strong, SpanKind::Strong, SpanKind::Highlight(Colour::Yellow)]);
    // A `<mark>` around `==` is two highlights.
    assert_eq!(highlights("<mark>==a==</mark>").len(), 2);
}

/// The text of every span of `kind`, in order.
fn texts_of(doc: &str, kind: SpanKind) -> Vec<String> {
    let syntax = parse(doc);
    syntax
        .blocks()
        .flat_map(|(start, b)| b.spans().iter().filter(move |s| s.kind == kind).map(move |s| doc[start + s.range.start..start + s.range.end].to_string()))
        .collect()
}

// --- The inline HTML subset (D24, Typora row 1). ---

#[test]
fn the_html_subset_is_spans_with_tag_markers() {
    let doc = "H<sub>2</sub>O x<sup>2</sup> <u>u</u> a<br>b <img src=\"a.png\" width=300>";
    assert_eq!(texts_of(doc, SpanKind::Sub), ["<sub>2</sub>"]);
    assert_eq!(texts_of(doc, SpanKind::Sup), ["<sup>2</sup>"]);
    assert_eq!(texts_of(doc, SpanKind::Underline), ["<u>u</u>"]);
    assert_eq!(texts_of(doc, SpanKind::BreakTag), ["<br>"]);
    assert_eq!(texts_of(doc, SpanKind::Image), ["<img src=\"a.png\" width=300>"]);
    assert_eq!(
        texts_of(doc, SpanKind::Marker(MarkerKind::Tag)),
        ["<sub>", "</sub>", "<sup>", "</sup>", "<u>", "</u>", "<br>", "<img src=\"a.png\" width=300>"]
    );
    assert!(texts_of(doc, SpanKind::HtmlInline).is_empty());
    let img = &texts_of(doc, SpanKind::Image)[0];
    assert_eq!((tag_attribute(img, "src"), tag_attribute(img, "WIDTH")), (Some("a.png"), Some("300")));
    // Any case, `<br/>` and `<br />`, attributes on the paired tags, a tag over two lines.
    assert_eq!(texts_of("<SUB class=a>x</Sub>", SpanKind::Sub), ["<SUB class=a>x</Sub>"]);
    assert_eq!(texts_of("a<br/>b<BR />c", SpanKind::BreakTag), ["<br/>", "<BR />"]);
    assert_eq!(texts_of("a <img src=\"x.png\"\nwidth=3> b", SpanKind::Image), ["<img src=\"x.png\"\nwidth=3>"]);
    // A `<br>` on its own line inside a paragraph is inline: a tag can't interrupt a paragraph.
    assert_eq!(texts_of("a\n<br>\nb", SpanKind::BreakTag), ["<br>"]);
}

#[test]
fn html_subset_nests_with_emphasis_and_itself() {
    let doc = "**a<sub>b *c*</sub>** <sup>*x*</sup> *<u>y</u>*";
    assert_eq!(texts_of(doc, SpanKind::Sub), ["<sub>b *c*</sub>"]);
    assert_eq!(texts_of(doc, SpanKind::Strong), ["**a<sub>b *c*</sub>**"]);
    assert_eq!(texts_of(doc, SpanKind::Emphasis), ["*c*", "*x*", "*<u>y</u>*"]);
    assert_eq!(texts_of(doc, SpanKind::Sup), ["<sup>*x*</sup>"]);
    assert_eq!(texts_of(doc, SpanKind::Underline), ["<u>y</u>"]);
    // Pairs nest; a close drops the opens inside it, which stay HTML.
    assert_eq!(texts_of("<u><sub>a</sub></u>", SpanKind::Underline), ["<u><sub>a</sub></u>"]);
    assert_eq!(texts_of("<u><sub>a</sub></u>", SpanKind::Sub), ["<sub>a</sub>"]);
    assert_eq!(texts_of("<sub><u>a</sub></u>", SpanKind::Sub), ["<sub><u>a</sub>"]);
    assert_eq!(texts_of("<sub><u>a</sub></u>", SpanKind::HtmlInline), ["<u>", "</u>"]);
    assert_eq!(texts_of("<sub><sub>a</sub></sub>", SpanKind::Sub), ["<sub><sub>a</sub></sub>", "<sub>a</sub>"]);
    // Emphasis that crosses a tag: both stand, as pulldown and the tags read them.
    assert_eq!(texts_of("*a<sub>b*</sub>", SpanKind::Sub), ["<sub>b*</sub>"]);
    assert_eq!(texts_of("*a<sub>b*</sub>", SpanKind::Emphasis), ["*a<sub>b*"]);
    // With a highlight, both ways.
    assert_eq!(texts_of("<mark><sub>a</sub></mark>", SpanKind::Sub), ["<sub>a</sub>"]);
    assert_eq!(highlights("<sup><mark>a</mark></sup>"), [("a".into(), Colour::Yellow)]);
    // The Highlightr style in any case.
    assert_eq!(highlights("<MARK STYLE=\"BACKGROUND: #BBFABBA6;\">a</MARK>"), [("a".into(), Colour::Green)]);
    // Many unpaired opens and closes of other elements: each close finds its element's opens directly.
    assert_eq!(texts_of("<sub><sub></u></u><u>a</u></sub>", SpanKind::Sub), ["<sub></u></u><u>a</u></sub>"]);
    assert_eq!(texts_of("<sub><sub></u></u><u>a</u></sub>", SpanKind::Underline), ["<u>a</u>"]);
    assert_eq!(texts_of("<sub><u><sup>a</sub></sup></u>", SpanKind::HtmlInline), ["<u>", "<sup>", "</sup>", "</u>"]);
}

#[test]
fn unmatched_and_malformed_tags_stay_html_or_text() {
    for (doc, html) in [
        ("a</sub> b<sub>c", &["</sub>", "<sub>"][..]),
        ("a<sub>b</sup>", &["<sub>", "</sup>"]),
        ("a</br>b", &["</br>"]),
        ("a<sub/>b", &["<sub/>"]),
        ("a</img>", &["</img>"]),
        ("a <img alt=x> b", &["<img alt=x>"]),
        ("a <img src=\"\"> b", &["<img src=\"\">"]),
        ("<subway>a</subway>", &["<subway>", "</subway>"]),
        ("a <sub>b\n\nc</sub>", &["<sub>", "</sub>"]),
    ] {
        let syntax = parse(doc);
        let kinds: Vec<SpanKind> = syntax.blocks().flat_map(|(_, b)| b.spans().iter().map(|s| s.kind)).collect();
        assert!(
            !kinds.iter().any(|k| matches!(k, SpanKind::Sub | SpanKind::Sup | SpanKind::Underline | SpanKind::BreakTag | SpanKind::Image | SpanKind::Marker(MarkerKind::Tag))),
            "{doc:?}: {kinds:?}"
        );
        assert_eq!(texts_of(doc, SpanKind::HtmlInline), html, "{doc:?}");
    }
    // Not tags at all: plain text.
    for doc in ["a <sub x=>b</sub", "a <sub", "a < sub>b</sub >", "a <br", "<img src=\"a>"] {
        let syntax = parse(doc);
        assert!(
            syntax.blocks().all(|(_, b)| b.spans().iter().all(|s| !matches!(s.kind, SpanKind::Sub | SpanKind::BreakTag | SpanKind::Image))),
            "{doc:?}"
        );
    }
}

#[test]
fn html_subset_across_a_soft_break_in_code_and_in_containers() {
    assert_eq!(texts_of("<sub>a\nb</sub>", SpanKind::Sub), ["<sub>a\nb</sub>"]);
    assert_eq!(texts_of("> <u>a\n> b</u>", SpanKind::Underline), ["<u>a\n> b</u>"]);
    // In code they're code.
    for doc in ["`<sub>x</sub>`", "```\n<sub>x</sub><br>\n```\n", "    <u>x</u>\n"] {
        let syntax = parse(doc);
        assert!(
            syntax.blocks().all(|(_, b)| b.spans().iter().all(|s| !matches!(s.kind, SpanKind::Sub | SpanKind::Underline | SpanKind::BreakTag | SpanKind::HtmlInline))),
            "{doc:?}"
        );
    }
    // In tables, within a cell, never across one.
    let doc = "| H<sub>2</sub>O | a<br>b |\n|---|---|\n| <sup>x</sup> | <u>y |\n| z</u> | q |\n";
    assert_eq!(texts_of(doc, SpanKind::Sub), ["<sub>2</sub>"]);
    assert_eq!(texts_of(doc, SpanKind::BreakTag), ["<br>"]);
    assert_eq!(texts_of(doc, SpanKind::Sup), ["<sup>x</sup>"]);
    assert!(texts_of(doc, SpanKind::Underline).is_empty());
    assert_eq!(texts_of("| <sub>a | b</sub> |\n|---|---|\n", SpanKind::HtmlInline), ["<sub>", "</sub>"]);
    // In a tight item, a heading and a quote.
    assert_eq!(texts_of("- H<sub>2</sub>O\n- x<sup>2</sup>\n  - <u>n</u>\n", SpanKind::Sub), ["<sub>2</sub>"]);
    assert_eq!(texts_of("- H<sub>2</sub>O\n- x<sup>2</sup>\n  - <u>n</u>\n", SpanKind::Underline), ["<u>n</u>"]);
    assert_eq!(texts_of("- a<sub>b\n- c</sub>\n", SpanKind::Sub), Vec::<String>::new(), "not across items");
    assert_eq!(texts_of("# x<sup>2</sup>", SpanKind::Sup), ["<sup>2</sup>"]);
}

#[test]
fn an_html_block_of_images_holds_images() {
    // Typora writes an image as an `<img>` on its own line: an HTML block.
    let doc = "<img src=\"a.png\" style=\"zoom:50%;\" />\n<img src=b.png>\n\ntext\n";
    let syntax = parse(doc);
    let (_, block) = syntax.blocks().next().unwrap();
    assert!(matches!(block.kind(), BlockKind::Html { .. }));
    assert_eq!(texts_of(doc, SpanKind::Image), ["<img src=\"a.png\" style=\"zoom:50%;\" />", "<img src=b.png>"]);
    assert_eq!(texts_of(doc, SpanKind::Marker(MarkerKind::Tag)), texts_of(doc, SpanKind::Image));
    // Any other HTML in the block keeps it source.
    for doc in ["<div><img src=a.png></div>\n", "<p>\n<img src=a.png>\n</p>\n", "<img src=a.png>\n<br>\n", "<img alt=x>\n", "<img src=\"\" />\n"] {
        assert!(texts_of(doc, SpanKind::Image).is_empty(), "{doc:?}");
    }
}

#[test]
fn wikilinks_and_embeds_follow_obsidian() {
    assert_eq!(texts_of("see [[Note]] and [[Note#Part|that part]]", SpanKind::Link), ["[[Note]]", "[[Note#Part|that part]]"]);
    assert_eq!(texts_of("[[Note#Part|that part]]", SpanKind::Url), ["Note#Part"]);
    assert_eq!(texts_of("[[a|b]]", SpanKind::Marker(MarkerKind::LinkMid)), ["|"]);
    assert_eq!(texts_of("[[ a ]]", SpanKind::Link), ["[[ a ]]"]);
    assert!(texts_of("[[a\nb]]", SpanKind::Link).is_empty(), "not across a line");
    assert!(texts_of("`[[x]]`", SpanKind::Link).is_empty(), "not in code");
    // Embeds: images only when they name one; a note embed is not an image.
    assert_eq!(texts_of("![[a note]] ![[a.png]]", SpanKind::Image), ["![[a.png]]"]);
    // A pipe escaped in a table: the target loses its trailing `\`.
    assert_eq!(texts_of("| ![[a.png\\|100]] |\n|---|", SpanKind::Marker(MarkerKind::WikiTail)), ["\\|100]]"]);
    // pulldown's bug, fixed in the vendored copy (VENDOR.md, change 9): a stray `](u)` after an embed.
    assert_eq!(texts_of("x ![[a.png]]](u)", SpanKind::Image), ["![[a.png]]"]);
    // Ordinary links are unchanged by the wikilink option.
    assert_eq!(texts_of("[a](u) [b][c]\n\n[c]: /c", SpanKind::Link), ["[a](u)", "[b][c]"]);
}

// --- Math: Typora's `$` rule (`e6/code-images.md` §3.2, rows 90 and 94). ---

/// Each formula in `doc`: its source, whether it's display math, and its TeX.
fn formulas(doc: &str) -> Vec<(String, bool, String)> {
    let syntax = parse(doc);
    syntax
        .blocks()
        .flat_map(|(start, b)| {
            b.spans()
                .iter()
                .filter(|s| matches!(s.kind, SpanKind::InlineMath | SpanKind::DisplayMath))
                .map(|s| {
                    let tex = b.tex(&s.range).expect("every formula has its TeX").to_string();
                    (doc[start + s.range.start..start + s.range.end].to_string(), s.kind == SpanKind::DisplayMath, tex)
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn inline(source: &str, tex: &str) -> (String, bool, String) {
    (source.into(), false, tex.into())
}

#[test]
fn inline_math_is_a_span_with_its_dollars_as_markers() {
    assert_eq!(formulas("$x$"), [inline("$x$", "x")]);
    assert_eq!(texts_of("a $x$ b", SpanKind::Marker(MarkerKind::Math)), ["$", "$"]);
    assert_eq!(formulas("so $\\frac{a}{b}$ and $y_2$."), [inline("$\\frac{a}{b}$", "\\frac{a}{b}"), inline("$y_2$", "y_2")]);
    // In a list item, a quote, a heading and a table cell.
    for doc in ["- $x$", "> $x$", "## $x$", "| $x$ |\n|---|"] {
        assert_eq!(formulas(doc), [inline("$x$", "x")], "{doc:?}");
    }
}

#[test]
fn a_dollar_after_math_with_a_digit_is_text() {
    assert!(formulas("$x$5").is_empty(), "a digit right after the closing `$`");
    assert_eq!(formulas("$x$ 5"), [inline("$x$", "x")]);
    assert_eq!(formulas("$x$a"), [inline("$x$", "x")], "only a digit stops it");
    assert!(formulas("$5 and $10").is_empty(), "prices");
    assert!(formulas("costs $5 and $10 today").is_empty());
    // Text it is, all of it: no span or marker is left behind.
    let syntax = parse("$x$5");
    assert!(syntax.blocks().all(|(_, b)| b.spans().is_empty() && b.data().tex.is_empty()));
    // The rule stops the parser, not a filter after it: what's between the dollars parses as it would without
    // them (Typora: a link).
    assert_eq!(texts_of("$[label](url)$5", SpanKind::Link), ["[label](url)"]);
    assert_eq!(texts_of("$**b**$5", SpanKind::Strong), ["**b**"]);
    assert!(formulas("$[label](url)$5").is_empty());
}

#[test]
fn a_space_just_inside_either_dollar_is_text() {
    for doc in ["$ x$", "$x $", "$ x $", "a $ b", "$$", "$ $"] {
        assert!(formulas(doc).is_empty(), "{doc:?}");
    }
    assert!(formulas("\\$x$").is_empty(), "an escaped opening dollar");
    assert!(formulas("`$x$`").is_empty(), "not in code");
    assert!(formulas("```\n$x$\n```").is_empty(), "not in a code block");
}

#[test]
fn display_math_with_a_double_backslash_is_one_span() {
    // Row 90: the TeX reaches the renderer as written, `\\` and line breaks included.
    let doc = "$$\na \\\\ b\n$$";
    assert_eq!(formulas(doc), [(doc.to_string(), true, "\na \\\\ b\n".to_string())]);
    assert_eq!(texts_of(doc, SpanKind::Marker(MarkerKind::Math)), ["$$", "$$"]);
    assert_eq!(parse(doc).blocks().next().map(|(_, b)| b.kind()), Some(BlockKind::Paragraph));
    // On one line, in running text.
    assert_eq!(formulas("a $$x^2$$ b"), [("$$x^2$$".into(), true, "x^2".into())]);
    // Container prefixes after a line break aren't TeX.
    assert_eq!(formulas("> $$\n> a \\\\ b\n> $$"), [("$$\n> a \\\\ b\n> $$".into(), true, "\na \\\\ b\n".into())]);
    assert_eq!(formulas("- $$\n  a\n  $$"), [("$$\n  a\n  $$".into(), true, "\na\n".into())]);
}

#[test]
fn a_blank_line_breaks_display_math() {
    // pulldown's math is inline: a blank line ends the paragraph (PLAN "Out": display math across blank lines).
    assert!(formulas("$$\na\n\nb\n$$").is_empty());
    assert!(formulas("$x\n\ny$").is_empty());
    // A soft line break doesn't.
    assert_eq!(formulas("$x\ny$"), [inline("$x\ny$", "x\ny")]);
}

#[test]
fn raw_angle_brackets_inside_math_stay_math() {
    // `notes-corpus.md` §1.3: `<v^2>` is TeX, not HTML.
    let doc = "$\\frac{1}{3}n<v^2>\\tau C_v$";
    assert_eq!(formulas(doc), [inline(doc, "\\frac{1}{3}n<v^2>\\tau C_v")]);
    assert!(texts_of(doc, SpanKind::HtmlInline).is_empty());
    // A `<sub>` beside math is a subscript beside math.
    let doc = "E<sub>x</sub> = $\\frac{1}{ne}B_0J_0$";
    assert_eq!(texts_of(doc, SpanKind::Sub), ["<sub>x</sub>"]);
    assert_eq!(formulas(doc), [inline("$\\frac{1}{ne}B_0J_0$", "\\frac{1}{ne}B_0J_0")]);
}

#[test]
fn math_inside_other_spans_and_their_syntax_inside_math() {
    assert_eq!(formulas("**$x$**"), [inline("$x$", "x")]);
    assert!(texts_of("$a*b*c$", SpanKind::Emphasis).is_empty(), "no emphasis inside math");
    assert!(texts_of("$[a](b)$", SpanKind::Link).is_empty(), "no link inside math");
    // A table cell's escaped pipe is a pipe in the TeX.
    assert_eq!(formulas("| $\\|x\\|$ |\n|---|"), [inline("$\\|x\\|$", "|x|")]);
}

#[test]
fn a_math_fence_is_a_code_block_with_its_tex() {
    // Row 94: ```` ```math ```` stays a fenced code block (language `math`); its text is the TeX.
    let doc = "```math\na \\\\ b\nc\n```\n";
    let syntax = parse(doc);
    let (_, block) = syntax.blocks().next().unwrap();
    assert_eq!(block.kind(), BlockKind::Code { fenced: true });
    assert!(block.spans().iter().all(|s| !matches!(s.kind, SpanKind::InlineMath | SpanKind::DisplayMath)));
    let node = block.nodes()[0].range.clone();
    assert_eq!(block.tex(&node), Some("a \\\\ b\nc\n"));
    // In a list, without the item's indentation; `Math` in any case; other languages have none.
    let syntax = parse("- ```Math\n  x\n  ```\n");
    let (_, block) = syntax.blocks().next().unwrap();
    let code = block.nodes().iter().find(|n| n.kind == NodeKind::Code { fenced: true }).unwrap();
    assert_eq!(block.tex(&code.range), Some("x\n"));
    let syntax = parse("```tex\nx\n```\n");
    assert!(syntax.blocks().all(|(_, b)| b.data().tex.is_empty()));
}

// --- Range goldens: one per span kind, enforced by an exhaustive match (comrak's sourcepos tests). ---

/// A document and the text one span of `kind` must cover in it.
fn golden(kind: SpanKind) -> (&'static str, &'static str) {
    match kind {
        SpanKind::Strong => ("a **b** c", "**b**"),
        SpanKind::Emphasis => ("a _b_ c", "_b_"),
        SpanKind::Strike => ("a ~~b~~ c", "~~b~~"),
        SpanKind::Highlight(_) => ("a ==b== c", "==b=="),
        SpanKind::Code => ("a ``b`c`` d", "``b`c``"),
        SpanKind::Link => ("a [b](c \"t\") d", "[b](c \"t\")"),
        SpanKind::Image => ("a ![b](c.png) d", "![b](c.png)"),
        SpanKind::Autolink => ("a <https://b.c> d", "<https://b.c>"),
        SpanKind::TaskMarker { .. } => ("- [x] done", "[x]"),
        SpanKind::Url => ("[b](https://c.d)", "https://c.d"),
        SpanKind::RefDef => ("[a]: /url \"t\"\n\nsee [a]", "[a]: /url \"t\""),
        SpanKind::Escape => ("a \\* b", "\\*"),
        SpanKind::HtmlInline => ("a <b>c</b> d", "<b>"),
        SpanKind::Sub => ("H<sub>2</sub>O", "<sub>2</sub>"),
        SpanKind::Sup => ("x<sup>2</sup>", "<sup>2</sup>"),
        SpanKind::Underline => ("a <u>b</u>", "<u>b</u>"),
        SpanKind::BreakTag => ("a<br/>b", "<br/>"),
        SpanKind::HardBreak => ("a\\\nb", "\\\n"),
        SpanKind::InlineMath => ("a $x^2$ b", "$x^2$"),
        SpanKind::DisplayMath => ("$$\na \\\\ b\n$$", "$$\na \\\\ b\n$$"),
        SpanKind::BareMarker => ("a\n>\n", ">"),
        SpanKind::Marker(marker) => match marker {
            MarkerKind::Heading => ("## h ##", "## "),
            MarkerKind::Quote => ("> q", "> "),
            MarkerKind::ListBullet => ("1) item", "1) "),
            MarkerKind::Fence => ("~~~~ rust\nx\n~~~~", "~~~~ rust"),
            MarkerKind::Emphasis => ("*e*", "*"),
            MarkerKind::Strong => ("__s__", "__"),
            MarkerKind::Strike => ("~s~", "~"),
            MarkerKind::Highlight => ("<mark>m</mark>", "</mark>"),
            MarkerKind::Tag => ("a<sub>m</sub>", "</sub>"),
            MarkerKind::Code => ("``c``", "``"),
            MarkerKind::LinkOpen => ("[l](u)", "["),
            MarkerKind::ImageOpen => ("![[a.png]]", "![["),
            MarkerKind::LinkMid => ("[l](u)", "]("),
            MarkerKind::LinkClose => ("[l](u)", ")"),
            MarkerKind::LinkRef => ("[l][r]\n\n[r]: /u", "][r]"),
            MarkerKind::Angle => ("<a@b.c>", ">"),
            MarkerKind::WikiTail => ("![[a.png|300]]", "|300]]"),
            MarkerKind::RefDefLabel => ("[r]: /u", "[r]:"),
            MarkerKind::TableDelimiter => ("| a |\n|:--|\n| b |", "|:--|"),
            MarkerKind::Rule => ("* * *\n", "* * *"),
            MarkerKind::Escape => ("\\#", "\\"),
            MarkerKind::Frontmatter => ("---\nk: v\n...\n", "..."),
            MarkerKind::Math => ("a $$x$$ b", "$$"),
        },
    }
}

const ALL_KINDS: &[SpanKind] = &[
    SpanKind::Strong,
    SpanKind::Emphasis,
    SpanKind::Strike,
    SpanKind::Highlight(Colour::Yellow),
    SpanKind::Code,
    SpanKind::Link,
    SpanKind::Image,
    SpanKind::Autolink,
    SpanKind::TaskMarker { checked: true },
    SpanKind::Url,
    SpanKind::RefDef,
    SpanKind::Escape,
    SpanKind::HtmlInline,
    SpanKind::Sub,
    SpanKind::Sup,
    SpanKind::Underline,
    SpanKind::BreakTag,
    SpanKind::HardBreak,
    SpanKind::InlineMath,
    SpanKind::DisplayMath,
    SpanKind::BareMarker,
    SpanKind::Marker(MarkerKind::Heading),
    SpanKind::Marker(MarkerKind::Quote),
    SpanKind::Marker(MarkerKind::ListBullet),
    SpanKind::Marker(MarkerKind::Fence),
    SpanKind::Marker(MarkerKind::Emphasis),
    SpanKind::Marker(MarkerKind::Strong),
    SpanKind::Marker(MarkerKind::Strike),
    SpanKind::Marker(MarkerKind::Highlight),
    SpanKind::Marker(MarkerKind::Tag),
    SpanKind::Marker(MarkerKind::Code),
    SpanKind::Marker(MarkerKind::LinkOpen),
    SpanKind::Marker(MarkerKind::ImageOpen),
    SpanKind::Marker(MarkerKind::LinkMid),
    SpanKind::Marker(MarkerKind::LinkClose),
    SpanKind::Marker(MarkerKind::LinkRef),
    SpanKind::Marker(MarkerKind::Angle),
    SpanKind::Marker(MarkerKind::WikiTail),
    SpanKind::Marker(MarkerKind::RefDefLabel),
    SpanKind::Marker(MarkerKind::TableDelimiter),
    SpanKind::Marker(MarkerKind::Rule),
    SpanKind::Marker(MarkerKind::Escape),
    SpanKind::Marker(MarkerKind::Frontmatter),
    SpanKind::Marker(MarkerKind::Math),
];

#[test]
fn every_span_kind_has_its_range() {
    for &kind in ALL_KINDS {
        let (doc, expected) = golden(kind);
        let syntax = parse(doc);
        let texts: Vec<&str> = syntax
            .blocks()
            .flat_map(|(start, b)| {
                b.spans()
                    .iter()
                    .filter(move |s| std::mem::discriminant(&s.kind) == std::mem::discriminant(&kind) && (!matches!(kind, SpanKind::Marker(_)) || s.kind == kind))
                    .map(move |s| &doc[start + s.range.start..start + s.range.end])
            })
            .collect();
        assert!(texts.contains(&expected), "{kind:?} in {doc:?}: expected {expected:?}, got {texts:?}");
    }
}

#[test]
fn block_kinds_and_nodes() {
    let text = "---\nk: v\n---\n\n# A\n\nSetext\n===\n\n> q\n\n- a\n- b\n\n1. x\n\n   y\n\n```\nc\n```\n\n    i\n\n<!-- c -->\n\n| a |\n|---|\n\n***\n\n[d]: /u\n";
    let kinds: Vec<BlockKind> = parse(text).blocks().map(|(_, b)| b.kind()).collect();
    assert_eq!(
        kinds,
        [
            BlockKind::Frontmatter,
            BlockKind::Heading { level: 1, setext: false },
            BlockKind::Heading { level: 1, setext: true },
            BlockKind::Quote,
            BlockKind::List { ordered: false, tight: true },
            BlockKind::List { ordered: true, tight: false },
            BlockKind::Code { fenced: true },
            BlockKind::Code { fenced: false },
            BlockKind::Html { kind: 2 },
            BlockKind::Table,
            // The definition after the rule joins it: blocks start only where pulldown starts one.
            BlockKind::Rule,
        ]
    );
    // Definitions before any block are their own block.
    let kinds: Vec<BlockKind> = parse("[d]: /u\n\n# h\n").blocks().map(|(_, b)| b.kind()).collect();
    assert_eq!(kinds, [BlockKind::Definitions, BlockKind::Heading { level: 1, setext: false }]);
    let table = parse("| a | b |\n|---|---|\n| 1 | 2 |\n");
    let (_, block) = table.blocks().next().unwrap();
    let cells = block.nodes().iter().filter(|n| n.kind == NodeKind::TableCell).count();
    assert_eq!(cells, 4);
    assert!(block.nodes().iter().all(|n| n.kind == NodeKind::Table || n.depth > 0));
}

#[test]
fn closedness_of_fences_and_html() {
    assert!(parse("```\nx\n```\n").blocks().next().unwrap().1.closed());
    assert!(!parse("```\nx\n").blocks().next().unwrap().1.closed());
    assert!(!parse("````\nx\n```\n").blocks().next().unwrap().1.closed(), "a shorter fence doesn't close");
    assert!(parse("<!-- a\nb -->\n").blocks().next().unwrap().1.closed());
    assert!(!parse("<!-- a\n\nb\n").blocks().next().unwrap().1.closed());
}

#[test]
fn blank_lines_join_the_block_before_and_lead_blanks_are_their_own() {
    let syntax = parse("\n\npara\n\n\n# h\n");
    let blocks: Vec<(usize, usize, BlockKind)> = syntax.blocks().map(|(s, b)| (s, b.len(), b.kind())).collect();
    assert_eq!(blocks, [(0, 2, BlockKind::Blank), (2, 7, BlockKind::Paragraph), (9, 4, BlockKind::Heading { level: 1, setext: false })]);
}

#[test]
fn block_lookup_by_offset_and_index() {
    let syntax = parse("a\n\nb\n\nc");
    assert_eq!(syntax.block_at(0).map(|(i, s, _)| (i, s)), Some((0, 0)));
    assert_eq!(syntax.block_at(3).map(|(i, s, _)| (i, s)), Some((1, 3)));
    assert_eq!(syntax.block_at(6).map(|(i, s, _)| (i, s)), Some((2, 6)));
    assert_eq!(syntax.block_at(7).map(|(i, s, _)| (i, s)), Some((2, 6)), "the end belongs to the last block");
    assert_eq!(syntax.block(1).map(|(s, _)| s), Some(3));
    assert!(syntax.block(3).is_none());
    assert!(parse("").block_at(0).is_none());
}

// --- The oracle on hand-picked edits, each a hazard from `parsing.md` §5.1. ---

fn edits(doc: &str, steps: &[(usize, usize, &str)]) -> (Text, Syntax) {
    let mut text = Text::from_str(doc);
    let mut syntax = Syntax::parse(&text);
    for &(from, to, insert) in steps {
        (text, syntax) = edit(&text, &syntax, from, to, insert);
    }
    (text, syntax)
}

#[test]
fn hazards_match_a_full_parse() {
    let docs = [
        "para one\n\n# head\n\npara two\nline\n\n- a\n- b\n\n    code\n\n> q\n\n| t |\n|---|\n\nend\n",
        "a $x$ b $5 and $10\n\n$$\nx \\\\ y\n$$\n\n- $a_1$\n\n```math\nz\n```\n",
    ];
    for doc in docs {
        let len = doc.len();
        for at in (0..=len).filter(|&i| doc.is_char_boundary(i)) {
            for token in HAZARDS {
                edits(doc, &[(at, at, token)]);
            }
            if at < len {
                edits(doc, &[(at, at + 1, "")]);
            }
        }
    }
}

#[test]
fn an_unclosed_fence_swallows_to_the_end_and_closing_it_gives_it_back() {
    let (text, syntax) = edits("a\n\nb\n\n# c\n", &[(0, 0, "```\n")]);
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Code { fenced: true });
    assert_eq!(syntax.len_blocks(), 1);
    // "```\na\n\nb\n\n# c\n": close the fence after `b`'s line.
    let (_, syntax) = edit(&text, &syntax, 9, 9, "```\n");
    let kinds: Vec<BlockKind> = syntax.blocks().map(|(_, b)| b.kind()).collect();
    assert_eq!(kinds, [BlockKind::Code { fenced: true }, BlockKind::Heading { level: 1, setext: false }]);
    assert!(syntax.blocks().next().unwrap().1.closed());
}

#[test]
fn a_definition_typed_later_turns_earlier_brackets_into_links() {
    let (_, syntax) = edits("see [a] here\n\nmore\n", &[(19, 19, "\n[a]: /u\n")]);
    let links = syntax.blocks().flat_map(|(_, b)| b.spans().iter().filter(|s| s.kind == SpanKind::Link)).count();
    assert_eq!(links, 1);
}

#[test]
fn frontmatter_appears_and_goes_with_its_closing_line() {
    let (text, syntax) = edits("---\nk: v\n\nbody\n", &[(9, 9, "---\n")]);
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
    let (_, syntax) = edit(&text, &syntax, 9, 13, "");
    assert_ne!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
}

#[test]
fn typing_in_frontmatter_keeps_the_body() {
    let (_, syntax) = edits("---\nk: v\n---\n\n# h\n", &[(6, 6, "x"), (4, 4, "\n")]);
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
}

#[test]
fn crlf_and_cr_documents() {
    edits("a\r\n\r\n- b\r\n- c\r\n\r\n```\r\nx\r\n```\r\n", &[(0, 0, "x"), (7, 7, "\r\n"), (3, 5, "")]);
    edits("a\r\rb\r\r# c\r", &[(1, 1, "x"), (3, 3, "\r")]);
}

// --- Locality (the floor from Lezer's tests): one character in a paragraph reparses that block and the one
// before it, no more. ---

#[test]
fn a_keystroke_in_a_paragraph_reparses_only_its_block() {
    let mut doc = String::new();
    for i in 0..200 {
        doc.push_str(&format!("Paragraph {i} with *some* words.\n\n"));
    }
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let at = doc.find("Paragraph 100").unwrap() + 5;
    let (_, after) = edit(&text, &syntax, at, at, "x");
    let reparse = after.last_reparse().unwrap();
    assert!(!reparse.full);
    assert!(reparse.old_blocks.len() <= 2, "{reparse:?}");
    assert!(reparse.window.len() < 80, "{reparse:?}");
}

#[test]
fn a_keystroke_on_a_code_blocks_last_line_reparses_only_that_block() {
    // Typora 1.10 "Fix typing on last line of code block may make the app hangs": typing at a fence's last line,
    // closed or (at the end of the document) not, stays local and keeps the parse exact.
    let mut doc = String::new();
    for i in 0..200 {
        doc.push_str(&format!("Paragraph {i} with *some* words.\n\n"));
    }
    doc.push_str("```rust\nfn main() {}\nlet x = 1;\n```\n\nafter\n");
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let at = doc.find("let x = 1;").unwrap() + "let x = 1;".len();
    let (_, after) = edit(&text, &syntax, at, at, "x");
    let reparse = after.last_reparse().unwrap();
    assert!(!reparse.full);
    assert!(reparse.old_blocks.len() <= 2, "{reparse:?}");
    // An unclosed fence at the end: its last line is the document's.
    let open = format!("{}```\ncode", "Paragraph with words.\n\n".repeat(200));
    let mut doc = Text::from_str(&open);
    let mut syntax = Syntax::parse(&doc);
    for c in ["x", "y", "\n", "z"] {
        let at = doc.len();
        (doc, syntax) = edit(&doc, &syntax, at, at, c);
        let reparse = syntax.last_reparse().unwrap();
        assert!(!reparse.full && reparse.old_blocks.len() <= 2, "{c:?}: {reparse:?}");
    }
}

#[test]
fn a_byte_order_mark_before_a_heading_keeps_it() {
    // Typora 0.9.90 "UTF-8 BOM": a file saved with a BOM keeps it (I1) and reads as the same blocks.
    let syntax = parse("\u{feff}# Title\n\nbody\n");
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Heading { level: 1, setext: false });
}

#[test]
fn a_byte_order_mark_before_frontmatter_keeps_it() {
    let syntax = parse("\u{feff}---\nk: v\n---\n\nbody\n");
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
}

#[test]
fn a_byte_order_mark_follows_edits_like_a_full_parse() {
    // Typed into the frontmatter after a BOM, and a BOM put before a `---` line: the window parse agrees.
    let (_, syntax) = edits("\u{feff}---\nk: v\n---\n\nbody\n", &[(9, 9, "x")]);
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
    let (_, syntax) = edits("---\nk: v\n---\n", &[(0, 0, "\u{feff}")]);
    assert_eq!(syntax.blocks().next().unwrap().1.kind(), BlockKind::Frontmatter);
    // Later in the document a BOM is text, even at the start of the window a reparse reads (pulldown drops
    // one that starts its input). Found by the edit-script fuzzer.
    edits("\n\n\n- [ ] -->>===😀[a]", &[(1, 3, "\u{feff}---")]);
    edits("a\n\nb\n", &[(3, 3, "\u{feff}---")]);
}

#[test]
fn block_ids_survive_edits_elsewhere_and_in_the_block() {
    let doc = "a\n\nb\n\nc\n\nd\n";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let ids: Vec<BlockId> = syntax.blocks().map(|(_, b)| b.id()).collect();
    let (_, after) = edit(&text, &syntax, 3, 3, "xx");
    let after_ids: Vec<BlockId> = after.blocks().map(|(_, b)| b.id()).collect();
    assert_eq!(ids, after_ids, "the edited block keeps its id, and so do the others");
    let (_, split) = edit(&text, &syntax, 4, 4, "\n\nnew");
    let split_ids: Vec<BlockId> = split.blocks().map(|(_, b)| b.id()).collect();
    assert_eq!(split_ids.len(), 5);
    assert!(ids.iter().all(|id| split_ids.contains(id)), "{ids:?} {split_ids:?}");
}

// --- Containment (D23). ---

#[test]
fn a_panicking_parse_shows_its_window_as_plain_paragraphs_and_editing_goes_on() {
    fault_injection::fault_on(Some("\u{1}BOOM"));
    // The fault is on the paragraph's second line: an edit to the heading reads only the paragraph's first.
    let doc = Text::from_str("# fine\n\n**bold**\n\u{1}BOOM\n\nmore *text*\n");
    let syntax = Syntax::parse(&doc);
    assert!(syntax.fault().is_some());
    assert!(syntax.blocks().all(|(_, b)| b.spans().is_empty() && b.kind() == BlockKind::Paragraph));
    assert_tiles(&syntax, &doc);
    // An edit whose window doesn't hold the fault parses normally there.
    let changes = ChangeSet::of([Edit::insert(6, "x")], doc.len());
    let new = changes.apply(&doc);
    let after = syntax.update(&doc, &new, &changes);
    assert!(after.fault().is_none());
    assert_eq!(after.blocks().next().unwrap().1.kind(), BlockKind::Heading { level: 1, setext: false });
    fault_injection::fault_on(None);
}

#[test]
fn deep_nesting_parses_on_a_small_stack() {
    // Deep enough that recursion per level would overflow 256 KB; small enough for a debug build.
    let inputs = [
        "> ".repeat(5_000) + "x",
        "[".repeat(5_000),
        "*".repeat(5_000) + "x" + &"*".repeat(5_000),
        (0..400).map(|i| format!("{}- x\n", "  ".repeat(i))).collect::<String>(),
        "`".repeat(5_000),
        "<".repeat(5_000),
    ];
    for input in inputs {
        let handle = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let doc = Text::from_str(&input);
                let syntax = Syntax::parse(&doc);
                syntax.len() == doc.len()
            })
            .unwrap();
        assert!(handle.join().unwrap());
    }
}

/// Doubling the input must not much more than double the time (D23's super-linearity layer). Release only:
/// debug timings are noise.
#[test]
#[cfg_attr(debug_assertions, ignore = "timing; run with --release")]
fn no_pattern_is_super_linear() {
    let patterns = [
        "a ", "*a ", "**", "[a](", "[", "![", "<a ", "`", "~~", "==", "- ", "> ", "1. ", "| a ", "\\*", "<!--", "[a]: b\n",
        "_a", "a_", "<mark>", "](", "https://a.b ", "![[a.png", "\n", "    ", "&amp;", "<http://", "*a*", "[]",
        // The HTML subset: unclosed opens pile a stack per leaf; closes search it.
        "<sub>", "</sub>", "<u><sup>", "<br>", "<img src=a ", "<sub></u>", "<u><sub></sup>",
        // Found quadratic while building this: one long line of nested quotes, of `<mark`, of `==`, of embeds,
        // of trailing brackets.
        "<mark ", "==a", "![[", "https://a)", "> - ", "- > ",
        // GitHub autolinks: failing candidates must not rescan.
        "www.", "http://", "a@", "mailto:*", "a@b.", "www.a_b.", "http://a_",
        // Math: unclosed dollars, braces (pulldown tracks brace depth for `$`), digits after a close.
        "$", "$a", "$a$", "$a$1", "$$", "$$a", "{", "}", "${", "$}", "{$", "\\$",
    ];
    for pattern in patterns {
        // The best of five runs, so a scheduling hiccup (other tests run in parallel) doesn't read as growth.
        let time = |n: usize| {
            let doc = Text::from_str(&pattern.repeat(n));
            // The fastest of nine: the suite runs this beside thousands of property cases on every core.
            (0..9)
                .map(|_| {
                    let start = Instant::now();
                    let _ = Syntax::parse(&doc);
                    start.elapsed().as_secs_f64()
                })
                .fold(f64::MAX, f64::min)
        };
        // Big enough that the small run takes 10 ms (below that, allocator effects dominate), but no more than
        // 2 MB of text: past the caches, memory alone grows faster than linearly, and every quadratic pattern
        // found so far showed long before that.
        let mut n = 20_000;
        while time(n) < 0.01 && pattern.len() * n * 4 <= 2 << 20 {
            n *= 4;
        }
        let small = time(n);
        let large = time(2 * n);
        // When the size cap stops the run short of 10 ms, scheduling noise can triple a sub-millisecond time;
        // a quadratic pattern at this size costs far more than a few milliseconds extra.
        assert!(large / small < 3.0 || large - small < 0.005, "{pattern:?}: {small:.4}s for {n}, {large:.4}s for {}", 2 * n);
    }
}

// --- The spec sweep: every CommonMark and GFM example, every offset, every hazard token (D7, I9). ---

const HAZARDS: &[&str] = &[
    "\n", "\n\n", "\r\n", "\r", ">", "x", "-", "```", "~~~", "    ", "\t", "<!--", "-->", "<div>", "<script>", "- ", "* ", "1. ", "2) ",
    "> ", "|", "|---|", "---", "===", "[a]: /u", "[a]", "[^a]", "$$", "==", "<mark>", "`", "*", "_", "[", "]", "(", ")", "![[a.png]]",
    "https://x.y", "www.x.y", "a@b.c", "[[a|b]]", "[[", "]]", "\u{c}", "$", "$x$", "5", " ", "{", "}", "\\", "```math\n",
];

fn examples(spec: &str) -> Vec<String> {
    let fence = "````````````````````````````````";
    let mut out = Vec::new();
    let mut lines = spec.lines();
    while let Some(line) = lines.next() {
        if line.starts_with(fence) && line.contains("example") {
            let mut md = String::new();
            for l in lines.by_ref() {
                if l == "." {
                    break;
                }
                md.push_str(l);
                md.push('\n');
            }
            out.push(md.replace('→', "\t"));
        }
    }
    out
}

fn all_examples() -> Vec<String> {
    let mut all = examples(include_str!("testdata/commonmark-spec.txt"));
    all.extend(examples(include_str!("testdata/gfm-extensions.txt")));
    all
}

fn sweep(stride: usize, tokens: &[&str]) {
    let all = all_examples();
    assert!(all.len() > 650, "{} examples", all.len());
    for doc in &all {
        let text = Text::from_str(doc);
        let syntax = Syntax::parse(&text);
        assert_tiles(&syntax, &text);
        for at in (0..=doc.len()).step_by(stride).filter(|&i| doc.is_char_boundary(i)) {
            for token in tokens {
                edit(&text, &syntax, at, at, token);
            }
            if at < doc.len() {
                let next = doc[at..].chars().next().map_or(at, |c| at + c.len_utf8());
                edit(&text, &syntax, at, next, "");
            }
        }
    }
}

#[test]
fn spec_sweep_sampled() {
    sweep(7, &["\n", "```", "- ", "[a]: /u", "    ", ">", "|---|", "$", "$$"]);
}

/// The whole sweep: ~700 examples × every offset × every hazard. `cargo test -p pile-markdown --release --
/// --ignored spec_sweep_full`.
#[test]
#[ignore = "minutes; run in release for the E1 gate"]
fn spec_sweep_full() {
    sweep(1, HAZARDS);
}

// --- Random edit scripts over hazard-rich documents, with the oracle after every step. ---

fn token() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        proptest::sample::select(HAZARDS),
        proptest::sample::select(&["a", "b c", "é", "😀", " ", "**b**", "[x](y)", "# ", "\n- [ ] ", "<!-- c -->", "\u{feff}", "$x$", "$\\frac{a}{b}$", "$$\nx\n$$", "1"][..]),
        // What a writer types at a line's start (W2, W3, W5).
        proptest::sample::select(&["-", "- ", "=", "===", "\n-", "\n- ", "\n---", "  - ", "1.", "1. ", "2. ", "#", "\n#", ">", "- [ ]", "- - -", "***", "```js"][..]),
        proptest::sample::select(&["<sub>", "</sub>", "<sup>", "</sup>", "<u>", "</u>", "</mark>", "<br>", "<br/>", "<img src=a.png>", "<SUB a=\"b\">", "\n<img src=b>\n"][..]),
    ]
}

/// Hazard tokens, sometimes after a byte order mark (row 120: frontmatter still opens after one).
fn doc_strategy() -> impl Strategy<Value = String> {
    (proptest::bool::ANY, proptest::collection::vec(token(), 0..40)).prop_map(|(bom, t)| format!("{}{}", if bom { "\u{feff}" } else { "" }, t.concat()))
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    #[test]
    fn random_edit_scripts_match_a_full_parse(
        doc in doc_strategy(),
        steps in proptest::collection::vec((0.0..=1.0f64, 0usize..6, proptest::collection::vec(token(), 0..3)), 1..12),
    ) {
        let mut text = Text::from_str(&doc);
        let mut syntax = Syntax::parse(&text);
        for (at, del, insert) in steps {
            let from = text.floor_char_boundary((at * text.len() as f64) as usize);
            let to = text.ceil_char_boundary((from + del).min(text.len()));
            (text, syntax) = edit(&text, &syntax, from, to, &insert.concat());
        }
    }
}

// --- The provisional line (W3, W5, I4′): read as typed, incrementally as fully. ---

/// [`edit`] with the line starting at `provisional` (in the new text) read as typed: the window reparse equals a
/// full parse of the same reading, and says which line it read differently (I9 with I4′).
fn edit_provisional(doc: &Text, syntax: &Syntax, from: usize, to: usize, insert: &str, provisional: Option<usize>) -> (Text, Syntax) {
    let changes = ChangeSet::of([Edit::replace(from..to, insert)], doc.len());
    let new = changes.apply(doc);
    let provisional = provisional.map(|p| new.line_at(p.min(new.len())).from);
    let inc = syntax.update_provisional(doc, &new, &changes, provisional);
    let full = Syntax::parse_provisional(&new, provisional);
    assert_eq!(
        (shape(&inc), inc.provisional()),
        (shape(&full), full.provisional()),
        "incremental ≠ full after replacing {from}..{to} of {:?} with {insert:?}, {provisional:?} read as typed (was {:?})\nnew: {:?}",
        doc.to_string(),
        syntax.provisional(),
        new.to_string()
    );
    assert_tiles(&inc, &new);
    (new, inc)
}

/// What a document's blocks are with the line starting at `at` read as typed: kinds, and whether it read
/// differently.
fn read_as_typed(doc: &str, at: usize) -> (Vec<BlockKind>, Option<usize>) {
    let syntax = Syntax::parse_provisional(&Text::from_str(doc), Some(at));
    (syntax.blocks().map(|(_, b)| b.kind()).collect(), syntax.provisional())
}

#[test]
fn a_bare_marker_is_paragraph_text() {
    let kinds = |doc: &str| parse(doc).blocks().map(|(_, b)| b.kind()).collect::<Vec<_>>();
    for bare in ["#", "######", "-", "*", "+", ">", "1.", "1)", "123456789."] {
        assert_eq!(kinds(bare), [BlockKind::Paragraph], "{bare:?}");
        assert_eq!(kinds(&format!("{bare}\nmore")), [BlockKind::Paragraph], "{bare:?} then text");
        assert_eq!(kinds(&format!("text\n{bare}")).len(), 1, "{bare:?} under text continues it");
    }
    // A space after it, or anything else, is the marker; ten digits never were one.
    assert_eq!(kinds("# "), [BlockKind::Heading { level: 1, setext: false }]);
    assert_eq!(kinds("- "), [BlockKind::List { ordered: false, tight: true }]);
    assert_eq!(kinds("> "), [BlockKind::Quote]);
    assert_eq!(kinds("1234567890."), [BlockKind::Paragraph]);
    // The quote's own blank lines, a setext underline and a rule are not bare markers.
    assert_eq!(kinds("> a\n>\n> b"), [BlockKind::Quote]);
    assert_eq!(kinds("a\n--"), [BlockKind::Heading { level: 2, setext: true }]);
    assert_eq!(kinds("---"), [BlockKind::Rule]);
    // Its span: the marker, in the block holding it.
    let syntax = parse("- a\n-\n\n>");
    let spans: Vec<(usize, Range<usize>)> = syntax
        .blocks()
        .flat_map(|(start, b)| b.spans().iter().filter(|s| s.kind == SpanKind::BareMarker).map(move |s| (start, s.range.clone())))
        .collect();
    assert_eq!(spans, [(0, 4..5), (7, 0..1)]);
}

#[test]
fn the_provisional_line_reads_as_typed() {
    let p = BlockKind::Paragraph;
    let h2 = BlockKind::Heading { level: 2, setext: true };
    let list = BlockKind::List { ordered: false, tight: true };
    let ordered = BlockKind::List { ordered: true, tight: true };
    // A setext underline is text, the line above stays a paragraph. (A lone `-` never is one, W11: nothing to hold.)
    for underline in ["--", "---", "=", "===", "  ---  "] {
        assert_eq!(read_as_typed(&format!("something\n{underline}"), 10), (vec![p], Some(10)), "{underline:?}");
    }
    assert_eq!(read_as_typed("something\n-", 10), (vec![p], None));
    assert_eq!(parse("something\n---").blocks().next().map(|(_, b)| b.kind()), Some(h2));
    // A thematic break is text.
    for rule in ["---", "***", "___", "- - -", "* * *"] {
        assert_eq!(read_as_typed(&format!("a\n\n{rule}\n\nb"), 3), (vec![p, p, p], Some(3)), "{rule:?}");
    }
    // An opening fence is text: nothing below changes.
    for fence in ["```", "```js", "~~~", "````"] {
        assert_eq!(read_as_typed(&format!("Intro\n\n{fence}\n\nOutro"), 7), (vec![p, p, p], Some(7)), "{fence:?}");
    }
    // An empty item under text is an item: `*`, `+`, `1.`, `1)`; not `2.`. `- ` already is one as the bytes read (W11).
    for (item, kind) in [("* ", list), ("+ ", list), ("1. ", ordered), ("1) ", ordered)] {
        assert_eq!(read_as_typed(&format!("something\n{item}"), 10), (vec![p, kind], Some(10)), "{item:?}");
    }
    assert_eq!(read_as_typed("something\n- ", 10), (vec![p, list], None));
    assert_eq!(read_as_typed("something\n2. ", 10), (vec![p], None));
    // A box needs its space; ending its line, `- [ ]` is an item's text, followed by its line break too.
    let item_text = |doc: &str| Syntax::parse_provisional(&Text::from_str(doc), Some(0)).blocks().next().map(|(_, b)| b.nodes().to_vec());
    assert!(item_text("- [ ]\n").is_some_and(|nodes| nodes.iter().any(|n| n.kind == NodeKind::Item { task: None })));
    assert!(parse("- [ ]\n").blocks().next().is_some_and(|(_, b)| b.nodes().iter().any(|n| n.kind == NodeKind::Item { task: Some(false) })));
    // In containers: a quote, an item (B3: an empty nested `- ` is an item as the bytes read, W11).
    assert_eq!(read_as_typed("> something\n> ---", 12), (vec![BlockKind::Quote], Some(12)));
    let nested = Syntax::parse_provisional(&Text::from_str("- fruit\n  - "), Some(8));
    let items = nested.blocks().map(|(_, b)| b.nodes().iter().filter(|n| matches!(n.kind, NodeKind::Item { .. })).count()).collect::<Vec<_>>();
    assert_eq!((items, nested.provisional()), (vec![2], None));
    // A line with nothing to hold reads as its bytes: no line is reported.
    assert_eq!(read_as_typed("something\nplain", 10), (vec![p], None));
    assert_eq!(read_as_typed("# Title", 0), (vec![BlockKind::Heading { level: 1, setext: false }], None));
}

/// W11 (Sahil, 2026-10-26: `- ` typed under a line made it a heading): a lone `-`, with or without spaces after
/// it, is never a setext underline. `- ` is an empty item, which interrupts the paragraph above; `-` is text
/// (W2). Two or more dashes, and `=`, still underline, in a file written elsewhere too; `*`, `+` and `1.` read as
/// CommonMark reads them.
#[test]
fn a_lone_dash_is_never_a_setext_underline() {
    let kinds = |doc: &str| parse(doc).blocks().map(|(_, b)| b.kind()).collect::<Vec<_>>();
    let p = BlockKind::Paragraph;
    let list = BlockKind::List { ordered: false, tight: true };
    let h = |level| BlockKind::Heading { level, setext: true };
    for dash in ["- ", "-  ", "-\t", " - ", "   - ", "- \r\n"] {
        assert_eq!(kinds(&format!("something\n{dash}")), [p, list], "{dash:?}");
        assert_eq!(kinds(&format!("two\nlines\n{dash}")), [p, list], "{dash:?}");
    }
    assert_eq!(kinds("something\n-"), [p]);
    assert_eq!(kinds("something\n-\nmore"), [p]);
    assert_eq!(kinds("something\n- \n- b"), [p, BlockKind::List { ordered: false, tight: true }]);
    // In a quote and in an item: an item there, the line above unchanged.
    let nodes = |doc: &str| parse(doc).blocks().flat_map(|(_, b)| b.nodes().iter().map(|n| n.kind).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert!(!nodes("> something\n> - ").iter().any(|k| matches!(k, NodeKind::Heading { .. })));
    assert!(nodes("> something\n> - ").iter().any(|k| matches!(k, NodeKind::Item { .. })));
    assert_eq!(nodes("- fruit\n  - ").iter().filter(|k| matches!(k, NodeKind::Item { .. })).count(), 2);
    // Real underlines: two dashes or more, any `=`.
    for (underline, level) in [("--", 2), ("---", 2), ("--  ", 2), ("----------", 2), ("=", 1), ("===", 1)] {
        assert_eq!(kinds(&format!("Title\n{underline}")), [h(level)], "{underline:?}");
    }
    // Other empty items under text read as CommonMark says: paragraph text.
    for item in ["* ", "+ ", "1. "] {
        assert_eq!(kinds(&format!("something\n{item}")), [p], "{item:?}");
    }
}

#[test]
fn moving_the_provisional_line_reads_only_its_blocks() {
    let doc = Text::from_str(&format!("{}something\n---\n\n{}", "para\n\n".repeat(50), "tail\n\n".repeat(50)));
    let at = doc.to_string().find("---").unwrap();
    let none = ChangeSet::empty(doc.len());
    let committed = Syntax::parse(&doc);
    let typing = committed.update_provisional(&doc, &doc, &none, Some(at));
    assert_eq!((shape(&typing), typing.provisional()), (shape(&Syntax::parse_provisional(&doc, Some(at))), Some(at)));
    let reparse = typing.last_reparse().unwrap();
    assert!(!reparse.full && reparse.new_blocks.len() <= 3, "{reparse:?}");
    let left = typing.update_provisional(&doc, &doc, &none, None);
    assert_eq!((shape(&left), left.provisional()), (shape(&committed), None));
    // An edit elsewhere keeps the line read as typed.
    let (_, kept) = edit_provisional(&doc, &typing, 0, 0, "x", Some(at + 1));
    assert_eq!(kept.provisional(), Some(at + 1));
}

/// Every CommonMark and GFM example with each of its lines read as typed, committed again, and typed on.
fn provisional_sweep(tokens: &[&str]) {
    for doc in &all_examples() {
        let text = Text::from_str(doc);
        let syntax = Syntax::parse(&text);
        for n in 0..text.line_count() {
            let line = text.line(n);
            let (_, typing) = edit_provisional(&text, &syntax, 0, 0, "", Some(line.from));
            let (_, committed) = edit_provisional(&text, &typing, 0, 0, "", None);
            assert_eq!(shape(&committed), shape(&syntax));
            for token in tokens {
                edit_provisional(&text, &typing, line.to, line.to, token, Some(line.from));
            }
        }
    }
}

#[test]
fn spec_examples_with_a_provisional_line_match_a_full_parse() {
    provisional_sweep(&["-", " ", "```", "=", "\n"]);
}

/// Every example, every line, every hazard. `cargo test -p pile-markdown --release -- --ignored
/// spec_provisional_sweep_full`.
#[test]
#[ignore = "minutes; run in release"]
fn spec_provisional_sweep_full() {
    provisional_sweep(HAZARDS);
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    #[test]
    fn random_edit_scripts_with_a_provisional_line_match_a_full_parse(
        doc in doc_strategy(),
        steps in proptest::collection::vec(
            (0.0..=1.0f64, 0usize..6, proptest::collection::vec(token(), 0..3), proptest::option::of(0.0..=1.0f64)),
            1..12,
        ),
    ) {
        let mut text = Text::from_str(&doc);
        let mut syntax = Syntax::parse(&text);
        for (at, del, insert, provisional) in steps {
            let from = text.floor_char_boundary((at * text.len() as f64) as usize);
            let to = text.ceil_char_boundary((from + del).min(text.len()));
            let insert = insert.concat();
            let new_len = text.len() - (to - from) + insert.len();
            let provisional = provisional.map(|p| (p * new_len as f64) as usize);
            (text, syntax) = edit_provisional(&text, &syntax, from, to, &insert, provisional);
        }
    }
}

// --- Large documents (D7, I10): a widening parse past the limit runs in the background. ---

#[test]
fn an_unclosed_fence_in_a_large_document_goes_stale_until_a_background_parse() {
    let doc: String = (0..50).map(|i| format!("para {i}\n\n")).collect();
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let changes = ChangeSet::of([Edit::insert(0, "```\n")], text.len());
    let new = changes.apply(&text);
    let after = syntax.update_with_limit(&text, &new, &changes, 100, None);
    assert!(after.is_stale());
    assert_tiles(&after, &new);
    let adopted = after.adopt(&Syntax::parse(&new));
    assert!(!adopted.is_stale());
    assert_eq!(shape(&adopted), shape(&Syntax::parse(&new)));
}

// --- Through EditorState: the syntax follows every transaction, undo and outside edits included. ---

mod state {
    use std::sync::Arc;

    use super::*;
    use crate::history::{redo, undo};
    use crate::state::{Config, EditorState};
    use crate::transaction::{Effect, Input, Origin, TransactionSpec, UserEvent};

    fn matches_full(state: &EditorState) {
        assert_eq!(crate::syntax_shape(state.syntax()), crate::syntax_shape(&crate::full_parse(state)), "doc {:?}", state.doc().to_string());
    }

    #[test]
    fn the_syntax_follows_typing_undo_and_outside_edits() {
        let mut state = EditorState::new(Text::from_str("# Title\n\nsome *text*\n"), Arc::new(Config::default()));
        for (at, insert) in [(20, "\n\n- a"), (25, "\n- [x] b"), (0, "```\n"), (4, "x")] {
            state = state.update(TransactionSpec::edits([Edit::insert(at, insert)])).state();
            matches_full(&state);
        }
        state = state.update(TransactionSpec::edits([Edit::insert(0, "> ")]).with_origin(Origin::external())).state();
        matches_full(&state);
        while let Some(tr) = undo(&state) {
            state = tr.state();
            matches_full(&state);
        }
        while let Some(tr) = redo(&state) {
            state = tr.state();
            matches_full(&state);
        }
    }

    #[test]
    fn with_parsing_off_the_document_stays_plain_paragraphs() {
        // Files that aren't Markdown and files over the size limit (`Config::parse`): nothing styled, ever.
        let plain = |state: &EditorState| {
            assert!(!state.syntax().is_stale(), "no background parse is wanted");
            assert_eq!(shape(state.syntax()), shape(&Syntax::plain(state.doc())), "doc {:?}", state.doc().to_string());
            assert!(state.syntax().blocks().all(|(_, b)| b.spans().is_empty() && matches!(b.kind(), BlockKind::Paragraph | BlockKind::Blank)));
        };
        let config = Config { parse: false, ..Config::default() };
        let mut state = EditorState::new(Text::from_str("---\nid: x\n---\n# not a heading\n\n- nor a list\n"), Arc::new(config.clone()));
        plain(&state);
        for (at, insert) in [(0, "**"), (20, "\n\n```\n"), (3, "\n\n")] {
            state = state.update(TransactionSpec::edits([Edit::insert(at, insert)])).state();
            plain(&state);
        }
        // Turned on, the same document parses.
        let parsed = state.reconfigure(Arc::new(Config { parse: true, ..config }));
        matches_full(&parsed);
    }

    #[test]
    fn a_large_document_parses_in_the_background_and_a_late_parse_is_dropped() {
        let config = Arc::new(Config { sync_parse_limit: 64, ..Config::default() });
        let doc: String = (0..20).map(|i| format!("para *{i}*\n\n")).collect();
        let state = EditorState::new(Text::from_str(&doc), config);
        assert!(state.syntax().is_stale());
        assert!(state.syntax().blocks().all(|(_, b)| b.spans().is_empty()), "plain until parsed");

        // A parse of the document as it is lands.
        let parsed = Arc::new(Syntax::parse(state.doc()));
        let effect = |syntax: &Arc<Syntax>| Effect::SyntaxParsed { doc: state.doc().clone(), syntax: syntax.clone() };
        let landed = state.update(TransactionSpec::effects([effect(&parsed)])).state();
        assert!(!landed.syntax().is_stale());
        matches_full(&landed);

        // One arriving after an edit is dropped.
        let edited = state.update(TransactionSpec::edits([Edit::insert(0, "x")])).state();
        let late = edited.update(TransactionSpec::effects([effect(&parsed)])).state();
        assert!(late.syntax().is_stale());

        // So is one for another branch with the same version and length: states are values and can fork.
        let a = state.update(TransactionSpec::edits([Edit::replace(0..1, "#")])).state();
        let b = state.update(TransactionSpec::edits([Edit::replace(0..1, "q")])).state();
        assert_eq!((a.version(), a.doc().len()), (b.version(), b.doc().len()));
        let for_a = Effect::SyntaxParsed { doc: a.doc().clone(), syntax: Arc::new(Syntax::parse(a.doc())) };
        assert!(b.update(TransactionSpec::effects([for_a])).state().syntax().is_stale());
    }

    #[test]
    fn a_background_parse_lands_as_the_reading_of_the_line_being_typed() {
        let config = Arc::new(Config { sync_parse_limit: 2000, ..Config::default() });
        let doc: String = (0..400).map(|i| format!("para *{i}*\n\n")).collect();
        let state = EditorState::new(Text::from_str(&doc), config);
        assert!(state.syntax().is_stale());
        // `---` typed under the first paragraph, before any parse landed.
        let at = "para *0*".len();
        let opened = state.update(TransactionSpec::edits([Edit::insert(at, "\n")])).state();
        let typed = opened
            .update(
                TransactionSpec::edits([Edit::insert(at + 1, "---")])
                    .with_selection(crate::Selection::cursor(at + 4))
                    .with_user_event(UserEvent::Input(Input::Type)),
            )
            .state();
        assert_eq!(typed.provisional().map(|p| p.line), Some(at + 1));
        // A parse started before the line was typed on, or with it, lands as the reading of the line being typed.
        for line in [None, Some(at + 1)] {
            let parsed = Arc::new(Syntax::parse_provisional(typed.doc(), line));
            let landed = typed.update(TransactionSpec::effects([Effect::SyntaxParsed { doc: typed.doc().clone(), syntax: parsed }])).state();
            matches_full(&landed);
            assert!(landed.syntax().last_reparse().is_some_and(|r| r.full && r.new_blocks.len() == landed.syntax().len_blocks()));
            assert_eq!(landed.syntax().provisional(), Some(at + 1));
        }
    }

    proptest! {
        #![proptest_config(crate::proptest_config(100))]

        /// Typing (the line becomes provisional), moving, undo, redo and outside edits.
        #[test]
        fn edits_undo_and_redo_keep_the_syntax_exact(
            doc in doc_strategy(),
            steps in proptest::collection::vec((0u8..5, 0.0..=1.0f64, 0usize..5, proptest::collection::vec(token(), 0..3)), 1..15),
        ) {
            let mut config = Config::default();
            config.history.grouping = crate::history::Grouping::Off;
            let mut state = EditorState::new(Text::from_str(&doc), Arc::new(config));
            for (op, at, del, insert) in steps {
                let text = state.doc();
                let from = text.floor_char_boundary((at * text.len() as f64) as usize);
                let to = text.ceil_char_boundary((from + del).min(text.len()));
                let insert = insert.concat();
                state = match op {
                    0 => undo(&state).map_or(state.clone(), |tr| tr.state()),
                    1 => redo(&state).map_or(state.clone(), |tr| tr.state()),
                    2 => {
                        let typed = TransactionSpec::edits([Edit::replace(from..to, insert.as_str())])
                            .with_selection(crate::Selection::cursor(from + insert.len()))
                            .with_user_event(UserEvent::Input(Input::Type));
                        state.update(typed).state()
                    }
                    3 => state.update(TransactionSpec::edits([Edit::replace(from..to, insert.as_str())]).with_origin(Origin::external())).state(),
                    _ => state.update(TransactionSpec::select(crate::Selection::cursor(from))).state(),
                };
                matches_full(&state);
            }
        }
    }
}

// --- Lezer's incremental tests (`@lezer/markdown` `test/test-incremental.ts`), on its fixture, and the cases that
// shaped pile's window rule (`parsing.md` §7.2). ---

const LEZER_DOC: &str = "
Header
---
One **two**
three *four*
five.

> Start of quote
>
> 1. Nested list
>
> 2. More content
>    inside the [list][link]
>
>    Continued item
>
>    ~~~
>    Block of code
>    ~~~
>
> 3. And so on

[link]: /ref
[another]: /one
And a final paragraph.
  ***  
The end.
";

/// Applies several edits at once (each against the old text) and checks the result against a full parse.
fn multi_edit(doc: &Text, syntax: &Syntax, edits: Vec<Edit>) -> (Text, Syntax) {
    let changes = ChangeSet::of(edits, doc.len());
    let new = changes.apply(doc);
    let inc = syntax.update(doc, &new, &changes);
    assert_eq!(shape(&inc), shape(&Syntax::parse(&new)), "incremental ≠ full for {changes:?} on {:?}", doc.to_string());
    assert_tiles(&inc, &new);
    (new, inc)
}

/// The share of the old document's bytes in blocks the update kept as they were (Lezer's `overlap`).
fn reused(before: &Syntax, after: &Syntax) -> f64 {
    let replaced = after.last_reparse().map_or(0..before.len_blocks(), |r| r.old_blocks.clone());
    let kept: usize = before.blocks().enumerate().filter(|(i, _)| !replaced.contains(i)).map(|(_, (_, b))| b.len()).sum();
    kept as f64 / before.len().max(1) as f64
}

#[test]
fn lezer_named_edits() {
    let text = Text::from_str(LEZER_DOC);
    let syntax = Syntax::parse(&text);
    // "can produce the proper tree" / "reuses nodes": `three` becomes `bears`.
    let at = LEZER_DOC.find("three").unwrap();
    let (_, after) = edit(&text, &syntax, at, at + 5, "bears");
    assert!(reused(&syntax, &after) > 0.8, "{}", reused(&syntax, &after));
    for (from, to, insert) in [
        (82, 83, ""),    // deleting a quote mark
        (249, 251, ""),  // a change in a post-linkref paragraph
        (230, 231, ""),  // a change in paragraph-adjacent linkrefs
        (150, 167, ""),  // a change directly after a block
        (207, 213, ""),  // deleting a blank line after a paragraph
        (264, 265, ""),  // removing paragraph-breaking markup
        (190, 191, ""),
        (30, 30, "hi\n\nyou"),
    ] {
        edit(&text, &syntax, from, to, insert);
    }
    // Adding to a quoted block: two inserts at once.
    multi_edit(&text, &syntax, vec![Edit::insert(37, "> "), Edit::insert(45, "> ")]);
}

#[test]
fn a_large_document_reuses_nearly_everything() {
    let doc = LEZER_DOC.repeat(50);
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let mid = text.floor_char_boundary(doc.len() / 2);
    let (_, after) = edit(&text, &syntax, mid, mid, "a\n\nb");
    assert!(reused(&syntax, &after) > 0.9, "{}", reused(&syntax, &after));
}

#[test]
fn continued_indented_code_and_lists_across_blank_lines() {
    let code = "\nOne paragraph to create a bit of string length here\n\n    Code\n    Block\n\n\n\nAnother paragraph that is long enough to create a fragment\n";
    edits(code, &[(76, 76, "    ")]);
    let list = "\nOne paragraph to create a bit of string length here\n\n * List\n\n\n\nMore content\n\nAnother paragraph that is long enough to create a fragment\n";
    edits(list, &[(65, 65, " * ")]);
}

#[test]
fn blocks_before_a_list_are_reused_when_typing_after_it() {
    // Lezer's "can reuse regular blocks before a continuable block": only the list is re-read.
    let doc = "A reusable paragraph\n\n".repeat(50) + "- etc\n\n";
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let (_, after) = edit(&text, &syntax, doc.len(), doc.len(), "x");
    assert!(reused(&syntax, &after) > 0.85, "{}", reused(&syntax, &after));
    assert!(after.last_reparse().unwrap().old_blocks.len() <= 2, "{:?}", after.last_reparse());
}

#[test]
fn a_chain_of_labels_and_lists_is_not_re_read_whole() {
    // pile's docs alternate "**Label:**" paragraphs with lists; the first build stepped back through all of them
    // (a 21 KB window for one keystroke).
    let doc = "**Label:**\n\n- a\n- b\n\n".repeat(100) + "Last paragraph.\n";
    let text = Text::from_str(&doc);
    let syntax = Syntax::parse(&text);
    let at = doc.len() - 3;
    let (_, after) = edit(&text, &syntax, at, at, "x");
    let reparse = after.last_reparse().unwrap();
    assert!(reparse.old_blocks.len() <= 3, "{reparse:?}");
    assert!(reparse.window.len() < 40, "{reparse:?}");
}

#[test]
fn a_fence_at_the_end_keeps_its_id_after_a_list_edit() {
    // Lezer's "can reuse nodes at the end of the document".
    let doc = "* List item\n\n~~~js\nfunction foo() {\n  return false\n}\n~~~\n";
    let text = Text::from_str(doc);
    let syntax = Syntax::parse(&text);
    let fence = syntax.blocks().last().unwrap().1.id();
    let (_, after) = edit(&text, &syntax, 11, 11, "\n* ");
    assert_eq!(after.blocks().last().unwrap().1.id(), fence);
    assert!(!after.last_reparse().unwrap().old_blocks.contains(&(syntax.len_blocks() - 1)));
}

#[test]
fn window_rule_regressions() {
    // Found by the `edits` fuzzer: a definition typed above another with the same label. Duplicates are invisible
    // to the parser, so both lines are one definitions block, not two.
    edits("\n[a]: /u<mark>", &[(0, 0, "[a]: /u\n")]);
    // A table header interrupts the paragraph above only because of its delimiter row: breaking the row gives
    // the header back to the paragraph, so the paragraph two lines above the edit is re-read too.
    edits("Hello World\n| abc | def |\n| --- | --- |\n| bar | baz |\n", &[(28, 28, "\n")]);
    // An edit in the blank lines between two blocks.
    edits("para\n\n\n\nnext\n", &[(6, 6, "# h\n"), (6, 6, "    code")]);
    // A document whose last line has no line break.
    edits("a\n\nb", &[(3, 4, "c"), (3, 3, "- ")]);
    // Found by the `edits` fuzzer: a form feed is blank to pulldown, so it joins the blank lines before it.
    edits("\r\n", &[(2, 2, "\u{c}")]);
    edits("a\n\nb\n", &[(2, 2, "\u{c}\n"), (5, 5, "\u{b}")]);
    edits("\n[\na]: /u\n[a]: /u> [a]: /u", &[(0, 0, "> > ")]);
    edits("[a]: /u1\r\r\u{0}\rX0\r\r\r\r[a]: /ux*``5A\n    [[ \n\u{b}\u{8}\u{1b})\u{0}\r\"* ", &[(48, 49, "> > > ((![[a.png]]- ![[a.png]]```[a]: /u`````````<mark>[a]: /u> ")]);
    edits("[\n2) a]: /\n2) \n\n\n\u{c}2) \r[a]: /u\r\r\r\r\r\u{b}\n2)\n\n*\n\n\n2)\n\n\u{c}\r[a]: /u\r\r\r\r\r\n\r\r\r\r\r\n\n\n\u{c}\r[a]: /u\r\r\r\r\r   \n\n\n\r\r\r\r\r\\[[\n\n", &[(17, 60, "")]);
    // A vertical tab after `<script` opens a kind 1 HTML block, as pulldown reads it: unclosed, it holds the
    // blank lines after it.
    edits("<script\u{b}\n\n\n", &[(10, 11, "\u{c}1. [a]: /u```![[")]);
    edits("[a]: /u\n*\r\r\r\r\n[[[[[[[[[[[a]: /u```![[\\```", &[(7, 7, "\n")]);
    edits("\n*r|\n-\n\n[a]: /u[ar|\n-\n]]\n", &[(25, 25, "2) ")]);
    edits("[a]: /u*\n\n<mark>\r\n______\u{1}\0\0\u{3}________________[a]: /u\n\n", &[(8, 9, "\\\\\\\\\\\\    ")]);
}

#[test]
fn duplicate_definitions_get_no_span_in_a_window() {
    // Found by the proptests: the window's `[a]: /u` is a duplicate of one above it. The full parse reports no
    // duplicate, so the window drops its copy.
    let (_, syntax) = edits("[a]: /u\n- [ ] \n-->\n\n[a]: /u\n- [ ] ", &[(29, 29, "\n")]);
    let defs = syntax.blocks().flat_map(|(_, b)| b.spans().iter().filter(|s| s.kind == SpanKind::RefDef)).count();
    assert_eq!(defs, 1);
    // A definition typed above the first one of its label makes that one the duplicate: everything is reparsed.
    let (_, syntax) = edits("para\n\nmore\n\n[a]: /one\n", &[(0, 0, "[a]: /two\n\n")]);
    let urls = syntax.blocks().flat_map(|(start, b)| b.spans().iter().filter(|s| s.kind == SpanKind::RefDef).map(move |s| start + s.range.start)).collect::<Vec<_>>();
    assert_eq!(urls, [0]);
}

#[test]
fn a_form_feed_line_continues_a_paragraph() {
    // Found by the proptests: pulldown skips a form-feed line at a block's start but a paragraph runs on through
    // it, so a paragraph whose last text is above one isn't final when the line below the form feed changes.
    edits("x\r\n\u{c}\n- [a)\n- b\n", &[(6, 10, "b c")]);
    edits("a\n\u{c}\n# h\n", &[(4, 6, "b")]);
}

fn plain_piece() -> impl Strategy<Value = &'static str> {
    proptest::sample::select(&["a", "b c", " ", "\t", "\n", "\r\n", "\r", "\n\n", "  \n", "é", "\u{feff}"][..])
}

proptest! {
    #![proptest_config(crate::proptest_config(300))]

    /// Plain paragraphs (`Config::parse` off) after any edit are what splitting the whole new text gives.
    #[test]
    fn plain_paragraphs_follow_every_edit(
        doc in proptest::collection::vec(plain_piece(), 0..40).prop_map(|v| v.concat()),
        steps in proptest::collection::vec((0usize..200, 0usize..8, proptest::collection::vec(plain_piece(), 0..4)), 1..8),
    ) {
        let mut text = Text::from_str(&doc);
        let mut syntax = Syntax::plain(&text);
        for (at, del, insert) in steps {
            let from = text.floor_char_boundary(at.min(text.len()));
            let to = text.floor_char_boundary((from + del).min(text.len())).max(from);
            let changes = ChangeSet::of([Edit::replace(from..to, insert.concat().as_str())], text.len());
            let new = changes.apply(&text);
            syntax = syntax.update_plain(&text, &new, &changes);
            prop_assert_eq!(shape(&syntax), shape(&Syntax::plain(&new)), "{:?}", new.to_string());
            assert_tiles(&syntax, &new);
            text = new;
        }
    }
}
