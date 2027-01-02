// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live PvP spell-damage and `Player::RewardHonor` honorable-kill caller
//! (`Player.cpp:6532-6661`, `KillRewarder.cpp:135-140`, `L4` / `#48`).

use wow_constants::{DeathState, Team};
use wow_core::ObjectGuid;
use wow_data::map::MAP_ARENA;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{
    PvpCredit, SAttackStop, SpellMissLog, SpellMissLogEntry, SpellNonMeleeDamageLog,
};
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::session::SessionState;
use wow_world_instances::BgTeamLikeCpp;

use crate::creature_damage::CreatureDamageHostLikeCpp;

/// Deliver removed reflect-slot `SMSG_AURA_UPDATE`, `SMSG_SPELL_MISS_LOG`, and any
/// reflected damage back onto the casting session player strictly outside `MapManager`
/// (never re-evaluating `SpellReflect` on the caster to avoid reflect ping-pong).
#[allow(clippy::too_many_arguments)]
pub(crate) fn deliver_spell_miss_and_reflect_to_caster_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    spell_id: Option<i32>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    spell_school_mask: u32,
    hit_flags: i32,
    miss_outcome: Option<wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp>,
    reflected_damage: Option<u32>,
    reflect_removed_slots: &[u8],
    also_notify_victim_player: bool,
) {
    emit_removed_reflect_aura_updates_like_cpp(
        host,
        target_guid,
        reflect_removed_slots,
        also_notify_victim_player,
    );
    if let Some(miss) = miss_outcome
        && let Some(sid) = spell_id
    {
        host.split_spell_state_mut()
            .0
            .mark_cast_primary_target_missed_like_cpp();
        host.send_packet(&SpellMissLog {
            spell_id: sid,
            caster: caster_guid,
            entries: vec![SpellMissLogEntry {
                victim: target_guid,
                miss_reason: miss.miss_info_code_like_cpp(),
            }],
        });
    }
    if let Some(reflected) = reflected_damage
        && reflected > 0
    {
        let (applied_reflected, absorbed_reflected) = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let mut mana = u32::try_from(player.unit().data().power[0]).unwrap_or(0);
                let initial_mana = mana;
                let (final_dmg, absorbed, _) = player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                        spell_school_mask,
                        reflected,
                        &mut mana,
                    );
                if mana != initial_mana {
                    player
                        .unit_mut()
                        .set_power(wow_constants::PowerType::Mana, mana as i32);
                }
                let current_hp = player.unit().data().health;
                if current_hp > 1 && final_dmg > 0 {
                    let next_hp = current_hp.saturating_sub(u64::from(final_dmg)).max(1);
                    player.unit_mut().set_health(next_hp);
                }
                (final_dmg, absorbed)
            })
            .unwrap_or((reflected, 0));
        if let Some(sid) = spell_id {
            let log = SpellNonMeleeDamageLog {
                target: caster_guid,
                caster: target_guid,
                cast_id,
                spell_id: sid,
                visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
                damage: applied_reflected.min(i32::MAX as u32) as i32,
                original_damage: reflected.min(i32::MAX as u32) as i32,
                overkill: -1,
                school_mask: spell_school_mask.min(u32::from(u8::MAX)) as u8,
                absorbed: absorbed_reflected.min(i32::MAX as u32) as i32,
                resisted: 0,
                shield_block: 0,
                periodic: false,
                flags: hit_flags,
            };
            host.send_packet(&log);
        }
    }
}

/// Emit `SMSG_AURA_UPDATE` removals for reflect aura slots whose charges dropped to 0,
/// strictly outside `MapManager` (`SpellMgr.cpp:1833-1837`).
fn emit_removed_reflect_aura_updates_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    unit_guid: ObjectGuid,
    removed_slots: &[u8],
    also_notify_victim_player: bool,
) {
    if removed_slots.is_empty() {
        return;
    }
    let packet = AuraUpdate {
        unit_guid,
        update_all: false,
        auras: removed_slots
            .iter()
            .map(|&slot| AuraInfoLikeCpp {
                slot,
                aura_data: None,
            })
            .collect(),
    };
    host.send_packet(&packet);
    if also_notify_victim_player && unit_guid.is_player() {
        let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
            host.core(),
            unit_guid,
            packet.to_bytes(),
        );
    }
}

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
    original_damage: u32,
    final_damage: u32,
    absorbed: u32,
    resisted: u32,
    shield_block: u32,
    hit_flags: i32,
    is_crit: bool,
    is_blocked: bool,
    killed: bool,
    duel_knockout: bool,
    killer_level: u8,
    killer_team: Team,
    killer_alive: bool,
    killer_inactive: bool,
    killer_area_id: u32,
    killer_zone_id: u32,
    victim_level: u8,
    victim_team: Team,
    victim_class: u8,
    victim_race: u8,
    victim_no_pvp_credit: bool,
    victim_title: i32,
}

enum PvpSpellDispatchOutcome {
    Hit(PvpHitOutcome),
    Avoided {
        miss_outcome: wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp,
        reflected_damage: Option<u32>,
        reflect_removed_slots: Vec<u8>,
    },
    Immune,
}

/// Apply direct spell damage from a player caster onto another canonical player on
/// the same map, including C++ 3.4.3 school immunity, `SpellReflect` (`28`/`74`) with
/// charge consumption, `SpellHitResult` (`Deflect 287` / mechanic resist `117`),
/// `SpellDamageBonusTaken` / `MeleeDamageBonusTaken`, AoE avoidance (`229`), absorbs,
/// and `Player::RewardHonor` honorable-kill rewards strictly outside `MapManager`
/// (`Object.cpp:2648-2669`, `Unit.cpp:6775-6858, 11641-11648`, `Player.cpp:6532-6661`).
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

    let difficulty = host.core().current_map_difficulty_id_like_cpp();
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let aura_options = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_aura_options_store
        .clone();
    let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();
    let class_options = host.hub_ref().catalogs.spell_class_options_store().cloned();
    let has_attr = |idx: usize, bit: u32| {
        spell_id.is_some_and(|sid| {
            spell_store.as_deref().is_some_and(|store| {
                store.has_attribute_for_difficulty_like_cpp(
                    sid,
                    difficulty,
                    difficulties.as_deref(),
                    idx,
                    bit,
                )
            })
        })
    };
    let pierces_school_immunity =
        has_attr(0, wow_data::spell::attributes::SPELL_ATTR0_NO_IMMUNITIES)
            || has_attr(
                2,
                wow_data::spell::attributes::SPELL_ATTR2_NO_SCHOOL_IMMUNITIES,
            );
    let unaffected_by_invulnerability =
        has_attr(0, wow_data::spell::attributes::SPELL_ATTR0_NO_IMMUNITIES);
    let cant_crit = has_attr(2, wow_data::spell::attributes::SPELL_ATTR2_CANT_CRIT);
    let always_hit = has_attr(3, wow_data::spell::attributes::SPELL_ATTR3_ALWAYS_HIT);
    let no_avoidance = has_attr(3, wow_data::spell::attributes::SPELL_ATTR3_NO_AVOIDANCE);
    let no_attack_miss = has_attr(7, wow_data::spell::attributes::SPELL_ATTR7_NO_ATTACK_MISS);
    let no_active_defense = has_attr(
        0,
        wow_data::spell::attributes::SPELL_ATTR0_NO_ACTIVE_DEFENSE,
    );
    let no_attack_dodge = has_attr(
        7,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR7_NO_ATTACK_DODGE_LIKE_CPP,
    );
    let no_attack_parry = has_attr(
        7,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR7_NO_ATTACK_PARRY_LIKE_CPP,
    );
    let no_attack_block = has_attr(
        8,
        wow_world_spell::spell_crit_and_resist::SPELL_ATTR8_NO_ATTACK_BLOCK_LIKE_CPP,
    );
    let ignore_damage_taken_modifiers = has_attr(
        4,
        wow_data::spell::attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
    );
    let school_idx = wow_world_spell::spell_crit_and_resist::first_school_index_in_mask_like_cpp(
        spell_school_mask,
    );
    let spell_dmg_class = spell_id.and_then(|sid| {
        spell_store.as_deref().and_then(|store| {
            store.spell_dmg_class_for_difficulty_like_cpp(sid, difficulty, difficulties.as_deref())
        })
    });
    let spell_mechanic_mask = spell_id.map_or(0, |sid| {
        spell_store.as_deref().map_or(0, |store| {
            store.spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
                sid,
                difficulty,
                difficulties.as_deref(),
            )
        })
    });
    let spell_is_aoe = spell_id.is_some_and(|sid| {
        wow_world_spell::spell_is_area_of_effect_like_cpp(
            spell_store.as_deref(),
            sid,
            difficulty,
            difficulties.as_deref(),
        )
    });

    let outcome: Option<PvpSpellDispatchOutcome> = {
        let Ok(mut mgr) = manager.lock() else {
            return Err("Canonical MapManager lock poisoned");
        };
        let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return Ok(());
        };
        let (
            killer_level,
            killer_team,
            killer_alive,
            killer_inactive,
            killer_area_id,
            killer_zone_id,
            caster_pos,
            caster_stats,
            caster_crit_damage_mult,
            caster_crit_vs_health_auras,
            caster_ignore_target_resist_effects,
            caster_ignore_target_resist_normal_pct,
            caster_dodge_reduction_pct,
            caster_spell_hit_aura,
            caster_hit_aura,
        ) = map_entry
            .map()
            .get_typed_player(player_guid)
            .map(|p| {
                let unit = p.unit();
                let auras = &unit.subsystems().auras;
                let inactive = auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == SPELL_AURA_PLAYER_INACTIVE_LIKE_CPP);
                let crit_mult = auras.total_aura_multiplier_by_misc_mask_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS,
                    spell_school_mask,
                );
                let crit_vs_health = spell_store
                    .as_deref()
                    .map(|store| {
                        wow_world_spell::collect_crit_chance_versus_target_health_auras_like_cpp(
                            auras.runtime_applications_like_cpp(),
                            store,
                            difficulties.as_deref(),
                        )
                    })
                    .unwrap_or_default();
                let ignore_resist = wow_world_spell::collect_ignore_target_resist_amounts_like_cpp(
                    auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    spell_school_mask,
                );
                let ignore_resist_normal =
                    wow_world_spell::collect_ignore_target_resist_amounts_like_cpp(
                        auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        1,
                    )
                    .into_iter()
                    .fold(0_i32, i32::saturating_add) as f32;
                let dodge_red = wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                    auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    wow_data::spell::aura_types::SPELL_AURA_MOD_ENEMY_DODGE,
                    None,
                ) as f32;
                let spell_hit = wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                    auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_HIT_CHANCE,
                    None,
                );
                let hit_aura = wow_world_spell::total_aura_modifier_including_runtime_like_cpp(
                    auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    wow_data::spell::aura_types::SPELL_AURA_MOD_HIT_CHANCE,
                    None,
                );
                let (k_zone, k_area) = p.gameplay_state().world_local.zone_area_like_cpp();
                (
                    unit.data().level.clamp(0, i32::from(u8::MAX)) as u8,
                    team_for_race_like_cpp(unit.data().race),
                    unit.is_alive(),
                    inactive,
                    if k_area != 0 {
                        k_area
                    } else {
                        unit.world().area_id()
                    },
                    if k_zone != 0 {
                        k_zone
                    } else {
                        unit.world().zone_id()
                    },
                    Some(unit.world().position()),
                    *p.effective_combat_stats_like_cpp(),
                    crit_mult,
                    crit_vs_health,
                    ignore_resist,
                    ignore_resist_normal,
                    dodge_red,
                    spell_hit,
                    hit_aura,
                )
            })
            .unwrap_or((
                1,
                Team::Other,
                false,
                false,
                0,
                0,
                None,
                Default::default(),
                1.0,
                Vec::new(),
                Vec::new(),
                0.0,
                0.0,
                0,
                0,
            ));
        let caster_rating_bonus = |cr: u32| -> f32 {
            let rating = caster_stats
                .combat_ratings
                .get(cr as usize)
                .copied()
                .unwrap_or(0)
                .max(0) as f32;
            if rating > 0.0 {
                rating
                    * host
                        .hub_ref()
                        .catalogs
                        .combat_rating_multiplier_like_cpp(killer_level, cr)
            } else {
                0.0
            }
        };
        let caster_mod_spell_hit_chance =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP
                + caster_spell_hit_aura as f32
                + caster_rating_bonus(
                    wow_world_spell::spell_crit_and_resist::CR_HIT_SPELL_LIKE_CPP,
                );
        let caster_mod_melee_hit_chance =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP
                + caster_rating_bonus(
                    wow_world_spell::spell_crit_and_resist::CR_HIT_MELEE_LIKE_CPP,
                );
        let caster_mod_ranged_hit_chance =
            wow_world_spell::spell_crit_and_resist::PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP
                + caster_rating_bonus(
                    wow_world_spell::spell_crit_and_resist::CR_HIT_RANGED_LIKE_CPP,
                );
        let caster_base_crit_pct = match spell_dmg_class {
            Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP) => {
                caster_stats.crit_pct
            }
            Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP) => {
                caster_stats.ranged_crit_pct
            }
            _ => caster_stats
                .spell_crit_pct
                .get(school_idx)
                .copied()
                .unwrap_or(0.0),
        };
        let caster_ignore_target_resist_pct = caster_ignore_target_resist_effects
            .iter()
            .copied()
            .fold(0_i32, i32::saturating_add);

        let Some(victim) = map_entry.map_mut().get_typed_player_mut(target_guid) else {
            return Ok(());
        };
        if !victim.unit().is_alive() {
            return Ok(());
        }

        // 1. School immunity check (`Unit::IsImmunedToDamage`).
        if !pierces_school_immunity
            && victim
                .unit()
                .subsystems()
                .auras
                .is_immuned_to_damage_school_like_cpp(spell_school_mask)
        {
            Some(PvpSpellDispatchOutcome::Immune)
        } else if let Some(sid) = spell_id
            && caster_is_session_player
            && {
                let (can_reflect, reflection_only_defends) =
                    wow_world_spell::spell_reflect_flags_like_cpp(
                        spell_store.as_deref(),
                        sid,
                        difficulty,
                        difficulties.as_deref(),
                        spell_dmg_class,
                    );
                let reflect_chance = if can_reflect {
                    wow_world_spell::victim_spell_reflect_chance_like_cpp(
                        &victim.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        spell_school_mask,
                    )
                } else {
                    0
                };
                can_reflect
                    && wow_world_spell::spell_crit_and_resist::roll_spell_reflect_like_cpp(
                        reflect_chance,
                        rand::random::<f32>() * 100.0,
                    )
                    && {
                        let _ = reflection_only_defends;
                        true
                    }
            }
        {
            let (_, reflection_only_defends) = wow_world_spell::spell_reflect_flags_like_cpp(
                spell_store.as_deref(),
                sid,
                difficulty,
                difficulties.as_deref(),
                spell_dmg_class,
            );
            if reflection_only_defends {
                Some(PvpSpellDispatchOutcome::Avoided {
                    miss_outcome:
                        wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Deflect,
                    reflected_damage: None,
                    reflect_removed_slots: Vec::new(),
                })
            } else {
                let drop_outcome = wow_world_spell::consume_spell_reflect_charge_like_cpp(
                    &mut victim.unit_mut().subsystems_mut().auras,
                    spell_store.as_deref(),
                    aura_options.as_deref(),
                    difficulties.as_deref(),
                    spell_school_mask,
                );
                Some(PvpSpellDispatchOutcome::Avoided {
                    miss_outcome:
                        wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Reflect,
                    reflected_damage: Some(damage_amount),
                    reflect_removed_slots: drop_outcome.removed_slots,
                })
            }
        } else {
            let victim_level = victim.unit().data().level.clamp(0, i32::from(u8::MAX)) as u8;
            let victim_stats = *victim.effective_combat_stats_like_cpp();
            let mut spell_blocked = false;
            let hit_avoided = if spell_id.is_some() && caster_is_session_player {
                let victim_has_caster_in_front_arc = caster_pos.is_none_or(|cpos| {
                    wow_world_spell::victim_has_caster_in_front_arc_pi_like_cpp(
                        victim.unit().world().position(),
                        cpos,
                    )
                });
                let hit_inputs = wow_world_spell::SpellHitCheckInputsLikeCpp {
                    dmg_class: spell_dmg_class,
                    caster_level: killer_level,
                    victim_level,
                    victim_is_player: true,
                    school_mask: spell_school_mask,
                    mechanic_mask: spell_mechanic_mask,
                    caster_mod_spell_hit_chance,
                    caster_mod_melee_hit_chance,
                    caster_mod_ranged_hit_chance,
                    caster_mod_hit_aura: caster_hit_aura,
                    always_hit,
                    no_avoidance,
                    no_attack_miss,
                    no_active_defense,
                    no_attack_dodge,
                    no_attack_parry,
                    no_attack_block,
                    victim_is_controlled: victim
                        .unit()
                        .has_unit_state(wow_constants::UnitState::CONTROLLED.bits()),
                    victim_is_casting: false,
                    victim_is_totem: false,
                    victim_dodge_pct: victim_stats.dodge_pct,
                    victim_parry_pct: victim_stats.parry_pct,
                    victim_block_pct: victim_stats.block_pct,
                    attacker_expertise_reduction_pct: caster_stats.mainhand_expertise / 4.0,
                    attacker_dodge_reduction_pct: caster_dodge_reduction_pct,
                    victim_has_caster_in_front_arc,
                    roll_0_to_9999: (rand::random::<u32>() % 10_000) as i32,
                };
                let hit_res = wow_world_spell::evaluate_spell_hit_result_like_cpp(
                    &victim.unit().subsystems().auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    &hit_inputs,
                );
                if hit_res == wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Block
                {
                    spell_blocked = true;
                    None
                } else {
                    (hit_res != wow_world_spell::spell_crit_and_resist::SpellHitOutcomeLikeCpp::Hit)
                        .then_some(hit_res)
                }
            } else {
                None
            };
            if let Some(miss_outcome) = hit_avoided {
                Some(PvpSpellDispatchOutcome::Avoided {
                    miss_outcome,
                    reflected_damage: None,
                    reflect_removed_slots: Vec::new(),
                })
            } else {
                let victim_race = victim.unit().data().race;
                let victim_class = victim.unit().data().class_id;
                let victim_team = team_for_race_like_cpp(victim_race);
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

                let victim_auras = &victim.unit().subsystems().auras;
                let bypass_slice: &[i32] = if caster_is_session_player {
                    &caster_ignore_target_resist_effects
                } else {
                    &[]
                };
                let mut scaled_damage = if let Some(sid) = spell_id
                    && matches!(
                        spell_dmg_class,
                        Some(
                            wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP
                                | wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP
                        )
                    ) {
                    let is_ranged = spell_dmg_class
                        == Some(wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP);
                    let (flat, mult) = wow_world_spell::victim_melee_spell_damage_taken_like_cpp(
                        victim_auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        caster_guid,
                        spell_school_mask,
                        sid,
                        difficulty,
                        spell_mechanic_mask,
                        is_ranged,
                        false,
                        bypass_slice,
                    );
                    wow_world_spell::apply_melee_damage_bonus_taken_like_cpp(
                        damage_amount,
                        flat,
                        mult,
                    )
                } else {
                    let mult = wow_world_spell::victim_spell_damage_taken_multiplier_like_cpp(
                        victim_auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        caster_guid,
                        spell_school_mask,
                        spell_id.unwrap_or(0),
                        difficulty,
                        spell_mechanic_mask,
                        ignore_damage_taken_modifiers,
                        false,
                        bypass_slice,
                    );
                    if (mult - 1.0).abs() > 1e-5 {
                        ((damage_amount as f64) * f64::from(mult))
                            .round()
                            .clamp(0.0, f64::from(u32::MAX)) as u32
                    } else {
                        damage_amount
                    }
                };
                if spell_is_aoe && scaled_damage > 0 {
                    let aoe_mult = wow_world_spell::victim_aoe_damage_avoidance_multiplier_like_cpp(
                        victim_auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        spell_school_mask,
                        !caster_guid.is_player(),
                    );
                    scaled_damage =
                        ((scaled_damage as f32) * aoe_mult).clamp(0.0, u32::MAX as f32) as u32;
                }

                // 2. Physical armor mitigation (`Unit::IsDamageReducedByArmor` + `CalcArmorReducedDamage`).
                let post_armor =
                    if wow_world_spell::spell_crit_and_resist::is_damage_reduced_by_armor_like_cpp(
                        spell_school_mask,
                        spell_mechanic_mask,
                        ignore_damage_taken_modifiers,
                        unaffected_by_invulnerability,
                    ) {
                        let bypass_armor_pct = victim_auras.total_aura_modifier_for_caster_like_cpp(
                            wow_data::spell::aura_types::SPELL_AURA_BYPASS_ARMOR_FOR_CASTER,
                            caster_guid,
                        ) as f32;
                        wow_world_spell::melee_damage::armor_reduced_damage_like_cpp(
                            scaled_damage,
                            killer_level.max(1),
                            victim_level,
                            victim_stats.armor,
                            caster_stats.armor_penetration_pct,
                            caster_stats.mod_target_physical_resistance,
                            caster_ignore_target_resist_normal_pct,
                            bypass_armor_pct,
                        )
                    } else {
                        scaled_damage
                    };

                // 3. PvP crit roll (with resilience crit-chance reduction) & crit damage bonus
                // (`Unit::SpellCritChanceTaken`, `Unit::ApplyResilience`, `Unit::SpellCriticalDamageBonus`).
                let res_cr_idx = match spell_dmg_class {
                    Some(
                        wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP,
                    ) => wow_world_spell::spell_crit_and_resist::CR_CRIT_TAKEN_MELEE_LIKE_CPP,
                    Some(
                        wow_world_spell::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP,
                    ) => wow_world_spell::spell_crit_and_resist::CR_CRIT_TAKEN_RANGED_LIKE_CPP,
                    _ => wow_world_spell::spell_crit_and_resist::CR_CRIT_TAKEN_SPELL_LIKE_CPP,
                };
                let victim_resilience_rating = victim_stats
                    .combat_ratings
                    .get(res_cr_idx)
                    .copied()
                    .unwrap_or(0);
                let resilience_crit_red =
                    wow_world_spell::spell_crit_and_resist::wotlk_resilience_crit_chance_reduction_like_cpp(
                        victim_resilience_rating,
                        victim_level,
                    );
                let effective_crit_pct = if caster_is_session_player && let Some(sid) = spell_id {
                    let vs_health = wow_world_spell::eval_crit_chance_versus_target_health_like_cpp(
                        &caster_crit_vs_health_auras,
                        victim.unit().data().health,
                        victim.unit().data().max_health,
                    );
                    let ability_crit = spell_store.as_deref().map_or(0.0, |store| {
                        wow_world_spell::crit_chance_for_caster_with_abilities_like_cpp(
                            victim_auras.runtime_applications_like_cpp(),
                            store,
                            difficulties.as_deref(),
                            class_options.as_deref(),
                            caster_guid,
                            sid,
                            0,
                        )
                    });
                    (caster_base_crit_pct
                        + victim_auras.spell_crit_chance_taken_aura_bonus_like_cpp(caster_guid)
                        + ability_crit
                        + vs_health
                        - resilience_crit_red)
                        .max(0.0)
                } else {
                    0.0
                };
                let mut hit_flags = 0_i32;
                let mut is_crit = false;
                let post_crit = if !cant_crit
                    && effective_crit_pct > 0.0
                    && wow_world_spell::spell_crit_and_resist::roll_spell_crit_like_cpp(
                        effective_crit_pct,
                        rand::random::<f32>() * 100.0,
                    ) {
                    is_crit = true;
                    hit_flags |=
                        wow_world_spell::spell_crit_and_resist::SPELL_HIT_TYPE_CRIT_LIKE_CPP;
                    let victim_crit_dmg_taken = victim_auras
                        .total_aura_modifier_for_caster_like_cpp(
                            wow_data::spell::aura_types::SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
                            caster_guid,
                        );
                    wow_world_spell::spell_crit_and_resist::spell_critical_damage_bonus_with_dmg_class_like_cpp(
                        post_armor,
                        spell_dmg_class,
                        caster_crit_damage_mult,
                        0.0,
                        victim_crit_dmg_taken,
                    )
                } else {
                    post_armor
                };

                // 4. Physical special block reduction (`Unit::CalculateSpellDamageTaken`).
                let (post_block, shield_block) = if spell_blocked {
                    let block_crit_pct = wow_world_spell::victim_block_crit_chance_like_cpp(
                        victim_auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                    );
                    let block_crit =
                        block_crit_pct > 0 && rand::random::<f32>() * 100.0 < block_crit_pct as f32;
                    wow_world_spell::melee_rules::melee_special_block_damage_like_cpp(
                        post_crit,
                        true,
                        victim_stats.shield_block,
                        block_crit,
                    )
                } else {
                    (post_crit, 0)
                };

                // 5. WotLK resilience crit-damage & all-damage reduction (`Unit::ApplyResilience`).
                let post_resilience = if !ignore_damage_taken_modifiers
                    && victim_resilience_rating > 0
                {
                    wow_world_spell::spell_crit_and_resist::apply_wotlk_resilience_damage_like_cpp(
                        post_block,
                        is_crit,
                        victim_resilience_rating,
                        victim_level,
                    )
                } else {
                    post_block
                };

                // 6. Magic school partial resistance (`Unit::CalcSpellResistedDamage`).
                let resisted = if caster_is_session_player && spell_id.is_some() {
                    let school_resist = victim_stats
                        .resistances
                        .get(school_idx)
                        .copied()
                        .unwrap_or(0)
                        .max(0) as f32;
                    let avg_resist =
                        wow_world_spell::spell_crit_and_resist::calculate_average_resist_reduction_like_cpp(
                            school_resist,
                            caster_stats.mod_target_resistance,
                            caster_stats.spell_penetration,
                            spell_school_mask,
                            killer_level,
                            victim_level,
                            false,
                        );
                    if avg_resist > 0.0 {
                        wow_world_spell::spell_crit_and_resist::calc_spell_resisted_damage_with_roll_like_cpp(
                            post_resilience,
                            spell_school_mask,
                            false,
                            avg_resist,
                            caster_ignore_target_resist_pct,
                            rand::random::<f32>(),
                        )
                    } else {
                        0
                    }
                } else {
                    0
                };
                let post_resist = post_resilience.saturating_sub(resisted);

                let mut mana = u32::try_from(victim.unit().data().power[0]).unwrap_or(0);
                let initial_mana = mana;
                let (final_damage, absorbed, _) = victim
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                        spell_school_mask,
                        post_resist,
                        &mut mana,
                    );
                if mana != initial_mana {
                    victim
                        .unit_mut()
                        .set_power(wow_constants::PowerType::Mana, mana as i32);
                }
                let pre_hit_health = victim.unit().data().health;
                let duel_knockout = victim.is_dueling_opponent_in_progress_like_cpp(caster_guid)
                    && pre_hit_health > 0
                    && u64::from(final_damage) >= pre_hit_health.saturating_sub(1);
                let final_damage = if duel_knockout {
                    pre_hit_health.saturating_sub(1).min(u32::MAX as u64) as u32
                } else {
                    final_damage
                };
                let next_hp = if duel_knockout {
                    1
                } else {
                    pre_hit_health.saturating_sub(u64::from(final_damage))
                };
                victim.unit_mut().set_health(next_hp);
                let killed = !duel_knockout && pre_hit_health > 0 && next_hp == 0;
                if killed {
                    victim.unit_mut().set_death_state(DeathState::JustDied);
                    victim.set_pvp_death_like_cpp(true);
                }
                Some(PvpSpellDispatchOutcome::Hit(PvpHitOutcome {
                    pre_hit_health,
                    original_damage: post_resilience,
                    final_damage,
                    absorbed,
                    resisted,
                    shield_block,
                    hit_flags,
                    is_crit,
                    is_blocked: spell_blocked,
                    killed,
                    duel_knockout,
                    killer_level,
                    killer_team,
                    killer_alive,
                    killer_inactive,
                    killer_area_id,
                    killer_zone_id,
                    victim_level,
                    victim_team,
                    victim_class,
                    victim_race,
                    victim_no_pvp_credit,
                    victim_title,
                }))
            }
        }
    };

    let hit = match outcome {
        Some(PvpSpellDispatchOutcome::Hit(hit)) => hit,
        Some(PvpSpellDispatchOutcome::Immune) | None => return Ok(()),
        Some(PvpSpellDispatchOutcome::Avoided {
            miss_outcome,
            reflected_damage,
            reflect_removed_slots,
        }) => {
            deliver_spell_miss_and_reflect_to_caster_like_cpp(
                host,
                spell_id,
                caster_guid,
                target_guid,
                cast_id,
                spell_visual_id,
                spell_school_mask,
                0,
                Some(miss_outcome),
                reflected_damage,
                &reflect_removed_slots,
                true,
            );
            return Ok(());
        }
    };

    if caster_is_session_player && hit.final_damage > 0 {
        if wow_world_instances::is_battleground_or_arena_map_like_cpp(map_id) {
            wow_world_instances::bg_match_record_damage_done_like_cpp(
                map_id,
                instance_id,
                player_guid,
                bg_team_for_team_like_cpp(hit.killer_team),
                hit.final_damage,
            );
        }
        // C++ `Unit::DealDamage` (`Unit.cpp:916-925`): `attacker != victim`, capped at pre-hit HP.
        if target_guid != player_guid {
            let effective_damage = u64::from(hit.final_damage).min(hit.pre_hit_health);
            if effective_damage > 0 {
                let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                    wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                    effective_damage,
                    true,
                );
            }
        }
    }

    // C++ `Spell::DoSpellHitOnUnit` (`Spell.cpp:3105`): award `BeSpellTarget` (`28`) to the
    // hit player strictly on a resolved hit (never on miss/immune/reflect).
    if let Some(sid) = spell_id
        && sid > 0
    {
        let _ = host
            .hub_ref()
            .update_remote_player_criteria_with_asset_like_cpp(
                target_guid,
                wow_world_core::session::CriteriaTypeLikeCpp::BeSpellTarget,
                sid as u32,
                1,
            );
    }

    if let Some(spell_id) = spell_id {
        let log = SpellNonMeleeDamageLog {
            target: target_guid,
            caster: caster_guid,
            cast_id,
            spell_id,
            visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
            damage: hit.final_damage.min(i32::MAX as u32) as i32,
            original_damage: hit.original_damage.min(i32::MAX as u32) as i32,
            overkill: if hit.final_damage as u64 > hit.pre_hit_health {
                i32::try_from(u64::from(hit.final_damage) - hit.pre_hit_health).unwrap_or(i32::MAX)
            } else {
                -1
            },
            school_mask: spell_school_mask.min(u32::from(u8::MAX)) as u8,
            absorbed: hit.absorbed.min(i32::MAX as u32) as i32,
            resisted: hit.resisted.min(i32::MAX as u32) as i32,
            shield_block: hit.shield_block.min(i32::MAX as u32) as i32,
            periodic: false,
            flags: hit.hit_flags,
        };
        if caster_is_session_player {
            let (spell, mut hub) = host.split_spell_state_mut();
            spell.publish_player_damage_log_like_cpp(&mut hub, &log);
        } else {
            host.send_packet(&log);
        }
    }
    if !hit.killed && (hit.final_damage > 0 || hit.absorbed > 0 || hit.is_blocked) {
        let (_, expired_victim_slots) = wow_world_spell::dispatch_pvp_victim_spell_procs_like_cpp(
            host,
            map_id,
            instance_id,
            caster_guid,
            target_guid,
            hit.killer_level,
            spell_id,
            difficulty,
            spell_dmg_class,
            spell_school_mask,
            hit.final_damage,
            hit.is_crit,
            hit.is_blocked,
        );
        emit_removed_reflect_aura_updates_like_cpp(host, target_guid, &expired_victim_slots, true);
    }
    if !hit.killed && (hit.final_damage > 0 || hit.absorbed > 0) {
        let _ = wow_world_spell::interrupt_remote_player_auras_on_damage_like_cpp(
            host,
            target_guid,
            spell_id,
            true,
            hit.final_damage > 0,
            true,
        );
    }
    if hit.final_damage > 0 && wow_world_instances::is_non_arena_battleground_map_like_cpp(map_id) {
        let _ = wow_world_instances::clear_bg_afk_idle_from_core_like_cpp(host.core(), caster_guid);
    }

    if hit.duel_knockout {
        let _ = wow_world_entities::complete_player_duel_from_core_like_cpp(
            host.core(),
            target_guid,
            wow_entities::PlayerDuelCompleteTypeLikeCpp::Won,
            true,
        );
        return Ok(());
    }
    if !hit.killed || !caster_is_session_player {
        return Ok(());
    }

    reward_pvp_kill_honor_and_bg_like_cpp(
        host,
        player_guid,
        target_guid,
        map_id,
        instance_id,
        hit.killer_level,
        hit.killer_team,
        hit.killer_alive,
        hit.killer_inactive,
        hit.killer_area_id,
        hit.killer_zone_id,
        hit.victim_level,
        hit.victim_team,
        hit.victim_class,
        hit.victim_race,
        hit.victim_no_pvp_credit,
        hit.victim_title,
        (tap_group_guids.len() + 1) as u32,
    );

    Ok(())
}

/// Shared C++ `Player::RewardHonor` + `SMSG_PVP_CREDIT` + BG scoreboard kill credit
/// executed strictly outside `MapManager` (`Player.cpp:6532-6661`, `KillRewarder.cpp:138`).
#[allow(clippy::too_many_arguments)]
fn reward_pvp_kill_honor_and_bg_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    killer_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    killer_level: u8,
    killer_team: Team,
    killer_alive: bool,
    killer_inactive: bool,
    killer_area_id: u32,
    killer_zone_id: u32,
    victim_level: u8,
    victim_team: Team,
    victim_class: u8,
    victim_race: u8,
    victim_no_pvp_credit: bool,
    victim_title: i32,
    group_size: u32,
) {
    let in_arena = host
        .hub_ref()
        .catalogs
        .maps
        .store
        .as_deref()
        .and_then(|store| store.get(u32::from(map_id)))
        .is_some_and(|entry| entry.instance_type == MAP_ARENA);

    let honor_eligible = !in_arena
        && killer_alive
        && !killer_inactive
        && !victim_no_pvp_credit
        && killer_team != Team::Other
        && victim_team != Team::Other
        && killer_team != victim_team;

    let mut awarded_honor = 0u32;
    if honor_eligible {
        let (honor, _ach_outcome) =
            host.hub_ref()
                .reward_honorable_kill_like_cpp(killer_level, victim_level, group_size);
        if honor > 0 {
            awarded_honor = honor;
            let (credit_target, rank) =
                pvp_credit_target_and_rank_like_cpp(victim_guid, victim_title);
            // C++ `Opcodes.cpp:1921`: `SMSG_PVP_CREDIT` is `CONNECTION_TYPE_REALM`.
            host.core().send_packet_realm(&PvpCredit {
                original_honor: honor.min(i32::MAX as u32) as i32,
                honor: honor.min(i32::MAX as u32) as i32,
                target: credit_target,
                rank,
            });
        }
    }
    host.hub_ref().reward_pvp_kill_criteria_like_cpp(
        awarded_honor > 0,
        victim_class,
        victim_race,
        killer_area_id,
        killer_zone_id,
    );

    if wow_world_instances::is_battleground_or_arena_map_like_cpp(map_id) {
        wow_world_instances::bg_match_record_kill_like_cpp(
            map_id,
            instance_id,
            killer_guid,
            bg_team_for_team_like_cpp(killer_team),
            victim_guid,
            bg_team_for_team_like_cpp(victim_team),
            awarded_honor,
        );
    }
}

/// Apply PvP melee damage BG score + `Player::RewardHonor` + `SMSG_PVP_CREDIT` parity
/// after `ApplyPlayerMeleeResultLikeCpp` delivers a player-vs-player melee swing result
/// (`Player.cpp:6532-6661`, `KillRewarder.cpp:135-140`, symmetric with P2.139 spell kills).
#[allow(clippy::too_many_arguments)]
pub fn apply_pvp_melee_result_honor_and_bg_like_cpp<H: CreatureDamageHostLikeCpp>(
    host: &mut H,
    attacker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    total_damage: u32,
    killed: bool,
) {
    if host.core().state != SessionState::LoggedIn
        || host.player_guid() != Some(attacker_guid)
        || !victim_guid.is_player()
        || victim_guid == attacker_guid
        || host.core().current_runtime_map_key_like_cpp() != (map_id, instance_id)
    {
        return;
    }
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return;
    };
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();

    let snapshot = {
        let Ok(mut mgr) = manager.lock() else {
            return;
        };
        let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return;
        };
        let (
            killer_level,
            killer_team,
            killer_alive,
            killer_inactive,
            killer_area_id,
            killer_zone_id,
            stopped_attack,
        ) = map_entry
            .map_mut()
            .get_typed_player_mut(attacker_guid)
            .map(|p| {
                let unit = p.unit();
                let inactive = unit
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == SPELL_AURA_PLAYER_INACTIVE_LIKE_CPP);
                let lvl = unit.data().level.clamp(0, i32::from(u8::MAX)) as u8;
                let team = team_for_race_like_cpp(unit.data().race);
                let alive = unit.is_alive();
                let (k_zone, k_area) = p.gameplay_state().world_local.zone_area_like_cpp();
                let area_id = if k_area != 0 {
                    k_area
                } else {
                    unit.world().area_id()
                };
                let zone_id = if k_zone != 0 {
                    k_zone
                } else {
                    unit.world().zone_id()
                };
                let mut stopped = false;
                if killed {
                    let u = p.unit_mut();
                    stopped = matches!(
                        u.attack_stop_like_cpp(),
                        wow_entities::UnitAttackStopOutcome::Stopped { victim }
                            if victim == victim_guid
                    );
                    let _ = u
                        .subsystems_mut()
                        .combat
                        .purge_combat_ref_like_cpp(victim_guid);
                }
                (lvl, team, alive, inactive, area_id, zone_id, stopped)
            })
            .unwrap_or((1, Team::Other, false, false, 0, 0, false));

        let Some(victim) = map_entry.map_mut().get_typed_player_mut(victim_guid) else {
            return;
        };
        let victim_level = victim.unit().data().level.clamp(0, i32::from(u8::MAX)) as u8;
        let victim_race = victim.unit().data().race;
        let victim_class = victim.unit().data().class_id;
        let victim_team = team_for_race_like_cpp(victim_race);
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
        if killed {
            let _ = victim
                .unit_mut()
                .subsystems_mut()
                .combat
                .purge_combat_ref_like_cpp(attacker_guid);
        }
        (
            killer_level,
            killer_team,
            killer_alive,
            killer_inactive,
            killer_area_id,
            killer_zone_id,
            stopped_attack,
            victim_level,
            victim_team,
            victim_class,
            victim_race,
            victim_no_pvp_credit,
            victim_title,
        )
    };

    let (
        killer_level,
        killer_team,
        killer_alive,
        killer_inactive,
        killer_area_id,
        killer_zone_id,
        stopped_attack,
        victim_level,
        victim_team,
        victim_class,
        victim_race,
        victim_no_pvp_credit,
        victim_title,
    ) = snapshot;

    if total_damage > 0 && wow_world_instances::is_battleground_or_arena_map_like_cpp(map_id) {
        wow_world_instances::bg_match_record_damage_done_like_cpp(
            map_id,
            instance_id,
            attacker_guid,
            bg_team_for_team_like_cpp(killer_team),
            total_damage,
        );
    }

    if !killed {
        return;
    }

    if stopped_attack {
        host.send_packet(&SAttackStop {
            attacker: attacker_guid,
            victim: victim_guid,
            now_dead: true,
        });
    }

    let group_size = (host
        .current_group_member_guids_for_tap_like_cpp(attacker_guid)
        .len()
        + 1) as u32;
    reward_pvp_kill_honor_and_bg_like_cpp(
        host,
        attacker_guid,
        victim_guid,
        map_id,
        instance_id,
        killer_level,
        killer_team,
        killer_alive,
        killer_inactive,
        killer_area_id,
        killer_zone_id,
        victim_level,
        victim_team,
        victim_class,
        victim_race,
        victim_no_pvp_credit,
        victim_title,
        group_size,
    );
}
