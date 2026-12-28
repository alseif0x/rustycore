// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented damage, heal and taunt effect projections (#1363 slice 9c),
//! from the World `session/spell_effects/effect_combat.rs`: C++
//! `Unit::SpellDamageBonusDone`, `Unit::SpellHealingBonusDone`/`Taken` and the
//! target aura-state, mechanic and creature-type reads. The application bodies
//! live in the private damage and healing children.

use super::SpellEffectHostLikeCpp;
use crate::aura_session::{
    represented_player_aura_state_mask_like_cpp, represented_unit_aura_state_mask_like_cpp,
};
use wow_core::ObjectGuid;

mod damage;
mod healing;

pub use damage::*;
pub use healing::*;

/// C++ `Unit::SpellDamageBonusDone` (`Unit.cpp:6623-6680`) for the
/// represented player-caster `SPELL_DIRECT_DAMAGE`:
/// `int32(max((pdamage + int32(SpellBaseDamageBonusDone(schoolMask) *
/// BonusCoefficient) + int32(BonusCoefficientFromAP * AP)) * DoneTotalMod,
/// 0))`.
///
/// Boundaries: the family-scripted damage terms are not modelled yet; the
/// represented model stores one `BonusCoefficient` per spell rather than per
/// `SpellEffectInfo`; creature casters keep the raw value. A spell whose
/// `SpellMisc.SchoolMask` is unavailable also keeps the raw value. The
/// `effect_index` carries the C++ `SpellEffectInfo` whose mechanic feeds the
/// `MOD_DAMAGE_DONE_FOR_MECHANIC` term, and `coefficient_from_ap` its
/// `BonusCoefficientFromAP` table value.
pub fn represented_spell_damage_bonus_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    effect_index: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    coefficient: f32,
    coefficient_from_ap: f32,
    base_damage: u32,
) -> u32 {
    if caster_guid != host.player_guid().unwrap_or(ObjectGuid::EMPTY) {
        return base_damage;
    }
    // C++ `SpellDamageBonusDone` (`Unit.cpp:6607-6612`) returns before both
    // the flat advertised benefit and the percentage chain.
    if represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        3,
        wow_data::spell::attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS,
    ) {
        return base_damage;
    }
    let Some(school_mask) = represented_spell_school_mask_like_cpp(host, spell_id) else {
        return base_damage;
    };
    let Some(mut benefit) = represented_spell_base_damage_bonus_done_like_cpp(host, school_mask)
    else {
        return base_damage;
    };
    // C++ `Unit::SpellDamageBonusDone` (`Unit.cpp:6625`):
    // `DoneAdvertisedBenefit += victim->GetTotalAuraModifierByMiscMask(SPELL_AURA_MOD_DAMAGE_TAKEN, schoolMask)`.
    benefit = benefit.saturating_add(represented_target_aura_modifier_like_cpp(
        host,
        target_guid,
        wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_TAKEN,
        Some(u32::from(school_mask)),
    ));
    let Some(done_total_mod) = represented_spell_damage_pct_done_like_cpp(
        host,
        spell_id,
        effect_index,
        school_mask,
        target_guid,
    ) else {
        return base_damage;
    };
    let eff_coeff = if coefficient > 0.0 {
        apply_player_spell_mod_like_cpp(
            host,
            spell_id,
            wow_constants::SpellModOp::BonusCoefficient,
            coefficient * 100.0,
        ) / 100.0
    } else {
        coefficient
    };
    let eff_ap_coeff = if coefficient_from_ap > 0.0 {
        apply_player_spell_mod_like_cpp(
            host,
            spell_id,
            wow_constants::SpellModOp::BonusCoefficient,
            coefficient_from_ap * 100.0,
        ) / 100.0
    } else {
        coefficient_from_ap
    };
    let done_total = (benefit as f32 * eff_coeff) as i32
        + represented_spell_bonus_coefficient_from_ap_like_cpp(
            host,
            spell_id,
            target_guid,
            eff_ap_coeff,
        );
    let tmp_damage = (base_damage as f32 + done_total as f32) * done_total_mod;
    let damage = apply_player_spell_mod_like_cpp(
        host,
        spell_id,
        wow_constants::SpellModOp::HealingAndDamage,
        tmp_damage,
    );
    u32::try_from(damage.max(0.0).min(u32::MAX as f32) as u32).unwrap_or(u32::MAX)
}

/// Read an aura modifier (`applied_aura_types` + non-duplicated DB2 runtime auras) from
/// either the canonical session player or a canonical world creature (`target_guid`).
fn represented_target_aura_modifier_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
    aura_type: i32,
    required_school_mask: Option<u32>,
) -> i32 {
    let spell_store = host.hub_ref().catalogs.spell_store().map(AsRef::as_ref);
    let difficulties = host
        .hub_ref()
        .catalogs
        .difficulty_store()
        .map(AsRef::as_ref);
    if Some(target_guid) == host.player_guid() {
        return host
            .core()
            .canonical_player_snapshot_like_cpp(|player| {
                crate::aura_session::total_aura_modifier_including_runtime_like_cpp(
                    &player.unit().subsystems().auras,
                    spell_store,
                    difficulties,
                    aura_type,
                    required_school_mask,
                )
            })
            .unwrap_or(0);
    }
    host.core()
        .with_represented_creature_like_cpp(target_guid, |creature| {
            crate::aura_session::total_aura_modifier_including_runtime_like_cpp(
                &creature.unit().subsystems().auras,
                spell_store,
                difficulties,
                aura_type,
                required_school_mask,
            )
        })
        .unwrap_or(0)
}

/// C++ `SpellDamageBonusDone`/`SpellHealingBonusDone` "Check for table
/// values" (`Unit.cpp:6633-6656`, `7132-7139`): a positive
/// `BonusCoefficientFromAP` adds
/// `int32(stack * BonusCoefficientFromAP * (AP + victim_attacker_ap_bonus))`
/// to the flat done benefit, selecting ranged AP +
/// `SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS` (`127`) when
/// `DmgClass == SPELL_DAMAGE_CLASS_RANGED`, else melee AP +
/// `SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS` (`165`).
fn represented_spell_bonus_coefficient_from_ap_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    target_guid: ObjectGuid,
    coefficient_from_ap: f32,
) -> i32 {
    if !(coefficient_from_ap > 0.0) {
        return 0;
    }
    let is_ranged = host.hub_ref().catalogs.spell_store().and_then(|store| {
        store.spell_dmg_class_for_difficulty_like_cpp(
            spell_id,
            host.core().current_map_difficulty_id_like_cpp(),
            host.hub_ref()
                .catalogs
                .difficulty_store()
                .map(AsRef::as_ref),
        )
    }) == Some(crate::spell_crit_and_resist::SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP);
    let Some(attack_power) = (if is_ranged {
        host.core().canonical_player_snapshot_like_cpp(|player| {
            player.total_ranged_attack_power_like_cpp()
        })
    } else {
        host.core().canonical_player_total_attack_power_like_cpp()
    }) else {
        return 0;
    };
    let victim_ap_aura = represented_target_aura_modifier_like_cpp(
        host,
        target_guid,
        if is_ranged {
            wow_data::spell::aura_types::SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS
        } else {
            wow_data::spell::aura_types::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS
        },
        None,
    );
    (coefficient_from_ap * (attack_power + victim_ap_aura as f32)) as i32
}

/// C++ `SpellInfo::HasAttribute` for the represented spell, resolved through
/// the current map difficulty and its `FallbackDifficultyID` chain. `false`
/// when the represented store is unavailable, so callers keep their
/// un-gated behaviour instead of failing closed on missing metadata.
pub fn represented_spell_has_attribute_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    attribute_word: usize,
    attribute: u32,
) -> bool {
    host.core().spell_has_attribute_with_stores_like_cpp(
        host.hub_ref().catalogs.spell_store().map(AsRef::as_ref),
        host.hub_ref()
            .catalogs
            .difficulty_store()
            .map(AsRef::as_ref),
        spell_id,
        attribute_word,
        attribute,
    )
}

/// C++ `Unit::SpellDamagePctDone` (`Unit.cpp:6683-6772`) player branch: the
/// `maxModDamagePercentSchool` term (the highest published
/// `ActivePlayerData::ModDamageDonePercent` among the spell's schools) times
/// the `SPELL_AURA_MOD_DAMAGE_DONE_VERSUS` (168) multiplier for the victim's
/// creature type, the `SPELL_AURA_MOD_DAMAGE_DONE_VERSUS_AURASTATE` (303)
/// multiplier for every active victim aura state, the
/// `SPELL_AURA_MOD_DAMAGE_PERCENT_DONE_BY_TARGET_AURA_MECHANIC` (249)
/// multiplier for every victim aura mechanic, and the additive
/// `SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC` (276) percentage for the cast
/// effect's mechanic, then the Mage Ice Lance (`*3` on a frozen victim) and
/// Warlock Drain Soul (`*2` while the caster is wounded) scripted terms.
/// `SPELL_ATTR3_IGNORE_CASTER_MODIFIERS` and
/// `SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS` return `1.0f` before any term
/// is read.
///
/// Boundary: the `SpellFamilyName` switch guard for Ice Lance / Drain Soul
/// uses the globally unique spell id instead of switching on `SpellFamilyName`,
/// and a target whose creature type, aura state or mechanics cannot be
/// resolved keeps only the multipliers that did resolve.
fn represented_spell_damage_pct_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    effect_index: u32,
    school_mask: u8,
    target_guid: ObjectGuid,
) -> Option<f32> {
    // C++ `SpellDamagePctDone` early-outs (`Unit.cpp:6690-6698`).
    if represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        3,
        wow_data::spell::attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS,
    ) || represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        6,
        wow_data::spell::attributes::SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS,
    ) {
        return Some(1.0);
    }
    let snapshot = host
        .core()
        .canonical_player_effective_combat_stats_like_cpp()?;
    let mask = u32::from(school_mask);
    let mut max_mod = 0.0_f32;
    for (school, percent) in snapshot.mod_damage_done_percent.iter().enumerate() {
        if mask & (1_u32 << school) != 0 {
            max_mod = max_mod.max(*percent);
        }
    }
    let creature_type_mask = represented_target_creature_type_mask_like_cpp(host, target_guid);
    if creature_type_mask != 0 {
        for (misc_value, amount) in host
            .hub_ref()
            .resolved_aura_effects_by_spell_aura_type_like_cpp(
                wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE_VERSUS,
            )
            .unwrap_or_default()
        {
            if misc_value & creature_type_mask as i32 != 0 {
                max_mod *= 1.0 + amount as f32 / 100.0;
            }
        }
    }
    let aura_state_mask = represented_target_aura_state_mask_like_cpp(host, target_guid);
    if aura_state_mask != 0 {
        for (misc_value, amount) in host
            .hub_ref()
            .resolved_aura_effects_by_spell_aura_type_like_cpp(
                wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE_VERSUS_AURASTATE,
            )
            .unwrap_or_default()
        {
            if represented_aura_state_bit_like_cpp(misc_value)
                .is_some_and(|bit| aura_state_mask & bit != 0)
            {
                max_mod *= 1.0 + amount as f32 / 100.0;
            }
        }
    }
    let target_mechanic_mask = represented_target_mechanic_mask_like_cpp(host, target_guid);
    if target_mechanic_mask != 0 {
        for (misc_value, amount) in host.hub_ref().resolved_aura_effects_by_spell_aura_type_like_cpp(
                wow_data::spell::aura_types::
                    SPELL_AURA_MOD_DAMAGE_PERCENT_DONE_BY_TARGET_AURA_MECHANIC,
            )
            .unwrap_or_default()
        {
            if represented_mechanic_bit_like_cpp(misc_value)
                .is_some_and(|bit| target_mechanic_mask & bit != 0)
            {
                max_mod *= 1.0 + amount as f32 / 100.0;
            }
        }
    }
    if let Some(mechanic) = represented_spell_damage_mechanic_like_cpp(host, spell_id, effect_index)
    {
        let pct = host
            .hub_ref()
            .resolved_aura_effects_by_spell_aura_type_like_cpp(
                wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE_FOR_MECHANIC,
            )
            .unwrap_or_default()
            .into_iter()
            .filter(|(misc_value, _)| *misc_value == mechanic)
            .map(|(_, amount)| amount)
            .sum::<i32>();
        if pct != 0 {
            max_mod *= 1.0 + pct as f32 / 100.0;
        }
    }
    // Custom scripted damage (`Unit.cpp:6748-6770`). The represented
    // `SpellInfo` has no `SpellFamilyName`, so the family switch is keyed by
    // the globally unique spell id and the `SPELLFAMILY_MAGE` /
    // `SPELLFAMILY_WARLOCK` guard is implied rather than read.
    const ICE_LANCE_LIKE_CPP: i32 = 228598;
    const DRAIN_SOUL_LIKE_CPP: i32 = 198590;
    if spell_id == ICE_LANCE_LIKE_CPP {
        // C++ `victim->HasAuraState(AURA_STATE_FROZEN, spellProto, this)`
        // (`Unit.cpp:5927-5950, 6755-6758`): grants the frozen bonus when the
        // target has `AURA_STATE_FROZEN` OR the caster carries an active
        // `SPELL_AURA_ABILITY_IGNORE_AURASTATE` (`262`) matching `spell_id`.
        let frozen = 1_u32 << (wow_entities::AURA_STATE_FROZEN - 1);
        let caster_ignores_aura_state = {
            let (spell_state, hub) = host.split_spell_state_ref();
            spell_state.represented_has_aura_type_with_affect_mask_like_cpp(
                hub,
                wow_data::spell::aura_types::SPELL_AURA_ABILITY_IGNORE_AURASTATE,
                spell_id,
            )
        };
        if caster_ignores_aura_state
            || represented_target_aura_state_mask_like_cpp(host, target_guid) & frozen != 0
        {
            max_mod *= 3.0;
        }
    } else if spell_id == DRAIN_SOUL_LIKE_CPP {
        // C++ `HasAuraState(AURA_STATE_WOUNDED_20_PERCENT)` reads the caster.
        let wounded = 1_u32 << (wow_entities::AURA_STATE_WOUNDED_20_PERCENT - 1);
        if represented_player_aura_state_mask_like_cpp(host).unwrap_or(0) & wounded != 0 {
            max_mod *= 2.0;
        }
    }
    Some(max_mod)
}

/// C++ `SpellEffectInfo::Mechanic` with `SpellInfo::Mechanic` as the
/// fallback, selected through the current map difficulty and its
/// `FallbackDifficultyID` chain. `None` when the caster's spell metadata is
/// unavailable or the spell carries no mechanic.
fn represented_spell_damage_mechanic_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    effect_index: u32,
) -> Option<i32> {
    let spell_store = host.hub_ref().catalogs.spell_store()?;
    let metadata = spell_store.hit_metadata_for_difficulty_like_cpp(
        spell_id,
        host.core().current_map_difficulty_id_like_cpp(),
        host.hub_ref()
            .catalogs
            .difficulty_store()
            .map(AsRef::as_ref),
    )?;
    let effect_mechanic = metadata
        .effect_mechanics
        .get(&effect_index)
        .copied()
        .unwrap_or(0);
    let mechanic = if effect_mechanic != 0 {
        effect_mechanic
    } else {
        i32::from(metadata.spell_mechanic)
    };
    (mechanic != 0).then_some(mechanic)
}

/// C++ `Unit::HasAuraWithMechanic` (`Unit.cpp:4714-4729`) for the
/// represented target: the union of every applied aura's
/// `SpellInfo::Mechanic` and the mechanics of its applied effects, `0` when
/// the target cannot be resolved.
pub fn represented_target_mechanic_mask_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
) -> u64 {
    let Some(spell_store) = host.hub_ref().catalogs.spell_store() else {
        return 0;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store();
    let difficulty_store = difficulty_store.map(AsRef::as_ref);
    if Some(target_guid) == host.player_guid() {
        let Some(auras) = host.hub_ref().resolved_player_visible_auras_like_cpp() else {
            return 0;
        };
        return crate::aura_effects::aura_application_mechanic_mask_like_cpp(
            &auras,
            spell_store,
            difficulty_store,
        );
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(applied_auras) = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |creature| {
            creature.unit().subsystems().auras.applied_auras.clone()
        })
    else {
        return 0;
    };
    crate::aura_effects::applied_aura_mechanic_mask_like_cpp(
        &applied_auras,
        spell_store,
        difficulty_id,
        difficulty_store,
    )
}

/// C++ `Unit::HasAuraState` for the represented target: the target's
/// `m_unitData->AuraState`, i.e. its aura-driven bits plus the alive-health
/// bits `Unit::Update` maintains. `0` when the target cannot be resolved.
pub fn represented_target_aura_state_mask_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
) -> u32 {
    represented_unit_aura_state_mask_like_cpp(host, target_guid)
}

/// The represented target's current health percentage: the session player's
/// canonical vitals or a world creature's runtime health. `None` when the
/// target cannot be resolved.
fn represented_target_health_pct_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
) -> Option<f32> {
    if Some(target_guid) == host.player_guid() {
        let (health, max_health, _) = host.hub_ref().resolved_player_vitals_like_cpp()?;
        return Some(100.0 * health as f32 / max_health.max(1) as f32);
    }
    let (health, max_health) = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |creature| {
            (creature.current_hp(), creature.max_hp())
        })?;
    (max_health > 0).then(|| 100.0 * health as f32 / max_health as f32)
}

/// C++ `Unit::GetCreatureTypeMask` (`Unit.cpp:8796-8800`): the bit of the
/// victim creature's template type, `0` for players or when the template is
/// unavailable.
pub fn represented_target_creature_type_mask_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
) -> u32 {
    let Some(entry) = host
        .core()
        .with_represented_creature_like_cpp(target_guid, |creature| creature.entry())
    else {
        return 0;
    };
    host.hub_ref()
        .catalogs
        .creature_template_lifecycle_store_like_cpp()
        .and_then(|store| store.get(entry))
        .map(|template| {
            if template.creature_type >= 1 {
                1_u32 << (template.creature_type - 1)
            } else {
                0
            }
        })
        .unwrap_or(0)
}

/// C++ `Unit::SpellHealingBonusDone` (`Unit.cpp:7100-7183`) for the
/// represented player-caster `SPELL_DIRECT_DAMAGE`-style direct heal:
/// `int32(max(float(healamount + int32(SpellBaseHealingBonusDone(schoolMask)
/// * BonusCoefficient) + int32(BonusCoefficientFromAP * AP)) * DoneTotalMod,
/// 0.0f))`.
///
/// Boundaries: the victim `SPELL_AURA_MOD_HEALING` term is only applied
/// when the victim is the session player, because creature auras are not
/// represented; the `SPELLFAMILY_POTION` early-out (no represented family
/// name), the periodic-leech suppression, the spell-mod coefficient
/// adjustment and the scripted handlers are not modelled either. Creature
/// casters keep the raw value, and a missing `SpellMisc` row or canonical
/// snapshot fails closed.
pub fn represented_spell_healing_bonus_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    coefficient: f32,
    coefficient_from_ap: f32,
    base_heal: u32,
) -> u32 {
    let Some(player_guid) = host.player_guid() else {
        return base_heal;
    };
    if caster_guid != player_guid {
        return base_heal;
    }
    // C++ `Unit::SpellHealingBonusDone` (`Unit.cpp:7097-7098`): potions skip bonus healing.
    if damage::is_spell_family_potion_like_cpp(host, spell_id) {
        return base_heal;
    }
    let Some(school_mask) = represented_spell_school_mask_like_cpp(host, spell_id) else {
        return base_heal;
    };
    let Some(mut benefit) = represented_spell_base_healing_bonus_done_like_cpp(host, school_mask)
    else {
        return base_heal;
    };
    if target_guid == player_guid {
        // C++ `DoneAdvertisedBenefit += victim->
        // GetTotalAuraModifierByMiscMask(SPELL_AURA_MOD_HEALING,
        // spellProto->GetSchoolMask())`.
        benefit = benefit.saturating_add(
            host.hub_ref()
                .resolved_aura_effects_by_spell_aura_type_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING,
                )
                .unwrap_or_default()
                .into_iter()
                .filter(|(misc_value, _)| misc_value & i32::from(school_mask) != 0)
                .map(|(_, amount)| amount)
                .sum::<i32>(),
        );
    } else {
        benefit = benefit.saturating_add(represented_target_aura_modifier_like_cpp(
            host,
            target_guid,
            wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING,
            Some(u32::from(school_mask)),
        ));
    }
    let Some(snapshot) = host
        .core()
        .canonical_player_effective_combat_stats_like_cpp()
    else {
        return base_heal;
    };
    let sp_bonus = if benefit != 0 {
        let eff_coeff = damage::apply_player_spell_mod_like_cpp(
            host,
            spell_id,
            wow_constants::SpellModOp::BonusCoefficient,
            coefficient * 100.0,
        ) / 100.0;
        (benefit as f32 * eff_coeff) as i32
    } else {
        0
    };
    let mut done_total = sp_bonus
        + represented_spell_bonus_coefficient_from_ap_like_cpp(
            host,
            spell_id,
            target_guid,
            coefficient_from_ap,
        );
    // C++ `Unit::SpellHealingBonusDone` (`Unit.cpp:7155-7169`): bonus healing does not
    // apply to health-leech or periodic health-funnel spells.
    let suppress_bonus_healing = host.hub_ref().catalogs.spell_store().is_some_and(|store| {
        wow_data::spell::resolve_spell_effect_rows(
            store,
            spell_id,
            host.core().current_map_difficulty_id_like_cpp(),
            host.hub_ref()
                .catalogs
                .difficulty_store()
                .map(AsRef::as_ref),
        )
        .unwrap_or_default()
        .into_iter()
        .any(|eff| {
            eff.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_HEALTH_LEECH
                || matches!(
                    eff.effect_aura,
                    wow_data::spell::aura_types::SPELL_AURA_PERIODIC_LEECH
                        | wow_data::spell::aura_types::SPELL_AURA_PERIODIC_HEALTH_FUNNEL
                )
        })
    });
    if suppress_bonus_healing {
        done_total = 0;
    }
    // C++ `Unit::SpellHealingPctDone` (`Unit.cpp:7185-7229`): the two
    // attribute early-outs return `1.0f`, otherwise the healing done
    // percentage times the versus-aurastate multiplier plus the
    // missing-health scaling auras. The aura's `IsAffectingSpell`
    // family/flag gate and the `SPELLFAMILY_POTION` early-out are not
    // represented, so both terms apply to any represented heal the aura
    // owner casts.
    let done_total_mod = if represented_healing_pct_done_gated_like_cpp(host, spell_id) {
        1.0
    } else {
        let mut modifier = snapshot.mod_healing_done_percent;
        let aura_state_mask = represented_target_aura_state_mask_like_cpp(host, target_guid);
        if aura_state_mask != 0 {
            for (misc_value, amount) in host
                .hub_ref()
                .resolved_aura_effects_by_spell_aura_type_like_cpp(
                    wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE_VERSUS_AURASTATE,
                )
                .unwrap_or_default()
            {
                if represented_aura_state_bit_like_cpp(misc_value)
                    .is_some_and(|bit| aura_state_mask & bit != 0)
                {
                    modifier *= 1.0 + amount as f32 / 100.0;
                }
            }
        }
        let amounts =
            damage::player_healing_done_pct_vs_target_health_amounts_like_cpp(host, spell_id);
        if !amounts.is_empty()
            && let Some(health_pct) = represented_target_health_pct_like_cpp(host, target_guid)
        {
            let health_pct_diff = (100.0 - health_pct).max(0.0);
            for amount in amounts {
                modifier *= 1.0 + (amount as f32 * health_pct_diff / 100.0) / 100.0;
            }
        }
        modifier
    };
    let heal = damage::apply_player_spell_mod_like_cpp(
        host,
        spell_id,
        wow_constants::SpellModOp::HealingAndDamage,
        (base_heal as f32 + done_total as f32) * done_total_mod,
    );
    u32::try_from(heal.max(0.0).min(u32::MAX as f32) as u32).unwrap_or(u32::MAX)
}

/// C++ `Unit::SpellHealingPctDone` (`Unit.cpp:7189-7198`) early-outs:
/// `SPELL_ATTR3_IGNORE_CASTER_MODIFIERS` and
/// `SPELL_ATTR6_IGNORE_HEALING_MODIFIERS` gate the whole healing percentage
/// chain while `SpellBaseHealingBonusDone` still contributes the flat
/// benefit.
fn represented_healing_pct_done_gated_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
) -> bool {
    represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        3,
        wow_data::spell::attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS,
    ) || represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        6,
        wow_data::spell::attributes::SPELL_ATTR6_IGNORE_HEALING_MODIFIERS,
    )
}

/// C++ `Unit::SpellBaseHealingBonusDone` (`Unit.cpp:7282-7315`): the
/// `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT` short circuit, otherwise the
/// `SPELL_AURA_MOD_HEALING_DONE` sum whose misc is zero or intersects the
/// school mask, plus `GetBaseSpellPowerBonus()`, the mana-class intellect
/// term and the `SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT` percentages.
fn represented_spell_base_healing_bonus_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    school_mask: u8,
) -> Option<i32> {
    let snapshot = host
        .core()
        .canonical_player_effective_combat_stats_like_cpp()?;
    let mask = i32::from(school_mask);
    if snapshot.override_spell_power_by_ap_percent > 0.0 {
        let total_attack_power = snapshot
            .attack_power
            .saturating_add(snapshot.attack_power_mod_pos)
            .max(0) as f32
            * (1.0 + snapshot.attack_power_multiplier);
        return Some(
            (total_attack_power * snapshot.override_spell_power_by_ap_percent / 100.0 + 0.5) as i32,
        );
    }
    let mut benefit = host
        .hub_ref()
        .resolved_aura_effects_by_spell_aura_type_like_cpp(
            wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING_DONE,
        )
        .unwrap_or_default()
        .into_iter()
        .filter(|(misc_value, _)| *misc_value == 0 || misc_value & mask != 0)
        .map(|(_, amount)| amount)
        .sum::<i32>()
        .saturating_add(snapshot.spell_power);
    if snapshot.base_mana > 0 {
        // C++ `GetPowerIndex(POWER_MANA) != MAX_POWERS` adds the intellect
        // term; the class base-mana row represents that mana slot.
        benefit = benefit.saturating_add(snapshot.stats[3].max(0));
    }
    for (stat_index, _, amount) in host
        .hub_ref()
        .resolved_aura_effects_with_misc_values_by_spell_aura_type_like_cpp(
            wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT,
        )
        .unwrap_or_default()
    {
        if let Some(stat) = usize::try_from(stat_index)
            .ok()
            .and_then(|index| snapshot.stats.get(index))
        {
            benefit = benefit.saturating_add((*stat as f32 * amount as f32 / 100.0) as i32);
        }
    }
    Some(benefit)
}

/// C++ `Unit::SpellHealingBonusTaken` (`Unit.cpp:7229-7280`): combines
/// `SPELL_AURA_MOD_HEALING_PCT` (118, most-negative + most-positive `AddPct`),
/// Druid Nourish (`SPELLFAMILY_DRUID`, `SpellFamilyFlags[1] & 0x0200_0000`,
/// `+20%` when target has a Druid Rejuvenation/Regrowth/Lifebloom/Wild Growth
/// periodic heal), `SPELL_AURA_MOD_HEALING_RECEIVED` (283), and caster-filtered
/// `SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER` (504) for direct heals (`is_dot = false`).
fn represented_spell_healing_bonus_taken_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: Option<i32>,
    target_guid: ObjectGuid,
    caster_guid: Option<ObjectGuid>,
    heal_amount: u32,
) -> u32 {
    let spell_store = host.hub_ref().catalogs.spell_store().map(AsRef::as_ref);
    let class_options = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_class_options_store()
        .map(AsRef::as_ref);
    let is_nourish =
        spell_id.is_some_and(|sid| is_druid_nourish_spell_like_cpp(sid, class_options));

    if Some(target_guid) != host.player_guid() {
        if target_guid.is_creature_or_vehicle()
            && let Some(mut mult) =
                host.core()
                    .with_represented_creature_like_cpp(target_guid, |creature| {
                        let auras = &creature.unit().subsystems().auras;
                        let mut m =
                            auras.healing_taken_multiplier_for_type_like_cpp(false, caster_guid);
                        if is_nourish
                            && unit_has_druid_nourish_hot_like_cpp(
                                auras,
                                spell_store,
                                class_options,
                            )
                        {
                            m *= 1.2_f32;
                        }
                        m
                    })
            && (mult - 1.0).abs() > 1e-5
        {
            mult = mult.max(0.0);
            let taken = heal_amount as f32 * mult;
            return taken.clamp(0.0, u32::MAX as f32) as u32;
        }
        return heal_amount;
    }
    let mut taken_total_mod = crate::aura_session::compute_player_healing_taken_multiplier_like_cpp(
        host.hub_ref(),
        false,
        caster_guid,
    );
    if is_nourish
        && host
            .core()
            .canonical_player_snapshot_like_cpp(|player| {
                unit_has_druid_nourish_hot_like_cpp(
                    &player.unit().subsystems().auras,
                    spell_store,
                    class_options,
                )
            })
            .unwrap_or(false)
    {
        taken_total_mod *= 1.2_f32;
    }
    let taken = heal_amount as f32 * taken_total_mod;
    taken.clamp(0.0, u32::MAX as f32) as u32
}

/// C++ `Unit::SpellHealingBonusTaken` (`Unit.cpp:7243`):
/// `spellProto->SpellFamilyName == SPELLFAMILY_DRUID && (spellProto->SpellFamilyFlags[1] & 0x0200_0000)`.
fn is_druid_nourish_spell_like_cpp(
    spell_id: i32,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
) -> bool {
    const SPELLFAMILY_DRUID_LIKE_CPP: u8 = 7;
    const NOURISH_FAMILY_FLAG1_LIKE_CPP: u32 = 0x0200_0000;
    const NOURISH_SPELL_ID_LIKE_CPP: i32 = 50_464;
    if let Ok(spell_id_u32) = u32::try_from(spell_id)
        && let Some(opts) = class_options.and_then(|co| co.entry_for_spell_like_cpp(spell_id_u32))
    {
        return opts.spell_class_set == SPELLFAMILY_DRUID_LIKE_CPP
            && (opts.spell_class_mask[1] & NOURISH_FAMILY_FLAG1_LIKE_CPP) != 0;
    }
    spell_id == NOURISH_SPELL_ID_LIKE_CPP
}

/// C++ `GetAuraEffect(SPELL_AURA_PERIODIC_HEAL, SPELLFAMILY_DRUID, flag128(0x50, 0x4000010, 0))`
/// (`Unit.cpp:7246`): returns `true` when `auras` carries an active Druid
/// Rejuvenation (`0x10`), Regrowth (`0x40`), Lifebloom (`[1] & 0x10`), or
/// Wild Growth (`[1] & 0x0400_0000`) periodic-heal effect.
fn unit_has_druid_nourish_hot_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    spell_store: Option<&wow_data::SpellStore>,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
) -> bool {
    const SPELLFAMILY_DRUID_LIKE_CPP: u8 = 7;
    const NOURISH_HOT_MASK0_LIKE_CPP: u32 = 0x0000_0050;
    const NOURISH_HOT_MASK1_LIKE_CPP: u32 = 0x0400_0010;
    let Some(co) = class_options else {
        return false;
    };
    let matches_hot_family = |spell_id: u32| -> bool {
        co.entry_for_spell_like_cpp(spell_id).is_some_and(|opts| {
            opts.spell_class_set == SPELLFAMILY_DRUID_LIKE_CPP
                && ((opts.spell_class_mask[0] & NOURISH_HOT_MASK0_LIKE_CPP) != 0
                    || (opts.spell_class_mask[1] & NOURISH_HOT_MASK1_LIKE_CPP) != 0)
        })
    };
    for applied in auras
        .applied_aura_types
        .get(&wow_data::spell::aura_types::SPELL_AURA_PERIODIC_HEAL)
        .into_iter()
        .flatten()
    {
        if matches_hot_family(applied.spell_id) {
            return true;
        }
    }
    if let Some(store) = spell_store {
        for app in auras.runtime_applications_like_cpp().values() {
            let Ok(spell_id_u32) = u32::try_from(app.spell_id) else {
                continue;
            };
            if !matches_hot_family(spell_id_u32) {
                continue;
            }
            let Some(spell) = store.get(app.spell_id) else {
                continue;
            };
            let has_periodic_heal = spell.effects().iter().any(|effect| {
                effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_PERIODIC_HEAL
                    && (app.effect_mask == 0
                        || 1_u32
                            .checked_shl(effect.effect_index)
                            .is_some_and(|bit| app.effect_mask & bit != 0))
            });
            if has_periodic_heal {
                return true;
            }
        }
    }
    false
}

/// C++ `SpellInfo::GetSchoolMask()` as loaded from the spell's
/// `SpellMisc.SchoolMask`; `None` when the store or row is absent.
fn represented_spell_school_mask_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
) -> Option<u8> {
    let spell_id = u32::try_from(spell_id).ok()?;
    let entry = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_misc_store()?
        .get_by_spell_id(spell_id)?;
    (entry.school_mask != 0).then_some(entry.school_mask)
}

/// C++ `Unit::SpellBaseDamageBonusDone` (`Unit.cpp:6860-6890`): the
/// `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT` short circuit, otherwise
/// `GetTotalAuraModifierByMiscMask(SPELL_AURA_MOD_DAMAGE_DONE, schoolMask)`
/// plus `GetBaseSpellPowerBonus()` plus the
/// `SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT` terms.
fn represented_spell_base_damage_bonus_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    school_mask: u8,
) -> Option<i32> {
    let snapshot = host
        .core()
        .canonical_player_effective_combat_stats_like_cpp()?;
    let mask = i32::from(school_mask);
    if snapshot.override_spell_power_by_ap_percent > 0.0 {
        let total_attack_power = snapshot
            .attack_power
            .saturating_add(snapshot.attack_power_mod_pos)
            .max(0) as f32
            * (1.0 + snapshot.attack_power_multiplier);
        return Some(
            (total_attack_power * snapshot.override_spell_power_by_ap_percent / 100.0 + 0.5) as i32,
        );
    }
    let mut benefit = host
        .hub_ref()
        .resolved_aura_effects_by_spell_aura_type_like_cpp(
            wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_DONE,
        )
        .unwrap_or_default()
        .into_iter()
        .filter(|(misc_value, _)| misc_value & mask != 0)
        .map(|(_, amount)| amount)
        .sum::<i32>()
        .saturating_add(snapshot.spell_power);
    for (aura_mask, stat_index, amount) in host
        .hub_ref()
        .resolved_aura_effects_with_misc_values_by_spell_aura_type_like_cpp(
            wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT,
        )
        .unwrap_or_default()
    {
        if aura_mask & mask == 0 {
            continue;
        }
        if let Some(stat) = usize::try_from(stat_index)
            .ok()
            .and_then(|index| snapshot.stats.get(index))
        {
            benefit = benefit.saturating_add((*stat as f32 * amount as f32 / 100.0) as i32);
        }
    }
    Some(benefit)
}

/// C++ `UI64LIT(1) << mechanic`: the bit a positive mechanic occupies in a
/// `Unit::HasAuraWithMechanic` mask. `None` for the unset or out-of-range
/// mechanic values the represented runtime must fail closed on.
fn represented_mechanic_bit_like_cpp(mechanic: i32) -> Option<u64> {
    (1..64).contains(&mechanic).then(|| 1_u64 << mechanic)
}

/// C++ `1 << (flag - 1)` for a positive `AuraStateType`. `None` for the unset
/// or out-of-range state a malformed aura row could carry, so a consumer fails
/// closed instead of shifting out of range.
fn represented_aura_state_bit_like_cpp(aura_state: i32) -> Option<u32> {
    u32::try_from(aura_state)
        .ok()
        .and_then(|state| state.checked_sub(1))
        .and_then(|bit| 1_u32.checked_shl(bit))
}
