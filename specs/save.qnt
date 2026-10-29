// Saving a page under power loss: the write sequence of crates/pile-core (`Doc::save_unless_changed`
// in doc.rs, `save::replace` and `swap_in` in save.rs, `DocLog::sync` and `DocLog::roll_at` in
// log.rs), with the power able to fail between any two steps, and macOS's persistence rules, the
// same rules the simulated disk keeps (crates/pile-core/src/disk/sim.rs):
//   - a write sits in the OS's cache until flushed; a power cut loses it or keeps it (any subset
//     of what isn't on the disk survives);
//   - `fsync` only hands data to the drive's cache: still lost or kept;
//   - F_FULLFSYNC (`FileOps::full_sync`) of a file or folder puts its changes on the disk and
//     drains the drive's cache (whatever earlier fsyncs handed it), not other files' changes
//     still in the OS's cache;
//   - a rename or swap is atomic (old entry or new), on the disk once its folder is fully flushed;
//   - the log is read up to its first bad record (log.rs `scan`): a record lost loses every later
//     one with it.
// [INFERENCE] the F_FULLFSYNC rule is Apple's documented behaviour (fcntl(2)) as we read it, not
// measured; it's the one assumption under every claim here.
//
//   save   G1 AckedKept     text whose save was acknowledged survives
//          G2 WriteAhead    the file never holds text the log can't reproduce
//             OldOrNew      the page is the old text or the new, never torn
//   roll   G5 NoGap         a new day's segment never survives without the old one's last
//                           records (merging refuses a gap: edits.rs `writer_log`)
//          G3 FlushedKept   records flushed before the cut are there after it
//
// Each design is a constant; the modules at the end are the instances checked
// (specs/checks/save.sh). crates/pile-specs/tests/save.rs replays `saveBuilt`'s traces through
// the real code on the simulated disk, comparing every item's persistence level at every step,
// and the older designs' counterexamples through it to show the real code holds there.

module save {
  // "built"        commits f8410dd and b074722 (doc.rs save_unless_changed): the edit record
  //                written, the log fully flushed, the temp file written and fully flushed,
  //                swapped in, the folder fully flushed, the save record written (left to the
  //                next flush), then acknowledged (writer.rs `Event::Saved`).
  // "beforeWriteAhead" the order before f8410dd: the log flushed only after the save record, the
  //                folder plainly fsynced (b074722 came later).
  // "ackEarly"     injected: Saved said right after the swap, before the flushes.
  // "noTempSync"   injected: the temp file swapped in without its F_FULLFSYNC.
  // "noDirSync"    the folder never flushed: G1 and G2 still hold (the flushed log carries the
  //                text, and recovery writes the file again), so the folder flush isn't what
  //                keeps them; it keeps the file current for other apps.
  const VARIANT: str

  pure val NONE = 0    // not written
  pure val CACHE = 1   // in the OS's cache
  pure val DRIVE = 2   // in the drive's cache (fsync)
  pure val DISK = 3    // on the disk (F_FULLFSYNC)

  // "edit": the log record holding the new text; "saved": the log's save record; "temp": the
  // temp file's bytes; "entry": the folder entry pointing the page's name at the temp file.
  pure val ITEMS = Set("edit", "saved", "temp", "entry")

  pure val PROGRAM: List[str] =
    if (VARIANT == "built")
      ["appendEdit", "flushLog", "writeTemp", "syncTemp", "swap", "syncDir", "appendSaved", "ack"]
    else if (VARIANT == "beforeWriteAhead")
      ["appendEdit", "writeTemp", "syncTemp", "swap", "fsyncDir", "appendSaved", "flushLog", "ack"]
    else if (VARIANT == "ackEarly")
      ["appendEdit", "writeTemp", "syncTemp", "swap", "ack", "syncDir", "appendSaved", "flushLog"]
    else if (VARIANT == "noTempSync")
      ["appendEdit", "flushLog", "writeTemp", "swap", "syncDir", "appendSaved", "ack"]
    else
      ["appendEdit", "flushLog", "writeTemp", "syncTemp", "swap", "appendSaved", "ack"]

  var level: str -> int
  var pc: int               // the next step of PROGRAM
  var acked: bool           // Event::Saved was sent
  var crashed: bool         // the power went; the rest is what recovery finds
  var page: str             // the page after the crash: "old", "new", or "torn" (the new name
                            // pointing at bytes that never reached the disk)
  var logHasEdit: bool      // the log after the crash holds the new text
  var lastStep: str
  // Where the power goes in a replay run (`stepReplay`): spreads the traces over every step.
  // The checks (`step`) leave it alone.
  var crashAt: int

  // F_FULLFSYNC of these items' file: on the disk, and the drive's cache drained.
  pure def fullSync(lv: str -> int, items: Set[str]): str -> int =
    ITEMS.mapBy(i =>
      if (items.contains(i) and lv.get(i) >= CACHE) DISK
      else if (lv.get(i) == DRIVE) DISK
      else lv.get(i))

  pure def perform(lv: str -> int, s: str): str -> int =
    if (s == "appendEdit") lv.set("edit", CACHE)
    else if (s == "appendSaved") lv.set("saved", CACHE)
    else if (s == "flushLog") fullSync(lv, Set("edit", "saved"))
    else if (s == "writeTemp") lv.set("temp", CACHE)
    else if (s == "syncTemp") fullSync(lv, Set("temp"))
    else if (s == "swap") lv.set("entry", CACHE)
    else if (s == "syncDir") fullSync(lv, Set("entry"))
    // `fsync` of the folder: to the drive's cache only.
    else if (s == "fsyncDir") lv.set("entry", if (lv.get("entry") == CACHE) DRIVE else lv.get("entry"))
    else lv

  action initAt(at: int): bool = all {
    level' = ITEMS.mapBy(_ => NONE),
    pc' = 0, acked' = false, crashed' = false, page' = "old", logHasEdit' = false, lastStep' = "",
    crashAt' = at,
  }

  action init = initAt(0)

  action advance = all {
    not(crashed), pc < PROGRAM.length(),
    val s = PROGRAM[pc]
    all {
      level' = perform(level, s),
      acked' = (acked or s == "ack"),
      lastStep' = s,
    },
    pc' = pc + 1,
    crashed' = crashed, page' = page, logHasEdit' = logHasEdit, crashAt' = crashAt,
  }

  // Whether item `i` is there after the power goes, given which unflushed things survive.
  pure def survives(lv: str -> int, kept: Set[str], i: str): bool =
    lv.get(i) == DISK or (lv.get(i) >= CACHE and kept.contains(i))

  // The power goes. `kept`: which of the things not on the disk happen to survive.
  action crash(kept: Set[str]): bool = all {
    not(crashed),
    page' = if (not(survives(level, kept, "entry"))) "old"
            else if (survives(level, kept, "temp")) "new"
            else "torn",
    logHasEdit' = survives(level, kept, "edit"),
    crashed' = true,
    lastStep' = "crash",
    level' = level, pc' = pc, acked' = acked, crashAt' = crashAt,
  }

  // Nothing left to do: the state stays (keeps TLC from reporting a deadlock).
  action done = all {
    crashed or pc >= PROGRAM.length(),
    level' = level, pc' = pc, acked' = acked, crashed' = crashed, page' = page,
    logHasEdit' = logHasEdit, lastStep' = lastStep, crashAt' = crashAt,
  }

  action step = any {
    advance,
    nondet kept = ITEMS.powerset().oneOf()
    crash(kept),
    done,
  }

  // Replay runs: the power goes once, at a step picked at the start (`crashAt`), or never.
  action initReplay = {
    nondet at = 0.to(PROGRAM.length() + 1).oneOf()
    initAt(at)
  }

  action stepReplay = any {
    all { pc < crashAt, advance },
    all {
      pc == crashAt,
      nondet kept = ITEMS.powerset().oneOf()
      crash(kept),
    },
    done,
  }

  // Recovery (Doc::open, doc.rs; DocLog::open, log.rs): the log's text is the page; a file the
  // log doesn't explain is taken in as a change from outside (Recovery::External), a log ahead
  // of the file writes the file again (Recovery::Unsaved). So the new text survives if either
  // has it.
  val recoveredNew: bool = logHasEdit or page == "new"

  // The page is the old text or the new one, never a mix.
  val OldOrNew: bool = crashed implies page != "torn"
  // G1: no text whose save was acknowledged is lost.
  val AckedKept: bool = (crashed and acked) implies recoveredNew
  // G2: the file never holds text the log can't reproduce.
  val WriteAhead: bool = (crashed and page == "new") implies logHasEdit
  // Not vacuous: a crash that loses an unacknowledged edit is reachable.
  val NothingEverLost: bool = crashed implies recoveredNew
}

// A new day's first record starts a new segment (log.rs `roll_at`): its snap holds the whole
// text, so typing survives either way (G1), but the old segment's last records are edits that
// other devices merge one by one, and a new segment that survives without them leaves a gap.
module roll {
  // "built"      roll_at flushes the old segment (DocLog::sync) before making the new one.
  // "beforeFix"  it didn't: the old segment's tail waited for a flush that never came, while
  //              the new segment's first flush reached the disk (found by the simulated disk,
  //              crates/pile-core/src/simulated.rs, `history_stays_mergeable`).
  const VARIANT: str

  pure val NONE = 0
  pure val CACHE = 1
  pure val DRIVE = 2
  pure val DISK = 3

  // "tail": the old segment's last records (edits); "name": the new segment's name in its
  // folder; "snap": the new segment's opening snap; "next": an edit after it.
  pure val ITEMS = Set("tail", "name", "snap", "next")

  pure val PROGRAM: List[str] =
    if (VARIANT == "built")
      ["appendTail", "flushOld", "makeSegment", "writeSnap", "appendNext", "flushNew", "ack"]
    else
      ["appendTail", "makeSegment", "writeSnap", "appendNext", "flushNew", "ack"]

  var level: str -> int
  var pc: int
  var acked: bool
  var crashed: bool
  var kept: Set[str]        // after the crash: what's there
  var lastStep: str
  var crashAt: int

  pure def fullSync(lv: str -> int, items: Set[str]): str -> int =
    ITEMS.mapBy(i =>
      if (items.contains(i) and lv.get(i) >= CACHE) DISK
      else if (lv.get(i) == DRIVE) DISK
      else lv.get(i))

  pure def perform(lv: str -> int, s: str): str -> int =
    if (s == "appendTail") lv.set("tail", CACHE)
    else if (s == "flushOld") fullSync(lv, Set("tail"))
    else if (s == "makeSegment") lv.set("name", CACHE)
    else if (s == "writeSnap") lv.set("snap", CACHE)
    else if (s == "appendNext") lv.set("next", CACHE)
    // DocLog::sync: the segment's file, then its folder (a new segment's name).
    else if (s == "flushNew") fullSync(fullSync(lv, Set("snap", "next")), Set("name"))
    else lv

  action initAt(at: int): bool = all {
    level' = ITEMS.mapBy(_ => NONE),
    pc' = 0, acked' = false, crashed' = false, kept' = Set(), lastStep' = "", crashAt' = at,
  }

  action init = initAt(0)

  action advance = all {
    not(crashed), pc < PROGRAM.length(),
    val s = PROGRAM[pc]
    all {
      level' = perform(level, s),
      acked' = (acked or s == "ack"),
      lastStep' = s,
    },
    pc' = pc + 1,
    crashed' = crashed, kept' = kept, crashAt' = crashAt,
  }

  pure def survives(lv: str -> int, chosen: Set[str], i: str): bool =
    lv.get(i) == DISK or (lv.get(i) >= CACHE and chosen.contains(i))

  // A segment's records are read up to the first one missing; a segment whose name is lost is
  // lost whole.
  action crash(chosen: Set[str]): bool = {
    val hasTail = survives(level, chosen, "tail")
    val hasName = survives(level, chosen, "name")
    val hasSnap = hasName and survives(level, chosen, "snap")
    val hasNext = hasSnap and survives(level, chosen, "next")
    all {
      not(crashed),
      kept' = ITEMS.filter(i =>
        (i == "tail" and hasTail) or (i == "name" and hasName) or (i == "snap" and hasSnap)
          or (i == "next" and hasNext)),
      crashed' = true,
      lastStep' = "crash",
      level' = level, pc' = pc, acked' = acked, crashAt' = crashAt,
    }
  }

  action done = all {
    crashed or pc >= PROGRAM.length(),
    level' = level, pc' = pc, acked' = acked, crashed' = crashed, kept' = kept,
    lastStep' = lastStep, crashAt' = crashAt,
  }

  action step = any {
    advance,
    nondet chosen = ITEMS.powerset().oneOf()
    crash(chosen),
    done,
  }

  action initReplay = {
    nondet at = 0.to(PROGRAM.length() + 1).oneOf()
    initAt(at)
  }

  action stepReplay = any {
    all { pc < crashAt, advance },
    all {
      pc == crashAt,
      nondet chosen = ITEMS.powerset().oneOf()
      crash(chosen),
    },
    done,
  }

  // G5's ground: the new segment's snap never survives without the edits before it.
  val NoGap: bool = (crashed and kept.contains("snap")) implies kept.contains("tail")
  // G3: what was on the disk at the cut is there after it.
  val FlushedKept: bool = crashed implies ITEMS.forall(i => level.get(i) == DISK implies kept.contains(i))
  // G1: acknowledged typing survives (in the old tail or the new snap).
  val AckedKept: bool = (crashed and acked) implies (kept.contains("next"))
}

module saveBuilt { import save(VARIANT = "built").* }
module saveBeforeWriteAhead { import save(VARIANT = "beforeWriteAhead").* }
module saveAckEarly { import save(VARIANT = "ackEarly").* }
module saveNoTempSync { import save(VARIANT = "noTempSync").* }
module saveNoDirSync { import save(VARIANT = "noDirSync").* }
module rollBuilt { import roll(VARIANT = "built").* }
module rollBeforeFix { import roll(VARIANT = "beforeFix").* }
