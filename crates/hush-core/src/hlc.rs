//! Hybrid logical clock. Total order is `(wall_ms, counter)`; ties between
//! devices are broken by device key at the call site.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Hlc {
    pub wall_ms: u64,
    pub counter: u32,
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
            Hlc { wall_ms: self.last.wall_ms, counter: self.last.counter + 1 }
        };
        self.last
    }

    /// Fold in a remote timestamp so later local events sort after it.
    pub fn observe(&mut self, remote: Hlc, wall_ms: u64) -> Hlc {
        let w = wall_ms.max(self.last.wall_ms).max(remote.wall_ms);
        let counter = match (w == self.last.wall_ms, w == remote.wall_ms) {
            (true, true) => self.last.counter.max(remote.counter) + 1,
            (true, false) => self.last.counter + 1,
            (false, true) => remote.counter + 1,
            (false, false) => 0,
        };
        self.last = Hlc { wall_ms: w, counter };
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
    fn observe_orders_after_remote() {
        let mut c = Clock::default();
        let remote = Hlc { wall_ms: 1_000, counter: 7 };
        let t = c.observe(remote, 10);
        assert!(t > remote);
        assert!(c.now(10) > t);
    }
}
