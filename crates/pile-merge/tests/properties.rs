//! Random histories of 2–5 writers editing their own copies and syncing in pieces, weighted to the
//! hard spots (the start, the end, the same spot, multibyte characters, deletes over text others
//! are typing into). Each is checked against every property and the oracle; a failure shrinks to
//! a minimal history. More cases: `PROPTEST_CASES=100000 cargo test -p pile-merge --release`.

mod common;

use common::{PIECES, Sim, Step};
use pile_merge::reference::Reference;
use pile_merge::{Doc, Edit, EditId, Op, Writer};
use proptest::prelude::*;

fn position() -> impl Strategy<Value = usize> {
    prop_oneof![
        2 => Just(0usize),
        2 => Just(usize::MAX),
        6 => any::<u16>().prop_map(usize::from),
    ]
}

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES.to_vec()), 1..5).prop_map(|p| p.concat())
}

fn step(writers: usize) -> impl Strategy<Value = Step> {
    prop_oneof![
        5 => (0..writers, position(), text()).prop_map(|(writer, at, text)| Step::Insert { writer, at, text }),
        2 => (0..writers, position(), 0usize..8).prop_map(|(writer, at, len)| Step::Delete { writer, at, len }),
        3 => (0..writers, 0..writers, prop_oneof![Just(usize::MAX), 0usize..24])
            .prop_map(|(from, to, upto)| Step::Sync { from, to, upto }),
    ]
}

fn history() -> impl Strategy<Value = (usize, Vec<Step>)> {
    (2usize..=5)
        .prop_flat_map(|writers| (Just(writers), prop::collection::vec(step(writers), 0..48)))
}

proptest! {
    #![proptest_config(ProptestConfig::default())]

    #[test]
    fn every_history_converges_means_what_each_writer_saw_and_matches_the_oracle((writers, steps) in history()) {
        let mut sim = Sim::new(writers);
        for step in &steps {
            sim.apply(step);
        }
        sim.check();
    }

    /// Anything at all offered as an edit: taken whole or rejected with nothing changed, never a
    /// panic, and whatever was taken still reads as UTF-8 at every version. The engine takes and
    /// refuses exactly what the reference does, for the same reason.
    #[test]
    fn arbitrary_input_is_taken_whole_or_rejected_with_nothing_changed(
        raw in prop::collection::vec((0u8..3, 0u32..4, prop::collection::vec((0u8..3, 0u32..4), 0..3), any::<u16>(), any::<u8>(), text()), 0..40)
    ) {
        let mut doc = Reference::new();
        let mut engine = Doc::new();
        for (w, seq, parents, at, kind, text) in raw {
            let edit = Edit {
                id: EditId::new(&Writer::new(&format!("w{w}")), seq),
                parents: parents.into_iter().map(|(w, s)| EditId::new(&Writer::new(&format!("w{w}")), s)).collect(),
                time: u64::from(at),
                op: match kind % 4 {
                    0 | 2 => Op::Insert { at: usize::from(at % 16), text },
                    1 => Op::Delete { at: usize::from(at % 16), text },
                    _ => {
                        // What the text holds there now: right at its own version sometimes.
                        let now = doc.text();
                        let from = usize::from(at) % (now.len() + 1);
                        let to = (from + usize::from(kind % 6)).min(now.len());
                        Op::Delete { at: from, text: now.get(from..to).unwrap_or_default().into() }
                    }
                },
            };
            let before = doc.clone();
            let engine_before = engine.clone();
            let taken = doc.add(edit.clone()).map(|_| ());
            let engine_taken = engine.merge(std::slice::from_ref(&edit)).map(|_| ());
            prop_assert_eq!(&engine_taken, &taken, "{:?}", edit);
            if taken.is_err() {
                prop_assert_eq!(doc.text(), before.text());
                prop_assert_eq!(doc.edits(), before.edits());
                prop_assert_eq!(engine.text(), engine_before.text());
                prop_assert!(engine.edits().eq(engine_before.edits()));
            }
            prop_assert_eq!(engine.text(), doc.text());
        }
        common::check_history(&doc);
    }
}
