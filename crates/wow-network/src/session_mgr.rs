// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session manager for the ConnectTo flow.
//!
//! When a client clicks "Enter World", the realm socket sends `SMSG_CONNECT_TO`
//! and registers a pending connection here. The client disconnects and reconnects
//! to the instance port. The instance socket validates `AuthContinuedSession`
//! against this manager, then links to the existing session.

use std::time::{Duration, Instant};

use dashmap::DashMap;
use dashmap::mapref::entry::Entry;
use tracing::{debug, warn};

/// Maximum lifetime of an unconsumed pending `ConnectTo` entry.
pub const PENDING_CONNECT_TTL: Duration = Duration::from_secs(30);

/// Information stored for a pending instance connection.
struct PendingEntry {
    /// The ConnectToKey.Raw value the client must present.
    connect_to_key: i64,
    /// Raw session key (40 bytes, NOT hex).
    session_key: Vec<u8>,
    /// Oneshot sender to deliver the instance link to the session.
    instance_link_tx: tokio::sync::oneshot::Sender<InstanceLink>,
    /// Monotonic timestamp when this pending entry was registered.
    created_at: Instant,
}

/// Delivered to the WorldSession when the instance socket is ready.
pub struct InstanceLink {
    /// New send channel — session writes to this, instance socket reads from it.
    pub send_tx: flume::Sender<Vec<u8>>,
    /// Write fence paired with `send_tx`. `None` is accepted only by local
    /// fallback/tests that keep using the already-installed physical socket.
    pub send_write_fence_like_cpp: Option<crate::SocketWriteFenceLikeCpp>,
    /// Packet receiver — session reads decoded packets from the instance socket here.
    /// `None` in fallback mode (direct login on realm socket — keep existing packet_rx).
    pub pkt_rx: Option<flume::Receiver<wow_packet::WorldPacket>>,
}

/// Sign an IPv4 `SMSG_CONNECT_TO` endpoint (`[1u8, ip0, ip1, ip2, ip3]`,
/// address_type = `1`, port) with the server's ConnectTo RSA key.
pub fn sign_connect_to_ipv4(addr: [u8; 4], port: u16) -> [u8; 256] {
    let mut where_buffer = [0u8; 5];
    where_buffer[0] = 1; // IPv4
    where_buffer[1..].copy_from_slice(&addr);
    wow_crypto::rsa_sign::rsa_sign_connect_to(&where_buffer, 1, port)
}

/// Thread-safe manager for pending ConnectTo sessions.
pub struct SessionManager {
    /// Pending connections indexed by account_id.
    pending: DashMap<u32, PendingEntry>,
    /// TTL before an abandoned pending connection expires.
    ttl: Duration,
}

impl Default for SessionManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionManager {
    pub fn new() -> Self {
        Self::with_ttl(PENDING_CONNECT_TTL)
    }

    /// Create a `SessionManager` with a custom pending-entry TTL.
    pub fn with_ttl(ttl: Duration) -> Self {
        Self {
            pending: DashMap::new(),
            ttl,
        }
    }

    fn prune_expired_at(&self, now: Instant) {
        let ttl = self.ttl;
        self.pending
            .retain(|_, entry| now.saturating_duration_since(entry.created_at) < ttl);
    }

    /// Register a pending instance connection after sending ConnectTo.
    ///
    /// Returns a oneshot receiver that the session should poll. When the
    /// instance socket validates AuthContinuedSession, it sends an
    /// `InstanceLink` through this channel.
    pub fn register(
        &self,
        account_id: u32,
        connect_to_key: i64,
        session_key: Vec<u8>,
    ) -> tokio::sync::oneshot::Receiver<InstanceLink> {
        let now = Instant::now();
        self.prune_expired_at(now);

        let (tx, rx) = tokio::sync::oneshot::channel();

        self.pending.insert(
            account_id,
            PendingEntry {
                connect_to_key,
                session_key,
                instance_link_tx: tx,
                created_at: now,
            },
        );

        debug!("Registered pending instance connection for account {account_id}");
        rx
    }

    /// Atomically verify `connect_to_key`, TTL expiry, and a caller-supplied
    /// cryptographic proof against the stored `session_key` BEFORE consuming
    /// the pending entry.
    ///
    /// Failed key or proof checks leave the pending entry intact so
    /// unauthenticated probes cannot evict a legitimate player's `ConnectTo` handoff.
    pub fn validate_and_take_if<F>(
        &self,
        account_id: u32,
        connect_to_key: i64,
        verify_session_key: F,
    ) -> Result<ValidatedSession, SessionMgrError>
    where
        F: FnOnce(&[u8]) -> bool,
    {
        let now = Instant::now();
        let Entry::Occupied(occupied) = self.pending.entry(account_id) else {
            return Err(SessionMgrError::NotFound);
        };

        if now.saturating_duration_since(occupied.get().created_at) >= self.ttl {
            occupied.remove();
            debug!("Expired pending instance connection for account {account_id}");
            return Err(SessionMgrError::Expired);
        }

        if occupied.get().connect_to_key != connect_to_key {
            warn!(
                "ConnectToKey mismatch for account {account_id}: expected {}, got {connect_to_key}",
                occupied.get().connect_to_key
            );
            return Err(SessionMgrError::KeyMismatch);
        }

        if !verify_session_key(&occupied.get().session_key) {
            warn!("AuthContinuedSession digest verification failed for account {account_id}");
            return Err(SessionMgrError::AuthFailed);
        }

        let entry = occupied.remove();
        debug!("Validated instance connection for account {account_id}");
        Ok(ValidatedSession {
            session_key: entry.session_key,
            instance_link_tx: entry.instance_link_tx,
        })
    }

    /// Validate an `AuthContinuedSession` key and consume the pending entry.
    ///
    /// Prefer [`Self::validate_and_take_if`] when validating untrusted network
    /// packets so the HMAC digest is also checked before consuming the entry.
    pub fn validate_and_take(
        &self,
        account_id: u32,
        connect_to_key: i64,
    ) -> Result<ValidatedSession, SessionMgrError> {
        self.validate_and_take_if(account_id, connect_to_key, |_| true)
    }

    /// Remove a pending entry (e.g. on timeout or disconnect).
    pub fn remove(&self, account_id: u32) {
        self.pending.remove(&account_id);
    }
}

/// Returned by `validate_and_take` / `validate_and_take_if` on success.
pub struct ValidatedSession {
    pub session_key: Vec<u8>,
    pub instance_link_tx: tokio::sync::oneshot::Sender<InstanceLink>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMgrError {
    NotFound,
    KeyMismatch,
    AuthFailed,
    Expired,
}

impl std::fmt::Display for SessionMgrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "no pending session found"),
            Self::KeyMismatch => write!(f, "ConnectToKey mismatch"),
            Self::AuthFailed => write!(f, "AuthContinuedSession HMAC digest mismatch"),
            Self::Expired => write!(f, "pending session expired"),
        }
    }
}

impl std::error::Error for SessionMgrError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_validate() {
        let mgr = SessionManager::new();
        let key = 0x1234_5678_9ABC_DEF0_i64;
        let session_key = vec![0xAAu8; 40];

        let _rx = mgr.register(42, key, session_key.clone());

        let result = mgr.validate_and_take(42, key);
        assert!(result.is_ok());

        let validated = result.unwrap();
        assert_eq!(validated.session_key, session_key);
    }

    #[test]
    fn validate_wrong_key() {
        let mgr = SessionManager::new();
        let _rx = mgr.register(42, 100, vec![0u8; 40]);

        let result = mgr.validate_and_take(42, 999);
        assert!(result.is_err());
    }

    #[test]
    fn validate_not_found() {
        let mgr = SessionManager::new();
        let result = mgr.validate_and_take(99, 100);
        assert!(result.is_err());
    }

    #[test]
    fn validate_consumes_entry() {
        let mgr = SessionManager::new();
        let _rx = mgr.register(42, 100, vec![0u8; 40]);

        let _ = mgr.validate_and_take(42, 100);
        // Second attempt should fail
        let result = mgr.validate_and_take(42, 100);
        assert!(result.is_err());
    }

    #[test]
    fn remove_pending() {
        let mgr = SessionManager::new();
        let _rx = mgr.register(42, 100, vec![0u8; 40]);

        mgr.remove(42);
        let result = mgr.validate_and_take(42, 100);
        assert!(result.is_err());
    }

    #[test]
    fn sign_connect_to_ipv4_matches_rsa_sign_connect_to() {
        let addr = [127, 0, 0, 1];
        let port = 8086;
        let expected = wow_crypto::rsa_sign::rsa_sign_connect_to(&[1, 127, 0, 0, 1], 1, port);
        assert_eq!(sign_connect_to_ipv4(addr, port), expected);
    }

    #[test]
    fn failed_connect_to_attempt_does_not_evict_legitimate_pending_entry() {
        let mgr = SessionManager::new();
        let key = 0x1234_5678_9ABC_DEF0_i64;
        let session_key = vec![0xBBu8; 40];
        let _rx = mgr.register(42, key, session_key.clone());

        // Bogus ConnectToKey must fail without removing the pending entry.
        assert_eq!(
            mgr.validate_and_take_if(42, key ^ 1, |_| true).err(),
            Some(SessionMgrError::KeyMismatch)
        );

        // Matching ConnectToKey with invalid HMAC proof must also keep the entry intact.
        assert_eq!(
            mgr.validate_and_take_if(42, key, |_| false).err(),
            Some(SessionMgrError::AuthFailed)
        );

        // Legitimate client still succeeds and consumes the entry.
        let validated = mgr
            .validate_and_take_if(42, key, |stored| stored == session_key.as_slice())
            .expect("legitimate pending entry must survive failed probes");
        assert_eq!(validated.session_key, session_key);

        // Replay after legitimate consumption is rejected.
        assert_eq!(
            mgr.validate_and_take_if(42, key, |_| true).err(),
            Some(SessionMgrError::NotFound)
        );
    }

    #[test]
    fn expired_connect_to_entry_is_rejected_and_removed() {
        let mgr = SessionManager::with_ttl(Duration::ZERO);
        let _rx = mgr.register(77, 1234, vec![0xCCu8; 40]);

        assert_eq!(
            mgr.validate_and_take_if(77, 1234, |_| true).err(),
            Some(SessionMgrError::Expired)
        );
        assert_eq!(
            mgr.validate_and_take_if(77, 1234, |_| true).err(),
            Some(SessionMgrError::NotFound)
        );
    }
}
