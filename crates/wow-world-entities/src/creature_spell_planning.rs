// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature spell planning over the entity spell metadata.
//!
//! Session-independent: moved out of `wow-world` under #1263 F5.

use wow_core::ObjectGuid;
use wow_loot::OwnedLootAuthority;
use wow_world_core::session::{
    CreatureAggroConfigLikeCpp, creature_ai_spell_difficulty_chain_like_cpp,
};

use crate::creature_spell_metadata::{
    creature_ai_spell_go_cast_flags_like_cpp, creature_ai_spell_x_spell_visual_id_like_cpp,
};

/// The exact creature incarnation a cast plan was captured from.
///
/// A GUID and an engagement epoch cannot separate a replacement that reused
/// both, so carry the same three-part identity the melee synchronization path
/// proves: spawn ID, loot-storage authority and health-state revision
/// authority. Holding the two authorities keeps their allocations alive, so
/// neither identity can be recycled while the plan is in flight.
#[derive(Clone)]
pub struct CreatureSpellCasterIncarnationLikeCpp {
    pub spawn_id: u64,
    pub authority: OwnedLootAuthority,
    pub health_state_revision_authority: wow_entities::HealthStateRevisionAuthorityLikeCpp,
}

impl CreatureSpellCasterIncarnationLikeCpp {
    pub fn capture_like_cpp(creature: &wow_entities::Creature) -> Self {
        Self {
            spawn_id: creature.spawn_id(),
            authority: creature.loot_authority_like_cpp().clone(),
            health_state_revision_authority: creature
                .unit()
                .health_state_revision_authority_like_cpp(),
        }
    }

    pub fn matches_like_cpp(&self, creature: &wow_entities::Creature) -> bool {
        creature.spawn_id() == self.spawn_id
            && creature
                .loot_authority_like_cpp()
                .shares_storage_like_cpp(&self.authority)
            && creature
                .unit()
                .shares_health_state_revision_authority_like_cpp(
                    &self.health_state_revision_authority,
                )
    }
}

impl std::fmt::Debug for CreatureSpellCasterIncarnationLikeCpp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `OwnedLootAuthority` is deliberately not `Debug`: its identity is the
        // shared allocation, not a printable value.
        f.debug_struct("CreatureSpellCasterIncarnationLikeCpp")
            .field("spawn_id", &self.spawn_id)
            .field(
                "health_state_revision_authority",
                &self.health_state_revision_authority,
            )
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct CreatureSpellCastPlanLikeCpp {
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub map_id: u16,
    pub instance_id: u32,
    pub spell_id: i32,
    pub spell_x_spell_visual_id: u32,
    pub cast_time_ms: u32,
    pub spell_go_cast_flags: u32,
    pub ammo_display_id: Option<i32>,
    pub ammo_inventory_type: Option<i32>,
    pub engagement_epoch: u64,
    pub caster_incarnation: CreatureSpellCasterIncarnationLikeCpp,
}

pub fn creature_ai_successful_untriggered_spell_resets_combat_timers_like_cpp(
    command: &CreatureSpellCastPlanLikeCpp,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    // C++ `Spell::IsAutoActionResetSpell` rejects triggered casts and these
    // two attribute cases. CreatureAI `DoCast`/`CastSpell` is untriggered in
    // this slice, so a successful represented cast resets the base swing when
    // neither applicable opt-out is present (Spell.cpp:3839-3840, 8056-8064).
    const SPELL_ATTR2_DO_NOT_RESET_COMBAT_TIMERS_LIKE_CPP: u32 = 0x0002_0000;
    const SPELL_ATTR6_DOESNT_RESET_SWING_TIMER_IF_INSTANT_LIKE_CPP: u32 = 0x0200_0000;

    let has_attribute = |word, attribute| {
        config.spell_store.as_ref().is_some_and(|store| {
            store.has_attribute_for_difficulty_like_cpp(
                command.spell_id,
                difficulty_id,
                config.difficulty_store.as_deref(),
                word,
                attribute,
            )
        })
    };
    !has_attribute(2, SPELL_ATTR2_DO_NOT_RESET_COMBAT_TIMERS_LIKE_CPP)
        && (command.cast_time_ms != 0
            || !has_attribute(6, SPELL_ATTR6_DOESNT_RESET_SWING_TIMER_IF_INSTANT_LIKE_CPP))
}

pub fn creature_ai_spell_plan_like_cpp(
    creature: &wow_entities::Creature,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    spell_id: u32,
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<CreatureSpellCastPlanLikeCpp, ()> {
    let requires_projectile =
        creature_ai_spell_requires_projectile_payload_like_cpp(spell_id, difficulty_id, config);
    let (ammo_display_id, ammo_inventory_type) = if requires_projectile {
        crate::creature_spell_publication::resolve_creature_spell_cast_ammo_like_cpp(
            creature, config,
        )
    } else {
        (None, None)
    };
    let mut spell_go_cast_flags =
        creature_ai_spell_go_cast_flags_like_cpp(spell_id, difficulty_id, config);
    if requires_projectile {
        // C++ `CAST_FLAG_PROJECTILE` (`SpellDefines.h`, `Spell.cpp:4750-4751`).
        spell_go_cast_flags |= 0x0000_0020;
    }
    Ok(CreatureSpellCastPlanLikeCpp {
        caster_guid,
        target_guid,
        map_id,
        instance_id,
        spell_id: spell.spell_id,
        spell_x_spell_visual_id: creature_ai_spell_x_spell_visual_id_like_cpp(
            spell_id,
            difficulty_id,
            config,
        )?,
        cast_time_ms: spell.cast_time_ms,
        spell_go_cast_flags,
        ammo_display_id,
        ammo_inventory_type,
        engagement_epoch: creature.creature_spell_engagement_epoch_like_cpp(),
        caster_incarnation: CreatureSpellCasterIncarnationLikeCpp::capture_like_cpp(creature),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureAiSpellRepresentationRejectionLikeCpp {
    NonInstant,
    ProjectileOrAmmo,
    EffectOrTarget,
}

pub fn creature_ai_spell_requires_projectile_payload_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    // C++ `Spell::SendSpellStart` / `SendSpellGo` add
    // `CAST_FLAG_PROJECTILE` and `SpellCastData::AmmoDisplayID` for any of
    // these three attributes (Spell.cpp:4678-4679, 4750-4751, 4779-4780).
    // The represented packet currently serializes neither optional ammo field,
    // so accepting one of these spells would produce a structurally different
    // START+GO pair.
    const SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP: u32 = 0x0000_0002;
    const SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP: u32 = 0x0000_0004;
    const SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP: u32 = 0x0008_0000;

    let Some(spell_id_i32) = i32::try_from(spell_id).ok() else {
        return true;
    };
    let db2_requires_projectile = config.spell_store.as_ref().is_some_and(|store| {
        store.has_attribute_for_difficulty_like_cpp(
            spell_id_i32,
            difficulty_id,
            config.difficulty_store.as_deref(),
            0,
            SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP,
        ) || store.has_attribute_for_difficulty_like_cpp(
            spell_id_i32,
            difficulty_id,
            config.difficulty_store.as_deref(),
            10,
            SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP,
        )
    });
    let custom_requires_ammo = config
        .spell_custom_attribute_store
        .as_ref()
        .is_some_and(|store| {
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config)
                .into_iter()
                .any(|difficulty_id| {
                    store.attributes_for_spell_difficulty_like_cpp(
                        spell_id,
                        u32::from(difficulty_id),
                    ) & SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP
                        != 0
                })
        });
    db2_requires_projectile || custom_requires_ammo
}

pub fn creature_ai_spell_has_unrepresented_power_cost_fields_like_cpp(
    spell: &wow_data::SpellInfo,
) -> bool {
    // Periodic power drain (`ManaPerSecond`/`PowerPctPerSecond`) remains
    // fail-closed while creature casts are instant-only (`cast_time_ms == 0`).
    // In C++ 3.4.3 `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:4001-4214`),
    // `ManaCostPerLevel` is unused, standalone `PowerCostMaxPct` when
    // `PowerCostPct == 0.0` is skipped by `if (power->PowerCostPct)`, and
    // `OptionalCost` is evaluated live.
    spell
        .power_costs
        .iter()
        .any(|cost| cost.mana_per_second != 0 || cost.power_pct_per_second != 0.0)
}

pub fn creature_ai_spell_has_unrepresented_nonzero_power_cost_like_cpp(
    spell: &wow_data::SpellInfo,
) -> bool {
    creature_ai_spell_has_unrepresented_power_cost_fields_like_cpp(spell)
}

fn calculate_pct_i32_like_cpp(base: i32, pct: f32) -> i32 {
    let raw = (f64::from(base) * f64::from(pct)) / 100.0;
    if !raw.is_finite() {
        return 0;
    }
    raw.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn creature_has_aura_spell_like_cpp(creature: &wow_entities::Creature, spell_id: i32) -> bool {
    let auras = &creature.unit().subsystems().auras;
    u32::try_from(spell_id)
        .ok()
        .is_some_and(|id| auras.has_aura_spell_like_cpp(id))
        || auras
            .runtime_applications_like_cpp()
            .values()
            .any(|aura| aura.spell_id == spell_id)
}

/// Resolve active `SPELL_AURA_MOD_POWER_COST_SCHOOL` (`73`) or
/// `SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT` (`72`) entries on a creature matching
/// `school_mask`, returning `(power_type_mask, amount)` pairs in deterministic
/// `(slot, effect_index)` order (`SpellInfo.cpp:4099-4121`).
///
/// Fails closed (`Err(())`) when an active aura of `aura_type` lacks its
/// `SpellInfo` metadata in `spell_store` (needed to read `EffectMiscValueB`
/// power-type mask).
fn collect_creature_school_power_cost_aura_mods_like_cpp(
    creature: &wow_entities::Creature,
    aura_type: i32,
    school_mask: i32,
    spell_store: &wow_data::SpellStore,
) -> Result<Vec<(i32, i32)>, ()> {
    let auras = &creature.unit().subsystems().auras;
    let mut mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut seen_slot_effects = std::collections::HashSet::<(u8, u32)>::new();

    for (slot, spell_id, effect_mask, misc_override, amount) in
        auras.applied_aura_effects_of_type_like_cpp(aura_type)
    {
        let Ok(spell_id_i32) = i32::try_from(spell_id) else {
            return Err(());
        };
        let Some(aura_spell) = spell_store.get(spell_id_i32) else {
            return Err(());
        };
        for eff in aura_spell.effects() {
            if eff.effect_aura != aura_type {
                continue;
            }
            if effect_mask != 0
                && 1_u32
                    .checked_shl(eff.effect_index)
                    .is_none_or(|bit| effect_mask & bit == 0)
            {
                continue;
            }
            if !seen_slot_effects.insert((slot, eff.effect_index)) {
                continue;
            }
            let eff_school_mask = misc_override.unwrap_or(eff.effect_misc_value_1);
            if eff_school_mask & school_mask == 0 {
                continue;
            }
            mods.push((slot, eff.effect_index, eff.effect_misc_value_2, amount));
        }
    }

    for (&slot, aura) in auras.runtime_applications_like_cpp() {
        let Some(aura_spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        for eff in aura_spell.effects() {
            if eff.effect_aura != aura_type {
                continue;
            }
            if 1_u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if !seen_slot_effects.insert((slot, eff.effect_index)) {
                continue;
            }
            if eff.effect_misc_value_1 & school_mask == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            mods.push((slot, eff.effect_index, eff.effect_misc_value_2, amount));
        }
    }

    mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    Ok(mods
        .into_iter()
        .map(|(_, _, power_mask, amount)| (power_mask, amount))
        .collect())
}

fn creature_aura_effect_affects_spell_like_cpp(
    class_options: &wow_data::SpellClassOptionsStore,
    difficulties: Option<&wow_data::DifficultyStore>,
    aura_spell_id: i32,
    aura_difficulty_id: u8,
    effect_class_mask: [u32; 4],
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> bool {
    let aura_family = wow_data::spell::resolve_spell_family(
        class_options,
        aura_spell_id,
        aura_difficulty_id,
        difficulties,
    )
    .map_or(0, |(fam, _)| fam);
    if aura_family == 0 {
        return true;
    }
    let Ok((target_family, target_flags)) = wow_data::spell::resolve_spell_family(
        class_options,
        target_spell_id,
        target_difficulty_id,
        difficulties,
    ) else {
        return false;
    };
    if aura_family != target_family {
        return false;
    }
    effect_class_mask == [0; 4]
        || (0..4).any(|word| (effect_class_mask[word] & target_flags[word]) != 0)
}

/// Collect active `SPELL_AURA_MOD_ADDITIONAL_POWER_COST` (`63`) `(power_type, amount)`
/// entries on a creature affecting `(target_spell_id, difficulty_id)` (`SpellInfo.cpp:4067-4072`).
///
/// Fails closed (`Err(())`) when an active aura of type `63` lacks `SpellInfo`
/// metadata or `SpellClassOptionsStore` is unavailable.
fn collect_creature_additional_power_cost_aura_mods_like_cpp(
    creature: &wow_entities::Creature,
    target_spell_id: i32,
    difficulty_id: u8,
    spell_store: &wow_data::SpellStore,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<Vec<(i32, i32)>, ()> {
    let aura_type = wow_data::spell::aura_types::SPELL_AURA_MOD_ADDITIONAL_POWER_COST;
    let auras = &creature.unit().subsystems().auras;
    let applied = auras.applied_aura_effects_of_type_like_cpp(aura_type);
    let mut mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut seen_slot_effects = std::collections::HashSet::<(u8, u32)>::new();
    let mut has_any_aura_63 = !applied.is_empty();
    let mut class_options_opt: Option<&wow_data::SpellClassOptionsStore> = None;

    if has_any_aura_63 {
        let Some(co) = config.spell_class_options_store.as_deref() else {
            return Err(());
        };
        class_options_opt = Some(co);
    }

    for (slot, spell_id, effect_mask, misc_override, amount) in applied {
        let Ok(spell_id_i32) = i32::try_from(spell_id) else {
            return Err(());
        };
        let Some(aura_spell) = spell_store.get(spell_id_i32) else {
            return Err(());
        };
        let co = class_options_opt.ok_or(())?;
        for eff in aura_spell.effects() {
            if eff.effect_aura != aura_type {
                continue;
            }
            if effect_mask != 0
                && 1_u32
                    .checked_shl(eff.effect_index)
                    .is_none_or(|bit| effect_mask & bit == 0)
            {
                continue;
            }
            if !seen_slot_effects.insert((slot, eff.effect_index)) {
                continue;
            }
            if !creature_aura_effect_affects_spell_like_cpp(
                co,
                config.difficulty_store.as_deref(),
                spell_id_i32,
                0,
                eff.effect_spell_class_mask,
                target_spell_id,
                difficulty_id,
            ) {
                continue;
            }
            let power_type_misc = misc_override.unwrap_or(eff.effect_misc_value_1);
            mods.push((slot, eff.effect_index, power_type_misc, amount));
        }
    }

    for (&slot, aura) in auras.runtime_applications_like_cpp() {
        let Some(aura_spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        for eff in aura_spell.effects() {
            if eff.effect_aura != aura_type {
                continue;
            }
            if 1_u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if !seen_slot_effects.insert((slot, eff.effect_index)) {
                continue;
            }
            if !has_any_aura_63 {
                has_any_aura_63 = true;
                let Some(co) = config.spell_class_options_store.as_deref() else {
                    return Err(());
                };
                class_options_opt = Some(co);
            }
            let co = class_options_opt.ok_or(())?;
            if !creature_aura_effect_affects_spell_like_cpp(
                co,
                config.difficulty_store.as_deref(),
                aura.spell_id,
                aura.difficulty_id,
                eff.effect_spell_class_mask,
                target_spell_id,
                difficulty_id,
            ) {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            let power_type_misc = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1);
            mods.push((slot, eff.effect_index, power_type_misc, amount));
        }
    }

    mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    Ok(mods
        .into_iter()
        .map(|(_, _, power_type_misc, amount)| (power_type_misc, amount))
        .collect())
}

fn creature_spell_level_for_difficulty_like_cpp(
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<u32, ()> {
    let Some(levels_store) = config.spell_levels_store.as_deref() else {
        return Err(());
    };
    let entry = creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, config)
        .into_iter()
        .find_map(|diff| {
            levels_store
                .entries_like_cpp()
                .filter(|e| e.spell_id == spell_id && e.difficulty_id == diff)
                .max_by_key(|e| e.id)
        });
    Ok(entry.map_or(0, |e| u32::try_from(e.spell_level).unwrap_or(0)))
}

fn creature_weapon_speed_cost_scaling_speed_like_cpp(
    creature: &wow_entities::Creature,
    attributes: &[u32; 15],
    config: &CreatureAggroConfigLikeCpp,
) -> Result<u32, ()> {
    const SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON_LIKE_CPP: u32 = 0x0000_0400;
    const SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON_LIKE_CPP: u32 = 0x0100_0000;

    let shapeshift_form_id = creature.unit().shapeshift_form_id_like_cpp();
    if shapeshift_form_id != 0 {
        let Some(form_store) = config.spell_shapeshift_form_store.as_deref() else {
            return Err(());
        };
        if let Some(form) = form_store.get(u32::from(shapeshift_form_id)) {
            return Ok(u32::try_from(form.combat_round_time).unwrap_or(0));
        }
    }

    let slot = if attributes[3] & SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON_LIKE_CPP == 0
        && attributes[3] & SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON_LIKE_CPP != 0
    {
        wow_constants::WeaponAttackType::OffAttack
    } else {
        wow_constants::WeaponAttackType::BaseAttack
    };
    let raw_speed = creature.unit().base_attack_speed()[slot as usize];
    // C++ `Unit::Unit()` initializes `m_attackTimer`/`m_baseAttackSpeed` to
    // `BASE_ATTACK_TIME` (2000 ms), matching `Creature::base_attack_time_like_cpp()`.
    Ok(if raw_speed == 0 {
        wow_entities::BASE_ATTACK_TIME_LIKE_CPP
    } else {
        raw_speed
    })
}

#[allow(clippy::too_many_arguments)]
fn calc_single_creature_power_cost_like_cpp(
    creature: &wow_entities::Creature,
    spell_id: u32,
    difficulty_id: u8,
    power: &wow_data::spell::SpellPowerCostInfoLikeCpp,
    optional_cost: bool,
    attributes: &[u32; 15],
    flat_mods: &[(i32, i32)],
    pct_mods: &[(i32, i32)],
    additional_mods: &[(i32, i32)],
    spell_store: &wow_data::SpellStore,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<Option<wow_data::SpellPowerCostLikeCpp>, ()> {
    use num_traits::FromPrimitive as _;
    use wow_constants::PowerType;

    const SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL_LIKE_CPP: u32 = 0x0008_0000;
    const SPELL_ATTR1_USE_ALL_MANA_LIKE_CPP: u32 = 0x0000_0002;
    const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING_LIKE_CPP: u32 = 0x0000_0400;

    if power.required_aura_spell_id != 0
        && !creature_has_aura_spell_like_cpp(creature, power.required_aura_spell_id)
    {
        return Ok(None);
    }

    let use_all_mana = attributes[1] & SPELL_ATTR1_USE_ALL_MANA_LIKE_CPP != 0;
    if use_all_mana {
        if optional_cost {
            return Ok(None);
        }
        if power.power_type == PowerType::Health as i8 {
            return Ok(Some(wow_data::SpellPowerCostLikeCpp {
                power_type: power.power_type,
                amount: creature.current_health().min(i32::MAX as u64) as i32,
            }));
        }
        return Ok(PowerType::from_i8(power.power_type).map(|pt| {
            wow_data::SpellPowerCostLikeCpp {
                power_type: power.power_type,
                amount: creature.unit().get_power(pt),
            }
        }));
    }

    let mut power_cost = if !optional_cost {
        let mut base = power.mana_cost;
        if power.power_cost_pct != 0.0 {
            if power.power_type == PowerType::Health as i8 {
                let max_hp = creature.max_health().min(i32::MAX as u64) as i32;
                base =
                    base.saturating_add(calculate_pct_i32_like_cpp(max_hp, power.power_cost_pct));
            } else if power.power_type == PowerType::Mana as i8 {
                let create_mana = creature.unit().get_create_mana_like_cpp().max(0);
                base = base.saturating_add(calculate_pct_i32_like_cpp(
                    create_mana,
                    power.power_cost_pct,
                ));
            } else {
                let Some(power_type_store) = config.power_type_store.as_deref() else {
                    return Err(());
                };
                let Some(entry) = power_type_store.get_by_power_type_like_cpp(power.power_type)
                else {
                    // C++ SpellInfo.cpp:4057-4058: unknown power type returns empty optional.
                    return Ok(None);
                };
                base = base.saturating_add(calculate_pct_i32_like_cpp(
                    entry.max_base_power,
                    power.power_cost_pct,
                ));
            }
        }
        base
    } else {
        let mut opt = power.optional_cost.min(i32::MAX as u32) as i32;
        for &(misc_power_type, delta) in additional_mods {
            if misc_power_type == i32::from(power.power_type) {
                opt = opt.saturating_add(delta);
            }
        }
        opt
    };

    let initially_negative = power_cost < 0;

    if attributes[4] & SPELL_ATTR4_WEAPON_SPEED_COST_SCALING_LIKE_CPP != 0 {
        let speed =
            creature_weapon_speed_cost_scaling_speed_like_cpp(creature, attributes, config)?;
        power_cost = power_cost.saturating_add((speed / 100).min(i32::MAX as u32) as i32);
    }

    let mut amount = i64::from(power_cost);
    if power.power_type != PowerType::Health as i8
        && let Ok(pt_u32) = u32::try_from(power.power_type)
        && let Some(power_bit) = 1_i32.checked_shl(pt_u32)
    {
        if !optional_cost {
            for &(power_mask, delta) in flat_mods {
                if power_mask & power_bit != 0 {
                    amount = amount.saturating_add(i64::from(delta));
                }
            }
        }
        for &(power_mask, pct) in pct_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add((amount.saturating_mul(i64::from(pct))) / 100);
            }
        }
    }

    let scales_with_creature_level =
        attributes[0] & SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL_LIKE_CPP != 0;
    if !creature.unit().subsystems().control.controlled_by_player
        && power.power_cost_pct == 0.0
        && power.power_type == PowerType::Mana as i8
        && scales_with_creature_level
        && amount != 0
    {
        // C++ `SpellInfo.cpp:4158-4167`: scale flat creature mana cost via
        // `sNpcManaCostScalerGameTable` (`casterScaler / spellScaler`) when `SpellLevel != 0`.
        let spell_level =
            creature_spell_level_for_difficulty_like_cpp(spell_id, difficulty_id, config)?;
        if spell_level != 0 {
            if !spell_store.has_npc_mana_cost_scaler_like_cpp() {
                return Err(());
            }
            let caster_level = u32::try_from(creature.unit().data().level).unwrap_or(0);
            if let (Some(spell_scaler), Some(caster_scaler)) = (
                spell_store.npc_mana_cost_scaler_like_cpp(spell_level),
                spell_store.npc_mana_cost_scaler_like_cpp(caster_level),
            ) && spell_scaler != 0.0
            {
                let scaled = (amount as f32) * (caster_scaler / spell_scaler);
                if scaled.is_finite() {
                    amount = scaled.trunc() as i64;
                }
            }
        }
    }

    if initially_negative != (amount < 0) {
        amount = 0;
    }

    Ok(Some(wow_data::SpellPowerCostLikeCpp {
        power_type: power.power_type,
        amount: amount.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }))
}

/// Live C++ 3.4.3 `SpellInfo::CalcPowerCost` for non-player creatures
/// (`SpellInfo.cpp:4001-4214`).
///
/// Supports `RequiredAuraSpellID`, `SPELL_ATTR1_USE_ALL_MANA`, flat `ManaCost`,
/// `PowerCostPct` (`POWER_HEALTH`, `POWER_MANA` via `GetCreateMana`, and other
/// powers via `PowerType.db2` `MaxBasePower`), `OptionalCost` +
/// `SPELL_AURA_MOD_ADDITIONAL_POWER_COST` (`63`) clamped against remaining
/// power, `SPELL_ATTR4_WEAPON_SPEED_COST_SCALING` (shapeshift `CombatRoundTime`
/// or `BASE_ATTACK`/`OFF_ATTACK` weapon speed),
/// `SPELL_AURA_MOD_POWER_COST_SCHOOL` (`73`),
/// `SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT` (`72`),
/// `SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL` (`sNpcManaCostScalerGameTable` +
/// `SpellLevels.db2`), per-power aggregation, and sign-flip clamping. Returns
/// `Err(())` only when a required authority (`SpellMisc` attributes,
/// `PowerTypeStore`, `SpellShapeshiftFormStore` while shapeshifted with
/// weapon-speed scaling, `SpellLevelsStore` / `NPCManaCostScaler` when scaling
/// nonzero flat mana, or `SpellClassOptionsStore` / `SpellInfo` when an active
/// aura `63` is present) is missing.
pub fn creature_calc_spell_power_costs_like_cpp(
    creature: &wow_entities::Creature,
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> Result<Vec<wow_data::SpellPowerCostLikeCpp>, ()> {
    use num_traits::FromPrimitive as _;
    use wow_constants::PowerType;

    if spell.power_costs.is_empty() {
        return Ok(Vec::new());
    }
    if creature_ai_spell_has_unrepresented_power_cost_fields_like_cpp(spell) {
        return Err(());
    }
    let Some(spell_store) = config.spell_store.as_deref() else {
        return Err(());
    };
    let Some(attributes) = spell_store.misc_attributes_for_difficulty_like_cpp(
        spell.spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
    ) else {
        return Err(());
    };

    let school_mask = spell_store
        .school_mask_for_difficulty_like_cpp(
            spell.spell_id,
            difficulty_id,
            config.difficulty_store.as_deref(),
        )
        .map_or(1_i32, i32::from);

    let flat_mods = collect_creature_school_power_cost_aura_mods_like_cpp(
        creature,
        wow_data::spell::aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL,
        school_mask,
        spell_store,
    )?;
    let pct_mods = collect_creature_school_power_cost_aura_mods_like_cpp(
        creature,
        wow_data::spell::aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
        school_mask,
        spell_store,
    )?;
    let additional_mods = collect_creature_additional_power_cost_aura_mods_like_cpp(
        creature,
        spell.spell_id,
        difficulty_id,
        spell_store,
        config,
    )?;
    let spell_id_u32 = u32::try_from(spell.spell_id).unwrap_or(0);

    let mut costs: Vec<wow_data::SpellPowerCostLikeCpp> =
        Vec::with_capacity(spell.power_costs.len());
    let get_or_create_cost =
        |costs: &mut Vec<wow_data::SpellPowerCostLikeCpp>, power_type: i8| -> usize {
            if let Some(index) = costs.iter().position(|c| c.power_type == power_type) {
                index
            } else {
                costs.push(wow_data::SpellPowerCostLikeCpp {
                    power_type,
                    amount: 0,
                });
                costs.len() - 1
            }
        };

    for power in &spell.power_costs {
        if let Some(cost) = calc_single_creature_power_cost_like_cpp(
            creature,
            spell_id_u32,
            difficulty_id,
            power,
            false,
            &attributes,
            &flat_mods,
            &pct_mods,
            &additional_mods,
            spell_store,
            config,
        )? {
            let idx = get_or_create_cost(&mut costs, cost.power_type);
            costs[idx].amount = costs[idx].amount.saturating_add(cost.amount);
        }

        if let Some(opt_cost) = calc_single_creature_power_cost_like_cpp(
            creature,
            spell_id_u32,
            difficulty_id,
            power,
            true,
            &attributes,
            &flat_mods,
            &pct_mods,
            &additional_mods,
            spell_store,
            config,
        )? {
            let idx = get_or_create_cost(&mut costs, opt_cost.power_type);
            let current_power = PowerType::from_i8(opt_cost.power_type)
                .filter(|&pt| pt != PowerType::Health)
                .map_or(0, |pt| creature.unit().get_power(pt));
            let remaining_power = current_power.saturating_sub(costs[idx].amount);
            if remaining_power > 0 {
                costs[idx].amount = costs[idx]
                    .amount
                    .saturating_add(opt_cost.amount.min(remaining_power));
            }
        }
    }
    Ok(costs)
}

/// Live C++ 3.4.3 `Spell::CheckPower` for creatures (`Spell.cpp:7170-7212`).
pub fn creature_spell_check_power_like_cpp(
    creature: &wow_entities::Creature,
    costs: &[wow_data::SpellPowerCostLikeCpp],
) -> bool {
    use num_traits::FromPrimitive as _;
    use wow_constants::PowerType;

    for cost in costs {
        if cost.power_type == PowerType::Health as i8 {
            if (creature.current_health() as i64) <= i64::from(cost.amount) {
                return false;
            }
            continue;
        }
        let Some(power_type) = PowerType::from_i8(cost.power_type) else {
            return false;
        };
        if creature.unit().get_power(power_type) < cost.amount {
            return false;
        }
    }
    true
}

/// Live C++ 3.4.3 `Spell::TakePower` for creatures (`Spell.cpp:5378-5447`).
pub fn creature_spell_take_power_like_cpp(
    creature: &mut wow_entities::Creature,
    costs: &[wow_data::SpellPowerCostLikeCpp],
) {
    use num_traits::FromPrimitive as _;
    use wow_constants::PowerType;

    for cost in costs {
        if cost.amount == 0 {
            continue;
        }
        if cost.power_type == PowerType::Health as i8 {
            let new_hp = (creature.current_health() as i64)
                .saturating_sub(i64::from(cost.amount))
                .max(0) as u64;
            creature.unit_mut().set_health(new_hp);
            continue;
        }
        let Some(power_type) = PowerType::from_i8(cost.power_type) else {
            continue;
        };
        let current = creature.unit().get_power(power_type);
        let new_power = current.saturating_sub(cost.amount).max(0);
        creature.unit_mut().set_power(power_type, new_power);
    }
}

pub fn creature_ai_zero_power_rows_have_unrepresented_implicit_cost_like_cpp(
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
    creature: &wow_entities::Creature,
) -> bool {
    creature_calc_spell_power_costs_like_cpp(creature, spell, difficulty_id, config).is_err()
}

pub fn creature_ai_spell_single_unit_topology_like_cpp(
    spell: &wow_data::SpellInfo,
    target_guid: ObjectGuid,
    recipient_guid: ObjectGuid,
    _requires_projectile_payload: bool,
) -> Result<(), CreatureAiSpellRepresentationRejectionLikeCpp> {
    use wow_data::spell::spell_effect_types;

    if creature_ai_spell_has_unrepresented_power_cost_fields_like_cpp(spell) {
        // Unrepresented periodic/optional/per-level power-cost fields remain fail-closed;
        // flat `ManaCost`, `PowerCostPct`, and `RequiredAuraSpellID` are evaluated live
        // via `creature_calc_spell_power_costs_like_cpp` + `CheckPower` + `TakePower`.
        return Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget);
    }
    if target_guid != recipient_guid {
        return Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget);
    }

    // Single-unit creature spell execution supports damage, weapon-damage,
    // heal, and aura effects targeting `TARGET_UNIT_TARGET_ENEMY` (6) or
    // `TARGET_UNIT_TARGET_ANY` (25) with no secondary/area/chain/trigger
    // topology. Projectile/ammo spells carry `CAST_FLAG_PROJECTILE` and
    // `Spell::GetSpellCastDataAmmo` payloads on `START` and `GO`.
    let mut represented_effects = 0usize;
    for effect in spell.effects().iter().filter(|effect| effect.effect != 0) {
        if spell_effect_types::is_cpp_null_or_unused_noop(effect.effect) {
            continue;
        }
        let supported_effect = matches!(
            effect.effect,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                | spell_effect_types::SPELL_EFFECT_APPLY_AURA
                | spell_effect_types::SPELL_EFFECT_HEAL
                | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
                | spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
                | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL
                | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
        );
        let supported_target = matches!(effect.implicit_target_1, 6 | 25);
        if !supported_effect
            || !supported_target
            || effect.implicit_target_2 != 0
            || effect.chain_targets != 0
            || effect.effect_radius_index_1 != 0
            || effect.effect_trigger_spell != 0
        {
            return Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget);
        }
        represented_effects += 1;
    }
    if represented_effects == 0 {
        return Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget);
    }
    Ok(())
}
