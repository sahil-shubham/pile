//! A page is its frontmatter block (if any) plus its body. The editor only ever holds the body, so
//! pile's metadata never enters the user's undo stack. `Page::text` reassembles the exact file bytes.

use jiff::Zoned;
use ulid::Ulid;

use crate::time::stamp_seconds;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// The raw frontmatter block, from the opening `---` through the closing `---` line and at most
    /// one blank line after it, kept byte-for-byte.
    front: Option<String>,
    body: String,
}

impl Page {
    /// A fresh pile page with `id`, `created` and `updated`.
    pub fn new(id: Ulid, now: &Zoned) -> Self {
        let at = stamp_seconds(now);
        Self {
            front: Some(format!(
                "---\nid: {id}\ncreated: {at}\nupdated: {at}\n---\n\n"
            )),
            body: String::new(),
        }
    }

    /// A file pile shows and saves as it is, frontmatter and all.
    pub fn whole(text: &str) -> Self {
        Self {
            front: None,
            body: text.to_owned(),
        }
    }

    pub fn parse(text: &str) -> Self {
        match front_len(text) {
            Some(len) => Self {
                front: Some(text[..len].to_owned()),
                body: text[len..].to_owned(),
            },
            None => Self {
                front: None,
                body: text.to_owned(),
            },
        }
    }

    pub fn text(&self) -> String {
        let mut out =
            String::with_capacity(self.front.as_ref().map_or(0, String::len) + self.body.len());
        if let Some(front) = &self.front {
            out.push_str(front);
        }
        out.push_str(&self.body);
        out
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn set_body(&mut self, body: impl Into<String>) {
        self.body = body.into();
    }

    pub fn has_front(&self) -> bool {
        self.front.is_some()
    }

    /// The value of a top-level `key: value` line in the frontmatter.
    pub fn field(&self, key: &str) -> Option<&str> {
        let front = self.front.as_deref()?;
        front.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?.strip_prefix(':')?;
            Some(rest.trim())
        })
    }

    /// The first line with words in the body, without a heading's `#`s: how a page is named in
    /// lists (quick open, threads).
    pub fn first_line(&self) -> &str {
        self.body
            .lines()
            .map(|l| l.trim().trim_start_matches('#').trim())
            .find(|l| !l.is_empty())
            .unwrap_or("")
    }

    pub fn id(&self) -> Option<&str> {
        self.field("id").filter(|id| !id.is_empty())
    }

    /// Rewrites the `updated:` value. Pages without that line are left alone: pile never adds
    /// metadata to a file it didn't create.
    pub fn set_updated(&mut self, now: &Zoned) -> bool {
        let Some(front) = self.front.as_mut() else {
            return false;
        };
        let mut offset = 0;
        for line in front.split_inclusive('\n') {
            if let Some(rest) = line.strip_prefix("updated:") {
                let value_start =
                    offset + "updated:".len() + (rest.len() - rest.trim_start().len());
                let value_end = offset + line.trim_end_matches(['\n', '\r']).len();
                let next = stamp_seconds(now);
                if front[value_start..value_end] == next {
                    return false;
                }
                front.replace_range(value_start..value_end, &next);
                return true;
            }
            offset += line.len();
        }
        false
    }
}

/// Length of a leading frontmatter block: `---\n`, lines, a closing `---` line, and one optional
/// blank line after it.
fn front_len(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("---\n")?;
    let mut offset = 4;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        if line.trim_end_matches('\n') == "---" {
            if text[offset..].starts_with('\n') {
                offset += 1;
            }
            return Some(offset);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Zoned {
        s.parse().unwrap()
    }

    #[test]
    fn parse_then_text_is_lossless() {
        for text in [
            "",
            "no frontmatter\n",
            "---\nid: x\n---\nbody",
            "---\nid: x\n---\n\nbody\n",
            "---\nid: x\n---\n\n\nbody",
            "---\nunterminated\nbody",
            "---\r\nid: crlf\r\n---\r\nbody",
            "---\nid: x\n---",
        ] {
            assert_eq!(Page::parse(text).text(), text, "{text:?}");
        }
    }

    #[test]
    fn new_page_round_trips_and_exposes_fields() {
        let now = at("2026-10-08T09:14:03[Asia/Kolkata]");
        let id = Ulid::nil();
        let mut page = Page::new(id, &now);
        page.set_body("Morning.\n");
        let parsed = Page::parse(&page.text());
        assert_eq!(parsed, page);
        assert_eq!(parsed.body(), "Morning.\n");
        assert_eq!(parsed.id(), Some(id.to_string().as_str()));
        assert_eq!(parsed.field("created"), Some("2026-10-08T09:14:03+05:30"));
    }

    #[test]
    fn set_updated_changes_only_the_value() {
        let mut page = Page::parse(
            "---\nid: x\ncreated: 1\nupdated: 2026-10-08T09:14:03+05:30\ntags: [a]\n---\n\nbody",
        );
        assert!(page.set_updated(&at("2026-10-08T14:32:51[Asia/Kolkata]")));
        assert_eq!(
            page.text(),
            "---\nid: x\ncreated: 1\nupdated: 2026-10-08T14:32:51+05:30\ntags: [a]\n---\n\nbody"
        );
        assert!(!page.set_updated(&at("2026-10-08T14:32:51[Asia/Kolkata]")));
    }

    #[test]
    fn set_updated_never_adds_metadata() {
        let mut page = Page::parse("---\ntitle: theirs\n---\nbody");
        assert!(!page.set_updated(&at("2026-10-08T14:32:51[Asia/Kolkata]")));
        let mut plain = Page::parse("just text");
        assert!(!plain.set_updated(&at("2026-10-08T14:32:51[Asia/Kolkata]")));
        assert_eq!(plain.text(), "just text");
    }
}
