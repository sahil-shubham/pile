//! A window: one document in one editor, saved through the edit log. The main window is rooted at
//! the pile and opens on today's page; other windows are rooted at a folder (`crate::windows`).
//! Each window keeps its own back/forward history and remembers the caret in every document it
//! showed. A thread's card holds a second, embedded `Pad` with the thread note in it (`thread`).
//!
//! There is no save command. Every editor change is batched for up to 100 ms and handed to the
//! page's writer thread, which appends it to the log (write-ahead); the file follows 300 ms after
//! typing pauses, and on blur, day change, window close and quit. The log is fully synced at least
//! every 2 s while typing. The UI thread never waits on the disk, except to finish writing a
//! document it's leaving (switching documents, the day changing, quitting). Saving is silent; a
//! failed save is shown until it's resolved. When you stop, the caret's line says when it last
//! changed and what changed it, from the edit log.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths, FocusHandle, Focusable,
    IntoElement, MouseButton, Pixels, Render, RenderImage, SharedString, Subscription, TextAlign,
    TextRun, Window, WindowBounds, canvas, div, font, point, px, relative,
};
use jiff::civil::Date;
use jiff::{Timestamp, Zoned};
use pile_core::ages::{Ages, Change};
use pile_core::doc::AgesJob;
use pile_core::pile::day_of;
use pile_core::time::now;
use pile_core::writer::{Event, TakeIn, Writer};
use pile_core::{Doc, Opened, PileDir, Src};
use pile_editor::{Autoscroll, CaretShape, EditorEvent, MarkdownEditor, ViewConfig};
use pile_markdown::{
    Assoc, ChangeSet, Config, Edit, HistoryPolicy, Input, Isolate, Origin, Selection, Text,
    TransactionSpec, UserEvent,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;

use crate::highlight::Colour;
use crate::images;
use crate::quick_open::{self, QuickOpen};
use crate::sidebar::{Sidebar, SidebarEvent, View};
use crate::style::{self, Style};
use crate::touch;
use crate::vim::{self, Mode, Vim};
use crate::windows::{self, WindowState};
use crate::{
    AskAbout, CloseWindow, GoBack, GoForward, NextDay, OpenFile, PreviousDay, QuickOpenFile,
    SearchText, ShowFiles, ShowOutline, ShowThreads, Today, ToggleSidebar,
};

mod context;
mod gestures;
mod highlights;
mod link_menu;
mod picker;
mod thread;

pub use link_menu::MenuShown;
pub use thread::{PadEvent, ThreadStatus};

const TICK: Duration = Duration::from_millis(100);
const SAVE_AFTER: Duration = Duration::from_millis(300);
const SYNC_EVERY: Duration = Duration::from_secs(2);
/// How long the page is still (no typing, the caret and scroll at rest) before the caret's line
/// shows its age.
const IDLE: Duration = Duration::from_secs(1);
/// `jk` leaves Vim's Insert mode when the `k` follows within this (Vim's default `timeoutlen`).
const JK_WITHIN: Duration = Duration::from_millis(1000);
/// Files larger than this open read-only, without styling.
const LARGE: u64 = 10 * 1024 * 1024;
/// How often the main window checks the wall clock for a new day. A check rather than a timer set
/// for midnight: timers count only the time the Mac is awake (`crate::backup`).
const DAY_CHECK_EVERY: Duration = Duration::from_secs(60);
/// How long typing has paused before a new day moves the page on, so a sentence written across
/// midnight stays on one page.
const NEW_DAY_AFTER: Duration = Duration::from_secs(60);
/// Why a thread note can't open as a page while its card's answer streams in (its card holds it).
const STILL_ANSWERING: &str =
    "Its answer is still coming in, in its card: open it once the answer is in";
/// How long a notice that something was done stays up (`Lasts::Briefly`).
const BRIEF: Duration = Duration::from_secs(4);
/// Typing takes a notice away only once it has been up this long, so the edit a notice reports
/// (a restore, a pasted image), whose change arrives just after it, doesn't take it away again.
const HUSH_AFTER: Duration = Duration::from_millis(500);

/// How long a notice stays up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lasts {
    /// Something done (a thread deleted, the page restored): gone after `BRIEF`, or once you type.
    Briefly,
    /// Something that didn't work: up until you type.
    UntilTyping,
    /// About the page shown (writing recovered, opened read-only): as long as it's shown.
    WithPage,
}

/// The one-line notice under the title bar.
struct Notice {
    text: SharedString,
    lasts: Lasts,
    /// When it went up, on the executor's clock.
    at: Instant,
    /// Counts notices, so a `Briefly` one's timer takes away only that one.
    id: u64,
}

/// What a window shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Shown {
    /// A day page of the pile.
    Day(Date),
    /// Any file, by absolute path.
    File(PathBuf),
}

/// Which parts of a window are drawn at its current width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub sidebar: bool,
}

/// The image under the caret's line: what its line refers to, and how far showing it got.
struct ImagePreview {
    /// The caret's line it was made for, and where in it the image shown is written, to tell
    /// when either changes.
    line: String,
    at: usize,
    target: images::Target,
    state: PreviewState,
}

enum PreviewState {
    /// Being read and decoded off the UI thread.
    Loading,
    Shown(images::Decoded),
    /// A line of text instead: not found, on the web, or not an image pile can decode.
    Note(SharedString),
}

/// How old the list of image names may be before a missing image lists them again.
const NAMES_FRESH: Duration = Duration::from_secs(10);

/// The page's ages, or the edits to apply to them once they've been read.
enum AgesState {
    Loading {
        /// Which load this is (`Pad::age_loads`).
        load: u64,
        edits: Vec<(Range<usize>, usize, Option<Change>)>,
    },
    Ready(Ages),
}

impl AgesState {
    fn replace(&mut self, range: Range<usize>, inserted: usize, change: Option<Change>) {
        match self {
            AgesState::Loading { edits, .. } => edits.push((range, inserted, change)),
            AgesState::Ready(ages) => ages.replace(range, inserted, change),
        }
    }
}

/// The writing column in the page: its text width, the editor box that holds it (as wide: the
/// editor keeps no margins of its own), and the margin left of that box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub text: Pixels,
    pub margin: Pixels,
    pub editor: Pixels,
}

/// Shown instead of the editor for a file pile can't edit as text.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub path: PathBuf,
    pub size: u64,
}

/// Changes not yet sent to the writer: one source, from `t0`, composed into one change.
struct Batch {
    t0: Zoned,
    src: Src,
    changes: ChangeSet,
}

/// Where the page stands relative to the disk.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveState {
    /// Nothing written yet (a day page before its first keystroke).
    Empty,
    /// Typing is on its way to the file.
    Pending,
    /// The file matches what's on screen.
    Saved,
    /// The last attempt failed; retried on the next change.
    Failed(SharedString),
}

/// A take-in of your other devices' writing the writer is working out (`Pad::take_in_elsewhere`).
struct TakingIn {
    take_in: TakeIn,
    /// Updates sent when it was asked for: its changes fit the text as it was then.
    sent: u64,
}

/// The UI side of saving: *when* to record, save and sync (on the UI's clock). The writer thread
/// does the I/O, so typing never waits on the disk.
pub struct Pad {
    pile: PileDir,
    /// The window's folder: the pile for the main window.
    root: PathBuf,
    /// `None`: a folder window before a file is chosen.
    shown: Option<Shown>,
    /// Showing today's page, so a new day moves to the new page.
    follows_today: bool,
    back: Vec<Shown>,
    forward: Vec<Shown>,
    /// The selection in each document this window has shown.
    carets: HashMap<Shown, Range<usize>>,
    card: Option<Card>,
    sidebar: Option<Entity<Sidebar>>,
    sidebar_open: bool,
    quick_open: Option<Entity<QuickOpen>>,
    /// Settings, as a sheet over the page (touch mode; the Mac opens it in its own window).
    settings: Option<Entity<crate::settings_page::SettingsPage>>,
    /// A finger on the page in touch mode, the panel sliding, the page settling after a pull.
    gestures: gestures::Gestures,
    bounds: Option<[f32; 4]>,
    /// Holds keyboard focus when there's no document to type in.
    focus: FocusHandle,
    _overlays: Vec<Subscription>,
    /// `None` when the page couldn't be opened; the editor is then read-only.
    writer: Option<Writer>,
    editor: Entity<MarkdownEditor>,
    notice: Option<Notice>,
    /// Notices said so far (`Notice::id`).
    notices: u64,
    /// Where the page's history keeps writing that the notice said was set aside on opening
    /// (`Opened::Conflict`); its history (⌘⇧H) opens on that moment.
    kept: Option<u64>,
    save_state: SaveState,
    /// When each byte of the file last changed (`AgesState::Loading` while the history is read
    /// off the UI thread).
    ages: AgesState,
    /// Counts ages loads, so a load for an earlier document is dropped when it lands.
    age_loads: u64,
    /// Bumped by anything that moves on the page; the page is idle once it stops for `IDLE`.
    stirs: u64,
    idle: bool,
    /// The selection and scroll as last seen, to tell the editor moving from it merely redrawing
    /// (no scroll before the page's first frame: being laid out isn't moving).
    at_rest: ((usize, usize), Option<f32>),
    batch: Option<Batch>,
    /// The editor's version as of the last change taken in (`EditorEvent::Changed`): a change
    /// not yet taken in means the text is ahead of what's recorded.
    seen: u64,
    /// The text's length as of the last change taken in: a change made to a text of any other
    /// length is from a document since replaced (`load`).
    taken_len: usize,
    /// A batch failed to fit the page: the next one sends the whole text (`Writer::replace`).
    resend: bool,
    /// Vim's Insert session is holding the editor's undo group open.
    held: bool,
    /// Updates sent to the writer, and how many of them the last save request covered.
    sent: u64,
    save_requested: u64,
    last_change: Instant,
    last_sync: Instant,
    unsynced: bool,
    ticking: bool,
    /// Results from the writer, taken in on the tick.
    disk_events: Option<mpsc::Receiver<Event>>,
    /// A save was requested and its result hasn't come back yet.
    awaiting: bool,
    /// Your other devices' writing on its way in (`take_in_elsewhere`).
    taking_in: Option<TakingIn>,
    /// Take in again once the one on its way is done, or once typing pauses after one was
    /// called off.
    take_in_again: bool,
    /// The loop that lands take-ins is running.
    take_in_polling: bool,
    paint_probe: Rc<RefCell<PaintProbe>>,
    /// A thread's card: this page holds no document of its own window, only a thread note.
    embedded: bool,
    /// The thread, when the note shown is a thread note (`thread`).
    thread: Option<thread::NoteThread>,
    /// The card under a line of the page, with a thread note in it.
    thread_card: Option<thread::ThreadCard>,
    /// The threads about the page shown: where each sits, as the page is edited.
    page_threads: thread::PageThreads,
    /// Cards closed while their answer comes in, let go once it's in.
    background: Vec<Entity<Pad>>,
    /// Vim keys in the page, when they're on (`crate::VimKeys`).
    vim: Option<Vim>,
    /// When `j` was last typed in Insert mode and where the caret went, for `jk` to leave it.
    jk: Option<(Instant, usize)>,
    /// The image the caret's line refers to, shown under the line (`images`).
    preview: Option<ImagePreview>,
    /// The `[[` list and what following links needs (`link_menu`).
    links: link_menu::Links,
    /// The right-click menu, while it's open (`context`).
    context_menu: Option<crate::context_menu::Menu>,
    /// Image files under the window's folder by name, for references whose path no longer leads
    /// anywhere: listed off the UI thread when one first needs it, again if one is missing and the
    /// list is older than `NAMES_FRESH`.
    image_names: Option<(images::Names, Instant)>,
    listing_images: bool,
    /// The paper and ink last handed to the editor (`sync_caret`).
    page_colours: (gpui_kit::Hsla, gpui_kit::Hsla),
    _subscriptions: Vec<Subscription>,
}

impl Pad {
    /// The main window's view: the pile, on today's page.
    pub fn today(pile: PileDir, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = pile.root().to_path_buf();
        Self::new(pile, root, Some(Shown::Day(day_of(&now()))), window, cx)
    }

    pub fn new(
        pile: PileDir,
        root: PathBuf,
        shown: Option<Shown>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_in(pile, root, shown, false, window, cx)
    }

    /// A card's page: the thread note at `path`, inside another page of the same window.
    pub fn embedded(
        pile: PileDir,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let root = pile.root().to_path_buf();
        Self::new_in(pile, root, Some(Shown::File(path)), true, window, cx)
    }

    fn new_in(
        pile: PileDir,
        root: PathBuf,
        shown: Option<Shown>,
        embedded: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let style = Style::get(cx).clone();
        let mode = crate::view_mode(cx);
        let transform = crate::private::transform(cx);
        let editor = cx.new(|cx| {
            let config = page_config(false, true, cx);
            let mut editor =
                MarkdownEditor::new(Text::new(), config, style.markdown_editor(mode), window, cx);
            editor.set_view_config(view_config(embedded, &style), cx);
            editor.set_display_transform(transform, cx);
            editor
        });
        pile_core::perf::mark("editor");
        let mut subscriptions = vec![
            cx.subscribe_in(
                &editor,
                window,
                |this, _, event: &EditorEvent, window, cx| match event {
                    EditorEvent::Changed {
                        changes,
                        origin,
                        version,
                    } => {
                        this.changed(changes, *origin, *version, cx);
                        // Text from elsewhere isn't typing: it opens no `[[` list, and takes no
                        // notice away.
                        if !origin.remote {
                            this.hush(cx);
                            this.update_link_menu(true, window, cx);
                        }
                    }
                    EditorEvent::Blurred => this.flush_and_save(cx),
                    // A right-click opens pile's menu where it landed (`context`). A card's page
                    // has none.
                    EditorEvent::SecondaryClick { position, .. } => {
                        this.open_context_menu(*position, cx)
                    }
                    // ⌘-click follows a link, ⌘⇧-click into a new window.
                    EditorEvent::LinkClicked {
                        pos, new_window, ..
                    } => {
                        if this.thread_card().is_some() {
                            this.close_card(window, cx);
                        }
                        this.follow_link_at(*pos, *new_window, window, cx);
                    }
                    EditorEvent::ParserFault(fault) => this.record_fault(fault, cx),
                    EditorEvent::SelectionChanged
                    | EditorEvent::Scrolled
                    | EditorEvent::Focused => {}
                },
            ),
            // Anything that moves on the page (typing, the caret, scrolling) hides the line's age
            // until it's still again, and may bring a different image under the caret's line.
            cx.observe_in(&editor, window, |this, editor, window, cx| {
                let editor = editor.read(cx);
                let main = editor.selection().main();
                let now = (
                    (main.anchor(), main.head()),
                    editor.bounds().map(|_| editor.scroll_top()),
                );
                let moved = now.0 != this.at_rest.0
                    || (this.at_rest.1.is_some() && now.1 != this.at_rest.1);
                this.at_rest = now;
                if moved {
                    this.stirred(cx);
                }
                this.update_preview(false, window, cx);
                this.update_link_menu(false, window, cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    if this.follows_today && this.shown != Some(Shown::Day(day_of(&now()))) {
                        this.go_today(window, cx);
                    } else {
                        this.take_in_elsewhere(window, cx);
                    }
                } else {
                    this.close_context_menu(cx);
                    this.flush_and_save(cx);
                }
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                // Focus can't stay in a sidebar that folded away. (In touch mode it's a panel over
                // the page, never beside it.)
                let layout = this.layout(window.viewport_size().width, cx);
                if !layout.sidebar
                    && !touch::enabled(cx)
                    && this
                        .sidebar()
                        .is_some_and(|s| s.focus_handle(cx).contains_focused(window, cx))
                {
                    this.back_to_page(window, cx);
                }
                if let WindowBounds::Windowed(b) = window.window_bounds() {
                    this.bounds = Some([
                        f32::from(b.origin.x),
                        f32::from(b.origin.y),
                        f32::from(b.size.width),
                        f32::from(b.size.height),
                    ]);
                }
            }),
            cx.observe_window_appearance(window, |_, window, cx| {
                style::follow_window(window, cx);
            }),
            // Whatever changes the style (the appearance, the text size), the editor follows.
            cx.observe_global::<Style>(|this, cx| {
                let style = Style::get(cx).clone();
                let embedded = this.embedded;
                this.editor.update(cx, |editor, cx| {
                    editor.set_view_config(view_config(embedded, &style), cx);
                });
                this.sync_caret(cx);
                this.refresh_marks(cx);
                cx.notify();
            }),
            // View → Source Mode: the page as styled source, or back, keeping what's in view.
            cx.observe_global::<crate::SourceMode>(|this, cx| {
                let mode = crate::view_mode(cx);
                let style = this.editor_style(cx);
                this.editor
                    .update(cx, |editor, cx| editor.set_view_mode(mode, style, cx));
                cx.notify();
            }),
            // View → Private Mode: what the page shapes instead of its text.
            cx.observe_global::<gpui_kit::base::input::DisplayTransform>(|this, cx| {
                let transform = crate::private::transform(cx);
                this.editor
                    .update(cx, |editor, cx| editor.set_display_transform(transform, cx));
            }),
            // A backup failing or recovering changes what the title bar says.
            cx.observe_global::<crate::backup::BackupStatus>(|_, cx| cx.notify()),
            cx.observe_global::<crate::VimKeys>(|this, cx| {
                let on = crate::vim_keys(cx);
                if on != this.vim.is_some() {
                    this.vim = on.then(Vim::new);
                    this.hold_history(false, cx);
                    this.sync_caret(cx);
                    cx.notify();
                }
            }),
            cx.on_app_quit(|this, cx| {
                this.remember(cx);
                this.close_doc(cx);
                async {}
            }),
        ];
        let pad = cx.entity();
        // Vim sees every key first, while the page has the caret; what it takes never reaches
        // the editor.
        let handle = window.window_handle();
        let weak = pad.downgrade();
        subscriptions.push(cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() != handle {
                return;
            }
            let Some(pad) = weak.upgrade() else {
                return;
            };
            let taken = pad.update(cx, |pad, cx| {
                pad.context_menu_key(event, window, cx)
                    || pad.link_key(event, window, cx)
                    || pad.fold_key(event, window, cx)
                    || pad.card_key(event, window, cx)
                    || pad.vim_key(event, window, cx)
            });
            if taken {
                cx.stop_propagation();
            }
        }));
        // The window's own page answers for the window; a card's page goes with its card. Its
        // file is let go of at once, free for another window to open.
        if !embedded {
            window.on_window_should_close(cx, move |_, cx| {
                pad.update(cx, |pad, cx| {
                    pad.remember(cx);
                    pad.close_doc(cx);
                    pad.close_cards(cx);
                });
                true
            });
        }

        let at = cx.background_executor().now();
        let mut this = Self {
            pile,
            root,
            shown: None,
            follows_today: false,
            back: Vec::new(),
            forward: Vec::new(),
            carets: HashMap::new(),
            card: None,
            sidebar: None,
            sidebar_open: false,
            quick_open: None,
            settings: None,
            gestures: Default::default(),
            bounds: None,
            focus: cx.focus_handle(),
            _overlays: Vec::new(),
            writer: None,
            editor,
            notice: None,
            notices: 0,
            kept: None,
            save_state: SaveState::Empty,
            ages: AgesState::Ready(Ages::default()),
            age_loads: 0,
            stirs: 0,
            idle: false,
            at_rest: ((0, 0), None),
            batch: None,
            seen: 0,
            taken_len: 0,
            resend: false,
            held: false,
            sent: 0,
            save_requested: 0,
            last_change: at,
            last_sync: at,
            unsynced: false,
            ticking: false,
            disk_events: None,
            awaiting: false,
            taking_in: None,
            take_in_again: false,
            take_in_polling: false,
            paint_probe: Rc::default(),
            page_colours: (style.palette.paper, style.palette.ink),
            embedded,
            thread: None,
            thread_card: None,
            page_threads: Default::default(),
            background: Vec::new(),
            vim: crate::vim_keys(cx).then(Vim::new),
            jk: None,
            preview: None,
            links: Default::default(),
            context_menu: None,
            image_names: None,
            listing_images: false,
            _subscriptions: subscriptions,
        };
        this.load(shown, window, cx);
        this.sync_caret(cx);
        if !embedded && this.is_main() {
            this.watch_the_day(window, cx);
        }
        pile_core::perf::mark("page");
        this
    }

    /// The window's folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// The file on screen (a day page's path even before its first keystroke creates it).
    pub fn path(&self) -> Option<PathBuf> {
        match self.shown.as_ref()? {
            Shown::Day(date) => Some(self.pile.day_page(*date)),
            Shown::File(path) => Some(path.clone()),
        }
    }

    /// The card shown instead of the editor, for a file that isn't text.
    pub fn card(&self) -> Option<&Card> {
        self.card.as_ref()
    }

    pub fn is_main(&self) -> bool {
        self.root == self.pile.root()
    }

    /// What a window on this folder should come back as. A card's page is no window.
    fn remember(&self, cx: &App) {
        if self.embedded {
            return;
        }
        let sidebar =
            self.sidebar_open
                .then(|| match self.sidebar.as_ref().map(|s| s.read(cx).view()) {
                    Some(View::Outline) => "outline".to_owned(),
                    Some(View::Threads) => "threads".to_owned(),
                    _ => "files".to_owned(),
                });
        let last = match &self.shown {
            Some(Shown::File(path)) => Some(path.clone()),
            _ => None,
        };
        let state = WindowState {
            bounds: self.bounds,
            sidebar,
            last,
        };
        windows::remember(&self.pile, &self.root, state);
    }

    /// The page's body: the text after pile's own frontmatter (a pile page's `id` and `created`,
    /// which the editor folds away), or the whole file for any other.
    pub fn body(&self, cx: &App) -> String {
        let text = self.editor.read(cx).text();
        text.slice_to_string(self.body_start(cx)..text.len())
    }

    /// The whole file as the editor holds it, frontmatter and all.
    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    /// Where the body starts in the editor's text (`pile_core::doc::body_start`): pile keeps
    /// carets and thread places as body offsets, so they survive the frontmatter changing.
    fn body_start(&self, cx: &App) -> usize {
        let state = self.editor.read(cx).state();
        match state.page_start() {
            0 => 0,
            front => pile_core::doc::body_start(&state.doc().slice_to_string(0..front)),
        }
    }

    /// Whether the caret is in the page (keyboard focus within the window).
    pub fn editor_focused(&self, window: &Window, cx: &App) -> bool {
        gpui_kit::Focusable::focus_handle(&self.editor, cx).is_focused(window)
    }

    /// Where the page draws the caret position at byte `offset` of the body, in this frame's
    /// layout (`None` before the first layout or when it's off screen).
    pub fn bounds_at(&self, offset: usize, cx: &App) -> Option<gpui_kit::Bounds<Pixels>> {
        let at = offset + self.body_start(cx);
        self.visible_bounds(at, cx)
    }

    /// The caret's rectangle at `at` in the editor's text, when it's laid out and in view.
    fn visible_bounds(&self, at: usize, cx: &App) -> Option<gpui_kit::Bounds<Pixels>> {
        let editor = self.editor.read(cx);
        let view = editor.bounds()?;
        editor
            .bounds_for_offset(at, Assoc::After)
            .filter(|b| in_view(*b, view))
    }

    pub fn save_state(&self) -> &SaveState {
        &self.save_state
    }

    /// The one-line notice shown under the title bar, if any.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|n| n.text.as_ref())
    }

    /// Puts up a notice that stays as `lasts` says.
    pub(crate) fn say(
        &mut self,
        text: impl Into<SharedString>,
        lasts: Lasts,
        cx: &mut Context<Self>,
    ) {
        self.notices += 1;
        let id = self.notices;
        self.notice = Some(Notice {
            text: text.into(),
            lasts,
            at: cx.background_executor().now(),
            id,
        });
        if lasts == Lasts::Briefly {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BRIEF).await;
                let _ = this.update(cx, |pad, cx| {
                    if pad.notice.as_ref().is_some_and(|n| n.id == id) {
                        pad.notice = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Typing takes away a notice that isn't about the page itself.
    fn hush(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.notice.as_ref().is_some_and(|n| {
            n.lasts != Lasts::WithPage && now.duration_since(n.at) >= HUSH_AFTER
        }) {
            self.notice = None;
            cx.notify();
        }
    }

    /// The caret's byte offset in the body.
    pub fn caret(&self, cx: &App) -> usize {
        let head = self.editor.read(cx).selection().main().head();
        head.saturating_sub(self.body_start(cx))
    }

    /// The selection in the body, as byte offsets `start..end` (empty at the caret).
    pub fn selection(&self, cx: &App) -> Range<usize> {
        let main = self.editor.read(cx).selection().main();
        let start = self.body_start(cx);
        main.from().saturating_sub(start)..main.to().saturating_sub(start)
    }

    /// The selection as the window remembers it for the page: anchor..head in the body (a
    /// backward selection's start is after its end).
    pub(super) fn body_caret(&self, cx: &App) -> Range<usize> {
        let main = self.editor.read(cx).selection().main();
        let start = self.body_start(cx);
        main.anchor().saturating_sub(start)..main.head().saturating_sub(start)
    }

    /// Puts the page's selection on bytes `range` of the body, as a click or a drag would.
    pub fn set_selection(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let start = self.body_start(cx);
        let selection = Selection::range(range.start + start, range.end + start);
        self.select(selection, true, cx);
    }

    /// Puts the editor's selection on `selection` (of its text), clamped to the text.
    fn select(&mut self, selection: Selection, scroll: bool, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        let clamp = |at: usize| text.floor_char_boundary(at.min(text.len()));
        let ranges = selection
            .ranges()
            .iter()
            .map(|r| pile_markdown::SelRange::range(clamp(r.anchor()), clamp(r.head())));
        let selection = Selection::new(ranges.collect::<Vec<_>>(), selection.main_index());
        self.editor
            .update(cx, |editor, cx| editor.set_selection(selection, scroll, cx));
    }

    /// Puts the keyboard focus in the page.
    pub fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.focus_handle(cx).focus(window, cx);
    }

    /// The page's box on screen, from the latest frame.
    pub fn view_bounds(&self, cx: &App) -> gpui_kit::Bounds<Pixels> {
        self.editor.read(cx).bounds().unwrap_or_default()
    }

    /// Where the caret is drawn in the latest frame (`None` before the first layout or when it's
    /// off screen).
    pub fn caret_bounds(&self, cx: &App) -> Option<gpui_kit::Bounds<Pixels>> {
        let head = self.editor.read(cx).selection().main().head();
        self.visible_bounds(head, cx)
    }

    /// How far the page is scrolled down from its top.
    pub fn scroll_top(&self, cx: &App) -> Pixels {
        px(self.editor.read(cx).scroll_top())
    }

    /// The height of a row of the page's body text (`None` before the first layout).
    pub fn row_height(&self, cx: &App) -> Option<Pixels> {
        let editor = self.editor.read(cx);
        editor.bounds()?;
        Some(row_height(editor.style()))
    }

    /// Whether the page takes no typing: nothing to save it to (a file over 10 MB, one that
    /// couldn't be opened, no page shown).
    pub fn read_only(&self) -> bool {
        self.writer.is_none()
    }

    /// Whether the page is styled as Markdown (not a file over 10 MB or one that isn't Markdown).
    pub fn styled(&self, cx: &App) -> bool {
        self.editor.read(cx).state().config().parse
    }

    /// What the page shows in place of the text at byte `offset` of the body, as it's shaped: the
    /// line holding it with markers hidden, or made up in private mode. `None` when it isn't laid
    /// out.
    pub fn shown_text(&self, offset: usize, cx: &App) -> Option<String> {
        let at = offset + self.body_start(cx);
        self.editor.read(cx).shown_text(at)
    }

    /// Whether pile's own frontmatter is open above the page (the caret went up into it,
    /// PLAN-editor D26); `false` while it's folded away, or when the page has none.
    pub fn frontmatter_open(&self, cx: &App) -> bool {
        let state = self.editor.read(cx).state();
        state.own_frontmatter().is_some() && state.fold().is_none()
    }

    /// The paper and ink the page's text is drawn with.
    pub fn page_colours(&self) -> (gpui_kit::Hsla, gpui_kit::Hsla) {
        self.page_colours
    }

    /// Takes `text` as the platform's input method hands it over: still composing (`commit`
    /// false, shown as marked text) or committed, either replacing the marked text or at the
    /// selection.
    pub fn input_method(
        &mut self,
        text: &str,
        commit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::EntityInputHandler as _;
        self.editor.update(cx, |editor, cx| {
            if commit {
                editor.replace_text_in_range(None, text, window, cx);
            } else {
                editor.replace_and_mark_text_in_range(None, text, None, window, cx);
            }
        });
    }

    /// Blocks until everything sent to the disk so far is done and takes in its results. Tests and
    /// benches use this to observe the end of a flow; the app itself never waits. A take-in on its
    /// way is called off, and asked for again.
    pub fn wait_for_disk(&mut self, cx: &mut Context<Self>) {
        if let Some(writer) = &self.writer {
            writer.settle();
        }
        self.take_disk_events(cx);
    }

    /// Shows `shown` in this window: what's on screen goes on the back list.
    pub fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        self.show_at(shown, None, window, cx);
    }

    /// Shows `shown` with the caret on `line` (1-based) if given. A file another window shows
    /// gets that window brought forward instead (`make_way`).
    pub fn show_at(
        &mut self,
        shown: Shown,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown.as_ref() == Some(&shown) {
            self.focus_page(window, cx);
        } else {
            if !self.make_way(&shown, line, cx) {
                return;
            }
            if let Some(current) = self.shown.clone() {
                self.back.push(current);
            }
            self.forward.clear();
            self.load(Some(shown), window, cx);
        }
        if let Some(line) = line {
            self.go_to_line(line, window, cx);
        }
    }

    /// A file is shown in one window at a time, so it has one writer: when another window shows
    /// `shown`, that window comes forward (at `line`); a thread note a card is still answering
    /// into stays there, with a notice. Otherwise a card holding it lets go of it. Says whether
    /// `shown` can load here.
    fn make_way(&mut self, shown: &Shown, line: Option<usize>, cx: &mut Context<Self>) -> bool {
        let path = match shown {
            Shown::Day(date) => self.pile.day_page(*date),
            Shown::File(path) => path.clone(),
        };
        let held = if self.answering_into(&path, None, cx) {
            Some(windows::Held::Answering)
        } else {
            windows::make_way(&path, Some(cx.entity_id()), cx)
        };
        match held {
            None => true,
            Some(windows::Held::Shown(w)) => {
                cx.defer(move |cx| windows::bring_forward(&w, line, cx));
                false
            }
            Some(windows::Held::Answering) => {
                self.say(STILL_ANSWERING, Lasts::UntilTyping, cx);
                false
            }
        }
    }

    /// ⌘[: what was shown before (or the window showing it now).
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(previous) = self.back.last().cloned() else {
            return;
        };
        if !self.make_way(&previous, None, cx) {
            return;
        }
        self.back.pop();
        if let Some(current) = self.shown.clone() {
            self.forward.push(current);
        }
        self.load(Some(previous), window, cx);
    }

    /// ⌘]: undoes ⌘[.
    pub fn go_forward(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = self.forward.last().cloned() else {
            return;
        };
        if !self.make_way(&next, None, cx) {
            return;
        }
        self.forward.pop();
        if let Some(current) = self.shown.clone() {
            self.back.push(current);
        }
        self.load(Some(next), window, cx);
    }

    /// ⌥⌘[ / ⌥⌘]: the previous or next day that has a page (in the main window).
    fn step_day(&mut self, later: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_main() {
            return;
        }
        let from = match &self.shown {
            Some(Shown::Day(date)) => *date,
            _ => day_of(&now()),
        };
        let days = self.pile.day_pages();
        let to = if later {
            days.into_iter().find(|d| *d > from)
        } else {
            days.into_iter().rev().find(|d| *d < from)
        };
        if let Some(date) = to {
            self.show(Shown::Day(date), window, cx);
        }
    }

    /// Puts the caret at the start of line `line` of the file (1-based; a pile page's frontmatter
    /// counts, and a line inside it, folded away, is the page's start) and scrolls it into view.
    pub fn go_to_line(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let at = {
            let text = self.editor.read(cx).text();
            let last = text.line_count().saturating_sub(1);
            text.line(line.saturating_sub(1).min(last)).from
        };
        self.select(Selection::cursor(at), true, cx);
        self.focus_page(window, cx);
    }

    fn load(&mut self, shown: Option<Shown>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(current) = self.shown.clone() {
            let caret = self.body_caret(cx);
            self.carets.insert(current, caret);
        }
        self.close_doc(cx);
        // A card hangs from this page's text; another page lets it go.
        self.release_card(cx);
        let at = now();
        self.card = None;
        self.kept = None;
        let mut readonly = false;
        let mut styled = true;
        let (doc, notice) = match &shown {
            None => (None, None),
            Some(Shown::Day(date)) => match Doc::open_day(&self.pile, *date, &at) {
                Ok((doc, opened)) => {
                    self.kept = kept_seq(&opened);
                    (Some(doc), opened_notice(opened))
                }
                Err(error) => (
                    None,
                    Some(format!("Couldn't open this page: {error}").into()),
                ),
            },
            Some(Shown::File(path)) => {
                styled = is_markdown(path);
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                if size > LARGE {
                    readonly = true;
                    styled = false;
                    let notice = format!(
                        "{} file: opened read-only, without styling",
                        human_size(size)
                    );
                    (None, Some(notice.into()))
                } else {
                    match Doc::open(path.clone(), &self.pile, &at) {
                        Ok((doc, opened)) => {
                            self.kept = kept_seq(&opened);
                            (Some(doc), opened_notice(opened))
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                            self.card = Some(Card {
                                path: path.clone(),
                                size,
                            });
                            (None, None)
                        }
                        Err(error) => (
                            None,
                            Some(format!("Couldn't open this file: {error}").into()),
                        ),
                    }
                }
            }
        };
        let text = match (&doc, &shown) {
            (Some(doc), _) => doc.text(),
            (None, Some(Shown::File(path))) if readonly && self.card.is_none() => {
                match std::fs::read(path).map(String::from_utf8) {
                    Ok(Ok(text)) => text,
                    _ => {
                        let size = std::fs::metadata(path).map_or(0, |m| m.len());
                        self.card = Some(Card {
                            path: path.clone(),
                            size,
                        });
                        self.notice = None;
                        String::new()
                    }
                }
            }
            _ => String::new(),
        };
        let readonly = readonly || doc.is_none();
        self.save_state = match &doc {
            Some(doc) if doc.has_file() => SaveState::Saved,
            _ => SaveState::Empty,
        };
        self.load_ages(doc.as_ref().map(Doc::ages_job), cx);
        self.sent = 0;
        self.save_requested = 0;
        self.unsynced = false;
        (self.writer, self.disk_events) = match doc {
            Some(doc) => {
                let (events, inbox) = mpsc::channel();
                let writer = Writer::spawn(doc, move |event| {
                    let _ = events.send(event);
                });
                (Some(writer), Some(inbox))
            }
            None => (None, None),
        };
        self.follows_today = shown == Some(Shown::Day(day_of(&now())));
        let path = match &shown {
            Some(Shown::File(path)) => Some(path.clone()),
            _ => None,
        };
        self.load_thread(path.as_deref());
        // Carets are kept as body offsets, so a frontmatter changed since still finds them.
        let start = pile_core::doc::body_start(&text);
        let caret = shown
            .as_ref()
            .and_then(|s| self.carets.get(s).cloned())
            .map(|c| c.start + start..c.end + start)
            .unwrap_or(match &shown {
                // A thread note is written at its end; any other file is read from its start.
                Some(Shown::File(_)) if self.thread.is_none() => start..start,
                _ => text.len()..text.len(),
            });
        self.shown = shown;
        match notice {
            Some(text) => self.say(text, Lasts::WithPage, cx),
            None => self.notice = None,
        }
        let text = Text::from(text);
        let clamp = |at: usize| text.floor_char_boundary(at.min(text.len()));
        let selection = Selection::range(clamp(caret.start), clamp(caret.end));
        let config = page_config(readonly, styled, cx);
        self.batch = None;
        self.seen = 0;
        self.taken_len = text.len();
        self.resend = false;
        self.held = false;
        self.editor.update(cx, |editor, cx| {
            editor.set_config(config, cx);
            editor.set_document(text, selection, cx);
            // The page opens with its caret in view (today at its end).
            let head = editor.selection().main().head();
            editor.scroll_into_view(head, Autoscroll::Fit, cx);
        });
        if let Some(vim) = self.vim.as_mut() {
            vim.reset_mode();
        }
        self.close_link_menu_for_load();
        // A page just shown is a move: its caret's line shows its age once the page is still.
        self.stirred(cx);
        self.context_menu = None;
        self.jk = None;
        self.sync_caret(cx);
        self.back_to_page(window, cx);
        if !self.embedded {
            window.set_window_title(&self.shown_title(cx));
        }
        self.load_page_threads(cx);
        self.update_sidebar(cx);
        cx.notify();
    }

    /// What fits in a window `width` wide. The page keeps at least `min_page`: the sidebar folds
    /// away when there isn't room for both (it comes back when the window widens). In touch mode
    /// the sidebar is a panel over the page, which keeps the window's width.
    pub fn layout(&self, width: Pixels, cx: &App) -> Layout {
        let space = Style::get(cx).space;
        Layout {
            sidebar: self.sidebar_open
                && !touch::enabled(cx)
                && width >= space.sidebar + space.min_page,
        }
    }

    /// Where the writing column sits in a window `width` wide: wider in wider windows
    /// (`Space::column`), narrowed to what the page leaves beside the sidebar, always a whole
    /// number of characters. The editor keeps nothing around its text, so its box is the column.
    pub fn column(&self, width: Pixels, cx: &App) -> Column {
        let space = Style::get(cx).space;
        let layout = self.layout(width, cx);
        let mut page = width - space.side * 2.;
        if layout.sidebar {
            page -= space.sidebar;
        }
        let text = space.cells(space.column(width).min(page)).max(px(0.));
        Column {
            text,
            margin: px(0.),
            editor: text,
        }
    }

    /// The title bar's text: the day, the file's name, or the folder's. A thread note says what
    /// it's about.
    pub fn title(&self) -> String {
        match &self.shown {
            Some(Shown::Day(date)) => day_title(*date),
            Some(Shown::File(path)) => match self.thread_about() {
                Some(about) => format!("Thread on {}", self.page_title(&about)),
                None => file_name(path),
            },
            None => file_name(&self.root),
        }
    }

    /// The title as it's shown: a day page's date as it is, any other made up in private mode
    /// (`crate::private`).
    pub fn shown_title(&self, cx: &App) -> SharedString {
        let title = self.title();
        match self.shown {
            Some(Shown::Day(_)) => title.into(),
            _ => crate::private::shown(&title, cx),
        }
    }

    /// How a page is named: a day page by its day, any other by its file name.
    fn page_title(&self, path: &Path) -> String {
        match self.pile.day_of(path) {
            Some(date) => day_title(date),
            None => file_name(path),
        }
    }

    /// Takes in what the writer reported. Results are polled on the UI's own tick rather than
    /// pushed, so the writer thread never wakes the UI (and tests stay deterministic).
    fn take_disk_events(&mut self, cx: &mut Context<Self>) {
        let Some(inbox) = &self.disk_events else {
            return;
        };
        let events: Vec<Event> = inbox.try_iter().collect();
        for event in events {
            match event {
                Event::Saved { updates, .. } => {
                    // Only "saved" if nothing newer has been sent or typed since.
                    if updates == self.sent && self.batch.is_none() {
                        self.save_state = SaveState::Saved;
                    }
                    // Everything sent is held: the page has the editor's text again.
                    if updates == self.sent {
                        self.resend = false;
                    }
                    if updates >= self.save_requested {
                        self.awaiting = false;
                    }
                }
                Event::Failed(reason) => {
                    self.save_state = SaveState::Failed(format!("Not saved: {reason}").into());
                    self.awaiting = false;
                    // The page may lack what failed, and every batch after it was made on top of
                    // it: the editor's whole text goes now, and again with every batch until the
                    // writer holds all of it.
                    if !self.resend {
                        self.resend = true;
                        self.send_text(Src::Key, now(), cx);
                    }
                }
            }
            cx.notify();
        }
    }

    /// ⌘T: today's page, at its end. Other windows hand this to the main window.
    pub fn go_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_main() {
            cx.defer(windows::show_today);
            return;
        }
        let today = Shown::Day(day_of(&now()));
        if self.shown.as_ref() == Some(&today) {
            let end = self.editor.read(cx).text().len();
            self.select(Selection::cursor(end), true, cx);
            self.focus_page(window, cx);
            return;
        }
        self.carets.remove(&today);
        self.show(today, window, cx);
    }

    /// The main window follows the day: once a minute it checks the wall clock and, if it was
    /// showing today's page and the day has changed, moves to the new day's page (`new_day`).
    /// Becoming active does the same at once.
    fn watch_the_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(DAY_CHECK_EVERY).await;
                if this
                    .update_in(cx, |pad, window, cx| pad.new_day(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// Moves a page that follows today to the new day's page once typing has paused for
    /// `NEW_DAY_AFTER`, with nothing waiting to be recorded and no take-in on its way: writing
    /// that runs past midnight stays on the day it was begun.
    fn new_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let today = Shown::Day(day_of(&now()));
        if !self.follows_today || self.shown.as_ref() == Some(&today) {
            return;
        }
        let still = cx
            .background_executor()
            .now()
            .duration_since(self.last_change);
        if self.batch.is_some() || self.taking_in() || still < NEW_DAY_AFTER {
            return;
        }
        self.go_today(window, cx);
        if self.shown.as_ref() == Some(&today) {
            self.say("A new day", Lasts::Briefly, cx);
        }
    }

    /// File → Move to Trash: the file shown goes to the Trash, where it can be put back (its
    /// history stays in `.pile/`), and the window goes back to what it showed before, or to
    /// today's page. Everything typed is written and the writer closed first, so nothing writes
    /// the file once it's gone. When it can't be moved, the page opens again as it was.
    fn move_to_trash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(shown), Some(path)) = (self.shown.clone(), self.path()) else {
            return;
        };
        let name = self.page_title(&path);
        let Some(bin) = crate::thread::trash_dir(cx) else {
            self.say(
                format!("Couldn't move “{name}” to the Trash: no Trash folder"),
                Lasts::UntilTyping,
                cx,
            );
            return;
        };
        self.close(cx);
        // Today's page before its first keystroke has no file.
        let trashed = if std::fs::symlink_metadata(&path).is_err() {
            None
        } else {
            Some(crate::thread::trash(&path, &bin))
        };
        let (notice, lasts) = match &trashed {
            Some(Ok(_)) => (format!("Moved “{name}” to the Trash"), Lasts::Briefly),
            Some(Err(error)) => (
                format!("Couldn't move “{name}” to the Trash: {error}"),
                Lasts::UntilTyping,
            ),
            None => ("Nothing to move to the Trash".to_owned(), Lasts::Briefly),
        };
        if matches!(trashed, Some(Ok(_))) {
            self.shown = None;
            self.back.retain(|s| *s != shown);
            self.forward.retain(|s| *s != shown);
            self.carets.remove(&shown);
            let mut next = self.back.pop();
            if next
                .as_ref()
                .is_some_and(|previous| !self.make_way(previous, None, cx))
            {
                next = None;
            }
            if next.is_none() && self.is_main() {
                let today = Shown::Day(day_of(&now()));
                next = self.make_way(&today, None, cx).then_some(today);
            }
            self.load(next, window, cx);
        } else {
            self.load(Some(shown), window, cx);
        }
        self.say(notice, lasts, cx);
    }

    // ---- sidebar and quick open -------------------------------------------------------

    /// Shows the sidebar on `view`, focusing it if asked. In touch mode it slides out over the
    /// page.
    pub fn open_sidebar(
        &mut self,
        view: View,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sidebar = match &self.sidebar {
            Some(sidebar) => sidebar.clone(),
            None => {
                let (pile, root) = (self.pile.clone(), self.root.clone());
                let sidebar = cx.new(|cx| Sidebar::new(root, pile, window, cx));
                let sub = cx.subscribe_in(
                    &sidebar,
                    window,
                    |this, _, event: &SidebarEvent, window, cx| {
                        match event {
                            SidebarEvent::Open(path) => {
                                this.open_here(path.clone(), None, window, cx)
                            }
                            SidebarEvent::Jump(offset) => {
                                // The outline is made from the body (`update_sidebar`).
                                let at = *offset + this.body_start(cx);
                                this.select(Selection::cursor(at), true, cx);
                                this.focus_page(window, cx);
                            }
                            SidebarEvent::Thread(id) => this.open_card(id, window, cx),
                            SidebarEvent::Dismiss => this.back_to_page(window, cx),
                        }
                        // The panel covers the page: whatever's chosen in it, it goes away.
                        if touch::enabled(cx) {
                            match event {
                                // The card has the focus.
                                SidebarEvent::Thread(_) => this.close_panel(cx),
                                _ => this.hide_sidebar(window, cx),
                            }
                        }
                    },
                );
                self._overlays.push(sub);
                self.sidebar = Some(sidebar.clone());
                sidebar
            }
        };
        if !self.sidebar_open && touch::enabled(cx) {
            self.slide_panel_out(cx);
        }
        self.sidebar_open = true;
        sidebar.update(cx, |s, cx| s.set_view(view, cx));
        self.update_sidebar(cx);
        if focus {
            sidebar.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// The sidebar, while it's shown.
    pub fn sidebar(&self) -> Option<&Entity<Sidebar>> {
        self.sidebar.as_ref().filter(|_| self.sidebar_open)
    }

    /// ⌘⇧L: shows the sidebar with focus in it, or hides it.
    fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_open {
            self.hide_sidebar(window, cx);
        } else {
            let view = self
                .sidebar
                .as_ref()
                .map_or(View::Files, |s| s.read(cx).view());
            self.open_sidebar(view, true, window, cx);
        }
    }

    /// `Space e` / `Space o`: shows the sidebar on `view` with focus in it, or hides it if it's
    /// already showing that view (LazyVim's explorer toggle).
    fn toggle_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.sidebar().is_some_and(|s| s.read(cx).view() == view);
        if showing {
            self.hide_sidebar(window, cx);
        } else {
            self.open_sidebar(view, true, window, cx);
        }
    }

    /// Hides the sidebar (in touch mode, slides the panel away) and gives the page the keys.
    fn hide_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_panel(cx);
        self.back_to_page(window, cx);
    }

    /// What a Vim leader key opens.
    fn lead(&mut self, leader: vim::Leader, window: &mut Window, cx: &mut Context<Self>) {
        match leader {
            vim::Leader::FindFile => window.dispatch_action(Box::new(QuickOpenFile), cx),
            vim::Leader::SearchText => window.dispatch_action(Box::new(SearchText), cx),
            vim::Leader::Files => self.toggle_view(View::Files, window, cx),
            vim::Leader::Outline => self.toggle_view(View::Outline, window, cx),
            vim::Leader::Ask => window.dispatch_action(Box::new(AskAbout), cx),
            vim::Leader::Today => window.dispatch_action(Box::new(Today), cx),
            vim::Leader::History => self.show_history(window, cx),
            vim::Leader::NewNote => self.quick_open(quick_open::Mode::NewNote, window, cx),
        }
    }

    fn update_sidebar(&self, cx: &mut Context<Self>) {
        if let Some(sidebar) = self.sidebar.clone().filter(|_| self.sidebar_open) {
            let (path, text) = (self.path(), self.body(cx));
            let threads = self.thread_items(cx);
            sidebar.update(cx, |s, cx| {
                s.set_current(path, &text, cx);
                s.set_threads(threads, cx);
            });
        }
    }

    /// The picker: files (⌘P, Vim `Space Space`), text (⌘⇧F, Vim `Space /`) or a new note (⌘N,
    /// Vim `Space n`).
    fn quick_open(&mut self, mode: quick_open::Mode, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.path();
        let mut recent: Vec<PathBuf> = Vec::new();
        for shown in self.back.iter().rev().chain(self.forward.iter()) {
            let path = match shown {
                Shown::Day(date) => self.pile.day_page(*date),
                Shown::File(path) => path.clone(),
            };
            if Some(&path) != current.as_ref() && !recent.contains(&path) {
                recent.push(path);
            }
        }
        let (root, pile) = (self.root.clone(), self.pile.clone());
        let panel = cx.new(|cx| QuickOpen::new(mode, root, pile, recent, window, cx));
        self.show_picker(panel, window, cx);
    }

    /// The quick open panel, while it's shown.
    pub fn quick_open_panel(&self) -> Option<&Entity<QuickOpen>> {
        self.quick_open.as_ref()
    }

    /// Closes the picker. The page has the keys again, even when the file opens in another
    /// window; on a phone the keyboard goes away with the picker, leaving the page to read.
    fn close_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_open = None;
        self.back_to_page(window, cx);
        if touch::enabled(cx) {
            window.dismiss_virtual_keyboard();
        }
    }

    /// Opens a file chosen inside this window (quick open, sidebar, a link), with the caret on
    /// `line` if given; in the main window, a day page opens as that day.
    fn open_here(
        &mut self,
        path: PathBuf,
        line: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = match self.pile.day_of(&path) {
            Some(date) if self.is_main() => Shown::Day(date),
            _ => Shown::File(path),
        };
        self.show_at(shown, line, window, cx);
    }

    /// ⌘↩ in quick open, `gD`, ⌘⇧-click: `path` in a new window on this window's folder, with
    /// the caret on `line` if given; a file already on screen gets its window brought forward.
    fn open_in_new_window(&mut self, path: PathBuf, line: Option<usize>, cx: &mut Context<Self>) {
        if self.answering_into(&path, None, cx) {
            self.say(STILL_ANSWERING, Lasts::UntilTyping, cx);
            return;
        }
        let root = self.root.clone();
        cx.defer(move |cx| windows::open_in_new_window(root, path, line, cx));
    }

    /// A change the editor made (`EditorEvent::Changed`): ages, thread places and the answer's
    /// place move through it at once, and it joins the batch for the writer. Changes arrive in
    /// order; one from a document since replaced (`load`) is dropped.
    fn changed(&mut self, changes: &ChangeSet, origin: Origin, version: u64, cx: &mut Context<Self>) {
        if changes.len() != self.taken_len {
            return;
        }
        self.taken_len = changes.new_len();
        self.seen = version;
        let src = src_of(origin);
        // Someone else's text has no age here yet (it's in their history, not this device's).
        let change = src.map(|src| Change {
            at: Timestamp::now(),
            src,
        });
        for (from, to, text) in changes.iter_sequential() {
            self.ages.replace(from..to, text.len(), change);
            // Text from elsewhere is placed by whoever put it there; your edits move the answer's
            // place.
            if !matches!(src, Some(Src::Agent | Src::Meta)) {
                self.map_answer_place(from, to, text.len());
            }
            self.map_page_threads(from, to, text.len(), cx);
        }
        self.refresh_marks(cx);
        let Some(src) = src else {
            // Other devices' writing, merged: the writer has it already. Where the threads now sit
            // is kept at once, not at the next save.
            self.save_page_threads(cx);
            self.update_sidebar(cx);
            return;
        };
        // A batch never mixes sources.
        if self.batch.as_ref().is_some_and(|b| b.src != src) {
            self.flush(cx);
        }
        match &mut self.batch {
            Some(batch) => batch.changes = batch.changes.compose(changes),
            None => {
                self.batch = Some(Batch {
                    t0: now(),
                    src,
                    changes: changes.clone(),
                })
            }
        }
        // Text from elsewhere is logged on its own, as it comes.
        if matches!(src, Src::Agent | Src::Meta) {
            self.flush(cx);
        }
        self.last_change = cx.background_executor().now();
        if !matches!(self.save_state, SaveState::Failed(_)) {
            self.save_state = SaveState::Pending;
        }
        self.stirred(cx);
        if !self.ticking {
            self.ticking = true;
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    match this.update(cx, |pad, cx| pad.tick(cx)) {
                        Ok(true) => {}
                        _ => break,
                    }
                }
            })
            .detach();
        }
    }

    /// Runs every 100 ms while there is unrecorded, unsaved or unsynced work. Returns whether to
    /// keep running.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        self.flush(cx);
        self.take_disk_events(cx);
        let clock = cx.background_executor().now();
        if self.sent > self.save_requested && clock.duration_since(self.last_change) >= SAVE_AFTER {
            self.request_save(cx);
        } else if self.unsynced && clock.duration_since(self.last_sync) >= SYNC_EVERY {
            if let Some(writer) = &self.writer {
                writer.sync();
            }
            self.unsynced = false;
            self.last_sync = clock;
        }
        let keep = self.batch.is_some()
            || self.sent > self.save_requested
            || self.unsynced
            || self.awaiting;
        self.ticking = keep;
        keep
    }

    /// Sends the batch to the writer, which appends it to the log: the editor's own changes, no
    /// diff and no copy of the text, unless a batch failed to fit the page (`resend`).
    fn flush(&mut self, cx: &mut Context<Self>) {
        let Some(batch) = self.batch.take() else {
            return;
        };
        let Some(writer) = &self.writer else {
            return;
        };
        if self.resend {
            self.send_text(batch.src, batch.t0, cx);
            self.update_sidebar(cx);
            return;
        } else {
            let ops: Vec<pile_core::log::Op> = batch
                .changes
                .iter_sequential()
                .into_iter()
                .map(pile_core::log::Op::from)
                .collect();
            if ops.iter().all(pile_core::log::Op::is_empty) {
                return;
            }
            writer.apply(ops, batch.src, batch.t0);
        }
        self.sent += 1;
        self.unsynced = true;
        self.update_sidebar(cx);
    }

    /// Sends the editor's whole text to the writer (`Writer::replace`), which records what the
    /// page lacks of it: how the page is settled after a batch failed.
    fn send_text(&mut self, src: Src, t0: Zoned, cx: &mut Context<Self>) {
        let Some(writer) = &self.writer else {
            return;
        };
        writer.replace(self.editor.read(cx).text().to_string(), src, t0);
        self.sent += 1;
        self.unsynced = true;
    }

    /// Reads the shown document's ages on a background thread; edits made meanwhile are kept
    /// and applied when they arrive. A newer load (another document) wins.
    fn load_ages(&mut self, job: Option<AgesJob>, cx: &mut Context<Self>) {
        let Some(job) = job else {
            self.ages = AgesState::Ready(Ages::default());
            return;
        };
        self.age_loads += 1;
        let load = self.age_loads;
        self.ages = AgesState::Loading {
            load,
            edits: Vec::new(),
        };
        cx.spawn(async move |this, cx| {
            let ages = cx.background_spawn(async move { job.run() }).await;
            let _ = this.update(cx, |pad, cx| {
                if let AgesState::Loading { load: now, edits } = &mut pad.ages
                    && *now == load
                {
                    let mut ages = ages;
                    for (range, inserted, change) in edits.drain(..) {
                        ages.replace(range, inserted, change);
                    }
                    pad.ages = AgesState::Ready(ages);
                    pad.refresh_marks(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Something moved on the page: the line's age hides, and comes back once nothing has moved
    /// for `IDLE`.
    fn stirred(&mut self, cx: &mut Context<Self>) {
        self.stirs += 1;
        if self.idle {
            self.idle = false;
            cx.notify();
        }
        let stir = self.stirs;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE).await;
            let _ = this.update(cx, |pad, cx| {
                if pad.stirs == stir {
                    pad.idle = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// When the caret's line last changed, and what changed it ("You, 3 days ago"), with the
    /// offset of the line's end to draw it after. Only while the page is idle, the caret is in
    /// it and nothing is selected.
    pub fn line_age(&self, window: &Window, cx: &App) -> Option<(usize, SharedString)> {
        if !self.idle || self.card.is_some() || !self.editor_focused(window, cx) {
            return None;
        }
        if !self.editor.read(cx).selection().main().is_empty() {
            return None;
        }
        let (line, _, _) = self.caret_line(cx);
        let AgesState::Ready(ages) = &self.ages else {
            return None;
        };
        if self.editor.read(cx).text().len() != ages.len() {
            return None;
        }
        let change = ages.latest(line.clone())?;
        let end = line.end.saturating_sub(self.body_start(cx));
        Some((end, change.label(Timestamp::now()).into()))
    }

    /// Where the image under the caret's line led, and whether it's decoded and ready to show.
    pub fn image_preview(&self) -> Option<(&images::Target, bool)> {
        let preview = self.preview.as_ref()?;
        Some((
            &preview.target,
            matches!(preview.state, PreviewState::Shown(_)),
        ))
    }

    /// Keeps the image preview in step with the caret: the image on its line it's on or nearest
    /// to, decoded off the UI thread, or a note when it can't be shown. `force` looks again even
    /// if nothing changed (the list of image names just arrived).
    fn update_preview(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (line, column) = {
            let (range, caret, line) = self.caret_line(cx);
            (line, caret - range.start)
        };
        let Some(image) = images::nearest(&line, column) else {
            self.clear_preview(window, cx);
            return;
        };
        if !force
            && self
                .preview
                .as_ref()
                .is_some_and(|p| p.line == line && p.at == image.at.start)
        {
            return;
        }
        let note_dir = self
            .path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.root.clone());
        let names = self.image_names.as_ref().map(|(names, _)| names);
        let target = images::resolve(&image, &note_dir, &self.root, names);
        if let images::Target::Missing(_) = target {
            let stale = self
                .image_names
                .as_ref()
                .is_none_or(|(_, at)| at.elapsed() > NAMES_FRESH);
            if stale {
                self.list_images(window, cx);
            }
        }
        if let Some(preview) = self.preview.as_mut()
            && preview.target == target
        {
            preview.line = line;
            preview.at = image.at.start;
            return;
        }
        self.clear_preview(window, cx);
        let state = match &target {
            images::Target::File(path) => {
                self.decode_preview(path.clone(), target.clone(), window, cx);
                PreviewState::Loading
            }
            images::Target::Remote(url) => {
                PreviewState::Note(format!("Image on the web, not loaded: {url}").into())
            }
            images::Target::Missing(name) => {
                PreviewState::Note(format!("Image not found: {name}").into())
            }
        };
        self.preview = Some(ImagePreview {
            line,
            at: image.at.start,
            target,
            state,
        });
        cx.notify();
    }

    /// Hides the preview, freeing its image from the GPU.
    fn clear_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(preview) = self.preview.take() {
            if let PreviewState::Shown(decoded) = preview.state {
                let _ = window.drop_image(decoded.image);
                let _ = window.drop_image(decoded.mosaic);
            }
            cx.notify();
        }
    }

    fn decode_preview(
        &mut self,
        path: PathBuf,
        target: images::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let decoded = cx
                .background_spawn(async move { images::decode(&path) })
                .await;
            let _ = this.update_in(cx, |this, _, cx| {
                // The caret may have moved on; a decoded image nobody shows was never uploaded.
                if let Some(preview) = this.preview.as_mut().filter(|p| p.target == target) {
                    preview.state = match decoded {
                        Ok(decoded) => PreviewState::Shown(decoded),
                        Err(error) => {
                            PreviewState::Note(format!("Can't show this image: {error}").into())
                        }
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Lists the images under the window's folder by name, off the UI thread.
    fn list_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.listing_images {
            return;
        }
        self.listing_images = true;
        let root = self.root.clone();
        cx.spawn_in(window, async move |this, cx| {
            let names = cx
                .background_spawn(async move { images::Names::scan(&root) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.image_names = Some((names, Instant::now()));
                this.listing_images = false;
                this.update_preview(true, window, cx);
            });
        })
        .detach();
    }

    /// Files dropped on the page: images are copied into the folder's `assets/` and linked on
    /// their own line(s) at the caret.
    fn drop_files(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let (images, others): (Vec<&PathBuf>, Vec<&PathBuf>) =
            paths.iter().partition(|p| images::is_image(p));
        let mut stored = Vec::new();
        for path in images {
            let alt = path
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            match images::store_file(&self.root, path) {
                Ok(file) => stored.push((file, alt)),
                Err(error) => {
                    self.say(
                        format!("Couldn't copy {}: {error}", path.display()),
                        Lasts::UntilTyping,
                        cx,
                    );
                }
            }
        }
        if stored.is_empty() && !others.is_empty() {
            self.say(
                "Only images can be dropped into a note for now.",
                Lasts::UntilTyping,
                cx,
            );
        }
        self.insert_images(stored, window, cx);
    }

    /// ⌘V with an image on the clipboard (a screenshot copied, "Copy Image"), or image files
    /// copied in Finder: stored and linked like a drop. Returns false when it's text to paste as
    /// usual.
    fn paste_images(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut files = Vec::new();
        let mut image = None;
        let mut text = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => files.extend(
                    paths
                        .paths()
                        .iter()
                        .filter(|p| images::is_image(p))
                        .cloned(),
                ),
                ClipboardEntry::Image(copied) => image = Some(copied.clone()),
                // A browser's "Copy Image" can carry the image's address along; that alone isn't
                // text to paste.
                ClipboardEntry::String(s) => {
                    let t = s.text.trim();
                    let address = !t.contains(char::is_whitespace)
                        && (t.starts_with("http://") || t.starts_with("https://"));
                    text |= !t.is_empty() && !address;
                }
            }
        }
        if !files.is_empty() {
            self.drop_files(&files, window, cx);
            return true;
        }
        let Some(image) = image.filter(|_| !text) else {
            return false;
        };
        match images::store(&self.root, &image.bytes, image_extension(image.format)) {
            Ok(file) => self.insert_images(vec![(file, "image".to_owned())], window, cx),
            Err(error) => {
                self.say(
                    format!("Couldn't save the pasted image: {error}"),
                    Lasts::UntilTyping,
                    cx,
                );
            }
        }
        true
    }

    /// Links `stored` images (file, alt text) at the caret: on the caret's line if it's empty,
    /// else on new lines after it. One undoable edit, logged as a paste.
    fn insert_images(
        &mut self,
        stored: Vec<(PathBuf, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if stored.is_empty() {
            return;
        }
        let note_dir = self
            .path()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| self.root.clone());
        if let Some((names, _)) = self.image_names.as_mut() {
            for (file, _) in &stored {
                names.insert(file);
            }
        }
        let block = stored
            .iter()
            .map(|(file, alt)| images::link(&note_dir, file, alt))
            .collect::<Vec<_>>()
            .join("\n");
        let (line, caret, text) = self.caret_line(cx);
        let (at, insert) = if text.trim().is_empty() {
            (caret, block)
        } else {
            (line.end, format!("\n{block}"))
        };
        let end = at + insert.len();
        self.edit(
            at..at,
            &insert,
            end..end,
            UserEvent::Input(Input::Paste),
            cx,
        );
        self.focus_page(window, cx);
    }

    /// What the preview paints this frame, while the caret is in the page.
    fn preview_paint(&self, window: &Window, cx: &App) -> Option<PreviewPaint> {
        if self.card.is_some() || self.link_menu_open() || !self.editor_focused(window, cx) {
            return None;
        }
        match &self.preview.as_ref()?.state {
            PreviewState::Loading => None,
            PreviewState::Shown(decoded) => Some(PreviewPaint::Image {
                image: decoded.shown(crate::private::is_on(cx)),
                width: decoded.width,
                height: decoded.height,
            }),
            PreviewState::Note(text) => Some(PreviewPaint::Note(text.clone())),
        }
    }

    fn request_save(&mut self, cx: &mut Context<Self>) {
        self.save_page_threads(cx);
        let Some(writer) = &self.writer else {
            return;
        };
        writer.save();
        self.save_requested = self.sent;
        self.awaiting = true;
        // A save syncs the log too.
        self.unsynced = false;
        self.last_sync = cx.background_executor().now();
    }

    fn flush_and_save(&mut self, cx: &mut Context<Self>) {
        self.flush(cx);
        if self.sent > self.save_requested {
            self.request_save(cx);
        }
    }

    /// Sends what's left and waits for the writer to save, record the close and stop. Used when
    /// quitting and when the day changes; nothing else waits on the disk. A take-in on its way is
    /// called off: the page it was for is going.
    fn close_doc(&mut self, cx: &mut Context<Self>) {
        self.taking_in = None;
        self.take_in_again = false;
        self.flush(cx);
        // After a failure the page may lack some of the editor's text: it's settled before the
        // writer closes (the close saves what the page holds).
        if self.resend {
            self.send_text(Src::Key, now(), cx);
        }
        self.save_page_threads(cx);
        if let Some(writer) = self.writer.take() {
            writer.close();
        }
    }

    /// Text from elsewhere at byte `offset` of the body: an answer streaming into a thread note
    /// (`agent`), or pile's own lines around it (`meta`). It's logged with `src` on its own, never
    /// in a batch with typing, and it moves no caret and is no undo step (`PLAN-threads.md`
    /// T-I3). The view follows it only if it was in view. Returns how many bytes went in.
    pub fn insert_elsewhere(
        &mut self,
        offset: usize,
        text: &str,
        src: Src,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let at = offset + self.body_start(cx);
        self.insert_external(at, text, src, cx)
    }

    /// `insert_elsewhere` at byte `offset` of the editor's text.
    pub(super) fn insert_external(
        &mut self,
        offset: usize,
        text: &str,
        src: Src,
        cx: &mut Context<Self>,
    ) -> usize {
        let len = self.editor.read(cx).text().len();
        if self.writer.is_none() || text.is_empty() || offset > len {
            return 0;
        }
        let origin = match src {
            Src::Agent => Origin::agent(),
            _ => META,
        };
        // The view follows the text coming in only if it was in view: then it keeps the caret in
        // view when the text comes before it, else the text's end.
        let follow = self.visible_bounds(offset, cx).is_some();
        let changes = ChangeSet::of([Edit::insert(offset, text)], len);
        self.editor.update(cx, |editor, cx| {
            editor.apply_external(changes, origin, cx);
            if follow {
                let head = editor.selection().main().head();
                let to = if head >= offset { head } else { offset + text.len() };
                editor.scroll_into_view(to, Autoscroll::Fit, cx);
            }
        });
        text.len()
    }

    /// Settings over the page, while it's open (touch mode).
    pub fn settings_page(&self) -> Option<Entity<crate::settings_page::SettingsPage>> {
        self.settings.clone()
    }

    /// Settings over the page, on a phone (`settings_page::open`): the panel goes, and Done or
    /// Esc brings the page back.
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar_open {
            self.close_panel(cx);
        }
        if self.settings.is_some() {
            return;
        }
        let page =
            cx.new(|cx| crate::settings_page::SettingsPage::new(self.pile.clone(), window, cx));
        cx.subscribe_in(
            &page,
            window,
            |this, _, _: &crate::settings_page::SettingsEvent, window, cx| {
                this.settings = None;
                this.back_to_page(window, cx);
                cx.notify();
            },
        )
        .detach();
        self.settings = Some(page);
        cx.notify();
    }

    /// Takes in what your other devices wrote on this page (`PLAN-sync.md` Sync 3) without the
    /// UI waiting on the disk: typing not yet sent goes first, the writer works the merge out on
    /// its thread, and the page lands it on its own clock (`land_take_in`). The changes land as
    /// changes from elsewhere: your caret, selection and undo stay on your own text, and none of
    /// it is logged as yours. Runs when the window becomes active, and when something knows new
    /// edits arrived; asked again while one is on its way, it runs once more after it.
    pub fn take_in_elsewhere(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.taking_in.is_some() {
            self.take_in_again = true;
            return;
        }
        self.take_in_again = false;
        self.flush(cx);
        let Some(writer) = &self.writer else {
            return;
        };
        self.taking_in = Some(TakingIn {
            take_in: writer.take_in(),
            sent: self.sent,
        });
        if !self.take_in_polling {
            self.take_in_polling = true;
            cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(TICK).await;
                    match this.update_in(cx, |pad, window, cx| pad.land_take_in(window, cx)) {
                        Ok(true) => {}
                        _ => break,
                    }
                }
            })
            .detach();
        }
    }

    /// Whether your other devices' writing is on its way in, or to be asked for again.
    pub fn taking_in(&self) -> bool {
        self.taking_in.is_some() || self.take_in_again
    }

    /// Lands the take-in once the writer has worked it out, onto exactly the text it was worked
    /// out for: typing since (sent or not) calls it off, and it's asked for again once typing
    /// pauses. Returns whether to look again.
    fn land_take_in(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match self.taking_in.as_ref().map(|t| t.take_in.try_arrival()) {
            None if self.take_in_again => {
                let paused = self.batch.is_none()
                    && cx
                        .background_executor()
                        .now()
                        .duration_since(self.last_change)
                        >= SAVE_AFTER;
                if paused {
                    self.take_in_elsewhere(window, cx);
                }
            }
            None | Some(None) => {}
            Some(Some(result)) => {
                let TakingIn { take_in, sent } = self.taking_in.take().expect("on its way");
                match result {
                    Err(error) => {
                        self.say(unmerged_notice(&error.to_string()), Lasts::WithPage, cx);
                    }
                    Ok(arrival) if arrival.ops.is_empty() => {}
                    Ok(arrival) => {
                        let unchanged = self.sent == sent
                            && self.batch.is_none()
                            && self.editor.read(cx).version() == self.seen;
                        if unchanged && take_in.apply() {
                            self.apply_elsewhere(&arrival.ops, cx);
                            if let Some(first) = arrival.problems.first() {
                                self.say(
                                    format!(
                                        "Some writing from another device couldn’t be read: {first}"
                                    ),
                                    Lasts::WithPage,
                                    cx,
                                );
                            }
                        } else {
                            self.take_in_again = true;
                        }
                    }
                }
            }
        }
        self.take_in_polling = self.taking_in();
        self.take_in_polling
    }

    /// Applies other devices' changes to the text the writer has, as changes from elsewhere: the
    /// caret, selection and undo stay on your own text, and none of it is logged as yours
    /// (`changed` maps ages and threads through it).
    fn apply_elsewhere(&mut self, ops: &[pile_core::log::Op], cx: &mut Context<Self>) {
        let mut len = self.editor.read(cx).text().len();
        let mut changes = ChangeSet::empty(len);
        for op in ops {
            let step = ChangeSet::of([Edit::replace(op.from..op.to, op.text.as_str())], len);
            len = step.new_len();
            changes = changes.compose(&step);
        }
        self.editor.update(cx, |editor, cx| {
            editor.apply_external(changes, Origin::external(), cx)
        });
    }

    // ---- writing aids: each is one ordinary, undoable edit ------------------------------------

    /// The byte range of the caret's line in the editor's text, the caret, and the line's text.
    fn caret_line(&self, cx: &App) -> (Range<usize>, usize, String) {
        let text = self.editor.read(cx).text();
        let caret = self.editor.read(cx).selection().main().head();
        let line = text.line_at(caret);
        (line.range(), caret, text.slice_to_string(line.range()))
    }

    /// Replaces `range` with `with` as one undo step of its own, then selects `select` (byte
    /// offsets after the edit). `event` says what it is to the log (`src_of`).
    fn edit(
        &mut self,
        range: Range<usize>,
        with: &str,
        select: Range<usize>,
        event: UserEvent,
        cx: &mut Context<Self>,
    ) {
        let spec = TransactionSpec::edits([Edit::replace(range, with)])
            .with_selection(Selection::range(select.start, select.end))
            .with_user_event(event)
            .with_history(HistoryPolicy::Isolate(Isolate::Full))
            .scrolled();
        self.editor
            .update(cx, |editor, cx| editor.dispatch(Some(spec), cx));
    }

    /// Esc folds pile's own frontmatter away again once the caret has gone into it (PLAN-editor
    /// D26). With Vim keys only in Normal mode with nothing pending, where Esc has no use of its
    /// own. Returns whether it folded.
    fn fold_key(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let stroke = &event.keystroke;
        if stroke.key != "escape" || stroke.modifiers.modified() || !self.editor_focused(window, cx)
        {
            return false;
        }
        if let Some(vim) = &self.vim
            && (vim.mode() != Mode::Normal || vim.status().is_some())
        {
            return false;
        }
        self.editor
            .update(cx, |editor, cx| editor.close_frontmatter(cx))
    }

    /// Holds the editor's undo group open (Vim's Insert session, one `u`) or lets it go.
    fn hold_history(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.held == open {
            return;
        }
        self.held = open;
        self.editor.update(cx, |editor, cx| {
            if open {
                editor.begin_history_group(cx);
            } else {
                editor.end_history_group(cx);
            }
        });
    }

    /// The page's look now: the style's for the view mode, with Vim's Normal mode caret a block.
    fn editor_style(&self, cx: &App) -> pile_editor::EditorStyle {
        let mut style = Style::get(cx).markdown_editor(crate::view_mode(cx));
        if self.vim_mode() == Some(Mode::Normal) {
            style.caret.shape = CaretShape::Block;
        }
        style
    }

    /// A part of the page pile-markdown couldn't parse (it shows as plain text until an edit
    /// there parses, PLAN-editor D23): written to `.pile/faults/`, one file per fault, named by
    /// this device and the time, for a bug report. Nothing is said on screen.
    fn record_fault(&mut self, fault: &pile_markdown::syntax::ParserFault, cx: &mut Context<Self>) {
        let dir = self.pile.private().join("faults");
        let name = fault_name(self.pile.writer(), Timestamp::now());
        let page = self.path().map(|p| p.display().to_string()).unwrap_or_default();
        let report = format!(
            "# Parser fault\n\nPage: {page}\n\n{}\n\n````text\n{}\n````\n",
            fault.message, fault.text
        );
        cx.background_spawn(async move {
            let written = std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(dir.join(name), report));
            if let Err(error) = written {
                eprintln!("pile: couldn't write a parser fault: {error}");
            }
        })
        .detach();
    }

    /// The title bar's right side: a failed save until it's resolved, then a failed backup until
    /// one succeeds; otherwise, with Vim keys, the command being typed or the Visual mode.
    fn indicator(&self, style: &Style, cx: &App) -> Option<impl IntoElement> {
        let backup = crate::backup::status(cx).and_then(|s| s.error.as_ref());
        let (text, color): (SharedString, _) = match (&self.save_state, backup) {
            (SaveState::Failed(reason), _) => (reason.clone(), style.palette.danger),
            (_, Some(error)) => (
                format!("Not backed up: {error}").into(),
                style.palette.danger,
            ),
            _ => (self.vim.as_ref()?.status()?.into(), style.palette.muted),
        };
        Some(div().id("save-state").text_color(color).child(text))
    }

    pub fn vim_mode(&self) -> Option<Mode> {
        self.vim.as_ref().map(Vim::mode)
    }

    /// A key on its way to the window: Vim takes it if it's on and the page has the caret.
    /// Returns whether it took it. ⌘ shortcuts are always pile's.
    fn vim_key(
        &mut self,
        event: &gpui_kit::KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.vim.is_none() || self.card.is_some() || !self.editor_focused(window, cx) {
            return false;
        }
        let stroke = &event.keystroke;
        let mods = stroke.modifiers;
        if mods.platform || mods.function || (mods.alt && !mods.control) {
            return false;
        }
        // Enter and Tab carry "\n" and "\t" as their characters; Vim knows them by name ("enter"
        // runs the command line, "tab" is no text), so only printable characters count as typed.
        let typed = stroke
            .key_char
            .as_deref()
            .filter(|_| !mods.control)
            .and_then(|s| {
                let mut chars = s.chars();
                chars.next().filter(|_| chars.next().is_none())
            })
            .filter(|c| !c.is_control());
        let key = vim::Key {
            name: typed.map_or_else(|| stroke.key.clone(), String::from),
            ch: typed,
            ctrl: mods.control,
        };
        let (text, selection, rows, page_start) = {
            let editor = self.editor.read(cx);
            let main = editor.selection().main();
            let rows = match editor.visible_rows() {
                0 => 30,
                rows => rows,
            };
            // `/` searches the page, not the frontmatter folded above it.
            let page_start = editor.state().fold().map_or(0, |fold| fold.end);
            (editor.text().to_string(), main.from()..main.to(), rows, page_start)
        };
        let now = cx.background_executor().now();
        let clipboard = || cx.read_from_clipboard().and_then(|item| item.text());
        let ctx = vim::Ctx {
            text: &text,
            selection: selection.clone(),
            clipboard: &clipboard,
            page_lines: rows,
            page_start,
        };
        let Some(vim) = self.vim.as_mut() else {
            return false;
        };
        let was = vim.mode();
        let effects = if was == Mode::Insert {
            // `jk` typed quickly leaves Insert mode, taking the `j` back.
            let jk = self.jk.take();
            if typed == Some('j') && selection.is_empty() {
                self.jk = Some((now, selection.start + 1));
            }
            match jk {
                Some((at, caret))
                    if typed == Some('k')
                        && now.duration_since(at) <= JK_WITHIN
                        && selection == (caret..caret)
                        && text[..caret].ends_with('j') =>
                {
                    let mut without = text.clone();
                    without.remove(caret - 1);
                    let ctx = vim::Ctx {
                        text: &without,
                        selection: caret - 1..caret - 1,
                        clipboard: &clipboard,
                        page_lines: rows,
                        page_start,
                    };
                    let mut effects = vec![vim::Effect::Edit {
                        range: caret - 1..caret,
                        text: String::new(),
                    }];
                    effects.extend(vim.escape_insert(&ctx));
                    effects
                }
                _ => match vim.key(&key, &ctx) {
                    Some(effects) => effects,
                    None => return false,
                },
            }
        } else {
            match vim.key(&key, &ctx) {
                Some(effects) => effects,
                None => return false,
            }
        };
        // One undo step per Vim change: an Insert session from the command that entered it (`o`,
        // `cw`, `A`) to Esc, and any command that edits in several places (`.`, `J`).
        let now_mode = self.vim.as_ref().map_or(Mode::Normal, Vim::mode);
        let edits = effects
            .iter()
            .filter(|e| matches!(e, vim::Effect::Edit { .. }))
            .count();
        if (now_mode == Mode::Insert && was != Mode::Insert) || edits > 1 {
            self.hold_history(true, cx);
        }
        self.apply_vim(effects, window, cx);
        if now_mode != Mode::Insert {
            self.hold_history(false, cx);
        }
        self.sync_caret(cx);
        self.update_link_menu(false, window, cx);
        cx.notify();
        true
    }

    /// Carries out what Vim asked for, through the editor, so edits are logged and undoable
    /// like typing.
    fn apply_vim(
        &mut self,
        effects: Vec<vim::Effect>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for effect in effects {
            match effect {
                vim::Effect::Edit { range, text } => {
                    if range.is_empty() && text.is_empty() {
                        continue;
                    }
                    let at = range.start + text.len();
                    let spec = TransactionSpec::edits([Edit::replace(range, text)])
                        .with_selection(Selection::cursor(at))
                        .with_user_event(UserEvent::Input(Input::Type))
                        .scrolled();
                    self.editor
                        .update(cx, |editor, cx| editor.dispatch(Some(spec), cx));
                }
                vim::Effect::Cursor(at) => self.select(Selection::cursor(at), true, cx),
                // The view follows the end that moves, as it follows the caret in Normal mode.
                vim::Effect::Select { range, head } => {
                    // `head` is the end that moves (in Visual-line mode the caret, inside the
                    // range): the selection covers `range`, with its head at that end.
                    let selection = if head == range.start || head < range.end && head - range.start < range.end - head {
                        Selection::range(range.end, range.start)
                    } else {
                        Selection::range(range.start, range.end)
                    };
                    self.select(selection, false, cx);
                    self.editor.update(cx, |editor, cx| {
                        editor.scroll_into_view(head, Autoscroll::Fit, cx)
                    });
                }
                vim::Effect::Clipboard(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                vim::Effect::Undo | vim::Effect::Redo => {
                    let changed = self.editor.update(cx, |editor, cx| {
                        if effect == vim::Effect::Undo {
                            editor.undo(cx)
                        } else {
                            editor.redo(cx)
                        }
                    });
                    // The editor selects what undo brought back; Vim puts the caret at its start.
                    if changed {
                        let at = self.editor.read(cx).selection().main().from();
                        self.select(Selection::cursor(at), true, cx);
                    }
                }
                vim::Effect::RowDown => {
                    window.dispatch_action(Box::new(pile_editor::keymap::MoveDown), cx)
                }
                vim::Effect::RowUp => {
                    window.dispatch_action(Box::new(pile_editor::keymap::MoveUp), cx)
                }
                vim::Effect::Save => self.flush_and_save(cx),
                vim::Effect::Close => window.dispatch_action(Box::new(CloseWindow), cx),
                vim::Effect::Leader(leader) => self.lead(leader, window, cx),
                vim::Effect::FollowLink => self.follow_link(false, window, cx),
                vim::Effect::FollowLinkInNewWindow => self.follow_link(true, window, cx),
            }
        }
    }

    /// The page's style, with Vim's Normal mode caret a block over the character (the
    /// editor's `CaretShape::Block`); everywhere else the thin caret (in Visual mode the
    /// selection shows the extent).
    fn sync_caret(&mut self, cx: &mut Context<Self>) {
        let style = self.editor_style(cx);
        self.page_colours = (style.background, style.text);
        self.editor.update(cx, |editor, cx| editor.set_style(style, cx));
    }

    /// Whether Normal mode's block is drawn: in Normal mode, while the page has the caret in an
    /// active window.
    fn block_caret(&self, window: &Window, cx: &App) -> bool {
        self.vim_mode() == Some(Mode::Normal)
            && window.is_window_active()
            && self.editor_focused(window, cx)
    }

    /// Where Normal mode's block caret is drawn this frame: the caret's place, when the block is
    /// on and the caret is in view.
    pub fn block_caret_at(&self, window: &Window, cx: &App) -> Option<gpui_kit::Bounds<Pixels>> {
        if !self.block_caret(window, cx) {
            return None;
        }
        self.caret_bounds(cx)
    }

    /// pile's own title bar: the title, a failed save if there is one, and room for the window
    /// buttons. Dragging it moves the window; double-clicking zooms, as the system title bar would.
    fn titlebar(&self, style: &Style, cx: &App) -> impl IntoElement {
        div()
            .id("titlebar")
            .relative()
            .flex_none()
            .h(style.space.titlebar)
            .w_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(style.type_.small_size)
            .text_color(style.palette.muted)
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            })
            .child(div().id("title").child(self.shown_title(cx)))
            .child(
                div()
                    .absolute()
                    .right(style.space.chrome)
                    .children(self.indicator(style, cx)),
            )
    }

    /// Focus back on the document; without one (a folder window, a card), on the sidebar or the
    /// window itself, so the window's keys keep working.
    fn back_to_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown.is_some() && self.card.is_none() {
            self.focus_page(window, cx);
        } else if let Some(sidebar) = self.sidebar() {
            sidebar.read(cx).focus_handle(cx).focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    /// Arms the paint probe: the next frame this view paints records when it was painted. Used
    /// to measure keystroke → frame on a real window.
    pub fn arm_paint_probe(&mut self, cx: &mut Context<Self>) {
        self.paint_probe.borrow_mut().arm();
        cx.notify();
    }

    /// When the armed frame was painted, if it has been.
    /// When the armed frame was painted: a monotonic instant (for durations within this process)
    /// and the wall clock (to line up with launch marks, which start before `main`).
    pub fn take_paint_probe(&self) -> Option<(Instant, SystemTime)> {
        self.paint_probe.borrow_mut().take()
    }
}

/// Records the moment a frame was painted, once, when armed.
#[derive(Default)]
struct PaintProbe {
    armed: bool,
    painted_at: Option<(Instant, SystemTime)>,
}

impl PaintProbe {
    fn arm(&mut self) {
        self.armed = true;
        self.painted_at = None;
    }

    fn is_armed(&self) -> bool {
        self.armed
    }

    fn painted(&mut self) {
        if self.armed {
            self.armed = false;
            self.painted_at = Some((Instant::now(), SystemTime::now()));
        }
    }

    fn take(&mut self) -> Option<(Instant, SystemTime)> {
        self.painted_at.take()
    }
}

fn day_title(date: Date) -> String {
    date.strftime("%A, %-d %B").to_string()
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "md" | "markdown" | "mdown" | "mkd" | "mdx"
        )
    })
}

/// pile-markdown's configuration for a page: pile's own frontmatter folded away (PLAN-editor
/// D26), read-only or not, parsed as Markdown or shown as plain text (`parse`), in the app's view
/// mode (View → Source Mode).
fn page_config(read_only: bool, parse: bool, cx: &App) -> Arc<Config> {
    Arc::new(Config {
        read_only,
        parse,
        mode: crate::view_mode(cx),
        own_frontmatter: Some(Arc::new(pile_core::page::is_own_frontmatter)),
        // Enter writes one line break: pages are written a thought a line (lists still continue).
        enter: pile_markdown::EnterMode::Line,
        // A morning's writing stays undoable step by step (the editor's own default keeps 100).
        history: pile_markdown::HistoryConfig {
            min_depth: 10_000,
            ..Default::default()
        },
        ..Config::default()
    })
}

/// The height of a row of body text in `style`.
fn row_height(style: &pile_editor::EditorStyle) -> Pixels {
    style.line_height(pile_markdown::decoration::LineKind::Paragraph)
}

/// How far a page scrolls past its end, and the room a card keeps under its caret: a card keeps
/// its writing room, so the line you write on stays put and the text above it moves up instead
/// of the caret riding the card's edge (the margin counts the caret's own row).
fn view_config(embedded: bool, style: &Style) -> ViewConfig {
    let row = row_height(&style.markdown_editor(pile_markdown::ViewMode::Source));
    let rows = |n: usize| row * n as f32;
    ViewConfig {
        overscroll: rows(if embedded { thread::CARD_ROOM } else { 12 }),
        scroll_margin: if embedded {
            rows(thread::CARD_ROOM + 1)
        } else {
            ViewConfig::default().scroll_margin
        },
        label: Some(if embedded { "Thread note" } else { "Page" }.into()),
    }
}

/// pile's own lines in a thread note (around an answer): from elsewhere like the agent's, logged
/// as `meta`.
const META: Origin = Origin {
    user_event: Some(UserEvent::Structure("pile")),
    history: HistoryPolicy::Skip,
    remote: true,
    time: None,
};

/// How the log records a change the editor made. `None` for other devices' writing, which the
/// writer recorded when it merged it.
fn src_of(origin: Origin) -> Option<Src> {
    Some(match origin.user_event {
        Some(UserEvent::External) => return None,
        Some(UserEvent::Agent) => Src::Agent,
        Some(UserEvent::Structure("pile")) if origin.remote => Src::Meta,
        Some(UserEvent::Undo) => Src::Undo,
        Some(UserEvent::Redo) => Src::Redo,
        Some(UserEvent::Input(Input::Paste | Input::Drop)) => Src::Paste,
        Some(UserEvent::Structure(_)) => Src::Aid,
        _ => Src::Key,
    })
}

/// A parser fault's file name in `.pile/faults/`: this device, the time, and a count of this
/// process's faults, so two in the same millisecond never share a file.
fn fault_name(writer: &str, at: Timestamp) -> String {
    static FAULTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = FAULTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{writer}-{}-{n}.md", at.strftime("%Y%m%dT%H%M%S%.3fZ"))
}

fn opened_notice(opened: Opened) -> Option<SharedString> {
    match opened {
        Opened::Normal => None,
        Opened::Recovered => {
            Some("Recovered writing that hadn't been saved yet. ⌘⇧H shows its history.".into())
        }
        Opened::Conflict { .. } => Some(
            "This page changed outside pile while you had unsaved writing. \
             Your version is kept in its history: ⌘⇧H."
                .into(),
        ),
        Opened::Unmerged(why) => Some(unmerged_notice(&why)),
    }
}

/// Where opening kept writing aside in the history, if it did.
fn kept_seq(opened: &Opened) -> Option<u64> {
    match opened {
        Opened::Conflict { unsaved_seq } => Some(*unsaved_seq),
        _ => None,
    }
}

/// When your other devices' writing couldn't be merged into this page.
fn unmerged_notice(why: &str) -> SharedString {
    format!("Writing from your other devices wasn't merged: {why}. This device's text is kept.")
        .into()
}

pub(crate) fn human_size(bytes: u64) -> String {
    match bytes {
        b if b >= 1_048_576 => format!("{:.1} MB", b as f64 / 1_048_576.0),
        b if b >= 1024 => format!("{:.0} KB", b as f64 / 1024.0),
        b => format!("{b} bytes"),
    }
}

/// A file that isn't text: its name, size, and a way to open it elsewhere.
fn render_card(card: &Card, style: &Style, cx: &mut Context<Pad>) -> impl IntoElement {
    let p = style.palette;
    let path = card.path.clone();
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .pt(style.space.top * 4.)
        .child(file_name(&card.path))
        .child(
            div()
                .text_size(style.type_.small_size)
                .text_color(p.muted)
                .child(format!(
                    "{} · not text pile can edit",
                    human_size(card.size)
                )),
        )
        .child(
            div()
                .id("open-elsewhere")
                .text_size(style.type_.small_size)
                .text_color(p.accent)
                .cursor_pointer()
                .child("Open in default app")
                .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path))),
        )
}

/// Whether a caret or line at `at` is inside the editor's box as it sits on screen. (The
/// editor's `text_bounds` move with its scroll, so they can't say what's in view.)
fn in_view(at: gpui_kit::Bounds<Pixels>, shown: gpui_kit::Bounds<Pixels>) -> bool {
    at.top() >= shown.top() && at.bottom() <= shown.bottom()
}

/// What `paint_image_preview` draws.
enum PreviewPaint {
    Image {
        image: Arc<RenderImage>,
        width: u32,
        height: u32,
    },
    Note(SharedString),
}

/// The image (or the note about it) in a card just under the caret's line, over the text, at its
/// own size or scaled down to fit beside the column and in under half the page's height; above
/// the line when there's no room below. Painted after the editor, from its layout in this frame.
fn paint_image_preview(
    editor: Entity<MarkdownEditor>,
    preview: PreviewPaint,
    style: &Style,
) -> impl IntoElement {
    let paper = style.palette.paper;
    let border = style.palette.faint;
    let muted = style.palette.muted;
    let family = style.type_.body_family.clone();
    let small = style.type_.small_size;
    canvas(
        |_, _, _| (),
        move |_, _, window, cx| {
            let editor = editor.read(cx);
            let line = editor.text().line_at(editor.selection().main().head());
            let (Some(shown), Some(first), Some(last)) = (
                editor.bounds(),
                editor.bounds_for_offset(line.from, Assoc::After),
                editor.bounds_for_offset(line.to, Assoc::Before),
            ) else {
                return;
            };
            if !in_view(last, shown) {
                return;
            }
            let pad = px(6.);
            let gap = px(4.);
            let left = first.left() - pad;
            let room = (shown.right() - first.left() - pad * 2.).max(px(0.));
            let (inner, content): (gpui_kit::Size<Pixels>, Option<_>) = match &preview {
                PreviewPaint::Image {
                    image,
                    width,
                    height,
                } => {
                    let scale = window.scale_factor();
                    let natural =
                        gpui_kit::size(px(*width as f32 / scale), px(*height as f32 / scale));
                    let fit = (room / natural.width)
                        .min(shown.size.height * 0.45 / natural.height)
                        .min(1.);
                    (
                        gpui_kit::size(natural.width * fit, natural.height * fit),
                        Some(image.clone()),
                    )
                }
                PreviewPaint::Note(_) => (gpui_kit::size(px(0.), small * 1.6), None),
            };
            let note = match &preview {
                PreviewPaint::Note(label) => {
                    let run = TextRun {
                        len: label.len(),
                        font: font(family.clone()),
                        color: muted,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    Some(
                        window
                            .text_system()
                            .shape_line(label.clone(), small, &[run], None),
                    )
                }
                PreviewPaint::Image { .. } => None,
            };
            let inner = match &note {
                Some(line) => gpui_kit::size(line.width.min(room), inner.height),
                None => inner,
            };
            let card_size = gpui_kit::size(inner.width + pad * 2., inner.height + pad * 2.);
            let below = last.bottom() + gap;
            let top = if below + card_size.height <= shown.bottom() {
                below
            } else {
                first.top() - gap - card_size.height
            };
            let card = gpui_kit::Bounds::new(point(left, top), card_size);
            window.paint_quad(
                gpui_kit::fill(card, paper)
                    .corner_radii(px(6.))
                    .border_widths(px(1.))
                    .border_color(border),
            );
            let inside = gpui_kit::Bounds::new(point(left + pad, top + pad), inner);
            if let Some(image) = content {
                let _ = window.paint_image(
                    inside,
                    inside,
                    gpui_kit::Corners::all(px(3.)),
                    image,
                    0,
                    false,
                );
            }
            if let Some(line) = note {
                let _ = line.paint(
                    inside.origin,
                    inside.size.height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn image_extension(format: gpui_kit::ImageFormat) -> &'static str {
    use gpui_kit::ImageFormat::*;
    match format {
        Png => "png",
        Jpeg => "jpg",
        Webp => "webp",
        Gif => "gif",
        Svg => "svg",
        Bmp => "bmp",
        Tiff => "tiff",
        Ico => "ico",
        Pnm => "pnm",
    }
}

/// Draws `label` after the end of the line ending at byte `end`, in the editor's layout of this
/// frame (the editor paints first), so it follows scrolling and wrapping. Left out when the line
/// isn't on screen or the label wouldn't fit beside it.
fn paint_line_age(
    editor: Entity<MarkdownEditor>,
    end: usize,
    label: SharedString,
    style: &Style,
) -> impl IntoElement {
    let gap = style.type_.body_size * 1.5;
    let size = style.type_.small_size;
    let run = TextRun {
        len: label.len(),
        font: font(style.type_.body_family.clone()),
        color: style.palette.faint,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    canvas(
        |_, _, _| (),
        move |page, _, window, cx| {
            let editor = editor.read(cx);
            let (Some(at), Some(view)) = (editor.bounds_for_offset(end, Assoc::Before), editor.bounds())
            else {
                return;
            };
            if !in_view(at, view) {
                return;
            }
            let line = window.text_system().shape_line(label, size, &[run], None);
            let origin = point(at.right() + gap, at.top());
            if origin.x + line.width > page.right() {
                return;
            }
            let _ = line.paint(origin, at.size.height, TextAlign::Left, None, window, cx);
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

impl Pad {
    /// What every page does with the editing actions: an image on the clipboard is pasted as an
    /// image (`paste_images`) before the editor pastes text, and the Edit menu's items, which are
    /// gpui-base's for pile's own fields, reach the page's editor when it has the caret.
    fn edit_actions<E: InteractiveElement>(&self, element: E, cx: &mut Context<Self>) -> E {
        use gpui_kit::base::input as base;
        use pile_editor::keymap as page;
        element
            .capture_action(cx.listener(|this, _: &page::Paste, window, cx| {
                if this.paste_images(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &base::Undo, window, cx| {
                this.forward(Box::new(page::Undo), window, cx)
            }))
            .on_action(cx.listener(|this, _: &base::Redo, window, cx| {
                this.forward(Box::new(page::Redo), window, cx)
            }))
            .on_action(cx.listener(|this, _: &base::Cut, window, cx| {
                this.forward(Box::new(page::Cut), window, cx)
            }))
            .on_action(cx.listener(|this, _: &base::Copy, window, cx| {
                this.forward(Box::new(page::Copy), window, cx)
            }))
            .on_action(cx.listener(|this, _: &base::Paste, window, cx| {
                this.forward(Box::new(page::Paste), window, cx)
            }))
            .on_action(cx.listener(|this, _: &base::SelectAll, window, cx| {
                this.forward(Box::new(page::SelectAll), window, cx)
            }))
    }

    /// An Edit menu item, to the page's editor as its own action, when the page has the caret.
    fn forward(
        &mut self,
        action: Box<dyn gpui_kit::Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor_focused(window, cx) {
            window.dispatch_action(action, cx);
        }
    }

    /// An item of the touch edit menu, chosen: Paste pastes an image on the clipboard as ⌘V does
    /// (`paste_images`), and otherwise the editor carries it out.
    pub fn touch_menu_choose(
        &mut self,
        item: pile_editor::TouchMenuItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item == pile_editor::TouchMenuItem::Paste && self.paste_images(window, cx) {
            self.editor.update(cx, |editor, cx| editor.close_touch_menu(cx));
            return;
        }
        self.editor
            .update(cx, |editor, cx| editor.touch_menu_action(item, window, cx));
    }

    /// The edit menu over a touch selection (the iPhone, `pile_editor::touch`): the editor says
    /// what it offers and where; pile draws it, above the selection or below it when there's no
    /// room above, as iOS places its own.
    pub(super) fn render_touch_menu(&self, cx: &mut Context<Self>) -> Option<gpui_kit::AnyElement> {
        use pile_editor::TouchMenuItem;
        let menu = self.editor.read(cx).touch_menu()?;
        let pad = cx.entity().downgrade();
        let style = Style::get(cx);
        let p = style.palette;
        let item = |id: &'static str, label: &'static str, action: TouchMenuItem| {
            let pad = pad.clone();
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .px_3()
                .py_2()
                .text_color(p.paper)
                .child(label)
                .on_click(move |_, window, cx| {
                    let _ = pad.update(cx, |pad, cx| pad.touch_menu_choose(action, window, cx));
                })
        };
        let mut row = div().flex().flex_row();
        if menu.has_selection && menu.editable {
            row = row.child(item("touch-cut", "Cut", TouchMenuItem::Cut));
        }
        if menu.has_selection {
            row = row.child(item("touch-copy", "Copy", TouchMenuItem::Copy));
        }
        if menu.editable {
            row = row.child(item("touch-paste", "Paste", TouchMenuItem::Paste));
        }
        row = row.child(item("touch-select-all", "Select All", TouchMenuItem::SelectAll));
        let height = px(40.);
        let above = menu.anchor.top() - height - px(4.);
        let y = if above > px(0.) {
            above
        } else {
            menu.anchor.bottom() + px(4.)
        };
        let x = menu.anchor.left().max(px(8.));
        Some(
            gpui_kit::deferred(
                gpui_kit::anchored()
                    .position(point(x, y))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        div()
                            .id("touch-menu")
                            .debug_selector(|| "touch-menu".to_owned())
                            .h(height)
                            .rounded_md()
                            .bg(p.ink.opacity(0.92))
                            .text_size(style.type_.ui_size)
                            .occlude()
                            .child(row),
                    ),
            )
            .with_priority(2)
            .into_any_element(),
        )
    }
}

impl Render for Pad {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.embedded {
            return self.render_embedded(window, cx);
        }
        let style = Style::get(cx).clone();
        let layout = self.layout(window.viewport_size().width, cx);
        let column = self.column(window.viewport_size().width, cx);
        let line_age = self.line_age(window, cx);
        let touch_menu = self.render_touch_menu(cx);
        let thread_card = self.render_thread_card(column.editor, window, cx);
        let preview = self
            .preview_paint(window, cx)
            .filter(|_| thread_card.is_none());
        let link_menu = self.render_link_menu(&style, window, cx);
        let context_menu = self.render_context_menu(&style, window, cx);
        let footer = self.thread_footer(&style);
        let touch = touch::enabled(cx);
        // Touch mode: the panel over the page, and how far a pull has moved the page down.
        let panel = self.render_panel(window, cx);
        let pull = self.pull_offset(window, cx);
        let p = style.palette;
        let notice = self.notice.as_ref().map(|n| n.text.clone()).map(|text| {
            div()
                .w_full()
                .px(style.space.chrome)
                .py_2()
                .text_size(style.type_.small_size)
                .text_color(p.muted)
                .child(text)
        });
        let pad = self.edit_actions(
            div()
                .id("pad")
                .track_focus(&self.focus)
                .relative()
                .size_full()
                .flex()
                .flex_col()
                .bg(p.paper)
                .text_color(p.ink)
                .font_family(style.type_.body_family.clone())
                .text_size(style.type_.body_size)
                .line_height(relative(style.type_.line_height)),
            cx,
        );
        self.thread_actions(pad, cx)
            .on_action(cx.listener(|this, _: &Today, window, cx| this.go_today(window, cx)))
            .on_action(cx.listener(|this, _: &AskAbout, window, cx| this.start_thread(window, cx)))
            .on_action(cx.listener(|this, _: &QuickOpenFile, window, cx| {
                this.quick_open(quick_open::Mode::Files, window, cx)
            }))
            .on_action(cx.listener(|this, _: &SearchText, window, cx| {
                this.quick_open(quick_open::Mode::Text, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::NewNote, window, cx| {
                this.quick_open(quick_open::Mode::NewNote, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::ShowHistory, window, cx| {
                this.show_history(window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::HighlightYellow, window, cx| {
                this.highlight(Some(Colour::Yellow), window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::HighlightGreen, window, cx| {
                this.highlight(Some(Colour::Green), window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::HighlightBlue, window, cx| {
                this.highlight(Some(Colour::Blue), window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::HighlightPink, window, cx| {
                this.highlight(Some(Colour::Pink), window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::HighlightPurple, window, cx| {
                this.highlight(Some(Colour::Purple), window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::RemoveHighlight, window, cx| {
                this.highlight(None, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::OpenLink, window, cx| {
                this.follow_link(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::OpenLinkInNewWindow, window, cx| {
                this.follow_link(true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::CopyLinkAddress, window, cx| {
                this.copy_link_address(window, cx)
            }))
            .on_action(cx.listener(|this, _: &crate::RenameNote, window, cx| {
                this.rename_note(window, cx)
            }))
            .on_action(cx.listener(|_, _: &OpenFile, _, cx| cx.defer(windows::prompt_open)))
            // ⌘W: the window's file is let go of at once, free for another window to open.
            .when(touch, |d| {
                d.on_action(cx.listener(
                    |this, _: &crate::settings_page::OpenSettings, window, cx| {
                        this.open_settings(window, cx)
                    },
                ))
            })
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.close_doc(cx);
                this.close_cards(cx);
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &crate::MoveToTrash, window, cx| {
                this.move_to_trash(window, cx)
            }))
            .on_action(cx.listener(|this, _: &GoBack, window, cx| this.go_back(window, cx)))
            .on_action(cx.listener(|this, _: &GoForward, window, cx| this.go_forward(window, cx)))
            .on_action(
                cx.listener(|this, _: &PreviousDay, window, cx| this.step_day(false, window, cx)),
            )
            .on_action(cx.listener(|this, _: &NextDay, window, cx| this.step_day(true, window, cx)))
            .on_action(
                cx.listener(|this, _: &ToggleSidebar, window, cx| this.toggle_sidebar(window, cx)),
            )
            .on_action(cx.listener(|this, _: &ShowFiles, window, cx| {
                this.open_sidebar(View::Files, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowOutline, window, cx| {
                this.open_sidebar(View::Outline, true, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowThreads, window, cx| {
                this.open_sidebar(View::Threads, true, window, cx)
            }))
            .child(self.titlebar(&style, cx))
            .children(notice)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(touch, |row| row.relative().top(pull))
                    .children(self.sidebar().cloned().filter(|_| layout.sidebar))
                    .children(self.card.as_ref().map(|card| render_card(card, &style, cx)))
                    .when(self.card.is_none() && self.shown.is_none(), |row| {
                        row.child(
                            div()
                                .flex_1()
                                .flex()
                                .justify_center()
                                .pt(style.space.top)
                                .text_color(p.muted)
                                .child(if touch {
                                    "Pull down to open a file"
                                } else {
                                    "⌘P to open a file here"
                                }),
                        )
                    })
                    .when(self.card.is_none() && self.shown.is_some(), |row| {
                        row.child(
                            div()
                                .id("page")
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .flex()
                                .justify_center()
                                .px(style.space.side)
                                .pt(style.space.top)
                                .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                                    this.drop_files(paths.paths(), window, cx)
                                }))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, window, cx| {
                                        // A click in the page closes an open card.
                                        if this.thread_card().is_some() {
                                            this.close_card(window, cx);
                                        }
                                        this.focus_page(window, cx);
                                    }),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .ml(column.margin)
                                        .w(column.editor)
                                        .h_full()
                                        .child(self.editor.clone()),
                                )
                                .children(line_age.map(|(end, label)| {
                                    let end = end + self.body_start(cx);
                                    paint_line_age(self.editor.clone(), end, label, &style)
                                }))
                                .children(preview.map(|preview| {
                                    paint_image_preview(self.editor.clone(), preview, &style)
                                }))
                                .children(touch_menu)
                                .children(link_menu)
                                .children(context_menu.into_iter().flatten())
                                .children(self.paint_thread_dots(&style))
                                .children(self.paint_authors(&style, cx))
                                .children(thread_card)
                                .children(footer.map(|footer| {
                                    div()
                                        .absolute()
                                        .bottom_0()
                                        .left_0()
                                        .right_0()
                                        .flex()
                                        .justify_center()
                                        .bg(p.paper)
                                        .child(footer)
                                })),
                        )
                    }),
            )
            .children(self.render_pull_hint(pull, &style))
            .children(panel)
            .when(touch && self.quick_open.is_some(), |pad| {
                // A tap outside the picker closes it.
                pad.child(
                    div()
                        .id("picker-scrim")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| this.close_quick_open(window, cx)),
                        ),
                )
            })
            .children(self.quick_open.clone().map(|panel| {
                div()
                    .absolute()
                    .top(style.space.titlebar)
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(panel)
            }))
            .children(self.settings.clone().map(|page| {
                div()
                    .id("settings-sheet")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(page)
            }))
            .children(self.paint_probe.borrow().is_armed().then(|| {
                // Painted after the page, so its paint time is when the frame with the change
                // was drawn and handed to the GPU.
                let probe = self.paint_probe.clone();
                canvas(|_, _, _| (), move |_, _, _, _| probe.borrow_mut().painted())
                    .absolute()
                    .size_0()
            }))
            .children(touch.then(|| self.watch_pans(cx)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_faults_in_the_same_moment_get_files_of_their_own() {
        let at = Timestamp::from_second(1_760_000_000).unwrap();
        let (a, b) = (fault_name("w", at), fault_name("w", at));
        assert_ne!(a, b);
        assert!(a.starts_with("w-20251009T") && a.ends_with(".md"), "{a}");
    }
}
