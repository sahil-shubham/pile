//! What pile needs of the editor before it switches (`e5/parity.md` §2): a held undo group and host undo/redo, the
//! parser-fault event, unstyled documents, the display transform, host text colours, the accessibility role, the
//! measured height on the frame the text changes, and source mode with its toggle (`e5/fold-source.md` §2, Typora
//! rows 12, 13 and 14).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Element, IntoElement, Role, accesskit, px};
use pile_markdown::rangeset::{Entry, RangeSet};
use pile_markdown::{Assoc, ChangeSet, Config, Edit, ManualClock, Origin, SelRange, Selection, ViewMode};

use super::Harness;
use crate::editor::EditorEvent;
use crate::style::EditorStyle;
use crate::layout::Need;
use crate::viewport::ScrollState;
use crate::{Autoscroll, EditorElement, HostMark};

fn style() -> EditorStyle {
    EditorStyle { max_width: None, ..EditorStyle::default() }
}

/// Today's look, as pile would map it for source mode: one monospaced family, one size, no nesting inset.
fn source_style() -> EditorStyle {
    let page = style();
    EditorStyle {
        font_family: "Menlo".into(),
        heading_sizes: [page.body_size; 6],
        heading_line_height: page.line_height,
        code_size: page.body_size,
        indent: px(0.),
        code_padding: px(2.),
        ..page
    }
}

fn harness(text: &str, config: Config) -> Harness {
    Harness::build(text, 500., 400., style(), config)
}

fn toggle(h: &mut Harness, mode: ViewMode) {
    let style = if mode == ViewMode::Source { source_style() } else { style() };
    h.update(|ed, cx| ed.set_view_mode(mode, style, cx));
}

fn events(h: &mut Harness) -> Rc<RefCell<Vec<EditorEvent>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let editor = h.editor.clone();
    h.cx.update(|cx| cx.subscribe(&editor, move |_, e: &EditorEvent, _| sink.borrow_mut().push(e.clone())).detach());
    events
}

// --- History. ---

#[test]
fn a_held_group_is_one_undo_step_and_leaves_the_agents_text() {
    // Vim: `o`, typing with the agent writing meanwhile, the last key a minute and a half after the one before
    // (under the pause that starts a new step), Esc, then `u` (pile's
    // `elsewhere.rs::vim_u_takes_back_the_insert_session_and_leaves_the_agents_text`).
    let clock = ManualClock::new(1_000);
    let mut h = harness("one", Config { clock: clock.clone(), ..Config::default() });
    h.select(Selection::cursor(3));
    h.input(" two");
    clock.advance(10_000);
    h.update(|ed, cx| ed.begin_history_group(cx));
    h.press("enter");
    h.input("three");
    clock.advance(45_000);
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(0, "[agent] ")], ed.text().len()), Origin::agent(), cx));
    clock.advance(45_000);
    h.input("!");
    h.update(|ed, cx| ed.end_history_group(cx));
    assert_eq!(h.text(), "[agent] one two\n\nthree!");
    h.update(|ed, cx| assert!(ed.undo(cx)));
    assert_eq!(h.text(), "[agent] one two", "the whole session is one step");
    h.update(|ed, cx| assert!(ed.redo(cx)));
    assert_eq!(h.text(), "[agent] one two\n\nthree!");
    h.update(|ed, cx| assert!(ed.undo(cx)));
    h.update(|ed, cx| assert!(ed.undo(cx)));
    assert_eq!(h.text(), "[agent] one", "the agent's text stays through every undo");
    h.update(|ed, cx| assert!(!ed.undo(cx), "nothing left"));
}

#[test]
fn the_host_undo_takes_back_a_composition_only() {
    use gpui::EntityInputHandler;
    let mut h = harness("ab", Config::default());
    h.select(Selection::cursor(2));
    h.input("c");
    h.with_window(|editor, window, cx| editor.update(cx, |ed, cx| ed.replace_and_mark_text_in_range(None, "k", None, window, cx)));
    assert_eq!(h.text(), "abck");
    h.update(|ed, cx| assert!(ed.undo(cx)));
    assert_eq!(h.text(), "abc", "the marked text goes, the typing before it stays");
    h.update(|ed, cx| assert!(ed.undo(cx)));
    assert_eq!(h.text(), "ab");
}

// --- Parser faults. ---

#[test]
fn a_parser_fault_is_reported_when_it_appears() {
    pile_markdown::syntax::fault_injection::fault_on(Some("\u{1}BOOM"));
    let mut h = harness("# fine\n\ntext\n\nmore\n", Config::default());
    let events = events(&mut h);
    let faults = |events: &Rc<RefCell<Vec<EditorEvent>>>| events.borrow().iter().filter(|e| matches!(e, EditorEvent::ParserFault(_))).count();
    h.select(Selection::cursor(12));
    h.update(|ed, cx| {
        ed.type_text("\u{1}BOOM", cx);
    });
    assert_eq!(faults(&events), 1);
    let fault = events.borrow().iter().find_map(|e| if let EditorEvent::ParserFault(f) = e { Some(f.clone()) } else { None }).unwrap();
    assert!(fault.text.contains("\u{1}BOOM"), "the fault carries the input that failed: {:?}", fault.text);
    assert!(h.read(|ed| ed.state().syntax().fault().is_some()));
    // Typing on in the failing window is the same fault, not a new one per keystroke.
    h.input("x");
    assert_eq!(faults(&events), 1);
    assert_eq!(h.text(), "# fine\n\ntext\u{1}BOOMx\n\nmore\n", "editing goes on");
    // Fixed, then broken again: a new fault.
    h.update(|ed, cx| ed.set_selection(Selection::range(12, 17), false, cx));
    h.update(|ed, cx| {
        ed.type_text("y", cx);
    });
    assert!(h.read(|ed| ed.state().syntax().fault().is_none()));
    h.update(|ed, cx| {
        ed.type_text("\u{1}BOOM", cx);
    });
    assert_eq!(faults(&events), 2);
    pile_markdown::syntax::fault_injection::fault_on(None);
}

// --- Unstyled documents. ---

#[test]
fn an_unparsed_document_shows_every_line_as_written() {
    // Files that aren't Markdown and pages over the size limit (`Config::parse` off).
    let doc = "# not a heading\n\n- [ ] nor a task **x**\n  indented\n";
    let mut h = harness(doc, Config { parse: false, ..Config::default() });
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("# not a heading"));
    assert_eq!(h.read(|ed| ed.shown_text(17)).as_deref(), Some("- [ ] nor a task **x**"));
    assert_eq!(h.read(|ed| ed.shown_text(40)).as_deref(), Some("  indented"), "indentation shows");
    // No marker is ever a reveal's (W10): a caret on the `#` line or in the `- [ ] ` shows nothing more.
    for at in [0, 3, 18] {
        h.select(Selection::cursor(at));
        assert!(h.read(|ed| ed.reveal.spans().is_empty()), "{at}");
    }
    let body = h.read(|ed| f32::from(ed.style().line_height(pile_markdown::decoration::LineKind::Paragraph)));
    let row = h.caret(0, Assoc::After);
    assert!((f32::from(row.size.height) - body).abs() < body * 0.5, "the first line is a body line, not a heading");
    h.select(Selection::cursor(0));
    h.press("enter");
    assert_eq!(h.text(), format!("\n{doc}"), "a plain line break: no paragraph, list or heading rule applies");
    assert!(h.read(|ed| !ed.state().syntax().is_stale()), "and no parse is ever wanted");
    // Turned on, the same text is Markdown.
    h.update(|ed, cx| ed.set_config(Arc::new(Config::default()), cx));
    h.select(Selection::cursor(doc.len() + 1));
    assert_eq!(h.read(|ed| ed.shown_text(1)).as_deref(), Some("not a heading"));
    h.select(Selection::cursor(1));
    assert_eq!(h.read(|ed| ed.shown_text(1)).as_deref(), Some("# not a heading"), "the caret's heading line shows its `#` (W10)");
}

// --- Private mode's display transform. ---

#[test]
fn the_display_transform_changes_what_shows_and_never_the_text() {
    let mut h = harness("**bold** words\n\nmore", Config::default());
    h.select(Selection::cursor(20));
    let before = h.caret(9, Assoc::After);
    let upper: crate::DisplayTransform = Rc::new(|s: &str| s.to_ascii_uppercase());
    h.update(|ed, cx| ed.set_display_transform(Some(upper), cx));
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("BOLD WORDS"), "applied to what shows, markers hidden");
    assert_eq!(h.text(), "**bold** words\n\nmore");
    let after = h.caret(9, Assoc::After);
    assert_eq!(before.origin.y, after.origin.y, "offsets are the real text's");
    h.update(|ed, cx| ed.set_display_transform(None, cx));
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("bold words"));
}

// --- Host marks' text colour. ---

#[test]
fn a_host_marks_text_colour_relayouts_its_units_and_follows_edits() {
    let mut h = harness("quoted line\n\nother line", Config::default());
    let shaped = h.read(|ed| ed.shaped_units());
    let background = HostMark { background: Some(gpui::hsla(0.1, 0.8, 0.5, 0.3)), text: None };
    h.update(|ed, cx| ed.set_host_marks(RangeSet::of(vec![Entry { from: 0, to: 6, value: background }]), cx));
    assert_eq!(h.read(|ed| ed.shaped_units()), shaped, "a background is painted, not shaped");
    let faded = HostMark { background: None, text: Some(gpui::hsla(0.0, 0.0, 0.5, 0.45)) };
    h.update(|ed, cx| ed.set_host_marks(RangeSet::of(vec![Entry { from: 0, to: 6, value: faded }]), cx));
    assert_eq!(h.read(|ed| ed.shaped_units()), shaped + 1, "a text colour reshapes the unit it covers, and only that one");
    assert!(h.quads_with(gpui::hsla(0.0, 0.0, 0.5, 0.45)).is_empty(), "nothing is painted behind a text-only mark");
    h.select(Selection::cursor(0));
    h.input("A ");
    assert_eq!(h.read(|ed| (ed.host_marks().entries()[0].from, ed.host_marks().entries()[0].to)), (2, 8));
}

// --- Accessibility. ---

#[test]
fn the_element_is_a_multi_line_text_input_with_the_hosts_label() {
    let mut h = harness("text", Config::default());
    let editor = h.editor.clone();
    let element = EditorElement::new(editor).with_label(Some("Today".into())).into_element();
    assert!(element.id().is_some(), "GPUI exposes only elements with an id");
    assert_eq!(element.a11y_role(), Some(Role::MultilineTextInput));
    let mut node = accesskit::Node::new(Role::Unknown);
    element.write_a11y_info(&mut node);
    assert_eq!(node.label(), Some("Today"));
    h.frame();
}

// --- The measured height. ---

#[test]
fn the_measured_height_is_this_frames_height_on_the_frame_the_text_changes() {
    // pile's thread card sizes itself in its render, before the editor's prepaint: it reads the height there.
    let mut h = Harness::build("a short answer", 240., 400., style(), Config::default());
    h.select(Selection::cursor(14));
    let before = h.read(|ed| ed.content_height());
    let measured = h.with_window(|editor, window, cx| {
        editor.update(cx, |ed, cx| {
            ed.type_text(" that goes on long enough to wrap onto more rows of the card", cx);
            ed.measured_height(window)
        })
    });
    assert!(measured > before, "the new rows are counted at once");
    h.frame();
    assert_eq!(h.read(|ed| ed.content_height()), measured, "and the frame agrees");
}

// --- Source mode. ---

/// Every line the editor shows in `h`, at each line start of `doc`.
fn shown_lines(h: &mut Harness, doc: &str) -> Vec<String> {
    let mut starts = vec![0];
    starts.extend(doc.match_indices('\n').map(|(i, _)| i + 1).filter(|&i| i < doc.len()));
    starts.into_iter().map(|at| h.read(|ed| ed.shown_text(at)).unwrap_or_default()).collect()
}

#[test]
fn source_mode_shows_every_marker_and_hides_nothing() {
    let doc = "# Title\n\n- [ ] task **b** [l](u)\n  > quote\n\nSetext\n---\n\n| a | b |\n|---|---|\n\n***\n";
    let mut h = harness(doc, Config::default());
    h.select(Selection::cursor(doc.len()));
    toggle(&mut h, ViewMode::Source);
    let lines: Vec<&str> = doc.lines().collect();
    assert_eq!(shown_lines(&mut h, doc), lines, "the display text is the source, line by line");
    assert_eq!(h.read(|ed| ed.state().config().mode), ViewMode::Source);
    toggle(&mut h, ViewMode::Page);
    assert_eq!(h.read(|ed| ed.shown_text(0)).as_deref(), Some("Title"));
}

#[test]
fn source_mode_has_no_collapsed_lines_and_one_row_per_source_line() {
    let doc = "one\ntwo\n\nSetext\n===\n";
    let mut h = Harness::build(doc, 500., 400., style(), Config { line_breaks: pile_markdown::LineBreaks::Joined, ..Config::default() });
    assert_eq!(h.caret(4, Assoc::After).origin.y, h.caret(0, Assoc::After).origin.y, "joined on the page");
    toggle(&mut h, ViewMode::Source);
    assert!(h.caret(4, Assoc::After).origin.y > h.caret(0, Assoc::After).origin.y, "a row of its own in source");
    let underline = h.caret(16, Assoc::After);
    let heading = h.caret(9, Assoc::After);
    assert!(underline.origin.y > heading.origin.y, "the underline is a line");
}

#[test]
fn the_caret_can_stand_before_a_bullet_in_source_mode() {
    let doc = "intro\n- item";
    let mut h = harness(doc, Config::default());
    h.select(Selection::cursor(8));
    h.press("left");
    assert_eq!(h.head(), 7, "the page steps into the bullet, shown as its source (W10)");
    h.press("left left");
    assert_eq!(h.head(), 5, "and from its start to the line above");
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(8));
    h.press("left");
    assert_eq!(h.head(), 7);
    h.press("left");
    assert_eq!(h.head(), 6, "before the bullet");
    let column = h.read(|ed| ed.bounds().unwrap().origin.x) + h.read(|ed| ed.style().padding);
    assert!((f32::from(h.caret(6, Assoc::After).origin.x) - f32::from(column)).abs() < 1.0, "at the line's start");
}

#[test]
fn the_room_above_the_first_line_can_differ_from_the_side_padding() {
    // pile's page: no side padding (pile places the column), the space under its title bar as the room above, so
    // the view reaches up to the title bar and scrolled text runs up to it.
    let doc = (0..40).map(|i| format!("Paragraph {i}.")).collect::<Vec<_>>().join("\n\n");
    let host = EditorStyle { padding: px(0.), padding_top: Some(px(28.)), ..style() };
    let mut h = Harness::build(&doc, 500., 400., host, Config::default());
    let view = h.read(|ed| ed.bounds().unwrap());
    let first = h.caret(0, Assoc::After);
    assert_eq!(first.origin.y, view.origin.y + px(28.), "the first line under the room above");
    assert!((f32::from(first.origin.x - view.origin.x)).abs() < 1.0, "no side padding");
    h.wheel(-28.);
    assert_eq!(h.read(|ed| ed.scroll_top()), 28.0);
    assert_eq!(h.caret(0, Assoc::After).origin.y, view.origin.y, "scrolled by it, at the view's top");
    // Without it, the side padding is the room above too.
    let mut h = Harness::build(&doc, 500., 400., EditorStyle { padding: px(20.), ..style() }, Config::default());
    let view = h.read(|ed| ed.bounds().unwrap());
    assert_eq!(h.read(|ed| ed.style().room_above()), px(20.));
    assert_eq!(h.caret(0, Assoc::After).origin.y, view.origin.y + px(20.));
}

#[test]
fn source_mode_twice_returns_the_same_selection() {
    // Typora row 12.
    let doc = "# Heading\n\nsome **bold** text\n\n- item one\n- item two\n\n| a | b |\n|---|---|\n| c | d |\n\n```rs\ncode\n```\n";
    let cases = [
        SelRange::cursor(20).with_assoc(Some(Assoc::Before)),
        SelRange::cursor(33).with_assoc(Some(Assoc::After)),
        SelRange::cursor(doc.find("| c").unwrap() + 2),
        SelRange::cursor(doc.find("```rs").unwrap() + 3),
        SelRange::range(4, doc.find("two").unwrap()),
    ];
    let mut h = harness(doc, Config::default());
    for range in cases {
        h.select(Selection::single(range));
        let before = h.main();
        toggle(&mut h, ViewMode::Source);
        toggle(&mut h, ViewMode::Page);
        let after = h.main();
        assert_eq!((after.anchor(), after.head(), after.assoc()), (before.anchor(), before.head(), before.assoc()), "{range:?}");
    }
}

#[test]
fn source_to_page_moves_a_caret_out_of_a_prefix_only() {
    let doc = "- item\n  - sub\n\nHeading\n---\n\nplain";
    let mut h = harness(doc, Config::default());
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(1));
    toggle(&mut h, ViewMode::Page);
    assert_eq!(h.head(), 1, "in the bullet: the page shows it as its source there (W10)");
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(8));
    toggle(&mut h, ViewMode::Page);
    assert_eq!((h.head(), h.main().assoc()), (11, Some(Assoc::After)), "out of the indentation to the text's start");
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(26));
    toggle(&mut h, ViewMode::Page);
    assert_eq!(h.head(), 23, "off the underline to the end of the line above");
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(31));
    toggle(&mut h, ViewMode::Page);
    assert_eq!(h.head(), 31, "a caret the page can show stays");
}

#[test]
fn an_undo_on_the_page_keeps_a_selection_from_source_on_the_page() {
    let mut h = harness("- a\n  - item", Config::default());
    toggle(&mut h, ViewMode::Source);
    h.select(Selection::cursor(5));
    h.input("x");
    toggle(&mut h, ViewMode::Page);
    h.update(|ed, cx| assert!(ed.undo(cx)));
    assert_eq!(h.text(), "- a\n  - item");
    assert_eq!(h.head(), 8, "the selection before the edit was in the indentation; the page puts it at the text");
}

#[test]
fn goal_x_is_cleared_by_the_toggle() {
    let mut h = harness("first line\nsecond line\nthird", Config::default());
    h.select(Selection::cursor(5));
    h.press("down");
    assert!(h.main().goal_x().is_some());
    toggle(&mut h, ViewMode::Source);
    assert_eq!(h.main().goal_x(), None, "a goal in pixels of the old layout means nothing in the new one");
}

/// H1–H3, a nested list (one block), a table, a fence, a paragraph wrapping over several rows, an image line.
fn long_fixture() -> String {
    let mut doc = String::new();
    for n in 0..6 {
        doc.push_str(&format!("# Heading {n}\n\n## Sub {n}\n\n### Third {n}\n\n"));
        for i in 0..8 {
            doc.push_str(&format!("- item {i} with **bold** text\n  - nested {i} and [a link](https://example.com)\n"));
        }
        doc.push_str("\n| a | b |\n|---|---|\n| c | d |\n\n```rs\nfn main() {}\n```\n\n");
        doc.push_str(&"a paragraph that wraps over rows and rows of the column ".repeat(6));
        doc.push_str("\n\n![[image.png]]\n\n");
    }
    doc
}

#[test]
fn the_top_line_keeps_its_y_across_the_toggle() {
    // Typora row 13: the top line stays where it is in both directions, wherever the view is.
    let doc = long_fixture();
    let wrapped = doc.find("a paragraph").unwrap() + 200;
    let targets = [
        (doc.find("## Sub 2").unwrap(), 0.0),
        (wrapped, 0.0),
        (doc.find("nested 4").unwrap(), 0.0),
        (doc.find("# Heading 3").unwrap(), -6.0),
        (doc.find("| c | d").unwrap(), 3.0),
    ];
    let mut h = Harness::build(&doc, 500., 400., style(), Config::default());
    for (target, dy) in targets {
        for mode in [ViewMode::Source, ViewMode::Page] {
            h.update(|ed, cx| ed.scroll_into_view(target, Autoscroll::Keep { dy }, cx));
            let (pos, dy) = h.read(|ed| ed.top_row()).expect("a laid-out top row");
            toggle(&mut h, mode);
            let top = f32::from(h.read(|ed| ed.bounds().unwrap().origin.y));
            let y = f32::from(h.caret(pos, Assoc::After).origin.y);
            assert!((y - (top + dy)).abs() < 0.5, "{mode:?} at {target}: the row of {pos} moved from {dy} to {}", y - top);
            let row = h.read(|ed| ed.top_row()).unwrap();
            assert!((row.1 - dy).abs() < 0.5, "{mode:?} at {target}: it is still the top row");
        }
    }
}

#[test]
fn at_the_bottom_it_stays_at_the_bottom() {
    let doc = long_fixture();
    let mut h = Harness::build(&doc, 500., 400., style(), Config::default());
    h.update(|ed, cx| ed.scroll_into_view(doc.len(), Autoscroll::Fit, cx));
    h.wheel(-100_000.);
    assert_eq!(h.read(|ed| ed.scroll_state()), ScrollState::Bottom);
    toggle(&mut h, ViewMode::Source);
    assert_eq!(h.read(|ed| ed.scroll_state()), ScrollState::Bottom);
    toggle(&mut h, ViewMode::Page);
    assert_eq!(h.read(|ed| ed.scroll_state()), ScrollState::Bottom);
}

#[test]
fn heights_estimate_with_markers_in_source_mode() {
    // Every block's estimate in source, prefix and markers counted, is within a row of what layout measures.
    let doc = long_fixture();
    let mut h = Harness::build(&doc, 500., 400., source_style(), Config { mode: ViewMode::Source, ..Config::default() });
    let row = f32::from(source_style().line_height(pile_markdown::decoration::LineKind::Paragraph));
    let pairs = h.with_window(|editor, window, cx| {
        editor.update(cx, |ed, _| {
            let state = ed.state().clone();
            let syntax = state.syntax();
            (0..syntax.len_blocks())
                .map(|i| {
                    let (start, block) = syntax.block(i).unwrap();
                    let estimate = ed.view.oracle.estimate(state.doc(), start, block);
                    let measured = ed.ensure(i, Need::Rows(0.0..f32::MAX), window).unwrap().height;
                    (i, estimate, measured)
                })
                .collect::<Vec<_>>()
        })
    });
    assert!(pairs.len() > 30, "{} blocks", pairs.len());
    for (i, estimate, measured) in pairs {
        assert!((estimate - measured).abs() <= row, "block {i}: estimate {estimate} vs measured {measured}");
    }
}

/// The keys of `lists_continue_and_end_themselves` (pile's flow), in `mode`: the document they leave.
fn list_keys(mode: ViewMode) -> String {
    let mut h = harness("", Config { mode, ..Config::default() });
    h.input("- one");
    h.press("enter");
    h.input("two");
    h.press("enter tab");
    h.input("nested");
    h.press("enter shift-tab");
    h.input("three");
    h.press("enter backspace");
    h.input("x");
    h.press("enter enter");
    h.input("after");
    h.text()
}

#[test]
fn enter_backspace_and_tab_make_the_same_bytes_in_both_modes() {
    // Typora row 14.
    let page = list_keys(ViewMode::Page);
    assert_eq!(list_keys(ViewMode::Source), page);
    assert!(page.starts_with("- one\n- two\n  - nested\n"), "{page:?}");
}

#[test]
fn typing_a_pipe_in_a_table_row_writes_a_pipe_in_source_mode() {
    let doc = "| a | b |\n|---|---|\n| c | d |\n";
    let at = doc.find("c").unwrap() + 1;
    let mut page = harness(doc, Config::default());
    page.select(Selection::cursor(at));
    page.input("|");
    assert!(page.text().contains("c\\|"), "the page escapes it, keeping the cell: {:?}", page.text());
    let mut source = harness(doc, Config { mode: ViewMode::Source, ..Config::default() });
    source.select(Selection::cursor(at));
    source.input("|");
    assert!(source.text().contains("| c| | d |"), "source writes what is typed: {:?}", source.text());
}
