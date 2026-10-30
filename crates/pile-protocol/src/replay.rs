//! Refusing a request sent again (`docs/research/sync-server.md` §4.2). A signed request is
//! taken once: its time must be within `SKEW` of the server's clock, and its nonce not seen
//! from that device before. Nonces are kept only as long as their requests could still be
//! taken, so the memory is bounded by what arrives in `2 × SKEW`.
//!
//! What the server remembers lives in memory. A server that starts (or, on Cloudflare, a
//! Durable Object that wakes) knows no nonces, so it takes nothing signed before it started
//! (`floor`), less `GRACE` for the request that woke it. A request is never refused for
//! being early or late by up to `SKEW`; devices sign with the server's time (`api::Refusal`
//! carries it), so their clocks needn't be right.
//!
//! Proved with Verus (`scripts/check-verus.sh`; specs/README.md, Verus, W1 and W2), whatever the
//! clock does: a request (device, nonce, time) is taken at most once, and refused as stale only
//! outside the window or before the floor, as a replay only if that nonce was taken. The sets
//! are trusted (`Kept`, checked against a map by a property test).

use std::collections::{BTreeSet, HashSet};

use vstd::prelude::*;

use crate::device::DeviceId;

verus! {

/// How far a request's time may be from the server's, either way.
pub const SKEW: i64 = 120;

/// How long before it started a server still takes a request from: the one that woke it was
/// signed a moment before.
pub const GRACE: i64 = 2;

/// Nonces kept at most; past it, the oldest go and nothing older than them is taken.
const MAX_KEPT: usize = 200_000;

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

/// The nonces kept, each with the time its request was signed at: a hash set to find one, an
/// ordered set to forget the oldest. Trusted, as the map `model` describes:
/// `tests::kept_is_the_map_the_proofs_assume` runs it against one.
#[verifier::external_body]
struct Kept {
    seen: HashSet<(DeviceId, [u8; 16])>,
    by_time: BTreeSet<(i64, DeviceId, [u8; 16])>,
}

impl Kept {
    uninterp spec fn model(&self) -> Map<Key, i64>;

    #[verifier::external_body]
    fn new() -> (kept: Kept)
        ensures
            kept.model() == Map::<Key, i64>::empty(),
    {
        Kept { seen: HashSet::new(), by_time: BTreeSet::new() }
    }

    /// Keeps `key`, signed at `time`, unless it's kept already.
    #[verifier::external_body]
    fn insert_new(&mut self, key: Key, time: i64) -> (inserted: bool)
        ensures
            inserted == !old(self).model().contains_key(key),
            final(self).model() == if inserted { old(self).model().insert(key, time) } else { old(self).model() },
    {
        if !self.seen.insert(key) {
            return false;
        }
        self.by_time.insert((time, key.0, key.1));
        true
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

    #[derive(Clone, Debug)]
    enum KeptOp {
        Insert(u8, u8, i64),
        Forget(i64),
    }

    fn kept_op() -> impl proptest::strategy::Strategy<Value = KeptOp> {
        use proptest::prelude::*;
        prop_oneof![
            (0..3u8, 0..4u8, 0..20i64).prop_map(|(d, n, t)| KeptOp::Insert(d, n, t)),
            (0..22i64).prop_map(KeptOp::Forget),
        ]
    }

    proptest::proptest! {
        /// `Kept` is the map `Kept::model` the proofs take it for: `insert_new`, `forget_before`
        /// and `oldest` against a `BTreeMap` from nonce to time.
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
                    KeptOp::Forget(t) => {
                        kept.forget_before(t);
                        model.retain(|_, at| *at >= t);
                    }
                }
                proptest::prop_assert_eq!(kept.len(), model.len());
                proptest::prop_assert_eq!(kept.oldest(), model.values().min().copied());
                for (key, at) in &model {
                    proptest::prop_assert!(kept.seen.contains(key) && kept.by_time.contains(&(*at, key.0, key.1)));
                }
            }
        }
    }
}
