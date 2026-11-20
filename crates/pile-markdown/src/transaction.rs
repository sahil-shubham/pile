//! Transactions: the only way state changes (I2). CodeMirror 6's model (`state/src/transaction.ts`, MIT,
//! © Marijn Haverbeke and others) without its extension system: a typed [`Origin`] instead of annotations, a
//! closed [`Effect`] enum, and filters as plain functions on [`Config`](crate::Config) (D4).

use std::any::Any;
use std::fmt;
use std::sync::Arc;

use crate::change::{Assoc, ChangeDesc, ChangeSet, Edit};
use crate::history::FromHistory;
use crate::selection::{SelRange, Selection};
use crate::state::EditorState;
use crate::syntax::Syntax;
use crate::text::Text;

/// What the user did, with CM6's parent relation as nesting (`Input::Type` is an input).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UserEvent {
    Input(Input),
    Delete(Delete),
    Select(Select),
    Undo,
    Redo,
    /// A structural command (Enter, list toggles, table operations, formatting), named.
    Structure(&'static str),
    /// A change from outside the editor: the file changed on disk, another device's writing merged in.
    External,
    /// A change written by an agent.
    Agent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Input {
    Type,
    /// IME composition: always joins the open undo group (D6).
    Compose,
    Paste,
    Drop,
    /// Find's replace, one match or all of them in one transaction (CM6's `input.replace`; E7,
    /// `e7/modes-find.md` §3.4). Isolated: one undo step each.
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delete {
    Backward,
    Forward,
    Selection,
    Cut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Select {
    Keyboard,
    Pointer,
    /// Stepping back through selections only ([`undo_selection`](crate::history::undo_selection)).
    Undo,
    Redo,
    /// Opening the host's folded frontmatter: the one selection change allowed to put an end inside it (D26).
    Unfold,
    /// Find going to a match (Enter, ⌘G, Esc on the bar): a jump, so typewriter mode centres it (E7,
    /// `e7/modes-find.md` §3.5).
    Search,
}

impl UserEvent {
    pub fn is_input(self) -> bool {
        matches!(self, UserEvent::Input(_))
    }

    pub fn is_delete(self) -> bool {
        matches!(self, UserEvent::Delete(_))
    }

    pub fn is_select(self) -> bool {
        matches!(self, UserEvent::Select(_))
    }
}

/// Where a transaction stands against the undo group around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Isolate {
    /// Don't join the group before.
    Before,
    /// Don't let the next transaction join this one's group.
    After,
    Full,
}

/// Whether and how a transaction enters the undo history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HistoryPolicy {
    #[default]
    Record,
    /// Not undoable; the history is mapped over it instead (external and agent edits).
    Skip,
    /// Recorded, with a barrier (D6: structural commands close the group on both sides).
    Isolate(Isolate),
}

/// Who made a transaction and how history treats it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Origin {
    pub user_event: Option<UserEvent>,
    pub history: HistoryPolicy,
    /// Made by someone other than the user here (another device, an agent, the file on disk).
    pub remote: bool,
    /// Milliseconds on the state's [`Clock`](crate::Clock); taken from it when `None`.
    pub time: Option<u64>,
}

impl Origin {
    pub fn user(event: UserEvent) -> Origin {
        Origin { user_event: Some(event), ..Origin::default() }
    }

    /// An edit from outside: never undoable here, never joins the user's undo (D6).
    pub fn external() -> Origin {
        Origin { user_event: Some(UserEvent::External), history: HistoryPolicy::Skip, remote: true, time: None }
    }

    pub fn agent() -> Origin {
        Origin { user_event: Some(UserEvent::Agent), history: HistoryPolicy::Skip, remote: true, time: None }
    }

    pub fn with_history(self, history: HistoryPolicy) -> Origin {
        Origin { history, ..self }
    }

    pub fn at(self, time: u64) -> Origin {
        Origin { time: Some(time), ..self }
    }

    /// The first spec that says something wins, field by field (CM6 reads the first annotation).
    fn merge(self, other: Origin) -> Origin {
        Origin {
            user_event: self.user_event.or(other.user_event),
            history: if self.history == HistoryPolicy::Record { other.history } else { self.history },
            remote: self.remote || other.remote,
            time: self.time.or(other.time),
        }
    }
}

/// An effect defined by the host (pile): a value that rides on a transaction and is mapped through changes.
pub trait HostEffect: Any + fmt::Debug + Send + Sync {
    /// This effect in the document after `changes`, or `None` if it no longer applies.
    fn map(&self, changes: &ChangeDesc) -> Option<Arc<dyn HostEffect>>;

    fn as_any(&self) -> &dyn Any;
}

/// Something a transaction does besides changing text and selection.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum Effect {
    /// A full parse finished in the background, made from `doc`. Applied only if the document is still that very
    /// text (the same rope, not just the same version: states branch); otherwise dropped, and the syntax stays
    /// stale until the host parses again.
    SyntaxParsed { doc: Text, syntax: Arc<Syntax> },
    Host(Arc<dyn HostEffect>),
    /// Opens (`true`) or closes a held undo group: while it is open every recorded edit joins one step, whatever
    /// its isolation (Vim's Insert session, from `o` to Esc, is one `u`), except that a paste or a drop is a step
    /// of its own and a pause of `HistoryConfig::held_pause_ms` starts the next step. Opening it again while it
    /// is open starts the next step too. An undo or redo closes it; edits from elsewhere are mapped over it as
    /// over any step.
    HoldHistory(bool),
}

impl Effect {
    /// This effect in the document after `changes`.
    pub fn map(&self, changes: &ChangeDesc) -> Option<Effect> {
        match self {
            // A parse of an older document never applies to a newer one (D4: mapped or discarded).
            Effect::SyntaxParsed { .. } => changes.is_empty().then(|| self.clone()),
            Effect::Host(effect) => effect.map(changes).map(Effect::Host),
            Effect::HoldHistory(_) => Some(self.clone()),
        }
    }

    /// The host effect, if it is a `T`.
    pub fn host<T: HostEffect>(&self) -> Option<&T> {
        match self {
            Effect::Host(effect) => effect.as_any().downcast_ref(),
            Effect::SyntaxParsed { .. } | Effect::HoldHistory(_) => None,
        }
    }
}

pub(crate) fn map_effects(effects: &[Effect], changes: &ChangeDesc) -> Vec<Effect> {
    if changes.is_empty() {
        return effects.to_vec();
    }
    effects.iter().filter_map(|effect| effect.map(changes)).collect()
}

/// The document changes of a spec: edits against its base document, or a ready change set.
#[derive(Clone, Debug)]
pub enum Changes {
    Edits(Vec<Edit>),
    Set(ChangeSet),
}

impl Default for Changes {
    fn default() -> Self {
        Changes::Edits(Vec::new())
    }
}

/// A description of a transaction, before it's resolved against a state.
#[derive(Clone, Debug)]
pub struct TransactionSpec {
    /// Against the start document, or with `sequential` against the document the specs before produce.
    pub changes: Changes,
    /// In the document after this spec's changes. `None` maps the current selection.
    pub selection: Option<Selection>,
    pub effects: Vec<Effect>,
    pub origin: Origin,
    pub scroll_into_view: bool,
    /// False skips change and transaction filters (undo always does).
    pub filter: bool,
    pub sequential: bool,
}

impl Default for TransactionSpec {
    fn default() -> Self {
        TransactionSpec {
            changes: Changes::default(),
            selection: None,
            effects: Vec::new(),
            origin: Origin::default(),
            scroll_into_view: false,
            filter: true,
            sequential: false,
        }
    }
}

impl TransactionSpec {
    pub fn edits(edits: impl IntoIterator<Item = Edit>) -> TransactionSpec {
        TransactionSpec { changes: Changes::Edits(edits.into_iter().collect()), ..TransactionSpec::default() }
    }

    pub fn select(selection: Selection) -> TransactionSpec {
        TransactionSpec { selection: Some(selection), ..TransactionSpec::default() }
    }

    pub fn effects(effects: impl IntoIterator<Item = Effect>) -> TransactionSpec {
        TransactionSpec { effects: effects.into_iter().collect(), ..TransactionSpec::default() }
    }

    pub fn with_selection(self, selection: Selection) -> TransactionSpec {
        TransactionSpec { selection: Some(selection), ..self }
    }

    pub fn with_origin(self, origin: Origin) -> TransactionSpec {
        TransactionSpec { origin, ..self }
    }

    pub fn with_user_event(self, event: UserEvent) -> TransactionSpec {
        TransactionSpec { origin: Origin { user_event: Some(event), ..self.origin }, ..self }
    }

    pub fn with_history(self, history: HistoryPolicy) -> TransactionSpec {
        TransactionSpec { origin: self.origin.with_history(history), ..self }
    }

    pub fn at(self, time: u64) -> TransactionSpec {
        TransactionSpec { origin: self.origin.at(time), ..self }
    }

    pub fn scrolled(self) -> TransactionSpec {
        TransactionSpec { scroll_into_view: true, ..self }
    }
}

/// A resolved change to a state: what it changes and why. Apply with [`EditorState::apply`] or
/// [`Transaction::state`].
#[derive(Clone)]
pub struct Transaction {
    start: EditorState,
    changes: ChangeSet,
    new_doc: Text,
    selection: Option<Selection>,
    effects: Vec<Effect>,
    origin: Origin,
    time: u64,
    scroll_into_view: bool,
    pub(crate) from_history: Option<FromHistory>,
}

impl fmt::Debug for Transaction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Transaction")
            .field("changes", &self.changes)
            .field("selection", &self.selection)
            .field("effects", &self.effects)
            .field("origin", &self.origin)
            .field("time", &self.time)
            .finish_non_exhaustive()
    }
}

impl Transaction {
    /// Asserts the change fits the start document, every changed range is on its char boundaries, and the
    /// selection is on char boundaries of the new document (I3).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        start: EditorState,
        changes: ChangeSet,
        selection: Option<Selection>,
        effects: Vec<Effect>,
        origin: Origin,
        scroll_into_view: bool,
        from_history: Option<FromHistory>,
    ) -> Transaction {
        let doc = start.doc();
        assert_eq!(changes.len(), doc.len(), "a change for a document of {} bytes, applied to one of {}", changes.len(), doc.len());
        for (from, to, _, _) in changes.desc().changed_ranges(true) {
            assert!(doc.is_char_boundary(from) && doc.is_char_boundary(to), "change {from}..{to} is not on char boundaries");
        }
        let new_doc = changes.apply(doc);
        if let Some(selection) = &selection {
            selection.check(&new_doc);
        }
        let time = origin.time.unwrap_or_else(|| start.config().clock.now_ms());
        Transaction { start, changes, new_doc, selection, effects, origin, time, scroll_into_view, from_history }
    }

    pub fn start_state(&self) -> &EditorState {
        &self.start
    }

    pub fn changes(&self) -> &ChangeSet {
        &self.changes
    }

    pub fn doc_changed(&self) -> bool {
        !self.changes.is_empty()
    }

    pub fn new_doc(&self) -> &Text {
        &self.new_doc
    }

    /// The selection this transaction sets explicitly, if any.
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }

    /// The selection after this transaction: the explicit one, or the start selection mapped.
    pub fn new_selection(&self) -> Selection {
        match &self.selection {
            Some(selection) => selection.clone(),
            None => self.start.selection().map(self.changes.desc(), Assoc::Before),
        }
    }

    pub fn effects(&self) -> &[Effect] {
        &self.effects
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    pub fn user_event(&self) -> Option<UserEvent> {
        self.origin.user_event
    }

    pub fn time(&self) -> u64 {
        self.time
    }

    pub fn scroll_into_view(&self) -> bool {
        self.scroll_into_view
    }

    /// The state this transaction produces.
    pub fn state(&self) -> EditorState {
        self.start.apply(self)
    }
}

/// What a change filter decides (CM6 `changeFilter`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeVerdict {
    Allow,
    /// Drop every change.
    Block,
    /// Drop the changes inside these `(from, to)` ranges of the start document (sorted, disjoint).
    Suppress(Vec<(usize, usize)>),
}

pub type ChangeFilter = Arc<dyn Fn(&Transaction) -> ChangeVerdict + Send + Sync>;
/// `None` keeps the transaction; `Some(specs)` replaces it with those specs, resolved unfiltered.
pub type TransactionFilter = Arc<dyn Fn(&Transaction) -> Option<Vec<TransactionSpec>> + Send + Sync>;
/// Effects that undo what a transaction's effects did, stored with its history event.
pub type InvertEffects = Arc<dyn Fn(&Transaction) -> Vec<Effect> + Send + Sync>;

struct Resolved {
    changes: ChangeSet,
    selection: Option<Selection>,
    effects: Vec<Effect>,
    origin: Origin,
    scroll_into_view: bool,
}

fn resolve_one(spec: TransactionSpec, doc_len: usize) -> Resolved {
    let changes = match spec.changes {
        Changes::Edits(edits) => ChangeSet::of(edits, doc_len),
        Changes::Set(set) => {
            assert_eq!(set.len(), doc_len, "mismatched change set length");
            set
        }
    };
    Resolved { changes, selection: spec.selection, effects: spec.effects, origin: spec.origin, scroll_into_view: spec.scroll_into_view }
}

/// CM6 `mergeTransaction` (`transaction.ts:310-328`).
fn merge(a: Resolved, b: Resolved, sequential: bool) -> Resolved {
    let (map_for_a, map_for_b, changes) = if sequential {
        let map_for_b = ChangeDesc::default();
        (b.changes.desc().clone(), map_for_b, a.changes.compose(&b.changes))
    } else {
        let mapped_b = b.changes.map(a.changes.desc(), false);
        let map_for_b = a.changes.desc().map(b.changes.desc(), true);
        (mapped_b.desc().clone(), map_for_b, a.changes.compose(&mapped_b))
    };
    let selection = match b.selection {
        Some(b_sel) => Some(b_sel.map(&map_for_b, Assoc::Before)),
        None => a.selection.map(|sel| sel.map(&map_for_a, Assoc::Before)),
    };
    let mut effects = map_effects(&a.effects, &map_for_a);
    effects.extend(map_effects(&b.effects, &map_for_b));
    Resolved { changes, selection, effects, origin: a.origin.merge(b.origin), scroll_into_view: a.scroll_into_view || b.scroll_into_view }
}

/// Resolves specs into one transaction, through the state's filters unless a spec turns them off.
pub(crate) fn resolve(state: &EditorState, specs: Vec<TransactionSpec>, mut filter: bool, from_history: Option<FromHistory>) -> Transaction {
    let doc_len = state.doc().len();
    let mut specs = specs.into_iter();
    let first = specs.next().unwrap_or_default();
    filter &= first.filter;
    let mut resolved = resolve_one(first, doc_len);
    for spec in specs {
        filter &= spec.filter;
        let sequential = spec.sequential;
        let len = if sequential { resolved.changes.new_len() } else { doc_len };
        resolved = merge(resolved, resolve_one(spec, len), sequential);
    }
    let tr = Transaction::new(
        state.clone(),
        resolved.changes,
        resolved.selection,
        resolved.effects,
        resolved.origin,
        resolved.scroll_into_view,
        from_history,
    );
    if filter { filter_transaction(tr) } else { tr }
}

/// CM6 `filterTransaction` (`transaction.ts:356-390`): the frontmatter fold's protection, then change filters,
/// then transaction filters in reverse. A transaction filter's replacement is resolved unfiltered, so the fold's
/// protection runs again over it: no host filter can write into a folded frontmatter for the user.
fn filter_transaction(mut tr: Transaction) -> Transaction {
    let state = tr.start.clone();
    let fold = state.fold().map(|fold| fold.end);
    let remote = tr.origin.remote;
    if let Some(page) = fold
        && !remote
    {
        tr = protect_fold(tr, page);
    }
    let config = state.config().clone();
    let mut verdict = ChangeVerdict::Allow;
    for filter in &config.change_filters {
        match filter(&tr) {
            ChangeVerdict::Allow => {}
            ChangeVerdict::Block => {
                verdict = ChangeVerdict::Block;
                break;
            }
            ChangeVerdict::Suppress(ranges) => {
                verdict = ChangeVerdict::Suppress(match verdict {
                    ChangeVerdict::Suppress(prev) => join_ranges(&prev, &ranges),
                    _ => ranges,
                })
            }
        }
    }
    if verdict != ChangeVerdict::Allow {
        let (changes, back) = match verdict {
            ChangeVerdict::Block => (ChangeSet::empty(state.doc().len()), tr.changes.desc().inverted()),
            ChangeVerdict::Suppress(ranges) => {
                let (changes, filtered) = tr.changes.filter(&ranges);
                let back = filtered.map(changes.desc(), false).inverted();
                (changes, back)
            }
            ChangeVerdict::Allow => unreachable!(),
        };
        let selection = tr.selection.as_ref().map(|sel| sel.map(&back, Assoc::Before));
        let effects = map_effects(&tr.effects, &back);
        tr = Transaction::new(state.clone(), changes, selection, effects, tr.origin, tr.scroll_into_view, tr.from_history.take());
    }
    let mut replaced = false;
    for filter in config.transaction_filters.iter().rev() {
        if let Some(specs) = filter(&tr) {
            tr = resolve(&state, specs, false, None);
            replaced = true;
        }
    }
    // A user's transaction stays protected whatever origin its replacement claims; a remote one only while its
    // replacement is remote too.
    if replaced
        && let Some(page) = fold
        && !(remote && tr.origin.remote)
    {
        tr = protect_fold(tr, page);
    }
    tr
}

/// The fold's protection (D26): while the host's frontmatter is folded, a user's transaction changes nothing
/// before the page start `page` (an insertion at it stays) and leaves no selection end before the page start of
/// its new document, unless it is the opening ([`Select::Unfold`]). Undo, redo and remote edits don't come here.
fn protect_fold(mut tr: Transaction, page: usize) -> Transaction {
    let state = tr.start.clone();
    if tr.changes.desc().changed_ranges(true).iter().any(|&(from, ..)| from < page) {
        // Split each change at the page start: what lies before it is cut, insertions with it (an insertion at 0
        // too, which `ChangeSet::filter` would keep at its range's edge); an insertion at the page start stays.
        let len = state.doc().len();
        let (mut kept, mut cut) = (Vec::new(), Vec::new());
        for c in tr.changes.changes(true) {
            if c.from_a >= page {
                kept.push(Edit::replace(c.from_a..c.to_a, c.inserted));
            } else if c.to_a > page {
                cut.push(Edit::replace(c.from_a..page, c.inserted));
                kept.push(Edit::delete(page..c.to_a));
            } else {
                cut.push(Edit::replace(c.from_a..c.to_a, c.inserted));
            }
        }
        let changes = ChangeSet::of(kept, len);
        let back = ChangeSet::of(cut, len).desc().map(changes.desc(), false).inverted();
        let selection = tr.selection.as_ref().map(|sel| sel.map(&back, Assoc::Before));
        let effects = map_effects(&tr.effects, &back);
        tr = Transaction::new(state.clone(), changes, selection, effects, tr.origin, tr.scroll_into_view, tr.from_history.take());
    }
    // The opening, and selections stepped back to from history (which reopen the fold, as undo does).
    if matches!(tr.user_event(), Some(UserEvent::Select(Select::Unfold | Select::Undo | Select::Redo))) {
        return tr;
    }
    let selection = tr.new_selection();
    // An empty line inserted at the page start right below the closing line becomes the frontmatter's, which
    // moves the page start: only then is the new state worth working out.
    let inserted_at_page = tr.changes.desc().changed_ranges(true).iter().find(|&&(from, ..)| from == page).map(|&(_, _, _, to_b)| to_b);
    let page = match inserted_at_page {
        Some(end) if selection.ranges().iter().any(|r| r.from() <= end) => tr.state().page_start(),
        _ => page,
    };
    if selection.ranges().iter().all(|r| r.from() >= page) {
        return tr;
    }
    let ranges = selection.ranges().iter().map(|r| {
        let (anchor, head) = (r.anchor().max(page), r.head().max(page));
        if anchor == head { SelRange::cursor(head).with_assoc(r.assoc()) } else { SelRange::range(anchor, head) }
    });
    let selection = Selection::new(ranges, selection.main_index());
    Transaction::new(state, tr.changes, Some(selection), tr.effects, tr.origin, tr.scroll_into_view, tr.from_history)
}

/// The union of two sorted lists of `(from, to)` ranges.
fn join_ranges(a: &[(usize, usize)], b: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = a.iter().chain(b).copied().collect();
    all.sort();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (from, to) in all {
        match out.last_mut() {
            Some(last) if last.1 >= from => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}
