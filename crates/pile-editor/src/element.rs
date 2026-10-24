//! `EditorElement` (D12): one element that lays out and paints the visible blocks itself, so selection, motion,
//! hit-testing and input share one coordinate space. Prepaint runs the editor's bounded layout loop and gathers
//! what paint draws; paint draws block backgrounds, marks and the selection, text, list gutters and the caret,
//! then registers the mouse, action and input handlers for this frame (`e3/gpui.md` §1, §3, §4).

use std::rc::Rc;

use gpui::{
    App, BorderStyle, Bounds, ContentMask, Corners, CursorStyle, DispatchPhase, Element, ElementId, ElementInputHandler,
    Entity, GlobalElementId, Hitbox, HitboxBehavior, Hsla, InspectorElementId, IntoElement, KeyContext, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Role, ScrollWheelEvent, SharedString, Style,
    TextAlign, TextRun, Window, accesskit, fill, point, px, quad, relative, size,
};
use pile_markdown::Assoc;
use pile_markdown::commands::words::next_grapheme;
use pile_markdown::decoration::LineKind;

use crate::editor::{MarkdownEditor, Placement};
use crate::keymap::CONTEXT;
use crate::layout::{BlockLayout, Gutter, Rect, UnitLayout};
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
    /// The block's top in window coordinates.
    y: f32,
    /// The block's length in bytes.
    len: usize,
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
    caret: Option<Bounds<Pixels>>,
    /// Checkbox hit areas and the document position of each box.
    checkboxes: Vec<(Hitbox, usize, bool)>,
    /// The touch selection's handles and their touch targets (`touch.rs`).
    touch: crate::touch::TouchFrame,
    hitbox: Hitbox,
    focused: bool,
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
            blocks.push(Placed { layout: layout.clone(), y, len: block.len() });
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

        let caret_style = ed.style.caret;
        let mut caret = None;
        let main = state.selection().main();
        if focused && ed.caret_visible && main.is_empty() && caret_style.shape != CaretShape::Hidden {
            let head = main.head();
            let assoc = main.assoc().unwrap_or(Assoc::After);
            if let Some(bar) = ed.caret_rect(head, assoc) {
                let width = match caret_style.shape {
                    CaretShape::Block => {
                        let doc = state.doc();
                        let line = doc.line_at(head);
                        let next = line.from + next_grapheme(&doc.slice_to_string(line.range()), head.min(line.to) - line.from);
                        ed.rects_for_range(head, next).first().map_or(f32::from(ed.style.body_size) / 2.0, Rect::width)
                    }
                    _ => f32::from(caret_style.width),
                };
                let b = placement.to_window(bar);
                caret = Some(Bounds::new(point(window.pixel_snap(b.origin.x), b.origin.y), size(px(width), b.size.height)));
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
        let touch = crate::touch::prepaint(ed, window);
        Frame { placement, style: ed.style.clone(), blocks, marks, selections, underlines, caret, checkboxes, hitbox, focused, touch }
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
                paint_text(placed, &frame.placement, style, window, cx);
            }
            for b in &frame.underlines {
                window.paint_quad(fill(*b, style.text));
            }
            for (hitbox, _, checked) in &frame.checkboxes {
                paint_checkbox(hitbox.bounds, *checked, style, window, cx);
            }
            if let Some(caret) = frame.caret {
                let color = if style.caret.shape == CaretShape::Block { style.caret.color.opacity(0.5) } else { style.caret.color };
                window.paint_quad(fill(caret, color));
            }
            crate::touch::paint(&frame.touch, style.caret.color, window);
        });

        window.set_cursor_style(CursorStyle::IBeam, &frame.hitbox);
        for (hitbox, _, _) in &frame.checkboxes {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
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
        let editor = self.editor.clone();
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) || window.default_prevented() {
                return;
            }
            // The click that activates an inactive window only activates it (macOS's default).
            if e.first_mouse {
                return;
            }
            match e.button {
                MouseButton::Left => {
                    if let Some((_, pos)) = checkboxes.iter().find(|(h, _)| h.is_hovered(window)) {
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
            if phase != DispatchPhase::Bubble || editor.read(cx).mouse.is_none() {
                return;
            }
            // A move with the button up ends the drag (CM6 `input.ts:326`), even outside the editor.
            if e.pressed_button == Some(MouseButton::Left) {
                editor.update(cx, |ed, cx| ed.mouse_drag(e.position, window, cx));
            } else {
                editor.update(cx, |ed, cx| ed.mouse_up(cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left && editor.read(cx).mouse.is_some() {
                editor.update(cx, |ed, cx| ed.mouse_up(cx));
            }
        });
        let editor = self.editor.clone();
        let hitbox = frame.hitbox.clone();
        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                return;
            }
            // Only a scroll that moved stops here, so an outer view can take the overscroll.
            if editor.update(cx, |ed, cx| ed.scroll_wheel(e.delta, cx)) {
                cx.stop_propagation();
            }
        });
    }
}

impl Placed {
    /// The laid-out units that show in the view (a long block keeps the units it laid out before).
    fn units<'a>(&'a self, placement: &Placement) -> impl Iterator<Item = (f32, &'a Rc<UnitLayout>)> + 'a {
        let top = f32::from(placement.bounds.origin.y) - self.y;
        let bottom = f32::from(placement.bounds.bottom()) - self.y;
        let slots = &self.layout.slots;
        self.layout.units_in(top, bottom).filter_map(move |i| slots[i].unit.as_ref().map(|u| (slots[i].top, u)))
    }
}

/// The code card, quote bars and rules behind a block.
fn paint_backgrounds(placed: &Placed, placement: &Placement, style: &EditorStyle, window: &mut Window) {
    let left = placement.column_left;
    let layout = &placed.layout;
    let indent = f32::from(style.indent);
    if let Some(card) = &layout.card {
        let first_code = layout.laid_units().find(|(_, u)| matches!(u.display.style().kind, LineKind::Code { .. }));
        let inset = first_code.map_or(0.0, |(_, u)| u.inset - f32::from(style.code_padding));
        let b = Bounds::from_corners(
            point(px(left + inset), px(placed.y + card.start)),
            point(px(left + placement.column_width), px(placed.y + card.end)),
        );
        window.paint_quad(quad(b, Corners::all(px(4.)), style.code_background, px(0.), style.code_background, BorderStyle::default()));
    }
    for (top, unit) in placed.units(placement) {
        if unit.rows() == 0 {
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

/// A block's laid-out units and their gutters.
fn paint_text(placed: &Placed, placement: &Placement, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let left = placement.column_left;
    for (top, unit) in placed.units(placement) {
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
