//! Highlighted text, as other Markdown tools write it: `==text==` (Obsidian, Typora, Bear) in the
//! default yellow, and `<mark style="background: #RRGGBBAA;">text</mark>` in any other colour
//! (Obsidian's Highlightr plugin; GitHub shows the `<mark>`, without its colour). The colours are
//! Highlightr's, so a page highlighted in either app looks the same in the other. Both forms stay
//! on one line, as the apps that write them do.

use std::ops::Range;

/// A highlighter colour, by name. pile draws each as a tint that suits the page's appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Colour {
    Yellow,
    Green,
    Blue,
    Pink,
    Purple,
    Red,
    Orange,
    Cyan,
    Grey,
}

impl Colour {
    pub const ALL: [Colour; 9] = [
        Colour::Yellow,
        Colour::Green,
        Colour::Blue,
        Colour::Pink,
        Colour::Purple,
        Colour::Red,
        Colour::Orange,
        Colour::Cyan,
        Colour::Grey,
    ];

    /// The colours offered when highlighting, the default first. The rest are only read.
    pub const OFFERED: [Colour; 5] = [
        Colour::Yellow,
        Colour::Green,
        Colour::Blue,
        Colour::Pink,
        Colour::Purple,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Colour::Yellow => "Yellow",
            Colour::Green => "Green",
            Colour::Blue => "Blue",
            Colour::Pink => "Pink",
            Colour::Purple => "Purple",
            Colour::Red => "Red",
            Colour::Orange => "Orange",
            Colour::Cyan => "Cyan",
            Colour::Grey => "Grey",
        }
    }

    /// Highlightr's colour, as `0xRRGGBB` (it writes them with `A6`, 65% opaque).
    pub fn rgb(self) -> u32 {
        match self {
            Colour::Yellow => 0xFFF3A3,
            Colour::Green => 0xBBFABB,
            Colour::Blue => 0xADCCFF,
            Colour::Pink => 0xFFB8EB,
            Colour::Purple => 0xD2B3FF,
            Colour::Red => 0xFF5582,
            Colour::Orange => 0xFFB86C,
            Colour::Cyan => 0xABF7F7,
            Colour::Grey => 0xCACFD9,
        }
    }

    /// The named colour nearest `rgb`, so any colour another tool wrote is drawn as one of these.
    pub fn nearest(rgb: u32) -> Colour {
        let channels = |c: u32| [(c >> 16) as i32 & 0xFF, (c >> 8) as i32 & 0xFF, c as i32 & 0xFF];
        let want = channels(rgb);
        Colour::ALL
            .into_iter()
            .min_by_key(|c| {
                let have = channels(c.rgb());
                (0..3).map(|i| (have[i] - want[i]).pow(2)).sum::<i32>()
            })
            .unwrap_or(Colour::Yellow)
    }

    /// `text` highlighted in this colour, in the form other tools read.
    pub fn wrap(self, text: &str) -> String {
        match self {
            Colour::Yellow => format!("=={text}=="),
            _ => format!("<mark style=\"background: #{:06X}A6;\">{text}</mark>", self.rgb()),
        }
    }
}

/// One highlight in a text: its opening and closing syntax, and the text between.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub open: Range<usize>,
    pub inner: Range<usize>,
    pub close: Range<usize>,
    pub colour: Colour,
}

impl Span {
    pub fn outer(&self) -> Range<usize> {
        self.open.start..self.close.end
    }
}

/// Every highlight in `text`, in order, leaving out any whose syntax starts where `quiet` says
/// (code, frontmatter, a link's address).
pub fn spans(text: &str, quiet: impl Fn(usize) -> bool) -> Vec<Span> {
    let mut found = Vec::new();
    let mut line_start = 0;
    for segment in text.split_inclusive('\n') {
        on_line(segment.trim_end_matches(['\n', '\r']), line_start, &quiet, &mut found);
        line_start += segment.len();
    }
    found
}

fn on_line(line: &str, base: usize, quiet: &impl Fn(usize) -> bool, found: &mut Vec<Span>) {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if line[i..].starts_with("<mark")
            && let Some(span) = mark(line, i)
            && !quiet(base + i)
        {
            i = span.close.end;
            found.push(shift(span, base));
            continue;
        }
        if line[i..].starts_with("==")
            && let Some(span) = equals(line, i)
            && !quiet(base + i)
        {
            i = span.close.end;
            found.push(shift(span, base));
            continue;
        }
        i += line[i..].chars().next().map_or(1, char::len_utf8);
    }
}

fn shift(span: Span, by: usize) -> Span {
    Span {
        open: span.open.start + by..span.open.end + by,
        inner: span.inner.start + by..span.inner.end + by,
        close: span.close.start + by..span.close.end + by,
        colour: span.colour,
    }
}

/// `==text==` at `at`: text that neither starts nor ends with a space, and isn't more `=`.
fn equals(line: &str, at: usize) -> Option<Span> {
    let start = at + 2;
    let first = line[start..].chars().next()?;
    if first.is_whitespace() || first == '=' {
        return None;
    }
    let end = start + line[start..].find("==")?;
    let last = line[..end].chars().next_back()?;
    if last.is_whitespace() {
        return None;
    }
    Some(Span {
        open: at..start,
        inner: start..end,
        close: end..end + 2,
        colour: Colour::Yellow,
    })
}

/// `<mark …>text</mark>` at `at`, its colour from a `background` in the tag (yellow without one).
fn mark(line: &str, at: usize) -> Option<Span> {
    let after = line.as_bytes().get(at + 5)?;
    if !matches!(after, b'>' | b' ') {
        return None;
    }
    let open_end = at + line[at..].find('>')? + 1;
    let close = open_end + line[open_end..].find("</mark>")?;
    let tag = &line[at..open_end];
    let colour = tag
        .find("background")
        .and_then(|n| tag[n..].find('#').map(|h| n + h + 1))
        .and_then(|h| {
            let hex: String = tag[h..].chars().take_while(char::is_ascii_hexdigit).collect();
            (hex.len() >= 6).then(|| u32::from_str_radix(&hex[..6], 16).ok()).flatten()
        })
        .map_or(Colour::Yellow, Colour::nearest);
    Some(Span {
        open: at..open_end,
        inner: open_end..close,
        close: close..close + "</mark>".len(),
        colour,
    })
}

/// An edit to `text`: `range` becomes `with`, and `select` is selected after (byte offsets after
/// the edit).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub with: String,
    pub select: Range<usize>,
}

/// Highlights `selection` in `colour`, or takes the highlight away (`None`). With nothing
/// selected, it acts on the highlight the caret is in (a new colour, or none). A selection that
/// touches highlights takes them in: they're unwrapped, and the whole is highlighted once. Each
/// line is highlighted on its own (both forms stay on one line), after its list, quote or
/// heading syntax. `None` when there's nothing to do.
pub fn apply(
    text: &str,
    selection: Range<usize>,
    colour: Option<Colour>,
    quiet: impl Fn(usize) -> bool,
) -> Option<Edit> {
    let all = spans(text, quiet);
    let touched: Vec<&Span> = all
        .iter()
        .filter(|s| {
            let outer = s.outer();
            if selection.is_empty() {
                outer.start < selection.start && selection.start < outer.end
                    || s.inner.end == selection.start
            } else {
                outer.start < selection.end && selection.start < outer.end
            }
        })
        .collect();
    if selection.is_empty() && touched.is_empty() {
        return None;
    }
    let start = touched
        .iter()
        .map(|s| s.open.start)
        .chain([selection.start])
        .min()?;
    let end = touched
        .iter()
        .map(|s| s.close.end)
        .chain([selection.end])
        .max()?;
    // The region without the highlights' syntax.
    let mut plain = String::new();
    let mut at = start;
    for span in &touched {
        plain.push_str(&text[at..span.open.start]);
        plain.push_str(&text[span.inner.clone()]);
        at = span.close.end;
    }
    plain.push_str(&text[at..end]);
    let with = match colour {
        None => plain,
        Some(colour) => {
            let at_line_start = start == 0 || text.as_bytes()[start - 1] == b'\n';
            plain
                .split_inclusive('\n')
                .enumerate()
                .map(|(n, line)| wrap_line(line, colour, n > 0 || at_line_start))
                .collect()
        }
    };
    if with == text[start..end] {
        return None;
    }
    let select = start..start + with.len();
    Some(Edit {
        range: start..end,
        with,
        select,
    })
}

/// One line of a highlighted selection: the text in `colour`, keeping its newline, the spaces
/// around it and, at a line's start, its list, quote or heading syntax outside.
fn wrap_line(line: &str, colour: Colour, line_start: bool) -> String {
    let body = line.trim_end_matches(['\n', '\r']);
    let ending = &line[body.len()..];
    let prefix = if line_start { block_prefix(body) } else { 0 };
    let rest = &body[prefix..];
    let text = rest.trim();
    if text.is_empty() {
        return line.to_owned();
    }
    let lead = rest.len() - rest.trim_start().len();
    let trail = &rest[lead + text.len()..];
    format!(
        "{}{}{}{trail}{ending}",
        &body[..prefix],
        &rest[..lead],
        colour.wrap(text)
    )
}

/// How much of `line` is block syntax: `- `, `- [ ] `, `1. `, `> `, `## `.
fn block_prefix(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut i = 0;
    loop {
        let start = i;
        while bytes.get(i) == Some(&b' ') {
            i += 1;
        }
        match bytes.get(i) {
            Some(b'>') => {
                i += 1;
                if bytes.get(i) == Some(&b' ') {
                    i += 1;
                }
            }
            Some(b'-' | b'*' | b'+') if bytes.get(i + 1) == Some(&b' ') => {
                i += 2;
                for task in ["[ ] ", "[x] ", "[X] "] {
                    if line[i..].starts_with(task) {
                        i += task.len();
                    }
                }
            }
            Some(b'#') => {
                let hashes = bytes[i..].iter().take_while(|&&b| b == b'#').count();
                if hashes > 6 || bytes.get(i + hashes) != Some(&b' ') {
                    return start;
                }
                i += hashes + 1;
            }
            Some(b'0'..=b'9') => {
                let digits = bytes[i..].iter().take_while(|b| b.is_ascii_digit()).count();
                if !matches!(bytes.get(i + digits), Some(b'.' | b')'))
                    || bytes.get(i + digits + 1) != Some(&b' ')
                {
                    return start;
                }
                i += digits + 2;
            }
            _ => return start,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<(String, Colour)> {
        spans(text, |_| false)
            .into_iter()
            .map(|s| (text[s.inner].to_owned(), s.colour))
            .collect()
    }

    #[test]
    fn both_forms_are_read_with_their_colours() {
        let text = "a ==first== b <mark style=\"background: #BBFABBA6;\">second</mark>\n\
                    <mark>third</mark> and <mark style=\"background: #FF5582A6;\">fourth</mark>";
        assert_eq!(
            all(text),
            [
                ("first".into(), Colour::Yellow),
                ("second".into(), Colour::Green),
                ("third".into(), Colour::Yellow),
                ("fourth".into(), Colour::Red),
            ]
        );
    }

    #[test]
    fn what_isnt_a_highlight_is_left_alone() {
        assert!(all("a == b == c").is_empty(), "spaces inside");
        assert!(all("x ==== y").is_empty(), "only equals signs");
        assert!(all("==open\nclose==").is_empty(), "across lines");
        assert!(all("<markdown>no</markdown>").is_empty(), "another tag");
    }

    #[test]
    fn a_colour_another_tool_wrote_is_drawn_as_the_nearest_named_one() {
        assert_eq!(Colour::nearest(0xFFF0A0), Colour::Yellow);
        assert_eq!(Colour::nearest(0xA0F0A0), Colour::Green);
        assert_eq!(Colour::nearest(0xCCCCDD), Colour::Grey);
    }

    #[test]
    fn wrapping_writes_the_form_each_colour_is_read_back_from() {
        for colour in Colour::OFFERED {
            let text = colour.wrap("word");
            assert_eq!(all(&text), [("word".into(), colour)], "{text}");
        }
        assert_eq!(Colour::Yellow.wrap("w"), "==w==");
    }

    #[test]
    fn quiet_places_are_skipped() {
        let text = "`==code==` ==real==";
        let found = spans(text, |i| i < 10);
        assert_eq!(found.len(), 1);
        assert_eq!(&text[found[0].inner.clone()], "real");
    }

    /// `text` with `«` `»` marking the selection (or `|` the caret), and the result the same way.
    fn run(marked: &str, colour: Option<Colour>) -> Option<String> {
        let (text, selection) = if let Some(at) = marked.find('|') {
            (marked.replacen('|', "", 1), at..at)
        } else {
            let a = marked.find('«').unwrap();
            let b = marked.find('»').unwrap() - '«'.len_utf8();
            (marked.replacen(['«', '»'], "", 2), a..b)
        };
        let edit = apply(&text, selection, colour, |_| false)?;
        let mut out = text.clone();
        out.replace_range(edit.range.clone(), &edit.with);
        out.insert(edit.select.end, '»');
        out.insert(edit.select.start, '«');
        Some(out)
    }

    #[test]
    fn a_selection_is_highlighted_and_stays_selected() {
        assert_eq!(
            run("a «good» idea", Some(Colour::Yellow)).unwrap(),
            "a «==good==» idea"
        );
        assert_eq!(
            run("a «good» idea", Some(Colour::Green)).unwrap(),
            "a «<mark style=\"background: #BBFABBA6;\">good</mark>» idea"
        );
    }

    #[test]
    fn the_caret_in_a_highlight_changes_its_colour_or_takes_it_away() {
        assert_eq!(
            run("a ==go|od== idea", Some(Colour::Blue)).unwrap(),
            "a «<mark style=\"background: #ADCCFFA6;\">good</mark>» idea"
        );
        assert_eq!(run("a ==go|od== idea", None).unwrap(), "a «good» idea");
        assert_eq!(run("a good| idea", None), None, "nothing to take away");
        assert_eq!(run("a ==go|od==", Some(Colour::Yellow)), None, "already so");
    }

    #[test]
    fn a_selection_over_highlights_takes_them_in() {
        assert_eq!(
            run("«one ==two== thr»ee", Some(Colour::Pink)).unwrap(),
            "«<mark style=\"background: #FFB8EBA6;\">one two thr</mark>»ee"
        );
        assert_eq!(run("on«e ==tw»o==", None).unwrap(), "on«e two»");
    }

    #[test]
    fn each_line_is_highlighted_after_its_list_syntax() {
        assert_eq!(
            run("«- [ ] call Ana\n\n> keep it  \n## Plan»", Some(Colour::Yellow)).unwrap(),
            "«- [ ] ==call Ana==\n\n> ==keep it==  \n## ==Plan==»"
        );
    }
}
