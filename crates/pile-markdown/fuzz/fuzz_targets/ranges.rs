//! pulldown-cmark's offset iterator, the path pile uses and upstream doesn't fuzz (D23). Run:
//! `cd crates/pile-markdown/fuzz && cargo +nightly fuzz run ranges -s none -- -max_total_time=3600`.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|text: &str| {
    pile_markdown::fuzz::parser_ranges(text);
});
