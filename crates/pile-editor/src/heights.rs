//! Block heights (D12): a pixel height per top-level block, in a `SumTree` aligned by index with
//! `Syntax`'s block tree, so y ↔ block queries are O(log n) without laying out the document.
//!
//! A block's height is an estimate from [`HeightOracle`] until the element lays it out and calls
//! [`HeightTree::set_measured`]. An edited block keeps its measured pixels, marked stale, until it is measured
//! again: CM6's `HeightMapText.replace` rule at block granularity (`e3/layout.md` §3.3), without which every
//! keystroke would flash the block to its estimate.
//!
//! Byte offsets stay in `Syntax`; this tree holds only heights and the ids that keep them across a splice.

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::HashMap;

use pile_markdown::{LineBreaks, Text};
use pile_markdown::decoration::{LineKind, line_infos};
use pile_markdown::syntax::{BlockId, BlockKind, MarkerKind, Reparse, SpanKind, Syntax, TopBlock};
use sum_tree::{Bias, ContextLessSummary, Dimension, Dimensions, Item, SeekTarget, SumTree};


/// Below this change a measurement doesn't count as moving anything (`e3/layout.md` §3.3: a device pixel; CM6
/// uses 1e-3 for its flag and > 1 px for scroll correction, `editorview.ts:490`).
const MEASURE_EPSILON: f64 = 0.5;

/// A line kind's metrics in the current style.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetrics {
    pub line_height: f32,
    /// The advance of a representative glyph of the kind's font.
    pub char_width: f32,
}

/// Estimates a block's height before it is laid out (`e3/layout.md` §3.4, after CM6 `heightmap.ts:12-75`):
/// `Σ_lines rows(line) · line_height(kind) + block_spacing`, with
/// `rows = max(1, ceil(visible_chars · char_width(kind) / (wrap_width − indent)))`.
///
/// Only the parse feeds it (I4): no reveal state, so moving the caret never changes an estimate. The host sets
/// the fields from its style and its config, and calls [`HeightTree::reestimate`] when they change (a new style
/// epoch, a new line-break mode, or a wrap-width change larger than a body character, CM6 `viewstate.ts:337`).
#[derive(Clone, Debug, PartialEq)]
pub struct HeightOracle {
    /// Paragraphs, list items, quotes, tables, definitions, blank lines and HTML.
    pub body: LineMetrics,
    /// Heading levels 1 to 6.
    pub headings: [LineMetrics; 6],
    /// Code blocks and frontmatter.
    pub code: LineMetrics,
    /// The text column's width; rows wrap at it. `f32::INFINITY` for no wrapping.
    pub wrap_width: f32,
    /// The inset per level of quote or list nesting, which narrows the wrap width.
    pub indent: f32,
    /// Added once per block (D9: blocks own their spacing; there are no external margins).
    pub block_spacing: f32,
    /// Whether a paragraph's soft-broken lines show as rows of their own or flow as one (the editor's
    /// `Config::line_breaks`): rows are counted per display unit, as layout makes them.
    pub line_breaks: LineBreaks,
    /// The page start while the host's own frontmatter, block 0, is folded (D26): its lines before it are
    /// collapsed, but for the document's last, so a page that is all frontmatter keeps a caret row. The fold is
    /// D26's declared exception to I4: it follows the caret, but only when the caret crosses the frontmatter's edge.
    pub fold: Option<usize>,
    /// Source mode (`Config::shows_source`): every line has a height and every character counts, prefix and
    /// markers included, one row per source line.
    pub source: bool,
    /// A table row's height in the grid besides its text: the cell padding and its rule (`e6/tables.md` §4.4).
    pub table_row: f32,
    /// A grid column's width besides its text: the cell padding and its rule.
    pub table_column: f32,
    /// What a grid takes besides its rows: its margins and its top rule.
    pub table_frame: f32,
    /// Whether image rows are drawn (the host gave an image source), and the padding above, below and between
    /// their images (`figure.rs`).
    pub images: bool,
    pub image_pad: f32,
    /// Whether display formulas get rows of their own (page mode with renders, `atom.rs`), the em they render at
    /// and their row's padding.
    pub math: bool,
    pub math_em: f32,
    pub math_pad: f32,
}

impl HeightOracle {
    /// One metric for every kind, no indent and no spacing: the oracle of a single-font document.
    pub fn uniform(line_height: f32, char_width: f32, wrap_width: f32) -> HeightOracle {
        let m = LineMetrics { line_height, char_width };
        HeightOracle {
            body: m,
            headings: [m; 6],
            code: m,
            wrap_width,
            indent: 0.0,
            block_spacing: 0.0,
            line_breaks: LineBreaks::Shown,
            fold: None,
            source: false,
            table_row: 0.0,
            table_column: 0.0,
            table_frame: 0.0,
            images: false,
            image_pad: 0.0,
            math: false,
            math_em: 0.0,
            math_pad: 0.0,
        }
    }

    /// The page start when `block`, at `start`, is the folded frontmatter.
    pub fn folds(&self, start: usize, block: &TopBlock) -> Option<usize> {
        self.fold.filter(|_| start == 0 && block.kind() == BlockKind::Frontmatter)
    }

    pub fn metrics(&self, kind: LineKind) -> LineMetrics {
        match kind {
            LineKind::Heading(level) => self.headings[usize::from(level.clamp(1, 6)) - 1],
            LineKind::Code { .. } | LineKind::Frontmatter => self.code,
            LineKind::Paragraph
            | LineKind::Item { .. }
            | LineKind::Html
            | LineKind::Table
            | LineKind::Rule
            | LineKind::Definitions
            | LineKind::Blank => self.body,
        }
    }

    /// The estimated height of `block`, which starts at `start` in `doc`.
    ///
    /// Rows come per display unit, as layout makes them (`e3/layout.md` §1.1): a source line, or a paragraph's
    /// lines joined at soft breaks. A line the parse alone hides whole (a setext underline, a table's delimiter
    /// row) is collapsed and takes no height (§1.5). Visible characters leave out the container prefix and every
    /// marker but a definition's label: the markers hidden by default, as most of a document shows them. In source
    /// mode nothing collapses and every character counts. One pass over the block's lines and spans: a list of
    /// thousands of items is one block.
    pub fn estimate(&self, doc: &Text, start: usize, block: &TopBlock) -> f32 {
        if let Some(page) = self.folds(start, block) {
            // A row per line of the page in the block (blank lines past the one the frontmatter keeps), and the
            // caret row at the document's end when the page is all frontmatter.
            let text = doc.slice_to_string(start..start + block.len());
            let lines = line_infos(doc, start, block, &text, 0);
            let shown = lines.iter().filter(|l| l.start >= page).map(|l| self.metrics(l.style.kind).line_height).sum::<f32>();
            let last_row = block.len() == doc.len() && lines.last().is_some_and(|l| l.term > 0 || l.start < page);
            return shown + if last_row { self.body.line_height } else { 0.0 };
        }
        let text = doc.slice_to_string(start..start + block.len());
        let lines = line_infos(doc, start, block, &text, 0);
        let line_breaks = if self.source { LineBreaks::Shown } else { self.line_breaks };
        let joins = pile_markdown::decoration::soft_breaks(block, &lines, line_breaks);
        let spans = block.spans();
        let mut next_span = 0;
        let mut height = self.block_spacing;
        let mut chars = 0.0;
        let count = |a: usize, b: usize| text.get(a..b).map_or(0, |s| s.chars().count());
        // Image references, each counted in the unit its line ends; a unit's row at estimated sizes (`figure.rs`).
        let refs = if self.images { crate::figure::refs_of(block, &text) } else { Vec::new() };
        let (mut next_ref, mut images) = (0, 0);
        // Display formulas (a math fence, `$$…$$`), each with its source's last line and its row's estimate.
        let line_of = |pos: usize| lines.partition_point(|l| l.start <= pos).saturating_sub(1);
        let displays: Vec<(usize, f32)> = if self.math && !self.source {
            crate::atom::refs_of(block, line_of).into_iter().filter(|r| r.display).map(|r| (r.last, crate::atom::estimated_row(&r.tex, self.math_em, self.math_pad))).collect()
        } else {
            Vec::new()
        };
        let mut next_display = 0;
        for (n, line) in lines.iter().enumerate() {
            let before = next_ref;
            while refs.get(next_ref).is_some_and(|r| r.span.start < line.end + line.term) {
                next_ref += 1;
            }
            images += next_ref - before;
            let collapsed = !self.source && pile_markdown::decoration::parse_hidden(block, line);
            // A table row in the grid: as tall as its tallest cell, at equal column widths, the grid's frame above
            // its header (the line before the collapsed delimiter row).
            if !self.source && !collapsed && line.style.kind == LineKind::Table {
                let header = lines.get(n + 1).is_some_and(|l| l.style.kind == LineKind::Table && pile_markdown::decoration::parse_hidden(block, l));
                if header {
                    height += self.table_frame;
                }
                while spans.get(next_span).is_some_and(|s| s.range.start < line.start) {
                    next_span += 1;
                }
                let markers: Vec<&std::ops::Range<usize>> = spans[next_span..]
                    .iter()
                    .take_while(|s| s.range.start < line.end)
                    .filter(|s| matches!(s.kind, SpanKind::Marker(kind) if kind != MarkerKind::RefDefLabel))
                    .map(|s| &s.range)
                    .collect();
                height += self.table_row_height(&text, line, &markers);
                chars = 0.0;
                images = 0;
                continue;
            }
            if self.source {
                chars += count(line.start, line.end) as f32;
            } else if !collapsed {
                let content = line.start + line.prefix.min(line.end - line.start);
                while spans.get(next_span).is_some_and(|s| s.range.start < line.start) {
                    next_span += 1;
                }
                let hidden: usize = spans[next_span..]
                    .iter()
                    .take_while(|s| s.range.start < line.end)
                    .filter(|s| matches!(s.kind, SpanKind::Marker(kind) if kind != MarkerKind::RefDefLabel))
                    .map(|s| count(s.range.start.max(content), s.range.end.min(line.end)))
                    .sum();
                chars += count(content, line.end).saturating_sub(hidden) as f32;
            }
            if joins[n] {
                chars += 1.0;
                continue;
            }
            if !collapsed || chars > 0.0 {
                let metrics = self.metrics(line.style.kind);
                // In source the nesting shows as the prefix's own characters, not as an inset.
                let levels = if self.source { 0.0 } else { f32::from(line.style.quote_depth) + f32::from(line.style.list_depth) };
                let inset = self.indent * levels;
                let width = (self.wrap_width - inset).max(metrics.char_width);
                height += (chars * metrics.char_width / width).ceil().max(1.0) * metrics.line_height;
                height += crate::figure::estimated_height(images, width.max(1.0), self.image_pad);
            }
            // Display formulas whose source ends in this unit: their rows at estimated sizes (`atom.rs`).
            while displays.get(next_display).is_some_and(|d| d.0 <= n) {
                height += displays[next_display].1;
                next_display += 1;
            }
            chars = 0.0;
            images = 0;
        }
        // The virtual line under a final code block or table (row 139).
        if !self.source && start + block.len() == doc.len() && crate::layout::has_virtual_tail(block, &text) {
            height += self.body.line_height;
        }
        height
    }

    /// A grid row's estimated height (`e6/tables.md` §4.4): `rows = max_i ⌈chars_i · cw / (W/n − chrome)⌉` over its
    /// cells (split as every table command splits them), `chars_i` leaving out the markers in `markers`, plus the
    /// row's padding and rule.
    fn table_row_height(&self, text: &str, line: &pile_markdown::decoration::LineInfo, markers: &[&std::ops::Range<usize>]) -> f32 {
        let from = line.start + line.prefix.min(line.end - line.start);
        let row = text.get(from..line.end).unwrap_or("");
        let cells = pile_markdown::commands::table::split_cells(row).map(|s| s.cells).unwrap_or_default();
        let levels = f32::from(line.style.quote_depth) + f32::from(line.style.list_depth);
        let width = self.wrap_width - self.indent * levels - 1.0;
        let inner = (width / cells.len().max(1) as f32 - self.table_column).max(self.body.char_width);
        let count = |a: usize, b: usize| text.get(a..b).map_or(0, |s| s.chars().count());
        let rows = cells
            .iter()
            .map(|c| {
                let (a, b) = (from + c.content.start, from + c.content.end);
                let hidden: usize = markers.iter().filter(|m| m.start < b && m.end > a).map(|m| count(m.start.max(a), m.end.min(b))).sum();
                let chars = count(a, b).saturating_sub(hidden) as f32;
                (chars * self.body.char_width / inner).ceil().max(1.0)
            })
            .fold(1.0f32, f32::max);
        rows * self.body.line_height + self.table_row
    }
}

/// Where a block's height comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HeightState {
    Estimated,
    Measured,
    /// Measured, then the block (or the oracle) changed: the pixels stay until the next measurement.
    Stale,
}

#[derive(Clone, Debug)]
struct BlockHeight {
    id: BlockId,
    /// f64, as Zed's `ScrollOffset`: an f32 running sum loses sub-pixel precision in long documents
    /// (`e3/layout.md` §3.2).
    px: f64,
    state: HeightState,
}

#[derive(Clone, Copy, Debug, Default)]
struct HeightSummary {
    count: usize,
    height: f64,
}

impl ContextLessSummary for HeightSummary {
    fn zero() -> Self {
        HeightSummary::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.count += other.count;
        self.height += other.height;
    }
}

impl Item for BlockHeight {
    type Summary = HeightSummary;

    fn summary(&self, (): ()) -> HeightSummary {
        HeightSummary { count: 1, height: self.px }
    }
}

/// Seeks by block index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Index(usize);

impl Dimension<'_, HeightSummary> for Index {
    fn zero((): ()) -> Self {
        Index(0)
    }

    fn add_summary(&mut self, summary: &HeightSummary, (): ()) {
        self.0 += summary.count;
    }
}

/// The y of a position in the tree. f64 (heights are summed in it, `BlockHeight::px`).
#[derive(Clone, Copy, Debug, Default)]
struct Y(f64);

/// A y as the API takes it, compared with the tree's positions rounded to f32 as [`HeightTree::top_of`] rounds
/// them: so `block_at_y(top_of(i))` is `i` even when the rounding put the top a hair above the f64 boundary.
/// Rounding is monotonic, so the order is still the tree's. Heights are finite and non-negative by construction
/// ([`HeightTree::set_measured`] clamps), so `total_cmp` is the numeric order.
struct YTarget(f32);

impl SeekTarget<'_, HeightSummary, Dimensions<Y, Index>> for YTarget {
    fn cmp(&self, location: &Dimensions<Y, Index>, (): ()) -> Ordering {
        self.0.total_cmp(&(location.0.0 as f32))
    }
}

impl Dimension<'_, HeightSummary> for Y {
    fn zero((): ()) -> Self {
        Y(0.0)
    }

    fn add_summary(&mut self, summary: &HeightSummary, (): ()) {
        self.0 += summary.height;
    }
}

/// Every block's height, in `Syntax`'s block order.
#[derive(Clone)]
pub struct HeightTree {
    tree: SumTree<BlockHeight>,
}

impl std::fmt::Debug for HeightTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeightTree").field("len", &self.len()).field("total", &self.total()).finish()
    }
}

impl HeightTree {
    /// Estimates for every block of `syntax`, the parse of `doc`.
    pub fn new(syntax: &Syntax, doc: &Text, oracle: &HeightOracle) -> HeightTree {
        let tree = SumTree::from_iter(
            syntax.blocks().map(|(start, block)| estimated(oracle, doc, start, block)),
            (),
        );
        HeightTree { tree }
    }

    /// Follows `syntax` (the parse of `doc`) through `reparse`, its `last_reparse()`.
    ///
    /// Call it once for every `Syntax` installed, where it is installed: `last_reparse` describes one update
    /// only, so two transactions between frames would otherwise skip one (`e3/layout.md` §3.3, pitfall 5).
    /// Replaced blocks that keep their id keep their pixels: measured ones turn stale, estimated ones are
    /// estimated again (their text changed, and they aren't on screen, or they'd be measured). New ids get
    /// estimates. A full reparse (a parse of everything, or a background parse adopted) looks every block up by
    /// id.
    pub fn apply_reparse(&mut self, syntax: &Syntax, doc: &Text, reparse: &Reparse, oracle: &HeightOracle) {
        if reparse.full {
            self.rebuild(syntax, doc, oracle);
            return;
        }
        let mut cursor = self.tree.cursor::<Index>(());
        let mut tree = cursor.slice(&Index(reparse.old_blocks.start), Bias::Right);
        let removed = cursor.slice(&Index(reparse.old_blocks.end), Bias::Right);
        let suffix = cursor.suffix();
        drop(cursor);
        for index in reparse.new_blocks.clone() {
            let Some((start, block)) = syntax.block(index) else { break };
            let old = removed.iter().find(|h| h.id == block.id());
            tree.push(carried(old, oracle, doc, start, block), ());
        }
        tree.append(suffix, ());
        self.tree = tree;
        debug_assert_eq!(self.len(), syntax.len_blocks(), "height tree out of step with the blocks");
        debug_assert!(
            reparse.new_blocks.clone().all(|i| syntax.block(i).map(|(_, b)| b.id()) == self.item(i).map(|h| h.id)),
            "height tree ids out of step with the blocks in {:?}",
            reparse.new_blocks
        );
    }

    /// Realigns with `syntax` from scratch, keeping heights by block id (measured ones turn stale).
    ///
    /// For a `Syntax` installed without a `Reparse` describing it: `Syntax::update` past the synchronous parse
    /// limit returns an unparsed `Syntax` whose `last_reparse()` is `None`. When `last_reparse()` is `None` and
    /// [`HeightTree::len`] differs from `len_blocks()`, call this.
    pub fn rebuild(&mut self, syntax: &Syntax, doc: &Text, oracle: &HeightOracle) {
        let old: HashMap<BlockId, &BlockHeight> = self.tree.iter().map(|h| (h.id, h)).collect();
        let tree = SumTree::from_iter(
            syntax.blocks().map(|(start, block)| carried(old.get(&block.id()).copied(), oracle, doc, start, block)),
            (),
        );
        self.tree = tree;
    }

    /// Re-estimates every estimated block after the oracle changed; measured blocks turn stale and keep their
    /// pixels, so the scroll anchor lands closer than with CM6's discard (`e3/layout.md` §3.4).
    pub fn reestimate(&mut self, syntax: &Syntax, doc: &Text, oracle: &HeightOracle) {
        debug_assert_eq!(self.len(), syntax.len_blocks(), "height tree out of step with the blocks");
        let tree = SumTree::from_iter(
            self.tree.iter().zip(syntax.blocks()).map(|(h, (start, block))| match h.state {
                HeightState::Estimated => estimated(oracle, doc, start, block),
                HeightState::Measured | HeightState::Stale => BlockHeight { state: HeightState::Stale, ..h.clone() },
            }),
            (),
        );
        self.tree = tree;
    }

    /// Re-estimates a frontmatter block 0 after `oracle.fold` changed (D26), so the frame after a fold or an
    /// opening never shows the other state's height. Its measured pixels go: they were the other state's.
    pub fn refold(&mut self, syntax: &Syntax, doc: &Text, oracle: &HeightOracle) {
        let Some((start, block)) = syntax.block(0).filter(|(_, b)| b.kind() == BlockKind::Frontmatter) else { return };
        let mut cursor = self.tree.cursor::<Index>(());
        let mut tree = cursor.slice(&Index(0), Bias::Right);
        if cursor.item().is_none_or(|h| h.id != block.id()) {
            return;
        }
        tree.push(estimated(oracle, doc, start, block), ());
        cursor.next();
        tree.append(cursor.suffix(), ());
        drop(cursor);
        self.tree = tree;
    }

    /// Records block `index`'s laid-out height. Returns whether it moved by more than half a pixel, which is
    /// what the bounded layout loop iterates on (`e3/layout.md` §4.4).
    pub fn set_measured(&mut self, index: usize, px: f32) -> bool {
        debug_assert!(px.is_finite() && px >= 0.0, "measured height {px} for block {index}");
        let px = f64::from(px.max(0.0));
        let mut cursor = self.tree.cursor::<Index>(());
        let mut tree = cursor.slice(&Index(index), Bias::Right);
        let Some(old) = cursor.item() else {
            debug_assert!(false, "block {index} out of range ({} blocks)", self.len());
            return false;
        };
        let moved = (old.px - px).abs() > MEASURE_EPSILON;
        tree.push(BlockHeight { id: old.id, px, state: HeightState::Measured }, ());
        cursor.next();
        tree.append(cursor.suffix(), ());
        drop(cursor);
        self.tree = tree;
        moved
    }

    /// Block `index`'s height: measured, stale or estimated. 0 past the end.
    pub fn height(&self, index: usize) -> f32 {
        self.item(index).map_or(0.0, |h| h.px as f32)
    }

    /// Whether block `index`'s height is a measurement of its current layout (not an estimate, not stale).
    pub fn is_measured(&self, index: usize) -> bool {
        self.item(index).is_some_and(|h| h.state == HeightState::Measured)
    }

    /// The y of block `index`'s top; [`HeightTree::total`] for `index == len()`.
    pub fn top_of(&self, index: usize) -> f32 {
        let (start, _, _) = self.tree.find::<Dimensions<Index, Y>, _>((), &Index(index), Bias::Right);
        start.1.0 as f32
    }

    /// The block at `y` and its top. A y on a boundary belongs to the block below it, so zero-height blocks are
    /// never returned unless nothing follows them; a y above the document gives the first block, one past it the
    /// last (as `Syntax::block_at`). `(0, 0.0)` for no blocks.
    pub fn block_at_y(&self, y: f32) -> (usize, f32) {
        let (start, _, item) = self.tree.find::<Dimensions<Y, Index>, _>((), &YTarget(y.max(0.0)), Bias::Right);
        if item.is_some() {
            return (start.1.0, start.0.0 as f32);
        }
        match self.tree.last() {
            Some(last) => (self.len() - 1, (self.tree.summary().height - last.px) as f32),
            None => (0, 0.0),
        }
    }

    pub fn total(&self) -> f32 {
        self.tree.summary().height as f32
    }

    pub fn len(&self) -> usize {
        self.tree.summary().count
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn item(&self, index: usize) -> Option<&BlockHeight> {
        self.tree.find::<Index, _>((), &Index(index), Bias::Right).2
    }
}

fn estimated(oracle: &HeightOracle, doc: &Text, start: usize, block: &TopBlock) -> BlockHeight {
    BlockHeight { id: block.id(), px: f64::from(oracle.estimate(doc, start, block)), state: HeightState::Estimated }
}

/// The height of a reparsed block that was `old` (the replaced block with its id, if any).
fn carried(old: Option<&BlockHeight>, oracle: &HeightOracle, doc: &Text, start: usize, block: &TopBlock) -> BlockHeight {
    match old {
        Some(old) if old.state != HeightState::Estimated => {
            BlockHeight { id: block.id(), px: old.px, state: HeightState::Stale }
        }
        _ => estimated(oracle, doc, start, block),
    }
}
