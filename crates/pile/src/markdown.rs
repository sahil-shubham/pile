//! Styled source markdown (the iA Writer model): every character stays visible; structure is shown
//! with weight, colour and quiet markers.
//!
//! `marks` parses with pulldown-cmark and assigns each byte a set of roles. The highlighter turns
//! runs of identical roles into styles through the style system's resolver, so colours live only
//! in `style.rs`.

use std::ops::Range;

use gpui_kit::base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope,
};
use gpui_kit::{Context, HighlightStyle, SharedString, Window};
use pulldown_cmark::{CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};

/// What a byte is, structurally. A byte can have several roles (bold text inside a heading).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum Role {
    /// Syntax characters: `#`, `**`, `` ` ``, `- `, `>`, `[`, `](`, `)`.
    Marker = 1 << 0,
    Heading = 1 << 1,
    Strong = 1 << 2,
    Emphasis = 1 << 3,
    Strike = 1 << 4,
    Code = 1 << 5,
    CodeBlock = 1 << 6,
    Link = 1 << 7,
    Url = 1 << 8,
    Quote = 1 << 9,
    /// A checked task's text.
    Done = 1 << 10,
}

impl Role {
    /// Every role, in the order styles are layered: later colours win, so markers come last and
    /// stay quiet even inside a heading or a link.
    pub const ALL: [Role; 11] = [
        Role::Heading,
        Role::Strong,
        Role::Emphasis,
        Role::Strike,
        Role::Code,
        Role::CodeBlock,
        Role::Link,
        Role::Quote,
        Role::Done,
        Role::Url,
        Role::Marker,
    ];

    /// The name the style resolver knows this role by.
    pub fn name(self) -> &'static str {
        match self {
            Role::Marker => "md.marker",
            Role::Heading => "md.heading",
            Role::Strong => "md.strong",
            Role::Emphasis => "md.emphasis",
            Role::Strike => "md.strike",
            Role::Code => "md.code",
            Role::CodeBlock => "md.code_block",
            Role::Link => "md.link",
            Role::Url => "md.url",
            Role::Quote => "md.quote",
            Role::Done => "md.done",
        }
    }
}

/// A set of roles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles(u16);

impl Roles {
    pub fn has(self, role: Role) -> bool {
        self.0 & role as u16 != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

struct Marks<'a> {
    text: &'a str,
    roles: Vec<u16>,
}

impl Marks<'_> {
    fn add(&mut self, range: Range<usize>, role: Role) {
        let end = range.end.min(self.roles.len());
        for r in &mut self.roles[range.start.min(end)..end] {
            *r |= role as u16;
        }
    }

    /// Marks a run of `chars` at the start of `range` (after leading spaces) as markers.
    fn leading(&mut self, range: &Range<usize>, chars: &[u8], max: usize) -> usize {
        let bytes = self.text.as_bytes();
        let mut i = range.start;
        while i < range.end && bytes[i] == b' ' {
            i += 1;
        }
        let start = i;
        while i < range.end && i - start < max && chars.contains(&bytes[i]) {
            i += 1;
        }
        self.add(start..i, Role::Marker);
        i
    }

    /// Marks a run of `chars` at the end of `range` as markers.
    fn trailing(&mut self, range: &Range<usize>, chars: &[u8], max: usize) {
        let bytes = self.text.as_bytes();
        let mut i = range.end;
        while i > range.start && range.end - i < max && chars.contains(&bytes[i - 1]) {
            i -= 1;
        }
        self.add(i..range.end, Role::Marker);
    }

    /// Marks the `>` at the start of each line in a block quote.
    fn quote_markers(&mut self, range: &Range<usize>) {
        let bytes = self.text.as_bytes();
        let mut line = range.start;
        while line < range.end {
            let mut i = line;
            while i < range.end && bytes[i] == b' ' {
                i += 1;
            }
            if i < range.end && bytes[i] == b'>' {
                let end = if bytes.get(i + 1) == Some(&b' ') {
                    i + 2
                } else {
                    i + 1
                };
                self.add(i..end.min(range.end), Role::Marker);
            }
            match self.text[line..range.end].find('\n') {
                Some(n) => line += n + 1,
                None => break,
            }
        }
    }

    /// Marks the first and last line of a fenced code block as markers.
    fn fences(&mut self, range: &Range<usize>) {
        let block = &self.text[range.clone()];
        let first_end = block.find('\n').map_or(range.end, |n| range.start + n);
        self.add(range.start..first_end, Role::Marker);
        let trimmed = block.trim_end_matches('\n');
        if let Some(n) = trimmed.rfind('\n') {
            let last = range.start + n + 1;
            if trimmed[n + 1..].trim_start().starts_with(['`', '~']) {
                self.add(last..range.start + trimmed.len(), Role::Marker);
            }
        }
    }
}

/// Roles for every byte of `text`.
pub fn marks(text: &str) -> Vec<Roles> {
    let mut m = Marks {
        text,
        roles: vec![0; text.len()],
    };
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut in_done_item: Vec<bool> = Vec::new();
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { .. }) => {
                m.add(range.clone(), Role::Heading);
                if text[range.clone()].trim_start_matches(' ').starts_with('#') {
                    let after = m.leading(&range, b"#", 6);
                    m.add(after..(after + 1).min(range.end), Role::Marker);
                    // An optional closing sequence: ` ###` at the end of the line.
                    let line = text[range.clone()].trim_end_matches(['\n', '\r', ' ']);
                    let hashes = line.len() - line.trim_end_matches('#').len();
                    let before = line.len() - hashes;
                    if hashes > 0 && before > 0 && line.as_bytes()[before - 1] == b' ' {
                        m.add(
                            range.start + before - 1..range.start + line.len(),
                            Role::Marker,
                        );
                    }
                } else if let Some(n) = text[range.clone()].trim_end_matches('\n').rfind('\n') {
                    // Setext: the underline line is the marker.
                    m.add(range.start + n + 1..range.end, Role::Marker);
                }
            }
            Event::Start(Tag::Strong) => {
                m.add(range.clone(), Role::Strong);
                m.leading(&range, b"*_", 2);
                m.trailing(&range, b"*_", 2);
            }
            Event::Start(Tag::Emphasis) => {
                m.add(range.clone(), Role::Emphasis);
                m.leading(&range, b"*_", 1);
                m.trailing(&range, b"*_", 1);
            }
            Event::Start(Tag::Strikethrough) => {
                m.add(range.clone(), Role::Strike);
                m.leading(&range, b"~", 2);
                m.trailing(&range, b"~", 2);
            }
            Event::Code(_) => {
                m.add(range.clone(), Role::Code);
                m.leading(&range, b"`", usize::MAX);
                m.trailing(&range, b"`", usize::MAX);
            }
            Event::Start(Tag::Link { link_type, .. }) => {
                let span = &text[range.clone()];
                match link_type {
                    LinkType::Autolink | LinkType::Email => {
                        m.add(range.clone(), Role::Link);
                        m.leading(&range, b"<", 1);
                        m.trailing(&range, b">", 1);
                    }
                    LinkType::Inline => {
                        if let Some(split) = span.rfind("](") {
                            let mid = range.start + split;
                            m.add(range.start..mid, Role::Link);
                            m.add(range.start..range.start + 1, Role::Marker);
                            m.add(mid..mid + 2, Role::Marker);
                            m.add(mid + 2..range.end - 1, Role::Url);
                            m.add(range.end - 1..range.end, Role::Marker);
                        }
                    }
                    _ => m.add(range.clone(), Role::Link),
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                m.add(range.clone(), Role::Quote);
                m.quote_markers(&range);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                m.add(range.clone(), Role::CodeBlock);
                if matches!(kind, CodeBlockKind::Fenced(_)) {
                    m.fences(&range);
                }
            }
            Event::Start(Tag::Item) => {
                let end = m.leading(&range, b"-*+0123456789.)", 10);
                m.add(end..(end + 1).min(range.end), Role::Marker);
                in_done_item.push(false);
            }
            Event::End(TagEnd::Item) => {
                in_done_item.pop();
            }
            Event::TaskListMarker(done) => {
                m.add(range.clone(), Role::Marker);
                if let Some(last) = in_done_item.last_mut() {
                    *last = done;
                }
            }
            Event::Text(_) if in_done_item.last() == Some(&true) => m.add(range, Role::Done),
            Event::Rule => m.add(range, Role::Marker),
            _ => {}
        }
    }
    m.roles.into_iter().map(Roles).collect()
}

/// Feeds the editor styled runs for markdown.
pub struct MarkdownHighlighter {
    roles: Vec<Roles>,
}

impl MarkdownHighlighter {
    pub const LANGUAGE: &'static str = "markdown";

    pub fn new() -> Self {
        Self { roles: Vec::new() }
    }
}

impl Default for MarkdownHighlighter {
    fn default() -> Self {
        Self::new()
    }
}

impl InputHighlighter for MarkdownHighlighter {
    fn language(&self) -> SharedString {
        Self::LANGUAGE.into()
    }

    fn update(
        &mut self,
        _edit: Option<InputEdit>,
        text: &Rope,
        _folding: bool,
        _window: &mut Window,
        _cx: &mut Context<EditorState>,
    ) {
        // Pages are kilobytes; a full reparse is well under a millisecond (see benches/frame.rs).
        self.roles = marks(&text.to_string());
    }

    fn styles(
        &self,
        range: &Range<usize>,
        resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        let end = range.end.min(self.roles.len());
        let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut start = range.start;
        while start < end {
            let roles = self.roles[start];
            let mut next = start + 1;
            while next < end && self.roles[next] == roles {
                next += 1;
            }
            let style = Role::ALL
                .iter()
                .filter(|role| roles.has(**role))
                .filter_map(|role| resolver.style(role.name()))
                .fold(HighlightStyle::default(), HighlightStyle::highlight);
            runs.push((start..next, style));
            start = next;
        }
        if end < range.end {
            runs.push((end.max(range.start)..range.end, HighlightStyle::default()));
        }
        runs
    }

    fn fold_ranges(&self, _text: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

// ---- writing aids ---------------------------------------------------------------------------
//
// Pure rules over one line of text; the window applies them as ordinary, undoable edits.

/// A list item's leading structure: indent, bullet or number, optional task box, one space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    pub indent: usize,
    /// `-`, `*`, `+`, or a number with `.` / `)`.
    pub bullet: String,
    /// `Some(done)` for a task item.
    pub task: Option<bool>,
    /// Byte length of everything before the item's text.
    pub prefix_len: usize,
}

impl ListItem {
    pub fn parse(line: &str) -> Option<ListItem> {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let rest = &line[indent..];
        let bullet_len = if rest.starts_with(['-', '*', '+']) {
            1
        } else {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            let delim = rest.as_bytes().get(digits);
            if (1..=9).contains(&digits) && matches!(delim, Some(b'.') | Some(b')')) {
                digits + 1
            } else {
                return None;
            }
        };
        let after = &rest[bullet_len..];
        if !(after.is_empty() || after.starts_with(' ')) {
            return None;
        }
        let mut prefix_len = indent + bullet_len + usize::from(!after.is_empty());
        let tail = &line[prefix_len..];
        let task = match tail.get(..3) {
            Some("[ ]") => Some(false),
            Some("[x]") | Some("[X]") => Some(true),
            _ => None,
        };
        if task.is_some() && (tail.len() == 3 || tail[3..].starts_with(' ')) {
            prefix_len += 3 + usize::from(tail.len() > 3);
        }
        let task = task.filter(|_| prefix_len > indent + bullet_len + 1);
        Some(ListItem {
            indent,
            bullet: rest[..bullet_len].to_owned(),
            task,
            prefix_len,
        })
    }

    /// The prefix the next item starts with: same indent and bullet, the next number, an open task.
    pub fn next_prefix(&self) -> String {
        let bullet = match self.bullet.strip_suffix(['.', ')']) {
            Some(n) => {
                let delim = &self.bullet[n.len()..];
                format!("{}{delim}", n.parse::<u32>().unwrap_or(0) + 1)
            }
            None => self.bullet.clone(),
        };
        let task = if self.task.is_some() { "[ ] " } else { "" };
        format!("{}{bullet} {task}", " ".repeat(self.indent))
    }
}

/// What Enter should do at `caret` (a byte offset within `line`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnEnter {
    /// An ordinary newline.
    Newline,
    /// A newline followed by this prefix (the next list item or quote line).
    Continue(String),
    /// The item is empty: replace its prefix (this range of the line) with a newline, ending the
    /// list with a blank line so what's typed next is a new paragraph, not part of the last item.
    End(Range<usize>),
}

pub fn on_enter(line: &str, caret: usize) -> OnEnter {
    if let Some(item) = ListItem::parse(line) {
        if caret < item.prefix_len {
            return OnEnter::Newline;
        }
        if line[item.prefix_len..].trim().is_empty() {
            return OnEnter::End(0..line.len());
        }
        return OnEnter::Continue(item.next_prefix());
    }
    let quote_len = line.len() - line.trim_start_matches(['>', ' ']).len();
    if quote_len > 0 && line.trim_start().starts_with('>') && caret >= quote_len {
        if line[quote_len..].trim().is_empty() {
            return OnEnter::End(0..line.len());
        }
        return OnEnter::Continue(line[..quote_len].to_owned());
    }
    OnEnter::Newline
}

/// Toggles a task on this line: `[ ]` ↔ `[x]`; a list item without a box gets one; a plain line
/// becomes `- [ ] line`. Returns the byte range of the line to replace and its replacement.
pub fn toggle_task(line: &str) -> (Range<usize>, String) {
    match ListItem::parse(line) {
        Some(item) => match item.task {
            Some(done) => {
                let box_at = item.indent + item.bullet.len() + 1;
                (
                    box_at..box_at + 3,
                    if done { "[ ]" } else { "[x]" }.to_owned(),
                )
            }
            None => {
                let at = item.prefix_len;
                (at..at, "[ ] ".to_owned())
            }
        },
        None => {
            let indent = line.len() - line.trim_start().len();
            (indent..indent, "- [ ] ".to_owned())
        }
    }
}

/// Wraps `selected` (a byte range of `text`) in `marker`, or unwraps it if it's already wrapped.
/// Returns the range of `text` to replace, its replacement, and the new selection.
pub fn toggle_wrap(
    text: &str,
    selected: Range<usize>,
    marker: &str,
) -> (Range<usize>, String, Range<usize>) {
    let m = marker.len();
    let inner = &text[selected.clone()];
    // Selection includes the markers: `**word**`.
    if inner.len() >= 2 * m && inner.starts_with(marker) && inner.ends_with(marker) {
        let unwrapped = inner[m..inner.len() - m].to_owned();
        let len = unwrapped.len();
        return (
            selected.clone(),
            unwrapped,
            selected.start..selected.start + len,
        );
    }
    // Markers sit just outside the selection: **[word]**.
    let before = selected
        .start
        .checked_sub(m)
        .filter(|s| text.is_char_boundary(*s));
    if let Some(start) = before
        && text[start..selected.start] == *marker
        && text.get(selected.end..selected.end + m) == Some(marker)
    {
        let unwrapped = inner.to_owned();
        let len = unwrapped.len();
        return (start..selected.end + m, unwrapped, start..start + len);
    }
    let wrapped = format!("{marker}{inner}{marker}");
    let start = selected.start + m;
    (selected.clone(), wrapped, start..start + inner.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text of every byte with `role`, joined in order; runs separated by `|`.
    fn with(text: &str, role: Role) -> String {
        let roles = marks(text);
        let mut out = String::new();
        let mut prev = false;
        for (i, c) in text.char_indices() {
            let on = roles[i].has(role);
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
        assert_eq!(with(text, Role::Heading), "# Morning\n|### Plan ###\n");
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
    fn list_and_task_markers_are_quiet_and_done_tasks_are_marked() {
        let text = "- one\n- [ ] open\n- [x] closed\n1. first\n";
        assert_eq!(with(text, Role::Marker), "- |- [ ]|- [x]|1. ");
        assert_eq!(with(text, Role::Done), "closed");
    }

    #[test]
    fn quotes_and_fences() {
        let text = "> quoted\n> more\n\n```rust\nlet x = 1;\n```\n";
        assert_eq!(with(text, Role::Marker), "> |> |```rust|```");
        assert_eq!(with(text, Role::CodeBlock), "```rust\nlet x = 1;\n```");
    }

    #[test]
    fn nested_inline_marks_combine() {
        let roles = marks("# a **b**");
        let b = 6; // the "b"
        assert!(roles[b].has(Role::Heading) && roles[b].has(Role::Strong));
    }

    #[test]
    fn plain_prose_and_odd_input_have_no_roles_and_no_panics() {
        assert!(
            marks("just words.\nmore words")
                .iter()
                .all(|r| r.is_empty())
        );
        for odd in [
            "**",
            "`",
            "[x](",
            "# ",
            "- [",
            "~~~",
            "> ",
            "日本 **語**",
            "\n\n\n",
            "",
        ] {
            let _ = marks(odd);
        }
    }

    #[test]
    fn enter_continues_lists_numbers_tasks_and_quotes() {
        let at_end = |line: &str| on_enter(line, line.len());
        assert_eq!(at_end("- one"), OnEnter::Continue("- ".into()));
        assert_eq!(at_end("  * nested"), OnEnter::Continue("  * ".into()));
        assert_eq!(at_end("9. nine"), OnEnter::Continue("10. ".into()));
        assert_eq!(at_end("3) three"), OnEnter::Continue("4) ".into()));
        assert_eq!(
            at_end("- [x] done"),
            OnEnter::Continue("- [ ] ".into()),
            "the next task starts open"
        );
        assert_eq!(at_end("> quoted"), OnEnter::Continue("> ".into()));
        assert_eq!(at_end("plain"), OnEnter::Newline);
        assert_eq!(
            at_end("-dash"),
            OnEnter::Newline,
            "not a list without the space"
        );
        assert_eq!(
            at_end("2024. A year"),
            OnEnter::Continue("2025. ".into()),
            "CommonMark agrees, up to 9 digits"
        );
    }

    #[test]
    fn enter_on_an_empty_item_ends_the_list() {
        for line in ["- ", "-", "  - ", "1. ", "- [ ] ", "> "] {
            assert_eq!(
                on_enter(line, line.len()),
                OnEnter::End(0..line.len()),
                "{line:?}"
            );
        }
        assert_eq!(
            on_enter("- item", 1),
            OnEnter::Newline,
            "inside the marker: an ordinary newline"
        );
    }

    #[test]
    fn toggling_tasks() {
        let apply = |line: &str| {
            let (range, text) = toggle_task(line);
            let mut out = line.to_owned();
            out.replace_range(range, &text);
            out
        };
        assert_eq!(apply("- [ ] call the bank"), "- [x] call the bank");
        assert_eq!(apply("  - [x] call the bank"), "  - [ ] call the bank");
        assert_eq!(apply("12. [ ] twelve"), "12. [x] twelve");
        assert_eq!(apply("- milk"), "- [ ] milk");
        assert_eq!(apply("call the bank"), "- [ ] call the bank");
        assert_eq!(apply("  indented thought"), "  - [ ] indented thought");
    }

    #[test]
    fn wrapping_and_unwrapping_a_selection() {
        let run = |text: &str, sel: Range<usize>| {
            let (range, with, selection) = toggle_wrap(text, sel, "**");
            let mut out = text.to_owned();
            out.replace_range(range, &with);
            (out.clone(), out[selection].to_owned())
        };
        assert_eq!(
            run("a word here", 2..6),
            ("a **word** here".into(), "word".into())
        );
        assert_eq!(
            run("a **word** here", 4..8),
            ("a word here".into(), "word".into()),
            "markers outside"
        );
        assert_eq!(
            run("a **word** here", 2..10),
            ("a word here".into(), "word".into()),
            "markers inside"
        );
        assert_eq!(
            run("ab", 1..1),
            ("a****b".into(), "".into()),
            "empty selection: a pair to type into"
        );
        assert_eq!(run("日本語", 3..6), ("日**本**語".into(), "本".into()));
    }
}
