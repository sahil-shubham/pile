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

use std::collections::{BTreeSet, HashSet};

use crate::device::DeviceId;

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

pub struct Replay {
    floor: i64,
    seen: HashSet<(DeviceId, [u8; 16])>,
    by_time: BTreeSet<(i64, DeviceId, [u8; 16])>,
}

impl Replay {
    /// A server that started at `now`.
    pub fn starting(now: i64) -> Replay {
        Replay {
            floor: now - GRACE,
            seen: HashSet::new(),
            by_time: BTreeSet::new(),
        }
    }

    /// Takes a request signed at `time` with `nonce` by `device`, or says why not.
    pub fn take(
        &mut self,
        device: DeviceId,
        time: i64,
        nonce: [u8; 16],
        now: i64,
    ) -> Result<(), Refused> {
        self.forget_before(now - SKEW);
        if (time - now).abs() > SKEW || time < self.floor {
            return Err(Refused::Stale);
        }
        if !self.seen.insert((device, nonce)) {
            return Err(Refused::Replayed);
        }
        self.by_time.insert((time, device, nonce));
        if self.by_time.len() > MAX_KEPT
            && let Some((oldest, ..)) = self.by_time.first().copied()
        {
            // Everything at the oldest time goes, and that time is refused from now on.
            self.floor = self.floor.max(oldest + 1);
            self.forget_before(oldest + 1);
        }
        Ok(())
    }

    /// Nonces signed before `time`: no request signed then is taken any more.
    fn forget_before(&mut self, time: i64) {
        while let Some(&(t, device, nonce)) = self.by_time.first() {
            if t >= time {
                break;
            }
            self.by_time.pop_first();
            self.seen.remove(&(device, nonce));
        }
    }

    /// How many nonces are kept.
    pub fn kept(&self) -> usize {
        self.seen.len()
    }
}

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
}
