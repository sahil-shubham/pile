//! Renders the editor headlessly with Metal and writes PNGs of a sample document, for reviewing the look without a
//! display or Screen Recording permission (as `crates/pile/examples/snapshot.rs`).
//!
//! cargo run -p pile-editor --example snapshot -- [--joined] [out-dir] [file.md]
//!
//! Writes `caret.png` (the caret in plain text), `bold.png` (the caret inside `**bold**`, its markers revealed) and
//! `selection.png` (a selection across blocks) to `out-dir` (default `target/snapshots`).
//! `--joined` shows soft line breaks as spaces (CommonMark's rendering); by default each line break shows, as in
//! Typora and Obsidian.

use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AppContext, AssetSource, Entity, Focusable, HeadlessAppContext, SharedString, Window, px, size};
use pile_editor::{EditorStyle, MarkdownEditor};
use pile_markdown::{Config, LineBreaks, SelRange, Selection, Text};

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

    let doc = text.as_str();
    let mut shot = |name: &str, selection: Selection| {
        cx.update_window(window, |_, window, cx| {
            editor.update(cx, |ed, cx| ed.set_selection(selection, false, cx));
            render(window, cx);
        })
        .expect("select");
        let image = cx.capture_screenshot(window).expect("capture");
        let path = out.join(name);
        image.save(&path).expect("save the image");
        println!("{}: {}x{}", path.display(), image.width(), image.height());
    };
    let plain = doc.find("This paragraph").map_or(0, |i| i + 4);
    shot("caret.png", Selection::cursor(plain));
    let bold = doc.find("bold**").map_or(0, |i| i + 2);
    shot("bold.png", Selection::cursor(bold));
    let from = doc.find("runs long").unwrap_or(0);
    let to = doc.find("Second item").map_or(doc.len(), |i| i + 6);
    shot("selection.png", Selection::single(SelRange::range(from, to)));
}
