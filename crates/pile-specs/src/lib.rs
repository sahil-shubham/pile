//! The Quint specs in `specs/` tied to pile's real code. A spec's checker proves its claims about
//! the model; these replays show the model is the code: a trace of the model (`quint run
//! --mbt`) is played through the real Rust step by step, and the real state is compared with the
//! model's after every step. A trace the real code can't follow is a spec that drifted.
//!
//! `cargo test -p pile-specs` replays the traces checked in under `fixtures/`;
//! `scripts/check-specs.sh` generates fresh ones from fixed seeds into `target/specs/traces/`
//! and replays those (`itf::TRACES`). See `specs/README.md`.

pub mod front;
pub mod itf;
pub mod server;
pub mod sync;
pub mod sync_files;
