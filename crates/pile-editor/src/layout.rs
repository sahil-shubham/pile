//! Block layout (D11): each block cut into display units (a source line, or a paragraph's lines joined at soft
//! breaks), each unit shaped at its kind's size, with the geometry the element, hit-testing and motion read.
//!
//! Three levels, each cached so a keystroke costs what it changes (`e3/layout.md` §2):
//! - a [`BlockPlan`] per block and parse: its lines, units and their content keys, from one cheap sweep (no
//!   decorations, no shaping);
//! - a [`UnitLayout`] per unit content, shaped once and shared by every unit with the same text, syntax, reveal
//!   and width, wherever it is: one `shape_text` call per unit (`e3/layout.md` §1.1), so an edit to one item of a
//!   long list reshapes that item;
//! - a [`BlockLayout`] per block: where each unit sits. Units are laid out on demand (the ones on screen, the
//!   caret's, the ones a command reads); the rest keep their last height or an estimate, so a list of thousands of
//!   items is never shaped whole.
//!
//! Coordinates in a [`BlockLayout`] are block-relative: y from the block's top, x from the text column's left edge
//! (a unit's text starts at its `inset`); positions are block-relative source bytes. A [`UnitLayout`] is relative
//! to its own start.
//!
//! GPUI's wrapped lines need two fix-ups (`e3/gpui.md` §2 pitfalls, `e3/layout.md` §5.3): a wrap point belongs to
//! the earlier row in `position_for_index`, so rows and affinity are computed here from the wrap boundaries; and hit
//! tests return glyph boundaries, which split clusters under ligatures and combining marks, so they are snapped to
//! graphemes.

use std::collections::HashMap;
use std::hash::{BuildHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use gpui::{SharedString, ShapedLine, TextRun, WindowTextSystem, WrappedLine, px};
use pile_markdown::decoration::{InlineDecorations, InlineWidget, LineInfo, LineKind, LineStyle, line_infos};
use pile_markdown::reveal::Reveal;
use pile_markdown::syntax::{BlockId, MarkerKind, SpanKind, TopBlock};
use pile_markdown::{Assoc, LineBreaks, Text};
use smallvec::SmallVec;
use unicode_segmentation::UnicodeSegmentation;

use crate::conceal::{self, Bias, DisplayUnit};
use crate::heights::HeightOracle;
use crate::style::EditorStyle;

/// A rectangle in some layout's coordinates, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub fn offset(self, dx: f32, dy: f32) -> Rect {
        Rect { left: self.left + dx, top: self.top + dy, right: self.right + dx, bottom: self.bottom + dy }
    }

    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }
}

/// The side a caret position belongs to, as a conceal bias: `Before` sticks to the character before it, so at a
/// hidden run it takes the run's start (`e3/layout.md` §1.4).
pub fn bias_for(assoc: Assoc) -> Bias {
    match assoc {
        Assoc::Before => Bias::Left,
        Assoc::After => Bias::Right,
    }
}

/// Where a visual row starts in its unit's display text, and that index's x in the unwrapped line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    start: usize,
    x: f32,
}

/// What the gutter left of a list item's first line shows.
#[derive(Clone, Debug)]
pub enum Gutter {
    /// A bullet or an ordered list's number, shaped.
    Marker(Box<ShapedLine>),
    /// A task's checkbox; `src` is its `[ ]` / `[x]`, unit-relative.
    Checkbox { checked: bool, src: Range<usize> },
}

/// What a unit's layout is cached by: its content (text, line styles and prefixes, the spans starting in it, all
/// relative to its start), the revealed spans in it, whether its fences show, the width and the style epoch. Two
/// units equal in all of these lay out the same wherever they are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct UnitKey {
    content: u64,
    reveal: SmallVec<[(usize, usize); 1]>,
    fences: bool,
    width_bits: u32,
    epoch: u64,
}

/// One unit, shaped. Positions are relative to the unit's start, y to its top.
#[derive(Debug)]
pub struct UnitLayout {
    key: UnitKey,
    pub display: DisplayUnit,
    /// `None` when the unit is collapsed (parse-only hidden syntax): no rows, no height.
    pub shaped: Option<Rc<WrappedLine>>,
    rows: SmallVec<[Row; 2]>,
    pub line_height: f32,
    /// The text's left edge from the column's.
    pub inset: f32,
    /// A space's advance in the unit's font: the stub a selected line break paints (Typora's look).
    pub space_width: f32,
    /// The caret's height: the font's ascent plus descent, centred in the row (`e3/interaction.md` §2.2).
    pub text_height: f32,
    pub gutter: Option<Gutter>,
}

impl UnitLayout {
    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    pub fn height(&self) -> f32 {
        self.line_height * self.rows.len() as f32
    }

    /// Whether the caret can stop here: not on a rule (its line is all hidden syntax drawn as a line) and not on a
    /// collapsed line. Vertical motion passes over units without stops.
    pub fn has_stops(&self) -> bool {
        self.shaped.is_some() && self.display.style().kind != LineKind::Rule
    }

    fn x_unwrapped(&self, display: usize) -> f32 {
        self.shaped.as_ref().map_or(0.0, |s| f32::from(s.unwrapped_layout.x_for_index(display)))
    }

    /// Display index `d`'s row: at a wrap point, `Before` keeps it at the end of the earlier row (GPUI's
    /// `position_for_index` always does) and `After` puts it at the start of the next.
    fn row_of(&self, d: usize, assoc: Assoc) -> usize {
        let r = self.rows.partition_point(|row| row.start <= d).saturating_sub(1);
        if r > 0 && self.rows[r].start == d && assoc == Assoc::Before { r - 1 } else { r }
    }

    fn row_end(&self, r: usize) -> (usize, f32) {
        match self.rows.get(r + 1) {
            Some(next) => (next.start, next.x),
            None => {
                let width = self.shaped.as_ref().map_or(0.0, |s| f32::from(s.unwrapped_layout.width));
                (self.display.text.len(), width)
            }
        }
    }

    /// `d`'s x from the column's left on row `r`.
    fn x_on_row(&self, d: usize, r: usize) -> f32 {
        self.inset + self.x_unwrapped(d) - self.rows[r].x
    }

    /// The caret's row box at unit-relative `pos`: the full row, no width.
    pub fn row_box(&self, pos: usize, assoc: Assoc) -> Rect {
        if self.rows.is_empty() {
            return Rect { left: self.inset, top: 0.0, right: self.inset, bottom: 0.0 };
        }
        let d = self.display.to_display(pos, bias_for(assoc));
        let r = self.row_of(d, assoc);
        let x = self.x_on_row(d, r);
        let top = r as f32 * self.line_height;
        Rect { left: x, top, right: x, bottom: top + self.line_height }
    }

    /// The nearest caret stop to `(x, y)` (x from the column, y unit-relative, both clamped into the text): its
    /// unit-relative position and side. Past a row's end it is the row's end with `Before`, so a click right of a
    /// wrapped row stays on it (CM6 `cursor.ts:358`); left of it, the row's start with `After`.
    pub fn hit(&self, x: f32, y: f32) -> (usize, Assoc) {
        match self.hit_display(x, y) {
            Some((d, assoc)) => (self.display.to_source(d, bias_for(assoc)), assoc),
            None => (self.display.to_source(0, Bias::Right), Assoc::After),
        }
    }

    /// The character index an input method asks for at `(x, y)` (`characterIndexForPoint:`): the display index
    /// there mapped to the source with `Bias::Left`, so a point on hidden markers gives the position before them,
    /// whichever side was hit (D13; Zed `input.rs:3132-3135` clips `Bias::Left` the same way). `None` past the
    /// row's text (the whitespace right of a short row is no character, `NSNotFound`), where a click instead
    /// clamps to the row's end.
    pub fn hit_index(&self, x: f32, y: f32) -> Option<usize> {
        self.shaped.as_ref()?;
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(self.rows.len() - 1);
        if x - self.inset + self.rows[r].x > self.row_end(r).1 {
            return None;
        }
        let (d, _) = self.hit_display(x, y)?;
        Some(self.display.to_source(d, Bias::Left))
    }

    /// [`UnitLayout::hit`] in display indices; `None` for a unit that isn't shaped.
    fn hit_display(&self, x: f32, y: f32) -> Option<(usize, Assoc)> {
        let shaped = self.shaped.as_ref()?;
        // GPUI returns `Err(0)` below the last row (`e3/gpui.md` §2 pitfall 2): pick the row here.
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(self.rows.len() - 1);
        let row = self.rows[r];
        let (end, end_x) = self.row_end(r);
        let ux = x - self.inset + row.x;
        let (d, assoc) = if ux <= row.x {
            (row.start, Assoc::After)
        } else if ux >= end_x {
            (end, Assoc::Before)
        } else {
            let mut d = shaped.unwrapped_layout.closest_index_for_x(px(ux)).clamp(row.start, end);
            // GPUI answers the text's end for any x past its last glyph's start, never weighing the glyph's far edge
            // (`line_layout.rs:78-105`), so a point in the left half of the last glyph needs the boundary before it.
            let text = &self.display.text;
            if d == text.len() && d > row.start {
                let prev = text[..d].char_indices().next_back().map_or(row.start, |(i, _)| i).max(row.start);
                if ux - self.x_unwrapped(prev) < self.x_unwrapped(d) - ux {
                    d = prev;
                }
            }
            let d = snap_to_grapheme(text, d, |i| self.x_unwrapped(i), ux);
            // The right half of the glyph before `d` was hit: the position belongs to it (CM6 `cursor.ts:342-358`).
            let assoc = if d == end || (d > row.start && self.x_unwrapped(d) <= ux) { Assoc::Before } else { Assoc::After };
            (d, assoc)
        };
        let assoc = if d == row.start && r > 0 { Assoc::After } else { assoc };
        Some((d, assoc))
    }

    /// The visual row's start (`forward = false`) or end around unit-relative `pos`.
    pub fn row_boundary(&self, pos: usize, assoc: Assoc, forward: bool) -> (usize, Assoc) {
        if self.rows.is_empty() {
            return (pos, assoc);
        }
        let d = self.display.to_display(pos, bias_for(assoc));
        let r = self.row_of(d, assoc);
        let (d, assoc) = if forward { (self.row_end(r).0, Assoc::Before) } else { (self.rows[r].start, Assoc::After) };
        (self.display.to_source(d, bias_for(assoc)), assoc)
    }

    /// Rectangles covering unit-relative `a..b` (unit-relative y), row by row, hugging the text (Typora's look,
    /// `e3/interaction.md` §1.4): a row's piece runs from the range's start (or the row's start) to its end (or the
    /// row's text end); `breaks` (the selection goes on past the unit's line break) adds a stub a space wide. The
    /// start is measured on the row after a wrap point and the end on the row before (CM6 `layer.ts:153-154`);
    /// hidden runs inside add no width.
    pub fn range_rects(&self, a: usize, b: usize, breaks: bool, out: &mut SmallVec<[Rect; 4]>) {
        if self.rows.is_empty() {
            return;
        }
        let d0 = self.display.to_display(a, Bias::Right);
        let d1 = self.display.to_display(b, Bias::Left).max(d0);
        let (r0, r1) = (self.row_of(d0, Assoc::After), self.row_of(d1, Assoc::Before));
        for r in r0..=r1.max(r0) {
            let left = if r == r0 { self.x_on_row(d0, r) } else { self.inset };
            let mut right = if r == r1 { self.x_on_row(d1, r) } else { self.inset + self.row_end(r).1 - self.rows[r].x };
            if r == r1 && breaks {
                right += self.space_width;
            }
            if right > left {
                let top = r as f32 * self.line_height;
                out.push(Rect { left, top, right, bottom: top + self.line_height });
            }
        }
    }

    /// The task checkbox's square, unit-relative: the text's height, centred in the first row, half an indent left
    /// of the text.
    pub fn checkbox_box(&self, indent: f32) -> Rect {
        let size = (self.text_height * 0.75).round();
        let top = ((self.line_height - size) / 2.0).round();
        let right = self.inset - (indent - size).max(0.0) / 2.0;
        Rect { left: right - size, top, right, bottom: top + size }
    }
}

/// `d` moved to the nearer grapheme boundary of `text` by x, if it fell inside a cluster (`e3/layout.md` §5.2 step 5).
fn snap_to_grapheme(text: &str, d: usize, x_of: impl Fn(usize) -> f32, x: f32) -> usize {
    for (i, g) in text.grapheme_indices(true) {
        let end = i + g.len();
        if i == d || end == d {
            return d;
        }
        if i < d && d < end {
            return if (x - x_of(i)).abs() <= (x_of(end) - x).abs() { i } else { end };
        }
    }
    d.min(text.len())
}

/// One unit of a block's plan.
#[derive(Clone, Debug)]
pub struct UnitPlan {
    /// Block-relative, from the first line's start to the last line's end (its terminator excluded).
    pub src: Range<usize>,
    pub term: usize,
    /// Indices of its lines in the plan's line table.
    lines: Range<usize>,
    pub style: LineStyle,
    pub collapsed: bool,
    /// Hash of what the unit's layout depends on in the parse (see [`UnitKey`]).
    content: u64,
    /// Characters that show, for the height estimate of a unit not laid out yet.
    chars: usize,
    /// Where spans reaching into the unit can start (see `InlineDecorations::for_lines`).
    context: usize,
}

/// A block cut into units, from its parse alone: what a keystroke in a long block recomputes, in one sweep over
/// its text, lines and spans, without decorating or shaping anything.
#[derive(Debug)]
pub struct BlockPlan {
    /// The block it was made from: holding it keeps its parse alive, so comparing the parse by address is sound.
    block: TopBlock,
    doc_end: bool,
    /// How soft breaks show: they decide the units, so a mode change replans every block.
    line_breaks: LineBreaks,
    lines: Vec<LineInfo>,
    joins: Vec<bool>,
    pub units: Vec<UnitPlan>,
}

impl BlockPlan {
    fn new(doc: &Text, start: usize, block: &TopBlock, doc_end: bool, line_breaks: LineBreaks) -> BlockPlan {
        let text = doc.slice_to_string(start..start + block.len());
        let mut lines = line_infos(doc, start, block, &text, 0);
        // The document's final line break opens a line of its own (the caret at the end of `"a\n"` is below `a`).
        if doc_end && lines.last().is_some_and(|l| l.term > 0) {
            lines.push(conceal::terminal_line(block.len()));
        }
        let joins = pile_markdown::decoration::soft_breaks(block, &lines, line_breaks);
        let spans = block.spans();
        let mut next_span = 0;
        // Spans already passed that may still reach into later units (a style across a hard break).
        let mut open: Vec<usize> = Vec::new();
        let mut units = Vec::new();
        let mut first = 0;
        for i in 0..lines.len() {
            if joins[i] {
                continue;
            }
            let (a, b) = (&lines[first], &lines[i]);
            let src = a.start..b.end;
            let end = (b.end + b.term).min(text.len());
            let mut h = foldhash::fast::FixedState::with_seed(0).build_hasher();
            text.get(src.start..end).unwrap_or("").hash(&mut h);
            let mut chars = 0;
            let mut collapsed = true;
            for l in &lines[first..=i] {
                (l.style, l.prefix, l.end - l.start, l.term).hash(&mut h);
                chars += text.get(l.start + l.prefix.min(l.end - l.start)..l.end).map_or(0, |t| t.chars().count());
                collapsed &= pile_markdown::decoration::parse_hidden(block, l);
            }
            // Every span touching the unit, relative to its start and clamped to it.
            open.retain(|&j| spans[j].range.end >= src.start);
            while spans.get(next_span).is_some_and(|s| s.range.start < end.max(src.start + 1)) {
                open.push(next_span);
                next_span += 1;
            }
            for s in open.iter().map(|&j| &spans[j]).filter(|s| s.range.end >= src.start) {
                (s.kind, s.range.start.max(src.start) - src.start, s.range.start < src.start, s.range.end.min(end) - src.start).hash(&mut h);
            }
            let context = span_context(block, &lines, first, &text);
            units.push(UnitPlan { src, term: b.term, lines: first..i + 1, style: a.style, collapsed, content: h.finish(), chars, context });
            first = i + 1;
        }
        BlockPlan { block: block.clone(), doc_end, line_breaks, lines, joins, units }
    }

    /// Whether this plan is `block`'s, in a document whose last block it is (`doc_end`) or not, with soft breaks
    /// shown as `line_breaks` says.
    fn is_for(&self, block: &TopBlock, doc_end: bool, line_breaks: LineBreaks) -> bool {
        std::ptr::eq(self.block.data(), block.data())
            && self.block.text_hash() == block.text_hash()
            && self.block.len() == block.len()
            && self.doc_end == doc_end
            && self.line_breaks == line_breaks
    }

    /// The unit holding block-relative `pos`, a position in a terminator counting as its unit's.
    pub fn unit_at(&self, pos: usize) -> usize {
        self.units.partition_point(|u| u.src.start <= pos).saturating_sub(1)
    }
}

/// Where spans reaching into the unit whose first line is `lines[first]` can start (see
/// `InlineDecorations::for_lines`): the start of the innermost node holding the line's text, since inline spans
/// stay inside their leaf and block markers sit on their own line; failing that, the start of the line's run of
/// non-blank lines, since nothing inline crosses a blank line.
fn span_context(block: &TopBlock, lines: &[LineInfo], first: usize, text: &str) -> usize {
    let line = &lines[first];
    let at = line.start + line.prefix.min(line.end - line.start);
    let nodes = block.nodes();
    if let Some(i) = nodes.partition_point(|n| n.range.start <= at).checked_sub(1)
        && nodes[i].range.end > at
    {
        return nodes[i].range.start.min(line.start);
    }
    let blank = |l: &LineInfo| text.get(l.start..l.end).is_none_or(|t| t.trim().is_empty());
    (0..first).rev().take_while(|&j| !blank(&lines[j])).last().map_or(line.start, |j| lines[j].start)
}

/// A unit's place in a block layout.
#[derive(Clone, Debug)]
pub struct Slot {
    pub top: f32,
    pub height: f32,
    /// Its layout, once laid out under the current reveal and width.
    pub unit: Option<Rc<UnitLayout>>,
}

/// One block's layout: where each unit sits, and the laid-out ones' geometry.
#[derive(Clone, Debug)]
pub struct BlockLayout {
    pub plan: Rc<BlockPlan>,
    pub slots: Vec<Slot>,
    pub height: f32,
    /// The code card's vertical extent (block-relative), when the block holds code.
    pub card: Option<Range<f32>>,
    column_width: f32,
}

impl BlockLayout {
    pub fn id(&self) -> BlockId {
        self.plan.block.id()
    }

    /// The unit holding `pos` that the caret can stand in: collapsed units hold no caret, so a position on one goes
    /// to the nearest shown unit before it (or after, at the top).
    fn unit_index(&self, pos: usize) -> usize {
        let i = self.plan.unit_at(pos);
        if !self.plan.units[i].collapsed {
            return i;
        }
        let units = &self.plan.units;
        (0..i).rev().chain(i + 1..units.len()).find(|&j| !units[j].collapsed).unwrap_or(i)
    }

    /// The laid-out unit holding `pos`, with its index.
    fn unit_for(&self, pos: usize) -> Option<(usize, &Rc<UnitLayout>)> {
        let i = self.unit_index(pos);
        self.slots[i].unit.as_ref().map(|u| (i, u))
    }

    fn rel(&self, i: usize, pos: usize) -> usize {
        pos.saturating_sub(self.plan.units[i].src.start)
    }

    /// The units overlapping block-relative y `y0..y1`.
    pub fn units_in(&self, y0: f32, y1: f32) -> Range<usize> {
        let first = self.slots.partition_point(|s| s.top + s.height <= y0);
        let last = self.slots.partition_point(|s| s.top < y1);
        first..last.max(first)
    }

    /// The caret's row box at `pos` on `assoc`'s side, if its unit is laid out.
    pub fn row_box(&self, pos: usize, assoc: Assoc) -> Option<Rect> {
        let (i, unit) = self.unit_for(pos)?;
        Some(unit.row_box(self.rel(i, pos), assoc).offset(0.0, self.slots[i].top))
    }

    /// The caret as painted: the row box narrowed to the text's height, centred in the row.
    pub fn caret_box(&self, pos: usize, assoc: Assoc) -> Option<Rect> {
        let (i, unit) = self.unit_for(pos)?;
        let row = unit.row_box(self.rel(i, pos), assoc).offset(0.0, self.slots[i].top);
        let pad = ((unit.line_height - unit.text_height) / 2.0).max(0.0);
        Some(Rect { top: row.top + pad, bottom: row.bottom - pad, ..row })
    }

    /// The unit a hit at block-relative `y` lands in: the shown unit there, or between units (a code card's
    /// padding) the nearer one. With `scan = Some(forward)` (vertical motion), units without stops (a rule, a
    /// collapsed line) are passed in that direction; `None` when none is left in this block, so the scan goes on
    /// into the next (CM6 `cursor.ts:192-205`).
    pub fn unit_at_y(&self, y: f32, scan: Option<bool>) -> Option<usize> {
        let shown = |i: usize| self.slots[i].height > 0.0 && !self.plan.units[i].collapsed;
        let n = self.slots.len();
        let mut i = self.slots.partition_point(|s| s.top + s.height <= y).min(n.saturating_sub(1));
        if !shown(i) || y < self.slots[i].top {
            let next = (i..n).find(|&j| shown(j));
            let prev = (0..i).rev().find(|&j| shown(j));
            i = match (prev, next) {
                (Some(p), Some(q)) => {
                    let below = y - (self.slots[p].top + self.slots[p].height);
                    if below < self.slots[q].top - y { p } else { q }
                }
                (p, q) => p.or(q).unwrap_or(i),
            };
        }
        let Some(forward) = scan else { return Some(i) };
        let stops = |j: usize| shown(j) && self.slots[j].unit.as_ref().is_none_or(|u| u.has_stops());
        if stops(i) {
            return Some(i);
        }
        if forward { (i + 1..n).find(|&j| stops(j)) } else { (0..i).rev().find(|&j| stops(j)) }
    }

    /// The caret stop nearest `(x, y)` (block-relative) in unit `i`, if that unit is laid out.
    pub fn hit_unit(&self, i: usize, x: f32, y: f32) -> Option<(usize, Assoc)> {
        let unit = self.slots[i].unit.as_ref()?;
        let y = (y - self.slots[i].top).clamp(0.0, (unit.height() - 0.5).max(0.0));
        let (rel, assoc) = unit.hit(x, y);
        Some((self.plan.units[i].src.start + rel, assoc))
    }

    /// The block-relative character index an input method asks for at `(x, y)` in unit `i` (see
    /// [`UnitLayout::hit_index`]), if that unit is laid out and the point is on its text.
    pub fn hit_index(&self, i: usize, x: f32, y: f32) -> Option<usize> {
        let unit = self.slots[i].unit.as_ref()?;
        let y = (y - self.slots[i].top).clamp(0.0, (unit.height() - 0.5).max(0.0));
        Some(self.plan.units[i].src.start + unit.hit_index(x, y)?)
    }

    /// Whether the units `need` asks for are laid out.
    pub fn satisfies(&self, need: &Need) -> bool {
        match need {
            Need::Rows(y) => self.units_in(y.start, y.end).all(|i| self.slots[i].unit.is_some()),
            Need::Pos(pos) => self.slots[self.unit_index(*pos)].unit.is_some(),
        }
    }

    /// The visual row's start (`forward = false`) or end around `pos`, if its unit is laid out.
    pub fn row_boundary(&self, pos: usize, assoc: Assoc, forward: bool) -> Option<(usize, Assoc)> {
        let (i, unit) = self.unit_for(pos)?;
        let (rel, assoc) = unit.row_boundary(self.rel(i, pos), assoc, forward);
        Some((self.plan.units[i].src.start + rel, assoc))
    }

    /// Rectangles covering block-relative `from..to` over the laid-out units, block-relative (see
    /// [`UnitLayout::range_rects`]).
    pub fn range_rects(&self, from: usize, to: usize) -> SmallVec<[Rect; 4]> {
        self.rects(from, to, false)
    }

    /// [`BlockLayout::range_rects`] narrowed to the text's height in each row, as the caret is: where marked
    /// text's underline goes (D13).
    pub fn text_rects(&self, from: usize, to: usize) -> SmallVec<[Rect; 4]> {
        self.rects(from, to, true)
    }

    fn rects(&self, from: usize, to: usize, text_height: bool) -> SmallVec<[Rect; 4]> {
        let mut rects = SmallVec::new();
        let first = self.plan.unit_at(from);
        for (i, plan) in self.plan.units.iter().enumerate().skip(first) {
            if plan.src.start > to {
                break;
            }
            let line_end = plan.src.end + plan.term;
            let Some(unit) = &self.slots[i].unit else { continue };
            if plan.collapsed || from > line_end || (from == line_end && plan.term > 0) {
                continue;
            }
            // A unit without stops (a rule) is selected whole when the range covers its source.
            if !unit.has_stops() {
                if from <= plan.src.start && to >= plan.src.end && from < to {
                    let r = Rect { left: unit.inset, top: 0.0, right: self.column_width, bottom: unit.height() };
                    rects.push(r.offset(0.0, self.slots[i].top));
                }
                continue;
            }
            let a = from.max(plan.src.start) - plan.src.start;
            let b = to.min(plan.src.end) - plan.src.start;
            let breaks = to > plan.src.end && plan.term > 0;
            let mut unit_rects = SmallVec::new();
            unit.range_rects(a, b, breaks, &mut unit_rects);
            let pad = if text_height { ((unit.line_height - unit.text_height) / 2.0).max(0.0) } else { 0.0 };
            rects.extend(unit_rects.into_iter().map(|r| Rect { top: r.top + pad, bottom: r.bottom - pad, ..r }.offset(0.0, self.slots[i].top)));
        }
        rects
    }

    /// The laid-out units with their tops.
    pub fn laid_units(&self) -> impl Iterator<Item = (f32, &Rc<UnitLayout>)> + '_ {
        self.slots.iter().filter_map(|s| s.unit.as_ref().map(|u| (s.top, u)))
    }

    /// The task checkboxes of the laid-out units: block-relative source of the box, its state, its square.
    pub fn checkboxes(&self, indent: f32) -> impl Iterator<Item = (Range<usize>, bool, Rect)> + '_ {
        self.plan.units.iter().zip(&self.slots).filter_map(move |(plan, slot)| {
            let unit = slot.unit.as_ref()?;
            match &unit.gutter {
                Some(Gutter::Checkbox { checked, src }) => {
                    let start = plan.src.start;
                    Some((start + src.start..start + src.end, *checked, unit.checkbox_box(indent).offset(0.0, slot.top)))
                }
                _ => None,
            }
        })
    }
}

/// What a layout is made with.
pub struct Measure<'a> {
    pub style: &'a EditorStyle,
    pub text_system: &'a WindowTextSystem,
    /// The text column's width; lines wrap at it less their inset.
    pub width: f32,
    pub epoch: u64,
    /// For the heights of units not laid out yet, and how soft breaks show (`oracle.line_breaks`).
    pub oracle: &'a HeightOracle,
}

/// Which of a block's units to lay out now.
#[derive(Clone, Debug)]
pub enum Need {
    /// The units overlapping block-relative y `y0..y1`.
    Rows(Range<f32>),
    /// The unit holding block-relative position `pos`.
    Pos(usize),
}

/// A block's cached layout and what it was made under.
struct Entry {
    layout: Rc<BlockLayout>,
    reveal: SmallVec<[(usize, usize); 2]>,
    fences: bool,
    width_bits: u32,
    epoch: u64,
    used: u64,
}

/// Layouts of recently used blocks by id, and shaped units by content. Units hold `Arc`ed shaped lines, so a unit
/// scrolled off for more than GPUI's two-frame line cache keeps its shape (`e3/gpui.md` §2).
#[derive(Default)]
pub struct LayoutCache {
    blocks: HashMap<BlockId, Entry>,
    units: HashMap<UnitKey, (Rc<UnitLayout>, u64)>,
    frame: u64,
    /// Units shaped since the cache was made, for tests and the bench that check what a change relayouts.
    shaped: u64,
}

/// Frames an unused layout survives.
const KEEP_FRAMES: u64 = 120;
/// Passes of laying out and re-measuring a y range of a block: laid-out units change height, which moves the
/// units the range covers.
const NEED_PASSES: usize = 3;

impl LayoutCache {
    /// `block`'s layout (starting at `start` in `doc`, the document's last block when `doc_end`) under `reveal`,
    /// with the units `need` asks for laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn layout(&mut self, doc: &Text, start: usize, block: &TopBlock, doc_end: bool, reveal: &Reveal, m: &Measure, need: Need) -> Rc<BlockLayout> {
        let end = start + block.len();
        let reveal_in: SmallVec<[(usize, usize); 2]> =
            reveal.spans().iter().filter(|r| r.start >= start && r.end <= end).map(|r| (r.start - start, r.end - start)).collect();
        let fences = reveal.shows_fences(block.id());
        let width_bits = m.width.to_bits();
        let frame = self.frame;
        let fresh = self.blocks.get(&block.id()).is_some_and(|e| {
            e.layout.plan.is_for(block, doc_end, m.oracle.line_breaks)
                && e.reveal == reveal_in
                && e.fences == fences
                && e.width_bits == width_bits
                && e.epoch == m.epoch
        });
        if !fresh {
            let old = self.blocks.remove(&block.id());
            let plan = match &old {
                Some(e) if e.layout.plan.is_for(block, doc_end, m.oracle.line_breaks) => e.layout.plan.clone(),
                _ => Rc::new(BlockPlan::new(doc, start, block, doc_end, m.oracle.line_breaks)),
            };
            let layout = self.relayout(plan, old.as_ref().map(|e| &*e.layout), &reveal_in, fences, m);
            self.blocks.insert(block.id(), Entry { layout: Rc::new(layout), reveal: reveal_in.clone(), fences, width_bits, epoch: m.epoch, used: frame });
        }
        for _ in 0..NEED_PASSES {
            let entry = self.blocks.get_mut(&block.id()).expect("inserted above");
            entry.used = frame;
            let layout = entry.layout.clone();
            let wanted = match &need {
                Need::Rows(y) => layout.units_in(y.start, y.end),
                Need::Pos(pos) => {
                    let i = layout.unit_index(*pos);
                    i..i + 1
                }
            };
            let missing: Vec<usize> = wanted.filter(|&i| layout.slots[i].unit.is_none()).collect();
            if missing.is_empty() {
                return layout;
            }
            let mut next = (*layout).clone();
            for i in missing {
                let key = unit_key(&next.plan, i, &reveal_in, fences, m);
                let unit = match self.units.get_mut(&key) {
                    Some((unit, used)) => {
                        *used = frame;
                        unit.clone()
                    }
                    None => {
                        self.shaped += 1;
                        let unit = Rc::new(lay_out_unit(key.clone(), doc, start, block, &next.plan, i, reveal, m));
                        self.units.insert(key, (unit.clone(), frame));
                        unit
                    }
                };
                next.slots[i].height = unit.height();
                next.slots[i].unit = Some(unit);
            }
            place(&mut next, m);
            self.blocks.get_mut(&block.id()).expect("inserted above").layout = Rc::new(next);
        }
        self.blocks[&block.id()].layout.clone()
    }

    /// A layout of `plan` under the current reveal and width, keeping from `old` (an earlier layout of the same
    /// block) the heights of the units that didn't change and the laid-out units still valid: matched from both
    /// ends, so an edit in the middle of a long list keeps every other item's height (CM6's height-map splice,
    /// `e3/layout.md` §3.3).
    fn relayout(&mut self, plan: Rc<BlockPlan>, old: Option<&BlockLayout>, reveal: &[(usize, usize)], fences: bool, m: &Measure) -> BlockLayout {
        let n = plan.units.len();
        let mut slots: Vec<Option<Slot>> = vec![None; n];
        if let Some(old) = old {
            let same = |i: usize, j: usize| plan.units[i].content == old.plan.units[j].content;
            let (on, mut head) = (old.slots.len(), 0);
            while head < n && head < on && same(head, head) {
                slots[head] = Some(old.slots[head].clone());
                head += 1;
            }
            let mut tail = 0;
            while tail < n - head && tail < on - head && same(n - 1 - tail, on - 1 - tail) {
                slots[n - 1 - tail] = Some(old.slots[on - 1 - tail].clone());
                tail += 1;
            }
        }
        let slots = slots
            .into_iter()
            .enumerate()
            .map(|(i, kept)| {
                // A kept unit keeps its height; it stays laid out only if nothing it depends on moved. Others
                // take a shaped unit of the same content if there is one, else an estimate.
                if let Some(kept) = kept {
                    let unit = kept.unit.filter(|u| u.key == unit_key(&plan, i, reveal, fences, m));
                    return Slot { top: 0.0, height: unit.as_ref().map_or(kept.height, |u| u.height()), unit };
                }
                let unit = self.units.get(&unit_key(&plan, i, reveal, fences, m)).map(|(u, _)| u.clone());
                let height = unit.as_ref().map_or_else(|| estimate(&plan.units[i], m), |u| u.height());
                Slot { top: 0.0, height, unit }
            })
            .collect();
        let mut layout = BlockLayout { plan, slots, height: 0.0, card: None, column_width: m.width };
        place(&mut layout, m);
        layout
    }

    /// Ends a frame: layouts unused for a while go.
    pub fn finish_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.blocks.retain(|_, e| frame - e.used <= KEEP_FRAMES);
        self.units.retain(|_, (_, used)| frame - *used <= KEEP_FRAMES);
    }

    pub fn clear(&mut self) {
        self.blocks.clear();
        self.units.clear();
    }

    /// Units shaped since the cache was made.
    pub fn shaped_units(&self) -> u64 {
        self.shaped
    }
}

/// The key unit `i` of `plan` lays out by.
fn unit_key(plan: &BlockPlan, i: usize, reveal: &[(usize, usize)], fences: bool, m: &Measure) -> UnitKey {
    let u = &plan.units[i];
    let end = u.src.end + u.term;
    UnitKey {
        content: u.content,
        // Every revealed span touching the unit, clamped to it: a span can run across units (a hard break inside
        // `**…**`), and its markers show in each.
        reveal: reveal
            .iter()
            .filter(|r| r.0 <= end && r.1 >= u.src.start)
            .map(|r| (r.0.max(u.src.start) - u.src.start, r.1.min(end) - u.src.start))
            .collect(),
        fences: fences && matches!(u.style.kind, LineKind::Code { fenced: true }),
        width_bits: m.width.to_bits(),
        epoch: m.epoch,
    }
}

/// A unit's height before it is laid out: rows of its characters at the oracle's width (`e3/layout.md` §3.4).
fn estimate(u: &UnitPlan, m: &Measure) -> f32 {
    if u.collapsed {
        return 0.0;
    }
    let metrics = m.oracle.metrics(u.style.kind);
    let width = (m.width - f32::from(m.style.inset(u.style))).max(metrics.char_width);
    (u.chars as f32 * metrics.char_width / width).ceil().max(1.0) * f32::from(m.style.line_height(u.style.kind))
}

/// Stacks the slots: tops, the block's height and the code card, whose padding goes above its first code unit and
/// below its last (D9: blocks own their spacing).
fn place(layout: &mut BlockLayout, m: &Measure) {
    let pad = f32::from(m.style.code_padding) / 2.0;
    let mut y = 0.0;
    let mut card: Option<Range<f32>> = None;
    let mut prev_code = false;
    for (slot, plan) in layout.slots.iter_mut().zip(&layout.plan.units) {
        let code = matches!(plan.style.kind, LineKind::Code { .. });
        if prev_code && !code {
            y += pad;
        }
        if code && card.is_none() {
            y += pad;
            card = Some(y - pad..y);
        }
        slot.top = y;
        y += slot.height;
        if code && let Some(card) = card.as_mut() {
            card.end = y + pad;
        }
        prev_code = code;
    }
    if prev_code {
        y += pad;
    }
    layout.height = y;
    layout.card = card;
}

/// Decorates and shapes unit `i` of `plan` (in `block`, starting at `start` in `doc`).
#[allow(clippy::too_many_arguments)]
fn lay_out_unit(key: UnitKey, doc: &Text, start: usize, block: &TopBlock, plan: &BlockPlan, i: usize, reveal: &Reveal, m: &Measure) -> UnitLayout {
    let u = &plan.units[i];
    let lines = &plan.lines[u.lines.clone()];
    let range = u.src.start..(u.src.end + u.term).min(block.len());
    let inline = InlineDecorations::for_lines(doc, start, block, reveal, lines, u.context);
    let text = doc.slice_to_string(start + range.start..start + range.end);
    let display = DisplayUnit::new(conceal::display_lines(&text, range.start, block, lines, &inline, &plan.joins[u.lines.clone()]));
    let gutter = (!u.collapsed).then(|| gutter(&display, block, &text, range.start, m)).flatten();
    let display = display.rebase(u.src.start);
    let gutter = gutter.map(|g| match g {
        Gutter::Checkbox { checked, src } => Gutter::Checkbox { checked, src: src.start - u.src.start..src.end - u.src.start },
        marker => marker,
    });
    let style = m.style;
    let kind = u.style.kind;
    let is_code = matches!(kind, LineKind::Code { .. });
    let size = style.font_size(kind);
    let line_height: f32 = style.line_height(kind).into();
    let inset: f32 = style.inset(u.style).into();
    let right_pad: f32 = if is_code { style.code_padding.into() } else { 0.0 };
    let wrap = (m.width - inset - right_pad).max(f32::from(size));
    let font_id = m.text_system.resolve_font(&style.base_font(kind));
    let space_width = m.text_system.advance(font_id, size, ' ').map_or(f32::from(size) / 4.0, |s| s.width.into());
    let (shaped, rows) = if display.collapsed() {
        (None, SmallVec::new())
    } else {
        let runs: Vec<TextRun> = conceal::flatten(&display.marks, display.text.len())
            .into_iter()
            .filter(|(r, _)| !r.is_empty())
            .map(|(r, styles)| style.text_run(u.style, &styles, r.len()))
            .collect();
        let shaped = m
            .text_system
            .shape_text(SharedString::from(display.text.clone()), size, &runs, Some(px(wrap)), None)
            .ok()
            .and_then(|mut lines| (!lines.is_empty()).then(|| Rc::new(lines.swap_remove(0))))
            .unwrap_or_default();
        let rows = rows_of(&shaped);
        (Some(shaped), rows)
    };
    let text_height = shaped
        .as_ref()
        .map(|s| f32::from(s.ascent() + s.descent()))
        .filter(|h| *h > 0.0)
        .unwrap_or(f32::from(size) * 1.2)
        .min(line_height);
    UnitLayout { key, display, shaped, rows, line_height, inset, space_width, text_height, gutter }
}

/// The rows of a shaped unit from its wrap boundaries.
fn rows_of(shaped: &WrappedLine) -> SmallVec<[Row; 2]> {
    let mut rows = SmallVec::new();
    rows.push(Row { start: 0, x: 0.0 });
    for b in shaped.wrap_boundaries() {
        let glyph = &shaped.unwrapped_layout.runs[b.run_ix].glyphs[b.glyph_ix];
        rows.push(Row { start: glyph.index, x: glyph.position.x.into() });
    }
    rows
}

/// The gutter of a list item's first line: its checkbox for a task, else its bullet (by depth, as Typora's `•`,
/// `◦`, `▪`) or its number as written. `text` is the unit's source from block offset `base`; positions are still
/// block-relative here.
fn gutter(display: &DisplayUnit, block: &TopBlock, text: &str, base: usize, m: &Measure) -> Option<Gutter> {
    let first = &display.lines[0];
    let LineKind::Item { ordered, first: true, .. } = first.style.kind else { return None };
    if let Some((_, src, InlineWidget::Checkbox { checked })) = display.widgets().next() {
        return Some(Gutter::Checkbox { checked, src });
    }
    let prefix_end = first.src.start + first.map.hidden().first().map_or(0, |r| r.end);
    let label: String = if ordered {
        let spans = block.spans();
        let from = spans.partition_point(|s| s.range.start < first.src.start);
        let bullet = spans[from..]
            .iter()
            .take_while(|s| s.range.start < prefix_end)
            .filter(|s| s.kind == SpanKind::Marker(MarkerKind::ListBullet) && s.range.end <= prefix_end)
            .last()?;
        text.get(bullet.range.start - base..bullet.range.end - base)?.trim().to_string()
    } else {
        ["•", "◦", "▪"][usize::from(first.style.list_depth.saturating_sub(1)) % 3].to_string()
    };
    let style = m.style;
    let run = TextRun { len: label.len(), font: style.base_font(LineKind::Paragraph), color: style.list_marker, ..TextRun::default() };
    Some(Gutter::Marker(Box::new(m.text_system.shape_line(label.into(), style.body_size, &[run], None))))
}
