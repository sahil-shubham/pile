//! The command rule tables (`research/editor-core/e2/commands.md` §3, AppKit's probes in `infra.md` §2-3, Zed's
//! and CM6's tests). `‸` is a caret, `«…»` a selection (anchor at `«`), `»…«` one with its head first.

use std::sync::Arc;

use super::*;
use crate::decoration::{LineBreaks, ViewMode};
use crate::state::Config;

/// A state from a marked document; several carets allowed. Line breaks show (the default).
pub(crate) fn state_of(marked: &str) -> EditorState {
    state_with(marked, LineBreaks::Shown)
}

/// [`state_of`] with line breaks shown as `line_breaks` says.
pub(crate) fn state_with(marked: &str, line_breaks: LineBreaks) -> EditorState {
    let mut doc = String::new();
    let mut ranges = Vec::new();
    let mut anchor: Option<(usize, bool)> = None;
    for c in marked.chars() {
        match c {
            '‸' => ranges.push(SelRange::cursor(doc.len())),
            '«' => match anchor.take() {
                Some((a, false)) => ranges.push(SelRange::range(doc.len(), a)),
                _ => anchor = Some((doc.len(), true)),
            },
            '»' => match anchor.take() {
                Some((a, true)) => ranges.push(SelRange::range(a, doc.len())),
                _ => anchor = Some((doc.len(), false)),
            },
            _ => doc.push(c),
        }
    }
    if ranges.is_empty() {
        ranges.push(SelRange::cursor(0));
    }
    let config = Config { multiple_selections: true, line_breaks, ..Config::default() };
    EditorState::with_selection(Text::from_str(&doc), Selection::new(ranges, 0), Arc::new(config))
}

/// [`state_of`] shown in `mode`.
pub(crate) fn state_in(marked: &str, mode: ViewMode) -> EditorState {
    let state = state_of(marked);
    let config = Config { mode, ..(**state.config()).clone() };
    state.reconfigure(Arc::new(config))
}

/// The state's document with its selection marked.
pub(crate) fn marked(state: &EditorState) -> String {
    let doc = state.doc().to_string();
    let mut marks: Vec<(usize, &str)> = Vec::new();
    for r in state.selection().ranges() {
        if r.is_empty() {
            marks.push((r.head(), "‸"));
        } else if r.anchor() < r.head() {
            marks.push((r.anchor(), "«"));
            marks.push((r.head(), "»"));
        } else {
            marks.push((r.head(), "»"));
            marks.push((r.anchor(), "«"));
        }
    }
    marks.sort_by_key(|&(p, _)| p);
    let mut out = String::new();
    let mut pos = 0;
    for (at, m) in marks {
        out.push_str(&doc[pos..at]);
        out.push_str(m);
        pos = at;
    }
    out.push_str(&doc[pos..]);
    out
}

#[track_caller]
pub(crate) fn check(before: &str, command: Command, after: &str) {
    check_with(LineBreaks::Shown, before, command, after);
}

/// [`check`] with soft breaks joined, as CommonMark shows them.
#[track_caller]
fn check_joined(before: &str, command: Command, after: &str) {
    check_with(LineBreaks::Joined, before, command, after);
}

#[track_caller]
fn check_with(line_breaks: LineBreaks, before: &str, command: Command, after: &str) {
    let state = state_with(before, line_breaks);
    let result = command(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
    assert_eq!(result, after, "{before:?} ({line_breaks:?})");
}

#[track_caller]
fn no_op(before: &str, command: Command) {
    assert!(command(&state_of(before)).is_none(), "{before:?} should do nothing");
}

#[test]
fn character_motion_steps_over_clusters_and_whole_line_breaks() {
    check("a‸e\u{301}b", move_char_forward, "ae\u{301}‸b");
    check("ae\u{301}‸b", move_char_backward, "a‸e\u{301}b");
    check("a‸👍🏽b", move_char_forward, "a👍🏽‸b");
    check("a‸\r\nb", move_char_forward, "a\r\n‸b");
    check("a\r\n‸b", move_char_backward, "a‸\r\nb");
    check("a\r‸b", move_char_backward, "a‸\rb");
    no_op("‸ab", move_char_backward);
    no_op("ab‸", move_char_forward);
    // A selection collapses to its edge first.
    check("a«bc»d", move_char_backward, "a‸bcd");
    check("a«bc»d", move_char_forward, "abc‸d");
    check("a«bc»d", select_char_forward, "a«bcd»");
}

#[test]
fn the_caret_never_stops_inside_a_hidden_prefix() {
    check("- a‸\n- b", move_char_forward, "- a\n- ‸b");
    // ← walks into the line's own marker, which shows as its source there (W10); then to the line above.
    check("- a\n- ‸b", move_char_backward, "- a\n-‸ b");
    check("- a\n‸- b", move_char_backward, "- a‸\n- b");
    // Only the innermost marker: an outer quote's `>` is no stop.
    check("> > ‸q", move_char_backward, "> >‸ q");
    no_op("> ‸> q", move_char_backward);
    check("# Ti‸tle", move_to_paragraph_start, "# ‸Title");
    check("- [ ] ta‸sk", move_to_paragraph_start, "- [ ] ‸task");
    check("‸x\n\n| a |\n|---|\n| b |", move_to_document_end, "x\n\n| a |\n|---|\n| b‸ |");
    // The delimiter row is passed over, and a row's pipes and padding (D17, `e6/tables.md` §0.3).
    check("| a |‸\n|---|\n| b |", move_char_forward, "| a |\n|---|\n| ‸b |");
    check("| a |\n|---|\n‸| b |", move_char_backward, "| a‸ |\n|---|\n| b |");
    // A setext underline is passed over; an ATX heading being typed is not hidden.
    check("Title‸\n===\nnext", move_char_forward, "Title\n===\n‸next");
    check("a‸\n# \nb", move_char_forward, "a\n# ‸\nb");
}

#[test]
fn word_motion_follows_appkit() {
    check("‸Hello, world!", move_word_forward, "Hello‸, world!");
    check("Hello‸, world!", move_word_forward, "Hello, world‸!");
    check("Hello, world‸!", move_word_forward, "Hello, world!‸");
    check("Hello, world!‸", move_word_backward, "Hello, ‸world!");
    check("one‸\n\ntwo three", move_word_forward, "one\n\ntwo‸ three");
    check("one\n\n‸two", move_word_backward, "‸one\n\ntwo");
    check("it's e.g.‸ x", move_word_backward, "it's ‸e.g. x");
    // A task's hidden `[x]` is no word: back from the text's start goes to the line above.
    check("one\n- [x] ‸item", move_word_backward, "‸one\n- [x] item");
    check("‸a b", select_word_forward, "«a» b");
}

#[test]
fn paragraph_and_document_edges() {
    // A paragraph is what shows as one. With line breaks shown (Typora's default), each source line is one.
    check("ab‸c\ndef", move_to_paragraph_end, "abc‸\ndef");
    check("abc\nd‸ef", move_to_paragraph_start, "abc\n‸def");
    // Joined: lines joined at soft breaks, ended by a hard break or a blank line.
    check_joined("ab‸c\ndef", move_to_paragraph_end, "abc\ndef‸");
    check_joined("abc\nd‸ef", move_to_paragraph_start, "‸abc\ndef");
    check_joined("ab‸c  \ndef", move_to_paragraph_end, "abc  ‸\ndef");
    check_joined("abc\n\nd‸ef", move_to_paragraph_start, "abc\n\n‸def");
    check("abc\n\nd‸ef", move_to_paragraph_start, "abc\n\n‸def");
    check("abc\n\nd‸ef", select_to_paragraph_start, "abc\n\n»d«ef");
    check("- a‸b\n- cd", move_to_paragraph_end, "- ab‸\n- cd");
    check("a‸b\nc‸d", move_to_document_end, "ab\ncd‸");
    check("# H\nx‸", move_to_document_start, "# ‸H\nx");
    check("ab‸", select_all, "«ab»");
}

#[test]
fn paragraph_motion_follows_appkit() {
    // `probes/appkit/paragraph.swift`, on "ab\ncd\nef" and "ab\ncd\nef\ngh", as list items: in Markdown, lines
    // without a blank between are one paragraph (a soft break), so each probe paragraph is an item here.
    check("- ab\n- cd\n- ef‸", move_paragraph_backward, "- ab\n- cd\n- ‸ef");
    check("- ab\n- cd\n- ‸ef", move_paragraph_backward, "- ab\n- ‸cd\n- ef");
    check("- ab\n- c‸d\n- ef", move_paragraph_backward, "- ab\n- ‸cd\n- ef");
    check("- ab\n- cd‸\n- ef", move_paragraph_backward, "- ab\n- ‸cd\n- ef");
    check("- ab\n- c«d»\n- ef", move_paragraph_backward, "- ab\n- ‸cd\n- ef");
    check("- ‸ab\n- cd", move_paragraph_backward, "- ‸ab\n- cd");
    check("- ‸ab\n- cd\n- ef", move_paragraph_forward, "- ab‸\n- cd\n- ef");
    check("- ab\n- ‸cd\n- ef", move_paragraph_forward, "- ab\n- cd‸\n- ef");
    check("- ab\n- cd‸\n- ef", move_paragraph_forward, "- ab\n- cd\n- ef‸");
    check("- ab\n- c«d»\n- ef", move_paragraph_forward, "- ab\n- cd‸\n- ef");
    check("- a\n- ‸b", move_paragraph_backward, "- ‸a\n- b");
    // ⌥⇧↑ goes where ⌥↑ goes; ⌥⇧↓ to the next paragraph's start.
    check("- ab\n- c‸d\n- ef", select_paragraph_backward, "- ab\n- »c«d\n- ef");
    check("- ab\n- »c«d\n- ef", select_paragraph_backward, "- »ab\n- c«d\n- ef");
    check("- ab\n- c‸d\n- ef", select_paragraph_forward, "- ab\n- c«d\n- »ef");
    check("- ab\n- c«d\n- »ef", select_paragraph_forward, "- ab\n- c«d\n- ef»");
    check("- ab\n- cd‸\n- ef", select_paragraph_forward, "- ab\n- cd«\n- »ef");
    check("- ab\n- ‸\n- cd", select_paragraph_forward, "- ab\n- «\n- »cd");
    // A head that would cross the anchor stops on it.
    check("- ab\n- c«d\n- »ef\n- gh", select_paragraph_backward, "- ab\n- c‸d\n- ef\n- gh");
    check("- ab\n- »cd\n- e«f\n- gh", select_paragraph_forward, "- ab\n- cd\n- »e«f\n- gh");
    check("- ab\n- cd\n- »e«f\n- gh", select_paragraph_forward, "- ab\n- cd\n- e‸f\n- gh");
    check("- a‸\n- b", select_paragraph_forward, "- a«\n- »b");
    // Joined, lines joined at a soft break are one paragraph, as they show; a hard break or a blank line ends one.
    check_joined("ab\nc‸d\n\nef", move_paragraph_backward, "‸ab\ncd\n\nef");
    check_joined("‸ab\ncd\n\nef", move_paragraph_forward, "ab\ncd‸\n\nef");
    check_joined("ab  \nc‸d", move_paragraph_backward, "ab  \n‸cd");
    // Shown, each source line is its own, as the probe's lines were.
    check("ab\nc‸d\n\nef", move_paragraph_backward, "ab\n‸cd\n\nef");
    check("‸ab\ncd\n\nef", move_paragraph_forward, "ab‸\ncd\n\nef");
    check("ab\nc‸d\nef", select_paragraph_forward, "ab\nc«d\n»ef");
}

#[test]
fn backspace_follows_appkit_per_script() {
    // Whole clusters: Latin with combining marks, Cyrillic, emoji, Hangul.
    check("xe\u{323}\u{302}‸", delete_char_backward, "x‸");
    check("x👍🏽‸", delete_char_backward, "x‸");
    check("x1\u{fe0f}\u{20e3}‸", delete_char_backward, "x‸");
    check("x🇯🇵‸", delete_char_backward, "x‸");
    check("x\u{1100}\u{1161}\u{11a8}‸", delete_char_backward, "x‸");
    // One code point: Arabic, Hebrew, Devanagari, Thai.
    check("ب\u{64e}‸", delete_char_backward, "ب‸");
    check("כ\u{5bc}\u{5b8}‸", delete_char_backward, "כ\u{5bc}‸");
    check("क\u{93f}‸", delete_char_backward, "क‸");
    check("ก\u{e35}\u{e48}‸", delete_char_backward, "ก\u{e35}‸");
    // Forward deletes the whole cluster.
    check("‸क\u{93f}x", delete_char_forward, "‸x");
}

#[test]
fn backspace_and_delete_take_line_breaks_whole() {
    check("a\r\n‸b", delete_char_backward, "a‸b");
    // A caret inside a CRLF is at the break's start: the break stays one unit.
    check("a\r‸\nb", delete_char_forward, "a‸b");
    check("a\r‸\nb", delete_char_backward, "‸\r\nb");
    check("a‸\r\nb", delete_char_forward, "a‸b");
    check("a«bc»d", delete_char_backward, "a‸d");
    no_op("‸ab", delete_char_backward);
    no_op("ab‸", delete_char_forward);
    // At a line's text start, the break goes with the hidden prefix.
    check("para\n- ‸item", delete_char_backward, "para‸item");
}

#[test]
fn control_backspace_removes_one_code_point() {
    check("é‸", delete_backward_by_decomposing, "e‸");
    check("e\u{301}‸", delete_backward_by_decomposing, "e‸");
    check("한‸", delete_backward_by_decomposing, "\u{1112}\u{1161}‸");
    check("ab‸", delete_backward_by_decomposing, "a‸");
}

#[test]
fn word_deletion() {
    // CM6's deleteGroup tests, adjusted to AppKit (`e2/commands.md` §6.1.1).
    check("one ‸two three", delete_word_forward, "one ‸ three");
    check("one‸ two three", delete_word_forward, "one‸ three");
    check("one‸...two", delete_word_forward, "one‸");
    check("one‸  \ttwo", delete_word_forward, "one‸");
    check("one two‸ three", delete_word_backward, "one ‸ three");
    check("one two ‸three", delete_word_backward, "one ‸three");
    check("one...‸two", delete_word_backward, "‸two");
    check("one \t ‸two", delete_word_backward, "‸two");
    check("one\n‸two", delete_word_backward, "one‸two");
    check("one‸\ntwo", delete_word_forward, "one‸two");
    check("Hello, world! ‸", delete_word_backward, "Hello, ‸");
    // Punctuation from any script is a separator (Armenian full stop), symbols and emoji are not.
    check("x word\u{589} ‸", delete_word_backward, "x ‸");
    check("x 👍 ‸", delete_word_backward, "x ‸");
    no_op("‸one", delete_word_backward);
}

#[test]
fn paragraph_start_deletion() {
    check("abc‸def", delete_to_paragraph_start, "‸def");
    check("x\n\n‸def", delete_to_paragraph_start, "x\n‸def");
    check("x\nd‸ef", delete_to_paragraph_start, "x\n‸ef");
    check_joined("x\nd‸ef", delete_to_paragraph_start, "‸ef");
    check("- ab‸c", delete_to_paragraph_start, "- ‸c");
}

#[test]
fn transpose_follows_zed_and_appkit() {
    // Zed's `test_transpose` (`editor_tests.rs:9446-9540`), by cluster.
    check("a‸bc", transpose, "ba‸c");
    check("ba‸c", transpose, "bca‸");
    check("bca‸", transpose, "bac‸");
    check("abc‸\nde", transpose, "acb‸\nde");
    check("acb\n‸de", transpose, "acbd\n‸e");
    check("acbd\n‸e", transpose, "acbde\n‸");
    check("a‸👍🏽c", transpose, "👍🏽a‸c");
    no_op("‸abc", transpose);
    no_op("«ab»c", transpose);
    check("a‸bc‸de", transpose, "ba‸dc‸e");
    // A caret with nothing to swap stays, and stays main.
    check("‸ab‸c", transpose, "‸acb‸");
}

#[test]
fn split_line_keeps_the_caret() {
    check("a‸bc", split_line, "a‸\nbc");
    check("a\r\nb‸c", split_line, "a\r\nb‸\r\nc");
    check("a«b»c", split_line, "a‸\nc");
}

#[test]
fn literal_inserts_skip_structure_and_pairing() {
    check("- a‸b", insert_newline_ignoring_field_editor, "- a\n‸b");
    check("a\r\nb‸c", insert_newline_ignoring_field_editor, "a\r\nb\r\n‸c");
    check("a«b»c", insert_newline_ignoring_field_editor, "a\n‸c");
    check("- a‸", insert_tab_ignoring_field_editor, "- a\t‸");
    check("- a\n- ‸b", insert_tab_ignoring_field_editor, "- a\n- \t‸b");
    check("‸", insert_double_quote_ignoring_substitution, "\"‸");
    check("(‸", insert_single_quote_ignoring_substitution, "('‸");
    check("«ab»", insert_single_quote_ignoring_substitution, "'‸");
}

#[test]
fn select_word_and_line() {
    let state = state_of("**bold** it's");
    let range = word_at(&state, 3, Assoc::After);
    assert_eq!((range.from(), range.to()), (2, 6));
    let range = word_at(&state, 0, Assoc::Before);
    assert_eq!((range.from(), range.to()), (0, 1), "at a line's start it looks forward");
    let range = word_at(&state, 13, Assoc::After);
    assert_eq!((range.from(), range.to()), (9, 13), "at its end, back");
    let state = state_of("- item\n- two");
    let range = word_at(&state, 0, Assoc::After);
    assert_eq!((range.from(), range.to()), (2, 6), "the hidden bullet isn't a word");
    let range = line_at(&state, 4);
    assert_eq!((range.from(), range.to()), (2, 7));
    check("a‸b\ncd\nef", select_line, "«ab\n»cd\nef");
    check("a«b\nc»d\nef", select_line, "«ab\ncd\n»ef");
    check("a«b\n»cd", select_line, "«ab\n»cd");
}

#[test]
fn select_word_takes_the_word_on_the_carets_side() {
    check("al‸pha beta", select_word, "«alpha» beta");
    check("alpha‸ beta", select_word, "«alpha» beta");
    check("‸alpha beta", select_word, "«alpha» beta");
    check("al‸pha «be»ta", select_word, "«alpha» «be»ta");
    no_op("a«lph»a", select_word);
}

#[test]
fn select_line_from_a_lines_start_takes_that_line() {
    // Typora 1.3 "Correct range for select line when caret is at the beginning of a line" (`typora-bugs.md`).
    check("‸ab\ncd\nef", select_line, "«ab\n»cd\nef");
    check("ab\n‸cd\nef", select_line, "ab\n«cd\n»ef");
    check("ab\ncd\n‸ef", select_line, "ab\ncd\n«ef»");
    check("- a\n- ‸b", select_line, "- a\n- «b»");
}

#[test]
fn select_all_takes_every_byte_whatever_is_at_the_edges() {
    // Typora 0.9.54 "select all not work when first/last element is image or styled text".
    check("**bold** mid *em*‸", select_all, "«**bold** mid *em*»");
    check("![i](a.png)\n\nx‸\n\n![[b.png]]", select_all, "«![i](a.png)\n\nx\n\n![[b.png]]»");
    check("# H‸\n\n- [ ] task", select_all, "«# H\n\n- [ ] task»");
}

#[test]
fn triple_click_takes_the_paragraph_as_it_shows() {
    // Typora 1.3 "Correct range for triple click" (`typora-bugs.md` row 31): the paragraph as it shows, with its
    // break, from where its text starts.
    let line = |state: &EditorState, pos: usize| {
        let r = line_at(state, pos);
        (r.from(), r.to())
    };
    let doc = "alpha\nbeta\ngamma\n\nnext";
    assert_eq!(line(&state_of(doc), 7), (6, 11), "shown: the source line");
    assert_eq!(line(&state_with(doc, LineBreaks::Joined), 7), (0, 17), "joined: the lines joined at soft breaks");
    assert_eq!(line(&state_with("- a\n  b\n- c", LineBreaks::Joined), 6), (2, 8), "an item's text, not the next item");
}

#[test]
fn kill_and_yank_use_their_own_buffer() {
    // Zed's kill ring tests (`editor_tests.rs:10685-10792`), with Markdown paragraphs: ⌃K kills to the end of the
    // paragraph as it shows, then its line break. Shown, that's one source line, then its break.
    let mut ring = KillRing::default();
    let mut state = state_of("‸one\ntwo\n\nthree");
    for _ in 0..2 {
        state = state.update(ring.kill(&state).unwrap()).state();
    }
    assert_eq!(marked(&state), "‸two\n\nthree");
    assert_eq!(ring.text(), "one\n");
    // Joined, the soft-broken lines are one paragraph.
    let mut ring = KillRing::default();
    let mut state = state_with("‸one\ntwo\n\nthree", LineBreaks::Joined);
    for _ in 0..2 {
        state = state.update(ring.kill(&state).unwrap()).state();
    }
    assert_eq!(marked(&state), "‸\nthree");
    assert_eq!(ring.text(), "one\ntwo\n");
    state = state.update(ring.yank(&state).unwrap()).state();
    assert_eq!(marked(&state), "one\ntwo\n‸\nthree");

    // A yank breaks accumulation.
    state = state.update(move_to_document_end(&state).unwrap()).state();
    state = state.update(ring.yank(&state).unwrap()).state();
    state = state.update(move_to_document_start(&state).unwrap()).state();
    state = state.update(ring.kill(&state).unwrap()).state();
    assert_eq!((marked(&state).as_str(), ring.text()), ("‸\n\nthreeone\ntwo\n", "one\ntwo"));

    let mut ring = KillRing::default();
    let state = state_of("a‸b\n\ncd");
    let next = state.update(ring.kill(&state).unwrap()).state();
    let moved = next.update(move_to_document_end(&next).unwrap()).state();
    let moved = moved.update(move_to_paragraph_start(&moved).unwrap()).state();
    let again = moved.update(ring.kill(&moved).unwrap()).state();
    assert_eq!(marked(&again), "a\n\n‸");
    assert_eq!(ring.text(), "cd", "moving away starts a new kill");

    no_op_kill("ab‸");
}

#[test]
fn kill_on_an_empty_line_takes_its_break() {
    // Typora 1.7 "app not responsive when do line-wise cut on empty line".
    let mut ring = KillRing::default();
    let state = state_of("a\n‸\nb");
    let next = state.update(ring.kill(&state).unwrap()).state();
    assert_eq!(marked(&next), "a\n‸b");
    assert_eq!(ring.text(), "\n");
    let mut ring = KillRing::default();
    let state = state_of("a\n\n‸");
    assert!(ring.kill(&state).is_none(), "nothing after the caret: nothing to kill");
}

fn no_op_kill(before: &str) {
    let mut ring = KillRing::default();
    assert!(ring.kill(&state_of(before)).is_none());
    assert!(ring.yank(&state_of(before)).is_none(), "an empty ring yanks nothing");
}

#[test]
fn read_only_states_do_not_edit() {
    let state = state_of("ab‸");
    let read_only = state.reconfigure(Arc::new(Config { read_only: true, ..Config::default() }));
    assert!(delete_char_backward(&read_only).is_none());
    assert!(split_line(&read_only).is_none());
    assert!(move_char_backward(&read_only).is_some(), "but the caret still moves");
}

// --- Byte fidelity over a corpus (D20, the E2 gate): any command at any caret in real documents. ---

pub(crate) mod corpus {
    use std::sync::{Arc, LazyLock};

    use proptest::prelude::*;

    use super::super::*;
    use super::marked;
    use crate::commands::{inline, structure, table};
    use crate::state::Config;

    /// pile's own docs, and the CommonMark and GFM spec examples.
    pub(crate) static DOCS: LazyLock<Vec<String>> = LazyLock::new(|| {
        let mut docs = Vec::new();
        let mut dirs = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs"))];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "md")
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    // Cut to a few KB around many structures, so each case stays fast.
                    let cut = text.char_indices().map(|(i, _)| i).find(|&i| i >= 6000).unwrap_or(text.len());
                    docs.push(text[..cut].to_string());
                }
            }
        }
        let spec = include_str!("../syntax/testdata/commonmark-spec.txt");
        for example in spec.split("````````````````````````````````").skip(1).step_by(2) {
            if let Some(md) = example.split("\n.\n").next() {
                docs.push(md.trim_start_matches(" example\n").replace('→', "\t"));
            }
        }
        docs.extend(TABLE_DOCS.iter().map(|d| d.to_string()));
        docs.sort();
        docs
    });

    /// Tables in every style (D17, `e2/tables.md` §9's hazards): padded and compact, without outer pipes, ragged
    /// and with excess cells, empty cells, escaped pipes and code spans, inline markup, in quotes and lists, CRLF,
    /// next to paragraphs and headings, two in a row, wide.
    const TABLE_DOCS: &[&str] = &[
        "# T\n\n| Name     | Kind |      | Notes |\n| -------- | ---- | ---- | ----- |\n| pile     | app  | NEW  | A long sentence that keeps going. |\n|          |      |      |       |\n| last     |      |      |       |\n\nafter\n",
        "|a|b|c|\n|-|:-:|--:|\n|1||3|\n||2|\n|x|y|z|w|\n",
        "a | b\n--|--\n1 | 2\n3 | 4\n\npara\n",
        "| `a\\|b` | **c** |\n| --- | --- |\n| \\| | x\\\\|\n| é́ | 👍🏽 |\n",
        "> | q | r |\n> |---|---|\n> | 1 | 2 |\n>\n> text\n",
        "- item\n\n  | a | b |\n  |---|---|\n  | 1 | 2 |\n- next\n",
        "| a | b |\r\n|---|---|\r\n| 1 | 2 |\r\n\r\nx\r\n",
        "text\n\n| a |\n|---|\n| 1 |\n\n| b | c |\n|:--|--:|\n| 2 | 3 |\n# heading\n",
        "|      |      |      |\n| ---- | ---- | ---- |\n|      |      |      |\n|      |      |      |\n",
        "| c1 | c2 | c3 | c4 | c5 | c6 | c7 | c8 | c9 | c10 | c11 | c12 |\n|---|---|---|---|---|---|---|---|---|---|---|---|\n| w | w | w | w | w | w | w | w | w | w | w | w |\n",
    ];

    /// The documents with a table in them: the corpus's and [`TABLE_DOCS`].
    static TABLED: LazyLock<Vec<String>> = LazyLock::new(|| {
        DOCS.iter().filter(|d| !tables(&EditorState::new(Text::from_str(d), Arc::new(Config::default()))).is_empty()).cloned().collect()
    });

    /// Every table in `state`'s document.
    fn tables(state: &EditorState) -> Vec<table::Table> {
        let doc = state.doc();
        let mut out: Vec<table::Table> = Vec::new();
        for n in 0..doc.line_count() {
            let line = doc.line(n);
            if out.last().is_some_and(|t| t.rows.last().is_some_and(|r| r.line.number >= n)) {
                continue;
            }
            if let Some(t) = table::Table::at(state, line.from).filter(|t| t.rows[0].line.number == n) {
                out.push(t);
            }
        }
        out
    }

    const COMMANDS: &[(&str, Command)] = &[
        ("enter", structure::enter),
        ("soft_break", structure::soft_break),
        ("backspace", structure::backspace),
        ("indent", structure::indent),
        ("outdent", structure::outdent),
        ("delete_char_backward", delete_char_backward),
        ("delete_char_forward", delete_char_forward),
        ("delete_word_backward", delete_word_backward),
        ("delete_word_forward", delete_word_forward),
        ("delete_backward_by_decomposing", delete_backward_by_decomposing),
        ("delete_to_paragraph_start", delete_to_paragraph_start),
        ("transpose", transpose),
        ("split_line", split_line),
        ("move_char_forward", move_char_forward),
        ("move_word_backward", move_word_backward),
        ("select_line", select_line),
        ("move_paragraph_backward", move_paragraph_backward),
        ("select_paragraph_forward", select_paragraph_forward),
        ("select_word", select_word),
        ("insert_newline_ignoring_field_editor", insert_newline_ignoring_field_editor),
        ("insert_tab_ignoring_field_editor", insert_tab_ignoring_field_editor),
        ("toggle_task", structure::toggle_task),
        ("bold", |s| inline::toggle(s, inline::Format::Strong)),
        ("code", |s| inline::toggle(s, inline::Format::Code)),
        ("highlight", |s| inline::highlight(s, Some(crate::colour::Colour::Green))),
        ("unhighlight", |s| inline::highlight(s, None)),
        ("heading", |s| inline::set_heading(s, 2)),
        ("link", |s| inline::link(s, None)),
        ("paste_url", |s| inline::paste(s, "https://x.y/z", false)),
        ("paste_lines", |s| inline::paste(s, "- a\n  - n\n\n- b", false)),
        ("paste_controls", |s| inline::paste(s, "x\r\ny\0\u{2029}", true)),
        ("pair", |s| inline::type_text(s, "(", inline::AutoPair::default())),
        ("insert_row", table::insert_row_below),
        ("delete_row", table::delete_row),
        ("insert_column", |s| table::insert_column(s, true)),
        ("delete_column", table::delete_column),
        ("move_column", |s| table::move_column(s, true)),
        ("align", |s| table::align_column(s, table::Align::Right)),
        ("move_row", |s| table::move_row(s, false)),
        ("reset_widths", |s| table::reset_widths_at(s, s.selection().main().head())),
        ("set_widths", |s| {
            let columns = table::Table::at(s, s.selection().main().head())?.columns;
            table::set_widths_at(s, s.selection().main().head(), &(1..=columns).map(|c| c as f64).collect::<Vec<_>>())
        }),
        ("align_columns", |s| table::align_columns_at(s, s.selection().main().head(), 0..2, table::Align::Center)),
        ("insert_table", table::insert_table),
        ("clear_cells", table::clear_cells),
        ("move_char_backward", move_char_backward),
        ("select_char_forward", select_char_forward),
        ("move_word_forward", move_word_forward),
        ("move_to_paragraph_end", move_to_paragraph_end),
        ("type_in_cell", |s| table::type_in_cell(s, "a|b\n")),
    ];

    /// What the paste property pastes: lists, quotes, every line break, controls and invisible text, a URL, a row.
    const PASTES: &[&str] = &[
        "- a\n  - n\n- b",
        "x\r\ny\u{2028}z\rw",
        "a\0b\u{7f}c\u{85}d\u{1b}[0m",
        "\u{feff}- [x] t\n\n> q\n",
        "1. one\n2. two\n",
        "https://x.y/z",
        "| a | b |\n|---|---|\n",
        "\t👨\u{200d}👩\u{200d}👧 می\u{200c}خواهم\u{200b}\u{a0}\u{202e}x\u{feff}",
        "```\ncode\n```",
    ];

    proptest! {
        #![proptest_config(crate::proptest_config(400))]

        /// Every command, at any caret or selection in a real document: no panic, the result's parse is exact
        /// (I9), the selection is on char boundaries (I3), and the change stays near the caret: within the top
        /// blocks around it, never far away in the document.
        #[test]
        fn commands_change_only_what_they_are_about(
            doc in 0usize..10_000,
            steps in proptest::collection::vec((0usize..COMMANDS.len(), 0.0..=1.0f64, 0usize..40), 1..6),
            modes in 0u8..16,
        ) {
            let docs = &*DOCS;
            let text = &docs[doc % docs.len()];
            // Every combination of the modes that change what commands write or where the caret stops.
            let config = Config {
                enter: if modes & 1 == 0 { crate::state::EnterMode::Paragraph } else { crate::state::EnterMode::Line },
                line_breaks: if modes & 2 == 0 { crate::decoration::LineBreaks::Shown } else { crate::decoration::LineBreaks::Joined },
                mode: if modes & 4 == 0 { crate::decoration::ViewMode::Page } else { crate::decoration::ViewMode::Source },
                link_pasted_urls: modes & 8 != 0,
                ..Config::default()
            };
            let mut state = EditorState::new(Text::from_str(text), Arc::new(config));
            for (command, at, len) in steps {
                let doc = state.doc();
                let anchor = doc.floor_char_boundary((at * doc.len() as f64) as usize);
                let head = doc.floor_char_boundary((anchor + len % 3 * len).min(doc.len()));
                state = state.update(TransactionSpec::select(Selection::range(anchor, head))).state();
                let (name, f) = COMMANDS[command];
                let Some(spec) = f(&state) else { continue };
                let tr = state.update(spec);
                let next = tr.state();
                next.selection().check(next.doc());
                prop_assert_eq!(crate::syntax_shape(next.syntax()), crate::syntax_shape(&crate::full_parse(&next)), "{} on {:?}", name, state.doc().to_string());
                // Near the caret: inside the blocks from the one before the selection to the one after it.
                let syntax = state.syntax();
                let first = syntax.block_at(state.selection().main().from()).map_or(0, |(i, _, _)| i.saturating_sub(1));
                let last = syntax.block_at(state.selection().main().to()).map_or(0, |(i, _, _)| i + 1);
                let lo = syntax.block(first).map_or(0, |(s, _)| s);
                let hi = syntax.block(last + 1).map_or(state.doc().len(), |(s, _)| s);
                for (from, to, _, _) in tr.changes().desc().changed_ranges(false) {
                    // Renumbering a list and table rows reach down the block holding the caret; the window is
                    // the caret's blocks, and nothing past them.
                    prop_assert!(from >= lo && to <= hi, "{} changed {}..{} outside {}..{} in {:?}", name, from, to, lo, hi, state.doc().to_string());
                }
                state = next;
            }
        }

        /// Pasting (rows 56, 102), at any caret or selection in a real document: the bytes before and after the
        /// selection stay as they were (I1), what goes between brings no character `clean_paste` strips, and the
        /// result's parse is exact (I9).
        #[test]
        fn pasting_changes_only_the_selection(
            doc in 0usize..10_000,
            at in 0.0..=1.0f64,
            len in 0usize..60,
            paste in 0usize..PASTES.len(),
            plain: bool,
        ) {
            let docs = &*DOCS;
            let text = &docs[doc % docs.len()];
            let state = EditorState::new(Text::from_str(text), Arc::new(Config::default()));
            let d = state.doc();
            let anchor = d.floor_char_boundary((at * d.len() as f64) as usize);
            let head = d.floor_char_boundary((anchor + len).min(d.len()));
            let state = state.update(TransactionSpec::select(Selection::range(anchor, head))).state();
            let Some(spec) = inline::paste(&state, PASTES[paste], plain) else { return Ok(()) };
            let next = state.update(spec).state();
            next.selection().check(next.doc());
            prop_assert_eq!(crate::syntax_shape(next.syntax()), crate::syntax_shape(&crate::full_parse(&next)));
            // A selection holding only a table's pipes or delimiter row keeps them, and the text goes into the
            // nearest cell, which can be outside it: `deletions_keep_table_pipes` covers those.
            let (from, to) = (anchor.min(head), anchor.max(head));
            if table::page_replace(&state, state.selection().main(), "").is_some_and(|(edits, _, _)| !edits.iter().any(|e| e.from < e.to)) {
                return Ok(());
            }
            let (before, after) = (state.doc().to_string(), next.doc().to_string());
            let kept_after = before.len() - to;
            prop_assert!(after.len() >= from + kept_after);
            prop_assert_eq!(&after[..from], &before[..from], "{:?} into {:?}", PASTES[paste], before);
            prop_assert_eq!(&after[after.len() - kept_after..], &before[to..], "{:?} into {:?}", PASTES[paste], before);
            let stripped = |s: &str| s.chars().filter(|&c| inline::is_stripped(c) || matches!(c, '\u{2028}' | '\u{2029}')).count();
            prop_assert!(stripped(&after[from..after.len() - kept_after]) <= stripped(&before[from..to]));
        }

        /// On the page no deletion or replacement ([`DELETIONS`]) takes a table's pipe, a cell's padding or a byte of its delimiter row unless the
        /// selection holds the whole table (D17, `e6/tables.md` §0.3, rows 68-70): at any caret or selection in a
        /// document with tables, most of them in one.
        #[test]
        fn deletions_keep_table_pipes(
            doc in 0usize..10_000,
            command in 0usize..DELETIONS.len(),
            inside: bool,
            at in 0.0..=1.0f64,
            len in 0usize..80,
            backward: bool,
            joined: bool,
        ) {
            let docs = &*TABLED;
            let text = &docs[doc % docs.len()];
            let line_breaks = if joined { crate::decoration::LineBreaks::Joined } else { crate::decoration::LineBreaks::Shown };
            let state = EditorState::new(Text::from_str(text), Arc::new(Config { line_breaks, ..Config::default() }));
            let tables = tables(&state);
            let d = state.doc();
            let anchor = match tables.get((at * 1000.0) as usize % tables.len().max(1)).filter(|_| inside) {
                Some(t) => {
                    let (from, to) = (t.rows[0].line.from, t.rows.last().unwrap().line.next);
                    from + ((to - from) as f64 * at) as usize
                }
                None => (at * d.len() as f64) as usize,
            };
            let anchor = d.floor_char_boundary(anchor.min(d.len()));
            let head = d.floor_char_boundary(if backward { anchor.saturating_sub(len % 3 * len) } else { (anchor + len % 3 * len).min(d.len()) });
            let state = state.update(TransactionSpec::select(Selection::range(anchor, head))).state();
            let (name, f) = DELETIONS[command];
            let Some(spec) = f(&state) else { return Ok(()) };
            let tr = state.update(spec);
            tr.state().selection().check(tr.state().doc());
            let sel = state.selection().main();
            for t in &tables {
                let whole = sel.from() <= t.rows[0].start && sel.to() >= t.rows.last().unwrap().line.to;
                if whole {
                    continue;
                }
                // Every byte of a row's text that isn't a cell's text, and the delimiter row.
                let kept: Vec<usize> = t.rows.iter().enumerate().flat_map(|(i, r)| {
                    (r.start..r.line.to).filter(move |&p| i == 1 || !r.cells.iter().any(|c| c.content.start <= p && p < c.content.end))
                }).collect();
                for (from, to, _, _) in tr.changes().desc().changed_ranges(false) {
                    let hit = kept.iter().find(|&&p| from <= p && p < to);
                    prop_assert!(hit.is_none(), "{} deleted {:?} at {:?} ({}..{}) in {:?}", name, d.slice_to_string(hit.map_or(0..0, |&p| p..p + 1)), hit, from, to, marked(&state));
                }
            }
        }

        /// On the page, ←/→/⌥←/⌥→/⌃A/⌃E and their selecting forms never leave the caret on a table's pipe,
        /// padding or delimiter row (D17, `e6/tables.md` §0.3, T3, T4).
        #[test]
        fn motion_never_stops_between_cells(doc in 0usize..10_000, command in 0usize..MOTIONS.len(), at in 0.0..=1.0f64, steps in 1usize..6) {
            let docs = &*TABLED;
            let text = &docs[doc % docs.len()];
            let mut state = EditorState::new(Text::from_str(text), Arc::new(Config::default()));
            let tables = tables(&state);
            let t = &tables[(at * 1000.0) as usize % tables.len()];
            let (from, to) = (t.rows[0].line.from, t.rows.last().unwrap().line.next);
            let pos = state.doc().floor_char_boundary(from + ((to - from) as f64 * at) as usize);
            let caret = Selection::cursor(pos);
            let caret = page_selection(&state, &caret).unwrap_or(caret);
            state = state.update(TransactionSpec::select(caret)).state();
            let (name, f) = MOTIONS[command];
            for _ in 0..steps {
                let Some(spec) = f(&state) else { break };
                state = state.update(spec).state();
                let head = state.selection().main().head();
                let line = state.doc().line_at(head);
                prop_assert!(!hidden_line(&state, &line), "{} stopped on a hidden line at {} in {:?}", name, head, marked(&state));
                if let Some(cells) = table::page_cells(&state, &line) {
                    prop_assert!(cells.iter().any(|c| c.start <= head && head <= c.end), "{} stopped between cells at {} in {:?}", name, head, marked(&state));
                }
            }
        }
    }

    /// The deletion commands, and every command that replaces a selection: Enter, typing (what the editor falls
    /// back to after `type_text` and `type_in_cell`), pasting text, lines and a URL, yank, ⌃O, ⌥↩ and the literal
    /// inserts.
    const DELETIONS: &[(&str, Command)] = &[
        ("backspace", structure::backspace),
        ("delete_char_backward", delete_char_backward),
        ("delete_char_forward", delete_char_forward),
        ("delete_word_backward", delete_word_backward),
        ("delete_word_forward", delete_word_forward),
        ("delete_backward_by_decomposing", delete_backward_by_decomposing),
        ("delete_to_paragraph_start", delete_to_paragraph_start),
        ("clear_cells", table::clear_cells),
        ("kill", |s| KillRing::default().kill(s)),
        ("enter", structure::enter),
        ("type_in_cell", |s| table::type_in_cell(s, "x|\n")),
        ("type", |s| Some(s.replace_selection("x|y\\"))),
        ("type_nothing", |s| Some(s.replace_selection(""))),
        ("paste", |s| inline::paste(s, "a|b\r\nc", false)),
        ("paste_lines", |s| inline::paste(s, "- a\n  - n\n\n- b", false)),
        ("paste_url", |s| inline::paste(s, "https://x.y/z", false)),
        ("yank", |s| KillRing { text: "y|\nz".into(), last: None }.yank(s)),
        ("split_line", split_line),
        ("insert_newline_ignoring_field_editor", insert_newline_ignoring_field_editor),
        ("insert_tab_ignoring_field_editor", insert_tab_ignoring_field_editor),
    ];

    const MOTIONS: &[(&str, Command)] = &[
        ("move_char_forward", move_char_forward),
        ("move_char_backward", move_char_backward),
        ("select_char_forward", select_char_forward),
        ("select_char_backward", select_char_backward),
        ("move_word_forward", move_word_forward),
        ("move_word_backward", move_word_backward),
        ("select_word_forward", select_word_forward),
        ("move_to_paragraph_start", move_to_paragraph_start),
        ("move_to_paragraph_end", move_to_paragraph_end),
        ("move_paragraph_forward", move_paragraph_forward),
    ];
}

#[track_caller]
fn check_in(mode: ViewMode, before: &str, command: Command, after: &str) {
    let state = state_in(before, mode);
    let result = command(&state).map_or_else(|| marked(&state), |spec| marked(&state.update(spec).state()));
    assert_eq!(result, after, "{before:?} ({mode:?})");
}

#[test]
fn in_source_the_caret_stands_before_a_bullet_and_on_every_line() {
    // The page keeps the caret out of the hidden prefix but for the line's own marker (W10); source shows it all.
    check_in(ViewMode::Page, "a\n- ‸b", move_char_backward, "a\n-‸ b");
    check_in(ViewMode::Page, "a\n‸- b", move_char_backward, "a‸\n- b");
    check_in(ViewMode::Source, "a\n- ‸b", move_char_backward, "a\n-‸ b");
    check_in(ViewMode::Source, "a\n‸- b", move_char_backward, "a‸\n- b");
    check_in(ViewMode::Source, "a‸\n- b", move_char_forward, "a\n‸- b");
    check_in(ViewMode::Source, "> q‸", move_to_paragraph_start, "‸> q");
    check_in(ViewMode::Page, "> q‸", move_to_paragraph_start, "> ‸q");
    // A setext underline is a line like any other in source.
    check_in(ViewMode::Page, "H‸\n---\nb", move_char_forward, "H\n---\n‸b");
    check_in(ViewMode::Source, "H‸\n---\nb", move_char_forward, "H\n‸---\nb");
    // Triple-click and ⌘L take the line from its start.
    let state = state_in("- item", ViewMode::Source);
    assert_eq!(line_at(&state, 3), SelRange::range(0, 6));
    let state = state_in("- item", ViewMode::Page);
    assert_eq!(line_at(&state, 3), SelRange::range(2, 6));
}

#[test]
fn in_source_paragraph_lines_never_join() {
    // `LineBreaks::Joined` joins a paragraph's lines on the page only; source shows lines as written.
    let joined = |mode| {
        let state = state_with("one\ntw‸o", LineBreaks::Joined);
        let config = Config { mode, ..(**state.config()).clone() };
        let state = state.reconfigure(Arc::new(config));
        move_to_paragraph_start(&state).map(|spec| marked(&state.update(spec).state()))
    };
    assert_eq!(joined(ViewMode::Page).as_deref(), Some("‸one\ntwo"));
    assert_eq!(joined(ViewMode::Source).as_deref(), Some("one\n‸two"));
}

#[test]
fn deleting_at_a_lines_text_start_is_the_same_in_both_modes() {
    // Row 14: the line break goes with the prefix, in source as on the page.
    for mode in [ViewMode::Page, ViewMode::Source] {
        check_in(mode, "- a\n  ‸b", delete_char_backward, "- a‸b");
        check_in(mode, "- a‸\n  b", delete_char_forward, "- a‸b");
    }
    // Inside the prefix (source only): one character.
    check_in(ViewMode::Source, "- a\n ‸ b", delete_char_backward, "- a\n‸ b");
    check_in(ViewMode::Source, "- a\n‸  b", delete_char_forward, "- a\n‸ b");
}
