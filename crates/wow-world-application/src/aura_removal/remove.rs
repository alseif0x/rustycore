// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    pub fn remove_aura_like_cpp(&mut self, slot: u8) -> Result<(), &'static str> {
        let removal_target = self
            .player
            .aura_subsystem_snapshot_like_cpp()
            .and_then(|auras| auras.runtime_application_like_cpp(slot).cloned());
        let selected_sickness = removal_target
            .as_ref()
            .is_some_and(|aura| self.is_current_race_sickness_spell(aura.spell_id) == Some(true));
        if selected_sickness {
            let aura = removal_target
                .as_ref()
                .expect("selected sickness came from the removal target");
            let spell_store = self
                .spell_store
                .map(|store| store.as_ref())
                .ok_or("Missing SpellInfo for the race-selected sickness removal")?;
            let spell_id = u32::try_from(aura.spell_id)
                .map_err(|_| "Invalid race-selected sickness SpellInfo key")?;
            let actual_difficulty = wow_data::spell::resolve_spell_info_key_difficulty(
                spell_store,
                spell_id,
                aura.difficulty_id,
                self.difficulty_store,
            )
            .map_err(|_| "Unable to resolve race-selected sickness removal key")?
            .ok_or("Missing SpellInfo for the race-selected sickness removal")?;
            let effects = wow_data::spell::resolve_spell_effect_rows(
                spell_store,
                aura.spell_id,
                actual_difficulty,
                self.difficulty_store,
            )
            .map_err(|_| "Unable to resolve race-selected sickness removal effects")?;
            super::sickness::validate_selected_sickness_data(
                aura.spell_id,
                effects.iter().copied(),
                aura.effect_mask,
            )?;
            self.preflight_selected_sickness_stats()?;
        }
        let no_reagent_mask = self.no_reagent_mask_after_aura_remove_like_cpp(slot)?;
        let prepared_ghost_wisp = self.prepare_ghost_wisp_removal(slot)?;
        if let (Some(script_store), Some(aura)) =
            (self.spell_script_names_store, removal_target.as_ref())
            && u32::try_from(aura.spell_id).is_ok_and(|sid| {
                wow_world_spell::spell_scripts::has_aura_hook_like_cpp(
                    Some(script_store),
                    sid,
                    wow_world_spell::spell_scripts::AuraHookKindLikeCpp::OnEffectRemove,
                )
            })
        {
            let core = self.mount.core_like_cpp();
            let owner_guid = core.player_guid().unwrap_or(wow_core::ObjectGuid::EMPTY);
            for eff_idx in 0u8..32 {
                if (aura.effect_mask & (1u32 << eff_idx)) == 0 {
                    continue;
                }
                let amt = aura
                    .represented_effect_amounts
                    .iter()
                    .find(|r| r.effect_index == eff_idx)
                    .map_or(aura.represented_amount, |r| r.amount);
                let out = wow_world_spell::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
                    core,
                    Some(script_store),
                    wow_world_spell::spell_scripts::AuraHookKindLikeCpp::OnEffectRemove,
                    aura.spell_id,
                    eff_idx,
                    aura.caster_guid,
                    owner_guid,
                    amt,
                    aura.stack_count,
                    0,
                    None,
                );
                wow_world_spell::spell_scripts::queue_deferred_script_actions_like_cpp(
                    owner_guid,
                    out.actions,
                );
            }
        }
        let removed = super::initial::remove_initial_phase_like_cpp(
            self.spell,
            &mut self.player,
            self.spell_store.map(|store| store.as_ref()),
            slot,
        )?;
        if let Some(mask) = no_reagent_mask {
            self.player
                .set_no_reagent_cost_mask_like_cpp(mask)
                .ok_or("Missing Player owner for NoReagentCostMask")?;
        }
        let selected_update = matches!(removed.aura.spell_id, 8_326 | 20_584) || selected_sickness;
        if selected_update {
            // C++ AuraApplication::_Remove publishes AuraUpdate before
            // Unit::_UnapplyAura applies its effect-removal handlers. The
            // race catalog selected the sickness spell before removal.
            self.publish_aura_removal_like_cpp(&removed, selected_update);
        }
        super::threat::remove_threat_phase_like_cpp(&mut self.player, &removed, self.consumer_test);
        self.sync_secondary_combat_auras_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.caster_guid,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
            false,
            true,
        );
        self.remove_ghost_wisp_effects(&removed, prepared_ghost_wisp)?;
        self.remove_vehicle_and_charm_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.caster_guid,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
        );
        self.sync_water_breathing_mirror_timers_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
        );
        self.remove_mount_control_phase_like_cpp(&removed);
        self.remove_movement_speed_phase_like_cpp(&removed);
        if !selected_update {
            self.publish_aura_removal_like_cpp(&removed, false);
        }
        // C++ `Aura::_UnapplyForTarget` (`SpellAuras.cpp:592-594`): release any
        // `IsCooldownStartedOnEvent()` cooldown from `on_hold`, send `SMSG_COOLDOWN_EVENT`,
        // and start the real recovery countdown.
        self.unapply_event_start_cooldown_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.caster_guid,
            removed.aura.difficulty_id,
        );
        let spell_store = self.spell_store.map(AsRef::as_ref);
        let difficulties = self.difficulty_store;
        let class_options = self.spell_class_options_store;
        let _ = self.player.mutate_owned_player_unit_like_cpp(|unit| {
            wow_world_spell::on_player_aura_removed_diminishing_like_cpp(
                &mut unit.subsystems_mut().auras,
                removed.aura.spell_id,
                removed.aura.difficulty_id,
                spell_store,
                difficulties,
                class_options,
            );
            wow_world_spell::sync_unit_cc_flags_and_states_from_auras_like_cpp(
                unit,
                spell_store,
                difficulties,
                removed.aura.difficulty_id,
            );
            wow_world_entities::on_unit_redirect_aura_removed_like_cpp(
                unit,
                removed.aura.spell_id,
            );
        });
        // C++ `Aura::Remove` for unit-owned area auras: strip applied targets on cancel/expire.
        let _ = self
            .player
            .strip_owned_unit_area_aura_targets_on_removal_like_cpp(
                removed.aura.spell_id,
                removed.aura.caster_guid,
            );
        // C++ `AuraEffect::HandlePlayScene` removal (`SpellAuraEffects.cpp:6121-6122`):
        // emit `SMSG_CANCEL_SCENE` after `SMSG_AURA_UPDATE`.
        self.remove_play_scene_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
        );
        self.sync_category_cooldown_mod_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
            &removed.aura.represented_effect_amounts,
            false,
        );
        self.sync_force_reaction_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
            &removed.aura.represented_effect_amounts,
            false,
        );
        self.sync_force_weather_phase_like_cpp(
            removed.aura.spell_id,
            removed.aura.difficulty_id,
            removed.aura.effect_mask,
            false,
        );
        self.sync_vital_trigger_watches_phase_like_cpp();
        {
            let core = self.mount.core_like_cpp();
            let owner_guid = core.player_guid().unwrap_or(wow_core::ObjectGuid::EMPTY);
            if let Some(script_store) = self.spell_script_names_store
                && u32::try_from(removed.aura.spell_id).is_ok_and(|sid| {
                    wow_world_spell::spell_scripts::has_aura_hook_like_cpp(
                        Some(script_store),
                        sid,
                        wow_world_spell::spell_scripts::AuraHookKindLikeCpp::AfterEffectRemove,
                    )
                })
            {
                for eff_idx in 0u8..32 {
                    if (removed.aura.effect_mask & (1u32 << eff_idx)) == 0 {
                        continue;
                    }
                    let amt = removed
                        .aura
                        .represented_effect_amounts
                        .iter()
                        .find(|r| r.effect_index == eff_idx)
                        .map_or(removed.aura.represented_amount, |r| r.amount);
                    let out =
                        wow_world_spell::spell_scripts::run_session_aura_lifecycle_hook_like_cpp(
                            core,
                            Some(script_store),
                            wow_world_spell::spell_scripts::AuraHookKindLikeCpp::AfterEffectRemove,
                            removed.aura.spell_id,
                            eff_idx,
                            removed.aura.caster_guid,
                            owner_guid,
                            amt,
                            removed.aura.stack_count,
                            0,
                            None,
                        );
                    wow_world_spell::spell_scripts::queue_deferred_script_actions_like_cpp(
                        owner_guid,
                        out.actions,
                    );
                }
            }
            if let Ok(sid) = u32::try_from(removed.aura.spell_id) {
                wow_world_spell::spell_scripts::cleanup_aura_state_like_cpp(
                    owner_guid,
                    sid,
                    removed.aura.caster_guid,
                );
            }
        }
        if removed.aura.spell_id == wow_world_core::session::SPELL_PVP_RULES_ENABLED_LIKE_CPP {
            let _ = self.item_scaling_phase_like_cpp();
        }
        self.update_character_stats_phase(&removed, self.spell_store.map(|store| store.as_ref()))?;
        self.sync_attack_speed_phase_like_cpp(self.spell_store.map(|store| store.as_ref()));
        if let Some(mutation) = self.shapeshift_ownership_phase_like_cpp(removed.aura.spell_id) {
            self.sync_shapeshift_form_like_cpp(mutation, removed.aura.spell_id);
        }
        self.display_power_phase_like_cpp(removed.aura.spell_id);
        Ok(())
    }
}
