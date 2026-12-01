//! The editor ↔ writer channel with its real threads under Shuttle's schedulers (G1, G2): the
//! real `Writer` (its thread, its command channel, the take-in's condition variable) and `Outbox`
//! (the editor's half), driven as pile's page drives them (`crates/pile/src/pad.rs`: `changed`,
//! `flush`, `take_disk_events`, `request_save`, `tick`'s sync, `ask_take_in`, `land_take_in`,
//! `close_doc`), over the simulated disk (`disk::sim`), with a window of refused writes and,
//! in one test, another app writing the page. Shuttle picks every interleaving of the page's
//! thread and the writer's, from fixed seeds, with its random and PCT schedulers; a run where
//! every thread waits fails as a deadlock. The protocol is `specs/writer.qnt`; the claims are its:
//!
//! - **SavedMeansHeld** (G1, G2): a save that holds every update sent (the page shows "Saved")
//!   has, in the file, the editor's text as of the last send.
//! - **InOrder** (G1): with no refused writes, every text sent is in the history in the order
//!   sent, and the history holds no text the editor never had.
//! - **CatchesUp** (G1): once typing stops and the page goes on flushing and listening, the
//!   history's latest text is the editor's.
//! - **ClosedKeepsAll** (G1, G2): once the writer has closed, the file and the history's latest
//!   text are the editor's, and every disk a power cut right after may leave opens to it.
//!
//! Run by `scripts/check-shuttle.sh` (`--cfg shuttle`, the `sim` feature). A failure prints the
//! Shuttle schedule that reproduces it (`shuttle::replay`); `PILE_SHUTTLE_ITERATIONS` sets the
//! runs per scheduler, `SHUTTLE_RANDOM_SEED` another seed.
#![cfg(shuttle)]

use std::path::PathBuf;

use jiff::civil::Date;
use pile_core::disk::sim::Sim;
use pile_core::doc::Doc;
use pile_core::log::{self, Op, Src, Target};
use pile_core::time::now;
use pile_core::writer::{Event, Heard, Outbox, TakeIn, Writer};
use pile_core::{PileDir, page};
use shuttle::rand::{Rng, thread_rng};
use shuttle::scheduler::{PctScheduler, RandomScheduler};
use shuttle::sync::mpsc;
use shuttle::{Config, Runner};

const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
/// What the page's thread does before typing stops.
const STEPS: usize = 40;
/// Runs per scheduler, unless `PILE_SHUTTLE_ITERATIONS` says otherwise.
const ITERATIONS: usize = 2000;
/// PCT's bound on preemptions per run.
const PCT_DEPTH: usize = 3;

/// What a session puts the channel through.
#[derive(Clone, Copy)]
struct Plan {
    /// A window of the disk's steps that refuse, somewhere in the typing.
    refusals: bool,
    /// Another app writes the page while it's open, and the page takes it in.
    outside: bool,
}

/// The page's thread: the editor's text, the batch, the outbox, and the writer it talks to.
struct Page {
    sim: Sim,
    pile: PileDir,
    path: PathBuf,
    id: String,
    writer: Option<Writer>,
    events: mpsc::Receiver<(Event, Option<String>)>,
    outbox: Outbox,
    /// The editor's text and its numbering of changes (it may skip, as `Outbox::take` allows).
    text: String,
    version: u64,
    /// The changes since the last batch went (`Pad::batch`), each against the text the ones
    /// before it made.
    batch: Vec<Op>,
    /// Every text the editor had, in order.
    states: Vec<String>,
    /// The text each update sent carried the writer to: `sent[n - 1]` for update `n`.
    sent: Vec<String>,
    /// What the writer holds once it has carried out every update sent: the last one's text,
    /// or a merge taken in since (`land_take_in`).
    holding: Vec<String>,
    /// A take-in on its way, how many updates had been sent when it was asked for, and, as of
    /// then, another app's write waiting (`outside_pending`) and whether the disk was refusing.
    taking_in: Option<(TakeIn, u64, (Option<String>, bool))>,
    /// Another app's write waiting to be taken in: the file as it left it.
    outside_pending: Option<String>,
    /// Letters typed so far, so each insert is new text.
    typed: u32,
    /// The disk may refuse steps: a take-in that brings nothing may just have failed to read
    /// the file (`Doc::incoming`), so it says nothing of another app's write.
    refusing: bool,
}

impl Page {
    fn open(sim: Sim) -> Page {
        let pile = PileDir::new(sim.root().join("pile"), W);
        pile.ensure().unwrap();
        // The disk as setup leaves it is the starting point: what's unflushed later is the run's.
        sim.settle();
        let date: Date = "2026-10-29".parse().unwrap();
        let (doc, _) = Doc::open_day(&pile, date, &now()).unwrap();
        let text = doc.text();
        let path = pile.day_page(date);
        let (tell, events) = mpsc::channel();
        let disk = sim.clone();
        let file = path.clone();
        // Called on the writer's thread: a save's file is read the moment it's reported.
        let writer = Writer::spawn(doc, move |event| {
            let on_disk = matches!(event, Event::Saved { .. })
                .then(|| String::from_utf8(disk.file(&file).unwrap_or_default()).unwrap());
            let _ = tell.send((event, on_disk));
        });
        Page {
            sim,
            id: page::day_id(date).to_string(),
            pile,
            path,
            writer: Some(writer),
            events,
            outbox: Outbox::new(text.len()),
            states: vec![text.clone()],
            holding: vec![text.clone()],
            text,
            version: 0,
            batch: Vec::new(),
            sent: Vec::new(),
            taking_in: None,
            outside_pending: None,
            typed: 0,
            refusing: false,
        }
    }

    fn writer(&self) -> &Writer {
        self.writer.as_ref().expect("open")
    }

    /// A change in the editor (an insert or a delete in the body), taken in as `Pad::changed`
    /// does: into the batch, if it's this document's.
    fn type_something(&mut self) {
        let mut rng = thread_rng();
        let start = pile_core::doc::body_start(&self.text);
        let body = self.text.len() - start;
        let op = if body > 0 && rng.gen_bool(0.3) {
            let at = start + rng.gen_range(0..body);
            Op::replace(at, at + 1, "")
        } else {
            let at = start + rng.gen_range(0..=body);
            self.typed += 1;
            let letter = char::from(b'a' + (self.typed % 26) as u8);
            Op::replace(at, at, letter.to_string())
        };
        let from_len = self.text.len();
        assert!(log::apply(&mut self.text, std::slice::from_ref(&op)));
        self.states.push(self.text.clone());
        self.version += rng.gen_range(1..=2);
        if self.outbox.take(from_len, self.text.len(), self.version) {
            self.batch.push(op);
        }
    }

    /// Notes the texts of updates sent since there were `before`.
    fn note_sent(&mut self, before: u64) {
        for _ in before..self.outbox.sent() {
            self.sent.push(self.text.clone());
            self.holding = vec![self.text.clone()];
        }
    }

    /// `Pad::flush`.
    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let ops = std::mem::take(&mut self.batch);
        let before = self.outbox.sent();
        let writer = self.writer.as_ref().expect("open");
        let text = &self.text;
        self.outbox
            .send(writer, Src::Key, now(), || ops, || text.clone());
        self.note_sent(before);
    }

    /// `Pad::take_disk_events`: the batch first, then each event, checking what a save says.
    fn hear(&mut self) -> usize {
        let events: Vec<_> = self.events.try_iter().collect();
        if events.is_empty() {
            return 0;
        }
        self.flush();
        let heard = events.len();
        for (event, on_disk) in events {
            let before = self.outbox.sent();
            let writer = self.writer.as_ref().expect("open");
            let text = &self.text;
            let heard = self.outbox.heard(Some(writer), event, || text.clone());
            self.note_sent(before);
            match heard {
                Heard::Saved { all_held: true, .. } => {
                    // A save with nothing to write reports the file pile wrote earlier; another
                    // app may have written over it since (not yet taken in).
                    assert!(
                        on_disk.as_ref().is_some_and(|file| {
                            self.holding.contains(file)
                                || self.outside_pending.as_ref() == Some(file)
                        }),
                        "SavedMeansHeld: the page shows Saved, so the file holds the text the \
                         last update carried (or a merge since, or another app's write since): \
                         {on_disk:?}, {:?}",
                        self.holding
                    );
                }
                Heard::ChangedOutside => self.ask_take_in(),
                Heard::Saved { .. } | Heard::Failed(_) => {}
            }
        }
        heard
    }

    /// `Pad::ask_take_in`.
    fn ask_take_in(&mut self) {
        if self.taking_in.is_some() {
            return;
        }
        self.flush();
        let take_in = self.writer().take_in();
        let asked = (self.outside_pending.clone(), self.refusing);
        self.taking_in = Some((take_in, self.outbox.sent(), asked));
    }

    /// `Pad::land_take_in`: onto exactly the text it was worked out for, or called off. Another
    /// app's write is known taken in only by a take-in asked for after it.
    fn land_take_in(&mut self, wait: bool) {
        let Some((take_in, sent, (covers, refusing))) = self.taking_in.take() else {
            return;
        };
        let arrival = if wait {
            Some(take_in.arrival())
        } else {
            take_in.try_arrival()
        };
        let Some(arrival) = arrival else {
            self.taking_in = Some((take_in, sent, (covers, refusing)));
            return;
        };
        let Ok(arrival) = arrival else {
            return;
        };
        let covered = covers.is_some() && covers == self.outside_pending;
        if arrival.ops.is_empty() && arrival.outside.is_none() {
            // Nothing new: a write before the ask was taken in already (unless the disk
            // refused to read the file meanwhile, which `Doc::incoming` takes as nothing new).
            if covered && !refusing {
                self.outside_pending = None;
            }
            return;
        }
        let unchanged =
            self.outbox.sent() == sent && arrival.held == sent && self.batch.is_empty();
        if unchanged && take_in.apply() {
            // `Pad::apply_elsewhere`: the editor takes the ops; its change is taken in, no batch.
            let from_len = self.text.len();
            assert!(log::apply(&mut self.text, &arrival.ops));
            self.states.push(self.text.clone());
            self.version += 1;
            assert!(self.outbox.take(from_len, self.text.len(), self.version));
            self.holding.push(self.text.clone());
            if covered {
                self.outside_pending = None;
            }
        }
    }

    /// One thing the page's thread does, picked at random.
    fn step(&mut self, plan: Plan) {
        let mut rng = thread_rng();
        match rng.gen_range(0..100) {
            0..50 => self.type_something(),
            50..65 => self.flush(),
            65..78 => {
                self.hear();
            }
            78..86 => {
                // `Pad::flush_and_save` (and the tick after a pause): only when something went.
                self.flush();
                if self.outbox.unsaved() {
                    self.outbox.save(self.writer.as_ref().expect("open"));
                }
            }
            86..89 => self.outbox.sync(self.writer.as_ref()),
            89..92 => self.writer().settle(),
            92..96 => {
                if self.taking_in.is_none() {
                    self.ask_take_in();
                } else {
                    self.land_take_in(rng.gen_bool(0.3));
                }
            }
            _ if plan.outside && self.outside_pending.is_none() => {
                // Another app adds a line at the page's end.
                let mut theirs = self
                    .sim
                    .file(&self.path)
                    .map(|bytes| String::from_utf8(bytes).unwrap())
                    .unwrap_or_else(|| self.text.clone());
                theirs.push_str("\ntheirs\n");
                self.sim.put(&self.path, theirs.as_bytes());
                self.outside_pending = Some(theirs);
            }
            _ => self.type_something(),
        }
    }

    /// The history's texts, one per record that has one.
    fn logged(&self) -> Vec<String> {
        logged(&self.pile, &self.id)
    }

    /// Typing has stopped: the page goes on flushing and listening (and taking in) until a
    /// round brings nothing new.
    fn quiesce(&mut self) {
        for _ in 0..50 {
            self.flush();
            if self.taking_in.is_some() {
                self.land_take_in(true);
            }
            self.writer().settle();
            if self.hear() == 0 && self.taking_in.is_none() && self.batch.is_empty() {
                if self.outside_pending.is_some() {
                    self.ask_take_in();
                    continue;
                }
                return;
            }
        }
        // Nothing more comes, yet another app's write was never taken in: it must still be in
        // the file or the history (G7), or pile wrote over it without recording it.
        let file = self
            .sim
            .file(&self.path)
            .map(|bytes| String::from_utf8(bytes).unwrap())
            .unwrap_or_default();
        let recorded = self.logged().iter().any(|text| text.contains("theirs"));
        assert!(
            file.contains("theirs") || recorded,
            "G7: another app's write is gone from the file and was never recorded in the history"
        );
        panic!("the channel never went quiet");
    }

    /// `Pad::close_doc`.
    fn close(&mut self) {
        self.taking_in = None;
        self.flush();
        let before = self.outbox.sent();
        let writer = self.writer.take().expect("open");
        let text = &self.text;
        self.outbox.close(&writer, || text.clone());
        self.note_sent(before);
        // The disk takes writes again by now (`session`): the whole text is recorded.
        writer
            .close()
            .expect("ClosedKeepsAll: the close says the history holds the editor's text");
    }
}

/// Whether `part` is `whole` with some items left out, consecutive repeats not counted.
fn subsequence(part: &[String], whole: &[String]) -> bool {
    let mut whole = whole.iter();
    let mut last: Option<&String> = None;
    part.iter().all(|item| {
        if last == Some(item) {
            return true;
        }
        last = Some(item);
        whole.any(|w| w == item)
    })
}

/// One session: typing with the page's thread doing what it does, then, at random, either
/// typing stops and the channel goes quiet before the page closes, or it closes at once.
fn session(plan: Plan) {
    let sim = Sim::new();
    let mut page = Page::open(sim.clone());
    let mut rng = thread_rng();
    if plan.refusals {
        // A window of refused steps (a full disk, then freed), somewhere in the typing.
        let from = sim.steps() + rng.gen_range(0..300);
        let to = from + rng.gen_range(1..=12);
        sim.fail_when(move |step| {
            (from..to)
                .contains(&step.n)
                .then_some(std::io::ErrorKind::StorageFull)
        });
        page.refusing = true;
    }
    for _ in 0..STEPS {
        page.step(plan);
    }
    // The disk takes writes again (G1's assumption, `specs/writer.qnt`).
    sim.stop_failing();
    page.refusing = false;
    // Taking another app's write in needs the page to listen: a page closed without would have
    // its file hold the merge, not the editor's text.
    if plan.outside || rng.gen_bool(0.5) {
        page.quiesce();
        let logged = page.logged();
        assert_eq!(
            logged.last(),
            Some(&page.text),
            "CatchesUp: typing stopped and the channel went quiet, so the history's latest text \
             is the editor's"
        );
        if !plan.refusals && !plan.outside {
            assert!(
                subsequence(&page.sent, &logged),
                "InOrder: every text sent is in the history, in the order sent"
            );
            assert!(
                subsequence(&logged, &page.states),
                "InOrder: the history holds only texts the editor had, in its order"
            );
        }
    }
    page.close();
    // Closed: the file and the history hold the editor's text.
    let date: Date = "2026-10-29".parse().unwrap();
    let file = sim.file(&page.path).map(|bytes| String::from_utf8(bytes).unwrap());
    assert_eq!(
        file.as_ref(),
        Some(&page.text),
        "ClosedKeepsAll: the closed page's file holds the editor's text"
    );
    assert_eq!(
        page.logged().last(),
        Some(&page.text),
        "ClosedKeepsAll: the closed page's history ends at the editor's text"
    );
    // And the close flushed it (G1's durability): every disk a power cut right now may leave
    // opens to the editor's text.
    let unflushed = sim.unflushed();
    let (cuts, _) = sim.images(16, rng.r#gen());
    for (n, image) in cuts.iter().enumerate() {
        let disk = Sim::new();
        disk.reboot(image);
        let pile = PileDir::new(disk.root().join("pile"), W);
        let reopened = Doc::open_day(&pile, date, &now()).map(|(doc, _)| doc.text());
        assert_eq!(
            reopened.as_ref().ok(),
            Some(&page.text),
            "ClosedKeepsAll: a power cut after the close (disk {n}) opens to the editor's text; \
             unflushed at the close: {unflushed:?}"
        );
    }
}

/// The texts the history of document `id` in `pile` reproduces, one per record that has one.
fn logged(pile: &PileDir, id: &str) -> Vec<String> {
    let private = pile.private();
    let records = log::history(&private, W, id).unwrap();
    (0..records.len())
        .filter_map(|i| {
            log::state_at(&private, W, id, Target::Record(i))
                .unwrap()
                .map(|(_, text)| text)
        })
        .collect()
}

fn iterations() -> usize {
    std::env::var("PILE_SHUTTLE_ITERATIONS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(ITERATIONS)
}

/// `session(plan)` under the random scheduler and under PCT, from fixed seeds.
fn check(plan: Plan, seed: u64) {
    let test = move || session(plan);
    Runner::new(
        RandomScheduler::new_from_seed(seed, iterations()),
        Config::default(),
    )
    .run(test);
    Runner::new(
        PctScheduler::new_from_seed(seed, PCT_DEPTH, iterations()),
        Config::default(),
    )
    .run(test);
}

#[test]
fn typing_reaches_the_history_in_order_and_closing_keeps_it() {
    check(
        Plan {
            refusals: false,
            outside: false,
        },
        0x5EED_0001,
    );
}

#[test]
fn a_failed_batch_is_resent_until_the_writer_holds_the_editors_text() {
    check(
        Plan {
            refusals: true,
            outside: false,
        },
        0x5EED_0002,
    );
}

#[test]
fn taking_in_another_apps_write_meanwhile_loses_nothing_and_never_deadlocks() {
    check(
        Plan {
            refusals: true,
            outside: true,
        },
        0x5EED_0003,
    );
}

/// The test's own oracle, checked on its own (no Shuttle needed).
#[test]
fn subsequence_skips_but_never_reorders() {
    let s = |items: &[&str]| items.iter().map(|i| i.to_string()).collect::<Vec<_>>();
    assert!(subsequence(&s(&["a", "c"]), &s(&["a", "b", "c"])));
    assert!(subsequence(&s(&["a", "a", "c"]), &s(&["a", "c"])));
    assert!(!subsequence(&s(&["c", "a"]), &s(&["a", "b", "c"])));
    assert!(!subsequence(&s(&["d"]), &s(&["a"])));
}

