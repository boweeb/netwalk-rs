//! The clock that tells the session how much play time has passed.

use netwalk_core::PlayTime;

/// A clock that moves only when it is told to.
///
/// Tests and replay playback use it, so they run instantly and give exact
/// results. Only code inside the host process can move it: no protocol
/// message carries a time, so a remote client cannot influence it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SuppliedClock {
    now: PlayTime,
}

impl SuppliedClock {
    /// A clock showing this time.
    #[must_use]
    pub const fn new(now: PlayTime) -> SuppliedClock {
        SuppliedClock { now }
    }

    /// The time the clock shows.
    #[must_use]
    pub const fn now(&self) -> PlayTime {
        self.now
    }

    /// Sets the time. The clock does not refuse to go backward, because the
    /// game is the one place that decides whether a time is allowed.
    pub fn advance_to(&mut self, at: PlayTime) {
        self.now = at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_stays_put_until_told() {
        let mut clock = SuppliedClock::new(PlayTime::from_millis(5));
        // Reading it any number of times changes nothing.
        assert_eq!(clock.now(), PlayTime::from_millis(5));
        assert_eq!(clock.now(), PlayTime::from_millis(5));
        clock.advance_to(PlayTime::from_millis(1500));
        assert_eq!(clock.now(), PlayTime::from_millis(1500));
    }
}
