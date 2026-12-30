//! Selected aura metadata for causal Player stat application.

use super::AuraRemovalCxLikeCpp;
use wow_data::player::PlayerDamagePctOperation;
use wow_world_core::session::PlayerStatApplicationCause;

/// Instant current-HP and current-mana shift plan for max-HP / max-power auras
/// (`SpellAuraEffects.cpp:3875-4003, 4085-4127`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct AuraVitalShiftPlanLikeCpp {
    pub flat_health_delta: i32,
    pub preserve_health_pct: bool,
    pub shift_mana_by_max_delta: bool,
    pub affects_vitals: bool,
}

pub(super) struct AuraStatApplication {
    pub cause: Option<PlayerStatApplicationCause>,
    pub total_stat_percentage_effects: Vec<(u32, i32, i32, i32)>,
    pub vital_shift: AuraVitalShiftPlanLikeCpp,
}

pub(super) fn select_aura_stat_application(
    spell_store: Option<&wow_data::SpellStore>,
    spell_id: i32,
    effect_mask: u32,
    required: bool,
) -> Result<Option<AuraStatApplication>, &'static str> {
    let Some(spell_store) = spell_store else {
        return if required {
            Err("Missing SpellStore for the race-selected sickness aura")
        } else {
            Ok(None)
        };
    };
    let Some(spell) = spell_store.get(spell_id) else {
        return if required {
            Err("Missing SpellInfo for the race-selected sickness aura")
        } else {
            Ok(None)
        };
    };

    select_aura_stat_application_from_effects(
        spell.effects().iter(),
        spell_store.has_attribute0_like_cpp(
            spell_id,
            wow_data::spell::attributes::SPELL_ATTR0_IS_ABILITY,
        ),
        effect_mask,
        required,
    )
}

pub(super) fn select_selected_aura_stat_application(
    spell_store: Option<&wow_data::SpellStore>,
    spell_id: i32,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    effect_mask: u32,
) -> Result<Option<AuraStatApplication>, &'static str> {
    let Some(spell_store) = spell_store else {
        return Err("Missing SpellStore for the race-selected sickness aura");
    };
    let spell_id_u32 =
        u32::try_from(spell_id).map_err(|_| "Invalid selected aura SpellInfo key")?;
    wow_data::spell::resolve_spell_info_key_difficulty(
        spell_store,
        spell_id_u32,
        difficulty_id,
        difficulty_store,
    )
    .map_err(|_| "Unable to resolve selected aura SpellInfo key")?
    .ok_or("Missing SpellInfo for the race-selected sickness aura")?;

    let effects = wow_data::spell::resolve_spell_effect_rows(
        spell_store,
        spell_id,
        difficulty_id,
        difficulty_store,
    )
    .map_err(|_| "Unable to resolve selected aura effects")?;
    let attributes = wow_data::spell::resolve_spell_attributes(
        spell_store,
        spell_id,
        difficulty_id,
        difficulty_store,
    )
    .map_err(|_| "Unable to resolve selected aura attributes")?;
    let attributes = attributes.ok_or("Selected spell attributes are unavailable")?;
    let is_ability = attributes[0] & wow_data::spell::attributes::SPELL_ATTR0_IS_ABILITY != 0;

    select_aura_stat_application_from_effects(
        effects.into_iter().filter(|effect| {
            effect.effect != wow_data::spell::spell_effect_types::SPELL_EFFECT_NONE
        }),
        is_ability,
        effect_mask,
        true,
    )
}

fn select_aura_stat_application_from_effects<'a>(
    effects: impl IntoIterator<Item = &'a wow_data::SpellEffectInfo>,
    is_ability: bool,
    effect_mask: u32,
    required: bool,
) -> Result<Option<AuraStatApplication>, &'static str> {
    let mut has_stat_aura = false;
    let mut includes_all_stats = false;
    let mut stat_mask = 0_u8;
    let mut damage_pct_operation = None;
    let mut preserves_health_pct = false;
    let mut vital_shift = AuraVitalShiftPlanLikeCpp::default();
    let mut total_stat_percentage_effects = Vec::new();

    for effect in effects {
        let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
            continue;
        };
        if effect_mask & bit == 0 {
            continue;
        }

        let selected_mask = match effect.effect_aura {
            wow_data::spell::aura_types::SPELL_AURA_MOD_STAT => match effect.effect_misc_value_1 {
                -1 => {
                    has_stat_aura = true;
                    Some(0)
                }
                0..=4 => {
                    has_stat_aura = true;
                    Some(1_u8 << effect.effect_misc_value_1)
                }
                _ if required => {
                    return Err("Selected flat-stat aura has invalid stat index");
                }
                _ => None,
            },
            wow_data::spell::aura_types::SPELL_AURA_MOD_PERCENT_STAT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_STAT_BONUS_PCT => {
                match effect.effect_misc_value_1 {
                    -1 => {
                        has_stat_aura = true;
                        Some(0)
                    }
                    0..=4 => {
                        has_stat_aura = true;
                        Some(1_u8 << effect.effect_misc_value_1)
                    }
                    _ if required => {
                        return Err("Selected percent-stat aura has invalid stat index");
                    }
                    _ => None,
                }
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE => {
                // C++ loops only over the five Stat values and tests the raw
                // signed miscB against each bit (`SpellAuraEffects.cpp:3673`).
                // Zero is the special all-stats value; nonzero values with no
                // low-five bits simply select no stat effects.
                let raw_mask = effect.effect_misc_value_2 as u32;
                let mask = (raw_mask & 0b1_1111) as u8;
                if raw_mask == 0 || mask != 0 {
                    has_stat_aura = true;
                    total_stat_percentage_effects.push((
                        effect.effect_index,
                        effect.calc_value_no_caster_like_cpp(),
                        effect.effect_misc_value_1,
                        effect.effect_misc_value_2,
                    ));
                    if is_ability && (raw_mask == 0 || mask & (1 << 2) != 0) {
                        preserves_health_pct = true;
                    }
                    Some(if raw_mask == 0 { 0 } else { mask })
                } else {
                    None
                }
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE => {
                damage_pct_operation = Some(PlayerDamagePctOperation::AllAttacks);
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT => {
                if damage_pct_operation.is_none() {
                    damage_pct_operation = Some(PlayerDamagePctOperation::Offhand);
                }
                None
            }
            // C++ `AuraEffect::HandleAuraModPowerRegen` / `ModPowerRegenPercent` /
            // `ModManaRegenInterrupt` / `ModManaRegenFromStat` / `ModManaRegenPct`
            // call `Player::UpdateManaRegen()` (`SpellAuraEffects.cpp`). Refreshing
            // derived stats via `PreserveOffhand` updates `mana_regen` / `mana_regen_combat`
            // without altering max HP or max mana.
            wow_data::spell::aura_types::SPELL_AURA_MOD_POWER_REGEN
            | wow_data::spell::aura_types::SPELL_AURA_MOD_POWER_REGEN_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MANA_REGEN_FROM_STAT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MANA_REGEN_PCT => {
                if damage_pct_operation.is_none() {
                    damage_pct_operation = Some(PlayerDamagePctOperation::PreserveOffhand);
                }
                None
            }
            // C++ `SpellAuraEffects.cpp` stat-conversion, AP/SP/healing, armor/resistance,
            // defensive/crit percentages, expertise, ratings, versatility, and target-resistance
            // handlers (`UpdateSpellDamageAndHealingBonus`, `UpdateAttackPowerAndDamage`,
            // `UpdateArmor`, `UpdateResistances`, `UpdateParryPercentage`, `UpdateDodgePercentage`,
            // `UpdateBlockPercentage`, `UpdateShieldBlockValue`, `UpdateAllCritPercentages`,
            // `UpdateSpellCritChance`, `UpdateExpertise`, `UpdateAllRatings`):
            // refresh derived `PlayerEffectiveCombatStatsLikeCpp` and publish updated
            // `ActivePlayerData` stats without mutating max HP or max mana.
            wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_ARMOR_PCT_FROM_STAT
            | wow_data::spell::aura_types::SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT
            | wow_data::spell::aura_types::SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_ATTACK_POWER
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER
            | wow_data::spell::aura_types::SPELL_AURA_MOD_ATTACK_POWER_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING_DONE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING_DONE_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_PARRY_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_DODGE_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BLOCK_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_WEAPON_CRIT_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_CRIT_CHANCE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_CRIT_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RESISTANCE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BASE_RESISTANCE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BASE_RESISTANCE_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RESISTANCE_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BONUS_ARMOR
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BONUS_ARMOR_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_EXPERTISE
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RATING
            | wow_data::spell::aura_types::SPELL_AURA_MOD_COMBAT_RATING_FROM_COMBAT_RATING
            | wow_data::spell::aura_types::SPELL_AURA_MOD_RATING_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_VERSATILITY
            | wow_data::spell::aura_types::SPELL_AURA_MOD_TARGET_RESISTANCE => {
                if damage_pct_operation.is_none() {
                    damage_pct_operation = Some(PlayerDamagePctOperation::PreserveOffhand);
                }
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_HEALTH
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MAX_HEALTH
            | wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_2 => {
                vital_shift.flat_health_delta = vital_shift
                    .flat_health_delta
                    .saturating_add(effect.calc_value_no_caster_like_cpp());
                vital_shift.affects_vitals = true;
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2 => {
                vital_shift.preserve_health_pct = true;
                vital_shift.affects_vitals = true;
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_BASE_HEALTH_PCT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_BASE_MANA_PCT => {
                vital_shift.affects_vitals = true;
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_ENERGY
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MAX_POWER => {
                if effect.effect_misc_value_1 == wow_constants::PowerType::Mana as i32 {
                    vital_shift.affects_vitals = true;
                }
                None
            }
            wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT
            | wow_data::spell::aura_types::SPELL_AURA_MOD_MAX_POWER_PCT => {
                if effect.effect_misc_value_1 == wow_constants::PowerType::Mana as i32 {
                    vital_shift.shift_mana_by_max_delta = true;
                    vital_shift.affects_vitals = true;
                }
                None
            }
            _ => None,
        };

        if let Some(mask) = selected_mask {
            if mask == 0 {
                includes_all_stats = true;
            } else {
                stat_mask |= mask;
            }
        }
    }

    let cause = if has_stat_aura {
        Some(PlayerStatApplicationCause::StatAura {
            stat_mask: if includes_all_stats { 0 } else { stat_mask },
            preserve_health_pct: preserves_health_pct || vital_shift.preserve_health_pct,
            damage_pct_operation: damage_pct_operation
                .unwrap_or(PlayerDamagePctOperation::PreserveOffhand),
        })
    } else if let Some(operation) = damage_pct_operation {
        Some(PlayerStatApplicationCause::DamageModifiers(operation))
    } else {
        None
    };

    if required && cause.is_none() {
        return Err("Race-selected sickness aura has no supported stat effects");
    }

    Ok(Some(AuraStatApplication {
        cause,
        total_stat_percentage_effects,
        vital_shift,
    }))
}

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn preflight_selected_sickness_stats(&mut self) -> Result<(), &'static str> {
        if !self.player.is_logged_in_like_cpp() {
            return Ok(());
        }
        let player = self.stats.reborrow_like_cpp(
            &self.player,
            #[cfg(any(test, feature = "test-fixtures"))]
            &*self.shapeshift_form,
        );
        let stats = wow_world_inventory::CharacterStatsApplicationCxLikeCpp::new(
            player,
            &*self.inventory,
            self.player.packet_publication_like_cpp(),
        );
        if stats.can_calculate_current_stats() {
            Ok(())
        } else {
            Err("Unable to calculate stats for the race-selected sickness aura")
        }
    }

    pub(super) fn apply_selected_sickness_stats(
        &mut self,
        spell_id: i32,
        effect_mask: u32,
        difficulty_id: u8,
    ) -> Result<(), &'static str> {
        if !self.player.is_logged_in_like_cpp() {
            return Ok(());
        }
        let selection = select_selected_aura_stat_application(
            self.spell_store.map(|store| store.as_ref()),
            spell_id,
            difficulty_id,
            self.difficulty_store,
            effect_mask,
        )?
        .ok_or("Missing stat effects for the race-selected sickness aura")?;
        let cause = selection
            .cause
            .ok_or("Race-selected sickness aura has no supported stat effects")?;
        let player = self.stats.reborrow_like_cpp(
            &self.player,
            #[cfg(any(test, feature = "test-fixtures"))]
            &*self.shapeshift_form,
        );
        let stats = wow_world_inventory::CharacterStatsApplicationCxLikeCpp::new(
            player,
            &*self.inventory,
            self.player.packet_publication_like_cpp(),
        );
        stats
            .apply_stats_for_values(cause)
            .map(|_| ())
            .ok_or("Unable to apply calculated Player stats after sickness refresh")
    }
}
