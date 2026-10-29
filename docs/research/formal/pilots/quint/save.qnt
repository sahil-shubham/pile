// Benchmark 2: saving a page under power loss.
//
// The save sequence of Doc::save_unless_changed (crates/pile-core/src/doc.rs) and
// save::replace (crates/pile-core/src/save.rs:120-171, swap_in 225-300), with the power able to
// fail between any two steps, and macOS's persistence rules:
//   - a write sits in the OS's cache until flushed; the power going loses it, or keeps it (any
//     subset of what isn't on the disk survives, in any order);
//   - `fsync` (Rust's sync_all) only hands data to the drive's cache: still lost or kept;
//   - F_FULLFSYNC (save::full_sync, save.rs:26-37) puts that file on the disk and flushes the
//     drive's cache (whatever earlier fsyncs handed it), but not other files still in the OS cache;
//   - a rename is atomic (old entry or new), not durable until the folder is flushed;
//   - the log is scanned up to its first bad record (log.rs:429): a record lost means every later
//     one is lost with it.
// [INFERENCE] the F_FULLFSYNC rule is Apple's documented behaviour as we read it, not measured.
//
// VARIANT:
//   "head"       the order at commit afea74c: the edit record written by catch_up (not flushed),
//                the temp file written and fully flushed, swapped in, the folder fsynced, the
//                save record written, the log fully flushed, then Event::Saved (writer.rs:261).
//   "current"    commit f8410dd (doc.rs:603-632, committed while this pilot ran):
//                the log flushed before save::replace, the save record left to the next flush.
//   "ackEarly"   bug, on "head": Saved said right after the swap, before the folder and log flushes.
//   "noTempSync" bug, on "current": the temp file renamed in without its F_FULLFSYNC.
//   "noDirSync"  on "current", the folder never flushed: passes (the flushed log carries the text;
//                recovery writes the file again), so the folder flush isn't what keeps G1.
module save {
  const VARIANT: str

  pure val NONE = 0    // not written
  pure val CACHE = 1   // in the OS's cache
  pure val DRIVE = 2   // in the drive's cache (fsync)
  pure val DISK = 3    // on the disk (F_FULLFSYNC)

  // "edit": the log record holding the new text; "saved": the log's Save record; "temp": the
  // temp file's bytes; "entry": the folder entry pointing the page's name at the temp file.
  pure val ITEMS = Set("edit", "saved", "temp", "entry")

  pure val PROGRAM: List[str] =
    if (VARIANT == "head")
      ["appendEdit", "writeTemp", "syncTemp", "swap", "syncDir", "appendSaved", "flushLog", "ack"]
    else if (VARIANT == "current")
      ["appendEdit", "flushLog", "writeTemp", "syncTemp", "swap", "syncDir", "appendSaved", "ack"]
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
  var page: str             // the page file after the crash: "old", "new" or "torn" (the new name
                            // pointing at bytes that never reached the disk)
  var logHasEdit: bool      // the log after the crash holds the new text
  var lastStep: str

  // F_FULLFSYNC of a file: its bytes on the disk, and the drive's cache flushed.
  pure def fullSync(lv: str -> int, items: Set[str]): str -> int =
    ITEMS.mapBy(i =>
      if (items.contains(i) and lv.get(i) >= CACHE) DISK
      else if (lv.get(i) == DRIVE) DISK
      else lv.get(i))

  pure def written(lv: str -> int, i: str): str -> int = lv.set(i, CACHE)

  pure def perform(lv: str -> int, s: str): str -> int =
    if (s == "appendEdit") written(lv, "edit")
    else if (s == "appendSaved") written(lv, "saved")
    else if (s == "flushLog") fullSync(lv, Set("edit", "saved"))
    else if (s == "writeTemp") written(lv, "temp")
    else if (s == "syncTemp") fullSync(lv, Set("temp"))
    else if (s == "swap") written(lv, "entry")
    // File::open(dir)?.sync_all(): fsync, to the drive's cache only (macOS).
    else if (s == "syncDir") lv.set("entry", if (lv.get("entry") == CACHE) DRIVE else lv.get("entry"))
    else lv

  action init = all {
    level' = ITEMS.mapBy(_ => NONE),
    pc' = 0, acked' = false, crashed' = false, page' = "old", logHasEdit' = false, lastStep' = "",
  }

  action advance = all {
    not(crashed), pc < PROGRAM.length(),
    val s = PROGRAM[pc]
    all {
      level' = perform(level, s),
      acked' = (acked or s == "ack"),
      lastStep' = s,
    },
    pc' = pc + 1,
    crashed' = crashed, page' = page, logHasEdit' = logHasEdit,
  }

  // Whether item `i` is there after the power goes, given which unflushed things happen to survive.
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
    level' = level, pc' = pc, acked' = acked,
  }

  action step = any {
    advance,
    nondet kept = ITEMS.powerset().oneOf()
    crash(kept),
  }

  // Recovery (Doc::open_as, doc.rs:311-383): the log's text is the page; a file the log doesn't
  // explain is taken in as a change from outside (Recovery::External), a log ahead of the file
  // writes the file again (Recovery::Unsaved). So the new text survives if either has it.
  val recoveredNew: bool = logHasEdit or page == "new"

  // The page is the old text or the new one, never a mix.
  val OldOrNew: bool = crashed implies page != "torn"
  // No text whose save was acknowledged is lost.
  val AckedKept: bool = (crashed and acked) implies recoveredNew
  // G2, write-ahead: the file never holds text the log can't reproduce.
  val WriteAhead: bool = (crashed and page == "new") implies logHasEdit

  val Benchmark: bool = OldOrNew and AckedKept
}

module saveHead { import save(VARIANT = "head").* }
module saveCurrent { import save(VARIANT = "current").* }
module saveAckEarly { import save(VARIANT = "ackEarly").* }
module saveNoTempSync { import save(VARIANT = "noTempSync").* }
module saveNoDirSync { import save(VARIANT = "noDirSync").* }
