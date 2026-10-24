//! Opens a real macOS window with the editor on a Markdown file (or the sample document).
//!
//! cargo run -p pile-editor --example demo -- [file.md]
//!
//! ⌘Q quits. The file is never written: the demo prints the document's length on each change instead.

use std::sync::Arc;

use gpui::{App, AppContext, Bounds, Focusable, KeyBinding, WindowBounds, WindowOptions, actions, px, size};
use pile_editor::{EditorEvent, EditorStyle, MarkdownEditor};
use pile_markdown::{Config, Text};

actions!(demo, [Quit]);

fn main() {
    let text = match std::env::args().nth(1) {
        Some(path) => std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}")),
        None => include_str!("../tests/fixtures/sample.md").to_string(),
    };
    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys(pile_editor::keymap::key_bindings());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let bounds = Bounds::centered(None, size(px(900.), px(900.)), cx);
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, |window, cx| {
            let editor = cx.new(|cx| MarkdownEditor::new(Text::from(text.as_str()), Arc::new(Config::default()), EditorStyle::default(), window, cx));
            cx.subscribe(&editor, |editor, event: &EditorEvent, cx| match event {
                EditorEvent::Changed { version, .. } => println!("version {version}: {} bytes", editor.read(cx).text().len()),
                EditorEvent::LinkClicked { url, .. } => println!("link: {url}"),
                _ => {}
            })
            .detach();
            let focus = editor.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            editor
        })
        .expect("open the window");
        cx.activate(true);
    });
}
