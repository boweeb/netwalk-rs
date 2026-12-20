//! Elapsed play time, supplied by whoever hosts the game.

use core::fmt;

/// Elapsed play time in whole milliseconds, excluding pauses.
///
/// The core never reads a clock. The host passes this in, so tests and
/// replays can run instantly and still give exact results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PlayTime(u64);

/// Why a time could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeError {
    /// The text is not `minutes:seconds` with optional fractional seconds.
    Malformed,
    /// Seconds must be below sixty.
    SecondsOutOfRange,
    /// More than three decimal places would need rounding, which would change scores.
    TooPrecise,
    /// The time is too large to hold.
    TooLarge,
}

impl fmt::Display for TimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            TimeError::Malformed => "expected a time like 1:05.250",
            TimeError::SecondsOutOfRange => "seconds must be below 60",
            TimeError::TooPrecise => "at most three decimal places are allowed",
            TimeError::TooLarge => "the time is too large",
        })
    }
}

impl core::error::Error for TimeError {}

impl PlayTime {
    /// No time has passed.
    pub const ZERO: PlayTime = PlayTime(0);

    /// A time from milliseconds.
    #[must_use]
    pub const fn from_millis(millis: u64) -> PlayTime {
        PlayTime(millis)
    }

    /// The time in milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        self.0
    }

    /// Reads `minutes:seconds`, with up to three decimal places of seconds.
    ///
    /// # Errors
    ///
    /// Fails on anything else, naming what was wrong.
    pub fn parse(text: &str) -> Result<PlayTime, TimeError> {
        let (minutes, rest) = text.split_once(':').ok_or(TimeError::Malformed)?;
        let (seconds, fraction) = match rest.split_once('.') {
            Some((seconds, fraction)) => (seconds, fraction),
            None => (rest, ""),
        };
        let all_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if minutes.is_empty()
            || seconds.len() != 2
            || !all_digits(minutes)
            || !all_digits(seconds)
            || !all_digits(fraction)
            || (rest.contains('.') && fraction.is_empty())
        {
            return Err(TimeError::Malformed);
        }
        if fraction.len() > 3 {
            return Err(TimeError::TooPrecise);
        }
        let minutes: u64 = minutes.parse().map_err(|_| TimeError::TooLarge)?;
        let seconds: u64 = seconds.parse().map_err(|_| TimeError::Malformed)?;
        if seconds >= 60 {
            return Err(TimeError::SecondsOutOfRange);
        }
        // ".5" means 500 milliseconds, so scale by the places left unwritten.
        let places = u32::try_from(3 - fraction.len()).map_err(|_| TimeError::Malformed)?;
        let written: u64 = if fraction.is_empty() {
            0
        } else {
            fraction.parse().map_err(|_| TimeError::Malformed)?
        };
        let millis = written * 10u64.pow(places);
        minutes
            .checked_mul(60_000)
            .and_then(|total| total.checked_add(seconds * 1000 + millis))
            .map(PlayTime)
            .ok_or(TimeError::TooLarge)
    }
}

/// Writes `minutes:seconds.milliseconds`, always with three decimal places.
impl fmt::Display for PlayTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let total = self.0;
        write!(
            f,
            "{}:{:02}.{:03}",
            total / 60_000,
            total / 1000 % 60,
            total % 1000
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::ToString;
    use proptest::prelude::*;

    #[test]
    fn tenths_and_whole_seconds_are_read() {
        assert_eq!(PlayTime::parse("0:01.5"), Ok(PlayTime::from_millis(1500)));
        assert_eq!(PlayTime::parse("2:03"), Ok(PlayTime::from_millis(123_000)));
        assert_eq!(PlayTime::parse("0:00.007"), Ok(PlayTime::from_millis(7)));
    }

    #[test]
    fn times_are_written_with_three_decimal_places() {
        assert_eq!(PlayTime::from_millis(1500).to_string(), "0:01.500");
        assert_eq!(PlayTime::from_millis(3_723_004).to_string(), "62:03.004");
    }

    #[test]
    fn bad_times_say_why() {
        assert_eq!(PlayTime::parse("1.5"), Err(TimeError::Malformed));
        assert_eq!(PlayTime::parse("0:1.5"), Err(TimeError::Malformed));
        assert_eq!(PlayTime::parse("0:01."), Err(TimeError::Malformed));
        assert_eq!(PlayTime::parse(":01.5"), Err(TimeError::Malformed));
        assert_eq!(PlayTime::parse("0:-1.5"), Err(TimeError::Malformed));
        assert_eq!(PlayTime::parse("0:60.0"), Err(TimeError::SecondsOutOfRange));
        assert_eq!(PlayTime::parse("0:01.2345"), Err(TimeError::TooPrecise));
        assert_eq!(
            PlayTime::parse("99999999999999999999:00"),
            Err(TimeError::TooLarge)
        );
    }

    proptest! {
        #[test]
        fn writing_then_reading_gives_the_same_time(millis in 0..u64::MAX / 2) {
            let time = PlayTime::from_millis(millis);

            prop_assert_eq!(PlayTime::parse(&time.to_string()), Ok(time));
        }

        #[test]
        fn arbitrary_text_never_panics(text in ".*") {
            let _ = PlayTime::parse(&text);
        }
    }
}
