//! A block's search text (`e7/modes-find.md` §3.2): what the page shows of it, cut into pieces a match never
//! crosses, each with a map back to the source.

use std::ops::Range;
use std::sync::OnceLock;

use crate::decoration::{InlineDeco, InlineDecorations, InlineWidget, LineInfo, LineKind, ViewMode, line_infos, parse_hidden, soft_breaks};
use crate::reveal::Reveal;
use crate::syntax::{MarkerKind, Node, NodeKind, SpanKind, TopBlock};
use crate::text::Text;

use super::SearchOptions;
use super::fold::Fold;

/// What a formula shows as in the visible text: one object replacement character, so the words on either side
/// don't join across it.
pub const FORMULA: char = '\u{FFFC}';

/// What a piece of search text is, which decides what a replacement may hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PieceKind {
    /// A paragraph, a list item's text, code, HTML, definitions, a frontmatter's properties; in source mode a whole
    /// block.
    Text,
    /// A heading's text: a line break in a replacement is refused.
    Heading,
    /// A table cell's text: a replacement is written as a cell takes it (`\|`, line breaks as spaces).
    Cell,
    /// A link's or image's destination (and title), hidden on the page.
    Address,
    /// A formula's TeX, hidden behind its render.
    Formula,
}

/// One stretch of a piece's text and the source it stands for, block-relative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seg {
    pub display: Range<usize>,
    pub source: Range<usize>,
    /// The display text is the source's bytes. Otherwise it is one character standing for the whole source: a
    /// formula ([`FORMULA`]), a soft break shown as a space (with the hidden whitespace and prefix around it), a
    /// shown line break (`\n`, its terminator), or a `<br>` breaking a line where it stands (`\n`, the tag).
    pub copy: bool,
}

/// A run of search text no match crosses: a leaf block's lines, a table cell, a hidden destination or a formula.
#[derive(Debug)]
pub struct Piece {
    pub(crate) text: String,
    pub(crate) kind: PieceKind,
    /// Inside a table cell (a cell's text, or a destination or formula in one).
    pub(crate) in_cell: bool,
    /// For hidden content: the block-relative range of the link, image or formula whose visible text shows it.
    pub(crate) owner: Option<Range<usize>>,
    /// Sorted by display and by source alike; sources are disjoint and non-empty.
    pub(crate) segs: Vec<Seg>,
    /// The case-folded and the canonical copy, made on the first query that needs them.
    pub(crate) folds: [OnceLock<Fold>; 2],
}

impl Piece {
    fn new(kind: PieceKind, in_cell: bool, owner: Option<Range<usize>>) -> Piece {
        Piece { text: String::new(), kind, in_cell, owner, segs: Vec::new(), folds: [OnceLock::new(), OnceLock::new()] }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn kind(&self) -> PieceKind {
        self.kind
    }

    /// Hidden content: a destination or a formula's TeX, which the page doesn't show as text.
    pub fn is_hidden(&self) -> bool {
        matches!(self.kind, PieceKind::Address | PieceKind::Formula)
    }

    pub fn in_cell(&self) -> bool {
        self.in_cell
    }

    /// The block-relative range of the span showing this hidden content (the link, image or formula).
    pub fn owner(&self) -> Option<Range<usize>> {
        self.owner.clone()
    }

    /// The block-relative source of the display range `display` (non-empty, on char boundaries of the text): from
    /// its first character's source start to its last's source end.
    pub fn to_source(&self, display: Range<usize>) -> Range<usize> {
        let first = &self.segs[self.segs.partition_point(|s| s.display.end <= display.start)];
        let last = &self.segs[self.segs.partition_point(|s| s.display.end < display.end)];
        let start = if first.copy { first.source.start + (display.start - first.display.start) } else { first.source.start };
        let end = if last.copy { last.source.start + (display.end - last.display.start) } else { last.source.end };
        start..end
    }

    /// The display text standing for the block-relative source `range`: each copied byte in it, and each standing
    /// character whose source lies wholly in it.
    pub fn display_text_of(&self, range: Range<usize>) -> String {
        let mut out = String::new();
        for seg in &self.segs {
            if seg.copy {
                let (a, b) = (seg.source.start.max(range.start), seg.source.end.min(range.end));
                if a < b {
                    let d = seg.display.start + (a - seg.source.start);
                    out.push_str(&self.text[d..d + (b - a)]);
                }
            } else if range.start <= seg.source.start && seg.source.end <= range.end {
                out.push_str(&self.text[seg.display.clone()]);
            }
        }
        out
    }

    fn copy(&mut self, range: Range<usize>, block_text: &str) {
        if range.start >= range.end {
            return;
        }
        let at = self.text.len();
        self.text.push_str(&block_text[range.clone()]);
        match self.segs.last_mut() {
            Some(last) if last.copy && last.source.end == range.start => {
                last.source.end = range.end;
                last.display.end = self.text.len();
            }
            _ => self.segs.push(Seg { display: at..self.text.len(), source: range, copy: true }),
        }
    }

    fn stand(&mut self, c: char, source: Range<usize>) {
        let at = self.text.len();
        self.text.push(c);
        self.segs.push(Seg { display: at..self.text.len(), source, copy: false });
    }
}

/// A block's search text: its pieces, block-relative, so it is cached by the block and placed where it is found.
#[derive(Debug, Default)]
pub struct BlockText {
    pub(crate) pieces: Vec<Piece>,
    /// An exact hash of every byte of the block it was made from ([`source_hash`]): what an index checks before
    /// reusing it for a block whose parse is equal but not shared (the parse's own hash leaves trailing whitespace
    /// out).
    pub(crate) source_hash: u64,
}

/// An exact hash of a block's bytes.
pub(crate) fn source_hash(text: &str) -> u64 {
    use std::hash::BuildHasher;
    foldhash::fast::FixedState::with_seed(0).hash_one(text)
}

/// Something in a line the walk doesn't copy: hidden text, a formula shown as [`FORMULA`], or a `<br>` that
/// breaks the line where it stands (its tag shown as `\n`).
#[derive(Clone, Debug)]
enum Cut {
    Atom(Range<usize>),
    Break(Range<usize>),
    Hide(Range<usize>),
}

impl Cut {
    fn range(&self) -> &Range<usize> {
        match self {
            Cut::Atom(r) | Cut::Break(r) | Cut::Hide(r) => r,
        }
    }

    fn order(&self) -> u8 {
        match self {
            Cut::Atom(_) => 0,
            Cut::Break(_) => 1,
            Cut::Hide(_) => 2,
        }
    }
}

impl BlockText {
    pub fn pieces(&self) -> &[Piece] {
        &self.pieces
    }

    /// The search text of `block`, starting at `start` in `doc`. In source mode the block's bytes, one piece; on
    /// the page the canonical display ([`Reveal::default`]: nothing revealed), so matches don't depend on the caret.
    pub fn build(doc: &Text, start: usize, block: &TopBlock, options: SearchOptions) -> BlockText {
        let text = doc.slice_to_string(start..start + block.len());
        let mut out = BlockText { pieces: Vec::new(), source_hash: source_hash(&text) };
        if options.source {
            let mut piece = Piece::new(PieceKind::Text, false, None);
            piece.copy(0..text.len(), &text);
            out.push(piece);
            return out;
        }
        Builder::new(doc, start, block, &text, options).build(&mut out);
        out
    }

    fn push(&mut self, piece: Piece) {
        if !piece.text.is_empty() {
            self.pieces.push(piece);
        }
    }
}

struct Builder<'a> {
    block: &'a TopBlock,
    text: &'a str,
    infos: Vec<LineInfo>,
    joins: Vec<bool>,
    /// Sorted by start, formulas first at a start.
    cuts: Vec<Cut>,
    /// The formulas' ranges, sorted and disjoint.
    atoms: Vec<Range<usize>>,
    /// The table cells' ranges, sorted.
    cells: Vec<Range<usize>>,
    /// The table rows (header included) as node indices, sorted by start.
    rows: Vec<usize>,
    /// The links' and images' ranges, sorted by start.
    links: Vec<Range<usize>>,
}

impl<'a> Builder<'a> {
    fn new(doc: &Text, start: usize, block: &'a TopBlock, text: &'a str, options: SearchOptions) -> Builder<'a> {
        let infos = line_infos(doc, start, block, text, 0);
        let joins = soft_breaks(block, &infos, options.line_breaks);
        let inline = InlineDecorations::for_lines(doc, start, block, &Reveal::default(), &infos, 0, ViewMode::Page);
        let spans = block.spans();
        let mut cuts: Vec<Cut> = Vec::new();
        for e in inline.set().entries() {
            match e.value {
                // Hidden syntax, and a task's box (a widget, not text).
                InlineDeco::Replace(None | Some(InlineWidget::Checkbox { .. })) if e.from < e.to => cuts.push(Cut::Hide(e.from..e.to)),
                InlineDeco::Replace(Some(InlineWidget::LineBreak)) => {
                    // The `<br>` ending where the break is: one of the spans just before it.
                    let k = spans.partition_point(|s| s.range.start < e.from);
                    let tag = spans[..k].iter().rev().take(4).find(|s| s.kind == SpanKind::BreakTag && s.range.end == e.from && s.range.start < s.range.end);
                    if let Some(tag) = tag {
                        cuts.push(Cut::Break(tag.range.clone()));
                    }
                }
                _ => {}
            }
        }
        let atoms: Vec<Range<usize>> =
            spans.iter().filter(|s| matches!(s.kind, SpanKind::InlineMath | SpanKind::DisplayMath) && s.range.start < s.range.end).map(|s| s.range.clone()).collect();
        cuts.extend(atoms.iter().cloned().map(Cut::Atom));
        cuts.sort_by_key(|c| (c.range().start, c.order()));
        let nodes = block.nodes();
        let cells = nodes.iter().filter(|n| n.kind == NodeKind::TableCell).map(|n| n.range.clone()).collect();
        let rows = (0..nodes.len()).filter(|&i| matches!(nodes[i].kind, NodeKind::TableHead | NodeKind::TableRow)).collect();
        let links = spans.iter().filter(|s| matches!(s.kind, SpanKind::Link | SpanKind::Image)).map(|s| s.range.clone()).collect();
        Builder { block, text, infos, joins, cuts, atoms, cells, rows, links }
    }

    fn nodes(&self) -> &'a [Node] {
        self.block.nodes()
    }

    /// The node a line's text belongs to, as [`soft_breaks`] finds it: the last node starting at or before the
    /// text's start, when it holds it.
    fn leaf(&self, line: &LineInfo) -> Option<usize> {
        let nodes = self.nodes();
        let at = line.start + line.prefix;
        let i = nodes.partition_point(|n| n.range.start <= at).checked_sub(1)?;
        (nodes[i].range.end > at).then_some(i)
    }

    fn in_cell(&self, range: &Range<usize>) -> bool {
        let k = self.cells.partition_point(|c| c.start <= range.start);
        k.checked_sub(1).is_some_and(|k| range.end <= self.cells[k].end)
    }

    /// The formula holding the source just before `pos` and reaching past it, if any.
    fn atom_across(&self, pos: usize) -> Option<&Range<usize>> {
        let k = self.atoms.partition_point(|r| r.start < pos);
        k.checked_sub(1).map(|k| &self.atoms[k]).filter(|r| r.end > pos)
    }

    /// A line holding a fence or a frontmatter delimiter: syntax, not text.
    fn syntax_line(&self, line: &LineInfo) -> bool {
        let spans = self.block.spans();
        let from = spans.partition_point(|s| s.range.start < line.start);
        spans[from..]
            .iter()
            .take_while(|s| s.range.start <= line.end)
            .any(|s| matches!(s.kind, SpanKind::Marker(MarkerKind::Fence | MarkerKind::Frontmatter)))
    }

    /// The ```` ```math ```` blocks: their range, each shown as a picture.
    fn math_blocks(&self) -> Vec<Range<usize>> {
        self.nodes()
            .iter()
            .filter(|n| n.kind == NodeKind::Code { fenced: true } && self.block.tex(&n.range).is_some())
            .map(|n| n.range.clone())
            .collect()
    }

    /// Copies `from..to` of one line into `piece`, leaving out what the cuts hide.
    fn walk(&self, piece: &mut Piece, from: usize, to: usize) {
        // A formula from an earlier line reaching into this one.
        let mut at = self.atom_across(from).map_or(from, |r| r.end.max(from));
        let first = self.cuts.partition_point(|c| c.range().start < from);
        for cut in &self.cuts[first..] {
            let r = cut.range();
            if r.start >= to {
                break;
            }
            if r.end <= at {
                continue;
            }
            match cut {
                Cut::Atom(_) | Cut::Break(_) if r.start >= at => {
                    piece.copy(at..r.start, self.text);
                    piece.stand(if matches!(cut, Cut::Atom(_)) { FORMULA } else { '\n' }, r.clone());
                }
                _ => piece.copy(at..r.start.max(at), self.text),
            }
            at = at.max(r.end);
        }
        piece.copy(at..to.max(at), self.text);
    }

    fn build(&self, out: &mut BlockText) {
        let math_blocks = self.math_blocks();
        let in_math_block = |line: &LineInfo| math_blocks.iter().any(|r| r.start <= line.start && line.end <= r.end);
        // The piece being built, the node its lines belong to, and its last line.
        let mut current: Option<(Piece, Option<usize>, usize)> = None;
        for (i, line) in self.infos.iter().enumerate() {
            let skip = line.style.kind == LineKind::Blank || parse_hidden(self.block, line) || self.syntax_line(line) || in_math_block(line);
            if skip || line.style.kind == LineKind::Table {
                if let Some((piece, ..)) = current.take() {
                    out.push(piece);
                }
                if !skip {
                    self.cells_of(line, out);
                }
                continue;
            }
            let leaf = self.leaf(line);
            let mut text_start = line.start + line.prefix.min(line.end - line.start);
            match current.as_mut() {
                Some((piece, l, last)) if leaf.is_some() && *l == leaf && *last + 1 == i => {
                    let prev = &self.infos[i - 1];
                    let joined = self.joins.get(i - 1).copied().unwrap_or(false);
                    if joined {
                        let rest = &self.text[text_start..line.end];
                        text_start += rest.len() - rest.trim_start_matches([' ', '\t']).len();
                    }
                    // A formula over the break stands for it too.
                    if self.atom_across(prev.end).is_none_or(|r| r.end <= line.start) {
                        if joined {
                            piece.stand(' ', self.kept_end(prev)..text_start);
                        } else {
                            piece.stand('\n', prev.end..prev.end + prev.term);
                        }
                    }
                }
                _ => {
                    if let Some((piece, ..)) = current.take() {
                        out.push(piece);
                    }
                    let kind = match leaf.map(|l| self.nodes()[l].kind) {
                        Some(NodeKind::Heading { .. }) => PieceKind::Heading,
                        _ => PieceKind::Text,
                    };
                    current = Some((Piece::new(kind, false, None), leaf, i));
                }
            }
            let end = if self.joins.get(i).copied().unwrap_or(false) { self.kept_end(line) } else { line.end };
            if let Some((piece, _, last)) = current.as_mut() {
                self.walk(piece, text_start, end);
                *last = i;
            }
            // Lines outside any node (definitions) are each their own piece.
            if leaf.is_none()
                && let Some((piece, ..)) = current.take()
            {
                out.push(piece);
            }
        }
        if let Some((piece, ..)) = current.take() {
            out.push(piece);
        }
        self.hidden(&math_blocks, out);
    }

    /// Where a line's text ends before a soft break that joins it to the next: its trailing spaces hide.
    fn kept_end(&self, line: &LineInfo) -> usize {
        let source = &self.text[line.start..line.end];
        line.start + source.trim_end_matches([' ', '\t']).len().max(line.prefix.min(source.len()))
    }

    /// A table row's cells, each its own piece: the cells the header has (excess ones aren't nodes, and don't
    /// show), their padding left out.
    fn cells_of(&self, line: &LineInfo, out: &mut BlockText) {
        let nodes = self.nodes();
        let k = self.rows.partition_point(|&r| nodes[r].range.start < line.start);
        let Some(&row) = self.rows.get(k).filter(|&&r| nodes[r].range.start <= line.end) else { return };
        let row_end = nodes[row].range.end;
        for cell in nodes[row + 1..].iter().take_while(|n| n.kind == NodeKind::TableCell && n.range.end <= row_end) {
            let seg = &self.text[cell.range.clone()];
            let from = cell.range.start + (seg.len() - seg.trim_start_matches([' ', '\t']).len());
            let to = cell.range.start + seg.trim_end_matches([' ', '\t']).len();
            let mut piece = Piece::new(PieceKind::Cell, true, None);
            if from < to {
                self.walk(&mut piece, from, to);
            }
            out.push(piece);
        }
    }

    /// The hidden pieces: each hidden destination of a link or image, each formula's TeX (inline, display, and
    /// ```` ```math ```` blocks), on their own.
    fn hidden(&self, math_blocks: &[Range<usize>], out: &mut BlockText) {
        for span in self.block.spans() {
            match span.kind {
                SpanKind::Url => {
                    // The innermost link or image holding it (an image can sit in a link); a definition's shows.
                    let k = self.links.partition_point(|l| l.start <= span.range.start);
                    let owner = self.links[..k].iter().rev().take(2).filter(|l| span.range.end <= l.end).min_by_key(|l| l.len());
                    let Some(owner) = owner else { continue };
                    let mut piece = Piece::new(PieceKind::Address, self.in_cell(&span.range), Some(owner.clone()));
                    self.copy_lines(&mut piece, span.range.clone());
                    out.push(piece);
                }
                SpanKind::InlineMath | SpanKind::DisplayMath => {
                    let dollars = if span.kind == SpanKind::DisplayMath { "$$" } else { "$" };
                    let source = &self.text[span.range.clone()];
                    let inner = if source.len() >= 2 * dollars.len() && source.starts_with(dollars) && source.ends_with(dollars) {
                        span.range.start + dollars.len()..span.range.end - dollars.len()
                    } else {
                        span.range.clone()
                    };
                    let mut piece = Piece::new(PieceKind::Formula, self.in_cell(&span.range), Some(span.range.clone()));
                    self.copy_lines(&mut piece, inner);
                    out.push(piece);
                }
                _ => {}
            }
        }
        for range in math_blocks {
            let mut piece = Piece::new(PieceKind::Formula, false, Some(range.clone()));
            let first = self.infos.partition_point(|l| l.start < range.start);
            let lines: Vec<&LineInfo> =
                self.infos[first..].iter().take_while(|l| l.end <= range.end).filter(|l| !self.syntax_line(l)).collect();
            if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
                self.copy_lines(&mut piece, first.start..last.end);
            }
            out.push(piece);
        }
    }

    /// Copies the source `range` line by line, each line's container prefix left out and a `\n` for each line
    /// break.
    fn copy_lines(&self, piece: &mut Piece, range: Range<usize>) {
        let first = self.infos.partition_point(|l| l.end + l.term <= range.start);
        let mut prev: Option<&LineInfo> = None;
        for line in self.infos[first..].iter().take_while(|l| l.start < range.end || l.start == range.start) {
            let from = range.start.max(line.start + line.prefix.min(line.end - line.start));
            let to = range.end.min(line.end);
            if let Some(prev) = prev {
                piece.stand('\n', prev.end..prev.end + prev.term);
            }
            if from < to {
                piece.copy(from..to, self.text);
            }
            prev = Some(line);
        }
    }
}
