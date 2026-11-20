//! CodeMirror 6's `commands/test/test-history.ts`, ported, then Typora's grouping and pile's own cases (D6).

use std::sync::{Arc, Mutex};

use proptest::prelude::*;

use super::*;
use crate::change::Edit;
use crate::selection::{SelRange, Selection};
use crate::state::{Config, EditorState, ManualClock};
use crate::text::Text;
use crate::transaction::{Delete, HostEffect, Origin};

const NOW: u64 = 1_000_000;

/// CM6's test setup: 500 ms since the last edit, multiple selections, a clock that stands still.
fn cm6_config() -> Config {
    Config {
        history: HistoryConfig { grouping: Grouping::SinceLast { delay_ms: 500 }, ..HistoryConfig::default() },
        clock: ManualClock::new(NOW),
        multiple_selections: true,
        ..Config::default()
    }
}

fn mk_state(doc: &str) -> EditorState {
    EditorState::new(Text::from_str(doc), Arc::new(cm6_config()))
}

fn mk_with(config: Config, doc: &str) -> EditorState {
    EditorState::new(Text::from_str(doc), Arc::new(config))
}

fn ty(state: &EditorState, text: &str) -> EditorState {
    ty_at(state, text, state.doc().len())
}

fn ty_at(state: &EditorState, text: &str, at: usize) -> EditorState {
    state.update(TransactionSpec::edits([Edit::insert(at, text)])).state()
}

fn timed_type(state: &EditorState, text: &str, time: u64) -> EditorState {
    state.update(TransactionSpec::edits([Edit::insert(state.doc().len(), text)]).at(time)).state()
}

fn receive(state: &EditorState, text: &str, from: usize, to: usize) -> EditorState {
    state.update(TransactionSpec::edits([Edit::replace(from..to, text)]).with_history(HistoryPolicy::Skip)).state()
}

fn isolate_before(state: &EditorState) -> EditorState {
    state.update(TransactionSpec::default().with_history(HistoryPolicy::Isolate(Isolate::Before))).state()
}

fn select(state: &EditorState, selection: Selection) -> EditorState {
    state.update(TransactionSpec::select(selection)).state()
}

fn command(state: &EditorState, cmd: fn(&EditorState) -> Option<Transaction>) -> EditorState {
    cmd(state).expect("the command should apply").state()
}

fn doc(state: &EditorState) -> String {
    state.doc().to_string()
}

fn heads(state: &EditorState) -> Vec<usize> {
    state.selection().ranges().iter().map(|r| r.head()).collect()
}

#[test]
fn undoes_a_change() {
    let state = ty(&mk_state(""), "newtext");
    assert_eq!(doc(&command(&state, undo)), "");
}

#[test]
fn undoes_nearby_changes_in_one_step() {
    let state = ty(&ty(&mk_state(""), "new"), "text");
    assert_eq!(doc(&command(&state, undo)), "");
}

#[test]
fn redoes_a_change() {
    let state = ty(&mk_state(""), "newtext");
    assert_eq!(doc(&command(&command(&state, undo), redo)), "newtext");
}

#[test]
fn redoes_nearby_changes_in_one_step() {
    let state = ty(&ty(&mk_state(""), "new"), "text");
    assert_eq!(doc(&command(&command(&state, undo), redo)), "newtext");
}

#[test]
fn puts_the_cursor_after_the_change_on_redo() {
    let state = mk_state("one\n\ntwo");
    let state = state.update(TransactionSpec::edits([Edit::insert(3, "!")]).with_selection(Selection::cursor(4))).state();
    let state = select(&state, Selection::cursor(state.doc().len()));
    let state = command(&command(&state, undo), redo);
    assert_eq!(state.selection().main().head(), 4);
}

#[test]
fn restores_selection_on_undo_redo_undo() {
    let state = select(&mk_state("1\n2\n3"), Selection::cursor(5));
    let state = state.update(TransactionSpec::edits([Edit::insert(5, ".")]).with_selection(Selection::cursor(6))).state();
    let state = select(&state, Selection::cursor(0));
    let state = command(&state, undo);
    assert_eq!(state.selection().main().head(), 5);
    let state = command(&select(&state, Selection::cursor(0)), redo);
    assert_eq!(state.selection().main().head(), 6);
    let state = command(&select(&state, Selection::cursor(0)), undo);
    assert_eq!(state.selection().main().head(), 5);
}

#[test]
fn tracks_multiple_levels_of_history() {
    let state = ty(&mk_state("one"), "new");
    let state = ty(&state, "text");
    let state = ty_at(&state, "some", 0);
    assert_eq!(doc(&state), "someonenewtext");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "onenewtext");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "one");
    let state = command(&state, redo);
    assert_eq!(doc(&state), "onenewtext");
    let state = command(&state, redo);
    assert_eq!(doc(&state), "someonenewtext");
    assert_eq!(doc(&command(&state, undo)), "onenewtext");
}

#[test]
fn starts_a_new_event_when_the_delay_elapses() {
    let mut config = cm6_config();
    config.history.grouping = Grouping::SinceLast { delay_ms: 1000 };
    let state = timed_type(&mk_with(config, ""), "a", 1000);
    let state = timed_type(&state, "b", 1600);
    assert_eq!(state.history().undo_depth(), 1);
    let state = timed_type(&state, "c", 2700);
    assert_eq!(state.history().undo_depth(), 2);
    let state = timed_type(&command(&state, undo), "d", 2800);
    assert_eq!(state.history().undo_depth(), 2);
}

#[test]
fn supports_a_custom_join_predicate() {
    let mut config = cm6_config();
    config.history.join = Some(Arc::new(|tr: &Transaction, adjacent: bool| {
        adjacent && !tr.changes().changes(false).iter().any(|c| c.inserted.to_string().starts_with(' '))
    }));
    let mut state = mk_with(config, "");
    for ch in ["a", "b", " ", "c", "d"] {
        state = ty(&state, ch);
    }
    assert_eq!(doc(&state), "ab cd");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "ab");
    assert_eq!(doc(&command(&state, undo)), "");
}

#[test]
fn allows_changes_that_are_not_part_of_the_history() {
    let state = ty(&mk_state(""), "hello");
    let state = receive(&state, "oops", 0, 0);
    let state = receive(&state, "!", 9, 9);
    assert_eq!(doc(&command(&state, undo)), "oops!");
}

#[test]
fn an_undo_that_adds_no_redo_item_is_not_confusing() {
    let state = ty_at(&mk_state("ab"), "cd", 1);
    let state = receive(&state, "123", 0, 4);
    assert!(undo(&state).is_none());
    assert!(redo(&state).is_none());
}

#[test]
fn accurately_maps_changes_through_each_other() {
    let state = mk_state("123");
    let state = state
        .update(TransactionSpec::edits([Edit::replace(0..1, "ab"), Edit::replace(1..2, "cd"), Edit::replace(2..3, "ef")]))
        .state();
    let state = receive(&state, "!!!!!!!!", 2, 2);
    let state = command(&command(&state, undo), redo);
    assert_eq!(doc(&state), "ab!!!!!!!!cdef");
}

#[test]
fn handles_complex_editing_sequences() {
    let state = ty(&mk_state(""), "hello");
    let state = ty(&isolate_before(&state), "!");
    let state = receive(&state, "....", 0, 0);
    let state = ty_at(&state, "\n\n", 2);
    assert_eq!(doc(&state), "..\n\n..hello!");
    let state = receive(&state, "\n\n", 1, 1);
    let state = command(&command(&state, undo), undo);
    assert_eq!(doc(&state), ".\n\n...hello");
    assert_eq!(doc(&command(&state, undo)), ".\n\n...");
}

#[test]
fn supports_overlapping_edits() {
    let state = isolate_before(&ty(&mk_state(""), "hello"));
    let state = state.update(TransactionSpec::edits([Edit::delete(0..5)])).state();
    assert_eq!(doc(&state), "");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "hello");
    assert_eq!(doc(&command(&state, undo)), "");
}

#[test]
fn supports_overlapping_edits_that_are_not_collapsed() {
    let state = receive(&mk_state(""), "h", 0, 0);
    let state = isolate_before(&ty(&state, "ello"));
    let state = state.update(TransactionSpec::edits([Edit::delete(0..5)])).state();
    assert_eq!(doc(&state), "");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "hello");
    assert_eq!(doc(&command(&state, undo)), "h");
}

#[test]
fn supports_overlapping_unsynced_deletes() {
    let state = isolate_before(&ty(&mk_state(""), "hi"));
    let state = ty(&state, "hello");
    let state = state.update(TransactionSpec::edits([Edit::delete(0..7)]).with_history(HistoryPolicy::Skip)).state();
    assert_eq!(doc(&state), "");
    assert!(undo(&state).is_none());
}

#[test]
fn goes_back_and_forth_through_history_multiple_times() {
    let state = ty(&ty(&mk_state(""), "one"), " two");
    let state = ty(&isolate_before(&state), " three");
    let state = ty_at(&state, "zero ", 0);
    let state = ty_at(&isolate_before(&state), "\n\n", 0);
    let mut state = ty_at(&state, "top", 0);
    for i in 0..6 {
        let redoing = i % 2 == 1;
        for _ in 0..4 {
            state = command(&state, if redoing { redo } else { undo });
        }
        assert_eq!(doc(&state), if redoing { "top\n\nzero one two three" } else { "" });
    }
}

#[test]
fn supports_non_tracked_changes_next_to_tracked_changes() {
    let state = ty_at(&ty(&mk_state(""), "o"), "\n\n", 0);
    let state = receive(&state, "zzz", 3, 3);
    assert_eq!(doc(&command(&state, undo)), "zzz");
}

#[test]
fn goes_back_and_forth_through_history_when_preserving_items() {
    let state = ty(&ty(&mk_state(""), "one"), " two");
    let state = isolate_before(&state);
    let len = state.doc().len();
    let state = receive(&state, "xxx", len, len);
    let state = ty(&state, " three");
    let state = ty_at(&state, "zero ", 0);
    let state = ty_at(&isolate_before(&state), "\n\n", 0);
    let state = ty_at(&state, "top", 0);
    let mut state = receive(&state, "yyy", 0, 0);
    for _ in 0..3 {
        for _ in 0..4 {
            state = command(&state, undo);
        }
        assert_eq!(doc(&state), "yyyxxx");
        for _ in 0..4 {
            state = command(&state, redo);
        }
        assert_eq!(doc(&state), "yyytop\n\nzero one twoxxx three");
    }
}

#[test]
fn restores_selection_on_undo() {
    let state = isolate_before(&ty(&mk_state(""), "hi"));
    let state = select(&state, Selection::range(0, 2));
    let selection = state.selection().clone();
    let state = state.update(TransactionSpec::edits([Edit::delete(0..2), Edit::insert(0, "hello")])).state();
    let selection2 = state.selection().clone();
    let state = command(&state, undo);
    assert!(state.selection().eq_with(&selection, false));
    let state = command(&state, redo);
    assert!(state.selection().eq_with(&selection2, false));
}

#[test]
fn restores_the_selection_before_the_first_change_in_a_step() {
    let state = mk_state("");
    let state = state.update(TransactionSpec::edits([Edit::insert(0, "a")]).with_selection(Selection::cursor(1))).state();
    let state = state.update(TransactionSpec::edits([Edit::insert(1, "b")]).with_selection(Selection::cursor(2))).state();
    let state = command(&state, undo);
    assert_eq!(doc(&state), "");
    assert_eq!(state.selection().main().anchor(), 0);
}

#[test]
fn does_not_merge_changes_with_a_selection_change_in_between() {
    let state = ty(&mk_state(""), "hi");
    let state = select(&state, Selection::range(0, 2));
    let state = state.update(state.replace_selection("hello")).state();
    assert_eq!(state.history().undo_depth(), 2);
}

#[test]
fn rebases_selection_on_undo() {
    let state = isolate_before(&ty(&mk_state(""), "hi"));
    let state = select(&state, Selection::range(0, 2));
    let state = ty_at(&state, "hello", 0);
    let state = receive(&state, "---", 0, 0);
    let state = command(&state, undo);
    assert_eq!(state.selection().ranges()[0].head(), 5);
}

#[test]
fn reports_undo_and_redo_depth() {
    let state = ty(&mk_state(""), "a");
    assert_eq!((state.history().undo_depth(), state.history().redo_depth()), (1, 0));
    let state = receive(&state, "b", 0, 0);
    assert_eq!((state.history().undo_depth(), state.history().redo_depth()), (1, 0));
    let state = command(&state, undo);
    assert_eq!((state.history().undo_depth(), state.history().redo_depth()), (0, 1));
    let state = command(&state, redo);
    assert_eq!((state.history().undo_depth(), state.history().redo_depth()), (1, 0));
}

#[test]
fn a_fresh_state_has_nothing_to_undo() {
    let state = mk_state("abc");
    assert_eq!((state.history().undo_depth(), state.history().redo_depth()), (0, 0));
    assert!(undo(&state).is_none());
    assert!(redo(&state).is_none());
}

#[test]
fn truncates_history() {
    let mut config = cm6_config();
    config.history.min_depth = 10;
    let mut state = mk_with(config, "");
    for _ in 0..40 {
        state = isolate_before(&ty(&state, "a"));
    }
    assert!(state.history().undo_depth() < 40);
    assert!(state.history().undo_depth() >= 10);
}

#[test]
fn does_not_undo_selection_only_transactions() {
    let state = mk_state("abc");
    let state = select(&state, Selection::cursor(2));
    assert!(undo(&state).is_none());
    assert_eq!(state.selection().main().head(), 2);
}

#[test]
fn isolates_transactions_when_asked_to() {
    let insert = |state: &EditorState, at: usize, text: &str, history: HistoryPolicy| {
        state.update(TransactionSpec::edits([Edit::insert(at, text)]).with_history(history)).state()
    };
    let state = mk_state("");
    let state = insert(&state, 0, "a", HistoryPolicy::Isolate(Isolate::After));
    let state = insert(&state, 1, "a", HistoryPolicy::Record);
    let state = insert(&state, 2, "c", HistoryPolicy::Isolate(Isolate::After));
    let state = insert(&state, 3, "d", HistoryPolicy::Record);
    let state = insert(&state, 4, "e", HistoryPolicy::Isolate(Isolate::Full));
    let state = insert(&state, 5, "f", HistoryPolicy::Record);
    assert_eq!(state.history().undo_depth(), 5);
}

#[test]
fn groups_events_around_a_non_history_transaction() {
    let state = ty_at(&mk_state(""), "a", 0);
    let state = state.update(TransactionSpec::edits([Edit::insert(1, "b")]).with_history(HistoryPolicy::Skip)).state();
    let state = ty_at(&state, "c", 1);
    assert_eq!(doc(&command(&state, undo)), "b");
}

#[test]
fn maps_selections_through_non_history_changes() {
    let state = mk_state("abc");
    let state = select(&state, Selection::new([SelRange::cursor(0), SelRange::cursor(1), SelRange::cursor(2)], 0));
    let state = state.update(TransactionSpec::edits([Edit::replace(0..3, "d")])).state();
    let state = state
        .update(TransactionSpec::edits([Edit::insert(0, "x"), Edit::insert(1, "y")]).with_history(HistoryPolicy::Skip))
        .state();
    let state = command(&state, undo);
    assert_eq!(doc(&state), "xabcy");
    assert_eq!(state.selection().ranges().iter().map(|r| r.from()).collect::<Vec<_>>(), [0, 2, 3]);
}

#[test]
fn restores_selection_on_redo() {
    let state = mk_state("a\nb\nc\n");
    let state = select(&state, Selection::new([1, 3, 5].map(SelRange::cursor), 0));
    let state = state.update(state.replace_selection("-")).state();
    let state = select(&state, Selection::cursor(0));
    let state = command(&state, undo);
    let state = select(&state, Selection::cursor(0));
    let state = command(&state, redo);
    assert_eq!(heads(&state), [2, 5, 8]);
}

mod undo_selection {
    use super::*;
    use crate::transaction::Select;

    fn select_kb(state: &EditorState, selection: Selection) -> EditorState {
        state.update(TransactionSpec::select(selection).with_user_event(UserEvent::Select(Select::Keyboard))).state()
    }

    #[test]
    fn undoes_a_change() {
        let state = ty(&mk_state(""), "newtext");
        assert_eq!(doc(&command(&state, undo_selection)), "");
    }

    #[test]
    fn undoes_selection_only_transactions() {
        let state = select(&mk_state("abc"), Selection::cursor(2));
        assert_eq!(command(&state, undo_selection).selection().main().head(), 0);
    }

    #[test]
    fn merges_selection_only_transactions_from_keyboard() {
        let state = select_kb(&mk_state("abc"), Selection::cursor(2));
        let state = select_kb(&state, Selection::cursor(3));
        let state = select_kb(&state, Selection::cursor(1));
        assert_eq!(command(&state, undo_selection).selection().main().head(), 0);
    }

    #[test]
    fn does_not_merge_selection_only_transactions_from_other_sources() {
        let state = select(&mk_state("abc"), Selection::cursor(2));
        let state = select(&state, Selection::cursor(3));
        let state = select(&state, Selection::cursor(1));
        let state = command(&state, undo_selection);
        assert_eq!(state.selection().main().head(), 3);
        let state = command(&state, undo_selection);
        assert_eq!(state.selection().main().head(), 2);
        assert_eq!(command(&state, undo_selection).selection().main().head(), 0);
    }

    #[test]
    fn does_not_merge_when_the_number_of_ranges_changes() {
        let state = select_kb(&mk_state("abc"), Selection::cursor(2));
        let state = select_kb(&state, Selection::new([SelRange::cursor(1), SelRange::cursor(3)], 0));
        let state = select_kb(&state, Selection::cursor(1));
        let state = command(&state, undo_selection);
        assert_eq!(state.selection().ranges().len(), 2);
        assert_eq!(command(&state, undo_selection).selection().main().head(), 0);
    }

    #[test]
    fn does_not_merge_when_a_range_changes_emptiness() {
        let state = select_kb(&mk_state("abc"), Selection::cursor(2));
        let state = select_kb(&state, Selection::range(2, 3));
        let state = select_kb(&state, Selection::cursor(1));
        let state = command(&state, undo_selection);
        assert_eq!((state.selection().main().anchor(), state.selection().main().head()), (2, 3));
        assert_eq!(command(&state, undo_selection).selection().main().head(), 0);
    }

    #[test]
    fn redoes_a_change() {
        let state = ty(&mk_state(""), "newtext");
        assert_eq!(doc(&command(&command(&state, undo_selection), redo_selection)), "newtext");
    }

    #[test]
    fn redoes_selection_only_transactions() {
        let state = select(&mk_state("abc"), Selection::cursor(2));
        let state = command(&command(&state, undo_selection), redo_selection);
        assert_eq!(state.selection().main().head(), 2);
    }

    #[test]
    fn only_changes_selection() {
        let state = isolate_before(&ty(&mk_state(""), "hi"));
        let selection = state.selection().clone();
        let state = select(&state, Selection::range(0, 2));
        let selection2 = state.selection().clone();
        let state = command(&state, undo_selection);
        assert!(state.selection().eq_with(&selection, false));
        assert_eq!(doc(&state), "hi");
        let state = command(&state, redo_selection);
        assert!(state.selection().eq_with(&selection2, false));
        let state = state.update(state.replace_selection("hello")).state();
        let state = command(&state, undo_selection);
        assert!(state.selection().eq_with(&selection2, false));
        assert_eq!(command(&state, redo).selection().main().head(), 5);
    }

    #[test]
    fn undoes_a_selection_through_remote_changes() {
        let state = ty(&mk_state(""), "hello");
        let selection = state.selection().clone();
        let state = select(&state, Selection::range(0, 2));
        let state = receive(&state, "oops", 0, 0);
        let state = receive(&state, "!", 9, 9);
        assert!(state.selection().eq_with(&Selection::range(4, 6), false));
        let state = command(&state, undo_selection);
        assert_eq!(doc(&state), "oopshello!");
        assert!(state.selection().eq_with(&selection, false));
    }

    #[test]
    fn preserves_text_inserted_inside_a_change() {
        let state = ty(&mk_state(""), "1234");
        let state = state.update(TransactionSpec::edits([Edit::insert(2, "x")]).with_history(HistoryPolicy::Skip)).state();
        assert_eq!(doc(&command(&state, undo)), "x");
    }
}

mod effects {
    use std::any::Any;

    use super::*;
    use crate::change::ChangeDesc;
    use crate::transaction::Effect;

    #[derive(Debug)]
    struct SetNum(i32);

    impl HostEffect for SetNum {
        fn map(&self, _: &ChangeDesc) -> Option<Arc<dyn HostEffect>> {
            Some(Arc::new(SetNum(self.0)))
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    /// A host that keeps a value outside the editor state, as pile keeps its own state, and folds effects into it.
    struct NumHost {
        state: EditorState,
        value: Arc<Mutex<i32>>,
    }

    impl NumHost {
        fn dispatch(&mut self, tr: Transaction) {
            let next = tr.state();
            for effect in tr.effects() {
                if let Some(SetNum(n)) = effect.host::<SetNum>() {
                    *self.value.lock().unwrap() = *n;
                }
            }
            self.state = next;
        }

        fn get(&self) -> i32 {
            *self.value.lock().unwrap()
        }
    }

    #[test]
    fn includes_inverted_effects_in_the_history() {
        let value = Arc::new(Mutex::new(0));
        let seen = value.clone();
        let mut config = cm6_config();
        config.invert_effects.push(Arc::new(move |tr: &Transaction| {
            if tr.effects().iter().any(|e| e.host::<SetNum>().is_some()) {
                vec![Effect::Host(Arc::new(SetNum(*seen.lock().unwrap())))]
            } else {
                Vec::new()
            }
        }));
        let mut host = NumHost { state: mk_with(config, ""), value };
        let set = |n| {
            TransactionSpec::effects([Effect::Host(Arc::new(SetNum(n)))]).with_history(HistoryPolicy::Isolate(Isolate::Before))
        };
        host.dispatch(host.state.update(set(10)));
        host.dispatch(host.state.update(set(20)));
        assert_eq!(host.get(), 20);
        for (cmd, expected) in [(undo as fn(&EditorState) -> _, 10), (undo, 0), (redo, 10), (redo, 20), (undo, 10), (redo, 20)] {
            host.dispatch(cmd(&host.state).unwrap());
            assert_eq!(host.get(), expected);
        }
    }

    #[derive(Debug, Clone, PartialEq)]
    struct Comment {
        from: usize,
        to: usize,
        text: &'static str,
    }

    fn map_comment(comment: &Comment, mapping: &ChangeDesc) -> Option<Comment> {
        let from = mapping.map_pos(comment.from, Assoc::After);
        let to = mapping.map_pos(comment.to, Assoc::Before);
        (from < to).then_some(Comment { from, to, text: comment.text })
    }

    #[derive(Debug)]
    enum CommentEffect {
        Add(Comment),
        Remove(Comment),
    }

    impl HostEffect for CommentEffect {
        fn map(&self, mapping: &ChangeDesc) -> Option<Arc<dyn HostEffect>> {
            Some(Arc::new(match self {
                CommentEffect::Add(c) => CommentEffect::Add(map_comment(c, mapping)?),
                CommentEffect::Remove(c) => CommentEffect::Remove(map_comment(c, mapping)?),
            }))
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    struct CommentHost {
        state: EditorState,
        comments: Arc<Mutex<Vec<Comment>>>,
    }

    impl CommentHost {
        fn new(doc: &str) -> CommentHost {
            let comments: Arc<Mutex<Vec<Comment>>> = Arc::default();
            let seen = comments.clone();
            let mut config = cm6_config();
            config.invert_effects.push(Arc::new(move |tr: &Transaction| {
                let mut effects = Vec::new();
                for effect in tr.effects() {
                    if let Some(effect) = effect.host::<CommentEffect>() {
                        let (comment, add) = match effect {
                            CommentEffect::Add(c) => (c, true),
                            CommentEffect::Remove(c) => (c, false),
                        };
                        if let Some(src) = map_comment(comment, &tr.changes().desc().inverted()) {
                            let inverse = if add { CommentEffect::Remove(src) } else { CommentEffect::Add(src) };
                            effects.push(Effect::Host(Arc::new(inverse)));
                        }
                    }
                }
                for comment in seen.lock().unwrap().iter() {
                    if map_comment(comment, tr.changes().desc()).is_none() {
                        effects.push(Effect::Host(Arc::new(CommentEffect::Add(comment.clone()))));
                    }
                }
                effects
            }));
            CommentHost { state: mk_with(config, doc), comments }
        }

        fn dispatch(&mut self, tr: Transaction) {
            let next = tr.state();
            let mut comments = self.comments.lock().unwrap();
            let mut value: Vec<Comment> = comments.iter().filter_map(|c| map_comment(c, tr.changes().desc())).collect();
            for effect in tr.effects() {
                match effect.host::<CommentEffect>() {
                    Some(CommentEffect::Add(c)) => value.push(c.clone()),
                    Some(CommentEffect::Remove(c)) => value.retain(|x| x != c),
                    None => {}
                }
            }
            value.sort_by_key(|c| c.from);
            *comments = value;
            drop(comments);
            self.state = next;
        }

        fn update(&mut self, spec: TransactionSpec) {
            let tr = self.state.update(spec);
            self.dispatch(tr);
        }

        fn run(&mut self, cmd: fn(&EditorState) -> Option<Transaction>) {
            let tr = cmd(&self.state).expect("command applies");
            self.dispatch(tr);
        }

        fn str(&self) -> String {
            self.comments.lock().unwrap().iter().map(|c| format!("{}@{}", c.text, c.from)).collect::<Vec<_>>().join(",")
        }
    }

    fn add(from: usize, to: usize, text: &'static str) -> Effect {
        Effect::Host(Arc::new(CommentEffect::Add(Comment { from, to, text })))
    }

    #[test]
    fn maps_effects() {
        let full = HistoryPolicy::Isolate(Isolate::Full);
        let mut host = CommentHost::new("one two foo");
        host.update(TransactionSpec::effects([add(0, 3, "c1")]).with_history(full));
        assert_eq!(host.str(), "c1@0");
        host.update(TransactionSpec { effects: vec![add(6, 9, "c2")], ..TransactionSpec::edits([Edit::replace(3..4, "---")]) }.with_history(full));
        assert_eq!(host.str(), "c1@0,c2@6");
        host.update(TransactionSpec::edits([Edit::insert(0, "---")]).with_history(HistoryPolicy::Skip));
        assert_eq!(host.str(), "c1@3,c2@9");
        host.run(undo);
        assert_eq!(doc(&host.state), "---one two foo");
        assert_eq!(host.str(), "c1@3");
        host.run(undo);
        assert_eq!(host.str(), "");
        host.run(redo);
        assert_eq!(host.str(), "c1@3");
        host.run(redo);
        assert_eq!(host.str(), "c1@3,c2@9");
        assert_eq!(doc(&host.state), "---one---two foo");
        host.run(undo);
        host.update(TransactionSpec::edits([Edit::replace(10..11, "---")]).with_history(HistoryPolicy::Skip));
        host.update(TransactionSpec::effects([add(13, 16, "c3")]).with_history(full));
        assert_eq!(host.str(), "c1@3,c3@13");
        host.run(undo);
        assert_eq!(doc(&host.state), "---one two---foo");
        assert_eq!(host.str(), "c1@3");
        host.run(redo);
        assert_eq!(host.str(), "c1@3,c3@13");
    }

    #[test]
    fn restores_comments_lost_through_deletion() {
        let mut host = CommentHost::new("123456");
        host.update(TransactionSpec::effects([add(3, 5, "c1")]).with_history(HistoryPolicy::Isolate(Isolate::Full)));
        host.update(TransactionSpec::edits([Edit::delete(2..6)]));
        assert_eq!(host.str(), "");
        host.run(undo);
        assert_eq!(host.str(), "c1@3");
    }
}

// --- Typora's grouping (pile's default) and pile's own rules. ---

fn typora(window_ms: u64) -> (Config, Arc<ManualClock>) {
    let clock = ManualClock::new(0);
    let config = Config {
        history: HistoryConfig { grouping: Grouping::FromStart { window_ms }, ..HistoryConfig::default() },
        clock: clock.clone(),
        ..Config::default()
    };
    (config, clock)
}

fn type_key(state: &EditorState, ch: &str) -> EditorState {
    let at = state.selection().main().head();
    state
        .update(
            TransactionSpec::edits([Edit::insert(at, ch)])
                .with_selection(Selection::cursor(at + ch.len()))
                .with_user_event(UserEvent::Input(Input::Type)),
        )
        .state()
}

fn backspace(state: &EditorState) -> EditorState {
    let at = state.selection().main().head();
    state
        .update(
            TransactionSpec::edits([Edit::delete(at - 1..at)])
                .with_selection(Selection::cursor(at - 1))
                .with_user_event(UserEvent::Delete(Delete::Backward)),
        )
        .state()
}

#[test]
fn a_continuous_run_is_undone_in_three_second_steps() {
    // Typora, `hands.md` §10 run C: 89 characters over 9 s came back in steps of about 3 s.
    let (config, clock) = typora(3000);
    let mut state = mk_with(config, "");
    for _ in 0..90 {
        state = type_key(&state, "x");
        clock.advance(100);
    }
    assert_eq!(state.history().undo_depth(), 3);
    let state = command(&state, undo);
    assert_eq!(state.doc().len(), 60);
    let state = command(&state, undo);
    assert_eq!(state.doc().len(), 30);
}

#[test]
fn the_window_runs_from_the_first_keystroke_not_the_last() {
    let (config, clock) = typora(3000);
    let mut state = mk_with(config, "");
    for _ in 0..4 {
        state = type_key(&state, "a");
        clock.advance(900);
    }
    // 0, 900, 1800, 2700 ms: one step. 3600 ms is past the window though each key came 900 ms after the last.
    assert_eq!(state.history().undo_depth(), 1);
    state = type_key(&state, "b");
    assert_eq!(state.history().undo_depth(), 2);
}

#[test]
fn switching_between_typing_and_deleting_starts_a_step() {
    let (config, _clock) = typora(3000);
    let state = mk_with(config, "");
    let state = type_key(&type_key(&type_key(&state, "a"), "b"), "c");
    let state = backspace(&backspace(&state));
    let state = type_key(&state, "z");
    assert_eq!(doc(&state), "az");
    assert_eq!(state.history().undo_depth(), 3);
    let state = command(&state, undo);
    assert_eq!(doc(&state), "a");
    let state = command(&state, undo);
    assert_eq!(doc(&state), "abc");
    assert_eq!(state.selection().main().head(), 3, "undo restores the caret where the step began");
}

#[test]
fn moving_the_caret_starts_a_step() {
    let (config, _clock) = typora(3000);
    let state = type_key(&type_key(&mk_with(config, ""), "a"), "b");
    let state = state.update(TransactionSpec::select(Selection::cursor(0)).with_user_event(UserEvent::Select(Select::Keyboard))).state();
    let state = type_key(&state, "z");
    assert_eq!(state.history().undo_depth(), 2);
    assert_eq!(doc(&command(&state, undo)), "ab");
}

#[test]
fn structural_commands_are_their_own_step() {
    let (config, _clock) = typora(3000);
    let state = type_key(&mk_with(config, ""), "a");
    let at = state.selection().main().head();
    let state = state
        .update(
            TransactionSpec::edits([Edit::insert(at, "\n")])
                .with_selection(Selection::cursor(at + 1))
                .with_user_event(UserEvent::Structure("enter"))
                .with_history(HistoryPolicy::Isolate(Isolate::Full)),
        )
        .state();
    let state = type_key(&state, "b");
    assert_eq!(state.history().undo_depth(), 3);
    assert_eq!(doc(&command(&state, undo)), "a\n");
}

#[test]
fn composition_joins_the_open_step_whatever_the_time() {
    let (config, clock) = typora(3000);
    let state = mk_with(config, "");
    let compose = |state: &EditorState, text: &str, history| {
        let len = state.doc().len();
        state
            .update(
                TransactionSpec::edits([Edit::replace(0..len, text)])
                    .with_user_event(UserEvent::Input(Input::Compose))
                    .with_history(history),
            )
            .state()
    };
    let state = compose(&state, "n", HistoryPolicy::Isolate(Isolate::Before));
    clock.advance(10_000);
    let state = compose(&state, "に", HistoryPolicy::Record);
    clock.advance(10_000);
    let state = compose(&state, "日本", HistoryPolicy::Record);
    assert_eq!(state.history().undo_depth(), 1);
    assert_eq!(doc(&command(&state, undo)), "");
}

#[test]
fn grouping_off_makes_every_transaction_a_step() {
    let (mut config, _clock) = typora(3000);
    config.history.grouping = Grouping::Off;
    let state = type_key(&type_key(&type_key(&mk_with(config, ""), "a"), "b"), "c");
    assert_eq!(state.history().undo_depth(), 3);
}

#[test]
fn undo_after_an_external_edit_undoes_the_users_own_edit_shifted() {
    let (config, _clock) = typora(3000);
    let state = mk_with(config, "line one\n");
    let state = state.update(TransactionSpec::select(Selection::cursor(9))).state();
    let state = type_key(&type_key(&state, "h"), "i");
    let state = state.update(TransactionSpec::edits([Edit::insert(0, "agent: hello\n")]).with_origin(Origin::agent())).state();
    let state = state.update(TransactionSpec::edits([Edit::insert(5, "!")]).with_origin(Origin::external())).state();
    assert_eq!(doc(&state), "agent!: hello\nline one\nhi");
    assert_eq!(state.history().undo_depth(), 1);
    let state = command(&state, undo);
    assert_eq!(doc(&state), "agent!: hello\nline one\n");
    assert_eq!(state.selection().main().head(), 23);
    let state = command(&state, redo);
    assert_eq!(doc(&state), "agent!: hello\nline one\nhi");
}

#[test]
fn a_new_edit_clears_redo() {
    let (config, _clock) = typora(3000);
    let state = command(&type_key(&mk_with(config, ""), "a"), undo);
    assert_eq!(state.history().redo_depth(), 1);
    let state = type_key(&state, "b");
    assert_eq!(state.history().redo_depth(), 0);
    assert!(redo(&state).is_none());
}

#[test]
fn undo_scrolls_and_is_marked() {
    let (config, _clock) = typora(3000);
    let state = type_key(&mk_with(config, ""), "a");
    let tr = undo(&state).unwrap();
    assert!(tr.scroll_into_view());
    assert_eq!(tr.user_event(), Some(UserEvent::Undo));
    assert_eq!(redo(&tr.state()).unwrap().user_event(), Some(UserEvent::Redo));
}

#[test]
fn read_only_states_do_not_undo() {
    let (config, _clock) = typora(3000);
    let state = type_key(&mk_with(config.clone(), ""), "a");
    let state = state.reconfigure(Arc::new(Config { read_only: true, ..config }));
    assert!(undo(&state).is_none());
}

#[test]
fn undo_bypasses_change_filters() {
    let (mut config, _clock) = typora(3000);
    let state = type_key(&mk_with(config.clone(), ""), "a");
    config.change_filters.push(Arc::new(|_: &Transaction| crate::transaction::ChangeVerdict::Block));
    let state = state.reconfigure(Arc::new(config));
    assert_eq!(doc(&state.update(TransactionSpec::edits([Edit::insert(0, "x")])).state()), "a", "the filter blocks edits");
    assert_eq!(doc(&command(&state, undo)), "", "but not undo");
}

// --- I6: undo restores bytes and selection exactly. ---

#[derive(Clone, Debug)]
enum Step {
    Edit { from: f64, len: usize, insert: String, caret: f64 },
    Remote { at: f64 },
    Select { at: f64 },
}

fn step() -> impl Strategy<Value = Step> {
    let text = proptest::collection::vec(proptest::sample::select(&["a", "é", "😀", "\n", "\r\n"][..]), 0..4).prop_map(|p| p.concat());
    prop_oneof![
        4 => (0.0..=1.0f64, 0usize..4, text.clone(), 0.0..=1.0f64).prop_map(|(from, len, insert, caret)| Step::Edit { from, len, insert, caret }),
        1 => (0.0..=1.0f64).prop_map(|at| Step::Remote { at }),
        1 => (0.0..=1.0f64).prop_map(|at| Step::Select { at }),
    ]
}

fn floor(doc: &Text, frac: f64) -> usize {
    doc.floor_char_boundary((frac * doc.len() as f64) as usize)
}

/// A position in `doc` that is never inside a bracketed `[user]` or `<remote>` insertion.
fn snap(doc: &Text, frac: f64) -> usize {
    let s = doc.to_string();
    let at = floor(doc, frac);
    s[..at].rfind([']', '>']).map_or(0, |i| i + 1)
}

proptest! {
    #![proptest_config(crate::proptest_config(500))]

    /// Without remote edits, each undo returns exactly the document and selection from before its step, and
    /// redo walks forward again to the document and selection after it.
    #[test]
    fn undo_and_redo_walk_exact_states(steps in proptest::collection::vec(step(), 1..25)) {
        let (mut config, _clock) = typora(3000);
        config.history.grouping = Grouping::Off;
        let mut state = mk_with(config, "start\r\n");
        // (document, selection) before each step, then after it.
        let mut before = Vec::new();
        let mut after = Vec::new();
        for step in &steps {
            state = match step {
                Step::Edit { from, len, insert, caret } => {
                    let from = floor(state.doc(), *from);
                    let to = state.doc().ceil_char_boundary(from + len);
                    let edit = Edit::replace(from..to, insert.as_str());
                    let caret = floor(&ChangeSet::of([edit.clone()], state.doc().len()).apply(state.doc()), *caret);
                    let tr = state.update(TransactionSpec::edits([edit]).with_selection(Selection::cursor(caret)));
                    if !tr.doc_changed() {
                        continue;
                    }
                    before.push((doc(&state), state.selection().clone()));
                    let next = tr.state();
                    after.push((doc(&next), next.selection().clone()));
                    next
                }
                Step::Select { at } => select(&state, Selection::cursor(floor(state.doc(), *at))),
                Step::Remote { .. } => continue,
            };
        }
        prop_assert_eq!(state.history().undo_depth(), before.len());
        for (doc_before, sel_before) in before.iter().rev() {
            state = command(&state, undo);
            prop_assert_eq!(&doc(&state), doc_before);
            prop_assert_eq!(state.selection(), sel_before);
        }
        prop_assert!(undo(&state).is_none());
        // Redo restores the document exactly; its caret is the start selection mapped forward, as in CM6.
        for (doc_after, _) in &after {
            state = command(&state, redo);
            prop_assert_eq!(&doc(&state), doc_after);
        }
        prop_assert!(redo(&state).is_none());
    }

    /// With remote edits in between, undoing everything removes exactly the user's text and keeps every
    /// remote insertion.
    #[test]
    fn undoing_everything_keeps_remote_text(steps in proptest::collection::vec(step(), 1..25)) {
        let (mut config, _clock) = typora(3000);
        config.history.grouping = Grouping::Off;
        let mut state = mk_with(config, "");
        let mut remotes = 0;
        for step in &steps {
            state = match step {
                Step::Edit { from, insert, .. } => {
                    let at = snap(state.doc(), *from);
                    state.update(TransactionSpec::edits([Edit::insert(at, format!("[{insert}]").as_str())])).state()
                }
                Step::Remote { at, .. } => {
                    let at = snap(state.doc(), *at);
                    let marker = format!("<{remotes}>");
                    remotes += 1;
                    state.update(TransactionSpec::edits([Edit::insert(at, marker.as_str())]).with_origin(Origin::external())).state()
                }
                Step::Select { at } => select(&state, Selection::cursor(floor(state.doc(), *at))),
            };
        }
        while let Some(tr) = undo(&state) {
            state = tr.state();
        }
        let left = doc(&state);
        prop_assert!(!left.contains('['), "user text left after undoing everything: {left:?}");
        for i in 0..remotes {
            let marker = format!("<{i}>");
            prop_assert!(left.contains(&marker), "remote {marker} lost: {left:?}");
        }
        prop_assert_eq!(left.len(), (0..remotes).map(|i| format!("<{i}>").len()).sum::<usize>());
    }
}

fn hold(state: &EditorState, open: bool) -> EditorState {
    state.update(TransactionSpec::effects([Effect::HoldHistory(open)])).state()
}

#[test]
fn a_held_group_is_one_step_whatever_the_isolation_and_outside_edits() {
    // Vim's Insert session: `o` (an isolated structure edit), typing a minute apart, an agent's text landing in
    // between, then Esc. `u` takes the whole session back and leaves the agent's text.
    let mut state = ty(&mk_state("one"), " two");
    state = hold(&state, true);
    let o = TransactionSpec::edits([Edit::insert(7, "\n")]).with_history(HistoryPolicy::Isolate(Isolate::Full)).at(NOW);
    state = state.update(o).state();
    state = timed_type(&state, "three", NOW + 60_000);
    state = receive(&state, "[agent]", 0, 0);
    state = timed_type(&state, "!", NOW + 119_000);
    state = hold(&state, false);
    // After Esc, typing is a step of its own.
    state = ty(&state, " after");
    assert_eq!(doc(&state), "[agent]one two\nthree! after");
    state = command(&state, undo);
    assert_eq!(doc(&state), "[agent]one two\nthree!");
    state = command(&state, undo);
    assert_eq!(doc(&state), "[agent]one two", "the session is one step");
    state = command(&state, undo);
    assert_eq!(doc(&state), "[agent]one");
    assert!(undo(&state).is_none());
}

#[test]
fn a_pause_starts_the_next_step_of_a_held_group() {
    // An Insert session left open over lunch: the morning's writing and the afternoon's are two steps, so one
    // `u` never takes back hours of writing.
    let mut state = hold(&mk_state(""), true);
    state = timed_type(&state, "morning", NOW);
    state = timed_type(&state, " notes", NOW + 119_999);
    state = timed_type(&state, " afternoon", NOW + 119_999 + 120_000);
    state = timed_type(&state, " more", NOW + 119_999 + 120_001);
    state = command(&state, undo);
    assert_eq!(doc(&state), "morning notes");
    state = command(&state, undo);
    assert_eq!(doc(&state), "");
}

#[test]
fn a_paste_is_a_step_of_its_own_in_a_held_group() {
    let paste = |state: &EditorState, text: &str| {
        state
            .update(
                TransactionSpec::edits([Edit::insert(state.doc().len(), text)])
                    .with_user_event(UserEvent::Input(Input::Paste))
                    .at(NOW + 2),
            )
            .state()
    };
    let mut state = hold(&mk_state(""), true);
    state = timed_type(&state, "list:", NOW);
    state = paste(&state, " a, b, c");
    state = timed_type(&state, " and d", NOW + 3);
    state = command(&state, undo);
    assert_eq!(doc(&state), "list: a, b, c", "the typing after the paste");
    state = command(&state, undo);
    assert_eq!(doc(&state), "list:", "the paste alone");
    state = command(&state, undo);
    assert_eq!(doc(&state), "");
}

#[test]
fn an_undo_ends_a_held_group() {
    let mut state = hold(&mk_state(""), true);
    state = timed_type(&state, "a", NOW);
    state = command(&state, undo);
    state = timed_type(&state, "b", NOW + 1);
    state = timed_type(&state, "c", NOW + 60_000);
    assert_eq!(doc(&command(&state, undo)), "b", "after the undo, edits group by time again");
}

#[test]
fn a_held_step_mapped_away_starts_again() {
    // The agent deletes everything the session typed: the step is gone, and the next edit starts a new one.
    let mut state = hold(&mk_state("x"), true);
    state = timed_type(&state, "ab", NOW);
    state = receive(&state, "", 1, 3);
    state = timed_type(&state, "c", NOW + 60_000);
    state = hold(&state, false);
    assert_eq!(doc(&command(&state, undo)), "x");
    assert!(undo(&command(&state, undo)).is_none());
}
