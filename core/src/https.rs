//! One HTTPS GET over a TCP stream the platform has already connected: TLS,
//! then [`http`] framing. The platform resolves the host,
//! connects, and bounds the GET by
//! [`HTTP_TIMEOUT_MS`](crate::time_config::HTTP_TIMEOUT_MS).

// Returns the raw body: parsing belongs in api.rs, classifying in poll.rs.

use embedded_io_async::{Read, Write};
use embedded_tls::{
    Aes128GcmSha256, TlsConfig, TlsConnection, TlsContext, TlsError, UnsecureProvider,
};
use rand_chacha::ChaCha20Rng;
use rand_chacha::rand_core::SeedableRng;

use crate::config::Config;
use crate::http::{self, HttpError};

/// embedded-tls needs room for a full TLS record: 2^14 bytes of data plus
/// 256 of overhead, <https://www.rfc-editor.org/rfc/rfc8446#section-5.2>
const TLS_RX_BUFFER_BYTES: usize = 16_384 + 256;
const TLS_TX_BUFFER_BYTES: usize = 4_096;
/// Response headers + body. A response holds one monitor per transit line
/// at each stop ID; stop IDs 13 and 51 (four tram lines each) came to 21 KB,
/// and the largest monitor captured was 4.5 KB. This fits about 14 of those.
const HTTP_RX_BUFFER_BYTES: usize = 64 * 1024;

/// Buffers for one HTTPS GET, allocated once (in a `static` on the device).
pub struct HttpsBuffers {
    tls_rx: [u8; TLS_RX_BUFFER_BYTES],
    tls_tx: [u8; TLS_TX_BUFFER_BYTES],
    http_rx: [u8; HTTP_RX_BUFFER_BYTES],
}

impl HttpsBuffers {
    #[allow(
        clippy::large_stack_arrays,
        reason = "const-evaluated into a static on the device"
    )]
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tls_rx: [0; TLS_RX_BUFFER_BYTES],
            tls_tx: [0; TLS_TX_BUFFER_BYTES],
            http_rx: [0; HTTP_RX_BUFFER_BYTES],
        }
    }
}

impl Default for HttpsBuffers {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub enum HttpsError {
    Timeout,
    Dns,
    Connect,
    Tls(TlsError),
    Http(HttpError),
}

/// GET the departures for `config` over `socket`; returns the response body.
///
/// # Errors
///
/// [`HttpsError::Tls`] or [`HttpsError::Http`].
pub async fn get<'b>(
    socket: impl Read + Write,
    buffers: &'b mut HttpsBuffers,
    config: &Config<'_>,
    tls_seed: u64,
) -> Result<&'b [u8], HttpsError> {
    // threat model: worst case someone spoofs departure times -> no cert check.
    // RSA schemes must be offered: the server's certificate is RSA.
    let tls_config = TlsConfig::new()
        .with_server_name(config.api_url.host)
        .enable_rsa_signatures();
    let mut tls = TlsConnection::new(socket, &mut buffers.tls_rx, &mut buffers.tls_tx);
    let provider = UnsecureProvider::new::<Aes128GcmSha256>(ChaCha20Rng::seed_from_u64(tls_seed));
    tls.open(TlsContext::new(&tls_config, provider))
        .await
        .map_err(HttpsError::Tls)?;

    let request = http::request(&config.api_url, config.stop_ids);
    tls.write_all(request.as_bytes())
        .await
        .map_err(HttpsError::Tls)?;
    tls.flush().await.map_err(HttpsError::Tls)?;

    let body = read_body(&mut tls, &mut buffers.http_rx).await?;
    let _ = tls.close().await;
    Ok(body)
}

/// Read into `response` until [`http::complete_body`] has the whole body.
async fn read_body<'r>(
    reader: &mut impl Read<Error = TlsError>,
    response: &'r mut [u8],
) -> Result<&'r [u8], HttpsError> {
    let mut received = 0;
    let body_range = loop {
        let eof = match reader.read(&mut response[received..]).await {
            // servers often drop TCP right after close_notify / without it
            Ok(0) | Err(TlsError::ConnectionClosed) => true,
            Ok(read_len) => {
                received += read_len;
                false
            }
            Err(error) => return Err(HttpsError::Tls(error)),
        };
        let full = received == response.len();
        if let Some(body) =
            http::complete_body(&response[..received], eof, full).map_err(HttpsError::Http)?
        {
            let body_start = body.as_ptr() as usize - response.as_ptr() as usize;
            break body_start..body_start + body.len();
        }
    };
    Ok(&response[body_range])
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::collections::VecDeque;
    use std::net::Ipv4Addr;
    use std::sync::Arc;
    use std::vec::Vec;

    use embedded_io_adapters::tokio_1::FromTokio;
    use embedded_io_async::ErrorType;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_rustls::TlsAcceptor;
    use tokio_rustls::rustls::ServerConfig;
    use tokio_rustls::rustls::pki_types::PrivatePkcs8KeyDer;

    use super::*;
    use crate::config::ApiUrl;

    /// Name the local TLS server's self-signed certificate is issued for.
    const MOCK_HOST: &str = "localhost";
    const MOCK_SERVER_IP: Ipv4Addr = Ipv4Addr::LOCALHOST;
    /// Let the OS pick a free port.
    const ANY_FREE_PORT: u16 = 0;
    const MOCK_STOP_IDS: &[u32] = &[4111, 4118];
    const MOCK_TLS_SEED: u64 = 1;
    /// The empty line that ends the request head:
    /// <https://www.rfc-editor.org/rfc/rfc9112#section-2.1>
    const REQUEST_HEAD_END: &[u8] = b"\r\n\r\n";

    /// 200 response with a `Content-Length` body.
    const MOCK_RESPONSE_WITH_LENGTH: &[u8] =
        b"HTTP/1.1 200 OK\r\nContent-Length: 7\r\n\r\n{\"a\":1}";
    /// 200 response whose body runs until the connection closes.
    const MOCK_RESPONSE_WITHOUT_LENGTH: &[u8] = b"HTTP/1.0 200 OK\r\n\r\n{\"a\":1}";
    const MOCK_BODY: &[u8] = b"{\"a\":1}";
    const MOCK_RESPONSE_UNAVAILABLE: &[u8] = b"HTTP/1.1 503 Service Unavailable\r\n\r\n";
    /// Receive buffer of a mock GET.
    const MOCK_BUFFER_BYTES: usize = 64;

    /// Hands out `reads` one per call, then end of stream.
    struct MockReader {
        reads: VecDeque<Result<&'static [u8], TlsError>>,
    }

    impl MockReader {
        fn new(reads: impl IntoIterator<Item = Result<&'static [u8], TlsError>>) -> Self {
            Self {
                reads: reads.into_iter().collect(),
            }
        }
    }

    impl ErrorType for MockReader {
        type Error = TlsError;
    }

    impl Read for MockReader {
        async fn read(&mut self, buf: &mut [u8]) -> Result<usize, TlsError> {
            match self.reads.pop_front() {
                None => Ok(0),
                Some(Ok(bytes)) => {
                    buf[..bytes.len()].copy_from_slice(bytes);
                    Ok(bytes.len())
                }
                Some(Err(error)) => Err(error),
            }
        }
    }

    /// [`read_body`] of `reads` into a [`MOCK_BUFFER_BYTES`] buffer.
    async fn read_mock(
        reads: impl IntoIterator<Item = Result<&'static [u8], TlsError>>,
    ) -> Result<std::vec::Vec<u8>, HttpsError> {
        let mut response = [0; MOCK_BUFFER_BYTES];
        read_body(&mut MockReader::new(reads), &mut response)
            .await
            .map(<[u8]>::to_vec)
    }

    /// Config for the API at [`MOCK_HOST`]`:port`.
    fn mock_config(port: u16) -> Config<'static> {
        Config {
            title: "",
            transit_line: "",
            stop_ids: MOCK_STOP_IDS,
            api_url: ApiUrl {
                host: MOCK_HOST,
                port,
                path: "/",
            },
            ntp_server: "",
        }
    }

    async fn listen_locally() -> (TcpListener, u16) {
        let listener = TcpListener::bind((MOCK_SERVER_IP, ANY_FREE_PORT))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        (listener, port)
    }

    /// TLS 1.3 server for one connection on `listener`, with a self-signed
    /// certificate: reads the request head, answers `response` and closes.
    /// Returns the request it read.
    async fn serve_once(listener: TcpListener, response: &[u8]) -> Vec<u8> {
        let certified = rcgen::generate_simple_self_signed([MOCK_HOST.into()]).unwrap();
        let server_config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                std::vec![certified.cert.der().clone()],
                PrivatePkcs8KeyDer::from(certified.signing_key.serialize_der()).into(),
            )
            .unwrap();
        let (socket, _) = listener.accept().await.unwrap();
        let mut tls = TlsAcceptor::from(Arc::new(server_config))
            .accept(socket)
            .await
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(REQUEST_HEAD_END) {
            let mut byte = [0];
            tls.read_exact(&mut byte).await.unwrap();
            request.extend_from_slice(&byte);
        }
        tls.write_all(response).await.unwrap();
        tls.shutdown().await.unwrap();
        request
    }

    /// [`get`] for [`mock_config`] from the server on `port`.
    async fn get_mock(port: u16) -> Result<Vec<u8>, HttpsError> {
        let socket = TcpStream::connect((MOCK_SERVER_IP, port)).await.unwrap();
        let mut buffers = HttpsBuffers::default();
        get(
            FromTokio::new(socket),
            &mut buffers,
            &mock_config(port),
            MOCK_TLS_SEED,
        )
        .await
        .map(<[u8]>::to_vec)
    }

    // ---- get ----------------------------------------------------------------

    #[tokio::test]
    async fn get_sends_the_request_and_returns_the_body() {
        // arrange
        let (listener, port) = listen_locally().await;
        let config = mock_config(port);

        // act
        let (request, result) = tokio::join!(
            serve_once(listener, MOCK_RESPONSE_WITH_LENGTH),
            get_mock(port)
        );

        // assert
        assert_eq!(
            request,
            http::request(&config.api_url, config.stop_ids).as_bytes()
        );
        assert_eq!(result.unwrap(), MOCK_BODY);
    }

    #[tokio::test]
    async fn server_closing_during_the_handshake_fails_the_get() {
        // arrange
        let (listener, port) = listen_locally().await;

        // act
        let ((), result) = tokio::join!(
            async { drop(listener.accept().await.unwrap()) },
            get_mock(port)
        );

        // assert
        assert!(matches!(result, Err(HttpsError::Tls(_))));
    }

    // ---- read_body ----------------------------------------------------------

    #[tokio::test]
    async fn body_arriving_in_pieces_ends_at_its_length() {
        // arrange
        let (first_half, second_half) =
            MOCK_RESPONSE_WITH_LENGTH.split_at(MOCK_RESPONSE_WITH_LENGTH.len() / 2);
        // never read: the body is complete before it
        let reads = [
            Ok(first_half),
            Ok(second_half),
            Err(TlsError::InternalError),
        ];

        // act
        let result = read_mock(reads).await;

        // assert
        assert_eq!(result.unwrap(), MOCK_BODY);
    }

    #[tokio::test]
    async fn closed_connection_ends_a_body_without_length() {
        for end_of_stream in [Ok(&b""[..]), Err(TlsError::ConnectionClosed)] {
            // arrange
            let reads = [Ok(MOCK_RESPONSE_WITHOUT_LENGTH), end_of_stream];

            // act
            let result = read_mock(reads).await;

            // assert
            assert_eq!(result.unwrap(), MOCK_BODY);
        }
    }

    #[tokio::test]
    async fn read_and_http_errors_fail_the_get() {
        // act
        let tls_error = read_mock([Err(TlsError::InternalError)]).await;
        let http_error = read_mock([Ok(MOCK_RESPONSE_UNAVAILABLE)]).await;

        // assert
        assert!(matches!(
            tls_error,
            Err(HttpsError::Tls(TlsError::InternalError))
        ));
        assert!(matches!(
            http_error,
            Err(HttpsError::Http(HttpError::Status(503)))
        ));
    }

    #[tokio::test]
    async fn response_filling_the_buffer_is_too_large() {
        // arrange
        let filler: &'static [u8] = &[b'x'; MOCK_BUFFER_BYTES];

        // act
        let result = read_mock([Ok(filler)]).await;

        // assert
        assert!(matches!(result, Err(HttpsError::Http(HttpError::TooLarge))));
    }
}
