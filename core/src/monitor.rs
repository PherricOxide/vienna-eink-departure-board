//! Poll-result state machine: caching, ageing, error headers and night mode.
//! Turns each poll into the [`DisplayReadyData`] to draw, or `None` when the
//! panel already shows exactly that, to spare the e-paper needless refreshes.

// Decides which screen, not its wording: text belongs in display_ready_data.rs.

use heapless::Vec;

use crate::api::{Directions, MAX_DIRECTIONS};
use crate::display_ready_data::{DirectionRow, DisplayReadyData, ErrorCode, Header, NextDeparture};
use crate::poll::PollOutcome;
use crate::time::{MS_PER_MINUTE, UnixSeconds};
use crate::time_config::{NIGHT_POLL_MS, POLL_MS};

/// The last fetch that had departures.
#[derive(Clone, Debug)]
struct Cache {
    directions: Directions,
    /// Monotonic ms of the fetch.
    fetched_at_ms: u64,
}

impl Cache {
    /// Rows aged by the whole minutes elapsed since the fetch, at monotonic
    /// `now_ms` and wall clock `now`. A departure that has left is dropped,
    /// not replaced by a later one: their times drift too far from the
    /// realtime data the longer the cache is used.
    fn rows_at(&self, now_ms: u64, now: UnixSeconds) -> Vec<DirectionRow, MAX_DIRECTIONS> {
        let age_minutes = u32::try_from(now_ms.saturating_sub(self.fetched_at_ms) / MS_PER_MINUTE)
            .unwrap_or(u32::MAX);
        self.directions
            .iter()
            .map(|direction| DirectionRow {
                towards: direction.towards.clone(),
                next_departure: direction
                    .countdown
                    .and_then(|countdown| countdown.checked_sub(age_minutes))
                    .map(|minutes| NextDeparture::new(minutes, now)),
            })
            .collect()
    }
}

#[derive(Clone, Debug)]
pub struct Monitor<'a> {
    /// Shown on the top left while nothing is wrong.
    header_title: &'a str,
    cache: Option<Cache>,
    /// The last valid response had no departures.
    night: bool,
    /// What the panel shows now.
    shown: Option<DisplayReadyData<'a>>,
}

impl<'a> Monitor<'a> {
    #[must_use]
    pub const fn new(header_title: &'a str) -> Self {
        Self {
            header_title,
            cache: None,
            night: false,
            shown: None,
        }
    }

    /// Feed one poll, made at monotonic `now_ms` and wall clock `now_utc`
    /// (`None` = never synced); `time_synced` is whether the clock is
    /// synced and not overdue for a resync. Returns what to draw, or `None`
    /// to leave the panel as it is.
    pub fn on_poll(
        &mut self,
        outcome: PollOutcome,
        time_synced: bool,
        now_ms: u64,
        now_utc: Option<UnixSeconds>,
    ) -> Option<DisplayReadyData<'a>> {
        let error = match outcome {
            PollOutcome::Data(directions) => {
                self.store(directions, now_ms);
                (!time_synced || now_utc.is_none()).then_some(ErrorCode::NoTimeSync)
            }
            PollOutcome::NoWifi => Some(ErrorCode::NoWifi),
            PollOutcome::FetchFailed => Some(ErrorCode::NoApiFetch),
            PollOutcome::ParseFailed => Some(ErrorCode::NoApiParse),
        };
        let data = self.display_ready_data(error, now_ms, now_utc);
        if self.shown.as_ref() == Some(&data) {
            return None;
        }
        self.shown = Some(data.clone());
        Some(data)
    }

    /// How long to wait before the next poll.
    #[must_use]
    pub const fn poll_interval_ms(&self) -> u64 {
        if self.night { NIGHT_POLL_MS } else { POLL_MS }
    }

    /// Keep the fetched departures. Without any, the transit line is off
    /// for the night and the cache is dropped.
    fn store(&mut self, directions: Directions, now_ms: u64) {
        self.night = directions
            .iter()
            .all(|direction| direction.countdown.is_none());
        self.cache = (!self.night).then_some(Cache {
            directions,
            fetched_at_ms: now_ms,
        });
    }

    /// Departures left in the cache under `error` or the header title;
    /// with none left, the error alone, or night mode if nothing is wrong.
    fn display_ready_data(
        &self,
        error: Option<ErrorCode>,
        now_ms: u64,
        now_utc: Option<UnixSeconds>,
    ) -> DisplayReadyData<'a> {
        let title: &'a str = error.map_or(self.header_title, |code| code.header_text());
        if let (Some(cache), Some(now)) = (&self.cache, now_utc) {
            let rows = cache.rows_at(now_ms, now);
            if rows.iter().any(|row| row.next_departure.is_some()) {
                return DisplayReadyData::UpcomingArrivals {
                    header: Header::new(title, now),
                    rows,
                };
            }
        }
        // fresh data always has a departure left, so no error means night
        if error.is_some() {
            DisplayReadyData::header_only(title)
        } else {
            DisplayReadyData::night_mode(self.header_title)
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::String;
    use std::vec::Vec;

    use super::*;
    use crate::api::Direction;
    use crate::time::SECS_PER_MINUTE;

    const MOCK_HEADER_TITLE: &str = "U1 Stephansplatz";
    /// 2026-11-21 14:50 UTC = 15:50 Vienna (CET).
    const MOCK_NOW: UnixSeconds = 1_795_272_600;
    const MOCK_NOW_CLOCK: &str = "15:50";
    const MOCK_TOWARDS: &str = "Leopoldau";
    const MOCK_OTHER_TOWARDS: &str = "Oberlaa";
    const MOCK_COUNTDOWN: Option<u32> = Some(3);
    const MOCK_OTHER_COUNTDOWN: Option<u32> = Some(8);

    /// A successful fetch with one direction departing in `countdown` minutes.
    fn mock_data(countdown: Option<u32>) -> PollOutcome {
        let mut directions = Directions::new();
        directions
            .push(Direction::new(MOCK_TOWARDS, countdown))
            .unwrap();
        PollOutcome::Data(directions)
    }

    /// A successful fetch with two directions.
    fn mock_both_directions(countdown: Option<u32>, other_countdown: Option<u32>) -> PollOutcome {
        let mut directions = Directions::new();
        directions
            .push(Direction::new(MOCK_TOWARDS, countdown))
            .unwrap();
        directions
            .push(Direction::new(MOCK_OTHER_TOWARDS, other_countdown))
            .unwrap();
        PollOutcome::Data(directions)
    }

    /// A valid response without a single direction.
    fn mock_empty() -> PollOutcome {
        PollOutcome::Data(Directions::new())
    }

    /// `outcome` polled `minutes` after [`MOCK_NOW`] with a synced clock.
    fn poll_at(
        monitor: &mut Monitor<'static>,
        outcome: PollOutcome,
        minutes: u64,
    ) -> Option<DisplayReadyData<'static>> {
        let now_utc = MOCK_NOW + i64::try_from(minutes).unwrap() * SECS_PER_MINUTE;
        monitor.on_poll(outcome, true, minutes * MS_PER_MINUTE, Some(now_utc))
    }

    /// A monitor that showed `mock_data(MOCK_COUNTDOWN)` at minute 0.
    fn mock_monitor_with_cache() -> Monitor<'static> {
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        poll_at(&mut monitor, mock_data(MOCK_COUNTDOWN), 0).unwrap();
        monitor
    }

    /// A monitor that showed departures at minute 0, then night mode at minute 1.
    fn mock_monitor_at_night() -> Monitor<'static> {
        let mut monitor = mock_monitor_with_cache();
        assert_eq!(
            poll_at(&mut monitor, mock_empty(), 1),
            Some(DisplayReadyData::night_mode(MOCK_HEADER_TITLE))
        );
        monitor
    }

    /// The header and rows of upcoming arrivals; panics on anything else.
    fn upcoming_arrivals(data: Option<DisplayReadyData>) -> (Header, Vec<DirectionRow>) {
        match data {
            Some(DisplayReadyData::UpcomingArrivals { header, rows }) => (header, rows.to_vec()),
            other => panic!("expected upcoming arrivals, got {other:?}"),
        }
    }

    /// Minutes and wall-clock time of each row's next departure.
    fn next_departures(data: Option<DisplayReadyData>) -> Vec<Option<(u32, String)>> {
        let (_, rows) = upcoming_arrivals(data);
        rows.iter()
            .map(|row| {
                row.next_departure
                    .as_ref()
                    .map(|departure| (departure.minutes, departure.departs_at.as_str().into()))
            })
            .collect()
    }

    fn error_header(error: ErrorCode) -> DisplayReadyData<'static> {
        DisplayReadyData::header_only(error.header_text())
    }

    // ---- fresh data ---------------------------------------------------------------

    #[test]
    fn fresh_data_shows_upcoming_arrivals() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, mock_data(MOCK_COUNTDOWN), 0);

        // assert
        let (header, rows) = upcoming_arrivals(data.clone());
        assert_eq!(
            (header.title, header.clock.as_str()),
            (MOCK_HEADER_TITLE, MOCK_NOW_CLOCK)
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].towards.as_str(), MOCK_TOWARDS);
        assert_eq!(next_departures(data), [Some((3, "15:53".into()))]);
    }

    #[test]
    fn departure_leaving_now_is_shown() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, mock_data(Some(0)), 0);

        // assert
        assert_eq!(next_departures(data), [Some((0, "15:50".into()))]);
    }

    #[test]
    fn direction_without_departures_shows_only_its_destination() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, mock_both_directions(None, Some(4)), 0);

        // assert
        let (_, rows) = upcoming_arrivals(data.clone());
        assert_eq!(rows[0].towards.as_str(), MOCK_TOWARDS);
        assert_eq!(next_departures(data), [None, Some((4, "15:54".into()))]);
    }

    #[test]
    fn departures_after_midnight_wrap_the_wall_clock() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        // 15:50 + 9 h 30 min
        let countdown = 9 * 60 + 30;

        // act
        let data = poll_at(&mut monitor, mock_data(Some(countdown)), 0);

        // assert
        assert_eq!(next_departures(data), [Some((570, "01:20".into()))]);
    }

    // ---- errors -------------------------------------------------------------------

    #[test]
    fn each_failure_shows_its_error_over_the_cache() {
        // arrange
        let cases = [
            (PollOutcome::NoWifi, ErrorCode::NoWifi),
            (PollOutcome::FetchFailed, ErrorCode::NoApiFetch),
            (PollOutcome::ParseFailed, ErrorCode::NoApiParse),
        ];

        for (outcome, error) in cases {
            let mut monitor = mock_monitor_with_cache();

            // act
            let data = poll_at(&mut monitor, outcome, 1);

            // assert
            let (header, _) = upcoming_arrivals(data.clone());
            assert_eq!(
                (header.title, header.clock.as_str()),
                (error.header_text(), "15:51")
            );
            assert_eq!(next_departures(data), [Some((2, "15:53".into()))]);
        }
    }

    #[test]
    fn error_within_a_minute_shows_the_cache_unaged() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        monitor.on_poll(
            mock_data(MOCK_COUNTDOWN),
            true,
            10 * MS_PER_MINUTE,
            Some(MOCK_NOW),
        );

        // act
        let data = monitor.on_poll(
            PollOutcome::FetchFailed,
            true,
            11 * MS_PER_MINUTE - 1,
            Some(MOCK_NOW + 1),
        );

        // assert
        assert_eq!(next_departures(data), [Some((3, "15:53".into()))]);
    }

    #[test]
    fn cached_departure_is_shown_until_it_leaves() {
        // arrange
        let mut monitor = mock_monitor_with_cache();

        // act
        let leaving_now = poll_at(&mut monitor, PollOutcome::FetchFailed, 3);
        let left = poll_at(&mut monitor, PollOutcome::FetchFailed, 4);

        // assert
        assert_eq!(next_departures(leaving_now), [Some((0, "15:53".into()))]);
        assert_eq!(left, Some(error_header(ErrorCode::NoApiFetch)));
    }

    #[test]
    fn left_direction_keeps_its_destination_while_the_other_has_a_departure() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        poll_at(
            &mut monitor,
            mock_both_directions(MOCK_COUNTDOWN, MOCK_OTHER_COUNTDOWN),
            0,
        );

        // act
        let data = poll_at(&mut monitor, PollOutcome::NoWifi, 5);

        // assert
        assert_eq!(next_departures(data), [None, Some((3, "15:58".into()))]);
    }

    #[test]
    fn error_without_cache_shows_only_the_error_header() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, PollOutcome::FetchFailed, 0);

        // assert
        assert_eq!(data, Some(error_header(ErrorCode::NoApiFetch)));
    }

    #[test]
    fn failed_resync_shows_its_error_over_fresh_data() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = monitor.on_poll(mock_data(MOCK_COUNTDOWN), false, 0, Some(MOCK_NOW));

        // assert
        let (header, _) = upcoming_arrivals(data.clone());
        assert_eq!(
            (header.title, header.clock.as_str()),
            (ErrorCode::NoTimeSync.header_text(), MOCK_NOW_CLOCK)
        );
        assert_eq!(next_departures(data), [Some((3, "15:53".into()))]);
    }

    #[test]
    fn api_errors_take_priority_over_a_failed_resync() {
        // arrange
        let mut monitor = mock_monitor_with_cache();

        // act
        let data = monitor.on_poll(
            PollOutcome::ParseFailed,
            false,
            MS_PER_MINUTE,
            Some(MOCK_NOW),
        );

        // assert
        let (header, _) = upcoming_arrivals(data);
        assert_eq!(header.title, ErrorCode::NoApiParse.header_text());
    }

    #[test]
    fn unknown_clock_shows_only_the_time_sync_error() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = monitor.on_poll(mock_data(MOCK_COUNTDOWN), true, 0, None);

        // assert
        assert_eq!(data, Some(error_header(ErrorCode::NoTimeSync)));
    }

    #[test]
    fn recovery_restores_the_header_title() {
        // arrange
        let mut monitor = mock_monitor_with_cache();
        poll_at(&mut monitor, PollOutcome::NoWifi, 1);

        // act
        let data = poll_at(&mut monitor, mock_data(MOCK_COUNTDOWN), 2);

        // assert
        let (header, _) = upcoming_arrivals(data);
        assert_eq!(header.title, MOCK_HEADER_TITLE);
    }

    // ---- redraws ------------------------------------------------------------------

    #[test]
    fn repeated_error_header_is_drawn_once() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        poll_at(&mut monitor, PollOutcome::NoWifi, 0).unwrap();

        // act
        let data = [
            poll_at(&mut monitor, PollOutcome::NoWifi, 1),
            poll_at(&mut monitor, PollOutcome::NoWifi, 2),
        ];

        // assert
        assert_eq!(data, [None, None]);
    }

    #[test]
    fn a_different_error_is_drawn() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        poll_at(&mut monitor, PollOutcome::NoWifi, 0).unwrap();

        // act
        let data = poll_at(&mut monitor, PollOutcome::FetchFailed, 1);

        // assert
        assert_eq!(data, Some(error_header(ErrorCode::NoApiFetch)));
    }

    #[test]
    fn unchanged_board_is_not_redrawn() {
        // arrange
        let mut monitor = mock_monitor_with_cache();

        // act
        // same minute, same departure
        let data = monitor.on_poll(mock_data(MOCK_COUNTDOWN), true, 1, Some(MOCK_NOW));

        // assert
        assert_eq!(data, None);
    }

    // ---- night mode -----------------------------------------------------------------

    #[test]
    fn empty_response_enters_night_mode() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, mock_empty(), 0);

        // assert
        assert_eq!(data, Some(DisplayReadyData::night_mode(MOCK_HEADER_TITLE)));
    }

    #[test]
    fn directions_without_departures_enter_night_mode() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);

        // act
        let data = poll_at(&mut monitor, mock_both_directions(None, None), 0);

        // assert
        assert_eq!(data, Some(DisplayReadyData::night_mode(MOCK_HEADER_TITLE)));
    }

    #[test]
    fn night_mode_is_not_redrawn() {
        // arrange
        let mut monitor = mock_monitor_at_night();

        // act
        let data = [
            poll_at(&mut monitor, mock_empty(), 3),
            poll_at(&mut monitor, mock_empty(), 5),
        ];

        // assert
        assert_eq!(data, [None, None]);
    }

    #[test]
    fn error_at_night_shows_only_the_error_header_once() {
        // arrange
        let mut monitor = mock_monitor_at_night();

        // act
        let first_data = poll_at(&mut monitor, PollOutcome::NoWifi, 3);
        let second_data = poll_at(&mut monitor, PollOutcome::NoWifi, 5);

        // assert
        // the departures cached before night mode are gone
        assert_eq!(first_data, Some(error_header(ErrorCode::NoWifi)));
        assert_eq!(second_data, None);
    }

    #[test]
    fn recovery_at_night_redraws_night_mode() {
        // arrange
        let mut monitor = mock_monitor_at_night();
        poll_at(&mut monitor, PollOutcome::FetchFailed, 3);

        // act
        let data = poll_at(&mut monitor, mock_empty(), 5);

        // assert
        assert_eq!(data, Some(DisplayReadyData::night_mode(MOCK_HEADER_TITLE)));
    }

    #[test]
    fn data_wakes_up_from_night_mode() {
        // arrange
        let mut monitor = mock_monitor_at_night();

        // act
        let data = poll_at(&mut monitor, mock_data(Some(7)), 3);

        // assert
        let (header, _) = upcoming_arrivals(data.clone());
        assert_eq!(header.title, MOCK_HEADER_TITLE);
        assert_eq!(next_departures(data), [Some((7, "16:00".into()))]);
    }

    #[test]
    fn night_mode_polls_less_often() {
        // arrange
        let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
        let at_boot = monitor.poll_interval_ms();
        poll_at(&mut monitor, mock_empty(), 0);
        let at_night = monitor.poll_interval_ms();
        poll_at(&mut monitor, PollOutcome::NoWifi, 2);
        let at_night_with_error = monitor.poll_interval_ms();

        // act
        poll_at(&mut monitor, mock_data(MOCK_COUNTDOWN), 4);
        let awake = monitor.poll_interval_ms();

        // assert
        assert_eq!(
            [at_boot, at_night, at_night_with_error, awake],
            [30_000, 120_000, 120_000, 30_000]
        );
    }
}
