//! What find costs (E7, `e7/modes-find.md` §3.6): building a page's search text, an index update after a keystroke,
//! and plain and regex queries, on 1 MB and 5 MB of pile's own docs concatenated. Prints one JSON line per measure:
//! `cargo bench -p pile-markdown --bench search`.

use std::sync::Arc;
use std::time::Instant;

use pile_markdown::search::{Matcher, SearchIndex, SearchQuery};
use pile_markdown::{Config, EditorState, Edit, Text, TransactionSpec};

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

/// The fastest of five runs of `f`, in milliseconds: the machine runs other work.
fn best_of_five<T>(mut f: impl FnMut() -> T) -> f64 {
    (0..5)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(f());
            start.elapsed().as_secs_f64() * 1e3
        })
        .fold(f64::MAX, f64::min)
}

fn report(name: &str, value: f64, extra: &str) {
    println!(r#"{{"bench":"{name}","value":{value:.3},"unit":"ms"{extra}}}"#);
}

fn main() {
    for (label, len) in [("1mb", 1usize << 20), ("5mb", 5 << 20)] {
        let text = corpus(len);
        // Parsed in full: the page's display, not the plain paragraphs a large document starts as.
        let config = Arc::new(Config { sync_parse_limit: usize::MAX, ..Config::default() });
        let state = EditorState::new(Text::from_str(&text), config);
        let index = SearchIndex::new(&state);
        let pieces: usize = index.blocks().map(|(_, b)| b.pieces().len()).sum();
        let bytes: usize = index.blocks().flat_map(|(_, b)| b.pieces()).map(|p| p.text().len()).sum();
        report(
            &format!("search_index_build_{label}"),
            best_of_five(|| SearchIndex::new(&state)),
            &format!(r#","blocks":{},"pieces":{pieces},"text_bytes":{bytes}"#, state.syntax().len_blocks()),
        );
        let at = text.len() / 2;
        let at = (at..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(0);
        let typed = state.update(TransactionSpec::edits([Edit::insert(at, "x")])).state();
        report(&format!("search_index_update_{label}"), best_of_five(|| index.update(&typed)), "");
        let queries: &[(&str, SearchQuery)] = &[
            ("plain_word", SearchQuery::new("editor")),
            ("plain_rare", SearchQuery::new("frontmatter fold")),
            ("plain_e", SearchQuery::new("e")),
            ("plain_accented", SearchQuery::new("café")),
            ("match_case", SearchQuery { match_case: true, ..SearchQuery::new("Typora") }),
            ("whole_word", SearchQuery { whole_word: true, ..SearchQuery::new("the") }),
            ("regex_word", SearchQuery { regex: true, ..SearchQuery::new(r"\w+tion\b") }),
            ("regex_digits", SearchQuery { regex: true, ..SearchQuery::new(r"\d+ ms") }),
        ];
        for (name, query) in queries {
            let matcher = Matcher::for_state(query, &state).expect("valid");
            // The first query on an index also makes its folded copies; later ones only scan.
            let fresh = SearchIndex::new(&state);
            let start = Instant::now();
            let first = fresh.matches(&matcher).count();
            let first_ms = start.elapsed().as_secs_f64() * 1e3;
            let ms = best_of_five(|| index.matches(&matcher).count());
            report(&format!("search_{name}_{label}"), ms, &format!(r#","matches":{first},"first_query_ms":{first_ms:.3}"#));
        }
    }
}
