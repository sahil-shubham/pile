//! `EditorState`: an immutable value, changed only by applying a [`Transaction`] (I2, D4).

use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use crate::change::{ChangeSet, Edit};
use crate::commands::words::{Uax29, WordBreaker};
use crate::decoration::LineBreaks;
use crate::history::{History, HistoryConfig};
use crate::selection::{SelRange, Selection};
use crate::syntax::{SYNC_PARSE_LIMIT, Syntax};
use crate::text::Text;
use crate::transaction::{
    self, ChangeFilter, Changes, Effect, InvertEffects, Transaction, TransactionFilter, TransactionSpec, map_effects,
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
}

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
            .finish()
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
    /// A state with the caret at the start.
    pub fn new(doc: Text, config: Arc<Config>) -> EditorState {
        EditorState::with_selection(doc, Selection::cursor(0), config)
    }

    /// A state with `selection`. The document is parsed now, or, above the configured limit, shown as plain
    /// paragraphs until a background parse arrives as [`Effect::SyntaxParsed`].
    pub fn with_selection(doc: Text, selection: Selection, config: Arc<Config>) -> EditorState {
        selection.check(&doc);
        let selection = if config.multiple_selections { selection } else { selection.as_single() };
        let syntax = if doc.len() > config.sync_parse_limit { Syntax::unparsed(&doc) } else { Syntax::parse(&doc) };
        EditorState { doc, version: 0, selection, history: Arc::new(History::default()), syntax: Arc::new(syntax), config }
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

    /// The parsed document (D7, D8).
    pub fn syntax(&self) -> &Arc<Syntax> {
        &self.syntax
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
        let mut syntax = if tr.doc_changed() {
            Arc::new(self.syntax.update_with_limit(&self.doc, &doc, tr.changes(), self.config.sync_parse_limit))
        } else {
            self.syntax.clone()
        };
        for effect in tr.effects() {
            if let Effect::SyntaxParsed { doc: parsed_from, syntax: parsed } = effect
                && parsed_from.ptr_eq(&doc)
            {
                syntax = Arc::new(syntax.adopt(parsed));
            }
        }
        EditorState { doc, version, selection, history, syntax, config: self.config.clone() }
    }

    /// A state with a different configuration; document, selection and history are kept.
    pub fn reconfigure(&self, config: Arc<Config>) -> EditorState {
        EditorState { config, ..self.clone() }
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

    /// Replaces every selection range with `text`, leaving a caret after each.
    pub fn replace_selection(&self, text: &str) -> TransactionSpec {
        let insert = Text::from_str(text);
        self.change_by_range(|range| RangeChange {
            edits: vec![Edit::replace(range.from()..range.to(), insert.clone())],
            range: SelRange::cursor(range.from() + insert.len()),
            effects: Vec::new(),
        })
    }
}
