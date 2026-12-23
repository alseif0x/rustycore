// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.195 C++ 3.4.3 periodic aura formulas (`SpellAuraEffects.cpp:811-883,
//! 1124-1190, 5410-5927`):
//! - Periodic haste & `SpellModOp::Period` (`CalculatePeriodic`)
//! - Periodic crit chance & critical damage/healing bonus (`CanPeriodicTickCrit`,
//!   `CalcPeriodicCritChance`, `GetCritChanceFor`)
//! - Physical DoT armor mitigation (`Unit::IsDamageReducedByArmor` + bleed bypass)
//!   & AoE avoidance (`Unit::CalculateAOEAvoidance`)
//! - School / `UNIT_STATE_ISOLATED` tick immunity (`AuraEffect::SendTickImmune`)
//! - `ceil` rounding for `SPELL_AURA_PERIODIC_DAMAGE_PERCENT` and `% max_power`
//!   scaling for `SPELL_AURA_OBS_MOD_POWER` (`POWER_ALL = 127`).

use wow_constants::{SpellModOp, UnitState};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types, spell_effect_types};
use wow_packet::ServerPacket;
use wow_packet::packets::spell::SpellOrDamageImmunePkt;

use crate::SpellExecutionHostLikeCpp;
use crate::effect_session::apply_player_spell_mod_like_cpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;
use crate::spell_crit_and_resist::{
    first_school_index_in_mask_like_cpp, roll_spell_crit_like_cpp,
    spell_critical_damage_bonus_like_cpp, spell_critical_healing_bonus_like_cpp,
};

/// C++ `Powers::POWER_ALL` (`SharedDefines.h:308`).
pub const POWER_ALL_LIKE_CPP: i32 = 127;

/// C++ `Mechanics::MECHANIC_BLEED` (`SharedDefines.h:2555`), which sets
/// `SPELL_ATTR0_CU_IGNORE_ARMOR` in `SpellMgr.cpp:3009-3010`.
pub const MECHANIC_BLEED_LIKE_CPP: u32 = 15;

/// Lethal creature kill produced by a periodic DoT / Leech / Power Burn tick,
/// returned to the application layer for canonical XP, loot, reputation, quest
/// credit, achievement criteria, and `DeathState::Corpse` finalization.
#[derive(Debug, Clone)]
pub struct PeriodicCreatureKillLikeCpp {
    pub caster_guid: ObjectGuid,
    pub creature_guid: ObjectGuid,
    pub creature_entry: u32,
    pub move_stop: Option<Vec<u8>>,
}

/// All C++ periodic `AuraType`s (`AuraEffect::CalculatePeriodic`,
/// `SpellAuraEffects.cpp:816-836`).
#[must_use]
pub const fn is_periodic_aura_type_like_cpp(aura_type: i32) -> bool {
    matches!(
        aura_type,
        aura_types::SPELL_AURA_PERIODIC_DAMAGE
            | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT
            | aura_types::SPELL_AURA_PERIODIC_HEAL
            | aura_types::SPELL_AURA_OBS_MOD_HEALTH
            | aura_types::SPELL_AURA_PERIODIC_ENERGIZE
            | aura_types::SPELL_AURA_OBS_MOD_POWER
            | aura_types::SPELL_AURA_PERIODIC_LEECH
            | aura_types::SPELL_AURA_PERIODIC_HEALTH_FUNNEL
            | aura_types::SPELL_AURA_PERIODIC_MANA_LEECH
            | aura_types::SPELL_AURA_POWER_BURN
            | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL
            | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE
    )
}

/// C++ `AuraEffect::CanPeriodicTickCrit` (`SpellAuraEffects.cpp:5905-5914`).
#[must_use]
pub const fn can_periodic_tick_crit_like_cpp(attrs: &[u32; 15]) -> bool {
    (attrs[2] & attributes::SPELL_ATTR2_CANT_CRIT) == 0
        && (attrs[8] & attributes::SPELL_ATTR8_PERIODIC_CAN_CRIT) != 0
}

/// C++ `Unit::IsDamageReducedByArmor` (`Unit.cpp:1614-1621`) combined with
/// `SpellMgr.cpp:3008-3010` (`MECHANIC_BLEED` sets `SPELL_ATTR0_CU_IGNORE_ARMOR`).
#[must_use]
pub const fn is_periodic_damage_reduced_by_armor_like_cpp(
    school_mask: u32,
    mechanic_mask: u64,
) -> bool {
    (school_mask & 0x01) != 0 && (mechanic_mask & (1u64 << MECHANIC_BLEED_LIKE_CPP)) == 0
}

/// C++ `SpellAuraEffects.cpp:5475-5476`:
/// `uint32(ceil(CalculatePct<float, float>(target->GetMaxHealth(), damage)))`.
#[must_use]
pub fn ceil_pct_of_max_health_like_cpp(max_hp: u64, base_pct: i32, stacks: u8) -> u64 {
    let pct = f64::from(base_pct.max(0)) * f64::from(stacks.max(1));
    if max_hp == 0 || pct <= 0.0 {
        return 0;
    }
    ((max_hp as f64) * pct / 100.0).ceil().max(0.0) as u64
}

/// C++ `AuraEffect::HandleObsModPowerAuraTick` (`SpellAuraEffects.cpp:5813`):
/// `std::max(GetAmount(), 0) * target->GetMaxPower(powerType) / 100`.
#[must_use]
pub fn calc_obs_mod_power_gain_like_cpp(base_amount: i32, stacks: u8, max_power: i32) -> i32 {
    let pct = i64::from(base_amount.max(0)).saturating_mul(i64::from(stacks.max(1)));
    let max_p = i64::from(max_power.max(0));
    if pct == 0 || max_p == 0 {
        return 0;
    }
    ((pct.saturating_mul(max_p)) / 100).min(i64::from(i32::MAX)) as i32
}

/// Pure helper implementing C++ `AuraEffect::CalculatePeriodic` haste scaling
/// (`SpellAuraEffects.cpp:851-863`).
#[must_use]
pub fn apply_periodic_haste_to_period_ms_like_cpp(
    base_period_ms: u32,
    attrs: &[u32; 15],
    mod_casting_speed: f32,
    mod_haste: f32,
) -> u32 {
    if base_period_ms == 0 {
        return 0;
    }
    let is_channeled = (attrs[1]
        & (attributes::SPELL_ATTR1_IS_CHANNELLED | attributes::SPELL_ATTR1_IS_SELF_CHANNELLED))
        != 0;
    let factor = if is_channeled
        || (attrs[5] & attributes::SPELL_ATTR5_SPELL_HASTE_AFFECTS_PERIODIC) != 0
    {
        mod_casting_speed
    } else if (attrs[8] & attributes::SPELL_ATTR8_MELEE_HASTE_AFFECTS_PERIODIC) != 0 {
        mod_haste
    } else {
        1.0
    };
    if !factor.is_finite() || factor <= 0.0 {
        return base_period_ms;
    }
    ((base_period_ms as f32) * factor)
        .clamp(1.0, u32::MAX as f32) as u32
}

/// Compute effective periodic tick interval (`SpellAuraEffects.cpp:845-863`):
/// base DB2/amplitude period -> `SpellModOp::Period` (when caster is session
/// player) -> spell/channel (`mod_casting_speed`) or melee (`mod_haste`) haste.
pub(super) fn calculate_effective_period_ms_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    base_period_ms: u32,
    attrs: &[u32; 15],
) -> u32 {
    if base_period_ms == 0 {
        return 0;
    }
    let after_mod = if Some(caster_guid) == host.player_guid() {
        apply_player_spell_mod_like_cpp(
            host,
            spell_id,
            SpellModOp::Period,
            base_period_ms as f32,
        )
        .clamp(1.0, u32::MAX as f32) as u32
    } else {
        base_period_ms
    };
    let (mod_casting_speed, mod_haste) = if Some(caster_guid) == host.player_guid() {
        host.core()
            .canonical_player_snapshot_like_cpp(|player| {
                let d = player.unit().data();
                (d.mod_casting_speed, d.mod_haste)
            })
            .unwrap_or((1.0, 1.0))
    } else if caster_guid.is_creature() {
        host.core()
            .with_represented_creature_like_cpp(caster_guid, |creature| {
                let d = creature.unit().data();
                (d.mod_casting_speed, d.mod_haste)
            })
            .unwrap_or((1.0, 1.0))
    } else {
        (1.0, 1.0)
    };
    apply_periodic_haste_to_period_ms_like_cpp(after_mod, attrs, mod_casting_speed, mod_haste)
}

/// C++ `SpellEffectInfo::CalcValueMultiplier` (`SpellInfo.cpp:624-630`).
pub(super) fn calc_periodic_value_multiplier_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    amplitude: f32,
) -> f32 {
    let base = if amplitude > 0.0 { amplitude } else { 1.0 };
    if Some(caster_guid) == host.player_guid() {
        apply_player_spell_mod_like_cpp(host, spell_id, SpellModOp::Amplitude, base).max(0.0)
    } else {
        base
    }
}

/// Check C++ `UNIT_STATE_ISOLATED` or `IsImmunedToDamage` (`SpellAuraEffects.cpp:5415,
/// 5550, 5649, 5679, 5739, 5802, 5832, 5864`).
pub(super) fn is_target_tick_immune_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    attrs: &[u32; 15],
    harmful: bool,
) -> bool {
    let pierces_immunity = (attrs[0] & attributes::SPELL_ATTR0_NO_IMMUNITIES) != 0
        || (attrs[2] & attributes::SPELL_ATTR2_NO_SCHOOL_IMMUNITIES) != 0;
    let check_unit = |unit: &wow_entities::Unit| -> bool {
        if unit.has_unit_state(UnitState::ISOLATED.bits()) {
            return true;
        }
        harmful
            && !pierces_immunity
            && unit
                .subsystems()
                .auras
                .is_immuned_to_damage_school_like_cpp(school_mask.max(1))
    };
    if target_is_player {
        host.core()
            .canonical_player_snapshot_like_cpp(|player| check_unit(player.unit()))
            .unwrap_or(false)
    } else {
        host.core()
            .with_represented_creature_like_cpp(target_guid, |creature| check_unit(creature.unit()))
            .unwrap_or(false)
    }
}

/// C++ `AuraEffect::SendTickImmune` -> `Unit::SendSpellDamageImmune(target, spellId, true)`
/// (`SpellAuraEffects.cpp:1124-1128`, `Unit.cpp:5453-5461`).
pub(super) fn publish_tick_immune_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    caster_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    spell_id: i32,
) {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return;
    };
    let pkt = SpellOrDamageImmunePkt {
        caster_guid,
        victim_guid,
        spell_id: spell_id_u32,
        is_periodic: true,
    };
    let meta = super::periodic_and_cc::frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
}

/// Compute periodic crit chance (`AuraEffect::GetCritChanceFor`,
/// `SpellAuraEffects.cpp:1107-1110, 5905-5927`) and resolve periodic crit damage
/// (`Unit::SpellCriticalDamageBonus`).
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_periodic_crit_damage_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    attrs: &[u32; 15],
    damage: u32,
) -> (u32, bool) {
    if damage == 0
        || !can_periodic_tick_crit_like_cpp(attrs)
        || Some(caster_guid) != host.player_guid()
    {
        return (damage, false);
    }
    let (crit_chance, caster_crit_damage_mult, victim_crit_damage_taken_pct) =
        compute_player_periodic_crit_context_like_cpp(
            host,
            spell_id,
            caster_guid,
            target_guid,
            target_is_player,
            school_mask,
        );
    if crit_chance <= 0.0
        || !roll_spell_crit_like_cpp(crit_chance, rand::random::<f32>() * 100.0)
    {
        return (damage, false);
    }
    let crit_dmg = spell_critical_damage_bonus_like_cpp(
        damage,
        caster_crit_damage_mult,
        victim_crit_damage_taken_pct,
    );
    (crit_dmg, true)
}

/// Compute periodic crit chance and resolve periodic crit heal
/// (`SpellAuraEffects.cpp:5701-5703`, `Unit::SpellCriticalHealingBonus`).
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_periodic_crit_heal_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    attrs: &[u32; 15],
    heal: u32,
) -> (u32, bool) {
    if heal == 0
        || !can_periodic_tick_crit_like_cpp(attrs)
        || Some(caster_guid) != host.player_guid()
    {
        return (heal, false);
    }
    let (crit_chance, _, _) = compute_player_periodic_crit_context_like_cpp(
        host,
        spell_id,
        caster_guid,
        target_guid,
        target_is_player,
        school_mask,
    );
    if crit_chance <= 0.0
        || !roll_spell_crit_like_cpp(crit_chance, rand::random::<f32>() * 100.0)
    {
        return (heal, false);
    }
    let crit_heal_mult = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .total_aura_multiplier_by_misc_mask_like_cpp(
                    aura_types::SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT,
                    school_mask.max(1),
                )
        })
        .unwrap_or(1.0);
    let crit_heal = spell_critical_healing_bonus_like_cpp(heal, crit_heal_mult);
    (crit_heal, true)
}

fn compute_player_periodic_crit_context_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
) -> (f32, f32, i32) {
    let school_idx = first_school_index_in_mask_like_cpp(school_mask.max(1));
    let stats = host
        .core()
        .canonical_player_effective_combat_stats_like_cpp()
        .unwrap_or_default();
    let base_crit = stats.spell_crit_pct.get(school_idx).copied().unwrap_or(0.0);
    let modded_crit = apply_player_spell_mod_like_cpp(
        host,
        spell_id,
        SpellModOp::CritChance,
        base_crit,
    );
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();
    let class_options = host.hub_ref().catalogs.spell_class_options_store().cloned();
    let (crit_damage_mult, crit_vs_health) = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            let auras = &player.unit().subsystems().auras;
            let mult = auras.total_aura_multiplier_by_misc_mask_like_cpp(
                aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS,
                school_mask.max(1),
            );
            let vs_h = spell_store.as_deref().map_or_else(Vec::new, |store| {
                super::collect_crit_chance_versus_target_health_auras_like_cpp(
                    auras.runtime_applications_like_cpp(),
                    store,
                    difficulties.as_deref(),
                )
            });
            (mult, vs_h)
        })
        .unwrap_or((1.0, Vec::new()));

    let eval_target = |unit: &wow_entities::Unit| -> (f32, i32) {
        let auras = &unit.subsystems().auras;
        let taken_crit = auras.spell_crit_chance_taken_aura_bonus_like_cpp(caster_guid);
        let ability_crit = spell_store.as_deref().map_or(0.0, |store| {
            super::crit_chance_for_caster_with_abilities_like_cpp(
                auras.runtime_applications_like_cpp(),
                store,
                difficulties.as_deref(),
                class_options.as_deref(),
                caster_guid,
                spell_id,
                0,
            )
        });
        let vs_health = super::eval_crit_chance_versus_target_health_like_cpp(
            &crit_vs_health,
            unit.data().health,
            unit.data().max_health,
        );
        let crit_dmg_taken = auras.total_aura_modifier_for_caster_like_cpp(
            aura_types::SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER,
            caster_guid,
        );
        (taken_crit + ability_crit + vs_health, crit_dmg_taken)
    };

    let (target_crit_bonus, victim_crit_dmg_taken) = if target_is_player {
        host.core()
            .canonical_player_snapshot_like_cpp(|p| eval_target(p.unit()))
            .unwrap_or((0.0, 0))
    } else {
        host.core()
            .with_represented_creature_like_cpp(target_guid, |c| eval_target(c.unit()))
            .unwrap_or((0.0, 0))
    };

    (
        (modded_crit + target_crit_bonus).max(0.0),
        crit_damage_mult,
        victim_crit_dmg_taken,
    )
}

/// Apply C++ physical DoT armor mitigation (`Unit::IsDamageReducedByArmor` +
/// `Unit::CalcArmorReducedDamage`, `SpellAuraEffects.cpp:5488-5493`) and AoE
/// avoidance (`Unit::CalculateAOEAvoidance`, `SpellAuraEffects.cpp:5495-5499`).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_periodic_armor_and_aoe_avoidance_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    effect_type: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_is_player: bool,
    difficulty: u8,
    school_mask: u32,
    mechanic_mask: u64,
    attrs: &[u32; 15],
    mut damage: u32,
) -> u32 {
    if damage == 0 {
        return 0;
    }
    let spell_store = host.hub_ref().catalogs.spell_store().cloned();
    let difficulties = host.hub_ref().catalogs.difficulty_store().cloned();

    // 1. Physical armor reduction (bleeds bypass via `MECHANIC_BLEED`).
    if is_periodic_damage_reduced_by_armor_like_cpp(school_mask, mechanic_mask) {
        let caster_level = if Some(caster_guid) == host.player_guid() {
            host.core()
                .canonical_player_snapshot_like_cpp(|p| {
                    p.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8
                })
                .unwrap_or(1)
        } else if caster_guid.is_creature() {
            host.core()
                .with_represented_creature_like_cpp(caster_guid, |c| {
                    c.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8
                })
                .unwrap_or(1)
        } else {
            1
        };
        let target_armor_and_level = if target_is_player {
            host.core().canonical_player_snapshot_like_cpp(|p| {
                (
                    p.effective_combat_stats_like_cpp().armor,
                    p.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                )
            })
        } else {
            host.core()
                .with_represented_creature_like_cpp(target_guid, |c| {
                    (
                        c.combat_log_stats_like_cpp().armor,
                        c.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                    )
                })
        };
        if let Some((victim_armor, victim_level)) = target_armor_and_level
            && victim_armor > 0
        {
            damage = crate::melee_damage::armor_reduced_damage_like_cpp(
                damage,
                caster_level,
                victim_level,
                victim_armor,
                0.0,
                0,
                0.0,
                0.0,
            );
        }
    }

    // 2. AoE avoidance (`SpellAuraEffects.cpp:5495-5499`).
    let ignore_taken = (attrs[4] & attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS) != 0;
    let is_area_effect = spell_effect_types::is_unit_area_aura_effect_like_cpp(effect_type)
        || effect_type == spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA
        || (attrs[5] & attributes::SPELL_ATTR5_TREAT_AS_AREA_EFFECT) != 0
        || (attrs[7] & attributes::SPELL_ATTR7_TREAT_AS_NPC_AOE) != 0
        || super::spell_is_area_of_effect_like_cpp(
            spell_store.as_deref(),
            spell_id,
            difficulty,
            difficulties.as_deref(),
        );
    if !ignore_taken && is_area_effect && damage > 0 {
        let npc_caster = !caster_guid.is_player()
            || (attrs[7] & attributes::SPELL_ATTR7_TREAT_AS_NPC_AOE) != 0;
        let aoe_mult = if target_is_player {
            host.core()
                .canonical_player_snapshot_like_cpp(|p| {
                    super::victim_aoe_damage_avoidance_multiplier_like_cpp(
                        &p.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        school_mask,
                        npc_caster,
                    )
                })
                .unwrap_or(1.0)
        } else {
            host.core()
                .with_represented_creature_like_cpp(target_guid, |c| {
                    super::victim_aoe_damage_avoidance_multiplier_like_cpp(
                        &c.unit().subsystems().auras,
                        spell_store.as_deref(),
                        difficulties.as_deref(),
                        school_mask,
                        npc_caster,
                    )
                })
                .unwrap_or(1.0)
        };
        if (aoe_mult - 1.0).abs() > 1e-5 {
            damage = ((damage as f32) * aoe_mult).clamp(0.0, u32::MAX as f32) as u32;
        }
    }

    damage
}
