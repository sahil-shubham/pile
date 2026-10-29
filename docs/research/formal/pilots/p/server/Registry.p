/*
Benchmark 1, safety: the two-store registry (docs/research/sync-server.md, "Fixed after review").

The device registry is a set of write-once notes in the bucket (R2, `s/r/<device>.json` for a
removal; pile-server/src/registry.rs:591). The Durable Object keeps a copy of the notes in its own
storage (pile-server-worker/src/doorbell.rs:144-182). The runtime may reset the object at any time:
its memory goes, its storage stays, and a storage write the dead instance had not finished is lost.

OLD:   the removal is answered once R2 has it; the copy into storage follows, and a failed copy is
       only logged. A fresh instance loads its storage copy whenever it isn't empty, never R2.
FIXED: a fresh instance rebuilds from R2's listing (LocalControl::load_reconciled,
       pile-server/src/control.rs:101-125); every answer waits for its copy and fails (503) if the
       copy can't be stored (doorbell.rs:239-242).

Property: once a removal is acknowledged, that device is never authorized again.
*/

enum tVariant { OLD, FIXED }

type tRegCfg = (variant: tVariant, resets: int, copyFailures: int, polls: int, tries: int);

// ---- the bucket (R2): takes every note it is given, loses nothing --------------------------

event eNotePut: (from: machine, dev: int);
event eNotePutDone;
event eNotesList: machine;
event eNotesListed: set[int];

machine NoteBucket {
  var removed: set[int];
  start state Serve {
    on eNotePut do (r: (from: machine, dev: int)) {
      removed += (r.dev);            // write-once: a second put finds it taken, same outcome
      send r.from, eNotePutDone;
    }
    on eNotesList do (from: machine) { send from, eNotesListed, removed; }
  }
}

// ---- the Durable Object's storage: survives resets; serialises them with the copies ---------

event eStore: (epoch: int, dev: int);
event eStored: (epoch: int, ok: bool);
event eSnapshot: machine;
event eSnapshotIs: set[int];
event eRestore: set[int];
event eReset;                        // the runtime drops the instance
event eInstanceReset;

machine ObjectStorage {
  var obj: machine;
  var removed: set[int];
  var epoch: int;
  var failuresLeft: int;
  start state Init {
    entry (c: (failures: int)) { failuresLeft = c.failures; goto Serve; }
  }
  state Serve {
    on eAttach do (o: machine) { obj = o; }
    on eStore do (s: (epoch: int, dev: int)) {
      if (s.epoch != epoch) {        // from an instance already gone: never stored
        send obj, eStored, (epoch = s.epoch, ok = false);
      } else if (failuresLeft > 0 && $) {
        failuresLeft = failuresLeft - 1;
        send obj, eStored, (epoch = s.epoch, ok = false);
      } else {
        removed += (s.dev);
        send obj, eStored, (epoch = s.epoch, ok = true);
      }
    }
    on eSnapshot do (from: machine) { send from, eSnapshotIs, removed; }
    on eRestore do (l: set[int]) { removed = l; }
    on eReset do { epoch = epoch + 1; send obj, eInstanceReset; }
  }
}
event eAttach: machine;

// ---- the Durable Object instance --------------------------------------------------------------

event eRemove: (from: machine, dev: int);
event eRemoveResp: (dev: int, ok: bool);
event eAuth: (from: machine, dev: int);
event eAuthResp: (dev: int, ok: bool);

machine RegistryObject {
  var variant: tVariant;
  var bucket: machine;
  var storage: machine;
  var epoch: int;
  // instance memory: lost on a reset
  var loaded: bool;
  var removed: set[int];
  // the removal in flight
  var reqFrom: machine;
  var reqDev: int;

  start state Init {
    entry (c: (variant: tVariant, bucket: machine, storage: machine)) {
      variant = c.variant; bucket = c.bucket; storage = c.storage;
      goto Serving;
    }
  }

  state Serving {
    on eInstanceReset do { Forget(); }
    ignore eStored;                  // OLD: the copy's outcome is only logged
    on eAuth do (r: (from: machine, dev: int)) {
      Load();
      send r.from, eAuthResp, (dev = r.dev, ok = !(r.dev in removed));
    }
    on eRemove do (r: (from: machine, dev: int)) {
      Load();
      reqFrom = r.from;
      reqDev = r.dev;
      send bucket, eNotePut, (from = this, dev = r.dev);   // R2 first
      goto WritingBucket;
    }
  }

  state WritingBucket {
    defer eAuth, eRemove;
    ignore eStored;
    on eInstanceReset goto Dead;
    on eNotePutDone do {
      removed += (reqDev);
      send storage, eStore, (epoch = epoch, dev = reqDev);
      if (variant == OLD) {
        send reqFrom, eRemoveResp, (dev = reqDev, ok = true);   // answered before the copy
        goto Serving;
      }
      goto WritingCopy;
    }
  }

  state WritingCopy {                // FIXED only: the answer waits for the copy
    defer eAuth, eRemove;
    on eInstanceReset do {
      send reqFrom, eRemoveResp, (dev = reqDev, ok = false);
      Forget();
      goto Serving;
    }
    on eStored do (s: (epoch: int, ok: bool)) {
      send reqFrom, eRemoveResp, (dev = reqDev, ok = s.ok);     // 503 when not stored
      goto Serving;
    }
  }

  // Reset with R2's answer outstanding: the client sees an error; R2's write still lands.
  state Dead {
    entry {
      send reqFrom, eRemoveResp, (dev = reqDev, ok = false);
      Forget();
    }
    defer eAuth, eRemove;
    ignore eStored;
    on eInstanceReset do { epoch = epoch + 1; }
    on eNotePutDone goto Serving;
  }

  fun Forget() {
    epoch = epoch + 1;
    loaded = false;
    removed = default(set[int]);
  }

  fun Load() {
    var copy: set[int];
    if (loaded) return;
    if (variant == OLD) {
      send storage, eSnapshot, this;            // the copy holds the registrations: never empty
      receive { case eSnapshotIs: (l: set[int]) { copy = l; } }
      removed = copy;                           // OLD: its own snapshot, never R2
    } else {
      send bucket, eNotesList, this;            // FIXED: R2 is the registry
      receive { case eNotesListed: (l: set[int]) { removed = l; } }
      send storage, eRestore, removed;          // and the copy is restored from it
    }
    loaded = true;
  }
}

// ---- clients ----------------------------------------------------------------------------------

// The device doing the removing; retries a failed request.
machine Remover {
  var obj: machine;
  var dev: int;
  var tries: int;
  start state Init {
    entry (c: (obj: machine, dev: int, tries: int)) {
      obj = c.obj; dev = c.dev; tries = c.tries;
      goto Removing;
    }
  }
  state Removing {
    entry { send obj, eRemove, (from = this, dev = dev); }
    on eRemoveResp do (r: (dev: int, ok: bool)) {
      tries = tries - 1;
      if (r.ok || tries == 0) goto Done;
      goto Removing;
    }
  }
  state Done { ignore eRemoveResp; }
}

// The device being removed; keeps asking to be let in.
machine Knocker {
  var obj: machine;
  var dev: int;
  var left: int;
  start state Init {
    entry (c: (obj: machine, dev: int, polls: int)) {
      obj = c.obj; dev = c.dev; left = c.polls;
      goto Knocking;
    }
  }
  state Knocking {
    entry {
      if (left == 0) raise halt;
      left = left - 1;
      send obj, eAuth, (from = this, dev = dev);
    }
    on eAuthResp goto Knocking;
  }
}

// Resets the object up to n times, at any point.
event eResetLater;
machine Resetter {
  var target: machine;
  var left: int;
  start state Init {
    entry (c: (target: machine, n: int)) { target = c.target; left = c.n; goto Maybe; }
  }
  state Maybe {
    entry {
      if (left == 0) raise halt;
      if ($) { send target, eReset; left = left - 1; }
      send this, eResetLater;
    }
    on eResetLater goto Maybe;
  }
}

// ---- the property -----------------------------------------------------------------------------

spec RemovedStaysOut observes eRemoveResp, eAuthResp {
  var acked: set[int];
  start state Watching {
    on eRemoveResp do (r: (dev: int, ok: bool)) { if (r.ok) acked += (r.dev); }
    on eAuthResp do (r: (dev: int, ok: bool)) {
      assert !(r.ok && r.dev in acked),
        format("device {0} let in after its removal was acknowledged", r.dev);
    }
  }
}

// ---- scenarios --------------------------------------------------------------------------------

fun StartRegistry(cfg: tRegCfg) {
  var bucket: machine;
  var storage: machine;
  var obj: machine;
  bucket = new NoteBucket();
  storage = new ObjectStorage((failures = cfg.copyFailures,));
  obj = new RegistryObject((variant = cfg.variant, bucket = bucket, storage = storage));
  send storage, eAttach, obj;
  new Remover((obj = obj, dev = 2, tries = cfg.tries));
  new Knocker((obj = obj, dev = 2, polls = cfg.polls));
  new Resetter((target = storage, n = cfg.resets));
}

machine OldRegistryCopyFails {  // a failed copy (only logged), then a reset some time later
  start state Init { entry { StartRegistry((variant = OLD, resets = 1, copyFailures = 1, polls = 3, tries = 3)); } }
}
machine OldRegistryReset {       // no copy fails: a reset lands between the two writes
  start state Init { entry { StartRegistry((variant = OLD, resets = 1, copyFailures = 0, polls = 3, tries = 3)); } }
}
machine FixedRegistry {
  start state Init { entry { StartRegistry((variant = FIXED, resets = 2, copyFailures = 2, polls = 3, tries = 5)); } }
}
