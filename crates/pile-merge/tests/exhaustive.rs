//! Every history up to a small size, not a sample: three writers, each making at most two
//! one-character edits (`a` or `b` anywhere, or deleting any character) on texts of at most three
//! characters, with any writer taking everything another has at any point. Most merge bugs show up
//! in histories this small. The default bound runs with the suite; the larger one is
//! `cargo test -p pile-merge --release --test exhaustive -- --ignored`.

mod common;

use common::{Sim, Step};

const WRITERS: usize = 3;

/// Checks the history at every node and returns how many it checked.
fn explore(sim: &Sim, depth: usize, edits_left: [u8; WRITERS]) -> u64 {
    sim.check();
    let mut checked = 1;
    if depth == 0 {
        return checked;
    }
    let mut next = |step: Step, edits_left: [u8; WRITERS]| {
        let mut s = sim.clone();
        s.apply(&step);
        checked += explore(&s, depth - 1, edits_left);
    };
    for w in 0..WRITERS {
        if edits_left[w] == 0 {
            continue;
        }
        let mut left = edits_left;
        left[w] -= 1;
        let len = sim.replicas[w].doc.text().len();
        if len < 3 {
            for at in 0..=len {
                for text in ["a", "b"] {
                    next(
                        Step::Insert {
                            writer: w,
                            at,
                            text: text.into(),
                        },
                        left,
                    );
                }
            }
        }
        for at in 0..len {
            next(
                Step::Delete {
                    writer: w,
                    at,
                    len: 0,
                },
                left,
            );
        }
    }
    for from in 0..WRITERS {
        for to in 0..WRITERS {
            let behind = from != to
                && sim.replicas[from]
                    .arrived
                    .iter()
                    .any(|e| !sim.replicas[to].doc.contains(&e.id));
            if behind {
                next(
                    Step::Sync {
                        from,
                        to,
                        upto: usize::MAX,
                    },
                    edits_left,
                );
            }
        }
    }
    checked
}

#[test]
fn every_small_history_up_to_four_steps() {
    let checked = explore(&Sim::new(WRITERS), 4, [2; WRITERS]);
    assert!(checked > 10_000, "{checked}");
}

#[test]
#[ignore = "minutes: run with --release --ignored"]
fn every_small_history_up_to_six_steps() {
    let checked = explore(&Sim::new(WRITERS), 6, [2; WRITERS]);
    eprintln!("{checked} histories checked");
}
