//! Send Feedback: Help → Send Feedback… on the Mac, Settings → Send Feedback… on the iPhone (it
//! has no menu bar). One way in for problems and ideas alike: a tester rarely knows which a thing
//! is, and both go to the same person.
//!
//! pile sends nothing itself (no telemetry, `docs/PLAN-roadmap.md` principle 6). The window has a
//! box to write in and two things to add, both off until ticked: a screenshot of the window you
//! were in (the Mac), and diagnostics (`diagnostics`), shown in full under the tick, exactly as
//! they'd go, before anything goes; note names stay out of them unless ticked too. Sending writes
//! a new email to Sahil in your own mail app with the files attached (the Mac's Compose Email
//! sharing service) for you to send or not; without a mail app that takes it, the files go to
//! Downloads and the address is copied. The iPhone hands them to the share sheet and copies the
//! address.
//!
//! pile's own log, which diagnostics end with, is what it writes to stderr: `keep_log` puts it in
//! `~/Library/Logs/pile/pile.log` when no terminal shows it.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use gpui_kit::base::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, ClickEvent, ClipboardItem, Context, Entity, EventEmitter,
    FocusHandle, Focusable, FontWeight, Hsla, IntoElement, ObjectFit, Render, RenderImage,
    ScrollHandle, SharedString, Subscription, Task, WeakEntity, Window, div, img, px,
};
use pile_core::PileDir;

use crate::settings_page::{
    fact, fine, group, overline, primary, row_item, secondary, text_button, toggle,
};
use crate::style::Style;
use crate::{touch, windows};

pub mod diagnostics;
mod platform;

pub use diagnostics::{Gathered, Sources, System};
pub use platform::{downloads, sources};

/// Where feedback goes: Sahil, who makes pile.
pub const ADDRESS: &str = "hello@sahil-shubham.in";
pub const SUBJECT: &str = "pile feedback";

/// The files a bundle can hold. The message is the email's body; saved to Downloads, it's a file
/// of its own.
pub const MESSAGE_FILE: &str = "message.txt";
pub const DIAGNOSTICS_FILE: &str = "diagnostics.txt";
pub const SCREENSHOT_FILE: &str = "screenshot.png";

/// The window's key context.
pub const CONTEXT: &str = "Feedback";

gpui_kit::actions!(
    pile,
    [
        /// Help → Send Feedback…: the window to write to Sahil in.
        SendFeedback,
        /// Esc in Send Feedback: closes it.
        CloseFeedback,
    ]
);

/// Takes a picture of the window Send Feedback was opened from, as a PNG, when asked.
pub type Camera = Box<dyn Fn() -> Option<Vec<u8>>>;

pub enum FeedbackEvent {
    Close,
}

/// What would go: the message, and the files attached to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    pub message: String,
    /// Each file's name and bytes.
    pub attachments: Vec<(&'static str, Vec<u8>)>,
}

impl Bundle {
    /// Writes the attachments into `dir` (made if it isn't there), and with `message` the message
    /// as `MESSAGE_FILE`, first. Returns the files written.
    pub fn write(&self, dir: &Path, message: bool) -> io::Result<Vec<PathBuf>> {
        fs::create_dir_all(dir)?;
        let message = message.then_some((MESSAGE_FILE, self.message.as_bytes()));
        let files = message
            .into_iter()
            .chain(self.attachments.iter().map(|(name, bytes)| (*name, bytes.as_slice())));
        let mut written = Vec::new();
        for (name, bytes) in files {
            let path = dir.join(name);
            fs::write(&path, bytes)?;
            written.push(path);
        }
        Ok(written)
    }
}

/// pile's own log: what it writes to stderr (a problem it ran into, a panic's message).
pub fn log_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(Path::new(&home).join("Library/Logs/pile/pile.log"))
}

/// The log before the one in use, beside it.
pub const OLD_LOG: &str = "pile.old.log";

/// How big the log grows before the next launch starts a new one (the old one kept as
/// `OLD_LOG`).
const LOG_LIMIT: u64 = 1 << 20;

/// Sends what pile writes to stderr to `log_path` from now on, when no terminal shows it (the
/// app started from Finder or the Dock, whose stderr goes nowhere), after a line saying pile
/// started. A log over `LOG_LIMIT` becomes `OLD_LOG` first. Once, at launch.
pub fn keep_log() {
    use std::io::{IsTerminal, Write};
    use std::os::fd::AsRawFd;
    if std::io::stderr().is_terminal() {
        return;
    }
    let Some(path) = log_path() else {
        return;
    };
    if let Some(dir) = path.parent()
        && fs::create_dir_all(dir).is_err()
    {
        return;
    }
    if fs::metadata(&path).is_ok_and(|m| m.len() > LOG_LIMIT) {
        let _ = fs::rename(&path, path.with_file_name(OLD_LOG));
    }
    let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let _ = writeln!(
        file,
        "--- pile {} started {} ---",
        env!("CARGO_PKG_VERSION"),
        jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ")
    );
    unsafe extern "C" {
        fn dup2(from: i32, to: i32) -> i32;
    }
    // SAFETY: both descriptors are open; stderr now writes to the file, which stays open as
    // descriptor 2 after `file` closes its own.
    unsafe { dup2(file.as_raw_fd(), 2) };
}

/// Opens Send Feedback on the Mac, or brings it forward if it's open. Its screenshot is of the
/// window in front now.
pub fn open(cx: &mut App) {
    if let Some((window, _)) = window(cx)
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    open_with(sources(), platform::camera(), cx);
}

/// Opens Send Feedback's window reading `sources`, its screenshot from `camera`.
pub fn open_with(sources: Sources, camera: Option<Camera>, cx: &mut App) {
    let pile = windows::pile(cx);
    let options = windows::window_options("Send Feedback", 560., 720., cx);
    match gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| Feedback::new(pile, sources, camera, window, cx))
    }) {
        Ok((window, view)) => {
            cx.subscribe(&view, move |_, _: &FeedbackEvent, cx| {
                cx.defer(move |cx| {
                    window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                });
            })
            .detach();
            cx.set_global(FeedbackWindow(window, view.downgrade()));
        }
        Err(error) => eprintln!("pile: couldn't open Send Feedback: {error}"),
    }
}

struct FeedbackWindow(AnyWindowHandle, WeakEntity<Feedback>);
impl gpui_kit::Global for FeedbackWindow {}

/// The Send Feedback window on the Mac and its view, while it's open.
pub fn window(cx: &App) -> Option<(AnyWindowHandle, Entity<Feedback>)> {
    let open = cx.try_global::<FeedbackWindow>()?;
    let view = open.1.upgrade()?;
    cx.windows().contains(&open.0).then_some((open.0, view))
}

/// The screenshot, once asked for.
enum Shot {
    None,
    /// The PNG that's attached, and what's shown of it, once it's decoded.
    Taken {
        png: Arc<Vec<u8>>,
        shown: Option<Arc<RenderImage>>,
    },
    Failed,
}

/// What's ticked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Includes {
    pub screenshot: bool,
    pub diagnostics: bool,
    pub names: bool,
}

pub struct Feedback {
    pile: PileDir,
    sources: Sources,
    focus: FocusHandle,
    scroll: ScrollHandle,
    message: Entity<TextareaState>,
    camera: Option<Camera>,
    includes: Includes,
    shot: Shot,
    gathered: Option<Arc<Gathered>>,
    gathering: Option<Task<()>>,
    /// The diagnostics as they'd go, with names or without as ticked.
    text: Option<SharedString>,
    /// What happened to the last Send or Save: (what, whether it's a problem).
    note: Option<(SharedString, bool)>,
    _message_changes: Subscription,
}

impl EventEmitter<FeedbackEvent> for Feedback {}

impl Focusable for Feedback {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

const INTRO: &str = "What went wrong, or what would make pile better? It goes to Sahil as an email \
     from your own mail, and only when you send it there.";
const INTRO_PHONE: &str = "What went wrong, or what would make pile better? It goes to Sahil \
     from your own mail or messages, and only when you send it there.";
const PLACEHOLDER: &str = "What happened, and what did you expect?";
const SCREENSHOT: &str = "Screenshot of the window";
const SCREENSHOT_UNDER: &str =
    "It shows what's on screen, words too. View → Private Mode hides them first.";
const SCREENSHOT_FAILED: &str = "pile couldn't take a picture of the window.";
const DIAGNOSTICS: &str = "Include diagnostics";
const DIAGNOSTICS_UNDER: &str = "pile's version, this device, problems pile noted and the end of \
     its log, all shown below first. Never what you wrote.";
const NAMES: &str = "Include note names";
const NAMES_UNDER: &str = "Off, names of notes show as ‹a note›.";
const READING: &str = "Reading…";
const WRITE_FIRST: &str = "Write something first.";

impl Feedback {
    pub fn new(
        pile: PileDir,
        sources: Sources,
        camera: Option<Camera>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(5, 14)
                .placeholder(PLACEHOLDER)
        });
        let _message_changes = cx.subscribe(&message, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.note = None;
                cx.notify();
            }
        });
        message.update(cx, |message, cx| message.focus(window, cx));
        Self {
            pile,
            sources,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            message,
            camera,
            includes: Includes { screenshot: false, diagnostics: false, names: false },
            shot: Shot::None,
            gathered: None,
            gathering: None,
            text: None,
            note: None,
            _message_changes,
        }
    }

    /// What's ticked: nothing, until the writer ticks it.
    pub fn includes(&self) -> Includes {
        self.includes
    }

    /// The box to write in.
    pub fn message(&self) -> &Entity<TextareaState> {
        &self.message
    }

    /// The diagnostics shown under their tick, as they'd go: None while unticked or being read.
    pub fn diagnostics_shown(&self) -> Option<&str> {
        self.includes.diagnostics.then_some(self.text.as_deref()).flatten()
    }

    /// The screenshot shown, as the PNG that would go: None while unticked or if none was taken.
    pub fn screenshot_shown(&self) -> Option<&[u8]> {
        match (&self.shot, self.includes.screenshot) {
            (Shot::Taken { png, .. }, true) => Some(png.as_slice()),
            _ => None,
        }
    }

    /// What Send would hand over: the message and what's ticked, as shown. None while the
    /// diagnostics are being read.
    pub fn bundle(&self, cx: &App) -> Option<Bundle> {
        let mut attachments = Vec::new();
        if self.includes.diagnostics {
            attachments.push((DIAGNOSTICS_FILE, self.diagnostics_shown()?.as_bytes().to_vec()));
        }
        if let Some(png) = self.screenshot_shown() {
            attachments.push((SCREENSHOT_FILE, png.to_vec()));
        }
        Some(Bundle { message: self.message.read(cx).value().to_string(), attachments })
    }

    pub fn set_screenshot(&mut self, on: bool, cx: &mut Context<Self>) {
        self.includes.screenshot = on;
        self.shot = Shot::None;
        // Taken each time it's ticked, so a window changed since (Private Mode turned on) is
        // what's sent.
        if on {
            self.take_shot(cx);
        }
        self.note = None;
        cx.notify();
    }

    pub fn set_diagnostics(&mut self, on: bool, cx: &mut Context<Self>) {
        self.includes.diagnostics = on;
        if on && self.gathered.is_none() && self.gathering.is_none() {
            self.gather(cx);
        }
        self.note = None;
        cx.notify();
    }

    pub fn set_names(&mut self, on: bool, cx: &mut Context<Self>) {
        self.includes.names = on;
        self.text = self.gathered.as_ref().map(|g| g.text(on).into());
        self.note = None;
        cx.notify();
    }

    fn take_shot(&mut self, cx: &mut Context<Self>) {
        let Some(png) = self.camera.as_ref().and_then(|camera| camera()) else {
            self.shot = Shot::Failed;
            return;
        };
        let png = Arc::new(png);
        self.shot = Shot::Taken { png: png.clone(), shown: None };
        let decoding = png.clone();
        let decoded = cx.background_spawn(async move { thumbnail(&decoding) });
        cx.spawn(async move |this, cx| {
            let Some(shown) = decoded.await else {
                return;
            };
            this.update(cx, |this, cx| {
                if let Shot::Taken { png: taken, shown: slot } = &mut this.shot
                    && Arc::ptr_eq(taken, &png)
                {
                    *slot = Some(shown);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn gather(&mut self, cx: &mut Context<Self>) {
        let root = self.pile.root().to_path_buf();
        let sources = self.sources.clone();
        let gathered =
            cx.background_spawn(async move { diagnostics::gather(&root, &sources, SystemTime::now()) });
        self.gathering = Some(cx.spawn(async move |this, cx| {
            let gathered = gathered.await;
            this.update(cx, |this, cx| {
                this.text = Some(gathered.text(this.includes.names).into());
                this.gathered = Some(Arc::new(gathered));
                this.gathering = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Whether Send and Save can go: something written, the diagnostics read if ticked.
    fn ready(&self, cx: &App) -> bool {
        let read = !self.includes.diagnostics || self.text.is_some();
        read && !self.message.read(cx).value().trim().is_empty()
    }

    /// A new email to Sahil in the mail app (the share sheet on the phone), the files attached.
    /// On the Mac, without a mail app that takes it, Save to Downloads instead.
    fn send(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            self.note = Some((WRITE_FIRST.into(), false));
            cx.notify();
            return;
        }
        let Some(bundle) = self.bundle(cx) else {
            return;
        };
        // Last time's files go: the mail app has taken its copy by now.
        let place = std::env::temp_dir().join("pile-feedback");
        let _ = fs::remove_dir_all(&place);
        let composed = bundle
            .write(&place.join(stamp()), false)
            .map_err(|e| e.to_string())
            .and_then(|files| platform::compose(&bundle.message, &files));
        if touch::enabled(cx) {
            cx.write_to_clipboard(ClipboardItem::new_string(ADDRESS.into()));
            self.note = Some(match composed {
                Ok(()) => (format!("Sahil's address, {ADDRESS}, is copied: paste it into To.").into(), false),
                Err(e) => (format!("The share sheet didn't open: {e}.").into(), true),
            });
        } else {
            match composed {
                Ok(()) => {
                    self.note = Some((
                        "It's in a new email to Sahil in your mail app. Nothing has gone yet: send it from there."
                            .into(),
                        false,
                    ))
                }
                Err(_) => self.save_to_downloads(true, cx),
            }
        }
        cx.notify();
    }

    /// Writes the message and what's attached into a new folder in `downloads`, named for now.
    /// Returns the folder.
    pub fn save_to(&self, downloads: &Path, cx: &App) -> io::Result<PathBuf> {
        let bundle = self
            .bundle(cx)
            .ok_or_else(|| io::Error::other("the diagnostics are still being read"))?;
        let name = format!("pile feedback {}", jiff::Zoned::now().strftime("%Y-%m-%d %H.%M"));
        let mut dir = downloads.join(&name);
        let mut n = 2;
        while dir.exists() {
            dir = downloads.join(format!("{name} ({n})"));
            n += 1;
        }
        bundle.write(&dir, true)?;
        Ok(dir)
    }

    /// Save to Downloads: the files in a folder there, shown in Finder, and Sahil's address
    /// copied. `instead`: Send couldn't make an email.
    fn save_to_downloads(&mut self, instead: bool, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            self.note = Some((WRITE_FIRST.into(), false));
            cx.notify();
            return;
        }
        let saved = platform::downloads()
            .ok_or_else(|| io::Error::other("there's no Downloads folder"))
            .and_then(|downloads| self.save_to(&downloads, cx));
        self.note = Some(match saved {
            Ok(dir) => {
                cx.write_to_clipboard(ClipboardItem::new_string(ADDRESS.into()));
                cx.reveal_path(&dir);
                let name = dir.file_name().unwrap_or_default().to_string_lossy();
                let lead = if instead { "Your mail app didn't take it, so it's saved" } else { "Saved" };
                (
                    format!(
                        "{lead} in Downloads as “{name}”. Sahil's address, {ADDRESS}, is copied: \
                         email him those files."
                    )
                    .into(),
                    false,
                )
            }
            Err(e) => (format!("Couldn't save it in Downloads: {e}.").into(), true),
        });
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(FeedbackEvent::Close);
    }
}

/// The screenshot at a size to show (at most 1,040 pixels wide: the window's column at 2x),
/// as GPUI paints it.
fn thumbnail(png: &[u8]) -> Option<Arc<RenderImage>> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    let image = if image.width() > 1040 {
        image.resize(1040, u32::MAX, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut rgba = image.to_rgba8();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(rgba)])))
}

/// Now, for a folder's name.
fn stamp() -> String {
    jiff::Timestamp::now().strftime("%Y%m%dT%H%M%SZ").to_string()
}

impl Render for Feedback {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let phone = touch::enabled(cx);
        let includes = self.includes;
        let ready = self.ready(cx);

        let focused = self.message.focus_handle(cx).is_focused(window);
        let message = div()
            .px(px(10.))
            .py(px(8.))
            .rounded_md()
            .border_1()
            .border_color(if focused { p.accent.opacity(0.8) } else { p.faint.opacity(0.7) })
            .bg(p.paper)
            .child(Textarea::new(&self.message));

        let tick = |id: &'static str, label: &'static str, under: SharedString, on: bool, color: Hsla| {
            row_item(&style, label, Some((under, color)), Some(toggle(on, &style).into_any_element()))
                .id(id)
                .cursor_pointer()
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.camera.is_some() {
            let failed = includes.screenshot && matches!(self.shot, Shot::Failed);
            rows.push(
                tick(
                    "feedback-screenshot",
                    SCREENSHOT,
                    if failed { SCREENSHOT_FAILED } else { SCREENSHOT_UNDER }.into(),
                    includes.screenshot,
                    if failed { p.danger } else { p.muted },
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let on = !this.includes.screenshot;
                    this.set_screenshot(on, cx)
                }))
                .into_any_element(),
            );
            if let (true, Shot::Taken { shown, .. }) = (includes.screenshot, &self.shot) {
                rows.push(
                    div()
                        .px(px(14.))
                        .py(px(10.))
                        .flex()
                        .justify_center()
                        .children(shown.clone().map(|shown| {
                            img(shown)
                                .max_w_full()
                                .max_h(px(180.))
                                .object_fit(ObjectFit::ScaleDown)
                                .rounded_sm()
                                .border_1()
                                .border_color(p.faint.opacity(0.6))
                        }))
                        .into_any_element(),
                );
            }
        }
        rows.push(
            tick("feedback-diagnostics", DIAGNOSTICS, DIAGNOSTICS_UNDER.into(), includes.diagnostics, p.muted)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let on = !this.includes.diagnostics;
                    this.set_diagnostics(on, cx)
                }))
                .into_any_element(),
        );
        if includes.diagnostics {
            rows.push(
                tick("feedback-names", NAMES, NAMES_UNDER.into(), includes.names, p.muted)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        let on = !this.includes.names;
                        this.set_names(on, cx)
                    }))
                    .into_any_element(),
            );
        }

        let preview = includes.diagnostics.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(overline(&style, "What's attached: diagnostics.txt"))
                .child(
                    div()
                        .id("feedback-preview")
                        .max_h(px(if phone { 320. } else { 280. }))
                        .overflow_y_scroll()
                        .px(px(12.))
                        .py(px(10.))
                        .rounded_md()
                        .border_1()
                        .border_color(p.faint.opacity(0.5))
                        .bg(p.faint.opacity(0.07))
                        .text_size(fine(&style))
                        .line_height(gpui_kit::relative(1.4))
                        .text_color(if self.text.is_some() { p.ink } else { p.muted })
                        .child(self.text.clone().unwrap_or(READING.into())),
                )
        });

        let send = primary("feedback-send", if phone { "Share…" } else { "Write Email…" }, &style)
            .when(!ready, |b| b.opacity(0.5))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send(cx)));
        let save = (!phone).then(|| {
            secondary("feedback-save", "Save to Downloads", &style)
                .when(!ready, |b| b.opacity(0.5))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.save_to_downloads(false, cx)))
        });
        let note = self.note.clone().map(|(text, problem)| {
            fact(&style, text, if problem { p.danger } else { p.ink })
        });

        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .px(style.space.chrome * 2.)
            .h(px(52.))
            .border_b_1()
            .border_color(p.faint.opacity(0.6))
            .child(
                div()
                    .text_size(style.type_.ui_size)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Send Feedback"),
            )
            .child(
                text_button("feedback-done", "Done", p.accent, &style)
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close(cx))),
            );

        div()
            .id("feedback")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(p.paper)
            .text_color(p.ink)
            .font_family(style.type_.body_family.clone())
            .text_size(style.type_.ui_size)
            .line_height(gpui_kit::relative(1.45))
            .on_action(cx.listener(|this, _: &CloseFeedback, _, cx| this.close(cx)))
            .on_action(cx.listener(|this, _: &crate::CloseWindow, _, cx| this.close(cx)))
            .when(!phone, |d| {
                d.child(windows::titlebar(&style, "Send Feedback", None::<gpui_kit::Div>))
            })
            .when(phone, |d| d.child(header))
            .child(
                div()
                    .id("feedback-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(16.))
                            .px(style.space.chrome * 2.)
                            .pt(px(if phone { 20. } else { 12. }))
                            .pb(px(if phone { 120. } else { 40. }))
                            .max_w(px(620.))
                            .child(div().text_color(p.muted).child(if phone { INTRO_PHONE } else { INTRO }))
                            .child(message)
                            .child(group(&style, rows))
                            .children(preview)
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(16.))
                                    .child(send)
                                    .children(save),
                            )
                            .children(note),
                    ),
            )
    }
}
