//! pile on iOS, the first step (`docs/PLAN-roadmap.md`, "iOS"): the same page as on the Mac, today's,
//! in one window, on GPUI through `gpui-mobile`. The pile lives in the app's Documents folder, so
//! the Files app shows it and can put notes in. Nothing syncs yet.
//!
//! The Xcode app in `ios/` calls `pile_ios_register` and then `gpui_ios_run_demo` (from
//! `gpui-mobile`, which starts GPUI's run loop with what was registered); `scripts/ios.sh` builds
//! and installs it.

#![cfg(target_os = "ios")]

use std::path::PathBuf;

use gpui_kit::App;
use pile_core::PileDir;

/// Registers pile as the app GPUI runs. Called once, before `gpui_ios_run_demo`.
#[unsafe(no_mangle)]
pub extern "C" fn pile_ios_register() {
    std::panic::set_hook(Box::new(|info| nslog(&format!("pile panicked: {info}"))));
    let _ = log::set_logger(&NsLog).map(|()| log::set_max_level(log::LevelFilter::Info));
    gpui_mobile::ios::ffi::set_app_callback(Box::new(|cx: &mut App| {
        let pile = PileDir::new(documents().join("Pile"));
        if let Err(error) = pile.ensure() {
            nslog(&format!(
                "pile: couldn't make {}: {error}",
                pile.root().display()
            ));
        }
        pile::init(cx);
        pile::windows::init(pile, cx);
        pile::windows::open_main(cx);
    }));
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
