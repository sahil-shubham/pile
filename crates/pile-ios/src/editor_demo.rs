//! The new editor on the iPhone, for its device test (`docs/research/editor-core/e4/device-test.md`, PLAN-editor E4
//! item 4) before pile switches to it at E5. Launched with `PILE_EDITOR_DEMO=1` instead of pile's own window: one
//! `pile_editor::MarkdownEditor` over [`DOCUMENT`], never saved, with the edit menu a host draws over a touch
//! selection (`MarkdownEditor::touch_menu`), and a status line showing the selection, the marked text and the
//! document's length, so each step of the test can be checked against exact numbers.
//!
//! At launch and after every change and selection change it writes the document and the status to
//! `Documents/editor-demo.txt` (replacing the file), which the simulator's UI tests read (`ios/UITests`,
//! `EditorDemoUITests`). The file starts with `PILE_EDITOR_DEMO_RUN` from the environment, so a test only ever reads
//! the dump of the launch it made, never one an earlier run left behind.

use std::sync::Arc;

use gpui_kit::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, WindowOptions, div, hsla, px,
};
use pile_editor::{EditorEvent, EditorStyle, MarkdownEditor, TouchMenuItem};
use pile_markdown::{Config, Text};

/// What the device test works on; its sections are the test's steps.
pub const DOCUMENT: &str = "\
# Touch and keyboard

quick select value

A paragraph long enough to wrap across three or four lines on a phone, so that a handle can be dragged from one \
line into the next and back again without lifting the finger.

- one
- two

Type here: 

Code `teh` stays as typed.
";

/// Opens the editor window.
pub fn open(cx: &mut App) {
    cx.bind_keys(pile_editor::keymap::key_bindings());
    cx.open_window(WindowOptions::default(), |window, cx| cx.new(|cx| EditorDemo::new(window, cx)))
        .expect("open the editor demo window");
}

struct EditorDemo {
    editor: Entity<MarkdownEditor>,
    _observe: Subscription,
    _dump: Subscription,
}

impl EditorDemo {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            MarkdownEditor::new(Text::from(DOCUMENT), Arc::new(Config::default()), EditorStyle::default(), window, cx)
        });
        // The menu and the status line follow every change of the editor.
        let observe = cx.observe(&editor, |_, _, cx| cx.notify());
        let dump = cx.subscribe(&editor, |demo, _, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed { .. } | EditorEvent::SelectionChanged) {
                demo.dump(cx);
            }
        });
        let demo = EditorDemo { editor, _observe: observe, _dump: dump };
        demo.dump(cx);
        demo
    }

    fn dump(&self, cx: &App) {
        let run = std::env::var("PILE_EDITOR_DEMO_RUN").unwrap_or_default();
        let out = format!("\u{1}run {run}\n{}\u{1}{}\n", self.editor.read(cx).text(), self.status(cx));
        if let Err(error) = std::fs::write(super::documents().join("editor-demo.txt"), out) {
            log::warn!("editor demo: couldn't write its state: {error}");
        }
    }

    fn status(&self, cx: &App) -> SharedString {
        let ed = self.editor.read(cx);
        let main = ed.selection().main();
        let marked = ed.marked_range().map_or("none".to_string(), |r| format!("{}..{}", r.start, r.end));
        format!("sel {}..{}  marked {}  len {}", main.anchor(), main.head(), marked, ed.text().len()).into()
    }
}

impl Render for EditorDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (top, bottom, _, _) = gpui_mobile::safe_area_insets();
        let menu = self.editor.read(cx).touch_menu().map(|menu| {
            let item = |id: &'static str, label: &'static str, action: TouchMenuItem| {
                let editor = self.editor.clone();
                div()
                    .id(id)
                    .px_3()
                    .py_2()
                    .text_color(hsla(0., 0., 1., 1.))
                    .child(label)
                    .on_click(move |_, window, cx| {
                        editor.update(cx, |ed, cx| ed.touch_menu_action(action, window, cx));
                    })
            };
            let mut row = div().flex().flex_row();
            if menu.has_selection && menu.editable {
                row = row.child(item("cut", "Cut", TouchMenuItem::Cut));
            }
            if menu.has_selection {
                row = row.child(item("copy", "Copy", TouchMenuItem::Copy));
            }
            if menu.editable {
                row = row.child(item("paste", "Paste", TouchMenuItem::Paste));
            }
            row = row.child(item("select-all", "Select All", TouchMenuItem::SelectAll));
            // Above the selection, or below it when there's no room above (iOS's own placement).
            let height = 40.;
            let above = f32::from(menu.anchor.top()) - height - 4.;
            let y = if above > top { above } else { f32::from(menu.anchor.bottom()) + 4. };
            div()
                .absolute()
                .top(px(y))
                .left(px(f32::from(menu.anchor.left()).max(8.)))
                .h(px(height))
                .rounded_md()
                .bg(hsla(0., 0., 0.15, 0.95))
                .occlude()
                .child(row)
        });
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .pt(px(top))
            // The keyboard is already out of the way: the app pins its view above `keyboardLayoutGuide`.
            .pb(px(bottom))
            .bg(hsla(0., 0., 1., 1.))
            .child(div().flex_1().min_h_0().child(self.editor.clone()))
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hsla(0., 0., 0.35, 1.))
                    .child(self.status(cx)),
            )
            .children(menu)
    }
}
