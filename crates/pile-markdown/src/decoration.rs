//! Decorations (D9): what the editor draws over the source, in two types so the caret can't change structure.
//!
//! [`BlockDecorations`] come from the parse alone: a style for every line (heading level, quote and list depth,
//! code) and block widgets (table grid, code card, rule, frontmatter). Heights read only these, so moving the caret
//! never changes a line's height (I4). [`InlineDecorations`] come from the parse and the [`Reveal`]: styles over
//! spans, hidden markers, and inline widgets (a task's checkbox). None of them crosses a line break: a style over
//! several lines is one mark per line, and nothing that hides text can hide a line break.
//!
//! Both are [`RangeSet`]s relative to their block's start, rebuilt when the block is reparsed.

use std::ops::Range;

use crate::colour::Colour;
use crate::change::Track;
use crate::rangeset::{Builder, Entry, RangeSet, RangeValue, side};
use crate::reveal::Reveal;
use crate::syntax::{BlockKind, MarkerKind, NodeKind, SpanKind, TopBlock};
use crate::text::Text;

/// A style over text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InlineStyle {
    Strong,
    Emphasis,
    Strike,
    Highlight(Colour),
    Code,
    Link,
    Image,
    /// A link's destination, while it shows.
    Url,
    /// Syntax that shows: a revealed marker, or a definition's label.
    Marker,
    /// A link reference definition, shown as source.
    Definition,
    /// Inline HTML pile doesn't render, shown as source (D24).
    Html,
}

/// A widget drawn inline in place of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InlineWidget {
    /// A task list item's `[ ]` or `[x]`.
    Checkbox { checked: bool },
}

/// An inline decoration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineDeco {
    /// A style over a range.
    Mark(InlineStyle),
    /// Text replaced by nothing (a hidden marker) or by a widget.
    Replace(Option<InlineWidget>),
}

impl RangeValue for InlineDeco {
    fn start_side(&self) -> i32 {
        match self {
            InlineDeco::Mark(_) => side::NON_INCLUSIVE_START,
            InlineDeco::Replace(_) => side::NON_INCLUSIVE_START - 1,
        }
    }

    fn end_side(&self) -> i32 {
        match self {
            InlineDeco::Mark(_) => side::NON_INCLUSIVE_END,
            InlineDeco::Replace(_) => side::NON_INCLUSIVE_END + 1,
        }
    }

    fn is_point(&self) -> bool {
        matches!(self, InlineDeco::Replace(_))
    }
}

/// Styles, hides and widgets for one block's lines, relative to the block's start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineDecorations(RangeSet<InlineDeco>);

impl InlineDecorations {
    /// Builds from entries in any order. Panics if one holds a line break: a mark over several lines must be
    /// split per line (as [`InlineDecorations::for_block`] does), and nothing may hide a line break (D9).
    pub fn new(block_text: &str, entries: Vec<Entry<InlineDeco>>) -> Self {
        for entry in &entries {
            let text = block_text.get(entry.from..entry.to).unwrap_or_else(|| panic!("decoration {}..{} outside its block", entry.from, entry.to));
            assert!(!text.contains(['\n', '\r']), "inline decoration {:?} at {}..{} crosses a line break", entry.value, entry.from, entry.to);
            assert!(!matches!(entry.value, InlineDeco::Mark(_)) || entry.from < entry.to, "an empty mark at {}", entry.from);
        }
        InlineDecorations(RangeSet::of(entries))
    }

    pub fn set(&self) -> &RangeSet<InlineDeco> {
        &self.0
    }

    /// The inline decorations of `block` (starting at `start` in `doc`) under `reveal`.
    pub fn for_block(doc: &Text, start: usize, block: &TopBlock, reveal: &Reveal) -> Self {
        let text = doc.slice_to_string(start..start + block.len());
        let abs = |r: &Range<usize>| start + r.start..start + r.end;
        let spans = block.spans();
        let mut entries = Vec::new();
        let mark = |entries: &mut Vec<Entry<InlineDeco>>, range: Range<usize>, style: InlineStyle| {
            for piece in split_lines(&text, range) {
                entries.push(Entry { from: piece.start, to: piece.end, value: InlineDeco::Mark(style) });
            }
        };
        // A marker can hold a line break (a reference label over two lines): what's around it hides, the break
        // stays.
        let hide = |entries: &mut Vec<Entry<InlineDeco>>, range: Range<usize>| {
            for piece in split_lines(&text, range) {
                entries.push(Entry { from: piece.start, to: piece.end, value: InlineDeco::Replace(None) });
            }
        };
        // Which spans a destination belongs to: a link's or image's is hidden with its markers, a definition's
        // shows.
        let in_link = |range: &Range<usize>| {
            spans.iter().any(|s| matches!(s.kind, SpanKind::Link | SpanKind::Image) && s.range.start <= range.start && range.end <= s.range.end)
        };
        for span in spans {
            let range = span.range.clone();
            match span.kind {
                SpanKind::Marker(kind) => match kind {
                    // Block markers never show (D10); fences are the code card's, shown with it.
                    MarkerKind::Heading
                    | MarkerKind::Quote
                    | MarkerKind::ListBullet
                    | MarkerKind::TableDelimiter
                    | MarkerKind::Rule
                    | MarkerKind::Frontmatter => hide(&mut entries, range),
                    MarkerKind::Fence => {
                        if reveal.shows_fences(block.id()) {
                            mark(&mut entries, range, InlineStyle::Marker);
                        } else {
                            hide(&mut entries, range);
                        }
                    }
                    MarkerKind::RefDefLabel => mark(&mut entries, range, InlineStyle::Marker),
                    _ => {
                        if reveal.shows(&abs(&range)) {
                            mark(&mut entries, range, InlineStyle::Marker);
                        } else {
                            hide(&mut entries, range);
                        }
                    }
                },
                SpanKind::Url if in_link(&range) => {
                    if reveal.shows(&abs(&range)) {
                        mark(&mut entries, range, InlineStyle::Url);
                    } else {
                        hide(&mut entries, range);
                    }
                }
                SpanKind::Url => mark(&mut entries, range, InlineStyle::Url),
                SpanKind::TaskMarker { checked } => {
                    if range.start < range.end {
                        entries.push(Entry { from: range.start, to: range.end, value: InlineDeco::Replace(Some(InlineWidget::Checkbox { checked })) });
                    }
                }
                SpanKind::Strong => mark(&mut entries, range, InlineStyle::Strong),
                SpanKind::Emphasis => mark(&mut entries, range, InlineStyle::Emphasis),
                SpanKind::Strike => mark(&mut entries, range, InlineStyle::Strike),
                SpanKind::Highlight(colour) => mark(&mut entries, range, InlineStyle::Highlight(colour)),
                SpanKind::Code => mark(&mut entries, range, InlineStyle::Code),
                SpanKind::Link | SpanKind::Autolink => mark(&mut entries, range, InlineStyle::Link),
                SpanKind::Image => mark(&mut entries, range, InlineStyle::Image),
                SpanKind::RefDef => mark(&mut entries, range, InlineStyle::Definition),
                SpanKind::HtmlInline => mark(&mut entries, range, InlineStyle::Html),
                // The backslash is a marker; the escaped character is plain text.
                SpanKind::Escape | SpanKind::HardBreak => {}
            }
        }
        // The rest of each line's container prefix (the indentation inside list items and quotes) hides too.
        let mut at = 0;
        for line in text.split_inclusive('\n').flat_map(split_cr) {
            let prefix = line_prefix(block, &text, at);
            let mut gap_start = at;
            for span in spans.iter().filter(|s| s.range.start >= at && s.range.end <= at + prefix && s.range.start < s.range.end) {
                if span.range.start > gap_start {
                    hide(&mut entries, gap_start..span.range.start);
                }
                gap_start = gap_start.max(span.range.end);
            }
            if at + prefix > gap_start {
                hide(&mut entries, gap_start..at + prefix);
            }
            at += line.len();
        }
        InlineDecorations::new(&text, entries)
    }
}

/// `range` cut at line breaks, without them; empty pieces dropped.
fn split_lines(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut from = range.start;
    let slice = text.get(range.clone()).unwrap_or("");
    let mut offset = range.start;
    let mut chars = slice.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '\n' || c == '\r' {
            let at = offset + i;
            if at > from {
                pieces.push(from..at);
            }
            let len = if c == '\r' && chars.peek().is_some_and(|&(_, n)| n == '\n') {
                chars.next();
                2
            } else {
                1
            };
            from = at + len;
        }
    }
    offset = range.end;
    if offset > from {
        pieces.push(from..offset);
    }
    pieces
}

/// What kind of line a line is, for its style and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    Paragraph,
    Heading(u8),
    /// A list item's line; `first` on the line holding its bullet.
    Item { ordered: bool, task: Option<bool>, first: bool },
    Code { fenced: bool },
    Html,
    Table,
    Rule,
    Frontmatter,
    Definitions,
    Blank,
}

/// A line's style: its kind and how deep in quotes and lists it sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LineStyle {
    pub kind: LineKind,
    pub quote_depth: u8,
    pub list_depth: u8,
}

/// A widget that stands for a whole block.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BlockWidget {
    /// A table, as a grid. Equal when the shape is, so the grid (and the caret and input method inside a cell)
    /// survives typing in a cell (D9).
    Table { rows: usize, columns: usize },
    /// A code block as a card, with its language when fenced.
    CodeCard { fenced: bool, language: Option<String> },
    Rule,
    Frontmatter,
}

/// A block decoration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockDeco {
    /// The style of the line starting here.
    Line(LineStyle),
    /// A widget over the block's text.
    Widget(BlockWidget),
}

impl RangeValue for BlockDeco {
    fn start_side(&self) -> i32 {
        match self {
            BlockDeco::Line(_) => side::LINE,
            BlockDeco::Widget(_) => side::BLOCK_BEFORE,
        }
    }

    fn end_side(&self) -> i32 {
        match self {
            BlockDeco::Line(_) => side::LINE,
            BlockDeco::Widget(_) => side::BLOCK_AFTER,
        }
    }

    fn is_point(&self) -> bool {
        true
    }

    fn map_mode(&self) -> Option<Track> {
        Some(Track::Before)
    }
}

/// Line styles and block widgets for one block, from the parse only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockDecorations(RangeSet<BlockDeco>);

impl BlockDecorations {
    pub fn set(&self) -> &RangeSet<BlockDeco> {
        &self.0
    }

    /// The line styles (one per line start) and widget of `block`, starting at `start` in `doc`.
    pub fn for_block(doc: &Text, start: usize, block: &TopBlock) -> Self {
        let text = doc.slice_to_string(start..start + block.len());
        let mut builder = Builder::new();
        if let Some(widget) = widget(&text, block) {
            let end = block.data().nodes.first().map_or(0, |n| n.range.end);
            builder.add(0, end, BlockDeco::Widget(widget));
        }
        let mut line_start = 0;
        for line in text.split_inclusive(['\n']).flat_map(split_cr) {
            builder.add(line_start, line_start, BlockDeco::Line(line_style(block, line_start, line)));
            line_start += line.len();
        }
        if text.is_empty() {
            builder.add(0, 0, BlockDeco::Line(line_style(block, 0, "")));
        }
        BlockDecorations(builder.finish())
    }
}

/// A `\n`-terminated piece split further at lone `\r`s (lines end at LF, CR or CRLF).
fn split_cr(piece: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = piece;
    while let Some(i) = rest.find('\r') {
        if rest.as_bytes().get(i + 1) == Some(&b'\n') {
            break;
        }
        out.push(&rest[..=i]);
        rest = &rest[i + 1..];
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn widget(text: &str, block: &TopBlock) -> Option<BlockWidget> {
    match block.kind() {
        BlockKind::Table => {
            let nodes = block.nodes();
            let rows = nodes.iter().filter(|n| matches!(n.kind, NodeKind::TableHead | NodeKind::TableRow)).count();
            let head = nodes.iter().position(|n| n.kind == NodeKind::TableHead);
            let columns = head.map_or(0, |h| nodes.iter().skip(h + 1).take_while(|n| n.kind == NodeKind::TableCell).count());
            Some(BlockWidget::Table { rows, columns })
        }
        BlockKind::Code { fenced } => {
            let language = fenced.then(|| {
                let first = text.lines().next().unwrap_or("");
                let info = first.trim_start().trim_start_matches(['`', '~']).trim();
                info.split_whitespace().next().map(str::to_string)
            });
            Some(BlockWidget::CodeCard { fenced, language: language.flatten() })
        }
        BlockKind::Rule => Some(BlockWidget::Rule),
        BlockKind::Frontmatter => Some(BlockWidget::Frontmatter),
        _ => None,
    }
}

/// The style of the line starting at `at` (relative to the block) with text `line`.
pub(crate) fn line_style(block: &TopBlock, at: usize, line: &str) -> LineStyle {
    let content_end = at + line.trim_end_matches(['\n', '\r']).len();
    let blank = line.trim().is_empty();
    // Nodes holding some of the line, outermost first (pre-order).
    let holding: Vec<_> = block
        .nodes()
        .iter()
        .filter(|n| n.range.start <= content_end.max(at) && n.range.end > at || (n.range.start == at && n.range.end == at))
        .collect();
    let quote_depth = holding.iter().filter(|n| n.kind == NodeKind::Quote).count() as u8;
    let list_depth = holding.iter().filter(|n| matches!(n.kind, NodeKind::List { .. })).count() as u8;
    let innermost_list = holding.iter().rev().find_map(|n| match n.kind {
        NodeKind::List { ordered, .. } => Some(ordered),
        _ => None,
    });
    let item = holding.iter().rev().find(|n| matches!(n.kind, NodeKind::Item { .. }));
    let leaf = holding.iter().rev().find_map(|n| match n.kind {
        NodeKind::Heading { level, .. } => Some(LineKind::Heading(level)),
        NodeKind::Code { fenced } => Some(LineKind::Code { fenced }),
        NodeKind::Html => Some(LineKind::Html),
        NodeKind::Table | NodeKind::TableHead | NodeKind::TableRow | NodeKind::TableCell => Some(LineKind::Table),
        NodeKind::Rule => Some(LineKind::Rule),
        NodeKind::Frontmatter => Some(LineKind::Frontmatter),
        _ => None,
    });
    let kind = match (leaf, item) {
        (Some(kind), _) => kind,
        (None, Some(item)) => LineKind::Item {
            ordered: innermost_list.unwrap_or(false),
            task: match item.kind {
                NodeKind::Item { task } => task,
                _ => None,
            },
            first: item.range.start >= at && item.range.start <= content_end,
        },
        (None, None) if blank => LineKind::Blank,
        (None, None) => match block.kind() {
            BlockKind::Definitions => LineKind::Definitions,
            BlockKind::Blank => LineKind::Blank,
            _ => LineKind::Paragraph,
        },
    };
    LineStyle { kind, quote_depth, list_depth }
}

#[cfg(test)]
mod tests;

/// How many bytes at the start of the line at `at` (relative to the block, whose text is `block_text`) are
/// container syntax: quote markers, a list bullet and its task box, a heading's `#`s, and the indentation that
/// puts a line inside a list item or quote. None of it shows (D10) and the caret never stops inside it: the
/// line's text starts after it. Inside a code block that started on an earlier line, indentation counts only up
/// to the column the code block starts at, so code keeps its own indentation.
pub fn line_prefix(block: &TopBlock, block_text: &str, at: usize) -> usize {
    let rest = block_text.get(at..).unwrap_or("");
    let line = &rest[..rest.find(['\n', '\r']).unwrap_or(rest.len())];
    let style = line_style(block, at, line);
    let contained = style.quote_depth > 0 || style.list_depth > 0;
    // Code content: the container's indentation ends at the code block's own column.
    let code_column = block
        .nodes()
        .iter()
        .find(|n| matches!(n.kind, NodeKind::Code { .. }) && n.range.start < at && at < n.range.end)
        .map(|n| {
            let before = block_text.get(..n.range.start).unwrap_or("");
            n.range.start - before.rfind(['\n', '\r']).map_or(0, |i| i + 1)
        });
    let marker_at = |i: usize| {
        block.spans().iter().find(|s| {
            s.range.start == at + i
                && s.range.end > s.range.start
                && matches!(
                    s.kind,
                    SpanKind::Marker(MarkerKind::Quote | MarkerKind::ListBullet | MarkerKind::Heading) | SpanKind::TaskMarker { .. }
                )
        })
    };
    let bytes = line.as_bytes();
    let (mut i, mut column) = (0, 0);
    loop {
        if let Some(span) = marker_at(i) {
            i = span.range.end - at;
            if matches!(span.kind, SpanKind::TaskMarker { .. }) && bytes.get(i) == Some(&b' ') {
                i += 1;
            }
            column = i;
            continue;
        }
        match bytes.get(i) {
            Some(b' ' | b'\t') if contained && code_column.is_none_or(|c| column < c) => {
                i += 1;
                column += 1;
            }
            _ => break,
        }
    }
    i.min(line.len())
}
