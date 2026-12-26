// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Hunter `SpellScript` and `AuraScript` implementations ported 1:1 from
//! C++ 3.4.3 `src/server/scripts/Spells/spell_hunter.cpp` (`AddSC_hunter_spell_scripts`,
//! all 25 `spell_hun_*` classes and `ScriptName` bindings).

mod hunter_1;
mod hunter_2;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 25 exact `ScriptName` bindings from C++ `AddSC_hunter_spell_scripts()`
/// (`spell_hunter.cpp:782-809`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_hun_a_murder_of_crows",
    "spell_hun_aspect_cheetah",
    "spell_hun_cobra_sting",
    "spell_hun_exhilaration",
    "spell_hun_explosive_shot",
    "spell_hun_hunting_party",
    "spell_hun_last_stand_pet",
    "spell_hun_latent_poison_damage",
    "spell_hun_latent_poison_trigger",
    "spell_hun_latent_poison_injectors_damage",
    "spell_hun_latent_poison_injectors_trigger",
    "spell_hun_masters_call",
    "spell_hun_misdirection",
    "spell_hun_misdirection_proc",
    "spell_hun_multi_shot",
    "spell_hun_pet_heart_of_the_phoenix",
    "spell_hun_posthaste",
    "spell_hun_rapid_fire",
    "spell_hun_rapid_fire_damage",
    "spell_hun_roar_of_sacrifice",
    "spell_hun_scatter_shot",
    "spell_hun_steady_shot",
    "spell_hun_tame_beast",
    "spell_hun_t9_4p_bonus",
    "spell_hun_t29_2p_marksmanship_bonus",
];

// ── Exact C++ `HunterSpells` constants (`spell_hunter.cpp:33-64`) ────────────
pub(super) const SPELL_HUNTER_A_MURDER_OF_CROWS_DAMAGE: u32 = 131_900;
pub(super) const SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_1: u32 = 131_637;
pub(super) const SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_2: u32 = 131_951;
pub(super) const SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_3: u32 = 131_952;
pub(super) const SPELL_HUNTER_ASPECT_CHEETAH_SLOW: u32 = 186_258;
pub(super) const SPELL_HUNTER_EXHILARATION: u32 = 109_304;
pub(super) const SPELL_HUNTER_EXHILARATION_PET: u32 = 128_594;
pub(super) const SPELL_HUNTER_EXHILARATION_R2: u32 = 231_546;
pub(super) const SPELL_HUNTER_EXPLOSIVE_SHOT_DAMAGE: u32 = 212_680;
pub(super) const SPELL_HUNTER_LATENT_POISON_STACK: u32 = 378_015;
pub(super) const SPELL_HUNTER_LATENT_POISON_DAMAGE: u32 = 378_016;
pub(super) const SPELL_HUNTER_LATENT_POISON_INJECTORS_STACK: u32 = 336_903;
pub(super) const SPELL_HUNTER_LATENT_POISON_INJECTORS_DAMAGE: u32 = 336_904;
pub(super) const SPELL_HUNTER_LONE_WOLF: u32 = 155_228;
pub(super) const SPELL_HUNTER_MASTERS_CALL_TRIGGERED: u32 = 62_305;
pub(super) const SPELL_HUNTER_MISDIRECTION: u32 = 34_477;
pub(super) const SPELL_HUNTER_MISDIRECTION_PROC: u32 = 35_079;
pub(super) const SPELL_HUNTER_MULTI_SHOT_FOCUS: u32 = 213_363;
pub(super) const SPELL_HUNTER_PET_LAST_STAND_TRIGGERED: u32 = 53_479;
pub(super) const SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_TRIGGERED: u32 = 54_114;
pub(super) const SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_DEBUFF: u32 = 55_711;
pub(super) const SPELL_HUNTER_POSTHASTE_INCREASE_SPEED: u32 = 118_922;
pub(super) const SPELL_HUNTER_POSTHASTE_TALENT: u32 = 109_215;
pub(super) const SPELL_HUNTER_RAPID_FIRE_DAMAGE: u32 = 257_045;
pub(super) const SPELL_HUNTER_RAPID_FIRE_ENERGIZE: u32 = 263_585;
pub(super) const SPELL_HUNTER_STEADY_SHOT_FOCUS: u32 = 77_443;
pub(super) const SPELL_HUNTER_T9_4P_GREATNESS: u32 = 68_130;
pub(super) const SPELL_HUNTER_T29_2P_MARKSMANSHIP_DAMAGE: u32 = 394_371;
pub(super) const SPELL_ROAR_OF_SACRIFICE_TRIGGERED: u32 = 67_481;

/// Marksmanship Hunter specialization passive spell (`ChrSpecialization::HunterMarksmanship = 254`).
pub(super) const SPELL_HUNTER_MARKSMANSHIP_SPEC: u32 = 137_016;

/// Exact C++ `spell_hun_tame_beast::CallPetSpellIds[MAX_ACTIVE_PETS]` (`spell_hunter.cpp:651-658`).
pub(super) const CALL_PET_SPELL_IDS: [u32; 5] = [883, 83_242, 83_243, 83_244, 83_245];

/// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-71`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_INTERRUPT: u8 = 2;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;
pub(super) const AURA_REMOVE_BY_DEATH: u8 = 6;

/// Default 3.4.3 Roar of Sacrifice (`53480`) Effect 1 damage-transfer percentage.
pub(super) const ROAR_OF_SACRIFICE_DEFAULT_PCT: i32 = 20;

/// Default tick count for T29 2P Marksmanship periodic damage (`394371`: 6000ms / 2000ms = 3 ticks).
pub(super) const T29_2P_MARKSMANSHIP_DEFAULT_TICKS: u32 = 3;

/// Runtime scratch bit set by `spell_hun_misdirection` / `spell_hun_misdirection_proc`
/// on `AfterEffectRemove` when `ThreatManager::UnregisterRedirectThreat(34477)` runs.
pub(crate) const MISDIRECTION_REDIRECT_CLEARED_FLAG: u32 = 1 << 0;

/// Per-cast scratch bit set by `spell_hun_scatter_shot` (`37506`) on `EffectHitTarget`
/// to signal Auto Shot interruption and `AttackStop` + `SendAttackSwingCancelAttack`.
pub(crate) const SCATTER_SHOT_CANCEL_ATTACK_FLAG: u32 = 1 << 0;

/// Register all 25 Hunter spell and aura scripts into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    hunter_1::register(reg);
    hunter_2::register(reg);
}

/// C++ `roll_chance_i(int chance)` (`Random.h:59-62`): `chance > irand(0, 99)`.
pub(super) fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0..100)
}

/// Exact integer equivalent of C++ `CalculatePct(uint64 base, int32 pct)`.
pub(super) fn calculate_pct_u64(base: u64, pct: i32) -> i32 {
    let scaled = (i128::from(base) * i128::from(pct)) / 100;
    i32::try_from(scaled.clamp(i128::from(i32::MIN), i128::from(i32::MAX))).unwrap_or(0)
}

/// Exact integer equivalent of C++ `CalculatePct(uint32 base, int32 pct)`.
pub(super) fn calculate_pct_u32(base: u32, pct: i32) -> i32 {
    let scaled = (i64::from(base) * i64::from(pct)) / 100;
    i32::try_from(scaled.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

/// Emit a triggered `CastSpell` action from an `AuraScript` hook.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// Emit a triggered `CastSpell` action with explicit `BP0` from an `AuraScript` hook.
pub(super) fn aura_cast_triggered_with_bp0(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// Emit a triggered `CastSpell` action with explicit `BP0` from a `SpellScript` hook.
pub(super) fn spell_cast_triggered_with_bp0(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
    original_caster: Option<ObjectGuid>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
}
