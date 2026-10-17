//! Shared by the property tests, the exhaustive tests and the fuzz targets: writers editing their
//! own copies and syncing, every check the plan names, and diamond-types as the oracle.
#![allow(dead_code)]

use std::collections::BTreeMap;

use diamond_types::list::OpLog;
use pile_merge::reference::Reference;
use pile_merge::{Doc, Edit, EditId, Op, Writer};

/// One thing a writer does. Positions and lengths are taken modulo the writer's text and moved to
/// character boundaries, so every step is valid whatever its numbers (shrinking and fuzzing stay
/// simple); `usize::MAX` as a position means the end.
#[derive(Clone, Debug)]
pub enum Step {
    Insert {
        writer: usize,
        at: usize,
        text: String,
    },
    Delete {
        writer: usize,
        at: usize,
        len: usize,
    },
    /// `to` takes the first `upto` edits `from` has, in the order they reached `from`.
    Sync { from: usize, to: usize, upto: usize },
}

#[derive(Clone, Debug)]
pub struct Replica {
    pub writer: Writer,
    pub doc: Reference,
    /// The engine, fed the same edits: local ones through `Doc::edit`, synced ones as one batch.
    pub engine: Doc,
    /// Edits in the order they reached this writer (each after its parents).
    pub arrived: Vec<Edit>,
    own: u32,
}

/// Writers with their own copies, plus every edit in the order it was made.
#[derive(Clone, Debug)]
pub struct Sim {
    pub replicas: Vec<Replica>,
    pub all: Reference,
    tick: u64,
}

/// Clocks that disagree: some writers' edits carry times later than edits made after them.
const SKEW: [u64; 5] = [0, 25, 5, 40, 15];

impl Sim {
    pub fn new(writers: usize) -> Self {
        Sim {
            replicas: (0..writers)
                .map(|w| Replica {
                    writer: Writer::new(&format!("w{w}")),
                    doc: Reference::new(),
                    engine: Doc::new(),
                    arrived: Vec::new(),
                    own: 0,
                })
                .collect(),
            all: Reference::new(),
            tick: 0,
        }
    }

    pub fn apply(&mut self, step: &Step) {
        self.tick += 1;
        let n = self.replicas.len();
        match step {
            Step::Insert { writer, at, text } => {
                let r = &self.replicas[writer % n];
                let current = r.doc.text();
                let at = if *at == usize::MAX {
                    current.len()
                } else {
                    at % (current.len() + 1)
                };
                let at = floor_boundary(&current, at);
                self.edit(
                    writer % n,
                    Op::Insert {
                        at,
                        text: text.clone(),
                    },
                );
            }
            Step::Delete { writer, at, len } => {
                let current = self.replicas[writer % n].doc.text();
                if current.is_empty() {
                    return;
                }
                let at = floor_boundary(&current, at % current.len());
                let end = ceil_boundary(&current, at + 1 + len % (current.len() - at));
                let text = current[at..end].to_string();
                self.edit(writer % n, Op::Delete { at, text });
            }
            Step::Sync { from, to, upto } => {
                let (from, to) = (from % n, to % n);
                if from == to {
                    return;
                }
                let sent: Vec<Edit> = self.replicas[from]
                    .arrived
                    .iter()
                    .take(*upto)
                    .cloned()
                    .collect();
                self.receive(to, &sent);
            }
        }
    }

    fn edit(&mut self, w: usize, op: Op) {
        let time = self.tick * 10 + SKEW[w % SKEW.len()];
        let r = &mut self.replicas[w];
        let edit = Edit {
            id: EditId::new(&r.writer, r.own),
            parents: r.doc.heads(),
            time,
            op,
        };
        r.own += 1;
        assert_eq!(r.doc.add(edit.clone()), Ok(true), "{edit:?}");
        let made = r.engine.edit(&r.writer, time, edit.op.clone());
        assert_eq!(made.as_ref(), Ok(&edit), "the engine makes the same edit");
        assert_eq!(
            r.engine.text(),
            r.doc.text(),
            "{}'s engine after its edit",
            r.writer
        );
        r.arrived.push(edit.clone());
        assert_eq!(self.all.add(edit), Ok(true));
    }

    fn receive(&mut self, to: usize, edits: &[Edit]) {
        let r = &mut self.replicas[to];
        let mut batch = Vec::new();
        for edit in edits {
            if r.doc.add(edit.clone()).expect("a synced edit is valid") {
                r.arrived.push(edit.clone());
                batch.push(edit.clone());
            }
        }
        let before = r.engine.text().to_string();
        let ops = r
            .engine
            .merge(&batch)
            .expect("the engine takes a valid batch");
        let mut applied = before;
        for op in &ops {
            op.apply(&mut applied);
        }
        assert_eq!(
            applied,
            r.engine.text(),
            "the ops turn the old text into the new"
        );
        assert_eq!(
            r.engine.text(),
            r.doc.text(),
            "{}'s engine after a sync",
            r.writer
        );
    }

    /// Every writer gets every edit, each from the others in turn.
    pub fn sync_all(&mut self) {
        let n = self.replicas.len();
        for _ in 0..2 {
            for to in 0..n {
                for from in 0..n {
                    if from != to {
                        let sent = self.replicas[from].arrived.clone();
                        self.receive(to, &sent);
                    }
                }
            }
        }
    }

    /// Everything the plan says must hold, on this history.
    pub fn check(&self) {
        check_history(&self.all);
        let oracle = Oracle::build(&self.all);
        // Versions only some writers had: each one's copy agrees with the oracle there.
        for r in &self.replicas {
            assert_eq!(
                oracle.text_at(&r.doc.heads()),
                r.doc.text(),
                "{}'s copy",
                r.writer
            );
        }
        // Once everyone has everything, every copy holds the same bytes, whatever order they came in.
        let mut synced = self.clone();
        synced.sync_all();
        let text = synced.all.text();
        for r in &synced.replicas {
            assert_eq!(r.doc.text(), text, "{} converged", r.writer);
            assert_eq!(r.engine.text(), text, "{}'s engine converged", r.writer);
        }
        // The engine from nothing at every edit's version, and at each writer's.
        let engine = synced.replicas[0].engine.clone();
        for edit in self.all.edits() {
            let at = std::slice::from_ref(&edit.id);
            assert_eq!(
                engine.text_at(at).unwrap(),
                self.all.text_at(at).unwrap(),
                "the engine at {}",
                edit.id
            );
        }
        assert_eq!(
            oracle.text_at(&synced.all.heads()),
            text,
            "the oracle agrees"
        );
        // Other orders the same edits could have arrived in.
        for seed in 1..=3 {
            let order = shuffled_causal_order(self.all.edits(), seed);
            let mut doc = Reference::new();
            let mut one_by_one = Doc::new();
            for edit in &order {
                assert_eq!(doc.add(edit.clone()), Ok(true));
                one_by_one.merge(std::slice::from_ref(edit)).expect("valid");
            }
            assert_eq!(doc.text(), text, "replayed in order {seed}");
            assert_eq!(
                one_by_one.text(),
                text,
                "the engine, one by one in order {seed}"
            );
            let mut batch = Doc::new();
            batch.merge(&order).expect("valid");
            assert_eq!(
                batch.text(),
                text,
                "the engine, in one batch in order {seed}"
            );
        }
    }
}

/// Checks that need only the edits.
pub fn check_history(all: &Reference) {
    for edit in all.edits() {
        // What its writer saw, then what it did: exactly that text at its own version.
        let mut expected = all.text_at(&edit.parents).unwrap();
        edit.op.apply(&mut expected);
        assert_eq!(
            all.text_at(std::slice::from_ref(&edit.id)).unwrap(),
            expected,
            "{} means what its writer saw",
            edit.id
        );
    }
    assert_eq!(
        all.split_runs(),
        Vec::new(),
        "no run is split by an edit that didn't see it"
    );
}

/// diamond-types, fed the same edits. Each edit becomes its own agent named by its order key, so
/// diamond-types' rule for inserts at the same spot (agent name, then sequence) is ours exactly.
pub struct Oracle {
    log: OpLog,
    times: BTreeMap<EditId, usize>,
}

impl Oracle {
    pub fn build(all: &Reference) -> Self {
        let mut log = OpLog::new();
        let mut times = BTreeMap::new();
        for edit in all.edits() {
            let (time, writer, seq) = edit.order_key();
            let agent =
                log.get_or_create_agent_id(&format!("{time:020}\u{1}{writer}\u{1}{seq:010}"));
            let mut parents: Vec<usize> = edit.parents.iter().map(|p| times[p]).collect();
            parents.sort_unstable();
            let before = all.text_at(&edit.parents).unwrap();
            let last = match &edit.op {
                Op::Insert { at, text } => {
                    log.add_insert_at(agent, &parents, chars(&before, *at), text)
                }
                Op::Delete { at, text } => log.add_delete_at(
                    agent,
                    &parents,
                    chars(&before, *at)..chars(&before, at + text.len()),
                ),
            };
            times.insert(edit.id.clone(), last);
        }
        Oracle { log, times }
    }

    pub fn text_at(&self, version: &[EditId]) -> String {
        let mut v: Vec<usize> = version.iter().map(|id| self.times[id]).collect();
        v.sort_unstable();
        self.log.checkout(&v).content().to_string()
    }
}

/// Characters before byte `at`: diamond-types counts characters.
fn chars(text: &str, at: usize) -> usize {
    text[..at].chars().count()
}

fn floor_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_boundary(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// The edits in another order that still puts each after its parents, chosen by `seed`.
pub fn shuffled_causal_order(edits: &[Edit], seed: u64) -> Vec<Edit> {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut done: Vec<EditId> = Vec::new();
    let mut left: Vec<&Edit> = edits.iter().collect();
    let mut out = Vec::with_capacity(edits.len());
    while !left.is_empty() {
        let ready: Vec<usize> = (0..left.len())
            .filter(|&i| {
                let edit = left[i];
                edit.parents.iter().all(|p| done.contains(p))
                    && (edit.id.seq == 0
                        || done.contains(&EditId::new(&edit.id.writer, edit.id.seq - 1)))
            })
            .collect();
        let pick = ready[(next() % ready.len() as u64) as usize];
        let edit = left.remove(pick);
        done.push(edit.id.clone());
        out.push(edit.clone());
    }
    out
}

/// Text a writer might type: short, with multibyte characters and line breaks in the mix.
pub const PIECES: [&str; 8] = ["a", "b", "c", "é", "日", "🙂", "\n", " "];

/// Steps from bytes, four at a time, for the fuzz targets.
pub fn steps_from_bytes(data: &[u8]) -> (usize, Vec<Step>) {
    let writers = 2 + data.first().copied().unwrap_or(0) as usize % 4;
    let steps = data
        .get(1..)
        .unwrap_or_default()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            let writer = c[1] as usize;
            let at = if c[2] == 255 {
                usize::MAX
            } else {
                c[2] as usize
            };
            match c[0] % 8 {
                0..=3 => Step::Insert {
                    writer,
                    at,
                    text: PIECES[c[3] as usize % PIECES.len()].repeat(1 + (c[3] as usize / 8) % 4),
                },
                4 | 5 => Step::Delete {
                    writer,
                    at,
                    len: c[3] as usize % 6,
                },
                _ => Step::Sync {
                    from: c[3] as usize,
                    to: writer,
                    upto: if c[2] >= 128 {
                        usize::MAX
                    } else {
                        c[2] as usize % 16
                    },
                },
            }
        })
        .collect();
    (writers, steps)
}
