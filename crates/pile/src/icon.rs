//! pile's icons (`docs/research/icons.md`): seven Lucide glyphs at stroke 1.5 (`assets/icons`,
//! with their licence), compiled in and handed straight to `Window::paint_svg`. GPUI rasterizes
//! each once per size into its atlas as an alpha mask and tints it at paint time, so a frame
//! costs one atlas lookup and one sprite per icon: no asset source (the iPhone can't register
//! one), and none of `svg().data(..)`'s hashing and copying of the bytes every frame.

use gpui_kit::{
    App, Bounds, Element, ElementId, GlobalElementId, Hsla, InspectorElementId, IntoElement,
    LayoutId, Pixels, SharedString, TransformationMatrix, Window,
};

/// The icons pile draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// The title bar's sidebar button.
    Sidebar,
    /// Back, and a closed row in the file tree.
    Back,
    Forward,
    /// An open row in the file tree.
    Open,
    Share,
    /// A file in the tree that isn't a page: an image, or anything else.
    Image,
    File,
    /// Copy link, in Share's popover.
    Copy,
    /// Done: the link copied.
    Check,
    /// A spinner, turned while something works (`IconElement::turned`).
    Loader,
}

impl Icon {
    pub const ALL: [Icon; 10] = [
        Icon::Sidebar,
        Icon::Back,
        Icon::Forward,
        Icon::Open,
        Icon::Share,
        Icon::Image,
        Icon::File,
        Icon::Copy,
        Icon::Check,
        Icon::Loader,
    ];

    /// The atlas's name for it: GPUI keeps one raster per name and size.
    pub const fn key(self) -> SharedString {
        SharedString::new_static(match self {
            Icon::Sidebar => "icon:panel-left",
            Icon::Back => "icon:chevron-left",
            Icon::Forward => "icon:chevron-right",
            Icon::Open => "icon:chevron-down",
            Icon::Share => "icon:share",
            Icon::Image => "icon:image",
            Icon::File => "icon:file",
            Icon::Copy => "icon:copy",
            Icon::Check => "icon:check",
            Icon::Loader => "icon:loader-circle",
        })
    }

    pub const fn bytes(self) -> &'static [u8] {
        match self {
            Icon::Sidebar => include_bytes!("../assets/icons/panel-left.svg"),
            Icon::Back => include_bytes!("../assets/icons/chevron-left.svg"),
            Icon::Forward => include_bytes!("../assets/icons/chevron-right.svg"),
            Icon::Open => include_bytes!("../assets/icons/chevron-down.svg"),
            Icon::Share => include_bytes!("../assets/icons/share.svg"),
            Icon::Image => include_bytes!("../assets/icons/image.svg"),
            Icon::File => include_bytes!("../assets/icons/file.svg"),
            Icon::Copy => include_bytes!("../assets/icons/copy.svg"),
            Icon::Check => include_bytes!("../assets/icons/check.svg"),
            Icon::Loader => include_bytes!("../assets/icons/loader-circle.svg"),
        }
    }
}

/// `icon` in a `size` square, tinted `colour`.
pub fn icon(icon: Icon, size: Pixels, colour: impl Into<Hsla>) -> IconElement {
    IconElement {
        icon,
        size,
        colour: Some(colour.into()),
        turn: 0.,
    }
}

/// `icon` in a `size` square, in the text colour where it's painted: it follows its button's
/// `.active(..)` or `.hover(..)` colour without the button being drawn again by hand.
pub fn icon_in_text_colour(icon: Icon, size: Pixels) -> IconElement {
    IconElement {
        icon,
        size,
        colour: None,
        turn: 0.,
    }
}

/// An icon laid out as a fixed square: no interactivity, nothing allocated.
#[derive(Clone, Copy)]
pub struct IconElement {
    icon: Icon,
    size: Pixels,
    colour: Option<Hsla>,
    /// How far it's turned about its centre, in turns (0 to 1).
    turn: f32,
}

impl IconElement {
    /// Turned `turn` of a full turn about its centre, clockwise: a spinner's frame.
    pub fn turned(mut self, turn: f32) -> Self {
        self.turn = turn;
        self
    }
}

impl IntoElement for IconElement {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for IconElement {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui_kit::Style::default();
        style.size.width = self.size.into();
        style.size.height = self.size.into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let colour = self.colour.unwrap_or_else(|| window.text_style().color);
        let matrix = if self.turn == 0. {
            TransformationMatrix::unit()
        } else {
            // About the square's centre, in device pixels, as GPUI's `svg()` turns one.
            let (scale, centre) = (window.scale_factor(), bounds.center());
            TransformationMatrix::unit()
                .translate(centre.scale(scale))
                .rotate(gpui_kit::radians(self.turn * std::f32::consts::TAU))
                .translate(centre.scale(-scale))
        };
        // The bytes are known good (tests below): a failure here could only be the atlas's.
        window
            .paint_svg(
                bounds,
                self.icon.key(),
                Some(self.icon.bytes()),
                matrix,
                colour,
                cx,
            )
            .ok();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use gpui_kit::TestAppContext;

    use super::*;

    #[gpui_kit::test]
    fn every_icon_parses_small_and_without_text(cx: &mut TestAppContext) {
        cx.update(|cx| {
            let renderer = cx.svg_renderer();
            for icon in Icon::ALL {
                let bytes = icon.bytes();
                assert!(renderer.parse_svg(bytes).is_ok(), "{icon:?} parses");
                assert!(bytes.len() < 400, "{icon:?} is {} bytes", bytes.len());
                let text = std::str::from_utf8(bytes).unwrap();
                // No text, so no font database is ever loaded for an icon.
                assert!(!text.contains("<text"), "{icon:?}");
                assert!(text.contains(r#"stroke-width="1.5""#), "{icon:?}");
            }
        });
    }

    #[test]
    fn keys_are_unique() {
        let keys: HashSet<_> = Icon::ALL.iter().map(|i| i.key()).collect();
        assert_eq!(keys.len(), Icon::ALL.len());
    }
}
