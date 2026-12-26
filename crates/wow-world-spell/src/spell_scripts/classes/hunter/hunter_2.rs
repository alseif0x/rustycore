// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Hunter spell scripts part 2 (`spell_hunter.cpp:397-780`, classes 13–25):
//! `misdirection` through `t29_2p_marksmanship_bonus`.

use wow_constants::SpellCastResult;
use wow_data::spell::aura_types;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_INTERRUPT, CALL_PET_SPELL_IDS,
    MISDIRECTION_REDIRECT_CLEARED_FLAG, ROAR_OF_SACRIFICE_DEFAULT_PCT,
    SCATTER_SHOT_CANCEL_ATTACK_FLAG, SPELL_HUNTER_MARKSMANSHIP_SPEC, SPELL_HUNTER_MISDIRECTION,
    SPELL_HUNTER_MISDIRECTION_PROC, SPELL_HUNTER_MULTI_SHOT_FOCUS,
    SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_DEBUFF, SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_TRIGGERED,
    SPELL_HUNTER_POSTHASTE_INCREASE_SPEED, SPELL_HUNTER_POSTHASTE_TALENT,
    SPELL_HUNTER_RAPID_FIRE_DAMAGE, SPELL_HUNTER_RAPID_FIRE_ENERGIZE,
    SPELL_HUNTER_STEADY_SHOT_FOCUS, SPELL_HUNTER_T9_4P_GREATNESS,
    SPELL_HUNTER_T29_2P_MARKSMANSHIP_DAMAGE, SPELL_ROAR_OF_SACRIFICE_TRIGGERED,
    T29_2P_MARKSMANSHIP_DEFAULT_TICKS, aura_cast_triggered, aura_cast_triggered_with_bp0,
    calculate_pct_u32, spell_cast_triggered_with_bp0,
};

/// Aura types removed by C++ `Unit::RemoveMovementImpairingAuras(true)` (`Unit.cpp:4129-4135`):
/// all root auras (`MOD_ROOT`, `MOD_ROOT_2`, `MOD_ROOT_DISABLE_GRAVITY`) and snares
/// (`MOD_DECREASE_SPEED`).
const MOVEMENT_IMPAIRING_AURA_TYPES: [u16; 4] = [
    aura_types::SPELL_AURA_MOD_ROOT as u16,
    aura_types::SPELL_AURA_MOD_ROOT_2 as u16,
    aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY as u16,
    aura_types::SPELL_AURA_MOD_DECREASE_SPEED as u16,
];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_hun_misdirection",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::AfterEffectRemove,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_misdirection,
        ),
    );
    reg.register_aura_script(
        "spell_hun_misdirection_proc",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::AfterEffectRemove],
            handle_misdirection_proc,
        ),
    );
    reg.register_spell_script(
        "spell_hun_multi_shot",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_multi_shot),
    );
    reg.register_spell_script(
        "spell_hun_pet_heart_of_the_phoenix",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_pet_heart_of_the_phoenix,
        ),
    );
    reg.register_spell_script(
        "spell_hun_posthaste",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::AfterCast], handle_posthaste),
    );
    reg.register_aura_script(
        "spell_hun_rapid_fire",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectPeriodic], handle_rapid_fire),
    );
    reg.register_spell_script(
        "spell_hun_rapid_fire_damage",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_rapid_fire_damage,
        ),
    );
    reg.register_aura_script(
        "spell_hun_roar_of_sacrifice",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckEffectProc,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_roar_of_sacrifice,
        ),
    );
    reg.register_spell_script(
        "spell_hun_scatter_shot",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_scatter_shot,
        ),
    );
    reg.register_spell_script(
        "spell_hun_steady_shot",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_steady_shot),
    );
    reg.register_spell_script(
        "spell_hun_tame_beast",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::CheckCast], handle_tame_beast),
    );
    reg.register_aura_script(
        "spell_hun_t9_4p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::DoCheckProc,
                AuraHookKindLikeCpp::OnEffectProc,
            ],
            handle_t9_4p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_hun_t29_2p_marksmanship_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_t29_2p_marksmanship_bonus,
        ),
    );
}

fn mark_misdirection_redirect_cleared(ctx: &AuraScriptCtxLikeCpp) {
    let misdirection_i32 = i32::try_from(SPELL_HUNTER_MISDIRECTION).unwrap_or(0);
    ctx.with_runtime_state_mut(|state| {
        state.flag_bits |= MISDIRECTION_REDIRECT_CLEARED_FLAG;
        state.i32_slots[0] = misdirection_i32;
    });
}

/// `34477` - Misdirection (`spell_hunter.cpp:397-425`).
///
/// - `AfterEffectRemove` (`EFFECT_1`, `SPELL_AURA_DUMMY`): returns early on
///   `AURA_REMOVE_BY_DEFAULT` or `AURA_REMOVE_BY_INTERRUPT`; otherwise, if
///   `35079` (`MISDIRECTION_PROC`) is absent, signals redirect threat cleanup
///   for `34477` (paired with canonical
///   `wow_world_entities::on_unit_redirect_aura_removed_like_cpp`).
/// - `OnEffectProc` (`EFFECT_1`, `SPELL_AURA_DUMMY`): prevents default action
///   and triggers `35079` (`MISDIRECTION_PROC`) on target.
fn handle_misdirection(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.remove_mode == AURA_REMOVE_BY_DEFAULT
                || ctx.remove_mode == AURA_REMOVE_BY_INTERRUPT
            {
                return;
            }
            if !ctx.owner.has_aura(SPELL_HUNTER_MISDIRECTION_PROC) {
                mark_misdirection_redirect_cleared(ctx);
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            let target = ctx.owner.guid;
            let triggering_aura = Some(ctx.spell_id);
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_HUNTER_MISDIRECTION_PROC,
                triggering_aura,
            );
        }
        _ => {}
    }
}

/// `35079` - Misdirection (Proc) (`spell_hunter.cpp:427-439`).
///
/// `AfterEffectRemove` (`EFFECT_0`, `SPELL_AURA_DUMMY`): unconditionally
/// signals redirect threat unregistration for `34477`.
fn handle_misdirection_proc(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    mark_misdirection_redirect_cleared(ctx);
}

fn is_marksmanship_hunter(caster: &UnitScriptSnapshotLikeCpp) -> bool {
    caster.has_aura(SPELL_HUNTER_MARKSMANSHIP_SPEC)
        || caster.has_known_spell(SPELL_HUNTER_MARKSMANSHIP_SPEC)
}

/// `2643` - Multi-Shot (`spell_hunter.cpp:441-465`).
///
/// - `Load`: player casters only (`TYPEID_PLAYER`).
/// - `OnHit`: generates focus (`213363`) only when primary specialization is
///   `ChrSpecialization::HunterMarksmanship` (`254`, represented in snapshots
///   by Marksmanship passive `137016`).
fn handle_multi_shot(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    if is_marksmanship_hunter(&ctx.caster) {
        let caster = ctx.caster.guid;
        ctx.cast_triggered(caster, caster, SPELL_HUNTER_MULTI_SHOT_FOCUS);
    }
}

/// `55709` - Pet Heart of the Phoenix (`spell_hunter.cpp:467-501`).
///
/// - `Load`: pet casters only (`GetCaster()->IsPet()`).
/// - `OnEffectHitTarget` (`EFFECT_0`, `SPELL_EFFECT_SCRIPT_EFFECT`): when
///   caster has an owner and lacks cooldown debuff `55711`, owner casts
///   `54114` with `BP0 = 100` on pet and pet casts `55711` on itself.
fn handle_pet_heart_of_the_phoenix(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    _hook: SpellHookKindLikeCpp,
) {
    if !ctx.caster.guid.is_pet() || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx
        .original_caster_guid
        .filter(|g| !g.is_empty())
        .or_else(|| {
            ctx.target
                .as_ref()
                .filter(|t| t.is_player && !t.guid.is_empty())
                .map(|t| t.guid)
        });
    let Some(owner_guid) = owner_guid else {
        return;
    };
    if !ctx
        .caster
        .has_aura(SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_DEBUFF)
    {
        let pet_guid = ctx.caster.guid;
        spell_cast_triggered_with_bp0(
            ctx,
            owner_guid,
            pet_guid,
            SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_TRIGGERED,
            100,
            Some(owner_guid),
        );
        ctx.cast_triggered(
            pet_guid,
            pet_guid,
            SPELL_HUNTER_PET_HEART_OF_THE_PHOENIX_DEBUFF,
        );
    }
}

/// `781` - Disengage / Posthaste (`spell_hunter.cpp:503-524`).
///
/// `AfterCast`: if caster has talent aura `109215` (`POSTHASTE_TALENT`),
/// removes all movement-impairing auras (roots + snares) and triggers speed
/// buff `118922` (`POSTHASTE_INCREASE_SPEED`).
fn handle_posthaste(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if !ctx.caster.has_aura(SPELL_HUNTER_POSTHASTE_TALENT) {
        return;
    }
    let caster = ctx.caster.guid;
    for aura_type in MOVEMENT_IMPAIRING_AURA_TYPES {
        ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
            target: caster,
            aura_type,
        });
    }
    ctx.cast_triggered(caster, caster, SPELL_HUNTER_POSTHASTE_INCREASE_SPEED);
}

/// `257044` - Rapid Fire (`spell_hunter.cpp:526-544`).
///
/// `OnEffectPeriodic` (`EFFECT_1`, `SPELL_AURA_PERIODIC_DUMMY`): caster casts
/// `257045` (`RAPID_FIRE_DAMAGE`) on target.
fn handle_rapid_fire(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let caster = ctx.caster_guid;
    if !caster.is_empty() {
        let target = ctx.owner.guid;
        aura_cast_triggered(ctx, caster, target, SPELL_HUNTER_RAPID_FIRE_DAMAGE, None);
    }
}

/// `257045` - Rapid Fire Damage (`spell_hunter.cpp:546-563`).
///
/// `OnEffectHitTarget` (`EFFECT_0`, `SPELL_EFFECT_SCHOOL_DAMAGE`): caster casts
/// `263585` (`RAPID_FIRE_ENERGIZE`).
fn handle_rapid_fire_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_HUNTER_RAPID_FIRE_ENERGIZE);
}

/// `53480` - Roar of Sacrifice (`spell_hunter.cpp:565-599`).
///
/// - `DoCheckEffectProc` (`EFFECT_1`, `SPELL_AURA_DUMMY`): requires non-zero
///   proc damage and a live aura caster (`GetCaster()`).
/// - `OnEffectProc` (`EFFECT_1`, `SPELL_AURA_DUMMY`): prevents default action;
///   attacker (`eventInfo.GetActor()`) casts `67481` at aura caster (the pet)
///   with `BP0 = CalculatePct(damage, aurEff->GetAmount())`.
fn handle_roar_of_sacrifice(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            if ctx.proc_damage == 0 || ctx.caster_guid.is_empty() {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            let pet_caster = ctx.caster_guid;
            if pet_caster.is_empty() {
                return;
            }
            let pct = if ctx.amount > 0 {
                ctx.amount
            } else {
                ROAR_OF_SACRIFICE_DEFAULT_PCT
            };
            let transferred = calculate_pct_u32(ctx.proc_damage, pct);
            let actor = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
            let triggering_aura = Some(ctx.spell_id);
            aura_cast_triggered_with_bp0(
                ctx,
                actor,
                pet_caster,
                SPELL_ROAR_OF_SACRIFICE_TRIGGERED,
                transferred,
                triggering_aura,
            );
        }
        _ => {}
    }
}

/// `37506` - Scatter Shot (`spell_hunter.cpp:601-622`).
///
/// - `Load`: player casters only (`TYPEID_PLAYER`).
/// - `OnEffectHitTarget` (`EFFECT_0`, `SPELL_EFFECT_DUMMY`): breaks Auto Shot
///   and melee auto-attack (`InterruptSpell(CURRENT_AUTOREPEAT_SPELL)`,
///   `AttackStop`, `SendAttackSwingCancelAttack`), recorded via
///   [`SCATTER_SHOT_CANCEL_ATTACK_FLAG`].
fn handle_scatter_shot(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player || ctx.effect_index != 0 {
        return;
    }
    ctx.state.flag_bits |= SCATTER_SHOT_CANCEL_ATTACK_FLAG;
    ctx.state.guid_slot = Some(ctx.caster.guid);
}

/// `56641` - Steady Shot (`spell_hunter.cpp:624-646`).
///
/// - `Load`: player casters only (`TYPEID_PLAYER`).
/// - `OnHit`: caster triggers `77443` (`STEADY_SHOT_FOCUS`) on itself.
fn handle_steady_shot(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_HUNTER_STEADY_SHOT_FOCUS);
}

/// `1515` - Tame Beast (`spell_hunter.cpp:648-722`).
///
/// `OnCheckCast`:
/// 1. Non-player caster -> `SPELL_FAILED_DONT_REPORT`.
/// 2. Missing target or non-creature target -> `SPELL_FAILED_BAD_IMPLICIT_TARGETS`.
/// 3. Target level > caster level -> `SPELL_FAILED_HIGHLEVEL`.
/// 4. Caster already has an active pet -> `SPELL_FAILED_ALREADY_HAVE_SUMMON`.
/// 5. Known spell list populated without any `CallPetSpellIds` (`883`, `83242`,
///    `83243`, `83244`, `83245`) -> `SPELL_FAILED_DONT_REPORT`.
/// 6. Target is already an owned pet -> `SPELL_FAILED_DONT_REPORT`.
fn handle_tame_beast(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        ctx.reject_cast(SpellCastResult::DontReport as u8);
        return;
    }
    let Some(target) = ctx.target.as_ref() else {
        ctx.reject_cast(SpellCastResult::BadImplicitTargets as u8);
        return;
    };
    if !target.is_creature {
        ctx.reject_cast(SpellCastResult::BadImplicitTargets as u8);
        return;
    }
    if target.level > ctx.caster.level {
        ctx.reject_cast(SpellCastResult::Highlevel as u8);
        return;
    }
    if ctx.caster.pet_guid.is_some_and(|g| !g.is_empty()) {
        ctx.reject_cast(SpellCastResult::AlreadyHaveSummon as u8);
        return;
    }
    if !ctx.caster.known_spell_ids.is_empty()
        && !CALL_PET_SPELL_IDS
            .iter()
            .any(|&id| ctx.caster.has_known_spell(id))
    {
        ctx.reject_cast(SpellCastResult::DontReport as u8);
        return;
    }
    if target.guid.is_pet() {
        ctx.reject_cast(SpellCastResult::DontReport as u8);
    }
}

/// `67151` - Item - Hunter T9 4P Bonus (Steady Shot) (`spell_hunter.cpp:724-752`).
///
/// - `DoCheckProc`: requires player actor with an active pet.
/// - `OnEffectProc` (`EFFECT_0`, `SPELL_AURA_PROC_TRIGGER_SPELL`): prevents
///   default action and casts `68130` (`T9_4P_GREATNESS`) on the player's pet.
fn handle_t9_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc =
                ctx.owner.is_player && ctx.owner.pet_guid.is_some_and(|g| !g.is_empty());
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            if ctx.owner.is_player
                && let Some(pet_guid) = ctx.owner.pet_guid.filter(|g| !g.is_empty())
            {
                let caster = ctx.owner.guid;
                let triggering_aura = Some(ctx.spell_id);
                aura_cast_triggered(
                    ctx,
                    caster,
                    pet_guid,
                    SPELL_HUNTER_T9_4P_GREATNESS,
                    triggering_aura,
                );
            }
        }
        _ => {}
    }
}

/// `394366` - Find The Mark / T29 2P Marksmanship (`spell_hunter.cpp:754-780`).
///
/// `OnEffectProc` (`EFFECT_0`, `SPELL_AURA_DUMMY`): prevents default action
/// and casts `394371` (`T29_2P_MARKSMANSHIP_DAMAGE`) on `GetActionTarget()`
/// with `BP0 = CalculatePct(original_damage, aurEff->GetAmount()) / max_ticks`.
fn handle_t29_2p_marksmanship_bonus(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let ticks = if ctx.duration_ms > 0 && ctx.amplitude_ms > 0 {
        (u32::try_from(ctx.duration_ms).unwrap_or(0) / ctx.amplitude_ms).max(1)
    } else {
        T29_2P_MARKSMANSHIP_DEFAULT_TICKS
    };
    let total_damage = calculate_pct_u32(ctx.proc_damage, ctx.amount);
    let per_tick_damage = total_damage / i32::try_from(ticks).unwrap_or(1).max(1);
    let caster = ctx.owner.guid;
    let target_guid = target.guid;
    let triggering_aura = Some(ctx.spell_id);
    aura_cast_triggered_with_bp0(
        ctx,
        caster,
        target_guid,
        SPELL_HUNTER_T29_2P_MARKSMANSHIP_DAMAGE,
        per_tick_damage,
        triggering_aura,
    );
}
