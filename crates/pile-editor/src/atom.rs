//! Inline atoms and display formulas (PLAN E6, decided 2026-10-24; `e6/code-images.md` §3.2): what layout shows in
//! place of a formula's source, `<sub>`/`<sup>` text at 0.75 em, and the room a `<br>` fills to end its row.
//!
//! - **Inline formula** (`$…$`): while the caret is outside it, its source is an atom whose placeholder is as wide
//!   as its render (`conceal.rs`), and the render is painted there on the line's baseline. The caret in it reveals
//!   the source in place, as any span (D10). Until its first render lands it takes a width estimated from the TeX
//!   (stable, so the landing moves only its own unit); a formula that never rendered and fails shows its source.
//!   A unit holding a render taller than its line is raised to fit it: from the parse and the render, never the
//!   caret (I4).
//! - **Display formula** (`$$…$$`, ```` ```math ````): a centred render in a row of its own under its source's last
//!   unit, the source hidden in its rows while the caret is outside it (the rows stay: their height is the parse's)
//!   and shown in place while it's inside. The row's height comes from the render, an estimate until it lands.
//! - **Sub and sup:** GPUI shapes a line at one size and its runs carry no size or baseline shift, so outside the
//!   caret `<sub>`/`<sup>` text is an atom: shaped at 0.75 em and painted shifted down or up. With the caret in it,
//!   its tags show and its text is the line's, as any revealed span.
//! - **`<br>` inside a line:** GPUI wraps only at its own break opportunities, so the room to the row's end is a
//!   placeholder of no-break spaces ending in a hair space, a break opportunity before which the row must end.

use std::ops::Range;
use std::sync::Arc;

use gpui::{Hsla, Pixels, ShapedLine, SharedString, TextRun, WindowTextSystem, px};
use pile_markdown::syntax::{NodeKind, SpanKind, TopBlock};

use crate::math::{Formula, MathRequest, MathShown};
use crate::style::EditorStyle;

/// No-break space: GPUI's wrapper treats it as part of a word (`LineWrapper::is_word_char`), so a placeholder of
/// them never wraps inside.
const NBSP: char = '\u{A0}';
/// Narrow no-break space, also glue: with [`NBSP`] it gets a placeholder within a pixel or so of any width.
const NNBSP: char = '\u{202F}';
/// Hair space: not a word character, so GPUI may break before it.
const HAIR: char = '\u{200A}';

/// The scale of `<sub>`/`<sup>` text.
pub const SCRIPT_SCALE: f32 = 0.75;

/// The advances of the two no-break spaces in a font at a size, measured by shaping (font fallback included).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spaces {
    pub nbsp: f32,
    pub narrow: f32,
}

impl Spaces {
    pub fn measure(text_system: &WindowTextSystem, run: &TextRun, size: gpui::Pixels) -> Spaces {
        let width = |c: char| {
            let s = c.to_string();
            let run = TextRun { len: s.len(), ..run.clone() };
            f32::from(text_system.shape_line(s.into(), size, &[run], None).width)
        };
        Spaces { nbsp: width(NBSP), narrow: width(NNBSP) }
    }
}

/// A run of no-break spaces as near `width` as `spaces` allow (at most `width` when `at_most`), and its width.
pub fn placeholder(width: f32, spaces: Spaces, at_most: bool) -> (String, f32) {
    let (a, b) = (spaces.nbsp, if spaces.narrow > 0.25 { spaces.narrow } else { 0.0 });
    if a.is_nan() || a <= 0.25 || width.is_nan() || width <= 0.0 {
        return (String::new(), 0.0);
    }
    // The count of narrow spaces, the count of full ones, the width.
    let mut best = (0usize, 0usize, 0.0f32);
    let mut best_err = f32::INFINITY;
    let most_narrow = if b > 0.0 { (width / b).ceil() as usize + 1 } else { 0 };
    for m in 0..=most_narrow {
        let rest = width - m as f32 * b;
        if rest < -b {
            break;
        }
        let n = if at_most { (rest / a).floor() } else { (rest / a).round() }.max(0.0) as usize;
        let w = n as f32 * a + m as f32 * b;
        if at_most && w > width + 0.01 {
            continue;
        }
        let err = (width - w).abs();
        // Nearer wins; then fewer characters.
        if err + 0.01 < best_err || ((err - best_err).abs() <= 0.01 && n + m < best.0 + best.1) {
            best = (m, n, w);
            best_err = err;
        }
    }
    let (m, n, w) = best;
    let mut s = String::with_capacity(n * 2 + m * 3);
    s.extend(std::iter::repeat_n(NBSP, n));
    s.extend(std::iter::repeat_n(NNBSP, m));
    (s, w)
}

/// The placeholder that ends a row at a `<br>` `room` pixels before the wrap width: glue as wide as the room less
/// a pixel, then a hair space to break before.
pub fn break_placeholder(room: f32, spaces: Spaces) -> String {
    let (mut s, _) = placeholder((room - 1.0).max(0.0), spaces, true);
    s.push(HAIR);
    s
}

/// A formula's width before its first render lands, from its TeX at `em`: about half an em per symbol, a
/// command's name counting as one symbol and spacing commands, braces and script marks as none. A pure function of
/// the TeX, so nothing moves until the render itself lands.
pub fn estimate_width(tex: &str, em: f32) -> f32 {
    let mut symbols = 0.0f32;
    let mut chars = tex.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(&n) = chars.peek().filter(|n| n.is_ascii_alphabetic()) {
                    name.push(n);
                    chars.next();
                }
                symbols += match name.as_str() {
                    "" => {
                        // `\,` `\;` `\!` `\{` …: a spacing or an escaped symbol.
                        let next = chars.next();
                        if matches!(next, Some(',' | ';' | '!' | ':' | ' ')) { 0.3 } else { 1.0 }
                    }
                    "displaystyle" | "textstyle" | "left" | "right" | "mathsf" | "mathbf" | "mathrm" | "mathcal" | "mathbb" | "operatorname" | "underset" | "overset" | "hat" | "bar" | "tilde" | "vec" => 0.0,
                    "quad" => 2.0,
                    "qquad" => 4.0,
                    "frac" | "dfrac" | "tfrac" => 0.5,
                    _ => 1.0,
                };
            }
            '{' | '}' | '^' | '_' | '&' => {}
            c if c.is_whitespace() => {}
            '~' => symbols += 0.3,
            _ => symbols += 1.0,
        }
    }
    (symbols.max(1.0) * 0.55 * em).ceil()
}

/// A display formula's height before its first render lands: a row of 1.6 em per line of the TeX (`\\` breaks
/// one).
pub fn estimate_height(tex: &str, em: f32) -> f32 {
    let lines = 1 + tex.matches("\\\\").count();
    (lines as f32 * 1.6 * em).ceil()
}

/// The space above and below a display formula's render in its row.
pub fn display_pad(style: &EditorStyle) -> f32 {
    f32::from(style.code_padding) / 2.0
}

/// The height of a display formula's row, padding included, before its render lands: what the height oracle counts
/// and what layout places meanwhile.
pub fn estimated_row(tex: &str, em: f32, pad: f32) -> f32 {
    estimate_height(tex, em) + 2.0 * pad
}

/// A formula in a block's plan: its source (block-relative; a math fence's whole node), its TeX, how it shows,
/// and the units it spans.
#[derive(Clone, Debug, PartialEq)]
pub struct MathRef {
    pub span: Range<usize>,
    pub tex: SharedString,
    /// Display style: `$$…$$` or a math fence. Shown as a row of its own.
    pub display: bool,
    /// A ```` ```math ```` block.
    pub fence: bool,
    /// The first and last unit holding its source.
    pub first: usize,
    pub last: usize,
}

/// The formulas of `block` (whose text is `text`) in source order: its math spans and its ```` ```math ````
/// blocks, each with its TeX as the parse decoded it (`BlockDecorations::math`'s formulas, found from the spans and
/// nodes directly so a long block isn't decorated twice). `unit_at` gives a position's unit.
pub fn refs_of(block: &TopBlock, unit_at: impl Fn(usize) -> usize) -> Vec<MathRef> {
    let spans = block.spans().iter().filter_map(|s| match s.kind {
        SpanKind::InlineMath => Some((s.range.clone(), false, false)),
        SpanKind::DisplayMath => Some((s.range.clone(), true, false)),
        _ => None,
    });
    let fences = block.nodes().iter().filter(|n| n.kind == NodeKind::Code { fenced: true }).map(|n| (n.range.clone(), true, true));
    let mut refs: Vec<MathRef> = spans
        .chain(fences)
        .filter_map(|(span, display, fence)| {
            let tex = block.tex(&span)?;
            let (first, last) = (unit_at(span.start), unit_at(span.end.saturating_sub(1).max(span.start)));
            Some(MathRef { tex: SharedString::from(tex.to_string()), span, display, fence, first, last })
        })
        .collect();
    refs.sort_by_key(|r| r.span.start);
    refs
}

/// What a formula shows in one layout: the cache's answer and whether the caret has its source showing.
#[derive(Clone, Debug, Default)]
pub struct FormulaState {
    pub shown: MathShown,
    pub revealed: bool,
}

impl FormulaState {
    /// What a layout that shows it depends on: whether it's revealed, which render it shows, whether it failed.
    pub fn key(&self) -> (bool, usize, bool) {
        (self.revealed, self.shown.formula.as_ref().map_or(0, |f| Arc::as_ptr(f) as usize), self.shown.error.is_some())
    }

    /// Whether its source is hidden: an inline formula's for its atom, a display formula's for its row. A formula
    /// that has never rendered and fails shows its source.
    pub fn hides_source(&self) -> bool {
        !self.revealed && !(self.shown.formula.is_none() && self.shown.error.is_some())
    }
}

/// What formula `r` asks the render cache for: an inline one at its unit's text `size` and `colour`, a display one at
/// the body size; in private mode (D25) its mosaic.
pub fn request(r: &MathRef, size: Pixels, colour: Hsla, scale: f32, private: bool, style: &EditorStyle) -> MathRequest {
    let font_size = if r.display { style.body_size } else { size };
    MathRequest { tex: r.tex.clone(), display: r.display, font_size, scale, color: colour, private }
}

/// Where each of a block's formulas `now` was among its formulas `before` an edit, for what they showed to carry
/// over until they're asked again: those with the same TeX matched from both ends, and between them, when as many
/// are there as were, each the one in its place (its TeX edited). `None` for a formula new or past knowing.
pub fn remap(before: &[MathRef], now: &[MathRef]) -> Vec<Option<usize>> {
    let same = |a: &MathRef, b: &MathRef| a.tex == b.tex && a.display == b.display && a.fence == b.fence;
    let (n, on) = (now.len(), before.len());
    let mut map = vec![None; n];
    let mut head = 0;
    while head < n && head < on && same(&now[head], &before[head]) {
        map[head] = Some(head);
        head += 1;
    }
    let mut tail = 0;
    while tail < n - head && tail < on - head && same(&now[n - 1 - tail], &before[on - 1 - tail]) {
        map[n - 1 - tail] = Some(on - 1 - tail);
        tail += 1;
    }
    if n == on {
        for (k, m) in map.iter_mut().enumerate().take(n - tail).skip(head) {
            *m = Some(k);
        }
    }
    map
}

/// What an atom paints.
#[derive(Clone, Debug)]
pub enum AtomArt {
    /// An inline formula: its render, or `None` while its first render is on its way (a faint frame).
    Formula(Option<Arc<Formula>>),
    /// `<sub>`/`<sup>` text, shaped at 0.75 em, its baseline `shift` pixels above the line's (below for sub).
    Script { line: Arc<ShapedLine>, shift: f32 },
    /// A `<br>`'s room: nothing.
    Break,
}

impl AtomArt {
    /// How far it reaches above and below the line's baseline.
    pub fn extent(&self) -> (f32, f32) {
        match self {
            AtomArt::Formula(Some(f)) => {
                let ascent = f32::from(f.ascent);
                (ascent, f32::from(f.size.height) - ascent)
            }
            AtomArt::Script { line, shift } => (f32::from(line.ascent) + shift, f32::from(line.descent) - shift),
            AtomArt::Formula(None) | AtomArt::Break => (0.0, 0.0),
        }
    }
}

/// An atom laid out in a unit: its placeholder's display range and what it paints.
#[derive(Clone, Debug)]
pub struct PlacedAtom {
    pub display: Range<usize>,
    pub art: AtomArt,
}

/// The line height a unit of `line_height` needs to hold `atoms` on its baseline, its text `ascent` and `descent`
/// (GPUI centres the text in the line, `text_system/line.rs` `paint_line`): its own, or taller to fit the tallest,
/// in whole pixels.
pub fn raised_line_height(line_height: f32, ascent: f32, descent: f32, atoms: &[PlacedAtom]) -> f32 {
    let (up, down) = atoms.iter().map(|a| a.art.extent()).fold((0.0f32, 0.0f32), |(u, d), (a, b)| (u.max(a), d.max(b)));
    if up <= 0.0 && down <= 0.0 {
        return line_height;
    }
    let mid = (ascent - descent) / 2.0;
    let half = (up - mid).max(down + mid);
    line_height.max((2.0 * half + 2.0).ceil())
}

/// The baseline's offset from a row's top in a line `line_height` tall with text `ascent` and `descent`, as GPUI
/// paints it.
pub fn baseline(line_height: f32, ascent: f32, descent: f32) -> f32 {
    (line_height - ascent - descent) / 2.0 + ascent
}

/// A script's baseline shift: up a third of an em for sup, down a fifth for sub.
pub fn script_shift(sup: bool, em: f32) -> f32 {
    if sup { em * 0.33 } else { -em * 0.2 }
}

/// The colour an inline formula is drawn in by default.
pub fn text_colour(style: &EditorStyle, line: pile_markdown::decoration::LineStyle) -> Hsla {
    style.text_run(line, &[], 0).color
}

/// A display formula's render fitted to a column `width` wide: its own size, or scaled down to the width.
pub fn fit(formula: &Formula, width: f32) -> (f32, f32) {
    let (w, h) = (f32::from(formula.size.width), f32::from(formula.size.height));
    if w <= width || w <= 0.0 { (w, h) } else { (width, h * width / w) }
}

/// The em a script is shaped at for text of `size`.
pub fn script_size(size: gpui::Pixels) -> gpui::Pixels {
    px((f32::from(size) * SCRIPT_SCALE).round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_placeholder_is_within_a_pixel_of_the_width_asked_for() {
        let spaces = Spaces { nbsp: 4.45, narrow: 3.1 };
        for width in [7.0f32, 13.3, 40.0, 117.25, 300.0] {
            let (s, w) = placeholder(width, spaces, false);
            assert!((w - width).abs() <= 1.0, "{width}: {w}");
            let n = s.chars().filter(|&c| c == NBSP).count() as f32;
            let m = s.chars().filter(|&c| c == NNBSP).count() as f32;
            assert!((n * spaces.nbsp + m * spaces.narrow - w).abs() < 0.01);
            let (_, at_most) = placeholder(width, spaces, true);
            assert!(at_most <= width + 0.01 && width - at_most < 3.2, "{width}: {at_most}");
        }
        assert_eq!(placeholder(10.0, Spaces { nbsp: 0.0, narrow: 0.0 }, false).0, "");
    }

    #[test]
    fn the_estimate_counts_symbols_not_markup() {
        let em = 16.0;
        assert_eq!(estimate_width("x", em), estimate_width("{x}", em));
        assert_eq!(estimate_width("\\displaystyle x", em), estimate_width("x", em));
        assert!(estimate_width("\\alpha+\\beta", em) < estimate_width("alpha+beta", em));
        assert!(estimate_height("a \\\\ b", em) > estimate_height("a b", em));
    }

    #[test]
    fn a_taller_atom_raises_the_line_and_a_flat_one_does_not() {
        let flat = [PlacedAtom { display: 0..2, art: AtomArt::Break }];
        assert_eq!(raised_line_height(26.0, 15.0, 4.0, &flat), 26.0);
        assert_eq!(raised_line_height(26.0, 15.0, 4.0, &[]), 26.0);
    }

    fn refs(texes: &[&str]) -> Vec<MathRef> {
        texes.iter().map(|t| MathRef { span: 0..0, tex: SharedString::from(t.to_string()), display: false, fence: false, first: 0, last: 0 }).collect()
    }

    #[test]
    fn formulas_keep_their_places_through_edits() {
        // One typed before another: the other moves, the new one has no place yet.
        assert_eq!(remap(&refs(&["secret"]), &refs(&["bad", "secret"])), [None, Some(0)]);
        // One edited in place keeps its place; so do the ones around it.
        assert_eq!(remap(&refs(&["a", "x", "c"]), &refs(&["a", "y", "c"])), [Some(0), Some(1), Some(2)]);
        // One deleted: the rest keep theirs.
        assert_eq!(remap(&refs(&["a", "b", "c"]), &refs(&["a", "c"])), [Some(0), Some(2)]);
        // An edit that leaves fewer or more between the matched ends says nothing of the ones in between.
        assert_eq!(remap(&refs(&["a", "x", "c"]), &refs(&["a", "y", "z", "c"])), [Some(0), None, None, Some(2)]);
        assert_eq!(remap(&refs(&[]), &refs(&["a"])), [None]);
    }
}
