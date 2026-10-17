//! Anything at all offered as edits: each is taken whole or rejected with nothing changed, never a
//! panic, and what was taken still holds every property. Edits will come from other devices and,
//! later, from the internet.
#![no_main]

#[path = "../../tests/common/mod.rs"]
mod common;

use libfuzzer_sys::fuzz_target;
use pile_merge::reference::Reference;
use pile_merge::{Doc, Edit, EditId, Op, Writer};

fuzz_target!(|data: &[u8]| {
    let mut doc = Reference::new();
    let mut engine = Doc::new();
    for c in data.as_chunks::<8>().0.iter().take(48) {
        let writer = |b: u8| Writer::new(["a", "b", "c", "", "\u{1}x"][b as usize % 5]);
        let parents = (0..c[2] % 3)
            .map(|i| {
                EditId::new(
                    &writer(c[3].wrapping_add(i)),
                    u32::from(c[4].wrapping_add(i) % 4),
                )
            })
            .collect();
        let at = usize::from(c[5]) % 24;
        let edit = Edit {
            id: EditId::new(&writer(c[0]), u32::from(c[1] % 5)),
            parents,
            time: u64::from(c[6]),
            op: if c[7] % 2 == 0 {
                Op::Insert {
                    at,
                    text: common::PIECES[usize::from(c[7] / 2) % common::PIECES.len()].into(),
                }
            } else {
                // What the text holds there now: right at the edit's own version sometimes.
                let now = doc.text();
                let from = at.min(now.len());
                let to = (from + usize::from(c[7] / 2) % 7).min(now.len());
                Op::Delete {
                    at,
                    text: now.get(from..to).unwrap_or_default().into(),
                }
            },
        };
        let before = doc.clone();
        let engine_before = engine.clone();
        let taken = doc.add(edit.clone()).map(|_| ());
        // The engine takes and refuses exactly what the reference does, for the same reason.
        assert_eq!(engine.merge(std::slice::from_ref(&edit)).map(|_| ()), taken);
        if taken.is_err() {
            assert_eq!(doc.text(), before.text());
            assert_eq!(doc.edits(), before.edits());
            assert_eq!(engine.text(), engine_before.text());
        }
        assert_eq!(engine.text(), doc.text());
    }
    common::check_history(&doc);
});
