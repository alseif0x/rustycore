// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player aura removal side-effects for `SPELL_AURA_CONTROL_VEHICLE` (236) and
//! charm/possess auras (`MOD_POSSESS = 2`, `MOD_CHARM = 6`, `AOE_CHARM = 177`,
//! `MOD_POSSESS_PET = 378`) (`SpellAuraEffects.cpp:3010-3154`).

use wow_core::ObjectGuid;
use wow_data::spell::aura_types;

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn remove_vehicle_and_charm_phase_like_cpp(
        &self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        difficulty_id: u8,
        effect_mask: u32,
    ) {
        let Some(spell_store) = self.spell_store.map(|s| s.as_ref()) else {
            return;
        };
        let Some(effects) =
            spell_store.effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
        else {
            return;
        };
        let core = self.player.session_core_like_cpp();
        let Some(player_guid) = core.player_guid() else {
            return;
        };

        let mut has_bind_sight = false;
        let mut has_charm = false;
        let mut has_possess_pet = false;
        let mut has_control_vehicle = false;
        for eff in effects {
            let Some(bit) = 1_u32.checked_shl(eff.effect_index) else {
                continue;
            };
            if effect_mask & bit == 0 {
                continue;
            }
            match eff.effect_aura {
                aura_types::SPELL_AURA_BIND_SIGHT => has_bind_sight = true,
                aura_types::SPELL_AURA_MOD_POSSESS
                | aura_types::SPELL_AURA_MOD_CHARM
                | aura_types::SPELL_AURA_AOE_CHARM => has_charm = true,
                aura_types::SPELL_AURA_MOD_POSSESS_PET => has_possess_pet = true,
                aura_types::SPELL_AURA_CONTROL_VEHICLE => has_control_vehicle = true,
                _ => {}
            }
        }

        if has_bind_sight && caster_guid.is_player() {
            let _ = wow_world_entities::remove_bind_sight_viewpoint_from_core_like_cpp(
                core,
                caster_guid,
                player_guid,
            );
        }
        if has_charm {
            let _ = wow_world_entities::remove_charm_or_possess_aura_from_core_like_cpp(
                core,
                player_guid,
                Some(caster_guid),
            );
        }
        if has_possess_pet {
            let pet_guid = core
                .with_owned_player_like_cpp(|p| {
                    let ctrl = &p.unit().subsystems().control;
                    ctrl.charmed_guid
                        .filter(|g| g.is_pet())
                        .unwrap_or_else(|| ctrl.pet_guid())
                })
                .unwrap_or(ObjectGuid::EMPTY);
            if !pet_guid.is_empty() {
                let _ = wow_world_entities::remove_charm_or_possess_aura_from_core_like_cpp(
                    core,
                    pet_guid,
                    Some(player_guid),
                );
            }
        }
        if has_control_vehicle {
            let _ = wow_world_entities::exit_vehicle_from_core_like_cpp(
                core,
                player_guid,
                false,
                None,
            );
        }
    }

    /// C++ `AuraEffect::HandleWaterBreathing` / `HandleModWaterBreathing` /
    /// `HandleForceBreathBar` (`SpellAuraEffects.cpp`): desync mirror timers so the
    /// next `HandleDrowning` tick reflects breathing aura changes (`82`/`155`/`164`).
    pub(super) fn sync_water_breathing_mirror_timers_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
    ) {
        let Some(spell_store) = self.spell_store.map(|s| s.as_ref()) else {
            return;
        };
        let Some(effects) =
            spell_store.effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
        else {
            return;
        };
        let affects_breath = effects.iter().any(|eff| {
            1_u32
                .checked_shl(eff.effect_index)
                .is_some_and(|bit| effect_mask & bit != 0)
                && matches!(
                    eff.effect_aura,
                    aura_types::SPELL_AURA_WATER_BREATHING
                        | aura_types::SPELL_AURA_MOD_WATER_BREATHING
                        | aura_types::SPELL_AURA_FORCE_BREATH_BAR
                )
        });
        if !affects_breath {
            return;
        }
        let core = self.player.session_core_like_cpp();
        let has_force_bar = core
            .with_owned_player_like_cpp(|player| {
                player
                    .unit()
                    .subsystems()
                    .auras
                    .applied_aura_types
                    .get(&aura_types::SPELL_AURA_FORCE_BREATH_BAR)
                    .is_some_and(|v| !v.is_empty())
            })
            .unwrap_or(false);
        wow_world_entities::sync_player_mirror_timers_on_breathing_aura_change_like_cpp(
            core,
            has_force_bar,
        );
    }
}
