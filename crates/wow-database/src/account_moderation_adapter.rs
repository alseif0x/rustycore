// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB helpers for `auth.account` mute activation and `account_banned` / `account_muted`
//! moderation statements (`WorldSocket.cpp:830-838`, `AccountMgr.cpp`, `cs_mute.cpp`, `cs_ban.cpp`).

use std::sync::Arc;

use wow_persistence::{
    AccountModerationPersistencePortLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
};

use crate::{CharStatements, CharacterDatabase, LoginDatabase, LoginStatements};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountModerationSqlBindLikeCpp {
    I64(i64),
    U32(u32),
    Text(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountModerationSqlPlanLikeCpp {
    pub statement: LoginStatements,
    pub binds: Vec<AccountModerationSqlBindLikeCpp>,
}

/// Plan `LOGIN_UPD_MUTE_TIME_LOGIN` (`UPDATE account SET mutetime = ? WHERE id = ?`).
#[must_use]
pub fn plan_update_mute_time_login_like_cpp(
    account_id: u32,
    activated_mute_time: i64,
) -> AccountModerationSqlPlanLikeCpp {
    AccountModerationSqlPlanLikeCpp {
        statement: LoginStatements::UPD_MUTE_TIME_LOGIN,
        binds: vec![
            AccountModerationSqlBindLikeCpp::I64(activated_mute_time),
            AccountModerationSqlBindLikeCpp::U32(account_id),
        ],
    }
}

/// Plan `LOGIN_UPD_MUTE_TIME` + `LOGIN_INS_ACCOUNT_MUTE` for a GM `.mute` action.
#[must_use]
pub fn plan_apply_account_mute_like_cpp(
    account_id: u32,
    mute_time: i64,
    duration_minutes: u32,
    muted_by: String,
    reason: String,
) -> [AccountModerationSqlPlanLikeCpp; 2] {
    [
        AccountModerationSqlPlanLikeCpp {
            statement: LoginStatements::UPD_MUTE_TIME,
            binds: vec![
                AccountModerationSqlBindLikeCpp::I64(mute_time),
                AccountModerationSqlBindLikeCpp::Text(reason.clone()),
                AccountModerationSqlBindLikeCpp::Text(muted_by.clone()),
                AccountModerationSqlBindLikeCpp::U32(account_id),
            ],
        },
        AccountModerationSqlPlanLikeCpp {
            statement: LoginStatements::INS_ACCOUNT_MUTE,
            binds: vec![
                AccountModerationSqlBindLikeCpp::U32(account_id),
                AccountModerationSqlBindLikeCpp::U32(duration_minutes),
                AccountModerationSqlBindLikeCpp::Text(muted_by),
                AccountModerationSqlBindLikeCpp::Text(reason),
            ],
        },
    ]
}

/// Plan `LOGIN_UPD_MUTE_TIME(0, "", "", account_id)` for expired mute cleanup in
/// `Player::Update` (`Player.cpp:969-978`), preserving `account_muted` history.
#[must_use]
pub fn plan_clear_expired_mute_time_like_cpp(account_id: u32) -> AccountModerationSqlPlanLikeCpp {
    AccountModerationSqlPlanLikeCpp {
        statement: LoginStatements::UPD_MUTE_TIME,
        binds: vec![
            AccountModerationSqlBindLikeCpp::I64(0),
            AccountModerationSqlBindLikeCpp::Text(String::new()),
            AccountModerationSqlBindLikeCpp::Text(String::new()),
            AccountModerationSqlBindLikeCpp::U32(account_id),
        ],
    }
}

/// Plan `LOGIN_UPD_MUTE_TIME` (reset to 0) + `LOGIN_DEL_ACCOUNT_MUTED` for `.unmute`.
#[must_use]
pub fn plan_clear_account_mute_like_cpp(account_id: u32) -> [AccountModerationSqlPlanLikeCpp; 2] {
    [
        plan_clear_expired_mute_time_like_cpp(account_id),
        AccountModerationSqlPlanLikeCpp {
            statement: LoginStatements::DEL_ACCOUNT_MUTED,
            binds: vec![AccountModerationSqlBindLikeCpp::U32(account_id)],
        },
    ]
}

/// Plan `LOGIN_INS_ACCOUNT_BANNED` for `.ban account` / `.ban character`.
#[must_use]
pub fn plan_insert_account_ban_like_cpp(
    account_id: u32,
    duration_secs: i64,
    banned_by: String,
    reason: String,
) -> AccountModerationSqlPlanLikeCpp {
    AccountModerationSqlPlanLikeCpp {
        statement: LoginStatements::INS_ACCOUNT_BANNED,
        binds: vec![
            AccountModerationSqlBindLikeCpp::U32(account_id),
            AccountModerationSqlBindLikeCpp::I64(duration_secs),
            AccountModerationSqlBindLikeCpp::Text(banned_by),
            AccountModerationSqlBindLikeCpp::Text(reason),
        ],
    }
}

/// Plan `LOGIN_UPD_ACCOUNT_NOT_BANNED` for `.unban account` / `.unban character`.
#[must_use]
pub fn plan_clear_account_ban_like_cpp(account_id: u32) -> AccountModerationSqlPlanLikeCpp {
    AccountModerationSqlPlanLikeCpp {
        statement: LoginStatements::UPD_ACCOUNT_NOT_BANNED,
        binds: vec![AccountModerationSqlBindLikeCpp::U32(account_id)],
    }
}

async fn execute_login_plan_like_cpp(
    login_db: &LoginDatabase,
    plan: AccountModerationSqlPlanLikeCpp,
) -> Result<u64, String> {
    let mut stmt = login_db.prepare(plan.statement);
    for (idx, bind) in plan.binds.into_iter().enumerate() {
        match bind {
            AccountModerationSqlBindLikeCpp::I64(v) => stmt.set_i64(idx, v),
            AccountModerationSqlBindLikeCpp::U32(v) => stmt.set_u32(idx, v),
            AccountModerationSqlBindLikeCpp::Text(v) => stmt.set_string(idx, &v),
        }
    }
    login_db
        .execute(&stmt)
        .await
        .map_err(|error| error.to_string())
}

/// Execute `LOGIN_UPD_MUTE_TIME_LOGIN` when a negative `account.mutetime` activates on login
/// (`WorldSocket.cpp:830-838`).
pub async fn update_account_mute_time_login_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
    activated_mute_time: i64,
) -> Result<u64, String> {
    execute_login_plan_like_cpp(
        login_db,
        plan_update_mute_time_login_like_cpp(account_id, activated_mute_time),
    )
    .await
}

/// Execute `LOGIN_UPD_MUTE_TIME_LOGIN` and log any persistence error (`WorldSocket.cpp:830-838`).
pub async fn persist_activated_mute_time_best_effort_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
    activated_mute_time: i64,
) {
    if let Err(error) =
        update_account_mute_time_login_like_cpp(login_db, account_id, activated_mute_time).await
    {
        tracing::warn!(
            %error,
            account_id,
            activated_mute_time,
            "Failed to persist LOGIN_UPD_MUTE_TIME_LOGIN"
        );
    }
}

/// Persist a GM mute (`LOGIN_UPD_MUTE_TIME` + `LOGIN_INS_ACCOUNT_MUTE`).
pub async fn apply_account_mute_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
    mute_time: i64,
    duration_minutes: u32,
    muted_by: &str,
    reason: &str,
) -> Result<u64, String> {
    let [upd, ins] = plan_apply_account_mute_like_cpp(
        account_id,
        mute_time,
        duration_minutes,
        muted_by.to_owned(),
        reason.to_owned(),
    );
    let mut rows = execute_login_plan_like_cpp(login_db, upd).await?;
    rows = rows.saturating_add(execute_login_plan_like_cpp(login_db, ins).await?);
    Ok(rows)
}

/// Clear an active account mute (`LOGIN_UPD_MUTE_TIME` = 0 + `LOGIN_DEL_ACCOUNT_MUTED`).
pub async fn clear_account_mute_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
) -> Result<u64, String> {
    let [upd, del] = plan_clear_account_mute_like_cpp(account_id);
    let mut rows = execute_login_plan_like_cpp(login_db, upd).await?;
    rows = rows.saturating_add(execute_login_plan_like_cpp(login_db, del).await?);
    Ok(rows)
}

/// Clear an expired account mute (`LOGIN_UPD_MUTE_TIME(0, "", "", account_id)`) without
/// deleting `account_muted` rows so `.mutehistory` preserves history (`Player.cpp:969-978`).
pub async fn clear_expired_mute_time_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
) -> Result<u64, String> {
    execute_login_plan_like_cpp(login_db, plan_clear_expired_mute_time_like_cpp(account_id)).await
}

/// Persist an account ban (`LOGIN_INS_ACCOUNT_BANNED`).
pub async fn insert_account_ban_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
    duration_secs: i64,
    banned_by: &str,
    reason: &str,
) -> Result<u64, String> {
    execute_login_plan_like_cpp(
        login_db,
        plan_insert_account_ban_like_cpp(
            account_id,
            duration_secs,
            banned_by.to_owned(),
            reason.to_owned(),
        ),
    )
    .await
}

/// Clear active bans for an account (`LOGIN_UPD_ACCOUNT_NOT_BANNED`).
pub async fn clear_account_ban_like_cpp(
    login_db: &LoginDatabase,
    account_id: u32,
) -> Result<u64, String> {
    execute_login_plan_like_cpp(login_db, plan_clear_account_ban_like_cpp(account_id)).await
}

/// MariaDB implementation of [`AccountModerationPersistencePortLikeCpp`].
pub struct MariaDbAccountModerationPersistenceAdapterLikeCpp {
    login_db: Arc<LoginDatabase>,
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbAccountModerationPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(login_db: Arc<LoginDatabase>, char_db: Arc<CharacterDatabase>) -> Self {
        Self { login_db, char_db }
    }
}

impl AccountModerationPersistencePortLikeCpp for MariaDbAccountModerationPersistenceAdapterLikeCpp {
    fn resolve_account_id_by_username_like_cpp<'a>(
        &'a self,
        username: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        Box::pin(async move {
            let mut stmt = self.login_db.prepare(LoginStatements::SEL_ACCOUNT_ID_BY_NAME);
            stmt.set_string(0, &username);
            let res = self.login_db.query(&stmt).await.ok()?;
            if res.is_empty() {
                return None;
            }
            res.try_read::<u32>(0).filter(|id| *id != 0)
        })
    }

    fn resolve_character_account_id_by_name_like_cpp<'a>(
        &'a self,
        character_name: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
        Box::pin(async move {
            let mut stmt = self.char_db.prepare(CharStatements::SEL_CHAR_PINFO);
            stmt.set_string(0, &character_name);
            let res = self.char_db.query(&stmt).await.ok()?;
            if res.is_empty() {
                return None;
            }
            res.try_read::<u32>(1).filter(|id| *id != 0)
        })
    }

    fn mute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        mute_time: i64,
        duration_minutes: u32,
        muted_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            match apply_account_mute_like_cpp(
                &self.login_db,
                account_id,
                mute_time,
                duration_minutes,
                &muted_by,
                &reason,
            )
            .await
            {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(reason) => PersistenceOutcomeLikeCpp::Failed { reason },
            }
        })
    }

    fn unmute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            match clear_account_mute_like_cpp(&self.login_db, account_id).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(reason) => PersistenceOutcomeLikeCpp::Failed { reason },
            }
        })
    }

    fn clear_expired_mute_time_like_cpp(
        &self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<(), String>> {
        Box::pin(async move {
            clear_expired_mute_time_like_cpp(&self.login_db, account_id).await?;
            Ok(())
        })
    }

    fn ban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        duration_secs: i64,
        banned_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            match insert_account_ban_like_cpp(
                &self.login_db,
                account_id,
                duration_secs,
                &banned_by,
                &reason,
            )
            .await
            {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(reason) => PersistenceOutcomeLikeCpp::Failed { reason },
            }
        })
    }

    fn unban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            match clear_account_ban_like_cpp(&self.login_db, account_id).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(reason) => PersistenceOutcomeLikeCpp::Failed { reason },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_mute_activation_plan_binds_mutetime_then_account_id() {
        let plan = plan_update_mute_time_login_like_cpp(42, 1_750_000_300);
        assert_eq!(plan.statement, LoginStatements::UPD_MUTE_TIME_LOGIN);
        assert_eq!(
            plan.binds,
            vec![
                AccountModerationSqlBindLikeCpp::I64(1_750_000_300),
                AccountModerationSqlBindLikeCpp::U32(42),
            ]
        );
    }

    #[test]
    fn mute_and_unmute_plans_keep_exact_statement_and_bind_order() {
        let [upd, ins] = plan_apply_account_mute_like_cpp(
            9,
            1_750_000_600,
            10,
            "Admin".into(),
            "spam".into(),
        );
        assert_eq!(upd.statement, LoginStatements::UPD_MUTE_TIME);
        assert_eq!(ins.statement, LoginStatements::INS_ACCOUNT_MUTE);
        assert_eq!(upd.binds.len(), 4);
        assert_eq!(ins.binds.len(), 4);

        let [clear_upd, clear_del] = plan_clear_account_mute_like_cpp(9);
        assert_eq!(clear_upd.statement, LoginStatements::UPD_MUTE_TIME);
        assert_eq!(clear_del.statement, LoginStatements::DEL_ACCOUNT_MUTED);
        assert_eq!(clear_upd.binds[0], AccountModerationSqlBindLikeCpp::I64(0));
    }

    #[test]
    fn ban_and_unban_plans_keep_exact_statement_and_bind_order() {
        let ban = plan_insert_account_ban_like_cpp(7, 86400, "GM".into(), "abuse".into());
        assert_eq!(ban.statement, LoginStatements::INS_ACCOUNT_BANNED);
        assert_eq!(ban.binds.len(), 4);

        let unban = plan_clear_account_ban_like_cpp(7);
        assert_eq!(unban.statement, LoginStatements::UPD_ACCOUNT_NOT_BANNED);
        assert_eq!(unban.binds, vec![AccountModerationSqlBindLikeCpp::U32(7)]);
    }

    #[test]
    fn expired_mute_clear_plan_updates_account_only_and_preserves_history() {
        let plan = plan_clear_expired_mute_time_like_cpp(9);
        assert_eq!(plan.statement, LoginStatements::UPD_MUTE_TIME);
        assert_eq!(
            plan.binds,
            vec![
                AccountModerationSqlBindLikeCpp::I64(0),
                AccountModerationSqlBindLikeCpp::Text(String::new()),
                AccountModerationSqlBindLikeCpp::Text(String::new()),
                AccountModerationSqlBindLikeCpp::U32(9),
            ]
        );
    }
}
