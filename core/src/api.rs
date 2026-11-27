//! Wiener Linien Realtime Open Gov Data API: parses the JSON response and
//! extracts the data our application needs.
//!
//! Example response (U1 Stephansplatz):
//! <https://www.wienerlinien.at/ogd_realtime/monitor?stopId=4111&stopId=4118>
//!
//! API documentation:
//! <https://www.wienerlinien.at/ogd_realtime/doku/ogd/wienerlinien-echtzeitdaten-dokumentation.pdf>

// No networking here: callers pass in the response body.

use core::fmt::{self, Write};

use heapless::{String, Vec};
use serde::Deserialize;
use serde::de::{Deserializer, SeqAccess, Visitor};

use crate::config::MAX_STOP_IDS;
use crate::text::truncated;

/// Longest transit line name that can match, in bytes (longer API names are
/// truncated).
pub const MAX_TRANSIT_LINE_NAME_BYTES: usize = 8;
/// Directions shown on the board.
pub const MAX_DIRECTIONS: usize = 2;
/// Longest destination name kept, in bytes (longer names are truncated).
pub const MAX_TOWARDS_BYTES: usize = 40;
/// Scratch space serde-json-core decodes an escaped JSON string into. Every
/// string in the response goes through it, skipped fields included, and one
/// that decodes to more bytes fails the whole parse. Responses captured on
/// 2026-11-24 had no escapes at all (umlauts arrive as raw UTF-8) and no
/// string over 34 bytes, so this leaves room for an escaped destination name.
const UNESCAPE_BUFFER_BYTES: usize = 128;
/// Monitors the API returns per stop ID: one per transit line serving it.
/// The most seen live was 4 (RBL 13: lines 1, 2, 71 and D).
const MAX_MONITORS_PER_STOP_ID: usize = 8;
/// Monitors read from a response. More fail the parse, rather than silently
/// dropping the configured transit line.
const MAX_MONITORS: usize = MAX_STOP_IDS * MAX_MONITORS_PER_STOP_ID;
/// Transit lines per monitor. The API documentation allows 1 to n; live
/// responses always have 1.
const MAX_TRANSIT_LINES_PER_MONITOR: usize = 4;
/// Longest parse error kept for the serial log, in bytes.
pub const MAX_PARSE_ERROR_BYTES: usize = 48;

/// The next departure in one direction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Direction {
    pub towards: String<MAX_TOWARDS_BYTES>,
    /// Minutes until the next departure; `None` if no departure has a
    /// countdown or all have already left.
    pub countdown: Option<u32>,
}

impl Direction {
    #[must_use]
    pub fn new(towards: &str, countdown: Option<u32>) -> Self {
        Self {
            towards: truncated(towards),
            countdown,
        }
    }
}

pub type Directions = Vec<Direction, MAX_DIRECTIONS>;

/// Response could not be parsed; carries the decoder's message for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String<MAX_PARSE_ERROR_BYTES>);

/// Decode a monitor response body. Read it with [`directions`].
///
/// # Errors
///
/// [`ParseError`] if `body` is not JSON of the expected shape, or has more
/// monitors or transit lines than fit.
pub fn parse_response(body: &[u8]) -> Result<Response, ParseError> {
    let mut scratch = [0u8; UNESCAPE_BUFFER_BYTES];
    let (response, _) = serde_json_core::from_slice_escaped::<Response>(body, &mut scratch)
        .map_err(|error| {
            let mut message = String::new();
            let _ = write!(message, "{error}"); // empty if longer than the buffer
            if message.is_empty() {
                let _ = message.push_str("unexpected JSON shape");
            }
            ParseError(message)
        })?;
    Ok(response)
}

/// Up to [`MAX_DIRECTIONS`] directions of `transit_line`, in the order they
/// first appear. A direction listed under several stop IDs keeps its soonest
/// departure. Empty when the line isn't running (e.g. at night).
#[must_use]
pub fn directions(response: &Response, transit_line: &str) -> Directions {
    let mut directions = Directions::new();
    let matching_lines = response
        .data
        .monitors
        .iter()
        .flat_map(|monitor| &monitor.lines)
        .filter(|api_line| api_line.name.0 == transit_line);
    for api_line in matching_lines {
        let countdown = api_line.departures.departure.0;
        if let Some(direction) = directions
            .iter_mut()
            .find(|direction| direction.towards == api_line.towards.0)
        {
            direction.countdown = direction.countdown.into_iter().chain(countdown).min();
        } else {
            // directions beyond MAX_DIRECTIONS are dropped
            let _ = directions.push(Direction {
                towards: api_line.towards.0.clone(),
                countdown,
            });
        }
    }
    directions
}

// ---- wire format -----------------------------------------------------------

/// A decoded monitor response, holding only the parts we read.
#[derive(Deserialize)]
pub struct Response {
    data: Data,
}

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    monitors: Vec<Monitor, MAX_MONITORS>,
}

#[derive(Deserialize)]
struct Monitor {
    #[serde(default)]
    lines: Vec<TransitLine, MAX_TRANSIT_LINES_PER_MONITOR>,
}

/// One entry of the API's `lines` array: a transit line (bus, tram, U-Bahn:
/// `13A`, `D`, `U1`).
#[derive(Deserialize)]
struct TransitLine {
    #[serde(default)]
    name: Text<MAX_TRANSIT_LINE_NAME_BYTES>,
    #[serde(default)]
    towards: Text<MAX_TOWARDS_BYTES>,
    #[serde(default)]
    departures: Departures,
}

#[derive(Deserialize, Default)]
struct Departures {
    /// The API lists departures soonest first. That isn't documented, but it
    /// held for every line in 573 departures captured on 2026-11-24.
    #[serde(default)]
    departure: NextCountdown,
}

#[derive(Deserialize)]
struct Departure {
    #[serde(rename = "departureTime", default)]
    departure_time: DepartureTime,
}

#[derive(Deserialize, Default)]
struct DepartureTime {
    /// Minutes until departure. Already follows the realtime `timeReal`, not
    /// `timePlanned` (`both_directions.json` at 15:50: countdown 9 for
    /// `timeReal` 15:59:27, `timePlanned` 16:00).
    /// Missing on some departures (`mixed_lines.json`: the first Oberlaa
    /// departure has only `timePlanned` and `timeReal`).
    #[serde(default)]
    countdown: Option<i32>,
}

/// The API's `departure` array read as the countdown of its first departure
/// that has one and hasn't left yet (negative countdown), so the rest of a
/// long array takes no storage.
///
/// serde builds a value through a visitor: `deserialize` tells the JSON
/// decoder to expect an array, and the decoder then calls the visitor's
/// `visit_seq` to read the array's elements one by one. `expecting` names
/// what was expected, for the error when the JSON holds something else.
#[derive(Default)]
struct NextCountdown(Option<u32>);

impl<'de> Deserialize<'de> for NextCountdown {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NextCountdownVisitor;
        impl<'de> Visitor<'de> for NextCountdownVisitor {
            type Value = NextCountdown;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an array")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut next_countdown = None;
                // the decoder must read the whole array, so keep reading
                // after the next countdown is found
                while let Some(departure) = seq.next_element::<Departure>()? {
                    next_countdown = next_countdown.or_else(|| {
                        departure
                            .departure_time
                            .countdown
                            .and_then(|countdown| u32::try_from(countdown).ok())
                    });
                }
                Ok(NextCountdown(next_countdown))
            }
        }
        deserializer.deserialize_seq(NextCountdownVisitor)
    }
}

/// JSON string truncated to `N` bytes (on a char boundary).
#[derive(Default)]
struct Text<const N: usize>(String<N>);

impl<'de, const N: usize> Deserialize<'de> for Text<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextVisitor<const N: usize>;
        impl<const N: usize> Visitor<'_> for TextVisitor<N> {
            type Value = Text<N>;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a string")
            }
            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
                Ok(Text(truncated(value)))
            }
        }
        deserializer.deserialize_str(TextVisitor)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use serde::de::IntoDeserializer;
    use serde::de::value::{Error, U32Deserializer};

    use super::*;

    const MOCK_TRANSIT_LINE: &str = "U1";
    const MOCK_OTHER_TRANSIT_LINE: &str = "U3";
    const MOCK_TOWARDS: &str = "Leopoldau";
    const MOCK_OTHER_TOWARDS: &str = "Oberlaa";
    const MOCK_THIRD_TOWARDS: &str = "Heiligenstadt";
    /// `monitors` is an object instead of an array.
    const MOCK_MONITORS_NOT_AN_ARRAY: &[u8] = br#"{"data":{"monitors":{}}}"#;
    /// A transit line `name` is a number instead of a string.
    const MOCK_NAME_NOT_A_STRING: &[u8] = br#"{"data":{"monitors":[{"lines":[{"name":5}]}]}}"#;
    /// Monitors that fit: 2 stop IDs with 8 transit lines each.
    const MOCK_MOST_MONITORS: usize = 16;

    /// A JSON-like integer, for the visitors to reject.
    fn mock_integer() -> U32Deserializer<Error> {
        5u32.into_deserializer()
    }

    /// A `lines` entry whose next departure is in `countdown` minutes, or
    /// with no upcoming departures for `None`.
    fn mock_line(name: &str, towards: &str, countdown: Option<u32>) -> TransitLine {
        TransitLine {
            name: Text(truncated(name)),
            towards: Text(truncated(towards)),
            departures: Departures {
                departure: NextCountdown(countdown),
            },
        }
    }

    /// A response with one monitor per entry of `lines`, each holding that line.
    fn mock_response(lines: impl IntoIterator<Item = TransitLine>) -> Response {
        let monitors = lines
            .into_iter()
            .map(|api_line| Monitor {
                lines: Vec::from_iter([api_line]),
            })
            .collect();
        Response {
            data: Data { monitors },
        }
    }

    /// `"monitors":[{}, ...]` with `count` empty monitors.
    fn mock_body_with_monitors(count: usize) -> std::string::String {
        let monitors = std::vec!["{}"; count].join(",");
        std::format!(r#"{{"data":{{"monitors":[{monitors}]}}}}"#)
    }

    // ---- directions ---------------------------------------------------------

    #[test]
    fn only_the_configured_transit_line_is_read() {
        // arrange
        let response = mock_response([
            mock_line(MOCK_OTHER_TRANSIT_LINE, MOCK_OTHER_TOWARDS, Some(1)),
            mock_line(MOCK_TRANSIT_LINE, MOCK_TOWARDS, Some(5)),
        ]);

        // act
        let directions = directions(&response, MOCK_TRANSIT_LINE);

        // assert
        assert_eq!(directions, [Direction::new(MOCK_TOWARDS, Some(5))]);
    }

    #[test]
    fn same_direction_under_two_stop_ids_keeps_the_soonest_departure() {
        // arrange
        let cases = [
            ((Some(4), Some(1)), Some(1)),
            ((Some(1), Some(4)), Some(1)),
            ((None, Some(3)), Some(3)),
            ((Some(3), None), Some(3)),
            ((None, None), None),
        ];

        for ((first_countdown, second_countdown), expected_countdown) in cases {
            let response = mock_response([
                mock_line(MOCK_TRANSIT_LINE, MOCK_TOWARDS, first_countdown),
                mock_line(MOCK_TRANSIT_LINE, MOCK_TOWARDS, second_countdown),
            ]);

            // act
            let directions = directions(&response, MOCK_TRANSIT_LINE);

            // assert
            assert_eq!(
                directions,
                [Direction::new(MOCK_TOWARDS, expected_countdown)],
                "{first_countdown:?}, {second_countdown:?}"
            );
        }
    }

    #[test]
    fn directions_beyond_the_first_two_are_dropped() {
        // arrange
        let response = mock_response([
            mock_line(MOCK_TRANSIT_LINE, MOCK_TOWARDS, Some(1)),
            mock_line(MOCK_TRANSIT_LINE, MOCK_OTHER_TOWARDS, Some(2)),
            mock_line(MOCK_TRANSIT_LINE, MOCK_THIRD_TOWARDS, Some(3)),
        ]);

        // act
        let directions = directions(&response, MOCK_TRANSIT_LINE);

        // assert
        assert_eq!(
            directions,
            [
                Direction::new(MOCK_TOWARDS, Some(1)),
                Direction::new(MOCK_OTHER_TOWARDS, Some(2)),
            ]
        );
    }

    // ---- parse_response -----------------------------------------------------

    #[test]
    fn monitors_up_to_the_limit_are_read() {
        // arrange
        let body = mock_body_with_monitors(MOCK_MOST_MONITORS);

        // act
        let response = parse_response(body.as_bytes()).unwrap();

        // assert
        assert_eq!(response.data.monitors.len(), MOCK_MOST_MONITORS);
    }

    #[test]
    fn more_monitors_than_the_limit_are_an_error() {
        // arrange
        let body = mock_body_with_monitors(MOCK_MOST_MONITORS + 1);

        // act
        let error = parse_response(body.as_bytes()).err().unwrap();

        // assert
        assert_eq!(error.0.as_str(), "invalid length 17, expected a sequence");
    }

    #[test]
    fn wrong_json_types_are_errors() {
        for body in [MOCK_MONITORS_NOT_AN_ARRAY, MOCK_NAME_NOT_A_STRING] {
            // act
            let error = parse_response(body).err().unwrap();

            // assert
            assert!(!error.0.is_empty(), "{:?}", core::str::from_utf8(body));
        }
    }

    #[test]
    fn text_visitor_describes_what_it_expects() {
        // act
        let error = Text::<8>::deserialize(mock_integer()).err().unwrap();

        // assert
        assert!(error.to_string().contains("expected a string"), "{error}");
    }

    #[test]
    fn next_countdown_visitor_describes_what_it_expects() {
        // act
        let error = NextCountdown::deserialize(mock_integer()).err().unwrap();

        // assert
        assert!(error.to_string().contains("expected an array"), "{error}");
    }
}
