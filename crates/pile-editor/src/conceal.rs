//! The conceal map (D11): the source lines of a block as the editor shows them, with the hidden syntax cut out,
//! and the units the shaper gets: one line, or a paragraph's lines joined at soft breaks.
//!
//! pile's hides have no placeholder, so this is Zed's FoldMap with a zero-width fold (`e3/layout.md` §1.2): one
//! display offset stands for every source position across a hidden run, and a [`Bias`] picks the run's start or
//! end. Inline widgets (a task's checkbox) take no display width either; they are painted at their display offset.
//! Maps are per source line, never across a line break, because nothing inline crosses one (D9); a
//! [`DisplayUnit`] strings a paragraph's line maps together with a space for each soft break.
//!
//! **Atoms** are the one exception: an inline formula, `<sub>`/`<sup>` text at its own size, or the room a `<br>`
//! fills to end its row (PLAN E6). An atom's source is hidden and stands as a *placeholder* in the display text, a
//! run of no-break spaces as wide as what is painted there (`e3/gpui.md` "Placeholder glyph"), so GPUI wraps,
//! hit-tests and selects it as text. A position before the atom shows before its placeholder, one after it after;
//! a display offset inside the placeholder is no caret stop and maps to the atom's edges.

use std::ops::Range;

use pile_markdown::decoration::{InlineDeco, InlineDecorations, InlineStyle, InlineWidget, LineInfo, LineKind, LineStyle, parse_hidden};
use pile_markdown::syntax::TopBlock;
use smallvec::SmallVec;

/// Which side of an ambiguous position to take: the start of a hidden run (`Left`) or its end (`Right`).
/// `e3/layout.md` §1.4 lists which caller uses which.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bias {
    Left,
    Right,
}

/// One source line's hidden runs, atoms and inline widgets. Offsets are line-relative bytes, the line's terminator
/// excluded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConcealMap {
    src_len: usize,
    /// Sorted, and non-adjacent but after an atom: touching or overlapping inputs are merged, as Zed keeps no two
    /// adjacent isomorphic transforms (`e3/layout.md` §1.3 step 2), but two atoms never merge. So one display offset
    /// starts at most one run. Non-empty, but for a run that is only an atom of no source (a `<br>`'s room).
    hidden: SmallVec<[Range<usize>; 4]>,
    /// `shown[i]` is the length of `hidden[i]`'s placeholder: 0 for a plain hidden run.
    shown: SmallVec<[usize; 4]>,
    /// `inner[i]` is the source of the atom in `hidden[i]` (inside it) when `shown[i] > 0`.
    inner: SmallVec<[Range<usize>; 4]>,
    /// `before[i]` is what `hidden[..i]` takes out of the display (hidden bytes less placeholders: negative after
    /// a placeholder of no source); one longer than `hidden`.
    before: SmallVec<[isize; 5]>,
    /// `display[i]` is `hidden[i]`'s display offset, `hidden[i].start - before[i]`; strictly increasing.
    display: SmallVec<[usize; 4]>,
    /// The container prefix's length (`line_prefix`). When non-zero it is inside `hidden[0]`, which starts at 0.
    prefix: usize,
    /// `(display offset, source range, widget)`, in source order.
    widgets: SmallVec<[(usize, Range<usize>, InlineWidget); 1]>,
}

/// `a - b` for a display offset known to be non-negative.
fn offset(a: usize, b: isize) -> usize {
    (a as isize - b) as usize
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
        Self::with_atoms(src_len, prefix, hidden, widgets, [])
    }

    /// [`ConcealMap::new`] with `atoms`: `(source, placeholder length)`, the source hidden and shown as that many
    /// display bytes. Atoms don't overlap each other (a second one overlapping is only hidden); one of no source
    /// is a placeholder inserted there.
    pub fn with_atoms(
        src_len: usize,
        prefix: usize,
        hidden: impl IntoIterator<Item = Range<usize>>,
        widgets: impl IntoIterator<Item = (Range<usize>, InlineWidget)>,
        atoms: impl IntoIterator<Item = (Range<usize>, usize)>,
    ) -> Self {
        let prefix = prefix.min(src_len);
        let clamp = |r: Range<usize>| r.start.min(src_len)..r.end.min(src_len);
        let widgets: SmallVec<[(Range<usize>, InlineWidget); 1]> = widgets.into_iter().map(|(r, w)| (clamp(r), w)).collect();
        // A run and the atom in it with its placeholder's length.
        type Run = (Range<usize>, Option<(Range<usize>, usize)>);
        let mut runs: SmallVec<[Run; 4]> = hidden
            .into_iter()
            .map(clamp)
            .chain(widgets.iter().map(|(r, _)| r.clone()))
            .chain(std::iter::once(0..prefix))
            .filter(|r| r.start < r.end)
            .map(|r| (r, None))
            .chain(atoms.into_iter().filter(|a| a.1 > 0).map(|(r, n)| (clamp(r.clone()), Some((clamp(r), n)))))
            .collect();
        runs.sort_by_key(|(r, a)| (r.start, a.is_none()));
        let mut merged: SmallVec<[Run; 4]> = SmallVec::new();
        for (run, atom) in runs {
            match merged.last_mut() {
                // Two atoms stay apart when they touch; one overlapping another is only hidden.
                Some((last, last_atom)) if run.start <= last.end && !(atom.is_some() && last_atom.is_some() && run.start == last.end) => {
                    last.end = last.end.max(run.end);
                    if last_atom.is_none() {
                        *last_atom = atom;
                    }
                }
                _ => merged.push((run, atom)),
            }
        }
        let mut before = SmallVec::with_capacity(merged.len() + 1);
        let mut display = SmallVec::with_capacity(merged.len());
        let mut total = 0isize;
        before.push(0);
        for (run, atom) in &merged {
            display.push(offset(run.start, total));
            total += run.len() as isize - atom.as_ref().map_or(0, |a| a.1) as isize;
            before.push(total);
        }
        let shown = merged.iter().map(|(_, a)| a.as_ref().map_or(0, |a| a.1)).collect();
        let inner = merged.iter().map(|(r, a)| a.as_ref().map_or(r.end..r.end, |a| a.0.clone())).collect();
        let hidden = merged.into_iter().map(|(r, _)| r).collect();
        let mut map = ConcealMap { src_len, hidden, shown, inner, before, display, prefix, widgets: SmallVec::new() };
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
        offset(self.src_len, self.before[self.hidden.len()])
    }

    /// The merged hidden runs, sorted (an atom's run included).
    pub fn hidden(&self) -> &[Range<usize>] {
        &self.hidden
    }

    /// The inline widgets as `(display offset, source range, widget)`, in source order.
    pub fn widgets(&self) -> &[(usize, Range<usize>, InlineWidget)] {
        &self.widgets
    }

    /// The atoms as `(placeholder's display range, atom's source range)`, in order.
    pub fn atoms(&self) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + '_ {
        (0..self.hidden.len()).filter(|&i| self.shown[i] > 0).map(|i| (self.display[i]..self.display[i] + self.shown[i], self.inner[i].clone()))
    }

    /// The display offset of source offset `src` (clamped to the line). Every position from a run's start to its
    /// end, edges included, shows at the same offset, so the bias doesn't change the result; it is taken for
    /// symmetry with [`ConcealMap::to_source`]. In an atom's run, positions from the atom's end on show after its
    /// placeholder, the rest before it.
    pub fn to_display(&self, src: usize, _bias: Bias) -> usize {
        let src = src.min(self.src_len);
        let i = self.hidden.partition_point(|h| h.end <= src);
        match self.hidden.get(i) {
            Some(run) if run.start <= src => self.display[i] + if self.shown[i] > 0 && src >= self.inner[i].end { self.shown[i] } else { 0 },
            _ => offset(src, self.before[i]),
        }
    }

    /// The source offset of display offset `display` (clamped to the line). At a hidden run's display offset,
    /// `Left` gives the run's start and `Right` its end; the prefix run gives its end under both, because the
    /// caret never stops inside or before the prefix (`e3/layout.md` §1.4, as `content_start` in pile-markdown).
    /// Before an atom's placeholder `Right` gives the atom's start, after it `Left` gives the atom's end, and inside
    /// it the atom's start (`Left`) or end (`Right`).
    pub fn to_source(&self, display: usize, bias: Bias) -> usize {
        let display = display.min(self.display_len());
        // Runs whose display offset is at or before `display`.
        let k = self.display.partition_point(|&d| d <= display);
        let Some(last) = k.checked_sub(1) else { return display };
        let (run, base, shown) = (&self.hidden[last], self.display[last], self.shown[last]);
        let prefix_run = last == 0 && self.prefix > 0;
        let pick = |left: usize, right: usize| match bias {
            Bias::Left => left,
            Bias::Right => right,
        };
        if shown == 0 {
            if base == display {
                return if prefix_run { run.end } else { pick(run.start, run.end) };
            }
        } else {
            let inner = &self.inner[last];
            if display == base {
                // Before a placeholder of no source only the hidden bytes before it show there.
                return if inner.is_empty() {
                    run.start
                } else if prefix_run {
                    inner.start
                } else {
                    pick(run.start, inner.start)
                };
            }
            if display < base + shown {
                return pick(inner.start, inner.end);
            }
            if display == base + shown {
                return pick(inner.end, run.end);
            }
        }
        (display as isize + self.before[k]) as usize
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
        let n = self.hidden.len();
        let hidden_total: usize = self.hidden.iter().map(|r| r.len()).sum();
        let shown_total: usize = self.shown.iter().sum();
        assert_eq!(self.src_len + shown_total, self.display_len() + hidden_total, "lengths disagree");
        let atom = |i: usize| self.shown[i] > 0;
        let runs = &self.hidden;
        assert!((0..n).all(|i| (runs[i].start < runs[i].end || atom(i)) && runs[i].end <= self.src_len), "an empty or overlong run: {runs:?}");
        assert!((1..n).all(|i| runs[i - 1].end < runs[i].start || (atom(i - 1) && runs[i - 1].end == runs[i].start)), "runs unsorted or adjacent: {runs:?}");
        assert!((0..n).all(|i| !atom(i) || runs[i].start <= self.inner[i].start && self.inner[i].end <= runs[i].end), "an atom outside its run");
        assert!(self.prefix == 0 || runs[0].start == 0 && runs[0].end >= self.prefix, "the prefix shows");
        // Display offsets no source position shows at: inside a placeholder, and before one of no source with no
        // hidden bytes before it.
        let unreachable = |d: usize| {
            (0..n).any(|i| {
                let (base, shown) = (self.display[i], self.shown[i]);
                (base < d && d < base + shown) || (shown > 0 && d == base && self.inner[i].is_empty() && self.inner[i].start == runs[i].start)
            })
        };
        for bias in [Bias::Left, Bias::Right] {
            for s in 0..=self.src_len {
                let d = self.to_display(s, bias);
                assert_eq!(self.to_source(d, bias), self.clip(s, bias), "source {s} doesn't round-trip ({bias:?})");
            }
            for d in (0..=self.display_len()).filter(|&d| !unreachable(d)) {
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

    /// The part of this line over line-relative `range` as a line of its own, with its own conceal map: a table
    /// cell's content in the grid (`e6/tables.md` §0.2). One map per row would merge the pipes around an empty
    /// cell into one hidden run and lose the cell's only caret stop, so each cell gets its own. Inline spans don't
    /// cross a cell's pipes, so no hidden run or style crosses `range`'s edges but by its own trimming. The slice
    /// has no prefix and no terminator; its source stays block-relative.
    pub fn slice(&self, range: Range<usize>) -> DisplayLine {
        let len = self.map.src_len();
        let (a, b) = (range.start.min(len), range.end.min(len).max(range.start.min(len)));
        let hidden = self.map.hidden().iter().filter(|r| r.end > a && r.start < b).map(|r| r.start.max(a) - a..r.end.min(b) - a);
        let widgets = self.map.widgets().iter().filter(|(_, r, _)| r.start >= a && r.end <= b).map(|(_, r, w)| (r.start - a..r.end - a, *w));
        let atoms: SmallVec<[(Range<usize>, usize); 1]> =
            self.map.atoms().filter(|(_, r)| r.start >= a && r.end <= b).map(|(d, r)| (r.start - a..r.end - a, d.len())).collect();
        let map = ConcealMap::with_atoms(b - a, 0, hidden, widgets, atoms);
        let (d0, d1) = (self.map.to_display(a, Bias::Right), self.map.to_display(b, Bias::Left));
        let d1 = d1.max(d0);
        let text = self.text[d0..d1].to_string();
        debug_assert_eq!(text.len(), map.display_len(), "a hidden run crosses the slice {a}..{b} of {:?}", self.text);
        let marks = self
            .marks
            .iter()
            .filter(|(r, _)| r.end > d0 && r.start < d1)
            .map(|(r, style)| (r.start.max(d0) - d0..r.end.min(d1) - d0, *style))
            .collect();
        let src = self.src.start + a..self.src.start + b;
        DisplayLine { src, term: 0, text, marks, map, style: self.style, collapsed: false }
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

/// What the editor conceals besides the inline decorations, block-relative: hidden ranges (a formula's source while
/// its render shows in its place, any number of lines) and atoms with their placeholders (each inside one line;
/// see the module docs).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub hides: Vec<Range<usize>>,
    pub atoms: Vec<(Range<usize>, String)>,
}

impl Extra {
    pub fn is_empty(&self) -> bool {
        self.hides.is_empty() && self.atoms.is_empty()
    }
}

/// The display lines of the lines `infos` (in order; their text is `text`, starting at block offset `base`) from
/// the inline decorations over them and `extra`. `joins` (from [`soft_breaks`]) hides the whitespace a soft break
/// swallows: spaces before it and indentation after it. `as_source` (source mode): no line collapses, every line
/// shows as written. A placeholder carries an [`InlineStyle::Math`] mark of its own, so it is a run of its own.
#[allow(clippy::too_many_arguments)]
pub fn display_lines(
    text: &str,
    base: usize,
    block: &TopBlock,
    infos: &[LineInfo],
    inline: &InlineDecorations,
    joins: &[bool],
    as_source: bool,
    extra: &Extra,
) -> Vec<DisplayLine> {
    let line_of = |from: usize| infos.partition_point(|l| l.start <= from).saturating_sub(1);
    let mut hides: Vec<Vec<Range<usize>>> = vec![Vec::new(); infos.len()];
    let mut widgets: Vec<Vec<(Range<usize>, InlineWidget)>> = vec![Vec::new(); infos.len()];
    let mut marks: Vec<Vec<(Range<usize>, InlineStyle)>> = vec![Vec::new(); infos.len()];
    // Each line's atoms: (line-relative source, placeholder).
    type LineAtoms<'a> = SmallVec<[(Range<usize>, &'a str); 1]>;
    let mut atoms: Vec<LineAtoms> = vec![SmallVec::new(); infos.len()];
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
    for r in &extra.hides {
        let first = line_of(r.start);
        for (i, info) in infos.iter().enumerate().skip(first).take_while(|(_, l)| l.start <= r.end) {
            let (a, b) = (r.start.max(info.start), r.end.min(info.end));
            if a < b {
                hides[i].push(a - info.start..b - info.start);
            }
        }
    }
    for (r, placeholder) in &extra.atoms {
        let i = line_of(r.start);
        let info = &infos[i];
        if r.start >= info.start && r.end <= info.end && !placeholder.is_empty() {
            atoms[i].push((r.start - info.start..r.end - info.start, placeholder.as_str()));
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
        let line_atoms = std::mem::take(&mut atoms[i]);
        let map = ConcealMap::with_atoms(
            source.len(),
            prefix,
            std::mem::take(&mut hides[i]),
            std::mem::take(&mut widgets[i]),
            line_atoms.iter().map(|(r, p)| (r.clone(), p.len())),
        );
        let mut shown = String::with_capacity(map.display_len());
        let mut at = 0;
        let mut placed = map.atoms().peekable();
        for run in map.hidden() {
            shown.push_str(&source[at..run.start]);
            if let Some((_, inner)) = placed.next_if(|(_, inner)| run.start <= inner.start && inner.end <= run.end) {
                let placeholder = line_atoms.iter().find(|(r, _)| *r == inner).map_or("", |(_, p)| p);
                shown.push_str(placeholder);
            }
            at = run.end;
        }
        drop(placed);
        shown.push_str(&source[at..]);
        let marks = std::mem::take(&mut marks[i])
            .into_iter()
            .map(|(r, style)| (map.to_display(r.start, Bias::Right)..map.to_display(r.end, Bias::Left), style))
            .filter(|(r, _)| r.start < r.end)
            .chain(map.atoms().map(|(d, _)| (d, InlineStyle::Math)))
            .collect();
        let collapsed = !as_source && parse_hidden(block, info);
        debug_assert_eq!(shown.len(), map.display_len());
        debug_assert!(!collapsed || shown.is_empty(), "a collapsed line shows {shown:?}");
        lines.push(DisplayLine { src: info.start..info.end, term: info.term, text: shown, marks, map, style: info.style, collapsed });
    }
    lines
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

    /// The atoms: (placeholder's display range, block-relative source).
    pub fn atoms(&self) -> impl Iterator<Item = (Range<usize>, Range<usize>)> + '_ {
        self.lines.iter().zip(&self.starts).flat_map(|(line, &at)| {
            line.map.atoms().map(move |(d, src)| (at + d.start..at + d.end, line.src.start + src.start..line.src.start + src.end))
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
