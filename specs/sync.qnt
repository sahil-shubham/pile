// pile-sync's protocol (crates/pile-sync/src/lib.rs): devices carrying their histories to each
// other through an untrusted bucket.
//
// What is modelled, each step tied to the code it abstracts:
//
// - Devices "A" and "B" (writers "A" and "B"), and "K": a copy of A's disk or app data that syncs
//   as writer "A" too (`clone`). A and K run a newer build (they read and write sync format 2);
//   B an older one (format 1), as `Sync::with_formats` plays them.
// - A device's history of a document is one segment (one day's, `log.rs` `roll_at`): a list of
//   records, each an edit or bookkeeping (opening, closing, saving, taking in: what pile writes
//   besides edits), in the format that was agreed when the segment opened (its first edit, or
//   the first time the page was landed from elsewhere). Bookkeeping matters to what's published:
//   growth that's only bookkeeping is held (`push_dirty`; time doesn't pass here), and its bytes
//   are the device's own (a copy's differ from the original's).
// - The merge is a set union, ordered by causes: a page shows the edits whose causes (what the
//   page held when each was typed, `deps`) are all in its log. Which text a set of edits makes is
//   the merge engine's job (G4 algorithm, `crates/pile-merge`).
// - A page travels only once it was last saved in this pile (`examine`, via `log::last_seen`):
//   a copy at another path publishes a page only after saving it there (`here`).
// - The bucket (`Store`): write-once chunks `c/(writer, doc, offset)` and manifests
//   `m/(writer, seq)`, each object sealed with the pile's key, the name as associated data
//   (`crypto::Keys::seal`), with a fresh nonce. Manifests aren't locked: the carrier can remove
//   one or write over one (`rollback`, `garble`). Chunks are locked on R2 (`CHUNKS_LOCKED`); a
//   synced folder could lose them too.
// - The carrier between a device and the bucket drops a request, delivers it and loses the answer,
//   or delays it (`inflight`: it lands later, or never, after anything else); a device may die in
//   the middle of a push or a pull and restart (`restart`: its first `dirty::take` is `All`).
// - `push` follows `Sync::push_dirty` (lib.rs:499-675), `pull` follows `Sync::pull` and
//   `pull_manifests`/`newest_usable`/`take_all`/`plan_doc`/`received`/`append_doc`/`land_all`
//   (one wave: the model's pile is small). Full manifests and deltas on a base
//   (`manifest_bytes`) are both modelled: a delta may go whenever a base is usable (`full`
//   picks; the code goes by size).
//
// Claims (docs/PLAN-guarantees.md), every one in `Safety` but the temporal ones:
//   G4  EveryoneConverges (temporal): devices that stop writing end up with the same edits;
//       CausesHeld: a log holds the causes of every edit in it, so its pages can show them all
//   G5  EveryEditArrives (temporal): every accepted edit reaches every device that keeps syncing,
//       or that device is told to update pile; PushOkMeansPublished, LedgerHonest,
//       FileExplainedByLog, NeverTakesUnreadable (safety)
//   G8  SeenNeverGoesBack, RollbackReported (rollback reported, never taken);
//       OneHistoryPerWriter (two histories under one writer never mix anywhere); Confidential
//       (the carrier only ever holds sealed bytes)
//   Formats: FormatRule (once a device has seen another, it never publishes what that one can't
//       read, a delta's base included, unless its own history was already newer when it saw it).
//       It found that a device come down to an older device's format sent deltas on its base in
//       the newer one (fixed 2026-10-30; DESIGN "beforeFix" keeps the old design, which fails).
//
// BUG names a seeded bug for checking that the claims catch it:
//   "none", "olderManifest" (pull takes a manifest older than one taken), "publishBeforeCheck"
//   (push adopts the bucket's newest own manifest without checking its history holds it),
//   "noReadBack" (a taken chunk name taken as this device's own without reading it back),
//   "unsealed" (manifests go up in plaintext), "formatIgnoresSeen" (writes its newest format
//   whatever the devices seen read).
module sync {
  const DOC_LIST: List[str]
  const MAX_EDITS: int
  const MAX_FAULTS: int
  // The newest format this build's log writes (`pile_core::format::WRITES`; 1 in today's build,
  // which the replay runs).
  const LOG_WRITES: int
  const CHUNKS_LOCKED: bool
  const COPY: bool
  // "built": the code as it is; "beforeFix": before FormatRule's fix (a delta on any base);
  // "newestUnchecked": the newest manifest as written never read back (see `checkLatest`).
  const DESIGN: str
  const BUG: str

  pure val FIRST = 1
  pure val DOCS: Set[str] = DOC_LIST.foldl(Set(), (s, d) => s.union(Set(d)))
  pure val DEVICES = Set("A", "B", "K")
  pure val WRITERS = Set("A", "B")
  pure def writerOf(d: str): str = if (d == "B") "B" else "A"
  pure def otherOf(w: str): str = if (w == "A") "B" else "A"
  pure def readsOf(d: str): int = if (d == "B") 1 else 2
  pure def writesOf(d: str): int = if (d == "B") 1 else 2
  pure def logWrites(d: str): int = if (writesOf(d) < LOG_WRITES) writesOf(d) else LOG_WRITES
  pure def max2(a: int, b: int): int = if (a > b) a else b
  pure def min2(a: int, b: int): int = if (a < b) a else b
  pure def maxOf(s: Set[int]): int = s.fold(0, (a, x) => max2(a, x))
  pure def setOf(l: List[a]): Set[a] = l.foldl(Set(), (s, x) => s.union(Set(x)))
  pure def isPrefix(a: List[a], b: List[a]): bool =
    a.length() <= b.length() and b.slice(0, a.length()) == a
  // Orders the documents of a push go up in: they go in parallel, and one that fails stops those
  // not yet started (`upload`, lib.rs:851-861), which is some order with the rest skipped. (The
  // models have at most two documents: both orders.)
  pure val ORDERS: Set[List[str]] = Set(DOC_LIST, DOC_LIST.foldl([], (acc, x) => [x].concat(acc)))

  // ---- Data

  // A record in a segment: an edit (`n` its number among its device's), or bookkeeping (`n` 0:
  // opening, closing, saving, taking in; it carries no writing, and its bytes are its device's).
  type Edit = { by: str, n: int, doc: str }
  type Name = { kind: str, w: str, doc: str, n: int }
  // A chunk: the edits it holds, and the format its segment's first line says.
  type Chunk = { f: int, edits: List[Edit] }
  // A document's entry in a manifest: its segment's format, its chunks (offset, length) tiling it
  // from 0, and their digest (`chain`; a hash is injective here, so the digest is the edits).
  type Entry = { f: int, chunks: List[(int, int)], digest: List[Edit] }
  // `base` 0: a full manifest; else a delta on that full one (only the documents it changed).
  type Manifest = { f: int, reads: int, w: str, seq: int, base: int, docs: str -> Entry }
  // What an object holds: kind "c" a chunk, "m" a manifest, "junk" bytes nobody sealed.
  type Body = { kind: str, chunk: Chunk, man: Manifest }
  // `sealed`: AEAD with the pile's key, `aad` the name it was sealed for; `nonce` tells one
  // sealing of a manifest from another of the same plaintext (each seal draws a fresh nonce).
  type Obj = { aad: Name, body: Body, sealed: bool, nonce: int }
  // A bucket object and what the list says of it (an ETag; a file's inode and time).
  type Stored = { obj: Obj, tag: int }
  type BaseRec = { has: bool, seq: int, obj: Obj, tag: int }
  type Seen = { has: bool, seq: int, base: int, whole: bool, baseWhole: bool, reads: int, newer: bool, f: int, tag: int, baseTag: int }
  // The sync state file (`State`, lib.rs:206-237). `ledger` -1: nothing recorded.
  // `latest`: this device's newest manifest as written (lib.rs `State::latest`).
  type St = { hasPub: bool, pub: Manifest, base: BaseRec, since: Set[str], seen: str -> Seen, ledger: str -> (str -> int), prepared: bool, latest: BaseRec }
  // One device: its own history, its copies of the other writer's (`recv`: the files), its sync
  // state, the format its log writes (`.pile/format`), what it noticed growing (`dirty`), and its
  // pages as files (`file`: the edits the .md text is made of).
  type Dev = {
    hist: str -> List[Edit], segF: str -> int, recv: str -> (str -> Chunk), st: St, agreed: int,
    dirty: Set[str], dirtyAll: bool, file: str -> Set[Edit], n: int,
    // The pages whose last save in this device's history was at this device's own path (a copy
    // of a pile at another path hasn't saved any there yet).
    here: Set[str],
  }
  // What a pull said of the other writer, and the newest of its manifests listed then.
  type Report = { rolledBack: bool, update: bool, gone: bool, skipped: bool, failed: bool, newest: int }

  type World = {
    dev: str -> Dev,
    bucket: Name -> Stored,
    inflight: Set[(Name, Obj)],
    nextTag: int,
    seals: int,                 // manifests sealed so far (each one's nonce)
    cloned: bool,
    faults: int,
    // Ghosts, for the claims.
    written: Set[Edit],
    deps: Edit -> Set[Edit],    // what the page showed when each edit was typed
    shared: Set[Edit],          // A's edits when K was made from it
    refused: Set[str],          // devices a push stopped as forked
    saw: Set[Obj],              // everything devices sent the carrier
    seenHigh: str -> (str -> int),
    hfSeen: str -> (str -> int), // a device's history's newest format when it first saw a writer
    formatBreaks: Set[(str, str)],
    badPush: Set[str],
    unreported: Set[(str, str)],
    lastPush: str -> str,       // "ok" | "forked" | "failed" | ""
    lastPull: str -> Report,
  }

  pure val NO_NAME: Name = { kind: "", w: "", doc: "", n: 0 }
  pure val NO_CHUNK: Chunk = { f: 0, edits: [] }
  pure def fresh(d: str): Manifest = { f: FIRST, reads: readsOf(d), w: writerOf(d), seq: 0, base: 0, docs: Map() }
  pure val NO_MAN: Manifest = { f: FIRST, reads: FIRST, w: "", seq: 0, base: 0, docs: Map() }
  pure val JUNK: Body = { kind: "junk", chunk: NO_CHUNK, man: NO_MAN }
  pure val NO_OBJ: Obj = { aad: NO_NAME, body: JUNK, sealed: false, nonce: 0 }
  pure val NO_BASE: BaseRec = { has: false, seq: 0, obj: NO_OBJ, tag: -1 }
  pure val NO_SEEN: Seen = { has: false, seq: 0, base: 0, whole: false, baseWhole: false, reads: FIRST, newer: false, f: FIRST, tag: -1, baseTag: -1 }
  pure val NO_REPORT: Report = { rolledBack: false, update: false, gone: false, skipped: false, failed: false, newest: 0 }
  pure def mName(w: str, seq: int): Name = { kind: "m", w: w, doc: "", n: seq }
  pure def cName(w: str, doc: str, off: int): Name = { kind: "c", w: w, doc: doc, n: off }
  pure def chunkBody(c: Chunk): Body = { kind: "c", chunk: c, man: NO_MAN }
  pure def manBody(m: Manifest): Body = { kind: "m", chunk: NO_CHUNK, man: m }
  pure def emptyEntry(f: int): Entry = { f: f, chunks: [], digest: [] }
  pure def endOf(cs: List[(int, int)]): int = cs.foldl(0, (a, c) => c._1 + c._2)

  // Whether the pile's key opens `obj` as `name`'s (`Keys::open`: the name is associated data).
  pure def opens(name: Name, obj: Obj): bool = obj.sealed and obj.aad == name

  pure def devices(w: str): Set[str] = DEVICES.filter(d => writerOf(d) == w)
  pure def active(s: World, d: str): bool = d != "K" or s.cloned

  // The newest format among the segments a manifest names (`history_format`, lib.rs:104).
  pure def hfOf(m: Manifest): int = m.docs.keys().fold(FIRST, (a, k) => max2(a, m.docs.get(k).f))
  // The newest format among a device's own segments.
  pure def localHf(me: Dev): int = DOCS.fold(FIRST, (a, k) => max2(a, me.segF.get(k)))
  // The format this device writes: the newest it writes that every device seen reads
  // (`Sync::writing`, lib.rs:420-427).
  pure def writingOf(st: St, d: str): int =
    if (BUG == "formatIgnoresSeen") writesOf(d)
    else max2(FIRST, WRITERS.fold(writesOf(d), (a, v) => if (st.seen.get(v).has) min2(a, st.seen.get(v).reads) else a))
  // What `pile_core::format::writing` says the log writes now.
  pure def logFormat(me: Dev, d: str): int = min2(max2(me.agreed, FIRST), logWrites(d))

  // Everything a device's log holds of a document: its own edits and its copies of the other
  // writer's, which `Doc::open` takes in.
  pure def isEdit(r: Edit): bool = r.n > 0
  pure def bk(d: str, doc: str): Edit = { by: d, n: 0, doc: doc }
  pure def editsIn(l: List[Edit]): Set[Edit] = setOf(l.select(r => isEdit(r)))
  pure def logOf(me: Dev, doc: str): Set[Edit] =
    me.recv.keys().fold(editsIn(me.hist.get(doc)), (a, v) => a.union(editsIn(me.recv.get(v).get(doc).edits)))
  // What a page shows of a log: the edits whose causes (what the page held when each was typed)
  // are all there. The merge places an edit after the version it was typed on, so one whose
  // causes are missing can't be placed.
  pure def shown(deps: Edit -> Set[Edit], log: Set[Edit]): Set[Edit] = log.filter(e => deps.get(e).subseteq(log))

  pure def ownSeqs(b: Name -> Stored, w: str): Set[int] =
    b.keys().filter(nm => nm.kind == "m" and nm.w == w).map(nm => nm.n)
  pure def tagOf(b: Name -> Stored, name: Name): int = if (b.keys().contains(name)) b.get(name).tag else -1
  pure def without(b: Name -> Stored, gone: Set[Name]): Name -> Stored =
    b.keys().exclude(gone).mapBy(k => b.get(k))

  // A manifest's claims are ones its writer could make (`validate`, lib.rs:1235-1307).
  pure def valid(m: Manifest, w: str, seq: int): bool = and {
    m.w == w, m.seq == seq, m.f >= FIRST, m.reads >= m.f, hfOf(m) <= m.f,
    m.base == 0 or m.base < m.seq,
    m.docs.keys().forall(k => {
      val cs = m.docs.get(k).chunks
      cs.indices().forall(i => cs[i]._2 > 0 and cs[i]._1 == (if (i == 0) 0 else cs[i - 1]._1 + cs[i - 1]._2))
    }),
  }

  // `load_manifest` (lib.rs:1204-1230): "missing", "bad" (doesn't open or make sense), "newer"
  // (a format this device can't read), or "ok".
  type Loaded = { kind: str, m: Manifest }
  pure def load(b: Name -> Stored, w: str, seq: int, reads: int): Loaded = {
    val name = mName(w, seq)
    if (not(b.keys().contains(name))) { kind: "missing", m: NO_MAN }
    else {
      val obj = b.get(name).obj
      if (not(opens(name, obj)) or obj.body.kind != "m") { kind: "bad", m: NO_MAN }
      else {
        val m = obj.body.man
        if (m.f > reads) (if (m.w == w and m.seq == seq) { kind: "newer", m: m } else { kind: "bad", m: NO_MAN })
        else if (valid(m, w, seq)) { kind: "ok", m: m }
        else { kind: "bad", m: NO_MAN }
      }
    }
  }
  // `load_base` (lib.rs:1190-1199): a delta's base must be a full manifest.
  pure def loadBase(b: Name -> Stored, w: str, seq: int, reads: int): Loaded = {
    val l = load(b, w, seq, reads)
    if (l.kind == "ok" and l.m.base != 0) { kind: "bad", m: NO_MAN } else l
  }
  // A delta and its base make the full manifest (`Manifest::on`).
  pure def on(delta: Manifest, base: Manifest): Manifest =
    { ...delta, base: 0, docs: base.docs.keys().union(delta.docs.keys()).mapBy(k =>
        if (delta.docs.keys().contains(k)) delta.docs.get(k) else base.docs.get(k)) }

  // ---- Push (`Sync::push_dirty`)

  // `latest_own` (lib.rs:1112-1187): this writer's newest manifest that opens and makes sense,
  // as everything it says, with its base; one in a newer format stops the push.
  type Found = { kind: str, view: Manifest, base: BaseRec, since: Set[str] }
  pure def latestOwn(b: Name -> Stored, w: str, reads: int): Found = {
    val seqs = ownSeqs(b, w)
    val usable = seqs.filter(q => {
      val l = load(b, w, q, reads)
      l.kind == "newer" or (l.kind == "ok" and (l.m.base == 0 or loadBase(b, w, l.m.base, reads).kind == "ok"))
    })
    if (usable.size() == 0) { kind: "none", view: NO_MAN, base: NO_BASE, since: Set() }
    else {
      val q = maxOf(usable)
      val l = load(b, w, q, reads)
      if (l.kind == "newer") { kind: "newer", view: NO_MAN, base: NO_BASE, since: Set() }
      else if (l.m.base == 0) { kind: "ok", view: l.m, base: { has: true, seq: q, obj: b.get(mName(w, q)).obj, tag: -1 }, since: Set() }
      else {
        val bq = l.m.base
        { kind: "ok", view: on(l.m, loadBase(b, w, bq, reads).m),
          base: { has: true, seq: bq, obj: b.get(mName(w, bq)).obj, tag: -1 }, since: l.m.docs.keys() }
      }
    }
  }

  // `check_own` (lib.rs:1031-1068): this device's history holds everything its writer's manifest
  // in the bucket says was published. A segment gone from here is fine only if the device
  // remembers publishing it (`known`).
  pure def holdsAll(me: Dev, m: Manifest): bool =
    m.docs.keys().forall(doc => {
      val e = m.docs.get(doc)
      if (me.segF.get(doc) == 0)
        e.chunks.length() == 0 or (me.st.hasPub and me.st.pub.docs.keys().contains(doc))
      else isPrefix(e.digest, me.hist.get(doc))
    })

  type Up = {
    err: str, bucket: Name -> Stored, inflight: Set[(Name, Obj)], saw: Set[Obj], tag: int,
    view: Manifest, changed: Set[str],
  }

  // One document's growth going up (`upload_doc`, `put_chunk`: lib.rs:886-971): chunk after chunk
  // from where its publication ends; a name already taken must hold this device's own earlier
  // try, which the growth starts with, else the push stops (`forked`).
  pure def uploadDoc(acc: Up, me: Dev, w: str, doc: str, cut: str): Up = {
    val hist = me.hist.get(doc)
    val entry0 = if (acc.view.docs.keys().contains(doc)) acc.view.docs.get(doc) else emptyEntry(FIRST)
    val end = endOf(entry0.chunks)
    val growth = hist.slice(end, hist.length())
    val entry1 = if (end == 0) { ...entry0, f: me.segF.get(doc) } else entry0
    val done = range(0, growth.length()).foldl({ up: acc, at: 0, entry: entry1 }, (l, _i) =>
      if (l.up.err != "" or l.at >= growth.length()) l
      else {
        val off = end + l.at
        val name = cName(w, doc, off)
        val piece = growth.slice(l.at, growth.length())
        val obj = { aad: name, body: chunkBody({ f: entry1.f, edits: piece }), sealed: true, nonce: 0 }
        if (cut == "chunkDrop") { ...l, up: { ...l.up, err: "failed" } }
        else if (cut == "chunkDelay")
          { ...l, up: { ...l.up, err: "failed", inflight: l.up.inflight.union(Set((name, obj))), saw: l.up.saw.union(Set(obj)) } }
        else if (not(l.up.bucket.keys().contains(name))) {
          val up = { ...l.up, bucket: l.up.bucket.put(name, { obj: obj, tag: l.up.tag }), tag: l.up.tag + 1, saw: l.up.saw.union(Set(obj)) }
          { up: up, at: growth.length(),
            entry: { ...l.entry, chunks: l.entry.chunks.append((off, piece.length())), digest: l.entry.digest.concat(piece) } }
        } else {
          val there = l.up.bucket.get(name).obj
          val ownTry = opens(name, there) and there.body.kind == "c" and there.body.chunk.edits.length() > 0
            and isPrefix(there.body.chunk.edits, piece)
          if (BUG == "noReadBack") {
            // Taken as this device's own whatever it holds.
            { up: l.up, at: growth.length(),
              entry: { ...l.entry, chunks: l.entry.chunks.append((off, piece.length())), digest: l.entry.digest.concat(piece) } }
          } else if (ownTry) {
            val n = there.body.chunk.edits.length()
            { up: l.up, at: l.at + n,
              entry: { ...l.entry, chunks: l.entry.chunks.append((off, n)), digest: l.entry.digest.concat(piece.slice(0, n)) } }
          } else { ...l, up: { ...l.up, err: "forked" } }
        }
      })
    if (done.up.err != "" or growth.length() == 0) done.up
    else { ...done.up, view: { ...done.up.view, docs: done.up.view.docs.put(doc, done.entry) }, changed: done.up.changed.union(Set(doc)) }
  }

  // Whether what a successful push leaves says all of this device's history of the pages last
  // saved in this pile, intact in the bucket (the monitor behind PushOkMeansPublished).
  pure def published(b: Name -> Stored, me: Dev, w: str, view: Manifest): bool =
    DOCS.filter(doc => me.here.contains(doc)).forall(doc => {
      val hist = me.hist.get(doc)
      val edits = hist.select(r => isEdit(r)).length()
      edits == 0 or and {
        view.docs.keys().contains(doc),
        isPrefix(view.docs.get(doc).digest, hist),
        view.docs.get(doc).digest.select(r => isEdit(r)).length() == edits,
        view.docs.get(doc).chunks.foldl(true, (ok, c) => {
          val name = cName(w, doc, c._1)
          ok and b.keys().contains(name) and opens(name, b.get(name).obj) and b.get(name).obj.body.kind == "c"
            and b.get(name).obj.body.chunk.edits == hist.slice(c._1, c._1 + c._2)
        }),
      }
    })

  pure def doPush(s: World, d: str, cut: str, restart: bool, full: bool, order: List[str]): World = {
    val me0 = s.dev.get(d)
    val w = writerOf(d)
    val st0 = me0.st
    // `prepare` (lib.rs:440-469), until a push saves that it's done: every page is opened and
    // closed, which is bookkeeping in its segment (and notes the page as grown).
    val pages = DOCS.filter(doc => me0.segF.get(doc) > 0)
    val me = if (st0.prepared) me0 else { ...me0,
      hist: DOCS.mapBy(doc => if (pages.contains(doc)) me0.hist.get(doc).append(bk(d, doc)) else me0.hist.get(doc)),
      dirty: me0.dirty.union(pages) }
    val seqs = ownSeqs(s.bucket, w)
    val inBucket = maxOf(seqs)
    // What was published: this device's record when the bucket agrees; all again when the
    // bucket is behind (another bucket, or one rolled back); else the bucket's newest own
    // manifest, once this device's history is shown to hold it (lib.rs:514-546).
    val found = latestOwn(s.bucket, w, readsOf(d))
    val start =
      if (st0.hasPub and st0.pub.seq == inBucket)
        { err: "", view: st0.pub, base: st0.base, since: st0.since, publish: false, walkAll: me.dirtyAll }
      else if (st0.hasPub and st0.pub.seq > inBucket)
        { err: "", view: { ...fresh(d), seq: st0.pub.seq }, base: NO_BASE, since: Set(), publish: true, walkAll: true }
      else if (found.kind == "newer")
        { err: "failed", view: NO_MAN, base: NO_BASE, since: Set(), publish: false, walkAll: true }
      else if (found.kind == "ok")
        (if (BUG == "publishBeforeCheck" or holdsAll(me, found.view))
           { err: "", view: found.view, base: found.base, since: found.since, publish: true, walkAll: true }
         else { err: "forked", view: NO_MAN, base: NO_BASE, since: Set(), publish: false, walkAll: true })
      else { err: "", view: fresh(d), base: NO_BASE, since: Set(), publish: true, walkAll: true }
    // The base as this device wrote it: gone, or something else in its place, and a full one
    // goes again (lib.rs:554-575).
    val b0 = start.base
    val bName = mName(w, b0.seq)
    val bListed = s.bucket.keys().contains(bName)
    val bKnown = bListed and s.bucket.get(bName).tag == b0.tag
    val bHolds = bListed and s.bucket.get(bName).obj == b0.obj
    val base1 = if (not(b0.has) or bKnown) b0 else if (bHolds) { ...b0, tag: s.bucket.get(bName).tag } else NO_BASE
    val publish1 = start.publish or (b0.has and not(bKnown) and not(bHolds))
    // The documents looked at (`dirty`, or all), and those whose segment is shorter than what was
    // published (`examine`, lib.rs:775-786).
    val look = if (start.walkAll) DOCS.filter(doc => me.segF.get(doc) > 0) else me.dirty.filter(doc => me.segF.get(doc) > 0)
    val shrunk = look.exists(doc => start.view.docs.keys().contains(doc)
      and me.hist.get(doc).length() < endOf(start.view.docs.get(doc).chunks))
    // Growth that's only bookkeeping waits for writing to go with, unless this push publishes
    // anyway (lib.rs:605-622; time doesn't pass here, so `HOLD_SECS` never runs out). Only pages
    // last saved in this pile travel (`examine`, lib.rs:811-817): one a copy at another path
    // hasn't saved there yet stays out, and out of `dirty`.
    val grown = look.filter(doc => me.here.contains(doc) and me.hist.get(doc).length() > endOf(
      if (start.view.docs.keys().contains(doc)) start.view.docs.get(doc).chunks else []))
    val writing = grown.exists(doc => me.hist.get(doc).slice(
      endOf(if (start.view.docs.keys().contains(doc)) start.view.docs.get(doc).chunks else []),
      me.hist.get(doc).length()).select(r => isEdit(r)).length() > 0)
    val held = if (not(publish1) and not(writing)) grown else Set()
    val upInit: Up = { err: "", bucket: s.bucket, inflight: s.inflight, saw: s.saw, tag: s.nextTag, view: start.view, changed: Set() }
    val up = if (start.err != "" or shrunk) upInit else order.foldl(upInit, (acc, doc) =>
      if (acc.err != "" or not(grown.contains(doc)) or held.contains(doc)) acc else uploadDoc(acc, me, w, doc, cut))
    val err1 = if (start.err != "") start.err else if (shrunk) "forked" else up.err
    // The format it says: what every device seen reads, never less than the newest in what it
    // has published (lib.rs:633-638).
    val f = max2(writingOf(st0, d), hfOf(up.view))
    val pubCut = cut == "manDrop" or cut == "manDelay" or cut == "manThrough"
    val view2 = { ...up.view, f: f, reads: readsOf(d) }
    val publish2 = publish1 or up.changed.size() > 0 or up.view.f != f or up.view.reads != readsOf(d)
    // The newest manifest as written, when nothing else goes and it isn't the base: read back
    // only when the list's tag differs from the one last seen; written over, it goes again
    // (DESIGN "newestUnchecked": before this check).
    val l0 = st0.latest
    val lName = mName(w, l0.seq)
    val lListed = s.bucket.keys().contains(lName)
    val checkLatest = DESIGN != "newestUnchecked" and not(publish2) and l0.has and l0.seq == up.view.seq
      and not(base1.has and base1.seq == l0.seq)
    val lKnown = lListed and s.bucket.get(lName).tag == l0.tag
    val lHolds = lListed and s.bucket.get(lName).obj == l0.obj
    val latest1 = if (checkLatest and not(lKnown) and lHolds) { ...l0, tag: s.bucket.get(lName).tag } else l0
    val publish3 = publish2 or (checkLatest and not(lKnown) and not(lHolds))
    val since2 = start.since.union(up.changed)
    val seq = max2(up.view.seq, inBucket) + 1
    val writes = publish3 or up.view.seq == 0
    // A delta only on a base in no newer format than it says, so a device that reads this one's
    // format reads its base too (lib.rs `manifest_bytes`; DESIGN "beforeFix": on any base).
    val usable = base1.has and seqs.contains(base1.seq)
      and (DESIGN == "beforeFix" or base1.obj.body.man.f <= f)
    val delta = usable and not(full)
    val man: Manifest =
      if (delta) { ...view2, seq: seq, base: base1.seq, docs: since2.filter(k => view2.docs.keys().contains(k)).mapBy(k => view2.docs.get(k)) }
      else { ...view2, seq: seq, base: 0 }
    val name = mName(w, seq)
    val obj = { aad: name, body: manBody(man), sealed: BUG != "unsealed", nonce: s.seals + 1 }
    val seals = if (writes and err1 == "") s.seals + 1 else s.seals
    val free = not(up.bucket.keys().contains(name))
    val there = if (free) NO_OBJ else up.bucket.get(name).obj
    val sameThere = not(free) and opens(name, there) and there.body == manBody(man)
    // The manifest's put (lib.rs:639-658), or the carrier's way with it.
    val manErr =
      if (not(writes)) ""
      else if (pubCut) "failed"
      else if (free or sameThere) ""
      else "forked"
    val bucket2 =
      if (writes and free and (cut == "manThrough" or (not(pubCut) and manErr == "")))
        up.bucket.put(name, { obj: obj, tag: up.tag })
      else up.bucket
    val tag2 = if (bucket2 != up.bucket) up.tag + 1 else up.tag
    val inflight2 = if (writes and cut == "manDelay") up.inflight.union(Set((name, obj))) else up.inflight
    val saw2 = if (writes and (cut == "manDelay" or cut == "manThrough" or (not(pubCut) and manErr == ""))) up.saw.union(Set(obj)) else up.saw
    val err = if (err1 != "") err1 else manErr
    // The world after a push that stopped (whatever went up stays) ...
    val failedWorld = {
      ...s,
      bucket: if (err1 != "") up.bucket else bucket2,
      inflight: if (err1 != "") up.inflight else inflight2,
      saw: if (err1 != "") up.saw else saw2,
      nextTag: if (err1 != "") up.tag else tag2,
      seals: seals,
      // `format::agree` runs once what grew went up.
      dev: s.dev.set(d, { ...me, dirtyAll: me.dirtyAll or restart,
        agreed: if (err1 != "") me.agreed else min2(f, logWrites(d)) }),
      refused: if (err == "forked") s.refused.union(Set(d)) else s.refused,
      lastPush: s.lastPush.set(d, err),
    }
    // ... and after one that went through.
    val newBase: BaseRec =
      if (not(writes)) base1
      else if (delta) base1
      else { has: true, seq: seq, obj: if (free) obj else there, tag: -1 }
    val pubView = if (writes) { ...view2, seq: seq, base: 0 } else view2
    val st1 = { ...st0, hasPub: true, pub: pubView, base: newBase, since: if (writes and not(delta)) Set() else since2, prepared: true,
      latest: if (writes) { has: true, seq: seq, obj: if (free) obj else there, tag: -1 } else latest1 }
    val me1 = { ...me, st: st1, agreed: min2(f, logWrites(d)), dirty: held, dirtyAll: false }
    // FormatRule's monitor: what a device seen must read to take this manifest (the manifest and,
    // for a delta, its base), against what it reads.
    val need = if (delta) max2(man.f, s.bucket.get(mName(w, base1.seq)).obj.body.man.f) else man.f
    val breaks = if (not(writes)) Set() else
      WRITERS.filter(v => st0.seen.get(v).has and need > st0.seen.get(v).reads and s.hfSeen.get(d).get(v) <= st0.seen.get(v).reads)
             .map(v => (d, v))
    val okWorld = {
      ...s,
      bucket: bucket2, inflight: inflight2, saw: saw2, nextTag: tag2, seals: seals,
      dev: s.dev.set(d, me1),
      formatBreaks: s.formatBreaks.union(breaks),
      badPush: if (published(bucket2, me, w, pubView)) s.badPush else s.badPush.union(Set(d)),
      lastPush: s.lastPush.set(d, "ok"),
    }
    if (err != "") failedWorld else okWorld
  }

  // ---- Pull (`Sync::pull`)

  // `newest_usable` (lib.rs:1514-1559): the newest manifest of `v` that can be taken, with its
  // base unless the base was taken whole already; damaged ones skipped.
  type Usable = { kind: str, m: Manifest, hasBase: bool, base: Manifest, skipped: bool }
  pure def skipBase(before: Seen, q: int): bool =
    before.has and before.base == q and before.baseWhole and not(before.newer)
  pure def newestUsable(b: Name -> Stored, v: str, reads: int, before: Seen): Usable = {
    val seqs = ownSeqs(b, v)
    val ok = seqs.filter(q => {
      val l = load(b, v, q, reads)
      l.kind == "newer" or (l.kind == "ok" and (l.m.base == 0 or skipBase(before, l.m.base)
        or loadBase(b, v, l.m.base, reads).kind == "ok" or loadBase(b, v, l.m.base, reads).kind == "newer"))
    })
    if (ok.size() == 0) { kind: "none", m: NO_MAN, hasBase: false, base: NO_MAN, skipped: seqs.size() > 0 }
    else {
      val q = maxOf(ok)
      val l = load(b, v, q, reads)
      val skipped = seqs.exists(x => x > q)
      if (l.kind == "newer") { kind: "newer", m: l.m, hasBase: false, base: NO_MAN, skipped: skipped }
      else if (l.m.base == 0 or skipBase(before, l.m.base)) { kind: "ok", m: l.m, hasBase: false, base: NO_MAN, skipped: skipped }
      else {
        val lb = loadBase(b, v, l.m.base, reads)
        // A base in a newer format: what's returned is the base's head (lib.rs:1546).
        if (lb.kind == "newer") { kind: "newer", m: lb.m, hasBase: false, base: NO_MAN, skipped: skipped }
        else { kind: "ok", m: l.m, hasBase: true, base: lb.m, skipped: skipped }
      }
    }
  }

  // One document of `v`'s taken in (`plan_doc` with `received`, then `append_doc`): the copy here
  // is put right against the ledger (bytes past it cut; one never ledgered checked chunk by
  // chunk), then the chunks it lacks are appended whole, in order.
  type Took = { err: str, file: Chunk, ledger: int, came: bool, complete: bool }
  pure def pullDoc(b: Name -> Stored, me: Dev, d: str, v: str, doc: str, entry: Entry, cut: str): Took = {
    val file0 = me.recv.get(v).get(doc)
    val len = file0.edits.length()
    val taken = me.st.ledger.get(v).get(doc)
    // `verified_len`: how far the copy matches the chunks, from the start.
    val ver = entry.chunks.foldl({ err: "", good: 0, stop: false }, (a, c) =>
      if (a.err != "" or a.stop or c._1 + c._2 > len) { ...a, stop: true }
      else if (cut == "chunkGet") { ...a, err: "failed" }
      else {
        val name = cName(v, doc, c._1)
        if (not(b.keys().contains(name))) { ...a, stop: true }
        else if (not(opens(name, b.get(name).obj)) or b.get(name).obj.body.kind != "c") { ...a, err: "invalid" }
        else if (b.get(name).obj.body.chunk.edits == file0.edits.slice(c._1, c._1 + c._2)) { ...a, good: c._1 + c._2 }
        else { ...a, stop: true }
      })
    val needsCheck = not(taken >= 0 and len >= taken) and len > 0
    val have0 = if (taken >= 0 and len >= taken) taken else if (len == 0) 0 else ver.good
    if (needsCheck and ver.err != "") { err: ver.err, file: file0, ledger: taken, came: false, complete: false }
    else {
      val file1 = if (have0 == 0) NO_CHUNK else { f: file0.f, edits: file0.edits.slice(0, have0) }
      val t = entry.chunks.foldl({ err: "", file: file1, have: have0, came: false, complete: true, stop: false }, (a, c) =>
        if (a.err != "" or a.stop or c._1 + c._2 <= a.have) a
        else if (c._1 != a.have) { ...a, err: "invalid" }
        else if (cut == "chunkGet") { ...a, err: "failed" }
        else {
          val name = cName(v, doc, c._1)
          if (not(b.keys().contains(name))) { ...a, complete: false, stop: true }
          else {
            val obj = b.get(name).obj
            if (not(opens(name, obj)) or obj.body.kind != "c" or obj.body.chunk.edits.length() != c._2) { ...a, err: "invalid" }
            else if (c._1 == 0 and obj.body.chunk.f > readsOf(d)) { ...a, err: "newer" }
            else {
              val ch = obj.body.chunk
              { ...a, file: { f: if (c._1 == 0) ch.f else a.file.f, edits: a.file.edits.concat(ch.edits) },
                have: a.have + c._2, came: a.came or ch.edits.length() > 0 }
            }
          }
        })
      { err: t.err, file: t.file, ledger: t.have, came: t.err == "" and (t.came or me.segF.get(doc) == 0),
        complete: t.err == "" and t.complete }
    }
  }

  pure def doPull(s: World, d: str, cut: str): World = {
    val me = s.dev.get(d)
    val v = otherOf(writerOf(d))
    val st0 = me.st
    val seqs = ownSeqs(s.bucket, v)
    val listed = seqs.size() > 0
    val before = st0.seen.get(v)
    val newest = maxOf(seqs)
    val newestTag = tagOf(s.bucket, mName(v, newest))
    val same = listed and newestTag == before.tag
    val checks = BUG != "olderManifest"
    // An older number than one taken is a rollback (lib.rs:1383-1388).
    val rolled1 = checks and before.has and listed and newest < before.seq
    val updateSkip = before.has and newest == before.seq and before.newer and before.f > readsOf(d) and same
    // Copies changed outside sync (cut short, added to) are read again (lib.rs:1398-1404).
    val intact = DOCS.forall(doc => st0.ledger.get(v).get(doc) < 0
      or me.recv.get(v).get(doc).edits.length() == st0.ledger.get(v).get(doc))
    val baseTag = tagOf(s.bucket, mName(v, before.base))
    val bef = { ...before, whole: before.whole and intact,
      baseWhole: before.baseWhole and intact and (baseTag == -1 or baseTag == before.baseTag) }
    val nothingNew = before.has and newest == before.seq and bef.whole and same
    val proceed = listed and not(rolled1) and not(updateSkip) and not(nothingNew)
    val got = newestUsable(s.bucket, v, readsOf(d), bef)
    val gotSeq = got.m.seq
    // What it takes, if anything.
    val rolled2 = proceed and got.kind != "none" and checks and before.has and before.seq > gotSeq
    val baseSeq = if (got.m.base == 0) got.m.seq else got.m.base
    val olderBase = proceed and got.kind == "ok" and checks and before.has and before.base > baseSeq
    val takes = proceed and got.kind == "ok" and not(rolled2) and not(olderBase)
    val docs: str -> Entry =
      if (got.m.base == 0) got.m.docs
      else if (not(got.hasBase)) got.m.docs
      else on(got.m, got.base).docs
    val fromBase = got.m.base == 0 or got.hasBase
    val inDelta = got.m.docs.keys()
    val took: str -> Took = docs.keys().mapBy(doc => pullDoc(s.bucket, me, d, v, doc, docs.get(doc), cut))
    val whole = docs.keys().forall(doc => took.get(doc).complete)
    val baseWhole = docs.keys().forall(doc => took.get(doc).complete or inDelta.contains(doc))
    val newerDocs = docs.keys().exists(doc => took.get(doc).err == "newer")
    val failedManifests = proceed and cut == "manGet"
    val seenNew: Seen =
      if (not(proceed) or failedManifests) before
      else if (got.kind == "newer" and not(rolled2))
        { has: true, seq: gotSeq, base: if (before.has) before.base else 0, whole: false,
          baseWhole: before.has and bef.baseWhole, reads: got.m.reads, newer: true, f: got.m.f,
          tag: tagOf(s.bucket, mName(v, gotSeq)), baseTag: if (before.has) before.baseTag else -1 }
      else if (takes)
        { has: true, seq: gotSeq, base: baseSeq, whole: whole,
          baseWhole: if (fromBase) baseWhole else before.has and bef.baseWhole,
          reads: got.m.reads, newer: false, f: got.m.f, tag: tagOf(s.bucket, mName(v, gotSeq)),
          baseTag: if (fromBase) tagOf(s.bucket, mName(v, baseSeq)) else before.baseTag }
      else before
    val tookAny = takes and not(failedManifests)
    val recv1 = if (tookAny) DOCS.mapBy(doc => if (docs.keys().contains(doc)) took.get(doc).file else me.recv.get(v).get(doc)) else me.recv.get(v)
    val ledger1 = if (tookAny) DOCS.mapBy(doc => if (docs.keys().contains(doc)) took.get(doc).ledger else st0.ledger.get(v).get(doc)) else st0.ledger.get(v)
    val changed = if (tookAny) docs.keys().filter(doc => took.get(doc).came) else Set()
    val st1 = { ...st0, seen: st0.seen.set(v, seenNew), ledger: st0.ledger.set(v, ledger1) }
    val report = {
      rolledBack: rolled1 or rolled2,
      update: (proceed and not(failedManifests) and got.kind == "newer" and not(rolled2)) or updateSkip or (tookAny and newerDocs),
      gone: before.has and not(listed),
      skipped: proceed and not(failedManifests) and got.skipped,
      failed: failedManifests,
      newest: newest,
    }
    // RollbackReported's monitor: the newest the bucket offers is older than what was taken.
    val offered = if (proceed and not(failedManifests) and got.kind != "none") gotSeq else newest
    val shouldReport = before.has and listed and offered < before.seq
    // Pages land as their chunks come (`take_all`), each wave's before the state is saved: a
    // crash before the save leaves the copies and the format agreed (`crashBeforeLand`), and the
    // pages landed too (`crashBeforeSave`); the state stays as it was.
    val crashed = cut == "crashBeforeSave" or cut == "crashBeforeLand"
    val saved = not(crashed) and not(failedManifests)
    // The format agreed before anything lands: what the saved state will make it, but never
    // newer than now (the state that would raise it isn't saved yet).
    val agreed1 = min2(max2(writingOf(st1, d), if (st1.hasPub) hfOf(st1.pub) else FIRST), logWrites(d))
    val agreed0 = if (tookAny and docs.keys().size() > 0) min2(me.agreed, agreed1) else me.agreed
    val me1 = { ...me, recv: me.recv.set(v, recv1), agreed: agreed0 }
    // `land` (`land_all`): each page that gained edits takes them in, or is made; this device's
    // segment of it opens (in the format agreed) if it hadn't one.
    val lands = not(failedManifests) and cut != "crashBeforeLand"
    val me2 = if (not(lands)) me1
      else {
        // Opening the page (or making it) writes bookkeeping in this device's segment of it.
        val segF = DOCS.mapBy(doc => if (changed.contains(doc) and me1.segF.get(doc) == 0) logFormat(me1, d) else me1.segF.get(doc))
        val hist = DOCS.mapBy(doc => if (changed.contains(doc)) me1.hist.get(doc).append(bk(d, doc)) else me1.hist.get(doc))
        val me1s = { ...me1, segF: segF, hist: hist, dirty: me1.dirty.union(changed), here: me1.here.union(changed) }
        { ...me1s, file: DOCS.mapBy(doc => if (changed.contains(doc)) shown(s.deps, logOf(me1s, doc)) else me1.file.get(doc)) }
      }
    val me3 = if (not(saved)) { ...me2, dirtyAll: me2.dirtyAll or crashed }
      else { ...me2, st: st1, agreed: agreed1 }
    {
      ...s,
      dev: s.dev.set(d, me3),
      seenHigh: if (saved and seenNew.has) s.seenHigh.set(d, s.seenHigh.get(d).set(v, max2(s.seenHigh.get(d).get(v), seenNew.seq))) else s.seenHigh,
      hfSeen: if (saved and seenNew.has and not(before.has)) s.hfSeen.set(d, s.hfSeen.get(d).set(v, localHf(me))) else s.hfSeen,
      unreported: if (shouldReport and not(report.rolledBack) and not(failedManifests)) s.unreported.union(Set((d, v))) else s.unreported,
      lastPull: s.lastPull.set(d, report),
    }
  }

  // ---- The world

  pure def initDev(d: str): Dev = {
    hist: DOCS.mapBy(_ => []),
    segF: DOCS.mapBy(_ => 0),
    recv: WRITERS.exclude(Set(writerOf(d))).mapBy(_ => DOCS.mapBy(_ => NO_CHUNK)),
    st: { hasPub: false, pub: fresh(d), base: NO_BASE, since: Set(),
          seen: WRITERS.mapBy(_ => NO_SEEN),
          ledger: WRITERS.exclude(Set(writerOf(d))).mapBy(_ => DOCS.mapBy(_ => -1)), prepared: false, latest: NO_BASE },
    agreed: FIRST,
    dirty: Set(),
    // A process's first `dirty::take` says `All`.
    dirtyAll: true,
    file: DOCS.mapBy(_ => Set()),
    here: Set(),
    n: 0,
  }

  var s: World

  action init = s' = {
    dev: DEVICES.mapBy(d => initDev(d)),
    bucket: Map(),
    inflight: Set(),
    nextTag: 1,
    seals: 0,
    cloned: false,
    faults: 0,
    written: Set(),
    deps: Map(),
    shared: Set(),
    refused: Set(),
    saw: Set(),
    seenHigh: DEVICES.mapBy(_ => WRITERS.mapBy(_ => 0)),
    hfSeen: DEVICES.mapBy(_ => WRITERS.mapBy(_ => 0)),
    formatBreaks: Set(),
    badPush: Set(),
    unreported: Set(),
    lastPush: DEVICES.mapBy(_ => ""),
    lastPull: DEVICES.mapBy(_ => NO_REPORT),
  }

  // A device writes on a page (`Doc::open`, an edit, `close`): the page takes in everything its
  // log holds, and the edit goes in this device's segment (opened now if it had none).
  action write(d: str, doc: str): bool = {
    val me = s.dev.get(d)
    val e = { by: d, n: me.n + 1, doc: doc }
    val segF = if (me.segF.get(doc) == 0) me.segF.set(doc, logFormat(me, d)) else me.segF
    val hist = me.hist.set(doc, me.hist.get(doc).append(e))
    val page = shown(s.deps, logOf(me, doc))
    all {
      active(s, d), me.n < MAX_EDITS,
      s' = { ...s,
        dev: s.dev.set(d, { ...me, n: me.n + 1, segF: segF, hist: hist, dirty: me.dirty.union(Set(doc)), here: me.here.union(Set(doc)),
          file: me.file.set(doc, page.union(Set(e))) }),
        written: s.written.union(Set(e)),
        deps: s.deps.put(e, page) },
    }
  }

  pure val PUSH_CUTS = Set("chunkDrop", "chunkDelay", "manDrop", "manDelay", "manThrough")
  pure val PULL_CUTS = Set("manGet", "chunkGet", "crashBeforeSave", "crashBeforeLand")

  def faulty(cut: str): bool = cut == "none" or s.faults < MAX_FAULTS
  def countFault(w: World, cut: str): World = if (cut == "none") w else { ...w, faults: w.faults + 1 }

  // `Sync::push`, perhaps cut off part way (`cut`), perhaps then restarted.
  action push(d: str, cut: str, restart: bool, full: bool, order: List[str]): bool = all {
    active(s, d), faulty(cut), cut != "none" or not(restart),
    s' = countFault(doPush(s, d, cut, restart, full, order), cut),
  }

  // `Sync::pull`, perhaps cut off or killed part way.
  action pull(d: str, cut: str): bool = all {
    active(s, d), faulty(cut),
    s' = countFault(doPull(s, d, cut), cut),
  }

  // `Sync::run`: push, then pull if the push went through.
  pure def doSync(w: World, d: str, full: bool, order: List[str]): World = {
    val p = doPush(w, d, "none", false, full, order)
    if (p.lastPush.get(d) == "ok") doPull(p, d, "none") else p
  }
  action sync(d: str, full: bool, order: List[str]): bool = all {
    active(s, d),
    s' = doSync(s, d, full, order),
  }

  // A delayed request lands now, if the name is still free.
  action deliver(x: (Name, Obj)): bool = all {
    s.inflight.contains(x),
    s' = { ...s, inflight: s.inflight.exclude(Set(x)),
      bucket: if (s.bucket.keys().contains(x._1)) s.bucket else s.bucket.put(x._1, { obj: x._2, tag: s.nextTag }),
      nextTag: s.nextTag + 1 },
  }

  // A delayed request never lands.
  action lose(x: (Name, Obj)): bool = all {
    s.inflight.contains(x), s.faults < MAX_FAULTS,
    s' = { ...s, inflight: s.inflight.exclude(Set(x)), faults: s.faults + 1 },
  }

  // Where what a writer's manifests in `b` name of a document ends, at the furthest.
  pure def namedEnd(b: Name -> Stored, v: str, doc: str): int =
    ownSeqs(b, v).fold(0, (a, q) => {
      val o = b.get(mName(v, q)).obj
      if (o.body.kind == "m" and o.body.man.docs.keys().contains(doc)) max2(a, endOf(o.body.man.docs.get(doc).chunks)) else a
    })

  // The bucket goes back: a writer's newest manifest goes (a leaked token, a restored backup of
  // the bucket); unless chunks are locked, the chunks no remaining manifest names may go with it.
  action rollback(v: str, dropChunks: bool): bool = {
    val seqs = ownSeqs(s.bucket, v)
    val newest = maxOf(seqs)
    val rest = without(s.bucket, Set(mName(v, newest)))
    val chunks = rest.keys().filter(nm => nm.kind == "c" and nm.w == v and nm.n >= namedEnd(rest, v, nm.doc))
    all {
      seqs.size() > 0, s.faults < MAX_FAULTS, not(dropChunks) or not(CHUNKS_LOCKED),
      s' = { ...s, bucket: if (dropChunks) without(rest, chunks) else rest, faults: s.faults + 1 },
    }
  }

  // Something else written over one of a writer's manifests (manifests aren't locked).
  action garble(v: str, seq: int): bool = all {
    s.bucket.keys().contains(mName(v, seq)), s.faults < MAX_FAULTS,
    s' = { ...s, bucket: s.bucket.set(mName(v, seq), { obj: { aad: mName(v, seq), body: JUNK, sealed: false, nonce: 0 }, tag: s.nextTag }),
      nextTag: s.nextTag + 1, faults: s.faults + 1 },
  }

  // A copy of A's disk or app data starts syncing as A (a cloned Mac, a restored backup), at the
  // same path as A's pile (`samePath`) or another.
  action clone(samePath: bool): bool = all {
    COPY, not(s.cloned),
    s' = { ...s, cloned: true,
      dev: s.dev.set("K", { ...s.dev.get("A"), n: 0, dirty: Set(), dirtyAll: true,
        here: if (samePath) s.dev.get("A").here else Set() }),
      shared: DOCS.fold(Set(), (a, doc) => a.union(setOf(s.dev.get("A").hist.get(doc)))),
      seenHigh: s.seenHigh.set("K", s.seenHigh.get("A")),
      hfSeen: s.hfSeen.set("K", s.hfSeen.get("A")) },
  }

  // Each kind of step picks only what it uses, so the checkers don't see one step many times.
  pure val PUSHES: Set[(str, bool)] =
    Set(("none", false)).union(PUSH_CUTS.map(c => (c, false))).union(PUSH_CUTS.map(c => (c, true)))

  action step = any {
    nondet d = DEVICES.oneOf()
    nondet doc = DOCS.oneOf()
    write(d, doc),
    nondet d = DEVICES.oneOf()
    nondet p = PUSHES.oneOf()
    nondet full = Set(true, false).oneOf()
    nondet order = ORDERS.oneOf()
    push(d, p._1, p._2, full, order),
    nondet d = DEVICES.oneOf()
    nondet pullCut = PULL_CUTS.union(Set("none")).oneOf()
    pull(d, pullCut),
    nondet d = DEVICES.oneOf()
    nondet full = Set(true, false).oneOf()
    nondet order = ORDERS.oneOf()
    sync(d, full, order),
    nondet v = WRITERS.oneOf()
    nondet dropChunks = Set(true, false).oneOf()
    rollback(v, dropChunks),
    nondet v = WRITERS.oneOf()
    nondet seq = 1.to(6).oneOf()
    garble(v, seq),
    all { s.inflight.size() > 0, nondet x = s.inflight.oneOf() deliver(x) },
    all { s.inflight.size() > 0, nondet x = s.inflight.oneOf() lose(x) },
    nondet samePath = Set(true, false).oneOf()
    clone(samePath),
  }

  // The steps the replay drives the real code through (crates/pile-specs/tests/sync.rs): one
  // document, and full manifests always (the real code sends a delta only once it's under a
  // quarter of its base, which a one-page pile never is).
  action stepReplay = any {
    nondet d = DEVICES.oneOf()
    nondet doc = DOCS.oneOf()
    write(d, doc),
    nondet d = DEVICES.oneOf()
    nondet pushCut = PUSH_CUTS.union(Set("none")).oneOf()
    nondet restart = Set(true, false).oneOf()
    push(d, pushCut, restart, true, DOC_LIST),
    nondet d = DEVICES.oneOf()
    nondet pullCut = PULL_CUTS.union(Set("none")).oneOf()
    pull(d, pullCut),
    nondet d = DEVICES.oneOf()
    sync(d, true, DOC_LIST),
    nondet v = WRITERS.oneOf()
    rollback(v, false),
    nondet v = WRITERS.oneOf()
    nondet seq = 1.to(6).oneOf()
    garble(v, seq),
    all { s.inflight.size() > 0, nondet x = s.inflight.oneOf() deliver(x) },
    all { s.inflight.size() > 0, nondet x = s.inflight.oneOf() lose(x) },
    // The replay's copy is a folder of its own, at another path.
    clone(false),
  }

  // Formats with deltas, for the replay: A, with pages of its own besides the model's, sends a
  // delta whenever it has a usable base (as the real code does once a delta is under a quarter of
  // its base); B, with none, always a full one. No faults.
  action stepDelta = {
    nondet d = DEVICES.oneOf()
    nondet doc = DOCS.oneOf()
    any {
      write(d, doc),
      push(d, "none", false, d == "B", DOC_LIST),
      pull(d, "none"),
      sync(d, d == "B", DOC_LIST),
    }
  }

  // ---- Claims

  // G8: the carrier only ever holds sealed bytes: everything a device sent it is sealed with the
  // pile's key (what its names reveal is checked on the real bytes by the replay).
  val Confidential: bool = s.saw.forall(o => o.sealed)

  // G8: a device never takes a manifest older than one it took (a rollback is never applied).
  val SeenNeverGoesBack: bool = DEVICES.forall(d => WRITERS.forall(v =>
    not(s.dev.get(d).st.seen.get(v).has) or s.dev.get(d).st.seen.get(v).newer
    or s.dev.get(d).st.seen.get(v).seq == s.seenHigh.get(d).get(v)))

  // G8: when the newest a writer's manifests offer is older than what was taken, the pull says so.
  val RollbackReported: bool = s.unreported == Set()

  // G8: two histories under one writer (a device and its copy) never mix: what any device holds
  // of another writer is a prefix of one device's history of that writer.
  val OneHistoryPerWriter: bool = DEVICES.forall(d => active(s, d) implies
    s.dev.get(d).recv.keys().forall(v => DOCS.forall(doc =>
      devices(v).exists(x => active(s, x) and isPrefix(s.dev.get(d).recv.get(v).get(doc).edits, s.dev.get(x).hist.get(doc))))))

  // G5: a push that says it went through has published all of this device's history, intact.
  val PushOkMeansPublished: bool = s.badPush == Set()

  // G5: the ledger never says more was taken in than the copy here holds.
  val LedgerHonest: bool = DEVICES.forall(d => s.dev.get(d).st.ledger.keys().forall(v => DOCS.forall(doc =>
    s.dev.get(d).st.ledger.get(v).get(doc) <= s.dev.get(d).recv.get(v).get(doc).edits.length())))

  // G5 (and G2 across devices): a page never holds an edit its device's log can't reproduce.
  val FileExplainedByLog: bool = DEVICES.forall(d => DOCS.forall(doc =>
    s.dev.get(d).file.get(doc).subseteq(logOf(s.dev.get(d), doc))))

  // A's history and its copy's have gone different ways.
  val diverged: bool = s.cloned and DOCS.exists(doc =>
    not(isPrefix(s.dev.get("A").hist.get(doc), s.dev.get("K").hist.get(doc)))
    and not(isPrefix(s.dev.get("K").hist.get(doc), s.dev.get("A").hist.get(doc))))

  // G4/G5: a device's log holds the causes of every edit in it, so its pages can show them all;
  // for A and its copy only while their histories haven't gone different ways (after that, the
  // one that pulls the other writer's edits made on the other history can't place them).
  val CausesHeld: bool = DEVICES.forall(d => (active(s, d) and (writerOf(d) == "B" or not(diverged))) implies
    DOCS.forall(doc => shown(s.deps, logOf(s.dev.get(d), doc)) == logOf(s.dev.get(d), doc)))

  // Formats: a device never takes in writing in a format it can't read.
  val NeverTakesUnreadable: bool = DEVICES.forall(d => s.dev.get(d).recv.keys().forall(v => DOCS.forall(doc =>
    s.dev.get(d).recv.get(v).get(doc).edits.length() == 0 or s.dev.get(d).recv.get(v).get(doc).f <= readsOf(d))))

  // Formats: once a device has seen another, it never publishes what that one can't read (the
  // manifest, and a delta's base), unless its own history was already newer when it saw it.
  val FormatRule: bool = s.formatBreaks == Set()

  // What FormatRule's gap does to a user: B pulled after A's newest manifest, which says a format
  // B reads, and was still told to update pile, so A's writing doesn't reach it.
  val OlderBuildNotStuck: bool = {
    val newest = maxOf(ownSeqs(s.bucket, "A"))
    val l = load(s.bucket, "A", newest, readsOf("B"))
    not(and {
      s.lastPull.get("B").update, s.lastPull.get("B").newest == newest, newest > 0, l.kind == "ok",
      s.written.exists(e => e.by == "A" and not(logOf(s.dev.get("B"), e.doc).contains(e))),
    })
  }

  // A witness, expected to fail (its counterexample is a replay trace): B, the older build, takes
  // a delta of A's, A having published in the newer format before coming down to B's.
  val NoDeltaTakenByOlderBuild: bool = {
    val seen = s.dev.get("B").st.seen.get("A")
    val cameDown = ownSeqs(s.bucket, "A").exists(q => load(s.bucket, "A", q, readsOf("A")).m.f > readsOf("B"))
    not(cameDown and seen.has and not(seen.newer) and seen.base != seen.seq)
  }

  val Safety: bool = and {
    Confidential, SeenNeverGoesBack, RollbackReported, OneHistoryPerWriter, PushOkMeansPublished,
    LedgerHonest, FileExplainedByLog, NeverTakesUnreadable, CausesHeld, FormatRule,
  }

  // Liveness. Faults and edits are finite (MAX_FAULTS, MAX_EDITS); each active device keeps
  // syncing (weakly fair `sync`), and that's all that's assumed.
  val vars = s
  temporal fairness = and {
    weakFair(nondet o = ORDERS.oneOf() any { sync("A", true, o), sync("A", false, o) }, vars),
    weakFair(nondet o = ORDERS.oneOf() any { sync("B", true, o), sync("B", false, o) }, vars),
    weakFair(nondet o = ORDERS.oneOf() any { sync("K", true, o), sync("K", false, o) }, vars),
  }

  // Whether a device is told to update pile to take writer `v`'s writing.
  def told(d: str, v: str): bool = s.dev.get(d).st.seen.get(v).newer

  // G5: every accepted edit is in the log of every device of the other writer that keeps syncing,
  // or that device has been told to update pile. (With COPY, a device refused as forked stops,
  // and the edits only it had stay on it: `EveryEditArrives` is checked without it.)
  val Delivered: bool = s.written.forall(e => DEVICES.forall(d =>
    not(active(s, d)) or writerOf(d) == writerOf(e.by) or logOf(s.dev.get(d), e.doc).contains(e)
    or told(d, writerOf(e.by))))
  temporal EveryEditArrives = fairness implies eventually(always(Delivered))

  // G4 (protocol): devices that stop writing end up with the same edits, page by page.
  val Converged: bool = DEVICES.forall(d1 => DEVICES.forall(d2 =>
    not(active(s, d1)) or not(active(s, d2)) or told(d1, writerOf(d2)) or told(d2, writerOf(d1))
    or DOCS.forall(doc => logOf(s.dev.get(d1), doc) == logOf(s.dev.get(d2), doc))))
  temporal EveryoneConverges = fairness implies eventually(always(Converged))

  // The weaker promise: each page's file catches up with its log once syncing settles.
  val FilesCurrent: bool = DEVICES.forall(d => not(active(s, d)) or DOCS.forall(doc =>
    s.dev.get(d).file.get(doc) == logOf(s.dev.get(d), doc) or s.dev.get(d).file.get(doc) == Set()))
  temporal FilesCatchUp = fairness implies eventually(always(FilesCurrent))
}

// The model checked: two pages, faults of every kind, a copy, chunks locked as on R2.
module syncModel {
  import sync(DOC_LIST = ["p", "q"], MAX_EDITS = 2, MAX_FAULTS = 3, LOG_WRITES = 2, CHUNKS_LOCKED = true, COPY = true, DESIGN = "built", BUG = "none").*
}

// Before the fix FormatRule found: a delta on whatever base.
module syncModelBeforeFix {
  import sync(DOC_LIST = ["p", "q"], MAX_EDITS = 2, MAX_FAULTS = 3, LOG_WRITES = 2, CHUNKS_LOCKED = true, COPY = true, DESIGN = "beforeFix", BUG = "none").*
}

// Chunks not locked (a synced folder rolled back with its chunks): outside G8's assumptions.
module syncUnlocked {
  import sync(DOC_LIST = ["p", "q"], MAX_EDITS = 2, MAX_FAULTS = 3, LOG_WRITES = 2, CHUNKS_LOCKED = false, COPY = true, DESIGN = "built", BUG = "none").*
}

// Small enough for TLC's whole graph, for the temporal claims.
module syncSmall {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 1, LOG_WRITES = 2, CHUNKS_LOCKED = true, COPY = false, DESIGN = "built", BUG = "none").*
}
module syncSmallBeforeFix {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 1, LOG_WRITES = 2, CHUNKS_LOCKED = true, COPY = false, DESIGN = "beforeFix", BUG = "none").*
}

// The replay's: today's build (its log writes format 1), one page, chunks locked.
module syncReplay {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 2, MAX_FAULTS = 3, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = true, DESIGN = "built", BUG = "none").*
}

// Formats in the shape the replay drives with deltas (stepDelta: no faults; A, padded, sends
// deltas, B full manifests), as built and before the fix.
module syncFormat {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 2, MAX_FAULTS = 0, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = false, DESIGN = "built", BUG = "none").*
}
module syncFormatBeforeFix {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 0, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = false, DESIGN = "beforeFix", BUG = "none").*
}

// Seeded bugs: each must break a claim.
module syncOlderManifest {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 1, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = false, DESIGN = "built", BUG = "olderManifest").*
}
module syncPublishBeforeCheck {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 2, MAX_FAULTS = 0, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = true, DESIGN = "built", BUG = "publishBeforeCheck").*
}
module syncNoReadBack {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 1, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = true, DESIGN = "built", BUG = "noReadBack").*
}
module syncUnsealed {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 0, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = false, DESIGN = "built", BUG = "unsealed").*
}
module syncFormatIgnoresSeen {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 0, LOG_WRITES = 1, CHUNKS_LOCKED = true, COPY = false, DESIGN = "built", BUG = "formatIgnoresSeen").*
}

// Before a push checked its newest manifest was still what it wrote: a written-over delta's
// writing never arrives (EveryEditArrives fails).
module syncSmallNewestUnchecked {
  import sync(DOC_LIST = ["p"], MAX_EDITS = 1, MAX_FAULTS = 1, LOG_WRITES = 2, CHUNKS_LOCKED = true, COPY = false, DESIGN = "newestUnchecked", BUG = "none").*
}
