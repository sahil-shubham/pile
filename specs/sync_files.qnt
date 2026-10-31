// pile-sync's files (crates/pile-sync/src/files.rs, docs/PLAN-sync.md "Files"): images and
// everything else in the pile that isn't a page, carried through the bucket. The pages' protocol
// is specs/sync.qnt; this is its own file because Quint hands Apalache every module of a file
// for each check, and the two together pass what it can take.
//
// Devices save, remove and rename files in their piles; a push looks for files that changed,
// sends their parts (write-once, under `o/`), then the manifest with a record per path; a pull
// takes the others' records, works out what every path holds, records the conflicts it finds for
// its next push, and brings, moves aside or removes files here. Each step tied to the code it
// abstracts:
//
// - Devices in writer-id order (`DEVICE_LIST`; a tie of times goes to the later id). The Mac
//   keeps every file (`Keep::Everything`); `PHONE` keeps what a page showed (`Keep::OnView`):
//   its pull brings only what it saved itself, and `view` is `files::fetch`, which lets go of
//   other fetched files past the cap (`letGo`: a cap of 0; none: no cap).
// - A file is a content `h` (one part: what's sealed under `o/` is the content) and its
//   modification time `m`, which is a saved record's `t` (`Record::t` = `Content::m`).
// - What a device's copy holds of a path is `here` (`files::Here`: the content, `v`, whether
//   it's on this disk as last read or written, whether it was fetched); `changed` is the code's
//   stat check (the disk isn't as `here` last saw it). Records come from the bucket's newest own
//   manifest when pushing (`view.files`), from what the device remembers publishing when pulling
//   (`state.published`), from `pending` (conflicts a pull recorded) and from the others' newest
//   manifests as last taken (`others`).
// - `push` follows `push_files`/`files_pushed` and `push_dirty`'s publishing: Same, Adopted,
//   Saved, Removed; parts, then the manifest; nothing noted here unless the manifest went
//   through. `pull` follows `pull`/`settle_files`/`plan_files`/`carry_out` (three rounds of
//   recording conflicts: the model's names never go deeper). `sync` is `Sync::run`: the pull
//   runs whether or not the push went through.
// - The carrier drops a part or a manifest, or delivers it and loses the answer; a pull's
//   manifests or parts don't come. Manifests aren't rolled back here (the pages model has that).
//
// Ghosts: each user save, remove or rename (rename = a remove and a save) is a version (`vers`),
// `after` the versions the bytes it replaced came after: what this copy held, as the bytes
// moved (`lineage`), not what the design's `v` says. A version is superseded when another came
// after it.
//
// Claims (docs/PLAN-guarantees.md):
//   G5  EveryVersionArrives (temporal): every version a device saved is eventually on every
//       device that keeps syncing, at its path or as a conflict copy beside it, unless a version
//       made after it superseded it; on the phone, "on the device" is "fetched when shown"
//       (known there, its parts in the bucket).
//   G5  NoBytesLost: every version's content is at all times a file on some device or named by
//       a record in a device's newest manifest whose parts are in the bucket, unless a version
//       with content superseded it, or its own device replaced it before it ever got out.
//   G4  DeletesConverge (temporal): once writing stops, all devices agree on which paths exist
//       and what they hold (the phone: what it knows of each, and what it has is that).
//   G8  EvictionNeverDeletes: letting go of a fetched file never publishes a delete.
//
// DESIGN names the design checked: "built", or an older or buggy one that must fail:
//   "lastWriterWins" (the later time keeps the path, no copy beside it), "heardOf" (`v` from
//   what the device heard of at the path, not what its copy held), "evictIsDelete" (letting go
//   leaves the index saying the file is here, so the push takes it as removed), "deleteWins" (a
//   delete beats an edit made without seeing it), "ownWins" (each device keeps its own content
//   in a conflict: two finders record different winners, and again; MAX_RECS bounds it),
//   "recordBeforeParts" (the manifest goes before the parts).
module syncFiles {
  const DEVICE_LIST: List[str]
  const PHONE: str
  const PATH_LIST: List[str]
  const CONTENTS: Set[int]
  const MAX_SAVES: int
  const MAX_FAULTS: int
  const MAX_RECS: int
  const DESIGN: str

  pure def setOf(l: List[a]): Set[a] = l.foldl(Set(), (s, x) => s.union(Set(x)))
  pure def max2(a: int, b: int): int = if (a > b) a else b
  pure def maxOf(s: Set[int]): int = s.fold(0, (a, x) => max2(a, x))
  pure def getOr(m: a -> b, k: a, dflt: b): b = if (m.keys().contains(k)) m.get(k) else dflt
  pure def drop(m: a -> b, k: a): a -> b = m.keys().exclude(Set(k)).mapBy(x => m.get(x))
  pure def dropAll(m: a -> b, ks: Set[a]): a -> b = m.keys().exclude(ks).mapBy(x => m.get(x))
  pure def indexOf(l: List[str], x: str): int = range(0, l.length()).foldl(-1, (a, i) => if (l[i] == x) i else a)

  pure val DEVS: Set[str] = setOf(DEVICE_LIST)
  pure val MACS: Set[str] = DEVS.exclude(Set(PHONE))
  pure def rank(d: str): int = indexOf(DEVICE_LIST, d)

  // ---- Data

  // A path: one of PATH_LIST's, or one beside it as `x (from A) (from B).bin` (`files::aside`,
  // the device's name being the model's).
  type Path = { base: str, from: List[str] }
  pure def at(b: str): Path = { base: b, from: [] }
  pure val BASES: Set[Path] = setOf(PATH_LIST).map(b => at(b))
  pure def aside(p: Path, d: str): Path = { ...p, from: p.from.append(d) }
  // The order of the real names (a BTreeMap's): `x (from A) (from B).bin` < `x (from A).bin`
  // < `x (from B).bin` < `x.bin` < `y.bin` (" " sorts before ".").
  pure def before(p: Path, q: Path): bool =
    if (p.base != q.base) indexOf(PATH_LIST, p.base) < indexOf(PATH_LIST, q.base)
    else range(0, max2(p.from.length(), q.from.length())).foldl(0, (st, i) =>
      if (st != 0) st
      else if (i >= p.from.length()) 1
      else if (i >= q.from.length()) -1
      else if (rank(p.from[i]) < rank(q.from[i])) -1
      else if (rank(p.from[i]) > rank(q.from[i])) 1
      else 0) == -1
  pure def rankIn(ps: Set[Path], p: Path): int = ps.filter(q => before(q, p)).size()

  type Id = (str, int)
  // A file's content: `h` its bytes (0: nothing), `m` its modification time.
  type Cnt = { h: int, m: int }
  pure val NONE: Cnt = { h: 0, m: 0 }
  // A record (`files::Record`); ghosts: `ids` the versions its content came after, its own;
  // `vid` the version it is.
  type FRec = { s: int, t: int, v: str -> int, gone: bool, c: Cnt, ids: Set[Id], vid: Id }
  type WRec = (str, FRec)
  pure val NO_V: str -> int = Map()
  pure val NO_IDS: Set[Id] = Set()
  pure val NO_ID: Id = ("", 0)
  pure val NO_REC: FRec = { s: 0, t: 0, v: NO_V, gone: true, c: NONE, ids: NO_IDS, vid: NO_ID }
  pure val NO_WREC: WRec = ("", NO_REC)
  pure val NO_RECS: Path -> FRec = Map()
  // What this device's copy of a path holds (`files::Here`); `on`: its stat is set.
  type Here = { c: Cnt, v: str -> int, on: bool, fetched: bool, ids: Set[Id] }
  pure val NO_HERE: Here = { c: NONE, v: NO_V, on: false, fetched: false, ids: NO_IDS }
  type Dev = {
    disk: Path -> Cnt,
    // Written by the user since this device last read or wrote it (with `disk` and `here`: the
    // stat check).
    dirty: Set[Path],
    here: Path -> Here,
    pending: Path -> FRec,
    others: str -> (Path -> FRec),
    taken: str -> int,          // the number of each other device's manifest taken
    pub: Path -> FRec,          // what it remembers publishing (`state.published.files`)
    pubSeq: int,
    next: int,
    sent: Set[int],             // parts noted as in the bucket (`.parts`)
    k: int,                     // its versions so far (ghost)
    lineage: Path -> Set[Id],   // what the bytes at a path came after, their own (ghost)
    cur: Path -> Id,            // the version the user last made at a path (ghost)
    rm: Set[Path],              // removed by the user since it last published (ghost)
  }
  type Ver = { id: Id, p: Path, c: int, after: Set[Id] }
  type World = {
    dev: str -> Dev,
    parts: Set[int],
    man: str -> (Path -> FRec), // each device's newest manifest's records
    seq: str -> int,            // its number (0: none yet)
    clock: int,
    saves: int,
    faults: int,
    // Ghosts, for the claims.
    vers: Set[Ver],
    out: Set[Id],               // versions some published record came after
    wrongGone: Set[(str, Path)],
    landed: int,                // files removed by a pull (a delete landing)
    letGone: int,
    // A version a push found to be what its path holds already (`Found::Adopted`): from then on
    // it is that record's content, and what comes after that record comes after it.
    alias: Set[(Id, Set[Id])],
    lastPush: str -> str,       // "ok" | "failed" | ""
    lastPull: str -> str,
  }

  pure def join(a: str -> int, b: str -> int): str -> int =
    a.keys().union(b.keys()).mapBy(w => max2(getOr(a, w, 0), getOr(b, w, 0)))
  pure def bump(a: str -> int, w: str, s: int): str -> int = a.put(w, max2(getOr(a, w, 0), s))
  pure def stamp(r: WRec): str -> int = bump(r._2.v, r._1, r._2.s)

  // ---- What a path holds (`files::decide`)

  pure def supersedes(a: WRec, b: WRec): bool =
    (a._1 == b._1 and a._2.s > b._2.s) or getOr(a._2.v, b._1, 0) >= b._2.s
  pure def later(a: WRec, b: WRec): bool =
    a._2.t > b._2.t or (a._2.t == b._2.t and rank(a._1) > rank(b._1))
  pure def latestOf(rs: Set[WRec]): WRec = rs.fold(NO_WREC, (acc, r) => if (acc._1 == "" or later(r, acc)) r else acc)
  // "nothing", "content" (`keep`), or "conflict" (`keep` keeps the path, `aside` beside it).
  type Holds = { kind: str, keep: WRec, aside: Set[WRec] }
  pure val NOTHING: Holds = { kind: "nothing", keep: NO_WREC, aside: Set() }
  pure def decide(d: str, rs: Set[WRec]): Holds = {
    val live = rs.filter(r => not(rs.exists(o => o != r and supersedes(o, r))))
    val heads = live.filter(r => not(r._2.gone))
    // The same content counts once: the latest saved of each.
    val tops = heads.filter(r => not(heads.exists(o => o._2.c.h == r._2.c.h and later(o, r))))
    if (DESIGN == "deleteWins" and live.exists(r => r._2.gone)) NOTHING
    else if (tops.size() == 0) NOTHING
    else {
      val keep = if (DESIGN == "ownWins" and tops.exists(r => r._1 == d)) latestOf(tops.filter(r => r._1 == d)) else latestOf(tops)
      if (tops.size() == 1 or DESIGN == "lastWriterWins") { kind: "content", keep: keep, aside: Set() }
      else { kind: "conflict", keep: keep, aside: tops.exclude(Set(keep)) }
    }
  }
  // Every version the records came after, with their own (`seen`), and the ghost's.
  pure def seenOf(rs: Set[WRec]): str -> int = rs.fold(NO_V, (a, r) => join(a, stamp(r)))
  pure def idsOf(rs: Set[WRec]): Set[Id] = rs.fold(NO_IDS, (a, r) => a.union(r._2.ids))

  // This device's record at a path: its published one or a pending one, the higher
  // (`Sync::records`).
  pure def ownAt(own: Path -> FRec, pending: Path -> FRec, p: Path): Set[FRec] =
    if (pending.keys().contains(p) and (not(own.keys().contains(p)) or pending.get(p).s > own.get(p).s)) Set(pending.get(p))
    else if (own.keys().contains(p)) Set(own.get(p))
    else Set()
  pure def recsAt(me: Dev, own: Path -> FRec, d: str, p: Path): Set[WRec] =
    ownAt(own, me.pending, p).map(r => (d, r)).union(
      DEVS.exclude(Set(d)).filter(x => me.others.get(x).keys().contains(p)).map(x => (x, me.others.get(x).get(p))))
  pure def pathsOf(me: Dev, own: Path -> FRec, d: str): Set[Path] =
    own.keys().union(me.pending.keys()).union(DEVS.exclude(Set(d)).map(x => me.others.get(x).keys()).flatten())
  // `Index::number`: past every record this device published or recorded.
  pure def numberBase(me: Dev, own: Path -> FRec): int =
    max2(me.next, maxOf(own.keys().map(p => own.get(p).s).union(me.pending.keys().map(p => me.pending.get(p).s))))

  pure def hereOf(me: Dev, p: Path): Here = getOr(me.here, p, NO_HERE)
  // The stat check: the disk isn't as this device last read or wrote it.
  pure def changed(me: Dev, p: Path): bool = {
    val there = me.disk.keys().contains(p)
    if (there != hereOf(me, p).on) true else there and me.dirty.contains(p)
  }

  // ---- Pull (`settle_files`)

  // One round of recording conflicts: each path holding two contents gets a record of the
  // content keeping it, after everything there, and each other content a record beside it.
  pure def conflictSize(me: Dev, own: Path -> FRec, d: str, p: Path): int = {
    val rs = recsAt(me, own, d, p)
    decide(d, rs).aside.size() + 1
  }
  pure def conflicted(me: Dev, own: Path -> FRec, d: str, p: Path): bool = {
    val rs = recsAt(me, own, d, p)
    decide(d, rs).kind == "conflict"
  }
  pure def seenWithout(rs: Set[WRec], d: str): str -> int = {
    val seen = seenOf(rs)
    drop(seen, d)
  }
  pure def recordRound(me: Dev, own: Path -> FRec, d: str): Dev = {
    val found = pathsOf(me, own, d).filter(p => conflicted(me, own, d, p))
    val base = numberBase(me, own)
    val total = found.fold(0, (a, p) => a + conflictSize(me, own, d, p))
    if (found.size() == 0 or (DESIGN == "ownWins" and base + total > MAX_RECS)) me
    else {
      val pending = found.fold(me.pending, (pend, p) => {
        val rs = recsAt(me, own, d, p)
        val h = decide(d, rs)
        val off = base + found.filter(q => before(q, p)).fold(0, (a, q) => a + conflictSize(me, own, d, q))
        val asides = h.aside.fold(pend, (pp, l) => {
          val q = aside(p, l._1)
          val mine = if (own.keys().contains(q)) Set(own.get(q)) else if (me.pending.keys().contains(q)) Set(me.pending.get(q)) else Set()
          pp.put(q, { s: off + h.aside.filter(o => later(o, l)).size() + 1, t: l._2.t,
            v: mine.fold(NO_V, (v, r) => v.put(d, r.s)), gone: false, c: l._2.c, ids: l._2.ids, vid: l._2.vid })
        })
        val mine = if (own.keys().contains(p)) Set(own.get(p)) else if (me.pending.keys().contains(p)) Set(me.pending.get(p)) else Set()
        asides.put(p, { s: off + h.aside.size() + 1, t: h.keep._2.t,
          v: mine.fold(seenWithout(rs, d), (v, r) => v.put(d, r.s)), gone: false, c: h.keep._2.c, ids: idsOf(rs), vid: h.keep._2.vid })
      })
      { ...me, pending: pending, next: base + total }
    }
  }

  // `plan_files` and `carry_out`: each path not changed here gets what it holds; the bytes from
  // a file here that holds them, or the bucket (`fetchOk`: the parts come). With how many files
  // a delete removed.
  pure def settle(parts: Set[int], me: Dev, own: Path -> FRec, d: str, fetchOk: bool): (Dev, int) = {
    val local = me.here.keys().filter(q => me.here.get(q).on and me.disk.keys().contains(q) and me.disk.get(q).h == me.here.get(q).c.h)
      .map(q => me.here.get(q).c.h)
    pathsOf(me, own, d).fold((me, 0), (acc, p) => {
      val m = acc._1
      val rs = recsAt(me, own, d, p)
      val h = decide(d, rs)
      val here = hereOf(me, p)
      val has = me.here.keys().contains(p)
      val seen = seenOf(rs)
      val ids = idsOf(rs)
      if (changed(me, p) or h.kind == "conflict") acc
      else if (h.kind == "nothing") {
        val wanted = { ...NO_HERE, v: seen, ids: ids }
        if (has and here == wanted) acc
        else ({ ...m, disk: if (here.on) drop(m.disk, p) else m.disk, here: m.here.put(p, wanted), lineage: m.lineage.put(p, ids) },
              acc._2 + (if (here.on) 1 else 0))
      } else {
        val r = h.keep._2
        if (here.on and here.c.h == r.c.h) {
          if (here.v == seen) acc
          else ({ ...m, here: m.here.put(p, { ...here, v: seen, ids: ids }), lineage: m.lineage.put(p, getOr(m.lineage, p, NO_IDS).union(ids)) }, acc._2)
        } else {
          // The iPhone brings what it saved itself; what it fetched goes, to be fetched again.
          val bring = d != PHONE or (here.on and not(here.fetched))
          val known = { c: r.c, v: seen, on: false, fetched: false, ids: ids }
          if (bring) {
            if (local.contains(r.c.h) or (fetchOk and parts.contains(r.c.h)))
              ({ ...m, disk: m.disk.put(p, r.c), here: m.here.put(p, { ...known, on: true }), lineage: m.lineage.put(p, ids) }, acc._2)
            else acc
          } else if (has and here == known) acc
          else ({ ...m, disk: if (here.on) drop(m.disk, p) else m.disk, here: m.here.put(p, known), lineage: m.lineage.put(p, NO_IDS) }, acc._2)
        }
      }
    })
  }

  // Whose manifests a pull would read: newer than taken.
  pure def fresh(w: World, d: str): Set[str] = DEVS.exclude(Set(d)).filter(x => w.seq.get(x) > w.dev.get(d).taken.get(x))

  pure def doPull(w: World, d: str, cut: str): World = {
    val me0 = w.dev.get(d)
    val news = fresh(w, d)
    val me1 = if (cut == "manGet") me0 else { ...me0,
      others: me0.others.keys().mapBy(x => if (news.contains(x)) w.man.get(x) else me0.others.get(x)),
      taken: me0.taken.keys().mapBy(x => if (news.contains(x)) w.seq.get(x) else me0.taken.get(x)) }
    val own = me0.pub
    val me2a = recordRound(me1, own, d)
    val me2b = recordRound(me2a, own, d)
    val me2 = recordRound(me2b, own, d)
    val st = settle(w.parts, me2, own, d, cut != "partGet")
    { ...w, dev: w.dev.set(d, st._1), landed: w.landed + st._2,
      lastPull: w.lastPull.set(d, if (cut == "manGet") "failed" else "ok") }
  }

  // ---- Push (`push_files`, `files_pushed`, `push_dirty`)

  type Found = { same: Set[Path], adopt: Set[Path], saved: Set[Path], removed: Set[Path] }
  pure def accounted(me: Dev, own: Path -> FRec, d: str, p: Path): bool =
    me.here.keys().contains(p) and recsAt(me, own, d, p).exists(r => not(r._2.gone) and r._2.c.h == hereOf(me, p).c.h)
  pure def look(me: Dev, own: Path -> FRec, d: str): Found = {
    val looked = me.disk.keys().filter(p => not(accounted(me, own, d, p) and not(changed(me, p))))
    val same = looked.filter(p => accounted(me, own, d, p) and hereOf(me, p).on and hereOf(me, p).c.h == me.disk.get(p).h)
    val adopt = looked.exclude(same).filter(p => {
      val rs = recsAt(me, own, d, p)
      val h = decide(d, rs)
      h.kind == "content" and h.keep._2.c.h == me.disk.get(p).h
    })
    { same: same, adopt: adopt, saved: looked.exclude(same).exclude(adopt),
      removed: me.here.keys().filter(p => me.here.get(p).on and not(me.disk.keys().contains(p))) }
  }

  // A new record's `v`: what the copy held (when it holds a file, or knowingly nothing), with
  // this device's own published record there.
  pure def vOf(me: Dev, own: Path -> FRec, d: str, p: Path, removed: bool): str -> int = {
    val h = hereOf(me, p)
    val held = if (me.here.keys().contains(p) and (removed or h.on or h.c.h == 0 or DESIGN == "heardOf")) h.v else NO_V
    if (own.keys().contains(p)) drop(held, d).put(d, own.get(p).s) else drop(held, d)
  }

  // What a delete carries: what the copy held; this device's own newest record there when the
  // index hasn't noted it yet (its manifest landed, the answer lost), else that record's bytes
  // would be named by nothing.
  pure def removedContent(me: Dev, own: Path -> FRec, d: str, p: Path): Cnt = {
    val h = hereOf(me, p)
    if (own.keys().contains(p) and own.get(p).s > getOr(h.v, d, 0) and not(own.get(p).gone)) own.get(p).c else h.c
  }

  type Pushed = { view: Path -> FRec, publish: bool, toSend: Set[int], f: Found, recs: Path -> FRec, next: int }
  pure def prepare(w: World, d: str): Pushed = {
    val me = w.dev.get(d)
    val own = w.man.get(d)
    val f = look(me, own, d)
    val base = numberBase(me, own)
    val recs = f.saved.union(f.removed).mapBy(p => {
      val gone = f.removed.contains(p)
      val s = base + (if (gone) f.saved.size() + rankIn(f.removed, p) else rankIn(f.saved, p)) + 1
      val c = if (gone) removedContent(me, own, d, p) else me.disk.get(p)
      { s: s, t: if (gone) 0 else c.m, v: vOf(me, own, d, p, gone), gone: gone, c: c, ids: getOr(me.lineage, p, NO_IDS),
        vid: getOr(me.cur, p, NO_ID) }
    })
    val view0 = recs.keys().fold(own, (v, p) => v.put(p, recs.get(p)))
    val view = me.pending.keys().fold(view0, (v, p) =>
      if (not(v.keys().contains(p)) or v.get(p).s < me.pending.get(p).s) v.put(p, me.pending.get(p)) else v)
    val inserted = me.pending.keys().filter(p => view.get(p) == me.pending.get(p))
    { view: view, f: f, recs: recs,
      publish: recs.keys().size() > 0 or inserted.size() > 0 or w.seq.get(d) == 0 or me.pubSeq != w.seq.get(d),
      toSend: f.saved.map(p => me.disk.get(p).h).exclude(me.sent),
      next: if (recs.keys().size() > 0) base + recs.keys().size() else me.next }
  }

  // The manifest lands: what it says goes in the bucket (and the ghosts).
  pure def lands(w: World, d: str, pp: Pushed): World = {
    val me = w.dev.get(d)
    { ...w, man: w.man.set(d, pp.view), seq: w.seq.set(d, w.seq.get(d) + 1),
      out: pp.view.keys().fold(w.out, (o, p) => o.union(Set(pp.view.get(p).vid))),
      wrongGone: w.wrongGone.union(pp.f.removed.exclude(me.rm).map(p => (d, p))) }
  }

  // `files_pushed`: once published, what each copy holds is noted.
  pure def noted(w: World, d: str, pp: Pushed): Dev = {
    val me = w.dev.get(d)
    val own = w.man.get(d)
    val here1 = pp.recs.keys().fold(me.here, (h, p) => {
      val r = pp.recs.get(p)
      h.put(p, { c: if (r.gone) NONE else r.c, v: bump(r.v, d, r.s), on: not(r.gone), fetched: false, ids: r.ids })
    })
    val here2 = pp.f.adopt.fold(here1, (h, p) => {
      val rs = recsAt(me, own, d, p)
      h.put(p, { c: decide(d, rs).keep._2.c, v: seenOf(rs), on: true, fetched: false, ids: idsOf(rs) })
    })
    val lineage = pp.f.adopt.fold(me.lineage, (l, p) => l.put(p, getOr(l, p, NO_IDS).union(idsOf(recsAt(me, own, d, p)))))
    { ...me, here: here2, lineage: lineage, next: pp.next,
      dirty: me.dirty.exclude(pp.f.same.union(pp.f.adopt).union(pp.f.saved)),
      pending: if (pp.publish) NO_RECS else me.pending,
      rm: me.rm.exclude(pp.f.removed) }
  }

  pure def failedPush(x: World, d: str): World = { ...x, lastPush: x.lastPush.set(d, "failed") }
  pure def sending(x: World, d: str, pp: Pushed): World = { ...x, parts: x.parts.union(pp.toSend),
    dev: x.dev.set(d, { ...x.dev.get(d), sent: x.dev.get(d).sent.union(pp.toSend) }) }
  pure def donePush(x: World, d: str, pp: Pushed): World = {
    val me = noted(x, d, pp)
    val own = x.man.get(d)
    val was = x.dev.get(d)
    { ...x, lastPush: x.lastPush.set(d, "ok"),
      alias: pp.f.adopt.union(pp.f.same).fold(x.alias, (a, p) => {
        val ids = if (pp.f.same.contains(p)) hereOf(was, p).ids else idsOf(recsAt(was, own, d, p))
        a.union(getOr(was.lineage, p, NO_IDS).exclude(ids).map(i => (i, ids)))
      }),
      dev: x.dev.set(d, if (pp.publish) { ...me, pub: pp.view, pubSeq: x.seq.get(d) } else me) }
  }

  pure def doPush(w: World, d: str, cut: str): World = {
    val pp = prepare(w, d)
    if (DESIGN != "recordBeforeParts") {
      if (cut == "partDrop") failedPush(w, d)
      else if (cut == "partThrough") {
        val through = { ...w, parts: w.parts.union(pp.toSend) }
        failedPush(through, d)
      } else {
        val sent = sending(w, d, pp)
        if (not(pp.publish)) donePush(sent, d, pp)
        else if (cut == "manDrop") failedPush(sent, d)
        else {
          val published = lands(sent, d, pp)
          if (cut == "manThrough") failedPush(published, d) else donePush(published, d, pp)
        }
      }
    } else {
      // The manifest first, then the parts.
      val landed = if (pp.publish) lands(w, d, pp) else w
      if (cut == "manDrop") failedPush(w, d)
      else if (cut == "manThrough") failedPush(landed, d)
      else if (cut == "partDrop") failedPush(landed, d)
      else if (cut == "partThrough") {
        val through = { ...landed, parts: landed.parts.union(pp.toSend) }
        failedPush(through, d)
      } else {
        val sent = sending(landed, d, pp)
        donePush(sent, d, pp)
      }
    }
  }

  // ---- The world

  pure def initDev(d: str): Dev = {
    disk: Map(), dirty: Set(), here: Map(), pending: NO_RECS,
    others: DEVS.mapBy(_ => NO_RECS), taken: DEVS.mapBy(_ => 0),
    pub: NO_RECS, pubSeq: 0, next: 0, sent: Set(), k: 0, lineage: Map(), cur: Map(), rm: Set(),
  }

  var fs: World

  action init = fs' = {
    dev: DEVS.mapBy(d => initDev(d)),
    parts: Set(),
    man: DEVS.mapBy(_ => NO_RECS),
    seq: DEVS.mapBy(_ => 0),
    clock: 1,
    saves: 0,
    faults: 0,
    vers: Set(),
    out: Set(),
    wrongGone: Set(),
    landed: 0,
    letGone: 0,
    alias: Set(),
    lastPush: DEVS.mapBy(_ => ""),
    lastPull: DEVS.mapBy(_ => ""),
  }

  // What a new version at `p` came after: what the copy there held, if it holds a file or
  // knowingly nothing (removed here, or a delete taken in); a file let go, or never fetched, it
  // doesn't hold.
  pure def heldAt(me: Dev, p: Path): Set[Id] =
    if (me.disk.keys().contains(p) or me.rm.contains(p)
        or (me.here.keys().contains(p) and (me.here.get(p).on or me.here.get(p).c.h == 0)))
      getOr(me.lineage, p, NO_IDS)
    else NO_IDS

  // The user saves content `c` at `p` (new, or over what's there).
  action save(d: str, p: Path, c: int): bool = {
    val me = fs.dev.get(d)
    val after = heldAt(me, p)
    val id = (d, me.k + 1)
    all {
      DEVS.contains(d), fs.saves < MAX_SAVES, getOr(me.disk, p, NONE).h != c,
      fs' = { ...fs, saves: fs.saves + 1, clock: fs.clock + 1,
        vers: fs.vers.union(Set({ id: id, p: p, c: c, after: after })),
        dev: fs.dev.set(d, { ...me, k: me.k + 1, disk: me.disk.put(p, { h: c, m: fs.clock }),
          dirty: me.dirty.union(Set(p)), lineage: me.lineage.put(p, after.union(Set(id))), cur: me.cur.put(p, id),
          rm: me.rm.exclude(Set(p)) }) },
    }
  }

  // The user removes the file at `p`.
  action remove(d: str, p: Path): bool = {
    val me = fs.dev.get(d)
    val after = heldAt(me, p)
    val id = (d, me.k + 1)
    all {
      DEVS.contains(d), fs.saves < MAX_SAVES, me.disk.keys().contains(p),
      fs' = { ...fs, saves: fs.saves + 1,
        vers: fs.vers.union(Set({ id: id, p: p, c: 0, after: after })),
        dev: fs.dev.set(d, { ...me, k: me.k + 1, disk: drop(me.disk, p), dirty: me.dirty.exclude(Set(p)),
          lineage: me.lineage.put(p, after.union(Set(id))), cur: me.cur.put(p, id), rm: me.rm.union(Set(p)) }) },
    }
  }

  // The user renames `p` to `q`: a remove there, the same file here (its time kept).
  action rename(d: str, p: Path, q: Path): bool = {
    val me = fs.dev.get(d)
    val gone = (d, me.k + 1)
    val made = (d, me.k + 2)
    val afterP = heldAt(me, p)
    val afterQ = heldAt(me, q)
    all {
      DEVS.contains(d), fs.saves < MAX_SAVES, me.disk.keys().contains(p), not(me.disk.keys().contains(q)), p != q,
      fs' = { ...fs, saves: fs.saves + 1,
        vers: fs.vers.union(Set({ id: gone, p: p, c: 0, after: afterP }, { id: made, p: q, c: me.disk.get(p).h, after: afterQ })),
        dev: fs.dev.set(d, { ...me, k: me.k + 2, disk: drop(me.disk, p).put(q, me.disk.get(p)),
          dirty: me.dirty.exclude(Set(p)).union(Set(q)),
          lineage: me.lineage.put(p, afterP.union(Set(gone))).put(q, afterQ.union(Set(made))),
          cur: me.cur.put(p, gone).put(q, made),
          rm: me.rm.union(Set(p)).exclude(Set(q)) }) },
    }
  }

  pure val PUSH_CUTS = Set("partDrop", "partThrough", "manDrop", "manThrough")
  pure val PULL_CUTS = Set("manGet", "partGet")

  // A cut only where it changes something: a part or a manifest to send, a manifest to read.
  def cuts(d: str, cut: str): bool = {
    val pp = prepare(fs, d)
    if (cut == "none") true
    else fs.faults < MAX_FAULTS and (
      if (cut == "partDrop" or cut == "partThrough") pp.toSend.size() > 0
      else if (cut == "manDrop" or cut == "manThrough") pp.publish
      else if (cut == "manGet") fresh(fs, d).size() > 0
      else true)
  }
  pure def countFault(w: World, cut: str): World = if (cut == "none") w else { ...w, faults: w.faults + 1 }

  action push(d: str, cut: str): bool = all {
    DEVS.contains(d), cuts(d, cut),
    val pushed = doPush(fs, d, cut)
    fs' = countFault(pushed, cut),
  }

  action pull(d: str, cut: str): bool = all {
    DEVS.contains(d), cuts(d, cut),
    val pulled = doPull(fs, d, cut)
    fs' = countFault(pulled, cut),
  }

  // `Sync::run`: push, then pull (whether or not the push went through).
  action sync(d: str): bool = all {
    DEVS.contains(d),
    val pushed = doPush(fs, d, "none")
    fs' = doPull(pushed, d, "none"),
  }

  // A page on the iPhone shows `p` (`files::fetch`): its bytes come, and (`letGo`: a cap of 0)
  // every other file it fetched goes, unless changed here since.
  action view(p: Path, letGo: bool): bool = {
    val me = fs.dev.get(PHONE)
    val here = hereOf(me, p)
    val me1 = { ...me, disk: me.disk.put(p, here.c), here: me.here.put(p, { ...here, on: true, fetched: true }), lineage: me.lineage.put(p, here.ids) }
    val going = if (letGo) me1.here.keys().filter(q => q != p and me1.here.get(q).fetched and me1.here.get(q).on and not(changed(me1, q))) else Set()
    all {
      me.here.keys().contains(p), not(here.on), here.c.h != 0, not(me.disk.keys().contains(p)), fs.parts.contains(here.c.h),
      fs' = { ...fs, letGone: fs.letGone + going.size(),
        dev: fs.dev.set(PHONE, { ...me1, disk: dropAll(me1.disk, going),
          here: going.fold(me1.here, (h, q) => h.put(q, { ...h.get(q), on: DESIGN == "evictIsDelete", fetched: false })),
          lineage: going.fold(me1.lineage, (l, q) => l.put(q, NO_IDS)) }) },
    }
  }

  action step = any {
    nondet d = DEVS.oneOf()
    nondet c = CONTENTS.oneOf()
    nondet p = BASES.union(fs.dev.get(d).disk.keys()).oneOf()
    save(d, p, c),
    nondet d = DEVS.oneOf()
    all { fs.dev.get(d).disk.keys().size() > 0, nondet p = fs.dev.get(d).disk.keys().oneOf() remove(d, p) },
    nondet d = DEVS.oneOf()
    nondet q = BASES.oneOf()
    all { fs.dev.get(d).disk.keys().size() > 0, nondet p = fs.dev.get(d).disk.keys().oneOf() rename(d, p, q) },
    nondet d = DEVS.oneOf()
    nondet pushCut = PUSH_CUTS.union(Set("none")).oneOf()
    push(d, pushCut),
    nondet d = DEVS.oneOf()
    nondet pullCut = PULL_CUTS.union(Set("none")).oneOf()
    pull(d, pullCut),
    nondet d = DEVS.oneOf()
    sync(d),
    all { DEVS.contains(PHONE), fs.dev.get(PHONE).here.keys().size() > 0,
      nondet p = fs.dev.get(PHONE).here.keys().oneOf()
      nondet letGo = Set(true, false).oneOf()
      view(p, letGo) },
  }

  // ---- Claims

  // `y` came after `x`: after it, or after the record a push took it to be.
  pure def after(w: World, y: Ver, x: Ver): bool =
    y.after.contains(x.id) or w.alias.exists(a => a._1 == x.id and a._2.size() > 0 and a._2.subseteq(y.after))
  pure def superseded(w: World, x: Ver): bool = w.vers.exists(y => after(w, y, x))
  pure def onDisk(w: World, h: int): bool = DEVS.exists(d => w.dev.get(d).disk.keys().exists(q => w.dev.get(d).disk.get(q).h == h))

  // G5: no bytes are dropped: every version is a file somewhere, or named by a record in a
  // device's newest manifest whose parts are in the bucket, unless a version with content came
  // after it (a file replaced knowingly), or its own device replaced it before it got out.
  val NoBytesLost: bool = fs.vers.forall(x => or {
    x.c == 0,
    fs.vers.exists(y => y.c != 0 and after(fs, y, x)),
    not(fs.out.contains(x.id)) and fs.vers.exists(y => y.id._1 == x.id._1 and after(fs, y, x)),
    onDisk(fs, x.c),
    fs.parts.contains(x.c) and DEVS.exists(d => fs.man.get(d).keys().exists(q => fs.man.get(d).get(q).c.h == x.c)),
  })

  // G8: letting go of a fetched file never publishes a delete: every delete published is of a
  // file the user removed.
  val EvictionNeverDeletes: bool = fs.wrongGone == Set()

  val Safety: bool = NoBytesLost and EvictionNeverDeletes

  // Whether version `x` is on device `d`: at its path or beside it; on the phone, known there
  // with its parts in the bucket (it comes when shown).
  pure def arrived(w: World, d: str, x: Ver): bool = {
    val me = w.dev.get(d)
    or {
      me.disk.keys().exists(q => q.base == x.p.base and me.disk.get(q).h == x.c),
      d == PHONE and w.parts.contains(x.c) and me.here.keys().exists(q => q.base == x.p.base and me.here.get(q).c.h == x.c),
    }
  }
  val Delivered: bool = fs.vers.forall(x => x.c == 0 or superseded(fs, x) or DEVS.forall(d => arrived(fs, d, x)))

  // What each path holds, by content.
  pure def contents(m: Path -> Cnt): Path -> int = m.keys().mapBy(p => m.get(p).h)
  val Converged: bool = MACS.forall(a => and {
    MACS.forall(b => contents(fs.dev.get(a).disk) == contents(fs.dev.get(b).disk)),
    not(DEVS.contains(PHONE)) or {
      val ph = fs.dev.get(PHONE)
      val mac = contents(fs.dev.get(a).disk)
      and {
        ph.here.keys().filter(q => ph.here.get(q).c.h != 0).mapBy(q => ph.here.get(q).c.h) == mac,
        ph.disk.keys().forall(q => getOr(mac, q, 0) == ph.disk.get(q).h),
      }
    },
  })

  // At rest: no device's sync would change anything (what fairness comes to once writing
  // stops). There, every version has arrived and the devices agree: the temporal claims' end
  // state, checkable by the simulator on bigger models, and a finite trace for a design that
  // fails them.
  pure def resyncs(w: World, d: str): bool = {
    val pushed = doPush(w, d, "none")
    val pulled = doPull(pushed, d, "none")
    pulled.dev != w.dev or pulled.man != w.man or pulled.parts != w.parts or pulled.seq != w.seq
  }
  val Settled: bool = DEVS.forall(d => not(resyncs(fs, d)))
  val SettledDelivered: bool = not(Settled) or Delivered
  val SettledConverged: bool = not(Settled) or Converged
  val AtRest: bool = SettledDelivered and SettledConverged

  // Liveness: saves and faults are finite; each device keeps syncing (weakly fair `sync`).
  val vars = fs
  temporal fairness = and {
    weakFair(sync("A"), vars),
    weakFair(sync("B"), vars),
    weakFair(sync("P"), vars),
  }
  temporal EveryVersionArrives = fairness implies eventually(always(Delivered))
  temporal DeletesConverge = fairness implies eventually(always(Converged))

  // Witnesses, expected to fail (the claims aren't vacuous): a conflict copy is made; a delete
  // lands on another device; the phone lets a file go.
  val NoConflictCopy: bool = DEVS.forall(d => fs.dev.get(d).disk.keys().forall(q => q.from == []))
  val NoDeleteLands: bool = fs.landed == 0
  val NothingLetGo: bool = fs.letGone == 0
}

// Files, as built: the Mac and the iPhone, one path, two contents (TLC, every state).
module syncFilesPhone {
  import syncFiles(DEVICE_LIST = ["A", "P"], PHONE = "P", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 1, MAX_RECS = 0, DESIGN = "built").*
}
// Two Macs, one path, three saves (TLC).
module syncFilesMacs {
  import syncFiles(DEVICE_LIST = ["A", "B"], PHONE = "", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 3, MAX_FAULTS = 1, MAX_RECS = 0, DESIGN = "built").*
}
// Two Macs and the iPhone, two paths (renames), three contents (the simulator; the replay's).
module syncFilesModel {
  import syncFiles(DEVICE_LIST = ["A", "B", "P"], PHONE = "P", PATH_LIST = ["x", "y"], CONTENTS = Set(1, 2, 3), MAX_SAVES = 4, MAX_FAULTS = 2, MAX_RECS = 0, DESIGN = "built").*
}

// Older and buggy designs: each must fail a claim.
module syncFilesLastWriterWins {
  import syncFiles(DEVICE_LIST = ["A", "B"], PHONE = "", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 0, MAX_RECS = 0, DESIGN = "lastWriterWins").*
}
module syncFilesHeardOf {
  import syncFiles(DEVICE_LIST = ["A", "P"], PHONE = "P", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 0, MAX_RECS = 0, DESIGN = "heardOf").*
}
module syncFilesEvictIsDelete {
  import syncFiles(DEVICE_LIST = ["A", "P"], PHONE = "P", PATH_LIST = ["x", "y"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 0, MAX_RECS = 0, DESIGN = "evictIsDelete").*
}
module syncFilesDeleteWins {
  import syncFiles(DEVICE_LIST = ["A", "B"], PHONE = "", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 3, MAX_FAULTS = 0, MAX_RECS = 0, DESIGN = "deleteWins").*
}
module syncFilesOwnWins {
  import syncFiles(DEVICE_LIST = ["A", "B"], PHONE = "", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 0, MAX_RECS = 4, DESIGN = "ownWins").*
}
module syncFilesRecordBeforeParts {
  import syncFiles(DEVICE_LIST = ["A", "B"], PHONE = "", PATH_LIST = ["x"], CONTENTS = Set(1, 2), MAX_SAVES = 2, MAX_FAULTS = 1, MAX_RECS = 0, DESIGN = "recordBeforeParts").*
}
