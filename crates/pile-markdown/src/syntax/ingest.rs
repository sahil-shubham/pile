//! Ingest: one window of text through pulldown-cmark into top-level blocks, with every piece of syntax as an
//! explicit span (D7, D8). Ranges the parser returns are checked (in bounds, on char boundaries, inside their
//! parent); a bad one is dropped and its text stays plain.

use std::ops::Range;

use unicase::UniCase;

use super::scan;
use super::{BlockData, BlockKind, MarkerKind, Node, NodeKind, Span, SpanKind};
use crate::colour::Colour;
use crate::pulldown::{BrokenLink, CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag};

/// pile's parser options, in one place. YAML metadata is structurally absent: frontmatter is pile's own scan
/// at byte 0 (D7). A bare marker is paragraph text (W2, `research/editor-core/writing-feel.md` §4); a lone `-` is
/// never a setext underline (W11).
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HIGHLIGHT
        | Options::ENABLE_WIKILINKS
        | Options::ENABLE_GFM_AUTOLINKS
        | Options::ENABLE_MATH
        | Options::ENABLE_BARE_MARKERS_AS_TEXT
        | Options::ENABLE_LONE_DASH_ITEMS
}

/// A window, parsed: blank bytes before its first block, then blocks tiling the rest.
#[derive(Debug, Default)]
pub(crate) struct Parsed {
    /// Leading blank bytes; they belong to the block before the window.
    pub lead: usize,
    /// `(start, data)` relative to the window, in order; each runs to the next one's start (the last to the
    /// window's end).
    pub blocks: Vec<(usize, BlockData)>,
    /// Whether the provisional line given to [`parse`] read differently from its markup (W3, W5).
    pub provisional: bool,
}

fn sub(text: &str, range: Range<usize>) -> &str {
    text.get(range).unwrap_or("")
}

/// The window's text with its line starts, so finding a line is a binary search, not a scan: nested
/// constructs on one long line would otherwise make ingest quadratic.
pub(crate) struct Src<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> Src<'a> {
    pub(crate) fn new(text: &'a str) -> Src<'a> {
        // Profiled at a tenth of a full parse as a byte loop; memchr finds the breaks with SIMD.
        let bytes = text.as_bytes();
        let mut starts = vec![0];
        for i in memchr::memchr2_iter(b'\n', b'\r', bytes) {
            if bytes.get(i) == Some(&b'\n') || bytes.get(i + 1) != Some(&b'\n') {
                starts.push(i + 1);
            }
        }
        Src { text, starts }
    }

    fn index(&self, pos: usize) -> usize {
        self.starts.partition_point(|&s| s <= pos).saturating_sub(1)
    }

    /// The start of the line holding `pos`.
    fn line_start(&self, pos: usize) -> usize {
        self.starts.get(self.index(pos)).copied().unwrap_or(0)
    }

    /// The start of the line after the one holding `pos`, or the text's end.
    fn next_line(&self, pos: usize) -> usize {
        self.starts.get(self.index(pos) + 1).copied().unwrap_or(self.text.len())
    }

    /// The end of the line holding `pos`, before its line break.
    fn line_end(&self, pos: usize) -> usize {
        let next = self.next_line(pos);
        let start = self.line_start(pos);
        let bytes = self.text.as_bytes();
        match next.checked_sub(1).and_then(|i| bytes.get(i)) {
            Some(b'\n') if next >= start + 2 && bytes.get(next - 2) == Some(&b'\r') => next - 2,
            Some(b'\n' | b'\r') if next > start => next - 1,
            _ => next,
        }
    }
}

impl std::ops::Deref for Src<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        self.text
    }
}

/// `range` without a trailing line break.
fn without_break(text: &str, range: Range<usize>) -> Range<usize> {
    let trimmed = sub(text, range.clone()).trim_end_matches(['\n', '\r']);
    range.start..range.start + trimmed.len()
}

/// A block's text, hashed to keep its id across a splice. foldhash, not std's SipHash: a full parse hashes
/// every byte once, and SipHash was a twenty-fifth of it.
pub(crate) fn hash_of(text: &str) -> u64 {
    use std::hash::BuildHasher;
    foldhash::fast::FixedState::with_seed(0).hash_one(text)
}

/// A block-level or span-level construct still open while walking events.
struct Open {
    range: Range<usize>,
    /// Index into the current top block's nodes, for block-level constructs.
    node: Option<usize>,
    /// The furthest end of anything inside so far (where a link's text ends).
    inner_end: usize,
    /// The depth of nodes opened inside it.
    child_depth: u16,
    /// Where its content ends: its own range for a leaf or an inline, what's inside for a container (whose
    /// range pulldown may run over lines it doesn't hold).
    content_end: usize,
    what: OpenKind,
}

enum OpenKind {
    Block,
    List,
    Item,
    Link { link_type: LinkType, image: bool, dest_len: usize },
    Inline,
    /// A ```` ```math ```` code block, gathering its text: the formula's TeX.
    MathFence { tex: String },
    /// Opened with a range that failed the checks: its events are dropped.
    Skipped,
}

/// A top block under construction, ranges relative to the window.
struct Top {
    start: usize,
    end: usize,
    kind: BlockKind,
    nodes: Vec<Node>,
    spans: Vec<Span>,
    /// Formulas' TeX by range (`BlockData::tex`).
    tex: Vec<(Range<usize>, String)>,
}

/// Parses `text` (a window starting at a fresh line). `outside` says which reference labels are defined elsewhere
/// in the document, `earlier` which of them before the window: a definition here of one of those is a duplicate,
/// which the full document's parser reports nowhere, so it gets no span and no label. `provisional` is the start
/// of the line being typed, if it is in the window: its markup that would reshape other lines reads as typed
/// (W3, W5).
pub(crate) fn parse(
    text: &str,
    outside: &dyn Fn(&UniCase<String>) -> bool,
    earlier: &dyn Fn(&UniCase<String>) -> bool,
    provisional: Option<usize>,
) -> Parsed {
    #[cfg(any(test, feature = "fault-injection"))]
    super::fault_injection::maybe_fault(text);

    let callback = |link: BrokenLink<'_>| -> Option<(CowStr<'_>, CowStr<'_>)> {
        outside(&UniCase::new(link.reference.to_string())).then(|| (CowStr::from(""), CowStr::from("")))
    };
    let iter = Parser::new_with_broken_link_callback_provisional(text, options(), Some(callback), provisional).into_offset_iter();
    // The first pass has read every definition before the first event. The parser keeps them in a hash map: in
    // document order, so results are deterministic.
    let mut refdefs: Vec<(UniCase<String>, Range<usize>)> =
        iter.reference_definitions().iter().map(|(label, def)| (UniCase::new(label.to_string()), def.span.clone())).collect();
    refdefs.sort_by_key(|(_, span)| (span.start, span.end));
    refdefs.retain(|(label, _)| !earlier(label));
    let bare = iter.bare_markers().to_vec();
    let provisional_read = iter.provisional_read();

    let src = Src::new(text);
    let text = &src;
    let bytes = text.as_bytes();
    let valid = |r: &Range<usize>| r.start <= r.end && r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end);

    let mut tops: Vec<Top> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    // Text runs and whether they're inside a link, for the email pass; kept only when there's an `@` to find.
    let find_emails = memchr::memchr(b'@', bytes).is_some();
    let mut texts: Vec<TextEvent<'_>> = Vec::new();
    // The furthest end of any leaf so far: a backslash under one (code, HTML) isn't an escape.
    let mut leaves_end = 0usize;

    // Opens skipped because their range failed the checks, counted so the check stays O(1) per event.
    let mut skipped = 0usize;
    // Events are consumed as they come: collecting them first was a tenth of a full parse in reallocations.
    for (event, range) in iter {
        if let Event::End(_) = &event {
            let Some(open) = stack.pop() else { continue };
            if matches!(open.what, OpenKind::Skipped) {
                skipped = skipped.saturating_sub(1);
                continue;
            }
            if let Some(top) = tops.last_mut() {
                if let Some(index) = open.node
                    && let Some(node) = top.nodes.get_mut(index)
                    && is_container_node(node.kind)
                {
                    node.range.end = open.content_end.max(node.range.start);
                }
                if stack.is_empty() {
                    top.end = top.end.max(open.content_end);
                }
                let content_end = open.content_end;
                close(text, top, open);
                if let Some(parent) = stack.last_mut() {
                    parent.content_end = parent.content_end.max(content_end);
                }
            }
            continue;
        }
        // A loose item's task marker comes inside its paragraph but before the paragraph's start (pulldown moves
        // the paragraph past it): it is checked against the item.
        let parent = if matches!(event, Event::TaskListMarker(_)) {
            stack.iter().rev().find(|o| matches!(o.what, OpenKind::Item))
        } else {
            stack.last()
        };
        let parent_ok = parent.is_none_or(|p| p.range.start <= range.start && range.end <= p.range.end);
        let ok = valid(&range) && parent_ok && skipped == 0;
        if let Some(parent) = stack.last_mut()
            && ok
        {
            parent.inner_end = parent.inner_end.max(range.end);
        }
        let Event::Start(tag) = event else {
            if !ok {
                continue;
            }
            if stack.is_empty() {
                // A top-level leaf event: only a thematic break is one.
                if matches!(event, Event::Rule) {
                    tops.push(Top { start: range.start, end: range.end, kind: BlockKind::Rule, nodes: Vec::new(), spans: Vec::new(), tex: Vec::new() });
                } else {
                    continue;
                }
            }
            if let Some(top) = tops.last_mut() {
                if let Some(parent) = stack.last_mut() {
                    parent.content_end = parent.content_end.max(range.end);
                }
                if let Event::Text(decoded) = &event {
                    // `\*`: pulldown starts the text at the escaped character, leaving the backslash uncovered.
                    if let Some(slash) = range.start.checked_sub(1)
                        && leaves_end <= slash
                        && bytes.get(slash) == Some(&b'\\')
                        && range.end > range.start
                        && bytes.get(range.start).is_some_and(u8::is_ascii_punctuation)
                    {
                        span(top, SpanKind::Escape, slash..range.start + 1);
                        marker(top, MarkerKind::Escape, slash..range.start);
                    }
                    if find_emails {
                        let in_link = stack.iter().any(|o| matches!(o.what, OpenKind::Link { .. }));
                        texts.push(TextEvent { range: range.clone(), in_link, decoded: decoded.clone() });
                    }
                }
                leaves_end = leaves_end.max(range.end);
                leaf(text, top, &mut stack, event, range);
            }
            continue;
        };
        if !ok {
            skipped += 1;
            stack.push(Open { range: range.clone(), node: None, inner_end: range.start, content_end: range.start, child_depth: child_depth(&stack), what: OpenKind::Skipped });
            continue;
        }
        if stack.is_empty() {
            tops.push(Top { start: range.start, end: range.start, kind: top_kind(text, &tag, &range), nodes: Vec::new(), spans: Vec::new(), tex: Vec::new() });
        }
        let Some(top) = tops.last_mut() else {
            skipped += 1;
            stack.push(Open { range: range.clone(), node: None, inner_end: range.start, content_end: range.start, child_depth: child_depth(&stack), what: OpenKind::Skipped });
            continue;
        };
        let open = start(text, top, &stack, tag, range);
        stack.push(open);
    }

    if find_emails {
        emails(text, &mut tops, &texts);
    }
    Parsed { provisional: provisional_read, ..tile(text, tops, refdefs, bare) }
}

/// Block containers: their ranges aren't evidence of where their text ends.
fn is_container(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::List(_)
            | Tag::Item
            | Tag::BlockQuote(_)
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListDefinition
            | Tag::ContainerBlock(..)
    )
}

fn is_container_node(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::List { .. } | NodeKind::Item { .. } | NodeKind::Quote)
}

/// The kind of a top block, from its opening tag.
fn top_kind(text: &Src<'_>, tag: &Tag<'_>, range: &Range<usize>) -> BlockKind {
    match tag {
        Tag::Heading { level, .. } => BlockKind::Heading { level: *level as u8, setext: !is_atx(sub(text, range.clone())) },
        Tag::BlockQuote(_) => BlockKind::Quote,
        Tag::CodeBlock(CodeBlockKind::Indented) => BlockKind::Code { fenced: false },
        Tag::CodeBlock(CodeBlockKind::Fenced(_)) => BlockKind::Code { fenced: true },
        Tag::HtmlBlock => BlockKind::Html { kind: scan::html_kind(sub(text, range.start..text.line_end(range.start))) },
        Tag::List(start) => BlockKind::List { ordered: start.is_some(), tight: true },
        Tag::Table(_) => BlockKind::Table,
        _ => BlockKind::Paragraph,
    }
}

fn is_atx(heading: &str) -> bool {
    heading.trim_start_matches([' ', '\t']).starts_with('#')
}

/// The depth a node opened now gets: one below the innermost open node.
fn child_depth(stack: &[Open]) -> u16 {
    stack.last().map_or(0, |o| o.child_depth)
}

fn push_node(top: &mut Top, depth: u16, kind: NodeKind, range: Range<usize>) -> usize {
    top.nodes.push(Node { kind, range, depth });
    top.nodes.len() - 1
}

fn marker(top: &mut Top, kind: MarkerKind, range: Range<usize>) {
    if range.start < range.end {
        top.spans.push(Span { kind: SpanKind::Marker(kind), range });
    }
}

fn span(top: &mut Top, kind: SpanKind, range: Range<usize>) {
    top.spans.push(Span { kind, range });
}

/// Handles a `Start` event: records the node or span and its opening markers.
fn start(text: &Src<'_>, top: &mut Top, stack: &[Open], tag: Tag<'_>, range: Range<usize>) -> Open {
    let container = is_container(&tag);
    let spans_before = top.spans.len();
    let depth = child_depth(stack);
    let mut open = Open { range: range.clone(), node: None, inner_end: range.start, content_end: range.end, child_depth: depth, what: OpenKind::Block };
    let block = |top: &mut Top, kind: NodeKind| Some(push_node(top, depth, kind, range.clone()));
    match tag {
        Tag::Paragraph => {
            open.node = block(top, NodeKind::Paragraph);
            // A paragraph directly in an item makes its list loose.
            let item_parent = stack.last().is_some_and(|p| matches!(p.what, OpenKind::Item));
            if item_parent
                && let Some(list) = stack.iter().rev().nth(1)
                && let Some(index) = list.node
                && let Some(node) = top.nodes.get_mut(index)
                && let NodeKind::List { tight, .. } = &mut node.kind
            {
                *tight = false;
            }
        }
        Tag::Heading { level, .. } => {
            let atx = is_atx(sub(text, range.clone()));
            open.node = block(top, NodeKind::Heading { level: level as u8, setext: !atx });
            heading_markers(text, top, &range, atx);
        }
        Tag::BlockQuote(_) => {
            open.node = block(top, NodeKind::Quote);
            quote_markers(text, top, &range);
        }
        Tag::CodeBlock(kind) => {
            let fenced = matches!(kind, CodeBlockKind::Fenced(_));
            open.node = block(top, NodeKind::Code { fenced });
            if fenced {
                fence_markers(text, top, &range, !stack.is_empty());
            }
            // ```` ```math ```` stays a code block (language `math`) whose text is a formula (row 94).
            if let CodeBlockKind::Fenced(info) = &kind
                && info.split_whitespace().next().is_some_and(|lang| lang.eq_ignore_ascii_case("math"))
            {
                open.what = OpenKind::MathFence { tex: String::new() };
            }
        }
        Tag::HtmlBlock => open.node = block(top, NodeKind::Html),
        Tag::List(first) => {
            open.node = block(top, NodeKind::List { ordered: first.is_some(), tight: true });
            open.what = OpenKind::List;
        }
        Tag::Item => {
            // pulldown starts an item holding only `[ ] ` after its marker, past the marker (found writing
            // Enter's empty-task rule): the item starts at its bullet.
            let start = item_start(text, &range);
            let range = start..range.end.max(start);
            open.range = range.clone();
            open.node = Some(push_node(top, depth, NodeKind::Item { task: None }, range.clone()));
            open.what = OpenKind::Item;
            bullet_marker(text, top, &range);
        }
        Tag::Table(_) => open.node = block(top, NodeKind::Table),
        Tag::TableHead => {
            open.node = block(top, NodeKind::TableHead);
            // The delimiter row is the line after the head; no event covers it.
            let delimiter = text.next_line(range.start);
            marker(top, MarkerKind::TableDelimiter, delimiter..text.line_end(delimiter));
        }
        Tag::TableRow => open.node = block(top, NodeKind::TableRow),
        Tag::TableCell => open.node = block(top, NodeKind::TableCell),
        Tag::FootnoteDefinition(_) | Tag::DefinitionList | Tag::DefinitionListTitle | Tag::DefinitionListDefinition => {
            open.node = block(top, NodeKind::Paragraph);
        }
        Tag::ContainerBlock(..) | Tag::MetadataBlock(_) => open.node = block(top, NodeKind::Paragraph),
        Tag::Emphasis => {
            open.what = OpenKind::Inline;
            delimited(text, top, SpanKind::Emphasis, MarkerKind::Emphasis, &range, 1);
        }
        Tag::Strong => {
            open.what = OpenKind::Inline;
            delimited(text, top, SpanKind::Strong, MarkerKind::Strong, &range, 2);
        }
        Tag::Strikethrough => {
            open.what = OpenKind::Inline;
            let tildes = sub(text, range.clone()).bytes().take_while(|&b| b == b'~').count().min(2);
            delimited(text, top, SpanKind::Strike, MarkerKind::Strike, &range, tildes);
        }
        Tag::Highlight => {
            open.what = OpenKind::Inline;
            delimited(text, top, SpanKind::Highlight(Colour::Yellow), MarkerKind::Highlight, &range, 2);
        }
        Tag::Superscript | Tag::Subscript => open.what = OpenKind::Inline,
        Tag::Link { link_type, dest_url, .. } => {
            open.what = OpenKind::Link { link_type, image: false, dest_len: dest_url.len() };
            open.inner_end = range.start + 1;
        }
        Tag::Image { link_type, dest_url, .. } => {
            open.what = OpenKind::Link { link_type, image: true, dest_len: dest_url.len() };
            open.inner_end = range.start + 2;
        }
    }
    if container {
        // Its own markers (a bullet, `>`s) are content; the rest comes from inside.
        open.content_end = top.spans.iter().skip(spans_before).map(|s| s.range.end).fold(range.start, usize::max);
    }
    if open.node.is_some() {
        open.child_depth = depth.saturating_add(1);
    }
    open
}

/// Handles an `End`: a link's markers need to know where its text ended.
fn close(text: &str, top: &mut Top, open: Open) {
    match open.what {
        OpenKind::Link { link_type, image, dest_len } => link_spans(text, top, &open, link_type, image, dest_len),
        OpenKind::MathFence { tex } => top.tex.push((open.range, tex)),
        _ => {}
    }
}

/// Handles a leaf event inside a top block.
fn leaf(text: &str, top: &mut Top, stack: &mut [Open], event: Event<'_>, range: Range<usize>) {
    match event {
        Event::Text(code) => {
            if let Some(Open { what: OpenKind::MathFence { tex }, .. }) = stack.last_mut() {
                tex.push_str(&code);
            }
        }
        // Typora's rule, that a closing `$` followed by a digit doesn't close (`$5 and $10`, `$x$5`), and that
        // neither `$` has a space just inside, are the vendored pulldown's own (`firstpass.rs`, `can_close`).
        Event::InlineMath(tex) => math_span(text, top, SpanKind::InlineMath, range, 1, tex.into_string()),
        Event::DisplayMath(tex) => math_span(text, top, SpanKind::DisplayMath, range, 2, tex.into_string()),
        Event::Code(_) => {
            span(top, SpanKind::Code, range.clone());
            let s = sub(text, range.clone());
            let open = s.bytes().take_while(|&b| b == b'`').count();
            let close = s.bytes().rev().take_while(|&b| b == b'`').count();
            if open > 0 && open == close && open * 2 <= s.len() {
                marker(top, MarkerKind::Code, range.start..range.start + open);
                marker(top, MarkerKind::Code, range.end - close..range.end);
            }
        }
        Event::InlineHtml(_) => span(top, SpanKind::HtmlInline, range),
        Event::HardBreak => {
            // A backslash break's `\` is syntax, hidden like an escape's; trailing spaces show nothing anyway.
            if text.as_bytes().get(range.start) == Some(&b'\\') {
                marker(top, MarkerKind::Escape, range.start..range.start + 1);
            }
            span(top, SpanKind::HardBreak, range)
        }
        // Footnotes are off (D7: they come with their own feature, as old-style footnotes).
        Event::FootnoteReference(_) => {}
        Event::TaskListMarker(checked) => {
            span(top, SpanKind::TaskMarker { checked }, range);
            if let Some(item) = stack.iter().rev().find(|o| matches!(o.what, OpenKind::Item))
                && let Some(index) = item.node
                && let Some(node) = top.nodes.get_mut(index)
            {
                node.kind = NodeKind::Item { task: Some(checked) };
            }
        }
        Event::Rule => {
            push_node(top, child_depth(stack), NodeKind::Rule, range.clone());
            marker(top, MarkerKind::Rule, without_break(text, range));
        }
        Event::Start(_) | Event::End(_) | Event::Html(_) | Event::SoftBreak => {}
    }
}

/// A formula with its `n` dollars at each end as markers, when they are there, and its TeX.
fn math_span(text: &str, top: &mut Top, kind: SpanKind, range: Range<usize>, n: usize, tex: String) {
    let s = sub(text, range.clone());
    let lead = s.bytes().take(n).filter(|&b| b == b'$').count();
    let trail = s.bytes().rev().take(n).filter(|&b| b == b'$').count();
    if lead != n || trail != n || s.len() < 2 * n {
        return;
    }
    span(top, kind, range.clone());
    marker(top, MarkerKind::Math, range.start..range.start + n);
    marker(top, MarkerKind::Math, range.end - n..range.end);
    top.tex.push((range, tex));
}

/// A span with `n` delimiter characters at each end as markers, when they are there.
fn delimited(text: &str, top: &mut Top, kind: SpanKind, mark: MarkerKind, range: &Range<usize>, n: usize) {
    span(top, kind, range.clone());
    let s = sub(text, range.clone());
    let delim = |b: u8| matches!(b, b'*' | b'_' | b'~' | b'=');
    let lead = s.bytes().take(n).filter(|&b| delim(b)).count();
    let trail = s.bytes().rev().take(n).filter(|&b| delim(b)).count();
    if n > 0 && lead == n && trail == n && s.len() >= 2 * n {
        marker(top, mark, range.start..range.start + n);
        marker(top, mark, range.end - n..range.end);
    }
}

fn link_spans(text: &str, top: &mut Top, open: &Open, link_type: LinkType, image: bool, dest_len: usize) {
    let range = open.range.clone();
    let s = sub(text, range.clone());
    if matches!(link_type, LinkType::Autolink | LinkType::Email) {
        span(top, SpanKind::Autolink, range.clone());
        if s.starts_with('<') && s.ends_with('>') && s.len() >= 2 {
            marker(top, MarkerKind::Angle, range.start..range.start + 1);
            marker(top, MarkerKind::Angle, range.end - 1..range.end);
        }
        return;
    }
    if let LinkType::WikiLink { has_pothole } = link_type {
        wikilink_spans(text, top, range, image, has_pothole, dest_len);
        return;
    }
    let (kind, open_len, open_marker) =
        if image { (SpanKind::Image, 2, MarkerKind::ImageOpen) } else { (SpanKind::Link, 1, MarkerKind::LinkOpen) };
    span(top, kind, range.clone());
    let opener = if image { "![" } else { "[" };
    if !s.starts_with(opener) {
        return;
    }
    marker(top, open_marker, range.start..range.start + open_len);
    // The text ends at the `]` after whatever came inside.
    let mid = open.inner_end.max(range.start + open_len);
    let tail = sub(text, mid..range.end);
    match link_type {
        LinkType::Inline if tail.starts_with("](") && tail.ends_with(')') && tail.len() >= 3 => {
            marker(top, MarkerKind::LinkMid, mid..mid + 2);
            span(top, SpanKind::Url, mid + 2..range.end - 1);
            marker(top, MarkerKind::LinkClose, range.end - 1..range.end);
        }
        _ if tail.starts_with(']') => marker(top, MarkerKind::LinkRef, mid..range.end),
        _ => {}
    }
}

/// `[[target]]`, `[[target|text]]`, `![[name.png]]`, `![[name.png|500]]`, checked against Obsidian's rules
/// (`parsing.md` §7.3): a target with a line break is not a link; targets are trimmed and lose one trailing `\`
/// (a pipe escaped in a table); an embed is an image only when it names one (`![[a note]]` embeds a note).
fn wikilink_spans(text: &str, top: &mut Top, range: Range<usize>, image: bool, piped: bool, dest_len: usize) {
    let open_len = if image { 3 } else { 2 };
    let s = sub(text, range.clone());
    let opener = if image { "![[" } else { "[[" };
    if !s.starts_with(opener) || !s.ends_with("]]") || s.len() < open_len + 2 || s.contains(['\n', '\r']) {
        return;
    }
    let inner = range.start + open_len..range.end - 2;
    let raw = inner.start..(inner.start + dest_len).min(inner.end);
    let target = sub(text, raw.clone());
    let lead = target.len() - target.trim_start().len();
    let mut trimmed = target.trim();
    trimmed = trimmed.strip_suffix('\\').unwrap_or(trimmed);
    let target = raw.start + lead..raw.start + lead + trimmed.len();
    if image {
        let name = sub(text, target.clone()).split('#').next().unwrap_or("");
        if !scan::is_image_name(name.trim_end()) {
            return;
        }
        let name_end = target.start + name.trim_end().len();
        span(top, SpanKind::Image, range.clone());
        marker(top, MarkerKind::ImageOpen, range.start..target.start);
        marker(top, MarkerKind::WikiTail, name_end..range.end);
        return;
    }
    span(top, SpanKind::Link, range.clone());
    if piped {
        // `[[target|` is the opener: the target hides like a link's destination, the text after `|` shows.
        marker(top, MarkerKind::LinkOpen, range.start..inner.start);
        span(top, SpanKind::Url, target);
        marker(top, MarkerKind::LinkMid, raw.end..(raw.end + 1).min(inner.end));
    } else {
        marker(top, MarkerKind::LinkOpen, range.start..inner.start);
    }
    marker(top, MarkerKind::WikiTail, range.end - 2..range.end);
}

/// ATX: the `#`s and the space after them, and a closing sequence. Setext: the underline.
fn heading_markers(text: &Src<'_>, top: &mut Top, range: &Range<usize>, atx: bool) {
    let line = without_break(text, range.start..text.line_end(range.start));
    if atx {
        let s = sub(text, line.clone());
        let at = line.start + (s.len() - s.trim_start_matches([' ', '\t']).len());
        let hashes = sub(text, at..line.end).bytes().take_while(|&b| b == b'#').count().min(6);
        let space = usize::from(matches!(text.as_bytes().get(at + hashes), Some(b' ' | b'\t')));
        marker(top, MarkerKind::Heading, at..at + hashes + space);
        let content = sub(text, line.clone()).trim_end_matches([' ', '\t']);
        let closing = content.len() - content.trim_end_matches('#').len();
        let before = content.len() - closing;
        if closing > 0 && before > 0 && line.start + before > at + hashes && matches!(content.as_bytes().get(before - 1), Some(b' ' | b'\t')) {
            marker(top, MarkerKind::Heading, line.start + before - 1..line.start + content.len());
        }
    } else {
        let body = without_break(text, range.clone());
        let underline = text.line_start(body.end.saturating_sub(1).max(body.start));
        if underline > range.start {
            marker(top, MarkerKind::Heading, underline..body.end);
        }
    }
}

/// The `>` (and one space after it) on each line of a quote, at the quote's own column.
fn quote_markers(text: &Src<'_>, top: &mut Top, range: &Range<usize>) {
    let column = range.start - text.line_start(range.start);
    let mut line = text.line_start(range.start);
    while line < range.end {
        let end = text.line_end(line);
        let at = (line + column).min(end);
        let rest = sub(text, at..end);
        let skip = rest.bytes().take(3).take_while(|&b| b == b' ').count();
        let gt = at + skip;
        if text.as_bytes().get(gt) == Some(&b'>') && gt < range.end {
            let space = usize::from(text.as_bytes().get(gt + 1) == Some(&b' '));
            marker(top, MarkerKind::Quote, gt..gt + 1 + space);
        }
        let next = text.next_line(line);
        if next <= line {
            break;
        }
        line = next;
    }
}

/// A list item's bullet or number, with the space after it.
/// The length of a list marker (`-`, `+`, `*`, `1.`, `1)`) at the start of `s`, without the space after it.
fn bullet_len(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    match bytes.first() {
        Some(b'-' | b'+' | b'*') => Some(1),
        Some(b'0'..=b'9') => {
            let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            matches!(bytes.get(digits), Some(b'.' | b')')).then_some(digits + 1)
        }
        _ => None,
    }
}

/// Where the item pulldown reports at `range` starts: `range.start`, or the last list marker before it on its
/// line when it reports a later start.
fn item_start(text: &Src<'_>, range: &Range<usize>) -> usize {
    let at = sub(text, range.start..text.line_end(range.start));
    if bullet_len(at.trim_start_matches(' ')).is_some() {
        return range.start;
    }
    let line_start = text.line_start(range.start);
    (line_start..range.start)
        .rev()
        .find(|&p| {
            let s = sub(text, p..range.start);
            bullet_len(s).is_some_and(|len| matches!(s.as_bytes().get(len), None | Some(b' ' | b'\t')))
                && (p == line_start || matches!(text.as_bytes().get(p - 1), Some(b' ' | b'\t' | b'>')))
        })
        .unwrap_or(range.start)
}

fn bullet_marker(text: &Src<'_>, top: &mut Top, range: &Range<usize>) {
    let s = sub(text, range.start..text.line_end(range.start));
    let lead = s.len() - s.trim_start_matches(' ').len();
    let bytes = s.as_bytes();
    let mut i = lead;
    match bytes.get(i) {
        Some(b'-' | b'+' | b'*') => i += 1,
        Some(b'0'..=b'9') => {
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if matches!(bytes.get(i), Some(b'.' | b')')) {
                i += 1;
            } else {
                return;
            }
        }
        _ => return,
    }
    if matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    marker(top, MarkerKind::ListBullet, range.start + lead..range.start + i);
}

/// A fenced code block's opening line, and its closing line if it has one.
fn fence_markers(text: &Src<'_>, top: &mut Top, range: &Range<usize>, nested: bool) {
    marker(top, MarkerKind::Fence, range.start..text.line_end(range.start));
    if let Some(closing) = closing_fence(text, range, nested) {
        marker(top, MarkerKind::Fence, closing);
    }
}

/// The closing fence line of the fenced code block at `range`. At the top level the line is read whole (up to
/// three spaces of indent); inside a container, from after the container's prefix (a list's indent, a
/// quote's `>`), which pulldown has already matched.
fn closing_fence(text: &Src<'_>, range: &Range<usize>, nested: bool) -> Option<Range<usize>> {
    let (ch, len) = scan::fence_open(sub(text, range.start..text.line_end(range.start)))?;
    let body = without_break(text, range.clone());
    let last = text.line_start(body.end);
    if last <= range.start {
        return None;
    }
    let s = sub(text, last..body.end);
    let at = if nested { last + (s.len() - s.trim_start_matches([' ', '\t', '>']).len()) } else { last };
    if !scan::fence_closes(sub(text, at..body.end), ch, len) {
        return None;
    }
    let fence = sub(text, at..body.end);
    Some(at + (fence.len() - fence.trim_start_matches([' ', '\t']).len())..body.end)
}

/// A text event, kept for the email pass: its source range, whether it's inside a link, and its text as the
/// parser decoded it (escapes and character references resolved).
struct TextEvent<'a> {
    range: Range<usize>,
    in_link: bool,
    decoded: CowStr<'a>,
}

/// GitHub's extended email autolinks, which cmark-gfm finds after inline parsing in its consolidated text nodes
/// outside links (`extensions/autolink.c`, `postprocess_text`). Here: each stretch of text events in no link
/// that holds an `@`, joined across touching events and across escapes (`foo\+bar@x.y` is one address, as in
/// cmark-gfm), scanned once over the decoded text and mapped back to the source. An `@` written as a character
/// reference isn't looked for. `texts` are in document order and don't overlap.
fn emails(text: &str, tops: &mut [Top], texts: &[TextEvent<'_>]) {
    // Whether event `b` continues the text of event `a`: touching, or with only an escape's backslash between.
    let joins = |a: &Range<usize>, b: &Range<usize>| {
        b.start == a.end || (b.start == a.end + 1 && text.as_bytes().get(a.end) == Some(&b'\\'))
    };
    let linkless = |i: usize| texts.get(i).filter(|t| !t.in_link);
    let mut scanned_to = 0;
    for at in memchr::memchr_iter(b'@', text.as_bytes()) {
        if at < scanned_to {
            continue;
        }
        let i = texts.partition_point(|t| t.range.end <= at);
        let Some(hit) = linkless(i) else { continue };
        if hit.range.start > at {
            continue;
        }
        let mut first = i;
        while let Some(prev) = first.checked_sub(1)
            && let (Some(before), Some(here)) = (linkless(prev), texts.get(first))
            && joins(&before.range, &here.range)
        {
            first = prev;
        }
        let mut last = i;
        while let (Some(here), Some(after)) = (texts.get(last), linkless(last + 1))
            && joins(&here.range, &after.range)
        {
            last += 1;
        }
        // The decoded run, and where each event's piece of it starts.
        let events = texts.get(first..=last).unwrap_or_default();
        let mut decoded = String::new();
        let mut starts = Vec::with_capacity(events.len());
        for event in events {
            starts.push(decoded.len());
            decoded.push_str(&event.decoded);
        }
        scanned_to = events.last().map_or(at + 1, |e| e.range.end);
        // Decoded offsets back in the source. Within an event that reads as written, the same offset there; an
        // event that doesn't (an entity) maps whole, from its start for a start and to its end for an end.
        let event_at = |pos: usize| {
            let e = starts.partition_point(|&s| s <= pos).saturating_sub(1);
            events.get(e).zip(starts.get(e).copied())
        };
        let as_written = |event: &TextEvent<'_>| event.decoded.len() == event.range.len();
        for email in email_links(&decoded) {
            let (Some((first, from)), Some((last, last_from))) = (event_at(email.start), event_at(email.end.saturating_sub(1))) else {
                continue;
            };
            let start = if as_written(first) { first.range.start + (email.start - from) } else { first.range.start };
            let end = if as_written(last) { last.range.start + (email.end - last_from) } else { last.range.end };
            let owner = tops.partition_point(|t| t.start <= start).checked_sub(1);
            if let Some(top) = owner.and_then(|o| tops.get_mut(o)) {
                span(top, SpanKind::Autolink, start..end.max(start));
            }
        }
    }
}

/// The emails in `run`, by cmark-gfm's `postprocess_text`: a local part of alphanumerics and `.+-_` (or a
/// `mailto:`/`xmpp:` form), `@`, a domain of alphanumerics and `.-_` with a dot followed by an alphanumeric,
/// ending in a letter or `.`, then `autolink_delim`.
fn email_links(run: &str) -> Vec<Range<usize>> {
    let data = run.as_bytes();
    let byte = |i: usize| data.get(i).copied().unwrap_or(0);
    // cmark-gfm `validate_protocol`: `protocol` ends just before `at - rewind`, after a non-alphanumeric.
    let protocol = |name: &[u8], at: usize, rewind: usize, max_rewind: usize| {
        let len = name.len();
        if len > max_rewind - rewind || data.get(at - rewind - len..at - rewind) != Some(name) {
            return false;
        }
        len == max_rewind - rewind || !byte(at - rewind - len - 1).is_ascii_alphanumeric()
    };
    let mut found = Vec::new();
    let (mut start, mut offset, mut remaining) = (0usize, 0usize, data.len());
    'next: while offset < remaining {
        let Some(at) = data.get(start + offset..start + remaining).and_then(|s| s.iter().position(|&b| b == b'@')) else {
            break;
        };
        let mut max_rewind = at;
        let mut is_xmpp = false;
        'found_at: loop {
            let at = start + offset + max_rewind;
            let mut rewind = 0;
            while rewind < max_rewind {
                let c = byte(at - rewind - 1);
                if c.is_ascii_alphanumeric() || b".+-_".contains(&c) {
                    rewind += 1;
                    continue;
                }
                if c == b':' && protocol(b"mailto:", at, rewind, max_rewind) {
                    rewind += 1;
                    continue;
                }
                if c == b':' && protocol(b"xmpp:", at, rewind, max_rewind) {
                    is_xmpp = true;
                    rewind += 1;
                    continue;
                }
                break;
            }
            if rewind == 0 {
                offset += max_rewind + 1;
                continue 'next;
            }
            let limit = remaining - offset - max_rewind;
            let (mut link_end, mut np) = (1usize, 0usize);
            while link_end < limit {
                let c = byte(at + link_end);
                if c == b'@' {
                    offset += max_rewind + 1;
                    max_rewind = link_end - 1;
                    continue 'found_at;
                } else if c == b'.' && link_end + 1 < limit && byte(at + link_end + 1).is_ascii_alphanumeric() {
                    np += 1;
                } else if !(c.is_ascii_alphanumeric() || (c == b'/' && is_xmpp) || c == b'-' || c == b'_') {
                    break;
                }
                link_end += 1;
            }
            let last = byte(at + link_end - 1);
            if link_end < 2 || np == 0 || (!last.is_ascii_alphabetic() && last != b'.') {
                offset += max_rewind + link_end;
                continue 'next;
            }
            let link_end = crate::pulldown::autolink_delim(data.get(at..).unwrap_or_default(), link_end);
            if link_end == 0 {
                offset += max_rewind + 1;
                continue 'next;
            }
            found.push(at - rewind..at + link_end);
            start += offset + max_rewind + link_end;
            remaining -= offset + max_rewind + link_end;
            offset = 0;
            continue 'next;
        }
    }
    found
}

/// The first non-blank byte at or after `from` and before `to`.
fn first_non_blank(text: &str, from: usize, to: usize) -> Option<usize> {
    sub(text, from..to).find(|c: char| !scan::is_space(c)).map(|n| from + n)
}

/// Turns parsed top blocks into a tiling. Blocks start only where pulldown starts a top-level block, so a window
/// boundary is always a real one: whatever lies between two blocks (blank lines, reference definitions, which
/// pulldown reports without events) joins the block before. Text before the first block is a `Definitions`
/// block from its first non-blank line when it holds anything, and the window's leading blanks otherwise.
fn tile(text: &Src<'_>, tops: Vec<Top>, refdefs: Vec<(UniCase<String>, Range<usize>)>, mut bare: Vec<Range<usize>>) -> Parsed {
    let mut pieces: Vec<Top> = Vec::new();
    let first_start = tops.first().map_or(text.len(), |t| text.line_start(t.start));
    let lead = match first_non_blank(text, 0, first_start) {
        Some(at) => {
            let start = text.line_start(at);
            pieces.push(Top { start, end: first_start, kind: BlockKind::Definitions, nodes: Vec::new(), spans: Vec::new(), tex: Vec::new() });
            start
        }
        None => first_start,
    };
    // A top-level block starts at its first line's start: pulldown reports some (a table, an indented
    // paragraph) after their indentation, which belongs to them (found writing table commands).
    pieces.extend(tops.into_iter().map(|mut t| {
        t.start = text.line_start(t.start);
        t
    }));

    // Reference definitions: spans and labels, in whichever block holds them.
    let mut labels: Vec<Vec<UniCase<String>>> = pieces.iter().map(|_| Vec::new()).collect();
    for (label, range) in refdefs {
        if range.start > range.end || range.end > text.len() || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
            continue;
        }
        let Some(index) = pieces.partition_point(|p| p.start <= range.start).checked_sub(1) else { continue };
        if let Some(piece) = pieces.get_mut(index) {
            refdef_spans(text, piece, &range);
        }
        if let Some(list) = labels.get_mut(index) {
            list.push(label);
        }
    }

    // Bare markers read as text (W2): a span each, in the block holding it.
    bare.sort_by_key(|r| (r.start, r.end));
    bare.dedup();
    for range in bare {
        if range.start >= range.end || range.end > text.len() {
            continue;
        }
        let Some(index) = pieces.partition_point(|p| p.start <= range.start).checked_sub(1) else { continue };
        if let Some(piece) = pieces.get_mut(index) {
            span(piece, SpanKind::BareMarker, range);
        }
    }

    let ends: Vec<usize> = pieces.iter().skip(1).map(|p| p.start).chain(std::iter::once(text.len())).collect();
    let blocks = pieces
        .into_iter()
        .zip(ends)
        .zip(labels)
        .map(|((piece, end), labels)| (piece.start, finish(text, piece, end, labels)))
        .collect();
    Parsed { lead: lead.min(text.len()), blocks, provisional: false }
}

fn refdef_spans(text: &str, top: &mut Top, range: &Range<usize>) {
    span(top, SpanKind::RefDef, range.clone());
    let s = sub(text, range.clone());
    let Some(colon) = s.find("]:") else { return };
    let label_end = range.start + colon + 2;
    marker(top, MarkerKind::RefDefLabel, range.start..label_end);
    let rest = sub(text, label_end..range.end);
    let skip = rest.len() - rest.trim_start().len();
    let dest_start = label_end + skip;
    let dest = sub(text, dest_start..range.end);
    let len = dest.find(char::is_whitespace).unwrap_or(dest.len());
    if len > 0 {
        span(top, SpanKind::Url, dest_start..dest_start + len);
    }
}

/// Completes a block: closedness, inline forms pulldown doesn't parse, ranges made relative.
fn finish(text: &Src<'_>, mut top: Top, end: usize, labels: Vec<UniCase<String>>) -> BlockData {
    let block_text = sub(text, top.start..end);
    let mut closed = true;
    if let BlockKind::Code { fenced: true } = top.kind {
        closed = top.nodes.first().is_some_and(|node| closing_fence(text, &node.range, false).is_some());
    }
    if let BlockKind::Html { .. } = top.kind {
        let node_text = top.nodes.first().map_or("", |node| sub(text, node.range.clone()));
        closed = scan::html_closed(node_text);
    }
    subset_tags(text, &mut top);
    if let Some(first) = top.nodes.first()
        && let BlockKind::List { .. } = top.kind
        && let NodeKind::List { ordered, tight } = first.kind
    {
        top.kind = BlockKind::List { ordered, tight };
    }
    let base = top.start;
    let rel = |r: Range<usize>| r.start.saturating_sub(base)..r.end.saturating_sub(base);
    let mut spans: Vec<Span> = top
        .spans
        .into_iter()
        .filter(|s| s.range.start >= base && s.range.end <= end && s.range.start <= s.range.end)
        .map(|s| Span { kind: s.kind, range: rel(s.range) })
        .collect();
    spans.sort_by(|a, b| a.range.start.cmp(&b.range.start).then(b.range.end.cmp(&a.range.end)));
    // Trailing blank lines are the parser's business (a container at the window's end keeps them, one followed
    // by another block doesn't): nodes end at their last text. Containers already end at their content.
    let nodes: Vec<Node> = top
        .nodes
        .into_iter()
        .filter(|n| n.range.start >= base && n.range.start <= end)
        .map(|n| Node { kind: n.kind, range: rel(without_trailing_blank_lines(text, n.range.start..n.range.end.min(end))), depth: n.depth })
        .collect();
    // Keyed as the spans and nodes they belong to are: a formula's range ends at its `$`, a math block's is
    // its node's.
    let mut tex: Vec<(Range<usize>, String)> = top
        .tex
        .into_iter()
        .filter(|(r, _)| r.start >= base && r.start <= r.end && r.start <= end)
        .map(|(r, t)| (rel(without_trailing_blank_lines(text, r.start..r.end.min(end))), t))
        .collect();
    tex.sort_by(|a, b| a.0.start.cmp(&b.0.start).then(b.0.end.cmp(&a.0.end)));
    let body = content(block_text);
    // An unclosed fence or HTML block holds every line to the window's end, blank ones included.
    let content_len = if closed { body.len() } else { block_text.len() };
    BlockData { kind: top.kind, closed, nodes, spans, labels, hash: hash_of(body), content_len, tex }
}

/// `range` without the line breaks and blank lines at its end (spaces on its last text line stay).
fn without_trailing_blank_lines(text: &str, range: Range<usize>) -> Range<usize> {
    let s = sub(text, range.clone());
    let trimmed = s.trim_end_matches(scan::is_space);
    let rest = s.get(trimmed.len()..).unwrap_or("");
    let spaces = rest.len() - rest.trim_start_matches(scan::is_space_no_nl).len();
    range.start..range.start + trimmed.len() + spaces
}

/// A block's text without the blank lines that join it from below: what identifies it across edits.
pub(crate) fn content(block_text: &str) -> &str {
    block_text.trim_end_matches(scan::is_space)
}

/// The inline HTML subset pile draws (D24), never inline HTML: in one paragraph, heading, table cell or tight
/// item's text, `<mark …>`…`</mark>` becomes a highlight (D8) and `<sub>`, `<sup>`, `<u>` their spans, the tags
/// their markers; `<br>` a break and `<img src=…>` an image, each its own marker. A close pairs with the nearest
/// open of its element before it in the same leaf, and drops the opens after that one, so pairs nest; a tag left
/// unpaired stays inline HTML. An HTML block of only `<img>` tags (Typora's image) holds images too.
fn subset_tags(text: &str, top: &mut Top) {
    let nodes = &top.nodes;
    // The innermost node holding `pos`, if text is written straight in it: nodes are in pre-order, so it's the
    // last one starting at or before `pos` that reaches past it.
    let leaf_of = |pos: usize| {
        let i = nodes.get(..nodes.partition_point(|n| n.range.start <= pos))?.iter().rposition(|n| pos < n.range.end)?;
        nodes
            .get(i)
            .filter(|n| matches!(n.kind, NodeKind::Paragraph | NodeKind::Heading { .. } | NodeKind::TableCell | NodeKind::Item { .. }))
            .map(|_| i)
    };
    // The unpaired opens of the leaf the last tag was in, in order, and per paired element where its opens are in
    // that list: each tag is pushed and removed once, so pairing is linear however the tags fall. Leaves come
    // in document order; a tag in another leaf starts afresh.
    let mut open: Vec<(usize, usize)> = Vec::new(); // (span index, element slot)
    let mut of: [Vec<usize>; 4] = Default::default(); // per slot, positions in `open`
    let mut current = None;
    let mut found: Vec<(usize, Option<usize>, scan::Element)> = Vec::new(); // (open or void tag, close, element)
    for (index, span) in top.spans.iter().enumerate() {
        if span.kind != SpanKind::HtmlInline {
            continue;
        }
        let Some((element, closes)) = scan::subset_tag(sub(text, span.range.clone())) else { continue };
        let Some(leaf) = leaf_of(span.range.start) else { continue };
        if current != Some(leaf) {
            open.clear();
            of.iter_mut().for_each(Vec::clear);
            current = Some(leaf);
        }
        let slot = match element {
            scan::Element::Break | scan::Element::Image => {
                found.push((index, None, element));
                continue;
            }
            scan::Element::Mark => 0,
            scan::Element::Sub => 1,
            scan::Element::Sup => 2,
            scan::Element::Underline => 3,
        };
        if !closes {
            if let Some(positions) = of.get_mut(slot) {
                positions.push(open.len());
            }
            open.push((index, slot));
        } else if let Some(at) = of.get_mut(slot).and_then(Vec::pop)
            && let Some(&(opened, _)) = open.get(at)
        {
            for &(_, inner) in open.get(at + 1..).unwrap_or_default() {
                of.get_mut(inner).and_then(Vec::pop);
            }
            open.truncate(at);
            found.push((opened, Some(index), element));
        }
    }
    let html_blocks: Vec<Range<usize>> = top.nodes.iter().filter(|n| n.kind == NodeKind::Html).map(|n| n.range.clone()).collect();
    for block in html_blocks {
        for tag in scan::image_tags(sub(text, block.clone())) {
            let range = block.start + tag.start..block.start + tag.end;
            span(top, SpanKind::Image, range.clone());
            marker(top, MarkerKind::Tag, range);
        }
    }
    if found.is_empty() {
        return;
    }
    let mut drop = vec![false; top.spans.len()];
    for (o, c, element) in found {
        let Some(open_tag) = top.spans.get(o).map(|s| s.range.clone()) else { continue };
        let close_tag = c.and_then(|c| top.spans.get(c)).map(|s| s.range.clone());
        for i in std::iter::once(o).chain(c) {
            if let Some(d) = drop.get_mut(i) {
                *d = true;
            }
        }
        let (kind, mark) = match element {
            scan::Element::Mark => (SpanKind::Highlight(scan::mark_colour(sub(text, open_tag.clone()))), MarkerKind::Highlight),
            scan::Element::Sub => (SpanKind::Sub, MarkerKind::Tag),
            scan::Element::Sup => (SpanKind::Sup, MarkerKind::Tag),
            scan::Element::Underline => (SpanKind::Underline, MarkerKind::Tag),
            scan::Element::Break => (SpanKind::BreakTag, MarkerKind::Tag),
            scan::Element::Image => (SpanKind::Image, MarkerKind::Tag),
        };
        let end = close_tag.as_ref().map_or(open_tag.end, |r| r.end);
        top.spans.push(Span { kind, range: open_tag.start..end });
        marker(top, mark, open_tag);
        if let Some(close_tag) = close_tag {
            marker(top, mark, close_tag);
        }
    }
    let mut index = 0;
    top.spans.retain(|_| {
        let keep = !drop.get(index).copied().unwrap_or(false);
        index += 1;
        keep
    });
}

/// The window as plain paragraphs, split at blank lines: what a window shows when its parse failed (D23).
pub(crate) fn plain(text: &str) -> Parsed {
    let text = &Src::new(text);
    let mut blocks = Vec::new();
    let mut pos = 0;
    let mut lead = None;
    let mut in_para = false;
    while pos < text.len() {
        let end = text.line_end(pos);
        let blank = scan::is_blank(sub(text, pos..end));
        if !blank && !in_para {
            if lead.is_none() {
                lead = Some(pos);
            }
            blocks.push((
                pos,
                BlockData {
                    kind: BlockKind::Paragraph,
                    closed: true,
                    nodes: Vec::new(),
                    spans: Vec::new(),
                    labels: Vec::new(),
                    hash: 0,
                    content_len: 0,
                    tex: Vec::new(),
                },
            ));
        }
        in_para = !blank;
        let next = text.next_line(pos);
        if next <= pos {
            break;
        }
        pos = next;
    }
    let ends: Vec<usize> = blocks.iter().skip(1).map(|(s, _)| *s).chain(std::iter::once(text.len())).collect();
    for ((start, data), end) in blocks.iter_mut().zip(ends) {
        let body = content(sub(text, *start..end));
        data.hash = hash_of(body);
        data.content_len = body.len();
        data.nodes.push(Node { kind: NodeKind::Paragraph, range: 0..body.len(), depth: 0 });
    }
    Parsed { lead: lead.unwrap_or(text.len()), blocks, provisional: false }
}
