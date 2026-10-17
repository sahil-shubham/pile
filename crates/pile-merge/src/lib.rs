//! Merging the edits several writers made to one text without coordinating: your Mac, your
//! iPhone, another app, later a guest. Each writer edits its own copy, offline if need be; when
//! edits meet, every copy that has the same edits holds the same text, whatever order they arrived
//! in. `docs/PLAN-sync.md` is the plan; this crate is its engine and the engine's referee.
//!
//! An [`Edit`] is one change a writer made, with the version it was typed on: the edits it came
//! after ([`Edit::parents`]). Positions are UTF-8 byte offsets into the text at that version, as in
//! pile's edit log. Where two writers inserted at exactly the same spot without seeing each other,
//! the earlier edit ([`Edit::time`]) comes first, then the writer, then its sequence number: every
//! copy decides the same way, and two passages appended to one day page read in the order they
//! were written. Time never orders anything else; the parents do.
//!
//! [`reference`] is the slow, plain version the engine is checked against.

pub mod reference;

use std::fmt;

/// Who wrote an edit: one per device for now, opaque to the merge. Non-empty, no control
/// characters (they would sort before every name, and the oracle's harness relies on that).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Writer(pub Box<str>);

impl Writer {
    pub fn new(name: &str) -> Self {
        Writer(name.into())
    }

    fn is_valid(&self) -> bool {
        !self.0.is_empty() && !self.0.chars().any(char::is_control)
    }
}

impl fmt::Display for Writer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An edit's identity: its writer and the writer's count of edits before it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EditId {
    pub writer: Writer,
    pub seq: u32,
}

impl EditId {
    pub fn new(writer: &Writer, seq: u32) -> Self {
        EditId {
            writer: writer.clone(),
            seq,
        }
    }
}

impl fmt::Display for EditId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.writer, self.seq)
    }
}

/// What an edit changed, in UTF-8 byte offsets into the text at its parents' version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Insert { at: usize, text: String },
    Delete { at: usize, len: usize },
}

impl Op {
    /// Applies the op to the text it was made against.
    pub fn apply(&self, text: &mut String) {
        match self {
            Op::Insert { at, text: inserted } => text.insert_str(*at, inserted),
            Op::Delete { at, len } => {
                text.replace_range(*at..*at + *len, "");
            }
        }
    }
}

/// One writer's change and the version it was typed on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub id: EditId,
    /// The latest edits the writer had when it made this one (no parent an ancestor of another);
    /// empty at the document's start. A writer's own previous edit is always among them or their
    /// ancestors.
    pub parents: Vec<EditId>,
    /// When it was made, in milliseconds since the Unix epoch, as the writer's clock read. Only
    /// breaks ties between inserts at exactly the same spot.
    pub time: u64,
    pub op: Op,
}

impl Edit {
    /// The order of two inserts at exactly the same spot: earlier first, then writer, then seq.
    pub fn order_key(&self) -> (u64, &Writer, u32) {
        (self.time, &self.id.writer, self.id.seq)
    }
}

/// Why an edit wasn't taken. Nothing changes when an edit is rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rejected {
    /// The writer's name is empty or has control characters.
    BadWriter(Writer),
    /// The same id arrived before with different content.
    Conflicting(EditId),
    /// Not the writer's next edit (its earlier ones are missing, or the seq was reused).
    OutOfOrder { id: EditId, expected: u32 },
    /// A parent that hasn't arrived.
    UnknownParent(EditId),
    /// A parent listed twice, or one that's an ancestor of another parent.
    RedundantParent(EditId),
    /// The writer's own previous edit isn't in the version this edit was typed on.
    OwnEditNotSeen(EditId),
    /// An insert of nothing or a delete of nothing.
    Empty(EditId),
    /// A position past the end of the text at the parents' version.
    OutOfRange(EditId),
    /// A position inside a UTF-8 character.
    NotCharBoundary(EditId),
}

impl fmt::Display for Rejected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejected::BadWriter(w) => {
                write!(f, "writer name {w:?} is empty or has control characters")
            }
            Rejected::Conflicting(id) => write!(f, "{id} arrived before with different content"),
            Rejected::OutOfOrder { id, expected } => write!(f, "{id} isn't next ({expected} is)"),
            Rejected::UnknownParent(id) => write!(f, "parent {id} hasn't arrived"),
            Rejected::RedundantParent(id) => {
                write!(f, "parent {id} is listed twice or already implied")
            }
            Rejected::OwnEditNotSeen(id) => {
                write!(f, "{id} doesn't follow its writer's previous edit")
            }
            Rejected::Empty(id) => write!(f, "{id} changes nothing"),
            Rejected::OutOfRange(id) => write!(f, "{id} is past the end of the text"),
            Rejected::NotCharBoundary(id) => write!(f, "{id} is inside a character"),
        }
    }
}

impl std::error::Error for Rejected {}
