//! `specs/save.qnt` against the real saving code: each trace's steps carried out by the real
//! `Doc` (`save` module) and `DocLog` (`roll` module) on pile-core's simulated disk
//! (`pile_core::disk::sim`), the power cut where the model cuts it, and what survives chosen as
//! the model chose it.
//!
//! For the built designs (`saveBuilt`, `rollBuilt`) the real code must take the model's steps in
//! the model's order, every item must be at the model's persistence level (not written, the OS's
//! cache, the drive's cache, the disk) when the power goes, and the disk the cut leaves and what
//! recovery makes of it must be the model's. For the older designs' counterexamples
//! (`saveBeforeWriteAhead`, `rollBeforeFix`), the same cut and the same survivors on the real
//! code must keep the claim the old design broke.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use jiff::Zoned;
use pile_core::disk::sim::{Op, Sim, Step as Call, Survive};
use pile_core::log::{self, DocLog, Record, Src};
use pile_core::{Doc, Page, PileDir, doc, edits};
use pile_specs::itf::{Step, load, numbered, trace};
use serde::Deserialize;

const W: &str = "01J9ZK3Q6V8M2T4N7R1B5C0D9E";
const OLD: &str = "old\n";
const NEW: &str = "old\nnew\n";

fn at(day: i8, minute: i8) -> Zoned {
    format!("2026-10-{:02}T09:{minute:02}[Asia/Kolkata]", 8 + day)
        .parse()
        .unwrap()
}

/// What a trace says the run was: what survived the cut (if the power was cut) and the model's
/// last state.
struct Run<S> {
    kept: Option<BTreeSet<String>>,
    last: S,
}

fn run_of<S>(steps: Vec<Step<S>>, kept_pick: &str) -> Run<S> {
    let mut kept = None;
    let mut last = None;
    for step in steps {
        if step.action == "crash" {
            let set = step.picks.get(kept_pick).expect("a crash picks what survives");
            kept = Some(
                set["#set"]
                    .as_array()
                    .expect("an ITF set")
                    .iter()
                    .map(|v| v.as_str().expect("an item").to_owned())
                    .collect(),
            );
        }
        last = Some(step.state);
    }
    Run {
        kept,
        last: last.expect("a trace has states"),
    }
}

/// The real steps (one of pile's filesystem calls each) that are the model's steps, in order,
/// named as the model names them; every other call is left out.
struct Events {
    named: Vec<(u64, &'static str)>,
}

impl Events {
    fn of(trace: &[Call], name: &mut dyn FnMut(&Call) -> Option<&'static str>) -> Events {
        Events {
            named: trace
                .iter()
                .filter_map(|call| name(call).map(|n| (call.n, n)))
                .collect(),
        }
    }

    fn names(&self) -> Vec<&'static str> {
        self.named.iter().map(|(_, n)| *n).collect()
    }

    fn step_of(&self, event: &str) -> Option<u64> {
        self.named.iter().find(|(_, n)| *n == event).map(|(s, _)| *s)
    }
}

/// An item's persistence level on the simulated disk, as the model numbers them: 0 not written,
/// 1 the OS's cache, 2 the drive's cache, 3 the disk.
fn level(sim: &Sim, made_at: Option<u64>) -> i64 {
    let Some(step) = made_at else { return 0 };
    match sim.unflushed().iter().find(|u| u.step == Some(step)) {
        Some(u) if u.in_drive => 2,
        Some(_) => 1,
        None => 3,
    }
}

/// Cuts the power before the first of the model's steps that comes after the real step the
/// model did last (`last`, `None`: before the first), counting with `name`.
fn cut_after(
    sim: &Sim,
    last: Option<&'static str>,
    mut name: impl FnMut(&Call) -> Option<&'static str> + Send + 'static,
) {
    let mut passed = last.is_none();
    sim.cut_when(move |call| match name(call) {
        Some(_) if passed => true,
        Some(event) => {
            passed = Some(event) == last;
            false
        }
        None => false,
    });
}

// ---- save --------------------------------------------------------------------------------------

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct Save {
    level: BTreeMap<String, i64>,
    pc: i64,
    acked: bool,
    crashed: bool,
    page: String,
    log_has_edit: bool,
    last_step: String,
}

/// The model's name for one of pile's calls while saving the page `page` (its temp files are
/// `.<name>.<process>-<count>.pile-tmp` beside it); the log's writes are the edit, then the
/// save record.
fn save_event(page: &Path) -> impl FnMut(&Call) -> Option<&'static str> + Send + 'static {
    let dir = page.parent().unwrap().to_owned();
    let temp = format!(".{}.", page.file_name().unwrap().to_string_lossy());
    let mut writes = 0;
    move |call| {
        let log = call.path.extension().is_some_and(|e| e == "log");
        let is_temp = call.path.parent() == Some(dir.as_path())
            && call.path.file_name().is_some_and(|n| {
                let n = n.to_string_lossy();
                n.starts_with(&temp) && n.ends_with(".pile-tmp")
            });
        match call.op {
            Op::Write if log => {
                writes += 1;
                Some(if writes == 1 { "appendEdit" } else { "appendSaved" })
            }
            Op::FullSync if log => Some("flushLog"),
            Op::Write if is_temp => Some("writeTemp"),
            Op::FullSync if is_temp => Some("syncTemp"),
            Op::Swap => Some("swap"),
            Op::FullSync if call.path == dir => Some("syncDir"),
            _ => None,
        }
    }
}

const SAVE_ITEMS: [(&str, &str); 4] = [
    ("edit", "appendEdit"),
    ("saved", "appendSaved"),
    ("temp", "writeTemp"),
    ("entry", "swap"),
];

/// What the real code did with the model's run: the page typed into and saved, the power cut
/// where the model cut it, and the disk it left. Returns the real steps the model names,
/// whether the save was acknowledged, the items' levels at the cut, and (after a cut) the page
/// and whether the log holds the edit, then the text recovery opens.
struct SaveReal {
    events: Vec<&'static str>,
    acked: bool,
    levels: BTreeMap<String, i64>,
    after: Option<(String, bool, String)>,
}

fn save_real(done: &[&'static str], kept: Option<&BTreeSet<String>>) -> SaveReal {
    let sim = Sim::new();
    let pile = PileDir::new(sim.root().join("pile"), W);
    pile.ensure().unwrap();
    let path = pile.root().join("note.md");
    sim.put(&path, OLD.as_bytes());
    sim.settle();
    sim.crash();
    let (mut page, _) = Doc::open(path.clone(), &pile, &at(0, 0)).unwrap();
    let from = sim.steps();
    if kept.is_some() {
        cut_after(&sim, done.last().copied(), save_event(&path));
    }
    // The run: typing, then a save (`Doc::save_unless_changed`), acknowledged when it returns.
    let t = at(0, 1);
    let end = page.text().len();
    let typed = page.apply(vec![(end, end, "new\n".to_owned()).into()], Src::Key, &t, &t);
    let acked = typed.is_ok() && page.save(&t).is_ok();
    drop(page);

    let calls: Vec<Call> = sim.trace().into_iter().filter(|c| c.n >= from).collect();
    let events = Events::of(&calls, &mut save_event(&path));
    let levels = SAVE_ITEMS
        .iter()
        .map(|(item, event)| ((*item).to_owned(), level(&sim, events.step_of(event))))
        .collect();
    let after = kept.map(|kept| {
        let item_of = |step: u64| {
            SAVE_ITEMS
                .iter()
                .find(|(_, event)| events.step_of(event) == Some(step))
                .map(|(item, _)| *item)
        };
        let image = sim.image(|_, u| match u.step.and_then(item_of) {
            Some(item) if kept.contains(item) => Survive::Kept,
            _ => Survive::Lost,
        });
        sim.reboot(&image);
        let page = match sim.file(&path).as_deref() {
            Some(b) if b == OLD.as_bytes() => "old",
            Some(b) if b == NEW.as_bytes() => "new",
            _ => "torn",
        };
        let id = doc::doc_id(&Page::whole(""), &path, &pile);
        let new = log::state_hash(NEW);
        let has_edit = log::history(&pile.private(), W, &id)
            .unwrap()
            .iter()
            .any(|r| matches!(r, Record::Edit { h, .. } if *h == new));
        let (reopened, _) = Doc::open(path.clone(), &pile, &at(0, 5)).unwrap();
        (page.to_owned(), has_edit, reopened.text())
    });
    SaveReal {
        events: events.names(),
        acked,
        levels,
        after,
    }
}

/// The model's steps that touch the disk (all but `ack`), in order.
fn on_disk(steps: &[Step<Save>]) -> Vec<&'static str> {
    steps
        .iter()
        .filter(|s| s.action == "advance")
        .map(|s| s.state.last_step.as_str())
        .filter(|s| *s != "ack")
        .map(|s| match s {
            "appendEdit" => "appendEdit",
            "appendSaved" => "appendSaved",
            "flushLog" => "flushLog",
            "writeTemp" => "writeTemp",
            "syncTemp" => "syncTemp",
            "swap" => "swap",
            "syncDir" => "syncDir",
            "fsyncDir" => "fsyncDir",
            other => panic!("a step the replay doesn't know: {other}"),
        })
        .collect()
}

#[test]
fn saving_follows_the_model_step_by_step_through_power_cuts() {
    let built = [
        "appendEdit",
        "flushLog",
        "writeTemp",
        "syncTemp",
        "swap",
        "syncDir",
        "appendSaved",
    ];
    let mut crashes = 0;
    for path in numbered("save", "save-built") {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let steps: Vec<Step<Save>> = load(&path);
        let done = on_disk(&steps);
        let run = run_of(steps, "kept");
        let model = &run.last;
        let real = save_real(&done, run.kept.as_ref());
        // Without a cut, the whole save: the real code takes the model's steps, in order.
        let expected: &[&str] = if run.kept.is_some() { &done } else { &built };
        assert_eq!(real.events, expected, "{name}: the real steps aren't the model's");
        assert_eq!(&real.levels, &model.level, "{name}: persistence levels at the cut");
        if model.acked {
            assert!(real.acked, "{name}: the model acknowledged the save, the real code didn't");
        }
        let Some((page, has_edit, recovered)) = real.after else { continue };
        crashes += 1;
        assert_eq!(page, model.page, "{name}: the page after the cut");
        assert_eq!(has_edit, model.log_has_edit, "{name}: the log after the cut");
        let recovered_new = model.log_has_edit || model.page == "new";
        assert_eq!(
            recovered == NEW,
            recovered_new,
            "{name}: recovery opened {recovered:?}; the model recovers the new text: {recovered_new}"
        );
        // The claims, on the real code.
        assert!(page != "torn", "{name}: OldOrNew");
        assert!(page != "new" || has_edit, "{name}: G2 WriteAhead");
        assert!(!real.acked || recovered == NEW, "{name}: G1 AckedKept");
    }
    assert!(crashes > 0, "no trace cut the power");
}

#[test]
fn the_old_save_orders_counterexample_does_not_break_the_real_code() {
    let path = trace("save", "save-before-write-ahead");
    let steps: Vec<Step<Save>> = load(&path);
    let done = on_disk(&steps);
    let run = run_of(steps, "kept");
    let model = &run.last;
    assert!(
        model.page == "new" && !model.log_has_edit,
        "the counterexample breaks WriteAhead in the model"
    );
    let real = save_real(&done, run.kept.as_ref());
    let (page, has_edit, recovered) = real.after.expect("the counterexample cuts the power");
    assert_eq!(page, "new", "the same swap survives on the real disk");
    assert!(has_edit, "G2 WriteAhead: the real code flushed the edit before the swap");
    assert_eq!(recovered, NEW);
}

// ---- roll --------------------------------------------------------------------------------------

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
struct Roll {
    level: BTreeMap<String, i64>,
    pc: i64,
    acked: bool,
    crashed: bool,
    kept: BTreeSet<String>,
    last_step: String,
}

/// The model's name for one of pile's calls while the log rolls from `day1`'s segment to
/// `day2`'s: the old segment's write and flush, the new one's making, its snap, the edit after
/// it, and its flush.
fn roll_event(day1: &Path, day2: &Path) -> impl FnMut(&Call) -> Option<&'static str> + Send + 'static {
    let (day1, day2) = (day1.to_owned(), day2.to_owned());
    let mut writes = 0;
    move |call| match call.op {
        Op::Write if call.path == day1 => Some("appendTail"),
        Op::FullSync if call.path == day1 => Some("flushOld"),
        Op::Open if call.path == day2 && writes == 0 => Some("makeSegment"),
        Op::Write if call.path == day2 => {
            writes += 1;
            Some(if writes == 1 { "writeSnap" } else { "appendNext" })
        }
        Op::FullSync if call.path == day2 => Some("flushNew"),
        _ => None,
    }
}

const ROLL_ITEMS: [(&str, &str); 4] = [
    ("tail", "appendTail"),
    ("name", "makeSegment"),
    ("snap", "writeSnap"),
    ("next", "appendNext"),
];

#[test]
fn a_new_days_segment_follows_the_model_step_by_step_through_power_cuts() {
    let built = [
        "appendTail",
        "flushOld",
        "makeSegment",
        "writeSnap",
        "appendNext",
        "flushNew",
    ];
    let mut paths = numbered("save", "roll-built");
    let counterexample = trace("save", "roll-before-fix");
    paths.push(counterexample.clone());
    let mut crashes = 0;
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let old_design = path == counterexample;
        let steps: Vec<Step<Roll>> = load(&path);
        let done: Vec<&'static str> = steps
            .iter()
            .filter(|s| s.action == "advance" && s.state.last_step != "ack")
            .map(|s| *built.iter().find(|b| **b == s.state.last_step).expect("a roll step"))
            .collect();
        let run = run_of(steps, "chosen");
        let model = &run.last;

        let sim = Sim::new();
        let private = sim.root().join("pile/.pile");
        let page = sim.root().join("pile/days/2026-10-08.md");
        let segments = private.join("log/doc").join(W);
        let (day1, day2) = (segments.join("2026-10-08.log"), segments.join("2026-10-09.log"));
        let (mut log, _) = DocLog::open(&private, W, "doc", &page, &at(0, 0)).unwrap();
        log.sync().unwrap();
        let from = sim.steps();
        if run.kept.is_some() {
            cut_after(&sim, done.last().copied(), roll_event(&day1, &day2));
        }
        // The run: typing on the first day (unflushed), then on the next (a new segment), then
        // a flush (`DocLog::sync`), acknowledged when it returns.
        let acked = log.record("tail", Src::Key, &at(0, 1), &at(0, 1)).is_ok()
            && log.record("tail next", Src::Key, &at(1, 0), &at(1, 0)).is_ok()
            && log.sync().is_ok();
        drop(log);
        let calls: Vec<Call> = sim.trace().into_iter().filter(|c| c.n >= from).collect();
        let events = Events::of(&calls, &mut roll_event(&day1, &day2));
        if !old_design {
            let expected: &[&str] = if run.kept.is_some() { &done } else { &built };
            assert_eq!(events.names(), expected, "{name}: the real steps aren't the model's");
            let levels: BTreeMap<String, i64> = ROLL_ITEMS
                .iter()
                .map(|(item, event)| ((*item).to_owned(), level(&sim, events.step_of(event))))
                .collect();
            assert_eq!(levels, model.level, "{name}: persistence levels at the cut");
            if model.acked {
                assert!(acked, "{name}: the model acknowledged the flush, the real code didn't");
            }
        }
        let Some(kept) = &run.kept else { continue };
        crashes += 1;
        let item_of = |step: u64| {
            ROLL_ITEMS
                .iter()
                .find(|(_, event)| events.step_of(event) == Some(step))
                .map(|(item, _)| *item)
        };
        let image = sim.image(|_, u| match u.step.and_then(item_of) {
            Some(item) if kept.contains(item) => Survive::Kept,
            _ => Survive::Lost,
        });
        sim.reboot(&image);
        let records = |path: &PathBuf| log::records_in(&sim.file(path).unwrap_or_default());
        let (old, new) = (records(&day1), records(&day2));
        let mut real_kept = BTreeSet::new();
        let edit_with = |records: &[Record], text: &str| {
            let h = log::state_hash(text);
            records
                .iter()
                .any(|r| matches!(r, Record::Edit { h: at, .. } if *at == h))
        };
        if edit_with(&old, "tail") {
            real_kept.insert("tail".to_owned());
        }
        if sim.file(&day2).is_some() {
            real_kept.insert("name".to_owned());
        }
        if new.iter().any(|r| matches!(r, Record::Snap { .. })) {
            real_kept.insert("snap".to_owned());
        }
        if edit_with(&new, "tail next") {
            real_kept.insert("next".to_owned());
        }
        if !old_design {
            assert_eq!(real_kept, model.kept, "{name}: what the cut left");
        } else {
            assert!(
                model.kept.contains("snap") && !model.kept.contains("tail"),
                "the counterexample breaks NoGap in the model"
            );
        }
        // The claims, on the real code: no gap (G5's ground), and recovery merges.
        assert!(
            !real_kept.contains("snap") || real_kept.contains("tail"),
            "{name}: G5 NoGap: the new segment survived without the old one's last edit"
        );
        let (reopened, _) = DocLog::open(&private, W, "doc", &page, &at(1, 5)).unwrap();
        drop(reopened);
        let problems = edits::history(&private, "doc").unwrap().problems;
        assert!(problems.is_empty(), "{name}: G5 history_stays_mergeable: {problems:?}");
    }
    assert!(crashes > 0, "no trace cut the power");
}
