// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature spell damage mitigation (`Unit::CalcArmorReducedDamage`,
//! `Unit::CalcSpellResistedDamage`, `Unit::SpellDamageBonusTaken`, and
//! `Unit::CalcAbsorbResist`) split out of `creature_spell_effects.rs` to keep
//! file size under budget.

use wow_constants::PowerType;
use wow_core::rand_norm_like_cpp;
use wow_data::spell::aura_types;
use wow_entities::Unit;

/// Resolved damage breakdown after C++ armor, school resist, victim damage-taken
/// modifiers (`14`/`87`/`255`), and absorb pools (`69` `SCHOOL_ABSORB`, `97` `MANA_SHIELD`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CreatureSpellDamageResolutionLikeCpp {
    pub original_damage: u32,
    pub final_damage: u32,
    pub absorbed: u32,
    pub resisted: u32,
}

/// First magic school index (`1..=6`) from a C++ `SpellSchoolMask` bitmask.
#[must_use]
fn first_resistance_school_index_like_cpp(school_mask: u32) -> Option<usize> {
    (1..7).find(|&school| (school_mask & (1u32 << school)) != 0)
}

/// Apply C++ `Unit::CalcArmorReducedDamage` (`Unit.cpp:1623`),
/// `Unit::CalcSpellResistedDamage` (`Unit.cpp:1688`), `Unit::SpellDamageBonusTaken`
/// (`14`/`87`/`255`), and `Unit::CalcAbsorbResist` (`69` `SCHOOL_ABSORB`, `97` `MANA_SHIELD`)
/// against a canonical target `Unit`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_creature_spell_damage_mitigation_like_cpp(
    target_unit: &mut Unit,
    target_armor: i32,
    target_resistances: [i32; 7],
    caster_level: u8,
    school_mask: u32,
    mechanic_mask: u32,
    ignore_damage_taken_mods: bool,
    raw_damage: u32,
) -> CreatureSpellDamageResolutionLikeCpp {
    if raw_damage == 0 {
        return CreatureSpellDamageResolutionLikeCpp::default();
    }
    let victim_level = target_unit.data().level.clamp(1, i32::from(u8::MAX)) as u8;
    let effective_school_mask = school_mask.max(1);

    // 1. Physical armor mitigation (`Unit::CalcArmorReducedDamage`).
    let post_armor = if (effective_school_mask & 0x01) != 0 && target_armor > 0 {
        wow_world_spell::melee_damage::armor_reduced_damage_like_cpp(
            raw_damage,
            caster_level,
            victim_level,
            target_armor,
            0.0,
            0,
            0.0,
            0.0,
        )
    } else {
        raw_damage
    };

    // 2. Magic school partial resistance (`Unit::CalcSpellResistedDamage`).
    let resisted = if (effective_school_mask & 0x01) == 0 {
        let school_resist = first_resistance_school_index_like_cpp(effective_school_mask)
            .map_or(0, |idx| target_resistances[idx].max(0));
        let avg_resist =
            wow_world_spell::spell_crit_and_resist::calculate_average_resist_reduction_like_cpp(
                school_resist as f32,
                0,
                0,
                effective_school_mask,
                caster_level,
                victim_level,
                false,
            );
        if avg_resist > 0.0 {
            let roll = rand_norm_like_cpp();
            wow_world_spell::spell_crit_and_resist::calc_spell_resisted_damage_with_roll_like_cpp(
                post_armor,
                effective_school_mask,
                true,
                avg_resist,
                0,
                roll,
            )
        } else {
            0
        }
    } else {
        0
    };
    let mut working = post_armor.saturating_sub(resisted);

    // 3. Victim mechanic damage-taken multiplier (`SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT` 255).
    if !ignore_damage_taken_mods && mechanic_mask != 0 {
        let mech_mult = target_unit
            .subsystems()
            .auras
            .total_aura_multiplier_by_misc_mask_like_cpp(
                aura_types::SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT,
                mechanic_mask,
            )
            .max(0.0);
        if (mech_mult - 1.0).abs() > 1e-5 {
            working = ((working as f32) * mech_mult)
                .round()
                .clamp(0.0, u32::MAX as f32) as u32;
        }
    }

    // 4. Victim damage-taken modifiers (`14`/`87`) and absorbs (`69` `SCHOOL_ABSORB`, `97` `MANA_SHIELD`).
    let mut current_mana = target_unit.get_power(PowerType::Mana).max(0) as u32;
    let mana_before = current_mana;
    let (final_damage, absorbed) = if ignore_damage_taken_mods {
        let auras = &mut target_unit.subsystems_mut().auras;
        let (school_abs, _) = auras.consume_school_absorb_like_cpp(effective_school_mask, working);
        let after_school = working.saturating_sub(school_abs);
        let (mana_abs, _) = auras.consume_mana_shield_like_cpp(
            effective_school_mask,
            after_school,
            &mut current_mana,
        );
        let total_abs = school_abs.saturating_add(mana_abs);
        (working.saturating_sub(total_abs), total_abs)
    } else {
        let (final_dmg, total_abs, _) = target_unit
            .subsystems_mut()
            .auras
            .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                effective_school_mask,
                working,
                &mut current_mana,
            );
        (final_dmg, total_abs)
    };
    if current_mana != mana_before {
        target_unit.set_power(PowerType::Mana, current_mana.min(i32::MAX as u32) as i32);
    }

    CreatureSpellDamageResolutionLikeCpp {
        original_damage: raw_damage,
        final_damage,
        absorbed,
        resisted,
    }
}
