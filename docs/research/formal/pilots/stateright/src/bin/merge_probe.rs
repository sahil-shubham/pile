//! Area E probe: pile's real merge engine (`pile_merge::Doc`) and its slow reference
//! (`pile_merge::reference::Reference`) inside Stateright, over the same small world as
//! crates/pile-merge/tests/exhaustive.rs: three writers, one-character edits on texts of at most
//! three characters, any writer taking everything another has at any point.
//!
//! `Edit` isn't `Hash`, so a state keeps each replica's edits in arrival order as plain tuples,
//! and every step rebuilds the replica's `Doc` by merging them in that order.
//!
//! Run: cargo run --release --bin merge_probe [edits per writer] [depth]

use pile_merge::reference::Reference;
use pile_merge::{Doc, Edit, EditId, Op, Writer};
use pile_stateright_pilot::{check_to, only};
use stateright::{Model, Property};

const WRITERS: usize = 3;
const NAMES: [&str; WRITERS] = ["a", "b", "c"];

/// An edit as a hashable tuple: writer, seq, parents, insert?, at, text.
type E = (u8, u32, Vec<(u8, u32)>, bool, usize, String);

fn writer(w: u8) -> Writer {
    Writer::new(NAMES[w as usize])
}

fn decode(e: &E) -> Edit {
    let (w, seq, parents, insert, at, text) = e.clone();
    let id = |(w, seq): (u8, u32)| EditId::new(&writer(w), seq);
    Edit {
        id: id((w, seq)),
        parents: parents.into_iter().map(id).collect(),
        time: 1,
        op: if insert { Op::Insert { at, text } } else { Op::Delete { at, text } },
    }
}

fn encode(edit: &Edit) -> E {
    let w = |id: &EditId| NAMES.iter().position(|n| **n == *id.writer.0).unwrap() as u8;
    let (insert, at, text) = match &edit.op {
        Op::Insert { at, text } => (true, *at, text.clone()),
        Op::Delete { at, text } => (false, *at, text.clone()),
    };
    (w(&edit.id), edit.id.seq, edit.parents.iter().map(|p| (w(p), p.seq)).collect(), insert, at, text)
}

fn doc(edits: &[E]) -> Doc {
    let mut doc = Doc::new();
    for e in edits {
        doc.merge(&[decode(e)]).expect("a causal delivery is taken");
    }
    doc
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct S {
    replicas: [Vec<E>; WRITERS],
    made: [u8; WRITERS],
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    Insert { w: u8, at: usize },
    Delete { w: u8, at: usize },
    Sync { from: u8, to: u8 },
}

#[derive(Clone)]
struct Merge {
    edits_per_writer: u8,
}

impl Model for Merge {
    type State = S;
    type Action = Act;

    fn init_states(&self) -> Vec<S> {
        vec![S { replicas: Default::default(), made: [0; WRITERS] }]
    }

    fn actions(&self, s: &S, out: &mut Vec<Act>) {
        for w in 0..WRITERS {
            if s.made[w] < self.edits_per_writer {
                let len = doc(&s.replicas[w]).text().chars().count();
                if len < 3 {
                    out.extend((0..=len).map(|at| Act::Insert { w: w as u8, at }));
                }
                out.extend((0..len).map(|at| Act::Delete { w: w as u8, at }));
            }
            for to in 0..WRITERS {
                let lacks = s.replicas[w].iter().any(|e| !s.replicas[to].contains(e));
                if to != w && lacks {
                    out.push(Act::Sync { from: w as u8, to: to as u8 });
                }
            }
        }
    }

    fn next_state(&self, s: &S, a: Act) -> Option<S> {
        let mut n = s.clone();
        match a {
            Act::Insert { w, at } | Act::Delete { w, at } => {
                let r = w as usize;
                let mut d = doc(&n.replicas[r]);
                let op = match a {
                    Act::Insert { .. } => Op::Insert { at, text: NAMES[r].into() },
                    _ => Op::Delete { at, text: d.text()[at..at + 1].into() },
                };
                let edit = d.edit(&writer(w), 1, op).expect("a valid edit");
                n.replicas[r].push(encode(&edit));
                n.made[r] += 1;
            }
            Act::Sync { from, to } => {
                let (from, to) = (from as usize, to as usize);
                let missing: Vec<E> = n.replicas[from].iter().filter(|e| !n.replicas[to].contains(e)).cloned().collect();
                n.replicas[to].extend(missing);
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("replicas with the same edits hold the same text", |_, s: &S| {
                let key = |r: &Vec<E>| {
                    let mut ids: Vec<_> = r.iter().map(|e| (e.0, e.1)).collect();
                    ids.sort();
                    ids
                };
                let texts: Vec<String> = s.replicas.iter().map(|r| doc(r).text().to_owned()).collect();
                (0..WRITERS).all(|i| (0..WRITERS).all(|j| key(&s.replicas[i]) != key(&s.replicas[j]) || texts[i] == texts[j]))
            }),
            Property::always("the engine's text is the reference's", |_, s: &S| {
                s.replicas.iter().all(|r| {
                    let mut reference = Reference::new();
                    for e in r {
                        reference.add(decode(e)).expect("taken");
                    }
                    doc(r).text() == reference.text()
                })
            }),
        ])
    }
}

fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<usize>().unwrap());
    let edits_per_writer = args.next().unwrap_or(1) as u8;
    let depth = args.next();
    check_to(&format!("merge, {WRITERS} writers × {edits_per_writer} edits, depth {depth:?}"), Merge { edits_per_writer }, depth);
}
