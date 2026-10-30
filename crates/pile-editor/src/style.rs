//! How the editor looks (D18): fonts, sizes per line kind, colours, the caret, and the column's geometry. The host
//! supplies it; pile maps its own `Style` into it. GPUI types only, so any GPUI app can use the editor.

use std::ops::Range;
use std::time::Duration;

use gpui::{Font, FontStyle, FontWeight, Hsla, Pixels, SharedString, StrikethroughStyle, TextRun, UnderlineStyle, font, px, rgb};
use pile_markdown::Colour;
use pile_markdown::decoration::{InlineStyle, LineKind, LineStyle};
use smallvec::SmallVec;

/// The caret's look (`e3/interaction.md` §2.2, `e7/caret.md`). Both shapes are the line's text height (its font's
/// ascent plus descent) centred in the row, so a heading's caret is as tall as its letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaretStyle {
    pub color: Hsla,
    /// The bar's width (pile's is 2 px, `crates/pile/src/style.rs`).
    pub width: Pixels,
    /// Whether the bar's width grows with the line's text: `width` at the body size, twice it in a heading twice
    /// as big. Off by default, as in TextEdit, Typora, Obsidian and Zed, whose bars keep one width at every size
    /// (`e7/caret.md` §1).
    pub width_scales: bool,
    pub shape: CaretShape,
    /// `None` is a steady caret, which never repaints on its own (pile's default).
    pub blink: Option<Blink>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaretShape {
    Bar,
    /// A solid cell in the caret's colour over the grapheme after the caret, the grapheme drawn on it in the
    /// page's colour (Vim's Normal mode). Where nothing follows on the row (a line's end, an empty line) the cell
    /// is one `0` wide in the line's font.
    Block,
    Hidden,
}

/// A blinking caret's cycle. The default is the system caret's, measured from `NSTextInsertionIndicator`'s
/// animation on macOS 27: about 650 ms on and 350 ms off, counting half of each fade (`e3/interaction.md` §2.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blink {
    pub on: Duration,
    pub off: Duration,
}

impl Default for Blink {
    fn default() -> Self {
        Blink { on: Duration::from_millis(650), off: Duration::from_millis(350) }
    }
}

/// Everything the editor draws with. Sizes are in logical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct EditorStyle {
    pub font_family: SharedString,
    /// Code spans, code blocks, tables in source mode (so their columns line up) and frontmatter.
    pub code_font_family: SharedString,
    pub body_size: Pixels,
    pub code_size: Pixels,
    /// Line height as a multiple of the font size, for body and code lines (pile's is 1.65).
    pub line_height: f32,
    pub heading_sizes: [Pixels; 6],
    pub heading_line_height: f32,
    pub heading_weight: FontWeight,

    pub text: Hsla,
    pub heading: Hsla,
    pub muted: Hsla,
    pub background: Hsla,
    /// Syntax that shows: revealed markers, a definition's label.
    pub marker: Hsla,
    pub link: Hsla,
    pub url: Hsla,
    pub image: Hsla,
    pub quote_text: Hsla,
    pub quote_bar: Hsla,
    pub code_text: Hsla,
    /// Behind code spans and the code block's card.
    pub code_background: Hsla,
    /// Code colours by class, indexed by `CodeClass as usize` (D17). Plain's entry is unused: plain code is `code_text`.
    pub code_classes: [Hsla; 9],
    /// Behind a highlight, one per [`Colour`] in [`Colour::ALL`]'s order.
    pub highlights: [Hsla; 9],
    pub done_task: Hsla,
    /// Bullets, list numbers and the checkbox's outline.
    pub list_marker: Hsla,
    /// A bullet's width as a fraction of the text size (em). It is drawn, not the font's glyph, so it reads the same
    /// in every font: 0.32 em is about 0.6 of a text face's x-height, between Obsidian's (about half the x-height)
    /// and Typora's (about two thirds), where Iosevka's `•` is a third of it and reads as a dot (Sahil, 2026-10-25).
    pub bullet_size: f32,
    pub rule: Hsla,

    /// Painted behind selected text. Selections hug the text, with a space-wide stub for a selected line break
    /// (Typora's look, `e3/interaction.md` §1.4 option b).
    pub selection: Hsla,
    /// Focus mode's veil (D25, `e7/modes-find.md` §1.3): painted over everything outside the caret's block, so it
    /// all fades toward the page in proportion, images and bullets with the text. The page's colour at about 70 %.
    pub focus_veil: Hsla,
    /// Behind every find match on screen (`e7/modes-find.md` §3.5): a highlighter's yellow, the text over it legible.
    pub find_match: Hsla,
    /// Behind the current find match, in place of [`Self::find_match`]: orange, so it reads as the one ⌘G is at.
    pub find_current: Hsla,
    pub caret: CaretStyle,

    /// Space left and right of the text column, and above the first line unless
    /// [`padding_top`](Self::padding_top) says otherwise.
    pub padding: Pixels,
    /// The room above the first line, when it isn't [`padding`](Self::padding): a host whose view reaches up to
    /// its chrome keeps the first line clear of it, while scrolled text runs up to the view's top.
    pub padding_top: Option<Pixels>,
    /// The text column's widest; centred in wider views.
    pub max_width: Option<Pixels>,
    /// The inset per level of quote or list nesting.
    pub indent: Pixels,
    /// Inside a code block's card, around its text.
    pub code_padding: Pixels,

    /// A table grid's rules: its outline, the header's bottom and the lines between rows and columns (D17).
    pub table_border: Hsla,
    /// Behind a table's header row.
    pub table_header_background: Hsla,
    /// Inside a table cell, around its text: horizontal, vertical.
    pub table_cell_padding: (Pixels, Pixels),
}

impl Default for EditorStyle {
    /// pile's light palette (`crates/pile/src/style.rs`) with Typora's heading scale (2, 1.5, 1.25, 1, 1, 1 em).
    fn default() -> Self {
        let hex = |value: u32| -> Hsla { rgb(value).into() };
        let body = px(16.);
        let ink = hex(0x1F1D1A);
        let accent = hex(0x2F6AA3);
        let faint = hex(0xB4AFA6);
        let muted = hex(0x77736B);
        EditorStyle {
            font_family: "Helvetica Neue".into(),
            code_font_family: "Menlo".into(),
            body_size: body,
            code_size: px(14.),
            line_height: 1.65,
            heading_sizes: [body * 2.0, body * 1.5, body * 1.25, body, body, body],
            heading_line_height: 1.4,
            heading_weight: FontWeight::BOLD,
            text: ink,
            heading: ink,
            muted,
            background: hex(0xFBFAF7),
            marker: faint,
            link: accent,
            url: faint,
            image: hex(0x7A5BB0),
            quote_text: ink.opacity(0.78),
            quote_bar: faint.opacity(0.6),
            code_text: ink,
            code_background: faint.opacity(0.16),
            code_classes: crate::highlight::code_colours(false),
            highlights: Colour::ALL.map(|c| hex(c.rgb()).opacity(0.65)),
            done_task: muted,
            list_marker: muted,
            bullet_size: 0.32,
            rule: faint,
            selection: accent.opacity(0.18),
            focus_veil: hex(0xFBFAF7).opacity(0.7),
            find_match: hex(0xFFE640).opacity(0.55),
            find_current: hex(0xFF8A3D).opacity(0.7),
            caret: CaretStyle { color: accent, width: px(2.), width_scales: false, shape: CaretShape::Bar, blink: None },
            padding: px(32.),
            padding_top: None,
            max_width: Some(px(760.)),
            indent: px(28.),
            code_padding: px(12.),
            table_border: faint.opacity(0.7),
            table_header_background: faint.opacity(0.12),
            table_cell_padding: (px(8.), px(4.)),
        }
    }
}

impl EditorStyle {
    pub fn font_size(&self, kind: LineKind) -> Pixels {
        match kind {
            LineKind::Heading(level) => self.heading_sizes[usize::from(level.clamp(1, 6)) - 1],
            LineKind::Code { .. } | LineKind::Table | LineKind::Frontmatter => self.code_size,
            _ => self.body_size,
        }
    }

    /// One line height per kind, whatever the reveal shows (I4).
    pub fn line_height(&self, kind: LineKind) -> Pixels {
        let factor = if matches!(kind, LineKind::Heading(_)) { self.heading_line_height } else { self.line_height };
        (self.font_size(kind) * factor).round()
    }

    /// The smallest line height any kind has: half of it is vertical motion's scan step (`e3/layout.md` §5.2).
    pub fn min_line_height(&self) -> Pixels {
        let kinds = [LineKind::Paragraph, LineKind::Code { fenced: true }];
        let headings = (1..=6).map(LineKind::Heading);
        kinds.into_iter().chain(headings).map(|k| self.line_height(k)).fold(px(f32::MAX), Pixels::min)
    }

    fn is_code(kind: LineKind) -> bool {
        matches!(kind, LineKind::Code { .. } | LineKind::Table | LineKind::Frontmatter)
    }

    /// The font of a line's plain text.
    pub fn base_font(&self, kind: LineKind) -> Font {
        let mut f = font(if Self::is_code(kind) { self.code_font_family.clone() } else { self.font_family.clone() });
        if matches!(kind, LineKind::Heading(_)) {
            f.weight = self.heading_weight;
        }
        f
    }

    /// The left inset of a line's text from the column: one [`indent`](Self::indent) per quote and list level, and
    /// a code card's padding.
    pub fn inset(&self, line: LineStyle) -> Pixels {
        let levels = f32::from(line.quote_depth) + f32::from(line.list_depth);
        let code = if matches!(line.kind, LineKind::Code { .. }) { self.code_padding } else { px(0.) };
        self.indent * levels + code
    }

    /// The room above the document's first line, outside typewriter mode: [`padding_top`](Self::padding_top), else
    /// [`padding`](Self::padding).
    pub fn room_above(&self) -> Pixels {
        self.padding_top.unwrap_or(self.padding)
    }

    /// The run for `len` bytes of a line styled `line` under the inline `styles` (outermost first). A link's text
    /// is underlined as well as coloured, so a link reads as one in a heading or on a highlight, whatever the
    /// line's colour; its syntax and destination, when they show, are not (a marker or URL inside it ends it).
    pub fn text_run(&self, line: LineStyle, styles: &[InlineStyle], len: usize) -> TextRun {
        let mut highlight = None;
        let mut link = false;
        let mut run = TextRun { len, font: self.base_font(line.kind), color: self.text, ..TextRun::default() };
        match line.kind {
            LineKind::Heading(_) => run.color = self.heading,
            LineKind::Code { .. } | LineKind::Table => run.color = self.code_text,
            LineKind::Frontmatter | LineKind::Definitions => run.color = self.muted,
            LineKind::Item { task: Some(true), .. } => {
                run.color = self.done_task;
                run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(self.done_task) });
            }
            _ if line.quote_depth > 0 => run.color = self.quote_text,
            _ => {}
        }
        for style in styles {
            match style {
                InlineStyle::Strong => run.font.weight = FontWeight::BOLD,
                InlineStyle::Emphasis => run.font.style = FontStyle::Italic,
                InlineStyle::Strike => {
                    run.color = self.muted;
                    run.strikethrough = Some(StrikethroughStyle { thickness: px(1.), color: Some(self.muted) });
                }
                InlineStyle::Highlight(colour) => {
                    let i = Colour::ALL.iter().position(|c| c == colour).unwrap_or(0);
                    run.background_color = Some(self.highlights[i]);
                    highlight = Some(self.highlights[i]);
                }
                InlineStyle::Code => {
                    run.font.family = self.code_font_family.clone();
                    run.color = self.code_text;
                    if !Self::is_code(line.kind) {
                        run.background_color = Some(self.code_background);
                    }
                }
                InlineStyle::Math => {
                    run.font.family = self.code_font_family.clone();
                    run.color = self.code_text;
                }
                InlineStyle::Link => {
                    run.color = self.link;
                    link = true;
                }
                InlineStyle::Image => {
                    run.color = self.image;
                    link = false;
                }
                InlineStyle::Url => {
                    run.color = self.url;
                    link = false;
                }
                InlineStyle::Marker => {
                    run.color = self.marker;
                    link = false;
                }
                InlineStyle::Definition | InlineStyle::Html => run.color = self.muted,
                InlineStyle::Underline => run.underline = Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
                // A line is shaped at one size (GPUI's runs carry no size or baseline shift), so `<sub>`/`<sup>`
                // text shows in the line's size; only its tags hide.
                InlineStyle::Sub | InlineStyle::Sup => {}
            }
        }
        // Drawn in the run's own colour: the link's, or code's inside a link.
        if link {
            run.underline = Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false });
        }
        // On a highlight, quiet colours (a revealed marker or tag, a URL, struck text) would sink into it: pile's
        // faint marker grey on its dark green wash is about 1.2 : 1 (Sahil's screenshot, 2026-10-25). They move
        // toward the text's colour just far enough to read, as markers still.
        if let Some(behind) = highlight
            && run.background_color == Some(behind)
        {
            run.color = self.legible_on(run.color, composite(behind, self.background));
        }
        run
    }

    /// `color` as it reads on the opaque `behind`: itself if its contrast there is at least
    /// [`MIN_MARKER_CONTRAST`], else mixed toward [`text`](Self::text) by the least tenth that reaches it (the text's
    /// colour itself if nothing does).
    pub fn legible_on(&self, color: Hsla, behind: Hsla) -> Hsla {
        let from = composite(color, behind).to_rgb();
        if contrast_ratio(Hsla::from(from), behind) >= MIN_MARKER_CONTRAST {
            return color;
        }
        let to = composite(self.text, behind).to_rgb();
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        (1..=10)
            .map(|step| {
                let t = step as f32 / 10.0;
                Hsla::from(gpui::Rgba { r: mix(from.r, to.r, t), g: mix(from.g, to.g, t), b: mix(from.b, to.b, t), a: 1.0 })
            })
            .find(|c| contrast_ratio(*c, behind) >= MIN_MARKER_CONTRAST)
            .unwrap_or(Hsla::from(to))
    }

    /// The run for `len` bytes of a table cell in the grid (D17, `e6/tables.md` §4.8): the body font and the text's
    /// colour, not source's code look; the header row in the heading weight. `line` gives the nesting (a table in
    /// a quote reads as the quote's text).
    pub fn cell_run(&self, line: LineStyle, header: bool, styles: &[InlineStyle], len: usize) -> TextRun {
        let mut run = self.text_run(LineStyle { kind: LineKind::Paragraph, ..line }, styles, len);
        if header {
            run.font.weight = self.heading_weight;
        }
        run
    }

    /// The grid's line height: a body line's (I4: one per kind, whatever the reveal shows).
    pub fn cell_line_height(&self) -> Pixels {
        self.line_height(LineKind::Paragraph)
    }
}

/// The least contrast a quiet colour keeps against a highlight behind it: WCAG's for large text and for parts of
/// the interface, enough to read a marker or a tag without it standing out like the text.
pub const MIN_MARKER_CONTRAST: f32 = 3.0;

/// `top` painted over the opaque `under`, as one opaque colour.
pub fn composite(top: Hsla, under: Hsla) -> Hsla {
    let (t, u) = (top.to_rgb(), under.to_rgb());
    let mix = |a: f32, b: f32| a * t.a + b * (1.0 - t.a);
    Hsla::from(gpui::Rgba { r: mix(t.r, u.r), g: mix(t.g, u.g), b: mix(t.b, u.b), a: 1.0 })
}

/// WCAG 2's contrast ratio between two opaque colours, from 1 (the same) to 21 (black on white).
pub fn contrast_ratio(a: Hsla, b: Hsla) -> f32 {
    let luminance = |c: Hsla| {
        let c = c.to_rgb();
        let lin = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
    };
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `runs` (covering a unit's display text in order) with the host's text colours over display ranges `colours`
/// (pile's faded quote marks, `HostMark::text`): each run is cut where a range starts or ends, and the pieces inside
/// a range take its colour, the last range listed winning where they overlap.
pub fn with_text_colours(runs: Vec<TextRun>, colours: &[(Range<usize>, Hsla)]) -> Vec<TextRun> {
    if colours.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + 2 * colours.len());
    let mut at = 0;
    for run in runs {
        let end = at + run.len;
        let mut cuts: SmallVec<[usize; 4]> = colours.iter().flat_map(|(r, _)| [r.start, r.end]).filter(|&p| p > at && p < end).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = at;
        for to in cuts.into_iter().chain([end]) {
            let mut piece = TextRun { len: to - from, ..run.clone() };
            if let Some((_, colour)) = colours.iter().rev().find(|(r, _)| r.start <= from && to <= r.end) {
                piece.color = *colour;
            }
            out.push(piece);
            from = to;
        }
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: LineKind) -> LineStyle {
        LineStyle { kind, quote_depth: 0, list_depth: 0 }
    }

    #[test]
    fn the_innermost_inline_style_wins_and_styles_combine() {
        let style = EditorStyle::default();
        let run = style.text_run(line(LineKind::Paragraph), &[InlineStyle::Link, InlineStyle::Strong, InlineStyle::Marker], 3);
        assert_eq!(run.color, style.marker);
        assert_eq!(run.font.weight, FontWeight::BOLD);
        assert_eq!(run.len, 3);
    }

    #[test]
    fn a_links_text_is_underlined_in_its_colour_but_not_its_syntax() {
        let style = EditorStyle::default();
        for kind in [LineKind::Paragraph, LineKind::Heading(2)] {
            let text = style.text_run(line(kind), &[InlineStyle::Link], 4);
            assert_eq!(text.color, style.link, "{kind:?}");
            assert_eq!(text.underline.map(|u| u.color), Some(None), "{kind:?}: underlined in the run's colour");
            let bold = style.text_run(line(kind), &[InlineStyle::Link, InlineStyle::Strong], 4);
            assert!(bold.underline.is_some(), "{kind:?}: bold inside a link is the link");
            for syntax in [InlineStyle::Marker, InlineStyle::Url] {
                assert_eq!(style.text_run(line(kind), &[InlineStyle::Link, syntax], 1).underline, None, "{kind:?} {syntax:?}");
            }
            assert_eq!(style.text_run(line(kind), &[], 4).underline, None, "{kind:?}: text outside a link");
        }
    }

    #[test]
    fn code_spans_get_a_background_but_not_inside_code_lines() {
        let style = EditorStyle::default();
        let inline = style.text_run(line(LineKind::Paragraph), &[InlineStyle::Code], 1);
        assert_eq!(inline.font.family, style.code_font_family);
        assert_eq!(inline.background_color, Some(style.code_background));
        let block = style.text_run(line(LineKind::Code { fenced: true }), &[InlineStyle::Code], 1);
        assert_eq!(block.background_color, None);
    }

    #[test]
    fn quiet_colours_on_a_highlight_keep_a_readable_contrast() {
        // pile's dark page, its highlights washed at 30 %: the faint marker grey sinks into them.
        let hex = |value: u32| -> Hsla { rgb(value).into() };
        let dark = EditorStyle {
            text: hex(0xE8E5DF),
            background: hex(0x1B1A18),
            marker: hex(0x5E5A54),
            muted: hex(0x9A958C),
            url: hex(0x5E5A54),
            highlights: Colour::ALL.map(|c| hex(c.rgb()).opacity(0.30)),
            ..EditorStyle::default()
        };
        // Sahil's screenshot: the marker grey on the green wash, as it was painted.
        let green = Colour::ALL.iter().position(|c| *c == Colour::Green).unwrap();
        let behind = composite(dark.highlights[green], dark.background);
        assert!(contrast_ratio(dark.marker, behind) < 1.5, "the case this is for");
        for style in [EditorStyle::default(), dark] {
            for (i, colour) in Colour::ALL.into_iter().enumerate() {
                let behind = composite(style.highlights[i], style.background);
                for quiet in [InlineStyle::Marker, InlineStyle::Html, InlineStyle::Url, InlineStyle::Strike] {
                    let run = style.text_run(line(LineKind::Paragraph), &[InlineStyle::Highlight(colour), quiet], 1);
                    let ratio = contrast_ratio(composite(run.color, behind), behind);
                    assert!(ratio >= MIN_MARKER_CONTRAST, "{quiet:?} on {colour:?}: {ratio:.2}");
                    assert_ne!(run.color, style.text, "{quiet:?} on {colour:?} still reads as a marker, not text");
                }
                // The text itself is left alone.
                assert_eq!(style.text_run(line(LineKind::Paragraph), &[InlineStyle::Highlight(colour)], 1).color, style.text);
            }
            // Off a highlight a marker keeps its colour.
            assert_eq!(style.text_run(line(LineKind::Paragraph), &[InlineStyle::Marker], 1).color, style.marker);
        }
    }

    #[test]
    fn line_height_depends_on_the_kind_only() {
        let style = EditorStyle::default();
        assert!(style.line_height(LineKind::Heading(1)) > style.line_height(LineKind::Paragraph));
        assert_eq!(style.line_height(LineKind::Blank), style.line_height(LineKind::Paragraph));
        let min = style.min_line_height();
        assert!(min <= style.line_height(LineKind::Code { fenced: true }) && min <= style.line_height(LineKind::Heading(6)));
    }

    #[test]
    fn nesting_insets_the_text() {
        let style = EditorStyle::default();
        let nested = LineStyle { kind: LineKind::Paragraph, quote_depth: 1, list_depth: 2 };
        assert_eq!(style.inset(nested), style.indent * 3.0);
    }

    #[test]
    fn host_text_colours_cut_the_runs_they_cover() {
        let style = EditorStyle::default();
        let bold = style.text_run(line(LineKind::Paragraph), &[InlineStyle::Strong], 4);
        let plain = style.text_run(line(LineKind::Paragraph), &[], 6);
        let faded = gpui::hsla(0.0, 0.0, 0.5, 0.45);
        let runs = with_text_colours(vec![bold.clone(), plain.clone()], &[(2..7, faded)]);
        let pieces: Vec<(usize, Hsla, FontWeight)> = runs.iter().map(|r| (r.len, r.color, r.font.weight)).collect();
        assert_eq!(
            pieces,
            [(2, style.text, FontWeight::BOLD), (2, faded, FontWeight::BOLD), (3, faded, plain.font.weight), (3, style.text, plain.font.weight)],
            "the colour changes and nothing else does"
        );
        assert_eq!(with_text_colours(vec![plain.clone()], &[]), vec![plain]);
    }
}
