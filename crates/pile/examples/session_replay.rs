//! Plays a writing session (`crates/pile-editor/tests/sessions/*.session`, see `pile-editor`'s
//! `tests/sessions.rs`) into a real pile window, key by key, as macOS events, and takes a
//! screenshot after every key: what the headless run checks, seen as the writer sees it.
//!
//! cargo run -p pile --release --example session_replay -- <session> [<session> …]
//!
//! Each session gets a fresh scratch pile, `$PILE_SESSIONS_DIR/<session>` (default
//! `/tmp/pile-sessions`), with `HOME` and the sync account (`PILE_SYNC_ACCOUNT=headful-scratch`)
//! pointed away from the real ones, and its own pile process (`$PILE_BIN`, default
//! `target/release/pile`), found by its pid, so no key reaches another pile; its window is made a
//! page tall. Frames go to `target/sessions/<session>/NN.png` (NN the window after key NN, 00
//! before the first) with a contact sheet beside them (`sheet.png`, and `index.html` naming each
//! frame's key) and the page as pile saved it (`page.md`). Keys are sent only while the scratch
//! pile's window is frontmost; the run stops otherwise. While it runs it holds
//! `/tmp/drive/screen.lock`, which other headful drivers on the machine take too.
//!
//! Needs Accessibility (to post events) and Screen Recording (for `screencapture`) for the terminal.
//! `<click:…>` and `<click-box>` need the page's layout, which only the headless run has: a session
//! with them is refused. So is a `vim:` one: its keys are Vim's, and a scratch pile starts with
//! Vim off (the headless run drives `pile-vim` itself).

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("session_replay drives macOS windows only");
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    // --- CoreGraphics and CoreFoundation, the calls `/tmp/drive/drive.swift` makes. ---

    type CFTypeRef = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    struct CGRect {
        origin: CGPoint,
        size: CGPoint,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> CFTypeRef;
        fn CGEventCreateKeyboardEvent(source: CFTypeRef, key: u16, down: bool) -> CFTypeRef;
        fn CGEventKeyboardSetUnicodeString(event: CFTypeRef, len: usize, chars: *const u16);
        fn CGEventCreateMouseEvent(source: CFTypeRef, kind: u32, at: CGPoint, button: u32) -> CFTypeRef;
        fn CGEventSetIntegerValueField(event: CFTypeRef, field: u32, value: i64);
        fn CGEventSetFlags(event: CFTypeRef, flags: u64);
        fn CGEventPost(tap: u32, event: CFTypeRef);
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
        fn CGRectMakeWithDictionaryRepresentation(dict: CFTypeRef, rect: *mut CGRect) -> bool;
        static kCGWindowOwnerPID: CFTypeRef;
        static kCGWindowNumber: CFTypeRef;
        static kCGWindowBounds: CFTypeRef;
        static kCGWindowLayer: CFTypeRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(obj: CFTypeRef);
        fn CFArrayGetCount(array: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CFTypeRef, i: isize) -> CFTypeRef;
        fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> bool;
    }

    const HID_SYSTEM_STATE: i32 = 1;
    const HID_EVENT_TAP: u32 = 0;
    const LEFT_MOUSE_DOWN: u32 = 1;
    const LEFT_MOUSE_UP: u32 = 2;
    const LEFT_MOUSE_DRAGGED: u32 = 6;
    const MOUSE_CLICK_STATE: u32 = 1;
    const ON_SCREEN_ONLY: u32 = 1;
    const CF_NUMBER_SINT64: isize = 4;
    const FLAG_SHIFT: u64 = 1 << 17;
    const FLAG_CONTROL: u64 = 1 << 18;
    const FLAG_ALTERNATE: u64 = 1 << 19;
    const FLAG_COMMAND: u64 = 1 << 20;

    /// A layer-0 window on screen, front to back.
    #[derive(Clone, Copy, Debug)]
    struct Window {
        id: u32,
        pid: i64,
        bounds: CGRect,
    }

    fn number(dict: CFTypeRef, key: CFTypeRef) -> Option<i64> {
        let mut out = 0i64;
        // SAFETY: `dict` is a window-info dictionary alive for the call; the value is a CFNumber.
        let value = unsafe { CFDictionaryGetValue(dict, key) };
        (!value.is_null() && unsafe { CFNumberGetValue(value, CF_NUMBER_SINT64, (&mut out as *mut i64).cast()) }).then_some(out)
    }

    fn windows() -> Vec<Window> {
        let mut out = Vec::new();
        // SAFETY: CoreGraphics returns an owned CFArray of CFDictionaries, released below; every
        // key is one of its exported constants.
        unsafe {
            let list = CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0);
            if list.is_null() {
                return out;
            }
            for i in 0..CFArrayGetCount(list) {
                let dict = CFArrayGetValueAtIndex(list, i);
                if number(dict, kCGWindowLayer) != Some(0) {
                    continue;
                }
                let (Some(id), Some(pid)) = (number(dict, kCGWindowNumber), number(dict, kCGWindowOwnerPID)) else { continue };
                let mut bounds = CGRect::default();
                let b = CFDictionaryGetValue(dict, kCGWindowBounds);
                if b.is_null() || !CGRectMakeWithDictionaryRepresentation(b, &mut bounds) {
                    continue;
                }
                out.push(Window { id: id as u32, pid, bounds });
            }
            CFRelease(list);
        }
        out
    }

    struct Events {
        source: CFTypeRef,
    }

    impl Events {
        fn new() -> Events {
            // SAFETY: a plain constructor; the source lives as long as the process.
            Events { source: unsafe { CGEventSourceCreate(HID_SYSTEM_STATE) } }
        }

        fn post(&self, event: CFTypeRef, flags: u64) {
            // SAFETY: `event` was just created by CoreGraphics and is released after posting.
            unsafe {
                CGEventSetFlags(event, flags);
                CGEventPost(HID_EVENT_TAP, event);
                CFRelease(event);
            }
        }

        fn key(&self, code: u16, flags: u64) {
            for down in [true, false] {
                // SAFETY: see `post`.
                let e = unsafe { CGEventCreateKeyboardEvent(self.source, code, down) };
                self.post(e, flags);
            }
            sleep(Duration::from_millis(15));
        }

        /// A character as the keyboard would type it, whatever the layout (drive.swift's `type`).
        fn char(&self, c: char) {
            let mut units = [0u16; 2];
            let units = c.encode_utf16(&mut units);
            for down in [true, false] {
                // SAFETY: see `post`; `units` outlives the call that copies it.
                let e = unsafe { CGEventCreateKeyboardEvent(self.source, 0, down) };
                unsafe { CGEventKeyboardSetUnicodeString(e, units.len(), units.as_ptr()) };
                self.post(e, 0);
            }
            sleep(Duration::from_millis(15));
        }

        fn mouse(&self, kind: u32, at: CGPoint) {
            // SAFETY: see `post`.
            let e = unsafe { CGEventCreateMouseEvent(self.source, kind, at, 0) };
            unsafe { CGEventSetIntegerValueField(e, MOUSE_CLICK_STATE, 1) };
            self.post(e, 0);
        }

        fn drag(&self, from: CGPoint, to: CGPoint) {
            self.mouse(LEFT_MOUSE_DOWN, from);
            for i in 1..=20 {
                let t = i as f64 / 20.0;
                self.mouse(LEFT_MOUSE_DRAGGED, CGPoint { x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t });
                sleep(Duration::from_millis(16));
            }
            self.mouse(LEFT_MOUSE_UP, to);
        }

        fn click(&self, at: CGPoint) {
            self.mouse(LEFT_MOUSE_DOWN, at);
            self.mouse(LEFT_MOUSE_UP, at);
        }
    }

    /// macOS virtual key codes (drive.swift's table).
    fn keycode(name: &str) -> Option<u16> {
        Some(match name {
            "enter" | "return" => 36,
            "tab" => 48,
            "space" => 49,
            "backspace" => 51,
            "escape" => 53,
            "delete" => 117,
            "left" => 123,
            "right" => 124,
            "down" => 125,
            "up" => 126,
            "home" => 115,
            "end" => 119,
            "pageup" => 116,
            "pagedown" => 121,
            k if k.chars().count() == 1 => {
                match k {
                    "a" => 0, "s" => 1, "d" => 2, "f" => 3, "h" => 4, "g" => 5, "z" => 6, "x" => 7, "c" => 8,
                    "v" => 9, "b" => 11, "q" => 12, "w" => 13, "e" => 14, "r" => 15, "y" => 16, "t" => 17,
                    "1" => 18, "2" => 19, "3" => 20, "4" => 21, "6" => 22, "5" => 23, "=" => 24, "9" => 25,
                    "7" => 26, "-" => 27, "8" => 28, "0" => 29, "]" => 30, "o" => 31, "u" => 32, "[" => 33,
                    "i" => 34, "p" => 35, "l" => 37, "j" => 38, "k" => 40, "n" => 45, "m" => 46, "`" => 50,
                    "/" => 44, "," => 43, "." => 47, ";" => 41, "'" => 39, "\\" => 42,
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    // --- Sessions: the headless suite's format, the keys for pile's setup. ---

    #[derive(Clone, Debug)]
    enum Step {
        Char(char),
        /// GPUI's spelling: `shift-tab`, `cmd-b`.
        Key(String),
        Paste(String),
        Pause,
    }

    impl Step {
        fn label(&self) -> String {
            match self {
                Step::Char(' ') => "<sp>".into(),
                Step::Char(c) => c.to_string(),
                Step::Key(k) => format!("<{k}>"),
                Step::Paste(t) => format!("<paste:{}>", t.escape_default()),
                Step::Pause => "<pause>".into(),
            }
        }
    }

    fn unescape(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            match (c, c == '\\') {
                (_, true) => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some(other) => out.push(other),
                    None => {}
                },
                (c, false) => out.push(c),
            }
        }
        out
    }

    struct Session {
        start: String,
        steps: Vec<Step>,
    }

    fn load(path: &Path) -> Result<Session, String> {
        let file = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let at = file.find("\n---").ok_or("no `---` before the keys")?;
        let (head, keys) = file.split_at(at + 1);
        let mut start = String::new();
        let mut pile = false;
        for line in head.lines() {
            match line.split_once(':') {
                Some(("setups", v)) => pile = v.split_whitespace().any(|s| s == "line"),
                Some(("start", v)) => start = unescape(v.trim().trim_matches('"')),
                Some(("vim", _)) => return Err("a `vim:` session's keys are Vim's, and a scratch pile has Vim off: replay it headless".into()),
                _ => {}
            }
        }
        if !pile {
            return Err("not a session for pile's setup".into());
        }
        let mut script = String::new();
        let mut on = false;
        for line in keys.lines() {
            match line {
                "---" | "--- line" | "--- both" => on = true,
                "--- paragraph" => on = false,
                _ if on && !line.trim_start().starts_with("//") => script.push_str(line),
                _ => {}
            }
        }
        let mut steps = Vec::new();
        let mut rest = script.as_str();
        while let Some(c) = rest.chars().next() {
            if c == '<'
                && let Some(end) = rest.find('>')
            {
                let token = &rest[1..end];
                rest = &rest[end + 1..];
                steps.push(match token {
                    "lt" => Step::Char('<'),
                    "sp" => Step::Char(' '),
                    "pause" => Step::Pause,
                    "bs" => Step::Key("backspace".into()),
                    "del" => Step::Key("delete".into()),
                    t if t.starts_with("paste:") => Step::Paste(unescape(&t[6..])),
                    t if t.starts_with("click") => return Err(format!("<{t}> needs the page's layout: replay it headless")),
                    t => Step::Key(t.strip_prefix("s-").map_or_else(|| t.to_string(), |k| format!("shift-{k}")).replace("-bs", "-backspace")),
                });
                continue;
            }
            steps.push(Step::Char(c));
            rest = &rest[c.len_utf8()..];
        }
        Ok(Session { start, steps })
    }

    // --- The run. ---

    /// The window's height for the run (points).
    const WINDOW_HEIGHT: f64 = 640.0;

    /// `/tmp/drive/screen.lock`, held while keys go to the screen.
    struct ScreenLock;

    impl ScreenLock {
        fn take() -> ScreenLock {
            let _ = std::fs::create_dir_all("/tmp/drive");
            let mut told = false;
            while std::fs::create_dir("/tmp/drive/screen.lock").is_err() {
                if !std::mem::replace(&mut told, true) {
                    eprintln!("waiting for /tmp/drive/screen.lock");
                }
                sleep(Duration::from_secs(1));
            }
            ScreenLock
        }
    }

    impl Drop for ScreenLock {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir("/tmp/drive/screen.lock");
        }
    }

    struct Pile {
        child: Child,
        window: Window,
    }

    impl Drop for Pile {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    fn launch(bin: &Path, dir: &Path) -> Result<Pile, String> {
        let _ = std::fs::remove_dir_all(dir);
        let home = dir.join("home");
        std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
        let child = Command::new(bin)
            .env("PILE_DIR", dir.join("pile"))
            .env("PILE_SYNC_ACCOUNT", "headful-scratch")
            .env("HOME", &home)
            .stdout(std::fs::File::create(dir.join("pile.log")).map_err(|e| e.to_string())?)
            .stderr(std::fs::File::create(dir.join("pile.err")).map_err(|e| e.to_string())?)
            .spawn()
            .map_err(|e| format!("{}: {e}", bin.display()))?;
        let pid = child.id() as i64;
        let started = Instant::now();
        let mut pile = Pile { child, window: Window { id: 0, pid, bounds: CGRect::default() } };
        while started.elapsed() < Duration::from_secs(20) {
            if let Some(w) = windows().into_iter().find(|w| w.pid == pid && w.bounds.size.x > 300.0) {
                pile.window = w;
                // Let the first frame and today's page land.
                sleep(Duration::from_millis(1500));
                return Ok(pile);
            }
            sleep(Duration::from_millis(200));
        }
        Err("pile's window didn't appear in 20 s".into())
    }

    /// Whether the scratch pile's window is the frontmost window: keys go only there.
    fn frontmost(pile: &Pile) -> bool {
        windows().first().is_some_and(|w| w.pid == pile.window.pid)
    }

    fn focus(events: &Events, pile: &Pile) -> Result<(), String> {
        for _ in 0..5 {
            if frontmost(pile) {
                return Ok(());
            }
            let b = pile.window.bounds;
            // The page, low in the window: a click there brings the window forward and puts the
            // caret in today's page.
            events.click(CGPoint { x: b.origin.x + b.size.x / 2.0, y: b.origin.y + b.size.y * 0.8 });
            sleep(Duration::from_millis(400));
        }
        if frontmost(pile) { Ok(()) } else { Err("the scratch pile's window isn't frontmost; stopped".into()) }
    }

    fn flags_and_key(spelling: &str) -> Result<(u64, u16), String> {
        let mut flags = 0;
        let mut parts: Vec<&str> = spelling.split('-').collect();
        // `cmd--` is ⌘ and the minus key.
        if spelling.ends_with("--") {
            parts.truncate(parts.len() - 2);
            parts.push("-");
        }
        let key = parts.pop().ok_or("an empty key")?;
        for m in parts {
            flags |= match m {
                "cmd" => FLAG_COMMAND,
                "shift" => FLAG_SHIFT,
                "alt" => FLAG_ALTERNATE,
                "ctrl" => FLAG_CONTROL,
                other => return Err(format!("unknown modifier {other}")),
            };
        }
        Ok((flags, keycode(key).ok_or_else(|| format!("no key code for {key}"))?))
    }

    fn shoot(window: u32, path: &Path) -> Result<(), String> {
        let status = Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", "-l", &window.to_string()])
            .arg(path)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() { Ok(()) } else { Err(format!("screencapture failed for {}", path.display())) }
    }

    fn pbcopy(text: &str) -> Result<(), String> {
        use std::io::Write;
        let mut child = Command::new("/usr/bin/pbcopy").stdin(std::process::Stdio::piped()).spawn().map_err(|e| e.to_string())?;
        child.stdin.take().unwrap().write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        child.wait().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn replay(name: &str, sessions: &Path, out: &Path, scratch: &Path, bin: &Path) -> Result<Vec<String>, String> {
        let session = load(&sessions.join(format!("{name}.session")))?;
        let frames = out.join(name);
        let _ = std::fs::remove_dir_all(&frames);
        std::fs::create_dir_all(&frames).map_err(|e| e.to_string())?;
        let events = Events::new();
        let _lock = ScreenLock::take();
        let mut pile = launch(bin, &scratch.join(name))?;
        focus(&events, &pile)?;
        // A new pile's window is a few rows tall: its bottom edge dragged down to a page's height,
        // the edge's grip found by trying just inside and just outside it.
        for edge in [-1.0, 2.0, -3.0, 4.0] {
            let b = pile.window.bounds;
            if b.size.y >= WINDOW_HEIGHT - 1.0 {
                break;
            }
            let grip = CGPoint { x: b.origin.x + b.size.x / 2.0, y: b.origin.y + b.size.y + edge };
            events.drag(grip, CGPoint { x: grip.x, y: b.origin.y + WINDOW_HEIGHT + edge });
            sleep(Duration::from_millis(600));
            if let Some(w) = windows().into_iter().find(|w| w.id == pile.window.id) {
                pile.window = w;
            }
            focus(&events, &pile)?;
        }
        // Today's page of a new pile is empty but for its folded frontmatter: a click in the page
        // gives it the keys, the caret to its end, then the session's starting text pasted as is.
        let b = pile.window.bounds;
        events.click(CGPoint { x: b.origin.x + b.size.x / 2.0, y: b.origin.y + b.size.y * 0.5 });
        sleep(Duration::from_millis(300));
        focus(&events, &pile)?;
        events.key(125, FLAG_COMMAND);
        if !session.start.is_empty() {
            pbcopy(&session.start)?;
            events.key(9, FLAG_COMMAND | FLAG_SHIFT);
            events.key(125, FLAG_COMMAND);
        }
        sleep(Duration::from_millis(300));
        let mut labels = vec!["(start)".to_string()];
        shoot(pile.window.id, &frames.join("00.png"))?;
        for (n, step) in session.steps.iter().enumerate() {
            focus(&events, &pile)?;
            match step {
                Step::Char(c) => events.char(*c),
                Step::Key(k) => {
                    let (flags, code) = flags_and_key(k)?;
                    events.key(code, flags);
                }
                Step::Paste(text) => {
                    pbcopy(text)?;
                    events.key(9, FLAG_COMMAND);
                }
                Step::Pause => sleep(Duration::from_secs(3)),
            }
            sleep(Duration::from_millis(120));
            shoot(pile.window.id, &frames.join(format!("{:02}.png", n + 1)))?;
            labels.push(step.label());
        }
        // The page as pile saved it, once its save after typing has landed.
        sleep(Duration::from_secs(3));
        let days = scratch.join(name).join("pile/days");
        if let Some(page) = std::fs::read_dir(&days).ok().and_then(|d| d.filter_map(Result::ok).map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "md"))) {
            std::fs::copy(&page, frames.join("page.md")).map_err(|e| e.to_string())?;
        }
        Ok(labels)
    }

    /// Every frame scaled down in a grid (`sheet.png`), and a page naming each frame's key.
    fn contact_sheet(frames: &Path, labels: &[String]) -> Result<(), String> {
        use image::{GenericImage, RgbaImage, imageops};
        const COLUMNS: u32 = 6;
        const THUMB_W: u32 = 360;
        let mut thumbs = Vec::new();
        for n in 0..labels.len() {
            let img = image::open(frames.join(format!("{n:02}.png"))).map_err(|e| e.to_string())?.to_rgba8();
            let h = (img.height() as f32 * THUMB_W as f32 / img.width() as f32).round() as u32;
            thumbs.push(imageops::resize(&img, THUMB_W, h.max(1), imageops::FilterType::Triangle));
        }
        let cell_h = thumbs.iter().map(|t| t.height()).max().unwrap_or(1) + 8;
        let rows = (thumbs.len() as u32).div_ceil(COLUMNS);
        let mut sheet = RgbaImage::from_pixel(COLUMNS * (THUMB_W + 8), rows * cell_h, image::Rgba([40, 40, 40, 255]));
        for (k, t) in thumbs.iter().enumerate() {
            let (c, r) = (k as u32 % COLUMNS, k as u32 / COLUMNS);
            sheet.copy_from(t, c * (THUMB_W + 8) + 4, r * cell_h + 4).map_err(|e| e.to_string())?;
        }
        sheet.save(frames.join("sheet.png")).map_err(|e| e.to_string())?;
        let cells: String = labels
            .iter()
            .enumerate()
            .map(|(n, l)| {
                let l = l.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
                format!("<figure><img src=\"{n:02}.png\"><figcaption>{n:02} {l}</figcaption></figure>\n")
            })
            .collect();
        let html = format!(
            "<!doctype html><meta charset=utf-8><style>body{{display:grid;grid-template-columns:repeat(4,1fr);gap:8px;background:#222;color:#ddd;font:13px ui-monospace}}img{{width:100%}}figure{{margin:0}}</style>\n{cells}"
        );
        std::fs::write(frames.join("index.html"), html).map_err(|e| e.to_string())
    }

    pub fn main() {
        let names: Vec<String> = std::env::args().skip(1).collect();
        if names.is_empty() {
            eprintln!("usage: session_replay <session> [<session> …]  (names from crates/pile-editor/tests/sessions)");
            std::process::exit(2);
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let sessions = root.join("crates/pile-editor/tests/sessions");
        let out = root.join("target/sessions");
        let scratch = std::env::var_os("PILE_SESSIONS_DIR").map_or_else(|| PathBuf::from("/tmp/pile-sessions"), PathBuf::from);
        let bin = std::env::var_os("PILE_BIN").map_or_else(|| root.join("target/release/pile"), PathBuf::from);
        let mut failed = false;
        for name in &names {
            match replay(name, &sessions, &out, &scratch, &bin).and_then(|labels| contact_sheet(&out.join(name), &labels).map(|()| labels.len())) {
                Ok(frames) => println!("{name}: {frames} frames in {}", out.join(name).display()),
                Err(e) => {
                    eprintln!("{name}: {e}");
                    failed = true;
                }
            }
        }
        if failed {
            std::process::exit(1);
        }
    }
}
