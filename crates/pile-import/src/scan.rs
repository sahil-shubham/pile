//! Reading a note's Markdown the way an import needs: its links and embeds (wiki and Markdown),
//! where its code and frontmatter are (links there are left alone), and what in it pile shows as
//! plain text (`%%` comments, Dataview blocks). Nothing here parses Markdown fully; it finds what
//! Obsidian writes, line by line.

use std::ops::Range;

/// A link found in a note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link<'a> {
    /// `[[target#part|shown]]`, or `![[…]]` (`embed`).
    Wiki {
        embed: bool,
        target: &'a str,
        part: Option<&'a str>,
        shown: Option<&'a str>,
        /// The `|` was written `\|`, as in a table.
        escaped: bool,
    },
    /// `[text](dest)` or `![alt](dest)`; `dest` without its `<…>`.
    Markdown {
        embed: bool,
        dest: &'a str,
        angle: bool,
    },
}

/// What kind of text a stretch of a note is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Frontmatter,
    Code,
    Prose,
}

/// What a note has that pile shows as plain text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// `%% … %%` comments.
    pub comments: usize,
    /// ```` ```dataview ```` and ```` ```dataviewjs ```` blocks.
    pub dataview: usize,
    /// Templater's `<% … %>`.
    pub templater: usize,
}

/// The note's lines, each with its zone: the frontmatter at the top, fenced code, and the rest.
pub fn zones(text: &str) -> Vec<(Range<usize>, Zone)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut front = text.starts_with("---\n") || text.starts_with("---\r\n");
    let mut fence: Option<(char, usize)> = None;
    let mut first = true;
    for line in text.split_inclusive('\n') {
        let range = at..at + line.len();
        at += line.len();
        let bare = line.trim_end_matches(['\n', '\r']);
        if front {
            out.push((range, Zone::Frontmatter));
            if !first && (bare == "---" || bare == "...") {
                front = false;
            }
            first = false;
            continue;
        }
        first = false;
        let trimmed = bare.trim_start();
        let opener = trimmed
            .chars()
            .next()
            .filter(|c| *c == '`' || *c == '~')
            .map(|c| (c, trimmed.chars().take_while(|&d| d == c).count()))
            .filter(|(_, n)| *n >= 3);
        match (fence, opener) {
            (Some((c, n)), Some((d, m))) if c == d && m >= n && trimmed[m..].trim().is_empty() => {
                out.push((range, Zone::Code));
                fence = None;
            }
            (Some(_), _) => out.push((range, Zone::Code)),
            (None, Some(open)) => {
                out.push((range, Zone::Code));
                fence = Some(open);
            }
            (None, None) => out.push((range, Zone::Prose)),
        }
    }
    out
}

/// The info word of each fenced block (`dataview` for ```` ```dataview ````).
fn fence_info(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|&d| d == c).count();
    (n >= 3).then(|| t[n..].split_whitespace().next().unwrap_or(""))
}

/// Counts what a note shows as plain text in pile.
pub fn marks(text: &str) -> Marks {
    let mut marks = Marks::default();
    let mut fence: Option<(char, usize)> = None;
    let mut comment_marks = 0;
    for (range, zone) in zones(text) {
        let line = &text[range];
        match zone {
            Zone::Code => {
                let t = line.trim_start();
                let opener = t
                    .chars()
                    .next()
                    .filter(|c| *c == '`' || *c == '~')
                    .map(|c| (c, t.chars().take_while(|&d| d == c).count()))
                    .filter(|(_, n)| *n >= 3);
                match (fence, opener) {
                    (None, Some(open)) => {
                        fence = Some(open);
                        let info = fence_info(line).unwrap_or("");
                        if info == "dataview" || info == "dataviewjs" {
                            marks.dataview += 1;
                        }
                    }
                    (Some((c, n)), Some((d, m))) if c == d && m >= n => fence = None,
                    _ => {}
                }
            }
            Zone::Prose => {
                fence = None;
                for (piece, code) in inline_code(line) {
                    if !code {
                        comment_marks += piece.matches("%%").count();
                        marks.templater += piece.matches("<%").count();
                    }
                }
            }
            Zone::Frontmatter => {}
        }
    }
    marks.comments = comment_marks / 2;
    marks
}

/// A line split into what's inside `code spans` (true) and what isn't.
fn inline_code(line: &str) -> Vec<(&str, bool)> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
        // The closing run of the same length.
        let mut j = i + n;
        let mut close = None;
        while j < bytes.len() {
            if bytes[j] == b'`' {
                let m = bytes[j..].iter().take_while(|&&b| b == b'`').count();
                if m == n {
                    close = Some(j);
                    break;
                }
                j += m;
            } else {
                j += 1;
            }
        }
        match close {
            Some(j) => {
                out.push((&line[start..i], false));
                out.push((&line[i..j + n], true));
                start = j + n;
                i = start;
            }
            None => i += n,
        }
    }
    out.push((&line[start..], false));
    out
}

/// A link found in a note, where it is, and where its replaceable part is.
#[derive(Clone, Debug)]
pub struct Found<'a> {
    pub link: Link<'a>,
    pub zone: Zone,
    /// The part a rewrite replaces: inside `[[…]]`, or the Markdown link's destination with its
    /// `<…>`.
    pub replace: Range<usize>,
}

/// Every link in `text`, in order, with its zone; none in code.
pub fn links(text: &str) -> Vec<Found<'_>> {
    let mut out = Vec::new();
    for (range, zone) in zones(text) {
        if zone == Zone::Code {
            continue;
        }
        let line = &text[range.clone()];
        let mut offset = range.start;
        for (piece, code) in inline_code(line) {
            if !code {
                links_in(piece, offset, zone, &mut out);
            }
            offset += piece.len();
        }
    }
    out
}

fn links_in<'a>(s: &'a str, offset: usize, zone: Zone, out: &mut Vec<Found<'a>>) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'[' {
            i += 1;
            continue;
        }
        let embed = i > 0 && b[i - 1] == b'!';
        if b.get(i + 1) == Some(&b'[') {
            let inner_start = i + 2;
            if let Some(len) = s[inner_start..].find("]]") {
                let inner = &s[inner_start..inner_start + len];
                if !inner.is_empty() && !inner.contains('[') {
                    out.push(Found {
                        link: wiki(inner, embed),
                        zone,
                        replace: offset + inner_start..offset + inner_start + len,
                    });
                    i = inner_start + len + 2;
                    continue;
                }
            }
            i += 2;
            continue;
        }
        // `[text](dest)`: the text's closing bracket, nested brackets counted.
        let mut depth = 0;
        let mut close = None;
        let mut j = i;
        while j < b.len() {
            match b[j] {
                b'\\' => j += 1,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(j);
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
        let Some(close) = close else {
            i += 1;
            continue;
        };
        if b.get(close + 1) != Some(&b'(') {
            i += 1;
            continue;
        }
        let dest_start = close + 2;
        let rest = &s[dest_start..];
        let (dest, angle, len) = if let Some(after) = rest.strip_prefix('<') {
            match after.find(['>', '\n']) {
                Some(end) if after.as_bytes()[end] == b'>' => (&after[..end], true, end + 2),
                _ => {
                    i = close + 1;
                    continue;
                }
            }
        } else {
            let mut depth = 0i32;
            let end = rest
                .char_indices()
                .find(|&(_, c)| match c {
                    '(' => {
                        depth += 1;
                        false
                    }
                    ')' if depth == 0 => true,
                    ')' => {
                        depth -= 1;
                        false
                    }
                    c => c.is_whitespace(),
                })
                .map_or(rest.len(), |(k, _)| k);
            (&rest[..end], false, end)
        };
        if !dest.is_empty() {
            out.push(Found {
                link: Link::Markdown { embed, dest, angle },
                zone,
                replace: offset + dest_start..offset + dest_start + len,
            });
        }
        i = dest_start + len;
    }
}

fn wiki(inner: &str, embed: bool) -> Link<'_> {
    let (head, shown, escaped) = match inner.find('|') {
        Some(p) if p > 0 && inner.as_bytes()[p - 1] == b'\\' => {
            (&inner[..p - 1], Some(&inner[p + 1..]), true)
        }
        Some(p) => (&inner[..p], Some(&inner[p + 1..]), false),
        None => (inner, None, false),
    };
    let (target, part) = match head.find('#') {
        Some(p) => (&head[..p], Some(&head[p + 1..])),
        None => (head, None),
    };
    Link::Wiki {
        embed,
        target,
        part,
        shown,
        escaped,
    }
}

/// Replaces each link's replaceable part `rewrite` returns new text for; returns the new text
/// and how many changed.
pub fn rewrite(text: &str, mut rewrite: impl FnMut(&Found<'_>) -> Option<String>) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut changed = 0;
    for found in links(text) {
        if let Some(new) = rewrite(&found) {
            out.push_str(&text[at..found.replace.start]);
            out.push_str(&new);
            at = found.replace.end;
            changed += 1;
        }
    }
    out.push_str(&text[at..]);
    (out, changed)
}

/// `%20` and the like, decoded; text that isn't valid percent-encoding is kept as written.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(hex) = s.get(i + 1..i + 3)
            && let Ok(v) = u8::from_str_radix(hex, 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<Link<'_>> {
        links(text).into_iter().map(|f| f.link).collect()
    }

    #[test]
    fn finds_wiki_links_embeds_and_markdown_links() {
        let text = "See [[Oct 01, 2024]] and [[Work/Plan#Goals|the plan]].\n\
                    ![[Pasted image.png|300]] ![[Note#^abc]]\n\
                    | a | [[Note\\|shown]] |\n\
                    [day](<Daily Notes/Oct 01, 2024.md#Tasks>) ![x](Assets/a%20b.png \"t\") [w](https://x.org/(a))\n";
        assert_eq!(
            found(text),
            vec![
                Link::Wiki { embed: false, target: "Oct 01, 2024", part: None, shown: None, escaped: false },
                Link::Wiki { embed: false, target: "Work/Plan", part: Some("Goals"), shown: Some("the plan"), escaped: false },
                Link::Wiki { embed: true, target: "Pasted image.png", part: None, shown: Some("300"), escaped: false },
                Link::Wiki { embed: true, target: "Note", part: Some("^abc"), shown: None, escaped: false },
                Link::Wiki { embed: false, target: "Note", part: None, shown: Some("shown"), escaped: true },
                Link::Markdown { embed: false, dest: "Daily Notes/Oct 01, 2024.md#Tasks", angle: true },
                Link::Markdown { embed: true, dest: "Assets/a%20b.png", angle: false },
                Link::Markdown { embed: false, dest: "https://x.org/(a)", angle: false },
            ]
        );
    }

    #[test]
    fn leaves_code_alone_and_marks_frontmatter() {
        let text = "---\nup: \"[[Oct 01, 2024]]\"\n---\n`[[not]]` [[yes]]\n```\n[[no]]\n```\n~~~~js\n[[no]]\n~~~~\n";
        let all = links(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].zone, Zone::Frontmatter);
        assert_eq!(all[1].zone, Zone::Prose);
        assert!(matches!(all[1].link, Link::Wiki { target: "yes", .. }));
    }

    #[test]
    fn rewrites_only_what_is_asked() {
        let text = "a [[x]] b [[y|Y]] c\n";
        let (out, n) = rewrite(text, |f| match f.link {
            Link::Wiki { target: "x", .. } => Some("z|x".into()),
            _ => None,
        });
        assert_eq!((out.as_str(), n), ("a [[z|x]] b [[y|Y]] c\n", 1));
    }

    #[test]
    fn counts_what_pile_shows_as_text() {
        let text = "%% hidden %% and `%% code %%`\n%%\nlong\n%%\n```dataview\nLIST\n```\n```dataviewjs\ndv.x\n```\n<% tp.date.now() %>\n";
        assert_eq!(marks(text), Marks { comments: 2, dataview: 2, templater: 1 });
    }

    #[test]
    fn decodes_percent_escapes() {
        assert_eq!(percent_decode("Daily%20Notes/Oct%2001.md"), "Daily Notes/Oct 01.md");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
