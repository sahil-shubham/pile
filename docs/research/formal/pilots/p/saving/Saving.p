/*
Benchmark 2: saving under power loss, and another app writing between any two steps.

The writer's save as pile-core does it today (agent notes; pile-core):
  typing  : Edit record appended to the log with write() only        (log.rs:776-789, 1011)
  save    : temp file write + F_FULLFSYNC                             (save.rs:146-153)
            renamex_np(RENAME_SWAP) temp <-> page; read what was swapped out and compare it with
            what pile last wrote (holds), swap back if it differs     (save.rs:238, doc.rs:602-630)
            unlink the temp (now the old file); fsync the folder      (save.rs:169)
            Save record appended; log F_FULLFSYNC; then Event::Saved  (doc.rs:622-626, writer.rs:116)
  group commit: the UI asks for a log flush every 2 s                 (pad.rs:1719-1720)
  recovery: compare the file F, the last logged text L, the last saved text S (log.rs:848-877):
            F = L clean; F = S save L; otherwise F is recorded as an outside edit.

Power-loss semantics: a log write not yet flushed is lost or kept (a prefix of the records: a torn
record fails its checksum and is cut, log.rs:429); file data not flushed is old, new or a mix;
renames are atomic, kept in order, and durable only once the folder is flushed.

Properties, after recovery:
  G1  no acknowledged text is lost: the page holds the last acknowledged text or a later one
  mix the page is never a mix of two texts
  G2  (at the crash) the page on disk never holds text the durable log can't reproduce
  G7  (no crash) another app's write is never overwritten without being recorded
*/

enum tDesign {
  CURRENT,          // the code today: no log flush before the swap
  WAL,              // log flushed before the temp file is written
  ACK_EARLY         // bug: WAL, but "saved" is shown as soon as the record is written
}

enum tKind { EDIT, SAVE, EXT }
type tRec = (kind: tKind, text: int);
type tIno = (cur: int, dur: int);

// text values: 0 the page as it started, 1 and 2 pile's saves, 9 another app's
// special contents: -1 a mix of two texts, -2 an empty new file
fun MIX(): int { return -1; }
fun EMPTY(): int { return -2; }
fun OTHER(): int { return 9; }

// ---- requests to the filesystem ---------------------------------------------------------------

event eLogAppend: (from: machine, rec: tRec);
event eLogSync: machine;
event eWriteTemp: (from: machine, text: int);
event eSyncTemp: machine;
event eSwap: machine;          // RENAME_SWAP temp <-> page; answers what is now at the temp name
event eUnlinkTemp: machine;
event eDirSync: machine;
event eOtherOpen: machine;     // another app opens the page: answers the inode it got
event eOtherWrite: (from: machine, ino: int, text: int);
event eFinish: machine;        // pile is done (no crash happened): check G7

event eOk: int;
event eCrashed;
event ePowerLoss;

event eRecovered: (page: int, fileAtCrash: int, durableLog: set[int], history: set[int]);
event eFinished: (page: int, history: set[int], otherLanded: bool);
event eAcked: int;

machine Disk {
  var dirDurable: bool;        // false: the folder fsync doesn't make renames durable
  var logDur: seq[tRec];
  var logVol: seq[tRec];
  var inodes: map[int, tIno];
  var nextIno: int;
  var dirCur: map[string, int];
  var dirDur: map[string, int];
  var dirPending: seq[map[string, int]];   // folder states after each rename not yet flushed
  var otherLanded: bool;                   // another app's write reached a file
  var finishes: int;

  start state Init {
    entry (c: (dirDurable: bool)) {
      dirDurable = c.dirDurable;
      logDur += (0, (kind = EDIT, text = 0));
      logDur += (1, (kind = SAVE, text = 0));
      inodes[1] = (cur = 0, dur = 0);
      nextIno = 2;
      dirCur["page"] = 1;
      dirDur = dirCur;
      goto Up;
    }
  }

  state Up {
    on eLogAppend do (r: (from: machine, rec: tRec)) {
      logVol += (sizeof(logVol), r.rec);
      send r.from, eOk, 0;
    }
    on eLogSync do (from: machine) {
      var i: int;
      while (i < sizeof(logVol)) { logDur += (sizeof(logDur), logVol[i]); i = i + 1; }
      logVol = default(seq[tRec]);
      send from, eOk, 0;
    }
    on eWriteTemp do (r: (from: machine, text: int)) {
      inodes[nextIno] = (cur = r.text, dur = EMPTY());
      Rename("tmp", nextIno);
      nextIno = nextIno + 1;
      send r.from, eOk, 0;
    }
    on eSyncTemp do (from: machine) {
      inodes[dirCur["tmp"]] = (cur = inodes[dirCur["tmp"]].cur, dur = inodes[dirCur["tmp"]].cur);
      send from, eOk, 0;
    }
    on eSwap do (from: machine) {
      var t: int;
      t = dirCur["tmp"];
      dirCur["tmp"] = dirCur["page"];
      Rename("page", t);
      send from, eOk, inodes[dirCur["tmp"]].cur;
    }
    on eUnlinkTemp do (from: machine) {
      dirCur -= ("tmp");
      dirPending += (sizeof(dirPending), dirCur);
      send from, eOk, 0;
    }
    on eDirSync do (from: machine) {
      if (dirDurable) {
        dirDur = dirCur;
        dirPending = default(seq[map[string, int]]);
      }
      send from, eOk, 0;
    }
    on eOtherOpen do (from: machine) { send from, eOk, dirCur["page"]; }
    on eOtherWrite do (r: (from: machine, ino: int, text: int)) {
      inodes[r.ino] = (cur = r.text, dur = r.text);       // the other app writes and flushes
      otherLanded = true;
      send r.from, eOk, 0;
    }
    on eFinish do (from: machine) {
      finishes = finishes + 1;
      if (finishes == 2) {     // pile and the other app are both done
        announce eFinished, (page = inodes[dirCur["page"]].cur, history = Texts(logDur, logVol),
                             otherLanded = otherLanded);
      }
    }
    on ePowerLoss goto Down;
  }

  // The power went: settle what survives, run pile's recovery, report, refuse everything after.
  state Down {
    entry {
      var log: seq[tRec];
      var dir: map[string, int];
      var k: int;
      var i: int;
      var f: int;
      var page: int;
      var l: int;
      var s: int;

      log = logDur;
      k = choose(sizeof(logVol) + 1);                    // a prefix of the unflushed records
      while (i < k) { log += (sizeof(log), logVol[i]); i = i + 1; }

      k = choose(sizeof(dirPending) + 1);                // renames: in order, some or none
      if (k == 0) dir = dirDur; else dir = dirPending[k - 1];

      f = Settle(inodes[dir["page"]]);

      // recovery, as DocLog::open does it (log.rs:848-877)
      l = Last(log, false);
      s = Last(log, true);
      if (f == l) {
        page = f;                                        // clean
      } else if (f == s) {
        page = l;                                        // unsaved typing: L is saved
      } else {
        log += (sizeof(log), (kind = EXT, text = f));    // an outside edit: recorded, F kept
        page = f;
      }
      announce eRecovered, (page = page, fileAtCrash = f, durableLog = Texts(logDur, default(seq[tRec])),
                            history = Texts(log, default(seq[tRec])));
    }
    on eLogAppend do (r: (from: machine, rec: tRec)) { send r.from, eCrashed; }
    on eWriteTemp do (r: (from: machine, text: int)) { send r.from, eCrashed; }
    on eOtherWrite do (r: (from: machine, ino: int, text: int)) { send r.from, eCrashed; }
    on eLogSync, eSyncTemp, eSwap, eUnlinkTemp, eDirSync, eOtherOpen do (from: machine) { send from, eCrashed; }
    ignore ePowerLoss, eFinish;
  }

  fun Rename(name: string, ino: int) {
    dirCur[name] = ino;
    dirPending += (sizeof(dirPending), dirCur);
  }

  // What an inode holds after the power goes: flushed data, or whatever the disk had got to.
  fun Settle(i: tIno): int {
    var c: int;
    if (i.cur == i.dur) return i.cur;
    c = choose(3);
    if (c == 0) return i.dur;
    if (c == 1) return i.cur;
    if (i.dur == EMPTY()) return EMPTY();                // a new file: empty or the text so far
    return MIX();
  }
}

// The texts a log can reproduce (EDIT and EXT records), plus `extra`'s.
fun Texts(a: seq[tRec], b: seq[tRec]): set[int] {
  var out: set[int];
  var r: tRec;
  foreach (r in a) { if (r.kind != SAVE) out += (r.text); }
  foreach (r in b) { if (r.kind != SAVE) out += (r.text); }
  return out;
}

// The last logged text (L), or with `saved` the last saved one (S).
fun Last(log: seq[tRec], saved: bool): int {
  var i: int;
  var out: int;
  out = EMPTY();
  while (i < sizeof(log)) {
    if (saved && log[i].kind == SAVE) out = log[i].text;
    if (!saved && log[i].kind != SAVE) out = log[i].text;
    i = i + 1;
  }
  return out;
}

// ---- pile's writer thread ---------------------------------------------------------------------

// Each save is a plan of steps; one filesystem request per step, its answer moves to the next.
enum tStep {
  APPEND_EDIT,      // typing: the Edit record (Doc::update / Doc::apply)
  MAYBE_SYNC,       // CURRENT: the 2 s group commit may or may not land before the save
  LOG_SYNC,
  WRITE_TEMP,       // save::replace
  SYNC_TEMP,
  SWAP,             // RENAME_SWAP, then compare what was swapped out (holds)
  UNLINK,
  DIR_SYNC,
  APPEND_SAVE,      // the Save record (doc.rs:623)
  APPEND_EXT,       // someone else's text was there: recorded as an outside edit
  ACK,              // Event::Saved
  NEXT
}

machine Pile {
  var disk: machine;
  var design: tDesign;
  var saves: int;
  var v: int;                  // the text being saved
  var known: int;              // what pile last wrote to the page (Doc.disk)
  var outside: int;
  var plan: seq[tStep];
  var pc: int;

  start state Init {
    entry (c: (disk: machine, design: tDesign, saves: int)) {
      disk = c.disk; design = c.design; saves = c.saves;
      v = 1;
      plan = SavePlan();
      goto Step;
    }
  }

  state Step {
    entry {
      var s: tStep;
      s = plan[pc];
      if (s == ACK) { announce eAcked, v; Advance(); return; }
      if (s == NEXT) {
        v = v + 1;
        if (v > saves) { send disk, eFinish, this; raise halt; }
        plan = SavePlan(); pc = 0;
        goto Step;
      }
      if (s == MAYBE_SYNC && $) { Advance(); return; }
      if (s == APPEND_EDIT) send disk, eLogAppend, (from = this, rec = (kind = EDIT, text = v));
      if (s == MAYBE_SYNC || s == LOG_SYNC) send disk, eLogSync, this;
      if (s == WRITE_TEMP) send disk, eWriteTemp, (from = this, text = v);
      if (s == SYNC_TEMP) send disk, eSyncTemp, this;
      if (s == SWAP) send disk, eSwap, this;
      if (s == UNLINK) send disk, eUnlinkTemp, this;
      if (s == DIR_SYNC) send disk, eDirSync, this;
      if (s == APPEND_SAVE) send disk, eLogAppend, (from = this, rec = (kind = SAVE, text = v));
      if (s == APPEND_EXT) send disk, eLogAppend, (from = this, rec = (kind = EXT, text = outside));
    }
    on eOk do (x: int) {
      if (plan[pc] == SWAP && x != known && x != v) {
        // the outside text: swap it back and record it (Doc::save -> outside_change)
        outside = x;
        known = x;
        plan = default(seq[tStep]);
        plan += (0, SWAP); plan += (1, UNLINK); plan += (2, APPEND_EXT); plan += (3, LOG_SYNC);
        plan += (4, NEXT);
        pc = 0;
        goto Step;
      }
      if (plan[pc] == DIR_SYNC) known = v;
      Advance();
    }
    on eCrashed do { raise halt; }
  }

  fun Advance() { pc = pc + 1; goto Step; }

  fun SavePlan(): seq[tStep] {
    var p: seq[tStep];
    p += (sizeof(p), APPEND_EDIT);
    if (design == ACK_EARLY) p += (sizeof(p), ACK);       // bug: shown saved before any flush
    if (design == CURRENT) p += (sizeof(p), MAYBE_SYNC);  // today: only the 2 s timer flushes
    else p += (sizeof(p), LOG_SYNC);                      // write-ahead: the log flushed first
    p += (sizeof(p), WRITE_TEMP); p += (sizeof(p), SYNC_TEMP); p += (sizeof(p), SWAP);
    p += (sizeof(p), UNLINK); p += (sizeof(p), DIR_SYNC);
    p += (sizeof(p), APPEND_SAVE); p += (sizeof(p), LOG_SYNC);
    if (design != ACK_EARLY) p += (sizeof(p), ACK);
    p += (sizeof(p), NEXT);
    return p;
  }
}

// Another app writing the page: opens it, then writes through what it opened.
machine OtherApp {
  start state Run {
    entry (c: (disk: machine, active: bool)) {
      var ino: int;
      if (c.active) {
        send c.disk, eOtherOpen, this;
        receive { case eOk: (x: int) { ino = x; } case eCrashed: { raise halt; } }
        send c.disk, eOtherWrite, (from = this, ino = ino, text = OTHER());
        receive { case eOk: (x: int) { } case eCrashed: { raise halt; } }
      }
      send c.disk, eFinish, this;
    }
  }
}

// Cuts the power once, at any point (or never).
event eNotYet;
machine PowerCut {
  var disk: machine;
  start state Init {
    entry (d: machine) { disk = d; goto Wait; }
  }
  state Wait {
    entry {
      if ($) { send disk, ePowerLoss; raise halt; }
      send this, eNotYet;
    }
    on eNotYet goto Wait;
  }
}

// ---- the properties ---------------------------------------------------------------------------

spec AckedTextSurvives observes eAcked, eRecovered {
  var acked: int;
  start state Watching {
    on eAcked do (v: int) { acked = v; }
    on eRecovered do (r: (page: int, fileAtCrash: int, durableLog: set[int], history: set[int])) {
      assert r.page != MIX(), "after recovery the page is a mix of two texts";
      assert r.page >= acked || r.page == OTHER(),
        format("save {0} was acknowledged, but after recovery the page holds {1}", acked, r.page);
      assert acked in r.history, format("acknowledged text {0} is gone from the history", acked);
    }
  }
}

spec WriteAhead observes eRecovered {
  start state Watching {
    on eRecovered do (r: (page: int, fileAtCrash: int, durableLog: set[int], history: set[int])) {
      assert r.fileAtCrash in r.durableLog || r.fileAtCrash == OTHER(),
        format("G2: the page on disk held text {0}, which the durable log {1} can't reproduce",
               r.fileAtCrash, r.durableLog);
    }
  }
}

spec OtherWriteRecorded observes eFinished {
  start state Watching {
    on eFinished do (f: (page: int, history: set[int], otherLanded: bool)) {
      assert !f.otherLanded || f.page == OTHER() || OTHER() in f.history,
        "G7: another app's write was overwritten without being recorded";
    }
  }
}

// ---- scenarios --------------------------------------------------------------------------------

fun StartSaving(design: tDesign, dirDurable: bool, power: bool, other: bool) {
  var disk: machine;
  disk = new Disk((dirDurable = dirDurable,));
  new Pile((disk = disk, design = design, saves = 2));
  new OtherApp((disk = disk, active = other));
  if (power) new PowerCut(disk);
}

machine SaveCurrent    { start state S { entry { StartSaving(CURRENT, true, true, false); } } }
machine SaveWal        { start state S { entry { StartSaving(WAL, true, true, false); } } }
machine SaveAckEarly   { start state S { entry { StartSaving(ACK_EARLY, true, true, false); } } }
machine SaveWeakDir    { start state S { entry { StartSaving(WAL, false, true, false); } } }
machine SaveOtherApp   { start state S { entry { StartSaving(WAL, true, false, true); } } }
