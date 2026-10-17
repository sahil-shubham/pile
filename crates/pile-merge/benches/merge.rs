//! What merging costs, on writing shaped like a journal's: a 25 KB page, typing in runs at a few
//! places, backspacing, now and then a jump. Prints one JSON line per measure (as the other
//! benches do), gated by `bench/budgets.json`: `cargo bench -p pile-merge --bench merge`.

use std::time::Instant;

use pile_merge::{Doc, Edit, Op, Writer};

/// A writer typing into its own copy.
struct Typist {
    doc: Doc,
    writer: Writer,
    cursor: usize,
    seed: u64,
    time: u64,
}

impl Typist {
    fn new(doc: Doc, name: &str, seed: u64) -> Self {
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
    fn step(&mut self) -> Edit {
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

fn page() -> Doc {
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

fn quantile(mut v: Vec<f64>, q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

fn main() {
    let budgets: serde_like::Budgets = serde_like::read();
    let mut failed = false;
    let mut report = |name: &str, value: f64, unit: &str, budget: Option<f64>| {
        let over = budget.is_some_and(|b| value > b);
        failed |= over;
        let budget = budget.map_or("null".into(), |b| b.to_string());
        println!(
            r#"{{"bench":"{name}","value":{value:.3},"unit":"{unit}","budget":{budget},"over":{over}}}"#
        );
    };

    // Typing: each keystroke batch recorded and applied, on a 25 KB page.
    let mut mac = Typist::new(page(), "mac", 7);
    let mut per = Vec::new();
    for _ in 0..3000 {
        let t = Instant::now();
        mac.step();
        per.push(t.elapsed().as_secs_f64() * 1e6);
    }
    report(
        "merge_local_edit_p99",
        quantile(per, 0.99),
        "us",
        budgets.get("merge_local_edit_p99_us"),
    );

    // A day apart: the Mac types 3,000 batches, the phone 300, from the same page; then each
    // takes the other's.
    let base = page();
    let shared: Vec<Edit> = base.edits().cloned().collect();
    let mut mac = Typist::new(base.clone(), "mac", 11);
    let mut phone = Typist::new(base, "phone", 23);
    let mac_edits: Vec<Edit> = (0..3000).map(|_| mac.step()).collect();
    let phone_edits: Vec<Edit> = (0..300).map(|_| phone.step()).collect();
    let mut on_mac = mac.doc.clone();
    let t = Instant::now();
    on_mac.merge(&phone_edits).unwrap();
    report(
        "merge_day_into_mac",
        t.elapsed().as_secs_f64() * 1e3,
        "ms",
        budgets.get("merge_day_ms"),
    );
    let mut on_phone = phone.doc.clone();
    let t = Instant::now();
    on_phone.merge(&mac_edits).unwrap();
    report(
        "merge_day_into_phone",
        t.elapsed().as_secs_f64() * 1e3,
        "ms",
        budgets.get("merge_day_ms"),
    );
    assert_eq!(on_mac.text(), on_phone.text(), "both sides agree");

    // Catching up with no concurrency: the phone takes the Mac's day as a fast-forward.
    let mut behind = Doc::new();
    behind.merge(&shared).unwrap();
    let t = Instant::now();
    behind.merge(&mac_edits).unwrap();
    report(
        "merge_fast_forward_3000",
        t.elapsed().as_secs_f64() * 1e3,
        "ms",
        None,
    );

    // A week apart: 30,000 on the Mac, 1,000 on the phone.
    let base = page();
    let mut mac = Typist::new(base.clone(), "mac", 31);
    let mut phone = Typist::new(base, "phone", 37);
    for _ in 0..30_000 {
        mac.step();
    }
    let phone_edits: Vec<Edit> = (0..1000).map(|_| phone.step()).collect();
    let t = Instant::now();
    mac.doc.merge(&phone_edits).unwrap();
    report(
        "merge_week_into_mac",
        t.elapsed().as_secs_f64() * 1e3,
        "ms",
        None,
    );

    std::process::exit(i32::from(failed));
}

/// The budgets file, read without a JSON dependency: `"key": number` pairs.
mod serde_like {
    pub struct Budgets(String);

    pub fn read() -> Budgets {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench/budgets.json");
        Budgets(std::fs::read_to_string(path).unwrap_or_default())
    }

    impl Budgets {
        pub fn get(&self, key: &str) -> Option<f64> {
            let at = self.0.find(&format!("\"{key}\""))?;
            let rest = &self.0[at + key.len() + 2..];
            let rest = rest.trim_start().strip_prefix(':')?.trim_start();
            let end = rest
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .unwrap_or(rest.len());
            rest[..end].parse().ok()
        }
    }
}
