//! Renders the real pile window headlessly with Metal and writes a PNG, for looking at the UI
//! without a display or Screen Recording permission.
//!
//! cargo run -p pile --example snapshot -- out.png [text to type]
//!
//! Uses a throwaway pile folder unless PILE_DIR is set.

use std::borrow::Cow;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, AssetSource, HeadlessAppContext, Result, SharedString, WindowBounds, WindowOptions,
    px, size,
};
use pile::pad::Pad;
use pile_core::PileDir;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("usage: snapshot <out.png> [text]");
    let text: Vec<String> = args.collect();

    let scratch = tempfile::tempdir().unwrap();
    let pile = PileDir::from_env()
        .ok()
        .filter(|_| std::env::var_os("PILE_DIR").is_some())
        .unwrap_or_else(|| PileDir::new(scratch.path()));
    pile.ensure().unwrap();

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(pile::init);
    let (handle, pad) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: size(px(900.), px(640.)),
                    })),
                    focus: true,
                    show: false,
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| Pad::new(pile.clone(), window, cx)),
            )
        })
        .unwrap();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        if !text.is_empty() {
            window.input(&text.join(" ").replace("\\n", "\n"), cx);
        }
    })
    .unwrap();
    // Let the autosave run so the indicator shows its settled state. The headless app runs on a
    // simulated clock: start the spawned work first, then step time forward.
    cx.run_until_parked();
    for _ in 0..8 {
        cx.advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    // The window reports the system appearance when it opens; override it afterwards.
    if std::env::var("PILE_APPEARANCE").as_deref() == Ok("dark") {
        cx.update(|cx| pile::style::set(pile::style::Appearance::Dark, cx));
        cx.update(|cx| cx.refresh_windows());
    }
    let state = cx.update(|cx| format!("{:?}", pad.read(cx).save_state()));
    println!("save state: {state}");
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    let image = cx.capture_screenshot(handle).unwrap();
    image.save(&out).unwrap();
    println!("{out}: {}x{}", image.width(), image.height());
}
