//! The writer's own Vim config for every window's Vim keys (`pile_vim::config`): the Insert-mode
//! sequences that leave Insert mode (`inoremap jk <Esc>`) and their `timeoutlen`, and whether a
//! search's matches highlight (`hlsearch`, `incsearch`; both on when nothing says), read from
//! Vim's, Neovim's, IdeaVim's, Obsidian's, VS Code's and Zed's files. Read when Vim keys turn on
//! (or at launch, if they're on), and again when one of those files changes, appears or goes. pile
//! has no setting of its own for it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use gpui_kit::{App, AppContext as _, Global};
use pile_vim::Vim;
use pile_vim::config::{Config, Places};

/// How often the files are looked at while Vim keys are on: a `stat` of each, off the main thread.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// The config every page's Vim follows.
#[derive(Clone, Default)]
pub struct VimConfig(pub Arc<Config>);
impl Global for VimConfig {}

/// Where config is read from, and how its files looked when it was read.
struct Watch {
    places: Places,
    /// The files that could hold config and the files read, each as `stamp` saw it.
    seen: Vec<(PathBuf, Stamp)>,
    /// Whether the files are being looked at (only while Vim keys are on).
    polling: bool,
}
impl Global for Watch {}

/// A file's modification time and length, or nothing for a file that isn't there.
type Stamp = Option<(SystemTime, u64)>;

/// A Vim for a page, following the writer's config.
pub fn new_vim(cx: &App) -> Vim {
    let mut vim = Vim::new();
    if let Some(config) = cx.try_global::<VimConfig>() {
        vim.set_config(&config.0);
    }
    vim
}

/// The config pages follow now.
pub fn config(cx: &App) -> Arc<Config> {
    cx.try_global::<VimConfig>().map(|c| c.0.clone()).unwrap_or_default()
}

/// Reads config from `places` whenever Vim keys turn on, and again whenever its files change while
/// they're on. The app calls this once at launch, after `windows::init`.
pub fn start(places: Places, cx: &mut App) {
    cx.set_global(Watch { places, seen: Vec::new(), polling: false });
    cx.observe_global::<crate::VimKeys>(|cx| {
        if crate::vim_keys(cx) {
            reload(cx);
            poll(cx);
        }
    })
    .detach();
    if crate::vim_keys(cx) {
        reload(cx);
        poll(cx);
    }
}

/// Looks at the files every `CHECK_EVERY` until Vim keys turn off, and reads them again when one
/// changed, appeared or went.
fn poll(cx: &mut App) {
    if !cx.has_global::<Watch>() || cx.global::<Watch>().polling {
        return;
    }
    cx.global_mut::<Watch>().polling = true;
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(CHECK_EVERY).await;
            let seen = cx.update(|cx| {
                let on = crate::vim_keys(cx);
                let watch = cx.global_mut::<Watch>();
                watch.polling = on;
                on.then(|| watch.seen.clone())
            });
            let Some(seen) = seen else {
                break;
            };
            let changed = cx
                .background_executor()
                .spawn(async move { seen.iter().any(|(path, was)| stamp(path) != *was) })
                .await;
            if changed {
                cx.update(reload);
            }
        }
    })
    .detach();
}

/// Reads the config again, off the main thread, and hands it to every page.
fn reload(cx: &mut App) {
    let Some(places) = cx.try_global::<Watch>().map(|w| w.places.clone()) else {
        return;
    };
    let read = cx.background_spawn(async move {
        let config = Config::load(&places);
        let mut paths = places.candidates();
        paths.extend(config.files.iter().cloned());
        let seen = paths.into_iter().map(|path| {
            let stamp = stamp(&path);
            (path, stamp)
        });
        (config, seen.collect())
    });
    cx.spawn(async move |cx| {
        let (read, seen) = read.await;
        cx.update(|cx| {
            if cx.has_global::<Watch>() {
                cx.global_mut::<Watch>().seen = seen;
            }
            if *config(cx) != read {
                cx.set_global(VimConfig(Arc::new(read)));
            }
        });
    })
    .detach();
}

fn stamp(path: &std::path::Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len()))
}
