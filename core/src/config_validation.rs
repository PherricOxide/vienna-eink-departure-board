//! Checks site settings, so a bad `config.toml` value fails the firmware
//! build with a message instead of misbehaving on the board.

use core::fmt;

use crate::api::MAX_TRANSIT_LINE_NAME_BYTES;
use crate::config::{ApiUrl, Config, MAX_API_URL_BYTES, MAX_STOP_IDS, Wifi};
use crate::http::HTTPS_DEFAULT_PORT;
use crate::render;

/// Longest SSID 802.11 allows (and the Wi-Fi driver accepts), in bytes.
pub const MAX_WIFI_SSID_BYTES: usize = 32;
/// Shortest WPA2 passphrase, in bytes. The firmware always joins with
/// WPA2-Personal, so shorter passwords (including none) can never connect.
pub const MIN_WIFI_PASSWORD_BYTES: usize = 8;
/// Longest password the Wi-Fi driver accepts, in bytes.
pub const MAX_WIFI_PASSWORD_BYTES: usize = 64;
/// The only scheme the firmware speaks.
const HTTPS_SCHEME_PREFIX: &str = "https://";
/// Longest host name in dotted text: 255 bytes on the wire minus the first
/// length byte and the root label, <https://www.rfc-editor.org/rfc/rfc1035#section-2.3.4>
const MAX_HOST_NAME_BYTES: usize = 253;

impl Wifi<'_> {
    /// Check that the driver will take both values.
    ///
    /// # Errors
    ///
    /// [`ConfigError::WifiSsid`] or [`ConfigError::WifiPassword`].
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(1..=MAX_WIFI_SSID_BYTES).contains(&self.ssid.len()) {
            return Err(ConfigError::WifiSsid);
        }
        if !(MIN_WIFI_PASSWORD_BYTES..=MAX_WIFI_PASSWORD_BYTES).contains(&self.password.len()) {
            return Err(ConfigError::WifiPassword);
        }
        Ok(())
    }
}

/// Which setting is wrong, named by its `config.toml` key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigError {
    /// Empty or longer than [`MAX_WIFI_SSID_BYTES`].
    WifiSsid,
    /// Shorter than [`MIN_WIFI_PASSWORD_BYTES`] or longer than
    /// [`MAX_WIFI_PASSWORD_BYTES`].
    WifiPassword,
    /// Too wide to fit left of the clock.
    Title,
    /// Empty or longer than [`MAX_TRANSIT_LINE_NAME_BYTES`].
    TransitLine,
    /// None, or more than [`MAX_STOP_IDS`].
    StopIds,
    /// Longer than [`MAX_API_URL_BYTES`].
    ApiUrlTooLong,
    ApiUrl(&'static str),
    NtpServer,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::WifiSsid => write!(
                formatter,
                "wifi.ssid must be 1 to {MAX_WIFI_SSID_BYTES} bytes"
            ),
            Self::WifiPassword => write!(
                formatter,
                "wifi.password must be {MIN_WIFI_PASSWORD_BYTES} to {MAX_WIFI_PASSWORD_BYTES} bytes (WPA2)"
            ),
            Self::Title => formatter.write_str("stop.title is too wide to fit beside the clock"),
            Self::TransitLine => write!(
                formatter,
                "stop.line must be 1 to {MAX_TRANSIT_LINE_NAME_BYTES} bytes"
            ),
            Self::StopIds => write!(
                formatter,
                "stop.stopId must list 1 to {MAX_STOP_IDS} stop IDs"
            ),
            Self::ApiUrlTooLong => write!(
                formatter,
                "api.url must be at most {MAX_API_URL_BYTES} bytes"
            ),
            Self::ApiUrl(why) => write!(formatter, "api.url {why}"),
            Self::NtpServer => formatter.write_str("ntp.server must be a host name"),
        }
    }
}

impl Config<'_> {
    /// Check every field except `api_url`, which [`ApiUrl::parse`] checks.
    ///
    /// # Errors
    ///
    /// The first [`ConfigError`] found.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !render::title_fits(self.title) {
            return Err(ConfigError::Title);
        }
        if self.transit_line.is_empty() || self.transit_line.len() > MAX_TRANSIT_LINE_NAME_BYTES {
            return Err(ConfigError::TransitLine);
        }
        if !(1..=MAX_STOP_IDS).contains(&self.stop_ids.len()) {
            return Err(ConfigError::StopIds);
        }
        if !is_host(self.ntp_server) {
            return Err(ConfigError::NtpServer);
        }
        Ok(())
    }
}

impl<'a> ApiUrl<'a> {
    /// Split `https://host[:port][/path[?query]]`.
    ///
    /// # Errors
    ///
    /// [`ConfigError::ApiUrlTooLong`], or [`ConfigError::ApiUrl`] naming
    /// what is wrong.
    pub fn parse(url: &'a str) -> Result<Self, ConfigError> {
        if url.len() > MAX_API_URL_BYTES {
            return Err(ConfigError::ApiUrlTooLong);
        }
        let rest = url
            .strip_prefix(HTTPS_SCHEME_PREFIX)
            .ok_or(ConfigError::ApiUrl("must start with https://"))?;
        let (authority, path) = rest
            .find('/')
            .map_or((rest, "/"), |path_start| rest.split_at(path_start));
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (
                host,
                port.parse()
                    .ok()
                    .filter(|&port_number| port_number != 0)
                    .ok_or(ConfigError::ApiUrl("has an invalid port"))?,
            ),
            None => (authority, HTTPS_DEFAULT_PORT),
        };
        if !is_host(host) {
            return Err(ConfigError::ApiUrl("has an invalid host name"));
        }
        // '#' starts a fragment, which is not sent to the server:
        // https://www.rfc-editor.org/rfc/rfc3986#section-3.5
        if path
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte == b' ' || byte == b'#')
        {
            return Err(ConfigError::ApiUrl(
                "path must not contain spaces, control characters or '#'",
            ));
        }
        Ok(Self { host, port, path })
    }
}

/// DNS name or IPv4 literal: letters, digits, `-` and `.`, at most 253 bytes.
fn is_host(name: &str) -> bool {
    (1..=MAX_HOST_NAME_BYTES).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.')
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::ToString;

    use super::*;

    const MOCK_API_URL: &str = "https://www.wienerlinien.at/ogd_realtime/monitor";
    /// U1 at Stephansplatz: stop ID 4111 → Leopoldau, 4118 → Oberlaa.
    const MOCK_CONFIG: Config<'static> = Config {
        title: "U1 Stephansplatz",
        transit_line: "U1",
        stop_ids: &[4111, 4118],
        api_url: ApiUrl {
            host: "www.wienerlinien.at",
            port: HTTPS_DEFAULT_PORT,
            path: "/ogd_realtime/monitor",
        },
        ntp_server: "pool.ntp.org",
    };
    const MOCK_SSID: &str = "home";
    const MOCK_PASSWORD: &str = "password";
    const MOCK_API_URL_WITH_PORT: &str = "https://example.org:8443";
    const MOCK_API_URL_WITH_IP_AND_QUERY: &str = "https://10.0.0.2/m?x=1";
    const MOCK_IP_ADDRESS: &str = "192.168.0.1";
    /// Fits [`MAX_TRANSIT_LINE_NAME`] exactly.
    const MOCK_LONGEST_TRANSIT_LINE: &str = "12345678";
    const MOCK_TOO_LONG_TRANSIT_LINE: &str = "123456789";
    const MOCK_TOO_WIDE_TITLE: &str = "Hauptbahnhof Österreich Wien";
    /// Highest stop ID a `u32` can hold.
    const MOCK_HIGHEST_STOP_ID: u32 = u32::MAX;

    /// [`MOCK_CONFIG`] with one field changed, validated.
    fn validate_mock_with(edit: impl FnOnce(&mut Config<'static>)) -> Result<(), ConfigError> {
        let mut config = MOCK_CONFIG;
        edit(&mut config);
        config.validate()
    }

    fn validate_wifi(ssid: &str, password: &str) -> Result<(), ConfigError> {
        Wifi { ssid, password }.validate()
    }

    // ---- valid config -------------------------------------------------------

    #[test]
    fn valid_config_is_ok() {
        // act
        let result = MOCK_CONFIG.validate();

        // assert
        assert_eq!(result, Ok(()));
    }

    // ---- api.url --------------------------------------------------------------

    #[test]
    fn url_is_split_into_host_port_and_path() {
        // arrange
        let cases = [
            (MOCK_API_URL, MOCK_CONFIG.api_url),
            (
                MOCK_API_URL_WITH_PORT,
                ApiUrl {
                    host: "example.org",
                    port: 8443,
                    path: "/",
                },
            ),
            (
                MOCK_API_URL_WITH_IP_AND_QUERY,
                ApiUrl {
                    host: "10.0.0.2",
                    port: HTTPS_DEFAULT_PORT,
                    path: "/m?x=1",
                },
            ),
        ];

        for (url, expected_api_url) in cases {
            // act
            let api_url = ApiUrl::parse(url);

            // assert
            assert_eq!(api_url, Ok(expected_api_url), "{url:?}");
        }
    }

    #[test]
    fn invalid_urls_name_what_is_wrong() {
        // arrange
        let scheme = ConfigError::ApiUrl("must start with https://");
        let port = ConfigError::ApiUrl("has an invalid port");
        let host = ConfigError::ApiUrl("has an invalid host name");
        let path = ConfigError::ApiUrl("path must not contain spaces, control characters or '#'");
        let cases = [
            ("http://www.wienerlinien.at/", scheme),
            ("www.wienerlinien.at", scheme),
            ("https://h:0/", port),
            ("https://h:65536/", port),
            ("https://h:/", port),
            ("https://h:x/", port),
            ("https:///p", host),
            ("https://user@h/", host),
            ("https://h%41/", host),
            ("https://h_h/", host),
            ("https://h/a b", path),
            ("https://h/a\tb", path),
            ("https://h/a\x7fb", path),
            ("https://h/a#b", path),
        ];

        for (url, expected_error) in cases {
            // act
            let result = ApiUrl::parse(url);

            // assert
            assert_eq!(result, Err(expected_error), "{url:?}");
        }
    }

    #[test]
    fn url_path_may_use_the_highest_printable_byte_below_del() {
        // act
        let result = ApiUrl::parse("https://h/~!");

        // assert
        assert!(result.is_ok());
    }

    #[test]
    fn url_is_at_most_256_bytes() {
        // arrange
        let longest = std::format!("https://h/{}", "p".repeat(MAX_API_URL_BYTES - 10));
        let too_long = std::format!("{longest}p");

        // act
        let results = [ApiUrl::parse(&longest), ApiUrl::parse(&too_long)];

        // assert
        assert!(results[0].is_ok());
        assert_eq!(results[1], Err(ConfigError::ApiUrlTooLong));
    }

    // ---- host names (api.url host and ntp.server) -----------------------------

    #[test]
    fn host_names_are_1_to_253_dns_characters() {
        // arrange
        let longest = "a".repeat(253);
        let too_long = "a".repeat(254);
        let cases = [
            ("a", true),
            ("time-a.example.org", true),
            (longest.as_str(), true),
            (too_long.as_str(), false),
            ("", false),
            ("a b", false),
        ];

        for (name, expected_valid) in cases {
            // act
            let valid = is_host(name);

            // assert
            assert_eq!(valid, expected_valid, "{name:?}");
        }
    }

    #[test]
    fn ntp_server_must_be_a_host_name() {
        for ntp_server in ["", "pool.ntp.org "] {
            // act
            let result = validate_mock_with(|config| config.ntp_server = ntp_server);

            // assert
            assert_eq!(
                result.unwrap_err(),
                ConfigError::NtpServer,
                "{ntp_server:?}"
            );
        }
    }

    #[test]
    fn ntp_server_may_be_an_ip_address() {
        // act
        let result = validate_mock_with(|config| config.ntp_server = MOCK_IP_ADDRESS);

        // assert
        assert_eq!(result, Ok(()));
    }

    // ---- stop.* ---------------------------------------------------------------

    #[test]
    fn stop_ids_are_1_to_2() {
        // arrange
        let cases: [(&'static [u32], _); 4] = [
            (&[], Err(ConfigError::StopIds)),
            (&[4111], Ok(())),
            (&[4111, 4118], Ok(())),
            (&[4111, 4118, 4119], Err(ConfigError::StopIds)),
        ];

        for (stop_ids, expected) in cases {
            // act
            let result = validate_mock_with(|config| config.stop_ids = stop_ids);

            // assert
            assert_eq!(result, expected, "{stop_ids:?}");
        }
    }

    #[test]
    fn stop_ids_may_use_the_full_u32_range() {
        // act
        let result = validate_mock_with(|config| config.stop_ids = &[MOCK_HIGHEST_STOP_ID]);

        // assert
        assert!(result.is_ok());
    }

    #[test]
    fn transit_line_is_1_to_8_bytes() {
        // arrange
        let cases = [
            ("", Err(ConfigError::TransitLine)),
            (MOCK_LONGEST_TRANSIT_LINE, Ok(())),
            (MOCK_TOO_LONG_TRANSIT_LINE, Err(ConfigError::TransitLine)),
        ];

        for (transit_line, expected) in cases {
            // act
            let result = validate_mock_with(|config| config.transit_line = transit_line);

            // assert
            assert_eq!(result, expected, "{transit_line:?}");
        }
    }

    #[test]
    fn title_may_be_empty() {
        // act
        let result = validate_mock_with(|config| config.title = "");

        // assert
        assert!(result.is_ok());
    }

    #[test]
    fn title_must_fit_beside_the_clock() {
        // act
        let result = validate_mock_with(|config| config.title = MOCK_TOO_WIDE_TITLE);

        // assert
        assert_eq!(result.unwrap_err(), ConfigError::Title);
    }

    // ---- wifi.* ---------------------------------------------------------------

    #[test]
    fn ssid_is_1_to_32_bytes() {
        // arrange
        let longest = "a".repeat(32);
        let too_long = "a".repeat(33);
        // bytes, not characters: 16 x 'ä' is 32 bytes, one more is 34
        let longest_umlauts = "ä".repeat(16);
        let too_many_umlauts = "ä".repeat(17);
        let cases = [
            ("", Err(ConfigError::WifiSsid)),
            ("a", Ok(())),
            (longest.as_str(), Ok(())),
            (too_long.as_str(), Err(ConfigError::WifiSsid)),
            (longest_umlauts.as_str(), Ok(())),
            (too_many_umlauts.as_str(), Err(ConfigError::WifiSsid)),
        ];

        for (ssid, expected) in cases {
            // act
            let result = validate_wifi(ssid, MOCK_PASSWORD);

            // assert
            assert_eq!(result, expected, "{ssid:?}");
        }
    }

    #[test]
    fn password_is_8_to_64_bytes() {
        // arrange
        let longest = "p".repeat(64);
        let too_long = "p".repeat(65);
        // WPA2: no password, or one under 8 bytes, can never connect
        let cases = [
            ("", Err(ConfigError::WifiPassword)),
            ("1234567", Err(ConfigError::WifiPassword)),
            ("12345678", Ok(())),
            (longest.as_str(), Ok(())),
            (too_long.as_str(), Err(ConfigError::WifiPassword)),
        ];

        for (password, expected) in cases {
            // act
            let result = validate_wifi(MOCK_SSID, password);

            // assert
            assert_eq!(result, expected, "{password:?}");
        }
    }

    #[test]
    fn ssid_is_checked_before_the_password() {
        // arrange
        let too_long_password = "p".repeat(65);

        // act
        let result = validate_wifi("", &too_long_password);

        // assert
        assert_eq!(result, Err(ConfigError::WifiSsid));
    }

    // ---- messages -------------------------------------------------------------

    #[test]
    fn messages_name_the_config_key() {
        // arrange
        let cases = [
            (ConfigError::WifiSsid, "wifi.ssid must be 1 to 32 bytes"),
            (
                ConfigError::WifiPassword,
                "wifi.password must be 8 to 64 bytes (WPA2)",
            ),
            (
                ConfigError::Title,
                "stop.title is too wide to fit beside the clock",
            ),
            (ConfigError::TransitLine, "stop.line must be 1 to 8 bytes"),
            (
                ConfigError::StopIds,
                "stop.stopId must list 1 to 2 stop IDs",
            ),
            (
                ConfigError::ApiUrlTooLong,
                "api.url must be at most 256 bytes",
            ),
            (ConfigError::ApiUrl("is bad"), "api.url is bad"),
            (ConfigError::NtpServer, "ntp.server must be a host name"),
        ];

        for (error, expected_message) in cases {
            // act
            let message = error.to_string();

            // assert
            assert_eq!(message, expected_message);
        }
    }
}
