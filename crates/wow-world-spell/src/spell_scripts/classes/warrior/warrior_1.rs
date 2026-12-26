// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warrior spell and aura scripts (Part 1 of 2: `spell_warr_bloodthirst` through
//! `spell_warr_item_t10_prot_4p_bonus`, 14 bindings) ported from
//! `src/server/scripts/Spells/spell_warrior.cpp`.

use wow_constants::SpellCastResult;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::{
    AuraHookKindLikeCpp, AuraScriptCtxLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp,
    ScriptArgsLikeCpp, ScriptBindingLikeCpp, SpellHookKindLikeCpp, SpellScriptCtxLikeCpp,
    SpellScriptHandlerLikeCpp, cleanup_aura_state_like_cpp,
};

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_VISUAL_BLAZING_CHARGE, SPELL_WARRIOR_BLOODTHIRST_HEAL,
    SPELL_WARRIOR_CHARGE_EFFECT, SPELL_WARRIOR_CHARGE_EFFECT_BLAZING_TRAIL,
    SPELL_WARRIOR_CHARGE_PAUSE_RAGE_DECAY, SPELL_WARRIOR_CHARGE_ROOT_EFFECT,
    SPELL_WARRIOR_CHARGE_SLOW_EFFECT, SPELL_WARRIOR_COLOSSUS_SMASH_AURA,
    SPELL_WARRIOR_CRITICAL_THINKING_ENERGIZE, SPELL_WARRIOR_EXECUTE,
    SPELL_WARRIOR_FUELED_BY_VIOLENCE_HEAL, SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP,
    SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP_BUFF, SPELL_WARRIOR_GLYPH_OF_THE_BLAZING_TRAIL,
    SPELL_WARRIOR_HEROIC_LEAP_JUMP, SPELL_WARRIOR_IGNORE_PAIN,
    SPELL_WARRIOR_IMPENDING_VICTORY_HEAL, SPELL_WARRIOR_IMPROVED_HEROIC_LEAP,
    SPELL_WARRIOR_IN_FOR_THE_KILL, SPELL_WARRIOR_IN_FOR_THE_KILL_HASTE,
    SPELL_WARRIOR_MORTAL_STRIKE, SPELL_WARRIOR_SHIELD_SLAM, SPELL_WARRIOR_SHIELD_SLAM_MARKER,
    SPELL_WARRIOR_STOICISM, SPELL_WARRIOR_TAUNT, SPELL_WARRIOR_VICTORIOUS,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS, calculate_pct_i32, calculate_pct_u32, cast_triggered_bp0,
    cast_triggered_dest, cast_with_flags, count_pct_from_max_health_i32, health_below_pct,
    roll_chance_i,
};

/// `SPELL_WARRIOR_IN_FOR_THE_KILL` (248621) DBC effect values:
/// `EFFECT_0 = 10`% base haste, `EFFECT_1 = 20`% bonus haste, `EFFECT_2 = 20`% target HP threshold.
const IN_FOR_THE_KILL_BASE_HASTE_PCT: i32 = 10;
const IN_FOR_THE_KILL_BONUS_HASTE_PCT: i32 = 20;
const IN_FOR_THE_KILL_HEALTH_PCT: i32 = 20;
const COLOSSUS_SMASH_BONUS_HASTE_FLAG: u32 = 1 << 0;

/// `Devastator` (236279) `EFFECT_1` Shield Slam reset chance (%).
const DEVASTATOR_RESET_CHANCE_PCT: i32 = 30;

/// `Fueled by Violence` (383103) `EFFECT_0` Deep Wounds heal percentage (%).
const FUELED_BY_VIOLENCE_DEFAULT_PCT: i32 = 65;

/// `Heroic Leap` (6544) non-instanced elevation limit and 1.5x max-range path limit.
const HEROIC_LEAP_MAX_ELEVATION_DIFF: f32 = 4.0;
const HEROIC_LEAP_MAX_PATH_RANGE: f32 = 60.0;

/// `Item - Warrior T10 Protection 4P Bonus` (70844) `EFFECT_1` Stoicism absorb (% of max HP).
const T10_PROT_4P_STOICISM_MAX_HP_PCT: i32 = 20;

// -----------------------------------------------------------------------------
// 1. 23881 - Bloodthirst (`spell_warr_bloodthirst`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_BLOODTHIRST: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHit], handle_bloodthirst),
    ScriptArgsLikeCpp::None,
);

fn handle_bloodthirst(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 3 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_WARRIOR_BLOODTHIRST_HEAL);
}

// -----------------------------------------------------------------------------
// 2. 384036 - Brutal Vitality (`spell_warr_brutal_vitality`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_BRUTAL_VITALITY: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::AfterEffectProc,
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_brutal_vitality,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_brutal_vitality(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::AfterEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            let added = calculate_pct_u32(ctx.proc_damage, ctx.amount);
            if added == 0 {
                return;
            }
            let added_i32 = i32::try_from(added).unwrap_or(i32::MAX);
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = st.i32_slots[0].saturating_add(added_i32);
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            let accumulated = ctx.with_runtime_state_mut(|st| {
                let val = st.i32_slots[0];
                st.i32_slots[0] = 0;
                val
            });
            if accumulated <= 0 {
                return;
            }
            // Mirrors `GetTarget()->GetAuraEffect(SPELL_WARRIOR_IGNORE_PAIN, EFFECT_0)`.
            // The read-only snapshot does not carry existing target aura amounts, so
            // `new_amount` forwards the accumulated period delta for Ignore Pain `EFFECT_0`.
            if ctx.owner.has_aura(SPELL_WARRIOR_IGNORE_PAIN) {
                ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                    target: ctx.owner.guid,
                    spell_id: SPELL_WARRIOR_IGNORE_PAIN,
                    effect_index: 0,
                    new_amount: accumulated,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 3. 100 - Charge (`spell_warr_charge`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_CHARGE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHitTarget], handle_charge),
    ScriptArgsLikeCpp::None,
);

fn handle_charge(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let spell_id = if ctx
        .caster
        .has_aura(SPELL_WARRIOR_GLYPH_OF_THE_BLAZING_TRAIL)
    {
        SPELL_WARRIOR_CHARGE_EFFECT_BLAZING_TRAIL
    } else {
        SPELL_WARRIOR_CHARGE_EFFECT
    };
    ctx.cast_triggered(ctx.caster.guid, target_guid, spell_id);
}

// -----------------------------------------------------------------------------
// 4. 126661 - Warrior Charge Drop Fire Periodic (`spell_warr_charge_drop_fire_periodic`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_CHARGE_DROP_FIRE_PERIODIC: ScriptBindingLikeCpp =
    ScriptBindingLikeCpp::aura_only(
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectPeriodic,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_charge_drop_fire_periodic,
        ),
        ScriptArgsLikeCpp::None,
    );

fn handle_charge_drop_fire_periodic(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            // Compute the 5 C++ spline visual sample offsets: `6 * i * period / 25` for `i in 0..5`.
            let period = ctx.amplitude_ms;
            let visual_id = i32::try_from(SPELL_VISUAL_BLAZING_CHARGE).unwrap_or(i32::MAX);
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = visual_id;
                for (idx, slot) in st.i32_slots[1..6].iter_mut().enumerate() {
                    let offset = (6_u64 * (idx as u64) * u64::from(period)) / 25;
                    *slot = i32::try_from(offset).unwrap_or(i32::MAX);
                }
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 5. 198337, 218104 - Charge Effect (`spell_warr_charge_effect`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_CHARGE_EFFECT: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectLaunchTarget],
        handle_charge_effect,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_charge_effect(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectLaunchTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: caster_guid,
        target: caster_guid,
        spell_id: SPELL_WARRIOR_CHARGE_PAUSE_RAGE_DECAY,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(0), None, None],
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
    ctx.cast_triggered(caster_guid, target_guid, SPELL_WARRIOR_CHARGE_ROOT_EFFECT);
    ctx.cast_triggered(caster_guid, target_guid, SPELL_WARRIOR_CHARGE_SLOW_EFFECT);
}

// -----------------------------------------------------------------------------
// 6. 167105 - Colossus Smash / 262161 - Warbreaker (`spell_warr_colossus_smash`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_COLOSSUS_SMASH: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::OnHit, SpellHookKindLikeCpp::AfterCast],
        handle_colossus_smash,
    ),
    ScriptArgsLikeCpp::None,
);

/// Applies `SPELL_WARRIOR_COLOSSUS_SMASH_AURA` on hit and grants `In For The Kill`
/// haste (`10%` base, or `20%` when any hit target is below `20%` HP) on `AfterCast`
/// when the caster carries `SPELL_WARRIOR_IN_FOR_THE_KILL`.
fn handle_colossus_smash(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::OnHit => {
            let Some(target) = ctx.target.as_ref() else {
                return;
            };
            let target_guid = target.guid;
            let below_threshold = ctx.caster.has_aura(SPELL_WARRIOR_IN_FOR_THE_KILL)
                && health_below_pct(target, IN_FOR_THE_KILL_HEALTH_PCT);
            ctx.cast_triggered(
                ctx.caster.guid,
                target_guid,
                SPELL_WARRIOR_COLOSSUS_SMASH_AURA,
            );
            if below_threshold {
                ctx.state.flag_bits |= COLOSSUS_SMASH_BONUS_HASTE_FLAG;
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            if !ctx.caster.has_aura(SPELL_WARRIOR_IN_FOR_THE_KILL) {
                return;
            }
            let haste_pct = if (ctx.state.flag_bits & COLOSSUS_SMASH_BONUS_HASTE_FLAG) != 0 {
                IN_FOR_THE_KILL_BONUS_HASTE_PCT
            } else {
                IN_FOR_THE_KILL_BASE_HASTE_PCT
            };
            let caster = ctx.caster.guid;
            ctx.push_action(cast_triggered_bp0(
                caster,
                caster,
                SPELL_WARRIOR_IN_FOR_THE_KILL_HASTE,
                haste_pct,
            ));
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 7. 389306 - Critical Thinking (`spell_warr_critical_thinking`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_CRITICAL_THINKING: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[AuraHookKindLikeCpp::AfterEffectProc],
        handle_critical_thinking,
    ),
    ScriptArgsLikeCpp::None,
);

/// Standard Warrior `POWER_RAGE` spell cost table (in `POWER_RAGE` units = `rage * 10`).
const fn warrior_rage_cost_like_cpp(spell_id: u32) -> Option<i32> {
    match spell_id {
        // Execute (3.4.3 / DF variants), Slam, Revenge, Cleave
        SPELL_WARRIOR_EXECUTE | 5_308 | 163_201 | 280_735 | 1_464 | 6_572 | 845 => Some(200),
        // Mortal Strike, Whirlwind, Shield Block, Rend
        SPELL_WARRIOR_MORTAL_STRIKE | 1_680 | 2_565 | 772 => Some(300),
        // Ignore Pain
        SPELL_WARRIOR_IGNORE_PAIN => Some(400),
        // Rampage
        184_367 => Some(800),
        // Heroic Strike
        78 => Some(150),
        // Hamstring
        1_715 => Some(100),
        _ => None,
    }
}

fn handle_critical_thinking(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectProc || ctx.effect_index != 1 {
        return;
    }
    let rage_cost = ctx
        .args
        .as_i32()
        .filter(|&cost| cost > 0)
        .or_else(|| warrior_rage_cost_like_cpp(ctx.proc_spell_id));
    let Some(rage_cost) = rage_cost else {
        return;
    };
    let refund = calculate_pct_i32(rage_cost, ctx.amount);
    if refund <= 0 {
        return;
    }
    ctx.push_action(cast_triggered_bp0(
        ctx.owner.guid,
        ctx.owner.guid,
        SPELL_WARRIOR_CRITICAL_THINKING_ENERGIZE,
        refund,
    ));
}

// -----------------------------------------------------------------------------
// 8. 236279 - Devastator (`spell_warr_devastator`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_DEVASTATOR: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_devastator),
    ScriptArgsLikeCpp::None,
);

fn handle_devastator(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let chance = if ctx.amount == 0 {
        DEVASTATOR_RESET_CHANCE_PCT
    } else {
        ctx.amount
    };
    if !roll_chance_i(chance) {
        return;
    }
    let owner = ctx.owner.guid;
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: owner,
        spell_id: SPELL_WARRIOR_SHIELD_SLAM,
    });
    ctx.push_action(cast_with_flags(
        owner,
        owner,
        SPELL_WARRIOR_SHIELD_SLAM_MARKER,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS,
    ));
}

// -----------------------------------------------------------------------------
// 9. 383103 - Fueled by Violence (`spell_warr_fueled_by_violence`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_FUELED_BY_VIOLENCE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::OnProc,
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_fueled_by_violence,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_fueled_by_violence(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnProc => {
            ctx.prevent_default_action();
            let pct = if ctx.amount > 0 {
                ctx.amount
            } else {
                FUELED_BY_VIOLENCE_DEFAULT_PCT
            };
            let added = calculate_pct_u32(ctx.proc_damage, pct);
            if added == 0 {
                return;
            }
            let added_i32 = i32::try_from(added).unwrap_or(i32::MAX);
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = st.i32_slots[0].saturating_add(added_i32);
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            let next_heal = ctx.with_runtime_state_mut(|st| {
                let val = st.i32_slots[0];
                st.i32_slots[0] = 0;
                val
            });
            if next_heal <= 0 {
                return;
            }
            ctx.push_action(cast_triggered_bp0(
                ctx.owner.guid,
                ctx.owner.guid,
                SPELL_WARRIOR_FUELED_BY_VIOLENCE_HEAL,
                next_heal,
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 10. 6544 - Heroic Leap (`spell_warr_heroic_leap`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_HEROIC_LEAP: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[
            SpellHookKindLikeCpp::CheckCast,
            SpellHookKindLikeCpp::EffectHit,
        ],
        handle_heroic_leap,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_heroic_leap(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let Some((dx, dy, dz)) = ctx.expl_dest else {
                ctx.reject_cast(SpellCastResult::NoValidTargets as u8);
                return;
            };
            if dz > ctx.caster.z + HEROIC_LEAP_MAX_ELEVATION_DIFF {
                ctx.reject_cast(SpellCastResult::NoPath as u8);
                return;
            }
            if ctx.caster.distance_3d(dx, dy, dz) > HEROIC_LEAP_MAX_PATH_RANGE {
                ctx.reject_cast(SpellCastResult::OutOfRange as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHit => {
            if ctx.effect_index != 0 {
                return;
            }
            if let Some(dest) = ctx.hit_dest.or(ctx.expl_dest) {
                ctx.push_action(cast_triggered_dest(
                    ctx.caster.guid,
                    dest,
                    SPELL_WARRIOR_HEROIC_LEAP_JUMP,
                ));
            }
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 11. 178368 - Heroic Leap Jump (`spell_warr_heroic_leap_jump`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_HEROIC_LEAP_JUMP: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHit], handle_heroic_leap_jump),
    ScriptArgsLikeCpp::None,
);

fn handle_heroic_leap_jump(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 1 {
        return;
    }
    let caster = ctx.caster.guid;
    if ctx.caster.has_aura(SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP) {
        ctx.cast_triggered(caster, caster, SPELL_WARRIOR_GLYPH_OF_HEROIC_LEAP_BUFF);
    }
    if ctx.caster.has_aura(SPELL_WARRIOR_IMPROVED_HEROIC_LEAP) {
        ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
            target: caster,
            spell_id: SPELL_WARRIOR_TAUNT,
        });
    }
}

// -----------------------------------------------------------------------------
// 12. 202168 - Impending Victory (`spell_warr_impending_victory`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_IMPENDING_VICTORY: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::AfterCast], handle_impending_victory),
    ScriptArgsLikeCpp::None,
);

fn handle_impending_victory(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_WARRIOR_IMPENDING_VICTORY_HEAL);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster,
        spell_id: SPELL_WARRIOR_VICTORIOUS,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

// -----------------------------------------------------------------------------
// 13. 5246 - Intimidating Shout (`spell_warr_intimidating_shout`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_INTIMIDATING_SHOUT: ScriptBindingLikeCpp =
    ScriptBindingLikeCpp::spell_only(
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::BeforeCast,
                SpellHookKindLikeCpp::ObjectAreaTargetSelect,
            ],
            handle_intimidating_shout,
        ),
        ScriptArgsLikeCpp::None,
    );

fn handle_intimidating_shout(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::BeforeCast => {
            if let Some(target) = ctx.target.as_ref().filter(|t| !t.guid.is_empty()) {
                ctx.state.guid_slot = Some(target.guid);
            }
        }
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            if !matches!(ctx.effect_index, 1 | 2) {
                return;
            }
            let excluded = ctx.target.as_ref().map(|t| t.guid).or(ctx.state.guid_slot);
            if let Some(expl_target) = excluded.filter(|g| !g.is_empty()) {
                ctx.target_list.retain(|&guid| guid != expl_target);
            }
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 14. 70844 - Item - Warrior T10 Protection 4P Bonus (`spell_warr_item_t10_prot_4p_bonus`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_ITEM_T10_PROT_4P_BONUS: ScriptBindingLikeCpp =
    ScriptBindingLikeCpp::aura_only(
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnProc], handle_item_t10_prot_4p),
        ScriptArgsLikeCpp::None,
    );

fn handle_item_t10_prot_4p(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnProc {
        return;
    }
    ctx.prevent_default_action();
    let target = ctx.target.as_ref().unwrap_or(&ctx.owner);
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        T10_PROT_4P_STOICISM_MAX_HP_PCT
    };
    let bp0 = count_pct_from_max_health_i32(target.max_health, pct);
    ctx.push_action(cast_triggered_bp0(
        target.guid,
        target.guid,
        SPELL_WARRIOR_STOICISM,
        bp0,
    ));
}
