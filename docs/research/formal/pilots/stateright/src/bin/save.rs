//! Benchmark 2: saving a page under power loss, and another app writing between pile's steps.
//!
//! The save as pile does it (crates/pile-core/src/doc.rs:603-637, save.rs:120-171): the edit's
//! record appended to the log (`catch_up`, doc.rs:606), the log flushed (doc.rs:610,
//! `F_FULLFSYNC`, save.rs:26-36), the text written to a temp file and flushed, swapped over the
//! page (`renamex_np(RENAME_SWAP)`, save.rs:238), the folder flushed (save.rs:169, checked at
//! doc.rs:628), then acknowledged.
//!
//! Power loss, as `docs/PLAN-guarantees.md` states it: an unflushed write is lost, partly kept
//! or kept; a rename is atomic but, until the folder is flushed, may or may not survive;
//! the log's unflushed tail may be torn (`scan` cuts it, log.rs:429-474). Recovery
//! (doc.rs:311-389): the log's latest text wins over the file (`Recovery::Unsaved` saves it again).
//!
//! Run: cargo run --release --bin save

use pile_stateright_pilot::{check, only};
use stateright::{Model, Property};

// ---------------------------------------------------------------- power loss

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Step {
    LogAppend,
    LogFlush,
    WriteTemp,
    FlushTemp,
    Rename,
    FlushDir,
    Ack,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Text {
    Old,
    New,
    /// Some of the new text's bytes, not all: a mix.
    Partial,
    Empty,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
struct Recovered {
    page: Text,
    log_has_new: bool,
    /// What pile shows after opening the page.
    text: Text,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Disk {
    pc: usize,
    log_written: bool,
    log_flushed: bool,
    temp_written: bool,
    temp_flushed: bool,
    renamed: bool,
    dir_flushed: bool,
    acked: bool,
    after: Option<Recovered>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Lost,
    /// Part of it: a torn log record (cut by `scan`), or some of a file's bytes.
    Part,
    Kept,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Do(Step),
    /// The power goes: what happens to the log's unflushed record, the temp file's unflushed
    /// bytes, and an unflushed rename.
    PowerLoss { log: Fate, temp: Fate, rename_kept: bool },
}

#[derive(Clone)]
struct PowerLoss {
    program: Vec<Step>,
    /// The folder's flush makes the rename durable. Off: it reaches only the drive's cache
    /// (plain `fsync` on macOS, as save.rs:169 does).
    dir_flush_durable: bool,
}

const FATES: [Fate; 3] = [Fate::Lost, Fate::Part, Fate::Kept];

impl Model for PowerLoss {
    type State = Disk;
    type Action = Act;

    fn init_states(&self) -> Vec<Disk> {
        vec![Disk {
            pc: 0,
            log_written: false,
            log_flushed: false,
            temp_written: false,
            temp_flushed: false,
            renamed: false,
            dir_flushed: false,
            acked: false,
            after: None,
        }]
    }

    fn actions(&self, s: &Disk, out: &mut Vec<Act>) {
        if s.after.is_some() {
            return;
        }
        if let Some(step) = self.program.get(s.pc) {
            out.push(Act::Do(*step));
        }
        let log_fates: &[Fate] = if s.log_written && !s.log_flushed { &FATES } else { &[Fate::Kept] };
        let temp_fates: &[Fate] = if s.temp_written && !s.temp_flushed { &FATES } else { &[Fate::Kept] };
        let rename_unsure = s.renamed && !(s.dir_flushed && self.dir_flush_durable);
        for &log in log_fates {
            for &temp in temp_fates {
                for rename_kept in if rename_unsure { vec![false, true] } else { vec![s.renamed] } {
                    out.push(Act::PowerLoss { log, temp, rename_kept });
                }
            }
        }
    }

    fn next_state(&self, s: &Disk, a: Act) -> Option<Disk> {
        let mut n = s.clone();
        match a {
            Act::Do(step) => {
                n.pc += 1;
                match step {
                    Step::LogAppend => n.log_written = true,
                    Step::LogFlush => n.log_flushed = n.log_written,
                    Step::WriteTemp => n.temp_written = true,
                    Step::FlushTemp => n.temp_flushed = n.temp_written,
                    Step::Rename => n.renamed = true,
                    Step::FlushDir => n.dir_flushed = true,
                    Step::Ack => n.acked = true,
                }
            }
            Act::PowerLoss { log, temp, rename_kept } => {
                let log_has_new = s.log_written && (s.log_flushed || log == Fate::Kept);
                let temp_text = match (s.temp_written, s.temp_flushed, temp) {
                    (false, _, _) => Text::Empty,
                    (true, true, _) | (true, false, Fate::Kept) => Text::New,
                    (true, false, Fate::Part) => Text::Partial,
                    (true, false, Fate::Lost) => Text::Empty,
                };
                let page = if rename_kept { temp_text } else { Text::Old };
                let text = if log_has_new { Text::New } else { page };
                n.after = Some(Recovered { page, log_has_new, text });
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("G1: an acknowledged save survives a power loss", |_, s: &Disk| {
                !(s.acked && s.after.is_some_and(|r| r.text != Text::New))
            }),
            Property::always("the page holds the old or the new text, never a mix", |_, s: &Disk| {
                s.after.is_none_or(|r| matches!(r.page, Text::Old | Text::New))
            }),
            Property::always("G2: the page never holds text the log can't give back", |_, s: &Disk| {
                s.after.is_none_or(|r| r.page != Text::New || r.log_has_new)
            }),
            Property::always("the .md file of an acknowledged save is current", |_, s: &Disk| {
                !(s.acked && s.after.is_some_and(|r| r.page != Text::New))
            }),
            Property::sometimes("the power goes after the acknowledgement", |_, s: &Disk| s.acked && s.after.is_some()),
        ])
    }
}

// ---------------------------------------------------------------- another app

/// What a file holds.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Body {
    Old,
    Pile,
    Theirs,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Pc {
    TempWritten,
    /// Swapped (Apple), or checked (elsewhere).
    Middle,
    Done,
}

/// Files by identity (inode): 0 the page's file, 1 pile's temp file, 2 the other app's new file.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Files {
    pc: Pc,
    body: [Body; 3],
    /// Still has a name (the page's or the temp's).
    linked: [bool; 3],
    page: usize,
    temp: Option<usize>,
    /// What the check before a plain rename saw.
    checked_ok: Option<bool>,
    /// Their text reached pile's log as an outside edit (`take`, doc.rs:842-880).
    taken: bool,
    /// The file the other app has open, for writing in place.
    open: Option<usize>,
    theirs_written: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OAct {
    /// Apple: `renamex_np(tmp, page, RENAME_SWAP)` (save.rs:238); elsewhere: the check before
    /// the rename (save.rs:284).
    First,
    /// Apple: check the swapped-out file (save.rs:247), swap back if it isn't what pile
    /// expected, remove it if it is; elsewhere: `rename(tmp, page)` (save.rs:290).
    Second,
    /// Another app saves its own way: a new file renamed over the page.
    TheyReplace,
    /// Another app opens the file at the page's name...
    TheyOpen,
    /// ...and later writes into it, wherever that file is by then.
    TheyWriteInPlace,
}

#[derive(Clone)]
struct OutsideEdit {
    swap: bool,
}

impl Model for OutsideEdit {
    type State = Files;
    type Action = OAct;

    fn init_states(&self) -> Vec<Files> {
        vec![Files {
            pc: Pc::TempWritten,
            body: [Body::Old, Body::Pile, Body::Old],
            linked: [true, true, false],
            page: 0,
            temp: Some(1),
            checked_ok: None,
            taken: false,
            open: None,
            theirs_written: false,
        }]
    }

    fn actions(&self, s: &Files, out: &mut Vec<OAct>) {
        match s.pc {
            Pc::TempWritten => out.push(OAct::First),
            Pc::Middle => out.push(OAct::Second),
            Pc::Done => {}
        }
        if !s.theirs_written {
            out.push(OAct::TheyReplace);
            match s.open {
                None => out.push(OAct::TheyOpen),
                Some(_) => out.push(OAct::TheyWriteInPlace),
            }
        }
    }

    fn next_state(&self, s: &Files, a: OAct) -> Option<Files> {
        let mut n = s.clone();
        match a {
            OAct::TheyReplace => {
                n.theirs_written = true;
                n.body[2] = Body::Theirs;
                n.linked[2] = true;
                n.linked[n.page] = false;
                n.page = 2;
            }
            OAct::TheyOpen => n.open = Some(n.page),
            OAct::TheyWriteInPlace => {
                n.theirs_written = true;
                n.body[n.open.unwrap()] = Body::Theirs;
            }
            OAct::First if self.swap => {
                let tmp = n.temp.unwrap();
                n.temp = Some(n.page);
                n.page = tmp;
                n.pc = Pc::Middle;
            }
            OAct::First => {
                n.checked_ok = Some(n.body[n.page] == Body::Old);
                n.pc = Pc::Middle;
            }
            OAct::Second if self.swap => {
                let out = n.temp.take().unwrap();
                if n.body[out] == Body::Old {
                    n.linked[out] = false; // the old file removed
                } else {
                    // Swapped back; what it holds is taken in as an outside edit, and
                    // pile's file removed.
                    n.taken |= n.body[out] == Body::Theirs;
                    n.linked[n.page] = false;
                    n.page = out;
                }
                n.pc = Pc::Done;
            }
            OAct::Second => {
                if n.checked_ok == Some(true) {
                    n.linked[n.page] = false; // renamed over
                    n.page = n.temp.take().unwrap();
                } else {
                    n.taken |= n.body[n.page] == Body::Theirs;
                }
                n.pc = Pc::Done;
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("G7: another app's write is never overwritten unrecorded", |_, s: &Files| {
                s.taken || (0..3).all(|f| s.body[f] != Body::Theirs || s.linked[f])
            }),
            Property::sometimes("their write is taken in", |_, s: &Files| s.taken),
        ])
    }
}

fn main() {
    use Step::*;
    let pile = vec![LogAppend, LogFlush, WriteTemp, FlushTemp, Rename, FlushDir, Ack];
    let variants: [(&str, Vec<Step>, bool); 6] = [
        ("pile's order", pile.clone(), true),
        ("bug: acknowledged before the log's flush", vec![LogAppend, Ack, LogFlush, WriteTemp, FlushTemp, Rename, FlushDir], true),
        ("bug: renamed before the log's flush", vec![LogAppend, WriteTemp, FlushTemp, Rename, FlushDir, Ack, LogFlush], true),
        ("bug: renamed before the temp file's flush", vec![LogAppend, LogFlush, WriteTemp, Rename, FlushDir, Ack, FlushTemp], true),
        ("acknowledged before the folder's flush", vec![LogAppend, LogFlush, WriteTemp, FlushTemp, Rename, Ack, FlushDir], true),
        ("pile's order, the folder's flush not reaching the disk", pile, false),
    ];
    for (label, program, dir_flush_durable) in variants {
        check(label, PowerLoss { program, dir_flush_durable });
    }
    check("another app, Apple's swap and check", OutsideEdit { swap: true });
    check("another app, check then rename (other filesystems)", OutsideEdit { swap: false });
}
