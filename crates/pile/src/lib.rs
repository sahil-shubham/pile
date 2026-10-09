//! The pile app: one window showing today's pile.

pub mod ask;
pub mod history;
pub mod markdown;
pub mod pad;
pub mod quick_open;
pub mod sidebar;
pub mod perf;
pub mod settings;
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
        /// ⌘L: a new thread about the selection, or the page.
        AskAbout,
        /// ⌥⌘L: add the selection to the current thread.
        AddToThread,
        /// ⌘J: show or hide the thread panel.
        TogglePanel,
        /// ⌘↩ in the composer.
        SendQuestion,
        /// ⌘.: stop the answer.
        StopAnswer,
        /// Esc in the panel: back to the page.
        BackToPage,
        /// ⌘⇧C: copy the last answer as markdown.
        CopyAnswer,
    ]
);

/// The editor's key context in gpui-base.
const EDITOR: &str = "Input";
/// A text field inside the Ask panel.
const ASK_INPUT: &str = "AskPanel > Input";

/// Registers base behaviour, the style and pile's key bindings. The menu bar is separate
/// (`set_menus`): building it costs ~10 ms, so the app does it after the first frame.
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
        KeyBinding::new("cmd-l", AskAbout, None),
        KeyBinding::new("alt-cmd-l", AddToThread, None),
        KeyBinding::new("cmd-j", TogglePanel, None),
        KeyBinding::new("cmd-shift-c", CopyAnswer, None),
        // In the editor too: gpui-base binds ⌘. there.
        KeyBinding::new("cmd-.", StopAnswer, None),
        KeyBinding::new("cmd-.", StopAnswer, Some(EDITOR)),
        KeyBinding::new("cmd-enter", SendQuestion, Some(ASK_INPUT)),
        KeyBinding::new("escape", BackToPage, Some(ASK_INPUT)),
    ]);
    quick_open::init(cx);
    sidebar::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// The app menu in the macOS menu bar.
pub fn set_menus(cx: &mut App) {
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
