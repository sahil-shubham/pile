//! pile's style system: one set of tokens (colour, type, space) per appearance. Every view reads
//! `Style::get(cx)`; nothing hard-codes a colour or size.
//!
//! The tokens are also projected into gpui-base's theme, so base controls (and the editor's
//! selection and caret) follow the same palette.

use std::sync::Arc;

use gpui_kit::base::Theme;
use gpui_kit::base::ThemeAppearance;
use gpui_kit::base::input::{EditorState, HighlightStyleResolver, InputEditorStyle};
use gpui_kit::{
    App, Context, FontStyle, FontWeight, Global, HighlightStyle, Hsla, Pixels, Point, SharedString,
    StrikethroughStyle, Window, WindowAppearance, point, px, rgb,
};

use crate::markdown::Role;

/// Resolves markdown roles to styles for the editor.
pub struct MarkdownStyles(Vec<(Role, HighlightStyle)>);

impl HighlightStyleResolver for MarkdownStyles {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        self.0
            .iter()
            .find(|(role, _)| role.name() == name)
            .map(|(_, style)| *style)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl From<WindowAppearance> for Appearance {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
            WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        }
    }
}

/// Colour roles. Named by what they do, not where they're used.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The page.
    pub paper: Hsla,
    /// Writing.
    pub ink: Hsla,
    /// Secondary text: notices, the save indicator.
    pub muted: Hsla,
    /// Barely there: markdown markers, rules.
    pub faint: Hsla,
    /// Links, the caret, focus.
    pub accent: Hsla,
    pub selection: Hsla,
    /// Problems that need attention.
    pub danger: Hsla,
    /// Image references in the page: their own colour, apart from prose, links and headings.
    pub image: Hsla,
    /// The text a thread hangs from: a highlighter's amber, under the text, far in hue from the
    /// selection's blue so the two never read as each other (highlights of your own get colours
    /// you choose).
    pub thread: Hsla,
}

#[derive(Clone, Debug)]
pub struct Typography {
    /// One monospaced family for everything on the page: every character is the same width, so
    /// the column is a count of characters and Vim's block caret is one cell. The first of
    /// `FAMILIES` installed.
    pub body_family: SharedString,
    /// The page's text size (`TEXT_SIZES`), and of what reads as the page: a thread's card, the
    /// picker, the `[[` list.
    pub body_size: Pixels,
    /// Line height as a multiple of the font size.
    pub line_height: f32,
    /// Small chrome: the title, notices, the sidebar, hints. The same at every text size.
    pub small_size: Pixels,
    /// pile's own forms (Settings, the agent's setup, the phone's panel), whose fields are sized
    /// for it: the actual size, whatever the page's is.
    pub ui_size: Pixels,
}

/// The page's text sizes in points, smallest to biggest: View → Bigger and Smaller step through
/// them, and stop at either end.
pub const TEXT_SIZES: [f32; 10] = [12., 13., 14., 15., 16., 18., 20., 22., 24., 28.];

/// The page's size in points (xydark's): View → Actual Size.
pub const ACTUAL_TEXT_SIZE: f32 = 16.;

/// The page's font, in order of preference: Iosevka (Sahil's xydark Typora theme, installed in
/// `~/Library/Fonts`), then Menlo, which every Mac has. Installed fonts only; pile bundles none.
pub const FAMILIES: [&str; 2] = ["Iosevka", "Menlo"];

/// The writing column by window width: (from this window width, column). Typora's steps, read off
/// its Night theme on screen: 854 px, 964 from 1400 px windows, 1140 from 1800 (`#write`
/// max-width 914 / 1024 / 1200 less 30 px padding a side). In Iosevka at 16 px that's 106, 120
/// and 142 characters; at other text sizes the column scales with the type (`Space::scale`), so
/// a line holds as many characters, as far as the window has room.
pub const COLUMNS: [(Pixels, Pixels); 3] = [
    (px(0.), px(854.)),
    (px(1400.), px(964.)),
    (px(1800.), px(1140.)),
];

#[derive(Clone, Copy, Debug)]
pub struct Space {
    /// The width of one character of the page's font, at the page's text size.
    pub cell: Pixels,
    /// The page's text size over `ACTUAL_TEXT_SIZE`, the size `COLUMNS` was read at.
    pub scale: f32,
    /// The narrowest the page gets before the sidebar folds away.
    pub min_page: Pixels,
    /// Space between the title bar and the first line.
    pub top: Pixels,
    /// Minimum space beside the column in a narrow window.
    pub side: Pixels,
    /// Inset of small chrome (notices, a failed save) from the window edge.
    pub chrome: Pixels,
    /// Height of pile's own title bar, which also holds the window buttons.
    pub titlebar: Pixels,
    /// Where the window buttons sit, from the window's top-left corner.
    pub window_buttons: Point<Pixels>,
    /// Width of the sidebar.
    pub sidebar: Pixels,
}

/// The caret: steady (no blinking) and thin. Vim's Normal-mode block is sized from the text it
/// covers (`pad::paint_block_caret`).
#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub blink: bool,
    pub thin: Pixels,
}

#[derive(Clone, Debug)]
pub struct Style {
    pub appearance: Appearance,
    pub palette: Palette,
    pub type_: Typography,
    pub space: Space,
    pub caret: Caret,
}

impl Global for Style {}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

impl Style {
    pub fn for_appearance(
        appearance: Appearance,
        family: SharedString,
        cell: Pixels,
        text_size: Pixels,
    ) -> Self {
        let palette = match appearance {
            Appearance::Light => Palette {
                paper: hex(0xFBFAF7),
                ink: hex(0x1F1D1A),
                muted: hex(0x77736B),
                faint: hex(0xB4AFA6),
                accent: hex(0x2F6AA3),
                selection: hex(0x2F6AA3).opacity(0.18),
                danger: hex(0xB3261E),
                image: hex(0x7A5BB0),
                thread: hex(0xE0A030).opacity(0.26),
            },
            Appearance::Dark => Palette {
                paper: hex(0x1B1A18),
                ink: hex(0xE8E5DF),
                muted: hex(0x9A958C),
                faint: hex(0x5E5A54),
                accent: hex(0x86AEDB),
                selection: hex(0x86AEDB).opacity(0.28),
                danger: hex(0xF2867C),
                image: hex(0xB7A3E0),
                thread: hex(0xD9A441).opacity(0.22),
            },
        };
        Style {
            appearance,
            palette,
            type_: Typography {
                body_family: family,
                body_size: text_size,
                line_height: 1.65,
                small_size: px(12.),
                ui_size: px(ACTUAL_TEXT_SIZE),
            },
            space: Space {
                cell,
                scale: text_size / px(ACTUAL_TEXT_SIZE),
                min_page: px(360.),
                top: px(28.),
                side: px(32.),
                chrome: px(14.),
                titlebar: px(40.),
                window_buttons: point(px(16.), px(14.)),
                sidebar: px(240.),
            },
            caret: Caret {
                blink: false,
                thin: px(2.),
            },
        }
    }

    pub fn get(cx: &App) -> &Style {
        cx.global::<Style>()
    }

    /// Applies everything the editor takes from the style: colours, markdown styles, the caret.
    pub fn apply_to(&self, editor: &mut EditorState, cx: &mut Context<EditorState>) {
        editor.set_editor_style(self.editor());
        editor.set_cursor_blink(self.caret.blink, cx);
        editor.set_cursor_width(self.caret.thin, cx);
    }

    /// The editor's colours and markdown styles. Text colour, font and line height come from the
    /// surrounding element.
    pub fn editor(&self) -> InputEditorStyle {
        InputEditorStyle {
            foreground: self.palette.ink,
            muted_foreground: self.palette.muted,
            background: self.palette.paper,
            border: self.palette.faint,
            selection: self.palette.selection,
            caret: self.palette.accent,
            highlight_styles: Arc::new(self.markdown()),
            ..InputEditorStyle::default()
        }
    }

    /// How each markdown role looks. Markers are quiet; nothing changes size.
    pub fn markdown(&self) -> MarkdownStyles {
        let p = &self.palette;
        let struck = StrikethroughStyle {
            thickness: px(1.),
            color: Some(p.muted),
        };
        let tint = p.faint.opacity(0.22);
        MarkdownStyles(vec![
            (Role::Marker, HighlightStyle::color(p.faint)),
            (
                Role::Heading,
                HighlightStyle {
                    font_weight: Some(FontWeight::BOLD),
                    ..HighlightStyle::color(p.accent)
                },
            ),
            (Role::Strong, FontWeight::BOLD.into()),
            (Role::Emphasis, FontStyle::Italic.into()),
            (
                Role::Strike,
                HighlightStyle {
                    strikethrough: Some(struck),
                    ..HighlightStyle::color(p.muted)
                },
            ),
            (
                Role::Code,
                HighlightStyle {
                    background_color: Some(tint),
                    ..Default::default()
                },
            ),
            (
                Role::CodeBlock,
                HighlightStyle {
                    background_color: Some(p.faint.opacity(0.12)),
                    ..Default::default()
                },
            ),
            (Role::Link, HighlightStyle::color(p.accent)),
            (Role::Url, HighlightStyle::color(p.faint)),
            // An image reference: the name in the image colour, its syntax and path the same colour,
            // quieter. Not faint like markers, so the line reads as a picture, not a sentence. The
            // quieter colour is mixed against the page up front: a see-through colour would be
            // blended into the text colour instead and come out grey.
            (Role::Image, HighlightStyle::color(p.image)),
            (
                Role::ImageSource,
                HighlightStyle::color(p.paper.blend(p.image.opacity(0.55))),
            ),
            // A quote is still reading matter: near-ink, so a long quoted paragraph stays legible.
            (Role::Quote, HighlightStyle::color(p.ink.opacity(0.78))),
            // Frontmatter is data: muted, never bold or coloured like a heading.
            (Role::Meta, HighlightStyle::color(p.muted)),
            (
                Role::Done,
                HighlightStyle {
                    strikethrough: Some(struck),
                    ..HighlightStyle::color(p.muted)
                },
            ),
        ]
        .into_iter()
        .chain(crate::highlight::Colour::ALL.map(|colour| {
            (
                Role::highlight(colour),
                HighlightStyle {
                    background_color: Some(self.highlight_tint(colour)),
                    ..Default::default()
                },
            )
        }))
        .collect())
    }

    /// What a highlight in `colour` is painted with: Highlightr's colour, 65% opaque as it writes
    /// them, on a light page. On a dark page the pastel would wash out the light text, so it's a
    /// quieter wash behind it.
    pub fn highlight_tint(&self, colour: crate::highlight::Colour) -> Hsla {
        let alpha = match self.appearance {
            Appearance::Light => 0.65,
            Appearance::Dark => 0.30,
        };
        hex(colour.rgb()).opacity(alpha)
    }

    fn project(&self, cx: &mut App) {
        let theme = Theme::global_mut(cx);
        theme.appearance = match self.appearance {
            Appearance::Light => ThemeAppearance::Light,
            Appearance::Dark => ThemeAppearance::Dark,
        };
        let colors = &mut theme.tokens.colors;
        colors.background = self.palette.paper;
        colors.foreground = self.palette.ink;
        colors.surface = self.palette.paper;
        colors.surface_foreground = self.palette.ink;
        colors.muted_foreground = self.palette.muted;
        colors.border = self.palette.faint;
        // Base's `primary` is pile's accent (links, focus); base's `accent` is a quiet tint behind
        // things (inline code in answers, hovered rows), the same tint as code in the page.
        colors.primary = self.palette.accent;
        colors.accent = self.palette.faint.opacity(0.22);
        colors.accent_foreground = self.palette.ink;
        colors.ring = self.palette.accent;
        colors.selection = self.palette.selection;
        colors.destructive = self.palette.danger;
    }
}

/// Installs the style for the system's current appearance, at the actual text size. Call after
/// `gpui_kit::base::init`.
pub fn init(cx: &mut App) {
    set(Appearance::from(cx.window_appearance()), cx);
}

/// Switches to `appearance` if it differs from the current style. Returns whether it changed.
pub fn set(appearance: Appearance, cx: &mut App) -> bool {
    let current = cx.try_global::<Style>();
    if current.is_some_and(|s| s.appearance == appearance) {
        return false;
    }
    let (family, cell, size) = match current {
        Some(s) => (s.type_.body_family.clone(), s.space.cell, s.type_.body_size),
        None => {
            let (family, cell) = measure(cx);
            (family, cell, px(ACTUAL_TEXT_SIZE))
        }
    };
    install(Style::for_appearance(appearance, family, cell, size), cx);
    true
}

/// Sets the page's text size, in every window. Returns whether it changed. A size set by hand in
/// `.pile/settings.json` is kept within `TEXT_SIZES`.
pub fn set_text_size(size: f32, cx: &mut App) -> bool {
    let size = if size.is_finite() {
        size.clamp(TEXT_SIZES[0], TEXT_SIZES[TEXT_SIZES.len() - 1])
    } else {
        ACTUAL_TEXT_SIZE
    };
    let current = Style::get(cx);
    let size = px(size);
    if current.type_.body_size == size {
        return false;
    }
    // The same family, its characters as much wider as the type is bigger (a font's advances
    // scale with its size).
    let family = current.type_.body_family.clone();
    let cell = current.space.cell * (size / current.type_.body_size);
    let style = Style::for_appearance(current.appearance, family, cell, size);
    install(style, cx);
    cx.refresh_windows();
    true
}

/// The text size a step bigger or smaller than `size` in `TEXT_SIZES`, or `None` past that end. A
/// size between steps (set by hand in `.pile/settings.json`) goes to the nearest step that way.
pub fn step_text_size(size: f32, bigger: bool) -> Option<f32> {
    if bigger {
        TEXT_SIZES.into_iter().find(|s| *s > size)
    } else {
        TEXT_SIZES.into_iter().rev().find(|s| *s < size)
    }
}

fn install(style: Style, cx: &mut App) {
    style.project(cx);
    cx.set_global(style);
}

impl Space {
    /// The writing column for a window `width` wide (`COLUMNS`), in whole characters, before it's
    /// fitted to the page.
    pub fn column(&self, width: Pixels) -> Pixels {
        let column = COLUMNS
            .iter()
            .rev()
            .find(|(from, _)| width >= *from)
            .map_or(COLUMNS[0].1, |(_, column)| *column);
        self.cells(column * self.scale)
    }

    /// `width` rounded down to whole characters.
    pub fn cells(&self, width: Pixels) -> Pixels {
        self.cell * (width / self.cell).floor()
    }
}

/// The first installed family of `FAMILIES`, and the width of one of its characters at the actual
/// text size.
fn measure(cx: &App) -> (SharedString, Pixels) {
    let size = px(ACTUAL_TEXT_SIZE);
    let text = cx.text_system();
    for family in FAMILIES {
        // A missing family resolves to GPUI's fallback, whose family name differs.
        let id = text.resolve_font(&gpui_kit::font(family));
        let found = text.get_font_for_id(id).is_some_and(|f| f.family == family);
        if found && let Ok(advance) = text.ch_advance(id, size) {
            return (family.into(), advance);
        }
    }
    // No font found at all (not on a Mac): the system's, at Iosevka's half-em advance.
    (".SystemUIFont".into(), size * 0.5)
}

/// Follows the window's appearance (light/dark) as the system changes it.
pub fn follow_window(window: &Window, cx: &mut App) -> bool {
    set(Appearance::from(window.appearance()), cx)
}
