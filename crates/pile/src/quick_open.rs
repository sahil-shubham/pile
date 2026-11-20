//! The picker, in five modes, each one input over a list:
//! - **Files** (⌘P, Vim `Space Space`): every file, fuzzy matched on its label and path. Day pages
//!   read as "Thu 8 Oct 2026 · first line". The folder is listed off the UI thread. When what's
//!   typed names no file, a last row makes a note of that name.
//! - **Text** (⌘⇧F, Vim `Space /`): the lines that contain what you type, newest files first
//!   (`pile_core::search`). Each keystroke stops the search before it; hits stream in as found
//!   and nothing else is held.
//! - **History** (⌘⇧H, Vim `Space h`): the moments in the page's history, newest first, the
//!   preview showing the page as it was then. Enter puts it back, as one edit ⌘Z takes back.
//! - **New note** (⌘N, Vim `Space n`): a name, then making the note in `notes/`, as `[[` does
//!   (`links::suggest`); notes the name already matches are listed too, so none is made twice.
//! - **Rename**: the page's new name, in its own folder.
//!
//! One input with the list below. ↓ (⌃N, ⌃J) goes from the input into the list and the preview of
//! the highlighted file opens below it; ↑ (⌃P, ⌃K) from the first row goes back to the input and
//! the preview folds away, as Sputlit's bar did. Enter opens the highlighted row (from the input,
//! the first), at its line in text mode; ⌘Enter opens it in a new window. Esc goes back to the
//! input, then closes.
//!
//! In touch mode (`crate::touch`) it's one column as wide as the window allows, rows a finger's
//! height, as many as fit above the keyboard, and no preview: a tap on a row opens it.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as Atomic};
use std::time::{Duration, SystemTime};

use futures::StreamExt;
use gpui_kit::ObjectFit;
use gpui_kit::base::input::{HighlightStyleResolver, Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle,
    Focusable, HighlightStyle, IntoElement, KeyBinding, MouseButton, Pixels, Render,
    ScrollStrategy, SharedString, Stateful, StyledText, Subscription, Task,
    UniformListScrollHandle, Window, div, ease_out_quint, img, px, uniform_list,
};
use jiff::{Timestamp, Zoned};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use pile_core::files::walk;
use pile_core::log::{Op, Record, Src, Target};
use pile_core::search::{Hit, search};
use pile_core::{Page, PileDir};

use crate::images::{self, Decoded};
use crate::links::{self, Action, Note, Wanted};
use crate::markdown::{Role, Roles, marks};
use crate::style::Style;
use crate::touch;

gpui_kit::actions!(
    quick_open,
    [
        /// ↓ / ⌃N / ⌃J: into the list from the input, then the next row.
        SelectNext,
        /// ↑ / ⌃P / ⌃K: the previous row; from the first, back to the input.
        SelectPrevious,
        /// Enter: open the highlighted file in this window.
        OpenSelected,
        /// ⌘Enter: open the highlighted file in a new window.
        OpenInNewWindow,
        /// Esc: back to the input; from the input, close.
        Close,
    ]
);

/// The panel's key context.
pub const CONTEXT: &str = "QuickOpen";
/// Its input; bindings here beat the editor's own (`enter` → newline and so on).
const INPUT: &str = "QuickOpen > Input";
/// The most files listed or searched.
const MAX_FILES: usize = 20_000;
/// The most rows shown in files mode.
const MAX_ROWS: usize = 50;
/// The most lines a text search collects before it stops.
const MAX_HITS: usize = 500;
/// A text search that hasn't filled the list after this long says it's searching.
const SLOW_SEARCH: Duration = Duration::from_millis(250);
/// Rows visible before the list scrolls.
const VISIBLE_ROWS: f32 = 8.;
/// A day page's first line is cut to this many characters in its label.
const FIRST_LINE_CHARS: usize = 60;
/// The list's width with the preview folded.
const WIDTH: Pixels = px(760.);
/// The panel's widest with the preview open beside the list, and the list's narrowest then.
const OPEN_WIDTH: Pixels = px(1280.);
const LIST_MIN: Pixels = px(320.);
/// Lines of the file the preview shows, and how many of them come before a hit's line.
const PREVIEW_LINES: usize = 18;
const PREVIEW_BEFORE: usize = 3;
/// A text hit's line is shown from its start if its first match is within this many characters;
/// otherwise from a little before the match, so the match is in view.
const MATCH_WITHIN: usize = 40;
const MATCH_LEAD: usize = 16;
/// The input row and the panel's borders, for fitting the preview in the window.
const INPUT_ROW: Pixels = px(56.);
/// The most of a file read for its preview.
const PREVIEW_BYTES: u64 = 256 * 1024;
/// How long the preview takes to open or fold away (Sputlit's bar: 100 ms, ease-out).
const UNFOLD: Duration = Duration::from_millis(120);
/// Typing this quickly runs one search, not one per key.
const SEARCH_DELAY: Duration = Duration::from_millis(30);
/// The most moments of a page's history listed.
const MAX_POINTS: usize = 500;
/// Edits closer together than this are one stretch of writing: one moment in the history.
pub(crate) const PAUSE_SECONDS: i64 = 120;

/// Registers the picker's key bindings. Called from `crate::init`, after pile's own bindings.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(INPUT)),
        KeyBinding::new("ctrl-n", SelectNext, Some(INPUT)),
        KeyBinding::new("ctrl-j", SelectNext, Some(INPUT)),
        KeyBinding::new("up", SelectPrevious, Some(INPUT)),
        KeyBinding::new("ctrl-p", SelectPrevious, Some(INPUT)),
        KeyBinding::new("ctrl-k", SelectPrevious, Some(INPUT)),
        KeyBinding::new("enter", OpenSelected, Some(INPUT)),
        KeyBinding::new("cmd-enter", OpenInNewWindow, Some(INPUT)),
        KeyBinding::new("escape", Close, Some(INPUT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Files,
    Text,
    History,
    NewNote,
    Rename,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenEvent {
    /// Open `path` (absolute), at `line` (1-based, in the file) if given, here or in a new
    /// window.
    Open {
        path: PathBuf,
        line: Option<usize>,
        new_window: bool,
    },
    /// Make a new note at `path` (absolute) and open it.
    Create {
        path: PathBuf,
    },
    /// Put the page's body back to `body`, as it was `when` ("at 14:02", "yesterday at 09:15").
    Restore {
        body: String,
        when: String,
    },
    /// Rename the page to `to` (absolute, in the same folder).
    Rename {
        to: PathBuf,
    },
    Dismiss,
}

/// What choosing a row does.
#[derive(Clone, Debug)]
enum Pick {
    Open(PathBuf, Option<usize>),
    Create(PathBuf),
    /// The moment at this index of `PageHistory::points`.
    Restore(usize),
    Rename(PathBuf),
}

/// A row of the history, new note and rename modes, and files mode's "New note" row.
struct Entry {
    label: String,
    quiet: usize,
    hits: Vec<Range<usize>>,
    pick: Pick,
}

/// The page whose history is listed, read off the UI thread.
struct PageHistory {
    path: PathBuf,
    pile: PileDir,
    id: String,
    /// A pile page: the editor shows its body, so the history is shown and restored as bodies.
    managed: bool,
    /// The body as it is now, to find where each moment differs from it.
    current: String,
    /// Newest first.
    points: Vec<Point>,
    /// More moments than `MAX_POINTS`; the oldest were left out.
    cut: bool,
}

/// A moment in a page's history: where writing paused, or a change from elsewhere.
struct Point {
    /// Its last record's sequence number, to find kept writing by.
    seq: u64,
    /// Its last record's index in `log::history`: the state after it (`Target::Record`).
    record: usize,
    label: String,
    quiet: usize,
    /// When, as a notice says it: "at 14:02", "yesterday at 09:15", "on Mon 12 Oct at 18:40".
    when: String,
}

/// A file that can be opened.
struct Item {
    path: PathBuf,
    /// Relative to the root, with `/` separators.
    rel: String,
    label: String,
    /// How many bytes at the start of `label` are secondary text: a path's folder, a day page's
    /// date.
    quiet: usize,
    modified: Option<SystemTime>,
    /// Position in the recent list, most recent first.
    recent: Option<usize>,
}

/// A listed file: the item and the bytes of its label that matched the query.
struct Row {
    item: usize,
    hits: Vec<Range<usize>>,
}

/// A text search hit as listed: "path:line  text", with the matches in it.
struct Found {
    path: PathBuf,
    line: usize,
    label: String,
    quiet: usize,
    hits: Vec<Range<usize>>,
}

/// One line of a preview: its 1-based number, its text and the runs of markdown roles in it.
struct PreviewLine {
    number: usize,
    text: SharedString,
    runs: Vec<(Range<usize>, Roles)>,
}

/// The highlighted file's opening lines, or the lines around a hit; an image as itself; any other
/// binary file as a note. In history mode, the page just after history record `record`, from the
/// first line that differs from now.
struct Preview {
    path: PathBuf,
    /// The hit's line (1-based), drawn highlighted.
    line: Option<usize>,
    record: Option<usize>,
    body: PreviewBody,
}

/// What the highlighted row previews.
enum Source {
    File(PathBuf, Option<usize>),
    /// The page just after this record of its history.
    State(Arc<PageHistory>, usize),
}

enum PreviewBody {
    Text(Vec<PreviewLine>),
    Image(Decoded),
    Note(SharedString),
}

/// What the preview shows, for tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    Text,
    /// Decoded width and height, in pixels.
    Image(u32, u32),
    Note(String),
}

impl Preview {
    /// The images to free when this preview goes: the image and its mosaic.
    fn into_images(self) -> Vec<Arc<gpui_kit::RenderImage>> {
        match self.body {
            PreviewBody::Image(decoded) => vec![decoded.image, decoded.mosaic],
            _ => Vec::new(),
        }
    }
}

/// Whether the preview is open, and if it's moving, which way (each move gets a new animation).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fold {
    Closed,
    Opening(u64),
    Closing(u64),
}

pub struct QuickOpen {
    mode: Mode,
    root: PathBuf,
    input: Entity<InputState>,
    items: Vec<Item>,
    rows: Vec<Row>,
    found: Vec<Found>,
    /// A new search's hits, gathered while the last query's stay on screen, until they fill the
    /// list or the search ends; then they replace them in one go, so the list doesn't flicker.
    incoming: Option<Vec<Found>>,
    /// The search has taken long enough to say so.
    slow: bool,
    /// The listed result is "nothing matches"; it stays up while the next search runs, so typing
    /// on past a miss doesn't flicker it.
    no_match: bool,
    selected: usize,
    /// Whether the highlight is in the list (and the preview open), rather than in the input.
    browsing: bool,
    fold: Fold,
    folds: u64,
    /// Whether the full listing has landed (files, new note), the search has finished (text) or
    /// the history has been read.
    done: bool,
    matcher: Matcher,
    scroll: UniformListScrollHandle,
    preview: Option<Preview>,
    _preview_load: Task<()>,
    /// The running search's stop flag.
    stop: Arc<AtomicBool>,
    _work: Task<()>,
    _input_events: Subscription,
    _release: Subscription,
    /// The rows of the history, new note and rename modes.
    entries: Vec<Entry>,
    /// Files mode's last row: making a note named what's typed.
    create: Option<Entry>,
    /// New note mode: the folder's notes, once listed.
    notes: Option<Vec<Note>>,
    /// History mode: the page and its moments, once read.
    history: Option<Arc<PageHistory>>,
    /// History mode: the moment to highlight once read (unsaved writing kept there).
    kept: Option<u64>,
    /// Rename mode: the file renamed.
    renaming: Option<PathBuf>,
    /// Why what's typed won't do (new note, rename), or what went wrong (history).
    trouble: Option<&'static str>,
}

impl QuickOpen {
    /// `root`: the window's folder (absolute). `pile`: to recognise and label day pages. `recent`:
    /// absolute paths opened recently in this window, most recent first (rank higher in files
    /// mode). For files, text and new note modes; history and rename have their own.
    pub fn new(
        mode: Mode,
        root: PathBuf,
        pile: PileDir,
        recent: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = match mode {
            Mode::Files => "Open a file…",
            Mode::Text => "Search the text of every file…",
            Mode::NewNote => "Name the new note…",
            Mode::History | Mode::Rename => {
                unreachable!("opened with QuickOpen::history or QuickOpen::rename")
            }
        };
        let mut this = Self::empty(mode, root.clone(), placeholder, window, cx);
        this._work = match mode {
            Mode::Files => list(root, pile, recent, cx),
            Mode::NewNote => list_notes(root, cx),
            _ => Task::ready(()),
        };
        this.done = mode == Mode::Text;
        this
    }

    /// History mode on the file at `path`, whose body is `current` now. `kept`: a moment to
    /// highlight, holding writing the notice said was kept there.
    pub fn history(
        path: PathBuf,
        pile: PileDir,
        current: String,
        kept: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut this = Self::empty(Mode::History, root, "Find a moment…", window, cx);
        this.kept = kept;
        this._work = cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move { read_history(path, pile, current) })
                .await;
            let _ = this.update(cx, |this, cx| this.set_history(read, cx));
        });
        this
    }

    /// Rename mode on the file at `path`: its name, all selected, to type over.
    pub fn rename(path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let root = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut this = Self::empty(Mode::Rename, root, "New name…", window, cx);
        let name = rename_stem(&path).to_owned();
        this.renaming = Some(path);
        this.done = true;
        this.input.update(cx, |input, cx| {
            input.set_value(name, window, cx);
            input.select_all(window, cx);
        });
        this
    }

    fn empty(
        mode: Mode,
        root: PathBuf,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let input_events = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query_changed(cx);
            }
        });
        // The previewed image's texture is freed when the picker closes.
        let release = cx.on_release_in(window, |this: &mut Self, window, cx| {
            for image in this
                .preview
                .take()
                .map(Preview::into_images)
                .unwrap_or_default()
            {
                cx.drop_image(image, Some(window));
            }
        });
        Self {
            mode,
            root,
            input,
            items: Vec::new(),
            rows: Vec::new(),
            found: Vec::new(),
            incoming: None,
            slow: false,
            no_match: false,
            selected: 0,
            browsing: false,
            fold: Fold::Closed,
            folds: 0,
            done: false,
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            scroll: UniformListScrollHandle::new(),
            preview: None,
            _preview_load: Task::ready(()),
            stop: Arc::new(AtomicBool::new(false)),
            _work: Task::ready(()),
            _input_events: input_events,
            _release: release,
            entries: Vec::new(),
            create: None,
            notes: None,
            history: None,
            kept: None,
            renaming: None,
            trouble: None,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// What's listed now, in display order: (absolute path, label as shown). A moment of the
    /// history is listed with the page's path.
    pub fn matches(&self) -> Vec<(PathBuf, String)> {
        match self.mode {
            Mode::Files => self
                .rows
                .iter()
                .map(|row| {
                    let item = &self.items[row.item];
                    (item.path.clone(), item.label.clone())
                })
                .chain(
                    self.create
                        .iter()
                        .map(|e| (self.pick_path(&e.pick), e.label.clone())),
                )
                .collect(),
            Mode::Text => self
                .found
                .iter()
                .map(|f| (f.path.clone(), f.label.clone()))
                .collect(),
            Mode::History | Mode::NewNote | Mode::Rename => self
                .entries
                .iter()
                .map(|e| (self.pick_path(&e.pick), e.label.clone()))
                .collect(),
        }
    }

    fn pick_path(&self, pick: &Pick) -> PathBuf {
        match pick {
            Pick::Open(path, _) | Pick::Create(path) | Pick::Rename(path) => path.clone(),
            Pick::Restore(_) => self
                .history
                .as_ref()
                .map(|h| h.path.clone())
                .unwrap_or_default(),
        }
    }

    /// Index of the highlighted row (the first while the highlight is in the input).
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Whether the highlight is in the list, with the preview open.
    pub fn browsing(&self) -> bool {
        self.browsing
    }

    /// What the panel says under the list or in place of it: nothing matches, (only after a
    /// while) searching, why a name won't do, or that the history is cut.
    pub fn note(&self, cx: &App) -> Option<&'static str> {
        if self.trouble.is_some() {
            return self.trouble;
        }
        let typed = !self.input.read(cx).value().trim().is_empty();
        if self.mode == Mode::History && self.done {
            let history = self.history.as_ref()?;
            return match self.len() {
                0 if history.points.is_empty() => Some("Nothing in this page's history yet"),
                0 => Some("No moments match"),
                _ if history.cut && !typed => Some("Only the latest 500 moments are listed"),
                _ => None,
            };
        }
        if self.len() > 0 || !typed {
            return None;
        }
        match self.mode {
            Mode::Files if self.done => Some("No files match"),
            Mode::Text if self.no_match => Some("No lines match"),
            Mode::Text if self.slow => Some("Searching…"),
            _ => None,
        }
    }

    /// The previewed text file and its first shown line, once loaded.
    pub fn previewed(&self) -> Option<(PathBuf, usize)> {
        let preview = self.preview.as_ref()?;
        let PreviewBody::Text(lines) = &preview.body else {
            return None;
        };
        Some((preview.path.clone(), lines.first()?.number))
    }

    /// The lines the preview shows, once loaded.
    pub fn preview_text(&self) -> Option<Vec<String>> {
        let PreviewBody::Text(lines) = &self.preview.as_ref()?.body else {
            return None;
        };
        Some(lines.iter().map(|l| l.text.to_string()).collect())
    }

    /// The previewed file and what its preview shows, once loaded.
    pub fn preview_kind(&self) -> Option<(PathBuf, PreviewKind)> {
        let preview = self.preview.as_ref()?;
        let kind = match &preview.body {
            PreviewBody::Text(_) => PreviewKind::Text,
            PreviewBody::Image(d) => PreviewKind::Image(d.width, d.height),
            PreviewBody::Note(note) => PreviewKind::Note(note.to_string()),
        };
        Some((preview.path.clone(), kind))
    }

    fn len(&self) -> usize {
        match self.mode {
            Mode::Files => self.rows.len() + usize::from(self.create.is_some()),
            Mode::Text => self.found.len(),
            Mode::History | Mode::NewNote | Mode::Rename => self.entries.len(),
        }
    }

    /// What choosing row `row` does.
    fn pick(&self, row: usize) -> Option<Pick> {
        match self.mode {
            Mode::Files => match self.rows.get(row) {
                Some(r) => Some(Pick::Open(self.items[r.item].path.clone(), None)),
                None => self
                    .create
                    .as_ref()
                    .filter(|_| row == self.rows.len())
                    .map(|e| e.pick.clone()),
            },
            Mode::Text => self
                .found
                .get(row)
                .map(|f| Pick::Open(f.path.clone(), Some(f.line))),
            Mode::History | Mode::NewNote | Mode::Rename => {
                self.entries.get(row).map(|e| e.pick.clone())
            }
        }
    }

    /// What the highlighted row previews: a file (at a line), or a moment of the page's history.
    fn source(&self, row: usize) -> Option<Source> {
        match self.pick(row)? {
            Pick::Open(path, line) => Some(Source::File(path, line)),
            Pick::Restore(at) => {
                let history = self.history.clone()?;
                let record = history.points.get(at)?.record;
                Some(Source::State(history, record))
            }
            Pick::Create(_) | Pick::Rename(_) => None,
        }
    }

    fn query_changed(&mut self, cx: &mut Context<Self>) {
        self.trouble = None;
        match self.mode {
            Mode::Files => self.refilter(cx),
            Mode::Text => self.research(cx),
            Mode::History => self.filter_points(cx),
            Mode::NewNote => self.suggest(cx),
            Mode::Rename => self.check_rename(cx),
        }
        self.load_preview(cx);
    }

    /// Lists the history once read, highlighting the kept moment if there is one.
    fn set_history(&mut self, read: std::io::Result<PageHistory>, cx: &mut Context<Self>) {
        self.done = true;
        match read {
            Ok(history) => self.history = Some(Arc::new(history)),
            Err(_) => self.trouble = Some("Couldn't read this page's history"),
        }
        self.filter_points(cx);
        let kept = self
            .kept
            .take()
            .zip(self.history.as_ref())
            .and_then(|(seq, h)| {
                // The moment holding it: the oldest that's at or after it.
                h.points.iter().rposition(|p| p.seq >= seq)
            });
        if let Some(at) = kept {
            self.selected = at;
            self.scroll.scroll_to_item(at, ScrollStrategy::Center);
            self.set_browsing(true, cx);
        }
        self.load_preview(cx);
    }

    /// The moments whose label has what's typed, newest first, the matched characters marked.
    fn filter_points(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value();
        let Some(history) = self.history.clone() else {
            return;
        };
        let pattern = Pattern::parse(&query, CaseMatching::Smart, Normalization::Smart);
        let typed = !query.trim().is_empty();
        let mut buf = Vec::new();
        let mut indices = Vec::new();
        self.entries = history
            .points
            .iter()
            .enumerate()
            .filter_map(|(at, point)| {
                indices.clear();
                let hits = if typed {
                    pattern.indices(
                        Utf32Str::new(&point.label, &mut buf),
                        &mut self.matcher,
                        &mut indices,
                    )?;
                    byte_ranges(&point.label, &mut indices)
                } else {
                    Vec::new()
                };
                Some(Entry {
                    label: point.label.clone(),
                    quiet: point.quiet,
                    hits,
                    pick: Pick::Restore(at),
                })
            })
            .collect();
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// New note mode's rows, as `[[` lists them (`links::suggest`): making the note first, then
    /// the notes the name matches. Until the folder is listed nothing new is offered, so a note
    /// that's there isn't made twice. Before a name is typed there's nothing to list: `[[` offers
    /// recent notes there, but here Enter would open one of them instead of making a note.
    fn suggest(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value().to_string();
        let suggestions = if query.trim().is_empty() {
            Vec::new()
        } else {
            links::suggest(
                &query,
                None,
                &self.root,
                self.notes.as_deref(),
                &mut self.matcher,
            )
        };
        let mut make = Vec::new();
        let mut open = Vec::new();
        for suggestion in suggestions {
            match suggestion.action {
                Action::Create { path, .. } => make.push(Entry {
                    label: format!("New note “{}”", rename_stem(&path)),
                    quiet: 0,
                    hits: Vec::new(),
                    pick: Pick::Create(path),
                }),
                Action::Link { path, .. } => open.push(Entry {
                    quiet: suggestion.detail.rfind('/').map_or(0, |i| i + 1),
                    label: suggestion.detail,
                    hits: Vec::new(),
                    pick: Pick::Open(path, None),
                }),
                Action::Invalid(why) => self.trouble = Some(why),
            }
        }
        make.extend(open);
        self.entries = make;
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Rename mode's one row, renaming to what's typed, or why it won't do.
    fn check_rename(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        let Some(from) = self.renaming.as_ref() else {
            return;
        };
        let query = self.input.read(cx).value();
        let name = query.trim();
        if name != rename_stem(from) {
            match links::check_name(name) {
                Err(why) => self.trouble = Some(why),
                Ok(()) => {
                    let to = renamed(from, name);
                    // Only another file is in the way: on the Mac a name in another case is
                    // this very file.
                    let taken = std::fs::symlink_metadata(&to).is_ok()
                        && !to
                            .to_string_lossy()
                            .eq_ignore_ascii_case(&from.to_string_lossy());
                    if taken {
                        self.trouble = Some("A file has that name already");
                    } else {
                        self.entries.push(Entry {
                            label: format!("Rename to “{name}”"),
                            quiet: 0,
                            hits: Vec::new(),
                            pick: Pick::Rename(to),
                        });
                    }
                }
            }
        }
        self.selected = 0;
        cx.notify();
    }

    fn set_items(&mut self, items: Vec<Item>, done: bool, cx: &mut Context<Self>) {
        let highlighted = self
            .rows
            .get(self.selected)
            .map(|r| self.items[r.item].path.clone());
        self.items = items;
        self.done = done;
        self.refilter(cx);
        // The highlighted file stays highlighted when the full listing lands.
        if let Some(at) = highlighted.and_then(|path| {
            self.rows
                .iter()
                .position(|r| self.items[r.item].path == path)
        }) {
            self.selected = at;
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
        self.load_preview(cx);
    }

    /// Recomputes the file rows for the current query and highlights the first.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).value();
        let items = &self.items;
        self.rows = if query.trim().is_empty() {
            let mut order: Vec<usize> = (0..items.len()).collect();
            order.sort_by(|&a, &b| by_recency(&items[a], &items[b]));
            order.truncate(MAX_ROWS);
            order
                .into_iter()
                .map(|item| Row {
                    item,
                    hits: Vec::new(),
                })
                .collect()
        } else {
            let pattern = Pattern::parse(&query, CaseMatching::Smart, Normalization::Smart);
            let matcher = &mut self.matcher;
            let mut buf = Vec::new();
            let mut scored: Vec<(u32, usize)> = items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    let label = pattern.score(Utf32Str::new(&item.label, &mut buf), matcher);
                    let path = (item.rel != item.label)
                        .then(|| pattern.score(Utf32Str::new(&item.rel, &mut buf), matcher))
                        .flatten();
                    label.max(path).map(|score| (score, i))
                })
                .collect();
            let order = |a: &(u32, usize), b: &(u32, usize)| {
                b.0.cmp(&a.0)
                    .then_with(|| by_recency(&items[a.1], &items[b.1]))
            };
            if scored.len() > MAX_ROWS {
                scored.select_nth_unstable_by(MAX_ROWS, order);
                scored.truncate(MAX_ROWS);
            }
            scored.sort_by(order);
            let mut indices = Vec::new();
            scored
                .into_iter()
                .map(|(_, i)| {
                    let label = &items[i].label;
                    indices.clear();
                    let _ = pattern.indices(Utf32Str::new(label, &mut buf), matcher, &mut indices);
                    Row {
                        item: i,
                        hits: byte_ranges(label, &mut indices),
                    }
                })
                .collect()
        };
        self.create = self.new_note_row(query.trim());
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Files mode's last row, making a note named `name` in `notes/`: once the folder is listed,
    /// when no file has that name and it can be a note's name.
    fn new_note_row(&self, name: &str) -> Option<Entry> {
        if !self.done || name.is_empty() || links::check_name(name).is_err() {
            return None;
        }
        let named = |item: &Item| {
            let path = &item.path;
            [path.file_stem(), path.file_name()]
                .into_iter()
                .flatten()
                .any(|n| n.to_string_lossy().eq_ignore_ascii_case(name))
        };
        if self.items.iter().any(named) {
            return None;
        }
        let path = links::path_for(&Wanted::Note(name.to_owned()), None, &self.root)?;
        if std::fs::symlink_metadata(&path).is_ok() {
            return None;
        }
        Some(Entry {
            label: format!("New note “{name}”"),
            quiet: 0,
            hits: Vec::new(),
            pick: Pick::Create(path),
        })
    }

    /// Stops the running search and starts one for the current query. The last query's hits stay
    /// until the new ones are ready (`incoming`).
    fn research(&mut self, cx: &mut Context<Self>) {
        self.stop.store(true, Atomic::Relaxed);
        let query = self.input.read(cx).value().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        self.slow = false;
        if query.trim().is_empty() {
            self.incoming = None;
            self.done = true;
            self.found.clear();
            self.no_match = false;
            self.selected = 0;
            self._work = Task::ready(());
            cx.notify();
            return;
        }
        self.incoming = Some(Vec::new());
        self.done = false;
        let root = self.root.clone();
        self._work = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_DELAY).await;
            let (tx, mut rx) = futures::channel::mpsc::unbounded::<Hit>();
            let searching = stop.clone();
            cx.background_spawn(async move {
                search(&root, &query, MAX_FILES, &searching, |hit| {
                    tx.unbounded_send(hit).is_ok()
                });
            })
            .detach();
            // Only a slow search says it's searching; a quick one would just flash it.
            let flag = stop.clone();
            let weak = this.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(SLOW_SEARCH).await;
                if !flag.load(Atomic::Relaxed) {
                    let _ = weak.update(cx, |this, cx| {
                        if this.incoming.is_some() && !this.done {
                            this.slow = true;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
            while let Some(first) = rx.next().await {
                let mut batch = vec![first];
                while let Ok(hit) = rx.try_recv() {
                    batch.push(hit);
                }
                let more = this
                    .update(cx, |this, cx| this.add_hits(batch, cx))
                    .unwrap_or(false);
                if !more {
                    stop.store(true, Atomic::Relaxed);
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.done = true;
                this.slow = false;
                this.show_incoming(cx);
                cx.notify();
            });
        });
    }

    /// Adds streamed hits; false once there are enough.
    fn add_hits(&mut self, hits: Vec<Hit>, cx: &mut Context<Self>) -> bool {
        let into = self.incoming.as_mut().unwrap_or(&mut self.found);
        for hit in hits {
            if into.len() >= MAX_HITS {
                break;
            }
            let prefix = format!("{}:{}  ", hit.rel.display(), hit.line);
            let quiet = prefix.len();
            let (text, matches) = in_view(&hit.text, &hit.matches);
            into.push(Found {
                path: hit.path,
                line: hit.line,
                hits: matches
                    .iter()
                    .map(|m| m.start + quiet..m.end + quiet)
                    .collect(),
                label: prefix + text.as_str(),
                quiet,
            });
        }
        let gathered = into.len();
        if self
            .incoming
            .as_ref()
            .is_some_and(|hits| hits.len() >= VISIBLE_ROWS as usize)
        {
            self.show_incoming(cx);
        }
        cx.notify();
        gathered < MAX_HITS
    }

    /// Replaces the listed hits with the new search's, highlighting the first.
    fn show_incoming(&mut self, cx: &mut Context<Self>) {
        let Some(hits) = self.incoming.take() else {
            return;
        };
        self.no_match = hits.is_empty();
        self.found = hits;
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load_preview(cx);
    }

    fn select_next(&mut self, cx: &mut Context<Self>) {
        if self.len() == 0 {
            return;
        }
        if self.browsing {
            self.select(self.selected + 1, cx);
        } else {
            self.set_browsing(true, cx);
        }
    }

    fn select_previous(&mut self, cx: &mut Context<Self>) {
        if !self.browsing {
            return;
        }
        if self.selected == 0 {
            self.set_browsing(false, cx);
        } else {
            self.select(self.selected - 1, cx);
        }
    }

    fn select(&mut self, row: usize, cx: &mut Context<Self>) {
        let row = row.min(self.len().saturating_sub(1));
        if row != self.selected {
            self.selected = row;
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            self.load_preview(cx);
        }
        cx.notify();
    }

    /// Moves the highlight into the list (the preview opens) or back to the input (it folds).
    fn set_browsing(&mut self, browsing: bool, cx: &mut Context<Self>) {
        if self.browsing == browsing {
            return;
        }
        self.browsing = browsing;
        self.folds += 1;
        let id = self.folds;
        self.fold = if browsing {
            Fold::Opening(id)
        } else {
            Fold::Closing(id)
        };
        if browsing {
            self.load_preview(cx);
        } else {
            // Drawn until it has folded away.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(UNFOLD).await;
                let _ = this.update(cx, |this, cx| {
                    if this.fold == Fold::Closing(id) {
                        this.fold = Fold::Closed;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// Reads the highlighted row's preview off the UI thread: only that file, only its start; or
    /// the page as it was at the highlighted moment.
    fn load_preview(&mut self, cx: &mut Context<Self>) {
        if !self.browsing || touch::enabled(cx) {
            self._preview_load = Task::ready(());
            return;
        }
        let Some(source) = self.source(self.selected) else {
            // A row that makes or renames something has nothing to show.
            self._preview_load = Task::ready(());
            for image in self
                .preview
                .take()
                .map(Preview::into_images)
                .unwrap_or_default()
            {
                cx.drop_image(image, None);
            }
            return;
        };
        let shown = self.preview.as_ref().is_some_and(|p| match &source {
            Source::File(path, line) => p.record.is_none() && p.path == *path && p.line == *line,
            Source::State(_, record) => p.record == Some(*record),
        });
        if shown {
            return;
        }
        self._preview_load = cx.spawn(async move |this, cx| {
            let preview = cx
                .background_spawn(async move {
                    match source {
                        Source::File(path, line) => read_preview(path, line),
                        Source::State(history, record) => Some(history.preview(record)),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // One image's texture at a time: the last one's is freed as the next shows.
                let old = std::mem::replace(&mut this.preview, preview);
                for image in old.map(Preview::into_images).unwrap_or_default() {
                    cx.drop_image(image, None);
                }
                cx.notify();
            });
        });
    }

    fn open(&mut self, row: usize, new_window: bool, cx: &mut Context<Self>) {
        match self.pick(row) {
            Some(Pick::Open(path, line)) => cx.emit(QuickOpenEvent::Open {
                path,
                line,
                new_window,
            }),
            Some(Pick::Create(path)) => cx.emit(QuickOpenEvent::Create { path }),
            Some(Pick::Rename(to)) => cx.emit(QuickOpenEvent::Rename { to }),
            Some(Pick::Restore(at)) => self.restore(at, cx),
            None => {}
        }
    }

    /// Reads the page as it was at moment `at` off the UI thread, then asks for it back.
    fn restore(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(history) = self.history.clone() else {
            return;
        };
        let Some(point) = history.points.get(at) else {
            return;
        };
        let (record, when) = (point.record, point.when.clone());
        self._work = cx.spawn(async move |this, cx| {
            let body = cx
                .background_spawn(async move { history.body_at(record) })
                .await;
            let _ = this.update(cx, |this, cx| match body {
                Ok(Some(body)) => cx.emit(QuickOpenEvent::Restore { body, when }),
                _ => {
                    this.trouble = Some("Couldn't read the page as it was then");
                    cx.notify();
                }
            });
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        if self.browsing {
            self.set_browsing(false, cx);
        } else {
            cx.emit(QuickOpenEvent::Dismiss);
        }
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let style = Style::get(cx);
        let p = style.palette;
        let height = row_height(style, touch::enabled(cx));
        let padding = style.space.chrome;
        range
            .filter_map(|ix| {
                let (label, quiet, hits) = match self.mode {
                    Mode::Files => match self.rows.get(ix) {
                        Some(row) => {
                            let item = &self.items[row.item];
                            (&item.label, item.quiet, &row.hits)
                        }
                        None => {
                            let entry = self.create.as_ref()?;
                            (&entry.label, entry.quiet, &entry.hits)
                        }
                    },
                    Mode::Text => {
                        let found = self.found.get(ix)?;
                        (&found.label, found.quiet, &found.hits)
                    }
                    Mode::History | Mode::NewNote | Mode::Rename => {
                        let entry = self.entries.get(ix)?;
                        (&entry.label, entry.quiet, &entry.hits)
                    }
                };
                let text = StyledText::new(crate::private::shown(label, cx))
                    .with_highlights(label_highlights(quiet, hits, p.muted, p.accent));
                // Only a row you've moved to is highlighted; from the input, Enter still opens
                // the first.
                let highlighted = self.browsing && ix == self.selected;
                Some(
                    div()
                        .id(ix)
                        .debug_selector(|| format!("picker row {ix}"))
                        .w_full()
                        .h(height)
                        .px(padding)
                        .flex()
                        .items_center()
                        .when(highlighted, |d| d.bg(p.selection))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.open(ix, event.modifiers().platform, cx)
                        }))
                        .child(div().min_w_0().truncate().child(text)),
                )
            })
            .collect()
    }

    /// The preview, beside the list: it opens to the right, widening the panel (and growing to
    /// `tall`), and folds back the same way.
    fn render_preview(&self, style: &Style, room: Room, cx: &App) -> Option<impl IntoElement> {
        let (opening, id) = match self.fold {
            Fold::Closed => return None,
            Fold::Opening(id) => (true, id),
            Fold::Closing(id) => (false, id),
        };
        let p = style.palette;
        let line_height = preview_line_height(style);
        let resolver = style.markdown();
        let content = div()
            .w(room.preview)
            .flex()
            .flex_col()
            .py(style.space.chrome)
            .text_size(style.type_.body_size * 0.85)
            .line_height(line_height);
        // Laid out at its full width from the start, so the text doesn't rewrap as it opens.
        let content = match self.preview.as_ref().map(|p| (p, &p.body)) {
            None => content,
            Some((preview, PreviewBody::Text(lines))) => {
                content.children(lines.iter().map(|PreviewLine { number, text, runs }| {
                    let styled = StyledText::new(crate::private::shown(text, cx)).with_highlights(
                        runs.iter()
                            .map(|(range, roles)| (range.clone(), style_of(*roles, &resolver)))
                            .collect::<Vec<_>>(),
                    );
                    div()
                        .px(style.space.chrome)
                        .min_h(line_height)
                        .when(Some(*number) == preview.line, |d| {
                            d.bg(p.selection.opacity(0.5))
                        })
                        .child(styled)
                }))
            }
            // Fitted within the open preview, never larger than decoded, centered.
            Some((_, PreviewBody::Image(decoded))) => content
                .h(room.tall)
                .px(style.space.chrome)
                .items_center()
                .justify_center()
                .child(
                    img(decoded.shown(crate::private::is_on(cx)))
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::ScaleDown),
                ),
            Some((_, PreviewBody::Note(note))) => content.child(
                div()
                    .px(style.space.chrome)
                    .text_color(p.muted)
                    .child(note.clone()),
            ),
        };
        Some(
            div()
                .flex_none()
                .overflow_hidden()
                .border_l_1()
                .border_color(p.faint.opacity(0.5))
                .child(content)
                .with_animation(
                    ("preview-fold", id),
                    Animation::new(UNFOLD).with_easing(ease_out_quint()),
                    move |el, t| {
                        let open = if opening { t } else { 1. - t };
                        el.w(room.preview * open)
                            .h(room.list_height + (room.tall - room.list_height) * open)
                    },
                ),
        )
    }
}

/// Lists the folder for files mode: recent files first, which is quick, so they're there before
/// a big folder is walked.
fn list(
    root: PathBuf,
    pile: PileDir,
    recent: Vec<PathBuf>,
    cx: &mut Context<QuickOpen>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let (r, p, rec) = (root.clone(), pile.clone(), recent.clone());
        let first = cx
            .background_spawn(async move { list_recent(&r, &p, &rec, &HashSet::new()) })
            .await;
        if this
            .update(cx, |this, cx| this.set_items(first, false, cx))
            .is_err()
        {
            return;
        }
        let all = cx
            .background_spawn(async move { list_all(&root, &pile, &recent) })
            .await;
        let _ = this.update(cx, |this, cx| this.set_items(all, true, cx));
    })
}

/// Lists the folder's notes for new note mode, off the UI thread.
fn list_notes(root: PathBuf, cx: &mut Context<QuickOpen>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        let notes = cx
            .background_spawn(async move { links::list_notes(&root) })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.notes = Some(notes);
            this.done = true;
            this.query_changed(cx);
        });
    })
}

/// A file's name as renaming shows it: a Markdown file's without `.md`, any other's whole.
fn rename_stem(path: &Path) -> &str {
    let name = if is_md(path) {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.and_then(|n| n.to_str()).unwrap_or_default()
}

/// Where renaming `from` to `name` puts it: the same folder, a Markdown file still `.md`.
fn renamed(from: &Path, name: &str) -> PathBuf {
    if is_md(from) {
        from.with_file_name(format!("{name}.md"))
    } else {
        from.with_file_name(name)
    }
}

fn is_md(path: &Path) -> bool {
    path.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("md"))
}

/// Who changed the page in a stretch of its history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    You,
    Agent,
    /// Another program changed the file.
    Outside,
    /// Your writing on another device, merged in.
    Device,
}

impl Who {
    fn name(self) -> &'static str {
        match self {
            Who::You => "You",
            Who::Agent => "Agent",
            Who::Outside => "Outside pile",
            Who::Device => "Another device",
        }
    }
}

/// Changes to a page with no pause between them: writing, one change from outside, one merge.
#[derive(Debug, PartialEq, Eq)]
struct Stretch {
    /// The state at its end: its last record's sequence number and index in the history.
    seq: u64,
    record: usize,
    at: Timestamp,
    who: Who,
    /// Characters added and removed.
    added: usize,
    removed: usize,
}

/// The stretches of a page's history (`log::history`), oldest first. Your writing and an agent's
/// run on while each edit comes within `PAUSE_SECONDS` of the last; a change from outside pile
/// and a merge from another device are each a stretch of their own.
fn stretches(records: &[Record]) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let (seq, who, ops) = match record {
            Record::Edit { s, src, ops, .. } => {
                let who = match src {
                    Src::Agent => Who::Agent,
                    Src::Ext => Who::Outside,
                    _ => Who::You,
                };
                (*s, who, ops)
            }
            Record::Merge { s, ops, .. } => (*s, Who::Device, ops),
            _ => continue,
        };
        let Some(at) = record.timestamp() else {
            continue;
        };
        let added: usize = ops.iter().map(|op| op.text.chars().count()).sum();
        let removed: usize = ops.iter().map(removed_chars).sum();
        match out.last_mut() {
            Some(last)
                if last.who == who
                    && matches!(who, Who::You | Who::Agent)
                    && at.as_second() - last.at.as_second() < PAUSE_SECONDS =>
            {
                last.seq = seq;
                last.record = index;
                last.at = at;
                last.added += added;
                last.removed += removed;
            }
            _ => out.push(Stretch {
                seq,
                record: index,
                at,
                who,
                added,
                removed,
            }),
        }
    }
    out
}

/// How many characters an op took out: what it carries of them, else its byte range's length.
fn removed_chars(op: &Op) -> usize {
    op.removed
        .as_ref()
        .map_or(op.to - op.from, |text| text.chars().count())
}

impl Stretch {
    /// The moment as listed: "Today 14:02  You +120 −30", the time quiet.
    fn point(&self, now: &Zoned) -> Point {
        let (when, phrase) = when(self.at, now);
        let mut label = format!("{when}  {}", self.who.name());
        let quiet = when.len();
        if self.added > 0 {
            label += &format!(" +{}", self.added);
        }
        if self.removed > 0 {
            label += &format!(" −{}", self.removed);
        }
        Point {
            seq: self.seq,
            record: self.record,
            label,
            quiet,
            when: phrase,
        }
    }
}

/// When `at` was, as listed ("Today 14:02", "Yesterday 09:15", "Mon 12 Oct 18:40", with the
/// year when it isn't this one) and as a sentence says it ("at 14:02", "yesterday at 09:15",
/// "on Mon 12 Oct at 18:40").
pub(crate) fn when(at: Timestamp, now: &Zoned) -> (String, String) {
    let local = at.to_zoned(now.time_zone().clone());
    let time = local.strftime("%H:%M").to_string();
    let date = local.date();
    if date == now.date() {
        (format!("Today {time}"), format!("at {time}"))
    } else if now.date().yesterday().is_ok_and(|y| y == date) {
        (format!("Yesterday {time}"), format!("yesterday at {time}"))
    } else {
        let day = if date.year() == now.date().year() {
            local.strftime("%a %-d %b").to_string()
        } else {
            local.strftime("%a %-d %b %Y").to_string()
        };
        (format!("{day} {time}"), format!("on {day} at {time}"))
    }
}

/// Reads the history of the page at `path` (the same document `Doc` writes: `doc::doc_id`),
/// whose body is `current` now.
fn read_history(path: PathBuf, pile: PileDir, current: String) -> std::io::Result<PageHistory> {
    let text = std::fs::read_to_string(&path)?;
    let id = pile_core::doc::doc_id(&Page::parse(&text), &path, &pile);
    let managed = pile_core::doc::body_start(&text) > 0;
    let records = pile_core::log::history(&pile.private(), pile.writer(), &id)?;
    let stretches = stretches(&records);
    let now = pile_core::time::now();
    let points = stretches
        .iter()
        .rev()
        .take(MAX_POINTS)
        .map(|s| s.point(&now))
        .collect();
    Ok(PageHistory {
        path,
        pile,
        id,
        managed,
        current,
        points,
        cut: stretches.len() > MAX_POINTS,
    })
}

impl PageHistory {
    /// The page's body (a plain file's whole text) just after history record `record`; `None`
    /// before it had any.
    fn body_at(&self, record: usize) -> std::io::Result<Option<String>> {
        let state = pile_core::log::state_at(
            &self.pile.private(),
            self.pile.writer(),
            &self.id,
            Target::Record(record),
        )?;
        Ok(state.map(|(_, text)| {
            if self.managed {
                Page::parse(&text).body().to_owned()
            } else {
                text
            }
        }))
    }

    /// The page just after history record `record`, from a little before the first line that
    /// differs from now (highlighted).
    fn preview(&self, record: usize) -> Preview {
        let (line, body) = match self.body_at(record) {
            Ok(Some(body)) => {
                let line = first_difference(&body, &self.current);
                (line, PreviewBody::Text(text_lines(&body, line)))
            }
            Ok(None) => (
                None,
                PreviewBody::Note("Nothing was written here yet".into()),
            ),
            Err(e) => (
                None,
                PreviewBody::Note(format!("Couldn't read the page as it was then: {e}").into()),
            ),
        };
        Preview {
            path: self.path.clone(),
            line,
            record: Some(record),
            body,
        }
    }
}

/// The first line (1-based) of `old` that isn't as in `now`; `None` if they're the same. When
/// `old` is `now` cut short, its last line.
fn first_difference(old: &str, now: &str) -> Option<usize> {
    if old == now {
        return None;
    }
    let lines = old.split_inclusive('\n').count().max(1);
    let same = old
        .split_inclusive('\n')
        .zip(now.split_inclusive('\n'))
        .take_while(|(a, b)| a == b)
        .count();
    Some((same + 1).min(lines))
}

/// What to preview of `path`: an image decoded; the lines from the top, or from a little before
/// `line`; or, for any other binary file, a note saying so.
fn read_preview(path: PathBuf, line: Option<usize>) -> Option<Preview> {
    use std::io::Read;
    let preview = |body| {
        Some(Preview {
            path: path.clone(),
            line,
            record: None,
            body,
        })
    };
    if images::is_image(&path) {
        return preview(match images::decode(&path) {
            Ok(decoded) => PreviewBody::Image(decoded),
            Err(e) => PreviewBody::Note(format!("Can't show this image: {e}").into()),
        });
    }
    let mut bytes = Vec::new();
    let mut file = std::fs::File::open(&path).ok()?;
    (&mut file)
        .take(PREVIEW_BYTES)
        .read_to_end(&mut bytes)
        .ok()?;
    let text = match std::str::from_utf8(&bytes) {
        _ if bytes[..bytes.len().min(8192)].contains(&0) => None,
        Ok(text) => Some(text),
        // A character cut by the read's end is fine; anything else isn't text.
        Err(e) if e.error_len().is_none() && bytes.len() as u64 == PREVIEW_BYTES => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()
        }
        Err(_) => None,
    };
    let Some(text) = text else {
        let size = file.metadata().map_or(bytes.len() as u64, |m| m.len());
        return preview(PreviewBody::Note(
            format!("Binary file · {}", crate::pad::human_size(size)).into(),
        ));
    };
    preview(PreviewBody::Text(text_lines(text, line)))
}

/// The lines of `text` a preview shows: from the top, or from a little before `line`.
fn text_lines(text: &str, line: Option<usize>) -> Vec<PreviewLine> {
    // Roles over the whole start of the file, so a code block or frontmatter above the shown
    // lines still colours them.
    let roles = marks(text);
    let first = line.map_or(1, |l| l.saturating_sub(PREVIEW_BEFORE).max(1));
    let mut at = 0;
    let mut lines = Vec::new();
    for (i, raw) in text.split_inclusive('\n').enumerate() {
        let number = i + 1;
        let start = at;
        at += raw.len();
        if number < first {
            continue;
        }
        if lines.len() >= PREVIEW_LINES {
            break;
        }
        let shown = raw.trim_end_matches(['\n', '\r']);
        let runs = role_runs(&roles[start..start + shown.len()]);
        lines.push(PreviewLine {
            number,
            text: shown.to_owned().into(),
            runs,
        });
    }
    lines
}

/// A hit's line as listed: without its indent, and starting a little before the first match when
/// that would otherwise be past `MATCH_WITHIN` characters, so the match shows in the row.
fn in_view(text: &str, matches: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let indent = text.len() - text.trim_start().len();
    let first = matches.first().map_or(indent, |m| m.start.max(indent));
    let chars_before = text[indent..first].chars().count();
    let (start, lead) = if chars_before <= MATCH_WITHIN {
        (indent, "")
    } else {
        let skip = chars_before - MATCH_LEAD;
        let at = text[indent..]
            .char_indices()
            .nth(skip)
            .map_or(first, |(i, _)| indent + i);
        (at, "…")
    };
    let shown = format!("{lead}{}", &text[start..]);
    let matches = matches
        .iter()
        .filter(|m| m.start >= start)
        .map(|m| m.start - start + lead.len()..m.end - start + lead.len())
        .collect();
    (shown, matches)
}

/// Runs of equal roles, skipping plain text.
fn role_runs(roles: &[Roles]) -> Vec<(Range<usize>, Roles)> {
    let mut out: Vec<(Range<usize>, Roles)> = Vec::new();
    for (i, r) in roles.iter().enumerate() {
        match out.last_mut() {
            Some((range, last)) if *last == *r && range.end == i => range.end = i + 1,
            _ if r.is_empty() => {}
            _ => out.push((i..i + 1, *r)),
        }
    }
    out
}

/// The style of text with `roles`, layered in `Role::ALL`'s order. A link's syntax (`[`, `<`) is
/// in the link's role as well as the marker's: it stays quiet, without the link's underline.
fn style_of(roles: Roles, resolver: &dyn HighlightStyleResolver) -> HighlightStyle {
    let mut style = Role::ALL
        .iter()
        .filter(|role| roles.has(**role))
        .filter_map(|role| resolver.style(role.name()))
        .fold(HighlightStyle::default(), HighlightStyle::highlight);
    if roles.has(Role::Marker) {
        style.underline = None;
    }
    style
}

/// Recent files first, in recent order; then newest modified first.
fn by_recency(a: &Item, b: &Item) -> Ordering {
    let recent = |i: &Item| i.recent.unwrap_or(usize::MAX);
    recent(a)
        .cmp(&recent(b))
        .then_with(|| b.modified.cmp(&a.modified))
}

/// Byte ranges in `text` of the matched characters at `chars` (nucleo's char indices).
fn byte_ranges(text: &str, chars: &mut Vec<u32>) -> Vec<Range<usize>> {
    chars.sort_unstable();
    chars.dedup();
    let mut wanted = chars.iter().copied().peekable();
    let mut out: Vec<Range<usize>> = Vec::new();
    for (n, (at, c)) in text.char_indices().enumerate() {
        if wanted.peek() != Some(&(n as u32)) {
            continue;
        }
        wanted.next();
        let end = at + c.len_utf8();
        match out.last_mut() {
            Some(last) if last.end == at => last.end = end,
            _ => out.push(at..end),
        }
    }
    out
}

/// The label's colours: matched characters in `accent`, the secondary prefix in `muted`.
fn label_highlights(
    quiet: usize,
    hits: &[Range<usize>],
    muted: gpui_kit::Hsla,
    accent: gpui_kit::Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let mut out = Vec::new();
    let mut at = 0;
    for hit in hits {
        if at < hit.start.min(quiet) {
            out.push((at..hit.start.min(quiet), HighlightStyle::color(muted)));
        }
        out.push((hit.clone(), HighlightStyle::color(accent)));
        at = hit.end;
    }
    if at < quiet {
        out.push((at..quiet, HighlightStyle::color(muted)));
    }
    out
}

fn row_height(style: &Style, touch: bool) -> Pixels {
    if touch {
        touch::ROW
    } else {
        style.type_.body_size * 2.
    }
}

/// An item for the file at `rel` under `root`. Day pages are read for their first line.
fn item(
    root: &Path,
    pile: &PileDir,
    recent: &[PathBuf],
    rel: &Path,
    modified: Option<SystemTime>,
) -> Item {
    let path = root.join(rel);
    let rel = rel.to_string_lossy().into_owned();
    let (label, quiet) = match pile.day_of(&path) {
        Some(date) => {
            let date = date.strftime("%a %-d %b %Y").to_string();
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let page = Page::parse(&text);
            let first = page.first_line();
            if first.is_empty() {
                (date, 0)
            } else {
                let prefix = format!("{date} · ");
                let quiet = prefix.len();
                (prefix + &truncate(first, FIRST_LINE_CHARS), quiet)
            }
        }
        None => {
            let quiet = rel.rfind('/').map_or(0, |i| i + 1);
            (rel.clone(), quiet)
        }
    };
    Item {
        recent: recent.iter().position(|r| *r == path),
        path,
        rel,
        label,
        quiet,
        modified,
    }
}

fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some(_) => {
            let cut = text
                .char_indices()
                .nth(max - 1)
                .map_or(text.len(), |(i, _)| i);
            format!("{}…", text[..cut].trim_end())
        }
        None => text.to_owned(),
    }
}

/// The recent files that are files under `root` and not in `skip` (relative paths).
fn list_recent(
    root: &Path,
    pile: &PileDir,
    recent: &[PathBuf],
    skip: &HashSet<PathBuf>,
) -> Vec<Item> {
    recent
        .iter()
        .filter_map(|path| {
            let rel = path.strip_prefix(root).ok()?;
            let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
            (!skip.contains(rel)).then(|| item(root, pile, recent, rel, meta.modified().ok()))
        })
        .collect()
}

/// Every file under `root`, plus recent files the walk leaves out (hidden ones, say).
fn list_all(root: &Path, pile: &PileDir, recent: &[PathBuf]) -> Vec<Item> {
    let entries = walk(root, MAX_FILES);
    let seen: HashSet<PathBuf> = entries.iter().map(|e| e.path.clone()).collect();
    let mut items: Vec<Item> = entries
        .iter()
        .map(|e| item(root, pile, recent, &e.path, e.modified))
        .collect();
    items.extend(list_recent(root, pile, recent, &seen));
    items
}

impl Drop for QuickOpen {
    fn drop(&mut self) {
        self.stop.store(true, Atomic::Relaxed);
    }
}

impl EventEmitter<QuickOpenEvent> for QuickOpen {}

impl Focusable for QuickOpen {
    /// The input's: focusing the picker puts the caret in it.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for QuickOpen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let touch = touch::enabled(cx);
        let height = row_height(&style, touch);
        let chrome = style.space.chrome;
        let rows = self.len();
        let room = Room::new(&style, window.viewport_size(), rows, touch);
        let note = self.note(cx);
        // Built before the list, which needs the context mutably.
        let preview = self
            .render_preview(&style, room, cx)
            .filter(|_| !touch)
            .map(IntoElement::into_any_element);
        let body = (rows > 0).then(|| {
            // A uniform list has no height of its own: size it to its rows, up to a screenful, and
            // keep it from being shrunk away (it scrolls, so its minimum height is zero). The
            // padding goes outside, so it doesn't eat into the rows.
            let list = div().flex_none().py_1().child(
                uniform_list(
                    "quick-open-rows",
                    rows,
                    cx.processor(|this, range, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .w_full()
                .h(height * (rows as f32).min(room.visible)),
            );
            // The list narrows as the preview opens beside it.
            let list = match self.fold {
                Fold::Closed => list.w(room.list_closed).into_any_element(),
                Fold::Opening(id) | Fold::Closing(id) => {
                    let opening = matches!(self.fold, Fold::Opening(_));
                    list.with_animation(
                        ("list-fold", id),
                        Animation::new(UNFOLD).with_easing(ease_out_quint()),
                        move |el, t| {
                            let open = if opening { t } else { 1. - t };
                            el.w(room.list_closed + (room.list_open - room.list_closed) * open)
                        },
                    )
                    .into_any_element()
                }
            };
            div()
                .flex()
                .flex_row()
                .items_start()
                .child(list)
                .children(preview)
        });
        div()
            .key_context(CONTEXT)
            .min_w(room.list_closed)
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(p.paper)
            .text_color(p.ink)
            .text_size(style.type_.body_size)
            .border_1()
            .border_color(p.faint.opacity(0.6))
            .rounded_md()
            .shadow_lg()
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select_next(cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.select_previous(cx)))
            .on_action(
                cx.listener(|this, _: &OpenSelected, _, cx| this.open(this.selected, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenInNewWindow, _, cx| this.open(this.selected, true, cx)),
            )
            .on_action(cx.listener(|this, _: &Close, _, cx| this.close(cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w_full()
                    .px(chrome)
                    .py_2()
                    .when(body.is_some() || note.is_some(), |d| {
                        d.border_b_1().border_color(p.faint.opacity(0.5))
                    })
                    .child(Input::new(&self.input)),
            )
            .children(body)
            .children(note.map(|note| {
                div()
                    .px(chrome)
                    .py_2()
                    .text_size(style.type_.small_size)
                    .text_color(p.muted)
                    .child(note)
            }))
    }
}

/// The panel's sizes for this window: the list's width with the preview folded and open, the
/// preview's width, the rows shown before the list scrolls, and the heights of the list and of
/// the open preview. In touch mode the list keeps its width and the rows fit in the window.
#[derive(Clone, Copy)]
struct Room {
    list_closed: Pixels,
    list_open: Pixels,
    preview: Pixels,
    visible: f32,
    list_height: Pixels,
    tall: Pixels,
}

impl Room {
    fn new(style: &Style, viewport: gpui_kit::Size<Pixels>, rows: usize, touch: bool) -> Self {
        let margin = if touch {
            style.space.chrome
        } else {
            style.space.side
        };
        let total = (viewport.width - margin * 2.).min(OPEN_WIDTH).max(px(0.));
        let list_closed = WIDTH.min(total);
        let list_open = if touch {
            list_closed
        } else {
            (total * 0.42).max(LIST_MIN).min(WIDTH).min(total)
        };
        let height = row_height(style, touch);
        // Below the input, with a margin at the bottom like the ones at the sides.
        let below = viewport.height - style.space.titlebar - margin - INPUT_ROW;
        let visible = if touch {
            (below / height).floor().max(1.)
        } else {
            VISIBLE_ROWS
        };
        let list_height = height * (rows as f32).min(visible) + px(8.);
        // The open preview's height: its lines, within the window, and never shorter than the
        // list.
        let tall = (preview_line_height(style) * PREVIEW_LINES as f32 + style.space.chrome * 2.)
            .min(below)
            .max(list_height);
        Room {
            list_closed,
            list_open,
            preview: (total - list_open).max(px(0.)),
            visible,
            list_height,
            tall,
        }
    }
}

fn preview_line_height(style: &Style) -> Pixels {
    style.type_.body_size * style.type_.line_height * 0.85
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn a_listed_hit_shows_its_match() {
        let line = format!("    {} bank account", "word ".repeat(20));
        let start = line.find("bank").unwrap();
        let (text, matches) = in_view(&line, &[start..start + 4]);
        assert!(text.starts_with('…'));
        assert_eq!(&text[matches[0].clone()], "bank");
        assert!(text[..matches[0].start].chars().count() <= MATCH_LEAD + 1);

        let (text, matches) = in_view("    near bank", &[9..13]);
        assert_eq!((text.as_str(), matches), ("near bank", vec![5..9]));
    }

    fn edit(s: u64, t: &str, src: Src, text: &str) -> Record {
        Record::Edit {
            s,
            t: t.into(),
            t0: t.into(),
            src,
            ops: vec![Op {
                from: 0,
                to: 0,
                text: text.into(),
                removed: None,
            }],
            h: String::new(),
        }
    }

    #[test]
    fn a_moment_is_where_writing_paused_or_a_change_came_from_elsewhere() {
        let records = [
            edit(1, "2026-10-08T09:00:00Z", Src::Key, "ab"),
            edit(2, "2026-10-08T09:01:30Z", Src::Paste, "cde"),
            // A pause.
            edit(3, "2026-10-08T09:10:00Z", Src::Key, "f"),
            edit(4, "2026-10-08T09:10:10Z", Src::Ext, "gh"),
            edit(5, "2026-10-08T09:10:20Z", Src::Agent, "i"),
            Record::Merge {
                s: 5,
                t: "2026-10-08T09:10:30Z".into(),
                v: Vec::new(),
                ops: Vec::new(),
                h: String::new(),
            },
        ];
        let got: Vec<(u64, Who, usize)> = stretches(&records)
            .into_iter()
            .map(|s| (s.seq, s.who, s.added))
            .collect();
        assert_eq!(
            got,
            [
                (2, Who::You, 5),
                (3, Who::You, 1),
                (4, Who::Outside, 2),
                (5, Who::Agent, 1),
                (5, Who::Device, 0),
            ]
        );
    }

    #[test]
    fn a_moment_says_when_in_words_a_person_uses() {
        let now: Zoned = "2026-10-20T15:00:00[Europe/London]".parse().unwrap();
        let at = |s: &str| s.parse::<Zoned>().unwrap().timestamp();
        assert_eq!(
            when(at("2026-10-20T14:02:00[Europe/London]"), &now),
            ("Today 14:02".into(), "at 14:02".into())
        );
        assert_eq!(
            when(at("2026-10-19T09:15:00[Europe/London]"), &now),
            ("Yesterday 09:15".into(), "yesterday at 09:15".into())
        );
        assert_eq!(
            when(at("2026-10-12T18:40:00[Europe/London]"), &now),
            ("Mon 12 Oct 18:40".into(), "on Mon 12 Oct at 18:40".into())
        );
        assert_eq!(
            when(at("2025-10-13T18:40:00[Europe/London]"), &now).0,
            "Mon 13 Oct 2025 18:40"
        );
    }
}
