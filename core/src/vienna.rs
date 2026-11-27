//! Vienna local time, from the IANA tz database entry `Europe/Vienna`.
//! The Wiener Linien API only covers Vienna, so the zone is fixed rather than
//! configurable.

use core::fmt::Write;

use chrono::{DateTime, Timelike};
use chrono_tz::Europe::Vienna;
use heapless::String;

use crate::time::UnixSeconds;

/// Bytes in an `HH:MM` clock.
pub const HHMM_BYTES: usize = 5;

/// Vienna wall-clock `HH:MM` at `utc`, as the Arduino `strftime("%H:%M")`.
/// Empty for a time chrono cannot represent (beyond ±262,000 years).
#[must_use]
pub fn hhmm(utc: UnixSeconds) -> String<HHMM_BYTES> {
    let mut text = String::new();
    if let Some(moment) = DateTime::from_timestamp(utc, 0) {
        let local = moment.with_timezone(&Vienna);
        // HHMM_BYTES always fit "HH:MM"
        let _ = write!(text, "{:02}:{:02}", local.hour(), local.minute());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-01-15 08:05:59 UTC, which is 09:05 CET (UTC+1).
    const MOCK_WINTER_UTC: UnixSeconds = 1_768_464_359;
    /// 2026-07-15 12:30:00 UTC, which is 14:30 CEST (UTC+2).
    const MOCK_SUMMER_UTC: UnixSeconds = 1_784_118_600;

    #[test]
    fn winter_is_utc_plus_one_with_zero_padding() {
        // act
        let clock = hhmm(MOCK_WINTER_UTC);

        // assert
        assert_eq!(clock.as_str(), "09:05");
    }

    #[test]
    fn summer_is_utc_plus_two() {
        // act
        let clock = hhmm(MOCK_SUMMER_UTC);

        // assert
        assert_eq!(clock.as_str(), "14:30");
    }

    #[test]
    fn unrepresentable_time_is_empty() {
        // act
        let clock = hhmm(UnixSeconds::MAX);

        // assert
        assert_eq!(clock.as_str(), "");
    }
}
