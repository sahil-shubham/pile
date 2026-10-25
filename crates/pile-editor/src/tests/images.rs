//! Image rows (PLAN E6, `e6/code-images.md` §2.4, §2.5, §4): an image draws in a row under its line, side by side
//! and wrapping; its height never depends on the caret (I4); ↑/↓ cross it in one step and a click on it puts the
//! caret at the end of its reference and opens it; sizes replace estimates without moving the caret's line (D12);
//! the source is only ever called off the UI thread; missing and remote images show a fixed-height line; private
//! mode loads the mosaic (D25). Images under the caret's line instead (decided 2026-10-25): the switch keeps the
//! caret's line, the preview takes no room and a click on it opens the image. The image viewer, end to end.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{Bounds, RenderImage, SharedString, Size, point, px, size};
use pile_markdown::{Assoc, Selection};

use super::{Harness, render};
use crate::editor::{MarkdownEditor, ViewConfig};
use crate::figure::{Figure, ImagePlacement, Shows};
use crate::image::{ImageInfo, ImageSize, ImageSource};
use crate::layout::BlockLayout;

thread_local! {
    /// Set while a frame lays out and paints on the UI thread.
    static IN_FRAME: Cell<bool> = const { Cell::new(false) };
}

/// One call to the source: whether it ran inside a frame's layout or paint, the reference, and for a load whether
/// it asked for the mosaic.
type Call = (bool, String, Option<bool>);

/// A source that reads an image's size from its name (`a-400x300.png` is 400 × 300 at 72 dpi; `@2x` in the name
/// makes it 144 dpi), says `Missing` for names it hasn't been told are present (those with `missing` in them)
/// and `Remote` for URLs.
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Call>>,
    present: Mutex<HashSet<String>>,
}

fn name_of(reference: &str) -> String {
    let inner = reference.trim_start_matches("![").trim_start_matches('[');
    let dest = inner.split("](").nth(1).unwrap_or(inner).trim_end_matches([')', ']']);
    dest.trim_start_matches("<img src=\"").split('"').next().unwrap_or(dest).to_owned()
}

impl ImageSource for Fake {
    fn info(&self, reference: &str) -> ImageInfo {
        self.calls.lock().unwrap().push((IN_FRAME.with(Cell::get), reference.to_owned(), None));
        let name = name_of(reference);
        if name.starts_with("http") {
            return ImageInfo::Remote(name.into());
        }
        if name.contains("missing") && !self.present.lock().unwrap().contains(&name) {
            return ImageInfo::Missing(name.into());
        }
        let dims = name.rsplit('-').next().unwrap_or("").split('.').next().unwrap_or("").trim_end_matches("@2x");
        let (w, h) = dims.split_once('x').map(|(w, h)| (w.parse().unwrap_or(320), h.parse().unwrap_or(200))).unwrap_or((320, 200));
        let dpi = if name.contains("@2x") { 144. } else { 72. };
        ImageInfo::Size(ImageSize::at_dpi(size(w, h), size(dpi, dpi)))
    }

    fn load(&self, reference: &str, max: Size<u32>, private: bool) -> Result<Arc<RenderImage>, SharedString> {
        self.calls.lock().unwrap().push((IN_FRAME.with(Cell::get), reference.to_owned(), Some(private)));
        let frame = image_frames::Frame::new(image_frames::RgbaImage::new(max.width.min(64), max.height.min(64)));
        Ok(Arc::new(RenderImage::new(vec![frame])))
    }
}

/// A frame laid out and painted, without running what it sent to the executor: what the source hasn't answered
/// stays unanswered.
fn frame_unparked(h: &mut Harness) {
    h.with_window(|_, window, cx| {
        IN_FRAME.with(|f| f.set(true));
        render(window, cx);
        IN_FRAME.with(|f| f.set(false));
    });
}

/// `f` on the editor and a frame, the source's answers left waiting.
fn update_unparked(h: &mut Harness, f: impl FnOnce(&mut MarkdownEditor, &mut gpui::Context<MarkdownEditor>)) {
    let editor = h.editor.clone();
    h.cx.update(|cx| editor.update(cx, f));
    frame_unparked(h);
}

fn with_images(text: &str, width: f32, height: f32) -> (Harness, Arc<Fake>) {
    let mut h = Harness::new(text, width, height);
    let fake = Arc::new(Fake::default());
    let source: Arc<dyn ImageSource> = fake.clone();
    update_unparked(&mut h, |ed, cx| ed.set_image_source(Some(source), cx));
    settle(&mut h);
    (h, fake)
}

/// Frames, each running what it sent to the executor, until the source has answered everything asked.
fn settle(h: &mut Harness) {
    for _ in 0..50 {
        frame_unparked(h);
        h.cx.run_until_parked();
        if h.read(|ed| ed.images_idle()) {
            frame_unparked(h);
            if h.read(|ed| ed.images_idle()) {
                return;
            }
        }
    }
    panic!("the image source never settled");
}

fn layout_at(h: &mut Harness, pos: usize) -> Rc<BlockLayout> {
    h.read(|ed| {
        let (i, _, _) = ed.state().syntax().block_at(pos).expect("a block");
        ed.view.laid.get(&i).cloned().expect("laid out")
    })
}

fn figures(h: &mut Harness, pos: usize) -> Vec<Figure> {
    layout_at(h, pos).figures.clone()
}

/// A figure's window bounds' top-left and size.
fn window_rect(h: &mut Harness, pos: usize, f: &Figure) -> (f32, f32, f32, f32) {
    let (left, top) = h.read(|ed| {
        let (i, _, _) = ed.state().syntax().block_at(pos).unwrap();
        let p = ed.view.placement.unwrap();
        (p.column_left, p.origin_y() + ed.view.heights.top_of(i))
    });
    (left + f.rect.left, top + f.rect.top, f.rect.width(), f.rect.height())
}

#[test]
fn an_image_is_a_row_under_its_line_and_the_caret_never_changes_its_height() {
    let text = "Before\n![shot](a-400x300.png) and text\nAfter\n";
    let (mut h, _) = with_images(text, 700., 800.);
    let layout = layout_at(&mut h, 0);
    let f = &layout.figures[0];
    assert_eq!(f.shows, Shows::Image);
    assert_eq!((f.rect.width(), f.rect.height()), (400., 300.), "its natural size, at 72 dpi");
    let line = &layout.slots[1];
    assert!(f.rect.top >= line.top + line.height, "under its line");
    assert!(layout.slots[2].top >= f.rect.bottom, "the next line under the row");
    let height = layout.height;

    // The caret on the reference reveals its source, which may rewrap the line, but the row stays.
    h.select(Selection::cursor(text.find("a-400").unwrap()));
    let revealed = layout_at(&mut h, 0);
    assert_eq!(revealed.figures[0].rect.height(), 300.);
    assert_eq!(revealed.height, height, "no block height depends on the caret (I4)");
}

#[test]
fn several_images_on_a_line_sit_side_by_side_then_wrap() {
    let text = "![](a-200x100.png) ![](b-200x150.png) ![](c-200x100.png) ![](d-200x100.png)\n";
    let (mut h, _) = with_images(text, 700., 800.);
    let fs = figures(&mut h, 0);
    assert_eq!(fs.len(), 4);
    let gap = h.read(|ed| crate::figure::pad(&ed.style));
    assert_eq!(fs[0].rect.top, fs[1].rect.top, "side by side");
    assert_eq!(fs[1].rect.left, fs[0].rect.right + gap);
    let column = h.read(|ed| ed.view.placement.unwrap().column_width);
    let per_row = ((column + gap) / (200. + gap)).floor() as usize;
    assert!(per_row < 4, "the test needs a wrap at this width");
    assert_eq!(fs[per_row].rect.left, 0.0, "wrapped to the column's edge");
    assert_eq!(fs[per_row].rect.top, fs[0].rect.top + 150. + gap, "under the tallest of the row before");
}

#[test]
fn a_retina_screenshot_shows_at_its_own_dpi_capped_to_the_column() {
    let text = "![](shot-800x400@2x.png)\n![](big-3000x1000@2x.png)\n";
    let (mut h, _) = with_images(text, 700., 800.);
    let fs = figures(&mut h, 0);
    assert_eq!((fs[0].rect.width(), fs[0].rect.height()), (400., 200.), "half its pixels in points");
    let column = h.read(|ed| ed.view.placement.unwrap().column_width);
    assert!((fs[1].rect.width() - column).abs() < 0.01, "never wider than the column");
    assert!((fs[1].rect.height() - column / 3.).abs() < 0.01, "aspect kept");
}

#[test]
fn up_and_down_cross_an_image_in_one_stop() {
    let text = "Before\n![shot](a-400x300.png)\nAfter\n";
    let (mut h, _) = with_images(text, 700., 800.);
    let image_line = text.find("![").unwrap();
    let after = text.find("After").unwrap();
    h.select(Selection::cursor(image_line));
    h.press("down");
    assert_eq!(h.head(), after, "↓ from the image's line crosses its row in one press");
    h.press("up");
    let head = h.head();
    assert!((image_line..after).contains(&head), "↑ lands on the image's line, not in the row: {head}");
    h.press("up");
    assert!(h.head() < image_line, "and once more reaches the line above");
}

#[test]
fn left_right_never_stop_inside_hidden_image_source() {
    // Every stop is a visible grapheme: the caret's own point hit-tests back to it.
    let text = "ab ![shot](a-400x300.png) cd\n";
    let (mut h, _) = with_images(text, 700., 800.);
    h.select(Selection::cursor(0));
    let mut stops = vec![0];
    while h.head() < text.len() - 1 {
        h.press("right");
        let head = h.head();
        assert!(head > *stops.last().unwrap(), "→ always moves");
        let main = h.main();
        let b = h.caret(head, main.assoc().unwrap_or(Assoc::After));
        let p = point(b.origin.x + px(0.5), b.center().y);
        let hit = h.read(|ed| {
            let (x, y) = ed.view.placement.unwrap().to_doc(p);
            pile_markdown::commands::layout::Layout::pos_at(&ed.doc_layout(), pile_markdown::commands::layout::Point { x, y }, None).0
        });
        assert_eq!(hit, head, "the stop at {head} is where it shows");
        stops.push(head);
    }
}

#[test]
fn a_click_on_an_image_puts_the_caret_at_the_end_of_its_reference() {
    let text = "Before\n![shot](a-400x300.png) tail\nAfter\n";
    let (mut h, _) = with_images(text, 700., 800.);
    let f = figures(&mut h, 0)[0].clone();
    let (x, y, w, hh) = window_rect(&mut h, 0, &f);
    h.click(point(px(x + w / 2.), px(y + hh / 2.)), 1);
    let end = text.find(" tail").unwrap();
    assert_eq!(h.head(), end);
    assert_eq!(h.main().assoc(), Some(Assoc::Before), "inside the reference, so its source shows (D10)");
}

#[test]
fn estimated_image_heights_are_replaced_without_moving_the_caret_line() {
    // Images just above the view, in the over-render margin: laid out with estimates, then their sizes land.
    let mut text = String::new();
    for i in 0..6 {
        text.push_str(&format!("![](img{i}-300x900.png)\n\n"));
    }
    for i in 0..60 {
        text.push_str(&format!("Line {i} of text below the images.\n\n"));
    }
    let mut h = Harness::new(&text, 700., 500.);
    let fake = Arc::new(Fake::default());
    let source: Arc<dyn ImageSource> = fake.clone();
    update_unparked(&mut h, |ed, cx| ed.set_image_source(Some(source), cx));
    // Scroll down past the images a little at a time, their sizes not answered yet.
    let img5 = text.find("img5").unwrap();
    let i5 = h.read(|ed| ed.state().syntax().block_at(img5).unwrap().0);
    for _ in 0..200 {
        let (below, top) = h.read(|ed| (ed.view.heights.top_of(i5 + 1), ed.view.placement.unwrap().visible().start));
        if top >= below + 40. {
            break;
        }
        update_unparked(&mut h, |ed, cx| {
            ed.scroll_by(40., cx);
        });
    }
    let view_top = h.read(|ed| ed.view.placement.unwrap().visible().start);
    assert!(h.read(|ed| ed.view.heights.top_of(i5 + 1)) <= view_top, "the images are above the view");
    let caret = h.read(|ed| {
        let p = ed.view.placement.unwrap();
        let (i, _) = ed.view.heights.block_at_y(p.visible().start + 200.);
        ed.state().syntax().block(i).unwrap().0
    });
    update_unparked(&mut h, |ed, cx| ed.set_selection(Selection::cursor(caret), false, cx));
    let estimated = figures(&mut h, img5);
    assert_eq!(estimated[0].shows, Shows::Pending, "an estimate until the size lands");
    let before = h.caret(caret, Assoc::After).origin.y;

    settle(&mut h);
    let measured = figures(&mut h, img5);
    assert_eq!(measured[0].shows, Shows::Image);
    assert!(measured[0].rect.height() > estimated[0].rect.height() + 100., "the row grew");
    let after = h.caret(caret, Assoc::After).origin.y;
    assert!((f32::from(after) - f32::from(before)).abs() < 0.5, "the caret's line stays put: {before:?} → {after:?}");
}

#[test]
fn image_source_is_never_called_on_the_ui_thread() {
    let text = "![a](a-100x100.png)\n\n![b](b-100x100.png)\n\n<img src=\"c-50x50.png\">\n";
    let (mut h, fake) = with_images(text, 700., 800.);
    let calls = fake.calls.lock().unwrap().clone();
    assert!(calls.iter().any(|c| c.2.is_none()), "sizes were asked for");
    assert!(calls.iter().any(|c| c.2.is_some()), "pixels were loaded");
    assert!(calls.iter().all(|c| !c.0), "no call inside a frame's layout or paint: {calls:?}");
    assert_eq!(figures(&mut h, text.find("<img").unwrap()).len(), 1, "an `<img>` tag draws too");
}

#[test]
fn a_missing_image_has_a_fixed_height_and_loads_when_it_appears() {
    let text = "Before\n![](missing-200x100.png)\nAfter\n";
    let (mut h, fake) = with_images(text, 700., 800.);
    let f = figures(&mut h, 0)[0].clone();
    let body = h.read(|ed| f32::from(ed.style.line_height(pile_markdown::decoration::LineKind::Paragraph)));
    assert_eq!(f.shows, Shows::Placeholder("Image not found: missing-200x100.png".into()));
    assert_eq!(f.rect.height(), body, "one muted line");

    // The file appears; the host says so (window activation, an image stored).
    fake.present.lock().unwrap().insert("missing-200x100.png".into());
    update_unparked(&mut h, |ed, cx| ed.images_changed(cx));
    assert_eq!(figures(&mut h, 0)[0].rect.height(), body, "the placeholder keeps its height while asked again");
    settle(&mut h);
    let f = figures(&mut h, 0)[0].clone();
    assert_eq!(f.shows, Shows::Image);
    assert_eq!(f.rect.height(), 100.);
}

#[test]
fn a_remote_image_is_a_placeholder_and_never_loaded() {
    let text = "![](https://example.com/x.png)\n";
    let (mut h, fake) = with_images(text, 700., 800.);
    let f = figures(&mut h, 0)[0].clone();
    assert_eq!(f.shows, Shows::Placeholder("Image on the web, not loaded: https://example.com/x.png".into()));
    assert!(fake.calls.lock().unwrap().iter().all(|c| c.2.is_none()), "no pixels asked for");
}

#[test]
fn private_mode_draws_the_mosaic() {
    let text = "![a](a-100x100.png)\n";
    let (mut h, fake) = with_images(text, 700., 800.);
    assert!(fake.calls.lock().unwrap().iter().any(|c| c.2 == Some(false)));
    let transform: crate::layout::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
    h.update(|ed, cx| ed.set_display_transform(Some(transform), cx));
    settle(&mut h);
    assert!(fake.calls.lock().unwrap().iter().any(|c| c.2 == Some(true)), "the mosaic is loaded in private mode");
}

#[test]
fn the_height_estimate_counts_image_rows_so_laying_out_doesnt_jump() {
    // No final line break: the terminal line is laid out but not estimated, which isn't what this checks.
    let text = "Some text\n![](a-400x300.png) ![](b-400x300.png)\nMore";
    let mut h = Harness::new(text, 700., 800.);
    let fake = Arc::new(Fake::default());
    let source: Arc<dyn ImageSource> = fake.clone();
    update_unparked(&mut h, |ed, cx| ed.set_image_source(Some(source), cx));
    let (estimate, measured) = h.read(|ed| {
        let syntax = ed.state().syntax();
        let (start, block) = syntax.block(0).unwrap();
        (ed.view.oracle.estimate(ed.state().doc(), start, block), ed.view.laid[&0].height)
    });
    assert!(figures(&mut h, 0).iter().all(|f| f.shows == Shows::Pending));
    assert!((estimate - measured).abs() < 1.0, "estimated {estimate}, laid out at estimated sizes {measured}");
}

#[test]
fn without_a_source_no_rows_are_drawn() {
    let mut h = Harness::new("![a](a-100x100.png)\n", 700., 800.);
    assert!(figures(&mut h, 0).is_empty());
}

/// What the image rows of the laid-out blocks, and the preview under the caret's line, paint as text (notes and
/// captions), the whole page on screen and the editor focused.
fn painted_texts(h: &mut Harness) -> Vec<SharedString> {
    h.with_window(|editor, window, cx| {
        let ed = editor.read(cx);
        let syntax = ed.state().syntax();
        let blocks: Vec<(Rc<BlockLayout>, f32, Range<usize>)> = ed
            .view
            .laid
            .iter()
            .filter_map(|(&i, l)| syntax.block(i).map(|(start, b)| (l.clone(), ed.view.heights.top_of(i), start..start + b.len())))
            .collect();
        let bounds = Bounds::new(point(px(0.), px(-1e6)), size(px(1e6), px(2e6)));
        crate::figure::prepaint(ed, blocks.iter().map(|(l, y, r)| (&**l, *y, r.clone())), 0.0, bounds, true, window).texts()
    })
}

#[test]
fn a_line_of_images_without_alt_text_is_captioned_once_with_every_name() {
    let text = "![](a-100x100.png) ![](b-100x100.png)\n\n![](c-100x100.png)\n";
    let (mut h, _) = with_images(text, 700., 800.);
    // The caret off both lines, so neither shows its source.
    h.select(Selection::cursor(text.len()));
    let mut texts = painted_texts(&mut h);
    texts.sort();
    assert_eq!(texts, ["a-100x100.png   b-100x100.png", "c-100x100.png"]);
}

#[test]
fn private_mode_disguises_what_an_image_row_says() {
    // D25: a note naming a file, and a caption, are note text.
    let text = "![](missing-Falcon.png)\n\n![](Falcon-plan-100x100.png)\n";
    let (mut h, _) = with_images(text, 700., 800.);
    assert_eq!(painted_texts(&mut h).len(), 2);
    let transform: crate::layout::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
    h.update(|ed, cx| ed.set_display_transform(Some(transform), cx));
    settle(&mut h);
    let texts = painted_texts(&mut h);
    assert_eq!(texts.len(), 2);
    assert!(texts.iter().all(|t| !t.contains("Falcon") && !t.contains("missing") && !t.contains("Image")), "{texts:?}");
}

#[test]
fn only_the_images_of_lines_laid_out_are_asked_about() {
    // A list is one block: the items of its first screen and the margin round it are laid out, and only their
    // images are asked about, not all 300 (I10).
    let text: String = (0..300).map(|i| format!("- ![](i{i}-100x100.png)\n")).collect();
    let (mut h, fake) = with_images(&text, 700., 800.);
    let asked = |fake: &Fake| fake.calls.lock().unwrap().iter().filter(|c| c.2.is_none()).count();
    let first = asked(&fake);
    assert!(first > 0 && first < 150, "{first} of 300 asked about");
    // Typing in the first item asks about nothing more.
    h.select(Selection::cursor(2));
    h.input("x");
    settle(&mut h);
    assert_eq!(asked(&fake), first);
    let layout = layout_at(&mut h, 0);
    assert!(layout.figures.len() < 150, "figures only for the units laid out: {}", layout.figures.len());
}

/// The images the editor asked its host to open: each reference's range and source.
type Opened = Rc<RefCell<Vec<(Range<usize>, SharedString)>>>;

/// The images the editor asks its host to open from now on, as they're asked.
fn opened(h: &mut Harness) -> Opened {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = opened.clone();
    let editor = h.editor.clone();
    h.cx.update(|cx| {
        cx.subscribe(&editor, move |_, e: &crate::EditorEvent, _| {
            if let crate::EditorEvent::OpenImage { at, reference } = e {
                sink.borrow_mut().push((at.clone(), reference.clone()));
            }
        })
        .detach()
    });
    opened
}

fn place_images(h: &mut Harness, images: ImagePlacement) {
    h.update(|ed, cx| ed.set_view_config(ViewConfig { images, ..ed.view_config().clone() }, cx));
    settle(h);
}

#[test]
fn a_click_on_an_image_asks_the_host_to_open_it_with_the_pages_images_to_step_through() {
    let text = "Before\n![shot](a-400x300.png) tail\n\n<img src=\"c-50x50.png\">\n\n![](b/d%20e-200x100.png)\n";
    let (mut h, _) = with_images(text, 700., 900.);
    let opened = opened(&mut h);
    let f = figures(&mut h, 0)[0].clone();
    let (x, y, w, hh) = window_rect(&mut h, 0, &f);
    h.click(point(px(x + w / 2.), px(y + hh / 2.)), 1);
    let at = text.find("![shot]").unwrap()..text.find(" tail").unwrap();
    assert_eq!(*opened.borrow(), vec![(at.clone(), SharedString::from("![shot](a-400x300.png)"))]);
    assert_eq!(h.head(), at.end, "the caret goes to the reference's end, as before");
    let page = h.read(|ed| ed.page_images());
    assert_eq!(page.iter().map(|i| i.name.as_ref()).collect::<Vec<_>>(), ["a-400x300.png", "c-50x50.png", "d e-200x100.png"]);
    assert_eq!(page[0].at, at);
}

#[test]
fn switching_where_images_show_keeps_the_caret_and_its_line_where_they_are() {
    let mut text = String::new();
    for i in 0..6 {
        for k in 0..5 {
            text.push_str(&format!("Paragraph {i}.{k}\n\n"));
        }
        text.push_str(&format!("![](i{i}-400x200.png)\n\n"));
    }
    text.push_str("The caret's line\n\nAfter\n");
    let (mut h, _) = with_images(&text, 700., 600.);
    let caret = text.find("caret's").unwrap();
    h.update(|ed, cx| ed.set_selection(Selection::cursor(caret), true, cx));
    settle(&mut h);
    let y = |h: &mut Harness| f32::from(h.caret(caret, Assoc::After).origin.y);
    let before = y(&mut h);
    assert!(h.read(|ed| !ed.laid_out_images().is_empty()), "rows in the page");

    place_images(&mut h, ImagePlacement::UnderCaretLine);
    assert!(h.read(|ed| ed.laid_out_images().is_empty()), "no rows under the caret's line");
    assert_eq!(h.head(), caret);
    let under = y(&mut h);
    assert!((under - before).abs() < 0.5, "the caret's line stayed: {before} → {under}");

    place_images(&mut h, ImagePlacement::InPage);
    assert!(h.read(|ed| !ed.laid_out_images().is_empty()));
    assert_eq!(h.head(), caret);
    let back = y(&mut h);
    assert!((back - before).abs() < 0.5, "and back: {before} → {back}");
}

#[test]
fn switching_where_images_show_at_the_bottom_keeps_the_caret_line_too() {
    let mut text = String::new();
    for i in 0..6 {
        for k in 0..5 {
            text.push_str(&format!("Paragraph {i}.{k}\n\n"));
        }
        text.push_str(&format!("![](i{i}-400x200.png)\n\n"));
    }
    // An image under the caret's line too. Anchored to the bottom, rows appearing below the caret would push its
    // line up; the switch keeps the caret's row instead. (Rows disappearing below it at the end of the page leave
    // nothing to scroll to, so there the line comes down as far as the page's end lets it.)
    text.push_str("The caret's line\n\n![](below-400x200.png)\n\nLast\n");
    let (mut h, _) = with_images(&text, 700., 600.);
    place_images(&mut h, ImagePlacement::UnderCaretLine);
    let caret = text.find("caret's").unwrap();
    h.update(|ed, cx| ed.set_selection(Selection::cursor(caret), false, cx));
    // Scrolled to the end: the view is anchored to the bottom.
    h.update(|ed, cx| {
        ed.scroll_by(1e6, cx);
    });
    settle(&mut h);
    assert!(h.read(|ed| ed.view.scroll == crate::viewport::ScrollState::Bottom), "anchored to the bottom");
    let y = |h: &mut Harness| f32::from(h.caret(caret, Assoc::After).origin.y);
    let before = y(&mut h);

    place_images(&mut h, ImagePlacement::InPage);
    assert!(h.read(|ed| !ed.laid_out_images().is_empty()), "rows in the page");
    let after = y(&mut h);
    assert!((after - before).abs() < 0.5, "the caret's line stayed: {before} → {after}");
}

#[test]
fn under_the_caret_line_the_preview_lies_over_the_page_and_a_click_on_it_opens_the_image() {
    let text = "Before\n\n![shot](a-400x300.png) and text\n\nAfter one\n\nAfter two\n\nAfter three\n\nAfter four\n";
    let (mut h, _) = with_images(text, 700., 900.);
    place_images(&mut h, ImagePlacement::UnderCaretLine);
    let opened = opened(&mut h);
    let tops = |h: &mut Harness| h.read(|ed| (0..6).map(|i| ed.view.heights.top_of(i)).collect::<Vec<_>>());
    let away = text.find("After two").unwrap();
    h.select(Selection::cursor(away));
    settle(&mut h);
    let without = tops(&mut h);
    let on_image = text.find(" and text").unwrap();
    h.select(Selection::cursor(on_image));
    settle(&mut h);
    assert_eq!(tops(&mut h), without, "the preview takes no room: no height depends on the caret (I4)");

    // The card is under the caret's line, over "After one": a click on it opens the image, the caret staying.
    let line = h.caret(on_image, Assoc::After);
    let left = h.read(|ed| ed.view.placement.unwrap().column_left);
    let on_card = point(px(left + 40.), line.bottom() + px(60.));
    h.click(on_card, 1);
    let at = text.find("![shot]").unwrap()..on_image;
    assert_eq!(*opened.borrow(), vec![(at, SharedString::from("![shot](a-400x300.png)"))]);
    assert_eq!(h.head(), on_image, "the caret stays on its line");

    // With the caret elsewhere there's no card: the same click goes to the text under it.
    h.select(Selection::cursor(away));
    h.click(on_card, 1);
    assert_eq!(opened.borrow().len(), 1);
    assert_ne!(h.head(), away);
}

#[test]
fn under_the_caret_line_an_image_that_cant_show_says_why_disguised_in_private_mode() {
    let text = "Some ![](missing-Falcon.png) text\n";
    let (mut h, _) = with_images(text, 700., 800.);
    place_images(&mut h, ImagePlacement::UnderCaretLine);
    h.select(Selection::cursor(2));
    settle(&mut h);
    assert_eq!(painted_texts(&mut h), ["Image not found: missing-Falcon.png"]);
    let transform: crate::layout::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphanumeric() { 'x' } else { c }).collect());
    h.update(|ed, cx| ed.set_display_transform(Some(transform), cx));
    settle(&mut h);
    let texts = painted_texts(&mut h);
    assert_eq!(texts.len(), 1);
    assert!(texts.iter().all(|t| !t.contains("Falcon") && !t.contains("Image")), "{texts:?}");
}

/// The image viewer in a window of its own over the fake source, driven by keys and the pointer.
mod viewer {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use gpui::{
        AnyWindowHandle, AppContext, Bounds, Entity, Focusable, HeadlessAppContext, InputEvent, Keystroke, Modifiers, MouseButton,
        MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollWheelEvent, Size, point, px, size,
    };

    use super::{Fake, render};
    use crate::figure::PageImage;
    use crate::style::EditorStyle;
    use crate::viewer::{ImageViewer, ViewerEvent, Zoom};

    struct Viewer {
        cx: HeadlessAppContext,
        window: AnyWindowHandle,
        viewer: Entity<ImageViewer>,
        fake: Arc<Fake>,
        events: Rc<RefCell<Vec<ViewerEvent>>>,
    }

    impl Viewer {
        fn new(references: &[&str], transform: Option<crate::layout::DisplayTransform>) -> Viewer {
            let mut cx = HeadlessAppContext::with_platform(Arc::new(gpui_apple::AppleTextSystem::new()), Arc::new(super::super::NoAssets), || Ok(None));
            cx.update(|cx| cx.bind_keys(crate::viewer::key_bindings()));
            let fake = Arc::new(Fake::default());
            let source: Arc<dyn crate::image::ImageSource> = fake.clone();
            let images: Vec<PageImage> = references
                .iter()
                .enumerate()
                .map(|(i, r)| PageImage { at: i * 100..i * 100 + r.len(), reference: (*r).into(), name: crate::figure::file_name(r).unwrap() })
                .collect();
            let mut viewer = None;
            let handle = cx
                .open_window(size(px(1000.), px(800.)), |_, cx| {
                    let v = cx.new(|cx| ImageViewer::new(source, images, 0, &EditorStyle::default(), transform, cx));
                    viewer = Some(v.clone());
                    v
                })
                .unwrap();
            let viewer = viewer.unwrap();
            let events = Rc::new(RefCell::new(Vec::new()));
            let sink = events.clone();
            cx.update(|cx| cx.subscribe(&viewer, move |_, e: &ViewerEvent, _| sink.borrow_mut().push(e.clone())).detach());
            let mut v = Viewer { cx, window: handle.into(), viewer, fake, events };
            let entity = v.viewer.clone();
            v.cx.update_window(v.window, |_, window, cx| window.focus(&entity.read(cx).focus_handle(cx), cx)).unwrap();
            v.settle();
            v
        }

        /// Frames, each running what the viewer sent to the executor, until it's quiet.
        fn settle(&mut self) {
            for _ in 0..6 {
                self.cx.update_window(self.window, |_, window, cx| render(window, cx)).unwrap();
                self.cx.run_until_parked();
            }
        }

        fn zoom(&mut self) -> Zoom {
            let viewer = self.viewer.clone();
            self.cx.update(|cx| viewer.read(cx).zoom()).expect("laid out")
        }

        fn read<R>(&mut self, f: impl FnOnce(&ImageViewer) -> R) -> R {
            let viewer = self.viewer.clone();
            self.cx.update(|cx| f(viewer.read(cx)))
        }

        fn scale_factor(&mut self) -> f32 {
            self.cx.update_window(self.window, |_, window, _| window.scale_factor()).unwrap()
        }

        /// The view's window bounds: the window less the bars above and below it.
        fn view(&mut self) -> Bounds<Pixels> {
            let z = self.zoom();
            let window = self.cx.update_window(self.window, |_, window, _| window.viewport_size()).unwrap();
            let top = (f32::from(window.height) - z.view.height) / 2.;
            Bounds::new(point(px(0.), px(top)), size(px(z.view.width), px(z.view.height)))
        }

        fn press(&mut self, keys: &str) {
            for key in keys.split(' ') {
                self.cx.update_window(self.window, |_, window, cx| window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx)).unwrap();
                self.settle();
            }
        }

        fn event(&mut self, event: impl InputEvent) {
            let input = event.to_platform_input();
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(input, cx)).unwrap();
            self.settle();
        }

        fn click(&mut self, p: Point<Pixels>, count: usize) {
            for n in 1..=count {
                self.event(MouseMoveEvent { position: p, pressed_button: None, modifiers: Modifiers::default() });
                self.event(MouseDownEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: n, first_mouse: false });
                self.event(MouseUpEvent { button: MouseButton::Left, position: p, modifiers: Modifiers::default(), click_count: n });
            }
        }

        /// The view point `p` in window coordinates.
        fn at(&mut self, p: Point<f32>) -> Point<Pixels> {
            let view = self.view();
            view.origin + point(px(p.x), px(p.y))
        }
    }

    fn device(v: f32, scale: f32) -> u32 {
        (v * scale).ceil() as u32
    }

    #[test]
    fn it_opens_at_fit_decoded_at_the_size_shown_and_decodes_whole_once_zoomed_past_it() {
        let mut v = Viewer::new(&["![shot](shot-2880x1800@2x.png)", "![b](b-400x300.png)"], None);
        let z = v.zoom();
        assert!(z.is_fit());
        assert_eq!(z.natural, size(1440., 900.), "100 % is the image at its own DPI");
        let scale = v.scale_factor();
        let shown = z.shown();
        let fit_pixels = Size { width: device(shown.width, scale).min(2880), height: device(shown.height, scale).min(1800) };
        assert_eq!(v.read(|v| v.decoded_at()), Some(fit_pixels), "decoded at the size shown, in device pixels");
        assert_eq!(v.read(|v| v.caption()), format!("shot-2880x1800@2x.png  ·  2880 × 1800  ·  1 of 2  ·  {} %", z.percent()));

        v.press("cmd-=");
        assert!((v.zoom().scale - z.scale * crate::viewer::STEP).abs() < 1e-4, "⌘= zooms in a step");
        assert_eq!(v.read(|v| v.decoded_at()), Some(Size { width: 2880, height: 1800 }), "past the decode: the whole image, once");
        v.press("cmd-0");
        assert_eq!(v.zoom().scale, 1.0, "⌘0: 100 %");
        v.press("cmd--");
        assert!((v.zoom().scale - 1.0 / crate::viewer::STEP).abs() < 1e-4);
        v.press("cmd-9");
        assert!(v.zoom().is_fit(), "⌘9: fit");
    }

    #[test]
    fn the_pointer_zooms_around_itself_double_click_toggles_and_a_drag_pans() {
        let mut v = Viewer::new(&["![shot](shot-2880x1800@2x.png)"], None);
        let fit = v.zoom();
        let p = point(400., 300.);
        let image_point = |z: &Zoom| {
            let (o, _) = z.bounds();
            ((p.x - o.x) / z.scale, (p.y - o.y) / z.scale)
        };
        let before = image_point(&fit);
        let at = v.at(p);
        // Three notches: past the view on both axes, so neither is held centred.
        v.event(ScrollWheelEvent { position: at, delta: ScrollDelta::Lines(point(0., 3.)), ..Default::default() });
        let wheel = v.zoom();
        assert!((wheel.scale - fit.scale * 1.2f32.powi(3)).abs() < 1e-4, "a wheel notch zooms in by 20 %");
        let after = image_point(&wheel);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01, "around the pointer: {before:?} → {after:?}");
        v.event(PinchEvent { position: at, delta: 0.5, ..Default::default() });
        assert!((v.zoom().scale - wheel.scale * 1.5).abs() < 1e-4, "a pinch zooms by its delta");
        v.press("cmd-9");

        // Double-click: fit to 100 % around the pointer, and back.
        v.click(at, 2);
        let full = v.zoom();
        assert_eq!(full.scale, 1.0);
        let after = image_point(&full);
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01, "{before:?} → {after:?}");

        // A drag pans by what the pointer moved; it doesn't close the viewer.
        let from = full.offset;
        v.event(MouseMoveEvent { position: at, pressed_button: None, modifiers: Modifiers::default() });
        v.event(MouseDownEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::default(), click_count: 1, first_mouse: false });
        let to = at + point(px(-60.), px(-30.));
        v.event(MouseMoveEvent { position: to, pressed_button: Some(MouseButton::Left), modifiers: Modifiers::default() });
        v.event(MouseUpEvent { button: MouseButton::Left, position: to, modifiers: Modifiers::default(), click_count: 1 });
        let panned = v.zoom().offset;
        assert!((panned.x - (from.x - 60.)).abs() < 0.01 && (panned.y - (from.y - 30.)).abs() < 0.01, "{from:?} → {panned:?}");
        // A trackpad's (or a finger's) scroll pans too.
        v.event(ScrollWheelEvent { position: at, delta: ScrollDelta::Pixels(point(px(20.), px(0.))), ..Default::default() });
        assert!((v.zoom().offset.x - (panned.x + 20.)).abs() < 0.01);
        assert!(v.events.borrow().is_empty());
        v.click(at, 2);
        assert!(v.zoom().is_fit(), "double-click from 100 %: fit");
    }

    #[test]
    fn arrows_step_through_the_pages_images_and_esc_or_a_click_off_the_image_closes() {
        let mut v = Viewer::new(&["![a](a-400x300.png)", "![b](b-200x100.png)"], None);
        v.press("left");
        assert_eq!(v.read(|v| v.index()), 0, "the first stays first");
        v.press("right");
        assert_eq!(v.read(|v| v.index()), 1);
        assert_eq!(v.read(|v| v.caption()), "b-200x100.png  ·  200 × 100  ·  2 of 2  ·  100 %");
        v.press("right");
        assert_eq!(v.read(|v| v.index()), 1, "the last stays last");
        // A click on the image does nothing; off it, closes.
        let view = v.zoom().view;
        let centre = v.at(point(view.width / 2., view.height / 2.));
        v.click(centre, 1);
        assert!(v.events.borrow().is_empty());
        let off = v.at(point(10., 10.));
        v.click(off, 1);
        assert_eq!(*v.events.borrow(), [ViewerEvent::Closed]);

        let mut v = Viewer::new(&["![a](a-400x300.png)"], None);
        v.press("escape");
        assert_eq!(*v.events.borrow(), [ViewerEvent::Closed]);
    }

    #[test]
    fn private_mode_shows_the_mosaic_and_a_made_up_name() {
        let transform: crate::layout::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphabetic() { 'x' } else { c }).collect());
        let mut v = Viewer::new(&["![a](Falcon-400x300.png)"], Some(transform));
        let loads: Vec<Option<bool>> = v.fake.calls.lock().unwrap().iter().filter(|c| c.2.is_some()).map(|c| c.2).collect();
        assert!(!loads.is_empty() && loads.iter().all(|l| *l == Some(true)), "only the mosaic is loaded: {loads:?}");
        let caption = v.read(|v| v.caption());
        assert!(!caption.contains("Falcon"), "{caption}");
        v.press("cmd-=");
        let loads = v.fake.calls.lock().unwrap().iter().filter(|c| c.2.is_some()).count();
        assert_eq!(loads, 1, "zooming a mosaic decodes nothing more");
    }

    #[test]
    fn private_mode_turned_on_while_open_shows_the_mosaic_and_a_made_up_name_at_once() {
        let mut v = Viewer::new(&["![a](Falcon-2880x1800@2x.png)"], None);
        v.press("cmd-=");
        let zoom = v.zoom();
        assert_eq!(v.read(|v| v.decoded_at()), Some(Size { width: 2880, height: 1800 }));
        let viewer = v.viewer.clone();
        let transform: crate::layout::DisplayTransform = Rc::new(|s: &str| s.chars().map(|c| if c.is_alphabetic() { 'x' } else { c }).collect());
        v.cx.update(|cx| viewer.update(cx, |viewer, cx| viewer.set_display_transform(Some(transform), cx)));
        assert_eq!(v.read(|v| v.decoded_at()), None, "the real image is dropped at once");
        v.settle();
        assert!(!v.read(|v| v.caption()).contains("Falcon"), "a made-up name");
        assert_eq!(v.fake.calls.lock().unwrap().last().map(|c| c.2), Some(Some(true)), "the mosaic is loaded");
        assert!(v.read(|v| v.decoded_at()).is_some());
        assert_eq!(v.zoom(), zoom, "the zoom stays");

        v.cx.update(|cx| viewer.update(cx, |viewer, cx| viewer.set_display_transform(None, cx)));
        v.settle();
        assert!(v.read(|v| v.caption()).contains("Falcon"));
        assert_eq!(v.fake.calls.lock().unwrap().last().map(|c| c.2), Some(Some(false)), "the image again");
    }

    #[test]
    fn a_denser_display_asks_for_pixels_at_its_scale() {
        let mut v = Viewer::new(&["![shot](shot-2880x1800@2x.png)"], None);
        let scale = v.scale_factor();
        let shown = v.zoom().shown();
        let at = |scale: f32| Size { width: device(shown.width, scale).min(2880), height: device(shown.height, scale).min(1800) };
        assert_eq!(v.read(|v| v.decoded_at()), Some(at(scale)));
        // The window moves to a display with twice the density; its size in points stays.
        let viewer = v.viewer.clone();
        let bounds = v.read(|v| v.view_bounds()).expect("laid out");
        v.cx.update(|cx| viewer.update(cx, |viewer, cx| viewer.frame(bounds, scale * 2., cx)));
        v.cx.run_until_parked();
        assert_eq!(v.read(|v| v.decoded_at()), Some(at(scale * 2.)), "decoded again at the new scale");
    }
}
