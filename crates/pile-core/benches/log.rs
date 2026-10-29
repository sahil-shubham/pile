//! The cost of the write path on a 25 KB page: recording a keystroke batch, saving the file, and
//! reopening a day with thousands of edits. Prints JSON lines; exits non-zero if over budget.

use std::path::Path;
use std::time::{Duration, Instant};

use jiff::Zoned;
use pile_core::log::{DocLog, Src};
use pile_core::save;

fn budgets() -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/budgets.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("bench/budgets.json")).unwrap()
}

fn pct(samples: &mut [Duration], p: f64) -> Duration {
    samples.sort();
    samples[((samples.len() - 1) as f64 * p).round() as usize]
}

/// About 25 KB of prose: the p99 note size in the user's notes.
fn page() -> String {
    let para = "Morning pages: what happened, what I'm thinking about, and what to do next. \
                Some lines are short.\n- a list item\n- [ ] a task to come back to\n\n";
    para.repeat(25 * 1024 / para.len())
}

fn main() {
    let budgets = budgets();
    let mut failed = false;
    let mut report = |name: &str, value: f64, unit: &str, budget_key: &str| {
        let budget = budgets[budget_key].as_f64();
        let over = budget.is_some_and(|b| value > b);
        failed |= over;
        println!(
            "{}",
            serde_json::json!({"bench": name, "value": (value * 100.0).round() / 100.0, "unit": unit, "budget": budget, "over": over})
        );
    };

    let dir = tempfile::tempdir().unwrap();
    let private = dir.path().join(".pile");
    let file = dir.path().join("page.md");
    let now = Zoned::now();
    let mut text = page();
    save::write_atomic(&file, text.as_bytes()).unwrap();
    let (mut log, _) =
        DocLog::open(&private, "01J9ZK3Q6V8M2T4N7R1B5C0D9E", "bench", &file, &now).unwrap();

    // Typing near the end of the page, a few characters per 100 ms batch.
    let mut records = Vec::new();
    for i in 0..5_000 {
        let at = text.len() - 40;
        text.insert_str(at, ["a", "bc", " de"][i % 3]);
        let start = Instant::now();
        log.record(&text, Src::Key, &now, &now).unwrap();
        records.push(start.elapsed());
    }
    let p99 = pct(&mut records, 0.99);
    report(
        "log_record_p99",
        p99.as_secs_f64() * 1e6,
        "us",
        "log_record_p99_us",
    );

    // As `Doc::save_unless_changed` saves: the log flushed (write-ahead), the file replaced, the
    // save recorded and left to the next flush.
    let mut saves = Vec::new();
    for i in 0..30 {
        let at = text.len() - 40;
        text.insert_str(at, ["a", "bc", " de"][i % 3]);
        log.record(&text, Src::Key, &now, &now).unwrap();
        let start = Instant::now();
        log.sync().unwrap();
        let saved = save::write_atomic(&file, text.as_bytes()).unwrap();
        log.saved(&file, saved, pile_core::By::Pile, &now).unwrap();
        saves.push(start.elapsed());
    }
    let p50 = pct(&mut saves, 0.5);
    report(
        "save_p50 (atomic write + F_FULLFSYNC)",
        p50.as_secs_f64() * 1e3,
        "ms",
        "save_p50_ms",
    );
    drop(log);

    let start = Instant::now();
    let (log, _) =
        DocLog::open(&private, "01J9ZK3Q6V8M2T4N7R1B5C0D9E", "bench", &file, &now).unwrap();
    let open = start.elapsed();
    assert_eq!(log.text(), text);
    report(
        "log_open_5k_edits",
        open.as_secs_f64() * 1e3,
        "ms",
        "log_open_5k_edits_ms",
    );

    std::process::exit(i32::from(failed));
}
