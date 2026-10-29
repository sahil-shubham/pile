/*
Benchmark 1, liveness: "manifest written, notification lost" (docs/research/sync-server.md,
"Fixed after review"; pile-server/src/gateway.rs:204-214, control.rs:6-11).

A device's manifest PUT under `m/` is a bucket write plus a call to the control plane that moves
the manifests' generation on. Other devices list `m/` with If-None-Match: their last generation, and
get 304 when it hasn't moved (gateway.rs:263-270). The request can be dropped between the bucket's
write and the second call (a Worker out of time, a client hanging up).

OLD:   bucket write, then `manifests_changed` only if the bucket said Written. A dropped second call
       leaves the generation where it was; a retry finds the name taken and calls nothing.
FIXED: `manifest_begin` stores a pending change before the bucket is touched; `manifests_changed`
       finishes it whatever the bucket said; while anything is pending no listing answers 304; one
       pending past PENDING_GRACE is finished by the next request (here: after GRACE listings).

Property (liveness): every manifest written is eventually listed by every device that keeps polling.
Needs fairness: drops are finite (a bounded budget) and the polling device keeps being scheduled.
*/

event eManifestPut: (from: machine, m: int);
event eManifestPutDone: (written: bool);
event eManifestList: machine;
event eManifestListing: set[int];
event eManifestStored: int;          // announced when the bucket takes a manifest

machine ManifestBucket {
  var manifests: set[int];
  start state Serve {
    on eManifestPut do (r: (from: machine, m: int)) {
      var written: bool;
      written = !(r.m in manifests);
      if (written) {
        manifests += (r.m);
        announce eManifestStored, r.m;
      }
      send r.from, eManifestPutDone, (written = written,);
    }
    on eManifestList do (from: machine) { send from, eManifestListing, manifests; }
  }
}

// ---- the control plane (the Durable Object) ---------------------------------------------------

event eBegin: (from: machine, m: int);
event eBegun;
event eChanged: (m: int, written: bool);
event eListReq: (from: machine, etag: int);
event eGrant: (generation: int, pending: bool);

machine Control {
  var variant: tVariant;
  var grace: int;
  var generation: int;
  var pending: map[int, int];        // manifest -> listings seen since it began (kept in storage)

  start state Init {
    entry (c: (variant: tVariant, grace: int)) { variant = c.variant; grace = c.grace; goto Serve; }
  }
  state Serve {
    on eBegin do (b: (from: machine, m: int)) {
      pending[b.m] = 0;
      send b.from, eBegun;
    }
    on eChanged do (c: (m: int, written: bool)) {
      if (variant == FIXED || c.written) {
        generation = generation + 1;
        if (c.m in pending) pending -= (c.m);
      }
    }
    on eListReq do (r: (from: machine, etag: int)) {
      var m: int;
      foreach (m in keys(pending)) {     // past the grace: finished as if the call had come
        pending[m] = pending[m] + 1;
        if (pending[m] >= grace) {
          pending -= (m);
          generation = generation + 1;
        }
      }
      send r.from, eGrant, (generation = generation, pending = sizeof(pending) > 0);
    }
  }
}

// ---- one PUT request through the Worker ---------------------------------------------------------

event ePutResult: (ok: bool);

machine PutRequest {
  start state Run {
    entry (c: (variant: tVariant, control: machine, bucket: machine, client: machine, m: int, dropAfterWrite: bool)) {
      var written: bool;
      if (c.variant == FIXED) {
        send c.control, eBegin, (from = this, m = c.m);
        receive { case eBegun: { } }
      }
      send c.bucket, eManifestPut, (from = this, m = c.m);
      receive { case eManifestPutDone: (r: (written: bool)) { written = r.written; } }
      if (c.dropAfterWrite) {            // the request dies between the bucket and the second call
        send c.client, ePutResult, (ok = false,);
        raise halt;
      }
      send c.control, eChanged, (m = c.m, written = written);
      send c.client, ePutResult, (ok = true,);
    }
  }
}

// The writing device: pushes manifests 1..n, retrying a failed request.
machine Pusher {
  var cfg: (variant: tVariant, control: machine, bucket: machine, n: int, drops: int);
  var m: int;
  start state Init {
    entry (c: (variant: tVariant, control: machine, bucket: machine, n: int, drops: int)) {
      cfg = c;
      m = 1;
      goto Pushing;
    }
  }
  state Pushing {
    entry {
      var drop: bool;
      if (m > cfg.n) goto Done;
      drop = cfg.drops > 0 && $;
      if (drop) cfg.drops = cfg.drops - 1;
      new PutRequest((variant = cfg.variant, control = cfg.control, bucket = cfg.bucket,
                      client = this, m = m, dropAfterWrite = drop));
    }
    on ePutResult do (r: (ok: bool)) {
      if (r.ok) m = m + 1;
      goto Pushing;
    }
  }
  state Done { }
}

// A device that keeps syncing: lists m/ with its last generation, forever.
event eSeen: set[int];
event ePollAgain;
machine Poller {
  var control: machine;
  var bucket: machine;
  var etag: int;
  start state Init {
    entry (c: (control: machine, bucket: machine)) {
      control = c.control; bucket = c.bucket;
      etag = -1;
      goto Polling;
    }
  }
  state Polling {
    entry {
      send control, eListReq, (from = this, etag = etag);
      receive {
        case eGrant: (g: (generation: int, pending: bool)) {
          if (g.pending || g.generation != etag) {      // 200: a listing
            send bucket, eManifestList, this;
            receive { case eManifestListing: (l: set[int]) { announce eSeen, l; } }
            etag = g.generation;
          }                                             // else 304: nothing new
        }
      }
      send this, ePollAgain;
    }
    on ePollAgain goto Polling;
  }
}

// ---- the property -----------------------------------------------------------------------------

spec EveryManifestIsSeen observes eManifestStored, eSeen {
  var unseen: set[int];
  start cold state AllSeen {
    on eManifestStored goto Waiting with (m: int) { unseen += (m); }
    ignore eSeen;
  }
  hot state Waiting {
    on eManifestStored do (m: int) { unseen += (m); }
    on eSeen do (l: set[int]) {
      var m: int;
      foreach (m in l) { if (m in unseen) unseen -= (m); }
      if (sizeof(unseen) == 0) goto AllSeen;
    }
  }
}

// ---- scenarios --------------------------------------------------------------------------------

fun StartManifests(variant: tVariant, n: int, drops: int) {
  var bucket: machine;
  var control: machine;
  bucket = new ManifestBucket();
  control = new Control((variant = variant, grace = 2));
  new Poller((control = control, bucket = bucket));
  new Pusher((variant = variant, control = control, bucket = bucket, n = n, drops = drops));
}

machine OldManifests {
  start state Init { entry { StartManifests(OLD, 2, 1); } }
}
machine FixedManifests {
  start state Init { entry { StartManifests(FIXED, 2, 2); } }
}
