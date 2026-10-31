// pile's sync server (crates/pile-server, run natively or as a Cloudflare Worker with a Durable
// Object): the design as built, as six models, each with the server's claims about it and the
// older designs it replaced. specs/README.md lists every check and what it shows.
//
//   registry          S1  a removed device is never let in again
//   invites           S2  an invite makes one device, and a guesser gets MISSES tries
//   confidentiality   S3  the server never holds the pile's key, an invite's secret or any text
//   manifests         S4  every manifest change is eventually listed by every device that keeps
//                         listing (G5's part on the server)
//   uploads           S5  a slow upload by an active device eventually lands; a request sent
//                         again changes nothing, across Durable Object wakes too
//   shares            S6  a shared page exposes nothing outside its share, and a share taken
//                         down is never served again
//
// Each design switch is a constant; the modules at the end are the instances checked.

// S1. The device list lives in two stores: write-once notes in the bucket (R2, `s/`), and on
// Cloudflare the Durable Object's copy of them in its own storage, with the registry in memory
// (crates/pile-server-worker/src/doorbell.rs). An instance can be reset between any two steps,
// and a bucket write it sent can land after it's gone.
module registry {
  // Before the review: a fresh instance loads its own copy whenever it isn't empty, never
  // re-reading the bucket. Built: it rebuilds from the bucket's listing, reading only the notes
  // its copy lacks (LocalControl::load_reconciled, crates/pile-server/src/control.rs:134).
  const LOAD_FROM_COPY: bool
  // Before the review: a removal is acknowledged though its copy wasn't stored (the failure
  // only logged). Built: every request is answered only once the copy holds what it changed,
  // and fails with 503 if it can't be stored (doorbell.rs:241-243).
  const ACK_ON_COPY_FAILURE: bool

  type Device = str
  // A note in `s/`: "join" (the device joined) or "rm" (`s/r/<device>.json`, registry.rs:598).
  type Note = { kind: str, device: Device }
  // The one removal request in flight: "none", or "written" (the bucket and memory hold its
  // note; nothing answered yet).
  type Req = { stage: str, by: Device, target: Device }
  type Auth = { device: Device, granted: bool }

  pure val DEVICES = Set("A", "B", "C")
  pure val JOINS = DEVICES.map(d => { kind: "join", device: d })
  pure def rm(d: Device): Note = { kind: "rm", device: d }
  pure val NO_REQ: Req = { stage: "none", by: "", target: "" }
  pure val NO_AUTH: Auth = { device: "", granted: false }

  // Whether `notes` say `d` is one of the pile's and not removed (Registry::is_active).
  pure def isActive(notes: Set[Note], d: Device): bool =
    notes.contains({ kind: "join", device: d }) and not(notes.contains(rm(d)))

  var r2: Set[Note]          // the bucket's `s/`: write-once, never deleted
  var copy: Set[Note]        // the Durable Object's copy (survives resets)
  var live: bool             // an instance is running, its registry loaded
  var mem: Set[Note]         // that instance's registry
  var req: Req
  var acked: Set[Device]     // removals the removing device was told succeeded
  var lastAuth: Auth         // the latest request's answer
  var late: Set[Note]        // notes sent to the bucket by an instance that went away first
  var loadedFrom: Set[Note]  // the bucket's `s/` as the running instance listed it

  // What a fresh instance loads. Built: every note the bucket lists (the copy's bytes where it
  // has them); a note only in the copy is dropped, since the bucket is written first.
  def loaded: Set[Note] = if (LOAD_FROM_COPY and copy.size() > 0) copy else r2

  action init = all {
    r2' = JOINS, copy' = JOINS, live' = true, mem' = JOINS, req' = NO_REQ, acked' = Set(),
    lastAuth' = NO_AUTH, late' = Set(), loadedFrom' = JOINS,
  }

  // A device asks to remove another (Registry::remove → Registry::write, registry.rs:592,
  // :293): the note goes to the bucket (put-if-absent; if it's there already, what's there is
  // read back) and then into memory.
  action removeWrite(by: Device, target: Device): bool = all {
    live, req.stage == "none", by != target, isActive(mem, by), isActive(mem, target),
    r2' = r2.union(Set(rm(target))),
    mem' = mem.union(Set(rm(target))),
    req' = { stage: "written", by: by, target: target },
    copy' = copy, live' = live, acked' = acked, lastAuth' = NO_AUTH, late' = late, loadedFrom' = loadedFrom,
  }

  // The same request, cut while its bucket write is on its way: the instance goes (reset,
  // eviction, a panic), the write may still land. The remover sees an error.
  action removeCut(by: Device, target: Device): bool = all {
    live, req.stage == "none", by != target, isActive(mem, by), isActive(mem, target),
    late' = late.union(Set(rm(target))),
    live' = false, mem' = Set(), req' = NO_REQ,
    r2' = r2, copy' = copy, acked' = acked, lastAuth' = NO_AUTH, loadedFrom' = loadedFrom,
  }

  // A write from an instance that's gone lands in the bucket.
  action lateLands(n: Note): bool = all {
    late.contains(n),
    r2' = r2.union(Set(n)), late' = late.exclude(Set(n)),
    copy' = copy, live' = live, mem' = mem, req' = req, acked' = acked, lastAuth' = NO_AUTH, loadedFrom' = loadedFrom,
  }

  // The Durable Object stores its copy (`keep`, doorbell.rs:150), then answers. `copied`:
  // whether storing worked.
  action answer(copied: bool): bool = all {
    live, req.stage == "written",
    copy' = if (copied) mem else copy,
    acked' = if (copied or ACK_ON_COPY_FAILURE) acked.union(Set(req.target)) else acked,
    req' = NO_REQ,
    r2' = r2, live' = live, mem' = mem, lastAuth' = NO_AUTH, late' = late, loadedFrom' = loadedFrom,
  }

  // The instance goes away: memory and the request in flight are gone (its client sees an
  // error), both stores stay.
  action reset = all {
    live,
    live' = false, mem' = Set(), req' = NO_REQ,
    r2' = r2, copy' = copy, acked' = acked, lastAuth' = NO_AUTH, late' = late, loadedFrom' = loadedFrom,
  }

  // A fresh instance loads before any request is let in (block_concurrency_while,
  // doorbell.rs:206) and stores its copy as it loaded it (`keep`, doorbell.rs:116).
  action load = all {
    not(live),
    live' = true, mem' = loaded, copy' = loaded, loadedFrom' = r2,
    r2' = r2, req' = req, acked' = acked, lastAuth' = NO_AUTH, late' = late,
  }

  // A signed request from `d`: let in or refused (Registry::auth → active, registry.rs:342).
  action auth(d: Device): bool = all {
    live,
    lastAuth' = { device: d, granted: isActive(mem, d) },
    r2' = r2, copy' = copy, live' = live, mem' = mem, req' = req, acked' = acked, late' = late, loadedFrom' = loadedFrom,
  }

  action step = any {
    nondet by = DEVICES.oneOf()
    nondet target = DEVICES.oneOf()
    any { removeWrite(by, target), removeCut(by, target) },
    nondet copied = Set(true, false).oneOf()
    answer(copied),
    reset,
    load,
    nondet d = DEVICES.oneOf()
    any { auth(d), lateLands(rm(d)) },
  }

  // S1 (the claim): a device whose removal was acknowledged is refused by every instance, from
  // then on.
  val RemovedStaysOut: bool = acked.forall(d => not(live and isActive(mem, d)))

  // S1 as a request sees it: no request from a device whose removal was acknowledged is let in.
  val NoRemovedLetIn: bool = not(lastAuth.granted and acked.contains(lastAuth.device))

  // S1a: an acknowledged removal is in both stores: the answer waits for the copy.
  val AckedIsStored: bool = acked.forall(d => r2.contains(rm(d)) and copy.contains(rm(d)))

  // S1b: a removal the bucket held when an instance loaded is in force in it, acknowledged or
  // not (a remover that saw an error still removed the device).
  val LoadedIsInForce: bool = live implies DEVICES.forall(d => loadedFrom.contains(rm(d)) implies not(isActive(mem, d)))

  // Not claimed, and checked to FAIL on the design as built (a known gap): a removal the bucket
  // holds is in force at once. A removal whose bucket write lands after a fresh instance listed
  // the bucket isn't in force in that instance until the removal is sent again or the next
  // instance loads; its remover was told it failed.
  val BucketIsTruth: bool = DEVICES.forall(d => r2.contains(rm(d)) implies not(live and isActive(mem, d)))

  // For runs of any length (design as built): true initially and kept by every step from any
  // state satisfying it, so RemovedStaysOut, AckedIsStored and LoadedIsInForce hold however long
  // the run (`quint verify --inductive-invariant IndInv`, Apalache). Three devices.
  pure val NOTES = JOINS.union(DEVICES.map(d => rm(d)))
  pure val REQS = Set(NO_REQ).union(tuples(DEVICES, DEVICES).map(((b, t)) => { stage: "written", by: b, target: t }))
  pure val AUTHS = Set(NO_AUTH).union(tuples(DEVICES, Set(true, false)).map(((d, g)) => { device: d, granted: g }))
  val IndInv: bool = and {
    // Apalache reads an inductive invariant as a start state: every variable bound first.
    r2.in(NOTES.powerset()), copy.in(NOTES.powerset()), mem.in(NOTES.powerset()),
    late.in(NOTES.powerset()), loadedFrom.in(NOTES.powerset()),
    live.in(Set(true, false)), acked.in(DEVICES.powerset()), req.in(REQS), lastAuth.in(AUTHS),
    JOINS.subseteq(r2),
    loadedFrom.subseteq(r2),
    late.forall(n => n.kind == "rm"),
    acked.forall(d => r2.contains(rm(d)) and copy.contains(rm(d))),
    live implies (loadedFrom.subseteq(mem) and mem.subseteq(r2) and JOINS.subseteq(mem)),
    live implies acked.forall(d => mem.contains(rm(d))),
    not(live) implies (mem == Set() and req == NO_REQ),
    req.stage == "written" implies (live and mem.contains(rm(req.target))),
    lastAuth.granted implies not(acked.contains(lastAuth.device)),
  }
}

// S2. One invite, made by device "A", through the real join (Registry::join, :confirm,
// :join_status, registry.rs:442-570). "N" and "M" both read its code (a code seen by two
// people); "X" didn't, so its proof is never right. The notes are write-once in the bucket; an
// instance can be reset, and a bucket write it sent can land after it's gone.
module invites {
  // Built: the claim is written put-if-absent (`If-None-Match: *`) and the winner is whoever's
  // claim the bucket holds (registry.rs:481-485). BLIND_CLAIM: written over whatever is there,
  // the writer taking itself for the winner.
  const BLIND_CLAIM: bool
  // Built: each wrong proof is a note in the bucket (`.miss.<n>`, registry.rs:472).
  // MISSES_IN_MEMORY: counted in the instance's memory only.
  const MISSES_IN_MEMORY: bool

  type Device = str
  pure val HOLDERS = Set("N", "M")
  pure val GUESSER = "X"
  pure val JOINERS = HOLDERS.union(Set(GUESSER))
  pure val MISSES = 5 // invite::MISSES

  // The invite's notes: its claim ("" for none), its confirmation, its wrong proofs.
  type Notes = { claim: str, confirmed: bool, misses: Set[int] }
  pure val NO_NOTES: Notes = { claim: "", confirmed: false, misses: Set() }
  // A note on its way to the bucket: "claim" by `device`, "confirm", or the `n`th "miss".
  type Late = { kind: str, device: Device, n: int }

  var r2: Notes
  var mem: Notes              // the running instance's (NO_NOTES while none runs)
  var live: bool
  var late: Set[Late]
  var told: Device -> str     // what each device trying the invite was last answered
  var wrongs: int             // wrong proofs the guesser was answered for ("wrong-proof", or "dead" for the last)
  var joined: Set[Device]     // devices ever told they're the pile's (Active)

  // The bucket after `l` lands: put-if-absent, except a blind claim.
  def landed(n: Notes, l: Late): Notes =
    if (l.kind == "claim") { ...n, claim: if (BLIND_CLAIM or n.claim == "") l.device else n.claim }
    else if (l.kind == "confirm") { ...n, confirmed: true }
    else { ...n, misses: n.misses.union(Set(l.n)) }

  // A note `l` written by the running instance: the bucket takes it (or keeps what it has),
  // and memory takes that one note as the bucket then holds it (Registry::write reads back a
  // name that was taken; a blind writer keeps its own).
  def write(l: Late): (Notes, Notes) =
    if (l.kind == "miss" and MISSES_IN_MEMORY) (r2, landed(mem, l))
    else
      val there = landed(r2, l)
      val mine =
        if (l.kind == "claim") { ...mem, claim: if (BLIND_CLAIM) l.device else there.claim }
        else if (l.kind == "confirm") { ...mem, confirmed: true }
        else { ...mem, misses: mem.misses.union(Set(l.n)) }
      (there, mine)

  action init = all {
    r2' = NO_NOTES, mem' = NO_NOTES, live' = true, late' = Set(),
    told' = JOINERS.mapBy(_ => "nothing"), wrongs' = 0, joined' = Set(),
  }

  // `d` joins (`POST /v1/join`). `cut`: the instance goes while the note it writes is on its way.
  action join(d: Device, cut: bool): bool = all {
    live, wrongs <= MISSES,
    val claimed = mem.claim != ""
    val dead = mem.misses.size() >= MISSES
    val note: Late =
      if (d == GUESSER) { kind: "miss", device: d, n: mem.misses.size() + 1 }
      else { kind: "claim", device: d, n: 0 }
    if (claimed or dead) all {
      // Answered from memory, nothing written: its own claim again, someone else's, or dead.
      told' = told.set(d, if (mem.claim == d) (if (mem.confirmed) "active" else "pending")
                          else if (claimed) "used" else "dead"),
      joined' = if (mem.claim == d and mem.confirmed) joined.union(Set(d)) else joined,
      r2' = r2, mem' = mem, live' = live, late' = late, wrongs' = wrongs,
    } else if (cut) all {
      late' = late.union(Set(note)), live' = false, mem' = NO_NOTES,
      r2' = r2, told' = told, wrongs' = wrongs, joined' = joined,
    } else all {
      val written = write(note)
      all {
        r2' = written._1, mem' = written._2,
        // A wrong proof that ends the invite is answered "dead" (registry.rs:473-478).
        told' = told.set(d, if (d == GUESSER) (if (written._2.misses.size() >= MISSES) "dead" else "wrong")
                            else if (written._2.claim == d) "pending" else "used"),
        wrongs' = if (d == GUESSER) wrongs + 1 else wrongs,
        live' = live, late' = late, joined' = joined,
      }
    },
  }

  // "A" confirms the claim it was shown, handing over the sealed key (`POST .../confirm`).
  action confirm(cut: bool): bool = all {
    live, mem.claim != "", not(mem.confirmed),
    val note: Late = { kind: "confirm", device: "A", n: 0 }
    if (cut) all {
      late' = late.union(Set(note)), live' = false, mem' = NO_NOTES,
      r2' = r2, told' = told, wrongs' = wrongs, joined' = joined,
    } else all {
      r2' = write(note)._1, mem' = write(note)._2,
      live' = live, late' = late, told' = told, wrongs' = wrongs, joined' = joined,
    },
  }

  // `d` asks how its join stands (`GET /v1/join/<id>`): Active with the sealed key once
  // confirmed; refused if it didn't claim the invite.
  action status(d: Device): bool = all {
    live, HOLDERS.contains(d),
    told' = told.set(d, if (mem.claim != d) "forbidden" else if (mem.confirmed) "active" else "pending"),
    joined' = if (mem.claim == d and mem.confirmed) joined.union(Set(d)) else joined,
    r2' = r2, mem' = mem, live' = live, late' = late, wrongs' = wrongs,
  }

  action reset = all {
    live,
    live' = false, mem' = NO_NOTES,
    r2' = r2, late' = late, told' = told, wrongs' = wrongs, joined' = joined,
  }

  // A fresh instance: the registry the bucket's notes say.
  action load = all {
    not(live),
    live' = true, mem' = r2,
    r2' = r2, late' = late, told' = told, wrongs' = wrongs, joined' = joined,
  }

  action lateLands(l: Late): bool = all {
    late.contains(l),
    r2' = landed(r2, l), late' = late.exclude(Set(l)),
    mem' = mem, live' = live, told' = told, wrongs' = wrongs, joined' = joined,
  }

  action step = any {
    nondet d = JOINERS.oneOf()
    nondet cut = Set(true, false).oneOf()
    any { join(d, cut), status(d) },
    nondet cut = Set(true, false).oneOf()
    confirm(cut),
    reset,
    load,
    nondet l = late.union(Set({ kind: "none", device: "", n: 0 })).oneOf()
    lateLands(l),
  }

  // S2 (the claim): an invite makes at most one device of the pile's.
  val OneDeviceJoins: bool = joined.size() <= 1

  // S2a: a device without the code is answered for at most MISSES wrong proofs, whatever
  // resets and late writes do; then the invite is dead.
  val GuessesBounded: bool = wrongs <= MISSES

  // Checked to FAIL (so the two above aren't vacuous): a holder of the code can join.
  val NobodyJoins: bool = joined == Set()

  // Checked to FAIL: a running instance can know of no claim while the bucket holds one (a
  // claim landing after it loaded), so the claim's put-if-absent, not memory, is what keeps
  // S2. The trace is replayed with the other holder joining then.
  val NoStaleClaim: bool = not(live and mem.claim == "" and r2.claim != "")
}

// S3. What the server is shown, in the join and after (crates/pile-protocol/src/invite.rs,
// handover.rs; pile-sync's crypto.rs). The server is the adversary here: it keeps everything it
// is sent and may answer the inviting device with any claim it can make. Terms are symbolic: a
// term is known if sent or derivable from known ones (a Dolev-Yao closure); hashes, MACs and
// HPKE can't be inverted or forged without their keys.
module confidentiality {
  // The key is sealed with the invite's PSK as well as to the one-time key (HPKE's PSK mode),
  // so opening it needs the invite's secret too.
  const PSK: bool
  // The inviting device seals only for a claim whose confirm proof checks
  // (Invite::confirms: a MAC under a key from the invite's secret, over the claim's keys).
  const CONFIRM_CHECK: bool
  // The server is given the invite's verifier (a one-way HKDF of the secret), never the secret.
  const VERIFIER: bool

  type Term = { f: str, x: str }
  pure def atom(a: str): Term = { f: "atom", x: a }
  pure val KEY = atom("key")       // the pile's encryption key
  pure val TEXT = atom("text")     // a page's text
  pure val SECRET = atom("secret") // the invite's secret: in the code, shown device to device
  pure val VERIFIER_T: Term = { f: "verifier", x: "" }
  pure val OBJECT: Term = { f: "object", x: "" }  // the text sealed under the key (Keys::seal)
  pure def hpkePriv(w: str): Term = { f: "hpkePriv", x: w }
  pure def hpkePub(w: str): Term = { f: "hpkePub", x: w }
  // Proofs over the transcript carrying `w`'s one-time key.
  pure def joinProof(w: str): Term = { f: "join", x: w }
  pure def confirmProof(w: str): Term = { f: "confirm", x: w }
  // The key sealed to `w`'s one-time key.
  pure def sealedFor(w: str): Term = { f: "sealed", x: w }

  // Whose one-time key a claim can carry: the joining device's, or one the server made.
  pure val WHO = Set("N", "server")

  // One round of what can be worked out from `k`.
  def derive1(k: Set[Term]): Set[Term] = k
    .union(if (k.contains(SECRET)) Set(VERIFIER_T).union(WHO.map(w => confirmProof(w))).union(WHO.map(w => joinProof(w))) else Set())
    .union(WHO.filter(w => k.contains(sealedFor(w)) and k.contains(hpkePriv(w)) and (not(PSK) or k.contains(SECRET))).map(_ => KEY))
    .union(if (k.contains(OBJECT) and k.contains(KEY)) Set(TEXT) else Set())
  // Three rounds reach every term (secret → proofs; sealed key → key; object → text).
  def derive(k: Set[Term]): Set[Term] = derive1(derive1(derive1(k)))

  var seen: Set[Term]                   // everything the server was sent, or holds of its own
  var stage: str                        // "start" | "invited" | "joined" | "confirmed" | "refused"
  var claim: { who: str, proof: Term }  // the claim the inviting device is shown
  var sealedTo: str                     // whose one-time key the key was sealed to
  var deviceHasKey: bool                // "N" opened it

  action init = all {
    seen' = Set(hpkePriv("server"), hpkePub("server")),
    stage' = "start", claim' = { who: "", proof: atom("") }, sealedTo' = "", deviceHasKey' = false,
  }

  // "A" makes the invite (`POST /v1/invites`), showing "N" the code.
  action invite = all {
    stage == "start",
    seen' = seen.union(Set(if (VERIFIER) VERIFIER_T else SECRET)),
    stage' = "invited", claim' = claim, sealedTo' = sealedTo, deviceHasKey' = deviceHasKey,
  }

  // "N" joins (`POST /v1/join`): its one-time public key and both proofs.
  action join = all {
    stage == "invited",
    seen' = seen.union(Set(hpkePub("N"), joinProof("N"), confirmProof("N"))),
    stage' = "joined", claim' = { who: "N", proof: confirmProof("N") },
    sealedTo' = sealedTo, deviceHasKey' = deviceHasKey,
  }

  // The server shows "A" a claim of its own making: any one-time key, any proof it can make.
  action forge(who: str, proof: Term): bool = all {
    stage == "joined", derive(seen).contains(proof), proof.f == "confirm",
    claim' = { who: who, proof: proof },
    seen' = seen, stage' = stage, sealedTo' = sealedTo, deviceHasKey' = deviceHasKey,
  }

  // "A" checks the claim and seals the key to its one-time key (`POST .../confirm`), or refuses.
  action confirm = all {
    stage == "joined",
    val ok = not(CONFIRM_CHECK) or claim.proof == confirmProof(claim.who)
    all {
      stage' = if (ok) "confirmed" else "refused",
      seen' = if (ok) seen.union(Set(sealedFor(claim.who))) else seen,
      sealedTo' = if (ok) claim.who else sealedTo,
    },
    claim' = claim, deviceHasKey' = deviceHasKey,
  }

  // "N" opens the sealed key with its one-time private key and the invite's secret.
  action open = all {
    stage == "confirmed", sealedTo == "N", not(deviceHasKey),
    deviceHasKey' = true,
    seen' = seen, stage' = stage, claim' = claim, sealedTo' = sealedTo,
  }

  // A device with the key uploads a page, sealed (`PUT /v1/o/...`).
  action push = all {
    not(seen.contains(OBJECT)),
    seen' = seen.union(Set(OBJECT)),
    stage' = stage, claim' = claim, sealedTo' = sealedTo, deviceHasKey' = deviceHasKey,
  }

  action step = any {
    invite, join, confirm, open, push,
    nondet who = WHO.oneOf()
    nondet proof = WHO.map(w => confirmProof(w)).oneOf()
    forge(who, proof),
  }

  // S3 (the claim): the server never holds the pile's key...
  val ServerNeverHoldsKey: bool = not(derive(seen).contains(KEY))
  // ... nor reads any text ...
  val ServerNeverReadsText: bool = not(derive(seen).contains(TEXT))
  // ... nor the invite's secret (with it, it could make the proofs and the PSK).
  val ServerNeverHoldsSecret: bool = not(derive(seen).contains(SECRET))
  val Confidential: bool = ServerNeverHoldsKey and ServerNeverReadsText and ServerNeverHoldsSecret

  // Checked to FAIL (so the claims aren't vacuous): the joining device does get the key.
  val NoDeviceGetsKey: bool = not(deviceHasKey)
}

// S4 (G5 on the server). A device lists `m/` with the generation it last saw (`If-None-Match`);
// the server answers 304 without touching the bucket when the generation hasn't moved and no
// change is pending (gateway.rs `Route::List`). A change under `m/` is begun with the control
// plane (by the writing request's own `Control::auth`, its `begin`: one call with the grant,
// stored by the Durable Object before it answers), done in the bucket, and
// finished (`manifests_changed`: the generation moves). On Cloudflare the gateway runs in the
// Worker and the control plane in the Durable Object: a reset of the object doesn't stop a
// Worker's request, so a write can land after the instance that began it is gone.
//
// A device still syncing straight to the bucket (on a token: during a move onto the server, or
// going back, docs/research/migration.md) writes and removes manifests the server never hears
// of. Built: a listing that would answer 304 has the control plane look at the bucket's `m/`
// once a look is due (`BUCKET_CHECK` since the last, control.rs `looks`), and move the
// generation if it isn't what it knows (its last look's listing, with the changes made through
// it since); a new instance lists `m/` as it loads.
module manifests {
  // Before the review: no begin; the bucket's part, then the generation's bump, which can be
  // lost (the Worker out of time, the object not answering, the client hanging up).
  const NO_BEGIN: bool
  // Before 2b9773f: a change pending past PENDING_GRACE is finished on time alone, whether or
  // not its write is over (a slow upload). Built: only once the bucket shows it done
  // (finish_stale, control.rs).
  const GRACE_ON_TIME: bool
  // Before 2b9773f: a new instance finishes the stored changes at once. Built: it keeps them
  // pending (restore_pending, control.rs; doorbell.rs).
  const LOAD_FINISHES: bool
  // A device writing straight to the bucket (the outside writer) is there.
  const OUTSIDE: bool
  // Built: the control plane's look at the bucket. Before (the design the migration rehearsal
  // found wanting): none, so the server answers listings from what went through it.
  const BUCKET_LOOK: bool
  // Seeded: a whole listing's names are taken as known, the generation unmoved (sparing the
  // look its own listing). Another reader can have listed before an outside write at the same
  // generation, so a later look finding the bucket as known tells it nothing new.
  const LISTING_TEACHES: bool

  type Device = str
  // The readers ("A" writes through the server): a reader's look changes what the control
  // plane knows and can move the generation, so what one reader sees can depend on another's
  // listing; two where that's what's checked, one where the state space must stay small.
  const READERS: Set[str]
  pure val MAX_WRITES = 2
  pure val MAX_REMOVALS = 1
  pure val MAX_RESETS = 1
  // The outside writer: a manifest of its own (name 10), and one removal of an old manifest,
  // one with a later one of its writer's in the bucket, as pile-sync removes old manifests (on
  // a move the device on the bucket is "A" itself, under the same prefix: "A"'s are its own).
  pure val OUTSIDE_NAMES = Set(10)
  pure val MAX_OUTSIDE_REMOVALS = 1

  // A change under `m/`: the write or the removal of manifest `n`.
  type Change = { n: int, rm: bool }
  pure val NO_CHANGE: Change = { n: 0, rm: false }
  type Tag = { epoch: int, gen: int }
  pure val NO_TAG: Tag = { epoch: -1, gen: -1 }
  // A reader's listing between its grant (Control::auth) and its read of the bucket.
  type Grant = { stage: str, tag: Tag, pending: bool }
  pure val IDLE: Grant = { stage: "idle", tag: NO_TAG, pending: false }
  // The latest listing's answer, for traces.
  type Listed = { device: Device, notModified: bool }
  pure val NO_LISTING: Listed = { device: "", notModified: false }

  var bucket: Set[int]        // the manifests in the bucket
  var writes: int             // manifests written so far by "A" (each a new name)
  var removals: int
  var outsideWrites: int      // the outside writer's manifests so far
  var outsideRemovals: int
  var live: bool              // an instance of the control plane is running
  var resets: int
  var epoch: int              // every instance is a new epoch (doorbell.rs)
  var gen: int                // the generation, in the instance's memory
  var pending: Set[Change]    // begun, not finished: in the instance's memory ...
  var stored: Set[Change]     // ... and as the Durable Object's storage holds them
  var known: Set[int]         // the manifests the instance knows the bucket holds (Looked)
  var lookDue: bool           // BUCKET_CHECK has passed since its last look
  var wstage: str             // the writer's request: "idle" | "begun" | "done" (bucket part over)
  var wch: Change             // its change
  var tag: Device -> Tag      // the generation each reader last listed at (its ETag)
  var seen: Device -> Set[int] // the manifests each reader's last listing showed
  var grant: Device -> Grant
  var listed: Listed

  // Whether the bucket shows `c` done: a write's name there, a removal's gone.
  def isDone(c: Change): bool = if (c.rm) not(bucket.contains(c.n)) else bucket.contains(c.n)
  // Whose manifest `n` is ("A"'s or the outside writer's: one prefix each), and whether the
  // bucket holds a later one of that writer's.
  def sameWriter(m: int, n: int): bool = OUTSIDE_NAMES.contains(m) == OUTSIDE_NAMES.contains(n)
  def superseded(n: int): bool = bucket.exists(m => sameWriter(m, n) and m > n)

  action init = all {
    bucket' = Set(), writes' = 0, removals' = 0, outsideWrites' = 0, outsideRemovals' = 0,
    live' = true, resets' = 0, epoch' = 0, gen' = 0,
    pending' = Set(), stored' = Set(), known' = Set(), lookDue' = false, wstage' = "idle", wch' = NO_CHANGE,
    tag' = READERS.mapBy(_ => NO_TAG), seen' = READERS.mapBy(_ => Set()), grant' = READERS.mapBy(_ => IDLE),
    listed' = NO_LISTING,
  }

  action readersKeep = all { tag' = tag, seen' = seen, grant' = grant, listed' = NO_LISTING }
  action outsideKeep = all { outsideWrites' = outsideWrites, outsideRemovals' = outsideRemovals }

  // The writer picks its next change: a new manifest, or removing one in the bucket.
  action pick(c: Change): bool = all {
    wstage == "idle", wch == NO_CHANGE,
    if (c.rm) (removals < MAX_REMOVALS and bucket.contains(c.n)) else (writes < MAX_WRITES and c.n == writes + 1),
    wch' = c,
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch,
    gen' = gen, pending' = pending, stored' = stored, known' = known, lookDue' = lookDue, wstage' = wstage,
    readersKeep, outsideKeep,
  }

  // Control::auth with the change's `begin` (it was a call of its own, /manifest-begin, until
  // folded into /auth): the device let in, the change into memory, then stored before the
  // object answers. `kept`: storing worked; if not, the request fails before the bucket is
  // touched (the entry stays in memory: a change never done, which costs listings their 304
  // until the instance goes). A refused request begins nothing, so it isn't a step here.
  action begin(kept: bool): bool = all {
    not(NO_BEGIN), live, wstage == "idle", wch != NO_CHANGE,
    // One pending change per name (a map by name, control.rs): a removal begun replaces a
    // write of the same name left pending.
    pending' = pending.filter(p => p.n != wch.n).union(Set(wch)),
    stored' = if (kept) pending.filter(p => p.n != wch.n).union(Set(wch)) else stored,
    wstage' = if (kept) "begun" else "idle",
    wch' = wch,
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch, gen' = gen,
    known' = known, lookDue' = lookDue,
    readersKeep, outsideKeep,
  }

  // The bucket's part (put-if-absent, or the removal), straight from the Worker: it carries on
  // whether or not an instance is running. A refused write only moves the generation, so it
  // can't leave a manifest unseen; left out.
  action bucketPart = all {
    wch != NO_CHANGE,
    if (NO_BEGIN) wstage == "idle" else wstage == "begun",
    bucket' = if (wch.rm) bucket.exclude(Set(wch.n)) else bucket.union(Set(wch.n)),
    writes' = if (wch.rm) writes else writes + 1,
    removals' = if (wch.rm) removals + 1 else removals,
    wstage' = "done", wch' = wch,
    live' = live, resets' = resets, epoch' = epoch, gen' = gen, pending' = pending, stored' = stored,
    known' = known, lookDue' = lookDue,
    readersKeep, outsideKeep,
  }

  // The request dies after its begin, before the bucket took anything.
  action abandon = all {
    wstage == "begun",
    wstage' = "idle", wch' = NO_CHANGE,
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch,
    gen' = gen, pending' = pending, stored' = stored, known' = known, lookDue' = lookDue,
    readersKeep, outsideKeep,
  }

  // What the instance knows after a change made through it is finished (LocalControl::learn):
  // a write the bucket took is known; a removal, if it was still pending as one, known gone.
  def learn(k: Set[int], c: Change, wrote: bool, begunRemoval: bool): Set[int] =
    if (not(c.rm) and wrote) k.union(Set(c.n))
    else if (c.rm and begunRemoval) k.exclude(Set(c.n))
    else k

  // Control::manifests_changed after the bucket's part, whatever the bucket said. `arrives`:
  // the call reached the control plane (it wakes an instance if none runs: `load` is fair);
  // `kept`: the object stored its pending changes after.
  action finish(arrives: bool, kept: bool): bool = all {
    wstage == "done", live or not(arrives),
    gen' = if (arrives) gen + 1 else gen,
    pending' = if (arrives) pending.filter(p => p.n != wch.n) else pending,
    stored' = if (arrives and kept) pending.filter(p => p.n != wch.n) else stored,
    known' = if (arrives) learn(known, wch, true, pending.contains(wch)) else known,
    wstage' = "idle", wch' = NO_CHANGE,
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch,
    lookDue' = lookDue,
    readersKeep, outsideKeep,
  }

  // Time passes (past PENDING_GRACE and BUCKET_CHECK: a look is due) and a request comes,
  // which finishes every pending change past the grace (finish_stale, control.rs): built,
  // those the bucket shows done, and a write with a later manifest of its writer's there
  // (`superseded`: it landed and was removed since, by its device on a bucket connection);
  // before 2b9773f, all of them. `kept` as above.
  action finishStale(kept: bool): bool = all {
    not(NO_BEGIN), live,
    val finished = if (GRACE_ON_TIME) pending else pending.filter(c => isDone(c) or (not(c.rm) and superseded(c.n)))
    all {
      finished != Set() or not(lookDue),
      gen' = if (finished != Set()) gen + 1 else gen,
      pending' = pending.exclude(finished),
      stored' = if (kept) pending.exclude(finished) else stored,
      known' = known
        .union(finished.filter(c => not(c.rm) and bucket.contains(c.n)).map(c => c.n))
        .exclude(finished.filter(c => c.rm and not(bucket.contains(c.n))).map(c => c.n)),
    },
    lookDue' = true,
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch,
    wstage' = wstage, wch' = wch,
    readersKeep, outsideKeep,
  }

  // The instance goes; a Worker's request in flight carries on.
  action reset = all {
    live, resets < MAX_RESETS,
    live' = false, resets' = resets + 1, pending' = Set(),
    bucket' = bucket, writes' = writes, removals' = removals, epoch' = epoch, gen' = gen, stored' = stored,
    known' = known, lookDue' = lookDue, wstage' = wstage, wch' = wch,
    readersKeep, outsideKeep,
  }

  // A new instance, a new epoch, its `m/` listed as it loads (LocalControl::knowing). Built:
  // the stored changes pending again; before 2b9773f: all finished at once (the generation
  // moved).
  action load = all {
    not(live),
    live' = true, epoch' = epoch + 1,
    gen' = if (LOAD_FINISHES and stored != Set()) 1 else 0,
    pending' = if (LOAD_FINISHES) Set() else stored,
    stored' = if (LOAD_FINISHES) Set() else stored,
    known' = bucket, lookDue' = false,
    bucket' = bucket, writes' = writes, removals' = removals, resets' = resets, wstage' = wstage, wch' = wch,
    readersKeep, outsideKeep,
  }

  // The outside writer writes its next manifest straight to the bucket.
  action outsideWrite = all {
    OUTSIDE, outsideWrites < OUTSIDE_NAMES.size(),
    bucket' = bucket.union(Set(10 + outsideWrites)),
    outsideWrites' = outsideWrites + 1, outsideRemovals' = outsideRemovals,
    writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch, gen' = gen,
    pending' = pending, stored' = stored, known' = known, lookDue' = lookDue, wstage' = wstage, wch' = wch,
    readersKeep,
  }

  // ... and removes a manifest straight from the bucket: an old one (a later one of its
  // writer's there), not the one "A" is removing through the server (one device doesn't remove
  // a manifest both ways at once; left in, a request begun and refused again and again, its
  // removal done outside, moves the generation without end).
  action outsideRemove(n: int): bool = all {
    OUTSIDE, outsideRemovals < MAX_OUTSIDE_REMOVALS,
    bucket.contains(n), superseded(n), n != wch.n,
    bucket' = bucket.exclude(Set(n)),
    outsideRemovals' = outsideRemovals + 1, outsideWrites' = outsideWrites,
    writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch, gen' = gen,
    pending' = pending, stored' = stored, known' = known, lookDue' = lookDue, wstage' = wstage, wch' = wch,
    readersKeep,
  }

  action writerKeep = all {
    bucket' = bucket, writes' = writes, removals' = removals, live' = live, resets' = resets, epoch' = epoch,
    stored' = stored, wstage' = wstage, wch' = wch, pending' = pending,
    outsideKeep,
  }

  // The control plane's grant for a listing by `d` (Control::auth with its `look`): built, if
  // the reader's ETag is the generation, nothing is pending and a look is due, it lists `m/`
  // and moves the generation if the bucket isn't what it knows. The new generation, and what
  // it knows and whether a look is still due, after.
  def granted(d: Device): { gen: int, known: Set[int], lookDue: bool } =
    val looks = BUCKET_LOOK and tag.get(d) == { epoch: epoch, gen: gen } and pending == Set() and lookDue
    {
      gen: if (looks and known != bucket) gen + 1 else gen,
      known: if (looks) bucket else known,
      lookDue: if (looks) false else lookDue,
    }

  // A reader's listing, part 1: the control plane's grant (the generation, anything pending).
  action ask(d: Device): bool = all {
    live, grant.get(d).stage == "idle",
    val g = granted(d)
    all {
      gen' = g.gen, known' = g.known, lookDue' = g.lookDue,
      grant' = grant.set(d, { stage: "granted", tag: { epoch: epoch, gen: g.gen }, pending: pending != Set() }),
    },
    tag' = tag, seen' = seen, listed' = NO_LISTING,
    writerKeep,
  }

  // Part 2, in the Worker: 304 if the reader's ETag is the grant's generation and nothing is
  // pending; else the bucket is listed as it is now, the ETag the grant's generation.
  action listing(d: Device): bool = all {
    grant.get(d).stage == "granted",
    val g = grant.get(d)
    val notModified = not(g.pending) and tag.get(d) == g.tag
    all {
      seen' = if (notModified) seen else seen.set(d, bucket),
      tag' = if (notModified) tag else tag.set(d, g.tag),
      known' = if (LISTING_TEACHES and not(notModified)) bucket else known,
      grant' = grant.set(d, IDLE),
      listed' = { device: d, notModified: notModified },
    },
    gen' = gen, lookDue' = lookDue,
    writerKeep,
  }

  // Both parts back to back (the native server's one process; and what a replay can send as
  // one request).
  action listNow(d: Device): bool = all {
    live, grant.get(d).stage == "idle",
    val g = granted(d)
    val t = { epoch: epoch, gen: g.gen }
    val notModified = pending == Set() and tag.get(d) == t
    all {
      gen' = g.gen, lookDue' = g.lookDue,
      known' = if (LISTING_TEACHES and not(notModified)) bucket else g.known,
      seen' = if (notModified) seen else seen.set(d, bucket),
      tag' = if (notModified) tag else tag.set(d, t),
      grant' = grant,
      listed' = { device: d, notModified: notModified },
    },
    writerKeep,
  }

  pure val CHANGES = Set(1, 2).map(n => { n: n, rm: false }).union(Set(1, 2).map(n => { n: n, rm: true }))

  action writer = any {
    nondet c = CHANGES.oneOf()
    pick(c),
    nondet kept = Set(true, false).oneOf()
    begin(kept),
    bucketPart,
    abandon,
    nondet arrives = Set(true, false).oneOf()
    nondet kept = Set(true, false).oneOf()
    finish(arrives, kept),
    nondet kept = Set(true, false).oneOf()
    finishStale(kept),
  }

  action outsider = any {
    outsideWrite,
    nondet n = Set(1, 2, 10).oneOf()
    outsideRemove(n),
  }

  action step = any {
    writer,
    outsider,
    reset,
    load,
    nondet d = READERS.oneOf()
    any { ask(d), listing(d) },
  }

  // For replaying through the real gateway, where a listing is one request: listings whole.
  action stepReplay = any {
    writer,
    outsider,
    reset,
    load,
    nondet d = READERS.oneOf()
    listNow(d),
  }

  // Readers keep listing (a timer: every 30 s, or 5 min), so time passes and their requests
  // come (`finishStale`: past the grace and BUCKET_CHECK); a reset instance is started again
  // by the next request; a request in flight ends (the bucket's part done or the request dead;
  // its end arrived or lost). Nothing forces a change, a reset, or an end to arrive.
  val vars = (bucket, writes, removals, outsideWrites, outsideRemovals, live, resets, epoch, gen, pending, stored,
    known, lookDue, wstage, wch, tag, seen, grant, listed)
  temporal fairness = and {
    READERS.forall(d => weakFair(ask(d), vars) and weakFair(listing(d), vars)),
    weakFair(load, vars),
    weakFair(finishStale(true) or finishStale(false), vars),
    weakFair(bucketPart or abandon, vars),
    weakFair(finish(true, true) or finish(true, false) or finish(false, true) or finish(false, false), vars),
  }

  val allSeen: bool = READERS.forall(d => seen.get(d) == bucket)

  // S4, G5 on the server (the claim): whatever happens, every reader that keeps listing
  // eventually lists the bucket as it is: every manifest written, none removed, whether it
  // was written through the server or straight to the bucket.
  temporal EveryChangeSeen = fairness implies always(eventually(allSeen))

  // S4a, cost: a pending change the bucket shows done is eventually finished, so listings get
  // their 304 back; or the bucket stops showing it done (a device on a bucket connection
  // removed the write, and nothing later of its writer's is left there): then it waits, its
  // listings answering in full, for that writer's next manifest (`superseded`).
  temporal DoneChangesFinish = fairness
    implies CHANGES.forall(c => always(pending.contains(c) and isDone(c)
      implies eventually(not(pending.contains(c)) or not(isDone(c)))))

  // Checked to FAIL (so the passes above aren't vacuous): fairness doesn't force a manifest to
  // be written, so there is a fair run where none is.
  temporal FairnessNotVacuous = fairness implies eventually(writes > 0)

  // A safety shadow of S4, for the simulator (which prints its traces as ITF): a reader is
  // stuck when its next listing would answer 304 though the bucket differs from what it last
  // listed, and nothing still on its way will move the generation: no change pending or on
  // its way, and no look to come that would find the bucket other than known.
  val NotStuck: bool = not(READERS.exists(d => and {
    live, wstage == "idle", pending == Set(),
    tag.get(d) == { epoch: epoch, gen: gen },
    seen.get(d) != bucket,
    not(BUCKET_LOOK) or known == bucket,
  }))
}

// S5. How fresh a signed request must be (docs/research/server-cpu.md §5;
// pile_protocol::replay, registry::Fresh, gateway::write_once_window, the Durable Object's
// stored nonces in doorbell.rs). The server checks a request only once its body has arrived,
// so an upload's signature is as old as the upload. The adversary has every request the device
// ever signed and sends any of them again, at any time. The Durable Object is evicted between
// any two steps and woken by the next request. One device sends, in order, a chunk (`c/`,
// written once and never removed; slow: 1.92 MB on a slow uplink), a manifest (`m/`, which can
// be removed) and the manifest's removal, each retried once with a fresh signature if refused.
// Another device may remove it at any time (acknowledged).
module uploads {
  // Before the fix: every write strict, as everything else (its time within SKEW, its nonce
  // kept). Built: a write of a name written once and never removed is taken as old as its
  // upload (SKEW + length ÷ RATE), without a nonce.
  const STRICT_WRITE_ONCE: bool
  // What a woken object knows of the nonces taken before it. "floor" (before the fix): nothing,
  // so it takes nothing signed before it woke (less GRACE: in this model, a tick). "grace" (the
  // other fix judged): nothing, and no floor (a GRACE as long as the network's delays). "stored"
  // (built): every nonce is stored before its request is answered, and taken back at the wake.
  const WAKE: str
  // Seeded bug: deletable names' requests taken in the write-once window too.
  const RELAX_DELETABLE: bool

  // Time in ticks of 60 s: SKEW (120 s) is 2 ticks; the chunk's own allowance at RATE is 2
  // more (1,920,000 bytes at 16,000 B/s: 120 s); its upload takes 3 to arrive. A small request
  // takes 0 or 1. Ages stop at CAP, past every window.
  pure val SKEW = 2
  pure val LEN = 2
  pure val LONG = 3
  pure val CAP = 5
  pure val ATTEMPTS = 2
  // The device's program, in order.
  pure val PROGRAM = ["chunk", "put", "del"]
  pure val KINDS = Set("chunk", "put", "del")

  // A request the device signed: its age (ticks since signing), whether the object woke since
  // (more than GRACE after it was signed), whether it was ever taken, whether its nonce is in
  // the running object's memory and in its storage, and the device's own copy still on its
  // way (arriving `dur` ticks after signing).
  type Signed = { signed: bool, age: int, wake: bool, taken: bool, mem: bool, store: bool, inflight: bool, dur: int }
  pure val UNSIGNED: Signed = { signed: false, age: 0, wake: false, taken: false, mem: false, store: false, inflight: false, dur: 0 }
  // The latest answer: to which kind, whether the device's own copy, whether that request
  // was taken before, its age, and what it was: "written" (201), "taken" (412), "deleted"
  // (204), "stale", "replayed", "removed".
  type Ans = { kind: str, own: bool, again: bool, age: int, status: str }
  pure val NO_ANS: Ans = { kind: "", own: false, again: false, age: 0, status: "" }

  var reqs: str -> List[Signed]   // each kind's attempts
  var stage: int               // the device's next step in PROGRAM (3: done)
  var att: int                 // its attempt at that step
  var chunk: bool              // the bucket holds the chunk
  var manifest: bool           // ... and the manifest
  var live: bool               // an instance of the object is running
  var removed: bool            // the device's removal was acknowledged
  var deleted: bool            // the device's removal of its manifest was done
  var last: Ans

  pure def accepted(s: str): bool = s == "written" or s == "taken" or s == "deleted"
  pure def window(k: str): int = if (k == "chunk") SKEW + LEN else SKEW
  def relaxed(k: str): bool = if (k == "chunk") not(STRICT_WRITE_ONCE) else RELAX_DELETABLE
  def at(k: str, n: int): Signed = reqs.get(k)[n]
  def mapRecs(f: Signed => Signed): str -> List[Signed] = KINDS.mapBy(k => [f(reqs.get(k)[0]), f(reqs.get(k)[1])])

  action init = all {
    reqs' = KINDS.mapBy(_ => [UNSIGNED, UNSIGNED]),
    stage' = 0, att' = 0, chunk' = false, manifest' = false, live' = true, removed' = false, deleted' = false,
    last' = NO_ANS,
  }

  // The device signs its next step's attempt and sends it.
  action send(dur: int): bool = all {
    stage < 3, att < ATTEMPTS,
    val k = PROGRAM[stage]
    all {
      not(at(k, att).signed),
      dur == (if (k == "chunk") LONG else dur),
      reqs' = reqs.set(k, reqs.get(k).replaceAt(att, { ...UNSIGNED, signed: true, inflight: true, dur: dur })),
    },
    stage' = stage, att' = att, chunk' = chunk, manifest' = manifest, live' = live, removed' = removed, deleted' = deleted,
    last' = NO_ANS,
  }

  // What a request finding no object running does: it wakes one, which knows nothing signed
  // before (more than a tick, i.e. GRACE, earlier) as its own.
  def awake: str -> List[Signed] = if (live) reqs else mapRecs(r => if (r.signed and r.age > 0) { ...r, wake: true } else r)

  // Request (k, n) reaches the server: the device's own copy (`own`, exactly when its upload
  // ends), or the adversary's (any time). A request finding no object running wakes one.
  action arrive(k: str, n: int, own: bool): bool = all {
    at(k, n).signed,
    if (own) at(k, n).inflight and at(k, n).age == at(k, n).dur and PROGRAM[stage] == k and att == n else true,
    val r = awake.get(k)[n]
    val strict = not(relaxed(k))
    // Registry::auth: the device must be active, whatever the window; then the window.
    val refusal =
      if (removed) "removed"
      else if (not(strict)) (if (r.age > window(k)) "stale" else "")
      else if (r.age > SKEW or (WAKE == "floor" and r.wake)) "stale"
      else if (r.mem or (WAKE == "stored" and r.store)) "replayed"
      else ""
    val status =
      if (refusal != "") refusal
      else if (k == "chunk") (if (chunk) "taken" else "written")
      else if (k == "put") (if (manifest) "taken" else "written")
      else "deleted"
    val ok = accepted(status)
    val after = { ...r,
      taken: r.taken or ok,
      mem: r.mem or (ok and strict),
      store: r.store or (ok and strict and WAKE == "stored"),
      inflight: if (own) false else r.inflight,
    }
    all {
      reqs' = awake.set(k, awake.get(k).replaceAt(n, after)),
      live' = true,
      chunk' = (chunk or (k == "chunk" and status == "written")),
      manifest' = if (k == "put" and status == "written") true else if (k == "del" and status == "deleted") false else manifest,
      deleted' = (deleted or (k == "del" and status == "deleted")),
      last' = { kind: k, own: own, again: r.taken, age: r.age, status: status },
      stage' = if (own and ok) stage + 1 else stage,
      att' = if (own) (if (ok) 0 else att + 1) else att,
    },
    removed' = removed,
  }

  // A tick of 60 s; nothing on its way is late (each arrives at its time).
  action tick = all {
    KINDS.forall(k => reqs.get(k).foldl(true, (acc, r) => acc and not(r.inflight and r.age >= r.dur))),
    reqs' = mapRecs(r => if (r.signed) { ...r, age: if (r.age < CAP) r.age + 1 else CAP } else r),
    stage' = stage, att' = att, chunk' = chunk, manifest' = manifest, live' = live, removed' = removed, deleted' = deleted,
    last' = NO_ANS,
  }

  // The object evicted: its memory goes, its storage stays.
  action evict = all {
    live,
    live' = false, reqs' = mapRecs(r => { ...r, mem: false }),
    stage' = stage, att' = att, chunk' = chunk, manifest' = manifest, removed' = removed, deleted' = deleted,
    last' = NO_ANS,
  }

  // Another device removes this one (acknowledged); its request wakes the object too.
  action remove = all {
    not(removed),
    removed' = true, live' = true, reqs' = awake,
    stage' = stage, att' = att, chunk' = chunk, manifest' = manifest, deleted' = deleted,
    last' = NO_ANS,
  }

  action sendAny = any { send(0), send(1), send(LONG) }
  action arriveOwn = any {
    nondet k = KINDS.oneOf()
    nondet n = 0.to(ATTEMPTS - 1).oneOf()
    arrive(k, n, true),
  }

  action step = any {
    sendAny,
    nondet k = KINDS.oneOf()
    nondet n = 0.to(ATTEMPTS - 1).oneOf()
    nondet own = Set(true, false).oneOf()
    arrive(k, n, own),
    tick,
    evict,
    remove,
  }

  // For the replays (crates/pile-specs tests/server_uploads.rs): the same steps, drawn so that
  // random traces get through the device's program: the device's own steps weighted up, the
  // removal only once the chunk was taken.
  action stepReplay = any {
    sendAny,
    arriveOwn,
    arriveOwn,
    tick,
    nondet k = KINDS.oneOf()
    nondet n = 0.to(ATTEMPTS - 1).oneOf()
    arrive(k, n, false),
    evict,
    all { stage >= 1, remove },
  }

  // The device keeps going (each step sent, its own copy arriving at its time) and time passes;
  // nothing forces an eviction, a removal or a replay.
  val vars = (reqs, stage, att, chunk, manifest, live, removed, deleted, last)
  temporal fairness = and { weakFair(sendAny, vars), weakFair(arriveOwn, vars), weakFair(tick, vars) }

  // S5 (the claim, liveness): a slow upload by an active device eventually lands. Must FAIL
  // before the fix (STRICT_WRITE_ONCE: every attempt arrives older than SKEW).
  temporal SlowUploadLands = fairness implies eventually(chunk or removed)

  // S5a: the device's own request, never taken before, arriving inside its window, is never
  // refused as stale (in particular: one signed just before the object woke). Must FAIL before
  // the fix, both for the slow chunk and for the wake floor.
  val FreshNeverRefused: bool = not(last.own and not(last.again) and not(removed) and last.status == "stale" and last.age <= window(last.kind))

  // S5b: a request sent again that changes a deletable name is refused: none is taken twice.
  val DeletableTakenOnce: bool = not(last.kind != "chunk" and last.again and accepted(last.status))

  // S5c: so a manifest removed stays removed (no replayed write brings it back).
  val DeletedStaysDeleted: bool = deleted implies not(manifest)

  // S5d: a write-once write sent again is harmless: the name is taken (412), nothing written.
  val ReplayedWriteOnceHarmless: bool = (last.kind == "chunk" and last.again and accepted(last.status)) implies last.status == "taken"

  // S5e: removal is immediate: nothing from a removed device is taken, however young its window.
  val RemovedRefused: bool = not(removed and accepted(last.status))

  val Safety: bool = and { FreshNeverRefused, DeletableTakenOnce, DeletedStaysDeleted, ReplayedWriteOnceHarmless, RemovedRefused }

  // Checked to FAIL (not vacuous): a write-once write is sent again and answered.
  val NoChunkReplayed: bool = not(last.kind == "chunk" and last.again)
  // Checked to FAIL (not vacuous): the manifest is written and removed.
  val NeverDeleted: bool = not(deleted)
}

// S6. Shared pages (crates/pile-server/src/gateway.rs `public_op`, `serve`, the unshare route;
// pile_protocol::names::ShareFile). Anyone may ask for any name through the public route. The
// sharing device writes the share's files (each write possibly still on its way, landing
// later), removes them, and takes the share down. A request signed before the takedown may
// land after it.
module shares {
  // Before the tombstone: a share is taken down by removing its files.
  const NO_TOMBSTONE: bool
  // Seeded bug: the public route serves any name that's there.
  const SERVE_ANY: bool

  // The pile's own names (a chunk, a manifest, a server note) and the share's files, its
  // tombstone, and a name pile doesn't use.
  pure val PILE = Set("c", "m", "s")
  pure val FILES = Set("page", "img", "manifest", "indexable")
  pure val PUBLIC = Set("page", "img")
  pure val NAMES = PILE.union(FILES).union(Set("gone", "other"))

  var bucket: Set[str]
  var late: Set[str]          // the device's writes on their way
  var unshared: bool          // a takedown was acknowledged
  var served: str             // the latest public answer: the name served, "" for 404
  var servedAfter: bool       // anything of the share served after the takedown

  action init = all { bucket' = PILE, late' = Set(), unshared' = false, served' = "", servedAfter' = false }

  // The device signs and sends a write of `f` (the honest app never shares again once taken
  // down; what it sent before can still land).
  action send(f: str): bool = all {
    FILES.contains(f), not(late.contains(f)), not(unshared),
    late' = late.union(Set(f)),
    bucket' = bucket, unshared' = unshared, served' = "", servedAfter' = servedAfter,
  }

  // It reaches the bucket (a write in place for the page's own files, write-once for images:
  // either way the name is there after it).
  action land(f: str): bool = all {
    late.contains(f),
    late' = late.exclude(Set(f)), bucket' = bucket.union(Set(f)),
    unshared' = unshared, served' = "", servedAfter' = servedAfter,
  }

  action delete(f: str): bool = all {
    FILES.contains(f),
    bucket' = bucket.exclude(Set(f)),
    late' = late, unshared' = unshared, served' = "", servedAfter' = servedAfter,
  }

  // `DELETE /v1/shares/<id>`: the tombstone first (built), then the files.
  action unshare = all {
    bucket' = (if (NO_TOMBSTONE) bucket else bucket.union(Set("gone"))).exclude(FILES),
    unshared' = true,
    late' = late, served' = "", servedAfter' = servedAfter,
  }

  // Anyone asks for `n` unsigned (`GET /p/<id>/…`; or any other path to it).
  action read(n: str): bool = all {
    NAMES.contains(n),
    val ok =
      if (SERVE_ANY) bucket.contains(n)
      else PUBLIC.contains(n) and bucket.contains(n) and (NO_TOMBSTONE or not(bucket.contains("gone")))
    all {
      served' = if (ok) n else "",
      servedAfter' = (servedAfter or (ok and unshared and FILES.contains(n))),
    },
    bucket' = bucket, late' = late, unshared' = unshared,
  }

  action step = any {
    nondet f = FILES.oneOf()
    any { send(f), land(f), delete(f) },
    unshare,
    nondet n = NAMES.oneOf()
    read(n),
  }

  // For the replays (tests/server_shares.rs): the same steps, the takedown at most once and the
  // writes and reads weighted up, so random traces serve pages before it and try after it.
  action stepReplay = any {
    nondet f = FILES.oneOf()
    send(f),
    nondet f = FILES.oneOf()
    land(f),
    nondet f = PUBLIC.oneOf()
    land(f),
    nondet f = FILES.oneOf()
    delete(f),
    all { not(unshared), bucket.contains("page"), unshare },
    nondet n = NAMES.oneOf()
    read(n),
    nondet n = PUBLIC.oneOf()
    read(n),
  }

  // S6 (the claims): a public answer is a share's page or image, nothing else of the bucket...
  val SharesOnlyPublic: bool = served == "" or PUBLIC.contains(served)
  // ... and a share taken down is never served again, whatever lands after.
  val GoneNeverServed: bool = not(servedAfter)
  val Shares: bool = SharesOnlyPublic and GoneNeverServed
  // Checked to FAIL (not vacuous): a page is served.
  val NothingServed: bool = served == ""
}

// S7. One writer's devices and its manifest prefix (registry.rs `bind_decision`, `Registry::auth`;
// pile-sync `ServerStore::holder_of`, `remove`). A writer (one pile on one Mac or phone) joins
// the server as a device, and may join again as a new device: its connection forgotten and
// joined again, the app reinstalled with its writer restored, or after it was removed. All of
// them publish under the writer's one prefix, which the server binds to the first device that
// writes under it. A device's first manifest binds the prefix unless another active device
// holds it; then the server refuses it (`prefix-held`), and the device, finding the holder
// (`holder_of`), may replace it (remove it: the user said yes).
module prefixes {
  // Built: a removed device's binding doesn't stand in the way. Before (seeded): it does.
  const REMOVED_KEEPS: bool
  // Built: a device binds only when no other active device holds the prefix. Seeded: always.
  const NO_HELD_CHECK: bool
  // Built: a refused device finds the holder and may replace it. Before: it can't (the
  // refusal didn't say who; the device list didn't say which prefix was whose).
  const REPLACE: bool

  type Device = str
  pure val DEVICES = Set("D1", "D2", "D3")

  var joined: Set[Device]
  var removed: Set[Device]
  var bound: Set[Device]       // bound to the writer's prefix (s/b/<device>.json)
  var refused: Set[Device]     // told `prefix-held` at its last publish

  def active(d: Device): bool = joined.contains(d) and not(removed.contains(d))
  def heldFor(d: Device): bool = bound.exists(e => e != d and (not(removed.contains(e)) or REMOVED_KEEPS))

  action init = all { joined' = Set(), removed' = Set(), bound' = Set(), refused' = Set() }

  // The writer joins as a new device (an invite, or the setup code).
  action join(d: Device): bool = all {
    not(joined.contains(d)),
    joined' = joined.union(Set(d)), removed' = removed, bound' = bound, refused' = refused,
  }

  // `d` publishes a manifest under the writer's prefix (Registry::auth, Op::WriteManifest).
  action publish(d: Device): bool = all {
    active(d),
    val takes = bound.contains(d) or NO_HELD_CHECK or not(heldFor(d))
    all {
      bound' = if (takes) bound.union(Set(d)) else bound,
      refused' = if (takes) refused.exclude(Set(d)) else refused.union(Set(d)),
    },
    joined' = joined, removed' = removed,
  }

  // A device of the pile's removes another (POST /v1/devices/<id>/remove).
  action remove(d: Device): bool = all {
    active(d), joined.exists(e => e != d and active(e)),
    removed' = removed.union(Set(d)), joined' = joined, bound' = bound, refused' = refused,
  }

  // `d`, refused, finds the active holder of its prefix and replaces it (the user said yes).
  action replace(d: Device): bool = all {
    REPLACE, active(d), refused.contains(d),
    nondet h = bound.filter(e => e != d and active(e)).oneOf()
    removed' = removed.union(Set(h)),
    joined' = joined, bound' = bound, refused' = refused,
  }

  action step = nondet d = DEVICES.oneOf() any { join(d), publish(d), remove(d), replace(d) }

  val vars = (joined, removed, bound, refused)

  // S7 (safety): never two active devices bound to one prefix.
  val NeverTwoActive: bool = bound.filter(d => active(d)).size() <= 1

  // S7 (liveness): an active device that keeps publishing eventually publishes under its own
  // writer's prefix (or is removed), once the user agrees to replace an earlier device.
  temporal ActiveCanPublish = DEVICES.forall(d =>
    (weakFair(publish(d), vars) and weakFair(replace(d), vars))
      implies always(active(d) implies eventually(bound.contains(d) or removed.contains(d))))
}

module registryBuilt {
  import registry(LOAD_FROM_COPY = false, ACK_ON_COPY_FAILURE = false).*
}
module registryCopyLoad {
  import registry(LOAD_FROM_COPY = true, ACK_ON_COPY_FAILURE = false).*
}
module registryAckOnCopyFailure {
  import registry(LOAD_FROM_COPY = false, ACK_ON_COPY_FAILURE = true).*
}
module registryOld {
  import registry(LOAD_FROM_COPY = true, ACK_ON_COPY_FAILURE = true).*
}

module invitesBuilt {
  import invites(BLIND_CLAIM = false, MISSES_IN_MEMORY = false).*
}
module invitesBlindClaim {
  import invites(BLIND_CLAIM = true, MISSES_IN_MEMORY = false).*
}
module invitesMissesInMemory {
  import invites(BLIND_CLAIM = false, MISSES_IN_MEMORY = true).*
}

module confidentialityBuilt {
  import confidentiality(PSK = true, CONFIRM_CHECK = true, VERIFIER = true).*
}
module confidentialityNoPsk {
  import confidentiality(PSK = false, CONFIRM_CHECK = true, VERIFIER = true).*
}
module confidentialityNoConfirmCheck {
  import confidentiality(PSK = true, CONFIRM_CHECK = false, VERIFIER = true).*
}
module confidentialityNeither {
  import confidentiality(PSK = false, CONFIRM_CHECK = false, VERIFIER = true).*
}
module confidentialitySecretToServer {
  import confidentiality(PSK = true, CONFIRM_CHECK = true, VERIFIER = false).*
}

module manifestsBuilt {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = false, LOAD_FINISHES = false, OUTSIDE = true, BUCKET_LOOK = true, LISTING_TEACHES = false, READERS = Set("B")).*
}
module manifestsBuiltTwoReaders {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = false, LOAD_FINISHES = false, OUTSIDE = true, BUCKET_LOOK = true, LISTING_TEACHES = false, READERS = Set("B", "C")).*
}
module manifestsNoLook {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = false, LOAD_FINISHES = false, OUTSIDE = true, BUCKET_LOOK = false, LISTING_TEACHES = false, READERS = Set("B")).*
}
module manifestsListingTeaches {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = false, LOAD_FINISHES = false, OUTSIDE = true, BUCKET_LOOK = true, LISTING_TEACHES = true, READERS = Set("B", "C")).*
}
module manifestsGraceOnTime {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = true, LOAD_FINISHES = false, OUTSIDE = false, BUCKET_LOOK = false, LISTING_TEACHES = false, READERS = Set("B")).*
}
module manifestsLoadFinishes {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = false, LOAD_FINISHES = true, OUTSIDE = false, BUCKET_LOOK = false, LISTING_TEACHES = false, READERS = Set("B")).*
}
module manifestsBeforeFix {
  import manifests(NO_BEGIN = false, GRACE_ON_TIME = true, LOAD_FINISHES = true, OUTSIDE = false, BUCKET_LOOK = false, LISTING_TEACHES = false, READERS = Set("B")).*
}
module manifestsOld {
  import manifests(NO_BEGIN = true, GRACE_ON_TIME = false, LOAD_FINISHES = false, OUTSIDE = false, BUCKET_LOOK = false, LISTING_TEACHES = false, READERS = Set("B")).*
}

module uploadsBuilt {
  import uploads(STRICT_WRITE_ONCE = false, WAKE = "stored", RELAX_DELETABLE = false).*
}
module uploadsOld {
  import uploads(STRICT_WRITE_ONCE = true, WAKE = "floor", RELAX_DELETABLE = false).*
}
module uploadsStrictWriteOnce {
  import uploads(STRICT_WRITE_ONCE = true, WAKE = "stored", RELAX_DELETABLE = false).*
}
module uploadsWakeFloor {
  import uploads(STRICT_WRITE_ONCE = false, WAKE = "floor", RELAX_DELETABLE = false).*
}
module uploadsLargeGrace {
  import uploads(STRICT_WRITE_ONCE = false, WAKE = "grace", RELAX_DELETABLE = false).*
}
module uploadsRelaxDeletable {
  import uploads(STRICT_WRITE_ONCE = false, WAKE = "stored", RELAX_DELETABLE = true).*
}

module sharesBuilt {
  import shares(NO_TOMBSTONE = false, SERVE_ANY = false).*
}
module sharesNoTombstone {
  import shares(NO_TOMBSTONE = true, SERVE_ANY = false).*
}
module prefixesBuilt {
  import prefixes(REMOVED_KEEPS = false, NO_HELD_CHECK = false, REPLACE = true).*
}
module prefixesNoReplace {
  import prefixes(REMOVED_KEEPS = false, NO_HELD_CHECK = false, REPLACE = false).*
}
module prefixesRemovedKeeps {
  import prefixes(REMOVED_KEEPS = true, NO_HELD_CHECK = false, REPLACE = true).*
}
module prefixesNoHeldCheck {
  import prefixes(REMOVED_KEEPS = false, NO_HELD_CHECK = true, REPLACE = true).*
}
module sharesServeAny {
  import shares(NO_TOMBSTONE = false, SERVE_ANY = true).*
}
