// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warrior spell and aura scripts (Part 2 of 2: `spell_warr_mortal_strike` through
//! `spell_warr_victory_rush`, 13 bindings) ported from
//! `src/server/scripts/Spells/spell_warrior.cpp`.

use crate::spell_scripts::{
    AuraHookKindLikeCpp, AuraScriptCtxLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp,
    ScriptArgsLikeCpp, ScriptBindingLikeCpp, SpellHookKindLikeCpp, SpellScriptCtxLikeCpp,
    SpellScriptHandlerLikeCpp, UnitScriptSnapshotLikeCpp, cleanup_aura_state_like_cpp,
};

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_WARRIOR_BLADESTORM_PERIODIC_WHIRLWIND,
    SPELL_WARRIOR_COLOSSUS_SMASH, SPELL_WARRIOR_EXECUTE, SPELL_WARRIOR_IMPENDING_VICTORY,
    SPELL_WARRIOR_MORTAL_WOUNDS, SPELL_WARRIOR_RALLYING_CRY, SPELL_WARRIOR_SHIELD_BLOCK_AURA,
    SPELL_WARRIOR_SHIELD_CHARGE_EFFECT, SPELL_WARRIOR_SHIELD_SLAM,
    SPELL_WARRIOR_SHIELD_SLAM_MARKER, SPELL_WARRIOR_SHOCKWAVE, SPELL_WARRIOR_SHOCKWAVE_STUN,
    SPELL_WARRIOR_STORM_BOLT_STUN, SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1,
    SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_2, SPELL_WARRIOR_TRAUMA_EFFECT,
    SPELL_WARRIOR_VICTORIOUS, SPELL_WARRIOR_VICTORY_RUSH_HEAL, TRIGGERED_IGNORE_CAST_IN_PROGRESS,
    calculate_pct_u32, cast_triggered_bp0, cast_triggered_from_aura, cast_with_flags,
    count_pct_from_max_health_i32, health_below_pct, health_below_pct_damaged, roll_chance_i,
};

/// `Shockwave` (46968) DBC defaults: reduces cooldown by 20 sec if it strikes at least 3 targets.
const SHOCKWAVE_DEFAULT_MIN_TARGETS: i32 = 3;
const SHOCKWAVE_CD_REDUCTION_MS: i32 = 20_000;

/// `Trauma` (215538 -> 215537): 25% default damage split evenly across 3 ticks (6s / 2s).
const TRAUMA_DEFAULT_DAMAGE_PCT: i32 = 25;
const TRAUMA_EFFECT_MAX_TICKS: u32 = 3;

/// `AURA_STATE_WOUNDED_20_PERCENT` threshold used by `Sweeping Strikes` and `T3 Prot 8P`.
const WOUNDED_20_PCT: i32 = 20;
const SWEEPING_STRIKES_WOUNDED_20_FLAG: u32 = 1 << 0;

/// Fury specialization signature spells (`ChrSpecialization::WarriorFury = 72`) used
/// by `spell_warr_victorious_state` on read-only unit snapshots.
const SPELL_WARRIOR_FURY_SPEC_PASSIVE: u32 = 137_049;
const SPELL_WARRIOR_BLOODTHIRST_SPEC: u32 = 23_881;
const SPELL_WARRIOR_RAMPAGE_SPEC: u32 = 184_367;

fn is_fury_warrior_player(owner: &UnitScriptSnapshotLikeCpp) -> bool {
    owner.is_player
        && (owner.has_aura(SPELL_WARRIOR_FURY_SPEC_PASSIVE)
            || owner.has_known_spell(SPELL_WARRIOR_FURY_SPEC_PASSIVE)
            || owner.has_known_spell(SPELL_WARRIOR_BLOODTHIRST_SPEC)
            || owner.has_known_spell(SPELL_WARRIOR_RAMPAGE_SPEC))
}

// -----------------------------------------------------------------------------
// 15. 12294 - Mortal Strike (`spell_warr_mortal_strike`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_MORTAL_STRIKE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_mortal_strike,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_mortal_strike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) {
        ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_WARRIOR_MORTAL_WOUNDS);
    }
}

// -----------------------------------------------------------------------------
// 16. 97462 - Rallying Cry (`spell_warr_rallying_cry`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_RALLYING_CRY: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_rallying_cry,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_rallying_cry(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || !ctx.caster.is_player
        || ctx.effect_index != 0
    {
        return;
    }
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let bp0 = count_pct_from_max_health_i32(target.max_health, ctx.effect_value);
    ctx.push_action(cast_triggered_bp0(
        ctx.caster.guid,
        target.guid,
        SPELL_WARRIOR_RALLYING_CRY,
        bp0,
    ));
}

// -----------------------------------------------------------------------------
// 17. 2565 - Shield Block (`spell_warr_shield_block`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_SHIELD_BLOCK: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_shield_block,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_shield_block(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_WARRIOR_SHIELD_BLOCK_AURA);
}

// -----------------------------------------------------------------------------
// 18. 385952 - Shield Charge (`spell_warr_shield_charge`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_SHIELD_CHARGE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_shield_charge,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_shield_charge(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) {
        ctx.cast_triggered(
            ctx.caster.guid,
            target_guid,
            SPELL_WARRIOR_SHIELD_CHARGE_EFFECT,
        );
    }
}

// -----------------------------------------------------------------------------
// 19. 46968 - Shockwave (`spell_warr_shockwave`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_SHOCKWAVE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(
        &[
            SpellHookKindLikeCpp::EffectHitTarget,
            SpellHookKindLikeCpp::AfterCast,
        ],
        handle_shockwave,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_shockwave(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
                return;
            };
            ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_WARRIOR_SHOCKWAVE_STUN);
            ctx.state.i32_slots[0] = ctx.state.i32_slots[0].saturating_add(1);
            if ctx.effect_value > 0 {
                ctx.state.i32_slots[1] = ctx.effect_value;
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            let hit_count = ctx.state.i32_slots[0];
            let min_targets = if ctx.state.i32_slots[1] > 0 {
                ctx.state.i32_slots[1]
            } else {
                SHOCKWAVE_DEFAULT_MIN_TARGETS
            };
            if hit_count >= min_targets {
                let spell_id = if ctx.spell_id != 0 {
                    ctx.spell_id
                } else {
                    SPELL_WARRIOR_SHOCKWAVE
                };
                ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
                    target: ctx.caster.guid,
                    spell_id,
                    delta_ms: -SHOCKWAVE_CD_REDUCTION_MS,
                });
            }
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 20. 107570 - Storm Bolt (`spell_warr_storm_bolt`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_STORM_BOLT: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHitTarget], handle_storm_bolt),
    ScriptArgsLikeCpp::None,
);

fn handle_storm_bolt(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    if let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) {
        ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_WARRIOR_STORM_BOLT_STUN);
    }
}

// -----------------------------------------------------------------------------
// 21. 384041 - Strategist (`spell_warr_strategist`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_STRATEGIST: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::DoCheckEffectProc,
            AuraHookKindLikeCpp::OnEffectProc,
        ],
        handle_strategist,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_strategist(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            ctx.allow_proc = roll_chance_i(ctx.amount);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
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
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 22. 52437 - Sudden Death (`spell_warr_sudden_death`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_SUDDEN_DEATH: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[AuraHookKindLikeCpp::AfterEffectApply],
        handle_sudden_death,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_sudden_death(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply
        || ctx.effect_index != 0
        || !ctx.owner.is_player
    {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: ctx.owner.guid,
        spell_id: SPELL_WARRIOR_COLOSSUS_SMASH,
    });
}

// -----------------------------------------------------------------------------
// 23. 12328, 18765, 35429 - Sweeping Strikes (`spell_warr_sweeping_strikes`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_SWEEPING_STRIKES: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[
            AuraHookKindLikeCpp::DoCheckProc,
            AuraHookKindLikeCpp::OnEffectProc,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_sweeping_strikes,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_sweeping_strikes(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let valid_target = ctx
                .target
                .as_ref()
                .filter(|t| !t.guid.is_empty() && t.is_alive && t.guid != ctx.owner.guid);
            if let Some(proc_target) = valid_target {
                let wounded_20 = health_below_pct(proc_target, WOUNDED_20_PCT);
                let target_guid = proc_target.guid;
                ctx.with_runtime_state_mut(|st| {
                    st.guid_slots[0] = Some(target_guid);
                    if wounded_20 {
                        st.flag_bits |= SWEEPING_STRIKES_WOUNDED_20_FLAG;
                    } else {
                        st.flag_bits &= !SWEEPING_STRIKES_WOUNDED_20_FLAG;
                    }
                });
                ctx.allow_proc = true;
            } else {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            let resolved = if let Some(target) = ctx.target.as_ref().filter(|t| !t.guid.is_empty())
            {
                Some((target.guid, health_below_pct(target, WOUNDED_20_PCT)))
            } else {
                ctx.with_runtime_state_mut(|st| {
                    st.guid_slots[0]
                        .map(|guid| (guid, (st.flag_bits & SWEEPING_STRIKES_WOUNDED_20_FLAG) != 0))
                })
            };
            let Some((proc_target, target_wounded_20)) = resolved else {
                return;
            };
            let is_bladestorm = ctx.proc_spell_id == SPELL_WARRIOR_BLADESTORM_PERIODIC_WHIRLWIND;
            let is_execute = ctx.proc_spell_id == SPELL_WARRIOR_EXECUTE;
            if ctx.proc_damage == 0 && !is_bladestorm && !is_execute {
                return;
            }
            // If triggered by Bladestorm or Execute (while target is not under 20% HP),
            // deal normalized weapon damage (`EXTRA_ATTACK_2`); otherwise copy hit damage (`EXTRA_ATTACK_1`).
            if is_bladestorm || (is_execute && !target_wounded_20) {
                ctx.push_action(cast_triggered_from_aura(
                    ctx.owner.guid,
                    proc_target,
                    SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_2,
                    ctx.spell_id,
                    None,
                ));
            } else {
                let damage_bp0 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
                ctx.push_action(cast_triggered_from_aura(
                    ctx.owner.guid,
                    proc_target,
                    SPELL_WARRIOR_SWEEPING_STRIKES_EXTRA_ATTACK_1,
                    ctx.spell_id,
                    Some(damage_bp0),
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

// -----------------------------------------------------------------------------
// 24. 215538 - Trauma (`spell_warr_trauma`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_TRAUMA: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_trauma),
    ScriptArgsLikeCpp::None,
);

fn handle_trauma(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        TRAUMA_DEFAULT_DAMAGE_PCT
    };
    let total = calculate_pct_u32(ctx.proc_damage, pct);
    let per_tick = i32::try_from(total / TRAUMA_EFFECT_MAX_TICKS).unwrap_or(i32::MAX);
    let caster = if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    };
    ctx.push_action(cast_triggered_bp0(
        caster,
        target_guid,
        SPELL_WARRIOR_TRAUMA_EFFECT,
        per_tick,
    ));
}

// -----------------------------------------------------------------------------
// 25. 28845 - Cheat Death (`spell_warr_t3_prot_8p_bonus`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_T3_PROT_8P_BONUS: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::DoCheckProc], handle_t3_prot_8p_bonus),
    ScriptArgsLikeCpp::None,
);

fn handle_t3_prot_8p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    let action_target = ctx.target.as_ref().unwrap_or(&ctx.owner);
    if health_below_pct(action_target, WOUNDED_20_PCT) {
        ctx.allow_proc = true;
        return;
    }
    if ctx.proc_damage > 0 && health_below_pct_damaged(&ctx.owner, WOUNDED_20_PCT, ctx.proc_damage)
    {
        ctx.allow_proc = true;
        return;
    }
    ctx.allow_proc = false;
}

// -----------------------------------------------------------------------------
// 26. 32215 - Victorious State (`spell_warr_victorious_state`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_VICTORIOUS_STATE: ScriptBindingLikeCpp = ScriptBindingLikeCpp::aura_only(
    AuraScriptHandlerLikeCpp::new(
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_victorious_state,
    ),
    ScriptArgsLikeCpp::None,
);

fn handle_victorious_state(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    if is_fury_warrior_player(&ctx.owner) {
        ctx.prevent_default_action();
    }
    ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
        target: ctx.owner.guid,
        spell_id: SPELL_WARRIOR_IMPENDING_VICTORY,
    });
}

// -----------------------------------------------------------------------------
// 27. 34428 - Victory Rush (`spell_warr_victory_rush`)
// -----------------------------------------------------------------------------
pub(super) const BINDING_VICTORY_RUSH: ScriptBindingLikeCpp = ScriptBindingLikeCpp::spell_only(
    SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::AfterCast], handle_victory_rush),
    ScriptArgsLikeCpp::None,
);

fn handle_victory_rush(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_WARRIOR_VICTORY_RUSH_HEAL);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: caster,
        spell_id: SPELL_WARRIOR_VICTORIOUS,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}
