//! D26 in the view: the host's own frontmatter folded to no height from the first frame, opened by ↑ with the page
//! line kept, folded again after a click's release (`research/editor-core/e5/fold-source.md` §1.5).

use std::sync::Arc;
use std::time::Duration;

use gpui::{EntityInputHandler, Modifiers, point, px};
use pile_markdown::{Assoc, Config, Selection};

use super::{Harness, caret_y, ime};
use crate::style::EditorStyle;

/// A pile page's frontmatter: a ULID `id` and `created`, then the one empty line pile writes.
const FM: &str = "---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24\n---\n\n";
/// The end of its last property line.
const LAST_PROPERTY: usize = 54;

fn pile_own(front: &str) -> bool {
    front.lines().filter(|l| !l.trim().is_empty()).all(|l| l.starts_with("id: 01") || l.starts_with("created:"))
}

fn page(body: &str, height: f32) -> Harness {
    let config = Config { own_frontmatter: Some(Arc::new(pile_own)), ..Config::default() };
    let mut h = Harness::build(&format!("{FM}{body}"), 600., height, EditorStyle { max_width: None, ..EditorStyle::default() }, config);
    h.select(Selection::cursor(FM.len()));
    h
}

fn folded(h: &mut Harness) -> bool {
    h.read(|ed| ed.frontmatter_folded())
}

fn block0(h: &mut Harness) -> f32 {
    h.read(|ed| ed.view.heights.height(0))
}

#[test]
fn a_folded_frontmatter_has_no_height_from_the_first_frame() {
    // Obsidian 1.11: the properties flickered when switching notes.
    let config = Config { own_frontmatter: Some(Arc::new(pile_own)), ..Config::default() };
    let mut h = Harness::build(&format!("{FM}body"), 600., 400., EditorStyle { max_width: None, ..EditorStyle::default() }, config);
    assert!(folded(&mut h));
    assert_eq!(block0(&mut h), 0.0);
    let mut plain = Harness::new("body", 600., 400.);
    assert_eq!(caret_y(h.caret(FM.len(), Assoc::After)), caret_y(plain.caret(0, Assoc::After)), "the page starts at the top");
    assert_eq!(h.read(|ed| ed.content_height()), plain.read(|ed| ed.content_height()));
    assert_eq!(h.head(), FM.len(), "a new editor's caret starts at the page");
    // Switching notes: the next page's frontmatter is folded before its first frame.
    let next = format!("{FM}other");
    h.update(|ed, cx| ed.set_document(pile_markdown::Text::from(next.as_str()), Selection::cursor(FM.len()), cx));
    assert!(folded(&mut h));
    assert_eq!(block0(&mut h), 0.0);
    assert!(h.read(|ed| ed.bounds_for_range(0..10)).is_none(), "nothing inside the fold has geometry");
}

#[test]
fn a_frontmatter_only_document_has_a_caret_row_at_its_end() {
    let mut h = page("", 400.);
    assert!(folded(&mut h));
    assert_eq!(h.head(), FM.len());
    let caret = h.caret(FM.len(), Assoc::After);
    assert!(caret.size.height > px(0.));
    assert!(h.read(|ed| ed.content_height()) > 0.0);
    h.input("hi");
    assert_eq!(h.text(), format!("{FM}hi"), "typing on a new day page writes after its frontmatter");
}

#[test]
fn click_above_the_page_lands_at_the_page_start() {
    let mut h = page("body text\n\nmore", 400.);
    h.select(Selection::cursor(FM.len() + 5));
    let bounds = h.read(|ed| ed.bounds().unwrap());
    h.click(point(bounds.origin.x + px(40.), bounds.origin.y + px(1.)), 1);
    assert!(h.head() >= FM.len());
    assert!(folded(&mut h));
    assert_eq!(h.text(), format!("{FM}body text\n\nmore"));
}

#[test]
fn up_from_the_first_row_opens_and_the_page_line_moves_only_as_far_as_the_caret_needs() {
    let body: String = (0..40).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let mut h = page(&body, 300.);
    let before = caret_y(h.caret(FM.len(), Assoc::After));
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0);
    h.press("up");
    assert!(!folded(&mut h));
    assert_eq!(h.head(), LAST_PROPERTY);
    let height = block0(&mut h);
    assert!(height > 0.0);
    // At the document's top the scroll stays at 0, so the page line moves down by the block's height.
    assert_eq!(h.read(|ed| ed.scroll_top()), 0.0);
    let after = caret_y(h.caret(FM.len(), Assoc::After));
    assert!((after - before - height).abs() < 0.5, "{before} + {height} vs {after}");
    let bounds = h.read(|ed| ed.bounds().unwrap());
    assert!(bounds.contains(&h.caret_now().center()), "the caret is on screen");
}

#[test]
fn opening_while_scrolled_keeps_the_page_line_until_the_caret_needs_the_scroll() {
    let body: String = (0..40).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let mut h = page(&body, 300.);
    // A page line in view, below the top: ↑ on the first row is still reachable after scrolling the caret there.
    h.select(Selection::cursor(FM.len() + 3));
    h.wheel(8.);
    let scrolled = h.read(|ed| ed.scroll_top());
    let line = FM.len() + "Paragraph 0.\n\n".len();
    let before = caret_y(h.caret(line, Assoc::After));
    h.press("up");
    let height = block0(&mut h);
    let after_scroll = h.read(|ed| ed.scroll_top());
    let after = caret_y(h.caret(line, Assoc::After));
    // The anchor holds the line; whatever moved it is the autoscroll that brings the caret in.
    assert!((after - before - (scrolled + height - after_scroll)).abs() < 0.5, "{before} {after} {scrolled} {after_scroll} {height}");
    let bounds = h.read(|ed| ed.bounds().unwrap());
    assert!(bounds.contains(&h.caret_now().center()), "the caret is on screen");
}

#[test]
fn down_past_the_closing_line_folds_and_keeps_the_caret_on_screen() {
    let mut h = page("body\n\nmore", 300.);
    h.press("up");
    assert!(!folded(&mut h));
    h.press("down down down");
    assert!(folded(&mut h));
    assert_eq!(h.head(), FM.len() + "body".len(), "on the page's first line, at the goal column");
    assert_eq!(block0(&mut h), 0.0);
    let bounds = h.read(|ed| ed.bounds().unwrap());
    assert!(bounds.contains(&h.caret_now().center()));
}

#[test]
fn cmd_up_twice_opens_and_close_frontmatter_folds() {
    let mut h = page("body\n\nmore", 300.);
    h.select(Selection::cursor(FM.len() + 7));
    h.press("cmd-up");
    assert_eq!((h.head(), folded(&mut h)), (FM.len(), true));
    h.press("cmd-up");
    assert_eq!((h.head(), folded(&mut h)), (LAST_PROPERTY, false));
    h.update(|ed, cx| assert!(ed.close_frontmatter(cx)));
    assert_eq!((h.head(), folded(&mut h)), (FM.len(), true));
}

#[test]
fn a_click_in_the_page_folds_after_release_not_during_it() {
    let mut h = page("body text\n\nmore", 400.);
    h.press("up");
    assert!(!folded(&mut h));
    let target = FM.len() + "body text\n\n".len() + 2;
    let p = h.point_at(target);
    h.down(p, 1, Modifiers::default());
    assert_eq!(h.head(), target);
    assert!(!folded(&mut h), "open while the button is down");
    assert!((caret_y(h.caret(target, Assoc::After)) - f32::from(p.y)).abs() < 12.0, "the clicked line stays under the pointer");
    h.up(p, 1);
    h.cx.advance_clock(Duration::from_millis(99));
    h.frame();
    assert!(!folded(&mut h), "still open in the freeze's tail");
    h.cx.advance_clock(Duration::from_millis(2));
    h.frame();
    assert!(folded(&mut h));
    assert_eq!(block0(&mut h), 0.0);
}

#[test]
fn composition_never_starts_inside_a_folded_frontmatter() {
    let mut h = page("body", 400.);
    // The platform asks to replace 0..3 (UTF-16) with marked text: the fold's protection keeps it out.
    ime(&mut h, |ed, w, cx| ed.replace_and_mark_text_in_range(Some(0..3), "あ", None, w, cx));
    assert_eq!(&h.text()[..FM.len()], FM);
    assert!(h.main().from() >= FM.len());
    ime(&mut h, |ed, w, cx| ed.replace_text_in_range(Some(0..3), "x", w, cx));
    assert_eq!(&h.text()[..FM.len()], FM);
}

#[test]
fn shown_frontmatter_shows_its_delimiters() {
    // An Obsidian page: the block shows, muted, with its `---` lines (drawn faint, not hidden).
    let doc = "---\ntags: [a]\n---\n\nbody";
    let config = Config { own_frontmatter: Some(Arc::new(pile_own)), ..Config::default() };
    let mut h = Harness::build(doc, 600., 400., EditorStyle { max_width: None, ..EditorStyle::default() }, config);
    assert!(!folded(&mut h));
    let dashes = h.read(|ed| ed.bounds_for_range(0..3)).expect("the opening line has geometry");
    assert!(dashes.size.width > px(5.), "the `---` takes width: it shows");
    h.select(Selection::cursor(doc.len() - 4));
    h.press("backspace");
    assert_eq!(h.text(), doc, "Backspace at the page start leaves the frontmatter whole");
}
