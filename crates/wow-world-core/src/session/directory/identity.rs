//! Connected player identity projection.

use wow_map::PlayerHandle;

#[derive(Clone, Debug)]
pub struct PlayerDirectoryIdentityLikeCpp {
    pub player_name: String,
    /// The locale selected by this connected session at registration time.
    pub locale: String,
    /// The originating canonical incarnation. Registration moves this into the
    /// registry's private entry binding; legacy fixture identities may omit it.
    player_handle: Option<PlayerHandle>,
    pub account_id: u32,
    /// Battle.net account owning `account_id`, when the login service supplied
    /// the relation. This is a connected-session projection only; offline
    /// targets come from the character identity cache.
    pub battlenet_account_id: u32,
    pub recruiter_id: u32,
    pub race: u8,
    pub class: u8,
    pub sex: u8,
    /// C++ `Player::GetNativeGender` (`Player.h:1176`) used by `PlayerGuidLookupData::Initialize`.
    pub native_sex: u8,
    /// C++ `Player::GetDeclinedNames` (`QueryPackets.cpp:185-186`) for connected name queries.
    pub declined_names: Option<[String; 5]>,
    pub active_expansion: u8,
    pub cannot_earn_achievements: bool,
    pub timezone_offset_minutes: i32,
    /// C++ `WorldSession::HasPermission(RBAC_PERM_COMMAND_GM)` (`security > 0`), used by
    /// `CONDITION_GAMEMASTER` (`ConditionMgr.cpp:632-640`).
    pub can_be_game_master: bool,
    /// C++ `WorldSession::HasPermission(RBAC_PERM_JOIN_DUNGEON_FINDER)` (`6`), used by
    /// `LFGMgr::JoinLfg` and `LFGMgr::GetLockedDungeons` (`LFGMgr.cpp:434, 457, 1740`).
    pub can_join_dungeon_finder: bool,
    /// Account security level (`0 = Player`, `1 = Moderator`, `2 = GM`, `3 = Admin`).
    pub security: u8,
    /// Session-scoped fallback for `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS` (`35`).
    pub can_see_all_sec_levels_in_who: bool,
    /// Session-scoped fallback for `RBAC_PERM_TWO_SIDE_WHO_LIST` (`28`).
    pub can_two_side_who_list: bool,
}

impl PlayerDirectoryIdentityLikeCpp {
    pub fn new(
        player_name: impl Into<String>,
        account_id: u32,
        recruiter_id: u32,
        race: u8,
        class: u8,
        sex: u8,
        active_expansion: u8,
    ) -> Self {
        Self::new_with_bnet(
            player_name,
            account_id,
            0,
            recruiter_id,
            race,
            class,
            sex,
            active_expansion,
            "enUS",
            None,
        )
    }

    pub fn new_with_bnet(
        player_name: impl Into<String>,
        account_id: u32,
        battlenet_account_id: u32,
        recruiter_id: u32,
        race: u8,
        class: u8,
        sex: u8,
        active_expansion: u8,
        locale: impl Into<String>,
        player_handle: Option<PlayerHandle>,
    ) -> Self {
        Self {
            player_name: player_name.into(),
            locale: locale.into(),
            player_handle,
            cannot_earn_achievements: false,
            timezone_offset_minutes: 0,
            can_be_game_master: false,
            can_join_dungeon_finder: true,
            security: 0,
            can_see_all_sec_levels_in_who: false,
            can_two_side_who_list: false,
            account_id,
            battlenet_account_id,
            recruiter_id,
            race,
            class,
            sex,
            native_sex: sex,
            declined_names: None,
            active_expansion,
        }
    }

    pub(crate) fn take_player_handle(&mut self) -> Option<PlayerHandle> {
        self.player_handle.take()
    }
}

impl super::PlayerRegistry {
    pub(crate) fn recipient_timezone(&self, target: super::PlayerRegistration) -> Option<i32> {
        let entry = self.entries.get(&target.guid)?;
        (entry.generation == target.generation).then_some(entry.identity.timezone_offset_minutes)
    }
}
