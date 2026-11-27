//! Time units and the SNTP-anchored wall clock. Vienna local time
//! lives in [`crate::vienna`].

/// Seconds since 1970-01-01T00:00:00Z.
pub type UnixSeconds = i64;

pub const MS_PER_SECOND: u64 = 1_000;
pub const MS_PER_MINUTE: u64 = 60_000;
pub const SECS_PER_MINUTE: i64 = 60;
/// Anything earlier is not a real clock (e.g. unsynced RTC starting at 1970).
pub const MIN_PLAUSIBLE_UNIX: UnixSeconds = 1_704_067_200; // 2024-01-01T00:00:00Z

/// Wall clock anchored to one SNTP sync and advanced by a monotonic
/// millisecond counter (embassy `Instant` on the device).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyncedClock {
    anchor: Option<(UnixSeconds, u64)>,
}

impl SyncedClock {
    #[must_use]
    pub const fn new() -> Self {
        Self { anchor: None }
    }

    /// Record a sync. Implausible times (before 2024) are rejected so a bogus
    /// reply can't poison the clock. Returns whether the sync was accepted.
    pub fn sync(&mut self, utc: UnixSeconds, now_ms: u64) -> bool {
        if utc < MIN_PLAUSIBLE_UNIX {
            return false;
        }
        self.anchor = Some((utc, now_ms));
        true
    }

    /// Whether to (re)sync now: never synced, or the last sync is older
    /// than `resync_ms` (the crystal drifts).
    #[must_use]
    pub fn needs_sync(&self, now_ms: u64, resync_ms: u64) -> bool {
        self.anchor
            .is_none_or(|(_, synced_at_ms)| now_ms.saturating_sub(synced_at_ms) >= resync_ms)
    }

    /// Current UTC time, or `None` before the first successful sync.
    #[must_use]
    pub fn now(&self, now_ms: u64) -> Option<UnixSeconds> {
        self.anchor.map(|(synced_utc, synced_at_ms)| {
            let elapsed_s = now_ms.saturating_sub(synced_at_ms) / MS_PER_SECOND;
            synced_utc.saturating_add(i64::try_from(elapsed_s).unwrap_or(i64::MAX))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-21 14:00 UTC.
    const MOCK_SYNCED_UTC: UnixSeconds = 1_795_269_600;
    /// Monotonic counter reading at the sync.
    const MOCK_SYNCED_AT_MS: u64 = 10_000;
    const MOCK_RESYNC_MS: u64 = 1_000;

    fn mock_synced_clock() -> SyncedClock {
        let mut clock = SyncedClock::new();
        assert!(clock.sync(MOCK_SYNCED_UTC, MOCK_SYNCED_AT_MS));
        clock
    }

    // ---- SyncedClock ------------------------------------------------------------

    #[test]
    fn clock_without_sync_has_no_time() {
        // arrange
        let clock = SyncedClock::new();

        // act
        let now = clock.now(5_000);

        // assert
        assert_eq!(now, None);
    }

    #[test]
    fn default_clock_is_unsynced() {
        // act
        let clock = SyncedClock::default();

        // assert
        assert_eq!(clock, SyncedClock::new());
    }

    #[test]
    fn implausible_syncs_are_rejected() {
        // arrange
        let mut clock = SyncedClock::new();

        // act
        let epoch_accepted = clock.sync(0, 1_000);
        let before_cutoff_accepted = clock.sync(MIN_PLAUSIBLE_UNIX - 1, 1_000);

        // assert
        assert!(!epoch_accepted, "1970 must be rejected");
        assert!(!before_cutoff_accepted);
        assert_eq!(clock.now(5_000), None, "rejected syncs leave it unsynced");
    }

    #[test]
    fn cutoff_sync_is_accepted() {
        // arrange
        let mut clock = SyncedClock::new();

        // act
        let accepted = clock.sync(MIN_PLAUSIBLE_UNIX, 1_000);

        // assert
        assert!(accepted, "cutoff itself is valid");
    }

    #[test]
    fn synced_clock_advances_by_whole_seconds() {
        // arrange
        let clock = mock_synced_clock();

        // act
        let at_sync = clock.now(MOCK_SYNCED_AT_MS);
        let almost_61_seconds_later = clock.now(MOCK_SYNCED_AT_MS + 60_999);

        // assert
        assert_eq!(at_sync, Some(MOCK_SYNCED_UTC));
        assert_eq!(almost_61_seconds_later, Some(MOCK_SYNCED_UTC + 60));
    }

    #[test]
    fn synced_clock_never_goes_backwards() {
        // arrange
        let clock = mock_synced_clock();

        // act
        let before_sync = clock.now(0);

        // assert
        assert_eq!(before_sync, Some(MOCK_SYNCED_UTC));
    }

    #[test]
    fn unsynced_clock_needs_sync() {
        // arrange
        let clock = SyncedClock::new();

        // act
        let needs_sync = clock.needs_sync(0, MOCK_RESYNC_MS);

        // assert
        assert!(needs_sync);
    }

    #[test]
    fn synced_clock_needs_sync_once_the_resync_interval_passed() {
        // arrange
        let clock = mock_synced_clock();
        let cases = [
            (MOCK_SYNCED_AT_MS + MOCK_RESYNC_MS - 1, false),
            (MOCK_SYNCED_AT_MS + MOCK_RESYNC_MS, true),
            // monotonic counter behind the anchor: no resync
            (0, false),
        ];

        for (now_ms, expected_needs_sync) in cases {
            // act
            let needs_sync = clock.needs_sync(now_ms, MOCK_RESYNC_MS);

            // assert
            assert_eq!(needs_sync, expected_needs_sync, "{now_ms}");
        }
    }
}
