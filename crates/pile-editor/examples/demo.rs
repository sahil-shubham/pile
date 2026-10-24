//! Opens a real macOS window with the editor on a Markdown file (or the sample document).
//!
//! cargo run -p pile-editor --example demo -- [--joined] [file.md]
//!
//! `--joined` shows soft line breaks as spaces (CommonMark's rendering); by default each line break shows, as in
//! Typora and Obsidian.
//!
//! ⌘Q quits. The file is never written: the demo prints the document's length on each change instead. With
//! `PILE_DEMO_DUMP=<path>`, it writes the document, then a line `\u{1}selection anchor head ...` and
//! `\u{1}scroll <top>`, to that path after every change, selection change and scroll (for driving it from outside).

use std::sync::Arc;

use gpui::{App, AppContext, Bounds, Focusable, KeyBinding, WindowBounds, WindowOptions, actions, px, size};
use pile_editor::{EditorEvent, EditorStyle, MarkdownEditor};
use pile_markdown::{Config, LineBreaks, Text};

actions!(demo, [Quit]);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let line_breaks = if args.iter().any(|a| a == "--joined") { LineBreaks::Joined } else { LineBreaks::Shown };
    let text = match args.iter().find(|a| *a != "--joined") {
        Some(path) => std::fs::read_to_string(path).unwrap_or_else(|e| panic!("reading {path}: {e}")),
        None => include_str!("../tests/fixtures/sample.md").to_string(),
    };
    let config = Arc::new(Config { line_breaks, ..Config::default() });
    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys(pile_editor::keymap::key_bindings());
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        let bounds = Bounds::centered(None, size(px(900.), px(900.)), cx);
        cx.open_window(WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() }, |window, cx| {
            let editor = cx.new(|cx| MarkdownEditor::new(Text::from(text.as_str()), config.clone(), EditorStyle::default(), window, cx));
            let dump = std::env::var_os("PILE_DEMO_DUMP");
            cx.subscribe(&editor, move |editor, event: &EditorEvent, cx| {
                match event {
                    EditorEvent::Changed { version, .. } => println!("version {version}: {} bytes", editor.read(cx).text().len()),
                    EditorEvent::LinkClicked { url, .. } => println!("link: {url}"),
                    EditorEvent::SecondaryClick { pos, .. } => println!("secondary click at {pos}"),
                    _ => {}
                }
                if let Some(path) = &dump {
                    let editor = editor.read(cx);
                    let ranges: Vec<String> = editor.selection().ranges().iter().map(|r| format!("{} {}", r.anchor(), r.head())).collect();
                    let out = format!("{}\u{1}selection {}\n\u{1}scroll {}\n", editor.text(), ranges.join(" "), editor.scroll_top());
                    std::fs::write(path, out).expect("write the dump");
                }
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
