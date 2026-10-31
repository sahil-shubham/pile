//! Which window a file or folder opens in (Typora's model, `PLAN-v0-core-flows.md` §3):
//!
//! - The **main window** is your pile (`~/Pile`). Anything under it opens there, in place.
//! - Anything else opens in the window whose folder holds it (the deepest one), or in a new window
//!   rooted at its folder. A folder opens as a window rooted at it, with the sidebar showing it.
//! - Something already on screen just gets its window brought forward, however it's opened: a
//!   file is shown in one window at a time, so it has one writer (`pile_core::Doc`).
//! - ⌘↩ in quick open, `gD` and ⌘⇧-click open a file in a new window on the same folder
//!   (`open_in_new_window`).
//!
//! Every window remembers its frame, sidebar and last document per folder in
//! `.pile/windows.json`, used the next time a window opens on that folder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, Bounds, Entity, EntityId, Global, PathPromptOptions,
    SharedString, WeakEntity, Window, WindowBounds, point, px, size,
};
use pile_core::PileDir;
use pile_core::pile::day_of;
use pile_core::time::now;
use serde::{Deserialize, Serialize};

use crate::pad::{Pad, Shown};
use crate::sidebar::View;

/// The pile this app instance writes to, and its open windows.
struct Windows {
    pile: PileDir,
    open: Vec<(AnyWindowHandle, WeakEntity<Pad>)>,
}
impl Global for Windows {}

pub fn pile(cx: &App) -> PileDir {
    cx.global::<Windows>().pile.clone()
}

/// The title bar of every pile window on the Mac: no system bar (pile draws its own, `titlebar`),
/// the window buttons where the page's are.
pub fn titlebar_options(title: &str, cx: &App) -> gpui_kit::TitlebarOptions {
    gpui_kit::TitlebarOptions {
        title: Some(title.to_owned().into()),
        appears_transparent: true,
        traffic_light_position: Some(crate::style::Style::get(cx).space.window_buttons),
    }
}

/// What a title bar shows in its middle.
pub enum Title {
    /// Text, cut short with an ellipsis when the window is too narrow rather than run under the
    /// buttons.
    Text(SharedString),
    /// Something laid out for the room it's given (a day page's week, which gives way to the
    /// date when it doesn't fit): clipped, never measured for an ellipsis, which would turn off
    /// the measure cache of every text in it, each frame.
    Fitted(AnyElement),
}

impl From<&'static str> for Title {
    fn from(text: &'static str) -> Title {
        Title::Text(text.into())
    }
}

impl From<SharedString> for Title {
    fn from(text: SharedString) -> Title {
        Title::Text(text)
    }
}

/// pile's own title bar, the same in every window: the title centred, `trailing` at the right
/// (a page's failed save), room for the window buttons. Dragging it moves the window;
/// double-clicking zooms, as the system title bar would.
pub fn titlebar<E: IntoElement>(
    style: &crate::style::Style,
    title: impl Into<Title>,
    trailing: impl IntoIterator<Item = E>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let middle = gpui_kit::div().id("title").min_w_0();
    let middle = match title.into() {
        Title::Text(text) => middle.truncate().child(text),
        Title::Fitted(element) => middle.overflow_hidden().whitespace_nowrap().child(element),
    };
    gpui_kit::div()
        .id("titlebar")
        .debug_selector(|| "titlebar".to_owned())
        .relative()
        .flex_none()
        .h(style.space.titlebar)
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(style.type_.small_size)
        .text_color(style.palette.muted)
        .on_mouse_down(gpui_kit::MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        })
        .child(middle)
        .child(
            gpui_kit::div()
                .absolute()
                .right(style.space.chrome)
                .children(trailing),
        )
}

/// A window and the pile view in it.
#[derive(Clone)]
pub struct PadWindow {
    pub window: AnyWindowHandle,
    pub pad: Entity<Pad>,
}

impl PadWindow {
    /// Runs `f` on the pad with its window.
    pub fn update<R>(
        &self,
        cx: &mut App,
        f: impl FnOnce(&mut Pad, &mut Window, &mut gpui_kit::Context<Pad>) -> R,
    ) -> Option<R> {
        let pad = self.pad.clone();
        self.window
            .update(cx, |_, window, cx| {
                pad.update(cx, |pad, cx| f(pad, window, cx))
            })
            .ok()
    }
}

/// Registers the pile this app instance writes to, and the settings that apply to every window.
/// The app calls this once at launch, before any window opens.
pub fn init(pile: PileDir, cx: &mut App) {
    // Paths are compared as the file system resolves them (the pile may be behind a symlink).
    // `PileDir::from_env` already resolves it; a pile handed in some other way may not be.
    let pile = pile
        .root()
        .canonicalize()
        .map_or_else(|_| pile.clone(), |root| pile.at(root));
    let settings = crate::settings::Settings::load(&pile);
    cx.set_global(crate::VimKeys(settings.editor.vim));
    cx.set_global(crate::LineNumbers(settings.editor.line_numbers));
    cx.set_global(settings.editor.image_previews);
    cx.set_global(crate::WritingModes {
        focus: settings.editor.focus,
        typewriter: settings.editor.typewriter,
    });
    crate::style::set_text_size(settings.editor.text_size, cx);
    crate::agent::init(&pile, cx);
    cx.set_global(Windows {
        pile,
        open: Vec::new(),
    });
}

/// Opens the main window on today's page.
pub fn open_main(cx: &mut App) -> PadWindow {
    let root = pile(cx).root().to_path_buf();
    open_window(root, Some(Shown::Day(day_of(&now()))), cx)
}

/// The window rooted at the pile, if it's open.
pub fn main_window(cx: &App) -> Option<PadWindow> {
    let root = pile(cx).root().to_path_buf();
    pads(cx).into_iter().find(|w| w.pad.read(cx).root() == root)
}

/// Every open window.
pub fn pads(cx: &App) -> Vec<PadWindow> {
    let live = cx.windows();
    cx.global::<Windows>()
        .open
        .iter()
        .filter(|(window, _)| live.contains(window))
        .filter_map(|(window, pad)| {
            Some(PadWindow {
                window: *window,
                pad: pad.upgrade()?,
            })
        })
        .collect()
}

/// Sets every window's title again, as it's shown now (private mode turned on or off).
pub fn retitle(cx: &mut App) {
    for w in pads(cx) {
        w.update(cx, |pad, window, cx| {
            window.set_window_title(&pad.shown_title(cx));
        });
    }
}

/// The window showing `path`, other than the one whose pad is `except`.
pub fn showing(path: &Path, except: Option<EntityId>, cx: &App) -> Option<PadWindow> {
    pads(cx)
        .into_iter()
        .filter(|w| Some(w.pad.entity_id()) != except)
        .find(|w| w.pad.read(cx).path().as_deref() == Some(path))
}

/// Brings `w` forward, with the caret on `line` (1-based) if given.
pub fn bring_forward(w: &PadWindow, line: Option<usize>, cx: &mut App) {
    w.update(cx, |pad, window, cx| {
        window.activate_window();
        if let Some(line) = line {
            pad.go_to_line(line, window, cx);
        }
    });
}

/// What keeps a file from opening as a page.
pub enum Held {
    /// Another window shows it.
    Shown(PadWindow),
    /// It's a thread note whose answer is still coming in, in a card.
    Answering,
}

/// Makes way for `path` to open as a page in pad `asking` (`None` for a new window): a card in
/// another window that has it (a thread note) closes. Says what keeps it from opening instead.
/// The asking pad's own cards are its own to let go.
pub fn make_way(path: &Path, asking: Option<EntityId>, cx: &mut App) -> Option<Held> {
    if let Some(w) = showing(path, asking, cx) {
        return Some(Held::Shown(w));
    }
    let others: Vec<PadWindow> = pads(cx)
        .into_iter()
        .filter(|w| Some(w.pad.entity_id()) != asking)
        .collect();
    if others
        .iter()
        .any(|w| w.pad.read(cx).answering_into(path, asking, cx))
    {
        return Some(Held::Answering);
    }
    for w in others {
        w.pad
            .update(cx, |pad, cx| pad.close_card_on(path, asking, cx));
    }
    None
}

/// `path` in a new window on `root` (the asking window's folder), with the caret on `line` if
/// given. A file already on screen gets its window brought forward instead.
pub fn open_in_new_window(root: PathBuf, path: PathBuf, line: Option<usize>, cx: &mut App) {
    if let Some(Held::Shown(w)) = make_way(&path, None, cx) {
        bring_forward(&w, line, cx);
        return;
    }
    let w = open_window(root, Some(Shown::File(path)), cx);
    if let Some(line) = line {
        w.update(cx, |pad, window, cx| pad.go_to_line(line, window, cx));
    }
}

/// ⌘T from anywhere, and the Dock icon when no window is open: the main window, on today.
pub fn show_today(cx: &mut App) {
    match main_window(cx) {
        Some(main) => {
            main.update(cx, |pad, window, cx| {
                window.activate_window();
                pad.go_today(window, cx);
            });
        }
        None => {
            open_main(cx);
        }
    }
}

/// Opens `path` (a file or a folder) by the rules above, with the caret on `line` (1-based) if
/// given.
pub fn open(path: &Path, line: Option<usize>, cx: &mut App) {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let pile_root = pile(cx).root().to_path_buf();
    if path.is_dir() {
        if let Some(w) = pads(cx).into_iter().find(|w| w.pad.read(cx).root() == path) {
            w.update(cx, |_, window, _| window.activate_window());
        } else if path == pile_root {
            show_today(cx);
        } else {
            open_window(path, None, cx);
        }
        return;
    }
    let windows = pads(cx);
    // Already on screen: bring it forward.
    if let Some(w) = showing(&path, None, cx) {
        bring_forward(&w, line, cx);
        return;
    }
    // The window whose folder is the closest ancestor.
    let home = windows
        .iter()
        .filter(|w| path.starts_with(w.pad.read(cx).root()))
        .max_by_key(|w| w.pad.read(cx).root().components().count())
        .cloned();
    let home = match home {
        Some(w) => Some(w),
        // In the pile with no main window yet (pile started to open this note): the main window
        // opens on the note itself, without loading today's page first; a day's page as the day,
        // as `Pad::open_here` shows it.
        None if path.starts_with(&pile_root) => {
            let shown = match pile(cx).day_of(&path) {
                Some(date) => Shown::Day(date),
                None => Shown::File(path),
            };
            let w = open_window(pile_root, Some(shown), cx);
            if let Some(line) = line {
                w.update(cx, |pad, window, cx| pad.go_to_line(line, window, cx));
            }
            return;
        }
        None => None,
    };
    match home {
        Some(w) => {
            w.update(cx, |pad, window, cx| {
                window.activate_window();
                pad.show_at(Shown::File(path.clone()), line, window, cx);
            });
        }
        None => {
            let root = path
                .parent()
                .map_or_else(|| path.clone(), Path::to_path_buf);
            let w = open_window(root, Some(Shown::File(path)), cx);
            if let Some(line) = line {
                w.update(cx, |pad, window, cx| pad.go_to_line(line, window, cx));
            }
        }
    }
}

/// ⌘O: the system's open panel (GPUI doesn't let it start in a given folder; macOS shows the last
/// one used).
pub fn prompt_open(cx: &mut App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: true,
        multiple: false,
        prompt: Some("Open".into()),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(path) = paths.into_iter().next()
        {
            cx.update(|cx| open(&path, None, cx));
        }
    })
    .detach();
}

/// A new window on `root` showing `shown` (or, for a folder window with nothing chosen, the last
/// document it showed), with its remembered frame and sidebar.
pub fn open_window(root: PathBuf, shown: Option<Shown>, cx: &mut App) -> PadWindow {
    let pile = pile(cx);
    let remembered = Remembered::load(&pile)
        .windows
        .remove(&root)
        .unwrap_or_default();
    let mut options = crate::window_options(true, cx);
    if let Some([x, y, w, h]) = remembered.bounds {
        options.window_bounds = Some(WindowBounds::Windowed(Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w), px(h)),
        }));
    }
    // A file another window shows stays there.
    let shown = shown.or_else(|| {
        remembered
            .last
            .clone()
            .filter(|p| p.is_file() && showing(p, None, cx).is_none())
            .map(Shown::File)
    });
    let is_main = root == pile.root();
    // On a phone the sidebar is a panel over the page: the page comes first.
    let sidebar = match remembered.sidebar.as_deref() {
        _ if crate::touch::enabled(cx) => None,
        Some("outline") => Some(View::Outline),
        Some("threads") => Some(View::Threads),
        Some(_) => Some(View::Files),
        None => (!is_main && shown.is_none()).then_some(View::Files),
    };
    let (window, pad) = gpui_kit::open_window(options, cx, |window, cx| {
        pile_core::perf::mark("window");
        cx.new(|cx| {
            let mut pad = Pad::new(pile, root, shown, window, cx);
            if let Some(view) = sidebar {
                let focus = pad.shown().is_none();
                pad.open_sidebar(view, focus, window, cx);
            }
            pad
        })
    })
    .expect("open a window");
    let windows = &mut cx.global_mut::<Windows>().open;
    windows.retain(|(_, pad)| pad.upgrade().is_some());
    windows.push((window, pad.downgrade()));
    PadWindow { window, pad }
}

/// What a window remembers about its folder.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WindowState {
    /// x, y, width, height of a windowed (not full-screen) frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f32; 4]>,
    /// The sidebar's view (`files` or `outline`), if it was open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Remembered {
    #[serde(default)]
    windows: BTreeMap<PathBuf, WindowState>,
}

impl Remembered {
    fn load(pile: &PileDir) -> Self {
        std::fs::read(pile.private().join("windows.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
}

/// Records what a window on `root` should come back as.
pub fn remember(pile: &PileDir, root: &Path, state: WindowState) {
    let mut all = Remembered::load(pile);
    all.windows.insert(root.to_path_buf(), state);
    if let Ok(mut json) = serde_json::to_vec_pretty(&all) {
        json.push(b'\n');
        let _ = pile_core::save::write_atomic(&pile.private().join("windows.json"), &json);
    }
}
