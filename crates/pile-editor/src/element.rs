//! `EditorElement` (D12): one element that lays out and paints the visible blocks itself, so selection, motion,
//! hit-testing and input share one coordinate space. Prepaint runs the editor's bounded layout loop and gathers
//! what paint draws; paint draws block backgrounds, marks and the selection, text, list gutters and the caret,
//! then registers the mouse, action and input handlers for this frame (`e3/gpui.md` §1, §3, §4).

use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Corners, CursorStyle, DispatchPhase, Element, ElementId, ElementInputHandler,
    Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, KeyContext, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollWheelEvent, SharedString,
    Style, TextAlign, TextRun, Window, accesskit, fill, point, px, quad, relative, size,
};
use pile_markdown::Assoc;
use pile_markdown::decoration::LineKind;
use smallvec::SmallVec;

use crate::atom::AtomArt;
use crate::editor::{MarkdownEditor, Placement};
use crate::keymap::CONTEXT;
use crate::layout::{BlockLayout, BulletShape, CellGlyph, GridFrame, Gutter, Rect, UnitLayout};
use crate::style::{CaretShape, EditorStyle};

pub struct EditorElement {
    editor: Entity<MarkdownEditor>,
    /// What assistive technology names the text area (`ViewConfig::label`).
    label: Option<SharedString>,
}

impl EditorElement {
    pub fn new(editor: Entity<MarkdownEditor>) -> Self {
        EditorElement { editor, label: None }
    }

    pub fn with_label(self, label: Option<SharedString>) -> Self {
        EditorElement { label, ..self }
    }
}

impl IntoElement for EditorElement {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// A laid-out block on screen.
struct Placed {
    layout: Rc<BlockLayout>,
    /// The block's index.
    index: usize,
    /// The block's top in window coordinates.
    y: f32,
    /// The block's length in bytes.
    len: usize,
    /// The language label of the code card the caret is in, and that fence's start in the block (D17).
    label: Option<(SharedString, usize)>,
}

/// A table column border under the pointer's reach: the block, the grid in its layout, the border (column
/// `border`'s left edge).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Border {
    pub block: usize,
    pub grid: usize,
    pub border: usize,
}

/// What prepaint hands paint.
pub struct Frame {
    placement: Placement,
    style: EditorStyle,
    blocks: Vec<Placed>,
    marks: Vec<(Bounds<Pixels>, Hsla)>,
    selections: Vec<Bounds<Pixels>>,
    /// Marked text's underline: thin under the composition, thick under the clause the input method has selected
    /// (D13).
    underlines: Vec<Bounds<Pixels>>,
    caret: Option<PaintedCaret>,
    /// Checkbox hit areas and the document position of each box.
    checkboxes: Vec<(Hitbox, usize, bool)>,
    /// Table column borders' hit areas (`e6/tables.md` §4.7).
    borders: Vec<(Hitbox, Border)>,
    /// The touch selection's handles and their touch targets (`touch.rs`).
    touch: crate::touch::TouchFrame,
    /// The image rows on screen (`figure.rs`).
    figures: crate::figure::FigureFrame,
    /// What a click opens: the images on screen and the preview card, each with its hit area.
    image_hits: Vec<(Hitbox, crate::figure::ImageHit)>,
    hitbox: Hitbox,
    focused: bool,
    /// Private mode (D25): formulas paint only their mosaics.
    private: bool,
    /// Focus mode's veil (D25): the element less the focus bands, painted before the caret.
    veil: Vec<Bounds<Pixels>>,
}

/// The caret as paint draws it: its box, and on a block the grapheme under it, each glyph at its window origin (x
/// on the line's pen, y on the baseline plus the shaper's offset), drawn in the page's colour at the line's size
/// `size`. In a table it is clipped to the table's viewport.
struct PaintedCaret {
    bounds: Bounds<Pixels>,
    glyphs: SmallVec<[(Point<Pixels>, CellGlyph); 1]>,
    size: Pixels,
    clip: Option<Bounds<Pixels>>,
}

/// Where a block's glyphs are drawn: x from the caret's x `left` (before snapping, so they meet the line's glyphs),
/// y from the row's baseline plus each glyph's own offset, as GPUI's `paint_line` places them.
pub(crate) fn block_glyphs(left: Pixels, baseline: Pixels, glyphs: &[CellGlyph]) -> SmallVec<[(Point<Pixels>, CellGlyph); 1]> {
    glyphs.iter().map(|g| (point(left + px(g.x), baseline + px(g.y)), *g)).collect()
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Frame;

    /// An id, so the element has a node in the accessibility tree (GPUI includes only elements with one).
    fn id(&self) -> Option<ElementId> {
        Some(ElementId::from(("markdown-editor", self.editor.entity_id().as_u64())))
    }

    /// A multi-line text area (D19). This is today's editor's exposure and a little more (gpui-base's input says
    /// `TextInput`); the text runs and the selection come with E8.
    fn a11y_role(&self) -> Option<Role> {
        Some(Role::MultilineTextInput)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        if let Some(label) = &self.label {
            node.set_label(label.to_string());
        }
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    /// Fills its parent and scrolls itself (`e3/gpui.md` §1, as gpui-base's multi-line input).
    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        style.flex_grow = 1.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Frame {
        let focus = self.editor.read(cx).focus_handle_ref().clone();
        window.set_focus_handle(&focus, cx);
        let (placement, laid) = self.editor.update(cx, |ed, cx| ed.prepare_frame(bounds, window, cx));
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let focused = focus.is_focused(window);
        let ed = self.editor.read(cx);
        let state = ed.state();
        let syntax = state.syntax();
        let origin_y = placement.origin_y();
        let screen = f32::from(bounds.origin.y)..f32::from(bounds.origin.y + bounds.size.height);

        let mut blocks = Vec::new();
        let mut starts = Vec::new();
        for &i in &laid {
            let (Some(layout), Some((start, block))) = (ed.view.laid.get(&i), syntax.block(i)) else { continue };
            let y = origin_y + ed.view.heights.top_of(i);
            if y + layout.height < screen.start || y > screen.end {
                continue;
            }
            let label = crate::highlight::label_for(state.doc(), start, block, &ed.reveal, state.selection(), ed.display_transform());
            blocks.push(Placed { layout: layout.clone(), index: i, y, len: block.len(), label });
            starts.push(start);
        }
        let in_blocks = |from: usize, to: usize, text_height: bool, out: &mut dyn FnMut(Rect, f32)| {
            for (placed, &start) in blocks.iter().zip(&starts) {
                let end = start + placed.len;
                if to < start || from > end || (from == end && from != to) {
                    continue;
                }
                let (a, b) = (from.max(start) - start, to.min(end) - start);
                let rects = if text_height { placed.layout.text_rects(a, b) } else { placed.layout.range_rects(a, b) };
                for r in rects {
                    out(r, placed.y);
                }
            }
        };
        let window_rect = |r: Rect, y: f32| {
            Bounds::from_corners(point(px(placement.column_left + r.left), px(y + r.top)), point(px(placement.column_left + r.right), px(y + r.bottom)))
        };

        // Marked text is underlined, as AppKit's text views draw it: AppKit sends no attributes (GPUI's
        // `validAttributesForMarkedText` is empty, `gpui-pre-macos` `window.rs:3366-3368`), so the clause the input
        // method is converting is known only as its selection inside the marked text, and is drawn with a thicker
        // underline instead of a selection highlight [INFERENCE: AppKit's convention] (`e4/ime.md` G2; Zed uses a
        // 1 px text highlight, `input.rs:3025-3037`).
        let marked = ed.marked_range();
        let in_marked = |from: usize, to: usize| marked.as_ref().is_some_and(|m| m.start <= from && to <= m.end);
        let mut underlines = Vec::new();
        let mut underline = |from: usize, to: usize, thickness: f32| {
            in_blocks(from, to, true, &mut |r, y| {
                let r = Rect { top: r.bottom - thickness, ..r };
                underlines.push(window_rect(r, y));
            });
        };
        if let Some(m) = &marked {
            underline(m.start, m.end, 1.0);
        }
        let mut selections = Vec::new();
        for range in state.selection().ranges().iter().filter(|r| !r.is_empty()) {
            if in_marked(range.from(), range.to()) {
                underline(range.from(), range.to(), 2.0);
            } else {
                in_blocks(range.from(), range.to(), false, &mut |r, y| selections.push(window_rect(r, y)));
            }
        }
        let mut marks = Vec::new();
        for entry in ed.host_marks().entries() {
            if let Some(color) = entry.value.background {
                in_blocks(entry.from, entry.to, false, &mut |r, y| marks.push((window_rect(r, y), color)));
            }
        }
        // Find matches (`find.rs`), where host marks go: behind the text and the selection. Only those in the blocks
        // on screen: a binary search into the sorted matches, then one `range_rects` each, as a selection costs. The
        // bar's and Vim's `hlsearch` paint every match; Vim's pattern typed with `nohlsearch` only the current one.
        let painted = ed.search_painted();
        if painted != crate::find::Painted::None
            && let (Some(&lo), Some((last, &start))) = (starts.first(), blocks.last().zip(starts.last()))
        {
            let hi = start + last.len;
            let found = ed.search_matches();
            let current = ed.search_status().current;
            let first = found.partition_point(|m| m.range.end < lo);
            for (i, m) in found.iter().enumerate().skip(first).take_while(|(_, m)| m.range.start <= hi) {
                let color = if Some(i) == current {
                    ed.style.find_current
                } else if painted == crate::find::Painted::All {
                    ed.style.find_match
                } else {
                    continue;
                };
                let r = m.painted();
                in_blocks(r.start, r.end, false, &mut |r, y| marks.push((window_rect(r, y), color)));
            }
        }
        let caret_style = ed.style.caret;
        let mut caret = None;
        let main = state.selection().main();
        // The caret, the bar or Vim's block, shows only in the window in front (macOS: an inactive window keeps its
        // selection but draws no insertion point); where it is stays as it was, so it's back in place on return.
        if focused && window.is_window_active() && ed.caret_visible && main.is_empty() && caret_style.shape != CaretShape::Hidden {
            let head = main.head();
            let assoc = main.assoc().unwrap_or(Assoc::After);
            if let Some(c) = ed.caret_box(head, assoc, window) {
                let b = placement.to_window(c.rect);
                // A caret in a table shows only in the table's viewport: not at all when its x is outside, clipped to
                // it otherwise (a block at a cell's end can reach past the viewport's right edge).
                let (x, y) = (f32::from(b.origin.x), f32::from(b.center().y));
                let clip = blocks.iter().find_map(|placed| {
                    let grid = placed.layout.grids.iter().find(|g| placed.y + g.top <= y && y < placed.y + g.bottom)?;
                    Some(placed.viewport(grid, &placement))
                });
                let hidden = clip.is_some_and(|v| x < f32::from(v.left()) - 1.0 || x > f32::from(v.right()));
                if !hidden {
                    let (width, glyphs) = match caret_style.shape {
                        CaretShape::Block => (c.cell, block_glyphs(b.origin.x, b.origin.y + px(c.baseline - c.rect.top), &c.glyphs)),
                        _ => {
                            let scale = if caret_style.width_scales { c.size / f32::from(ed.style.body_size) } else { 1.0 };
                            (f32::from(caret_style.width) * scale, SmallVec::new())
                        }
                    };
                    let bounds = Bounds::new(point(window.pixel_snap(b.origin.x), b.origin.y), size(px(width), b.size.height));
                    caret = Some(PaintedCaret { bounds, glyphs, size: px(c.size), clip });
                }
            }
        }

        let indent = f32::from(ed.style.indent);
        let mut checkboxes = Vec::new();
        for (placed, &start) in blocks.iter().zip(&starts) {
            for (src, checked, r) in placed.layout.checkboxes(indent) {
                let hb = window.insert_hitbox(window_rect(r, placed.y), HitboxBehavior::Normal);
                checkboxes.push((hb, start + src.start, checked));
            }
        }
        // A border's hit area is 8 px wide, the table's height, inside its viewport; source mode has no grids.
        let mut borders = Vec::new();
        if !state.config().read_only {
            for placed in &blocks {
                for (g, grid) in placed.layout.grids.iter().enumerate() {
                    let left = placement.column_left + grid.left;
                    for border in 1..grid.geometry.columns() {
                        let x = left + grid.geometry.xs[border] - grid.scroll + 0.5;
                        if x < left || x > left + grid.geometry.view {
                            continue;
                        }
                        let b = Bounds::from_corners(point(px(x - 4.0), px(placed.y + grid.top)), point(px(x + 4.0), px(placed.y + grid.bottom)));
                        borders.push((window.insert_hitbox(b, HitboxBehavior::Normal), Border { block: placed.index, grid: g, border }));
                    }
                }
            }
        }
        let touch = crate::touch::prepaint(ed, window);
        let shown = blocks.iter().zip(&starts).map(|(p, &start)| (&*p.layout, p.y, start..start + p.len));
        let figures = crate::figure::prepaint(ed, shown, placement.column_left, bounds, focused, window);
        let image_hits = figures.insert_hitboxes(window);
        let private = ed.display_transform().is_some();
        let veil = match &ed.modes.ranges {
            Some(ranges) if ed.focus_veiled() => focus_veil(bounds, &blocks, ranges, syntax),
            _ => Vec::new(),
        };
        let frame = Frame {
            placement,
            style: ed.style.clone(),
            blocks,
            marks,
            selections,
            underlines,
            caret,
            checkboxes,
            borders,
            hitbox,
            focused,
            touch,
            figures,
            image_hits,
            private,
            veil,
        };
        // Paint asked for pixels: send for them now, and free on the GPU what the image cache let go.
        self.editor.update(cx, |ed, cx| {
            ed.request_images(cx);
            ed.images.get_mut().drop_evicted(window);
            ed.formulas.get_mut().drop_evicted(window);
        });
        frame
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) {
        let style = &frame.style;
        window.paint_quad(fill(bounds, style.background));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for placed in &frame.blocks {
                paint_backgrounds(placed, &frame.placement, style, window);
            }
            for (b, color) in &frame.marks {
                window.paint_quad(fill(*b, *color));
            }
            for b in &frame.selections {
                window.paint_quad(fill(*b, style.selection));
            }
            for placed in &frame.blocks {
                paint_text(placed, &frame.placement, frame.private, style, window, cx);
            }
            crate::figure::paint(&frame.figures, style, window, cx);
            for placed in &frame.blocks {
                if let Some((label, at)) = &placed.label {
                    crate::highlight::paint_label(&placed.layout, placed.y, label, *at, &frame.placement, style, window, cx);
                }
            }
            for b in &frame.underlines {
                window.paint_quad(fill(*b, style.text));
            }
            for (hitbox, _, checked) in &frame.checkboxes {
                paint_checkbox(hitbox.bounds, *checked, style, window, cx);
            }
            // Over everything but the caret and the touch handles, so the caret never dims.
            for b in &frame.veil {
                window.paint_quad(fill(*b, style.focus_veil));
            }
            // The image preview under the caret's line lies over the page, veil included.
            crate::figure::paint_preview(&frame.figures, style, window, cx);
            if let Some(caret) = &frame.caret {
                window.with_content_mask(caret.clip.map(|bounds| ContentMask { bounds }), |window| {
                    window.paint_quad(fill(caret.bounds, style.caret.color));
                    // A block's grapheme in the page's colour on it (Zed, Obsidian, Vim; pile before E5). An emoji
                    // keeps its own colours.
                    for (origin, g) in &caret.glyphs {
                        if g.emoji {
                            window.paint_emoji(*origin, g.font, g.id, caret.size).ok();
                        } else {
                            window.paint_glyph(*origin, g.font, g.id, caret.size, style.background).ok();
                        }
                    }
                });
            }
            crate::touch::paint(&frame.touch, style.caret.color, window);
        });

        window.set_cursor_style(CursorStyle::IBeam, &frame.hitbox);
        for (hitbox, _, _) in &frame.checkboxes {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        for (hitbox, _) in &frame.image_hits {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }
        for (hitbox, _) in &frame.borders {
            window.set_cursor_style(CursorStyle::ResizeColumn, hitbox);
        }
        let mut context = KeyContext::new_with_defaults();
        context.add(CONTEXT);
        window.set_key_context(context);
        let focus = self.editor.read(cx).focus_handle_ref().clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        // Every focused frame, a superset of "after every selection or layout change" (D13; Zed
        // `selection.rs:1543`) at one Objective-C message a frame. It is also what lets the `gpui-pre-macos` patch
        // tell AppKit to drop marked text the editor ended itself (a click, focus loss, ⌘Z, a command), so a
        // pending dead key can't land at the old place (zed #62058; `e4/ime.md` §4).
        if frame.focused {
            window.invalidate_character_coordinates();
        }
        self.register_actions(window, cx);
        self.register_mouse(frame, window);
    }
}

impl EditorElement {
    /// Every keymap action, wired to the editor for this frame (Zed registers its actions in paint the same way).
    fn register_actions(&self, window: &mut Window, cx: &mut App) {
        let bindings = self.editor.read(cx).bindings.clone();
        for (index, (type_id, _)) in bindings.iter().enumerate() {
            let editor = self.editor.clone();
            let bindings = bindings.clone();
            window.on_action(*type_id, move |_, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let handled = editor.update(cx, |ed, cx| ed.run_bound(&bindings[index].1, window, cx));
                if !handled {
                    cx.propagate();
                }
            });
        }
    }

    fn register_mouse(&self, frame: &Frame, window: &mut Window) {
        let hitbox = frame.hitbox.clone();
        let checkboxes: Vec<(Hitbox, usize)> = frame.checkboxes.iter().map(|(h, pos, _)| (h.clone(), *pos)).collect();
        let borders = frame.borders.clone();
        let images = frame.image_hits.clone();
        let editor = self.editor.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) || window.default_prevented() {
                return;
            }
            // The click that activates an inactive window only activates it (macOS's default).
            if e.first_mouse {
                return;
            }
            // Pointing: typewriter mode drops a centring waiting for typing to pause, even if the press selects
            // nothing new (`modes.rs`).
            editor.update(cx, |ed, _| ed.pointer_pressed());
            match e.button {
                MouseButton::Left => {
                    if let Some((_, border)) = borders.iter().find(|(h, _)| h.is_hovered(window)) {
                        let border = *border;
                        editor.update(cx, |ed, cx| ed.column_press(border, e.position, e.click_count, window, cx));
                    } else if let Some((_, hit)) = images.iter().rev().find(|(h, _)| h.is_hovered(window) && !e.modifiers.shift) {
                        // A click on an image opens it (the host's viewer); on a row's, the caret goes to its reference's
                        // end as well.
                        let hit = hit.clone();
                        editor.update(cx, |ed, cx| ed.image_press(e.position, hit.at, hit.reference, hit.caret, window, cx));
                    } else if let Some((_, pos)) = checkboxes.iter().find(|(h, _)| h.is_hovered(window)) {
                        let pos = *pos;
                        editor.update(cx, |ed, cx| ed.toggle_checkbox(pos, window, cx));
                    } else {
                        // A finger's tap is the touch selection's first (`touch.rs`); a mouse press goes straight on.
                        editor.update(cx, |ed, cx| {
                            if !ed.touch_press(e.position, e.click_count, window, cx) {
                                ed.mouse_down(e.position, e.modifiers, e.click_count, window, cx);
                            }
                        });
                    }
                    cx.stop_propagation();
                }
                MouseButton::Right => {
                    editor.update(cx, |ed, cx| ed.secondary_click(e.position, window, cx));
                    cx.stop_propagation();
                }
                _ => {}
            }
        });
        crate::touch::register(&self.editor, &frame.touch, &frame.hitbox, window);
        let editor = self.editor.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble {
                return;
            }
            let ed = editor.read(cx);
            let (selecting, resizing) = (ed.mouse.is_some(), ed.column_drag.is_some());
            // A move with the button up ends the drag (CM6 `input.ts:326`), even outside the editor.
            let pressed = e.pressed_button == Some(MouseButton::Left);
            if resizing {
                if pressed {
                    editor.update(cx, |ed, cx| ed.column_drag_to(e.position, cx));
                } else {
                    editor.update(cx, |ed, cx| ed.column_release(cx));
                }
            } else if selecting {
                if pressed {
                    editor.update(cx, |ed, cx| ed.mouse_drag(e.position, window, cx));
                } else {
                    editor.update(cx, |ed, cx| ed.mouse_up(cx));
                }
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase != DispatchPhase::Bubble || e.button != MouseButton::Left {
                return;
            }
            if editor.read(cx).column_drag.is_some() {
                editor.update(cx, |ed, cx| ed.column_release(cx));
            } else if editor.read(cx).mouse.is_some() {
                editor.update(cx, |ed, cx| ed.mouse_up(cx));
            }
        });
        let editor = self.editor.clone();
        let hitbox = frame.hitbox.clone();
        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                return;
            }
            // Only a scroll that moved (or that typewriter mode swallowed) stops here, so an outer view can take
            // the overscroll.
            if editor.update(cx, |ed, cx| ed.scroll_wheel(e.delta, e.touch_phase, e.position, cx)) {
                cx.stop_propagation();
            }
        });
    }
}

impl Placed {
    /// The laid-out units that show in the view (a long block keeps the units it laid out before), with their
    /// indices and tops.
    fn units<'a>(&'a self, placement: &Placement) -> impl Iterator<Item = (usize, f32, &'a Rc<UnitLayout>)> + 'a {
        let top = f32::from(placement.bounds.origin.y) - self.y;
        let bottom = f32::from(placement.bounds.bottom()) - self.y;
        let slots = &self.layout.slots;
        self.layout.units_in(top, bottom).filter_map(move |i| slots[i].unit.as_ref().map(|u| (i, slots[i].top, u)))
    }

    /// Grid `g`'s viewport in window coordinates: the table's outline, as wide as the column lets it be.
    fn viewport(&self, grid: &GridFrame, placement: &Placement) -> Bounds<Pixels> {
        let left = placement.column_left + grid.left;
        Bounds::from_corners(point(px(left), px(self.y + grid.top)), point(px(left + grid.geometry.view), px(self.y + grid.bottom)))
    }
}

/// Focus mode's veil (`e7/modes-find.md` §1.3): the element's bounds less a band per lit range, as full-width quads.
/// A band runs from the first lit unit's slot top to the next unit's (or the block's end), so the image rows placed
/// under a lit unit, a code card's padding between lit lines, a list's bullet and a table row's rules stay clear; a
/// block a range spans in full is clear whole. A lit block that isn't on screen has no band: all of the view is
/// veiled.
fn focus_veil(bounds: Bounds<Pixels>, blocks: &[Placed], ranges: &[std::ops::Range<usize>], syntax: &pile_markdown::syntax::Syntax) -> Vec<Bounds<Pixels>> {
    let mut bands: SmallVec<[(f32, f32); 2]> = SmallVec::new();
    for r in ranges {
        let (Some((first, _, _)), Some((last, _, _))) = (syntax.block_at(r.start), syntax.block_at(r.end)) else { continue };
        for placed in blocks.iter().filter(|p| first <= p.index && p.index <= last) {
            let (Some((start, _)), slots) = (syntax.block(placed.index), &placed.layout.slots) else { continue };
            let unit = |pos: usize| placed.layout.plan.unit_at(pos - start);
            let top = if placed.index == first && !slots.is_empty() { slots[unit(r.start)].top } else { 0.0 };
            let bottom = if placed.index == last { slots.get(unit(r.end) + 1).map_or(placed.layout.height, |s| s.top) } else { placed.layout.height };
            bands.push((placed.y + top, placed.y + bottom));
        }
    }
    bands.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut veil = Vec::with_capacity(bands.len() + 1);
    let mut y = f32::from(bounds.top());
    let (left, right, end) = (bounds.left(), bounds.right(), f32::from(bounds.bottom()));
    for (top, bottom) in bands {
        if top > y {
            veil.push(Bounds::from_corners(point(left, px(y)), point(right, px(top.min(end)))));
        }
        y = y.max(bottom);
        if y >= end {
            break;
        }
    }
    if y < end {
        veil.push(Bounds::from_corners(point(left, px(y)), point(right, px(end))));
    }
    veil.retain(|b| b.size.height > px(0.));
    veil
}

/// The code card, quote bars, rules and table grids behind a block.
fn paint_backgrounds(placed: &Placed, placement: &Placement, style: &EditorStyle, window: &mut Window) {
    let left = placement.column_left;
    let layout = &placed.layout;
    let indent = f32::from(style.indent);
    if let Some(card) = layout.card.as_ref().filter(|_| !layout.card_hidden) {
        let first_code = layout.laid_units().find(|(_, u)| matches!(u.display.style().kind, LineKind::Code { .. }));
        let inset = first_code.map_or(0.0, |(_, u)| u.inset - u.number_gutter - f32::from(style.code_padding));
        let b = Bounds::from_corners(
            point(px(left + inset), px(placed.y + card.start)),
            point(px(left + placement.column_width), px(placed.y + card.end)),
        );
        window.paint_quad(quad(b, Corners::all(px(4.)), style.code_background, px(0.), style.code_background, BorderStyle::default()));
    }
    let margin = crate::layout::grid_margin(style);
    for grid in &layout.grids {
        paint_grid(placed, grid, placement, style, window);
        // A nested table's quote bars run through its margins, as through its rows.
        let depth = layout.plan.units[grid.units.start].style.quote_depth;
        for level in 0..depth {
            let x = left + f32::from(level) * indent + 2.0;
            let (top, bottom) = (placed.y + grid.top - margin, placed.y + grid.bottom + margin);
            window.paint_quad(fill(Bounds::from_corners(point(px(x), px(top)), point(px(x + 3.0), px(bottom))), style.quote_bar));
        }
    }
    for (_, top, unit) in placed.units(placement) {
        // A grid's rows have their bars drawn with its frame, above.
        if unit.rows() == 0 || unit.row.is_some() {
            continue;
        }
        let kind = unit.display.style();
        let top = placed.y + top;
        let bottom = top + unit.height();
        for level in 0..kind.quote_depth {
            let x = left + f32::from(level) * indent + 2.0;
            window.paint_quad(fill(Bounds::from_corners(point(px(x), px(top)), point(px(x + 3.0), px(bottom))), style.quote_bar));
        }
        if kind.kind == LineKind::Rule {
            let y = window.pixel_snap(px(top + unit.line_height / 2.0));
            let b = Bounds::new(point(px(left + unit.inset), y), size(px(placement.column_width - unit.inset), px(1.)));
            window.paint_quad(fill(b, style.rule));
        }
    }
}

/// A table's grid (`e6/tables.md` §4.8): the header's background, then 1 px rules: the outline, under every row
/// (the header's is its bottom rule, the delimiter row taking no height) and between columns, all inside the
/// table's viewport and scrolled with it. A table wider than its viewport shows where it's scrolled to in a thin
/// bar under it, so the columns past the edge are known to be there (row 71).
fn paint_grid(placed: &Placed, grid: &GridFrame, placement: &Placement, style: &EditorStyle, window: &mut Window) {
    let viewport = placed.viewport(grid, placement);
    let x0 = f32::from(viewport.origin.x) - grid.scroll;
    let geometry = &grid.geometry;
    let (top, bottom) = (placed.y + grid.top, placed.y + grid.bottom);
    let rule = |window: &mut Window, b: Bounds<Pixels>| window.paint_quad(fill(b, style.table_border));
    window.with_content_mask(Some(ContentMask { bounds: viewport }), |window| {
        let slots = &placed.layout.slots;
        let header = &slots[grid.units.start];
        let hb = Bounds::from_corners(point(px(x0), px(top)), point(px(x0 + geometry.content_width), px(placed.y + header.top + header.height)));
        window.paint_quad(fill(hb, style.table_header_background));
        rule(window, Bounds::new(point(px(x0), px(top)), size(px(geometry.content_width), px(1.))));
        for i in grid.units.clone() {
            let slot = &slots[i];
            if slot.height <= 0.0 {
                continue;
            }
            let y = placed.y + slot.top + slot.height - 1.0;
            rule(window, Bounds::new(point(px(x0), px(y)), size(px(geometry.content_width), px(1.))));
        }
        for &x in &geometry.xs {
            rule(window, Bounds::new(point(px(x0 + x), px(top)), size(px(1.), px(bottom - top))));
        }
    });
    let max = grid.max_scroll();
    if max > 0.0 {
        let view = geometry.view;
        let thumb = (view * view / geometry.content_width).max(24.0);
        let x = f32::from(viewport.origin.x) + (view - thumb) * grid.scroll / max;
        let b = Bounds::new(point(px(x), px(bottom + 2.0)), size(px(thumb), px(3.)));
        window.paint_quad(quad(b, Corners::all(px(1.5)), style.table_border, px(0.), style.table_border, BorderStyle::default()));
    }
}

/// A block's laid-out units and their gutters; a grid row's cells inside their table's viewport, aligned in their
/// columns.
fn paint_text(placed: &Placed, placement: &Placement, private: bool, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let left = placement.column_left;
    for (i, top, unit) in placed.units(placement) {
        if let Some(row) = &unit.row
            && let Some(grid) = placed.layout.grid_of(i)
        {
            let viewport = placed.viewport(grid, placement);
            let x0 = left + unit.inset - grid.scroll;
            let y = placed.y + top + row.pad_y;
            window.with_content_mask(Some(ContentMask { bounds: viewport }), |window| {
                for cell in &row.cells {
                    let c = &cell.unit;
                    let Some(shaped) = &c.shaped else { continue };
                    let origin = point(px(x0 + cell.x + c.inset), px(y));
                    let lh = px(c.line_height);
                    let width = Some(Bounds::new(origin, size(px(c.align_width), lh)));
                    shaped.paint_background(origin, lh, c.align, width, window, cx).ok();
                    shaped.paint(origin, lh, c.align, width, window, cx).ok();
                }
            });
            continue;
        }
        let Some(shaped) = &unit.shaped else { continue };
        let origin = point(px(left + unit.inset), px(placed.y + top));
        let lh = px(unit.line_height);
        shaped.paint_background(origin, lh, TextAlign::Left, None, window, cx).ok();
        shaped.paint(origin, lh, TextAlign::Left, None, window, cx).ok();
        if let Some(Gutter::Marker(marker)) = &unit.gutter {
            let gap = f32::from(style.body_size) * 0.4;
            let x = left + unit.inset - gap - f32::from(marker.width());
            marker.paint(point(px(x), origin.y), lh, TextAlign::Left, None, window, cx).ok();
        }
        if let Some((shape, r)) = unit.bullet_box(style) {
            let r = r.offset(left, placed.y + top);
            paint_bullet(shape, Bounds::from_corners(point(px(r.left), px(r.top)), point(px(r.right), px(r.bottom))), style, window);
        }
        if let Some(n) = unit.number {
            paint_number(n, left + unit.inset - f32::from(style.code_padding) / 2.0, origin.y, unit.line_height, style, window, cx);
        }
        paint_atoms(unit, left, placed.y + top, private, style, window, cx);
    }
    paint_math_rows(placed, placement, private, style, window, cx);
}

/// A bullet in its box: a disc, a ring of the same size, or a square (`BulletShape`), in the list marker's colour.
fn paint_bullet(shape: BulletShape, b: Bounds<Pixels>, style: &EditorStyle, window: &mut Window) {
    let color = style.list_marker;
    let round = Corners::all(b.size.width / 2.0);
    match shape {
        BulletShape::Disc => window.paint_quad(quad(b, round, color, px(0.), color, BorderStyle::default())),
        BulletShape::Circle => {
            let ring = (b.size.width * 0.16).max(px(1.));
            window.paint_quad(quad(b, round, gpui::transparent_black(), ring, color, BorderStyle::default()));
        }
        BulletShape::Square => window.paint_quad(fill(b, color)),
    }
}

/// A code line's number, right-aligned to `right` (`e6/code-images.md` §1.2): the code font, muted.
fn paint_number(n: u32, right: f32, top: Pixels, line_height: f32, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let label: SharedString = n.to_string().into();
    let run = TextRun { len: label.len(), font: gpui::font(style.code_font_family.clone()), color: style.list_marker, ..TextRun::default() };
    let size = style.font_size(LineKind::Code { fenced: true });
    let line = window.text_system().shape_line(label, size, &[run], None);
    line.paint(point(px(right) - line.width, top), px(line_height), TextAlign::Left, None, window, cx).ok();
}

/// A unit's atoms (`atom.rs`) in their placeholders, on its baseline: each formula's render (a faint frame until it
/// lands, or while private mode's mosaic does), each script shifted, and the errors of its revealed formulas.
#[allow(clippy::too_many_arguments)]
fn paint_atoms(unit: &UnitLayout, left: f32, top: f32, private: bool, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let baseline = unit.baseline();
    for (b, art) in unit.atom_boxes() {
        let (x, y) = (left + b.left, top + b.top);
        match art {
            AtomArt::Formula(Some(f)) => {
                let (w, h) = (f32::from(f.size.width), f32::from(f.size.height));
                let fx = x + (b.width() - w) / 2.0;
                let fy = y + baseline - f32::from(f.ascent);
                let bounds = Bounds::new(point(px(fx), px(fy)), size(px(w), px(h)));
                paint_formula(f, bounds, private, 2., style, window);
            }
            AtomArt::Formula(None) => {
                let pad = ((unit.line_height - unit.text_height) / 2.0).max(0.0);
                let bounds = Bounds::new(point(px(x), px(y + pad)), size(px(b.width()), px(unit.text_height)));
                window.paint_quad(quad(bounds, Corners::all(px(2.)), style.code_background, px(0.), style.code_background, BorderStyle::default()));
            }
            AtomArt::Script { line, shift } => {
                let fx = x + (b.width() - f32::from(line.width)) / 2.0;
                let height = line.ascent + line.descent;
                let fy = y + baseline - shift - f32::from(line.ascent);
                line.paint(point(px(fx), px(fy)), height, TextAlign::Left, None, window, cx).ok();
            }
            AtomArt::Break => {}
        }
    }
    for (b, error) in unit.error_boxes() {
        paint_error(error, left + b.right, top + b.top, unit.line_height, None, style, window, cx);
    }
}

/// A formula's error (row 91), small and muted after `x` on a row at `top`, or right-aligned to `right`; on the
/// page's background so it reads over what's under it.
#[allow(clippy::too_many_arguments)]
fn paint_error(error: &SharedString, x: f32, top: f32, line_height: f32, right: Option<f32>, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let label: SharedString = format!("⚠ {error}").into();
    let run = TextRun { len: label.len(), font: style.base_font(LineKind::Paragraph), color: style.muted, ..TextRun::default() };
    let line = window.text_system().shape_line(label, style.body_size * 0.8, &[run], None);
    let width = f32::from(line.width);
    let x = right.map_or(x + f32::from(style.body_size) * 0.5, |r| r - width);
    let b = Bounds::new(point(px(x - 2.0), px(top)), size(px(width + 4.0), px(line_height)));
    window.paint_quad(fill(b, style.background));
    line.paint(point(px(x), px(top)), px(line_height), TextAlign::Left, None, window, cx).ok();
}

/// A formula's render in `bounds`: in private mode its mosaic only (D25), never the real one, and outside it never a
/// mosaic; while the one to paint is on its way, a faint frame its size.
fn paint_formula(f: &crate::math::Formula, bounds: Bounds<Pixels>, private: bool, radius: f32, style: &EditorStyle, window: &mut Window) {
    if f.private == private {
        window.paint_image(bounds, bounds, Corners::default(), f.image.clone(), 0, false).ok();
    } else {
        window.paint_quad(quad(bounds, Corners::all(px(radius)), style.code_background, px(0.), style.code_background, BorderStyle::default()));
    }
}

/// A block's display formulas (`atom.rs`): each render centred in its place (a faint frame until it lands), and
/// while the caret is in one that fails, its error under it.
fn paint_math_rows(placed: &Placed, placement: &Placement, private: bool, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let left = placement.column_left;
    let screen = f32::from(placement.bounds.origin.y)..f32::from(placement.bounds.bottom());
    for row in &placed.layout.maths {
        let (top, bottom) = (placed.y + row.area.start, placed.y + row.area.end);
        if bottom < screen.start || top > screen.end {
            continue;
        }
        let r = row.rect;
        let bounds = Bounds::from_corners(point(px(left + r.left), px(placed.y + r.top)), point(px(left + r.right), px(placed.y + r.bottom)));
        match &row.render {
            Some(f) => paint_formula(f, bounds, private, 3., style, window),
            None if row.error.is_none() => {
                window.paint_quad(quad(bounds, Corners::all(px(3.)), style.code_background, px(0.), style.code_background, BorderStyle::default()));
            }
            None => {}
        }
        if row.revealed
            && let Some(error) = &row.error
        {
            let line_height = f32::from(style.line_height(LineKind::Paragraph));
            paint_error(error, 0.0, bottom - line_height, line_height, Some(left + placement.column_width), style, window, cx);
        }
    }
}

/// A task's box: an outline, or filled with a check when done.
fn paint_checkbox(b: Bounds<Pixels>, checked: bool, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    if checked {
        window.paint_quad(quad(b, Corners::all(px(3.)), style.link, px(0.), style.link, BorderStyle::default()));
        let size = b.size.height * 0.85;
        let run = TextRun { len: "✓".len(), font: style.base_font(LineKind::Paragraph), color: style.background, ..TextRun::default() };
        let check = window.text_system().shape_line("✓".into(), size, &[run], None);
        let x = b.origin.x + (b.size.width - check.width()) / 2.0;
        check.paint(point(x, b.origin.y), b.size.height, TextAlign::Left, None, window, cx).ok();
    } else {
        window.paint_quad(quad(b, Corners::all(px(3.)), style.background, px(1.), style.list_marker, BorderStyle::default()));
    }
}
