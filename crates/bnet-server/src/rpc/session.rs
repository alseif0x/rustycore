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
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use wow_proto::bgs::protocol::Header;
use wow_proto::bgs::protocol::connection::v1::{ConnectRequest, ConnectResponse};
use wow_proto::{RESPONSE_SERVICE_ID, service_hash};

use crate::state::{AccountInfo, AppState};

/// The build variant captured by modern GameUtilities V2 client info.
///
/// TrinityCore keeps this on the BNet session after GetRealmListTicket and
/// passes it unchanged into RealmList::JoinRealm.  Keep the storage private
/// to RpcSession; callers get a copy through the narrow accessors below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClientBuildVariant {
    platform: u32,
    arch: u32,
    kind: u32,
}

impl ClientBuildVariant {
    pub(crate) const fn new(platform: u32, arch: u32, kind: u32) -> Self {
        Self {
            platform,
            arch,
            kind,
        }
    }

    pub(crate) const fn platform(self) -> u32 {
        self.platform
    }

    pub(crate) const fn arch(self) -> u32 {
        self.arch
    }

    pub(crate) const fn kind(self) -> u32 {
        self.kind
    }
}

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
    identity: super::identity::ConnectionIdentity,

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
    /// Modern V2 client build variant captured by RealmListTicket.
    client_build_variant: Option<ClientBuildVariant>,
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
            identity: super::identity::ConnectionIdentity::new(),
            authed: false,
            account_info: None,
            selected_game_account_id: None,
            locale: String::new(),
            os: String::new(),
            build: 0,
            client_build_variant: None,
            timezone_offset: 0,
            ip_country: String::new(),
            client_secret: Vec::new(),
            request_token: 0,
            response_callbacks: HashMap::new(),
        }
    }

    /// Establish the connection identity before serializing the Connect reply.
    pub(super) fn establish_connection(&mut self, request: &ConnectRequest) -> ConnectResponse {
        self.identity.connect(request)
    }

    pub(crate) fn client_build_variant(&self) -> Option<ClientBuildVariant> {
        self.client_build_variant
    }

    pub(crate) fn set_client_build_variant(&mut self, variant: Option<ClientBuildVariant>) {
        self.client_build_variant = variant;
    }

    /// Main session loop — read and dispatch messages.
    pub async fn run(&mut self) -> Result<()> {
        loop {
            // Read 2-byte header length (big-endian)
            let header_len = self
                .stream
                .read_u16()
                .await
                .context("Failed to read header length")? as usize;

            if header_len == 0 || header_len > 65535 {
                bail!("Invalid header length: {header_len}");
            }

            // Read header bytes
            let mut header_buf = vec![0u8; header_len];
            self.stream
                .read_exact(&mut header_buf)
                .await
                .context("Failed to read header")?;

            let header = Header::decode(header_buf.as_slice())
                .context("Failed to decode protobuf header")?;

            // Read payload
            let payload_size = header.size.unwrap_or(0) as usize;
            let mut payload = vec![0u8; payload_size];
            if payload_size > 0 {
                self.stream
                    .read_exact(&mut payload)
                    .await
                    .context("Failed to read payload")?;
            }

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

        if hash == service_hash::AUTHENTICATION_SERVICE_V2 {
            return super::services::authentication_v2::handle(self, method, token, payload).await;
        }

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
            service_hash::ACCOUNT_SERVICE_V2 => {
                super::services::account_v2::handle(self, method, payload).await
            }
            service_hash::GAME_UTILITIES_SERVICE => {
                super::services::game_utilities::handle(self, method, payload).await
            }
            service_hash::GAME_UTILITIES_SERVICE_V2 => {
                super::services::game_utilities::v2::handle(self, method, payload).await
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

        self.send_header_and_payload(header, payload).await
    }

    /// Send a response with status only, no body (matching C# SendResponse(token, status)).
    pub async fn send_response_status(&mut self, token: u32, status: u32) -> Result<()> {
        let header = Header {
            service_id: RESPONSE_SERVICE_ID,
            token,
            status: if status > 0 { Some(status) } else { None },
            ..Default::default()
        };

        self.send_header_and_payload(header, &[]).await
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

        self.send_header_and_payload(header, payload).await
    }

    /// Write header + payload to the stream.
    async fn send_header_and_payload(&mut self, mut header: Header, payload: &[u8]) -> Result<()> {
        // Modern TC Session puts the session CIID on every response and notification.
        // Our 3.4.3 protobuf names wire field 13 `client_id`; its wire role is CIID.
        header.client_id = Some(self.identity.ciid().unwrap_or_default().to_owned());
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
