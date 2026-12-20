// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live PvP spell-damage and `Player::RewardHonor` honorable-kill caller
//! (`Player.cpp:6532-6661`, `KillRewarder.cpp:135-140`, `L4` / `#48`).

use wow_constants::{DeathState, Team};
use wow_core::ObjectGuid;
use wow_data::map::MAP_ARENA;
use wow_packet::packets::combat::{PvpCredit, SpellNonMeleeDamageLog};
use wow_world_instances::BgTeamLikeCpp;

use crate::creature_damage::CreatureDamageHostLikeCpp;

/// C++ `SPELL_AURA_PLAYER_INACTIVE` (`Battleground.h:112`).
pub const SPELL_AURA_PLAYER_INACTIVE_LIKE_CPP: i32 = 43_681;

fn team_for_race_like_cpp(race: u8) -> Team {
    match race {
        1 | 3 | 4 | 7 | 11 => Team::Alliance,
        2 | 5 | 6 | 8 | 10 => Team::Horde,
        _ => Team::Other,
    }
}

fn bg_team_for_team_like_cpp(team: Team) -> Option<BgTeamLikeCpp> {
    match team {
        Team::Alliance => Some(BgTeamLikeCpp::Alliance),
        Team::Horde => Some(BgTeamLikeCpp::Horde),
        Team::Other => None,
    }
}

/// C++ `Player::RewardHonor` victim rank mapping (`Player.cpp:6589-6602`):
/// title `1..=14` -> `title + 4` (`5..=18`), `15..=28` -> `title - 14 + 4` (`5..=18`),
/// otherwise rank `0` and empty target GUID.
fn pvp_credit_target_and_rank_like_cpp(
    victim_guid: ObjectGuid,
    victim_title: i32,
) -> (ObjectGuid, i32) {
    if (1..=14).contains(&victim_title) {
        (victim_guid, victim_title + 4)
    } else if (15..=28).contains(&victim_title) {
        (victim_guid, victim_title - 14 + 4)
    } else {
        (ObjectGuid::EMPTY, 0)
    }
}

struct PvpHitOutcome {
    pre_hit_health: u64,
    final_damage: u32,
    absorbed: u32,
    killed: bool,
    killer_level: u8,
    killer_team: Team,
    killer_alive: bool,
    killer_inactive: bool,
    victim_level: u8,
    victim_team: Team,
    victim_no_pvp_credit: bool,
    victim_title: i32,
}

/// Apply direct spell damage from a player caster onto another canonical player on
/// the same map, then run the C++ `Player::RewardHonor` honorable-kill reward path
/// strictly outside `MapManager` (`Player.cpp:6532-6661`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_pvp_spell_damage_and_honor_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    spell_id: Option<i32>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    damage_amount: u32,
    spell_school_mask: u32,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    tap_group_guids: &[ObjectGuid],
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    let caster_is_session_player = caster_guid == player_guid;
    let (map_id, instance_id) = host.core().current_runtime_map_key_like_cpp();
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return Err("Canonical MapManager unavailable");
    };

    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let outcome: Option<PvpHitOutcome> = {
        let Ok(mut mgr) = manager.lock() else {
            return Err("Canonical MapManager lock poisoned");
        };
        let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return Ok(());
        };
        let (killer_level, killer_team, killer_alive, killer_inactive) = map_entry
            .map()
            .get_typed_player(player_guid)
            .map(|p| {
                let unit = p.unit();
                let inactive = unit
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == SPELL_AURA_PLAYER_INACTIVE_LIKE_CPP);
                (
                    unit.data().level.clamp(0, i32::from(u8::MAX)) as u8,
                    team_for_race_like_cpp(unit.data().race),
                    unit.is_alive(),
                    inactive,
                )
            })
            .unwrap_or((1, Team::Other, false, false));

        let Some(victim) = map_entry.map_mut().get_typed_player_mut(target_guid) else {
            return Ok(());
        };
        if !victim.unit().is_alive() {
            return Ok(());
        }
        let victim_level = victim.unit().data().level.clamp(0, i32::from(u8::MAX)) as u8;
        let victim_team = team_for_race_like_cpp(victim.unit().data().race);
        let victim_title = victim.data().player_title;
        let victim_no_pvp_credit = victim
            .unit()
            .subsystems()
            .auras
            .applied_aura_types
            .get(&wow_data::spell::aura_types::SPELL_AURA_NO_PVP_CREDIT)
            .is_some_and(|v| !v.is_empty())
            || spell_store.as_deref().is_some_and(|store| {
                victim
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|app| {
                        store.get(app.spell_id).is_some_and(|sp| {
                            sp.effects().iter().any(|eff| {
                                1_u32
                                    .checked_shl(eff.effect_index)
                                    .is_some_and(|bit| app.effect_mask & bit != 0)
                                    && eff.effect_aura
                                        == wow_data::spell::aura_types::SPELL_AURA_NO_PVP_CREDIT
                            })
                        })
                    })
            });

        let mut mana = u32::try_from(victim.unit().data().power[0]).unwrap_or(0);
        let initial_mana = mana;
        let (final_damage, absorbed, _) = victim
            .unit_mut()
            .subsystems_mut()
            .auras
            .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                spell_school_mask,
                damage_amount,
                &mut mana,
            );
        if mana != initial_mana {
            victim
                .unit_mut()
                .set_power(wow_constants::PowerType::Mana, mana as i32);
        }
        let pre_hit_health = victim.unit().data().health;
        let next_hp = pre_hit_health.saturating_sub(u64::from(final_damage));
        victim.unit_mut().set_health(next_hp);
        let killed = pre_hit_health > 0 && next_hp == 0;
        if killed {
            victim.unit_mut().set_death_state(DeathState::JustDied);
            victim.set_pvp_death_like_cpp(true);
        }
        Some(PvpHitOutcome {
            pre_hit_health,
            final_damage,
            absorbed,
            killed,
            killer_level,
            killer_team,
            killer_alive,
            killer_inactive,
            victim_level,
            victim_team,
            victim_no_pvp_credit,
            victim_title,
        })
    };

    let Some(hit) = outcome else {
        return Ok(());
    };

    if caster_is_session_player && hit.final_damage > 0 {
        if wow_world_instances::is_non_arena_battleground_map_like_cpp(map_id) {
            wow_world_instances::bg_match_record_damage_done_like_cpp(
                map_id,
                instance_id,
                player_guid,
                bg_team_for_team_like_cpp(hit.killer_team),
                hit.final_damage,
            );
        }
    }

    if let Some(spell_id) = spell_id {
        let log = SpellNonMeleeDamageLog {
            target: target_guid,
            caster: caster_guid,
            cast_id,
            spell_id,
            visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
            damage: hit.final_damage.min(i32::MAX as u32) as i32,
            original_damage: damage_amount.min(i32::MAX as u32) as i32,
            overkill: if hit.final_damage as u64 > hit.pre_hit_health {
                i32::try_from(u64::from(hit.final_damage) - hit.pre_hit_health).unwrap_or(i32::MAX)
            } else {
                -1
            },
            school_mask: spell_school_mask.min(u32::from(u8::MAX)) as u8,
            absorbed: hit.absorbed.min(i32::MAX as u32) as i32,
            resisted: 0,
            shield_block: 0,
            periodic: false,
            flags: 0,
        };
        if caster_is_session_player {
            let (spell, mut hub) = host.split_spell_state_mut();
            spell.publish_player_damage_log_like_cpp(&mut hub, &log);
        } else {
            host.send_packet(&log);
        }
    }

    if !hit.killed || !caster_is_session_player {
        return Ok(());
    }

    let in_arena = host
        .hub_ref()
        .catalogs
        .maps
        .store
        .as_deref()
        .and_then(|store| store.get(u32::from(map_id)))
        .is_some_and(|entry| entry.instance_type == MAP_ARENA);

    // C++ `Player::RewardHonor` + `KillRewarder::_RewardHonor` gates (`Player.cpp:6535-6580`, `KillRewarder.cpp:138`).
    let honor_eligible = !in_arena
        && hit.killer_alive
        && !hit.killer_inactive
        && !hit.victim_no_pvp_credit
        && hit.killer_team != Team::Other
        && hit.victim_team != Team::Other
        && hit.killer_team != hit.victim_team;

    let mut awarded_honor = 0u32;
    if honor_eligible {
        let group_size = (tap_group_guids.len() + 1) as u32;
        let (honor, _ach_outcome) = host.hub_ref().reward_honorable_kill_like_cpp(
            hit.killer_level,
            hit.victim_level,
            group_size,
        );
        if honor > 0 {
            awarded_honor = honor;
            let (credit_target, rank) =
                pvp_credit_target_and_rank_like_cpp(target_guid, hit.victim_title);
            // C++ `Opcodes.cpp:1921`: `SMSG_PVP_CREDIT` is `CONNECTION_TYPE_REALM`.
            // Note: `reward_honorable_kill_like_cpp` already emits `CriteriaUpdate`
            // and `AchievementEarned` via `update_achievement_criteria_like_cpp`.
            host.core().send_packet_realm(&PvpCredit {
                original_honor: honor.min(i32::MAX as u32) as i32,
                honor: honor.min(i32::MAX as u32) as i32,
                target: credit_target,
                rank,
            });
        }
    }

    if wow_world_instances::is_non_arena_battleground_map_like_cpp(map_id) {
        wow_world_instances::bg_match_record_kill_like_cpp(
            map_id,
            instance_id,
            player_guid,
            bg_team_for_team_like_cpp(hit.killer_team),
            target_guid,
            bg_team_for_team_like_cpp(hit.victim_team),
            awarded_honor,
        );
    }

    Ok(())
}
