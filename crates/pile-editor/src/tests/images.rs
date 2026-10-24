//! Image rows (PLAN E6, `e6/code-images.md` §2.4, §2.5, §4): an image draws in a row under its line, side by side
//! and wrapping; its height never depends on the caret (I4); ↑/↓ cross it in one step and a click on it puts the
//! caret at the end of its reference; sizes replace estimates without moving the caret's line (D12); the source is
//! only ever called off the UI thread; missing and remote images show a fixed-height line; private mode loads the
//! mosaic (D25).

use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui::{RenderImage, SharedString, Size, point, px, size};
use pile_markdown::{Assoc, Selection};

use super::{Harness, render};
use crate::editor::MarkdownEditor;
use crate::figure::{Figure, Shows};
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

/// What the image rows of the laid-out blocks paint as text (notes and captions), the whole page on screen.
fn painted_texts(h: &mut Harness) -> Vec<SharedString> {
    h.with_window(|editor, window, cx| {
        let ed = editor.read(cx);
        let blocks: Vec<(Rc<BlockLayout>, f32)> = ed.view.laid.iter().map(|(&i, l)| (l.clone(), ed.view.heights.top_of(i))).collect();
        crate::figure::prepaint(ed, blocks.iter().map(|(l, y)| (&**l, *y)), 0.0, -1e6..1e6, window).texts()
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
