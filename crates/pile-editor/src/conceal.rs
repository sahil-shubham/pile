//! The conceal map (D11): the source lines of a block as the editor shows them, with the hidden syntax cut out,
//! and the units the shaper gets: one line, or a paragraph's lines joined at soft breaks.
//!
//! pile's hides have no placeholder, so this is Zed's FoldMap with a zero-width fold (`e3/layout.md` §1.2): one
//! display offset stands for every source position across a hidden run, and a [`Bias`] picks the run's start or
//! end. Inline widgets (a task's checkbox) take no display width either; they are painted at their display offset.
//! Maps are per source line, never across a line break, because nothing inline crosses one (D9); a
//! [`DisplayUnit`] strings a paragraph's line maps together with a space for each soft break.

use std::ops::Range;

use pile_markdown::decoration::{InlineDeco, InlineDecorations, InlineStyle, InlineWidget, LineInfo, LineKind, LineStyle};
use pile_markdown::syntax::{MarkerKind, NodeKind, SpanKind, TopBlock};
use smallvec::SmallVec;

/// Which side of an ambiguous position to take: the start of a hidden run (`Left`) or its end (`Right`).
/// `e3/layout.md` §1.4 lists which caller uses which.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bias {
    Left,
    Right,
}

/// One source line's hidden runs and inline widgets. Offsets are line-relative bytes, the line's terminator
/// excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConcealMap {
    src_len: usize,
    /// Sorted, non-empty and non-adjacent: touching or overlapping inputs are merged, as Zed keeps no two
    /// adjacent isomorphic transforms (`e3/layout.md` §1.3 step 2). So one display offset has at most one run.
    hidden: SmallVec<[Range<usize>; 4]>,
    /// `before[i]` is the hidden length of `hidden[..i]`; one longer than `hidden`.
    before: SmallVec<[usize; 5]>,
    /// `display[i]` is `hidden[i]`'s display offset, `hidden[i].start - before[i]`; strictly increasing.
    display: SmallVec<[usize; 4]>,
    /// The container prefix's length (`line_prefix`). When non-zero it is inside `hidden[0]`, which starts at 0.
    prefix: usize,
    /// `(display offset, source range, widget)`, in source order.
    widgets: SmallVec<[(usize, Range<usize>, InlineWidget); 1]>,
}

impl ConcealMap {
    /// A map for a line of `src_len` bytes whose first `prefix` bytes are container syntax, with `hidden` runs and
    /// `widgets` in any order. A widget's source is hidden too, unless it is empty (`e3/layout.md` §1.5: a
    /// zero-source widget is never a run). The prefix is hidden whatever `hidden` says: none of it shows (D10).
    pub fn new(
        src_len: usize,
        prefix: usize,
        hidden: impl IntoIterator<Item = Range<usize>>,
        widgets: impl IntoIterator<Item = (Range<usize>, InlineWidget)>,
    ) -> Self {
        let prefix = prefix.min(src_len);
        let widgets: SmallVec<[(Range<usize>, InlineWidget); 1]> =
            widgets.into_iter().map(|(r, w)| (r.start.min(src_len)..r.end.min(src_len), w)).collect();
        let mut runs: SmallVec<[Range<usize>; 4]> = hidden
            .into_iter()
            .map(|r| r.start.min(src_len)..r.end.min(src_len))
            .chain(widgets.iter().map(|(r, _)| r.clone()))
            .chain(std::iter::once(0..prefix))
            .filter(|r| r.start < r.end)
            .collect();
        runs.sort_unstable_by_key(|r| r.start);
        let mut merged: SmallVec<[Range<usize>; 4]> = SmallVec::new();
        for run in runs {
            match merged.last_mut() {
                Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
                _ => merged.push(run),
            }
        }
        let mut before = SmallVec::with_capacity(merged.len() + 1);
        let mut display = SmallVec::with_capacity(merged.len());
        let mut total = 0;
        before.push(0);
        for run in &merged {
            display.push(run.start - total);
            total += run.len();
            before.push(total);
        }
        let mut map = ConcealMap { src_len, hidden: merged, before, display, prefix, widgets: SmallVec::new() };
        let mut placed: SmallVec<[(usize, Range<usize>, InlineWidget); 1]> =
            widgets.into_iter().map(|(r, w)| (map.to_display(r.start, Bias::Left), r, w)).collect();
        placed.sort_by_key(|(_, r, _)| r.start);
        map.widgets = placed;
        #[cfg(debug_assertions)]
        map.check_invariants();
        map
    }

    pub fn src_len(&self) -> usize {
        self.src_len
    }

    pub fn display_len(&self) -> usize {
        self.src_len - self.before[self.hidden.len()]
    }

    /// The merged hidden runs, sorted.
    pub fn hidden(&self) -> &[Range<usize>] {
        &self.hidden
    }

    /// The inline widgets as `(display offset, source range, widget)`, in source order.
    pub fn widgets(&self) -> &[(usize, Range<usize>, InlineWidget)] {
        &self.widgets
    }

    /// The display offset of source offset `src` (clamped to the line). Every position from a run's start to its
    /// end, edges included, shows at the same offset, so the bias doesn't change the result; it is taken for
    /// symmetry with [`ConcealMap::to_source`].
    pub fn to_display(&self, src: usize, _bias: Bias) -> usize {
        let src = src.min(self.src_len);
        let i = self.hidden.partition_point(|h| h.end <= src);
        match self.hidden.get(i) {
            Some(run) if run.start < src => self.display[i],
            _ => src - self.before[i],
        }
    }

    /// The source offset of display offset `display` (clamped to the line). At a hidden run's display offset,
    /// `Left` gives the run's start and `Right` its end; the prefix run gives its end under both, because the
    /// caret never stops inside or before the prefix (`e3/layout.md` §1.4, as `content_start` in pile-markdown).
    pub fn to_source(&self, display: usize, bias: Bias) -> usize {
        let display = display.min(self.display_len());
        // Runs whose display offset is at or before `display`.
        let k = self.display.partition_point(|&d| d <= display);
        let Some(last) = k.checked_sub(1) else { return display };
        if self.display[last] == display {
            let run = &self.hidden[last];
            if last == 0 && self.prefix > 0 {
                return run.end;
            }
            return match bias {
                Bias::Left => run.start,
                Bias::Right => run.end,
            };
        }
        display + self.before[k]
    }

    /// `src` clamped to the line and snapped out of hidden runs: Zed's FoldMap `clip_point` with a zero-width fold
    /// (`e3/layout.md` §1.4). A position anywhere in a run, its edges included, goes to the run's start (`Left`) or
    /// end (`Right`), so `clip(s) == to_source(to_display(s))`; the prefix run goes to its end under both biases.
    /// Char boundaries need the text: [`DisplayLine::clip`] adds them.
    pub fn clip(&self, src: usize, bias: Bias) -> usize {
        self.to_source(self.to_display(src, bias), bias)
    }

    /// Zed's `check_invariants` (`e3/layout.md` §1.6), run after every build in debug builds.
    #[cfg(debug_assertions)]
    fn check_invariants(&self) {
        let hidden_total: usize = self.hidden.iter().map(|r| r.len()).sum();
        assert_eq!(self.src_len, self.display_len() + hidden_total, "lengths disagree");
        assert!(self.hidden.iter().all(|r| r.start < r.end && r.end <= self.src_len), "an empty or overlong run: {:?}", self.hidden);
        assert!(self.hidden.windows(2).all(|w| w[0].end < w[1].start), "runs unsorted or adjacent: {:?}", self.hidden);
        assert!(self.prefix == 0 || self.hidden[0].start == 0 && self.hidden[0].end >= self.prefix, "the prefix shows");
        for bias in [Bias::Left, Bias::Right] {
            for s in 0..=self.src_len {
                let d = self.to_display(s, bias);
                assert_eq!(self.to_source(d, bias), self.clip(s, bias), "source {s} doesn't round-trip ({bias:?})");
            }
            for d in 0..=self.display_len() {
                assert_eq!(self.to_display(self.to_source(d, bias), bias), d, "display {d} doesn't round-trip ({bias:?})");
            }
        }
    }
}

/// One source line of a block, ready to shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayLine {
    /// The line's source, block-relative, without its terminator.
    pub src: Range<usize>,
    /// The terminator's length: 0 (the block's last line, when it has none), 1 (LF or a lone CR) or 2 (CRLF).
    pub term: usize,
    /// The source with the hidden runs cut out.
    pub text: String,
    /// Styles over `text`, in display offsets, possibly overlapping (see [`flatten`]).
    pub marks: Vec<(Range<usize>, InlineStyle)>,
    pub map: ConcealMap,
    pub style: LineStyle,
    /// The line is all hidden syntax that comes from the parse alone (a setext underline, a table's delimiter
    /// row): it takes no height (`e3/layout.md` §1.5). A line hidden by reveal-dependent hides (a fence) is never
    /// collapsed, so heights never depend on the caret (I4).
    pub collapsed: bool,
}

impl DisplayLine {
    /// `src` (line-relative) as [`ConcealMap::clip`] snaps it, then onto a char boundary: hidden runs end on span
    /// boundaries, so a visible source offset is a char boundary exactly when its display offset is one in
    /// `text` (Zed's `test_clip_point`, `e3/layout.md` §6.2).
    pub fn clip(&self, src: usize, bias: Bias) -> usize {
        let mut d = self.map.to_display(src, bias);
        while !self.text.is_char_boundary(d) {
            match bias {
                Bias::Left => d -= 1,
                Bias::Right => d += 1,
            }
        }
        self.map.to_source(d, bias)
    }
}

/// The block-relative position `pos` snapped as [`DisplayLine::clip`] does in its line. A position between a
/// CRLF's `\r` and `\n` is a char boundary but no caret stop: `Left` takes the line's end, `Right` the next line's
/// start (Zed's `test_clip_at_line_ends`, `e3/layout.md` §1.5).
pub fn clip(lines: &[DisplayLine], pos: usize, bias: Bias) -> usize {
    let Some(i) = lines.partition_point(|l| l.src.start <= pos).checked_sub(1) else { return 0 };
    let line = &lines[i];
    if pos > line.src.end && pos < line.src.end + line.term {
        match (bias, lines.get(i + 1)) {
            (Bias::Right, Some(next)) => return next.src.start + next.clip(0, bias),
            _ => return line.src.start + line.clip(line.map.src_len(), bias),
        }
    }
    line.src.start + line.clip(pos - line.src.start, bias)
}

/// The line a document's final line break opens, after the block holding it: empty, with no terminator. The caret
/// at the end of `"a\n"` stands on it, a row below `a`.
pub fn terminal_line(block_len: usize) -> LineInfo {
    LineInfo { start: block_len, end: block_len, term: 0, style: LineStyle { kind: LineKind::Blank, quote_depth: 0, list_depth: 0 }, prefix: 0 }
}

/// Which lines join the next one at a soft line break: `joins[i]` says line `i` and line `i + 1` are one
/// paragraph that wraps as one (CommonMark renders a soft break as a space; D11 shapes a paragraph as one unit).
///
/// Two lines join when both are text of the same paragraph-like leaf (a paragraph, a list item's text, a heading's
/// lines), neither is blank or parse-hidden, the second doesn't start a list item, and the first doesn't end in a
/// hard break (two spaces or a backslash). Code, HTML, tables and fences keep one unit per line.
pub fn soft_breaks(block: &TopBlock, infos: &[LineInfo]) -> Vec<bool> {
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
        spans[from..].iter().take_while(|s| s.range.start <= line.end).any(|s| s.kind == SpanKind::HardBreak)
    };
    let mut joins = vec![false; infos.len()];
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

/// The display lines of the lines `infos` (in order; their text is `text`, starting at block offset `base`) from
/// the inline decorations over them. `joins` (from [`soft_breaks`]) hides the whitespace a soft break swallows:
/// spaces before it and indentation after it.
pub fn display_lines(text: &str, base: usize, block: &TopBlock, infos: &[LineInfo], inline: &InlineDecorations, joins: &[bool]) -> Vec<DisplayLine> {
    let line_of = |from: usize| infos.partition_point(|l| l.start <= from).saturating_sub(1);
    let mut hides: Vec<Vec<Range<usize>>> = vec![Vec::new(); infos.len()];
    let mut widgets: Vec<Vec<(Range<usize>, InlineWidget)>> = vec![Vec::new(); infos.len()];
    let mut marks: Vec<Vec<(Range<usize>, InlineStyle)>> = vec![Vec::new(); infos.len()];
    for e in inline.set().entries() {
        let i = line_of(e.from);
        let start = infos[i].start;
        if e.from < start || e.to > infos[i].end {
            continue;
        }
        let range = e.from - start..e.to - start;
        match e.value {
            InlineDeco::Replace(None) => hides[i].push(range),
            InlineDeco::Replace(Some(widget)) => widgets[i].push((range, widget)),
            InlineDeco::Mark(style) => marks[i].push((range, style)),
        }
    }
    let mut lines = Vec::with_capacity(infos.len());
    for (i, info) in infos.iter().enumerate() {
        let source = text.get(info.start - base..info.end - base).unwrap_or("");
        let prefix = info.prefix.min(source.len());
        if joins.get(i).copied().unwrap_or(false) {
            let kept = source.trim_end_matches([' ', '\t']).len().max(prefix);
            hides[i].push(kept..source.len());
        }
        if i > 0 && joins.get(i - 1).copied().unwrap_or(false) {
            let indent = source[prefix..].len() - source[prefix..].trim_start_matches([' ', '\t']).len();
            hides[i].push(prefix..prefix + indent);
        }
        let map = ConcealMap::new(source.len(), prefix, std::mem::take(&mut hides[i]), std::mem::take(&mut widgets[i]));
        let mut shown = String::with_capacity(map.display_len());
        let mut at = 0;
        for run in map.hidden() {
            shown.push_str(&source[at..run.start]);
            at = run.end;
        }
        shown.push_str(&source[at..]);
        let marks = std::mem::take(&mut marks[i])
            .into_iter()
            .map(|(r, style)| (map.to_display(r.start, Bias::Right)..map.to_display(r.end, Bias::Left), style))
            .filter(|(r, _)| r.start < r.end)
            .collect();
        let collapsed = parse_hidden(block, info);
        debug_assert_eq!(shown.len(), map.display_len());
        debug_assert!(!collapsed || shown.is_empty(), "a collapsed line shows {shown:?}");
        lines.push(DisplayLine { src: info.start..info.end, term: info.term, text: shown, marks, map, style: info.style, collapsed });
    }
    lines
}

/// Whether `line` is all hidden syntax that comes from the parse alone: a table's delimiter row or a setext
/// underline. It follows pile-markdown's `hidden_line` (`commands/mod.rs`), which the motion commands skip, except
/// that an ATX heading with no text (`#`) stays: its marker covers the whole line, but it is a heading being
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

/// What the shaper gets in one call: one source line, or the lines of one paragraph joined at soft breaks, each
/// break shown as one space (`e3/layout.md` §1.1, D11). Positions are block-relative; display offsets index
/// [`DisplayUnit::text`].
///
/// The space between two joined lines stands for the first line's terminator and the second's hidden prefix:
/// display offset `end(k)` (before the space) is line `k`'s end, `end(k) + 1` (after it) line `k + 1`'s text start,
/// so no display offset is ambiguous and the per-line [`ConcealMap`]s do the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayUnit {
    pub lines: SmallVec<[DisplayLine; 1]>,
    /// Where each line's text starts in `text`.
    starts: SmallVec<[usize; 1]>,
    pub text: String,
    /// Styles over `text`, possibly overlapping; a style running across a soft break covers its space.
    pub marks: Vec<(Range<usize>, InlineStyle)>,
}

impl DisplayUnit {
    /// One unit of `lines` (non-empty, consecutive, joined at soft breaks when more than one).
    pub fn new(lines: impl IntoIterator<Item = DisplayLine>) -> DisplayUnit {
        let lines: SmallVec<[DisplayLine; 1]> = lines.into_iter().collect();
        debug_assert!(!lines.is_empty(), "a unit of no lines");
        let mut text = String::new();
        let mut starts = SmallVec::new();
        let mut marks: Vec<(Range<usize>, InlineStyle)> = Vec::new();
        for (k, line) in lines.iter().enumerate() {
            if k > 0 {
                text.push(' ');
            }
            let at = text.len();
            starts.push(at);
            text.push_str(&line.text);
            for (r, style) in &line.marks {
                let r = r.start + at..r.end + at;
                // A style that ran to the previous line's end and goes on here covers the space between.
                match marks.iter_mut().find(|(m, s)| s == style && k > 0 && m.end + 1 == r.start && r.start == at) {
                    Some((m, _)) => m.end = r.end,
                    None => marks.push((r, *style)),
                }
            }
        }
        DisplayUnit { lines, starts, text, marks }
    }

    /// The same unit with its positions `by` bytes earlier: a unit's layout is cached by content, so it is kept
    /// relative to its own start and placed where it is found.
    pub fn rebase(mut self, by: usize) -> DisplayUnit {
        for line in &mut self.lines {
            line.src = line.src.start - by..line.src.end - by;
        }
        self
    }

    /// The unit's source, block-relative: its first line's start to its last line's end (terminator excluded).
    pub fn src(&self) -> Range<usize> {
        self.lines[0].src.start..self.lines[self.lines.len() - 1].src.end
    }

    /// The last line's terminator length.
    pub fn term(&self) -> usize {
        self.lines[self.lines.len() - 1].term
    }

    /// The first line's style: a paragraph's lines share it, but for its first line's `first` flag (a list item's
    /// bullet), which is the unit's.
    pub fn style(&self) -> LineStyle {
        self.lines[0].style
    }

    pub fn collapsed(&self) -> bool {
        self.lines.iter().all(|l| l.collapsed)
    }

    /// The line holding block-relative `pos` (a position in a terminator counts as its line's).
    fn line_index(&self, pos: usize) -> usize {
        self.lines.partition_point(|l| l.src.start <= pos).saturating_sub(1)
    }

    /// The display offset of block-relative `pos`. Inside a joined line's terminator, `Left` is before the space
    /// (the line's end) and `Right` after it (the next line's start).
    pub fn to_display(&self, pos: usize, bias: Bias) -> usize {
        let k = self.line_index(pos);
        let line = &self.lines[k];
        if pos > line.src.end && k + 1 < self.lines.len() && bias == Bias::Right {
            return self.starts[k + 1] + self.lines[k + 1].map.to_display(0, bias);
        }
        let rel = pos.saturating_sub(line.src.start).min(line.map.src_len());
        self.starts[k] + line.map.to_display(rel, bias)
    }

    /// The block-relative source position of display offset `d`.
    pub fn to_source(&self, d: usize, bias: Bias) -> usize {
        let d = d.min(self.text.len());
        let k = self.starts.partition_point(|&s| s <= d).saturating_sub(1);
        let line = &self.lines[k];
        line.src.start + line.map.to_source(d - self.starts[k], bias)
    }

    /// `pos` snapped to a caret stop of this unit: out of hidden runs and container prefixes, onto a char boundary,
    /// and out of a terminator (`Left` to the line's end, `Right` to the next line's start).
    pub fn clip(&self, pos: usize, bias: Bias) -> usize {
        let k = self.line_index(pos);
        let line = &self.lines[k];
        if pos > line.src.end && bias == Bias::Right && k + 1 < self.lines.len() {
            let next = &self.lines[k + 1];
            return next.src.start + next.clip(0, bias);
        }
        let rel = pos.saturating_sub(line.src.start).min(line.map.src_len());
        line.src.start + line.clip(rel, bias)
    }

    /// The inline widgets: (display offset, block-relative source, widget).
    pub fn widgets(&self) -> impl Iterator<Item = (usize, Range<usize>, InlineWidget)> + '_ {
        self.lines.iter().zip(&self.starts).flat_map(|(line, &at)| {
            line.map.widgets().iter().map(move |(d, src, w)| (at + d, line.src.start + src.start..line.src.start + src.end, *w))
        })
    }
}

/// `lines` grouped into units by `joins` (from [`soft_breaks`]).
pub fn units(lines: Vec<DisplayLine>, joins: &[bool]) -> Vec<DisplayUnit> {
    let mut out = Vec::new();
    let mut group = Vec::new();
    for (i, line) in lines.into_iter().enumerate() {
        group.push(line);
        if !joins.get(i).copied().unwrap_or(false) {
            out.push(DisplayUnit::new(std::mem::take(&mut group)));
        }
    }
    if !group.is_empty() {
        out.push(DisplayUnit::new(group));
    }
    out
}

/// `marks` (possibly overlapping) as contiguous runs covering `0..len`, each with the styles over it in the order
/// the marks came; runs with no style are included, and neighbours with equal styles are joined. This is the
/// shape a shaper's runs need.
pub fn flatten(marks: &[(Range<usize>, InlineStyle)], len: usize) -> Vec<(Range<usize>, SmallVec<[InlineStyle; 4]>)> {
    let mut cuts: Vec<usize> = Vec::with_capacity(marks.len() * 2 + 2);
    cuts.push(0);
    cuts.push(len);
    for (r, _) in marks {
        cuts.push(r.start.min(len));
        cuts.push(r.end.min(len));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut runs: Vec<(Range<usize>, SmallVec<[InlineStyle; 4]>)> = Vec::with_capacity(cuts.len());
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let mut styles: SmallVec<[InlineStyle; 4]> = SmallVec::new();
        for (r, style) in marks {
            if r.start <= a && b <= r.end && !styles.contains(style) {
                styles.push(*style);
            }
        }
        match runs.last_mut() {
            Some((last, prev)) if *prev == styles => last.end = b,
            _ => runs.push((a..b, styles)),
        }
    }
    runs
}

#[cfg(test)]
mod tests;
