//! specs/sync.qnt's traces through the real pile-sync (`pile_specs::sync`): the real devices
//! publish, take in and answer what the model's did, at every step.

use pile_specs::itf;
use pile_specs::sync::Replay;

/// Random runs of the model's `stepReplay` (writing, pushes and pulls cut off or killed part way,
/// requests held back and landing late or never, manifests rolled back or written over, a copy of
/// A syncing as A): the real code follows each, step by step.
#[test]
fn the_real_sync_follows_the_model_through_faults_and_a_copy() {
    for trace in itf::numbered("sync", "sync-replay") {
        Replay::run(&trace, 0);
    }
}

/// Random runs of `stepDelta`: A (a newer build, with pages enough that its changes go as deltas)
/// and B (an older one) meeting, A coming down to B's format, both writing. The real code sends a
/// delta or a full manifest where the model does, never a delta on a base B can't read (FormatRule).
#[test]
fn the_real_sync_follows_the_model_through_formats_and_deltas() {
    for trace in itf::numbered("sync", "sync-format") {
        Replay::run(&trace, 40);
    }
}

/// The model's witness of an older build taking a delta (NoDeltaTakenByOlderBuild's
/// counterexample): A publishes in the newer format, comes down to B's on seeing it, then sends
/// deltas, and B takes them all. Before the fix (`specs/sync.qnt`, FormatRule) the real code sent
/// the first of those on A's newer base, and B took nothing.
#[test]
fn an_older_build_takes_the_deltas_of_a_device_come_down_to_its_format() {
    Replay::run(&itf::trace("sync", "sync-format-delta"), 40);
}
