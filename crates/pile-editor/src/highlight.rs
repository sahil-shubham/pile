//! Code highlighting (D17): the host's [`Highlighter`] colours each code block off the UI thread, and layout colours
//! the code's runs by class (`e6/code-images.md` §1.2).
//!
//! - **What the highlighter sees:** a code block's lines between its fences, each without its container prefix
//!   (`> `, a list's indentation), joined by `\n`, and the fence's language word as written (row 88). Its classes come
//!   back mapped to the block through each line's offset.
//! - **Off the UI thread:** the UI thread only queues the block (the document's rope and the block, shared, not
//!   copied); gathering its code, highlighting it and mapping the classes back run on the background executor, one
//!   request per block at a time, under a generation that a new highlighter or document bumps. Results are kept by
//!   block content and by `(language, text)`, so a block whose text comes back (an undo, a reparse that renumbers
//!   blocks) needs no second run, and an edit in one fence of a list sends only that fence. A block highlighted for
//!   the first time shows plain until its result lands; after an edit, its last classes are mapped through the
//!   change and shown until the new result lands, so typing in code doesn't flash plain (above `MAP_LIMIT` classes
//!   it shows plain instead, so a keystroke never maps a huge fence's classes).
//! - **Into layout:** a block's classes are block-relative and go into its units' keys, so a result reshapes only the
//!   units of that block whose classes changed.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use gpui::{Context, Hsla, SharedString, TextRun, Window, font, point, px, rgb};
use pile_markdown::decoration::line_infos;
use pile_markdown::reveal::Reveal;
use pile_markdown::syntax::{BlockId, BlockKind, MarkerKind, NodeKind, SpanKind, Syntax, TopBlock};
use pile_markdown::{Assoc, ChangeDesc, Selection, Text};

use crate::editor::{MarkdownEditor, Placement};
use crate::layout::{BlockLayout, DisplayTransform, shown_note};
use crate::style::EditorStyle;

/// What a piece of code is, whichever highlighter said so: gpu-lexer's nine output classes
/// (`~/ref/gpu-lexer/architecture.md`), so a style colours code the same for every highlighter (D17).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CodeClass {
    Plain,
    Comment,
    String,
    Number,
    Keyword,
    Type,
    Function,
    Constant,
    Operator,
}

impl CodeClass {
    pub const ALL: [CodeClass; 9] = [
        CodeClass::Plain,
        CodeClass::Comment,
        CodeClass::String,
        CodeClass::Number,
        CodeClass::Keyword,
        CodeClass::Type,
        CodeClass::Function,
        CodeClass::Constant,
        CodeClass::Operator,
    ];
}

/// The host's highlighter (D18). It runs off the UI thread.
pub trait Highlighter: Send + Sync + 'static {
    /// The classes of `text`, a code block's lines joined by `\n` without their container prefixes. `lang` is the
    /// fence's first info word as written (row 88: case, spelling and Pandoc's `{.python}` kept), `None` for an
    /// indented block or a bare fence. Ranges are byte ranges into `text`, sorted and disjoint; bytes not covered are
    /// [`CodeClass::Plain`].
    fn highlight(&self, lang: Option<&str>, text: &str) -> Vec<(Range<usize>, CodeClass)>;
}

/// A block's code classes: block-relative byte ranges, sorted and disjoint, none [`CodeClass::Plain`].
pub type CodeSpans = Arc<[(Range<usize>, CodeClass)]>;

/// Classes being gathered: byte ranges and their class.
type Spans = Vec<(Range<usize>, CodeClass)>;

/// Colours for [`EditorStyle::code_classes`] on pile's light or dark paper: quiet, each class its own hue, the
/// operators and comments nearest the text.
pub fn code_colours(dark: bool) -> [Hsla; 9] {
    let hex = |value: u32| -> Hsla { rgb(value).into() };
    if dark {
        [
            hex(0xE8E5DF), // plain: the ink
            hex(0x9A958C), // comment: muted
            hex(0x9CC28A), // string
            hex(0xE0A86A), // number
            hex(0xC59BD8), // keyword
            hex(0x7CC4C0), // type
            hex(0x86AEDB), // function: the accent
            hex(0xE59A8F), // constant
            hex(0xB4AFA6), // operator: faint
        ]
    } else {
        [
            hex(0x1F1D1A),
            hex(0x77736B),
            hex(0x4E7A3A),
            hex(0x9A5B13),
            hex(0x8A3F8F),
            hex(0x1E7A7A),
            hex(0x2F6AA3),
            hex(0xA8433A),
            hex(0x5F5B54),
        ]
    }
}

/// The language word of an opening fence line (its text without the container prefix): the first word of the info
/// string, as written.
pub fn fence_language(fence: &str) -> Option<&str> {
    fence.trim_start().trim_start_matches(['`', '~']).split_whitespace().next()
}

/// One code block as its highlighter sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CodeText {
    pub lang: Option<String>,
    pub text: String,
    /// Per code line: its start in `text`, its start in the block, its length.
    lines: Vec<(usize, usize, usize)>,
}

impl CodeText {
    /// What results are kept by: the language and the text.
    fn key(&self) -> u64 {
        foldhash::fast::FixedState::default().hash_one((&self.lang, &self.text))
    }

    /// `spans` (into `text`) as block-relative spans, split at line ends, appended to `out`.
    fn map_back(&self, spans: &[(Range<usize>, CodeClass)], out: &mut Vec<(Range<usize>, CodeClass)>) {
        for (r, class) in spans {
            let mut i = self.lines.partition_point(|&(at, _, len)| at + len <= r.start);
            while let Some(&(at, block_at, len)) = self.lines.get(i) {
                if at >= r.end {
                    break;
                }
                let (a, b) = (r.start.max(at), r.end.min(at + len));
                if a < b {
                    out.push((block_at + a - at..block_at + b - at, *class));
                }
                i += 1;
            }
        }
    }
}

/// The code blocks of `block` (starting at `start` in `doc`), top-level or inside a quote or list, in order.
pub(crate) fn code_texts(doc: &Text, start: usize, block: &TopBlock) -> Vec<CodeText> {
    let codes: Vec<&Range<usize>> = block.nodes().iter().filter(|n| matches!(n.kind, NodeKind::Code { .. })).map(|n| &n.range).collect();
    if codes.is_empty() {
        return Vec::new();
    }
    let text = doc.slice_to_string(start..start + block.len());
    let lines = line_infos(doc, start, block, &text, 0);
    // Fence lines, by the start of their marker (spans are sorted by start).
    let fences: Vec<usize> = block.spans().iter().filter(|s| s.kind == SpanKind::Marker(MarkerKind::Fence)).map(|s| s.range.start).collect();
    codes
        .into_iter()
        .map(|node| {
            let mut code = CodeText { lang: None, text: String::new(), lines: Vec::new() };
            // The node starts inside its first line (after a list bullet or a quote marker).
            for line in lines.iter().filter(|l| l.end >= node.start && l.start < node.end) {
                let i = fences.partition_point(|&f| f < line.start);
                if let Some(&fence) = fences.get(i).filter(|&&f| f <= line.end) {
                    if fence == node.start {
                        code.lang = fence_language(&text[fence..line.end]).map(str::to_string);
                    }
                    continue;
                }
                if !code.lines.is_empty() {
                    code.text.push('\n');
                }
                let body = (line.start + line.prefix).min(line.end)..line.end;
                code.lines.push((code.text.len(), body.start, body.len()));
                code.text.push_str(&text[body]);
            }
            code
        })
        .collect()
}

/// What a block's result is kept by: its text hash and length (as [`TopBlock::text_hash`] keys layouts). A block's
/// classes are block-relative and depend only on its text, so an undo, or a reparse that renumbers blocks, finds its
/// result again.
type BlockKey = (u64, usize);

/// Results by text, shared with the background tasks: a list holding several fences sends them all again after an
/// edit in one, and only that one goes to the highlighter.
type TextCache = Arc<Mutex<HashMap<u64, CodeSpans>>>;

/// The classes of `block` (starting at `start` in `doc`): its code texts gathered, sent to `highlighter` (unless
/// `cache` knows them), made sorted and disjoint whatever it returned, and mapped back to the block. Runs on the
/// background executor: gathering the texts reads the whole block.
pub(crate) fn highlight_block(highlighter: &dyn Highlighter, cache: &TextCache, doc: &Text, start: usize, block: &TopBlock) -> Spans {
    let mut out = Vec::new();
    for code in code_texts(doc, start, block) {
        let key = code.key();
        let known = cache.lock().ok().and_then(|c| c.get(&key).cloned());
        let spans = known.unwrap_or_else(|| {
            let spans: CodeSpans = tidy(highlighter.highlight(code.lang.as_deref(), &code.text)).into();
            if let Ok(mut c) = cache.lock() {
                if c.len() >= KEEP {
                    c.clear();
                }
                c.insert(key, spans.clone());
            }
            spans
        });
        code.map_back(&spans, &mut out);
    }
    out
}

/// `spans` sorted and disjoint, without empty or plain ones.
fn tidy(mut spans: Spans) -> Spans {
    spans.retain(|(r, c)| r.start < r.end && *c != CodeClass::Plain);
    spans.sort_by_key(|(r, _)| r.start);
    let mut end = 0;
    spans.retain_mut(|(r, _)| {
        r.start = r.start.max(end);
        end = end.max(r.end);
        r.start < r.end
    });
    spans
}

/// A block's shown classes.
struct Shown {
    spans: CodeSpans,
    /// The block they are the result for; `None` while they are an older result mapped through edits.
    exact: Option<BlockKey>,
    used: u64,
}

/// A block waiting for the highlighter: the document and block as they were when asked (both shared, not copied).
struct Request {
    id: BlockId,
    key: BlockKey,
    doc: Text,
    start: usize,
    block: TopBlock,
}

/// Entries kept before the least recently used half goes.
const KEEP: usize = 2048;

/// A block with more classes than this shows plain while its new result is on its way, rather than map them all
/// through each keystroke on the UI thread (about 2,500 lines of code).
const MAP_LIMIT: usize = 20_000;

/// The editor's highlighting: results, what each block shows, and what is waiting for the highlighter.
#[derive(Default)]
pub(crate) struct Highlights {
    highlighter: Option<Arc<dyn Highlighter>>,
    /// Bumped by every new highlighter and document: a result asked for under another one is dropped.
    generation: u64,
    /// Results by block content, block-relative, with when each was last used.
    results: HashMap<BlockKey, (CodeSpans, u64)>,
    texts: TextCache,
    blocks: HashMap<BlockId, Shown>,
    /// Blocks to send to the highlighter, one request per block (the latest), and the blocks with one out.
    queue: Vec<Request>,
    in_flight: HashSet<BlockId>,
    /// A use counter, for dropping what hasn't been used for longest.
    clock: u64,
}

impl Highlights {
    /// What `block` (starting at `start` in `doc`) shows: its classes when its result is known, else what it showed
    /// before the last edits, mapped through them, with the block queued for the highlighter. Constant time: the
    /// block's text is read off the UI thread.
    pub fn spans_for(&mut self, doc: &Text, start: usize, block: &TopBlock) -> Option<CodeSpans> {
        self.highlighter.as_ref()?;
        // Only these can hold code; which of them do is found off the UI thread.
        if !matches!(block.kind(), BlockKind::Code { .. } | BlockKind::List { .. } | BlockKind::Quote) {
            return None;
        }
        self.clock += 1;
        let clock = self.clock;
        let key = (block.text_hash(), block.len());
        if let Some(shown) = self.blocks.get_mut(&block.id()) {
            shown.used = clock;
            if shown.exact == Some(key) {
                return (!shown.spans.is_empty()).then(|| shown.spans.clone());
            }
        }
        if let Some((spans, used)) = self.results.get_mut(&key) {
            *used = clock;
            let spans = spans.clone();
            self.blocks.insert(block.id(), Shown { spans: spans.clone(), exact: Some(key), used: clock });
            self.trim();
            return (!spans.is_empty()).then_some(spans);
        }
        let request = Request { id: block.id(), key, doc: doc.clone(), start, block: block.clone() };
        match self.queue.iter_mut().find(|r| r.id == block.id()) {
            Some(queued) => *queued = request,
            None => self.queue.push(request),
        }
        self.blocks.get(&block.id()).map(|s| s.spans.clone())
    }

    /// Carries the shown classes of the blocks `changes` touched (in `old`) into the blocks of `new` that now hold
    /// them, as an older result until the new one lands. Blocks it didn't touch keep theirs: they're block-relative.
    pub fn map(&mut self, old: &Syntax, new: &Syntax, changes: &ChangeDesc) {
        if self.blocks.is_empty() || changes.is_empty() {
            return;
        }
        let mut moved: Spans = Vec::new();
        for (from, to, _, _) in changes.changed_ranges(false) {
            // The block before an edit at a boundary can take the edit too.
            let mut pos = from.saturating_sub(1);
            while let Some((_, start, block)) = old.block_at(pos) {
                if let Some(shown) = self.blocks.remove(&block.id())
                    && shown.spans.len() <= MAP_LIMIT
                {
                    for (r, class) in shown.spans.iter() {
                        let a = changes.map_pos(start + r.start, Assoc::After);
                        let b = changes.map_pos(start + r.end, Assoc::Before);
                        if a < b {
                            moved.push((a..b, *class));
                        }
                    }
                }
                let end = start + block.len();
                if end > to || end <= pos {
                    break;
                }
                pos = end;
            }
        }
        moved.sort_by_key(|(r, _)| r.start);
        let mut by_block: Vec<(BlockId, Spans)> = Vec::new();
        for (r, class) in moved {
            let Some((_, start, block)) = new.block_at(r.start) else { continue };
            let r = r.start - start..r.end.min(start + block.len()) - start;
            match by_block.last_mut() {
                Some((id, spans)) if *id == block.id() => spans.push((r, class)),
                _ => by_block.push((block.id(), vec![(r, class)])),
            }
        }
        let clock = self.clock;
        for (id, spans) in by_block {
            self.blocks.insert(id, Shown { spans: spans.into(), exact: None, used: clock });
        }
    }

    /// The result for block `id` with content `key` (block-relative, sorted and disjoint), asked for under
    /// `generation`, kept unless it was asked of another highlighter or for another document. Returns whether the
    /// block may look different for it: a result with no classes for a block showing none (a list or quote without
    /// code) changes nothing on screen.
    fn landed(&mut self, generation: u64, id: BlockId, key: BlockKey, spans: Spans) -> bool {
        if generation != self.generation {
            return false;
        }
        self.in_flight.remove(&id);
        self.clock += 1;
        let shows = !spans.is_empty() || self.blocks.get(&id).is_some_and(|shown| !shown.spans.is_empty());
        self.results.insert(key, (spans.into(), self.clock));
        self.trim();
        shows
    }

    /// Starts over with `highlighter` (or none): nothing shown or known is kept, and results still on their way are
    /// dropped when they land.
    fn replaced(&self, highlighter: Option<Arc<dyn Highlighter>>) -> Highlights {
        Highlights { highlighter, generation: self.generation + 1, ..Highlights::default() }
    }

    /// Drops everything shown and known, keeping the highlighter (a new document).
    pub fn clear(&mut self) {
        *self = self.replaced(self.highlighter.clone());
    }

    fn trim(&mut self) {
        fn halve<K: Copy + Eq + Hash, V>(map: &mut HashMap<K, V>, used: impl Fn(&V) -> u64) {
            if map.len() > KEEP {
                let mut ages: Vec<u64> = map.values().map(&used).collect();
                let (_, median, _) = ages.select_nth_unstable(map.len() / 2);
                let median = *median;
                map.retain(|_, v| used(v) >= median);
            }
        }
        halve(&mut self.results, |v| v.1);
        halve(&mut self.blocks, |v| v.used);
    }
}

impl MarkdownEditor {
    /// Sets the highlighter code blocks are coloured by; `None` shows code plain (D17). Results still on their way
    /// from the one before are dropped.
    pub fn set_highlighter(&mut self, highlighter: Option<Arc<dyn Highlighter>>, cx: &mut Context<Self>) {
        self.highlights = self.highlights.replaced(highlighter);
        self.view.laid.clear();
        cx.notify();
    }

    /// Sends the blocks layout asked for to the highlighter on the background executor, one at a time per block (a
    /// block edited meanwhile goes again with its latest text when its result is back); a result that changes how a
    /// block looks relays out the blocks showing it.
    pub(crate) fn request_highlights(&mut self, cx: &mut Context<Self>) {
        let Some(highlighter) = self.highlights.highlighter.clone() else { return };
        let generation = self.highlights.generation;
        let queue = std::mem::take(&mut self.highlights.queue);
        for request in queue {
            if !self.highlights.in_flight.insert(request.id) {
                self.highlights.queue.push(request);
                continue;
            }
            let highlighter = highlighter.clone();
            let cache = self.highlights.texts.clone();
            let background = cx.background_executor().clone();
            let Request { id, key, doc, start, block } = request;
            cx.spawn(async move |this, cx| {
                let spans = background.spawn(async move { highlight_block(&*highlighter, &cache, &doc, start, &block) }).await;
                this.update(cx, |ed, cx| {
                    if ed.highlights.landed(generation, id, key, spans) {
                        ed.view.laid.clear();
                        cx.notify();
                    } else {
                        // No frame to draw: what waited for this block's result goes now, as that frame would have
                        // sent it.
                        ed.request_highlights(cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

/// The language label `block` (starting at `start` in `doc`) shows while a caret of `selection` is in one of its
/// fenced code blocks, top-level or in a quote or list, its fences showing (D10, D17): that fence's language word,
/// through the display transform in private mode (D25), and the fence's start in the block.
pub(crate) fn label_for(
    doc: &Text,
    start: usize,
    block: &TopBlock,
    reveal: &Reveal,
    selection: &Selection,
    transform: Option<&DisplayTransform>,
) -> Option<(SharedString, usize)> {
    if !reveal.shows_fences(block.id()) {
        return None;
    }
    // The fence holding a caret, as the reveal finds it (`Reveal::compute`).
    let carets = selection.ranges().iter().flat_map(|r| [r.from(), r.to()]).filter_map(|pos| pos.checked_sub(start));
    let node = carets
        .filter_map(|at| block.nodes().iter().find(|n| n.kind == (NodeKind::Code { fenced: true }) && n.range.start <= at && at <= n.range.end))
        .next()?;
    let fence_start = start + node.range.start;
    let fence = doc.slice_to_string(fence_start..doc.line_at(fence_start).to.min(start + node.range.end));
    let language = SharedString::from(fence_language(&fence)?.to_string());
    Some((shown_note(&language, transform), node.range.start))
}

/// A code card's language at its top right while the caret is in the block (D17, Typora `hands.md` §5): `top` is
/// the block's window y, `at` the fence's start in the block.
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_label(layout: &BlockLayout, top: f32, language: &str, at: usize, placement: &Placement, style: &EditorStyle, window: &mut Window, cx: &mut gpui::App) {
    if layout.card.is_none() {
        return;
    }
    let size = style.code_size * 0.8;
    let run = TextRun { len: language.len(), font: font(style.code_font_family.clone()), color: style.muted, background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(language.to_string().into(), size, &[run], None);
    let pad = f32::from(style.code_padding);
    let x = placement.column_left + placement.column_width - pad / 2.0 - f32::from(line.width);
    let line_height = size * 1.4;
    // The card of that fence starts half the padding above its opening line.
    let card_top = layout.slots[layout.plan.unit_at(at)].top - pad / 2.0;
    let y = top + card_top + pad / 4.0;
    line.paint(point(px(x), px(y)), line_height, gpui::TextAlign::Left, None, window, cx).ok();
}

#[cfg(test)]
mod tests;
