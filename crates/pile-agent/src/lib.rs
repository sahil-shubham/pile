//! pile's agent: no GPUI, one small loop. Read-only tools over the pile, one append-only feedback
//! file, and any OpenAI-compatible endpoint (OpenRouter pinned to zero-data-retention providers).
//! Plan: `docs/PLAN-v0-ask.md`.
//!
//! - `endpoint`: where requests go, and the privacy invariant (the only place request bodies are built).
//! - `sse`: the streaming wire format.
//! - `run`: the loop as a state machine that does no I/O.
//! - `tools`: what the agent can do.
//! - `session`: one conversation on its own thread, driving the run with real I/O.
//! - `zdr`: which OpenRouter models have a zero-retention endpoint with tools.

pub mod endpoint;
#[cfg(feature = "test-support")]
pub mod fake;
pub mod message;
pub mod run;
pub mod session;
pub mod sse;
pub mod store;
pub mod tools;
pub mod zdr;

pub use endpoint::Endpoint;
pub use message::{Message, ToolCall};
pub use session::{Config, Event, Question, Session};
