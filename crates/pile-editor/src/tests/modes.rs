//! Focus and typewriter modes (D25, `docs/research/editor-core/e7/modes-find.md` §1.7 #2–#6 and §2.7): the veil
//! leaves exactly the caret's block clear and changes no layout (I4); a scroll lifts it and the next key brings it
//! back; typewriter mode centres the caret's row on keys, after typing pauses, never on clicks (row 35); the wheel
//! is held off after it scrolls; toggling either keeps the selection and the top line (row 138).

use std::sync::Arc;
use std::time::Duration;

use gpui::{Bounds, EntityInputHandler, RenderImage, ScrollDelta, ScrollWheelEvent, SharedString, Size, TouchPhase, point, px, size};
use pile_markdown::commands::layout::Layout;
use pile_markdown::{Assoc, ChangeSet, Config, Edit, Origin, SelRange, Selection};

use super::{Harness, caret_y, ime};
use crate::ViewConfig;
use crate::image::{ImageInfo, ImageSize, ImageSource};
use crate::style::EditorStyle;

/// Sixty short paragraphs: taller than the view many times over.
fn paragraphs(n: usize) -> String {
    (0..n).map(|i| format!("Paragraph {i} with a few words.")).collect::<Vec<_>>().join("\n\n")
}

fn modes(h: &mut Harness, focus: bool, typewriter: bool) {
    h.update(|ed, cx| ed.set_view_config(ViewConfig { focus, typewriter, ..ed.view_config().clone() }, cx));
}

fn typewriter(doc: &str, width: f32, height: f32) -> Harness {
    let mut h = Harness::new(doc, width, height);
    modes(&mut h, false, true);
    h
}

/// Focus mode's veil as painted in the last frame, top to bottom.
fn veil(h: &mut Harness) -> Vec<Bounds<f32>> {
    let colour = h.read(|ed| ed.style.focus_veil);
    let mut quads = h.quads_with(colour);
    quads.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    quads
}

/// What the veil leaves clear in the view: window y ranges.
fn clear(h: &mut Harness) -> Vec<(f32, f32)> {
    let view = h.read(|ed| ed.bounds().unwrap());
    let mut y = f32::from(view.top());
    let mut gaps = Vec::new();
    for q in veil(h) {
        if q.origin.y > y + 0.5 {
            gaps.push((y, q.origin.y));
        }
        y = y.max(q.origin.y + q.size.height);
    }
    if f32::from(view.bottom()) > y + 0.5 {
        gaps.push((y, f32::from(view.bottom())));
    }
    gaps
}

fn row_y(h: &mut Harness, doc: &str, s: &str) -> f32 {
    caret_y(h.caret(doc.find(s).unwrap_or_else(|| panic!("{s:?} in the document")), Assoc::After))
}

/// The caret's row centre less the view's centre.
fn off_centre(h: &mut Harness) -> f32 {
    let view = h.read(|ed| ed.bounds().unwrap());
    caret_y(h.caret_now()) - f32::from(view.center().y)
}

fn scroll_top(h: &mut Harness) -> f32 {
    h.read(|ed| ed.scroll_top())
}

fn heights(h: &mut Harness) -> Vec<f32> {
    h.read(|ed| (0..ed.view.heights.len()).map(|i| ed.view.heights.height(i)).collect())
}

fn wheel(h: &mut Harness, dy: f32, touch_phase: TouchPhase) {
    let center = h.read(|ed| ed.bounds().unwrap().center());
    h.event(ScrollWheelEvent { position: center, delta: ScrollDelta::Pixels(point(px(0.), px(dy))), touch_phase, ..Default::default() });
}

fn wait(h: &mut Harness, ms: u64) {
    h.cx.advance_clock(Duration::from_millis(ms));
    h.frame();
}

/// Every image 320 × 200 at 72 dpi.
struct Sized;

impl ImageSource for Sized {
    fn info(&self, _: &str) -> ImageInfo {
        ImageInfo::Size(ImageSize::at_dpi(size(320, 200), size(72., 72.)))
    }

    fn load(&self, _: &str, max: Size<u32>, _: bool) -> Result<Arc<RenderImage>, SharedString> {
        let frame = image_frames::Frame::new(image_frames::RgbaImage::new(max.width.min(64), max.height.min(64)));
        Ok(Arc::new(RenderImage::new(vec![frame])))
    }
}

const FIXTURE: &str = "Intro paragraph.\n\n> A quote line.\n\n- outer item\n  - inner item\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n```\nlet x = 1;\nlet y = 2;\n```\n\nCaption above ![one](one.png)\n\nAfter the image.\n";

// --- Focus mode (§1.7). ---

#[test]
fn the_veil_leaves_exactly_the_carets_block_clear() {
    let mut h = Harness::new(FIXTURE, 700., 1000.);
    h.update(|ed, cx| ed.set_image_source(Some(Arc::new(Sized)), cx));
    for _ in 0..4 {
        h.frame();
    }
    modes(&mut h, true, false);
    let at = |s: &str| FIXTURE.find(s).unwrap() + 2;
    // The caret's text, and rows that must stay under the veil.
    let cases: [(&str, &[&str]); 6] = [
        ("inner item", &["outer item", "A quote line", "| 1 |"]),
        ("A quote line", &["Intro paragraph", "outer item"]),
        ("| 3 |", &["| 1 |", "| a |", "let x"]),
        ("let y", &["let x", "| 3 |", "Caption above"]),
        ("Caption above", &["let y", "After the image"]),
        ("After the image", &["Caption above"]),
    ];
    let figure = |h: &mut Harness| {
        h.read(|ed| {
            let p = ed.view.placement.unwrap();
            let (i, _, _) = ed.state().syntax().block_at(FIXTURE.find("Caption").unwrap()).unwrap();
            let f = &ed.view.laid[&i].figures[0];
            let top = p.origin_y() + ed.view.heights.top_of(i);
            (top + f.rect.top, top + f.rect.bottom)
        })
    };
    for (caret, dim) in cases {
        h.select(Selection::cursor(at(caret)));
        let gaps = clear(&mut h);
        assert_eq!(gaps.len(), 1, "{caret}: one band clear, {gaps:?}");
        let (top, bottom) = gaps[0];
        let lit = row_y(&mut h, FIXTURE, caret);
        assert!(top < lit && lit < bottom, "{caret}: its row {lit} is clear in {top}..{bottom}");
        for other in dim {
            let y = row_y(&mut h, FIXTURE, other);
            assert!(!(top < y && y < bottom), "{caret}: {other}'s row {y} is veiled, not in {top}..{bottom}");
        }
        let (f_top, f_bottom) = figure(&mut h);
        assert!(f_bottom - f_top > 50.0, "the image has its row");
        let image_clear = top <= f_top + 0.5 && f_bottom <= bottom + 0.5;
        assert_eq!(image_clear, caret == "Caption above", "{caret}: the image row under the caption's unit is clear only with it");
    }
}

#[test]
fn focus_changes_no_layout_paint_only() {
    let caret_moves = |focus: bool| {
        let mut h = Harness::new(FIXTURE, 700., 1000.);
        modes(&mut h, focus, false);
        let mut seen = Vec::new();
        for s in ["Intro", "quote", "inner", "| 3", "let y", "After"] {
            h.select(Selection::cursor(FIXTURE.find(s).unwrap() + 1));
            seen.push((h.read(|ed| ed.shaped_units()), heights(&mut h)));
        }
        (h, seen)
    };
    let (_, without) = caret_moves(false);
    let (mut h, with) = caret_moves(true);
    assert_eq!(with, without, "the same shaping and heights with the veil as without it");
    assert!(!veil(&mut h).is_empty());
    let before = (h.read(|ed| ed.shaped_units()), heights(&mut h));
    modes(&mut h, false, false);
    assert!(veil(&mut h).is_empty());
    modes(&mut h, true, false);
    assert!(!veil(&mut h).is_empty());
    assert_eq!((h.read(|ed| ed.shaped_units()), heights(&mut h)), before, "turning it off and on shapes nothing");
}

#[test]
fn a_wheel_scroll_lifts_the_veil_and_the_next_key_brings_it_back() {
    let doc = paragraphs(60);
    let mut h = Harness::new(&doc, 600., 400.);
    modes(&mut h, true, false);
    h.select(Selection::cursor(doc.find("Paragraph 5 ").unwrap()));
    assert!(!veil(&mut h).is_empty());
    wheel(&mut h, -120., TouchPhase::Moved);
    assert!(scroll_top(&mut h) > 0.0, "the page moved");
    assert!(veil(&mut h).is_empty() && !h.read(|ed| ed.focus_veiled()), "reading around: nothing veiled");
    h.press("right");
    assert!(h.read(|ed| ed.focus_veiled()) && !veil(&mut h).is_empty(), "an arrow brings it back");
    wheel(&mut h, -120., TouchPhase::Moved);
    assert!(veil(&mut h).is_empty());
    h.input("x");
    assert!(!veil(&mut h).is_empty(), "so does typing");

    // Typing that scrolls the caret into view isn't the user scrolling.
    let below = doc.find("Paragraph 20 ").unwrap();
    h.select(Selection::cursor(below));
    let top = scroll_top(&mut h);
    h.input("y");
    assert!(scroll_top(&mut h) > top, "typing scrolled to the caret");
    assert!(!veil(&mut h).is_empty(), "and the veil stayed");
    // An edit from elsewhere doesn't bring a lifted veil back.
    wheel(&mut h, 60., TouchPhase::Moved);
    assert!(veil(&mut h).is_empty());
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(0, "New. ")], ed.text().len()), Origin::external(), cx));
    assert!(veil(&mut h).is_empty(), "an agent's edit isn't the user's");
}

#[test]
fn turning_focus_on_and_off_keeps_the_selection_and_the_top_line() {
    let doc = paragraphs(60);
    let mut h = Harness::new(&doc, 600., 400.);
    let from = doc.find("Paragraph 12").unwrap();
    h.select(Selection::single(SelRange::range(from, from + 9)));
    wheel(&mut h, -250., TouchPhase::Moved);
    let (sel, top) = (h.main(), h.read(|ed| ed.top_row()));
    assert!(top.is_some());
    for on in [true, false, true] {
        modes(&mut h, on, false);
        assert_eq!(h.main(), sel, "focus {on}: the selection stays");
        assert_eq!(h.read(|ed| ed.top_row()), top, "focus {on}: the top line stays");
    }
}

#[test]
fn private_and_focus_together_lay_out_as_private_alone() {
    let private = |focus: bool| {
        let mut h = Harness::new(FIXTURE, 700., 1000.);
        let transform: crate::DisplayTransform = std::rc::Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
        h.update(|ed, cx| ed.set_display_transform(Some(transform), cx));
        modes(&mut h, focus, false);
        h.select(Selection::cursor(FIXTURE.find("quote").unwrap()));
        let shown: Vec<Option<String>> = ["Intro", "quote", "inner", "let y"].iter().map(|s| h.read(|ed| ed.shown_text(FIXTURE.find(s).unwrap()))).collect();
        (heights(&mut h), shown, veil(&mut h).len())
    };
    let (heights_alone, shown_alone, veils_alone) = private(false);
    let (heights_both, shown_both, veils_both) = private(true);
    assert_eq!(heights_both, heights_alone);
    assert_eq!(shown_both, shown_alone);
    assert!(shown_both[0].as_deref().is_some_and(|s| s.starts_with("xxxxx")), "made-up words: {shown_both:?}");
    assert_eq!(veils_alone, 0);
    assert!(veils_both > 0, "and the veil over them");
}

// --- Typewriter mode (§2.7). ---

#[test]
fn typing_centres_once_it_pauses() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find(" with a few words.\n\nParagraph 3 ").unwrap()));
    assert!(off_centre(&mut h).abs() > 40.0, "not centred to begin with");
    for c in ["a", "b", "c"] {
        h.input(c);
        wait(&mut h, 120);
    }
    assert!(off_centre(&mut h).abs() > 2.0, "typing faster than the pause never centres");
    assert!(h.read(|ed| ed.typewriter_pending()));
    wait(&mut h, 90);
    assert!(off_centre(&mut h).abs() <= 2.0, "200 ms after the last key it does: {}", off_centre(&mut h));
}

#[test]
fn typing_in_a_table_cell_centres_once_it_pauses() {
    // Cell typing asks for no caret scroll; the pause comes from the typing itself.
    let table = "| Name | Notes |\n|---|---|\n| pile | writes |\n| editor | lays out |";
    let doc = format!("{}\n\n{table}\n\n{}", paragraphs(6), paragraphs(30));
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find("writes").unwrap() + 6));
    assert!(off_centre(&mut h).abs() > 40.0, "not centred to begin with: {}", off_centre(&mut h));
    h.input("x");
    assert!(h.text().contains("writesx"), "typed in the cell");
    assert!(h.read(|ed| ed.typewriter_pending()));
    wait(&mut h, 210);
    assert!(off_centre(&mut h).abs() <= 2.0, "centred after the pause: {}", off_centre(&mut h));
}

#[test]
fn a_click_at_the_caret_drops_a_pending_centring() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find(" with a few words.\n\nParagraph 3 ").unwrap()));
    h.input("a");
    assert!(h.read(|ed| ed.typewriter_pending()));
    let (top, head) = (scroll_top(&mut h), h.head());
    let p = h.point_at(head);
    // The caret exactly as the click would set it, so the click selects nothing new: no transaction.
    let hit = h.with_window(|ed, window, cx| ed.update(cx, |ed, _| ed.hit(p, window))).unwrap();
    assert_eq!(hit.0, head);
    h.select(Selection::single(SelRange::cursor(hit.0).with_assoc(Some(hit.1))));
    assert!(h.read(|ed| ed.typewriter_pending()), "a keyboard selection without a scroll keeps it");
    let selection = h.main();
    h.click(p, 1);
    assert!(h.main().eq_with(&selection, true), "the click selected nothing new");
    assert!(!h.read(|ed| ed.typewriter_pending()), "the press dropped the centring");
    wait(&mut h, 400);
    assert_eq!(scroll_top(&mut h), top, "nothing scrolled after the click");
}

#[test]
fn toggling_one_mode_leaves_the_others_state_alone() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find(" with a few words.\n\nParagraph 3 ").unwrap()));
    h.input("a");
    modes(&mut h, true, true);
    assert!(h.read(|ed| ed.typewriter_pending()), "turning focus on keeps typewriter's pending centring");
    wait(&mut h, 210);
    assert!(off_centre(&mut h).abs() <= 2.0, "and it fires: {}", off_centre(&mut h));

    wheel(&mut h, -120., TouchPhase::Started);
    assert!(!h.read(|ed| ed.focus_veiled()), "the wheel lifted the veil");
    modes(&mut h, true, false);
    assert!(!h.read(|ed| ed.focus_veiled()), "turning typewriter off keeps it lifted");
    modes(&mut h, true, true);
    assert!(!h.read(|ed| ed.focus_veiled()), "and on");
    modes(&mut h, false, true);
    modes(&mut h, true, true);
    assert!(h.read(|ed| ed.focus_veiled()), "turning focus itself off and on starts it over");
}

#[test]
fn keys_centre_at_once_with_room_at_both_ends() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    // Turning the mode on at the top kept the first line where it was (row 138); the first key centres it, and
    // the room above lets that happen at scroll 0.
    h.update(|ed, cx| ed.set_selection(Selection::cursor(0), true, cx));
    assert_eq!(scroll_top(&mut h), 0.0);
    assert!(off_centre(&mut h).abs() <= 2.0, "the first line sits at the middle at scroll 0: {}", off_centre(&mut h));
    for _ in 0..6 {
        h.press("down");
        assert!(off_centre(&mut h).abs() <= 2.0, "↓ centres: {}", off_centre(&mut h));
    }
    let anchor = h.main().anchor();
    h.press("shift-down");
    assert_eq!(h.main().anchor(), anchor);
    assert!(off_centre(&mut h).abs() <= 2.0, "⇧↓ centres the head");
    h.press("cmd-down");
    assert_eq!(h.head(), doc.len());
    assert!(off_centre(&mut h).abs() <= 2.0, "the last line too, in the room below: {}", off_centre(&mut h));
    h.press("cmd-up");
    assert_eq!(scroll_top(&mut h), 0.0);
    assert!(off_centre(&mut h).abs() <= 2.0, "and back to the first");
}

#[test]
fn enter_and_undo_centre_at_once() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    let end = doc.find("\n\nParagraph 9 ").unwrap();
    h.select(Selection::cursor(end));
    assert!(off_centre(&mut h).abs() > 2.0);
    h.press("enter");
    assert!(off_centre(&mut h).abs() <= 2.0, "Enter centres the new line: {}", off_centre(&mut h));
    h.select(Selection::cursor(doc.find("Paragraph 2 ").unwrap()));
    h.press("cmd-z");
    assert!(off_centre(&mut h).abs() <= 2.0, "undo centres where it put the caret: {}", off_centre(&mut h));
}

#[test]
fn clicks_select_as_without_the_mode_and_never_scroll() {
    // Typora 0.9.98 (row 35): a triple click in typewriter mode scrolled between its clicks.
    let doc = paragraphs(60);
    let target = doc.find("few words.\n\nParagraph 4 ").unwrap() + 1;
    let ranges = |on: bool| {
        let mut h = Harness::new(&doc, 600., 400.);
        modes(&mut h, false, on);
        let mut out = Vec::new();
        for count in 1..=3 {
            let top = scroll_top(&mut h);
            let p = h.point_at(target);
            h.click(p, count);
            wait(&mut h, 400);
            assert_eq!(scroll_top(&mut h), top, "typewriter {on}: a {count}-click doesn't scroll");
            let main = h.main();
            out.push((main.from(), main.to()));
        }
        out
    };
    let with = ranges(true);
    assert_eq!(with, ranges(false), "the same ranges with the mode on and off");
    assert!(with[2].1 - with[2].0 > 20, "the triple click took the line: {with:?}");
}

#[test]
fn the_wheel_waits_for_quiet_after_the_mode_scrolls() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find("Paragraph 10 ").unwrap()));
    h.press("down");
    // A stream 16 ms apart, started before a centring: it scrolls, then the key centres, then it's swallowed.
    wheel(&mut h, -30., TouchPhase::Moved);
    let moved = scroll_top(&mut h);
    wait(&mut h, 16);
    h.press("down");
    let centred = scroll_top(&mut h);
    assert_ne!(centred, moved, "the key centred");
    for _ in 0..4 {
        wait(&mut h, 16);
        wheel(&mut h, -30., TouchPhase::Moved);
        assert_eq!(scroll_top(&mut h), centred, "the running stream is swallowed");
    }
    // Quiet for 60 ms: the next event scrolls.
    wait(&mut h, 70);
    wheel(&mut h, -30., TouchPhase::Moved);
    assert_ne!(scroll_top(&mut h), centred, "after a quiet 60 ms it scrolls");

    // A new gesture scrolls at once.
    wait(&mut h, 16);
    h.press("down");
    let centred = scroll_top(&mut h);
    wait(&mut h, 16);
    wheel(&mut h, -30., TouchPhase::Started);
    assert_ne!(scroll_top(&mut h), centred, "a finger put down scrolls");

    // An isolated event 100 ms after the last scrolls.
    wait(&mut h, 100);
    h.press("down");
    let centred = scroll_top(&mut h);
    wait(&mut h, 100);
    wheel(&mut h, -30., TouchPhase::Moved);
    assert_ne!(scroll_top(&mut h), centred, "a notch after a pause scrolls");
}

#[test]
fn marked_text_never_centres_and_its_commit_does_after_the_pause() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find(" with a few words.\n\nParagraph 3 ").unwrap()));
    let top = scroll_top(&mut h);
    for text in ["n", "に", "にほ", "にほん", "日本"] {
        let text = text.to_string();
        ime(&mut h, move |ed, w, cx| ed.replace_and_mark_text_in_range(None, &text, None, w, cx));
        assert!(!h.read(|ed| ed.typewriter_pending()));
    }
    wait(&mut h, 400);
    assert_eq!(scroll_top(&mut h), top, "composing never scrolls");
    ime(&mut h, |ed, w, cx| ed.replace_text_in_range(None, "日本", w, cx));
    assert!(h.read(|ed| ed.typewriter_pending()), "the commit is typing");
    wait(&mut h, 210);
    assert!(off_centre(&mut h).abs() <= 2.0, "centred after the pause: {}", off_centre(&mut h));
}

#[test]
fn turning_typewriter_on_and_off_keeps_the_selection_and_the_top_line() {
    let doc = paragraphs(60);
    let mut h = Harness::new(&doc, 600., 400.);
    let from = doc.find("Paragraph 12").unwrap();
    h.select(Selection::single(SelRange::range(from, from + 9)));
    wheel(&mut h, -250., TouchPhase::Moved);
    let (sel, top) = (h.main(), h.read(|ed| ed.top_row()));
    assert!(top.is_some());
    let pad = h.read(|ed| ed.view.placement.unwrap().pad);
    modes(&mut h, false, true);
    assert!(h.read(|ed| ed.view.placement.unwrap().pad) > pad + 100.0, "the room above grew");
    assert_eq!(h.main(), sel);
    assert_eq!(h.read(|ed| ed.top_row()), top, "the top line stays where it was");
    modes(&mut h, false, false);
    assert_eq!(h.main(), sel);
    assert_eq!(h.read(|ed| ed.top_row()), top, "and when it's turned off");
    // At the top of the document too: the room appears above the first line without moving it.
    let mut h = Harness::new(&doc, 600., 400.);
    let first = caret_y(h.caret(0, Assoc::After));
    modes(&mut h, false, true);
    assert_eq!(caret_y(h.caret(0, Assoc::After)), first);
}

#[test]
fn a_resize_keeps_a_centred_caret_centred() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find("Paragraph 14 ").unwrap()));
    h.press("down");
    assert!(off_centre(&mut h).abs() <= 2.0);
    for (w, ht) in [(600., 640.), (380., 640.), (520., 300.)] {
        h.with_window(|_, window, _| window.resize(size(px(w), px(ht))));
        h.frame();
        assert!(off_centre(&mut h).abs() <= 2.0, "{w}×{ht}: {}", off_centre(&mut h));
    }
}

#[test]
fn the_caret_on_a_wrapped_paragraphs_third_row_centres_that_row() {
    let long = "This paragraph is long enough that it wraps onto several rows in a narrow column of text, and then some more words after that.";
    let doc = format!("{}\n\n{long}\n\n{}", paragraphs(8), paragraphs(8));
    let mut h = typewriter(&doc, 300., 400.);
    let start = doc.find("This paragraph").unwrap();
    h.update(|ed, cx| ed.set_selection(Selection::cursor(start), true, cx));
    let first = h.read(|ed| ed.doc_layout().coords_at(start, Assoc::After).unwrap().top);
    h.press("down down");
    let row = h.read(|ed| ed.doc_layout().coords_at(ed.selection().main().head(), ed.selection().main().assoc().unwrap_or(Assoc::After)).unwrap());
    let lh = row.bottom - row.top;
    assert!(h.head() > start && h.head() < start + long.len(), "still in the paragraph");
    assert!((row.top - first - 2.0 * lh).abs() < 1.0, "on its third row: {} vs {first}", row.top);
    assert!(off_centre(&mut h).abs() <= 2.0, "that row centred: {}", off_centre(&mut h));
}

#[test]
fn an_edit_from_elsewhere_above_the_caret_moves_nothing_on_screen() {
    let doc = paragraphs(60);
    let mut h = typewriter(&doc, 600., 400.);
    h.select(Selection::cursor(doc.find("Paragraph 30 ").unwrap()));
    h.press("down");
    let y = caret_y(h.caret_now());
    h.update(|ed, cx| ed.apply_external(ChangeSet::of([Edit::insert(0, "From elsewhere.\n\n")], ed.text().len()), Origin::agent(), cx));
    wait(&mut h, 300);
    assert!((caret_y(h.caret_now()) - y).abs() < 0.5, "{y} vs {}", caret_y(h.caret_now()));
}

#[test]
fn opening_the_frontmatter_keeps_the_page_for_a_frame_then_centres() {
    const FM: &str = "---\nid: 01JABCDEFGHJKMNPQRSTVWXYZ0\ncreated: 2026-10-24\n---\n\n";
    const LAST_PROPERTY: usize = 54;
    let own = |front: &str| front.lines().filter(|l| !l.trim().is_empty()).all(|l| l.starts_with("id: 01") || l.starts_with("created:"));
    let config = Config { own_frontmatter: Some(Arc::new(own)), ..Config::default() };
    let mut h = Harness::build(&format!("{FM}{}", paragraphs(30)), 600., 400., EditorStyle { max_width: None, ..EditorStyle::default() }, config);
    modes(&mut h, false, true);
    h.select(Selection::cursor(FM.len()));
    let line = FM.len() + "Paragraph 0 with a few words.\n\n".len();
    let before = caret_y(h.caret(line, Assoc::After));
    h.press("up");
    assert!(!h.read(|ed| ed.frontmatter_folded()));
    assert_eq!(h.head(), LAST_PROPERTY);
    assert!((caret_y(h.caret(line, Assoc::After)) - before).abs() < 0.5, "the page keeps its place for a frame (D26)");
    assert!(off_centre(&mut h).abs() > 2.0, "not yet centred");
    h.frame();
    assert!(off_centre(&mut h).abs() <= 2.0, "then the last property's line is centred: {}", off_centre(&mut h));
}
