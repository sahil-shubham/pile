//! specs/sync_files.qnt's traces through the real pile-sync files (`pile_specs::sync_files`):
//! the real devices hold, record and publish what the model's did, at every step; and the
//! counterexamples of the designs that must fail, played through the real code, don't fail it.

use std::collections::{BTreeMap, BTreeSet};

use pile_specs::itf;
use pile_specs::sync_files::{Replay, rel};

/// Random runs of the model (two Macs and the iPhone, two paths, three contents: files saved,
/// removed and renamed, pushes and pulls cut part way, answers lost, fetches on the iPhone that
/// let other files go): the real code follows each, step by step. Then every device syncs until
/// nothing changes, and every version is on every device and they agree (G5, G4).
#[test]
fn the_real_sync_follows_the_model_through_files_faults_and_the_phone() {
    for trace in itf::numbered("sync", "files") {
        let (replay, last) = Replay::run(&trace);
        replay.settle();
        replay.holds_every_version(&last);
        replay.holds_agreement();
        replay.nothing_readable();
    }
}

/// The model's witnesses, as built: a conflict found and its copy made beside, the iPhone letting
/// fetched files go, a delete landing on another device. The real code follows each step by step,
/// then settles where the model says it would.
#[test]
fn the_real_sync_follows_a_conflict_a_let_go_and_a_delete() {
    for name in ["files-conflict", "files-let-go", "files-delete-lands"] {
        let (replay, last) = Replay::run(&itf::trace("sync", name));
        replay.settle();
        replay.holds_every_version(&last);
        replay.holds_agreement();
    }
}

/// Last writer wins by time (no copy beside): two devices change a file without seeing each
/// other's, and the earlier one's version is gone everywhere. The real code keeps it beside.
#[test]
fn two_versions_made_apart_both_arrive() {
    let (replay, last) = Replay::drive(&itf::trace("sync", "files-last-writer-wins"));
    replay.settle();
    replay.holds_every_version(&last);
}

/// `v` from what the device heard of: the iPhone saves over a file it never fetched, and its
/// version replaces the Mac's unseen. The real code takes the two as made apart.
#[test]
fn a_version_never_fetched_is_never_replaced() {
    let (replay, last) = Replay::drive(&itf::trace("sync", "files-heard-of"));
    replay.settle();
    replay.holds_every_version(&last);
}

/// A delete beats an edit made without seeing it: the edit is lost. The real code keeps the edit.
#[test]
fn an_edit_wins_over_a_delete_made_without_seeing_it() {
    let (replay, last) = Replay::drive(&itf::trace("sync", "files-delete-wins"));
    replay.settle();
    replay.holds_every_version(&last);
}

/// Each device keeps its own content in a conflict: the two never agree. The real code's devices
/// do.
#[test]
fn devices_that_find_a_conflict_agree_on_it() {
    let (replay, _) = Replay::drive(&itf::trace("sync", "files-own-wins"));
    replay.settle();
    replay.holds_agreement();
}

/// Letting go of a fetched file taken for a delete: the iPhone's push removes it everywhere. The
/// real code publishes no delete the user didn't make.
#[test]
fn letting_go_of_a_file_never_deletes_it() {
    let (replay, last) = Replay::drive(&itf::trace("sync", "files-evict-is-delete"));
    replay.settle();
    let mut removed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for x in last.vers.iter().filter(|x| x.c == 0) {
        removed.entry(x.id.0.clone()).or_default().insert(rel(&x.p));
    }
    replay.holds_no_delete_unasked(&removed);
}

/// The record before its parts: the parts' upload cut off, the record names bytes the bucket
/// hasn't got, and the file is removed. The real code publishes a record only after its parts.
#[test]
fn a_record_is_published_only_after_its_parts() {
    let (replay, last) = Replay::drive(&itf::trace("sync", "files-record-before-parts"));
    replay.holds_parts_named();
    replay.settle();
    replay.holds_parts_named();
    replay.holds_every_version(&last);
}
