//! Help → pile Manual's window: the manual as one page in pile's own editor, read-only, in the
//! page's styles (as a note's preview card shows a note, `pad::peek`), with its sections listed
//! beside it. It's made as the window opens (`super::build`), so it has the keys the keymap has
//! then. Esc or ⌘W closes it.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, ClickEvent, Context, Entity, FocusHandle, Focusable, IntoElement,
    KeyBinding, Render, WeakEntity, Window, div, px,
};
use pile_editor::{Autoscroll, MarkdownEditor, ViewConfig};
use pile_markdown::{Selection, Text};

use crate::style::Style;

/// The window's key context.
pub const CONTEXT: &str = "Manual";

/// How wide the list of sections is.
const CONTENTS_WIDTH: f32 = 220.;

gpui_kit::actions!(
    pile,
    [
        /// Help → pile Manual.
        ShowManual,
        /// Esc in the manual: closes it.
        CloseManual,
    ]
);

/// Help → pile Manual, and Esc in its window.
pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseManual, Some(CONTEXT))]);
    cx.on_action(|_: &ShowManual, cx| open(cx));
}

/// Opens the manual, or brings it forward if it's open.
pub fn open(cx: &mut App) {
    if let Some((window, _)) = window(cx) {
        // Deferred: chosen with the manual in front, Help → pile Manual arrives inside its
        // window's own update, which holds the window.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        });
        return;
    }
    let options = crate::windows::window_options("pile Manual", 980., 780., cx);
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| ManualView::new(window, cx))
    }) {
        Ok((window, view)) => cx.set_global(ManualWindow(window, view.downgrade())),
        Err(error) => eprintln!("pile: couldn't open the manual: {error}"),
    }
}

struct ManualWindow(AnyWindowHandle, WeakEntity<ManualView>);
impl gpui_kit::Global for ManualWindow {}

/// The manual's window and what it shows, while it's open.
pub fn window(cx: &App) -> Option<(AnyWindowHandle, Entity<ManualView>)> {
    let open = cx.try_global::<ManualWindow>()?;
    let view = open.1.upgrade()?;
    cx.windows().contains(&open.0).then_some((open.0, view))
}

pub struct ManualView {
    editor: Entity<MarkdownEditor>,
    /// Each section's id and title, and where its heading starts in the page.
    contents: Vec<(&'static str, &'static str, usize)>,
    /// The section last gone to from the list.
    current: Option<usize>,
}

impl Focusable for ManualView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

impl ManualView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let manual = super::build(cx);
        let sections: Vec<&super::Section> = manual.sections.iter().collect();
        let (text, starts) = super::document(&sections);
        // The caret where the first section's text starts, below its title, so no mark shows.
        let caret = sections.first().map_or(0, |s| "# \n\n".len() + s.title.len());
        let contents = sections
            .iter()
            .zip(starts)
            .map(|(section, at)| (section.id, section.title, at))
            .collect();
        let mode = crate::view_mode(cx);
        let config = Arc::new(pile_markdown::Config {
            read_only: true,
            mode,
            ..pile_markdown::Config::default()
        });
        let style = Style::get(cx).markdown_editor(mode);
        let view = ViewConfig {
            overscroll: px(120.),
            scroll_margin: px(24.),
            label: Some("pile Manual".into()),
            ..ViewConfig::default()
        };
        let editor = cx.new(|cx| {
            let mut editor = MarkdownEditor::new(Text::from(text), config, style, window, cx);
            editor.set_view_config(view, cx);
            editor.set_highlighter(Some(crate::code_highlight::Syntect::shared(cx)), cx);
            editor.set_selection(Selection::cursor(caret), false, cx);
            editor
        });
        editor.focus_handle(cx).focus(window, cx);
        Self {
            editor,
            contents,
            current: None,
        }
    }

    /// The manual as the window shows it.
    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    /// The sections the list offers: each one's id and title, and where its heading starts.
    pub fn contents(&self) -> &[(&'static str, &'static str, usize)] {
        &self.contents
    }

    /// Scrolls the section with `id` to the top.
    pub fn show_section(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.contents.iter().position(|(s, _, _)| *s == id) {
            self.show(i, cx);
        }
    }

    fn show(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(&(_, _, at)) = self.contents.get(i) else {
            return;
        };
        self.current = Some(i);
        self.editor
            .update(cx, |editor, cx| editor.scroll_into_view(at, Autoscroll::Top, cx));
        cx.notify();
    }
}

impl Render for ManualView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        // The page's styles and mode as they are now: the text size, the appearance, Source Mode.
        let mode = crate::view_mode(cx);
        let page = style.markdown_editor(mode);
        self.editor
            .update(cx, |editor, cx| editor.set_view_mode(mode, page, cx));
        let width = window.viewport_size().width;
        let room = width - px(CONTENTS_WIDTH) - style.space.side * 2.;
        let column = style
            .space
            .cells(style.space.column(width).min(room))
            .max(px(0.));
        let contents = self
            .contents
            .iter()
            .enumerate()
            .map(|(i, &(_, title, _))| {
                let current = self.current == Some(i);
                div()
                    .id(("manual-section", i))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(if current { p.ink } else { p.muted })
                    .when(current, |d| d.bg(p.faint.opacity(0.22)))
                    .hover(|d| d.text_color(p.ink))
                    .child(title)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.show(i, cx)))
            });
        div()
            .id("manual")
            .key_context(CONTEXT)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .on_action(cx.listener(|_, _: &CloseManual, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .child(crate::windows::titlebar(
                &style,
                "pile Manual",
                None::<gpui_kit::Div>,
            ))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("manual-contents")
                            .flex_none()
                            .w(px(CONTENTS_WIDTH))
                            .h_full()
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .pt(style.space.top)
                            .px(style.space.chrome)
                            .text_size(style.type_.small_size)
                            .children(contents),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .justify_center()
                            .px(style.space.side)
                            .child(div().flex_none().w(column).h_full().child(self.editor.clone())),
                    ),
            )
    }
}
