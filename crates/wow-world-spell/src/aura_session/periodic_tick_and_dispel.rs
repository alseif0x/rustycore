// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single periodic aura tick execution and SPELL_EFFECT_DISPEL.

use super::*;

pub(super) async fn execute_single_periodic_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    match tick.aura_type {
        aura_types::SPELL_AURA_PERIODIC_DAMAGE | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT => {
            let is_pct = tick.aura_type == aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT;
            let raw_opt: Option<u64> = if tick.target_is_player {
                host.core().canonical_player_snapshot_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return 0;
                    }
                    let max_hp = player.unit().data().max_health;
                    if is_pct {
                        ((max_hp as i128)
                            * i128::from(tick.base_amount.max(0))
                            * i128::from(tick.stack_count)
                            / 100) as u64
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
                        let max_hp = creature.unit().data().max_health;
                        if is_pct {
                            ((max_hp as i128)
                                * i128::from(tick.base_amount.max(0))
                                * i128::from(tick.stack_count)
                                / 100) as u64
                        } else {
                            u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
                        }
                    })
            };
            let Some(raw) = raw_opt.filter(|v| *v > 0) else {
                return;
            };
            let raw_u32 = raw.min(u32::MAX as u64) as u32;
            // C++ `AuraEffect::HandlePeriodicDamageAurasTick` (`SpellAuraEffects.cpp:5443, 5477`):
            // `damage = target->SpellDamageBonusTaken(caster, GetSpellInfo(), damage, DOT)`
            // applies `255` (mechanic), `87`/`270`/`271`/`295` (unless `ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`),
            // and caster Sanctified Wrath `123` bypass before absorbs.
            let school_mask_u32 = tick.school_mask.max(1) as u32;
            let difficulty = host.core().current_map_difficulty_id_like_cpp();
            let spell_store = host.hub_ref().catalogs.spell_store().cloned();
            let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();
            let class_options = host.hub_ref().catalogs.spell_class_options_store().cloned();
            let ignore_dmg_taken_mods = spell_store.as_deref().is_some_and(|store| {
                store.has_attribute_for_difficulty_like_cpp(
                    tick.spell_id,
                    difficulty,
                    difficulties.as_deref(),
                    4,
                    wow_data::spell::attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
                )
            });
            let mechanic_mask = spell_store.as_deref().map_or(0, |store| {
                store.spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
                    tick.spell_id,
                    difficulty,
                    difficulties.as_deref(),
                )
            });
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
            let modified_u32 = if is_melee_or_ranged_dot {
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
                    // C++ `Unit::SpellDamageBonusTaken` (`Unit.cpp:6856-6857`) uses `f32`
                    // (`float tmpDamage = pdamage * TakenTotalMod; return int32(std::max(tmpDamage, 0.0f));`).
                    ((raw_u32 as f32) * taken_mult).clamp(0.0, u32::MAX as f32) as u32
                } else {
                    raw_u32
                }
            };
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
                    // C++ `AuraEffect::HandlePeriodicDamageAurasTick` -> `Unit::DealDamage`
                    // (`Unit.cpp:950-1056`): routes lethal periodic damage through the full
                    // native player death transition (`DeathState::JustDied` -> `KillPlayer` ->
                    // `DeathState::Corpse` + spell teardown + CC flag resync) outside map locks.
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
                            Some((post_absorb.min(i32::MAX as u64) as i32, overkill, res.killed))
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
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid()
                        && tick.caster_guid != tick.target_guid
                    {
                        let effective = u64::from(
                            (dmg.max(0) as u32).saturating_sub(overkill.max(0) as u32),
                        );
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
                        if died {
                            creature.unit_mut().set_death_state(DeathState::JustDied);
                        } else if !tick.caster_guid.is_empty() && post_absorb_u32 > 0 {
                            creature
                                .unit_mut()
                                .subsystems_mut()
                                .combat
                                .add_threat(tick.caster_guid, post_absorb_u32 as f32);
                        }
                        Some((post_absorb.min(i32::MAX as u64) as i32, overkill, after_hp))
                    })
                    .flatten();
                if let Some((dmg, overkill, after_hp)) = outcome {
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
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    if Some(tick.caster_guid) == host.player_guid()
                        && tick.caster_guid != tick.target_guid
                    {
                        let effective = u64::from(
                            (dmg.max(0) as u32).saturating_sub(overkill.max(0) as u32),
                        );
                        if effective > 0 {
                            let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                                effective,
                                false,
                            );
                        }
                    }
                    dispatch_periodic_proc_like_cpp(
                        host,
                        tick,
                        true,
                        dmg.max(0) as u32,
                        item_guid_generator,
                        creature_spawn_catalogs,
                    )
                    .await;
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_HEAL | aura_types::SPELL_AURA_OBS_MOD_HEALTH => {
            let is_obs_pct = tick.aura_type == aura_types::SPELL_AURA_OBS_MOD_HEALTH;
            let base_heal: u64 = if is_obs_pct {
                // C++ `AuraEffect::HandlePeriodicHealAurasTick` (`SpellAuraEffects.cpp:1025-1026`):
                // `SPELL_AURA_OBS_MOD_HEALTH` computes `target->CountPctFromMaxHealth(damage)`.
                let pct = tick.base_amount.max(0);
                let max_hp = if tick.target_is_player {
                    host.core().canonical_player_snapshot_like_cpp(|player| {
                        if player.unit().is_alive() {
                            player.unit().data().max_health
                        } else {
                            0
                        }
                    })
                } else {
                    host.core()
                        .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                            if creature.unit().is_alive() {
                                creature.unit().data().max_health
                            } else {
                                0
                            }
                        })
                }
                .unwrap_or(0);
                u64::from(
                    crate::execution_session::wotlk_effects::count_pct_from_max_health_like_cpp(
                        max_hp, pct,
                    ),
                )
            } else {
                u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
            };
            if base_heal == 0 {
                return;
            }
            // C++ `AuraEffect::HandlePeriodicHealAurasTick` (`SpellAuraEffects.cpp:1030`):
            // `damage = target->SpellHealingBonusTaken(caster, GetSpellInfo(), damage, DOT)`.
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
            let modified_heal = ((base_heal.min(u32::MAX as u64) as f32) * taken_mult)
                .clamp(0.0, u32::MAX as f32) as u32;
            let (post_absorb_u32, absorbed_u32) = apply_periodic_heal_absorb_like_cpp(
                host,
                tick.caster_guid,
                tick.spell_id,
                tick.target_guid,
                tick.target_is_player,
                tick.school_mask.max(1) as u32,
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
                            crit: false,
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
                    // C++ `SpellAuraEffects.cpp:1051-1052`: %-based OBS_MOD_HEALTH does not proc auras.
                    if !is_obs_pct {
                        dispatch_periodic_proc_like_cpp(
                            host,
                            tick,
                            false,
                            amount.max(0) as u32,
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
                    // C++ `Unit::DealHeal` (`Unit.cpp:6313`, reached from periodic heals):
                    // invoke `CreatureAI::HealReceived(doneBy, addhealth)` strictly outside MapManager.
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
                            crit: false,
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
                            item_guid_generator,
                            creature_spawn_catalogs,
                        )
                        .await;
                    }
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_ENERGIZE | aura_types::SPELL_AURA_OBS_MOD_POWER => {
            let gain = tick
                .base_amount
                .max(0)
                .saturating_mul(i32::from(tick.stack_count));
            if gain == 0 || !tick.target_is_player {
                return;
            }
            let power_type = PowerType::from_i8(tick.misc_value_1 as i8).unwrap_or(PowerType::Mana);
            let applied = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return false;
                    }
                    let slot = power_type as usize;
                    if slot >= player.unit().data().power.len() {
                        return false;
                    }
                    let current = player.unit().data().power[slot];
                    let max_val = player.unit().data().max_power[slot];
                    let next = current.saturating_add(gain).min(max_val);
                    player.unit_mut().set_power(power_type, next);
                    true
                })
                .unwrap_or(false);
            if applied {
                let pkt = SpellPeriodicAuraLogPkt {
                    target_guid: tick.target_guid,
                    caster_guid: tick.caster_guid,
                    spell_id: tick.spell_id,
                    effects: vec![SpellPeriodicAuraLogEffect {
                        effect: tick.aura_type,
                        amount: gain,
                        original_damage: gain,
                        over_heal_or_kill: 0,
                        school_mask_or_power: tick.misc_value_1,
                        absorbed_or_amplitude: 0,
                        resisted: 0,
                        crit: false,
                    }],
                };
                publish_periodic_aura_log_like_cpp(host, &pkt);
            }
        }
        aura_types::SPELL_AURA_PERIODIC_LEECH => {
            let dmg = u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count);
            if dmg == 0 {
                return;
            }
            let multiplier = if tick.amplitude > 0.0 {
                tick.amplitude
            } else {
                1.0
            };
            let leech_heal = ((dmg as f32) * multiplier).round().max(0.0) as u64;
            if !tick.target_is_player {
                let outcome = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return None;
                        }
                        let pre_hp = creature.unit().data().health;
                        let dmg_u32 = dmg.min(u32::MAX as u64) as u32;
                        let died = creature.take_damage_before_death_state_like_cpp(dmg_u32);
                        let after_hp = creature.unit().data().health;
                        let overkill = if dmg > pre_hp {
                            (dmg - pre_hp).min(i32::MAX as u64) as i32
                        } else {
                            0
                        };
                        if died {
                            creature.unit_mut().set_death_state(DeathState::JustDied);
                        }
                        Some((dmg.min(i32::MAX as u64) as i32, overkill, after_hp))
                    })
                    .flatten();
                if let Some((amount, overkill, target_after_hp)) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, target_after_hp);
                    if Some(tick.caster_guid) == host.player_guid() {
                        if tick.caster_guid != tick.target_guid {
                            let effective_dmg = u64::from(
                                (amount.max(0) as u32).saturating_sub(overkill.max(0) as u32),
                            );
                            if effective_dmg > 0 {
                                let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                    wow_world_core::session::CriteriaTypeLikeCpp::DamageDealt,
                                    effective_dmg,
                                    false,
                                );
                            }
                        }
                        if leech_heal > 0
                            && let Some((caster_after_hp, effective_leech)) = host
                                .core()
                                .mutate_canonical_player_like_cpp(|player| {
                                    if !player.unit().is_alive() {
                                        return None;
                                    }
                                    let prev = player.unit().data().health;
                                    let next = prev
                                        .saturating_add(leech_heal)
                                        .min(player.unit().data().max_health);
                                    player.unit_mut().set_health(next);
                                    Some((next, next.saturating_sub(prev)))
                                })
                                .flatten()
                        {
                            host.core().send_player_health_update_like_cpp(
                                tick.caster_guid,
                                caster_after_hp,
                            );
                            if effective_leech > 0 {
                                let _ = host.hub_ref().update_damage_or_heal_criteria_like_cpp(
                                    wow_world_core::session::CriteriaTypeLikeCpp::HealingDone,
                                    effective_leech,
                                    true,
                                );
                            }
                        }
                    }
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: amount,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: 0,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL
        | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE => {
            if tick.trigger_spell <= 0 {
                return;
            }
            let meta = SpellCastMetadata {
                trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
                caster_guid_override: (!tick.caster_guid.is_empty()).then_some(tick.caster_guid),
                ..Default::default()
            };
            let _ = crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                tick.trigger_spell,
                tick.target_guid,
                ObjectGuid::EMPTY,
                SpellCastVisual::default(),
                SpellTargetData::default(),
                meta,
            )
            .await;
        }
        _ => {}
    }
}

/// C++ `Spell::EffectDispel` (`SpellEffects.cpp:2071-2175`):
/// removes up to `max_count` matching dispellable auras on player or creature,
/// emits `AuraUpdate` removal + `SMSG_SPELL_DISPELL_LOG`, and resyncs CC flags.
pub fn apply_dispel_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    dispel_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    dispel_type: u32,
    max_count: i32,
    difficulty_id: u8,
) -> usize {
    let dispel_mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
    if dispel_mask == 0 {
        return 0;
    }
    let count_limit = usize::try_from(max_count.max(1)).unwrap_or(1);
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return 0;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let mut dispelled_entries: Vec<SpellDispellData> = Vec::new();

    if Some(target_guid) == host.player_guid() {
        let player_immune_dispel_mask: u32 = host
            .core()
            .canonical_player_snapshot_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                let mut mask = 0u32;
                for dt in 1..32u32 {
                    if auras.is_immuned_to_dispel_type_like_cpp(dt) {
                        mask |= 1u32 << dt;
                    }
                }
                mask
            })
            .unwrap_or(0);
        let candidates: Vec<(u8, i32, bool)> = host
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .map(|auras| {
                let mut rows: Vec<(u8, i32, bool)> = auras
                    .values()
                    .filter_map(|aura| {
                        if spell_store.is_passive_like_cpp(aura.spell_id) {
                            return None;
                        }
                        let aura_dispel = spell_store.dispel_type_for_difficulty_like_cpp(
                            aura.spell_id,
                            aura.difficulty_id,
                            difficulty_store.as_deref(),
                        );
                        if aura_dispel == 0
                            || (dispel_mask & (1u32 << aura_dispel)) == 0
                            || (aura_dispel < 32
                                && (player_immune_dispel_mask & (1u32 << aura_dispel)) != 0)
                        {
                            return None;
                        }
                        let harmful = spell_store.get(aura.spell_id).is_some_and(|info| {
                            !wow_data::represented_spell_is_positive_like_cpp(info)
                        });
                        Some((aura.slot, aura.spell_id, harmful))
                    })
                    .collect();
                rows.sort_by_key(|(slot, _, _)| *slot);
                rows
            })
            .unwrap_or_default();

        for (slot, aura_spell_id, harmful) in candidates.into_iter().take(count_limit) {
            if host.remove_aura(slot).is_ok() {
                dispelled_entries.push(SpellDispellData {
                    spell_id: aura_spell_id,
                    harmful,
                    rolled: None,
                    needed: None,
                });
            }
        }
        if !dispelled_entries.is_empty() {
            sync_player_cc_unit_flags_like_cpp(host);
        }
    } else if target_guid.is_creature() {
        let tracked_for_target: Vec<wow_world_entities::RepresentedCreatureAuraLikeCpp> = host
            .split_world_entities_ref()
            .0
            .active_represented_creature_auras_like_cpp()
            .into_iter()
            .filter(|a| a.target_guid == target_guid)
            .collect();

        let mut removed_slots: Vec<u8> = Vec::new();
        for tracked in tracked_for_target {
            if dispelled_entries.len() >= count_limit {
                break;
            }
            if spell_store.is_passive_like_cpp(tracked.spell_id) {
                continue;
            }
            let aura_dispel = spell_store.dispel_type_for_difficulty_like_cpp(
                tracked.spell_id,
                difficulty_id,
                difficulty_store.as_deref(),
            );
            if aura_dispel == 0 || (dispel_mask & (1u32 << aura_dispel)) == 0 {
                continue;
            }
            let removed = host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    let auras = &mut creature.unit_mut().subsystems_mut().auras;
                    if auras.is_immuned_to_dispel_type_like_cpp(aura_dispel) {
                        return false;
                    }
                    let spell_u32 = u32::try_from(tracked.spell_id).unwrap_or(0);
                    let mut did_remove = false;
                    for effect_index in 0..u32::BITS {
                        let bit = 1u32 << effect_index;
                        if tracked.effect_mask & bit == 0 {
                            continue;
                        }
                        let applied = wow_entities::AppliedAuraRef::new(
                            spell_u32,
                            tracked.caster_guid,
                            tracked.slot,
                            bit,
                        );
                        did_remove |= auras.unapply_aura(applied, 0);
                    }
                    let _ = auras.clear_visible(tracked.slot);
                    did_remove
                })
                .unwrap_or(false);
            if removed {
                host.split_world_entities_mut()
                    .0
                    .remove_represented_creature_aura_slot_like_cpp(target_guid, tracked.slot);
                removed_slots.push(tracked.slot);
                let harmful = spell_store
                    .get(tracked.spell_id)
                    .is_some_and(|info| !wow_data::represented_spell_is_positive_like_cpp(info));
                dispelled_entries.push(SpellDispellData {
                    spell_id: tracked.spell_id,
                    harmful,
                    rolled: None,
                    needed: None,
                });
            }
        }
        for slot in removed_slots {
            let aura_pkt = wow_packet::packets::misc::AuraUpdate {
                unit_guid: target_guid,
                update_all: false,
                auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                }],
            };
            host.send_packet(&aura_pkt);
            host.broadcast_creature_packet_to_visible_set_like_cpp(
                target_guid,
                aura_pkt.to_bytes(),
            );
        }
        if !dispelled_entries.is_empty() {
            sync_creature_cc_unit_flags_like_cpp(host, target_guid);
        }
    }

    if dispelled_entries.is_empty() {
        return 0;
    }

    let count = dispelled_entries.len();
    let pkt = SpellDispellLogPkt {
        is_steal: false,
        is_break: false,
        target_guid,
        caster_guid,
        dispelled_by_spell_id: dispel_spell_id,
        data: dispelled_entries,
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
    count
}
