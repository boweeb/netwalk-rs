//! The clocks that tell the session how much play time has passed.
//!
//! Neither reads the time itself. The session passes the current instant in,
//! so tests need not wait.

use netwalk_core::PlayTime;
use std::time::{Duration, Instant};

/// Play time measured with the system's monotonic clock. It counts only while
/// it is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RealClock {
    /// Time counted before the current run, kept exact so that many short runs
    /// do not each lose a fraction of a millisecond.
    counted: Duration,
    /// When the current run began. `None` while stopped.
    since: Option<Instant>,
}

impl RealClock {
    fn now(&self, instant: Instant) -> PlayTime {
        let millis = self.total(instant).as_millis();
        PlayTime::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
    }

    fn total(&self, instant: Instant) -> Duration {
        let run = self.since.map_or(Duration::ZERO, |since| {
            instant.saturating_duration_since(since)
        });
        self.counted.saturating_add(run)
    }
}

/// Where a session's time comes from. The source is chosen when the session
/// is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clock {
    Real(RealClock),
    Supplied(SuppliedClock),
}

impl Clock {
    /// A stopped real clock showing this time.
    pub(crate) const fn real(at: PlayTime) -> Clock {
        Clock::Real(RealClock {
            counted: Duration::from_millis(at.as_millis()),
            since: None,
        })
    }

    pub(crate) const fn supplied(at: PlayTime) -> Clock {
        Clock::Supplied(SuppliedClock::new(at))
    }

    /// The play time at this instant.
    pub(crate) fn now(&self, instant: Instant) -> PlayTime {
        match self {
            Clock::Real(clock) => clock.now(instant),
            Clock::Supplied(clock) => clock.now(),
        }
    }

    /// Shows this time from now on, stopped.
    pub(crate) fn reset(&mut self, at: PlayTime) {
        match self {
            Clock::Real(_) => *self = Clock::real(at),
            Clock::Supplied(clock) => clock.advance_to(at),
        }
    }

    /// Starts or stops counting. A supplied clock never counts by itself.
    pub(crate) fn set_running(&mut self, running: bool, instant: Instant) {
        let Clock::Real(clock) = self else { return };
        match (clock.since, running) {
            (None, true) => clock.since = Some(instant),
            (Some(_), false) => {
                clock.counted = clock.total(instant);
                clock.since = None;
            }
            _ => {}
        }
    }

    /// Whether time is passing without being told to.
    pub(crate) const fn is_running(&self) -> bool {
        matches!(self, Clock::Real(clock) if clock.since.is_some())
    }

    /// Moves a supplied clock. A real one cannot be told the time.
    pub(crate) fn advance_to(&mut self, at: PlayTime) {
        if let Clock::Supplied(clock) = self {
            clock.advance_to(at);
        }
    }
}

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

    #[test]
    fn a_real_clock_counts_only_while_running() {
        let start = Instant::now();
        let after = |millis| start + Duration::from_millis(millis);
        let mut clock = Clock::real(PlayTime::from_millis(100));
        assert_eq!(clock.now(after(50)), PlayTime::from_millis(100));

        clock.set_running(true, after(1_000));
        // Starting a running clock again must not lose what it has counted.
        clock.set_running(true, after(1_200));
        assert_eq!(clock.now(after(1_500)), PlayTime::from_millis(600));

        clock.set_running(false, after(2_000));
        assert!(!clock.is_running());
        assert_eq!(clock.now(after(9_000)), PlayTime::from_millis(1_100));
    }

    #[test]
    fn short_runs_add_up() {
        let start = Instant::now();
        let mut clock = Clock::real(PlayTime::ZERO);
        for run in 0..10 {
            let begin = start + Duration::from_secs(run);
            clock.set_running(true, begin);
            clock.set_running(false, begin + Duration::from_micros(300));
        }

        assert_eq!(clock.now(start), PlayTime::from_millis(3));
    }

    #[test]
    fn a_supplied_clock_never_runs() {
        let start = Instant::now();
        let mut clock = Clock::supplied(PlayTime::ZERO);

        clock.set_running(true, start);

        assert!(!clock.is_running());
        assert_eq!(clock.now(start + Duration::from_secs(5)), PlayTime::ZERO);
    }
}
