// Benchmark 1, part 2: every manifest written is eventually listed by every active device.
//
// A device lists `m/` with the generation it last saw (`If-None-Match`); the server answers 304
// without touching the bucket when the generation hasn't moved and no change is pending
// (crates/pile-server/src/gateway.rs:260-270). A write under `m/` moves the generation after the
// bucket took it (gateway.rs:204-214). On Cloudflare the gateway runs in the Worker and the
// control plane in the Durable Object (DO): a DO reset doesn't stop a Worker's request.
//
//   DESIGN = "old":      before the review. The bucket write, then the generation's bump; if the
//                        bump is lost (the Worker out of time, the DO not answering, the client
//                        hanging up), other devices' listings answer 304 until something else
//                        moves it.
//   DESIGN = "built":    as built. The change is begun with the control plane (stored by the DO
//                        before it answers; if it can't be, the request fails before the bucket is
//                        touched) and finished after, whatever the bucket said; no 304 while one is
//                        pending; one pending past PENDING_GRACE is finished by the next request;
//                        a new instance finishes the stored ones at once (control.rs:155-212,
//                        doorbell.rs:104).
//   DESIGN = "proposed": "built" plus two changes this model points to: the bucket write has a
//                        deadline shorter than PENDING_GRACE (so a change is only finished early
//                        once its write is over), and a new instance keeps the stored changes
//                        pending (finished by the grace like any other) instead of finishing them.
module manifests {
  const DESIGN: str

  type Device = str
  // "A" writes; "B" and "C" read.
  pure val READERS = Set("B", "C")
  pure val MAX_WRITES = 2
  pure val MAX_RESETS = 1

  type Tag = { epoch: int, gen: int }
  pure val NO_TAG: Tag = { epoch: -1, gen: -1 }
  // A reader's request between its grant (control.auth) and its listing of the bucket.
  type Grant = { stage: str, tag: Tag, pending: bool }
  pure val IDLE: Grant = { stage: "idle", tag: NO_TAG, pending: false }

  var written: int              // manifests in the bucket (write-once)
  var live: bool                // a DO instance is running
  var resets: int
  var epoch: int                // every new instance is a new epoch (doorbell.rs:92-94)
  var gen: int                  // the generation, in the instance's memory
  var pending: Set[int]         // changes begun, not finished: in the instance's memory ...
  var stored: Set[int]          // ... and in the DO's storage (survives a reset)
  var wstage: str               // the writer's request (in the Worker): "idle" | "begun" | "put"
  var tag: Device -> Tag        // the generation each reader last listed at (its ETag)
  var seen: Device -> int       // how many manifests each reader has listed
  var grant: Device -> Grant

  action init = all {
    written' = 0, live' = true, resets' = 0, epoch' = 0, gen' = 0,
    pending' = Set(), stored' = Set(), wstage' = "idle",
    tag' = READERS.mapBy(_ => NO_TAG),
    seen' = READERS.mapBy(_ => 0),
    grant' = READERS.mapBy(_ => IDLE),
  }

  action readersKeep = all { tag' = tag, seen' = seen, grant' = grant }
  action serverKeep = all {
    written' = written, live' = live, resets' = resets, epoch' = epoch, gen' = gen,
    pending' = pending, stored' = stored, wstage' = wstage,
  }

  // Control::manifest_begin, stored before the DO answers. `ok`: storing worked.
  action begin(ok: bool): bool = all {
    DESIGN != "old", live, wstage == "idle", written < MAX_WRITES,
    pending' = if (ok) pending.union(Set(written + 1)) else pending,
    stored' = if (ok) stored.union(Set(written + 1)) else stored,
    wstage' = if (ok) "begun" else "idle",
    written' = written, live' = live, resets' = resets, epoch' = epoch, gen' = gen,
    readersKeep,
  }

  // The bucket write (put-if-absent, straight from the Worker). A refused write (412, an error)
  // only moves the generation, so it can't leave a manifest unseen; it's left out, which also
  // keeps the state space finite (refusals could repeat forever, each moving the generation).
  action write: bool = all {
    written < MAX_WRITES,
    if (DESIGN == "old") wstage == "idle" else wstage == "begun",
    written' = written + 1,
    wstage' = "put",
    live' = live, resets' = resets, epoch' = epoch, gen' = gen, pending' = pending, stored' = stored,
    readersKeep,
  }

  // manifests_changed after the write, whatever the bucket said. `arrives`: the call reached the
  // control plane (it wakes the DO if needed: `live` below, `load` is fair).
  action finish(arrives: bool): bool = all {
    live, wstage == "put",
    gen' = if (arrives) gen + 1 else gen,
    pending' = if (arrives) Set() else pending,
    stored' = if (arrives) Set() else stored,
    wstage' = "idle",
    written' = written, live' = live, resets' = resets, epoch' = epoch,
    readersKeep,
  }

  // A pending change older than PENDING_GRACE, finished by the next request (finish_stale,
  // control.rs:175-192). Time is abstracted: "built" may do it whenever one is pending, even
  // while its write is still on its way to the bucket (a slow upload); "proposed" only once the
  // write is over (its deadline is shorter than the grace).
  action finishStale = all {
    DESIGN != "old", live, pending != Set(),
    DESIGN == "built" or wstage != "begun",
    gen' = gen + 1, pending' = Set(), stored' = Set(),
    written' = written, live' = live, resets' = resets, epoch' = epoch, wstage' = wstage,
    readersKeep,
  }

  // The DO instance goes; the Worker's request in flight carries on.
  action reset = all {
    live, resets < MAX_RESETS,
    live' = false, resets' = resets + 1, pending' = Set(),
    written' = written, epoch' = epoch, gen' = gen, stored' = stored, wstage' = wstage,
    readersKeep,
  }

  // A new instance: a new epoch. "built": the stored changes finished at once
  // (restore_pending, control.rs:158-163); "proposed": kept pending.
  action load = all {
    not(live),
    live' = true, epoch' = epoch + 1,
    gen' = if (DESIGN == "built" and stored != Set()) 1 else 0,
    pending' = if (DESIGN == "proposed") stored else Set(),
    stored' = if (DESIGN == "proposed") stored else Set(),
    written' = written, resets' = resets, wstage' = wstage,
    readersKeep,
  }

  // A reader's listing, part 1: the control plane's grant (generation, anything pending).
  action ask(d: Device): bool = all {
    live, grant.get(d).stage == "idle",
    grant' = grant.set(d, { stage: "granted", tag: { epoch: epoch, gen: gen }, pending: pending != Set() }),
    tag' = tag, seen' = seen,
    serverKeep,
  }

  // Part 2: 304 if the device's ETag is the grant's generation and nothing is pending; else the
  // bucket is listed (whatever it holds now) and the ETag moves to the grant's generation.
  action listing(d: Device): bool = all {
    grant.get(d).stage == "granted",
    val g = grant.get(d)
    val notModified = not(g.pending) and tag.get(d) == g.tag
    all {
      seen' = if (notModified) seen else seen.set(d, written),
      tag' = if (notModified) tag else tag.set(d, g.tag),
      grant' = grant.set(d, IDLE),
    },
    serverKeep,
  }

  action step = any {
    nondet ok = Set(true, false).oneOf()
    any { begin(ok), write, finish(ok) },
    finishStale,
    reset,
    load,
    nondet d = READERS.oneOf()
    any { ask(d), listing(d) },
  }

  // For replaying against the native server (crates/pile-server-native: one process, so no DO
  // reset; `manifest_begin` can't fail there; a listing's grant and its bucket read back to
  // back): `quint run --step stepNative`.
  action listNow(d: Device): bool = all {
    live, grant.get(d).stage == "idle",
    val g = { epoch: epoch, gen: gen }
    val notModified = pending == Set() and tag.get(d) == g
    all {
      seen' = if (notModified) seen else seen.set(d, written),
      tag' = if (notModified) tag else tag.set(d, g),
      grant' = grant,
    },
    serverKeep,
  }

  action stepNative = any {
    nondet ok = Set(true, false).oneOf()
    any { begin(true), write, finish(ok) },
    finishStale,
    nondet d = READERS.oneOf()
    listNow(d),
  }

  // Readers keep looking (a timer: every 30 s or 5 min); a reset instance is started again by
  // the next request; a request in flight ends (answered or cut). Nothing forces resets, new
  // writes, stale-finishing, or a finishing call to arrive.
  val vars = (written, live, resets, epoch, gen, pending, stored, wstage, tag, seen, grant)
  temporal fairness = and {
    weakFair(ask("B"), vars), weakFair(listing("B"), vars),
    weakFair(ask("C"), vars), weakFair(listing("C"), vars),
    weakFair(load, vars),
    weakFair(write, vars),
    weakFair(finish(true) or finish(false), vars),
  }

  val allSeen: bool = READERS.forall(d => seen.get(d) == written)

  temporal EveryManifestSeen = fairness implies always(eventually(allSeen))

  // Expected to FAIL in every design: the fairness assumptions don't force a manifest to be
  // written, so TLC finds a fair behaviour where none is. That shows `fairness` is satisfiable,
  // and EveryManifestSeen passing isn't vacuous.
  temporal FairnessNotVacuous = fairness implies eventually(written > 0)

  // A safety shadow of the liveness bug, for the simulator and Apalache (which find and print
  // it as an ITF trace): a reader is stuck when its next listing answers 304 although the bucket
  // holds a manifest it hasn't listed, and nothing still on its way will move the generation.
  val NotStuck: bool = not(READERS.exists(d => and {
    live, wstage == "idle", pending == Set(),
    tag.get(d) == { epoch: epoch, gen: gen },
    seen.get(d) < written,
  }))

  // Sanity: a reader never has seen more than the bucket holds.
  val SeenInBucket: bool = READERS.forall(d => seen.get(d) <= written)
}

module manifestsOld {
  import manifests(DESIGN = "old").*
}

module manifestsBuilt {
  import manifests(DESIGN = "built").*
}

module manifestsProposed {
  import manifests(DESIGN = "proposed").*
}
