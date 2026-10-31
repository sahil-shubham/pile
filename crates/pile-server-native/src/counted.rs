//! What reached the server and what it asked of the bucket: the request budget's measure.
//! On Cloudflare, each request is a Worker request (and one Durable Object request for its
//! check); a bucket write or listing is an R2 Class A operation, a read Class B, a removal
//! free (https://developers.cloudflare.com/r2/pricing/).

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use pile_server::gateway::Route;
use pile_server::{Bucket, Object, Page, Put, PutError};

#[derive(Default)]
pub struct Counts {
    requests: AtomicU64,
    hello: AtomicU64,
    gets: AtomicU64,
    puts: AtomicU64,
    deletes: AtomicU64,
    lists: AtomicU64,
    unchanged: AtomicU64,
    control: AtomicU64,
    sockets: AtomicU64,
    delivered: AtomicU64,
    bucket_gets: AtomicU64,
    bucket_puts: AtomicU64,
    bucket_lists: AtomicU64,
    bucket_deletes: AtomicU64,
}

/// `Counts` at one moment; two subtract.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Every HTTP request, the doorbell's socket openings included.
    pub requests: u64,
    pub hello: u64,
    pub gets: u64,
    pub puts: u64,
    pub deletes: u64,
    pub lists: u64,
    /// Listings answered 304, with no bucket operation.
    pub unchanged: u64,
    /// Invites, joins, the device list, removals.
    pub control: u64,
    /// Doorbell sockets opened.
    pub sockets: u64,
    /// Doorbell messages sent to devices.
    pub delivered: u64,
    pub bucket_gets: u64,
    pub bucket_puts: u64,
    pub bucket_lists: u64,
    pub bucket_deletes: u64,
}

impl Tally {
    /// R2 Class A: writes and listings.
    pub fn class_a(&self) -> u64 {
        self.bucket_puts + self.bucket_lists
    }

    /// R2 Class B: reads.
    pub fn class_b(&self) -> u64 {
        self.bucket_gets
    }
}

impl std::ops::Sub for Tally {
    type Output = Tally;
    fn sub(self, o: Tally) -> Tally {
        Tally {
            requests: self.requests - o.requests,
            hello: self.hello - o.hello,
            gets: self.gets - o.gets,
            puts: self.puts - o.puts,
            deletes: self.deletes - o.deletes,
            lists: self.lists - o.lists,
            unchanged: self.unchanged - o.unchanged,
            control: self.control - o.control,
            sockets: self.sockets - o.sockets,
            delivered: self.delivered - o.delivered,
            bucket_gets: self.bucket_gets - o.bucket_gets,
            bucket_puts: self.bucket_puts - o.bucket_puts,
            bucket_lists: self.bucket_lists - o.bucket_lists,
            bucket_deletes: self.bucket_deletes - o.bucket_deletes,
        }
    }
}

fn bump(n: &AtomicU64) {
    n.fetch_add(1, Ordering::Relaxed);
}

impl Counts {
    pub(crate) fn request(&self, route: Option<&Route>) {
        bump(&self.requests);
        match route {
            Some(Route::Hello) => bump(&self.hello),
            Some(Route::Get(_) | Route::Public { .. } | Route::PublicDir(_)) => bump(&self.gets),
            Some(Route::Put(_)) => bump(&self.puts),
            Some(Route::Delete(_) | Route::Unshare(_)) => bump(&self.deletes),
            Some(Route::List { .. }) => bump(&self.lists),
            Some(Route::Control(_)) => bump(&self.control),
            Some(Route::Events) => bump(&self.sockets),
            None => {}
        }
    }

    pub(crate) fn unchanged(&self) {
        bump(&self.unchanged);
    }

    pub(crate) fn delivered(&self) {
        bump(&self.delivered);
    }

    pub fn tally(&self) -> Tally {
        let n = |a: &AtomicU64| a.load(Ordering::Relaxed);
        Tally {
            requests: n(&self.requests),
            hello: n(&self.hello),
            gets: n(&self.gets),
            puts: n(&self.puts),
            deletes: n(&self.deletes),
            lists: n(&self.lists),
            unchanged: n(&self.unchanged),
            control: n(&self.control),
            sockets: n(&self.sockets),
            delivered: n(&self.delivered),
            bucket_gets: n(&self.bucket_gets),
            bucket_puts: n(&self.bucket_puts),
            bucket_lists: n(&self.bucket_lists),
            bucket_deletes: n(&self.bucket_deletes),
        }
    }
}

/// A bucket whose every operation is counted.
pub struct Counted<B> {
    inner: B,
    counts: Arc<Counts>,
}

impl<B> Counted<B> {
    pub fn new(inner: B, counts: Arc<Counts>) -> Self {
        Counted { inner, counts }
    }
}

impl<B: Bucket> Bucket for Counted<B> {
    type Body = B::Body;

    fn kind(&self) -> &'static str {
        self.inner.kind()
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<B::Body>>> {
        bump(&self.counts.bucket_gets);
        self.inner.get(name).await
    }

    async fn put_new(&self, name: &str, body: B::Body, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        bump(&self.counts.bucket_puts);
        self.inner.put_new(name, body, len, sha256).await
    }

    async fn list(&self, prefix: &str, after: Option<&str>, limit: usize) -> io::Result<Page> {
        bump(&self.counts.bucket_lists);
        self.inner.list(prefix, after, limit).await
    }

    async fn delete(&self, name: &str) -> io::Result<()> {
        bump(&self.counts.bucket_deletes);
        self.inner.delete(name).await
    }
}
