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
use crate::rangeset::{Entry, RangeSet, RangeValue, side};
use crate::reveal::Reveal;
use crate::syntax::{BlockKind, MarkerKind, Node, NodeKind, Span, SpanKind, TopBlock};
use crate::text::Text;

/// A style over text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InlineStyle {
    Strong,
    Emphasis,
    Strike,
    Highlight(Colour),
    /// `<sub>…</sub>`'s text (D24).
    Sub,
    /// `<sup>…</sup>`'s text.
    Sup,
    /// `<u>…</u>`'s text.
    Underline,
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
    /// A formula's source while it shows as text: `$…$` or `$$…$$` (its `$`s are markers).
    Math,
}

/// A widget drawn inline in place of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InlineWidget {
    /// A task list item's `[ ]` or `[x]`.
    Checkbox { checked: bool },
    /// A `<br>` with text after it on its line: an empty entry just after the tag, where the line breaks as shown
    /// (D24), whether or not the tag shows, so the caret never changes a height (I4). A `<br>` ending its line
    /// has none: the line's own break serves.
    LineBreak,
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
        Self::checked(block_text, 0, entries)
    }

    /// [`InlineDecorations::new`] for entries over `text`, the block's text from `base` on.
    fn checked(text: &str, base: usize, entries: Vec<Entry<InlineDeco>>) -> Self {
        for entry in &entries {
            let piece = text
                .get(entry.from.wrapping_sub(base)..entry.to.wrapping_sub(base))
                .unwrap_or_else(|| panic!("decoration {}..{} outside its block", entry.from, entry.to));
            assert!(!piece.contains(['\n', '\r']), "inline decoration {:?} at {}..{} crosses a line break", entry.value, entry.from, entry.to);
            assert!(!matches!(entry.value, InlineDeco::Mark(_)) || entry.from < entry.to, "an empty mark at {}", entry.from);
        }
        InlineDecorations(RangeSet::of(entries))
    }

    pub fn set(&self) -> &RangeSet<InlineDeco> {
        &self.0
    }

    /// The inline decorations of `block` (starting at `start` in `doc`) under `reveal`, as the page shows them.
    pub fn for_block(doc: &Text, start: usize, block: &TopBlock, reveal: &Reveal) -> Self {
        let text = doc.slice_to_string(start..start + block.len());
        let lines = line_infos(doc, start, block, &text, 0);
        Self::for_lines(doc, start, block, reveal, &lines, 0, ViewMode::Page)
    }

    /// The inline decorations of the consecutive whole lines `lines` of `block` (from [`line_infos`]): what
    /// [`InlineDecorations::for_block`] has there, made from those lines' text and the spans touching them only,
    /// so an editor can decorate the lines it shows of a long block (a list of thousands of items is one block)
    /// without the rest. Positions stay block-relative.
    ///
    /// `context` is a block offset no span reaching into the lines starts before: inline spans stay inside their
    /// paragraph-like leaf and none crosses a blank line, so the caller passes the start of the leaf holding the
    /// first line (0 always works). Only spans starting from there are looked at, found by binary search.
    ///
    /// In [`ViewMode::Source`] nothing hides and the reveal isn't read: every marker is marked as one, a link's
    /// destination as a URL, a task's box as a marker (no checkbox), and the container prefix shows as text.
    pub fn for_lines(doc: &Text, start: usize, block: &TopBlock, reveal: &Reveal, given: &[LineInfo], context: usize, mode: ViewMode) -> Self {
        let source = mode == ViewMode::Source;
        let (Some(first), Some(last)) = (given.first(), given.last()) else { return InlineDecorations::default() };
        let lines = first.start..(last.end + last.term).min(block.len());
        let base = lines.start;
        let text = doc.slice_to_string(start + lines.start..start + lines.end);
        let abs = |r: &Range<usize>| start + r.start..start + r.end;
        // The spans touching the lines, in order (sorted by start, as the block keeps them).
        let all = block.spans();
        let window = &all[all.partition_point(|s| s.range.start < context.min(lines.start))..all.partition_point(|s| s.range.start <= lines.end)];
        let spans: Vec<&Span> = window.iter().filter(|s| s.range.end >= lines.start).collect();
        let local = |r: Range<usize>| r.start.clamp(lines.start, lines.end) - base..r.end.clamp(lines.start, lines.end) - base;
        let mut entries = Vec::new();
        let mark = |entries: &mut Vec<Entry<InlineDeco>>, range: Range<usize>, style: InlineStyle| {
            for piece in split_lines(&text, local(range)) {
                entries.push(Entry { from: piece.start + base, to: piece.end + base, value: InlineDeco::Mark(style) });
            }
        };
        // A marker can hold a line break (a reference label over two lines): what's around it hides, the break
        // stays. In source, what would hide shows as a marker.
        let hide = |entries: &mut Vec<Entry<InlineDeco>>, range: Range<usize>| {
            let value = if source { InlineDeco::Mark(InlineStyle::Marker) } else { InlineDeco::Replace(None) };
            for piece in split_lines(&text, local(range)) {
                entries.push(Entry { from: piece.start + base, to: piece.end + base, value: value.clone() });
            }
        };
        // Which spans a destination belongs to: a link's or image's is hidden with its markers, a definition's
        // shows.
        let in_link = |range: &Range<usize>| {
            spans.iter().any(|s| matches!(s.kind, SpanKind::Link | SpanKind::Image) && s.range.start <= range.start && range.end <= s.range.end)
        };
        for span in &spans {
            let range = span.range.clone();
            match span.kind {
                SpanKind::Marker(kind) => match kind {
                    // A block marker shows as its source only where a selection end shows its line's marker region
                    // (W10), marked whole with the prefix below; fences are the code card's, shown with it. A shown
                    // frontmatter's delimiter lines are drawn faint, as pile drew them (D26).
                    MarkerKind::Heading | MarkerKind::Quote | MarkerKind::ListBullet => {
                        if source || !reveal.shows(&abs(&range)) {
                            hide(&mut entries, range);
                        }
                    }
                    MarkerKind::TableDelimiter | MarkerKind::Rule => hide(&mut entries, range),
                    MarkerKind::Frontmatter => mark(&mut entries, range, InlineStyle::Marker),
                    MarkerKind::Fence => {
                        if source || reveal.shows_fences(block.id()) {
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
                    if source || reveal.shows(&abs(&range)) {
                        mark(&mut entries, range, InlineStyle::Url);
                    } else {
                        hide(&mut entries, range);
                    }
                }
                SpanKind::Url => mark(&mut entries, range, InlineStyle::Url),
                SpanKind::TaskMarker { checked } => {
                    if source {
                        mark(&mut entries, range, InlineStyle::Marker);
                    } else if !reveal.shows(&abs(&range)) && range.start < range.end && lines.start <= range.start && range.end <= lines.end {
                        entries.push(Entry { from: range.start, to: range.end, value: InlineDeco::Replace(Some(InlineWidget::Checkbox { checked })) });
                    }
                }
                SpanKind::Strong => mark(&mut entries, range, InlineStyle::Strong),
                SpanKind::Emphasis => mark(&mut entries, range, InlineStyle::Emphasis),
                SpanKind::Strike => mark(&mut entries, range, InlineStyle::Strike),
                SpanKind::Highlight(colour) => mark(&mut entries, range, InlineStyle::Highlight(colour)),
                SpanKind::Sub => mark(&mut entries, range, InlineStyle::Sub),
                SpanKind::Sup => mark(&mut entries, range, InlineStyle::Sup),
                SpanKind::Underline => mark(&mut entries, range, InlineStyle::Underline),
                // The tag is its own marker; the break follows it.
                SpanKind::BreakTag => {
                    let line = given.partition_point(|l| l.start <= range.end).checked_sub(1).and_then(|i| given.get(i));
                    if !source
                        && let Some(line) = line.filter(|l| range.end <= l.end)
                        && !ends_line(all, range.end, line.end)
                    {
                        entries.push(Entry { from: range.end, to: range.end, value: InlineDeco::Replace(Some(InlineWidget::LineBreak)) });
                    }
                }
                SpanKind::Code => mark(&mut entries, range, InlineStyle::Code),
                SpanKind::Link | SpanKind::Autolink => mark(&mut entries, range, InlineStyle::Link),
                SpanKind::Image => mark(&mut entries, range, InlineStyle::Image),
                SpanKind::RefDef => mark(&mut entries, range, InlineStyle::Definition),
                SpanKind::HtmlInline => mark(&mut entries, range, InlineStyle::Html),
                SpanKind::InlineMath | SpanKind::DisplayMath => mark(&mut entries, range, InlineStyle::Math),
                // Typed markup that is text (W2): seen as the writer typed it, in the marker colour.
                SpanKind::BareMarker => mark(&mut entries, range, InlineStyle::Marker),
                // The backslash is a marker; the escaped character is plain text.
                SpanKind::Escape | SpanKind::HardBreak => {}
            }
        }
        // The rest of each line's container prefix (the indentation inside list items and quotes) hides too, up to
        // a marker region shown as its source (W10), which is marked as a marker, its spacing included. The spans
        // in a prefix start on its line, so one pass over the sorted spans serves every line. Source shows it.
        let mut next = 0;
        for line in given.iter().filter(|_| !source) {
            let (at, prefix) = (line.start, hidden_prefix(block, line, start, reveal));
            while spans.get(next).is_some_and(|s| s.range.start < at) {
                next += 1;
            }
            let mut gap_start = at;
            for span in spans[next..].iter().take_while(|s| s.range.start <= at + prefix) {
                if span.range.end > at + prefix || span.range.start >= span.range.end {
                    continue;
                }
                if span.range.start > gap_start {
                    hide(&mut entries, gap_start..span.range.start);
                }
                gap_start = gap_start.max(span.range.end);
            }
            if at + prefix > gap_start {
                hide(&mut entries, gap_start..at + prefix);
            }
            if prefix < line.prefix {
                mark(&mut entries, at + prefix..at + line.prefix, InlineStyle::Marker);
            }
        }
        InlineDecorations::checked(&text, base, entries)
    }
}

/// Whether a `<br>` ending at `at` ends its line as shown: nothing but markers follows it to `line_end` (block
/// offsets, `spans` the block's, sorted). It breaks the line by the line's own break, under [`LineBreaks::Joined`]
/// too, as a hard break does; any other `<br>` breaks it where it stands ([`InlineWidget::LineBreak`]).
fn ends_line(spans: &[Span], mut at: usize, line_end: usize) -> bool {
    while at < line_end {
        let from = spans.partition_point(|s| s.range.start < at);
        let next = spans[from..].iter().take_while(|s| s.range.start == at).filter(|s| matches!(s.kind, SpanKind::Marker(_))).map(|s| s.range.end).max();
        match next {
            Some(end) if end > at => at = end,
            _ => return false,
        }
    }
    true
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

/// A formula, from the parse alone: what an editor renders and sizes the formula's line by (a formula taller
/// than a line raises it, never the caret, I4). Its entry's range is the source it stands for: `$…$` or
/// `$$…$$` with the dollars, or a ```` ```math ```` block's lines with the fences.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MathSpan {
    /// The TeX as the parser decoded it (`TopBlock::tex`): given to the renderer unchanged.
    pub tex: String,
    /// `$$…$$` or a math block, set in display style; `$…$` is inline (text style).
    pub display: bool,
}

/// A block decoration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BlockDeco {
    /// The style of the line starting here.
    Line(LineStyle),
    /// A widget over the block's text.
    Widget(BlockWidget),
    /// A formula over its source.
    Math(MathSpan),
}

impl RangeValue for BlockDeco {
    fn start_side(&self) -> i32 {
        match self {
            BlockDeco::Line(_) => side::LINE,
            BlockDeco::Widget(_) => side::BLOCK_BEFORE,
            BlockDeco::Math(_) => side::NON_INCLUSIVE_START,
        }
    }

    fn end_side(&self) -> i32 {
        match self {
            BlockDeco::Line(_) => side::LINE,
            BlockDeco::Widget(_) => side::BLOCK_AFTER,
            BlockDeco::Math(_) => side::NON_INCLUSIVE_END,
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

    /// The block's formulas, in order: each one's source range (block-relative) and what to render.
    pub fn math(&self) -> impl Iterator<Item = (Range<usize>, &MathSpan)> {
        self.0.entries().iter().filter_map(|e| match &e.value {
            BlockDeco::Math(math) => Some((e.from..e.to, math)),
            _ => None,
        })
    }

    /// The line styles (one per line start), widget and formulas of `block`, starting at `start` in `doc`.
    pub fn for_block(doc: &Text, start: usize, block: &TopBlock) -> Self {
        let text = doc.slice_to_string(start..start + block.len());
        let mut entries = Vec::new();
        if let Some(widget) = widget(&text, block) {
            let end = block.data().nodes.first().map_or(0, |n| n.range.end);
            entries.push(Entry { from: 0, to: end, value: BlockDeco::Widget(widget) });
        }
        let doc_line_start = |pos: usize| doc.line_at(start + pos).from - start;
        for line in infos(block, &text, 0, doc_line_start) {
            entries.push(Entry { from: line.start, to: line.start, value: BlockDeco::Line(line.style) });
        }
        for (range, math) in math_spans(block) {
            entries.push(Entry { from: range.start, to: range.end, value: BlockDeco::Math(math) });
        }
        BlockDecorations(RangeSet::of(entries))
    }
}

/// The formulas of `block`: its math spans, and its ```` ```math ```` code blocks (row 94), each with its TeX.
fn math_spans(block: &TopBlock) -> Vec<(Range<usize>, MathSpan)> {
    let spans = block.spans().iter().filter_map(|s| {
        let display = match s.kind {
            SpanKind::InlineMath => false,
            SpanKind::DisplayMath => true,
            _ => return None,
        };
        Some((s.range.clone(), display))
    });
    let fences = block.nodes().iter().filter(|n| n.kind == NodeKind::Code { fenced: true }).map(|n| (n.range.clone(), true));
    spans
        .chain(fences)
        .filter_map(|(range, display)| {
            let tex = block.tex(&range)?.to_string();
            Some((range, MathSpan { tex, display }))
        })
        .collect()
}

/// A `\n`-terminated piece split further at lone `\r`s (lines end at LF, CR or CRLF): the tests' independent count
/// of a block's lines, which `infos` finds in one scan.
#[cfg(test)]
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

/// Whether node `n` holds some of the line from `at` to `content_end`: it overlaps the line, or it's an empty node
/// at the line's start.
fn holds(n: &Node, at: usize, content_end: usize) -> bool {
    n.range.start <= content_end.max(at) && n.range.end > at || (n.range.start == at && n.range.end == at)
}

/// The style of the line starting at `at` (relative to the block) with text `line`.
pub(crate) fn line_style(block: &TopBlock, at: usize, line: &str) -> LineStyle {
    let content_end = at + line.trim_end_matches(['\n', '\r']).len();
    let holding: Vec<&Node> = block.nodes().iter().filter(|n| holds(n, at, content_end)).collect();
    style_from(block, at, content_end, line.trim().is_empty(), &holding)
}

/// A line's style from the nodes holding some of it, outermost first (pre-order).
fn style_from(block: &TopBlock, at: usize, content_end: usize, blank: bool, holding: &[&Node]) -> LineStyle {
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

/// A span that is container syntax at a line's start: what [`line_prefix`] steps over.
fn is_prefix_marker(s: &Span) -> bool {
    s.range.end > s.range.start
        && matches!(s.kind, SpanKind::Marker(MarkerKind::Quote | MarkerKind::ListBullet | MarkerKind::Heading) | SpanKind::TaskMarker { .. })
}

/// How many bytes at the start of the line at `at` (relative to the block, whose text is `block_text`) are
/// container syntax: quote markers, a list bullet and its task box, a heading's `#`s, the indentation that puts a
/// line inside a list item or quote, and a paragraph's or heading's own indentation. None of it shows (D10), but the
/// line's own marker shows as its source while the caret is in it ([`line_marker`], W10): the line's text starts
/// after the prefix. Inside a code block that started on an earlier line, indentation counts only up
/// to the column the code block starts at, so code keeps its own indentation.
pub fn line_prefix(block: &TopBlock, block_text: &str, at: usize) -> usize {
    let rest = block_text.get(at..).unwrap_or("");
    let line = &rest[..rest.find(['\n', '\r']).unwrap_or(rest.len())];
    let style = line_style(block, at, line);
    let code_column = block.nodes().iter().find(|n| matches!(n.kind, NodeKind::Code { .. }) && n.range.start < at && at < n.range.end).map(|n| {
        let before = block_text.get(..n.range.start).unwrap_or("");
        n.range.start - before.rfind(['\n', '\r']).map_or(0, |i| i + 1)
    });
    let marker_at = |i: usize| block.spans().iter().find(|s| s.range.start == at + i && is_prefix_marker(s));
    prefix_from(line, at, style, code_column, marker_at)
}

/// The marker region of `line` (W10, [`crate::reveal::MarkerRegion`]), block-relative: from the first byte of the
/// line's own block marker to where its text starts, and the marker's kind. The line's own marker is the innermost
/// one before its text (`- > q`: the `>`; `> - q`: the `-`): an ATX heading's `#`s, the bullet or number on an
/// item's first line (its task box after it is in the region), or a quote paragraph line's `>`. `None` for any other
/// line.
pub fn line_marker(block: &TopBlock, line: &LineInfo) -> Option<(Range<usize>, MarkerKind)> {
    let text = line.start + line.prefix;
    let spans = block.spans();
    let from = spans.partition_point(|s| s.range.start < line.start);
    let marker = spans[from..]
        .iter()
        .take_while(|s| s.range.start < text)
        .filter(|s| {
            matches!(s.kind, SpanKind::Marker(MarkerKind::Heading | MarkerKind::ListBullet | MarkerKind::Quote))
                && s.range.start < s.range.end
                && s.range.end <= text
        })
        .last()?;
    let SpanKind::Marker(kind) = marker.kind else { return None };
    let own = match kind {
        // A setext heading's underline is a Heading marker too, but no ATX heading starts at it: it never shows.
        MarkerKind::Heading => {
            matches!(line.style.kind, LineKind::Heading(_))
                && block.nodes().iter().any(|n| matches!(n.kind, NodeKind::Heading { setext: false, .. }) && n.range.start == marker.range.start)
        }
        MarkerKind::ListBullet => matches!(line.style.kind, LineKind::Item { first: true, .. }),
        // A quote line holding a paragraph, or an item's first line whose text is a quote's (`- > q`).
        _ => line.style.quote_depth > 0 && matches!(line.style.kind, LineKind::Paragraph | LineKind::Item { first: true, .. }),
    };
    own.then_some((marker.range.start..text, kind))
}

/// How much of `line`'s prefix (in a block starting at `start` in the document) hides under `reveal`: all of it,
/// or when its marker region shows (W10), only what comes before the marker (the indentation, outer quotes).
pub fn hidden_prefix(block: &TopBlock, line: &LineInfo, start: usize, reveal: &Reveal) -> usize {
    match line_marker(block, line) {
        Some((region, _)) if reveal.shows(&(start + region.start..start + region.end)) => region.start - line.start,
        _ => line.prefix,
    }
}

/// The prefix of `line` (starting at `at`), given its style, the column a code block holding it started at, and
/// the prefix markers by offset into the line.
fn prefix_from<'a>(line: &str, at: usize, style: LineStyle, code_column: Option<usize>, marker_at: impl Fn(usize) -> Option<&'a Span>) -> usize {
    let contained = style.quote_depth > 0 || style.list_depth > 0;
    // A paragraph's or heading's own indentation (`   text`, a lazy continuation line) isn't text either:
    // CommonMark strips it, so it hides and the caret starts after it.
    let indented_text = matches!(style.kind, LineKind::Paragraph | LineKind::Heading(_));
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
            Some(b' ' | b'\t') if (contained || indented_text) && code_column.is_none_or(|c| column < c) => {
                i += 1;
                column += 1;
            }
            _ => break,
        }
    }
    i.min(line.len())
}

/// One line of a block: where it is, its terminator, style and container prefix.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineInfo {
    /// Block-relative start.
    pub start: usize,
    /// Block-relative end, before the terminator.
    pub end: usize,
    /// The terminator's length: 0 (the block's last line, without one), 1 (LF or a lone CR) or 2 (CRLF).
    pub term: usize,
    pub style: LineStyle,
    /// What [`line_prefix`] gives.
    pub prefix: usize,
}

/// The lines of `text` (the text of `block`, starting at `start` in `doc`, from block offset `base`, a line's
/// start) with their styles and prefixes, as `BlockDecorations` and [`line_prefix`] give them one by one, in one
/// sweep over the block's nodes and spans: a list of thousands of items is one block, and asking line by line costs
/// the square of its length. One empty line for an empty text. The caller passes the text it already has, so a
/// long block is copied once.
pub fn line_infos(doc: &Text, start: usize, block: &TopBlock, text: &str, base: usize) -> Vec<LineInfo> {
    // A code block's column needs its first line's start, which may lie before `text`.
    infos(block, text, base, |pos| doc.line_at(start + pos).from - start)
}

fn infos(block: &TopBlock, text: &str, base: usize, line_start_of: impl Fn(usize) -> usize) -> Vec<LineInfo> {
    let nodes = block.nodes();
    let spans = block.spans();
    let mut next_node = 0;
    let mut active: Vec<usize> = Vec::new();
    let mut next_span = spans.partition_point(|s| s.range.start < base);
    let mut out = Vec::new();
    let mut holding: Vec<&Node> = Vec::new();
    let bytes = text.as_bytes();
    let mut from = 0;
    loop {
        // The next line: up to LF, CR or CRLF (as `split_cr` cuts them), or the text's end.
        let end = memchr::memchr2(b'\n', b'\r', &bytes[from..]).map_or(bytes.len(), |i| from + i);
        let term = match bytes.get(end) {
            Some(b'\r') if bytes.get(end + 1) == Some(&b'\n') => 2,
            Some(_) => 1,
            None => 0,
        };
        let line = &text[from..end];
        let at = base + from;
        let content_end = at + line.len();
        let reach = content_end.max(at);
        while nodes.get(next_node).is_some_and(|n| n.range.start <= reach) {
            active.push(next_node);
            next_node += 1;
        }
        // Nodes that can't hold this line or a later one go: they ended, or they're empty and before it.
        active.retain(|&i| {
            let r = &nodes[i].range;
            r.end > at || (r.start == r.end && r.start >= at)
        });
        holding.clear();
        holding.extend(active.iter().map(|&i| &nodes[i]).filter(|n| holds(n, at, content_end)));
        let style = style_from(block, at, content_end, line.trim().is_empty(), &holding);
        let code_column = holding
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Code { .. }) && n.range.start < at && at < n.range.end)
            .map(|n| n.range.start - line_start_of(n.range.start));
        while spans.get(next_span).is_some_and(|s| s.range.start < at) {
            next_span += 1;
        }
        let window = &spans[next_span..];
        let window = &window[..window.partition_point(|s| s.range.start <= content_end)];
        let marker_at = |i: usize| window.iter().find(|s| s.range.start == at + i && is_prefix_marker(s));
        let prefix = prefix_from(line, at, style, code_column, marker_at);
        out.push(LineInfo { start: at, end: content_end, term, style, prefix });
        from = end + term;
        if from >= bytes.len() {
            break;
        }
    }
    out
}

/// How a line break inside a paragraph shows: an editor setting (`Config::line_breaks`), not syntax.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LineBreaks {
    /// Each source line break shows as a line break: Typora's and Obsidian's default (`research/typora/hands.md`
    /// "Single LFs render as line breaks"; Typora joins them only on export), and what ⇧⏎ needs to show.
    #[default]
    Shown,
    /// CommonMark's and GitHub's rendering: a soft break shows as a space, so a hard-wrapped paragraph flows as one
    /// (Obsidian's "Strict line breaks").
    Joined,
}

/// How the page shows its Markdown (D18): an editor setting (`Config::mode`), not syntax. The commands read it
/// too, since where the caret may stand depends on what shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ViewMode {
    /// Typora's page: block markers and the container prefix hidden, inline markers revealed around the caret.
    #[default]
    Page,
    /// Styled source, what pile showed before the editor (E5 item 3): every marker and every line shows as
    /// written, the caret stands anywhere in a line, and a paragraph's lines never join.
    Source,
}

/// Which lines join the next one at a soft line break: `joins[i]` says line `i` and line `i + 1` are one
/// paragraph that wraps as one (D11 shapes a paragraph as one unit). Under [`LineBreaks::Shown`] none do.
///
/// Under [`LineBreaks::Joined`], two lines join when both are text of the same paragraph-like leaf (a paragraph,
/// a list item's text, a heading's lines), neither is blank or parse-hidden, the second doesn't start a list item,
/// and the first doesn't end in a hard break (two spaces, a backslash, or a `<br>` with only markers after it).
/// Code, HTML, tables and fences keep one unit per line.
pub fn soft_breaks(block: &TopBlock, infos: &[LineInfo], mode: LineBreaks) -> Vec<bool> {
    let mut joins = vec![false; infos.len()];
    if mode == LineBreaks::Shown {
        return joins;
    }
    let nodes = block.nodes();
    let spans = block.spans();
    // The innermost node holding a line's text start: nodes are in pre-order, sorted by start, so it's the last
    // node starting at or before it, if that one reaches past it.
    let leaf = |line: &LineInfo| {
        let at = line.start + line.prefix;
        let i = nodes.partition_point(|n| n.range.start <= at).checked_sub(1)?;
        (nodes[i].range.end > at).then_some(i)
    };
    let paragraph_like = |line: &LineInfo| {
        matches!(line.style.kind, LineKind::Paragraph | LineKind::Heading(_) | LineKind::Item { .. }) && line.end > line.start + line.prefix
    };
    let hard_break = |line: &LineInfo| {
        let from = spans.partition_point(|s| s.range.start < line.start);
        spans[from..]
            .iter()
            .take_while(|s| s.range.start <= line.end)
            .any(|s| s.kind == SpanKind::HardBreak || s.kind == SpanKind::BreakTag && ends_line(spans, s.range.end, line.end))
    };
    for i in 0..infos.len().saturating_sub(1) {
        let (a, b) = (&infos[i], &infos[i + 1]);
        joins[i] = a.term > 0
            && paragraph_like(a)
            && paragraph_like(b)
            && !matches!(b.style.kind, LineKind::Item { first: true, .. })
            && !parse_hidden(block, a)
            && !parse_hidden(block, b)
            && !hard_break(a)
            && leaf(a).is_some()
            && leaf(a) == leaf(b);
    }
    joins
}

/// Whether `line` is all hidden syntax that comes from the parse alone: a table's delimiter row or a setext
/// underline. The motion commands skip these lines too (`commands::hidden_line`); note that an ATX heading with no text (`#`) stays: its marker covers the whole line, but it is a heading being
/// written, not parse-only syntax.
pub fn parse_hidden(block: &TopBlock, line: &LineInfo) -> bool {
    // Only a table's or a setext heading's lines can be (a delimiter row, an underline).
    if !matches!(line.style.kind, LineKind::Table | LineKind::Heading(_)) {
        return false;
    }
    let content = line.start + line.prefix.min(line.end - line.start);
    let spans = block.spans();
    let from = spans.partition_point(|s| s.range.start < line.start);
    line.start < line.end
        && spans[from..].iter().take_while(|s| s.range.start <= content).any(|s| {
            s.range.end >= line.end
                && match s.kind {
                    SpanKind::Marker(MarkerKind::TableDelimiter) => true,
                    SpanKind::Marker(MarkerKind::Heading) => block
                        .nodes()
                        .iter()
                        .any(|n| matches!(n.kind, NodeKind::Heading { setext: true, .. }) && n.range.start < line.start && line.start < n.range.end),
                    _ => false,
                }
        })
}
