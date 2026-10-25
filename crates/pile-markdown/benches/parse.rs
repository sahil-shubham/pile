//! What parsing costs (D21): a keystroke's window reparse in a paragraph, heading or table of a 1 MB document,
//! one on a provisional markup line (I4′: the line being typed, read as typed) and the commit when the caret
//! leaves it, one inside a long list, and a full parse of 1 MB. The document is pile's own docs, concatenated.
//! Prints one JSON line per measure, gated by `bench/budgets.json`: `cargo bench -p pile-markdown --bench parse`.

use std::time::Instant;

use pile_markdown::syntax::{BlockKind, Syntax};
use pile_markdown::{ChangeSet, Edit, Text};

fn quantile(mut v: Vec<f64>, q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

/// pile's docs, concatenated in a fixed order, cut to `len` bytes at a line end.
fn corpus(len: usize) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs");
    let mut paths = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from(root)];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    let mut text = String::new();
    while text.len() < len {
        for path in &paths {
            text.push_str(&std::fs::read_to_string(path).unwrap_or_default());
            text.push_str("\n\n");
        }
    }
    let cut = text[..len].rfind('\n').map_or(len, |n| n + 1);
    text.truncate(cut);
    text
}

/// The fastest of three runs of `f`, in seconds: one sample, with the scheduler's interruptions taken out (the
/// machine runs other work, and a single run's p99 measured that instead of the parser).
fn best_of_three<T>(mut f: impl FnMut() -> T) -> f64 {
    (0..3)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(f());
            start.elapsed().as_secs_f64()
        })
        .fold(f64::MAX, f64::min)
}

/// Types one character at each of `positions`, timing each window reparse in microseconds.
fn keystrokes(doc: &Text, syntax: &Syntax, positions: &[usize]) -> Vec<f64> {
    positions
        .iter()
        .map(|&at| {
            let changes = ChangeSet::of([Edit::insert(at, "x")], doc.len());
            let new = changes.apply(doc);
            best_of_three(|| syntax.update(doc, &new, &changes)) * 1e6
        })
        .collect()
}

fn main() {
    let budgets = serde_like::read();
    let mut failed = false;
    let mut report = |name: &str, value: f64, unit: &str, budget: Option<f64>| {
        let over = budget.is_some_and(|b| value > b);
        failed |= over;
        let budget = budget.map_or("null".into(), |b| b.to_string());
        println!(r#"{{"bench":"{name}","value":{value:.3},"unit":"{unit}","budget":{budget},"over":{over}}}"#);
    };

    let text = corpus(1 << 20);
    let doc = Text::from_str(&text);

    let full: Vec<f64> = (0..30).map(|_| best_of_three(|| Syntax::parse(&doc)) * 1e3).collect();
    report("parse_full_1mb_p99", quantile(full, 0.99), "ms", budgets.get("parse_full_1mb_p99_ms"));

    // Keystrokes in the middle of paragraphs, headings and tables, spread over the document.
    let syntax = Syntax::parse(&doc);
    let positions: Vec<usize> = syntax
        .blocks()
        .filter(|(_, b)| matches!(b.kind(), BlockKind::Paragraph | BlockKind::Heading { .. } | BlockKind::Table))
        .step_by(7)
        .map(|(start, b)| doc.floor_char_boundary(start + b.len() / 3))
        .take(2000)
        .collect();
    let times = keystrokes(&doc, &syntax, &positions);
    report("parse_keystroke_p50", quantile(times.clone(), 0.5), "us", None);
    report("parse_keystroke_p99", quantile(times, 0.99), "us", budgets.get("parse_keystroke_p99_us"));

    // The line being typed under a paragraph, its markup read as typed (W3, W5): the keystroke that would make
    // it a setext underline (`--` + `-`), an opening fence (`` + `` ` ``) or an empty item (`-` + ` `) is the window
    // reparse with that line read as typed; leaving the line commits it, re-reading it as the bytes say (an open
    // fence then runs to the page's end, as typing it did before W5).
    for (name, markup, key) in [("setext", "--", "-"), ("fence", "``", "`"), ("item", "-", " ")] {
        let (mut typed, mut left) = (Vec::new(), Vec::new());
        for &at in positions.iter().step_by(10).take(150) {
            let end = text[at..].find('\n').map_or(text.len(), |n| at + n);
            let with_line = format!("{}\n{markup}{}", &text[..end], &text[end..]);
            let doc = Text::from_str(&with_line);
            let line = end + 1;
            let syntax = Syntax::parse_provisional(&doc, Some(line));
            let changes = ChangeSet::of([Edit::insert(line + markup.len(), key)], doc.len());
            let new = changes.apply(&doc);
            typed.push(best_of_three(|| syntax.update_provisional(&doc, &new, &changes, Some(line))) * 1e6);
            let after = syntax.update_provisional(&doc, &new, &changes, Some(line));
            let none = ChangeSet::empty(new.len());
            left.push(best_of_three(|| after.update_provisional(&new, &new, &none, None)) * 1e6);
        }
        report(&format!("parse_provisional_{name}_keystroke_p50"), quantile(typed.clone(), 0.5), "us", None);
        report(&format!("parse_provisional_{name}_keystroke_p99"), quantile(typed, 0.99), "us", budgets.get("parse_keystroke_p99_us"));
        report(&format!("parse_provisional_{name}_commit_p99"), quantile(left, 0.99), "us", None);
    }

    // A 150 KB list, a link and bold on every item, in the middle of the document: the whole list is the window.
    let list: String = (0..2500).map(|i| format!("- item {i} with **some** text and a [link](https://x.y/{i})\n")).collect();
    let middle = text.len() / 2;
    let middle = text[..middle].rfind("\n\n").map_or(middle, |n| n + 2);
    let with_list = format!("{}{}\n{}", &text[..middle], list, &text[middle..]);
    let doc = Text::from_str(&with_list);
    let syntax = Syntax::parse(&doc);
    let positions: Vec<usize> = (0..300).map(|i| middle + 10 + i * (list.len() / 300)).map(|p| doc.floor_char_boundary(p)).collect();
    let times = keystrokes(&doc, &syntax, &positions);
    report("parse_list_150kb_keystroke_p99", quantile(times, 0.99), "us", budgets.get("parse_list_150kb_keystroke_p99_us"));

    if failed {
        std::process::exit(1);
    }
}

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
            let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
            rest[..end].parse().ok()
        }
    }
}
