//! pile's own server: the rules (`docs/research/sync-server.md` §1, §3, §4). It knows which
//! devices are the pile's, checks that every request is signed by one of them, and stands in
//! front of the bucket enforcing pile's names: nothing is overwritten, a device removes only
//! its own old manifests, the server's own notes (`s/`) are its alone. It runs one-time
//! invites and carries the sealed encryption key to a joining device. It rings a doorbell
//! when a device publishes. It never holds the encryption key and never opens anything.
//!
//! Written once against three small interfaces, which each build supplies:
//!
//! - `Bucket`: get, put-if-absent, list, delete; a folder or S3 natively, an R2 binding on
//!   Cloudflare;
//! - `Bell`: tells the open devices something changed; memory natively, a Durable Object's
//!   hibernating sockets on Cloudflare;
//! - `Control`: the device list and invites (`Registry`). Natively it's in the same process
//!   (`LocalControl`); on Cloudflare it's the same `LocalControl` inside the Durable Object,
//!   one per pile, which the Worker asks once per request (`control::Wire`).
//!
//! `Gateway` is the front: it reads a request, checks its signature, asks `Control`, applies
//! the name rules and does the bucket's part.

pub mod control;
pub mod gateway;
pub mod memory;
pub mod registry;

use std::io;

use pile_protocol::api::Event;
pub use pile_protocol::api::Listed;
use pile_protocol::device::DeviceId;

pub use control::{Control, LocalControl};
pub use gateway::Gateway;
pub use registry::Registry;

/// A request body, or an object's bytes, as the build streams them.
pub trait Body: Sized {
    fn from_bytes(bytes: Vec<u8>) -> Self;
    /// All of it; an error once it's past `limit` bytes.
    fn bytes(self, limit: usize) -> impl Future<Output = io::Result<Vec<u8>>>;
}

impl Body for Vec<u8> {
    fn from_bytes(bytes: Vec<u8>) -> Self {
        bytes
    }

    async fn bytes(self, limit: usize) -> io::Result<Vec<u8>> {
        if self.len() > limit {
            return Err(io::Error::other("too large"));
        }
        Ok(self)
    }
}

/// An object read from the bucket.
pub struct Object<B> {
    pub body: B,
    pub len: u64,
    /// What tells this object from another written in its place: the same as a listing says.
    pub etag: String,
}

/// What a write-once write did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Put {
    Written { etag: String },
    /// Something is there already; nothing was written.
    Taken,
}

#[derive(Debug)]
pub enum PutError {
    /// The bytes aren't `len` long, or their SHA-256 isn't the one signed.
    Mismatch,
    Io(io::Error),
}

impl From<io::Error> for PutError {
    fn from(e: io::Error) -> Self {
        PutError::Io(e)
    }
}

/// One page of names, sorted, each with its ETag and size as the bucket lists them; `next` is
/// where the next page starts after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub names: Vec<Listed>,
    pub next: Option<String>,
}

/// Where the bytes are. Every write is write-once: `put_new` writes only if the name is free,
/// atomically (a folder's `link`, S3's and R2's `If-None-Match: *`), with no read first.
pub trait Bucket {
    type Body: Body;

    /// `folder`, `s3`, `r2`: for `hello`.
    fn kind(&self) -> &'static str;
    fn get(&self, name: &str) -> impl Future<Output = io::Result<Option<Object<Self::Body>>>>;
    /// Writes `body`, which must be `len` bytes whose SHA-256 is `sha256` (R2 checks that itself,
    /// so a Worker spends no CPU on it), unless the name is taken.
    fn put_new(
        &self,
        name: &str,
        body: Self::Body,
        len: u64,
        sha256: [u8; 32],
    ) -> impl Future<Output = Result<Put, PutError>>;
    /// Names starting with `prefix`, after `after`, at most `limit`.
    fn list(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> impl Future<Output = io::Result<Page>>;
    /// Removes `name`; nothing there is fine.
    fn delete(&self, name: &str) -> impl Future<Output = io::Result<()>>;
    /// Whether `name` is there, without its bytes (R2's `head`); by default, a read.
    fn exists(&self, name: &str) -> impl Future<Output = io::Result<bool>> {
        async move { Ok(self.get(name).await?.is_some()) }
    }
}

impl<T: Bucket> Bucket for std::sync::Arc<T> {
    type Body = T::Body;

    fn kind(&self) -> &'static str {
        (**self).kind()
    }
    fn get(&self, name: &str) -> impl Future<Output = io::Result<Option<Object<Self::Body>>>> {
        (**self).get(name)
    }
    fn put_new(
        &self,
        name: &str,
        body: Self::Body,
        len: u64,
        sha256: [u8; 32],
    ) -> impl Future<Output = Result<Put, PutError>> {
        (**self).put_new(name, body, len, sha256)
    }
    fn list(
        &self,
        prefix: &str,
        after: Option<&str>,
        limit: usize,
    ) -> impl Future<Output = io::Result<Page>> {
        (**self).list(prefix, after, limit)
    }
    fn delete(&self, name: &str) -> impl Future<Output = io::Result<()>> {
        (**self).delete(name)
    }
    fn exists(&self, name: &str) -> impl Future<Output = io::Result<bool>> {
        (**self).exists(name)
    }
}

/// The most bytes one of the server's notes (`s/`) may be.
pub const MAX_NOTE: usize = 16 << 10;

/// Writes a small note once: `true` if this wrote it.
pub async fn put_note<B: Bucket>(bucket: &B, name: &str, bytes: Vec<u8>) -> io::Result<bool> {
    let len = bytes.len() as u64;
    let sha256 = pile_protocol::sha256(&bytes);
    match bucket.put_new(name, B::Body::from_bytes(bytes), len, sha256).await {
        Ok(Put::Written { .. }) => Ok(true),
        Ok(Put::Taken) => Ok(false),
        Err(PutError::Io(e)) => Err(e),
        Err(PutError::Mismatch) => Err(io::Error::other(format!("{name}: the bucket miscounted a note"))),
    }
}

/// A small note's bytes.
pub async fn get_note<B: Bucket>(bucket: &B, name: &str) -> io::Result<Option<Vec<u8>>> {
    match bucket.get(name).await? {
        Some(object) => Ok(Some(object.body.bytes(MAX_NOTE).await?)),
        None => Ok(None),
    }
}

/// Every name under `prefix`, all pages.
pub async fn list_all<B: Bucket>(bucket: &B, prefix: &str) -> io::Result<Vec<String>> {
    Ok(list_tagged(bucket, prefix).await?.into_iter().map(|(name, _)| name).collect())
}

/// Every name under `prefix` with its ETag, all pages.
pub async fn list_tagged<B: Bucket>(bucket: &B, prefix: &str) -> io::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let page = bucket.list(prefix, after.as_deref(), 1000).await?;
        out.extend(page.names.into_iter().map(|l| (l.name, l.etag)));
        match page.next {
            Some(next) => after = Some(next),
            None => return Ok(out),
        }
    }
}

/// The doorbell: tells every open device but `except` what happened.
pub trait Bell {
    fn ring(&self, event: &Event, except: Option<DeviceId>);
    /// Hangs up on a removed device.
    fn hang_up(&self, device: DeviceId);
}

/// A doorbell nobody listens to.
pub struct Silent;

impl Bell for Silent {
    fn ring(&self, _: &Event, _: Option<DeviceId>) {}
    fn hang_up(&self, _: DeviceId) {}
}

/// A request as the gateway takes it. Header names are matched without regard to case.
pub struct Request<B> {
    pub method: String,
    /// The path and query, as sent.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: B,
}

/// A request without its body: what's looked at while the body waits (a streamed body needn't
/// be shareable between threads, so nothing borrows it across a wait).
pub struct Head {
    pub method: String,
    pub target: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

impl<B> Request<B> {
    pub fn split(self) -> (Head, B) {
        let Request { method, target, headers, body } = self;
        (Head { method, target, headers }, body)
    }
}

/// An answer: a status, headers, and a body (empty for none).
pub struct Response<B> {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<B>,
}
