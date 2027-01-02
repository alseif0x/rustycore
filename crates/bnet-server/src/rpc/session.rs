//! BNet RPC session — binary protobuf framing over TLS.
//!
//! Protocol:
//! ```text
//! [2 bytes: header length (big-endian)]
//! [header: protobuf Header message]
//! [payload: protobuf message of header.size bytes]
//! ```

use anyhow::{Context, Result, bail};
use prost::Message;
use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use wow_proto::bgs::protocol::Header;
use wow_proto::{RESPONSE_SERVICE_ID, service_hash};

use crate::state::{AccountInfo, AppState};

/// Maximum BNet RPC frame payload size allowed before allocation (1 MiB).
pub const MAX_RPC_PAYLOAD_SIZE: usize = 1_048_576;
/// Pre-authentication read timeout for BNet RPC frames.
pub const RPC_PRE_AUTH_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Service handler error that should be returned as a BNet RPC status code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RpcStatusError {
    status: u32,
}

impl RpcStatusError {
    pub const fn new(status: u32) -> Self {
        Self { status }
    }

    pub const fn status(self) -> u32 {
        self.status
    }
}

impl fmt::Display for RpcStatusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BNet RPC status {}", self.status)
    }
}

impl std::error::Error for RpcStatusError {}

/// A single BNet RPC session, generic over the stream type.
///
/// `S` is typically `TlsStream<TcpStream>` for production or `TcpStream` for testing.
pub struct RpcSession<S> {
    stream: S,
    addr: SocketAddr,
    state: Arc<AppState>,

    /// Whether authentication is complete.
    pub authed: bool,
    /// Account info (populated after VerifyWebCredentials).
    pub account_info: Option<AccountInfo>,
    /// Game account selected by RealmListTicketIdentity, matching TC _gameAccountInfo.
    pub selected_game_account_id: Option<u32>,
    /// Client locale.
    pub locale: String,
    /// Client OS/platform.
    pub os: String,
    /// Client build number.
    pub build: u32,
    /// Timezone offset.
    pub timezone_offset: i32,
    /// Client IP country.
    pub ip_country: String,
    /// Client secret (32 bytes) for realm list ticket.
    pub client_secret: Vec<u8>,
    /// Auto-incrementing token for server-initiated requests.
    request_token: u32,
    /// Pending response callbacks (token → handler).
    #[allow(clippy::type_complexity)]
    response_callbacks: HashMap<u32, Box<dyn FnOnce(&[u8]) + Send>>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> RpcSession<S> {
    pub fn new(stream: S, addr: SocketAddr, state: Arc<AppState>) -> Self {
        Self {
            stream,
            addr,
            state,
            authed: false,
            account_info: None,
            selected_game_account_id: None,
            locale: String::new(),
            os: String::new(),
            build: 0,
            timezone_offset: 0,
            ip_country: String::new(),
            client_secret: Vec::new(),
            request_token: 0,
            response_callbacks: HashMap::new(),
        }
    }

    /// Main session loop — read and dispatch messages.
    pub async fn run(&mut self) -> Result<()> {
        loop {
            let read_timeout = if self.authed {
                None
            } else {
                Some(RPC_PRE_AUTH_READ_TIMEOUT)
            };
            let (header_buf, header, payload) =
                read_rpc_frame(&mut self.stream, read_timeout).await?;
            let header_len = header_buf.len();
            let payload_size = payload.len();

            // Log every incoming message with hex
            let header_hex = header_buf
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<Vec<_>>()
                .join("-");
            tracing::debug!(
                "[BNET-RECV] service_id={} service_hash=0x{:08X} method={} token={} \
                 HasSize={} Size={} HasStatus={} Status={} \
                 header_len={} header_hex={}",
                header.service_id,
                header.service_hash.unwrap_or(0),
                header.method_id.unwrap_or(0),
                header.token,
                header.size.is_some(),
                payload_size,
                header.status.is_some(),
                header.status.unwrap_or(0),
                header_len,
                header_hex,
            );

            // Dispatch
            if header.service_id == RESPONSE_SERVICE_ID {
                // Response to a server-initiated request
                tracing::debug!(
                    "RPC: client response for token {} (status={:?})",
                    header.token,
                    header.status
                );
                if let Some(callback) = self.response_callbacks.remove(&header.token) {
                    callback(&payload);
                }
            } else if header.service_hash.unwrap_or(0) != 0 {
                // Client request — dispatch to service handler
                self.dispatch_request(&header, &payload).await?;
            }
        }
    }

    /// Dispatch a client request to the appropriate service handler.
    async fn dispatch_request(&mut self, header: &Header, payload: &[u8]) -> Result<()> {
        let hash = header.service_hash.unwrap_or(0);
        let method = header.method_id.unwrap_or(0);
        let token = header.token;

        let result = match hash {
            service_hash::CONNECTION_SERVICE => {
                super::services::connection::handle(self, method, payload).await
            }
            service_hash::AUTHENTICATION_SERVICE => {
                super::services::authentication::handle(self, method, payload).await
            }
            service_hash::ACCOUNT_SERVICE => {
                super::services::account::handle(self, method, payload).await
            }
            service_hash::GAME_UTILITIES_SERVICE => {
                super::services::game_utilities::handle(self, method, payload).await
            }
            _ => {
                tracing::warn!("Unknown service hash {hash:#010x} method {method}");
                Err(anyhow::anyhow!("Unknown service"))
            }
        };

        match result {
            Ok(Some(response_bytes)) => {
                self.send_response(token, 0, &response_bytes).await?;
            }
            Ok(None) => {
                // C# sends an empty message body with Size=0 explicitly set
                self.send_response(token, 0, &[]).await?;
            }
            Err(e) => {
                tracing::debug!("Service {hash:#010x}:{method} error: {e}");
                let status = e
                    .downcast_ref::<RpcStatusError>()
                    .map(|error| error.status())
                    .unwrap_or(1);
                self.send_response_status(token, status).await?;
            }
        }
        Ok(())
    }

    /// Send a response with a payload (Size always set, matching C# SendResponse(token, message)).
    pub async fn send_response(&mut self, token: u32, status: u32, payload: &[u8]) -> Result<()> {
        let header = Header {
            service_id: RESPONSE_SERVICE_ID,
            token,
            status: if status > 0 { Some(status) } else { None },
            size: Some(payload.len() as u32),
            ..Default::default()
        };

        self.send_header_and_payload(&header, payload).await
    }

    /// Send a response with status only, no body (matching C# SendResponse(token, status)).
    pub async fn send_response_status(&mut self, token: u32, status: u32) -> Result<()> {
        let header = Header {
            service_id: RESPONSE_SERVICE_ID,
            token,
            status: if status > 0 { Some(status) } else { None },
            ..Default::default()
        };

        self.send_header_and_payload(&header, &[]).await
    }

    /// Send a server-initiated request to the client.
    pub async fn send_request(
        &mut self,
        service_hash: u32,
        method_id: u32,
        payload: &[u8],
    ) -> Result<()> {
        let token = self.request_token;
        self.request_token += 1;

        let header = Header {
            service_id: 0,
            service_hash: Some(service_hash),
            method_id: Some(method_id),
            token,
            size: if payload.is_empty() {
                None
            } else {
                Some(payload.len() as u32)
            },
            ..Default::default()
        };

        self.send_header_and_payload(&header, payload).await
    }

    /// Write header + payload to the stream.
    async fn send_header_and_payload(&mut self, header: &Header, payload: &[u8]) -> Result<()> {
        let header_bytes = header.encode_to_vec();
        let header_len = header_bytes.len() as u16;

        // Build complete frame for logging
        let mut frame = Vec::with_capacity(2 + header_bytes.len() + payload.len());
        frame.extend_from_slice(&header_len.to_be_bytes());
        frame.extend_from_slice(&header_bytes);
        frame.extend_from_slice(payload);

        let header_hex = header_bytes
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join("-");
        let frame_hex = frame
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join("-");

        tracing::debug!(
            "[BNET-SEND] service_id={} service_hash=0x{:08X} method={} token={} \
             HasStatus={} Status={} HasSize={} Size={} \
             header_bytes={} payload_bytes={} total_frame={} \
             header_hex={} frame_hex={}",
            header.service_id,
            header.service_hash.unwrap_or(0),
            header.method_id.unwrap_or(0),
            header.token,
            header.status.is_some(),
            header.status.unwrap_or(0),
            header.size.is_some(),
            header.size.unwrap_or(0),
            header_bytes.len(),
            payload.len(),
            frame.len(),
            header_hex,
            frame_hex,
        );

        // Write complete frame
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Get a reference to the shared app state.
    pub fn state(&self) -> &AppState {
        &self.state
    }

    /// Get the client address.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

async fn read_rpc_frame<S>(
    stream: &mut S,
    read_timeout: Option<Duration>,
) -> Result<(Vec<u8>, Header, Vec<u8>)>
where
    S: AsyncRead + Unpin,
{
    match read_timeout {
        Some(timeout) => tokio::time::timeout(timeout, read_rpc_frame_inner(stream))
            .await
            .context("Timed out waiting for pre-auth RPC frame")?,
        None => read_rpc_frame_inner(stream).await,
    }
}

async fn read_rpc_frame_inner<S>(stream: &mut S) -> Result<(Vec<u8>, Header, Vec<u8>)>
where
    S: AsyncRead + Unpin,
{
    // Read 2-byte header length (big-endian)
    let header_len = usize::from(
        stream
            .read_u16()
            .await
            .context("Failed to read header length")?,
    );
    if header_len == 0 {
        bail!("Invalid header length: {header_len}");
    }

    // Read header bytes
    let mut header_buf = vec![0u8; header_len];
    stream
        .read_exact(&mut header_buf)
        .await
        .context("Failed to read header")?;

    let header =
        Header::decode(header_buf.as_slice()).context("Failed to decode protobuf header")?;

    // Enforce payload size cap BEFORE allocating
    let payload_size = header.size.unwrap_or(0) as usize;
    if payload_size > MAX_RPC_PAYLOAD_SIZE {
        bail!(
            "RPC payload size {payload_size} exceeds maximum allowed ({MAX_RPC_PAYLOAD_SIZE} bytes)"
        );
    }

    let mut payload = vec![0u8; payload_size];
    if payload_size > 0 {
        stream
            .read_exact(&mut payload)
            .await
            .context("Failed to read payload")?;
    }

    Ok((header_buf, header, payload))
}

#[cfg(test)]
mod tests {
    use super::{MAX_RPC_PAYLOAD_SIZE, read_rpc_frame};
    use prost::Message;
    use std::time::Duration;
    use wow_proto::bgs::protocol::Header;

    fn encode_frame(header: &Header, payload: &[u8]) -> Vec<u8> {
        let header_bytes = header.encode_to_vec();
        let header_len = header_bytes.len() as u16;
        let mut frame = Vec::with_capacity(2 + header_bytes.len() + payload.len());
        frame.extend_from_slice(&header_len.to_be_bytes());
        frame.extend_from_slice(&header_bytes);
        frame.extend_from_slice(payload);
        frame
    }

    #[tokio::test]
    async fn read_rpc_frame_rejects_oversized_payload_before_allocating() {
        for oversized in [MAX_RPC_PAYLOAD_SIZE as u32 + 1, u32::MAX] {
            let header = Header {
                service_id: 0,
                token: 1,
                size: Some(oversized),
                ..Default::default()
            };
            let frame = encode_frame(&header, &[]);
            let mut cursor = frame.as_slice();
            let err = read_rpc_frame(&mut cursor, Some(Duration::from_secs(5)))
                .await
                .expect_err("oversized RPC header.size must be rejected");
            assert!(err.to_string().contains("exceeds maximum allowed"));
        }
    }

    #[tokio::test]
    async fn read_rpc_frame_times_out_when_pre_auth_peer_stalls() {
        let (mut server, _client) = tokio::io::duplex(64);
        let err = read_rpc_frame(&mut server, Some(Duration::from_millis(20)))
            .await
            .expect_err("stalled pre-auth stream must time out");
        assert!(err.to_string().contains("Timed out"));
    }

    #[tokio::test]
    async fn read_rpc_frame_accepts_valid_frame_within_limit() {
        let payload = b"hello-rpc";
        let header = Header {
            service_id: 0,
            service_hash: Some(0x1234_5678),
            method_id: Some(1),
            token: 7,
            size: Some(payload.len() as u32),
            ..Default::default()
        };
        let frame = encode_frame(&header, payload);
        let mut cursor = frame.as_slice();
        let (_raw_hdr, decoded, decoded_payload) =
            read_rpc_frame(&mut cursor, Some(Duration::from_secs(5)))
                .await
                .expect("valid RPC frame");
        assert_eq!(decoded.token, 7);
        assert_eq!(decoded_payload, payload);
    }
}
