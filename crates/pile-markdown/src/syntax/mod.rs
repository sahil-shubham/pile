//! Syntax: the document as top-level blocks with every piece of Markdown syntax as an explicit span (D7, D8).
//!
//! pulldown-cmark (vendored, `crate::pulldown`) parses a *window* of whole top-level blocks after each edit;
//! blocks live in a `SumTree` with relative lengths, so the blocks after an edit shift in O(log n). Blocks tile
//! the document with no gaps: blank lines belong to the block before them. The incremental result always
//! equals a full parse (I9), which the tests check after every edit.
//!
//! The parse never takes the editor down (D23): this module can't panic by construction (the lints below),
//! every range the parser returns is checked, and a window whose parse panics anyway shows as plain paragraphs
//! and is reported as a [`ParserFault`].

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::string_slice,
    clippy::unreachable
)]

mod frontmatter;
mod ingest;
mod scan;
#[cfg(test)]
mod tests;

/// A parser fault on demand, for the containment tests here and in hosts (feature `fault-injection`): every
/// window parse holding the needle panics, on this thread only.
#[cfg(any(test, feature = "fault-injection"))]
#[doc(hidden)]
#[allow(clippy::panic)]
pub mod fault_injection {
    use std::cell::Cell;

    thread_local! {
        static FAULT_ON: Cell<Option<&'static str>> = const { Cell::new(None) };
    }

    /// Makes the parse of any window containing `needle` panic, until called with `None`.
    pub fn fault_on(needle: Option<&'static str>) {
        FAULT_ON.with(|f| f.set(needle));
    }

    pub(crate) fn maybe_fault(text: &str) {
        if let Some(needle) = FAULT_ON.with(Cell::get)
            && text.contains(needle)
        {
            panic!("forced parser fault");
        }
    }
}

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use sum_tree::{Bias, ContextLessSummary, Dimension, Item, SumTree};
use unicase::UniCase;

use crate::change::ChangeSet;
use crate::colour::Colour;
use crate::text::Text;
use frontmatter::Frontmatter;
use ingest::Parsed;

/// A block's identity, kept across edits that don't replace it, so caches keyed by it (layout, heights,
/// accessibility nodes) survive (D7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlockId(pub u64);

/// What a top-level block is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// pile's YAML frontmatter at byte 0.
    Frontmatter,
    /// Blank lines at the start of the document, before any block.
    Blank,
    /// Link reference definitions before the first block. Definitions after a block join it, as blank lines do:
    /// blocks start only where pulldown starts one.
    Definitions,
    Paragraph,
    Heading { level: u8, setext: bool },
    Quote,
    List { ordered: bool, tight: bool },
    Code { fenced: bool },
    /// An HTML block of CommonMark kind 1–7; kinds 1–5 end only at their end condition.
    Html { kind: u8 },
    Table,
    Rule,
}

impl BlockKind {
    fn same_variant(self, other: BlockKind) -> bool {
        std::mem::discriminant(&self) == std::mem::discriminant(&other)
    }
}

/// A block-level node inside a top block (the top block's own node first), in document order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: NodeKind,
    /// Relative to the top block's start.
    pub range: Range<usize>,
    /// Nesting depth; the top block's own node is 0.
    pub depth: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Frontmatter,
    Paragraph,
    Heading { level: u8, setext: bool },
    Quote,
    List { ordered: bool, tight: bool },
    /// A list item; a task item says whether it's checked.
    Item { task: Option<bool> },
    Code { fenced: bool },
    Html,
    Table,
    TableHead,
    TableRow,
    TableCell,
    Rule,
}

/// A piece of inline syntax, or of a block's syntax that sits on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    /// Relative to the top block's start.
    pub range: Range<usize>,
}

/// Every kind of span (D8). Exhaustive: each has a range golden in the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpanKind {
    Strong,
    Emphasis,
    Strike,
    /// `==text==` (yellow) or `<mark style="background: …">text</mark>`, never crossing a line.
    Highlight(Colour),
    Code,
    Link,
    /// `![alt](src)`, Obsidian's `![[name.png]]`, or an `<img …>` tag (D24), the whole tag its marker.
    Image,
    /// `<https://…>`, or an address written bare.
    Autolink,
    TaskMarker { checked: bool },
    Marker(MarkerKind),
    /// A link's or definition's destination.
    Url,
    /// A link reference definition, `[label]: dest "title"`.
    RefDef,
    /// `\*`: the backslash and the character it escapes.
    Escape,
    /// Inline HTML pile doesn't render, shown as source (D24).
    HtmlInline,
    /// `<sub>text</sub>`, its tags markers, paired within one paragraph, heading or cell (D24).
    Sub,
    /// `<sup>text</sup>`, as `<sub>`.
    Sup,
    /// `<u>text</u>`, as `<sub>`.
    Underline,
    /// `<br>`, `<br/>` or `<br />`: the tag, also its own marker. It shows as a line break (D24).
    BreakTag,
    HardBreak,
    /// `$x$`: inline math by Typora's rule (no space inside either `$`, no digit after the closing one).
    InlineMath,
    /// `$$…$$`, on one line or several with no blank line between.
    DisplayMath,
    /// A block marker with nothing after it on its line (`#`…`######`, `-`, `*`, `+`, `>`, `1.`, `1)`): paragraph
    /// text, not a block (W2, `research/editor-core/writing-feel.md` §4). Shown in the marker colour, never hidden.
    BareMarker,
}

/// Which syntax a marker is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkerKind {
    /// `#`s and the space after them, a closing `###`, or a setext underline.
    Heading,
    /// `>` and the space after it.
    Quote,
    /// `-`, `*`, `+`, `1.` or `1)` and the space after it.
    ListBullet,
    /// A code fence line.
    Fence,
    Emphasis,
    Strong,
    Strike,
    /// `==`, `<mark …>`, `</mark>`.
    Highlight,
    /// A tag of the inline HTML subset pile draws (D24): `<sub>`, `</sub>`, `<sup>`, `</sup>`, `<u>`, `</u>`,
    /// `<br>`, or a whole `<img …>`.
    Tag,
    /// A code span's backticks.
    Code,
    /// `[` of a link, `[[` of a wikilink.
    LinkOpen,
    /// `![` of an image, `![[` of an embed.
    ImageOpen,
    /// `](` between a link's text and its destination, or a wikilink's `|` before its text.
    LinkMid,
    /// `)` closing an inline link.
    LinkClose,
    /// `]`, `][]` or `][label]` closing a reference link.
    LinkRef,
    /// `<` and `>` around an autolink.
    Angle,
    /// `]]` closing a wikilink, or an embed's `|500]]`, `#crop]]` or `]]`.
    WikiTail,
    /// `[label]:` starting a definition.
    RefDefLabel,
    /// A table's delimiter row.
    TableDelimiter,
    /// A thematic break.
    Rule,
    /// An escape's backslash.
    Escape,
    /// A frontmatter `---` line.
    Frontmatter,
    /// The `$` or `$$` at either end of a formula.
    Math,
}

/// A top block's contents. Shared, so cloning a block for the tree is cheap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockData {
    pub kind: BlockKind,
    /// False for a fenced code block or an HTML block of kind 1–5 that runs to the end without its closing.
    pub closed: bool,
    pub nodes: Vec<Node>,
    /// Sorted by start, longer first.
    pub spans: Vec<Span>,
    /// Reference definition labels defined here, normalised as the parser compares them.
    pub(crate) labels: Vec<UniCase<String>>,
    /// The block's text, hashed, to keep ids across a splice.
    pub(crate) hash: u64,
    /// Bytes from the block's start to the end of its text, without the blank lines that join it from below.
    pub(crate) content_len: usize,
    /// Each formula's TeX as the parser decoded it (container prefixes after a line break removed, `\|` in a
    /// table cell read as `|`), by the formula's range: `$…$` and `$$…$$` spans, and ```` ```math ```` code
    /// blocks by their node's range. Sorted by start.
    pub(crate) tex: Vec<(Range<usize>, String)>,
}

/// One top-level block in the tree.
#[derive(Clone, Debug)]
pub struct TopBlock {
    len: usize,
    id: BlockId,
    data: Arc<BlockData>,
}

impl TopBlock {
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn id(&self) -> BlockId {
        self.id
    }

    pub fn kind(&self) -> BlockKind {
        self.data.kind
    }

    pub fn closed(&self) -> bool {
        self.data.closed
    }

    pub fn nodes(&self) -> &[Node] {
        &self.data.nodes
    }

    pub fn spans(&self) -> &[Span] {
        &self.data.spans
    }

    pub fn data(&self) -> &BlockData {
        &self.data
    }

    /// The block's contents as shared: the same `Arc` while the block isn't reparsed, so a cache can key a
    /// block's derived data by it (find's search text, `search.rs`).
    pub fn shared_data(&self) -> &Arc<BlockData> {
        &self.data
    }

    /// The TeX of the formula at `range` (a math span's range, or a ```` ```math ```` block's node range), as
    /// the parser decoded it: what a renderer is given, unchanged.
    pub fn tex(&self, range: &Range<usize>) -> Option<&str> {
        let all = &self.data.tex;
        let at = all.partition_point(|(r, _)| r.start < range.start);
        all.get(at..)?.iter().take_while(|(r, _)| r.start == range.start).find(|(r, _)| r == range).map(|(_, t)| t.as_str())
    }

    /// A hash of the block's text without the whitespace at its end (blank lines, trailing spaces): the same
    /// hash that keeps ids across a splice. A layout cache keys a block by it together with the block's length
    /// and that whitespace tail, which this hash leaves out.
    pub fn text_hash(&self) -> u64 {
        self.data.hash
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockSummary {
    len: usize,
    count: usize,
    /// Blocks that define reference labels.
    defs: usize,
}

impl ContextLessSummary for BlockSummary {
    fn zero() -> Self {
        BlockSummary::default()
    }

    fn add_summary(&mut self, other: &Self) {
        self.len += other.len;
        self.count += other.count;
        self.defs += other.defs;
    }
}

impl Item for TopBlock {
    type Summary = BlockSummary;

    fn summary(&self, (): ()) -> BlockSummary {
        BlockSummary { len: self.len, count: 1, defs: usize::from(!self.data.labels.is_empty()) }
    }
}

/// Seeks by byte offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Offset(usize);

impl Dimension<'_, BlockSummary> for Offset {
    fn zero((): ()) -> Self {
        Offset(0)
    }

    fn add_summary(&mut self, summary: &BlockSummary, (): ()) {
        self.0 += summary.len;
    }
}

/// Seeks by block index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Index(usize);

impl Dimension<'_, BlockSummary> for Index {
    fn zero((): ()) -> Self {
        Index(0)
    }

    fn add_summary(&mut self, summary: &BlockSummary, (): ()) {
        self.0 += summary.count;
    }
}

/// A window whose parse panicked: it showed as plain paragraphs, and its text is kept so it can become a
/// regression test (D23).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParserFault {
    pub text: String,
    pub message: String,
}

/// What the last update reparsed: for layout (which blocks to redo) and for the locality tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reparse {
    /// Indices of the replaced blocks in the old tree.
    pub old_blocks: Range<usize>,
    /// Indices of their replacements in the new tree.
    pub new_blocks: Range<usize>,
    /// The bytes of the new document that were parsed.
    pub window: Range<usize>,
    /// Whether the whole document was parsed.
    pub full: bool,
}

/// An opening code fence on `line` (up to three spaces of indent): its character and length.
pub(crate) fn scan_fence_open(line: &str) -> Option<(u8, usize)> {
    scan::fence_open(line)
}

/// A line of only spaces and tabs.
pub(crate) fn is_blank_line(line: &str) -> bool {
    scan::is_blank(line)
}

/// The value of attribute `name` (any case) in an HTML tag as written (`<img src="a.png" width=300>`), quotes
/// removed and entities left as written; `Some("")` for one without a value. For an `<img>` span's source and size.
pub fn tag_attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    scan::tag_attribute(tag, name)
}

/// Whether `heading`, a setext heading's source as a CommonMark reader reports it (its text lines, then its
/// underline), is underlined by a lone `-`: pile reads that as a paragraph and an item, not a heading (W11). For
/// pile's readers that parse with upstream pulldown-cmark (the outline, the roles of `pile::markdown`).
pub fn lone_dash_underline(heading: &str) -> bool {
    heading.trim_end().rsplit_once('\n').is_some_and(|(_, underline)| underline.ends_with('-') && !underline.ends_with("--"))
}

/// The options pile parses with: for the fuzz targets' raw parser runs, and for [`crate::events`].
pub(crate) fn parser_options() -> crate::pulldown::Options {
    ingest::options()
}

/// The end of `doc`'s frontmatter (its closing line, before the line break), if it has one: for [`crate::events`].
pub(crate) fn frontmatter_end(doc: &Text) -> Option<usize> {
    frontmatter::scan(doc).map(|fm| fm.end())
}

/// Documents above this size widen to a full parse on a background task instead of in the keystroke (D7, I10).
pub const SYNC_PARSE_LIMIT: usize = 2 * 1024 * 1024;

/// The parsed document: its bytes as CommonMark (and pile's extensions) reads them, except the provisional line
/// (W1, I4′), whose markup that would reshape other lines reads as typed: a setext underline, a thematic break or
/// an opening fence on it is paragraph text, and an empty `-`/`*`/`+`/`1.`/`1)` item on it is an empty item even
/// straight under text (W3, W5; `research/editor-core/writing-feel.md` §4).
#[derive(Clone)]
pub struct Syntax {
    blocks: SumTree<TopBlock>,
    frontmatter: Option<Frontmatter>,
    next_id: u64,
    /// Blocks after the last edit may be wrong until a background full parse lands.
    stale: bool,
    fault: Option<ParserFault>,
    reparse: Option<Reparse>,
    /// The start of the provisional line when reading it as typed made the parse differ from the bytes' reading.
    provisional: Option<usize>,
}

impl fmt::Debug for Syntax {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Syntax").field("blocks", &self.len_blocks()).field("stale", &self.stale).finish_non_exhaustive()
    }
}

fn data(kind: BlockKind, nodes: Vec<Node>, spans: Vec<Span>) -> BlockData {
    BlockData { kind, closed: true, nodes, spans, labels: Vec::new(), hash: 0, content_len: 0, tex: Vec::new() }
}

/// Blank lines at the start of the document, `len` bytes of them.
fn blank_data(doc: &Text, len: usize) -> BlockData {
    BlockData { hash: hash_text(doc, 0..len), ..data(BlockKind::Blank, Vec::new(), Vec::new()) }
}

/// pile's frontmatter as a block: its `---` lines are markers.
fn frontmatter_data(doc: &Text, fm: &Frontmatter, len: usize) -> BlockData {
    let spans = vec![
        Span { kind: SpanKind::Marker(MarkerKind::Frontmatter), range: fm.open.clone() },
        Span { kind: SpanKind::Marker(MarkerKind::Frontmatter), range: fm.close.clone() },
    ];
    let nodes = vec![Node { kind: NodeKind::Frontmatter, range: 0..fm.end(), depth: 0 }];
    BlockData { hash: hash_text(doc, 0..len), content_len: fm.end(), ..data(BlockKind::Frontmatter, nodes, spans) }
}

fn hash_text(doc: &Text, range: Range<usize>) -> u64 {
    ingest::hash_of(ingest::content(&doc.slice_to_string(range)))
}

/// Parses a window, containing a panic as plain paragraphs and a fault (D23). Only in a host built with
/// `panic = "unwind"`: under `abort` a panic ends the process before this runs (pile switches at E5).
/// `at_start` says the window starts the document; `provisional` is the provisional line's start in the window.
fn parse_window(
    text: &str,
    at_start: bool,
    outside: &dyn Fn(&UniCase<String>) -> bool,
    earlier: &dyn Fn(&UniCase<String>) -> bool,
    provisional: Option<usize>,
) -> (Parsed, Option<ParserFault>) {
    let provisional = provisional.filter(|&at| at <= text.len());
    // pulldown drops a byte order mark that starts its input, as not part of the document; later in the
    // document it is text. So a window starting with one there reads it after a blank line, taken off again.
    if !at_start && text.starts_with('\u{feff}') {
        let (mut parsed, fault) = parse_window(&format!("\n{text}"), true, outside, earlier, provisional.map(|at| at + 1));
        parsed.lead = parsed.lead.saturating_sub(1);
        for (start, _) in &mut parsed.blocks {
            *start = start.saturating_sub(1);
        }
        return (parsed, fault.map(|f| ParserFault { text: text.to_string(), message: f.message }));
    }
    match catch_unwind(AssertUnwindSafe(|| ingest::parse(text, outside, earlier, provisional))) {
        Ok(parsed) => (parsed, None),
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "parser panicked".to_string());
            (ingest::plain(text), Some(ParserFault { text: text.to_string(), message }))
        }
    }
}

/// Where a block's text ends, for the start rule: its content, and any trailing line of a form feed or vertical
/// tab. Those lines are blank to pulldown at a block's start but continue a paragraph (CommonMark's blank line is
/// only spaces and tabs), so they count as text here. `content_len` leaves them out, so ids and the oracle don't
/// change when one is typed after a block (found by the `edits` fuzzer).
fn text_end(doc: &Text, start: usize, block: &TopBlock) -> usize {
    let from = start + block.data.content_len;
    let to = start + block.len;
    if from >= to {
        return from;
    }
    let tail = doc.slice_to_string(from..to);
    tail.rfind(|c: char| !matches!(c, ' ' | '\t' | '\r' | '\n')).map_or(from, |i| from + i + 1)
}

/// Whether a block starting on line `line` may follow reference definitions with no blank line between, and if
/// so the first line of the run of non-blank lines above it. pulldown reads definitions with look-ahead to the end
/// of their paragraph (a label can span lines, a duplicate is reported nowhere, the line after one may be the rest
/// of the paragraph it opened), so such a line is not a place to start or resume a window. Every definition starts
/// with `[`: this looks for one in that run, up to 64 lines (a longer run counts as yes). Found, case by case, by
/// the `edits` fuzzer.
fn after_possible_definition(doc: &Text, line: usize) -> Option<usize> {
    let mut found = false;
    for n in (line.saturating_sub(64)..line).rev() {
        let text = doc.slice_to_string(doc.line(n).range());
        if scan::is_blank(&text) {
            return found.then_some(n + 1);
        }
        found |= text.contains('[');
    }
    (found || line > 64).then_some(line.saturating_sub(64))
}

/// Gives each new block an id: an old block's with the same text and kind, else the old block at the same
/// place in the replaced run if it's the same kind, else a fresh one.
fn assign_ids(old: &[TopBlock], new: &[BlockData], next_id: &mut u64) -> Vec<BlockId> {
    let mut used = vec![false; old.len()];
    let mut ids: Vec<Option<BlockId>> = vec![None; new.len()];
    let mut by_hash: HashMap<u64, Vec<usize>> = HashMap::new();
    for (index, block) in old.iter().enumerate() {
        by_hash.entry(block.data.hash).or_default().push(index);
    }
    for (slot, block) in ids.iter_mut().zip(new) {
        let candidates = by_hash.get(&block.hash).map(Vec::as_slice).unwrap_or_default();
        let found = candidates.iter().copied().find(|&i| {
            !used.get(i).copied().unwrap_or(true) && old.get(i).is_some_and(|o| o.data.kind == block.kind)
        });
        if let Some(i) = found {
            if let Some(u) = used.get_mut(i) {
                *u = true;
            }
            *slot = old.get(i).map(|o| o.id);
        }
    }
    for (index, (slot, block)) in ids.iter_mut().zip(new).enumerate() {
        if slot.is_none()
            && let Some(o) = old.get(index)
            && !used.get(index).copied().unwrap_or(true)
            && o.data.kind.same_variant(block.kind)
        {
            if let Some(u) = used.get_mut(index) {
                *u = true;
            }
            *slot = Some(o.id);
        }
    }
    ids.into_iter()
        .map(|id| {
            id.unwrap_or_else(|| {
                *next_id += 1;
                BlockId(*next_id)
            })
        })
        .collect()
}

impl Syntax {
    /// A full parse of `doc`.
    pub fn parse(doc: &Text) -> Syntax {
        Syntax::parse_provisional(doc, None)
    }

    /// A full parse of `doc` with the line starting at `provisional` read as typed (W1, I4′): what
    /// [`EditorState::syntax`](crate::EditorState::syntax) holds while that line is
    /// [`EditorState::provisional`](crate::EditorState::provisional), and so what a background parse runs.
    pub fn parse_provisional(doc: &Text, provisional: Option<usize>) -> Syntax {
        let mut syntax = Syntax::empty();
        syntax.reparse_all(doc, &[], provisional);
        syntax
    }

    fn empty() -> Syntax {
        Syntax { blocks: SumTree::new(()), frontmatter: None, next_id: 0, stale: false, fault: None, reparse: None, provisional: None }
    }

    /// The document as plain paragraphs, for a document too large to parse in the keystroke: stale until a
    /// background parse ([`Syntax::parse`]) replaces it.
    pub fn unparsed(doc: &Text) -> Syntax {
        Syntax { stale: true, ..Syntax::plain(doc) }
    }

    /// The document as plain paragraphs split at blank lines, for good: a document that isn't Markdown, or one
    /// too large to style (`Config::parse` off). [`Syntax::update_plain`] keeps it so.
    pub fn plain(doc: &Text) -> Syntax {
        let parsed = ingest::plain(&doc.to_string());
        let mut syntax = Syntax::empty();
        let mut items = Vec::new();
        if parsed.lead > 0 {
            syntax.next_id += 1;
            items.push((0, BlockId(syntax.next_id), blank_data(doc, parsed.lead)));
        }
        for (start, block) in parsed.blocks {
            syntax.next_id += 1;
            items.push((start, BlockId(syntax.next_id), block));
        }
        syntax.blocks = build(items, doc.len());
        syntax
    }

    /// [`Syntax::plain`] of `new` after `changes` took `old` to it, splitting again only around the change. A
    /// plain paragraph starts at a non-blank line after a blank one, so a change can move block starts only on its
    /// own lines and the line after them: the window runs from the block holding the line above the change to the
    /// first block starting two lines past it.
    pub fn update_plain(&self, old: &Text, new: &Text, changes: &ChangeSet) -> Syntax {
        let mut next = self.clone();
        next.fault = None;
        next.reparse = None;
        let ranges = changes.desc().changed_ranges(false);
        let (Some(&(from_a, _, _, _)), Some(&(_, to_a, _, to_b))) = (ranges.first(), ranges.last()) else {
            return next;
        };
        let count = self.len_blocks();
        let edit_line = old.line_of(from_a.min(old.len()));
        let above = old.line(edit_line.saturating_sub(1)).from;
        let i = self.block_at(above).map_or(0, |(index, _, _)| index);
        let s = self.block(i).map_or(0, |(start, _)| start);
        let resume_line = old.line_of(to_a.min(old.len())) + 2;
        let j = if resume_line < old.line_count() {
            let at = old.line(resume_line).from;
            self.block_at(at).map_or(count, |(index, start, _)| if start >= at { index } else { index + 1 })
        } else {
            count
        };
        let end = self.block(j).map_or(new.len(), |(start, _)| start - to_a + to_b);
        let parsed = ingest::plain(&new.slice_to_string(s..end));

        // Blank lines at the window's start belong to the block before it, re-emitted as it is; at the document's
        // start they are a block of their own.
        let first_replaced = if i > 0 && parsed.lead > 0 { i - 1 } else { i };
        let mut items: Vec<(usize, Option<BlockId>, BlockData)> = Vec::new();
        if first_replaced < i {
            if let Some((pred_start, pred)) = self.block(first_replaced) {
                items.push((pred_start, Some(pred.id), (*pred.data).clone()));
            }
        } else if parsed.lead > 0 {
            items.push((s, None, blank_data(new, s + parsed.lead)));
        }
        items.extend(parsed.blocks.into_iter().map(|(start, data)| (s + start, None, data)));
        let old_run: Vec<TopBlock> = (i..j).filter_map(|index| self.block(index).map(|(_, b)| b.clone())).collect();
        let fresh: Vec<BlockData> = items.iter().filter(|(_, id, _)| id.is_none()).map(|(_, _, d)| d.clone()).collect();
        let mut fresh_ids = assign_ids(&old_run, &fresh, &mut next.next_id).into_iter();
        let items: Vec<(usize, BlockId, BlockData)> =
            items.into_iter().map(|(start, id, data)| (start, id.or_else(|| fresh_ids.next()).unwrap_or(BlockId(0)), data)).collect();
        let new_count = items.len();
        let middle = build(items, end);
        let mut cursor = self.blocks.cursor::<Index>(());
        let mut tree = cursor.slice(&Index(first_replaced), Bias::Right);
        cursor.seek_forward(&Index(j), Bias::Right);
        let suffix = cursor.suffix();
        tree.append(middle, ());
        tree.append(suffix, ());
        next.blocks = tree;
        next.reparse = Some(Reparse { old_blocks: first_replaced..j, new_blocks: first_replaced..first_replaced + new_count, window: s..end, full: false });
        next
    }

    /// Replaces every block with a full parse, keeping ids where blocks match `old`, the line starting at
    /// `provisional` read as typed.
    fn reparse_all(&mut self, doc: &Text, old: &[TopBlock], provisional: Option<usize>) {
        self.frontmatter = frontmatter::scan(doc);
        let base = self.frontmatter.as_ref().map_or(0, Frontmatter::end);
        let body = doc.slice_to_string(base..doc.len());
        let at = provisional.and_then(|p| p.checked_sub(base));
        let (parsed, fault) = parse_window(&body, base == 0, &|_| false, &|_| false, at);
        self.provisional = provisional.filter(|_| at.is_some() && parsed.provisional);
        let mut starts = Vec::new();
        let mut datas = Vec::new();
        let first_end = base + parsed.lead;
        if let Some(fm) = &self.frontmatter {
            starts.push(0);
            datas.push(frontmatter_data(doc, fm, first_end));
        } else if parsed.lead > 0 {
            starts.push(0);
            datas.push(blank_data(doc, first_end));
        }
        for (start, block) in parsed.blocks {
            starts.push(base + start);
            datas.push(block);
        }
        let ids = assign_ids(old, &datas, &mut self.next_id);
        let items = starts.into_iter().zip(ids).zip(datas).map(|((s, id), d)| (s, id, d)).collect();
        self.blocks = build(items, doc.len());
        self.stale = false;
        self.fault = fault;
        self.reparse = Some(Reparse { old_blocks: 0..old.len(), new_blocks: 0..self.len_blocks(), window: 0..doc.len(), full: true });
    }

    pub fn len_blocks(&self) -> usize {
        self.blocks.summary().count
    }

    /// The document length the blocks cover.
    pub fn len(&self) -> usize {
        self.blocks.summary().len
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every block with its start, in order.
    pub fn blocks(&self) -> impl Iterator<Item = (usize, &TopBlock)> + '_ {
        self.blocks.iter().scan(0, |at, block| {
            let start = *at;
            *at += block.len;
            Some((start, block))
        })
    }

    /// The block containing `pos` (the last block at the document's end), with its index and start.
    pub fn block_at(&self, pos: usize) -> Option<(usize, usize, &TopBlock)> {
        let mut cursor = self.blocks.cursor::<sum_tree::Dimensions<Offset, Index>>(());
        cursor.seek(&Offset(pos), Bias::Right);
        if cursor.item().is_none() {
            cursor.prev();
        }
        let block = cursor.item()?;
        let sum_tree::Dimensions(start, index, ()) = *cursor.start();
        Some((index.0, start.0, block))
    }

    /// Block `index` with its start.
    pub fn block(&self, index: usize) -> Option<(usize, &TopBlock)> {
        let mut cursor = self.blocks.cursor::<sum_tree::Dimensions<Index, Offset>>(());
        cursor.seek(&Index(index), Bias::Right);
        let block = cursor.item()?;
        Some((cursor.start().1.0, block))
    }

    /// The frontmatter's opening and closing delimiter lines, line breaks excluded, when block 0 is one.
    pub fn frontmatter_lines(&self) -> Option<(Range<usize>, Range<usize>)> {
        let fm = self.frontmatter.as_ref()?;
        (self.block(0)?.1.kind() == BlockKind::Frontmatter).then(|| (fm.open.clone(), fm.close.clone()))
    }

    /// Whether blocks after the last edit may be out of date until a background parse lands.
    pub fn is_stale(&self) -> bool {
        self.stale
    }

    /// The fault from the last update, if a window's parse panicked.
    pub fn fault(&self) -> Option<&ParserFault> {
        self.fault.as_ref()
    }

    pub fn last_reparse(&self) -> Option<&Reparse> {
        self.reparse.as_ref()
    }

    /// Takes a background full parse made from `doc`, keeping block ids where blocks match.
    pub fn adopt(&self, parsed: &Syntax) -> Syntax {
        let old: Vec<TopBlock> = self.blocks.iter().cloned().collect();
        let datas: Vec<BlockData> = parsed.blocks.iter().map(|b| (*b.data).clone()).collect();
        let mut next_id = self.next_id;
        let ids = assign_ids(&old, &datas, &mut next_id);
        let blocks = SumTree::from_iter(
            parsed.blocks.iter().zip(ids).map(|(b, id)| TopBlock { len: b.len, id, data: b.data.clone() }),
            (),
        );
        Syntax {
            blocks,
            frontmatter: parsed.frontmatter.clone(),
            next_id,
            stale: false,
            fault: parsed.fault.clone(),
            reparse: Some(Reparse { old_blocks: 0..old.len(), new_blocks: 0..parsed.len_blocks(), window: 0..parsed.len(), full: true }),
            provisional: parsed.provisional,
        }
    }

    /// [`Syntax::adopt`], then the line starting at `provisional` read as typed and any other line the background
    /// parse read so read as its bytes say: the parse may have been started with another provisional line. Reported
    /// as the full reparse it is.
    pub(crate) fn adopt_provisional(&self, parsed: &Syntax, doc: &Text, provisional: Option<usize>, limit: usize) -> Syntax {
        let adopted = self.adopt(parsed);
        if provisional.is_none() && adopted.provisional.is_none() {
            return adopted;
        }
        let mut read = adopted.update_with_limit(doc, doc, &ChangeSet::empty(doc.len()), limit, provisional);
        read.reparse = adopted.reparse.map(|full| Reparse { new_blocks: 0..read.len_blocks(), ..full });
        read
    }

    /// The start of the provisional line, when reading it as typed made this parse differ from the bytes' own
    /// reading (W3, W5): leaving that line re-reads it. `None` when there is no provisional line or reading it
    /// as typed changed nothing.
    pub fn provisional(&self) -> Option<usize> {
        self.provisional
    }

    /// The blocks that define reference labels, with their indices, in order. Only a label's first definition
    /// is recorded (pulldown reports no other), so each label is in one block at most.
    fn label_blocks(&self) -> Vec<(usize, &[UniCase<String>])> {
        let mut found = Vec::new();
        let mut cursor = self.blocks.filter::<_, Index>((), |summary: &BlockSummary| summary.defs > 0);
        cursor.next();
        while let Some(block) = cursor.item() {
            found.push((cursor.start().0, block.data.labels.as_slice()));
            cursor.next();
        }
        found
    }

    /// The syntax after `changes` took `old` to `new`: a window reparse of whole top-level blocks (D7).
    pub fn update(&self, old: &Text, new: &Text, changes: &ChangeSet) -> Syntax {
        self.update_with_limit(old, new, changes, SYNC_PARSE_LIMIT, None)
    }

    /// [`Syntax::update`] with the line starting at `provisional` (in `new`) read as typed; the line this syntax
    /// read as typed, if any, is re-read as its bytes say. Either may be the only change: with no document change,
    /// only those lines' blocks are reparsed (the commit when the caret leaves the line, I4′).
    pub fn update_provisional(&self, old: &Text, new: &Text, changes: &ChangeSet, provisional: Option<usize>) -> Syntax {
        self.update_with_limit(old, new, changes, SYNC_PARSE_LIMIT, provisional)
    }

    pub(crate) fn update_with_limit(&self, old: &Text, new: &Text, changes: &ChangeSet, limit: usize, provisional: Option<usize>) -> Syntax {
        let mut next = self.clone();
        next.fault = None;
        next.reparse = None;
        next.provisional = None;
        let provisional = provisional.filter(|&p| p <= new.len()).map(|p| new.line_at(p).from);
        let ranges = changes.desc().changed_ranges(false);
        // The region to read again, in old positions `from_a..to_a`, `from_a..to_b` in new ones: the change, and
        // the lines read as typed before and now, which a change elsewhere or none at all can turn back.
        let mut dirty = match (ranges.first(), ranges.last()) {
            (Some(&(from_a, _, _, _)), Some(&(_, to_a, _, to_b))) => Some((from_a, to_a, to_b)),
            _ => None,
        };
        if let Some(q) = self.provisional.filter(|&q| q <= old.len()) {
            let line = old.line_at(q);
            dirty = Some(widen(dirty, line.from, line.to));
        }
        if let Some(p) = provisional {
            let line = new.line_at(p);
            // In old positions: unchanged before the change, shifted after it; an end inside the change stands
            // for the change's own end on that side.
            let old_pos = |pos: usize, start: bool| match dirty {
                Some((from_a, _, _)) if pos < from_a => pos,
                Some((_, to_a, to_b)) if pos >= to_b => pos - to_b + to_a,
                Some((from_a, to_a, _)) => if start { from_a } else { to_a },
                None => pos,
            };
            dirty = Some(widen(dirty, old_pos(line.from, true), old_pos(line.to, false)));
        }
        let Some((from_a, to_a, to_b)) = dirty else {
            return next;
        };
        let old_blocks = || self.blocks.iter().cloned().collect::<Vec<_>>();

        // Frontmatter: rescanned when the edit touches it, or when the first line opens one (a closing line
        // typed anywhere below would then make frontmatter). Any change to where it is parses everything.
        let new_fm = match &self.frontmatter {
            Some(fm) if from_a > fm.end() + 2 => Some(fm.clone()),
            Some(_) => frontmatter::scan(new),
            None if frontmatter::opens(new) => frontmatter::scan(new),
            None => None,
        };
        let fm_same = match (&self.frontmatter, &new_fm) {
            (None, None) => true,
            (Some(a), Some(b)) => changes.desc().map_pos(a.close.start, crate::change::Assoc::Before) == b.close.start,
            _ => false,
        };
        if !fm_same {
            return self.full_or_stale(next, new, &old_blocks(), limit, provisional);
        }
        next.frontmatter = new_fm.clone();
        let body0 = usize::from(new_fm.is_some());
        let base_new = new_fm.as_ref().map_or(0, Frontmatter::end);
        let map = |pos: usize| if pos >= to_a { pos - to_a + to_b } else { pos };
        let count = self.len_blocks();

        // Start (Lezer's rule, `parsing.md` §7.2): keep every block whose text ends at least two lines above the
        // edit's line, since a block ending on the line just above can be continued by it (lazily, or turned into
        // a setext heading or a table). Of the kept blocks, drop the last if it can continue across blank lines.
        let edit_line = old.line_of(from_a.min(old.len()));
        let mut i = match edit_line.checked_sub(1).map(|above| old.line(above).from) {
            None => 0,
            Some(above) => match self.block_at(above) {
                Some((index, start, block)) if text_end(old, start, block) <= above => index + 1,
                Some((index, _, _)) => index,
                None => 0,
            },
        };
        // A block that starts on the line just above the edit, with no blank line before it, interrupted the kept
        // block before it. A table header does that only because of the delimiter row below it, which the edit can
        // break, giving the header back to the paragraph above as a continuation (a pile case: Lezer's tests have
        // no table after a paragraph). So that kept block goes too.
        if i > body0
            && edit_line >= 2
            && let Some((start, kept)) = self.block(i - 1)
            && text_end(old, start, kept) > old.line(edit_line - 2).from
            && !scan::is_blank(&old.slice_to_string(old.line(edit_line - 1).range()))
        {
            i -= 1;
        }
        if i > body0
            && let Some((_, kept)) = self.block(i - 1)
            && matches!(kept.kind(), BlockKind::List { .. } | BlockKind::Code { fenced: false } | BlockKind::Definitions)
        {
            i -= 1;
        }
        // Nor does the window start where definitions may be just above (`after_possible_definition`): the block
        // holding them is read too.
        let settle = |mut i: usize| {
            while i > body0
                && let Some((start_i, _)) = self.block(i)
                && let Some(run) = after_possible_definition(old, old.line_of(start_i))
            {
                // The block holding the run's first line, which starts before this one.
                let earlier = self.block_at(old.line(run).from).map_or(0, |(index, _, _)| index);
                i = earlier.min(i - 1);
            }
            i.max(body0)
        };
        let mut i = settle(i);
        // The window starts at block i's line, or at the edit's line when that comes first (an edit in the blank
        // lines after the last kept block). The block before it is re-emitted: blank lines at the window's start
        // join it.
        let window_start = |i: usize| {
            if i <= body0 {
                (base_new, 0)
            } else {
                let start_i = self.block(i).map_or(old.len(), |(start, _)| start);
                (old.line_at(start_i).from.min(old.line(edit_line).from), i - 1)
            }
        };
        let (mut s, mut first_replaced) = window_start(i);

        // End: the first old block start, on a line wholly after the edit, at which the window parse, extended
        // through that line, starts a top-level block too. Every block before it is then final. The window grows
        // by doubling, so a fence left open costs O(log n) parses, not one per block.
        let label_blocks = self.label_blocks();
        let labels_in = |range: std::ops::Range<usize>| -> HashSet<&UniCase<String>> {
            label_blocks.iter().filter(|(index, _)| range.contains(index)).flat_map(|(_, labels)| labels.iter()).collect()
        };
        let mut candidates: Vec<(usize, usize, usize)> = Vec::new(); // (index, start, end of its first line), old text
        let mut cursor = self.blocks.cursor::<sum_tree::Dimensions<Index, Offset>>(());
        cursor.seek(&Index(i), Bias::Right);
        let mut want = 1usize;
        loop {
            while candidates.len() < want {
                let Some(block) = cursor.item() else { break };
                let sum_tree::Dimensions(index, start, ()) = *cursor.start();
                let line = old.line_at(start.0);
                // Not a boundary to resume at if definitions may be just above it (`after_possible_definition`).
                let after_definition = after_possible_definition(old, line.number).is_some();
                if line.from > to_a && !after_definition {
                    // A line starting with `[` can start a reference definition, which pulldown only recognises
                    // with the lines after it (a label or title can run on); cut after one line, it reads as a
                    // paragraph that starts a block. So the window reads the whole old block there (a definition
                    // ends at a blank line at the latest). Found by the `edits` fuzzer.
                    let first = old.slice_to_string(line.range());
                    let definition = first.trim_start_matches(' ').starts_with('[');
                    let end = if definition { (start.0 + block.len()).max(line.next) } else { line.next };
                    candidates.push((index.0, start.0, end));
                }
                cursor.next();
            }
            let exhausted = candidates.len() < want;
            let e_new = match candidates.last() {
                Some(&(_, _, line_end)) if !exhausted => map(line_end),
                _ => new.len(),
            };
            // Past the limit, a window that keeps growing finishes on a background parse instead (I10).
            let give_up = !exhausted && new.len() > limit && e_new - s > limit / 8;

            // Labels defined before the window, and after the blocks it may replace (from the first candidate on,
            // which lie after the edit and are unchanged even when the window reads their first line). The window
            // resolves references against both; a definition in it of a label defined before it is a duplicate.
            let covered = candidates.first().map_or(count, |&(index, _, _)| index);
            let before_window = labels_in(0..i);
            let outside: HashSet<&UniCase<String>> = before_window.union(&labels_in(covered..count)).copied().collect();
            let window_text = new.slice_to_string(s..e_new);
            let at = provisional.and_then(|p| p.checked_sub(s));
            let (parsed, fault) = parse_window(&window_text, s == 0, &|label| outside.contains(label), &|label| before_window.contains(label), at);

            // Text before the window's first block (reference definitions) belongs to the block before the window,
            // whose text then changes: start one block earlier.
            if i > body0 && parsed.blocks.first().is_some_and(|(_, d)| d.kind == BlockKind::Definitions) {
                i = settle(i - 1);
                (s, first_replaced) = window_start(i);
                candidates.clear();
                cursor = self.blocks.cursor::<sum_tree::Dimensions<Index, Offset>>(());
                cursor.seek(&Index(i), Bias::Right);
                want = 1;
                continue;
            }
            // A block start the window parse agrees with, unless the line above it (in the new text) ends a
            // reference definition: pulldown reads the line after a definition with look-ahead (it may be the
            // rest of the paragraph the definition opened), so a block starting there isn't final. Found by the
            // `edits` fuzzer.
            let starts_block = |at: usize| {
                parsed.blocks.binary_search_by_key(&at, |(start, _)| s + start).is_ok()
                    && after_possible_definition(new, new.line_of(at)).is_none()
            };
            let accepted = candidates.iter().find(|&&(_, start, _)| starts_block(map(start)));
            let (j, end, parsed, fault) = match accepted {
                Some(&(index, start, _)) => (index, map(start), parsed, fault),
                None if exhausted => (count, new.len(), parsed, fault),
                None if give_up => {
                    // Stop at the last candidate and parse exactly up to it; the blocks after it may be wrong
                    // until the background parse lands.
                    next.stale = true;
                    let (index, end) = candidates.last().map_or((count, new.len()), |&(index, start, _)| (index, map(start)));
                    let (parsed, fault) =
                        parse_window(&new.slice_to_string(s..end), s == 0, &|label| outside.contains(label), &|label| before_window.contains(label), at);
                    (index, end, parsed, fault)
                }
                None => {
                    want = want.saturating_mul(2);
                    continue;
                }
            };
            let lead = parsed.lead;
            let read = parsed.provisional;
            let taken: Vec<(usize, BlockData)> = parsed.blocks.into_iter().filter(|(start, _)| s + start < end).collect();

            // If the set of defined labels changed, references anywhere may change: parse everything. So too when
            // the window now defines a label first that a block after it defined first: that definition became a
            // duplicate. (One defined before the window stays first; the window's copy was dropped as a duplicate.)
            let after_window = labels_in(j..count);
            let window_labels: HashSet<&UniCase<String>> = taken.iter().flat_map(|(_, d)| d.labels.iter()).collect();
            let all_before: HashSet<&UniCase<String>> = label_blocks.iter().flat_map(|(_, labels)| labels.iter()).collect();
            let all_after: HashSet<&UniCase<String>> =
                before_window.iter().chain(&window_labels).chain(&after_window).copied().collect();
            if all_before != all_after || !window_labels.is_disjoint(&after_window) {
                return self.full_or_stale(next, new, &old_blocks(), limit, provisional);
            }

            // The new tiling from the re-emitted block before the window to the end of the replaced run.
            let mut starts: Vec<usize> = Vec::new();
            let mut datas: Vec<BlockData> = Vec::new();
            let mut kept: Vec<Option<BlockId>> = Vec::new();
            if i > body0 {
                if let Some((pred_start, pred)) = self.block(first_replaced) {
                    starts.push(pred_start);
                    datas.push((*pred.data).clone());
                    kept.push(Some(pred.id));
                }
            } else if let Some(fm) = &new_fm {
                starts.push(0);
                datas.push(frontmatter_data(new, fm, base_new + lead));
                kept.push(self.block(0).map(|(_, b)| b.id));
            } else if lead > 0 {
                starts.push(0);
                datas.push(blank_data(new, lead));
                kept.push(None);
            }
            for (start, block) in taken {
                starts.push(s + start);
                datas.push(block);
                kept.push(None);
            }

            let old_run: Vec<TopBlock> = (i..j).filter_map(|index| self.block(index).map(|(_, b)| b.clone())).collect();
            let fresh_datas: Vec<BlockData> = datas.iter().zip(&kept).filter(|(_, id)| id.is_none()).map(|(d, _)| d.clone()).collect();
            let mut fresh_ids = assign_ids(&old_run, &fresh_datas, &mut next.next_id).into_iter();
            let ids: Vec<BlockId> = kept.into_iter().map(|id| id.or_else(|| fresh_ids.next()).unwrap_or(BlockId(0))).collect();
            let items: Vec<(usize, BlockId, BlockData)> = starts.into_iter().zip(ids).zip(datas).map(|((s, id), d)| (s, id, d)).collect();
            let new_count = items.len();
            let middle = build(items, end);

            let mut cursor = self.blocks.cursor::<Index>(());
            let mut tree = cursor.slice(&Index(first_replaced), Bias::Right);
            cursor.seek_forward(&Index(j), Bias::Right);
            let suffix = cursor.suffix();
            tree.append(middle, ());
            tree.append(suffix, ());
            next.blocks = tree;
            next.fault = fault;
            next.provisional = provisional.filter(|_| read);
            next.reparse = Some(Reparse {
                old_blocks: first_replaced..j,
                new_blocks: first_replaced..first_replaced + new_count,
                window: s..e_new,
                full: false,
            });
            return next;
        }
    }

    fn full_or_stale(&self, mut next: Syntax, new: &Text, old: &[TopBlock], limit: usize, provisional: Option<usize>) -> Syntax {
        if new.len() > limit {
            let mut stale = Syntax::unparsed(new);
            stale.next_id = self.next_id;
            let datas: Vec<BlockData> = stale.blocks.iter().map(|b| (*b.data).clone()).collect();
            let ids = assign_ids(old, &datas, &mut stale.next_id);
            stale.blocks = SumTree::from_iter(stale.blocks.iter().zip(ids).map(|(b, id)| TopBlock { id, ..b.clone() }), ());
            return stale;
        }
        next.reparse_all(new, old, provisional);
        next
    }
}

/// A tree from `(start, id, data)` ending at `end`; each block runs to the next one's start.
fn build(items: Vec<(usize, BlockId, BlockData)>, end: usize) -> SumTree<TopBlock> {
    let ends: Vec<usize> = items.iter().skip(1).map(|(s, _, _)| *s).chain(std::iter::once(end)).collect();
    SumTree::from_iter(
        items.into_iter().zip(ends).map(|((start, id, data), end)| TopBlock { len: end.saturating_sub(start), id, data: Arc::new(data) }),
        (),
    )
}

/// The region `from_a..to_a` (old positions; `from_a..to_b` new) widened to hold the old range `from..to`, which
/// lies before the change or after it, or overlaps it.
fn widen(dirty: Option<(usize, usize, usize)>, from: usize, to: usize) -> (usize, usize, usize) {
    match dirty {
        None => (from, to, to),
        Some((from_a, to_a, to_b)) if to > to_a => (from_a.min(from), to, to_b + (to - to_a)),
        Some((from_a, to_a, to_b)) => (from_a.min(from), to_a, to_b),
    }
}
