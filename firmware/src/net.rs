//! Wi-Fi link supervision, SNTP and the HTTPS fetch.

// Radio, DNS, sockets and timeouts only: protocol logic belongs in core's
// https.rs, http.rs and sntp.rs, where it's host-tested.

use core::fmt;
use core::net::{IpAddr, SocketAddr};

use departure_board_core::config::Config;
use departure_board_core::https::{self, HttpsBuffers, HttpsError};
use departure_board_core::poll::PollOutcome;
use departure_board_core::sntp;
use departure_board_core::time::UnixSeconds;
use departure_board_core::time_config::{
    HTTP_TIMEOUT_MS, SNTP_TIMEOUT_MS, WIFI_ATTEMPT_MS, WIFI_RETRY_MS,
};
use embassy_net::dns::DnsQueryType;
use embassy_net::tcp::TcpSocket;
use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{Runner, Stack};
use embassy_time::{Duration, Instant, Timer, with_timeout};
use esp_radio::wifi::{ConnectionError, Interface, WifiController};
use log::{info, warn};
use sntpc_net_embassy::UdpSocketWrapper;

const TCP_BUFFER_BYTES: usize = 4_096;
const TCP_TIMEOUT_SECS: u64 = 10;
/// <https://www.rfc-editor.org/rfc/rfc5905#section-7.2>
const NTP_PORT: u16 = 123;
/// Datagrams the SNTP socket can queue each way.
const SNTP_PACKETS: usize = 4;
/// SNTP socket buffer per direction; one NTP packet is 48 bytes.
const SNTP_BUFFER_BYTES: usize = 512;

/// Long-lived buffers, allocated once in a `static`.
pub struct Buffers {
    tcp_rx: [u8; TCP_BUFFER_BYTES],
    tcp_tx: [u8; TCP_BUFFER_BYTES],
    https: HttpsBuffers,
}

impl Buffers {
    #[allow(
        clippy::large_stack_frames,
        clippy::large_stack_arrays,
        reason = "only const-evaluated into a static"
    )]
    pub const fn new() -> Self {
        Self {
            tcp_rx: [0; TCP_BUFFER_BYTES],
            tcp_tx: [0; TCP_BUFFER_BYTES],
            https: HttpsBuffers::new(),
        }
    }
}

/// One Wi-Fi connection attempt, association and DHCP lease, of at most
/// [`WIFI_ATTEMPT_MS`].
pub async fn connect(controller: &mut WifiController<'static>, stack: Stack<'static>) -> bool {
    let timeout = Duration::from_millis(WIFI_ATTEMPT_MS);
    let joined = with_timeout(timeout, async {
        controller.connect_async().await?;
        stack.wait_config_up().await;
        Ok::<(), ConnectionError>(())
    })
    .await;
    match joined {
        Ok(Ok(())) => {
            log_link(controller, stack);
            true
        }
        Ok(Err(error)) => {
            warn!("WiFi attempt failed: {error:?}");
            false
        }
        Err(_) => {
            warn!("WiFi attempt timed out");
            // still associating, or associated without a lease: drop the link
            // so the next attempt re-associates
            let _ = controller.disconnect_async().await;
            false
        }
    }
}

/// Keep an associated station associated: after a drop, retry every
/// [`WIFI_RETRY_MS`]. Polls meanwhile report [`PollOutcome::NoWifi`].
#[embassy_executor::task]
pub async fn connection(mut controller: WifiController<'static>, stack: Stack<'static>) {
    loop {
        match controller.wait_for_disconnect_async().await {
            Ok(info) => warn!(
                "WiFi disconnected from AP {}: {:?}, RSSI {} dBm",
                Bssid(&info.bssid),
                info.reason,
                info.rssi
            ),
            Err(error) => warn!("WiFi disconnected: {error:?}"),
        }
        loop {
            Timer::after_millis(WIFI_RETRY_MS).await;
            if connect(&mut controller, stack).await {
                break;
            }
        }
        info!("WiFi reconnected");
    }
}

/// Log which access point (mesh node) the station joined, how strong its
/// signal is, and the DHCP lease, to diagnose a spotty link.
fn log_link(controller: &WifiController<'static>, stack: Stack<'static>) {
    match controller.ap_info() {
        Ok(access_point) => info!(
            "WiFi joined AP {} on channel {}, RSSI {} dBm",
            Bssid(&access_point.bssid),
            access_point.channel,
            access_point.signal_strength
        ),
        Err(error) => warn!("WiFi AP info unavailable: {error:?}"),
    }
    if let Some(ip_config) = stack.config_v4() {
        match ip_config.gateway {
            Some(router_ip) => info!("WiFi IP {}, router {router_ip}", ip_config.address),
            None => info!("WiFi IP {}, no router", ip_config.address),
        }
    }
}

/// An access point's MAC address as `AA:BB:CC:DD:EE:FF`, the format router
/// admin pages list their nodes in.
struct Bssid<'a>(&'a [u8; 6]);

impl fmt::Display for Bssid<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, octet) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(":")?;
            }
            write!(formatter, "{octet:02X}")?;
        }
        Ok(())
    }
}

#[embassy_executor::task]
pub async fn net_task(mut runner: Runner<'static, Interface>) {
    runner.run().await;
}

/// One HTTPS GET of the monitor API (at most [`HTTP_TIMEOUT_MS`]),
/// classified for the state machine.
pub async fn fetch(
    stack: Stack<'static>,
    buffers: &mut Buffers,
    config: &Config<'_>,
    tls_seed: u64,
) -> PollOutcome {
    let timeout = Duration::from_millis(HTTP_TIMEOUT_MS);
    let fetched = with_timeout(timeout, connect_and_get(stack, buffers, config, tls_seed))
        .await
        .unwrap_or(Err(HttpsError::Timeout));
    PollOutcome::from_fetch(fetched, config.transit_line)
}

/// Resolve and connect, then [`https::get`]; returns the body.
async fn connect_and_get<'b>(
    stack: Stack<'static>,
    buffers: &'b mut Buffers,
    config: &Config<'_>,
    tls_seed: u64,
) -> Result<&'b [u8], HttpsError> {
    let api_url = &config.api_url;
    let address = stack
        .dns_query(api_url.host, DnsQueryType::A)
        .await
        .ok()
        .and_then(|addresses| addresses.first().copied())
        .ok_or(HttpsError::Dns)?;

    let mut socket = TcpSocket::new(stack, &mut buffers.tcp_rx, &mut buffers.tcp_tx);
    socket.set_timeout(Some(Duration::from_secs(TCP_TIMEOUT_SECS)));
    socket
        .connect((address, api_url.port))
        .await
        .map_err(|_| HttpsError::Connect)?;
    https::get(socket, &mut buffers.https, config, tls_seed).await
}

fn uptime_us() -> u64 {
    Instant::now().as_micros()
}

/// Ask NTP server `server` for the current UTC time, waiting at most
/// [`SNTP_TIMEOUT_MS`].
pub async fn sntp(stack: Stack<'static>, server: &str) -> Option<UnixSeconds> {
    let timeout = Duration::from_millis(SNTP_TIMEOUT_MS);
    with_timeout(timeout, sntp_query(stack, server))
        .await
        .unwrap_or_else(|_| {
            warn!("NTP timed out");
            None
        })
}

async fn sntp_query(stack: Stack<'static>, server: &str) -> Option<UnixSeconds> {
    let addresses = match stack.dns_query(server, DnsQueryType::A).await {
        Ok(addresses) if !addresses.is_empty() => addresses,
        other => {
            warn!("NTP DNS failed: {other:?}");
            return None;
        }
    };
    let mut rx_meta = [PacketMetadata::EMPTY; SNTP_PACKETS];
    let mut rx_buf = [0u8; SNTP_BUFFER_BYTES];
    let mut tx_meta = [PacketMetadata::EMPTY; SNTP_PACKETS];
    let mut tx_buf = [0u8; SNTP_BUFFER_BYTES];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx_buf, &mut tx_meta, &mut tx_buf);
    socket.bind(NTP_PORT).ok()?;
    let socket = UdpSocketWrapper::new(socket);
    let server = SocketAddr::from((IpAddr::from(addresses[0]), NTP_PORT));
    sntp::query(&socket, server, uptime_us).await
}
