//! Help → Keyboard Shortcuts: every key pile answers to, in a window of its own, grouped like the
//! menus (`crate::menus`), then the keys that work in the page (writing, formatting, tables), in
//! the find bar, in a thread note, in the image viewer, in the picker, and Vim's. The keys are read
//! from the keymap as the window opens, so the list says what the keys do, not what they did when
//! it was written. Vim reads its keys itself, so its part comes from its own tables
//! (`vim::COMMANDS`, `vim::LEADER_KEYS`) and the writer's config (the keys their Vim maps to Esc),
//! with the one place recommended to learn it (`docs/research/teaching-vim.md` §6.6). Settings →
//! Editor → See the keys opens the window there. Help → pile Manual (`crate::manual`) lists the
//! same keys from the same functions.

use gpui_kit::prelude::*;
use gpui_kit::{
    Action, AnyElement, AnyWindowHandle, App, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, IntoElement, KeyBinding, KeyContext, Keymap, MenuItem, Render, ScrollHandle,
    SharedString, WeakEntity, Window, div, px, relative,
};
use pile_vim::{self as vim, Leader};

use crate::style::Style;
use crate::{SendQuestion, StopAnswer, quick_open};

/// The window's key context.
pub const CONTEXT: &str = "Shortcuts";

gpui_kit::actions!(
    pile,
    [
        /// Esc in Keyboard Shortcuts: closes it.
        CloseShortcuts,
    ]
);

/// A group of shortcuts: a menu's, or the keys that work in one place.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: SharedString,
    /// The part of the list it's in, under its own heading (`VIM`), if any.
    pub under: Option<SharedString>,
    pub rows: Vec<Row>,
}

/// The heading Vim's sections are under.
pub const VIM: &str = "Vim";

/// Where to learn Vim's keys, as `docs/research/teaching-vim.md` §6.6 recommends: the one that
/// teaches what pile's Vim has and little it lacks.
pub const LEARN_VIM: (&str, &str) = ("openvim.com", "https://www.openvim.com/");

/// What a key does, and every key bound to it (⌘= and ⌘+ both make the text bigger).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub what: SharedString,
    pub keys: Vec<String>,
}

/// Opens Keyboard Shortcuts, or brings it forward if it's open.
pub fn open(cx: &mut App) {
    if let Some((window, _)) = window(cx) {
        // Deferred: chosen with Keyboard Shortcuts in front, Help → Keyboard Shortcuts arrives
        // inside its window's own update, which holds the window.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, _| window.activate_window());
        });
        return;
    }
    let options = crate::windows::window_options("Keyboard Shortcuts", 520., 680., cx);
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Shortcuts::new(window, cx))
    }) {
        Ok((window, list)) => cx.set_global(ShortcutsWindow(window, list.downgrade())),
        Err(error) => eprintln!("pile: couldn't open Keyboard Shortcuts: {error}"),
    }
}

/// Opens Keyboard Shortcuts at Vim's keys (Settings → Editor → See the keys).
pub fn open_vim(cx: &mut App) {
    open(cx);
    if let Some((_, list)) = window(cx) {
        list.update(cx, Shortcuts::show_vim);
    }
}

struct ShortcutsWindow(AnyWindowHandle, WeakEntity<Shortcuts>);
impl gpui_kit::Global for ShortcutsWindow {}

/// The Keyboard Shortcuts window and its list, while it's open.
pub fn window(cx: &App) -> Option<(AnyWindowHandle, Entity<Shortcuts>)> {
    let open = cx.try_global::<ShortcutsWindow>()?;
    let list = open.1.upgrade()?;
    cx.windows().contains(&open.0).then_some((open.0, list))
}

/// Everything the window lists, from the keymap as it is now. A menu item without a key isn't
/// listed, nor is a menu without any.
pub fn sections(cx: &App) -> Vec<Section> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut sections: Vec<Section> = Vec::new();
    for command in menu_commands() {
        let keys = keys_for(&keymap, command.action.as_ref());
        if keys.is_empty() {
            continue;
        }
        let row = Row {
            what: command.name,
            keys,
        };
        // A submenu's items list under the menu holding it (Edit → Find).
        match sections.last_mut() {
            Some(section) if section.title == command.menus[0] => section.rows.push(row),
            _ => sections.push(Section {
                title: command.menus[0].clone(),
                under: None,
                rows: vec![row],
            }),
        }
    }
    sections.extend(place_sections(&keymap));
    sections.extend(vim_sections(&crate::vim_config::config(cx)));
    sections
}

/// A command in the menu bar: the menus it's in, outermost first (Edit, then Find), its name
/// and its action.
pub struct MenuCommand {
    pub menus: Vec<SharedString>,
    pub name: SharedString,
    pub action: Box<dyn Action>,
}

/// Every command in the menu bar (`crate::menus`), in its order.
pub fn menu_commands() -> Vec<MenuCommand> {
    fn walk(items: Vec<MenuItem>, menus: &[SharedString], commands: &mut Vec<MenuCommand>) {
        for item in items {
            match item {
                MenuItem::Action { name, action, .. } => commands.push(MenuCommand {
                    menus: menus.to_vec(),
                    name,
                    action,
                }),
                MenuItem::Submenu(menu) => {
                    let mut inside = menus.to_vec();
                    inside.push(menu.name);
                    walk(menu.items, &inside, commands);
                }
                _ => {}
            }
        }
    }
    let mut commands = Vec::new();
    for menu in crate::menus(
        false,
        false,
        false,
        false,
        crate::WritingModes::default(),
        crate::settings::ImagePreviews::default(),
    ) {
        walk(menu.items, std::slice::from_ref(&menu.name), &mut commands);
    }
    commands
}

/// Every key bound to `action`, as the Mac writes them, each once, in the order they were bound.
pub fn keys_for(keymap: &Keymap, action: &dyn Action) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for binding in keymap.bindings_for_action(action) {
        let key = mac_keys(binding);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The keys of the page's own `action` (pile-editor's), but for those a menu command takes first
/// in the page: there ⌘0 is View → Actual Size, not Typora's Paragraph, and ⌘L is Ask About
/// Selection, not Select Line. A key whose first taker leaves it to the page (⌘↩ sends a thread
/// note, and adds a table row anywhere else) stays.
fn page_keys(keymap: &Keymap, action: &dyn Action, menus: &[MenuCommand]) -> Vec<String> {
    let mut page = KeyContext::new_with_defaults();
    page.add(pile_editor::keymap::CONTEXT);
    let page = [page];
    let mut keys: Vec<String> = Vec::new();
    for binding in keymap.bindings_for_action(action) {
        let (takers, _) = keymap.bindings_for_input(binding.keystrokes(), &page);
        let taken = takers
            .iter()
            .take_while(|taker| !taker.action().partial_eq(action))
            .any(|taker| menus.iter().any(|m| m.action.partial_eq(taker.action())));
        let key = mac_keys(binding);
        if !taken && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The keys that work in one place each: the page (writing, formatting, tables), the find bar,
/// a thread note, the image viewer and the picker. A row without a key isn't listed.
pub fn place_sections(keymap: &Keymap) -> Vec<Section> {
    let menus = menu_commands();
    let row = |what: &str, action: &dyn Action| -> Option<Row> {
        let keys = keys_for(keymap, action);
        (!keys.is_empty()).then(|| Row {
            what: SharedString::from(what.to_owned()),
            keys,
        })
    };
    let page = |what: &str, action: &dyn Action| -> Option<Row> {
        let keys = page_keys(keymap, action, &menus);
        (!keys.is_empty()).then(|| Row {
            what: SharedString::from(what.to_owned()),
            keys,
        })
    };
    let section = |title: &str, rows: Vec<Option<Row>>| -> Option<Section> {
        let rows: Vec<Row> = rows.into_iter().flatten().collect();
        (!rows.is_empty()).then(|| Section {
            title: SharedString::from(title.to_owned()),
            under: None,
            rows,
        })
    };
    use pile_editor::keymap as editor;
    [
        section(
            "Find bar",
            vec![
                row("Next match", &crate::pad::find::FindBarEnter),
                row("Previous match", &crate::pad::find::FindBarShiftEnter),
                row("Replace every match", &crate::pad::find::ReplaceAll),
                row("The other field", &crate::pad::find::FindBarNextField),
                row("Close, the match selected", &crate::pad::find::CloseFind),
            ],
        ),
        section(
            "Writing",
            vec![
                page("Continue a list or quote", &editor::InsertNewline),
                page("A line break in the same paragraph", &editor::InsertLineBreak),
                page("Nest a list item", &editor::InsertTab),
                page("Un-nest a list item", &editor::InsertBacktab),
                page("Check or uncheck a task", &editor::ToggleTaskStatus),
                page("Select the word", &editor::SelectWord),
                page("Scroll to the selection", &editor::JumpToSelection),
                page("Paste as plain text", &editor::PasteAsPlainText),
            ],
        ),
        section(
            "Formatting",
            vec![
                page("Bold", &editor::Strong),
                page("Italic", &editor::Emphasis),
                page("Code", &editor::InlineCode),
                page("Strikethrough", &editor::Strike),
                page("Link, to the address on the clipboard", &editor::Hyperlink),
                page("Paragraph", &editor::Paragraph),
                page("Heading 1", &editor::Heading1),
                page("Heading 2", &editor::Heading2),
                page("Heading 3", &editor::Heading3),
                page("Heading 4", &editor::Heading4),
                page("Heading 5", &editor::Heading5),
                page("Heading 6", &editor::Heading6),
                page("Heading one level up", &editor::IncreaseHeadingLevel),
                page("Heading one level down", &editor::DecreaseHeadingLevel),
            ],
        ),
        section(
            "Tables",
            vec![
                page("Insert a table", &editor::InsertTable),
                page("Add a row below", &editor::AddRowBelow),
                page("Delete the row", &editor::DeleteRow),
                page("Move the row up", &editor::MoveRowUp),
                page("Move the row down", &editor::MoveRowDown),
                page("Move the column left", &editor::MoveColumnLeft),
                page("Move the column right", &editor::MoveColumnRight),
            ],
        ),
        section(
            "Thread notes",
            vec![
                row("Send the note", &SendQuestion),
                row("Stop the answer", &StopAnswer),
            ],
        ),
        section(
            "Image viewer",
            vec![
                row("Zoom in", &pile_editor::viewer::ZoomIn),
                row("Zoom out", &pile_editor::viewer::ZoomOut),
                row("Actual size", &pile_editor::viewer::ActualSize),
                row("Zoom to fit", &pile_editor::viewer::ZoomToFit),
                row("Previous image", &pile_editor::viewer::Previous),
                row("Next image", &pile_editor::viewer::Next),
                row("Close", &pile_editor::viewer::Close),
            ],
        ),
        section(
            "Picker",
            vec![
                row("Next result", &quick_open::SelectNext),
                row("Previous result", &quick_open::SelectPrevious),
                row("Open", &quick_open::OpenSelected),
                row("Open in a new window", &quick_open::OpenInNewWindow),
                row("Close", &quick_open::Close),
            ],
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Vim's part: what it does, by kind, the writer's own way back to Normal mode with the rest
/// of Insert mode's keys, then the leader's keys.
pub fn vim_sections(config: &vim::config::Config) -> Vec<Section> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let mut sections: Vec<Section> = vim::COMMANDS
        .iter()
        .map(|group| {
            let mut rows: Vec<Row> = group
                .commands
                .iter()
                .map(|command| Row {
                    what: command.what.into(),
                    keys: command.keys.iter().map(|k| vim_keys(k)).collect(),
                })
                .collect();
            if group.title == "Insert mode" {
                rows.extend(config.escapes.iter().map(|escape| {
                    let from = match &home {
                        Some(home) => match escape.from.strip_prefix(home) {
                            Ok(rest) => format!("~/{}", rest.display()),
                            Err(_) => escape.from.display().to_string(),
                        },
                        None => escape.from.display().to_string(),
                    };
                    Row {
                        what: format!("Back to Normal (from {from})").into(),
                        keys: vec![escape.keys.clone()],
                    }
                }));
            }
            Section {
                title: group.title.into(),
                under: Some(VIM.into()),
                rows,
            }
        })
        .collect();
    sections.push(Section {
        title: "Space, the leader".into(),
        under: Some(VIM.into()),
        rows: vim::LEADER_KEYS
            .iter()
            .map(|&(key, leader)| Row {
                what: leader_does(leader).into(),
                keys: vec![match key {
                    ' ' => "Space Space".to_owned(),
                    key => format!("Space {key}"),
                }],
            })
            .collect(),
    });
    sections
}

/// A Vim key as the list writes keys: `Ctrl-D` as ⌃D, Tab as ⇥, Esc as ⎋.
pub fn vim_keys(keys: &str) -> String {
    match keys {
        "Esc" => "⎋".into(),
        "Tab" => "⇥".into(),
        "Shift-Tab" => "⇧⇥".into(),
        keys => match keys.strip_prefix("Ctrl-") {
            Some(key) => format!("⌃{key}"),
            None => keys.into(),
        },
    }
}

fn leader_does(leader: Leader) -> &'static str {
    match leader {
        Leader::FindFile => "Open a file",
        Leader::SearchText => "Search text",
        Leader::Files => "Files (again to hide)",
        Leader::Outline => "Outline (again to hide)",
        Leader::Ask => "Ask about the selection",
        Leader::Today => "Today",
        Leader::History => "Page history",
        Leader::NewNote => "New note",
    }
}

/// A binding's keys as the Mac writes them, modifiers first in the order pile's own text uses
/// (⌃⌥⌘⇧: ⌘⇧F, ⌥⌘[, ⌃⌘1), the keys of a sequence apart.
pub fn mac_keys(binding: &KeyBinding) -> String {
    let strokes: Vec<String> = binding
        .keystrokes()
        .iter()
        .map(|stroke| {
            let mods = stroke.modifiers();
            let mut text = String::new();
            for (on, mark) in [
                (mods.control, '⌃'),
                (mods.alt, '⌥'),
                (mods.platform, '⌘'),
                (mods.shift, '⇧'),
            ] {
                if on {
                    text.push(mark);
                }
            }
            match stroke.key() {
                "enter" => text.push('↩'),
                "escape" => text.push('⎋'),
                "tab" => text.push('⇥'),
                "backspace" => text.push('⌫'),
                "delete" => text.push('⌦'),
                "up" => text.push('↑'),
                "down" => text.push('↓'),
                "left" => text.push('←'),
                "right" => text.push('→'),
                "space" => text.push_str("Space"),
                key => text.push_str(&key.to_uppercase()),
            }
            text
        })
        .collect();
    strokes.join(" ")
}

pub struct Shortcuts {
    focus: FocusHandle,
    scroll: ScrollHandle,
    sections: Vec<Section>,
}

impl Focusable for Shortcuts {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Shortcuts {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = Self {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            sections: sections(cx),
        };
        list.focus.focus(window, cx);
        list
    }

    /// What the window lists.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Where Vim's heading is among the list's items: before its first section, as the one
    /// heading of its kind.
    fn vim_at(&self) -> Option<usize> {
        self.sections
            .iter()
            .position(|s| s.under.as_deref() == Some(VIM))
    }

    /// Scrolls to Vim's keys.
    pub fn show_vim(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.vim_at() {
            self.scroll.scroll_to_top_of_item(at);
        }
        cx.notify();
    }

    /// Scrolls to the section titled `title` (Vim's heading counts as an item before its first).
    pub fn show_section(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(i) = self.sections.iter().position(|s| s.title.as_ref() == title) {
            let heading = self.vim_at().is_some_and(|v| v <= i);
            self.scroll.scroll_to_top_of_item(i + usize::from(heading));
        }
        cx.notify();
    }
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let section = |section: &Section| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .pb(px(2.))
                        .text_size(style.type_.ui_size)
                        .child(section.title.clone()),
                )
                .children(section.rows.iter().map(|row| {
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(16.))
                        .child(div().min_w_0().text_color(p.ink).child(row.what.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .flex_wrap()
                                .justify_end()
                                .max_w(relative(0.5))
                                .gap(px(6.))
                                .children(row.keys.iter().map(|key| {
                                    div()
                                        .px(px(6.))
                                        .rounded_sm()
                                        .bg(p.faint.opacity(0.22))
                                        .text_color(p.muted)
                                        .child(key.clone())
                                })),
                        )
                }))
                .into_any_element()
        };
        let vim_at = self.vim_at();
        let mut items: Vec<AnyElement> = Vec::with_capacity(self.sections.len() + 1);
        for (i, s) in self.sections.iter().enumerate() {
            if Some(i) == vim_at {
                items.push(self.vim_heading(&style, cx));
            }
            items.push(section(s));
        }
        div()
            .id("shortcuts")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.ui_size * 0.88)
            .line_height(gpui_kit::relative(1.45))
            .on_action(cx.listener(|_, _: &CloseShortcuts, window, _| window.remove_window()))
            .on_action(cx.listener(|_, _: &crate::CloseWindow, window, _| window.remove_window()))
            .child(crate::windows::titlebar(
                &style,
                "Keyboard Shortcuts",
                None::<gpui_kit::Div>,
            ))
            .child(
                // The items are the scrolled element's own children, so `open_vim` can scroll
                // to one.
                div()
                    .id("shortcuts-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .px(style.space.chrome * 2.)
                    .pt(px(20.))
                    .pb(px(40.))
                    .children(items),
            )
    }
}

impl Shortcuts {
    /// Vim's heading: when its keys work, and where to learn them.
    fn vim_heading(&self, style: &Style, cx: &mut Context<Self>) -> AnyElement {
        let p = style.palette;
        let (name, url) = LEARN_VIM;
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(16.))
            .border_t_1()
            .border_color(p.faint.opacity(0.6))
            .child(
                div()
                    .text_size(style.type_.ui_size * 1.15)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(VIM),
            )
            .child(
                div()
                    .text_color(p.muted)
                    .child("What the page does with Vim keys on (pile → Vim Keys, or Settings → Editor)."),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(8.))
                    .text_color(p.muted)
                    .child("New to Vim keys?")
                    .child(
                        div()
                            .id("learn-vim")
                            .text_color(p.accent)
                            .cursor_pointer()
                            .hover(|d| d.underline())
                            .child(name)
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(url))),
                    )
                    .child("teaches the ones pile has."),
            )
            .into_any_element()
    }
}
