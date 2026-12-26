// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Death Knight `SpellScript` + `AuraScript` implementations (part 2 of 2):
//! `spell_dk_ghoul_explode` through `spell_dk_vampiric_blood`
//! (13 C++ classes / 13 `ScriptName` registrations from `spell_dk.cpp`).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    SPELL_DK_BLOOD_PLAGUE, calculate_pct_i32, cast_triggered_simple, count_pct_from_max_health_i32,
    effective_self_caster,
};

// C++ `enum DeathKnightSpells` (`spell_dk.cpp:35-82`).
const SPELL_DK_BREATH_OF_SINDRAGOSA: u32 = 152_279;
const SPELL_DK_CORPSE_EXPLOSION_TRIGGERED: u32 = 43_999;
const SPELL_DK_FROST_FEVER: u32 = 55_095;
const SPELL_DK_FROST_SCYTHE: u32 = 207_230;
const SPELL_DK_GLYPH_OF_THE_GEIST: u32 = 58_640;
const SPELL_DK_GLYPH_OF_THE_SKELETON: u32 = 146_652;
const SPELL_DK_KILLING_MACHINE_PROC: u32 = 51_124;
const SPELL_DK_MARK_OF_BLOOD_HEAL: u32 = 206_945;
const SPELL_DK_NECROSIS_EFFECT: u32 = 216_974;
const SPELL_DK_OBLITERATION: u32 = 281_238;
const SPELL_DK_OBLITERATION_RUNE_ENERGIZE: u32 = 281_327;
const SPELL_DK_PILLAR_OF_FROST: u32 = 51_271;
const SPELL_DK_RAISE_DEAD_SUMMON: u32 = 52_150;
const SPELL_DK_RUNIC_RETURN: u32 = 61_258;
const SPELL_DK_SLUDGE_BELCHER: u32 = 207_313;
const SPELL_DK_SLUDGE_BELCHER_SUMMON: u32 = 212_027;

/// Known Runic Power spender spell IDs for `spell_dk_t20_2p_rune_empowered`
/// when `ctx.amount` does not carry an explicit Runic Power cost.
const SPELL_DK_FROST_STRIKE: u32 = 49_143;
const SPELL_DK_DEATH_COIL: u32 = 47_541;
const SPELL_DK_DEATH_STRIKE: u32 = 49_998;
const SPELL_DK_GLACIAL_ADVANCE: u32 = 194_913;

/// `47496` `EFFECT_2` Ghoul Explode damage percentage of caster max health (`25%`).
const GHOUL_EXPLODE_MAX_HEALTH_PCT: i32 = 25;
/// `69961` Glyph of Scourge Strike extension per hit (`3000 ms`) and cap (`9000 ms`).
const GLYPH_SS_EXTEND_MS: i32 = 3_000;
const GLYPH_SS_MAX_BONUS_MS: i32 = 9_000;
const DISEASE_BASE_DURATION_MS: i32 = 15_000;
/// `281238` `EFFECT_1` Obliteration rune-energize proc chance fallback (`30%`).
const DEFAULT_OBLITERATION_RUNE_CHANCE_PCT: i32 = 30;
/// C++ `(1 << MECHANIC_ROOT) | (1 << MECHANIC_SNARE)` (`SharedDefines.h:2547,2551`).
const MECHANIC_MASK_ROOT_OR_SNARE: u32 = (1u32 << 7) | (1u32 << 11);
/// `59057` `EFFECT_1` Rime base proc chance fallback (`45%`).
const DEFAULT_RIME_PROC_CHANCE_PCT: i32 = 45;
/// `242057` T20 2P Rune Empowered threshold (`600` internal Runic Power = `60` RP).
const RUNE_EMPOWERED_THRESHOLD_RP: i32 = 600;
const PILLAR_OF_FROST_EXTEND_MS: i32 = 1_000;
const PILLAR_OF_FROST_BASE_DURATION_MS: i32 = 15_000;
/// `152279` Breath of Sindragosa Runic Power pct-per-second drain (`15%` of max RP).
const BREATH_OF_SINDRAGOSA_RP_PCT_PER_SEC: i32 = 15;

fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0..100) < chance
}

fn roll_chance_f32(chance: f32) -> bool {
    if chance <= 0.0 {
        return false;
    }
    if chance >= 100.0 {
        return true;
    }
    rand::thread_rng().gen_range(0.0_f32..100.0_f32) < chance
}

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_spell_script(
        "spell_dk_ghoul_explode",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_ghoul_explode,
        ),
    );
    reg.register_spell_script(
        "spell_dk_glyph_of_scourge_strike_script",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_glyph_of_scourge_strike_script,
        ),
    );
    reg.register_spell_script(
        "spell_dk_howling_blast",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_howling_blast,
        ),
    );
    reg.register_aura_script(
        "spell_dk_mark_of_blood",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_mark_of_blood),
    );
    reg.register_aura_script(
        "spell_dk_necrosis",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_necrosis),
    );
    reg.register_aura_script(
        "spell_dk_obliteration",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::AfterEffectProc], handle_obliteration),
    );
    reg.register_spell_script(
        "spell_dk_pet_geist_transform",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::CheckCast],
            handle_pet_geist_transform,
        ),
    );
    reg.register_spell_script(
        "spell_dk_pet_skeleton_transform",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::CheckCast],
            handle_pet_skeleton_transform,
        ),
    );
    reg.register_aura_script(
        "spell_dk_pvp_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckProc,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_pvp_4p_bonus,
        ),
    );
    reg.register_spell_script(
        "spell_dk_raise_dead",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHitTarget], handle_raise_dead),
    );
    reg.register_aura_script(
        "spell_dk_rime",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::DoCheckEffectProc], handle_rime),
    );
    reg.register_aura_script(
        "spell_dk_t20_2p_rune_empowered",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectProc,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_t20_2p_rune_empowered,
        ),
    );
    reg.register_aura_script(
        "spell_dk_vampiric_blood",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::DoEffectCalcAmount],
            handle_vampiric_blood,
        ),
    );
}

/// 47496 - Explode (Ghoul spell for Corpse Explosion) (`spell_dk.cpp:557-583`).
fn handle_ghoul_explode(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    match ctx.effect_index {
        0 => {
            ctx.hit_damage =
                count_pct_from_max_health_i32(ctx.caster.max_health, GHOUL_EXPLODE_MAX_HEALTH_PCT);
        }
        1 => {
            if let Some(target) = ctx.target.as_ref()
                && !target.guid.is_empty()
            {
                ctx.cast_triggered(
                    target.guid,
                    target.guid,
                    SPELL_DK_CORPSE_EXPLOSION_TRIGGERED,
                );
            }
        }
        _ => {}
    }
}

/// 69961 - Glyph of Scourge Strike (`spell_dk.cpp:586-621`).
fn handle_glyph_of_scourge_strike_script(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let (target_guid, has_bp, has_ff) = match ctx.target.as_ref() {
        Some(target) if !target.guid.is_empty() => (
            target.guid,
            target.has_aura(SPELL_DK_BLOOD_PLAGUE),
            target.has_aura(SPELL_DK_FROST_FEVER),
        ),
        _ => return,
    };
    let caster_guid = ctx.caster.guid;
    for (disease_id, has_disease) in [
        (SPELL_DK_BLOOD_PLAGUE, has_bp),
        (SPELL_DK_FROST_FEVER, has_ff),
    ] {
        if !has_disease {
            continue;
        }
        let extended_duration =
            with_aura_script_state_mut_like_cpp(target_guid, disease_id, caster_guid, |st| {
                let current_bonus = st.i32_slots[0];
                if current_bonus >= GLYPH_SS_MAX_BONUS_MS {
                    return None;
                }
                let next_bonus = (current_bonus + GLYPH_SS_EXTEND_MS).min(GLYPH_SS_MAX_BONUS_MS);
                st.i32_slots[0] = next_bonus;
                Some(DISEASE_BASE_DURATION_MS + next_bonus)
            });
        if let Some(duration_ms) = extended_duration {
            ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                target: target_guid,
                spell_id: disease_id,
                caster_filter: Some(caster_guid),
                duration_ms,
                refresh_max: true,
            });
        }
    }
}

/// 49184 - Howling Blast (`spell_dk.cpp:624-640`).
fn handle_howling_blast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if let Some(target) = ctx.target.as_ref()
        && !target.guid.is_empty()
    {
        ctx.cast_triggered(ctx.caster.guid, target.guid, SPELL_DK_FROST_FEVER);
    }
}

/// 206940 - Mark of Blood (`spell_dk.cpp:643-661`).
fn handle_mark_of_blood(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.caster_guid.is_empty() {
        return;
    }
    let proc_target = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
    if !proc_target.is_empty() {
        ctx.push_action(cast_triggered_simple(
            ctx.caster_guid,
            proc_target,
            SPELL_DK_MARK_OF_BLOOD_HEAL,
            None,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
        ));
    }
}

/// 207346 - Necrosis (`spell_dk.cpp:664-681`).
fn handle_necrosis(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_target = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
    if !proc_target.is_empty() {
        ctx.push_action(cast_triggered_simple(
            ctx.owner.guid,
            proc_target,
            SPELL_DK_NECROSIS_EFFECT,
            None,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
        ));
    }
}

/// 207256 - Obliteration (`spell_dk.cpp:684-706`).
fn handle_obliteration(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectProc || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    ctx.push_action(cast_triggered_simple(
        owner_guid,
        owner_guid,
        SPELL_DK_KILLING_MACHINE_PROC,
        None,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(ctx.spell_id),
    ));
    if ctx.owner.has_aura(SPELL_DK_OBLITERATION) {
        let chance = if ctx.amount > 0 {
            ctx.amount.min(100)
        } else {
            DEFAULT_OBLITERATION_RUNE_CHANCE_PCT
        };
        if roll_chance_i32(chance) {
            ctx.push_action(cast_triggered_simple(
                owner_guid,
                owner_guid,
                SPELL_DK_OBLITERATION_RUNE_ENERGIZE,
                None,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(ctx.spell_id),
            ));
        }
    }
}

/// 121916 - Glyph of the Geist (Unholy) (`spell_dk.cpp:710-735`).
fn handle_pet_geist_transform(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    // C++ `Load()` returns `GetCaster()->IsPet()`.
    if !ctx.caster.guid.is_pet() && !ctx.caster.is_creature {
        return;
    }
    let owner_has_glyph = ctx
        .target
        .as_ref()
        .is_some_and(|owner| owner.has_aura(SPELL_DK_GLYPH_OF_THE_GEIST))
        || ctx.caster.has_aura(SPELL_DK_GLYPH_OF_THE_GEIST);
    if !owner_has_glyph {
        ctx.reject_cast(SpellCastResult::SpellUnavailable as u8);
    }
}

/// 147157 - Glyph of the Skeleton (Unholy) (`spell_dk.cpp:739-759`).
fn handle_pet_skeleton_transform(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let owner_has_glyph = ctx
        .target
        .as_ref()
        .is_some_and(|owner| owner.has_aura(SPELL_DK_GLYPH_OF_THE_SKELETON))
        || ctx.caster.has_aura(SPELL_DK_GLYPH_OF_THE_SKELETON);
    if !owner_has_glyph {
        ctx.reject_cast(SpellCastResult::SpellUnavailable as u8);
    }
}

/// 61257 - Runic Power Back on Snare/Root (`spell_dk.cpp:763-790`).
fn handle_pvp_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id == 0 {
                ctx.allow_proc = false;
                return;
            }
            if ctx.amount > 0 && (ctx.amount.unsigned_abs() & MECHANIC_MASK_ROOT_OR_SNARE) == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            ctx.push_action(cast_triggered_simple(
                ctx.owner.guid,
                ObjectGuid::EMPTY,
                SPELL_DK_RUNIC_RETURN,
                None,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
            ));
        }
        _ => {}
    }
}

/// 46584 - Raise Dead (`spell_dk.cpp:793-813`).
fn handle_raise_dead(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let summon_spell = if ctx.caster.has_aura(SPELL_DK_SLUDGE_BELCHER) {
        SPELL_DK_SLUDGE_BELCHER_SUMMON
    } else {
        SPELL_DK_RAISE_DEAD_SUMMON
    };
    ctx.cast_triggered(ctx.caster.guid, ObjectGuid::EMPTY, summon_spell);
}

/// Compute effective `Rime` (`59057`) proc chance (`spell_dk.cpp:825-827`),
/// halving the chance when triggered by `Frostscythe` (`207230`).
pub(crate) fn rime_effective_proc_chance(base_pct: i32, proc_spell_id: u32) -> f32 {
    let base_pct_u8 = if base_pct > 0 {
        base_pct.clamp(0, 100) as u8
    } else {
        DEFAULT_RIME_PROC_CHANCE_PCT as u8
    };
    let mut chance = f32::from(base_pct_u8);
    if proc_spell_id == SPELL_DK_FROST_SCYTHE {
        chance *= 0.5;
    }
    chance
}

/// 59057 - Rime (`spell_dk.cpp:816-836`).
fn handle_rime(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let chance = rime_effective_proc_chance(ctx.amount, ctx.proc_spell_id);
    if !roll_chance_f32(chance) {
        ctx.allow_proc = false;
    }
}

/// 242057 - Rune Empowered (T20 2P) (`spell_dk.cpp:839-880`).
///
/// Accumulates spent Runic Power in `AuraScriptRuntimeStateLikeCpp::i32_slots[0]`.
fn handle_t20_2p_rune_empowered(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.proc_spell_id == 0 || !ctx.owner.has_aura(SPELL_DK_PILLAR_OF_FROST) {
                return;
            }
            let base_spent = if ctx.amount > 0 {
                ctx.amount
            } else {
                match ctx.proc_spell_id {
                    SPELL_DK_FROST_STRIKE => 250,
                    SPELL_DK_DEATH_COIL => 400,
                    SPELL_DK_DEATH_STRIKE => 450,
                    SPELL_DK_GLACIAL_ADVANCE => 300,
                    _ => 0,
                }
            };
            let bos_bonus = if ctx.proc_spell_id == SPELL_DK_BREATH_OF_SINDRAGOSA {
                let max_rp = ctx.owner.max_power.max(1_000);
                calculate_pct_i32(max_rp, BREATH_OF_SINDRAGOSA_RP_PCT_PER_SEC)
            } else {
                0
            };
            let spent = base_spent.saturating_add(bos_bonus);
            if spent <= 0 {
                return;
            }
            let should_extend = with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                ctx.spell_id,
                caster_key,
                |st| {
                    st.i32_slots[0] = st.i32_slots[0].saturating_add(spent);
                    if st.i32_slots[0] >= RUNE_EMPOWERED_THRESHOLD_RP {
                        st.i32_slots[0] -= RUNE_EMPOWERED_THRESHOLD_RP;
                        true
                    } else {
                        false
                    }
                },
            );
            if should_extend {
                let current_dur = if ctx.duration_ms > 0 {
                    ctx.duration_ms
                } else {
                    PILLAR_OF_FROST_BASE_DURATION_MS
                };
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target: ctx.owner.guid,
                    spell_id: SPELL_DK_PILLAR_OF_FROST,
                    caster_filter: None,
                    duration_ms: current_dur.saturating_add(PILLAR_OF_FROST_EXTEND_MS),
                    refresh_max: false,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// 55233 - Vampiric Blood (`spell_dk.cpp:883-894`).
fn handle_vampiric_blood(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 1 {
        return;
    }
    ctx.amount = count_pct_from_max_health_i32(ctx.owner.max_health, ctx.amount);
}
