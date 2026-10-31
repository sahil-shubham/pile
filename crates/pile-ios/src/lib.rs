//! pile on iOS, the first step (`docs/PLAN-roadmap.md`, "iOS"): the same page as on the Mac, today's,
//! in one window, on GPUI through `gpui-mobile`. The pile lives in the app's Documents folder, so
//! the Files app shows it and can put notes in. It syncs as the Mac does (`pile::sync`): coming to
//! the front, every 30 seconds there, and once going to the back, which `gpui-mobile` reports as
//! the window becoming active or not; that last one runs in a background task (`main.m`,
//! `pile_ios_set_background_task`), so iOS lets it finish before suspending the app.
//!
//! The Xcode app in `ios/` calls `pile_ios_register` and then `gpui_ios_run_demo` (from
//! `gpui-mobile`, which starts GPUI's run loop with what was registered); `scripts/ios.sh` builds
//! and installs it.
//!
//! Launches are timed as on the Mac (`pile::perf`): to `.pile/perf.jsonl`, and with `PILE_BENCH=1`
//! one measured launch on a scratch pile (`Documents/bench`, emptied first with
//! `PILE_BENCH_FRESH=1`) that prints its records to stdout and exits (`scripts/ios.sh bench`).
//!
//! `PILE_EDITOR_DEMO=1` opens the new editor (`pile-editor`) on a test document instead, for its
//! device test (`editor_demo`, `docs/research/editor-core/e4/device-test.md`).

#![cfg(target_os = "ios")]

mod editor_demo;

use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use gpui_kit::App;
use pile_core::PileDir;
use pile_core::perf::mark;

/// How the app keeps running in the back (`UIApplication.beginBackgroundTask` and its end), as
/// `main.m` hands them over.
static BACKGROUND_TASK: OnceLock<(extern "C" fn() -> u64, extern "C" fn(u64))> = OnceLock::new();

/// Called by the app before `pile_ios_register`: how to keep running in the back, so the sync
/// pile starts going there finishes (`pile::sync::keep_running_with`).
#[unsafe(no_mangle)]
pub extern "C" fn pile_ios_set_background_task(
    begin: extern "C" fn() -> u64,
    end: extern "C" fn(u64),
) {
    let _ = BACKGROUND_TASK.set((begin, end));
}

/// URLs opened from outside (`pile_ios_open_url`), waiting for the page: the receiving end is
/// taken once pile is up.
type Opened = (futures::channel::mpsc::UnboundedSender<String>, Mutex<Option<futures::channel::mpsc::UnboundedReceiver<String>>>);
static OPENED: LazyLock<Opened> = LazyLock::new(|| {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    (tx, Mutex::new(Some(rx)))
});

/// Called by the app with a URL opened from outside: another device's code for pile's server
/// (the Camera scanning its QR code opens `pile:j1.…`). Kept until pile is up, then Settings
/// opens and joins with it (`pile::settings_page::opened`).
///
/// # Safety
/// `url` is null or a NUL-terminated string that lives for the call (main.m's `UTF8String`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pile_ios_open_url(url: *const std::ffi::c_char) {
    if url.is_null() {
        return;
    }
    // SAFETY: main.m passes a NUL-terminated UTF-8 string that lives for the call.
    let url = unsafe { std::ffi::CStr::from_ptr(url) }.to_string_lossy().into_owned();
    let _ = OPENED.0.unbounded_send(url);
}

/// Registers pile as the app GPUI runs. Called once, before `gpui_ios_run_demo`, when UIKit has
/// launched and loaded the app's view: the iOS counterpart of the Mac's `main`.
#[unsafe(no_mangle)]
pub extern "C" fn pile_ios_register() {
    let main_at = SystemTime::now();
    mark("uikit");
    // What pile writes to stderr, a panic's message too, goes to its log for Settings → Send
    // Feedback… (a measured launch keeps its stderr); panics go to the device log as well.
    if !pile::perf::bench_mode() {
        pile::feedback::keep_log();
    }
    std::panic::set_hook(Box::new(|info| {
        eprintln!("pile panicked: {info}");
        nslog(&format!("pile panicked: {info}"))
    }));
    let _ = log::set_logger(&NsLog).map(|()| log::set_max_level(log::LevelFilter::Info));
    if std::env::var_os("PILE_BENCH_MERGE").is_some() {
        bench_merge();
    }
    if std::env::var_os("PILE_EDITOR_DEMO").is_some() {
        gpui_mobile::ios::ffi::set_app_callback(Box::new(editor_demo::open));
        return;
    }
    let bench = pile::perf::bench_mode();
    if bench {
        // A measured launch must end, even if the page never takes typing.
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(30));
            println!(r#"{{"k":"timeout","reason":"no typeable frame within 30 s"}}"#);
            std::process::exit(3);
        });
    }
    gpui_mobile::ios::ffi::set_app_callback(Box::new(move |cx: &mut App| {
        mark("launched");
        let writer = match device_writer() {
            Ok(writer) => writer,
            Err(error) => {
                // Nothing can be written without knowing who writes it.
                nslog(&format!("pile: no writer id for this phone: {error}"));
                std::process::exit(1);
            }
        };
        // UI tests run each launch on a pile of its own, made fresh (`PILE_FRESH_PILE`: its folder's
        // name in Documents), so what earlier runs typed can't change what a test sees.
        let fresh = std::env::var("PILE_FRESH_PILE").ok().filter(|n| !n.is_empty() && !n.contains('/'));
        let name = fresh.as_deref().unwrap_or(if bench { "bench" } else { "Pile" });
        let pile = PileDir::new(documents().join(name), writer);
        if fresh.is_some() || (bench && std::env::var_os("PILE_BENCH_FRESH").is_some()) {
            let _ = std::fs::remove_dir_all(pile.root());
        }
        if let Err(error) = pile.ensure() {
            nslog(&format!(
                "pile: couldn't make {}: {error}",
                pile.root().display()
            ));
        }
        pile::init(cx);
        pile::touch::enable(cx);

        mark("init");
        let private = pile.private();
        pile::windows::init(pile, cx);
        if !bench {
            pile::sync::start(Some("iPhone".into()), cx);
            if let Some(&(begin, end)) = BACKGROUND_TASK.get() {
                pile::sync::keep_running_with(
                    Arc::new(move || {
                        let task = begin();
                        Box::new(move || end(task))
                    }),
                    cx,
                );
            }
            // A sync link the Mac left here (`scripts/ios.sh device --sync`) joins as one pasted
            // in Settings does: checked, taken for this phone, then kept in the Keychain.
            if let Some(state) = pile_core::device::state_dir() {
                match pile::sync::take_link_file(&state.join("sync-link"), cx) {
                    Ok(Some(joining)) => cx
                        .spawn(async move |_| match joining.await {
                            Ok(()) => nslog("pile: joined the Mac's sync"),
                            Err(error) => nslog(&format!("pile: couldn't join the sync: {error}")),
                        })
                        .detach(),
                    Ok(None) => {}
                    Err(error) => nslog(&format!("pile: couldn't take the sync link: {error}")),
                }
            }
        }
        let first = pile::windows::open_main(cx);
        mark("first_draw");
        let pad = first.pad.clone();
        first.update(cx, |_, window, _| {
            pile::perf::start(&private, main_at, window, pad);
        });
        // Codes opened from outside, at launch or later.
        if !bench && let Some(mut opened) = OPENED.1.lock().ok().and_then(|mut rx| rx.take()) {
            cx.spawn(async move |cx| {
                use futures::StreamExt;
                while let Some(url) = opened.next().await {
                    cx.update(|cx| pile::settings_page::opened(&url, cx));
                }
            })
            .detach();
        }
        if bench {
            println!("{}", device_state());
        }
    }));
}

/// This phone's writer id (`pile_core::device`), in `Library/Application Support/pile`, kept out
/// of iCloud and computer backups and bound to this phone (`identifierForVendor`): a phone
/// restored from a backup, or given this one's files, writes as a new writer, never as this one.
fn device_writer() -> std::io::Result<String> {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    let state = pile_core::device::state_dir()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "HOME is not set"))?;
    // SAFETY: UIDevice's vendor id and its string, on the main thread at launch; either may be
    // nil (then the id isn't bound to the phone).
    let machine = unsafe {
        let device: *mut AnyObject = msg_send![class!(UIDevice), currentDevice];
        let vendor: *mut AnyObject = msg_send![device, identifierForVendor];
        if vendor.is_null() {
            None
        } else {
            let string: *mut AnyObject = msg_send![vendor, UUIDString];
            let utf8: *const std::ffi::c_char = msg_send![string, UTF8String];
            (!utf8.is_null()).then(|| {
                std::ffi::CStr::from_ptr(utf8)
                    .to_string_lossy()
                    .into_owned()
            })
        }
    };
    let writer = pile_core::device::writer(&state, machine.as_deref())?;
    let path = std::ffi::CString::new(state.join("writer").to_string_lossy().into_owned())
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
    unsafe extern "C" {
        static NSURLIsExcludedFromBackupKey: *mut AnyObject;
    }
    // SAFETY: Foundation calls on valid objects: a file URL from a NUL-terminated path, a boxed
    // YES, and Foundation's own key; the error out-parameter may be null.
    let excluded: Bool = unsafe {
        let path: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: path.as_ptr()];
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: path];
        let yes: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::YES];
        let none: *mut *mut AnyObject = std::ptr::null_mut();
        msg_send![url, setResourceValue: yes, forKey: NSURLIsExcludedFromBackupKey, error: none]
    };
    if !excluded.as_bool() {
        nslog("pile: couldn't keep the writer id out of backups");
    }
    Ok(writer)
}

/// Merging on this phone, as `cargo bench -p pile-merge --bench merge` measures it on the Mac
/// (`pile_merge::scenario`): JSON lines on stdout, then the process ends. `scripts/ios.sh bench`.
fn bench_merge() -> ! {
    use std::time::Instant;
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    let report = |name: &str, value: f64, unit: &str| {
        println!(r#"{{"bench":"{name}","value":{value:.3},"unit":"{unit}"}}"#);
    };
    let ((mac, mac_edits), (phone, phone_edits)) = pile_merge::scenario::day_apart();
    let (mut into_mac, mut into_phone) = (Vec::new(), Vec::new());
    for _ in 0..5 {
        let mut doc = mac.clone();
        let t = Instant::now();
        doc.merge(&phone_edits).expect("a valid day");
        into_mac.push(ms(t));
        let mut doc = phone.clone();
        let t = Instant::now();
        doc.merge(&mac_edits).expect("a valid day");
        into_phone.push(ms(t));
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    report("merge_day_into_mac", median(into_mac), "ms");
    report("merge_day_into_phone", median(into_phone), "ms");
    let mut typist = pile_merge::scenario::Typist::new(pile_merge::scenario::page(), "phone", 7);
    let mut per: Vec<f64> = (0..3000)
        .map(|_| {
            let t = Instant::now();
            typist.step();
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    per.sort_by(f64::total_cmp);
    report("merge_local_edit_p99", per[per.len() * 99 / 100], "us");
    let ((mut week, _), (_, phone_week)) = pile_merge::scenario::apart(30_000, 1000, 31, 37);
    let t = Instant::now();
    week.merge(&phone_week).expect("a valid week");
    report("merge_week_into_mac", ms(t), "ms");
    std::process::exit(0);
}

/// What the phone was doing during a measured launch, so a hot or throttled phone shows in the
/// numbers instead of passing for pile.
fn device_state() -> String {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};
    // SAFETY: plain property reads on the shared process-info and device objects, on the main
    // thread (GPUI's app callback).
    let (thermal, low_power, battery, level) = unsafe {
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let thermal: isize = msg_send![info, thermalState];
        let low_power: Bool = msg_send![info, isLowPowerModeEnabled];
        let device: *mut AnyObject = msg_send![class!(UIDevice), currentDevice];
        let _: () = msg_send![device, setBatteryMonitoringEnabled: true];
        let battery: isize = msg_send![device, batteryState];
        let level: f32 = msg_send![device, batteryLevel];
        (thermal, low_power.as_bool(), battery, level)
    };
    let thermal = ["nominal", "fair", "serious", "critical"]
        .get(thermal as usize)
        .copied()
        .unwrap_or("unknown");
    let battery = ["unknown", "unplugged", "charging", "full"]
        .get(battery as usize)
        .copied()
        .unwrap_or("unknown");
    serde_json::json!({
        "k": "device",
        "thermal": thermal,
        "low_power": low_power,
        "battery": battery,
        "battery_level": (level * 100.0).round() / 100.0,
    })
    .to_string()
}

/// `log` records to the device log: gpui-mobile reports the keyboard, lifecycle and frames there.
struct NsLog;

impl log::Log for NsLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn || metadata.target().starts_with("gpui_mobile")
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            nslog(&format!("[{}] {}", record.level(), record.args()));
        }
    }

    fn flush(&self) {}
}

/// The app's Documents folder: `$HOME/Documents` inside its container.
fn documents() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join("Documents")
}

/// To the device log (Console, `xcrun devicectl … --console`), where stderr doesn't reliably go.
fn nslog(message: &str) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe extern "C" {
        fn NSLog(format: *mut AnyObject, ...);
    }
    let Ok(message) = std::ffi::CString::new(message) else {
        return;
    };
    // SAFETY: NSString from valid NUL-terminated UTF-8; "%@" takes exactly the one object passed.
    unsafe {
        let text: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: message.as_ptr()];
        let format: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: c"%@".as_ptr()];
        NSLog(format, text);
    }
}
