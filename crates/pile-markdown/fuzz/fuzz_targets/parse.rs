//! Ingest of whole documents into blocks and spans. Run:
//! `cd crates/pile-markdown/fuzz && cargo +nightly fuzz run parse -s none -- -max_total_time=3600`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    pile_markdown::fuzz::parse(text);
});
