//! REST API for BNet login — raw HTTP implementation.
//!
//! Uses raw HTTP over TLS to match C#'s SslStream behavior exactly.
//! Hyper/axum sends TLS CloseNotify after responses, which the WoW 3.4.3
//! client interprets as an error. This raw implementation keeps the TLS
//! connection open after writing the response, matching C#'s behavior.
//!
//! Endpoints:
//! - `GET  /bnetserver/login/`       — Login form definition
//! - `POST /bnetserver/login/`       — Authenticate with credentials
//! - `POST /bnetserver/login/srp/`   — SRP challenge request
//! - `GET  /bnetserver/gameAccounts/` — List game accounts
//! - `GET  /bnetserver/portal/`      — Get BNet RPC address
//! - `POST /bnetserver/refreshLoginTicket/` — Refresh login ticket

pub mod handlers;
pub mod types;

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::Notify;

use crate::state::AppState;

/// Maximum concurrent REST TLS connections accepted by `bnet-server`.
pub const MAX_CONCURRENT_REST_CONNECTIONS: usize = 256;
/// Timeout for REST TLS handshakes.
pub const REST_TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout for reading an incoming HTTP request on a REST connection.
pub const REST_READ_TIMEOUT: Duration = Duration::from_secs(15);
/// Bounded grace wait after sending a response so WoW clients can close TLS cleanly
/// without enabling Slowloris keep-alive pinning.
pub const REST_POST_RESPONSE_WAIT_TIMEOUT: Duration = Duration::from_secs(2);
/// Maximum length of a single HTTP request or header line (8 KiB).
pub const MAX_HTTP_LINE_BYTES: usize = 8 * 1024;
/// Maximum number of HTTP headers accepted per request.
pub const MAX_HTTP_HEADERS: usize = 64;
/// Maximum HTTP request body size (64 KiB).
pub const MAX_HTTP_BODY_BYTES: usize = 64 * 1024;
const MAX_REQUESTS_PER_CONNECTION: usize = 16;

/// HTTP response to be written to the stream.
pub struct HttpResponse {
    pub status_code: u16,
    pub status_text: &'static str,
    /// Handler-specific headers (Set-Cookie, Content-Type, etc.).
    /// Content-Length and Connection are added automatically.
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

/// Tracks REST requests that have been read and are still producing/writing a response.
///
/// The raw REST connection may stay open waiting for the client after a response;
/// that idle wait is not counted as in-flight work, matching the shutdown goal of
/// letting active responses finish without waiting forever for keep-alive clients.
#[derive(Clone, Debug)]
pub struct RestDrain {
    inner: Arc<RestDrainInner>,
}

#[derive(Debug, Default)]
struct RestDrainInner {
    shutting_down: AtomicBool,
    in_flight: AtomicUsize,
    idle: Notify,
}

impl RestDrain {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RestDrainInner::default()),
        }
    }

    pub fn begin_shutdown(&self) {
        self.inner.shutting_down.store(true, Ordering::SeqCst);
        self.inner.idle.notify_waiters();
    }

    pub fn is_shutting_down(&self) -> bool {
        self.inner.shutting_down.load(Ordering::SeqCst)
    }

    pub fn in_flight(&self) -> usize {
        self.inner.in_flight.load(Ordering::SeqCst)
    }

    fn begin_request(&self) -> Option<RestRequestGuard> {
        if self.is_shutting_down() {
            return None;
        }

        self.inner.in_flight.fetch_add(1, Ordering::SeqCst);
        if self.is_shutting_down() {
            self.finish_request();
            return None;
        }

        Some(RestRequestGuard {
            drain: self.clone(),
        })
    }

    fn finish_request(&self) {
        if self.inner.in_flight.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.inner.idle.notify_waiters();
        }
    }

    pub async fn wait_for_idle(&self) {
        loop {
            if self.in_flight() == 0 {
                return;
            }

            self.inner.idle.notified().await;
        }
    }
}

impl Default for RestDrain {
    fn default() -> Self {
        Self::new()
    }
}

struct RestRequestGuard {
    drain: RestDrain,
}

impl Drop for RestRequestGuard {
    fn drop(&mut self) {
        self.drain.finish_request();
    }
}

/// Handle a single REST (HTTPS) connection using raw HTTP.
///
/// After writing the response, the server waits briefly for the client to
/// close TLS (avoiding premature `CloseNotify` that WoW 3.4.3 treats as an
/// error) while bounding idle wait time to prevent Slowloris FD exhaustion.
pub async fn handle_rest_connection<S>(
    stream: S,
    state: Arc<AppState>,
    addr: std::net::SocketAddr,
    drain: RestDrain,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut buf_stream = BufReader::new(stream);
    let mut connection_state = handlers::RestConnectionState::default();
    let mut requests_handled = 0usize;

    loop {
        if drain.is_shutting_down() {
            tracing::debug!("REST: closing idle connection from {addr} during shutdown");
            return;
        }
        if requests_handled >= MAX_REQUESTS_PER_CONNECTION {
            tracing::debug!(
                "REST: closing connection from {addr} after {requests_handled} requests"
            );
            return;
        }

        let read_timeout = if requests_handled == 0 {
            REST_READ_TIMEOUT
        } else {
            REST_POST_RESPONSE_WAIT_TIMEOUT
        };

        // Read the HTTP request with strict size and timeout bounds
        let request =
            match tokio::time::timeout(read_timeout, read_http_request(&mut buf_stream)).await {
                Ok(Ok(req)) => req,
                Ok(Err(error)) => {
                    handle_http_read_error(buf_stream.get_mut(), addr, error).await;
                    return;
                }
                Err(_) => {
                    tracing::debug!("REST: read timed out from {addr}");
                    return;
                }
            };
        let Some(_request_guard) = drain.begin_request() else {
            tracing::debug!("REST: refusing request from {addr} during shutdown");
            return;
        };

        tracing::info!("REST {} {} (from {addr})", request.method, request.path);
        for (name, value) in &request.headers {
            let logged_value = if name == "authorization" || name == "cookie" {
                "***"
            } else {
                value.as_str()
            };
            tracing::debug!("  Header: {name}: {logged_value}");
        }

        // Route to handler
        let response = handlers::route(
            &state,
            &request.method,
            &request.path,
            &request.headers,
            request.body.as_deref(),
            addr.ip(),
            &mut connection_state,
        )
        .await;

        let body_len = response.body.len();
        tracing::info!(
            "REST {} {} -> {} ({body_len} bytes body)",
            request.method,
            request.path,
            response.status_code
        );

        if let Err(e) = write_http_response(buf_stream.get_mut(), &response).await {
            tracing::debug!("REST: write failed for {addr}: {e}");
            return;
        }

        requests_handled += 1;
    }
}

async fn handle_http_read_error<W>(writer: &mut W, addr: std::net::SocketAddr, error: HttpReadError)
where
    W: AsyncWrite + Unpin,
{
    match error {
        HttpReadError::Eof => {
            tracing::debug!("REST: connection from {addr} closed by client");
        }
        HttpReadError::PayloadTooLarge => {
            tracing::warn!("REST: rejecting oversized payload from {addr}");
            let response = HttpResponse {
                status_code: 413,
                status_text: "Payload Too Large",
                headers: vec![("Content-Type", "text/plain".to_string())],
                body: "Payload Too Large".to_string(),
            };
            let _ = write_http_response(writer, &response).await;
        }
        HttpReadError::LineTooLong
        | HttpReadError::TooManyHeaders
        | HttpReadError::InvalidUtf8
        | HttpReadError::MalformedRequestLine
        | HttpReadError::InvalidContentLength => {
            tracing::warn!("REST: rejecting malformed HTTP request from {addr}");
            let response = HttpResponse {
                status_code: 400,
                status_text: "Bad Request",
                headers: vec![("Content-Type", "text/plain".to_string())],
                body: "Bad Request".to_string(),
            };
            let _ = write_http_response(writer, &response).await;
        }
        HttpReadError::Io(e) => {
            tracing::debug!("REST: read error from {addr}: {e}");
        }
    }
}

async fn write_http_response<W>(writer: &mut W, response: &HttpResponse) -> std::io::Result<()>
where
    W: AsyncWrite + Unpin,
{
    // Build raw HTTP response matching C# header format:
    //   Content-Length, Connection: close, [handler headers], then body
    let body_len = response.body.len();
    let mut resp_text = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {body_len}\r\nConnection: close\r\n",
        response.status_code, response.status_text
    );
    for (name, value) in &response.headers {
        let _ = write!(resp_text, "{name}: {value}\r\n");
    }
    resp_text.push_str("\r\n");
    resp_text.push_str(&response.body);

    writer.write_all(resp_text.as_bytes()).await?;
    writer.flush().await
}

/// Parsed HTTP request.
#[derive(Debug)]
struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Option<Vec<u8>>,
}

#[derive(Debug)]
enum HttpReadError {
    Eof,
    Io(std::io::Error),
    LineTooLong,
    TooManyHeaders,
    InvalidUtf8,
    MalformedRequestLine,
    InvalidContentLength,
    PayloadTooLarge,
}

async fn read_bounded_line<R>(
    reader: &mut BufReader<R>,
    max_len: usize,
) -> Result<Option<String>, HttpReadError>
where
    R: AsyncRead + Unpin,
{
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf().await.map_err(HttpReadError::Io)?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }

        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            let take_len = newline_pos + 1;
            if buf.len().saturating_add(take_len) > max_len {
                reader.consume(take_len);
                return Err(HttpReadError::LineTooLong);
            }
            buf.extend_from_slice(&available[..take_len]);
            reader.consume(take_len);
            break;
        }

        let chunk_len = available.len();
        if buf.len().saturating_add(chunk_len) > max_len {
            reader.consume(chunk_len);
            return Err(HttpReadError::LineTooLong);
        }
        buf.extend_from_slice(available);
        reader.consume(chunk_len);
    }

    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| HttpReadError::InvalidUtf8)
}

/// Read a complete HTTP request (request line + headers + optional body)
/// enforcing line length, header count, and `Content-Length` caps before allocating.
async fn read_http_request<R>(reader: &mut BufReader<R>) -> Result<HttpRequest, HttpReadError>
where
    R: AsyncRead + Unpin,
{
    // Read request line (e.g., "GET /bnetserver/login/ HTTP/1.1\r\n")
    let Some(request_line) = read_bounded_line(reader, MAX_HTTP_LINE_BYTES).await? else {
        return Err(HttpReadError::Eof);
    };

    let request_line = request_line.trim();
    if request_line.is_empty() {
        return Err(HttpReadError::MalformedRequestLine);
    }

    // Parse "METHOD /path HTTP/1.1"
    let parts: Vec<&str> = request_line.splitn(3, ' ').collect();
    if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
        tracing::warn!("REST: malformed request line: {request_line}");
        return Err(HttpReadError::MalformedRequestLine);
    }
    let method = parts[0].to_string();
    let path = parts[1].to_string();

    // Read headers until empty line
    let mut headers: HashMap<String, String> = HashMap::new();
    let mut content_length: Option<usize> = None;
    let mut header_count: usize = 0;
    loop {
        let Some(line) = read_bounded_line(reader, MAX_HTTP_LINE_BYTES).await? else {
            return Err(HttpReadError::Eof);
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break; // End of headers
        }
        header_count += 1;
        if header_count > MAX_HTTP_HEADERS {
            return Err(HttpReadError::TooManyHeaders);
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            let name_lower = name.trim().to_ascii_lowercase();
            let value_trimmed = value.trim().to_string();
            if name_lower == "content-length" {
                let parsed = value_trimmed
                    .parse::<usize>()
                    .map_err(|_| HttpReadError::InvalidContentLength)?;
                if let Some(existing) = content_length
                    && existing != parsed
                {
                    return Err(HttpReadError::InvalidContentLength);
                }
                if parsed > MAX_HTTP_BODY_BYTES {
                    return Err(HttpReadError::PayloadTooLarge);
                }
                content_length = Some(parsed);
            }
            if name_lower == "cookie" {
                headers
                    .entry(name_lower)
                    .and_modify(|existing| {
                        existing.push_str("; ");
                        existing.push_str(&value_trimmed);
                    })
                    .or_insert(value_trimmed);
            } else {
                headers.insert(name_lower, value_trimmed);
            }
        }
    }

    // Read body if Content-Length > 0 (already capped to MAX_HTTP_BODY_BYTES)
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_HTTP_BODY_BYTES {
        return Err(HttpReadError::PayloadTooLarge);
    }

    let body = if content_length > 0 {
        let mut buf = vec![0u8; content_length];
        reader
            .read_exact(&mut buf)
            .await
            .map_err(HttpReadError::Io)?;
        Some(buf)
    } else {
        None
    };

    Ok(HttpRequest {
        method,
        path,
        headers,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        HttpReadError, MAX_HTTP_BODY_BYTES, MAX_HTTP_HEADERS, MAX_HTTP_LINE_BYTES, RestDrain,
        read_http_request,
    };
    use std::fmt::Write as _;
    use tokio::io::BufReader;

    #[test]
    fn rest_drain_rejects_new_requests_after_shutdown_like_cpp_stop_accepting() {
        let drain = RestDrain::new();

        let guard = drain.begin_request().expect("request before shutdown");
        assert_eq!(drain.in_flight(), 1);

        drain.begin_shutdown();
        assert!(drain.begin_request().is_none());
        assert_eq!(drain.in_flight(), 1);

        drop(guard);
        assert_eq!(drain.in_flight(), 0);
    }

    #[tokio::test]
    async fn rest_drain_waits_until_active_request_finishes() {
        let drain = RestDrain::new();
        let guard = drain.begin_request().expect("request before shutdown");

        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), drain.wait_for_idle())
                .await
                .is_err()
        );

        drop(guard);
        tokio::time::timeout(std::time::Duration::from_millis(10), drain.wait_for_idle())
            .await
            .expect("drain should complete");
    }

    #[tokio::test]
    async fn read_http_request_rejects_oversized_content_length_before_allocating() {
        let huge = b"POST /bnetserver/login/ HTTP/1.1\r\nContent-Length: 999999999999999\r\n\r\n";
        let mut reader = BufReader::new(&huge[..]);
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::PayloadTooLarge)
        ));

        let just_over = format!(
            "POST /bnetserver/login/ HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            MAX_HTTP_BODY_BYTES + 1
        );
        let mut reader = BufReader::new(just_over.as_bytes());
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::PayloadTooLarge)
        ));
    }

    #[tokio::test]
    async fn read_http_request_rejects_oversized_line_and_header_count() {
        let long_path = "a".repeat(MAX_HTTP_LINE_BYTES + 16);
        let raw_line = format!("GET /{long_path} HTTP/1.1\r\n\r\n");
        let mut reader = BufReader::new(raw_line.as_bytes());
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::LineTooLong)
        ));

        let mut many_headers = String::from("GET /bnetserver/login/ HTTP/1.1\r\n");
        for i in 0..=MAX_HTTP_HEADERS {
            let _ = write!(many_headers, "X-H-{i}: value\r\n");
        }
        many_headers.push_str("\r\n");
        let mut reader = BufReader::new(many_headers.as_bytes());
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::TooManyHeaders)
        ));
    }

    #[tokio::test]
    async fn read_http_request_rejects_invalid_and_conflicting_content_length() {
        let invalid = b"POST /bnetserver/login/ HTTP/1.1\r\nContent-Length: nope\r\n\r\n";
        let mut reader = BufReader::new(&invalid[..]);
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::InvalidContentLength)
        ));

        let conflicting = b"POST /bnetserver/login/ HTTP/1.1\r\nContent-Length: 4\r\nContent-Length: 8\r\n\r\n1234";
        let mut reader = BufReader::new(&conflicting[..]);
        assert!(matches!(
            read_http_request(&mut reader).await,
            Err(HttpReadError::InvalidContentLength)
        ));
    }

    #[tokio::test]
    async fn read_http_request_parses_valid_request_and_merges_cookies() {
        let raw = b"POST /bnetserver/login/ HTTP/1.1\r\nCookie: a=1\r\nCookie: JSESSIONID=ABC\r\nContent-Length: 2\r\n\r\n{}";
        let mut reader = BufReader::new(&raw[..]);
        let req = read_http_request(&mut reader).await.expect("valid request");
        assert_eq!(req.method, "POST");
        assert_eq!(req.path, "/bnetserver/login/");
        assert_eq!(
            req.headers.get("cookie").map(String::as_str),
            Some("a=1; JSESSIONID=ABC")
        );
        assert_eq!(req.body.as_deref(), Some(&b"{}"[..]));
    }
}
