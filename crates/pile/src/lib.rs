//! The pile app: one window showing today's pile.

pub mod history;
pub mod pad;
pub mod perf;
pub mod style;

use gpui_kit::{App, KeyBinding, Menu, MenuItem, actions};

actions!(pile, [Today, Quit]);

/// Registers base behaviour, the style, pile's key bindings and the app menu.
pub fn init(cx: &mut App) {
    gpui_kit::base::init(cx);
    style::init(cx);
    cx.bind_keys([
        KeyBinding::new("cmd-t", Today, None),
        KeyBinding::new("cmd-q", Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([Menu::new("pile").items([MenuItem::action("Quit pile", Quit)])]);
}
