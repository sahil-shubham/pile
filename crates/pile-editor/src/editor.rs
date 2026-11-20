//! `MarkdownEditor`: the entity a host embeds (D18). It owns the `EditorState`, the reveal, the view (layout
//! cache, heights, viewport, scroll position) and the input state (drag, kill ring, composition), applies every
//! transaction in one place, and emits events. [`EditorElement`](crate::element::EditorElement) lays it out and
//! paints it each frame.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Bounds, ClipboardItem, Context, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Hsla, IntoElement,
    Modifiers, Pixels, Point, Render, ScrollDelta, SharedString, Subscription, Task, TextInputConfiguration, TouchPhase, UTF16Selection,
    Window, point, px,
};
use pile_markdown::commands::inline::{self, AutoPair};
use pile_markdown::commands::layout::{self as motion, Layout, Point as DocPoint, Rect as DocRect};
use pile_markdown::commands::{self, Command, KillRing, structure};
use pile_markdown::decoration::LineKind;
use pile_markdown::rangeset::{RangeSet, RangeValue, side};
use pile_markdown::reveal::{Freeze, Reveal, RevealInput};
use pile_markdown::syntax::{BlockId, MarkerKind, NodeKind, ParserFault, SpanKind, Syntax};
use pile_markdown::{
    Assoc, ChangeSet, Config, Edit, EditorState, Effect, HistoryPolicy, Input, Isolate, Origin, Px, SelRange, Selection, Text,
    Transaction, TransactionSpec, UserEvent, ViewMode,
};

use crate::element::EditorElement;
use crate::heights::{HeightOracle, HeightTree, LineMetrics};
use crate::keymap::{Bound, EditCommand, LayoutCommand};
use crate::layout::{BlockLayout, CaretBox, ColumnPreview, DisplayTransform, LayoutCache, Measure, Need, Rect};
use crate::style::EditorStyle;
use crate::viewport::{Autoscroll, ScrollAnchor, ScrollState, UnitAnchor, Viewport, resolve_autoscroll, viewport};

/// What the editor tells its host.
#[derive(Clone, Debug)]
pub enum EditorEvent {
    /// The document changed (pile's edit log subscribes to this).
    Changed { changes: ChangeSet, origin: Origin, version: u64 },
    SelectionChanged,
    /// The user scrolled, or the editor scrolled to show the caret.
    Scrolled,
    Focused,
    /// pile flushes and saves on this (`e3/interaction.md` §6.1).
    Blurred,
    /// A right click: where, and the document position under it (the host shows its context menu).
    SecondaryClick { position: Point<Pixels>, pos: usize },
    /// ⌘-click on a link, at document position `pos`; ⌘⇧-click asks for a new window. The caret doesn't move and
    /// nothing reveals.
    LinkClicked { url: String, pos: usize, new_window: bool },
    /// A click on an image (its row, or the preview under the caret's line): the host opens it in its viewer.
    /// `at` is its reference's document range, `reference` its source as written ([`MarkdownEditor::page_images`]
    /// lists the page's images to step through).
    OpenImage { at: Range<usize>, reference: SharedString },
    /// A window of the document failed to parse and shows as plain paragraphs until an edit there parses (D23
    /// layer 4). Sent when a syntax with a fault replaces one without; pile writes it to `.pile/faults/`.
    ParserFault(ParserFault),
    /// The find session's matches, current match or error changed (`find.rs`): the host's bar shows the count.
    SearchChanged,
    /// The page's search text that a Vim search waited for ([`crate::PageSearch`]) is made: the host runs the
    /// waiting search and the keys typed after it.
    PageSearchReady,
}

/// A mark the host draws over text (thread anchors behind it, pile's own quoted text in a colour), mapped through
/// every change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostMark {
    /// Painted behind the text.
    pub background: Option<Hsla>,
    /// The text's colour inside the mark (pile's faded `Meta` text in a thread).
    pub text: Option<Hsla>,
}

impl RangeValue for HostMark {
    fn start_side(&self) -> i32 {
        side::NON_INCLUSIVE_START
    }

    fn end_side(&self) -> i32 {
        side::NON_INCLUSIVE_END
    }

    fn is_point(&self) -> bool {
        false
    }
}

/// The view's own settings, apart from the document state's [`Config`] (`e3/interaction.md` §6.3).
#[derive(Clone, Debug, PartialEq)]
pub struct ViewConfig {
    /// How far the document scrolls past its last line.
    pub overscroll: Pixels,
    /// Space kept between the caret and the view's edges when scrolling to it (Typora's 140 px, D12).
    pub scroll_margin: Pixels,
    /// What assistive technology names the text area (D19), as `NSAccessibility`'s label.
    pub label: Option<SharedString>,
    /// Line numbers in code cards (PLAN E6, decided 2026-10-24: off, with a View setting), in a gutter inside the
    /// card's left padding (`e6/code-images.md` §1.2).
    pub line_numbers: bool,
    /// Focus mode (D25): everything outside the caret's block under [`EditorStyle::focus_veil`] (`modes.rs`).
    pub focus: bool,
    /// Typewriter mode (D25): the caret's row kept at the view's middle, with half a view of room above the first
    /// line and below the last (`modes.rs`).
    pub typewriter: bool,
    /// Where images show (PLAN E6, decided 2026-10-25): in rows under their lines, or only in a card under the
    /// caret's line (`figure.rs`).
    pub images: crate::figure::ImagePlacement,
}

impl Default for ViewConfig {
    fn default() -> Self {
        ViewConfig {
            overscroll: px(200.),
            scroll_margin: px(140.),
            label: None,
            line_numbers: false,
            focus: false,
            typewriter: false,
            images: crate::figure::ImagePlacement::InPage,
        }
    }
}

/// How a click selects, by click count; a drag extends by the same unit (CM6 `input.ts:553-604`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Granularity {
    Char,
    Word,
    Line,
}

/// A press that is selecting by dragging.
#[derive(Clone, Debug)]
pub(crate) struct MouseSelection {
    pub(crate) start: (usize, Assoc),
    pub(crate) granularity: Granularity,
    /// The selection before a shift-press, which the drag extends.
    pub(crate) extend: Option<Selection>,
}

/// A table column border being dragged (`e6/tables.md` §4.7): width moves between the two columns beside it, and
/// the table previews the runs the release writes.
#[derive(Clone, Debug)]
pub(crate) struct ColumnDrag {
    /// The block's index, and the grid's in its layout.
    pub(crate) block: usize,
    pub(crate) table: usize,
    /// The table's header line start in the document: what the release writes to.
    pub(crate) pos: usize,
    /// The border: column `border`'s left edge, between `border - 1` and `border`.
    pub(crate) border: usize,
    /// The press's window x.
    pub(crate) x0: f32,
    pub(crate) widths0: Vec<f32>,
    pub(crate) runs0: Vec<usize>,
    /// The narrowest a column gets.
    pub(crate) floor: f32,
    /// What the release writes, once the pointer moved.
    pub(crate) fractions: Option<Vec<f64>>,
    pub(crate) preview: Option<ColumnPreview>,
}

/// An input-method composition in progress (D13). The marked text is document text, but outside the undo
/// history: what it replaced is kept, so cancelling puts the document and selection back with no undo step, and
/// committing records one step from the original text to the committed one, which joins the typing around it as
/// ordinary typing does (Korean commits once per syllable, `e4/ime.md` §6.3, and a sentence mustn't take one ⌘Z
/// per syllable; Zed groups the same way, `input.rs:3073-3085`). It covers one caret: secondary carets go when a
/// composition starts (`e4/ime.md` G14), and it never spans a block split or holds a line break (G5).
#[derive(Clone, Debug)]
struct Composition {
    /// The marked text in the document.
    marked: Range<usize>,
    /// The text the composition replaced.
    original: String,
    /// The selection before it.
    selection: Selection,
}

/// How the editor ends a composition the input method didn't end itself (`e4/ime.md` §2.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// The marked text stays as it stands, as NSTextView does on a click [INFERENCE] (G6, G7, G9, and before a
    /// bound command, G3: "Enter commits first", D13).
    Commit,
    /// What the composition replaced comes back, with nothing to undo (⌘Z while composing).
    Cancel,
}

/// A scroll the next frame resolves, with fresh layout (D12; Zed `autoscroll.rs:493-496`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AutoscrollRequest {
    pub pos: usize,
    pub assoc: Assoc,
    pub strategy: Autoscroll,
}

/// The last frame's placement of the view: where the column is and how far it's scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Placement {
    pub bounds: Bounds<Pixels>,
    /// The column's left edge, in window coordinates.
    pub column_left: f32,
    pub column_width: f32,
    /// The top padding above the document's first block.
    pub pad: f32,
    /// The view's scroll offset: content y (`pad` + document y) at the view's top.
    pub scroll_top: f32,
}

impl Placement {
    /// The window y of document y 0.
    pub fn origin_y(self) -> f32 {
        f32::from(self.bounds.origin.y) + self.pad - self.scroll_top
    }

    pub fn to_doc(self, p: Point<Pixels>) -> (f32, f32) {
        (f32::from(p.x) - self.column_left, f32::from(p.y) - self.origin_y())
    }

    pub fn to_window(self, r: Rect) -> Bounds<Pixels> {
        let (x, y) = (self.column_left, self.origin_y());
        Bounds::from_corners(point(px(x + r.left), px(y + r.top)), point(px(x + r.right), px(y + r.bottom)))
    }

    /// The document y range on screen.
    pub fn visible(self) -> Range<f32> {
        let top = self.scroll_top - self.pad;
        top..top + f32::from(self.bounds.size.height)
    }
}

/// Layout passes per frame before giving up on convergence (CM6 stops after 6, `editorview.ts:446-450`; Zed
/// re-prepaints with a depth limit, `element.rs:9257-9279`).
const MAX_PASSES: usize = 4;
/// The tail of the pointer freeze after release (atomic-editor's `FREEZE_TAIL_MS`, `e3/interaction.md` §4.1).
pub(crate) const FREEZE_TAIL: Duration = Duration::from_millis(100);
/// Drag autoscroll starts this far inside the view's edge, so it works in full screen where the pointer can't go
/// past it (gpui-base's inner zone, `e3/interaction.md` §4.2).
const DRAG_ZONE: f32 = 16.0;
/// Where under the scroll top the anchor is taken, as `ScrollAnchor` does (CM6 `scrollAnchorAt`).
const ANCHOR_PROBE: f32 = 8.0;

/// The view: layout, heights, viewport and scroll.
pub(crate) struct View {
    pub cache: LayoutCache,
    pub heights: HeightTree,
    pub oracle: HeightOracle,
    /// What the oracle was measured for: style epoch and wrap width.
    oracle_for: (u64, f32),
    pub scroll: ScrollState,
    pub viewport: Option<Viewport>,
    /// Blocks laid out for the current state, by index; cleared by every change. What [`Layout`] queries read.
    pub laid: HashMap<usize, Rc<BlockLayout>>,
    pub autoscroll: Option<AutoscrollRequest>,
    pub placement: Option<Placement>,
    /// The scroll top of the frame before, for the viewport's bias.
    prev_scroll_top: f32,
    /// Tables scrolled sideways (row 71), by block and header line (block-relative): `BlockId` is stable across
    /// edits inside the block (`e6/tables.md` §4.6). Clamped to each table's overflow when applied; a table that
    /// stops overflowing loses its entry.
    pub table_scroll: HashMap<(BlockId, usize), f32>,
}

pub struct MarkdownEditor {
    state: EditorState,
    focus: FocusHandle,
    pub(crate) style: EditorStyle,
    /// Bumped with every style or display transform change; part of every layout's cache key.
    epoch: u64,
    view_config: ViewConfig,
    /// What is shaped instead of the text (private mode, D25), and a count of its changes, which key layouts as
    /// the style epoch does.
    display: Option<DisplayTransform>,
    display_epoch: u64,
    pub(crate) reveal: Reveal,
    /// Set from a press until [`FREEZE_TAIL`] after the release.
    pub(crate) pointer_frozen: bool,
    unfreeze: Option<Task<()>>,
    pub(crate) view: View,
    pub(crate) mouse: Option<MouseSelection>,
    pub(crate) column_drag: Option<ColumnDrag>,
    /// Code blocks' highlighting by block (D17, `highlight.rs`).
    pub(crate) highlights: crate::highlight::Highlights,
    /// What the host's image source said (`image.rs`), read by layout as it places image rows (`figure.rs`).
    pub(crate) images: std::cell::RefCell<crate::image::Images>,
    /// The formulas' renders (`math.rs`), read by layout as it lays out formulas (`atom.rs`).
    pub(crate) formulas: std::cell::RefCell<crate::math::Formulas>,
    /// The long press's selection, its handles and edit menu (`touch.rs`, E4 item 4).
    pub(crate) touch: crate::touch::TouchSelection,
    kill_ring: KillRing,
    auto_pair: AutoPair,
    host_marks: RangeSet<HostMark>,
    /// The host marks' text colours, document positions in order: what layout colours text by.
    host_text: Vec<(Range<usize>, Hsla)>,
    composition: Option<Composition>,
    /// The next user transaction starts a new undo step.
    barrier: bool,
    pub(crate) caret_visible: bool,
    blink_task: Option<Task<()>>,
    parse_task: Option<Task<()>>,
    pub(crate) bindings: Rc<Vec<(std::any::TypeId, Bound)>>,
    /// Focus and typewriter modes' state (`modes.rs`).
    pub(crate) modes: crate::modes::Modes,
    /// The find session (`find.rs`).
    pub(crate) find: crate::find::Find,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<EditorEvent> for MarkdownEditor {}

impl Focusable for MarkdownEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MarkdownEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        EditorElement::new(cx.entity()).with_label(self.view_config.label.clone())
    }
}

impl MarkdownEditor {
    pub fn new(text: Text, config: Arc<Config>, style: EditorStyle, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = EditorState::new(text, config);
        let focus = cx.focus_handle();
        let subscriptions = vec![
            cx.on_focus(&focus, window, |ed, _, cx| {
                ed.restart_blink(cx);
                cx.emit(EditorEvent::Focused);
                cx.notify();
            }),
            cx.on_blur(&focus, window, |ed, _, cx| {
                // Focus leaving ends a composition with its text as it stands (`e4/ime.md` G7); AppKit is told to
                // drop its marked text on the next focused frame (the `gpui-pre-macos` patch, §4).
                ed.end_composition(End::Commit, cx);
                ed.blink_task = None;
                ed.mouse = None;
                cx.emit(EditorEvent::Blurred);
                cx.notify();
            }),
            // The caret shows only in the window in front (`element.rs`): coming back shows it at once and starts the
            // blink over; going behind stops the blink, so a window behind never repaints for it.
            cx.observe_window_activation(window, |ed, window, cx| {
                if window.is_window_active() && ed.focus.is_focused(window) {
                    ed.restart_blink(cx);
                } else {
                    ed.blink_task = None;
                }
                cx.notify();
            }),
        ];
        let oracle = oracle_for(&style, window, 700.0, state.config());
        let heights = HeightTree::new(state.syntax(), state.doc(), &oracle);
        let anchor = ScrollAnchor::from_scroll_top(state.syntax(), &heights, 0.0);
        let reveal = Reveal::compute(state.doc(), state.syntax(), state.selection(), RevealInput { freeze: None }, &Reveal::default(), ChangeSet::empty(state.doc().len()).desc());
        let mut editor = MarkdownEditor {
            state,
            focus,
            style,
            epoch: 0,
            view_config: ViewConfig::default(),
            display: None,
            display_epoch: 0,
            reveal,
            pointer_frozen: false,
            unfreeze: None,
            view: View {
                cache: LayoutCache::default(),
                heights,
                oracle,
                oracle_for: (0, 700.0),
                scroll: ScrollState::Anchored { anchor, unit: None },
                viewport: None,
                laid: HashMap::new(),
                autoscroll: None,
                placement: None,
                prev_scroll_top: 0.0,
                table_scroll: HashMap::new(),
            },
            mouse: None,
            column_drag: None,
            highlights: Default::default(),
            images: Default::default(),
            formulas: Default::default(),
            touch: Default::default(),
            kill_ring: KillRing::default(),
            auto_pair: AutoPair::default(),
            host_marks: RangeSet::empty(),
            host_text: Vec::new(),
            composition: None,
            barrier: false,
            caret_visible: true,
            blink_task: None,
            parse_task: None,
            bindings: Rc::new(crate::keymap::action_table()),
            modes: Default::default(),
            find: Default::default(),
            _subscriptions: subscriptions,
        };
        editor.sync_fold();
        editor.parse_in_background(cx);
        editor
    }

    // --- Reads. ---

    pub fn state(&self) -> &EditorState {
        &self.state
    }

    pub fn text(&self) -> &Text {
        self.state.doc()
    }

    pub fn selection(&self) -> &Selection {
        self.state.selection()
    }

    pub fn version(&self) -> u64 {
        self.state.version()
    }

    pub(crate) fn focus_handle_ref(&self) -> &FocusHandle {
        &self.focus
    }

    pub fn style(&self) -> &EditorStyle {
        &self.style
    }

    pub fn view_config(&self) -> &ViewConfig {
        &self.view_config
    }

    pub fn host_marks(&self) -> &RangeSet<HostMark> {
        &self.host_marks
    }

    /// The text an input method is composing, if any.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.composition.as_ref().map(|c| c.marked.clone())
    }

    /// The element's bounds in the last frame.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.view.placement.map(|p| p.bounds)
    }

    pub fn scroll_state(&self) -> ScrollState {
        self.view.scroll
    }

    /// The scroll offset of the last frame: 0 at the top.
    pub fn scroll_top(&self) -> f32 {
        self.view.placement.map_or(0.0, |p| p.scroll_top)
    }

    pub fn at_top(&self) -> bool {
        self.scroll_top() <= 0.0
    }

    /// The document's laid-out height (measured where laid out, estimated elsewhere).
    pub fn content_height(&self) -> f32 {
        self.view.heights.total()
    }

    /// The document's height with the blocks on screen laid out for the current text now, not at the next frame's
    /// prepaint: what a host sizing the editor in its own render reads (pile's thread cards grow with their text on
    /// the frame it changes). Lays out at the last frame's width; before the first frame, the estimate.
    pub fn measured_height(&mut self, window: &Window) -> f32 {
        if let Some(p) = self.view.placement {
            let visible = p.visible();
            self.ensure_span(visible.start - crate::viewport::MARGIN, visible.end + crate::viewport::MARGIN, window);
            let main = self.state.selection().main();
            for pos in [main.anchor(), main.head()] {
                self.ensure_pos(pos, window);
            }
        }
        self.view.heights.total()
    }

    /// What the unit holding `pos` shows, as shaped: its text with markers hidden, or what the display transform
    /// made of it (private mode). `None` when that unit isn't laid out.
    pub fn shown_text(&self, pos: usize) -> Option<String> {
        let (i, start, _) = self.state.syntax().block_at(pos)?;
        let layout = self.view.laid.get(&i)?;
        let k = layout.plan.unit_at(pos - start);
        Some(layout.slots[k].unit.as_ref()?.shown_text()?.to_string())
    }

    /// Units shaped since the editor was made: what a change cost in layout.
    pub fn shaped_units(&self) -> u64 {
        self.view.cache.shaped_units()
    }

    /// The document range of the blocks on screen in the last frame.
    pub fn visible_range(&self) -> Range<usize> {
        let Some(p) = self.view.placement else { return 0..0 };
        let vis = p.visible();
        let syntax = self.state.syntax();
        let (first, _) = self.view.heights.block_at_y(vis.start);
        let (last, _) = self.view.heights.block_at_y(vis.end);
        let start = syntax.block(first).map_or(0, |(s, _)| s);
        let end = syntax.block(last).map_or(self.state.doc().len(), |(s, b)| s + b.len());
        start..end
    }

    /// How many body rows fit on screen (Vim's page size).
    pub fn visible_rows(&self) -> usize {
        let h = self.view.placement.map_or(0.0, |p| f32::from(p.bounds.size.height));
        (h / f32::from(self.style.line_height(LineKind::Paragraph))).floor() as usize
    }

    /// The window rectangle of `range` (the union of its rows, wrap- and conceal-aware), or `None` when it isn't
    /// laid out (above or below the view, D13).
    pub fn bounds_for_range(&self, range: Range<usize>) -> Option<Bounds<Pixels>> {
        let p = self.view.placement?;
        let union = self.rects_for_range(range.start, range.end).into_iter().reduce(|a, b| Rect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        })?;
        Some(p.to_window(union))
    }

    /// The caret's window rectangle at `pos`, if it is laid out.
    pub fn bounds_for_offset(&self, pos: usize, assoc: Assoc) -> Option<Bounds<Pixels>> {
        let p = self.view.placement?;
        let rect = self.doc_layout().coords_at(pos, assoc)?;
        Some(p.to_window(Rect { left: rect.left, top: rect.top, right: rect.right + 1.0, bottom: rect.bottom }))
    }

    /// One row down (`forward`) or up from the character at `at`, for a host that keeps a caret of its own, as Vim does
    /// its block: where ↓ and ↑ would take a caret there ([`motion::row_step`]), or with `select` a selection's head.
    /// It reads the layout as the last frame and [`Self::lay_out_rows`] left it.
    pub fn row_step(&self, at: usize, forward: bool, goal: Option<Px>, select: bool) -> motion::RowStep {
        motion::row_step(&self.state, &self.doc_layout(), at, forward, goal, select)
    }

    /// Lays out the rows around `pos`, which [`Self::row_step`] reads (D11): the host asks before its keys do, as the
    /// editor does before its own layout commands.
    pub fn lay_out_rows(&mut self, pos: usize, window: &Window) {
        self.lay_out_around(pos, self.row_reach(), window);
    }

    /// The row of an empty document, which has no blocks: one body line at the top.
    pub(crate) fn empty_row(&self) -> Rect {
        let lh = f32::from(self.style.line_height(LineKind::Paragraph));
        Rect { left: 0.0, top: 0.0, right: 0.0, bottom: lh }
    }

    /// The painted caret at `pos` in document coordinates ([`crate::layout::UnitLayout::caret`], `e7/caret.md`):
    /// the text's height centred in its row, and the cell a block covers. An empty document's is a body line's,
    /// its cell a `0` in the body font. `None` when it isn't laid out.
    pub(crate) fn caret_box(&self, pos: usize, assoc: Assoc, window: &Window) -> Option<CaretBox> {
        match self.state.syntax().block_at(pos) {
            Some((i, start, _)) => Some(self.view.laid.get(&i)?.caret(pos - start, assoc, window.text_system())?.offset(0.0, self.view.heights.top_of(i))),
            None => {
                let row = self.empty_row();
                let ts = window.text_system();
                let font = ts.resolve_font(&self.style.base_font(LineKind::Paragraph));
                let size = self.style.body_size;
                // The font's descent is negative here (below the baseline); a shaped line's is positive.
                let (ascent, descent) = (f32::from(ts.ascent(font, size)), f32::from(ts.descent(font, size)).abs());
                let pad = ((row.height() - ascent - descent) / 2.0).max(0.0);
                let rect = Rect { top: row.top + pad, bottom: row.bottom - pad, ..row };
                let cell = ts.ch_advance(font, size).map_or(f32::from(size) / 2.0, f32::from);
                let baseline = row.top + (row.height() - ascent - descent) / 2.0 + ascent;
                Some(CaretBox { rect, size: size.into(), cell, glyphs: Default::default(), baseline })
            }
        }
    }

    /// Document rectangles of `from..to` over what is laid out (a caret-wide one for an empty range).
    pub(crate) fn rects_for_range(&self, from: usize, to: usize) -> Vec<Rect> {
        let syntax = self.state.syntax();
        let (Some((first, _, _)), Some((last, _, _))) = (syntax.block_at(from), syntax.block_at(to)) else { return Vec::new() };
        let mut rects = Vec::new();
        for i in first..=last {
            let (Some(layout), Some((start, block))) = (self.view.laid.get(&i), syntax.block(i)) else { continue };
            let top = self.view.heights.top_of(i);
            let a = from.max(start) - start;
            let b = to.min(start + block.len()) - start;
            if from == to {
                if let Some(r) = layout.row_box(a, Assoc::Before) {
                    rects.push(Rect { right: r.left + 1.0, ..r }.offset(0.0, top));
                }
                continue;
            }
            rects.extend(layout.range_rects(a, b).into_iter().map(|r| r.offset(0.0, top)));
        }
        rects
    }

    // --- Writes. ---

    /// Applies a command's result; `false` if it was `None`. A user transaction other than a composition update
    /// commits a composition first, so a command never runs inside marked text and a selection set from elsewhere
    /// ends it (`e4/ime.md` G3, G9). Committing leaves the bytes as they are, so `spec` still applies.
    pub fn dispatch(&mut self, spec: Option<TransactionSpec>, cx: &mut Context<Self>) -> bool {
        match spec {
            Some(spec) => {
                let composing = spec.origin.user_event == Some(UserEvent::Input(Input::Compose));
                if !composing && spec.origin.history != HistoryPolicy::Skip {
                    self.end_composition(End::Commit, cx);
                }
                let spec = self.with_barrier(spec);
                let tr = self.state.update(spec);
                self.apply(tr, cx);
                true
            }
            None => false,
        }
    }

    /// Runs a pure command, on the document with any composition committed (the command reads the selection, which
    /// inside marked text is the input method's).
    pub fn run(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        self.end_composition(End::Commit, cx);
        let spec = command(&self.state);
        self.dispatch(spec, cx)
    }

    /// An edit from elsewhere (a reload, an agent, sync): never moves the caret except to map it, never joins the
    /// user's undo.
    pub fn apply_external(&mut self, changes: ChangeSet, origin: Origin, cx: &mut Context<Self>) {
        let spec = TransactionSpec { changes: pile_markdown::Changes::Set(changes), origin, ..TransactionSpec::default() };
        let tr = self.state.update(spec);
        self.apply(tr, cx);
    }

    /// A new document: a new state, history, reveal and scroll. What the view kept by block (tables' scroll, a
    /// column drag, formulas' last good renders) goes: block ids start again with each parse.
    pub fn set_document(&mut self, text: Text, selection: Selection, cx: &mut Context<Self>) {
        self.state = EditorState::with_selection(text, selection, self.state.config().clone());
        self.view.heights = HeightTree::new(self.state.syntax(), self.state.doc(), &self.view.oracle);
        let anchor = ScrollAnchor::from_scroll_top(self.state.syntax(), &self.view.heights, 0.0);
        self.view.scroll = ScrollState::Anchored { anchor, unit: None };
        self.view.viewport = None;
        self.view.laid.clear();
        self.view.cache.clear();
        self.view.table_scroll.clear();
        self.column_drag = None;
        self.formulas.get_mut().forget_slots();
        self.composition = None;
        self.mouse = None;
        self.host_marks = RangeSet::empty();
        self.host_text.clear();
        self.highlights.clear();
        self.reset_modes();
        self.find_reset(cx);
        self.reveal = self.compute_reveal(&Reveal::default(), ChangeSet::empty(self.state.doc().len()).desc());
        self.sync_fold();
        self.parse_in_background(cx);
        if let Some(fault) = self.state.syntax().fault() {
            cx.emit(EditorEvent::ParserFault(fault.clone()));
        }
        cx.emit(EditorEvent::SelectionChanged);
        cx.notify();
    }

    pub fn set_selection(&mut self, selection: Selection, scroll: bool, cx: &mut Context<Self>) {
        let mut spec = TransactionSpec::select(selection).with_user_event(UserEvent::Select(pile_markdown::Select::Keyboard));
        spec.scroll_into_view = scroll;
        self.dispatch(Some(spec), cx);
    }

    pub fn scroll_into_view(&mut self, pos: usize, strategy: Autoscroll, cx: &mut Context<Self>) {
        self.view.autoscroll = Some(AutoscrollRequest { pos, assoc: Assoc::After, strategy });
        cx.notify();
    }

    pub fn set_style(&mut self, style: EditorStyle, cx: &mut Context<Self>) {
        if style != self.style {
            self.style = style;
            self.epoch += 1;
            self.view.laid.clear();
            cx.notify();
        }
    }

    /// New view settings. Turning typewriter mode on or off changes the room above the first line, which moves
    /// nothing on screen: the next frame keeps the top row where it was (row 138), and the caret isn't centred
    /// until the next key (Typora's toggle, `e7/modes-find.md` §2.4). Moving images between the page and the
    /// caret's line adds or takes away their rows: the caret's row stays where it is on screen (the top row when
    /// the caret is out of view), and the caret stays.
    pub fn set_view_config(&mut self, config: ViewConfig, cx: &mut Context<Self>) {
        // Line numbers move code's inset: every code unit lays out again.
        if config.line_numbers != self.view_config.line_numbers {
            self.epoch += 1;
            self.view.laid.clear();
        }
        if config.images != self.view_config.images {
            let keep = self.caret_row().or_else(|| self.top_row().map(|(pos, dy)| (pos, Assoc::After, dy)));
            self.view.oracle.images = self.images.get_mut().has_source() && config.images == crate::figure::ImagePlacement::InPage;
            self.epoch += 1;
            self.view.laid.clear();
            // From the bottom too: the caret's row is what stays, and the view leaves the bottom for an anchor if
            // that's where the row puts it.
            if let Some((pos, assoc, dy)) = keep {
                self.view.autoscroll = Some(AutoscrollRequest { pos, assoc, strategy: Autoscroll::Keep { dy } });
            }
        }
        // Each mode's state starts over only when that mode is turned on or off (a pending centring survives
        // toggling focus; a lifted veil survives toggling typewriter).
        if config.focus != self.view_config.focus {
            self.reset_focus();
        }
        if config.typewriter != self.view_config.typewriter {
            self.reset_typewriter();
        }
        self.view_config = config;
        cx.notify();
    }

    /// The caret's head and side, and how far its row's top is below the view's top, while that row is laid out
    /// and in view.
    fn caret_row(&self) -> Option<(usize, Assoc, f32)> {
        let p = self.view.placement?;
        let main = self.state.selection().main();
        let (pos, assoc) = (main.head(), main.assoc().unwrap_or(Assoc::After));
        let (i, start, _) = self.state.syntax().block_at(pos)?;
        let row = self.view.laid.get(&i)?.row_box(pos - start, assoc)?;
        let dy = self.view.heights.top_of(i) + p.pad + row.top - p.scroll_top;
        (0.0..f32::from(p.bounds.size.height)).contains(&dy).then_some((pos, assoc, dy))
    }

    /// A new state configuration (read-only, word breaker, history, view mode, parsing); document, selection and
    /// history stay. Turning read-only commits a composition first: no input method can end it once the document
    /// takes no text. Turning parsing on or off starts the syntax over, and the view with it.
    pub fn set_config(&mut self, config: Arc<Config>, cx: &mut Context<Self>) {
        if config.read_only {
            self.end_composition(End::Commit, cx);
        }
        let old = self.state.clone();
        self.state = self.state.reconfigure(config);
        let new = self.state.config().clone();
        if !Arc::ptr_eq(old.syntax(), self.state.syntax()) {
            // New blocks (new ids): new heights, scrolled to where the view was.
            let scroll_top = self.scroll_top() - self.view.placement.map_or(0.0, |p| p.pad);
            self.view.oracle.line_breaks = new.line_breaks;
            self.view.oracle.source = new.shows_source();
            self.view.heights = HeightTree::new(self.state.syntax(), self.state.doc(), &self.view.oracle);
            let anchor = ScrollAnchor::from_scroll_top(self.state.syntax(), &self.view.heights, scroll_top.max(0.0));
            self.view.scroll = ScrollState::Anchored { anchor, unit: None };
            self.view.viewport = None;
            self.view.laid.clear();
            self.reveal = self.compute_reveal(&Reveal::default(), ChangeSet::empty(self.state.doc().len()).desc());
            self.parse_in_background(cx);
            if let Some(fault) = self.state.syntax().fault() {
                cx.emit(EditorEvent::ParserFault(fault.clone()));
            }
        } else if new.line_breaks != old.config().line_breaks || new.shows_source() != old.config().shows_source() {
            // How soft breaks show and whether the page is source decide every block's units and heights, so the
            // oracle (whose metrics don't depend on them) takes the new mode now: a command or geometry query
            // before the next frame lays out in it.
            self.view.oracle.line_breaks = new.line_breaks;
            self.view.oracle.source = new.shows_source();
            self.view.heights.reestimate(self.state.syntax(), self.state.doc(), &self.view.oracle);
            self.view.laid.clear();
        }
        self.modes.ranges = None;
        self.sync_fold();
        self.find_reconfigured(cx);
        cx.notify();
    }

    /// Switches between the page and source (D18), with `style` for the new mode, keeping what the user sees:
    /// the line at the top of the view stays at the same height (Typora rows 12 and 13), and the selection stays
    /// where it is, but for ends the page can't show (inside a hidden prefix, on a setext underline or a table's
    /// delimiter row), which go to the nearest place it can. The caret isn't scrolled to.
    pub fn set_view_mode(&mut self, mode: ViewMode, style: EditorStyle, cx: &mut Context<Self>) {
        if mode == self.state.config().mode {
            self.set_style(style, cx);
            return;
        }
        self.end_composition(End::Commit, cx);
        let keep = self.top_row();
        let config = Config { mode, ..(**self.state.config()).clone() };
        self.set_config(Arc::new(config), cx);
        self.set_style(style, cx);
        // A goal column is in pixels of the old layout (D5).
        let selection = self.state.selection();
        let cleared = Selection::new(selection.ranges().iter().map(|r| r.with_goal_x(None)), selection.main_index());
        let selection = commands::page_selection(&self.state, &cleared).unwrap_or(cleared);
        let tr = self.state.update(TransactionSpec::select(selection).with_history(HistoryPolicy::Skip));
        self.apply(tr, cx);
        self.view.autoscroll = None;
        if let Some((pos, dy)) = keep
            && self.view.scroll != ScrollState::Bottom
        {
            self.view.autoscroll = Some(AutoscrollRequest { pos, assoc: Assoc::After, strategy: Autoscroll::Keep { dy } });
        }
        cx.notify();
    }

    /// The first caret stop of the row at the top of the view (the row whose bottom is past the anchor probe) and
    /// how far that row's top is below the view's top (negative when it is partly above). `None` before the first
    /// frame or when that row isn't laid out.
    pub(crate) fn top_row(&self) -> Option<(usize, f32)> {
        let p = self.view.placement?;
        let y = p.scroll_top - p.pad + ANCHOR_PROBE;
        let (i, top) = self.view.heights.block_at_y(y.max(0.0));
        let (start, _) = self.state.syntax().block(i)?;
        let (pos, row_top) = self.view.laid.get(&i)?.row_at(y - top)?;
        Some((start + pos, top + row_top + p.pad - p.scroll_top))
    }

    /// The next user edit starts a new undo step (Vim's Insert session, `e3/interaction.md` §6.1).
    pub fn history_barrier(&mut self) {
        self.barrier = true;
    }

    /// Opens a held undo group: every edit until [`MarkdownEditor::end_history_group`] is one undo step, whatever
    /// its isolation (Vim's Insert session, `o` included, is one `u`), except that a paste or a drop is a step of
    /// its own and a pause (`HistoryConfig::held_pause_ms`) starts the next step. An undo or redo ends it; edits
    /// from elsewhere are mapped over it and never join it.
    pub fn begin_history_group(&mut self, cx: &mut Context<Self>) {
        self.hold_history(true, cx);
    }

    pub fn end_history_group(&mut self, cx: &mut Context<Self>) {
        self.hold_history(false, cx);
    }

    /// Starts the next step of an open held group, as a pause would (the window went to the background). Does
    /// nothing when no group is held.
    pub fn split_history_group(&mut self, cx: &mut Context<Self>) {
        if self.state.history().is_held() {
            self.hold_history(true, cx);
        }
    }

    fn hold_history(&mut self, open: bool, cx: &mut Context<Self>) {
        let tr = self.state.update(TransactionSpec::effects([Effect::HoldHistory(open)]));
        self.apply(tr, cx);
    }

    /// Undoes the last step (⌘Z, Vim's `u`, the host's Edit menu); with text marked, takes back the composition
    /// only. Returns whether anything changed.
    pub fn undo(&mut self, cx: &mut Context<Self>) -> bool {
        if self.composition.is_some() {
            self.end_composition(End::Cancel, cx);
            return true;
        }
        let Some(tr) = pile_markdown::undo(&self.state) else { return false };
        self.apply(tr, cx);
        self.keep_selection_on_page(cx);
        true
    }

    /// Redoes the last undone step. Returns whether anything changed.
    pub fn redo(&mut self, cx: &mut Context<Self>) -> bool {
        self.end_composition(End::Commit, cx);
        let Some(tr) = pile_markdown::redo(&self.state) else { return false };
        self.apply(tr, cx);
        self.keep_selection_on_page(cx);
        true
    }

    /// An undo on the page can bring back a selection made in source, inside a prefix: it moves where the page can
    /// show it, with no history step (undo skips the filters that would).
    fn keep_selection_on_page(&mut self, cx: &mut Context<Self>) {
        if let Some(selection) = commands::page_selection(&self.state, self.state.selection()) {
            let tr = self.state.update(TransactionSpec::select(selection).with_history(HistoryPolicy::Skip));
            self.apply(tr, cx);
        }
    }

    /// Shapes what `transform` makes of each unit's shown text instead of the text (private mode, D25). It must
    /// keep the byte length at every char boundary, so offsets, the caret, selections and clicks stay the real
    /// text's; styling comes from the real text. `None` shows the text.
    pub fn set_display_transform(&mut self, transform: Option<DisplayTransform>, cx: &mut Context<Self>) {
        self.display = transform;
        self.display_epoch += 1;
        self.view.laid.clear();
        cx.notify();
    }

    /// What is shaped instead of the text (private mode, D25), if anything.
    pub(crate) fn display_transform(&self) -> Option<&DisplayTransform> {
        self.display.as_ref()
    }

    /// Draws images through `source` (D18, PLAN E6): in rows under the lines that hold them, or under the caret's
    /// line ([`ViewConfig::images`]); `None` draws none. What the old source said is dropped.
    pub fn set_image_source(&mut self, source: Option<Arc<dyn crate::image::ImageSource>>, cx: &mut Context<Self>) {
        let images = self.images.get_mut();
        images.set_source(source);
        let rows = images.has_source() && self.view_config.images == crate::figure::ImagePlacement::InPage;
        if self.view.oracle.images != rows {
            self.view.oracle.images = rows;
            self.view.heights.reestimate(self.state.syntax(), self.state.doc(), &self.view.oracle);
        }
        self.view.laid.clear();
        cx.notify();
    }

    /// Files may have appeared or changed (the window was activated, the host stored an image): images that
    /// couldn't be shown are asked about again (row 101, `e6/code-images.md` §2.5).
    pub fn images_changed(&mut self, cx: &mut Context<Self>) {
        self.images.get_mut().images_changed();
        self.view.laid.clear();
        cx.notify();
    }

    /// Sends what layout and paint asked the image source for to the background executor; each answer relays out
    /// and repaints.
    pub(crate) fn request_images(&mut self, cx: &mut Context<Self>) {
        self.images.get_mut().request(cx, |ed| ed.images.get_mut(), |ed, cx| {
            ed.view.laid.clear();
            cx.notify();
        });
    }

    /// Whether images are being looked up or loaded (tests and the bench wait on it).
    pub fn images_idle(&self) -> bool {
        self.images.borrow().is_idle()
    }

    /// Sends the formulas layout asked for to the background executor to render; each render relays out and
    /// repaints (`math.rs`, never on the UI thread).
    pub(crate) fn request_math(&mut self, cx: &mut Context<Self>) {
        self.formulas.get_mut().request(cx, |ed| ed.formulas.get_mut(), |ed, cx| {
            ed.view.laid.clear();
            cx.notify();
        });
    }

    /// Whether formulas are waiting to render (tests and the bench wait on it).
    pub fn math_idle(&self) -> bool {
        self.formulas.borrow().is_idle()
    }

    /// The images laid out now, in document order: each reference's document range, its source as written, and
    /// what its place shows.
    pub fn laid_out_images(&self) -> Vec<(Range<usize>, SharedString, crate::figure::Shows)> {
        let syntax = self.state.syntax();
        let mut blocks: Vec<(&usize, &Rc<BlockLayout>)> = self.view.laid.iter().collect();
        blocks.sort_unstable_by_key(|(i, _)| **i);
        blocks
            .into_iter()
            .filter_map(|(&i, layout)| Some((syntax.block(i)?.0, layout)))
            .flat_map(|(start, layout)| layout.figures.iter().map(move |f| (start + f.span.start..start + f.span.end, f.source.clone(), f.shows.clone())))
            .collect()
    }

    /// The host's image source, for its viewer to read the images it opens with.
    pub fn image_source(&self) -> Option<Arc<dyn crate::image::ImageSource>> {
        self.images.borrow().source().cloned()
    }

    /// Every image in the document, in order: what the viewer steps through with ← and →.
    pub fn page_images(&self) -> Vec<crate::figure::PageImage> {
        let doc = self.state.doc();
        let blocks = self.state.syntax().blocks().map(|(start, block)| (start, block, doc.slice_to_string(start..start + block.len())));
        crate::figure::page_images(blocks)
    }

    pub fn set_host_marks(&mut self, marks: RangeSet<HostMark>, cx: &mut Context<Self>) {
        self.host_marks = marks;
        let host_text = host_text(&self.host_marks);
        if host_text != self.host_text {
            self.host_text = host_text;
            self.view.laid.clear();
        }
        cx.notify();
    }

    pub fn set_auto_pair(&mut self, auto_pair: AutoPair) {
        self.auto_pair = auto_pair;
    }

    fn with_barrier(&mut self, spec: TransactionSpec) -> TransactionSpec {
        let empty = matches!(&spec.changes, pile_markdown::Changes::Edits(e) if e.is_empty());
        if self.barrier && spec.origin.history == HistoryPolicy::Record && !empty {
            self.barrier = false;
            return spec.with_history(HistoryPolicy::Isolate(Isolate::Before));
        }
        spec
    }

    fn compute_reveal(&self, previous: &Reveal, changes: &pile_markdown::ChangeDesc) -> Reveal {
        let freeze = if self.composition.is_some() {
            Some(Freeze::Composing)
        } else if self.pointer_frozen {
            Some(Freeze::Pointer)
        } else {
            None
        };
        Reveal::compute(self.state.doc(), self.state.syntax(), self.state.selection(), RevealInput { freeze }, previous, changes)
    }

    /// The one place a transaction lands: state, heights (once per installed `Syntax`, `e3/layout.md` §3.3),
    /// scroll position, viewport, marks, reveal, events.
    pub(crate) fn apply(&mut self, tr: Transaction, cx: &mut Context<Self>) {
        let new = self.state.apply(&tr);
        let old = std::mem::replace(&mut self.state, new);
        let changes = tr.changes().desc().clone();
        if !Arc::ptr_eq(old.syntax(), self.state.syntax()) {
            let (syntax, doc) = (self.state.syntax(), self.state.doc());
            match syntax.last_reparse() {
                Some(reparse) => self.view.heights.apply_reparse(syntax, doc, reparse, &self.view.oracle),
                None => self.view.heights.rebuild(syntax, doc, &self.view.oracle),
            }
            self.view.viewport = self.view.viewport.as_ref().map(|vp| vp.map(old.syntax(), &changes, syntax));
        }
        if tr.doc_changed() {
            self.view.scroll = self.view.scroll.map(&changes);
            self.host_marks = self.host_marks.map(&changes);
            self.highlights.map(old.syntax(), self.state.syntax(), &changes);
            self.formulas.get_mut().map(&changes);
            if !self.host_text.is_empty() {
                self.host_text = host_text(&self.host_marks);
            }
            let composing = tr.user_event() == Some(UserEvent::Input(Input::Compose));
            // An edit inside the marked text from elsewhere makes "what the composition replaced" meaningless: the
            // composition ends there, its text staying as it stands.
            if !composing && self.composition.as_ref().is_some_and(|c| edits_inside(&changes, &c.marked)) {
                self.composition = None;
            }
            if let Some(c) = self.composition.as_mut() {
                let old = c.marked.clone();
                let start = changes.map_pos(old.start, Assoc::After);
                c.marked = start..changes.map_pos(old.end, Assoc::Before).max(start);
                if !composing {
                    // Another edit (an external one, an agent's) moves what a cancel would put back. The saved
                    // selection is in the document as it was before the composition: positions before the
                    // replaced text map as they are, positions after it through where they stand now, and
                    // positions inside it keep their offset from its start.
                    let orig = c.original.len();
                    let map = |p: usize| {
                        if p <= old.start {
                            changes.map_pos(p, Assoc::Before)
                        } else if p >= old.start + orig {
                            changes.map_pos(p - orig + old.len(), Assoc::After) - c.marked.len() + orig
                        } else {
                            start + (p - old.start)
                        }
                    };
                    let ranges: Vec<SelRange> = c.selection.ranges().iter().map(|r| SelRange::range(map(r.anchor()), map(r.head()))).collect();
                    c.selection = Selection::new(ranges, c.selection.main_index());
                }
            }
            if let Some(a) = self.view.autoscroll.as_mut() {
                a.pos = changes.map_pos(a.pos, Assoc::Before);
            }
            // Typing ends a drag (CM6 `input.ts:395-397`).
            if tr.user_event().is_some_and(|e| e.is_input() || e.is_delete()) {
                self.mouse = None;
            }
        }
        self.reveal = self.compute_reveal(&self.reveal, &changes);
        self.sync_fold();
        self.view.laid.clear();
        if tr.scroll_into_view() {
            let main = self.state.selection().main();
            let assoc = main.assoc().unwrap_or(Assoc::After);
            let strategy = self.caret_scroll(tr.user_event());
            self.view.autoscroll = strategy.map(|strategy| AutoscrollRequest { pos: main.head(), assoc, strategy });
        }
        let selected = !old.selection().eq_with(self.state.selection(), true);
        self.modes_after(tr.user_event(), tr.origin().remote, tr.doc_changed() || selected, cx);
        if tr.doc_changed() {
            self.find_after(Some(&changes), cx);
        } else if !Arc::ptr_eq(old.syntax(), self.state.syntax()) || old.fold() != self.state.fold() {
            self.find_after(None, cx);
        }
        if tr.doc_changed() {
            cx.emit(EditorEvent::Changed { changes: tr.changes().clone(), origin: tr.origin(), version: self.state.version() });
            self.parse_in_background(cx);
        }
        // A fault is reported when it appears, not again for every edit while the window that has it still fails.
        if let Some(fault) = self.state.syntax().fault()
            && !Arc::ptr_eq(old.syntax(), self.state.syntax())
            && old.syntax().fault().is_none()
        {
            cx.emit(EditorEvent::ParserFault(fault.clone()));
        }
        if selected {
            cx.emit(EditorEvent::SelectionChanged);
        }
        self.restart_blink(cx);
        cx.notify();
    }

    /// Above the synchronous parse limit the state shows plain paragraphs until a full parse arrives (D7): run it
    /// on the background executor and adopt it with [`Effect::SyntaxParsed`], which drops it if the text moved on.
    fn parse_in_background(&mut self, cx: &mut Context<Self>) {
        if !self.state.syntax().is_stale() {
            self.parse_task = None;
            return;
        }
        let doc = self.state.doc().clone();
        // The same reading the state shows (I4′): the line being typed read as typed text.
        let provisional = self.state.provisional().map(|p| p.line);
        let background = cx.background_executor().clone();
        self.parse_task = Some(cx.spawn(async move |this, cx| {
            let parsed_doc = doc.clone();
            let syntax = background.spawn(async move { Syntax::parse_provisional(&parsed_doc, provisional) }).await;
            this.update(cx, |ed, cx| {
                let spec = TransactionSpec::effects([Effect::SyntaxParsed { doc, syntax: Arc::new(syntax) }]).with_history(HistoryPolicy::Skip);
                ed.parse_task = None;
                ed.dispatch(Some(spec), cx);
            })
            .ok();
        }));
    }

    // --- Caret blink (`e3/interaction.md` §2.2). ---

    /// Shows the caret and restarts the blink cycle; a steady caret never schedules anything.
    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_task = None;
        let Some(blink) = self.style.caret.blink else { return };
        self.blink_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(blink.on).await;
                if this.update(cx, |ed, cx| {
                    ed.caret_visible = false;
                    cx.notify();
                })
                .is_err()
                {
                    return;
                }
                cx.background_executor().timer(blink.off).await;
                if this.update(cx, |ed, cx| {
                    ed.caret_visible = true;
                    cx.notify();
                })
                .is_err()
                {
                    return;
                }
            }
        }));
    }

    pub fn is_blinking(&self) -> bool {
        self.blink_task.is_some()
    }

    // --- Layout. ---

    /// Lays out what `need` asks for of block `index` now, unless it's already laid out for the current state, and
    /// records the block's height. `None` before the first frame (no column width yet).
    pub(crate) fn ensure(&mut self, index: usize, need: Need, window: &Window) -> Option<Rc<BlockLayout>> {
        if let Some(layout) = self.view.laid.get(&index)
            && layout.satisfies(&need)
        {
            return Some(layout.clone());
        }
        let width = self.view.placement?.column_width;
        let syntax = self.state.syntax();
        let (start, block) = syntax.block(index)?;
        let doc_end = index + 1 == syntax.len_blocks();
        let code = self.highlights.spans_for(self.state.doc(), start, block);
        let m = Measure {
            style: &self.style,
            text_system: window.text_system(),
            width,
            epoch: self.epoch | (self.display_epoch << 32),
            oracle: &self.view.oracle,
            display: self.display.as_ref(),
            host_text: &self.host_text,
            preview: self.column_drag.as_ref().and_then(|d| d.preview.as_ref()),
            code,
            // Under the caret's line, images take no rows (`figure.rs`).
            images: (self.view_config.images == crate::figure::ImagePlacement::InPage).then_some(&self.images),
            math: Some(&self.formulas),
            scale: window.scale_factor(),
            line_numbers: self.view_config.line_numbers,
        };
        let mut layout = self.view.cache.layout(self.state.doc(), start, block, doc_end, &self.reveal, &m, need);
        // The view's horizontal scroll of each table (the cached layouts hold none); a table that no longer overflows
        // loses its entry.
        for g in 0..layout.grids.len() {
            let grid = &layout.grids[g];
            let key = (block.id(), grid.line);
            let Some(&want) = self.view.table_scroll.get(&key) else { continue };
            let scroll = want.clamp(0.0, grid.max_scroll());
            if grid.max_scroll() <= 0.0 {
                self.view.table_scroll.remove(&key);
            }
            if (scroll - grid.scroll).abs() > f32::EPSILON {
                layout = Rc::new(layout.scrolled(g, scroll));
            }
        }
        let heights = &mut self.view.heights;
        if !heights.is_measured(index) || (heights.height(index) - layout.height).abs() > 0.01 {
            heights.set_measured(index, layout.height);
        }
        self.view.laid.insert(index, layout.clone());
        Some(layout)
    }

    /// Scrolls grid `g` of block `index` sideways to `scroll` (clamped to its overflow); whether it moved.
    pub(crate) fn scroll_table(&mut self, index: usize, g: usize, scroll: f32) -> bool {
        let Some(layout) = self.view.laid.get(&index) else { return false };
        let grid = &layout.grids[g];
        let scroll = scroll.clamp(0.0, grid.max_scroll());
        if (scroll - grid.scroll).abs() < 0.01 {
            return false;
        }
        self.view.table_scroll.insert((layout.id(), grid.line), scroll);
        let next = Rc::new(layout.scrolled(g, scroll));
        self.view.laid.insert(index, next);
        true
    }

    /// Lays out the unit holding document position `pos`.
    pub(crate) fn ensure_pos(&mut self, pos: usize, window: &Window) -> Option<Rc<BlockLayout>> {
        let (i, start, _) = self.state.syntax().block_at(pos)?;
        self.ensure(i, Need::Pos(pos - start), window)
    }

    /// Lays out every unit overlapping document y `y0..y1` (before a layout command reads them, D11).
    pub(crate) fn ensure_span(&mut self, y0: f32, y1: f32, window: &Window) {
        let (mut i, _) = self.view.heights.block_at_y(y0.max(0.0));
        while i < self.view.heights.len() && self.view.heights.top_of(i) <= y1 {
            let top = self.view.heights.top_of(i);
            if self.ensure(i, Need::Rows(y0 - top..y1 - top), window).is_none() {
                return;
            }
            i += 1;
        }
    }

    /// The furthest the view scrolls: the document between its rooms above and below ([`Self::rooms`]).
    fn max_scroll(&self, view_height: f32) -> f32 {
        let (pad, bottom) = self.rooms(view_height);
        (pad + self.view.heights.total() + bottom - view_height).max(0.0)
    }

    /// The scroll top the scroll position gives now, clamped to `0..=max`. An anchor inside a laid-out block is
    /// refined to its unit, so measuring the units above it doesn't move the view.
    fn resolve_scroll(&self, max: f32) -> f32 {
        let (anchor, unit) = match self.view.scroll {
            ScrollState::Bottom => return max,
            ScrollState::Anchored { anchor, unit } => (anchor, unit),
        };
        let syntax = self.state.syntax();
        if let Some(u) = unit
            && let Some((i, start, block)) = syntax.block_at(anchor.block_start)
            && block.id() == anchor.block
            && start == anchor.block_start
            && let Some(layout) = self.view.laid.get(&i)
            && u.pos >= start
        {
            let k = layout.plan.unit_at(u.pos - start);
            if layout.plan.units[k].src.start == u.pos - start {
                return (self.view.heights.top_of(i) + layout.slots[k].top + u.offset).clamp(0.0, max);
            }
        }
        anchor.resolve(syntax, &self.view.heights).min(max)
    }

    /// The scroll position for scroll top `scroll_top`: the block (and unit) just under it, or the bottom when
    /// `bottom` allows it and the view is there.
    fn anchor_at(&self, scroll_top: f32, max: f32, bottom: bool) -> ScrollState {
        if bottom && max > 0.0 && scroll_top >= max - 0.5 {
            return ScrollState::Bottom;
        }
        let syntax = self.state.syntax();
        let anchor = ScrollAnchor::from_scroll_top(syntax, &self.view.heights, scroll_top);
        let unit = syntax.block_at(anchor.block_start).and_then(|(i, start, _)| {
            let layout = self.view.laid.get(&i)?;
            let top = self.view.heights.top_of(i);
            let k = layout.units_in(scroll_top + ANCHOR_PROBE - top, scroll_top + ANCHOR_PROBE - top + 0.5).start.min(layout.slots.len() - 1);
            Some(UnitAnchor { pos: start + layout.plan.units[k].src.start, offset: scroll_top - (top + layout.slots[k].top) })
        });
        ScrollState::Anchored { anchor, unit }
    }

    /// Re-measures the oracle when the style, the line-break mode, source mode or the width changed enough to
    /// matter (`e3/layout.md` §3.4).
    fn refresh_oracle(&mut self, window: &Window, width: f32) {
        let (epoch, old_width) = self.view.oracle_for;
        let config = self.state.config().clone();
        let modes = (config.line_breaks, config.shows_source());
        let same_modes = (self.view.oracle.line_breaks, self.view.oracle.source) == modes;
        if epoch == self.epoch && (old_width - width).abs() <= self.view.oracle.body.char_width && same_modes {
            return;
        }
        if !same_modes {
            self.view.laid.clear();
        }
        let (fold, images) = (self.view.oracle.fold, self.view.oracle.images);
        self.view.oracle = HeightOracle { fold, images, ..oracle_for(&self.style, window, width, &config) };
        self.view.oracle_for = (self.epoch, width);
        self.view.heights.reestimate(self.state.syntax(), self.state.doc(), &self.view.oracle);
    }

    /// Prepaint's work: place the column, resolve the scroll position and any autoscroll, choose the viewport and
    /// lay out its units, until heights stop moving (the bounded loop, `e3/layout.md` §4.4). Returns the placement
    /// and the laid-out blocks to paint, in order.
    pub(crate) fn prepare_frame(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) -> (Placement, Vec<usize>) {
        self.images.get_mut().begin_frame();
        self.formulas.get_mut().begin_frame();
        let style = &self.style;
        let width = f32::from(bounds.size.width);
        let side = f32::from(style.padding);
        let column_width = style.max_width.map_or(width - 2.0 * side, |m| f32::from(m).min(width - 2.0 * side)).max(f32::from(style.body_size));
        let column_left = f32::from(bounds.origin.x) + (width - column_width) / 2.0;
        let view_height = f32::from(bounds.size.height);
        let (pad, _) = self.rooms(view_height);
        // The room above changing (typewriter mode turned on or off, the view resized in it) would move the page by
        // the change: a caret the mode centred is centred again, else the top row stays where it was (row 138).
        if let Some(prev) = self.view.placement
            && self.view.autoscroll.is_none()
            && self.view.scroll != ScrollState::Bottom
        {
            if self.view_config.typewriter && self.modes.centred && prev.bounds.size != bounds.size {
                self.centre_caret();
            } else if (prev.pad - pad).abs() > 0.01
                && let Some((pos, dy)) = self.top_row()
            {
                self.view.autoscroll = Some(AutoscrollRequest { pos, assoc: Assoc::After, strategy: Autoscroll::Keep { dy } });
            }
        }
        let resized = self.view.placement.is_none_or(|p| p.column_width != column_width);
        if resized {
            self.view.laid.clear();
        }
        self.refresh_oracle(window, column_width);
        let mut placement = Placement { bounds, column_left, column_width, pad, scroll_top: 0.0 };
        self.view.placement = Some(placement);
        let mut scrolled = false;
        let mut laid_out = Vec::new();
        for pass in 0..MAX_PASSES {
            let max = self.max_scroll(view_height);
            let mut scroll_top = self.resolve_scroll(max);
            if let Some(req) = self.view.autoscroll
                && let Some((i, start, _)) = self.state.syntax().block_at(req.pos)
                && let Some(layout) = self.ensure(i, Need::Pos(req.pos - start), window)
                && let Some(rect) = layout.row_box(req.pos - start, req.assoc)
            {
                // A caret in a table that scrolls sideways comes into its viewport, 2 em from its edges (row 71,
                // `e6/tables.md` §4.6), with the geometry just laid out.
                if let Some((g, x)) = layout.grid_caret(req.pos - start, req.assoc) {
                    let grid = &layout.grids[g];
                    let m = (2.0 * f32::from(self.style.body_size)).min(grid.geometry.view / 4.0);
                    let target = if x < grid.scroll + m {
                        x - m
                    } else if x > grid.scroll + grid.geometry.view - m {
                        x - grid.geometry.view + m
                    } else {
                        grid.scroll
                    };
                    self.scroll_table(i, g, target);
                }
                let rect = rect.offset(0.0, self.view.heights.top_of(i) + pad);
                let margin = f32::from(self.view_config.scroll_margin);
                // Typewriter mode's centring leaves a view within a couple of pixels of it alone, and holds off a
                // wheel stream already running once it moved the view (`modes.rs`).
                let centring = self.view_config.typewriter && req.strategy == Autoscroll::Center;
                let to = resolve_autoscroll(req.strategy, rect.top, rect.bottom, scroll_top, view_height, margin)
                    .map(|t| t.min(self.max_scroll(view_height)))
                    .filter(|t| !centring || (t - scroll_top).abs() > crate::modes::CENTRE_SLACK);
                if let Some(new_top) = to {
                    scroll_top = new_top;
                    self.view.scroll = self.anchor_at(scroll_top, max, false);
                    scrolled = true;
                    if centring {
                        self.lock_wheel();
                    }
                }
                if centring {
                    self.modes.centred = true;
                } else if to.is_some() {
                    self.modes.centred = false;
                }
            }
            placement.scroll_top = scroll_top;
            self.view.placement = Some(placement);
            let bias = scroll_top - self.view.prev_scroll_top;
            let visible = placement.visible();
            let main = self.state.selection().main();
            let syntax = self.state.syntax().clone();
            let ends: Vec<usize> = [main.anchor(), main.head()].iter().filter_map(|&p| syntax.block_at(p).map(|(i, _, _)| i)).collect();
            let (vp, extra) = viewport(&self.view.heights, visible.start, view_height, self.view.viewport.as_ref(), bias, &ends);
            let mut moved = false;
            laid_out.clear();
            for i in vp.blocks.clone() {
                let before = self.view.heights.height(i);
                let top = self.view.heights.top_of(i);
                // The units within the over-render margin of the screen: a block can be far taller than the
                // viewport (a long list is one block), and only these are shaped and painted. Table rows a change of
                // column widths left stale re-lay only once on screen (`e6/tables.md` §4.3).
                let rows = visible.start - crate::viewport::MARGIN - top..visible.end + crate::viewport::MARGIN - top;
                let screen = visible.start - top..visible.end - top;
                if self.ensure(i, Need::Screen { rows, screen }, window).is_some() {
                    laid_out.push(i);
                }
                moved |= (self.view.heights.height(i) - before).abs() > 0.5;
            }
            // The selection's ends are laid out wherever they are, so the caret and input methods have geometry.
            for pos in [main.anchor(), main.head()] {
                if let Some((i, _, _)) = syntax.block_at(pos) {
                    let before = self.view.heights.height(i);
                    if self.ensure_pos(pos, window).is_some() && extra.contains(&i) {
                        laid_out.push(i);
                    }
                    moved |= (self.view.heights.height(i) - before).abs() > 0.5;
                }
            }
            self.view.viewport = Some(vp);
            let resolved = self.resolve_scroll(self.max_scroll(view_height));
            let converged = !moved && (resolved - scroll_top).abs() < 0.5;
            if converged {
                self.view.autoscroll = None;
                break;
            }
            if pass + 1 == MAX_PASSES {
                debug_assert!(false, "viewport failed to stabilize");
                self.view.autoscroll = None;
            }
        }
        // Re-anchor where the view is: to the unit under it now that its block is laid out, and where the document
        // shrank under the scroll. The bottom stays the bottom.
        if self.view.scroll != ScrollState::Bottom {
            let max = self.max_scroll(view_height);
            self.view.scroll = self.anchor_at(placement.scroll_top.min(max), max, false);
        }
        self.view.prev_scroll_top = placement.scroll_top;
        self.view.cache.finish_frame();
        if scrolled {
            cx.emit(EditorEvent::Scrolled);
        }
        laid_out.sort_unstable();
        laid_out.dedup();
        self.request_highlights(cx);
        // A formula's last good render goes with its block's layout (a block gone, or long scrolled away).
        let cache = &self.view.cache;
        self.formulas.get_mut().retain_blocks(|block| cache.has_block(block));
        self.request_images(cx);
        self.request_math(cx);
        self.refresh_focus();
        // Opening the frontmatter kept the page in this frame (D26); typewriter mode centres the caret in the next.
        if std::mem::take(&mut self.modes.deferred) {
            self.centre_caret();
            cx.notify();
        }
        (placement, laid_out)
    }

    /// A read-only view of the laid-out document for layout commands.
    pub(crate) fn doc_layout(&self) -> DocLayout<'_> {
        DocLayout { editor: self }
    }

    // --- Scrolling. ---

    /// Scrolls by `dy` pixels; returns whether the offset changed. Any user scroll re-anchors where it lands (CM6
    /// `editorview.ts:428`); reaching the end pins the view to the bottom.
    pub(crate) fn scroll_by(&mut self, dy: f32, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.view.placement else { return false };
        let max = self.max_scroll(f32::from(p.bounds.size.height));
        let current = self.resolve_scroll(max);
        let target = (current + dy).clamp(0.0, max);
        if (target - current).abs() < 0.01 {
            // A scroll toward the end at the end still pins the view to the bottom.
            if dy > 0.0 && max > 0.0 && target >= max - 0.5 && self.view.scroll != ScrollState::Bottom {
                self.view.scroll = ScrollState::Bottom;
            }
            return false;
        }
        self.view.scroll = self.anchor_at(target, max, true);
        self.view.autoscroll = None;
        if let Some(p) = self.view.placement.as_mut() {
            p.scroll_top = target;
        }
        cx.emit(EditorEvent::Scrolled);
        cx.notify();
        true
    }

    /// A wheel or trackpad scroll at window point `p`: its x delta scrolls the table under the pointer sideways when
    /// that table overflows (row 71, `e6/tables.md` §4.6), its y delta the page. A page scroll lifts focus mode's
    /// veil; right after typewriter mode scrolled, a stream of wheel events already running is swallowed
    /// (`modes.rs`). Returns whether anything moved or was swallowed.
    pub(crate) fn scroll_wheel(&mut self, delta: ScrollDelta, phase: TouchPhase, p: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let line = self.style.line_height(LineKind::Paragraph);
        // Positive deltas move the content down or right, i.e. scroll up or left (Zed `mouse.rs:553-557`).
        let d = delta.pixel_delta(line);
        let (dx, dy) = (-f32::from(d.x), -f32::from(d.y));
        let passes = self.wheel_passes(phase, cx.background_executor().now());
        let mut moved = false;
        if dx != 0.0
            && let Some((i, g)) = self.grid_under(p)
        {
            let scroll = self.view.laid[&i].grids[g].scroll;
            if self.scroll_table(i, g, scroll + dx) {
                moved = true;
                cx.notify();
            }
        }
        if dy != 0.0 && !passes {
            return true;
        }
        if dy != 0.0 || dx == 0.0 {
            moved |= self.user_scroll(dy, cx);
        }
        moved
    }

    /// A scroll by the user that moves the page and not the caret (the wheel, a page key): reading around, so it
    /// lifts focus mode's veil and typewriter mode forgets its centring (`modes.rs`). Whether the page moved.
    fn user_scroll(&mut self, dy: f32, cx: &mut Context<Self>) -> bool {
        let moved = self.scroll_by(dy, cx);
        if moved {
            self.user_scrolled();
        }
        moved
    }

    /// The table under window point `p` that scrolls sideways: its block's index and its grid's.
    fn grid_under(&self, p: Point<Pixels>) -> Option<(usize, usize)> {
        let placement = self.view.placement?;
        let (x, y) = placement.to_doc(p);
        if y < 0.0 || y >= self.view.heights.total() {
            return None;
        }
        let (i, top) = self.view.heights.block_at_y(y);
        let layout = self.view.laid.get(&i)?;
        let g = layout.grid_at(x, y - top)?;
        (layout.grids[g].max_scroll() > 0.0).then_some((i, g))
    }

    /// Whether a wheel or trackpad scroll at window point `p` with x delta `delta_x` (positive moves the content
    /// right) would scroll a table under it sideways: one that overflows and isn't at that edge already. A host
    /// asks at a horizontal gesture's start, to tell a scroll from a swipe between pages.
    pub fn scrolls_sideways(&self, p: Point<Pixels>, delta_x: Pixels) -> bool {
        if delta_x == Pixels::ZERO || !self.view.placement.is_some_and(|placement| placement.bounds.contains(&p)) {
            return false;
        }
        let Some((i, g)) = self.grid_under(p) else { return false };
        let grid = &self.view.laid[&i].grids[g];
        if delta_x > Pixels::ZERO { grid.scroll >= 0.01 } else { grid.scroll <= grid.max_scroll() - 0.01 }
    }

    // --- Table columns (`e6/tables.md` §4.7). ---

    /// A left press on a table's column border: one click starts dragging it, a double click fits the column left of
    /// it to its content (D17), the other columns sharing what's left in proportion. The reveal freezes while the
    /// pointer is down (I5).
    pub(crate) fn column_press(&mut self, at: crate::element::Border, p: Point<Pixels>, click_count: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(End::Commit, cx);
        window.focus(&self.focus, cx);
        let Some(layout) = self.view.laid.get(&at.block).cloned() else { return };
        let (Some(grid), Some((start, _))) = (layout.grids.get(at.grid), self.state.syntax().block(at.block)) else { return };
        let pos = start + grid.line;
        let geometry = &grid.geometry;
        let widths = geometry.widths();
        if click_count >= 2 {
            self.column_drag = None;
            let c = at.border - 1;
            let fit = geometry.max[c];
            let rest: f32 = widths.iter().enumerate().filter(|&(j, _)| j != c).map(|(_, w)| w).sum();
            let room = (geometry.view - 1.0 - fit).max(0.0);
            let fractions = fractions(widths.iter().enumerate().map(|(j, &w)| if j == c { fit } else { w * room / rest.max(1.0) }));
            let spec = commands::table::set_widths_at(&self.state, pos, &fractions);
            self.dispatch(spec, cx);
            return;
        }
        let pad_x = f32::from(self.style.table_cell_padding.0);
        let floor = 3.0 * f32::from(self.style.body_size) + 2.0 * pad_x + 1.0;
        let runs0 = layout.plan.tables[grid.table].runs.clone();
        self.unfreeze = None;
        self.pointer_frozen = true;
        self.column_drag =
            Some(ColumnDrag { block: at.block, table: at.grid, pos, border: at.border, x0: f32::from(p.x), widths0: widths, runs0, floor, fractions: None, preview: None });
    }

    /// The border being dragged moved to `p`: width moves between the two columns beside it, each kept at least
    /// `floor`, and the table previews the runs that width gives once written (`runs_for`), so letting go changes
    /// nothing on screen (`e6/tables.md` §0.5).
    pub(crate) fn column_drag_to(&mut self, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.column_drag.as_mut() else { return };
        let Some(layout) = self.view.laid.get(&drag.block) else { return };
        let Some(grid) = layout.grids.get(drag.table) else { return };
        let (l, r) = (drag.border - 1, drag.border);
        let pair = drag.widths0[l] + drag.widths0[r];
        let left = (drag.widths0[l] + f32::from(p.x) - drag.x0).clamp(drag.floor, (pair - drag.floor).max(drag.floor));
        let mut widths = drag.widths0.clone();
        widths[l] = left;
        widths[r] = pair - left;
        let fractions = fractions(widths.into_iter());
        let runs = commands::table::runs_for(&drag.runs0, &fractions);
        let preview = ColumnPreview { block: layout.id(), line: grid.line, runs };
        drag.fractions = Some(fractions);
        if drag.preview.as_ref() != Some(&preview) {
            drag.preview = Some(preview);
            self.view.laid.remove(&drag.block);
            cx.notify();
        }
    }

    /// The drag ended: the widths it previews are written to the delimiter row, one edit that ⌘Z takes back
    /// (`table::set_widths_at`, nothing when the runs didn't change); the reveal unfreezes after the tail.
    pub(crate) fn column_release(&mut self, cx: &mut Context<Self>) {
        let Some(drag) = self.column_drag.take() else { return };
        self.view.laid.remove(&drag.block);
        if let Some(fractions) = &drag.fractions {
            let spec = commands::table::set_widths_at(&self.state, drag.pos, fractions);
            self.dispatch(spec, cx);
        }
        self.mouse_up(cx);
        cx.notify();
    }

    /// Reset Column Widths (D17, the right-click menu): the table at `pos` back to equal runs, sized by its content.
    /// `false` when `pos` isn't in a table or the runs are equal already.
    pub fn reset_table_widths(&mut self, pos: usize, cx: &mut Context<Self>) -> bool {
        let spec = commands::table::reset_widths_at(&self.state, pos);
        self.dispatch(spec, cx)
    }

    // --- Mouse (`e3/interaction.md` §4). ---

    /// The caret stop under window point `p`, laying out the unit there if needed.
    pub(crate) fn hit(&mut self, p: Point<Pixels>, window: &Window) -> Option<(usize, Assoc)> {
        let placement = self.view.placement?;
        let (x, y) = placement.to_doc(p);
        let total = self.view.heights.total();
        if y >= 0.0 && y < total {
            self.ensure_span(y - 1.0, y + 1.0, window);
        }
        Some(self.doc_layout().pos_at(DocPoint { x, y }, None))
    }

    pub(crate) fn range_for(&self, (pos, assoc): (usize, Assoc), granularity: Granularity) -> SelRange {
        match granularity {
            Granularity::Char => SelRange::cursor(pos).with_assoc(Some(assoc)),
            Granularity::Word => commands::word_at(&self.state, pos, assoc),
            Granularity::Line => commands::line_at(&self.state, pos),
        }
    }

    pub(crate) fn select_pointer(&mut self, range: SelRange, cx: &mut Context<Self>) {
        let old = self.state.selection().main();
        if self.state.selection().ranges().len() == 1 && old.eq_with(&range, true) {
            return;
        }
        // Mouse selections never scroll the caret into view (CM6 and Zed, `e3/interaction.md` §4.1).
        let spec = TransactionSpec::select(Selection::single(range)).with_user_event(UserEvent::Select(pile_markdown::Select::Pointer));
        self.dispatch(Some(spec), cx);
    }

    /// A left press at `p` with `click_count`. Returns whether it started a drag. A composition ends first, its text
    /// as it stands (`e4/ime.md` G6): AppKit has seen the click already (`gpui-pre-macos` `window.rs:2882-2890`) and
    /// is told to drop its marked text on the next frame, so a pending dead key can't land at the old place (zed
    /// #62058).
    pub(crate) fn mouse_down(&mut self, p: Point<Pixels>, modifiers: Modifiers, click_count: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.end_composition(End::Commit, cx);
        window.focus(&self.focus, cx);
        let Some(hit) = self.hit(p, window) else { return false };
        if modifiers.platform
            && let Some(url) = link_at(&self.state, hit.0)
        {
            cx.emit(EditorEvent::LinkClicked { url, pos: hit.0, new_window: modifiers.shift });
            return false;
        }
        // Freeze before selecting, so the reveal maps the old one instead of following the caret (D10).
        self.unfreeze = None;
        self.pointer_frozen = true;
        let granularity = match click_count {
            0 | 1 => Granularity::Char,
            2 => Granularity::Word,
            _ => Granularity::Line,
        };
        let extend = modifiers.shift.then(|| self.state.selection().clone());
        let range = self.range_for(hit, granularity);
        let range = match &extend {
            Some(sel) => sel.main().extend(range.from(), range.to()),
            None => range,
        };
        self.mouse = Some(MouseSelection { start: hit, granularity, extend });
        self.select_pointer(range, cx);
        true
    }

    /// The pointer moved to `p` during a drag: autoscroll by CM6's curve when past the zone at the view's edges,
    /// then extend by the press's granularity.
    ///
    /// Deviation from `e3/interaction.md` §4.2 (a 16 ms timer): the scroll is applied per move event, as Zed does,
    /// because on macOS GPUI already replays the last drag event every 16 ms while the button is held
    /// (`e3/gpui.md` §5); a timer on top would double the speed. The step is CM6's `(8 + 0.7·d)` px per 50 ms
    /// scaled to a 16 ms tick.
    pub(crate) fn mouse_drag(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.mouse.clone() else { return };
        if let Some(placement) = self.view.placement {
            let top = f32::from(placement.bounds.origin.y);
            let bottom = top + f32::from(placement.bounds.size.height);
            let y = f32::from(p.y);
            let d_up = top + DRAG_ZONE - y;
            let d_down = y - (bottom - DRAG_ZONE);
            let step = |d: f32| (8.0 + 0.7 * d) * 0.32;
            if d_down > 0.0 {
                self.scroll_by(step(d_down), cx);
            } else if d_up > 0.0 {
                self.scroll_by(-step(d_up), cx);
            }
        }
        let Some(cur) = self.hit(p, window) else { return };
        let range = self.range_for(cur, drag.granularity);
        let range = match &drag.extend {
            Some(sel) => sel.main().extend(range.from(), range.to()),
            None if cur.0 != drag.start.0 => {
                let start = self.range_for(drag.start, drag.granularity);
                let (from, to) = (start.from().min(range.from()), start.to().max(range.to()));
                if from < range.from() { SelRange::range(from, to) } else { SelRange::range(to, from) }
            }
            None => range,
        };
        self.select_pointer(range, cx);
    }

    /// The press ended: the drag stops, and the reveal unfreezes [`FREEZE_TAIL`] later.
    pub(crate) fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.mouse = None;
        if !self.pointer_frozen {
            return;
        }
        self.unfreeze = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FREEZE_TAIL).await;
            this.update(cx, |ed, cx| {
                ed.pointer_frozen = false;
                ed.unfreeze = None;
                ed.reveal = ed.compute_reveal(&ed.reveal, ChangeSet::empty(ed.state.doc().len()).desc());
                ed.sync_fold();
                ed.view.laid.clear();
                cx.notify();
            })
            .ok();
        }));
    }

    /// A press on an image: on a row's, the caret goes to the end of its reference as a click there puts it, with
    /// no drag after; on the preview card, which lies over other text, the caret stays. Either way the host is asked
    /// to open it.
    pub(crate) fn image_press(&mut self, p: Point<Pixels>, at: Range<usize>, reference: SharedString, caret: bool, window: &mut Window, cx: &mut Context<Self>) {
        if caret {
            self.mouse_down(p, Modifiers::default(), 1, window, cx);
            self.mouse_up(cx);
        } else {
            self.end_composition(End::Commit, cx);
            window.focus(&self.focus, cx);
        }
        cx.emit(EditorEvent::OpenImage { at, reference });
    }

    /// A click on a task's checkbox: flips it, leaving the caret where it is (`e3/interaction.md` §3.3).
    pub(crate) fn toggle_checkbox(&mut self, pos: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(End::Commit, cx);
        window.focus(&self.focus, cx);
        let spec = structure::toggle_task_at(&self.state, pos);
        self.dispatch(spec, cx);
    }

    /// A right press: the caret moves there unless it's inside the selection, and the host shows its menu.
    pub(crate) fn secondary_click(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(End::Commit, cx);
        window.focus(&self.focus, cx);
        let Some((pos, assoc)) = self.hit(p, window) else { return };
        let inside = self.state.selection().ranges().iter().any(|r| !r.is_empty() && r.from() <= pos && pos <= r.to());
        if !inside {
            self.select_pointer(SelRange::cursor(pos).with_assoc(Some(assoc)), cx);
        }
        cx.emit(EditorEvent::SecondaryClick { position: p, pos });
    }

    // --- Bound actions. ---

    /// Runs a bound action; `false` lets the keystroke fall through to the host. With text marked, ⌘Z takes back
    /// the composition only (cancel: the text it replaced comes back and the steps before it stay); any other
    /// command commits the marked text first and then runs, so Enter commits before it continues a list (D13,
    /// `e4/ime.md` G3, G8). On a Mac these keys reach the input method first and get here only if it passes them
    /// on (`doCommandBySelector:`, `gpui-pre-macos` `window.rs:3512-3531`).
    pub(crate) fn run_bound(&mut self, bound: &Bound, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.composition.is_some() {
            if matches!(bound, Bound::Edit(EditCommand::Undo)) {
                self.end_composition(End::Cancel, cx);
                return true;
            }
            self.end_composition(End::Commit, cx);
        }
        match bound {
            Bound::Pure(command) => self.run(*command, cx),
            Bound::Layout(command) => self.run_layout(*command, window, cx),
            Bound::Edit(command) => self.run_edit(*command, cx),
        }
    }

    fn view_height(&self) -> f32 {
        self.view.placement.map_or(0.0, |p| f32::from(p.bounds.size.height))
    }

    /// How far either side of a caret's row a layout command reads: two heading lines.
    fn row_reach(&self) -> f32 {
        2.0 * f32::from(self.style.line_height(LineKind::Heading(1)))
    }

    /// Lays out the rows within `reach` either side of the row holding `pos`, what a layout command reads (D11).
    fn lay_out_around(&mut self, pos: usize, reach: f32, window: &Window) {
        if let Some(layout) = self.ensure_pos(pos, window)
            && let Some((i, start, _)) = self.state.syntax().block_at(pos)
            && let Some(r) = layout.row_box(pos - start, Assoc::After)
        {
            let top = self.view.heights.top_of(i);
            self.ensure_span(top + r.top - reach, top + r.bottom + reach, window);
        }
    }

    fn run_layout(&mut self, command: LayoutCommand, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let page = (self.view_height() - f32::from(self.style.line_height(LineKind::Paragraph))).max(0.0);
        // Lay out what the command reads first (D11): the rows around each end, a page further for page motion.
        let reach = match command {
            LayoutCommand::MovePage { .. } => page,
            _ => 0.0,
        } + self.row_reach();
        let ends: Vec<usize> = self.state.selection().ranges().iter().flat_map(|r| [r.head(), r.anchor()]).collect();
        for pos in ends {
            self.lay_out_around(pos, reach, window);
        }
        let spec = {
            let layout = self.doc_layout();
            let state = &self.state;
            match command {
                LayoutCommand::MoveVertically { up, select: false } => motion::move_vertically(state, &layout, !up, None),
                LayoutCommand::MoveVertically { up, select: true } => motion::select_vertically(state, &layout, !up, None),
                LayoutCommand::MoveToLineEnd { left, select: false } => motion::move_to_line_boundary(state, &layout, !left),
                LayoutCommand::MoveToLineEnd { left, select: true } => motion::select_to_line_boundary(state, &layout, !left),
                LayoutCommand::DeleteToBeginningOfLine => motion::delete_to_line_boundary(state, &layout, false),
                LayoutCommand::MovePage { up, select: false } => motion::move_vertically(state, &layout, !up, Some(page)),
                LayoutCommand::MovePage { up, select: true } => motion::select_vertically(state, &layout, !up, Some(page)),
                LayoutCommand::ScrollPage { up } => return self.user_scroll(if up { -page } else { page }, cx),
                LayoutCommand::ScrollToDocumentEdge { start } => return self.user_scroll(if start { f32::MIN } else { f32::MAX / 4.0 }, cx),
                LayoutCommand::CenterSelection => {
                    let main = self.state.selection().main();
                    self.view.autoscroll =
                        Some(AutoscrollRequest { pos: main.head(), assoc: main.assoc().unwrap_or(Assoc::After), strategy: Autoscroll::Center });
                    cx.notify();
                    return true;
                }
            }
        };
        self.dispatch(spec, cx)
    }

    fn run_edit(&mut self, command: EditCommand, cx: &mut Context<Self>) -> bool {
        let state = &self.state;
        match command {
            EditCommand::DeleteBackward => {
                let spec = inline::backspace_pair(state, self.auto_pair).or_else(|| structure::backspace(state));
                self.dispatch(spec, cx)
            }
            EditCommand::Copy | EditCommand::Cut => {
                let text = self.selected_text();
                if text.is_empty() {
                    return false;
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                if command == EditCommand::Cut && !self.state.config().read_only {
                    // Inside a table, per cell: the cells' text goes, their pipes stay (`e6/tables.md` §0.3).
                    let spec = commands::table::clear_cells(&self.state).unwrap_or_else(|| {
                        self.state.replace_selection("").with_user_event(UserEvent::Delete(pile_markdown::Delete::Cut)).scrolled()
                    });
                    self.dispatch(Some(spec), cx);
                }
                true
            }
            EditCommand::Paste | EditCommand::PasteAsPlainText => {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return false };
                self.paste(&text, command == EditCommand::PasteAsPlainText, cx)
            }
            EditCommand::Undo => self.undo(cx),
            EditCommand::Redo => self.redo(cx),
            EditCommand::DeleteToEndOfParagraph => {
                let spec = self.kill_ring.kill(&self.state);
                self.dispatch(spec, cx)
            }
            EditCommand::Yank => {
                let spec = self.kill_ring.yank(&self.state);
                self.dispatch(spec, cx)
            }
            EditCommand::Hyperlink => {
                let clipboard = cx.read_from_clipboard().and_then(|item| item.text());
                let spec = inline::link(&self.state, clipboard.as_deref());
                self.dispatch(spec, cx)
            }
        }
    }

    /// Pastes `text` (D16, `inline::paste`): cleaned of control characters, into a table cell as the cell takes it,
    /// one URL over a selection as a link (unless `plain`), lines into a list item as siblings, else as text; one
    /// undo step of its own.
    pub fn paste(&mut self, text: &str, plain: bool, cx: &mut Context<Self>) -> bool {
        self.end_composition(End::Commit, cx);
        let spec = inline::paste(&self.state, text, plain);
        self.dispatch(spec, cx)
    }

    /// The selected text, ranges joined by line breaks.
    pub fn selected_text(&self) -> String {
        let ranges: Vec<String> =
            self.state.selection().ranges().iter().filter(|r| !r.is_empty()).map(|r| self.state.slice(r.from(), r.to())).collect();
        ranges.join("\n")
    }

    /// Types `text` at the selection: auto-pair first, then cell typing in tables, then a plain insertion (D16). In
    /// source a table row is text like any other: a typed `|` is a `|`, not an escaped one.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        if self.state.config().read_only {
            return false;
        }
        let source = self.state.config().shows_source();
        if let Some(spec) = self.trailing_insert(text) {
            return self.dispatch(Some(spec), cx);
        }
        let spec = inline::type_text(&self.state, text, self.auto_pair)
            .or_else(|| (!source).then(|| commands::table::type_in_cell(&self.state, text)).flatten())
            .unwrap_or_else(|| self.state.replace_selection(text).with_user_event(UserEvent::Input(Input::Type)).scrolled());
        self.dispatch(Some(spec), cx)
    }

    /// Typing on the line under a final code block or table (row 139, `e6/code-images.md` §1.5): the separator
    /// that makes it a paragraph of its own and the text, in one transaction. The line writes nothing until then;
    /// under a block with no final line break it's virtual, the caret at the document's end on its `After` side.
    fn trailing_insert(&self, text: &str) -> Option<TransactionSpec> {
        let state = &self.state;
        let main = state.selection().main();
        let doc = state.doc();
        if state.config().shows_source() || state.selection().ranges().len() != 1 || !main.is_empty() || main.head() != doc.len() {
            return None;
        }
        let syntax = state.syntax();
        let (start, block) = syntax.block(syntax.len_blocks().checked_sub(1)?)?;
        let bytes = doc.slice_to_string(start..doc.len());
        let separator = crate::layout::trailing_separator(block, &bytes)?;
        if !bytes.ends_with('\n') && main.assoc() != Some(Assoc::After) {
            return None;
        }
        let insert = format!("{separator}{text}");
        let end = doc.len() + insert.len();
        Some(
            TransactionSpec::edits([Edit::replace(doc.len()..doc.len(), insert.as_str())])
                .with_selection(Selection::cursor(end))
                .with_user_event(UserEvent::Input(Input::Type))
                .scrolled(),
        )
    }

    // --- Composition (D13). ---

    /// Ends a composition the input method didn't end itself: on a press, focus loss, a command, a selection set
    /// from elsewhere (commit), or ⌘Z (cancel). `e4/ime.md` §2.2's one entry point; a no-op without one.
    fn end_composition(&mut self, how: End, cx: &mut Context<Self>) {
        let Some(c) = &self.composition else { return };
        match how {
            End::Commit => {
                let text = self.state.slice(c.marked.start, c.marked.end);
                self.commit_composition(&text, None, cx);
            }
            End::Cancel => {
                self.revert_composition(cx);
            }
        }
    }

    /// A composition update over `range` (bytes; `None` is the marked text, or the selection when a composition
    /// starts), with the input method's selection inside `text` (`selected`, bytes of `text`).
    fn mark_text(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, cx: &mut Context<Self>) {
        // A composition never holds a line break (CM6 refuses multi-line compositions, `docview.ts:610-611`; D13):
        // text with one goes in as committed, as written, over the marked text or (none yet) the range or the
        // selection, never through typing's rules (a table cell would escape it).
        if text.contains(['\n', '\r']) {
            if self.composition.is_some() {
                self.commit_composition(text, range, cx);
                return;
            }
            let main = self.state.selection().main();
            let r = range.unwrap_or(main.from()..main.to());
            let spec = TransactionSpec::edits([Edit::replace(r.clone(), text)])
                .with_selection(Selection::cursor(r.start + text.len()))
                .with_user_event(UserEvent::Input(Input::Type))
                .scrolled();
            self.dispatch(Some(spec), cx);
            return;
        }
        // An update somewhere other than the marked text (an input method reconverting other text) ends this
        // composition and starts one there.
        if let (Some(c), Some(r)) = (&self.composition, &range)
            && (r.start < c.marked.start || r.end > c.marked.end)
        {
            self.end_composition(End::Commit, cx);
        }
        let main = self.state.selection().main();
        let marked = self.composition.as_ref().map(|c| c.marked.clone());
        let mut r = range.or(marked).unwrap_or(main.from()..main.to());
        // A folded frontmatter takes no text (D26): the platform's range is clamped to the page, as the fold's filter would.
        if let Some(fold) = self.state.fold() {
            r = r.start.max(fold.end)..r.end.max(fold.end);
        }
        // Nor does it span a block split: what a new one replaces across blocks is deleted first, as its own typing
        // step, and the composition starts at the caret (`e4/ime.md` G5).
        if self.composition.is_none() && self.crosses_blocks(&r) {
            let spec = TransactionSpec::edits([Edit::delete(r.clone())])
                .with_selection(Selection::cursor(r.start))
                .with_user_event(UserEvent::Input(Input::Type))
                .scrolled();
            self.dispatch(Some(spec), cx);
            r = r.start..r.start;
        }
        // Nor across a table's cells: the selection's cells are cleared first as typing in them clears them, pipes
        // kept, and the composition lives in the first cell (`e6/tables.md` §4.5).
        let main = self.state.selection().main();
        if self.composition.is_none()
            && r == (main.from()..main.to())
            && self.crosses_cells(&r)
            && let Some(spec) = commands::table::clear_cells(&self.state)
        {
            self.dispatch(Some(spec), cx);
            let caret = self.state.selection().main().head();
            r = caret..caret;
        }
        self.compose(r, text, selected, cx);
    }

    /// Whether `r` runs from one top-level block into another (an end at a block's end belongs to that block).
    fn crosses_blocks(&self, r: &Range<usize>) -> bool {
        let syntax = self.state.syntax();
        let block = |pos: usize| syntax.block_at(pos).map(|(i, _, _)| i);
        r.end > r.start && block(r.start) != block(r.end - 1)
    }

    /// Whether `r` runs from one table cell into another (page mode; source has no cells).
    fn crosses_cells(&self, r: &Range<usize>) -> bool {
        if r.is_empty() || self.state.config().shows_source() {
            return false;
        }
        let Some(table) = commands::table::Table::at(&self.state, r.start) else { return false };
        table.cell_at(r.start) != table.cell_at(r.end)
    }

    /// Shows `text` as the composition over `range`, with the input method's selection inside it (`selected`, bytes
    /// of `text`). Kept out of the undo history; reveal stays frozen (`Freeze::Composing`, I7).
    fn compose(&mut self, range: Range<usize>, text: &str, selected: Option<Range<usize>>, cx: &mut Context<Self>) {
        let composition = self.composition.take().unwrap_or_else(|| Composition {
            marked: range.clone(),
            original: self.state.slice(range.start, range.end),
            selection: self.state.selection().clone(),
        });
        // The input method's selection is relative to the new text, not to the replaced range's end (GPUI's
        // `examples/input.rs` gets this wrong, zed #64389).
        let selection = match selected {
            Some(s) => Selection::range(range.start + s.start.min(text.len()), range.start + s.end.min(text.len())),
            None => Selection::cursor(range.start + text.len()),
        };
        let spec = TransactionSpec::edits([Edit::replace(range.clone(), text)])
            .with_selection(selection)
            .with_user_event(UserEvent::Input(Input::Compose))
            .with_history(HistoryPolicy::Skip);
        self.composition = Some(composition);
        self.dispatch(Some(spec), cx);
        if let Some(c) = self.composition.as_mut() {
            // The marked text is what the input method has placed so far, around this update.
            c.marked = c.marked.start.min(range.start)..(c.marked.end.max(range.start + text.len()));
        }
        self.reveal = self.compute_reveal(&self.reveal, ChangeSet::empty(self.state.doc().len()).desc());
        self.sync_fold();
    }

    /// Puts back what the composition replaced, and the selection before it, without an undo step. Returns the
    /// composition that was ended and the change that undid it.
    fn revert_composition(&mut self, cx: &mut Context<Self>) -> Option<(Composition, ChangeSet)> {
        let c = self.composition.take()?;
        let changes = ChangeSet::of([Edit::replace(c.marked.clone(), c.original.as_str())], self.state.doc().len());
        let spec = TransactionSpec { changes: pile_markdown::Changes::Set(changes.clone()), ..TransactionSpec::default() }
            .with_selection(c.selection.clone())
            .with_user_event(UserEvent::Input(Input::Compose))
            .with_history(HistoryPolicy::Skip);
        self.dispatch(Some(spec), cx);
        Some((c, changes))
    }

    /// Commits `text` over the composition (or over `range`, in the document as it stands with the marked text):
    /// one typing step from the original text, which joins the typing around it under the history's grouping
    /// rule as any typing does (decided for E4, `e4/ime.md` G13). It goes in as written: no auto-pair, input rule
    /// or list continuation (D13, D16; dead keys and auto-pair, zed #13838, #52591).
    fn commit_composition(&mut self, text: &str, range: Option<Range<usize>>, cx: &mut Context<Self>) {
        let Some((c, reverted)) = self.revert_composition(cx) else { return };
        let target = match range {
            Some(r) => reverted.desc().map_pos(r.start, Assoc::Before)..reverted.desc().map_pos(r.end, Assoc::After),
            None => c.marked.start..c.marked.start + c.original.len(),
        };
        let spec = TransactionSpec::edits([Edit::replace(target.clone(), text)])
            .with_selection(Selection::cursor(target.start + text.len()))
            .with_user_event(UserEvent::Input(Input::Type))
            .scrolled();
        self.dispatch(Some(spec), cx);
    }

    /// Text from the input system (`insertText:replacementRange:`): a commit over a composition; over a range it
    /// names (autocorrect, dictation, the emoji picker over a selection, an accent from press-and-hold), a plain
    /// replacement; otherwise typing.
    ///
    /// A replacement maps the selection through the change instead of moving it (`e4/ime.md` G12): autocorrecting
    /// `teh` after `teh␣` keeps the caret after the space, and dictation fixing a word elsewhere leaves the caret
    /// where it was. Only a selection inside the replaced range ends after the new text. It is an undo step of its
    /// own, apart from the typing it corrects and the typing after it, so ⌘Z after an unwanted correction brings
    /// back what was typed and nothing more. No auto-pair or input rule applies to it.
    fn insert_text(&mut self, range: Option<Range<usize>>, text: &str, cx: &mut Context<Self>) {
        if self.composition.is_some() {
            self.commit_composition(text, range, cx);
            return;
        }
        let Some(r) = range else {
            self.type_text(text, cx);
            return;
        };
        let selection = self.state.selection();
        let within = selection.ranges().iter().all(|s| s.from() >= r.start && s.to() <= r.end);
        let selection = if within {
            Selection::cursor(r.start + text.len())
        } else {
            let changes = ChangeSet::of([Edit::replace(r.clone(), text)], self.state.doc().len());
            selection.map(changes.desc(), Assoc::After)
        };
        let spec = TransactionSpec::edits([Edit::replace(r, text)])
            .with_selection(selection)
            .with_user_event(UserEvent::Input(Input::Type))
            .with_history(HistoryPolicy::Isolate(Isolate::Full))
            .scrolled();
        self.dispatch(Some(spec), cx);
    }

    /// Whether `pos` is in code: a code span, a code block, HTML or frontmatter, where the platform's text
    /// assistance (autocorrect, suggestions, substitutions) is off (`typora-bugs.md` row 52).
    fn in_code(&self, pos: usize) -> bool {
        let Some((_, start, block)) = self.state.syntax().block_at(pos) else { return false };
        let at = pos - start;
        block.spans().iter().any(|s| s.kind == SpanKind::Code && s.range.start < at && at < s.range.end)
            || block.nodes().iter().any(|n| {
                matches!(n.kind, NodeKind::Code { .. } | NodeKind::Html | NodeKind::Frontmatter) && n.range.start <= at && at <= n.range.end
            })
    }

    fn utf16_range(&self, range: Range<usize>) -> Range<usize> {
        let doc = self.state.doc();
        doc.utf16_to_byte(range.start.min(doc.len_utf16()))..doc.utf16_to_byte(range.end.min(doc.len_utf16()))
    }

    fn to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let doc = self.state.doc();
        doc.byte_to_utf16(range.start)..doc.byte_to_utf16(range.end)
    }
}

/// Column widths as fractions of their sum: what `table::set_widths_at` writes as dash runs.
fn fractions(widths: impl Iterator<Item = f32>) -> Vec<f64> {
    let widths: Vec<f64> = widths.map(f64::from).collect();
    let total: f64 = widths.iter().sum::<f64>().max(f64::EPSILON);
    widths.iter().map(|w| w / total).collect()
}

/// Whether `changes` replace or insert anything strictly inside `range` (an insertion at its edges doesn't).
pub(crate) fn edits_inside(changes: &pile_markdown::ChangeDesc, range: &Range<usize>) -> bool {
    changes.changed_ranges(true).iter().any(|&(from, to, _, _)| {
        if from == to { from > range.start && from < range.end } else { from < range.end && to > range.start }
    })
}

/// The URL of the link at `pos`: a link's destination, or an autolink's or wikilink's text without its markers.
fn link_at(state: &EditorState, pos: usize) -> Option<String> {
    let (_, start, block) = state.syntax().block_at(pos)?;
    let at = pos - start;
    let link = block.spans().iter().find(|s| matches!(s.kind, SpanKind::Link | SpanKind::Autolink) && s.range.start <= at && at < s.range.end)?;
    let inner = |kind: fn(&SpanKind) -> bool| block.spans().iter().filter(move |s| kind(&s.kind) && link.range.start <= s.range.start && s.range.end <= link.range.end);
    if let Some(url) = inner(|k| *k == SpanKind::Url).next() {
        return Some(state.slice(start + url.range.start, start + url.range.end));
    }
    let mut text = String::new();
    let mut at = link.range.start;
    for marker in inner(|k| matches!(k, SpanKind::Marker(MarkerKind::Angle | MarkerKind::LinkOpen | MarkerKind::WikiTail | MarkerKind::LinkMid))) {
        text.push_str(&state.slice(start + at, start + marker.range.start.max(at)));
        at = at.max(marker.range.end);
    }
    text.push_str(&state.slice(start + at, start + link.range.end));
    // A wikilink with a label (`[[target|label]]`): the target.
    Some(text.split('|').next().unwrap_or("").to_string())
}

/// The oracle's metrics from the style and the real fonts (`e3/layout.md` §3.4).
fn oracle_for(style: &EditorStyle, window: &Window, width: f32, config: &Config) -> HeightOracle {
    let ts = window.text_system();
    let metrics = |kind: LineKind| {
        let size = style.font_size(kind);
        let id = ts.resolve_font(&style.base_font(kind));
        let char_width = ts.advance(id, size, 'n').map_or(f32::from(size) * 0.5, |s| s.width.into());
        LineMetrics { line_height: style.line_height(kind).into(), char_width }
    };
    HeightOracle {
        body: metrics(LineKind::Paragraph),
        headings: [1, 2, 3, 4, 5, 6].map(|l| metrics(LineKind::Heading(l))),
        code: metrics(LineKind::Code { fenced: true }),
        wrap_width: width,
        indent: style.indent.into(),
        block_spacing: 0.0,
        line_breaks: config.line_breaks,
        fold: None,
        source: config.shows_source(),
        table_row: crate::layout::row_chrome(style),
        table_column: 2.0 * f32::from(style.table_cell_padding.0) + 1.0,
        table_frame: 2.0 * crate::layout::grid_margin(style) + 1.0,
        images: false,
        image_pad: crate::figure::pad(style),
        math: true,
        math_em: style.body_size.into(),
        math_pad: crate::atom::display_pad(style),
    }
}

/// The text colours of `marks`, in document order: what layout colours text by.
fn host_text(marks: &RangeSet<HostMark>) -> Vec<(Range<usize>, Hsla)> {
    marks.entries().iter().filter_map(|e| Some((e.from..e.to, e.value.text?))).collect()
}

/// The laid-out document, for layout commands (D14): document coordinates are x from the column's left, y from
/// the first block's top.
pub(crate) struct DocLayout<'a> {
    editor: &'a MarkdownEditor,
}

impl DocLayout<'_> {
    /// Where a press above the document lands: the page's start while the host's frontmatter is folded (D26).
    fn first_stop(&self) -> usize {
        commands::doc_start(&self.editor.state)
    }

    /// An estimate for a y nothing is laid out at: the same share of the block's text, snapped out of a line's
    /// prefix (CM6 `posAtCoordsImprecise`).
    fn estimate(&self, start: usize, len: usize, frac: f32) -> (usize, Assoc) {
        let state = &self.editor.state;
        let doc = state.doc();
        let guess = doc.floor_char_boundary(start + (frac.clamp(0.0, 1.0) * len as f32) as usize);
        let line = doc.line_at(guess.min(doc.len()));
        let content = commands::content_start(state, &line);
        (guess.clamp(content, line.to.max(content)), Assoc::After)
    }

    /// The character index under document point `p` for an input method (`characterIndexForPoint:`): through the
    /// conceal map with `Bias::Left` ([`crate::layout::UnitLayout::hit_index`]); `None` where nothing is laid out
    /// or the block has no text to stop at, rather than [`Layout::pos_at`]'s estimate or clamped end.
    fn index_at(&self, p: DocPoint) -> Option<usize> {
        let ed = self.editor;
        let heights = &ed.view.heights;
        if p.y < 0.0 || p.y >= heights.total() {
            return None;
        }
        let (i, top) = heights.block_at_y(p.y);
        let (start, _) = ed.state.syntax().block(i)?;
        let layout = ed.view.laid.get(&i)?;
        let k = layout.unit_at_y(p.y - top, None)?;
        Some(start + layout.hit_index(k, p.x, p.y - top)?)
    }
}

impl Layout for DocLayout<'_> {
    fn coords_at(&self, pos: usize, assoc: Assoc) -> Option<DocRect> {
        let ed = self.editor;
        let r = match ed.state.syntax().block_at(pos) {
            Some((i, start, _)) => ed.view.laid.get(&i)?.row_box(pos - start, assoc)?.offset(0.0, ed.view.heights.top_of(i)),
            None => ed.empty_row(),
        };
        Some(DocRect { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
    }

    /// With `scan`, units without stops (a rule, a collapsed line) are passed in the scan's direction, across
    /// blocks if need be (CM6 `cursor.ts:192-205`).
    fn pos_at(&self, p: DocPoint, scan: Option<bool>) -> (usize, Assoc) {
        let ed = self.editor;
        let state = &ed.state;
        let heights = &ed.view.heights;
        let mut y = p.y;
        loop {
            if y < 0.0 {
                return (self.first_stop(), Assoc::After);
            }
            if y >= heights.total() {
                return (state.doc().len(), Assoc::Before);
            }
            let (i, top) = heights.block_at_y(y);
            let Some((start, block)) = state.syntax().block(i) else { return (state.doc().len(), Assoc::Before) };
            let Some(layout) = ed.view.laid.get(&i) else {
                return self.estimate(start, block.len(), (y - top) / heights.height(i).max(1.0));
            };
            // A click on an image puts the caret at the end of its reference, which shows its source (D10); one on
            // a display formula shown alone, at the end of its TeX.
            if scan.is_none()
                && let Some(end) = layout.figure_at(p.x, y - top).or_else(|| layout.math_at(p.x, y - top))
            {
                return (start + end, Assoc::Before);
            }
            match layout.unit_at_y(y - top, scan) {
                Some(k) => {
                    if let Some((rel, assoc)) = layout.hit_unit(k, p.x, y - top) {
                        return (start + rel, assoc);
                    }
                    let unit = &layout.plan.units[k];
                    let slot = &layout.slots[k];
                    let frac = (y - top - slot.top) / slot.height.max(1.0);
                    return self.estimate(start + unit.src.start, unit.src.end - unit.src.start, frac);
                }
                // Nothing to stop at in this block in the scan's direction: go on past it.
                None => y = if scan == Some(true) { top + heights.height(i) + 0.01 } else { top - 0.01 },
            }
        }
    }

    fn scan_step(&self) -> f32 {
        f32::from(self.editor.style.min_line_height()) / 2.0
    }

    fn content_bounds(&self) -> (f32, f32) {
        (0.0, self.editor.view.placement.map_or(0.0, |p| p.column_width))
    }

    fn doc_height(&self) -> f32 {
        self.editor.view.heights.total()
    }
}

/// The platform's text input (D13). Every range is in UTF-16 code units of the whole document
/// (`gpui/platform.rs:2300-2400`), converted through the rope's UTF-16 metric (`Text::utf16_to_byte`), never by
/// scanning a string.
impl EntityInputHandler for MarkdownEditor {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let bytes = self.utf16_range(range);
        *adjusted = Some(self.to_utf16(bytes.clone()));
        Some(self.state.slice(bytes.start, bytes.end))
    }

    /// `None` for a read-only document unless the platform asks regardless, so input methods stay off there (Zed
    /// `input.rs:2821-2842`; `e4/ime.md` G15).
    fn selected_text_range(&mut self, ignore_disabled_input: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        if self.state.config().read_only && !ignore_disabled_input {
            return None;
        }
        let main = self.state.selection().main();
        Some(UTF16Selection { range: self.to_utf16(main.from()..main.to()), reversed: main.head() < main.anchor() })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composition.as_ref().map(|c| self.to_utf16(c.marked.clone()))
    }

    /// The input method accepts its marked text as it stands.
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(End::Commit, cx);
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        // A read-only document takes no text, from the keyboard or from an input method naming a range.
        if self.state.config().read_only {
            return;
        }
        let range = range.map(|r| self.utf16_range(r));
        self.insert_text(range, text, cx);
    }

    /// A composition update (D13). An empty one cancels the composition: the document and selection go back to
    /// how they were before it.
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.config().read_only {
            return;
        }
        if text.is_empty() {
            self.end_composition(End::Cancel, cx);
            return;
        }
        let range = range.map(|r| self.utf16_range(r));
        // The input method's selection is in UTF-16 units of `text`.
        let inserted = Text::from_str(text);
        let selected = selected.map(|s| inserted.utf16_to_byte(s.start.min(inserted.len_utf16()))..inserted.utf16_to_byte(s.end.min(inserted.len_utf16())));
        self.mark_text(range, text, selected, cx);
    }

    /// The union of the range's rows, wrap- and conceal-aware (D13; Zed's caret-sized answer is its open #59636).
    /// `None` for a range that isn't on screen, which input methods take as "no place to anchor to".
    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let r = self.utf16_range(range);
        self.ensure_pos(r.start, window);
        self.ensure_pos(r.end, window);
        let b = MarkdownEditor::bounds_for_range(self, r)?;
        let view = self.view.placement?.bounds;
        (b.bottom() > view.top() && b.top() < view.bottom()).then_some(b)
    }

    /// `None` off the text; on it, the position through the conceal map with `Bias::Left` (D13, `e4/ime.md` G10).
    fn character_index_for_point(&mut self, p: Point<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let placement = self.view.placement?;
        if !placement.bounds.contains(&p) {
            return None;
        }
        let (x, y) = placement.to_doc(p);
        if y < 0.0 || y >= self.view.heights.total() {
            return None;
        }
        self.ensure_span(y - 1.0, y + 1.0, window);
        let pos = self.doc_layout().index_at(DocPoint { x, y })?;
        Some(self.state.doc().byte_to_utf16(pos))
    }

    /// UIKit's reverse flow (`gpui/platform.rs` `set_selected_text_range`): the space-bar trackpad and the text
    /// interaction move the selection through here. Inside marked text it is the input method moving within its
    /// composition; anywhere else it is a selection from elsewhere, which commits the composition first (G9).
    fn set_selected_text_range(&mut self, range: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        let r = self.utf16_range(range);
        let selection = Selection::range(r.start, r.end);
        if let Some(c) = &self.composition
            && c.marked.start <= r.start
            && r.end <= c.marked.end
        {
            let spec = TransactionSpec::select(selection).with_user_event(UserEvent::Input(Input::Compose)).with_history(HistoryPolicy::Skip);
            self.dispatch(Some(spec), cx);
            return;
        }
        self.set_selection(selection, true, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.state.doc().len_utf16())
    }

    /// A read-only document takes no input-method text (`e4/ime.md` G15).
    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.state.config().read_only
    }

    /// Autocorrect and suggestions in prose, none in code (`typora-bugs.md` row 52: a substitution inside code
    /// changes what the code says). GPUI forwards this on change (`gpui/window.rs:5407-5424`); macOS's window
    /// doesn't read it, and AppKit's Text Replacement and substitutions are `NSTextView` features that never run
    /// for a GPUI view, so on a Mac nothing is substituted anywhere. A software keyboard's mirror reads it.
    fn text_input_configuration(&mut self, _: &mut Window, _: &mut Context<Self>) -> TextInputConfiguration {
        let head = self.state.selection().main().head();
        let assist = !self.state.config().read_only && !self.in_code(head);
        TextInputConfiguration { autocorrect: assist, suggestions: assist, ..TextInputConfiguration::default() }
    }

    /// The block holding the caret (D13, `e4/ime.md` G1): input methods see the active block only, as CM6's
    /// EditContext sees a window of the document (`domobserver.ts:530-534`). macOS and iOS ignore it today
    /// (§1.3); a mirrored software-keyboard input reads it.
    fn text_input_editable_range(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let head = self.state.selection().main().head();
        let (_, start, block) = self.state.syntax().block_at(head)?;
        Some(self.to_utf16(start..start + block.len()))
    }
}
