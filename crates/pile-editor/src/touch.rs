//! Touch selection (PLAN-editor E4 item 4): a long press selects, grab handles adjust, an edit menu acts.
//!
//! A long press selects the word under the finger and follows the finger while it stays down, a word at a time,
//! as the double-click-and-drag it stands in for; on whitespace or an empty line it places the caret and the sweep
//! carries it. Releasing opens the edit menu, and the selection carries a handle at each end that drags that end
//! (the finger never covers the text it moves: the offset from finger to caret is kept for the whole drag), never
//! collapses the selection, and swaps ends when pulled past the other one. Behaviour as gpui-base's input
//! (`vendor/gpui-base/src/input/base/touch.rs:163-313`), re-expressed over this editor's pointer machinery:
//! the press is a double click (`mouse_down` with word granularity, so the reveal freezes as for a mouse, D10), the
//! sweep and the handle drags are `mouse_drag`s anchored at the end that stays.
//!
//! The touch selection remembers the range it made. As soon as the selection is something else (the caret moved,
//! text was typed, a menu action cut it) the handles and the menu are gone without anyone hiding them
//! (gpui-base's rule, `touch.rs:9-13`). The menu is drawn by the host, as the right-click menu is
//! (`EditorEvent::SecondaryClick`): it reads [`MarkdownEditor::touch_menu`] when it renders and runs
//! [`MarkdownEditor::touch_menu_action`].
//!
//! A tap reaches the editor as a mouse press (GPUI's recognizer synthesizes it, `gpui/window.rs:5853-5859`) with
//! nothing saying it came from a finger, so the editor notes every touch as it starts (GPUI offers each one as a
//! [`TouchDragEvent`] first) and treats a press within a second of one as a touch press: that press asks for the
//! on-screen keyboard (gpui-base's `GlobalState::is_touch_press`, `global_state.rs:62-66`).

use std::time::{Duration, Instant};

use gpui::{
    Bounds, Context, DispatchPhase, Entity, Hitbox, HitboxBehavior, Hsla, LongPressEvent, Modifiers, Pixels, Point,
    TouchDragEvent, TouchPhase, Window, fill, point, px, size,
};
use pile_markdown::commands;
use pile_markdown::Assoc;

use crate::editor::{Granularity, MarkdownEditor, MouseSelection};
use crate::keymap::{Bound, EditCommand};

/// How long after a finger went down a mouse press still counts as that finger's (a double tap takes up to twice
/// the tap interval; gpui-base's value).
const TOUCH_PRESS: Duration = Duration::from_secs(1);

/// One end of a selection, as a touch handle grabs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SelectionEdge {
    /// The end before the first selected character.
    Start,
    /// The end after the last selected character.
    End,
}

/// The grab handle at one end of a touch selection: a bar down the caret line with a knob at its outer end, the
/// start's above and the end's below.
///
/// Copied from gpui-base 0.7.3 `src/touch_selection.rs:138-186` (`TouchHandle`; Copyright longbridge, Apache-2.0,
/// `vendor/gpui-base/Cargo.toml`), because pile-editor depends on GPUI only, not gpui-kit (D18). Changed: nothing
/// but the comments.
pub struct TouchHandle;

impl TouchHandle {
    /// How wide the finger may miss the knob and still take it (Apple's minimum touch target).
    pub const HIT_SIZE: Pixels = px(44.);
    /// The knob's diameter.
    pub const KNOB_SIZE: Pixels = px(10.);
    /// The bar down the caret line.
    pub const BAR_WIDTH: Pixels = px(2.);
    /// Room the knob takes beyond the line, which an edit menu keeps clear.
    pub const EXTENT: Pixels = px(12.);

    /// The touch target, centred on the caret and reaching out past the knob.
    pub fn hit_bounds(edge: SelectionEdge, caret: Bounds<Pixels>) -> Bounds<Pixels> {
        let top = match edge {
            SelectionEdge::Start => caret.top() - Self::EXTENT,
            SelectionEdge::End => caret.top(),
        };
        Bounds::new(point(caret.left() - Self::HIT_SIZE / 2., top), size(Self::HIT_SIZE, caret.size.height + Self::EXTENT))
    }

    /// Paints the handle for `edge` on the caret line box `caret`.
    pub fn paint(edge: SelectionEdge, caret: Bounds<Pixels>, color: Hsla, window: &mut Window) {
        let bar = Bounds::new(point(caret.left() - Self::BAR_WIDTH / 2., caret.top()), size(Self::BAR_WIDTH, caret.size.height));
        let knob_top = match edge {
            SelectionEdge::Start => caret.top() - Self::KNOB_SIZE,
            SelectionEdge::End => caret.bottom(),
        };
        let knob = Bounds::new(point(caret.left() - Self::KNOB_SIZE / 2., knob_top), size(Self::KNOB_SIZE, Self::KNOB_SIZE));
        window.paint_quad(fill(bar, color));
        window.paint_quad(fill(knob, color).corner_radii(Self::KNOB_SIZE / 2.));
    }
}

/// Whether a caret line box shows inside `viewport`: its line overlaps the viewport vertically and its x lies within
/// it. A zero-width box never intersects anything, so this is not `Bounds::intersects`. (gpui-base
/// `touch_selection.rs:193-201`, Apache-2.0.)
fn caret_in_view(caret: Bounds<Pixels>, viewport: Bounds<Pixels>) -> bool {
    caret.bottom() > viewport.top()
        && caret.top() < viewport.bottom()
        && caret.left() >= viewport.left()
        && caret.left() <= viewport.right()
}

/// Maps a finger to the text point a handle drag selects: the knob sits above or below the line, so the offset from
/// the finger to the caret box's centre is taken when the drag begins and kept for the rest of it; the mapped point
/// then picks lines exactly as a pointer does. (gpui-base `touch_selection.rs:203-237`, Apache-2.0.)
#[derive(Clone, Copy, Debug, PartialEq)]
struct EdgeDrag {
    edge: SelectionEdge,
    offset: Point<Pixels>,
}

impl EdgeDrag {
    fn begin(edge: SelectionEdge, caret: Bounds<Pixels>, finger: Point<Pixels>) -> Self {
        EdgeDrag { edge, offset: caret.center() - finger }
    }

    fn text_position(&self, finger: Point<Pixels>) -> Point<Pixels> {
        point(finger.x + self.offset.x, finger.y + self.offset.y)
    }
}

/// The selection a touch gesture made, and what it is doing now. Lives on the editor.
#[derive(Debug, Default)]
pub struct TouchSelection {
    /// The selection the gesture left, `(from, to)`; `None` when no touch selection is live.
    range: Option<(usize, usize)>,
    menu_open: bool,
    drag: Option<EdgeDrag>,
    /// When a finger last went down on this window.
    last_touch: Option<Instant>,
}

/// Where a touch selection's ends are this frame, and what the gesture is doing to them.
///
/// Each end is the caret line box at that end in window coordinates: zero width, one line tall. An end that isn't
/// laid out stands just outside the view on its side, which is all the other end's drag needs to know about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchSelectionSnapshot {
    pub start: Bounds<Pixels>,
    pub end: Bounds<Pixels>,
    pub start_visible: bool,
    pub end_visible: bool,
    pub menu_open: bool,
    pub dragging: Option<SelectionEdge>,
}

impl TouchSelectionSnapshot {
    pub fn edge(&self, edge: SelectionEdge) -> Bounds<Pixels> {
        match edge {
            SelectionEdge::Start => self.start,
            SelectionEdge::End => self.end,
        }
    }

    pub fn is_edge_visible(&self, edge: SelectionEdge) -> bool {
        match edge {
            SelectionEdge::Start => self.start_visible,
            SelectionEdge::End => self.end_visible,
        }
    }

    /// A bare caret: a menu, no handles.
    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// The smallest box holding the ends in view; `None` when the whole selection is scrolled away.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        match (self.start_visible, self.end_visible) {
            (true, true) => Some(self.start.union(&self.end)),
            (true, false) => Some(self.start),
            (false, true) => Some(self.end),
            (false, false) => None,
        }
    }
}

/// The edit menu over a touch selection, for the host to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TouchMenu {
    /// What the menu must not cover: the selection's ends in view and their knobs. The host puts the menu above it,
    /// or below when there's no room.
    pub anchor: Bounds<Pixels>,
    /// Something is selected (Cut needs an editable document too).
    pub has_selection: bool,
    pub editable: bool,
}

/// An edit menu item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchMenuItem {
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl MarkdownEditor {
    /// The live touch selection, laid out for the handles and the edit menu; `None` once the selection is something
    /// else, or before the first frame.
    pub fn touch_selection(&self) -> Option<TouchSelectionSnapshot> {
        let (from, to) = self.touch.range?;
        let selection = self.state().selection();
        let main = selection.main();
        if selection.ranges().len() != 1 || (main.from(), main.to()) != (from, to) {
            return None;
        }
        let viewport = self.view.placement?.bounds;
        let line = self.style.line_height(pile_markdown::decoration::LineKind::Paragraph);
        let caret_box = |pos: usize, assoc: Assoc, stand_in_y: Pixels| match self.bounds_for_offset(pos, assoc) {
            Some(b) => Bounds::new(b.origin, size(px(0.), b.size.height)),
            None => Bounds::new(point(viewport.left(), stand_in_y), size(px(0.), line)),
        };
        // The start is drawn where the next character begins, the end where the last one ends (a wrapped end stays
        // on its row).
        let start = caret_box(from, Assoc::After, viewport.top() - line);
        let end = if from == to { start } else { caret_box(to, Assoc::Before, viewport.bottom()) };
        Some(TouchSelectionSnapshot {
            start,
            end,
            start_visible: caret_in_view(start, viewport),
            end_visible: caret_in_view(end, viewport),
            menu_open: self.touch.menu_open,
            dragging: self.touch.drag.map(|d| d.edge),
        })
    }

    /// The edit menu, while it is open over a live touch selection with an end in view.
    pub fn touch_menu(&self) -> Option<TouchMenu> {
        let snapshot = self.touch_selection().filter(|s| s.menu_open)?;
        let ends = snapshot.bounds()?;
        let anchor = Bounds::from_corners(
            point(ends.left(), ends.top() - TouchHandle::EXTENT),
            point(ends.right(), ends.bottom() + TouchHandle::EXTENT),
        );
        Some(TouchMenu { anchor, has_selection: !snapshot.is_empty(), editable: !self.state().config().read_only })
    }

    /// Runs an edit menu item. Copy closes the menu and keeps the handles; Select All keeps the touch selection, over
    /// everything, with the menu open; Cut and Paste change the selection, which ends the touch selection.
    pub fn touch_menu_action(&mut self, item: TouchMenuItem, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let bound = match item {
            TouchMenuItem::Cut => Bound::Edit(EditCommand::Cut),
            TouchMenuItem::Copy => Bound::Edit(EditCommand::Copy),
            TouchMenuItem::Paste => Bound::Edit(EditCommand::Paste),
            TouchMenuItem::SelectAll => Bound::Pure(commands::select_all),
        };
        let done = self.run_bound(&bound, window, cx);
        match item {
            TouchMenuItem::Copy => self.touch.menu_open = false,
            TouchMenuItem::SelectAll => {
                self.retain_touch_selection();
                self.touch.menu_open = true;
            }
            TouchMenuItem::Cut | TouchMenuItem::Paste => {}
        }
        cx.notify();
        done
    }

    /// Closes the edit menu and keeps the handles (a tap outside it, say).
    pub fn close_touch_menu(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.touch.menu_open) {
            cx.notify();
        }
    }

    fn retain_touch_selection(&mut self) {
        let main = self.state().selection().main();
        self.touch.range = Some((main.from(), main.to()));
    }

    fn dismiss_touch_selection(&mut self, cx: &mut Context<Self>) {
        if self.touch.range.is_some() || self.touch.drag.is_some() {
            let last_touch = self.touch.last_touch;
            self.touch = TouchSelection { last_touch, ..TouchSelection::default() };
            cx.notify();
        }
    }

    /// A finger went down somewhere in the window.
    pub(crate) fn note_touch(&mut self) {
        self.touch.last_touch = Some(Instant::now());
    }

    fn is_touch_press(&self) -> bool {
        self.touch.last_touch.is_some_and(|at| at.elapsed() < TOUCH_PRESS)
    }

    /// A left press at `p`, before the pointer handles it. Returns whether the press was a touch, and so handled
    /// here: a tap inside the touch selection reopens its menu; any other tap is a click (the caret, a double tap's
    /// word, which keeps handles and a menu as a long press's does) that also asks for the on-screen keyboard
    /// (`e4/ime.md` §5.3). A mouse press only drops the touch selection and goes on to `mouse_down`.
    pub(crate) fn touch_press(&mut self, p: Point<Pixels>, click_count: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.is_touch_press() {
            self.dismiss_touch_selection(cx);
            return false;
        }
        if click_count == 1
            && let Some(snapshot) = self.touch_selection()
            && !snapshot.is_empty()
            && let Some((pos, _)) = self.hit(p, window)
            && let Some((from, to)) = self.touch.range
            && from < pos
            && pos < to
        {
            self.touch.menu_open = true;
            cx.notify();
            return true;
        }
        self.dismiss_touch_selection(cx);
        self.mouse_down(p, Modifiers::default(), click_count, window, cx);
        if !self.state().config().read_only {
            window.request_virtual_keyboard();
        }
        if click_count == 2 {
            self.retain_touch_selection();
            self.touch.menu_open = true;
        }
        true
    }

    /// One phase of a long press inside the editor. Returns whether the press was taken (the caller then captures
    /// the gesture, so the moves keep coming and the pan recognizer doesn't scroll instead).
    pub(crate) fn on_long_press(&mut self, event: &LongPressEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match event.phase {
            TouchPhase::Started => {
                self.dismiss_touch_selection(cx);
                // A double click selects the word and freezes the reveal under the finger (D10).
                if !self.mouse_down(event.start_position, Modifiers::default(), 2, window, cx) {
                    return false;
                }
                let main = self.state().selection().main();
                let word = !main.is_empty() && !self.state().slice(main.from(), main.to()).chars().all(char::is_whitespace);
                if !word && let Some(drag) = self.mouse.as_mut() {
                    // Whitespace or an empty line: the press places the caret, and the sweep carries it.
                    drag.granularity = Granularity::Char;
                    let start = drag.start;
                    let caret = self.range_for(start, Granularity::Char);
                    self.select_pointer(caret, cx);
                }
                self.retain_touch_selection();
                cx.notify();
                true
            }
            TouchPhase::Moved => {
                let Some(drag) = self.mouse.clone() else { return false };
                if drag.granularity == Granularity::Char {
                    if let Some(cur) = self.hit(event.position, window) {
                        let caret = self.range_for(cur, Granularity::Char);
                        self.select_pointer(caret, cx);
                    }
                } else {
                    self.mouse_drag(event.position, window, cx);
                }
                self.retain_touch_selection();
                true
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.mouse_up(cx);
                if self.touch.range.is_some() {
                    self.touch.menu_open = true;
                }
                cx.notify();
                true
            }
        }
    }

    /// Starts dragging one end of the touch selection from `finger`. The other end stays; the menu closes until the
    /// drag ends.
    pub fn begin_edge_drag(&mut self, edge: SelectionEdge, finger: Point<Pixels>, cx: &mut Context<Self>) {
        let (Some(snapshot), Some((from, to))) = (self.touch_selection(), self.touch.range) else { return };
        let fixed = match edge {
            SelectionEdge::Start => (to, Assoc::Before),
            SelectionEdge::End => (from, Assoc::After),
        };
        self.mouse = Some(MouseSelection { start: fixed, granularity: Granularity::Char, extend: None });
        self.pointer_frozen = true;
        self.touch.drag = Some(EdgeDrag::begin(edge, snapshot.edge(edge), finger));
        self.touch.menu_open = false;
        cx.notify();
    }

    /// Moves the dragged end to the text under `finger`. A handle never collapses the selection: at the other end it
    /// stops, and the finger has to pass that end to swap the two. The view scrolls when the finger nears its edge,
    /// as a mouse drag's does.
    pub fn update_edge_drag(&mut self, finger: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(drag), Some(fixed)) = (self.touch.drag, self.mouse.as_ref().map(|m| m.start.0)) else { return };
        let target = drag.text_position(finger);
        match self.hit(target, window) {
            Some((pos, _)) if pos != fixed => {}
            _ => return,
        }
        self.mouse_drag(target, window, cx);
        let main = self.state().selection().main();
        if main.is_empty() {
            return;
        }
        if let Some(drag) = self.touch.drag.as_mut() {
            drag.edge = if main.head() < main.anchor() { SelectionEdge::Start } else { SelectionEdge::End };
        }
        self.retain_touch_selection();
        cx.notify();
    }

    /// Ends the handle drag and reopens the edit menu; the reveal unfreezes after the usual tail.
    pub fn end_edge_drag(&mut self, cx: &mut Context<Self>) {
        if self.touch.drag.take().is_none() {
            return;
        }
        self.mouse_up(cx);
        self.touch.menu_open = true;
        cx.notify();
    }
}

/// What prepaint hands paint for the touch selection: the handles in view and their touch targets.
#[derive(Default)]
pub struct TouchFrame {
    handles: Vec<(SelectionEdge, Bounds<Pixels>, Hitbox)>,
}

/// Lays out the handles of the live touch selection (none for a bare caret) and inserts their touch targets above
/// the text's hitbox.
pub(crate) fn prepaint(editor: &MarkdownEditor, window: &mut Window) -> TouchFrame {
    let Some(snapshot) = editor.touch_selection().filter(|s| !s.is_empty()) else { return TouchFrame::default() };
    let handles = [SelectionEdge::Start, SelectionEdge::End]
        .into_iter()
        .filter(|&edge| snapshot.is_edge_visible(edge))
        .map(|edge| {
            let caret = snapshot.edge(edge);
            (edge, caret, window.insert_hitbox(TouchHandle::hit_bounds(edge, caret), HitboxBehavior::Normal))
        })
        .collect();
    TouchFrame { handles }
}

/// Paints the handles, in the caret's colour.
pub(crate) fn paint(frame: &TouchFrame, color: Hsla, window: &mut Window) {
    for (edge, caret, _) in &frame.handles {
        TouchHandle::paint(*edge, *caret, color, window);
    }
}

/// Registers this frame's touch listeners: every touch noted as it starts, the long press, and handle drags.
pub(crate) fn register(editor: &Entity<MarkdownEditor>, frame: &TouchFrame, hitbox: &Hitbox, window: &mut Window) {
    let handles: Vec<(SelectionEdge, Hitbox)> = frame.handles.iter().map(|(e, _, h)| (*e, h.clone())).collect();
    let ed = editor.clone();
    window.on_mouse_event(move |e: &TouchDragEvent, phase, window, cx| {
        // GPUI offers every touch as a drag before it becomes a tap, a long press or a pan.
        if phase == DispatchPhase::Capture {
            if e.phase == TouchPhase::Started {
                ed.update(cx, |ed, _| ed.note_touch());
            }
            return;
        }
        match e.phase {
            TouchPhase::Started => {
                if window.default_prevented() {
                    return;
                }
                let Some(edge) = handles.iter().find(|(_, h)| h.is_hovered(window)).map(|(edge, _)| *edge) else { return };
                ed.update(cx, |ed, cx| ed.begin_edge_drag(edge, e.start_position, cx));
            }
            _ if ed.read(cx).touch.drag.is_none() => return,
            TouchPhase::Moved => ed.update(cx, |ed, cx| ed.update_edge_drag(e.position, window, cx)),
            TouchPhase::Ended | TouchPhase::Cancelled => ed.update(cx, |ed, cx| ed.end_edge_drag(cx)),
        }
        // Claimed: the drag is the handle's, not a pan.
        window.prevent_default();
        cx.stop_propagation();
    });
    let ed = editor.clone();
    let hitbox = hitbox.clone();
    window.on_mouse_event(move |e: &LongPressEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
            return;
        }
        if e.phase == TouchPhase::Started {
            if window.default_prevented() || !hitbox.is_hovered(window) {
                return;
            }
            if !ed.update(cx, |ed, cx| ed.on_long_press(e, window, cx)) {
                return;
            }
            window.capture_long_press(&ed);
        } else if window.has_long_press_capture(&ed) {
            ed.update(cx, |ed, cx| ed.on_long_press(e, window, cx));
        } else {
            return;
        }
        window.prevent_default();
        cx.stop_propagation();
    });
}

#[cfg(all(test, target_os = "macos"))]
mod tests;
