// Benchmark 1, part 1: once a removal is acknowledged, that device is never let in again.
//
// pile-server keeps the device list as write-once notes in the bucket (R2, `s/`). On Cloudflare
// the Durable Object (DO) keeps a copy of the notes in its own storage and the registry in
// memory (crates/pile-server-worker/src/doorbell.rs:83-117, 149-180). Two stores, written one
// after the other, and an instance that can be reset between any two steps.
//
//   FIXED = false: before the review. The removal note goes to R2, then to the DO's copy; a
//                  failed copy is only logged and the removal is acknowledged anyway. A fresh
//                  instance loads its own copy whenever it isn't empty, never re-reading R2.
//   FIXED = true:  as built. A fresh instance rebuilds from R2's listing
//                  (LocalControl::load_reconciled, crates/pile-server/src/control.rs:106-120);
//                  a request whose copy can't be stored fails with 503 (doorbell.rs:240-242).
module registry {
  const FIXED: bool

  type Device = str
  // A note in `s/`: "join" (the device joined) or "rm" (registry.rs:598, `s/r/<device>.json`).
  type Note = { kind: str, device: Device }
  // The one removal request in flight: "none", or "written" (R2 holds its note; nothing answered).
  type Req = { stage: str, by: Device, target: Device }

  pure val DEVICES = Set("A", "B", "C")
  pure val JOINS = DEVICES.map(d => { kind: "join", device: d })
  pure def rm(d: Device): Note = { kind: "rm", device: d }
  pure val NO_REQ: Req = { stage: "none", by: "", target: "" }
  pure val NO_AUTH = { device: "", granted: false }

  // Whether `notes` say `d` is one of the pile's and not removed (Registry::is_active).
  pure def isActive(notes: Set[Note], d: Device): bool =
    notes.contains({ kind: "join", device: d }) and not(notes.contains(rm(d)))

  var r2: Set[Note]         // the bucket's `s/`: write-once, never deleted
  var copy: Set[Note]       // the DO's copy in its own storage (survives resets)
  var live: bool            // an instance is running, its registry loaded
  var mem: Set[Note]        // that instance's registry, in memory
  var req: Req
  var acked: Set[Device]    // removals the removing device was told succeeded
  var lastAuth: { device: Device, granted: bool }   // the latest request's answer, for traces

  // What a fresh instance loads.
  def loaded: Set[Note] =
    if (FIXED)
      // load_reconciled: every note R2 lists, the copy's bytes where it has them; a note only
      // in the copy is dropped (R2 is written first, so it was never written).
      copy.intersect(r2).union(r2.exclude(copy))
    else if (copy.size() > 0) copy
    else r2

  action init = all {
    r2' = JOINS,
    copy' = JOINS,
    live' = true,
    mem' = JOINS,
    req' = NO_REQ,
    acked' = Set(),
    lastAuth' = { device: "", granted: false },
  }

  // A device asks to remove another; the note goes to R2 first and into memory
  // (Registry::remove → Registry::write, registry.rs:592-604).
  action removeWrite(by: Device, target: Device): bool = all {
    live,
    req.stage == "none",
    by != target,
    isActive(mem, by),
    isActive(mem, target),
    r2' = r2.union(Set(rm(target))),
    mem' = mem.union(Set(rm(target))),
    req' = { stage: "written", by: by, target: target },
    copy' = copy, live' = live, acked' = acked, lastAuth' = NO_AUTH,
  }

  // The DO stores its copy, then answers. `copied`: whether storing worked.
  action answer(copied: bool): bool = all {
    live,
    req.stage == "written",
    copy' = if (copied) copy.union(Set(rm(req.target))) else copy,
    // Before: acknowledged either way (the failure only logged). Fixed: a 503 unless stored.
    acked' = if (copied or not(FIXED)) acked.union(Set(req.target)) else acked,
    req' = NO_REQ,
    r2' = r2, live' = live, mem' = mem, lastAuth' = NO_AUTH,
  }

  // The instance goes away (reset, eviction, a panic resetting the wasm instance): memory and
  // the request in flight are gone, both stores stay. Its client sees an error, not a success.
  action reset = all {
    live,
    live' = false,
    mem' = Set(),
    req' = NO_REQ,
    r2' = r2, copy' = copy, acked' = acked, lastAuth' = NO_AUTH,
  }

  // A fresh instance loads before any request is let in (block_concurrency_while, doorbell.rs:205)
  // and, fixed, stores its copy as R2 says (keep, doorbell.rs:115).
  action load = all {
    not(live),
    live' = true,
    mem' = loaded,
    copy' = if (FIXED) loaded else copy,
    r2' = r2, req' = req, acked' = acked, lastAuth' = NO_AUTH,
  }

  // A signed request from `d`: let in or refused (Registry::auth → active, registry.rs:342-344).
  action auth(d: Device): bool = all {
    live,
    lastAuth' = { device: d, granted: isActive(mem, d) },
    r2' = r2, copy' = copy, live' = live, mem' = mem, req' = req, acked' = acked,
  }

  action step = any {
    nondet by = DEVICES.oneOf()
    nondet target = DEVICES.oneOf()
    removeWrite(by, target),
    nondet copied = Set(true, false).oneOf()
    answer(copied),
    reset,
    load,
    nondet d = DEVICES.oneOf()
    auth(d),
  }

  // The property: a device whose removal was acknowledged is refused by any running instance.
  val RemovedStaysOut: bool = acked.forall(d => not(live and isActive(mem, d)))

  // The same, as observed by a request: no request from an acknowledged-removed device is let in.
  val NoRemovedLetIn: bool = not(lastAuth.granted and acked.contains(lastAuth.device))

  // Stronger: a removal the bucket holds is never undone, acknowledged or not (the old design's
  // reset between the two writes: the remover saw an error, and the device was back in).
  val BucketIsTruth: bool = DEVICES.forall(d => r2.contains(rm(d)) implies not(live and isActive(mem, d)))

  // An inductive invariant for the fixed design: true initially and kept by every step, from
  // any state satisfying it (not only reachable ones), so RemovedStaysOut holds for runs of any
  // length (`quint verify --inductive-invariant IndInv`, Apalache). Three devices, still.
  pure val NOTES = JOINS.union(DEVICES.map(d => rm(d)))
  pure val REQS = Set(NO_REQ).union(tuples(DEVICES, DEVICES).map(((b, t)) => { stage: "written", by: b, target: t }))
  pure val AUTHS = Set(NO_AUTH).union(tuples(DEVICES, Set(true, false)).map(((d, g)) => { device: d, granted: g }))
  val IndInv: bool = and {
    // Apalache reads an inductive invariant as a start state: every variable bound first.
    r2.in(NOTES.powerset()), copy.in(NOTES.powerset()), mem.in(NOTES.powerset()),
    live.in(Set(true, false)), acked.in(DEVICES.powerset()), req.in(REQS), lastAuth.in(AUTHS),
    JOINS.subseteq(r2),
    acked.forall(d => r2.contains(rm(d))),
    live implies mem == r2,
    not(live) implies mem == Set(),
    req.stage == "written" implies (live and r2.contains(rm(req.target))),
    lastAuth.granted implies not(acked.contains(lastAuth.device)),
  }
}

module registryOld {
  import registry(FIXED = false).*
}

module registryFixed {
  import registry(FIXED = true).*
}
