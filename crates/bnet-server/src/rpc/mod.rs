//! BNet RPC session layer.
//!
//! Handles TLS connections with binary protobuf framing on port 1119.

pub mod services;
pub mod session;

use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio_rustls::TlsAcceptor;

use crate::state::AppState;

/// Maximum concurrent BNet RPC connections accepted by `bnet-server`.
pub const MAX_CONCURRENT_RPC_CONNECTIONS: usize = 512;
/// Timeout for BNet RPC TLS handshakes.
pub const RPC_TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(50);

/// Accept loop for BNet RPC connections with TLS.
pub async fn accept_loop(listener: TcpListener, state: Arc<AppState>, tls_acceptor: TlsAcceptor) {
    let conn_limit = Arc::new(Semaphore::new(MAX_CONCURRENT_RPC_CONNECTIONS));

    loop {
        match listener.accept().await {
            Ok((stream, addr)) => {
                let Ok(permit) = Arc::clone(&conn_limit).try_acquire_owned() else {
                    tracing::warn!(
                        "RPC: connection limit reached ({MAX_CONCURRENT_RPC_CONNECTIONS}), dropping {addr}"
                    );
                    continue;
                };
                tracing::debug!("New RPC connection from {addr}");
                let state = Arc::clone(&state);
                let acceptor = tls_acceptor.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    match state
                        .remote_ip_is_banned_like_cpp(&addr.ip().to_string())
                        .await
                    {
                        Ok(true) => {
                            tracing::debug!("{addr} tried to log in using banned IP");
                            return;
                        }
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(
                                "Failed to check RPC banned IP status for {addr}: {error}"
                            );
                        }
                    }

                    // TLS handshake with bounded pre-auth timeout
                    let tls_stream = match tokio::time::timeout(
                        RPC_TLS_HANDSHAKE_TIMEOUT,
                        acceptor.accept(stream),
                    )
                    .await
                    {
                        Ok(Ok(s)) => s,
                        Ok(Err(e)) => {
                            tracing::debug!("TLS handshake failed for {addr}: {e}");
                            return;
                        }
                        Err(_) => {
                            tracing::debug!("TLS handshake timed out for {addr}");
                            return;
                        }
                    };
                    let mut session = session::RpcSession::new(tls_stream, addr, state);
                    if let Err(e) = session.run().await {
                        tracing::debug!("RPC session {addr} ended: {e}");
                    }
                });
            }
            Err(e) => {
                tracing::error!("Failed to accept RPC connection: {e}");
                tokio::time::sleep(ACCEPT_ERROR_BACKOFF).await;
            }
        }
    }
}
