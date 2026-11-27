//! `config.toml`, the site configuration file. Read on the host only (it
//! needs an allocator): by the firmware's build script, which compiles the
//! settings in, and by the live API test.

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use serde::Deserialize;

use crate::config::{ApiUrl, Config, Wifi};
use crate::config_validation::ConfigError;

/// `config.toml`. Every section and key is required.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigFile {
    wifi: WifiTable,
    stop: StopTable,
    api: ApiTable,
    ntp: NtpTable,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WifiTable {
    ssid: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StopTable {
    title: String,
    line: String,
    #[serde(rename = "stopId")]
    stop_ids: Vec<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApiTable {
    url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NtpTable {
    server: String,
}

impl ConfigFile {
    /// Read `config.toml`'s text.
    ///
    /// # Errors
    ///
    /// A TOML syntax error, or a missing, unknown or mistyped key.
    pub fn parse(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    /// The `[wifi]` table, validated.
    ///
    /// # Errors
    ///
    /// See [`Wifi::validate`].
    pub fn wifi(&self) -> Result<Wifi<'_>, ConfigError> {
        let wifi = Wifi {
            ssid: &self.wifi.ssid,
            password: &self.wifi.password,
        };
        wifi.validate()?;
        Ok(wifi)
    }

    /// The `[stop]`, `[api]` and `[ntp]` tables, validated.
    ///
    /// # Errors
    ///
    /// See [`ApiUrl::parse`] and [`Config::validate`].
    pub fn config(&self) -> Result<Config<'_>, ConfigError> {
        let config = Config {
            title: &self.stop.title,
            transit_line: &self.stop.line,
            stop_ids: &self.stop.stop_ids,
            api_url: ApiUrl::parse(&self.api.url)?,
            ntp_server: &self.ntp.server,
        };
        config.validate()?;
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::format;
    use std::string::ToString;

    use super::*;
    use crate::http::HTTPS_DEFAULT_PORT;

    /// `config.example.toml` as shipped.
    const MOCK_EXAMPLE_FILE: &str = include_str!("../../config.example.toml");
    /// Every table and key, with values that pass validation.
    const MOCK_VALID_FILE: &str = r#"
[wifi]
ssid     = "home"
password = "password"

[stop]
title  = "D Schottentor"
line   = "D"
stopId = [13, 51]

[api]
url = "https://www.wienerlinien.at/ogd_realtime/monitor"

[ntp]
server = "192.168.0.1"
"#;
    /// Expected [`ConfigFile::config`] of [`MOCK_VALID_FILE`].
    const MOCK_VALID_CONFIG: Config<'static> = Config {
        title: "D Schottentor",
        transit_line: "D",
        stop_ids: &[13, 51],
        api_url: ApiUrl {
            host: "www.wienerlinien.at",
            port: HTTPS_DEFAULT_PORT,
            path: "/ogd_realtime/monitor",
        },
        ntp_server: "192.168.0.1",
    };
    const MOCK_UNKNOWN_KEY: &str = "colour = \"red\"\n";

    /// [`MOCK_VALID_FILE`] with the first occurrence of `from` replaced.
    fn mock_file_with(from: &str, to: &str) -> String {
        MOCK_VALID_FILE.replacen(from, to, 1)
    }

    #[test]
    fn valid_file_gives_config_and_wifi() {
        // act
        let file = ConfigFile::parse(MOCK_VALID_FILE).unwrap();

        // assert
        assert_eq!(file.config(), Ok(MOCK_VALID_CONFIG));
        let wifi = file.wifi().unwrap();
        assert_eq!((wifi.ssid, wifi.password), ("home", "password"));
    }

    #[test]
    fn example_file_is_valid() {
        // act
        let file = ConfigFile::parse(MOCK_EXAMPLE_FILE).unwrap();

        // assert
        assert!(file.config().is_ok());
        assert!(file.wifi().is_ok());
    }

    #[test]
    fn unknown_and_missing_keys_are_errors() {
        // arrange
        let with_unknown_key = format!("{MOCK_VALID_FILE}{MOCK_UNKNOWN_KEY}");
        let without_ntp = mock_file_with("[ntp]\nserver = \"192.168.0.1\"\n", "");

        for text in [with_unknown_key.as_str(), without_ntp.as_str(), "[wifi"] {
            // act
            let result = ConfigFile::parse(text);

            // assert
            assert!(result.is_err(), "{text:?}");
        }
    }

    #[test]
    fn invalid_values_name_their_key() {
        // arrange
        let cases = [
            (
                mock_file_with("https://", "http://"),
                "api.url must start with https://",
            ),
            (
                mock_file_with("[13, 51]", "[]"),
                "stop.stopId must list 1 to 2 stop IDs",
            ),
        ];

        for (text, expected_message) in cases {
            let file = ConfigFile::parse(&text).unwrap();

            // act
            let error = file.config().unwrap_err();

            // assert
            assert_eq!(error.to_string(), expected_message);
        }
    }

    #[test]
    fn invalid_wifi_is_an_error() {
        // arrange
        let text = mock_file_with("\"password\"", "\"short\"");
        let file = ConfigFile::parse(&text).unwrap();

        // act
        let result = file.wifi();

        // assert
        assert_eq!(result.err(), Some(ConfigError::WifiPassword));
    }
}
