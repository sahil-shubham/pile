//! Benchmark 1, part 2: the abstract model's counterexamples (`registry.rs`, manifests) replayed
//! by hand against pile's real `Gateway` + `LocalControl`, the tie between model and code.
//!
//! A request is a real future, driven by hand: the bucket's `put_new` for `m/` waits until the
//! script lets the upload land, and can then lose the answer (never return), after which the
//! future is dropped, as axum drops a request whose client hung up, or a Worker out of time.
//! That puts a crash point exactly between the bucket's write and `manifests_changed`
//! (crates/pile-server/src/gateway.rs:207-211).
//!
//! "Old" is the real gateway behind a `Control` that keeps the old contract: no
//! `manifest_begin`, and only a write that was answered moves the generation.
//!
//! Run: cargo run --release --bin manifest_replay

use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::task::{Context, Poll, Waker};

use futures::executor::block_on;
use pile_protocol::api::Gen;
use pile_protocol::device::DeviceId;
use pile_protocol::request::Signed;
use pile_server::control::{Call, Change, Control, Grant};
use pile_server::memory::Memory;
use pile_server::registry::{Op, Refused};
use pile_server::{Bucket, Gateway, LocalControl, Object, Page, Put, PutError, Registry, Silent};
use pile_stateright_pilot::real::{EPOCH, NOW, answer, bucket_of, joined, mac, phone, signed};

/// A bucket whose manifest writes take as long as the script says, and can lose the answer.
#[derive(Default)]
struct Slow {
    inner: Memory,
    landed: AtomicBool,
    lose_answer: AtomicBool,
}

impl Bucket for Slow {
    type Body = Vec<u8>;
    fn kind(&self) -> &'static str {
        "slow"
    }
    async fn get(&self, name: &str) -> io::Result<Option<Object<Vec<u8>>>> {
        self.inner.get(name).await
    }
    async fn put_new(&self, name: &str, body: Vec<u8>, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        if !name.starts_with("m/") {
            return self.inner.put_new(name, body, len, sha256).await;
        }
        std::future::poll_fn(|_| if self.landed.load(SeqCst) { Poll::Ready(()) } else { Poll::Pending }).await;
        let put = self.inner.put_new(name, body, len, sha256).await;
        if self.lose_answer.load(SeqCst) {
            std::future::pending::<()>().await;
        }
        put
    }
    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        self.inner.list(prefix, after, limit).await
    }
    async fn delete(&self, name: &str) -> io::Result<()> {
        self.inner.delete(name).await
    }
}

/// The old contract over the real control plane.
struct Old<C>(C);

impl<C: Control> Control for Old<C> {
    async fn auth(&self, signed: &Signed, op: Op<'_>, now: i64) -> Result<Grant, Refused> {
        self.0.auth(signed, op, now).await
    }
    async fn manifest_begin(&self, _: DeviceId, _: &str, _: Change, _: i64) -> Result<(), Refused> {
        Ok(())
    }
    async fn manifests_changed(&self, by: DeviceId, name: &str, ring: bool, now: i64) -> Option<Gen> {
        if ring { self.0.manifests_changed(by, name, ring, now).await } else { None }
    }
    async fn call(&self, call: &Call, signed: &Signed, body: &[u8], now: i64) -> Result<(u16, Vec<u8>), Refused> {
        self.0.call(call, signed, body, now).await
    }
}

const MANIFEST: &str = "m/0123456789abcdef0123456789abcdef/1";

struct Phone {
    etag: Option<String>,
    nonce: u64,
}

impl Phone {
    /// The phone's sync looking for news: `GET /v1/list?prefix=m/`, with its kept ETag.
    fn list<C: Control>(&mut self, server: &Gateway<Arc<Slow>, C>, now: i64) -> String {
        self.nonce += 1;
        let condition = self.etag.clone().map(|e| format!("\"{e}\""));
        let extra: Vec<(&str, &str)> = condition.iter().map(|c| ("If-None-Match", c.as_str())).collect();
        let a = answer(server, signed(&phone(), "GET", "/v1/list?prefix=m/", b"", &extra, now, 1000 + self.nonce), now);
        self.etag = a.header("ETag").map(|e| e.trim_matches('"').to_owned());
        match a.status {
            304 => "304".into(),
            200 => format!("200, lists the manifest: {}", a.body.contains(MANIFEST)),
            s => format!("{s} {}", a.body),
        }
    }
}

fn put_request(now: i64, nonce: u64) -> pile_server::Request<Vec<u8>> {
    signed(&mac(), "PUT", &format!("/v1/o/{MANIFEST}"), b"sealed manifest", &[("If-None-Match", "*")], now, nonce)
}

/// Runs one scenario; `past_grace`: the upload is still going when PENDING_GRACE runs out.
fn scenario<C: Control>(label: &str, server: Gateway<Arc<Slow>, C>, past_grace: bool) -> bool {
    println!("-- {label}");
    let bucket = server.bucket.clone();
    let mut phone = Phone { etag: None, nonce: 0 };
    let t0 = NOW;
    println!("   t+0   phone lists:                      {}", phone.list(&server, t0));
    // The Mac's manifest write: begun, its body still arriving.
    bucket.lose_answer.store(true, SeqCst);
    {
        let mut put = pin!(server.handle(put_request(t0, 1), t0));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(put.as_mut().poll(&mut cx).is_pending(), "the write waits for its body");
        if past_grace {
            println!("   t+31  phone lists (upload going on):  {}", phone.list(&server, t0 + 31));
        }
        bucket.landed.store(true, SeqCst);
        assert!(put.as_mut().poll(&mut cx).is_pending(), "landed, its answer lost");
        println!("   t+40  the manifest is in the bucket:  {}", block_on(bucket.get(MANIFEST)).unwrap().is_some());
    } // dropped: no manifests_changed
    let first = phone.list(&server, t0 + 41);
    println!("   t+41  phone lists:                    {first}");
    println!("   t+600 phone lists:                    {}", phone.list(&server, t0 + 600));
    let missed = !first.contains("true");
    // Fairness for the writer: it keeps syncing, so it sends the write again.
    bucket.lose_answer.store(false, SeqCst);
    let again = answer(&server, put_request(t0 + 601, 2), t0 + 601);
    println!("   t+601 the Mac sends it again:        {}", again.status);
    println!("   t+602 phone lists:                    {}", phone.list(&server, t0 + 602));
    missed
}

fn fresh() -> (Arc<Slow>, LocalControl<Arc<Slow>, Silent>) {
    let notes = joined();
    let slow = Arc::new(Slow::default());
    for (name, bytes) in bucket_of(&notes).contents() {
        block_on(slow.inner.put_new(&name, bytes.clone(), bytes.len() as u64, pile_protocol::sha256(&bytes))).unwrap();
    }
    let (registry, _) = Registry::from_notes(notes, NOW, EPOCH);
    (slow.clone(), LocalControl::new(slow, Silent, registry))
}

fn main() {
    let (b, c) = fresh();
    let old = scenario("old contract, answer lost after the write", Gateway { bucket: b, control: Old(c), build: "old" }, false);
    let (b, c) = fresh();
    let fixed = scenario("fixed, answer lost after the write", Gateway { bucket: b, control: c, build: "fixed" }, false);
    let (b, c) = fresh();
    let slow = scenario("fixed, upload longer than PENDING_GRACE, then answer lost", Gateway { bucket: b, control: c, build: "fixed" }, true);
    println!("missed at t+41: old {old}, fixed {fixed}, fixed past the grace {slow}");
}
