//! Area B probe: the UI ↔ writer protocol, restated by hand (Stateright can't run pile's threads
//! or GPUI's entities). The pad batches typing and sends `apply` (ops on top of what it sent
//! before) or, after a failure, the whole text (`replace`) until the writer holds all of it
//! (crates/pile/src/pad.rs:1302-1338, 1735-1772); the writer counts what it holds
//! (`Updates`, crates/pile-core/src/writer.rs:316-357) and reports `Saved { updates }`.
//!
//! Two bugs of the kind the E5 review found (docs/PLAN-guarantees.md §2): a failed batch never
//! resent, and a batch made on top of a failed one counted as held.
//!
//! Run: cargo run --release --bin pad_writer

use pile_stateright_pilot::{check, only};
use stateright::{Model, Property};

const EDITS: u8 = 3;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Cmd {
    /// Ops taking the editor's text from version `from` to `to`.
    Apply { from: u8, to: u8 },
    /// The editor's whole text, at version `upto`.
    Replace { upto: u8 },
    Save,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Ev {
    Saved { updates: u8 },
    Failed,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Shown {
    Pending,
    Saved,
    Failed,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct S {
    // the pad (UI thread)
    typed: u8,
    batch_from: Option<u8>,
    sent: u8,
    resend: bool,
    shown: Shown,
    saves_left: u8,
    // the channel and the events back
    commands: Vec<Cmd>,
    events: Vec<Ev>,
    // the writer thread and its page
    page: u8,
    page_wrong: bool,
    received: u8,
    held: u8,
    stale: bool,
    fails_left: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Type,
    Flush,
    AskSave,
    WriterTakes,
    /// The writer's next `apply` fails (disk full, permissions).
    WriterTakesAndFails,
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Pile,
    NoResend,
    HeldWhileStale,
}

#[derive(Clone)]
struct Channel {
    variant: Variant,
}

impl Model for Channel {
    type State = S;
    type Action = Act;

    fn init_states(&self) -> Vec<S> {
        vec![S {
            typed: 0,
            batch_from: None,
            sent: 0,
            resend: false,
            shown: Shown::Saved,
            saves_left: 2,
            commands: vec![],
            events: vec![],
            page: 0,
            page_wrong: false,
            received: 0,
            held: 0,
            stale: false,
            fails_left: 1,
        }]
    }

    fn actions(&self, s: &S, out: &mut Vec<Act>) {
        if s.typed < EDITS {
            out.push(Act::Type);
        }
        if s.batch_from.is_some() {
            out.push(Act::Flush);
        }
        if s.saves_left > 0 && s.batch_from.is_none() {
            out.push(Act::AskSave);
        }
        if let Some(cmd) = s.commands.first() {
            out.push(Act::WriterTakes);
            if s.fails_left > 0 && matches!(cmd, Cmd::Apply { .. }) {
                out.push(Act::WriterTakesAndFails);
            }
        }
        if !s.events.is_empty() {
            out.push(Act::Tick);
        }
    }

    fn next_state(&self, s: &S, a: Act) -> Option<S> {
        let mut n = s.clone();
        match a {
            Act::Type => {
                n.batch_from.get_or_insert(n.typed);
                n.typed += 1;
                if n.shown != Shown::Failed {
                    n.shown = Shown::Pending;
                }
            }
            Act::Flush => {
                let from = n.batch_from.take().unwrap();
                n.commands.push(if n.resend { Cmd::Replace { upto: n.typed } } else { Cmd::Apply { from, to: n.typed } });
                n.sent += 1;
            }
            Act::AskSave => {
                n.saves_left -= 1;
                n.commands.push(Cmd::Save);
            }
            Act::WriterTakes | Act::WriterTakesAndFails => {
                let cmd = n.commands.remove(0);
                let fails = a == Act::WriterTakesAndFails;
                match cmd {
                    Cmd::Save => n.events.push(Ev::Saved { updates: n.held }),
                    Cmd::Replace { upto } => {
                        n.received += 1;
                        n.page = upto;
                        n.page_wrong = false;
                        n.held = n.received;
                        n.stale = false;
                    }
                    Cmd::Apply { from, to } => {
                        n.received += 1;
                        if fails {
                            n.fails_left -= 1;
                            n.stale = true;
                            n.events.push(Ev::Failed);
                        } else {
                            // Ops made on top of text the page lacks don't give the editor's text.
                            if n.page == from && !n.page_wrong {
                                n.page = to;
                            } else {
                                n.page_wrong = true;
                            }
                            if !n.stale || self.variant == Variant::HeldWhileStale {
                                n.held = n.received;
                                n.stale = false;
                            }
                        }
                    }
                }
            }
            Act::Tick => {
                for ev in std::mem::take(&mut n.events) {
                    match ev {
                        Ev::Saved { updates } => {
                            if updates == n.sent && n.batch_from.is_none() {
                                n.shown = Shown::Saved;
                            }
                            if updates == n.sent {
                                n.resend = false;
                            }
                        }
                        Ev::Failed => {
                            n.shown = Shown::Failed;
                            if !n.resend && self.variant != Variant::NoResend {
                                n.resend = true;
                                n.commands.push(Cmd::Replace { upto: n.typed });
                                n.sent += 1;
                            }
                        }
                    }
                }
            }
        }
        Some(n)
    }

    fn properties(&self) -> Vec<Property<Self>> {
        only(vec![
            Property::always("\"Saved\" is shown only when the writer holds the editor's text", |_, s: &S| {
                s.shown != Shown::Saved || (s.page == s.typed && !s.page_wrong)
            }),
            Property::always("once all is sent and taken, the writer holds the editor's text", |_, s: &S| {
                let quiet = s.typed == EDITS && s.batch_from.is_none() && s.commands.is_empty() && s.events.is_empty();
                !quiet || (s.page == s.typed && !s.page_wrong)
            }),
        ])
    }
}

fn main() {
    for variant in [Variant::Pile, Variant::NoResend, Variant::HeldWhileStale] {
        check(&format!("pad ↔ writer, {variant:?}"), Channel { variant });
    }
}
