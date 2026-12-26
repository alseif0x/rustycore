// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warrior `SpellScript` and `AuraScript` implementations ported 1:1 from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_warrior.cpp`
//! (`AddSC_warrior_spell_scripts`, all 27 `spell_warr_*` bindings).
//!
//! Reference-only C++ enum IDs unused by handlers (`SPELL_WARRIOR_CHARGE = 34846`,
//! `SPELL_WARRIOR_STRATEGIST = 384041`) are omitted as constants to maintain zero
//! dead code.

mod warrior_1;
mod warrior_2;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::{
    ScriptActionLikeCpp, ScriptBindingLikeCpp, SpellScriptRegistryLikeCpp,
    UnitScriptSnapshotLikeCpp,
};

// Exact spell IDs from `enum WarriorSpells` and `enum WarriorMisc` in `spell_warrior.cpp`.
pub(crate) const SPELL_WARRIOR_BLADESTORM_PERIODIC_WHIRLWIND: u32 = 50_622;
pub(crate) const SPELL_WARRIOR_BLOODTHIRST_HEAL: u32 = 117_313;
pub(crate) const SPELL_WARRIOR_CHARGE_EFFECT: u32 = 218_104;
pub(crate) const SPELL_WARRIOR_CHARGE_EFFECT_BLAZING_TRAIL: u32 = 198_337;
pub(crate) const SPELL_WARRIOR_CHARGE_PAUSE_RAGE_DECAY: u32 = 109_128;
pub(crate) const SPELL_WARRIOR_CHARGE_ROOT_EFFECT: u32 = 105_771;
pub(crate) const SPELL_WARRIOR_CHARGE_SLOW_EFFECT: u32 = 236_027;
pub(crate) const SPELL_WARRIOR_COLOSSUS_SMASH: u32 = 167_105;
pub(crate) const SPELL_WARRIOR_COLOSSUS_SMASH_AURA: u32 = 208_086;
pub(crate) const SPELL_WARRIOR_CRITICAL_THINKING_ENERGIZE: u32 = 392_776;
pub(crate) const SPELL_WARRIOR_EXECUTE: u32 = 20_647;
pub(crate) const SPELL_WARRIOR_FUELED_BY_VIOLENCE_HEAL: u32 = 383_104;
pub(crate) const SPELL_WARRIOR_GLYPH_OF_THE_BLAZING_TRAIL: u32 = 123_779;
pub(crate) const SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP: u32 = 159_708;
pub(crate) const SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP_BUFF: u32 = 133_278;
pub(crate) const SPELL_WARRIOR_HEROIC_LEAP_JUMP: u32 = 178_368;
pub(crate) const SPELL_WARRIOR_IGNORE_PAIN: u32 = 190_456;
pub(crate) const SPELL_WARRIOR_IN_FOR_THE_KILL: u32 = 248_621;
pub(crate) const SPELL_WARRIOR_IN_FOR_THE_KILL_HASTE: u32 = 248_622;
pub(crate) const SPELL_WARRIOR_IMPENDING_VICTORY: u32 = 202_168;
pub(crate) const SPELL_WARRIOR_IMPENDING_VICTORY_HEAL: u32 = 202_166;
pub(crate) const SPELL_WARRIOR_IMPROVED_HEROIC_LEAP: u32 = 157_449;
pub(crate) const SPELL_WARRIOR_MORTAL_STRIKE: u32 = 12_294;
pub(crate) const SPELL_WARRIOR_MORTAL_WOUNDS: u32 = 213_667;
pub(crate) const SPELL_WARRIOR_RALLYING_CRY: u32 = 97_463;
pub(crate) const SPELL_WARRIOR_SHIELD_BLOCK_AURA: u32 = 132_404;
pub(crate) const SPELL_WARRIOR_SHIELD_CHARGE_EFFECT: u32 = 385_953;
pub(crate) const SPELL_WARRIOR_SHIELD_SLAM: u32 = 23_922;
pub(crate) const SPELL_WARRIOR_SHIELD_SLAM_MARKER: u32 = 224_324;
pub(crate) const SPELL_WARRIOR_SHOCKWAVE: u32 = 46_968;
pub(crate) const SPELL_WARRIOR_SHOCKWAVE_STUN: u32 = 132_168;
pub(crate) const SPELL_WARRIOR_STOICISM: u32 = 70_845;
pub(crate) const SPELL_WARRIOR_STORM_BOLT_STUN: u32 = 132_169;
pub(crate) const SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1: u32 = 12_723;
pub(crate) const SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_2: u32 = 26_654;
pub(crate) const SPELL_WARRIOR_TAUNT: u32 = 355;
pub(crate) const SPELL_WARRIOR_TRAUMA_EFFECT: u32 = 215_537;
pub(crate) const SPELL_WARRIOR_VICTORIOUS: u32 = 32_216;
pub(crate) const SPELL_WARRIOR_VICTORY_RUSH_HEAL: u32 = 118_779;

pub(crate) const SPELL_VISUAL_BLAZING_CHARGE: u32 = 26_423;

/// C++ `TRIGGERED_IGNORE_CAST_IN_PROGRESS` (`SpellDefines.h:247`).
pub(crate) const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(crate) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

/// C++ `CalculatePct(uint32 base, int32 pct)` truncated toward zero.
pub(super) fn calculate_pct_u32(base: u32, pct: i32) -> u32 {
    if pct <= 0 || base == 0 {
        return 0;
    }
    ((u64::from(base) * (pct as u64)) / 100).min(u64::from(u32::MAX)) as u32
}

/// C++ `CalculatePct(int32 base, int32 pct)` truncated toward zero.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    ((i64::from(base) * i64::from(pct)) / 100).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
        as i32
}

/// C++ `int32(Unit::CountPctFromMaxHealth(pct))`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    let val = crate::count_pct_from_max_health_like_cpp(max_health, pct);
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// C++ `Unit::HealthBelowPct(pct)` (`Unit.h:761`).
pub(super) fn health_below_pct(unit: &UnitScriptSnapshotLikeCpp, pct: i32) -> bool {
    unit.health < crate::count_pct_from_max_health_like_cpp(unit.max_health, pct)
}

/// C++ `Unit::HealthBelowPctDamaged(pct, damage)` (`Unit.h:762`).
pub(super) fn health_below_pct_damaged(
    unit: &UnitScriptSnapshotLikeCpp,
    pct: i32,
    damage: u32,
) -> bool {
    let threshold = crate::count_pct_from_max_health_like_cpp(unit.max_health, pct);
    let remaining = i128::from(unit.health) - i128::from(damage);
    remaining < i128::from(threshold)
}

/// C++ `roll_chance_i(int chance)`: `chance > irand(0, 99)`.
pub(super) fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0_i32..100_i32)
}

/// Build a triggered `CastSpell` action with an explicit `SPELLVALUE_BASE_POINT0` override.
pub(super) fn cast_triggered_bp0(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Build a `CastSpell` action with explicit `TriggerCastFlags`.
pub(super) fn cast_with_flags(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Build a triggered destination-targeted `CastSpell` action.
pub(super) fn cast_triggered_dest(
    caster: ObjectGuid,
    dest: (f32, f32, f32),
    spell_id: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target: ObjectGuid::EMPTY,
        spell_id,
        dest: Some(dest),
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Build an aura-triggered `CastSpell` action (`CastSpellExtraArgs(aurEff)`).
pub(super) fn cast_triggered_from_aura(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggering_aura_spell_id: u32,
    bp0: Option<i32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id: Some(triggering_aura_spell_id),
        cast_item_guid: None,
    }
}

/// Complete table of all 27 `ScriptName` -> binding entries from `AddSC_warrior_spell_scripts()`.
const WARRIOR_ENTRIES: [(&str, ScriptBindingLikeCpp); 27] = [
    ("spell_warr_bloodthirst", warrior_1::BINDING_BLOODTHIRST),
    (
        "spell_warr_brutal_vitality",
        warrior_1::BINDING_BRUTAL_VITALITY,
    ),
    ("spell_warr_charge", warrior_1::BINDING_CHARGE),
    (
        "spell_warr_charge_drop_fire_periodic",
        warrior_1::BINDING_CHARGE_DROP_FIRE_PERIODIC,
    ),
    ("spell_warr_charge_effect", warrior_1::BINDING_CHARGE_EFFECT),
    (
        "spell_warr_colossus_smash",
        warrior_1::BINDING_COLOSSUS_SMASH,
    ),
    (
        "spell_warr_critical_thinking",
        warrior_1::BINDING_CRITICAL_THINKING,
    ),
    ("spell_warr_devastator", warrior_1::BINDING_DEVASTATOR),
    (
        "spell_warr_fueled_by_violence",
        warrior_1::BINDING_FUELED_BY_VIOLENCE,
    ),
    ("spell_warr_heroic_leap", warrior_1::BINDING_HEROIC_LEAP),
    (
        "spell_warr_heroic_leap_jump",
        warrior_1::BINDING_HEROIC_LEAP_JUMP,
    ),
    (
        "spell_warr_impending_victory",
        warrior_1::BINDING_IMPENDING_VICTORY,
    ),
    (
        "spell_warr_intimidating_shout",
        warrior_1::BINDING_INTIMIDATING_SHOUT,
    ),
    (
        "spell_warr_item_t10_prot_4p_bonus",
        warrior_1::BINDING_ITEM_T10_PROT_4P_BONUS,
    ),
    ("spell_warr_mortal_strike", warrior_2::BINDING_MORTAL_STRIKE),
    ("spell_warr_rallying_cry", warrior_2::BINDING_RALLYING_CRY),
    ("spell_warr_shield_block", warrior_2::BINDING_SHIELD_BLOCK),
    ("spell_warr_shield_charge", warrior_2::BINDING_SHIELD_CHARGE),
    ("spell_warr_shockwave", warrior_2::BINDING_SHOCKWAVE),
    ("spell_warr_storm_bolt", warrior_2::BINDING_STORM_BOLT),
    ("spell_warr_strategist", warrior_2::BINDING_STRATEGIST),
    ("spell_warr_sudden_death", warrior_2::BINDING_SUDDEN_DEATH),
    (
        "spell_warr_sweeping_strikes",
        warrior_2::BINDING_SWEEPING_STRIKES,
    ),
    ("spell_warr_trauma", warrior_2::BINDING_TRAUMA),
    (
        "spell_warr_t3_prot_8p_bonus",
        warrior_2::BINDING_T3_PROT_8P_BONUS,
    ),
    (
        "spell_warr_victorious_state",
        warrior_2::BINDING_VICTORIOUS_STATE,
    ),
    ("spell_warr_victory_rush", warrior_2::BINDING_VICTORY_RUSH),
];

const fn extract_names<const N: usize>(
    entries: &[(&'static str, ScriptBindingLikeCpp); N],
) -> [&'static str; N] {
    let mut out = [""; N];
    let mut idx = 0;
    while idx < N {
        out[idx] = entries[idx].0;
        idx += 1;
    }
    out
}

const SCRIPT_NAMES_ARRAY: [&str; 27] = extract_names(&WARRIOR_ENTRIES);

/// All 27 exact `ScriptName` registrations from `AddSC_warrior_spell_scripts()`.
pub(crate) const SCRIPT_NAMES: &[&str] = &SCRIPT_NAMES_ARRAY;

/// Register all 27 Warrior spell and aura scripts into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    for (&name, &(_, binding)) in SCRIPT_NAMES.iter().zip(WARRIOR_ENTRIES.iter()) {
        match (binding.spell, binding.aura) {
            (Some(spell), None) => reg.register_spell_script_with_args(name, spell, binding.args),
            (None, Some(aura)) => reg.register_aura_script_with_args(name, aura, binding.args),
            (Some(spell), Some(aura)) => {
                reg.register_spell_and_aura_script_with_args(name, spell, aura, binding.args);
            }
            (None, None) => {}
        }
    }
}
