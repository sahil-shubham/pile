//! Links between notes: typing one, and following one.
//!
//! You type `[[` and a name; pile shows the notes that match as you type and writes a standard
//! Markdown link (`[work](2026-10-14.work.md)`), so the link opens in any Markdown app. A name that
//! starts with a dot is a stem of the note you're in, beside it (`[[.work` in
//! `days/2026-10-14.md` is `days/2026-10-14.work.md`); any other name is a note in the folder's
//! `notes/`. Choosing a name no note has yet makes that note, empty, so the link leads somewhere.
//!
//! Following (`gd`, ⌘-click) works on the Markdown links pile writes, on any other relative link to
//! a file, on the wiki links already in notes (`[[Name]]`, `[[Oct 01, 2024]]` from Obsidian),
//! which are read, never rewritten, and on web addresses pasted bare (`https://…`), which open in
//! the browser. Nothing here keeps an index: notes are listed when needed.
//!
//! Everything in this module works on plain text and paths; the page wires it to the editor.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Matcher, Utf32Str};
use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::markdown::Role;

/// Where lasting notes (a name without a leading dot) live, under the window's folder.
pub const NOTES: &str = "notes";

/// The most suggestions the list shows.
pub const MAX_SUGGESTIONS: usize = 8;

/// The longest name a `[[` is read as; past it, it's just text.
const MAX_QUERY: usize = 200;

// ---- typing a link ----------------------------------------------------------------------------

/// A `[[` being typed: what the caret is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Where the `[[` starts.
    pub start: usize,
    /// What's been typed after it, up to the caret.
    pub query: String,
    /// What choosing a suggestion replaces: from the `[[` to the caret, and on through the rest of
    /// the name and its `]]` when it has one.
    pub replace: Range<usize>,
}

/// The `[[` the caret at `caret` is typing a name after, if any, on the caret's line. Not for
/// `![[` (an Obsidian image embed), and not once what's between the `[[` and the caret holds a
/// bracket (the caret is past the link, or it's become other Markdown). The editor pairs brackets
/// as you type (`[[` gives `[[]]`), so a `]]` after the caret, with only name between, is this
/// link's own: choosing replaces up to it. Code is the caller's to rule out (it needs the whole
/// text's parse).
pub fn token_at(text: &str, caret: usize) -> Option<Token> {
    if caret > text.len() || !text.is_char_boundary(caret) {
        return None;
    }
    let line_start = text[..caret].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[caret..].find('\n').map_or(text.len(), |i| caret + i);
    let before = &text[line_start..caret];
    let start = line_start + before.rfind("[[")?;
    if start > line_start && text.as_bytes()[start - 1] == b'!' {
        return None;
    }
    let query = &text[start + 2..caret];
    if query.len() > MAX_QUERY || query.contains(['[', ']']) {
        return None;
    }
    let after = &text[caret..line_end];
    let end = match after.find("]]") {
        Some(close) if !after[..close].contains(['[', ']']) => caret + close + 2,
        _ => caret,
    };
    Some(Token {
        start,
        query: query.to_owned(),
        replace: start..end,
    })
}

/// What a query names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// `.work`: a stem of the note you're in.
    Stem(String),
    /// `Bio-Hackathon`: a note in `notes/`.
    Note(String),
}

impl Wanted {
    pub fn parse(query: &str) -> Self {
        let query = query.trim();
        match query.strip_prefix('.') {
            Some(stem) => Wanted::Stem(stem.trim().to_owned()),
            None => Wanted::Note(query.to_owned()),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Wanted::Stem(name) | Wanted::Note(name) => name,
        }
    }
}

/// Why `name` can't be a note's name, if it can't: characters a file name can't hold (`/ \ :`) or
/// a link can't (`[ ] | # ^`), a leading dot, or nothing at all.
pub fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Type a name");
    }
    if name.starts_with('.') {
        return Err("A name can't start with a dot");
    }
    if name.contains(['/', '\\', ':']) {
        return Err("A name can't have / \\ or :");
    }
    if name.contains(['[', ']', '|', '#', '^']) {
        return Err("A name can't have [ ] | # or ^");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("A name can't end with a dot or a space");
    }
    Ok(())
}

/// The file a name leads to, for a note at `note` in a window on `root`. `None` for a stem when
/// there's no note to stem from.
pub fn path_for(wanted: &Wanted, note: Option<&Path>, root: &Path) -> Option<PathBuf> {
    match wanted {
        Wanted::Stem(name) => {
            let note = note?;
            let stem = note.file_stem()?.to_str()?;
            Some(note.with_file_name(format!("{stem}.{name}.md")))
        }
        Wanted::Note(name) => Some(root.join(NOTES).join(format!("{name}.md"))),
    }
}

/// The Markdown link a note in `note_dir` writes to `target`, labelled `label`:
/// `[label](relative/path.md)`.
pub fn link(note_dir: &Path, target: &Path, label: &str) -> String {
    let label: String = label.chars().filter(|c| !matches!(c, '[' | ']')).collect();
    format!("[{label}]({})", destination(note_dir, target))
}

/// How a note in `note_dir` writes the path to `target` in a link: relative, with `/`, and in
/// `<…>` when it has spaces (CommonMark's way of allowing them).
pub fn destination(note_dir: &Path, target: &Path) -> String {
    let path = relative_path(note_dir, target)
        .to_string_lossy()
        .replace('\\', "/");
    if path.contains(' ') {
        format!("<{path}>")
    } else {
        path
    }
}

/// A Markdown note in the folder, as the suggestions see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub path: PathBuf,
    /// Relative to the folder, with `/`.
    pub rel: String,
    pub modified: Option<SystemTime>,
}

impl Note {
    /// Its name: the file name without `.md`.
    pub fn name(&self) -> &str {
        self.path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
    }
}

/// Every Markdown file under `root`, for suggestions and for finding a link's note by name. The
/// walk quick open does (hidden folders, build folders and what `.gitignore` excludes skipped).
pub fn list_notes(root: &Path) -> Vec<Note> {
    pile_core::files::walk(root, 20_000)
        .into_iter()
        .filter(|e| {
            e.path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("md"))
        })
        .map(|e| Note {
            rel: e.path.to_string_lossy().replace('\\', "/"),
            path: root.join(&e.path),
            modified: e.modified,
        })
        .collect()
}

/// One line in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    /// The file, relative to the folder.
    pub detail: String,
    pub action: Action,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Link a note that's there.
    Link { path: PathBuf, label: String },
    /// Make this note, then link it.
    Create { path: PathBuf, label: String },
    /// Nothing to choose: why the name won't do.
    Invalid(&'static str),
}

/// What the list shows for `query`, typed in the note at `note`, in a window on `root`, given the
/// folder's `notes` (`None` while they're still being listed: then nothing new is offered, so a
/// note that's there but not yet listed is never made twice).
///
/// - Nothing typed: the most recently changed notes.
/// - `.name`: this note's stems that match, best first; then, unless one is named exactly that,
///   making it.
/// - `name`: every note that matches by name, best first; then, unless one is named exactly that,
///   making it in `notes/`.
pub fn suggest(
    query: &str,
    note: Option<&Path>,
    root: &Path,
    notes: Option<&[Note]>,
    matcher: &mut Matcher,
) -> Vec<Suggestion> {
    let wanted = Wanted::parse(query);
    let rel = |path: &Path| {
        path.strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    };
    let listed = notes.is_some();
    let notes = notes.unwrap_or_default();
    let others = notes.iter().filter(|n| Some(n.path.as_path()) != note);

    if query.trim().is_empty() {
        let mut recent: Vec<&Note> = others.collect();
        recent.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.rel.cmp(&b.rel)));
        return recent
            .into_iter()
            .take(MAX_SUGGESTIONS)
            .map(|n| link_to(n, n.name()))
            .collect();
    }

    // The candidates and the name each is matched (and labelled) by.
    let candidates: Vec<(&Note, String)> = match &wanted {
        Wanted::Stem(_) => {
            let Some(prefix) = note
                .and_then(|n| n.file_stem())
                .and_then(|s| s.to_str())
                .map(|s| format!("{s}."))
            else {
                return vec![Suggestion {
                    label: "This page has no file to stem from".into(),
                    detail: String::new(),
                    action: Action::Invalid("This page has no file to stem from"),
                }];
            };
            let dir = note.and_then(Path::parent);
            others
                .filter(|n| n.path.parent() == dir)
                .filter_map(|n| {
                    let stem = n.name().strip_prefix(&prefix)?;
                    (!stem.is_empty()).then(|| (n, stem.to_owned()))
                })
                .collect()
        }
        Wanted::Note(_) => others.map(|n| (n, n.name().to_owned())).collect(),
    };

    let name = wanted.name();
    let mut found: Vec<(u32, &Note, String)> = if name.is_empty() {
        candidates.into_iter().map(|(n, l)| (0, n, l)).collect()
    } else {
        let pattern = Pattern::parse(name, CaseMatching::Smart, Normalization::Smart);
        let mut buf = Vec::new();
        candidates
            .into_iter()
            .filter_map(|(n, label)| {
                let score = pattern.score(Utf32Str::new(&label, &mut buf), matcher)?;
                Some((score, n, label))
            })
            .collect()
    };
    let exact = |label: &str| label.eq_ignore_ascii_case(name);
    // Best match first; among equals, the shorter name (it's closer to what's typed: "Rea" means
    // Reading before Reading list), then the newest. With nothing after the dot, just the newest.
    let shorter = |a: &str, b: &str| {
        if name.is_empty() {
            std::cmp::Ordering::Equal
        } else {
            a.chars().count().cmp(&b.chars().count())
        }
    };
    found.sort_by(|a, b| {
        exact(&b.2)
            .cmp(&exact(&a.2))
            .then(b.0.cmp(&a.0))
            .then_with(|| shorter(&a.2, &b.2))
            .then_with(|| b.1.modified.cmp(&a.1.modified))
            .then_with(|| a.1.rel.cmp(&b.1.rel))
    });
    let has_exact = found.iter().any(|(_, _, label)| exact(label));
    let mut out: Vec<Suggestion> = found
        .into_iter()
        .take(MAX_SUGGESTIONS - 1)
        .map(|(_, n, label)| link_to(n, &label))
        .collect();

    // Offering to make a note: only once the folder's been listed (so a note that's there but not
    // listed yet isn't made again) and none is named exactly this.
    if has_exact || name.is_empty() {
        return out;
    }
    if let Err(why) = check_name(name) {
        out.push(Suggestion {
            label: why.into(),
            detail: String::new(),
            action: Action::Invalid(why),
        });
        return out;
    }
    let Some(path) = path_for(&wanted, note, root).filter(|_| listed) else {
        return out;
    };
    let label = name.to_owned();
    out.push(if path.exists() {
        // The same name in another case is the same file on the Mac: link that one.
        Suggestion {
            label: label.clone(),
            detail: rel(&path),
            action: Action::Link { path, label },
        }
    } else {
        Suggestion {
            label: format!(
                "New note {}",
                path.file_stem().and_then(|s| s.to_str()).unwrap_or(name)
            ),
            detail: rel(&path),
            action: Action::Create { path, label },
        }
    });
    out
}

fn link_to(note: &Note, label: &str) -> Suggestion {
    Suggestion {
        label: label.to_owned(),
        detail: note.rel.clone(),
        action: Action::Link {
            path: note.path.clone(),
            label: label.to_owned(),
        },
    }
}

// ---- following a link ---------------------------------------------------------------------------

/// A link the caret is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A Markdown link's destination, as written (`../notes/Bio-Hackathon.md`, `<a b.md>`).
    Path(String),
    /// A wiki link's name (`[[Name|label]]` → `Name`).
    Wiki(String),
    /// A web or mail address.
    Url(String),
}

/// The link at byte `offset` of `text`, on its line: a Markdown link (not an image), a wiki link
/// (not an embed), when `offset` is anywhere from its opening bracket to its closing one, or a
/// bare web address (not in code or frontmatter).
pub fn link_at(text: &str, offset: usize) -> Option<Target> {
    let offset = offset.min(text.len());
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    let line = &text[line_start..line_end];
    let at = offset - line_start;

    if let Some((target, _)) = written_link_at(line, at) {
        return Some(target);
    }

    // A bare address: found on the line, then checked against the whole text's code and
    // frontmatter, which only a full parse knows.
    let on_line = |taken: &dyn Fn(usize) -> bool| {
        let mut from = 0;
        while let Some(url) = bare_url(line, from, taken) {
            if url.contains(&at) {
                return Some(url);
            }
            from = url.end;
        }
        None
    };
    on_line(&|_| false)?;
    let roles = crate::markdown::marks(text);
    let quiet = |i: usize| {
        let r = roles[line_start + i];
        r.has(Role::Code) || r.has(Role::CodeBlock) || r.has(Role::Meta)
    };
    on_line(&quiet).map(|url| Target::Url(line[url].to_owned()))
}

/// The wiki link or Markdown link (not an image, not an embed) at byte `at` of `line`, from its
/// opening bracket to its closing one, with the part of the note it names after a `#`
/// (`[[Name#Heading]]`, `[x](a.md#heading)`). Bare addresses aren't looked for.
pub fn written_link_at(line: &str, at: usize) -> Option<(Target, Option<String>)> {
    // Wiki links first: CommonMark reads `[[Name]]` as text with brackets.
    let mut rest = 0;
    while let Some(open) = line[rest..].find("[[") {
        let start = rest + open;
        let Some(close) = line[start + 2..].find("]]").map(|n| start + 2 + n) else {
            break;
        };
        let embed = start > 0 && line.as_bytes()[start - 1] == b'!';
        if !embed && (start..close + 2).contains(&at) {
            let inner = line[start + 2..close].split('|').next().unwrap_or("");
            let (name, part) = match inner.split_once('#') {
                Some((name, part)) => (name, Some(part.trim()).filter(|p| !p.is_empty())),
                None => (inner, None),
            };
            let name = name.trim();
            return (!name.is_empty())
                .then(|| (Target::Wiki(name.to_owned()), part.map(str::to_owned)));
        }
        rest = close + 2;
    }

    for (event, range) in Parser::new_ext(line, Options::empty()).into_offset_iter() {
        if let Event::Start(Tag::Link { dest_url, .. }) = event
            && range.contains(&at)
            && !dest_url.is_empty()
        {
            let dest = dest_url.to_string();
            let web = ["http://", "https://", "mailto:"]
                .iter()
                .any(|scheme| dest.starts_with(scheme));
            if web {
                return Some((Target::Url(dest), None));
            }
            let part = dest
                .split_once('#')
                .map(|(_, part)| percent_decode(part))
                .filter(|p| !p.is_empty());
            return Some((Target::Path(dest), part));
        }
    }
    None
}

/// The first bare web address (`https://…`, `http://…`, `mailto:…@…`) in `text` at or after
/// `from`, as GitHub reads them: it starts a line or follows a space or `*_~(`, and runs to a
/// space or `<`, less trailing punctuation and an unmatched closing `)` or `]`. `taken(i)` is
/// true where byte `i` is already something else (code, a Markdown link): an address can't start
/// there and ends before it.
pub fn bare_url(text: &str, from: usize, taken: impl Fn(usize) -> bool) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let mut at = from;
    while let Some(colon) = text[at..].find(':').map(|n| at + n) {
        at = colon + 1;
        let before = &text[..colon];
        let Some(scheme) = ["https", "http", "mailto"]
            .into_iter()
            .find(|s| before.ends_with(s))
        else {
            continue;
        };
        let start = colon - scheme.len();
        let boundary = start == 0
            || matches!(
                bytes[start - 1],
                b' ' | b'\t' | b'\n' | b'\r' | b'*' | b'_' | b'~' | b'('
            );
        if start < from || !boundary || taken(start) {
            continue;
        }
        let rest = if scheme == "mailto" {
            colon + 1
        } else if text[colon..].starts_with("://") {
            colon + 3
        } else {
            continue;
        };
        let mut end = rest;
        for (i, c) in text[rest..].char_indices() {
            if c.is_whitespace() || c == '<' || taken(rest + i) {
                break;
            }
            end = rest + i + c.len_utf8();
        }
        while let Some(last) = text[rest..end].chars().next_back() {
            let url = &text[start..end];
            let unmatched = |open, close| url.matches(open).count() < url.matches(close).count();
            let trim = match last {
                '.' | ',' | ':' | ';' | '!' | '?' | '"' | '\'' | '*' | '_' | '~' => true,
                ')' => unmatched('(', ')'),
                ']' => unmatched('[', ']'),
                _ => false,
            };
            if !trim {
                break;
            }
            end -= last.len_utf8();
        }
        if end == rest || (scheme == "mailto" && !text[rest..end].contains('@')) {
            continue;
        }
        return Some(start..end);
    }
    None
}

/// Where following a link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Follow {
    Open(PathBuf),
    Url(String),
    /// Nothing there, under its path or its name.
    NotFound(String),
}

/// Where `target`, on the note `note` in `note_dir`, in a window on `root`, leads. `notes` (the
/// folder's notes, when listed) find a link whose path no longer leads anywhere by its file name,
/// and a wiki link by its name. Obsidian's day links (`[[Oct 01, 2024]]`) lead to that day's page;
/// a wiki link to a name with a leading dot (`[[.work]]`) to the stem of `note` beside it.
pub fn resolve(
    target: &Target,
    note: Option<&Path>,
    note_dir: &Path,
    root: &Path,
    days: &Path,
    notes: Option<&[Note]>,
) -> Follow {
    let by_name = |name: &str| -> Option<PathBuf> {
        let mut matches: Vec<&Note> = notes?
            .iter()
            .filter(|n| n.name().eq_ignore_ascii_case(name))
            .collect();
        // A note in notes/ first, then the shortest path.
        matches.sort_by_key(|n| (!n.rel.starts_with("notes/"), n.rel.len()));
        matches.first().map(|n| n.path.clone())
    };
    match target {
        Target::Url(url) => Follow::Url(url.clone()),
        Target::Path(dest) => {
            let decoded = percent_decode(dest);
            let without_part = decoded.split('#').next().unwrap_or("");
            if without_part.is_empty() {
                return Follow::NotFound(dest.clone());
            }
            let path = Path::new(without_part);
            let full = if path.is_absolute() {
                path.to_path_buf()
            } else {
                note_dir.join(path)
            };
            let full = normalize(&full);
            if full.is_file() {
                return Follow::Open(full);
            }
            path.file_stem()
                .and_then(|s| s.to_str())
                .and_then(by_name)
                .map_or_else(|| Follow::NotFound(dest.clone()), Follow::Open)
        }
        Target::Wiki(name) => {
            if let Some(day) = obsidian_day(name) {
                let page = days.join(format!("{day}.md"));
                if page.is_file() {
                    return Follow::Open(page);
                }
            }
            if let Wanted::Stem(stem) = Wanted::parse(name) {
                return path_for(&Wanted::Stem(stem), note, root)
                    .filter(|p| p.is_file())
                    .map_or_else(|| Follow::NotFound(name.clone()), Follow::Open);
            }
            let path = Path::new(name);
            let direct = [root.join(path), root.join(format!("{name}.md"))]
                .into_iter()
                .find(|p| p.is_file());
            direct
                .or_else(|| {
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.strip_suffix(".md").unwrap_or(n))
                        .and_then(by_name)
                })
                .map_or_else(|| Follow::NotFound(name.clone()), Follow::Open)
        }
    }
}

/// Obsidian's daily-note names (`Oct 01, 2024`), as a date.
fn obsidian_day(name: &str) -> Option<jiff::civil::Date> {
    jiff::civil::Date::strptime("%b %d, %Y", name.trim()).ok()
}

// ---- paths --------------------------------------------------------------------------------------

/// `to` as seen from the folder `from`.
pub fn relative_path(from: &Path, to: &Path) -> PathBuf {
    let from: Vec<Component> = from.components().collect();
    let to_parts: Vec<Component> = to.components().collect();
    let common = from
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for part in &to_parts[common..] {
        out.push(part.as_os_str());
    }
    out
}

/// `path` without `.` and `..` steps (`days/../notes/a.md` is `notes/a.md`), so the same file
/// reached through different links is the same path. Lexical: symlinks aren't followed.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `%20` and the like, as Markdown links encode spaces.
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let byte = (bytes[i] == b'%' && i + 2 < bytes.len())
            .then(|| std::str::from_utf8(&bytes[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match byte {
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
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nucleo_matcher::Config;

    /// The token at `|` in `marked`: (what's typed, where `[[` starts, the text it replaces).
    fn token(marked: &str) -> Option<(String, usize, String)> {
        let caret = marked.find('|').expect("a caret");
        let text = marked.replacen('|', "", 1);
        token_at(&text, caret).map(|t| {
            assert!(t.replace.start == t.start && t.replace.end >= caret);
            (t.query, t.start, text[t.replace].to_owned())
        })
    }

    fn some(query: &str, start: usize, replaced: &str) -> Option<(String, usize, String)> {
        Some((query.into(), start, replaced.into()))
    }

    #[test]
    fn a_token_is_a_double_bracket_being_typed_on_the_caret_line() {
        assert_eq!(token("see [[|"), some("", 4, "[["));
        assert_eq!(token("see [[.wo|"), some(".wo", 4, "[[.wo"));
        // The editor pairs brackets: `[[` is `[[|]]`, and the `]]` goes with it.
        assert_eq!(token("see [[|]]"), some("", 4, "[[]]"));
        assert_eq!(token("see [[.wo|]] on"), some(".wo", 4, "[[.wo]]"));
        // The caret moved back inside the name: what's before it is typed, all of it is replaced.
        assert_eq!(
            token("[[Bio Hack|athon]] today"),
            some("Bio Hack", 0, "[[Bio Hackathon]]")
        );
        assert_eq!(
            token("[[Bio Hack|athon today"),
            some("Bio Hack", 0, "[[Bio Hack")
        );
        assert_eq!(token("- [ ] [[x|"), some("x", 6, "[[x"));
        // Two on a line: the last one before the caret.
        assert_eq!(token("[[a]] and [[b|]]"), some("b", 10, "[[b]]"));
        // A link later on the line isn't this one's end.
        assert_eq!(token("[[a| x [[b]]"), some("a", 0, "[[a"));
        assert_eq!(token("[[|\nnext"), some("", 0, "[["));
        assert_eq!(token("[[é|]]"), some("é", 0, "[[é]]"));

        assert_eq!(token("no link |here"), None);
        assert_eq!(token("one [[\n|two"), None, "only the caret's line");
        assert_eq!(token("![[Pasted|]]"), None, "an image embed");
        assert_eq!(token("[[a]] |"), None, "past the link");
        assert_eq!(token("[[a]]|"), None, "just past it");
        assert_eq!(
            token("[[foo [work](x.md)|"),
            None,
            "brackets after it: other Markdown"
        );
        assert_eq!(token(&format!("[[{}|", "x".repeat(MAX_QUERY + 1))), None);
        assert_eq!(token("|[[a"), None, "the caret before it");
        assert_eq!(token("[|[a]]"), None, "between the brackets");
    }

    #[test]
    fn names_lead_to_files_and_links_are_markdown() {
        let root = Path::new("/pile");
        let day = Path::new("/pile/days/2026-10-14.md");
        let stem = path_for(&Wanted::parse(".work"), Some(day), root).unwrap();
        assert_eq!(stem, Path::new("/pile/days/2026-10-14.work.md"));
        assert_eq!(
            link(day.parent().unwrap(), &stem, "work"),
            "[work](2026-10-14.work.md)"
        );

        let note = path_for(&Wanted::parse("Bio Hackathon"), Some(day), root).unwrap();
        assert_eq!(note, Path::new("/pile/notes/Bio Hackathon.md"));
        assert_eq!(
            link(day.parent().unwrap(), &note, "Bio Hackathon"),
            "[Bio Hackathon](<../notes/Bio Hackathon.md>)"
        );
        // A stem of a stem, and of a lasting note.
        assert_eq!(
            path_for(&Wanted::parse(".agenda"), Some(&stem), root).unwrap(),
            Path::new("/pile/days/2026-10-14.work.agenda.md")
        );
        assert_eq!(path_for(&Wanted::parse(".x"), None, root), None);

        assert_eq!(Wanted::parse("  . work "), Wanted::Stem("work".into()));
        assert!(check_name("work meeting").is_ok());
        assert!(check_name("Été 2026").is_ok());
        for bad in ["", "a/b", "a:b", "a]b", "a|b", "a#b", ".x", "x."] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
    }

    fn notes(paths: &[(&str, u64)]) -> Vec<Note> {
        paths
            .iter()
            .map(|(rel, age)| Note {
                path: Path::new("/pile").join(rel),
                rel: (*rel).into(),
                modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 - age)),
            })
            .collect()
    }

    fn labels(query: &str, notes: Option<&[Note]>) -> Vec<String> {
        let mut matcher = Matcher::new(Config::DEFAULT);
        suggest(
            query,
            Some(Path::new("/pile/days/2026-10-14.md")),
            Path::new("/pile"),
            notes,
            &mut matcher,
        )
        .into_iter()
        .map(|s| s.label)
        .collect()
    }

    #[test]
    fn suggestions_match_as_you_type_and_offer_to_make_the_note() {
        let all = notes(&[
            ("days/2026-10-14.md", 0),
            ("days/2026-10-14.work.md", 5),
            ("days/2026-10-14.workshop.md", 3),
            ("days/2026-10-13.work.md", 1),
            ("notes/Bio-Hackathon.md", 50),
            ("notes/Reading.md", 2),
            ("notes/Reading list.md", 9),
        ]);
        let all = Some(all.as_slice());
        // Nothing typed: recent notes, not the page itself.
        assert_eq!(
            labels("", all),
            [
                "2026-10-13.work",
                "Reading",
                "2026-10-14.workshop",
                "2026-10-14.work",
                "Reading list",
                "Bio-Hackathon"
            ]
        );
        // A dot: this page's stems only, the exact one first, nothing to make.
        assert_eq!(labels(".work", all), ["work", "workshop"]);
        assert_eq!(
            labels(".", all),
            ["workshop", "work"],
            "all stems, newest first"
        );
        assert_eq!(labels(".pla", all), ["New note 2026-10-14.pla"]);
        // A name: any note, then making it in notes/.
        assert_eq!(labels("bio", all), ["Bio-Hackathon", "New note bio"]);
        assert_eq!(
            labels("Rea", all),
            ["Reading", "Reading list", "New note Rea"],
            "the closer name first, though older"
        );
        assert_eq!(labels("Bio-Hackathon", all), ["Bio-Hackathon"]);
        assert_eq!(labels("a/b", all), ["A name can't have / \\ or :"]);
        // Still listing the folder: offer nothing new, so nothing is made twice.
        assert_eq!(labels("Brand new", None), Vec::<String>::new());
        assert_eq!(labels("Brand new", Some(&[])), ["New note Brand new"]);
    }

    #[test]
    fn links_are_found_under_the_caret() {
        let line =
            "see [work](2026-10-14.work.md) and [[Oct 01, 2024|then]] ![[a.png]] <https://x.y>";
        let at = |s: &str| line.find(s).unwrap();
        assert_eq!(
            link_at(line, at("work]")),
            Some(Target::Path("2026-10-14.work.md".into()))
        );
        assert_eq!(
            link_at(line, at("[work")),
            Some(Target::Path("2026-10-14.work.md".into()))
        );
        assert_eq!(
            link_at(line, at(".md)")),
            Some(Target::Path("2026-10-14.work.md".into()))
        );
        assert_eq!(
            link_at(line, at("Oct")),
            Some(Target::Wiki("Oct 01, 2024".into()))
        );
        assert_eq!(link_at(line, at("a.png")), None, "an embed isn't followed");
        assert_eq!(link_at(line, at("see")), None);
        assert_eq!(
            link_at(line, at("x.y")),
            Some(Target::Url("https://x.y".into()))
        );
        assert_eq!(
            link_at("[a b](<../notes/a b.md>)", 1),
            Some(Target::Path("../notes/a b.md".into()))
        );
    }

    /// Every bare address in `text`, as written.
    fn bare(text: &str) -> Vec<&str> {
        let mut found = Vec::new();
        let mut from = 0;
        while let Some(url) = bare_url(text, from, |_| false) {
            from = url.end;
            found.push(&text[url]);
        }
        found
    }

    #[test]
    fn bare_addresses_end_where_github_ends_them() {
        assert_eq!(
            bare("- [ ] review PR -- https://github.com/example/repo/pull/6811"),
            ["https://github.com/example/repo/pull/6811"],
            "at the line's end"
        );
        assert_eq!(
            bare("see https://x.y/a. Then http://x.y/b, or https://x.y/c?\"!"),
            ["https://x.y/a", "http://x.y/b", "https://x.y/c"],
            "trailing punctuation isn't the address's"
        );
        assert_eq!(
            bare("(see https://x.y/a_(b)) and [https://x.y/c] (https://x.y/d)"),
            ["https://x.y/a_(b)", "https://x.y/d"],
            "a matched paren is, an unmatched one isn't"
        );
        assert_eq!(
            bare("a https://x.y/<b> c\nhttps://x.y/d"),
            ["https://x.y/", "https://x.y/d"]
        );
        assert_eq!(bare("mailto:me@x.y, mailto:nobody"), ["mailto:me@x.y"]);
        assert_eq!(
            bare("xhttps://x.y https:// https://. ftp://x.y"),
            Vec::<&str>::new(),
            "not mid-word, not an empty address"
        );
        assert_eq!(
            bare("ünïcode https://x.y/é…"),
            ["https://x.y/é…"],
            "ends on a character"
        );
    }

    #[test]
    fn bare_addresses_are_followed_but_not_in_code() {
        let text = "---\nurl: https://meta.x\n---\nhttps://a.x/1 and https://b.x/2.\n\
                    `see https://code.x` [t](https://dest.x)\n```\nhttps://fence.x\n```\n";
        let at = |s: &str| text.find(s).unwrap();
        let url = |s: &str| Some(Target::Url(s.into()));
        assert_eq!(link_at(text, at("a.x/1")), url("https://a.x/1"));
        assert_eq!(link_at(text, at("https://b")), url("https://b.x/2"));
        assert_eq!(
            link_at(text, at("x/2.") + 3),
            None,
            "the full stop isn't the address's"
        );
        assert_eq!(link_at(text, at(" and")), None);
        assert_eq!(link_at(text, at("code.x")), None, "inline code");
        assert_eq!(link_at(text, at("fence.x")), None, "a code block");
        assert_eq!(link_at(text, at("meta.x")), None, "frontmatter");
        assert_eq!(
            link_at(text, at("dest.x")),
            url("https://dest.x"),
            "a Markdown link stays the Markdown link"
        );
    }

    #[test]
    fn following_finds_the_file_by_path_name_or_day() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let days = root.join("days");
        for f in [
            "days/2024-10-01.md",
            "notes/Bio Hackathon.md",
            "old/Reading.md",
        ] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "x").unwrap();
        }
        let listed = list_notes(root);
        let go = |t: Target| resolve(&t, None, &days, root, &days, Some(&listed));
        assert_eq!(
            go(Target::Path("../notes/Bio Hackathon.md".into())),
            Follow::Open(root.join("notes/Bio Hackathon.md"))
        );
        assert_eq!(
            go(Target::Path("../notes/Bio%20Hackathon.md#plan".into())),
            Follow::Open(root.join("notes/Bio Hackathon.md"))
        );
        assert_eq!(
            go(Target::Path("../moved/Reading.md".into())),
            Follow::Open(root.join("old/Reading.md")),
            "moved: found by name"
        );
        assert_eq!(
            go(Target::Wiki("Oct 01, 2024".into())),
            Follow::Open(days.join("2024-10-01.md"))
        );
        assert_eq!(
            go(Target::Wiki("bio hackathon".into())),
            Follow::Open(root.join("notes/Bio Hackathon.md"))
        );
        assert_eq!(
            go(Target::Wiki("Nowhere".into())),
            Follow::NotFound("Nowhere".into())
        );
        assert_eq!(
            go(Target::Url("https://x.y".into())),
            Follow::Url("https://x.y".into())
        );
    }
}
