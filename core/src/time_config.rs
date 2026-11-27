//! Poll intervals, retry pauses and timeouts, in milliseconds.

/// Poll interval: API fetch, and clock resync while it is due or failing.
pub const POLL_MS: u64 = 30_000;
/// Poll interval in night mode.
pub const NIGHT_POLL_MS: u64 = 120_000;
/// Pause between Wi-Fi connection attempts, at boot and after a drop.
pub const WIFI_RETRY_MS: u64 = 30_000;
/// Longest a single Wi-Fi attempt, association and DHCP lease, may take.
pub const WIFI_ATTEMPT_MS: u64 = 20_000;
/// HTTP request timeout ("TLS over `WiFi` occasionally stalls").
pub const HTTP_TIMEOUT_MS: u64 = 15_000;
/// Timeout for one SNTP attempt.
pub const SNTP_TIMEOUT_MS: u64 = 5_000;
/// Re-sync the clock this often.
pub const SNTP_RESYNC_MS: u64 = 21_600_000; // 6 h
