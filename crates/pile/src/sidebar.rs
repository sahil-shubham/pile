//! The sidebar: the window's folder as a tree (Files) and the current document's headings
//! (Outline). Driven from the keyboard: ↑↓ move, → opens a folder, ← closes it or goes to the
//! parent, ↩ opens or jumps, Esc hands focus back. Folders are listed when first opened and again
//! whenever the current document or its text changes, if they changed on disk since, so new pages
//! show up. It redraws only when a row it shows changes. In touch mode it fills the panel it's in
//! (`crate::pad`), with rows and tabs a finger can hit.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui_kit::base::Scrollbar;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, EventEmitter, FocusHandle, Focusable, FontWeight, IntoElement, KeyBinding,
    MouseButton, Render, ScrollHandle, SharedString, Window, actions, div, px,
};
use pile_core::PileDir;
use pile_markdown::Text;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::icon::{Icon, icon};
use crate::style::Style;
use crate::touch;

/// The sidebar's key context.
pub const CONTEXT: &str = "Sidebar";

actions!(
    sidebar,
    [
        /// ↑: the row above.
        SelectPrev,
        /// ↓: the row below.
        SelectNext,
        /// →: open the folder, or step into it if it's open.
        Expand,
        /// ←: close the folder, or step out to the parent.
        Collapse,
        /// ↩: open the file, open or close the folder, or jump to the heading.
        Confirm,
        /// Esc: back to the page.
        Dismiss,
    ]
);

/// Registers the sidebar's key bindings. Called from `crate::init`, after pile's own bindings.
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("right", Expand, Some(CONTEXT)),
        KeyBinding::new("left", Collapse, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm, Some(CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Files,
    Outline,
    Threads,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SidebarEvent {
    /// Open this file (absolute path).
    Open(PathBuf),
    /// Move to this byte offset in the text given to `set_current`.
    Jump(usize),
    /// Open this thread's card.
    Thread(String),
    /// Escape: give focus back to the page.
    Dismiss,
}

/// A thread about the page shown, as the Threads tab lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadItem {
    pub id: String,
    /// What it's about: the first line of its text, or "A spot".
    pub label: SharedString,
    /// When it started: a time today, a date before.
    pub when: SharedString,
    /// Its text is gone from the page.
    pub removed: bool,
}

/// One entry of a listed folder.
#[derive(Clone, Debug, PartialEq)]
struct Item {
    /// Absolute.
    path: PathBuf,
    name: SharedString,
    is_dir: bool,
}

/// A folder's entries as last read.
struct Listing {
    items: Vec<Item>,
    /// The folder's modification time just before they were read: entries made, removed or
    /// renamed in it since change it. `None` (unknown, or too recent to trust, `SETTLED`) reads
    /// it again next time.
    stamp: Option<SystemTime>,
}

/// How old a folder's modification time must be for an unchanged one to mean unchanged entries:
/// a change within the file system's timestamp granularity of the last read (two seconds on
/// FAT) could keep the same time.
const SETTLED: Duration = Duration::from_secs(2);

/// A visible row of the Files tree.
#[derive(Clone, Debug)]
struct FileRow {
    item: Item,
    depth: usize,
    /// What the row says: the name, with a trailing `/` for a folder, or a nested stem's part
    /// of its name (`.work` under `2026-10-29.md`). Made when the tree is built, not per frame.
    label: SharedString,
    mark: Mark,
    /// A quiet word after the name: what the pile's `agent/` folder is for (`AGENT_NOTE`).
    note: Option<&'static str>,
}

/// What the sidebar says after `agent/`: the folder the agent keeps its skills in, and the notes
/// it writes when you tell it something about pile.
pub const AGENT_NOTE: &str = "the agent's skills and notes";

/// What a Files row shows in its disclosure gutter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// A page: nothing.
    None,
    /// A folder, or a day page with stems, closed or open.
    Closed,
    Open,
    /// A file that isn't a page.
    Image,
    File,
}

impl Mark {
    fn opens(self) -> bool {
        matches!(self, Mark::Closed | Mark::Open)
    }
}

/// The pages a stem nests under, nearest first: `days/2026-10-29.work.md` and then
/// `days/2026-10-29.md` for `days/2026-10-29.work.agenda.md`; nothing for any other file.
fn day_pages(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    let dir = path.parent();
    let mut rest = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| crate::pad::week::note_of(n).is_some_and(|(_, page)| !page))
        .map(|n| &n[..n.len() - ".md".len()]);
    std::iter::from_fn(move || {
        let (head, _) = rest?.rsplit_once('.')?;
        rest = Some(head);
        Some(dir?.join(format!("{head}.md")))
    })
}

#[derive(Clone, Debug)]
struct Heading {
    level: usize,
    text: SharedString,
    /// Byte offset of the heading's first line.
    offset: usize,
}

pub struct Sidebar {
    root: PathBuf,
    pile: PileDir,
    view: View,
    /// Folder listings, by absolute folder path; filled when a folder is first opened.
    listed: HashMap<PathBuf, Listing>,
    expanded: HashSet<PathBuf>,
    /// The tree as shown: `root`'s entries and every open folder's, depth first.
    files: Vec<FileRow>,
    file_sel: usize,
    current: Option<PathBuf>,
    /// The current document's body, which the outline is read from.
    body: Text,
    /// The headings of `body`, once read: only while the Outline shows (`outline`).
    headings: Vec<Heading>,
    outlined: bool,
    outline_sel: usize,
    threads: Vec<ThreadItem>,
    thread_sel: usize,
    focus: FocusHandle,
    files_scroll: ScrollHandle,
    outline_scroll: ScrollHandle,
    threads_scroll: ScrollHandle,
}

impl Sidebar {
    /// `root`: the window's folder (absolute). `pile`: to recognise the pile's `days/` folder.
    pub fn new(root: PathBuf, pile: PileDir, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            root,
            pile,
            view: View::Files,
            listed: HashMap::new(),
            expanded: HashSet::new(),
            files: Vec::new(),
            file_sel: 0,
            current: None,
            body: Text::new(),
            headings: Vec::new(),
            outlined: true,
            outline_sel: 0,
            threads: Vec::new(),
            thread_sel: 0,
            focus: cx.focus_handle(),
            files_scroll: ScrollHandle::new(),
            outline_scroll: ScrollHandle::new(),
            threads_scroll: ScrollHandle::new(),
        };
        let root = this.root.clone();
        this.list(&root, false);
        this.rebuild();
        this
    }

    pub fn view(&self) -> View {
        self.view
    }

    pub fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.outline();
        self.reveal_selected();
        cx.notify();
    }

    /// The document now shown in the window (absolute path, or None) and its body (markdown) for
    /// the outline, as it's opened and after edits. Highlights it in Files and expands its
    /// ancestor folders so it's visible. Redraws only if a row changed.
    pub fn set_current(&mut self, path: Option<PathBuf>, body: Text, cx: &mut Context<Self>) {
        let selected = (self.file_sel, self.outline_sel);
        // Listings may be stale (a new day page, a file saved elsewhere): list again what's
        // shown, after an edit only folders changed since.
        let recheck = path.is_some() && self.current == path;
        // Open day pages (with stems) are in `expanded` too, but have no listing of their own.
        let shown: Vec<PathBuf> = std::iter::once(self.root.clone())
            .chain(
                self.expanded
                    .iter()
                    .filter(|p| self.listed.contains_key(*p))
                    .cloned(),
            )
            .collect();
        let mut files = false;
        for dir in shown {
            files |= self.list(&dir, recheck);
        }
        if let Some(path) = &path
            && let Ok(rel) = path.strip_prefix(&self.root)
        {
            let mut dir = self.root.clone();
            if let Some(parent) = rel.parent() {
                for part in parent.components() {
                    dir.push(part);
                    // An open folder was listed above.
                    if self.expanded.insert(dir.clone()) {
                        self.list(&dir, false);
                        files = true;
                    }
                }
            }
        }
        // A stem's day page (and a stem's stem's stem) opens so its row is visible.
        if let Some(path) = &path
            && let Some(dir) = path.parent()
        {
            for page in day_pages(path) {
                let listed = self
                    .listed
                    .get(dir)
                    .is_some_and(|l| l.items.iter().any(|i| i.path == page));
                if listed && self.expanded.insert(page) {
                    files = true;
                }
            }
        }
        if files {
            self.rebuild();
        }
        let mut changed = files || self.current != path;
        self.current = path;
        if let Some(ix) = self.current.as_ref().and_then(|p| self.row_of(p)) {
            self.file_sel = ix;
        }
        self.body = body;
        self.outlined = false;
        changed |= self.outline();
        changed |= (self.file_sel, self.outline_sel) != selected;
        // Scrolled out of view, the selected row comes back at once, as with any change.
        changed |= self.selected_out_of_view();
        self.reveal_selected();
        if changed {
            cx.notify();
        }
    }

    /// Reads the headings of the body if the Outline shows and they aren't read yet. Returns
    /// whether its rows changed (where a heading starts isn't shown).
    fn outline(&mut self) -> bool {
        if self.view != View::Outline || self.outlined {
            return false;
        }
        self.outlined = true;
        let headings = headings(&self.body.to_string());
        let same = headings.len() == self.headings.len()
            && headings
                .iter()
                .zip(&self.headings)
                .all(|(a, b)| a.level == b.level && a.text == b.text);
        self.headings = headings;
        self.outline_sel = self.outline_sel.min(self.headings.len().saturating_sub(1));
        !same
    }

    /// The threads about the page shown, newest first.
    pub fn set_threads(&mut self, threads: Vec<ThreadItem>, cx: &mut Context<Self>) {
        if self.threads != threads {
            self.threads = threads;
            self.thread_sel = self.thread_sel.min(self.threads.len().saturating_sub(1));
            cx.notify();
        }
    }

    /// Visible rows of the active view as shown, for tests: Files rows are
    /// `"  ".repeat(depth) + label`, the label being the name with a trailing `/` for folders,
    /// and a day's stem nested under its page by its part of the name (`  .work` under
    /// `2026-10-29.md`, `    .agenda` under that); Outline rows are
    /// `"  ".repeat(level - 1) + heading text`. The gutter's icons are `row_marks`.
    pub fn rows(&self) -> Vec<String> {
        match self.view {
            View::Files => self
                .files
                .iter()
                .map(|r| format!("{}{}", "  ".repeat(r.depth), r.label))
                .collect(),
            View::Outline => self
                .headings
                .iter()
                .map(|h| format!("{}{}", "  ".repeat(h.level - 1), h.text))
                .collect(),
            View::Threads => self
                .threads
                .iter()
                .map(|t| {
                    let removed = if t.removed { " · text removed" } else { "" };
                    format!("{} · {}{removed}", t.label, t.when)
                })
                .collect(),
        }
    }

    /// The quiet word after each Files row's name, if it has one (`AGENT_NOTE`).
    pub fn row_notes(&self) -> Vec<Option<&'static str>> {
        self.files.iter().map(|r| r.note).collect()
    }

    /// What each Files row shows in its disclosure gutter, for tests: `"closed"` or `"open"` for
    /// a folder or a day page with stems, `"image"` or `"file"` for a file that isn't a page,
    /// `None` for a page.
    pub fn row_marks(&self) -> Vec<Option<&'static str>> {
        self.files
            .iter()
            .map(|r| match r.mark {
                Mark::None => None,
                Mark::Closed => Some("closed"),
                Mark::Open => Some("open"),
                Mark::Image => Some("image"),
                Mark::File => Some("file"),
            })
            .collect()
    }

    /// Index of the highlighted row in the active view.
    pub fn selected(&self) -> usize {
        match self.view {
            View::Files => self.file_sel,
            View::Outline => self.outline_sel,
            View::Threads => self.thread_sel,
        }
    }

    fn row_count(&self) -> usize {
        match self.view {
            View::Files => self.files.len(),
            View::Outline => self.headings.len(),
            View::Threads => self.threads.len(),
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        let ix = ix.min(self.row_count().saturating_sub(1));
        match self.view {
            View::Files => self.file_sel = ix,
            View::Outline => self.outline_sel = ix,
            View::Threads => self.thread_sel = ix,
        }
        self.reveal_selected();
        cx.notify();
    }

    fn reveal_selected(&self) {
        match self.view {
            View::Files => self.files_scroll.scroll_to_item(self.file_sel),
            View::Outline => self.outline_scroll.scroll_to_item(self.outline_sel),
            View::Threads => self.threads_scroll.scroll_to_item(self.thread_sel),
        }
    }

    /// Whether bringing the selected row into view (`reveal_selected`) would scroll its list,
    /// going by where the rows were last drawn (as GPUI's `scroll_to_item` does).
    fn selected_out_of_view(&self) -> bool {
        let (scroll, ix) = match self.view {
            View::Files => (&self.files_scroll, self.file_sel),
            View::Outline => (&self.outline_scroll, self.outline_sel),
            View::Threads => (&self.threads_scroll, self.thread_sel),
        };
        let Some(row) = scroll.bounds_for_item(ix) else {
            return false;
        };
        let (list, offset) = (scroll.bounds(), scroll.offset().y);
        if row.size.height > list.size.height {
            offset != list.top() - row.top()
        } else {
            row.top() + offset < list.top() || row.bottom() + offset > list.bottom()
        }
    }

    /// Lists `dir` from disk, unless `recheck` and it hasn't changed since it was last listed. In
    /// the pile's `days/` folder files go newest first. Returns whether its entries changed.
    fn list(&mut self, dir: &Path, recheck: bool) -> bool {
        let stamp = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
        if recheck && stamp.is_some() && self.listed.get(dir).is_some_and(|l| l.stamp == stamp) {
            return false;
        }
        let mut items: Vec<Item> = pile_core::files::children(dir)
            .unwrap_or_default()
            .into_iter()
            .map(|e| Item {
                name: e.path.to_string_lossy().into_owned().into(),
                path: dir.join(&e.path),
                is_dir: e.is_dir,
            })
            .collect();
        if dir == self.pile.days() {
            let first_file = items.iter().position(|i| !i.is_dir).unwrap_or(items.len());
            items[first_file..].reverse();
        }
        let stamp = stamp.filter(|t| t.elapsed().is_ok_and(|age| age >= SETTLED));
        let changed = self.listed.get(dir).is_none_or(|l| l.items != items);
        self.listed
            .insert(dir.to_path_buf(), Listing { items, stamp });
        changed
    }

    /// Recomputes the visible tree, keeping the selection on the same entry (or the nearest
    /// shown day page or folder above it, if its page or folder was closed).
    fn rebuild(&mut self) {
        let selected = self.files.get(self.file_sel).map(|r| r.item.path.clone());
        let mut rows = Vec::new();
        self.push_rows(&self.root, 0, &mut rows);
        self.files = rows;
        self.file_sel = selected
            .and_then(|p| {
                self.row_of(&p)
                    .or_else(|| day_pages(&p).find_map(|page| self.row_of(&page)))
                    .or_else(|| p.ancestors().find_map(|a| self.row_of(a)))
            })
            .unwrap_or(0)
            .min(self.files.len().saturating_sub(1));
    }

    /// `dir`'s rows, and its open folders' and day pages', depth first. A day's stems
    /// (`2026-10-29.work.md`) nest under its page (`2026-10-29.md`), a stem's own stems under
    /// it, in the order the week view gives them (`week::order`). A stem whose page isn't there
    /// (yet: a stem can be made before its day's page) stays a row of its own, by its full name,
    /// where the folder lists it, so it's never hidden.
    fn push_rows(&self, dir: &Path, depth: usize, rows: &mut Vec<FileRow>) {
        let Some(listing) = self.listed.get(dir) else {
            return;
        };
        let items = &listing.items;
        // Built when the tree is, never per frame: which item each stem nests under.
        let by_name: HashMap<&str, usize> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| !i.is_dir && crate::pad::week::note_of(&i.name).is_some())
            .map(|(ix, i)| (i.name.as_ref(), ix))
            .collect();
        let mut stems: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut nested = vec![false; items.len()];
        if !by_name.is_empty() {
            for (ix, item) in items.iter().enumerate().filter(|(_, i)| !i.is_dir) {
                let parent = day_pages(&item.path).find_map(|page| {
                    page.file_name()
                        .and_then(|n| n.to_str())
                        .and_then(|n| by_name.get(n).copied())
                });
                if let Some(parent) = parent {
                    stems.entry(parent).or_default().push(ix);
                    nested[ix] = true;
                }
            }
            for children in stems.values_mut() {
                children.sort_by(|&a, &b| crate::pad::week::order(&items[a].name, &items[b].name));
            }
        }
        for ix in (0..items.len()).filter(|&ix| !nested[ix]) {
            self.push_item(items, &stems, ix, depth, None, rows);
        }
    }

    /// `items[ix]`'s row and, if it's open, its folder's or stems' rows. `page`: the name (sans
    /// `.md`) of the page it's a stem of.
    fn push_item(
        &self,
        items: &[Item],
        stems: &HashMap<usize, Vec<usize>>,
        ix: usize,
        depth: usize,
        page: Option<&str>,
        rows: &mut Vec<FileRow>,
    ) {
        let item = &items[ix];
        let children = stems.get(&ix);
        let open = self.expanded.contains(&item.path);
        let mark = if item.is_dir || children.is_some() {
            if open { Mark::Open } else { Mark::Closed }
        } else if crate::pad::is_markdown(&item.path) {
            Mark::None
        } else if crate::images::is_image(&item.path) {
            Mark::Image
        } else {
            Mark::File
        };
        let label = match page {
            _ if item.is_dir => format!("{}/", item.name).into(),
            Some(page) => {
                SharedString::from(item.name[page.len()..item.name.len() - ".md".len()].to_owned())
            }
            None => item.name.clone(),
        };
        // The pile's own `agent/` says what it is, as it's the one folder pile makes that a
        // newcomer didn't ask for (`docs/research/onboarding.md` §1.2 row 5).
        let note = (depth == 0 && item.is_dir && item.path == self.pile.root().join("agent"))
            .then_some(AGENT_NOTE);
        rows.push(FileRow {
            item: item.clone(),
            depth,
            label,
            mark,
            note,
        });
        if !open {
            return;
        }
        if item.is_dir {
            self.push_rows(&item.path, depth + 1, rows);
        } else if let Some(children) = children {
            let name = &item.name[..item.name.len() - ".md".len()];
            for &child in children {
                self.push_item(items, stems, child, depth + 1, Some(name), rows);
            }
        }
    }

    fn row_of(&self, path: &Path) -> Option<usize> {
        self.files.iter().position(|r| r.item.path == path)
    }

    /// Opens or closes the folder or day page `path` (`is_dir`: a folder, listed as it opens).
    fn set_expanded(&mut self, path: PathBuf, is_dir: bool, open: bool, cx: &mut Context<Self>) {
        if open {
            if is_dir {
                self.list(&path, false);
            }
            self.expanded.insert(path);
        } else {
            self.expanded.remove(&path);
        }
        self.rebuild();
        self.reveal_selected();
        cx.notify();
    }

    /// Opens or closes row `ix` from its disclosure chevron: the file isn't opened and the
    /// selection stays where it is (on the row, if a closed page or folder hid it).
    fn toggle(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.files.get(ix).filter(|r| r.mark.opens()) else {
            return;
        };
        let open = row.mark == Mark::Closed;
        self.set_expanded(row.item.path.clone(), row.item.is_dir, open, cx);
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.selected().saturating_sub(1), cx);
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.select(self.selected() + 1, cx);
    }

    fn expand(&mut self, _: &Expand, _: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .files
            .get(self.file_sel)
            .filter(|_| self.view == View::Files)
        else {
            return;
        };
        if !row.mark.opens() {
            return;
        }
        if row.mark == Mark::Open {
            let has_child = self
                .files
                .get(self.file_sel + 1)
                .is_some_and(|next| next.depth > row.depth);
            if has_child {
                self.select(self.file_sel + 1, cx);
            }
        } else {
            self.set_expanded(row.item.path.clone(), row.item.is_dir, true, cx);
        }
    }

    fn collapse(&mut self, _: &Collapse, _: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self
            .files
            .get(self.file_sel)
            .filter(|_| self.view == View::Files)
        else {
            return;
        };
        if row.mark == Mark::Open {
            self.set_expanded(row.item.path.clone(), row.item.is_dir, false, cx);
        } else if row.depth > 0 {
            let depth = row.depth;
            if let Some(parent) = self.files[..self.file_sel]
                .iter()
                .rposition(|r| r.depth < depth)
            {
                self.select(parent, cx);
            }
        }
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        match self.view {
            View::Files => {
                let Some(row) = self.files.get(self.file_sel) else {
                    return;
                };
                let path = row.item.path.clone();
                if row.item.is_dir {
                    let open = !self.expanded.contains(&path);
                    self.set_expanded(path, true, open, cx);
                } else {
                    cx.emit(SidebarEvent::Open(path));
                }
            }
            View::Outline => {
                if let Some(h) = self.headings.get(self.outline_sel) {
                    cx.emit(SidebarEvent::Jump(h.offset));
                }
            }
            View::Threads => {
                if let Some(t) = self.threads.get(self.thread_sel) {
                    cx.emit(SidebarEvent::Thread(t.id.clone()));
                }
            }
        }
    }

    fn dismiss(&mut self, _: &Dismiss, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(SidebarEvent::Dismiss);
    }

    fn render_tab(
        &self,
        view: View,
        label: &'static str,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = style.palette;
        div()
            .id(label)
            .debug_selector(|| format!("tab {label}"))
            .cursor_pointer()
            // A finger's height, so the whole row takes a tap, not just the word.
            .when(touch::enabled(cx), |tab| {
                tab.h(touch::ROW).flex().items_center()
            })
            .text_color(if self.view == view { p.ink } else { p.muted })
            .on_click(cx.listener(move |this, _, _, cx| this.set_view(view, cx)))
            .child(label)
    }
}

/// The headings of `text`, ATX and setext, in order, as the page shows them: a line over a lone `-` is not one
/// (W11).
fn headings(text: &str) -> Vec<Heading> {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut out = Vec::new();
    let mut open: Option<(usize, usize, String)> = None;
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                open = (!pile_markdown::syntax::lone_dash_underline(&text[range.clone()]))
                    .then(|| (level as usize, range.start, String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((level, offset, text)) = open.take() {
                    out.push(Heading {
                        level,
                        text: text.trim().to_owned().into(),
                        offset,
                    });
                }
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some((_, _, text)) = open.as_mut() {
                    text.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, text)) = open.as_mut() {
                    text.push(' ');
                }
            }
            _ => {}
        }
    }
    out
}

impl EventEmitter<SidebarEvent> for Sidebar {}

impl Focusable for Sidebar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = Style::get(cx).clone();
        let p = style.palette;
        let touch = touch::enabled(cx);
        let indent = px(12.);
        let tint = if self.focus.contains_focused(window, cx) {
            p.selection
        } else {
            p.selection.opacity(0.45)
        };
        let row = |ix: usize, depth: usize, selected: bool| {
            div()
                .id(("row", ix))
                .w_full()
                .pl(style.space.chrome + indent * depth as f32)
                .pr(style.space.chrome)
                .when(!touch, |row| row.py(px(2.)))
                .when(touch, |row| row.h(touch::ROW).flex().items_center())
                .truncate()
                .cursor_pointer()
                .when(selected, |d| d.bg(tint))
        };
        let list = match self.view {
            View::Files => {
                // The disclosure gutter: the same width on every row, so names line up; a page
                // leaves it empty (as padding, no element).
                let glyph = if touch { px(14.) } else { px(12.) };
                let gutter = glyph + px(4.);
                div().id("files").track_scroll(&self.files_scroll).children(
                    self.files.iter().enumerate().map(|(ix, r)| {
                        let current = self.current.as_ref() == Some(&r.item.path);
                        let mark = match r.mark {
                            Mark::None => None,
                            Mark::Closed => Some(Icon::Forward),
                            Mark::Open => Some(Icon::Open),
                            Mark::Image => Some(Icon::Image),
                            Mark::File => Some(Icon::File),
                        };
                        row(ix, r.depth, ix == self.file_sel)
                            .debug_selector(|| format!("sidebar {}", r.item.name))
                            .flex()
                            .items_center()
                            .text_color(if current { p.ink } else { p.muted })
                            .when(current, |d| d.font_weight(FontWeight::MEDIUM))
                            .when(mark.is_none(), |d| {
                                d.pl(style.space.chrome + indent * r.depth as f32 + gutter)
                            })
                            .when_some(mark, |d, mark| {
                                let glyph = icon(mark, glyph, p.faint);
                                d.child(
                                    div()
                                        .id(("disclosure", ix))
                                        .debug_selector(|| {
                                            format!("sidebar disclosure {}", r.item.name)
                                        })
                                        .flex_none()
                                        .w(gutter)
                                        .when(touch, |g| g.h_full())
                                        .flex()
                                        .items_center()
                                        .child(glyph)
                                        .when(r.mark.opens(), |g| {
                                            g.on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.toggle(ix, cx);
                                            }))
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .when(r.note.is_some(), |d| d.flex_none())
                                    .child(crate::private::shown(&r.label, cx)),
                            )
                            .children(r.note.map(|note| {
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .ml(px(8.))
                                    .text_color(p.faint)
                                    .child(note)
                            }))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select(ix, cx);
                                this.confirm(&Confirm, window, cx);
                            }))
                    }),
                )
            }
            View::Outline if self.headings.is_empty() => div()
                .id("outline")
                .track_scroll(&self.outline_scroll)
                .child(
                    div()
                        .px(style.space.chrome)
                        .py(px(2.))
                        .text_color(p.muted)
                        .child("No headings"),
                ),
            View::Outline => div()
                .id("outline")
                .track_scroll(&self.outline_scroll)
                .children(self.headings.iter().enumerate().map(|(ix, h)| {
                    row(ix, h.level - 1, ix == self.outline_sel)
                        .text_color(if h.level == 1 { p.ink } else { p.muted })
                        .child(crate::private::shown(&h.text, cx))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select(ix, cx);
                            this.confirm(&Confirm, window, cx);
                        }))
                })),
            View::Threads if self.threads.is_empty() => div()
                .id("threads")
                .track_scroll(&self.threads_scroll)
                .child(
                    div()
                        .px(style.space.chrome)
                        .py(px(2.))
                        .text_color(p.muted)
                        .child("No threads on this page · ⌘L starts one"),
                ),
            View::Threads => div()
                .id("threads")
                .track_scroll(&self.threads_scroll)
                .children(self.threads.iter().enumerate().map(|(ix, t)| {
                    row(ix, 0, ix == self.thread_sel)
                        .flex()
                        .justify_between()
                        .gap_2()
                        .text_color(if t.removed { p.muted } else { p.ink })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(crate::private::shown(&t.label, cx)),
                        )
                        .child(div().flex_none().text_color(p.faint).child(if t.removed {
                            SharedString::from(format!("{} · removed", t.when))
                        } else {
                            t.when.clone()
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select(ix, cx);
                            this.confirm(&Confirm, window, cx);
                        }))
                })),
        };
        div()
            .id("sidebar")
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .when(!touch, |d| d.w(style.space.sidebar))
            .when(touch, |d| d.w_full())
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(p.faint.opacity(0.5))
            .bg(p.paper)
            .text_size(if touch {
                style.type_.ui_size
            } else {
                style.type_.small_size
            })
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::expand))
            .on_action(cx.listener(Self::collapse))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| this.focus.focus(window, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .when(!touch, |d| d.gap_1().py(px(6.)))
                    .when(touch, |d| d.items_center().gap_3())
                    .px(style.space.chrome)
                    .child(self.render_tab(View::Files, "Files", &style, cx))
                    .child(div().text_color(p.faint).child("·"))
                    .child(self.render_tab(View::Outline, "Outline", &style, cx))
                    .child(div().text_color(p.faint).child("·"))
                    .child(self.render_tab(View::Threads, "Threads", &style, cx)),
            )
            .child({
                // The scrollbar is a sibling over the list, so it stays put while the rows scroll.
                let scroll = match self.view {
                    View::Files => self.files_scroll.clone(),
                    View::Outline => self.outline_scroll.clone(),
                    View::Threads => self.threads_scroll.clone(),
                };
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list.size_full().overflow_y_scroll().pb(style.space.chrome))
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(Scrollbar::vertical(&scroll)),
                    )
            })
            // On a phone there's no menu bar: Settings is at the bottom of the panel.
            .when(touch, |d| {
                d.child(
                    div()
                        .id("panel-settings")
                        .flex_none()
                        .h(touch::ROW + touch::HOME)
                        .pb(touch::HOME)
                        .px(style.space.chrome)
                        .flex()
                        .items_center()
                        .border_t_1()
                        .border_color(p.faint.opacity(0.5))
                        .text_color(p.muted)
                        .cursor_pointer()
                        .child("Settings")
                        .on_click(|_, window, cx| {
                            window.dispatch_action(Box::new(crate::settings_page::OpenSettings), cx)
                        }),
                )
            })
    }
}
