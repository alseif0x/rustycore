// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::AuraRemovalCxLikeCpp;
use super::stat_application::select_aura_stat_application;
use std::time::Instant;
use wow_core::ObjectGuid;
use wow_entities::{
    AuraApplicationLikeCpp as AuraApplication, RepresentedAuraEffectAmountLikeCpp,
    RepresentedAuraEffectLikeCpp, legacy_aura_duration_pair,
};
use wow_world_core::session::SPELL_PVP_RULES_ENABLED_LIKE_CPP;

impl AuraRemovalCxLikeCpp<'_> {
    pub fn apply_aura_with_effect_mask_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        duration_ms: u32,
        aura_flags: u32,
        effect_mask: u32,
    ) -> Result<(), &'static str> {
        self.apply_aura_with_effect_mask_provenance_and_update_like_cpp(
            spell_id,
            caster_guid,
            duration_ms,
            aura_flags,
            effect_mask,
            wow_entities::AuraCastProvenanceLikeCpp::default(),
            true,
        )
    }

    pub fn apply_aura_with_effect_mask_provenance_and_update_like_cpp(
        &mut self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        duration_ms: u32,
        aura_flags: u32,
        effect_mask: u32,
        provenance: wow_entities::AuraCastProvenanceLikeCpp,
        send_update: bool,
    ) -> Result<(), &'static str> {
        let Some((duration_total, duration_remaining)) =
            legacy_aura_duration_pair(duration_ms, duration_ms)
        else {
            return Err("Aura duration exceeds the signed application range");
        };
        let required_sickness = self.is_current_race_sickness_spell(spell_id) == Some(true);
        let selected_lifetime = required_sickness || matches!(spell_id, 8_326 | 20_584);
        let spell_store = self.spell_store.map(|store| store.as_ref());

        // C++ `Aura::RefreshForCaster` + `ModStackAmount(+1)` (`SpellAuras.cpp:890-980`)
        // and `Unit::IsHighestExclusiveAura` / `SpellMgr::CheckSpellGroupStackRules`
        // (`Unit.cpp:13356-13395`) for non-selected-lifetime player auras.
        let mut refreshed_slot_and_stacks: Option<(u8, u8)> = None;
        let mut refreshed_prev_stacks: u8 = 0;
        if !selected_lifetime
            && let Some(visible_auras) = self.player.visible_auras_snapshot_like_cpp()
        {
            if let Some(existing) = visible_auras
                .values()
                .find(|aura| aura.spell_id == spell_id && aura.caster_guid == caster_guid)
            {
                refreshed_prev_stacks = existing.stack_count.max(1);
                let max_stacks = u32::try_from(spell_id)
                    .ok()
                    .and_then(|id| {
                        self.spell_aura_options_store.and_then(|store| {
                            store.entry_for_spell_difficulty_like_cpp(id, self.map_difficulty_id)
                        })
                    })
                    .map_or(1u8, |entry| {
                        entry.cumulative_aura.min(u32::from(u8::MAX)) as u8
                    })
                    .max(1);
                let next_stacks = if max_stacks > 1 {
                    existing
                        .stack_count
                        .max(1)
                        .saturating_add(1)
                        .min(max_stacks)
                } else {
                    existing.stack_count.max(1)
                };
                refreshed_slot_and_stacks = Some((existing.slot, next_stacks));
            } else if let (Some(groups), Some(rules), Ok(new_spell_u32)) = (
                self.spell_group_store,
                self.spell_group_stack_rule_store,
                u32::try_from(spell_id),
            ) {
                let first_rank = |id: u32| {
                    self.spell_chain_store
                        .map_or(id, |chains| chains.first_spell_in_chain_like_cpp(id))
                };
                let new_groups =
                    groups.spell_spell_group_map_bounds_like_cpp(new_spell_u32, first_rank);
                if !new_groups.is_empty() {
                    let new_primary_amount = spell_store
                        .and_then(|store| store.get(spell_id))
                        .and_then(|spell| {
                            spell.effects().iter().find(|eff| {
                                1u32.checked_shl(eff.effect_index)
                                    .is_some_and(|bit| effect_mask & bit != 0)
                            })
                        })
                        .map_or(0, |eff| eff.calc_value_no_caster_like_cpp());
                    let mut slots_to_remove = Vec::new();
                    let mut blocked_by_higher = false;
                    for existing in visible_auras.values() {
                        let Ok(existing_u32) = u32::try_from(existing.spell_id) else {
                            continue;
                        };
                        for &group_id in new_groups {
                            if !groups.is_spell_member_of_spell_group_like_cpp(
                                existing_u32,
                                group_id,
                                first_rank,
                            ) {
                                continue;
                            }
                            match rules.spell_group_stack_rule_like_cpp(group_id) {
                                wow_data::SpellGroupStackRuleLikeCpp::Exclusive => {
                                    slots_to_remove.push(existing.slot);
                                }
                                wow_data::SpellGroupStackRuleLikeCpp::ExclusiveFromSameCaster => {
                                    if existing.caster_guid == caster_guid {
                                        slots_to_remove.push(existing.slot);
                                    }
                                }
                                wow_data::SpellGroupStackRuleLikeCpp::ExclusiveHighest => {
                                    let existing_amount = spell_store
                                        .and_then(|store| store.get(existing.spell_id))
                                        .and_then(|spell| {
                                            spell.effects().iter().find(|eff| {
                                                1u32.checked_shl(eff.effect_index).is_some_and(
                                                    |bit| existing.effect_mask & bit != 0,
                                                )
                                            })
                                        })
                                        .map_or(0, |eff| {
                                            eff.calc_value_no_caster_like_cpp().saturating_mul(
                                                i32::from(existing.stack_count.max(1)),
                                            )
                                        });
                                    if existing_amount.unsigned_abs()
                                        > new_primary_amount.unsigned_abs()
                                    {
                                        blocked_by_higher = true;
                                    } else {
                                        slots_to_remove.push(existing.slot);
                                    }
                                }
                                wow_data::SpellGroupStackRuleLikeCpp::Default
                                | wow_data::SpellGroupStackRuleLikeCpp::ExclusiveSameEffect => {}
                            }
                        }
                    }
                    if blocked_by_higher {
                        return Ok(());
                    }
                    slots_to_remove.sort_unstable();
                    slots_to_remove.dedup();
                    for old_slot in slots_to_remove {
                        let _ = self.remove_aura_like_cpp(old_slot);
                    }
                }
            }
        }

        // C++ `AuraEffect::HandleAuraModShapeshift` (`SpellAuraEffects.cpp:1807-1833`):
        // break roots/snares/polymorph for Druid shifts and remove any other active
        // `SPELL_AURA_MOD_SHAPESHIFT` aura before inserting the new form/stance.
        if !selected_lifetime
            && refreshed_slot_and_stacks.is_none()
            && let Some(form_id) = spell_store
                .and_then(|s| s.get(spell_id))
                .and_then(wow_world_spell::shapeshift_form_of_spell_like_cpp)
                .filter(|&f| f != 0)
        {
            self.prepare_shapeshift_apply_like_cpp(spell_id, form_id);
        }

        // Find the refreshed slot or a free slot (0-254) on the canonical Unit owner.
        let (slot, stack_count) = match refreshed_slot_and_stacks {
            Some((existing_slot, stacks)) => (existing_slot, stacks),
            None => (
                wow_world_spell::SessionSpellState::next_player_visible_aura_slot_with_access_like_cpp(
                    &self.player,
                )
                .ok_or("No free aura slots or missing Player aura owner")?,
                1,
            ),
        };
        let stat_application = if required_sickness {
            super::stat_application::select_selected_aura_stat_application(
                spell_store,
                spell_id,
                self.map_difficulty_id,
                self.difficulty_store,
                effect_mask,
            )?
        } else {
            select_aura_stat_application(spell_store, spell_id, effect_mask, false)?
        };
        let total_stat_percentage_effects =
            stat_application.as_ref().map_or(&[][..], |selection| {
                selection.total_stat_percentage_effects.as_slice()
            });
        let stat_cause = stat_application
            .as_ref()
            .and_then(|selection| selection.cause);
        let vital_shift = stat_application
            .as_ref()
            .map_or_else(Default::default, |selection| selection.vital_shift);
        if required_sickness && self.player.is_logged_in_like_cpp() {
            self.preflight_selected_sickness_stats()?;
        }
        let preserve_health_pct = vital_shift.preserve_health_pct
            || matches!(
                stat_cause,
                Some(
                    wow_world_core::session::PlayerStatApplicationCause::StatAura {
                        preserve_health_pct: true,
                        ..
                    }
                )
            );
        let stack_delta = i32::from(stack_count) - i32::from(refreshed_prev_stacks);
        let flat_health_delta = vital_shift.flat_health_delta.saturating_mul(stack_delta);
        let first_total_stat_percentage = total_stat_percentage_effects.first().copied();
        let (
            represented_effect,
            represented_amount,
            represented_misc_value,
            represented_multiplier,
        ) = if let Some((_, amount, _, stat_mask)) = first_total_stat_percentage {
            (
                Some(RepresentedAuraEffectLikeCpp::ModTotalStatPercentage),
                amount,
                Some(stat_mask),
                1.0 + amount as f32 / 100.0,
            )
        } else {
            (None, 0, None, 1.0)
        };
        let mut represented_effect_amounts: Vec<_> = total_stat_percentage_effects
            .iter()
            .filter_map(|(effect_index, amount, _, _)| {
                u8::try_from(*effect_index).ok().map(|effect_index| {
                    RepresentedAuraEffectAmountLikeCpp {
                        effect_index,
                        amount: amount.saturating_mul(i32::from(stack_count)),
                    }
                })
            })
            .collect();
        if let Some(script_store) = self.spell_script_names_store
            && u32::try_from(spell_id).is_ok_and(|sid| {
                wow_world_spell::spell_scripts::has_registered_aura_script_like_cpp(
                    Some(script_store),
                    sid,
                )
            })
        {
            let core = self.mount.core_like_cpp();
            let owner_guid = core.player_guid().unwrap_or(ObjectGuid::EMPTY);
            for eff_idx in 0u8..32 {
                if (effect_mask & (1u32 << eff_idx)) == 0 {
                    continue;
                }
                let base_amt = represented_effect_amounts
                    .iter()
                    .find(|r| r.effect_index == eff_idx)
                    .map(|r| r.amount)
                    .or_else(|| {
                        spell_store.and_then(|s| s.get(spell_id)).and_then(|info| {
                            info.effects()
                                .iter()
                                .find(|e| e.effect_index == u32::from(eff_idx))
                                .map(|e| e.effect_base_points)
                        })
                    })
                    .unwrap_or(0);
                let (new_amt, _) =
                    wow_world_spell::spell_scripts::run_session_aura_calc_amount_hook_like_cpp(
                        core,
                        Some(script_store),
                        spell_id,
                        eff_idx,
                        caster_guid,
                        owner_guid,
                        base_amt,
                    );
                if new_amt != base_amt {
                    if let Some(row) = represented_effect_amounts
                        .iter_mut()
                        .find(|r| r.effect_index == eff_idx)
                    {
                        row.amount = new_amt;
                    } else {
                        represented_effect_amounts.push(RepresentedAuraEffectAmountLikeCpp {
                            effect_index: eff_idx,
                            amount: new_amt,
                        });
                    }
                }
                let on_apply =
                    wow_world_spell::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
                        core,
                        Some(script_store),
                        wow_world_spell::spell_scripts::AuraHookKindLikeCpp::OnEffectApply,
                        spell_id,
                        eff_idx,
                        caster_guid,
                        owner_guid,
                        new_amt,
                        stack_count,
                        0,
                        None,
                    );
                wow_world_spell::spell_scripts::queue_deferred_script_actions_like_cpp(
                    owner_guid,
                    on_apply.actions,
                );
            }
        }

        // Create or refresh aura
        let aura_difficulty_id = self.player.aura_difficulty_like_cpp();
        let [aura_interrupt_flags, aura_interrupt_flags2] = spell_store
            .and_then(|store| {
                store.aura_interrupt_flags_for_difficulty_like_cpp(
                    spell_id,
                    aura_difficulty_id,
                    self.difficulty_store,
                )
            })
            .unwrap_or([0, 0]);
        let aura = AuraApplication {
            spell_id,
            difficulty_id: aura_difficulty_id,
            caster_guid,
            slot,
            duration_total,
            duration_remaining,
            stack_count,
            aura_flags,
            effect_mask,
            aura_interrupt_flags,
            aura_interrupt_flags2,
            represented_effect,
            represented_amount: represented_amount.saturating_mul(i32::from(stack_count)),
            represented_effect_amounts: represented_effect_amounts.clone(),
            represented_misc_value,
            represented_multiplier,
            applied_at: Instant::now(),
        };
        let no_reagent_mask = self.no_reagent_mask_after_aura_apply_like_cpp(&aura)?;

        if !self
            .spell
            .insert_player_visible_aura_with_access_and_provenance_like_cpp(
                &mut self.player,
                self.spell_store.map(|store| store.as_ref()),
                aura,
                provenance,
            )
        {
            return Err("Missing Player aura owner");
        }
        if let Some(mask) = no_reagent_mask {
            self.player
                .set_no_reagent_cost_mask_like_cpp(mask)
                .ok_or("Missing Player owner for NoReagentCostMask")?;
        }
        self.player.apply_player_threat_aura_for_consumer_like_cpp(
            spell_id,
            caster_guid,
            slot,
            effect_mask,
            required_sickness,
            selected_lifetime,
            &represented_effect_amounts,
            spell_store,
            self.difficulty_store,
            self.consumer_test,
        );

        if selected_lifetime {
            self.player
                .set_visible_aura_update_pending(slot, true)
                .ok_or("Missing Player aura owner")?;
        } else if send_update {
            self.spell
                .send_aura_update_applied_with_stacks_and_access_like_cpp(
                    &self.player,
                    spell_id,
                    slot,
                    caster_guid,
                    duration_ms,
                    aura_flags,
                    effect_mask,
                    stack_count,
                    #[cfg(any(test, feature = "test-fixtures"))]
                    self.player_level,
                );
        }
        // C++ applies login/load auras while Player is not yet in world, then
        // folds their modifiers into UpdateAllStats and the initial
        // CreateObject. Do not publish a VALUES delta for a GUID the client
        // has not created yet. Selected sickness and dead/continued Players
        // update the canonical VALUES snapshot; unrelated Alive auras preserve
        // the established immediate stat packet.
        if self.player.is_logged_in_like_cpp()
            && (stat_cause.is_some() || vital_shift.affects_vitals)
        {
            let use_values_application =
                stat_cause.is_some() && self.stat_application_uses_values(required_sickness);
            let damage_pct_op = stat_cause.map_or(
                wow_data::player::PlayerDamagePctOperation::PreserveOffhand,
                |c| c.damage_pct_operation(),
            );
            let player = self.stats.reborrow_like_cpp(
                &self.player,
                #[cfg(any(test, feature = "test-fixtures"))]
                &*self.shapeshift_form,
            );
            let mut stats = wow_world_inventory::CharacterStatsApplicationCxLikeCpp::new(
                player,
                &*self.inventory,
                self.player.packet_publication_like_cpp(),
            );
            if let Some(cause) = stat_cause.filter(|_| use_values_application) {
                if stats.apply_stats_for_values(cause).is_none() {
                    #[cfg(any(test, feature = "test-fixtures"))]
                    if self.player.player_handle_absent_like_cpp() {
                        stats.send_aura_stat_and_vital_update_like_cpp(
                            preserve_health_pct,
                            flat_health_delta,
                            vital_shift.shift_mana_by_max_delta,
                            damage_pct_op,
                        );
                    } else {
                        return Err("Unable to apply calculated Player stats");
                    }
                    #[cfg(not(any(test, feature = "test-fixtures")))]
                    return Err("Unable to apply calculated Player stats");
                }
            } else {
                stats.send_aura_stat_and_vital_update_like_cpp(
                    preserve_health_pct,
                    flat_health_delta,
                    vital_shift.shift_mana_by_max_delta,
                    damage_pct_op,
                );
            }
        }
        if spell_id == SPELL_PVP_RULES_ENABLED_LIKE_CPP {
            let _ = self.item_scaling_phase_like_cpp();
        }
        // C++ `AuraEffect::HandleModAttackSpeed`/`HandleModMeleeSpeedPct`/
        // `HandleModCombatSpeedPct`/`HandleAuraModRangedHaste`
        // (`SpellAuraEffects.cpp:4353-4393`) reinstall the attack-time
        // multipliers on every apply.
        self.sync_attack_speed_phase_like_cpp(self.spell_store.map(|store| store.as_ref()));
        // C++ `AuraEffect::HandleAuraModShapeshift` -> `Player::InitDataForForm`
        // (`Player.cpp:22076-22098`) owns the form and recalcs its attack times
        // and damage.
        if let Some(mutation) = self.shapeshift_ownership_phase_like_cpp(spell_id) {
            self.sync_shapeshift_form_like_cpp(mutation, spell_id);
        }
        self.display_power_phase_like_cpp(spell_id);
        // C++ `AuraEffect::HandlePlayScene` (`SpellAuraEffects.cpp:6110-6123`) and
        // `HandleModSpellCategoryCooldown` (`SpellAuraEffects.cpp:6042-6055`):
        // run only on `AURA_EFFECT_HANDLE_REAL` (not refresh).
        if refreshed_slot_and_stacks.is_none() {
            self.apply_event_start_cooldown_phase_like_cpp(
                spell_id,
                caster_guid,
                aura_difficulty_id,
                0,
            );
            self.apply_play_scene_phase_like_cpp(spell_id, aura_difficulty_id, effect_mask);
            self.sync_category_cooldown_mod_phase_like_cpp(
                spell_id,
                aura_difficulty_id,
                effect_mask,
                &represented_effect_amounts,
                true,
            );
            self.sync_force_reaction_phase_like_cpp(
                spell_id,
                aura_difficulty_id,
                effect_mask,
                &represented_effect_amounts,
                true,
            );
            self.sync_force_weather_phase_like_cpp(spell_id, aura_difficulty_id, effect_mask, true);
        }
        self.sync_secondary_combat_auras_phase_like_cpp(
            spell_id,
            caster_guid,
            aura_difficulty_id,
            effect_mask,
            true,
            refreshed_slot_and_stacks.is_none(),
        );
        self.sync_vital_trigger_on_apply_phase_like_cpp(
            spell_id,
            aura_difficulty_id,
            effect_mask,
            &represented_effect_amounts,
            refreshed_slot_and_stacks.is_none(),
        );
        self.sync_water_breathing_mirror_timers_phase_like_cpp(
            spell_id,
            aura_difficulty_id,
            effect_mask,
        );
        if let Some(script_store) = self.spell_script_names_store
            && u32::try_from(spell_id).is_ok_and(|sid| {
                wow_world_spell::spell_scripts::has_aura_hook_like_cpp(
                    Some(script_store),
                    sid,
                    wow_world_spell::spell_scripts::AuraHookKindLikeCpp::AfterEffectApply,
                )
            })
        {
            let core = self.mount.core_like_cpp();
            let owner_guid = core.player_guid().unwrap_or(ObjectGuid::EMPTY);
            for eff_idx in 0u8..32 {
                if (effect_mask & (1u32 << eff_idx)) == 0 {
                    continue;
                }
                let amt = represented_effect_amounts
                    .iter()
                    .find(|r| r.effect_index == eff_idx)
                    .map_or(represented_amount, |r| r.amount);
                let after =
                    wow_world_spell::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
                        core,
                        Some(script_store),
                        wow_world_spell::spell_scripts::AuraHookKindLikeCpp::AfterEffectApply,
                        spell_id,
                        eff_idx,
                        caster_guid,
                        owner_guid,
                        amt,
                        stack_count,
                        0,
                        None,
                    );
                wow_world_spell::spell_scripts::queue_deferred_script_actions_like_cpp(
                    owner_guid,
                    after.actions,
                );
            }
        }

        Ok(())
    }
}
