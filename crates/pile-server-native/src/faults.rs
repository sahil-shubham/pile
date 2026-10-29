//! Faults a test can make happen inside the server, where they happen in the world: an answer
//! lost after the bucket took the write (the client hung up, the connection dropped), and a
//! doorbell held between its check and its socket opening.

use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};

use pile_server::{Bucket, Object, Page, Put, PutError};
use tokio::sync::oneshot;

#[derive(Clone, Default)]
pub struct Faults(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// The next write of a name starting with this is dropped once the bucket has it.
    lose: Option<String>,
    /// Writes being dropped: told when the bucket has them.
    landing: HashMap<String, oneshot::Sender<()>>,
    /// The next doorbell, held after its check.
    hold: Option<(std::sync::mpsc::Sender<()>, oneshot::Receiver<()>)>,
}

/// A doorbell held after its check: `checked` says when it got there; dropping this lets it on.
pub struct Held {
    pub checked: std::sync::mpsc::Receiver<()>,
    _release: oneshot::Sender<()>,
}

impl Faults {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next write of a name starting with `prefix` goes into the bucket, and then the
    /// request is dropped before anything else happens: no answer, nothing after the write.
    pub fn lose_answer(&self, prefix: &str) {
        self.state().lose = Some(prefix.to_owned());
    }

    /// The next doorbell opening waits after its check until the `Held` is dropped.
    pub fn hold_doorbell(&self) -> Held {
        let (checked_tx, checked) = std::sync::mpsc::channel();
        let (release, released) = oneshot::channel();
        self.state().hold = Some((checked_tx, released));
        Held { checked, _release: release }
    }

    /// If `name`'s write is the one to lose: told when the bucket has it.
    pub(crate) fn losing(&self, name: &str) -> Option<oneshot::Receiver<()>> {
        let mut state = self.state();
        if !state.lose.as_deref().is_some_and(|p| name.starts_with(p)) {
            return None;
        }
        state.lose = None;
        let (tx, rx) = oneshot::channel();
        state.landing.insert(name.to_owned(), tx);
        Some(rx)
    }

    /// Waits here if a test holds this doorbell.
    pub(crate) async fn doorbell_checked(&self) {
        let hold = self.state().hold.take();
        if let Some((checked, released)) = hold {
            let _ = checked.send(());
            let _ = released.await;
        }
    }
}

/// A bucket that tells `Faults` when a write it's to lose has landed, and then never answers.
pub struct Faulty<B> {
    inner: B,
    faults: Faults,
}

impl<B> Faulty<B> {
    pub fn new(inner: B, faults: Faults) -> Self {
        Faulty { inner, faults }
    }
}

impl<B: Bucket> Bucket for Faulty<B> {
    type Body = B::Body;

    fn kind(&self) -> &'static str {
        self.inner.kind()
    }

    async fn get(&self, name: &str) -> io::Result<Option<Object<B::Body>>> {
        self.inner.get(name).await
    }

    async fn put_new(&self, name: &str, body: B::Body, len: u64, sha256: [u8; 32]) -> Result<Put, PutError> {
        let put = self.inner.put_new(name, body, len, sha256).await;
        let landing = self.faults.state().landing.remove(name);
        if let Some(landed) = landing {
            let _ = landed.send(());
            // The request is dropped from here: it goes no further.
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
