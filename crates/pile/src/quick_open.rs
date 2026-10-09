//! ⌘P: quick open. One input, a list below: every file under the window's folder, fuzzy matched
//! on its label and path. Day pages read as "Thu 8 Oct 2026 · first line". ↑↓ move, Enter opens
//! here, ⌘Enter in a new window, Esc closes. The folder is listed off the UI thread; the input
//! works at once and the list fills in when the listing lands.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, HighlightStyle,
    IntoElement, KeyBinding, MouseButton, Pixels, Render, ScrollStrategy, Stateful, StyledText,
    Subscription, Task, UniformListScrollHandle, Window, div, px, uniform_list,
};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use pile_core::files::walk;
use pile_core::{Page, PileDir};

use crate::style::Style;

gpui_kit::actions!(
    quick_open,
    [
        /// ↓ / ⌃N: highlight the next row.
        SelectNext,
        /// ↑ / ⌃P: highlight the previous row.
        SelectPrevious,
        /// Enter: open the highlighted file in this window.
        OpenSelected,
        /// ⌘Enter: open the highlighted file in a new window.
        OpenInNewWindow,
        /// Esc: close quick open.
        Close,
    ]
);

/// The panel's key context.
pub const CONTEXT: &str = "QuickOpen";
/// Its input; bindings here beat the editor's own (`enter` → newline and so on).
const INPUT: &str = "QuickOpen > Input";
/// The most files listed from the folder.
const MAX_FILES: usize = 20_000;
/// The most rows shown.
const MAX_ROWS: usize = 50;
/// Rows visible before the list scrolls.
const VISIBLE_ROWS: f32 = 10.;
/// A day page's first line is cut to this many characters in its label.
const FIRST_LINE_CHARS: usize = 60;
const WIDTH: Pixels = px(560.);

/// Registers quick open's key bindings. Called from `crate::init`, after pile's own bindings.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(INPUT)),
        KeyBinding::new("ctrl-n", SelectNext, Some(INPUT)),
        KeyBinding::new("up", SelectPrevious, Some(INPUT)),
        KeyBinding::new("ctrl-p", SelectPrevious, Some(INPUT)),
        KeyBinding::new("enter", OpenSelected, Some(INPUT)),
        KeyBinding::new("cmd-enter", OpenInNewWindow, Some(INPUT)),
        KeyBinding::new("escape", Close, Some(INPUT)),
    ]);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickOpenEvent {
    /// Open `path` (absolute), here or in a new window.
    Open {
        path: PathBuf,
        new_window: bool,
    },
    Dismiss,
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

/// A listed row: the item and the bytes of its label that matched the query.
struct Row {
    item: usize,
    hits: Vec<Range<usize>>,
}

pub struct QuickOpen {
    input: Entity<InputState>,
    items: Vec<Item>,
    rows: Vec<Row>,
    selected: usize,
    /// Whether the full listing has landed.
    listed: bool,
    matcher: Matcher,
    scroll: UniformListScrollHandle,
    _listing: Task<()>,
    _input_events: Subscription,
}

impl QuickOpen {
    /// `root`: the window's folder (absolute). `pile`: to recognise and label day pages. `recent`:
    /// absolute paths opened recently in this window, most recent first (rank higher).
    pub fn new(
        root: PathBuf,
        pile: PileDir,
        recent: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Open a file…"));
        let input_events = cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
            }
        });
        let listing = cx.spawn(async move |this, cx| {
            // Recent files first, which is quick, so they're there before a big folder is walked.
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
        });
        Self {
            input,
            items: Vec::new(),
            rows: Vec::new(),
            selected: 0,
            listed: false,
            matcher: Matcher::new(Config::DEFAULT.match_paths()),
            scroll: UniformListScrollHandle::new(),
            _listing: listing,
            _input_events: input_events,
        }
    }

    /// What's listed now, in display order: (absolute path, label as shown).
    pub fn matches(&self) -> Vec<(PathBuf, String)> {
        self.rows
            .iter()
            .map(|row| {
                let item = &self.items[row.item];
                (item.path.clone(), item.label.clone())
            })
            .collect()
    }

    /// Index of the highlighted row.
    pub fn selected(&self) -> usize {
        self.selected
    }

    fn set_items(&mut self, items: Vec<Item>, listed: bool, cx: &mut Context<Self>) {
        let highlighted = self
            .rows
            .get(self.selected)
            .map(|r| self.items[r.item].path.clone());
        self.items = items;
        self.listed = listed;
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
    }

    /// Recomputes the rows for the current query and highlights the first.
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
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn select_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let last = self.rows.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(delta).min(last);
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn open(&mut self, row: usize, new_window: bool, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get(row) {
            cx.emit(QuickOpenEvent::Open {
                path: self.items[row.item].path.clone(),
                new_window,
            });
        }
    }

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let style = Style::get(cx);
        let p = style.palette;
        let height = row_height(style);
        let padding = style.space.chrome;
        range
            .filter_map(|ix| {
                let row = self.rows.get(ix)?;
                let item = &self.items[row.item];
                let text = StyledText::new(item.label.clone())
                    .with_highlights(label_highlights(item.quiet, &row.hits, p.muted, p.accent));
                Some(
                    div()
                        .id(ix)
                        .w_full()
                        .h(height)
                        .px(padding)
                        .flex()
                        .items_center()
                        .when(ix == self.selected, |d| d.bg(p.selection))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                            this.open(ix, event.modifiers().platform, cx)
                        }))
                        .child(div().min_w_0().truncate().child(text)),
                )
            })
            .collect()
    }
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

fn row_height(style: &Style) -> Pixels {
    style.type_.body_size * 2.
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

impl EventEmitter<QuickOpenEvent> for QuickOpen {}

impl Focusable for QuickOpen {
    /// The input's: focusing quick open puts the caret in it.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for QuickOpen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx);
        let p = style.palette;
        let height = row_height(style);
        let chrome = style.space.chrome;
        let empty = self.listed && self.rows.is_empty() && !self.input.read(cx).value().is_empty();
        let list = (!self.rows.is_empty()).then(|| {
            // A uniform list has no height of its own: size it to its rows, up to a screenful, and
            // keep it from being shrunk away (it scrolls, so its minimum height is zero). The
            // padding goes outside, so it doesn't eat into the rows.
            div().flex_none().py_1().child(
                uniform_list(
                    "quick-open-rows",
                    self.rows.len(),
                    cx.processor(|this, range, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .w_full()
                .h(height * (self.rows.len() as f32).min(VISIBLE_ROWS)),
            )
        });
        div()
            .key_context(CONTEXT)
            .w(WIDTH)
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
            .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.select_by(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.select_by(-1, cx)))
            .on_action(
                cx.listener(|this, _: &OpenSelected, _, cx| this.open(this.selected, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &OpenInNewWindow, _, cx| this.open(this.selected, true, cx)),
            )
            .on_action(cx.listener(|_, _: &Close, _, cx| cx.emit(QuickOpenEvent::Dismiss)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .px(chrome)
                    .py_2()
                    .when(list.is_some() || empty, |d| {
                        d.border_b_1().border_color(p.faint.opacity(0.5))
                    })
                    .child(Input::new(&self.input)),
            )
            .children(list)
            .when(empty, |d| {
                d.child(
                    div()
                        .px(chrome)
                        .py_2()
                        .text_size(style.type_.small_size)
                        .text_color(p.muted)
                        .child("No files match"),
                )
            })
    }
}
