//! Continuous, local perf monitoring. Each launch is timed to the moment you can type, and
//! footprint and CPU are sampled every minute while pile runs, into `.pile/perf.jsonl`.
//! `pile perf` summarises.
//!
//! "Can type" means: the window is active and the caret is in the page (normal launches), or a
//! synthetic keystroke went through the real input path into the page and the frame showing it
//! was painted (bench mode).
//!
//! `PILE_BENCH=1` (with a scratch `PILE_DIR`) runs one measured launch: the window opens without
//! taking focus, the keystroke probe runs, the app sits idle, prints its launch and idle records as
//! JSON lines, and quits.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, Keystroke, Window};
use pile_core::perf::{PerfLog, PerfRecord, mark, read};

use crate::pad::Pad;

const SAMPLE_EVERY: Duration = Duration::from_secs(60);
/// In bench mode: let launch work settle, then measure a quiet stretch.
const BENCH_SETTLE: Duration = Duration::from_secs(2);
const BENCH_IDLE: Duration = Duration::from_secs(5);
/// In bench mode: keystrokes typed after launch settles, one every `KEYSTROKE_GAP`.
const KEYSTROKE_PROBES: usize = 20;
const KEYSTROKE_GAP: Duration = Duration::from_millis(150);
/// Frames to wait for the window to become active before giving up on "typeable".
const FOCUS_FRAMES: u32 = 300;

pub fn bench_mode() -> bool {
    std::env::var_os("PILE_BENCH").is_some()
}

/// Starts monitoring. Call right after the main window opens.
pub fn start(private: &Path, main_at: SystemTime, window: &Window, pad: Entity<Pad>) {
    let log = PerfLog::new(private, main_at);
    window.on_next_frame(move |window, cx| {
        let frame_at = SystemTime::now();
        mark("first_frame");
        if bench_mode() {
            probe_keystroke(window, pad, frame_at, log, cx);
        } else {
            wait_for_focus(window, pad, frame_at, log, FOCUS_FRAMES, cx);
        }
    });
}

/// Types one character through the window's real input path and records the frame that shows it.
fn probe_keystroke(
    window: &mut Window,
    pad: Entity<Pad>,
    frame_at: SystemTime,
    log: PerfLog,
    cx: &mut App,
) {
    let before = pad.read(cx).body(cx).len();
    let keystroke = Keystroke::parse("x").expect("valid keystroke");
    window.dispatch_keystroke(keystroke, cx);
    let landed = pad.read(cx).body(cx).len() == before + 1;
    mark("keystroke_handled");
    let handle = window.window_handle();
    window.on_next_frame(move |_, cx| {
        mark("keystroke_painted");
        let typeable = landed.then(|| (SystemTime::now(), "keystroke"));
        record(log, frame_at, typeable, Some(handle), cx);
    });
}

/// Records "typeable" on the first frame where the window is active and the caret is in the page.
fn wait_for_focus(
    window: &mut Window,
    pad: Entity<Pad>,
    frame_at: SystemTime,
    log: PerfLog,
    frames_left: u32,
    cx: &mut App,
) {
    if window.is_window_active() && pad.read(cx).editor_focused(window, cx) {
        record(log, frame_at, Some((SystemTime::now(), "focus")), None, cx);
    } else if frames_left == 0 {
        record(log, frame_at, None, None, cx);
    } else {
        window.on_next_frame(move |window, cx| {
            wait_for_focus(window, pad, frame_at, log, frames_left - 1, cx)
        });
    }
}

fn record(
    mut log: PerfLog,
    frame_at: SystemTime,
    typeable: Option<(SystemTime, &str)>,
    window: Option<AnyWindowHandle>,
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
            // Steady-state keystroke → frame on screen, once launch work has settled.
            if let Some(window) = window {
                let latencies = Rc::new(RefCell::new(Vec::new()));
                for _ in 0..KEYSTROKE_PROBES {
                    let latencies = latencies.clone();
                    let _ = cx.update_window(window, |_, window, cx| {
                        let start = Instant::now();
                        window.dispatch_keystroke(Keystroke::parse("x").expect("valid"), cx);
                        window.on_next_frame(move |_, _| {
                            latencies
                                .borrow_mut()
                                .push(start.elapsed().as_secs_f64() * 1e3)
                        });
                    });
                    cx.background_executor().timer(KEYSTROKE_GAP).await;
                }
                let ms: Vec<f64> = latencies
                    .borrow()
                    .iter()
                    .map(|v| (v * 10.0).round() / 10.0)
                    .collect();
                println!("{}", serde_json::json!({"k": "keystrokes", "ms": ms}));
            }
            let _ = log.sample();
            cx.background_executor().timer(BENCH_IDLE).await;
            print_record(log.sample().ok().flatten());
            cx.update(|cx| cx.quit());
            return;
        }
        loop {
            cx.background_executor().timer(SAMPLE_EVERY).await;
            let _ = log.sample();
        }
    })
    .detach();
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
