//! Histories from bytes, checked against every property and the oracle (`tests/common`). Run
//! overnight: `cd crates/pile-merge/fuzz && cargo +nightly fuzz run merge -- -max_total_time=28800`.
#![no_main]

#[path = "../../tests/common/mod.rs"]
mod common;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let (writers, steps) = common::steps_from_bytes(data);
    let mut sim = common::Sim::new(writers);
    for step in steps.iter().take(64) {
        sim.apply(step);
    }
    sim.check();
});
