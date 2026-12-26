// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Hunter spell scripts part 1 (`spell_hunter.cpp:71-395`, classes 1–12):
//! `a_murder_of_crows` through `masters_call`.

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEATH, AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE,
    SPELL_HUNTER_A_MURDER_OF_CROWS_DAMAGE, SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_1,
    SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_2, SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_3,
    SPELL_HUNTER_ASPECT_CHEETAH_SLOW, SPELL_HUNTER_EXHILARATION, SPELL_HUNTER_EXHILARATION_PET,
    SPELL_HUNTER_EXHILARATION_R2, SPELL_HUNTER_EXPLOSIVE_SHOT_DAMAGE,
    SPELL_HUNTER_LATENT_POISON_DAMAGE, SPELL_HUNTER_LATENT_POISON_INJECTORS_DAMAGE,
    SPELL_HUNTER_LATENT_POISON_INJECTORS_STACK, SPELL_HUNTER_LATENT_POISON_STACK,
    SPELL_HUNTER_LONE_WOLF, SPELL_HUNTER_MASTERS_CALL_TRIGGERED,
    SPELL_HUNTER_PET_LAST_STAND_TRIGGERED, aura_cast_triggered, calculate_pct_u64, roll_chance_i,
    spell_cast_triggered_with_bp0,
};

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_aura_script(
        "spell_hun_a_murder_of_crows",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectPeriodic,
                AuraHookKindLikeCpp::OnEffectRemove,
            ],
            handle_a_murder_of_crows,
        ),
    );
    reg.register_aura_script(
        "spell_hun_aspect_cheetah",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::AfterEffectRemove],
            handle_aspect_cheetah,
        ),
    );
    reg.register_aura_script(
        "spell_hun_cobra_sting",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::DoCheckEffectProc],
            handle_cobra_sting,
        ),
    );
    reg.register_spell_script(
        "spell_hun_exhilaration",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_exhilaration),
    );
    reg.register_aura_script(
        "spell_hun_explosive_shot",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectPeriodic],
            handle_explosive_shot,
        ),
    );
    reg.register_aura_script(
        "spell_hun_hunting_party",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_hunting_party),
    );
    reg.register_spell_script(
        "spell_hun_last_stand_pet",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::EffectHitTarget],
            handle_last_stand_pet,
        ),
    );
    reg.register_spell_script(
        "spell_hun_latent_poison_damage",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_latent_poison_damage),
    );
    reg.register_spell_script(
        "spell_hun_latent_poison_trigger",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::AfterHit],
            handle_latent_poison_trigger,
        ),
    );
    reg.register_spell_script(
        "spell_hun_latent_poison_injectors_damage",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::OnHit],
            handle_latent_poison_injectors_damage,
        ),
    );
    reg.register_spell_script(
        "spell_hun_latent_poison_injectors_trigger",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::AfterHit],
            handle_latent_poison_injectors_trigger,
        ),
    );
    reg.register_spell_script(
        "spell_hun_masters_call",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::EffectHitTarget,
            ],
            handle_masters_call,
        ),
    );
}

/// `131894` - A Murder of Crows (`spell_hunter.cpp:71-110`).
///
/// - `OnEffectPeriodic` (`EFFECT_0`, `SPELL_AURA_PERIODIC_DUMMY`): caster casts
///   damage (`131900`) on target; target casts visuals `131637`, `131951`, and
///   `131952` twice (intentional in C++).
/// - `OnEffectRemove` (`EFFECT_0`, `AURA_EFFECT_HANDLE_REAL`): if removed by
///   `AURA_REMOVE_BY_DEATH`, resets cooldown of `GetId()` on caster.
fn handle_a_murder_of_crows(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let target = ctx.owner.guid;
            let caster = ctx.caster_guid;
            if !caster.is_empty() {
                aura_cast_triggered(
                    ctx,
                    caster,
                    target,
                    SPELL_HUNTER_A_MURDER_OF_CROWS_DAMAGE,
                    None,
                );
            }
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_1,
                None,
            );
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_2,
                None,
            );
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_3,
                None,
            );
            // Not a mistake: C++ intentionally casts `VISUAL_3` twice.
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_HUNTER_A_MURDER_OF_CROWS_VISUAL_3,
                None,
            );
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            if ctx.remove_mode == AURA_REMOVE_BY_DEATH && !ctx.caster_guid.is_empty() {
                ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                    target: ctx.caster_guid,
                    spell_id: ctx.spell_id,
                });
            }
        }
        _ => {}
    }
}

/// `186257` - Aspect of the Cheetah (`spell_hunter.cpp:112-133`).
///
/// `AfterEffectRemove` (`EFFECT_0`, `SPELL_AURA_MOD_INCREASE_SPEED`): when
/// removed by `AURA_REMOVE_BY_EXPIRE`, target casts `186258` on itself.
fn handle_aspect_cheetah(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    if ctx.remove_mode == AURA_REMOVE_BY_EXPIRE {
        let target = ctx.owner.guid;
        aura_cast_triggered(ctx, target, target, SPELL_HUNTER_ASPECT_CHEETAH_SLOW, None);
    }
}

/// `378750` - Cobra Sting (`spell_hunter.cpp:135-152`).
///
/// `DoCheckEffectProc` (`EFFECT_0`, `SPELL_AURA_PROC_TRIGGER_SPELL`): rolls
/// `roll_chance_i(GetEffect(EFFECT_1)->GetAmount())` (supplied via `ctx.amount`).
fn handle_cobra_sting(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    ctx.allow_proc = roll_chance_i(ctx.amount);
}

/// `109304` - Exhilaration (`spell_hunter.cpp:154-172`).
///
/// `OnHit`: if caster has `231546` (`EXHILARATION_R2`) and does not have
/// `155228` (`LONE_WOLF`), casts `128594` (`EXHILARATION_PET`) triggered.
fn handle_exhilaration(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if ctx.caster.has_aura(SPELL_HUNTER_EXHILARATION_R2)
        && !ctx.caster.has_aura(SPELL_HUNTER_LONE_WOLF)
    {
        let pet_target = ctx.caster.pet_guid.unwrap_or(ObjectGuid::EMPTY);
        ctx.cast_triggered(ctx.caster.guid, pet_target, SPELL_HUNTER_EXHILARATION_PET);
    }
}

/// `212431` - Explosive Shot (`spell_hunter.cpp:174-192`).
///
/// `OnEffectPeriodic` (`EFFECT_0`, `SPELL_AURA_PERIODIC_DUMMY`): caster casts
/// `212680` (`EXPLOSIVE_SHOT_DAMAGE`) on target.
fn handle_explosive_shot(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster_guid;
    if !caster.is_empty() {
        let target = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            caster,
            target,
            SPELL_HUNTER_EXPLOSIVE_SHOT_DAMAGE,
            None,
        );
    }
}

/// `212658` - Hunting Party (`spell_hunter.cpp:194-217`).
///
/// `OnEffectProc` (`EFFECT_0`, `SPELL_AURA_DUMMY`): prevents default action and
/// reduces cooldown of both `109304` (`EXHILARATION`) and `128594`
/// (`EXHILARATION_PET`) by `aurEff->GetAmount()` seconds.
fn handle_hunting_party(ctx: &mut AuraScriptCtxLikeCpp, _hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let delta_ms = ctx.amount.saturating_mul(-1_000);
    let target = ctx.owner.guid;
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target,
        spell_id: SPELL_HUNTER_EXHILARATION,
        delta_ms,
    });
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target,
        spell_id: SPELL_HUNTER_EXHILARATION_PET,
        delta_ms,
    });
}

/// `53478` - Last Stand Pet (`spell_hunter.cpp:219-239`).
///
/// `OnEffectHitTarget` (`EFFECT_0`, `SPELL_EFFECT_DUMMY`): casts `53479` on
/// caster with `BP0 = caster->CountPctFromMaxHealth(30)`.
fn handle_last_stand_pet(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    let bonus_hp = calculate_pct_u64(ctx.caster.max_health, 30);
    spell_cast_triggered_with_bp0(
        ctx,
        caster,
        caster,
        SPELL_HUNTER_PET_LAST_STAND_TRIGGERED,
        bonus_hp,
        ctx.original_caster_guid,
    );
}

/// Shared helper for `spell_hun_latent_poison_damage` and
/// `spell_hun_latent_poison_injectors_damage`.
fn apply_latent_poison_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, stack_spell_id: u32) {
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let raw_stacks = target.aura_stacks(stack_spell_id);
    let stacks = if raw_stacks > 0 {
        raw_stacks
    } else if target.has_aura(stack_spell_id) {
        1
    } else {
        0
    };
    if stacks == 0 {
        return;
    }
    let target_guid = target.guid;
    ctx.hit_damage = ctx.hit_damage.saturating_mul(i32::from(stacks));
    let caster_filter = (!ctx.caster.guid.is_empty()).then_some(ctx.caster.guid);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: stack_spell_id,
        caster_filter,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Shared helper for `spell_hun_latent_poison_trigger` and
/// `spell_hun_latent_poison_injectors_trigger`.
fn trigger_latent_poison_damage(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    stack_spell_id: u32,
    damage_spell_id: u32,
) {
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    if target.has_aura(stack_spell_id) || target.aura_stacks(stack_spell_id) > 0 {
        let target_guid = target.guid;
        ctx.cast_triggered(ctx.caster.guid, target_guid, damage_spell_id);
    }
}

/// `378016` - Latent Poison (`spell_hunter.cpp:241-262`).
///
/// `OnHit`: multiplies `hit_damage` by `378015` stack count on the hit unit
/// and removes the stack aura.
fn handle_latent_poison_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    apply_latent_poison_damage(ctx, SPELL_HUNTER_LATENT_POISON_STACK);
}

/// `19434` Aimed Shot / `186270` Raptor Strike / `217200` Barbed Shot /
/// `259387` Mongoose Bite (`spell_hunter.cpp:264-285`).
///
/// `AfterHit`: if hit unit has `378015`, caster casts `378016` on hit unit.
fn handle_latent_poison_trigger(ctx: &mut SpellScriptCtxLikeCpp<'_>, _hook: SpellHookKindLikeCpp) {
    trigger_latent_poison_damage(
        ctx,
        SPELL_HUNTER_LATENT_POISON_STACK,
        SPELL_HUNTER_LATENT_POISON_DAMAGE,
    );
}

/// `336904` - Latent Poison Injectors (`spell_hunter.cpp:287-308`).
///
/// `OnHit`: multiplies `hit_damage` by `336903` stack count on the hit unit
/// and removes the stack aura.
fn handle_latent_poison_injectors_damage(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    _hook: SpellHookKindLikeCpp,
) {
    apply_latent_poison_damage(ctx, SPELL_HUNTER_LATENT_POISON_INJECTORS_STACK);
}

/// `186270` Raptor Strike / `259387` Mongoose Bite (`spell_hunter.cpp:310-329`).
///
/// `AfterHit`: if hit unit has `336903`, caster casts `336904` on hit unit.
fn handle_latent_poison_injectors_trigger(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    _hook: SpellHookKindLikeCpp,
) {
    trigger_latent_poison_damage(
        ctx,
        SPELL_HUNTER_LATENT_POISON_INJECTORS_STACK,
        SPELL_HUNTER_LATENT_POISON_INJECTORS_DAMAGE,
    );
}

/// `53271` - Master's Call (`spell_hunter.cpp:331-395`).
///
/// - `Load`: player casters only (`TYPEID_PLAYER`).
/// - `OnCheckCast`: verifies active pet (`SPELL_FAILED_NO_PET`) and explicit
///   target (`SPELL_FAILED_BAD_TARGETS`). Pet CC flags (`STUNNED` / `FLEEING` /
///   `CONFUSED` / `CHARMED`) and pet-to-target line-of-sight require a live pet snapshot
///   when available.
/// - `OnEffectHitTarget` (`EFFECT_0`, `SPELL_EFFECT_DUMMY`): pet casts
///   `GetEffectValue()` (effect 0 calculated spell ID, e.g. `54216`) on hit unit.
/// - `OnEffectHitTarget` (`EFFECT_1`, `SPELL_EFFECT_SCRIPT_EFFECT`): hit unit
///   casts `62305` (`MASTERS_CALL_TRIGGERED`).
fn handle_masters_call(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let Some(pet_guid) = ctx.caster.pet_guid.filter(|g| !g.is_empty()) else {
                ctx.reject_cast(SpellCastResult::NoPet as u8);
                return;
            };
            if !pet_guid.is_pet() {
                ctx.reject_cast(SpellCastResult::NoPet as u8);
                return;
            }
            if ctx.target.is_none() {
                ctx.reject_cast(SpellCastResult::BadTargets as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => match ctx.effect_index {
            0 => {
                let Some(pet_guid) = ctx.caster.pet_guid.filter(|g| !g.is_empty()) else {
                    return;
                };
                let Some(target) = ctx.target.as_ref() else {
                    return;
                };
                if let Ok(triggered_spell_id) = u32::try_from(ctx.effect_value)
                    && triggered_spell_id > 0
                {
                    let target_guid = target.guid;
                    ctx.cast_triggered(pet_guid, target_guid, triggered_spell_id);
                }
            }
            1 => {
                if let Some(target) = ctx.target.as_ref() {
                    let target_guid = target.guid;
                    ctx.cast_triggered(
                        target_guid,
                        target_guid,
                        SPELL_HUNTER_MASTERS_CALL_TRIGGERED,
                    );
                }
            }
            _ => {}
        },
        _ => {}
    }
}
