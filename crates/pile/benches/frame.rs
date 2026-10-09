//! Rendering cost of the real pile window on a 25 KB page, measured headlessly with the real
//! text system: opening to the first frame, then keystroke-to-frame while typing at the end.
//! Prints JSON lines; exits non-zero if over budget. Layout and paint only: no GPU present.

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext, AssetSource, HeadlessAppContext, Result, SharedString, WindowBounds, WindowOptions,
    px, size,
};
use pile::pad::Pad;
use pile_core::PileDir;
use pile_core::page::Page;
use pile_core::pile::day_of;
use pile_core::time::now;

struct NoAssets;
impl AssetSource for NoAssets {
    fn load(&self, _: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn pct(samples: &mut [Duration], p: f64) -> Duration {
    samples.sort();
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

fn main() {
    let budgets: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/budgets.json"),
        )
        .expect("bench/budgets.json"),
    )
    .unwrap();
    let mut failed = false;
    let mut report = |name: &str, value: f64, unit: &str, budget_key: &str| {
        let budget = budgets[budget_key].as_f64();
        let over = budget.is_some_and(|b| value > b);
        failed |= over;
        println!(
            "{}",
            serde_json::json!({"bench": name, "value": (value * 100.0).round() / 100.0, "unit": unit, "budget": budget, "over": over})
        );
    };

    let dir = tempfile::tempdir().unwrap();
    let pile = PileDir::new(dir.path());
    pile.ensure().unwrap();
    let para = "Morning pages: what happened, what I'm thinking about, and what to do next. \
                Some lines are short.\n- a list item\n- [ ] a task to come back to\n\n";
    let mut page = Page::new(ulid_like(), &now());
    page.set_body(para.repeat(25 * 1024 / para.len()));
    std::fs::write(pile.day_page(day_of(&now())), page.text()).unwrap();

    let mut cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(NoAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.update(pile::init);

    let start = Instant::now();
    let (handle, _) = cx
        .update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: size(px(900.), px(820.)),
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
    // Opening a window lays out and paints its first frame; this covers opening the page too.
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
    report(
        "first_render_25kb",
        start.elapsed().as_secs_f64() * 1e3,
        "ms",
        "first_render_25kb_ms",
    );

    let mut frames = Vec::new();
    for i in 0..300 {
        let ch = ["a", " ", "b", "\n"][i % 4];
        let start = Instant::now();
        cx.update_window(handle, |_, window, cx| {
            window.input(ch, cx);
            window.render_frame(cx);
        })
        .unwrap();
        frames.push(start.elapsed());
        cx.run_until_parked();
    }
    let p50 = pct(&mut frames, 0.5);
    let p99 = pct(&mut frames, 0.99);
    report("keystroke_frame_p50", p50.as_secs_f64() * 1e3, "ms", "");
    report(
        "keystroke_frame_p99",
        p99.as_secs_f64() * 1e3,
        "ms",
        "keystroke_frame_p99_ms",
    );

    std::process::exit(i32::from(failed));
}

/// A fixed, valid id: benches shouldn't depend on randomness.
fn ulid_like() -> ulid::Ulid {
    ulid::Ulid::from_parts(1_760_000_000_000, 42)
}
