//! The writer: one thread per open document that owns its file and its edit log.
//!
//! The UI thread never waits on the disk. It sends commands (the text after a burst of typing, a
//! request to save, to sync, to close) and gets results back as events. The thread runs commands
//! strictly in order, so the write-ahead order holds: a change is appended to the log, and the
//! log flushed, before any save that includes it, and the save record follows the atomic rename
//! (`Doc::save_unless_changed`). Taking in other devices' edits is the one place the thread waits
//! on the UI instead: it works the merge out, and records it only once the editor has applied it
//! to the text it last sent (`TakeIn`).
//!
//! This is the classic Unix arrangement for durable writes: a single writer owns the files, the
//! log is append-only and `fsync`ed in batches (group commit), the page is replaced by
//! write-to-temp + rename, and recovery on open is the normal path rather than a special case.
//! *When* to save (debounce, sync interval) is the caller's policy; this module is the mechanism.
//!
//! The editor's half of the channel is `Outbox`: what goes for a batch of the editor's changes
//! (the changes, or the whole text after a failure) and what the writer's events mean. Both halves
//! run, with their real threads and channels, under Shuttle's schedulers in
//! `tests/writer_shuttle.rs` (the thread primitives come from `crate::sync`); the protocol they
//! implement is `specs/writer.qnt`.
//!
//! A panic on the thread (a bug in what it runs: a merge, the log, a save) is caught there. The
//! document goes with it, so from then on every command is answered as failed: the page keeps
//! saying it isn't saved and holds on to its text, and `Writer::recorded` and `Writer::close` say
//! the history may lack it.

use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use jiff::Zoned;

use crate::doc::{Doc, Outside, Saving};
use crate::log::{Op, Src};
use crate::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use crate::sync::thread::{self, JoinHandle};
use crate::sync::{Condvar, Mutex};
use crate::time::now;

mod outbox;

pub use outbox::{Heard, Outbox};

enum Command {
    /// The body as it now reads, the source of the change, and when the change began.
    Update { body: String, src: Src, t0: Zoned },
    /// The editor's changes to the file, in order (`Doc::apply`), their source, and when they
    /// began.
    Apply { ops: Vec<Op>, src: Src, t0: Zoned },
    /// The editor's whole text (`Doc::replace`), after a batch that didn't fit.
    Replace { text: String, src: Src, t0: Zoned },
    /// Write the file if the log is ahead of it.
    Save,
    /// Force the log to stable storage.
    Sync,
    /// Reply once everything sent before has been carried out: whether the history holds every
    /// update (`Updates::recorded`).
    Barrier(Sender<std::io::Result<()>>),
    /// Work out other writers' edits (`Doc::incoming`), reply with how the body would change,
    /// and hold every later command until `decision` says whether the editor applied them.
    TakeIn {
        reply: Sender<std::io::Result<Arrival>>,
        decision: Arc<Decision>,
    },
}

/// Whether the editor applied a take-in's changes. Decided once, by whoever comes first: the
/// editor (`TakeIn::apply`, or dropping it) or the writer settling or stopping.
#[derive(Default)]
struct Decision {
    applied: Mutex<Option<bool>>,
    decided: Condvar,
}

impl Decision {
    /// Decides `applied` unless it's decided already. Whether it's decided that way.
    fn decide(&self, applied: bool) -> bool {
        let mut state = self.applied.lock();
        if state.is_none() {
            *state = Some(applied);
            self.decided.notify_all();
        }
        *state == Some(applied)
    }

    fn wait(&self) -> bool {
        let mut state = self.applied.lock();
        loop {
            match *state {
                Some(applied) => return applied,
                None => self.decided.wait(&mut state),
            }
        }
    }
}

/// What a take-in would bring (`TakeIn::try_arrival`).
#[derive(Debug, Default)]
pub struct Arrival {
    /// How the file would change; empty when there's nothing new.
    pub ops: Vec<Op>,
    /// Writing from other devices that couldn't be read and was left out of the merge
    /// (`History::problems`).
    pub problems: Vec<String>,
    /// The file changed outside pile, and this is that change (`Doc::incoming`): it's taken
    /// even when it changes nothing on the page, so the page is saved again.
    pub outside: Option<Outside>,
    /// How many updates the writer held when it worked this out (as `Event::Saved` counts
    /// them): `ops` fit the editor's text only when that's every update sent. Fewer: an update
    /// failed, the writer's text may lack it, and the editor's whole text is on its way (after
    /// `Event::Failed`), so the take-in is called off and asked for again.
    pub held: u64,
}

/// A take-in the writer has been asked for (`Writer::take_in`). Until it's applied or dropped the
/// writer carries out nothing sent after it; dropping it calls the take-in off.
pub struct TakeIn {
    reply: Receiver<std::io::Result<Arrival>>,
    decision: Arc<Decision>,
}

impl TakeIn {
    /// What would arrive, once the writer has worked it out: `None` until then.
    pub fn try_arrival(&self) -> Option<std::io::Result<Arrival>> {
        match self.reply.try_recv() {
            Ok(arrival) => Some(arrival),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(stopped())),
        }
    }

    /// `try_arrival`, waiting for it.
    pub fn arrival(&self) -> std::io::Result<Arrival> {
        self.reply.recv().map_err(|_| stopped())?
    }

    /// Tells the writer the editor applies the ops now, onto the text it last sent: the merge is
    /// recorded before anything sent afterwards. False when the take-in was already called off
    /// (the writer settled or stopped meanwhile): then the editor must apply nothing.
    pub fn apply(self) -> bool {
        self.decision.decide(true)
    }
}

impl Drop for TakeIn {
    fn drop(&mut self) {
        self.decision.decide(false);
    }
}

fn stopped() -> std::io::Error {
    std::io::Error::other("the writer has stopped")
}

/// What the writer reports back.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The file now holds the first `updates` updates sent to this writer. The caller compares
    /// with how many it has sent to know whether newer typing is still on its way.
    Saved { updates: u64, at: Zoned },
    /// The file changed outside pile, so a save wrote nothing over it: take it in
    /// (`Writer::take_in`), and the page is saved with it.
    ChangedOutside,
    /// Something failed; the writing is still in the log (or the editor) and the next save
    /// retries, unless the thread panicked: then every command fails (`Writer::spawn`).
    /// `updates`: how many updates had arrived when it failed, the failed one included, so the
    /// caller knows whether what it sent since comes after the failure (`Outbox::heard`).
    Failed { reason: String, updates: u64 },
}

pub struct Writer {
    commands: Sender<Command>,
    thread: Option<JoinHandle<std::io::Result<()>>>,
    /// The latest take-in asked for, to call off if it's still undecided when this writer
    /// settles or stops.
    take_in: Mutex<Option<Arc<Decision>>>,
}

impl Writer {
    /// Moves `doc` to its own thread. `events` is called on that thread for each result. A panic
    /// there is caught: it's reported as `Event::Failed`, and so is every command after it
    /// (`refuse`), since the document went with it.
    pub fn spawn(doc: Doc, mut events: impl FnMut(Event) + Send + 'static) -> Writer {
        let (commands, inbox) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("pile-writer".into())
            .spawn(move || {
                let mut updates = Updates::default();
                let ran = panic::catch_unwind(AssertUnwindSafe(|| {
                    run(doc, &inbox, &mut events, &mut updates)
                }));
                ran.unwrap_or_else(|panic| {
                    refuse(&panicked(&*panic), &inbox, &mut events, &mut updates)
                })
            })
            .expect("spawn the writer thread");
        Writer {
            commands,
            thread: Some(thread),
            take_in: Mutex::new(None),
        }
    }

    pub fn update(&self, body: String, src: Src, t0: Zoned) {
        let _ = self.commands.send(Command::Update { body, src, t0 });
    }

    /// Sends the editor's changes to the file since the last batch (`Doc::apply`): no whole
    /// text. A batch that fails is reported as `Event::Failed`, and from then on `Event::Saved`
    /// counts no batch until `replace` (or `update`) says again what the page holds.
    pub fn apply(&self, ops: Vec<Op>, src: Src, t0: Zoned) {
        let _ = self.commands.send(Command::Apply { ops, src, t0 });
    }

    /// Sends the editor's whole text (`Doc::replace`): what settles the page after a failed batch.
    pub fn replace(&self, text: String, src: Src, t0: Zoned) {
        let _ = self.commands.send(Command::Replace { text, src, t0 });
    }

    pub fn save(&self) {
        let _ = self.commands.send(Command::Save);
    }

    pub fn sync(&self) {
        let _ = self.commands.send(Command::Sync);
    }

    /// Blocks until every command sent so far has been carried out and its event delivered. A
    /// take-in still waiting for the editor is called off first: the caller is the editor, so
    /// waiting for it here would never end.
    pub fn settle(&self) {
        let _ = self.recorded();
    }

    /// `settle`, then whether the history holds every update sent: fails, with why, when one
    /// failed and no whole text recorded since made up for it, or when the writer has stopped.
    /// What the history lacks is then only in the editor.
    pub fn recorded(&self) -> std::io::Result<()> {
        self.call_off_take_in();
        let (done, wait) = mpsc::channel();
        self.commands
            .send(Command::Barrier(done))
            .map_err(|_| stopped())?;
        wait.recv().map_err(|_| stopped())?
    }

    /// Takes in what other writers wrote (`Doc::incoming`, `Doc::take`), after everything sent
    /// so far, without the caller waiting: the writer works out how the body would change
    /// (`TakeIn::try_arrival`), then carries out nothing more until the caller applies those
    /// changes to exactly the text it last sent (`TakeIn::apply`) or drops the `TakeIn`, which
    /// leaves the page as it was.
    pub fn take_in(&self) -> TakeIn {
        let (reply, ops) = mpsc::channel();
        let decision = Arc::new(Decision::default());
        if let Some(earlier) = self.take_in.lock().replace(decision.clone()) {
            earlier.decide(false);
        }
        // A stopped writer drops `reply`, which `try_arrival` reports.
        let _ = self.commands.send(Command::TakeIn {
            reply,
            decision: decision.clone(),
        });
        TakeIn {
            reply: ops,
            decision,
        }
    }

    fn call_off_take_in(&self) {
        if let Some(decision) = self.take_in.lock().take() {
            decision.decide(false);
        }
    }

    /// Saves, records the close, syncs, and waits for the thread to finish. Fails, with why, when
    /// the history may lack some of what was sent (`recorded`): the editor's text is then the
    /// only copy of it. A failed save with everything in the history loses nothing: opening the
    /// page again saves it.
    pub fn close(mut self) -> std::io::Result<()> {
        self.shut_down()
    }

    fn shut_down(&mut self) -> std::io::Result<()> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        self.call_off_take_in();
        // Dropping the sender ends the thread's loop once the queue is drained.
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.commands, closed));
        thread.join().unwrap_or_else(|_| Err(stopped()))
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Nobody is left to tell: a caller that needs to know closes it (`close`).
        let _ = self.shut_down();
    }
}

/// Carries out commands in order until the sender is dropped, then closes `doc`. Whether the
/// history holds every update sent (`Updates::recorded`).
fn run(
    mut doc: Doc,
    inbox: &Receiver<Command>,
    events: &mut dyn FnMut(Event),
    updates: &mut Updates,
) -> std::io::Result<()> {
    let failed = |error: std::io::Error, updates: &Updates| Event::Failed {
        reason: error.to_string(),
        updates: updates.received,
    };
    let report = |result: std::io::Result<()>, updates: &Updates, events: &mut dyn FnMut(Event)| {
        if let Err(error) = result {
            events(failed(error, updates));
        }
    };
    let saved = |result: std::io::Result<Saving>, updates: &Updates, at: Zoned| match result {
        Ok(Saving::ChangedOutside) => Event::ChangedOutside,
        Ok(Saving::Wrote | Saving::Nothing) => Event::Saved {
            updates: updates.held,
            at,
        },
        Err(error) => failed(error, updates),
    };
    for command in inbox {
        match command {
            Command::Update { body, src, t0 } => {
                updates.changed(&mut doc, events, true, |doc, at| {
                    doc.update(&body, src, &t0, at)
                })
            }
            Command::Apply { ops, src, t0 } => {
                updates.changed(&mut doc, events, false, |doc, at| {
                    doc.apply(ops, src, &t0, at)
                })
            }
            Command::Replace { text, src, t0 } => {
                updates.changed(&mut doc, events, true, |doc, at| {
                    doc.replace(&text, src, &t0, at)
                })
            }
            Command::Save => {
                let at = now();
                events(saved(doc.save_unless_changed(&at), updates, at));
            }
            Command::Sync => report(doc.sync(&now()), updates, events),
            Command::Barrier(done) => {
                let _ = done.send(updates.recorded());
            }
            Command::TakeIn { reply, decision } => match doc.incoming(&now()) {
                Ok(Some(incoming)) => {
                    let arrival = Arrival {
                        ops: incoming.ops().to_vec(),
                        problems: incoming.problems().to_vec(),
                        outside: incoming.outside().cloned(),
                        held: updates.held,
                    };
                    if reply.send(Ok(arrival)).is_ok() && decision.wait() {
                        let at = now();
                        events(saved(doc.take(incoming, &at), updates, at));
                    }
                }
                Ok(None) => {
                    let _ = reply.send(Ok(Arrival::default()));
                }
                Err(error) => {
                    let _ = reply.send(Err(error));
                }
            },
        }
    }
    report(doc.close(&now()), updates, events);
    updates.recorded()
}

/// After a panic in `run` (`Writer::spawn`): the document went with it, so nothing more is
/// recorded or saved. Says so (`why`), then answers every command as failed until the sender is
/// dropped, so the page keeps saying it isn't saved and holds on to its text.
fn refuse(
    why: &str,
    inbox: &Receiver<Command>,
    events: &mut dyn FnMut(Event),
    updates: &mut Updates,
) -> std::io::Result<()> {
    let failed = |updates: &Updates| Event::Failed {
        reason: why.to_owned(),
        updates: updates.received,
    };
    events(failed(updates));
    for command in inbox {
        match command {
            Command::Update { .. } | Command::Apply { .. } | Command::Replace { .. } => {
                updates.received += 1;
                events(failed(updates));
            }
            Command::Save | Command::Sync => events(failed(updates)),
            Command::Barrier(done) => {
                let _ = done.send(Err(std::io::Error::other(why.to_owned())));
            }
            // Dropping the reply says the writer has stopped (`TakeIn::try_arrival`).
            Command::TakeIn { .. } => {}
        }
    }
    Err(std::io::Error::other(why.to_owned()))
}

/// Why saving stopped after a panic, with what the panic said.
fn panicked(panic: &(dyn std::any::Any + Send)) -> String {
    let said = panic
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| panic.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message");
    format!("pile stopped saving this page after an internal error ({said})")
}

/// The updates (`update`s and `apply` batches) sent to this writer: how many arrived, and how many
/// of the first of them the page is known to hold, which is what `Event::Saved` reports.
#[derive(Default)]
struct Updates {
    received: u64,
    held: u64,
    /// A batch failed, and why: the page may lack it, and the batches after it were made on top
    /// of it. Only the whole body (`update`) says again what the page holds.
    failure: Option<std::io::Error>,
}

impl Updates {
    /// Carries out one update (`change`; `whole` for the whole body).
    fn changed(
        &mut self,
        doc: &mut Doc,
        events: &mut dyn FnMut(Event),
        whole: bool,
        change: impl FnOnce(&mut Doc, &Zoned) -> std::io::Result<()>,
    ) {
        let at = now();
        let created = !doc.has_file();
        self.received += 1;
        match change(doc, &at) {
            Ok(()) if whole || self.failure.is_none() => {
                self.held = self.received;
                self.failure = None;
            }
            Ok(()) => {}
            Err(error) => {
                events(Event::Failed {
                    reason: error.to_string(),
                    updates: self.received,
                });
                self.failure = Some(error);
            }
        }
        // Creating a page writes it at once; say so.
        if created && doc.has_file() && !doc.is_unsaved() {
            events(Event::Saved {
                updates: self.held,
                at,
            });
        }
    }

    /// Whether the history holds every update that arrived, as the page does: else why the last
    /// one that failed did.
    fn recorded(&self) -> std::io::Result<()> {
        match &self.failure {
            Some(error) => Err(std::io::Error::new(error.kind(), error.to_string())),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use parking_lot::Mutex;

    use super::*;
    use crate::disk::sim::Sim;
    use crate::page::Page;
    use crate::pile::PileDir;

    fn setup() -> (tempfile::TempDir, PileDir) {
        let dir = tempfile::tempdir().unwrap();
        let pile = PileDir::new(dir.path(), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        (dir, pile)
    }

    fn body_on_disk(pile: &PileDir, date: jiff::civil::Date) -> String {
        Page::parse(&std::fs::read_to_string(pile.day_page(date)).unwrap())
            .body()
            .to_owned()
    }

    /// A pile on the simulated disk (`disk::sim`), which a test can fill or have a step panic on.
    fn on_sim() -> (Sim, PileDir) {
        let sim = Sim::new();
        let pile = PileDir::new(sim.root().join("pile"), "01J9ZK3Q6V8M2T4N7R1B5C0D9E");
        pile.ensure().unwrap();
        (sim, pile)
    }

    #[test]
    fn commands_run_in_order_and_saves_report_how_many_updates_they_hold() {
        let (_dir, pile) = setup();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::spawn(doc, {
            let seen = seen.clone();
            move |event| seen.lock().push(event)
        });
        writer.update("one".into(), Src::Key, now());
        writer.update("one two".into(), Src::Key, now());
        writer.save();
        writer.settle();

        assert_eq!(body_on_disk(&pile, date), "one two");
        let seen = seen.lock();
        assert!(
            matches!(seen.first(), Some(Event::Saved { updates: 1, .. })),
            "creation is a save"
        );
        assert!(matches!(seen.last(), Some(Event::Saved { updates: 2, .. })));
    }

    #[test]
    fn closing_saves_what_was_only_in_the_log() {
        let (_dir, pile) = setup();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let writer = Writer::spawn(doc, |_| {});
        writer.update("first".into(), Src::Key, now());
        writer.update("first, then more".into(), Src::Key, now());
        writer.close().unwrap();
        assert_eq!(body_on_disk(&pile, date), "first, then more");
    }

    #[test]
    fn the_writer_says_when_the_history_lacks_what_was_sent() {
        let (sim, pile) = on_sim();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let writer = Writer::spawn(doc, |_| {});
        writer.update("kept".into(), Src::Key, now());
        assert!(writer.recorded().is_ok());

        // The disk is full: the next update isn't recorded, and the history lacks it.
        sim.fail_when(|_| Some(std::io::ErrorKind::StorageFull));
        writer.update("kept, and more".into(), Src::Key, now());
        let lacking = writer.recorded().unwrap_err();
        assert_eq!(lacking.kind(), std::io::ErrorKind::StorageFull);

        // Room again: the whole text, recorded, makes up for it.
        sim.stop_failing();
        writer.update("kept, and more".into(), Src::Key, now());
        assert!(writer.recorded().is_ok());

        // Full again as the page closes: the close says the history lacks the last of it.
        sim.fail_when(|_| Some(std::io::ErrorKind::StorageFull));
        writer.update("kept, and more, then lost".into(), Src::Key, now());
        let closed = writer.close().unwrap_err();
        assert_eq!(closed.kind(), std::io::ErrorKind::StorageFull);
    }

    #[test]
    fn a_panic_on_the_writers_thread_is_said_and_nothing_after_it_reads_as_saved() {
        let (sim, pile) = on_sim();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::spawn(doc, {
            let seen = seen.clone();
            move |event| seen.lock().push(event)
        });
        writer.update("kept".into(), Src::Key, now());
        writer.save();
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 1, .. })
        ));

        // A bug in what the thread runs: the next step it takes on the disk panics.
        sim.before(sim.steps(), |_| panic!("a bug in the writer"));
        writer.update("kept, and more".into(), Src::Key, now());
        let stopped = writer.recorded().unwrap_err();
        assert!(
            stopped.to_string().contains("a bug in the writer"),
            "{stopped}"
        );
        let heard = seen.lock().last().cloned();
        assert!(
            matches!(
                &heard,
                Some(Event::Failed { reason, updates: 2 }) if reason.contains("a bug in the writer")
            ),
            "the page hears it as a failed save: {heard:?}"
        );

        // Nothing sent from then on is saved, and every update and save says so.
        let before = seen.lock().len();
        writer.update("kept, and more, and more".into(), Src::Key, now());
        writer.save();
        writer.settle();
        let after = seen.lock()[before..].to_vec();
        assert!(
            matches!(
                after.as_slice(),
                [
                    Event::Failed { updates: 3, .. },
                    Event::Failed { updates: 3, .. }
                ]
            ),
            "{after:?}"
        );
        assert!(writer.take_in().arrival().is_err());
        assert!(
            writer.close().is_err(),
            "the close says the history may lack the typing"
        );
        // The file holds what was saved before the panic.
        let file = crate::disk::read(&pile.day_page(date)).unwrap();
        assert_eq!(
            Page::parse(std::str::from_utf8(&file).unwrap()).body(),
            "kept"
        );
    }

    #[test]
    fn a_failed_save_is_reported_and_the_next_one_retries() {
        let (dir, pile) = setup();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::spawn(doc, {
            let seen = seen.clone();
            move |event| seen.lock().push(event)
        });
        writer.update("kept".into(), Src::Key, now());
        writer.settle();
        // Make the folder unwritable: the next save can't create its temp file.
        let days = dir.path().join("days");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&days, std::fs::Permissions::from_mode(0o500)).unwrap();
        writer.update("kept, and more".into(), Src::Key, now());
        writer.save();
        writer.settle();
        assert!(matches!(seen.lock().last(), Some(Event::Failed { .. })));
        assert!(
            writer.recorded().is_ok(),
            "only the file couldn't be written: the history holds the typing"
        );

        std::fs::set_permissions(&days, std::fs::Permissions::from_mode(0o755)).unwrap();
        writer.save();
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 2, .. })
        ));
        assert_eq!(body_on_disk(&pile, date), "kept, and more");
    }

    #[test]
    fn applied_changes_land_as_updates_do_and_a_batch_that_does_not_fit_is_reported() {
        let (_dir, pile) = setup();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::spawn(doc, {
            let seen = seen.clone();
            move |event| seen.lock().push(event)
        });
        let front = Page::day(date).text().len();
        let at = |from: usize, to: usize, text: &str| Op::replace(from + front, to + front, text);
        writer.apply(vec![at(0, 0, "one")], Src::Key, now());
        writer.apply(vec![at(3, 3, " two"), at(0, 3, "One")], Src::Key, now());
        writer.apply(vec![at(99, 99, "x")], Src::Key, now());
        writer.save();
        writer.settle();

        assert_eq!(body_on_disk(&pile, date), "One two");
        {
            let seen = seen.lock();
            assert!(
                matches!(seen.first(), Some(Event::Saved { updates: 1, .. })),
                "creation is a save"
            );
            assert!(seen.iter().any(|e| matches!(e, Event::Failed { .. })));
            assert!(
                matches!(seen.last(), Some(Event::Saved { updates: 2, .. })),
                "the rejected third batch isn't saved: {seen:?}"
            );
        }

        // A batch made on top of the rejected one may fit the page, but what the page holds is
        // known again only from the whole text.
        writer.apply(vec![at(7, 7, "!")], Src::Key, now());
        writer.save();
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 2, .. })
        ));
        let text = format!("{}One two x!", Page::day(date).text());
        writer.replace(text, Src::Key, now());
        writer.save();
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 5, .. })
        ));
        assert_eq!(body_on_disk(&pile, date), "One two x!");
    }

    #[test]
    fn a_save_writes_nothing_over_a_change_made_outside_and_taking_it_in_saves_both() {
        let (_dir, pile) = setup();
        let date = "2026-10-08".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let writer = Writer::spawn(doc, {
            let seen = seen.clone();
            move |event| seen.lock().push(event)
        });
        writer.update("mine\n".into(), Src::Key, now());
        writer.settle();
        // Another app adds a line while pile has the page open; pile's typing goes on.
        let path = pile.day_page(date);
        let theirs = format!("{}theirs\n", std::fs::read_to_string(&path).unwrap());
        std::fs::write(&path, &theirs).unwrap();
        writer.update("mine\nmore\n".into(), Src::Key, now());
        writer.save();
        writer.settle();
        assert_eq!(seen.lock().last(), Some(&Event::ChangedOutside));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs);

        let take_in = writer.take_in();
        let arrival = take_in.arrival().unwrap();
        assert_eq!(arrival.outside, Some(Outside::Merged));
        assert!(take_in.apply());
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 2, .. })
        ));
        assert_eq!(body_on_disk(&pile, date), "mine\nmore\ntheirs\n");
    }
}
