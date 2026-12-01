//! pile's code highlighter on a sample of fences. The sample `docs/research/editor-core/e6/code-images.md` §1.3
//! measured came from private notes and isn't in the repo; any JSONL of fences in the same format works.
//!
//! `cargo run --release -p pile --example highlight_eval -- classes IN.jsonl OUT.jsonl` writes, per block of IN
//! (`{"lang", "text"}` lines), `{"pile": "<class digit per byte>"}` (null when pile shows it plain): the input of
//! `score.py`.
//!
//! `cargo run --release -p pile --example highlight_eval -- time IN.jsonl` prints what highlighting costs: the
//! preload, then per block on a warm second pass (p50, p90, p99, max), and the slowest first use of a language
//! after the preload.

use std::io::Write;
use std::time::Instant;

use pile::code_highlight::Syntect;
use pile_editor::Highlighter;

fn blocks(path: &str) -> Vec<(String, String)> {
    std::fs::read_to_string(path)
        .expect("readable input")
        .lines()
        .map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).expect("a JSON line");
            (v["lang"].as_str().unwrap_or("").to_string(), v["text"].as_str().unwrap_or("").to_string())
        })
        .collect()
}

fn lang(l: &str) -> Option<&str> {
    (!l.is_empty()).then_some(l)
}

/// The `p` quantile of `sorted`, `None` when it's empty.
fn pct(sorted: &[f64], p: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    Some(sorted[(last as f64 * p).round() as usize])
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let h = Syntect::new();
    match args.get(1).map(String::as_str) {
        Some("classes") => {
            let mut out = std::fs::File::create(&args[3]).expect("writable output");
            for (l, text) in blocks(&args[2]) {
                let spans = h.highlight(lang(&l), &text);
                let line = if lang(&l).and_then(|l| h.syntax(l)).is_none() {
                    serde_json::json!({ "pile": null })
                } else {
                    let mut classes = vec![b'0'; text.len()];
                    for (r, c) in spans {
                        classes[r].fill(b'0' + c as u8);
                    }
                    serde_json::json!({ "pile": String::from_utf8(classes).expect("digits") })
                };
                writeln!(out, "{line}").expect("written");
            }
        }
        Some("time") => {
            let blocks = blocks(&args[2]);
            let t = Instant::now();
            h.preload();
            println!("preload (grammars + bash, go, python, sql, json, yaml): {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
            let mut first: Vec<(f64, String)> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for (l, text) in &blocks {
                let t = Instant::now();
                h.highlight(lang(l), text);
                let ms = t.elapsed().as_secs_f64() * 1e3;
                if seen.insert(l.to_lowercase()) {
                    first.push((ms, l.clone()));
                }
            }
            let mut warm: Vec<f64> = blocks
                .iter()
                .filter(|(l, _)| lang(l).and_then(|l| h.syntax(l)).is_some())
                .map(|(l, text)| {
                    let t = Instant::now();
                    h.highlight(lang(l), text);
                    t.elapsed().as_secs_f64() * 1e3
                })
                .collect();
            warm.sort_by(f64::total_cmp);
            match (pct(&warm, 0.5), pct(&warm, 0.9), pct(&warm, 0.99), pct(&warm, 1.0)) {
                (Some(p50), Some(p90), Some(p99), Some(max)) => println!(
                    "warm, {} highlighted blocks: p50 {p50:.3} ms, p90 {p90:.3}, p99 {p99:.3}, max {max:.3}",
                    warm.len()
                ),
                _ => println!("warm, 0 highlighted blocks: nothing to time (every fence is plain)"),
            }
            first.sort_by(|a, b| b.0.total_cmp(&a.0));
            let slowest: Vec<String> = first.iter().take(5).map(|(ms, l)| format!("{l} {ms:.1} ms")).collect();
            println!("slowest first use after the preload: {}", slowest.join(", "));
        }
        _ => eprintln!("usage: highlight_eval classes IN.jsonl OUT.jsonl | time IN.jsonl"),
    }
}
