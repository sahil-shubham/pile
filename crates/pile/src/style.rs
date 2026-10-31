//! pile's style system: one set of tokens (colour, type, space) per appearance. Every view reads
//! `Style::get(cx)`; nothing hard-codes a colour or size.
//!
//! The tokens are also projected into gpui-base's theme, so base controls (the picker's and
//! settings' fields) follow the same palette; the page's editor takes them as an `EditorStyle`.

use gpui_kit::base::Theme;
use gpui_kit::base::ThemeAppearance;
use gpui_kit::base::input::HighlightStyleResolver;
use gpui_kit::{
    App, FontStyle, FontWeight, Global, HighlightStyle, Hsla, Pixels, Point, SharedString,
    StrikethroughStyle, UnderlineStyle, Window, WindowAppearance, point, px, rgb,
};
use pile_editor::{Blink, CaretShape, CaretStyle, EditorStyle};
use pile_markdown::ViewMode;

use crate::markdown::Role;

/// Resolves markdown roles to styles, for text pile styles itself (the picker's preview).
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
    /// Behind every find match: a highlighter's yellow, apart from the thread's amber. Ink over
    /// it keeps at least 4.5:1 (light 14.4:1, dark 6.5:1).
    pub find_match: Hsla,
    /// Behind the current match: orange, apart from the other matches, the thread and the
    /// selection, ink over it at least 4.5:1 too (light 9.1:1, dark 6.3:1).
    pub find_current: Hsla,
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
    /// Where the window buttons sit, from the window's top-left corner: AppKit's are 14 pt
    /// circles, so 13 pt down centres them in the 40 pt title bar, on the title's line.
    pub window_buttons: Point<Pixels>,
    /// Width of the sidebar.
    pub sidebar: Pixels,
}

/// The caret: steady (no blinking) and thin. Vim's Normal mode shows it as a block over the
/// character (`CaretShape::Block`).
#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub blink: bool,
    pub thin: Pixels,
    /// Whether the thin caret widens with a heading's size (`thin` at the text size, twice it in
    /// a heading twice as big). Off: one width everywhere, as every reference editor measured
    /// (`docs/research/editor-core/e7/caret.md`).
    pub scales: bool,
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
                find_match: hex(0xFFE640).opacity(0.55),
                find_current: hex(0xFF8A3D).opacity(0.7),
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
                find_match: hex(0xE6D000).opacity(0.3),
                find_current: hex(0xFF7A1A).opacity(0.42),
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
                window_buttons: point(px(16.), px(13.)),
                sidebar: px(240.),
            },
            caret: Caret {
                blink: false,
                thin: px(2.),
                scales: false,
            },
        }
    }

    pub fn get(cx: &App) -> &Style {
        cx.global::<Style>()
    }

    /// How each markdown role looks in text pile styles itself (the picker's preview). Markers
    /// are quiet; nothing changes size. Headings are bold ink, as on the page; links are the
    /// accent and underlined, so a link in a heading shows as one.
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
                    ..HighlightStyle::color(p.ink)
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
            (
                Role::Link,
                HighlightStyle {
                    underline: Some(UnderlineStyle {
                        thickness: px(1.),
                        color: None,
                        wavy: false,
                    }),
                    ..HighlightStyle::color(p.accent)
                },
            ),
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
        self.tint(colour.rgb())
    }

    /// A highlight's `0xRRGGBB` as painted on this appearance's page (`highlight_tint`).
    fn tint(&self, rgb: u32) -> Hsla {
        let alpha = match self.appearance {
            Appearance::Light => 0.65,
            Appearance::Dark => 0.30,
        };
        hex(rgb).opacity(alpha)
    }

    /// The page's look for pile-editor's `MarkdownEditor` (docs/PLAN-editor.md D18, E5), in pile's
    /// fonts and colours. The page (`ViewMode::Page`) sizes its headings on Typora's scale (2,
    /// 1.5, 1.25 em, then the text's size) from pile's text size; source (`ViewMode::Source`) is
    /// one size for everything. Either way headings are bold ink, so size and weight mark them
    /// and the accent means only a link (look.md §17), with quiet markers and a steady thin caret.
    /// The column's width and place stay `Pad::column`'s, so the editor fills its box: no padding,
    /// no maximum width (a window's page gives itself room above its first line,
    /// `Pad::editor_style`).
    pub fn markdown_editor(&self, mode: ViewMode) -> EditorStyle {
        let p = &self.palette;
        let family = self.type_.body_family.clone();
        let size = self.type_.body_size;
        let (heading_sizes, heading_line_height) = match mode {
            ViewMode::Page => ([size * 2., size * 1.5, size * 1.25, size, size, size], 1.4),
            ViewMode::Source => ([size; 6], self.type_.line_height),
        };
        EditorStyle {
            font_family: family.clone(),
            code_font_family: family,
            body_size: size,
            code_size: size,
            line_height: self.type_.line_height,
            heading_sizes,
            heading_line_height,
            heading_weight: FontWeight::BOLD,
            text: p.ink,
            heading: p.ink,
            muted: p.muted,
            background: p.paper,
            marker: p.faint,
            link: p.accent,
            url: p.faint,
            image: p.image,
            quote_text: p.ink.opacity(0.78),
            quote_bar: p.faint,
            code_text: p.ink,
            code_background: p.faint.opacity(0.22),
            code_classes: pile_editor::code_colours(self.appearance == Appearance::Dark),
            highlights: pile_markdown::Colour::ALL.map(|colour| self.tint(colour.rgb())),
            done_task: p.muted,
            list_marker: p.faint,
            // Drawn at the editor's size, not Iosevka's `•` (a third of the x-height, "very small", Sahil
            // 2026-10-25).
            bullet_size: EditorStyle::default().bullet_size,
            rule: p.faint,
            selection: p.selection,
            // The paper at 70 %: ink over it comes out near `faint` in both appearances
            // (`e7/modes-find.md` §1.3).
            focus_veil: p.paper.opacity(0.7),
            // A yellow for every match, orange for the current one, both legible under ink on
            // either page (`Palette::find_match`).
            find_match: p.find_match,
            find_current: p.find_current,
            caret: CaretStyle {
                color: p.accent,
                width: self.caret.thin,
                width_scales: self.caret.scales,
                shape: CaretShape::Bar,
                blink: self.caret.blink.then(Blink::default),
            },
            padding: px(0.),
            padding_top: None,
            max_width: None,
            // A nesting level holds the marker drawn before an item's text in page mode: up to `10.` (three
            // characters) and the editor's gap of 0.4 em, or a task's box. Two characters clipped `1.` at the
            // column's edge (found headful, 2026-10-24).
            indent: self.space.cell * 4.,
            code_padding: self.space.cell,
            table_border: p.faint,
            table_header_background: p.faint.opacity(0.12),
            table_cell_padding: (self.space.cell * 0.75, self.space.cell * 0.3),
        }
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

#[cfg(test)]
mod tests {
    use pile_markdown::decoration::LineKind;

    use super::*;

    fn style(appearance: Appearance, size: f32) -> Style {
        let cell = px(size * 0.5);
        Style::for_appearance(appearance, "Iosevka".into(), cell, px(size))
    }

    #[test]
    fn every_token_maps_to_the_markdown_editor_in_both_appearances() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let s = style(appearance, ACTUAL_TEXT_SIZE);
            let p = s.palette;
            let e = s.markdown_editor(ViewMode::Source);
            assert_eq!(e.background, p.paper);
            assert_eq!(e.text, p.ink);
            assert_eq!(e.code_text, p.ink);
            assert_eq!(e.quote_text, p.ink.opacity(0.78));
            assert_eq!(e.muted, p.muted);
            assert_eq!(e.done_task, p.muted);
            for faint in [e.marker, e.url, e.list_marker, e.rule, e.quote_bar] {
                assert_eq!(faint, p.faint);
            }
            assert_eq!(e.code_background, p.faint.opacity(0.22));
            assert_eq!(e.heading, p.ink, "headings in ink: the accent is for links");
            assert_eq!(e.link, p.accent);
            assert_eq!(e.caret.color, p.accent);
            assert_eq!(e.selection, p.selection);
            assert_eq!(e.image, p.image);
            // Every highlight colour as today's editor paints it, in pile-markdown's order.
            for (i, colour) in pile_markdown::Colour::ALL.into_iter().enumerate() {
                let pile = crate::highlight::Colour::nearest(colour.rgb());
                assert_eq!(pile.rgb(), colour.rgb());
                assert_eq!(e.highlights[i], s.highlight_tint(pile));
            }
            // Type: one family, one size in source, bold headings.
            assert_eq!(e.font_family, s.type_.body_family);
            assert_eq!(e.code_font_family, s.type_.body_family);
            assert_eq!(e.line_height, s.type_.line_height);
            assert_eq!(e.heading_line_height, s.type_.line_height);
            assert_eq!(e.heading_weight, FontWeight::BOLD);
            // The page is the same but for its headings' sizes.
            let page = s.markdown_editor(ViewMode::Page);
            assert_eq!(
                EditorStyle { heading_sizes: e.heading_sizes, heading_line_height: e.heading_line_height, ..page },
                e
            );
            // Pile places the column; the editor fills its box.
            assert_eq!(e.padding, px(0.));
            assert_eq!(e.padding_top, None);
            assert_eq!(e.max_width, None);
            assert_eq!(e.indent, s.space.cell * 4.);
            assert_eq!(e.code_padding, s.space.cell);
        }
    }

    #[test]
    fn light_and_dark_map_to_different_pages() {
        let light = style(Appearance::Light, ACTUAL_TEXT_SIZE).markdown_editor(ViewMode::Page);
        let dark = style(Appearance::Dark, ACTUAL_TEXT_SIZE).markdown_editor(ViewMode::Page);
        assert_ne!(light.background, dark.background);
        assert_ne!(light.text, dark.text);
        assert_ne!(light.highlights, dark.highlights);
        // A dark page's highlights are a quieter wash.
        assert!(dark.highlights.iter().all(|h| h.a < light.highlights[0].a));
    }

    #[test]
    fn revealed_markers_read_on_every_highlight_in_both_appearances() {
        // Sahil, 2026-10-25: a revealed `<mark style=…>` drawn in the faint marker colour on its own
        // green highlight was all but invisible on the dark page.
        use pile_markdown::decoration::{InlineStyle, LineKind, LineStyle};
        let line = LineStyle { kind: LineKind::Paragraph, quote_depth: 0, list_depth: 0 };
        for appearance in [Appearance::Light, Appearance::Dark] {
            for mode in [ViewMode::Page, ViewMode::Source] {
                let e = style(appearance, ACTUAL_TEXT_SIZE).markdown_editor(mode);
                for (i, colour) in pile_markdown::Colour::ALL.into_iter().enumerate() {
                    let behind = pile_editor::composite(e.highlights[i], e.background);
                    for quiet in [InlineStyle::Marker, InlineStyle::Html, InlineStyle::Url] {
                        let run = e.text_run(line, &[InlineStyle::Highlight(colour), quiet], 1);
                        let ratio = pile_editor::contrast_ratio(pile_editor::composite(run.color, behind), behind);
                        assert!(
                            ratio >= pile_editor::MIN_MARKER_CONTRAST,
                            "{appearance:?} {quiet:?} on {colour:?}: {ratio:.2} : 1"
                        );
                    }
                }
            }
        }
    }

    /// Text under a find highlight stays legible (Sahil: "visibility of text under the find
    /// highlight background is abysmal"): ink over every match and over the current one keeps at
    /// least WCAG's 4.5:1 in both appearances, and the current match is apart from the others,
    /// the thread's amber and the selection.
    #[test]
    fn find_highlights_keep_the_text_legible_and_apart() {
        use pile_editor::{composite, contrast_ratio};
        // The largest difference in any channel between two opaque colours.
        let apart = |a: Hsla, b: Hsla| {
            let (a, b) = (a.to_rgb(), b.to_rgb());
            [(a.r - b.r), (a.g - b.g), (a.b - b.b)].map(f32::abs).into_iter().fold(0., f32::max)
        };
        for appearance in [Appearance::Light, Appearance::Dark] {
            let s = style(appearance, ACTUAL_TEXT_SIZE);
            let p = &s.palette;
            let e = s.markdown_editor(ViewMode::Page);
            let [found, current, thread, selection] =
                [e.find_match, e.find_current, p.thread, p.selection].map(|c| composite(c, p.paper));
            for (what, behind) in [("a match", found), ("the current match", current)] {
                let ratio = contrast_ratio(p.ink, behind);
                assert!(ratio >= 4.5, "{appearance:?}: ink over {what} at {ratio:.2} : 1");
            }
            for (what, other) in [("the other matches", found), ("the thread", thread), ("the selection", selection)] {
                assert!(apart(current, other) > 0.1, "{appearance:?}: the current match looks like {what}");
            }
            assert!(apart(found, thread) > 0.05, "{appearance:?}: a match looks like the thread");
        }
    }

    #[test]
    fn the_caret_is_steady_and_thin_unless_the_style_blinks() {
        let mut s = style(Appearance::Light, ACTUAL_TEXT_SIZE);
        let caret = s.markdown_editor(ViewMode::Page).caret;
        assert_eq!(caret.width, px(2.));
        assert!(!caret.width_scales, "one width at every size");
        assert_eq!(caret.shape, CaretShape::Bar);
        assert_eq!(caret.blink, None);
        s.caret.scales = true;
        assert!(s.markdown_editor(ViewMode::Page).caret.width_scales);
        s.caret.blink = true;
        assert_eq!(s.markdown_editor(ViewMode::Page).caret.blink, Some(Blink::default()));
    }

    #[test]
    fn every_text_size_step_maps_and_headings_scale_with_it() {
        // Bigger from the smallest visits every step; Smaller from the biggest comes back.
        let mut sizes = vec![TEXT_SIZES[0]];
        while let Some(next) = step_text_size(*sizes.last().unwrap(), true) {
            sizes.push(next);
        }
        assert_eq!(sizes, TEXT_SIZES);
        let mut down = vec![TEXT_SIZES[TEXT_SIZES.len() - 1]];
        while let Some(next) = step_text_size(*down.last().unwrap(), false) {
            down.push(next);
        }
        down.reverse();
        assert_eq!(down, TEXT_SIZES);

        let mut last_height = px(0.);
        for size in TEXT_SIZES {
            let e = style(Appearance::Dark, size).markdown_editor(ViewMode::Source);
            assert_eq!(e.body_size, px(size));
            assert_eq!(e.code_size, px(size));
            assert_eq!(e.heading_sizes, [px(size); 6], "source: nothing changes size");
            for kind in [LineKind::Paragraph, LineKind::Heading(1), LineKind::Code { fenced: true }] {
                assert_eq!(e.font_size(kind), px(size));
                assert_eq!(e.line_height(kind), (px(size) * 1.65).round());
            }
            let height = e.line_height(LineKind::Paragraph);
            assert!(height > last_height, "{size} pt lines are taller than the step before");
            last_height = height;
            assert_eq!(e.indent, px(size * 0.5) * 4.);
            let page = style(Appearance::Dark, size).markdown_editor(ViewMode::Page);
            assert_eq!(page.font_size(LineKind::Paragraph), px(size));
            assert_eq!(page.font_size(LineKind::Heading(1)), px(size) * 2.);
            assert_eq!(page.font_size(LineKind::Heading(2)), px(size) * 1.5);
            assert_eq!(page.font_size(LineKind::Heading(4)), px(size));
        }
        // View → Actual Size.
        let actual = style(Appearance::Light, ACTUAL_TEXT_SIZE).markdown_editor(ViewMode::Page);
        assert_eq!(actual.body_size, px(16.));
    }
}
