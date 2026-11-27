//! The current UTC time from an NTP server, over a UDP socket the platform
//! has already bound. The platform resolves the server and bounds the query
//! by [`SNTP_TIMEOUT_MS`](crate::time_config::SNTP_TIMEOUT_MS).

use core::net::SocketAddr;

use log::warn;
use sntpc::{NtpContext, NtpTimestampGenerator, NtpUdpSocket, get_time};

use crate::time::UnixSeconds;

const MICROS_PER_SECOND: u64 = 1_000_000;

/// Request and receive timestamps, from the monotonic clock: the device
/// has no wall clock before its first sync.
#[derive(Clone, Copy)]
struct UptimeStamp {
    uptime_us: fn() -> u64,
    sampled_us: u64,
}

impl NtpTimestampGenerator for UptimeStamp {
    fn init(&mut self) {
        self.sampled_us = (self.uptime_us)();
    }
    fn timestamp_sec(&self) -> u64 {
        self.sampled_us / MICROS_PER_SECOND
    }
    fn timestamp_subsec_micros(&self) -> u32 {
        (self.sampled_us % MICROS_PER_SECOND) as u32
    }
}

/// Ask the NTP server at `server` over `socket`; `uptime_us` reads the
/// monotonic clock. `None` if it didn't answer properly.
pub async fn query(
    socket: &impl NtpUdpSocket,
    server: SocketAddr,
    uptime_us: fn() -> u64,
) -> Option<UnixSeconds> {
    let timestamps = UptimeStamp {
        uptime_us,
        sampled_us: 0,
    };
    match get_time(server, socket, NtpContext::new(timestamps)).await {
        Ok(ntp_result) => i64::try_from(ntp_result.sec()).ok(),
        Err(error) => {
            warn!("NTP failed: {error:?}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use core::cell::Cell;
    use core::net::{IpAddr, Ipv4Addr};

    use super::*;

    /// <https://www.rfc-editor.org/rfc/rfc5905#section-7.3>
    const NTP_PACKET_BYTES: usize = 48;
    /// Byte ranges of the packet fields the mock server fills in, from the
    /// same figure.
    const STRATUM_BYTE: usize = 1;
    const ORIGIN_TIMESTAMP_BYTES: core::ops::Range<usize> = 24..32;
    const TRANSMIT_TIMESTAMP_BYTES: core::ops::Range<usize> = 40..48;
    /// Leap indicator 0, version 4, mode 4 (server).
    const SERVER_LI_VN_MODE: u8 = (4 << 3) | 4;
    /// Seconds from the NTP era (1900) to the Unix epoch (1970).
    const NTP_TO_UNIX_SECS: u64 = 2_208_988_800;

    const MOCK_SERVER: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 1)), 123);
    /// 2026-11-21 14:50 UTC.
    const MOCK_UTC: UnixSeconds = 1_795_272_600;
    const MOCK_PRIMARY_STRATUM: u8 = 1;
    /// Stratum 0: a "kiss of death", the server refusing to answer.
    const MOCK_KISS_OF_DEATH_STRATUM: u8 = 0;

    fn mock_uptime_us() -> u64 {
        5 * MICROS_PER_SECOND
    }

    /// An NTP server answering every request with [`MOCK_UTC`] at `stratum`.
    struct MockServerSocket {
        stratum: u8,
        request: Cell<[u8; NTP_PACKET_BYTES]>,
    }

    impl MockServerSocket {
        fn new(stratum: u8) -> Self {
            Self {
                stratum,
                request: Cell::new([0; NTP_PACKET_BYTES]),
            }
        }
    }

    impl NtpUdpSocket for MockServerSocket {
        async fn send_to(&self, buf: &[u8], _addr: SocketAddr) -> sntpc::Result<usize> {
            self.request.set(buf.try_into().unwrap());
            Ok(buf.len())
        }

        async fn recv_from(&self, buf: &mut [u8]) -> sntpc::Result<(usize, SocketAddr)> {
            let request = self.request.get();
            let reply = &mut buf[..NTP_PACKET_BYTES];
            reply.fill(0);
            reply[0] = SERVER_LI_VN_MODE;
            reply[STRATUM_BYTE] = self.stratum;
            reply[ORIGIN_TIMESTAMP_BYTES].copy_from_slice(&request[TRANSMIT_TIMESTAMP_BYTES]);
            let ntp_secs = u64::try_from(MOCK_UTC).unwrap() + NTP_TO_UNIX_SECS;
            reply[TRANSMIT_TIMESTAMP_BYTES].copy_from_slice(&(ntp_secs << 32).to_be_bytes());
            Ok((NTP_PACKET_BYTES, MOCK_SERVER))
        }
    }

    #[test]
    fn timestamps_split_the_uptime_when_initialized() {
        // arrange
        let mut timestamps = UptimeStamp {
            uptime_us: || 5 * MICROS_PER_SECOND + 250_000,
            sampled_us: 0,
        };

        // act
        timestamps.init();

        // assert
        assert_eq!(timestamps.timestamp_sec(), 5);
        assert_eq!(timestamps.timestamp_subsec_micros(), 250_000);
    }

    #[tokio::test]
    async fn server_time_is_returned() {
        // arrange
        let socket = MockServerSocket::new(MOCK_PRIMARY_STRATUM);

        // act
        let utc = query(&socket, MOCK_SERVER, mock_uptime_us).await;

        // assert
        assert_eq!(utc, Some(MOCK_UTC));
    }

    #[tokio::test]
    async fn refused_answer_is_none() {
        // arrange
        let socket = MockServerSocket::new(MOCK_KISS_OF_DEATH_STRATUM);

        // act
        let utc = query(&socket, MOCK_SERVER, mock_uptime_us).await;

        // assert
        assert_eq!(utc, None);
    }
}
