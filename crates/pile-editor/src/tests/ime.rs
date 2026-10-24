//! Input-method sequences through the editor's `EntityInputHandler` (E4; `e4/ime.md` §6, D13), each checking the
//! document's bytes, the selection and the undo steps, and after every marked-text update where the caret is in
//! bytes and where it is painted (`typora-bugs.md` row 119: Typora's caret moved while composing over rendered
//! spans). Ranges passed in are UTF-16, as the platform passes them; the call sequences per input method are
//! `e4/ime.md`'s, to be replaced by recorded ones from the manual matrix.

use std::ops::Range;

use gpui::{Bounds, EntityInputHandler, Pixels, Point, Window, point, px};
use pile_markdown::{Assoc, Config, SelRange, Selection};
use proptest::prelude::*;

use super::{Harness, caret_x, caret_y, ime};
use crate::editor::MarkdownEditor;

/// `replace_and_mark_text_in_range`: a composition update.
fn mark(h: &mut Harness, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>) {
    let text = text.to_string();
    ime(h, move |ed, w, cx| ed.replace_and_mark_text_in_range(range, &text, selected, w, cx));
}

/// `replace_text_in_range`: a commit, or text from the input system.
fn ins(h: &mut Harness, range: Option<Range<usize>>, text: &str) {
    let text = text.to_string();
    ime(h, move |ed, w, cx| ed.replace_text_in_range(range, &text, w, cx));
}

/// Asks the handler something, as the platform does between frames.
fn query<R>(h: &mut Harness, f: impl FnOnce(&mut MarkdownEditor, &mut Window, &mut gpui::Context<MarkdownEditor>) -> R) -> R {
    let editor = h.editor.clone();
    h.with_window(|_, window, cx| editor.update(cx, |ed, cx| f(ed, window, cx)))
}

fn marked(h: &mut Harness) -> Option<Range<usize>> {
    h.read(|ed| ed.marked_range())
}

fn depth(h: &mut Harness) -> usize {
    h.read(|ed| ed.state().history().undo_depth())
}

fn sel(h: &mut Harness) -> (usize, usize) {
    let main = h.main();
    (main.anchor(), main.head())
}

/// The caret quad painted in the last frame, if any (window pixels).
fn painted_caret(h: &mut Harness) -> Option<Bounds<f32>> {
    let color = h.read(|ed| ed.style.caret.color);
    let carets = h.quads_with(color);
    assert!(carets.len() <= 1, "one caret at most: {carets:?}");
    carets.first().copied()
}

/// The marked text's underlines painted in the last frame (thin and thick).
fn underlines(h: &mut Harness) -> Vec<Bounds<f32>> {
    let color = h.read(|ed| ed.style.text);
    h.quads_with(color).into_iter().filter(|b| b.size.height <= 2.5).collect()
}

/// Row 119: the caret is a cursor at byte `at`, and is painted where the layout puts that byte.
fn assert_caret(h: &mut Harness, at: usize) {
    let main = h.main();
    assert!(main.is_empty() && main.head() == at, "caret at {at}, selection {main:?}");
    let painted = painted_caret(h).unwrap_or_else(|| panic!("no caret painted at {at}"));
    let expected = h.caret(at, main.assoc().unwrap_or(Assoc::After));
    assert!((painted.origin.x - caret_x(expected)).abs() < 1.0, "painted x {} vs {}", painted.origin.x, caret_x(expected));
    let y = painted.origin.y + painted.size.height / 2.0;
    assert!((y - caret_y(expected)).abs() < 1.0, "painted y {y} vs {}", caret_y(expected));
}

/// After a marked-text update: the marked bytes, an underline under them, and the caret (`Some(byte)`) or the
/// input method's selected clause (`None`, then no caret and a thick underline).
fn assert_marked(h: &mut Harness, bytes: Range<usize>, caret: Option<usize>) {
    assert_eq!(marked(h), Some(bytes.clone()), "marked bytes");
    let lines = underlines(h);
    let bounds = h.read(|ed| ed.bounds_for_range(bytes.clone())).expect("the marked text has geometry");
    let thin = lines.iter().find(|b| b.size.height <= 1.5).expect("the marked text is underlined");
    assert!((thin.origin.x - f32::from(bounds.origin.x)).abs() < 1.0, "underline from the marked text's start");
    assert!((thin.origin.x + thin.size.width - f32::from(bounds.right())).abs() < 1.0, "to its end");
    match caret {
        Some(at) => {
            assert_caret(h, at);
            if at == bytes.end {
                let painted = painted_caret(h).expect("painted");
                assert!((painted.origin.x - f32::from(bounds.right())).abs() < 1.5, "the caret is drawn right after the marked text");
            }
        }
        None => {
            assert!(!h.main().is_empty(), "a clause is selected");
            assert!(painted_caret(h).is_none(), "no caret while a clause is selected");
            assert!(lines.iter().any(|b| b.size.height > 1.5), "the clause has a thick underline");
        }
    }
}

#[test]
fn japanese_kana_to_kanji_with_a_candidate_replaced() {
    // `e4/ime.md` §6.1, after `**ab**` so the reveal has something to keep: the caret leaving the span would
    // hide its markers, but not while composing (I7).
    let mut h = Harness::new("**ab**", 600., 400.);
    h.select(Selection::cursor(6));
    let revealed = h.read(|ed| ed.reveal.spans().to_vec());
    assert_eq!(revealed, vec![0..6]);
    // (marked text, the input method's selection in it, marked bytes, caret byte or a selected clause)
    let steps = [
        ("n", 1..1, 6..7, Some(7)),
        ("に", 1..1, 6..9, Some(9)),
        ("にほn", 3..3, 6..13, Some(13)),
        ("にほん", 3..3, 6..15, Some(15)),
        // Space: the first candidate, its clause selected (UTF-16 0..2 of the text, bytes 6..12).
        ("日本", 0..2, 6..12, None),
        // Space again: the next candidate.
        ("二本", 0..2, 6..12, None),
    ];
    for (text, selected, bytes, caret) in steps {
        mark(&mut h, None, text, Some(selected));
        assert_eq!(h.text(), format!("**ab**{text}"));
        assert_marked(&mut h, bytes, caret);
        assert_eq!(h.read(|ed| ed.reveal.spans().to_vec()), revealed, "the reveal is frozen while composing");
        assert_eq!(depth(&mut h), 0, "updates are never undo steps");
    }
    assert_eq!(sel(&mut h), (6, 12), "the clause is the selection");
    // Return.
    ins(&mut h, None, "二本");
    assert_eq!(h.text(), "**ab**二本");
    assert_eq!(marked(&mut h), None);
    assert_caret(&mut h, 12);
    assert!(underlines(&mut h).is_empty());
    assert!(h.read(|ed| ed.reveal.spans().is_empty()), "recomputed after the commit");
    assert_eq!(depth(&mut h), 1);
    h.press("cmd-z");
    assert_eq!((h.text().as_str(), sel(&mut h)), ("**ab**", (6, 6)));
}

#[test]
fn japanese_moves_between_clauses_without_changing_the_text() {
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "日本語を", Some(0..3));
    assert_eq!(sel(&mut h), (0, 9));
    assert_marked(&mut h, 0..12, None);
    mark(&mut h, None, "日本語を", Some(3..4));
    assert_eq!((h.text().as_str(), sel(&mut h)), ("日本語を", (9, 12)));
    assert_marked(&mut h, 0..12, None);
}

#[test]
fn japanese_reconversion_over_committed_text_cancels_back_to_it() {
    let mut h = Harness::new("ab日本", 600., 400.);
    h.select(Selection::cursor(8));
    mark(&mut h, Some(2..4), "にほん", Some(3..3));
    assert_eq!(h.text(), "abにほん");
    assert_marked(&mut h, 2..11, Some(11));
    mark(&mut h, None, "", Some(0..0));
    assert_eq!((h.text().as_str(), sel(&mut h)), ("ab日本", (8, 8)));
    assert_eq!(marked(&mut h), None);
    assert_eq!(depth(&mut h), 0, "nothing to undo");
    assert_caret(&mut h, 8);
}

#[test]
fn pinyin_composes_with_syllable_spaces_and_commits_one_step() {
    let mut h = Harness::new("", 600., 400.);
    for text in ["z", "zh", "zho", "zhon", "zhong", "zhong g", "zhong gu", "zhong guo"] {
        let n = text.len();
        mark(&mut h, None, text, Some(n..n));
        assert_marked(&mut h, 0..n, Some(n));
    }
    ins(&mut h, None, "中国");
    assert_eq!(h.text(), "中国");
    assert_caret(&mut h, 6);
    assert_eq!(depth(&mut h), 1);
}

#[test]
fn pinyin_partial_commit_coalesces_into_one_step() {
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "zhong guo", Some(9..9));
    // The first word picked: it commits, and the rest composes on.
    ins(&mut h, None, "中");
    mark(&mut h, None, "guo", Some(3..3));
    assert_eq!(h.text(), "中guo");
    assert_marked(&mut h, 3..6, Some(6));
    ins(&mut h, None, "国");
    assert_eq!(h.text(), "中国");
    assert_caret(&mut h, 6);
    assert_eq!(depth(&mut h), 1, "commits that follow each other group as typing (G13)");
    h.press("cmd-z");
    assert_eq!(h.text(), "");
}

#[test]
fn a_latin_commit_from_an_input_method_never_pairs() {
    // Shift commits the Latin letters as typed; no auto-pair or input rule applies to a commit (D13).
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "zhongguo", Some(8..8));
    ins(&mut h, None, "zhongguo");
    assert_eq!(h.text(), "zhongguo");
    mark(&mut h, None, "(", Some(1..1));
    ins(&mut h, None, "(");
    assert_eq!((h.text().as_str(), h.head()), ("zhongguo(", 9), "not `()`, as typing gives");
}

#[test]
fn korean_jamo_commit_on_the_next_syllable_and_undo_by_word() {
    // `e4/ime.md` §6.3, Korean 2-set: each syllable is recomposed as its jamo come, committed when the next starts.
    let mut h = Harness::new("", 600., 400.);
    for text in ["ㅎ", "하", "한"] {
        mark(&mut h, None, text, Some(1..1));
        assert_marked(&mut h, 0..3, Some(3));
    }
    // Backspace inside the composition: the input method decomposes.
    mark(&mut h, None, "하", Some(1..1));
    assert_marked(&mut h, 0..3, Some(3));
    // ㄴ then ㅏ: the batchim moves on to the next syllable.
    mark(&mut h, None, "한", Some(1..1));
    ins(&mut h, None, "하");
    mark(&mut h, None, "나", Some(1..1));
    assert_eq!(h.text(), "하나");
    assert_marked(&mut h, 3..6, Some(6));
    // Space commits and types a space.
    ins(&mut h, None, "나");
    ins(&mut h, None, " ");
    assert_eq!(h.text(), "하나 ");
    assert_caret(&mut h, 7);
    assert_eq!(depth(&mut h), 1, "a word is one step, not one per syllable (G13)");
    h.press("cmd-z");
    assert_eq!((h.text().as_str(), h.head()), ("", 0));
}

#[test]
fn a_click_during_a_korean_composition_commits_it() {
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "한", Some(1..1));
    ins(&mut h, None, "한");
    mark(&mut h, None, "ㄱ", Some(1..1));
    assert_marked(&mut h, 3..6, Some(6));
    let p = h.point_at(0);
    h.click(p, 1);
    assert_eq!(h.text(), "한ㄱ", "committed as it stood (G6)");
    assert_eq!(marked(&mut h), None);
    assert!(underlines(&mut h).is_empty());
    assert_eq!(depth(&mut h), 1);
    h.press("cmd-z");
    assert_eq!(h.text(), "");
}

#[test]
fn dead_keys_compose_one_character() {
    // US International ´ then e; backtick then space goes in as one backtick (zed #13838, #52591).
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "´", Some(1..1));
    assert_marked(&mut h, 0..2, Some(2));
    ins(&mut h, None, "é");
    assert_eq!(h.text(), "é");
    assert_caret(&mut h, 2);
    assert_eq!(depth(&mut h), 1);
    mark(&mut h, None, "`", Some(1..1));
    assert_marked(&mut h, 2..3, Some(3));
    ins(&mut h, None, "`");
    assert_eq!(h.text(), "é`", "not a pair of backticks");
    assert_caret(&mut h, 3);
}

#[test]
fn a_dead_key_pending_at_a_click_stays_where_it_was_typed() {
    // zed #62058: a backtick left pending, a click elsewhere, then a key. The click commits the backtick where it
    // was (G6), and the next text lands at the click; on a Mac the `gpui-pre-macos` patch has AppKit drop its
    // pending state on the next frame (only a real Mac shows that part, `e4/ime.md` §6.10).
    let mut h = Harness::new("xy", 600., 400.);
    h.select(Selection::cursor(1));
    mark(&mut h, None, "`", Some(1..1));
    assert_eq!(h.text(), "x`y");
    assert_marked(&mut h, 1..2, Some(2));
    let end = h.caret(3, Assoc::Before);
    h.click(point(end.origin.x + px(40.), end.center().y), 1);
    assert_eq!((h.text().as_str(), marked(&mut h)), ("x`y", None));
    assert_caret(&mut h, 3);
    ins(&mut h, None, "a");
    assert_eq!(h.text(), "x`ya");
    assert_caret(&mut h, 4);
}

#[test]
fn enter_with_a_pending_accent_commits_then_continues_the_list() {
    // D13 "Enter during composition commits first"; the list continues as it would after typing the accent.
    let mut h = Harness::new("- a", 600., 400.);
    h.select(Selection::cursor(3));
    mark(&mut h, None, "´", Some(1..1));
    assert_marked(&mut h, 3..5, Some(5));
    h.press("enter");
    assert_eq!(h.text(), "- a´\n- ");
    assert_eq!(marked(&mut h), None);
    assert_caret(&mut h, 8);
    // Committed first by the input method, then the key: the same.
    let mut h = Harness::new("- a", 600., 400.);
    h.select(Selection::cursor(3));
    ins(&mut h, None, "´");
    h.press("enter");
    assert_eq!(h.text(), "- a´\n- ");
}

#[test]
fn undo_while_composing_cancels_the_composition_only() {
    let mut h = Harness::new("", 600., 400.);
    h.input("ab");
    mark(&mut h, None, "か", Some(1..1));
    assert_marked(&mut h, 2..5, Some(5));
    h.press("cmd-z");
    assert_eq!((h.text().as_str(), marked(&mut h)), ("ab", None), "⌘Z takes back the marked text only");
    assert_caret(&mut h, 2);
    assert_eq!(depth(&mut h), 1, "the typing before is still there to undo");
    h.press("cmd-z");
    assert_eq!(h.text(), "");
}

#[test]
fn other_commands_commit_first_then_run() {
    // ← with a clause selected (the input method passed the key on): the composition commits, caret after it,
    // then the caret moves over the committed text as over any text (G3).
    let mut h = Harness::new("ab", 600., 400.);
    h.select(Selection::cursor(2));
    mark(&mut h, None, "か", Some(0..1));
    assert_marked(&mut h, 2..5, None);
    h.press("left");
    assert_eq!((h.text().as_str(), marked(&mut h)), ("abか", None));
    assert_caret(&mut h, 2);
    assert_eq!(depth(&mut h), 1);
}

#[test]
fn the_emoji_picker_inserts_and_replaces_like_text() {
    let mut h = Harness::new("", 600., 400.);
    h.input("ab");
    ins(&mut h, None, "😀");
    assert_eq!(h.text(), "ab😀");
    assert_caret(&mut h, 6);
    let selected = query(&mut h, |ed, w, cx| ed.selected_text_range(false, w, cx)).map(|s| (s.range, s.reversed));
    assert_eq!(selected, Some((4..4, false)), "a surrogate pair is two UTF-16 units");
    // Over a selection.
    let mut h = Harness::new("abcd", 600., 400.);
    h.select(Selection::single(SelRange::range(1, 3)));
    ins(&mut h, Some(1..3), "😀");
    assert_eq!(h.text(), "a😀d");
    assert_caret(&mut h, 5);
    let b = query(&mut h, |ed, w, cx| ed.bounds_for_range(1..3, Bounds::default(), w, cx)).expect("on screen");
    assert!(b.size.width > px(0.), "{b:?}");
}

#[test]
fn dictation_replacing_a_range_keeps_the_caret() {
    // `e4/ime.md` §6.6, G12: the caret maps through the replacement; it isn't moved to its end.
    let mut h = Harness::new("hello wrld", 600., 400.);
    h.select(Selection::cursor(10));
    ins(&mut h, Some(6..10), "world");
    assert_eq!(h.text(), "hello world");
    assert_caret(&mut h, 11);
    assert_eq!(depth(&mut h), 1);
    h.press("cmd-z");
    assert_eq!(h.text(), "hello wrld");

    let mut h = Harness::new("hello wrld", 600., 400.);
    h.select(Selection::cursor(5));
    ins(&mut h, Some(6..10), "world");
    assert_eq!(h.text(), "hello world");
    assert_caret(&mut h, 5);
}

#[test]
fn a_range_replacement_applies_no_input_rule_or_pair() {
    let mut h = Harness::new("item", 600., 400.);
    h.select(Selection::cursor(4));
    ins(&mut h, Some(0..0), "- ");
    assert_eq!(h.text(), "- item", "the bytes as given");
    assert_caret(&mut h, 6);
    ins(&mut h, Some(6..6), "(");
    assert_eq!(h.text(), "- item(", "no closing bracket");
}

#[test]
fn autocorrect_keeps_the_caret_after_the_space_and_undoes_on_its_own() {
    // `e4/ime.md` §6.7: `teh ` → `the `, the caret after the space, one step back to `teh `.
    let mut h = Harness::new("", 600., 400.);
    h.input("teh ");
    let typed = depth(&mut h);
    ins(&mut h, Some(0..3), "the");
    assert_eq!(h.text(), "the ");
    assert_caret(&mut h, 4);
    assert_eq!(depth(&mut h), typed + 1, "a correction is a step of its own");
    h.press("cmd-z");
    assert_eq!((h.text().as_str(), h.head()), ("teh ", 4));
}

#[test]
fn the_editable_range_is_the_caret_s_block() {
    // G1: the input method sees the active block only.
    let doc = "# a\n\nbody\n";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(doc.find("body").unwrap() + 2));
    let range = query(&mut h, |ed, w, cx| ed.text_input_editable_range(w, cx)).expect("a block");
    let expected = h.read(|ed| ed.state().syntax().block_at(7).map(|(_, start, block)| start..start + block.len())).unwrap();
    assert_eq!(range, expected);
    assert!(range.start > 0 && doc[range.clone()].contains("body"), "{range:?}");
}

#[test]
fn bounds_for_marked_text_that_wraps_cover_both_rows() {
    // Not a caret-sized box (zed #59636): the union of the rows, from the leftmost row's start.
    let mut h = Harness::new("", 300., 400.);
    let text = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほ";
    let n = text.encode_utf16().count();
    mark(&mut h, None, text, Some(n..n));
    let b = query(&mut h, |ed, w, cx| ed.bounds_for_range(0..n, Bounds::default(), w, cx)).expect("on screen");
    let line = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    assert!(f32::from(b.size.height) >= 2.0 * line - 1.0, "two rows: {b:?}");
    let start = h.caret(0, Assoc::After);
    assert!((f32::from(b.origin.x) - caret_x(start)).abs() < 1.0, "from the column's start");
    assert_eq!(h.read(|ed| ed.marked_range()), Some(0..text.len()));
}

#[test]
fn bounds_for_a_range_off_screen_is_none() {
    let doc: String = (0..200).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let mut h = Harness::new(&doc, 600., 400.);
    h.wheel(-3000.);
    let b = query(&mut h, |ed, w, cx| ed.bounds_for_range(0..1, Bounds::default(), w, cx));
    assert_eq!(b, None);
}

#[test]
fn character_index_for_a_point_on_hidden_markers_takes_the_left_position() {
    // G10: through the conceal map with `Bias::Left`. `**` is hidden (the caret is outside the span); a point at
    // `b` gives the position before the markers, where a click (on its side) lands after them.
    let doc = "x **bold** y";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(doc.len()));
    let b = h.caret(4, Assoc::After);
    let p = point(b.origin.x + px(1.), b.center().y);
    let index = query(&mut h, |ed, w, cx| ed.character_index_for_point(p, w, cx));
    assert_eq!(index, Some(2));
    let outside = point(px(5.), px(395.));
    assert_eq!(query(&mut h, |ed, w, cx| ed.character_index_for_point(outside, w, cx)), None, "off the text");
    let away: Point<Pixels> = point(px(-50.), px(-50.));
    assert_eq!(query(&mut h, |ed, w, cx| ed.character_index_for_point(away, w, cx)), None, "off the element");
}

#[test]
fn text_for_a_range_splitting_a_surrogate_pair_snaps_to_the_character() {
    let mut h = Harness::new("a😀b", 600., 400.);
    let mut adjusted = None;
    let text = query(&mut h, |ed, w, cx| ed.text_for_range(2..4, &mut adjusted, w, cx));
    assert_eq!((text.as_deref(), adjusted), (Some("😀b"), Some(1..4)));
}

#[test]
fn marked_text_with_a_line_break_commits_instead() {
    // G5: a composition never holds a line break.
    let mut h = Harness::new("", 600., 400.);
    mark(&mut h, None, "a\nb", None);
    assert_eq!((h.text().as_str(), marked(&mut h)), ("a\nb", None));
    assert_caret(&mut h, 3);
}

#[test]
fn a_composition_over_a_selection_across_blocks_deletes_first() {
    // G5: a composition never spans a block split. The selection's text goes as a step of its own; the
    // composition starts at the caret, in one block.
    let doc = "one\n\ntwo";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::single(SelRange::range(1, 7)));
    mark(&mut h, None, "x", Some(1..1));
    assert_eq!(h.text(), "oxo");
    assert_marked(&mut h, 1..2, Some(2));
    assert_eq!(depth(&mut h), 1, "the deletion is one step");
    mark(&mut h, None, "", None);
    assert_eq!((h.text().as_str(), depth(&mut h)), ("oo", 1), "a cancel keeps the deletion");
    h.press("cmd-z");
    assert_eq!(h.text(), doc);
}

#[test]
fn a_read_only_document_has_no_input_method() {
    // G15.
    let mut h = Harness::new("keep", 600., 400.);
    h.update(|ed, cx| ed.set_config(std::sync::Arc::new(Config { read_only: true, ..Config::default() }), cx));
    assert!(!query(&mut h, |ed, w, cx| ed.accepts_text_input(w, cx)));
    assert!(query(&mut h, |ed, w, cx| ed.selected_text_range(false, w, cx)).is_none());
    assert!(query(&mut h, |ed, w, cx| ed.selected_text_range(true, w, cx)).is_some(), "unless asked regardless");
}

#[test]
fn a_selection_set_from_elsewhere_or_focus_loss_commits() {
    // G9 and G7.
    let mut h = Harness::new("ab", 600., 400.);
    h.select(Selection::cursor(2));
    mark(&mut h, None, "か", Some(1..1));
    h.select(Selection::cursor(0));
    assert_eq!((h.text().as_str(), marked(&mut h), sel(&mut h)), ("abか", None, (0, 0)));

    let mut h = Harness::new("ab", 600., 400.);
    // Focus events reach listeners only in an active window (`gpui/window.rs:3534-3545`).
    h.with_window(|_, window, _| window.activate_window());
    h.frame();
    h.select(Selection::cursor(2));
    mark(&mut h, None, "か", Some(1..1));
    h.with_window(|_, window, cx| window.blur(cx));
    h.frame();
    assert_eq!((h.text().as_str(), marked(&mut h)), ("abか", None));
    assert_eq!(depth(&mut h), 1);
}

#[test]
fn text_assistance_is_off_in_code() {
    // `typora-bugs.md` row 52: no autocorrect or suggestions in code spans and blocks.
    let doc = "plain `code` text\n\n```\nfn main\n```\n";
    let mut h = Harness::new(doc, 600., 400.);
    let at = |h: &mut Harness, pos: usize| {
        h.select(Selection::cursor(pos));
        query(h, |ed, w, cx| ed.text_input_configuration(w, cx))
    };
    let prose = at(&mut h, 2);
    assert!(prose.autocorrect && prose.suggestions);
    let span = at(&mut h, doc.find("code").unwrap() + 2);
    assert!(!span.autocorrect && !span.suggestions);
    let block = at(&mut h, doc.find("fn").unwrap() + 1);
    assert!(!block.autocorrect && !block.suggestions);
}

/// One step of a person composing: a composition update, a commit, a cancel, an unmark, a typed key, a click,
/// ⌘Z or Enter.
#[derive(Clone, Debug)]
enum Op {
    Mark(&'static str, Option<(usize, usize)>),
    Commit(&'static str),
    Cancel,
    Unmark,
    Type(char),
    Click(f64),
    Undo,
    Enter,
}

const MARKS: &[&str] = &["k", "か", "かな", "仮名", "ㅎ", "한", "´", "`", "😀", "zh ong", "にほん"];
const COMMITS: &[&str] = &["書", "é", "`", "한", "中国", "*"];

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        4 => (prop::sample::select(MARKS), prop::option::of((0usize..4, 0usize..4))).prop_map(|(t, s)| Op::Mark(t, s)),
        2 => prop::sample::select(COMMITS).prop_map(Op::Commit),
        1 => Just(Op::Cancel),
        1 => Just(Op::Unmark),
        2 => prop::sample::select(vec!['a', ' ', '(', '`', '*']).prop_map(Op::Type),
        1 => (0.0..1.0f64).prop_map(Op::Click),
        1 => Just(Op::Undo),
        1 => Just(Op::Enter),
    ]
}

/// Where a composition started: the document then, the caret then.
struct Start {
    doc: String,
    at: usize,
    selection: (usize, usize),
}

proptest! {
    #![proptest_config(crate::proptest_config(64))]

    /// Whatever the interleaving, a composition only ever changes its own range's bytes: while composing the
    /// document is the text before it with the marked text at its place, a commit puts the committed text there,
    /// and a cancel (or ⌘Z) gives back exactly the document and caret from before it.
    #[test]
    fn compositions_never_touch_bytes_outside_their_range(ops in prop::collection::vec(op(), 1..14)) {
        let mut h = Harness::new("alpha beta\n\ngamma", 600., 400.);
        let mut start: Option<Start> = None;
        for op in ops {
            let before = h.text();
            match op.clone() {
                Op::Mark(text, selected) => {
                    if start.is_none() {
                        let main = h.main();
                        prop_assume!(main.is_empty());
                        start = Some(Start { doc: before.clone(), at: main.head(), selection: (main.anchor(), main.head()) });
                    }
                    let n = text.encode_utf16().count();
                    let selected = selected.map(|(a, b)| a.min(n).min(b.min(n))..a.min(n).max(b.min(n)));
                    mark(&mut h, None, text, selected);
                    let s = start.as_ref().unwrap();
                    prop_assert_eq!(h.text(), format!("{}{}{}", &s.doc[..s.at], text, &s.doc[s.at..]));
                    prop_assert_eq!(marked(&mut h), Some(s.at..s.at + text.len()));
                    let main = h.main();
                    prop_assert!(s.at <= main.from() && main.to() <= s.at + text.len(), "the selection is in the marked text");
                }
                Op::Commit(text) => {
                    ins(&mut h, None, text);
                    if let Some(s) = start.take() {
                        prop_assert_eq!(h.text(), format!("{}{}{}", &s.doc[..s.at], text, &s.doc[s.at..]));
                        prop_assert_eq!(h.head(), s.at + text.len());
                    }
                }
                Op::Cancel | Op::Undo => {
                    if matches!(op, Op::Cancel) {
                        mark(&mut h, None, "", None);
                    } else {
                        h.press("cmd-z");
                    }
                    if let Some(s) = start.take() {
                        prop_assert_eq!(h.text(), s.doc);
                        prop_assert_eq!(sel(&mut h), s.selection);
                    }
                }
                Op::Unmark => {
                    ime(&mut h, |ed, w, cx| ed.unmark_text(w, cx));
                    start = None;
                    prop_assert_eq!(h.text(), before);
                }
                Op::Type(c) => {
                    h.input(&c.to_string());
                    if let Some(s) = start.take() {
                        // A key while composing is the input method's commit of it.
                        prop_assert_eq!(h.text(), format!("{}{}{}", &s.doc[..s.at], c, &s.doc[s.at..]));
                    }
                }
                Op::Click(frac) => {
                    let mut pos = (frac * before.len() as f64) as usize;
                    while !before.is_char_boundary(pos) {
                        pos -= 1;
                    }
                    let p = h.point_at(pos);
                    h.click(p, 1);
                    start = None;
                    prop_assert_eq!(h.text(), before, "a click commits as it stands");
                }
                Op::Enter => {
                    let marked_end = marked(&mut h).map(|m| m.end);
                    h.press("enter");
                    if let (Some(s), Some(end)) = (start.take(), marked_end) {
                        let text = h.text();
                        prop_assert_eq!(&text[..s.at], &s.doc[..s.at]);
                        prop_assert_eq!(&text[..end], &before[..end], "the marked text stays as it was");
                    }
                }
            }
            prop_assert_eq!(marked(&mut h).is_some(), start.is_some());
        }
    }
}

#[test]
fn a_point_in_a_rows_last_glyph_takes_its_nearer_edge() {
    // GPUI's `closest_index_for_x` gives the text's end anywhere past the last glyph's start; a click (and an
    // input method's point query) 1 px into `d` belongs before it.
    for doc in ["ab     cd", "ab     cd\n\nnext", "- ab cd\n- e"] {
        let mut h = Harness::new(doc, 600., 200.);
        let d = doc.find("cd").unwrap() + 1;
        let p = h.point_at(d);
        h.click(p, 1);
        assert_eq!(h.head(), d, "{doc:?}");
        let index = query(&mut h, |ed, w, cx| ed.character_index_for_point(p, w, cx));
        assert_eq!(index, Some(d), "{doc:?}");
    }
}

#[test]
fn marked_text_with_a_line_break_goes_in_as_written_in_a_table_cell() {
    // Review (E4): the commit of marked text holding a line break went through typing, which in a table cell
    // escapes it (`a b`, pipes escaped). It goes in as the input method wrote it, over the selection.
    let doc = "| a | b |\n| - | - |\n| c | d |\n";
    let mut h = Harness::new(doc, 600., 400.);
    let at = doc.find('c').unwrap() + 1;
    h.select(Selection::cursor(at));
    mark(&mut h, None, "x\ny", None);
    assert_eq!(h.text(), format!("{}x\ny{}", &doc[..at], &doc[at..]));
    assert_eq!((marked(&mut h), h.head()), (None, at + 3));
}

#[test]
fn typing_after_a_correction_is_a_step_of_its_own() {
    // Review (E4): a range replacement isolated only from what came before, so typing right after joined it and
    // ⌘Z took both back. A correction is a step on both sides.
    let mut h = Harness::new("", 600., 400.);
    h.input("teh ");
    ins(&mut h, Some(0..3), "the");
    h.input("cat");
    assert_eq!(h.text(), "the cat");
    h.press("cmd-z");
    assert_eq!(h.text(), "the ", "⌘Z takes back the typing after the correction only");
    h.press("cmd-z");
    assert_eq!(h.text(), "teh ", "then the correction");
}

#[test]
fn turning_read_only_mid_composition_commits_it() {
    // Review (E4): no input method can end a composition once the document takes no text, so the preedit stayed
    // marked in the document. Turning read-only commits it as it stands.
    let mut h = Harness::new("ab", 600., 400.);
    h.select(Selection::cursor(2));
    mark(&mut h, None, "か", Some(1..1));
    h.update(|ed, cx| ed.set_config(std::sync::Arc::new(Config { read_only: true, ..Config::default() }), cx));
    assert_eq!((h.text().as_str(), marked(&mut h)), ("abか", None));
    assert!(underlines(&mut h).is_empty());
    assert_eq!(depth(&mut h), 1);
}

#[test]
fn character_index_past_a_short_rows_text_is_none() {
    // Review (E4): a point in the whitespace right of a short row answered the row's end; it is off the text
    // (`NSNotFound`), though a click there still lands at the row's end.
    let doc = "short\n\nA much longer paragraph of words below it";
    let mut h = Harness::new(doc, 600., 400.);
    let end = h.caret(5, Assoc::Before);
    let past = point(end.origin.x + px(120.), end.center().y);
    assert_eq!(query(&mut h, |ed, w, cx| ed.character_index_for_point(past, w, cx)), None);
    let on = h.point_at(2);
    assert_eq!(query(&mut h, |ed, w, cx| ed.character_index_for_point(on, w, cx)), Some(2));
    h.click(past, 1);
    assert_eq!(h.head(), 5, "a click clamps to the row's end");
}
