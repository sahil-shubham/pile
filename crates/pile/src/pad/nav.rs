//! Back and forward in the title bar: two quiet chevrons right of the window buttons, on every
//! page, doing what ⌘[ and ⌘] do. Muted like the dim week strip, they come up to full strength
//! under the pointer the same way (`fade`); with nothing to go back or forward to, one is fainter
//! and doesn't answer the pointer or a click (a press there moves the window, as the rest of the
//! bar does). Their keys are in a tooltip, and in the Go menu as Back and Forward. Mac only: the
//! iPhone has no window buttons beside them and no pointer to light them. A mouse's back and
//! forward buttons and the trackpad's swipes do the same (`swipe`).

use gpui_kit::prelude::*;
use gpui_kit::{
    ClickEvent, Context, Div, MouseButton, Pixels, Render, SharedString, Window, div, px,
};

use super::Pad;
use super::fade::{Fade, mix};
use crate::style::Style;

/// The window buttons' width from where they start (`Space::window_buttons`): AppKit's three
/// 14 pt circles, 9 pt apart, as measured from AppKit's own buttons on 2026-10-30. gpui moves
/// them but keeps AppKit's spacing; pile doesn't ask AppKit for it.
const WINDOW_BUTTONS: Pixels = px(60.);
/// Between the window buttons and back, and around the pair.
const GAP: Pixels = px(10.);
/// A button's square.
const BUTTON: Pixels = px(22.);

/// Back's and forward's brightness under the pointer.
#[derive(Default)]
pub(super) struct Nav {
    fades: [Fade; 2],
}

/// The two buttons, in order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Back,
    Forward,
}

impl Way {
    fn index(self) -> usize {
        self as usize
    }
}

/// Where the buttons start, from the window's left edge.
fn left(style: &Style) -> Pixels {
    style.space.window_buttons.x + WINDOW_BUTTONS + GAP
}

/// What the title bar keeps clear on each side of its centred title: the window buttons and
/// these two, so the title (the week strip on a day page) never runs under them.
pub(super) fn room_beside(style: &Style) -> Pixels {
    left(style) + BUTTON * 2. + GAP
}

impl Pad {
    /// Back and forward for the title bar (none in touch mode). Asks for the next frame only
    /// while one is fading.
    pub(super) fn render_nav(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if crate::touch::enabled(cx) {
            return None;
        }
        let now = cx.background_executor().now();
        let p = style.palette;
        let family = style.type_.body_family.clone();
        let button =
            |way: Way, cx: &mut Context<Self>| {
                let (glyph, id, tip) = match way {
                    Way::Back => ("‹", "go-back", "Back  ⌘["),
                    Way::Forward => ("›", "go-forward", "Forward  ⌘]"),
                };
                let can = match way {
                    Way::Back => !self.back.is_empty(),
                    Way::Forward => !self.forward.is_empty(),
                };
                let (level, fading) = self.nav.fades[way.index()].level(now);
                let level = if can { level } else { 0. };
                let family = family.clone();
                div()
                    .id(id)
                    .debug_selector(move || id.to_owned())
                    .size(BUTTON)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(5.))
                    .text_size(style.type_.ui_size)
                    .text_color(if can {
                        mix(p.muted, p.ink, level)
                    } else {
                        p.faint.opacity(0.6)
                    })
                    .when(level > 0., |d| d.bg(p.faint.opacity(0.22 * level)))
                    .child(glyph)
                    .tooltip(move |_, cx| {
                        let family = family.clone();
                        cx.new(|_| KeyTip {
                            text: tip.into(),
                            family,
                        })
                        .into()
                    })
                    // Still the pointer's while unusable, so it dims if it was lit; nothing else.
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        this.hover_nav(way, *hovered, cx)
                    }))
                    .when(can, |d| {
                        // A button, not the title bar: pressing it doesn't move the window.
                        d.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, window, cx| match way {
                                    Way::Back => this.go_back(window, cx),
                                    Way::Forward => this.go_forward(window, cx),
                                },
                            ))
                    })
                    .when(fading && can, |d| {
                        window.request_animation_frame();
                        d
                    })
            };
        let back = button(Way::Back, cx);
        let forward = button(Way::Forward, cx);
        Some(
            div()
                .absolute()
                .top_0()
                .left(left(style))
                .h_full()
                .flex()
                .items_center()
                .child(back)
                .child(forward),
        )
    }

    /// The pointer came onto a button or left it: it brightens or dims from where it is now.
    fn hover_nav(&mut self, way: Way, hovered: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.nav.fades[way.index()].toward(hovered, now, cx.reduce_motion());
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
