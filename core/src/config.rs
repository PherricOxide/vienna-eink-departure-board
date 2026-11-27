//! Site settings (stop, transit line, API URL, NTP server, Wi-Fi) the
//! firmware runs with. Checked by `config_validation.rs`.

/// Stop IDs per request: REQUIREMENTS.md asks for "up to two RBL stop
/// identifiers", usually one per direction.
pub const MAX_STOP_IDS: usize = 2;
/// Longest `api.url`, in bytes. The Wiener Linien URL is 50.
pub const MAX_API_URL_BYTES: usize = 256;

/// Site settings from `config.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config<'a> {
    /// Header text, top left.
    pub title: &'a str,
    /// Transit line to show, as the API names it (`lines[].name`), e.g.
    /// `13A`, `D` or `U1`.
    pub transit_line: &'a str,
    /// Wiener Linien stop IDs ("RBL" numbers), usually one per direction.
    pub stop_ids: &'a [u32],
    /// Monitor endpoint; one `stopId=` parameter per stop ID is appended to
    /// its query.
    pub api_url: ApiUrl<'a>,
    /// NTP server host name.
    pub ntp_server: &'a str,
}

/// An `https://host[:port][/path[?query]]` URL, split for DNS, TLS and the
/// request line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApiUrl<'a> {
    pub host: &'a str,
    pub port: u16,
    /// Path and query, `/` if the URL has none.
    pub path: &'a str,
}

/// Wi-Fi network to join. Separate from [`Config`] because nothing but the
/// Wi-Fi driver reads it. No `Debug`, so the password can't end up in a log.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Wifi<'a> {
    pub ssid: &'a str,
    pub password: &'a str,
}
