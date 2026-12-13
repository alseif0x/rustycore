// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

#![cfg(test)]

use std::sync::Arc;

use tracing::debug;
use wow_constants::UnitFlags;
use wow_core::ObjectGuid;
use wow_entities::{
    Player, PlayerCollectionStateLikeCpp, PlayerCufProfile, PlayerEffectiveCombatStatsLikeCpp,
    PlayerRestState, RepresentedAuraEffectLikeCpp,
};
use wow_persistence::{
    CharacterEnumerationPersistencePortLikeCpp, GossipCatalogPersistencePortLikeCpp,
    InstanceLockPersistencePortLikeCpp, MapCorpsePersistencePortLikeCpp,
    PacketSpoofBanPersistencePortLikeCpp, PlayerNameQueryPersistencePortLikeCpp,
    RepresentedGroupPersistencePortLikeCpp, SocialPersistencePortLikeCpp,
    VoidStoragePersistencePortLikeCpp,
};
use wow_world_core::session::player_cuf_profile_from_packet_like_cpp;

use crate::handlers::test_support::session_helpers::{
    set_xp_rest_bonus, with_owned_player_mut_for_rest,
};
use crate::session::{LootMoneyPersistenceErrorLikeCpp, WorldSession};

// persistence/plans
pub(crate) async fn persist_player_gold_checked(
    session: &WorldSession,
    money: u64,
) -> Result<(), LootMoneyPersistenceErrorLikeCpp> {
    let (state, hub) = crate::session::split_lifecycle_ref(session);
    state.persist_player_gold_checked_like_cpp(hub, money).await
}

pub(crate) fn set_char_enum_port(
    session: &mut WorldSession,
    port: Arc<dyn CharacterEnumerationPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_character_enumeration_persistence_port_like_cpp(port)
}

pub(crate) fn set_packet_spoof_ban_port(
    session: &mut WorldSession,
    port: Arc<dyn PacketSpoofBanPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_packet_spoof_ban_persistence_port_like_cpp(port)
}

pub(crate) fn set_void_storage_port(
    session: &mut WorldSession,
    port: Arc<dyn VoidStoragePersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_void_storage_persistence_port_like_cpp(port)
}

pub(crate) fn set_social_port(
    session: &mut WorldSession,
    port: Arc<dyn SocialPersistencePortLikeCpp>,
) {
    session.lifecycle.set_social_persistence_port_like_cpp(port)
}

pub(crate) fn set_map_corpse_port(
    session: &mut WorldSession,
    port: Arc<dyn MapCorpsePersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_map_corpse_persistence_port_like_cpp(port)
}

pub(crate) fn set_rep_group_port(
    session: &mut WorldSession,
    port: Arc<dyn RepresentedGroupPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_represented_group_persistence_port_like_cpp(port)
}

pub(crate) fn set_gossip_catalog_port(
    session: &mut WorldSession,
    port: Arc<dyn GossipCatalogPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_gossip_catalog_persistence_port_like_cpp(port)
}

pub(crate) fn set_player_name_query_port(
    session: &mut WorldSession,
    port: Arc<dyn PlayerNameQueryPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_player_name_query_persistence_port_like_cpp(port)
}

pub(crate) fn set_instance_lock_port(
    session: &mut WorldSession,
    port: Arc<dyn InstanceLockPersistencePortLikeCpp>,
) {
    session
        .lifecycle
        .set_instance_lock_persistence_port_like_cpp(port)
}

pub(crate) async fn set_acct_data_persisted(
    session: &mut WorldSession,
    data_type: u8,
    time: i64,
    data: String,
) -> bool {
    let (state, mut hub) = crate::session::split_lifecycle_mut(session);
    state
        .set_account_data_persisted_like_cpp(&mut hub, data_type, time, data)
        .await
}

// canonical_access/operations
pub(crate) fn mutate_player_unit_pres<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut Player) -> R,
) -> Option<R> {
    session
        .core
        .mutate_player_unit_presentation_like_cpp(mutate)
}

pub(crate) fn canonical_effective_combat_stats(
    session: &WorldSession,
) -> Option<PlayerEffectiveCombatStatsLikeCpp> {
    session
        .core
        .canonical_player_effective_combat_stats_like_cpp()
}

pub(crate) fn with_owned_player<R>(
    session: &WorldSession,
    f: impl FnOnce(&Player) -> R,
) -> Option<R> {
    session.core.with_owned_player_like_cpp(f)
}

pub(crate) fn mutate_canonical_player_by_guid<R>(
    session: &WorldSession,
    guid: ObjectGuid,
    f: impl FnOnce(&mut Player) -> R,
) -> Option<R> {
    session
        .core
        .mutate_canonical_player_by_guid_like_cpp(guid, f)
}

pub(crate) fn canonical_player_has_flag(
    session: &WorldSession,
    guid: ObjectGuid,
    flag: u32,
) -> Option<bool> {
    session
        .core
        .canonical_player_has_player_flag_like_cpp(guid, flag)
}

pub(crate) fn canonical_player_snapshot<R>(
    session: &WorldSession,
    f: impl FnOnce(&Player) -> R,
) -> Option<R> {
    session.core.canonical_player_snapshot_like_cpp(f)
}

pub(crate) fn with_owned_player_mut<R>(
    session: &WorldSession,
    f: impl FnOnce(&mut Player) -> R,
) -> Option<R> {
    session.core.with_owned_player_mut_like_cpp(f)
}

pub(crate) fn mutate_canonical_player<R>(
    session: &WorldSession,
    f: impl FnOnce(&mut Player) -> R,
) -> Option<R> {
    session.core.mutate_canonical_player_like_cpp(f)
}

pub(crate) fn mutate_player_collection_state<R>(
    session: &mut WorldSession,
    mutate: impl FnOnce(&mut PlayerCollectionStateLikeCpp) -> R,
) -> Option<R> {
    crate::session::hub_mut(session).mutate_player_collection_state_like_cpp(mutate)
}

pub(crate) fn owned_player_cuf_profiles(
    session: &WorldSession,
) -> Option<(Vec<Option<PlayerCufProfile>>, bool)> {
    let canonical = session.core.with_owned_player_like_cpp(|player| {
        let state = player.gameplay_state();
        (state.cuf_profiles.clone(), state.cuf_profiles_loaded)
    });
    if canonical.is_some() {
        return canonical;
    }

    if session.core.player_handle_like_cpp.is_none() {
        return Some((
            session
                .fixtures
                .presentation
                .cuf_profiles_like_cpp
                .iter()
                .map(|profile| profile.clone().map(player_cuf_profile_from_packet_like_cpp))
                .collect(),
            session.fixtures.presentation.cuf_profiles_loaded_like_cpp,
        ));
    }
    None
}

// rest_progression
pub(crate) fn rep_xp_rest_bonus(session: &WorldSession) -> f32 {
    crate::session::hub_ref(session).represented_xp_rest_bonus_like_cpp()
}

pub(crate) fn rep_xp_rest_state(session: &WorldSession) -> u8 {
    crate::session::hub_ref(session).represented_xp_rest_state_like_cpp()
}

pub(crate) fn rep_xp_rest_threshold(session: &WorldSession) -> u32 {
    crate::session::hub_ref(session).represented_xp_rest_threshold_like_cpp()
}

pub(crate) fn rep_is_resting(session: &WorldSession) -> bool {
    crate::session::hub_ref(session).represented_is_resting_like_cpp()
}

pub(crate) fn rep_action_button_db_ctx(session: &WorldSession) -> Option<(u8, i32)> {
    crate::session::hub_ref(session).represented_action_button_db_context_like_cpp()
}

pub(crate) fn rep_xp_rest_info_changed_since(
    session: &WorldSession,
    old_rest_bonus: f32,
    old_rest_state: u8,
) -> bool {
    crate::session::hub_ref(session)
        .represented_xp_rest_info_changed_since_like_cpp(old_rest_bonus, old_rest_state)
}

pub(crate) fn player_rest_state_snapshot(session: &WorldSession) -> Option<PlayerRestState> {
    crate::session::hub_ref(session).player_rest_state_snapshot_like_cpp()
}

pub(crate) fn add_rep_xp_rest_bonus(session: &mut WorldSession, rest_bonus: f32) -> u8 {
    if session.core.player_handle_like_cpp.is_none() {
        let Some(current) = crate::session::hub_ref(session).resolved_xp_rest_bonus_like_cpp()
        else {
            return 0;
        };
        return set_xp_rest_bonus(session, current + rest_bonus);
    }
    let at_max = crate::session::hub_ref(session).player_is_at_configured_max_level_like_cpp();
    let raf = session.represented_recruit_a_friend_xp_rest_state_applies_like_cpp();
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.add_xp_rest_bonus_like_cpp(rest_bonus, at_max, raf)
        })
        .unwrap_or(0)
}

pub(crate) fn fixture_take_xp_rest_bonus(
    session: &mut WorldSession,
    xp: u32,
    victim: ObjectGuid,
) -> (u32, u8) {
    let wow_world_core::session::state::SessionFixtures {
        identity,
        progression,
        movement,
        auras,
        ..
    } = &mut session.fixtures;
    let player = session
        .core
        .xp_gain_access_like_cpp(&session.catalogs, &session.config);
    wow_world_quest::QuestRewardCx::take_represented_xp_rest_bonus_for_fixture_from_selected_access_like_cpp(
        player,
        &session.social,
        &session.config,
        cfg!(test),
        &identity.player_level,
        &movement.player_position,
        &progression.player_next_level_xp,
        &mut progression.rest_mgr_test_fixture_like_cpp,
        &auras.player_aura_authority_complete_like_cpp,
        &auras.player_spell_hit_aura_authority_tombstoned_like_cpp,
        &auras.visible_auras,
        &auras.canonical_threat_aura_snapshots_like_cpp,
        xp,
        victim,
    )
}

pub(crate) fn take_rep_xp_rest_bonus(
    session: &mut WorldSession,
    xp: u32,
    victim: ObjectGuid,
) -> (u32, u8) {
    if victim.is_empty() {
        return (0, 0);
    }
    if session
        .core
        .with_owned_player_for_rest_like_cpp(|_| ())
        .is_none()
    {
        return fixture_take_xp_rest_bonus(session, xp, victim);
    }
    let Some(pct) = crate::session::hub_ref(session)
        .resolved_total_represented_aura_modifier_like_cpp(
            RepresentedAuraEffectLikeCpp::ModRestedXpConsumption,
        )
    else {
        return (0, 0);
    };
    let at_max = crate::session::hub_ref(session).player_is_at_configured_max_level_like_cpp();
    let raf = session.represented_recruit_a_friend_xp_rest_state_applies_like_cpp();
    with_owned_player_mut_for_rest(session, |player| {
        player.take_xp_rest_bonus_like_cpp(xp, pct, at_max, raf)
    })
    .unwrap_or((0, 0))
}

// player_presentation
pub(crate) fn rep_shapeshift_form(session: &WorldSession) -> Option<u32> {
    crate::session::hub_ref(session).represented_shapeshift_form_like_cpp()
}

pub(crate) fn player_unit_pres_snapshot(session: &WorldSession) -> Option<(UnitFlags, i32, f32)> {
    crate::session::hub_ref(session).player_unit_presentation_snapshot_like_cpp()
}

pub(crate) fn rep_eject_passenger(session: &mut WorldSession, passenger_guid: ObjectGuid) -> bool {
    crate::session::hub_mut(session).represented_eject_passenger_like_cpp(passenger_guid)
}

pub(crate) fn set_rep_shapeshift_form(session: &mut WorldSession, form_id: u32) -> bool {
    session.core.set_shapeshift_form_with_fixture_like_cpp(
        form_id,
        cfg!(test),
        &mut session.fixtures.auras.represented_shapeshift_form_like_cpp,
    )
}

pub(crate) fn rep_primary_spec_id(session: &WorldSession) -> Option<u32> {
    let canonical = session
        .core
        .with_owned_player_like_cpp(Player::primary_specialization_id_like_cpp);
    if canonical.is_none() && session.core.player_handle_like_cpp.is_none() {
        return Some(
            session
                .fixtures
                .progression
                .represented_primary_specialization_id_like_cpp,
        );
    }
    canonical
}

pub(crate) fn set_rep_primary_spec_id(session: &mut WorldSession, spec_id: u32) -> bool {
    let canonical = session
        .core
        .with_owned_player_mut_like_cpp(|player| player.set_primary_specialization(spec_id))
        .is_some();
    if canonical || session.core.player_handle_like_cpp.is_none() {
        session
            .fixtures
            .progression
            .represented_primary_specialization_id_like_cpp = spec_id;
        return true;
    }
    canonical
}

pub(crate) fn apply_far_sight(session: &mut WorldSession, enable: bool) {
    if !enable {
        if let Some(player_guid) = session.player_guid() {
            session
                .visibility
                .set_represented_seer_guid_fixture_like_cpp(Some(player_guid));
        }
        return;
    }

    let Some(target) = ({
        let (s, h) = crate::session::split_visibility_ref(session);
        s.current_canonical_farsight_object_like_cpp(h)
    }) else {
        debug!("CMSG_FAR_SIGHT enable requested with no current viewpoint");
        return;
    };
    if {
        let (state, hub) = crate::session::split_instances_ref(session);
        state.canonical_map_has_seer_like_object_like_cpp(hub, target)
    } {
        session
            .visibility
            .set_represented_seer_guid_fixture_like_cpp(Some(target));
    } else {
        debug!("CMSG_FAR_SIGHT enable target {:?} is not resoluble", target);
    }
}
