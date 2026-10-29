/*
Rules every pile edit log must satisfy, checked on real logs by PObserve.

One event per log record (pile-core/src/log.rs:160-233, `enum Record`, serde tag "k"). PObserve
partitions events by key (document + writer), so each segment chain gets its own monitor.

  R1 (G6, append-only): edit and merge records number the states 1, 2, 3, ... with no gap or
     repeat; snap, save, open and close records name the current state (s = the last edit's).
  R2 (G2, write-ahead): a save by pile names the hash of the latest logged state: the file was
     written with text the log can reproduce.
  R3 (G7): a save by another app names the current state, and that state came from outside: an
     edit with src "ext", or a snap (a fresh history starts with a base snap of the file and a
     save by ext, log.rs:828-833; an outside change snaps after its edit, log.rs:867-869).
  R4: open and close name the current state's hash.
*/

enum tRecKind { SNAP, EDIT, MERGE, SAVE, OPEN, CLOSE, MOVE }

type tRecord = (kind: tRecKind, s: int, h: string, by: string, src: string, line: int);

event eRecord: tRecord;

spec EditLogRules observes eRecord {
  var started: bool;
  var s: int;
  var h: string;
  var lastSrc: string;

  start state Reading {
    on eRecord do (r: tRecord) {
      if (r.kind == MOVE) return;
      if (r.kind == EDIT || r.kind == MERGE) {
        if (started) {
          assert r.s == s + 1,
            format("R1: line {0}: state {1} follows state {2}", r.line, r.s, s);
        }
        s = r.s;
        h = r.h;
        lastSrc = r.src;
        started = true;
        return;
      }
      if (r.kind == SNAP) {
        if (started) {
          assert r.s == s, format("R1: line {0}: snap of state {1} at state {2}", r.line, r.s, s);
        }
        s = r.s;
        h = r.h;                       // the parser gives a snap the state hash of its object
        lastSrc = "snap";
        started = true;
        return;
      }
      if (!started) return;            // a segment read from its middle: nothing to compare yet
      assert r.s == s, format("R1: line {0}: names state {1}, the log is at {2}", r.line, r.s, s);
      if (r.kind == SAVE && r.by == "pile") {
        assert r.h == h,
          format("R2: line {0}: pile saved text {1}, the latest logged state is {2}", r.line, r.h, h);
      }
      if (r.kind == SAVE && r.by == "ext") {
        assert r.h == h && (lastSrc == "ext" || lastSrc == "snap"),
          format("R3: line {0}: an outside save {1} without its outside edit (latest {2} from {3})",
                 r.line, r.h, h, lastSrc);
      }
      if (r.kind == OPEN || r.kind == CLOSE) {
        assert r.h == h, format("R4: line {0}: {1} names {2}, the latest logged state is {3}", r.line, r.kind, r.h, h);
      }
    }
  }
}
