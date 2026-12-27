// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Syncs canonical `AuraSubsystem` health/power trigger watch flags (`468`, `328`, `396`)
//! and queues initial `AURA_EFFECT_HANDLE_REAL` apply triggers matching:
//! - `AuraEffect::HandleTriggerSpellOnHealthPercent` (`SpellAuraEffects.cpp:4129-4150`)
//! - `AuraEffect::HandleTriggerSpellOnPowerPercent` (`SpellAuraEffects.cpp:5152-5178`)
//! - `AuraEffect::HandleTriggerSpellOnPowerAmount` (`SpellAuraEffects.cpp:5180-5206`)

use wow_data::spell::aura_types::{
    SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT, SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT,
    SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT,
};
use wow_entities::{PendingAuraTriggerSpellLikeCpp, RepresentedAuraEffectAmountLikeCpp};

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    fn compute_vital_trigger_watches_like_cpp(&self) -> (bool, bool) {
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return (false, false);
        };
        let Some(auras) = self.player.aura_subsystem_snapshot_like_cpp() else {
            return (false, false);
        };
        let mut watch_health = false;
        let mut watch_power = false;
        for app in auras.runtime_applications_like_cpp().values() {
            let Some(effects) = spell_store
                .effects_for_difficulty_like_cpp(
                    app.spell_id,
                    app.difficulty_id,
                    self.difficulty_store,
                )
                .filter(|e| !e.is_empty())
                .or_else(|| {
                    spell_store
                        .get(app.spell_id)
                        .map(|info| info.effects.as_slice())
                })
            else {
                continue;
            };
            for eff in effects {
                if !1u32
                    .checked_shl(eff.effect_index)
                    .is_some_and(|bit| app.effect_mask & bit != 0)
                {
                    continue;
                }
                match eff.effect_aura {
                    SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT => watch_health = true,
                    SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT
                    | SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT => watch_power = true,
                    _ => {}
                }
            }
            if watch_health && watch_power {
                break;
            }
        }
        (watch_health, watch_power)
    }

    pub(super) fn sync_vital_trigger_watches_phase_like_cpp(&self) {
        let (watch_health, watch_power) = self.compute_vital_trigger_watches_like_cpp();
        self.player
            .sync_vital_trigger_watches_and_queue_initial_like_cpp(
                watch_health,
                watch_power,
                Vec::new(),
            );
    }

    pub(super) fn sync_vital_trigger_on_apply_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
        represented_effect_amounts: &[RepresentedAuraEffectAmountLikeCpp],
        is_initial_apply: bool,
    ) {
        let (watch_health, watch_power) = self.compute_vital_trigger_watches_like_cpp();
        let mut initial_triggers = Vec::new();
        if is_initial_apply
            && let Some(spell_store) = self.spell_store.map(|store| store.as_ref())
            && let Some(effects) = spell_store
                .effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
                .filter(|e| !e.is_empty())
                .or_else(|| {
                    spell_store
                        .get(spell_id)
                        .map(|info| info.effects.as_slice())
                })
            && let Some((player_guid, cur_hp, max_hp, powers)) =
                self.player.current_player_vitals_snapshot_like_cpp()
        {
            for eff in effects {
                if !1u32
                    .checked_shl(eff.effect_index)
                    .is_some_and(|bit| effect_mask & bit != 0)
                {
                    continue;
                }
                if eff.effect_trigger_spell <= 0 {
                    continue;
                }
                let amount = represented_effect_amounts
                    .iter()
                    .find(|r| u32::from(r.effect_index) == eff.effect_index)
                    .map_or(eff.effect_base_points, |r| r.amount);
                let should_fire = match eff.effect_aura {
                    SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT => {
                        wow_world_spell::should_trigger_on_health_apply_like_cpp(
                            cur_hp,
                            max_hp,
                            eff.effect_misc_value_1,
                            amount,
                        )
                    }
                    SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT => {
                        let (cur, max) = powers
                            .iter()
                            .find_map(|&(p, cur, max)| {
                                (i32::from(p as i8) == eff.effect_misc_value_1)
                                    .then_some((cur, max))
                            })
                            .unwrap_or((0, 0));
                        wow_world_spell::should_trigger_on_power_apply_like_cpp(
                            true,
                            cur,
                            max,
                            eff.effect_misc_value_2,
                            amount,
                        )
                    }
                    SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT => {
                        let (cur, max) = powers
                            .iter()
                            .find_map(|&(p, cur, max)| {
                                (i32::from(p as i8) == eff.effect_misc_value_1)
                                    .then_some((cur, max))
                            })
                            .unwrap_or((0, 0));
                        wow_world_spell::should_trigger_on_power_apply_like_cpp(
                            false,
                            cur,
                            max,
                            eff.effect_misc_value_2,
                            amount,
                        )
                    }
                    _ => false,
                };
                if should_fire {
                    initial_triggers.push(PendingAuraTriggerSpellLikeCpp {
                        aura_spell_id: spell_id,
                        trigger_spell_id: eff.effect_trigger_spell,
                        caster_guid: player_guid,
                        target_guid: player_guid,
                    });
                }
            }
        }
        self.player
            .sync_vital_trigger_watches_and_queue_initial_like_cpp(
                watch_health,
                watch_power,
                initial_triggers,
            );
    }
}
