//! Writing shaped like a journal's, for measuring merges (`benches/merge.rs`, and the iPhone's
//! bench mode in `crates/pile-ios`): a 25 KB page, typing in runs at a few places,
//! backspacing, now and then a jump. Deterministic for a seed.

use crate::{Doc, Edit, Op, Writer};

/// A writer typing into its own copy.
pub struct Typist {
    pub doc: Doc,
    writer: Writer,
    cursor: usize,
    seed: u64,
    time: u64,
}

impl Typist {
    pub fn new(doc: Doc, name: &str, seed: u64) -> Self {
        let cursor = doc.text().len() / 2;
        Typist {
            doc,
            writer: Writer::new(name),
            cursor,
            seed,
            time: 0,
        }
    }

    fn next(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }

    /// One 100 ms batch of typing, as pile's log records it.
    pub fn step(&mut self) -> Edit {
        self.time += 100;
        let text = self.doc.text().to_string();
        let roll = self.next() % 100;
        if roll < 3 {
            self.cursor = (self.next() as usize) % (text.len() + 1);
        }
        while !text.is_char_boundary(self.cursor) {
            self.cursor -= 1;
        }
        let op = if roll < 15 && self.cursor > 0 {
            let mut from = self.cursor.saturating_sub(1 + (self.next() % 4) as usize);
            while !text.is_char_boundary(from) {
                from -= 1;
            }
            let removed = text[from..self.cursor].to_string();
            self.cursor = from;
            Op::Delete {
                at: from,
                text: removed,
            }
        } else {
            let words = [
                "the ", "river ", "was ", "low ", "and ", "gold", ". ", "é", "\n- ",
            ];
            let typed: String = (0..1 + self.next() % 3)
                .map(|_| words[(self.next() % 9) as usize])
                .collect();
            let at = self.cursor;
            self.cursor += typed.len();
            Op::Insert { at, text: typed }
        };
        let (writer, time) = (self.writer.clone(), self.time);
        self.doc.edit(&writer, time, op).expect("a valid edit")
    }
}

/// A 25 KB page, as one writer's first edit.
pub fn page() -> Doc {
    let para = "Morning pages: what happened, what I'm thinking about, and what to do next. \
                Some lines are short.\n- a list item\n- [ ] a task to come back to\n\n";
    let mut doc = Doc::new();
    doc.edit(
        &Writer::new("base"),
        0,
        Op::Insert {
            at: 0,
            text: para.repeat(25 * 1024 / para.len()),
        },
    )
    .unwrap();
    doc
}

/// A day apart: from the same page, `mac` writes 3,000 batches and `phone` 300. Returns each
/// side's document and edits.
pub fn day_apart() -> ((Doc, Vec<Edit>), (Doc, Vec<Edit>)) {
    apart(3000, 300, 11, 23)
}

/// From the same page, one writer makes `a` edits and another `b`.
pub fn apart(a: usize, b: usize, seed_a: u64, seed_b: u64) -> ((Doc, Vec<Edit>), (Doc, Vec<Edit>)) {
    let base = page();
    let mut mac = Typist::new(base.clone(), "mac", seed_a);
    let mut phone = Typist::new(base, "phone", seed_b);
    let mac_edits: Vec<Edit> = (0..a).map(|_| mac.step()).collect();
    let phone_edits: Vec<Edit> = (0..b).map(|_| phone.step()).collect();
    ((mac.doc, mac_edits), (phone.doc, phone_edits))
}
