// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single periodic aura tick execution (`AuraEffect::PeriodicTick`,
//! `SpellAuraEffects.cpp:1130-1192, 5410-5927`).

use wow_packet::packets::movement::MonsterMoveStop;

use crate::effect_session::{
    represented_spell_damage_bonus_done_like_cpp, represented_spell_healing_bonus_done_like_cpp,
};

use super::super::periodic_absorb::{
    apply_periodic_damage_absorb_like_cpp, apply_periodic_heal_absorb_like_cpp,
};
use super::super::periodic_leech_and_burn::{
    execute_periodic_leech_tick_like_cpp, execute_periodic_power_burn_tick_like_cpp,
    execute_periodic_trigger_spell_tick_like_cpp,
};
use super::super::periodic_math::{
    PeriodicCreatureKillLikeCpp, apply_periodic_armor_and_aoe_avoidance_like_cpp,
    ceil_pct_of_max_health_like_cpp, is_target_tick_immune_like_cpp, publish_tick_immune_like_cpp,
    resolve_periodic_crit_damage_like_cpp, resolve_periodic_crit_heal_like_cpp,
};
use super::super::periodic_special_ticks::{
    execute_periodic_energize_or_obs_mod_power_tick_like_cpp,
    execute_periodic_health_funnel_tick_like_cpp, execute_periodic_mana_leech_tick_like_cpp,
};
use super::*;

/// Shared C++ victim damage-taken resolution (`SpellDamageBonusTaken` /
/// `MeleeDamageBonusTaken`) for periodic damage, leech, and power burn ticks.
pub(crate) fn apply_periodic_damage_taken_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    tick: &DuePeriodicTick,
    difficulty: u8,
    school_mask_u32: u32,
    mechanic_mask: u64,
    ignore_dmg_taken_mods: bool,
    raw_u32: u32,
) -> u32 {
    if raw_u32 == 0 {
        return 0;
    }
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();
    let class_options = host.hub_ref().catalogs.spell_class_options_store().cloned();
    let caster_ignore_resist = if Some(tick.caster_guid) == host.player_guid() {
        host.core()
            .canonical_player_snapshot_like_cpp(|player| {
                crate::aura_session::collect_ignore_target_resist_amounts_like_cpp(
                    &player.unit().subsystems().auras,
                    spell_store.as_deref(),
                    difficulties.as_deref(),
                    school_mask_u32,
                )
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let dmg_class = spell_store.as_deref().and_then(|store| {
        store.spell_dmg_class_for_difficulty_like_cpp(
            tick.spell_id,
            difficulty,
            difficulties.as_deref(),
        )
    });
    let is_melee_or_ranged_dot = matches!(
        dmg_class,
        Some(
            crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP
                | crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP
        )
    );
    let is_ranged_dot =
        dmg_class == Some(crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP);
    if is_melee_or_ranged_dot {
        let (flat, mult) = if tick.target_is_player {
            host.core()
                .canonical_player_snapshot_like_cpp(|player| {
                    crate::aura_session::victim_melee_spell_damage_taken_like_cpp(
                        &player.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        tick.caster_guid,
                        school_mask_u32,
                        tick.spell_id,
                        difficulty,
                        mechanic_mask,
                        is_ranged_dot,
                        true,
                        &caster_ignore_resist,
                    )
                })
                .unwrap_or((0, 1.0))
        } else {
            host.core()
                .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                    crate::aura_session::victim_melee_spell_damage_taken_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        tick.caster_guid,
                        school_mask_u32,
                        tick.spell_id,
                        difficulty,
                        mechanic_mask,
                        is_ranged_dot,
                        true,
                        &caster_ignore_resist,
                    )
                })
                .unwrap_or((0, 1.0))
        };
        crate::aura_session::apply_melee_damage_bonus_taken_like_cpp(raw_u32, flat, mult)
    } else {
        let taken_mult = if tick.target_is_player {
            host.core()
                .canonical_player_snapshot_like_cpp(|player| {
                    crate::aura_session::victim_spell_damage_taken_multiplier_like_cpp(
                        &player.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        tick.caster_guid,
                        school_mask_u32,
                        tick.spell_id,
                        difficulty,
                        mechanic_mask,
                        ignore_dmg_taken_mods,
                        true,
                        &caster_ignore_resist,
                    )
                })
                .unwrap_or(1.0)
        } else {
            host.core()
                .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                    crate::aura_session::victim_spell_damage_taken_multiplier_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        class_options.as_deref(),
                        tick.caster_guid,
                        school_mask_u32,
                        tick.spell_id,
                        difficulty,
                        mechanic_mask,
                        ignore_dmg_taken_mods,
                        true,
                        &caster_ignore_resist,
                    )
                })
                .unwrap_or(1.0)
        };
        if (taken_mult - 1.0).abs() > 1e-5 {
            ((raw_u32 as f32) * taken_mult).clamp(0.0, u32::MAX as f32) as u32
        } else {
            raw_u32
        }
    }
}

pub(super) async fn execute_single_periodic_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    kills: &mut Vec<PeriodicCreatureKillLikeCpp>,
) {
    let difficulty = host.core().current_map_difficulty_id_like_cpp();
    let script_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    let mut tick_owned = tick.clone();
    if let Some(store) = script_store.as_deref() {
        let eff_idx_u8 = tick.effect_index.min(u32::from(u8::MAX)) as u8;
        let update_out = crate::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
            host.core(),
            Some(store),
            crate::spell_scripts::AuraHookKindLikeCpp::OnEffectUpdatePeriodic,
            tick.spell_id,
            eff_idx_u8,
            tick.caster_guid,
            tick.target_guid,
            tick_owned.base_amount,
            tick.stack_count,
            0,
            None,
        );
        tick_owned.base_amount = update_out.amount;
        let periodic_out = crate::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
            host.core(),
            Some(store),
            crate::spell_scripts::AuraHookKindLikeCpp::OnEffectPeriodic,
            tick.spell_id,
            eff_idx_u8,
            tick.caster_guid,
            tick.target_guid,
            tick_owned.base_amount,
            tick.stack_count,
            0,
            None,
        );
        tick_owned.base_amount =
            crate::spell_scripts::run_session_aura_calc_damage_and_healing_hook_like_cpp(
                host.core(),
                Some(store),
                tick.spell_id,
                eff_idx_u8,
                tick.caster_guid,
                tick.target_guid,
                periodic_out.amount,
            );
        let mut actions = update_out.actions;
        actions.extend(periodic_out.actions);
        if !actions.is_empty() {
            let _ = crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                actions,
                1,
            )
            .await;
        }
        if periodic_out.prevent_default_action {
            return;
        }
    }
    let tick = &tick_owned;
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();
    let attrs = spell_store
        .as_deref()
        .and_then(|s| {
            s.misc_attributes_for_difficulty_like_cpp(
                tick.spell_id,
                difficulty,
                difficulties.as_deref(),
            )
        })
        .unwrap_or([0; 15]);
    let mechanic_mask = spell_store.as_deref().map_or(0, |store| {
        store.spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
            tick.spell_id,
            difficulty,
            difficulties.as_deref(),
        )
    });

    match tick.aura_type {
        aura_types::SPELL_AURA_PERIODIC_DAMAGE | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT => {
            let is_pct = tick.aura_type == aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT;
            let school_mask_u32 = tick.school_mask.max(1) as u32;
            if is_target_tick_immune_like_cpp(
                host,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                &attrs,
                true,
            ) {
                publish_tick_immune_like_cpp(
                    host,
                    tick.caster_guid,
                    tick.target_guid,
                    tick.spell_id,
                );
                return;
            }
            let raw_opt: Option<u64> = if tick.target_is_player {
                host.core().canonical_player_snapshot_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return 0;
                    }
                    if is_pct {
                        ceil_pct_of_max_health_like_cpp(
                            player.unit().data().max_health,
                            tick.base_amount,
                            tick.stack_count,
                        )
                    } else {
                        u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
                    }
                })
            } else {
                host.core()
                    .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return 0;
                        }
                        if is_pct {
                            ceil_pct_of_max_health_like_cpp(
                                creature.unit().data().max_health,
                                tick.base_amount,
                                tick.stack_count,
                            )
                        } else {
                            u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
                        }
                    })
            };
            let Some(raw) = raw_opt.filter(|v| *v > 0) else {
                return;
            };
            let base_u32 = raw.min(u32::MAX as u64) as u32;
            let done_u32 = if is_pct {
                base_u32
            } else {
                let stacks_f = f32::from(tick.stack_count.max(1));
                represented_spell_damage_bonus_done_like_cpp(
                    host,
                    tick.spell_id,
                    tick.effect_index,
                    tick.caster_guid,
                    tick.target_guid,
                    tick.bonus_coefficient * stacks_f,
                    tick.bonus_coefficient_from_ap * stacks_f,
                    base_u32,
                )
            };
            let ignore_dmg_taken_mods =
                (attrs[4] & attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS) != 0;
            let after_taken_u32 = apply_periodic_damage_taken_like_cpp(
                host,
                tick,
                difficulty,
                school_mask_u32,
                mechanic_mask,
                ignore_dmg_taken_mods,
                done_u32,
            );
            let (after_crit_u32, is_crit) = resolve_periodic_crit_damage_like_cpp(
                host,
                tick.spell_id,
                tick.caster_guid,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                &attrs,
                after_taken_u32,
            );
            let modified_u32 = apply_periodic_armor_and_aoe_avoidance_like_cpp(
                host,
                tick.spell_id,
                tick.effect_type,
                tick.caster_guid,
                tick.target_guid,
                tick.target_is_player,
                difficulty,
                school_mask_u32,
                mechanic_mask,
                &attrs,
                after_crit_u32,
            );
            let (post_absorb_u32, absorbed_u32) = apply_periodic_damage_absorb_like_cpp(
                host,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                modified_u32,
            );
            let post_absorb = u64::from(post_absorb_u32);
            if tick.target_is_player {
                let alive_and_ready = host
                    .core()
                    .canonical_player_snapshot_like_cpp(|player| {
                        player.unit().is_alive() && !player.has_unresolved_native_death_operation()
                    })
                    .unwrap_or(false);
                if !alive_and_ready {
                    return;
                }
                let applied_outcome: Option<(i32, i32, bool)> = if post_absorb_u32 > 0 {
                    let durability_loss = tick.caster_guid != tick.target_guid;
                    let context = wow_entities::PlayerDeathOperationContext::new(
                        tick.caster_guid,
                        durability_loss,
                    );
                    match crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
                        host,
                        post_absorb_u32,
                        context,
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
                            Some((
                                post_absorb.min(i32::MAX as u64) as i32,
                                overkill,
                                res.killed,
                            ))
                        }
                        Err(_) => None,
                    }
                } else {
                    Some((0, 0, false))
                };
                if let Some((dmg, overkill, killed)) = applied_outcome {
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount: dmg,
                            original_damage: modified_u32.min(i32::MAX as u32) as i32,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: is_crit,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid()
                        && tick.caster_guid != tick.target_guid
                    {
                        let effective =
                            u64::from((dmg.max(0) as u32).saturating_sub(overkill.max(0) as u32));
                        if effective > 0 {
                            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                                effective,
                                true,
                            );
                        }
                    }
                    if !killed && (post_absorb_u32 > 0 || absorbed_u32 > 0) {
                        let _ = crate::interrupt_player_auras_on_damage_like_cpp(
                            host,
                            Some(tick.spell_id),
                            false,
                            post_absorb_u32 > 0,
                            true,
                        );
                    }
                    if !killed {
                        dispatch_periodic_proc_like_cpp(
                            host,
                            tick,
                            true,
                            dmg.max(0) as u32,
                            is_crit,
                            item_guid_generator,
                            creature_spawn_catalogs,
                        )
                        .await;
                    }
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
                        Some((post_absorb.min(i32::MAX as u64) as i32, overkill, after_hp, kill))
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
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount: dmg,
                            original_damage: modified_u32.min(i32::MAX as u32) as i32,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: is_crit,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid()
                        && tick.caster_guid != tick.target_guid
                    {
                        let effective =
                            u64::from((dmg.max(0) as u32).saturating_sub(overkill.max(0) as u32));
                        if effective > 0 {
                            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                                effective,
                                false,
                            );
                        }
                    }
                    let died = kill.is_some();
                    if let Some(k) = kill {
                        kills.push(k);
                    }
                    if !died {
                        dispatch_periodic_proc_like_cpp(
                            host,
                            tick,
                            true,
                            dmg.max(0) as u32,
                            is_crit,
                            item_guid_generator,
                            creature_spawn_catalogs,
                        )
                        .await;
                    }
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_HEAL | aura_types::SPELL_AURA_OBS_MOD_HEALTH => {
            let is_obs_pct = tick.aura_type == aura_types::SPELL_AURA_OBS_MOD_HEALTH;
            let school_mask_u32 = tick.school_mask.max(1) as u32;
            if is_target_tick_immune_like_cpp(
                host,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                &attrs,
                false,
            ) {
                publish_tick_immune_like_cpp(
                    host,
                    tick.caster_guid,
                    tick.target_guid,
                    tick.spell_id,
                );
                return;
            }
            let target_hp_info = if tick.target_is_player {
                host.core().canonical_player_snapshot_like_cpp(|player| {
                    (
                        player.unit().is_alive(),
                        player.unit().data().health,
                        player.unit().data().max_health,
                    )
                })
            } else {
                host.core()
                    .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                        (
                            creature.unit().is_alive(),
                            creature.unit().data().health,
                            creature.unit().data().max_health,
                        )
                    })
            };
            let Some((alive, cur_hp, max_hp)) = target_hp_info else {
                return;
            };
            if !alive || (tick.is_permanent && cur_hp >= max_hp) {
                return;
            }
            let base_heal: u64 = if is_obs_pct {
                u64::from(
                    crate::execution_session::wotlk_effects::count_pct_from_max_health_like_cpp(
                        max_hp,
                        tick.base_amount.max(0),
                    ),
                )
            } else {
                u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
            };
            if base_heal == 0 {
                return;
            }
            let base_heal_u32 = base_heal.min(u32::MAX as u64) as u32;
            let done_heal = if is_obs_pct {
                base_heal_u32
            } else {
                let stacks_f = f32::from(tick.stack_count.max(1));
                represented_spell_healing_bonus_done_like_cpp(
                    host,
                    tick.spell_id,
                    tick.caster_guid,
                    tick.target_guid,
                    tick.bonus_coefficient * stacks_f,
                    tick.bonus_coefficient_from_ap * stacks_f,
                    base_heal_u32,
                )
            };
            let taken_mult = if tick.target_is_player {
                crate::aura_session::compute_player_healing_taken_multiplier_like_cpp(
                    host.hub_ref(),
                    true,
                    Some(tick.caster_guid),
                )
            } else {
                host.core()
                    .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                        creature
                            .unit()
                            .subsystems()
                            .auras
                            .healing_taken_multiplier_for_type_like_cpp(
                                true,
                                Some(tick.caster_guid),
                            )
                    })
                    .unwrap_or(1.0)
            };
            let after_taken_heal =
                ((done_heal as f32) * taken_mult).clamp(0.0, u32::MAX as f32) as u32;
            let (modified_heal, is_crit) = resolve_periodic_crit_heal_like_cpp(
                host,
                tick.spell_id,
                tick.caster_guid,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                &attrs,
                after_taken_heal,
            );
            let (post_absorb_u32, absorbed_u32) = apply_periodic_heal_absorb_like_cpp(
                host,
                tick.caster_guid,
                tick.spell_id,
                tick.target_guid,
                tick.target_is_player,
                school_mask_u32,
                modified_heal,
            );
            let heal = u64::from(post_absorb_u32);
            if tick.target_is_player {
                let outcome = host.core().mutate_canonical_player_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return None;
                    }
                    let pre_hp = player.unit().data().health;
                    let max_hp = player.unit().data().max_health;
                    let after_hp = pre_hp.saturating_add(heal).min(max_hp);
                    let effective = after_hp.saturating_sub(pre_hp);
                    let overheal = heal.saturating_sub(effective);
                    player.unit_mut().set_health(after_hp);
                    Some((
                        heal.min(i32::MAX as u64) as i32,
                        overheal.min(i32::MAX as u64) as i32,
                        after_hp,
                    ))
                });
                if let Some(Some((amount, overheal, after_hp))) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: modified_heal.min(i32::MAX as u32) as i32,
                            over_heal_or_kill: overheal,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: is_crit,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid() {
                        let effective = u64::from(
                            (amount.max(0) as u32).saturating_sub(overheal.max(0) as u32),
                        );
                        if effective > 0 {
                            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                wow_world_core::session::CriteriaTypeLikeCpp::HealingDone,
                                effective,
                                true,
                            );
                        }
                    }
                    if !is_obs_pct {
                        dispatch_periodic_proc_like_cpp(
                            host,
                            tick,
                            false,
                            amount.max(0) as u32,
                            is_crit,
                            item_guid_generator,
                            creature_spawn_catalogs,
                        )
                        .await;
                    }
                }
            } else {
                let outcome = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return None;
                        }
                        let pre_hp = creature.unit().data().health;
                        let max_hp = creature.unit().data().max_health;
                        let after_hp = pre_hp.saturating_add(heal).min(max_hp);
                        let effective = after_hp.saturating_sub(pre_hp);
                        let overheal = heal.saturating_sub(effective);
                        creature.unit_mut().set_health(after_hp);
                        Some((
                            heal.min(i32::MAX as u64) as i32,
                            overheal.min(i32::MAX as u64) as i32,
                            after_hp,
                        ))
                    })
                    .flatten();
                if let Some((amount, overheal, after_hp)) = outcome {
                    wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                        host.core(),
                        wow_world_core::session::SmartCombatHookEventLikeCpp::ReceiveHeal {
                            target_guid: tick.target_guid,
                            healer_guid: Some(tick.caster_guid),
                            heal_amount: heal.min(u64::from(u32::MAX)) as u32,
                        },
                    );
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: modified_heal.min(i32::MAX as u32) as i32,
                            over_heal_or_kill: overheal,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: is_crit,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid() {
                        let effective = u64::from(
                            (amount.max(0) as u32).saturating_sub(overkill_zero(overheal)),
                        );
                        if effective > 0 {
                            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                wow_world_core::session::CriteriaTypeLikeCpp::HealingDone,
                                effective,
                                false,
                            );
                        }
                    }
                    if !is_obs_pct {
                        dispatch_periodic_proc_like_cpp(
                            host,
                            tick,
                            false,
                            amount.max(0) as u32,
                            is_crit,
                            item_guid_generator,
                            creature_spawn_catalogs,
                        )
                        .await;
                    }
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_ENERGIZE | aura_types::SPELL_AURA_OBS_MOD_POWER => {
            execute_periodic_energize_or_obs_mod_power_tick_like_cpp(host, tick, &attrs);
        }
        aura_types::SPELL_AURA_PERIODIC_LEECH => {
            execute_periodic_leech_tick_like_cpp(
                host,
                tick,
                &attrs,
                difficulty,
                mechanic_mask,
                item_guid_generator,
                creature_spawn_catalogs,
                kills,
            )
            .await;
        }
        aura_types::SPELL_AURA_PERIODIC_HEALTH_FUNNEL => {
            execute_periodic_health_funnel_tick_like_cpp(
                host,
                tick,
                &attrs,
                item_guid_generator,
                creature_spawn_catalogs,
            )
            .await;
        }
        aura_types::SPELL_AURA_PERIODIC_MANA_LEECH => {
            execute_periodic_mana_leech_tick_like_cpp(host, tick, &attrs).await;
        }
        aura_types::SPELL_AURA_POWER_BURN => {
            execute_periodic_power_burn_tick_like_cpp(
                host,
                tick,
                &attrs,
                difficulty,
                mechanic_mask,
                item_guid_generator,
                creature_spawn_catalogs,
                kills,
            )
            .await;
        }
        aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL
        | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE => {
            execute_periodic_trigger_spell_tick_like_cpp(
                host,
                tick,
                item_guid_generator,
                creature_spawn_catalogs,
            )
            .await;
        }
        _ => {}
    }
}

fn overkill_zero(v: i32) -> u32 {
    v.max(0) as u32
}
