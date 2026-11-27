//! Parse real (captured) and derived Wiener Linien responses.

use departure_board_core::api::{
    Direction, Directions, MAX_TOWARDS_BYTES, ParseError, directions, parse_response,
};

const MOCK_TRANSIT_LINE: &str = "U1";
/// Another transit line in `mixed_lines.json`.
const MOCK_OTHER_TRANSIT_LINE: &str = "U3";
/// A transit line in none of the fixtures.
const MOCK_ABSENT_TRANSIT_LINE: &str = "13A";
/// The tram line in `shared_tram_stops.json`.
const MOCK_TRAM_LINE: &str = "D";

/// Captured response (relabeled as U1 Stephansplatz) with both directions.
const MOCK_FIXTURE_BOTH_DIRECTIONS: &str = "both_directions.json";
const MOCK_FIXTURE_ONE_DIRECTION: &str = "one_direction.json";
const MOCK_FIXTURE_EMPTY_MONITORS: &str = "empty_monitors.json";
const MOCK_FIXTURE_EMPTY_DEPARTURES: &str = "empty_departures.json";
/// U3 (with ä and \" escapes) precedes the U1 transit line; the first
/// Oberlaa departure has no countdown, the second is in 9 minutes.
const MOCK_FIXTURE_MIXED_LINES: &str = "mixed_lines.json";
/// Captured response for stop IDs 13 and 51 (trimmed to two departures per
/// line): one monitor per transit line at each stop, sorted by line, so
/// tram D comes last, in monitors 7 and 8.
const MOCK_FIXTURE_SHARED_TRAM_STOPS: &str = "shared_tram_stops.json";

fn fixture(file_name: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/tests/fixtures/{file_name}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// The directions of `transit_line` in `body`.
fn parse(body: &[u8], transit_line: &str) -> Result<Directions, ParseError> {
    parse_response(body).map(|response| directions(&response, transit_line))
}

#[test]
fn live_capture_both_directions() {
    // arrange
    let body = fixture(MOCK_FIXTURE_BOTH_DIRECTIONS);

    // act
    let directions = parse(&body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(
        directions.as_slice(),
        &[
            Direction::new("Leopoldau", Some(2)),
            Direction::new("Oberlaa", Some(2)),
        ]
    );
}

#[test]
fn one_direction() {
    // arrange
    let body = fixture(MOCK_FIXTURE_ONE_DIRECTION);

    // act
    let directions = parse(&body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(
        directions.as_slice(),
        &[Direction::new("Leopoldau", Some(2))]
    );
}

#[test]
fn empty_monitors_are_valid() {
    // arrange
    let body = fixture(MOCK_FIXTURE_EMPTY_MONITORS);

    // act
    let directions = parse(&body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert!(directions.is_empty());
}

#[test]
fn empty_departures_are_valid() {
    // arrange
    let body = fixture(MOCK_FIXTURE_EMPTY_DEPARTURES);

    // act
    let directions = parse(&body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert!(
        directions
            .iter()
            .all(|direction| direction.countdown.is_none())
    );
}

#[test]
fn other_transit_lines_ignored_escapes_and_missing_countdown() {
    // arrange
    let body = fixture(MOCK_FIXTURE_MIXED_LINES);

    // act
    let directions = parse(&body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(
        directions.as_slice(),
        &[
            Direction::new("Leopoldau", Some(2)),
            Direction::new("Oberlaa", Some(9)),
        ]
    );
}

#[test]
fn line_listed_after_other_lines_at_both_stops_is_found() {
    // arrange
    let body = fixture(MOCK_FIXTURE_SHARED_TRAM_STOPS);

    // act
    let directions = parse(&body, MOCK_TRAM_LINE).unwrap();

    // assert
    assert_eq!(
        directions.as_slice(),
        &[
            Direction::new("Nußdorf, Beethovengang", Some(2)),
            Direction::new("Absberggasse", Some(1)),
        ]
    );
}

#[test]
fn missing_departures_and_names_default() {
    // arrange
    let body = br#"{"data":{"monitors":[{"lines":[{"name":"U1","towards":"A"},{"towards":"X"}]},{}]},"message":{}}"#;

    // act
    let directions = parse(body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(directions.as_slice(), &[Direction::new("A", None)]);
}

#[test]
fn departures_without_countdown_or_already_left_are_skipped() {
    // arrange
    let body = br#"{"data":{"monitors":[{"lines":[{"name":"U1","towards":"A","departures":{"departure":[{},{"departureTime":{}},{"departureTime":{"countdown":-1}},{"departureTime":{"countdown":4}},{"departureTime":{"countdown":7}}]}}]}]}}"#;

    // act
    let directions = parse(body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(directions.as_slice(), &[Direction::new("A", Some(4))]);
}

#[test]
fn departures_all_without_countdown_or_already_left_have_none() {
    // arrange
    let body = br#"{"data":{"monitors":[{"lines":[{"name":"U1","towards":"A","departures":{"departure":[{},{"departureTime":{"countdown":-1}}]}}]}]}}"#;

    // act
    let directions = parse(body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(directions.as_slice(), &[Direction::new("A", None)]);
}

#[test]
fn missing_monitors_default_to_none() {
    // arrange
    let body = br#"{"data":{}}"#;

    // act
    let directions = parse(body, MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert!(directions.is_empty());
}

#[test]
fn long_towards_is_truncated() {
    // arrange
    let long_towards = "x".repeat(100);
    let body = format!(
        r#"{{"data":{{"monitors":[{{"lines":[{{"name":"U1","towards":"{long_towards}"}}]}}]}}}}"#
    );

    // act
    let directions = parse(body.as_bytes(), MOCK_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(directions[0].towards.len(), MAX_TOWARDS_BYTES);
}

#[test]
fn malformed_bodies_are_errors() {
    for body in [
        &b""[..],
        b"{",
        b"<html>502</html>",
        b"{\"data\":[]}",
        b"{\"nodata\":1}",
    ] {
        // act
        let error = parse(body, MOCK_TRANSIT_LINE).unwrap_err();

        // assert
        assert!(!error.0.is_empty(), "{:?}", std::str::from_utf8(body));
    }
}

#[test]
fn configured_transit_line_selects_what_is_shown() {
    // arrange
    let body = fixture(MOCK_FIXTURE_MIXED_LINES);

    // act
    let directions = parse(&body, MOCK_OTHER_TRANSIT_LINE).unwrap();

    // assert
    assert_eq!(
        directions.as_slice(),
        &[Direction::new("Grätzl \"Nord\"", Some(2))]
    );
}

#[test]
fn absent_transit_line_shows_nothing() {
    // arrange
    let body = fixture(MOCK_FIXTURE_MIXED_LINES);

    // act
    let directions = parse(&body, MOCK_ABSENT_TRANSIT_LINE).unwrap();

    // assert
    assert!(directions.is_empty());
}
