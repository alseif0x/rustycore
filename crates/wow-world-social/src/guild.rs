//! Represented guild fixtures and flag queries owned by Social.

#[cfg(test)]
use crate::PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP;
use crate::SessionSocialLimits;
use wow_world_core::session::HubRef;

impl SessionSocialLimits {
    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn represented_guild_state_for_test_like_cpp(
        &self,
    ) -> wow_entities::PlayerGuildState {
        wow_entities::PlayerGuildState {
            guild_id: (self
                .guild_test_fixture_like_cpp
                .represented_guild_id_like_cpp
                != 0)
                .then_some(
                    self.guild_test_fixture_like_cpp
                        .represented_guild_id_like_cpp,
                ),
            invited_guild_id: (self
                .guild_test_fixture_like_cpp
                .represented_guild_id_invited_like_cpp
                != 0)
                .then_some(
                    self.guild_test_fixture_like_cpp
                        .represented_guild_id_invited_like_cpp,
                ),
            rank_id: None,
            authority_complete: self
                .guild_test_fixture_like_cpp
                .represented_guild_id_authority_complete_like_cpp,
        }
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn mutate_represented_guild_state_for_test_like_cpp<R>(
        &mut self,
        mut state: wow_entities::PlayerGuildState,
        mutate: impl FnOnce(&mut wow_entities::PlayerGuildState) -> R,
    ) -> R {
        let result = mutate(&mut state);
        self.guild_test_fixture_like_cpp
            .represented_guild_id_like_cpp = state.guild_id.unwrap_or(0);
        self.guild_test_fixture_like_cpp
            .represented_guild_id_invited_like_cpp = state.invited_guild_id.unwrap_or(0);
        self.guild_test_fixture_like_cpp
            .represented_guild_id_authority_complete_like_cpp = state.authority_complete;
        result
    }

    #[cfg(any(test, feature = "test-fixtures"))]
    pub(crate) fn record_represented_guild_accept_invite_for_test_like_cpp(
        &mut self,
        guild_id: u64,
    ) {
        self.guild_test_fixture_like_cpp
            .represented_guild_accept_invites_like_cpp
            .push(guild_id);
    }

    #[cfg(test)]
    pub(crate) fn represented_guild_accept_invites_like_cpp(&self) -> &[u64] {
        &self
            .guild_test_fixture_like_cpp
            .represented_guild_accept_invites_like_cpp
    }

    #[cfg(test)]
    pub(crate) fn represented_auto_decline_guild_invites_like_cpp(&self, hub: HubRef<'_>) -> bool {
        let Some(guid) = hub.core.player_guid() else {
            return false;
        };

        hub.core
            .canonical_player_has_player_flag_like_cpp(
                guid,
                PLAYER_FLAGS_AUTO_DECLINE_GUILD_LIKE_CPP,
            )
            .unwrap_or(false)
    }
}

/// Snapshot the represented guild membership from the canonical Player, or from
/// the fixture state when the session has no player handle under a fixture build.
/// Test-only mutation of the represented guild snapshot, shared by the World
/// shell and the social guild handler context so neither duplicates it.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn mutate_player_guild_state_for_test_like_cpp<R>(
    hub: &HubRef<'_>,
    social: &mut SessionSocialLimits,
    f: impl FnOnce(&mut wow_entities::PlayerGuildState) -> R,
) -> Option<R> {
    let state = player_guild_state_snapshot_like_cpp(hub, social)?;
    Some(social.mutate_represented_guild_state_for_test_like_cpp(state, f))
}

pub fn player_guild_state_snapshot_like_cpp(
    hub: &HubRef<'_>,
    social: &SessionSocialLimits,
) -> Option<wow_entities::PlayerGuildState> {
    let canonical = hub
        .core
        .with_owned_player_like_cpp(|player| player.guild_state_like_cpp());
    #[cfg(any(test, feature = "test-fixtures"))]
    if canonical.is_none() && hub.core.player_handle_like_cpp.is_none() {
        return Some(social.represented_guild_state_for_test_like_cpp());
    }
    #[cfg(not(any(test, feature = "test-fixtures")))]
    let _ = social;
    canonical
}

/// C++ `Player::GetGuildId` as the represented authority resolves it: the guild
/// id is only trusted once the canonical guild state is complete.
pub fn resolved_represented_guild_id_like_cpp(
    hub: &HubRef<'_>,
    social: &SessionSocialLimits,
) -> Option<u64> {
    let state = player_guild_state_snapshot_like_cpp(hub, social)?;
    state
        .authority_complete
        .then_some(state.guild_id.unwrap_or(0))
}

/// C++ `PLAYER_FLAGS_GUILD_LEVEL_ENABLED` (`Player.h:452`).
pub const PLAYER_FLAGS_GUILD_LEVEL_ENABLED_LIKE_CPP: u32 = 0x1000_0000;

/// C++ `Player::SetInGuild` (`Player.cpp:7216-7228`): updates canonical guild ID,
/// `UnitData::GuildGUID` (`HighGuid::Guild`), and `PLAYER_FLAGS_GUILD_LEVEL_ENABLED`.
pub fn apply_player_in_guild_with_realm_like_cpp(
    player: &mut wow_entities::Player,
    realm_id: u16,
    guild_id: u64,
) {
    player.set_guild_id_like_cpp(guild_id);
    if guild_id != 0 {
        let guild_guid = wow_core::ObjectGuid::create_guild(
            wow_core::guid::HighGuid::Guild,
            realm_id,
            guild_id as i64,
        );
        player.unit_mut().set_guild_guid_like_cpp(guild_guid);
        player.set_player_flag(PLAYER_FLAGS_GUILD_LEVEL_ENABLED_LIKE_CPP);
    } else {
        player
            .unit_mut()
            .set_guild_guid_like_cpp(wow_core::ObjectGuid::EMPTY);
        player.remove_player_flag(PLAYER_FLAGS_GUILD_LEVEL_ENABLED_LIKE_CPP);
    }
}

pub fn set_represented_guild_id_like_cpp<H: crate::SocialSessionHostLikeCpp>(
    host: &mut H,
    guild_id: u64,
) -> bool {
    host.core()
        .invalidate_canonical_player_spell_hit_aura_authority_like_cpp();
    let realm_id = host.core().realm_id();
    let canonical = host
        .core()
        .with_owned_player_mut_like_cpp(|player| {
            apply_player_in_guild_with_realm_like_cpp(player, realm_id, guild_id)
        })
        .is_some();
    #[cfg(any(test, feature = "test-fixtures"))]
    if host.test_fixtures_ref_like_cpp().is_some()
        && !canonical
        && host.core().player_handle_like_cpp.is_none()
    {
        return {
            let (social, hub) = host.split_social_mut();
            mutate_player_guild_state_for_test_like_cpp(&hub.shared(), social, |state| {
                state.guild_id = (guild_id != 0).then_some(guild_id);
                state.authority_complete = true;
            })
        }
        .is_some();
    }
    canonical
}

#[cfg(test)]
mod guild_unit_fields_tests {
    use super::*;

    #[test]
    fn apply_player_in_guild_with_realm_updates_unit_guild_guid_and_flag_like_cpp() {
        let mut player = wow_entities::Player::new(Some(9), false);
        apply_player_in_guild_with_realm_like_cpp(&mut player, 1, 9901);

        let expected = wow_core::ObjectGuid::create_guild(wow_core::guid::HighGuid::Guild, 1, 9901);
        assert_eq!(player.guild_state_like_cpp().guild_id, Some(9901));
        assert_eq!(player.unit().guild_guid_like_cpp(), expected);
        assert!(player.has_player_flag(PLAYER_FLAGS_GUILD_LEVEL_ENABLED_LIKE_CPP));
        assert!(
            player
                .unit()
                .unit_data_changes_mask()
                .is_set(wow_entities::UNIT_DATA_GUILD_GUID_PARENT_BIT)
        );
        assert!(
            player
                .unit()
                .unit_data_changes_mask()
                .is_set(wow_entities::UNIT_DATA_GUILD_GUID_BIT)
        );

        apply_player_in_guild_with_realm_like_cpp(&mut player, 1, 0);
        assert_eq!(player.guild_state_like_cpp().guild_id, None);
        assert_eq!(
            player.unit().guild_guid_like_cpp(),
            wow_core::ObjectGuid::EMPTY
        );
        assert!(!player.has_player_flag(PLAYER_FLAGS_GUILD_LEVEL_ENABLED_LIKE_CPP));
    }
}
