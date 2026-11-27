//! Everything the panel shows, fully decided: texts, clocks and which
//! departure to show. [`render`](crate::render::render) only lays it out.

// All on-screen wording and formatting lives here. Callers pass plain data.

use core::fmt::Write;

use heapless::{String, Vec};

use crate::api::{MAX_DIRECTIONS, MAX_TOWARDS_BYTES};
use crate::text::truncated;
use crate::time::{MS_PER_SECOND, SECS_PER_MINUTE, UnixSeconds};
use crate::time_config::WIFI_RETRY_MS;
use crate::vienna::{self, HHMM_BYTES};

/// Longest message title / detail kept, in bytes.
pub const MAX_MESSAGE_TITLE_BYTES: usize = 40;
pub const MAX_MESSAGE_DETAIL_BYTES: usize = 48;
/// Header clock when there is no departure to compare it to.
const DASHED_CLOCK: &str = "--:--";
/// Night mode's only line below the header.
pub const NIGHT_MODE_TEXT: &str = "No upcoming departures";

/// Shown instead of the header title while something is wrong. When several
/// apply, the earliest variant wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    NoWifi,
    NoApiFetch,
    NoApiParse,
    NoTimeSync,
}

impl ErrorCode {
    #[must_use]
    pub const fn header_text(self) -> &'static str {
        match self {
            ErrorCode::NoWifi => "Err: no Wi-Fi",
            ErrorCode::NoApiFetch => "Err: no API fetch",
            ErrorCode::NoApiParse => "Err: no API parse",
            ErrorCode::NoTimeSync => "Err: no time sync",
        }
    }
}

/// The configured title or an error on the top left, the clock on the top right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header<'a> {
    pub title: &'a str,
    /// `HH:MM` in Vienna, or [`DASHED_CLOCK`].
    pub clock: String<HHMM_BYTES>,
}

impl<'a> Header<'a> {
    /// `title` beside the Vienna time at `now`.
    #[must_use]
    pub fn new(title: &'a str, now: UnixSeconds) -> Self {
        Self {
            title,
            clock: vienna::hhmm(now),
        }
    }

    /// `title` beside [`DASHED_CLOCK`].
    #[must_use]
    pub fn dashed(title: &'a str) -> Self {
        Self {
            title,
            clock: truncated(DASHED_CLOCK),
        }
    }
}

/// The next vehicle in one direction that hasn't left yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextDeparture {
    pub minutes: u32,
    /// Vienna wall-clock `HH:MM` of the departure.
    pub departs_at: String<HHMM_BYTES>,
}

impl NextDeparture {
    /// Departure `minutes` after `now`.
    #[must_use]
    pub fn new(minutes: u32, now: UnixSeconds) -> Self {
        Self {
            minutes,
            departs_at: vienna::hhmm(now + i64::from(minutes) * SECS_PER_MINUTE),
        }
    }
}

/// One direction's destination and its next departure, if it hasn't left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectionRow {
    pub towards: String<MAX_TOWARDS_BYTES>,
    pub next_departure: Option<NextDeparture>,
}

/// What the panel should show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DisplayReadyData<'a> {
    /// The departure board: one row per direction.
    UpcomingArrivals {
        header: Header<'a>,
        rows: Vec<DirectionRow, MAX_DIRECTIONS>,
    },
    /// [`NIGHT_MODE_TEXT`] while the transit line is off for the night.
    NightMode { header: Header<'a> },
    /// Nothing below the header: an error and no departure left to show.
    HeaderOnly { header: Header<'a> },
    /// Status message: a bold title and a detail text, each word-wrapped.
    Message {
        title: String<MAX_MESSAGE_TITLE_BYTES>,
        detail: String<MAX_MESSAGE_DETAIL_BYTES>,
    },
}

impl<'a> DisplayReadyData<'a> {
    /// Night mode under `header_title`, with [`DASHED_CLOCK`] as the clock.
    #[must_use]
    pub fn night_mode(header_title: &'a str) -> Self {
        DisplayReadyData::NightMode {
            header: Header::dashed(header_title),
        }
    }

    /// Only the header: `header_title` beside [`DASHED_CLOCK`].
    #[must_use]
    pub fn header_only(header_title: &'a str) -> Self {
        DisplayReadyData::HeaderOnly {
            header: Header::dashed(header_title),
        }
    }

    #[must_use]
    pub fn message(title: &str, detail: &str) -> Self {
        DisplayReadyData::Message {
            title: truncated(title),
            detail: truncated(detail),
        }
    }

    /// Before attempt `attempt` (from 1) to join Wi-Fi network `ssid`.
    #[must_use]
    pub fn wifi_connecting(attempt: u32, ssid: &str) -> Self {
        attempt_message(attempt, " to", ssid)
    }

    /// Wi-Fi attempt `attempt` failed; the next follows after [`WIFI_RETRY_MS`].
    #[must_use]
    pub fn wifi_failed(attempt: u32) -> Self {
        let mut retrying: String<MAX_MESSAGE_DETAIL_BYTES> = String::new();
        let _ = write!(
            retrying,
            "Retrying in {} seconds",
            WIFI_RETRY_MS / MS_PER_SECOND
        );
        attempt_message(attempt, " failed.", &retrying)
    }
}

fn attempt_message<'a>(attempt: u32, tail: &str, detail: &str) -> DisplayReadyData<'a> {
    let mut title: String<MAX_MESSAGE_TITLE_BYTES> = String::new();
    let _ = write!(title, "Connection attempt {attempt}{tail}"); // u32 always fits
    DisplayReadyData::message(&title, detail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::title_fits;

    const MOCK_HEADER_TITLE: &str = "U1 Stephansplatz";
    const MOCK_ALL_ERRORS: [ErrorCode; 4] = [
        ErrorCode::NoWifi,
        ErrorCode::NoApiFetch,
        ErrorCode::NoApiParse,
        ErrorCode::NoTimeSync,
    ];

    #[test]
    fn error_texts_match_the_requirements_and_fit_the_header() {
        // act
        let texts = MOCK_ALL_ERRORS.map(ErrorCode::header_text);

        // assert
        assert_eq!(
            texts,
            [
                "Err: no Wi-Fi",
                "Err: no API fetch",
                "Err: no API parse",
                "Err: no time sync",
            ]
        );
        assert!(texts.iter().all(|text| title_fits(text)), "{texts:?}");
    }

    #[test]
    fn night_mode_shows_the_title_and_a_dashed_clock() {
        // act
        let data = DisplayReadyData::night_mode(MOCK_HEADER_TITLE);

        // assert
        let DisplayReadyData::NightMode { header } = data else {
            panic!("expected night mode, got {data:?}")
        };
        assert_eq!(
            (header.title, header.clock.as_str()),
            (MOCK_HEADER_TITLE, "--:--")
        );
    }

    #[test]
    fn header_only_shows_the_title_and_a_dashed_clock() {
        // act
        let data = DisplayReadyData::header_only(MOCK_HEADER_TITLE);

        // assert
        let DisplayReadyData::HeaderOnly { header } = data else {
            panic!("expected header only, got {data:?}")
        };
        assert_eq!(
            (header.title, header.clock.as_str()),
            (MOCK_HEADER_TITLE, "--:--")
        );
    }

    #[test]
    fn message_clips_long_text() {
        // arrange
        let long_title = "t".repeat(50);
        let long_detail = "d".repeat(60);

        // act
        let data = DisplayReadyData::message(&long_title, &long_detail);

        // assert
        let DisplayReadyData::Message { title, detail } = data else {
            panic!("expected message, got {data:?}")
        };
        assert_eq!(
            (title.len(), detail.len()),
            (MAX_MESSAGE_TITLE_BYTES, MAX_MESSAGE_DETAIL_BYTES)
        );
    }

    #[test]
    fn boot_messages_match_the_requirements() {
        // act
        let messages = [
            DisplayReadyData::wifi_connecting(1, "home"),
            DisplayReadyData::wifi_failed(12),
            DisplayReadyData::wifi_failed(u32::MAX),
        ];

        // assert
        assert_eq!(
            messages,
            [
                DisplayReadyData::message("Connection attempt 1 to", "home"),
                DisplayReadyData::message(
                    "Connection attempt 12 failed.",
                    "Retrying in 30 seconds"
                ),
                DisplayReadyData::message(
                    "Connection attempt 4294967295 failed.",
                    "Retrying in 30 seconds",
                ),
            ]
        );
    }
}
