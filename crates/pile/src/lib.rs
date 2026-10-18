//! The pile app: today's pile in the main window, any other file or folder in a window of its own.

pub mod agent;
pub mod backup;
pub mod history;
pub mod images;
pub mod links;
pub mod markdown;
pub mod pad;
pub mod perf;
pub mod quick_open;
pub mod routes;
pub mod settings;
pub mod settings_page;
pub mod sidebar;
pub mod snapshots_cli;
pub mod style;
pub mod sync;
pub mod thread;
pub mod touch;
pub mod vim;
pub mod windows;

use gpui_kit::{
    App, Global, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds, WindowOptions, actions,
    px, size,
};

use crate::settings::Settings;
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
        /// ⌘L (Vim: Space a): a thread about the selection, or the caret's spot, in a card.
        AskAbout,
        /// ⌘↩ in a thread note: send it.
        SendQuestion,
        /// ⌘.: stop the answer.
        StopAnswer,
        /// ⌘P (Vim: Space Space): open a file in this window's folder.
        QuickOpenFile,
        /// ⌘⇧F (Vim: Space /): search the text of every file in this window's folder.
        SearchText,
        /// ⌘O: the system's open panel.
        OpenFile,
        /// ⌘W.
        CloseWindow,
        /// ⌘[ / ⌘]: back and forward through what this window showed.
        GoBack,
        GoForward,
        /// ⌥⌘[ / ⌥⌘]: the previous or next day that has a page.
        PreviousDay,
        NextDay,
        /// ⌘⇧L: show or hide the sidebar.
        ToggleSidebar,
        /// ⌃⌘1 / ⌃⌘2 / ⌃⌘3: the sidebar's files, outline or threads.
        ShowFiles,
        ShowOutline,
        ShowThreads,
        /// pile → Vim Keys: turn Vim keys in the page on or off, in every window.
        ToggleVim,
        /// pile → Backup Folder…: choose where snapshots of the pile go.
        ChooseBackupFolder,
        /// pile → Back Up Now: a snapshot now, if a backup folder is set.
        BackUpNow,
    ]
);

/// The editor's key context in gpui-base.
const EDITOR: &str = "Input";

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
        // In the editor too: gpui-base binds ⌘. there.
        KeyBinding::new("cmd-.", StopAnswer, None),
        KeyBinding::new("cmd-.", StopAnswer, Some(EDITOR)),
        KeyBinding::new("cmd-enter", SendQuestion, Some(EDITOR)),
        KeyBinding::new("cmd-o", OpenFile, None),
        KeyBinding::new("cmd-,", settings_page::OpenSettings, None),
        KeyBinding::new("cmd-,", settings_page::OpenSettings, Some(EDITOR)),
        KeyBinding::new(
            "escape",
            settings_page::CloseSettings,
            Some(settings_page::CONTEXT),
        ),
        // Over the field's own Esc: in Settings, Esc closes it from anywhere.
        KeyBinding::new(
            "escape",
            settings_page::CloseSettings,
            Some("Settings > Input"),
        ),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-shift-l", ToggleSidebar, None),
        KeyBinding::new("ctrl-cmd-1", ShowFiles, None),
        KeyBinding::new("ctrl-cmd-2", ShowOutline, None),
        KeyBinding::new("ctrl-cmd-3", ShowThreads, None),
        KeyBinding::new("alt-cmd-[", PreviousDay, None),
        KeyBinding::new("alt-cmd-]", NextDay, None),
        // Also in the editor, so these win over anything gpui-base binds to the same keys there.
        KeyBinding::new("cmd-p", QuickOpenFile, None),
        KeyBinding::new("cmd-p", QuickOpenFile, Some(EDITOR)),
        KeyBinding::new("cmd-shift-f", SearchText, None),
        KeyBinding::new("cmd-shift-f", SearchText, Some(EDITOR)),
        KeyBinding::new("cmd-[", GoBack, None),
        KeyBinding::new("cmd-[", GoBack, Some(EDITOR)),
        KeyBinding::new("cmd-]", GoForward, None),
        KeyBinding::new("cmd-]", GoForward, Some(EDITOR)),
    ]);
    quick_open::init(cx);
    sidebar::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ToggleVim, cx| toggle_vim(cx));
    cx.on_action(|_: &ChooseBackupFolder, cx| backup::choose_folder(cx));
    cx.on_action(|_: &BackUpNow, cx| backup::back_up_now(cx));
    cx.on_action(|_: &settings_page::OpenSettings, cx| settings_page::open(cx));
}

/// Whether the page takes Vim keys (`editor.vim` in `.pile/settings.json`), for every window.
pub struct VimKeys(pub bool);
impl Global for VimKeys {}

pub fn vim_keys(cx: &App) -> bool {
    cx.try_global::<VimKeys>().is_some_and(|keys| keys.0)
}

pub(crate) fn toggle_vim(cx: &mut App) {
    let on = !vim_keys(cx);
    cx.set_global(VimKeys(on));
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.editor.vim = on;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
    set_menus(cx);
}

/// The app menu in the macOS menu bar.
pub fn set_menus(cx: &mut App) {
    let vim = vim_keys(cx);
    cx.set_menus([Menu::new("pile").items([
        MenuItem::action("Settings…", settings_page::OpenSettings),
        MenuItem::separator(),
        MenuItem::action("Vim Keys", ToggleVim).checked(vim),
        MenuItem::separator(),
        MenuItem::action("Backup Folder…", ChooseBackupFolder),
        MenuItem::action("Back Up Now", BackUpNow),
        MenuItem::separator(),
        MenuItem::action("Quit pile", Quit),
    ])]);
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
