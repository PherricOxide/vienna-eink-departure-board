//! What one poll produced, for [`Monitor`](crate::monitor::Monitor):
//! departures, or which step failed.

// No I/O or state here: the hand-off from networking to the state machine.

use log::{info, warn};

use crate::api::{self, Directions};
use crate::https::HttpsError;

/// What one poll produced.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PollOutcome {
    /// HTTP 200 and parsable; may be empty.
    Data(Directions),
    /// No Wi-Fi connection, so neither the clock nor the API was tried.
    NoWifi,
    /// DNS, TCP, TLS, timeout or non-200 failure.
    FetchFailed,
    /// Body could not be parsed.
    ParseFailed,
}

impl PollOutcome {
    /// What a fetch means for the monitor: the directions of `transit_line`,
    /// or which step failed.
    #[must_use]
    pub fn from_fetch(fetched: Result<&[u8], HttpsError>, transit_line: &str) -> Self {
        match fetched {
            Ok(body) => match api::parse_response(body) {
                Ok(response) => {
                    let directions = api::directions(&response, transit_line);
                    info!("parsed {} directions", directions.len());
                    Self::Data(directions)
                }
                Err(error) => {
                    warn!("JSON error: {}", error.0);
                    Self::ParseFailed
                }
            },
            Err(error) => {
                warn!("HTTP error: {error:?}");
                Self::FetchFailed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Direction;

    const MOCK_TRANSIT_LINE: &str = "U1";
    /// A monitor response with one U1 direction.
    const MOCK_DEPARTURES_BODY: &[u8] = br#"{"data":{"monitors":[{"lines":[{"name":"U1","towards":"Oberlaa","departures":{"departure":[{"departureTime":{"countdown":3}}]}}]}]}}"#;

    #[test]
    fn parsed_body_gives_the_transit_line_directions() {
        // act
        let outcome = PollOutcome::from_fetch(Ok(MOCK_DEPARTURES_BODY), MOCK_TRANSIT_LINE);

        // assert
        assert_eq!(
            outcome,
            PollOutcome::Data([Direction::new("Oberlaa", Some(3))].into_iter().collect())
        );
    }

    #[test]
    fn unparsable_body_and_failed_fetch_are_told_apart() {
        // act
        let unparsable = PollOutcome::from_fetch(Ok(b"<html>"), MOCK_TRANSIT_LINE);
        let failed = PollOutcome::from_fetch(Err(HttpsError::Timeout), MOCK_TRANSIT_LINE);

        // assert
        assert_eq!(unparsable, PollOutcome::ParseFailed);
        assert_eq!(failed, PollOutcome::FetchFailed);
    }
}
