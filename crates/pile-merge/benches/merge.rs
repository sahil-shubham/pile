//! What merging costs, on writing shaped like a journal's: a 25 KB page, typing in runs at a few
//! places, backspacing, now and then a jump. Prints one JSON line per measure (as the other
//! benches do), gated by `bench/budgets.json`: `cargo bench -p pile-merge --bench merge`.

use std::time::Instant;

use pile_merge::scenario::{Typist, apart, day_apart, page};
use pile_merge::{Doc, Edit};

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
    let shared: Vec<Edit> = page().edits().cloned().collect();
    let ((mac_doc, mac_edits), (phone_doc, phone_edits)) = day_apart();
    let mut on_mac = mac_doc.clone();
    let t = Instant::now();
    on_mac.merge(&phone_edits).unwrap();
    report(
        "merge_day_into_mac",
        t.elapsed().as_secs_f64() * 1e3,
        "ms",
        budgets.get("merge_day_ms"),
    );
    let mut on_phone = phone_doc.clone();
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
    let ((mut week, _), (_, phone_edits)) = apart(30_000, 1000, 31, 37);
    let t = Instant::now();
    week.merge(&phone_edits).unwrap();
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
