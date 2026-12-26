// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warlock `SpellScript` and `AuraScript` implementations ported 1:1 from
//! C++ 3.4.3 `spell_warlock.cpp` (`33` classes, `33` `ScriptName`s).

mod warlock_1;
mod warlock_2;

use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::AuraScriptCtxLikeCpp;
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// `enum WarlockSpells` (`spell_warlock.cpp:37-73`).
pub(super) const SPELL_WARLOCK_CREATE_HEALTHSTONE: u32 = 23_517;
pub(super) const SPELL_WARLOCK_DEMONIC_CIRCLE_ALLOW_CAST: u32 = 62_388;
pub(super) const SPELL_WARLOCK_DEMONIC_CIRCLE_SUMMON: u32 = 48_018;
#[allow(dead_code)]
pub(super) const SPELL_WARLOCK_DEMONIC_CIRCLE_TELEPORT: u32 = 48_020;
pub(super) const SPELL_WARLOCK_DEVOUR_MAGIC_HEAL: u32 = 19_658;
pub(super) const SPELL_WARLOCK_DRAIN_SOUL_ENERGIZE: u32 = 205_292;
pub(super) const SPELL_WARLOCK_GLYPH_OF_DEMON_TRAINING: u32 = 56_249;
pub(super) const SPELL_WARLOCK_GLYPH_OF_SOUL_SWAP: u32 = 56_226;
pub(super) const SPELL_WARLOCK_GLYPH_OF_SUCCUBUS: u32 = 56_250;
pub(super) const SPELL_WARLOCK_IMMOLATE_PERIODIC: u32 = 157_736;
pub(super) const SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R1: u32 = 60_955;
pub(super) const SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_BUFF_R2: u32 = 60_956;
pub(super) const SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R1: u32 = 18_703;
pub(super) const SPELL_WARLOCK_IMPROVED_HEALTH_FUNNEL_R2: u32 = 18_704;
pub(super) const SPELL_WARLOCK_RAIN_OF_FIRE: u32 = 5_740;
pub(super) const SPELL_WARLOCK_RAIN_OF_FIRE_DAMAGE: u32 = 42_223;
pub(super) const SPELL_WARLOCK_SEED_OF_CORRUPTION_DAMAGE: u32 = 27_285;
pub(super) const SPELL_WARLOCK_SEED_OF_CORRUPTION_GENERIC: u32 = 32_865;
pub(super) const SPELL_WARLOCK_SHADOW_BOLT_ENERGIZE: u32 = 194_192;
pub(super) const SPELL_WARLOCK_SOULSHATTER_EFFECT: u32 = 32_835;
pub(super) const SPELL_WARLOCK_SOUL_SWAP_CD_MARKER: u32 = 94_229;
pub(super) const SPELL_WARLOCK_SOUL_SWAP_OVERRIDE: u32 = 86_211;
pub(super) const SPELL_WARLOCK_SOUL_SWAP_MOD_COST: u32 = 92_794;
pub(super) const SPELL_WARLOCK_SOUL_SWAP_DOT_MARKER: u32 = 92_795;
pub(super) const SPELL_WARLOCK_UNSTABLE_AFFLICTION: u32 = 30_108;
pub(super) const SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL: u32 = 31_117;
pub(super) const SPELL_WARLOCK_SHADOWFLAME: u32 = 37_378;
pub(super) const SPELL_WARLOCK_FLAMESHADOW: u32 = 37_379;
pub(super) const SPELL_WARLOCK_SUMMON_SUCCUBUS: u32 = 712;
pub(super) const SPELL_WARLOCK_SUMMON_INCUBUS: u32 = 365_349;
#[allow(dead_code)]
pub(super) const SPELL_WARLOCK_STRENGTHEN_PACT_SUCCUBUS: u32 = 366_323;
#[allow(dead_code)]
pub(super) const SPELL_WARLOCK_STRENGTHEN_PACT_INCUBUS: u32 = 366_325;
pub(super) const SPELL_WARLOCK_SUCCUBUS_PACT: u32 = 365_360;
pub(super) const SPELL_WARLOCK_INCUBUS_PACT: u32 = 365_355;

// `enum MiscSpells` (`spell_warlock.cpp:75-79`) and shared C++ definitions.
#[allow(dead_code)]
pub(super) const SPELL_GEN_REPLENISHMENT: u32 = 57_669;
pub(super) const SPELL_PRIEST_SHADOW_WORD_DEATH: u32 = 32_409;
/// `PetDefines.h:131` (`PET_SUMMONING_DISORIENTATION`).
pub(super) const PET_SUMMONING_DISORIENTATION: u32 = 32_752;
/// `TemporarySummon.h:29` (`PET_SUCCUBUS`).
pub(super) const PET_ENTRY_SUCCUBUS: u32 = 1_863;
/// `TemporarySummon.h:32` (`PET_INCUBUS`).
pub(super) const PET_ENTRY_INCUBUS: u32 = 184_600;
/// Generic `SPELL_EFFECT_DISMISS_PET` spell used to unsummon an active Sayaad.
pub(super) const SPELL_DISMISS_PET: u32 = 2_641;
/// `SharedDefines.h:1946` (`SPELL_CUSTOM_ERROR_YOU_DONT_HAVE_ENOUGH_HEALTH`).
pub(super) const SPELL_CUSTOM_ERROR_YOU_DONT_HAVE_ENOUGH_HEALTH: u32 = 150;
/// `SpellAuraDefines.h:66` (`AURA_REMOVE_BY_DEFAULT`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
/// `SpellAuraDefines.h:71` (`AURA_REMOVE_BY_DEATH`).
pub(super) const AURA_REMOVE_BY_DEATH: u8 = 6;

/// All `33` exact `ScriptName`s registered by `AddSC_warlock_spell_scripts()`
/// (`spell_warlock.cpp:1006-1041`).
#[allow(dead_code)]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_warl_banish",
    "spell_warl_burning_rush",
    "spell_warl_chaos_bolt",
    "spell_warl_chaotic_energies",
    "spell_warl_create_healthstone",
    "spell_warl_dark_pact",
    "spell_warl_demonic_circle_summon",
    "spell_warl_demonic_circle_teleport",
    "spell_warl_devour_magic",
    "spell_warl_drain_soul",
    "spell_warl_haunt",
    "spell_warl_health_funnel",
    "spell_warl_healthstone_heal",
    "spell_warl_immolate",
    "spell_warl_random_sayaad",
    "spell_warl_sayaad_precast_disorientation",
    "spell_warl_seduction",
    "spell_warl_seed_of_corruption",
    "spell_warl_seed_of_corruption_dummy",
    "spell_warl_seed_of_corruption_generic",
    "spell_warl_shadow_bolt",
    "spell_warl_soul_swap",
    "spell_warl_soul_swap_dot_marker",
    "spell_warl_soul_swap_exhale",
    "spell_warl_soul_swap_override",
    "spell_warl_soulshatter",
    "spell_warl_strengthen_pact_succubus",
    "spell_warl_strengthen_pact_incubus",
    "spell_warl_summon_sayaad",
    "spell_warl_t4_2p_bonus_shadow",
    "spell_warl_t4_2p_bonus_fire",
    "spell_warl_unstable_affliction",
    "spell_warl_rain_of_fire",
];

/// Register all `33` Warlock spell and aura scripts into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    warlock_1::register(reg);
    warlock_2::register(reg);
}

/// C++ `CalculatePct(base, pct)` for signed `i32` amounts using lossless `f64`.
#[inline]
pub(super) fn calculate_pct_i32(base: i32, pct: f64) -> i32 {
    (f64::from(base) * pct / 100.0) as i32
}

/// C++ `CalculatePct(base, pct)` for unsigned `u32` amounts using lossless `f64`.
#[inline]
pub(super) fn calculate_pct_u32(base: u32, pct: f64) -> u32 {
    if pct <= 0.0 {
        return 0;
    }
    (f64::from(base) * pct / 100.0) as u32
}

/// Exact integer percentage `val * pct / 100` for `u64` health pools.
#[inline]
pub(super) fn count_pct_from_u64_int(val: u64, pct: i32) -> i32 {
    if pct <= 0 || val == 0 {
        return 0;
    }
    let raw = u128::from(val) * u128::from(pct as u64) / 100;
    i32::try_from(raw).unwrap_or(i32::MAX)
}

/// Push a triggered `ScriptActionLikeCpp::CastSpell` from an `AuraScript` hook.
pub(super) fn emit_aura_triggered_cast(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: Option<i32>,
    dest: Option<(f32, f32, f32)>,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [bp0, None, None],
        original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}
