// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.195 periodic leech, power burn, and periodic trigger spell tick handlers
//! (`SpellAuraEffects.cpp:5375-5408, 5545-5642, 5857-5903`).

use num_traits::FromPrimitive;
use wow_constants::{DeathState, PowerType};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types};
use wow_entities::{SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::SpellNonMeleeDamageLog;
use wow_packet::packets::movement::MonsterMoveStop;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;
use crate::effect_session::{
    represented_spell_damage_bonus_done_like_cpp, represented_spell_healing_bonus_done_like_cpp,
};
use crate::execution_session::publish_player_cast_frame_like_cpp;
use crate::spell_crit_and_resist::SPELL_HIT_TYPE_CRIT_LIKE_CPP;

use super::periodic_absorb::apply_periodic_damage_absorb_like_cpp;
use super::periodic_and_cc::{
    DuePeriodicTick, apply_periodic_damage_taken_like_cpp, dispatch_periodic_proc_like_cpp,
    frame_metadata_with_current_revision,
};
use super::periodic_math::{
    PeriodicCreatureKillLikeCpp, apply_periodic_armor_and_aoe_avoidance_like_cpp,
    calc_periodic_value_multiplier_like_cpp, is_target_tick_immune_like_cpp,
    publish_tick_immune_like_cpp, resolve_periodic_crit_damage_like_cpp,
};
use super::periodic_special_ticks::{modify_unit_power_clamped, resolve_unit_display_power_type};

/// C++ `AuraEffect::HandlePeriodicPowerBurnAuraTick` (`162`, `SpellAuraEffects.cpp:5857-5903`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_periodic_power_burn_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    attrs: &[u32; 15],
    difficulty: u8,
    mechanic_mask: u64,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    kills: &mut Vec<PeriodicCreatureKillLikeCpp>,
) {
    if tick.caster_guid.is_empty() {
        return;
    }
    let power_type = PowerType::from_i8(tick.misc_value_1 as i8).unwrap_or(PowerType::Mana);
    let school_mask_u32 = tick.school_mask.max(1) as u32;
    if is_target_tick_immune_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        school_mask_u32,
        attrs,
        true,
    ) {
        publish_tick_immune_like_cpp(host, tick.caster_guid, tick.target_guid, tick.spell_id);
        return;
    }
    let burn_amount = tick
        .base_amount
        .max(0)
        .saturating_mul(i32::from(tick.stack_count));
    if burn_amount <= 0 {
        return;
    }

    let burned = if tick.target_is_player {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                let unit = player.unit_mut();
                if !unit.is_alive() || resolve_unit_display_power_type(unit) != power_type {
                    return None;
                }
                let delta = modify_unit_power_clamped(unit, power_type, -burn_amount);
                Some((-delta).max(0) as u32)
            })
            .flatten()
    } else {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                let unit = creature.unit_mut();
                if !unit.is_alive() || resolve_unit_display_power_type(unit) != power_type {
                    return None;
                }
                let delta = modify_unit_power_clamped(unit, power_type, -burn_amount);
                Some((-delta).max(0) as u32)
            })
            .flatten()
    };
    let Some(burned_u32) = burned else {
        return;
    };
    let dmg_mult = calc_periodic_value_multiplier_like_cpp(
        host,
        tick.spell_id,
        tick.caster_guid,
        tick.amplitude,
    );
    let raw_dmg = ((burned_u32 as f32) * dmg_mult).clamp(0.0, u32::MAX as f32) as u32;
    let ignore_taken = (attrs[4] & attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS) != 0;
    let after_taken = apply_periodic_damage_taken_like_cpp(
        host,
        tick,
        difficulty,
        school_mask_u32,
        mechanic_mask,
        ignore_taken,
        raw_dmg,
    );
    let (post_absorb_u32, absorbed_u32) = apply_periodic_damage_absorb_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        school_mask_u32,
        after_taken,
    );

    let (applied_dmg, overkill, killed) = apply_periodic_target_damage_like_cpp(
        host,
        tick,
        post_absorb_u32,
        item_guid_generator,
        creature_spawn_catalogs,
        kills,
    )
    .await;

    let log = SpellNonMeleeDamageLog {
        target: tick.target_guid,
        caster: tick.caster_guid,
        cast_id: ObjectGuid::EMPTY,
        spell_id: tick.spell_id,
        visual_id: 0,
        damage: applied_dmg.min(i32::MAX as u32) as i32,
        original_damage: after_taken.min(i32::MAX as u32) as i32,
        overkill: if overkill > 0 { overkill } else { -1 },
        school_mask: school_mask_u32.min(u32::from(u8::MAX)) as u8,
        absorbed: absorbed_u32.min(i32::MAX as u32) as i32,
        resisted: 0,
        shield_block: 0,
        periodic: true,
        flags: 0,
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, log.to_bytes());
    if !killed {
        dispatch_periodic_proc_like_cpp(
            host,
            tick,
            true,
            applied_dmg,
            false,
            item_guid_generator,
            creature_spawn_catalogs,
        )
        .await;
    }
}

/// C++ `AuraEffect::HandlePeriodicHealthLeechAuraTick` (`53`, `SpellAuraEffects.cpp:5545-5642`).
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_periodic_leech_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    attrs: &[u32; 15],
    difficulty: u8,
    mechanic_mask: u64,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    kills: &mut Vec<PeriodicCreatureKillLikeCpp>,
) {
    let school_mask_u32 = tick.school_mask.max(1) as u32;
    if is_target_tick_immune_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        school_mask_u32,
        attrs,
        true,
    ) {
        publish_tick_immune_like_cpp(host, tick.caster_guid, tick.target_guid, tick.spell_id);
        return;
    }
    let base_u32 = (tick.base_amount.max(0) as u32).saturating_mul(u32::from(tick.stack_count));
    if base_u32 == 0 {
        return;
    }
    let stacks_f = f32::from(tick.stack_count.max(1));
    let done_u32 = represented_spell_damage_bonus_done_like_cpp(
        host,
        tick.spell_id,
        tick.effect_index,
        tick.caster_guid,
        tick.target_guid,
        tick.bonus_coefficient * stacks_f,
        tick.bonus_coefficient_from_ap * stacks_f,
        base_u32,
    );
    let ignore_taken = (attrs[4] & attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS) != 0;
    let after_taken_u32 = apply_periodic_damage_taken_like_cpp(
        host,
        tick,
        difficulty,
        school_mask_u32,
        mechanic_mask,
        ignore_taken,
        done_u32,
    );
    let (crit_u32, is_crit) = resolve_periodic_crit_damage_like_cpp(
        host,
        tick.spell_id,
        tick.caster_guid,
        tick.target_guid,
        tick.target_is_player,
        school_mask_u32,
        attrs,
        after_taken_u32,
    );
    let mitigated_u32 = apply_periodic_armor_and_aoe_avoidance_like_cpp(
        host,
        tick.spell_id,
        tick.effect_type,
        tick.caster_guid,
        tick.target_guid,
        tick.target_is_player,
        difficulty,
        school_mask_u32,
        mechanic_mask,
        attrs,
        crit_u32,
    );
    let (post_absorb_u32, absorbed_u32) = apply_periodic_damage_absorb_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        school_mask_u32,
        mitigated_u32,
    );
    let (applied_dmg, overkill, killed) = apply_periodic_target_damage_like_cpp(
        host,
        tick,
        post_absorb_u32,
        item_guid_generator,
        creature_spawn_catalogs,
        kills,
    )
    .await;

    let effective_dmg = applied_dmg.saturating_sub(overkill.max(0) as u32);
    if Some(tick.caster_guid) == host.player_guid() {
        if tick.caster_guid != tick.target_guid && effective_dmg > 0 {
            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                u64::from(effective_dmg),
                tick.target_is_player,
            );
        }
        let gain_mult = calc_periodic_value_multiplier_like_cpp(
            host,
            tick.spell_id,
            tick.caster_guid,
            tick.amplitude,
        );
        let raw_heal = ((effective_dmg as f32) * gain_mult).clamp(0.0, u32::MAX as f32) as u32;
        if raw_heal > 0 {
            let heal_done = represented_spell_healing_bonus_done_like_cpp(
                host,
                tick.spell_id,
                tick.caster_guid,
                tick.caster_guid,
                0.0,
                0.0,
                raw_heal,
            );
            let taken_mult = super::compute_player_healing_taken_multiplier_like_cpp(
                host.hub_ref(),
                true,
                Some(tick.caster_guid),
            );
            let final_heal = ((heal_done as f32) * taken_mult).clamp(0.0, u32::MAX as f32) as u32;
            if final_heal > 0
                && let Some((caster_after_hp, effective_leech)) = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        if !player.unit().is_alive() {
                            return None;
                        }
                        let prev = player.unit().data().health;
                        let next = prev
                            .saturating_add(u64::from(final_heal))
                            .min(player.unit().data().max_health);
                        player.unit_mut().set_health(next);
                        Some((next, next.saturating_sub(prev)))
                    })
                    .flatten()
            {
                host.core()
                    .send_player_health_update_like_cpp(tick.caster_guid, caster_after_hp);
                if effective_leech > 0 {
                    let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                        wow_world_core::session::CriteriaTypeLikeCpp::HealingDone,
                        effective_leech,
                        true,
                    );
                }
            }
        }
    }

    let log = SpellNonMeleeDamageLog {
        target: tick.target_guid,
        caster: tick.caster_guid,
        cast_id: ObjectGuid::EMPTY,
        spell_id: tick.spell_id,
        visual_id: 0,
        damage: applied_dmg.min(i32::MAX as u32) as i32,
        original_damage: mitigated_u32.min(i32::MAX as u32) as i32,
        overkill: if overkill > 0 { overkill } else { -1 },
        school_mask: school_mask_u32.min(u32::from(u8::MAX)) as u8,
        absorbed: absorbed_u32.min(i32::MAX as u32) as i32,
        resisted: 0,
        shield_block: 0,
        periodic: true,
        flags: if is_crit {
            SPELL_HIT_TYPE_CRIT_LIKE_CPP
        } else {
            0
        },
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, log.to_bytes());
    if !killed {
        dispatch_periodic_proc_like_cpp(
            host,
            tick,
            true,
            applied_dmg,
            is_crit,
            item_guid_generator,
            creature_spawn_catalogs,
        )
        .await;
    }
}

/// C++ `HandlePeriodicTriggerSpellAuraTick` (`23`) &
/// `HandlePeriodicTriggerSpellWithValueAuraTick` (`227`, `SpellAuraEffects.cpp:5375-5408`).
/// Always allocates a real `HighGuid::Cast` (`cast_id`) — NEVER `ObjectGuid::EMPTY`!
pub(super) async fn execute_periodic_trigger_spell_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    if tick.trigger_spell <= 0 {
        return;
    }
    let cast_id = host
        .next_represented_spell_cast_guid_like_cpp(tick.trigger_spell)
        .unwrap_or_else(|| {
            crate::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp(
                1,
                host.core().player_map_id_like_cpp() as u16,
                tick.trigger_spell,
                1,
            )
        });
    let with_value = tick.aura_type == aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE;
    let meta = SpellCastMetadata {
        trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
        caster_guid_override: (!tick.caster_guid.is_empty()).then_some(tick.caster_guid),
        triggered_effect_base_points_override_like_cpp: with_value.then_some(tick.base_amount),
        ..Default::default()
    };
    let _ = crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        tick.trigger_spell,
        tick.target_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        meta,
    )
    .await;
}

/// Apply post-absorb periodic damage to either player (native death path) or creature
/// (recording lethal `PeriodicCreatureKillLikeCpp` for XP/loot/quest/SmartAI finalization).
async fn apply_periodic_target_damage_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    post_absorb_u32: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    kills: &mut Vec<PeriodicCreatureKillLikeCpp>,
) -> (u32, i32, bool) {
    let post_absorb = u64::from(post_absorb_u32);
    if tick.target_is_player {
        let ready = host
            .core()
            .canonical_player_snapshot_like_cpp(|p| {
                p.unit().is_alive() && !p.has_unresolved_native_death_operation()
            })
            .unwrap_or(false);
        if !ready || post_absorb_u32 == 0 {
            return (0, 0, false);
        }
        let ctx = wow_entities::PlayerDeathOperationContext::new(
            tick.caster_guid,
            tick.caster_guid != tick.target_guid,
        );
        match crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
            host,
            post_absorb_u32,
            ctx,
            creature_spawn_catalogs,
            item_guid_generator,
        )
        .await
        {
            Ok(res) => {
                let overkill = if post_absorb > res.health_before {
                    (post_absorb - res.health_before).min(i32::MAX as u64) as i32
                } else {
                    0
                };
                (post_absorb_u32, overkill, res.killed)
            }
            Err(_) => (0, 0, false),
        }
    } else {
        let outcome = host
            .core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                if !creature.unit().is_alive() {
                    return None;
                }
                let pre_hp = creature.unit().data().health;
                let died = if post_absorb_u32 > 0 {
                    creature.take_damage_before_death_state_like_cpp(post_absorb_u32)
                } else {
                    false
                };
                let after_hp = creature.unit().data().health;
                let overkill = if post_absorb > pre_hp {
                    (post_absorb - pre_hp).min(i32::MAX as u64) as i32
                } else {
                    0
                };
                let kill = if died {
                    let combat = &mut creature.unit_mut().subsystems_mut().combat;
                    combat.clear_threat();
                    combat.clear_attackers();
                    creature.unit_mut().set_death_state(DeathState::JustDied);
                    let move_stop =
                        wow_world_core::creature_movement::CreatureMovementLikeCpp::canonical_like_cpp(
                            creature,
                        )
                        .stop_move_spline_like_cpp()
                        .map(|stop| {
                            MonsterMoveStop {
                                mover_guid: tick.target_guid,
                                current_pos: stop.position,
                                spline_id: stop.spline_id,
                            }
                            .to_bytes()
                        });
                    Some(PeriodicCreatureKillLikeCpp {
                        caster_guid: tick.caster_guid,
                        creature_guid: tick.target_guid,
                        creature_entry: creature.entry(),
                        move_stop,
                    })
                } else {
                    None
                };
                Some((post_absorb_u32, overkill, after_hp, kill))
            })
            .flatten();
        if let Some((dmg, overkill, after_hp, kill)) = outcome {
            if kill.is_none() && !tick.caster_guid.is_empty() && dmg > 0 {
                let _ = wow_world_entities::apply_creature_threat_delta_with_redirects_from_core_like_cpp(
                    host.core(),
                    tick.target_guid,
                    tick.caster_guid,
                    dmg as f32,
                    false,
                    false,
                    0,
                );
            }
            host.core()
                .send_player_health_update_like_cpp(tick.target_guid, after_hp);
            let died = kill.is_some();
            if let Some(k) = kill {
                kills.push(k);
            }
            (dmg, overkill, died)
        } else {
            (0, 0, false)
        }
    }
}
