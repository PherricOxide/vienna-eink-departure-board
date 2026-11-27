//! Live Wiener Linien API: fetches the departures a `config.toml` asks for,
//! through the same config, HTTPS and parsing code the device runs, and
//! draws the screen the device would show after that fetch to
//! `target/live_api.png`. Wi-Fi is taken as connected and NTP as synced to
//! this computer's clock.
//!
//! Ignored by default: every run is a real request, and polling too often
//! can get this IP throttled. Run it by hand from the repo root:
//!
//! `cargo test -p departure-board-core --test live_api -- --ignored --nocapture`
//!
//! - `CONFIG_TOML=<path>`: another config file, e.g. for a different stop
//!   (default: the repo root's `config.toml`).
//! - `SAVE_FIXTURE=<path>`: also save the response body there, e.g.
//!   `core/tests/fixtures/<name>.json`, overwriting any file there.
//!
//! Relative paths are from the repo root.

mod common;

use std::ffi::OsString;
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use departure_board_core::config_file::ConfigFile;
use departure_board_core::framebuffer::Framebuffer;
use departure_board_core::https::{self, HttpsBuffers};
use departure_board_core::monitor::Monitor;
use departure_board_core::poll::PollOutcome;
use departure_board_core::render::render;
use departure_board_core::time::{SyncedClock, UnixSeconds};
use departure_board_core::time_config::HTTP_TIMEOUT_MS;
use embedded_io_adapters::tokio_1::FromTokio;
use log::LevelFilter;
use tokio::net::TcpStream;
use tokio::time::timeout;

use common::write_png;

const CONFIG_TOML_VARIABLE: &str = "CONFIG_TOML";
const SAVE_FIXTURE_VARIABLE: &str = "SAVE_FIXTURE";
const DEFAULT_CONFIG_FILE: &str = "config.toml";
/// Under the workspace's `target/`, which git ignores.
const SCREENSHOT_FILE: &str = "target/live_api.png";
/// Monotonic time of the clock sync and the poll: the device's first poll
/// right after its first sync.
const POLL_MS: u64 = 0;

/// `relative_or_absolute`, relative to the repo root.
fn repo_path(relative_or_absolute: impl AsRef<Path>) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(relative_or_absolute)
}

fn host_utc() -> UnixSeconds {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    UnixSeconds::try_from(since_epoch.as_secs()).unwrap()
}

#[tokio::test]
#[ignore = "calls the real Wiener Linien API; run by hand, see the file comment"]
async fn live_api_screenshot() {
    // arrange
    env_logger::builder()
        .is_test(true)
        .filter_level(LevelFilter::Info)
        .init();
    let config_file_path = repo_path(
        std::env::var_os(CONFIG_TOML_VARIABLE)
            .unwrap_or_else(|| OsString::from(DEFAULT_CONFIG_FILE)),
    );
    let text = std::fs::read_to_string(&config_file_path).unwrap_or_else(|error| {
        panic!(
            "{}: {error}; cp config.example.toml config.toml and edit it, or set {CONFIG_TOML_VARIABLE}",
            config_file_path.display()
        )
    });
    let file = ConfigFile::parse(&text)
        .unwrap_or_else(|error| panic!("{}: {error}", config_file_path.display()));
    let config = file
        .config()
        .unwrap_or_else(|error| panic!("{}: {error}", config_file_path.display()));
    // NTP, mocked: synced to this computer's clock
    let mut clock = SyncedClock::new();
    assert!(clock.sync(host_utc(), POLL_MS), "implausible host clock");
    let mut buffers = HttpsBuffers::new();
    let tls_seed = RandomState::new().hash_one(());

    // act
    let api_url = config.api_url;
    let fetched = timeout(Duration::from_millis(HTTP_TIMEOUT_MS), async {
        let socket = TcpStream::connect((api_url.host, api_url.port))
            .await
            .unwrap_or_else(|error| panic!("connect to {}: {error}", api_url.host));
        https::get(FromTokio::new(socket), &mut buffers, &config, tls_seed).await
    })
    .await
    .expect("the fetch timed out");
    let body = fetched.unwrap_or_else(|error| panic!("fetch failed: {error:?}"));
    if let Some(fixture_path) = std::env::var_os(SAVE_FIXTURE_VARIABLE) {
        let fixture_path = repo_path(fixture_path);
        std::fs::write(&fixture_path, body)
            .unwrap_or_else(|error| panic!("{}: {error}", fixture_path.display()));
        println!("saved the response body to {}", fixture_path.display());
    }
    let outcome = PollOutcome::from_fetch(Ok(body), config.transit_line);
    println!("{outcome:?}");
    let parse_failed = outcome == PollOutcome::ParseFailed;
    let data = Monitor::new(config.title)
        .on_poll(outcome, true, POLL_MS, clock.now(POLL_MS))
        .expect("the first poll draws");
    let mut framebuffer = Framebuffer::new();
    let Ok(()) = render(&data, &mut framebuffer);
    let screenshot_path = repo_path(SCREENSHOT_FILE);
    write_png(&framebuffer, &screenshot_path);
    println!(
        "screenshot: {}",
        screenshot_path.canonicalize().unwrap().display()
    );

    // assert
    assert!(
        !parse_failed,
        "the response did not parse, see the log above"
    );
}
