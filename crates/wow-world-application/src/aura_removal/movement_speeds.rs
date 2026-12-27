// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::{AuraRemovalCxLikeCpp, RemovedAuraLikeCpp};
use wow_data::spell::aura_types;
use wow_entities::RepresentedAuraEffectLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn remove_movement_speed_phase_like_cpp(&mut self, removed: &RemovedAuraLikeCpp) {
        let aura = &removed.aura;
        let mut recompute_run = matches!(
            aura.represented_effect,
            Some(
                RepresentedAuraEffectLikeCpp::MountedSpeed
                    | RepresentedAuraEffectLikeCpp::Speed
                    | RepresentedAuraEffectLikeCpp::SpeedAlways
                    | RepresentedAuraEffectLikeCpp::SpeedNotStack
                    | RepresentedAuraEffectLikeCpp::UseNormalMovementSpeed
                    | RepresentedAuraEffectLikeCpp::DecreaseSpeed
                    | RepresentedAuraEffectLikeCpp::MinimumSpeed
                    | RepresentedAuraEffectLikeCpp::MinimumSpeedRate
                    | RepresentedAuraEffectLikeCpp::MountedSpeedAlways
                    | RepresentedAuraEffectLikeCpp::MountedSpeedNotStack
            )
        );
        let mut recompute_flight = matches!(
            aura.represented_effect,
            Some(
                RepresentedAuraEffectLikeCpp::MountedFlightSpeed
                    | RepresentedAuraEffectLikeCpp::Fly
                    | RepresentedAuraEffectLikeCpp::FlightSpeed
                    | RepresentedAuraEffectLikeCpp::VehicleFlightSpeed
                    | RepresentedAuraEffectLikeCpp::MountedFlightSpeedAlways
                    | RepresentedAuraEffectLikeCpp::FlightSpeedNotStack
            )
        );
        let mut clear_flight_flags = matches!(
            aura.represented_effect,
            Some(
                RepresentedAuraEffectLikeCpp::MountedFlightSpeed
                    | RepresentedAuraEffectLikeCpp::Fly
            )
        );
        let mut recompute_swim = matches!(
            aura.represented_effect,
            Some(
                RepresentedAuraEffectLikeCpp::SwimSpeed
                    | RepresentedAuraEffectLikeCpp::DecreaseSpeed
                    | RepresentedAuraEffectLikeCpp::UseNormalMovementSpeed
            )
        );
        let mut recompute_backward =
            aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::DecreaseSpeed);

        // Also inspect DB2 `effect_mask` rows so mixed explicit+generic multi-effect
        // auras recompute every speed/flight domain on removal.
        if let Some(spell_store) = self.spell_store.map(|s| s.as_ref()) {
            let effects = spell_store
                .effects_for_difficulty_like_cpp(
                    aura.spell_id,
                    aura.difficulty_id,
                    self.difficulty_store,
                )
                .filter(|e| !e.is_empty())
                .or_else(|| {
                    spell_store
                        .get(aura.spell_id)
                        .map(|info| info.effects.as_slice())
                });
            if let Some(effects) = effects {
                for eff in effects {
                    if !1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| aura.effect_mask & bit != 0)
                    {
                        continue;
                    }
                    match eff.effect_aura {
                        aura_types::SPELL_AURA_MOD_INCREASE_SPEED
                        | aura_types::SPELL_AURA_MOD_SPEED_ALWAYS
                        | aura_types::SPELL_AURA_MOD_SPEED_NOT_STACK
                        | aura_types::SPELL_AURA_MOD_MINIMUM_SPEED
                        | aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE
                        | aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED
                        | aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS
                        | aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK => {
                            recompute_run = true;
                        }
                        aura_types::SPELL_AURA_MOD_DECREASE_SPEED => {
                            recompute_run = true;
                            recompute_swim = true;
                            recompute_flight = true;
                            recompute_backward = true;
                        }
                        aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED => {
                            recompute_run = true;
                            recompute_swim = true;
                            recompute_flight = true;
                        }
                        aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED => {
                            recompute_swim = true;
                        }
                        aura_types::SPELL_AURA_FLY
                        | aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED => {
                            clear_flight_flags = true;
                            recompute_flight = true;
                        }
                        aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED
                        | aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED
                        | aura_types::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS
                        | aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK => {
                            recompute_flight = true;
                        }
                        _ => {}
                    }
                }
            }
        }

        if recompute_run {
            self.mount
                .recompute_represented_run_speed_rate_like_cpp(&self.player);
        }
        if clear_flight_flags {
            self.mount
                .update_flight_flags_for_aura_like_cpp(&self.player, false);
        }
        if recompute_flight {
            self.mount
                .recompute_represented_flight_speed_rate_like_cpp(&self.player);
        }
        if recompute_swim {
            self.mount
                .recompute_represented_swim_speed_rate_like_cpp(&self.player);
        }
        if recompute_backward {
            self.mount
                .recompute_represented_backward_speed_rates_like_cpp(&self.player);
        }
    }
}
