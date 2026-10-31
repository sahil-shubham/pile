//! The title bar's buttons (`docs/research/icons.md` §3.2, §3.5), Lucide icons (`crate::icon`):
//!
//! - **Sidebar, back, forward** right of the window buttons, on every page. Sidebar does what
//!   ⌘⇧L does and is in ink while the sidebar shows; back and forward do what ⌘[ and ⌘] do. With
//!   nothing to go back or forward to, one is fainter and doesn't answer the pointer or a click
//!   (a press there moves the window, as the rest of the bar does; a double click there doesn't
//!   zoom it: no button does).
//! - **Share** at the right, on any page pile would share (a day page, a note or a stem), doing
//!   what File → Share… and ⌘⇧S do, with a small accent dot once the page is shared.
//!
//! Muted like the dim week strip, they come up to full strength under the pointer the same way
//! (`fade`), with a tooltip naming them and their key, and an accessibility label. A mouse's back
//! and forward buttons and the trackpad's swipes go back and forward too (`swipe`).
//!
//! The iPhone (touch mode) has the sidebar button at the left and Share at the right, 44 pt
//! targets with 18 pt glyphs, muted (there's no pointer to light them) and tinted while pressed;
//! no back or forward (no room, and the edge swipe belongs to the panel).

use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, MouseButton, Pixels, Render, Role, SharedString, Stateful, Toggled,
    Window, div, px,
};

use super::fade::{Fade, mix};
use super::{Pad, Shown, is_markdown};
use crate::icon::{Icon, icon, icon_in_text_colour};
use crate::style::Style;
use crate::touch;

/// The window buttons' width from where they start (`Space::window_buttons`): AppKit's three
/// 14 pt circles, 9 pt apart, as measured from AppKit's own buttons on 2026-10-30. gpui moves
/// them but keeps AppKit's spacing; pile doesn't ask AppKit for it.
const WINDOW_BUTTONS: Pixels = px(60.);
/// Between the window buttons and the sidebar button, and after forward.
const GAP: Pixels = px(10.);
/// Between the sidebar button and back.
const SIDEBAR_GAP: Pixels = px(6.);
/// A button's square, and its glyph's.
const BUTTON: Pixels = px(22.);
const GLYPH: Pixels = px(16.);
/// The shared dot's size, and its inset from the button's top right corner.
const DOT: Pixels = px(5.);
const DOT_INSET: Pixels = px(2.);
/// Touch mode: the glyph in a finger's square (`touch::ROW`), and the square's inset from the
/// bar's ends, which puts the glyph about `space.chrome` in.
const TOUCH_GLYPH: Pixels = px(18.);
const TOUCH_INSET: Pixels = px(4.);

/// The buttons' brightness under the pointer.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Nav {
    fades: [Fade; 4],
}

/// The buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Sidebar,
    Back,
    Forward,
    Share,
}

impl Control {
    fn index(self) -> usize {
        self as usize
    }

    fn id(self) -> &'static str {
        match self {
            Control::Sidebar => "toggle-sidebar",
            Control::Back => "go-back",
            Control::Forward => "go-forward",
            Control::Share => "share-button",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Control::Sidebar => Icon::Sidebar,
            Control::Back => Icon::Back,
            Control::Forward => Icon::Forward,
            Control::Share => Icon::Share,
        }
    }

    /// Its key, as accessibility names it.
    fn keys(self) -> &'static str {
        match self {
            Control::Sidebar => "Command+Shift+L",
            Control::Back => "Command+BracketLeft",
            Control::Forward => "Command+BracketRight",
            Control::Share => "Command+Shift+S",
        }
    }
}

/// Where the Mac's buttons start, from the window's left edge.
fn left(style: &Style) -> Pixels {
    style.space.window_buttons.x + WINDOW_BUTTONS + GAP
}

/// What the title bar keeps clear on each side of its centred title: the window buttons and
/// the three after them on the Mac, a finger's button on the iPhone, so the title (the week
/// strip on a day page) never runs under them.
pub(super) fn room_beside(style: &Style, touch: bool) -> Pixels {
    if touch {
        TOUCH_INSET + touch::ROW
    } else {
        left(style) + BUTTON * 3. + SIDEBAR_GAP + GAP
    }
}

impl Pad {
    /// What the buttons' brightness is now: the title bar is drawn again when it changes.
    pub(super) fn nav_state(&self) -> Nav {
        self.nav
    }

    /// Whether the page shown is one pile would share: a day page, or a Markdown file in the pile
    /// (a note or a stem).
    pub(super) fn shareable(&self) -> bool {
        match &self.shown {
            Some(Shown::Day(_)) => true,
            Some(Shown::File(path)) => self.pile.contains(path) && is_markdown(path),
            None => false,
        }
    }

    /// The left of the title bar: sidebar, back and forward on the Mac, the sidebar button on
    /// the iPhone. Asks for the next frame only while one is fading.
    pub(super) fn render_nav(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        if touch::enabled(cx) {
            return div()
                .absolute()
                .top_0()
                .left(TOUCH_INSET)
                .h_full()
                .flex()
                .items_center()
                .child(self.touch_button(Control::Sidebar, style, cx));
        }
        let now = cx.background_executor().now();
        let sidebar = self.button(
            Control::Sidebar,
            true,
            self.sidebar_open,
            now,
            style,
            window,
            cx,
        );
        let back = self.button(
            Control::Back,
            !self.back.is_empty(),
            false,
            now,
            style,
            window,
            cx,
        );
        let forward = self.button(
            Control::Forward,
            !self.forward.is_empty(),
            false,
            now,
            style,
            window,
            cx,
        );
        // Placed, not flowed: a flex row centring three buttons is laid out again with every
        // whole-window draw, and the bar's height and the buttons' sizes are known.
        div()
            .absolute()
            .top((style.space.titlebar - BUTTON) / 2.)
            .left(left(style))
            .child(sidebar)
            .child(back.absolute().top_0().left(BUTTON + SIDEBAR_GAP))
            .child(forward.absolute().top_0().left(BUTTON * 2. + SIDEBAR_GAP))
    }

    /// Share, for the title bar's right, on a page pile would share (`shareable`); none on anything else.
    pub(super) fn render_share(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.shareable() {
            return None;
        }
        let (button, inset) = if touch::enabled(cx) {
            // Its glyph as far in from the right as the sidebar's is from the left.
            let button = self
                .touch_button(Control::Share, style, cx)
                .mr(TOUCH_INSET - style.space.chrome);
            (button, (touch::ROW - TOUCH_GLYPH) / 2. - DOT / 2.)
        } else {
            let now = cx.background_executor().now();
            let button = self.button(Control::Share, true, false, now, style, window, cx);
            (button, DOT_INSET)
        };
        let accent = style.palette.accent;
        Some(button.relative().when(self.shared, |button| {
            button.child(
                div()
                    .id("shared-dot")
                    .debug_selector(|| "shared-dot".to_owned())
                    .absolute()
                    .top(inset)
                    .right(inset)
                    .size(DOT)
                    .rounded_full()
                    .bg(accent),
            )
        }))
    }

    /// What a button says in its tooltip, and to accessibility.
    fn tip(&self, control: Control) -> (&'static str, &'static str) {
        match control {
            Control::Sidebar if self.sidebar_open => ("Hide Sidebar  ⌘⇧L", "Hide Sidebar"),
            Control::Sidebar => ("Show Sidebar  ⌘⇧L", "Show Sidebar"),
            Control::Back => ("Back  ⌘[", "Back"),
            Control::Forward => ("Forward  ⌘]", "Forward"),
            Control::Share if self.shared => ("Shared · Share…  ⌘⇧S", "Share (shared)"),
            Control::Share => ("Share…  ⌘⇧S", "Share"),
        }
    }

    /// A Mac button: muted, brightening under the pointer; in ink while `lit` (the sidebar
    /// showing); faint and dead unless it `can` act.
    #[allow(clippy::too_many_arguments)]
    fn button(
        &self,
        control: Control,
        can: bool,
        lit: bool,
        now: std::time::Instant,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = style.palette;
        let (level, fading) = self.nav.fades[control.index()].level(now);
        let level = if can { level } else { 0. };
        let colour = if !can {
            p.faint.opacity(0.6)
        } else if lit {
            p.ink
        } else {
            mix(p.muted, p.ink, level)
        };
        let (tip, label) = self.tip(control);
        let family = style.type_.body_family.clone();
        let id = control.id();
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .size(BUTTON)
            // The glyph centred by the padding rather than a flex box: the same place, laid out
            // for less with every whole-window draw.
            .p((BUTTON - GLYPH) / 2.)
            .rounded(px(5.))
            .role(Role::Button)
            .aria_label(label)
            .aria_keyshortcuts(control.keys())
            .when(control == Control::Sidebar, |d| {
                d.aria_toggled(if lit { Toggled::True } else { Toggled::False })
            })
            .when(!can, |d| d.aria_description("Nothing to go to"))
            .when(level > 0., |d| d.bg(p.faint.opacity(0.22 * level)))
            .child(icon(control.icon(), GLYPH, colour))
            .tooltip(move |_, cx| {
                let family = family.clone();
                cx.new(|_| KeyTip {
                    text: tip.into(),
                    family,
                })
                .into()
            })
            // Still the pointer's while unusable, so it dims if it was lit; nothing else.
            .on_hover(
                cx.listener(move |this, hovered: &bool, _, cx| {
                    this.hover_nav(control, *hovered, cx)
                }),
            )
            // A button, not the title bar: pressing it doesn't move the window. An unusable one
            // lets a press through to move it, never a double click's second (no icon zooms the
            // window, even one back or forward used up under the first click).
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                if can || event.click_count > 1 {
                    cx.stop_propagation();
                }
            })
            .when(can, |d| {
                d.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.press(control, window, cx)
                }))
            })
            .when(fading && can, |d| {
                window.request_animation_frame();
                d
            })
    }

    /// An iPhone button: a finger's square, muted, tinted while pressed.
    fn touch_button(
        &self,
        control: Control,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = style.palette;
        let (_, label) = self.tip(control);
        let id = control.id();
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .size(touch::ROW)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .role(Role::Button)
            .aria_label(label)
            .when(control == Control::Sidebar, |d| {
                d.aria_toggled(if self.sidebar_open {
                    Toggled::True
                } else {
                    Toggled::False
                })
            })
            .text_color(p.muted)
            .active(move |d| d.text_color(p.ink).bg(p.faint.opacity(0.22)))
            .child(icon_in_text_colour(control.icon(), TOUCH_GLYPH))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(
                cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.press(control, window, cx)
                }),
            )
    }

    /// A button's click.
    fn press(&mut self, control: Control, window: &mut Window, cx: &mut Context<Self>) {
        match control {
            Control::Sidebar => self.toggle_sidebar(window, cx),
            Control::Back => self.go_back(window, cx),
            Control::Forward => self.go_forward(window, cx),
            Control::Share => self.share_note(window, cx),
        }
    }

    /// The pointer came onto a button or left it: it brightens or dims from where it is now.
    fn hover_nav(&mut self, control: Control, hovered: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.nav.fades[control.index()].toward(hovered, now, cx.reduce_motion());
        cx.notify();
    }
}

/// A button's tooltip: what it does and its key.
struct KeyTip {
    text: SharedString,
    family: SharedString,
}

impl Render for KeyTip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx);
        let p = style.palette;
        div()
            .font_family(self.family.clone())
            .text_size(style.type_.small_size)
            .text_color(p.ink)
            .bg(p.paper)
            .border_1()
            .border_color(p.faint)
            .rounded(px(5.))
            .px(px(6.))
            .py(px(2.))
            .child(self.text.clone())
    }
}
