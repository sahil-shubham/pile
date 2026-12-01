//! Deterministic simulation of saving under power cuts: the real `Doc`, `Writer`, `DocLog` and
//! `save` code over the simulated disk (`disk::sim`), the power cut before every step of short
//! scripts (and at seeded random steps of longer ones), and every disk the cut may leave (or a
//! seeded sample when there are too many) checked against the guarantees of
//! `docs/PLAN-guarantees.md` §1, each a named claim:
//!
//! - **G1** (`acked_text_survives`): text whose flush was acknowledged (`Doc::sync`, `save` and
//!   `close` returning, `Doc::open` returning, the writer's `Event::Saved`) is the page's text
//!   after recovery, or a later text that was being recorded.
//! - **G2** (`file_never_ahead_of_log`): the file on the disk the cut left holds text the log on
//!   that disk reproduces (or what it held before pile wrote it), and recovery records none of
//!   pile's own typing as a change from outside.
//! - **G3** (`flushed_records_survive`): every record on the disk at the moment of the cut is
//!   still in the history, in order, after recovery.
//! - **G7** (`outside_writes_never_silently_lost`): another app's write landing between any two
//!   of pile's steps is in the file or recorded in the history; on a volume that can't swap, it's
//!   lost only in the documented window (between the check and the rename, `save::swap_in`).
//!
//! Every failure names the script, the step the power was cut before, the steps leading up to it
//! and what was unflushed: run again, it fails the same way.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jiff::Zoned;
use jiff::civil::Date;

use crate::disk::sim::{Image, Op, Sim, Survive};
use crate::doc::{self, Doc, Opened};
use crate::edits;
use crate::log::{self, Record, Src, Target};
use crate::page::{self, Page};
use crate::pile::PileDir;
use crate::writer::{Event, Writer};

const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
/// Disks checked per cut: every one when there are at most this many, else this many drawn.
const IMAGES: usize = 96;

/// One thing the script does.
#[derive(Clone, Debug)]
enum Act {
    /// Types this at the end of the page.
    Type(String),
    Save,
    Sync,
    /// The clock moves to the next day: the log starts a new segment.
    NextDay,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Driver {
    /// `Doc` called directly.
    Doc,
    /// `Writer`, its thread, its events.
    Writer,
}

#[derive(Clone, Debug)]
struct Script {
    name: String,
    /// A day page (made by its first keystroke), else a plain file holding `initial`.
    day_page: bool,
    initial: &'static str,
    acts: Vec<Act>,
    driver: Driver,
}

fn date() -> Date {
    "2026-10-08".parse().unwrap()
}

fn at(day: i8, minute: u32) -> Zoned {
    format!(
        "2026-10-{:02}T09:{:02}[Asia/Kolkata]",
        8 + day,
        minute.min(59)
    )
    .parse()
    .unwrap()
}

impl Script {
    fn pile(&self, sim: &Sim) -> PileDir {
        PileDir::new(sim.root().join("pile"), W)
    }

    fn path(&self, pile: &PileDir) -> PathBuf {
        if self.day_page {
            pile.day_page(date())
        } else {
            pile.root().join("note.md")
        }
    }

    fn id(&self, pile: &PileDir) -> String {
        if self.day_page {
            page::day_id(date()).to_string()
        } else {
            doc::doc_id(&Page::parse(self.initial), &self.path(pile), pile)
        }
    }

    /// A fresh disk with the pile's folders (and the plain file) on it.
    fn disk(&self) -> (Sim, PileDir) {
        let sim = Sim::new();
        let pile = self.pile(&sim);
        pile.ensure().unwrap();
        if !self.day_page {
            sim.put(&self.path(&pile), self.initial.as_bytes());
        }
        sim.settle();
        // Steps count from here: the machine as it starts the script.
        sim.crash();
        (sim, pile)
    }

    fn open(&self, pile: &PileDir, now: &Zoned) -> std::io::Result<(Doc, Opened)> {
        if self.day_page {
            Doc::open_day(pile, date(), now)
        } else {
            Doc::open(self.path(pile), pile, now)
        }
    }

    /// Runs the script until it ends or the power is cut: what was recorded and acknowledged.
    /// A step that fails otherwise (`Sim::fail_when`) fails the act, and the script goes on, as
    /// the editor does.
    fn run(&self, pile: &PileDir, sim: &Sim) -> Seen {
        match self.driver {
            Driver::Doc => self.run_doc(pile, sim),
            Driver::Writer => self.run_writer(pile, sim),
        }
    }

    fn run_doc(&self, pile: &PileDir, sim: &Sim) -> Seen {
        let mut seen = Seen::default();
        let (mut day, mut minute) = (0, 0);
        let Ok((doc, _)) = self.open(pile, &at(day, minute)) else {
            return seen;
        };
        let mut doc = Some(doc);
        seen.states.push(doc.as_ref().unwrap().text());
        seen.acked = Some(0);
        let id = self.id(pile);
        for act in &self.acts {
            minute += 1;
            let now = at(day, minute);
            let Some(open) = doc.as_mut() else { break };
            let done = match act {
                Act::Type(text) => {
                    let end = open.text().len();
                    // Possibly on the disk from the moment it's written, acknowledged or not.
                    seen.states.push(open.text() + text);
                    open.apply(
                        vec![(end, end, text.clone()).into()],
                        Src::Key,
                        &now,
                        &now,
                    )
                }
                Act::Save => open.save(&now).map(|_| seen.ack()),
                // Everything written so far is flushed when these return: the records too.
                Act::Sync => open.sync(&now).map(|()| seen.ack_all(sim, &id)),
                Act::NextDay => {
                    day += 1;
                    minute = 0;
                    Ok(())
                }
                Act::Close => {
                    let closed = doc.take().unwrap().close(&now);
                    closed.map(|()| seen.ack_all(sim, &id))
                }
            };
            if done.is_err() && sim.is_cut() {
                break;
            }
        }
        seen
    }

    fn run_writer(&self, pile: &PileDir, sim: &Sim) -> Seen {
        let mut seen = Seen::default();
        let Ok((doc, _)) = self.open(pile, &at(0, 0)) else {
            return seen;
        };
        let mut text = doc.text();
        seen.states.push(text.clone());
        seen.acked = Some(0);
        let events = Arc::new(Mutex::new(Vec::new()));
        let heard = events.clone();
        let writer = Writer::spawn(doc, move |event| heard.lock().unwrap().push(event));
        let mut failed = false;
        let mut writer = Some(writer);
        for act in &self.acts {
            let Some(w) = writer.as_ref() else { break };
            match act {
                Act::Type(more) => {
                    text.push_str(more);
                    seen.states.push(text.clone());
                    w.update(text.clone(), Src::Key, at(0, 0));
                }
                Act::Save => w.save(),
                Act::Sync => w.sync(),
                Act::NextDay => {}
                Act::Close => {
                    // A close that leaves the history short is a failure its events say too.
                    let _ = writer.take().unwrap().close();
                }
            }
            if let Some(w) = writer.as_ref() {
                w.settle();
            }
            for event in events.lock().unwrap().drain(..) {
                match event {
                    Event::Saved { updates, .. } => {
                        let at = updates as usize;
                        seen.acked = Some(seen.acked.map_or(at, |a| a.max(at)));
                    }
                    Event::Failed { .. } => failed = true,
                    Event::ChangedOutside => {}
                }
            }
            if failed && sim.is_cut() {
                break;
            }
            failed = false;
        }
        drop(writer);
        seen
    }
}

/// What a run recorded and acknowledged.
#[derive(Debug, Default)]
struct Seen {
    /// The page's texts, in order: each may be in the log from the moment it was recorded.
    states: Vec<String>,
    /// The latest of `states` whose flush was acknowledged.
    acked: Option<usize>,
    /// The history when a flush of everything written was last acknowledged (`Doc::sync`,
    /// `Doc::close`), as the OS showed it then.
    acked_records: Vec<Record>,
}

impl Seen {
    fn ack(&mut self) {
        self.acked = Some(self.states.len() - 1);
    }

    fn ack_all(&mut self, sim: &Sim, id: &str) {
        self.ack();
        self.acked_records = history_on(&sim.image(|_, _| Survive::Kept), id);
    }
}

/// Every text the history in `private` reproduces, one per record.
fn logged_states(private: &Path, id: &str) -> Vec<String> {
    let records = log::history(private, W, id).unwrap_or_default();
    (0..records.len())
        .filter_map(|i| {
            log::state_at(private, W, id, Target::Record(i))
                .ok()
                .flatten()
                .map(|(_, text)| text)
        })
        .collect()
}

/// The history on `image`, read from a scratch disk so nothing on the disk under test moves.
fn history_on(image: &Image, id: &str) -> Vec<Record> {
    let scratch = Sim::new();
    scratch.reboot(image);
    log::history(&scratch.root().join("pile/.pile"), W, id).unwrap_or_default()
}

/// Cuts the power before step `cut` of `script` (or after its end), step `fail` failing (once,
/// as a full disk would) if given, and checks every disk the cut may leave. Returns the steps
/// the run took, how many disks were checked, and whether they were every disk the cut may
/// leave (else a sample).
fn cut_and_check(
    script: &Script,
    cut: Option<u64>,
    fail: Option<u64>,
    seed: u64,
) -> (u64, usize, bool) {
    let (sim, pile) = script.disk();
    if let Some(n) = cut {
        sim.cut_at(n);
    }
    if let Some(n) = fail {
        sim.fail_when(move |call| (call.n == n).then_some(std::io::ErrorKind::StorageFull));
    }
    let seen = script.run(&pile, &sim);
    let steps = sim.steps();
    let trace = sim.trace();
    let unflushed = sim.unflushed();
    let durable = sim.image(|_, _| Survive::Lost);
    let path = script.path(&pile);
    let id = script.id(&pile);
    let flushed = history_on(&durable, &id);
    let (images, every) = sim.images(IMAGES, seed);
    let checked = images.len();
    let context = || {
        let tail: Vec<String> = trace
            .iter()
            .rev()
            .take(12)
            .rev()
            .map(|s| format!("  {} {:?} {}", s.n, s.op, s.path.display()))
            .collect();
        format!(
            "script {} cut before step {cut:?} (of {steps}), seed {seed}\nlast steps:\n{}\nunflushed:\n  {}\nrecorded {:?}, acknowledged up to {:?}",
            script.name,
            tail.join("\n"),
            unflushed
                .iter()
                .map(|u| u.what.as_str())
                .collect::<Vec<_>>()
                .join("\n  "),
            seen.states,
            seen.acked,
        )
    };
    for image in &images {
        sim.reboot(image);
        // G2, on the disk as the cut left it.
        if let Some(file) = sim.file(&path) {
            let file = String::from_utf8(file).expect("pile writes UTF-8");
            let logged = logged_states(&pile.private(), &id);
            assert!(
                (!script.day_page && file == script.initial) || logged.contains(&file),
                "G2 file_never_ahead_of_log: the file holds {file:?}, which the log on the disk \
                 can't reproduce (it reproduces {logged:?})\n{}",
                context()
            );
        }
        // Recovery.
        let reopened = at(5, 0);
        let (doc, opened) = script.open(&pile, &reopened).unwrap_or_else(|e| {
            panic!("recovery fails to open the page: {e}\n{}", context())
        });
        let text = doc.text();
        let history = log::history(&pile.private(), W, &id).unwrap();
        assert!(
            !matches!(opened, Opened::Conflict { .. }),
            "G2 file_never_ahead_of_log: recovery found a conflict with no other app\n{}",
            context()
        );
        let before = if script.day_page {
            Page::day(date()).text()
        } else {
            script.initial.to_owned()
        };
        // pile's own typing: any text it recorded but the one it started from.
        let typed: Vec<String> = seen
            .states
            .iter()
            .filter(|state| **state != before)
            .map(|state| log::state_hash(state))
            .collect();
        let outside: Vec<_> = history
            .iter()
            .filter(|r| matches!(r, Record::Edit { src: Src::Ext, h, .. } if typed.contains(h)))
            .collect();
        assert!(
            outside.is_empty(),
            "G2 file_never_ahead_of_log: pile's own typing recorded as a change from outside: \
             {outside:?}\n{}",
            context()
        );
        // G1.
        let possible = match seen.acked {
            Some(acked) => &seen.states[acked..],
            None => &seen.states[..],
        };
        assert!(
            possible.contains(&text) || (seen.acked.is_none() && text == before),
            "G1 acked_text_survives: recovered {text:?}, acknowledged {:?}\n{}",
            seen.acked.map(|a| &seen.states[a]),
            context()
        );
        // G5's ground: the history other devices merge with keeps to the rules (no gap).
        let problems = edits::history(&pile.private(), &id).unwrap().problems;
        assert!(
            problems.is_empty(),
            "G5 history_stays_mergeable: after recovery this device's history breaks the rules \
             merging needs: {problems:?}\nafter: {history:?}\n{}",
            context()
        );
        // G3.
        assert!(
            history.starts_with(&flushed),
            "G3 flushed_records_survive: the disk held {} records at the cut; after recovery \
             the history is {} records and doesn't start with them\nflushed: {flushed:?}\n\
             after: {history:?}\n{}",
            flushed.len(),
            history.len(),
            context()
        );
        assert!(
            history.starts_with(&seen.acked_records),
            "G3 flushed_records_survive: {} records were acknowledged flushed; after recovery \
             the history is {} records and doesn't start with them\nacknowledged: {:?}\n\
             after: {history:?}\nstep {fail:?} failed\n{}",
            seen.acked_records.len(),
            history.len(),
            seen.acked_records,
            context()
        );
        drop(doc);
    }
    (steps, checked, every)
}

/// The power cut before every step of `script`, and after its end.
fn every_cut(script: &Script) -> (u64, usize) {
    let (steps, mut checked, mut every) = cut_and_check(script, None, None, 0);
    let mut sampled = usize::from(!every);
    for n in 0..steps {
        let (_, disks, all) = cut_and_check(script, Some(n), None, n);
        checked += disks;
        every &= all;
        sampled += usize::from(!all);
    }
    eprintln!(
        "{}: {steps} steps, the power cut before each and after the last, {checked} disks \
         checked ({}; {sampled} cuts sampled)",
        script.name,
        if every { "every disk each cut may leave" } else { "sampled where too many" }
    );
    (steps, checked)
}

fn typed(texts: &[&str]) -> Vec<Act> {
    texts.iter().map(|t| Act::Type((*t).to_owned())).collect()
}

fn plain(name: &str, acts: Vec<Act>, driver: Driver) -> Script {
    Script {
        name: name.to_owned(),
        day_page: false,
        initial: "a\n",
        acts,
        driver,
    }
}

#[test]
fn typing_then_saving_a_file_survives_a_power_cut_at_every_step() {
    let mut acts = typed(&["b\n"]);
    acts.push(Act::Save);
    acts.extend(typed(&["c\n"]));
    acts.push(Act::Sync);
    acts.extend(typed(&["d\n"]));
    acts.push(Act::Close);
    let (steps, checked) = every_cut(&plain("type-save-sync-close", acts, Driver::Doc));
    assert!(steps > 50 && checked > steps as usize, "{steps} steps, {checked} disks");
}

#[test]
fn a_day_page_made_by_its_first_keystroke_survives_a_power_cut_at_every_step() {
    let mut acts = typed(&["M", "orning"]);
    acts.push(Act::Save);
    acts.push(Act::Close);
    every_cut(&Script {
        name: "day-page-first-keystroke".into(),
        day_page: true,
        initial: "",
        acts,
        driver: Driver::Doc,
    });
}

#[test]
fn a_new_days_segment_survives_a_power_cut_at_every_step() {
    // Typing the day before is still unflushed when the new day's first keystroke rolls the log.
    let mut acts = typed(&["b\n"]);
    acts.push(Act::NextDay);
    acts.extend(typed(&["c\n"]));
    acts.push(Act::Sync);
    acts.extend(typed(&["d\n"]));
    acts.push(Act::Save);
    every_cut(&plain("next-day-segment", acts, Driver::Doc));
}

#[test]
fn the_writer_thread_survives_a_power_cut_at_every_step() {
    let mut acts = typed(&["b\n"]);
    acts.push(Act::Save);
    acts.extend(typed(&["c\n"]));
    acts.push(Act::Sync);
    acts.push(Act::Close);
    every_cut(&plain("writer", acts, Driver::Writer));
}

/// xorshift64: the longer scripts and their cuts, the same for the same seed.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n.max(1)
    }
}

#[test]
fn longer_random_scripts_survive_power_cuts_at_random_steps() {
    let pieces = ["a", "pile ", "\n", "é", "日本", "🙂", "- [ ] "];
    for seed in 1..=60u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut acts = Vec::new();
        for _ in 0..8 + rng.below(10) {
            acts.push(match rng.below(8) {
                0 => Act::Save,
                1 => Act::Sync,
                2 => Act::NextDay,
                _ => Act::Type(pieces[rng.below(pieces.len() as u64) as usize].repeat(1 + rng.below(3) as usize)),
            });
        }
        acts.push(Act::Close);
        let script = Script {
            name: format!("random-{seed}"),
            day_page: rng.below(2) == 0,
            initial: "a\n",
            acts,
            driver: Driver::Doc,
        };
        let (steps, ..) = cut_and_check(&script, None, None, seed);
        for _ in 0..4 {
            cut_and_check(&script, Some(rng.below(steps)), None, seed);
        }
    }
}

/// A flush that fails once (a full disk for a moment) is never taken for done: each full flush
/// of a day page's first keystroke, save, sync and close fails in turn, the script goes on, and
/// every disk a power cut after its end may leave is checked. Found by the Shuttle tests: a
/// folder whose parent's flush failed was never flushed into its parent again.
#[test]
fn a_flush_that_fails_once_is_retried_before_anything_relies_on_it() {
    let mut acts = typed(&["M", "orning"]);
    acts.push(Act::Save);
    acts.extend(typed(&[" more"]));
    acts.push(Act::Sync);
    acts.push(Act::Close);
    let script = Script {
        name: "day-page-flush-fails-once".into(),
        day_page: true,
        initial: "",
        acts,
        driver: Driver::Doc,
    };
    let (sim, pile) = script.disk();
    script.run(&pile, &sim);
    let flushes: Vec<u64> = sim
        .trace()
        .iter()
        .filter(|call| call.op == Op::FullSync)
        .map(|call| call.n)
        .collect();
    assert!(flushes.len() > 5);
    for n in flushes {
        cut_and_check(&script, None, Some(n), n);
    }
}

/// A save that fails after its swap (the check of what was swapped out fails, then the swap back
/// does) leaves pile's own text in the file; the next save mustn't take it for another app's and
/// merge back what was deleted since. Found by the Shuttle tests on this disk.
#[test]
fn a_save_that_fails_after_its_swap_leaves_text_pile_knows_as_its_own() {
    let script = plain("swap-then-fail", Vec::new(), Driver::Doc);
    let (sim, pile) = script.disk();
    let path = script.path(&pile);
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "gone\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    let mut swapped = false;
    sim.fail_when(move |call| {
        if call.op == Op::Swap && !swapped {
            swapped = true;
            return None;
        }
        (swapped && matches!(call.op, Op::Read | Op::Swap))
            .then_some(std::io::ErrorKind::StorageFull)
    });
    assert!(doc.save(&t).is_err());
    sim.stop_failing();
    assert_eq!(sim.file(&path).unwrap(), b"a\ngone\n", "pile's text is in place");
    let end = doc.text().len();
    doc.apply(vec![(end - 5, end, String::new()).into()], Src::Key, &t, &t)
        .unwrap();
    doc.save(&t).unwrap();
    assert_eq!(doc.text(), "a\n", "what was deleted stays deleted");
    assert_eq!(sim.file(&path).unwrap(), b"a\n");
}

/// A save that swaps another app's write out of the file, then can't swap it back (the disk
/// refuses), keeps that write beside the file (`save::Displaced`): the next save takes it in, as
/// any change from outside, before writing anything, so it's in the history and the file. Found
/// by the Shuttle tests (`taking_in_another_apps_write_meanwhile_loses_nothing_and_never_deadlocks`):
/// the next save took the file, holding pile's text, as its own and wrote on, and the other
/// app's line was in neither.
#[test]
fn another_apps_write_a_failed_save_couldnt_put_back_is_taken_in() {
    let script = plain("swap-back-fails", Vec::new(), Driver::Doc);
    let (sim, pile) = script.disk();
    let path = script.path(&pile);
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "mine\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    // Another app adds a line; the save swaps it out, sees it, and the swap back is refused.
    sim.put(&path, b"theirs\na\n");
    let mut swaps = 0;
    sim.fail_when(move |call| {
        if call.op != Op::Swap {
            return None;
        }
        swaps += 1;
        (swaps == 2).then_some(std::io::ErrorKind::StorageFull)
    });
    let failed = doc.save(&t).unwrap_err();
    assert!(crate::save::displaced(&failed).is_some(), "{failed}");
    sim.stop_failing();
    assert_eq!(sim.file(&path).unwrap(), b"a\nmine\n", "pile's text is in the file");

    doc.save(&t).unwrap();
    assert_eq!(doc.text(), "theirs\na\nmine\n");
    assert_eq!(sim.file(&path).unwrap(), b"theirs\na\nmine\n");
    let id = doc::doc_id(&Page::whole(""), &path, &pile);
    let records = log::history(&pile.private(), W, &id).unwrap();
    assert!(
        records
            .iter()
            .any(|r| matches!(r, Record::Edit { src: Src::Ext, .. })),
        "recorded as a change from outside"
    );
}

/// As above, but keeping that write under its own name is refused too, so it's left in the save's
/// temp file, and the power goes before the page takes it in. Opening must not clear it away with
/// the temp files saves leave: it's kept beside the page and the window says where. A leftover
/// temp holding pile's own text still goes.
#[test]
fn another_apps_write_left_in_a_temp_file_by_a_crash_is_kept_on_opening() {
    use crate::disk::EntryOps;
    let script = plain("temp-kept", Vec::new(), Driver::Doc);
    let (sim, pile) = script.disk();
    let path = script.path(&pile);
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "mine\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    sim.put(&path, b"theirs\na\n");
    let mut swaps = 0;
    sim.fail_when(move |call| {
        if call.op == Op::Swap {
            swaps += 1;
        }
        let refused = (call.op == Op::Swap && swaps == 2) || (swaps >= 2 && call.op == Op::Rename);
        refused.then_some(std::io::ErrorKind::StorageFull)
    });
    let failed = doc.save(&t).unwrap_err();
    let left = crate::save::displaced(&failed).unwrap().to_owned();
    assert!(left.to_string_lossy().ends_with(".pile-tmp"), "{}", left.display());
    sim.stop_failing();
    // A temp of pile's own, as a save cut short leaves it.
    let own = path.with_file_name(".note.md.1-1.pile-tmp");
    sim.put(&own, b"a\nmine\n");
    drop(doc);
    let image = sim.image(|_, _| Survive::Kept);
    sim.reboot(&image);

    let (doc, opened) = Doc::open(path.clone(), &pile, &at(0, 2)).unwrap();
    let Opened::Kept { at: kept } = opened else {
        panic!("the window says where it's kept: {opened:?}");
    };
    assert_eq!(sim.file(&kept).unwrap(), b"theirs\na\n", "another app's text, kept");
    assert!(kept.to_string_lossy().ends_with(".pile-kept"));
    assert_eq!(doc.text(), "a\nmine\n");
    let names: Vec<String> = crate::disk::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| EntryOps::file_name(&entry).to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|name| name.ends_with(".pile-tmp")),
        "pile's own temp is gone: {names:?}"
    );
}

/// A save cut short after its swap leaves pile's text in the file with no `save` recorded; the
/// page is typed on, and a power cut keeps that file. Opening takes it as an earlier state of its
/// own history and saves forward from it: not as another app's change undoing the newer text.
#[test]
fn a_file_holding_an_earlier_state_of_its_history_is_recovered_forward() {
    let script = plain("older-own-state", Vec::new(), Driver::Doc);
    let (sim, pile) = script.disk();
    let path = script.path(&pile);
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "b\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    let mut swapped = false;
    sim.fail_when(move |call| {
        if call.op == Op::Swap && !swapped {
            swapped = true;
            return None;
        }
        (swapped && matches!(call.op, Op::Read | Op::Swap))
            .then_some(std::io::ErrorKind::StorageFull)
    });
    assert!(doc.save(&t).is_err());
    sim.stop_failing();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "c\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    doc.sync(&t).unwrap();
    drop(doc);
    // The power goes; the disk keeps everything, the swap included.
    let image = sim.image(|_, _| Survive::Kept);
    sim.reboot(&image);
    assert_eq!(sim.file(&path).unwrap(), b"a\nb\n", "an earlier state of the history");

    let (doc, opened) = Doc::open(path.clone(), &pile, &at(0, 2)).unwrap();
    assert_eq!(opened, Opened::Recovered);
    assert_eq!(doc.text(), "a\nb\nc\n", "the newer text stays");
    assert_eq!(sim.file(&path).unwrap(), b"a\nb\nc\n");
    let id = doc::doc_id(&Page::whole(""), &path, &pile);
    let records = log::history(&pile.private(), W, &id).unwrap();
    assert!(
        !records
            .iter()
            .any(|r| matches!(r, Record::Edit { src: Src::Ext, .. })),
        "nothing recorded as a change from outside"
    );
}

/// A note whose name is near the 255-byte limit (a long web clipping's) saves, and a temp file a
/// save of it left when the power went is found and cleared on opening.
#[test]
fn a_long_named_notes_leftover_temp_is_cleared_on_opening() {
    use crate::disk::EntryOps;
    let sim = Sim::new();
    let pile = PileDir::new(sim.root().join("pile"), W);
    pile.ensure().unwrap();
    let path = pile.root().join(format!("{}.md", "é".repeat(124)));
    sim.put(&path, b"a\n");
    sim.settle();
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    let end = doc.text().len();
    doc.apply(vec![(end, end, "b\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    doc.save(&t).unwrap();
    assert_eq!(sim.file(&path).unwrap(), b"a\nb\n");
    let end = doc.text().len();
    doc.apply(vec![(end, end, "c\n".to_owned()).into()], Src::Key, &t, &t)
        .unwrap();
    sim.cut_when(|step| {
        matches!(step.op, Op::Swap | Op::Rename) && step.path.to_string_lossy().ends_with(".pile-tmp")
    });
    assert!(doc.save(&t).is_err());
    drop(doc);
    let image = sim.image(|_, _| Survive::Kept);
    sim.reboot(&image);
    let temps = || -> Vec<String> {
        crate::disk::read_dir(path.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|entry| EntryOps::file_name(&entry).to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".pile-tmp"))
            .collect()
    };
    assert_eq!(temps().len(), 1, "the cut save left its temp");
    assert_eq!(crate::save::temps(&path).len(), 1, "and it's known as one");

    let (doc, _) = Doc::open(path.clone(), &pile, &at(0, 2)).unwrap();
    assert_eq!(doc.text(), "a\nb\nc\n");
    assert!(temps().is_empty(), "pile's own temp is gone");
}

// ---- G7: other apps --------------------------------------------------------------------------

/// How another app writes the file.
#[derive(Clone, Copy, Debug)]
enum Their {
    /// Over the same file (`echo … > file`).
    InPlace,
    /// A new file renamed over it, as most editors save.
    Replace,
}

const THEIRS: &str = "written by another app\n";

/// Whether another app's line, written just before step `k` of a save script, survives: in the
/// file after pile reopens it, or in the history as a state. `None` when the run took fewer than
/// `k` steps. Returns too the step it landed before.
fn outside_write_at(k: u64, their: Their, swap: bool) -> Option<(bool, Option<crate::disk::sim::Step>)> {
    let sim = if swap { Sim::new() } else { Sim::new().without_swap() };
    let pile = PileDir::new(sim.root().join("pile"), W);
    pile.ensure().unwrap();
    let path = pile.root().join("note.md");
    sim.put(&path, b"a\n");
    sim.settle();
    sim.crash();
    let wrote = Arc::new(Mutex::new(false));
    let (at_path, flag) = (path.clone(), wrote.clone());
    sim.before(k, move |app| {
        let now = app.read(&at_path).unwrap_or_default();
        let mut next = String::from_utf8(now).unwrap();
        next.push_str(THEIRS);
        match their {
            Their::InPlace => app.write_in_place(&at_path, next.as_bytes()).unwrap(),
            Their::Replace => app.replace(&at_path, next.as_bytes()).unwrap(),
        }
        *flag.lock().unwrap() = true;
    });
    let t = at(0, 1);
    let (mut doc, _) = Doc::open(path.clone(), &pile, &t).unwrap();
    for more in ["b\n", "c\n"] {
        let end = doc.text().len();
        doc.apply(vec![(end, end, more.to_owned()).into()], Src::Key, &t, &t)
            .unwrap();
        doc.save(&t).unwrap();
    }
    doc.close(&t).unwrap();
    if !*wrote.lock().unwrap() {
        return None;
    }
    let landed = sim.trace().into_iter().find(|s| s.n == k);
    // The next launch takes in whatever is there.
    let (mut doc, _) = Doc::open(path.clone(), &pile, &at(0, 2)).unwrap();
    doc.save(&at(0, 2)).unwrap();
    drop(doc);
    let id = doc::doc_id(&Page::whole(""), &path, &pile);
    let in_file = String::from_utf8(sim.file(&path).unwrap())
        .unwrap()
        .contains(THEIRS);
    let in_history = logged_states(&pile.private(), &id)
        .iter()
        .any(|state| state.contains(THEIRS));
    Some((in_file || in_history, landed))
}

#[test]
fn another_apps_write_between_any_two_steps_is_never_silently_lost() {
    for their in [Their::InPlace, Their::Replace] {
        let mut k = 0;
        while let Some((kept, landed)) = outside_write_at(k, their, true) {
            assert!(
                kept,
                "G7 outside_writes_never_silently_lost: {their:?} before step {k} ({landed:?}) \
                 is in neither the file nor the history"
            );
            k += 1;
        }
        assert!(k > 50, "{k} steps");
    }
}

#[test]
fn without_swapping_another_apps_write_is_lost_only_between_the_check_and_the_rename() {
    for their in [Their::InPlace, Their::Replace] {
        let mut lost = Vec::new();
        let mut k = 0;
        while let Some((kept, landed)) = outside_write_at(k, their, false) {
            if !kept {
                lost.push(landed);
            }
            k += 1;
        }
        assert!(
            !lost.is_empty(),
            "{their:?}: the window exists on such volumes, documented in `save::swap_in`"
        );
        for step in &lost {
            let step = step.as_ref().expect("a step of pile's");
            assert!(
                step.op == Op::Rename
                    && step.path.to_string_lossy().ends_with(".pile-tmp")
                    && step.to.as_ref().is_some_and(|to| to.ends_with("note.md")),
                "G7 outside_writes_never_silently_lost: {their:?} lost before {step:?}, outside \
                 the documented window (the rename after the check)"
            );
        }
    }
}
