//! Help → Keyboard Shortcuts: every key pile answers to, in a window of its own, grouped like the
//! menus (`crate::menus`), then the keys that work in the page, in a thread note, in the picker
//! and, with Vim keys on, after Space. The keys are read from the keymap as the window opens, so
//! the list says what the keys do, not what they did when it was written. Only Vim's leader keys,
//! which Vim reads itself, come from its own table (`vim::LEADER_KEYS`).

use gpui_kit::prelude::*;
use gpui_kit::{
    Action, AnyWindowHandle, App, Context, Entity, FocusHandle, Focusable, IntoElement, KeyBinding,
    MenuItem, Render, ScrollHandle, SharedString, WeakEntity, Window, WindowBounds, WindowOptions,
    div, px, size,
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
    pub rows: Vec<Row>,
}

/// What a key does, and every key bound to it (⌘= and ⌘+ both make the text bigger).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub what: SharedString,
    pub keys: Vec<String>,
}

/// Opens Keyboard Shortcuts, or brings it forward if it's open.
pub fn open(cx: &mut App) {
    if let Some((window, _)) = window(cx)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(520.), px(680.)), cx)),
        titlebar: Some(crate::windows::titlebar_options("Keyboard Shortcuts", cx)),
        focus: true,
        ..Default::default()
    };
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Shortcuts::new(window, cx))
    }) {
        Ok((window, list)) => cx.set_global(ShortcutsWindow(window, list.downgrade())),
        Err(error) => eprintln!("pile: couldn't open Keyboard Shortcuts: {error}"),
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
    let row = |what: &str, action: &dyn Action| -> Option<Row> {
        let mut keys: Vec<String> = Vec::new();
        for binding in keymap.bindings_for_action(action) {
            let key = mac_keys(binding);
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        (!keys.is_empty()).then(|| Row {
            what: SharedString::from(what.to_owned()),
            keys,
        })
    };
    let section = |title: &str, rows: Vec<Option<Row>>| -> Option<Section> {
        let rows: Vec<Row> = rows.into_iter().flatten().collect();
        (!rows.is_empty()).then(|| Section {
            title: SharedString::from(title.to_owned()),
            rows,
        })
    };

    let mut sections: Vec<Section> = crate::menus(
        false,
        false,
        false,
        false,
        crate::WritingModes::default(),
        crate::settings::ImagePreviews::default(),
    )
        .into_iter()
        .filter_map(|menu| {
            // A submenu's items list under the menu holding it (Edit → Find).
            fn rows_of(items: &[MenuItem], row: &dyn Fn(&str, &dyn Action) -> Option<Row>) -> Vec<Option<Row>> {
                items
                    .iter()
                    .flat_map(|item| match item {
                        MenuItem::Action { name, action, .. } => vec![row(name, action.as_ref())],
                        MenuItem::Submenu(menu) => rows_of(&menu.items, row),
                        _ => Vec::new(),
                    })
                    .collect()
            }
            section(&menu.name, rows_of(&menu.items, &row))
        })
        .collect();
    sections.extend(section(
        "Find bar",
        vec![
            row("Next match", &crate::pad::find::FindBarEnter),
            row("Previous match", &crate::pad::find::FindBarShiftEnter),
            row("Replace every match", &crate::pad::find::ReplaceAll),
            row("The other field", &crate::pad::find::FindBarNextField),
            row("Close, the match selected", &crate::pad::find::CloseFind),
        ],
    ));
    sections.extend(section(
        "Writing",
        vec![
            row("Continue a list or quote", &pile_editor::keymap::InsertNewline),
            row("Nest a list item", &pile_editor::keymap::InsertTab),
            row("Un-nest a list item", &pile_editor::keymap::InsertBacktab),
        ],
    ));
    sections.extend(section(
        "Thread notes",
        vec![
            row("Send the note", &SendQuestion),
            row("Stop the answer", &StopAnswer),
        ],
    ));
    sections.extend(section(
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
    ));
    sections.extend(section(
        "Picker",
        vec![
            row("Next result", &quick_open::SelectNext),
            row("Previous result", &quick_open::SelectPrevious),
            row("Open", &quick_open::OpenSelected),
            row("Open in a new window", &quick_open::OpenInNewWindow),
            row("Close", &quick_open::Close),
        ],
    ));
    sections.push(Section {
        title: "Vim, in Normal mode".into(),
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
}

impl Render for Shortcuts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let sections = self.sections.iter().map(|section| {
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
                        .justify_between()
                        .gap(px(16.))
                        .child(div().text_color(p.ink).child(row.what.clone()))
                        .child(
                            div()
                                .flex()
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
        });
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
                div()
                    .id("shortcuts-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(24.))
                            .px(style.space.chrome * 2.)
                            .pt(px(20.))
                            .pb(px(40.))
                            .children(sections),
                    ),
            )
    }
}
