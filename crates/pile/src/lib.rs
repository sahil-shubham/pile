//! The pile app: today's pile in the main window, any other file or folder in a window of its own.

pub mod agent;
pub mod backup;
pub mod history;
pub mod context_menu;
pub mod highlight;
pub mod images;
pub mod links;
pub mod markdown;
pub mod pad;
pub mod perf;
pub mod private;
pub mod quick_open;
pub mod routes;
pub mod settings;
pub mod settings_page;
pub mod shortcuts;
pub mod sidebar;
pub mod snapshots_cli;
pub mod style;
pub mod sync;
pub mod thread;
pub mod touch;
pub mod vim;
pub mod windows;

use gpui_kit::base::input as editor;
use gpui_kit::{
    App, Global, KeyBinding, Menu, MenuItem, OsAction, TitlebarOptions, WindowBounds,
    WindowOptions, actions, px, size,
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
        /// ⌘N (Vim: Space n): a new note, named as you make it.
        NewNote,
        /// File → Rename…: the page shown, under a new name; its history goes with it.
        RenameNote,
        /// File → Move to Trash: the page shown, into the Trash.
        MoveToTrash,
        /// ⌘⇧H (Vim: Space h): the page shown as it was at any moment; restore any of them.
        ShowHistory,
        /// ⌘= / ⌘- / ⌘0: the page's type bigger, smaller, back to its size.
        TextBigger,
        TextSmaller,
        TextActualSize,
        /// Help → Keyboard Shortcuts.
        ShowShortcuts,
        /// Edit → Highlight (and the right-click menu): the selection, or the highlight the caret
        /// is in, in a colour (`highlight`).
        HighlightYellow,
        HighlightGreen,
        HighlightBlue,
        HighlightPink,
        HighlightPurple,
        /// The highlight the selection or caret is in, taken away.
        RemoveHighlight,
        /// The right-click menu on a link: open it here, in a new window, or copy a web address.
        OpenLink,
        OpenLinkInNewWindow,
        CopyLinkAddress,
        /// View → Private Mode (⌃⌘P): every word on screen made up, for showing pile (`private`).
        TogglePrivate,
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
        KeyBinding::new(
            "escape",
            shortcuts::CloseShortcuts,
            Some(shortcuts::CONTEXT),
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
        KeyBinding::new("cmd-n", NewNote, None),
        KeyBinding::new("cmd-n", NewNote, Some(EDITOR)),
        KeyBinding::new("cmd-shift-h", ShowHistory, None),
        KeyBinding::new("cmd-shift-h", ShowHistory, Some(EDITOR)),
        KeyBinding::new("cmd-=", TextBigger, None),
        KeyBinding::new("cmd-+", TextBigger, None),
        KeyBinding::new("cmd--", TextSmaller, None),
        KeyBinding::new("cmd-0", TextActualSize, None),
        KeyBinding::new("ctrl-cmd-p", TogglePrivate, None),
    ]);
    quick_open::init(cx);
    sidebar::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ToggleVim, cx| toggle_vim(cx));
    cx.on_action(|_: &ChooseBackupFolder, cx| backup::choose_folder(cx));
    cx.on_action(|_: &BackUpNow, cx| backup::back_up_now(cx));
    cx.on_action(|_: &settings_page::OpenSettings, cx| settings_page::open(cx));
    // The page's text size is the app's, not a window's: these work in any window.
    cx.on_action(|_: &TextBigger, cx| resize_text(Some(true), cx));
    cx.on_action(|_: &TextSmaller, cx| resize_text(Some(false), cx));
    cx.on_action(|_: &TextActualSize, cx| resize_text(None, cx));
    cx.on_action(|_: &ShowShortcuts, cx| shortcuts::open(cx));
    cx.on_action(|_: &TogglePrivate, cx| private::toggle(cx));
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

/// View → Bigger (`Some(true)`), Smaller (`Some(false)`), Actual Size (`None`): the page's text
/// size, in every window, remembered in `.pile/settings.json`. Past either end of the steps
/// (`style::TEXT_SIZES`) nothing happens.
fn resize_text(bigger: Option<bool>, cx: &mut App) {
    let size = f32::from(Style::get(cx).type_.body_size);
    let to = match bigger {
        Some(bigger) => style::step_text_size(size, bigger),
        None => Some(style::ACTUAL_TEXT_SIZE),
    };
    let Some(to) = to else {
        return;
    };
    if !style::set_text_size(to, cx) {
        return;
    }
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.editor.text_size = to;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
}

/// The menu bar. GPUI shows each item's key from the keymap, and dispatches it as if pressed:
/// to the focused element of the window in front (the page's editor, then the page), or to the
/// app when no window handles it.
pub fn set_menus(cx: &mut App) {
    let vim = vim_keys(cx);
    let private = private::is_on(cx);
    cx.set_menus(menus(vim, private));
}

/// The menus, with Vim Keys ticked when `vim` and Private Mode when `private`. Help → Keyboard
/// Shortcuts lists the same items with their keys (`shortcuts`).
pub fn menus(vim: bool, private: bool) -> Vec<Menu> {
    vec![
        Menu::new("pile").items([
            MenuItem::action("Settings…", settings_page::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Vim Keys", ToggleVim).checked(vim),
            MenuItem::separator(),
            MenuItem::action("Backup Folder…", ChooseBackupFolder),
            MenuItem::action("Back Up Now", BackUpNow),
            MenuItem::separator(),
            MenuItem::action("Quit pile", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Note", NewNote),
            MenuItem::action("Open…", OpenFile),
            MenuItem::action("Rename…", RenameNote),
            MenuItem::separator(),
            MenuItem::action("Move to Trash", MoveToTrash),
            MenuItem::separator(),
            MenuItem::action("Close Window", CloseWindow),
        ]),
        // The system's own items, so macOS treats them as the standard ones; they reach the
        // editor in front like their keys do.
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", editor::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", editor::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", editor::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", editor::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", editor::Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::os_action("Select All", editor::SelectAll, OsAction::SelectAll),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Highlight").items(highlight_items())),
        ]),
        Menu::new("Go").items([
            MenuItem::action("Open a File…", QuickOpenFile),
            MenuItem::action("Search Text…", SearchText),
            MenuItem::separator(),
            MenuItem::action("Today", Today),
            MenuItem::action("Back", GoBack),
            MenuItem::action("Forward", GoForward),
            MenuItem::action("Previous Day", PreviousDay),
            MenuItem::action("Next Day", NextDay),
            MenuItem::separator(),
            MenuItem::action("Page History…", ShowHistory),
            MenuItem::action("Ask About Selection", AskAbout),
        ]),
        Menu::new("View").items([
            MenuItem::action("Sidebar", ToggleSidebar),
            MenuItem::action("Files", ShowFiles),
            MenuItem::action("Outline", ShowOutline),
            MenuItem::action("Threads", ShowThreads),
            MenuItem::separator(),
            MenuItem::action("Bigger", TextBigger),
            MenuItem::action("Smaller", TextSmaller),
            MenuItem::action("Actual Size", TextActualSize),
            MenuItem::separator(),
            MenuItem::action("Private Mode", TogglePrivate).checked(private),
        ]),
        Menu::new("Help").items([MenuItem::action("Keyboard Shortcuts", ShowShortcuts)]),
    ]
}

/// The Highlight submenu: a colour each (the default first), then taking it away.
pub fn highlight_items() -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = highlight::Colour::OFFERED
        .into_iter()
        .map(|colour| MenuItem::Action {
            name: colour.name().into(),
            action: highlight_action(colour),
            os_action: None,
            checked: false,
            disabled: false,
        })
        .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action("Remove Highlight", RemoveHighlight));
    items
}

/// The action that highlights in `colour`.
pub fn highlight_action(colour: highlight::Colour) -> Box<dyn gpui_kit::Action> {
    use highlight::Colour;
    match colour {
        Colour::Green => Box::new(HighlightGreen),
        Colour::Blue => Box::new(HighlightBlue),
        Colour::Pink => Box::new(HighlightPink),
        Colour::Purple => Box::new(HighlightPurple),
        _ => Box::new(HighlightYellow),
    }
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
