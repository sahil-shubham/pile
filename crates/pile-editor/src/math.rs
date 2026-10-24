//! Math (E6; `e6/code-images.md` §3.2): formulas rendered by RaTeX off the UI thread, kept for layout and paint.
//!
//! - **What renders:** the TeX of each `$…$`, `$$…$$` and ```` ```math ```` block, as the parse decoded it
//!   (`pile_markdown::decoration::MathSpan`), unchanged (row 90). RaTeX is KaTeX-compatible and pure Rust; its
//!   KaTeX fonts are embedded, so a formula looks the same on every machine.
//! - **As pixels, not paths.** RaTeX gives a display list (glyph outlines, rules and paths), rasterised by its
//!   renderer with tiny-skia, or as SVG. The render here is the raster: a straight-alpha image at the window's scale,
//!   which GPUI paints as one textured quad from its sprite atlas (`window.paint_image`), crisp and antialiased like
//!   text. The alternative, each glyph outline as a GPUI `Path`, would be tessellated again every frame and filled
//!   with GPUI's path antialiasing, which is coarser than tiny-skia's coverage at glyph sizes; GPUI's SVG route
//!   rasterises through resvg to the same kind of image, with more work. A formula is drawn in the text's colour
//!   (its `\color{…}` parts keep theirs) on a transparent background.
//! - **Cached by what it draws** (TeX, display style, size, scale and colour), so a page of formulas renders each
//!   once and a keystroke elsewhere renders nothing (row 92). The least recently used renders go when over a byte
//!   budget, and their pixels are handed back to the window to free.
//! - **The last good render stays** (row 91): while a formula's new TeX renders, and when it fails to, its place
//!   ([`MathSlot`]) keeps showing the last render that worked, with the error. A formula that never rendered shows
//!   its source. A place is where the formula starts, moved through every edit ([`Formulas::map`]), so one typed
//!   before another never takes its render, and a new document starts with none ([`Formulas::forget_slots`]).
//! - **Private mode** (D25) asks for a formula's mosaic: rendered, then averaged in cells a third of an em square,
//!   so it has the formula's size and ink where its ink is and none of its shapes, as images show. Real renders
//!   are never painted in private mode, nor mosaics outside it.
//! - **Nothing renders on the UI thread** ([`Formulas::request`]); [`render`] is the pure function a host can also
//!   call on any thread itself. A RaTeX panic is an error, never a crash.

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use gpui::{Context, Hsla, Pixels, RenderImage, Rgba, SharedString, Size, Window, px, size};
use image_frames::{Frame, RgbaImage};
use pile_markdown::syntax::BlockId;
use pile_markdown::{Assoc, ChangeDesc, Track};
use ratex_types::color::Color;
use ratex_types::math_style::MathStyle;

/// A formula to render.
#[derive(Clone, Debug, PartialEq)]
pub struct MathRequest {
    /// The TeX, as the parse decoded it (`MathSpan::tex`).
    pub tex: SharedString,
    /// Display style (`$$…$$`, a math block); else text style (`$…$`).
    pub display: bool,
    /// The size of an em: the font size of the text around it.
    pub font_size: Pixels,
    /// Device pixels per pixel (`window.scale_factor()`).
    pub scale: f32,
    /// The text's colour.
    pub color: Hsla,
    /// Private mode (D25): the render's mosaic.
    pub private: bool,
}

impl MathRequest {
    fn key(&self) -> Key {
        let rgba = Rgba::from(self.color);
        let byte = |c: f32| u32::from((c.clamp(0., 1.) * 255.).round() as u8);
        Key {
            tex: self.tex.clone(),
            display: self.display,
            font_size: (self.font_size / px(1.)).to_bits(),
            scale: self.scale.to_bits(),
            color: byte(rgba.r) << 24 | byte(rgba.g) << 16 | byte(rgba.b) << 8 | byte(rgba.a),
            private: self.private,
        }
    }
}

/// What a render is cached by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    tex: SharedString,
    display: bool,
    font_size: u32,
    scale: u32,
    color: u32,
    private: bool,
}

/// A rendered formula.
#[derive(Debug)]
pub struct Formula {
    /// Straight-alpha BGRA pixels at the request's scale, [`PAD`] all round.
    pub image: Arc<RenderImage>,
    /// The image's size in pixels (its device pixels over the scale).
    pub size: Size<Pixels>,
    /// From the image's top to the formula's baseline: an inline formula's baseline sits on its line's, and a line
    /// holding one taller than the line grows to fit it (PLAN E6, decided 2026-10-24).
    pub ascent: Pixels,
    /// A mosaic, for private mode (D25): painted only there, as a real render is only outside it.
    pub private: bool,
}

/// The margin round a render, in pixels, so antialiased edges and italic overhangs aren't cut off.
pub const PAD: f32 = 1.;

/// Renders `request` (any thread). The error is RaTeX's message: TeX it can't read, or a formula too big to draw.
pub fn render(request: &MathRequest) -> Result<Formula, SharedString> {
    let em = request.font_size / px(1.);
    let scale = request.scale;
    if !(em.is_finite() && em > 0. && scale.is_finite() && scale > 0.) {
        return Err("no size to render at".into());
    }
    let rgba = Rgba::from(request.color);
    let run = || -> Result<(Vec<u8>, u32, u32, f64), String> {
        let nodes = ratex_parser::parse(&request.tex).map_err(|e| e.message)?;
        let options = ratex_layout::LayoutOptions {
            style: if request.display { MathStyle::Display } else { MathStyle::Text },
            color: Color { r: rgba.r, g: rgba.g, b: rgba.b, a: rgba.a },
            ..Default::default()
        };
        let tree = ratex_layout::layout(&nodes, &options);
        ratex_layout::validate_layout(&tree)?;
        let list = ratex_layout::to_display_list(&tree);
        let render = ratex_render::RenderOptions {
            font_size: em,
            padding: PAD,
            background_color: Color { r: 0., g: 0., b: 0., a: 0. },
            device_pixel_ratio: scale,
            ..Default::default()
        };
        let png = ratex_render::render_to_png(&list, &render)?;
        let (mut bgra, width, height) = decode(&png)?;
        if request.private {
            mosaic(&mut bgra, width as usize, height as usize, (em * scale / 3.).round().max(2.) as usize);
        }
        Ok((bgra, width, height, list.height))
    };
    let (bgra, width, height, ascent) = match catch_unwind(AssertUnwindSafe(run)) {
        Ok(Ok(rendered)) => rendered,
        Ok(Err(message)) => return Err(message.into()),
        Err(_) => return Err("the math renderer failed on this formula".into()),
    };
    let buffer = RgbaImage::from_raw(width, height, bgra).ok_or_else(|| SharedString::from("a render of the wrong size"))?;
    Ok(Formula {
        image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])),
        size: size(px(width as f32 / scale), px(height as f32 / scale)),
        ascent: px(PAD + ascent as f32 * em),
        private: request.private,
    })
}

/// `bgra` (straight alpha, `width` × `height`) in cells `cell` pixels square, each the average of its pixels: the
/// formula's ink where it is and none of its shapes (private mode, D25).
fn mosaic(bgra: &mut [u8], width: usize, height: usize, cell: usize) {
    for y0 in (0..height).step_by(cell) {
        for x0 in (0..width).step_by(cell) {
            let (y1, x1) = ((y0 + cell).min(height), (x0 + cell).min(width));
            // Colour weighted by alpha, so the transparent background doesn't darken the ink.
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for p in bgra[(y * width + x0) * 4..(y * width + x1) * 4].as_chunks::<4>().0 {
                    let a = u64::from(p[3]);
                    for (s, &c) in sum.iter_mut().zip(&p[..3]) {
                        *s += u64::from(c) * a;
                    }
                    sum[3] += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let average = match sum[3] {
                0 => [0; 4],
                a => [(sum[0] / a) as u8, (sum[1] / a) as u8, (sum[2] / a) as u8, (a / n) as u8],
            };
            for y in y0..y1 {
                for p in bgra[(y * width + x0) * 4..(y * width + x1) * 4].as_chunks_mut::<4>().0 {
                    *p = average;
                }
            }
        }
    }
}

/// RaTeX's PNG (8-bit straight RGBA) as GPUI's BGRA.
fn decode(png_bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info().map_err(|e| e.to_string())?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut pixels).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return Err(format!("unexpected PNG format {:?} {:?}", info.color_type, info.bit_depth));
    }
    pixels.truncate(info.buffer_size());
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok((pixels, info.width, info.height))
}

/// A formula's place, whose last good render shows while its TeX is being rendered or doesn't render: the block
/// holding it (for the slot to go with the block) and where it starts in the document, which [`Formulas::map`]
/// moves through each edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MathSlot {
    pub block: BlockId,
    pub at: usize,
}

/// What to draw for a formula.
#[derive(Clone, Debug, Default)]
pub struct MathShown {
    /// The render to draw: the formula's own, or while that's on its way or failed, the slot's last good one.
    /// `None` until the slot first renders: the formula shows as its source.
    pub formula: Option<Arc<Formula>>,
    /// Why the formula's current TeX doesn't render, to show while the caret is in it.
    pub error: Option<SharedString>,
    /// Whether `formula` is the render of the TeX asked for.
    pub current: bool,
}

/// Bytes of rendered pixels kept before the least recently used go. A formula is a few kilobytes at 2×; the 228 in
/// Sahil's notes come to well under a megabyte.
const BUDGET: usize = 16 << 20;

/// Renders kept, failed ones included, before the least recently used go.
const KEEP: usize = 4096;

struct Done {
    result: Result<Arc<Formula>, SharedString>,
    bytes: usize,
    used: u64,
}

/// Rendered formulas, renders waiting, and each slot's last good render. The editor holds one; layout asks it,
/// [`Formulas::request`] sends what it lacks to the background executor.
#[derive(Default)]
pub struct Formulas {
    done: HashMap<Key, Done>,
    /// Bytes of pixels in `done`.
    bytes: usize,
    queue: Vec<(Key, MathRequest)>,
    pending: HashSet<Key>,
    /// Each block's slots' last good renders, by where the formula starts.
    last_good: HashMap<BlockId, HashMap<usize, Arc<Formula>>>,
    /// Pixels no longer kept, to be freed on the GPU by [`Formulas::drop_evicted`].
    evicted: Vec<Arc<RenderImage>>,
    /// A use counter, and its value when the current frame began: renders used since are on screen and stay.
    clock: u64,
    frame: u64,
}

impl Formulas {
    /// Marks the start of a frame: renders asked for from now on are on screen and stay however full the budget is.
    pub fn begin_frame(&mut self) {
        self.clock += 1;
        self.frame = self.clock;
    }

    /// What to draw for the formula `request` at `slot`. A render not made yet is queued for
    /// [`Formulas::request`].
    pub fn get(&mut self, slot: MathSlot, request: &MathRequest) -> MathShown {
        let key = request.key();
        self.clock += 1;
        let clock = self.clock;
        if let Some(done) = self.done.get_mut(&key) {
            done.used = clock;
            match &done.result {
                Ok(formula) => {
                    let formula = formula.clone();
                    if let Some(old) = self.last_good.entry(slot.block).or_default().insert(slot.at, formula.clone())
                        && !Arc::ptr_eq(&old, &formula)
                    {
                        self.release([old]);
                    }
                    return MathShown { formula: Some(formula), error: None, current: true };
                }
                Err(error) => {
                    let error = Some(error.clone());
                    return MathShown { formula: self.last_good_of(slot), error, current: false };
                }
            }
        }
        if self.pending.insert(key.clone()) {
            self.queue.push((key, request.clone()));
        }
        MathShown { formula: self.last_good_of(slot), error: None, current: false }
    }

    fn last_good_of(&self, slot: MathSlot) -> Option<Arc<Formula>> {
        self.last_good.get(&slot.block)?.get(&slot.at).cloned()
    }

    /// Moves every slot through `changes`, as its formula's start moves: text typed at its start goes before it.
    /// A slot whose formula's first character (its `$` or fence) was deleted goes.
    pub fn map(&mut self, changes: &ChangeDesc) {
        if changes.is_empty() || self.last_good.is_empty() {
            return;
        }
        let mut gone = Vec::new();
        for slots in self.last_good.values_mut() {
            for (at, formula) in std::mem::take(slots) {
                match changes.map_pos_tracked(at, Assoc::After, Track::After) {
                    Some(at) => {
                        slots.insert(at, formula);
                    }
                    None => gone.push(formula),
                }
            }
        }
        self.last_good.retain(|_, slots| !slots.is_empty());
        self.release(gone);
    }

    /// Forgets the last good renders of the blocks `keep` says are gone.
    pub fn retain_blocks(&mut self, keep: impl Fn(BlockId) -> bool) {
        let gone: Vec<BlockId> = self.last_good.keys().copied().filter(|&b| !keep(b)).collect();
        for block in gone {
            if let Some(old) = self.last_good.remove(&block) {
                self.release(old.into_values());
            }
        }
    }

    /// Forgets every slot's last good render: a new document, whose blocks' ids say nothing of the old one's. The
    /// renders themselves stay, kept by what they draw.
    pub fn forget_slots(&mut self) {
        let old = std::mem::take(&mut self.last_good);
        self.release(old.into_values().flat_map(HashMap::into_values));
    }

    /// Whether nothing is queued or rendering.
    pub fn is_idle(&self) -> bool {
        self.pending.is_empty()
    }

    /// Renders asked for so far, made or on their way (tests count what layout asks for).
    #[cfg(test)]
    pub(crate) fn asked(&self) -> usize {
        self.done.len() + self.pending.len()
    }

    /// Frees on the GPU the pixels no longer kept.
    pub fn drop_evicted(&mut self, window: &mut Window) {
        for image in self.evicted.drain(..) {
            window.drop_image(image).ok();
        }
    }

    /// Renders what layout asked for on the background executor. Each render is kept in the `Formulas` that
    /// `formulas` finds in the entity, and then `landed` runs (to relayout and repaint).
    pub fn request<E: 'static>(
        &mut self,
        cx: &mut Context<E>,
        formulas: fn(&mut E) -> &mut Formulas,
        landed: fn(&mut E, &mut Context<E>),
    ) {
        let background = cx.background_executor().clone();
        for (key, request) in std::mem::take(&mut self.queue) {
            let background = background.clone();
            cx.spawn(async move |this, cx| {
                let result = background.spawn(async move { render(&request).map(Arc::new) }).await;
                this.update(cx, |entity, cx| {
                    if formulas(entity).landed(key, result) {
                        landed(entity, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Keeps a render, then drops the least recently used over the budget; false if it wasn't asked for.
    fn landed(&mut self, key: Key, result: Result<Arc<Formula>, SharedString>) -> bool {
        if !self.pending.remove(&key) {
            if let Ok(formula) = result {
                self.evicted.push(formula.image.clone());
            }
            return false;
        }
        let bytes = result.as_ref().map_or(0, |f| (0..f.image.frame_count()).filter_map(|i| f.image.as_bytes(i)).map(<[u8]>::len).sum());
        self.clock += 1;
        self.bytes += bytes;
        if let Some(old) = self.done.insert(key, Done { result, bytes, used: self.clock }) {
            self.bytes -= old.bytes;
            if let Ok(formula) = old.result {
                self.release([formula]);
            }
        }
        while self.bytes > BUDGET || self.done.len() > KEEP {
            let oldest = self.done.iter().filter(|(_, d)| d.used < self.frame).min_by_key(|(_, d)| d.used).map(|(k, _)| k.clone());
            let Some(key) = oldest else { break };
            if let Some(done) = self.done.remove(&key) {
                self.bytes -= done.bytes;
                if let Ok(formula) = done.result {
                    self.release([formula]);
                }
            }
        }
        true
    }

    /// Hands the pixels of `formulas`, just let go of, back to the window unless a render or a slot still holds them.
    fn release(&mut self, formulas: impl IntoIterator<Item = Arc<Formula>>) {
        let mut gone: Vec<Arc<Formula>> = Vec::new();
        for formula in formulas {
            let held = gone.iter().any(|f| Arc::ptr_eq(f, &formula))
                || self.done.values().any(|d| d.result.as_ref().is_ok_and(|f| Arc::ptr_eq(f, &formula)))
                || self.last_good.values().flat_map(HashMap::values).any(|f| Arc::ptr_eq(f, &formula));
            if !held {
                gone.push(formula);
            }
        }
        self.evicted.extend(gone.iter().map(|f| f.image.clone()));
    }
}

#[cfg(test)]
mod tests;
