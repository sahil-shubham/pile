//! Image rows (PLAN E6, decided 2026-10-24; `e6/code-images.md` §2.4): each display unit holding image references
//! gets a row of images under it, side by side while they fit the column, then wrapping. The unit stays editable
//! source showing the alt text; the row has no caret stops, so ↑/↓ cross it in one step, and a click on an image
//! puts the caret at the end of its reference.
//!
//! The row's height comes from the parse and what the host's [`crate::ImageSource`] said about each image (its
//! size, or why it can't be shown), never from the caret (I4). Until the host has said, each image takes
//! [`crate::image::estimate`]'s frame, and so does the height oracle's estimate of a block not laid out yet, so
//! nothing jumps when a block is first laid out. The host is asked only about the images of units laid out; a
//! row under a unit that isn't takes what's known already, or the estimate (I10).
//!
//! In private mode (D25) every note painted (why an image can't show, a file name) goes through the display
//! transform, as the text does.

use std::ops::Range;
use std::sync::Arc;

use gpui::{App, BorderStyle, Bounds, Corners, Hsla, Pixels, Point, RenderImage, SharedString, Size, TextAlign, TextRun, Window, point, px, quad, size};
use pile_markdown::decoration::LineKind;
use pile_markdown::syntax::{SpanKind, TopBlock};

use crate::editor::MarkdownEditor;
use crate::image::{self, ImageInfo, Images};
use crate::layout::{BlockLayout, Rect, shown_note};
use crate::style::EditorStyle;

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

/// The caption an image reference with no alt text shows: its file's name. `None` when it has alt text, or is a
/// wikilink (whose line already shows the name).
fn caption(source: &str) -> Option<SharedString> {
    let target = if is_img_tag(source) {
        if attribute(source, "alt").is_some_and(|a| !a.trim().is_empty()) {
            return None;
        }
        attribute(source, "src")?.trim()
    } else {
        let dest = source.strip_prefix("![]")?.strip_prefix('(')?.strip_suffix(')')?.trim();
        match dest.strip_prefix('<') {
            Some(angled) => angled.split('>').next().unwrap_or(""),
            None => dest.split(char::is_whitespace).next().unwrap_or(""),
        }
    };
    let path = target.split(['#', '?']).next().unwrap_or(target);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name = percent_decode(name);
    (!name.is_empty()).then(|| name.into())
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

/// What prepaint hands paint for the image rows on screen.
#[derive(Default)]
pub(crate) struct FigureFrame {
    images: Vec<(Bounds<Pixels>, Art)>,
    /// File names shown faintly on an image's line while it shows no text: where, what, the line's height.
    captions: Vec<(Point<Pixels>, SharedString, f32)>,
}

#[cfg(test)]
impl FigureFrame {
    /// The text it paints: the notes, then the captions.
    pub(crate) fn texts(&self) -> Vec<SharedString> {
        let notes = self.images.iter().filter_map(|(_, art)| match art {
            Art::Note(note) => Some(note.clone()),
            _ => None,
        });
        notes.chain(self.captions.iter().map(|c| c.1.clone())).collect()
    }
}

/// The image rows of `blocks` (each with its window y) on `screen` (window y), with the pixels the editor's
/// [`Images`] holds at the window's scale (in private mode its mosaic, D25), asking for those it lacks.
pub(crate) fn prepaint<'a>(ed: &MarkdownEditor, blocks: impl Iterator<Item = (&'a BlockLayout, f32)>, column_left: f32, screen: Range<f32>, window: &Window) -> FigureFrame {
    let mut frame = FigureFrame::default();
    let transform = ed.display_transform();
    let private = transform.is_some();
    let scale = window.scale_factor();
    let mut images = ed.images.borrow_mut();
    for (layout, y) in blocks {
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
                    Shows::Image => {
                        let device = |v: f32| (v * scale).ceil().max(1.0) as u32;
                        match images.pixels(&f.source, size(device(f.rect.width()), device(f.rect.height())), private) {
                            Ok(Some(pixels)) => Art::Pixels(pixels),
                            Ok(None) => Art::Frame,
                            Err(why) => Art::Note(shown_note(&format!("Can't show this image: {why}").into(), transform)),
                        }
                    }
                    Shows::Pending => Art::Frame,
                    Shows::Placeholder(note) => Art::Note(shown_note(note, transform)),
                };
                frame.images.push((b, art));
            }
            // A line holding only images with no alt text shows their file names faintly (decided 2026-10-24).
            let Some(unit) = slot.unit.as_ref().filter(|u| u.display.text.trim().is_empty()) else { continue };
            if y + slot.top + slot.height < screen.start || row.iter().all(|f| f.caption.is_none()) {
                continue;
            }
            let names: Vec<&str> = row.iter().filter_map(|g| g.caption.as_deref()).collect();
            frame.captions.push((point(px(column_left + unit.inset), px(y + slot.top)), shown_note(&names.join("   ").into(), transform), unit.line_height));
        }
    }
    frame
}

/// Paints what [`prepaint`] gathered: each image in its place, a faint frame for one still loading, a muted line
/// for one that can't be drawn, and the captions.
pub(crate) fn paint(frame: &FigureFrame, style: &EditorStyle, window: &mut Window, cx: &mut App) {
    let font = style.base_font(LineKind::Paragraph);
    let text = |window: &mut Window, cx: &mut App, at: Point<Pixels>, s: &SharedString, color: Hsla, line_height: f32| {
        let run = TextRun { len: s.len(), font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(s.clone(), style.body_size, &[run], None);
        line.paint(at, px(line_height), TextAlign::Left, None, window, cx).ok();
    };
    for (b, art) in &frame.images {
        match art {
            Art::Pixels(pixels) => {
                window.paint_image(*b, *b, Corners::all(px(2.)), pixels.clone(), 0, false).ok();
            }
            Art::Frame => {
                window.paint_quad(quad(*b, Corners::all(px(2.)), style.code_background, px(1.), style.table_border, BorderStyle::default()));
            }
            Art::Note(note) => text(window, cx, b.origin, note, style.muted, f32::from(b.size.height)),
        }
    }
    for (at, names, line_height) in &frame.captions {
        text(window, cx, *at, names, style.muted.opacity(0.6), *line_height);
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
    fn images_pack_side_by_side_then_wrap() {
        let s = size(100.0, 50.0);
        let (at, h) = pack(&[s, s, s], 210.0, 10.0);
        assert_eq!(at, vec![(0.0, 0.0), (110.0, 0.0), (0.0, 60.0)]);
        assert_eq!(h, 110.0);
        let (at, _) = pack(&[size(300.0, 10.0)], 200.0, 10.0);
        assert_eq!(at, vec![(0.0, 0.0)]);
    }
}
