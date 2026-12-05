//! Hybrid logical clock. Total order is `(wall_ms, counter)`; ties between
//! devices are broken by device key at the call site.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Hlc {
    pub wall_ms: u64,
    pub counter: u32,
}

/// How far ahead of this device's clock a remote timestamp may be. Ops beyond it are refused for now (sync offers
/// them again on every connect, so they are taken once the clocks agree) and never move this clock.
pub const MAX_FUTURE_MS: u64 = 60 * 60 * 1000;

/// Whether a remote timestamp is close enough to `wall_ms` to accept.
pub fn plausible(remote: Hlc, wall_ms: u64) -> bool {
    remote.wall_ms <= wall_ms.saturating_add(MAX_FUTURE_MS)
}

#[derive(Debug, Default)]
pub struct Clock {
    last: Hlc,
}

impl Clock {
    pub fn new(last: Hlc) -> Self {
        Self { last }
    }

    /// Timestamp for a local event.
    pub fn now(&mut self, wall_ms: u64) -> Hlc {
        self.last = if wall_ms > self.last.wall_ms {
            Hlc { wall_ms, counter: 0 }
        } else {
            Self::next(self.last)
        };
        self.last
    }

    /// The timestamp right after `t`; a full counter moves on to the next millisecond instead of wrapping.
    fn next(t: Hlc) -> Hlc {
        match t.counter.checked_add(1) {
            Some(counter) => Hlc { wall_ms: t.wall_ms, counter },
            None => Hlc { wall_ms: t.wall_ms.saturating_add(1), counter: 0 },
        }
    }

    /// Fold in a remote timestamp so later local events sort after it.
    /// A timestamp too far in the future (see [`plausible`]) is ignored, so one bad op cannot drag the clock ahead.
    pub fn observe(&mut self, remote: Hlc, wall_ms: u64) -> Hlc {
        if !plausible(remote, wall_ms) {
            return self.now(wall_ms);
        }
        let w = wall_ms.max(self.last.wall_ms).max(remote.wall_ms);
        self.last = match (w == self.last.wall_ms, w == remote.wall_ms) {
            (true, true) => Self::next(Hlc { wall_ms: w, counter: self.last.counter.max(remote.counter) }),
            (true, false) => Self::next(self.last),
            (false, true) => Self::next(remote),
            (false, false) => Hlc { wall_ms: w, counter: 0 },
        };
        self.last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monotonic_even_if_wall_clock_goes_back() {
        let mut c = Clock::default();
        let a = c.now(100);
        let b = c.now(100);
        let d = c.now(50);
        assert!(a < b && b < d);
    }

    #[test]
    fn far_future_timestamps_do_not_move_the_clock() {
        let mut c = Clock::default();
        let t = c.observe(Hlc { wall_ms: 10 + MAX_FUTURE_MS + 1, counter: 0 }, 10);
        assert_eq!(t.wall_ms, 10);
        assert!(!plausible(Hlc { wall_ms: u64::MAX, counter: 0 }, 10));
        assert!(plausible(Hlc { wall_ms: 10 + MAX_FUTURE_MS, counter: 0 }, 10));
    }

    #[test]
    fn a_full_counter_moves_to_the_next_millisecond() {
        let mut c = Clock::new(Hlc { wall_ms: 5, counter: u32::MAX });
        let t = c.now(5);
        assert_eq!(t, Hlc { wall_ms: 6, counter: 0 });
        let mut c = Clock::default();
        let t = c.observe(Hlc { wall_ms: 7, counter: u32::MAX }, 7);
        assert_eq!(t, Hlc { wall_ms: 8, counter: 0 });
    }

    #[test]
    fn observe_orders_after_remote() {
        let mut c = Clock::default();
        let remote = Hlc { wall_ms: 1_000, counter: 7 };
        let t = c.observe(remote, 10);
        assert!(t > remote);
        assert!(c.now(10) > t);
    }
}
