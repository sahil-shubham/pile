//! The shown-size rule, and the cache: sizes asked for once and kept, pixels kept under the budget and freed, and
//! the source called only from the background executor.

use super::*;

fn render_image(width: u32, height: u32) -> Arc<RenderImage> {
    let frame = image_frames::Frame::new(image_frames::RgbaImage::new(width, height));
    Arc::new(RenderImage::new(vec![frame]))
}

fn natural(width: u32, height: u32, dpi: f32) -> ImageSize {
    ImageSize::at_dpi(size(width, height), size(dpi, dpi))
}

#[test]
fn an_image_shows_at_its_own_dpi_and_never_wider_than_the_column() {
    // A Retina screenshot of a 1,440 × 900 point screen.
    let retina = natural(2880, 1800, 144.);
    assert_eq!(retina.natural, size(1440., 900.));
    assert_eq!(retina.fit(2000.), size(1440., 900.), "the size it had on screen");
    assert_eq!(retina.fit(720.), size(720., 450.), "capped to the column, aspect kept");
    assert_eq!(natural(600, 400, 72.).fit(700.), size(600., 400.), "72 dpi: a pixel is a point");
    assert_eq!(natural(600, 400, 0.).natural, size(600., 400.), "a file that doesn't say is 72 dpi");
    let uneven = ImageSize::at_dpi(size(300, 300), size(144., 72.));
    assert_eq!(uneven.natural, size(150., 300.));
}

#[test]
fn a_reference_asks_for_a_width_a_height_and_a_zoom() {
    let shot = natural(2000, 1000, 144.); // 1000 × 500 points
    let asked = |width, height, zoom| ImageSize { width, height, zoom, ..shot };
    use Length::{Percent, Points};
    assert_eq!(asked(Some(Points(500.)), None, 1.).fit(700.), size(500., 250.), "`|500`: the width, aspect kept");
    assert_eq!(asked(Some(Points(500.)), Some(Points(300.)), 1.).fit(700.), size(500., 300.), "`|500x300`: both");
    assert_eq!(asked(None, Some(Points(100.)), 1.).fit(700.), size(200., 100.), "`height=` alone");
    assert_eq!(asked(Some(Percent(50.)), None, 1.).fit(600.), size(300., 150.), "`width=\"50%\"` of the column");
    assert_eq!(asked(None, Some(Percent(50.)), 1.).fit(2000.), size(1000., 500.), "a height in % asks nothing");
    assert_eq!(asked(None, None, 0.5).fit(2000.), size(500., 250.), "`zoom:50%` of the natural size");
    assert_eq!(asked(Some(Points(400.)), None, 0.5).fit(2000.), size(200., 100.), "zoom on the width asked");
    assert_eq!(asked(Some(Points(1000.)), Some(Points(300.)), 1.).fit(500.), size(500., 150.), "capped, kept");
    assert_eq!(asked(None, None, 0.).fit(2000.), size(1000., 500.), "a zoom that isn't positive is none");
}

#[test]
fn an_image_whose_size_isnt_known_takes_a_16_by_9_frame_and_one_that_cant_show_says_why() {
    assert_eq!(estimate(1000.), size(480., 270.));
    assert_eq!(estimate(320.), size(320., 180.));
    assert_eq!(ImageInfo::Missing("x.png".into()).placeholder().as_deref(), Some("Image not found: x.png"));
    assert_eq!(
        ImageInfo::Remote("https://a.b/c.png".into()).placeholder().as_deref(),
        Some("Image on the web, not loaded: https://a.b/c.png")
    );
    assert!(ImageInfo::Unreadable("bad header".into()).placeholder().unwrap().contains("bad header"));
    // Short enough for the phone's one line.
    assert_eq!(ImageInfo::Fetching.placeholder().as_deref(), Some("Getting this image from your devices…"));
    assert_eq!(ImageInfo::Offline.placeholder().as_deref(), Some("On another device. Shows once online."));
    assert_eq!(ImageInfo::Size(natural(1, 1, 72.)).placeholder(), None);
}

/// A source that answers every reference with a 100 × 50 image, or `Missing` when its name says so.
struct Fixed;

impl ImageSource for Fixed {
    fn info(&self, reference: &str) -> ImageInfo {
        if reference.contains("https://") {
            return ImageInfo::Remote(reference.to_owned().into());
        }
        if reference.contains("missing") {
            ImageInfo::Missing(reference.to_owned().into())
        } else {
            ImageInfo::Size(natural(100, 50, 72.))
        }
    }

    fn load(&self, _: &str, max: Size<u32>, _: bool) -> Result<Arc<RenderImage>, SharedString> {
        Ok(render_image(max.width, max.height))
    }
}

fn with_source() -> Images {
    let mut images = Images::default();
    images.set_source(Some(Arc::new(Fixed)));
    images
}

/// Answers what's queued, as `request` would, without an executor.
fn answer(images: &mut Images) {
    let source = images.source.clone().unwrap();
    let generation = images.generation;
    for reference in std::mem::take(&mut images.info_queue) {
        let info = source.info(&reference);
        images.info_landed(generation, reference, info);
    }
    for key in std::mem::take(&mut images.pixel_queue) {
        let loaded = source.load(&key.reference, size(key.max.0, key.max.1), key.private);
        images.pixels_landed(generation, key, loaded);
    }
}

#[test]
fn a_size_is_asked_for_once_and_then_known() {
    let mut images = Images::default();
    assert_eq!(images.info("![](a.png)"), None, "no source, no images");
    assert!(images.info_queue.is_empty());

    let mut images = with_source();
    assert_eq!(images.info("![](a.png)"), None);
    assert_eq!(images.info("![](a.png)"), None);
    assert_eq!(images.info_queue.len(), 1, "asked for once");
    assert!(!images.is_idle());
    answer(&mut images);
    assert!(images.is_idle());
    assert_eq!(images.info("![](a.png)"), Some(&ImageInfo::Size(natural(100, 50, 72.))));
    assert!(images.info_queue.is_empty());
}

#[test]
fn when_files_change_each_image_is_asked_again_when_next_wanted_showing_what_it_did_meanwhile() {
    let mut images = with_source();
    images.info("![](a.png)");
    images.info("![](missing.png)");
    images.info("![](https://a.b/c.png)");
    answer(&mut images);
    images.info("![](late.png)");
    let in_flight = std::mem::take(&mut images.info_queue);
    let generation = images.generation;

    images.images_changed();
    assert!(images.info_queue.is_empty(), "nothing is read until layout wants it");
    assert!(images.info("![](a.png)").is_some(), "a known size shows while it's asked again");
    assert_eq!(
        images.info("![](missing.png)"),
        Some(&ImageInfo::Missing("![](missing.png)".into())),
        "a missing image keeps its placeholder while it's asked about again"
    );
    assert!(images.info("![](https://a.b/c.png)").is_some(), "a remote image has no file to change");
    for reference in in_flight {
        assert!(!images.info_landed(generation, reference, ImageInfo::Missing("late.png".into())), "too old");
    }
    assert_eq!(images.info("![](late.png)"), None, "and asked again");
    assert_eq!(images.info_queue.len(), 3);
    answer(&mut images);
    images.info("![](a.png)");
    assert!(images.info_queue.is_empty(), "asked once per change");
}

/// A source with one file, `(width, stamp)`, that can be overwritten.
struct Overwritable {
    file: std::sync::Mutex<(u32, u64)>,
}

impl ImageSource for Overwritable {
    fn info(&self, _: &str) -> ImageInfo {
        let (width, stamp) = *self.file.lock().unwrap();
        ImageInfo::Size(ImageSize { stamp, ..natural(width, 50, 72.) })
    }

    fn load(&self, _: &str, max: Size<u32>, _: bool) -> Result<Arc<RenderImage>, SharedString> {
        Ok(render_image(max.width.min(self.file.lock().unwrap().0), 1))
    }
}

#[test]
fn an_overwritten_image_is_sized_and_decoded_again_when_files_change() {
    let source = Arc::new(Overwritable { file: std::sync::Mutex::new((100, 1)) });
    let mut images = Images::default();
    images.set_source(Some(source.clone()));
    let (r, max) = ("![](a.png)", size(128, 128));
    images.info(r);
    images.pixels(r, max, false).unwrap();
    answer(&mut images);
    let before = images.pixels(r, max, false).unwrap().unwrap();

    // Nothing changed: the pixels stay.
    images.images_changed();
    images.info(r);
    answer(&mut images);
    assert_eq!(images.pixels(r, max, false).unwrap().unwrap().id, before.id);
    assert!(images.evicted.is_empty());

    // The same size, written again: another stamp.
    *source.file.lock().unwrap() = (100, 2);
    images.images_changed();
    let stamp = |images: &mut Images| match images.info(r) {
        Some(ImageInfo::Size(s)) => s.stamp,
        other => panic!("{other:?}"),
    };
    assert_eq!(stamp(&mut images), 1, "what it showed, while it's asked again");
    assert_eq!(images.pixels(r, max, false).unwrap().unwrap().id, before.id);
    answer(&mut images);
    assert_eq!(stamp(&mut images), 2);
    assert_eq!(images.evicted.iter().map(|i| i.id).collect::<Vec<_>>(), vec![before.id], "its pixels go");
    assert_eq!(images.pixels(r, max, false), Ok(None), "and are decoded again");
    answer(&mut images);
    assert_ne!(images.pixels(r, max, false).unwrap().unwrap().id, before.id);

    // Another size.
    *source.file.lock().unwrap() = (60, 2);
    images.images_changed();
    images.info(r);
    answer(&mut images);
    assert!(matches!(images.info(r), Some(ImageInfo::Size(s)) if s.pixels.width == 60));
    assert_eq!(images.pixels(r, max, false), Ok(None));
}

#[test]
fn pixels_over_the_budget_go_least_recently_used_first_and_are_freed() {
    let mut images = with_source();
    let max = size(2048, 2048); // 16 MiB each
    let refs: Vec<String> = (0..5).map(|i| format!("![]({i}.png)")).collect();
    for r in &refs {
        images.begin_frame();
        assert_eq!(images.pixels(r, max, false), Ok(None));
        answer(&mut images);
        assert!(images.pixels(r, max, false).unwrap().is_some());
    }
    assert!(images.bytes <= BUDGET);
    assert_eq!(images.decoded.len(), 4);
    assert_eq!(images.evicted.len(), 1, "the oldest, handed back to be freed on the GPU");
    images.begin_frame();
    assert_eq!(images.pixels(&refs[0], max, false), Ok(None), "and decoded again when it's wanted");
}

#[test]
fn pixels_on_screen_are_kept_however_full_the_budget_is() {
    let mut images = with_source();
    let max = size(2048, 2048);
    images.begin_frame();
    for i in 0..5 {
        images.pixels(&format!("![]({i}.png)"), max, false).unwrap();
    }
    answer(&mut images);
    assert_eq!(images.decoded.len(), 5, "all five are on screen");
    assert!(images.evicted.is_empty());
}

#[test]
fn while_another_size_decodes_the_one_kept_stands_in_and_then_goes() {
    let mut images = with_source();
    let r = "![](a.png)";
    images.pixels(r, size(300, 200), false).unwrap();
    answer(&mut images);
    let small = images.pixels(r, size(300, 200), false).unwrap().unwrap();
    assert_eq!(small.size(0).width.0, 384, "asked for in steps of 128 device pixels");
    assert_eq!(images.pixels(r, size(330, 220), false).unwrap().unwrap().id, small.id, "the same step");

    let stand_in = images.pixels(r, size(900, 600), false).unwrap().unwrap();
    assert_eq!(stand_in.id, small.id, "the kept size stands in while the new one decodes");
    assert_eq!(images.pixels(r, size(300, 200), true), Ok(None), "a mosaic never stands in for the image");
    answer(&mut images);
    let big = images.pixels(r, size(900, 600), false).unwrap().unwrap();
    assert_eq!(big.size(0).width.0, 1024);
    assert_eq!(images.decoded.len(), 2, "the big image and the mosaic");
    assert_eq!(images.evicted.iter().map(|i| i.id).collect::<Vec<_>>(), vec![small.id], "the old size goes");
}

#[test]
fn a_failed_load_is_remembered_until_files_change() {
    let mut images = with_source();
    let r = "![](a.png)";
    let max = size(128, 128);
    images.pixels(r, max, false).unwrap();
    let key = images.pixel_queue.pop().unwrap();
    assert!(images.pixels_landed(images.generation, key, Err("bad".into())));
    assert_eq!(images.pixels(r, max, false), Err("bad".into()));
    assert!(images.pixel_queue.is_empty(), "not asked again");
    images.images_changed();
    assert_eq!(images.pixels(r, max, false), Ok(None));
    assert_eq!(images.pixel_queue.len(), 1);
}

#[test]
fn a_new_source_frees_every_image_and_drops_answers_in_flight() {
    let mut images = with_source();
    images.pixels("![](a.png)", size(128, 128), false).unwrap();
    answer(&mut images);
    images.pixels("![](b.png)", size(128, 128), false).unwrap();
    let in_flight = images.pixel_queue.pop().unwrap();
    let generation = images.generation;

    images.set_source(Some(Arc::new(Fixed)));
    assert!(images.decoded.is_empty() && images.bytes == 0);
    assert_eq!(images.evicted.len(), 1);
    assert!(!images.pixels_landed(generation, in_flight, Ok(render_image(1, 1))));
    assert_eq!(images.evicted.len(), 2, "pixels that come back too late are freed too");
    images.set_source(None);
    assert_eq!(images.pixels("![](a.png)", size(128, 128), false), Ok(None));
    assert_eq!(images.info("![](a.png)"), None);
}

#[cfg(target_os = "macos")]
mod flows {
    use std::borrow::Cow;
    use std::cell::Cell;
    use std::sync::Mutex;
    use std::thread::ThreadId;

    use gpui::{AnyWindowHandle, AppContext, AssetSource, Entity, HeadlessAppContext, IntoElement, Render, div, px};

    use super::*;

    thread_local! {
        /// Set while the test runs code on the UI thread, as layout and paint would.
        static ON_UI: Cell<bool> = const { Cell::new(false) };
    }

    /// Records each call: what was asked, on which thread, and whether that was inside UI code.
    #[derive(Default)]
    struct Recording {
        calls: Mutex<Vec<(&'static str, String, ThreadId, bool)>>,
    }

    impl Recording {
        fn record(&self, what: &'static str, reference: &str) {
            let on_ui = ON_UI.with(Cell::get);
            self.calls.lock().unwrap().push((what, reference.to_owned(), std::thread::current().id(), on_ui));
        }
    }

    impl ImageSource for Recording {
        fn info(&self, reference: &str) -> ImageInfo {
            self.record("info", reference);
            ImageInfo::Size(natural(64, 32, 144.))
        }

        fn load(&self, reference: &str, max: Size<u32>, _: bool) -> Result<Arc<RenderImage>, SharedString> {
            self.record("load", reference);
            Ok(render_image(max.width.min(64), max.height.min(32)))
        }
    }

    struct Host {
        images: Images,
        landed: usize,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct NoAssets;

    impl AssetSource for NoAssets {
        fn load(&self, _: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
            Ok(None)
        }

        fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    /// `f` on the host on the UI thread, as layout would run it.
    fn on_ui<R>(
        cx: &mut HeadlessAppContext,
        window: AnyWindowHandle,
        host: &Entity<Host>,
        f: impl FnOnce(&mut Host, &mut Window, &mut Context<Host>) -> R,
    ) -> R {
        cx.update_window(window, |_, window, cx| {
            ON_UI.with(|ui| ui.set(true));
            let r = host.update(cx, |host, cx| f(host, window, cx));
            ON_UI.with(|ui| ui.set(false));
            r
        })
        .unwrap()
    }

    #[test]
    fn the_image_source_is_never_called_on_the_ui_thread() {
        let mut cx = HeadlessAppContext::with_platform(
            Arc::new(gpui_apple::AppleTextSystem::new()),
            Arc::new(NoAssets),
            || Ok(None),
        );
        let source = Arc::new(Recording::default());
        let mut host = None;
        let window: AnyWindowHandle = cx
            .open_window(size(px(400.), px(300.)), |_, cx| {
                let mut images = Images::default();
                images.set_source(Some(source.clone()));
                let h = cx.new(|_| Host { images, landed: 0 });
                host = Some(h.clone());
                h
            })
            .unwrap()
            .into();
        let host = host.unwrap();

        let refs: Vec<String> = (0..85).map(|i| format!("![]({i}.png)")).collect();
        let ask = |host: &mut Host, cx: &mut Context<Host>| {
            for r in &refs {
                host.images.info(r);
                host.images.pixels(r, size(64, 32), false).unwrap();
            }
            host.images.request(cx, |host| &mut host.images, |host, cx| {
                host.landed += 1;
                cx.notify();
            });
        };
        on_ui(&mut cx, window, &host, |host, _, cx| ask(host, cx));
        assert!(source.calls.lock().unwrap().is_empty(), "layout only queues; the executor calls the source");

        cx.run_until_parked();
        let calls = source.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 2 * refs.len(), "every size and every image, once");
        assert!(calls.iter().all(|(_, _, _, on_ui)| !on_ui), "none inside UI code: {calls:?}");
        let threads: HashSet<ThreadId> = calls.iter().map(|c| c.2).collect();
        assert!(!threads.is_empty());

        let (landed, known) = on_ui(&mut cx, window, &host, |host, _, _| {
            let known = refs.iter().all(|r| matches!(host.images.info(r), Some(ImageInfo::Size(_))))
                && refs.iter().all(|r| matches!(host.images.pixels(r, size(64, 32), false), Ok(Some(_))));
            (host.landed, known)
        });
        assert_eq!(landed, 2 * refs.len());
        assert!(known);
        assert!(on_ui(&mut cx, window, &host, |host, _, _| host.images.is_idle()));

        // Nothing new asked: nothing sent.
        on_ui(&mut cx, window, &host, |host, _, cx| ask(host, cx));
        cx.run_until_parked();
        assert_eq!(source.calls.lock().unwrap().len(), 2 * refs.len());

        // A new source hands every decoded image back, and the window frees them.
        let evicted = on_ui(&mut cx, window, &host, |host, window, _| {
            host.images.set_source(None);
            let evicted = host.images.evicted.len();
            host.images.drop_evicted(window);
            (evicted, host.images.evicted.len())
        });
        assert_eq!(evicted, (refs.len(), 0));
    }
}
