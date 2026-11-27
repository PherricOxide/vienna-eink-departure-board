//! Screenshot tests: drives `Monitor` + `render` like the firmware does,
//! through each scenario below, and requires every resulting drawing to match
//! its reviewed PNG in `screenshots/` pixel for pixel (actual panel size).
//!
//! After an intended change, regenerate the folder and review the PNGs:
//!
//! `UPDATE_SCREENSHOTS=1 cargo test -p departure-board-core --test screenshots`

mod common;

use std::collections::BTreeSet;
use std::fs::File;
use std::path::{Path, PathBuf};

use departure_board_core::api;
use departure_board_core::display_ready_data::DisplayReadyData;
use departure_board_core::framebuffer::{Framebuffer, HEIGHT_PIXELS, WIDTH_PIXELS};
use departure_board_core::monitor::Monitor;
use departure_board_core::poll::PollOutcome;
use departure_board_core::render::render;
use departure_board_core::time::{MS_PER_MINUTE, SECS_PER_MINUTE, UnixSeconds};

use common::write_png;

/// Darker than this reads back as black.
const MID_GRAY: u8 = 128;
/// 2026-11-21 14:50 UTC = 15:50 Vienna (CET).
const MOCK_NOW: UnixSeconds = 1_795_272_600;
/// 2026-07-01 21:59 UTC = 23:59 Vienna (CEST): departures cross midnight.
const MOCK_SUMMER_LATE: UnixSeconds = 1_782_943_140;
const MOCK_HEADER_TITLE: &str = "U1 Stephansplatz";
const MOCK_TRANSIT_LINE: &str = "U1";
const MOCK_SSID: &str = "home-network";
const MOCK_FIXTURE_BOTH_DIRECTIONS: &str = "both_directions.json";
const MOCK_FIXTURE_ONE_DIRECTION: &str = "one_direction.json";
const MOCK_FIXTURE_MIXED_LINES: &str = "mixed_lines.json";
const MOCK_FIXTURE_EMPTY_DEPARTURES: &str = "empty_departures.json";
const MOCK_FIXTURE_EMPTY_MONITORS: &str = "empty_monitors.json";
/// A response cut off mid-way.
const MOCK_TRUNCATED_BODY: &[u8] = b"{\"data\":";

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../screenshots")
}

fn fetched(fixture_name: &str) -> PollOutcome {
    let file_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(fixture_name);
    let body = std::fs::read(&file_path)
        .unwrap_or_else(|error| panic!("{}: {error}", file_path.display()));
    let response = api::parse_response(&body).expect("fixture parses");
    PollOutcome::Data(api::directions(&response, MOCK_TRANSIT_LINE))
}

/// `outcome` polled `minutes` after `start` with a synced clock.
fn poll_at(
    monitor: &mut Monitor<'static>,
    outcome: PollOutcome,
    start: UnixSeconds,
    minutes: u64,
) -> DisplayReadyData<'static> {
    let now_utc = start + i64::try_from(minutes).unwrap() * SECS_PER_MINUTE;
    monitor
        .on_poll(outcome, true, minutes * MS_PER_MINUTE, Some(now_utc))
        .expect("a scenario's last poll changes the screen")
}

/// A monitor that showed both directions at [`MOCK_NOW`].
fn monitor_with_cache() -> Monitor<'static> {
    let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
    poll_at(
        &mut monitor,
        fetched(MOCK_FIXTURE_BOTH_DIRECTIONS),
        MOCK_NOW,
        0,
    );
    monitor
}

/// Every screenshot: file name and what it shows.
fn scenarios() -> Vec<(&'static str, DisplayReadyData<'static>)> {
    // boot: Wi-Fi attempts, retried every 30 s until one works
    let mut shots = vec![
        (
            "01_wifi_connecting",
            DisplayReadyData::wifi_connecting(1, MOCK_SSID),
        ),
        ("01b_wifi_failed", DisplayReadyData::wifi_failed(1)),
    ];

    // the first fetch failed: nothing to show below the error
    let data = poll_at(
        &mut Monitor::new(MOCK_HEADER_TITLE),
        PollOutcome::FetchFailed,
        MOCK_NOW,
        0,
    );
    shots.push(("02_api_fetch_error_no_cache", data));

    // live data (captured API response), fresh
    shots.push((
        "03_board_live",
        poll_at(
            &mut Monitor::new(MOCK_HEADER_TITLE),
            fetched(MOCK_FIXTURE_BOTH_DIRECTIONS),
            MOCK_NOW,
            0,
        ),
    ));

    // fetch failed 1 minute later: the cache counts down under the error
    let data = poll_at(
        &mut monitor_with_cache(),
        PollOutcome::FetchFailed,
        MOCK_NOW,
        1,
    );
    shots.push(("04_api_fetch_error_aged_1min", data));

    let data = poll_at(
        &mut Monitor::new(MOCK_HEADER_TITLE),
        fetched(MOCK_FIXTURE_ONE_DIRECTION),
        MOCK_NOW,
        0,
    );
    shots.push(("05_board_one_direction", data));

    // other lines + escaped strings + missing countdown in the payload
    let data = poll_at(
        &mut Monitor::new(MOCK_HEADER_TITLE),
        fetched(MOCK_FIXTURE_MIXED_LINES),
        MOCK_NOW,
        0,
    );
    shots.push(("06_board_mixed_payload", data));

    // the first time sync failed: departure times need a wall clock
    let data = Monitor::new(MOCK_HEADER_TITLE)
        .on_poll(fetched(MOCK_FIXTURE_BOTH_DIRECTIONS), false, 0, None)
        .unwrap();
    shots.push(("07_time_sync_error_no_clock", data));

    // a valid response without departures: night mode
    let data = poll_at(
        &mut monitor_with_cache(),
        fetched(MOCK_FIXTURE_EMPTY_DEPARTURES),
        MOCK_NOW,
        1,
    );
    shots.push(("08_night", data));

    // an unparsable body: the cache counts down under the error
    assert!(api::parse_response(MOCK_TRUNCATED_BODY).is_err());
    let data = poll_at(
        &mut monitor_with_cache(),
        PollOutcome::ParseFailed,
        MOCK_NOW,
        1,
    );
    shots.push(("09_api_parse_error_cached", data));

    // summer time, and departures after midnight show 00:xx
    let data = poll_at(
        &mut Monitor::new(MOCK_HEADER_TITLE),
        fetched(MOCK_FIXTURE_BOTH_DIRECTIONS),
        MOCK_SUMMER_LATE,
        0,
    );
    shots.push(("10_board_summer_after_midnight", data));

    // the longest realistic attempt message wraps and stays on the panel
    shots.push((
        "11_wifi_failed_long_count",
        DisplayReadyData::wifi_failed(99_999),
    ));

    // Wi-Fi lost: Leopoldau's cached departure left, Oberlaa's hasn't
    let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
    poll_at(&mut monitor, fetched(MOCK_FIXTURE_MIXED_LINES), MOCK_NOW, 0);
    let data = poll_at(&mut monitor, PollOutcome::NoWifi, MOCK_NOW, 3);
    shots.push(("12_wifi_error_one_direction_left", data));

    // Wi-Fi lost at night: only the error, drawn once
    let mut monitor = Monitor::new(MOCK_HEADER_TITLE);
    poll_at(
        &mut monitor,
        fetched(MOCK_FIXTURE_EMPTY_MONITORS),
        MOCK_NOW,
        0,
    );
    let data = poll_at(&mut monitor, PollOutcome::NoWifi, MOCK_NOW, 2);
    shots.push(("13_night_wifi_error", data));

    // a resync failed: fresh departures under the error, clock still runs
    let data = Monitor::new(MOCK_HEADER_TITLE)
        .on_poll(
            fetched(MOCK_FIXTURE_BOTH_DIRECTIONS),
            false,
            0,
            Some(MOCK_NOW),
        )
        .unwrap();
    shots.push(("14_time_sync_error_fresh_data", data));
    shots
}

/// Black pixels of a reviewed screenshot, row by row.
fn read_png(file_path: &Path) -> Vec<bool> {
    let file = File::open(file_path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; run with UPDATE_SCREENSHOTS=1 to create it",
            file_path.display()
        )
    });
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!(
        (info.width, info.height),
        (WIDTH_PIXELS, HEIGHT_PIXELS),
        "{}: size",
        file_path.display()
    );
    buf[..info.buffer_size()]
        .iter()
        .map(|&gray| gray < MID_GRAY)
        .collect()
}

fn pngs_in(folder_path: &Path) -> BTreeSet<String> {
    std::fs::read_dir(folder_path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file_path| {
            file_path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
        })
        .map(|file_path| {
            file_path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

#[test]
fn screens_match_screenshots() {
    // arrange
    let folder_path = folder();
    let update = std::env::var_os("UPDATE_SCREENSHOTS").is_some();
    if update {
        std::fs::create_dir_all(&folder_path).unwrap();
        for file_name in pngs_in(&folder_path) {
            std::fs::remove_file(folder_path.join(file_name)).unwrap();
        }
    }
    let shots = scenarios();

    // act
    let rendered: Vec<(&str, Framebuffer)> = shots
        .iter()
        .map(|(name, data)| {
            let mut framebuffer = Framebuffer::new();
            render(data, &mut framebuffer).unwrap();
            (*name, framebuffer)
        })
        .collect();
    if update {
        for (name, framebuffer) in &rendered {
            write_png(framebuffer, &folder_path.join(format!("{name}.png")));
        }
    }

    // assert
    let failures: Vec<String> = rendered
        .iter()
        .filter_map(|(name, framebuffer)| {
            let want = read_png(&folder_path.join(format!("{name}.png")));
            let diff: Vec<(u32, u32)> = (0..HEIGHT_PIXELS)
                .flat_map(|y| (0..WIDTH_PIXELS).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    framebuffer.is_black(x, y) != want[(y * WIDTH_PIXELS + x) as usize]
                })
                .collect();
            let first = diff.first()?;
            Some(format!(
                "{name}: {} pixels differ, first at {first:?}",
                diff.len()
            ))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{}\nif intended, rerun with UPDATE_SCREENSHOTS=1 and review the PNGs",
        failures.join("\n")
    );
    // a screenshot with no scenario is a leftover nobody checks
    let expected: BTreeSet<String> = shots
        .iter()
        .map(|(name, ..)| format!("{name}.png"))
        .collect();
    assert_eq!(
        pngs_in(&folder_path),
        expected,
        "screenshots/ must hold exactly one PNG per scenario"
    );
}
