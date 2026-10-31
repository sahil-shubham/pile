//! The image viewer (PLAN E6, decided with Sahil 2026-10-25: "the basics of an image opener"): a click on an image,
//! in its row or in the preview under the caret's line ([`crate::EditorEvent::OpenImage`]), opens it over the
//! window, fitted to it; the host places the [`ImageViewer`] over its page and drops it on [`ViewerEvent::Closed`].
//!
//! - **Fit** is the whole image in the view with a margin, never larger than 100 %: the image's own size at its
//!   DPI, so a Retina screenshot at 100 % is one of its pixels to one of the screen's, as the page and Preview
//!   show it. Pixels are decoded off the UI thread at the size shown times the window's scale; zooming in past
//!   that decodes the image whole, once, so it stays sharp up to its own pixels.
//! - **Zoom** around the pointer: a pinch (the trackpad's, or two fingers on the iPhone), a mouse wheel, ⌘ with a
//!   trackpad scroll, ⌘+ and ⌘− (25 % steps), ⌘0 for 100 % and ⌘9 for fit (Preview's keys). Double-click (double
//!   tap) toggles fit and 100 % around the pointer. Zoom runs from fit to 1,600 %.
//! - **Pan** by dragging, or by a trackpad's or a finger's scroll; the image never leaves the view's edges, and an
//!   image smaller than the view on one axis stays centred on it.
//! - **Esc**, a click outside the image or Done closes it; ← and → step through the page's images, in order.
//! - Under it, the file's name, its size in pixels, its place among the page's images and the zoom.
//! - **Private mode** (D25): the image is its mosaic and the name goes through the display transform.
//! - **As a page** ([`ImageViewer::page`]): an image file opened as the window's page shows in a viewer of its own,
//!   fitted, zoomed and panned the same way, but with nothing to close: no Done, no bar (the host captions it), and
//!   Esc, a click off the image, ← and → are the host's.
//!
//! [`Zoom`] holds the geometry, apart from GPUI, so it is tested as plain arithmetic.

use std::ops::Range;
use std::sync::Arc;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, BorderStyle, Bounds, ContentMask, Context, Corners, CursorStyle, Entity, EventEmitter, FocusHandle, Focusable, Hsla,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PinchEvent, Pixels, Point,
    Render, RenderImage, ScrollDelta, ScrollWheelEvent, SharedString, Size, Styled, Window, actions, canvas, div, point, px, quad, size,
};

use crate::editor::MarkdownEditor;
use crate::figure::PageImage;
use crate::image::{ImageInfo, ImageSource};
use crate::layout::DisplayTransform;
use crate::style::EditorStyle;

actions!(
    image_viewer,
    [
        /// Esc: closes the viewer.
        Close,
        /// ⌘+: 25 % closer, around the pointer.
        ZoomIn,
        /// ⌘−: 25 % further, around the pointer.
        ZoomOut,
        /// ⌘0: 100 %, around the pointer.
        ActualSize,
        /// ⌘9: the whole image in the view.
        ZoomToFit,
        /// ←: the page's image before this one.
        Previous,
        /// →: the page's image after this one.
        Next,
    ]
);

/// The viewer's key context.
pub const CONTEXT: &str = "ImageViewer";

/// The viewer's keys, in [`CONTEXT`]. GPUI ranks a context-free binding as deep as the innermost context, so a host
/// with its own context-free ⌘= ⌘− ⌘0 (pile's text size) binds these after its own: the later binding wins the tie.
pub fn key_bindings() -> Vec<KeyBinding> {
    let at = Some(CONTEXT);
    vec![
        KeyBinding::new("escape", Close, at),
        KeyBinding::new("cmd-=", ZoomIn, at),
        KeyBinding::new("cmd-+", ZoomIn, at),
        KeyBinding::new("cmd--", ZoomOut, at),
        KeyBinding::new("cmd-0", ActualSize, at),
        KeyBinding::new("cmd-9", ZoomToFit, at),
        KeyBinding::new("left", Previous, at),
        KeyBinding::new("right", Next, at),
    ]
}

/// What the viewer tells its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewerEvent {
    /// Esc, a click outside the image or Done: the host drops the viewer and gives the page its focus back.
    Closed,
}

/// The room left around the image at fit.
pub const MARGIN: f32 = 24.0;
/// The most the viewer magnifies: 1,600 % of the image's own size.
pub const MAX_SCALE: f32 = 16.0;
/// ⌘+ and ⌘−'s step.
pub const STEP: f32 = 1.25;
/// A press that moves less than this before it lifts is a click, not a drag.
const CLICK_SLOP: f32 = 4.0;
/// The bar under the image, and the room for Done above it.
const BAR: f32 = 36.0;

/// The viewer's geometry: an image `natural` points big at 100 %, shown at `scale` in a view `view` big, its centre
/// `offset` from the view's. All in points, from the view's top-left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub natural: Size<f32>,
    pub view: Size<f32>,
    pub scale: f32,
    pub offset: Point<f32>,
    /// Still at fit, following the view's size when it changes (until zoomed).
    pub fitted: bool,
}

impl Zoom {
    /// `natural` fitted in `view`.
    pub fn new(natural: Size<f32>, view: Size<f32>) -> Zoom {
        let natural = size(natural.width.max(1.0), natural.height.max(1.0));
        let mut zoom = Zoom { natural, view, scale: 1.0, offset: point(0.0, 0.0), fitted: true };
        zoom.fit();
        zoom
    }

    /// The scale that shows the whole image inside the view's margin, never above 100 %.
    pub fn fit_scale(&self) -> f32 {
        let room = |v: f32| (v - 2.0 * MARGIN).max(1.0);
        (room(self.view.width) / self.natural.width).min(room(self.view.height) / self.natural.height).min(1.0)
    }

    pub fn max_scale(&self) -> f32 {
        MAX_SCALE.max(self.fit_scale())
    }

    /// Back to fit, centred.
    pub fn fit(&mut self) {
        self.scale = self.fit_scale();
        self.offset = point(0.0, 0.0);
        self.fitted = true;
    }

    pub fn is_fit(&self) -> bool {
        (self.scale - self.fit_scale()).abs() < 1e-4
    }

    /// The image's size as shown.
    pub fn shown(&self) -> Size<f32> {
        size(self.natural.width * self.scale, self.natural.height * self.scale)
    }

    /// The image's place in the view: its top-left and size.
    pub fn bounds(&self) -> (Point<f32>, Size<f32>) {
        let s = self.shown();
        let x = self.view.width / 2.0 + self.offset.x - s.width / 2.0;
        let y = self.view.height / 2.0 + self.offset.y - s.height / 2.0;
        (point(x, y), s)
    }

    /// Whether `at` (view coordinates) is on the image.
    pub fn contains(&self, at: Point<f32>) -> bool {
        let (o, s) = self.bounds();
        o.x <= at.x && at.x < o.x + s.width && o.y <= at.y && at.y < o.y + s.height
    }

    /// Zooms by `factor`, keeping the image's point under `at` (view coordinates) under it, within fit and
    /// [`Zoom::max_scale`]; the pan is then held inside the view's edges.
    pub fn zoom_at(&mut self, factor: f32, at: Point<f32>) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let old = self.scale;
        let new = (old * factor).clamp(self.fit_scale(), self.max_scale());
        if (new - old).abs() < 1e-6 {
            return;
        }
        let k = new / old;
        let centre = point(self.view.width / 2.0 + self.offset.x, self.view.height / 2.0 + self.offset.y);
        let centre = point(at.x - (at.x - centre.x) * k, at.y - (at.y - centre.y) * k);
        self.offset = point(centre.x - self.view.width / 2.0, centre.y - self.view.height / 2.0);
        self.scale = new;
        self.fitted = self.is_fit();
        self.clamp();
    }

    /// Moves the image by `delta`, inside the view's edges.
    pub fn pan(&mut self, delta: Point<f32>) {
        self.offset = point(self.offset.x + delta.x, self.offset.y + delta.y);
        self.clamp();
    }

    /// Whether a pan by `dx` (positive moves the image right) would move it: it's wider than the view and not at
    /// that edge already. A host asks at a horizontal gesture's start, to tell a pan from a swipe between pages.
    pub fn pans_sideways(&self, dx: f32) -> bool {
        let slack = ((self.shown().width - self.view.width) / 2.0).max(0.0);
        if dx > 0.0 {
            self.offset.x < slack - 0.01
        } else if dx < 0.0 {
            self.offset.x > -slack + 0.01
        } else {
            false
        }
    }

    /// Double-click: from fit to 100 % around `at`; from anywhere else, back to fit.
    pub fn toggle(&mut self, at: Point<f32>) {
        if self.is_fit() {
            self.zoom_at(1.0 / self.scale, at);
        } else {
            self.fit();
        }
    }

    /// The view is now `view` big: at fit it fits again; zoomed, it keeps its scale (at least fit's) and centre.
    pub fn resize(&mut self, view: Size<f32>) {
        self.view = view;
        if self.fitted {
            self.fit();
        } else {
            self.scale = self.scale.clamp(self.fit_scale(), self.max_scale());
            self.clamp();
        }
    }

    /// On each axis, an image larger than the view keeps its edges at or past the view's, and a smaller one is
    /// centred.
    fn clamp(&mut self) {
        let s = self.shown();
        let slack = |shown: f32, view: f32| ((shown - view) / 2.0).max(0.0);
        let (sx, sy) = (slack(s.width, self.view.width), slack(s.height, self.view.height));
        self.offset = point(self.offset.x.clamp(-sx, sx), self.offset.y.clamp(-sy, sy));
    }

    /// The zoom in percent, as the bar shows it.
    pub fn percent(&self) -> u32 {
        (self.scale * 100.0).round() as u32
    }
}

/// The pixels shown and the size they were asked for (they fit inside it, never larger than the image).
struct Decoded {
    asked: Size<u32>,
    image: Arc<RenderImage>,
}

/// A press: where it went down and was last (window), and whether it moved far enough to be a drag.
struct Press {
    at: Point<Pixels>,
    last: Point<Pixels>,
    moved: bool,
}

/// The image viewer over the host's window (see the module docs).
pub struct ImageViewer {
    focus: FocusHandle,
    source: Arc<dyn ImageSource>,
    images: Vec<PageImage>,
    index: usize,
    transform: Option<DisplayTransform>,
    background: Hsla,
    text: Hsla,
    muted: Hsla,
    frame: Hsla,
    font: SharedString,
    text_size: Pixels,
    /// Bumped when another image shows, so answers for the last one are dropped.
    generation: u64,
    /// What the source said of the image shown; `None` until it has.
    info: Option<ImageInfo>,
    zoom: Option<Zoom>,
    pixels: Option<Decoded>,
    /// The largest decode asked for and not back yet.
    asking: Option<Size<u32>>,
    /// Why its pixels couldn't be read.
    failed: Option<SharedString>,
    /// Pixels no longer shown, freed on the GPU at the next frame.
    retired: Vec<Arc<RenderImage>>,
    /// The view in window coordinates, as last laid out.
    bounds: Option<Bounds<Pixels>>,
    scale_factor: f32,
    press: Option<Press>,
    /// Whether the press before this one was the viewer's: a double-click toggles only when both its presses
    /// landed here (the first press of a double-click on the page's image opens the viewer).
    pressed: bool,
    /// Shown as the host's page rather than over it (`page`).
    as_page: bool,
}

impl EventEmitter<ViewerEvent> for ImageViewer {}

impl Focusable for ImageViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl ImageViewer {
    /// A viewer over `images` (the page's, in order) showing `index`, read through `source`, in `style`'s colours;
    /// with `transform` (private mode, D25) mosaics and made-up names.
    pub fn new(
        source: Arc<dyn ImageSource>,
        images: Vec<PageImage>,
        index: usize,
        style: &EditorStyle,
        transform: Option<DisplayTransform>,
        cx: &mut Context<Self>,
    ) -> ImageViewer {
        let mut viewer = ImageViewer {
            focus: cx.focus_handle(),
            source,
            index: index.min(images.len().saturating_sub(1)),
            images,
            transform,
            background: style.background,
            text: style.text,
            muted: style.muted,
            frame: style.table_border,
            font: style.font_family.clone(),
            text_size: style.body_size,
            generation: 0,
            info: None,
            zoom: None,
            pixels: None,
            asking: None,
            failed: None,
            retired: Vec::new(),
            bounds: None,
            scale_factor: 1.0,
            press: None,
            pressed: false,
            as_page: false,
        };
        viewer.show(viewer.index, cx);
        viewer
    }

    /// Opens the image whose reference is at `at` in `editor`'s document over the window, focused, with the page's
    /// images to step through. `None` when the editor has no image source or no image is there.
    pub fn open(editor: &Entity<MarkdownEditor>, at: Range<usize>, window: &mut Window, cx: &mut App) -> Option<Entity<ImageViewer>> {
        let ed = editor.read(cx);
        let source = ed.image_source()?;
        let images = ed.page_images();
        let index = images.iter().position(|i| i.at == at)?;
        let style = ed.style().clone();
        let transform = ed.display_transform().cloned();
        let viewer = cx.new(|cx| ImageViewer::new(source, images, index, &style, transform, cx));
        let focus = viewer.read(cx).focus.clone();
        window.focus(&focus, cx);
        Some(viewer)
    }

    /// A viewer for the image file `reference` reads, shown as the host's page: the same fit, zoom and pan, without
    /// Done or a bar, and leaving Esc, clicks off the image and ← → to the host. Its background is the host's.
    pub fn page(
        source: Arc<dyn ImageSource>,
        reference: SharedString,
        name: SharedString,
        style: &EditorStyle,
        transform: Option<DisplayTransform>,
        cx: &mut Context<Self>,
    ) -> ImageViewer {
        let image = PageImage { at: 0..0, reference, name };
        ImageViewer { as_page: true, ..ImageViewer::new(source, vec![image], 0, style, transform, cx) }
    }

    /// Why the image can't be shown, as its line says, once that's known: it isn't an image the source reads, or
    /// its pixels couldn't be decoded.
    pub fn unreadable(&self) -> Option<SharedString> {
        match (&self.info, &self.failed) {
            (Some(ImageInfo::Size(_)), Some(why)) => Some(format!("Can't show this image: {why}").into()),
            (Some(info), _) => info.placeholder(),
            (None, _) => None,
        }
    }

    /// The image shown, of the page's.
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn image(&self) -> Option<&PageImage> {
        self.images.get(self.index)
    }

    /// The geometry, once the image's size is known and the view laid out.
    pub fn zoom(&self) -> Option<Zoom> {
        self.zoom
    }

    /// The view in window coordinates, as last laid out.
    #[cfg(test)]
    pub(crate) fn view_bounds(&self) -> Option<Bounds<Pixels>> {
        self.bounds
    }

    /// The pixel size asked of the source for what's shown now, if any.
    pub fn decoded_at(&self) -> Option<Size<u32>> {
        self.pixels.as_ref().map(|d| d.asked)
    }

    /// The bar's text: name, size in pixels, place among the page's images, zoom.
    pub fn caption(&self) -> String {
        let Some(image) = self.image() else { return String::new() };
        let name = match &self.transform {
            Some(t) => t(&image.name),
            None => image.name.to_string(),
        };
        let mut parts = vec![name];
        if let Some(ImageInfo::Size(s)) = &self.info {
            parts.push(format!("{} × {}", s.pixels.width, s.pixels.height));
        }
        if self.images.len() > 1 {
            parts.push(format!("{} of {}", self.index + 1, self.images.len()));
        }
        if let Some(zoom) = &self.zoom {
            parts.push(format!("{} %", zoom.percent()));
        }
        parts.join("  ·  ")
    }

    /// Shows the page's image `index`, asking the source what it is.
    fn show(&mut self, index: usize, cx: &mut Context<Self>) {
        self.index = index;
        self.generation += 1;
        self.info = None;
        self.zoom = None;
        self.failed = None;
        self.asking = None;
        self.retired.extend(self.pixels.take().map(|d| d.image));
        self.ask_info(cx);
        cx.notify();
    }

    /// Asks the source what the image shown is, off the UI thread.
    fn ask_info(&mut self, cx: &mut Context<Self>) {
        let Some(reference) = self.image().map(|i| i.reference.clone()) else { return };
        let (source, generation) = (self.source.clone(), self.generation);
        let background = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let info = background.spawn(async move { source.info(&reference) }).await;
            this.update(cx, |viewer, cx| {
                if viewer.generation == generation {
                    viewer.info = Some(info);
                    viewer.lay_out(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Private mode turned on or off while the viewer is open (D25): from now on the name goes through
    /// `transform`, and the image shown is dropped at once for its mosaic (or the mosaic for the image), keeping
    /// the zoom. Answers asked for the other way are dropped when they land.
    pub fn set_display_transform(&mut self, transform: Option<DisplayTransform>, cx: &mut Context<Self>) {
        let changed = self.transform.is_some() != transform.is_some();
        self.transform = transform;
        if changed {
            self.generation += 1;
            self.retired.extend(self.pixels.take().map(|d| d.image));
            self.asking = None;
            self.failed = None;
            if self.info.is_none() {
                self.ask_info(cx);
            } else {
                self.want_pixels(cx);
            }
        }
        cx.notify();
    }

    /// A frame's view: `bounds` in the window, at `scale` device pixels a point. A new size lays the image out
    /// again; a new scale alone (the window moved to a display of another density) asks for pixels at it.
    pub(crate) fn frame(&mut self, bounds: Bounds<Pixels>, scale: f32, cx: &mut Context<Self>) {
        let rescaled = self.scale_factor != scale;
        self.scale_factor = scale;
        if self.bounds != Some(bounds) {
            self.bounds = Some(bounds);
            self.lay_out(cx);
        } else if rescaled {
            self.want_pixels(cx);
        }
    }

    /// Steps `by` images through the page's, stopping at its ends.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let to = self.index as isize + by;
        if to >= 0 && (to as usize) < self.images.len() && to as usize != self.index {
            self.show(to as usize, cx);
        }
    }

    /// Makes or resizes the geometry for the view as last laid out, then asks for the pixels it needs.
    fn lay_out(&mut self, cx: &mut Context<Self>) {
        let (Some(bounds), Some(ImageInfo::Size(s))) = (self.bounds, &self.info) else { return };
        let view = size(f32::from(bounds.size.width), f32::from(bounds.size.height));
        match &mut self.zoom {
            Some(zoom) if zoom.view != view => zoom.resize(view),
            Some(_) => {}
            None => self.zoom = Some(Zoom::new(s.natural, view)),
        }
        self.want_pixels(cx);
    }

    /// Asks the source for pixels when those shown are fewer than the image's shown size in device pixels: first
    /// at that size, and once zoomed past it, the whole image (in private mode, its mosaic once).
    fn want_pixels(&mut self, cx: &mut Context<Self>) {
        let (Some(zoom), Some(ImageInfo::Size(s))) = (&self.zoom, &self.info) else { return };
        if self.failed.is_some() {
            return;
        }
        let private = self.transform.is_some();
        let full = s.pixels;
        let shown = zoom.shown();
        let need = |v: f32, max: u32| ((v * self.scale_factor).ceil().max(1.0) as u32).min(max.max(1));
        let need = size(need(shown.width, full.width), need(shown.height, full.height));
        let enough = |s: Size<u32>| private || (s.width >= need.width && s.height >= need.height);
        if self.pixels.as_ref().is_some_and(|d| enough(d.asked)) || self.asking.is_some_and(enough) {
            return;
        }
        let first = self.pixels.is_none() && self.asking.is_none();
        let ask = if first { need } else { size(full.width.max(1), full.height.max(1)) };
        self.asking = Some(ask);
        let Some(reference) = self.image().map(|i| i.reference.clone()) else { return };
        let (source, generation) = (self.source.clone(), self.generation);
        let background = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let loaded = background.spawn(async move { source.load(&reference, ask, private) }).await;
            this.update(cx, |viewer, cx| viewer.landed(generation, ask, loaded, cx)).ok();
        })
        .detach();
    }

    fn landed(&mut self, generation: u64, asked: Size<u32>, loaded: Result<Arc<RenderImage>, SharedString>, cx: &mut Context<Self>) {
        if generation != self.generation {
            if let Ok(image) = loaded {
                self.retired.push(image);
            }
            return;
        }
        if self.asking == Some(asked) {
            self.asking = None;
        }
        match loaded {
            Ok(image) => {
                let area = |s: Size<u32>| u64::from(s.width) * u64::from(s.height);
                if self.pixels.as_ref().is_none_or(|d| area(asked) > area(d.asked)) {
                    self.retired.extend(self.pixels.replace(Decoded { asked, image }).map(|d| d.image));
                } else {
                    self.retired.push(image);
                }
            }
            Err(why) if self.pixels.is_none() => self.failed = Some(why),
            Err(_) => {}
        }
        self.want_pixels(cx);
        cx.notify();
    }

    /// Closes the viewer, freeing its pixels on the GPU.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.release(window);
        cx.emit(ViewerEvent::Closed);
    }

    /// Frees its pixels on the GPU and drops any answer still coming: for a host letting go of it.
    pub fn release(&mut self, window: &mut Window) {
        self.generation += 1;
        self.retired.extend(self.pixels.take().map(|d| d.image));
        for image in self.retired.drain(..) {
            window.drop_image(image).ok();
        }
    }

    /// `p` (window) in the view's coordinates.
    fn local(&self, p: Point<Pixels>) -> Point<f32> {
        let origin = self.bounds.map_or(point(px(0.), px(0.)), |b| b.origin);
        point(f32::from(p.x - origin.x), f32::from(p.y - origin.y))
    }

    /// Where keys zoom around: the pointer when it's over the view, else the view's centre.
    fn key_point(&self, window: &Window) -> Point<f32> {
        let p = window.mouse_position();
        match self.bounds {
            Some(b) if b.contains(&p) => self.local(p),
            Some(b) => point(f32::from(b.size.width) / 2.0, f32::from(b.size.height) / 2.0),
            None => point(0.0, 0.0),
        }
    }

    fn zoom_by(&mut self, factor: f32, at: Point<f32>, cx: &mut Context<Self>) {
        if let Some(zoom) = &mut self.zoom {
            zoom.zoom_at(factor, at);
            self.want_pixels(cx);
            cx.notify();
        }
    }

    fn zoom_to(&mut self, f: impl FnOnce(&mut Zoom), cx: &mut Context<Self>) {
        if let Some(zoom) = &mut self.zoom {
            f(zoom);
            self.want_pixels(cx);
            cx.notify();
        }
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if e.click_count >= 2 && self.pressed {
            let at = self.local(e.position);
            self.zoom_to(|z| z.toggle(at), cx);
            self.press = None;
            return;
        }
        self.pressed = true;
        self.press = Some(Press { at: e.position, last: e.position, moved: false });
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            return;
        }
        let delta = point(f32::from(e.position.x - press.last.x), f32::from(e.position.y - press.last.y));
        press.last = e.position;
        let gone = (f32::from(e.position.x - press.at.x)).hypot(f32::from(e.position.y - press.at.y));
        press.moved |= gone > CLICK_SLOP;
        if press.moved
            && let Some(zoom) = &mut self.zoom
        {
            zoom.pan(delta);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        // A click off the image closes the viewer; one on it does nothing. A page has nothing to close.
        let on_image = self.zoom.is_some_and(|z| z.contains(self.local(e.position)));
        if !press.moved && e.click_count <= 1 && !on_image && !self.as_page {
            self.close(window, cx);
        }
    }

    fn scroll(&mut self, e: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let at = self.local(e.position);
        match e.delta {
            // A mouse wheel zooms, a notch at a time.
            ScrollDelta::Lines(d) => self.zoom_by(1.2f32.powf(d.y), at, cx),
            // ⌘ or ⌃ with a trackpad scroll zooms; else a trackpad's or a finger's scroll pans.
            ScrollDelta::Pixels(d) if e.modifiers.platform || e.modifiers.control => self.zoom_by((f32::from(d.y) / 200.0).exp(), at, cx),
            ScrollDelta::Pixels(d) => {
                if let Some(zoom) = &mut self.zoom {
                    zoom.pan(point(f32::from(d.x), f32::from(d.y)));
                    cx.notify();
                }
            }
        }
    }

    fn pinch(&mut self, e: &PinchEvent, cx: &mut Context<Self>) {
        let at = self.local(e.position);
        self.zoom_by(1.0 + e.delta, at, cx);
    }
}

/// What the view's canvas paints.
enum Art {
    Pixels(Bounds<Pixels>, Arc<RenderImage>),
    Frame(Bounds<Pixels>),
    Nothing,
}

impl Render for ImageViewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewer = cx.entity();
        let note = self
            .unreadable()
            .map(|note| SharedString::from(self.transform.as_ref().map_or_else(|| note.to_string(), |t| t(&note))));
        let panning = self.press.as_ref().is_some_and(|p| p.moved);
        let zoomed = self.zoom.is_some_and(|z| !z.is_fit());
        let frame = self.frame;
        let bar = |text: SharedString, color: Hsla| div().text_color(color).child(text);
        div()
            .id("image-viewer")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .when(!self.as_page, |d| d.bg(self.background))
            .font_family(self.font.clone())
            .text_size(self.text_size)
            .occlude()
            .when(zoomed, |d| d.cursor(if panning { CursorStyle::ClosedHand } else { CursorStyle::OpenHand }))
            .when(!self.as_page, |d| d.on_action(cx.listener(|this, _: &Close, window, cx| this.close(window, cx))))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| {
                let at = this.key_point(window);
                this.zoom_by(STEP, at, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| {
                let at = this.key_point(window);
                this.zoom_by(1.0 / STEP, at, cx);
            }))
            .on_action(cx.listener(|this, _: &ActualSize, window, cx| {
                let at = this.key_point(window);
                this.zoom_to(|z| z.zoom_at(1.0 / z.scale, at), cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomToFit, _, cx| this.zoom_to(Zoom::fit, cx)))
            .when(!self.as_page, |d| {
                d.on_action(cx.listener(|this, _: &Previous, _, cx| this.step(-1, cx)))
                    .on_action(cx.listener(|this, _: &Next, _, cx| this.step(1, cx)))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| this.mouse_down(e, window, cx)))
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, e: &MouseUpEvent, window, cx| this.mouse_up(e, window, cx)))
            .on_scroll_wheel(cx.listener(|this, e: &ScrollWheelEvent, _, cx| this.scroll(e, cx)))
            .on_pinch(cx.listener(|this, e: &PinchEvent, _, cx| this.pinch(e, cx)))
            .when(!self.as_page, |d| d.child(
                div().flex().flex_row().justify_end().h(px(BAR)).px(px(16.)).items_center().child(
                    div()
                        .id("image-viewer-done")
                        .px(px(10.))
                        .py(px(4.))
                        .text_color(self.text)
                        .cursor(CursorStyle::PointingHand)
                        .child("Done")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _: &MouseUpEvent, window, cx| {
                                cx.stop_propagation();
                                this.close(window, cx);
                            }),
                        ),
                ),
            ))
            .child(
                div().flex_1().relative().child(
                    canvas(
                        move |bounds, window, cx| {
                            viewer.update(cx, |v, cx| {
                                for image in v.retired.drain(..) {
                                    window.drop_image(image).ok();
                                }
                                v.frame(bounds, window.scale_factor(), cx);
                                let Some(zoom) = v.zoom else { return Art::Nothing };
                                let (o, s) = zoom.bounds();
                                let at = Bounds::new(bounds.origin + point(px(o.x), px(o.y)), size(px(s.width), px(s.height)));
                                match &v.pixels {
                                    Some(d) => Art::Pixels(at, d.image.clone()),
                                    None if v.failed.is_none() => Art::Frame(at),
                                    None => Art::Nothing,
                                }
                            })
                        },
                        move |bounds, art, window, _| {
                            window.with_content_mask(Some(ContentMask { bounds }), |window| match art {
                                Art::Pixels(at, image) => {
                                    window.paint_image(at, at, Corners::default(), image, 0, false).ok();
                                }
                                Art::Frame(at) => window.paint_quad(quad(at, Corners::all(px(2.)), gpui::transparent_black(), px(1.), frame, BorderStyle::default())),
                                Art::Nothing => {}
                            });
                        },
                    )
                    .size_full(),
                )
                .children(note.map(|note| div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().child(bar(note, self.muted)))),
            )
            .when(!self.as_page, |d| d.child(div().flex().flex_row().justify_center().items_center().h(px(BAR)).child(bar(self.caption().into(), self.muted))))
    }
}

#[cfg(test)]
mod tests;
