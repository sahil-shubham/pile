//! Undo history: inverted changes, Typora's grouping, explicit barriers (D6). Ported from CodeMirror 6's
//! `commands/src/history.ts` (MIT, © Marijn Haverbeke and others).
//!
//! An event stores the inverted change, inverted effects, the selection before it and the selections after
//! it, so memory follows the edit, not the document. Remote changes (`HistoryPolicy::Skip`) are mapped into
//! the top event eagerly and into older ones as they're popped.

use std::fmt;
use std::sync::Arc;

use crate::change::{Assoc, ChangeDesc, ChangeSet};
use crate::state::{Config, EditorState};
use crate::transaction::{
    self, Changes, Effect, HistoryPolicy, Input, Isolate, Select, Transaction, TransactionSpec, UserEvent, map_effects,
};

/// How edits join into undo steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    /// Typora's rule: a step runs for `window_ms` from its first edit, and switching between typing and
    /// deleting starts a new one (`research/typora/source.md` §8).
    FromStart { window_ms: u64 },
    /// CodeMirror 6's rule: edits join while each comes within `delay_ms` of the last.
    SinceLast { delay_ms: u64 },
    /// Every transaction is its own step.
    Off,
}

/// Decides, for an edit that may join the open step, whether it does. Gets the transaction and whether its
/// change touches the step's (CM6 `joinToEvent`).
pub type JoinFn = Arc<dyn Fn(&Transaction, bool) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct HistoryConfig {
    /// Steps kept at least (CM6 `minDepth`).
    pub min_depth: usize,
    pub grouping: Grouping,
    /// `None` joins edits that touch the open step's.
    pub join: Option<JoinFn>,
    /// A pause this long ends a held group's step: the next edit starts another step in the same group, so an
    /// Insert session left open for hours is never one undo of it all.
    pub held_pause_ms: u64,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        HistoryConfig { min_depth: 100, grouping: Grouping::FromStart { window_ms: 3000 }, join: None, held_pause_ms: 120_000 }
    }
}

impl fmt::Debug for HistoryConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistoryConfig")
            .field("min_depth", &self.min_depth)
            .field("grouping", &self.grouping)
            .field("join", &self.join.is_some())
            .finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Done,
    Undone,
}

/// Marks a transaction made by undo or redo: the branch it came from and what's left of it.
#[derive(Clone)]
pub(crate) struct FromHistory {
    side: Side,
    rest: Branch,
    selection: crate::Selection,
}

#[derive(Clone, Debug)]
struct HistEvent {
    /// `None` only for a selection-only event at the bottom of a branch.
    changes: Option<ChangeSet>,
    effects: Vec<Effect>,
    /// Remote changes not yet mapped into the events below this one.
    mapped: Option<ChangeDesc>,
    selection_before: Option<crate::Selection>,
    selections_after: Vec<crate::Selection>,
}

type Branch = Vec<Arc<HistEvent>>;

const MAX_SELECTIONS_PER_EVENT: usize = 200;

impl HistEvent {
    /// The event for a transaction, or `None` if it changes nothing undoable.
    fn from_transaction(tr: &Transaction, selection: Option<&crate::Selection>, config: &Config) -> Option<HistEvent> {
        let effects: Vec<Effect> = config.invert_effects.iter().flat_map(|invert| invert(tr)).collect();
        if effects.is_empty() && tr.changes().is_empty() {
            return None;
        }
        let start = tr.start_state();
        Some(HistEvent {
            changes: Some(tr.changes().invert(start.doc())),
            effects,
            mapped: None,
            selection_before: Some(selection.unwrap_or(start.selection()).clone()),
            selections_after: Vec::new(),
        })
    }

    fn selection(selections: Vec<crate::Selection>) -> HistEvent {
        HistEvent { changes: None, effects: Vec::new(), mapped: None, selection_before: None, selections_after: selections }
    }

    fn with_selections_after(&self, selections_after: Vec<crate::Selection>) -> HistEvent {
        HistEvent { selections_after, ..self.clone() }
    }
}

/// The undo and redo branches, and what the open group needs to decide whether the next edit joins it.
#[derive(Clone, Default)]
pub struct History {
    done: Branch,
    undone: Branch,
    /// Time of the last recorded transaction; `None` when the group is closed.
    prev_time: Option<u64>,
    /// Time the open group started.
    group_started: u64,
    prev_user_event: Option<UserEvent>,
    /// A held group is open ([`Effect::HoldHistory`]): recorded edits join regardless of isolation, short of a
    /// paste, a drop or a pause.
    held: bool,
    /// The held group has its step: the top event, which the next recorded edit joins.
    held_step: bool,
}

impl fmt::Debug for History {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("History").field("undo_depth", &self.undo_depth()).field("redo_depth", &self.redo_depth()).finish()
    }
}

fn update_branch(branch: &[Arc<HistEvent>], to: usize, max_len: usize, event: HistEvent) -> Branch {
    let start = if to + 1 > max_len + 20 { to - max_len - 1 } else { 0 };
    let mut out: Branch = branch[start..to].to_vec();
    out.push(Arc::new(event));
    out
}

/// Whether the ranges `a` changed touch the ranges `b` changed, in the document between them.
fn is_adjacent(a: &ChangeDesc, b: &ChangeDesc) -> bool {
    let ranges = a.changed_ranges(false);
    b.changed_ranges(false).iter().any(|&(_, _, from_b, to_b)| ranges.iter().any(|&(from, to, _, _)| to_b >= from && from_b <= to))
}

fn eq_selection_shape(a: &crate::Selection, b: &crate::Selection) -> bool {
    a.ranges().len() == b.ranges().len() && a.ranges().iter().zip(b.ranges()).all(|(x, y)| x.is_empty() == y.is_empty())
}

fn add_selection(branch: &[Arc<HistEvent>], selection: &crate::Selection) -> Branch {
    let Some(last) = branch.last() else {
        return vec![Arc::new(HistEvent::selection(vec![selection.clone()]))];
    };
    let keep_from = last.selections_after.len().saturating_sub(MAX_SELECTIONS_PER_EVENT);
    let mut selections = last.selections_after[keep_from..].to_vec();
    if selections.last().is_some_and(|prev| prev.eq_with(selection, false)) {
        return branch.to_vec();
    }
    selections.push(selection.clone());
    update_branch(branch, branch.len() - 1, usize::MAX / 2, last.with_selections_after(selections))
}

/// The branch with its top event's last selection removed (that event has at least one).
fn pop_selection(branch: &[Arc<HistEvent>]) -> Branch {
    let mut out = branch.to_vec();
    let last = out.last_mut().expect("a non-empty branch");
    let mut selections = last.selections_after.clone();
    selections.pop();
    *last = Arc::new(last.with_selections_after(selections));
    out
}

/// Maps the top event over `mapping`; events mapped away entirely are dropped and the mapping moves down.
fn add_mapping_to_branch(branch: &[Arc<HistEvent>], mut mapping: ChangeDesc) -> Branch {
    let mut length = branch.len();
    let mut selections: Vec<crate::Selection> = Vec::new();
    while length > 0 {
        let event = map_event(&branch[length - 1], &mapping, &selections);
        if event.changes.as_ref().is_some_and(|changes| !changes.is_empty()) || !event.effects.is_empty() {
            let mut out = branch[..length].to_vec();
            out[length - 1] = Arc::new(event);
            return out;
        }
        // Only a selection-only event lacks a mapping, and it is always the last one left.
        if let Some(mapped) = event.mapped {
            mapping = mapped;
        }
        length -= 1;
        selections = event.selections_after;
    }
    if selections.is_empty() { Vec::new() } else { vec![Arc::new(HistEvent::selection(selections))] }
}

fn map_event(event: &HistEvent, mapping: &ChangeDesc, extra_selections: &[crate::Selection]) -> HistEvent {
    let mut selections: Vec<crate::Selection> = event.selections_after.iter().map(|sel| sel.map(mapping, Assoc::Before)).collect();
    selections.extend_from_slice(extra_selections);
    let Some(changes) = &event.changes else {
        return HistEvent::selection(selections);
    };
    let mapped_changes = changes.map(mapping, false);
    let before = mapping.map(changes.desc(), true);
    let full_mapping = match &event.mapped {
        Some(mapped) => mapped.compose(&before),
        None => before.clone(),
    };
    HistEvent {
        changes: Some(mapped_changes),
        effects: map_effects(&event.effects, mapping),
        mapped: Some(full_mapping),
        selection_before: event.selection_before.as_ref().map(|sel| sel.map(&before, Assoc::Before)),
        selections_after: selections,
    }
}

/// Typing and deleting are different kinds of step under Typora's rule.
fn same_kind(a: Option<UserEvent>, b: Option<UserEvent>) -> bool {
    let kind = |event: Option<UserEvent>| match event {
        Some(UserEvent::Input(_)) => 1,
        Some(UserEvent::Delete(_)) => 2,
        _ => 0,
    };
    kind(a) == kind(b)
}

/// Events that may join an open step: typing and deleting (CM6 `joinableUserEvent`), or no event at all.
fn joinable(event: Option<UserEvent>) -> bool {
    matches!(event, None | Some(UserEvent::Input(Input::Type | Input::Compose)) | Some(UserEvent::Delete(_)))
}

/// A paste or a drop: a step of its own, in a held group too.
fn pasted(event: Option<UserEvent>) -> bool {
    matches!(event, Some(UserEvent::Input(Input::Paste | Input::Drop)))
}

impl History {
    /// Undoable steps.
    pub fn undo_depth(&self) -> usize {
        depth(&self.done)
    }

    pub fn redo_depth(&self) -> usize {
        depth(&self.undone)
    }

    fn isolate(&self) -> History {
        History { prev_time: None, ..self.clone() }
    }

    /// Whether a held group is open (it ends at an undo or redo too, not only when let go).
    pub fn is_held(&self) -> bool {
        self.held
    }

    /// Opens or closes a held group. Opening closes the group before, so the session is a step of its own.
    fn hold(&self, open: bool) -> History {
        History { prev_time: None, held: open, held_step: false, ..self.clone() }
    }

    /// The history after `tr` (CM6's history field `update`).
    pub(crate) fn apply(&self, tr: &Transaction, config: &Config) -> History {
        if let Some(from) = &tr.from_history {
            let item = HistEvent::from_transaction(tr, Some(&from.selection), config);
            let other = if from.side == Side::Done { &self.undone } else { &self.done };
            let other = match item {
                Some(item) => update_branch(other, other.len(), config.history.min_depth, item),
                None => add_selection(other, tr.start_state().selection()),
            };
            let (done, undone) = if from.side == Side::Done { (from.rest.clone(), other) } else { (other, from.rest.clone()) };
            // An undo or redo ends a held group (as gpui-base's `end_undo_group` did for Vim's `u`).
            return History { done, undone, prev_time: None, group_started: 0, prev_user_event: None, held: false, held_step: false };
        }

        let hold = tr.effects().iter().rev().find_map(|effect| match effect {
            Effect::HoldHistory(open) => Some(*open),
            _ => None,
        });
        let this = match hold {
            Some(open) => self.hold(open),
            None => self.clone(),
        };
        let origin = tr.origin();
        let isolate = match origin.history {
            HistoryPolicy::Isolate(isolate) => Some(isolate),
            _ => None,
        };
        let mut state = if matches!(isolate, Some(Isolate::Full | Isolate::Before)) { this.isolate() } else { this };

        if origin.history == HistoryPolicy::Skip {
            return if tr.changes().is_empty() { state } else { state.add_mapping(tr.changes().desc()) };
        }

        let time = tr.time();
        if let Some(event) = HistEvent::from_transaction(tr, None, config) {
            state = state.add_changes(event, time, origin.user_event, config, tr);
        } else if tr.selection().is_some() {
            state = state.add_selection(tr.start_state().selection(), time, origin.user_event, config);
        }

        if matches!(isolate, Some(Isolate::Full | Isolate::After)) {
            state = state.isolate();
        }
        state
    }

    fn in_window(&self, time: u64, config: &Config, user_event: Option<UserEvent>) -> bool {
        let Some(prev_time) = self.prev_time else { return false };
        match config.history.grouping {
            Grouping::Off => false,
            Grouping::SinceLast { delay_ms } => time.saturating_sub(prev_time) < delay_ms,
            Grouping::FromStart { window_ms } => {
                time.saturating_sub(self.group_started) < window_ms && same_kind(self.prev_user_event, user_event)
            }
        }
    }

    fn add_changes(&self, event: HistEvent, time: u64, user_event: Option<UserEvent>, config: &Config, tr: &Transaction) -> History {
        let compose = user_event == Some(UserEvent::Input(Input::Compose));
        let last = self.done.last();
        let join = match (last, &event.changes) {
            (Some(last), Some(_)) if self.held => {
                self.held_step
                    && last.changes.as_ref().is_some_and(|c| !c.is_empty())
                    && !pasted(user_event)
                    && !pasted(self.prev_user_event)
                    && self.prev_time.is_none_or(|prev| time.saturating_sub(prev) < config.history.held_pause_ms)
            }
            (Some(last), Some(changes)) if last.changes.as_ref().is_some_and(|c| !c.is_empty()) && joinable(user_event) => {
                let last_changes = last.changes.as_ref().expect("checked");
                compose
                    || (last.selections_after.is_empty() && self.in_window(time, config, user_event) && {
                        let adjacent = is_adjacent(last_changes.desc(), changes.desc());
                        match &config.history.join {
                            Some(join) => join(tr, adjacent),
                            None => adjacent,
                        }
                    })
            }
            _ => false,
        };
        let (done, group_started) = if join {
            let last = last.expect("joining needs a step");
            let last_changes = last.changes.as_ref().expect("joining needs changes");
            let mut effects = map_effects(&event.effects, last_changes.desc());
            effects.extend(last.effects.iter().cloned());
            let merged = HistEvent {
                changes: Some(event.changes.expect("an event with changes").compose(last_changes)),
                effects,
                mapped: last.mapped.clone(),
                selection_before: last.selection_before.clone(),
                selections_after: Vec::new(),
            };
            (update_branch(&self.done, self.done.len() - 1, config.history.min_depth, merged), self.group_started)
        } else {
            (update_branch(&self.done, self.done.len(), config.history.min_depth, event), time)
        };
        History {
            done,
            undone: Vec::new(),
            prev_time: Some(time),
            group_started,
            prev_user_event: user_event,
            held: self.held,
            held_step: self.held,
        }
    }

    fn add_selection(&self, selection: &crate::Selection, time: u64, user_event: Option<UserEvent>, config: &Config) -> History {
        let last = self.done.last().map(|event| event.selections_after.as_slice()).unwrap_or_default();
        let window = match config.history.grouping {
            Grouping::Off => 0,
            Grouping::SinceLast { delay_ms } => delay_ms,
            Grouping::FromStart { window_ms } => window_ms,
        };
        if let (Some(prev_sel), Some(prev_time)) = (last.last(), self.prev_time)
            && time.saturating_sub(prev_time) < window
            && user_event == self.prev_user_event
            && user_event.is_some_and(UserEvent::is_select)
            && eq_selection_shape(prev_sel, selection)
        {
            return self.clone();
        }
        History {
            done: add_selection(&self.done, selection),
            undone: self.undone.clone(),
            prev_time: Some(time),
            prev_user_event: user_event,
            ..self.clone()
        }
    }

    fn add_mapping(&self, mapping: &ChangeDesc) -> History {
        let done = add_mapping_to_branch(&self.done, mapping.clone());
        // A held step mapped away entirely is gone: the next edit starts the group's step again.
        let held_step = self.held_step && done.len() == self.done.len() && done.last().is_some_and(|event| event.changes.is_some());
        History { done, undone: add_mapping_to_branch(&self.undone, mapping.clone()), held_step, ..self.clone() }
    }

    fn pop(&self, side: Side, state: &EditorState, only_selection: bool) -> Option<Transaction> {
        let branch = if side == Side::Done { &self.done } else { &self.undone };
        let event = branch.last()?;
        let selection = event
            .selections_after
            .first()
            .cloned()
            .or_else(|| {
                let changes = event.changes.as_ref()?;
                Some(event.selection_before.as_ref()?.map(&changes.desc().inverted(), Assoc::After))
            })
            .unwrap_or_else(|| state.selection().clone());
        if only_selection && !event.selections_after.is_empty() {
            let spec = TransactionSpec {
                selection: event.selections_after.last().cloned(),
                scroll_into_view: true,
                ..TransactionSpec::default()
            }
            .with_user_event(UserEvent::Select(if side == Side::Done { Select::Undo } else { Select::Redo }));
            let from = FromHistory { side, rest: pop_selection(branch), selection };
            return Some(transaction::resolve(state, vec![spec], true, Some(from)));
        }
        let changes = event.changes.clone()?;
        let mut rest: Branch = branch[..branch.len() - 1].to_vec();
        if let Some(mapped) = &event.mapped {
            rest = add_mapping_to_branch(&rest, mapped.clone());
        }
        let spec = TransactionSpec {
            changes: Changes::Set(changes),
            selection: event.selection_before.clone(),
            effects: event.effects.clone(),
            scroll_into_view: true,
            filter: false,
            ..TransactionSpec::default()
        }
        .with_user_event(if side == Side::Done { UserEvent::Undo } else { UserEvent::Redo });
        Some(transaction::resolve(state, vec![spec], false, Some(FromHistory { side, rest, selection })))
    }
}

fn depth(branch: &[Arc<HistEvent>]) -> usize {
    branch.len() - usize::from(branch.first().is_some_and(|event| event.changes.is_none()))
}

/// The transaction that undoes the last step, or `None` if there is none or the state is read-only. Undo
/// never passes through filters and always scrolls the selection into view.
pub fn undo(state: &EditorState) -> Option<Transaction> {
    if state.config().read_only {
        return None;
    }
    state.history().pop(Side::Done, state, false)
}

pub fn redo(state: &EditorState) -> Option<Transaction> {
    if state.config().read_only {
        return None;
    }
    state.history().pop(Side::Undone, state, false)
}

/// Undoes the last selection change, or the last step if there was none since it.
pub fn undo_selection(state: &EditorState) -> Option<Transaction> {
    state.history().pop(Side::Done, state, true)
}

pub fn redo_selection(state: &EditorState) -> Option<Transaction> {
    state.history().pop(Side::Undone, state, true)
}

#[cfg(test)]
mod tests;
