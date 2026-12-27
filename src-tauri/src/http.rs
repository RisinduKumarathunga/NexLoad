use crate::models::Validator;
use reqwest::header::{HeaderMap, ACCEPT_ENCODING, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED, RANGE};
use reqwest::{Client, StatusCode};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

pub(crate) const USER_AGENT: &str = "NexLoad/1.0";
pub const READ_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum TransferError {
    Cancelled,
    Message(String),
    /// The server did not honour a range request or the remote file changed.
    Restart(String),
}

impl TransferError {
    pub fn message(self) -> String {
        match self {
            TransferError::Cancelled => "Download was interrupted.".to_string(),
            TransferError::Message(message) | TransferError::Restart(message) => message,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProbeInfo {
    pub final_url: String,
    pub content_disposition_name: Option<String>,
    pub total_bytes: Option<u64>,
    pub supports_ranges: bool,
    pub validator: Validator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentRange {
    pub start: Option<u64>,
    pub end: Option<u64>,
    pub total: Option<u64>,
}

pub fn parse_content_range(value: &str) -> Option<ContentRange> {
    let trimmed = value.trim();
    let (unit, rest) = trimmed.split_once(char::is_whitespace)?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let rest = rest.trim();
    let (range_part, total_part) = rest.split_once('/')?;
    let total = match total_part.trim() {
        "*" => None,
        raw => Some(raw.parse::<u64>().ok()?),
    };
    let range_part = range_part.trim();
    if range_part == "*" {
        return Some(ContentRange {
            start: None,
            end: None,
            total,
        });
    }
    let (start_raw, end_raw) = range_part.split_once('-')?;
    let start = start_raw.trim().parse::<u64>().ok()?;
    let end = end_raw.trim().parse::<u64>().ok()?;
    if end < start {
        return None;
    }
    if let Some(total) = total {
        if end >= total {
            return None;
        }
    }
    Some(ContentRange {
        start: Some(start),
        end: Some(end),
        total,
    })
}

pub fn parse_content_length(headers: &HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
}

pub fn validator_from_headers(headers: &HeaderMap) -> Validator {
    let read = |name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    Validator {
        etag: read(ETAG),
        last_modified: read(LAST_MODIFIED),
    }
}

pub fn network_error(context: &str, error: reqwest::Error) -> String {
    if error.is_timeout() {
        format!("{context}: the request timed out.")
    } else if error.is_connect() {
        format!("{context}: could not connect to the server.")
    } else if error.is_redirect() {
        format!("{context}: too many or invalid redirects.")
    } else {
        format!("{context}: {error}")
    }
}

pub fn status_error(status: StatusCode) -> String {
    match status.as_u16() {
        400 => "The server rejected the request (HTTP 400).".to_string(),
        401 => "The server requires authentication (HTTP 401).".to_string(),
        403 => "Access to this file was denied (HTTP 403).".to_string(),
        404 => "The file was not found on the server (HTTP 404).".to_string(),
        408 => "The server timed out waiting for the request (HTTP 408).".to_string(),
        410 => "The file is no longer available on the server (HTTP 410).".to_string(),
        416 => "The server rejected the requested byte range (HTTP 416).".to_string(),
        429 => "The server is limiting requests (HTTP 429). Try again shortly.".to_string(),
        code if (500..600).contains(&code) => {
            format!("The server reported an error (HTTP {code}).")
        }
        code => format!("The server returned an unexpected response (HTTP {code})."),
    }
}

fn header_text(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Ask the server for one byte so we can discover range support, size and validators
/// without downloading the body.
pub async fn probe(
    client: &Client,
    url: &str,
    cancel: &CancellationToken,
) -> Result<ProbeInfo, TransferError> {
    let request = client
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .header(RANGE, "bytes=0-0");
    let response = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(TransferError::Cancelled),
        result = request.send() => result.map_err(|error| {
            TransferError::Message(network_error("Could not reach the server", error))
        })?,
    };

    let status = response.status();
    let headers = response.headers().clone();
    let final_url = response.url().to_string();
    let validator = validator_from_headers(&headers);
    let content_disposition_name =
        header_text(&headers, CONTENT_DISPOSITION).and_then(|value| crate::storage::content_disposition_filename(&value));
    // The probe intentionally never consumes the body; dropping the response closes it.
    drop(response);

    let mut info = ProbeInfo {
        final_url,
        content_disposition_name,
        total_bytes: None,
        supports_ranges: false,
        validator,
    };

    match status {
        StatusCode::PARTIAL_CONTENT => {
            let range = header_text(&headers, CONTENT_RANGE).and_then(|value| parse_content_range(&value));
            if let Some(range) = range {
                if range.start == Some(0) {
                    if let Some(total) = range.total {
                        info.total_bytes = Some(total);
                        info.supports_ranges = total > 0;
                    }
                }
            }
            Ok(info)
        }
        StatusCode::OK => {
            info.total_bytes = parse_content_length(&headers);
            Ok(info)
        }
        StatusCode::NO_CONTENT => {
            info.total_bytes = Some(0);
            Ok(info)
        }
        StatusCode::BAD_REQUEST
        | StatusCode::METHOD_NOT_ALLOWED
        | StatusCode::NOT_IMPLEMENTED => {
            // Some servers reject a Range probe instead of ignoring it. Give the plain
            // single-connection request a chance so downloads still work there.
            Ok(info)
        }
        StatusCode::RANGE_NOT_SATISFIABLE => {
            let range = header_text(&headers, CONTENT_RANGE).and_then(|value| parse_content_range(&value));
            if let Some(range) = range {
                if range.start.is_none() && range.total == Some(0) {
                    info.total_bytes = Some(0);
                    info.supports_ranges = true;
                    return Ok(info);
                }
            }
            // Treat an unexpected 416 for `bytes=0-0` as "ranges are not usable" and let
            // the plain GET decide whether the resource is actually downloadable.
            Ok(info)
        }
        other => Err(TransferError::Message(status_error(other))),
    }
}

/// Validate a response to a range request and return the validator advertised by it.
pub fn validate_range_response(
    status: StatusCode,
    headers: &HeaderMap,
    start: u64,
    end: u64,
    total: u64,
    expected_validator: Option<&Validator>,
) -> Result<(), TransferError> {
    match status {
        StatusCode::PARTIAL_CONTENT => {
            let Some(range) = header_text(headers, CONTENT_RANGE)
                .and_then(|value| parse_content_range(&value))
            else {
                return Err(TransferError::Restart(
                    "The server sent an invalid range response.".to_string(),
                ));
            };
            if range.start != Some(start) || range.end != Some(end) || range.total != Some(total) {
                return Err(TransferError::Restart(
                    "The server returned a different range than requested.".to_string(),
                ));
            }
            if let Some(expected) = expected_validator {
                let actual = validator_from_headers(headers);
                let etag_conflict = matches!(
                    (&expected.etag, &actual.etag),
                    (Some(expected_etag), Some(actual_etag)) if expected_etag != actual_etag
                );
                let modified_conflict = expected.etag.is_none()
                    && actual.etag.is_none()
                    && matches!(
                        (&expected.last_modified, &actual.last_modified),
                        (Some(expected_lm), Some(actual_lm)) if expected_lm != actual_lm
                    );
                if etag_conflict || modified_conflict {
                    return Err(TransferError::Restart(
                        "The file changed on the server.".to_string(),
                    ));
                }
            }
            Ok(())
        }
        StatusCode::OK => Err(TransferError::Restart(
            "The server stopped honouring range requests.".to_string(),
        )),
        StatusCode::RANGE_NOT_SATISFIABLE => Err(TransferError::Restart(
            "The server rejected the requested byte range.".to_string(),
        )),
        other if other.is_client_error() || other.is_server_error() => {
            Err(TransferError::Message(status_error(other)))
        }
        other => Err(TransferError::Restart(format!(
            "Unexpected response from the server (HTTP {}).",
            other.as_u16()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn parses_content_ranges() {
        assert_eq!(
            parse_content_range("bytes 0-0/1234"),
            Some(ContentRange {
                start: Some(0),
                end: Some(0),
                total: Some(1234)
            })
        );
        assert_eq!(
            parse_content_range("bytes 100-199/*"),
            Some(ContentRange {
                start: Some(100),
                end: Some(199),
                total: None
            })
        );
        assert_eq!(
            parse_content_range("bytes */0"),
            Some(ContentRange {
                start: None,
                end: None,
                total: Some(0)
            })
        );
        assert_eq!(parse_content_range("bytes 10-5/100"), None);
        assert_eq!(parse_content_range("bytes 0-100/100"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(parse_content_range("bytes nope"), None);
    }

    #[test]
    fn validates_range_responses() {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_RANGE, HeaderValue::from_static("bytes 10-19/100"));
        assert!(validate_range_response(StatusCode::PARTIAL_CONTENT, &headers, 10, 19, 100, None).is_ok());
        assert!(matches!(
            validate_range_response(StatusCode::PARTIAL_CONTENT, &headers, 10, 19, 101, None),
            Err(TransferError::Restart(_))
        ));
        assert!(matches!(
            validate_range_response(StatusCode::OK, &headers, 10, 19, 100, None),
            Err(TransferError::Restart(_))
        ));
        assert!(matches!(
            validate_range_response(StatusCode::NOT_FOUND, &headers, 10, 19, 100, None),
            Err(TransferError::Message(_))
        ));

        let expected = Validator {
            etag: Some("\"old\"".into()),
            last_modified: None,
        };
        headers.insert(ETAG, HeaderValue::from_static("\"new\""));
        headers.insert(CONTENT_RANGE, HeaderValue::from_static("bytes 10-19/100"));
        assert!(matches!(
            validate_range_response(StatusCode::PARTIAL_CONTENT, &headers, 10, 19, 100, Some(&expected)),
            Err(TransferError::Restart(_))
        ));
    }

    #[test]
    fn maps_http_errors_to_readable_messages() {
        assert!(status_error(StatusCode::NOT_FOUND).contains("404"));
        assert!(status_error(StatusCode::TOO_MANY_REQUESTS).contains("429"));
        assert!(status_error(StatusCode::BAD_GATEWAY).contains("502"));
    }
}

/// Browser headers are transient and valid only for the exact URL handed off.
/// Disable redirects on this client so a cookie cannot be forwarded to another URL.
pub fn browser_client(context: &crate::native_protocol::BrowserContext) -> Result<Client, String> {
    use reqwest::header::{HeaderMap, HeaderValue, COOKIE, REFERER, USER_AGENT};
    let mut headers = HeaderMap::new();
    for (name, value) in [(REFERER, &context.referer), (USER_AGENT, &context.user_agent), (COOKIE, &context.cookie)] {
        if let Some(value) = value {
            let mut header = HeaderValue::from_str(value).map_err(|_| "Invalid browser request headers.")?;
            header.set_sensitive(true);
            headers.insert(name, header);
        }
    }
    let redirect = if context.cookie.is_some() || context.referer.is_some() { reqwest::redirect::Policy::none() } else { reqwest::redirect::Policy::limited(10) };
    Client::builder().default_headers(headers).redirect(redirect)
        .connect_timeout(Duration::from_secs(25)).build().map_err(|_| "Could not initialise browser request.".to_string())
}
