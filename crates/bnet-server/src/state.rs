//! Shared application state.

use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};
use wow_core::IpLocationStore;
use wow_crypto::BnetSrp6;
use wow_database::{DatabaseError, LoginDatabase, LoginStatements};

use crate::realm::RealmManager;

/// Maximum lifetime of an in-flight REST SRP challenge session.
pub const SRP_SESSION_TTL: Duration = Duration::from_secs(120);
/// Maximum number of concurrent REST SRP challenge sessions tracked in memory.
pub const MAX_SRP_SESSIONS: usize = 4096;

/// Pending REST SRP challenge state stored across HTTP connections.
pub struct BnetRestSrpState {
    pub srp: BnetSrp6,
    pub account_id: u32,
    pub email_normalized: String,
}

struct SrpSessionEntry {
    state: BnetRestSrpState,
    remote_ip: IpAddr,
    created_at: Instant,
}

/// TTL- and capacity-bounded store for pending REST SRP challenge sessions.
pub struct SrpSessionStore {
    entries: Mutex<HashMap<String, SrpSessionEntry>>,
    ttl: Duration,
    max_entries: usize,
}

impl SrpSessionStore {
    pub fn new(ttl: Duration, max_entries: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
            max_entries,
        }
    }

    pub fn insert(&self, token: String, state: BnetRestSrpState, remote_ip: IpAddr) {
        self.insert_at(token, state, remote_ip, Instant::now());
    }

    pub fn take(&self, token: &str, remote_ip: IpAddr) -> Option<BnetRestSrpState> {
        self.take_at(token, remote_ip, Instant::now())
    }

    fn insert_at(&self, token: String, state: BnetRestSrpState, remote_ip: IpAddr, now: Instant) {
        if self.max_entries == 0 {
            return;
        }

        let mut entries = self.entries.lock();
        entries.retain(|_, entry| now.saturating_duration_since(entry.created_at) < self.ttl);

        if entries.len() >= self.max_entries
            && !entries.contains_key(&token)
            && let Some(oldest_key) = entries
                .iter()
                .min_by_key(|(_, entry)| entry.created_at)
                .map(|(key, _)| key.clone())
        {
            entries.remove(&oldest_key);
        }

        entries.insert(
            token,
            SrpSessionEntry {
                state,
                remote_ip,
                created_at: now,
            },
        );
    }

    fn take_at(&self, token: &str, remote_ip: IpAddr, now: Instant) -> Option<BnetRestSrpState> {
        let mut entries = self.entries.lock();
        let entry = entries.get(token)?;
        if now.saturating_duration_since(entry.created_at) >= self.ttl {
            entries.remove(token);
            return None;
        }
        if entry.remote_ip != remote_ip {
            return None;
        }
        entries.remove(token).map(|removed| removed.state)
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.lock().len()
    }
}

impl Default for SrpSessionStore {
    fn default() -> Self {
        Self::new(SRP_SESSION_TTL, MAX_SRP_SESSIONS)
    }
}

/// Shared application state accessible from all handlers.
pub struct AppState {
    /// Login database connection.
    pub login_db: LoginDatabase,
    /// IP location database loaded from `IPLocationFile`.
    pub ip_location: IpLocationStore,

    /// External address for clients (e.g., "example.com").
    pub external_address: String,
    /// Local/loopback address.
    #[allow(dead_code)]
    pub local_address: String,
    /// REST API port.
    pub rest_port: u16,
    /// BNet RPC port.
    pub rpc_port: u16,
    /// Login ticket validity in seconds.
    pub ticket_duration: u64,
    /// Max failed login attempts before ban (0 = disabled).
    pub wrong_pass_max: u32,
    /// Ban duration in seconds after max failed attempts.
    pub wrong_pass_ban_time: u32,
    /// Ban type: 0 = IP, 1 = account.
    pub wrong_pass_ban_type: u32,
    /// Log wrong-password attempts.
    pub wrong_pass_logging: bool,

    /// Realm manager (initialized after construction).
    pub realm_mgr: RwLock<RealmManager>,
    /// Cookie-keyed pending REST SRP sessions.
    pub srp_sessions: SrpSessionStore,
}

impl AppState {
    pub fn new(
        login_db: LoginDatabase,
        ip_location: IpLocationStore,
        external_address: String,
        local_address: String,
        rest_port: u16,
        rpc_port: u16,
        ticket_duration: u64,
        wrong_pass_max: u32,
        wrong_pass_ban_time: u32,
        wrong_pass_ban_type: u32,
        wrong_pass_logging: bool,
    ) -> Self {
        Self {
            login_db,
            ip_location,
            external_address,
            local_address,
            rest_port,
            rpc_port,
            ticket_duration,
            wrong_pass_max,
            wrong_pass_ban_time,
            wrong_pass_ban_type,
            wrong_pass_logging,
            realm_mgr: RwLock::new(RealmManager::new()),
            srp_sessions: SrpSessionStore::default(),
        }
    }

    /// Mirror TrinityCore bnetserver's pre-handshake `LOGIN_SEL_IP_INFO` check.
    ///
    /// C++ first purges expired IP bans, then closes the socket before TLS if
    /// any returned row has a non-zero `banned` column.
    pub async fn remote_ip_is_banned_like_cpp(
        &self,
        remote_ip: &str,
    ) -> Result<bool, DatabaseError> {
        let delete_expired = self.login_db.prepare(LoginStatements::DEL_EXPIRED_IP_BANS);
        if let Err(error) = self.login_db.execute(&delete_expired).await {
            tracing::warn!("Failed to delete expired IP bans before connection check: {error}");
        }

        let mut stmt = self.login_db.prepare(LoginStatements::SEL_IP_INFO);
        stmt.set_string(0, remote_ip);
        let mut result = self.login_db.query(&stmt).await?;

        if result.is_empty() {
            return Ok(false);
        }

        loop {
            if ip_ban_row_is_active_like_cpp(result.try_read::<u64>(0).unwrap_or(0)) {
                return Ok(true);
            }

            if !result.next_row() {
                break;
            }
        }

        Ok(false)
    }
}

fn ip_ban_row_is_active_like_cpp(banned: u64) -> bool {
    banned != 0
}

#[cfg(test)]
mod tests {
    use super::{BnetRestSrpState, SrpSessionStore, ip_ban_row_is_active_like_cpp};
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};
    use wow_crypto::{BnetSrp6, SrpHashFunction, SrpVersion, compute_bnet_verifier, srp_username};

    fn test_srp_state(account_id: u32) -> BnetRestSrpState {
        let email = "TEST@EXAMPLE.COM";
        let username = srp_username(email);
        let salt = [0x11u8; 32];
        let verifier = compute_bnet_verifier(SrpVersion::V1, &username, "PASSWORD", &salt);
        let srp = BnetSrp6::new(
            SrpVersion::V1,
            SrpHashFunction::Sha256,
            &username,
            &salt,
            &verifier,
        );
        BnetRestSrpState {
            srp,
            account_id,
            email_normalized: email.to_string(),
        }
    }

    #[test]
    fn ip_ban_row_matches_cpp_nonzero_gate() {
        assert!(!ip_ban_row_is_active_like_cpp(0));
        assert!(ip_ban_row_is_active_like_cpp(1));
        assert!(ip_ban_row_is_active_like_cpp(u64::MAX));
    }

    #[test]
    fn srp_session_store_expires_entries_after_ttl() {
        let store = SrpSessionStore::new(Duration::from_secs(120), 16);
        let now = Instant::now();
        let ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));

        store.insert_at("tok-1".to_string(), test_srp_state(7), ip, now);
        assert!(
            store
                .take_at("tok-1", ip, now + Duration::from_secs(120))
                .is_none()
        );
        assert_eq!(store.len(), 0);
    }

    #[test]
    fn srp_session_store_caps_max_entries_by_evicting_oldest() {
        let store = SrpSessionStore::new(Duration::from_secs(120), 2);
        let now = Instant::now();
        let ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));

        store.insert_at("tok-1".to_string(), test_srp_state(1), ip, now);
        store.insert_at(
            "tok-2".to_string(),
            test_srp_state(2),
            ip,
            now + Duration::from_secs(1),
        );
        store.insert_at(
            "tok-3".to_string(),
            test_srp_state(3),
            ip,
            now + Duration::from_secs(2),
        );

        assert_eq!(store.len(), 2);
        assert!(
            store
                .take_at("tok-1", ip, now + Duration::from_secs(3))
                .is_none()
        );
        assert_eq!(
            store
                .take_at("tok-2", ip, now + Duration::from_secs(3))
                .map(|s| s.account_id),
            Some(2)
        );
        assert_eq!(
            store
                .take_at("tok-3", ip, now + Duration::from_secs(3))
                .map(|s| s.account_id),
            Some(3)
        );
    }

    #[test]
    fn srp_session_store_binds_sessions_to_remote_ip_and_consumes_once() {
        let store = SrpSessionStore::new(Duration::from_secs(120), 16);
        let now = Instant::now();
        let client_ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));
        let other_ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 11));

        store.insert_at("tok-1".to_string(), test_srp_state(42), client_ip, now);
        assert!(store.take_at("tok-1", other_ip, now).is_none());
        assert_eq!(store.len(), 1);

        let taken = store
            .take_at("tok-1", client_ip, now)
            .expect("matching IP takes session");
        assert_eq!(taken.account_id, 42);
        assert!(store.take_at("tok-1", client_ip, now).is_none());
    }
}

/// BNet account info loaded from the database.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct AccountInfo {
    pub id: u32,
    pub login: String,
    pub is_locked_to_ip: bool,
    pub lock_country: String,
    pub last_ip: String,
    pub failed_logins: u32,
    pub is_banned: bool,
    pub is_permanently_banned: bool,
    pub game_accounts: HashMap<u32, GameAccountInfo>,
}

/// Game account info associated with a BNet account.
#[derive(Debug, Clone)]
pub struct GameAccountInfo {
    pub id: u32,
    pub name: String,
    pub display_name: String,
    pub unban_date: u64,
    pub is_permanently_banned: bool,
    pub is_banned: bool,
    #[allow(dead_code)]
    pub security_level: u8,
    /// Character counts per realm (realm_id → count).
    pub char_counts: HashMap<u32, u8>,
    /// Last played character per sub-region.
    pub last_played_chars: HashMap<String, LastPlayedCharInfo>,
}

/// Last played character info for a sub-region.
#[derive(Debug, Clone)]
pub struct LastPlayedCharInfo {
    pub realm_address: u32,
    pub character_name: String,
    pub character_guid: u64,
    pub last_played_time: u64,
}
