// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented environmental damage, taunt and the spell-damage entry
//! (#1363 slice 9c), from the World
//! `session/spell_effects/effect_combat/damage_and_combat_application.rs`.

use super::*;
use wow_core::ObjectGuid;

pub const DAMAGE_FIRE_LIKE_CPP: u8 = 5;

pub async fn apply_effect_environmental_damage_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    effect: &wow_data::SpellEffectInfo,
    target_guid: ObjectGuid,
    creature_spawns: &wow_world_entities::CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) {
    if effect.effect != wow_data::spell::spell_effect_types::SPELL_EFFECT_ENVIRONMENTAL_DAMAGE {
        return;
    }

    let Some(player_guid) = host.player_guid() else {
        return;
    };
    if target_guid != player_guid
        || host.hub_ref().resolved_player_is_alive_like_cpp() != Some(true)
    {
        return;
    }
    if host
        .hub_ref()
        .resolved_player_damage_control_like_cpp()
        .is_none_or(|state| state.environmental_damage_immune)
    {
        return;
    }

    let base_damage = u32::try_from(effect.effect_base_points.max(0)).unwrap_or(0);
    let damage = host
        .hub_ref()
        .apply_environmental_damage_taken_auras_like_cpp(base_damage);
    let Ok(_) = crate::SpellClickHostLikeCpp::apply_native_player_damage_like_cpp(
        host,
        damage,
        wow_entities::PlayerDeathOperationContext::new(player_guid, false),
        creature_spawns,
        item_guid_generator,
    )
    .await
    else {
        return;
    };
    host.sync_player_registry_state_like_cpp();
    host.core().send_environmental_damage_log_like_cpp(
        player_guid,
        DAMAGE_FIRE_LIKE_CPP,
        damage,
        0,
        0,
    );
}

/// Helper: apply damage to target creature.
pub async fn apply_damage_with_generator_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    spell_id: Option<i32>,
    target_guid: ObjectGuid,
    damage_amount: u32,
) -> Result<(), &'static str> {
    let player_guid = host.player_guid().ok_or("No player GUID")?;
    host.apply_damage_from_caster_like_cpp(
        item_guid_generator,
        spell_id,
        player_guid,
        target_guid,
        damage_amount,
        ObjectGuid::create_null(),
        0,
    )
    .await
}

/// C++ `Player::ApplySpellMod` (`Player.cpp:21530-21593`): resolves active
/// `SPELL_AURA_ADD_FLAT_MODIFIER` (`107`, additive) and
/// `SPELL_AURA_ADD_PCT_MODIFIER` (`108`, multiplicative) effects whose
/// `SpellClassOptions` match `spell_id` (`spell_class_set` + overlapping
/// `spell_class_mask`). Returns `base_value` unchanged when class options are absent.
pub fn apply_player_spell_mod_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    op: wow_constants::SpellModOp,
    base_value: f32,
) -> f32 {
    let Some(spell_id_u32) = u32::try_from(spell_id).ok() else {
        return base_value;
    };
    let Some(spell_store) = host.hub_ref().catalogs.spell_store() else {
        return base_value;
    };
    let Some(class_options) = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_class_options_store()
    else {
        return base_value;
    };
    let Some(target_opts) = class_options.entry_for_spell_like_cpp(spell_id_u32) else {
        return base_value;
    };
    if target_opts.spell_class_set == 0 {
        return base_value;
    }
    let op_misc = op as i32;
    let Some((total_flat, total_mul)) = host.core().canonical_player_snapshot_like_cpp(|player| {
        let mut flat: i32 = 0;
        let mut pct_mods: Vec<i32> = Vec::new();
        let auras = player
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        let mut slots: Vec<u8> = auras.keys().copied().collect();
        slots.sort_unstable();
        for slot in slots {
            let aura = &auras[&slot];
            let Some(source_id) = u32::try_from(aura.spell_id).ok() else {
                continue;
            };
            let Some(source_opts) = class_options.entry_for_spell_like_cpp(source_id) else {
                continue;
            };
            if source_opts.spell_class_set != target_opts.spell_class_set {
                continue;
            }
            let Some(source_spell) = spell_store.get(aura.spell_id) else {
                continue;
            };
            for effect in source_spell.effects() {
                let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
                    continue;
                };
                if aura.effect_mask & bit == 0 || effect.effect_misc_value_1 != op_misc {
                    continue;
                }
                if !effect
                    .effect_spell_class_mask
                    .iter()
                    .zip(target_opts.spell_class_mask.iter())
                    .any(|(src, tgt)| *src & *tgt != 0)
                {
                    continue;
                }
                let amount = aura
                    .represented_effect_amounts
                    .iter()
                    .find(|r| u32::from(r.effect_index) == effect.effect_index)
                    .map(|r| r.amount)
                    .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
                if amount == 0 {
                    continue;
                }
                if effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_ADD_FLAT_MODIFIER {
                    flat = flat.saturating_add(amount);
                } else if effect.effect_aura
                    == wow_data::spell::aura_types::SPELL_AURA_ADD_PCT_MODIFIER
                {
                    pct_mods.push(amount);
                }
            }
        }
        let mut mul = 1.0_f32;
        if base_value + flat as f32 != 0.0 {
            for pct in pct_mods {
                mul *= 1.0 + pct as f32 / 100.0;
            }
        }
        (flat, mul)
    }) else {
        return base_value;
    };
    ((f64::from(base_value) + f64::from(total_flat)) * f64::from(total_mul)) as f32
}

/// C++ `SPELLFAMILY_POTION` (`SharedDefines.h:6448`, `Unit.cpp:7097-7098`).
const SPELL_FAMILY_POTION_LIKE_CPP: u8 = 13;

/// Returns true when `spell_id` belongs to `SPELLFAMILY_POTION` (`13`).
pub(super) fn is_spell_family_potion_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
) -> bool {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return false;
    };
    host.hub_ref()
        .catalogs
        .spell_catalogs
        .spell_class_options_store()
        .and_then(|s| s.entry_for_spell_like_cpp(spell_id_u32))
        .is_some_and(|opts| opts.spell_class_set == SPELL_FAMILY_POTION_LIKE_CPP)
}

/// C++ `Unit::SpellHealingPctDone` (`Unit.cpp:7221-7224`): collect
/// `SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH` (`405`) amounts on the
/// caster whose `AuraEffect::IsAffectingSpell(spellProto)` matches `spell_id`
/// (falling back to unfiltered when `SpellClassOptions` is absent or mask is 0).
pub(super) fn player_healing_done_pct_vs_target_health_amounts_like_cpp<
    H: SpellEffectHostLikeCpp,
>(
    host: &H,
    spell_id: i32,
) -> Vec<i32> {
    let Some(spell_store) = host.hub_ref().catalogs.spell_store() else {
        return Vec::new();
    };
    let class_options = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_class_options_store();
    let target_opts = u32::try_from(spell_id)
        .ok()
        .and_then(|id| class_options.and_then(|s| s.entry_for_spell_like_cpp(id)));
    let target_aura_type =
        wow_data::spell::aura_types::SPELL_AURA_MOD_HEALING_DONE_PCT_VERSUS_TARGET_HEALTH;

    host.core()
        .canonical_player_snapshot_like_cpp(|player| {
            let mut amounts = Vec::new();
            let auras = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp();
            let mut slots: Vec<u8> = auras.keys().copied().collect();
            slots.sort_unstable();
            for slot in slots {
                let aura = &auras[&slot];
                let Some(source_spell) = spell_store.get(aura.spell_id) else {
                    continue;
                };
                let source_opts = u32::try_from(aura.spell_id)
                    .ok()
                    .and_then(|id| class_options.and_then(|s| s.entry_for_spell_like_cpp(id)));
                for effect in source_spell.effects() {
                    let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
                        continue;
                    };
                    if aura.effect_mask & bit == 0 || effect.effect_aura != target_aura_type {
                        continue;
                    }
                    let mask_nonzero = effect.effect_spell_class_mask.iter().any(|&m| m != 0);
                    if mask_nonzero {
                        let affects = match (source_opts, target_opts) {
                            (Some(src), Some(tgt)) => {
                                src.spell_class_set != 0
                                    && src.spell_class_set == tgt.spell_class_set
                                    && effect
                                        .effect_spell_class_mask
                                        .iter()
                                        .zip(tgt.spell_class_mask.iter())
                                        .any(|(s, t)| *s & *t != 0)
                            }
                            _ => false,
                        };
                        if !affects {
                            continue;
                        }
                    }
                    let amount = aura
                        .represented_effect_amounts
                        .iter()
                        .find(|r| u32::from(r.effect_index) == effect.effect_index)
                        .map(|r| r.amount)
                        .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
                    if amount != 0 {
                        amounts.push(amount);
                    }
                }
            }
            amounts
        })
        .unwrap_or_default()
}

/// C++ `Unit::MeleeDamageBonusDone` (`Unit.cpp:7558-7668`) for a represented
/// player caster's weapon/melee/ranged spell (`Spell::EffectWeaponDmg`, `SpellEffects.cpp:2860`).
#[allow(clippy::too_many_arguments)]
pub fn represented_melee_damage_bonus_done_like_cpp<H: SpellEffectHostLikeCpp>(
    host: &H,
    spell_id: i32,
    effect_index: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    is_ranged: bool,
    attack_power_multiplier: f32,
    base_damage: u32,
) -> u32 {
    if base_damage == 0 || caster_guid != host.player_guid().unwrap_or(ObjectGuid::EMPTY) {
        return base_damage;
    }
    let Some(spell_store) = host.hub_ref().catalogs.spell_store() else {
        return base_damage;
    };
    let attacker_effects = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            crate::aura_effects::player_aura_effects_all_like_cpp(
                player
                    .unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp(),
                spell_store,
            )
            .into_iter()
            .map(|e| e.as_applied_like_cpp())
            .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let victim_ap_bonus = represented_target_aura_modifier_like_cpp(
        host,
        target_guid,
        if is_ranged {
            wow_data::spell::aura_types::SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS
        } else {
            wow_data::spell::aura_types::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS
        },
        None,
    );
    let creature_type_mask = represented_target_creature_type_mask_like_cpp(host, target_guid);
    let victim_aura_state_mask = represented_target_aura_state_mask_like_cpp(host, target_guid);
    let victim_mechanic_mask = represented_target_mechanic_mask_like_cpp(host, target_guid);
    let school_mask = represented_spell_school_mask_like_cpp(host, spell_id).unwrap_or(1);
    let ignore_caster_damage_modifiers = represented_spell_has_attribute_like_cpp(
        host,
        spell_id,
        6,
        wow_data::spell::attributes::SPELL_ATTR6_IGNORE_CASTER_DAMAGE_MODIFIERS,
    );
    let non_physical_school_mod_pct = if school_mask & 1 == 0 {
        host.core()
            .canonical_player_effective_combat_stats_like_cpp()
            .map_or(1.0, |snapshot| {
                let mask = u32::from(school_mask);
                let mut max_mod = 0.0_f32;
                for (school, percent) in snapshot.mod_damage_done_percent.iter().enumerate().skip(1)
                {
                    if mask & (1_u32 << school) != 0 {
                        max_mod = max_mod.max(*percent);
                    }
                }
                max_mod
            })
    } else {
        1.0
    };
    let spell_mechanic =
        represented_spell_damage_mechanic_like_cpp(host, spell_id, effect_index).unwrap_or(0);
    let (flat, pct) = crate::melee_damage::melee_damage_bonus_done_with_context_like_cpp(
        &attacker_effects,
        victim_ap_bonus,
        creature_type_mask,
        victim_aura_state_mask,
        victim_mechanic_mask,
        is_ranged,
        attack_power_multiplier,
        crate::melee_damage::MeleeDamageBonusDoneSpellContextLikeCpp {
            is_spell: true,
            school_mask,
            non_physical_school_mod_pct,
            ignore_caster_damage_modifiers,
            spell_mechanic,
        },
    );
    let damage_f = (base_damage as f32 + flat as f32) * pct;
    let modded = apply_player_spell_mod_like_cpp(
        host,
        spell_id,
        wow_constants::SpellModOp::HealingAndDamage,
        damage_f,
    );
    let base_out = modded.clamp(0.0, u32::MAX as f32) as u32;
    crate::spell_scripts::run_session_calc_value_hook_like_cpp(
        host.core(),
        host.hub_ref()
            .catalogs
            .spell_catalogs
            .spell_script_names_store_like_cpp()
            .map(AsRef::as_ref),
        crate::spell_scripts::SpellHookKindLikeCpp::CalcDamage,
        spell_id,
        effect_index,
        caster_guid,
        target_guid,
        base_out,
    )
}
