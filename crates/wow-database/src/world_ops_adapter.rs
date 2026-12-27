// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for world operations maintenance and GM account inspection
//! (`World.cpp:2537-2563, 2708-2787`, `Player.cpp:4238-4256`,
//! `cs_misc.cpp:1766-1832, 2163-2192`).

use std::sync::Arc;

use wow_persistence::{
    AccountMuteHistoryRowLikeCpp, AccountPinfoRowLikeCpp, AutobroadcastRowLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, WorldOpsPersistencePortLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, LoginDatabase, LoginStatements, PreparedStatement, SqlResult,
};

/// Typed bind parameter used in pure world-operations SQL plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldOpsSqlBindLikeCpp {
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
}

/// Planned `auth` prepared statement and ordered bind list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldOpsLoginSqlPlanLikeCpp {
    pub statement: LoginStatements,
    pub binds: Vec<WorldOpsSqlBindLikeCpp>,
}

/// Planned `characters` prepared statement and ordered bind list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldOpsCharSqlPlanLikeCpp {
    pub statement: CharStatements,
    pub binds: Vec<WorldOpsSqlBindLikeCpp>,
}

/// Plan `LOGIN_UPD_UPTIME_PLAYERS`:
/// `UPDATE uptime SET uptime = ?, maxplayers = ? WHERE realmid = ? AND starttime = ?`.
#[must_use]
pub fn plan_update_uptime_players_like_cpp(
    realm_id: u32,
    start_time_unix: u32,
    uptime_secs: u32,
    max_players: u16,
) -> WorldOpsLoginSqlPlanLikeCpp {
    WorldOpsLoginSqlPlanLikeCpp {
        statement: LoginStatements::UPD_UPTIME_PLAYERS,
        binds: vec![
            WorldOpsSqlBindLikeCpp::U32(uptime_secs),
            WorldOpsSqlBindLikeCpp::U16(max_players),
            WorldOpsSqlBindLikeCpp::U32(realm_id),
            WorldOpsSqlBindLikeCpp::U32(start_time_unix),
        ],
    }
}

/// Plan `LOGIN_SEL_AUTOBROADCAST`:
/// `SELECT id, weight, text FROM autobroadcast WHERE realmid = ? OR realmid = -1`.
#[must_use]
pub fn plan_load_autobroadcasts_like_cpp(realm_id: i32) -> WorldOpsLoginSqlPlanLikeCpp {
    WorldOpsLoginSqlPlanLikeCpp {
        statement: LoginStatements::SEL_AUTOBROADCAST,
        binds: vec![WorldOpsSqlBindLikeCpp::I32(realm_id)],
    }
}

/// Plan `LOGIN_DEL_OLD_LOGS`:
/// `DELETE FROM logs WHERE (time + ?) < ? AND realm = ?`.
#[must_use]
pub fn plan_delete_old_logs_like_cpp(
    clear_time_secs: u32,
    now_unix_secs: u32,
    realm_id: u32,
) -> WorldOpsLoginSqlPlanLikeCpp {
    WorldOpsLoginSqlPlanLikeCpp {
        statement: LoginStatements::DEL_OLD_LOGS,
        binds: vec![
            WorldOpsSqlBindLikeCpp::U32(clear_time_secs),
            WorldOpsSqlBindLikeCpp::U32(now_unix_secs),
            WorldOpsSqlBindLikeCpp::U32(realm_id),
        ],
    }
}

/// Plan `CHAR_SEL_CHAR_OLD_CHARS`:
/// `SELECT guid, deleteInfos_Account FROM characters WHERE deleteDate IS NOT NULL AND deleteDate < ?`.
#[must_use]
pub fn plan_select_old_characters_like_cpp(delete_before_unix: i64) -> WorldOpsCharSqlPlanLikeCpp {
    WorldOpsCharSqlPlanLikeCpp {
        statement: CharStatements::SEL_CHAR_OLD_CHARS,
        binds: vec![WorldOpsSqlBindLikeCpp::I64(delete_before_unix)],
    }
}

/// Plan `CHAR_DEL_CHARACTER`:
/// `DELETE FROM characters WHERE guid = ?`.
#[must_use]
pub fn plan_delete_old_character_like_cpp(guid: u64) -> WorldOpsCharSqlPlanLikeCpp {
    WorldOpsCharSqlPlanLikeCpp {
        statement: CharStatements::DEL_CHARACTER,
        binds: vec![WorldOpsSqlBindLikeCpp::U64(guid)],
    }
}

/// Plan `LOGIN_SEL_ACCOUNT_MUTE_INFO`:
/// `SELECT mutedate, mutetime, mutereason, mutedby FROM account_muted WHERE guid = ? ORDER BY mutedate ASC`.
#[must_use]
pub fn plan_query_account_mute_history_like_cpp(account_id: u32) -> WorldOpsLoginSqlPlanLikeCpp {
    WorldOpsLoginSqlPlanLikeCpp {
        statement: LoginStatements::SEL_ACCOUNT_MUTE_INFO,
        binds: vec![WorldOpsSqlBindLikeCpp::U32(account_id)],
    }
}

/// Plan `LOGIN_SEL_PINFO` (`realm_id`, `account_id`) and `LOGIN_SEL_PINFO_BANS` (`account_id`).
#[must_use]
pub fn plan_query_account_pinfo_like_cpp(
    account_id: u32,
    realm_id: i32,
) -> [WorldOpsLoginSqlPlanLikeCpp; 2] {
    [
        WorldOpsLoginSqlPlanLikeCpp {
            statement: LoginStatements::SEL_PINFO,
            binds: vec![
                WorldOpsSqlBindLikeCpp::I32(realm_id),
                WorldOpsSqlBindLikeCpp::U32(account_id),
            ],
        },
        WorldOpsLoginSqlPlanLikeCpp {
            statement: LoginStatements::SEL_PINFO_BANS,
            binds: vec![WorldOpsSqlBindLikeCpp::U32(account_id)],
        },
    ]
}

/// Format an active `account_banned` row into the summary string stored on [`AccountPinfoRowLikeCpp`].
#[must_use]
pub fn format_active_ban_summary_like_cpp(
    unban_date_unix: u64,
    permanent: bool,
    banned_by: &str,
    ban_reason: &str,
) -> String {
    if permanent {
        format!("Permanent (by {banned_by}, reason: {ban_reason})")
    } else {
        format!("Until {unban_date_unix} (by {banned_by}, reason: {ban_reason})")
    }
}

fn apply_binds_like_cpp(stmt: &mut PreparedStatement, binds: &[WorldOpsSqlBindLikeCpp]) {
    for (idx, bind) in binds.iter().copied().enumerate() {
        match bind {
            WorldOpsSqlBindLikeCpp::U16(v) => stmt.set_u16(idx, v),
            WorldOpsSqlBindLikeCpp::I32(v) => stmt.set_i32(idx, v),
            WorldOpsSqlBindLikeCpp::U32(v) => stmt.set_u32(idx, v),
            WorldOpsSqlBindLikeCpp::I64(v) => stmt.set_i64(idx, v),
            WorldOpsSqlBindLikeCpp::U64(v) => stmt.set_u64(idx, v),
        }
    }
}

fn decode_pinfo_ban_summary_like_cpp(bans_res: &SqlResult) -> Option<String> {
    if bans_res.is_empty() {
        return None;
    }
    let unban_date_unix = bans_res
        .try_read::<u64>(0)
        .or_else(|| bans_res.try_read::<u32>(0).map(u64::from))
        .or_else(|| {
            bans_res
                .try_read::<i64>(0)
                .and_then(|v| u64::try_from(v).ok())
        })
        .unwrap_or(0);
    let permanent = bans_res
        .try_read::<i64>(1)
        .map(|v| v != 0)
        .or_else(|| bans_res.try_read::<u64>(1).map(|v| v != 0))
        .or_else(|| bans_res.try_read::<i32>(1).map(|v| v != 0))
        .or_else(|| bans_res.try_read::<u8>(1).map(|v| v != 0))
        .or_else(|| bans_res.try_read::<bool>(1))
        .unwrap_or(false);
    let banned_by = bans_res.read_string(2);
    let ban_reason = bans_res.read_string(3);
    Some(format_active_ban_summary_like_cpp(
        unban_date_unix,
        permanent,
        &banned_by,
        &ban_reason,
    ))
}

/// MariaDB implementation of [`WorldOpsPersistencePortLikeCpp`].
pub struct MariaDbWorldOpsPersistenceAdapterLikeCpp {
    login_db: Arc<LoginDatabase>,
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbWorldOpsPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(login_db: Arc<LoginDatabase>, char_db: Arc<CharacterDatabase>) -> Self {
        Self { login_db, char_db }
    }
}

impl WorldOpsPersistencePortLikeCpp for MariaDbWorldOpsPersistenceAdapterLikeCpp {
    fn update_uptime_players_like_cpp(
        &self,
        realm_id: u32,
        start_time_unix: u32,
        uptime_secs: u32,
        max_players: u16,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let plan = plan_update_uptime_players_like_cpp(
                realm_id,
                start_time_unix,
                uptime_secs,
                max_players,
            );
            let mut stmt = self.login_db.prepare(plan.statement);
            apply_binds_like_cpp(&mut stmt, &plan.binds);
            match self.login_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_autobroadcasts_like_cpp(
        &self,
        realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AutobroadcastRowLikeCpp>, String>> {
        Box::pin(async move {
            let plan = plan_load_autobroadcasts_like_cpp(realm_id);
            let mut stmt = self.login_db.prepare(plan.statement);
            apply_binds_like_cpp(&mut stmt, &plan.binds);
            let mut res = self
                .login_db
                .query(&stmt)
                .await
                .map_err(|error| error.to_string())?;
            let mut rows = Vec::with_capacity(res.count());
            if !res.is_empty() {
                loop {
                    let id = res
                        .try_read::<u8>(0)
                        .or_else(|| res.try_read::<u16>(0).and_then(|v| u8::try_from(v).ok()))
                        .unwrap_or(0);
                    let weight = res
                        .try_read::<u8>(1)
                        .or_else(|| res.try_read::<u16>(1).and_then(|v| u8::try_from(v).ok()))
                        .unwrap_or(0);
                    let text = res.read_string(2);
                    rows.push(AutobroadcastRowLikeCpp { id, weight, text });
                    if !res.next_row() {
                        break;
                    }
                }
            }
            Ok(rows)
        })
    }

    fn delete_old_logs_like_cpp(
        &self,
        clear_time_secs: u32,
        now_unix_secs: u32,
        realm_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        Box::pin(async move {
            let plan = plan_delete_old_logs_like_cpp(clear_time_secs, now_unix_secs, realm_id);
            let mut stmt = self.login_db.prepare(plan.statement);
            apply_binds_like_cpp(&mut stmt, &plan.binds);
            self.login_db
                .execute(&stmt)
                .await
                .map_err(|error| error.to_string())
        })
    }

    fn delete_old_characters_like_cpp(
        &self,
        delete_before_unix: i64,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        Box::pin(async move {
            let select_plan = plan_select_old_characters_like_cpp(delete_before_unix);
            let mut select_stmt = self.char_db.prepare(select_plan.statement);
            apply_binds_like_cpp(&mut select_stmt, &select_plan.binds);
            let mut res = self
                .char_db
                .query(&select_stmt)
                .await
                .map_err(|error| error.to_string())?;
            let mut guids = Vec::with_capacity(res.count());
            if !res.is_empty() {
                loop {
                    let guid = res
                        .try_read::<u64>(0)
                        .or_else(|| res.try_read::<u32>(0).map(u64::from))
                        .or_else(|| res.try_read::<i64>(0).and_then(|v| u64::try_from(v).ok()))
                        .unwrap_or(0);
                    if guid != 0 {
                        guids.push(guid);
                    }
                    if !res.next_row() {
                        break;
                    }
                }
            }
            let mut deleted: u64 = 0;
            for guid in guids {
                let del_plan = plan_delete_old_character_like_cpp(guid);
                let mut del_stmt = self.char_db.prepare(del_plan.statement);
                apply_binds_like_cpp(&mut del_stmt, &del_plan.binds);
                let rows = self
                    .char_db
                    .execute(&del_stmt)
                    .await
                    .map_err(|error| error.to_string())?;
                deleted = deleted.saturating_add(rows);
            }
            Ok(deleted)
        })
    }

    fn query_account_mute_history_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AccountMuteHistoryRowLikeCpp>, String>> {
        Box::pin(async move {
            let plan = plan_query_account_mute_history_like_cpp(account_id);
            let mut stmt = self.login_db.prepare(plan.statement);
            apply_binds_like_cpp(&mut stmt, &plan.binds);
            let mut res = self
                .login_db
                .query(&stmt)
                .await
                .map_err(|error| error.to_string())?;
            let mut rows = Vec::with_capacity(res.count());
            if !res.is_empty() {
                loop {
                    let mute_date_unix = res
                        .try_read::<i64>(0)
                        .or_else(|| res.try_read::<u32>(0).map(i64::from))
                        .or_else(|| res.try_read::<u64>(0).and_then(|v| i64::try_from(v).ok()))
                        .unwrap_or(0);
                    let mute_time_minutes = res
                        .try_read::<u32>(1)
                        .or_else(|| res.try_read::<i64>(1).and_then(|v| u32::try_from(v).ok()))
                        .unwrap_or(0);
                    let reason = res.read_string(2);
                    let muted_by = res.read_string(3);
                    rows.push(AccountMuteHistoryRowLikeCpp {
                        mute_date_unix,
                        mute_time_minutes,
                        reason,
                        muted_by,
                    });
                    if !res.next_row() {
                        break;
                    }
                }
            }
            Ok(rows)
        })
    }

    fn query_account_pinfo_like_cpp(
        &self,
        account_id: u32,
        realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<AccountPinfoRowLikeCpp>, String>> {
        Box::pin(async move {
            let [pinfo_plan, bans_plan] = plan_query_account_pinfo_like_cpp(account_id, realm_id);
            let mut pinfo_stmt = self.login_db.prepare(pinfo_plan.statement);
            apply_binds_like_cpp(&mut pinfo_stmt, &pinfo_plan.binds);
            let mut res = self
                .login_db
                .query(&pinfo_stmt)
                .await
                .map_err(|error| error.to_string())?;
            if res.is_empty() {
                return Ok(None);
            }

            let username = res.read_string(0);
            let mut security_level = res
                .try_read::<u8>(1)
                .or_else(|| res.try_read::<i16>(1).and_then(|v| u8::try_from(v).ok()))
                .unwrap_or(0);
            let email = res.read_string(2);
            // Column 3 is `a.reg_mail`; columns 4..=11 match `LOGIN_SEL_PINFO`.
            let last_ip = res.read_string(4);
            let last_login = res.read_string(5);
            let mute_time = res
                .try_read::<i64>(6)
                .or_else(|| res.try_read::<u64>(6).and_then(|v| i64::try_from(v).ok()))
                .unwrap_or(0);
            let mute_reason = res.read_string(7);
            let mute_by = res.read_string(8);
            let failed_logins = res
                .try_read::<u32>(9)
                .or_else(|| res.try_read::<i64>(9).and_then(|v| u32::try_from(v).ok()))
                .unwrap_or(0);
            let locked = res
                .try_read::<u8>(10)
                .or_else(|| res.try_read::<i8>(10).and_then(|v| u8::try_from(v).ok()))
                .map_or_else(|| res.try_read::<bool>(10).unwrap_or(false), |v| v != 0);
            let os = res.read_string(11);
            while res.next_row() {
                let row_sec = res
                    .try_read::<u8>(1)
                    .or_else(|| res.try_read::<i16>(1).and_then(|v| u8::try_from(v).ok()))
                    .unwrap_or(0);
                security_level = security_level.max(row_sec);
            }

            let mut bans_stmt = self.login_db.prepare(bans_plan.statement);
            apply_binds_like_cpp(&mut bans_stmt, &bans_plan.binds);
            let bans_res = self
                .login_db
                .query(&bans_stmt)
                .await
                .map_err(|error| error.to_string())?;
            let active_ban_summary = decode_pinfo_ban_summary_like_cpp(&bans_res);

            Ok(Some(AccountPinfoRowLikeCpp {
                username,
                security_level,
                email,
                last_ip,
                last_login,
                mute_time,
                mute_reason,
                mute_by,
                failed_logins,
                locked,
                os,
                active_ban_summary,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::StatementDef;

    use super::*;

    #[test]
    fn uptime_and_logs_plans_match_login_statement_bind_order() {
        let uptime = plan_update_uptime_players_like_cpp(2, 1_750_000_000, 3_600, 42);
        assert_eq!(uptime.statement, LoginStatements::UPD_UPTIME_PLAYERS);
        assert_eq!(
            uptime.statement.sql().matches('?').count(),
            uptime.binds.len()
        );
        assert_eq!(
            uptime.binds,
            vec![
                WorldOpsSqlBindLikeCpp::U32(3_600),
                WorldOpsSqlBindLikeCpp::U16(42),
                WorldOpsSqlBindLikeCpp::U32(2),
                WorldOpsSqlBindLikeCpp::U32(1_750_000_000),
            ]
        );

        let logs = plan_delete_old_logs_like_cpp(1_209_600, 1_750_000_500, 2);
        assert_eq!(logs.statement, LoginStatements::DEL_OLD_LOGS);
        assert_eq!(logs.statement.sql().matches('?').count(), logs.binds.len());
        assert_eq!(
            logs.binds,
            vec![
                WorldOpsSqlBindLikeCpp::U32(1_209_600),
                WorldOpsSqlBindLikeCpp::U32(1_750_000_500),
                WorldOpsSqlBindLikeCpp::U32(2),
            ]
        );
    }

    #[test]
    fn autobroadcast_mute_history_and_pinfo_plans_match_login_statements() {
        let ab = plan_load_autobroadcasts_like_cpp(3);
        assert_eq!(ab.statement, LoginStatements::SEL_AUTOBROADCAST);
        assert_eq!(ab.statement.sql().matches('?').count(), ab.binds.len());
        assert_eq!(ab.binds, vec![WorldOpsSqlBindLikeCpp::I32(3)]);

        let mutes = plan_query_account_mute_history_like_cpp(77);
        assert_eq!(mutes.statement, LoginStatements::SEL_ACCOUNT_MUTE_INFO);
        assert_eq!(
            mutes.statement.sql().matches('?').count(),
            mutes.binds.len()
        );
        assert_eq!(mutes.binds, vec![WorldOpsSqlBindLikeCpp::U32(77)]);

        let [pinfo, bans] = plan_query_account_pinfo_like_cpp(77, 1);
        assert_eq!(pinfo.statement, LoginStatements::SEL_PINFO);
        assert_eq!(
            pinfo.statement.sql().matches('?').count(),
            pinfo.binds.len()
        );
        assert_eq!(
            pinfo.binds,
            vec![
                WorldOpsSqlBindLikeCpp::I32(1),
                WorldOpsSqlBindLikeCpp::U32(77),
            ]
        );
        assert_eq!(bans.statement, LoginStatements::SEL_PINFO_BANS);
        assert_eq!(bans.statement.sql().matches('?').count(), bans.binds.len());
        assert_eq!(bans.binds, vec![WorldOpsSqlBindLikeCpp::U32(77)]);
    }

    #[test]
    fn old_character_select_and_delete_plans_match_character_statements() {
        let select = plan_select_old_characters_like_cpp(1_700_000_000);
        assert_eq!(select.statement, CharStatements::SEL_CHAR_OLD_CHARS);
        assert_eq!(
            select.statement.sql().matches('?').count(),
            select.binds.len()
        );
        assert_eq!(
            select.binds,
            vec![WorldOpsSqlBindLikeCpp::I64(1_700_000_000)]
        );

        let del = plan_delete_old_character_like_cpp(9_001);
        assert_eq!(del.statement, CharStatements::DEL_CHARACTER);
        assert_eq!(del.statement.sql().matches('?').count(), del.binds.len());
        assert_eq!(del.binds, vec![WorldOpsSqlBindLikeCpp::U64(9_001)]);
    }

    #[test]
    fn ban_summary_formats_permanent_and_timed_bans() {
        assert_eq!(
            format_active_ban_summary_like_cpp(0, true, "Admin", "cheating"),
            "Permanent (by Admin, reason: cheating)"
        );
        assert_eq!(
            format_active_ban_summary_like_cpp(1_760_000_000, false, "GM", "spam"),
            "Until 1760000000 (by GM, reason: spam)"
        );
    }
}
