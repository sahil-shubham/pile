//! Image rows (PLAN E6, decided 2026-10-24; `e6/code-images.md` §2.4): each display unit holding image references
//! gets a row of images under it, side by side while they fit the column, then wrapping. The unit stays editable
//! source showing the alt text; the row has no caret stops, so ↑/↓ cross it in one step, and a click on an image
//! puts the caret at the end of its reference and asks the host to open it ([`crate::EditorEvent::OpenImage`]).
//!
//! The row's height comes from the parse and what the host's [`crate::ImageSource`] said about each image (its
//! size, or why it can't be shown), never from the caret (I4). Until the host has said, each image takes
//! [`crate::image::estimate`]'s frame, and so does the height oracle's estimate of a block not laid out yet, so
//! nothing jumps when a block is first laid out. The host is asked only about the images of units laid out; a
//! row under a unit that isn't takes what's known already, or the estimate (I10).
//!
//! **Under the caret's line instead** ([`ImagePlacement::UnderCaretLine`], Sahil 2026-10-25: "both, a setting"):
//! pile's way before E6. No rows; the references stay text, and while the editor has focus the image of the
//! caret's line (the one the caret is in, else the nearest, the one before it on a tie) shows in a card just under
//! that line, or above it when there's no room below, over the text, at its size scaled down to the room right of
//! the line's start and to under half the view's height. The card is painted over the page and takes no room, so
//! no height depends on the caret here either (I4); a click on it opens the image.
//!
//! In private mode (D25) every note painted (why an image can't show, a file name) goes through the display
//! transform, as the text does, and images paint as their mosaics.

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    App, BorderStyle, Bounds, Corners, Hitbox, HitboxBehavior, Hsla, Pixels, Point, RenderImage, ShapedLine, SharedString, Size, TextAlign,
    TextRun, Window, point, px, quad, size,
};
use pile_markdown::decoration::LineKind;
use pile_markdown::syntax::{SpanKind, TopBlock};

use crate::editor::MarkdownEditor;
use crate::image::{self, ImageInfo, Images};
use crate::layout::{BlockLayout, Rect, shown_note};
use crate::style::EditorStyle;

/// Where images show (PLAN E6, decided with Sahil 2026-10-25: "both, a setting"; pile's View → Image Previews).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImagePlacement {
    /// In rows under the lines that hold them (E6).
    #[default]
    InPage,
    /// Only as a card under the caret's line while the caret is on it, the references staying text: pile's way
    /// before E6.
    UnderCaretLine,
}

/// An image of the page, as the image viewer steps through them: its reference's document range, its source as
/// written, and its file's name.
#[derive(Clone, Debug, PartialEq)]
pub struct PageImage {
    pub at: Range<usize>,
    pub reference: SharedString,
    pub name: SharedString,
}

/// Every image reference in `blocks` (each block with its start and text), in document order.
pub fn page_images<'a>(blocks: impl Iterator<Item = (usize, &'a TopBlock, String)>) -> Vec<PageImage> {
    let mut out = Vec::new();
    for (start, block, text) in blocks {
        for r in refs_of(block, &text) {
            let name = file_name(&r.source).unwrap_or_else(|| r.source.clone());
            out.push(PageImage { at: start + r.span.start..start + r.span.end, reference: r.source, name });
        }
    }
    out
}

/// An image reference in a block: its source (block-relative) and text as written, and the file name its row
/// shows faintly as a caption when it has no alt text (decided 2026-10-24: `![](x.png)` alone on its line).
#[derive(Clone, Debug, PartialEq)]
pub struct ImageRef {
    pub span: Range<usize>,
    pub source: SharedString,
    pub caption: Option<SharedString>,
}

/// The image references in `block` (whose text is `text`), in order: `![alt](dest)` and `![[name]]` spans, and
/// `<img>` tags with a `src`.
pub fn refs_of(block: &TopBlock, text: &str) -> Vec<ImageRef> {
    let mut refs: Vec<ImageRef> = Vec::new();
    for span in block.spans() {
        let r = span.range.clone();
        let Some(source) = text.get(r.clone()) else { continue };
        let image = match span.kind {
            SpanKind::Image => true,
            SpanKind::HtmlInline => is_img_tag(source) && attribute(source, "src").is_some_and(|s| !s.trim().is_empty()),
            _ => false,
        };
        if !image || refs.last().is_some_and(|last| r.start < last.span.end) {
            continue;
        }
        refs.push(ImageRef { span: r, source: SharedString::from(source.to_owned()), caption: caption(source) });
    }
    refs
}

fn is_img_tag(s: &str) -> bool {
    s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("<img")) && s[4..].starts_with(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
}

/// The value of an HTML tag's attribute `name` (case-insensitive), quoted or not.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name).map(|i| i + from) {
        from = at + name.len();
        let before = lower[..at].chars().next_back();
        if !before.is_some_and(|c| c.is_ascii_whitespace()) {
            continue;
        }
        let rest = lower[from..].trim_start();
        let Some(value) = rest.strip_prefix('=') else { continue };
        let start = tag.len() - value.trim_start().len();
        let value = &tag[start..];
        return Some(match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
            _ => value.split(|c: char| c.is_ascii_whitespace() || c == '>').next().unwrap_or(""),
        });
    }
    None
}

/// The target an image reference points at, as written: `![alt](dest "title")`'s `dest`, `![[name|500]]`'s
/// `name`, `<img src>`'s `src`.
fn target(source: &str) -> Option<&str> {
    if is_img_tag(source) {
        return Some(attribute(source, "src")?.trim());
    }
    if let Some(inner) = source.strip_prefix("![[").and_then(|s| s.strip_suffix("]]")) {
        return Some(inner.split('|').next().unwrap_or(inner).trim());
    }
    let at = source.rfind("](")?;
    let dest = source[at + 2..].strip_suffix(')')?.trim();
    Some(match dest.strip_prefix('<') {
        Some(angled) => angled.split('>').next().unwrap_or(""),
        None => dest.split(char::is_whitespace).next().unwrap_or(""),
    })
}

/// The name of the file an image reference points at: its target's last path component, without a `#fragment`
/// or `?query`, percent-decoded. `None` when it has no target.
pub fn file_name(source: &str) -> Option<SharedString> {
    let target = target(source)?;
    let path = target.split(['#', '?']).next().unwrap_or(target);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = percent_decode(name);
    (!name.is_empty()).then(|| name.into())
}

/// The caption an image reference with no alt text shows: its file's name. `None` when it has alt text, or is a
/// wikilink (whose line already shows the name).
fn caption(source: &str) -> Option<SharedString> {
    let no_alt = if is_img_tag(source) { !attribute(source, "alt").is_some_and(|a| !a.trim().is_empty()) } else { source.starts_with("![](") };
    if no_alt { file_name(source) } else { None }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && let (Some(Some(h)), Some(Some(l))) = (bytes.get(i + 1).map(|&b| hex(b)), bytes.get(i + 2).map(|&b| hex(b)))
        {
            out.push((h * 16 + l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// What a figure shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Shows {
    /// The image, at its size.
    Image,
    /// Nothing known yet: an estimated frame.
    Pending,
    /// Why it can't be drawn (missing, on the web, unreadable), as one muted line (row 101).
    Placeholder(SharedString),
}

/// An image placed in its row, block-relative (x from the column's left edge).
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    /// The unit whose row it's in.
    pub unit: usize,
    /// Its reference's source, block-relative.
    pub span: Range<usize>,
    pub source: SharedString,
    /// The file name the unit shows faintly while its text is empty (see [`ImageRef::caption`]).
    pub caption: Option<SharedString>,
    pub rect: Rect,
    pub shows: Shows,
}

/// The space above an image row, below it, and between its images.
pub fn pad(style: &EditorStyle) -> f32 {
    f32::from(style.code_padding) / 2.0
}

/// `sizes` packed left to right across a column `column` wide, `gap` apart, wrapping onto a new row when the next
/// doesn't fit (one that's alone on a row always stays): each one's offset, and the rows' height.
pub fn pack(sizes: &[Size<f32>], column: f32, gap: f32) -> (Vec<(f32, f32)>, f32) {
    let mut at = Vec::with_capacity(sizes.len());
    let (mut x, mut y, mut row) = (0.0f32, 0.0f32, 0.0f32);
    for s in sizes {
        if x > 0.0 && x + s.width > column + 0.01 {
            y += row + gap;
            x = 0.0;
            row = 0.0;
        }
        at.push((x, y));
        x += s.width + gap;
        row = row.max(s.height);
    }
    (at, if sizes.is_empty() { 0.0 } else { y + row })
}

/// The height of a row of `n` images not known yet, padding included, in a column `column` wide: what the height
/// oracle counts and what layout places until the host has said.
pub fn estimated_height(n: usize, column: f32, gap: f32) -> f32 {
    if n == 0 {
        return 0.0;
    }
    let e = image::estimate(column);
    2.0 * gap + pack(&vec![e; n], column, gap).1
}

/// Places `refs` (one unit's, block-relative, with the unit's index) in a row starting at block-relative `top`, at
/// `left` from the column's edge in a column `column` wide; returns the row's height, padding included. Asks
/// `images` for each size, which queues the ones it lacks for the host.
#[allow(clippy::too_many_arguments)]
pub fn place_row(refs: &[(usize, ImageRef)], left: f32, top: f32, column: f32, gap: f32, line_height: f32, images: &mut Images, out: &mut Vec<Figure>) -> f32 {
    if refs.is_empty() {
        return 0.0;
    }
    let shows: Vec<(Shows, Size<f32>)> = refs.iter().map(|(_, r)| shows(images.info(&r.source), column, line_height)).collect();
    let sizes: Vec<Size<f32>> = shows.iter().map(|s| s.1).collect();
    let (at, height) = pack(&sizes, column, gap);
    for (((unit, r), (shows, s)), (x, y)) in refs.iter().zip(shows).zip(at) {
        let (l, t) = (left + x, top + gap + y);
        out.push(Figure {
            unit: *unit,
            span: r.span.clone(),
            source: r.source.clone(),
            caption: r.caption.clone(),
            rect: Rect { left: l, top: t, right: l + s.width, bottom: t + s.height },
            shows,
        });
    }
    height + 2.0 * gap
}

/// The height [`place_row`] would give `refs` from what `images` knows of them now, asking it nothing: the row of a
/// unit not laid out.
pub fn row_height(refs: &[(usize, ImageRef)], column: f32, gap: f32, line_height: f32, images: &Images) -> f32 {
    if refs.is_empty() {
        return 0.0;
    }
    let sizes: Vec<Size<f32>> = refs.iter().map(|(_, r)| shows(images.known(&r.source), column, line_height).1).collect();
    pack(&sizes, column, gap).1 + 2.0 * gap
}

/// What an image shows and its size, from what the host said of it (`None`: nothing yet).
fn shows(info: Option<&ImageInfo>, column: f32, line_height: f32) -> (Shows, Size<f32>) {
    match info {
        Some(ImageInfo::Size(s)) => (Shows::Image, s.fit(column)),
        Some(other) => (Shows::Placeholder(other.placeholder().unwrap_or_default()), size(column, line_height)),
        None => (Shows::Pending, image::estimate(column)),
    }
}

/// What an image's place shows this frame.
pub(crate) enum Art {
    Pixels(Arc<RenderImage>),
    /// Its size or pixels are on their way: a faint frame.
    Frame,
    /// Why it can't be drawn.
    Note(SharedString),
}

/// The preview card's padding around its image, and its distance from the caret's line (pile's before E6).
const CARD_PAD: f32 = 6.0;
const CARD_GAP: f32 = 4.0;
/// The most of the view's height the preview's image takes.
const CARD_MAX_HEIGHT: f32 = 0.45;

/// The preview card under the caret's line ([`ImagePlacement::UnderCaretLine`]): its bounds, and what it shows
/// inside its padding.
pub(crate) struct PreviewCard {
    pub(crate) card: Bounds<Pixels>,
    inner: Bounds<Pixels>,
    shows: CardShows,
}

enum CardShows {
    /// The image's pixels or, while they load, a faint frame (never a note).
    Art(Art),
    /// Why it can't be drawn, shaped, at the line's height.
    Note(Box<ShapedLine>, f32),
}

/// An image a click opens: its place on screen, its reference's document range and source, and whether the click
/// also puts the caret at the reference's end (a row's image; not the preview card, which lies over other text).
#[derive(Clone)]
pub(crate) struct ImageHit {
    pub(crate) bounds: Bounds<Pixels>,
    pub(crate) at: Range<usize>,
    pub(crate) reference: SharedString,
    pub(crate) caret: bool,
}

/// What prepaint hands paint for the image rows on screen.
#[derive(Default)]
pub(crate) struct FigureFrame {
    images: Vec<(Bounds<Pixels>, Art)>,
    /// File names shown faintly on an image's line while it shows no text: where, what, the line's height.
    captions: Vec<(Point<Pixels>, SharedString, f32)>,
    pub(crate) preview: Option<PreviewCard>,
    /// The images under the pointer's reach, the preview card last (it lies over the rest).
    pub(crate) hits: Vec<ImageHit>,
}

impl FigureFrame {
    /// A hitbox for each image a click opens, in [`FigureFrame::hits`]' order.
    pub(crate) fn insert_hitboxes(&self, window: &mut Window) -> Vec<(Hitbox, ImageHit)> {
        self.hits.iter().map(|h| (window.insert_hitbox(h.bounds, HitboxBehavior::Normal), h.clone())).collect()
    }
}

#[cfg(test)]
impl FigureFrame {
    /// The text it paints: the notes, then the captions, then the preview card's note.
    pub(crate) fn texts(&self) -> Vec<SharedString> {
        let notes = self.images.iter().filter_map(|(_, art)| match art {
            Art::Note(note) => Some(note.clone()),
            _ => None,
        });
        let card = self.preview.iter().filter_map(|p| match &p.shows {
            CardShows::Note(line, _) => Some(line.text.clone()),
            CardShows::Art(_) => None,
        });
        notes.chain(self.captions.iter().map(|c| c.1.clone())).chain(card).collect()
    }
}

/// The image rows of `blocks` (each with its window y and document range) in `bounds`, with the pixels the
/// editor's [`Images`] holds at the window's scale (in private mode its mosaic, D25), asking for those it lacks;
/// and with [`ImagePlacement::UnderCaretLine`], the preview card of the caret's line while the editor is
/// `focused`.
pub(crate) fn prepaint<'a>(
    ed: &MarkdownEditor,
    blocks: impl Iterator<Item = (&'a BlockLayout, f32, Range<usize>)>,
    column_left: f32,
    bounds: Bounds<Pixels>,
    focused: bool,
    window: &Window,
) -> FigureFrame {
    let mut frame = FigureFrame::default();
    let mut images = ed.images.borrow_mut();
    if !images.has_source() {
        return frame;
    }
    let screen = f32::from(bounds.top())..f32::from(bounds.bottom());
    let transform = ed.display_transform();
    let private = transform.is_some();
    let scale = window.scale_factor();
    let device = |v: f32| (v * scale).ceil().max(1.0) as u32;
    let head = ed.state().selection().main().head();
    let preview = focused && ed.view_config().images == ImagePlacement::UnderCaretLine;
    let mut card = None;
    for (layout, y, block) in blocks {
        // Each unit's row: its figures are together, in order.
        for row in layout.figures.chunk_by(|a, b| a.unit == b.unit) {
            let slot = &layout.slots[row[0].unit];
            let bottom = row.iter().map(|f| f.rect.bottom).fold(slot.top + slot.height, f32::max);
            if y + bottom < screen.start || y + slot.top > screen.end {
                continue;
            }
            for f in row.iter().filter(|f| y + f.rect.bottom >= screen.start && y + f.rect.top <= screen.end) {
                let b = Bounds::from_corners(point(px(column_left + f.rect.left), px(y + f.rect.top)), point(px(column_left + f.rect.right), px(y + f.rect.bottom)));
                let art = match &f.shows {
                    Shows::Image => match images.pixels(&f.source, size(device(f.rect.width()), device(f.rect.height())), private) {
                        Ok(Some(pixels)) => Art::Pixels(pixels),
                        Ok(None) => Art::Frame,
                        Err(why) => Art::Note(shown_note(&format!("Can't show this image: {why}").into(), transform)),
                    },
                    Shows::Pending => Art::Frame,
                    Shows::Placeholder(note) => Art::Note(shown_note(note, transform)),
                };
                // A click opens what can be shown: not a note saying why it can't.
                if !matches!(art, Art::Note(_)) {
                    let at = block.start + f.span.start..block.start + f.span.end;
                    frame.hits.push(ImageHit { bounds: b, at, reference: f.source.clone(), caret: true });
                }
                frame.images.push((b, art));
            }
        }
        // A line holding only images with no alt text shows their file names faintly (decided 2026-10-24), in
        // either placement.
        for refs in layout.plan.images.chunk_by(|a, b| a.0 == b.0) {
            let slot = &layout.slots[refs[0].0];
            let Some(unit) = slot.unit.as_ref().filter(|u| u.display.text.trim().is_empty()) else { continue };
            if y + slot.top + slot.height < screen.start || y + slot.top > screen.end {
                continue;
            }
            let names: Vec<&str> = refs.iter().filter_map(|(_, r)| r.caption.as_deref()).collect();
            if !names.is_empty() {
                frame.captions.push((point(px(column_left + unit.inset), px(y + slot.top)), shown_note(&names.join("   ").into(), transform), unit.line_height));
            }
        }
        if preview && card.is_none() && block.start <= head && head <= block.end {
            card = preview_card(ed, layout, y, head - block.start, column_left, bounds, &mut images, window).map(|(c, r)| (c, block.start, r));
        }
    }
    if let Some((c, start, r)) = card {
        if matches!(c.shows, CardShows::Art(_)) {
            frame.hits.push(ImageHit { bounds: c.card, at: start + r.span.start..start + r.span.end, reference: r.source, caret: false });
        }
        frame.preview = Some(c);
    }
    frame
}

/// The image of the line holding block-relative `pos` that the preview shows: the one `pos` is in, else the nearest,
/// the one before `pos` on a tie (the one just written past; pile's before E6).
pub fn nearest(refs: &[(usize, ImageRef)], pos: usize) -> Option<&ImageRef> {
    let distance = |r: &ImageRef| {
        if pos < r.span.start {
            (r.span.start - pos) * 2 + 1
        } else if pos > r.span.end {
            (pos - r.span.end) * 2
        } else {
            0
        }
    };
    refs.iter().map(|(_, r)| r).min_by_key(|r| distance(r))
}

/// The preview card for the caret at block-relative `head` in `layout` (at window y `y`), and the reference it
/// shows: under the caret's line while that line's bottom is in view, above it when the card doesn't fit below.
/// `None` while the line has no image or the host hasn't said what its image is.
#[allow(clippy::too_many_arguments)]
fn preview_card(
    ed: &MarkdownEditor,
    layout: &BlockLayout,
    y: f32,
    head: usize,
    column_left: f32,
    bounds: Bounds<Pixels>,
    images: &mut Images,
    window: &Window,
) -> Option<(PreviewCard, ImageRef)> {
    let k = layout.plan.unit_at(head);
    let r = nearest(layout.plan.images_of(k), head)?.clone();
    let slot = &layout.slots[k];
    let unit = slot.unit.as_ref()?;
    let (top, bottom) = (y + slot.top, y + slot.top + slot.height);
    let (view_top, view_bottom) = (f32::from(bounds.top()), f32::from(bounds.bottom()));
    if bottom < view_top || bottom > view_bottom {
        return None;
    }
    let transform = ed.display_transform();
    let private = transform.is_some();
    let style = &ed.style;
    let left = column_left + unit.inset;
    let room = (f32::from(bounds.right()) - left - 2.0 * CARD_PAD).max(1.0);
    let note = |note: SharedString, window: &Window| {
        let note = shown_note(&note, transform);
        let run = TextRun { len: note.len(), font: style.base_font(LineKind::Paragraph), color: style.muted, ..TextRun::default() };
        let line = window.text_system().shape_line(note, style.body_size, &[run], None);
        let height = f32::from(style.line_height(LineKind::Paragraph));
        (size(f32::from(line.width).min(room), height), CardShows::Note(Box::new(line), height))
    };
    let (inner, shows) = match images.info(&r.source)?.clone() {
        ImageInfo::Size(s) => {
            let fit = s.fit(room);
            let k = (f32::from(bounds.size.height) * CARD_MAX_HEIGHT / fit.height).min(1.0);
            let shown = size(fit.width * k, fit.height * k);
            let scale = window.scale_factor();
            let device = |v: f32| (v * scale).ceil().max(1.0) as u32;
            match images.pixels(&r.source, size(device(shown.width), device(shown.height)), private) {
                Ok(Some(pixels)) => (shown, CardShows::Art(Art::Pixels(pixels))),
                Ok(None) => (shown, CardShows::Art(Art::Frame)),
                Err(why) => note(format!("Can't show this image: {why}").into(), window),
            }
        }
        other => note(other.placeholder().unwrap_or_default(), window),
    };
    let card_size = size(inner.width + 2.0 * CARD_PAD, inner.height + 2.0 * CARD_PAD);
    let below = bottom + CARD_GAP;
    let card_top = if below + card_size.height <= view_bottom { below } else { top - CARD_GAP - card_size.height };
    let card = Bounds::new(point(px(left - CARD_PAD), px(card_top)), size(px(card_size.width), px(card_size.height)));
    let inner = Bounds::new(point(px(left), px(card_top + CARD_PAD)), size(px(inner.width), px(inner.height)));
    Some((PreviewCard { card, inner, shows }, r))
}

/// Paints what [`prepaint`] gathered of the rows: each image in its place, a faint frame for one still loading, a
/// muted line for one that can't be drawn, and the captions.
pub(crate) fn paint(frame: &FigureFrame, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let font = style.base_font(LineKind::Paragraph);
    let text = |window: &mut Window, cx: &mut App, at: Point<Pixels>, s: &SharedString, color: Hsla, line_height: f32| {
        let run = TextRun { len: s.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(s.clone(), style.body_size, &[run], None);
        line.paint(at, px(line_height), TextAlign::Left, None, window, cx).ok();
    };
    for (b, art) in &frame.images {
        match art {
            Art::Note(note) => text(window, cx, b.origin, note, style.muted, f32::from(b.size.height)),
            art => paint_art(*b, art, px(2.), style, window),
        }
    }
    for (at, names, line_height) in &frame.captions {
        text(window, cx, *at, names, style.muted.opacity(0.6), *line_height);
    }
}

/// Paints the preview card, over the page (after its text, rows and focus veil).
pub(crate) fn paint_preview(frame: &FigureFrame, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let Some(p) = &frame.preview else { return };
    window.paint_quad(quad(p.card, Corners::all(px(6.)), style.background, px(1.), style.table_border, BorderStyle::default()));
    match &p.shows {
        CardShows::Art(art) => paint_art(p.inner, art, px(3.), style, window),
        CardShows::Note(line, height) => {
            line.paint(p.inner.origin, px(*height), TextAlign::Left, None, window, cx).ok();
        }
    }
}

fn paint_art(b: Bounds<Pixels>, art: &Art, radius: Pixels, style: &EditorStyle, window: &mut Window) {
    match art {
        Art::Pixels(pixels) => {
            window.paint_image(b, b, Corners::all(radius), pixels.clone(), 0, false).ok();
        }
        Art::Frame => {
            window.paint_quad(quad(b, Corners::all(radius), style.code_background, px(1.), style.table_border, BorderStyle::default()));
        }
        Art::Note(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_are_file_names_only_without_alt_text() {
        assert_eq!(caption("![](../assets/a%20b.png)").as_deref(), Some("a b.png"));
        assert_eq!(caption("![](<x y/shot.png> \"t\")").as_deref(), Some("shot.png"));
        assert_eq!(caption("![alt](x.png)"), None);
        assert_eq!(caption("![[x.png]]"), None);
        assert_eq!(caption("<img src=\"p/q.png#center\" width=20>").as_deref(), Some("q.png"));
        assert_eq!(caption("<img alt='a' src=q.png>"), None);
    }

    #[test]
    fn every_reference_names_its_file() {
        assert_eq!(file_name("![alt](../assets/a%20b.png \"title\")").as_deref(), Some("a b.png"));
        assert_eq!(file_name("![[folder/shot.png|500]]").as_deref(), Some("shot.png"));
        assert_eq!(file_name("<img src='p/q.jpg?x=1' style=\"zoom:50%\">").as_deref(), Some("q.jpg"));
        assert_eq!(file_name("![a [b]](x.png)").as_deref(), Some("x.png"));
    }

    #[test]
    fn the_preview_shows_the_image_the_caret_is_in_else_the_nearest_the_one_before_on_a_tie() {
        let r = |a: usize, b: usize| (0, ImageRef { span: a..b, source: format!("{a}").into(), caption: None });
        let refs = [r(0, 10), r(20, 30)];
        let at = |pos: usize| nearest(&refs, pos).map(|r| r.span.start);
        assert_eq!(at(5), Some(0), "in it");
        assert_eq!(at(10), Some(0), "at its end");
        assert_eq!(at(14), Some(0));
        assert_eq!(at(15), Some(0), "a tie: the one just written past");
        assert_eq!(at(16), Some(20));
        assert_eq!(at(40), Some(20));
        assert_eq!(nearest(&[], 3), None);
    }

    #[test]
    fn images_pack_side_by_side_then_wrap() {
        let s = size(100.0, 50.0);
        let (at, h) = pack(&[s, s, s], 210.0, 10.0);
        assert_eq!(at, vec![(0.0, 0.0), (110.0, 0.0), (0.0, 60.0)]);
        assert_eq!(h, 110.0);
        let (at, _) = pack(&[size(300.0, 10.0)], 200.0, 10.0);
        assert_eq!(at, vec![(0.0, 0.0)]);
    }
}
