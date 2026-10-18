//! The writer: one thread per open document that owns its file and its edit log.
//!
//! The UI thread never waits on the disk. It sends commands (the text after a burst of typing, a
//! request to save, to sync, to close) and gets results back as events. The thread runs commands
//! strictly in order, so the write-ahead order holds: a change is appended to the log before any
//! save that includes it, and the save record follows the atomic rename.
//!
//! This is the classic Unix arrangement for durable writes: a single writer owns the files, the
//! log is append-only and `fsync`ed in batches (group commit), the page is replaced by
//! write-to-temp + rename, and recovery on open is the normal path rather than a special case.
//! *When* to save (debounce, sync interval) is the caller's policy; this module is the mechanism.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use jiff::Zoned;

use crate::doc::Doc;
use crate::log::{Op, Src};
use crate::time::now;

enum Command {
    /// The body as it now reads, the source of the change, and when the change began.
    Update { body: String, src: Src, t0: Zoned },
    /// Write the file if the log is ahead of it.
    Save,
    /// Force the log to stable storage.
    Sync,
    /// Reply once everything sent before has been carried out.
    Barrier(Sender<()>),
    /// Take in other writers' edits (`Doc::take_in`) and reply with how the body changed.
    TakeIn(Sender<std::io::Result<Vec<Op>>>),
}

/// What the writer reports back.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The file now holds the first `updates` updates sent to this writer. The caller compares
    /// with how many it has sent to know whether newer typing is still on its way.
    Saved { updates: u64, at: Zoned },
    /// Something failed; the writing is still in the log (or the editor) and the next save retries.
    Failed(String),
}

pub struct Writer {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Writer {
    /// Moves `doc` to its own thread. `events` is called on that thread for each result.
    pub fn spawn(doc: Doc, events: impl FnMut(Event) + Send + 'static) -> Writer {
        let (commands, inbox) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("pile-writer".into())
            .spawn(move || run(doc, inbox, events))
            .expect("spawn the writer thread");
        Writer {
            commands,
            thread: Some(thread),
        }
    }

    pub fn update(&self, body: String, src: Src, t0: Zoned) {
        let _ = self.commands.send(Command::Update { body, src, t0 });
    }

    pub fn save(&self) {
        let _ = self.commands.send(Command::Save);
    }

    pub fn sync(&self) {
        let _ = self.commands.send(Command::Sync);
    }

    /// Blocks until every command sent so far has been carried out and its event delivered.
    pub fn settle(&self) {
        let (done, wait) = mpsc::channel();
        if self.commands.send(Command::Barrier(done)).is_ok() {
            let _ = wait.recv();
        }
    }

    /// Takes in what other writers wrote (`Doc::take_in`), after everything sent so far, and
    /// returns how the body changed. Blocks until it's done: the caller sends no typing
    /// meanwhile, so the changes apply to exactly the body it last sent.
    pub fn take_in(&self) -> std::io::Result<Vec<Op>> {
        let (reply, wait) = mpsc::channel();
        self.commands
            .send(Command::TakeIn(reply))
            .map_err(|_| std::io::Error::other("the writer has stopped"))?;
        wait.recv()
            .map_err(|_| std::io::Error::other("the writer has stopped"))?
    }

    /// Saves, records the close, syncs, and waits for the thread to finish.
    pub fn close(mut self) {
        self.shut_down();
    }

    fn shut_down(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        // Dropping the sender ends the thread's loop once the queue is drained.
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.commands, closed));
        let _ = thread.join();
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shut_down();
    }
}

fn run(mut doc: Doc, inbox: Receiver<Command>, mut events: impl FnMut(Event)) {
    let report = |result: std::io::Result<()>, events: &mut dyn FnMut(Event)| {
        if let Err(error) = result {
            events(Event::Failed(error.to_string()));
        }
    };
    let mut updates = 0u64;
    for command in &inbox {
        match command {
            Command::Update { body, src, t0 } => {
                let at = now();
                let created = !doc.has_file();
                updates += 1;
                report(doc.update(&body, src, &t0, &at), &mut events);
                // Creating a page writes it at once; say so.
                if created && doc.has_file() && !doc.is_unsaved() {
                    events(Event::Saved { updates, at });
                }
            }
            Command::Save => {
                let at = now();
                match doc.save(&at) {
                    Ok(_) => events(Event::Saved { updates, at }),
                    Err(error) => events(Event::Failed(error.to_string())),
                }
            }
            Command::Sync => report(doc.sync(), &mut events),
            Command::Barrier(done) => {
                let _ = done.send(());
            }
            Command::TakeIn(reply) => {
                let at = now();
                let taken = doc.take_in(&at);
                if matches!(&taken, Ok(ops) if !ops.is_empty()) {
                    events(Event::Saved { updates, at });
                }
                let _ = reply.send(taken);
            }
        }
    }
    report(doc.close(&now()), &mut events);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use parking_lot::Mutex;

    use super::*;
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
        writer.close();
        assert_eq!(body_on_disk(&pile, date), "first, then more");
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
        assert!(matches!(seen.lock().last(), Some(Event::Failed(_))));

        std::fs::set_permissions(&days, std::fs::Permissions::from_mode(0o755)).unwrap();
        writer.save();
        writer.settle();
        assert!(matches!(
            seen.lock().last(),
            Some(Event::Saved { updates: 2, .. })
        ));
        assert_eq!(body_on_disk(&pile, date), "kept, and more");
    }
}
