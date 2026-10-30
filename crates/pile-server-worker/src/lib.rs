//! pile's own server on Cloudflare (`docs/research/sync-server.md` §3, §5.1), and the tool that
//! puts it there for the proof of concept.
//!
//! Built for wasm32, this crate is the Worker: `pile_server::Gateway` in front of an R2 binding
//! (`r2`: no bucket key exists anywhere, the bytes stream through the Worker untouched), with
//! the control plane (the device list, invites) and the doorbell in one Durable Object per pile
//! (`doorbell`), which the Worker asks once per request (`fetch`). The `phase0` feature adds the
//! few routes the Phase 0 suite needs to show what R2 itself refuses (`phase0`); `cpu`, the
//! routes that measure what each way of handling a body costs in CPU (`cpu`).
//!
//! Built natively, it's the deploy tool (`deploy`): the bundle (wasm-bindgen and worker-build's
//! shim, in-process: no wrangler, no Node), and the Cloudflare REST calls that make, check and
//! take back a `pile-poc-*` Worker and its bucket, every one of them through one guarded client
//! (`deploy::guard`).

#[cfg(all(target_arch = "wasm32", feature = "cpu"))]
mod cpu;
#[cfg(target_arch = "wasm32")]
mod doorbell;
#[cfg(target_arch = "wasm32")]
mod fetch;
#[cfg(all(target_arch = "wasm32", feature = "phase0"))]
mod phase0;
#[cfg(target_arch = "wasm32")]
mod r2;

#[cfg(not(target_arch = "wasm32"))]
pub mod deploy;
