//! `EditorState`: an immutable value, changed only by applying a [`Transaction`] (I2, D4).

use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use crate::change::{Assoc, ChangeSet, Edit};
use crate::commands::words::{Uax29, WordBreaker};
use crate::decoration::{LineBreaks, ViewMode};
use crate::history::{History, HistoryConfig};
use crate::selection::{SelRange, Selection};
use crate::syntax::{SYNC_PARSE_LIMIT, Syntax};
use crate::text::Text;
use crate::transaction::{
    self, ChangeFilter, Changes, Effect, Input, InvertEffects, Transaction, TransactionFilter, TransactionSpec, UserEvent,
    map_effects,
};

/// Milliseconds for transaction times, injected so tests control undo grouping (D4).
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
}

/// Monotonic milliseconds since the first call in this process.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        START.elapsed().as_millis() as u64
    }
}

/// A clock that only moves when told to, for tests.
#[derive(Debug, Default)]
pub struct ManualClock(AtomicU64);

impl ManualClock {
    pub fn new(ms: u64) -> Arc<ManualClock> {
        Arc::new(ManualClock(AtomicU64::new(ms)))
    }

    pub fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::SeqCst);
    }

    pub fn advance(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Everything about a state that isn't the document or the selection. Reconfiguring is swapping the `Arc`.
#[derive(Clone)]
pub struct Config {
    pub history: HistoryConfig,
    pub clock: Arc<dyn Clock>,
    /// Keep every selection range; otherwise only the main one survives a transaction.
    pub multiple_selections: bool,
    /// Undo and redo do nothing; commands check it before editing.
    pub read_only: bool,
    pub change_filters: Vec<ChangeFilter>,
    pub transaction_filters: Vec<TransactionFilter>,
    pub invert_effects: Vec<InvertEffects>,
    /// Documents above this size parse in the background: at open, and when an edit widens the parse to the
    /// end (D7, I10).
    pub sync_parse_limit: usize,
    /// Where words are, for word motion, deletion and double-click (D14).
    pub words: Arc<dyn WordBreaker>,
    /// How a line break inside a paragraph shows, which decides what a paragraph is to ⌃A/⌃E/⌃K, ⌥↑/⌥↓ and a
    /// triple-click, as to the layout.
    pub line_breaks: LineBreaks,
    /// The page or styled source (D18). The commands read it: in source the caret stands anywhere in a line.
    pub mode: ViewMode,
    /// Whether the document is parsed as Markdown. Off, it stays plain paragraphs with nothing hidden or styled,
    /// shown as source (files over pile's size limit, files that aren't Markdown); no parse ever runs.
    pub parse: bool,
    /// Whether a frontmatter is the host's own, given the text between its delimiter lines (each property line
    /// with its line break). The host's own frontmatter is folded and protected while no selection end is inside
    /// it (D26); any other frontmatter shows. `None` shows every frontmatter.
    pub own_frontmatter: Option<OwnFrontmatter>,
    /// What Enter writes in a paragraph or heading: a new paragraph (Typora's rule, D16) or one line break.
    pub enter: EnterMode,
    /// A pasted URL becomes a link (Typora: `[url](url)`, or `[selection](url)` over a selection). Off, it's
    /// pasted as written (pile, whose bare addresses already read as links).
    pub link_pasted_urls: bool,
}

/// What Enter does in a paragraph or a heading ([`Config::enter`]). Lists, quotes' empty lines, fences, rules
/// and tables follow Typora's rules (D16) either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EnterMode {
    /// Typora's: a new paragraph, a blank line between (`research/typora/hands.md`, E-p1..4, E-h1..3).
    #[default]
    Paragraph,
    /// One line break, the next line in the same paragraph shown as its own line ([`LineBreaks::Shown`]):
    /// line-per-thought pages such as pile's journal.
    Line,
}

/// The host's test for its own frontmatter ([`Config::own_frontmatter`]).
pub type OwnFrontmatter = Arc<dyn Fn(&str) -> bool + Send + Sync>;

impl Default for Config {
    fn default() -> Self {
        Config {
            history: HistoryConfig::default(),
            clock: Arc::new(SystemClock),
            multiple_selections: false,
            read_only: false,
            change_filters: Vec::new(),
            transaction_filters: Vec::new(),
            invert_effects: Vec::new(),
            sync_parse_limit: SYNC_PARSE_LIMIT,
            words: Arc::new(Uax29),
            line_breaks: LineBreaks::default(),
            mode: ViewMode::default(),
            parse: true,
            own_frontmatter: None,
            enter: EnterMode::default(),
            link_pasted_urls: true,
        }
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("history", &self.history)
            .field("multiple_selections", &self.multiple_selections)
            .field("read_only", &self.read_only)
            .field("change_filters", &self.change_filters.len())
            .field("transaction_filters", &self.transaction_filters.len())
            .field("invert_effects", &self.invert_effects.len())
            .field("sync_parse_limit", &self.sync_parse_limit)
            .field("line_breaks", &self.line_breaks)
            .field("mode", &self.mode)
            .field("parse", &self.parse)
            .field("own_frontmatter", &self.own_frontmatter.is_some())
            .finish()
    }
}

impl Config {
    /// Whether every line shows as written, nothing hidden: source mode, or a document left unparsed.
    pub fn shows_source(&self) -> bool {
        self.mode == ViewMode::Source || !self.parse
    }

    /// How soft breaks show: as [`Config::line_breaks`] says on the page; one row per source line in source.
    pub fn shown_line_breaks(&self) -> LineBreaks {
        if self.shows_source() { LineBreaks::Shown } else { self.line_breaks }
    }

    /// The syntax a document starts with under this configuration: plain paragraphs when it isn't parsed, else a
    /// parse now or, above the limit, plain paragraphs until a background parse arrives.
    pub(crate) fn initial_syntax(&self, doc: &Text) -> Syntax {
        if !self.parse {
            Syntax::plain(doc)
        } else if doc.len() > self.sync_parse_limit {
            Syntax::unparsed(doc)
        } else {
            Syntax::parse(doc)
        }
    }
}

/// One range's part of [`EditorState::change_by_range`].
#[derive(Clone, Debug)]
pub struct RangeChange {
    /// Against the start document.
    pub edits: Vec<Edit>,
    /// The range afterwards, in the document produced by `edits` alone.
    pub range: SelRange,
    pub effects: Vec<Effect>,
}

/// The document's frontmatter, worked out once per document change: where the page starts after it, the line its
/// fold opens onto, and whether it is the host's own (D26).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Front {
    page_start: usize,
    /// The end of the last line before the closing delimiter: the last property line (or the opening line of an
    /// empty frontmatter).
    last_property_end: usize,
    /// The end of the closing delimiter line, before its line break.
    close_end: usize,
    own: bool,
}

impl Front {
    /// The frontmatter of `doc` as `syntax` has it. `prev` is the value before `changes`: its `own` is kept when
    /// the change starts below the closing line, the rule [`Syntax`] keeps the frontmatter by.
    fn of(doc: &Text, syntax: &Syntax, config: &Config, prev: Option<(Front, &ChangeSet)>) -> Option<Front> {
        let (open, close) = syntax.frontmatter_lines()?;
        // The page starts after the closing line and at most one empty line, where pile has always cut the body
        // off (`pile_core::page`): further blank lines are the page's, so Enter at its top pushes the text down.
        let close_line = doc.line_at(close.start);
        let after = close_line.next;
        let page_start = match (close_line.number + 1 < doc.line_count()).then(|| doc.line(close_line.number + 1)) {
            Some(next) if next.from == next.to && next.next > next.to => next.next,
            _ => after,
        };
        let last_property_end = doc.line(close_line.number - 1).to;
        let kept = prev.and_then(|(front, changes)| {
            let from = changes.desc().changed_ranges(false).first().map_or(usize::MAX, |c| c.0);
            (from > front.close_end + 2 && changes.desc().map_pos(front.close_end, crate::Assoc::Before) == close.end).then_some(front.own)
        });
        let own = kept.unwrap_or_else(|| {
            config.own_frontmatter.as_ref().is_some_and(|own| {
                let inner = doc.line_at(open.start).next.min(close.start);
                own(&doc.slice_to_string(inner..close.start))
            })
        });
        Some(Front { page_start, last_property_end, close_end: close.end, own })
    }
}

/// The line being typed (W1, `research/editor-core/writing-feel.md` §4): provisional from the first edit on it
/// until the selection leaves it, Enter is pressed, or undo, redo or a change from elsewhere replaces it. The
/// syntax reads its markup that would reshape other lines as typed ([`Syntax`], I4′); leaving it commits it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Provisional {
    /// The line's start, in document bytes.
    pub line: usize,
    /// The document version the first edit on the line made.
    pub since: u64,
    /// Just after a space the last transaction typed, nothing done since: ⌫ there takes only the space, even
    /// when the space completed a block marker (W7).
    pub space: Option<usize>,
}

/// The editor's state: document, version, selection, history, syntax and configuration. Clone is O(1).
#[derive(Clone)]
pub struct EditorState {
    doc: Text,
    /// Bumped by every transaction that changes the document.
    version: u64,
    selection: Selection,
    history: Arc<History>,
    syntax: Arc<Syntax>,
    config: Arc<Config>,
    front: Option<Front>,
    provisional: Option<Provisional>,
}

impl fmt::Debug for EditorState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditorState")
            .field("doc", &self.doc)
            .field("version", &self.version)
            .field("selection", &self.selection)
            .finish_non_exhaustive()
    }
}

impl EditorState {
    /// A state with the caret at the start: the page's, past the host's own frontmatter, which starts folded (D26).
    pub fn new(doc: Text, config: Arc<Config>) -> EditorState {
        let state = EditorState::with_selection(doc, Selection::cursor(0), config);
        let Some(own) = state.own_frontmatter() else { return state };
        let folded = EditorState { selection: Selection::cursor(own.end), ..state };
        let start = crate::commands::doc_start(&folded);
        EditorState { selection: Selection::cursor(start), ..folded }
    }

    /// A state with `selection`. The document is parsed now, or, above the configured limit, shown as plain
    /// paragraphs until a background parse arrives as [`Effect::SyntaxParsed`]; with [`Config::parse`] off it
    /// stays plain paragraphs.
    pub fn with_selection(doc: Text, selection: Selection, config: Arc<Config>) -> EditorState {
        selection.check(&doc);
        let selection = if config.multiple_selections { selection } else { selection.as_single() };
        let syntax = config.initial_syntax(&doc);
        let front = Front::of(&doc, &syntax, &config, None);
        EditorState {
            doc,
            version: 0,
            selection,
            history: Arc::new(History::default()),
            syntax: Arc::new(syntax),
            config,
            front,
            provisional: None,
        }
    }

    pub fn doc(&self) -> &Text {
        &self.doc
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn config(&self) -> &Arc<Config> {
        &self.config
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// The parsed document (D7, D8), the provisional line's markup read as typed (I4′).
    pub fn syntax(&self) -> &Arc<Syntax> {
        &self.syntax
    }

    /// The line being typed, if any (W1).
    pub fn provisional(&self) -> Option<Provisional> {
        self.provisional
    }

    /// This state with the line being typed committed: no line provisional, the syntax the bytes' own reading.
    /// What Enter reads a line it ends by (W5: the fence closes, the rule gets its paragraph).
    pub fn committed(&self) -> EditorState {
        if self.provisional.is_none() {
            return self.clone();
        }
        let syntax = match self.syntax.provisional() {
            Some(_) if self.config.parse => {
                let none = ChangeSet::empty(self.doc.len());
                Arc::new(self.syntax.update_with_limit(&self.doc, &self.doc, &none, self.config.sync_parse_limit, None))
            }
            _ => self.syntax.clone(),
        };
        EditorState { syntax, provisional: None, ..self.clone() }
    }

    /// Where the page starts: past the frontmatter's closing line and at most one empty line after it, or 0 without
    /// a frontmatter. Backspace never merges across it (D26).
    pub fn page_start(&self) -> usize {
        self.front.map_or(0, |front| front.page_start)
    }

    /// The host's own frontmatter, `0..page_start`, folded or open ([`Config::own_frontmatter`]).
    pub fn own_frontmatter(&self) -> Option<Range<usize>> {
        self.front.filter(|front| front.own).map(|front| 0..front.page_start)
    }

    /// The host's own frontmatter, `0..page_start`, while it is folded: no selection end is inside it (D26). Open
    /// and folded follow the selection; nothing else is stored.
    pub fn fold(&self) -> Option<Range<usize>> {
        let fold = self.own_frontmatter()?;
        self.selection.ranges().iter().all(|r| r.from() >= fold.end).then_some(fold)
    }

    /// Where opening a folded frontmatter puts the caret: the end of its last property line. `None` unless folded.
    pub fn unfold_target(&self) -> Option<usize> {
        self.fold().and(self.front.map(|front| front.last_property_end))
    }

    /// Resolves `spec` against this state, through its filters.
    pub fn update(&self, spec: TransactionSpec) -> Transaction {
        transaction::resolve(self, vec![spec], true, None)
    }

    /// Resolves several specs into one transaction (CM6 `update(...specs)`).
    pub fn update_all(&self, specs: Vec<TransactionSpec>) -> Transaction {
        transaction::resolve(self, specs, true, None)
    }

    /// The state after `tr`, which must have been made from this state. Fields update in a fixed order:
    /// document, selection, history, syntax (D4).
    pub fn apply(&self, tr: &Transaction) -> EditorState {
        let start = tr.start_state();
        assert!(
            Arc::ptr_eq(&start.history, &self.history) && start.doc.ptr_eq(&self.doc) && start.selection == self.selection,
            "a transaction applied to a state it wasn't made from"
        );
        let doc = tr.new_doc().clone();
        let version = if tr.doc_changed() { self.version + 1 } else { self.version };
        let selection = tr.new_selection();
        let selection = if self.config.multiple_selections { selection } else { selection.as_single() };
        let history = Arc::new(self.history.apply(tr, &self.config));
        let provisional = self.next_provisional(tr, &doc, &selection, version);
        let line = provisional.map(|p| p.line);
        let limit = self.config.sync_parse_limit;
        // The syntax is read again when the document changes, and when the line read as typed is left (the
        // commit, I4′): only that line's blocks.
        let mut syntax = if !self.config.parse {
            if tr.doc_changed() { Arc::new(self.syntax.update_plain(&self.doc, &doc, tr.changes())) } else { self.syntax.clone() }
        } else if tr.doc_changed() || self.syntax.provisional().is_some_and(|q| Some(q) != line) {
            Arc::new(self.syntax.update_with_limit(&self.doc, &doc, tr.changes(), limit, line))
        } else {
            self.syntax.clone()
        };
        for effect in tr.effects() {
            if let Effect::SyntaxParsed { doc: parsed_from, syntax: parsed } = effect
                && parsed_from.ptr_eq(&doc)
                && self.config.parse
            {
                syntax = Arc::new(syntax.adopt_provisional(parsed, &doc, line, limit));
            }
        }
        let front = if Arc::ptr_eq(&syntax, &self.syntax) {
            self.front
        } else {
            Front::of(&doc, &syntax, &self.config, self.front.map(|front| (front, tr.changes())))
        };
        EditorState { doc, version, selection, history, syntax, config: self.config.clone(), front, provisional }
    }

    /// The line being typed after `tr` (W1): the main caret's line when `tr` is the writer's edit on that line
    /// alone; the line before, while the main selection stays on it; nothing after Enter (every transaction
    /// [`crate::commands::structure::enter`] makes is one), undo, redo or a change from elsewhere. A transaction that
    /// changes neither the document nor the selection (a background parse landing) leaves it as it was, `space`
    /// included.
    fn next_provisional(&self, tr: &Transaction, doc: &Text, selection: &Selection, version: u64) -> Option<Provisional> {
        let origin = tr.origin();
        let ended = matches!(
            origin.user_event,
            Some(UserEvent::Undo | UserEvent::Redo | UserEvent::External | UserEvent::Agent | UserEvent::Structure("enter"))
        );
        if origin.remote || ended {
            return None;
        }
        if !tr.doc_changed() && *selection == self.selection {
            return self.provisional;
        }
        let main = selection.main();
        let line = doc.line_at(main.head());
        let on_line = |pos: usize| line.from <= pos && pos <= line.to;
        if !on_line(main.anchor()) {
            return None;
        }
        let changes = tr.changes().desc();
        let kept = self.provisional.filter(|p| doc.line_at(changes.map_pos(p.line, Assoc::Before)).from == line.from);
        let ranges = changes.changed_ranges(false);
        let typed = tr.doc_changed()
            && matches!(origin.user_event, Some(UserEvent::Input(_) | UserEvent::Delete(_) | UserEvent::Structure(_)))
            && ranges.iter().all(|&(_, _, from_b, to_b)| on_line(from_b) && on_line(to_b));
        if !typed {
            return kept.map(|p| Provisional { line: line.from, space: None, ..p });
        }
        let space = match ranges.as_slice() {
            [(from_a, to_a, from_b, to_b)]
                if origin.user_event == Some(UserEvent::Input(Input::Type))
                    && from_a == to_a
                    && to_b - from_b == 1
                    && doc.byte(*from_b) == b' '
                    && main.is_empty()
                    && main.head() == *to_b =>
            {
                Some(*to_b)
            }
            _ => None,
        };
        Some(Provisional { line: line.from, since: kept.map_or(version, |p| p.since), space })
    }

    /// A state with a different configuration; document, selection and history are kept. Turning
    /// [`Config::parse`] on or off starts the syntax over as [`EditorState::with_selection`] would, with no line
    /// provisional.
    pub fn reconfigure(&self, config: Arc<Config>) -> EditorState {
        let (syntax, provisional) = if config.parse == self.config.parse {
            (self.syntax.clone(), self.provisional)
        } else {
            (Arc::new(config.initial_syntax(&self.doc)), None)
        };
        let front = Front::of(&self.doc, &syntax, &config, None);
        EditorState { config, front, syntax, provisional, ..self.clone() }
    }

    /// The text of `from..to`.
    pub fn slice(&self, from: usize, to: usize) -> String {
        self.doc.slice_to_string(from..to)
    }

    /// Changes and a selection made by running `f` on each selection range (CM6 `changeByRange`). Each call's
    /// edits refer to the start document; the results are merged into one change.
    pub fn change_by_range(&self, mut f: impl FnMut(SelRange) -> RangeChange) -> TransactionSpec {
        let len = self.doc.len();
        let ranges_in = self.selection.ranges();
        let first = f(ranges_in[0]);
        let mut changes = ChangeSet::of(first.edits, len);
        let mut ranges = vec![first.range];
        let mut effects = first.effects;
        for &range in &ranges_in[1..] {
            let result = f(range);
            let new_changes = ChangeSet::of(result.edits, len);
            let new_mapped = new_changes.map(changes.desc(), false);
            for earlier in &mut ranges {
                *earlier = earlier.map(new_mapped.desc(), crate::Assoc::Before);
            }
            let map_by = changes.desc().map(new_changes.desc(), true);
            ranges.push(result.range.map(&map_by, crate::Assoc::Before));
            changes = changes.compose(&new_mapped);
            effects = map_effects(&effects, new_mapped.desc());
            effects.extend(map_effects(&result.effects, &map_by));
        }
        TransactionSpec {
            changes: Changes::Set(changes),
            selection: Some(Selection::new(ranges, self.selection.main_index())),
            effects,
            ..TransactionSpec::default()
        }
    }

    /// Replaces every selection range with `text`, leaving a caret after each. On the page a range reaching into a
    /// table keeps the table's pipes and delimiter row, and text going into a cell is written as a cell takes it
    /// (D17, [`crate::commands::table`]'s page replacement).
    pub fn replace_selection(&self, text: &str) -> TransactionSpec {
        let insert = Text::from_str(text);
        self.change_by_range(|range| match crate::commands::table::page_replace(self, range, text) {
            Some((edits, _, end)) => RangeChange { edits, range: SelRange::cursor(end), effects: Vec::new() },
            None => RangeChange {
                edits: vec![Edit::replace(range.from()..range.to(), insert.clone())],
                range: SelRange::cursor(range.from() + insert.len()),
                effects: Vec::new(),
            },
        })
    }
}
