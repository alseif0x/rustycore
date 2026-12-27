// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The represented reputation and force-deselect spell effects (#1363 slice
//! 12b3, the 12b5 pair), moved from the World `session/spell_effects`: the
//! reputation change through the Player's `ReputationMgr`, and the
//! force-deselect evidence recorded into the social state. The duel effect
//! and its two duel-state steps followed from the World `session/social/duel.rs`
//! in slice 12b5.

use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_world_core::session::ReputationGainSourceLikeCpp;
use wow_world_core::session::mailbox::SessionCommand;

use crate::{SocialSessionHostLikeCpp, calculate_reputation_gain_like_cpp};

#[cfg(any(test, feature = "test-fixtures"))]
const DEFAULT_VISIBILITY_DISTANCE_YARDS_LIKE_CPP: u32 = 100;

/// C++ `Spell::EffectReputation`.
///
/// Represented boundary: current player target only. This follows the C++
/// spell-source reputation formula and `ReputationMgr::ModifyReputation`
/// packet path; generic player targets, persistence and script callbacks
/// remain outside this bounded slice.
pub fn apply_reputation_effect_like_cpp<H: SocialSessionHostLikeCpp>(
    host: &mut H,
    damage: i32,
    misc_value: i32,
    target_guid: ObjectGuid,
) -> bool {
    let Some(player_guid) = host.player_guid() else {
        return false;
    };
    if target_guid != player_guid {
        return false;
    }
    let Ok(faction_id) = u32::try_from(misc_value) else {
        return false;
    };
    let Some(faction_store) = host.hub_ref().catalogs.faction_store().map(Arc::clone) else {
        return false;
    };
    let Some(faction_entry) = faction_store.get(faction_id).cloned() else {
        return false;
    };

    let reputation = calculate_reputation_gain_like_cpp(
        host,
        ReputationGainSourceLikeCpp::Spell,
        0,
        damage,
        faction_id,
        false,
    );

    let reputation_spillover_template_store = host
        .hub_ref()
        .catalogs
        .reputation_spillover_template_store()
        .map(Arc::clone);
    let friendship_rep_reaction_store = host
        .hub_ref()
        .catalogs
        .friendship_rep_reaction_store()
        .map(Arc::clone);
    let paragon_reputation_store = host
        .hub_ref()
        .catalogs
        .paragon_reputation_store()
        .map(Arc::clone);
    let currency_types_store = host
        .hub_ref()
        .catalogs
        .currency_types_store()
        .map(Arc::clone);
    let db_spillover_template = reputation_spillover_template_store
        .as_deref()
        .and_then(|store| store.get(faction_id));
    let options = wow_progression::mgr::SetReputationOptionsLikeCpp {
        incremental: true,
        spillover_only: false,
        no_spillover: false,
        reputation_gain_rate: host.hub_ref().config.reputation_rates_like_cpp().gain,
        paragon_reward_quest_status_none_like_cpp: true,
        renown_current_level_like_cpp: 0,
        renown_currency_increased_cap_quantity_like_cpp: 0,
        player_race: host.hub_ref().player_race_like_cpp(),
        player_class: host.hub_ref().player_class_like_cpp(),
    };
    let Some((outcome, packet, rep_snapshot)) =
        host.hub_mut().mutate_reputation_mgr_like_cpp(|mgr| {
            let outcome = mgr.set_reputation_like_cpp(
                &faction_entry,
                reputation,
                options,
                &faction_store,
                db_spillover_template,
                friendship_rep_reaction_store.as_deref(),
                paragon_reputation_store.as_deref(),
                currency_types_store.as_deref(),
            );
            let packet = outcome.send_state_rep_list_id.map(|rep_list_id| {
                wow_world_core::session::set_faction_standing_packet_like_cpp(
                    mgr,
                    Some(rep_list_id),
                )
            });
            let rep_snapshot =
                wow_world_core::session::collect_reputation_criteria_snapshot_like_cpp(
                    mgr,
                    &outcome,
                    &faction_store,
                    options.player_race,
                    options.player_class,
                );
            (outcome, packet, rep_snapshot)
        })
    else {
        return false;
    };
    if let Some(packet) = packet {
        host.send_packet(&packet);
    }
    host.hub_ref()
        .dispatch_reputation_criteria_snapshot_like_cpp(&rep_snapshot);
    outcome.applied
}

/// C++ `Spell::EffectForceDeselect` (`SpellEffects.cpp:3722-3755`):
/// delivers `SMSG_BREAK_TARGET` + `SMSG_CLEAR_TARGET` on `CONNECTION_TYPE_INSTANCE`
/// strictly outside `MapManager` to nearby same-phase hostile players with
/// `HaveAtClient(caster)`, and stops attacking non-threat-list units (pets/charmed
/// attackers targeting the caster).
pub fn apply_force_deselect_effect_like_cpp<H: SocialSessionHostLikeCpp>(host: &mut H) -> bool {
    let Some(caster_guid) = host.player_guid() else {
        return false;
    };
    let faction_templates = host
        .hub_ref()
        .catalogs
        .faction_template_store()
        .map(Arc::clone);
    let live_outcome = wow_world_core::session::execute_force_deselect_on_canonical_map_like_cpp(
        host.core(),
        caster_guid,
        faction_templates.as_deref(),
    );

    #[cfg(any(test, feature = "test-fixtures"))]
    if let Some(social) = host.social_limits_for_test_like_cpp() {
        use wow_packet::ServerPacket;
        let break_target_packet_bytes = wow_packet::packets::combat::BreakTarget {
            unit_guid: caster_guid,
        }
        .to_bytes();
        let clear_target_packet_bytes =
            wow_packet::packets::spell::ClearTarget { guid: caster_guid }.to_bytes();

        social.record_represented_force_deselect_for_test_like_cpp(
            crate::RepresentedForceDeselectLikeCpp {
                caster_guid,
                visibility_range_yards: live_outcome
                    .map_or(DEFAULT_VISIBILITY_DISTANCE_YARDS_LIKE_CPP, |o| {
                        o.visibility_range_yards
                    }),
                break_target_packet_bytes,
                clear_target_packet_bytes,
                hostile_visible_fanout_unrepresented: live_outcome.is_none(),
                attacker_pet_attack_stop_unrepresented: live_outcome.is_none(),
            },
        );
    }
    #[cfg(not(any(test, feature = "test-fixtures")))]
    let _ = live_outcome;
    true
}

fn set_represented_duel_arbiter_guid_like_cpp<H: SocialSessionHostLikeCpp>(
    host: &mut H,
    guid: Option<ObjectGuid>,
) {
    let (state, mut hub) = host.split_social_mut();
    crate::set_represented_duel_arbiter_guid_like_cpp(&mut hub, state, guid);
}
fn set_represented_duel_state_like_cpp<H: SocialSessionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    opponent_guid: ObjectGuid,
    state: wow_entities::PlayerDuelStateLikeCpp,
) {
    let mut hub = host.hub_mut();
    crate::set_represented_duel_state_like_cpp(&mut hub, player_guid, opponent_guid, state);
}
/// C++ `Spell::EffectDuel` (`SpellEffects.cpp:3183-3261`).
///
/// Validates non-self target, no active duel on either player, social ignore list,
/// and `AreaFlags::AllowDueling` (`AreaTableStore`) for both caster and target,
/// then spawns the midpoint arbiter `GameObject` on the canonical `Map`, sets
/// `Challenged` duel state + `DuelArbiter` on both players, and sends `SMSG_DUEL_REQUESTED`.
pub fn apply_duel_effect_like_cpp<H: SocialSessionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    gameobject_entry: i32,
    target_guid: ObjectGuid,
) -> bool {
    let Some(player_guid) = host.player_guid() else {
        return false;
    };
    if target_guid == player_guid || gameobject_entry <= 0 {
        return false;
    }
    let Some((caster_has_duel, caster_area_id)) = host
        .core()
        .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
            let area = player.unit().world().area_id();
            let area = if area != 0 {
                area
            } else {
                player.gameplay_state().world_local.area_id_like_cpp()
            };
            (player.duel_info_like_cpp().is_some(), area)
        })
    else {
        return false;
    };
    if caster_has_duel {
        return false;
    }
    let caster_account_guid =
        wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(host.core());
    let Some((target_has_duel, target_ignores_caster, target_area_id)) = host
        .core()
        .mutate_canonical_player_by_guid_like_cpp(target_guid, |player| {
            let area = {
                let a = player.unit().world().area_id();
                if a != 0 {
                    a
                } else {
                    player.gameplay_state().world_local.area_id_like_cpp()
                }
            };
            (
                player.duel_info_like_cpp().is_some(),
                player
                    .gameplay_state()
                    .has_ignore_like_cpp(player_guid, caster_account_guid),
                area,
            )
        })
    else {
        return false;
    };
    if target_has_duel || target_ignores_caster {
        return false;
    }

    if let Some(area_store) = host.hub_ref().catalogs.area_table_store() {
        let caster_disallowed = area_store
            .get(caster_area_id)
            .is_some_and(|entry| !entry.allows_dueling_like_cpp());
        let target_disallowed = area_store
            .get(target_area_id)
            .is_some_and(|entry| !entry.allows_dueling_like_cpp());
        if caster_disallowed || target_disallowed {
            use wow_packet::ServerPacket;
            let failed = wow_packet::packets::spell::CastFailed {
                cast_id: ObjectGuid::EMPTY,
                spell_id,
                visual: Default::default(),
                reason: wow_constants::SpellCastResult::NoDueling as i32,
                fail_arg1: 0,
                fail_arg2: 0,
            };
            host.send_raw_packet(&failed.to_bytes());
            return false;
        }
    }

    let map_id = host.core().player_map_id_like_cpp();
    let arbiter_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        map_id,
        0,
        gameobject_entry as u32,
        i64::from(spell_id.max(0) as u32),
    );
    let requested_by_wow_account =
        ObjectGuid::create_global(HighGuid::WowAccount, 0, host.core().account_id as i64);

    if !wow_world_entities::spawn_duel_arbiter_from_core_like_cpp(
        host.core(),
        player_guid,
        target_guid,
        gameobject_entry as u32,
        spell_id.max(0) as u32,
        arbiter_guid,
        false,
    ) {
        set_represented_duel_state_like_cpp(
            host,
            player_guid,
            target_guid,
            wow_entities::PlayerDuelStateLikeCpp::Challenged,
        );
        set_represented_duel_state_like_cpp(
            host,
            target_guid,
            player_guid,
            wow_entities::PlayerDuelStateLikeCpp::Challenged,
        );
    }
    set_represented_duel_arbiter_guid_like_cpp(host, Some(arbiter_guid));

    use wow_packet::ServerPacket;
    let packet = wow_packet::packets::misc::DuelRequested {
        arbiter_guid,
        requested_by_guid: player_guid,
        requested_by_wow_account,
        to_the_death: false,
    };
    let packet_bytes = packet.to_bytes();
    host.send_raw_packet(&packet_bytes);
    host.core().try_send_connected_player_command_like_cpp(
        target_guid,
        SessionCommand::SendRepresentedDuelRequestedLikeCpp(
            wow_world_core::session::mailbox::SendRepresentedDuelRequestedLikeCppCommand {
                arbiter_guid,
                packet_bytes,
            },
        ),
    );

    #[cfg(any(test, feature = "test-fixtures"))]
    if let Some(social) = host.social_limits_for_test_like_cpp() {
        social.record_represented_duel_request_for_test_like_cpp(
            crate::RepresentedDuelRequestedLikeCpp {
                target_guid,
                arbiter_guid,
                gameobject_entry: gameobject_entry as u32,
                to_the_death: false,
            },
        );
    }
    true
}
