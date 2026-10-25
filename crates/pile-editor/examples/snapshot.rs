//! Renders the editor headlessly with Metal and writes PNGs of a sample document, for reviewing the look without a
//! display or Screen Recording permission (as `crates/pile/examples/snapshot.rs`).
//!
//! cargo run -p pile-editor --example snapshot -- [--joined] [out-dir] [file.md]
//!
//! Writes `caret.png` (the caret in plain text), `bold.png` (the caret inside `**bold**`, its markers revealed) and
//! `selection.png` (a selection across blocks) to `out-dir` (default `target/snapshots`); then, from
//! `tests/fixtures/tables.md`, `table-caret.png` (the caret in a bold cell, the grid not moving), `table-selection.png`
//! (a selection across cells, painted cell-wise) and `table-wide.png` (the caret in the last column of a 30-column
//! table, scrolled sideways into view); then, from `tests/fixtures/images.md` with pile's screenshot fixtures,
//! `images.png` (image rows under their lines, side by side, a file name as the caption of an image with no alt
//! text, missing and remote placeholders), `images-revealed.png` (the caret in a reference, its source shown and
//! the row unmoved), `images-under-caret.png` (View → Image Previews → Under the Caret's Line: no rows, the caret's
//! line's image in a card under it over the text) and `images-in-page.png` (the same caret back in the page's rows,
//! its line where it was); then the math shots; then `focus-light.png` and `focus-dark.png` (focus mode's veil over
//! all but the list item the caret is in, on the light page and pile's dark one) and `typewriter.png` (typewriter
//! mode, the caret's row in the middle of the view); then, from `tests/fixtures/caret.md` in pile's page style,
//! `caret-bar-<context>.png` and `caret-block-<context>.png`: the caret's surroundings in each context
//! (`docs/research/editor-core/e7/caret.md`); last, the image viewer over a Retina screenshot, `viewer-fit.png` as it
//! opens and `viewer-zoomed.png` at 100 % around a point.
//! `--joined` shows soft line breaks as spaces (CommonMark's rendering); by default each line break shows, as in
//! Typora and Obsidian.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AppContext, AssetSource, Entity, Focusable, HeadlessAppContext, SharedString, Window, px, size};
use pile_editor::{CaretShape, CaretStyle, EditorStyle, ImagePlacement, ImageSource, ImageViewer, MarkdownEditor, PageImage};
use pile_markdown::{Assoc, Config, LineBreaks, SelRange, Selection, Text};

#[path = "../benches/support/fixture_images.rs"]
mod fixture_images;

struct NoAssets;

impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn render(window: &mut Window, cx: &mut gpui::App) {
    window.refresh();
    window.draw(cx).clear(cx);
}

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let line_breaks = if all.iter().any(|a| a == "--joined") { LineBreaks::Joined } else { LineBreaks::Shown };
    let mut args = all.into_iter().filter(|a| a != "--joined");
    let out = PathBuf::from(args.next().unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/snapshots").into()));
    let text = match args.next() {
        Some(path) => std::fs::read_to_string(path).expect("read the document"),
        None => include_str!("../tests/fixtures/sample.md").to_string(),
    };
    let config = Arc::new(Config { line_breaks, ..Config::default() });
    std::fs::create_dir_all(&out).expect("create the output directory");

    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| cx.bind_keys(pile_editor::keymap::key_bindings()));
    let mut editor: Option<Entity<MarkdownEditor>> = None;
    let handle = cx
        .open_window(size(px(900.), px(1250.)), |window, cx| {
            let entity = cx.new(|cx| MarkdownEditor::new(Text::from(text.as_str()), config.clone(), EditorStyle::default(), window, cx));
            editor = Some(entity.clone());
            entity
        })
        .expect("open the window");
    let editor = editor.expect("the editor was made");
    let window = handle.into();
    cx.update_window(window, |_, window, cx| {
        let focus = editor.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        render(window, cx);
    })
    .expect("focus");
    cx.run_until_parked();
    let images: Arc<dyn ImageSource> = Arc::new(fixture_images::FixtureImages::new());
    cx.update(|cx| editor.update(cx, |ed, cx| ed.set_image_source(Some(images), cx)));

    let doc = text.as_str();
    // Line numbers in code cards for the shots after it's set; focus and typewriter mode, where images show, and a new
    // style, likewise.
    let numbers = std::cell::Cell::new(false);
    let modes = std::cell::Cell::new((false, false));
    let placement = std::cell::Cell::new(ImagePlacement::InPage);
    let restyle: std::cell::RefCell<Option<EditorStyle>> = Default::default();
    let mut shot = |name: &str, text: Option<&str>, selection: Selection, scroll: bool| {
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |ed, cx| {
                let ((focus, typewriter), line_numbers, images) = (modes.get(), numbers.get(), placement.get());
                let config = pile_editor::ViewConfig { line_numbers, focus, typewriter, images, ..ed.view_config().clone() };
                if &config != ed.view_config() {
                    ed.set_view_config(config, cx);
                }
                if let Some(style) = restyle.borrow_mut().take() {
                    ed.set_style(style, cx);
                }
                if let Some(text) = text {
                    ed.set_document(Text::from(text), Selection::cursor(0), cx);
                }
            });
            render(window, cx);
            editor.update(cx, |ed, cx| ed.set_selection(selection, scroll, cx));
            render(window, cx);
            render(window, cx);
        })
        .expect("select");
        // Image sizes, then their pixels, and formula renders come back from the background executor: a frame after
        // each.
        for _ in 0..5 {
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| render(window, cx)).expect("a frame");
        }
        let image = cx.capture_screenshot(window).expect("capture");
        let path = out.join(name);
        image.save(&path).expect("save the image");
        println!("{}: {}x{}", path.display(), image.width(), image.height());
    };
    let plain = doc.find("This paragraph").map_or(0, |i| i + 4);
    shot("caret.png", None, Selection::cursor(plain), false);
    let bold = doc.find("bold**").map_or(0, |i| i + 2);
    shot("bold.png", None, Selection::cursor(bold), false);
    let from = doc.find("runs long").unwrap_or(0);
    let to = doc.find("Second item").map_or(doc.len(), |i| i + 6);
    shot("selection.png", None, Selection::single(SelRange::range(from, to)), false);

    let tables = include_str!("../tests/fixtures/tables.md");
    let out_cell = tables.find("**out**").map_or(0, |i| i + 3);
    shot("table-caret.png", Some(tables), Selection::cursor(out_cell), false);
    let (from, to) = (tables.find("Kind").unwrap_or(0), tables.find("writes").map_or(0, |i| i + 3));
    shot("table-selection.png", None, Selection::single(SelRange::range(from, to)), false);
    let last = tables.rfind("last").map_or(0, |i| i + 2);
    shot("table-wide.png", None, Selection::cursor(last), true);

    let page = include_str!("../tests/fixtures/images.md");
    shot("images.png", Some(page), Selection::cursor(0), true);
    let inside = page.find("screenshot-72.png)\n\nA").unwrap_or(0);
    shot("images-revealed.png", None, Selection::cursor(inside), false);
    // Images under the caret's line instead (decided 2026-10-25): no rows, the references text, and the caret's line's
    // image in a card under it, over the text.
    placement.set(ImagePlacement::UnderCaretLine);
    let board = page.find("9:30](").unwrap_or(0);
    shot("images-under-caret.png", None, Selection::cursor(board), false);
    placement.set(ImagePlacement::InPage);
    shot("images-in-page.png", None, Selection::cursor(board), false);

    let math = include_str!("../tests/fixtures/math-subset.md");
    shot("math.png", Some(math), Selection::cursor(0), false);
    let inline = math.find("mc^2").unwrap_or(0);
    shot("math-inline-revealed.png", None, Selection::cursor(inline), false);
    let display = math.find("e^{-x^2}").unwrap_or(0);
    shot("math-display-revealed.png", None, Selection::cursor(display), false);
    let fence = math.find("a \\\\ b").unwrap_or(0);
    shot("math-fence-revealed.png", None, Selection::cursor(fence), false);
    numbers.set(true);
    let code = math.find("let water").unwrap_or(0);
    shot("line-numbers.png", None, Selection::cursor(code), false);
    let sub = math.find("<sub>").unwrap_or(0);
    shot("subset-revealed.png", None, Selection::cursor(sub + 5), false);
    shot("math-page.png", Some(include_str!("../tests/fixtures/math.md")), Selection::cursor(0), false);

    // Focus mode (D25): the veil over everything but the caret's block, in the light page and in pile's dark one;
    // then typewriter mode, the caret's row centred.
    numbers.set(false);
    let in_list = doc.find("Second item").map_or(0, |i| i + 3);
    modes.set((true, false));
    shot("focus-light.png", Some(doc), Selection::cursor(in_list), false);
    restyle.replace(Some(dark()));
    shot("focus-dark.png", None, Selection::cursor(in_list), false);
    restyle.replace(Some(EditorStyle::default()));
    modes.set((false, true));
    shot("typewriter.png", None, Selection::cursor(plain), true);
    cx.update(|cx| editor.update(cx, |ed, cx| ed.set_view_config(pile_editor::ViewConfig::default(), cx)));

    // The caret in each context (`docs/research/editor-core/e7/caret.md`) on pile's page: one monospaced family
    // (Iosevka, else Menlo) at 16 px and 1.65 line height, Typora's heading scale; a bar, then Vim's block. Each
    // `caret-<shape>-<context>.png` is the caret's surroundings at the renderer's scale.
    let family = cx.update(|cx| {
        let ts = cx.text_system();
        let id = ts.resolve_font(&gpui::font("Iosevka"));
        if ts.get_font_for_id(id).is_some_and(|f| f.family == "Iosevka") { "Iosevka" } else { "Menlo" }
    });
    let body = px(16.);
    let page = EditorStyle {
        font_family: family.into(),
        code_font_family: family.into(),
        body_size: body,
        code_size: body,
        line_height: 1.65,
        heading_sizes: [body * 2., body * 1.5, body * 1.25, body, body, body],
        heading_line_height: 1.4,
        max_width: None,
        padding: px(24.),
        ..EditorStyle::default()
    };
    let doc = include_str!("../tests/fixtures/caret.md");
    let at = |s: &str, k: usize| doc.find(s).map_or(0, |i| i + k);
    let contexts = [
        ("heading", at("Heading one", 3), Assoc::After),
        ("heading-end", at("Heading one", 11), Assoc::Before),
        ("heading-3-end", at("Heading three", 13), Assoc::Before),
        ("body", at("Body", 2), Assoc::After),
        ("body-end", at(" here", 5), Assoc::Before),
        ("code-span", at("`code`", 2), Assoc::After),
        ("empty-line", at(" here", 7), Assoc::After),
        ("code-block", at("code line", 2), Assoc::After),
        ("code-block-end", at("code line", 9), Assoc::Before),
        ("cell", at("cell", 2), Assoc::After),
        ("cell-end", at("cell", 4), Assoc::Before),
        ("beside-sup", at(" and H", 1), Assoc::After),
        ("raised-line", at("raised", 2), Assoc::After),
        ("raised-line-end", at("line end", 8), Assoc::Before),
    ];
    for shape in [CaretShape::Bar, CaretShape::Block] {
        let style = EditorStyle { caret: CaretStyle { shape, ..page.caret }, ..page.clone() };
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |ed, cx| {
                ed.set_style(style, cx);
                ed.set_document(Text::from(doc), Selection::cursor(0), cx);
            });
            render(window, cx);
        })
        .expect("restyle");
        for (name, pos, assoc) in contexts {
            cx.update_window(window, |_, window, cx| {
                editor.update(cx, |ed, cx| ed.set_selection(Selection::single(SelRange::cursor(pos).with_assoc(Some(assoc))), false, cx));
                render(window, cx);
            })
            .expect("select");
            for _ in 0..5 {
                cx.run_until_parked();
                cx.update_window(window, |_, window, cx| render(window, cx)).expect("a frame");
            }
            let caret = cx.update(|cx| editor.read(cx).bounds_for_offset(pos, assoc)).expect("the caret is laid out");
            let image = cx.capture_screenshot(window).expect("capture");
            let scale = image.width() as f32 / 900.;
            let (w, h) = ((320. * scale) as u32, ((f32::from(caret.size.height) + 48.) * scale) as u32);
            let x = ((f32::from(caret.origin.x) - 160.).max(0.) * scale) as u32;
            let y = ((f32::from(caret.origin.y) - 24.).max(0.) * scale) as u32;
            let crop = image_frames::imageops::crop_imm(&image, x, y, w.min(image.width() - x), h.min(image.height() - y)).to_image();
            let shape = if shape == CaretShape::Bar { "bar" } else { "block" };
            let path = out.join(format!("caret-{shape}-{name}.png"));
            crop.save(&path).expect("save the image");
            println!("{}: {}x{}", path.display(), crop.width(), crop.height());
        }
    }

    // The image viewer (decided 2026-10-25) over a Retina-sized image (2880 × 1800 at 144 dpi; pile's fixtures are
    // thumbnails): `viewer-fit.png` as it opens, then `viewer-zoomed.png` at 100 % (⌘0) around a point left of and
    // above the centre.
    cx.update(|cx| cx.bind_keys(pile_editor::viewer::key_bindings()));
    let source: Arc<dyn ImageSource> = Arc::new(Board);
    let images: Vec<PageImage> = ["![The board at 9:30](board-2880x1800@2x.png)", "![b](screenshot-72.png)"]
        .iter()
        .map(|r| PageImage { at: 0..r.len(), reference: (*r).into(), name: pile_editor::figure::file_name(r).unwrap_or_default() })
        .collect();
    let mut viewer = None;
    let handle = cx
        .open_window(size(px(900.), px(700.)), |_, cx| {
            let v = cx.new(|cx| ImageViewer::new(source, images, 0, &EditorStyle::default(), None, cx));
            viewer = Some(v.clone());
            v
        })
        .expect("open the viewer's window");
    let viewer = viewer.expect("the viewer was made");
    let window = handle.into();
    let mut shot = |name: &str, keys: &[&str]| {
        cx.update_window(window, |_, window, cx| {
            window.focus(&viewer.read(cx).focus_handle(cx), cx);
            window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: gpui::point(px(330.), px(260.)), ..Default::default() }), cx);
            for key in keys {
                window.dispatch_keystroke(gpui::Keystroke::parse(key).expect("a key"), cx);
            }
            render(window, cx);
        })
        .expect("keys");
        for _ in 0..5 {
            cx.run_until_parked();
            cx.update_window(window, |_, window, cx| render(window, cx)).expect("a frame");
        }
        let image = cx.capture_screenshot(window).expect("capture");
        let path = out.join(name);
        image.save(&path).expect("save the image");
        println!("{}: {}x{}", path.display(), image.width(), image.height());
    };
    shot("viewer-fit.png", &[]);
    shot("viewer-zoomed.png", &["cmd-0"]);
}

/// pile's dark page (`crates/pile/src/style.rs`'s dark palette, as `Style::markdown_editor` maps it), at this
/// example's sizes.
fn dark() -> EditorStyle {
    let hex = |value: u32| -> gpui::Hsla { gpui::rgb(value).into() };
    let (paper, ink, muted, faint, accent) = (hex(0x1B1A18), hex(0xE8E5DF), hex(0x9A958C), hex(0x5E5A54), hex(0x86AEDB));
    EditorStyle {
        text: ink,
        heading: ink,
        muted,
        background: paper,
        marker: faint,
        link: accent,
        url: faint,
        image: hex(0xB7A3E0),
        quote_text: ink.opacity(0.78),
        quote_bar: faint,
        code_text: ink,
        code_background: faint.opacity(0.22),
        code_classes: pile_editor::code_colours(true),
        done_task: muted,
        list_marker: faint,
        rule: faint,
        selection: accent.opacity(0.28),
        focus_veil: paper.opacity(0.7),
        caret: CaretStyle { color: accent, ..EditorStyle::default().caret },
        table_border: faint,
        table_header_background: faint.opacity(0.12),
        ..EditorStyle::default()
    }
}

/// A made-up Retina screenshot for the viewer's shots: 2880 × 1800 pixels at 144 dpi, a board of cards on a gradient,
/// so fit and 100 % look different.
struct Board;

impl ImageSource for Board {
    fn info(&self, _: &str) -> pile_editor::ImageInfo {
        pile_editor::ImageInfo::Size(pile_editor::ImageSize::at_dpi(size(2880, 1800), size(144., 144.)))
    }

    fn load(&self, _: &str, max: gpui::Size<u32>, _private: bool) -> Result<Arc<gpui::RenderImage>, SharedString> {
        let scale = (max.width as f32 / 2880.).min(max.height as f32 / 1800.).min(1.);
        let (w, h) = (((2880. * scale) as u32).max(1), ((1800. * scale) as u32).max(1));
        let rgba = image_frames::RgbaImage::from_fn(w, h, |x, y| {
            // In the full image's pixels: columns of cards 360 wide, 200 tall, with 40 between.
            let (fx, fy) = (x as f32 / scale, y as f32 / scale);
            let (cx, cy) = (fx % 400., fy % 240.);
            let card = cx > 40. && cy > 40.;
            let line = card && cy > 80. && (cy - 80.) % 30. < 6. && cx < 40. + 360. * (0.4 + 0.5 * ((fx / 400.).floor() * 0.37 + (fy / 240.).floor() * 0.61).fract());
            // BGRA, as GPUI paints.
            let [r, g, b] = if line {
                [90, 96, 110]
            } else if card {
                [250, 248, 244]
            } else {
                [(60. + 80. * fx / 2880.) as u8, (90. + 60. * fy / 1800.) as u8, 150]
            };
            image_frames::Rgba([b, g, r, 255])
        });
        Ok(Arc::new(gpui::RenderImage::new(vec![image_frames::Frame::new(rgba)])))
    }
}
