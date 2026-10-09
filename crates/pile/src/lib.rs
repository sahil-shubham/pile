//! The pile app: one window showing today's pile.

pub mod history;
pub mod markdown;
pub mod pad;
pub mod perf;
pub mod style;

use gpui_kit::{
    App, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions, px,
    size,
};

use crate::style::Style;

actions!(
    pile,
    [
        Today,
        Quit,
        /// Enter: continues a list or quote, ends it on an empty item.
        NewLine,
        /// Tab on a list item: nest it one level.
        IndentItem,
        /// Shift-Tab on a list item: un-nest it.
        OutdentItem,
        /// ⌘↩: tick or untick the task on this line, or make it one.
        ToggleTask,
        Bold,
        Italic,
    ]
);

/// The editor's key context in gpui-base.
const EDITOR: &str = "Input";

/// Registers base behaviour, the style, pile's key bindings and the app menu.
pub fn init(cx: &mut App) {
    gpui_kit::base::init(cx);
    style::init(cx);
    // Bound after base's own bindings, in the editor's context, so these take precedence.
    cx.bind_keys([
        KeyBinding::new("cmd-t", Today, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("enter", NewLine, Some(EDITOR)),
        KeyBinding::new("tab", IndentItem, Some(EDITOR)),
        KeyBinding::new("shift-tab", OutdentItem, Some(EDITOR)),
        KeyBinding::new("cmd-enter", ToggleTask, Some(EDITOR)),
        KeyBinding::new("cmd-b", Bold, Some(EDITOR)),
        KeyBinding::new("cmd-i", Italic, Some(EDITOR)),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([Menu::new("pile").items([MenuItem::action("Quit pile", Quit)])]);
}

/// The main window: no system title bar; pile draws its own and keeps the window buttons.
pub fn window_options(focus: bool, cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(900.), px(820.)), cx)),
        titlebar: Some(TitlebarOptions {
            title: Some("pile".into()),
            appears_transparent: true,
            traffic_light_position: Some(Style::get(cx).space.window_buttons),
        }),
        focus,
        ..Default::default()
    }
}
