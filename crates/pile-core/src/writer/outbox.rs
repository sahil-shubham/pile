//! The editor's half of the channel to a `Writer`: which of the editor's changes are this
//! document's, what goes to the writer for a batch of them, and what the writer's events mean for
//! what's sent next. The UI (`pile`'s `Pad`) holds one per open document and decides *when*
//! (batching, the save and sync timers); this decides *what*, so the guarantees rest on code that
//! runs under Shuttle's schedulers with the real writer (`tests/writer_shuttle.rs`) and that
//! `specs/writer.qnt` models.
//!
//! The rule it keeps (G1): once typing stops and the pad keeps flushing and listening, the writer
//! ends up holding exactly the editor's text, and on closing the file does. A batch is the
//! editor's changes since the last one, made on top of the text the writer was last sent; when an
//! update fails, the writer may lack it, and every batch after it was made on top of it, so the
//! whole text goes at once and then instead of each batch, until a save says the writer holds
//! everything sent. A whole text that fails too is sent again.

use jiff::Zoned;

use super::{Event, Writer};
use crate::log::{Op, Src};

pub struct Outbox {
    /// Updates (batches and whole texts) sent to the writer.
    sent: u64,
    /// How many of them the last save request covered.
    save_requested: u64,
    /// Sent since the last sync or save request: the log may be unflushed.
    unsynced: bool,
    /// An update failed and no save has said since that the writer holds everything sent: each
    /// batch goes as the whole text (`Writer::replace`).
    resend: bool,
    /// The update the whole text last went as (0: never).
    whole_sent: u64,
    /// The editor's version as of the last change taken in.
    seen: u64,
    /// The text's length as of the last change taken in: a change made to a text of any other
    /// length is from a document since replaced.
    taken_len: usize,
}

/// What a writer's event means to the editor (`Outbox::heard`).
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// The file was saved. `all_held`: it holds every update sent, so the editor's text as of the
    /// last send is on disk. `requested`: the save covers the last one asked for.
    Saved { all_held: bool, requested: bool },
    /// The file changed outside pile: take it in (`Writer::take_in`).
    ChangedOutside,
    /// Something failed; the whole text has gone again if it had to and a writer was given.
    Failed(String),
}

impl Outbox {
    /// For a document whose text, as the editor holds it, is `len` bytes long, and a writer
    /// nothing has been sent to yet.
    pub fn new(len: usize) -> Outbox {
        Outbox {
            sent: 0,
            save_requested: 0,
            unsynced: false,
            resend: false,
            whole_sent: 0,
            seen: 0,
            taken_len: len,
        }
    }

    /// A change the editor made at `version`, to a text `from_len` long that it leaves `to_len`
    /// long: whether it's to this document. Changes arrive in order; one made to a text of
    /// another length is from a document since replaced, and is dropped. Versions may skip: the
    /// editor's numbering isn't this channel's.
    pub fn take(&mut self, from_len: usize, to_len: usize, version: u64) -> bool {
        if from_len != self.taken_len {
            return false;
        }
        self.taken_len = to_len;
        self.seen = version;
        true
    }

    /// The editor's version as of the last change taken in.
    pub fn seen(&self) -> u64 {
        self.seen
    }

    /// How many updates have been sent.
    pub fn sent(&self) -> u64 {
        self.sent
    }

    /// Whether anything was sent since the last save request.
    pub fn unsaved(&self) -> bool {
        self.sent > self.save_requested
    }

    /// Whether anything was sent since the last sync or save request.
    pub fn unsynced(&self) -> bool {
        self.unsynced
    }

    /// Sends a batch: its changes (`ops`, made only if they go), or the editor's whole text
    /// (`text`, likewise) after a failure. Whether anything went: a batch that changes nothing
    /// doesn't.
    pub fn send(
        &mut self,
        writer: &Writer,
        src: Src,
        t0: Zoned,
        ops: impl FnOnce() -> Vec<Op>,
        text: impl FnOnce() -> String,
    ) -> bool {
        if self.resend {
            self.send_text(writer, text(), src, t0);
            return true;
        }
        let ops = ops();
        if ops.iter().all(Op::is_empty) {
            return false;
        }
        writer.apply(ops, src, t0);
        self.sent += 1;
        self.unsynced = true;
        true
    }

    /// Asks the writer to save (which flushes the log too).
    pub fn save(&mut self, writer: &Writer) {
        writer.save();
        self.save_requested = self.sent;
        self.unsynced = false;
    }

    /// Asks the writer to flush the log, if there is one.
    pub fn sync(&mut self, writer: Option<&Writer>) {
        if let Some(writer) = writer {
            writer.sync();
        }
        self.unsynced = false;
    }

    /// Takes one of the writer's events. The caller sends its batch first (`send`), so the whole
    /// text sent here holds every change: a batch held back would go afterwards as changes to a
    /// text the writer already has. After a failure the editor's whole text (`text`) goes at
    /// once to `writer`, if there is one, unless a whole text sent after the failure is on its
    /// way; and then with every batch until a save says the writer holds all of it.
    pub fn heard(
        &mut self,
        writer: Option<&Writer>,
        event: Event,
        text: impl FnOnce() -> String,
    ) -> Heard {
        match event {
            Event::Saved { updates, .. } => {
                let all_held = updates == self.sent;
                // The writer has the editor's text again.
                if all_held {
                    self.resend = false;
                }
                Heard::Saved {
                    all_held,
                    requested: updates >= self.save_requested,
                }
            }
            Event::ChangedOutside => Heard::ChangedOutside,
            Event::Failed { reason, updates } => {
                self.resend = true;
                // The failure came after the last whole text was carried out (or was it).
                if updates >= self.whole_sent
                    && let Some(writer) = writer
                {
                    self.send_text(writer, text(), Src::Key, crate::time::now());
                }
                Heard::Failed(reason)
            }
        }
    }

    /// Before the writer closes (it saves what the page holds, records the close and syncs): the
    /// editor's whole text (`text`), so the page holds it even when a failure is still on its way
    /// back. The writer records only what the page lacks of it, usually nothing. The caller sends
    /// its batch first, so the changes keep their source.
    pub fn close(&mut self, writer: &Writer, text: impl FnOnce() -> String) {
        self.send_text(writer, text(), Src::Key, crate::time::now());
    }

    fn send_text(&mut self, writer: &Writer, text: String, src: Src, t0: Zoned) {
        writer.replace(text, src, t0);
        self.sent += 1;
        self.whole_sent = self.sent;
        self.unsynced = true;
    }
}
