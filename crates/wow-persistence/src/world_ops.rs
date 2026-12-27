// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free durable persistence port for world operations maintenance and GM
//! account inspection (uptime updates, autobroadcasts, log/character cleanup,
//! `.mutehistory`, and `.pinfo`, Wave P2.235 / `#48`).

use crate::{PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp};

/// One `auth.autobroadcast` definition (`World::LoadAutobroadcasts`, `World.cpp:2537-2563`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutobroadcastRowLikeCpp {
    pub id: u8,
    pub weight: u8,
    pub text: String,
}

/// One `auth.account_muted` history entry (`HandleMuteHistoryHelper`, `cs_misc.cpp:2163-2192`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountMuteHistoryRowLikeCpp {
    pub mute_date_unix: i64,
    pub mute_time_minutes: u32,
    pub reason: String,
    pub muted_by: String,
}

/// Account metadata returned for `.pinfo` (`LOGIN_SEL_PINFO` + `LOGIN_SEL_PINFO_BANS`,
/// `cs_misc.cpp:1766-1832`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountPinfoRowLikeCpp {
    pub username: String,
    pub security_level: u8,
    pub email: String,
    pub last_ip: String,
    pub last_login: String,
    pub mute_time: i64,
    pub mute_reason: String,
    pub mute_by: String,
    pub failed_logins: u32,
    pub locked: bool,
    pub os: String,
    pub active_ban_summary: Option<String>,
}

/// Durable persistence capability for periodic world operations and GM account
/// inspection queries against `auth` and `characters`.
pub trait WorldOpsPersistencePortLikeCpp: Send + Sync {
    /// Update `auth.uptime` (`LOGIN_UPD_UPTIME_PLAYERS`, `World.cpp:2708-2724`).
    fn update_uptime_players_like_cpp(
        &self,
        realm_id: u32,
        start_time_unix: u32,
        uptime_secs: u32,
        max_players: u16,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp>;

    /// Load `auth.autobroadcast` rows for `realm_id` or `-1` (`LOGIN_SEL_AUTOBROADCAST`).
    fn load_autobroadcasts_like_cpp(
        &self,
        realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AutobroadcastRowLikeCpp>, String>>;

    /// Prune expired rows from `auth.logs` (`LOGIN_DEL_OLD_LOGS`, `World.cpp:2727-2742`).
    fn delete_old_logs_like_cpp(
        &self,
        clear_time_secs: u32,
        now_unix_secs: u32,
        realm_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>>;

    /// Permanently delete soft-deleted characters older than `delete_before_unix`
    /// (`CHAR_SEL_CHAR_OLD_CHARS` + `CHAR_DEL_CHARACTER`, `Player.cpp:4238-4256`).
    fn delete_old_characters_like_cpp(
        &self,
        delete_before_unix: i64,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>>;

    /// Query `auth.account_muted` history for `account_id` (`LOGIN_SEL_ACCOUNT_MUTE_INFO`).
    fn query_account_mute_history_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AccountMuteHistoryRowLikeCpp>, String>>;

    /// Query account info and active ban status for `.pinfo`
    /// (`LOGIN_SEL_PINFO` + `LOGIN_SEL_PINFO_BANS`).
    fn query_account_pinfo_like_cpp(
        &self,
        account_id: u32,
        realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<AccountPinfoRowLikeCpp>, String>>;
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use super::*;

    struct StubWorldOpsPort;

    impl WorldOpsPersistencePortLikeCpp for StubWorldOpsPort {
        fn update_uptime_players_like_cpp(
            &self,
            _realm_id: u32,
            _start_time_unix: u32,
            _uptime_secs: u32,
            _max_players: u16,
        ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
            Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
        }

        fn load_autobroadcasts_like_cpp(
            &self,
            _realm_id: i32,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AutobroadcastRowLikeCpp>, String>> {
            Box::pin(async {
                Ok(vec![AutobroadcastRowLikeCpp {
                    id: 1,
                    weight: 5,
                    text: "Welcome".into(),
                }])
            })
        }

        fn delete_old_logs_like_cpp(
            &self,
            _clear_time_secs: u32,
            _now_unix_secs: u32,
            _realm_id: u32,
        ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
            Box::pin(async { Ok(3) })
        }

        fn delete_old_characters_like_cpp(
            &self,
            _delete_before_unix: i64,
        ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
            Box::pin(async { Ok(2) })
        }

        fn query_account_mute_history_like_cpp(
            &self,
            _account_id: u32,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AccountMuteHistoryRowLikeCpp>, String>>
        {
            Box::pin(async {
                Ok(vec![AccountMuteHistoryRowLikeCpp {
                    mute_date_unix: 1_750_000_000,
                    mute_time_minutes: 15,
                    reason: "spam".into(),
                    muted_by: "Admin".into(),
                }])
            })
        }

        fn query_account_pinfo_like_cpp(
            &self,
            _account_id: u32,
            _realm_id: i32,
        ) -> PersistenceFutureLikeCpp<'_, Result<Option<AccountPinfoRowLikeCpp>, String>> {
            Box::pin(async {
                Ok(Some(AccountPinfoRowLikeCpp {
                    username: "ALICE".into(),
                    security_level: 1,
                    ..AccountPinfoRowLikeCpp::default()
                }))
            })
        }
    }

    #[test]
    fn world_ops_port_is_object_safe_and_pollable() {
        let port = StubWorldOpsPort;
        let dyn_port: &dyn WorldOpsPersistencePortLikeCpp = &port;
        let mut cx = Context::from_waker(Waker::noop());

        assert_eq!(
            dyn_port
                .update_uptime_players_like_cpp(1, 100, 600, 12)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(PersistenceOutcomeLikeCpp::Applied { rows: 1 })
        );
        assert_eq!(
            dyn_port
                .load_autobroadcasts_like_cpp(1)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Ok(vec![AutobroadcastRowLikeCpp {
                id: 1,
                weight: 5,
                text: "Welcome".into(),
            }]))
        );
        assert_eq!(
            dyn_port
                .delete_old_logs_like_cpp(600, 10_000, 1)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Ok(3))
        );
        assert_eq!(
            dyn_port
                .delete_old_characters_like_cpp(1_700_000_000)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Ok(2))
        );
        assert!(matches!(
            dyn_port
                .query_account_mute_history_like_cpp(7)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Ok(rows)) if rows.len() == 1
        ));
        assert!(matches!(
            dyn_port
                .query_account_pinfo_like_cpp(7, 1)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Ok(Some(row))) if row.username == "ALICE"
        ));
    }
}
