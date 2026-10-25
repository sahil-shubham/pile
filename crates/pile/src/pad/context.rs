//! The right-click menu in the page: what it offers where it was clicked (`context_items`), and
//! the menu itself, drawn by pile like the `[[` list (`crate::context_menu` moves through it).
//!
//! It works as a Mac menu does: it opens where the click was, the caret or selection staying as
//! the click left it; ↑ ↓ ← → move through it, ↩ chooses, Esc closes it; the pointer picks what
//! it's over, a click chooses. A click or scroll anywhere else closes it and does nothing more,
//! and so does the window going to the back. While it's open no key reaches the page, but ⌘
//! shortcuts close it and run as usual. The page keeps the keyboard throughout, so the selection
//! stays drawn and a chosen command acts on it.

use pile_editor::keymap::{Copy, Cut, Paste, ResetColumnWidths};
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Hsla, InteractiveElement, IntoElement,
    KeystrokeEvent, MouseButton, ParentElement, Pixels, Point, SharedString,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, point,
    prelude::FluentBuilder, px,
};

use super::Pad;
use crate::context_menu::{Item, Menu};
use crate::highlight::{self, Colour};
use crate::links::{self, Target};
use crate::markdown::{self, Role};
use crate::style::{Appearance, Style};

impl Pad {
    /// The right-click menu for the caret and selection as they are now (a right-click first
    /// moves the caret to where it landed, unless that's inside the selection).
    pub fn context_items(&self, cx: &App) -> Vec<Item> {
        let editor = self.editor.read(cx);
        let text = editor.text().to_string();
        let main = editor.selection().main();
        let selection = main.from()..main.to();
        let selected = !selection.is_empty();
        let editable = self.writer.is_some();
        let mut items = Vec::new();

        if let Some(link) = links::link_at(&text, main.head()) {
            items.push(Item::action("Open Link", crate::OpenLink, true));
            items.push(Item::action(
                "Open Link in New Window",
                crate::OpenLinkInNewWindow,
                true,
            ));
            if matches!(link, Target::Url(_)) {
                items.push(Item::action("Copy Address", crate::CopyLinkAddress, true));
            }
            items.push(Item::Separator);
        }

        items.push(Item::action("Cut", Cut, selected && editable));
        items.push(Item::action("Copy", Copy, selected));
        items.push(Item::action("Paste", Paste, editable));

        // A resized table (its dash runs differ) can go back to content sizing (D17).
        let resized = !editor.state().config().shows_source()
            && pile_markdown::commands::table::Table::at(editor.state(), main.head())
                .is_some_and(|t| t.runs.windows(2).any(|w| w[0] != w[1]));
        if editable && resized {
            items.push(Item::Separator);
            items.push(Item::action("Reset Column Widths", ResetColumnWidths, true));
        }

        let roles = markdown::marks(&text);
        let quiet = |i: usize| {
            let r = roles[i];
            r.has(Role::Code) || r.has(Role::CodeBlock) || r.has(Role::Meta) || r.has(Role::Url)
        };
        let removable = highlight::apply(&text, selection.clone(), None, quiet).is_some();
        if editable && (selected || removable) {
            items.push(Item::Separator);
            items.push(Item::Colours {
                label: "Highlight".into(),
                remove: removable,
            });
        }

        if selected {
            items.push(Item::Separator);
            items.push(Item::action("Ask About Selection", crate::AskAbout, true));
        }
        if self.card.is_none() {
            items.push(Item::Separator);
            items.push(Item::action("Page History…", crate::ShowHistory, true));
        }
        items
    }

    /// Copy Address: the web address under the caret, on the clipboard.
    pub(super) fn copy_link_address(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let target = {
            let editor = self.editor.read(cx);
            links::link_at(&editor.text().to_string(), editor.selection().main().head())
        };
        if let Some(Target::Url(url)) = target {
            cx.write_to_clipboard(ClipboardItem::new_string(url));
        }
    }

    /// Opens the menu at `at` (window coordinates) for the caret and selection as they are.
    pub fn open_context_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.embedded {
            return;
        }
        self.close_link_menu(cx);
        self.context_menu = Some(Menu::new(self.context_items(cx), at));
        cx.notify();
    }

    pub fn context_menu(&self) -> Option<&Menu> {
        self.context_menu.as_ref()
    }

    pub(super) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        if self.context_menu.take().is_some() {
            cx.notify();
        }
    }

    /// Closes the menu and runs stop `col` of row `row`, in the page.
    fn choose(&mut self, row: usize, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(action) = self
            .context_menu
            .take()
            .and_then(|menu| menu.items.get(row)?.action_at(col))
        else {
            return;
        };
        cx.notify();
        window.dispatch_action(action, cx);
    }

    /// A key while the menu is open. Returns whether the menu took it: every key does, except ⌘
    /// shortcuts, which close it and go on.
    pub(super) fn context_menu_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(menu) = self.context_menu.as_mut() else {
            return false;
        };
        let stroke = &event.keystroke;
        if stroke.modifiers.platform {
            self.close_context_menu(cx);
            return false;
        }
        match stroke.key.as_str() {
            "down" => menu.step_row(true),
            "up" => menu.step_row(false),
            "right" => menu.step_along(true),
            "left" => menu.step_along(false),
            "enter" | "space" => match menu.selected {
                Some((row, col)) => self.choose(row, col, window, cx),
                None => self.close_context_menu(cx),
            },
            "escape" => self.close_context_menu(cx),
            _ => {}
        }
        cx.notify();
        true
    }

    /// The menu where it was opened, kept inside the window, over a backdrop that takes the
    /// click or scroll that closes it.
    pub(super) fn render_context_menu(
        &self,
        style: &Style,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<AnyElement>> {
        let menu = self.context_menu.as_ref()?;
        let p = style.palette;
        // Each row's keys, from the keymap as it is (the last binding is the one that wins).
        let keys: Vec<Option<SharedString>> = {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            menu.items
                .iter()
                .map(|item| match item {
                    Item::Action { action, .. } => keymap
                        .bindings_for_action(action.as_ref())
                        .last()
                        .map(|binding| crate::shortcuts::mac_keys(binding).into()),
                    _ => None,
                })
                .collect()
        };
        let mut rows: Vec<AnyElement> = Vec::with_capacity(menu.items.len());
        for (row, item) in menu.items.iter().enumerate() {
            rows.push(match item {
                Item::Separator => div()
                    .h(px(1.))
                    .mx_2()
                    .my_1()
                    .bg(p.faint)
                    .into_any_element(),
                Item::Action { label, enabled, .. } => {
                    let picked = menu.selected == Some((row, 0));
                    let line = div()
                        .id(("context-row", row))
                        .debug_selector(|| format!("context-row-{row}"))
                        .flex()
                        .items_baseline()
                        .justify_between()
                        .gap_6()
                        .px_2()
                        .py(px(3.))
                        .rounded(px(4.))
                        .text_color(if *enabled { p.ink } else { p.muted })
                        .when(picked, |r| r.bg(p.selection))
                        .child(label.clone())
                        .children(keys[row].clone().map(|keys| {
                            div()
                                .text_size(style.type_.small_size)
                                .text_color(p.muted)
                                .child(keys)
                        }));
                    if *enabled {
                        self.pickable(line, row, 0, cx).into_any_element()
                    } else {
                        line.into_any_element()
                    }
                }
                Item::Colours { label, remove } => {
                    let dot = |col: usize| {
                        div()
                            .id(("context-colour", row * 16 + col))
                            .debug_selector(|| format!("context-colour-{row}-{col}"))
                            .size(px(18.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_1()
                            .border_color(p.faint)
                    };
                    let picked = |col: usize| menu.selected == Some((row, col));
                    let mut dots: Vec<AnyElement> = Vec::new();
                    for (col, colour) in Colour::OFFERED.into_iter().enumerate() {
                        let tint = style.highlight_tint(colour);
                        let fill = if picked(col) {
                            picked_swatch(tint, p.paper, style.appearance)
                        } else {
                            tint
                        };
                        let swatch = dot(col).bg(fill);
                        dots.push(self.pickable(swatch, row, col, cx).into_any_element());
                    }
                    if *remove {
                        let col = Colour::OFFERED.len();
                        let removal = dot(col)
                            .text_size(style.type_.small_size)
                            .text_color(p.muted)
                            .when(picked(col), |d| d.bg(p.selection))
                            .child("×");
                        dots.push(self.pickable(removal, row, col, cx).into_any_element());
                    }
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .px_2()
                        .py(px(3.))
                        .child(label.clone())
                        .child(div().flex().items_center().gap_1().children(dots))
                        .into_any_element()
                }
            });
        }
        let viewport = window.viewport_size();
        let backdrop = deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id("context-backdrop")
                    .debug_selector(|| "context-backdrop".into())
                    .w(viewport.width)
                    .h(viewport.height)
                    .occlude()
                    .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_context_menu(cx);
                    }))
                    .on_scroll_wheel(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_context_menu(cx);
                    })),
            ),
        )
        .with_priority(2);
        let card = div()
            .id("context-menu")
            .occlude()
            .min_w(px(220.))
            .p_1()
            .flex()
            .flex_col()
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(6.))
            .shadow_md()
            .text_size(style.type_.body_size * 0.9)
            .font_family(style.type_.body_family.clone())
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .children(rows);
        let menu_at = point(menu.at.x + px(2.), menu.at.y + px(2.));
        let card = deferred(
            anchored()
                .position(menu_at)
                .snap_to_window_with_margin(px(8.))
                .child(card),
        )
        .with_priority(3);
        Some(vec![backdrop.into_any_element(), card.into_any_element()])
    }

    /// `element` as stop `col` of row `row`: the pointer over it picks it, a click chooses it.
    fn pickable<E: InteractiveElement + StatefulInteractiveElement>(
        &self,
        element: E,
        row: usize,
        col: usize,
        cx: &mut Context<Self>,
    ) -> E {
        element
            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                if let Some(menu) = this.context_menu.as_mut()
                    && menu.selected != Some((row, col))
                {
                    menu.selected = Some((row, col));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| this.choose(row, col, window, cx)),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(move |this, _, window, cx| this.choose(row, col, window, cx)),
            )
    }
}

/// How far a picked colour swatch's lightness moves (HSL, 0 to 1): up on a dark page, down a
/// little on a light one, where the pastels are already near white.
const PICKED_LIGHTER: f32 = 0.12;
const PICKED_DARKER: f32 = 0.10;

/// The fill of a swatch the pointer or the arrow keys are on: `tint` as it shows on `paper`,
/// lighter on a dark page and darker on a light one.
fn picked_swatch(tint: Hsla, paper: Hsla, appearance: Appearance) -> Hsla {
    let shown = paper.blend(tint);
    let l = match appearance {
        Appearance::Dark => (shown.l + PICKED_LIGHTER).min(1.),
        Appearance::Light => (shown.l - PICKED_DARKER).max(0.),
    };
    Hsla { l, ..shown }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::ACTUAL_TEXT_SIZE;
    use pile_editor::contrast_ratio;

    /// Brighter means more contrast against black.
    fn brightness(colour: Hsla) -> f32 {
        contrast_ratio(colour, gpui_kit::black())
    }

    #[test]
    fn a_picked_swatch_is_lighter_on_a_dark_page_and_darker_on_a_light_one() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let style = Style::for_appearance(
                appearance,
                "Menlo".into(),
                px(ACTUAL_TEXT_SIZE * 0.5),
                px(ACTUAL_TEXT_SIZE),
            );
            let paper = style.palette.paper;
            for colour in Colour::OFFERED {
                let tint = style.highlight_tint(colour);
                let (plain, picked) = (paper.blend(tint), picked_swatch(tint, paper, appearance));
                assert_eq!(picked.a, 1., "{colour:?}: opaque, as it shows on the menu");
                match appearance {
                    Appearance::Dark => assert!(brightness(picked) > brightness(plain), "{colour:?}"),
                    Appearance::Light => assert!(brightness(picked) < brightness(plain), "{colour:?}"),
                }
                let ratio = contrast_ratio(plain, picked);
                assert!(
                    (1.05..2.).contains(&ratio),
                    "{appearance:?} {colour:?}: contrast {ratio}, seen but not loud"
                );
            }
        }
    }
}
