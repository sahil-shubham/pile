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
//!   items is never shaped whole. Formulas and images are asked of their caches only for the units laid out: the
//!   rest show what they showed last, or an estimate (I10).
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
use std::sync::Arc;

use gpui::{Hsla, SharedString, ShapedLine, TextAlign, TextRun, WindowTextSystem, WrappedLine, px};
use pile_markdown::commands::table::{Align, delimiter_info, split_cells};
use pile_markdown::decoration::{InlineDecorations, InlineWidget, LineInfo, LineKind, LineStyle, hidden_prefix, line_infos, line_marker};
use pile_markdown::reveal::Reveal;
use pile_markdown::syntax::{BlockId, BlockKind, MarkerKind, SpanKind, TopBlock};
use pile_markdown::{Assoc, LineBreaks, Text, ViewMode};
use smallvec::SmallVec;
use unicode_segmentation::UnicodeSegmentation;

use crate::atom::{self, AtomArt, FormulaState, MathRef, PlacedAtom, Spaces};
use crate::conceal::{self, Bias, DisplayLine, DisplayUnit, Extra};
use crate::figure::{self, Figure, ImageRef};
use crate::heights::HeightOracle;
use crate::highlight::{CodeClass, CodeSpans};
use crate::math::{Formula, MathSlot};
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

/// The caret as painted at a position (`e7/caret.md`): the bar's box and the cell a block caret covers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CaretBox {
    /// Zero wide at the caret's x, the line's text height (its font's ascent plus descent) centred in the row.
    pub rect: Rect,
    /// The line's text size: a bar that scales with the text is as much wider than the style's width as this is
    /// bigger than the body's.
    pub size: f32,
    /// A block caret's width: the next shown grapheme's advance on the caret's row, or, where none follows (a
    /// line's end, an empty line, a wrap point on its `Before` side), one `0`'s advance in the line's font.
    pub cell: f32,
    /// That grapheme's glyphs, x from the caret's, for the block to draw in the page's colour.
    pub glyphs: SmallVec<[CellGlyph; 1]>,
    /// The row's baseline, y in `rect`'s space.
    pub baseline: f32,
}

impl CaretBox {
    pub fn offset(self, dx: f32, dy: f32) -> CaretBox {
        CaretBox { rect: self.rect.offset(dx, dy), baseline: self.baseline + dy, ..self }
    }
}

/// One glyph of the grapheme under a block caret, as shaped: by the line, or alone when the line shaped it inside
/// a ligature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellGlyph {
    pub font: gpui::FontId,
    pub id: gpui::GlyphId,
    /// From the caret's x.
    pub x: f32,
    /// From the baseline, as the shaper placed it (a combining mark's stacking): GPUI's `paint_line` adds it too.
    pub y: f32,
    pub emoji: bool,
}

impl CellGlyph {
    /// `g` of a run in `font`, x taken from `x0`.
    fn of(font: gpui::FontId, g: &gpui::ShapedGlyph, x0: f32) -> CellGlyph {
        CellGlyph { font, id: g.id, x: f32::from(g.position.x) - x0, y: f32::from(g.position.y), emoji: g.is_emoji }
    }
}

/// The font of the cluster holding display index `d`: the run of the last glyph starting at or before it.
fn cluster_font(line: &gpui::LineLayout, d: usize) -> Option<gpui::FontId> {
    let glyphs = line.runs.iter().flat_map(|run| run.glyphs.iter().map(move |g| (g.index, run.font_id)));
    glyphs.filter(|(i, _)| *i <= d).max_by_key(|(i, _)| *i).map(|(_, font)| font)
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
    /// An ordered list's number as written, shaped.
    Marker(Box<ShapedLine>),
    /// A bullet, drawn at [`EditorStyle::bullet_size`] rather than as the font's glyph (whose size varies by font,
    /// Iosevka's being a third of the x-height); `x_height` is the item's font's, which the bullet centres on.
    Bullet { shape: BulletShape, x_height: f32 },
    /// A task's checkbox; `src` is its `[ ]` / `[x]`, unit-relative.
    Checkbox { checked: bool, src: Range<usize> },
}

/// A bullet's shape by nesting depth, as Typora's `•`, `◦`, `▪`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulletShape {
    Disc,
    Circle,
    Square,
}

impl BulletShape {
    /// The shape at list depth `depth` (1 for a top-level item), cycling past the third level.
    pub fn at_depth(depth: u8) -> BulletShape {
        [BulletShape::Disc, BulletShape::Circle, BulletShape::Square][usize::from(depth.saturating_sub(1)) % 3]
    }

    /// The glyph the shape stands for, for tests and text dumps.
    pub fn glyph(self) -> &'static str {
        match self {
            BulletShape::Disc => "•",
            BulletShape::Circle => "◦",
            BulletShape::Square => "▪",
        }
    }
}

/// What a unit's layout is cached by: its content (text, line styles and prefixes, the spans starting in it, all
/// relative to its start), the revealed spans in it, whether its fences show, whether it is collapsed, whether it
/// shows as source, the host's text colours over it, the width and the style epoch. Two units equal in all of these
/// lay out the same wherever they are.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct UnitKey {
    content: u64,
    reveal: SmallVec<[(usize, usize); 1]>,
    fences: bool,
    /// A folded frontmatter's line has the content of the same line open (D26).
    collapsed: bool,
    source: bool,
    host: SmallVec<[HostText; 1]>,
    width_bits: u32,
    epoch: u64,
    /// A table row in the grid: the hash of the table geometry it was laid out under (column x and widths in whole
    /// pixels, alignments) and whether it is the header (`e6/tables.md` §4.1). 0 for every other unit.
    grid: u64,
    /// Code classes over the unit, unit-relative (D17).
    code: SmallVec<[(usize, usize, CodeClass); 4]>,
    /// The formulas touching the unit: their place (unit-relative start) and what they show (`atom.rs`).
    math: SmallVec<[(usize, MathKey); 1]>,
    /// The digits of the line-number gutter (0 without one).
    numbers: u8,
}

/// What a layout shows of a formula (`FormulaState::key`): revealed, which render, failing.
type MathKey = (bool, usize, bool);

/// A host mark's text colour over `from..to`, the colour as bits so a key can hash it.
type HostText = (usize, usize, [u32; 4]);

fn colour_bits(c: Hsla) -> [u32; 4] {
    [c.h.to_bits(), c.s.to_bits(), c.l.to_bits(), c.a.to_bits()]
}

fn colour_of(bits: [u32; 4]) -> Hsla {
    let [h, s, l, a] = bits.map(f32::from_bits);
    Hsla { h, s, l, a }
}

/// What a page shows instead of its text, the same length in bytes at every char boundary, applied where a unit is
/// shaped (private mode, D25). Styling comes from the real text's parse, and every byte offset stays the real one.
pub type DisplayTransform = Rc<dyn Fn(&str) -> String>;

/// A table row's place in its grid's viewport when a query runs: the table's horizontal scroll and the viewport's
/// width (`e6/tables.md` §4.6). The cached layouts hold no scroll; the block layout passes it in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pan {
    pub scroll: f32,
    pub view: f32,
}

impl Pan {
    const NONE: Pan = Pan { scroll: 0.0, view: f32::INFINITY };
}

/// One unit, shaped. Positions are relative to the unit's start, y to its top.
#[derive(Debug)]
pub struct UnitLayout {
    key: UnitKey,
    pub display: DisplayUnit,
    /// `None` when the unit is collapsed (parse-only hidden syntax): no rows, no height. A table row in the grid
    /// shapes per cell instead, in [`UnitLayout::row`].
    pub shaped: Option<Rc<WrappedLine>>,
    rows: SmallVec<[Row; 2]>,
    /// Rows its height holds however few its text takes: the rows a display formula's source hidden in it takes
    /// shown, so the caret entering the formula moves nothing (I4).
    min_rows: usize,
    pub line_height: f32,
    /// The text's left edge from the column's (a cell's: from the table's left edge, before scrolling).
    pub inset: f32,
    /// A space's advance in the unit's font: the stub a selected line break paints (Typora's look).
    pub space_width: f32,
    /// A `0`'s advance in the unit's font (CSS's `ch`): a block caret's width where no character follows it.
    pub cell_width: f32,
    /// The caret's height: the font's ascent plus descent, centred in the row (`e3/interaction.md` §2.2).
    pub text_height: f32,
    /// The text's ascent and descent: the shaped line's, or the font's where nothing is shaped (an empty line, a
    /// list item with no text yet), so its baseline and the bullet centred on it sit where its first letter will.
    ascent: f32,
    descent: f32,
    pub gutter: Option<Gutter>,
    /// How each visual row sits in `align_width` (a table cell's column alignment); `Left` everywhere else.
    pub align: TextAlign,
    pub align_width: f32,
    /// A table row shown as the grid's cells (D17).
    pub row: Option<Box<RowCells>>,
    /// The atoms in the text (`atom.rs`): formulas, scripts, a `<br>`'s room.
    pub atoms: SmallVec<[PlacedAtom; 1]>,
    /// The unit's line number in its code block, and the gutter's width left of the text that holds it.
    pub number: Option<u32>,
    pub number_gutter: f32,
    /// Why revealed formulas in it don't render: each one's display range and the error, shown while the caret is
    /// in it (row 91).
    pub errors: SmallVec<[(Range<usize>, SharedString); 1]>,
    /// The colours the text was shaped with: (display range, colour) per run, in order (tests read them).
    #[cfg(test)]
    text_colours: Vec<(Range<usize>, Hsla)>,
    /// The display ranges the text was shaped struck through, per run (tests read them).
    #[cfg(test)]
    text_struck: Vec<Range<usize>>,
}

/// A table row in the grid (`e6/tables.md` §4.1): one shaped unit per cell, placed at its column's x. Cells past
/// the header's count aren't laid out (GFM drops them); a short row's missing cells are painted empty and hold no
/// caret stop.
#[derive(Debug)]
pub struct RowCells {
    pub cells: SmallVec<[CellLayout; 8]>,
    /// The tallest cell's rows, the padding above and below, and the rule under the row.
    pub height: f32,
    /// The cell padding above the text.
    pub pad_y: f32,
    pub header: bool,
}

/// One cell of a [`RowCells`]: its content's source (unit-relative, the segment between pipes trimmed) shaped as a
/// unit of its own with its own conceal map, placed at its column's left edge `x` (table coordinates). The cell's
/// unit is inset from that edge by the rule and the padding, and shared by every row whose cell has the same
/// content at the same width, so a column that changes width reshapes that column only.
#[derive(Debug)]
pub struct CellLayout {
    pub content: Range<usize>,
    pub x: f32,
    pub unit: Rc<UnitLayout>,
}

impl RowCells {
    /// The cell a unit-relative `pos` belongs to and `pos` clipped into it (`e6/tables.md` §4.2): in a cell's
    /// content it stays; in a gap (prefix, pipes, padding) `Before` takes the previous cell's end and `After` the
    /// next cell's start; past the last shown cell, the last cell's end.
    pub fn cell_for(&self, pos: usize, assoc: Assoc) -> (usize, usize) {
        let cells = &self.cells;
        if let Some(i) = cells.iter().position(|c| c.content.start <= pos && pos <= c.content.end) {
            return (i, pos);
        }
        let k = cells.partition_point(|c| c.content.start <= pos);
        match k {
            0 => (0, cells[0].content.start),
            k if k == cells.len() => (k - 1, cells[k - 1].content.end),
            k => match assoc {
                Assoc::Before => (k - 1, cells[k - 1].content.end),
                Assoc::After => (k, cells[k].content.start),
            },
        }
    }

    /// The cell under table x `tx` (a rule goes to the nearer cell), and the cell-relative x to hit it at: past the
    /// shown cells (a short row's missing ones), the last cell's end.
    fn cell_at_x(&self, tx: f32) -> (usize, f32) {
        let cells = &self.cells;
        let last = cells.len() - 1;
        for (i, c) in cells.iter().enumerate() {
            let right = c.x + c.unit.inset + c.unit.align_width;
            let next_left = cells.get(i + 1).map_or(f32::INFINITY, |n| n.x + n.unit.inset);
            if tx < (right + next_left) / 2.0 {
                return (i, tx - c.x);
            }
        }
        (last, f32::INFINITY)
    }

    fn rows(&self) -> usize {
        self.cells.iter().map(|c| c.unit.rows()).max().unwrap_or(1).max(1)
    }
}

impl UnitLayout {
    /// The colours the text was shaped with (see the field).
    #[cfg(test)]
    pub(crate) fn text_colours(&self) -> &[(Range<usize>, Hsla)] {
        &self.text_colours
    }

    /// The display ranges shaped struck through (see the field).
    #[cfg(test)]
    pub(crate) fn text_struck(&self) -> &[Range<usize>] {
        &self.text_struck
    }

    pub fn rows(&self) -> usize {
        match &self.row {
            Some(row) => row.rows(),
            None => self.rows.len(),
        }
    }

    /// The text as shaped: the display text, or what the display transform made of it. `None` for a grid row,
    /// whose cells are shaped one by one.
    pub fn shown_text(&self) -> Option<&str> {
        self.shaped.as_ref().map(|s| s.text.as_ref())
    }

    /// The row at unit-relative `y` (clamped into the unit): its first caret stop, unit-relative, and its top.
    /// `None` for a unit with no rows. A grid row answers for its first cell.
    pub fn row_at(&self, y: f32) -> Option<(usize, f32)> {
        if let Some(row) = &self.row {
            let (pos, top) = row.cells[0].unit.row_at(y - row.pad_y)?;
            return Some((pos, top + row.pad_y));
        }
        let last = self.rows.len().checked_sub(1)?;
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(last);
        Some((self.display.to_source(self.rows[r].start, Bias::Right), r as f32 * self.line_height))
    }

    pub fn height(&self) -> f32 {
        match &self.row {
            Some(row) => row.height,
            None => self.line_height * self.rows.len().max(self.min_rows) as f32,
        }
    }

    /// Whether the caret can stop here: not on a rule (its line is all hidden syntax drawn as a line) and not on a
    /// collapsed line. Vertical motion passes over units without stops.
    pub fn has_stops(&self) -> bool {
        self.row.is_some() || (self.shaped.is_some() && self.display.style().kind != LineKind::Rule)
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

    /// Row `r`'s offset from the text's left edge under the alignment: GPUI's own paint formula
    /// (`text_system/line.rs` `aligned_origin_x`, the row's width including trailing space at a wrap), so the caret
    /// and the glyphs agree (`e6/tables.md` §4.5).
    fn align_off(&self, r: usize) -> f32 {
        let width = || self.row_end(r).1 - self.rows[r].x;
        match self.align {
            TextAlign::Left => 0.0,
            TextAlign::Center => (self.align_width - width()) / 2.0,
            TextAlign::Right => self.align_width - width(),
        }
    }

    /// `d`'s x from the column's left on row `r`.
    fn x_on_row(&self, d: usize, r: usize) -> f32 {
        self.inset + self.align_off(r) + self.x_unwrapped(d) - self.rows[r].x
    }

    /// The caret's row box at unit-relative `pos`: the full row, no width. A grid row's is in its cell, clipped
    /// out of the gaps between cells, with the table scrolled by `pan`.
    pub fn row_box(&self, pos: usize, assoc: Assoc, pan: Pan) -> Rect {
        if let Some(row) = &self.row {
            let (c, pos) = row.cell_for(pos, assoc);
            let cell = &row.cells[c];
            return cell.unit.row_box(pos, assoc, Pan::NONE).offset(self.inset + cell.x - pan.scroll, row.pad_y);
        }
        if self.rows.is_empty() {
            return Rect { left: self.inset, top: 0.0, right: self.inset, bottom: 0.0 };
        }
        let d = self.display.to_display(pos, bias_for(assoc));
        let r = self.row_of(d, assoc);
        let x = self.x_on_row(d, r);
        let top = r as f32 * self.line_height;
        Rect { left: x, top, right: x, bottom: top + self.line_height }
    }

    /// The caret at unit-relative `pos` as painted (`e7/caret.md`): the row box narrowed to the text's height and
    /// centred in the row, and the cell a block caret covers. A grid row's is its cell's. `ts` shapes a grapheme
    /// alone when the line shaped it inside a larger cluster (a ligature).
    pub fn caret(&self, pos: usize, assoc: Assoc, pan: Pan, ts: &WindowTextSystem) -> CaretBox {
        if let Some(row) = &self.row {
            let (c, pos) = row.cell_for(pos, assoc);
            let cell = &row.cells[c];
            return cell.unit.caret(pos, assoc, Pan::NONE, ts).offset(self.inset + cell.x - pan.scroll, row.pad_y);
        }
        let row = self.row_box(pos, assoc, pan);
        let pad = ((self.line_height - self.text_height) / 2.0).max(0.0);
        let rect = Rect { top: row.top + pad, bottom: row.bottom - pad, ..row };
        let mut caret = CaretBox { rect, size: self.text_height, cell: self.cell_width, glyphs: SmallVec::new(), baseline: rect.bottom };
        let Some(shaped) = self.shaped.as_ref().filter(|_| !self.rows.is_empty()) else { return caret };
        let line = &shaped.unwrapped_layout;
        caret.size = f32::from(line.font_size);
        // GPUI's own baseline (`text_system/line.rs` `paint_line`), so glyphs drawn on the block sit on the line's.
        caret.baseline = row.top + (self.line_height - f32::from(line.ascent + line.descent)) / 2.0 + f32::from(line.ascent);
        let d = self.display.to_display(pos, bias_for(assoc));
        let r = self.row_of(d, assoc);
        // The grapheme after the caret, if it's on the caret's row: at a wrap point on its `Before` side the next
        // one starts the next row, so the caret is at its row's end.
        let Some(next) = shaped.text.get(d..).and_then(|rest| rest.graphemes(true).next()).map(|g| d + g.len()) else { return caret };
        if d >= self.row_end(r).0 {
            return caret;
        }
        let starts = |i: usize| line.runs.iter().any(|run| run.glyphs.iter().any(|g| g.index == i));
        if starts(d) && (next >= shaped.text.len() || starts(next)) {
            // The grapheme is its own cluster: its advance and its glyphs as the line shaped them.
            let x = self.x_unwrapped(d);
            let width = self.x_unwrapped(next) - x;
            if width > 0.0 {
                caret.cell = width;
                for run in &line.runs {
                    for g in run.glyphs.iter().filter(|g| (d..next).contains(&g.index)) {
                        caret.glyphs.push(CellGlyph::of(run.font_id, g, x));
                    }
                }
            }
            return caret;
        }
        // Inside a cluster (`ffi`, a coding ligature): its inner boundaries share one x, so the grapheme takes its
        // own advance, shaped alone in the cluster's font (GPUI's line layout cache keeps it from frame to frame).
        let Some(font) = cluster_font(line, d).and_then(|id| ts.get_font_for_id(id)) else { return caret };
        let text = &shaped.text[d..next];
        let alone = ts.shape_line(SharedString::from(text.to_string()), line.font_size, &[TextRun { len: text.len(), font, ..TextRun::default() }], None);
        if f32::from(alone.width) > 0.0 {
            caret.cell = f32::from(alone.width);
            for run in &alone.runs {
                caret.glyphs.extend(run.glyphs.iter().map(|g| CellGlyph::of(run.font_id, g, 0.0)));
            }
        }
        caret
    }

    /// A grid row's cell under column x `x` and the cell-local point to hit it at (`e6/tables.md` §4.5): left of
    /// the table, its first cell; right of its viewport, its last (⌘←/⌘→ go to the row's first and last cell, as
    /// Typora's do); y clamped into the cell's text.
    fn cell_hit(&self, row: &RowCells, x: f32, y: f32, pan: Pan) -> (usize, f32, f32) {
        let (c, tx) = if x < self.inset {
            (0, f32::NEG_INFINITY)
        } else if x >= self.inset + pan.view {
            (row.cells.len() - 1, f32::INFINITY)
        } else {
            row.cell_at_x(x - self.inset + pan.scroll)
        };
        let cell = &row.cells[c].unit;
        (c, tx, (y - row.pad_y).clamp(0.0, (cell.height() - 0.5).max(0.0)))
    }

    /// The nearest caret stop to `(x, y)` (x from the column, y unit-relative, both clamped into the text): its
    /// unit-relative position and side. Past a row's end it is the row's end with `Before`, so a click right of a
    /// wrapped row stays on it (CM6 `cursor.ts:358`); left of it, the row's start with `After`.
    pub fn hit(&self, x: f32, y: f32, pan: Pan) -> (usize, Assoc) {
        if let Some(row) = &self.row {
            let (c, tx, y) = self.cell_hit(row, x, y, pan);
            return row.cells[c].unit.hit(tx, y, Pan::NONE);
        }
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
    pub fn hit_index(&self, x: f32, y: f32, pan: Pan) -> Option<usize> {
        if let Some(row) = &self.row {
            if x < self.inset || x >= self.inset + pan.view {
                return None;
            }
            let (c, tx, y) = self.cell_hit(row, x, y, pan);
            return row.cells[c].unit.hit_index(tx, y, Pan::NONE);
        }
        self.shaped.as_ref()?;
        let r = ((y / self.line_height).floor().max(0.0) as usize).min(self.rows.len() - 1);
        if x - self.inset - self.align_off(r) + self.rows[r].x > self.row_end(r).1 {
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
        let ux = x - self.inset - self.align_off(r) + row.x;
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

    /// The visual row's start (`forward = false`) or end around unit-relative `pos`. In a grid row: the row's first
    /// cell's start or its last cell's end (Typora's ⌘←/⌘→, `e6/tables.md` §4.5).
    pub fn row_boundary(&self, pos: usize, assoc: Assoc, forward: bool) -> (usize, Assoc) {
        if let Some(row) = &self.row {
            return if forward {
                let last = row.cells.last().expect("a grid row has a cell");
                (last.content.end, Assoc::Before)
            } else {
                (row.cells[0].content.start, Assoc::After)
            };
        }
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
    ///
    /// A grid row paints a piece in every cell the range covers, cell-wise; a covered empty cell gets a stub a space
    /// wide; all clipped to the table's viewport (`e6/tables.md` §4.5).
    pub fn range_rects(&self, a: usize, b: usize, breaks: bool, pan: Pan, out: &mut SmallVec<[Rect; 4]>) {
        if let Some(row) = &self.row {
            let (left, right) = (self.inset, self.inset + pan.view);
            let mut cell_rects: SmallVec<[Rect; 4]> = SmallVec::new();
            let last = row.cells.len() - 1;
            for (i, cell) in row.cells.iter().enumerate() {
                let c = &cell.content;
                let (ca, cb) = (a.max(c.start), b.min(c.end));
                let past = breaks && i == last && b >= c.end;
                let from = cell_rects.len();
                if ca < cb || past {
                    cell.unit.range_rects(ca.min(cb), cb, past, Pan::NONE, &mut cell_rects);
                } else if c.is_empty() && a < b && a <= c.start && b >= c.end && (a < c.start || b > c.end) {
                    let r = cell.unit.row_box(c.start, Assoc::After, Pan::NONE);
                    cell_rects.push(Rect { right: r.left + cell.unit.space_width, ..r });
                }
                for r in &mut cell_rects[from..] {
                    *r = r.offset(cell.x, 0.0);
                }
            }
            for r in cell_rects.drain(..) {
                let r = r.offset(self.inset - pan.scroll, row.pad_y);
                let r = Rect { left: r.left.max(left), right: r.right.min(right), ..r };
                if r.right > r.left {
                    out.push(r);
                }
            }
            return;
        }
        if self.rows.is_empty() {
            return;
        }
        let d0 = self.display.to_display(a, Bias::Right);
        let d1 = self.display.to_display(b, Bias::Left).max(d0);
        let (r0, r1) = (self.row_of(d0, Assoc::After), self.row_of(d1, Assoc::Before));
        for r in r0..=r1.max(r0) {
            let left = if r == r0 { self.x_on_row(d0, r) } else { self.inset + self.align_off(r) };
            let mut right = if r == r1 { self.x_on_row(d1, r) } else { self.inset + self.align_off(r) + self.row_end(r).1 - self.rows[r].x };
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

    /// The bullet's box, unit-relative: [`EditorStyle::bullet_size`] across (a square a little smaller, so the three
    /// shapes weigh the same), centred on the middle of the first row's x-height, with the number's gap of 0.4 em
    /// before the text. `None` without a bullet.
    pub fn bullet_box(&self, style: &EditorStyle) -> Option<(BulletShape, Rect)> {
        let Some(Gutter::Bullet { shape, x_height }) = self.gutter else { return None };
        let body = f32::from(style.body_size);
        let full = body * style.bullet_size;
        let size = if shape == BulletShape::Square { full * 0.85 } else { full };
        let middle = self.baseline() - x_height / 2.0;
        let right = self.inset - body * 0.4 - (full - size) / 2.0;
        Some((shape, Rect { left: right - size, top: middle - size / 2.0, right, bottom: middle + size / 2.0 }))
    }

    /// The baseline's offset from a row's top, as GPUI paints the text.
    pub fn baseline(&self) -> f32 {
        atom::baseline(self.line_height, self.ascent, self.descent)
    }

    /// Each atom's placeholder box (unit-relative, its row's full height) and what it paints.
    pub fn atom_boxes(&self) -> impl Iterator<Item = (Rect, &AtomArt)> + '_ {
        self.atoms.iter().filter(|_| !self.rows.is_empty()).map(|a| {
            let r = self.row_of(a.display.start, Assoc::After);
            let (left, right) = (self.x_on_row(a.display.start, r), self.x_on_row(a.display.end, r));
            let top = r as f32 * self.line_height;
            (Rect { left, top, right: right.max(left), bottom: top + self.line_height }, &a.art)
        })
    }

    /// Where each error is shown (unit-relative): the row holding the end of its formula's source, from there.
    pub fn error_boxes(&self) -> impl Iterator<Item = (Rect, &SharedString)> + '_ {
        self.errors.iter().filter(|_| !self.rows.is_empty()).map(|(d, error)| {
            let r = self.row_of(d.end, Assoc::Before);
            let (top, x) = (r as f32 * self.line_height, self.x_on_row(d.end, r));
            (Rect { left: x, top, right: x, bottom: top + self.line_height }, error)
        })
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
    /// The page start when the block is the host's folded frontmatter (D26).
    fold: Option<usize>,
    /// Source mode: lines as written, no prefix hidden, no line collapsed, none joined, no nesting inset.
    source: bool,
    lines: Vec<LineInfo>,
    joins: Vec<bool>,
    pub units: Vec<UnitPlan>,
    /// The tables shown as grids (page mode only; source shows a table as its styled lines).
    pub tables: Vec<TablePlan>,
    /// The image references drawn in rows under their units (`figure.rs`), by unit, in order: none in collapsed
    /// units or grid rows.
    pub images: Vec<(usize, ImageRef)>,
    /// The formulas shown as renders (`atom.rs`), in order: page mode only, none in collapsed units or grid rows,
    /// and an inline one only when it is on one line.
    pub math: Vec<MathRef>,
    /// Each unit's line number in its code block (code lines only, from 1, fences none) and the digits of its
    /// block's last number, for the line-number gutter (`e6/code-images.md` §1.2); `(None, 0)` outside code.
    pub numbers: Vec<(Option<u32>, u8)>,
    /// Whether its last unit is a virtual line under a final code block or table (row 139): it holds the caret at
    /// the document's end on the `After` side, and writes nothing until typed in.
    pub virtual_tail: bool,
}

/// A table run of a block's plan (`e6/tables.md` §4.1): consecutive `Table` units at one nesting, the header first
/// and the collapsed delimiter row second. Nested tables (in a quote or a list) are runs too (§0.7).
#[derive(Clone, Debug)]
pub struct TablePlan {
    pub units: Range<usize>,
    /// The header's cell count: the table's columns.
    pub columns: usize,
    pub aligns: Vec<Align>,
    /// The delimiter cells' dash counts: column widths when they differ (D17).
    pub runs: Vec<usize>,
    /// Per unit of `units`, its cells' content, unit-relative (none for the delimiter row).
    pub cells: Vec<SmallVec<[Range<usize>; 8]>>,
}

impl TablePlan {
    /// The header line's start, block-relative: what a table's horizontal scroll is kept by.
    pub fn line(&self, plan: &BlockPlan) -> usize {
        plan.units[self.units.start].src.start
    }
}

/// The table runs among `units` (see [`TablePlan`]).
fn tables_of(units: &[UnitPlan], lines: &[LineInfo], text: &str) -> Vec<TablePlan> {
    let mut tables = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let u = &units[i];
        let same = |v: &UnitPlan| v.style.kind == LineKind::Table && v.style.quote_depth == u.style.quote_depth && v.style.list_depth == u.style.list_depth;
        if u.style.kind != LineKind::Table || u.collapsed {
            i += 1;
            continue;
        }
        let end = (i + 1..units.len()).find(|&j| !same(&units[j])).unwrap_or(units.len());
        let row_text = |v: &UnitPlan| {
            let l = &lines[v.lines.start];
            let from = l.start + l.prefix.min(l.end - l.start);
            (from - v.src.start, text.get(from..l.end).unwrap_or(""))
        };
        // The cells as every table command splits them (`table::split_cells`), so a caret stop here is a position
        // the commands agree on.
        let cells_of = |v: &UnitPlan| -> SmallVec<[Range<usize>; 8]> {
            let (shift, row) = row_text(v);
            split_cells(row).map_or_else(SmallVec::new, |s| s.cells.iter().map(|c| c.content.start + shift..c.content.end + shift).collect())
        };
        if end - i >= 2 && units[i + 1].collapsed {
            let mut cells: Vec<SmallVec<[Range<usize>; 8]>> = units[i..end].iter().map(cells_of).collect();
            cells[1] = SmallVec::new();
            let (aligns, runs) = delimiter_info(row_text(&units[i + 1]).1);
            let columns = cells[0].len().max(1);
            if !cells[0].is_empty() {
                tables.push(TablePlan { units: i..end, columns, aligns, runs, cells });
            }
        }
        i = end;
    }
    tables
}

/// Each unit's line number in its code block and the digits of the block's last (see [`BlockPlan::numbers`]): a
/// run of code units is a block, its fence lines numberless, a closing fence ending it.
fn code_numbers(block: &TopBlock, units: &[UnitPlan]) -> Vec<(Option<u32>, u8)> {
    let spans = block.spans();
    let is_fence = |u: &UnitPlan| {
        let from = spans.partition_point(|s| s.range.start < u.src.start);
        spans[from..].iter().take_while(|s| s.range.start <= u.src.end).any(|s| s.kind == SpanKind::Marker(MarkerKind::Fence))
    };
    let digits = |n: u32| n.max(1).ilog10() as u8 + 1;
    let close = |out: &mut Vec<(Option<u32>, u8)>, run: &Range<usize>, count: u32| {
        for o in &mut out[run.clone()] {
            o.1 = digits(count);
        }
    };
    let mut out = vec![(None, 0u8); units.len()];
    let mut run = 0..0;
    let mut count = 0u32;
    for (k, u) in units.iter().enumerate() {
        if !matches!(u.style.kind, LineKind::Code { .. }) {
            close(&mut out, &run, count);
            run = k + 1..k + 1;
            count = 0;
            continue;
        }
        if run.is_empty() {
            run = k..k;
        }
        run.end = k + 1;
        if matches!(u.style.kind, LineKind::Code { fenced: true }) && is_fence(u) {
            // A fence after the block's first unit closes it.
            if run.len() > 1 {
                close(&mut out, &run, count);
                run = k + 1..k + 1;
                count = 0;
            }
            continue;
        }
        count += 1;
        out[k].0 = Some(count);
    }
    close(&mut out, &run, count);
    out
}

/// The separator the first text typed after the document's last block needs, when that block (`text` its bytes,
/// at the document's end) is a closed fenced code block or a table, which a line typed right under it would join
/// (`e6/code-images.md` §1.5, row 139): after a fence with no final line break, `"\n"`; after a table, a blank
/// line, `"\n"` when it ends in a line break and `"\n\n"` when not. `None` when the text after it is already a
/// paragraph (a fence ending in a line break, a table with a blank line after it, as Enter in its last row leaves
/// it) or the block is neither.
pub fn trailing_separator(block: &TopBlock, text: &str) -> Option<&'static str> {
    let ends = text.ends_with('\n');
    // The last line break's line, its `\r` aside, is itself empty: a blank line after the block.
    let blank_after = ends && text[..text.len() - 1].trim_end_matches('\r').ends_with('\n');
    match block.kind() {
        BlockKind::Table if blank_after => None,
        BlockKind::Table => Some(if ends { "\n" } else { "\n\n" }),
        // Closed by its own fence as the parse found it: a shorter or other fence on the last line is code.
        BlockKind::Code { fenced: true } if !ends => block.closed().then_some("\n"),
        _ => None,
    }
}

/// Whether the document's last block (`text` its bytes) gets a virtual line under it: a line that writes nothing
/// until typed in, for the caret to leave a final code block or table by (row 139). Page mode only.
pub fn has_virtual_tail(block: &TopBlock, text: &str) -> bool {
    !text.ends_with('\n') && trailing_separator(block, text).is_some()
}

impl BlockPlan {
    fn new(doc: &Text, start: usize, block: &TopBlock, doc_end: bool, line_breaks: LineBreaks, fold: Option<usize>, source: bool) -> BlockPlan {
        let text = doc.slice_to_string(start..start + block.len());
        let mut infos = line_infos(doc, start, block, &text, 0);
        // The document's final line break opens a line of its own (the caret at the end of `"a\n"` is below `a`).
        if doc_end && infos.last().is_some_and(|l| l.term > 0) {
            infos.push(conceal::terminal_line(block.len()));
        }
        // A final code block or table with no line break after it: a virtual line under it.
        let virtual_tail = doc_end && !source && has_virtual_tail(block, &text);
        if virtual_tail {
            infos.push(conceal::terminal_line(block.len()));
        }
        // Source shows the prefix as text and the nesting by it, not by an inset; a rule is its characters. The
        // page's lines are kept there for the span context.
        let (lines, page_lines) = if source { (infos.iter().map(|&l| as_source(l)).collect(), Some(infos)) } else { (infos, None) };
        let joins = pile_markdown::decoration::soft_breaks(block, &lines, if source { LineBreaks::Shown } else { line_breaks });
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
            let mut collapsed = !source;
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
            // The span context from the line as the page has it: its text start finds the leaf holding it.
            let context = span_context(block, page_lines.as_deref().unwrap_or(&lines), first, &text);
            // A folded frontmatter collapses its lines before the page start, but for the document's last line: the
            // caret row of a page that is all frontmatter (D26).
            let folded = fold.is_some_and(|page| src.start < page && !(doc_end && b.term == 0 && b.end == text.len()));
            units.push(UnitPlan { src, term: b.term, lines: first..i + 1, style: a.style, collapsed: collapsed || folded, content: h.finish(), chars, context });
            first = i + 1;
        }
        let tables = if source { Vec::new() } else { tables_of(&units, &lines, &text) };
        let images = figure::refs_of(block, &text)
            .into_iter()
            .map(|r| (units.partition_point(|u: &UnitPlan| u.src.start <= r.span.start).saturating_sub(1), r))
            .filter(|(k, _)| !units[*k].collapsed && !tables.iter().any(|t| t.units.contains(k)))
            .collect();
        let math = if source {
            Vec::new()
        } else {
            let unit_at = |pos: usize| units.partition_point(|u: &UnitPlan| u.src.start <= pos).saturating_sub(1);
            atom::refs_of(block, unit_at)
                .into_iter()
                .filter(|r| (r.display || r.first == r.last) && (r.first..=r.last).all(|k| !units[k].collapsed && !tables.iter().any(|t| t.units.contains(&k))))
                .collect()
        };
        let numbers = code_numbers(block, &units);
        BlockPlan { block: block.clone(), doc_end, line_breaks, fold, source, virtual_tail, lines, joins, units, tables, images, math, numbers }
    }

    /// The formulas whose source touches unit `i`, with their indices. Formulas don't overlap, so both their first
    /// and last units rise with their order.
    pub fn math_in(&self, i: usize) -> impl Iterator<Item = (usize, &MathRef)> {
        let a = self.math.partition_point(|r| r.last < i);
        let b = self.math.partition_point(|r| r.first <= i).max(a);
        self.math[a..b].iter().enumerate().map(move |(k, r)| (a + k, r))
    }

    /// Unit `i`'s image references.
    pub fn images_of(&self, i: usize) -> &[(usize, ImageRef)] {
        let a = self.images.partition_point(|(k, _)| *k < i);
        let b = self.images.partition_point(|(k, _)| *k <= i);
        &self.images[a..b]
    }

    /// The table run holding unit `i`, if it shows as a grid.
    pub fn table_of(&self, i: usize) -> Option<usize> {
        self.tables.iter().position(|t| t.units.contains(&i))
    }

    /// Whether this plan is `block`'s, in a document whose last block it is (`doc_end`) or not, with soft breaks
    /// shown as `line_breaks` says, folded or not, as source or not.
    fn is_for(&self, block: &TopBlock, doc_end: bool, line_breaks: LineBreaks, fold: Option<usize>, source: bool) -> bool {
        std::ptr::eq(self.block.data(), block.data())
            && self.block.text_hash() == block.text_hash()
            && self.block.len() == block.len()
            && self.doc_end == doc_end
            && self.line_breaks == line_breaks
            && self.fold == fold
            && self.source == source
    }

    /// The unit holding block-relative `pos`, a position in a terminator counting as its unit's.
    pub fn unit_at(&self, pos: usize) -> usize {
        self.units.partition_point(|u| u.src.start <= pos).saturating_sub(1)
    }
}

/// A line as source mode shows it: its prefix is text, nesting is that text rather than an inset, and a thematic
/// break is its characters (no rule is drawn, and the caret stands on it).
fn as_source(line: LineInfo) -> LineInfo {
    let kind = if line.style.kind == LineKind::Rule { LineKind::Paragraph } else { line.style.kind };
    LineInfo { prefix: 0, style: LineStyle { kind, quote_depth: 0, list_depth: 0 }, ..line }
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
    /// A table row laid out before at other column widths and not again since (`e6/tables.md` §4.3): it keeps
    /// its height, and [`Need::Screen`] lays it out only once it is on screen.
    pub stale: bool,
}

/// A table shown as a grid in a block layout (`e6/tables.md` §4.1, §4.6): its units, geometry and place, and the
/// horizontal scroll it's shown at (set by the view, not part of any cache key).
#[derive(Clone, Debug)]
pub struct GridFrame {
    /// The plan's table run.
    pub table: usize,
    pub units: Range<usize>,
    pub geometry: Rc<TableGeometry>,
    /// The table's left edge from the column's.
    pub left: f32,
    /// The vertical extent of its outline, block-relative.
    pub top: f32,
    pub bottom: f32,
    /// The header line's start, block-relative.
    pub line: usize,
    pub scroll: f32,
}

impl GridFrame {
    /// How far the table scrolls sideways: its content past its viewport (row 71).
    pub fn max_scroll(&self) -> f32 {
        (self.geometry.content_width - self.geometry.view).max(0.0)
    }

    pub fn pan(&self) -> Pan {
        Pan { scroll: self.scroll, view: self.geometry.view }
    }
}

/// A display formula's row in a block layout (`atom.rs`): placed under its source's last unit, its render centred
/// in the column.
#[derive(Clone, Debug)]
pub struct MathRow {
    /// Its index in the plan's formulas.
    pub formula: usize,
    /// The render shown: the formula's, or its slot's last good one; `None` until the first lands.
    pub render: Option<Arc<Formula>>,
    /// Why its TeX doesn't render, shown while the caret is in it (row 91).
    pub error: Option<SharedString>,
    /// The caret is in it: its source shows in place above the row.
    pub revealed: bool,
    /// Its source is hidden (the caret is outside, and it has rendered or is rendering).
    pub hidden: bool,
    /// The row's height, padding included: the render's (fitted to the column), else an estimate.
    pub height: f32,
    /// The render's size as painted.
    pub size: (f32, f32),
    /// Placed: the render's box, block-relative, and the extent of its source's rows and its own row.
    pub rect: Rect,
    pub area: Range<f32>,
}

/// One block's layout: where each unit sits, and the laid-out ones' geometry.
#[derive(Clone, Debug)]
pub struct BlockLayout {
    pub plan: Rc<BlockPlan>,
    pub slots: Vec<Slot>,
    pub height: f32,
    /// The code card's vertical extent (block-relative), when the block holds code.
    pub card: Option<Range<f32>>,
    /// Its code is all math fences whose source is hidden: the card isn't painted, the formula shows alone.
    pub card_hidden: bool,
    /// Its tables shown as grids, in order.
    pub grids: Vec<GridFrame>,
    /// The images drawn in rows under their units, in order.
    pub figures: Vec<Figure>,
    /// The display formulas' rows, in order.
    pub maths: Vec<MathRow>,
    column_width: f32,
}

impl BlockLayout {
    pub fn id(&self) -> BlockId {
        self.plan.block.id()
    }

    /// The unit holding `pos` that the caret can stand in: collapsed units hold no caret, so a position on one goes
    /// to the nearest shown unit before it (or after, at the top). At the end of a final block with a virtual line
    /// under it (row 139), `assoc` tells the two apart: `Before` is the block's last line, `After` the virtual one.
    fn unit_index(&self, pos: usize, assoc: Assoc) -> usize {
        let units = &self.plan.units;
        let mut i = self.plan.unit_at(pos);
        if self.plan.virtual_tail && i > 0 && i + 1 == units.len() && assoc == Assoc::Before {
            i -= 1;
        }
        if !units[i].collapsed {
            return i;
        }
        (0..i).rev().chain(i + 1..units.len()).find(|&j| !units[j].collapsed).unwrap_or(i)
    }

    /// The laid-out unit holding `pos` on `assoc`'s side, with its index.
    fn unit_for(&self, pos: usize, assoc: Assoc) -> Option<(usize, &Rc<UnitLayout>)> {
        let i = self.unit_index(pos, assoc);
        self.slots[i].unit.as_ref().map(|u| (i, u))
    }

    /// The units [`Need::Pos`] lays out: the one holding `pos` on either side.
    fn units_at(&self, pos: usize) -> impl Iterator<Item = usize> {
        let (a, b) = (self.unit_index(pos, Assoc::Before), self.unit_index(pos, Assoc::After));
        std::iter::once(a).chain((b != a).then_some(b))
    }

    fn rel(&self, i: usize, pos: usize) -> usize {
        pos.saturating_sub(self.plan.units[i].src.start)
    }

    /// The grid holding unit `i`.
    pub fn grid_of(&self, i: usize) -> Option<&GridFrame> {
        self.grids.iter().find(|g| g.units.contains(&i))
    }

    fn pan(&self, i: usize) -> Pan {
        self.grid_of(i).map_or(Pan::NONE, GridFrame::pan)
    }

    /// The same layout with grid `g` scrolled to `scroll` (clamped to its overflow).
    pub fn scrolled(&self, g: usize, scroll: f32) -> BlockLayout {
        let mut next = self.clone();
        let grid = &mut next.grids[g];
        grid.scroll = scroll.clamp(0.0, grid.max_scroll());
        next
    }

    /// The grid holding `pos`'s caret and the caret's x in the table's own coordinates (from its left edge, before
    /// scrolling): what the horizontal autoscroll brings into the table's viewport (`e6/tables.md` §4.6).
    pub fn grid_caret(&self, pos: usize, assoc: Assoc) -> Option<(usize, f32)> {
        let (i, unit) = self.unit_for(pos, assoc)?;
        let g = self.grids.iter().position(|g| g.units.contains(&i))?;
        let r = unit.row_box(self.rel(i, pos), assoc, Pan::NONE);
        Some((g, r.left - unit.inset))
    }

    /// The grid under block-relative `(x, y)` (x from the column), within its outline and viewport.
    pub fn grid_at(&self, x: f32, y: f32) -> Option<usize> {
        self.grids.iter().position(|g| g.top <= y && y < g.bottom && g.left <= x && x < g.left + g.geometry.view)
    }

    /// The units overlapping block-relative y `y0..y1`.
    pub fn units_in(&self, y0: f32, y1: f32) -> Range<usize> {
        let first = self.slots.partition_point(|s| s.top + s.height <= y0);
        let last = self.slots.partition_point(|s| s.top < y1);
        first..last.max(first)
    }

    /// The caret's row box at `pos` on `assoc`'s side, if its unit is laid out.
    pub fn row_box(&self, pos: usize, assoc: Assoc) -> Option<Rect> {
        let (i, unit) = self.unit_for(pos, assoc)?;
        Some(unit.row_box(self.rel(i, pos), assoc, self.pan(i)).offset(0.0, self.slots[i].top))
    }

    /// The row at block-relative `y`, or the first below it with caret stops (collapsed units and rules passed
    /// over): its first caret stop and its top, block-relative. `None` when that unit isn't laid out or no unit
    /// from there on has stops.
    pub fn row_at(&self, y: f32) -> Option<(usize, f32)> {
        let k = self.unit_at_y(y, Some(true))?;
        let unit = self.slots[k].unit.as_ref()?;
        let (pos, top) = unit.row_at(y - self.slots[k].top)?;
        Some((self.plan.units[k].src.start + pos, self.slots[k].top + top))
    }

    /// The caret as painted at `pos` on `assoc`'s side ([`UnitLayout::caret`]), if its unit is laid out.
    pub fn caret(&self, pos: usize, assoc: Assoc, ts: &WindowTextSystem) -> Option<CaretBox> {
        let (i, unit) = self.unit_for(pos, assoc)?;
        Some(unit.caret(self.rel(i, pos), assoc, self.pan(i), ts).offset(0.0, self.slots[i].top))
    }

    /// The unit a hit at block-relative `y` lands in: the shown unit there, or between units (a code card's
    /// padding, an image row) the nearer one. With `scan = Some(forward)` (vertical motion), a gap goes to the unit
    /// in the scan's direction, so an image row is crossed in one step, and units without stops (a rule, a
    /// collapsed line) are passed in that direction; `None` when none is left in this block, so the scan goes on
    /// into the next (CM6 `cursor.ts:192-205`).
    pub fn unit_at_y(&self, y: f32, scan: Option<bool>) -> Option<usize> {
        let shown = |i: usize| self.slots[i].height > 0.0 && !self.plan.units[i].collapsed;
        let n = self.slots.len();
        let mut i = self.slots.partition_point(|s| s.top + s.height <= y).min(n.saturating_sub(1));
        // Below the last unit (a trailing image row or card padding).
        let past_end = i + 1 == n && y >= self.slots[i].top + self.slots[i].height;
        if !shown(i) || y < self.slots[i].top || past_end {
            if past_end && scan == Some(true) {
                return None;
            }
            let next = if past_end { None } else { (i..n).find(|&j| shown(j)) };
            let prev = (0..if past_end { n } else { i }).rev().find(|&j| shown(j));
            i = match (prev, next) {
                (Some(p), Some(q)) => match scan {
                    Some(forward) => {
                        if forward {
                            q
                        } else {
                            p
                        }
                    }
                    None => {
                        let below = y - (self.slots[p].top + self.slots[p].height);
                        if below < self.slots[q].top - y { p } else { q }
                    }
                },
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

    /// Where a click at block-relative `(x, y)` on an image puts the caret: the end of its reference, so its source
    /// shows (D10).
    pub fn figure_at(&self, x: f32, y: f32) -> Option<usize> {
        let f = self.figures.iter().find(|f| f.rect.left <= x && x < f.rect.right && f.rect.top <= y && y < f.rect.bottom)?;
        Some(f.span.end)
    }

    /// Where a click at block-relative `(x, y)` on a display formula shown alone puts the caret: at the end of its
    /// TeX, so its source shows (D10, as D28's diagram).
    pub fn math_at(&self, x: f32, y: f32) -> Option<usize> {
        let row = self.maths.iter().find(|r| r.hidden && r.area.start <= y && y < r.area.end && r.rect.left <= x && x < r.rect.right)?;
        let r = &self.plan.math[row.formula];
        let units = &self.plan.units;
        Some(if r.fence { if r.last > r.first + 1 { units[r.last - 1].src.end } else { r.span.end } } else { r.span.end.saturating_sub(2).max(r.span.start + 2) })
    }

    /// The caret stop nearest `(x, y)` (block-relative) in unit `i`, if that unit is laid out.
    pub fn hit_unit(&self, i: usize, x: f32, y: f32) -> Option<(usize, Assoc)> {
        let unit = self.slots[i].unit.as_ref()?;
        let y = (y - self.slots[i].top).clamp(0.0, (unit.height() - 0.5).max(0.0));
        let (rel, assoc) = unit.hit(x, y, self.pan(i));
        let pos = self.plan.units[i].src.start + rel;
        // The virtual line under a final block and that block's last line end at the same position: the side says
        // which (see `unit_index`).
        let tail = self.plan.virtual_tail && pos == self.plan.block.len();
        let assoc = if tail { if i + 1 == self.plan.units.len() { Assoc::After } else { Assoc::Before } } else { assoc };
        Some((pos, assoc))
    }

    /// The block-relative character index an input method asks for at `(x, y)` in unit `i` (see
    /// [`UnitLayout::hit_index`]), if that unit is laid out and the point is on its text.
    pub fn hit_index(&self, i: usize, x: f32, y: f32) -> Option<usize> {
        let unit = self.slots[i].unit.as_ref()?;
        let y = (y - self.slots[i].top).clamp(0.0, (unit.height() - 0.5).max(0.0));
        Some(self.plan.units[i].src.start + unit.hit_index(x, y, self.pan(i))?)
    }

    /// Whether the units `need` asks for are laid out.
    pub fn satisfies(&self, need: &Need) -> bool {
        match need {
            Need::Rows(y) => self.units_in(y.start, y.end).all(|i| self.slots[i].unit.is_some()),
            Need::Screen { rows, screen } => self.wanted_on_screen(rows, screen).all(|i| self.slots[i].unit.is_some()),
            Need::Pos(pos) => self.units_at(*pos).all(|i| self.slots[i].unit.is_some()),
        }
    }

    /// The units `need` asks for, in order.
    fn wanted(&self, need: &Need) -> Vec<usize> {
        match need {
            Need::Rows(y) => self.units_in(y.start, y.end).collect(),
            Need::Screen { rows, screen } => self.wanted_on_screen(rows, screen).collect(),
            Need::Pos(pos) => self.units_at(*pos).collect(),
        }
    }

    /// The units of `rows` that [`Need::Screen`] lays out: all but stale table rows off `screen`.
    fn wanted_on_screen<'a>(&'a self, rows: &Range<f32>, screen: &'a Range<f32>) -> impl Iterator<Item = usize> + 'a {
        self.units_in(rows.start, rows.end).filter(move |&i| {
            let s = &self.slots[i];
            !s.stale || (s.top < screen.end && s.top + s.height > screen.start)
        })
    }

    /// The visual row's start (`forward = false`) or end around `pos`, if its unit is laid out.
    pub fn row_boundary(&self, pos: usize, assoc: Assoc, forward: bool) -> Option<(usize, Assoc)> {
        let (i, unit) = self.unit_for(pos, assoc)?;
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
            unit.range_rects(a, b, breaks, self.pan(i), &mut unit_rects);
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
    /// Bumped by every change of style or display transform.
    pub epoch: u64,
    /// For the heights of units not laid out yet, how soft breaks show (`oracle.line_breaks`), the fold, and
    /// whether the page shows as source (`oracle.source`).
    pub oracle: &'a HeightOracle,
    /// What is shaped instead of the text (private mode, D25).
    pub display: Option<&'a DisplayTransform>,
    /// Host marks' text colours, document positions, sorted by start.
    pub host_text: &'a [(Range<usize>, Hsla)],
    /// A column border being dragged: the table it is in shows the runs the release will write.
    pub preview: Option<&'a ColumnPreview>,
    /// The block's code classes (D17): block-relative byte ranges, sorted, disjoint, no Plain.
    pub code: Option<CodeSpans>,
    /// What the host said about images (`figure.rs`); `None` draws none.
    pub images: Option<&'a std::cell::RefCell<crate::image::Images>>,
    /// The formulas' renders (`math.rs`); `None` shows every formula as its source.
    pub math: Option<&'a std::cell::RefCell<crate::math::Formulas>>,
    /// Device pixels per pixel, for the renders.
    pub scale: f32,
    /// Line numbers in code cards (`ViewConfig::line_numbers`).
    pub line_numbers: bool,
}

/// A table column border being dragged (`e6/tables.md` §4.7): the runs the release will write, which the table
/// shows meanwhile, so the preview is exactly the result (§0.5).
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnPreview {
    pub block: BlockId,
    /// The table's header line start, block-relative.
    pub line: usize,
    pub runs: Vec<usize>,
}

/// A table's columns as laid out (`e6/tables.md` §4.3), in the table's own coordinates: x from its left edge,
/// before scrolling. Measured on the page text with no reveal, so the caret entering a cell never re-flows the
/// table (§0.8). Each column owns its left rule and its cells' padding; the closing rule is the last pixel.
#[derive(Debug, PartialEq)]
pub struct TableGeometry {
    /// Each column's left edge (its rule), then the closing rule's x.
    pub xs: Vec<f32>,
    /// The outline's width: past [`TableGeometry::view`], the table scrolls sideways (row 71).
    pub content_width: f32,
    /// The width the table has in the column.
    pub view: f32,
    pub aligns: Vec<TextAlign>,
    /// Per column, its cells' natural widths, chrome included: the longest word (clamped to 3–10 em) and the
    /// unwrapped text.
    pub min: Vec<f32>,
    pub max: Vec<f32>,
    /// The runs the widths come from: the delimiter row's, or a drag's preview.
    pub runs: Vec<usize>,
    /// The runs differ, so the columns are proportional to them; else they are sized from their content (D17).
    pub proportional: bool,
    /// Per unit of the table, the rows its tallest cell wraps to at these widths: a row's estimate before it is
    /// laid out (§4.4).
    pub row_rows: Vec<usize>,
    /// Of the widths in whole pixels and the alignments: what a row unit is keyed by.
    pub hash: u64,
}

impl TableGeometry {
    pub fn columns(&self) -> usize {
        self.xs.len() - 1
    }

    /// The columns' widths, chrome included.
    pub fn widths(&self) -> Vec<f32> {
        self.xs.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// Column `c`'s text width: its width less its rule and padding.
    pub fn inner(&self, c: usize, pad_x: f32) -> f32 {
        (self.xs[c + 1] - self.xs[c] - 1.0 - 2.0 * pad_x).max(1.0)
    }
}

/// The columns' widths, chrome included, for natural widths `min`/`max` (chrome included), the delimiter's dash
/// `runs` and `avail` pixels (`e6/tables.md` §4.3, D17):
/// - runs all equal (nearly every table): content sizing, CSS's auto layout at `width:100%`. When the maxima fit,
///   each column gets its maximum scaled to fill `avail`; when only the minima do, each gets its minimum plus the
///   rest in proportion to how much more it wants; when not even they fit, the minima, and the table scrolls;
/// - runs unequal: proportional to the runs, each at least `floor`; past `avail` the table scrolls.
///
/// The widths are whole pixels: the edges are rounded, so the last column takes the remainder.
pub fn column_widths(min: &[f32], max: &[f32], runs: &[usize], avail: f32, floor: f32) -> Vec<f32> {
    let n = min.len();
    if n == 0 {
        return Vec::new();
    }
    let proportional = runs.len() == n && runs.windows(2).any(|w| w[0] != w[1]);
    let widths: Vec<f32> = if proportional {
        let total = runs.iter().sum::<usize>().max(1) as f32;
        runs.iter().map(|&r| (avail * r as f32 / total).max(floor)).collect()
    } else {
        let (sum_min, sum_max) = (min.iter().sum::<f32>(), max.iter().sum::<f32>());
        if sum_max <= avail {
            max.iter().map(|w| w * avail / sum_max.max(1.0)).collect()
        } else if sum_min <= avail {
            let give = sum_max - sum_min;
            min.iter().zip(max).map(|(lo, hi)| lo + (avail - sum_min) * (hi - lo) / give.max(f32::EPSILON)).collect()
        } else {
            min.to_vec()
        }
    };
    let mut edges = Vec::with_capacity(n + 1);
    let mut at = 0.0;
    edges.push(0.0);
    for w in &widths {
        at += w;
        edges.push(at.round());
    }
    edges.windows(2).map(|e| e[1] - e[0]).collect()
}

/// What a table's rows' natural widths are kept by: the row's content, whether it is the header, the style epoch.
type NaturalKey = (u64, bool, u64);

/// One row's cells' natural widths, chrome included: (min, max) per cell.
type Naturals = Rc<SmallVec<[(f32, f32); 8]>>;

/// Which of a block's units to lay out now.
#[derive(Clone, Debug)]
pub enum Need {
    /// The units overlapping block-relative y `y0..y1`.
    Rows(Range<f32>),
    /// The units overlapping `rows` (the screen and the over-render margin around it), but table rows gone stale
    /// with a change of their columns' widths only where they overlap `screen`: the rest re-lay at the new widths
    /// when they come on screen, so a keystroke that moves a table's widths relays the rows that show
    /// (`e6/tables.md` §4.3).
    Screen { rows: Range<f32>, screen: Range<f32> },
    /// The unit holding block-relative position `pos`.
    Pos(usize),
}

/// What a block's units are laid out under besides their content: the revealed spans, whether its fences show,
/// the host's text colours over it, all block-relative, and what each of its formulas shows.
#[derive(Clone, PartialEq)]
struct Under {
    reveal: SmallVec<[(usize, usize); 2]>,
    fences: bool,
    host: SmallVec<[HostText; 2]>,
    code: Option<CodeSpans>,
    math: SmallVec<[(bool, usize, bool); 2]>,
}

/// A block's cached layout and what it was made under.
struct Entry {
    layout: Rc<BlockLayout>,
    under: Under,
    width_bits: u32,
    epoch: u64,
    /// The column drag preview it shows: its table's header line and runs.
    preview: Option<(usize, Vec<usize>)>,
    /// The image answers' revision its rows were placed under.
    images: u64,
    /// What each formula of its plan shows (`plan.math`'s order): asked of the render cache when a layout wants
    /// one of its units, else as the last layout had it.
    states: Vec<FormulaState>,
    used: u64,
}

/// Layouts of recently used blocks by id, and shaped units by content. Units hold `Arc`ed shaped lines, so a unit
/// scrolled off for more than GPUI's two-frame line cache keeps its shape (`e3/gpui.md` §2).
#[derive(Default)]
pub struct LayoutCache {
    blocks: HashMap<BlockId, Entry>,
    units: HashMap<UnitKey, (Rc<UnitLayout>, u64)>,
    /// Table rows' natural cell widths (`e6/tables.md` §4.3): a keystroke in a table measures its row again, not
    /// the table.
    naturals: HashMap<NaturalKey, (Naturals, u64)>,
    /// Shaped table cells (see [`CellLayout`]).
    cells: CellCache,
    /// Table rows decorated and cut into cells (see [`RowPrep`]).
    preps: RowPreps,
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
        let id = block.id();
        let fold = m.oracle.folds(start, block);
        let source = m.oracle.source;
        let plan = match self.blocks.get(&id) {
            Some(e) if e.layout.plan.is_for(block, doc_end, m.oracle.line_breaks, fold, source) => e.layout.plan.clone(),
            _ => Rc::new(BlockPlan::new(doc, start, block, doc_end, m.oracle.line_breaks, fold, source)),
        };
        let mut states = self.carried_states(&plan, start, id, reveal, m);
        let mut under = Under {
            reveal: reveal.spans().iter().filter(|r| r.start >= start && r.end <= end).map(|r| (r.start - start, r.end - start)).collect(),
            fences: reveal.shows_fences(id),
            host: m
                .host_text
                .iter()
                .filter(|(r, _)| r.start < end && r.end > start)
                .map(|(r, c)| (r.start.max(start) - start, r.end.min(end) - start, colour_bits(*c)))
                .collect(),
            code: m.code.clone(),
            math: states.iter().map(FormulaState::key).collect(),
        };
        let width_bits = m.width.to_bits();
        let frame = self.frame;
        let preview = m.preview.filter(|p| p.block == id).map(|p| (p.line, p.runs.clone()));
        let fresh = self.blocks.get(&id).is_some_and(|e| {
            Rc::ptr_eq(&e.layout.plan, &plan) && e.under == under && e.width_bits == width_bits && e.epoch == m.epoch && e.preview == preview
        });
        let images = m.images.map_or(0, |i| i.borrow().revision());
        if fresh && let Some(e) = self.blocks.get_mut(&id) && e.images != images {
            // A size landed: the units stand, the rows are placed again (the height tree and the anchor take the
            // change, D12).
            let mut next = (*e.layout).clone();
            place(&mut next, m);
            e.layout = Rc::new(next);
            e.images = images;
        }
        if !fresh {
            let old = self.blocks.remove(&id);
            let grids = self.grids(doc, start, block, &plan, old.as_ref().map(|e| &*e.layout), preview.as_ref(), m);
            let layout = self.relayout(plan.clone(), old.as_ref().map(|e| &*e.layout), grids, &under, &states, m);
            self.blocks.insert(id, Entry { layout: Rc::new(layout), under: under.clone(), width_bits, epoch: m.epoch, preview, images, states: Vec::new(), used: frame });
        }
        for _ in 0..NEED_PASSES {
            let mut layout = self.blocks[&id].layout.clone();
            let mut wanted = layout.wanted(&need);
            // The wanted units' formulas, asked of the render cache; one that shows something else now relays its
            // units, which can move what's wanted.
            for _ in 0..NEED_PASSES {
                if !ask_formulas(&mut states, &plan, start, id, &wanted, m) {
                    break;
                }
                under.math = states.iter().map(FormulaState::key).collect();
                layout = Rc::new(self.relayout(plan.clone(), Some(&layout), layout.grids.clone(), &under, &states, m));
                let entry = self.blocks.get_mut(&id).expect("inserted above");
                entry.layout = layout.clone();
                entry.under = under.clone();
                wanted = layout.wanted(&need);
            }
            let missing: Vec<usize> = wanted.into_iter().filter(|&i| layout.slots[i].unit.is_none()).collect();
            if missing.is_empty() {
                break;
            }
            let mut next = (*layout).clone();
            for i in missing {
                let key = unit_key(&next.plan, i, &next.grids, &under, m);
                let unit = match self.units.get_mut(&key) {
                    Some((unit, used)) => {
                        *used = frame;
                        unit.clone()
                    }
                    None => {
                        self.shaped += 1;
                        let grid = next.grids.iter().find(|g| g.units.contains(&i)).map(|g| (&next.plan.tables[g.table], &*g.geometry, i - g.units.start));
                        let grid = grid.map(|(table, geometry, row)| RowIn { table, geometry, row, preps: &mut self.preps, cells: &mut self.cells, frame });
                        let unit = Rc::new(lay_out_unit(key.clone(), doc, start, block, &next.plan, i, grid, reveal, &states, m));
                        self.units.insert(key, (unit.clone(), frame));
                        unit
                    }
                };
                next.slots[i].height = unit.height();
                next.slots[i].unit = Some(unit);
                next.slots[i].stale = false;
            }
            place(&mut next, m);
            self.blocks.get_mut(&id).expect("inserted above").layout = Rc::new(next);
        }
        let entry = self.blocks.get_mut(&id).expect("inserted above");
        entry.used = frame;
        entry.states = states;
        entry.layout.clone()
    }

    /// What each of `plan`'s formulas shows before this layout asks the render cache: what the block's last layout
    /// showed, carried through an edit to the formulas still there (`atom::remap`); nothing yet for a new one.
    /// Revealed as `reveal` says. None without a cache: every formula shows as its source.
    fn carried_states(&mut self, plan: &Rc<BlockPlan>, start: usize, id: BlockId, reveal: &Reveal, m: &Measure) -> Vec<FormulaState> {
        if m.math.is_none() {
            return Vec::new();
        }
        let mut states = match self.blocks.get_mut(&id) {
            Some(e) if Rc::ptr_eq(&e.layout.plan, plan) => std::mem::take(&mut e.states),
            Some(e) => atom::remap(&e.layout.plan.math, &plan.math).iter().map(|was| was.and_then(|j| e.states.get(j).cloned()).unwrap_or_default()).collect(),
            None => Vec::new(),
        };
        states.resize_with(plan.math.len(), FormulaState::default);
        for (state, r) in states.iter_mut().zip(&plan.math) {
            state.revealed = if r.fence { reveal.shows_fences(id) } else { reveal.shows(&(start + r.span.start..start + r.span.end)) };
        }
        states
    }

    /// The grids of `plan`'s tables: each one's geometry from its rows' natural widths, the scroll `old` showed it
    /// at kept (the view sets it again before painting).
    #[allow(clippy::too_many_arguments)]
    fn grids(
        &mut self,
        doc: &Text,
        start: usize,
        block: &TopBlock,
        plan: &BlockPlan,
        old: Option<&BlockLayout>,
        preview: Option<&(usize, Vec<usize>)>,
        m: &Measure,
    ) -> Vec<GridFrame> {
        let mut grids = Vec::with_capacity(plan.tables.len());
        for (t, table) in plan.tables.iter().enumerate() {
            let line = table.line(plan);
            let runs = preview.filter(|p| p.0 == line).map_or(&table.runs, |p| &p.1);
            let geometry = Rc::new(self.geometry(doc, start, block, plan, table, runs, m));
            let scroll = old.and_then(|o| o.grids.iter().find(|g| g.line == line)).map_or(0.0, |g| g.scroll);
            let left: f32 = m.style.inset(plan.units[table.units.start].style).into();
            let scroll = scroll.clamp(0.0, (geometry.content_width - geometry.view).max(0.0));
            grids.push(GridFrame { table: t, units: table.units.clone(), geometry, left, top: 0.0, bottom: 0.0, line, scroll });
        }
        grids
    }

    /// A table's geometry (`e6/tables.md` §4.3) under the delimiter's or a preview's `runs`.
    #[allow(clippy::too_many_arguments)]
    fn geometry(&mut self, doc: &Text, start: usize, block: &TopBlock, plan: &BlockPlan, table: &TablePlan, runs: &[usize], m: &Measure) -> TableGeometry {
        let style = m.style;
        let n = table.columns;
        let pad_x = f32::from(style.table_cell_padding.0);
        let chrome = 2.0 * pad_x + 1.0;
        let em = f32::from(style.body_size);
        let floor = 3.0 * em + chrome;
        let (mut min, mut max) = (vec![floor; n], vec![floor; n]);
        let mut rows: Vec<Option<Naturals>> = Vec::with_capacity(table.units.len());
        for (r, i) in table.units.clone().enumerate() {
            if r == 1 || table.cells[r].is_empty() {
                rows.push(None);
                continue;
            }
            let naturals = self.naturals(doc, start, block, plan, i, &table.cells[r], r == 0, m);
            for (c, &(lo, hi)) in naturals.iter().enumerate().take(n) {
                min[c] = min[c].max(lo);
                max[c] = max[c].max(hi);
            }
            rows.push(Some(naturals));
        }
        let first = &plan.units[table.units.start];
        let view = (m.width - f32::from(style.inset(first.style))).max(em);
        let widths = column_widths(&min, &max, runs, view - 1.0, floor);
        let mut xs = Vec::with_capacity(n + 1);
        xs.push(0.0);
        for w in &widths {
            xs.push(xs[xs.len() - 1] + w);
        }
        let content_width = xs[n] + 1.0;
        let aligns: Vec<TextAlign> = (0..n)
            .map(|c| match table.aligns.get(c) {
                Some(Align::Center) => TextAlign::Center,
                Some(Align::Right) => TextAlign::Right,
                _ => TextAlign::Left,
            })
            .collect();
        let row_rows = rows
            .iter()
            .map(|row| {
                row.as_ref().map_or(0, |cells| {
                    let rows_in = |(c, &(_, hi)): (usize, &(f32, f32))| ((hi - chrome) / (widths[c] - chrome).max(1.0)).ceil().max(1.0) as usize;
                    cells.iter().enumerate().take(n).map(rows_in).max().unwrap_or(1)
                })
            })
            .collect();
        let mut h = foldhash::fast::FixedState::with_seed(0).build_hasher();
        for x in &xs {
            (*x as i64).hash(&mut h);
        }
        for a in &aligns {
            (*a as u8).hash(&mut h);
        }
        let proportional = runs.len() == n && runs.windows(2).any(|w| w[0] != w[1]);
        TableGeometry { xs, content_width, view, aligns, min, max, runs: runs.to_vec(), proportional, row_rows, hash: h.finish() }
    }

    /// Table row `i`'s cells' natural widths (`e6/tables.md` §4.3), measured on its page text with no reveal and
    /// cached by its content: `max` the unwrapped text, `min` its longest word clamped to 3–10 em (GPUI breaks
    /// inside a word that doesn't fit, so a long URL never widens a column past 10 em), both with the chrome.
    #[allow(clippy::too_many_arguments)]
    fn naturals(&mut self, doc: &Text, start: usize, block: &TopBlock, plan: &BlockPlan, i: usize, cells: &[Range<usize>], header: bool, m: &Measure) -> Naturals {
        let u = &plan.units[i];
        let key = (u.content, header, m.epoch);
        if let Some((naturals, used)) = self.naturals.get_mut(&key) {
            *used = self.frame;
            return naturals.clone();
        }
        let style = m.style;
        let lines = &plan.lines[u.lines.clone()];
        let inline = InlineDecorations::for_lines(doc, start, block, &Reveal::default(), lines, u.context, ViewMode::Page);
        let range = u.src.start..(u.src.end + u.term).min(block.len());
        let text = doc.slice_to_string(start + range.start..start + range.end);
        let joins = &plan.joins[u.lines.clone()];
        let line = conceal::display_lines(&text, range.start, block, lines, &inline, joins, false, &Extra::default()).swap_remove(0);
        let chrome = 2.0 * f32::from(style.table_cell_padding.0) + 1.0;
        let em = f32::from(style.body_size);
        let naturals: SmallVec<[(f32, f32); 8]> = cells
            .iter()
            .map(|cell| {
                let cell = line.slice(cell.clone());
                let shown = shown_text(&cell.text, m.display);
                let runs: Vec<TextRun> = conceal::flatten(&cell.marks, cell.text.len())
                    .into_iter()
                    .filter(|(r, _)| !r.is_empty())
                    .map(|(r, styles)| style.cell_run(u.style, header, &styles, r.len()))
                    .collect();
                let shaped = m.text_system.shape_line(SharedString::from(shown), style.body_size, &runs, None);
                let x = |i: usize| f32::from(shaped.x_for_index(i));
                let mut word = 0.0f32;
                let mut from = None;
                for (j, ch) in cell.text.char_indices().chain([(cell.text.len(), ' ')]) {
                    match (ch.is_whitespace(), from) {
                        (false, None) => from = Some(j),
                        (true, Some(f)) => {
                            word = word.max(x(j) - x(f));
                            from = None;
                        }
                        _ => {}
                    }
                }
                let lo = word.clamp(3.0 * em, 10.0 * em) + chrome;
                let hi = (f32::from(shaped.width) + chrome).max(lo);
                (lo, hi)
            })
            .collect();
        let naturals = Rc::new(naturals);
        self.naturals.insert(key, (naturals.clone(), self.frame));
        naturals
    }

    /// A layout of `plan` under the current reveal and width, keeping from `old` (an earlier layout of the same
    /// block) the heights of the units that didn't change and the laid-out units still valid: matched from both
    /// ends, so an edit in the middle of a long list keeps every other item's height (CM6's height-map splice,
    /// `e3/layout.md` §3.3).
    fn relayout(&mut self, plan: Rc<BlockPlan>, old: Option<&BlockLayout>, grids: Vec<GridFrame>, under: &Under, formulas: &[FormulaState], m: &Measure) -> BlockLayout {
        let n = plan.units.len();
        let mut slots: Vec<Option<Slot>> = vec![None; n];
        if let Some(old) = old {
            let same = |i: usize, j: usize| {
                let (a, b) = (&plan.units[i], &old.plan.units[j]);
                a.content == b.content && a.collapsed == b.collapsed
            };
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
                    let key = unit_key(&plan, i, &grids, under, m);
                    let was = kept.unit.is_some() || kept.stale;
                    let unit = kept.unit.filter(|u| u.key == key).or_else(|| self.units.get(&key).map(|(u, _)| u.clone()));
                    let stale = was && unit.is_none() && grids.iter().any(|g| g.units.contains(&i));
                    return Slot { top: 0.0, height: unit.as_ref().map_or(kept.height, |u| u.height()), unit, stale };
                }
                let unit = self.units.get(&unit_key(&plan, i, &grids, under, m)).map(|(u, _)| u.clone());
                let height = unit.as_ref().map_or_else(|| estimate(&plan, i, &grids, m), |u| u.height());
                Slot { top: 0.0, height, unit, stale: false }
            })
            .collect();
        let maths = math_rows(&plan, formulas, m);
        let mut layout = BlockLayout { plan, slots, height: 0.0, card: None, card_hidden: false, grids, figures: Vec::new(), maths, column_width: m.width };
        place(&mut layout, m);
        layout
    }

    /// Ends a frame: layouts unused for a while go.
    pub fn finish_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.blocks.retain(|_, e| frame - e.used <= KEEP_FRAMES);
        self.units.retain(|_, (_, used)| frame - *used <= KEEP_FRAMES);
        self.naturals.retain(|_, (_, used)| frame - *used <= KEEP_FRAMES);
        self.cells.retain(|_, (_, used)| frame - *used <= KEEP_FRAMES);
        self.preps.retain(|_, (_, used)| frame - *used <= KEEP_FRAMES);
    }

    pub fn clear(&mut self) {
        self.blocks.clear();
        self.units.clear();
        self.naturals.clear();
        self.cells.clear();
        self.preps.clear();
    }

    /// Units shaped since the cache was made.
    pub fn shaped_units(&self) -> u64 {
        self.shaped
    }

    /// Whether a layout of block `id` is kept.
    pub fn has_block(&self, id: BlockId) -> bool {
        self.blocks.contains_key(&id)
    }
}

/// The key unit `i` of `plan` lays out by.
fn unit_key(plan: &BlockPlan, i: usize, grids: &[GridFrame], under: &Under, m: &Measure) -> UnitKey {
    let u = &plan.units[i];
    let end = u.src.end + u.term;
    UnitKey {
        content: u.content,
        // Every revealed span touching the unit, clamped to it: a span can run across units (a hard break inside
        // `**…**`), and its markers show in each.
        reveal: under
            .reveal
            .iter()
            .filter(|r| r.0 <= end && r.1 >= u.src.start)
            .map(|r| (r.0.max(u.src.start) - u.src.start, r.1.min(end) - u.src.start))
            .collect(),
        fences: under.fences && matches!(u.style.kind, LineKind::Code { fenced: true }),
        collapsed: u.collapsed,
        source: plan.source,
        host: under
            .host
            .iter()
            .filter(|h| h.0 < u.src.end && h.1 > u.src.start)
            .map(|&(a, b, c)| (a.max(u.src.start) - u.src.start, b.min(u.src.end) - u.src.start, c))
            .collect(),
        width_bits: m.width.to_bits(),
        epoch: m.epoch,
        code: under.code.as_deref().map_or_else(SmallVec::new, |spans| {
            let first = spans.partition_point(|(r, _)| r.end <= u.src.start);
            spans[first..]
                .iter()
                .take_while(|(r, _)| r.start < u.src.end)
                .map(|(r, c)| (r.start.max(u.src.start) - u.src.start, r.end.min(u.src.end) - u.src.start, *c))
                .collect()
        }),
        grid: grids
            .iter()
            .find(|g| g.units.contains(&i))
            .map_or(0, |g| foldhash::fast::FixedState::with_seed(1).hash_one((g.geometry.hash, i == g.units.start))),
        math: plan.math_in(i).filter_map(|(k, r)| Some((r.span.start.saturating_sub(u.src.start), *under.math.get(k)?))).collect(),
        numbers: if m.line_numbers { plan.numbers[i].1 } else { 0 },
    }
}

/// Asks the editor's [`crate::math::Formulas`] about the formulas touching units `wanted` (in order) of `plan` (at
/// `start` in the document), into `states`: inline ones at their unit's size and colour, display ones at the body
/// size, mosaics in private mode (D25). True if any shows something else now.
fn ask_formulas(states: &mut [FormulaState], plan: &BlockPlan, start: usize, id: BlockId, wanted: &[usize], m: &Measure) -> bool {
    let Some(cell) = m.math.filter(|_| !plan.math.is_empty()) else { return false };
    let mut formulas = cell.borrow_mut();
    let mut changed = false;
    // Formulas before this one are asked already (one can span several wanted units).
    let mut next = 0;
    for &i in wanted {
        for (k, r) in plan.math_in(i) {
            if k < next {
                continue;
            }
            next = k + 1;
            let style = plan.units[r.first].style;
            let request = atom::request(r, m.style.font_size(style.kind), atom::text_colour(m.style, style), m.scale, m.display.is_some(), m.style);
            let state = &mut states[k];
            let before = state.key();
            state.shown = formulas.get(MathSlot { block: id, at: start + r.span.start }, &request);
            changed |= state.key() != before;
        }
    }
    changed
}

/// A note about the text painted beside it (a formula's error, why an image can't show, a code card's language): in
/// private mode (D25), what the display transform makes of it, as of the text.
pub(crate) fn shown_note(note: &SharedString, transform: Option<&DisplayTransform>) -> SharedString {
    transform.map_or_else(|| note.clone(), |t| t(note).into())
}

/// A unit's height before it is laid out: rows of its characters at the oracle's width (`e3/layout.md` §3.4); a
/// grid row's, the rows its tallest cell wraps to at the grid's widths, with the cell padding and its rule (§4.4).
fn estimate(plan: &BlockPlan, i: usize, grids: &[GridFrame], m: &Measure) -> f32 {
    let u = &plan.units[i];
    if u.collapsed {
        return 0.0;
    }
    if let Some(g) = grids.iter().find(|g| g.units.contains(&i)) {
        let rows = g.geometry.row_rows[i - g.units.start].max(1);
        return rows as f32 * f32::from(m.style.cell_line_height()) + row_chrome(m.style);
    }
    let metrics = m.oracle.metrics(u.style.kind);
    let width = (m.width - f32::from(m.style.inset(u.style))).max(metrics.char_width);
    (u.chars as f32 * metrics.char_width / width).ceil().max(1.0) * f32::from(m.style.line_height(u.style.kind))
}

/// A grid row's height besides its text: the cell padding above and below, and the rule under it.
pub fn row_chrome(style: &EditorStyle) -> f32 {
    2.0 * f32::from(style.table_cell_padding.1) + 1.0
}

/// The space a grid takes around its rows: a margin above and below (half a code card's padding, as the card's)
/// and its top rule.
pub fn grid_margin(style: &EditorStyle) -> f32 {
    f32::from(style.code_padding) / 2.0
}

/// Stacks the slots: tops, the block's height, the code card, whose padding goes above its first code unit and
/// below its last (D9: blocks own their spacing), each grid's outline, a margin and its top rule above its
/// header and a margin below its last row, each image row under its unit (`figure.rs`), and each display
/// formula's row under its source's last unit, closing a code card first (`atom.rs`).
fn place(layout: &mut BlockLayout, m: &Measure) {
    let pad = f32::from(m.style.code_padding) / 2.0;
    let margin = grid_margin(m.style);
    let gap = figure::pad(m.style);
    let body = f32::from(m.style.line_height(LineKind::Paragraph));
    let mut images = m.images.filter(|i| !layout.plan.images.is_empty() && i.borrow().has_source()).map(|i| i.borrow_mut());
    let mut figures = Vec::new();
    let mut y = 0.0;
    let mut card: Option<Range<f32>> = None;
    let mut prev_code = false;
    let mut grid = 0;
    let math = &layout.plan.math;
    let (mut next_start, mut next_row) = (0, 0);
    for (k, (slot, plan)) in layout.slots.iter_mut().zip(&layout.plan.units).enumerate() {
        let code = matches!(plan.style.kind, LineKind::Code { .. });
        if prev_code && !code {
            y += pad;
        }
        if code && card.is_none() {
            y += pad;
            card = Some(y - pad..y);
        }
        if let Some(g) = layout.grids.get_mut(grid).filter(|g| g.units.start == k) {
            y += margin;
            g.top = y;
            y += 1.0;
        }
        // A formula's area starts at its first unit (a math fence's, at its card's top padding).
        while let Some(row) = layout.maths.get_mut(next_start).filter(|r| math[r.formula].first == k) {
            row.area.start = if code && math[row.formula].fence { y - pad } else { y };
            next_start += 1;
        }
        slot.top = y;
        y += slot.height;
        if code && let Some(card) = card.as_mut() {
            card.end = y + pad;
        }
        if let Some(g) = layout.grids.get_mut(grid).filter(|g| g.units.end == k + 1) {
            g.bottom = y;
            y += margin;
            grid += 1;
        }
        if let Some(images) = images.as_mut() {
            let refs = layout.plan.images_of(k);
            if !refs.is_empty() {
                let left = f32::from(m.style.inset(plan.style));
                let column = (m.width - left).max(1.0);
                // Only a laid-out unit's images are asked about (and placed as figures); another's row is what's
                // known of them, or an estimate (I10).
                y += if slot.unit.is_some() {
                    figure::place_row(refs, left, y, column, gap, body, images, &mut figures)
                } else {
                    figure::row_height(refs, column, gap, body, images)
                };
            }
        }
        prev_code = code;
        while let Some(row) = layout.maths.get_mut(next_row).filter(|r| math[r.formula].last == k) {
            if prev_code {
                y += pad;
                prev_code = false;
            }
            let left = f32::from(m.style.inset(LineStyle { kind: LineKind::Paragraph, ..plan.style }));
            let (w, h) = row.size;
            let top = y;
            y += row.height;
            row.area.end = y;
            // Shown alone, the formula is centred in its source's rows and its own; with its source, in its row.
            let (a, b) = if row.hidden { (row.area.start, row.area.end) } else { (top, y) };
            let (x, t) = (left + ((m.width - left) - w).max(0.0) / 2.0, a + ((b - a) - h) / 2.0);
            row.rect = Rect { left: x, top: t, right: x + w, bottom: t + h };
            next_row += 1;
        }
    }
    if prev_code {
        y += pad;
    }
    // The card goes when every code unit is a math fence's whose formula shows alone.
    let hidden_fence = |k: usize| layout.maths.iter().any(|r| r.hidden && math[r.formula].fence && math[r.formula].first <= k && k <= math[r.formula].last);
    layout.card_hidden = card.is_some()
        && layout.maths.iter().any(|r| r.hidden && math[r.formula].fence)
        && layout.plan.units.iter().enumerate().all(|(k, u)| !matches!(u.style.kind, LineKind::Code { .. }) || hidden_fence(k));
    layout.height = y;
    layout.card = card;
    layout.figures = figures;
}

/// The display formulas' rows of `plan` from what they show (see [`MathRow`]), not yet placed.
fn math_rows(plan: &BlockPlan, formulas: &[FormulaState], m: &Measure) -> Vec<MathRow> {
    let pad = atom::display_pad(m.style);
    let em = f32::from(m.style.body_size);
    let body = f32::from(m.style.line_height(LineKind::Paragraph));
    plan.math
        .iter()
        .zip(formulas)
        .enumerate()
        .filter(|(_, (r, _))| r.display)
        .map(|(formula, (r, state))| {
            let style = plan.units[r.first].style;
            let left = f32::from(m.style.inset(LineStyle { kind: LineKind::Paragraph, ..style }));
            let render = state.shown.formula.clone();
            let size = render.as_deref().map_or((0.0, 0.0), |f| atom::fit(f, (m.width - left).max(1.0)));
            let height = match (&render, &state.shown.error) {
                (Some(_), _) => size.1.ceil() + 2.0 * pad,
                // Never rendered and failing: its source shows, and the row holds the error.
                (None, Some(_)) => body + 2.0 * pad,
                (None, None) => atom::estimated_row(&r.tex, em, pad),
            };
            let size = if render.is_some() { size } else { ((m.width - left).min(atom::estimate_width(&r.tex, em)), height - 2.0 * pad) };
            MathRow {
                formula,
                render,
                error: state.shown.error.as_ref().map(|e| shown_note(e, m.display)),
                revealed: state.revealed,
                hidden: state.hides_source(),
                height,
                size,
                rect: Rect::default(),
                area: 0.0..0.0,
            }
        })
        .collect()
}

/// `display` shaped at `size`, wrapped at `wrap`, with `runs`, the code classes' colours `code` and over them the
/// host's text colours `host` (both unit-relative): the shaped line and its rows.
#[allow(clippy::too_many_arguments)]
fn shape(
    display: &DisplayUnit,
    runs: Vec<TextRun>,
    code: &[(usize, usize, CodeClass)],
    host: &[HostText],
    size: gpui::Pixels,
    wrap: f32,
    m: &Measure,
) -> (Rc<WrappedLine>, SmallVec<[Row; 2]>, Vec<TextRun>) {
    let code: SmallVec<[(Range<usize>, Hsla); 8]> = code
        .iter()
        .map(|&(a, b, c)| (display.to_display(a, Bias::Right)..display.to_display(b, Bias::Left), m.style.code_classes[c as usize]))
        .filter(|(r, _)| r.start < r.end)
        .collect();
    let runs = crate::style::with_text_colours(runs, &code);
    let host: SmallVec<[(Range<usize>, Hsla); 1]> = host
        .iter()
        .map(|&(a, b, c)| (display.to_display(a, Bias::Right)..display.to_display(b, Bias::Left), colour_of(c)))
        .filter(|(r, _)| r.start < r.end)
        .collect();
    let runs = crate::style::with_text_colours(runs, &host);
    let shown = shown_text(&display.text, m.display);
    let shaped = m
        .text_system
        .shape_text(SharedString::from(shown), size, &runs, Some(px(wrap)), None)
        .ok()
        .and_then(|mut lines| (!lines.is_empty()).then(|| Rc::new(lines.swap_remove(0))))
        .unwrap_or_default();
    let rows = rows_of(&shaped);
    (shaped, rows, runs)
}

/// The ascent and descent of a unit's text: the shaped line's, or with no glyph in it (GPUI measures an empty line
/// as 0 and 0) the font's at `size`, so an empty line's caret, baseline and bullet don't move when a letter is typed.
/// Both positive, as a shaped line's are; a font's descent is below the baseline, negative.
fn metrics(shaped: Option<&WrappedLine>, font: gpui::FontId, size: gpui::Pixels, m: &Measure) -> (f32, f32) {
    shaped
        .map(|s| (f32::from(s.ascent()), f32::from(s.descent())))
        .filter(|(a, d)| a + d > 0.0)
        .unwrap_or_else(|| (m.text_system.ascent(font, size).into(), -f32::from(m.text_system.descent(font, size))))
}

/// What a table row in a grid is laid out with: its table, the geometry, its index in the table, and the rows
/// already decorated and cells already shaped it may reuse, with the frame they're used in.
struct RowIn<'a> {
    table: &'a TablePlan,
    geometry: &'a TableGeometry,
    row: usize,
    preps: &'a mut RowPreps,
    cells: &'a mut CellCache,
    frame: u64,
}

/// A table row decorated and cut into its cells, before any column width (`e6/tables.md` §4.3): what a change of
/// the table's widths reuses, so that it only places the row's cells and reshapes the ones whose width moved.
#[derive(Debug)]
struct RowPrep {
    display: DisplayUnit,
    /// Per cell: its content (unit-relative), its slice of the row's display line, and the hash of that slice with
    /// the host's colours over it.
    cells: SmallVec<[(Range<usize>, DisplayLine, u64); 8]>,
}

/// Decorated rows by their unit key without the grid's part, with the frame each was last used in.
type RowPreps = HashMap<UnitKey, (Rc<RowPrep>, u64)>;

/// Unit `i`'s display unit, block-relative, with `extra` concealed, and its source text.
#[allow(clippy::too_many_arguments)]
fn decorate(doc: &Text, start: usize, block: &TopBlock, plan: &BlockPlan, i: usize, reveal: &Reveal, extra: &Extra) -> (DisplayUnit, String) {
    let u = &plan.units[i];
    let lines = &plan.lines[u.lines.clone()];
    let range = u.src.start..(u.src.end + u.term).min(block.len());
    let mode = if plan.source { ViewMode::Source } else { ViewMode::Page };
    let inline = InlineDecorations::for_lines(doc, start, block, reveal, lines, u.context, mode);
    let text = doc.slice_to_string(start + range.start..start + range.end);
    let shown = shown_prefixes(lines, start, block, reveal, plan.source);
    let display = DisplayUnit::new(conceal::display_lines(&text, range.start, block, &shown, &inline, &plan.joins[u.lines.clone()], plan.source, extra));
    (display, text)
}

/// `lines` with each prefix cut to what hides under `reveal`: a line whose marker shows as its source (W10) hides
/// only what comes before the marker, so the conceal map maps the marker's bytes to what shows. Borrowed when no
/// line's marker shows, and always in source, where nothing hides.
fn shown_prefixes<'a>(lines: &'a [LineInfo], start: usize, block: &TopBlock, reveal: &Reveal, source: bool) -> std::borrow::Cow<'a, [LineInfo]> {
    let cut: SmallVec<[usize; 2]> = lines.iter().map(|l| if source { l.prefix } else { hidden_prefix(block, l, start, reveal) }).collect();
    if lines.iter().zip(&cut).all(|(l, &c)| c == l.prefix) {
        return std::borrow::Cow::Borrowed(lines);
    }
    std::borrow::Cow::Owned(lines.iter().zip(cut).map(|(l, prefix)| LineInfo { prefix, ..*l }).collect())
}

/// Table row `i` decorated and cut into `cells` (unit-relative contents).
#[allow(clippy::too_many_arguments)]
fn prep_row(doc: &Text, start: usize, block: &TopBlock, plan: &BlockPlan, i: usize, reveal: &Reveal, key: &UnitKey, cells: &[Range<usize>]) -> RowPrep {
    let u = &plan.units[i];
    let display = decorate(doc, start, block, plan, i, reveal, &Extra::default()).0.rebase(u.src.start);
    let line = &display.lines[0];
    let cells = cells
        .iter()
        .map(|content| {
            let sub = line.slice(content.start - line.src.start..content.end - line.src.start);
            let host: SmallVec<[HostText; 1]> = key.host.iter().filter(|h| h.0 < content.end && h.1 > content.start).copied().collect();
            let hash = foldhash::fast::FixedState::with_seed(2).hash_one((&sub.text, &sub.marks, sub.map.hidden(), sub.map.widgets(), &sub.src, &host));
            (content.clone(), sub, hash)
        })
        .collect();
    RowPrep { display, cells }
}

/// Decorates and shapes unit `i` of `plan` (in `block`, starting at `start` in `doc`); a table row in a grid
/// (`grid`) as its cells. `formulas` says what each of the plan's formulas shows (`atom.rs`).
#[allow(clippy::too_many_arguments)]
fn lay_out_unit(
    key: UnitKey,
    doc: &Text,
    start: usize,
    block: &TopBlock,
    plan: &BlockPlan,
    i: usize,
    grid: Option<RowIn>,
    reveal: &Reveal,
    formulas: &[FormulaState],
    m: &Measure,
) -> UnitLayout {
    let u = &plan.units[i];
    if let Some(RowIn { table, geometry, row: r, preps, cells, frame }) = grid
        && !u.collapsed
        && !table.cells[r].is_empty()
    {
        let prep_key = UnitKey { grid: 0, ..key.clone() };
        let prep = match preps.get_mut(&prep_key) {
            Some((prep, used)) => {
                *used = frame;
                prep.clone()
            }
            None => {
                let prep = Rc::new(prep_row(doc, start, block, plan, i, reveal, &key, &table.cells[r]));
                preps.insert(prep_key, (prep.clone(), frame));
                prep
            }
        };
        return lay_out_row(key, &prep, u, geometry, r == 0, m, cells, frame);
    }
    let style = m.style;
    let kind = u.style.kind;
    let is_code = matches!(kind, LineKind::Code { .. });
    let size = style.font_size(kind);
    let line_height: f32 = style.line_height(kind).into();
    // The line-number gutter: the block's widest number in the code font, and half the card's padding after it. A
    // math fence is a formula, not code: no numbers.
    let number_gutter = if key.numbers > 0 && !plan.math_in(i).any(|(_, r)| r.fence) {
        let code_font = m.text_system.resolve_font(&gpui::font(style.code_font_family.clone()));
        let digit = m.text_system.advance(code_font, size, '0').map_or(f32::from(size) * 0.6, |s| s.width.into());
        (f32::from(key.numbers) * digit + f32::from(style.code_padding) / 2.0).ceil()
    } else {
        0.0
    };
    let inset: f32 = f32::from(style.inset(u.style)) + number_gutter;
    let right_pad: f32 = if is_code { style.code_padding.into() } else { 0.0 };
    let wrap = (m.width - inset - right_pad).max(f32::from(size));
    let base_font = style.base_font(kind);
    let font_id = m.text_system.resolve_font(&base_font);
    let space_width = m.text_system.advance(font_id, size, ' ').map_or(f32::from(size) / 4.0, |s| s.width.into());
    let cell_width = m.text_system.ch_advance(font_id, size).map_or(f32::from(size) / 2.0, f32::from);
    // Placeholders are shaped in the line's own font, whatever styles are over them, at the widths measured here.
    let placeholder_run = TextRun { len: 0, font: base_font.clone(), color: style.text, ..TextRun::default() };
    let mut measured: Option<Spaces> = None;
    let mut spaces = || *measured.get_or_insert_with(|| Spaces::measure(m.text_system, &placeholder_run, size));

    // The unit's lines decorated once; the display made again as atoms are added.
    let lines = &plan.lines[u.lines.clone()];
    let range = u.src.start..(u.src.end + u.term).min(block.len());
    let mode = if plan.source { ViewMode::Source } else { ViewMode::Page };
    let inline = InlineDecorations::for_lines(doc, start, block, reveal, lines, u.context, mode);
    let text = doc.slice_to_string(start + range.start..start + range.end);
    let joins = &plan.joins[u.lines.clone()];
    let shown = shown_prefixes(lines, start, block, reveal, plan.source);
    let make = |extra: &Extra| DisplayUnit::new(conceal::display_lines(&text, range.start, block, &shown, &inline, joins, plan.source, extra));

    // Formulas: an inline one is an atom as wide as its render; a display one's source hides while its row shows it.
    let mut extra = Extra::default();
    let mut arts: Vec<(Range<usize>, AtomArt)> = Vec::new();
    let mut failing: Vec<(Range<usize>, SharedString)> = Vec::new();
    // What the unit's line height is raised to fit: every inline formula's render, shown or revealed, so the caret
    // never changes it (I4).
    let mut tall: SmallVec<[PlacedAtom; 1]> = SmallVec::new();
    for (k, r) in plan.math_in(i) {
        let Some(state) = formulas.get(k) else { continue };
        if r.display {
            if state.hides_source() {
                extra.hides.push(r.span.clone());
            }
            continue;
        }
        if let Some(f) = &state.shown.formula {
            tall.push(PlacedAtom { display: 0..0, art: AtomArt::Formula(Some(f.clone())) });
        }
        if state.revealed {
            if let Some(error) = &state.shown.error {
                failing.push((r.span.clone(), shown_note(error, m.display)));
            }
            continue;
        }
        if !state.hides_source() {
            continue;
        }
        let width = state.shown.formula.as_ref().map_or_else(|| atom::estimate_width(&r.tex, f32::from(size)), |f| f32::from(f.size.width));
        extra.atoms.push((r.span.clone(), atom::placeholder(width, spaces(), false).0));
        arts.push((r.span.clone(), AtomArt::Formula(state.shown.formula.clone())));
    }
    let mut display = make(&extra);
    // `<sub>`/`<sup>` outside the caret: atoms holding their text shaped at 0.75 em.
    if !plan.source && !u.collapsed {
        let mut scripts = false;
        for (span, inner, sup) in scripts_in(block, u.src.clone(), |r| reveal.shows(&(start + r.start..start + r.end))) {
            let Some(line) = display.lines.iter().find(|l| l.src.start <= inner.start && inner.end <= l.src.end) else { continue };
            let piece = line.slice(inner.start - line.src.start..inner.end - line.src.start);
            let runs: Vec<TextRun> = conceal::flatten(&piece.marks, piece.text.len())
                .into_iter()
                .filter(|(r, _)| !r.is_empty())
                .map(|(r, styles)| style.text_run(u.style, &styles, r.len()))
                .collect();
            let small = atom::script_size(size);
            let shaped = m.text_system.shape_line(SharedString::from(shown_text(&piece.text, m.display)), small, &runs, None);
            let width = f32::from(shaped.width);
            extra.atoms.push((span.clone(), atom::placeholder(width, spaces(), false).0));
            arts.push((span, AtomArt::Script { line: Arc::new(shaped), shift: atom::script_shift(sup, f32::from(size)) }));
            scripts = true;
        }
        if scripts {
            display = make(&extra);
        }
    }
    // The display is block-relative until it's rebased below; the key's code and host colours are unit-relative.
    let at = u.src.start;
    let code: SmallVec<[(usize, usize, CodeClass); 4]> = key.code.iter().map(|&(a, b, c)| (a + at, b + at, c)).collect();
    let host: SmallVec<[HostText; 1]> = key.host.iter().map(|&(a, b, c)| (a + at, b + at, c)).collect();
    // A ticked task's text is struck; its marker shown as source (`- [x] `, W10, or in source mode) is not, as in
    // Obsidian.
    let done = matches!(kind, LineKind::Item { task: Some(true), .. });
    let shape_display = |display: &DisplayUnit| {
        let placeholders: SmallVec<[Range<usize>; 2]> = display.atoms().map(|(d, _)| d).collect();
        let markers: SmallVec<[Range<usize>; 1]> = if done {
            lines
                .iter()
                .zip(shown.iter())
                .filter(|(l, s)| s.prefix < l.prefix)
                .map(|(l, s)| display.to_display(l.start + s.prefix, Bias::Right)..display.to_display(l.start + l.prefix, Bias::Left))
                .collect()
        } else {
            SmallVec::new()
        };
        let runs: Vec<TextRun> = conceal::flatten(&display.marks, display.text.len())
            .into_iter()
            .filter(|(r, _)| !r.is_empty())
            .map(|(r, styles)| {
                let mut run = style.text_run(u.style, &styles, r.len());
                if placeholders.iter().any(|p| p.start <= r.start && r.end <= p.end) {
                    run.font = base_font.clone();
                }
                if markers.iter().any(|d| d.start <= r.start && r.end <= d.end) {
                    run.strikethrough = None;
                }
                run
            })
            .collect();
        shape(display, runs, &code, &host, size, wrap, m)
    };
    let collapsed = u.collapsed || display.collapsed();
    let mut shaped_now = (!collapsed).then(|| shape_display(&display));
    // A `<br>` with text after it on its line ends its row: the room left on the row becomes a placeholder, one
    // break at a time, each shaped before the next is measured.
    if !collapsed && !plan.source {
        let breaks: Vec<usize> = display.widgets().filter(|(_, _, w)| *w == InlineWidget::LineBreak).map(|(_, src, _)| src.start).collect();
        for p in breaks {
            let Some((shaped, rows, _)) = &shaped_now else { break };
            let d = display.to_display(p, Bias::Right);
            let r = rows.partition_point(|row| row.start <= d).saturating_sub(1);
            if rows[r].start == d {
                continue;
            }
            let x = f32::from(shaped.unwrapped_layout.x_for_index(d)) - rows[r].x;
            extra.atoms.push((p..p, atom::break_placeholder(wrap - x, spaces())));
            arts.push((p..p, AtomArt::Break));
            display = make(&extra);
            shaped_now = Some(shape_display(&display));
        }
    }
    // Where a display formula's source hides, the unit keeps the rows that source takes shown (the caret in it, its
    // markers showing), so the caret entering it moves nothing (I4).
    let min_rows = if u.collapsed || plan.source {
        0
    } else {
        plan.math_in(i)
            .filter(|(_, r)| r.display && extra.hides.contains(&r.span))
            .map(|(_, r)| {
                let caret_in = Reveal::of_span(start + r.span.start..start + r.span.end);
                let inline = InlineDecorations::for_lines(doc, start, block, &caret_in, lines, u.context, mode);
                let shown = Extra { hides: extra.hides.iter().filter(|h| **h != r.span).cloned().collect(), atoms: extra.atoms.clone() };
                let display = DisplayUnit::new(conceal::display_lines(&text, range.start, block, lines, &inline, joins, plan.source, &shown));
                if display.collapsed() { 0 } else { shape_display(&display).1.len() }
            })
            .max()
            .unwrap_or(0)
    };
    // A heading's marker shown as its source widens its first row (W10): the unit keeps the rows its text takes with
    // the marker shown, so the caret on a heading (which shows its `#`s anywhere on the line) never changes a height
    // (I4); the text rewraps within them. One row with room left for the marker needs no second shaping. List, task
    // and quote markers keep no rows: they show only with the caret inside them, and a spare row under every line
    // that only just fits drawn cost more than that line rewrapping while the caret is in its marker.
    let marker_rows = if collapsed || plan.source {
        0
    } else {
        let hidden: SmallVec<[Range<usize>; 1]> = lines
            .iter()
            .filter_map(|l| line_marker(block, l))
            .filter(|(_, kind)| *kind == MarkerKind::Heading)
            .map(|(r, _)| start + r.start..start + r.end)
            .filter(|r| !reveal.shows(r))
            .collect();
        let advance = |c: char| m.text_system.advance(font_id, size, c).map_or(f32::from(size) / 2.0, |s| f32::from(s.width));
        let fits = |shaped: &WrappedLine| {
            let wider: f32 = hidden.iter().flat_map(|r| doc.slice_to_string(r.clone()).chars().collect::<SmallVec<[char; 8]>>()).map(advance).sum();
            f32::from(shaped.unwrapped_layout.width) + wider + space_width <= wrap
        };
        match &shaped_now {
            _ if hidden.is_empty() => 0,
            Some((shaped, rows, _)) if rows.len() == 1 && fits(shaped) => 1,
            _ => {
                let all = reveal.and_shown(hidden);
                let inline = InlineDecorations::for_lines(doc, start, block, &all, lines, u.context, mode);
                let shown = shown_prefixes(lines, start, block, &all, false);
                let display = DisplayUnit::new(conceal::display_lines(&text, range.start, block, &shown, &inline, joins, false, &extra));
                if display.collapsed() { 0 } else { shape_display(&display).1.len() }
            }
        }
    };
    let min_rows = min_rows.max(marker_rows);
    // Source draws no gutter: the bullet, the number and the task's box are text; nor does an item whose own marker
    // shows as its source (W10). A quote's `>` shown on an item's line (`- > q`) leaves the bullet drawn.
    let marker_shown = lines
        .first()
        .zip(shown.first())
        .is_some_and(|(l, s)| s.prefix < l.prefix && line_marker(block, l).is_some_and(|(_, kind)| kind == MarkerKind::ListBullet));
    let gutter = (!u.collapsed && !plan.source && !marker_shown).then(|| gutter(&display, block, &text, range.start, m)).flatten();
    let placed: SmallVec<[PlacedAtom; 1]> = display
        .atoms()
        .filter_map(|(d, src)| Some(PlacedAtom { display: d, art: arts.iter().find(|(s, _)| *s == src)?.1.clone() }))
        .collect();
    let errors = failing
        .into_iter()
        .map(|(src, error)| (display.to_display(src.start, Bias::Right)..display.to_display(src.end, Bias::Left), error))
        .collect();
    let display = display.rebase(u.src.start);
    let gutter = gutter.map(|g| match g {
        Gutter::Checkbox { checked, src } => Gutter::Checkbox { checked, src: src.start - u.src.start..src.end - u.src.start },
        marker => marker,
    });
    let (shaped, rows, _runs) = match shaped_now {
        Some((shaped, rows, runs)) => (Some(shaped), rows, runs),
        None => (None, SmallVec::new(), Vec::new()),
    };
    // A formula taller than the line raises the unit's line height: from the renders and the line's font (shaped
    // alone, so what the caret reveals doesn't count), never the caret.
    let line_height = if tall.is_empty() || shaped.is_none() {
        line_height
    } else {
        let reference = m.text_system.shape_line("x".into(), size, &[TextRun { len: 1, ..placeholder_run.clone() }], None);
        atom::raised_line_height(line_height, f32::from(reference.ascent), f32::from(reference.descent), &tall)
    };
    let (ascent, descent) = metrics(shaped.as_deref(), font_id, size, m);
    let text_height = (ascent + descent).min(line_height);
    UnitLayout {
        key,
        display,
        shaped,
        rows,
        line_height,
        inset,
        space_width,
        cell_width,
        text_height,
        ascent,
        descent,
        gutter,
        align: TextAlign::Left,
        align_width: 0.0,
        row: None,
        atoms: placed,
        number: plan.numbers[i].0.filter(|_| number_gutter > 0.0),
        number_gutter,
        min_rows,
        errors,
        #[cfg(test)]
        text_colours: colours_of(&_runs),
        #[cfg(test)]
        text_struck: struck_of(&_runs),
    }
}

/// The `<sub>`/`<sup>` spans inside unit source `src` that show as atoms (`atom.rs`): not revealed (`revealed`
/// says which ranges show their markers), on one line, holding no formula, script or `<br>`. Each with its text
/// between the tags and whether it's sup.
fn scripts_in(block: &TopBlock, src: Range<usize>, revealed: impl Fn(&Range<usize>) -> bool) -> Vec<(Range<usize>, Range<usize>, bool)> {
    let spans = block.spans();
    let from = spans.partition_point(|s| s.range.start < src.start);
    let inside = &spans[from..spans.partition_point(|s| s.range.start <= src.end).max(from)];
    let mut out = Vec::new();
    for (j, s) in inside.iter().enumerate() {
        let sup = match s.kind {
            SpanKind::Sub => false,
            SpanKind::Sup => true,
            _ => continue,
        };
        if s.range.end > src.end || revealed(&s.range) {
            continue;
        }
        let within = |t: &&pile_markdown::syntax::Span| s.range.start <= t.range.start && t.range.end <= s.range.end;
        let nested = inside[j + 1..].iter().take_while(|t| t.range.start < s.range.end).filter(within).any(|t| {
            matches!(t.kind, SpanKind::Sub | SpanKind::Sup | SpanKind::InlineMath | SpanKind::DisplayMath | SpanKind::BreakTag)
        });
        let tag = |t: &&pile_markdown::syntax::Span| t.kind == SpanKind::Marker(MarkerKind::Tag);
        let open = inside[j..].iter().filter(within).filter(tag).find(|t| t.range.start == s.range.start);
        let close = inside[j..].iter().filter(within).filter(tag).find(|t| t.range.end == s.range.end && t.range.start > s.range.start);
        let (Some(open), Some(close)) = (open, close) else { continue };
        if nested || open.range.end > close.range.start {
            continue;
        }
        out.push((s.range.clone(), open.range.end..close.range.start, sup));
    }
    out
}

/// Shaped table cells by content and width (see [`CellLayout`]), with the frame each was last used in.
type CellCache = HashMap<u64, (Rc<UnitLayout>, u64)>;

/// A table row as the grid's cells (`e6/tables.md` §4.1): each cell's content cut out of the row's display line
/// with a conceal map of its own, shaped in the body font (the header in the heading weight), wrapped at its
/// column's text width and aligned in it; the row as tall as its tallest cell. A cell already shaped with the same
/// content, styles and width (in this row or any other) is reused from `cache`, so a keystroke that moves one
/// column's width reshapes that column's cells and not the table.
#[allow(clippy::too_many_arguments)]
fn lay_out_row(
    key: UnitKey,
    prep: &RowPrep,
    u: &UnitPlan,
    geometry: &TableGeometry,
    header: bool,
    m: &Measure,
    cache: &mut CellCache,
    frame: u64,
) -> UnitLayout {
    let style = m.style;
    let size = style.body_size;
    let line_height: f32 = style.cell_line_height().into();
    let (pad_x, pad_y) = (f32::from(style.table_cell_padding.0), f32::from(style.table_cell_padding.1));
    let font_id = m.text_system.resolve_font(&style.base_font(LineKind::Paragraph));
    let space_width = m.text_system.advance(font_id, size, ' ').map_or(f32::from(size) / 4.0, |s| s.width.into());
    // A cell's end takes a `0` of the font its text is shaped in: the header row's in the heading weight.
    let mut cell_font = style.base_font(LineKind::Paragraph);
    if header {
        cell_font.weight = style.heading_weight;
    }
    let cell_font_id = m.text_system.resolve_font(&cell_font);
    let cell_width = m.text_system.ch_advance(cell_font_id, size).map_or(f32::from(size) / 2.0, f32::from);
    let mut laid: SmallVec<[CellLayout; 8]> = SmallVec::new();
    for (c, (content, sub, hash)) in prep.cells.iter().enumerate().take(geometry.columns()) {
        let inner = geometry.inner(c, pad_x);
        let align = geometry.aligns[c];
        let cell_key = foldhash::fast::FixedState::with_seed(3).hash_one((hash, header, inner.to_bits(), align as u8, u.style, m.epoch));
        let unit = match cache.get_mut(&cell_key) {
            Some((unit, used)) => {
                *used = frame;
                unit.clone()
            }
            None => {
                let host: SmallVec<[HostText; 1]> = key.host.iter().filter(|h| h.0 < content.end && h.1 > content.start).copied().collect();
                let cell = DisplayUnit::new([sub.clone()]);
                let runs: Vec<TextRun> = conceal::flatten(&cell.marks, cell.text.len())
                    .into_iter()
                    .filter(|(r, _)| !r.is_empty())
                    .map(|(r, styles)| style.cell_run(u.style, header, &styles, r.len()))
                    .collect();
                let (shaped, rows, _runs) = shape(&cell, runs, &[], &host, size, inner.max(f32::from(size)), m);
                let (ascent, descent) = metrics(Some(&*shaped), cell_font_id, size, m);
                let text_height = (ascent + descent).min(line_height);
                let unit = Rc::new(UnitLayout {
                    key: key.clone(),
                    display: cell,
                    shaped: Some(shaped),
                    rows,
                    line_height,
                    inset: 1.0 + pad_x,
                    space_width,
                    cell_width,
                    text_height,
                    ascent,
                    descent,
                    gutter: None,
                    align,
                    align_width: inner,
                    row: None,
                    atoms: SmallVec::new(),
                    number: None,
                    number_gutter: 0.0,
                    min_rows: 0,
                    errors: SmallVec::new(),
                    #[cfg(test)]
                    text_colours: colours_of(&_runs),
                    #[cfg(test)]
                    text_struck: struck_of(&_runs),
                });
                cache.insert(cell_key, (unit.clone(), frame));
                unit
            }
        };
        laid.push(CellLayout { content: content.clone(), x: geometry.xs[c], unit });
    }
    let rows = laid.iter().map(|c| c.unit.rows()).max().unwrap_or(1).max(1);
    let height = rows as f32 * line_height + row_chrome(style);
    let (text_height, ascent, descent) = laid.first().map_or((line_height, line_height * 0.8, line_height * 0.2), |c| (c.unit.text_height, c.unit.ascent, c.unit.descent));
    let inset: f32 = style.inset(u.style).into();
    let row = RowCells { cells: laid, height, pad_y, header };
    UnitLayout {
        key,
        display: prep.display.clone(),
        shaped: None,
        rows: SmallVec::new(),
        line_height,
        inset,
        space_width,
        cell_width,
        text_height,
        ascent,
        descent,
        gutter: None,
        align: TextAlign::Left,
        align_width: 0.0,
        row: Some(Box::new(row)),
        atoms: SmallVec::new(),
        number: None,
        number_gutter: 0.0,
        min_rows: 0,
        errors: SmallVec::new(),
        #[cfg(test)]
        text_colours: Vec::new(),
        #[cfg(test)]
        text_struck: Vec::new(),
    }
}

/// The colours of shaped `runs`: (display range, colour) per run, in order.
#[cfg(test)]
fn colours_of(runs: &[TextRun]) -> Vec<(Range<usize>, Hsla)> {
    let mut at = 0;
    runs.iter()
        .map(|r| {
            at += r.len;
            (at - r.len..at, r.color)
        })
        .collect()
}

/// The display ranges of shaped `runs` that are struck through, per run, in order.
#[cfg(test)]
fn struck_of(runs: &[TextRun]) -> Vec<Range<usize>> {
    let mut at = 0;
    runs.iter()
        .filter_map(|r| {
            at += r.len;
            r.strikethrough.is_some().then(|| at - r.len..at)
        })
        .collect()
}

/// The text a unit shapes: its display text, or what `transform` makes of it. A transform must keep the length and
/// every char boundary, so every offset into what is shown is the real one; one that doesn't is a host bug, caught in
/// debug builds, and the real text shows instead.
fn shown_text(text: &str, transform: Option<&DisplayTransform>) -> String {
    let Some(transform) = transform else { return text.to_string() };
    let shown = transform(text);
    let same_shape = shown.len() == text.len() && text.char_indices().all(|(i, _)| shown.is_char_boundary(i));
    debug_assert!(same_shape, "a display transform changed the text's shape: {text:?} -> {shown:?}");
    if same_shape { shown } else { text.to_string() }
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
    let style = m.style;
    let font = style.base_font(LineKind::Paragraph);
    if !ordered {
        let x_height = f32::from(m.text_system.x_height(m.text_system.resolve_font(&font), style.body_size));
        return Some(Gutter::Bullet { shape: BulletShape::at_depth(first.style.list_depth), x_height });
    }
    let spans = block.spans();
    let from = spans.partition_point(|s| s.range.start < first.src.start);
    let bullet = spans[from..]
        .iter()
        .take_while(|s| s.range.start < prefix_end)
        .filter(|s| s.kind == SpanKind::Marker(MarkerKind::ListBullet) && s.range.end <= prefix_end)
        .last()?;
    let label = text.get(bullet.range.start - base..bullet.range.end - base)?.trim().to_string();
    let run = TextRun { len: label.len(), font, color: style.list_marker, ..TextRun::default() };
    Some(Gutter::Marker(Box::new(m.text_system.shape_line(label.into(), style.body_size, &[run], None))))
}
