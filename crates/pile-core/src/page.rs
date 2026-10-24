//! A page is its frontmatter block (if any) plus its body. The editor only ever holds the body, so
//! pile's metadata never enters the user's undo stack. `Page::text` reassembles the exact file bytes.

use jiff::Zoned;
use jiff::civil::Date;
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
    /// A fresh pile page with `id` and `created`. When it changed later is in the edit log, so
    /// saving never has to rewrite the frontmatter.
    pub fn new(id: Ulid, now: &Zoned) -> Self {
        Self {
            front: Some(format!(
                "---\nid: {id}\ncreated: {}\n---\n\n",
                stamp_seconds(now)
            )),
            body: String::new(),
        }
    }

    /// A day page: its `id` and `created` come from the date alone (`day_id`), so every device
    /// that starts the same day starts it with the same bytes, and their writing merges into one
    /// page (`docs/PLAN-sync.md`). Day pages made before 2026-10-18 have a random id and the
    /// moment they were made.
    pub fn day(date: Date) -> Self {
        Self {
            front: Some(format!(
                "---\nid: {}\ncreated: {date}\n---\n\n",
                day_id(date)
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

    pub(crate) fn body_mut(&mut self) -> &mut String {
        &mut self.body
    }

    /// How many bytes of the file come before the body: the frontmatter block's.
    pub fn front_len(&self) -> usize {
        self.front.as_ref().map_or(0, String::len)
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
}

/// Whether frontmatter whose lines between its `---`s are `inner` is pile's own: nothing but the
/// keys pile writes, an `id` that is a ULID and a `created`. The editor folds such a block away
/// (`pile_markdown::Config::own_frontmatter`, PLAN-editor D26); anything else in it, yours or
/// another tool's, keeps it shown.
pub fn is_own_frontmatter(inner: &str) -> bool {
    let (mut id, mut created) = (false, false);
    for line in inner.lines().filter(|l| !l.trim().is_empty()) {
        let Some((key, value)) = line.split_once(':') else {
            return false;
        };
        let value = value.trim();
        match key {
            "id" => id = value.parse::<Ulid>().is_ok(),
            "created" => created = !value.is_empty(),
            _ => return false,
        }
    }
    id && created
}

/// A day page's id: a ULID whose time is the date's midnight in UTC and whose rest is a hash of
/// the date, the same on every device whatever its time zone.
pub fn day_id(date: Date) -> Ulid {
    let midnight = date
        .to_zoned(jiff::tz::TimeZone::UTC)
        .map_or(0, |z| z.timestamp().as_millisecond().max(0) as u64);
    let hash = blake3::hash(format!("pile day page {date}").as_bytes());
    let mut random = [0u8; 16];
    random[6..].copy_from_slice(&hash.as_bytes()[..10]);
    Ulid::from_parts(midnight, u128::from_be_bytes(random))
}

/// Length of a leading frontmatter block: `---\n`, lines, a closing `---` line, and one optional
/// blank line after it.
pub(crate) fn front_len(text: &str) -> Option<usize> {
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
        assert_eq!(
            page.text(),
            format!("---\nid: {id}\ncreated: 2026-10-08T09:14:03+05:30\n---\n\nMorning.\n")
        );
        let parsed = Page::parse(&page.text());
        assert_eq!(parsed, page);
        assert_eq!(parsed.body(), "Morning.\n");
        assert_eq!(parsed.id(), Some(id.to_string().as_str()));
        assert_eq!(parsed.field("created"), Some("2026-10-08T09:14:03+05:30"));
        assert_eq!(parsed.field("updated"), None);
    }

    #[test]
    fn only_frontmatter_with_just_pile_s_keys_is_its_own() {
        let day = Page::day("2026-10-08".parse().unwrap()).text();
        let note = Page::new(Ulid::nil(), &at("2026-10-08T09:14:03[Asia/Kolkata]")).text();
        for text in [&day, &note] {
            let inner = text.strip_prefix("---\n").unwrap().split("---\n").next().unwrap();
            assert!(is_own_frontmatter(inner), "{text:?}");
            assert!(!is_own_frontmatter(&format!("{inner}tags: [x]\n")), "another key shows it");
        }
        for inner in ["", "id: 1\ncreated: today\n", "created: today\n", "title: mine\n", "id\n"] {
            assert!(!is_own_frontmatter(inner), "{inner:?}");
        }
    }
}
