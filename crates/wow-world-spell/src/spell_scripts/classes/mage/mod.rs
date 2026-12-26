// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mage `SpellScript` + `AuraScript` implementations faithfully ported from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_mage.cpp`
//! (`AddSC_mage_spell_scripts`, all 44 exact `SpellScript`/`AuraScript`
//! `ScriptName` registrations across 47 C++ classes; `areatrigger_mage_blizzard`
//! is handled separately by the `AreaTrigger` wave).
//!
//! Reference-only C++ `enum MageSpells` entries unused directly by script
//! handlers (`SPELL_MAGE_ARCANE_BARRAGE_R3 = 321526`,
//! `SPELL_MAGE_ARCANE_BARRAGE_ENERGIZE = 321529`,
//! `SPELL_MAGE_BLIZZARD_DAMAGE = 190357`, `SPELL_MAGE_FIRE_BLAST = 108853`,
//! `SPELL_MAGE_RING_OF_FROST_SUMMON = 113724`,
//! `SPELL_PET_NETHERWINDS_FATIGUED = 160455`) are omitted as constants to keep
//! zero `dead_code` warnings.

mod mage_1;
mod mage_2;
mod mage_3;

#[cfg(test)]
pub(crate) use mage_1::CONJURE_REFRESHMENT_IN_GROUP_FLAG;
#[cfg(test)]
pub(crate) use mage_3::ring_of_frost_target_eligible;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp};
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// Shared C++ `enum MageSpells` constants (`spell_mage.cpp:37-99`).
pub(super) const SPELL_MAGE_ALTER_TIME_AURA: u32 = 110_909;
pub(super) const SPELL_MAGE_ALTER_TIME_VISUAL: u32 = 347_402;
pub(super) const SPELL_MAGE_ARCANE_ALTER_TIME_AURA: u32 = 342_246;
pub(super) const SPELL_MAGE_ARCANE_CHARGE: u32 = 36_032;
pub(super) const SPELL_MAGE_ARCANE_MAGE: u32 = 137_021;
pub(super) const SPELL_MAGE_BLAZING_BARRIER_TRIGGER: u32 = 235_314;
pub(super) const SPELL_MAGE_BLINK: u32 = 1953;
pub(super) const SPELL_MAGE_BLIZZARD_SLOW: u32 = 12_486;
pub(super) const SPELL_MAGE_CAUTERIZE_DOT: u32 = 87_023;
pub(super) const SPELL_MAGE_CAUTERIZED: u32 = 87_024;
pub(super) const SPELL_MAGE_CHILLED: u32 = 205_708;
pub(super) const SPELL_MAGE_COMET_STORM_DAMAGE: u32 = 153_596;
pub(super) const SPELL_MAGE_COMET_STORM_VISUAL: u32 = 228_601;
pub(super) const SPELL_MAGE_CONE_OF_COLD: u32 = 120;
pub(super) const SPELL_MAGE_CONE_OF_COLD_SLOW: u32 = 212_792;
pub(super) const SPELL_MAGE_CONJURE_REFRESHMENT: u32 = 116_136;
pub(super) const SPELL_MAGE_CONJURE_REFRESHMENT_TABLE: u32 = 167_145;
pub(super) const SPELL_MAGE_DRAGONHAWK_FORM: u32 = 32_818;
pub(super) const SPELL_MAGE_ETHEREAL_BLINK: u32 = 410_939;
pub(super) const SPELL_MAGE_EVERWARM_SOCKS: u32 = 320_913;
pub(super) const SPELL_MAGE_FEEL_THE_BURN: u32 = 383_391;
pub(super) const SPELL_MAGE_FINGERS_OF_FROST: u32 = 44_544;
pub(super) const SPELL_MAGE_FLURRY_DAMAGE: u32 = 228_596;
pub(super) const SPELL_MAGE_FIRESTARTER: u32 = 205_026;
pub(super) const SPELL_MAGE_FROST_NOVA: u32 = 122;
pub(super) const SPELL_MAGE_GIRAFFE_FORM: u32 = 32_816;
pub(super) const SPELL_MAGE_ICE_BARRIER: u32 = 11_426;
pub(super) const SPELL_MAGE_ICE_BLOCK: u32 = 45_438;
pub(super) const SPELL_MAGE_IGNITE: u32 = 12_654;
pub(super) const SPELL_MAGE_INCANTERS_FLOW: u32 = 116_267;
pub(super) const SPELL_MAGE_LIVING_BOMB_EXPLOSION: u32 = 44_461;
pub(super) const SPELL_MAGE_LIVING_BOMB_PERIODIC: u32 = 217_694;
pub(super) const SPELL_MAGE_MANA_SURGE: u32 = 37_445;
pub(super) const SPELL_MAGE_MASTER_OF_TIME: u32 = 342_249;
pub(super) const SPELL_MAGE_RADIANT_SPARK_PROC_BLOCKER: u32 = 376_105;
pub(super) const SPELL_MAGE_RAY_OF_FROST_BONUS: u32 = 208_141;
pub(super) const SPELL_MAGE_RAY_OF_FROST_FINGERS_OF_FROST: u32 = 269_748;
pub(super) const SPELL_MAGE_REVERBERATE: u32 = 281_482;
pub(super) const SPELL_MAGE_RING_OF_FROST_DUMMY: u32 = 91_264;
pub(super) const SPELL_MAGE_RING_OF_FROST_FREEZE: u32 = 82_691;
pub(super) const SPELL_MAGE_SERPENT_FORM: u32 = 32_817;
pub(super) const SPELL_MAGE_SHEEP_FORM: u32 = 32_820;
pub(super) const SPELL_MAGE_SHIMMER: u32 = 212_653;
pub(super) const SPELL_MAGE_SLOW: u32 = 31_589;
pub(super) const SPELL_MAGE_SQUIRREL_FORM: u32 = 32_813;
pub(super) const SPELL_MAGE_SUPERNOVA: u32 = 157_980;
pub(super) const SPELL_MAGE_WORGEN_FORM: u32 = 32_819;
pub(super) const SPELL_MAGE_ICE_LANCE_TRIGGER: u32 = 228_598;
pub(super) const SPELL_MAGE_THERMAL_VOID: u32 = 155_149;
pub(super) const SPELL_MAGE_ICY_VEINS: u32 = 12_472;
pub(super) const SPELL_MAGE_CHAIN_REACTION_DUMMY: u32 = 278_309;
pub(super) const SPELL_MAGE_CHAIN_REACTION: u32 = 278_310;
pub(super) const SPELL_MAGE_TOUCH_OF_THE_MAGI_EXPLODE: u32 = 210_833;
pub(super) const SPELL_MAGE_WINTERS_CHILL: u32 = 228_358;

/// C++ `TRIGGERED_IGNORE_CAST_IN_PROGRESS` (`SpellDefines.h:247`).
pub(super) const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_EXPIRE` (`SpellAuraDefines.h:70`).
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

/// Runtime-state flag bit marking a stored pre-blink origin for
/// `spell_mage_ethereal_blink` -> `spell_mage_ethereal_blink_triggered`.
pub(super) const ETHEREAL_BLINK_SRC_SET_FLAG: u32 = 1 << 0;

/// All 44 exact `SpellScript`/`AuraScript` `ScriptName` values registered by
/// C++ `AddSC_mage_spell_scripts()` (`spell_mage.cpp:1504-1551`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_mage_alter_time_aura",
    "spell_mage_alter_time_active",
    "spell_mage_arcane_barrage",
    "spell_mage_arcane_charge_clear",
    "spell_mage_arcane_explosion",
    "spell_mage_blazing_barrier",
    "spell_mage_blizzard_damage",
    "spell_mage_burning_determination",
    "spell_mage_cauterize",
    "spell_mage_cold_snap",
    "spell_mage_comet_storm",
    "spell_mage_comet_storm_damage",
    "spell_mage_cone_of_cold",
    "spell_mage_conjure_refreshment",
    "spell_mage_ethereal_blink",
    "spell_mage_ethereal_blink_triggered",
    "spell_mage_feel_the_burn",
    "spell_mage_fingers_of_frost",
    "spell_mage_firestarter",
    "spell_mage_firestarter_dots",
    "spell_mage_flame_on",
    "spell_mage_flurry",
    "spell_mage_flurry_damage",
    "spell_mage_frostbolt",
    "spell_mage_hyper_impact",
    "spell_mage_ice_barrier",
    "spell_mage_ice_block",
    "spell_mage_ice_lance",
    "spell_mage_ice_lance_damage",
    "spell_mage_ignite",
    "spell_mage_imp_mana_gems",
    "spell_mage_incanters_flow",
    "spell_mage_living_bomb",
    "spell_mage_living_bomb_explosion",
    "spell_mage_living_bomb_periodic",
    "spell_mage_polymorph_visual",
    "spell_mage_prismatic_barrier",
    "spell_mage_radiant_spark",
    "spell_mage_ray_of_frost",
    "spell_mage_ring_of_frost",
    "spell_mage_ring_of_frost_freeze",
    "spell_mage_supernova",
    "spell_mage_touch_of_the_magi_aura",
    "spell_mage_water_elemental_freeze",
];

/// Register all 44 Mage `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    mage_1::register(reg);
    mage_2::register(reg);
    mage_3::register(reg);
}

/// Extract a non-empty [`ObjectGuid`] from an optional unit snapshot so callers
/// never hold a borrow of `ctx.target` across `ctx.push_action(...)`.
pub(super) fn non_empty_target_guid(
    target: Option<&UnitScriptSnapshotLikeCpp>,
) -> Option<ObjectGuid> {
    target.map(|t| t.guid).filter(|g| !g.is_empty())
}

/// Integer-safe C++ `CalculatePct(int32 base, int32 pct)`.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Integer-safe C++ `CalculatePct(uint32 base, int32 pct)`.
pub(super) fn calculate_pct_u32(base: u32, pct: i32) -> u32 {
    if pct <= 0 || base == 0 {
        return 0;
    }
    let prod = u64::from(base).saturating_mul(u64::from(pct.unsigned_abs())) / 100;
    u32::try_from(prod).unwrap_or(u32::MAX)
}

/// Integer-safe C++ `Unit::CountPctFromMaxHealth(pct)` returning `u64`.
pub(super) fn count_pct_from_max_health_u64(max_health: u64, pct: i32) -> u64 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let val = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    u64::try_from(val).unwrap_or(u64::MAX)
}

/// Integer-safe C++ `int32(Unit::CountPctFromMaxHealth(pct))`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    let val = count_pct_from_max_health_u64(max_health, pct);
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// C++ `roll_chance_i(int chance)` (`Random.h:59-62`): `chance > irand(0, 99)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0..100) < chance
}

/// Canonical runtime-state caster key for self-owned Mage auras (normalizes an
/// empty `caster_guid` to `ctx.owner.guid` so all hooks hit the same slot).
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Standard `TRIGGERED_FULL_MASK` cast with no destination or base-point overrides.
pub(super) fn cast_triggered(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Triggered cast with explicit base-point overrides and optional triggering aura ID.
pub(super) fn cast_triggered_bp(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp: [Option<i32>; 3],
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp,
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Cast with explicit destination, trigger flags, and optional triggering aura ID.
pub(super) fn cast_with_dest_flags(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    dest: Option<(f32, f32, f32)>,
    triggered_flags: u32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}
