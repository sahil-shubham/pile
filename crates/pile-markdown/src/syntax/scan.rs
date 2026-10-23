//! Small scanners over source text: code fences and HTML blocks (whether they're closed), `<mark>` tags and
//! their colours, and image names.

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

/// Whether an inline-HTML tag opens a `<mark>`: `<mark>` or `<mark ` and attributes.
pub(crate) fn is_mark_open(tag: &str) -> bool {
    tag.strip_prefix("<mark").is_some_and(|rest| rest.starts_with(['>', ' ']))
}

/// A `<mark>` tag's colour: a `background: #RRGGBB…` in it (Highlightr's form), snapped to the nearest named
/// colour, or yellow without one.
pub(crate) fn mark_colour(tag: &str) -> Colour {
    tag.find("background")
        .and_then(|n| tag.get(n..)?.find('#').map(|h| n + h + 1))
        .and_then(|h| {
            let hex: String = tag.get(h..)?.chars().take_while(char::is_ascii_hexdigit).collect();
            (hex.len() >= 6).then(|| u32::from_str_radix(hex.get(..6)?, 16).ok()).flatten()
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
    fn mark_tags_and_their_colours() {
        assert!(is_mark_open("<mark>") && is_mark_open("<mark style=\"x\">"));
        assert!(!is_mark_open("<markdown>") && !is_mark_open("</mark>"));
        assert_eq!(mark_colour("<mark style=\"background: #BBFABBA6;\">"), Colour::Green);
        assert_eq!(mark_colour("<mark style=\"background: #FF5582A6;\">"), Colour::Red);
        assert_eq!(mark_colour("<mark>"), Colour::Yellow);
        assert_eq!(mark_colour("<mark style=\"background: #abc\">"), Colour::Yellow, "short hex is not read");
    }
}
