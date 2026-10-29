/*
Benchmark 1, safety, as a proof (PVerifier, P 3.x): the FIXED registry keeps a removed device out
for any number of devices, requests, resets and any message order (PVerifier delivers inflight
messages in any order). Abstractions against Registry.p: the Durable Object's storage copy is left
out (in the fixed design R2 is the registry and the copy only saves reads, control.rs:101-125), so
is the 503 on a failed copy (it only withholds acknowledgements); an instance not yet loaded
answers "not now" and asks R2 for the listing, instead of waiting for it.

Safety: a loaded instance refuses every device whose removal it acknowledged; an unloaded one
refuses everyone. `acked` is ghost state: the removals answered ok.
*/

event eRemove: (from: machine, dev: int);
event eRemoveResp: (dev: int, ok: bool);
event eAuth: (from: machine, dev: int);
event eAuthResp: (dev: int, ok: bool);
event eReset;
event eNotePut: (dev: int, epoch: int, from: machine);
event eNotePutDone: (dev: int, epoch: int, from: machine);
event eNotesList: (epoch: int);
event eNotesListed: (removed: set[int], epoch: int);

pure bucket(): machine;
pure registry(): machine;
fun RandomInt(): int;

machine Bucket {
  var removed: set[int];
  start state Serve {
    on eNotePut do (r: (dev: int, epoch: int, from: machine)) {
      removed += (r.dev);
      send registry(), eNotePutDone, (dev = r.dev, epoch = r.epoch, from = r.from);
    }
    on eNotesList do (r: (epoch: int)) {
      send registry(), eNotesListed, (removed = removed, epoch = r.epoch);
    }
  }
}

machine Registry {
  var epoch: int;               // which instance: a reset starts the next
  var loaded: bool;
  var removed: set[int];
  var acked: set[int];          // ghost

  start state Serve {
    on eReset do {
      epoch = epoch + 1;
      loaded = false;
      removed = default(set[int]);
    }
    on eNotesListed do (l: (removed: set[int], epoch: int)) {
      if (l.epoch == epoch && !loaded) {      // a fresh instance rebuilds from R2
        removed = l.removed;
        loaded = true;
      }
    }
    on eAuth do (r: (from: machine, dev: int)) {
      if (loaded) {
        send r.from, eAuthResp, (dev = r.dev, ok = !(r.dev in removed));
      } else {
        send bucket(), eNotesList, (epoch = epoch,);
        send r.from, eAuthResp, (dev = r.dev, ok = false);
      }
    }
    on eRemove do (r: (from: machine, dev: int)) {
      if (loaded) {
        send bucket(), eNotePut, (dev = r.dev, epoch = epoch, from = r.from);   // R2 first
      } else {
        send bucket(), eNotesList, (epoch = epoch,);
        send r.from, eRemoveResp, (dev = r.dev, ok = false);
      }
    }
    on eNotePutDone do (d: (dev: int, epoch: int, from: machine)) {
      if (d.epoch == epoch && loaded) {       // the instance that asked is still here
        removed += (d.dev);
        acked += (d.dev);
        send d.from, eRemoveResp, (dev = d.dev, ok = true);
      }                                       // else it was reset: its client saw an error
    }
  }
}

// Any number of clients sending any requests, and resets, forever.
machine Client {
  start state Loop {
    entry {
      var d: int;
      d = RandomInt();
      if ($) {
        send registry(), eRemove, (from = this, dev = d);
      } else if ($) {
        send registry(), eAuth, (from = this, dev = d);
      } else {
        send registry(), eReset;
      }
      goto Loop;
    }
    ignore eRemoveResp, eAuthResp;
  }
}

init-condition forall (m: machine) :: m == registry() <==> m is Registry;
init-condition forall (m: machine) :: m == bucket() <==> m is Bucket;
init-condition forall (g: Registry) :: g.epoch == 0 && !g.loaded;
init-condition forall (g: Registry) :: g.acked == default(set[int]) && g.removed == default(set[int]);
init-condition forall (b: Bucket) :: b.removed == default(set[int]);

Lemma system_config {
  invariant one_registry: forall (m: machine) :: m == registry() <==> m is Registry;
  invariant one_bucket: forall (m: machine) :: m == bucket() <==> m is Bucket;
  invariant no_put_to_registry: forall (e: eNotePut) :: inflight e ==> e targets bucket();
  invariant no_list_to_registry: forall (e: eNotesList) :: inflight e ==> e targets bucket();
  invariant no_done_to_bucket: forall (e: eNotePutDone) :: inflight e ==> e targets registry();
  invariant no_listed_to_bucket: forall (e: eNotesListed) :: inflight e ==> e targets registry();
  invariant no_remove_to_bucket: forall (e: eRemove) :: inflight e ==> e targets registry();
  invariant no_auth_to_bucket: forall (e: eAuth) :: inflight e ==> e targets registry();
  invariant no_reset_to_bucket: forall (e: eReset) :: inflight e ==> e targets registry();
  // answers go back to clients
  invariant remove_from_client: forall (e: eRemove) :: inflight e ==> e.from is Client;
  invariant auth_from_client: forall (e: eAuth) :: inflight e ==> e.from is Client;
  invariant put_from_client: forall (e: eNotePut) :: inflight e ==> e.from is Client;
  invariant done_from_client: forall (e: eNotePutDone) :: inflight e ==> e.from is Client;
  invariant remove_resp_to_client: forall (e: eRemoveResp, m: machine) :: inflight e && e targets m ==> m is Client;
  invariant auth_resp_to_client: forall (e: eAuthResp, m: machine) :: inflight e && e targets m ==> m is Client;
}

Lemma registry {
  // what was acknowledged is in R2
  invariant acked_in_bucket: forall (g: Registry, b: Bucket, d: int) :: d in g.acked ==> d in b.removed;
  invariant done_in_bucket: forall (e: eNotePutDone, b: Bucket) :: inflight e ==> e.dev in b.removed;
  // nothing names an instance that hasn't started
  invariant list_epoch: forall (e: eNotesList, g: Registry) :: inflight e ==> e.epoch <= g.epoch;
  invariant listed_epoch: forall (e: eNotesListed, g: Registry) :: inflight e ==> e.epoch <= g.epoch;
  // a listing this unloaded instance may still take holds every acknowledged removal
  invariant listing_holds_acked: forall (e: eNotesListed, g: Registry, d: int) ::
    inflight e && e.epoch == g.epoch && !g.loaded && d in g.acked ==> d in e.removed;
}

// the property: a loaded instance refuses every acknowledged removal (an unloaded one refuses all)
invariant removed_stays_out: forall (g: Registry, d: int) :: g.loaded && d in g.acked ==> d in g.removed;

Proof {
  prove system_config;
  prove registry using system_config;
  prove removed_stays_out using registry, system_config;
  prove default using system_config;
}
