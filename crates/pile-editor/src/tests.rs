//! Headless flows through the real keymap, the real text system and the element (D20 "Element"): typing,
//! structure keys, motion, selection by keys and mouse, scrolling, and what gets painted.

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AppContext, AssetSource, Background, Bounds, Entity, Focusable, HeadlessAppContext, InputEvent,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, SharedString, Window, point, px, size,
};
use pile_markdown::{Assoc, ChangeSet, Config, Edit, Origin, SelRange, Selection, Text};

use gpui::EntityInputHandler;

use crate::editor::MarkdownEditor;
use crate::style::EditorStyle;

struct NoAssets;

impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// A window holding one editor over the real text system, driven by events as a person would.
struct Harness {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    editor: Entity<MarkdownEditor>,
}

fn render(window: &mut Window, cx: &mut App) {
    window.refresh();
    window.draw(cx).clear(cx);
}

impl Harness {
    fn new(text: &str, width: f32, height: f32) -> Harness {
        Harness::with_style(text, width, height, EditorStyle { max_width: None, ..EditorStyle::default() })
    }

    fn with_style(text: &str, width: f32, height: f32, style: EditorStyle) -> Harness {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            || Ok(None),
        );
        cx.update(|cx| cx.bind_keys(crate::keymap::key_bindings()));
        let mut editor = None;
        let handle = cx
            .open_window(size(px(width), px(height)), |window, cx| {
                let e = cx.new(|cx| MarkdownEditor::new(Text::from(text), Arc::new(Config::default()), style, window, cx));
                editor = Some(e.clone());
                e
            })
            .unwrap();
        let editor = editor.unwrap();
        let window = handle.into();
        let mut h = Harness { cx, window, editor };
        h.with_window(|ed, window, cx| {
            let focus = ed.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        });
        h.frame();
        h
    }

    fn with_window<R>(&mut self, f: impl FnOnce(&Entity<MarkdownEditor>, &mut Window, &mut App) -> R) -> R {
        let editor = self.editor.clone();
        self.cx.update_window(self.window, |_, window, cx| f(&editor, window, cx)).unwrap()
    }

    fn frame(&mut self) {
        self.with_window(|_, window, cx| render(window, cx));
        self.cx.run_until_parked();
    }

    fn read<R>(&mut self, f: impl FnOnce(&MarkdownEditor) -> R) -> R {
        let editor = self.editor.clone();
        self.cx.update(|cx| f(editor.read(cx)))
    }

    fn update(&mut self, f: impl FnOnce(&mut MarkdownEditor, &mut gpui::Context<MarkdownEditor>)) {
        let editor = self.editor.clone();
        self.cx.update(|cx| editor.update(cx, f));
        self.frame();
    }

    /// Presses space-separated keys, each followed by a frame.
    fn press(&mut self, keys: &str) {
        for key in keys.split(' ') {
            self.with_window(|_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap().with_simulated_ime(), cx);
                render(window, cx);
            });
        }
        self.cx.run_until_parked();
    }

    fn input(&mut self, text: &str) {
        for c in text.chars() {
            self.with_window(|_, window, cx| {
                let mut key = Keystroke::parse(&c.to_string()).unwrap();
                key.key_char = Some(c.to_string());
                window.dispatch_keystroke(key, cx);
                render(window, cx);
            });
        }
        self.cx.run_until_parked();
    }

    fn event(&mut self, event: impl InputEvent) {
        let input = event.to_platform_input();
        self.with_window(|_, window, cx| {
            window.dispatch_event(input, cx);
            render(window, cx);
        });
        self.cx.run_until_parked();
    }

    fn down(&mut self, p: Point<Pixels>, click_count: usize, modifiers: Modifiers) {
        self.event(MouseMoveEvent { position: p, pressed_button: None, modifiers });
        self.event(MouseDownEvent { button: MouseButton::Left, position: p, modifiers, click_count, first_mouse: false });
    }

    fn drag_to(&mut self, p: Point<Pixels>) {
        self.event(MouseMoveEvent { position: p, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() });
    }

    fn up(&mut self, p: Point<Pixels>, click_count: usize) {
        self.event(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count });
    }

    fn click(&mut self, p: Point<Pixels>, count: usize) {
        for n in 1..=count {
            self.down(p, n, Modifiers::default());
            self.up(p, n);
        }
    }

    fn wheel(&mut self, dy: f32) {
        let center = self.read(|ed| ed.bounds().unwrap().center());
        self.event(ScrollWheelEvent { position: center, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), ..Default::default() });
    }

    fn text(&mut self) -> String {
        self.read(|ed| ed.text().to_string())
    }

    fn main(&mut self) -> SelRange {
        self.read(|ed| ed.selection().main())
    }

    fn head(&mut self) -> usize {
        self.main().head()
    }

    fn select(&mut self, selection: Selection) {
        self.update(|ed, cx| ed.set_selection(selection, false, cx));
    }

    /// The caret's window box at `pos`.
    fn caret(&mut self, pos: usize, assoc: Assoc) -> Bounds<Pixels> {
        self.read(|ed| ed.bounds_for_offset(pos, assoc)).unwrap_or_else(|| panic!("no geometry at {pos}"))
    }

    /// The main caret's window box, on its own side.
    fn caret_now(&mut self) -> Bounds<Pixels> {
        let main = self.main();
        self.caret(main.head(), main.assoc().unwrap_or(Assoc::After))
    }

    /// A point just inside the character after `pos`.
    fn point_at(&mut self, pos: usize) -> Point<Pixels> {
        let b = self.caret(pos, Assoc::After);
        point(b.origin.x + px(1.), b.center().y)
    }

    fn quads_with(&mut self, color: gpui::Hsla) -> Vec<Bounds<f32>> {
        self.with_window(|_, window, _| {
            let scale = window.scale_factor();
            let background: Background = color.into();
            window
                .painted_quads()
                .into_iter()
                .filter(|q| q.background == background)
                .map(|q| Bounds {
                    origin: point(q.bounds.origin.x.as_f32() / scale, q.bounds.origin.y.as_f32() / scale),
                    size: size(q.bounds.size.width.as_f32() / scale, q.bounds.size.height.as_f32() / scale),
                })
                .collect()
        })
    }
}

fn caret_x(b: Bounds<Pixels>) -> f32 {
    f32::from(b.origin.x)
}

fn caret_y(b: Bounds<Pixels>) -> f32 {
    f32::from(b.center().y)
}

// --- Typing and structure. ---

#[test]
fn typing_inserts_at_the_caret_and_pairs_brackets() {
    let mut h = Harness::new("", 600., 400.);
    h.input("Hello (world");
    assert_eq!(h.text(), "Hello (world)");
    assert_eq!(h.head(), "Hello (world".len());
    h.input(")");
    assert_eq!(h.text(), "Hello (world)", "a typed closer steps over the paired one");
    assert_eq!(h.head(), h.text().len());
}

#[test]
fn enter_continues_a_list_and_backspace_takes_the_bullet_away() {
    let mut h = Harness::new("- item", 600., 400.);
    h.press("cmd-down enter");
    assert_eq!(h.text(), "- item\n- ");
    assert_eq!(h.head(), 9);
    h.input("next");
    assert_eq!(h.text(), "- item\n- next");
    h.press("ctrl-a backspace");
    assert_eq!(h.text(), "- item\n\nnext", "Typora: backspace at an item's start lifts it out of the list");
    h.press("cmd-down enter");
    assert_eq!(h.text(), "- item\n\nnext\n\n", "Enter at a paragraph's end starts a new paragraph");
    assert_eq!(h.head(), h.text().len());
}

#[test]
fn undo_and_redo_go_through_the_keymap() {
    let mut h = Harness::new("", 600., 400.);
    h.input("words");
    h.press("cmd-z");
    assert_eq!(h.text(), "");
    h.press("cmd-shift-z");
    assert_eq!(h.text(), "words");
}

// --- Motion. ---

#[test]
fn character_and_word_motion() {
    let mut h = Harness::new("one **two** three", 600., 400.);
    h.press("right right right right");
    assert_eq!(h.head(), 4);
    h.press("alt-right");
    assert_eq!(h.head(), 9, "the end of `two`, before the closing markers");
    h.press("alt-right");
    assert_eq!(h.head(), 17);
    h.press("alt-left alt-left");
    assert_eq!(h.head(), 6);
}

#[test]
fn vertical_motion_keeps_its_x_across_headings_lists_and_quotes() {
    let doc = "# Heading words here\n\nA paragraph line of plain text\n\n- a list item with several words\n\n> a quote with a few words in it\n";
    let mut h = Harness::new(doc, 700., 600.);
    let start = doc.find("words").unwrap();
    h.select(Selection::cursor(start));
    let goal = caret_x(h.caret(start, Assoc::After));
    let targets = ["A paragraph", "a list item", "a quote"];
    let mut seen = Vec::new();
    for _ in 0..8 {
        h.press("down");
        let head = h.head();
        let line_start = doc[..head].rfind('\n').map_or(0, |i| i + 1);
        let line = &doc[line_start..doc[head..].find('\n').map_or(doc.len(), |i| head + i)];
        if let Some(t) = targets.iter().find(|t| line.contains(**t)) {
            let x = caret_x(h.caret_now());
            assert!((x - goal).abs() < 12.0, "{t}: x {x} vs goal {goal}");
            assert!(h.main().goal_x().is_some(), "the goal is kept");
            if !seen.contains(t) {
                seen.push(*t);
            }
        }
    }
    assert_eq!(seen, targets, "every block was visited on the way down");
    h.press("up up up up up up up up up up");
    assert!(h.head() < doc.find('\n').unwrap(), "back in the heading");
}

#[test]
fn visual_line_ends_follow_the_wrapped_rows() {
    let doc = "This paragraph is long enough that it wraps onto several rows in a narrow column of text.";
    let mut h = Harness::new(doc, 360., 400.);
    let first_row = caret_y(h.caret(0, Assoc::After));
    h.press("cmd-right");
    let end_of_row = h.head();
    assert!(end_of_row > 0 && end_of_row < doc.len(), "{end_of_row}");
    assert_eq!(h.main().assoc(), Some(Assoc::Before));
    assert_eq!(caret_y(h.caret(end_of_row, Assoc::Before)), first_row, "⌘→ stays on the first row");
    h.press("right");
    let second_row = caret_y(h.caret_now());
    assert!(second_row > first_row, "the next character is on the second row");
    h.press("cmd-left");
    assert_eq!(h.head(), end_of_row, "⌘← goes to the second row's start, the same offset");
    assert_eq!(h.main().assoc(), Some(Assoc::After));
    assert_eq!(caret_y(h.caret_now()), second_row);
    h.press("ctrl-e");
    assert_eq!(h.head(), doc.len(), "⌃E is the paragraph's end, not the row's");
}

#[test]
fn caret_at_a_wrap_point_follows_its_side() {
    let doc = "Words that wrap around in a narrow column so that there is a wrap point to test.";
    let mut h = Harness::new(doc, 300., 400.);
    h.press("cmd-right");
    let wrap = h.head();
    let before = h.caret(wrap, Assoc::Before);
    let after = h.caret(wrap, Assoc::After);
    assert!(caret_y(after) > caret_y(before), "After is on the next row");
    assert!(caret_x(after) < caret_x(before), "After is at the next row's start");
}

// --- Selection. ---

#[test]
fn shift_motion_extends_from_the_anchor() {
    let mut h = Harness::new("first line\nsecond line\n", 600., 400.);
    h.press("shift-right shift-right shift-down");
    let main = h.main();
    assert_eq!(main.anchor(), 0);
    assert!(main.head() > 11, "the head went to the second line: {}", main.head());
    h.press("shift-up");
    assert_eq!(h.main().head(), 2);
}

#[test]
fn double_click_selects_a_word_and_triple_click_the_line() {
    let doc = "alpha beta gamma\nnext line";
    let mut h = Harness::new(doc, 600., 400.);
    let p = h.point_at(7);
    h.click(p, 2);
    let main = h.main();
    assert_eq!((main.from(), main.to()), (6, 10));
    h.click(p, 3);
    let main = h.main();
    assert_eq!((main.from(), main.to()), (0, 17), "the line with its break");
}

#[test]
fn shift_click_extends_and_drag_after_double_click_extends_by_words() {
    let doc = "alpha beta gamma delta";
    let mut h = Harness::new(doc, 600., 400.);
    let a = h.point_at(1);
    h.click(a, 1);
    let b = h.point_at(13);
    h.down(b, 1, Modifiers { shift: true, ..Modifiers::default() });
    h.up(b, 1);
    assert_eq!((h.main().anchor(), h.main().head()), (1, 13));
    let beta = h.point_at(7);
    h.down(beta, 1, Modifiers::default());
    h.up(beta, 1);
    h.down(beta, 2, Modifiers::default());
    let delta = h.point_at(18);
    h.drag_to(delta);
    h.up(delta, 2);
    let main = h.main();
    assert_eq!((main.anchor(), main.head()), (6, 22), "from beta's start to delta's end");
}

#[test]
fn drag_below_the_view_autoscrolls_and_extends_across_blocks() {
    let doc: String = (0..200).map(|i| format!("Paragraph {i} with some words.\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 500.);
    let p = h.point_at(2);
    h.down(p, 1, Modifiers::default());
    let below = point(px(200.), px(560.));
    for _ in 0..40 {
        h.drag_to(below);
    }
    h.up(below, 1);
    let scrolled = h.read(|ed| ed.scroll_top());
    assert!(scrolled > 100.0, "scrolled {scrolled}");
    let main = h.main();
    assert_eq!(main.anchor(), 2);
    let visible_before = doc.find("Paragraph 12 ").unwrap();
    assert!(main.head() > visible_before, "the head went past the first screen: {}", main.head());
}

#[test]
fn mouse_selection_never_autoscrolls_but_motion_does() {
    let doc: String = (0..100).map(|i| format!("Line {i}\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    let p = point(px(100.), px(390.));
    h.click(p, 1);
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0);
    h.press("cmd-down");
    assert!(h.read(|ed| ed.scroll_top()) > 0.0, "⌘↓ scrolls to the caret");
    let caret = h.caret_now();
    let bounds = h.read(|ed| ed.bounds().unwrap());
    assert!(bounds.contains(&caret.center()), "the caret is on screen");
}

#[test]
fn pointer_down_freezes_the_reveal_until_100ms_after_release() {
    let doc = "plain **bold** text";
    let mut h = Harness::new(doc, 600., 400.);
    let p = h.point_at(9);
    h.down(p, 1, Modifiers::default());
    assert_eq!(h.head(), 9);
    assert!(h.read(|ed| ed.reveal.spans().is_empty()), "frozen while down");
    h.up(p, 1);
    h.cx.advance_clock(Duration::from_millis(99));
    h.frame();
    assert!(h.read(|ed| ed.reveal.spans().is_empty()), "still frozen in the tail");
    h.cx.advance_clock(Duration::from_millis(2));
    h.frame();
    assert_eq!(h.read(|ed| ed.reveal.spans().to_vec()), vec![6..14]);
}

#[test]
fn clicking_a_checkbox_toggles_it_without_moving_the_caret() {
    let doc = "- [ ] a task\n";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(12));
    let checkbox = h.with_window(|_, window, _| {
        window.painted_quads().into_iter().find(|q| q.border_widths.left.as_f32() > 0.0).map(|q| q.bounds)
    });
    let b = checkbox.expect("an outlined box is painted");
    let scale = h.with_window(|_, window, _| window.scale_factor());
    let center = point(px((b.origin.x + b.size.width / 2.0).as_f32() / scale), px((b.origin.y + b.size.height / 2.0).as_f32() / scale));
    h.click(center, 1);
    assert_eq!(h.text(), "- [x] a task\n");
    assert_eq!(h.head(), 12);
}

// --- Scrolling. ---

#[test]
fn an_edit_above_the_view_keeps_the_visible_text_in_place() {
    let doc: String = (0..300).map(|i| format!("Paragraph number {i} has a few words in it.\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 500.);
    h.wheel(-3000.);
    assert!(h.read(|ed| ed.scroll_top()) > 2900.0);
    let visible = h.read(|ed| ed.visible_range());
    let target = visible.start + doc[visible.start..].find("Paragraph number").unwrap() + 40;
    let before = h.caret(target, Assoc::After);
    let inserted = "A new line\n\n".repeat(20);
    let changes = ChangeSet::of([Edit::insert(0, inserted.as_str())], doc.len());
    h.update(|ed, cx| ed.apply_external(changes, Origin::external(), cx));
    let after = h.caret(target + inserted.len(), Assoc::After);
    assert!((caret_y(after) - caret_y(before)).abs() < 1.0, "{before:?} → {after:?}");
}

#[test]
fn wheel_scrolls_by_pixels_and_stops_at_the_top() {
    let doc: String = (0..100).map(|i| format!("Line {i}\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    h.wheel(-250.);
    assert!((h.read(|ed| ed.scroll_top()) - 250.0).abs() < 0.5);
    h.wheel(1000.);
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0);
}

#[test]
fn the_caret_has_geometry_when_its_block_is_off_screen() {
    let doc: String = (0..200).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    h.press("cmd-down");
    h.wheel(100_000.);
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0);
    let caret = h.caret(doc.len(), Assoc::Before);
    assert!(f32::from(caret.origin.y) > 400.0, "below the view, and laid out");
}

// --- Painting. ---

#[test]
fn a_selection_across_blocks_paints_each_rows_text() {
    let doc = "First paragraph here.\n\n## A heading\n\nLast paragraph here.";
    let mut h = Harness::new(doc, 600., 400.);
    let from = doc.find("paragraph").unwrap();
    let to = doc.rfind("paragraph").unwrap();
    h.select(Selection::single(SelRange::range(from, to)));
    let color = h.read(|ed| ed.style.selection);
    let quads = h.quads_with(color);
    let start = h.caret(from, Assoc::After);
    let end = h.caret(to, Assoc::Before);
    let heading = h.caret(doc.find("A heading").unwrap(), Assoc::After);
    let covers_y = |y: f32| quads.iter().any(|q| q.origin.y <= y && y <= q.origin.y + q.size.height);
    assert!(covers_y(caret_y(start)) && covers_y(caret_y(heading)) && covers_y(caret_y(end)), "{quads:?}");
    let first = quads.iter().min_by(|a, b| a.origin.y.total_cmp(&b.origin.y)).unwrap();
    assert!((first.origin.x - caret_x(start)).abs() < 1.0, "the top piece starts at the selection's start");
    let last = quads.iter().max_by(|a, b| a.origin.y.total_cmp(&b.origin.y)).unwrap();
    assert!((last.origin.x + last.size.width - caret_x(end)).abs() < 1.0, "the bottom piece ends at its end");
    // Typora's look: rows hug their text, so nothing reaches the column's right edge.
    let right = h.read(|ed| ed.bounds().unwrap().right());
    assert!(quads.iter().all(|q| q.origin.x + q.size.width < f32::from(right) - 100.0), "{quads:?}");
}

#[test]
fn the_caret_is_painted_full_height_at_its_x() {
    let mut h = Harness::new("# Title\n\nbody text", 600., 400.);
    h.select(Selection::cursor(4));
    let color = h.read(|ed| ed.style.caret.color);
    let carets = h.quads_with(color);
    assert_eq!(carets.len(), 1);
    let expected = h.caret(4, Assoc::After);
    assert!((carets[0].origin.x - caret_x(expected)).abs() < 1.0);
    let body = h.read(|ed| f32::from(ed.style.body_size));
    assert!(carets[0].size.height > body * 1.5, "a heading's caret is as tall as its glyphs: {}", carets[0].size.height);
}

#[test]
fn a_caret_move_inside_one_block_relayouts_only_that_block() {
    let doc = "First **bold** paragraph.\n\nSecond paragraph, untouched.";
    let mut h = Harness::new(doc, 600., 400.);
    let before = h.read(|ed| ed.shaped_units());
    h.select(Selection::cursor(9));
    let after = h.read(|ed| ed.shaped_units());
    assert_eq!(after - before, 1, "only the unit whose markers revealed was shaped again");
}

// --- Hit-testing and layout fix-ups (`e3/gpui.md` §2 pitfalls). ---

#[test]
fn a_click_below_the_last_row_lands_at_the_paragraphs_end() {
    let doc = "A paragraph that wraps onto more than one row in this narrow window.\n\nNext.";
    let mut h = Harness::new(doc, 300., 400.);
    let end = doc.find("\n\n").unwrap();
    let last_row = h.caret(end, Assoc::Before);
    // Just below the paragraph's last row: GPUI alone would answer the row's start (`Err(0)`).
    let below = point(px(40.), last_row.bottom() + px(2.));
    h.click(below, 1);
    assert!(h.head() >= end, "{} < {end}", h.head());
}

#[test]
fn a_click_past_a_rows_end_stays_on_that_row() {
    let doc = "Words that wrap around in a narrow column so that there is a wrap point here.";
    let mut h = Harness::new(doc, 300., 400.);
    let first_row = caret_y(h.caret(0, Assoc::After));
    h.click(point(px(290.), px(first_row)), 1);
    assert_eq!(h.main().assoc(), Some(Assoc::Before));
    assert_eq!(caret_y(h.caret_now()), first_row, "the caret is at the first row's end, not the second's start");
}

#[test]
fn a_click_on_a_hidden_marker_lands_outside_it_and_never_mid_cluster() {
    let doc = "plain **bold** e\u{301}e\u{301}";
    let mut h = Harness::new(doc, 600., 400.);
    // The bullet-free paragraph: a click left of `bold`'s first glyph lands before or after the hidden `**`.
    let p = h.point_at(8);
    h.click(point(p.x - px(2.), p.y), 1);
    let head = h.head();
    assert!(head == 6 || head == 8, "{head}");
    let accent = doc.find('\u{301}').unwrap();
    let p = h.point_at(accent - 1);
    for dx in [0.0, 2.0, 4.0, 6.0, 8.0] {
        h.click(point(p.x + px(dx), p.y), 1);
        assert!(doc.is_char_boundary(h.head()) && h.head() != accent, "never inside é: {}", h.head());
    }
}

#[test]
fn an_empty_document_has_a_caret_one_line_high() {
    let mut h = Harness::new("", 600., 400.);
    let caret = h.caret(0, Assoc::After);
    let line = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    assert!(f32::from(caret.size.height) > 0.0 && f32::from(caret.size.height) <= line);
}

#[test]
fn bounds_for_a_range_is_the_union_of_its_rows() {
    let doc = "Words that wrap around in a narrow column so that there is a wrap point here.";
    let mut h = Harness::new(doc, 300., 400.);
    let one_row = h.read(|ed| ed.bounds_for_range(0..5)).unwrap();
    let all = h.read(|ed| ed.bounds_for_range(0..doc.len())).unwrap();
    assert!(all.size.height > one_row.size.height * 1.5, "{one_row:?} vs {all:?}");
    assert!(all.size.width > one_row.size.width);
}

// --- Caret blink (`e3/interaction.md` §2.3). ---

#[test]
fn a_steady_caret_never_schedules_a_repaint() {
    let mut h = Harness::new("text", 600., 400.);
    assert!(!h.read(|ed| ed.is_blinking()));
    h.cx.advance_clock(Duration::from_secs(5));
    h.frame();
    assert!(h.read(|ed| ed.caret_visible));
}

#[test]
fn a_blinking_caret_follows_the_system_timing_and_typing_shows_it() {
    let mut style = EditorStyle { max_width: None, ..EditorStyle::default() };
    style.caret.blink = Some(crate::style::Blink::default());
    let mut h = Harness::with_style("text", 600., 400., style);
    h.press("right");
    assert!(h.read(|ed| ed.caret_visible));
    h.cx.advance_clock(Duration::from_millis(660));
    h.frame();
    assert!(!h.read(|ed| ed.caret_visible), "off after 650 ms");
    h.cx.advance_clock(Duration::from_millis(350));
    h.frame();
    assert!(h.read(|ed| ed.caret_visible), "on again 350 ms later");
    h.cx.advance_clock(Duration::from_millis(660));
    h.frame();
    h.input("x");
    assert!(h.read(|ed| ed.caret_visible), "typing shows the caret");
}

// --- Host API. ---

#[test]
fn changed_events_carry_the_changes_and_external_edits_never_join_undo() {
    let mut h = Harness::new("", 600., 400.);
    let events = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = events.clone();
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &crate::EditorEvent, _| {
            if let crate::EditorEvent::Changed { origin, version, .. } = e {
                sink.borrow_mut().push((origin.remote, *version));
            }
        })
        .detach()
    });
    h.input("ab");
    let len = h.text().len();
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(len, "!")], len), Origin::external(), cx));
    assert_eq!(*events.borrow(), vec![(false, 1), (false, 2), (true, 3)]);
    assert_eq!(h.head(), 2, "an external insertion at the caret doesn't move it");
    h.press("cmd-z");
    assert_eq!(h.text(), "!", "undo takes back the typing, not the external edit");
}

#[test]
fn host_marks_map_through_edits_and_are_painted() {
    let mut h = Harness::new("mark this word", 600., 400.);
    let color = gpui::hsla(0.1, 0.8, 0.5, 0.3);
    let marks = pile_markdown::rangeset::RangeSet::of(vec![pile_markdown::rangeset::Entry { from: 10, to: 14, value: crate::HostMark { color } }]);
    h.update(|ed, cx| ed.set_host_marks(marks, cx));
    h.select(Selection::cursor(0));
    h.input("A ");
    assert_eq!(h.read(|ed| ed.host_marks().entries()[0].from), 12);
    let painted = h.quads_with(color);
    assert_eq!(painted.len(), 1);
    let word = h.caret(12, Assoc::After);
    assert!((painted[0].origin.x - caret_x(word)).abs() < 1.0);
}

#[test]
fn cmd_click_on_a_link_reports_it_without_moving_the_caret() {
    let doc = "see [the site](https://example.com) here";
    let mut h = Harness::new(doc, 600., 400.);
    let links = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = links.clone();
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &crate::EditorEvent, _| {
            if let crate::EditorEvent::LinkClicked { url, new_window } = e {
                sink.borrow_mut().push((url.clone(), *new_window));
            }
        })
        .detach()
    });
    let p = h.point_at(doc.find("site").unwrap());
    let cmd = Modifiers { platform: true, ..Modifiers::default() };
    h.down(p, 1, cmd);
    h.up(p, 1);
    assert_eq!(*links.borrow(), vec![("https://example.com".to_string(), false)]);
    assert_eq!(h.head(), 0);
}

// --- Paragraphs flow across soft breaks (D11). ---

#[test]
fn a_paragraphs_source_lines_flow_as_one_and_hard_breaks_keep_rows() {
    let doc = "one\ntwo\nthree\n\nfour  \nfive\n";
    let mut h = Harness::new(doc, 600., 400.);
    let row = caret_y(h.caret(0, Assoc::After));
    assert_eq!(caret_y(h.caret(4, Assoc::After)), row, "`two` follows `one` on its row");
    assert!(caret_x(h.caret(4, Assoc::After)) > caret_x(h.caret(3, Assoc::Before)), "after the soft break's space");
    h.press("cmd-right");
    assert_eq!(h.head(), 13, "⌘→ goes to the visual row's end, past the soft breaks");
    let four = doc.find("four").unwrap();
    let five = doc.find("five").unwrap();
    assert!(caret_y(h.caret(five, Assoc::After)) > caret_y(h.caret(four, Assoc::After)), "a hard break keeps its row");
}

#[test]
fn clicking_and_moving_through_a_joined_paragraph() {
    let doc = "alpha\nbeta\ngamma";
    let mut h = Harness::new(doc, 600., 400.);
    let p = h.point_at(doc.find("beta").unwrap() + 1);
    h.click(p, 1);
    assert_eq!(h.head(), 7, "a click lands in the second source line");
    h.press("right right right right");
    assert_eq!(h.head(), 11, "→ crosses the soft break as one step");
    h.press("left");
    assert_eq!(h.head(), 10);
}

// --- Review findings. ---

#[test]
fn paste_falls_back_to_text_and_is_its_own_undo_step() {
    let mut h = Harness::new("", 600., 400.);
    h.input("ab");
    h.cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted words".into())));
    h.press("cmd-v");
    assert_eq!(h.text(), "abpasted words");
    h.press("cmd-z");
    assert_eq!(h.text(), "ab", "the paste is its own step");
    h.cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("https://example.com".into())));
    h.press("cmd-shift-v");
    assert_eq!(h.text(), "abhttps://example.com", "⇧⌘V pastes a URL as it is");
}

#[test]
fn a_read_only_document_takes_no_text_from_an_input_method() {
    let mut h = Harness::new("keep", 600., 400.);
    h.update(|ed, cx| ed.set_config(Arc::new(Config { read_only: true, ..Config::default() }), cx));
    let editor = h.editor.clone();
    h.with_window(|_, window, cx| {
        editor.update(cx, |ed, cx| {
            ed.replace_text_in_range(Some(0..2), "xx", window, cx);
            ed.replace_and_mark_text_in_range(Some(0..2), "yy", None, window, cx);
        })
    });
    assert_eq!(h.text(), "keep");
}

fn ime(h: &mut Harness, f: impl FnOnce(&mut MarkdownEditor, &mut Window, &mut gpui::Context<MarkdownEditor>)) {
    let editor = h.editor.clone();
    h.with_window(|_, window, cx| editor.update(cx, |ed, cx| f(ed, window, cx)));
    h.frame();
}

#[test]
fn a_composition_is_one_undo_step_apart_from_the_typing_before() {
    let mut h = Harness::new("", 600., 400.);
    h.input("ab");
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "k", None, w, cx));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "か", None, w, cx));
    assert_eq!(h.read(|ed| ed.marked_range()), Some(2..5));
    ime(&mut h, |ed, w, cx| ed.replace_text_in_range(None, "書", w, cx));
    assert_eq!(h.text(), "ab書");
    assert_eq!(h.read(|ed| ed.marked_range()), None);
    h.press("cmd-z");
    assert_eq!(h.text(), "ab", "undo takes back the composition only");
    h.press("cmd-z");
    assert_eq!(h.text(), "");
}

#[test]
fn cancelling_a_composition_puts_back_what_it_replaced() {
    let mut h = Harness::new("one abc two", 600., 400.);
    h.select(Selection::single(SelRange::range(4, 7)));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "x", None, w, cx));
    assert_eq!(h.text(), "one x two");
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "", None, w, cx));
    assert_eq!(h.text(), "one abc two");
    assert_eq!((h.main().anchor(), h.main().head()), (4, 7), "the selection is back too");
    assert!(h.read(|ed| ed.state().history().undo_depth()) == 0, "and nothing to undo");
}

#[test]
fn the_input_methods_selection_inside_its_text_is_installed() {
    let mut h = Harness::new("", 600., 400.);
    // "日本語" with "本" selected: UTF-16 1..2, bytes 3..6.
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "日本語", Some(1..2), w, cx));
    let main = h.main();
    assert_eq!((main.from(), main.to()), (3, 6));
}

#[test]
fn selecting_over_a_rule_paints_the_rule() {
    let doc = "above\n\n---\n\nbelow";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::single(SelRange::range(0, doc.len())));
    let color = h.read(|ed| ed.style.selection);
    let quads = h.quads_with(color);
    let above = caret_y(h.caret(0, Assoc::After));
    let below = caret_y(h.caret(doc.len(), Assoc::Before));
    assert!(
        quads.iter().any(|q| q.origin.y > above + 1.0 && q.origin.y + q.size.height < below - 1.0 && q.size.width > 300.0),
        "a band over the rule's row: {quads:?}"
    );
}

#[test]
fn down_passes_over_a_rule() {
    let doc = "above\n\n***\n\nbelow";
    let mut h = Harness::new(doc, 600., 400.);
    h.press("down");
    assert_eq!(h.head(), 6, "the blank line");
    h.press("down");
    assert!(h.head() >= doc.find("below").unwrap() - 1, "past the rule: {}", h.head());
    assert!(h.head() < 7 || h.head() > 10, "never inside the rule's hidden `***`: {}", h.head());
    h.press("up up");
    assert!(h.head() <= 6, "and back up past it: {}", h.head());
}

#[test]
fn scrolled_to_the_bottom_the_view_stays_there_as_text_is_appended() {
    let doc: String = (0..80).map(|i| format!("Line {i}\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    h.wheel(-100_000.);
    let before = h.read(|ed| ed.scroll_top());
    assert!(before > 0.0);
    assert_eq!(h.read(|ed| ed.scroll_state()), crate::viewport::ScrollState::Bottom);
    let len = doc.len();
    let more = "More text at the end.\n\n".repeat(10);
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(len, more.as_str())], len), Origin::external(), cx));
    let after = h.read(|ed| ed.scroll_top());
    assert!(after > before + 100.0, "the view followed the new bottom: {before} → {after}");
    h.wheel(200.);
    assert!(matches!(h.read(|ed| ed.scroll_state()), crate::viewport::ScrollState::Anchored { .. }), "scrolling away anchors again");
}

#[test]
fn the_caret_after_a_final_line_break_is_on_a_row_of_its_own() {
    let mut h = Harness::new("a\n", 600., 400.);
    h.press("cmd-down");
    assert_eq!(h.head(), 2);
    assert!(caret_y(h.caret(2, Assoc::Before)) > caret_y(h.caret(0, Assoc::After)), "below `a`");
    let mut h = Harness::new("a\n\n", 600., 400.);
    let rows: Vec<f32> = [0, 2, 3].iter().map(|&p| caret_y(h.caret(p, Assoc::Before))).collect();
    assert!(rows[0] < rows[1] && rows[1] < rows[2], "three rows: {rows:?}");
}

#[test]
fn typing_in_one_item_of_a_long_list_shapes_only_that_item() {
    let doc: String = (0..2000).map(|i| format!("- item number {i} of a long list\n")).collect();
    let mut h = Harness::new(&doc, 600., 500.);
    let target = doc.find("item number 1000 ").unwrap() + 4;
    // Scroll to the item first, so what's measured is the keystroke, not the scroll.
    h.update(|ed, cx| ed.set_selection(Selection::cursor(target), true, cx));
    h.frame();
    let before = h.read(|ed| ed.shaped_units());
    h.input("x");
    let after = h.read(|ed| ed.shaped_units());
    assert!(after - before <= 2, "{} units shaped for one keystroke", after - before);
    assert!(h.read(|ed| ed.text().to_string()).contains("- itemx number 1000 "));
}

// --- Second review. ---

#[test]
fn a_reveal_across_a_hard_break_reaches_both_rows() {
    let doc = "x\n\n**a  \nb**\n";
    let mut h = Harness::new(doc, 600., 400.);
    let first_unit = |h: &mut Harness| {
        h.read(|ed| {
            let (i, _, _) = ed.state().syntax().block_at(4).unwrap();
            ed.view.laid[&i].slots[0].unit.as_ref().unwrap().display.text.clone()
        })
    };
    assert_eq!(first_unit(&mut h), "a  ", "markers hidden with the caret elsewhere");
    h.select(Selection::cursor(doc.find('b').unwrap()));
    assert_eq!(first_unit(&mut h), "**a  ", "the caret in the second row reveals the span's markers in the first");
    h.select(Selection::cursor(0));
    assert_eq!(first_unit(&mut h), "a  ");
}

#[test]
fn a_paste_into_a_table_cell_is_its_own_undo_step() {
    let doc = "| a | b |\n| - | - |\n| c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(doc.find('c').unwrap() + 1));
    h.input("x");
    h.cx.update(|cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("yy".into())));
    h.press("cmd-v");
    assert!(h.text().contains("cxyy"), "{:?}", h.text());
    h.press("cmd-z");
    assert!(h.text().contains("cx ") && !h.text().contains("yy"), "undo takes back the paste only: {:?}", h.text());
}

#[test]
fn an_external_edit_during_a_composition_moves_what_a_cancel_restores() {
    let mut h = Harness::new("one abc two", 600., 400.);
    h.select(Selection::single(SelRange::range(4, 7)));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "x", None, w, cx));
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(0, "ZZ")], 9), Origin::external(), cx));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "", None, w, cx));
    assert_eq!(h.text(), "ZZone abc two");
    assert_eq!((h.main().anchor(), h.main().head()), (6, 9), "the selection moved with the text before it");
}

#[test]
fn an_external_edit_inside_the_marked_text_ends_the_composition() {
    let mut h = Harness::new("one abc two", 600., 400.);
    h.select(Selection::single(SelRange::range(4, 7)));
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "xyz", None, w, cx));
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(5, "!")], 11), Origin::external(), cx));
    assert_eq!(h.read(|ed| ed.marked_range()), None);
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(None, "", None, w, cx));
    assert_eq!(h.text(), "one x!yz two", "nothing to cancel: the text stays as it stands");
}

#[test]
fn scrolling_toward_the_end_at_the_end_pins_the_bottom() {
    let doc: String = (0..80).map(|i| format!("Line {i}\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    h.wheel(-100_000.);
    h.wheel(100.);
    assert!(matches!(h.read(|ed| ed.scroll_state()), crate::viewport::ScrollState::Anchored { .. }));
    // The document shrinks under the view, which now sits at the end, still anchored.
    let cut = doc.len() - "Line 79\n\n".len() * 10;
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::delete(cut..doc.len())], doc.len()), Origin::external(), cx));
    assert!(matches!(h.read(|ed| ed.scroll_state()), crate::viewport::ScrollState::Anchored { .. }));
    h.wheel(-50.);
    assert_eq!(h.read(|ed| ed.scroll_state()), crate::viewport::ScrollState::Bottom, "a scroll toward the end at the end");
}
