//! Find and replace in the view (`docs/research/editor-core/e7/modes-find.md` §3.10 #10–#17, Typora rows 75, 85,
//! 114): matches painted where host marks go, in a table cell's column and clipped to its viewport; a jump centring a
//! match in a code block as in a paragraph; the search off the UI thread on a 5 MB page with the 5000 cap and ⌘G
//! past it; matches mapped through edits; the current match moving neither selection nor reveal until a step; the
//! same rects in private mode; focus lifted while the bar shows matches; typewriter mode centring a step.

use std::rc::Rc;
use std::time::Instant;

use pile_markdown::search::SearchQuery;
use pile_markdown::{Assoc, SelRange, Selection};

use super::tables::{column_x, grid_at, thirty_columns};
use super::{Harness, caret_y};
use crate::find::{Direction, MATCH_CAP, Painted};
use crate::{DisplayTransform, ViewConfig};

fn search(h: &mut Harness, text: &str) {
    h.update(|ed, cx| ed.set_search(SearchQuery::new(text), cx));
}

fn step(h: &mut Harness, direction: Direction) -> bool {
    let mut moved = false;
    h.update(|ed, cx| moved = ed.select_match(direction, cx));
    moved
}

fn matches(h: &mut Harness) -> Vec<std::ops::Range<usize>> {
    h.read(|ed| ed.search_matches().iter().map(|m| m.range.clone()).collect())
}

fn current_quads(h: &mut Harness) -> Vec<gpui::Bounds<f32>> {
    let colour = h.read(|ed| ed.style.find_current);
    h.quads_with(colour)
}

fn match_quads(h: &mut Harness) -> Vec<gpui::Bounds<f32>> {
    let colour = h.read(|ed| ed.style.find_match);
    h.quads_with(colour)
}

fn paragraphs(n: usize, word: &str) -> String {
    (0..n).map(|i| format!("{word} {i} with a few words.")).collect::<Vec<_>>().join("\n\n")
}

/// The current match's row centre less the view's centre.
fn match_off_centre(h: &mut Harness) -> f32 {
    let m = h.read(|ed| ed.current_match()).expect("a current match");
    let view = h.read(|ed| ed.bounds().unwrap());
    caret_y(h.caret(m.start, Assoc::After)) - f32::from(view.center().y)
}

#[test]
fn bold_text_is_found_through_its_markers_and_painted() {
    let doc = "Some **bold** text here.\n\nAnd bold text again.";
    let mut h = Harness::new(doc, 600., 400.);
    search(&mut h, "bold text");
    assert_eq!(matches(&mut h), vec![7..18, doc.rfind("bold text").unwrap()..doc.rfind("bold text").unwrap() + 9]);
    assert_eq!(h.read(|ed| ed.search_status().label()), "1 of 2");
    assert_eq!(current_quads(&mut h).len(), 1, "the current match");
    assert!(!match_quads(&mut h).is_empty(), "the other match");
}

#[test]
fn row_75_a_match_in_a_cell_paints_in_its_column_clipped_after_scrolling_sideways() {
    let doc = thirty_columns();
    let mut h = Harness::new(&doc, 700., 500.);
    search(&mut h, "c25");
    assert_eq!(matches(&mut h).len(), 1);
    // Selecting it scrolls the table sideways, as Tab into a cell does.
    assert!(step(&mut h, Direction::Next));
    let g = grid_at(&mut h, 0);
    assert!(g.scroll > 0.0, "the table scrolled to the match");
    let (l, r) = column_x(&mut h, 0, 24);
    let view = h.read(|ed| ed.view.placement.unwrap().column_left) + g.left;
    let quads = current_quads(&mut h);
    assert_eq!(quads.len(), 1, "{quads:?}");
    let q = quads[0];
    assert!(q.origin.x >= l - 0.5 && q.origin.x + q.size.width <= r + 0.5, "in column 25: {q:?} in {l}..{r}");
    assert!(q.origin.x >= view - 0.5 && q.origin.x + q.size.width <= view + g.geometry.view + 0.5, "inside the viewport");
    let selection = h.read(|ed| ed.style.selection);
    assert_eq!(h.quads_with(selection), quads, "the same rect as the selection over it");
    // Scrolled back to the start, the match is outside the viewport and nothing of it is painted.
    h.update(|ed, cx| {
        ed.scroll_table(0, 0, 0.0);
        cx.notify();
    });
    let view_right = view + g.geometry.view;
    assert!(current_quads(&mut h).iter().all(|q| q.origin.x + q.size.width <= view_right + 0.5), "clipped to the viewport");
}

#[test]
fn row_85_a_match_in_a_code_block_lands_where_one_in_a_paragraph_does() {
    let before = paragraphs(40, "Lead");
    let code: String = (1..=40).map(|i| if i == 30 { "let needle = 30;\n".to_owned() } else { format!("let line = {i};\n") }).collect();
    let doc = format!("{before}\n\n```\n{code}```\n\n{}", paragraphs(40, "Tail"));
    let mut h = Harness::new(&doc, 600., 500.);
    search(&mut h, "needle");
    assert!(step(&mut h, Direction::Next));
    let line = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    let code_off = match_off_centre(&mut h);
    let lines: String = (1..=40).map(|i| if i == 30 { "needle at thirty\n\n".to_owned() } else { format!("line {i}\n\n") }).collect();
    let doc = format!("{before}\n\n{lines}{}", paragraphs(40, "Tail"));
    let mut h = Harness::new(&doc, 600., 500.);
    search(&mut h, "needle");
    assert!(step(&mut h, Direction::Next));
    let para_off = match_off_centre(&mut h);
    assert!(code_off.abs() <= line && para_off.abs() <= line, "both centred: code {code_off}, paragraph {para_off}");
}

#[test]
fn row_114_a_5mb_page_is_searched_off_the_ui_thread_with_the_cap_and_continuation() {
    let unit = "Morning pages: the meeting went better than expected, then errands.\n\n";
    let doc = unit.repeat(5 * 1024 * 1024 / unit.len());
    let mut h = Harness::new(&doc, 700., 600.);
    // Typing a five-letter query one key at a time: each key returns at once, the search pending.
    for n in 1..=5 {
        let query = &"meeti"[..n];
        let t = Instant::now();
        let editor = h.editor.clone();
        h.cx.update(|cx| editor.update(cx, |ed, cx| ed.set_search(SearchQuery::new(query), cx)));
        let took = t.elapsed();
        assert!(took.as_millis() < 20, "set_search took {took:?} on the UI thread");
        assert!(h.read(|ed| ed.search_status().searching), "the search runs in the background");
        h.frame();
    }
    let status = h.read(|ed| ed.search_status());
    assert!(status.capped && status.count == MATCH_CAP, "{status:?}");
    assert_eq!(status.label(), "1 of 5000+");
    search(&mut h, "e");
    assert!(h.read(|ed| ed.search_status().label()) == "1 of 5000+");
    // ⌘G past the 5000th match keeps going.
    let last = matches(&mut h)[MATCH_CAP - 1].clone();
    h.update(|ed, cx| {
        ed.find.current = Some(MATCH_CAP - 1);
        ed.set_selection(Selection::single(SelRange::range(last.start, last.end)), false, cx);
    });
    assert!(step(&mut h, Direction::Next));
    let main = h.main();
    assert!(main.from() > last.start, "past the cap: {} after {}", main.from(), last.start);
    assert_eq!(h.read(|ed| ed.current_match()), Some(main.from()..main.to()));
}

#[test]
fn edits_while_open_map_matches_at_once_and_new_ones_arrive_after_the_search() {
    let doc = "First line.\n\nA word to find.\n\nLast line.";
    let mut h = Harness::new(doc, 600., 400.);
    search(&mut h, "find");
    let at = doc.find("find").unwrap();
    assert_eq!(matches(&mut h), vec![at..at + 4]);
    h.select(Selection::cursor(0));
    // Typing above the match moves its highlight with it in the same update, before any search lands.
    let editor = h.editor.clone();
    h.cx.update(|cx| editor.update(cx, |ed, cx| ed.type_text("Ab", cx)));
    assert_eq!(h.read(|ed| ed.search_matches()[0].range.clone()), at + 2..at + 6, "mapped at once");
    h.frame();
    let end = h.text().len();
    h.select(Selection::cursor(end));
    h.input(" find");
    assert_eq!(matches(&mut h).len(), 2, "a match typed into a block appears after the background pass");
}

#[test]
fn the_current_match_moves_nothing_until_a_step_and_esc_keeps_it_selected() {
    let doc = "Some **bold** words.\n\nAnother **bold** one.";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(0));
    let reveal = h.read(|ed| ed.reveal.clone());
    search(&mut h, "bold");
    assert_eq!(h.main(), SelRange::cursor(0), "typing the query leaves the selection");
    assert!(h.read(|ed| ed.reveal == reveal), "and the reveal");
    assert!(step(&mut h, Direction::Next));
    let first = doc.find("bold").unwrap();
    assert_eq!((h.main().from(), h.main().to()), (first, first + 4), "Enter selects the match");
    assert!(h.read(|ed| ed.reveal != reveal), "and reveals its span (D10)");
    assert!(step(&mut h, Direction::Next));
    let second = doc.rfind("bold").unwrap();
    assert_eq!(h.main().from(), second);
    assert!(step(&mut h, Direction::Next));
    assert_eq!(h.main().from(), first, "wraps");
    assert!(step(&mut h, Direction::Previous));
    assert_eq!(h.main().from(), second, "⇧⌘G wraps back");
    h.update(|ed, cx| ed.close_search(cx));
    assert_eq!((h.main().from(), h.main().to()), (second, second + 4), "Esc keeps it selected");
    assert!(match_quads(&mut h).is_empty() && current_quads(&mut h).is_empty(), "highlights go");
    // With no match, Esc leaves the selection where it was.
    h.select(Selection::cursor(3));
    search(&mut h, "nothing like this");
    assert_eq!(h.read(|ed| ed.search_status().label()), "No results");
    h.update(|ed, cx| ed.close_search(cx));
    assert_eq!(h.main(), SelRange::cursor(3));
}

#[test]
fn the_bar_closed_steps_with_the_last_query() {
    let doc = "one two one two one";
    let mut h = Harness::new(doc, 600., 400.);
    h.update(|ed, _| ed.set_search_query(SearchQuery::new("two")));
    assert!(step(&mut h, Direction::Next));
    assert_eq!(h.main().from(), 4);
    assert!(step(&mut h, Direction::Next));
    assert_eq!(h.main().from(), 12);
    assert!(step(&mut h, Direction::Next));
    assert_eq!(h.main().from(), 4, "wraps");
    assert!(step(&mut h, Direction::Previous));
    assert_eq!(h.main().from(), 12);
}

/// The disguise keeps every byte offset (D25): the search runs over the real text, and each match is painted over
/// exactly its disguised glyphs, as a selection of the same range would be.
#[test]
fn private_mode_searches_the_real_text_and_paints_over_the_disguise() {
    let doc = "Some **bold** text and [a link](https://example.com/bold) here.";
    let mut h = Harness::new(doc, 600., 400.);
    search(&mut h, "bold");
    let plain = (current_quads(&mut h), match_quads(&mut h));
    assert!(!plain.0.is_empty() && !plain.1.is_empty());
    let same: DisplayTransform = Rc::new(|s: &str| s.to_owned());
    h.update(|ed, cx| ed.set_display_transform(Some(same), cx));
    assert_eq!((current_quads(&mut h), match_quads(&mut h)), plain, "identical rects with the mode on and off");
    let disguise: DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphabetic() { 'x' } else { c }).collect());
    h.update(|ed, cx| ed.set_display_transform(Some(disguise), cx));
    search(&mut h, "bold");
    assert_eq!(h.read(|ed| ed.search_status().count), 2, "the real text is searched");
    let current = h.read(|ed| ed.current_match()).unwrap();
    let expected = h.read(|ed| ed.bounds_for_range(current)).unwrap();
    let q = current_quads(&mut h)[0];
    assert!((q.origin.x - f32::from(expected.origin.x)).abs() < 0.5 && (q.size.width - f32::from(expected.size.width)).abs() < 0.5, "{q:?} over {expected:?}");
}

#[test]
fn focus_mode_is_lifted_while_the_bar_shows_matches() {
    let doc = format!("{}\n\nThe target paragraph.\n\n{}", paragraphs(3, "Lead"), paragraphs(3, "Tail"));
    let mut h = Harness::new(&doc, 600., 800.);
    h.select(Selection::cursor(0));
    h.update(|ed, cx| ed.set_view_config(ViewConfig { focus: true, ..ed.view_config().clone() }, cx));
    let veil = h.read(|ed| ed.style.focus_veil);
    assert!(!h.quads_with(veil).is_empty(), "veiled");
    search(&mut h, "target");
    assert!(h.quads_with(veil).is_empty(), "lifted while the bar shows matches");
    h.update(|ed, cx| ed.close_search(cx));
    assert!(h.read(|ed| ed.focus_veiled()), "back when it closes");
    let at = doc.find("target").unwrap();
    assert_eq!(h.main().from(), at, "on the match's block");
    let lit = h.read(|ed| ed.modes.ranges.clone()).expect("lit ranges");
    assert!(lit.iter().any(|r| r.contains(&at)), "{lit:?}");
}

#[test]
fn typewriter_mode_centres_a_step() {
    let doc = paragraphs(80, "Line");
    let mut h = Harness::new(&doc, 600., 500.);
    h.update(|ed, cx| ed.set_view_config(ViewConfig { typewriter: true, ..ed.view_config().clone() }, cx));
    search(&mut h, "Line 60 ");
    assert!(step(&mut h, Direction::Next));
    let line = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    assert!(match_off_centre(&mut h).abs() <= line / 2.0 + 2.0);
}

#[test]
fn replace_all_is_one_undo_step_and_replace_selects_the_next() {
    let doc = "Find **bold** text, bold text and more bold text.";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(2));
    search(&mut h, "bold text");
    assert_eq!(matches(&mut h).len(), 3);
    let mut count = 0;
    h.update(|ed, cx| count = ed.replace_all("brave words", cx));
    assert_eq!(count, 3);
    assert_eq!(h.text(), "Find **brave words**, brave words and more brave words.");
    h.update(|ed, cx| {
        ed.undo(cx);
    });
    assert_eq!(h.text(), doc, "one undo step");
    assert_eq!(h.main(), SelRange::cursor(2), "undo restores the selection");
    // Replace (one): the first press selects, the next replaces and selects the next.
    h.frame();
    let mut done = false;
    h.update(|ed, cx| done = ed.replace_current("X", cx));
    assert!(done);
    assert_eq!(h.text(), doc, "the first press only selects");
    h.update(|ed, cx| done = ed.replace_current("X", cx));
    assert_eq!(h.text(), "Find **X**, bold text and more bold text.");
    let next = h.text().find("bold text").unwrap();
    assert_eq!((h.main().from(), h.main().to()), (next, next + 9), "the next match is selected");
}

#[test]
fn an_invalid_regex_is_an_error_with_no_matches() {
    let mut h = Harness::new("a1 b22", 600., 400.);
    h.update(|ed, cx| ed.set_search(SearchQuery { regex: true, ..SearchQuery::new("(") }, cx));
    let status = h.read(|ed| ed.search_status());
    assert!(matches!(status.error, Some(pile_markdown::search::SearchError::Regex(_))) && status.count == 0);
    assert_eq!(status.label(), "Invalid pattern");
    h.update(|ed, cx| ed.set_search(SearchQuery { regex: true, ..SearchQuery::new(r"\d+") }, cx));
    assert_eq!(matches(&mut h), vec![1..2, 4..6]);
}

/// Over the cap with the search starting late in the page, the kept window is the matches just before the start,
/// not the page's first ones: ⇧⌘G from the start goes to the match right before it (review P2).
#[test]
fn the_window_keeps_the_matches_just_before_a_late_origin() {
    let doc = "e\n\n".repeat(7000);
    let state = pile_markdown::EditorState::new(pile_markdown::Text::from(doc.as_str()), std::sync::Arc::new(pile_markdown::Config::default()));
    let index = pile_markdown::search::SearchIndex::new(&state);
    let matcher = pile_markdown::search::Matcher::for_state(&SearchQuery::new("e"), &state).unwrap();
    let starts: Vec<usize> = index.matches(&matcher).map(|m| m.range.start).collect();
    assert_eq!(starts.len(), 7000);
    let (kept, capped) = crate::find::window(&index, &matcher, starts[6000]);
    assert!(capped);
    assert_eq!(kept.len(), MATCH_CAP);
    assert_eq!(kept[0].range.start, starts[2000], "the 4000 just before the origin, then the 1000 from it");
    assert_eq!(kept[3999].range.start, starts[5999]);
    assert_eq!(kept[4000].range.start, starts[6000]);
}

/// ⌘G before any search text exists (after ⌘E, or a query from the find pasteboard) doesn't make it on the UI
/// thread: it is made in the background and the jump lands with it (review P1). Vim's first `/` the same: the search
/// says it isn't made, and the host hears when it is, to run the search that waited (with its operator).
#[test]
fn a_jump_before_the_search_text_exists_waits_for_the_background() {
    let doc = "one two one two one";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(0));
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        editor.update(cx, |ed, cx| {
            ed.set_search_query(SearchQuery::new("two"));
            assert!(ed.select_match(Direction::Next, cx), "a jump is pending");
            assert!(ed.find.index.is_none(), "nothing built on the UI thread");
        })
    });
    assert_eq!(h.main(), SelRange::cursor(0), "the selection waits");
    h.frame();
    assert_eq!((h.main().from(), h.main().to()), (4, 7), "the jump lands with the search text");

    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(0));
    let editor = h.editor.clone();
    let ready = Rc::new(std::cell::Cell::new(0));
    let heard = ready.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &crate::EditorEvent, _| {
            if matches!(e, crate::EditorEvent::PageSearchReady) {
                heard.set(heard.get() + 1);
            }
        })
        .detach()
    });
    h.cx.update(|cx| {
        editor.update(cx, |ed, cx| {
            let search = ed.page_search();
            assert_eq!(search.find("two", false, 0, true), Err(crate::NotMade), "no search text yet: no answer now");
            ed.keep_page_search(search, cx);
            assert!(ed.find.index.is_none());
        })
    });
    h.frame();
    assert_eq!(ready.get(), 1, "the host hears the search text is made");
    assert_eq!(h.main(), SelRange::cursor(0), "the host moves the caret, not the editor");
    let found = h.read(|ed| ed.page_search().find("two", false, 4, true));
    assert_eq!(found, Ok(Some(12)), "and the next search answers at once");
    assert_eq!(h.read(|ed| ed.page_search().find("six", false, 4, true)), Ok(None));
}

/// A Vim search waits for one background build at most: the page changing before it lands makes the search text again
/// as it lands, and the host hears once (review P2). The host's `make_page_search_text` makes it at once when
/// something else is about to reach the page, a ⌘G asked for earlier jumping first (review P1).
#[test]
fn a_waiting_vim_search_waits_for_one_build_at_most() {
    let mut h = Harness::new("one two one two one", 600., 400.);
    h.select(Selection::cursor(0));
    let editor = h.editor.clone();
    let ready = Rc::new(std::cell::Cell::new(0));
    let heard = ready.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &crate::EditorEvent, _| {
            if matches!(e, crate::EditorEvent::PageSearchReady) {
                heard.set(heard.get() + 1);
            }
        })
        .detach()
    });
    h.cx.update(|cx| {
        editor.update(cx, |ed, cx| {
            let search = ed.page_search();
            assert_eq!(search.find("two", false, 0, true), Err(crate::NotMade));
            ed.keep_page_search(search, cx);
            // The page changes while it's made.
            ed.type_text("A ", cx);
        })
    });
    h.frame();
    assert_eq!(ready.get(), 1, "heard once, after one background build");
    assert_eq!(h.read(|ed| ed.page_search().find("two", false, 2, true)), Ok(Some(6)), "made for the page as it is");

    let mut h = Harness::new("one two one two one", 600., 400.);
    h.select(Selection::cursor(0));
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        editor.update(cx, |ed, cx| {
            ed.set_search_query(SearchQuery::new("two"));
            assert!(ed.select_match(Direction::Next, cx), "⌘G waits");
            let search = ed.page_search();
            assert_eq!(search.find("one", false, 0, true), Err(crate::NotMade));
            ed.keep_page_search(search, cx);
            ed.make_page_search_text(cx);
            assert_eq!(ed.page_search().find("one", false, 0, true), Ok(Some(8)), "made now");
            let main = ed.state().selection().main();
            assert_eq!((main.from(), main.to()), (4, 7), "the ⌘G asked for first has jumped");
        })
    });
}

/// Vim's `/` being typed (`incsearch`): every match of the pattern so far highlights as ⌘F's do, the one the search
/// would land on (after the caret, or before it for `?`) current and the caret not moving; with `nohlsearch` only
/// that one shows.
#[test]
fn vim_typing_a_search_highlights_like_the_bar_and_keeps_the_caret() {
    let doc = "one sun two sun three sun";
    let mut h = Harness::new(doc, 600., 400.);
    h.select(Selection::cursor(5));
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("su"), 5, true, true, cx));
    assert_eq!(matches(&mut h), vec![4..6, 12..14, 22..24]);
    assert_eq!(h.read(|ed| ed.search_status().label()), "2 of 3", "the first after the caret");
    assert_eq!(h.main(), SelRange::cursor(5), "the caret stays");
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::All);
    assert_eq!(current_quads(&mut h).len(), 1);
    assert!(!match_quads(&mut h).is_empty());
    assert!(!h.read(|ed| ed.search_open()), "the bar isn't open");
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("sun"), 5, true, true, cx));
    assert_eq!(matches(&mut h), vec![4..7, 12..15, 22..25], "incremental: each key searches again");
    // `?` lands on the last before the caret, wrapping.
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("sun"), 5, false, true, cx));
    assert_eq!(h.read(|ed| ed.search_status().label()), "1 of 3");
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("sun"), 4, false, true, cx));
    assert_eq!(h.read(|ed| ed.search_status().label()), "3 of 3");
    // `nohlsearch`: only the current one.
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("sun"), 5, true, false, cx));
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::Current);
    assert_eq!(current_quads(&mut h).len(), 1);
    assert!(match_quads(&mut h).is_empty());
    // An empty pattern shows nothing.
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new(""), 5, true, true, cx));
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::None);
    assert!(matches(&mut h).is_empty());
}

/// After Vim's Enter, `n` or `N`: the matches stay (`hlsearch`) with the one at the caret current, through edits,
/// until `:noh`; Esc while typing puts back the query it typed over; focus mode lifts only while typing; ⌘F's bar
/// takes the session over.
#[test]
fn vim_search_keeps_its_matches_until_noh() {
    let doc = format!("{}\n\nThe sun paragraph.\n\nAnother sun here.", paragraphs(3, "Lead"));
    let first = doc.find("sun").unwrap();
    let second = doc.rfind("sun").unwrap();
    let mut h = Harness::new(&doc, 600., 800.);
    h.select(Selection::cursor(0));
    h.update(|ed, cx| ed.set_view_config(ViewConfig { focus: true, ..ed.view_config().clone() }, cx));
    let veil = h.read(|ed| ed.style.focus_veil);
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("sun"), 0, true, true, cx));
    assert!(h.quads_with(veil).is_empty(), "lifted while the pattern is typed");
    h.select(Selection::cursor(first));
    h.update(|ed, cx| ed.vim_searched(SearchQuery::new("sun"), first, true, cx));
    assert!(h.read(|ed| ed.focus_veiled()), "back after Enter");
    assert_eq!(h.read(|ed| (ed.search_status().label(), ed.search_painted())), ("1 of 2".to_owned(), Painted::All));
    assert!(h.read(|ed| ed.vim_search_shown()));
    // `n`.
    h.select(Selection::cursor(second));
    h.update(|ed, cx| ed.vim_searched(SearchQuery::new("sun"), second, true, cx));
    assert_eq!(h.read(|ed| ed.search_status().label()), "2 of 2");
    assert_eq!(h.read(|ed| ed.current_match()), Some(second..second + 3));
    // Through an edit, as the bar's do.
    h.select(Selection::cursor(0));
    h.update(|ed, cx| {
        ed.type_text("A ", cx);
    });
    assert_eq!(matches(&mut h), vec![first + 2..first + 5, second + 2..second + 5]);
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::All, "still shown");
    // `:noh`: gone, the query kept for `n`, ⌘G and ⌘F.
    h.update(|ed, cx| ed.clear_vim_search(false, cx));
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::None);
    assert!(matches(&mut h).is_empty());
    assert_eq!(h.read(|ed| ed.search_query().map(|q| q.text.clone())).as_deref(), Some("sun"));
    // Esc while typing over it: the typed pattern goes, the query before it comes back.
    h.update(|ed, cx| ed.vim_search_typing(SearchQuery::new("Lea"), 0, true, true, cx));
    h.update(|ed, cx| ed.clear_vim_search(true, cx));
    assert_eq!(h.read(|ed| ed.search_query().map(|q| q.text.clone())).as_deref(), Some("sun"));
    // `nohlsearch`: after Enter nothing is painted, and the count is there.
    h.update(|ed, cx| ed.vim_searched(SearchQuery::new("sun"), second + 2, false, cx));
    assert_eq!(h.read(|ed| (ed.search_status().label(), ed.search_painted())), ("2 of 2".to_owned(), Painted::None));
    // ⌘F opens over it: the bar's session, painted, closed by Esc as ever.
    search(&mut h, "sun");
    assert!(h.read(|ed| ed.search_open() && !ed.vim_search_shown()));
    assert_eq!(h.read(|ed| ed.search_painted()), Painted::All);
    h.update(|ed, cx| ed.clear_vim_search(false, cx));
    assert!(h.read(|ed| ed.search_open()), "`:noh` leaves the bar's matches alone");
}
