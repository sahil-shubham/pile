//! Refusing a request sent again (`docs/research/sync-server.md` §4.2,
//! `docs/research/server-cpu.md` §5). A signed request is taken once: its time must be within
//! `SKEW` of the server's clock, and its nonce not seen from that device before. Nonces are kept
//! only as long as their requests could still be taken, so the memory is bounded by what
//! arrives in `2 × SKEW`.
//!
//! A write of a name that is written once and never removed (a chunk, a snapshot, a join note:
//! `pile_server::gateway::write_once_window`) is the exception: sent again, it's refused by the
//! name being taken (412), so it keeps no nonce, and its time may be as old as its upload could
//! take at `RATE` (`write_once_fresh`). The server's checks are made only once the upload has
//! arrived, so a large body on a slow uplink would otherwise always be stale.
//!
//! What the server remembers lives in memory, and on Cloudflare also in the Durable Object's
//! storage: every nonce kept is stored before its request is answered, and a woken object takes
//! them back (`resume`), so it refuses exactly what its predecessors took and needs no floor
//! at its start. A server with nothing stored (natively, a process that starts) takes nothing
//! signed before it started (`starting`'s floor), less `GRACE` for the request that started it.
//! A request is never refused for being early or late by up to `SKEW`; devices sign with the
//! server's time (`api::Refusal` carries it), so their clocks needn't be right.
//!
//! Proved with Verus (`scripts/check-verus.sh`; specs/README.md, Verus, W1 to W4), whatever the
//! clock does: a request (device, nonce, time) is taken at most once, by one server or by the
//! woken ones after it; refused as stale only outside the window or before the floor, as a
//! replay only if that nonce was taken; a write-once write is refused exactly outside its own
//! window. The sets are trusted (`Kept`, checked against a map by a property test).

use std::collections::{BTreeSet, HashMap};

use vstd::prelude::*;

use crate::device::DeviceId;

verus! {

/// How far a request's time may be from the server's, either way.
pub const SKEW: i64 = 120;

/// How long before it started a server with nothing stored still takes a request from: the one
/// that started it was signed a moment before.
pub const GRACE: i64 = 2;

/// The slowest upload a write-once write is allowed for, in bytes a second (about 128 kbit/s):
/// its time may be `SKEW + length / RATE` old (a 32 MiB chunk: about 37 minutes).
pub const RATE: u64 = 16_000;

/// Nonces kept at most; past it, the oldest go and nothing older than them is taken.
const MAX_KEPT: usize = 200_000;

/// A nonce as it's stored: its device, the nonce, the time its request was signed at.
pub type Entry = (DeviceId, [u8; 16], i64);

/// Why a request wasn't taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Signed too long before or after now (or before this server started).
    Stale,
    /// Taken already.
    Replayed,
}

#[cfg(verus_keep_ghost)]
#[verifier::external_type_specification]
#[verifier::external_body]
pub struct ExDeviceId(DeviceId);

/// A device's nonce.
pub type Key = (DeviceId, [u8; 16]);

/// The nonces kept, each with the time its request was signed at: a hash map to find one, an
/// ordered set to forget the oldest. Trusted, as the map `model` describes:
/// `tests::kept_is_the_map_the_proofs_assume` runs it against one.
#[verifier::external_body]
struct Kept {
    seen: HashMap<(DeviceId, [u8; 16]), i64>,
    by_time: BTreeSet<(i64, DeviceId, [u8; 16])>,
}

impl Kept {
    uninterp spec fn model(&self) -> Map<Key, i64>;

    #[verifier::external_body]
    fn new() -> (kept: Kept)
        ensures
            kept.model() == Map::<Key, i64>::empty(),
    {
        Kept { seen: HashMap::new(), by_time: BTreeSet::new() }
    }

    /// Keeps `key`, signed at `time`, unless it's kept already.
    #[verifier::external_body]
    fn insert_new(&mut self, key: Key, time: i64) -> (inserted: bool)
        ensures
            inserted == !old(self).model().contains_key(key),
            final(self).model() == if inserted { old(self).model().insert(key, time) } else { old(self).model() },
    {
        if self.seen.contains_key(&key) {
            return false;
        }
        self.seen.insert(key, time);
        self.by_time.insert((time, key.0, key.1));
        true
    }

    /// The time `key` is kept at.
    #[verifier::external_body]
    fn time_of(&self, key: Key) -> (time: Option<i64>)
        ensures
            time matches Some(t) ==> self.model().contains_key(key) && self.model()[key] == t,
            time is None ==> !self.model().contains_key(key),
    {
        self.seen.get(&key).copied()
    }

    /// Keeps `key` at `time`, in place of any time it had.
    #[verifier::external_body]
    fn set(&mut self, key: Key, time: i64)
        ensures
            final(self).model() == old(self).model().insert(key, time),
    {
        if let Some(was) = self.seen.insert(key, time) {
            self.by_time.remove(&(was, key.0, key.1));
        }
        self.by_time.insert((time, key.0, key.1));
    }

    /// Forgets the nonces signed before `time`.
    #[verifier::external_body]
    fn forget_before(&mut self, time: i64)
        ensures
            forall|k: Key| #[trigger] final(self).model().contains_key(k)
                <==> old(self).model().contains_key(k) && old(self).model()[k] >= time,
            forall|k: Key| #[trigger] final(self).model().contains_key(k) ==> final(self).model()[k] == old(self).model()[k],
    {
        while let Some(&(t, device, nonce)) = self.by_time.first() {
            if t >= time {
                break;
            }
            self.by_time.pop_first();
            self.seen.remove(&(device, nonce));
        }
    }

    /// The time of the oldest nonce kept.
    #[verifier::external_body]
    fn oldest(&self) -> (oldest: Option<i64>)
        ensures
            oldest matches Some(t) ==> forall|k: Key| #[trigger] self.model().contains_key(k) ==> self.model()[k] >= t,
    {
        self.by_time.first().map(|&(t, ..)| t)
    }

    #[verifier::external_body]
    fn len(&self) -> usize {
        self.seen.len()
    }
}

fn saturating_add(a: i64, b: i64) -> (r: i64)
    requires
        b >= 0,
    ensures
        r == if a + b > i64::MAX { i64::MAX as int } else { a + b },
{
    if a > i64::MAX - b { i64::MAX } else { a + b }
}

fn saturating_sub(a: i64, b: i64) -> (r: i64)
    requires
        b >= 0,
    ensures
        r == if a - b < i64::MIN { i64::MIN as int } else { a - b },
{
    if a < i64::MIN + b { i64::MIN } else { a - b }
}

/// A request taken has its nonce kept, at its time, or was signed before the floor; a nonce kept
/// is one taken.
spec fn window_inv(taken: Set<(Key, i64)>, kept: Map<Key, i64>, floor: i64) -> bool {
    &&& forall|k: Key, t: i64| #[trigger] taken.contains((k, t)) ==> (kept.contains_key(k) && kept[k] == t) || t < floor
    &&& forall|k: Key| #[trigger] kept.contains_key(k) ==> taken.contains((k, kept[k]))
}

/// Forgetting what was signed before `cut` keeps the invariant if the floor is past it.
proof fn lemma_forget(taken: Set<(Key, i64)>, before: Map<Key, i64>, after: Map<Key, i64>, floor: i64, floor_after: i64, cut: i64)
    requires
        window_inv(taken, before, floor),
        floor <= floor_after,
        cut <= floor_after,
        forall|k: Key| #[trigger] after.contains_key(k) <==> before.contains_key(k) && before[k] >= cut,
        forall|k: Key| #[trigger] after.contains_key(k) ==> after[k] == before[k],
    ensures
        window_inv(taken, after, floor_after),
{
    assert forall|k: Key, t: i64| #[trigger] taken.contains((k, t)) implies (after.contains_key(k) && after[k] == t) || t < floor_after by {
        if before.contains_key(k) && before[k] == t && !after.contains_key(k) {
            assert(t < cut);
        }
    }
}

/// W4: a write-once write signed at `time` is taken at `now` if it's no more than `SKEW` early,
/// and no older than `SKEW` plus the time `len` bytes take at `RATE`.
pub open spec fn write_once_spec(time: i64, len: u64, now: i64) -> bool {
    time - now <= SKEW && now - time <= SKEW + (len / RATE) as int
}

/// Whether a write of a name written once and never removed, `len` bytes signed at `time`, is
/// in its window at `now`. It keeps no nonce: sent again, the name is taken.
pub fn write_once_fresh(time: i64, len: u64, now: i64) -> (ok: bool)
    ensures
        ok == write_once_spec(time, len, now),
{
    // At most u64::MAX / 16,000, far inside an i64.
    let late = SKEW + (len / RATE) as i64;
    !(time > saturating_add(now, SKEW)) && !(time < saturating_sub(now, late))
}

/// W3: what the servers before a woken one must have stored for it: every request taken at or
/// after `floor`, with its time, and nothing that wasn't taken.
pub open spec fn stored_spec(taken: Set<(Key, i64)>, entries: Seq<Entry>, floor: i64) -> bool {
    &&& forall|k: Key, t: i64| #[trigger] taken.contains((k, t)) && t >= floor
        ==> exists|j: int| 0 <= j < entries.len() && entries[j] == (k.0, k.1, t)
    &&& forall|j: int| 0 <= j < entries.len() ==> taken.contains((((#[trigger] entries[j]).0, entries[j].1), entries[j].2))
}

pub struct Replay {
    floor: i64,
    kept: Kept,
    /// Every request taken: its device's nonce and its time (only the proofs read it).
    #[cfg_attr(not(verus_keep_ghost), allow(dead_code))]
    taken: Ghost<Set<(Key, i64)>>,
}

impl Replay {
    pub closed spec fn taken(&self) -> Set<(Key, i64)> {
        self.taken@
    }

    pub closed spec fn floor(&self) -> i64 {
        self.floor
    }

    /// What `take` keeps true (`window_inv`).
    pub closed spec fn inv(&self) -> bool {
        window_inv(self.taken@, self.kept.model(), self.floor)
    }

    /// A server that started at `now`.
    pub fn starting(now: i64) -> (replay: Replay)
        ensures
            replay.inv(),
            replay.taken() == Set::<(Key, i64)>::empty(),
            replay.floor() == now - GRACE || now - GRACE < i64::MIN,
    {
        Replay { floor: saturating_sub(now, GRACE), kept: Kept::new(), taken: Ghost(Set::empty()) }
    }

    /// A server woken with what the ones before it stored (`stored_spec`): their floor, and
    /// the nonces they took at or after it. It refuses everything they took (W1 goes on over
    /// `taken`, theirs), and nothing signed after `floor` for being before its start. A nonce
    /// stored at two times (the same nonce signed twice) keeps the later; the earlier time is
    /// refused from then on.
    pub fn resume(floor: i64, entries: &[Entry], Ghost(taken): Ghost<Set<(Key, i64)>>) -> (replay: Replay)
        requires
            stored_spec(taken, entries@, floor),
        ensures
            replay.inv(),
            replay.taken() == taken,
            replay.floor() >= floor,
    {
        let mut kept = Kept::new();
        let mut low = floor;
        let mut i: usize = 0;
        while i < entries.len()
            invariant
                i <= entries.len(),
                low >= floor,
                stored_spec(taken, entries@, floor),
                forall|k: Key| #[trigger] kept.model().contains_key(k) ==> taken.contains((k, kept.model()[k])),
                forall|j: int| 0 <= j < i ==> (#[trigger] entries@[j]).2 < low
                    || (kept.model().contains_key((entries@[j].0, entries@[j].1))
                        && kept.model()[(entries@[j].0, entries@[j].1)] == entries@[j].2),
            decreases entries.len() - i,
        {
            let (device, nonce, time) = entries[i];
            assert(taken.contains(((device, nonce), time)));
            if time >= low {
                let key = (device, nonce);
                match kept.time_of(key) {
                    None => {
                        kept.insert_new(key, time);
                    },
                    Some(was) => {
                        if time > was {
                            // The earlier time is refused from now on. Injected bug
                            // (`--cfg verus_bug_resume_keeps_earlier`): it isn't, so a request
                            // taken at it could be taken again.
                            #[cfg(not(verus_bug_resume_keeps_earlier))]
                            if low <= was {
                                low = was + 1;
                            }
                            kept.set(key, time);
                        } else if time < was && low <= time {
                            low = time + 1;
                        }
                    },
                }
            }
            i += 1;
        }
        proof {
            assert forall|k: Key, t: i64| #[trigger] taken.contains((k, t))
                implies (kept.model().contains_key(k) && kept.model()[k] == t) || t < low by {
                if t >= low {
                    let j = choose|j: int| 0 <= j < entries@.len() && entries@[j] == (k.0, k.1, t);
                    assert(entries@[j].2 == t);
                    assert((entries@[j].0, entries@[j].1) == k);
                }
            }
        }
        Replay { floor: low, kept, taken: Ghost(taken) }
    }

    /// The floor, for storing beside the nonces (`stored_spec`).
    pub fn floor_now(&self) -> (floor: i64)
        ensures
            floor == self.floor(),
    {
        self.floor
    }

    /// Takes a request signed at `time` with `nonce` by `device`, or says why not.
    #[allow(clippy::collapsible_if)] // Verus doesn't read `if … && let`.
    pub fn take(&mut self, device: DeviceId, time: i64, nonce: [u8; 16], now: i64) -> (r: Result<(), Refused>)
        requires
            old(self).inv(),
        ensures
            final(self).inv(),
            // W1: a request is taken at most once, however the clock moves between requests.
            r is Ok ==> !old(self).taken().contains(((device, nonce), time))
                && final(self).taken() == old(self).taken().insert(((device, nonce), time)),
            r is Err ==> final(self).taken() == old(self).taken(),
            // W2: refused as stale only outside the window or before the floor; as a replay only
            // if that device's nonce was taken.
            r == Err::<(), Refused>(Refused::Stale) <==> (time - now > SKEW || now - time > SKEW || time < old(self).floor()),
            r == Err::<(), Refused>(Refused::Replayed) ==> exists|t: i64| old(self).taken().contains(((device, nonce), t)),
    {
        let ghost (taken, before, floor) = (self.taken@, self.kept.model(), self.floor);
        let cutoff = saturating_sub(now, SKEW);
        self.kept.forget_before(cutoff);
        let stale = time > saturating_add(now, SKEW) || time < cutoff || time < self.floor;
        // Nothing signed before the nonces just forgotten is taken from now on, even if the clock
        // goes back. Injected bug (`--cfg verus_bug_replay_floor_stays`): the floor stays, as it
        // did before the proof.
        #[cfg(not(verus_bug_replay_floor_stays))]
        if self.floor < cutoff {
            self.floor = cutoff;
        }
        proof {
            lemma_forget(taken, before, self.kept.model(), floor, self.floor, cutoff);
        }
        if stale {
            return Err(Refused::Stale);
        }
        let key = (device, nonce);
        if !self.kept.insert_new(key, time) {
            assert(old(self).taken().contains(((device, nonce), self.kept.model()[key])));
            return Err(Refused::Replayed);
        }
        proof {
            self.taken = Ghost(self.taken@.insert((key, time)));
        }
        assert(self.inv());
        if self.kept.len() > MAX_KEPT {
            if let Some(oldest) = self.kept.oldest() {
                // Everything at the oldest time goes, and that time is refused from now on.
                let ghost (before, floor) = (self.kept.model(), self.floor);
                let past = saturating_add(oldest, 1);
                if self.floor < past {
                    self.floor = past;
                }
                self.kept.forget_before(past);
                proof {
                    lemma_forget(self.taken@, before, self.kept.model(), floor, self.floor, past);
                }
            }
        }
        Ok(())
    }

    /// How many nonces are kept.
    pub fn kept(&self) -> usize {
        self.kept.len()
    }
}

} // verus!

#[cfg(test)]
mod tests {
    use super::*;

    const D: DeviceId = DeviceId([1; 16]);
    const E: DeviceId = DeviceId([2; 16]);

    #[test]
    fn a_request_is_taken_once_within_the_window() {
        let mut r = Replay::starting(1000);
        assert_eq!(r.take(D, 1000, [1; 16], 1000), Ok(()));
        assert_eq!(r.take(D, 1000, [1; 16], 1001), Err(Refused::Replayed));
        // Another device's nonce may be the same bytes.
        assert_eq!(r.take(E, 1000, [1; 16], 1001), Ok(()));
        // Early or late by the skew is fine; past it isn't.
        assert_eq!(r.take(D, 1000 + SKEW, [2; 16], 1000), Ok(()));
        assert_eq!(r.take(D, 1000 + SKEW + 1, [3; 16], 1000), Err(Refused::Stale));
        assert_eq!(r.take(D, 1000, [4; 16], 1000 + SKEW), Ok(()));
        assert_eq!(r.take(D, 1000, [5; 16], 1001 + SKEW), Err(Refused::Stale));
    }

    #[test]
    fn a_server_that_just_started_takes_nothing_signed_before_it() {
        let mut r = Replay::starting(5000);
        assert_eq!(r.take(D, 5000 - GRACE, [1; 16], 5000), Ok(()));
        assert_eq!(r.take(D, 5000 - GRACE - 1, [2; 16], 5000), Err(Refused::Stale));
    }

    #[test]
    fn nonces_are_forgotten_once_their_requests_would_be_stale_anyway() {
        let mut r = Replay::starting(0);
        for i in 0..100u8 {
            r.take(D, 10, [i; 16], 10).unwrap();
        }
        assert_eq!(r.kept(), 100);
        r.take(D, 200, [200; 16], 200).unwrap();
        assert_eq!(r.kept(), 1, "those signed at 10 are stale at 200");
        // And a replay of a forgotten one is still refused: as stale.
        assert_eq!(r.take(D, 10, [5; 16], 200), Err(Refused::Stale));
    }

    #[test]
    fn a_request_seen_before_the_clock_went_back_is_still_refused() {
        // The proof's finding (W1): taken at 1000, its nonce forgotten at 1200, the clock back
        // at 1050. Before, the floor stayed at 998 and the same request was taken again.
        let mut r = Replay::starting(1000);
        assert_eq!(r.take(D, 1000, [1; 16], 1000), Ok(()));
        assert_eq!(r.take(D, 1200, [2; 16], 1200), Ok(()));
        assert_eq!(r.take(D, 1000, [1; 16], 1050), Err(Refused::Stale));
    }

    #[test]
    fn a_write_once_write_may_be_as_old_as_its_upload_and_keeps_no_nonce() {
        let now = 10_000;
        let len = 32 << 20;
        // 32 MiB at RATE: 2,097 s, plus the skew.
        let late = SKEW + (len / RATE) as i64;
        assert_eq!(late, 2217);
        assert!(write_once_fresh(now - 270, len, now));
        assert!(write_once_fresh(now - late, len, now));
        assert!(!write_once_fresh(now - late - 1, len, now));
        assert!(write_once_fresh(now + SKEW, len, now));
        assert!(!write_once_fresh(now + SKEW + 1, len, now));
        // A small body gets the skew and no more.
        assert!(write_once_fresh(now - SKEW, 1000, now));
        assert!(!write_once_fresh(now - SKEW - 1, 1000, now));
        // Extremes don't overflow.
        assert!(!write_once_fresh(i64::MIN, u64::MAX, i64::MAX));
        assert!(!write_once_fresh(i64::MAX, 0, i64::MIN));
        assert!(write_once_fresh(i64::MIN, u64::MAX, i64::MIN + 10));
    }

    #[test]
    fn a_woken_server_refuses_what_the_ones_before_it_took_and_nothing_else() {
        // The first instance takes three requests and goes; what it stored wakes the next.
        let mut first = Replay::starting(1000);
        for n in 1..=3u8 {
            first.take(D, 1000 + n as i64, [n; 16], 1010).unwrap();
        }
        let stored: Vec<Entry> = (1..=3u8).map(|n| (D, [n; 16], 1000 + n as i64)).collect();
        let mut woken = Replay::resume(first.floor_now(), &stored, Ghost::assume_new());
        // Signed before the wake and never seen: taken (the old floor refused it).
        assert_eq!(woken.take(D, 1020, [9; 16], 1100), Ok(()));
        // Taken by the first: refused, as a replay.
        for n in 1..=3u8 {
            assert_eq!(woken.take(D, 1000 + n as i64, [n; 16], 1100), Err(Refused::Replayed));
        }
        // The same nonce stored at two times keeps the later; the earlier is refused as stale.
        let twice = [(D, [7; 16], 1050), (D, [7; 16], 1040)];
        let mut woken = Replay::resume(900, &twice, Ghost::assume_new());
        assert_eq!(woken.take(D, 1050, [7; 16], 1100), Err(Refused::Replayed));
        assert_eq!(woken.take(D, 1040, [7; 16], 1100), Err(Refused::Stale));
        assert_eq!(woken.take(D, 1041, [8; 16], 1100), Ok(()));
    }

    #[derive(Clone, Debug)]
    enum KeptOp {
        Insert(u8, u8, i64),
        Set(u8, u8, i64),
        Forget(i64),
    }

    fn kept_op() -> impl proptest::strategy::Strategy<Value = KeptOp> {
        use proptest::prelude::*;
        prop_oneof![
            (0..3u8, 0..4u8, 0..20i64).prop_map(|(d, n, t)| KeptOp::Insert(d, n, t)),
            (0..3u8, 0..4u8, 0..20i64).prop_map(|(d, n, t)| KeptOp::Set(d, n, t)),
            (0..22i64).prop_map(KeptOp::Forget),
        ]
    }

    proptest::proptest! {
        /// `Kept` is the map `Kept::model` the proofs take it for: `insert_new`, `set`,
        /// `forget_before`, `time_of` and `oldest` against a `BTreeMap` from nonce to time.
        #[test]
        fn kept_is_the_map_the_proofs_assume(ops in proptest::collection::vec(kept_op(), 0..60)) {
            let mut kept = Kept::new();
            let mut model = std::collections::BTreeMap::<Key, i64>::new();
            for op in ops {
                match op {
                    KeptOp::Insert(d, n, t) => {
                        let key = (DeviceId([d; 16]), [n; 16]);
                        let fresh = !model.contains_key(&key);
                        proptest::prop_assert_eq!(kept.insert_new(key, t), fresh);
                        if fresh {
                            model.insert(key, t);
                        }
                    }
                    KeptOp::Set(d, n, t) => {
                        let key = (DeviceId([d; 16]), [n; 16]);
                        kept.set(key, t);
                        model.insert(key, t);
                    }
                    KeptOp::Forget(t) => {
                        kept.forget_before(t);
                        model.retain(|_, at| *at >= t);
                    }
                }
                proptest::prop_assert_eq!(kept.len(), model.len());
                proptest::prop_assert_eq!(kept.by_time.len(), model.len());
                proptest::prop_assert_eq!(kept.oldest(), model.values().min().copied());
                for d in 0..3u8 {
                    for n in 0..4u8 {
                        let key = (DeviceId([d; 16]), [n; 16]);
                        proptest::prop_assert_eq!(kept.time_of(key), model.get(&key).copied());
                    }
                }
                for (key, at) in &model {
                    proptest::prop_assert!(kept.seen.get(key) == Some(at) && kept.by_time.contains(&(*at, key.0, key.1)));
                }
            }
        }
    }
}
