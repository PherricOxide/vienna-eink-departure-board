//! Minimal HTTP/1.1 for one GET with `Connection: close`: the request bytes
//! and an incremental response check. Only what the Wiener Linien API needs:
//! `Content-Length` bodies, or read-to-EOF when no length is given.

// Bytes in, bytes out: no sockets, TLS or JSON here. The one API detail is
// the `stopId=` query parameter.

use core::fmt::{self, Write};
use core::ops::Range;

use heapless::String;

use crate::config::{ApiUrl, MAX_API_URL_BYTES, MAX_STOP_IDS};

/// Request line up to the path.
const REQUEST_METHOD: &str = "GET ";
/// Query parameter naming one stop ID; the docs list the older `rbl` as
/// deprecated ("veraltet"), §3.1.1 of
/// <https://www.wienerlinien.at/ogd_realtime/doku/ogd/wienerlinien-echtzeitdaten-dokumentation.pdf>
const STOP_ID_PARAMETER: &str = "stopId=";
/// Request line after the query, up to the `Host` value.
const REQUEST_VERSION_AND_HOST_HEADER: &str = " HTTP/1.1\r\nHost: ";
/// Headers after `Host`, and the blank line that ends the request.
const REQUEST_TAIL: &str = "\r\nUser-Agent: vienna-eink-departure-board/1.0\r\nAccept: application/json\r\nConnection: close\r\n\r\n";
/// Decimal digits of the longest stop ID.
const MAX_STOP_ID_DIGITS: usize = u32::MAX.ilog10() as usize + 1;
/// Longest request head. Host, port and path together are never longer than
/// the URL they came from, so the config limits bound every part.
pub const REQUEST_BYTES: usize = REQUEST_METHOD.len()
    + REQUEST_VERSION_AND_HOST_HEADER.len()
    + REQUEST_TAIL.len()
    + MAX_API_URL_BYTES
    // '?' or '&' before each stop ID
    + MAX_STOP_IDS * (1 + STOP_ID_PARAMETER.len() + MAX_STOP_ID_DIGITS);
/// Default port of `https` URLs, left out of the `Host` header:
/// <https://www.rfc-editor.org/rfc/rfc9110#section-4.2.2>
pub const HTTPS_DEFAULT_PORT: u16 = 443;
/// The empty line that ends the response head:
/// <https://www.rfc-editor.org/rfc/rfc9112#section-2.1>
const HEAD_END: &[u8] = b"\r\n\r\n";
/// Status line version of HTTP/1.0 and HTTP/1.1:
/// <https://www.rfc-editor.org/rfc/rfc9112#section-2.3>
const HTTP_1_VERSION_PREFIX: &str = "HTTP/1.";
/// <https://www.rfc-editor.org/rfc/rfc9110#section-15>
const STATUS_CODE_DIGITS: usize = 3;
/// 2xx: <https://www.rfc-editor.org/rfc/rfc9110#section-15.3>
const SUCCESSFUL_STATUSES: Range<u16> = 200..300;
/// <https://www.rfc-editor.org/rfc/rfc9110#section-8.6>
const CONTENT_LENGTH_HEADER: &str = "content-length";
/// <https://www.rfc-editor.org/rfc/rfc9112#section-6.1>
const TRANSFER_ENCODING_HEADER: &str = "transfer-encoding";
/// The one `Transfer-Encoding` that leaves the body as is.
const IDENTITY_TRANSFER_ENCODING: &str = "identity";

/// The complete GET for the monitor API at `api_url`, with one `stopId=`
/// query parameter per stop ID.
///
/// # Panics
///
/// If `stop_ids` has more than [`MAX_STOP_IDS`] entries, which
/// [`Config::validate`](crate::config::Config::validate) rules out.
#[must_use]
pub fn request(api_url: &ApiUrl, stop_ids: &[u32]) -> String<REQUEST_BYTES> {
    let mut request = String::new();
    write_request(&mut request, api_url, stop_ids)
        .expect("REQUEST_BYTES fits the longest valid config");
    request
}

fn write_request(out: &mut impl Write, api_url: &ApiUrl, stop_ids: &[u32]) -> fmt::Result {
    out.write_str(REQUEST_METHOD)?;
    out.write_str(api_url.path)?;
    let mut separator = if api_url.path.contains('?') { '&' } else { '?' };
    for stop_id in stop_ids {
        write!(out, "{separator}{STOP_ID_PARAMETER}{stop_id}")?;
        separator = '&';
    }
    out.write_str(REQUEST_VERSION_AND_HOST_HEADER)?;
    out.write_str(api_url.host)?;
    if api_url.port != HTTPS_DEFAULT_PORT {
        write!(out, ":{}", api_url.port)?;
    }
    out.write_str(REQUEST_TAIL)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpError {
    /// Malformed status line or headers.
    Malformed,
    /// Non-2xx status.
    Status(u16),
    /// `Transfer-Encoding` (chunked) isn't supported.
    UnsupportedEncoding,
    /// Connection closed before the full body arrived.
    Truncated,
    /// Response doesn't fit the receive buffer.
    TooLarge,
}

/// Check the bytes received so far.
///
/// Returns `Ok(Some(body))` once the response is complete, `Ok(None)` if more
/// data is needed. `eof` = the server closed the connection; `buf_full` = no
/// room left to read into.
///
/// # Errors
///
/// [`HttpError`] for a non-2xx status, a malformed or chunked response, a
/// connection closed early, or a response larger than the buffer.
pub fn complete_body(buf: &[u8], eof: bool, buf_full: bool) -> Result<Option<&[u8]>, HttpError> {
    let Some(head_len) = find(buf, HEAD_END).map(|blank_line| blank_line + HEAD_END.len()) else {
        return if eof {
            Err(HttpError::Truncated)
        } else if buf_full {
            Err(HttpError::TooLarge)
        } else {
            Ok(None)
        };
    };
    let head = core::str::from_utf8(&buf[..head_len]).map_err(|_| HttpError::Malformed)?;
    let mut head_lines = head.split("\r\n");
    let status = parse_status(head_lines.next().unwrap_or(""))?;
    if !SUCCESSFUL_STATUSES.contains(&status) {
        return Err(HttpError::Status(status));
    }

    let mut content_length = None;
    for header in head_lines.filter(|header| !header.is_empty()) {
        let (name, value) = header.split_once(':').ok_or(HttpError::Malformed)?;
        let value = value.trim();
        if name.eq_ignore_ascii_case(CONTENT_LENGTH_HEADER) {
            content_length = Some(value.parse::<usize>().map_err(|_| HttpError::Malformed)?);
        } else if name.eq_ignore_ascii_case(TRANSFER_ENCODING_HEADER)
            && !value.eq_ignore_ascii_case(IDENTITY_TRANSFER_ENCODING)
        {
            return Err(HttpError::UnsupportedEncoding);
        }
    }

    let body = &buf[head_len..];
    match content_length {
        Some(length) if body.len() >= length => Ok(Some(&body[..length])),
        // no length: body runs until the server closes
        None if eof => Ok(Some(body)),
        Some(_) if eof => Err(HttpError::Truncated),
        _ if buf_full => Err(HttpError::TooLarge),
        _ => Ok(None),
    }
}

fn parse_status(status_line: &str) -> Result<u16, HttpError> {
    let mut parts = status_line.splitn(3, ' ');
    let version = parts.next().unwrap_or("");
    if !version.starts_with(HTTP_1_VERSION_PREFIX) {
        return Err(HttpError::Malformed);
    }
    let code = parts.next().unwrap_or("");
    if code.len() != STATUS_CODE_DIGITS {
        return Err(HttpError::Malformed);
    }
    code.parse().map_err(|_| HttpError::Malformed)
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    const MOCK_API_URL: ApiUrl<'static> = ApiUrl {
        host: "www.wienerlinien.at",
        port: HTTPS_DEFAULT_PORT,
        path: "/ogd_realtime/monitor",
    };
    const MOCK_API_URL_WITH_QUERY_AND_PORT: ApiUrl<'static> = ApiUrl {
        host: "h.at",
        port: 8443,
        path: "/m?sender=x",
    };
    const MOCK_STOP_IDS: &[u32] = &[4111, 4118];
    /// Complete 200 response with a `Content-Length` body of "hello".
    const MOCK_RESPONSE_OK: &[u8] =
        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\ncontent-length: 5\r\n\r\nhello";
    const MOCK_RESPONSE_OK_BODY: &[u8] = b"hello";
    /// [`MOCK_RESPONSE_OK`] with its last body byte not yet received.
    const MOCK_RESPONSE_OK_MISSING_LAST_BYTE: &[u8] =
        MOCK_RESPONSE_OK.split_at(MOCK_RESPONSE_OK.len() - 1).0;
    /// Status line without the blank line that ends the head.
    const MOCK_UNFINISHED_HEAD: &[u8] = b"HTTP/1.1 200";
    /// 200 response without `Content-Length`: the body runs until EOF.
    const MOCK_RESPONSE_WITHOUT_LENGTH: &[u8] = b"HTTP/1.0 200 OK\r\nServer: x\r\n\r\n{\"a\":1}";

    // ---- request ----------------------------------------------------------------

    #[test]
    fn request_is_a_valid_get() {
        // act
        let request = request(&MOCK_API_URL, MOCK_STOP_IDS);

        // assert
        assert_eq!(
            request.strip_suffix(REQUEST_TAIL),
            Some(
                "GET /ogd_realtime/monitor?stopId=4111&stopId=4118 HTTP/1.1\r\nHost: www.wienerlinien.at"
            )
        );
    }

    #[test]
    fn request_extends_an_existing_query_and_names_odd_ports() {
        // act
        let request = request(&MOCK_API_URL_WITH_QUERY_AND_PORT, &[1]);

        // assert
        assert_eq!(
            request.strip_suffix(REQUEST_TAIL),
            Some("GET /m?sender=x&stopId=1 HTTP/1.1\r\nHost: h.at:8443")
        );
    }

    #[test]
    fn longest_valid_config_fits() {
        // arrange
        let host = "h".repeat(200);
        let url = std::format!("https://{host}:65535/");
        let url = std::format!("{url}{}", "p".repeat(MAX_API_URL_BYTES - url.len()));
        let api_url = ApiUrl::parse(&url).unwrap();
        let stop_ids = [u32::MAX; MAX_STOP_IDS];

        // act
        let request = request(&api_url, &stop_ids);

        // assert
        assert_eq!(request.len(), REQUEST_BYTES - "https://".len());
    }

    // ---- complete_body: Content-Length ------------------------------------------

    #[test]
    fn content_length_body() {
        // act
        let body = complete_body(MOCK_RESPONSE_OK, false, false);

        // assert
        assert_eq!(body, Ok(Some(MOCK_RESPONSE_OK_BODY)));
    }

    #[test]
    fn content_length_body_arriving_in_pieces_needs_more() {
        for received_len in [0, 10, 40, MOCK_RESPONSE_OK.len() - 1] {
            // act
            let body = complete_body(&MOCK_RESPONSE_OK[..received_len], false, false);

            // assert
            assert_eq!(body, Ok(None), "received {received_len}");
        }
    }

    #[test]
    fn bytes_after_the_content_length_body_are_ignored() {
        // arrange
        let mut response: Vec<u8> = MOCK_RESPONSE_OK.to_vec();
        response.extend_from_slice(b"junk");

        // act
        let body = complete_body(&response, false, false);

        // assert
        assert_eq!(body, Ok(Some(MOCK_RESPONSE_OK_BODY)));
    }

    // ---- complete_body: early close and overflow --------------------------------

    #[test]
    fn early_close_and_overflow() {
        // arrange
        let cases = [
            (
                MOCK_RESPONSE_OK_MISSING_LAST_BYTE,
                true,
                false,
                Err(HttpError::Truncated),
            ),
            (
                MOCK_RESPONSE_OK_MISSING_LAST_BYTE,
                false,
                true,
                Err(HttpError::TooLarge),
            ),
            (MOCK_UNFINISHED_HEAD, true, false, Err(HttpError::Truncated)),
            (MOCK_UNFINISHED_HEAD, false, true, Err(HttpError::TooLarge)),
            (b"", false, false, Ok(None)),
        ];

        for (response, eof, buf_full, expected) in cases {
            // act
            let body = complete_body(response, eof, buf_full);

            // assert
            assert_eq!(body, expected, "{response:?} eof={eof} buf_full={buf_full}");
        }
    }

    // ---- complete_body: read to EOF ---------------------------------------------

    #[test]
    fn body_without_length_needs_more_until_eof() {
        // act
        let body = complete_body(MOCK_RESPONSE_WITHOUT_LENGTH, false, false);

        // assert
        assert_eq!(body, Ok(None));
    }

    #[test]
    fn body_without_length_ends_at_eof() {
        // act
        let body = complete_body(MOCK_RESPONSE_WITHOUT_LENGTH, true, false);

        // assert
        assert_eq!(body, Ok(Some(&b"{\"a\":1}"[..])));
    }

    #[test]
    fn body_without_length_overflows_a_full_buffer() {
        // act
        let body = complete_body(MOCK_RESPONSE_WITHOUT_LENGTH, false, true);

        // assert
        assert_eq!(body, Err(HttpError::TooLarge));
    }

    // ---- complete_body: status and head errors ----------------------------------

    #[test]
    fn error_statuses_and_bad_heads() {
        // arrange
        let cases: [(&[u8], HttpError); 10] = [
            (
                b"HTTP/1.1 503 Service Unavailable\r\n\r\n",
                HttpError::Status(503),
            ),
            (
                b"HTTP/1.1 301 Moved\r\nLocation: x\r\n\r\n",
                HttpError::Status(301),
            ),
            (b"HTTP/2 200\r\n\r\n", HttpError::Malformed),
            (b"HTTP/1.1 20 OK\r\n\r\n", HttpError::Malformed),
            (b"HTTP/1.1 abc OK\r\n\r\n", HttpError::Malformed),
            (
                b"HTTP/1.1 200 OK\r\nbroken header\r\n\r\n",
                HttpError::Malformed,
            ),
            (
                b"HTTP/1.1 200 OK\r\nContent-Length: lots\r\n\r\n",
                HttpError::Malformed,
            ),
            (b"HTTP/1.1 200 OK\r\nX: \xff\r\n\r\n", HttpError::Malformed),
            (b"\r\n\r\n", HttpError::Malformed),
            (
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
                HttpError::UnsupportedEncoding,
            ),
        ];

        for (response, expected_error) in cases {
            // act
            let body = complete_body(response, true, false);

            // assert
            assert_eq!(body, Err(expected_error), "{response:?}");
        }
    }

    #[test]
    fn identity_encoding_is_a_plain_body() {
        // arrange
        let response =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: identity\r\nContent-Length: 2\r\n\r\nok";

        // act
        let body = complete_body(response, false, false);

        // assert
        assert_eq!(body, Ok(Some(&b"ok"[..])));
    }

    #[test]
    fn no_content_with_zero_length_is_an_empty_body() {
        // arrange
        let response = b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n";

        // act
        let body = complete_body(response, false, false);

        // assert
        assert_eq!(body, Ok(Some(&b""[..])));
    }
}
