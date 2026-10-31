//! What someone new meets first (`docs/research/onboarding.md` §7): a welcome on a new pile's
//! first page, a quiet hint on an empty day page, and the first-time notes that name a mode or a
//! mark the first time it shows. Each is drawn, never written into a page, and each stops for good:
//! the welcome once anything has been written in the pile, the hint once each key it names has
//! been used, a note once it has been said.
//!
//! Where the pile goes on a first launch: `~/Pile`, without asking (`PileDir::from_env`; a
//! scratch pile with `PILE_DIR`). The welcome and the hint name the folder, with Show in Finder.

use std::path::Path;

use gpui_kit::prelude::*;
use gpui_kit::{Action, App, ClickEvent, Global, Hsla, SharedString, div, px};
use pile_core::PileDir;

use crate::settings::Settings;
use crate::settings_page::{text_button, tilde, toggle};
use crate::style::Style;
use crate::touch;

/// What's drawn under the first line of today's empty page in the main window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intro {
    /// A new pile, nothing written in it yet: what pile is, where its pages are, the keys to get
    /// around, Vim, importing, the recovery kit once it syncs.
    Welcome,
    /// Today's page, empty: where it's saved and the keys not used yet.
    EmptyDay,
}

/// The keys the empty-day hint names. Each drops out of it once used; the hint goes with the last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// ⌘P (the phone: pulling the page down).
    Open,
    /// ⇧⌘L (the phone: the swipe in from the left edge).
    Sidebar,
    /// ⌘L. Not on the phone's hint.
    Ask,
}

impl Key {
    const ALL: [Key; 3] = [Key::Open, Key::Sidebar, Key::Ask];

    /// Its name in `.pile/settings.json` (`editor.hint_keys_used`).
    fn name(self) -> &'static str {
        match self {
            Key::Open => "open",
            Key::Sidebar => "sidebar",
            Key::Ask => "ask",
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }

    /// Whether the hint names it here: the phone has no ⌘L to name.
    fn named(self, phone: bool) -> bool {
        !(phone && self == Key::Ask)
    }
}

/// What this launch knows of the first-run notes, read from the pile's settings once.
#[derive(Clone, Copy, Debug, Default)]
struct FirstRun {
    /// A new pile nothing has been written in: today's page shows the welcome.
    welcome: bool,
    /// `Key::bit`s of the hint's keys used.
    used: u8,
    line_age_explained: bool,
    private_explained: bool,
}
impl Global for FirstRun {}

/// Reads what's been seen from `settings`, and whether `pile` is new (`is_new`). Measured
/// launches (`PILE_BENCH`) show none of it, as a pile in daily use doesn't.
pub fn init(pile: &PileDir, settings: &Settings, cx: &mut App) {
    let bench = crate::perf::bench_mode();
    let seen = &settings.editor;
    let used = Key::ALL
        .into_iter()
        .filter(|k| seen.hint_keys_used.iter().any(|n| n == k.name()))
        .fold(0, |bits, k| bits | k.bit());
    cx.set_global(FirstRun {
        welcome: !bench && !seen.welcomed && is_new(pile.root()),
        used: if bench { u8::MAX } else { used },
        line_age_explained: bench || seen.line_age_explained,
        private_explained: seen.private_explained,
    });
}

/// Whether nothing has been written in the folder at `root`: no file outside its hidden folders
/// (`.pile/`, `.obsidian/`, …) has anything in it. What `PileDir::ensure` makes (`days/`, `agent/`,
/// `.pile/`) is folders only. Stops at the first file with something in it.
pub fn is_new(root: &Path) -> bool {
    fn written(dir: &Path) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        entries.filter_map(Result::ok).any(|entry| {
            if entry.file_name().to_string_lossy().starts_with('.') {
                return false;
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => written(&entry.path()),
                Ok(_) => entry.metadata().is_ok_and(|m| m.len() > 0),
                Err(_) => false,
            }
        })
    }
    !written(root)
}

fn state(cx: &App) -> FirstRun {
    cx.try_global::<FirstRun>().copied().unwrap_or(FirstRun {
        used: u8::MAX,
        line_age_explained: true,
        private_explained: true,
        ..FirstRun::default()
    })
}

/// Whether anything written now ends the welcome (`wrote`).
pub fn welcome_due(cx: &App) -> bool {
    state(cx).welcome
}

/// What today's page shows while it's empty, in the main window.
pub fn intro(cx: &App) -> Option<Intro> {
    let first = state(cx);
    let phone = touch::enabled(cx);
    if first.welcome {
        Some(Intro::Welcome)
    } else if Key::ALL.into_iter().any(|k| k.named(phone) && first.used & k.bit() == 0) {
        Some(Intro::EmptyDay)
    } else {
        None
    }
}

/// Something was written in the pile: the welcome is over, for good.
pub fn wrote(cx: &mut App) {
    let mut first = state(cx);
    if !first.welcome {
        return;
    }
    first.welcome = false;
    cx.set_global(first);
    remember(cx, |seen| seen.welcomed = true);
}

/// One of the hint's keys was used (or what the phone has instead).
pub fn used(key: Key, cx: &mut App) {
    let mut first = state(cx);
    if first.used & key.bit() != 0 {
        return;
    }
    first.used |= key.bit();
    cx.set_global(first);
    remember(cx, |seen| {
        if !seen.hint_keys_used.iter().any(|n| n == key.name()) {
            seen.hint_keys_used.push(key.name().to_owned());
        }
    });
}

/// Whether the line's age has said what it is in this pile.
pub fn line_age_explained(cx: &App) -> bool {
    state(cx).line_age_explained
}

/// The line's age has said what it is (`pad::intro`): from now on it's only the age.
pub fn explain_line_age(cx: &mut App) {
    let mut first = state(cx);
    if first.line_age_explained {
        return;
    }
    first.line_age_explained = true;
    cx.set_global(first);
    remember(cx, |seen| seen.line_age_explained = true);
}

/// Private mode just turned on: what it does, the first time in this pile.
pub fn explain_private(cx: &mut App) -> Option<&'static str> {
    let mut first = state(cx);
    if first.private_explained {
        return None;
    }
    first.private_explained = true;
    cx.set_global(first);
    remember(cx, |seen| seen.private_explained = true);
    Some(PRIVATE)
}

fn remember(cx: &App, change: impl FnOnce(&mut crate::settings::EditorSettings)) {
    let pile = crate::windows::pile(cx);
    let mut settings = Settings::load(&pile);
    change(&mut settings.editor);
    if let Err(error) = settings.save(&pile) {
        eprintln!("pile: couldn't save settings: {error}");
    }
}

/// What the line's age says after itself until it's been seen once: "You, just now — when this
/// line last changed, and who changed it".
pub const LINE_AGE: &str = "when this line last changed, and who changed it";
pub const PRIVATE: &str = "Private Mode: every word on screen is made up, for showing pile or a screenshot. Your files keep the real words. ⌃⌘P turns it off.";

const WELCOME_TITLE: &str = "Welcome to pile";
const WHAT: &str =
    "A page for each day, any other page you want, and an agent you can ask about what you wrote.";
const SAVES: &str = "There's no Save: pile keeps every keystroke, and any page can go back to an earlier moment.";
const START_MAC: &str = "This is today's page. Start writing; this goes away with your first key.";
const START_PHONE: &str = "This is today's page. Start writing; this goes away with your first letter.";
const FILES_PHONE: &str = "Every page is a Markdown file, in pile's folder in the Files app.";

/// The welcome's keys on the Mac: what each does, its action (its key read from the keymap).
fn mac_keys() -> [(&'static str, Box<dyn Action>); 4] {
    [
        ("Open any page, or make one", Box::new(crate::QuickOpenFile)),
        ("The sidebar: your pages, headings, threads (or the button top left)", Box::new(crate::ToggleSidebar)),
        ("Ask the agent about the line you're on", Box::new(crate::AskAbout)),
        ("A page's history: every moment, to go back to", Box::new(crate::ShowHistory)),
    ]
}

/// Says `text` briefly in the window in front: its page directly, as a key's action runs inside
/// its window. A window pile didn't open itself (a snapshot's) is reached once that's done.
pub fn say_in_front(text: &'static str, cx: &mut App) {
    let active = cx.active_window();
    let pads = crate::windows::pads(cx);
    let front = pads
        .iter()
        .find(|w| Some(w.window) == active)
        .or_else(|| pads.first());
    if let Some(w) = front {
        w.pad
            .update(cx, |pad, cx| pad.say(text, crate::pad::Lasts::Briefly, cx));
    } else if let Some(window) = active.and_then(|w| w.downcast::<crate::pad::Pad>()) {
        cx.defer(move |cx| {
            let _ = window.update(cx, |pad, _, cx| pad.say(text, crate::pad::Lasts::Briefly, cx));
        });
    }
}

const PHONE_KEYS: [(&str, &str); 2] = [
    ("Swipe in from the left edge", "Your pages, their headings, threads and Settings"),
    ("Pull the page down", "Find a page, or make one"),
];

/// The action Import adds (`import_flow`), found by name so the welcome offers it only once it's
/// there.
const IMPORT_ACTION: &str = "pile::ImportFromObsidian";

/// `action`'s key as the Mac writes it (⌘⇧L), from the keymap: its last binding wins, as GPUI
/// shows in menus.
pub fn key_for(action: &dyn Action, cx: &App) -> Option<String> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap
        .bindings_for_action(action)
        .last()
        .map(crate::shortcuts::mac_keys)
}

/// The hint's two lines: where today's page is kept, then the keys not used yet.
pub fn hint_lines(pile: &PileDir, cx: &App) -> (String, Option<String>) {
    let phone = touch::enabled(cx);
    let first = state(cx);
    let left = |k: Key| k.named(phone) && first.used & k.bit() == 0;
    let saved = if phone {
        "Today's page, saved as you write.".to_owned()
    } else {
        format!("Today's page, saved as you write, in {}.", tilde(&pile.days()))
    };
    let keys: Vec<String> = if phone {
        [
            (Key::Sidebar, "swipe in from the left for your pages"),
            (Key::Open, "pull down to find one"),
        ]
        .into_iter()
        .filter(|(k, _)| left(*k))
        .map(|(_, text)| text.to_owned())
        .collect()
    } else {
        [
            (Key::Open, crate::QuickOpenFile.boxed_clone(), "another page"),
            (Key::Sidebar, crate::ToggleSidebar.boxed_clone(), "the sidebar"),
            (Key::Ask, crate::AskAbout.boxed_clone(), "ask about a line"),
        ]
        .into_iter()
        .filter(|(k, _, _)| left(*k))
        .filter_map(|(_, action, text)| Some(format!("{} {text}", key_for(&*action, cx)?)))
        .collect()
    };
    let keys = (!keys.is_empty()).then(|| {
        let mut line = keys.join(" · ");
        if let Some(first) = line.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        line
    });
    (saved, keys)
}

/// Every line the intro shows, in order (what a test or a screen reader reads).
pub fn intro_text(intro: Intro, pile: &PileDir, cx: &App) -> Vec<String> {
    let phone = touch::enabled(cx);
    match intro {
        Intro::EmptyDay => {
            let (saved, keys) = hint_lines(pile, cx);
            std::iter::once(saved).chain(keys).collect()
        }
        Intro::Welcome => {
            let mut out = vec![
                WELCOME_TITLE.to_owned(),
                WHAT.to_owned(),
                if phone {
                    FILES_PHONE.to_owned()
                } else {
                    format!("Every page is a Markdown file in {}, a folder of your own. Show in Finder", tilde(pile.root()))
                },
                SAVES.to_owned(),
                if phone { START_PHONE } else { START_MAC }.to_owned(),
            ];
            if phone {
                out.extend(PHONE_KEYS.iter().map(|(k, what)| format!("{k} · {what}")));
            } else {
                for (what, action) in mac_keys() {
                    if let Some(key) = key_for(&*action, cx) {
                        out.push(format!("{key} · {what}"));
                    }
                }
                out.push("Type with Vim keys? Vim keys".to_owned());
                if cx.build_action(IMPORT_ACTION, None).is_ok() {
                    out.push("Notes in Obsidian? Import a vault…".to_owned());
                }
            }
            out.extend(kit_line(cx).map(|(text, link)| format!("{text} {link}")));
            out
        }
    }
}

/// Once the pile syncs: the recovery kit, which Settings saves.
fn kit_line(cx: &App) -> Option<(&'static str, &'static str)> {
    let connection = crate::sync::connection(cx)?;
    Some(match connection.kit {
        None => (
            "Your pile syncs. Its recovery kit opens it if you lose every device:",
            "Save it in Settings…",
        ),
        Some(_) => ("Your pile syncs, and its recovery kit is saved.", "Settings…"),
    })
}

/// The intro, `width` wide: the welcome, or the hint's quiet lines.
pub fn render(intro: Intro, pile: &PileDir, width: gpui_kit::Pixels, cx: &App) -> gpui_kit::AnyElement {
    let style = Style::get(cx).clone();
    let p = style.palette;
    let phone = touch::enabled(cx);
    match intro {
        Intro::EmptyDay => {
            let (saved, keys) = hint_lines(pile, cx);
            div()
                .id("empty-day-hint")
                .debug_selector(|| "empty-day-hint".to_owned())
                .w(width)
                .flex()
                .flex_col()
                .gap(px(2.))
                .text_size(style.type_.small_size)
                .text_color(p.muted)
                .child(saved)
                .children(keys)
                .into_any_element()
        }
        Intro::Welcome => welcome(pile, width, phone, &style, cx).into_any_element(),
    }
}

fn welcome(pile: &PileDir, width: gpui_kit::Pixels, phone: bool, style: &Style, cx: &App) -> impl IntoElement {
    let p = style.palette;
    let small = style.type_.small_size;
    let line = |text: SharedString, color: Hsla| div().child(text).text_color(color);
    let root = pile.root().to_path_buf();
    let files = if phone {
        line(FILES_PHONE.into(), p.ink)
    } else {
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(10.))
            .text_color(p.ink)
            .child(format!(
                "Every page is a Markdown file in {}, a folder of your own.",
                tilde(&root)
            ))
            .child(
                text_button("welcome-finder", "Show in Finder", p.accent, style)
                    .debug_selector(|| "welcome-finder".to_owned())
                    .on_click(move |_: &ClickEvent, _, cx| cx.reveal_path(&root)),
            )
    };
    // The keys, each beside what it does, the keys in one column.
    let key_w = style.space.cell * 5.;
    let keys: Vec<(String, &'static str)> = if phone {
        PHONE_KEYS.iter().map(|(k, what)| ((*k).to_owned(), *what)).collect()
    } else {
        mac_keys()
            .into_iter()
            .filter_map(|(what, action)| Some((key_for(&*action, cx)?, what)))
            .collect()
    };
    let keys = div().flex().flex_col().gap(px(4.)).children(keys.into_iter().map(|(key, what)| {
        let key = div().flex_none().text_color(p.ink).child(key);
        let key = if phone { key.w(width * 0.45) } else { key.w(key_w) };
        div().flex().gap_x(px(12.)).child(key).child(div().min_w_0().text_color(p.muted).child(what))
    }));
    let vim = crate::vim_keys(cx);
    let choices = (!phone).then(|| {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(24.))
            .gap_y(px(8.))
            .child(
                div()
                    .id("welcome-vim")
                    .debug_selector(|| "welcome-vim".to_owned())
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .cursor_pointer()
                    .text_color(p.muted)
                    .child("Type with Vim keys?")
                    .child(toggle(vim, style))
                    .on_click(|_: &ClickEvent, window, cx| {
                        crate::toggle_vim(cx);
                        window.refresh();
                    }),
            )
            .when(cx.build_action(IMPORT_ACTION, None).is_ok(), |row| {
                row.child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_color(p.muted)
                        .child("Notes in Obsidian?")
                        .child(
                            text_button("welcome-import", "Import a vault…", p.accent, style)
                                .on_click(|_: &ClickEvent, window, cx| {
                                    if let Ok(action) = cx.build_action(IMPORT_ACTION, None) {
                                        window.dispatch_action(action, cx);
                                    }
                                }),
                        ),
                )
            })
    });
    let kit = kit_line(cx).map(|(text, link)| {
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(6.))
            .text_color(p.muted)
            .child(text)
            .child(
                text_button("welcome-kit", link, p.accent, style)
                    .on_click(|_: &ClickEvent, _, cx| crate::settings_page::open(cx)),
            )
    });
    div()
        .id("welcome")
        .debug_selector(|| "welcome".to_owned())
        .w(width)
        .flex()
        .flex_col()
        .gap(px(14.))
        .pt(px(6.))
        .text_size(small)
        .line_height(gpui_kit::relative(1.45))
        .child(
            div()
                .text_size(style.type_.body_size)
                .text_color(p.ink)
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .child(WELCOME_TITLE),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(line(WHAT.into(), p.ink))
                .child(files)
                .child(line(SAVES.into(), p.ink)),
        )
        .child(line(if phone { START_PHONE } else { START_MAC }.into(), p.muted))
        .child(keys)
        .children(choices)
        .children(kit)
}
