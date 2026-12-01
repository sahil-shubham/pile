//! The pile app: today's pile in the main window, any other file or folder in a window of its own.

pub mod agent;
pub mod backup;
pub mod code_highlight;
pub mod check;
pub mod history;
pub mod context_menu;
pub mod feedback;
pub mod highlight;
pub mod icon;
pub mod import_flow;
pub mod images;
pub mod links;
pub mod manual;
pub mod markdown;
pub mod pad;
pub mod perf;
pub mod private;
pub mod quick_open;
pub mod recovery_kit;
pub mod routes;
pub mod settings;
pub mod settings_page;
pub mod share;
pub mod share_sheet;
pub mod shortcuts;
pub mod sidebar;
pub mod snapshots_cli;
pub mod style;
pub mod sync;
pub mod sync_server;
pub mod thread;
pub mod touch;
#[cfg(target_os = "macos")]
pub mod update;
pub mod vim_config;
pub mod welcome;
pub mod windows;

use gpui_kit::base::input as editor;
use gpui_kit::{App, Global, KeyBinding, Menu, MenuItem, OsAction, WindowOptions, actions};

use crate::settings::{ImagePreviews, Settings};
use crate::style::Style;

actions!(
    pile,
    [
        Today,
        Quit,
        /// Enter in pile's own fields (Settings, the agent's setup): submit.
        NewLine,
        /// Tab in pile's own fields: the next field.
        IndentItem,
        /// Shift-Tab in pile's own fields: the field before.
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
        /// ⌘⇧S, File → Share…, the title bar's Share button: the note shown as a public web page,
        /// in Share's popover (`share_sheet`). Not on a day page.
        ShareNote,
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
        /// The link at the caret: open it here (Edit → Open Link, ⌥↩, Obsidian's key), in a new
        /// window (⌥⇧↩), or copy a web address; the right-click menu on a link has all three.
        OpenLink,
        OpenLinkInNewWindow,
        CopyLinkAddress,
        /// View → Private Mode (⌃⌘P): every word on screen made up, for showing pile (`private`).
        TogglePrivate,
        /// View → Source Mode (⌘/): every page shown as styled source, every marker visible, as
        /// pile showed pages before it hid them (PLAN-editor D18).
        ToggleSourceMode,
        /// View → Line Numbers: numbers beside the lines of code blocks, in every window,
        /// remembered in `.pile/settings.json` (PLAN-editor E6).
        ToggleLineNumbers,
        /// View → Focus Mode (F8, Typora's key): everything outside the caret's block fades, in
        /// every window, remembered in `.pile/settings.json` (PLAN-editor D25).
        ToggleFocusMode,
        /// View → Typewriter Mode (F9, Typora's key): the caret's line kept at the window's
        /// middle, in every window, remembered in `.pile/settings.json` (PLAN-editor D25).
        ToggleTypewriterMode,
        /// View → Image Previews → In Page: each image in a row under its line, in every
        /// window, remembered in `.pile/settings.json` (PLAN-editor E6).
        ImagesInPage,
        /// View → Image Previews → Under the Caret's Line: references stay text and the caret's
        /// line shows its image under it, as pile did before E6.
        ImagesUnderCaretLine,
    ]
);

/// gpui-base's key context: pile's own fields (the picker, Settings, the agent's setup).
const EDITOR: &str = "Input";
/// The page's key context: pile-editor's.
const PAGE: &str = pile_editor::keymap::CONTEXT;

/// Registers base behaviour, the style and pile's key bindings. The menu bar is separate
/// (`set_menus`): building it costs ~10 ms, so the app does it after the first frame.
pub fn init(cx: &mut App) {
    gpui_kit::base::init(cx);
    style::init(cx);
    // The page's keys: pile-editor's own (the Mac's text keys and Typora's).
    cx.bind_keys(pile_editor::keymap::key_bindings());
    // Bound after base's and pile-editor's own bindings, in their contexts, so these take
    // precedence: pile's app keys win where they clash with the editor's (Typora's ⌘0 ⌘= ⌘- for
    // headings, ⌘[ ⌘] for indenting, ⌘L to select a line, ⌘↩ for a table row).
    cx.bind_keys([
        KeyBinding::new("cmd-t", Today, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("enter", NewLine, Some(EDITOR)),
        KeyBinding::new("tab", IndentItem, Some(EDITOR)),
        KeyBinding::new("shift-tab", OutdentItem, Some(EDITOR)),
        KeyBinding::new("cmd-l", AskAbout, None),
        KeyBinding::new("cmd-l", AskAbout, Some(PAGE)),
        // In the editor too: gpui-base binds ⌘. there.
        KeyBinding::new("cmd-.", StopAnswer, None),
        KeyBinding::new("cmd-.", StopAnswer, Some(EDITOR)),
        KeyBinding::new("cmd-enter", SendQuestion, Some(PAGE)),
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
        KeyBinding::new("escape", import_flow::CloseImport, Some(import_flow::CONTEXT)),
        // Send Feedback: Esc closes it from anywhere in it; Enter in its box starts a new line.
        KeyBinding::new("escape", feedback::CloseFeedback, Some(feedback::CONTEXT)),
        KeyBinding::new("escape", feedback::CloseFeedback, Some("Feedback > Input")),
        KeyBinding::new(
            "enter",
            editor::Enter { secondary: false, shift: false },
            Some("Feedback > Input"),
        ),
        // The agent's setup, the same way: Esc from either field, back to the question.
        KeyBinding::new("escape", agent::CloseSetup, Some(agent::CONTEXT)),
        KeyBinding::new("escape", agent::CloseSetup, Some("AgentSetup > Input")),
        KeyBinding::new("escape", share_sheet::CloseShareSheet, Some(share_sheet::CONTEXT)),
        // Share's popover: ↩ does what's in focus (its main button at first), ⇥ / ⇧⇥ move along,
        // ⌘C copies the link once shared.
        KeyBinding::new("enter", share_sheet::Press, Some(share_sheet::CONTEXT)),
        KeyBinding::new("tab", share_sheet::FocusNext, Some(share_sheet::CONTEXT)),
        KeyBinding::new("shift-tab", share_sheet::FocusPrevious, Some(share_sheet::CONTEXT)),
        KeyBinding::new("cmd-c", share_sheet::CopyLink, Some(share_sheet::CONTEXT)),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-shift-l", ToggleSidebar, None),
        // Free in every keymap (gpui-base, pile-editor, the viewer, Vim, which takes no ⌘ keys);
        // pile has no Save As for it to mean.
        KeyBinding::new("cmd-shift-s", ShareNote, None),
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
        KeyBinding::new("cmd-[", GoBack, Some(PAGE)),
        KeyBinding::new("cmd-]", GoForward, None),
        KeyBinding::new("cmd-]", GoForward, Some(PAGE)),
        KeyBinding::new("cmd-n", NewNote, None),
        KeyBinding::new("cmd-n", NewNote, Some(EDITOR)),
        KeyBinding::new("cmd-shift-h", ShowHistory, None),
        KeyBinding::new("cmd-shift-h", ShowHistory, Some(EDITOR)),
        KeyBinding::new("cmd-=", TextBigger, None),
        KeyBinding::new("cmd-=", TextBigger, Some(PAGE)),
        KeyBinding::new("cmd-+", TextBigger, None),
        KeyBinding::new("cmd--", TextSmaller, None),
        KeyBinding::new("cmd--", TextSmaller, Some(PAGE)),
        KeyBinding::new("cmd-0", TextActualSize, None),
        KeyBinding::new("cmd-0", TextActualSize, Some(PAGE)),
        KeyBinding::new("ctrl-cmd-p", TogglePrivate, None),
        KeyBinding::new("cmd-/", ToggleSourceMode, None),
        KeyBinding::new("f8", ToggleFocusMode, None),
        KeyBinding::new("f9", ToggleTypewriterMode, None),
        // Home and End move the caret to the line's ends, as pile's page always has (AppKit's, and
        // pile-editor's, only scroll).
        KeyBinding::new("home", pile_editor::keymap::MoveToLeftEndOfLine, Some(PAGE)),
        KeyBinding::new("end", pile_editor::keymap::MoveToRightEndOfLine, Some(PAGE)),
        KeyBinding::new(
            "shift-home",
            pile_editor::keymap::MoveToLeftEndOfLineAndModifySelection,
            Some(PAGE),
        ),
        KeyBinding::new(
            "shift-end",
            pile_editor::keymap::MoveToRightEndOfLineAndModifySelection,
            Some(PAGE),
        ),
        // Over pile-editor's ⌥↩ (a plain line break), which it falls back to off a link.
        KeyBinding::new("alt-enter", OpenLink, Some(PAGE)),
        KeyBinding::new("alt-shift-enter", OpenLinkInNewWindow, Some(PAGE)),
    ]);
    // The image viewer's (Esc, ⌘+ ⌘− ⌘0 ⌘9, ← →), bound last: in its context they tie in depth
    // with pile's context-free ⌘= ⌘- ⌘0 (text size), and the later binding wins the tie.
    cx.bind_keys(pile_editor::viewer::key_bindings());
    quick_open::init(cx);
    pad::find::init(cx);
    sidebar::init(cx);
    manual::init(cx);
    #[cfg(target_os = "macos")]
    update::init(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ToggleVim, cx| toggle_vim(cx));
    cx.on_action(|_: &ChooseBackupFolder, cx| backup::choose_folder(cx));
    cx.on_action(|_: &BackUpNow, cx| backup::back_up_now(cx));
    cx.on_action(|_: &import_flow::ImportFromObsidian, cx| import_flow::open(cx));
    cx.on_action(|_: &settings_page::OpenSettings, cx| settings_page::open(cx));
    // The page's text size is the app's, not a window's: these work in any window.
    cx.on_action(|_: &TextBigger, cx| resize_text(Some(true), cx));
    cx.on_action(|_: &TextSmaller, cx| resize_text(Some(false), cx));
    cx.on_action(|_: &TextActualSize, cx| resize_text(None, cx));
    cx.on_action(|_: &ShowShortcuts, cx| shortcuts::open(cx));
    cx.on_action(|_: &feedback::SendFeedback, cx| feedback::open(cx));
    cx.on_action(|_: &TogglePrivate, cx| private::toggle(cx));
    cx.on_action(|_: &ToggleSourceMode, cx| toggle_source_mode(cx));
    cx.on_action(|_: &ToggleLineNumbers, cx| toggle_line_numbers(cx));
    cx.on_action(|_: &ToggleFocusMode, cx| toggle_writing_mode(WritingMode::Focus, cx));
    cx.on_action(|_: &ToggleTypewriterMode, cx| toggle_writing_mode(WritingMode::Typewriter, cx));
    cx.on_action(|_: &ImagesInPage, cx| set_image_previews(ImagePreviews::InPage, cx));
    cx.on_action(|_: &ImagesUnderCaretLine, cx| {
        set_image_previews(ImagePreviews::UnderCaretLine, cx)
    });
    cx.on_action(|_: &ShareNote, cx| share_note(cx));
}

/// File → Share…: Share's popover for the note in the window in front (`Pad::share_note`).
/// App-wide rather than on each pad's root, which would register it again every frame.
fn share_note(cx: &mut App) {
    // The window in front, as `toggle_writing_mode` finds it.
    let active = cx.active_window();
    let pads = windows::pads(cx);
    let front = pads
        .iter()
        .find(|w| Some(w.window) == active)
        .or_else(|| pads.first());
    // Deferred: the action may be dispatched inside that window's own update, which holds it.
    if let Some(front) = front.cloned() {
        cx.defer(move |cx| {
            front.update(cx, |pad, window, cx| pad.share_note(window, cx));
        });
    }
}

/// Whether pages show as styled source (View → Source Mode), in every window.
pub struct SourceMode(pub bool);
impl Global for SourceMode {}

/// How pages are shown: the page, or source (`ToggleSourceMode`).
pub fn view_mode(cx: &App) -> pile_markdown::ViewMode {
    if cx.try_global::<SourceMode>().is_some_and(|mode| mode.0) {
        pile_markdown::ViewMode::Source
    } else {
        pile_markdown::ViewMode::Page
    }
}

fn toggle_source_mode(cx: &mut App) {
    let on = view_mode(cx) == pile_markdown::ViewMode::Page;
    cx.set_global(SourceMode(on));
    set_menus(cx);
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

/// Whether code blocks number their lines (`editor.line_numbers` in `.pile/settings.json`), in
/// every window.
pub struct LineNumbers(pub bool);
impl Global for LineNumbers {}

pub fn line_numbers(cx: &App) -> bool {
    cx.try_global::<LineNumbers>().is_some_and(|numbers| numbers.0)
}

pub(crate) fn toggle_line_numbers(cx: &mut App) {
    let on = !line_numbers(cx);
    cx.set_global(LineNumbers(on));
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.editor.line_numbers = on;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
    set_menus(cx);
}

/// Where images show (`editor.image_previews` in `.pile/settings.json`), in every window.
impl Global for ImagePreviews {}

pub fn image_previews(cx: &App) -> ImagePreviews {
    cx.try_global::<ImagePreviews>().copied().unwrap_or_default()
}

/// View → Image Previews: images in the page or under the caret's line, in every window,
/// remembered. Each page keeps its caret's line where it is on screen.
pub(crate) fn set_image_previews(to: ImagePreviews, cx: &mut App) {
    if image_previews(cx) == to {
        return;
    }
    cx.set_global(to);
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.editor.image_previews = to;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
    set_menus(cx);
}

/// Focus and typewriter modes (`editor.focus`, `editor.typewriter` in `.pile/settings.json`), in
/// every window. Thread notes never take them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WritingModes {
    pub focus: bool,
    pub typewriter: bool,
}
impl Global for WritingModes {}

pub fn writing_modes(cx: &App) -> WritingModes {
    cx.try_global::<WritingModes>().copied().unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WritingMode {
    Focus,
    Typewriter,
}

/// Turns `mode` on or off in every window and remembers it. The first time it's turned on, the
/// window in front says what it does (row 123: Typora's users took the modes for bugs, and
/// Typora added a banner).
fn toggle_writing_mode(mode: WritingMode, cx: &mut App) {
    let mut modes = writing_modes(cx);
    let on = match mode {
        WritingMode::Focus => {
            modes.focus = !modes.focus;
            modes.focus
        }
        WritingMode::Typewriter => {
            modes.typewriter = !modes.typewriter;
            modes.typewriter
        }
    };
    cx.set_global(modes);
    let pile = windows::pile(cx);
    let mut settings = Settings::load(&pile);
    settings.editor.focus = modes.focus;
    settings.editor.typewriter = modes.typewriter;
    let explained = match mode {
        WritingMode::Focus => &mut settings.editor.focus_explained,
        WritingMode::Typewriter => &mut settings.editor.typewriter_explained,
    };
    let explain = on && !*explained;
    *explained |= on;
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
    set_menus(cx);
    if explain {
        let text = match mode {
            WritingMode::Focus => {
                "Focus Mode: all but the paragraph you're in fades; scrolling shows it all. F8 turns it off."
            }
            WritingMode::Typewriter => {
                "Typewriter Mode: the line you write on stays in the middle. F9 turns it off."
            }
        };
        welcome::say_in_front(text, cx);
    }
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
    let source = view_mode(cx) == pile_markdown::ViewMode::Source;
    let numbers = line_numbers(cx);
    let menus = menus(vim, private, source, numbers, writing_modes(cx), image_previews(cx));
    // pile → Restart to Update, once a newer pile is found (`update`).
    #[cfg(target_os = "macos")]
    let menus = update::with_found(menus, cx);
    cx.set_menus(menus);
}

/// The menus, with Vim Keys ticked when `vim`, Private Mode when `private`, Source Mode when
/// `source`, Line Numbers when `numbers`, Focus and Typewriter Mode as `modes` says and where
/// images show as `images` says. Help → Keyboard Shortcuts lists the same items with their keys
/// (`shortcuts`).
pub fn menus(
    vim: bool,
    private: bool,
    source: bool,
    numbers: bool,
    modes: WritingModes,
    images: ImagePreviews,
) -> Vec<Menu> {
    vec![
        Menu::new("pile").items([
            #[cfg(target_os = "macos")]
            MenuItem::action("About pile", update::AboutPile),
            #[cfg(target_os = "macos")]
            MenuItem::action("Check for Updates…", update::CheckForUpdates),
            #[cfg(target_os = "macos")]
            MenuItem::separator(),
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
            MenuItem::action("Share…", ShareNote),
            MenuItem::separator(),
            MenuItem::action("Import from Obsidian…", import_flow::ImportFromObsidian),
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
            // The Mac's Edit → Find (`e7/modes-find.md` §3.8), so Help → Keyboard Shortcuts lists its keys.
            MenuItem::submenu(Menu::new("Find").items([
                MenuItem::action("Find…", pad::find::Find),
                MenuItem::action("Find and Replace…", pad::find::FindAndReplace),
                MenuItem::action("Find Next", pad::find::FindNext),
                MenuItem::action("Find Previous", pad::find::FindPrevious),
                MenuItem::action("Use Selection for Find", pad::find::UseSelectionForFind),
            ])),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("Highlight").items(highlight_items())),
            MenuItem::separator(),
            // Obsidian's ⌥↩, so a link is followed from the keys without Vim's `gd`; off a link
            // ⌥↩ is still the Mac's plain line break.
            MenuItem::action("Open Link", OpenLink),
            MenuItem::action("Open Link in New Window", OpenLinkInNewWindow),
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
            MenuItem::action("Source Mode", ToggleSourceMode).checked(source),
            MenuItem::action("Focus Mode", ToggleFocusMode).checked(modes.focus),
            MenuItem::action("Typewriter Mode", ToggleTypewriterMode).checked(modes.typewriter),
            MenuItem::action("Line Numbers", ToggleLineNumbers).checked(numbers),
            MenuItem::submenu(Menu::new("Image Previews").items([
                MenuItem::action("In Page", ImagesInPage)
                    .checked(images == ImagePreviews::InPage),
                MenuItem::action("Under the Caret's Line", ImagesUnderCaretLine)
                    .checked(images == ImagePreviews::UnderCaretLine),
            ])),
            MenuItem::action("Private Mode", TogglePrivate).checked(private),
        ]),
        Menu::new("Help").items([
            MenuItem::action("pile Manual", manual::ShowManual),
            MenuItem::action("Keyboard Shortcuts", ShowShortcuts),
            MenuItem::separator(),
            MenuItem::action("Send Feedback…", feedback::SendFeedback),
        ]),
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

/// The main window, with pile's title bar (`windows::window_options`).
pub fn window_options(focus: bool, cx: &App) -> WindowOptions {
    WindowOptions {
        focus,
        ..windows::window_options("pile", 900., 820., cx)
    }
}
