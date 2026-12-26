// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free durable persistence port for GM account moderation commands
//! (`.mute`, `.unmute`, `.ban`, `.unban`, Wave P2.224 / `#48`).

use crate::{PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp};

/// Durable persistence capability for `auth.{account, account_muted, account_banned}`
/// and `characters.characters` lookup by character name.
pub trait AccountModerationPersistencePortLikeCpp: Send + Sync {
    /// Resolve an account ID by game account username (`auth.account.username`).
    fn resolve_account_id_by_username_like_cpp<'a>(
        &'a self,
        username: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>>;

    /// Resolve the owning account ID for a character name (`characters.characters.name`).
    fn resolve_character_account_id_by_name_like_cpp<'a>(
        &'a self,
        character_name: String,
    ) -> PersistenceFutureLikeCpp<'a, Option<u32>>;

    /// Persist a mute (`LOGIN_UPD_MUTE_TIME` + `LOGIN_INS_ACCOUNT_MUTE`).
    fn mute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        mute_time: i64,
        duration_minutes: u32,
        muted_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;

    /// Clear an account mute (`LOGIN_UPD_MUTE_TIME` = 0 + `LOGIN_DEL_ACCOUNT_MUTED`).
    fn unmute_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;

    /// Clear an expired account mute (`LOGIN_UPD_MUTE_TIME(0, "", "", account_id)`) without
    /// deleting `account_muted` rows so `.mutehistory` preserves history (`Player.cpp:969-978`).
    fn clear_expired_mute_time_like_cpp(
        &self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }

    /// Insert an active account ban (`LOGIN_INS_ACCOUNT_BANNED`).
    fn ban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
        duration_secs: i64,
        banned_by: String,
        reason: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;

    /// Clear active bans for an account (`LOGIN_UPD_ACCOUNT_NOT_BANNED`).
    fn unban_account_like_cpp<'a>(
        &'a self,
        account_id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp>;
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Poll, Waker};

    use super::*;

    struct MinimalModerationPort;

    impl AccountModerationPersistencePortLikeCpp for MinimalModerationPort {
        fn resolve_account_id_by_username_like_cpp<'a>(
            &'a self,
            _username: String,
        ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
            Box::pin(async { None })
        }

        fn resolve_character_account_id_by_name_like_cpp<'a>(
            &'a self,
            _character_name: String,
        ) -> PersistenceFutureLikeCpp<'a, Option<u32>> {
            Box::pin(async { None })
        }

        fn mute_account_like_cpp<'a>(
            &'a self,
            _account_id: u32,
            _mute_time: i64,
            _duration_minutes: u32,
            _muted_by: String,
            _reason: String,
        ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
            Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
        }

        fn unmute_account_like_cpp<'a>(
            &'a self,
            _account_id: u32,
        ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
            Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
        }

        fn ban_account_like_cpp<'a>(
            &'a self,
            _account_id: u32,
            _duration_secs: i64,
            _banned_by: String,
            _reason: String,
        ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
            Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
        }

        fn unban_account_like_cpp<'a>(
            &'a self,
            _account_id: u32,
        ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
            Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 0 } })
        }
    }

    #[test]
    fn default_clear_expired_mute_time_is_ok_noop_and_object_safe() {
        let port = MinimalModerationPort;
        let dyn_port: &dyn AccountModerationPersistencePortLikeCpp = &port;
        let mut fut = dyn_port.clear_expired_mute_time_like_cpp(42);
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(Ok(())));
    }
}
