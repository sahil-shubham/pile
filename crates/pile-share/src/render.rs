//! A note's Markdown as HTML, read by pile's own parser (`pile_markdown::events`, the editor's options) so a
//! shared page holds what the page shows: the same headings, lists, tasks, tables, highlights, wiki links and
//! embeds, and the editor's extras on top of the parse from its syntax (the inline HTML subset of D24, emails
//! written bare). Everything the note writes is escaped: raw HTML shows as the source it is, as in the editor, so
//! a page can never carry a script. HTML comments are left out (they're often notes to oneself).
//!
//! What a link or an image leads to is the app's to say ([`Resolve`]): a link to a note that isn't shared is plain
//! text, an image that isn't shared is its description.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::ops::Range;

use pile_markdown::events::{
    self, Alignment, CodeBlockKind, Event, HeadingLevel, LinkType, Tag, TagEnd,
};
use pile_markdown::syntax::{MarkerKind, SpanKind, Syntax, tag_attribute};
use pile_markdown::{Colour, Text};

/// A link from the note to another note.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NoteLink {
    /// A wiki link's name (`[[Name#Heading|label]]` → `Name`), or a Markdown link's destination without its
    /// `#part`, as written (percent-encoded if it was).
    pub target: String,
    pub wiki: bool,
    /// The heading it points at, decoded (`[[Name#My Heading]]`, `[x](a.md#my-heading)`).
    pub heading: Option<String>,
}

/// An image the note shows, as written: a Markdown image's destination, an Obsidian embed's name (`wiki`), or an
/// `<img>` tag's `src`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageRef {
    pub src: String,
    pub wiki: bool,
}

/// An image as the share holds it: its file beside the page and its size in pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedImage {
    pub file: String,
    pub width: u32,
    pub height: u32,
}

/// What the app says about what a note points at.
pub trait Resolve {
    /// Where a link to another note goes on the shared page (`../<id>/`), or `None` for plain text: the note
    /// isn't shared, or there's no such note.
    fn note(&self, link: &NoteLink) -> Option<String>;
    /// The shared copy of an image the note shows, or `None` when it can't be shared (missing, unreadable, a kind
    /// a page can't safely hold).
    fn image(&self, image: &ImageRef) -> Option<SharedImage>;
    /// A code block's classes, as pile's highlighter gives them: byte ranges into `code`, sorted and disjoint, each
    /// with `pile_editor::CodeClass as u8` (1 comment, 2 string, 3 number, 4 keyword, 5 type, 6 function,
    /// 7 constant, 8 operator). None by default: plain code.
    fn code(&self, lang: Option<&str>, code: &str) -> Vec<(Range<usize>, u8)> {
        let _ = (lang, code);
        Vec::new()
    }
}

/// What a note holds that sharing it needs before rendering: the notes it links to (for the share sheet's
/// checkboxes), the images it shows, its headings, and the first lines a link preview shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// Links to other notes, each once, in order.
    pub links: Vec<NoteLink>,
    /// Images it shows, each once, in order. Not web images: a page holds only its own.
    pub images: Vec<ImageRef>,
    /// Each heading's text.
    pub headings: Vec<String>,
    /// The first lines of its text, for a link preview: up to about two lines' worth.
    pub description: String,
    /// The body opens with a level-1 heading: the page then needs no title of its own.
    pub starts_with_title: bool,
}

/// How long a link preview's text may be, in characters.
const DESCRIPTION: usize = 200;

/// `text` (a note's body, frontmatter already left out) scanned. A parser panic (D23) scans as nothing found
/// rather than reaching the caller, as `body_html` falls back to plain paragraphs.
pub fn scan(text: &str) -> Scan {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scan_body(text))).unwrap_or_default()
}

fn scan_body(text: &str) -> Scan {
    let extras = Extras::of(text);
    let mut scan = Scan::default();
    let mut images: Vec<(usize, ImageRef)> = Vec::new();
    let mut heading: Option<String> = None;
    let mut first_block = true;
    // Depth inside paragraphs (where the description comes from) and inside images (whose alt text it skips).
    let (mut in_paragraph, mut in_image, mut in_code) = (0usize, 0usize, false);
    let mut description = String::new();
    let mut full = false;
    for (event, range) in events::parse(text) {
        match event {
            Event::Start(tag) => {
                if first_block && is_block(&tag) {
                    first_block = false;
                    scan.starts_with_title = matches!(
                        tag,
                        Tag::Heading {
                            level: HeadingLevel::H1,
                            ..
                        }
                    );
                }
                match tag {
                    Tag::Heading { .. } => heading = Some(String::new()),
                    Tag::Paragraph | Tag::Item | Tag::TableCell => in_paragraph += 1,
                    Tag::CodeBlock(_) => in_code = true,
                    Tag::Link {
                        link_type,
                        dest_url,
                        ..
                    } => {
                        if let Some(Href::Note(link)) = classify(link_type, &dest_url)
                            && !scan.links.contains(&link)
                        {
                            scan.links.push(link);
                        }
                    }
                    Tag::Image {
                        link_type,
                        dest_url,
                        ..
                    } => {
                        in_image += 1;
                        let wiki = matches!(link_type, LinkType::WikiLink { .. });
                        if !is_remote(&dest_url) {
                            images.push((
                                range.start,
                                ImageRef {
                                    src: dest_url.to_string(),
                                    wiki,
                                },
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Event::End(end) => match end {
                TagEnd::Heading(_) => scan.headings.extend(heading.take()),
                TagEnd::Paragraph | TagEnd::Item | TagEnd::TableCell => {
                    in_paragraph = in_paragraph.saturating_sub(1);
                    if !description.is_empty() && !description.ends_with(' ') {
                        description.push(' ');
                    }
                }
                TagEnd::CodeBlock => in_code = false,
                TagEnd::Image => in_image = in_image.saturating_sub(1),
                _ => {}
            },
            Event::Text(t) | Event::Code(t) => {
                if let Some(h) = heading.as_mut() {
                    h.push_str(&t);
                } else if in_paragraph > 0 && in_image == 0 && !in_code && !full {
                    description.push_str(&t);
                    full = description.chars().count() > DESCRIPTION;
                }
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => {
                if let Some(h) = heading.as_mut() {
                    h.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(h) = heading.as_mut() {
                    h.push(' ');
                } else if in_paragraph > 0 && !description.ends_with(' ') && !description.is_empty()
                {
                    description.push(' ');
                }
            }
            Event::Rule if first_block => first_block = false,
            _ => {}
        }
    }
    for (&at, tag) in &extras.tags {
        if let Subset::Image { end } = *tag
            && let Some(src) = text.get(at..end).and_then(|tag| tag_attribute(tag, "src"))
            && !src.is_empty()
            && !is_remote(src)
        {
            images.push((
                at,
                ImageRef {
                    src: src.to_owned(),
                    wiki: false,
                },
            ));
        }
    }
    images.sort_by_key(|(at, _)| *at);
    for (_, image) in images {
        if !scan.images.contains(&image) {
            scan.images.push(image);
        }
    }
    scan.description = shorten(
        description.split_whitespace().collect::<Vec<_>>().join(" "),
        DESCRIPTION,
    );
    scan
}

/// `text` cut to `max` characters at a word, with an ellipsis when cut.
fn shorten(text: String, max: usize) -> String {
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max).collect();
    let cut = match cut.rfind(' ') {
        Some(at) if at > max / 2 => &cut[..at],
        _ => &cut[..],
    };
    format!("{}…", cut.trim_end_matches([' ', ',', ';', ':', '.', '-']))
}

fn is_block(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Paragraph
            | Tag::Heading { .. }
            | Tag::BlockQuote(_)
            | Tag::CodeBlock(_)
            | Tag::HtmlBlock
            | Tag::List(_)
            | Tag::Table(_)
    )
}

/// A heading's anchor, GitHub's way: lowercase letters and digits, a dash for each space or dash, `_` kept,
/// everything else dropped. A slug's slug is itself, so `[x](#my-heading)` and `[[#My Heading]]` meet.
pub fn slug(text: &str) -> String {
    let slug: String = text
        .trim()
        .chars()
        .flat_map(|c| {
            let keep: Option<char> = if c.is_alphanumeric() || c == '_' {
                Some(c)
            } else if c == ' ' || c == '-' {
                Some('-')
            } else {
                None
            };
            keep.into_iter().flat_map(char::to_lowercase)
        })
        .collect();
    if slug.is_empty() {
        "section".to_owned()
    } else {
        slug
    }
}

/// Each heading's anchor, made unique as GitHub does (`notes`, `notes-1`, `notes-2`).
fn anchors(headings: &[String]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    headings
        .iter()
        .map(|h| {
            let base = slug(h);
            let n = seen.entry(base.clone()).or_insert(0);
            let anchor = if *n == 0 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            *n += 1;
            anchor
        })
        .collect()
}

// ---- Links ----------------------------------------------------------------------------------------------------

/// Where a link's destination points.
enum Href {
    /// A web or mail address, kept as written.
    Web(String),
    /// Another note, or this one's heading (empty target).
    Note(NoteLink),
    /// Nothing a public page can lead to (another scheme: `file:`, `obsidian:`, `javascript:`): plain text.
    Nowhere,
}

fn classify(link_type: LinkType, dest: &str) -> Option<Href> {
    let dest = dest.trim();
    Some(match link_type {
        LinkType::Email => Href::Web(format!("mailto:{dest}")),
        LinkType::WikiLink { .. } => {
            let (name, part) = split_part(dest);
            Href::Note(NoteLink {
                target: name.trim().to_owned(),
                wiki: true,
                heading: part.map(|p| p.trim().to_owned()),
            })
        }
        _ if is_web(dest) => Href::Web(dest.to_owned()),
        _ if dest.len() > 4 && starts_with_ci(dest, "www.") => Href::Web(format!("http://{dest}")),
        _ if has_scheme(dest) => Href::Nowhere,
        _ => {
            let (path, part) = split_part(dest);
            if path.is_empty() && part.is_none() {
                return None;
            }
            Href::Note(NoteLink {
                target: path.to_owned(),
                wiki: false,
                heading: part.map(percent_decode),
            })
        }
    })
}

fn split_part(dest: &str) -> (&str, Option<&str>) {
    match dest.split_once('#') {
        Some((path, part)) => (path, Some(part).filter(|p| !p.trim().is_empty())),
        None => (dest, None),
    }
}

fn is_web(dest: &str) -> bool {
    let lower = dest.get(..8).unwrap_or(dest).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// A web image: never fetched into a page (its host would see every reader; the page's policy allows only its
/// own images), so it shows as a link to itself.
fn is_remote(src: &str) -> bool {
    let lower = src.get(..8).unwrap_or(src).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("//")
}

/// `scheme:` before any `/`, `?` or `#`: a URL of some kind, not a path.
fn has_scheme(dest: &str) -> bool {
    let Some(colon) = dest.find(':') else {
        return false;
    };
    let scheme = &dest[..colon];
    !scheme.is_empty()
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        && scheme.as_bytes()[0].is_ascii_alphabetic()
        // `C:\notes` is a path on Windows, not a scheme.
        && scheme.len() > 1
}

/// `%20` and the like, as Markdown links encode spaces.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = (bytes[i] == b'%')
            .then(|| bytes.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match decoded {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- The editor's extras over the parse -------------------------------------------------------------------------

/// The inline HTML subset's tags and the emails written bare, by where they are in the body: what the editor's
/// syntax draws on top of the parse (`syntax::ingest::subset_tags`, its email pass), so a page pairs tags exactly
/// as the page does and a tag left unpaired stays source.
#[derive(Default)]
struct Extras {
    tags: HashMap<usize, Subset>,
    /// Sorted.
    emails: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug)]
enum Subset {
    Open(Element),
    Close(Element),
    Break,
    /// An `<img …>` tag, inline or in a block of them, ending at `end`.
    Image {
        end: usize,
    },
}

#[derive(Clone, Copy, Debug)]
enum Element {
    Sub,
    Sup,
    Underline,
    Mark(Colour),
}

impl Element {
    fn open(self) -> String {
        match self {
            Element::Sub => "<sub>".into(),
            Element::Sup => "<sup>".into(),
            Element::Underline => "<u>".into(),
            Element::Mark(colour) => format!("<mark class=\"{}\">", colour_class(colour)),
        }
    }

    fn close(self) -> &'static str {
        match self {
            Element::Sub => "</sub>",
            Element::Sup => "</sup>",
            Element::Underline => "</u>",
            Element::Mark(_) => "</mark>",
        }
    }
}

pub(crate) fn colour_class(colour: Colour) -> &'static str {
    match colour {
        Colour::Yellow => "yellow",
        Colour::Green => "green",
        Colour::Blue => "blue",
        Colour::Pink => "pink",
        Colour::Purple => "purple",
        Colour::Red => "red",
        Colour::Orange => "orange",
        Colour::Cyan => "cyan",
        Colour::Grey => "grey",
    }
}

fn starts_with_ci(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
}

impl Extras {
    fn of(body: &str) -> Extras {
        let syntax = Syntax::parse(&Text::from(body));
        let mut extras = Extras::default();
        for (start, block) in syntax.blocks() {
            let spans = block.spans();
            let markers: Vec<&Range<usize>> = spans
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind,
                        SpanKind::Marker(MarkerKind::Tag | MarkerKind::Highlight)
                    )
                })
                .map(|s| &s.range)
                .collect();
            for span in spans {
                let range = start + span.range.start..start + span.range.end;
                let source = body.get(range.clone()).unwrap_or("");
                let element = match span.kind {
                    SpanKind::Sub => Element::Sub,
                    SpanKind::Sup => Element::Sup,
                    SpanKind::Underline => Element::Underline,
                    SpanKind::Highlight(colour) if starts_with_ci(source, "<mark") => {
                        Element::Mark(colour)
                    }
                    SpanKind::BreakTag => {
                        extras.tags.insert(range.start, Subset::Break);
                        continue;
                    }
                    SpanKind::Image if starts_with_ci(source, "<img") => {
                        extras
                            .tags
                            .insert(range.start, Subset::Image { end: range.end });
                        continue;
                    }
                    SpanKind::Autolink
                        if source.contains('@')
                            && !source.contains("://")
                            && !source.starts_with('<') =>
                    {
                        extras.emails.push(range);
                        continue;
                    }
                    _ => continue,
                };
                extras.tags.insert(range.start, Subset::Open(element));
                if let Some(close) = markers
                    .iter()
                    .find(|m| start + m.end == range.end && start + m.start > range.start)
                {
                    extras
                        .tags
                        .insert(start + close.start, Subset::Close(element));
                }
            }
        }
        extras.emails.sort_by_key(|r| r.start);
        extras
    }
}

// ---- Rendering --------------------------------------------------------------------------------------------------

/// `text` (a note's body) as the HTML inside a page's article. A parser panic (D23) leaves the text as plain
/// paragraphs rather than no page.
pub fn body_html(text: &str, resolve: &dyn Resolve) -> String {
    let rendered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(text, resolve)));
    rendered.unwrap_or_else(|_| plain_html(text))
}

fn plain_html(text: &str) -> String {
    let mut out = String::new();
    for paragraph in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        out.push_str("<p>");
        escape_into(&mut out, paragraph);
        out.push_str("</p>\n");
    }
    out.replace('\n', "<br>\n").replace("</p><br>", "</p>")
}

fn render(text: &str, resolve: &dyn Resolve) -> String {
    let extras = Extras::of(text);
    let headings = scan(text).headings;
    let mut r = Renderer {
        text,
        resolve,
        extras: &extras,
        anchors: anchors(&headings),
        next_heading: 0,
        out: String::with_capacity(text.len() * 2),
        links: Vec::new(),
        image: None,
        code: None,
        html: None,
        table: None,
        items: Vec::new(),
    };
    for (event, range) in events::parse(text) {
        r.event(event, range);
    }
    r.out
}

struct PendingImage {
    image: ImageRef,
    alt: String,
    remote: bool,
}

struct CodeBlock {
    lang: Option<String>,
    code: String,
}

struct TableState {
    aligns: Vec<Alignment>,
    head: bool,
    column: usize,
}

struct Item {
    /// Where its `<li` starts in the output, to mark it a task once its box comes.
    at: usize,
    /// A task's text is in a span, so being done strikes it and not the items under it.
    text_open: bool,
}

struct Renderer<'a> {
    text: &'a str,
    resolve: &'a dyn Resolve,
    extras: &'a Extras,
    anchors: Vec<String>,
    next_heading: usize,
    out: String,
    /// Per open link: whether it got an `<a>`.
    links: Vec<bool>,
    image: Option<PendingImage>,
    code: Option<CodeBlock>,
    /// An HTML block's range and its text so far.
    html: Option<(Range<usize>, String)>,
    table: Option<TableState>,
    items: Vec<Item>,
}

impl Renderer<'_> {
    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        if let Some(image) = self.image.as_mut() {
            match event {
                Event::End(TagEnd::Image) => {
                    let image = self.image.take().expect("an image is open");
                    self.write_image(&image);
                }
                Event::Text(t) | Event::Code(t) | Event::InlineMath(t) => image.alt.push_str(&t),
                Event::SoftBreak | Event::HardBreak => image.alt.push(' '),
                _ => {}
            }
            return;
        }
        if let Some(code) = self.code.as_mut() {
            match event {
                Event::Text(t) => code.code.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let code = self.code.take().expect("a code block is open");
                    self.write_code(&code);
                }
                _ => {}
            }
            return;
        }
        if let Some((_, html)) = self.html.as_mut() {
            match event {
                Event::Html(t) | Event::Text(t) => html.push_str(&t),
                Event::End(TagEnd::HtmlBlock) => {
                    let (range, html) = self.html.take().expect("an HTML block is open");
                    self.write_html_block(range, &html);
                }
                _ => {}
            }
            return;
        }
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(end) => self.end(end),
            Event::Text(t) => self.text(&t, range),
            Event::Code(t) => {
                self.out.push_str("<code>");
                escape_into(&mut self.out, &t);
                self.out.push_str("</code>");
            }
            Event::InlineMath(t) => {
                self.out.push_str("<code class=\"math\">");
                escape_into(&mut self.out, &t);
                self.out.push_str("</code>");
            }
            Event::DisplayMath(t) => {
                self.out.push_str("<code class=\"math display\">");
                escape_into(&mut self.out, &t);
                self.out.push_str("</code>");
            }
            Event::InlineHtml(t) => self.inline_html(&t, range),
            Event::Html(t) => escape_into(&mut self.out, &t),
            Event::SoftBreak | Event::HardBreak => self.out.push_str("<br>\n"),
            Event::Rule => self.out.push_str("<hr>\n"),
            Event::TaskListMarker(done) => self.task(done),
            Event::FootnoteReference(t) => escape_into(&mut self.out, &format!("[^{t}]")),
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        if is_block(&tag) {
            self.close_task_text();
        }
        match tag {
            Tag::Paragraph => self.out.push_str("<p>"),
            Tag::Heading { level, .. } => {
                let anchor = self
                    .anchors
                    .get(self.next_heading)
                    .cloned()
                    .unwrap_or_else(|| "section".into());
                self.next_heading += 1;
                let _ = write!(self.out, "<{level} id=\"");
                escape_into(&mut self.out, &anchor);
                self.out.push_str("\">");
            }
            Tag::BlockQuote(_) => self.out.push_str("<blockquote>\n"),
            Tag::CodeBlock(kind) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split_whitespace().next().map(str::to_owned)
                    }
                    CodeBlockKind::Indented => None,
                };
                self.code = Some(CodeBlock {
                    lang,
                    code: String::new(),
                });
            }
            Tag::HtmlBlock => self.html = Some((range, String::new())),
            Tag::List(Some(start)) if start != 1 => {
                let _ = writeln!(self.out, "<ol start=\"{start}\">");
            }
            Tag::List(Some(_)) => self.out.push_str("<ol>\n"),
            Tag::List(None) => self.out.push_str("<ul>\n"),
            Tag::Item => {
                self.items.push(Item {
                    at: self.out.len(),
                    text_open: false,
                });
                self.out.push_str("<li>");
            }
            Tag::Table(aligns) => {
                self.table = Some(TableState {
                    aligns,
                    head: false,
                    column: 0,
                });
                self.out.push_str("<div class=\"table\"><table>\n");
            }
            Tag::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.head = true;
                    t.column = 0;
                }
                self.out.push_str("<thead><tr>");
            }
            Tag::TableRow => {
                if let Some(t) = self.table.as_mut() {
                    t.column = 0;
                }
                self.out.push_str("<tr>");
            }
            Tag::TableCell => {
                let (cell, align) = match &self.table {
                    Some(t) => (
                        if t.head { "th" } else { "td" },
                        t.aligns.get(t.column).copied().unwrap_or(Alignment::None),
                    ),
                    None => ("td", Alignment::None),
                };
                let align = match align {
                    Alignment::Left => " style=\"text-align:left\"",
                    Alignment::Center => " style=\"text-align:center\"",
                    Alignment::Right => " style=\"text-align:right\"",
                    Alignment::None => "",
                };
                let _ = write!(self.out, "<{cell}{align}>");
            }
            Tag::Emphasis => self.out.push_str("<em>"),
            Tag::Strong => self.out.push_str("<strong>"),
            Tag::Strikethrough => self.out.push_str("<del>"),
            Tag::Highlight => self.out.push_str("<mark class=\"yellow\">"),
            Tag::Superscript => self.out.push_str("<sup>"),
            Tag::Subscript => self.out.push_str("<sub>"),
            Tag::Link {
                link_type,
                dest_url,
                ..
            } => {
                let href = match classify(link_type, &dest_url) {
                    Some(Href::Web(url)) => Some((url, true)),
                    Some(Href::Note(link)) => self.note_href(&link).map(|h| (h, false)),
                    Some(Href::Nowhere) | None => None,
                };
                if let Some((href, web)) = &href {
                    self.out.push_str("<a href=\"");
                    escape_into(&mut self.out, href);
                    self.out.push('"');
                    if *web {
                        self.out.push_str(" rel=\"nofollow noopener noreferrer\"");
                    }
                    self.out.push('>');
                }
                self.links.push(href.is_some());
            }
            Tag::Image {
                link_type,
                dest_url,
                ..
            } => {
                let wiki = matches!(link_type, LinkType::WikiLink { .. });
                let remote = is_remote(&dest_url);
                self.image = Some(PendingImage {
                    image: ImageRef {
                        src: dest_url.to_string(),
                        wiki,
                    },
                    alt: String::new(),
                    remote,
                });
            }
            // Not among pile's options; their contents render as they come.
            Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::ContainerBlock(..)
            | Tag::MetadataBlock(_) => {}
        }
    }

    fn end(&mut self, end: TagEnd) {
        match end {
            TagEnd::Paragraph => {
                self.close_task_text();
                // A paragraph left empty (an image that isn't shared, a comment) takes no room.
                if self.out.ends_with("<p>") {
                    self.out.truncate(self.out.len() - 3);
                } else {
                    self.out.push_str("</p>\n");
                }
            }
            TagEnd::Heading(level) => {
                let _ = writeln!(self.out, "</{level}>");
            }
            TagEnd::BlockQuote(_) => self.out.push_str("</blockquote>\n"),
            TagEnd::List(true) => self.out.push_str("</ol>\n"),
            TagEnd::List(false) => self.out.push_str("</ul>\n"),
            TagEnd::Item => {
                self.close_task_text();
                self.items.pop();
                self.out.push_str("</li>\n");
            }
            TagEnd::Table => {
                self.table = None;
                self.out.push_str("</tbody></table></div>\n");
            }
            TagEnd::TableHead => {
                if let Some(t) = self.table.as_mut() {
                    t.head = false;
                }
                self.out.push_str("</tr></thead>\n<tbody>\n");
            }
            TagEnd::TableRow => self.out.push_str("</tr>\n"),
            TagEnd::TableCell => {
                let head = self.table.as_ref().is_some_and(|t| t.head);
                if let Some(t) = self.table.as_mut() {
                    t.column += 1;
                }
                self.out.push_str(if head { "</th>" } else { "</td>" });
            }
            TagEnd::Emphasis => self.out.push_str("</em>"),
            TagEnd::Strong => self.out.push_str("</strong>"),
            TagEnd::Strikethrough => self.out.push_str("</del>"),
            TagEnd::Highlight => self.out.push_str("</mark>"),
            TagEnd::Superscript => self.out.push_str("</sup>"),
            TagEnd::Subscript => self.out.push_str("</sub>"),
            TagEnd::Link => {
                if self.links.pop() == Some(true) {
                    self.out.push_str("</a>");
                }
            }
            TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::Image
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::ContainerBlock(_)
            | TagEnd::MetadataBlock(_) => {}
        }
    }

    /// Text, escaped, with the emails the editor finds in it linked (only where the parser's text is the source
    /// as written, so the positions hold).
    fn text(&mut self, text: &str, range: Range<usize>) {
        let verbatim = self.text.get(range.clone()) == Some(text);
        let in_link = self.links.iter().any(|&a| a);
        if !verbatim || in_link || self.extras.emails.is_empty() {
            escape_into(&mut self.out, text);
            return;
        }
        let from = self
            .extras
            .emails
            .partition_point(|e| e.start < range.start);
        let mut at = range.start;
        for email in self.extras.emails[from..]
            .iter()
            .take_while(|e| e.end <= range.end)
        {
            escape_into(&mut self.out, &self.text[at..email.start]);
            let address = &self.text[email.clone()];
            self.out.push_str("<a href=\"mailto:");
            escape_into(&mut self.out, address);
            self.out.push_str("\">");
            escape_into(&mut self.out, address);
            self.out.push_str("</a>");
            at = email.end;
        }
        escape_into(&mut self.out, &self.text[at..range.end]);
    }

    fn inline_html(&mut self, html: &str, range: Range<usize>) {
        match self.extras.tags.get(&range.start).copied() {
            Some(Subset::Open(element)) => self.out.push_str(&element.open()),
            Some(Subset::Close(element)) => self.out.push_str(element.close()),
            Some(Subset::Break) => self.out.push_str("<br>\n"),
            Some(Subset::Image { end }) => {
                let tag = self.text.get(range.start..end).unwrap_or(html);
                self.write_img_tag(tag);
            }
            None if html.trim_start().starts_with("<!--") => {}
            None => escape_into(&mut self.out, html),
        }
    }

    fn write_img_tag(&mut self, tag: &str) {
        let src = tag_attribute(tag, "src").unwrap_or("").to_owned();
        if src.is_empty() {
            return;
        }
        let alt = tag_attribute(tag, "alt").unwrap_or("").to_owned();
        let width =
            tag_attribute(tag, "width").and_then(|w| w.trim_end_matches("px").parse::<u32>().ok());
        let remote = is_remote(&src);
        self.image_html(&ImageRef { src, wiki: false }, &alt, width, remote);
    }

    fn write_image(&mut self, image: &PendingImage) {
        // An embed's `|300` (or `|300x200`) is its width, not a description; its name alone isn't one either (a
        // file name can say when and where a picture was taken).
        let (alt, width) = if image.image.wiki {
            let size = image
                .alt
                .split_once('x')
                .map_or(image.alt.as_str(), |(w, _)| w);
            match size.trim().parse::<u32>() {
                Ok(width) => (String::new(), Some(width)),
                Err(_) if image.alt.trim() == image.image.src.trim() => (String::new(), None),
                Err(_) => (image.alt.clone(), None),
            }
        } else {
            (image.alt.clone(), None)
        };
        self.image_html(&image.image, &alt, width, image.remote);
    }

    fn image_html(&mut self, image: &ImageRef, alt: &str, width: Option<u32>, remote: bool) {
        if remote {
            self.out.push_str("<a href=\"");
            escape_into(&mut self.out, &image.src);
            self.out
                .push_str("\" rel=\"nofollow noopener noreferrer\">");
            escape_into(&mut self.out, if alt.is_empty() { &image.src } else { alt });
            self.out.push_str("</a>");
            return;
        }
        match self.resolve.image(image) {
            Some(shared) => {
                let (w, h) = match width.filter(|&w| w > 0 && w < shared.width) {
                    Some(w) => (
                        w,
                        (u64::from(shared.height) * u64::from(w) / u64::from(shared.width.max(1)))
                            as u32,
                    ),
                    None => (shared.width, shared.height),
                };
                self.out.push_str("<img src=\"");
                escape_into(&mut self.out, &shared.file);
                self.out.push_str("\" alt=\"");
                escape_into(&mut self.out, alt);
                let _ = write!(
                    self.out,
                    "\" width=\"{w}\" height=\"{h}\" loading=\"lazy\" decoding=\"async\">"
                );
            }
            None if !alt.is_empty() => {
                self.out.push_str("<span class=\"missing\">");
                escape_into(&mut self.out, alt);
                self.out.push_str("</span>");
            }
            None => {}
        }
    }

    fn write_code(&mut self, code: &CodeBlock) {
        let text = code.code.strip_suffix('\n').unwrap_or(&code.code);
        let lang = code.lang.as_deref();
        if lang.is_some_and(|l| l.eq_ignore_ascii_case("math")) {
            self.out.push_str("<pre class=\"math\"><code>");
            escape_into(&mut self.out, text);
            self.out.push_str("</code></pre>\n");
            return;
        }
        self.out.push_str("<pre><code>");
        let mut at = 0;
        for (range, class) in self.resolve.code(lang, text) {
            let (Some(before), Some(piece)) = (text.get(at..range.start), text.get(range.clone()))
            else {
                continue;
            };
            escape_into(&mut self.out, before);
            if (1..=8).contains(&class) {
                let _ = write!(self.out, "<span class=\"c{class}\">");
                escape_into(&mut self.out, piece);
                self.out.push_str("</span>");
            } else {
                escape_into(&mut self.out, piece);
            }
            at = range.end;
        }
        escape_into(&mut self.out, text.get(at..).unwrap_or(""));
        self.out.push_str("</code></pre>\n");
    }

    /// An HTML block: a block of `<img>` tags (Typora's image) shows its images, a comment nothing, anything else
    /// its source, as in the editor.
    fn write_html_block(&mut self, range: Range<usize>, html: &str) {
        let mut images: Vec<(usize, usize)> = self
            .extras
            .tags
            .iter()
            .filter_map(|(&at, tag)| match *tag {
                Subset::Image { end } if range.contains(&at) => Some((at, end)),
                _ => None,
            })
            .collect();
        if !images.is_empty() {
            images.sort_unstable();
            self.out.push_str("<p>");
            for (at, end) in images {
                if let Some(tag) = self.text.get(at..end) {
                    self.write_img_tag(tag);
                }
            }
            self.out.push_str("</p>\n");
            return;
        }
        let trimmed = html.trim();
        if trimmed.starts_with("<!--") && trimmed.ends_with("-->") {
            return;
        }
        self.out.push_str("<p class=\"source\">");
        escape_into(&mut self.out, trimmed);
        self.out.push_str("</p>\n");
    }

    fn note_href(&self, link: &NoteLink) -> Option<String> {
        if link.target.is_empty() {
            let anchor = slug(link.heading.as_deref()?);
            return self.anchors.contains(&anchor).then(|| format!("#{anchor}"));
        }
        let base = self.resolve.note(link)?;
        Some(match &link.heading {
            // `#^id` is a block reference, which a page has no anchor for: the note's top.
            Some(heading) if !heading.starts_with('^') => format!("{base}#{}", slug(heading)),
            _ => base,
        })
    }

    fn task(&mut self, done: bool) {
        let Some(item) = self.items.last_mut() else {
            return;
        };
        if self.out.get(item.at..item.at + 4) == Some("<li>") {
            let class = if done {
                "<li class=\"task done\">"
            } else {
                "<li class=\"task\">"
            };
            self.out.replace_range(item.at..item.at + 4, class);
        }
        item.text_open = true;
        let label = if done { "done" } else { "to do" };
        let _ = write!(
            self.out,
            "<span class=\"box\" role=\"img\" aria-label=\"{label}\"></span><span class=\"t\">"
        );
    }

    fn close_task_text(&mut self) {
        if let Some(item) = self.items.last_mut()
            && item.text_open
        {
            item.text_open = false;
            self.out.push_str("</span>");
        }
    }
}

/// `text` with `& < > " '` as entities: safe in text and in a quoted attribute.
pub(crate) fn escape_into(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape_into(&mut out, text);
    out
}

#[cfg(test)]
mod tests;
