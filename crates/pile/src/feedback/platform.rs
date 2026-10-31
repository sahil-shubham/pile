//! What Send Feedback asks of the system: pile's build, the system's version and the device's
//! model; on the Mac a picture of the window you were in (`CGWindowListCreateImage` on pile's own
//! window, which needs no Screen Recording permission) and a new email in your mail app with the
//! files attached (`NSSharingService`'s Compose Email); on the iPhone the share sheet.

use std::path::{Path, PathBuf};

use super::Camera;
use super::diagnostics::{Sources, System};

/// Where diagnostics come from on this device.
pub fn sources() -> Sources {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    Sources {
        system: system(),
        log: super::log_path(),
        crash_reports: if cfg!(target_os = "macos") {
            home.as_ref().map(|h| h.join("Library/Logs/DiagnosticReports"))
        } else {
            None
        },
        home,
    }
}

/// `~/Downloads`, where Save to Downloads puts the files.
pub fn downloads() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| Path::new(&h).join("Downloads"))
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn system() -> System {
    objc2::rc::autoreleasepool(|_| System {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: apple::bundle_version(),
        os: format!(
            "{} {}",
            if cfg!(target_os = "ios") { "iOS" } else { "macOS" },
            apple::os_version()
        ),
        device: apple::model(),
    })
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn system() -> System {
    System {
        version: env!("CARGO_PKG_VERSION").to_owned(),
        commit: None,
        os: std::env::consts::OS.to_owned(),
        device: std::env::consts::ARCH.to_owned(),
    }
}

/// Ready to take a picture of the window in front now (the one Help → Send Feedback… was chosen
/// in), whenever it's asked for. The Mac only: on the iPhone, Send Feedback is in Settings,
/// which covers the page.
pub fn camera() -> Option<Camera> {
    #[cfg(target_os = "macos")]
    {
        let window = mac::front_window()?;
        Some(Box::new(move || mac::capture(window)))
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// A new email to Sahil with `message` and `files` (Mac), or the share sheet with them
/// (iPhone). Err when the system has no way to.
pub fn compose(message: &str, files: &[PathBuf]) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return mac::compose_email(message, files);
    #[cfg(target_os = "ios")]
    return ios::share(message, files);
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    {
        let _ = (message, files);
        Err("no way to send email here".into())
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple {
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::path::PathBuf;

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// `text` as an NSString (a NUL in it ends it).
    pub fn ns_string(text: &str) -> Retained<AnyObject> {
        let text = CString::new(text.split('\0').next().unwrap_or_default()).unwrap_or_default();
        // SAFETY: a NUL-terminated UTF-8 string that lives for the call.
        let string: Option<Retained<AnyObject>> =
            unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] };
        string.unwrap_or_else(|| unsafe { msg_send![class!(NSString), string] })
    }

    /// An NSString's text.
    ///
    /// # Safety
    /// `string` is an NSString.
    pub unsafe fn text(string: &AnyObject) -> String {
        // SAFETY: NSString's UTF8String, valid while the string is.
        unsafe {
            let utf8: *const c_char = msg_send![string, UTF8String];
            if utf8.is_null() {
                return String::new();
            }
            CStr::from_ptr(utf8).to_string_lossy().into_owned()
        }
    }

    /// An NSArray of `items`.
    pub fn array(items: &[Retained<AnyObject>]) -> Retained<AnyObject> {
        // SAFETY: a new mutable array, given objects.
        unsafe {
            let array: Retained<AnyObject> = msg_send![class!(NSMutableArray), array];
            for item in items {
                let _: () = msg_send![&array, addObject: &**item];
            }
            array
        }
    }

    /// A file URL for `path`.
    pub fn file_url(path: &std::path::Path) -> Option<Retained<AnyObject>> {
        let path = ns_string(&path.display().to_string());
        // SAFETY: NSURL's class method, given an NSString.
        unsafe { msg_send![class!(NSURL), fileURLWithPath: &*path] }
    }

    /// The message, then each file: what an email or the share sheet takes.
    pub fn items(message: &str, files: &[PathBuf]) -> Retained<AnyObject> {
        let mut items = vec![ns_string(message)];
        items.extend(files.iter().filter_map(|f| file_url(f)));
        array(&items)
    }

    /// The commit this build was made from: its bundle's `CFBundleVersion` (`scripts/bundle.sh`,
    /// `scripts/ios.sh`). None outside a bundle.
    pub fn bundle_version() -> Option<String> {
        let key = ns_string("CFBundleVersion");
        // SAFETY: the main bundle, and an Info.plist value that's an NSString when it's there.
        unsafe {
            let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), mainBundle];
            let value: Option<Retained<AnyObject>> =
                msg_send![&bundle?, objectForInfoDictionaryKey: &*key];
            let value = value?;
            let is_string: objc2::runtime::Bool = msg_send![&value, isKindOfClass: class!(NSString)];
            is_string.as_bool().then(|| text(&value)).filter(|v| !v.is_empty())
        }
    }

    /// "Version 27.0.1 (Build 26A434)".
    pub fn os_version() -> String {
        // SAFETY: NSProcessInfo's shared object and its version string.
        unsafe {
            let info: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
            let version: Retained<AnyObject> = msg_send![&info, operatingSystemVersionString];
            text(&version)
        }
    }

    /// The device's model: "Mac16,12" on a Mac, "iPhone14,5" on a phone (the simulator says
    /// which it stands in for).
    pub fn model() -> String {
        if let Ok(simulated) = std::env::var("SIMULATOR_MODEL_IDENTIFIER") {
            return format!("{simulated} (Simulator)");
        }
        let name = if cfg!(target_os = "ios") { c"hw.machine" } else { c"hw.model" };
        sysctl(name).unwrap_or_else(|| "an unknown device".into())
    }

    fn sysctl(name: &CStr) -> Option<String> {
        unsafe extern "C" {
            fn sysctlbyname(
                name: *const c_char,
                old: *mut c_void,
                old_len: *mut usize,
                new: *mut c_void,
                new_len: usize,
            ) -> i32;
        }
        let mut len = 0usize;
        // SAFETY: asking the size first, then reading at most that many bytes into `bytes`.
        unsafe {
            if sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            let mut bytes = vec![0u8; len];
            if sysctlbyname(name.as_ptr(), bytes.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) != 0 {
                return None;
            }
            bytes.truncate(len);
            let text = String::from_utf8_lossy(&bytes).trim_end_matches('\0').to_owned();
            (!text.is_empty()).then_some(text)
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void};
    use std::path::PathBuf;

    use objc2::encode::{Encoding, RefEncode};
    use objc2::rc::{Allocated, Retained, autoreleasepool};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};

    use super::apple;

    /// CoreGraphics' image, as AppKit's methods take it.
    #[repr(C)]
    struct CGImage {
        _private: [u8; 0],
    }

    // SAFETY: a CGImageRef is a pointer to the opaque `struct CGImage`.
    unsafe impl RefEncode for CGImage {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGImageRelease(image: *mut CGImage);
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSSharingServiceNameComposeEmail: *const AnyObject;
    }

    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    /// The window in front: AppKit's main window, else its key window, else pile's frontmost
    /// (pile isn't the active app), by number.
    pub fn front_window() -> Option<isize> {
        // SAFETY: the shared application and its windows, on the main thread (a menu action).
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if app.is_null() {
                return None;
            }
            let mut window: *mut AnyObject = msg_send![app, mainWindow];
            if window.is_null() {
                window = msg_send![app, keyWindow];
            }
            if window.is_null() {
                let ordered: *mut AnyObject = msg_send![app, orderedWindows];
                if !ordered.is_null() {
                    window = msg_send![ordered, firstObject];
                }
            }
            if window.is_null() {
                return None;
            }
            let number: isize = msg_send![window, windowNumber];
            (number > 0).then_some(number)
        }
    }

    /// The window numbered `window` as a PNG, at the screen's resolution, without its shadow.
    pub fn capture(window: isize) -> Option<Vec<u8>> {
        type CreateImage = unsafe extern "C" fn(CGRect, u32, u32, u32) -> *mut CGImage;
        // Looked up rather than linked: newer SDKs mark it unavailable in favour of
        // ScreenCaptureKit, which asks for Screen Recording even for an app's own window.
        // RTLD_DEFAULT: every image loaded, CoreGraphics among them.
        const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
        // kCGWindowListOptionIncludingWindow; kCGWindowImageBoundsIgnoreFraming | BestResolution.
        const INCLUDING_WINDOW: u32 = 1 << 3;
        const IMAGE_OPTIONS: u32 = (1 << 0) | (1 << 3);
        // CGRectNull: the window's own bounds.
        let null = CGRect { x: f64::INFINITY, y: f64::INFINITY, width: 0., height: 0. };
        autoreleasepool(|_| {
            // SAFETY: the symbol has this signature; the image is released once read.
            unsafe {
                let create = dlsym(RTLD_DEFAULT, c"CGWindowListCreateImage".as_ptr());
                if create.is_null() {
                    return None;
                }
                let create: CreateImage = std::mem::transmute(create);
                let image = create(null, INCLUDING_WINDOW, u32::try_from(window).ok()?, IMAGE_OPTIONS);
                if image.is_null() {
                    return None;
                }
                let rep: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
                let rep: Option<Retained<AnyObject>> = msg_send![rep, initWithCGImage: image];
                CGImageRelease(image);
                let properties: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
                // NSBitmapImageFileTypePNG.
                let png: Option<Retained<AnyObject>> =
                    msg_send![&rep?, representationUsingType: 4usize, properties: &*properties];
                let png = png?;
                let bytes: *const c_void = msg_send![&png, bytes];
                let len: usize = msg_send![&png, length];
                (!bytes.is_null() && len > 0)
                    .then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), len).to_vec())
            }
        })
    }

    /// A new email in the mail app to Sahil, `message` its body and `files` attached. It waits
    /// there to be sent, or not.
    pub fn compose_email(message: &str, files: &[PathBuf]) -> Result<(), String> {
        autoreleasepool(|_| {
            // SAFETY: AppKit's sharing service for email, given NSStrings and an NSArray, on the
            // main thread.
            unsafe {
                let service: Option<Retained<AnyObject>> = msg_send![
                    class!(NSSharingService),
                    sharingServiceNamed: NSSharingServiceNameComposeEmail
                ];
                let service = service.ok_or("this Mac has no way to write an email")?;
                let to = apple::array(&[apple::ns_string(super::super::ADDRESS)]);
                let subject = apple::ns_string(super::super::SUBJECT);
                let _: () = msg_send![&service, setRecipients: &*to];
                let _: () = msg_send![&service, setSubject: &*subject];
                let items = apple::items(message, files);
                let can: Bool = msg_send![&service, canPerformWithItems: &*items];
                if !can.as_bool() {
                    return Err("the mail app can't take it".into());
                }
                let _: () = msg_send![&service, performWithItems: &*items];
                Ok(())
            }
        })
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use std::ffi::c_void;
    use std::path::PathBuf;

    use objc2::encode::{Encode, Encoding};
    use objc2::rc::{Allocated, Retained, autoreleasepool};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    use super::apple;

    /// No completion block: nil, typed as a block parameter is.
    #[repr(transparent)]
    struct NoBlock(*const c_void);

    // SAFETY: a block parameter is a pointer, and nil is a valid one.
    unsafe impl Encode for NoBlock {
        const ENCODING: Encoding = Encoding::Block;
    }

    /// The share sheet with `message` and `files`: Mail, Messages, Save to Files…
    pub fn share(message: &str, files: &[PathBuf]) -> Result<(), String> {
        autoreleasepool(|_| {
            // SAFETY: UIKit's activity controller, presented from the key window's frontmost
            // controller, on the main thread.
            unsafe {
                let items = apple::items(message, files);
                let sheet: Allocated<AnyObject> = msg_send![class!(UIActivityViewController), alloc];
                let none: *const AnyObject = std::ptr::null();
                let sheet: Option<Retained<AnyObject>> =
                    msg_send![sheet, initWithActivityItems: &*items, applicationActivities: none];
                let sheet = sheet.ok_or("no share sheet")?;
                // Mail takes it as the subject.
                let subject = apple::ns_string(super::super::SUBJECT);
                let key = apple::ns_string("subject");
                let _: () = msg_send![&sheet, setValue: &*subject, forKey: &*key];
                let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
                let window: *mut AnyObject = msg_send![app, keyWindow];
                if window.is_null() {
                    return Err("no window to show the share sheet over".into());
                }
                let mut front: *mut AnyObject = msg_send![window, rootViewController];
                if front.is_null() {
                    return Err("no window to show the share sheet over".into());
                }
                loop {
                    let presented: *mut AnyObject = msg_send![front, presentedViewController];
                    if presented.is_null() {
                        break;
                    }
                    front = presented;
                }
                // An iPad shows it as a popover, which needs somewhere to point.
                let popover: *mut AnyObject = msg_send![&sheet, popoverPresentationController];
                if !popover.is_null() {
                    let view: *mut AnyObject = msg_send![front, view];
                    let _: () = msg_send![popover, setSourceView: view];
                }
                let _: () = msg_send![front, presentViewController: &*sheet, animated: true, completion: NoBlock(std::ptr::null())];
                Ok(())
            }
        })
    }
}
