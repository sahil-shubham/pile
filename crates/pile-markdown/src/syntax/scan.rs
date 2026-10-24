//! Small scanners over source text: code fences and HTML blocks (whether they're closed), the tags of the inline
//! HTML subset pile draws and their attributes, `<mark>` colours, and image names.

use crate::colour::Colour;

/// Whitespace as pulldown-cmark reads it: a line of only these, its break aside, is blank (`scan_blank_line`).
/// Form feed and vertical tab count, as they do there.
pub(crate) fn is_space_no_nl(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{b}' | '\u{c}')
}

/// [`is_space_no_nl`] or a line break.
pub(crate) fn is_space(c: char) -> bool {
    is_space_no_nl(c) || matches!(c, '\n' | '\r')
}

/// A blank line (its line break excluded), as CommonMark defines it: only spaces and tabs. Stricter than
/// pulldown, which also skips a form feed or vertical tab at a block's start; the start rule needs the stricter
/// one, since a paragraph runs on through such a line.
pub(crate) fn is_blank(line: &str) -> bool {
    line.bytes().all(|b| b == b' ' || b == b'\t')
}

/// Leading indentation in columns, tabs to the next multiple of 4 (CommonMark §2.2).
pub(crate) fn indent(line: &str) -> usize {
    let mut col = 0;
    for b in line.bytes() {
        match b {
            b' ' => col += 1,
            b'\t' => col += 4 - col % 4,
            _ => break,
        }
    }
    col
}

/// The line without up to three leading spaces, or `None` if it's indented four columns or more.
fn after_small_indent(line: &str) -> Option<&str> {
    if indent(line) >= 4 {
        return None;
    }
    Some(line.trim_start_matches([' ', '\t']))
}

/// An opening code fence: its character, length and the info string's start within `line`.
pub(crate) fn fence_open(line: &str) -> Option<(u8, usize)> {
    let rest = after_small_indent(line)?;
    let ch = *rest.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = rest.bytes().take_while(|&b| b == ch).count();
    if len < 3 {
        return None;
    }
    // A backtick fence's info string can't contain backticks.
    if ch == b'`' && rest.bytes().skip(len).any(|b| b == b'`') {
        return None;
    }
    Some((ch, len))
}

/// Whether `line` closes a fence opened with `len` × `ch`.
pub(crate) fn fence_closes(line: &str, ch: u8, len: usize) -> bool {
    let Some(rest) = after_small_indent(line) else { return false };
    let run = rest.bytes().take_while(|&b| b == ch).count();
    run >= len && rest.bytes().skip(run).all(|b| b == b' ' || b == b'\t')
}

/// The end tag an HTML block of kind 1–5 started by `line` ends at, as pulldown-cmark reads it
/// (`firstpass.rs`, `get_html_end_tag`): kind 1 ends only at its own closing tag, matched case-sensitively,
/// which is narrower than the spec's "any of the four".
pub(crate) fn html_end_tag(line: &str) -> Option<&'static str> {
    let rest = after_small_indent(line)?.strip_prefix('<')?;
    let bytes = rest.as_bytes();
    for (begin, end) in [("pre", "</pre>"), ("style", "</style>"), ("script", "</script>"), ("textarea", "</textarea>")] {
        let Some(head) = bytes.get(..begin.len()) else { break };
        if !head.eq_ignore_ascii_case(begin.as_bytes()) {
            continue;
        }
        match bytes.get(begin.len()) {
            None => return Some(end),
            // pulldown's whitespace, which includes a vertical tab (Rust's `is_ascii_whitespace` doesn't).
            // Found by the `edits` fuzzer: `<script\v` opens a kind 1 block that runs to `</script>`.
            Some(&b) if (0x09..=0x0d).contains(&b) || b == b' ' || b == b'>' => return Some(end),
            Some(_) => {}
        }
    }
    for (begin, end) in [("!--", "-->"), ("?", "?>"), ("![CDATA[", "]]>")] {
        if rest.starts_with(begin) {
            return Some(end);
        }
    }
    match (bytes.first(), bytes.get(1)) {
        (Some(b'!'), Some(b)) if b.is_ascii_alphabetic() => Some(">"),
        _ => None,
    }
}

/// The HTML block kind (CommonMark §4.6) a line starts: 1–5 by their end tags, else 6 (6 and 7 end alike).
pub(crate) fn html_kind(line: &str) -> u8 {
    match html_end_tag(line) {
        Some("</pre>" | "</style>" | "</script>" | "</textarea>") => 1,
        Some("-->") => 2,
        Some("?>") => 3,
        Some(">") => 4,
        Some(_) => 5,
        None => 6,
    }
}

/// Whether the HTML block `text` (from its first line) has reached its end tag; always for kinds 6–7. The
/// whole start line counts, as in pulldown (`<!-->` closes at once).
pub(crate) fn html_closed(text: &str) -> bool {
    let first = text.split(['\n', '\r']).next().unwrap_or("");
    html_end_tag(first).is_none_or(|end| text.contains(end))
}

/// An element of the inline HTML subset pile draws (D24).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Element {
    Mark,
    Sub,
    Sup,
    Underline,
    /// `<br>`: void, it has no close.
    Break,
    /// `<img>`: void.
    Image,
}

impl Element {
    fn named(name: &str) -> Option<Element> {
        const NAMES: [(&str, Element); 6] = [
            ("mark", Element::Mark),
            ("sub", Element::Sub),
            ("sup", Element::Sup),
            ("u", Element::Underline),
            ("br", Element::Break),
            ("img", Element::Image),
        ];
        NAMES.iter().find(|(n, _)| name.eq_ignore_ascii_case(n)).map(|&(_, e)| e)
    }

    fn void(self) -> bool {
        matches!(self, Element::Break | Element::Image)
    }
}

/// An HTML open tag as CommonMark reads one (§6.6): a name, attributes, and `>` or `/>`.
pub(crate) struct OpenTag<'a> {
    pub name: &'a str,
    /// Each attribute's name and its value without quotes (`""` for none), as written.
    pub attrs: Vec<(&'a str, &'a str)>,
    /// Whether it ends `/>`.
    pub self_closing: bool,
    /// Its length in bytes.
    pub len: usize,
}

/// HTML whitespace as CommonMark's tag grammar allows it, line endings included.
fn is_tag_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

fn skip_tag_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).copied().is_some_and(is_tag_space) {
        i += 1;
    }
    i
}

/// The open tag at the start of `s`, if one is there.
pub(crate) fn open_tag(s: &str) -> Option<OpenTag<'_>> {
    let b = s.as_bytes();
    if b.first() != Some(&b'<') || !b.get(1)?.is_ascii_alphabetic() {
        return None;
    }
    let mut i = 2;
    while b.get(i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'-') {
        i += 1;
    }
    let name = s.get(1..i)?;
    let mut attrs = Vec::new();
    loop {
        let at = skip_tag_space(b, i);
        match *b.get(at)? {
            b'>' => return Some(OpenTag { name, attrs, self_closing: false, len: at + 1 }),
            b'/' => return (b.get(at + 1) == Some(&b'>')).then_some(OpenTag { name, attrs, self_closing: true, len: at + 2 }),
            c if at > i && (c.is_ascii_alphabetic() || c == b'_' || c == b':') => {}
            _ => return None,
        }
        let mut end = at + 1;
        while b.get(end).is_some_and(|c| c.is_ascii_alphanumeric() || b"_.:-".contains(c)) {
            end += 1;
        }
        let attr = s.get(at..end)?;
        let eq = skip_tag_space(b, end);
        if b.get(eq) != Some(&b'=') {
            attrs.push((attr, ""));
            i = end;
            continue;
        }
        let v = skip_tag_space(b, eq + 1);
        let (value, after) = match *b.get(v)? {
            q @ (b'"' | b'\'') => {
                let close = v + 1 + s.get(v + 1..)?.find(char::from(q))?;
                (s.get(v + 1..close)?, close + 1)
            }
            _ => {
                let mut e = v;
                while b.get(e).is_some_and(|&c| !is_tag_space(c) && !b"\"'=<>`".contains(&c)) {
                    e += 1;
                }
                if e == v {
                    return None;
                }
                (s.get(v..e)?, e)
            }
        };
        attrs.push((attr, value));
        i = after;
    }
}

/// What an inline-HTML tag (one whole tag, as pulldown gives it) is to pile: an element of the subset, and
/// whether it closes one. A void element has no close (`</br>` stays HTML), `<sub/>` opens nothing, and an
/// `<img>` without a source isn't one pile can draw (D24: it stays source).
pub(crate) fn subset_tag(tag: &str) -> Option<(Element, bool)> {
    if let Some(rest) = tag.strip_prefix("</") {
        let name_len = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let (name, after) = rest.split_at(name_len);
        let element = Element::named(name).filter(|e| !e.void())?;
        let after = after.as_bytes();
        return (skip_tag_space(after, 0) + 1 == after.len() && after.last() == Some(&b'>')).then_some((element, true));
    }
    let open = open_tag(tag).filter(|t| t.len == tag.len())?;
    let element = Element::named(open.name)?;
    let drawn = match element {
        Element::Image => has_source(&open),
        Element::Break => true,
        Element::Mark | Element::Sub | Element::Sup | Element::Underline => !open.self_closing,
    };
    drawn.then_some((element, false))
}

/// Whether an open tag has a non-blank `src`.
fn has_source(tag: &OpenTag<'_>) -> bool {
    tag.attrs.iter().any(|(n, v)| n.eq_ignore_ascii_case("src") && !v.trim().is_empty())
}

/// The value of attribute `name` (any case) in the open tag `tag`.
pub(crate) fn tag_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    open_tag(tag)?.attrs.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
}

/// The `<img src=…>` tags of an HTML block that holds only those (and whitespace): Typora writes an image as one
/// on its own line, which CommonMark reads as an HTML block. Their ranges in `text`; empty otherwise.
pub(crate) fn image_tags(text: &str) -> Vec<std::ops::Range<usize>> {
    let b = text.as_bytes();
    let mut tags = Vec::new();
    let mut at = skip_tag_space(b, 0);
    while at < b.len() {
        let Some(tag) = text.get(at..).and_then(open_tag).filter(|t| Element::named(t.name) == Some(Element::Image) && has_source(t)) else {
            return Vec::new();
        };
        tags.push(at..at + tag.len);
        at = skip_tag_space(b, at + tag.len);
    }
    tags
}

/// A `<mark>` tag's colour: a `background` or `background-color` of `#RRGGBB…` in its `style` (Highlightr's
/// form; names in any case), snapped to the nearest named colour, or yellow without one.
pub(crate) fn mark_colour(tag: &str) -> Colour {
    tag_attribute(tag, "style")
        .and_then(|style| {
            style.split(';').find_map(|declaration| {
                let (property, value) = declaration.split_once(':')?;
                let property = property.trim();
                if !property.eq_ignore_ascii_case("background") && !property.eq_ignore_ascii_case("background-color") {
                    return None;
                }
                let hex: String = value.get(value.find('#')? + 1..)?.chars().take_while(char::is_ascii_hexdigit).collect();
                (hex.len() >= 6).then(|| u32::from_str_radix(hex.get(..6)?, 16).ok()).flatten()
            })
        })
        .map_or(Colour::Yellow, Colour::nearest)
}

/// Image extensions an embed must name (a `![[note]]` embeds a note, not an image): pile's list.
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "heic", "svg"];

pub(crate) fn is_image_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fences_open_and_close() {
        assert_eq!(fence_open("```rust"), Some((b'`', 3)));
        assert_eq!(fence_open("   ~~~~"), Some((b'~', 4)));
        assert_eq!(fence_open("``` a`b"), None);
        assert_eq!(fence_open("    ```"), None);
        assert!(fence_closes("````  ", b'`', 3));
        assert!(!fence_closes("``", b'`', 3));
        assert!(!fence_closes("~~~", b'`', 3));
        assert!(!fence_closes("``` x", b'`', 3));
    }

    #[test]
    fn html_kinds_and_their_ends() {
        assert_eq!(html_kind("<script src=x>"), 1);
        assert_eq!(html_kind("<PRE>"), 1);
        assert_eq!(html_kind("<!-- c"), 2);
        assert_eq!(html_kind("<?php"), 3);
        assert_eq!(html_kind("<!DOCTYPE html>"), 4);
        assert_eq!(html_kind("<![CDATA["), 5);
        assert_eq!(html_kind("<div>"), 6);
        assert!(html_closed("<!-- a\nb -->"));
        assert!(!html_closed("<!-- a\nb"));
        assert!(html_closed("<!-->"), "the opener's own line counts");
        assert!(html_closed("<?>"));
        assert!(html_closed("<pre>\nx\n</pre>"));
        assert!(!html_closed("<pre>\nx\n</PRE>"), "pulldown matches the end tag case-sensitively");
        assert!(!html_closed("<script>\nx\n</pre>"), "and only the start tag's own");
        assert!(!html_closed("<![CDATA[ x"));
        assert!(html_closed("<div>\nunclosed"), "kinds 6 and 7 end at a blank line");
    }

    #[test]
    fn subset_tags_and_their_colours() {
        assert_eq!(subset_tag("<mark>"), Some((Element::Mark, false)));
        assert_eq!(subset_tag("<mark style=\"x\">"), Some((Element::Mark, false)));
        assert_eq!(subset_tag("<markdown>"), None);
        assert_eq!(subset_tag("</mark>"), Some((Element::Mark, true)));
        assert_eq!(subset_tag("</SUB >"), Some((Element::Sub, true)));
        assert_eq!(subset_tag("<Sup>"), Some((Element::Sup, false)));
        assert_eq!(subset_tag("<u\nclass=a>"), Some((Element::Underline, false)));
        assert_eq!(subset_tag("<ul>"), None);
        assert_eq!(subset_tag("<sub/>"), None, "a non-void element self-closed opens nothing");
        assert_eq!(subset_tag("<br>"), Some((Element::Break, false)));
        assert_eq!(subset_tag("<br/>"), Some((Element::Break, false)));
        assert_eq!(subset_tag("<BR />"), Some((Element::Break, false)));
        assert_eq!(subset_tag("</br>"), None, "a void element has no close");
        assert_eq!(subset_tag("<img src=\"a.png\" width=300 />"), Some((Element::Image, false)));
        assert_eq!(subset_tag("<sub"), None);
        assert_eq!(subset_tag("<sub x=>"), None);
        assert_eq!(subset_tag("<!-- sub -->"), None);
        let tag = "<img SRC='a b.png'\n  width = 300 alt=\"x > y\" hidden style=\"zoom:50%;\">";
        assert_eq!(subset_tag(tag), Some((Element::Image, false)));
        assert_eq!(tag_attribute(tag, "src"), Some("a b.png"));
        assert_eq!(tag_attribute(tag, "width"), Some("300"));
        assert_eq!(tag_attribute(tag, "alt"), Some("x > y"));
        assert_eq!(tag_attribute(tag, "hidden"), Some(""));
        assert_eq!(tag_attribute(tag, "style"), Some("zoom:50%;"));
        assert_eq!(tag_attribute(tag, "height"), None);
        assert_eq!(image_tags(" <img src=a>\n<img src=b /> \n"), [1..12, 13..26]);
        assert!(image_tags("<img src=a> text").is_empty());
        assert!(image_tags("<div>").is_empty());
        // An `<img>` without a source isn't drawn (D24): it stays source.
        for tag in ["<img>", "<img/>", "<img src>", "<img src=\"\">", "<img src=' '>", "<img alt=x width=3>"] {
            assert_eq!(subset_tag(tag), None, "{tag}");
            assert!(image_tags(tag).is_empty(), "{tag}");
        }
        assert!(image_tags("<img src=a>\n<img>").is_empty());
        assert_eq!(mark_colour("<mark style=\"background: #BBFABBA6;\">"), Colour::Green);
        assert_eq!(mark_colour("<mark style=\"background: #FF5582A6;\">"), Colour::Red);
        assert_eq!(mark_colour("<mark>"), Colour::Yellow);
        assert_eq!(mark_colour("<mark style=\"background: #abc\">"), Colour::Yellow, "short hex is not read");
        // The style and its property in any case, `background-color` too; only the style is read.
        assert_eq!(mark_colour("<MARK STYLE=\"BACKGROUND: #BBFABBA6\">"), Colour::Green);
        assert_eq!(mark_colour("<mark style='color: red; Background-Color:#FF5582A6'>"), Colour::Red);
        assert_eq!(mark_colour("<mark title=\"background: #FF5582A6\">"), Colour::Yellow);
        assert_eq!(mark_colour("<mark style=\"border: #FF5582A6; background: x\">"), Colour::Yellow);
    }
}
