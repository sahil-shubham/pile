//! Find and replace in the view (`docs/research/editor-core/e7/modes-find.md` §3.5–3.6): a search session over
//! [`pile_markdown::search`].
//!
//! - **Off the UI thread.** A query, an edit while the bar is open, or a change of what the page shows (source
//!   mode, a fold, a background parse) searches on the background executor over a snapshot of the state, and the
//!   result lands as one swap. A newer search drops the older task. The search text is cached per block
//!   ([`SearchIndex::update`]), so after an edit only the changed blocks are read again.
//! - **Mapped.** Matches are mapped through every change at once, so highlights stay on their text while the
//!   search after the edit runs.
//! - **Capped.** At most [`MATCH_CAP`] matches are kept and painted, from where the search started, wrapping;
//!   stepping past the last kept one searches on from there, so ⌘G never dead-ends. Replace All is uncapped.
//! - **The current match.** While the query is typed it is only highlighted and scrolled to: the selection, the
//!   reveal and focus mode's lit block stay. Stepping ([`MarkdownEditor::select_match`]) selects it with
//!   [`Select::Search`], which scrolls by [`Autoscroll::Jump`] (typewriter mode centres). Closing selects it, or
//!   with no match scrolls back to the selection.
//! - **Focus mode** is lifted while the bar shows matches (§3.5): when it closes, the match is the selection and
//!   its block is the lit one.
//! - **Vim's `/`** searches with the same matcher over the same cached search text ([`PageSearch`]).

use std::ops::Range;
use std::sync::Arc;

use gpui::{Context, Task};
use pile_markdown::search::{Match, Matcher, SearchError, SearchIndex, SearchOptions, SearchQuery};
use pile_markdown::{Assoc, ChangeDesc, EditorState, Select, SelRange, Selection, TransactionSpec, UserEvent};

use crate::editor::{AutoscrollRequest, EditorEvent, MarkdownEditor};
use crate::viewport::Autoscroll;

/// Matches kept and painted at once (Typora's number, row 114): the count shows "5000+" past it.
pub const MATCH_CAP: usize = 5000;

/// Vim's `/`, `?`, `n` and `N` on the page's matcher (§3.8): what the page shows is searched, as ⌘F does, over
/// the editor's cached search text. The UI thread never builds it: when it isn't there for the page as it is now,
/// the search is remembered and handed back with [`MarkdownEditor::keep_page_search`], which makes the search
/// text in the background and moves the caret when it lands.
pub struct PageSearch {
    state: EditorState,
    index: Option<Arc<SearchIndex>>,
    missed: std::cell::RefCell<Option<Pending>>,
}

impl PageSearch {
    /// The start of the next match of `pattern` after `from` (forward) or the last before it, wrapping; a literal
    /// query, case-insensitive unless `match_case`, accents folded as ⌘F folds them. Never in a folded frontmatter.
    /// `None` without a match, or while the search text isn't made yet (the jump then waits for it).
    pub fn find(&self, pattern: &str, match_case: bool, from: usize, forward: bool) -> Option<usize> {
        let query = SearchQuery { match_case, ..SearchQuery::new(pattern) };
        let matcher = Matcher::for_state(&query, &self.state).ok()?;
        let Some(index) = &self.index else {
            *self.missed.borrow_mut() = Some(Pending::Vim { matcher: Arc::new(matcher), from, forward });
            return None;
        };
        let direction = if forward { Direction::Next } else { Direction::Previous };
        next_match(index, &matcher, from, from + 1, direction).map(|m| m.range.start)
    }
}

/// A jump asked for before the search text was made: it runs when it lands.
enum Pending {
    /// ⌘G or ⇧⌘G.
    Step(Direction),
    /// Vim's `/`, `n`, `N`: the caret to the match's start.
    Vim { matcher: Arc<Matcher>, from: usize, forward: bool },
}

/// The first match at or after `after` (Next), or the last starting before `before` (Previous), wrapping.
fn next_match(index: &SearchIndex, matcher: &Matcher, before: usize, after: usize, direction: Direction) -> Option<Match> {
    match direction {
        Direction::Next => index.matches_from(matcher, after).next().or_else(|| index.matches(matcher).next()),
        Direction::Previous => index.matches(matcher).take_while(|m| m.range.start < before).last().or_else(|| index.matches(matcher).last()),
    }
}

/// Which way to step through matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Next,
    Previous,
}

/// What the find bar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindStatus {
    /// Matches kept: all of them unless `capped`.
    pub count: usize,
    /// More than [`MATCH_CAP`] matches: the count shows "5000+".
    pub capped: bool,
    /// The current match's place among the kept ones, from 0.
    pub current: Option<usize>,
    /// The query finds nothing without searching: empty, or a regular expression that doesn't parse.
    pub error: Option<SearchError>,
    /// A search is running: the matches shown are the last ones, mapped through edits since.
    pub searching: bool,
}

impl FindStatus {
    /// "3 of 17", "3 of 5000+", "No results", or nothing for an empty query.
    pub fn label(&self) -> String {
        match (&self.error, self.count) {
            (Some(SearchError::Empty), _) => String::new(),
            (Some(SearchError::Regex(_)), _) => "Invalid pattern".to_owned(),
            (None, 0) if self.searching => String::new(),
            (None, 0) => "No results".to_owned(),
            (None, n) => {
                let total = if self.capped { format!("{n}+") } else { n.to_string() };
                match self.current {
                    Some(i) => format!("{} of {total}", i + 1),
                    None => total,
                }
            }
        }
    }
}

/// A kept match: its source range, and for one in hidden content (a destination, a formula's TeX) the span whose
/// visible text it is highlighted on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundMatch {
    pub range: Range<usize>,
    pub owner: Option<Range<usize>>,
}

impl FoundMatch {
    fn of(m: Match) -> FoundMatch {
        FoundMatch { owner: if m.hidden { m.owner } else { None }, range: m.range }
    }

    /// What is painted: the match, or for a hidden one its owner's visible text.
    pub fn painted(&self) -> Range<usize> {
        self.owner.clone().unwrap_or_else(|| self.range.clone())
    }
}

/// What an index was made from: a state's text and parse, what it shows, and where its page starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IndexKey {
    version: u64,
    syntax: usize,
    options: SearchOptions,
    page_start: usize,
}

impl IndexKey {
    fn of(state: &EditorState) -> IndexKey {
        IndexKey {
            version: state.version(),
            syntax: Arc::as_ptr(state.syntax()) as *const u8 as usize,
            options: SearchOptions::of(state.config()),
            page_start: state.fold().map_or(0, |f| f.end),
        }
    }
}

/// The session's state between frames.
#[derive(Default)]
pub(crate) struct Find {
    /// The bar is open: matches are kept and painted.
    open: bool,
    matcher: Option<Arc<Matcher>>,
    error: Option<SearchError>,
    pub matches: Vec<FoundMatch>,
    pub current: Option<usize>,
    capped: bool,
    /// Where the kept window starts: the selection when the bar opened, the current match after an edit.
    origin: usize,
    /// The search text of the last state searched, kept across searches (§3.6).
    pub(crate) index: Option<(IndexKey, Arc<SearchIndex>)>,
    task: Option<Task<()>>,
    /// The search that lands next scrolls to its current match (a new query, not an edit).
    scroll: bool,
    /// Making the search text for a jump asked for before it existed ([`Pending`]).
    index_task: Option<Task<()>>,
    pending: Option<Pending>,
}

/// The matches kept for a search from `origin`: up to [`MATCH_CAP`] from there, then the ones just before it
/// (wrapping, they are the next ones ⌘G reaches after the page's end, and ⇧⌘G's from the origin); in document
/// order. `true` when more were left out.
pub(crate) fn window(index: &SearchIndex, matcher: &Matcher, origin: usize) -> (Vec<FoundMatch>, bool) {
    let mut after: Vec<FoundMatch> = index.matches_from(matcher, origin).take(MATCH_CAP + 1).map(FoundMatch::of).collect();
    if after.len() > MATCH_CAP {
        after.truncate(MATCH_CAP);
        return (after, true);
    }
    let room = MATCH_CAP - after.len();
    let mut before: std::collections::VecDeque<FoundMatch> = std::collections::VecDeque::with_capacity(room.min(1024));
    let mut capped = false;
    for m in index.matches(matcher).take_while(|m| m.range.start < origin) {
        if before.len() == room {
            capped = true;
            if before.pop_front().is_none() {
                break;
            }
        }
        before.push_back(FoundMatch::of(m));
    }
    let mut kept: Vec<FoundMatch> = before.into();
    kept.extend(after);
    (kept, capped)
}

/// The index for `state`: `old` when it was made from it, updated from it otherwise.
fn index_for(state: &EditorState, old: Option<(IndexKey, Arc<SearchIndex>)>) -> (IndexKey, Arc<SearchIndex>) {
    let key = IndexKey::of(state);
    match old {
        Some((k, index)) if k == key => (k, index),
        Some((_, index)) => (key, Arc::new(index.update(state))),
        None => (key, Arc::new(SearchIndex::new(state))),
    }
}

impl MarkdownEditor {
    // --- Reads. ---

    /// What the find bar shows: the count, the current match, an error.
    pub fn search_status(&self) -> FindStatus {
        let f = &self.find;
        FindStatus { count: f.matches.len(), capped: f.capped, current: f.current, error: f.error.clone(), searching: f.task.is_some() }
    }

    /// The matches kept, in document order (painted while the bar is open).
    pub fn search_matches(&self) -> &[FoundMatch] {
        &self.find.matches
    }

    /// The current match's source range.
    pub fn current_match(&self) -> Option<Range<usize>> {
        Some(self.find.matches.get(self.find.current?)?.range.clone())
    }

    /// Whether the find bar is open.
    pub fn search_open(&self) -> bool {
        self.find.open
    }

    /// Whether the open bar's matches lift focus mode's veil.
    pub(crate) fn find_lifts_focus(&self) -> bool {
        self.find.open && !self.find.matches.is_empty()
    }

    // --- The session. ---

    /// Opens the session with `query` (the bar's text and toggles changed), or with the query it had. The first
    /// open starts from the selection; while open, a new query starts again from there, so the current match moves
    /// as the query grows (Typora). The search runs in the background; the selection doesn't move.
    pub fn set_search(&mut self, query: SearchQuery, cx: &mut Context<Self>) {
        if !self.find.open {
            self.find.open = true;
            self.find.origin = self.state().selection().main().from();
        }
        let same = self.find.matcher.as_ref().is_some_and(|m| *m.query() == query);
        if same && (self.find.task.is_some() || !self.find.matches.is_empty() || self.find.error.is_some()) {
            cx.notify();
            return;
        }
        match Matcher::for_state(&query, self.state()) {
            Ok(matcher) => {
                self.find.matcher = Some(Arc::new(matcher));
                self.find.error = None;
                self.find.scroll = true;
                self.search_in_background(cx);
            }
            Err(error) => {
                self.find.matcher = None;
                self.find.error = Some(error);
                self.find.task = None;
                self.clear_matches();
                cx.emit(EditorEvent::SearchChanged);
            }
        }
        cx.notify();
    }

    /// Sets the query ⌘G uses with the bar closed (⌘E, the find pasteboard), without searching.
    pub fn set_search_query(&mut self, query: SearchQuery) {
        match Matcher::for_state(&query, self.state()) {
            Ok(matcher) => {
                self.find.matcher = Some(Arc::new(matcher));
                self.find.error = None;
            }
            Err(error) => {
                self.find.matcher = None;
                self.find.error = Some(error);
            }
        }
    }

    /// The query of the session, open or closed.
    pub fn search_query(&self) -> Option<&SearchQuery> {
        self.find.matcher.as_ref().map(|m| m.query())
    }

    /// Closes the bar (Esc): the current match becomes the selection, or with no match the view goes back to the
    /// selection. The highlights go; the query stays for ⌘G.
    pub fn close_search(&mut self, cx: &mut Context<Self>) {
        if !self.find.open {
            return;
        }
        let current = self.current_match();
        self.find.open = false;
        self.find.task = None;
        self.clear_matches();
        match current {
            Some(range) => self.select_found(range, cx),
            None => {
                let main = self.state().selection().main();
                self.view.autoscroll = Some(AutoscrollRequest { pos: main.head(), assoc: main.assoc().unwrap_or(Assoc::After), strategy: Autoscroll::Jump });
            }
        }
        cx.emit(EditorEvent::SearchChanged);
        cx.notify();
    }

    /// Steps to the next or previous match and selects it (Enter, ⌘G, ⇧⌘G, Vim's `n`). With the bar open: from the
    /// current match when it is selected, otherwise the current match itself (Next) or the last before the
    /// selection (Previous), wrapping, and past the kept window searching on. With the bar closed, the session's
    /// query searches from the selection. `false` without a match.
    pub fn select_match(&mut self, direction: Direction, cx: &mut Context<Self>) -> bool {
        let Some(matcher) = self.find.matcher.clone() else { return false };
        if !self.find.open || self.find.matches.is_empty() {
            let Some(index) = self.find.index.as_ref().filter(|(k, _)| *k == IndexKey::of(self.state())).map(|(_, i)| i.clone()) else {
                // No search text for the page as it is: make it off the UI thread, and jump when it lands (the
                // open bar's own search lands it too).
                self.find.pending = Some(Pending::Step(direction));
                if self.find.task.is_none() {
                    self.index_in_background(cx);
                }
                return true;
            };
            let sel = self.state().selection().main();
            let Some(found) = next_match(&index, &matcher, sel.from(), sel.to().max(sel.from() + 1), direction) else { return false };
            if self.find.open {
                // The search hasn't landed yet: take this one, and keep the window from here.
                self.find.origin = found.range.start;
                self.find.scroll = false;
                self.search_in_background(cx);
            }
            self.select_found(found.range, cx);
            return true;
        }
        let n = self.find.matches.len();
        let sel = self.state().selection().main();
        let selected = |m: &FoundMatch| m.range.start == sel.from() && m.range.end == sel.to();
        let at = match (self.find.current, direction) {
            (Some(i), d) if selected(&self.find.matches[i]) => match d {
                Direction::Next if i + 1 < n => Some(i + 1),
                Direction::Previous if i > 0 => Some(i - 1),
                _ => None,
            },
            (Some(i), Direction::Next) => Some(i),
            (_, Direction::Next) => Some(self.find.matches.partition_point(|m| m.range.start < sel.from()) % n),
            (_, Direction::Previous) => self.find.matches.partition_point(|m| m.range.start < sel.from()).checked_sub(1),
        };
        let at = match at {
            Some(i) => i,
            // Off either end of the kept window: wrap within it, or search on past the cap.
            None if !self.find.capped => match direction {
                Direction::Next => (self.find.current.map_or(0, |i| i + 1)) % n,
                Direction::Previous => self.find.current.and_then(|i| i.checked_sub(1)).unwrap_or(n - 1),
            },
            None => return self.step_past_window(direction, &matcher, cx),
        };
        self.find.current = Some(at);
        let range = self.find.matches[at].range.clone();
        self.select_found(range, cx);
        cx.emit(EditorEvent::SearchChanged);
        true
    }

    /// ⌘G past the last kept match (or ⇧⌘G before the first) with more left out: the window moves to start at the
    /// next match the index finds there, synchronously over the cached search text.
    fn step_past_window(&mut self, direction: Direction, matcher: &Matcher, cx: &mut Context<Self>) -> bool {
        let (key, index) = self.fresh_index();
        let (first, last) = (self.find.matches[0].range.start, self.find.matches[self.find.matches.len() - 1].range.start);
        let found = match direction {
            Direction::Next => index.matches_from(matcher, last + 1).next().or_else(|| index.matches(matcher).next()),
            Direction::Previous => index.matches(matcher).take_while(|m| m.range.start < first).last().or_else(|| index.matches(matcher).last()),
        };
        let Some(found) = found else { return false };
        self.find.index = Some((key, index.clone()));
        let origin = match direction {
            Direction::Next => found.range.start,
            // The window ends at the found match: start it a cap's worth of matches before.
            Direction::Previous => {
                let before: Vec<usize> = index.matches(matcher).take_while(|m| m.range.start < found.range.start).map(|m| m.range.start).collect();
                before.len().checked_sub(MATCH_CAP - 1).map_or(0, |i| before[i])
            }
        };
        self.find.origin = origin;
        let (matches, capped) = window(&index, matcher, origin);
        self.find.current = matches.iter().position(|m| m.range == found.range);
        self.find.matches = matches;
        self.find.capped = capped;
        self.select_found(found.range, cx);
        cx.emit(EditorEvent::SearchChanged);
        true
    }

    /// Replace (one): when the current match is selected, it is replaced (one undo step, [`Input::Replace`]) and
    /// the next one selected; otherwise the current match is selected first (CM6 `replaceNext`). `false` when
    /// nothing happened.
    ///
    /// [`Input::Replace`]: pile_markdown::Input::Replace
    pub fn replace_current(&mut self, replacement: &str, cx: &mut Context<Self>) -> bool {
        let (Some(matcher), Some(i)) = (self.find.matcher.clone(), self.find.current) else { return false };
        let range = self.find.matches[i].range.clone();
        let sel = self.state().selection().main();
        if !(sel.from() == range.start && sel.to() == range.end) {
            return self.select_match(Direction::Next, cx);
        }
        let Some(spec) = pile_markdown::search::replace(self.state(), &matcher, std::slice::from_ref(&range), replacement) else { return false };
        // The replaced match goes before the change is mapped, so the next one takes its place.
        self.find.matches.remove(i);
        self.dispatch(Some(spec), cx);
        let n = self.find.matches.len();
        if n == 0 {
            self.find.current = None;
        } else {
            let at = i % n;
            self.find.current = Some(at);
            let next = self.find.matches[at].range.clone();
            self.select_found(next, cx);
        }
        cx.emit(EditorEvent::SearchChanged);
        true
    }

    /// Replace All: every match of the query in the page, kept or not, in one transaction and one undo step; a
    /// replacement is never searched again. The count replaced.
    pub fn replace_all(&mut self, replacement: &str, cx: &mut Context<Self>) -> usize {
        let Some(matcher) = self.find.matcher.clone() else { return 0 };
        let (_, index) = self.fresh_index();
        let count = index.matches(&matcher).count();
        let Some(spec) = pile_markdown::search::replace_all(self.state(), &index, &matcher, replacement) else { return 0 };
        self.dispatch(Some(spec), cx);
        cx.emit(EditorEvent::SearchChanged);
        count
    }

    // --- Inside. ---

    /// The search text of the current state, made or updated now and cached (⌘G with the bar closed, Replace
    /// All, stepping past the cap).
    fn fresh_index(&mut self) -> (IndexKey, Arc<SearchIndex>) {
        let old = self.find.index.take();
        let fresh = index_for(self.state(), old);
        self.find.index = Some(fresh.clone());
        fresh
    }

    /// Vim's search over this page ([`PageSearch`]): the cached search text when it is the page's as it is now.
    pub fn page_search(&self) -> PageSearch {
        let key = IndexKey::of(self.state());
        let index = self.find.index.as_ref().filter(|(k, _)| *k == key).map(|(_, i)| i.clone());
        PageSearch { state: self.state().clone(), index, missed: Default::default() }
    }

    /// After a Vim key: a search that found no search text makes it in the background and moves the caret to
    /// the match when it lands.
    pub fn keep_page_search(&mut self, search: PageSearch, cx: &mut Context<Self>) {
        if let Some(pending) = search.missed.into_inner() {
            self.find.pending = Some(pending);
            self.index_in_background(cx);
        }
    }

    /// Makes the current state's search text on the background executor, then runs the pending jump.
    fn index_in_background(&mut self, cx: &mut Context<Self>) {
        let state = self.state().clone();
        let old = self.find.index.clone();
        let background = cx.background_executor().clone();
        self.find.index_task = Some(cx.spawn(async move |this, cx| {
            let built = background.spawn(async move { index_for(&state, old) }).await;
            this.update(cx, |ed, cx| {
                ed.find.index_task = None;
                // Kept even if the page moved on: the next update reuses its blocks.
                ed.find.index = Some(built);
                ed.run_pending(cx);
            })
            .ok();
        }));
    }

    /// The jump asked for while there was no search text, now that there is (made again if the page moved on).
    fn run_pending(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.find.pending.take() else { return };
        let fresh = self.find.index.as_ref().filter(|(k, _)| *k == IndexKey::of(self.state())).map(|(_, i)| i.clone());
        let Some(index) = fresh else {
            self.find.pending = Some(pending);
            self.index_in_background(cx);
            return;
        };
        match pending {
            Pending::Step(direction) => {
                self.select_match(direction, cx);
            }
            Pending::Vim { matcher, from, forward } => {
                let direction = if forward { Direction::Next } else { Direction::Previous };
                if let Some(m) = next_match(&index, &matcher, from, from + 1, direction) {
                    let spec = TransactionSpec::select(Selection::cursor(m.range.start))
                        .with_user_event(UserEvent::Select(Select::Search))
                        .scrolled();
                    self.dispatch(Some(spec), cx);
                }
            }
        }
    }

    /// Selects a match as a find jump: [`Select::Search`] scrolls to it by [`Autoscroll::Jump`], or centres it in
    /// typewriter mode, and reveals its spans.
    fn select_found(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let spec = TransactionSpec::select(Selection::single(SelRange::range(range.start, range.end)))
            .with_user_event(UserEvent::Select(Select::Search))
            .scrolled();
        self.dispatch(Some(spec), cx);
    }

    fn clear_matches(&mut self) {
        self.find.matches.clear();
        self.find.current = None;
        self.find.capped = false;
    }

    /// Searches the current state on the background executor; what lands replaces the matches if the state is
    /// still the one searched.
    fn search_in_background(&mut self, cx: &mut Context<Self>) {
        let Some(matcher) = self.find.matcher.clone() else { return };
        let state = self.state().clone();
        let old = self.find.index.clone();
        let origin = self.find.origin;
        let background = cx.background_executor().clone();
        self.find.task = Some(cx.spawn(async move |this, cx| {
            let (key, index, matches, capped) = background
                .spawn(async move {
                    let (key, index) = index_for(&state, old);
                    let (matches, capped) = window(&index, &matcher, origin);
                    (key, index, matches, capped)
                })
                .await;
            this.update(cx, |ed, cx| {
                ed.find.task = None;
                if key != IndexKey::of(ed.state()) {
                    return;
                }
                ed.find.index = Some((key, index));
                ed.land(matches, capped, cx);
            })
            .ok();
        }));
    }

    /// A search's matches arrive: the current match is the first at or after the origin, scrolled to when the
    /// query changed.
    fn land(&mut self, matches: Vec<FoundMatch>, capped: bool, cx: &mut Context<Self>) {
        let origin = self.find.origin;
        let current = (!matches.is_empty()).then(|| matches.partition_point(|m| m.range.start < origin) % matches.len());
        self.find.matches = matches;
        self.find.capped = capped;
        self.find.current = current;
        if std::mem::take(&mut self.find.scroll)
            && let Some(m) = current.map(|i| &self.find.matches[i])
        {
            let strategy = if self.view_config().typewriter { Autoscroll::Center } else { Autoscroll::Jump };
            self.view.autoscroll = Some(AutoscrollRequest { pos: m.painted().start, assoc: Assoc::After, strategy });
        }
        cx.emit(EditorEvent::SearchChanged);
        cx.notify();
        if matches!(self.find.pending, Some(Pending::Step(_))) {
            self.run_pending(cx);
        }
    }

    /// A change landed: the kept matches move with their text now, a match an edit went through goes, and while
    /// the bar is open the page is searched again from the current match.
    pub(crate) fn find_after(&mut self, changes: Option<&ChangeDesc>, cx: &mut Context<Self>) {
        if let Some(changes) = changes {
            let current = self.find.current.and_then(|i| self.find.matches.get(i)).map(|m| m.range.start);
            let map = |r: &Range<usize>| {
                let start = changes.map_pos(r.start, Assoc::After);
                let end = changes.map_pos(r.end, Assoc::Before);
                (start < end).then_some(start..end)
            };
            let mut kept = Vec::with_capacity(self.find.matches.len());
            for m in &self.find.matches {
                if crate::editor::edits_inside(changes, &m.range) {
                    continue;
                }
                let Some(range) = map(&m.range) else { continue };
                let owner = m.owner.as_ref().and_then(map);
                kept.push(FoundMatch { range, owner });
            }
            self.find.matches = kept;
            self.find.origin = changes.map_pos(current.unwrap_or(self.find.origin), Assoc::Before);
            self.find.current =
                (!self.find.matches.is_empty()).then(|| self.find.matches.partition_point(|m| m.range.start < self.find.origin) % self.find.matches.len());
        }
        if self.find.open && self.find.matcher.is_some() {
            self.search_in_background(cx);
        }
    }

    /// The display changed (source mode, the parse): a new matcher for the state's word breaks, searched again.
    pub(crate) fn find_reconfigured(&mut self, cx: &mut Context<Self>) {
        if let Some(query) = self.find.matcher.as_ref().map(|m| m.query().clone()) {
            self.set_search_query(query);
        }
        self.find_after(None, cx);
    }

    /// A new document: matches and the cached search text go; an open bar searches the new page.
    pub(crate) fn find_reset(&mut self, cx: &mut Context<Self>) {
        self.find.index = None;
        self.find.pending = None;
        self.find.index_task = None;
        self.clear_matches();
        self.find.origin = 0;
        self.find_after(None, cx);
    }
}
