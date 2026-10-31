//! Images (D18, E6; `e6/code-images.md` §2): the host's [`ImageSource`] finds and reads them off the UI thread, and
//! [`Images`] keeps what it said for layout and paint.
//!
//! - **The editor does no I/O and resolves no paths.** It hands the source a reference as written (`![a](x.png)`,
//!   `![[x.png|500]]`, `<img src=… width=…>`), never rewritten (row 108); the host answers with its size or why it
//!   can't be shown, and later with its pixels.
//! - **Sizes and pixels are kept apart.** A size is a few bytes and is kept, so an image's row keeps its height after
//!   its pixels are dropped and a known size never waits on pixels. Pixels are decoded at the drawn size times the
//!   window's scale and kept in an LRU under a byte budget; what it drops is handed back to the window to free
//!   (`window.drop_image`), never left on the GPU.
//! - **Shown size (PLAN E6, decided 2026-10-24):** an image shows at its own DPI, so a Retina screenshot (144 dpi)
//!   takes the room it had on screen, as Preview and Notes show it; Obsidian's `|500` and `|500x300`, `<img width
//!   height>` and `zoom` as written; and never wider than the column, aspect kept ([`ImageSize::fit`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{Context, RenderImage, SharedString, Size, Window, size};

/// The host's images (D18). Both calls run on the background executor, never on the UI thread.
pub trait ImageSource: Send + Sync + 'static {
    /// What `reference` (an image's source as written: `![alt](dest)`, `![[name|500]]` or `<img …>`) shows, from the
    /// file's header only.
    fn info(&self, reference: &str) -> ImageInfo;

    /// `reference`'s pixels, scaled down to fit `max` (device pixels) and never up. In private mode (D25), a coarse
    /// mosaic of it instead, so a page with images still looks like one and nothing in them can be made out.
    fn load(&self, reference: &str, max: Size<u32>, private: bool) -> Result<Arc<RenderImage>, SharedString>;
}

/// What an image reference shows.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageInfo {
    Size(ImageSize),
    /// Nowhere to be found: the target as written.
    Missing(SharedString),
    /// On the web, and not loaded (D24: a page never calls out to the network): the URL.
    Remote(SharedString),
    /// A file that isn't an image the host can read: why.
    Unreadable(SharedString),
    /// Not here but on the user's other devices, and being brought here now.
    Fetching,
    /// Not here but on the user's other devices, and they can't be reached now; asked again when images change.
    Offline,
}

impl ImageInfo {
    /// The line a reference that can't be drawn shows instead (row 101), muted, at a fixed height.
    pub fn placeholder(&self) -> Option<SharedString> {
        match self {
            ImageInfo::Size(_) => None,
            ImageInfo::Missing(target) => Some(format!("Image not found: {target}").into()),
            ImageInfo::Remote(url) => Some(format!("Image on the web, not loaded: {url}").into()),
            ImageInfo::Unreadable(why) => Some(format!("Can't show this image: {why}").into()),
            ImageInfo::Fetching => Some("Getting this image from your devices…".into()),
            ImageInfo::Offline => Some("On another device. Shows once online.".into()),
        }
    }
}

/// A length a reference asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    /// CSS pixels, which are points.
    Points(f32),
    /// Of the column's width.
    Percent(f32),
}

/// An image's size, and the size its reference asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageSize {
    /// Pixels in the file.
    pub pixels: Size<u32>,
    /// The size it had on screen, in points: its pixels at its DPI (72 when the file doesn't say).
    pub natural: Size<f32>,
    /// What the reference asks for: `|500`, `|500x300`, `<img width height>`. A height in percent asks for nothing,
    /// as in CSS, where the column has no height to take a share of.
    pub width: Option<Length>,
    pub height: Option<Length>,
    /// `style="zoom:50%"`: a factor on whatever size the rest gives; 1 when not asked.
    pub zoom: f32,
    /// What the host knows the file by, changing when the file does (pile: its path, length and modification
    /// time). When files change ([`Images::images_changed`]) a size that comes back with another stamp drops the
    /// image's decoded pixels, so an overwritten image is read again; 0 when the host can't tell.
    pub stamp: u64,
}

/// Points per inch: the DPI at which a pixel is a point.
const POINTS_PER_INCH: f32 = 72.;

impl ImageSize {
    /// `pixels` at `dpi` (horizontal, vertical), asking for nothing; a DPI that isn't positive counts as 72.
    pub fn at_dpi(pixels: Size<u32>, dpi: Size<f32>) -> ImageSize {
        let points = |px: u32, dpi: f32| {
            let dpi = if dpi.is_finite() && dpi > 0. { dpi } else { POINTS_PER_INCH };
            px as f32 * POINTS_PER_INCH / dpi
        };
        ImageSize {
            pixels,
            natural: size(points(pixels.width, dpi.width), points(pixels.height, dpi.height)),
            width: None,
            height: None,
            zoom: 1.,
            stamp: 0,
        }
    }

    /// The size it's drawn at in a column `column` points wide: as asked, else its natural size; times its zoom;
    /// then scaled down, aspect kept, to the column's width.
    pub fn fit(&self, column: f32) -> Size<f32> {
        let column = column.max(1.);
        let natural = size(self.natural.width.max(1.), self.natural.height.max(1.));
        let aspect = natural.height / natural.width;
        let width = self.width.map(|w| match w {
            Length::Points(p) => p,
            Length::Percent(p) => column * p / 100.,
        });
        let height = self.height.and_then(|h| match h {
            Length::Points(p) => Some(p),
            Length::Percent(_) => None,
        });
        let (w, h) = match (width, height) {
            (Some(w), Some(h)) => (w, h),
            (Some(w), None) => (w, w * aspect),
            (None, Some(h)) => (h / aspect, h),
            (None, None) => (natural.width, natural.height),
        };
        let zoom = if self.zoom.is_finite() && self.zoom > 0. { self.zoom } else { 1. };
        let (w, h) = (w.max(1.) * zoom, h.max(1.) * zoom);
        if w > column { size(column, h * column / w) } else { size(w, h) }
    }
}

/// The size an image's row takes in a column `column` points wide until its size is known (`e6/code-images.md`
/// §2.4): a 16:9 frame at most 480 points wide.
pub fn estimate(column: f32) -> Size<f32> {
    let width = column.clamp(1., 480.);
    size(width, width * 9. / 16.)
}

/// Decoded pixels kept before the least recently used go (`e6/code-images.md` §2.3: the 64 images of Sahil's notes
/// come to 198 MB at 1,600 px; a page shows a few at a time).
const BUDGET: usize = 64 << 20;

/// Sizes kept before the least recently used half goes: a few bytes each.
const KEEP_INFOS: usize = 4096;

/// Decodes are asked for in steps of this many device pixels, so dragging a window's edge doesn't decode every
/// image at every width it passes.
const STEP: u32 = 128;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PixelKey {
    reference: SharedString,
    max: (u32, u32),
    private: bool,
}

struct Decoded {
    image: Arc<RenderImage>,
    bytes: usize,
    used: u64,
}

/// What the source said about a reference.
struct Known {
    info: ImageInfo,
    used: u64,
    /// `Images::files` when it was said.
    files: u64,
}

/// What the host said about each image: sizes, decoded pixels, and what's waiting for it. The editor holds one;
/// layout asks it, [`Images::request`] sends what it lacks to the background executor.
#[derive(Default)]
pub struct Images {
    source: Option<Arc<dyn ImageSource>>,
    /// Bumped whenever answers in flight stop counting (a new source, files changed).
    generation: u64,
    /// Bumped whenever what layout reads (a size, the source) changes, so laid-out rows are placed again.
    revision: u64,
    /// What the source said about each reference, when it was last used, and the `files` it was said at.
    infos: HashMap<SharedString, Known>,
    /// Bumped whenever files may have changed: what was said before is asked again when next wanted.
    files: u64,
    /// Sizes to ask for, in order; `info_pending` also holds those asked and not back yet.
    info_queue: Vec<SharedString>,
    info_pending: HashSet<SharedString>,
    decoded: HashMap<PixelKey, Decoded>,
    /// Bytes held in `decoded`.
    bytes: usize,
    /// Loads that failed, until files change: one per image and mosaic or not (the latest size asked), and only
    /// for images whose size is kept, so browsing can't grow it without bound.
    failed: HashMap<PixelKey, SharedString>,
    pixel_queue: Vec<PixelKey>,
    pixel_pending: HashSet<PixelKey>,
    /// Pixels no longer kept, to be freed on the GPU by [`Images::drop_evicted`].
    evicted: Vec<Arc<RenderImage>>,
    /// A use counter, and its value when the current frame began: pixels used since are on screen and never evicted.
    clock: u64,
    frame: u64,
}

impl Images {
    /// Images from `source`; `None` shows none. What the old source said is dropped.
    pub fn set_source(&mut self, source: Option<Arc<dyn ImageSource>>) {
        self.source = source;
        self.generation += 1;
        self.revision += 1;
        self.infos.clear();
        self.info_queue.clear();
        self.info_pending.clear();
        self.failed.clear();
        self.pixel_queue.clear();
        self.pixel_pending.clear();
        self.evicted.extend(self.decoded.drain().map(|(_, d)| d.image));
        self.bytes = 0;
    }

    pub fn has_source(&self) -> bool {
        self.source.is_some()
    }

    /// The host's source, if it gave one.
    pub fn source(&self) -> Option<&Arc<dyn ImageSource>> {
        self.source.as_ref()
    }

    /// Changes with every answer layout reads: a size landing, a new source, files changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Files may have appeared, gone or been overwritten since (the window was activated, the host stored an image).
    /// Every reference is asked about again when layout next wants it, so only images on screen are read; answers
    /// in flight are dropped (`e6/code-images.md` §2.5). Until the new answer lands each keeps showing what was
    /// said, so no row changes height; an answer that differs (another size, or a stamp: the file changed) drops
    /// the image's decoded pixels.
    pub fn images_changed(&mut self) {
        self.generation += 1;
        self.revision += 1;
        self.files += 1;
        self.info_queue.clear();
        self.info_pending.clear();
        self.failed.clear();
        self.pixel_queue.clear();
        self.pixel_pending.clear();
    }

    /// Marks the start of a frame: pixels asked for from now on are on screen and stay however full the budget is.
    pub fn begin_frame(&mut self) {
        self.clock += 1;
        self.frame = self.clock;
    }

    /// What `reference` shows, if the source has said; else it's queued for [`Images::request`]. Said before files
    /// changed, it's returned and asked again.
    pub fn info(&mut self, reference: &str) -> Option<&ImageInfo> {
        self.source.as_ref()?;
        self.clock += 1;
        let clock = self.clock;
        let ask = match self.infos.get_mut(reference) {
            Some(known) => {
                known.used = clock;
                known.files != self.files && !matches!(known.info, ImageInfo::Remote(_))
            }
            None => true,
        };
        if ask && !self.info_pending.contains(reference) {
            let reference = SharedString::from(reference.to_owned());
            self.info_pending.insert(reference.clone());
            self.info_queue.push(reference);
        }
        self.infos.get(reference).map(|known| &known.info)
    }

    /// What the source said about `reference`, if it has, asking nothing: the row of a unit not laid out.
    pub fn known(&self, reference: &str) -> Option<&ImageInfo> {
        self.source.as_ref()?;
        self.infos.get(reference).map(|known| &known.info)
    }

    /// `reference`'s pixels to draw in `max` device pixels (the drawn size times the scale; `private`: its mosaic),
    /// decoded to fit `max` rounded up to a step of 128. While they're decoding, the same image at another size if
    /// one is kept, else `None`; a failed load is remembered until [`Images::images_changed`].
    pub fn pixels(
        &mut self,
        reference: &str,
        max: Size<u32>,
        private: bool,
    ) -> Result<Option<Arc<RenderImage>>, SharedString> {
        if self.source.is_none() {
            return Ok(None);
        }
        let step = |n: u32| n.max(1).div_ceil(STEP) * STEP;
        let key = PixelKey { reference: reference.to_owned().into(), max: (step(max.width), step(max.height)), private };
        self.clock += 1;
        let clock = self.clock;
        if let Some(decoded) = self.decoded.get_mut(&key) {
            decoded.used = clock;
            return Ok(Some(decoded.image.clone()));
        }
        if let Some(error) = self.failed.get(&key) {
            return Err(error.clone());
        }
        if self.pixel_pending.insert(key.clone()) {
            self.pixel_queue.push(key);
        }
        let stand_in = self
            .decoded
            .iter_mut()
            .filter(|(k, _)| &*k.reference == reference && k.private == private)
            .max_by_key(|(k, _)| u64::from(k.max.0) * u64::from(k.max.1))
            .map(|(_, d)| {
                d.used = clock;
                d.image.clone()
            });
        Ok(stand_in)
    }

    /// Whether nothing is queued or in flight.
    pub fn is_idle(&self) -> bool {
        self.info_pending.is_empty() && self.pixel_pending.is_empty()
    }

    /// Frees on the GPU the pixels no longer kept.
    pub fn drop_evicted(&mut self, window: &mut Window) {
        for image in self.evicted.drain(..) {
            window.drop_image(image).ok();
        }
    }

    /// Sends what layout asked for and the host hasn't said to the source, on the background executor. Each answer
    /// is kept in the `Images` that `images` finds in the entity, and then `landed` runs (to relayout and repaint).
    pub fn request<E: 'static>(
        &mut self,
        cx: &mut Context<E>,
        images: fn(&mut E) -> &mut Images,
        landed: fn(&mut E, &mut Context<E>),
    ) {
        let Some(source) = self.source.clone() else { return };
        let generation = self.generation;
        let background = cx.background_executor().clone();
        for reference in std::mem::take(&mut self.info_queue) {
            let (source, background) = (source.clone(), background.clone());
            cx.spawn(async move |this, cx| {
                let asked = reference.clone();
                let info = background.spawn(async move { source.info(&asked) }).await;
                this.update(cx, |entity, cx| {
                    if images(entity).info_landed(generation, reference, info) {
                        landed(entity, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
        for key in std::mem::take(&mut self.pixel_queue) {
            let (source, background) = (source.clone(), background.clone());
            cx.spawn(async move |this, cx| {
                let asked = key.clone();
                let loaded = background
                    .spawn(async move { source.load(&asked.reference, size(asked.max.0, asked.max.1), asked.private) })
                    .await;
                this.update(cx, |entity, cx| {
                    if images(entity).pixels_landed(generation, key, loaded) {
                        landed(entity, cx);
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    /// Keeps a size the source gave; if it differs from what was said before (the file changed), the image's decoded
    /// pixels and failed loads go, so it's read again. False if it's for an older generation.
    fn info_landed(&mut self, generation: u64, reference: SharedString, info: ImageInfo) -> bool {
        if generation != self.generation || !self.info_pending.remove(&reference) {
            return false;
        }
        self.clock += 1;
        let known = Known { info, used: self.clock, files: self.files };
        let changed = match self.infos.insert(reference.clone(), known) {
            Some(old) if old.info == self.infos[&reference].info => false,
            Some(_) => {
                let stale: Vec<PixelKey> = self.decoded.keys().filter(|k| k.reference == reference).cloned().collect();
                for key in stale {
                    self.evict(&key);
                }
                self.failed.retain(|k, _| k.reference != reference);
                true
            }
            None => true,
        };
        if changed {
            self.revision += 1;
        }
        if self.infos.len() > KEEP_INFOS {
            let mut ages: Vec<u64> = self.infos.values().map(|v| v.used).collect();
            let half = ages.len() / 2;
            let (_, median, _) = ages.select_nth_unstable(half);
            let median = *median;
            self.infos.retain(|_, v| v.used >= median);
            let infos = &self.infos;
            self.failed.retain(|k, _| infos.contains_key(&k.reference));
        }
        changed
    }

    /// Keeps pixels the source gave, dropping the same image's other sizes and then the least recently used pixels
    /// over the budget; false if they're for an older generation.
    fn pixels_landed(
        &mut self,
        generation: u64,
        key: PixelKey,
        loaded: Result<Arc<RenderImage>, SharedString>,
    ) -> bool {
        if generation != self.generation || !self.pixel_pending.remove(&key) {
            if let Ok(image) = loaded {
                self.evicted.push(image);
            }
            return false;
        }
        let image = match loaded {
            Ok(image) => image,
            Err(error) => {
                self.failed.retain(|k, _| k.reference != key.reference || k.private != key.private);
                self.failed.insert(key, error);
                return true;
            }
        };
        let others: Vec<PixelKey> = self
            .decoded
            .keys()
            .filter(|k| k.reference == key.reference && k.private == key.private)
            .cloned()
            .collect();
        for other in others {
            self.evict(&other);
        }
        let bytes = (0..image.frame_count()).filter_map(|i| image.as_bytes(i)).map(<[u8]>::len).sum();
        self.clock += 1;
        self.bytes += bytes;
        if let Some(old) = self.decoded.insert(key, Decoded { image, bytes, used: self.clock }) {
            self.bytes -= old.bytes;
            self.evicted.push(old.image);
        }
        while self.bytes > BUDGET {
            let oldest = self
                .decoded
                .iter()
                .filter(|(_, d)| d.used < self.frame)
                .min_by_key(|(_, d)| d.used)
                .map(|(k, _)| k.clone());
            match oldest {
                Some(k) => self.evict(&k),
                None => break,
            }
        }
        true
    }

    fn evict(&mut self, key: &PixelKey) {
        if let Some(d) = self.decoded.remove(key) {
            self.bytes -= d.bytes;
            self.evicted.push(d.image);
        }
    }
}

#[cfg(test)]
mod tests;
