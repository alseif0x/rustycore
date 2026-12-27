// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.148 live runtime consumers for:
//! - `SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE` (`495`, `AuraEffect::HandleTriggerSpellOnExpire`,
//!   `SpellAuraEffects.cpp:5208-5224`)
//! - `SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT` (`468`, `AuraEffect::HandleTriggerSpellOnHealthPercent`,
//!   `SpellAuraEffects.cpp:4129-4150` & `Unit::TriggerOnHealthChangeAuras`, `Unit.cpp:8182-8208`)
//! - `SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT` (`328`, `AuraEffect::HandleTriggerSpellOnPowerPercent`,
//!   `SpellAuraEffects.cpp:5152-5178` & `Unit::TriggerOnPowerChangeAuras`, `Unit.cpp:9350-9390`)
//! - `SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT` (`396`, `AuraEffect::HandleTriggerSpellOnPowerAmount`,
//!   `SpellAuraEffects.cpp:5180-5206` & `Unit::TriggerOnPowerChangeAuras`, `Unit.cpp:9350-9390`)

use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellStore};
use wow_entities::{
    AuraApplicationLikeCpp, PendingAuraTriggerSpellLikeCpp, SpellCastMetadata,
    TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;

const MAX_AURA_TRIGGER_DRAIN_PASSES: usize = 5;

/// C++ `AuraTriggerOnHealthChangeDirection` (`SpellAuraDefines.h:87-91`).
pub const AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP: i32 = 0;
pub const AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP: i32 = 1;

/// C++ `AuraTriggerOnPowerChangeDirection` (`SpellAuraDefines.h:81-85`).
pub const AURA_TRIGGER_POWER_GAIN_LIKE_CPP: i32 = 0;
pub const AURA_TRIGGER_POWER_LOSS_LIKE_CPP: i32 = 1;

/// C++ `Unit::CountPctFromMaxHealth(pct)` (`Unit.h:766`, `CalculatePct`).
#[inline]
#[must_use]
pub fn count_pct_from_max_health_like_cpp(max_health: u64, pct: i32) -> u64 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    ((max_health as f64) * (pct as f64) / 100.0) as u64
}

/// C++ `GetPctOf(value, max)` (`Util.h`: `max ? (value * 100.0f) / max : 0.0f`).
#[inline]
#[must_use]
pub fn power_pct_of_like_cpp(value: i32, max: i32) -> f32 {
    if max <= 0 {
        0.0
    } else {
        (value as f32) * 100.0 / (max as f32)
    }
}

/// C++ `AuraEffect::HandleTriggerSpellOnHealthPercent` (`SpellAuraEffects.cpp:4129-4150`)
/// evaluated on initial `AURA_EFFECT_HANDLE_REAL` apply.
#[must_use]
pub fn should_trigger_on_health_apply_like_cpp(
    cur_health: u64,
    max_health: u64,
    direction_misc_a: i32,
    threshold_pct: i32,
) -> bool {
    let threshold = count_pct_from_max_health_like_cpp(max_health, threshold_pct);
    match direction_misc_a {
        // C++ `HealthAbovePct(pct)`: `GetHealth() > CountPctFromMaxHealth(pct)`.
        AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP => cur_health > threshold,
        // C++ `HealthBelowPct(pct)`: `GetHealth() < CountPctFromMaxHealth(pct)`.
        AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP => cur_health < threshold,
        _ => true,
    }
}

/// C++ `Unit::TriggerOnHealthChangeAuras` (`Unit.cpp:8182-8208`).
#[must_use]
pub fn should_trigger_on_health_change_like_cpp(
    old_health: u64,
    new_health: u64,
    max_health: u64,
    direction_misc_a: i32,
    threshold_pct: i32,
) -> bool {
    let threshold = count_pct_from_max_health_like_cpp(max_health, threshold_pct);
    match direction_misc_a {
        AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP => new_health >= threshold && old_health <= threshold,
        AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP => new_health <= threshold && old_health >= threshold,
        _ => true,
    }
}

/// C++ `AuraEffect::HandleTriggerSpellOnPowerPercent` (`SpellAuraEffects.cpp:5152-5178`)
/// and `HandleTriggerSpellOnPowerAmount` (`5180-5206`) on initial apply.
#[must_use]
pub fn should_trigger_on_power_apply_like_cpp(
    is_pct: bool,
    cur_power: i32,
    max_power: i32,
    direction_misc_b: i32,
    threshold: i32,
) -> bool {
    let current = if is_pct {
        power_pct_of_like_cpp(cur_power, max_power)
    } else {
        cur_power as f32
    };
    let threshold_f = threshold as f32;
    match direction_misc_b {
        AURA_TRIGGER_POWER_GAIN_LIKE_CPP => current >= threshold_f,
        AURA_TRIGGER_POWER_LOSS_LIKE_CPP => current <= threshold_f,
        _ => true,
    }
}

/// C++ `Unit::TriggerOnPowerChangeAuras` (`Unit.cpp:9350-9390`).
#[must_use]
pub fn should_trigger_on_power_change_like_cpp(
    is_pct: bool,
    old_val: i32,
    new_val: i32,
    max_power: i32,
    direction_misc_b: i32,
    threshold: i32,
) -> bool {
    let (old_check, new_check) = if is_pct {
        (
            power_pct_of_like_cpp(old_val, max_power),
            power_pct_of_like_cpp(new_val, max_power),
        )
    } else {
        (old_val as f32, new_val as f32)
    };
    let threshold_f = threshold as f32;
    match direction_misc_b {
        AURA_TRIGGER_POWER_GAIN_LIKE_CPP => old_check < threshold_f && new_check >= threshold_f,
        AURA_TRIGGER_POWER_LOSS_LIKE_CPP => old_check > threshold_f && new_check <= threshold_f,
        _ => true,
    }
}

fn resolve_effects<'a>(
    spell_store: &'a SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    difficulty_store: Option<&DifficultyStore>,
) -> Option<&'a [wow_data::spell::SpellEffectInfo]> {
    spell_store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        .filter(|e| !e.is_empty())
        .or_else(|| {
            spell_store
                .get(spell_id)
                .map(|info| info.effects.as_slice())
        })
}

fn effect_amount_for_app(
    app: &AuraApplicationLikeCpp,
    eff: &wow_data::spell::SpellEffectInfo,
) -> i32 {
    let stacks = i32::from(app.stack_count.max(1));
    app.represented_effect_amounts
        .iter()
        .find(|r| u32::from(r.effect_index) == eff.effect_index)
        .map_or(eff.effect_base_points.saturating_mul(stacks), |r| r.amount)
}

/// Collect `SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE (495)` casts for an aura that is
/// being removed by natural expiry (`AURA_REMOVE_BY_EXPIRE`, `SpellAuraEffects.cpp:5208-5224`).
#[must_use]
pub fn collect_expire_triggered_spells_like_cpp(
    aura: &AuraApplicationLikeCpp,
    target_guid: ObjectGuid,
    spell_store: &SpellStore,
    difficulty_store: Option<&DifficultyStore>,
) -> Vec<PendingAuraTriggerSpellLikeCpp> {
    let Some(effects) = resolve_effects(
        spell_store,
        aura.spell_id,
        aura.difficulty_id,
        difficulty_store,
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for eff in effects {
        if eff.effect_aura != aura_types::SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE {
            continue;
        }
        if !1u32
            .checked_shl(eff.effect_index)
            .is_some_and(|bit| aura.effect_mask & bit != 0)
        {
            continue;
        }
        let trigger_spell_id = eff.effect_trigger_spell;
        if trigger_spell_id <= 0 {
            continue;
        }
        // C++ `SpellAuraEffects.cpp:5215-5221`:
        // MiscValue == 0 -> aura target; MiscValue > 0 -> aura caster.
        let caster_guid = if eff.effect_misc_value_1 as u32 > 0 {
            aura.caster_guid
        } else {
            target_guid
        };
        if caster_guid.is_empty() {
            continue;
        }
        out.push(PendingAuraTriggerSpellLikeCpp {
            aura_spell_id: aura.spell_id,
            trigger_spell_id,
            caster_guid,
            target_guid,
        });
    }
    out
}

/// Drain queued `495` expire triggers, `468`/`328`/`396` initial apply triggers, and
/// recorded `Unit::SetHealth` / `Unit::SetPower` threshold crossings on the logged-in
/// player, executing every triggered spell strictly outside `MapManager` and entity locks.
pub async fn drain_and_execute_aura_trigger_spells_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) -> Vec<i32> {
    let Some(player_guid) = host.player_guid() else {
        return Vec::new();
    };
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return Vec::new();
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let mut executed = Vec::new();
    for _pass in 0..MAX_AURA_TRIGGER_DRAIN_PASSES {
        let work = host.core().mutate_canonical_player_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            if !auras.has_pending_aura_trigger_work_like_cpp() {
                return None;
            }
            let (direct, hp_transitions, power_transitions) =
                auras.take_pending_aura_trigger_work_like_cpp();
            let active_auras: Vec<AuraApplicationLikeCpp> = auras
                .runtime_applications_like_cpp()
                .values()
                .cloned()
                .collect();
            let unit = player.unit();
            let max_health = unit.data().max_health;
            let max_powers: Vec<(PowerType, i32)> = [
                PowerType::Mana,
                PowerType::Rage,
                PowerType::Focus,
                PowerType::Energy,
                PowerType::RunicPower,
            ]
            .into_iter()
            .map(|p| (p, unit.get_max_power(p)))
            .collect();
            Some((
                direct,
                hp_transitions,
                power_transitions,
                active_auras,
                max_health,
                max_powers,
            ))
        });

        let Some(Some((
            mut to_cast,
            hp_transitions,
            power_transitions,
            active_auras,
            max_health,
            max_powers,
        ))) = work
        else {
            break;
        };

        for (old_hp, new_hp) in hp_transitions {
            for app in &active_auras {
                let Some(effects) = resolve_effects(
                    &spell_store,
                    app.spell_id,
                    app.difficulty_id,
                    difficulty_store.as_deref(),
                ) else {
                    continue;
                };
                for eff in effects {
                    if eff.effect_aura != aura_types::SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT {
                        continue;
                    }
                    if !1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| app.effect_mask & bit != 0)
                    {
                        continue;
                    }
                    if eff.effect_trigger_spell <= 0 {
                        continue;
                    }
                    let threshold_pct = effect_amount_for_app(app, eff);
                    if should_trigger_on_health_change_like_cpp(
                        old_hp,
                        new_hp,
                        max_health,
                        eff.effect_misc_value_1,
                        threshold_pct,
                    ) {
                        to_cast.push(PendingAuraTriggerSpellLikeCpp {
                            aura_spell_id: app.spell_id,
                            trigger_spell_id: eff.effect_trigger_spell,
                            caster_guid: player_guid,
                            target_guid: player_guid,
                        });
                    }
                }
            }
        }

        for (power, old_val, new_val) in power_transitions {
            let max_power = max_powers
                .iter()
                .find_map(|&(p, max)| (p == power).then_some(max))
                .unwrap_or(0);
            let power_i32 = i32::from(power as i8);
            for app in &active_auras {
                let Some(effects) = resolve_effects(
                    &spell_store,
                    app.spell_id,
                    app.difficulty_id,
                    difficulty_store.as_deref(),
                ) else {
                    continue;
                };
                for eff in effects {
                    let is_pct = match eff.effect_aura {
                        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT => true,
                        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT => false,
                        _ => continue,
                    };
                    if !1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| app.effect_mask & bit != 0)
                    {
                        continue;
                    }
                    if eff.effect_misc_value_1 != power_i32 || eff.effect_trigger_spell <= 0 {
                        continue;
                    }
                    let threshold = effect_amount_for_app(app, eff);
                    if should_trigger_on_power_change_like_cpp(
                        is_pct,
                        old_val,
                        new_val,
                        max_power,
                        eff.effect_misc_value_2,
                        threshold,
                    ) {
                        to_cast.push(PendingAuraTriggerSpellLikeCpp {
                            aura_spell_id: app.spell_id,
                            trigger_spell_id: eff.effect_trigger_spell,
                            caster_guid: player_guid,
                            target_guid: player_guid,
                        });
                    }
                }
            }
        }

        if to_cast.is_empty() {
            break;
        }

        // Execute strictly outside all MapManager / Player locks.
        for item in to_cast {
            if spell_store.get(item.trigger_spell_id).is_none() {
                continue;
            }
            let mut metadata = SpellCastMetadata::default();
            metadata.caster_guid_override = Some(item.caster_guid);
            metadata.trigger_cast_flags_like_cpp = TRIGGERED_FULL_MASK_LIKE_CPP;
            metadata.triggering_aura_spell_id_like_cpp = Some(item.aura_spell_id);
            let cast_res = Box::pin(
                crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    item.trigger_spell_id,
                    item.target_guid,
                    ObjectGuid::EMPTY,
                    SpellCastVisual::default(),
                    SpellTargetData::default(),
                    metadata,
                ),
            )
            .await;
            if cast_res.is_ok() {
                executed.push(item.trigger_spell_id);
            }
        }
    }

    executed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_apply_and_crossing_match_cpp_semantics() {
        // Max HP = 1000, threshold 35% => 350.
        assert!(should_trigger_on_health_apply_like_cpp(
            349,
            1000,
            AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
            35
        ));
        assert!(!should_trigger_on_health_apply_like_cpp(
            350,
            1000,
            AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
            35
        ));
        assert!(should_trigger_on_health_apply_like_cpp(
            351,
            1000,
            AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP,
            35
        ));
        // Crossing downward 500 -> 300 triggers Below 35%; staying below (300 -> 200) does not.
        assert!(should_trigger_on_health_change_like_cpp(
            500,
            300,
            1000,
            AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
            35
        ));
        assert!(!should_trigger_on_health_change_like_cpp(
            300,
            200,
            1000,
            AURA_TRIGGER_HEALTH_BELOW_LIKE_CPP,
            35
        ));
        // Crossing upward 300 -> 400 triggers Above 35%.
        assert!(should_trigger_on_health_change_like_cpp(
            300,
            400,
            1000,
            AURA_TRIGGER_HEALTH_ABOVE_LIKE_CPP,
            35
        ));
    }

    #[test]
    fn power_pct_and_amount_apply_and_crossing_match_cpp_semantics() {
        // Power pct: max 1000, threshold 50% (500).
        assert!(should_trigger_on_power_apply_like_cpp(
            true,
            500,
            1000,
            AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
            50
        ));
        assert!(!should_trigger_on_power_apply_like_cpp(
            true,
            499,
            1000,
            AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
            50
        ));
        // Gain crossing: 400 -> 600 triggers; 500 -> 600 does NOT (old >= threshold).
        assert!(should_trigger_on_power_change_like_cpp(
            true,
            400,
            600,
            1000,
            AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
            50
        ));
        assert!(!should_trigger_on_power_change_like_cpp(
            true,
            500,
            600,
            1000,
            AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
            50
        ));
        // Power amount: threshold 200 Rage (20 displayed rage).
        assert!(should_trigger_on_power_change_like_cpp(
            false,
            150,
            210,
            1000,
            AURA_TRIGGER_POWER_GAIN_LIKE_CPP,
            200
        ));
        assert!(should_trigger_on_power_change_like_cpp(
            false,
            250,
            180,
            1000,
            AURA_TRIGGER_POWER_LOSS_LIKE_CPP,
            200
        ));
        assert!(!should_trigger_on_power_change_like_cpp(
            false,
            180,
            150,
            1000,
            AURA_TRIGGER_POWER_LOSS_LIKE_CPP,
            200
        ));
    }
}
