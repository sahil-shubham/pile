//! Continuous, local perf monitoring. Each launch is timed to the moment you can type, and
//! footprint and CPU are sampled every minute while pile runs, into `.pile/perf.jsonl`.
//! `pile perf` summarises.
//!
//! "Can type" means the window is key, the caret is in the page, and (bench mode) a keystroke has
//! gone through the real input path into the page and the frame showing it has been painted.
//!
//! `PILE_BENCH=1` (with a scratch `PILE_DIR`) runs one measured launch: the window opens and takes
//! focus like a normal launch, the keystroke probe runs, more keystrokes measure steady-state
//! typing latency, the app sits idle, prints its records as JSON lines, and quits.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Keystroke, Window};
use pile_core::perf::{PerfLog, PerfRecord, mark, read};

use crate::pad::Pad;

const SAMPLE_EVERY: Duration = Duration::from_secs(60);
/// In bench mode: let launch work settle, then measure a quiet stretch.
const BENCH_SETTLE: Duration = Duration::from_secs(2);
const BENCH_IDLE: Duration = Duration::from_secs(5);
/// In bench mode: keystrokes typed after launch settles, one every `KEYSTROKE_GAP`.
const KEYSTROKE_PROBES: usize = 30;
const KEYSTROKE_GAP: Duration = Duration::from_millis(120);
/// Frames to wait for focus, or for a probed frame to paint, before giving up.
const MAX_FRAMES: u32 = 300;

pub fn bench_mode() -> bool {
    std::env::var_os("PILE_BENCH").is_some()
}

/// Starts monitoring. Call right after the main window opens.
pub fn start(private: &Path, main_at: SystemTime, window: &Window, pad: Entity<Pad>) {
    let log = PerfLog::new(private, main_at);
    window.on_next_frame(move |window, cx| {
        let frame_at = SystemTime::now();
        mark("first_frame");
        wait_for_focus(window, pad, frame_at, log, MAX_FRAMES, cx);
    });
}

/// Waits for the first frame where the window is key and the caret is in the page.
fn wait_for_focus(
    window: &mut Window,
    pad: Entity<Pad>,
    frame_at: SystemTime,
    log: PerfLog,
    frames_left: u32,
    cx: &mut App,
) {
    if window.is_window_active() && pad.read(cx).editor_focused(window, cx) {
        mark("focused");
        if bench_mode() {
            probe_keystroke(window, pad, frame_at, log, cx);
        } else {
            record(log, frame_at, Some((SystemTime::now(), "focus")), None, cx);
        }
    } else if frames_left == 0 {
        record(log, frame_at, None, None, cx);
    } else {
        window.on_next_frame(move |window, cx| {
            wait_for_focus(window, pad, frame_at, log, frames_left - 1, cx)
        });
    }
}

/// Types one character through the window's real input path and records when the frame showing
/// it was painted.
fn probe_keystroke(
    window: &mut Window,
    pad: Entity<Pad>,
    frame_at: SystemTime,
    log: PerfLog,
    cx: &mut App,
) {
    let landed = type_probe(window, &pad, cx);
    mark("keystroke_handled");
    let target = (window.window_handle(), pad.clone());
    after_paint(window, pad, MAX_FRAMES, move |painted, _, cx| {
        mark("keystroke_painted");
        let typeable = painted.filter(|_| landed).map(|at| (at, "keystroke"));
        record(log, frame_at, typeable, Some(target), cx);
    });
}

/// Dispatches a keystroke and arms the paint probe. Returns whether the character reached the page.
fn type_probe(window: &mut Window, pad: &Entity<Pad>, cx: &mut App) -> bool {
    let before = pad.read(cx).body(cx).len();
    window.dispatch_keystroke(Keystroke::parse("x").expect("valid keystroke"), cx);
    pad.update(cx, |pad, cx| pad.arm_paint_probe(cx));
    pad.read(cx).body(cx).len() == before + 1
}

/// Calls `then` with when the armed frame was painted, checking at the start of each frame.
fn after_paint(
    window: &mut Window,
    pad: Entity<Pad>,
    frames_left: u32,
    then: impl FnOnce(Option<SystemTime>, &mut Window, &mut App) + 'static,
) {
    window.on_next_frame(move |window, cx| match pad.read(cx).take_paint_probe() {
        Some((_, at)) => then(Some(at), window, cx),
        None if frames_left == 0 => then(None, window, cx),
        None => after_paint(window, pad, frames_left - 1, then),
    });
}

fn record(
    mut log: PerfLog,
    frame_at: SystemTime,
    typeable: Option<(SystemTime, &str)>,
    window: Option<(AnyWindowHandle, Entity<Pad>)>,
    cx: &mut App,
) {
    let bench = bench_mode();
    let launch = log.launch(env!("CARGO_PKG_VERSION"), frame_at, typeable);
    if bench {
        print_record(launch.ok());
    }
    cx.spawn(async move |cx| {
        if bench {
            cx.background_executor().timer(BENCH_SETTLE).await;
            if let Some((window, pad)) = window {
                let ms = steady_keystrokes(window, pad, cx).await;
                println!("{}", serde_json::json!({"k": "keystrokes", "ms": ms}));
            }
            let _ = log.sample();
            cx.background_executor().timer(BENCH_IDLE).await;
            print_record(log.sample().ok().flatten());
            cx.update(|cx| cx.quit());
            // iOS apps can't quit themselves (GPUI's quit does nothing there); a measured launch
            // ends anyway.
            if cfg!(target_os = "ios") {
                std::process::exit(0);
            }
            return;
        }
        loop {
            cx.background_executor().timer(SAMPLE_EVERY).await;
            let _ = log.sample();
        }
    })
    .detach();
}

/// Keystroke → painted frame, for keystrokes typed at a steady pace once launch has settled.
async fn steady_keystrokes(
    window: AnyWindowHandle,
    pad: Entity<Pad>,
    cx: &mut gpui_kit::AsyncApp,
) -> Vec<f64> {
    let mut ms = Vec::new();
    for _ in 0..KEYSTROKE_PROBES {
        let typed = cx.update_window(window, |_, window, cx| {
            let start = Instant::now();
            type_probe(window, &pad, cx);
            start
        });
        cx.background_executor().timer(KEYSTROKE_GAP).await;
        if let Ok(start) = typed {
            let painted = cx.update(|cx| pad.read(cx).take_paint_probe());
            if let Some((at, _)) = painted {
                ms.push((at.duration_since(start).as_secs_f64() * 1e4).round() / 10.0);
            }
        }
    }
    #[cfg(feature = "profiler")]
    let _ = cx.update_window(window, |_, window, _| print_gpui_profile(window));
    ms
}

/// GPUI's own histograms (built with `--features profiler`): input → present on the CPU side
/// (after `present_drawable` + `commit` returned; not GPU completion or photons), and draw time.
#[cfg(feature = "profiler")]
fn print_gpui_profile(window: &Window) {
    let input = window.input_latency_snapshot();
    let frames = window.frame_duration_snapshot();
    // hdrhistogram's type isn't re-exported; a macro avoids naming it.
    macro_rules! summary {
        ($h:expr) => {{
            let h = &$h;
            let ms = |q: f64| (h.value_at_quantile(q) as f64 / 1e5).round() / 10.0;
            serde_json::json!({"n": h.len(), "p50": ms(0.5), "p95": ms(0.95), "p99": ms(0.99), "max": ms(1.0)})
        }};
    }
    println!(
        "{}",
        serde_json::json!({
            "k": "gpui",
            "input_to_present_ms": summary!(input.latency_histogram),
            "draw_ms": summary!(frames.draw_duration_histogram),
            "dirty_to_present_ms": summary!(frames.dirty_to_present_histogram),
            "mid_draw_events_dropped": input.mid_draw_events_dropped,
        })
    );
}

fn print_record(record: Option<PerfRecord>) {
    if let Some(record) = record {
        println!(
            "{}",
            serde_json::to_string(&record).expect("records serialize")
        );
    }
}

/// `pile perf`: launch times and running cost from the local perf log.
pub fn report(private: &Path) -> i32 {
    let path = private.join("perf.jsonl");
    let records = match read(&path) {
        Ok(records) => records,
        Err(error) => {
            eprintln!("{}: {error}", path.display());
            return 1;
        }
    };
    let mut typeable = Vec::new();
    let mut last_launch = None;
    let mut cpu = Vec::new();
    let mut last_sample = None;
    for record in &records {
        match record {
            PerfRecord::Launch {
                exec_to_typeable_ms,
                ..
            } => {
                typeable.extend(*exec_to_typeable_ms);
                last_launch = Some(record);
            }
            PerfRecord::Sample { cpu_pct, .. } => {
                cpu.push(*cpu_pct);
                last_sample = Some(record);
            }
        }
    }
    let Some(PerfRecord::Launch {
        exec_to_main_ms,
        main_to_frame_ms,
        exec_to_typeable_ms,
        ..
    }) = last_launch
    else {
        println!("No launches recorded yet in {}.", path.display());
        return 0;
    };
    println!("Launch to typing ({} launches measured)", typeable.len());
    if !typeable.is_empty() {
        let mut sorted = typeable.clone();
        sorted.sort_by(f64::total_cmp);
        let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p).round() as usize];
        println!("  p50 {:.0} ms   p95 {:.0} ms", pct(0.5), pct(0.95));
    }
    let opt = |v: &Option<f64>| v.map_or("—".to_owned(), |v| format!("{v:.1} ms"));
    println!(
        "  last: exec→main {}, main→first frame {main_to_frame_ms:.1} ms, exec→typing {}",
        opt(exec_to_main_ms),
        opt(exec_to_typeable_ms)
    );
    if let Some(PerfRecord::Sample {
        footprint_mb,
        resident_mb,
        ..
    }) = last_sample
    {
        let recent = &cpu[cpu.len().saturating_sub(60)..];
        let avg = recent.iter().sum::<f64>() / recent.len() as f64;
        println!(
            "Running cost (last {} samples, one per minute)",
            recent.len()
        );
        println!(
            "  memory {footprint_mb:.1} MB (resident {resident_mb:.1} MB)   CPU avg {avg:.2}%"
        );
    }
    0
}
