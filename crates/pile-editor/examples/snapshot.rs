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
//! text, missing and remote placeholders) and `images-revealed.png` (the caret in a reference, its source shown and
//! the row unmoved).
//! `--joined` shows soft line breaks as spaces (CommonMark's rendering); by default each line break shows, as in
//! Typora and Obsidian.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AppContext, AssetSource, Entity, Focusable, HeadlessAppContext, SharedString, Window, px, size};
use pile_editor::{EditorStyle, ImageSource, MarkdownEditor};
use pile_markdown::{Config, LineBreaks, SelRange, Selection, Text};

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
    // Line numbers in code cards for the shots after it's set.
    let numbers = std::cell::Cell::new(false);
    let mut shot = |name: &str, text: Option<&str>, selection: Selection, scroll: bool| {
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |ed, cx| {
                if numbers.get() != ed.view_config().line_numbers {
                    ed.set_view_config(pile_editor::ViewConfig { line_numbers: numbers.get(), ..ed.view_config().clone() }, cx);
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
}
